//! Archive format (ZIP with model.xml + images/*), knowledge/archi-internals/file-format.md §4.

use archimate_core::archive::{is_archive, load, save};
use archimate_core::{from_archimate_xml, to_archimate_xml};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

#[test]
fn a_model_without_images_stays_plain_xml() {
    let m = from_archimate_xml(BASIC).unwrap();
    let bytes = save(&m);
    assert!(!is_archive(&bytes));
    assert_eq!(String::from_utf8(bytes).unwrap(), to_archimate_xml(&m));
}

#[test]
fn images_make_an_archive_that_loads_back() {
    // A specialization with an image, as Archi writes it.
    let xml = BASIC.replace(
        "<purpose>",
        r#"<profile name="Kunde" id="id-p1" imagePath="images/a.png" conceptType="BusinessActor"/>
  <purpose>"#,
    );
    let mut m = from_archimate_xml(&xml).unwrap();
    m.images.insert("images/a.png".into(), vec![0x89, b'P', b'N', b'G', 1, 2, 3]);
    m.images.insert("images/unused.png".into(), vec![9]);
    let bytes = save(&m);
    assert!(is_archive(&bytes));

    let back = load(&bytes).unwrap();
    assert_eq!(to_archimate_xml(&back), to_archimate_xml(&m));
    assert_eq!(back.images.get("images/a.png"), m.images.get("images/a.png"));
    assert!(!back.images.contains_key("images/unused.png"), "only referenced images are saved");
}

/// Archi's own archive (tests/build-fixture-specializations.ajs): loads with both images, saves
/// back to an archive with the same model.xml and the same images (entry order compared as a set:
/// Archi writes the images from a HashSet, model.xml first).
#[test]
fn archis_archive_round_trips() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/expected/specializations.archimate");
    let bytes = std::fs::read(path).unwrap();
    assert!(is_archive(&bytes));
    let m = load(&bytes).unwrap();
    assert_eq!(m.images.len(), 2);
    for (name, data) in &m.images {
        assert!(name.starts_with("images/") && data.starts_with(b"\x89PNG"), "{name}");
    }
    let saved = save(&m);
    let back = load(&saved).unwrap();
    assert_eq!(to_archimate_xml(&back), to_archimate_xml(&m));
    assert_eq!(back.images, m.images);

    // Entry layout like Archi's: model.xml first, then the images, all deflated.
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(saved)).unwrap();
    assert_eq!(zip.by_index(0).unwrap().name(), "model.xml");
    let mut names: Vec<String> = (1..zip.len()).map(|i| zip.by_index(i).unwrap().name().to_string()).collect();
    names.sort();
    assert_eq!(names, m.images.keys().cloned().collect::<Vec<_>>());
    assert!((0..zip.len()).all(|i| zip.by_index(i).unwrap().compression() == zip::CompressionMethod::Deflated));
}

#[test]
fn archis_specialization_xml_round_trips() {
    // The plain-XML variant (no images) is read and written losslessly.
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/expected/specializations-noimages.archimate");
    let xml = std::fs::read_to_string(path).unwrap();
    let m = from_archimate_xml(&xml).unwrap();
    // Same tree; attribute order and escaping style aside (CLAUDE.md, lossless I/O).
    fn normalize(mut n: archimate_core::xml::Node) -> archimate_core::xml::Node {
        n.attrs.sort();
        n.text = n.text.replace("\r\n", "\n");
        n.children = n.children.into_iter().map(normalize).collect();
        n
    }
    let parse = |s: &str| normalize(archimate_core::xml::parse(s).unwrap());
    assert_eq!(parse(&to_archimate_xml(&m)), parse(&xml));
}

/// Which image each figure shows, as in Archi's render of the same file
/// (tests/fixtures/expected/specializations-main-view.png).
#[test]
fn figures_show_the_images_archi_shows() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/expected/specializations.archimate");
    let m = load(&std::fs::read(path).unwrap()).unwrap();
    let d = m.diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap();
    let v = archimate_core::view::render_view(&m, d);
    let node = |name: &str| v.nodes.iter().find(|n| n.name == name).unwrap();
    // VIP has no image: the actor keeps its icon.
    assert_eq!(node("Customer").image, None);
    // Gateway's 32x32 image, default position top-right.
    let shop = node("Shop App");
    assert_eq!((shop.image_size, shop.image_position), (Some((32, 32)), 2));
    // A custom 48x24 image at bottom-right.
    let svc = node("Order Service");
    assert_eq!((svc.image_size, svc.image_position), (Some((48, 24)), 8));
    // The image object shows its own image.
    let img = v.nodes.iter().find(|n| n.kind == "DiagramModelImage").unwrap();
    assert_eq!(img.image, svc.image);
}

/// Backlog 44: a script run replaces the model with one read from XML, which has no images. The
/// images stay in the model and Save writes them; an unchanged result is no undo step.
#[test]
fn replacing_the_model_from_xml_keeps_the_images() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/expected/specializations.archimate");
    let mut ed = archimate_core::edit::Editor::new(load(&std::fs::read(path).unwrap()).unwrap(), 1);
    let images = ed.model().images.clone();
    assert_eq!(images.len(), 2);

    let same = from_archimate_xml(&to_archimate_xml(ed.model())).unwrap();
    assert!(same.images.is_empty());
    ed.replace_with("Script", same);
    assert_eq!(ed.history().undo, None, "an unchanged script result is no step");

    let xml = to_archimate_xml(ed.model()).replacen(r#"name="Fixture Basic""#, r#"name="Renamed""#, 1);
    ed.replace_with("Script", from_archimate_xml(&xml).unwrap());
    assert_eq!(ed.history().undo.as_deref(), Some("Script"));
    assert_eq!(ed.model().images, images);
    let saved = load(&save(ed.model())).unwrap();
    assert_eq!(saved.common.name.as_deref(), Some("Renamed"));
    assert_eq!(saved.images, images);

    ed.undo();
    assert_eq!(ed.model().common.name.as_deref(), Some("Fixture Basic"));
    assert_eq!(ed.model().images, images);
}
