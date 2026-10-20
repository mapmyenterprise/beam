//! Navigator (Archi's `NavigatorViewer` rules, from the source) and the depth neighbourhood
//! (Beam's own) on the Archi-written basic fixture.

use archimate_core::analysis::{navigator, navigator_children, neighbourhood, Direction, NeighbourQuery};
use archimate_core::{from_archimate_xml, Model};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn model() -> Model {
    from_archimate_xml(BASIC).unwrap()
}

fn id(m: &Model, name: &str) -> String {
    m.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

fn label(m: &Model, id: &str) -> String {
    if let Some(e) = m.element(id) {
        return e.common.name.clone().unwrap_or_else(|| e.kind.clone());
    }
    let r = m.relationships().find(|r| r.common.id == id).unwrap();
    format!("{}:{}", r.kind.trim_end_matches("Relationship"), r.common.name.clone().unwrap_or_default())
}

#[test]
fn navigator_down_and_up_like_archi() {
    let m = model();
    let buyer = id(&m, "Buyer");
    // Down: relationships Buyer is the source of; each relationship's children end with its target.
    let down: Vec<String> = navigator_children(&m, &buyer, true).iter().map(|c| label(&m, c)).collect();
    assert_eq!(down, ["Assignment:performs"]);
    let rel = &navigator_children(&m, &buyer, true)[0];
    let below: Vec<String> = navigator_children(&m, rel, true).iter().map(|c| label(&m, c)).collect();
    assert_eq!(below.last().map(String::as_str), Some("Place Order"));
    // Up: relationships Buyer is the target of; a relationship's children end with its source.
    let up: Vec<String> = navigator_children(&m, &buyer, false).iter().map(|c| label(&m, c)).collect();
    assert_eq!(up, ["Assignment:"]);
    let rel = &navigator_children(&m, &buyer, false)[0];
    assert_eq!(navigator_children(&m, rel, false).last().map(|c| label(&m, c)).as_deref(), Some("Customer"));
    // Display nodes know whether they expand.
    let nodes = navigator(&m, &buyer, true);
    assert!(nodes[0].has_children);
}

#[test]
fn neighbourhood_by_depth_and_direction() {
    let m = model();
    let q = |depth, direction| NeighbourQuery { start: vec![id(&m, "Customer")], depth, direction, ..Default::default() };
    // Customer -assignment-> Buyer -performs-> Place Order -> …
    let n1 = neighbourhood(&m, &q(1, Direction::Out));
    let names: Vec<(String, u32)> = n1.concepts.iter().map(|c| (c.name.clone(), c.depth)).collect();
    assert_eq!(names, [("Customer".to_string(), 0), ("Buyer".to_string(), 1)]);
    assert_eq!(n1.relationships.len(), 1);
    let n2 = neighbourhood(&m, &q(2, Direction::Out));
    assert!(n2.concepts.iter().any(|c| c.name == "Place Order" && c.depth == 2));
    // Nothing points at Customer.
    assert_eq!(neighbourhood(&m, &q(3, Direction::In)).concepts.len(), 1);
    // Both directions from Buyer reach Customer and Place Order at depth 1.
    let both = neighbourhood(&m, &NeighbourQuery { start: vec![id(&m, "Buyer")], depth: 1, direction: Direction::Both, ..Default::default() });
    let mut d1: Vec<&str> = both.concepts.iter().filter(|c| c.depth == 1).map(|c| c.name.as_str()).collect();
    d1.sort();
    assert_eq!(d1, ["Customer", "Place Order"]);
}

#[test]
fn neighbourhood_filters_and_terminates() {
    let m = model();
    let start = vec![id(&m, "Buyer")];
    // Only assignments: the triggering/access chain beyond Place Order is not followed.
    let only = neighbourhood(
        &m,
        &NeighbourQuery {
            start: start.clone(),
            depth: 5,
            direction: Direction::Both,
            relationship_kinds: vec!["AssignmentRelationship".into()],
            ..Default::default()
        },
    );
    assert!(only.concepts.iter().all(|c| ["Buyer", "Customer", "Place Order"].contains(&c.name.as_str())));
    // Excluding Business Processes: Place Order is neither reached nor passed.
    let ex = neighbourhood(
        &m,
        &NeighbourQuery {
            start: start.clone(),
            depth: 5,
            direction: Direction::Both,
            exclude_element_kinds: vec!["BusinessProcess".into()],
            ..Default::default()
        },
    );
    assert!(!ex.concepts.iter().any(|c| c.kind == "BusinessProcess"));
    // Large depth over the whole model ends (each concept once).
    let all = neighbourhood(&m, &NeighbourQuery { start, depth: 50, direction: Direction::Both, ..Default::default() });
    let mut ids: Vec<&str> = all.concepts.iter().map(|c| c.id.as_str()).collect();
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), n);
}
