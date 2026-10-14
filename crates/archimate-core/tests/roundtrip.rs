//! Round-trip tests against fixtures written by real Archi (see tests/build-fixture-basic.ajs).

use archimate_core::view::render_view;
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

/// Attribute order carries no meaning in XML; compare attributes as sorted lists.
fn normalize(mut n: Node) -> Node {
    n.attrs.sort();
    n.children = n.children.into_iter().map(normalize).collect();
    n
}

#[test]
fn reads_basic_fixture() {
    let m = from_archimate_xml(BASIC).unwrap();
    assert_eq!(m.common.name.as_deref(), Some("Fixture Basic"));
    assert_eq!(m.version.as_deref(), Some("5.0.0"));
    assert_eq!(m.elements().count(), 13);
    assert_eq!(m.relationships().count(), 9);
    assert_eq!(m.diagrams().count(), 2);

    let actor = m.elements().find(|e| e.common.name.as_deref() == Some("Customer")).unwrap();
    assert_eq!(actor.kind, "BusinessActor");
    assert_eq!(actor.common.documentation.as_deref(), Some("Line one\nLine two & <special> \"chars\""));
}

#[test]
fn write_reproduces_archi_output() {
    let m = from_archimate_xml(BASIC).unwrap();
    let out = to_archimate_xml(&m);
    let expected = normalize(xml::parse(BASIC).unwrap());
    let actual = normalize(xml::parse(&out).unwrap());
    assert_eq!(actual, expected, "\n--- written ---\n{out}");
}

#[test]
fn model_survives_round_trip() {
    let m = from_archimate_xml(BASIC).unwrap();
    let again = from_archimate_xml(&to_archimate_xml(&m)).unwrap();
    assert_eq!(again, m);
}

#[test]
fn renders_nested_and_bendpoints() {
    let m = from_archimate_xml(BASIC).unwrap();
    let main = m.diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap();
    let r = render_view(&m, main);

    // "Shop App" is nested in "App Server" at (40,300) with relative bounds (20,40).
    let app = r.nodes.iter().find(|n| n.name == "Shop App").unwrap();
    assert_eq!((app.x, app.y, app.depth), (60.0, 340.0, 1));

    let note = r.nodes.iter().find(|n| n.kind == "Note").unwrap();
    assert_eq!(note.name, "A note with\ntwo lines");

    // Realization Shop App → Order Service has two bendpoints → 4 points.
    let real = r.connections.iter().find(|c| c.relationship_kind.as_deref() == Some("RealizationRelationship")).unwrap();
    assert_eq!(real.points.len(), 4);
    // 7 connections, but Composition App Server -> Runtime is hidden (Runtime is nested in App Server).
    assert_eq!(r.connections.len(), 6);
    assert!(r.connections.iter().all(|c| c.relationship_kind.as_deref() != Some("CompositionRelationship")));
}

/// Connections that start on connections are nested `<sourceConnection>` elements in Archi's file
/// (before the bendpoints); Beam keeps them flat and must write the same nesting again.
#[test]
fn nested_source_connections_round_trip() {
    let xml_in = include_str!("../../../tests/fixtures/conn-from-conn.archimate");
    let m = from_archimate_xml(xml_in).unwrap();
    let out = to_archimate_xml(&m);
    assert_eq!(normalize(xml::parse(&out).unwrap()), normalize(xml::parse(xml_in).unwrap()), "\n--- written ---\n{out}");
    assert_eq!(from_archimate_xml(&out).unwrap(), m);
}
