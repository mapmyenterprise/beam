//! The model as tables (CSV / Excel table export): scopes, columns, headers, formats. Archi's
//! own three tables are checked byte for byte against Archi in exchange_csv.rs.

use std::io::Read;

use archimate_core::csv::{encode_windows_1252, tables_to_csv, CsvOptions};
use archimate_core::tables::{build, zip_files, Cell, Scope, Table, TableSpec, TABLES};
use archimate_core::xlsx::write_xlsx;
use archimate_core::{from_archimate_xml, xml};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");
const MAIN_VIEW: &str = "id-6d5cd2f2424a4f7c931760487575e115";
const SECOND_VIEW: &str = "id-f8382f16d3ca4753bb2432190b838787";
const BUSINESS: &str = "id-ac20466529334b2183248f667b7e2682";
const VIEWS_FOLDER: &str = "id-f59a366e97a34861b00e3e534f27ab71";
const STRATEGY_FOLDER: &str = "id-dd01aa52a5204a4bb1cb0dfe11339302";
const MOTIVATION_FOLDER: &str = "id-292a63ce8f3f4da2a408a3470a880299";
const INFLUENCE: &str = "id-2169291d69c44b14bd72a025562fbd73";
const SHOP_APP_FIGURE: &str = "id-dce9333c0baf47ce841e5ce192753c4f";

fn all() -> Vec<TableSpec> {
    TABLES.iter().map(|t| TableSpec { table: t.name.to_string(), ..Default::default() }).collect()
}

fn table<'a>(tables: &'a [Table], name: &str) -> &'a Table {
    tables.iter().find(|t| t.name == name).unwrap()
}

fn column(t: &Table, header: &str) -> Vec<String> {
    let i = t.headers.iter().position(|h| h == header).unwrap_or_else(|| panic!("no column {header} in {}", t.name));
    t.rows.iter().map(|r| r[i].as_text()).collect()
}

#[test]
fn whole_model_has_every_table_with_every_row() {
    let model = from_archimate_xml(BASIC).unwrap();
    let tables = build(&model, &Scope::default(), &all()).unwrap();
    assert_eq!(
        tables.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["elements", "relations", "properties", "views", "view_objects", "view_connections", "folders"]
    );
    // The model row, then every element.
    assert_eq!(table(&tables, "elements").rows.len(), 1 + model.elements().count());
    assert_eq!(table(&tables, "relations").rows.len(), model.relationships().count());
    assert_eq!(column(table(&tables, "views"), "Name"), ["Main View", "Second View"]);
    assert_eq!(table(&tables, "view_objects").rows.len(), 13);
    assert_eq!(table(&tables, "view_connections").rows.len(), 7);
    assert_eq!(table(&tables, "folders").rows.len(), model.all_folders().len());

    // Extra columns: folder path, view count, the ends' names and types.
    let elements = table(&tables, "elements");
    let customer = elements.rows.iter().find(|r| r[2] == Cell::Text("Customer".into())).unwrap();
    assert_eq!(customer[5], Cell::Text("Business".into()));
    assert_eq!(customer[6], Cell::Number(1));
    let relations = table(&tables, "relations");
    let performs = relations.rows.iter().find(|r| r[2] == Cell::Text("performs".into())).unwrap();
    assert_eq!(
        &performs[7..11],
        &[Cell::Text("Buyer".into()), Cell::Text("BusinessRole".into()), Cell::Text("Place Order".into()), Cell::Text("BusinessProcess".into())]
    );
    let access = relations.rows.iter().find(|r| r[1] == Cell::Text("AccessRelationship".into())).unwrap();
    assert_eq!(access[11], Cell::Text("Write".into()));

    // Nested figures: absolute bounds, parent id.
    let objects = table(&tables, "view_objects");
    let shop = objects.rows.iter().find(|r| r[1] == Cell::Text(SHOP_APP_FIGURE.into())).unwrap();
    assert_eq!(shop[3], Cell::Text("Shop App".into()));
    assert_eq!(&shop[8..12], &[Cell::Number(60), Cell::Number(340), Cell::Number(160), Cell::Number(60)]);
    assert_eq!(shop[7], Cell::Text("id-35adb8da932b43429f9ac595c836014f".into()));
}

#[test]
fn columns_are_chosen_ordered_and_renamed() {
    let model = from_archimate_xml(BASIC).unwrap();
    let mut spec = TableSpec::new("elements", &["Name", "Type"]);
    spec.headers.insert("Name".into(), "Element".into());
    let tables = build(&model, &Scope::default(), &[spec]).unwrap();
    assert_eq!(tables[0].headers, ["Element", "Type"]);
    assert_eq!(tables[0].rows[0], [Cell::Text("Fixture Basic".into()), Cell::Text("ArchimateModel".into())]);

    assert_eq!(build(&model, &Scope::default(), &[TableSpec::new("nope", &[])]).unwrap_err(), "Unknown table: nope");
    assert_eq!(build(&model, &Scope::default(), &[TableSpec::new("views", &["Colour"])]).unwrap_err(), "Unknown column in views: Colour");
}

#[test]
fn a_view_scope_exports_what_the_view_shows() {
    let model = from_archimate_xml(BASIC).unwrap();
    let scope = Scope { items: vec![SECOND_VIEW.into()], related: false };
    let tables = build(&model, &scope, &all()).unwrap();
    // No model row in a partial export.
    assert_eq!(column(table(&tables, "elements"), "Name"), ["Sales", "Grow Revenue"]);
    assert!(table(&tables, "relations").rows.is_empty());
    assert_eq!(column(table(&tables, "views"), "ID"), [SECOND_VIEW]);
    assert_eq!(table(&tables, "view_objects").rows.len(), 2);
    // The folders holding what is exported.
    let mut folders = column(table(&tables, "folders"), "ID");
    folders.sort();
    let mut want = vec![STRATEGY_FOLDER, MOTIVATION_FOLDER, VIEWS_FOLDER];
    want.sort();
    assert_eq!(folders, want);

    // With the relationships between the exported elements.
    let related = build(&model, &Scope { items: vec![SECOND_VIEW.into()], related: true }, &all()).unwrap();
    assert_eq!(column(table(&related, "relations"), "ID"), [INFLUENCE]);
    // Only the influence's own special row is a property here (strength "+" is in its name, not set).
    assert!(table(&related, "properties").rows.is_empty());
}

#[test]
fn a_folder_scope_exports_its_contents() {
    let model = from_archimate_xml(BASIC).unwrap();
    let scope = Scope { items: vec![BUSINESS.into()], related: true };
    let tables = build(&model, &scope, &all()).unwrap();
    assert_eq!(column(table(&tables, "elements"), "Name"), ["Customer", "Order", "Place Order", "Buyer"]);
    // Customer-Buyer, Buyer-Place Order, Place Order-Order: all ends are business elements.
    assert_eq!(table(&tables, "relations").rows.len(), 3);
    assert!(table(&tables, "views").rows.is_empty());
    // The access relationship's "Access_Type" row: special rows follow the exported concepts.
    assert_eq!(column(table(&tables, "properties"), "Key"), ["Access_Type"]);
    let folders = column(table(&tables, "folders"), "ID");
    assert!(folders.contains(&BUSINESS.to_string()) && folders.iter().any(|f| f == "id-d5eb25cf6a094707b7551b42b697cd32"), "{folders:?}");

    // A whole views folder brings its views and what they show.
    let views = build(&model, &Scope { items: vec![VIEWS_FOLDER.into()], related: false }, &all()).unwrap();
    assert_eq!(table(&views, "views").rows.len(), 2);
    assert_eq!(table(&views, "view_objects").rows.len(), 13);
    assert!(column(table(&views, "views"), "ID").contains(&MAIN_VIEW.to_string()));
}

#[test]
fn csv_files_of_any_table_follow_archis_format() {
    let model = from_archimate_xml(BASIC).unwrap();
    let tables = build(&model, &Scope { items: vec![SECOND_VIEW.into()], related: false }, &[TableSpec::new("view_objects", &["ID", "X", "Width"])]).unwrap();
    let files = tables_to_csv(&tables, &CsvOptions { delimiter: ';', prefix: "p-".into(), excel_compatible: true, ..Default::default() });
    assert_eq!(files[0].0, "p-view_objects.csv");
    // Numbers are not turned into Excel text formulas, even with "Excel compatible".
    assert_eq!(
        files[0].1,
        "\"ID\";\"X\";\"Width\"\r\n\"id-315b4b4b5f38459e84bfafdb5a9bd56a\";\"20\";\"120\"\r\n\"id-3ced803b3e0a4fc99d261370156bf6d2\";\"220\";\"120\""
    );
}

#[test]
fn windows_1252_encoding() {
    assert_eq!(encode_windows_1252("\u{FEFF}Größe € – \u{2603}"), b"Gr\xF6\xDFe \x80 \x96 ?");
}

fn unzip(bytes: &[u8]) -> Vec<(String, String)> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let mut s = String::new();
            f.read_to_string(&mut s).unwrap();
            (f.name().to_string(), s)
        })
        .collect()
}

#[test]
fn csv_files_in_one_zip() {
    let files = vec![("a.csv".to_string(), b"x".to_vec()), ("b.csv".to_string(), "ä".as_bytes().to_vec())];
    assert_eq!(unzip(&zip_files(&files)), [("a.csv".to_string(), "x".to_string()), ("b.csv".to_string(), "ä".to_string())]);
}

#[test]
fn excel_workbook_has_one_sheet_per_table() {
    let model = from_archimate_xml(BASIC).unwrap();
    let tables = build(&model, &Scope::default(), &all()).unwrap();
    let parts = unzip(&write_xlsx(&tables));
    let names: Vec<&str> = parts.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names[..5], ["[Content_Types].xml", "_rels/.rels", "xl/workbook.xml", "xl/_rels/workbook.xml.rels", "xl/styles.xml"]);
    assert_eq!(names.len(), 5 + tables.len());
    // Every part is well-formed XML.
    for (name, text) in &parts {
        xml::parse(text).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
    let workbook = xml::parse(&parts[2].1).unwrap();
    let sheets: Vec<&str> = workbook.children.iter().find(|c| c.name == "sheets").unwrap().children.iter().filter_map(|s| s.attr("name")).collect();
    assert_eq!(sheets, ["elements", "relations", "properties", "views", "view_objects", "view_connections", "folders"]);

    // The elements sheet: bold header, multi-line documentation kept, numbers as numbers.
    let sheet = &parts.iter().find(|(n, _)| n == "xl/worksheets/sheet1.xml").unwrap().1;
    assert!(sheet.contains(r#"<c r="A1" s="1" t="inlineStr"><is><t>ID</t></is></c>"#));
    assert!(sheet.contains("Line one\nLine two &amp; &lt;special&gt; &quot;chars&quot;"), "{sheet}");
    assert!(sheet.contains(r#"<pane ySplit="1""#) && sheet.contains(r#"<autoFilter ref="A1:G15"/>"#));
    let objects = &parts.iter().find(|(n, _)| n == "xl/worksheets/sheet5.xml").unwrap().1;
    assert!(objects.contains("<v>340</v>"));
}

#[test]
fn packed_tables_for_sql_hold_the_cells_of_the_export() {
    let model = from_archimate_xml(BASIC).unwrap();
    for table in build(&model, &Scope::default(), &all()).unwrap() {
        let packed = archimate_core::tables::packed(&model, &table.name).unwrap();
        let (mut cells, mut rest) = (Vec::new(), packed.as_slice());
        while let Some((length, after)) = rest.split_first_chunk::<4>() {
            let (text, after) = after.split_at(u32::from_le_bytes(*length) as usize);
            cells.push(String::from_utf8(text.to_vec()).unwrap());
            rest = after;
        }
        assert!(rest.is_empty());
        assert_eq!(cells, table.rows.iter().flatten().map(Cell::as_text).collect::<Vec<_>>(), "{}", table.name);
    }
    assert_eq!(archimate_core::tables::packed(&model, "sqlite_schema"), Err("Unknown table: sqlite_schema".to_string()));
}
