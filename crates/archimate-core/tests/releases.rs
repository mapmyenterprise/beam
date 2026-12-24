//! Going back to a release (story 56): the open model takes the state of a kept `.archimate` file as
//! one undo step, images included. `Editor::restore_state` is what the UI's Restore runs.

use archimate_core::archive::{load, save};
use archimate_core::edit::{EditError, Editor};
use archimate_core::{from_archimate_xml, Model};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");
const IMAGES: &[u8] = include_bytes!("../../../tests/fixtures/expected/figure-images.archimate");

/// Work after the release: a rename, a new element, a deleted one, a view gone.
fn work_on(ed: &mut Editor) {
    let ids: Vec<String> = ed.model().elements().map(|e| e.common.id.clone()).collect();
    ed.rename(&ids[0], "Renamed since").unwrap();
    ed.delete_from_model(&ids[1..2]).unwrap();
    ed.create_concept("Goal", "New since", None).unwrap();
    let view = ed.model().diagrams().next().unwrap().common.id.clone();
    ed.delete_view(&view).unwrap();
}

#[test]
fn a_release_comes_back_as_one_undo_step() {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 1);
    let release = save(ed.model());
    work_on(&mut ed);
    let now = save(ed.model());
    let version = ed.version();

    assert!(ed.restore_state("Restore Release: A 1.0", load(&release).unwrap()).unwrap());
    assert_eq!(save(ed.model()), release);
    assert_eq!(ed.version(), version + 1);
    assert_eq!(ed.undo().as_deref(), Some("Restore Release: A 1.0"));
    assert_eq!(save(ed.model()), now);
    ed.redo();
    assert_eq!(save(ed.model()), release);

    // Already there: no step.
    let version = ed.version();
    assert!(!ed.restore_state("Restore Release: A 1.0", load(&release).unwrap()).unwrap());
    assert_eq!(ed.version(), version);
}

#[test]
fn the_images_of_the_release_come_back() {
    let start = load(IMAGES).unwrap();
    assert!(!start.images.is_empty());
    let release = save(&start);
    // Meanwhile one image is another one under the same path, and the others are gone.
    let mut later = start.clone();
    let paths: Vec<String> = load(&release).unwrap().images.into_keys().collect();
    later.images.clear();
    later.images.insert(paths[0].clone(), b"other".to_vec());
    let mut ed = Editor::new(later.clone(), 1);
    work_on(&mut ed);
    let before = ed.model().clone();

    assert!(ed.restore_state("r", load(&release).unwrap()).unwrap());
    assert_eq!(save(ed.model()), release);
    ed.undo();
    assert!(*ed.model() == before);
    // The restored state is in the log the browser keeps (52): it runs again after a reload.
    ed.redo();
    let log = ed.log().to_vec();
    let again = Editor::restore(later, 0, &log, None, 2).unwrap();
    assert_eq!(save(again.model()), release);
}

#[test]
fn another_model_is_refused() {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 1);
    let mut other: Model = ed.model().clone();
    other.common.id = "other".into();
    assert!(matches!(ed.restore_state("r", other), Err(EditError::Changed { .. })));
    assert_eq!(ed.version(), 0);
}

/// A damaged file can hold an id twice, or none. The open model came from it, so its releases do too.
#[test]
fn ids_twice_or_missing_are_refused() {
    let first = from_archimate_xml(BASIC).unwrap().elements().next().unwrap().common.id.clone();
    let elements: Vec<String> = from_archimate_xml(BASIC).unwrap().elements().map(|e| e.common.id.clone()).collect();
    for (what, xml) in [
        ("twice", BASIC.replace(&format!("id=\"{}\"", elements[2]), &format!("id=\"{first}\""))),
        ("missing", BASIC.replace(&format!("id=\"{}\"", elements[2]), "")),
    ] {
        let mut ed = Editor::new(from_archimate_xml(&xml).unwrap(), 1);
        let release = save(ed.model());
        ed.rename(&elements[3], "Renamed since").unwrap();
        ed.delete_from_model(std::slice::from_ref(&first)).unwrap();
        let now = save(ed.model());
        let refused = ed.restore_state("r", load(&release).unwrap());
        assert!(matches!(refused, Err(EditError::DuplicateId { .. })), "{what}: {refused:?}");
        assert_eq!(save(ed.model()), now, "{what}");
    }
}
