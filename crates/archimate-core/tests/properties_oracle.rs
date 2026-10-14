//! Documentation, properties, purpose and names against real Archi: the same edits made with
//! jArchi (tests/build-fixture-properties.ajs) must give the same file
//! (tests/fixtures/expected/properties-edits.archimate). Also bendpoint maths and appearance.

use archimate_core::edit::Editor;
use archimate_core::query::{self, SearchQuery};
use archimate_core::view::render_view;
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");
const EXPECTED: &str = include_str!("../../../tests/fixtures/expected/properties-edits.archimate");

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

fn editor() -> Editor {
    Editor::new(from_archimate_xml(BASIC).unwrap(), 7)
}

fn element_id(m: &Model, name: &str) -> String {
    m.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

fn view_id(m: &Model, name: &str) -> String {
    m.diagrams().find(|d| d.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

/// The edits of tests/build-fixture-properties.ajs, one undo step each.
fn apply_fixture_edits(ed: &mut Editor) -> usize {
    let m = ed.model().clone();
    let customer = element_id(&m, "Customer");
    let app = element_id(&m, "Shop App");
    let realization = m
        .relationships()
        .find(|r| r.kind == "RealizationRelationship" && r.source == app)
        .unwrap()
        .common
        .id
        .clone();
    let main_view = view_id(&m, "Main View");
    let (order, buyer, sales) = (element_id(&m, "Order"), element_id(&m, "Buyer"), element_id(&m, "Sales"));

    let mut steps = 0;
    let mut step = |r: Result<(), archimate_core::edit::EditError>| {
        r.unwrap();
        steps += 1;
    };
    step(ed.set_documentation(&customer, "Buys things.\nSecond line"));
    step(ed.add_property(&customer, None, "Owner", "Sales"));
    step(ed.add_property(&customer, None, "Priority", ""));
    step(ed.add_property(&customer, None, "Owner", "Marketing"));
    step(ed.add_property(&customer, None, "", "x"));
    step(ed.add_property(&realization, None, "Status", "approved"));
    step(ed.set_documentation(&main_view, "Overview"));
    step(ed.add_property(&main_view, None, "Audience", "Architects"));
    step(ed.set_purpose("Testing properties"));
    step(ed.add_property(&m.common.id, None, "Version", "1.0"));
    step(ed.set_documentation(&order, "temp"));
    step(ed.set_documentation(&order, ""));
    step(ed.rename(&buyer, ""));
    step(ed.add_property(&sales, None, "A", "1"));
    step(ed.add_property(&sales, None, "B", "2"));
    step(ed.add_property(&sales, None, "C", "3"));
    step(ed.remove_properties(&sales, &[1]));
    steps
}

#[test]
fn property_edits_match_archi() {
    let mut ed = editor();
    let steps = apply_fixture_edits(&mut ed);
    assert_same_xml(&to_archimate_xml(ed.model()), EXPECTED);

    for _ in 0..steps {
        ed.undo().unwrap();
    }
    assert_same_xml(&to_archimate_xml(ed.model()), BASIC);
    assert!(!ed.history().dirty);
    for _ in 0..steps {
        ed.redo().unwrap();
    }
    assert_same_xml(&to_archimate_xml(ed.model()), EXPECTED);
}

#[test]
fn property_key_value_and_move() {
    let mut ed = editor();
    let id = element_id(ed.model(), "Customer");
    ed.add_property(&id, None, "a", "1").unwrap();
    ed.add_property(&id, None, "b", "2").unwrap();
    ed.add_property(&id, Some(0), "first", "").unwrap();
    ed.set_property_key(&id, 1, "A").unwrap();
    ed.set_property_value(&id, 2, "two").unwrap();
    ed.move_property(&id, 2, 0).unwrap();
    let keys: Vec<_> = ed.properties(&id).unwrap().into_iter().map(|p| (p.key, p.value)).collect();
    assert_eq!(
        keys,
        vec![
            (Some("b".into()), Some("two".into())),
            (Some("first".into()), None),
            (Some("A".into()), Some("1".into())),
        ]
    );
    assert_eq!(ed.history().undo.as_deref(), Some("Move Property"));
    // No-op edits are not undo steps.
    assert!(ed.set_property_value(&id, 0, "two").is_err());
    assert!(ed.move_property(&id, 0, 9).is_err());
}

#[test]
fn search_and_inspect() {
    let mut ed = editor();
    let customer = element_id(ed.model(), "Customer");
    ed.set_documentation(&customer, "Pays by invoice").unwrap();
    ed.add_property(&customer, None, "Owner", "Sales dept").unwrap();
    let m = ed.model();

    let q = |text: &str, scope: &str, key: Option<&str>| SearchQuery {
        text: text.into(),
        in_name: true,
        in_documentation: true,
        in_properties: true,
        property_key: key.map(str::to_string),
        scope: scope.into(),
    };
    let names = |hits: Vec<query::Hit>| hits.into_iter().map(|h| (h.name, h.matched)).collect::<Vec<_>>();

    assert_eq!(names(query::search(m, &q("invoice", "all", None))), vec![("Customer".to_string(), "documentation")]);
    // "Sales" is a Capability's name and a property value of Customer.
    let sales = names(query::search(m, &q("sales", "all", None)));
    assert!(sales.contains(&("Sales".to_string(), "name")) && sales.contains(&("Customer".to_string(), "property")));
    assert_eq!(names(query::search(m, &q("sales", "strategy", None))), vec![("Sales".to_string(), "name")]);
    // Property key filter alone lists everything carrying the key.
    assert_eq!(names(query::search(m, &q("", "all", Some("Owner")))), vec![("Customer".to_string(), "")]);
    assert_eq!(names(query::search(m, &q("view", "views", None))).len(), 2);
    assert!(query::property_keys(m).contains(&"Owner".to_string()));

    let i = query::inspect(m, &customer).unwrap();
    assert_eq!((i.category, i.documentation.as_str(), i.properties.len()), ("element", "Pays by invoice", 1));
    assert!(!i.relations.is_empty() && !i.views.is_empty());
    assert_eq!(query::inspect(m, &m.common.id).unwrap().category, "model");
}

#[test]
fn bendpoints_land_where_they_are_dropped() {
    let mut ed = editor();
    let view = view_id(ed.model(), "Main View");
    let conn = {
        let d = ed.model().diagrams().find(|d| d.common.id == view).unwrap();
        render_view(ed.model(), d).connections[0].id.clone()
    };
    let points = |ed: &Editor| {
        let d = ed.model().diagrams().find(|d| d.common.id == view).unwrap();
        render_view(ed.model(), d).connections.into_iter().find(|c| c.id == conn).unwrap().points
    };
    let straight = points(&ed);
    assert_eq!(straight.len(), 2);

    ed.create_bendpoint(&conn, 0, 333, 444).unwrap();
    assert_eq!(points(&ed)[1], (333.0, 444.0));
    ed.create_bendpoint(&conn, 1, 500, 100).unwrap();
    ed.move_bendpoint(&conn, 0, 300, 400).unwrap();
    let p = points(&ed);
    assert_eq!((p.len(), p[1], p[2]), (4, (300.0, 400.0), (500.0, 100.0)));
    assert_eq!(ed.history().undo.as_deref(), Some("Move Bendpoint"));

    ed.delete_bendpoint(&conn, 1).unwrap();
    assert_eq!(points(&ed).len(), 3);
    ed.clear_bendpoints(&conn).unwrap();
    assert_eq!(points(&ed), straight);
    for _ in 0..5 {
        ed.undo().unwrap();
    }
    assert_same_xml(&to_archimate_xml(ed.model()), BASIC);
}

#[test]
fn appearance_sets_and_resets_attributes() {
    let mut ed = editor();
    let view = view_id(ed.model(), "Main View");
    let node = {
        let d = ed.model().diagrams().find(|d| d.common.id == view).unwrap();
        render_view(ed.model(), d).nodes.into_iter().find(|n| n.name == "Customer").unwrap().id
    };
    ed.set_appearance(&[node.clone()], "fillColor", Some("#ff0000")).unwrap();
    ed.set_appearance(&[node.clone()], "type", Some("1")).unwrap();
    let xml = to_archimate_xml(ed.model());
    assert!(xml.contains(r##"fillColor="#ff0000""##) && xml.contains(r#"type="1""#), "{xml}");
    ed.set_appearance(&[node.clone()], "fillColor", None).unwrap();
    assert!(!to_archimate_xml(ed.model()).contains("#ff0000"));
    assert!(ed.set_appearance(&[node], "bogus", Some("1")).is_err());
    for _ in 0..3 {
        ed.undo().unwrap();
    }
    assert_same_xml(&to_archimate_xml(ed.model()), BASIC);
}
