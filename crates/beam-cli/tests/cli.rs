//! The real `beam` binary on real files: results, exit codes, what it writes and what it must not.

mod common;

use std::fs;
use std::io::Write;
use std::process::Stdio;

use std::path::Path;

use common::{beam, command, fixture, load, Folder};

/// The same model, apart from the ids of new specializations, which are random in Archi and in Beam,
/// and orders (Archi's importer connects in the order of a hash map, `tests/exchange_merge.rs` of the core).
#[track_caller]
fn assert_same(ours: &Path, archis: &Path) {
    let json = beam(&[&"diff", &ours, &archis, &"--json"]).json();
    let differs = |f: &&serde_json::Value| f["aspect"] != "order" && !(f["field"] == "specialization" && !(f["key"].is_null() && f["before"] != f["after"]));
    for change in json["changes"].as_array().unwrap() {
        assert!(change["fields"].as_array().unwrap().iter().find(differs).is_none(), "{change:#}");
    }
}

#[test]
fn validate_tells_the_issues_and_the_exit_code_follows() {
    let file = fixture("validator.archimate");
    let r = beam(&[&"validate", &file]).expect(1);
    assert!(r.out.lines().next().unwrap().starts_with("error: "), "{}", r.out);
    assert!(r.err.contains(" errors, "), "{}", r.err);
    beam(&[&"validate", &file, &"--fail-on", &"never"]).expect(0);

    let json = beam(&[&"validate", &file, &"--json"]).expect(1).json();
    let issues = json["issues"].as_array().unwrap();
    assert_eq!(issues.len() as u64, json["errors"].as_u64().unwrap() + json["warnings"].as_u64().unwrap() + json["advice"].as_u64().unwrap());
    assert_eq!(issues.len(), r.out.lines().count());

    // No errors, but warnings.
    let basic = fixture("exchange/csv-import-new.archimate");
    beam(&[&"validate", &basic]).expect(0);
    beam(&[&"validate", &basic, &"--fail-on", &"warning"]).expect(1);
}

#[test]
fn trouble_is_exit_code_2_with_one_message_on_standard_error() {
    let dir = Folder::new();
    let missing = dir.path("missing.archimate");
    let broken = dir.with("broken.archimate", "<archimate:model");
    let other = dir.with("other.archimate", "<html/>");
    let deep = dir.with("deep.archimate", format!("<archimate:model>{}", "<a>".repeat(200_000)));
    let zip = dir.with("zip.archimate", b"PK\x03\x04 and nothing else");
    for file in [&missing, &broken, &other, &deep, &zip, &dir.0] {
        let r = beam(&[&"validate", file]).expect(2);
        assert_eq!(r.out, "");
        assert!(r.err.starts_with("beam: ") && r.err.lines().count() == 1, "{}", r.err);
    }
    beam(&[]).expect(2);
    beam(&[&"nonsense"]).expect(2);
    beam(&[&"validate"]).expect(2);
    assert!(beam(&[&"--help"]).expect(0).out.contains("validate"));
    assert!(beam(&[&"--version"]).expect(0).out.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn csv_export_is_archis_and_replaces_nothing_unasked() {
    let dir = Folder::new();
    let out = dir.path("new/csv");
    let file = fixture("basic.archimate");
    beam(&[&"export", &file, &"--format", &"csv", &"-o", &out]).expect(0);
    for name in ["elements.csv", "relations.csv", "properties.csv"] {
        assert_eq!(fs::read(out.join(name)).unwrap(), fs::read(fixture("exchange/basic-csv").join(name)).unwrap(), "{name}");
    }
    fs::write(out.join("elements.csv"), "mine").unwrap();
    let r = beam(&[&"export", &file, &"--format", &"csv", &"-o", &out]).expect(2);
    assert!(r.err.contains("--force"), "{}", r.err);
    assert_eq!(fs::read(out.join("elements.csv")).unwrap(), b"mine");
    beam(&[&"export", &file, &"--format", &"csv", &"-o", &out, &"--force"]).expect(0);
    assert_ne!(fs::read(out.join("elements.csv")).unwrap(), b"mine");

    beam(&[&"export", &file, &"--format", &"csv", &"-o", &out, &"--prefix", &"../evil-"]).expect(2);
    assert_eq!(dir.names(), ["new"]);

    let r = beam(&[&"export", &file, &"--format", &"csv", &"-o", &out, &"--tables", &"wrong"]).expect(2);
    assert!(r.err.contains("view_objects"), "{}", r.err);
    beam(&[&"export", &file, &"--format", &"xlsx", &"-o", &dir.path("t.xlsx"), &"--tables", &"views,folders"]).expect(0);
    assert!(fs::read(dir.path("t.xlsx")).unwrap().starts_with(b"PK"));
}

#[test]
fn convert_goes_between_the_formats() {
    let dir = Folder::new();
    let xml = dir.path("m.xml");
    beam(&[&"convert", &fixture("basic.archimate"), &xml]).expect(0);
    assert_eq!(fs::read(&xml).unwrap(), fs::read(fixture("exchange/basic-folders.xml")).unwrap());

    let back = dir.path("back.archimate");
    beam(&[&"convert", &xml, &back]).expect(0);
    assert_eq!(load(&back).elements().count(), load(&fixture("basic.archimate")).elements().count());

    let from_csv = dir.path("csv.archimate");
    beam(&[&"convert", &fixture("exchange/basic-csv"), &from_csv]).expect(0);
    assert_eq!(load(&from_csv).relationships().count(), load(&fixture("basic.archimate")).relationships().count());

    beam(&[&"convert", &xml, &back]).expect(2);
    beam(&[&"convert", &xml, &dir.path("m.pdf")]).expect(2);
}

#[test]
fn a_query_gives_rows_or_says_where_the_mistake_is() {
    let file = fixture("basic.archimate");
    let q = "MATCH (a:BusinessActor) RETURN a.name AS name, a ORDER BY name";
    let table = beam(&[&"query", &file, &q]).expect(0);
    assert!(table.out.starts_with("name"), "{}", table.out);
    assert!(table.err.contains("row"), "{}", table.err);
    let json = beam(&[&"query", &file, &q, &"--json"]).expect(0).json();
    assert_eq!(json["columns"], serde_json::json!(["name", "a"]));
    assert_eq!(json["rows"][0][1]["type"], "BusinessActor");
    let csv = beam(&[&"query", &file, &q, &"--format", &"csv"]).expect(0);
    assert!(csv.out.starts_with("\"name\",\"a\"\r\n"), "{}", csv.out);

    beam(&[&"query", &file, &q, &"--expect-none"]).expect(1);
    beam(&[&"query", &file, &"MATCH (a:Gap) RETURN a", &"--expect-none"]).expect(0);
    let r = beam(&[&"query", &file, &"MATCH (a:BusinesActor)\nRETURN a"]).expect(2);
    assert!(r.err.contains("line 1, column 10") && r.err.contains("BusinessActor"), "{}", r.err);

    let mut child = command(&[&"query", &file, &"-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"MATCH (v:View) RETURN count(v)").unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
}

#[test]
fn diff_exits_like_diff() {
    let dir = Folder::new();
    let a = fixture("basic.archimate");
    let same = beam(&[&"diff", &a, &a]).expect(0);
    assert_eq!(same.out, "");
    assert!(same.err.contains("no differences"));

    let r = beam(&[&"diff", &a, &fixture("exchange/csv-import-into-basic.archimate")]).expect(1);
    assert!(r.out.contains("+ ApplicationComponent \"Billing App\" [id-csv-billing-app]"), "{}", r.out);
    assert!(r.out.contains("    name: \"Customer\" -> \"Customer (updated)\""), "{}", r.out);
    let json = beam(&[&"diff", &a, &fixture("exchange/csv-import-into-basic.archimate"), &"--json"]).expect(1).json();
    assert!(json["changes"].as_array().unwrap().iter().any(|c| c["id"] == "id-csv-billing-app"));

    // A moved figure is layout only.
    let text = fs::read_to_string(&a).unwrap();
    let at = text.find("<bounds x=\"").unwrap() + "<bounds x=\"".len();
    let moved = dir.with("moved.archimate", format!("{}9{}", &text[..at], &text[at..]));
    beam(&[&"diff", &a, &moved]).expect(1);
    beam(&[&"diff", &a, &moved, &"--ignore-layout"]).expect(0);
}

#[test]
fn merge_shows_first_and_writes_only_when_told() {
    let dir = Folder::new();
    let file = dir.copy("basic.archimate", "m.archimate");
    let before = fs::read(&file).unwrap();
    let source = fixture("exchange/csv-update");

    let r = beam(&[&"merge", &file, &source]).expect(0);
    assert!(r.out.contains("+ ApplicationComponent \"Billing App\""), "{}", r.out);
    assert!(r.err.contains("nothing written"), "{}", r.err);
    assert_eq!(dir.names(), ["m.archimate"]);

    let merged = dir.path("merged.archimate");
    beam(&[&"merge", &file, &source, &"-o", &merged]).expect(0);
    assert_eq!(fs::read(&file).unwrap(), before);
    assert_same(&merged, &fixture("exchange/csv-import-into-basic.archimate"));

    assert!(beam(&[&"merge", &file, &source, &"-o", &file, &"--force"]).expect(2).err.contains("--in-place"));
    beam(&[&"merge", &file, &source, &"--in-place"]).expect(0);
    assert_eq!(fs::read(dir.path("m.archimate.bak")).unwrap(), before);
    assert_same(&file, &merged);
}

#[test]
fn a_merge_with_conflicts_writes_nothing_unless_allowed() {
    let dir = Folder::new();
    let file = dir.copy("basic.archimate", "m.archimate");
    let before = fs::read(&file).unwrap();
    let source = fixture("exchange/csv-broken-relation");
    let r = beam(&[&"merge", &file, &source, &"--in-place"]).expect(1);
    assert!(r.out.contains("! ") && r.err.contains("1 conflict"), "{}{}", r.out, r.err);
    assert_eq!(fs::read(&file).unwrap(), before);
    let json = beam(&[&"merge", &file, &source, &"--in-place", &"--json"]).expect(1).json();
    assert_eq!(json["written"], serde_json::Value::Null);
    assert_eq!(json["plan"]["conflicts"].as_array().unwrap().len(), 1);
    // Archi's importer ends with its error instead.
    assert!(beam(&[&"merge", &file, &source, &"--in-place", &"--as-archi"]).expect(2).err.contains("Invalid relationship"));
    assert_eq!(dir.names(), ["m.archimate"]);
    beam(&[&"merge", &file, &source, &"-o", &dir.path("o.archimate"), &"--allow-conflicts"]).expect(0);
}

/// The commands from `tests/fixtures/exchange/README.md`, as they were run with real Archi, give the
/// same files.
#[test]
fn archis_options_do_what_archi_does() {
    let dir = Folder::new();
    let archi = ["-application", "com.archimatetool.commandline.app", "-consoleLog", "-nosplash"];
    let run = |args: &[&dyn AsRef<std::ffi::OsStr>]| {
        let mut all: Vec<&dyn AsRef<std::ffi::OsStr>> = archi.iter().map(|a| a as _).collect();
        all.extend(args);
        beam(&all)
    };
    let (basic, exchange) = (fixture("basic.archimate"), fixture("exchange"));

    let csv = dir.path("csv");
    run(&[
        &"--csv.export",
        &csv,
        &"--loadModel",
        &basic,
        &"--csv.exportDelimiter",
        &";",
        &"--csv.exportEncoding=UTF-8 BOM",
        &"--csv.exportFilenamePrefix",
        &"basic-",
        &"--csv.exportStripNewLines",
    ])
    .expect(0);
    for name in ["basic-elements.csv", "basic-relations.csv", "basic-properties.csv"] {
        assert_eq!(fs::read(csv.join(name)).unwrap(), fs::read(exchange.join("basic-csv-variant").join(name)).unwrap(), "{name}");
    }

    let xml = dir.path("m.xml");
    run(&[&"--loadModel", &basic, &"--xmlexchange.export", &xml]).expect(0);
    assert_eq!(fs::read(&xml).unwrap(), fs::read(exchange.join("basic.xml")).unwrap());

    let merged = dir.path("merged.archimate");
    run(&[&"--loadModel", &basic, &"--importModel", &exchange.join("merge-source.archimate"), &"--importModel.update", &"--saveModel", &merged]).expect(0);
    assert_same(&merged, &exchange.join("merge-into-basic-update.archimate"));

    run(&[&"--loadModel", &basic, &"--csv.import", &exchange.join("csv-update/elements.csv"), &"--saveModel", &merged]).expect(0);
    assert_same(&merged, &exchange.join("csv-import-into-basic.archimate"));

    run(&[&"--createEmptyModel", &"--csv.import", &exchange.join("basic-csv/elements.csv"), &"--saveModel", &merged]).expect(0);
    assert_eq!(load(&merged).elements().count(), load(&basic).elements().count());

    // Not supported, unknown or without a model: refused, and nothing is written.
    let new = dir.path("never.archimate");
    for wrong in [vec!["--html.createReport", "x"], vec!["--jasper.format", "PDF"], vec!["--script.runScript", "x.ajs"], vec!["--csv.wrong"], vec!["stray"]] {
        let mut args: Vec<&dyn AsRef<std::ffi::OsStr>> = vec![&"--loadModel", &basic, &"--saveModel", &new];
        args.extend(wrong.iter().map(|a| a as &dyn AsRef<std::ffi::OsStr>));
        run(&args).expect(2);
    }
    run(&[&"--saveModel", &new]).expect(2);
    // Archi would save the unchanged model after the error.
    run(&[&"--loadModel", &basic, &"--csv.import", &exchange.join("csv-broken-type/elements.csv"), &"--saveModel", &new]).expect(2);
    assert!(!new.exists());
}

#[test]
fn a_hostile_name_does_not_reach_the_terminal_as_it_is() {
    let dir = Folder::new();
    // U+009B is one character that begins a control sequence; `\u{1b}` is not allowed in XML.
    let text = fs::read_to_string(fixture("basic.archimate")).unwrap().replace("name=\"Customer\"", "name=\"\u{9b}31mCus&#xA;tomer\u{202e}\"");
    let file = dir.with("m.archimate", text);
    let all = "MATCH (a:BusinessActor) RETURN a";
    for r in [beam(&[&"query", &file, &all]), beam(&[&"diff", &fixture("basic.archimate"), &file])] {
        assert!(r.out.contains("31mCus tomer"), "{}", r.out);
        assert!(!r.out.contains(['\u{9b}', '\u{202e}']), "{}", r.out);
    }
}

/// A file with an id twice (story 159): every command says which objects get new ids, on standard
/// error, and only one that saves changes the file.
#[test]
fn ids_repaired_in_a_damaged_file_are_told() {
    let dir = Folder::new();
    let (customer, buyer) = ("id-50a15649314e4be7a303cc1c540020ab", "id-0989a2ff30a24f36b98df5525dcd3111");
    let damaged = fs::read_to_string(fixture("basic.archimate")).unwrap().replace(&format!(" id=\"{buyer}\""), &format!(" id=\"{customer}\""));
    let file = dir.with("m.archimate", &damaged);
    let r = beam(&[&"export", &file, &"--format", &"csv", &"-o", &dir.path("csv")]).expect(0);
    assert!(
        r.err.contains("1 object had no id, or that of another object") && r.err.contains(&format!("BusinessActor \"Customer\": {customer} -> id-")),
        "{}",
        r.err
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), damaged);

    let r = beam(&[&"merge", &file, &fixture("exchange/csv-update"), &"--in-place", &"--allow-conflicts"]).expect(0);
    assert!(r.err.contains("Customer"), "{}", r.err);
    assert_eq!(fs::read_to_string(dir.path("m.archimate.bak")).unwrap(), damaged);
    assert!(load(&file).repaired.0.is_empty());
    assert!(!beam(&[&"validate", &file, &"--fail-on", &"never"]).expect(0).err.contains("no id"));
}
