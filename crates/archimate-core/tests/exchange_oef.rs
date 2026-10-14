//! Open Exchange Format export/import against real Archi 5.10 (tests/fixtures/exchange/, see the README there).

use std::collections::{HashMap, HashSet};

use archimate_core::edit::IdGen;
use archimate_core::oef::{export_oef, import_oef, OefError, OefExportOptions};
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, DiagramObject, Element, Relationship};

fn fixture(path: &str) -> String {
    let p = format!("{}/../../tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

/// (name, input model) of the export fixtures.
const CASES: [(&str, &str); 4] = [
    ("basic", "basic.archimate"),
    ("properties-edits", "expected/properties-edits.archimate"),
    ("notation", "notation.archimate"),
    ("merge-source", "exchange/merge-source.archimate"),
];

fn check_export(name: &str, input: &str, folders: bool) {
    let model = from_archimate_xml(&fixture(input)).unwrap();
    let out = export_oef(&model, &OefExportOptions { folders, lang: None });
    let file = format!("exchange/{name}{}.xml", if folders { "-folders" } else { "" });
    let expected = fixture(&file);
    if out != expected {
        let (a, e): (Vec<&str>, Vec<&str>) = (out.split("\r\n").collect(), expected.split("\r\n").collect());
        let line = a.iter().zip(&e).position(|(x, y)| x != y).unwrap_or(a.len().min(e.len()));
        panic!(
            "{file}: first difference at line {}\n beam: {:?}\narchi: {:?}",
            line + 1,
            a.get(line),
            e.get(line)
        );
    }
}

#[test]
fn export_matches_archi_byte_for_byte() {
    for (name, input) in CASES {
        check_export(name, input, false);
    }
}

#[test]
fn export_with_folders_matches_archi_byte_for_byte() {
    for (name, input) in CASES {
        check_export(name, input, true);
    }
}

#[test]
fn export_language_code_goes_on_texts_only() {
    let model = from_archimate_xml(&fixture("expected/properties-edits.archimate")).unwrap();
    let out = export_oef(&model, &OefExportOptions { folders: true, lang: Some("en".into()) });
    assert!(out.contains("<name xml:lang=\"en\">Fixture Basic</name>\r\n"));
    assert!(out.contains("<value xml:lang=\"en\">Team A</value>"));
    assert!(out.contains("<label xml:lang=\"en\">Business</label>"));
    assert!(out.contains("<name xml:lang=\"en\" />"), "mandatory empty name keeps the language");
    // Property definition names never carry xml:lang.
    assert!(out.contains("<propertyDefinition identifier=\"propid-1\" type=\"string\">\r\n      <name>A</name>"));
    // Without a language there is no xml:lang anywhere.
    assert!(!export_oef(&model, &OefExportOptions::default()).contains("xml:lang"));
}

// ───────────────────────────── import ─────────────────────────────

fn is_generated(v: &str) -> bool {
    v.len() == 35 && v.starts_with("id-") && v[3..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Ids in the exchange file (the import keeps them).
fn known_ids(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for (i, _) in text.match_indices("id-") {
        let s = &text[i..(i + 35).min(text.len())];
        if is_generated(s) {
            out.insert(s.to_string());
        }
    }
    out
}

/// Attribute order aside; ids generated at random (folders, profiles, implicit nested connections)
/// become `new-N` in order of first appearance, in both documents.
fn normalize(n: Node, known: &HashSet<String>, map: &mut HashMap<String, String>) -> Node {
    let mut n = n;
    for (_, v) in n.attrs.iter_mut() {
        let tokens: Vec<String> = v
            .split(' ')
            .map(|t| {
                if is_generated(t) && !known.contains(t) {
                    let next = format!("new-{}", map.len());
                    map.entry(t.to_string()).or_insert(next).clone()
                } else {
                    t.to_string()
                }
            })
            .collect();
        *v = tokens.join(" ");
    }
    n.attrs.sort();
    n.text = n.text.replace("\r\n", "\n");
    n.children = n.children.into_iter().map(|c| normalize(c, known, map)).collect();
    n
}

fn check_import(name: &str) {
    let input = fixture(&format!("exchange/{name}.xml"));
    let model = import_oef(&input, &mut IdGen::new(7)).unwrap_or_else(|e| panic!("{name}: {e}"));
    let known = known_ids(&input);
    let beam = to_archimate_xml(&model);
    let a = normalize(xml::parse(&beam).unwrap(), &known, &mut HashMap::new());
    let expected = fixture(&format!("exchange/{name}-oef-import.archimate"));
    let e = normalize(xml::parse(&expected).unwrap(), &known, &mut HashMap::new());
    if a != e {
        if let Ok(dir) = std::env::var("OEF_DUMP") {
            std::fs::write(format!("{dir}/{name}-beam.txt"), format!("{a:#?}")).unwrap();
            std::fs::write(format!("{dir}/{name}-archi.txt"), format!("{e:#?}")).unwrap();
        }
    }
    assert_eq!(a, e, "{name}\n--- beam ---\n{beam}");
}

#[test]
fn import_matches_archi() {
    for (name, _) in CASES {
        check_import(name);
    }
}

#[test]
fn import_with_folders_matches_archi() {
    for (name, _) in CASES {
        check_import(&format!("{name}-folders"));
    }
}

/// Export then import keeps every concept (type, name, documentation, properties) and view.
#[test]
fn export_then_import_round_trips_notation() {
    let source = from_archimate_xml(&fixture("notation.archimate")).unwrap();
    let opts = OefExportOptions { folders: true, lang: Some("en".into()) };
    let xml_text = export_oef(&source, &opts);
    let back = import_oef(&xml_text, &mut IdGen::new(9)).unwrap();
    assert_eq!(back.common.id, source.common.id);
    assert_eq!(back.common.name, source.common.name);
    assert_eq!(back.elements().count(), source.elements().count());
    let or_junction = |x: &Element| x.common.extra_attrs.iter().any(|(k, v)| k == "type" && v == "or");
    for e in source.elements() {
        let b = back.element(&e.common.id).unwrap_or_else(|| panic!("{} lost", e.common.id));
        assert_eq!(b.kind, e.kind);
        assert_eq!(b.common.name, e.common.name);
        assert_eq!(b.common.documentation, e.common.documentation);
        assert_eq!(b.common.properties, e.common.properties);
        assert_eq!(or_junction(b), or_junction(e));
    }
    assert_eq!(back.relationships().count(), source.relationships().count());
    for r in source.relationships() {
        let b = back.relationships().find(|x| x.common.id == r.common.id).unwrap();
        assert_eq!((&b.kind, &b.source, &b.target, &b.common.name), (&r.kind, &r.source, &r.target, &r.common.name));
        assert_eq!(b.common.documentation, r.common.documentation);
        assert_eq!(b.common.properties, r.common.properties);
        for key in ["accessType", "strength", "directed"] {
            let get = |x: &Relationship| x.common.extra_attrs.iter().find(|(k, _)| k == key).cloned();
            assert_eq!(get(b), get(r), "{key} of {}", r.common.id);
        }
    }
    fn objects(objs: &[DiagramObject], out: &mut Vec<(String, String, Option<Bounds>)>) {
        for o in objs {
            out.push((o.common.id.clone(), o.kind.clone(), o.bounds));
            objects(&o.children, out);
        }
    }
    let views: Vec<_> = source.diagrams().collect();
    assert_eq!(back.diagrams().count(), views.len());
    for d in views {
        let b = back.diagrams().find(|x| x.common.id == d.common.id).unwrap();
        assert_eq!((&b.common.name, &b.viewpoint), (&d.common.name, &d.viewpoint));
        let (mut x, mut y) = (Vec::new(), Vec::new());
        objects(&d.children, &mut x);
        objects(&b.children, &mut y);
        assert_eq!(x, y, "view {}", d.common.id);
    }
    // Defaults are explicit after the import, so exporting again gives the same document.
    assert_eq!(export_oef(&back, &opts), xml_text);
}

#[test]
fn non_oef_input_is_rejected() {
    // An Archi model file: Archi's XSD validation (Xerces) reports this.
    let err = import_oef(&fixture("basic.archimate"), &mut IdGen::new(1)).unwrap_err();
    assert_eq!(err, OefError::NotOef("cvc-elt.1.a: Cannot find the declaration of element 'archimate:model'.".into()));
    assert_eq!(err.to_string(), "cvc-elt.1.a: Cannot find the declaration of element 'archimate:model'.");
    // Right element name, wrong namespace (the old 2.1 exchange format).
    let old = r#"<model xmlns="http://www.opengroup.org/xsd/archimate" identifier="m"><elements/></model>"#;
    assert!(matches!(import_oef(old, &mut IdGen::new(1)), Err(OefError::NotOef(_))));
    assert!(matches!(import_oef("not xml <", &mut IdGen::new(1)), Err(OefError::Xml(_))));
}

fn oef_doc(body: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><model xmlns="http://www.opengroup.org/xsd/archimate/3.0/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" identifier="id-m"><name>M</name>{body}</model>"#
    )
}

#[test]
fn importer_errors_use_archis_messages() {
    let err = |body: &str| import_oef(&oef_doc(body), &mut IdGen::new(1)).unwrap_err().to_string();
    assert_eq!(err(""), "No Elements found");
    assert_eq!(err(r#"<elements><element identifier="a" xsi:type="Foo"/></elements>"#), "Element for type: Foo not found.");
    let rel = |t: &str| format!(r#"<elements/><relationships><relationship identifier="r" source="x" target="y" xsi:type="{t}"/></relationships>"#);
    assert_eq!(err(&rel("Bar")), "Relation for type: Bar not found.");
    assert_eq!(err(&rel("Flow")), "Source Concept not found for id: x");
    let view = |nodes: &str| {
        format!(
            r#"<elements><element identifier="a" xsi:type="Goal"><name>G</name></element></elements><views><diagrams><view identifier="v" xsi:type="Diagram"><name>V</name>{nodes}</view></diagrams></views>"#
        )
    };
    assert_eq!(err(&view(r#"<node identifier="n" elementRef="zz" xsi:type="Element" x="0" y="0" w="1" h="1"/>"#)), "Element not found for id: zz");
    assert_eq!(err(&view(r#"<node identifier="n" elementRef="a" xsi:type="Element" x="0" y="0" w="1"/>"#)), "Co-ordinate value not found");
    assert_eq!(
        err(&view(r#"<node identifier="n" xsi:type="Label" x="0" y="0" w="1" h="1"><viewRef ref="nope"/></node>"#)),
        "View not found for reference: nope"
    );
    assert_eq!(
        err(&view(r#"<node identifier="n" elementRef="a" xsi:type="Element" x="0" y="0" w="1" h="1"/><connection identifier="c" xsi:type="Line" source="n" target="q"/>"#)),
        "Target concept not found for id: q"
    );
}

#[test]
fn import_reads_styles_junctions_viewpoints_and_languages() {
    let text = oef_doc(
        r#"<name xml:lang="de">Modell</name><name xml:lang="en">  Model
    name </name>
  <elements>
    <element identifier="j" xsi:type="OrJunction"><name /></element>
    <element identifier="a" xsi:type="BusinessActor"><name>A</name></element>
  </elements>
  <relationships>
    <relationship identifier="r" source="a" target="j" xsi:type="Access" accessType="Read" />
  </relationships>
  <views><diagrams>
    <view identifier="v" xsi:type="Diagram" viewpoint="Capability Map"><name>V</name>
      <node identifier="n" elementRef="a" xsi:type="Element" x="10" y="20" w="120" h="55">
        <style><fillColor r="1" g="2" b="3" a="50" /><lineColor r="255" g="0" b="0" a="100" />
          <font name="Arial" size="12.7" style="bold italic"><color r="0" g="0" b="255" /></font></style>
      </node>
    </view>
  </diagrams></views>"#,
    )
    .replace("<name>M</name>", "");
    let m = import_oef(&text, &mut IdGen::new(3)).unwrap();
    assert_eq!(m.common.name.as_deref(), Some("Model name"), "xml:lang=en wins, normalised");
    let j = m.element("j").unwrap();
    assert_eq!(j.kind, "Junction");
    assert_eq!(j.common.extra_attrs, vec![("type".to_string(), "or".to_string())]);
    let r = m.relationships().next().unwrap();
    assert_eq!(r.common.extra_attrs, vec![("accessType".to_string(), "1".to_string())]);
    let d = m.diagrams().next().unwrap();
    assert_eq!(d.viewpoint.as_deref(), Some("capability"));
    let n = &d.children[0];
    let get = |k: &str| n.common.extra_attrs.iter().find(|(x, _)| x == k).map(|(_, v)| v.as_str());
    assert_eq!(get("fillColor"), Some("#010203"));
    assert_eq!(get("alpha"), Some("128"));
    assert_eq!(get("lineColor"), Some("#ff0000"));
    assert_eq!(get("font"), Some("1|Arial|12.0|3|WINDOWS|1|0|0|0|0|700|1|0|0|1|0|0|0|0|Arial"));
    assert_eq!(get("fontColor"), Some("#0000ff"));
    // Exported again, the explicit values come back.
    let out = export_oef(&m, &OefExportOptions::default());
    assert!(out.contains("<element identifier=\"j\" xsi:type=\"OrJunction\">"));
    assert!(out.contains("viewpoint=\"Capability Map\""));
    assert!(out.contains("<fillColor r=\"1\" g=\"2\" b=\"3\" a=\"50\" />"));
    assert!(out.contains("<font name=\"Arial\" size=\"12\" style=\"bold italic\">"));
    assert!(out.contains("accessType=\"Read\""));
}

#[test]
fn minimal_document_gives_the_default_folders() {
    let m = import_oef(
        r#"<model xmlns="http://www.opengroup.org/xsd/archimate/3.0/"><elements/></model>"#,
        &mut IdGen::new(5),
    )
    .unwrap();
    assert_eq!(m.folders.len(), 9);
    assert!(m.folders.iter().all(|f| f.items.is_empty() && f.folders.is_empty()));
    let out = export_oef(&m, &OefExportOptions { folders: true, lang: None });
    assert!(out.contains("<name />"));
    assert!(!out.contains("<views>") && !out.contains("<elements>") && !out.contains("<organizations>"));
}
