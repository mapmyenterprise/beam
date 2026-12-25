//! Flatten a diagram into absolute geometry the frontend can draw directly.
//!
//! Bendpoint maths follows GEF's `RelativeBendpoint` as used by Archi: each bendpoint is the
//! weighted mix of (source centre + start offset) and (target centre + end offset), weight
//! `(i + 1) / (n + 1)`. Endpoints follow Archi's anchors (`crate::anchors`: OrthogonalAnchor, EllipseAnchor
//! for Junctions, a connection's midpoint for connections that end on connections).
//! Verify details against `knowledge/archi-internals/diagram-model.md`.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::anchors::LabelSpot;
use crate::index::Indexed;
use crate::model::*;

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RenderNode {
    pub id: String,
    /// Diagram object EClass (`DiagramObject`, `Group`, `Note`, …).
    pub kind: String,
    /// ArchiMate element type for `DiagramObject`, else `None`.
    pub element_kind: Option<String>,
    pub element_id: Option<String>,
    /// Containing diagram object, `None` for top-level objects.
    pub parent_id: Option<String>,
    /// View references: the view, and its kind (`ArchimateDiagramModel`, `SketchModel`, `CanvasModel`).
    pub view_id: Option<String>,
    pub view_kind: Option<String>,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Nesting depth; draw in ascending order so parents sit behind children.
    pub depth: u32,
    pub fill_color: Option<String>,
    pub line_color: Option<String>,
    pub font_color: Option<String>,
    /// Archi figure type: 0 = box with corner icon, 1 = full notation shape.
    pub figure_type: u8,
    /// `ITextAlignment`: 1 left, 2 center, 4 right (`None` = figure default).
    pub text_alignment: Option<u8>,
    /// `ITextPosition`: 0 top, 1 centre, 2 bottom (`None` = figure default).
    pub text_position: Option<u8>,
    /// Image shown in the figure (archive path), as Archi picks it: an image object's own image;
    /// for an element figure its own image if `imageSource` is CUSTOM (1), else the image of its
    /// first specialization (knowledge/archi-internals/diagram-model.md §12).
    pub image: Option<String>,
    /// The figure's own image path (`imagePath`), shown or not.
    pub own_image: Option<String>,
    /// Feature `imageSource` of element figures: 0 the specialization's image, 1 the own one.
    pub image_source: u8,
    /// Feature `iconVisible`, the type icon: 0 if there is no image, 1 always, 2 never.
    pub icon_visible: u8,
    /// `IIconic` image position 0..8 (top-left .. bottom-right, row by row), 9 = fill; default 2.
    pub image_position: u8,
    /// Pixel size of that image, if the model holds it.
    pub image_size: Option<(u32, u32)>,
    /// The text drawn: the label expression's result if the figure has one, else `name`.
    pub label: String,
    /// Not allowed by the view's viewpoint: drawn faded ("ghosted"), as Archi does.
    pub ghost: bool,
    /// SWT `FontData` string (`1|Arial|14.0|1|WINDOWS|…`); `None` = the default view font.
    pub font: Option<String>,
    /// Outline width 1..3 (Archi's Normal, Medium, Heavy).
    pub line_width: u8,
    /// Fill opacity 0..255 (`alpha`).
    pub alpha: u8,
    /// Outline opacity 0..255 (feature `lineAlpha`).
    pub line_alpha: u8,
    /// Feature `gradient`: -1 none, 0 top, 1 left, 2 right, 3 bottom.
    pub gradient: i8,
    /// Feature `lineStyle` resolved with the figure's default: 0 solid, 1 dashed, 2 dotted, 3 none.
    pub line_style: u8,
    /// Feature `iconColor` (`None` = black).
    pub icon_color: Option<String>,
    /// Image objects: the border colour (`None` = no border).
    pub border_color: Option<String>,
    /// Junctions: `"and"` (filled) or `"or"` (outlined), from the element's `type` attribute;
    /// anything but `or` is And (`JunctionFigure#paintFigure`). Empty for other figures.
    pub junction_type: String,
    /// `borderType`: notes 0 dog ear, 1 rectangle, 2 none; groups 0 tabbed, 1 rectangle.
    pub border_type: u8,
    /// Feature `deriveElementLineColor` (default true): the line colour comes from the fill colour
    /// and `line_color` is ignored (`AbstractDiagramModelObjectFigure#getLineColor`).
    pub derive_line_color: bool,
    /// A legend (a note with the feature `legend`): its options and rows, drawn instead of a text.
    pub legend: Option<crate::legend::RenderLegend>,
}

/// The image a figure draws (archive path), as Archi picks it (`IconicDelegate#getImagePath`,
/// knowledge/archi-internals/diagram-model.md §12): the own image of image objects, groups, notes
/// and view references; for an element figure its own image if `imageSource` is CUSTOM (1), else
/// the image of its first specialization.
pub fn figure_image(model: &Model, o: &DiagramObject, element: Option<&Element>) -> Option<String> {
    figure_image_with(o, element, |id| {
        model.common.extra_children.iter().find(|n| n.name == "profile" && n.attr("id") == Some(id)).and_then(|n| n.attr("imagePath")).map(str::to_string)
    })
}

fn figure_image_with(o: &DiagramObject, element: Option<&Element>, profile_image: impl Fn(&str) -> Option<String>) -> Option<String> {
    let own = attr(&o.common, "imagePath");
    // Groups, notes, view references and image objects only have their own image.
    if o.kind != "DiagramObject" || feature(&o.common, "imageSource") == Some("1") {
        return own;
    }
    let first = element.and_then(|e| attr(&e.common, "profiles")).and_then(|p| p.split_whitespace().next().map(str::to_string))?;
    profile_image(&first)
}

/// A `<feature name=… value=…/>` of an object.
fn feature<'a>(c: &'a Common, name: &str) -> Option<&'a str> {
    c.extra_children.iter().find(|n| n.name == "feature" && n.attr("name") == Some(name)).and_then(|n| n.attr("value"))
}

/// Pixel size from a PNG, GIF or JPEG header.
pub fn image_size(b: &[u8]) -> Option<(u32, u32)> {
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) && b.len() >= 24 {
        return Some((u32::from_be_bytes(b[16..20].try_into().ok()?), u32::from_be_bytes(b[20..24].try_into().ok()?)));
    }
    if b.starts_with(b"GIF8") && b.len() >= 10 {
        return Some((u16::from_le_bytes([b[6], b[7]]) as u32, u16::from_le_bytes([b[8], b[9]]) as u32));
    }
    if b.starts_with(&[0xFF, 0xD8]) {
        // Walk the segments to a start-of-frame marker.
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xFF {
                return None;
            }
            let marker = b[i + 1];
            let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
            if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
                return Some((u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32, u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32));
            }
            i += 2 + len;
        }
    }
    None
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RenderConnection {
    pub id: String,
    pub kind: String,
    /// Source and target diagram object ids.
    pub source_id: String,
    pub target_id: String,
    /// Number of stored bendpoints (`points` = anchor, bendpoints…, anchor).
    pub bendpoints: usize,
    pub relationship_kind: Option<String>,
    pub relationship_id: Option<String>,
    pub name: String,
    pub points: Vec<(f64, f64)>,
    pub line_color: Option<String>,
    /// Access relationship: 0 write (default), 1 read, 2 unspecified (`access`), 3 read/write.
    pub access_type: u8,
    /// Directed association.
    pub directed: bool,
    /// Influence strength label (`+`, `++`, …).
    pub strength: Option<String>,
    /// The label drawn on the line: empty when the name is hidden (`nameVisible` false), else the
    /// label expression's result or the trimmed name.
    pub label: String,
    /// Its relationship or one of its ends is not allowed by the viewpoint.
    pub ghost: bool,
    /// SWT `FontData` string of the label; `None` = the default view font.
    pub font: Option<String>,
    pub font_color: Option<String>,
    /// Line width 1..3.
    pub line_width: u8,
    /// `textPosition`: 0 source, 1 middle (default), 2 target.
    pub text_position: u8,
    /// `textRelativePosition`: the offset of a middle label, Draw2d's `PositionConstants` flags
    /// (2 = centre, the default).
    pub text_offset: u8,
    /// Where these put the label.
    pub label_spot: LabelSpot,
    /// Alignment of a label with several lines: 1 left, 2 centre (default), 4 right.
    pub text_alignment: u8,
    /// A plain connection's `type` flags: line style and arrowheads (0 on relationships).
    pub line_type: u32,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RenderView {
    pub id: String,
    pub name: String,
    /// Viewpoint id as stored (`""` = none; an unknown id behaves as none).
    pub viewpoint: String,
    pub nodes: Vec<RenderNode>,
    pub connections: Vec<RenderConnection>,
}

#[derive(Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// An attribute not modelled explicitly (kept in `extra_attrs`).
/// The id of the view a view reference shows.
pub(crate) fn referenced_view(o: &DiagramObject) -> Option<&str> {
    let model = o.common.extra_attrs.iter().find(|(k, _)| k == "model").map(|(_, v)| v.as_str());
    model.filter(|_| o.kind == "DiagramModelReference")
}

/// The concepts a view shows, by id. Looked up in the index if there is one, else collected in one
/// walk over the model: a view shows a few of them, a map of all would cost more than the drawing.
pub(crate) struct Concepts<'m> {
    pub elements: HashMap<&'m str, &'m Element>,
    pub relationships: HashMap<&'m str, &'m Relationship>,
}

impl<'m> Concepts<'m> {
    fn shown_on(model: &'m Model, diagram: &Diagram, at: Option<Indexed<'m>>) -> Self {
        fn walk<'d>(list: &'d [DiagramObject], out: &mut HashSet<&'d str>) {
            for o in list {
                out.extend(o.archimate_element.as_deref());
                out.extend(o.source_connections.iter().filter_map(|c| c.archimate_relationship.as_deref()));
                walk(&o.children, out);
            }
        }
        let mut ids = HashSet::new();
        walk(&diagram.children, &mut ids);
        let mut out = Concepts { elements: HashMap::new(), relationships: HashMap::new() };
        let mut add = |item: &'m Item| match item {
            Item::Element(e) => drop(out.elements.insert(&e.common.id, e)),
            Item::Relationship(r) => drop(out.relationships.insert(&r.common.id, r)),
            _ => {}
        };
        match at {
            Some(at) => ids.into_iter().filter_map(|id| at.item(id)).for_each(add),
            None if ids.is_empty() => {}
            None => {
                for f in model.all_folders() {
                    f.items.iter().filter(|i| i.id().is_some_and(|id| ids.contains(id))).for_each(&mut add);
                }
            }
        }
        out
    }
}

/// Name and kind of the view `id`, sketches and canvases (which Beam only keeps) included.
fn view_info(model: &Model, id: &str, at: Option<Indexed>) -> Option<(String, String)> {
    let item = match at {
        Some(at) => at.item(id),
        None => model.all_folders().into_iter().flat_map(|f| &f.items).find(|i| i.id() == Some(id)),
    };
    match item? {
        Item::Diagram(d) => Some((d.common.name.clone().unwrap_or_default(), "ArchimateDiagramModel".into())),
        Item::Other(n) => {
            let kind = n.attr("xsi:type").unwrap_or_default().rsplit(':').next().unwrap_or_default();
            Some((n.attr("name").unwrap_or_default().to_string(), kind.to_string()))
        }
        _ => None,
    }
}

/// `textPosition` of a connection; its default is the middle.
fn text_position(c: &Connection) -> u8 {
    attr(&c.common, "textPosition").and_then(|v| v.parse().ok()).unwrap_or(1)
}

fn text_offset(c: &Connection) -> u8 {
    feature(&c.common, "textRelativePosition").and_then(|v| v.parse().ok()).unwrap_or(2)
}

/// The `type` flags; only plain connections are drawn by them.
fn line_type(c: &Connection) -> u32 {
    if c.archimate_relationship.is_some() {
        return 0;
    }
    attr(&c.common, "type").and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn attr(c: &Common, key: &str) -> Option<String> {
    c.extra_attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
}

/// A stored colour if it is one, `#rrggbb` as Archi reads it (`ColorFactory.convertStringToRGB`), else
/// the default. The UI puts colours into SVG markup, so a crafted file must not get other text there.
fn colour(value: Option<&str>) -> Option<String> {
    let hex = value?.strip_prefix('#')?;
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{hex}"))
}

/// Temporary geometry change of one diagram object while it is dragged: offset and size change,
/// in view coordinates. Nested objects move with it.
#[derive(Debug, Clone, Copy, Default, serde::Deserialize)]
pub struct Preview {
    pub dx: f64,
    pub dy: f64,
    #[serde(default)]
    pub dw: f64,
    #[serde(default)]
    pub dh: f64,
    /// For a connection: a bendpoint being dragged (absolute position), moved or newly inserted.
    #[serde(default)]
    pub bend: Option<BendPreview>,
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub struct BendPreview {
    pub index: usize,
    pub insert: bool,
    pub x: f64,
    pub y: f64,
}

pub fn render_view(model: &Model, diagram: &Diagram) -> RenderView {
    render(model, diagram, &HashMap::new(), None)
}

/// As [`render_view_preview`], with the model's id index: costs what the view holds, not what the
/// model holds.
pub fn render_view_indexed(at: Indexed, diagram: &Diagram, preview: &HashMap<String, Preview>) -> RenderView {
    render(at.model, diagram, preview, Some(at))
}

/// Connections that end at each other in a circle, each with the figure that has it: Archi overflows its stack at
/// them, Beam makes none (`edit/circles.rs`), but a model of an earlier version can have one. They are drawn, or
/// nobody could give one of them another end: an end that waits for the circle itself is at that figure.
fn circle_openers<'a>(diagram: &'a Diagram, left: &[&'a Connection]) -> Vec<(&'a str, &'a str)> {
    /// A file can name as many as it likes, and each is looked at from the start.
    const MOST: usize = 1000;
    if left.len() > MOST {
        return Vec::new();
    }
    let ends: HashMap<&str, [&str; 2]> = left.iter().map(|c| (c.common.id.as_str(), [c.source.as_str(), c.target.as_str()])).collect();
    let on_circle = |id: &str| {
        let (mut todo, mut seen) = (ends[id].to_vec(), std::collections::HashSet::new());
        while let Some(x) = todo.pop() {
            if x == id {
                return true;
            }
            if seen.insert(x) {
                todo.extend(ends.get(x).into_iter().flatten());
            }
        }
        false
    };
    let mut out = Vec::new();
    crate::edit::walk_objects(&diagram.children, &mut |o| {
        let ids = o.source_connections.iter().map(|c| c.common.id.as_str());
        out.extend(ids.filter(|id| ends.contains_key(id) && on_circle(id)).map(|id| (id, o.common.id.as_str())));
    });
    out
}

/// The order in which GEF makes a view's connection edit parts, which is the order Draw2d routes
/// them in on a fresh viewer: each figure is refreshed after the figures nested in it
/// (`AbstractEditPart.addNotify` → `refresh` → `refreshChildren` first), then makes its source
/// connections, then its target connections, each only once (`createOrFindConnection`); a new
/// connection at once makes the connections attached to it (its own `addNotify` → `refresh`).
/// Checked with the Manhattan oracle (rows reserved in this order).
fn gef_connection_order(diagram: &Diagram) -> Vec<&str> {
    let mut all: Vec<&Connection> = Vec::new();
    fn collect<'a>(objs: &'a [DiagramObject], all: &mut Vec<&'a Connection>) {
        for o in objs {
            all.extend(o.source_connections.iter());
            collect(&o.children, all);
        }
    }
    collect(&diagram.children, &mut all);
    let by_id: HashMap<&str, &Connection> = all.iter().map(|c| (c.common.id.as_str(), *c)).collect();
    struct Order<'a> {
        all: Vec<&'a Connection>,
        by_id: HashMap<&'a str, &'a Connection>,
        done: std::collections::HashSet<&'a str>,
        out: Vec<&'a str>,
    }
    impl<'a> Order<'a> {
        /// The connections of an end (figure or connection): its source ones, then its target ones.
        fn end(&mut self, id: &str, targets: &'a [String]) {
            let sources: Vec<&'a str> = self.all.iter().filter(|c| c.source == id).map(|c| c.common.id.as_str()).collect();
            for c in sources.into_iter().chain(targets.iter().map(String::as_str)) {
                self.make(c);
            }
        }
        fn make(&mut self, id: &str) {
            let Some(c) = self.by_id.get(id).copied() else { return };
            if self.done.insert(&c.common.id) {
                self.out.push(&c.common.id);
                self.end(&c.common.id, &c.target_connections);
            }
        }
        fn figure(&mut self, o: &'a DiagramObject) {
            for child in &o.children {
                self.figure(child);
            }
            self.end(&o.common.id, &o.target_connections);
        }
    }
    let mut order = Order { all, by_id, done: Default::default(), out: Vec::new() };
    for o in &diagram.children {
        order.figure(o);
    }
    order.out
}

/// As [`render_view`], with some objects moved/resized (live drag feedback: connections follow
/// the dragged figures as in Archi, the model is not changed).
pub fn render_view_preview(model: &Model, diagram: &Diagram, preview: &HashMap<String, Preview>) -> RenderView {
    render(model, diagram, preview, None)
}

fn render(model: &Model, diagram: &Diagram, preview: &HashMap<String, Preview>, at: Option<Indexed>) -> RenderView {
    let concepts = Concepts::shown_on(model, diagram, at);
    let (element_kinds, rel_kinds) = (&concepts.elements, &concepts.relationships);

    let mut nodes = Vec::new();
    let mut rects: HashMap<String, Rect> = HashMap::new();
    let mut pending: Vec<&Connection> = Vec::new();

    #[allow(clippy::too_many_arguments)]
    fn walk<'a>(
        objs: &'a [DiagramObject],
        parent: Option<&str>,
        origin: (f64, f64),
        depth: u32,
        elements: &HashMap<&str, &Element>,
        images: &dyn Fn(&DiagramObject, Option<&Element>) -> Option<String>,
        preview: &HashMap<String, Preview>,
        nodes: &mut Vec<RenderNode>,
        rects: &mut HashMap<String, Rect>,
        pending: &mut Vec<&'a Connection>,
    ) {
        for o in objs {
            let b = o.bounds.unwrap_or_default();
            let (dw, dh) = DEFAULT_FIGURE_SIZE;
            let mut rect = Rect {
                x: origin.0 + b.x as f64,
                y: origin.1 + b.y as f64,
                w: if b.width < 0 { dw } else { b.width } as f64,
                h: if b.height < 0 { dh } else { b.height } as f64,
            };
            if let Some(p) = preview.get(&o.common.id) {
                // Same minimum size as the resize handle (20 x 15).
                rect = Rect {
                    x: rect.x + p.dx,
                    y: rect.y + p.dy,
                    w: if p.dw != 0.0 { (rect.w + p.dw).max(20.0) } else { rect.w },
                    h: if p.dh != 0.0 { (rect.h + p.dh).max(15.0) } else { rect.h },
                };
            }
            let element = o.archimate_element.as_deref().and_then(|id| elements.get(id));
            let name = o
                .common
                .name
                .clone()
                .or_else(|| element.and_then(|e| e.common.name.clone()))
                // Notes keep their text in a <content> child.
                .or_else(|| o.common.extra_children.iter().find(|c| c.name == "content").map(|c| c.text.clone()))
                .unwrap_or_default();
            nodes.push(RenderNode {
                id: o.common.id.clone(),
                kind: o.kind.clone(),
                element_kind: element.map(|e| e.kind.clone()),
                element_id: o.archimate_element.clone(),
                parent_id: parent.map(str::to_string),
                view_id: None,
                view_kind: None,
                label: String::new(),
                name,
                x: rect.x,
                y: rect.y,
                width: rect.w,
                height: rect.h,
                depth,
                fill_color: colour(attr(&o.common, "fillColor").as_deref()),
                line_color: colour(attr(&o.common, "lineColor").as_deref()),
                font_color: colour(attr(&o.common, "fontColor").as_deref()),
                figure_type: attr(&o.common, "type").and_then(|v| v.parse().ok()).unwrap_or(0),
                text_alignment: attr(&o.common, "textAlignment").and_then(|v| v.parse().ok()),
                text_position: attr(&o.common, "textPosition").and_then(|v| v.parse().ok()),
                image: images(o, element.copied()),
                own_image: attr(&o.common, "imagePath"),
                image_source: feature(&o.common, "imageSource").and_then(|v| v.parse().ok()).unwrap_or(0),
                icon_visible: feature(&o.common, "iconVisible").and_then(|v| v.parse().ok()).unwrap_or(0),
                image_position: attr(&o.common, "imagePosition").and_then(|v| v.parse().ok()).unwrap_or(2),
                image_size: None,
                ghost: false,
                font: attr(&o.common, "font").filter(|f| !f.is_empty()),
                line_width: attr(&o.common, "lineWidth").and_then(|v| v.parse().ok()).unwrap_or(1),
                alpha: attr(&o.common, "alpha").and_then(|v| v.parse().ok()).unwrap_or(255),
                line_alpha: feature(&o.common, "lineAlpha").and_then(|v| v.parse().ok()).unwrap_or(255),
                gradient: feature(&o.common, "gradient").and_then(|v| v.parse().ok()).unwrap_or(-1),
                // `getDefaultFeatureValue(lineStyle)`: a Grouping is dashed, everything else solid.
                line_style: feature(&o.common, "lineStyle")
                    .and_then(|v| v.parse::<i8>().ok())
                    .filter(|v| (0..=3).contains(v))
                    .map(|v| v as u8)
                    .unwrap_or(if element.is_some_and(|e| e.kind == "Grouping") { 1 } else { 0 }),
                icon_color: colour(feature(&o.common, "iconColor")),
                border_color: colour(attr(&o.common, "borderColor").as_deref()),
                junction_type: match element {
                    Some(e) if e.kind == "Junction" => if attr(&e.common, "type").as_deref() == Some("or") { "or" } else { "and" }.to_string(),
                    _ => String::new(),
                },
                border_type: attr(&o.common, "borderType").and_then(|v| v.parse().ok()).unwrap_or(0),
                derive_line_color: feature(&o.common, "deriveElementLineColor") != Some("false"),
                legend: None,
            });
            rects.insert(o.common.id.clone(), rect);
            pending.extend(o.source_connections.iter());
            walk(&o.children, Some(o.common.id.as_str()), (rect.x, rect.y), depth + 1, elements, images, preview, nodes, rects, pending);
        }
    }
    // Specialization images by profile id.
    let profile_images: HashMap<&str, &str> =
        model.common.extra_children.iter().filter(|n| n.name == "profile").filter_map(|n| Some((n.attr("id")?, n.attr("imagePath")?))).collect();
    let images = |o: &DiagramObject, element: Option<&Element>| figure_image_with(o, element, |id| profile_images.get(id).map(|p| p.to_string()));
    walk(&diagram.children, None, (0.0, 0.0), 0, element_kinds, &images, preview, &mut nodes, &mut rects, &mut pending);

    // Archi hides connections between an object and its direct parent (nesting already shows the
    // relationship; `DiagramModelUtils#shouldBeHiddenConnection`, all 11 types hidden by default),
    // and connections attached to hidden ones. They stay in the model.
    let parent_of: HashMap<&str, &str> = nodes.iter().filter_map(|n| Some((n.id.as_str(), n.parent_id.as_deref()?))).collect();
    let nested = |a: &str, b: &str| parent_of.get(a) == Some(&b) || parent_of.get(b) == Some(&a);
    let mut hidden: std::collections::HashSet<&str> = std::collections::HashSet::new();
    loop {
        let before = hidden.len();
        for c in &pending {
            if nested(&c.source, &c.target) || hidden.contains(c.source.as_str()) || hidden.contains(c.target.as_str()) {
                hidden.insert(&c.common.id);
            }
        }
        if hidden.len() == before {
            break;
        }
    }

    // Geometry as Archi computes it (crate::anchors): figure ends through Archi's OrthogonalAnchor
    // (Junctions: EllipseAnchor), ends on connections at that connection's midpoint, relative
    // bendpoints from the two reference points. A connection whose end is another connection is
    // routed after it, so the loop below resolves them in dependency order.
    use crate::anchors::{self, IRect};
    let figure: HashMap<&str, (IRect, (i32, i32), bool)> = nodes
        .iter()
        .map(|n| {
            let r = IRect { x: n.x.round() as i32, y: n.y.round() as i32, w: n.width.round() as i32, h: n.height.round() as i32 };
            let corner = anchors::corner(n.element_kind.as_deref(), n.figure_type, r.w, r.h);
            (n.id.as_str(), (r, corner, n.element_kind.as_deref() == Some("Junction")))
        })
        .collect();
    let visible: Vec<&Connection> = pending.into_iter().filter(|c| !hidden.contains(c.common.id.as_str())).collect();
    // FanRouter index: the n-th straight connection between the same two ends, in route order.
    let mut fan_index: HashMap<&str, usize> = HashMap::new();
    let mut pairs: HashMap<(&str, &str), usize> = HashMap::new();
    for c in visible.iter().filter(|c| c.bendpoints.is_empty()) {
        let key = if c.source <= c.target { (c.source.as_str(), c.target.as_str()) } else { (c.target.as_str(), c.source.as_str()) };
        let n = pairs.entry(key).or_insert(0);
        *n += 1;
        fan_index.insert(c.common.id.as_str(), *n);
    }
    // Routed connections: id -> (points, figure bounds, label position).
    type Route = (Vec<(i32, i32)>, IRect, LabelSpot);
    let finish = |c: &Connection, points: Vec<(i32, i32)>, (source, target): (IRect, IRect)| -> Route {
        let rel = c.archimate_relationship.as_deref().and_then(|id| rel_kinds.get(id));
        let access = rel.and_then(|r| attr(&r.common, "accessType")).and_then(|v| v.parse().ok()).unwrap_or(0);
        let directed = rel.and_then(|r| attr(&r.common, "directed")).is_some_and(|v| v == "true");
        let decorations = match rel {
            Some(r) => anchors::decorations(&r.kind, &points, access, directed),
            None => anchors::plain_decorations(line_type(c), &points),
        };
        let label = c.common.name.clone().or_else(|| rel.and_then(|r| r.common.name.clone())).unwrap_or_default();
        let position = text_position(c);
        let spot = anchors::label_spot(&points, position, text_offset(c), if position == 0 { source } else { target });
        let bounds = anchors::connection_bounds(&points, &decorations, &label, spot);
        (points, bounds, spot)
    };
    let mut routed: HashMap<&str, Route> = HashMap::new();
    let mut left_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
    // Archi's Manhattan router for the whole view (`connectionRouterType` 2): bendpoints and the
    // FanRouter do not apply (`AbstractDiagramPart.setConnectionRouter`).
    let mut manhattan =
        (attr(&diagram.common, "connectionRouterType").as_deref() == Some(crate::manhattan::ROUTER_MANHATTAN)).then(crate::manhattan::Manhattan::default);
    let mut left: Vec<&Connection> = visible.clone();
    if manhattan.is_some() {
        // The Manhattan router's reserved rows depend on the routing order: GEF's, the order the
        // connection edit parts are made in (`gef_connection_order`).
        let rank: HashMap<&str, usize> = gef_connection_order(diagram).into_iter().enumerate().map(|(i, id)| (id, i)).collect();
        left.sort_by_key(|c| rank.get(c.common.id.as_str()).copied().unwrap_or(usize::MAX));
    }
    // The connection of a circle (`circle_openers`) that is routed next.
    let mut open: Option<(&str, &str)> = None;
    let mut circles = None;
    loop {
        let before = left.len();
        left.retain(|c| {
            enum End<'e> {
                Figure(IRect, (i32, i32), bool),
                Line(&'e [(i32, i32)], IRect),
            }
            let end = |id: &str| -> Option<End> {
                if let Some(&(r, corner, junction)) = figure.get(id) {
                    return Some(End::Figure(r, corner, junction));
                }
                if let Some((p, b, _)) = routed.get(id) {
                    return Some(End::Line(p.as_slice(), *b));
                }
                let around = open.filter(|(of, _)| *of == c.common.id && left_ids.contains(id)).and_then(|(_, owner)| figure.get(owner));
                around.map(|&(r, corner, junction)| End::Figure(r, corner, junction))
            };
            let (Some(s), Some(t)) = (end(&c.source), end(&c.target)) else { return true };
            let reference = |e: &End| match e {
                End::Figure(r, _, _) => r.center(),
                End::Line(_, b) => b.center(),
            };
            let remote = |e: &End| match e {
                End::Figure(r, _, _) => *r,
                End::Line(_, b) => *b,
            };
            let locate = |e: &End, toward: (i32, i32), other: IRect| match e {
                End::Figure(r, _, true) => anchors::ellipse(*r, toward),
                End::Figure(r, corner, false) => anchors::orthogonal(*r, *corner, toward, Some(other)),
                End::Line(p, _) => anchors::midpoint(p),
            };
            let (sref, tref) = (reference(&s), reference(&t));
            if let Some(router) = manhattan.as_mut() {
                let first = locate(&s, tref, remote(&t));
                let last = locate(&t, sref, remote(&s));
                let points = router.route(first, last, remote(&s), remote(&t));
                let ends = (remote(&s), remote(&t));
                routed.insert(&c.common.id, finish(c, points, ends));
                return false;
            }
            // Draw2d RelativeBendpoint: weight (i + 1) / (n + 1), the point floored (PrecisionPoint).
            let n = c.bendpoints.len();
            let mids: Vec<(i32, i32)> = c
                .bendpoints
                .iter()
                .enumerate()
                .map(|(i, bp)| {
                    // `weight` is a float, `1.0 - weight` a double (RelativeBendpoint.getLocation).
                    let w = ((i as f32 + 1.0) / (n as f32 + 1.0)) as f64;
                    let k = 1.0 - w;
                    let a = ((sref.0 + bp.start_x) as f64, (sref.1 + bp.start_y) as f64);
                    let b = ((tref.0 + bp.end_x) as f64, (tref.1 + bp.end_y) as f64);
                    ((a.0 * k + b.0 * w + 1e-9).floor() as i32, (a.1 * k + b.1 * w + 1e-9).floor() as i32)
                })
                .collect();
            let mut mids = mids;
            if let Some(b) = preview.get(c.common.id.as_str()).and_then(|p| p.bend) {
                let at = (b.x.round() as i32, b.y.round() as i32);
                if b.insert {
                    mids.insert(b.index.min(mids.len()), at);
                } else if let Some(m) = mids.get_mut(b.index) {
                    *m = at;
                }
            }
            let first = locate(&s, *mids.first().unwrap_or(&tref), remote(&t));
            let last = locate(&t, *mids.last().unwrap_or(&sref), remote(&s));
            let mut points = vec![first];
            points.extend(mids);
            points.push(last);
            if let Some(&i) = fan_index.get(c.common.id.as_str()) {
                anchors::fan(&mut points, i);
            }
            let ends = (remote(&s), remote(&t));
            routed.insert(&c.common.id, finish(c, points, ends));
            false
        });
        if left.len() == before {
            let circles = circles.get_or_insert_with(|| {
                left_ids = left.iter().map(|c| c.common.id.as_str()).collect();
                circle_openers(diagram, &left).into_iter()
            });
            open = circles.next();
            if open.is_none() {
                break;
            }
        }
    }
    let connections: Vec<RenderConnection> = visible
        .into_iter()
        .filter_map(|c| {
            let (points, _, spot) = routed.get(c.common.id.as_str())?;
            let rel = c.archimate_relationship.as_deref().and_then(|id| rel_kinds.get(id));
            Some(RenderConnection {
                id: c.common.id.clone(),
                kind: c.kind.clone(),
                source_id: c.source.clone(),
                target_id: c.target.clone(),
                bendpoints: c.bendpoints.len(),
                relationship_kind: rel.map(|r| r.kind.clone()),
                relationship_id: c.archimate_relationship.clone(),
                name: c.common.name.clone().or_else(|| rel.and_then(|r| r.common.name.clone())).unwrap_or_default(),
                label: String::new(),
                points: points.iter().map(|&(x, y)| (x as f64, y as f64)).collect(),
                line_color: colour(attr(&c.common, "lineColor").as_deref()),
                access_type: rel.and_then(|r| attr(&r.common, "accessType")).and_then(|v| v.parse().ok()).unwrap_or(0),
                directed: rel.and_then(|r| attr(&r.common, "directed")).is_some_and(|v| v == "true"),
                strength: rel.and_then(|r| attr(&r.common, "strength")),
                ghost: false,
                font: attr(&c.common, "font").filter(|f| !f.is_empty()),
                font_color: colour(attr(&c.common, "fontColor").as_deref()),
                line_width: attr(&c.common, "lineWidth").and_then(|v| v.parse().ok()).unwrap_or(1),
                text_position: text_position(c),
                text_offset: text_offset(c),
                label_spot: *spot,
                text_alignment: attr(&c.common, "textAlignment").and_then(|v| v.parse().ok()).unwrap_or(2),
                line_type: line_type(c),
            })
        })
        .collect();

    // Viewpoint ghosting (`ViewpointManager.isAllowedDiagramModelComponent`).
    let viewpoint = diagram.viewpoint.as_deref().unwrap_or("");
    for n in &mut nodes {
        n.image_size = n.image.as_ref().and_then(|p| model.images.get(p)).and_then(|b| image_size(b));
        n.ghost = n.element_kind.as_deref().is_some_and(|k| !crate::viewpoints::is_allowed(viewpoint, k));
    }
    let mut ghosted: std::collections::HashSet<String> = nodes.iter().filter(|n| n.ghost).map(|n| n.id.clone()).collect();
    let mut connections = connections;
    for c in connections.iter_mut() {
        let kind_ok = c.relationship_kind.as_deref().is_none_or(|k| crate::viewpoints::is_allowed(viewpoint, k));
        c.ghost = c.relationship_kind.is_some() && !kind_ok;
    }
    // An end can be another connection, and Archi checks ends recursively: spread to a fixed point.
    loop {
        let mut changed = false;
        for c in connections.iter_mut().filter(|c| c.relationship_kind.is_some() && !c.ghost) {
            if ghosted.contains(&c.source_id) || ghosted.contains(&c.target_id) {
                c.ghost = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
        ghosted.extend(connections.iter().filter(|c| c.ghost).map(|c| c.id.clone()));
    }

    // Labels as Archi draws them: label expressions, hidden connection names.
    let mut objs: HashMap<&str, &DiagramObject> = HashMap::new();
    let mut conns: HashMap<&str, &Connection> = HashMap::new();
    fn collect<'a>(list: &'a [DiagramObject], objs: &mut HashMap<&'a str, &'a DiagramObject>, conns: &mut HashMap<&'a str, &'a Connection>) {
        for o in list {
            objs.insert(&o.common.id, o);
            for c in &o.source_connections {
                conns.insert(&c.common.id, c);
            }
            collect(&o.children, objs, conns);
        }
    }
    collect(&diagram.children, &mut objs, &mut conns);
    let expr = |c: &Common| crate::labels::feature(c, "labelExpression").is_some();
    let ix = (objs.values().any(|o| expr(&o.common)) || conns.values().any(|c| expr(&c.common)))
        .then(|| at.map_or_else(|| crate::labels::Index::new(model), crate::labels::Index::of));
    for n in &mut nodes {
        // A view reference has its view's name (`DiagramModelReference.getName`).
        if let Some(view) = objs.get(n.id.as_str()).and_then(|o| referenced_view(o)) {
            (n.name, n.view_kind) = view_info(model, view, at).map(|(name, kind)| (name, Some(kind))).unwrap_or_default();
            n.view_id = Some(view.to_string());
        }
        n.label = match (&ix, objs.get(n.id.as_str())) {
            (Some(ix), Some(o)) => crate::labels::figure_label(crate::labels::shared(), ix, o, &n.name),
            _ => n.name.clone(),
        };
    }
    // Legends list what the view shows (crate::legend).
    for n in nodes.iter_mut().filter(|n| n.kind == "Note") {
        n.legend = objs
            .get(n.id.as_str())
            .and_then(|o| crate::legend::options_of(o))
            .map(|options| crate::legend::RenderLegend { entries: crate::legend::entries(model, diagram, &concepts, &options), options });
    }
    for c in connections.iter_mut() {
        c.label = match conns.get(c.id.as_str()) {
            Some(conn) => match &ix {
                Some(ix) => crate::labels::connection_label(crate::labels::shared(), ix, conn, &c.name),
                None if crate::labels::feature(&conn.common, "nameVisible") == Some("false") => String::new(),
                None => c.name.trim().to_string(),
            },
            None => c.name.clone(),
        };
        // InfluenceConnectionFigure.setText: the strength after the label unless it shows already.
        if let (Some(conn), Some(s)) = (conns.get(c.id.as_str()), c.strength.as_deref()) {
            if !s.is_empty() && crate::labels::feature(&conn.common, "nameVisible") != Some("false") && !c.label.contains(s) {
                c.label = format!("{} {s}", c.label);
            }
        }
    }

    RenderView { id: diagram.common.id.clone(), name: diagram.common.name.clone().unwrap_or_default(), viewpoint: viewpoint.to_string(), nodes, connections }
}

#[cfg(test)]
mod tests {
    use super::colour;

    #[test]
    fn only_colours_are_colours() {
        assert_eq!(colour(Some("#fF00a9")).as_deref(), Some("#fF00a9"));
        for other in ["", "#", "red", "#fff", "#ff00a", "#ff00a99", "ff00a9", "#ff00ag", "#ffé0a", "\"><img src=x onerror=alert(1)>"] {
            assert_eq!(colour(Some(other)), None, "{other}");
        }
        assert_eq!(colour(None), None);
    }
}
