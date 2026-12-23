//! View references (backlog 108) against real Archi (tests/build-fixture-view-references.ajs): a
//! reference shows its view's name, and renaming it renames the view.

use archimate_core::edit::{EditError, Editor};
use archimate_core::view::{render_view, RenderNode};
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};

const MODEL: &str = include_str!("../../../tests/fixtures/view-references.archimate");
const RENAMED: &str = include_str!("../../../tests/fixtures/expected/view-references-renamed.archimate");

/// Lines without the root element: Beam writes its attributes in another order (the canvas namespace last).
fn content(xml: &str) -> Vec<&str> {
    xml.lines().filter(|l| !l.starts_with("<archimate:model")).collect()
}

fn references(m: &Model) -> Vec<RenderNode> {
    render_view(m, m.diagrams().next().unwrap()).nodes.into_iter().filter(|n| n.kind == "DiagramModelReference").collect()
}

#[test]
fn a_reference_shows_its_views_name_and_kind() {
    let refs = references(&from_archimate_xml(MODEL).unwrap());
    let shown: Vec<_> = refs.iter().map(|n| (n.label.as_str(), n.view_kind.as_deref().unwrap())).collect();
    let (view, sketch, canvas) = (("Detail View", "ArchimateDiagramModel"), ("A Sketch", "SketchModel"), ("A Canvas", "CanvasModel"));
    assert_eq!(shown, [view, sketch, canvas, view, view, sketch, canvas]);
}

#[test]
fn renaming_a_reference_renames_its_view_as_archi_does() {
    let mut ed = Editor::new(from_archimate_xml(MODEL).unwrap(), 1);
    let refs = references(ed.model());
    ed.rename(&refs[0].id, "Renamed View").unwrap();
    assert_eq!(content(&to_archimate_xml(ed.model())), content(RENAMED));
    assert_eq!(references(ed.model())[3].label, "Renamed View");
    ed.undo();
    assert_eq!(content(&to_archimate_xml(ed.model())), content(MODEL));

    // Beam keeps sketches as they are: nothing is written, on the reference neither.
    assert!(matches!(ed.rename(&refs[1].id, "x"), Err(EditError::NotRenamable { .. })));
    assert_eq!(content(&to_archimate_xml(ed.model())), content(MODEL));
}
