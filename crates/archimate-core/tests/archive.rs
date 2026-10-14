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
