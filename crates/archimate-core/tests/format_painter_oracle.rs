//! The Format Painter (story 90b) against real Archi: tests/build-fixture-format-painter.ajs builds styled
//! sources and plain targets and lets Archi's own `FormatPainterTool.createCommand` paint 14 pairs. Beam must
//! write the same XML tree, one undo step per paint, and undo must bring the model back.

use archimate_core::edit::{EditError, Editor};
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml, DiagramObject, Model};

const BEFORE: &str = include_str!("../../../tests/fixtures/expected/format-painter-before.archimate");
const AFTER: &str = include_str!("../../../tests/fixtures/expected/format-painter.archimate");

/// Attributes sorted; with `features_by_name`, `feature` children too (Archi's undo appends a
/// removed feature again at the end, as Beam does, so their order may differ after undo).
fn normalize(mut n: Node, features_by_name: bool) -> Node {
    n.attrs.sort();
    n.children = n.children.into_iter().map(|c| normalize(c, features_by_name)).collect();
    if features_by_name {
        n.children.sort_by(|a, b| match (a.name == "feature", b.name == "feature") {
            (true, true) => a.attr("name").cmp(&b.attr("name")),
            _ => std::cmp::Ordering::Equal,
        });
    }
    n
}

fn assert_same_xml(actual: &str, expected: &str, features_by_name: bool) {
    let (a, e) = (normalize(xml::parse(actual).unwrap(), features_by_name), normalize(xml::parse(expected).unwrap(), features_by_name));
    assert_eq!(a, e, "\n--- actual ---\n{actual}");
}

fn walk<'m>(objs: &'m [DiagramObject], out: &mut Vec<&'m DiagramObject>) {
    for o in objs {
        out.push(o);
        walk(&o.children, out);
    }
}

fn objects(m: &Model) -> Vec<&DiagramObject> {
    let mut out = Vec::new();
    for d in m.diagrams() {
        walk(&d.children, &mut out);
    }
    out
}

/// A figure by what it shows: its element's name, a group's name or a note's text.
fn figure(m: &Model, label: &str) -> String {
    objects(m)
        .into_iter()
        .find(|o| {
            let element = o.archimate_element.as_deref().and_then(|e| m.elements().find(|x| x.common.id == e)).and_then(|e| e.common.name.as_deref());
            let content = o.common.extra_children.iter().find(|n| n.name == "content").map(|n| n.text.as_str());
            element == Some(label) || (o.kind == "Group" && o.common.name.as_deref() == Some(label)) || content == Some(label)
        })
        .unwrap_or_else(|| panic!("no figure {label}"))
        .common
        .id
        .clone()
}

/// The connection from the figure showing `from`.
fn connection(m: &Model, from: &str) -> String {
    let id = figure(m, from);
    objects(m).into_iter().find(|o| o.common.id == id).unwrap().source_connections[0].common.id.clone()
}

#[test]
fn format_painter_matches_archi() {
    let mut ed = Editor::new(from_archimate_xml(BEFORE).unwrap(), 5);
    let m = ed.model().clone();
    let reference = objects(&m).into_iter().find(|o| o.kind == "DiagramModelReference").unwrap().common.id.clone();
    let f = |label: &str| figure(&m, label);
    let c = |from: &str| connection(&m, from);
    // Archi's order (build-fixture-format-painter.ajs): source, target.
    let cases: Vec<(String, String, bool)> = vec![
        (f("S1 Styled Actor"), f("T1 Component"), true),
        (f("S2 Plain Actor"), f("T2 Styled Component"), true),
        (f("S1 Styled Actor"), f("T3 Note"), true),
        (f("S3 Styled Note"), f("T4 Note"), true),
        (f("S4 Styled Group"), f("T5 Note"), true),
        (f("S1 Styled Actor"), f("T6 Grouping"), true),
        (f("S2 Plain Actor"), f("T7 Grouping"), true),
        (c("C1 A"), c("T8 A"), true),
        (c("C2 A"), c("T9 A"), true),
        (f("S1 Styled Actor"), c("T10 A"), true),
        (c("C1 A"), f("T11 Object"), true),
        // The same look already: Archi's compound command is empty and does not run.
        (f("S2 Plain Actor"), f("T12 Role"), false),
        (f("S1 Styled Actor"), f("T13 Group"), true),
        (f("S1 Styled Actor"), reference, true),
    ];
    let mut steps = 0;
    for (source, target, changes) in &cases {
        let format = ed.copy_format(source).expect("paintable source");
        let result = ed.paste_format(&format, target);
        if *changes {
            result.unwrap_or_else(|e| panic!("{source} -> {target}: {e}"));
            assert_eq!(ed.history().undo.as_deref(), Some("Format Painter"));
            steps += 1;
        } else {
            assert_eq!(result, Err(EditError::Empty));
        }
    }
    assert_same_xml(&to_archimate_xml(ed.model()), AFTER, false);
    assert!(ed.index_mismatches().is_empty());

    for _ in 0..steps {
        ed.undo().unwrap();
    }
    assert_same_xml(&to_archimate_xml(ed.model()), BEFORE, true);
    for _ in 0..steps {
        ed.redo().unwrap();
    }
    assert_same_xml(&to_archimate_xml(ed.model()), AFTER, false);
}

#[test]
fn junctions_and_images_are_not_painted() {
    let ed = Editor::new(from_archimate_xml(include_str!("../../../tests/fixtures/basic.archimate")).unwrap(), 5);
    let m = ed.model();
    let junction = objects(m)
        .into_iter()
        .find(|o| o.archimate_element.as_deref().is_some_and(|e| m.elements().any(|x| x.common.id == e && x.kind == "Junction")))
        .unwrap()
        .common
        .id
        .clone();
    assert!(ed.copy_format(&junction).is_none());
}

/// Archi hides some features of a legend from the Format Painter (`NoteUIProvider.shouldExposeFeature`).
#[test]
fn a_legend_takes_colours_but_no_text_or_border_settings() {
    use archimate_core::edit::{empty_model, IdGen};
    let mut ids = IdGen::new(100);
    let mut ed = Editor::new(empty_model(&mut ids, Some("M")), 200);
    let view = ed.create_view("V", None).unwrap();
    let note = ed.create_note(&view, 0, 0, -1, -1, "").unwrap();
    let legend = ed.create_legend(&view, 200, 0, -1, -1).unwrap();
    let before = ed.model().diagrams().next().unwrap().children[1].common.extra_attrs.clone();
    let mut format = ed.copy_format(&note).unwrap();
    format.attrs = [("fillColor", "#ff0000"), ("borderType", "2"), ("textAlignment", "4"), ("textPosition", "1")].map(|(k, v)| (k.into(), v.into())).to_vec();
    ed.paste_format(&format, &legend).unwrap();
    let mut after = ed.model().diagrams().next().unwrap().children[1].common.extra_attrs.clone();
    assert!(after.contains(&("fillColor".into(), "#ff0000".into())));
    after.retain(|(k, _)| k != "fillColor");
    assert_eq!(after, before);
}
