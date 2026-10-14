//! Connection geometry against real Archi: Archi computed these polylines itself (off-screen
//! viewer at 100 %, tests/build-fixture-conn-to-conn.ajs; knowledge/archi-internals/diagram-model.md §5.1).

use archimate_core::from_archimate_xml;
use archimate_core::view::render_view;

const CONN_TO_CONN: &str = include_str!("../../../tests/fixtures/conn-to-conn.archimate");

/// (diagram connection id, Archi's points) from the fixture script's `OUT|geom` lines.
const ARCHI: &[(&str, &[(f64, f64)])] = &[
    ("id-bafde0a42ec641009e6cc745832df2cf", &[(160.0, 67.0), (400.0, 67.0)]),
    ("id-65ccc727336c4164a0133b61f6d43335", &[(260.0, 220.0), (280.0, 67.0)]),
    ("id-898c16a300ac41d09e50209ff86fba39", &[(403.0, 403.0), (280.0, 340.0), (160.0, 400.0)]),
    ("id-9c58f96a7d0845809611dd315a3a827d", &[(600.0, 305.0), (280.0, 340.0)]),
    ("id-1f2f5497d1744ee98f52a7528e3d18ad", &[(160.0, 627.0), (400.0, 627.0)]),
    ("id-c58e14a363b1498bb885febad9367fcb", &[(340.0, 760.0), (360.0, 700.0), (280.0, 627.0)]),
];

#[test]
fn connections_to_connections_match_archi() {
    let m = from_archimate_xml(&CONN_TO_CONN.replace("\r\n", "\n")).unwrap();
    let v = render_view(&m, m.diagrams().next().unwrap());
    assert_eq!(v.connections.len(), ARCHI.len(), "every connection is drawn, including those ending on connections");
    for (id, points) in ARCHI {
        let c = v.connections.iter().find(|c| c.id == *id).unwrap_or_else(|| panic!("{id} not drawn"));
        assert_eq!(c.points, points.to_vec(), "{id} ({:?})", c.relationship_kind);
    }
}

const ANCHORS: &str = include_str!("../../../tests/fixtures/anchors.archimate");
const ANCHORS_GEOMETRY: &str = include_str!("../../../tests/fixtures/expected/anchors-geometry.txt");

/// 92 cases (tests/build-fixture-anchors.ajs): rectangles in every relative position, rounded
/// figures, service/value/process/function shapes, junctions, groups, notes, bendpoints, nesting,
/// several connections between the same two figures (Archi's FanRouter).
#[test]
fn anchors_match_archi_in_every_case() {
    let m = from_archimate_xml(&ANCHORS.replace("\r\n", "\n")).unwrap();
    let v = render_view(&m, m.diagrams().next().unwrap());
    let mut wrong = Vec::new();
    for line in ANCHORS_GEOMETRY.lines().filter(|l| !l.is_empty()) {
        let field = |k: &str| line.split('|').find_map(|f| f.strip_prefix(&format!("{k}="))).unwrap();
        let expected: Vec<(f64, f64)> = field("points")
            .split(' ')
            .map(|p| {
                let (x, y) = p.split_once(',').unwrap();
                (x.parse().unwrap(), y.parse().unwrap())
            })
            .collect();
        let got = v.connections.iter().find(|c| c.id == field("conn")).map(|c| c.points.clone());
        if got.as_ref() != Some(&expected) {
            wrong.push(format!("{}: Archi {:?}, Beam {:?}", field("case"), expected, got));
        }
    }
    assert!(wrong.is_empty(), "{} of 92 differ:\n{}", wrong.len(), wrong.join("\n"));
}

const CONN_FROM_CONN: &str = include_str!("../../../tests/fixtures/conn-from-conn.archimate");
const CONN_FROM_CONN_GEOMETRY: &str = include_str!("../../../tests/fixtures/expected/conn-from-conn.txt");

/// Connections that start on connections (tests/build-fixture-conn-from-conn.ajs): Archi nests them
/// in the file; they start at the source connection's midpoint, two levels deep, with a bendpoint,
/// and plain lines between notes and relationships.
#[test]
fn connections_from_connections_match_archi() {
    let m = from_archimate_xml(&CONN_FROM_CONN.replace("\r\n", "\n")).unwrap();
    let v = render_view(&m, m.diagrams().next().unwrap());
    let lines: Vec<&str> = CONN_FROM_CONN_GEOMETRY.lines().filter(|l| l.starts_with("conn=")).collect();
    assert_eq!(lines.len(), 7);
    assert_eq!(v.connections.len(), lines.len(), "every connection is drawn");
    for line in lines {
        let field = |k: &str| line.split('|').find_map(|f| f.strip_prefix(&format!("{k}="))).unwrap();
        let expected: Vec<(f64, f64)> = field("points")
            .split(' ')
            .map(|p| {
                let (x, y) = p.split_once(',').unwrap();
                (x.parse().unwrap(), y.parse().unwrap())
            })
            .collect();
        let c = v.connections.iter().find(|c| c.id == field("conn")).unwrap_or_else(|| panic!("{} not drawn", field("case")));
        assert_eq!((c.source_id.as_str(), c.target_id.as_str()), (field("source"), field("target")), "{}", field("case"));
        assert_eq!(c.points, expected, "{}", field("case"));
    }
}
