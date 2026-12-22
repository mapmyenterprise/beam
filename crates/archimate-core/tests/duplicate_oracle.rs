//! Duplicate in the model tree (backlog 90d) against real Archi: tests/build-fixture-duplicate.ajs
//! duplicates elements and views with Archi's own commands. Beam's `Duplicate` on the same model
//! writes the same file, new ids aside (knowledge/archi-internals/commands-and-editing.md §4.6).

use std::collections::{HashMap, HashSet};

use archimate_core::edit::{Command, EditError, Editor, Outcome};
use archimate_core::{from_archimate_xml, to_archimate_xml, Item, Model};

const BASIC_DUP: &str = include_str!("../../../tests/fixtures/expected/duplicate-basic.archimate");
const C2C: &str = include_str!("../../../tests/fixtures/conn-to-conn.archimate");
const C2C_DUP: &str = include_str!("../../../tests/fixtures/expected/duplicate-conn-to-conn.archimate");

/// Archi's file without the copies: the model the duplicates were made from.
fn without_copies(xml: &str) -> Model {
    let mut m = from_archimate_xml(xml).unwrap();
    fn strip(f: &mut archimate_core::Folder) {
        f.items.retain(|i| match i {
            Item::Element(e) => !e.common.name.as_deref().unwrap_or("").ends_with(" (copy)"),
            Item::Diagram(d) => !d.common.name.as_deref().unwrap_or("").ends_with(" (copy)"),
            _ => true,
        });
        f.folders.iter_mut().for_each(strip);
    }
    m.folders.iter_mut().for_each(strip);
    m
}

/// The XML tree with the ids that are not in `known` renamed `new-1`, `new-2`, … in order of
/// first appearance (Beam's writer escapes `>` in text, Archi's does not: compare trees, with the
/// attributes sorted as in roundtrip.rs; their order is the writer's business, `appearance_oracle.rs`).
fn normalized(xml: &str, known: &HashSet<String>) -> archimate_core::xml::Node {
    fn sort(mut n: archimate_core::xml::Node) -> archimate_core::xml::Node {
        n.attrs.sort();
        n.children = n.children.into_iter().map(sort).collect();
        n
    }
    sort(archimate_core::xml::parse(&renamed(xml, known)).unwrap())
}

fn renamed(xml: &str, known: &HashSet<String>) -> String {
    let mut names: HashMap<String, String> = HashMap::new();
    let mut out = String::new();
    let mut rest = xml.replace("\r\n", "\n");
    while let Some(at) = rest.find("id-") {
        let id: String = rest[at..].chars().take(35).collect();
        let is_id = id.len() == 35 && id[3..].chars().all(|c| c.is_ascii_hexdigit());
        out.push_str(&rest[..at]);
        if is_id && !known.contains(&id) {
            let n = names.len() + 1;
            out.push_str(names.entry(id.clone()).or_insert_with(|| format!("new-{n}")));
            rest = rest[at + 35..].to_string();
        } else {
            out.push_str("id-");
            rest = rest[at + 3..].to_string();
        }
    }
    out.push_str(&rest);
    out
}

fn ids_of(xml: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for (at, _) in xml.match_indices("id-") {
        let id: String = xml[at..].chars().take(35).collect();
        if id.len() == 35 && id[3..].chars().all(|c| c.is_ascii_hexdigit()) {
            out.insert(id);
        }
    }
    out
}

fn by_name(m: &Model, name: &str) -> String {
    m.elements()
        .map(|e| &e.common)
        .chain(m.diagrams().map(|d| &d.common))
        .find(|c| c.name.as_deref() == Some(name))
        .map(|c| c.id.clone())
        .unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn elements_and_a_view_duplicate_as_in_archi() {
    let base = without_copies(BASIC_DUP);
    let known = ids_of(&to_archimate_xml(&base));
    let mut ed = Editor::new(base.clone(), 11);
    let ids = vec![by_name(&base, "Customer"), by_name(&base, "Grow Revenue"), by_name(&base, "Main View")];
    let Outcome::Ids(copies) = ed.execute(Command::Duplicate { ids }).unwrap() else { panic!("ids expected") };
    assert_eq!(copies.len(), 3);
    assert_eq!(ed.history().undo.as_deref(), Some("Duplicate"));
    if let Ok(dir) = std::env::var("BEAM_PROBE_DIR") {
        std::fs::write(format!("{dir}/duplicate-beam.txt"), renamed(&to_archimate_xml(ed.model()), &known)).unwrap();
        std::fs::write(format!("{dir}/duplicate-archi.txt"), renamed(BASIC_DUP, &known)).unwrap();
    }
    assert_eq!(normalized(&to_archimate_xml(ed.model()), &known), normalized(BASIC_DUP, &known));
    assert!(ed.index_mismatches().is_empty());
    // One undo step takes all three away.
    ed.undo();
    assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(&base));
}

#[test]
fn a_view_with_connections_on_connections_duplicates_as_in_archi() {
    let base = from_archimate_xml(C2C).unwrap();
    let known = ids_of(C2C);
    let mut ed = Editor::new(base.clone(), 11);
    let view = base.diagrams().next().unwrap().common.id.clone();
    ed.execute(Command::Duplicate { ids: vec![view] }).unwrap();
    assert_eq!(normalized(&to_archimate_xml(ed.model()), &known), normalized(C2C_DUP, &known));
}

#[test]
fn relationships_and_folders_are_skipped_like_archi() {
    let base = without_copies(BASIC_DUP);
    let mut ed = Editor::new(base.clone(), 11);
    let rel = base.relationships().next().unwrap().common.id.clone();
    let folder = base.folders[1].common.id.clone();
    assert_eq!(ed.execute(Command::Duplicate { ids: vec![rel.clone(), folder] }), Err(EditError::Empty));
    let customer = by_name(&base, "Customer");
    let Outcome::Ids(copies) = ed.execute(Command::Duplicate { ids: vec![rel, customer] }).unwrap() else { panic!() };
    assert_eq!(copies.len(), 1);
    assert!(ed.execute(Command::Duplicate { ids: vec!["nope".into()] }).is_err());
    // A copy of a copy, and an element without a name (Archi: " (copy)").
    let Outcome::Ids(again) = ed.execute(Command::Duplicate { ids: copies.clone() }).unwrap() else { panic!() };
    assert_eq!(ed.indexed().element(&again[0]).unwrap().common.name.as_deref(), Some("Customer (copy) (copy)"));
    ed.rename(&copies[0], "").unwrap();
    let Outcome::Ids(unnamed) = ed.execute(Command::Duplicate { ids: copies }).unwrap() else { panic!() };
    assert_eq!(ed.indexed().element(&unnamed[0]).unwrap().common.name.as_deref(), Some(" (copy)"));
}
