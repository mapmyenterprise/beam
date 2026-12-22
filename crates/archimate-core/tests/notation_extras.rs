//! Notation details against real Archi (tests/build-fixture-notation-extras.ajs writes
//! tests/fixtures/notation-extras.archimate and Archi's renderings of its views): And/Or junctions
//! (backlog 96), note and group border types (101), stored versus derived line colours (106),
//! legends (100) and the relationship attributes (95).

use archimate_core::edit::Editor;
use archimate_core::query;
use archimate_core::view::{render_view, RenderNode, RenderView};
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};

const EXTRAS: &str = include_str!("../../../tests/fixtures/notation-extras.archimate");

fn model() -> Model {
    from_archimate_xml(EXTRAS).unwrap()
}

fn view(m: &Model, name: &str) -> RenderView {
    let d = m.diagrams().find(|d| d.common.name.as_deref() == Some(name)).unwrap_or_else(|| panic!("no view {name}"));
    render_view(m, d)
}

fn node<'a>(v: &'a RenderView, name: &str) -> &'a RenderNode {
    v.nodes.iter().find(|n| n.name == name).unwrap_or_else(|| panic!("no figure {name}"))
}

/// Attribute order carries no meaning in XML; compare attributes as sorted lists.
fn normalize(mut n: Node) -> Node {
    n.attrs.sort();
    n.text = n.text.replace("\r\n", "\n");
    n.children = n.children.into_iter().map(normalize).collect();
    n
}

fn assert_same_xml(actual: &str, expected: &str) {
    let (a, e) = (normalize(xml::parse(actual).unwrap()), normalize(xml::parse(expected).unwrap()));
    assert_eq!(a, e, "\n--- actual ---\n{actual}");
}

/// Lossless: junction types, border types, `deriveElementLineColor` and `legend` features and the
/// relationship attributes come back exactly as Archi wrote them.
#[test]
fn write_reproduces_archi_output() {
    assert_same_xml(&to_archimate_xml(&model()), EXTRAS);
}

#[test]
fn junction_type_reaches_the_renderer() {
    let m = model();
    let v = view(&m, "Junctions");
    for (name, ty) in
        [("And 15", "and"), ("Or 15", "or"), ("And 30", "and"), ("Or 30", "or"), ("And red", "and"), ("Or red", "or"), ("Or blue line", "or"), ("Or split", "or")]
    {
        assert_eq!(node(&v, name).junction_type, ty, "{name}");
    }
    // Other figures carry no junction type.
    assert_eq!(node(&v, "Start").junction_type, "");
}

/// Backlog 101: `borderType` reaches the renderer, and the inspector's edits write what Archi
/// writes (absent at the default), for a multi-selection in one undo step.
#[test]
fn border_types_as_archi_writes_them() {
    let m = model();
    let v = view(&m, "Borders");
    for (name, border) in [("Dog Ear", 0), ("Rectangle filled", 1), ("None filled", 2), ("Tabbed", 0)] {
        assert_eq!(node(&v, name).border_type, border, "{name}");
    }
    let xml_text = to_archimate_xml(&m);
    let border = |xml_text: &str, id: &str| written(xml_text, id).into_iter().find(|(k, _)| k == "borderType").map(|(_, v)| v);
    let of = |kind: &str, border: u8| v.nodes.iter().find(|n| n.kind == kind && n.border_type == border).unwrap().id.clone();
    let (dog, rect, none) = (of("Note", 0), of("Note", 1), of("Note", 2));
    let (tab, group_rect) = (of("Group", 0), of("Group", 1));
    // As Archi wrote them.
    assert_eq!(border(&xml_text, &dog), None);
    assert_eq!(border(&xml_text, &rect).as_deref(), Some("1"));
    assert_eq!(border(&xml_text, &none).as_deref(), Some("2"));
    assert_eq!(border(&xml_text, &group_rect).as_deref(), Some("1"));

    let mut ed = Editor::new(model(), 21);
    let notes = [dog.clone(), rect.clone(), none.clone()];
    ed.set_attributes(&notes, "borderType", Some("2")).unwrap();
    for id in &notes {
        assert_eq!(border(&to_archimate_xml(ed.model()), id).as_deref(), Some("2"));
    }
    ed.set_attributes(&notes, "borderType", Some("0")).unwrap();
    for id in &notes {
        assert_eq!(border(&to_archimate_xml(ed.model()), id), None);
    }
    assert_eq!(ed.undo().as_deref(), Some("Border Type"));
    assert_eq!(ed.undo().as_deref(), Some("Border Type"));
    assert_eq!(to_archimate_xml(ed.model()), xml_text, "one undo step each");
    // Groups have no "None" (2); a figure without a border type is refused.
    assert!(ed.set_attributes(std::slice::from_ref(&tab), "borderType", Some("2")).is_err());
    ed.set_attributes(&[tab.clone(), group_rect], "borderType", Some("1")).unwrap();
    assert_eq!(border(&to_archimate_xml(ed.model()), &tab).as_deref(), Some("1"));
    let element = node(&v, "Inside").id.clone();
    assert!(ed.set_attributes(&[element], "borderType", Some("1")).is_err());
}

/// Backlog 106: a stored `lineColor` counts only when the feature `deriveElementLineColor` is
/// `false`; at its default (true) Archi writes no feature.
#[test]
fn stored_and_derived_line_colours() {
    let m = model();
    let v = view(&m, "Line colours");
    let show = |v: &RenderView, name: &str| {
        let n = node(v, name);
        (n.line_color.clone(), n.derive_line_color)
    };
    let red = Some("#ff0000".to_string());
    assert_eq!(show(&v, "Red stored, derived"), (red.clone(), true));
    assert_eq!(show(&v, "Red stored, not derived"), (red.clone(), false));
    assert_eq!(show(&v, "None stored, not derived"), (None, false));
    assert_eq!(show(&v, "Group: red stored, derived"), (red.clone(), true));
    assert_eq!(show(&v, "Note: red stored, not derived"), (red, false));
    let j = view(&m, "Junctions");
    assert_eq!(show(&j, "Or no line colour"), (None, false));
    assert_eq!(node(&j, "Or wide").line_width, 3);

    // Beam's edits: the first actor turned into the second, and back.
    let feature = |ed: &Editor, id: &str| {
        let text = to_archimate_xml(ed.model());
        find(&xml::parse(&text).unwrap(), id).unwrap().children.into_iter().find(|c| c.attr("name") == Some("deriveElementLineColor"))
    };
    let (derived, stored) = (node(&v, "Red stored, derived").id.clone(), node(&v, "Red stored, not derived").id.clone());
    let mut ed = Editor::new(model(), 22);
    let before = to_archimate_xml(ed.model());
    let archi = feature(&ed, &stored);
    assert!(archi.is_some());
    assert_eq!(feature(&ed, &derived), None);
    ed.set_appearance(std::slice::from_ref(&derived), "deriveElementLineColor", Some("false")).unwrap();
    assert_eq!(feature(&ed, &derived), archi);
    ed.set_appearance(&[derived.clone(), stored.clone()], "deriveElementLineColor", Some("true")).unwrap();
    assert_eq!((feature(&ed, &derived), feature(&ed, &stored)), (None, None));
    assert_eq!(ed.undo().as_deref(), Some("Derive line colour"));
    assert_eq!(ed.undo().as_deref(), Some("Derive line colour"));
    assert_eq!(to_archimate_xml(ed.model()), before);
}

fn concept_id(m: &Model, name: &str) -> String {
    m.elements()
        .map(|e| (&e.common.name, &e.common.id))
        .chain(m.relationships().map(|r| (&r.common.name, &r.common.id)))
        .find(|(n, _)| n.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no concept {name}"))
        .1
        .clone()
}

fn find(n: &Node, id: &str) -> Option<Node> {
    if n.attr("id") == Some(id) {
        return Some(n.clone());
    }
    n.children.iter().find_map(|c| find(c, id))
}

/// The written XML element of an object, without `id` and `name` (attributes sorted).
fn written(xml_text: &str, id: &str) -> Vec<(String, String)> {
    let n = find(&xml::parse(xml_text).unwrap(), id).unwrap();
    let mut attrs: Vec<(String, String)> = n.attrs.into_iter().filter(|(k, _)| k != "id" && k != "name").collect();
    attrs.sort();
    attrs
}

/// Backlog 95: the inspector's attribute edits write exactly what Archi writes (the attribute
/// absent at its default), and several relationships change in one undo step.
#[test]
fn relationship_and_junction_attributes_as_archi_writes_them() {
    let archi = model();
    let archi_xml = to_archimate_xml(&archi);
    let mut ed = Editor::new(model(), 11);
    // (edited in Beam, key, value, Archi's concept with that value)
    let cases = [
        ("Attr access write", "accessType", Some("1"), "Attr access read"),
        ("Attr access write", "accessType", Some("2"), "Attr access access"),
        ("Attr access write", "accessType", Some("3"), "Attr access readwrite"),
        ("Attr access read", "accessType", Some("0"), "Attr access write"),
        ("Attr access readwrite", "accessType", None, "Attr access write"),
        ("Attr influence plain", "strength", Some("++"), "Attr influence strong"),
        ("Attr influence strong", "strength", Some(""), "Attr influence plain"),
        ("Attr association plain", "directed", Some("true"), "Attr association directed"),
        ("Attr association directed", "directed", Some("false"), "Attr association plain"),
        ("Attr junction and", "type", Some("or"), "Attr junction or"),
        ("Attr junction or", "type", Some("and"), "Attr junction and"),
    ];
    for (edited, key, value, like) in cases {
        let id = concept_id(&archi, edited);
        ed.set_attributes(std::slice::from_ref(&id), key, value).unwrap();
        let beam = written(&to_archimate_xml(ed.model()), &id);
        let expected = written(&archi_xml, &concept_id(&archi, like));
        assert_eq!(beam, expected, "{edited}: {key} = {value:?} should be written like {like}");
        // Archi's command labels (AccessRelationshipSection_5, …).
        let label = match key {
            "accessType" => "Access Type",
            "strength" => "Strength",
            "directed" => "Directed",
            _ => "Junction Type",
        };
        assert_eq!(ed.undo().as_deref(), Some(label));
    }
    assert_eq!(to_archimate_xml(ed.model()), archi_xml, "every edit undone");

    // A multi-selection: one step for all four access relationships; the read one has the value
    // already and is left out (Archi's EObjectFeatureCommand cannot execute then).
    let access: Vec<String> =
        ["Attr access write", "Attr access read", "Attr access access", "Attr access readwrite"].iter().map(|n| concept_id(&archi, n)).collect();
    ed.set_attributes(&access, "accessType", Some("1")).unwrap();
    let read = written(&archi_xml, &concept_id(&archi, "Attr access read"));
    for id in &access {
        assert_eq!(written(&to_archimate_xml(ed.model()), id), read);
    }
    assert_eq!(query::inspect(ed.model(), &access[0]).unwrap().access_type, Some(1));
    assert_eq!(ed.undo().as_deref(), Some("Access Type"));
    assert_eq!(to_archimate_xml(ed.model()), archi_xml, "one undo step restores all four");

    // Nothing to change, a wrong type or a bad value is refused.
    assert!(ed.set_attributes(&access[1..2], "accessType", Some("1")).is_err());
    assert!(ed.set_attributes(&[concept_id(&archi, "Attr influence plain")], "accessType", Some("1")).is_err());
    assert!(ed.set_attributes(&access[..1], "accessType", Some("7")).is_err());
    assert!(ed.set_attributes(&[concept_id(&archi, "Attr association plain")], "directed", Some("yes")).is_err());

    // What the inspector shows.
    let show = |name: &str| query::inspect(&archi, &concept_id(&archi, name)).unwrap();
    assert_eq!(show("Attr access write").access_type, Some(0));
    assert_eq!(show("Attr access readwrite").access_type, Some(3));
    assert_eq!(show("Attr influence strong").strength.as_deref(), Some("++"));
    assert_eq!(show("Attr influence plain").strength.as_deref(), Some(""));
    assert_eq!(show("Attr association directed").directed, Some(true));
    assert_eq!(show("Attr association plain").directed, Some(false));
    assert_eq!(show("Attr junction or").junction_type.as_deref(), Some("or"));
    assert_eq!(show("Attr junction and").junction_type.as_deref(), Some("and"));
    assert_eq!(show("Attr process").access_type, None);

    // For the Archi probe (tests/probe-notation-extras.ajs): every attribute changed by Beam.
    if let Ok(dir) = std::env::var("NOTATION_DUMP") {
        let mut ed = Editor::new(model(), 12);
        for (name, key, value) in [
            ("Attr access write", "accessType", "3"),
            ("Attr access read", "accessType", "0"),
            ("Attr access access", "accessType", "1"),
            ("Attr access readwrite", "accessType", "2"),
            ("Attr influence plain", "strength", "+5"),
            ("Attr influence strong", "strength", ""),
            ("Attr association plain", "directed", "true"),
            ("Attr association directed", "directed", "false"),
            ("Attr junction and", "type", "or"),
            ("Attr junction or", "type", "and"),
        ] {
            ed.set_attributes(&[concept_id(&archi, name)], key, Some(value)).unwrap();
        }
        std::fs::write(format!("{dir}/notation-attributes.archimate"), to_archimate_xml(ed.model())).unwrap();
    }
}
