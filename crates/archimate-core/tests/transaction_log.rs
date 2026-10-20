//! Transaction log (backlog 47): every change is logged with seq, id, time, author, command and
//! ops; undo and redo too; the log exports as JSON and replays to the same model, by ops and by
//! commands (with the same ids).

use archimate_core::edit::{replay_ops, Command, Editor, LogFile, TxKind};
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn clock() -> i64 {
    1_760_000_000_000
}

/// A session with commands, an undo, a redo, a refused command and a whole-model replacement.
fn session() -> Editor {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 42);
    ed.set_author("Anna");
    ed.set_clock(clock);
    let view = ed.model().diagrams().next().unwrap().common.id.clone();
    let actor = ed.create_concept("BusinessActor", "Supplier", None).unwrap();
    let created = ed.add_to_view(&view, &actor, 40, 400, None).unwrap();
    ed.set_bounds(&[(created.diagram.clone(), Bounds { x: 60, y: 420, width: 120, height: 55 })]).unwrap();
    ed.rename(&actor, "Main Supplier").unwrap();
    ed.undo();
    ed.redo();
    assert!(ed.rename("no-such-id", "x").is_err(), "refused commands are not logged");
    let customer = ed.model().elements().find(|e| e.common.name.as_deref() == Some("Customer")).unwrap().common.id.clone();
    ed.delete_from_model(&[customer]).unwrap();
    let xml = to_archimate_xml(ed.model()).replacen(r#"name="Fixture Basic""#, r#"name="After a script""#, 1);
    ed.replace_with("Script", from_archimate_xml(&xml).unwrap());
    ed.undo();
    ed
}

#[test]
fn every_change_is_logged_in_order_with_author_time_and_kind() {
    let ed = session();
    let log = ed.log();
    let kinds: Vec<(u64, TxKind, &str)> = log.iter().map(|t| (t.seq, t.kind, t.label.as_str())).collect();
    assert_eq!(
        kinds,
        vec![
            (1, TxKind::Do, "New Business Actor"),
            (2, TxKind::Do, "Add to View"),
            (3, TxKind::Do, "Move"),
            (4, TxKind::Do, "Rename"),
            (5, TxKind::Undo, "Rename"),
            (6, TxKind::Redo, "Rename"),
            (7, TxKind::Do, "Delete"),
            (8, TxKind::Replace, "Script"),
            (9, TxKind::Undo, "Script"),
        ]
    );
    assert_eq!(ed.version(), 9);
    assert_eq!((log[4].of, log[5].of, log[8].of), (Some(4), Some(5), Some(8)));
    assert!(log.iter().all(|t| t.author == "Anna" && t.time == clock() && t.id.starts_with("tx-")));
    assert!(matches!(log[3].command.as_deref(), Some(Command::Rename { .. })));
    assert!(log[4].command.is_none() && log[7].command.is_none());
    let ids: std::collections::HashSet<&str> = log.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids.len(), log.len(), "transaction ids are unique");
}

#[test]
fn the_log_replays_to_the_same_model_by_ops() {
    let ed = session();
    let start = from_archimate_xml(BASIC).unwrap();
    let replayed = replay_ops(start, ed.log()).unwrap();
    assert_eq!(to_archimate_xml(&replayed), to_archimate_xml(ed.model()));
}

#[test]
fn the_log_replays_to_the_same_model_by_commands_with_the_same_ids() {
    let ed = session();
    // Another seed: the ids come from the states the log recorded, not from the seed.
    let mut again = Editor::new(from_archimate_xml(BASIC).unwrap(), 9999);
    again.replay(ed.log()).unwrap();
    assert_eq!(to_archimate_xml(again.model()), to_archimate_xml(ed.model()));
    let ops = |e: &Editor| e.log().iter().map(|t| (t.kind, t.ops.clone())).collect::<Vec<_>>();
    assert_eq!(ops(&again), ops(&ed));
}

#[test]
fn the_log_exports_as_json_and_reads_back() {
    let ed = session();
    let json = ed.export_log();
    assert!(json.contains(r#""beamFormat": 1"#) && json.contains(r#""kind": "beam-transaction-log""#), "{}", &json[..200]);
    let file = LogFile::from_json(&json).unwrap();
    assert_eq!(file.model, ed.model().common.id);
    // Images are not part of the JSON (as in the XML); this session has none.
    assert_eq!(file.transactions, ed.log());
    let replayed = replay_ops(from_archimate_xml(BASIC).unwrap(), &file.transactions).unwrap();
    assert_eq!(to_archimate_xml(&replayed), to_archimate_xml(ed.model()));

    let newer = json.replacen(r#""beamFormat": 1"#, r#""beamFormat": 2"#, 1);
    assert!(LogFile::from_json(&newer).unwrap_err().contains("newer"));
    assert!(LogFile::from_json(r#"{"beamFormat":1,"kind":"other","model":"m","transactions":[]}"#).is_err());
}

/// The log keeps every op of a session: large parts are boxed so an op and a log entry stay small
/// (an unboxed op was 344 bytes, a log entry 464; measured with the scale benchmark, backlog 47).
#[test]
fn ops_and_log_entries_stay_small() {
    assert!(std::mem::size_of::<archimate_core::edit::Op>() <= 96, "{}", std::mem::size_of::<archimate_core::edit::Op>());
    assert!(std::mem::size_of::<archimate_core::edit::LoggedTransaction>() <= 192);
}

#[test]
fn changes_name_the_touched_ids_for_listeners() {
    let ed = session();
    let changes = ed.changes_since(0);
    assert_eq!(changes.len(), ed.log().len());
    assert!(ed.changes_since(ed.version()).is_empty());
    let supplier = &ed.log()[0].ops;
    let actor = match &supplier[0] {
        archimate_core::edit::Op::InsertItem { item, .. } => item.id().unwrap().to_string(),
        other => panic!("{other:?}"),
    };
    // A rename touches the renamed concept only.
    assert_eq!(changes[3].touched, vec![actor.clone()]);
    // Adding to a view touches the view (the container) and the new figure.
    let view = ed.model().diagrams().next().unwrap().common.id.clone();
    assert!(changes[1].touched.contains(&view) && changes[1].touched.len() == 2, "{:?}", changes[1].touched);
    // A delete with cascade names the views its figures were removed from (from the inverse ops).
    assert!(changes[6].touched.contains(&view), "{:?}", changes[6].touched);
    // A script run commits its difference: here the model's name.
    assert_eq!((changes[7].kind, changes[7].touched.clone()), (TxKind::Replace, vec![ed.model().common.id.clone()]));
}
