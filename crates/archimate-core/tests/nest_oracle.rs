//! Nesting (reparent) and ARM against real Archi: tests/build-fixture-nesting.ajs makes Archi move
//! objects between containers in basic.archimate (and replays the ARM dialog's outcome); Beam must
//! write the same XML tree, and undo/redo must be exact.

use archimate_core::arm::{self, NEW_RELATION_KINDS};
use archimate_core::edit::{EditError, Editor};
use archimate_core::index::{Indexed, ModelIndex};
use archimate_core::rules::Rules;
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml, DiagramObject, Model};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");
const CHOICES: &str = include_str!("../../../tests/fixtures/expected/nest-arm-choices.txt");

fn normalize(mut n: Node) -> Node {
    n.attrs.sort();
    n.children = n.children.into_iter().map(normalize).collect();
    n
}

/// Ids in `xml` that `base` doesn't have, in order of first appearance.
fn new_ids(xml: &str, base: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, _) in xml.match_indices("\"id-") {
        let id: String = xml[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        if !base.contains(&id) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// Compare as XML trees; ids Beam generated are mapped onto the ones Archi generated, by position.
fn assert_same_xml(actual: &str, expected: &str) {
    let (ours, theirs) = (new_ids(actual, BASIC), new_ids(expected, BASIC));
    assert_eq!(ours.len(), theirs.len(), "new ids: Beam {ours:?}, Archi {theirs:?}\n--- actual ---\n{actual}");
    let mut mapped = actual.to_string();
    for (o, t) in ours.iter().zip(&theirs) {
        mapped = mapped.replace(o.as_str(), t);
    }
    let (a, e) = (normalize(xml::parse(&mapped).unwrap()), normalize(xml::parse(expected).unwrap()));
    assert_eq!(a, e, "\n--- actual ---\n{mapped}");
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

fn find(objs: &[DiagramObject], pred: &dyn Fn(&DiagramObject) -> bool) -> Option<String> {
    objs.iter().find_map(|o| if pred(o) { Some(o.common.id.clone()) } else { find(&o.children, pred) })
}

/// Diagram object in view `view` showing the element called `name`.
fn object_id(m: &Model, view: &str, name: &str) -> String {
    let el = element_id(m, name);
    let d = m.diagrams().find(|d| d.common.name.as_deref() == Some(view)).unwrap();
    find(&d.children, &|o| o.archimate_element.as_deref() == Some(el.as_str())).unwrap()
}

fn check_scenario(expected: &str, action: impl FnOnce(&mut Editor)) {
    let mut ed = editor();
    action(&mut ed);
    assert_same_xml(&to_archimate_xml(ed.model()), expected);
    assert_eq!(ed.history().undo.as_deref(), Some("Move"));

    ed.undo().unwrap();
    assert_same_xml(&to_archimate_xml(ed.model()), BASIC);
    assert!(!ed.history().dirty);

    ed.redo().unwrap();
    assert_same_xml(&to_archimate_xml(ed.model()), expected);
}

#[test]
fn nest_into_group_matches_archi() {
    check_scenario(include_str!("../../../tests/fixtures/expected/nest-into-group.archimate"), |ed| {
        let m = ed.model();
        let d = m.diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap();
        let group = find(&d.children, &|o| o.kind == "Group").unwrap();
        let customer = object_id(m, "Main View", "Customer");
        let created = ed.nest(&group, &[(customer, 20, 30)], &[]).unwrap();
        assert!(created.is_empty());
    });
}

#[test]
fn nest_with_new_relationship_matches_archi() {
    check_scenario(include_str!("../../../tests/fixtures/expected/nest-arm-new.archimate"), |ed| {
        let m = ed.model();
        let customer = object_id(m, "Main View", "Customer");
        let order = object_id(m, "Main View", "Place Order");
        let options = ed.nesting_options(&customer, &[element_id(m, "Place Order")]);
        assert_eq!(options, vec![(element_id(m, "Place Order"), vec!["AssignmentRelationship"])]);
        let created = ed.nest(&customer, &[(order.clone(), 10, 20)], &[(order, "AssignmentRelationship".into())]).unwrap();
        assert_eq!(created.len(), 1);
    });
}

#[test]
fn nest_adds_connection_for_existing_relationship_like_archi() {
    check_scenario(include_str!("../../../tests/fixtures/expected/nest-arm-existing.archimate"), |ed| {
        let m = ed.model();
        let sales = object_id(m, "Second View", "Sales");
        let goal = object_id(m, "Second View", "Grow Revenue");
        // The dialog would offer Realization; the scenario declines it ("None").
        assert_eq!(ed.nesting_options(&sales, &[element_id(m, "Grow Revenue")])[0].1, vec!["RealizationRelationship"]);
        ed.nest(&sales, &[(goal, 10, 30)], &[]).unwrap();
    });
}

#[test]
fn unnest_matches_archi() {
    check_scenario(include_str!("../../../tests/fixtures/expected/unnest-runtime.archimate"), |ed| {
        let m = ed.model();
        let view = view_id(m, "Main View");
        let runtime = object_id(m, "Main View", "Runtime");
        ed.nest(&view, &[(runtime, 480, 560)], &[]).unwrap();
    });
}

/// The dialog lists the default new-relation types Archi accepts between parent and child, in
/// `RELATION_KEYMAP` order (Archi tried each with createRelationship).
#[test]
fn offered_types_match_archi() {
    let m = from_archimate_xml(BASIC).unwrap();
    let rules = Rules::new(&m);
    let ix = ModelIndex::build(&m);
    let at = Indexed { model: &m, index: &ix };
    let mut checked = 0;
    for line in CHOICES.lines().filter(|l| !l.trim().is_empty()) {
        let parts: Vec<&str> = line.trim_end().split('|').collect();
        let (p, c) = (element_id(&m, parts[0]), element_id(&m, parts[1]));
        let archi: Vec<String> =
            parts[2].split(',').filter(|s| !s.is_empty()).map(|s| format!("{}{}Relationship", &s[..1].to_uppercase(), &s[1..])).collect();
        let valid: Vec<String> =
            NEW_RELATION_KINDS.iter().filter(|k| rules.check(&p, &c, k).is_ok()).map(|k| k.to_string()).collect();
        assert_eq!(valid, archi, "{line}");

        // The dialog only opens if no relationship of an offered type exists yet.
        let blocked = m.relationships().any(|r| r.source == p && r.target == c && NEW_RELATION_KINDS.contains(&r.kind.as_str()));
        let offered: Vec<String> = arm::offered_kinds(at, &p, &c).into_iter().map(String::from).collect();
        assert_eq!(offered, if blocked { vec![] } else { valid }, "{line}");
        checked += 1;
    }
    assert_eq!(checked, 9);
    // Customer -> Buyer already has an Assignment, App Server -> Runtime a Composition.
    assert!(arm::offered_kinds(at, &element_id(&m, "Customer"), &element_id(&m, "Buyer")).is_empty());
    assert!(arm::offered_kinds(at, &element_id(&m, "App Server"), &element_id(&m, "Runtime")).is_empty());
}

#[test]
fn create_and_add_into_element_offer_arm() {
    let mut ed = editor();
    let m = ed.model();
    let server = object_id(m, "Main View", "App Server");
    assert_eq!(
        ed.nesting_options_for_new(&server, "SystemSoftware"),
        vec!["CompositionRelationship", "AggregationRelationship", "AssignmentRelationship", "RealizationRelationship"]
    );
    assert!(ed.nesting_options_for_new(&server, "Junction").is_empty());

    let c = ed.create_element(&server, "SystemSoftware", "DB", 200, 110, None, Some("AssignmentRelationship")).unwrap();
    let m = ed.model();
    let rel = m.relationships().find(|r| r.target == *c.concept.as_ref().unwrap()).unwrap();
    assert_eq!((rel.kind.as_str(), rel.source.as_str()), ("AssignmentRelationship", element_id(m, "App Server").as_str()));
    assert_eq!(ed.history().undo.as_deref(), Some("New System Software"));
    ed.undo();
    assert_eq!(normalize(xml::parse(&to_archimate_xml(ed.model())).unwrap()), normalize(xml::parse(BASIC).unwrap()));

    let sales = object_id(ed.model(), "Second View", "Sales");
    let goal = element_id(ed.model(), "Grow Revenue");
    let added = ed.add_to_view(&sales, &goal, 10, 10, None).unwrap();
    // The existing Influence gets its connection, as when dragging from Archi's model tree.
    let d = ed.model().diagrams().find(|d| d.common.name.as_deref() == Some("Second View")).unwrap();
    let sales_obj = d.children.iter().find(|o| o.common.id == sales).unwrap();
    assert!(sales_obj.source_connections.iter().any(|c| c.target == added.diagram));
}

#[test]
fn invalid_nesting_is_rejected_and_changes_nothing() {
    let mut ed = editor();
    let m = ed.model();
    let d = m.diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap();
    let note = find(&d.children, &|o| o.kind == "Note").unwrap();
    let junction_el = m.elements().find(|e| e.kind == "Junction").unwrap().common.id.clone();
    let junction = find(&d.children, &|o| o.archimate_element.as_deref() == Some(junction_el.as_str())).unwrap();
    let server = object_id(m, "Main View", "App Server");
    let shop = object_id(m, "Main View", "Shop App");
    let customer = object_id(m, "Main View", "Customer");
    let sales = object_id(m, "Second View", "Sales");
    let buyer = object_id(m, "Main View", "Buyer");

    let invalid = |id: &str| EditError::InvalidParent { id: id.to_string() };
    assert_eq!(ed.nest(&note, &[(customer.clone(), 0, 0)], &[]).unwrap_err(), invalid(&note));
    assert_eq!(ed.nest(&junction, &[(customer.clone(), 0, 0)], &[]).unwrap_err(), invalid(&junction));
    assert_eq!(ed.nest(&shop, &[(server.clone(), 0, 0)], &[]).unwrap_err(), invalid(&shop), "into own child");
    assert_eq!(ed.nest(&server, &[(server.clone(), 0, 0)], &[]).unwrap_err(), invalid(&server), "into itself");
    assert_eq!(ed.nest(&sales, &[(customer.clone(), 0, 0)], &[]).unwrap_err(), invalid(&sales), "other view");
    // Customer -> Buyer already has an Assignment, so the dialog offers nothing.
    assert_eq!(
        ed.nest(&customer, &[(buyer.clone(), 0, 0)], &[(buyer, "AssignmentRelationship".into())]).unwrap_err(),
        EditError::NotOffered { kind: "AssignmentRelationship".into() }
    );
    assert!(ed.history().undo.is_none());
    assert_eq!(normalize(xml::parse(&to_archimate_xml(ed.model())).unwrap()), normalize(xml::parse(BASIC).unwrap()));
}

#[test]
fn nesting_clamps_negative_positions_inside_containers() {
    let mut ed = editor();
    let m = ed.model();
    let server = object_id(m, "Main View", "App Server");
    let customer = object_id(m, "Main View", "Customer");
    ed.nest(&server, &[(customer.clone(), -15, 30)], &[]).unwrap();
    let d = ed.model().diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap();
    let server_obj = d.children.iter().find(|o| o.common.id == server).unwrap();
    let moved = server_obj.children.last().unwrap();
    assert_eq!((moved.common.id.as_str(), moved.bounds.unwrap().x, moved.bounds.unwrap().y), (customer.as_str(), 0, 30));
}

/// Archi's `targetConnections` is a list in connect order; a file whose order differs from
/// document order must survive a round trip.
#[test]
fn target_connection_order_is_preserved() {
    let swapped = BASIC.replace(
        "targetConnections=\"id-df6b2378ac8b411cb7065670d8901d10 id-7a26580d4641484b9c5d3d434a47da5b\"",
        "targetConnections=\"id-7a26580d4641484b9c5d3d434a47da5b id-df6b2378ac8b411cb7065670d8901d10\"",
    );
    assert_ne!(swapped, BASIC);
    let written = to_archimate_xml(&from_archimate_xml(&swapped).unwrap());
    assert_eq!(normalize(xml::parse(&written).unwrap()), normalize(xml::parse(&swapped).unwrap()));
}
