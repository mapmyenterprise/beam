//! Change Type (story 97) against real Archi: tests/build-fixture-change-type.ajs makes the changes
//! with jArchi `concept.type = …` and with the editor's `SetConceptTypeCommandFactory`, and writes
//! which types Archi accepts for every concept. A changed concept has a new id, so models are
//! compared with the new ids replaced by a description of the concept.

use std::collections::{BTreeMap, HashSet};

use archimate_core::edit::{replay_ops, Command, EditError, Editor};
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};

const BEFORE: &str = include_str!("../../../tests/fixtures/expected/change-type-before.archimate");
const JARCHI: &str = include_str!("../../../tests/fixtures/expected/change-type.archimate");
const CONVERT: &str = include_str!("../../../tests/fixtures/expected/change-type-convert.archimate");
const RULES: &str = include_str!("../../../tests/fixtures/expected/change-type-rules.txt");

fn normalize(mut n: Node) -> Node {
    n.attrs.sort();
    n.text = n.text.replace("\r\n", "\n");
    n.children = n.children.into_iter().map(normalize).collect();
    n
}

/// The model's XML tree with every concept id that `BEFORE` does not have replaced by "type name".
fn without_new_ids(xml_text: &str) -> Node {
    let model = from_archimate_xml(xml_text).unwrap();
    let before = from_archimate_xml(BEFORE).unwrap();
    let known: HashSet<String> = concepts(&before).into_keys().collect();
    let mut text = xml_text.to_string();
    for (id, description) in concepts(&model) {
        if !known.contains(&id) {
            text = text.replace(&id, &description);
        }
    }
    normalize(xml::parse(&text).unwrap())
}

/// Concept ids with their type and name.
fn concepts(m: &Model) -> BTreeMap<String, String> {
    let describe = |kind: &str, name: &Option<String>| format!("new {kind} {}", name.as_deref().unwrap_or("-"));
    m.elements()
        .map(|e| (e.common.id.clone(), describe(&e.kind, &e.common.name)))
        .chain(m.relationships().map(|r| (r.common.id.clone(), describe(&r.kind, &r.common.name))))
        .collect()
}

fn assert_same(actual: &Model, expected: &str) {
    let actual = to_archimate_xml(actual);
    assert_eq!(without_new_ids(&actual), without_new_ids(expected), "\n--- actual ---\n{actual}");
}

fn concept(m: &Model, name: &str) -> String {
    let elements = m.elements().map(|e| &e.common);
    elements.chain(m.relationships().map(|r| &r.common)).find(|c| c.name.as_deref() == Some(name)).unwrap().id.clone()
}

fn editor() -> Editor {
    Editor::new(from_archimate_xml(BEFORE).unwrap(), 97)
}

fn check_undo(ed: &mut Editor, steps: usize) {
    assert!(ed.index_mismatches().is_empty(), "{:?}", ed.index_mismatches());
    let after = to_archimate_xml(ed.model());
    for _ in 0..steps {
        ed.undo().unwrap();
    }
    assert!(ed.undo().is_none(), "one undo step per change");
    assert_eq!(normalize(xml::parse(&to_archimate_xml(ed.model())).unwrap()), normalize(xml::parse(BEFORE).unwrap()));
    assert!(ed.index_mismatches().is_empty(), "{:?}", ed.index_mismatches());
    for _ in 0..steps {
        ed.redo().unwrap();
    }
    assert_eq!(to_archimate_xml(ed.model()), after);
}

#[test]
fn the_same_model_as_jarchi_type_changes() {
    let mut ed = editor();
    let m = ed.model().clone();
    for (name, kind) in [("Order", "Contract"), ("App Server", "Device"), ("Sales", "Resource"), ("performs", "AssociationRelationship")] {
        let new = ed.change_type(&[concept(&m, name)], kind, None, false).unwrap();
        assert_eq!(new, vec![concept(ed.model(), name)], "the new concept's id comes back");
        assert_ne!(new, vec![concept(&m, name)]);
    }
    assert_eq!(ed.history().undo.as_deref(), Some("Set Relation Type"));
    assert_same(ed.model(), JARCHI);
    check_undo(&mut ed, 4);
}

#[test]
fn invalid_relationships_become_associations_as_in_archi() {
    let mut ed = editor();
    let m = ed.model().clone();
    let ids = vec![concept(&m, "Customer"), concept(&m, "Buyer")];
    let assigned = m.relationships().find(|r| r.kind == "AssignmentRelationship" && r.common.name.is_none()).unwrap().common.id.clone();
    let convert = ed.type_change_conversions(&ids, "Goal");
    assert_eq!(convert, vec![assigned, concept(&m, "performs")]);
    ed.execute(Command::ChangeType { ids, kind: "Goal".into(), convert: Some(convert), note: true }).unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Set Element Type"));
    assert_same(ed.model(), CONVERT);
    check_undo(&mut ed, 1);
}

#[test]
fn the_types_archi_accepts() {
    let ed = editor();
    let kinds: Vec<&str> = archimate_core::catalog::element_types().map(|t| t.kind).filter(|k| *k != "Junction").collect();
    for line in RULES.lines() {
        let mut parts = line.splitn(3, ' ');
        let (what, id, allowed) = (parts.next().unwrap(), parts.next().unwrap().to_string(), parts.next().unwrap());
        let allowed: HashSet<&str> = allowed.split(',').collect();
        let ids = [id.clone()];
        if what == "element" {
            let own = ed.model().element(&id).unwrap().kind.clone();
            for kind in kinds.iter().filter(|k| **k != own) {
                assert_eq!(ed.type_change_conversions(&ids, kind).is_empty(), allowed.contains(kind), "{id} -> {kind}");
            }
        } else {
            let own = ed.model().relationships().find(|r| r.common.id == id).unwrap().kind.clone();
            let mine: HashSet<&str> = ed.relationship_type_choices(&ids).into_iter().collect();
            let archi: HashSet<&str> = allowed.into_iter().filter(|k| *k != own).collect();
            assert_eq!(mine, archi, "{id} ({own})");
        }
    }
}

#[test]
fn refused_without_a_change_when_the_model_moved_on() {
    let mut ed = editor();
    let m = ed.model().clone();
    let performs = concept(&m, "performs");
    // Offered: performs (Business Role -> Business Process) may become a Triggering relationship …
    assert!(ed.relationship_type_choices(std::slice::from_ref(&performs)).contains(&"TriggeringRelationship"));
    let customer = [concept(&m, "Customer")];
    assert_eq!(ed.type_change_conversions(&customer, "Location"), Vec::<String>::new());
    // … and meanwhile someone makes the role a Goal: performs is an Association now, a new one.
    let agreed = ed.type_change_conversions(&[concept(&m, "Buyer")], "Goal");
    ed.change_type(&[concept(&m, "Buyer")], "Goal", Some(&agreed), false).unwrap();
    let state = to_archimate_xml(ed.model());
    assert_eq!(ed.change_type(std::slice::from_ref(&performs), "TriggeringRelationship", None, false), Err(EditError::NotFound { id: performs }));
    let now = concept(ed.model(), "performs");
    assert!(matches!(ed.change_type(&[now], "TriggeringRelationship", None, false), Err(EditError::NotAllowed { .. })));
    // An element whose relationships would now be converted without the user having agreed to it.
    let order = [concept(&m, "Order")];
    let convert = ed.type_change_conversions(&order, "Goal");
    assert!(!convert.is_empty());
    assert!(matches!(ed.change_type(&order, "Goal", Some(&[]), false), Err(EditError::Changed { .. })));
    assert_eq!(to_archimate_xml(ed.model()), state, "a refused change leaves nothing behind");
    assert!(ed.index_mismatches().is_empty(), "{:?}", ed.index_mismatches());
    assert_eq!(ed.history().undo.as_deref(), Some("Set Element Type"));
}

#[test]
fn nothing_to_change_and_unknown_types() {
    let mut ed = editor();
    let m = ed.model().clone();
    let order = [concept(&m, "Order")];
    assert_eq!(ed.change_type(&order, "BusinessObject", None, false), Err(EditError::Empty));
    assert_eq!(ed.change_type(&order, "ServingRelationship", None, false), Err(EditError::Empty));
    assert_eq!(ed.change_type(&order, "Junction", None, false), Err(EditError::UnknownType { kind: "Junction".into() }));
    assert_eq!(ed.change_type(&order, "Nonsense", None, false), Err(EditError::UnknownType { kind: "Nonsense".into() }));
    let junction = m.elements().find(|e| e.kind == "Junction").unwrap().common.id.clone();
    assert_eq!(ed.change_type(&[junction], "Goal", None, false), Err(EditError::Empty));
    assert!(ed.history().undo.is_none());
}

#[test]
fn several_at_once_mixed_with_what_stays() {
    let mut ed = editor();
    let m = ed.model().clone();
    // Several relationships, one of which starts on another: both replaced, still connected.
    let performs = concept(&m, "performs");
    let serving = m.relationships().find(|r| r.kind == "ServingRelationship").unwrap().common.id.clone();
    let on_junction = m.relationships().find(|r| r.kind == "TriggeringRelationship").unwrap().common.id.clone();
    let new = ed.change_type(&[performs, serving, on_junction.clone()], "FlowRelationship", None, false).unwrap();
    assert_eq!(new.len(), 2);
    assert!(ed.model().relationships().any(|r| r.common.id == on_junction), "a relationship on a junction can't change (Archi)");
    let about = ed.model().relationships().find(|r| r.common.name.as_deref() == Some("about")).unwrap();
    assert_eq!(about.source, new[0]);
    check_undo(&mut ed, 1);

    // The logged ops alone give the same model (sync, autosave).
    let replayed = replay_ops(from_archimate_xml(BEFORE).unwrap(), &ed.log()[..1]).unwrap();
    assert!(replayed.relationships().any(|r| r.common.id == new[0]));
}
