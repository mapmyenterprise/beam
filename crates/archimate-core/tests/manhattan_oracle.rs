//! Archi's Manhattan connection router (story 90f) against real Archi: tests/build-fixture-manhattan.ajs
//! reads the points Draw2d's ManhattanConnectionRouter computed in an off-screen viewer for 29 connections
//! (every relative position, other sizes and figures, ignored bendpoints, a pair with two connections, a
//! connection to a connection, nesting, rows shared by several connections).

use archimate_core::edit::Editor;
use archimate_core::from_archimate_xml;
use archimate_core::view::render_view;

const MANHATTAN: &str = include_str!("../../../tests/fixtures/manhattan.archimate");
const GEOMETRY: &str = include_str!("../../../tests/fixtures/expected/manhattan-geometry.txt");

#[test]
fn manhattan_routes_match_archi() {
    let m = from_archimate_xml(&MANHATTAN.replace("\r\n", "\n")).unwrap();
    let v = render_view(&m, m.diagrams().next().unwrap());
    let mut wrong = Vec::new();
    let mut count = 0;
    for line in GEOMETRY.lines().filter(|l| !l.is_empty()) {
        count += 1;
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
    assert_eq!(count, 29);
    assert!(wrong.is_empty(), "{} of {count} differ:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn the_router_is_one_undo_step_and_written_like_archi() {
    let xml = include_str!("../../../tests/fixtures/basic.archimate");
    let mut ed = Editor::new(from_archimate_xml(xml).unwrap(), 3);
    let view = ed.model().diagrams().next().unwrap().common.id.clone();
    ed.set_connection_router(&view, true).unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Connection Router"));
    let out = archimate_core::to_archimate_xml(ed.model());
    let main = out.lines().find(|l| l.contains(r#"name="Main View""#)).unwrap();
    assert!(main.contains(r#"connectionRouterType="2""#), "{main}");
    // Every connection of the view now has only horizontal and vertical segments.
    let d = ed.model().diagrams().next().unwrap();
    for c in render_view(ed.model(), d).connections {
        for w in c.points.windows(2) {
            assert!(w[0].0 == w[1].0 || w[0].1 == w[1].1, "{}: {:?}", c.id, c.points);
        }
    }
    ed.set_connection_router(&view, false).unwrap();
    assert!(!archimate_core::to_archimate_xml(ed.model()).contains("connectionRouterType"));
    ed.undo().unwrap();
    ed.undo().unwrap();
    assert_eq!(archimate_core::to_archimate_xml(ed.model()), archimate_core::to_archimate_xml(&from_archimate_xml(xml).unwrap()));
}
