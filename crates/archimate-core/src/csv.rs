//! Archi's CSV export and import (`com.archimatetool.csv`), byte for byte.
//! Specification: knowledge/archi-internals/csv-format.md. Oracle: tests/fixtures/exchange/*-csv/
//! written by Archi's `--csv.export`. The rows come from the table view of the model (tables.rs).

use crate::model::*;
use crate::tables::{Cell, Table};

#[derive(Debug, Clone)]
pub struct CsvOptions {
    /// `,` (default), `;` or `\t`.
    pub delimiter: char,
    /// File name prefix, e.g. `"my-"` → `my-elements.csv`.
    pub prefix: String,
    /// "UTF-8 BOM": write U+FEFF at the start of each file.
    pub bom: bool,
    /// Replace line breaks in text with a space.
    pub strip_newlines: bool,
    /// Excel-compatible quoting (`"=""0123"""`, injection guard).
    pub excel_compatible: bool,
}

impl Default for CsvOptions {
    fn default() -> Self {
        CsvOptions { delimiter: ',', prefix: String::new(), bom: false, strip_newlines: false, excel_compatible: false }
    }
}

/// The three files Archi always writes: `(file name, content)`.
pub fn export_csv(model: &Model, opts: &CsvOptions) -> Vec<(String, String)> {
    let tables = crate::tables::build(model, &crate::tables::Scope::default(), &crate::tables::archi_specs()).expect("built-in tables");
    tables_to_csv(&tables, opts)
}

/// Tables as CSV files in Archi's format: `<prefix><table>.csv`, every field quoted, CRLF before
/// each row. Numbers are written as they are (no Excel quoting).
pub fn tables_to_csv(tables: &[Table], opts: &CsvOptions) -> Vec<(String, String)> {
    let w = Writer { opts };
    tables
        .iter()
        .map(|t| {
            let rows = t.rows.iter().map(|row| row.iter().map(|c| w.cell(c)).collect()).collect();
            (format!("{}{}.csv", opts.prefix, t.name), w.file(&t.headers, rows))
        })
        .collect()
}

/// Windows-1252 ("ANSI" in Excel on Western Windows). Characters it lacks become `?`, as Java's
/// encoder writes them.
pub fn encode_windows_1252(s: &str) -> Vec<u8> {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}',
        '\u{201D}', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
    ];
    s.chars()
        .filter(|&c| c != '\u{FEFF}')
        .map(|c| match c as u32 {
            0..=0x7F | 0xA0..=0xFF => c as u8,
            _ => HIGH.iter().position(|&h| h == c && !matches!(h as u32, 0x81 | 0x8D | 0x8F | 0x90 | 0x9D)).map_or(b'?', |i| 0x80 + i as u8),
        })
        .collect()
}

pub(crate) const ELEMENT_HEADER: [&str; 5] = ["ID", "Type", "Name", "Documentation", "Specialization"];
pub(crate) const RELATION_HEADER: [&str; 7] = ["ID", "Type", "Name", "Documentation", "Source", "Target", "Specialization"];
pub(crate) const PROPERTY_HEADER: [&str; 3] = ["ID", "Key", "Value"];

/// `CSVConstants.ACCESS_TYPES`, indexed by `accessType`.
pub(crate) const ACCESS_TYPES: [&str; 4] = ["Write", "Read", "Access", "ReadWrite"];

struct Writer<'a> {
    opts: &'a CsvOptions,
}

impl Writer<'_> {
    /// `normalise`: null → "", optional newline stripping, TAB → space, `"` → `""`.
    fn normalise(&self, s: Option<&str>) -> String {
        let mut s = s.unwrap_or("").to_string();
        if self.opts.strip_newlines {
            s = s.replace("\r\n", " ").replace(['\r', '\n'], " ");
        }
        s.replace('\t', " ").replace('"', "\"\"")
    }

    /// `surroundWithQuotes`.
    fn quote(&self, s: &str) -> String {
        if self.opts.excel_compatible {
            if s.starts_with(' ') || s.starts_with('0') {
                return format!("\"=\"\"{s}\"\"\"");
            }
            if s.starts_with(['=', '+', '-', '@']) {
                return format!("\" {s}\"");
            }
        }
        format!("\"{s}\"")
    }

    fn text(&self, s: Option<&str>) -> String {
        self.quote(&self.normalise(s))
    }

    /// Header, then CRLF before each row (no newline at the end), with an optional BOM.
    fn cell(&self, c: &Cell) -> String {
        match c {
            Cell::Text(s) => self.text(Some(s)),
            Cell::Number(_) | Cell::Decimal(_) => format!("\"{}\"", c.as_text()),
        }
    }

    fn file(&self, header: &[String], rows: Vec<Vec<String>>) -> String {
        let sep = self.opts.delimiter.to_string();
        let mut out = String::new();
        if self.opts.bom {
            out.push('\u{FEFF}');
        }
        out.push_str(&header.iter().map(|h| self.text(Some(h))).collect::<Vec<_>>().join(&sep));
        for row in rows {
            out.push_str("\r\n");
            out.push_str(&row.join(&sep));
        }
        out
    }
}
