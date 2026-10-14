//! CSV export against real Archi: `--csv.export` of the same models must give the same bytes
//! (tests/fixtures/exchange/<model>-csv/, see tests/fixtures/exchange/README.md).

use archimate_core::csv::{export_csv, CsvOptions};
use archimate_core::from_archimate_xml;

fn fixture(path: &str) -> String {
    let p = format!("{}/../../tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

fn check(model_file: &str, dir: &str, opts: &CsvOptions) {
    let model = from_archimate_xml(&fixture(model_file)).unwrap();
    for (name, content) in export_csv(&model, opts) {
        let expected = fixture(&format!("exchange/{dir}/{name}"));
        if content != expected {
            let line = content.lines().zip(expected.lines()).position(|(a, b)| a != b);
            panic!(
                "{dir}/{name} differs (first differing line {line:?})\n--- beam ---\n{content}\n--- archi ---\n{expected}"
            );
        }
    }
}

#[test]
fn basic_matches_archi() {
    check("basic.archimate", "basic-csv", &CsvOptions::default());
}

#[test]
fn properties_and_special_rows_match_archi() {
    check("expected/properties-edits.archimate", "properties-edits-csv", &CsvOptions::default());
}

#[test]
fn all_element_and_relationship_types_match_archi() {
    check("notation.archimate", "notation-csv", &CsvOptions::default());
}

#[test]
fn prefix_semicolon_bom_and_strip_newlines_match_archi() {
    let opts = CsvOptions { delimiter: ';', prefix: "basic-".into(), bom: true, strip_newlines: true, ..Default::default() };
    check("basic.archimate", "basic-csv-variant", &opts);
}
