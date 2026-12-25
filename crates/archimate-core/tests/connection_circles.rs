//! Connections and relationships that end at each other in a circle (backlog 178): no change makes one, and one that is
//! there loses nothing. What Archi does: `tests/probe-connection-circles.ajs`.

mod common;

use archimate_core::edit::{Command, EditError, Editor, LogFile, TxKind};
use archimate_core::sync::Authority;
use archimate_core::view::render_view;
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};
use common::objects;

/// Archi's own file: C1 serving Server -> Portal, C2 association C1 -> Goal, C3 association C2 -> Owner; and ACCESS.
const FIXTURE: &str = include_str!("../../../tests/fixtures/conn-from-conn.archimate");
const ACCESS: &str = "id-8e74aa0d5d7b4527863df9ba211ac239";
const C1: &str = "id-c36301695e5c4f13884db8f1d684585f";
const C1_REL: &str = "id-73039946bed748ac95e7f1e17c63f8a6";
const C2: &str = "id-ab6a5e208e874e8bb8aa97cfa6f410a1";
const C2_REL: &str = "id-a3b161d3234c4ff99058f7255e90388e";
const C3: &str = "id-6d8ec82ceb0d4e259ba6a376a9a35050";
const C3_REL: &str = "id-f8f0b974e05042e59d64fb3235e8cc1a";
const GOAL_FIGURE: &str = "id-d00ee1b27441402d99ace4a02856aca6";

const REQ_FIGURE: &str = "id-796b625f5ba94dad86c6afa5dab5210a";

fn model() -> Model {
    from_archimate_xml(FIXTURE).unwrap()
}

/// Id, source and target of every connection, in order.
fn connections(m: &Model) -> Vec<[String; 3]> {
    let mut figures = Vec::new();
    m.diagrams().for_each(|d| objects(&d.children, &mut figures));
    figures.iter().flat_map(|o| &o.source_connections).map(|c| [c.common.id.clone(), c.source.clone(), c.target.clone()]).collect()
}

fn again(m: &Model) -> Model {
    from_archimate_xml(&to_archimate_xml(m)).unwrap()
}

/// `C2` starts at `C3`, which starts at it, as Beam up to 0.4.0 could have it, in a file that has both.
fn circle() -> Model {
    let xml = FIXTURE
        .replace(&format!("source=\"{C1}\" target=\"{GOAL_FIGURE}\""), &format!("source=\"{C3}\" target=\"{GOAL_FIGURE}\""))
        .replace(&format!("id=\"{C2_REL}\" source=\"{C1_REL}\""), &format!("id=\"{C2_REL}\" source=\"{C3_REL}\""));
    let m = from_archimate_xml(&xml).unwrap();
    let c2 = connections(&m).into_iter().find(|c| c[0] == C2).unwrap();
    assert_eq!(c2[1], C3);
    assert_eq!(m.relationships().find(|r| r.common.id == C2_REL).unwrap().source, C3_REL);
    m
}

#[track_caller]
fn refused(ed: &mut Editor, change: impl FnOnce(&mut Editor) -> Result<(), EditError>) {
    let (before, version) = (ed.model().clone(), ed.version());
    let done = change(ed);
    assert!(matches!(done, Err(EditError::Circle { .. })), "{done:?}");
    assert!(*ed.model() == before && ed.version() == version, "a refused change leaves nothing behind");
    assert_eq!(ed.index_mismatches(), Vec::<String>::new());
}

#[test]
fn a_connection_never_starts_or_ends_at_itself() {
    let mut ed = Editor::new(model(), 1);
    // The same relationship a second time on the view: dropped on that connection, it would start at itself.
    let twin = ed.add_relationship_to_view(C2_REL, C1, GOAL_FIGURE).unwrap();
    refused(&mut ed, |ed| ed.reconnect(&twin, C2, true));
    refused(&mut ed, |ed| ed.reconnect(C2, &twin, true));
    refused(&mut ed, |ed| ed.reconnect(C2, C2, true));
    refused(&mut ed, |ed| ed.set_relationship_end(C2_REL, C2_REL, true));
    // Its target: from a relationship to a relationship is not allowed anyway.
    assert!(ed.reconnect(C2, &twin, false).is_err());
    assert!(ed.set_relationship_end(C2_REL, C2_REL, false).is_err());
}

#[test]
fn nor_over_others() {
    let mut ed = Editor::new(model(), 1);
    refused(&mut ed, |ed| ed.reconnect(C2, C3, true));
    // C3 starts at C2. The twin shows the same relationship and would take C2 along.
    let twin = ed.add_relationship_to_view(C2_REL, C1, GOAL_FIGURE).unwrap();
    refused(&mut ed, |ed| ed.reconnect(&twin, C3, true));
    refused(&mut ed, |ed| ed.set_relationship_end(C2_REL, C3_REL, true));
    // One more in between.
    let view = ed.model().diagrams().next().unwrap().common.id.clone();
    let c4 = ed.create_connection(&view, C3, REQ_FIGURE, "AssociationRelationship").unwrap();
    let c4_rel = c4.concept.unwrap();
    refused(&mut ed, |ed| ed.reconnect(&twin, &c4.diagram, true));
    refused(&mut ed, |ed| ed.set_relationship_end(C2_REL, &c4_rel, true));
    // Every other place is fine.
    ed.reconnect(&twin, ACCESS, true).unwrap();
    assert!(again(ed.model()) == *ed.model());
}

fn submit(a: &mut Authority, who: &str, tx: &str, connection: &str, object: &str) -> Result<(), EditError> {
    a.submit(who, tx, Command::Reconnect { connection: connection.into(), object: object.into(), source_end: true }).map(|_| ())
}

#[test]
fn halves_of_a_circle_from_two_people() {
    // Anna moves C3 away from C2, so Ben may start C2 at it. The undo of hers would close the circle.
    let mut a = Authority::new(model(), 0, 1);
    submit(&mut a, "anna", "t1", C3, ACCESS).unwrap();
    submit(&mut a, "ben", "t2", C2, C3).unwrap();
    let before = a.editor().model().clone();
    assert!(matches!(a.undo("anna", "t3", 1), Err(EditError::Circle { .. })));
    assert!(*a.editor().model() == before && again(&before) == before);
    // At the same time: the second one runs on what the first one left.
    assert!(matches!(submit(&mut a, "anna", "t4", C3, C2), Err(EditError::Circle { .. })));
    // Ben takes his back, then hers works.
    a.undo("ben", "t5", 2).unwrap();
    a.undo("anna", "t6", 1).unwrap();
    assert!(connections(a.editor().model()) == connections(&model()));
}

#[test]
fn halves_of_a_circle_from_a_script_and_its_user() {
    let mut ed = Editor::new(model(), 1);
    ed.reconnect(C3, ACCESS, true).unwrap();
    let mut script = Editor::new(ed.model().clone(), 2);
    script.reconnect(C2, C3, true).unwrap();
    // Meanwhile C3 goes back to C2.
    ed.reconnect(C3, C2, true).unwrap();
    let id = ed.model().common.id.clone();
    refused(&mut ed, |ed| ed.apply_changes("Script", &id, script.changes().unwrap()).map(|_| ()));
}

#[test]
fn a_circle_that_is_there_loses_nothing() {
    let m = circle();
    assert_eq!(connections(&m).len(), connections(&model()).len());
    let mut ed = Editor::new(m, 1);
    let check = |ed: &Editor| {
        // All on the view, so that one of them can get another end.
        let view = ed.model().diagrams().next().unwrap();
        assert_eq!(render_view(ed.model(), view).connections.len(), connections(ed.model()).len());
        assert!(again(ed.model()) == *ed.model());
        assert_eq!(ed.index_mismatches(), Vec::<String>::new());
    };
    check(&ed);
    // Editing goes on, also of the circle itself.
    ed.set_documentation(C2, "around").unwrap();
    ed.set_documentation(C3_REL, "in a circle").unwrap();
    check(&ed);
    // An import, an older state.
    let copy = ed.model().clone();
    let mut other = Editor::new(model(), 2);
    other.replace_with("Import", copy.clone());
    assert!(*other.model() == copy);
    // One of them to another end, and it is none any more.
    ed.reconnect(C2, C1, true).unwrap();
    check(&ed);
    refused(&mut ed, |ed| ed.reconnect(C2, C3, true));
    ed.undo().unwrap();
    assert!(*ed.model() == copy);
    // Or away with it.
    ed.delete_diagram_component(C2).unwrap();
    check(&ed);
    ed.undo().unwrap();
    assert!(*ed.model() == copy);
}

/// A working copy and a model on a server come back by running their log again. What an earlier version accepted has to
/// run, or nobody could open the model any more.
#[test]
fn a_log_with_a_circle_still_opens() {
    let mut ed = Editor::new(model(), 1);
    let twin = ed.add_relationship_to_view(C2_REL, C1, GOAL_FIGURE).unwrap();
    ed.reconnect(&twin, ACCESS, true).unwrap();
    let mut log = LogFile::from_json(&ed.export_log()).unwrap().transactions;
    let onto = |connection: &str, object: &str| Command::Reconnect { connection: connection.into(), object: object.into(), source_end: true };
    assert_eq!(log[1].kind, TxKind::Do);
    log[1].command = Some(Box::new(onto(&twin, C3)));

    let kept = Editor::restore(model(), 0, &log, None, 9).unwrap();
    let start = |id: &str| connections(kept.model()).into_iter().find(|c| c[0] == id).unwrap()[1].clone();
    assert_eq!([start(C2), start(C3), start(&twin)], [C3, C2, C3]);
    assert!(again(kept.model()) == *kept.model());

    // On the server, too, and what comes then is checked again.
    let mut a = Authority::restore(model(), 0, &log, 9).unwrap();
    assert!(a.editor().model() == kept.model());
    submit(&mut a, "anna", "t1", C2, C1).unwrap();
    assert!(matches!(submit(&mut a, "anna", "t2", C2, C3), Err(EditError::Circle { .. })));
}

/// Longer than the file nests: beside each other then, and nothing is missing.
#[test]
fn a_long_chain_is_whole() {
    let mut ed = Editor::new(model(), 1);
    let view = ed.model().diagrams().next().unwrap().common.id.clone();
    let mut last = C3.to_string();
    for i in 0..150 {
        let to = [GOAL_FIGURE, REQ_FIGURE][i % 2];
        last = ed.create_connection(&view, &last, to, "AssociationRelationship").unwrap_or_else(|e| panic!("{i}: {e}")).diagram;
    }
    assert!(again(ed.model()) == *ed.model());
}

/// Files with circles for real Archi (`tests/probe-connection-circles.ajs`).
#[test]
#[ignore = "writes files into tests/models"]
fn files_for_archi() {
    let write = |name: &str, m: &Model| {
        let path = format!("{}/../../tests/models/circle-{name}.archimate", env!("CARGO_MANIFEST_DIR"));
        std::fs::write(path, to_archimate_xml(m)).unwrap();
    };
    write("none", &model());
    write("pair", &circle());
    // Only the relationships, no view shows them.
    let mut m = circle();
    let views = m.folders.iter_mut().find(|f| f.kind.as_deref() == Some("diagrams")).unwrap();
    views.items.clear();
    write("relationships", &m);
    // Only the connections: the relationships are as they were.
    let mut m = circle();
    let relations = model().folders.into_iter().find(|f| f.kind.as_deref() == Some("relations")).unwrap();
    *m.folders.iter_mut().find(|f| f.kind.as_deref() == Some("relations")).unwrap() = relations;
    write("connections", &m);
}
