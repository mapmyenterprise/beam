//! Images and icons on figures (backlog 107) against real Archi: tests/build-fixture-figure-images.ajs
//! saves a model before and after its image settings were made. Beam's commands on the first give
//! the second. Where the images are drawn is checked in Node (web/unit/figure-image.test.mjs).

use archimate_core::archive::load;
use archimate_core::edit::{Command, EditError, Editor, NewImage};
use archimate_core::view::{render_view, RenderNode};
use archimate_core::{to_archimate_xml, Model};

fn fixture(name: &str) -> Model {
    load(&std::fs::read(format!("{}/../../tests/fixtures/expected/{name}.archimate", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

fn settings(m: &Model) -> Vec<RenderNode> {
    render_view(m, m.diagrams().find(|d| d.common.name.as_deref() == Some("Settings")).unwrap()).nodes
}

fn set(ed: &mut Editor, id: &str, key: &str, value: String) {
    // A value that is the default already is no change.
    let _ = ed.execute(Command::SetAppearance { ids: vec![id.into()], key: key.into(), value: Some(value) });
}

#[test]
fn commands_write_what_archi_writes() {
    let archi = fixture("figure-images");
    let mut ed = Editor::new(fixture("figure-images-plain"), 1);
    for n in settings(&archi) {
        set(&mut ed, &n.id, "iconVisible", n.icon_visible.to_string());
        set(&mut ed, &n.id, "imageSource", n.image_source.to_string());
        set(&mut ed, &n.id, "imagePosition", n.image_position.to_string());
        if let Some(color) = &n.icon_color {
            set(&mut ed, &n.id, "iconColor", color.clone());
        }
        if let Some(path) = n.own_image {
            // The first file holds only the images it uses: the others come with their bytes.
            let image = Some(NewImage { path: path.clone(), bytes: archi.images[&path].clone() });
            ed.execute(Command::SetFigureImage { ids: vec![n.id], path: Some(path), image }).unwrap();
        }
    }
    assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(&archi));
    assert_eq!(ed.model().images, archi.images);
}

#[test]
fn an_image_is_kept_once_and_can_be_taken_off() {
    let archi = fixture("figure-images");
    let nodes = settings(&archi);
    let id = |name: &str| nodes.iter().find(|n| n.name == name).unwrap().id.clone();
    let (plain, shown) = (id("Icon 0"), id("Position 4"));
    let known = nodes.iter().find(|n| n.id == shown).unwrap().own_image.clone().unwrap();
    let mut ed = Editor::new(archi.clone(), 1);

    // The same bytes under a new name: the image the model has.
    let image = Some(NewImage { path: "images/new.png".into(), bytes: archi.images[&known].clone() });
    ed.execute(Command::SetFigureImage { ids: vec![plain.clone()], path: Some("images/new.png".into()), image }).unwrap();
    assert_eq!(settings(ed.model()).iter().find(|n| n.id == plain).unwrap().own_image.as_ref(), Some(&known));
    assert_eq!(ed.model().images.len(), 2);
    assert_eq!(ed.undo().as_deref(), Some("Set Image"));

    ed.execute(Command::SetFigureImage { ids: vec![shown.clone()], path: None, image: None }).unwrap();
    assert_eq!(settings(ed.model()).iter().find(|n| n.id == shown).unwrap().image, None);
    assert_eq!(ed.undo().as_deref(), Some("Clear Image"));
    assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(&archi));

    let missing = Command::SetFigureImage { ids: vec![shown], path: Some("images/none.png".into()), image: None };
    assert!(matches!(ed.execute(missing), Err(EditError::NotFound { .. })));
}
