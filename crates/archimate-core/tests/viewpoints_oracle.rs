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
