//! Label positions and plain-connection styles (backlog 105) against real Archi:
//! tests/build-fixture-connection-labels.ajs writes tests/fixtures/connection-labels.archimate and what
//! Archi's locators and `LineConnectionFigure` make of it (expected/connection-labels.txt).

use std::collections::HashMap;

use archimate_core::edit::{Command, Editor};
use archimate_core::view::{render_view, RenderConnection};
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};

const MODEL: &str = include_str!("../../../tests/fixtures/connection-labels.archimate");
const EXPECTED: &str = include_str!("../../../tests/fixtures/expected/connection-labels.txt");

fn connections(m: &Model) -> HashMap<String, RenderConnection> {
    m.diagrams().flat_map(|d| render_view(m, d).connections).map(|c| (c.id.clone(), c)).collect()
}

fn rows(kind: &str) -> Vec<HashMap<&'static str, &'static str>> {
    EXPECTED.lines().filter(|l| l.split('|').next() == Some(kind)).map(|l| l.split('|').skip(1).filter_map(|f| f.split_once('=')).collect()).collect()
}

#[test]
fn labels_are_where_archis_locators_put_them() {
    let drawn = connections(&from_archimate_xml(MODEL).unwrap());
    let rows = rows("label");
    assert_eq!(rows.len(), 70);
    for r in rows {
        let (case, c) = (r["case"], &drawn[r["conn"]]);
        assert_eq!((c.text_position.to_string(), c.text_offset.to_string()), (r["position"].into(), r["offset"].into()), "{case}");
        let points: Vec<String> = c.points.iter().map(|(x, y)| format!("{x},{y}")).collect();
        assert_eq!(points.join(" "), r["points"], "{case}");
        let archi: Vec<i32> = r["box"].split(',').map(|v| v.parse().unwrap()).collect();
        let b = c.label_spot.bounds(archi[2], archi[3]);
        // North and west of the middle Archi halves the size twice, so an odd one ends 1 px further on.
        let half = |side: i8, size: i32| if c.text_position == 1 && side < 0 { size % 2 } else { 0 };
        assert_eq!((b.x + half(c.label_spot.h, b.w), b.y + half(c.label_spot.v, b.h)), (archi[0], archi[1]), "{case}");
    }
}

#[test]
fn plain_connections_keep_their_type() {
    let drawn = connections(&from_archimate_xml(MODEL).unwrap());
    let rows = rows("line");
    assert_eq!(rows.len(), 55);
    for r in rows {
        assert_eq!(drawn[r["conn"]].line_type.to_string(), r["type"], "{}", r["case"]);
    }
}

/// Setting what the fixture has on the same connections without it gives Archi's file.
#[test]
fn commands_write_what_archi_writes() {
    let archi = MODEL.replace("\r\n", "\n");
    let m = from_archimate_xml(MODEL).unwrap();
    assert_eq!(to_archimate_xml(&m), archi);
    let drawn = connections(&m);
    let mut ed = Editor::new(m, 1);
    for (id, c) in &drawn {
        for (key, value) in [("textPosition", c.text_position as u32), ("textRelativePosition", c.text_offset as u32), ("type", c.line_type)] {
            for value in [None, Some(value.to_string())] {
                ed.execute(Command::SetAppearance { ids: vec![id.clone()], key: key.into(), value }).unwrap();
            }
        }
    }
    assert_eq!(to_archimate_xml(ed.model()), archi);
}

#[test]
fn undo_steps_have_archis_names() {
    let m = from_archimate_xml(MODEL).unwrap();
    let id = rows("line")[0]["conn"].to_string();
    let mut ed = Editor::new(m, 1);
    for (key, value, label) in
        [("textPosition", "2", "Connection Text Position"), ("textRelativePosition", "9", "Connection Text Anchor"), ("type", "3", "Connection Line Type")]
    {
        ed.set_appearance(std::slice::from_ref(&id), key, Some(value)).unwrap();
        assert_eq!(ed.undo().as_deref(), Some(label));
    }
}
