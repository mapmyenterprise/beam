//! Tables as an Excel workbook (Office Open XML SpreadsheetML, `.xlsx`): one sheet per table,
//! a bold, frozen header row with an auto filter, numbers as numbers, text as inline strings.
//! Minimal package: content types, relationships, workbook, styles, sheets (ECMA-376 Part 1).

use crate::tables::{zip_files, Cell, Table};

/// Excel's limit for one cell's text.
const MAX_CELL: usize = 32_767;

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // XML 1.0 forbids other control characters.
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

/// Column letters: 0 → A, 25 → Z, 26 → AA.
fn column(mut i: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (i % 26) as u8);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

/// Sheet names: at most 31 characters, none of `[]:*?/\`, unique.
fn sheet_names(tables: &[Table]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for t in tables {
        let base: String = t.name.chars().map(|c| if "[]:*?/\\".contains(c) { '_' } else { c }).take(31).collect();
        let mut name = if base.is_empty() { "Sheet".to_string() } else { base.clone() };
        let mut n = 2;
        while names.iter().any(|x| x.eq_ignore_ascii_case(&name)) {
            let suffix = format!(" ({n})");
            name = format!("{}{suffix}", base.chars().take(31 - suffix.len()).collect::<String>());
            n += 1;
        }
        names.push(name);
    }
    names
}

fn text_cell(r: &str, s: &str, style: u8) -> String {
    let s: String = s.chars().take(MAX_CELL).collect();
    let space = if s.starts_with(char::is_whitespace) || s.ends_with(char::is_whitespace) { " xml:space=\"preserve\"" } else { "" };
    let st = if style > 0 { format!(" s=\"{style}\"") } else { String::new() };
    format!("<c r=\"{r}\"{st} t=\"inlineStr\"><is><t{space}>{}</t></is></c>", esc(&s))
}

fn sheet(t: &Table) -> String {
    let cols = t.headers.len().max(1);
    let last = format!("{}{}", column(cols - 1), t.rows.len() + 1);
    // Width from the longest text in the column (first 1000 rows), 8..60 characters.
    let widths: Vec<usize> = (0..cols)
        .map(|i| {
            let header = t.headers.get(i).map_or(0, |h| h.chars().count() + 2);
            let cells =
                t.rows.iter().take(1000).filter_map(|r| r.get(i)).map(|c| c.as_text().lines().map(|l| l.chars().count()).max().unwrap_or(0)).max().unwrap_or(0);
            header.max(cells + 1).clamp(8, 60)
        })
        .collect();
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
    x.push_str("<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">");
    x.push_str(&format!("<dimension ref=\"A1:{last}\"/>"));
    x.push_str("<sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>");
    x.push_str("<cols>");
    for (i, w) in widths.iter().enumerate() {
        x.push_str(&format!("<col min=\"{n}\" max=\"{n}\" width=\"{w}\" customWidth=\"1\"/>", n = i + 1));
    }
    x.push_str("</cols><sheetData><row r=\"1\">");
    for (i, h) in t.headers.iter().enumerate() {
        x.push_str(&text_cell(&format!("{}1", column(i)), h, 1));
    }
    x.push_str("</row>");
    for (n, row) in t.rows.iter().enumerate() {
        let r = n + 2;
        x.push_str(&format!("<row r=\"{r}\">"));
        for (i, c) in row.iter().enumerate() {
            let at = format!("{}{r}", column(i));
            match c {
                Cell::Number(_) | Cell::Decimal(_) => x.push_str(&format!("<c r=\"{at}\"><v>{}</v></c>", c.as_text())),
                Cell::Text(s) if s.is_empty() => {}
                Cell::Text(s) => x.push_str(&text_cell(&at, s, 0)),
            }
        }
        x.push_str("</row>");
    }
    x.push_str(&format!("</sheetData><autoFilter ref=\"A1:{last}\"/></worksheet>"));
    x
}

/// The workbook file.
pub fn write_xlsx(tables: &[Table]) -> Vec<u8> {
    let names = sheet_names(tables);
    let mut content_types = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>",
    );
    let mut workbook = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>",
    );
    let mut rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    let mut defined = String::new();
    let mut files = Vec::new();
    for (i, (t, name)) in tables.iter().zip(&names).enumerate() {
        let n = i + 1;
        content_types.push_str(&format!(
            "<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"
        ));
        workbook.push_str(&format!("<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>", esc(name)));
        rels.push_str(&format!("<Relationship Id=\"rId{n}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"));
        // The auto filter's range, as Excel itself stores it.
        let last = format!("${}${}", column(t.headers.len().max(1) - 1), t.rows.len() + 1);
        defined.push_str(&format!(
            "<definedName name=\"_xlnm._FilterDatabase\" localSheetId=\"{i}\" hidden=\"1\">'{}'!$A$1:{last}</definedName>",
            esc(&name.replace('\'', "''"))
        ));
        files.push((format!("xl/worksheets/sheet{n}.xml"), sheet(t).into_bytes()));
    }
    content_types.push_str("</Types>");
    workbook.push_str("</sheets>");
    if !defined.is_empty() {
        workbook.push_str(&format!("<definedNames>{defined}</definedNames>"));
    }
    workbook.push_str("</workbook>");
    let styles_id = tables.len() + 1;
    rels.push_str(&format!("<Relationship Id=\"rId{styles_id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>"));
    let root_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>";
    let styles = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
<fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font></fonts>\
<fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
<borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
<cellXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/></cellXfs>\
<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>";
    let mut all = vec![
        ("[Content_Types].xml".to_string(), content_types.into_bytes()),
        ("_rels/.rels".to_string(), root_rels.as_bytes().to_vec()),
        ("xl/workbook.xml".to_string(), workbook.into_bytes()),
        ("xl/_rels/workbook.xml.rels".to_string(), rels.into_bytes()),
        ("xl/styles.xml".to_string(), styles.as_bytes().to_vec()),
    ];
    all.extend(files);
    zip_files(&all)
}
