//! Appearance of figures and connections (backlog 90e) against real Archi:
//! tests/build-fixture-appearance.ajs sets every appearance attribute and feature through jArchi and
//! saves tests/fixtures/expected/appearance.archimate (ZIP, with the image of an image object).
//! Archi's file loads, renders with those values and saves byte for byte; Beam's SetAppearance
//! commands on the same figures without their appearance write the same file.

use archimate_core::archive::load;
use archimate_core::edit::{Command, Editor};
use archimate_core::view::{render_view, RenderNode};
use archimate_core::{to_archimate_xml, DiagramObject, Model};

fn fixture() -> (Model, String) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/expected/appearance.archimate");
    let bytes = std::fs::read(path).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("model.xml").unwrap(), &mut xml).unwrap();
    (load(&bytes).unwrap(), xml)
}

fn node<'a>(nodes: &'a [RenderNode], name: &str) -> &'a RenderNode {
    nodes.iter().find(|n| n.name == name).unwrap_or_else(|| panic!("no figure {name}"))
}

#[test]
fn archis_file_saves_byte_for_byte() {
    let (m, xml) = fixture();
    assert_eq!(to_archimate_xml(&m), xml.replace("\r\n", "\n"));
}

#[test]
fn render_reads_every_setting() {
    let (m, _) = fixture();
    let view = m.diagrams().next().unwrap();
    let r = render_view(&m, view);

    let actor = node(&r.nodes, "Styled Actor");
    assert_eq!(actor.fill_color.as_deref(), Some("#ff8800"));
    assert_eq!((actor.alpha, actor.line_alpha, actor.gradient, actor.line_width, actor.line_style), (120, 60, 0, 3, 1));
    assert_eq!(actor.line_color.as_deref(), Some("#3366cc"));
    assert_eq!(actor.font.as_deref(), Some("1|Arial|14.0|1|WINDOWS|1|0|0|0|0|700|0|0|0|1|0|0|0|0|Arial"));
    assert_eq!(actor.font_color.as_deref(), Some("#aa0000"));
    assert_eq!(actor.icon_color.as_deref(), Some("#0000ff"));
    assert_eq!((actor.text_alignment, actor.text_position), (Some(1), Some(1)));

    assert_eq!(node(&r.nodes, "Gradient Left").gradient, 1);
    let right = node(&r.nodes, "Gradient Right");
    assert_eq!((right.gradient, right.line_width, right.alpha, right.line_alpha), (2, 2, 255, 255));
    let bottom = node(&r.nodes, "Gradient Bottom");
    assert_eq!((bottom.gradient, bottom.line_style), (3, 2));
    let service = node(&r.nodes, "No Outline");
    assert_eq!((service.line_style, service.alpha, service.gradient), (3, 200, -1));
    // A Grouping is dashed by default; the solid one stores lineStyle 0.
    assert_eq!(node(&r.nodes, "Solid Grouping").line_style, 0);
    let image = r.nodes.iter().find(|n| n.kind == "DiagramModelImage").unwrap();
    assert_eq!((image.border_color.as_deref(), image.line_width, image.image_size), (Some("#ff0000"), 2, Some((48, 24))));

    let c = &r.connections[0];
    assert_eq!((c.line_width, c.line_color.as_deref(), c.font_color.as_deref()), (2, Some("#008000"), Some("#008000")));
    assert_eq!(c.font.as_deref(), Some("1|Courier New|10.0|0|WINDOWS|1|0|0|0|0|0|0|0|0|1|0|0|0|0|Courier New"));
}

/// The figure (or the connection's id) a test step addresses, by its label.
fn id_of(m: &Model, label: &str) -> String {
    fn walk(list: &[DiagramObject], m: &Model, label: &str) -> Option<String> {
        for o in list {
            let name = o.archimate_element.as_deref().and_then(|e| m.element(e)).and_then(|e| e.common.name.clone());
            let content = o.common.extra_children.iter().find(|c| c.name == "content").map(|c| c.text.clone());
            if name.as_deref() == Some(label) || content.as_deref() == Some(label) || o.common.name.as_deref() == Some(label) || o.kind == label {
                return Some(o.common.id.clone());
            }
            if let Some(c) = o.source_connections.iter().find(|_| label == "connection") {
                return Some(c.common.id.clone());
            }
            if let Some(found) = walk(&o.children, m, label) {
                return Some(found);
            }
        }
        None
    }
    walk(&m.diagrams().next().unwrap().children, m, label).unwrap_or_else(|| panic!("no {label}"))
}

/// The steps of build-fixture-appearance.ajs as Beam commands: (figure, key, value).
const STEPS: &[(&str, &str, &str)] = &[
    ("Styled Actor", "fillColor", "#ff8800"),
    ("Styled Actor", "alpha", "120"),
    ("Styled Actor", "lineAlpha", "60"),
    ("Styled Actor", "gradient", "0"),
    ("Styled Actor", "lineWidth", "3"),
    ("Styled Actor", "deriveElementLineColor", "false"),
    ("Styled Actor", "lineColor", "#3366cc"),
    ("Styled Actor", "font", "1|Arial|14.0|1|WINDOWS|1|0|0|0|0|700|0|0|0|1|0|0|0|0|Arial"),
    ("Styled Actor", "fontColor", "#aa0000"),
    ("Styled Actor", "iconColor", "#0000ff"),
    ("Styled Actor", "textAlignment", "1"),
    ("Styled Actor", "textPosition", "1"),
    ("Styled Actor", "lineStyle", "1"),
    ("Gradient Left", "gradient", "1"),
    ("Gradient Left", "font", "1|Segoe UI|11.0|2|WINDOWS|1|0|0|0|0|0|1|0|0|1|0|0|0|0|Segoe UI"),
    ("Gradient Right", "gradient", "2"),
    ("Gradient Right", "font", "1|Segoe UI|9.0|3|WINDOWS|1|0|0|0|0|700|1|0|0|1|0|0|0|0|Segoe UI"),
    ("Gradient Right", "lineWidth", "2"),
    ("Gradient Bottom", "gradient", "3"),
    ("Gradient Bottom", "lineStyle", "2"),
    ("No Outline", "lineStyle", "3"),
    ("No Outline", "alpha", "200"),
    ("Solid Grouping", "lineStyle", "0"),
    ("Rect Group", "borderType", "1"),
    ("Rectangle note", "borderType", "1"),
    ("Borderless note", "borderType", "2"),
    ("connection", "lineWidth", "2"),
    ("connection", "lineColor", "#008000"),
    ("connection", "font", "1|Courier New|10.0|0|WINDOWS|1|0|0|0|0|0|0|0|0|1|0|0|0|0|Courier New"),
    ("connection", "fontColor", "#008000"),
    ("DiagramModelImage", "borderColor", "#ff0000"),
    ("DiagramModelImage", "lineWidth", "2"),
];

/// The command for a step: `SetAppearance`, except the settings the archi-notation lane brings to
/// the inspector (derived line colour, border type), which go through the generic commands here.
fn set(id: String, key: &str, value: Option<&str>) -> Command {
    let value = value.map(str::to_string);
    match key {
        "deriveElementLineColor" => Command::SetFeature { ids: vec![id], name: key.into(), value },
        "borderType" => Command::SetAttribute { id, key: key.into(), value },
        _ => Command::SetAppearance { ids: vec![id], key: key.into(), value },
    }
}

#[test]
fn beam_writes_what_archi_writes() {
    let (archi, xml) = fixture();
    let mut ed = Editor::new(archi.clone(), 7);
    // Take every setting off (back to the defaults) ...
    for (label, key, _) in STEPS {
        let id = id_of(ed.model(), label);
        let _ = ed.execute(set(id, key, None));
    }
    let plain = to_archimate_xml(ed.model());
    for key in ["fillColor=", "alpha=", "lineWidth=", "font=", "borderType=", "borderColor=", "\"gradient\"", "\"lineStyle\"", "\"iconColor\""] {
        assert!(!plain.contains(key), "{key} left in\n{plain}");
    }
    // ... and set them again, in the script's order: the same file as Archi's.
    let mut fresh = Editor::new(ed.model().clone(), 7);
    for (label, key, value) in STEPS {
        let id = id_of(fresh.model(), label);
        fresh.execute(set(id, key, Some(value))).unwrap();
    }
    assert_eq!(to_archimate_xml(fresh.model()), xml.replace("\r\n", "\n"));
    // For the Archi probe (tests/probe-appearance.ajs): BEAM_PROBE_DIR=tests/models cargo test …
    if let Ok(dir) = std::env::var("BEAM_PROBE_DIR") {
        std::fs::write(format!("{dir}/appearance-beam.archimate"), archimate_core::archive::save(fresh.model())).unwrap();
    }
}

#[test]
fn defaults_are_not_written() {
    let (archi, _) = fixture();
    let mut ed = Editor::new(archi, 7);
    let actor = id_of(ed.model(), "Styled Actor");
    let grouping = id_of(ed.model(), "Solid Grouping");
    let left = id_of(ed.model(), "Gradient Left");
    // The default value removes the attribute or feature, as EMF and Archi's FeatureCommand do.
    for (id, key, value) in [
        (&actor, "alpha", "255"),
        (&actor, "lineAlpha", "255"),
        (&actor, "gradient", "-1"),
        (&actor, "lineWidth", "1"),
        (&actor, "textAlignment", "2"),
        (&actor, "textPosition", "0"),
        (&actor, "lineStyle", "0"),
        (&grouping, "lineStyle", "1"),
    ] {
        ed.execute(Command::SetAppearance { ids: vec![id.clone()], key: key.into(), value: Some(value.into()) }).unwrap();
    }
    let r = render_view(ed.model(), ed.model().diagrams().next().unwrap());
    let a = node(&r.nodes, "Styled Actor");
    assert_eq!((a.alpha, a.line_alpha, a.gradient, a.line_width, a.text_alignment, a.text_position, a.line_style), (255, 255, -1, 1, None, None, 0));
    assert_eq!(node(&r.nodes, "Solid Grouping").line_style, 1, "a Grouping is dashed by default");
    let xml = to_archimate_xml(ed.model());
    let at = xml.find(&format!("id=\"{actor}\"")).unwrap();
    let actor_xml = &xml[at..at + xml[at..].find("</child>").unwrap()];
    for gone in ["alpha=", "lineWidth=", "textAlignment=", "textPosition=", "lineAlpha", "gradient", "lineStyle"] {
        assert!(!actor_xml.contains(gone), "{gone}: {actor_xml}");
    }

    // A connection's text position defaults to the middle (1), not the top.
    let c = id_of(ed.model(), "connection");
    ed.execute(Command::SetAppearance { ids: vec![c.clone()], key: "textPosition".into(), value: Some("1".into()) }).unwrap();
    assert!(!to_archimate_xml(ed.model()).contains("textPosition=\"1\" source"));
    ed.execute(Command::SetAppearance { ids: vec![c], key: "textPosition".into(), value: Some("0".into()) }).unwrap();
    assert!(to_archimate_xml(ed.model()).contains("textPosition=\"0\" source"));

    // One undo step for several figures; an unknown key is refused.
    ed.execute(Command::SetAppearance { ids: vec![actor.clone(), left.clone()], key: "lineWidth".into(), value: Some("3".into()) }).unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Line Width"));
    ed.undo();
    assert!(ed.execute(Command::SetAppearance { ids: vec![actor], key: "bogus".into(), value: None }).is_err());
}

/// Archi's `ResetAspectRatioAction`: the image object (200 x 150) with its 48 x 24 image keeps
/// its width and gets height 200 * 0.5 = 100; a figure filled by its image follows the same rule.
#[test]
fn reset_aspect_ratio_follows_the_image() {
    let (archi, _) = fixture();
    let mut ed = Editor::new(archi, 7);
    let image = id_of(ed.model(), "DiagramModelImage");
    let actor = id_of(ed.model(), "Styled Actor");
    // A figure without a fill image is skipped; nothing to do at all is refused.
    assert!(ed.execute(Command::ResetAspectRatio { ids: vec![actor.clone()] }).is_err());
    ed.execute(Command::ResetAspectRatio { ids: vec![image.clone(), actor.clone()] }).unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Reset Image Aspect Ratio"));
    let r = render_view(ed.model(), ed.model().diagrams().next().unwrap());
    let img = r.nodes.iter().find(|n| n.id == image).unwrap();
    assert_eq!((img.width, img.height), (200.0, 100.0));
    // Already right: nothing to do.
    assert!(ed.execute(Command::ResetAspectRatio { ids: vec![image.clone()] }).is_err());

    // A taller-than-wide image object keeps its height: 60 x 150 -> 300 x 150.
    let path = ed.model().diagrams().next().unwrap().children.iter().find(|o| o.common.id == image).unwrap().bounds.unwrap();
    ed.set_bounds(&[(image.clone(), archimate_core::Bounds { width: 60, height: 150, ..path })]).unwrap();
    ed.execute(Command::ResetAspectRatio { ids: vec![image.clone()] }).unwrap();
    let r = render_view(ed.model(), ed.model().diagrams().next().unwrap());
    let img = r.nodes.iter().find(|n| n.id == image).unwrap();
    assert_eq!((img.width, img.height), (300.0, 150.0));

    // The actor with the same image as a custom image filling it: 160 x 80 already is 2:1.
    let img_path = ed.model().images.keys().next().unwrap().clone();
    ed.set_attribute(&actor, "imagePath", Some(&img_path)).unwrap();
    ed.set_feature(&actor, "imageSource", Some("1")).unwrap();
    ed.set_attribute(&actor, "imagePosition", Some("9")).unwrap();
    assert!(ed.execute(Command::ResetAspectRatio { ids: vec![actor.clone()] }).is_err(), "160 x 80 is the image's 2:1");
    ed.set_bounds(&[(actor.clone(), archimate_core::Bounds { x: 20, y: 20, width: 160, height: 160 })]).unwrap();
    ed.execute(Command::ResetAspectRatio { ids: vec![actor.clone()] }).unwrap();
    let r = render_view(ed.model(), ed.model().diagrams().next().unwrap());
    let a = node(&r.nodes, "Styled Actor");
    assert_eq!((a.width, a.height), (160.0, 80.0));
}
