//! Model import (merge) against real Archi's model importer: importing the same model into
//! basic.archimate must give the same model (tests/fixtures/exchange/merge-*.archimate).

use archimate_core::importer::{import_model, ImportOptions};
use archimate_core::xml::{self, Node};
use archimate_core::{archive, from_archimate_xml, to_archimate_xml};

fn fixture(path: &str) -> String {
    let p = format!("{}/../../tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

/// Attribute order aside, and connection lists compared as sets: with `update`, Archi's
/// ViewImporter adds connections from a `Hashtable`, so their order differs between runs of real
/// Archi itself (three identical runs gave two orders). Beam keeps the imported file's order.
fn normalize(mut n: Node) -> Node {
    for (k, v) in n.attrs.iter_mut() {
        if k == "targetConnections" {
            let mut ids: Vec<&str> = v.split(' ').collect();
            ids.sort();
            *v = ids.join(" ");
        }
    }
    n.attrs.sort();
    n.text = n.text.replace("\r\n", "\n");
    n.children = n.children.into_iter().map(normalize).collect();
    let (mut conns, rest): (Vec<Node>, Vec<Node>) = n.children.into_iter().partition(|c| c.name == "sourceConnection");
    conns.sort_by(|a, b| a.attr("id").cmp(&b.attr("id")));
    n.children = rest;
    n.children.extend(conns);
    n
}

fn check(source: &str, expected: &str, opts: ImportOptions) -> Vec<String> {
    let target = from_archimate_xml(&fixture("basic.archimate")).unwrap();
    let imported = from_archimate_xml(&fixture(source)).unwrap();
    let (merged, status) = import_model(&target, &imported, opts).unwrap();
    let actual = to_archimate_xml(&merged);
    let want = fixture(expected);
    let (a, e) = (normalize(xml::parse(&actual).unwrap()), normalize(xml::parse(&want).unwrap()));
    if a != e {
        let p = format!("{}/../../target/merge-actual.archimate", env!("CARGO_MANIFEST_DIR"));
        std::fs::write(&p, &actual).unwrap();
        panic!("{expected} differs; Beam's result written to {p}");
    }
    status.iter().map(|s| s.message()).collect()
}

#[test]
fn merge_adds_new_objects_only_by_default() {
    let status = check("exchange/merge-source.archimate", "exchange/merge-into-basic.archimate", ImportOptions::default());
    assert!(status.contains(&"[Info] Element added: 'Payment Gateway'".to_string()), "{status:#?}");
    assert!(status.contains(&"[Info] Element not updated: 'Order API'".to_string()), "{status:#?}");
}

#[test]
fn merge_with_update_overwrites_existing_objects() {
    check("exchange/merge-source.archimate", "exchange/merge-into-basic-update.archimate", ImportOptions { update: true, update_all: false });
}

#[test]
fn merge_with_update_all_also_updates_model_and_top_folders() {
    check("exchange/merge-source.archimate", "exchange/merge-into-basic-updateall.archimate", ImportOptions { update: true, update_all: true });
}

#[test]
fn merge_unrelated_model() {
    check("notation.archimate", "exchange/merge-notation-into-basic.archimate", ImportOptions::default());
}

/// A model saved as an archive (bug 62): the images come in under the paths Archi gives them.
#[test]
fn merge_a_model_with_images() {
    let load = |path: &str| {
        let p = format!("{}/../../tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
        archive::load(&std::fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap()
    };
    let target = from_archimate_xml(&fixture("basic.archimate")).unwrap();
    let options = ImportOptions { update: true, update_all: false };
    let (merged, _) = import_model(&target, &load("expected/specializations.archimate"), options).unwrap();
    let archi = load("exchange/merge-images-into-basic.archimate");
    let tree = |m| normalize(xml::parse(&to_archimate_xml(m)).unwrap());
    assert_eq!(tree(&merged), tree(&archi));
    assert_eq!((merged.images.len(), &merged.images), (2, &archi.images));
}
