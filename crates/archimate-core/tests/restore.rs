//! Restoring a working copy (autosave, backlog 52): a base model plus the transactions after it
//! give back the model, its log, undo and redo and whether it is saved; new ids do not repeat ids
//! an import used; the base keeps every image.

use archimate_core::archive;
use archimate_core::csv_import::CsvFiles;
use archimate_core::edit::{replay_ops, Editor, LoggedTransaction};
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");
const IMAGES: &[u8] = include_bytes!("../../../tests/fixtures/expected/specializations.archimate");

fn clock() -> i64 {
    1_760_000_000_000
}

/// Commands, an undo and a redo, a delete, a script run and its undo (as in transaction_log.rs).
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
    let customer = ed.model().elements().find(|e| e.common.name.as_deref() == Some("Customer")).unwrap().common.id.clone();
    ed.delete_from_model(&[customer]).unwrap();
    let xml = to_archimate_xml(ed.model()).replacen(r#"name="Fixture Basic""#, r#"name="After a script""#, 1);
    ed.replace_with("Script", from_archimate_xml(&xml).unwrap());
    ed.undo();
    ed
}

/// What the browser keeps: each transaction as JSON, read back as one array.
fn through_json(log: &[LoggedTransaction]) -> Vec<LoggedTransaction> {
    let parts: Vec<String> = log.iter().map(|t| serde_json::to_string(t).unwrap()).collect();
    serde_json::from_str(&format!("[{}]", parts.join(","))).unwrap()
}

fn same_state(a: &Editor, b: &Editor) {
    assert_eq!(to_archimate_xml(a.model()), to_archimate_xml(b.model()));
    let (ha, hb) = (a.history(), b.history());
    assert_eq!((ha.undo, ha.redo, ha.dirty), (hb.undo, hb.redo, hb.dirty));
    assert_eq!(a.version(), b.version());
}

#[test]
fn a_restored_copy_has_the_same_model_log_undo_and_redo() {
    let mut ed = session();
    let log = through_json(ed.log());
    assert_eq!(log, ed.log(), "the JSON keeps every field, ids above 2^53 too");
    let mut back = Editor::restore(from_archimate_xml(BASIC).unwrap(), 0, &log, None, 7).unwrap();
    assert_eq!(back.log(), ed.log(), "the same log: ids, times and authors as they were");
    same_state(&back, &ed);
    // The stacks are the same: undo and redo step the same way on both.
    for _ in 0..3 {
        assert_eq!(back.undo(), ed.undo());
        same_state(&back, &ed);
    }
    assert_eq!(back.redo(), ed.redo());
    same_state(&back, &ed);
    // The log goes on with the next number.
    assert_eq!(back.log().last().unwrap().seq, ed.log().last().unwrap().seq);
}

#[test]
fn a_copy_restores_from_a_later_base_and_an_undo_before_it_still_applies() {
    let ed = session();
    // The base after transaction 4 (the rename); 5 undoes that rename, which the restored stacks
    // no longer hold, so its logged ops are applied.
    let base = replay_ops(from_archimate_xml(BASIC).unwrap(), &ed.log()[..4]).unwrap();
    let rest = through_json(&ed.log()[4..]);
    let back = Editor::restore(base, 4, &rest, None, 7).unwrap();
    assert_eq!(to_archimate_xml(back.model()), to_archimate_xml(ed.model()));
    assert_eq!(back.log(), &ed.log()[4..]);
    assert_eq!(back.version(), ed.version());
    assert!(back.history().dirty);
}

#[test]
fn the_saved_version_comes_back() {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 42);
    let actor = ed.create_concept("BusinessActor", "A", None).unwrap();
    ed.mark_saved();
    let saved = ed.version();
    ed.rename(&actor, "B").unwrap();
    let base = || from_archimate_xml(BASIC).unwrap();

    let mut back = Editor::restore(base(), 0, ed.log(), Some(saved), 7).unwrap();
    same_state(&back, &ed);
    assert!(back.history().dirty);
    // Undo back to the saved state: saved again, on both.
    ed.undo();
    back.undo();
    same_state(&back, &ed);
    assert!(!back.history().dirty);

    // Never saved: dirty. Saved at the base and nothing after it: clean.
    assert!(Editor::restore(base(), 0, ed.log(), None, 7).unwrap().history().dirty);
    assert!(!Editor::restore(base(), 0, &[], Some(0), 7).unwrap().history().dirty);
}

#[test]
fn new_ids_after_a_restore_do_not_repeat_ids_an_import_used() {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 42);
    ed.create_concept("BusinessActor", "Before the import", None).unwrap();
    let csv = "\"ID\",\"Type\",\"Name\",\"Documentation\",\"Specialization\"\n\"\",\"BusinessRole\",\"Imported\",\"\",\"\"\n";
    ed.import_csv(&CsvFiles { elements: Some(csv.into()), relations: None, properties: None }).unwrap();
    let imported = ed.model().elements().find(|e| e.common.name.as_deref() == Some("Imported")).unwrap().common.id.clone();

    // Replaying the log leaves the generator where the import started (an import is logged by its
    // ops, not its ids); the new seed (random in the browser) keeps new ids apart.
    let mut back = Editor::restore(from_archimate_xml(BASIC).unwrap(), 0, ed.log(), None, 7).unwrap();
    let id = back.create_concept("BusinessActor", "After the restore", None).unwrap();
    assert_ne!(id, imported);
    assert_eq!(back.model().elements().filter(|e| e.common.id == id).count(), 1);
}

#[test]
fn a_log_with_a_gap_is_refused() {
    let ed = session();
    let err = Editor::restore(from_archimate_xml(BASIC).unwrap(), 0, &ed.log()[1..], None, 7).err().unwrap();
    assert!(err.contains("continues at 2 instead of 1"), "{err}");
}

#[test]
fn the_base_keeps_every_image_also_one_nothing_refers_to() {
    let mut model = archive::load(IMAGES).unwrap();
    assert!(!model.images.is_empty());
    model.images.insert("images/unused.png".into(), vec![1, 2, 3]);
    let back = archive::load(&archive::save_with_all_images(&model)).unwrap();
    assert_eq!(back.images, model.images);
    assert_eq!(to_archimate_xml(&back), to_archimate_xml(&model));
    // Archi's save writes only the referenced ones.
    assert!(!archive::load(&archive::save(&model)).unwrap().images.contains_key("images/unused.png"));
    // Without images the base is the plain XML.
    let plain = from_archimate_xml(BASIC).unwrap();
    assert_eq!(archive::save_with_all_images(&plain), to_archimate_xml(&plain).into_bytes());
}
