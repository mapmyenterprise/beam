//! Viewpoints against real Archi: tests/build-fixture-viewpoints.ajs asked Archi, for every
//! viewpoint and every element/relationship type, whether it is allowed
//! (tests/fixtures/expected/viewpoint-matrix.csv).

use archimate_core::viewpoints::{all, is_allowed};

const MATRIX: &str = include_str!("../../../tests/fixtures/expected/viewpoint-matrix.csv");

/// `business-actor` -> `BusinessActor` (jArchi's kebab type names).
fn camel(kebab: &str) -> String {
    kebab.split('-').map(|p| p[..1].to_uppercase() + &p[1..]).collect()
}

#[test]
fn allowed_types_match_archi() {
    let mut rows = 0;
    for line in MATRIX.lines().skip(1).filter(|l| !l.trim().is_empty()) {
        let cols: Vec<&str> = line.split(',').collect();
        let (vp, ty, allowed) = (cols[0], cols[cols.len() - 2], cols[cols.len() - 1].trim());
        let kind = if ty.contains('-') || ty.chars().next().is_some_and(|c| c.is_lowercase()) { camel(ty) } else { ty.to_string() };
        assert_eq!(is_allowed(vp, &kind), allowed == "true", "viewpoint {vp:?}, type {kind}");
        rows += 1;
    }
    assert!(rows > 1000, "{rows} rows");
}

#[test]
fn viewpoint_list_matches_archi() {
    let mut archi: Vec<(String, String)> = Vec::new();
    for line in MATRIX.lines().skip(1).filter(|l| !l.trim().is_empty()) {
        let cols: Vec<&str> = line.split(',').collect();
        let entry = (cols[0].to_string(), cols[1..cols.len() - 2].join(","));
        if archi.last() != Some(&entry) {
            archi.push(entry);
        }
    }
    let beam: Vec<(String, String)> = all().into_iter().map(|v| (v.id.to_string(), v.name.to_string())).collect();
    assert_eq!(beam, archi);
}

/// Main View with viewpoint `application_cooperation`, as Archi rendered it
/// (tests/fixtures/expected/viewpoint-main-view.png, knowledge/archi-internals/diagram-model.md §9.1).
#[test]
fn ghosting_matches_archi_render() {
    let xml = include_str!("../../../tests/fixtures/expected/viewpoint-main-view.archimate");
    let m = archimate_core::from_archimate_xml(xml).unwrap();
    let d = m.diagrams().next().unwrap();
    let v = archimate_core::view::render_view(&m, d);
    assert_eq!(v.viewpoint, "application_cooperation");

    let mut ghosted: Vec<&str> = v.nodes.iter().filter(|n| n.ghost).map(|n| n.name.as_str()).collect();
    ghosted.sort();
    assert_eq!(ghosted, ["App Server", "Buyer", "Customer", "Order", "Place Order", "Runtime"]);

    let name = |id: &str| v.nodes.iter().find(|n| n.id == id).map_or("?", |n| if n.name.is_empty() { "Junction" } else { n.name.as_str() });
    let mut conns: Vec<(String, bool)> = v.connections.iter().map(|c| (format!("{} -> {}", name(&c.source_id), name(&c.target_id)), c.ghost)).collect();
    conns.sort();
    let expected = [
        ("Buyer -> Place Order", true),
        ("Customer -> Buyer", true),
        ("Order Service -> Place Order", true),
        ("Place Order -> Junction", true),
        ("Place Order -> Order", true),
        ("Shop App -> Order Service", false),
    ];
    assert_eq!(conns, expected.map(|(s, g)| (s.to_string(), g)));
}

/// The model tree greys elements of disallowed types and relationships touching them
/// (`TreeViewpointFilterProvider`); the relationship's own type does not matter.
#[test]
fn tree_greying_follows_archi() {
    let xml = include_str!("../../../tests/fixtures/expected/viewpoint-main-view.archimate");
    let m = archimate_core::from_archimate_xml(xml).unwrap();
    let greyed = archimate_core::viewpoints::greyed_in_tree(&m, "application_cooperation");
    let name_of = |id: &str| -> String {
        if let Some(e) = m.element(id) {
            return e.common.name.clone().unwrap_or_else(|| e.kind.clone());
        }
        let r = m.relationships().find(|r| r.common.id == id).unwrap();
        let end = |id: &str| m.element(id).map(|e| e.common.name.clone().unwrap_or_else(|| e.kind.clone())).unwrap_or_default();
        format!("{} -> {}", end(&r.source), end(&r.target))
    };
    for e in m.elements() {
        assert_eq!(greyed.contains(&e.common.id), !is_allowed("application_cooperation", &e.kind), "{}", name_of(&e.common.id));
    }
    for r in m.relationships() {
        let grey = [&r.source, &r.target].iter().any(|id| m.element(id).is_some_and(|e| !is_allowed("application_cooperation", &e.kind)));
        assert_eq!(greyed.contains(&r.common.id), grey, "{}", name_of(&r.common.id));
    }
    assert!(greyed.iter().any(|id| name_of(id) == "Customer"));
    assert!(!greyed.iter().any(|id| name_of(id) == "Shop App -> Order Service"));
    assert!(archimate_core::viewpoints::greyed_in_tree(&m, "").is_empty());
}
