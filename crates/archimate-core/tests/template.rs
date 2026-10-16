//! Archi model templates. Fixture: tests/fixtures/templates/customizable-report.architemplate is
//! the template Archi itself ships (sources/archi/com.archimatetool.templates/templates, MIT).
//! Rules from the source: knowledge/archi-internals/templates.md.

use std::collections::HashSet;

use archimate_core::edit::IdGen;
use archimate_core::template;
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};

const ARCHI_TEMPLATE: &[u8] = include_bytes!("../../../tests/fixtures/templates/customizable-report.architemplate");
const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

/// Every id and every id reference in the written XML.
fn ids_and_refs(xml: &str) -> (Vec<String>, Vec<String>) {
    let mut ids = Vec::new();
    let mut refs = Vec::new();
    for cap in xml.split(' ').filter_map(|t| t.split_once("=\"")) {
        let value = cap.1.split('"').next().unwrap_or("");
        match cap.0 {
            "id" => ids.push(value.to_string()),
            "source" | "target" | "archimateElement" | "archimateRelationship" | "targetConnections" | "profiles" => {
                refs.extend(value.split(' ').map(str::to_string))
            }
            _ => {}
        }
    }
    (ids, refs)
}

#[test]
fn reads_archis_own_template() {
    let t = template::read(ARCHI_TEMPLATE).unwrap();
    assert_eq!(t.info.name, "Customizable Report (with tag support)");
    // JDOM wrote the description's CR LF as "&#xD;" + line break.
    assert!(t.info.description.starts_with("This template contains properties"));
    assert!(t.info.description.contains("\r\n\r\nThe view \"_READ_ME_\" contains documentation."), "{:?}", t.info.description);
    assert_eq!(t.info.key_thumbnail.as_deref(), Some("Thumbnails/2.png"));
    assert_eq!(t.info.thumbnails, ["Thumbnails/1.png", "Thumbnails/2.png"]);
}

#[test]
fn new_model_from_template_like_archi() {
    let original = archimate_core::archive::load(&template::read(ARCHI_TEMPLATE).unwrap().model).unwrap();
    let m: Model = template::new_model(ARCHI_TEMPLATE, &mut IdGen::new(5)).unwrap();
    assert_eq!(m.common.name.as_deref(), Some(format!("(new) {}", original.common.name.clone().unwrap_or_default()).as_str()));
    assert_eq!(m.version.as_deref(), Some("5.0.0"));
    // Same content, every id new, every reference points at a new id.
    assert_eq!(
        (m.elements().count(), m.relationships().count(), m.diagrams().count()),
        (original.elements().count(), original.relationships().count(), original.diagrams().count())
    );
    let (old_ids, _) = ids_and_refs(&to_archimate_xml(&original));
    let (ids, refs) = ids_and_refs(&to_archimate_xml(&m));
    assert_eq!(ids.len(), old_ids.len());
    let old: HashSet<&String> = old_ids.iter().collect();
    assert!(ids.iter().all(|i| !old.contains(i)));
    let new: HashSet<&String> = ids.iter().collect();
    assert!(refs.iter().all(|r| new.contains(r)), "dangling reference");
    // Names and properties are untouched.
    let names = |m: &Model| m.elements().map(|e| e.common.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&m), names(&original));
}

#[test]
fn save_as_template_and_read_back() {
    let model = from_archimate_xml(BASIC).unwrap();
    let png = vec![0x89, b'P', b'N', b'G'];
    let bytes = template::write(&model, "Beam & Co", "Line one\r\nLine two", std::slice::from_ref(&png), 1_760_000_000_000, &mut IdGen::new(9));
    let t = template::read(&bytes).unwrap();
    assert_eq!(t.info.name, "Beam & Co");
    assert_eq!(t.info.description, "Line one\r\nLine two");
    assert_eq!(t.info.key_thumbnail.as_deref(), Some("Thumbnails/1.png"));
    assert_eq!(t.files.get("Thumbnails/1.png"), Some(&png));
    // The manifest is byte for byte what JDOM's pretty format writes.
    let manifest = String::from_utf8(t.files["manifest.xml"].clone()).unwrap();
    assert_eq!(
        manifest,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<manifest type=\"model\" timestamp=\"1760000000000\">\r\n  <name>Beam &amp; Co</name>\r\n  <description>Line one&#xD;\r\nLine two</description>\r\n  <key-thumbnail>Thumbnails/1.png</key-thumbnail>\r\n</manifest>\r\n"
    );
    // The stored model has new ids (Archi's SaveArchimateModelAsTemplateWizard does that too).
    let stored = archimate_core::archive::load(&t.model).unwrap();
    assert_ne!(stored.common.id, model.common.id);
    assert_eq!(stored.elements().count(), model.elements().count());
}
