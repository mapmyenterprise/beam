//! Open Group ArchiMate Model Exchange File Format (OEF), export and import as Archi 5.10 does it.
//!
//! Spec: `knowledge/archi-internals/open-exchange-format.md` (with citations into
//! `sources/archi/org.opengroup.archimate.xmlexchange`). Oracle: `tests/fixtures/exchange/*.xml`
//! (export, byte for byte) and `*-oef-import.archimate` (import).
//!
//! - Export = `XMLModelExporter` + JDOM `Format.getPrettyFormat()` (CRLF, 2-space indent, `" />"`,
//!   trimmed text). Defaults (colours, Segoe UI 9) are written explicitly, as Archi on Windows
//!   with no user preferences does.
//! - Import = `XMLModelImporter`: always a new model; folder, profile and implicit nested
//!   connection ids are fresh. XSD validation is not done; a document whose root is not
//!   `{http://www.opengroup.org/xsd/archimate/3.0/}model` is rejected with Xerces' message.

use std::collections::HashMap;

use crate::catalog;
use crate::edit::{empty_model, IdGen};
use crate::model::*;
use crate::xml::{self, Node};

pub const NS_ARCHIMATE3: &str = "http://www.opengroup.org/xsd/archimate/3.0/";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_XML: &str = "http://www.w3.org/XML/1998/namespace";
const SCHEMA_LOCATION: &str = "http://www.opengroup.org/xsd/archimate/3.1/archimate3_Diagram.xsd";
const EOL: &str = "\r\n";

/// Default view font on Windows (`FontFactory.getDefaultUserViewFontData`), SWT `FontData.toString()`.
const DEFAULT_FONT_NAME: &str = "Segoe UI";
const DEFAULT_FONT_HEIGHT: i32 = 9;

/// Language Archi's importer prefers among `xml:lang` variants (JVM default locale; `en` here).
const IMPORT_LANG: &str = "en";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OefExportOptions {
    /// Write `<organizations>` (folder structure). Archi CLI `--xmlexchange.exportFolders`.
    pub folders: bool,
    /// `xml:lang` on texts. Archi CLI `--xmlexchange.exportLang`; `None` = no `xml:lang` at all.
    pub lang: Option<String>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum OefError {
    /// Not well-formed XML.
    #[error("XML error: {0}")]
    Xml(String),
    /// Not an Open Exchange document (Archi's XSD validation rejects it with this Xerces message).
    #[error("{0}")]
    NotOef(String),
    /// Archi's importer error (`XMLModelParserException` / `IOException`, text from `messages.properties`).
    #[error("{0}")]
    Parse(String),
}

// ───────────────────────────── shared tables ─────────────────────────────

/// OEF relationship type names (`XMLTypeMapper`); EClass = name + `Relationship`.
const RELATIONSHIPS: [&str; 11] = [
    "Assignment", "Access", "Association", "Composition", "Aggregation", "Serving", "Triggering", "Flow",
    "Realization", "Specialization", "Influence",
];

/// Archi viewpoint id ↔ exchange name (`XMLTypeMapper.ViewPointsMapping`).
const VIEWPOINTS: [(&str, &str); 25] = [
    ("organization", "Organization"),
    ("information_structure", "Information Structure"),
    ("technology", "Technology"),
    ("layered", "Layered"),
    ("physical", "Physical"),
    ("product", "Product"),
    ("application_structure", "Application Structure"),
    ("application_usage", "Application Usage"),
    ("technology_usage", "Technology Usage"),
    ("business_process_cooperation", "Business Process Cooperation"),
    ("application_cooperation", "Application Cooperation"),
    ("service_realization", "Service Realization"),
    ("implementation_deployment", "Implementation and Deployment"),
    ("goal_realization", "Goal Realization"),
    ("requirements_realization", "Requirements Realization"),
    ("motivation", "Motivation"),
    ("strategy", "Strategy"),
    ("capability", "Capability Map"),
    ("outcome_realization", "Outcome Realization"),
    ("resource", "Resource Map"),
    ("project", "Project"),
    ("migration", "Migration"),
    ("implementation_migration", "Implementation and Migration"),
    ("stakeholder", "Stakeholder"),
    ("value_stream", "Value Stream"),
];

fn attr<'a>(c: &'a Common, key: &str) -> Option<&'a str> {
    c.extra_attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn feature<'a>(c: &'a Common, name: &str) -> Option<&'a str> {
    c.extra_children.iter().find(|n| n.name == "feature" && n.attr("name") == Some(name)).and_then(|n| n.attr("value"))
}

type Rgb = (i32, i32, i32);

/// `ColorFactory.convertStringToRGB`: `#rrggbb`, else `None`.
fn parse_rgb(s: Option<&str>) -> Option<Rgb> {
    let s = s?;
    let hex = s.strip_prefix('#')?;
    if hex.len() < 6 || !hex.is_char_boundary(2) || !hex.is_char_boundary(4) || !hex.is_char_boundary(6) {
        return None;
    }
    let p = |r: std::ops::Range<usize>| i32::from_str_radix(&hex[r], 16).ok();
    Some((p(0..2)?, p(2..4)?, p(4..6)?))
}

fn rgb_hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// Inbuilt default fill colour (`ColorFactory.getDefaultFillColor` without user preferences;
/// knowledge/archi-internals/rendering.md §3.1).
fn default_fill(object_kind: &str, element_kind: Option<&str>) -> Rgb {
    match object_kind {
        "DiagramObject" => match element_kind.unwrap_or("") {
            "Junction" => (0, 0, 0),
            "Location" => (237, 207, 226),
            "Grouping" => (255, 255, 255),
            k => match catalog::element_type(k).map(|t| t.folder) {
                Some("strategy") => (245, 222, 170),
                Some("business") => (255, 255, 181),
                Some("application") => (181, 255, 255),
                Some("technology") => (201, 231, 183),
                Some("motivation") => (204, 204, 255),
                Some("implementation_migration") => (255, 224, 224),
                _ => (255, 255, 255),
            },
        },
        "Group" => (210, 215, 215),
        "DiagramModelReference" => (220, 235, 235),
        _ => (255, 255, 255),
    }
}

/// Inbuilt default line colour of a diagram object (connections: black).
fn default_line(object_kind: &str, element_kind: Option<&str>) -> Rgb {
    if object_kind == "DiagramObject" && element_kind == Some("Junction") {
        (0, 0, 0)
    } else {
        (92, 92, 92)
    }
}

// ───────────────────────────── export: JDOM-like writer ─────────────────────────────

#[derive(Debug, Default)]
struct El {
    name: String,
    attrs: Vec<(String, String)>,
    children: Vec<El>,
    text: String,
}

impl El {
    fn new(name: &str) -> Self {
        El { name: name.to_string(), ..Default::default() }
    }
    fn attr(mut self, k: &str, v: impl Into<String>) -> Self {
        self.attrs.push((k.to_string(), v.into()));
        self
    }
    fn set(&mut self, k: &str, v: impl Into<String>) {
        self.attrs.push((k.to_string(), v.into()));
    }
    fn add(&mut self, child: El) -> &mut El {
        self.children.push(child);
        self.children.last_mut().unwrap()
    }
}

fn is_xml_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

/// JDOM `Format.escapeText` (UTF-8 strategy, line separator CRLF).
fn escape_text(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\r' => out.push_str("&#xD;"),
            '\n' => out.push_str(EOL),
            c if (c as u32) > 0xFFFF => out.push_str(&format!("&#x{:x};", c as u32)),
            c => out.push(c),
        }
    }
}

/// JDOM `Format.escapeAttribute`.
fn escape_attr(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '&' => out.push_str("&amp;"),
            '\r' => out.push_str("&#xD;"),
            '\n' => out.push_str("&#xA;"),
            '\t' => out.push_str("&#x9;"),
            c if (c as u32) > 0xFFFF => out.push_str(&format!("&#x{:x};", c as u32)),
            c => out.push(c),
        }
    }
}

/// JDOM pretty format: 2-space indent, CRLF, `TextMode.TRIM`, empty elements as `<x />`.
fn write_el(el: &El, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    out.push_str(&indent);
    out.push('<');
    out.push_str(&el.name);
    for (k, v) in &el.attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        escape_attr(v, out);
        out.push('"');
    }
    let text = el.text.trim_matches(is_xml_ws);
    if el.children.is_empty() {
        if text.is_empty() {
            out.push_str(" />");
        } else {
            out.push('>');
            escape_text(text, out);
            out.push_str("</");
            out.push_str(&el.name);
            out.push('>');
        }
        out.push_str(EOL);
        return;
    }
    out.push('>');
    out.push_str(EOL);
    for c in &el.children {
        write_el(c, depth + 1, out);
    }
    out.push_str(&indent);
    out.push_str("</");
    out.push_str(&el.name);
    out.push('>');
    out.push_str(EOL);
}

/// Java `String.compareTo` (UTF-16 code units), the order of Archi's `TreeMap`.
fn cmp_utf16(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// `checkID`: ids starting with a digit get the `id-` prefix.
fn check_id(id: &str) -> String {
    if id.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("id-{id}")
    } else {
        id.to_string()
    }
}

/// SWT `FontData` as far as the exporter reads it: name, height (`getHeight`), style bits.
struct FontInfo {
    name: String,
    height: i32,
    bold: bool,
    italic: bool,
}

/// SWT (win32) `new FontData(String)`; `None` where SWT throws (Archi then writes `<font>` without
/// name/size, the exception is only printed).
fn parse_font(s: &str) -> Option<FontInfo> {
    let parts: Vec<&str> = s.split('|').collect();
    // version|name|height|style| ... : the 4th separator must exist.
    if parts.len() < 5 || parts[0].parse::<i32>().ok()? != 1 {
        return None;
    }
    let height: f32 = parts[2].trim().parse().ok()?;
    let style: i32 = parts[3].parse().ok()?;
    let mut info = FontInfo {
        name: parts[1].to_string(),
        height: (0.5f32 + height) as i32,
        bold: style & 1 != 0,
        italic: style & 2 != 0,
    };
    // WINDOWS|1|lfHeight|…|lfPitchAndFamily|faceName: the LOGFONT replaces name and style.
    if parts.len() >= 20 && parts[4] == "WINDOWS" && parts[5] == "1" {
        let ints: Option<Vec<i32>> = parts[6..19].iter().map(|p| p.parse::<i32>().ok()).collect();
        if let Some(ints) = ints {
            info.name = parts[19..].join("|");
            info.bold = ints[4] == 700;
            info.italic = (ints[5] as i8) != 0;
        }
    }
    Some(info)
}

struct Exporter<'a> {
    model: &'a Model,
    lang: Option<&'a str>,
    /// Property key → `propid-N` / `specialization`.
    prop_ids: HashMap<String, String>,
    /// Next `propid-N` number.
    next_prop: usize,
    profiles: HashMap<String, String>,
    elements: HashMap<&'a str, &'a Element>,
    diagrams: HashMap<&'a str, &'a Diagram>,
}

/// Absolute geometry and type of one diagram object of the view being written.
struct ObjInfo<'a> {
    abs: Bounds,
    kind: &'a str,
    parent: Option<&'a str>,
}

impl<'a> Exporter<'a> {
    fn new(model: &'a Model, opts: &'a OefExportOptions) -> Self {
        let profiles = model
            .common
            .extra_children
            .iter()
            .filter(|n| n.name == "profile")
            .filter_map(|n| Some((n.attr("id")?.to_string(), n.attr("name").unwrap_or("").to_string())))
            .collect();
        let mut ex = Exporter {
            model,
            lang: opts.lang.as_deref(),
            prop_ids: HashMap::new(),
            next_prop: 1,
            profiles,
            elements: model.elements().map(|e| (e.common.id.as_str(), e)).collect(),
            diagrams: model.diagrams().map(|d| (d.common.id.as_str(), d)).collect(),
        };
        ex.collect_property_keys();
        ex
    }

    // ── property definitions (`getAllUniquePropertyKeysForModel`, model.eAllContents order) ──

    fn key_seen(&mut self, key: &str) {
        if !self.prop_ids.contains_key(key) {
            self.prop_ids.insert(key.to_string(), format!("propid-{}", self.next_prop));
            self.next_prop += 1;
        }
    }

    fn props_seen(&mut self, props: &[Property]) {
        for p in props {
            self.key_seen(p.key.as_deref().unwrap_or(""));
        }
    }

    /// A concept with a primary profile (re)maps `Specialization` to the fixed id (`list.put`);
    /// the `propid-N` counter does not advance.
    fn profile_seen(&mut self, c: &Common) {
        if self.primary_profile(c).is_some() {
            self.prop_ids.insert("Specialization".into(), "specialization".into());
        }
    }

    fn primary_profile(&self, c: &Common) -> Option<&str> {
        let first = attr(c, "profiles")?.split_whitespace().next()?;
        self.profiles.get(first).map(String::as_str)
    }

    fn collect_property_keys(&mut self) {
        let model = self.model;
        for f in &model.folders {
            self.folder_keys(f);
        }
        self.props_seen(&model.common.properties);
    }

    fn folder_keys(&mut self, f: &Folder) {
        for sub in &f.folders {
            self.folder_keys(sub);
        }
        self.props_seen(&f.common.properties);
        for item in &f.items {
            match item {
                Item::Element(e) => {
                    self.profile_seen(&e.common);
                    self.props_seen(&e.common.properties);
                }
                Item::Relationship(r) => {
                    self.profile_seen(&r.common);
                    self.props_seen(&r.common.properties);
                }
                Item::Diagram(d) => {
                    for o in &d.children {
                        self.object_keys(o);
                    }
                    self.props_seen(&d.common.properties);
                }
                Item::Other(n) => self.node_keys(n),
            }
        }
    }

    fn object_keys(&mut self, o: &DiagramObject) {
        for c in &o.source_connections {
            self.props_seen(&c.common.properties);
            for n in &c.common.extra_children {
                self.node_keys(n);
            }
        }
        self.props_seen(&o.common.properties);
        for ch in &o.children {
            self.object_keys(ch);
        }
    }

    fn node_keys(&mut self, n: &Node) {
        if n.name == "property" {
            self.key_seen(n.attr("key").unwrap_or(""));
        }
        for c in &n.children {
            self.node_keys(c);
        }
    }

    // ── text helpers ──

    fn text_el(&self, parent: &mut El, name: &str, text: Option<&str>, mandatory: bool) {
        let text = text.unwrap_or("");
        if mandatory || !text.is_empty() {
            let mut el = El::new(name);
            el.text = text.to_string();
            if let Some(l) = self.lang {
                el.set("xml:lang", l);
            }
            parent.children.push(el);
        }
    }

    fn properties(&self, parent: &mut El, c: &Common, concept: bool) {
        let mut props = El::new("properties");
        let value = |props: &mut El, id: &str, v: &str| {
            let p = props.add(El::new("property").attr("propertyDefinitionRef", id));
            let mut val = El::new("value");
            val.text = v.to_string();
            if let Some(l) = self.lang {
                val.set("xml:lang", l);
            }
            p.children.push(val);
        };
        for p in &c.properties {
            let key = p.key.as_deref().unwrap_or("");
            if !key.is_empty() {
                if let Some(id) = self.prop_ids.get(key) {
                    value(&mut props, id, p.value.as_deref().unwrap_or(""));
                }
            }
        }
        if concept {
            if let Some(name) = self.primary_profile(c) {
                value(&mut props, "specialization", name);
            }
        }
        if !props.children.is_empty() {
            parent.children.push(props);
        }
    }

    // ── model ──

    fn folder_of(&self, kind: &str) -> Option<&'a Folder> {
        self.model.folders.iter().find(|f| f.kind.as_deref() == Some(kind))
    }

    /// `getElements`: the folder's own objects, then sub-folders recursively.
    fn folder_items(f: &'a Folder, out: &mut Vec<&'a Item>) {
        out.extend(f.items.iter());
        for sub in &f.folders {
            Self::folder_items(sub, out);
        }
    }

    fn relationship(&self, r: &Relationship) -> El {
        let short = r.kind.strip_suffix("Relationship").unwrap_or(&r.kind);
        let mut el = El::new("relationship")
            .attr("identifier", check_id(&r.common.id))
            .attr("source", check_id(&r.source))
            .attr("target", check_id(&r.target))
            .attr("xsi:type", short);
        match r.kind.as_str() {
            "InfluenceRelationship" => {
                if let Some(s) = attr(&r.common, "strength").filter(|s| !s.is_empty()) {
                    el.set("modifier", s);
                }
            }
            "AccessRelationship" => {
                let v = match attr(&r.common, "accessType").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0) {
                    1 => "Read",
                    3 => "ReadWrite",
                    2 => "Access",
                    _ => "Write",
                };
                el.set("accessType", v);
            }
            "AssociationRelationship" => {
                if attr(&r.common, "directed") == Some("true") {
                    el.set("isDirected", "true");
                }
            }
            _ => {}
        }
        self.text_el(&mut el, "name", r.common.name.as_deref(), false);
        self.text_el(&mut el, "documentation", r.common.documentation.as_deref(), false);
        self.properties(&mut el, &r.common, true);
        el
    }

    fn finish(&self, root: El) -> String {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
        out.push_str(EOL);
        write_el(&root, 0, &mut out);
        out
    }
}

fn element_type_name(e: &Element) -> String {
    if e.kind == "Junction" {
        if attr(&e.common, "type") == Some("or") { "OrJunction" } else { "AndJunction" }.to_string()
    } else {
        e.kind.clone()
    }
}

/// Export `model` as an Open Exchange Format document, byte-identical to Archi's
/// `XMLModelExporter` (Windows, no user preferences).
pub fn export_oef(model: &Model, opts: &OefExportOptions) -> String {
    let ex = Exporter::new(model, opts);
    ex.export_full(opts.folders)
}

impl<'a> Exporter<'a> {
    fn export_full(&self, folders: bool) -> String {
        // `export` builds the head (name … relationships); finish the rest here in order.
        let m = self.model;
        let mut root = El::new("model")
            .attr("xmlns", NS_ARCHIMATE3)
            .attr("xmlns:xsi", NS_XSI)
            .attr("xsi:schemaLocation", format!("{NS_ARCHIMATE3} {SCHEMA_LOCATION}"))
            .attr("identifier", check_id(&m.common.id));
        self.text_el(&mut root, "name", m.common.name.as_deref(), true);
        self.text_el(&mut root, "documentation", m.purpose.as_deref(), false);
        self.properties(&mut root, &m.common, false);

        let mut elements = El::new("elements");
        for kind in ["strategy", "business", "application", "technology", "motivation", "implementation_migration", "other"] {
            let Some(f) = self.folder_of(kind) else { continue };
            let mut items = Vec::new();
            Self::folder_items(f, &mut items);
            for item in items {
                if let Item::Element(e) = item {
                    let mut el = El::new("element")
                        .attr("identifier", check_id(&e.common.id))
                        .attr("xsi:type", element_type_name(e));
                    self.text_el(&mut el, "name", e.common.name.as_deref(), true);
                    self.text_el(&mut el, "documentation", e.common.documentation.as_deref(), false);
                    self.properties(&mut el, &e.common, true);
                    elements.children.push(el);
                }
            }
        }
        if !elements.children.is_empty() {
            root.children.push(elements);
        }

        let mut rels = El::new("relationships");
        if let Some(f) = self.folder_of(catalog::FOLDER_RELATIONS) {
            let mut items = Vec::new();
            Self::folder_items(f, &mut items);
            for item in items {
                if let Item::Relationship(r) = item {
                    rels.children.push(self.relationship(r));
                }
            }
        }
        if !rels.children.is_empty() {
            root.children.push(rels);
        }

        if folders {
            let mut orgs = El::new("organizations");
            for f in &m.folders {
                if !(f.items.is_empty() && f.folders.is_empty()) {
                    orgs.children.push(self.org_folder(f));
                }
            }
            if !orgs.children.is_empty() {
                root.children.push(orgs);
            }
        }

        if !self.prop_ids.is_empty() {
            let mut defs: Vec<(&String, &String)> = self.prop_ids.iter().collect();
            defs.sort_by(|a, b| cmp_utf16(a.0, b.0));
            let mut el = El::new("propertyDefinitions");
            for (key, id) in defs {
                let d = el.add(El::new("propertyDefinition").attr("identifier", id.as_str()).attr("type", "string"));
                let mut n = El::new("name");
                n.text = key.clone();
                d.children.push(n);
            }
            root.children.push(el);
        }

        self.views(&mut root);
        self.finish(root)
    }

    fn org_folder(&self, f: &Folder) -> El {
        let mut item = El::new("item");
        self.text_el(&mut item, "label", f.common.name.as_deref(), false);
        self.text_el(&mut item, "documentation", f.common.documentation.as_deref(), false);
        for sub in &f.folders {
            item.children.push(self.org_folder(sub));
        }
        for i in &f.items {
            let id = match i {
                Item::Element(e) => &e.common.id,
                Item::Relationship(r) => &r.common.id,
                Item::Diagram(d) => &d.common.id,
                // Sketch and canvas views are not written.
                Item::Other(_) => continue,
            };
            item.children.push(El::new("item").attr("identifierRef", check_id(id)));
        }
        item
    }

    // ── views ──

    /// `model.getDiagramModels()`: Views folder `eAllContents` order (sub-folders before own views).
    fn diagram_items(f: &'a Folder, out: &mut Vec<&'a Item>) {
        for sub in &f.folders {
            Self::diagram_items(sub, out);
        }
        out.extend(f.items.iter());
    }

    fn views(&self, root: &mut El) {
        let mut items = Vec::new();
        if let Some(f) = self.folder_of(catalog::FOLDER_DIAGRAMS) {
            Self::diagram_items(f, &mut items);
        }
        let items: Vec<&Item> = items.into_iter().filter(|i| matches!(i, Item::Diagram(_) | Item::Other(_))).collect();
        if items.is_empty() {
            return;
        }
        let mut views = El::new("views");
        let diagrams = views.add(El::new("diagrams"));
        for item in items {
            if let Item::Diagram(d) = item {
                diagrams.children.push(self.view(d));
            }
        }
        root.children.push(views);
    }

    fn view(&self, d: &'a Diagram) -> El {
        let mut el = El::new("view").attr("identifier", check_id(&d.common.id)).attr("xsi:type", "Diagram");
        let vp = d.viewpoint.as_deref().unwrap_or("");
        if let Some((_, name)) = VIEWPOINTS.iter().find(|(id, _)| *id == vp) {
            el.set("viewpoint", *name);
        }
        self.text_el(&mut el, "name", d.common.name.as_deref(), true);
        self.text_el(&mut el, "documentation", d.common.documentation.as_deref(), false);
        self.properties(&mut el, &d.common, false);

        // Geometry of every object, for absolute bounds and bendpoints.
        let mut info: HashMap<&str, ObjInfo> = HashMap::new();
        fn collect<'b>(objs: &'b [DiagramObject], origin: (i32, i32), parent: Option<&'b str>, info: &mut HashMap<&'b str, ObjInfo<'b>>) {
            for o in objs {
                let b = o.bounds.unwrap_or_default();
                let abs = Bounds { x: origin.0 + b.x, y: origin.1 + b.y, width: b.width, height: b.height };
                info.insert(o.common.id.as_str(), ObjInfo { abs, kind: o.kind.as_str(), parent });
                collect(&o.children, (abs.x, abs.y), Some(o.common.id.as_str()), info);
            }
        }
        collect(&d.children, (0, 0), None, &mut info);

        // Connections in containment pre-order (`view.eAllContents()`).
        let mut conns: Vec<Connection> = Vec::new();
        fn walk_conns(objs: &[DiagramObject], out: &mut Vec<Connection>) {
            for o in objs {
                for c in &o.source_connections {
                    push_conn(c.clone(), out);
                }
                walk_conns(&o.children, out);
            }
        }
        walk_conns(&d.children, &mut conns);

        // Negative-space offset (`XMLExchangeUtils.getNegativeOffsetForDiagram`).
        let mut off = (0i32, 0i32);
        for o in &d.children {
            let b = o.bounds.unwrap_or_default();
            off.0 = off.0.min(b.x);
            off.1 = off.1.min(b.y);
            let mut sub = Vec::new();
            walk_conns(std::slice::from_ref(o), &mut sub);
            for c in &sub {
                for p in bendpoint_positions(c, &info) {
                    off.0 = off.0.min(p.0);
                    off.1 = off.1.min(p.1);
                }
            }
        }

        for o in &d.children {
            self.node(o, &mut el, &info, off);
        }

        for c in &conns {
            let archimate = c.kind == "Connection";
            if archimate {
                let (s, t) = (info.get(c.source.as_str()), info.get(c.target.as_str()));
                if let (Some(s), Some(t)) = (s, t) {
                    if s.kind == "DiagramObject"
                        && t.kind == "DiagramObject"
                        && (s.parent == Some(c.target.as_str()) || t.parent == Some(c.source.as_str()))
                    {
                        continue; // nested connection
                    }
                }
            }
            let mut ce = El::new("connection").attr("identifier", check_id(&c.common.id));
            if archimate {
                ce.set("relationshipRef", check_id(c.archimate_relationship.as_deref().unwrap_or("")));
                ce.set("xsi:type", "Relationship");
            } else {
                ce.set("xsi:type", "Line");
            }
            ce.set("source", check_id(&c.source));
            ce.set("target", check_id(&c.target));
            let style = ce.add(El::new("style"));
            let lw = attr(&c.common, "lineWidth").and_then(|v| v.parse::<i32>().ok()).unwrap_or(1);
            if lw != 1 {
                style.set("lineWidth", lw.to_string());
            }
            let line = parse_rgb(attr(&c.common, "lineColor")).unwrap_or((0, 0, 0));
            style.children.push(rgb_el("lineColor", line, None));
            style.children.push(font_el(&c.common));
            for p in bendpoint_positions(c, &info) {
                ce.children.push(
                    El::new("bendpoint").attr("x", (p.0 - off.0).to_string()).attr("y", (p.1 - off.1).to_string()),
                );
            }
            el.children.push(ce);
        }
        el
    }

    fn node(&self, o: &DiagramObject, parent: &mut El, info: &HashMap<&str, ObjInfo>, off: (i32, i32)) {
        let Some(oi) = info.get(o.common.id.as_str()) else { return };
        let abs = oi.abs;
        let bounds = |el: &mut El| {
            el.set("x", (abs.x - off.0).to_string());
            el.set("y", (abs.y - off.1).to_string());
            el.set("w", abs.width.to_string());
            el.set("h", abs.height.to_string());
        };
        let element = o.archimate_element.as_deref().and_then(|id| self.elements.get(id));
        let mut el = El::new("node").attr("identifier", check_id(&o.common.id));
        match o.kind.as_str() {
            "DiagramObject" => {
                el.set("elementRef", check_id(o.archimate_element.as_deref().unwrap_or("")));
                el.set("xsi:type", "Element");
                bounds(&mut el);
                el.children.push(self.node_style(o, element.map(|e| e.kind.as_str())));
                for c in &o.children {
                    self.node(c, &mut el, info, off);
                }
            }
            "Group" => {
                bounds(&mut el);
                el.set("xsi:type", "Container");
                self.text_el(&mut el, "label", o.common.name.as_deref(), false);
                self.text_el(&mut el, "documentation", o.common.documentation.as_deref(), false);
                el.children.push(self.node_style(o, None));
                for c in &o.children {
                    self.node(c, &mut el, info, off);
                }
            }
            "Note" => {
                el.set("xsi:type", "Label");
                bounds(&mut el);
                let content = o.common.extra_children.iter().find(|n| n.name == "content").map(|n| n.text.as_str());
                self.text_el(&mut el, "label", content, false);
                el.children.push(self.node_style(o, None));
            }
            "DiagramModelReference" => {
                el.set("xsi:type", "Label");
                bounds(&mut el);
                let target = attr(&o.common, "model").and_then(|id| self.diagrams.get(id));
                self.text_el(&mut el, "label", Some(target.and_then(|d| d.common.name.as_deref()).unwrap_or("")), false);
                el.children.push(self.node_style(o, None));
                if let Some(d) = target {
                    el.children.push(El::new("viewRef").attr("ref", check_id(&d.common.id)));
                }
            }
            // Images, sketch objects, …: skipped with their children.
            _ => return,
        }
        parent.children.push(el);
    }

    fn node_style(&self, o: &DiagramObject, element_kind: Option<&str>) -> El {
        let mut style = El::new("style");
        let fill = parse_rgb(attr(&o.common, "fillColor")).unwrap_or_else(|| default_fill(&o.kind, element_kind));
        let alpha = attr(&o.common, "alpha").and_then(|v| v.parse().ok()).unwrap_or(255);
        style.children.push(rgb_el("fillColor", fill, Some(alpha)));
        let line = parse_rgb(attr(&o.common, "lineColor")).unwrap_or_else(|| default_line(&o.kind, element_kind));
        let line_alpha = feature(&o.common, "lineAlpha").and_then(|v| v.parse().ok()).unwrap_or(255);
        style.children.push(rgb_el("lineColor", line, Some(line_alpha)));
        style.children.push(font_el(&o.common));
        style
    }
}

/// A connection plus the connections whose source it is (kept raw in `extra_children`), pre-order.
fn push_conn(c: Connection, out: &mut Vec<Connection>) {
    let nested: Vec<Connection> =
        c.common.extra_children.iter().filter(|n| n.name == "sourceConnection").map(raw_connection).collect();
    out.push(c);
    for n in nested {
        push_conn(n, out);
    }
}

/// Read a raw `<sourceConnection>` node (a connection on a connection) like io.rs does.
fn raw_connection(node: &Node) -> Connection {
    let known = ["id", "name", "xsi:type", "source", "target", "archimateRelationship", "targetConnections"];
    let kind = node.attr("xsi:type").unwrap_or("").rsplit(':').next().unwrap_or("").to_string();
    Connection {
        common: Common {
            id: node.attr("id").unwrap_or("").to_string(),
            name: node.attr("name").map(str::to_string),
            extra_attrs: node.attrs.iter().filter(|(k, _)| !known.contains(&k.as_str())).cloned().collect(),
            properties: node
                .children
                .iter()
                .filter(|c| c.name == "property")
                .map(|c| Property { key: c.attr("key").map(str::to_string), value: c.attr("value").map(str::to_string) })
                .collect(),
            extra_children: node.children.iter().filter(|c| c.name == "sourceConnection").cloned().collect(),
            ..Default::default()
        },
        kind,
        source: node.attr("source").unwrap_or("").to_string(),
        target: node.attr("target").unwrap_or("").to_string(),
        archimate_relationship: node.attr("archimateRelationship").map(str::to_string),
        bendpoints: Vec::new(),
        target_connections: Vec::new(),
    }
}

/// `DiagramModelUtils.getAbsoluteBendpointPositions` (empty unless both ends are objects).
fn bendpoint_positions(c: &Connection, info: &HashMap<&str, ObjInfo>) -> Vec<(i32, i32)> {
    let (Some(s), Some(t)) = (info.get(c.source.as_str()), info.get(c.target.as_str())) else {
        return Vec::new();
    };
    let count = c.bendpoints.len() as f64 + 1.0;
    c.bendpoints
        .iter()
        .enumerate()
        .map(|(i, bp)| {
            let w = (i as f64 + 1.0) / count;
            let sx = (s.abs.x + s.abs.width / 2 + bp.start_x) as f64 * (1.0 - w);
            let sy = (s.abs.y + s.abs.height / 2 + bp.start_y) as f64 * (1.0 - w);
            let ex = (t.abs.x + t.abs.width / 2 + bp.end_x) as f64 * w;
            let ey = (t.abs.y + t.abs.height / 2 + bp.end_y) as f64 * w;
            ((sx + ex) as i32, (sy + ey) as i32)
        })
        .collect()
}

/// `writeRGBAttributes`: `r g b [a]`, alpha 0..255 → 0..100.
fn rgb_el(name: &str, c: Rgb, alpha: Option<i32>) -> El {
    let mut el = El::new(name).attr("r", c.0.to_string()).attr("g", c.1.to_string()).attr("b", c.2.to_string());
    if let Some(a) = alpha.filter(|a| *a != -1) {
        let v = ((a as f32 / 255f32) * 100f32 + 0.5f32).floor() as i32;
        el.set("a", v.to_string());
    }
    el
}

/// `writeFont`: name, size, style, and always a `<color>` (black when unset).
fn font_el(c: &Common) -> El {
    let mut el = El::new("font");
    let font = match attr(c, "font") {
        Some(s) => parse_font(s),
        None => Some(FontInfo { name: DEFAULT_FONT_NAME.into(), height: DEFAULT_FONT_HEIGHT, bold: false, italic: false }),
    };
    if let Some(f) = font {
        el.set("name", f.name);
        el.set("size", f.height.to_string());
        let style = match (f.bold, f.italic) {
            (true, true) => Some("bold italic"),
            (true, false) => Some("bold"),
            (false, true) => Some("italic"),
            _ => None,
        };
        if let Some(s) = style {
            el.set("style", s);
        }
    }
    el.children.push(rgb_el("color", parse_rgb(attr(c, "fontColor")).unwrap_or((0, 0, 0)), None));
    el
}

// ───────────────────────────── import ─────────────────────────────

/// Element with its namespace resolved (JDOM matches children by local name in the 3.0 namespace).
struct RNode {
    ns: String,
    local: String,
    qname: String,
    /// (namespace, local name, value); unprefixed attributes have no namespace.
    attrs: Vec<(String, String, String)>,
    children: Vec<RNode>,
    text: String,
}

fn resolve(n: &Node, parent_scope: &HashMap<String, String>) -> RNode {
    let mut scope = parent_scope.clone();
    for (k, v) in &n.attrs {
        if k == "xmlns" {
            scope.insert(String::new(), v.clone());
        } else if let Some(p) = k.strip_prefix("xmlns:") {
            scope.insert(p.to_string(), v.clone());
        }
    }
    let ns_of = |prefix: &str| -> String {
        if prefix == "xml" { NS_XML.to_string() } else { scope.get(prefix).cloned().unwrap_or_default() }
    };
    let (ns, local) = match n.name.split_once(':') {
        Some((p, l)) => (ns_of(p), l.to_string()),
        None => (ns_of(""), n.name.clone()),
    };
    let attrs = n
        .attrs
        .iter()
        .filter(|(k, _)| k != "xmlns" && !k.starts_with("xmlns:"))
        .map(|(k, v)| match k.split_once(':') {
            Some((p, l)) => (ns_of(p), l.to_string(), v.clone()),
            None => (String::new(), k.clone(), v.clone()),
        })
        .collect();
    RNode {
        ns,
        local,
        qname: n.name.clone(),
        attrs,
        children: n.children.iter().map(|c| resolve(c, &scope)).collect(),
        text: n.text.clone(),
    }
}

impl RNode {
    fn all<'a>(&'a self, local: &'a str) -> impl Iterator<Item = &'a RNode> + 'a {
        self.children.iter().filter(move |c| c.ns == NS_ARCHIMATE3 && c.local == local)
    }
    fn child(&self, local: &str) -> Option<&RNode> {
        self.children.iter().find(|c| c.ns == NS_ARCHIMATE3 && c.local == local)
    }
    fn attr_ns(&self, ns: &str, local: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, l, _)| n == ns && l == local).map(|(_, _, v)| v.as_str())
    }
    fn attr(&self, local: &str) -> Option<&str> {
        self.attr_ns("", local)
    }
    fn xsi_type(&self) -> Option<&str> {
        self.attr_ns(NS_XSI, "type")
    }
}

/// JDOM `Text.normalizeString`: trim and collapse XML whitespace runs to one space.
fn normalize(s: &str) -> String {
    s.split(is_xml_ws).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

/// `getChildElementText`: the child in the preferred language, else the first one.
fn child_text(parent: &RNode, name: &str, normalise: bool) -> Option<String> {
    let el = parent.all(name).find(|c| c.attr_ns(NS_XML, "lang") == Some(IMPORT_LANG)).or_else(|| parent.child(name))?;
    Some(if normalise { normalize(&el.text) } else { el.text.clone() })
}

/// `StringUtils.isSet`.
fn has_value(s: Option<&str>) -> Option<&str> {
    s.filter(|v| !v.is_empty())
}

/// Empty strings are EMF defaults and are not stored.
fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|v| !v.is_empty())
}

/// Java `Integer.valueOf`.
fn java_int(s: &str) -> Result<i32, OefError> {
    s.parse::<i32>().map_err(|_| OefError::Parse(format!("For input string: \"{s}\"")))
}

/// Archi's `message + id` (Java prints a missing id as `null`).
fn parse_err(msg: &str, id: Option<&str>) -> OefError {
    OefError::Parse(format!("{msg}{}", id.unwrap_or("null")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    El(usize),
    Rel(usize),
    Diag(usize),
}

/// Something a connection can attach to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Node(usize),
    Conn(usize),
}

struct TFolder {
    common: Common,
    kind: Option<String>,
    folders: Vec<TFolder>,
    items: Vec<Key>,
}

struct NodeRec {
    obj: DiagramObject,
    children: Vec<usize>,
    source_connections: Vec<usize>,
    /// Absolute bounds as read from the file.
    abs: Bounds,
}

struct ConnRec {
    c: Connection,
    /// Connections whose source is this connection (contained in it).
    source_connections: Vec<usize>,
    ends: Option<(End, End)>,
}

struct Importer<'a> {
    ids: &'a mut IdGen,
    prop_defs: HashMap<String, String>,
    elements: Vec<Element>,
    rels: Vec<Relationship>,
    /// Relationship ends while importing (concepts are addressed by key, ids may repeat).
    rel_ends: Vec<(Option<Key>, Option<Key>)>,
    /// `getSourceRelationships()` per concept, in Archi's list order.
    source_rels: HashMap<Key, Vec<usize>>,
    views: Vec<(Diagram, Vec<usize>)>,
    concepts: HashMap<String, Key>,
    view_lookup: HashMap<String, usize>,
    folders: Vec<TFolder>,
    /// (id, name, concept type)
    profiles: Vec<(String, Option<String>, String)>,
    nodes: Vec<NodeRec>,
    conns: Vec<ConnRec>,
    /// Global node/connection lookup over all views read so far (`fConnectionsNodesLookup`).
    lookup: HashMap<Option<String>, End>,
    view_refs: Vec<(usize, Option<String>)>,
}

impl Importer<'_> {
    fn common(&mut self, key: Key) -> &mut Common {
        match key {
            Key::El(i) => &mut self.elements[i].common,
            Key::Rel(i) => &mut self.rels[i].common,
            Key::Diag(i) => &mut self.views[i].0.common,
        }
    }

    fn kind_name(&self, key: Key) -> String {
        match key {
            Key::El(i) => self.elements[i].kind.clone(),
            Key::Rel(i) => self.rels[i].kind.clone(),
            Key::Diag(_) => "ArchimateDiagramModel".into(),
        }
    }

    /// `getDefaultFolderForObject` → index of the top-level folder.
    fn default_folder(&self, key: Key) -> usize {
        let kind = match key {
            Key::El(i) => catalog::element_type(&self.elements[i].kind).map(|t| t.folder).unwrap_or("other"),
            Key::Rel(_) => catalog::FOLDER_RELATIONS,
            Key::Diag(_) => catalog::FOLDER_DIAGRAMS,
        };
        self.folders.iter().position(|f| f.kind.as_deref() == Some(kind)).unwrap_or(0)
    }

    fn id_or_new(&mut self, id: Option<&str>) -> String {
        match id {
            Some(id) => id.to_string(),
            None => self.ids.next_id(),
        }
    }

    /// `addProperties`. The `specialization` ref on a concept becomes a profile.
    fn properties(&mut self, parent: &RNode, concept: Option<Key>) -> Vec<Property> {
        let mut out = Vec::new();
        let Some(props) = parent.child("properties") else { return out };
        for p in props.all("property") {
            let Some(idref) = p.attr("propertyDefinitionRef") else { continue };
            let Some(name) = self.prop_defs.get(idref).cloned() else { continue };
            let value = child_text(p, "value", true);
            match concept {
                Some(key) if idref == "specialization" => self.add_profile(key, value),
                _ => out.push(Property { key: non_empty(Some(name)), value: non_empty(value) }),
            }
        }
        out
    }

    /// Profile by (name ignoring case, concept type), created if missing, added to the concept.
    fn add_profile(&mut self, key: Key, name: Option<String>) {
        let ctype = self.kind_name(key);
        let lower = |s: &str| s.to_lowercase();
        let found = self.profiles.iter().find(|(_, n, t)| {
            n.as_deref().zip(name.as_deref()).is_some_and(|(n, v)| lower(n) == lower(v)) && *t == ctype
        });
        let pid = match found {
            Some((id, _, _)) => id.clone(),
            None => {
                let id = self.ids.next_id();
                self.profiles.push((id.clone(), name, ctype));
                id
            }
        };
        let c = self.common(key);
        let mut list: Vec<String> =
            attr(c, "profiles").map(|v| v.split_whitespace().map(str::to_string).collect()).unwrap_or_default();
        if !list.contains(&pid) {
            list.push(pid);
            c.extra_attrs.retain(|(k, _)| k != "profiles");
            c.extra_attrs.push(("profiles".into(), list.join(" ")));
        }
    }

    fn elements(&mut self, root: &RNode) -> Result<(), OefError> {
        let Some(elements) = root.child("elements") else {
            return Err(OefError::Parse("No Elements found".into()));
        };
        for el in elements.all("element") {
            let Some(t) = el.xsi_type() else { continue };
            let (kind, junction_or) = match t {
                "AndJunction" => ("Junction".to_string(), false),
                "OrJunction" => ("Junction".to_string(), true),
                t if t != "Junction" && catalog::element_type(t).is_some() => (t.to_string(), false),
                t if RELATIONSHIPS.contains(&t) => {
                    // Archi casts to IArchimateElement before checking.
                    return Err(OefError::Parse(format!(
                        "class com.archimatetool.model.impl.{t}Relationship cannot be cast to class com.archimatetool.model.IArchimateElement"
                    )));
                }
                t => return Err(OefError::Parse(format!("Element for type: {t} not found."))),
            };
            let id = self.id_or_new(el.attr("identifier"));
            let mut e = Element { common: Common { id: id.clone(), ..Default::default() }, kind };
            if junction_or {
                e.common.extra_attrs.push(("type".into(), "or".into()));
            }
            let idx = self.elements.len();
            let key = Key::El(idx);
            self.elements.push(e);
            let f = self.default_folder(key);
            self.folders[f].items.push(key);
            let name = non_empty(child_text(el, "name", true));
            let doc = non_empty(child_text(el, "documentation", false));
            let props = self.properties(el, Some(key));
            let c = &mut self.elements[idx].common;
            c.name = name;
            c.documentation = doc;
            c.properties = props;
            self.concepts.insert(id, key);
        }
        Ok(())
    }

    /// `setSource`: removes the relationship from the old source's list and appends it to the new one.
    fn set_source(&mut self, rel: usize, source: Option<Key>) {
        if let Some(old) = self.rel_ends[rel].0 {
            if let Some(list) = self.source_rels.get_mut(&old) {
                list.retain(|r| *r != rel);
            }
        }
        self.rel_ends[rel].0 = source;
        if let Some(s) = source {
            self.source_rels.entry(s).or_default().push(rel);
        }
    }

    fn relationships(&mut self, root: &RNode) -> Result<(), OefError> {
        let Some(rels) = root.child("relationships") else { return Ok(()) };
        let mut pending = Vec::new();
        for el in rels.all("relationship") {
            let Some(t) = el.xsi_type() else { continue };
            if !RELATIONSHIPS.contains(&t) {
                if t == "AndJunction" || t == "OrJunction" || catalog::element_type(t).is_some() {
                    return Err(OefError::Parse(format!(
                        "class com.archimatetool.model.impl.{} cannot be cast to class com.archimatetool.model.IArchimateRelationship",
                        if t.ends_with("Junction") { "Junction" } else { t }
                    )));
                }
                return Err(OefError::Parse(format!("Relation for type: {t} not found.")));
            }
            let id = self.id_or_new(el.attr("identifier"));
            let idx = self.rels.len();
            let key = Key::Rel(idx);
            self.rels.push(Relationship {
                common: Common { id: id.clone(), ..Default::default() },
                kind: format!("{t}Relationship"),
                ..Default::default()
            });
            self.rel_ends.push((None, None));
            let f = self.default_folder(key);
            self.folders[f].items.push(key);
            let name = non_empty(child_text(el, "name", true));
            let doc = non_empty(child_text(el, "documentation", false));
            let props = self.properties(el, Some(key));
            let r = &mut self.rels[idx];
            r.common.name = name;
            r.common.documentation = doc;
            r.common.properties = props;
            match t {
                "Access" => {
                    if let Some(v) = el.attr("accessType") {
                        // Anything else (incl. `Write`) is Archi's default 0, which is not stored.
                        let code = match v {
                            "Access" => Some("2"),
                            "Read" => Some("1"),
                            "ReadWrite" => Some("3"),
                            _ => None,
                        };
                        if let Some(code) = code {
                            r.common.extra_attrs.push(("accessType".into(), code.into()));
                        }
                    }
                }
                "Influence" => {
                    if let Some(v) = el.attr("modifier").filter(|v| !v.is_empty()) {
                        r.common.extra_attrs.push(("strength".into(), v.into()));
                    }
                }
                "Association" => {
                    if el.attr("isDirected").is_some_and(|v| v.eq_ignore_ascii_case("true")) {
                        r.common.extra_attrs.push(("directed".into(), "true".into()));
                    }
                }
                _ => {}
            }
            self.concepts.insert(id, key);
            pending.push((idx, el.attr("source").map(str::to_string), el.attr("target").map(str::to_string)));
        }
        for (idx, s, t) in pending {
            let Some(source) = s.as_ref().and_then(|s| self.concepts.get(s).copied()) else {
                return Err(parse_err("Source Concept not found for id: ", s.as_deref()));
            };
            let Some(target) = t.as_ref().and_then(|t| self.concepts.get(t).copied()) else {
                return Err(parse_err("Target Concept not found for id: ", t.as_deref()));
            };
            self.set_source(idx, Some(source));
            self.rel_ends[idx].1 = Some(target);
        }
        Ok(())
    }

    fn views(&mut self, root: &RNode) -> Result<(), OefError> {
        let Some(diagrams) = root.child("views").and_then(|v| v.child("diagrams")) else { return Ok(()) };
        for v in diagrams.all("view") {
            let idx = self.views.len();
            let key = Key::Diag(idx);
            let id = self.id_or_new(v.attr("identifier"));
            self.views.push((Diagram { common: Common { id: id.clone(), ..Default::default() }, ..Default::default() }, Vec::new()));
            let f = self.default_folder(key);
            self.folders[f].items.push(key);
            if v.attr("identifier").is_some() {
                self.view_lookup.insert(id, idx);
            }
            let viewpoint = v.attr("viewpoint").map(|name| {
                VIEWPOINTS.iter().find(|(_, n)| *n == name).map(|(id, _)| id.to_string()).unwrap_or_default()
            });
            let name = non_empty(child_text(v, "name", true));
            let doc = non_empty(child_text(v, "documentation", false));
            let props = self.properties(v, None);
            let d = &mut self.views[idx].0;
            d.viewpoint = non_empty(viewpoint);
            d.common.name = name;
            d.common.documentation = doc;
            d.common.properties = props;
            let top = self.nodes(v, None)?;
            self.views[idx].1 = top;
            self.connections(v)?;
            self.nested_connections();
        }
        // View references are resolved after all views exist (Archi iterates a HashMap here, so
        // with several bad references which one is reported first is not defined).
        for (node, r) in std::mem::take(&mut self.view_refs) {
            match r.as_ref().and_then(|r| self.view_lookup.get(r)) {
                Some(&vi) => {
                    let target = self.views[vi].0.common.id.clone();
                    self.nodes[node].obj.common.extra_attrs.push(("model".into(), target));
                }
                None => return Err(parse_err("View not found for reference: ", r.as_deref())),
            }
        }
        Ok(())
    }

    /// `addNodes`: returns the new node indices in document order.
    fn nodes(&mut self, parent_el: &RNode, parent: Option<usize>) -> Result<Vec<usize>, OefError> {
        let mut out = Vec::new();
        for n in parent_el.all("node") {
            let mut obj = DiagramObject::default();
            let mut container = false;
            if let Some(eref) = has_value(n.attr("elementRef")) {
                match self.concepts.get(eref) {
                    Some(Key::El(i)) => {
                        obj.kind = "DiagramObject".into();
                        obj.archimate_element = Some(self.elements[*i].common.id.clone());
                        // Factory: provider text alignment; only `GroupingUIProvider` differs
                        // from the EMF default (centre) without user preferences.
                        if self.elements[*i].kind == "Grouping" {
                            obj.common.extra_attrs.push(("textAlignment".into(), "1".into()));
                        }
                        container = true;
                    }
                    _ => return Err(parse_err("Element not found for id: ", Some(eref))),
                }
            } else {
                let t = n.xsi_type();
                if t == Some("Container") || n.child("node").is_some() {
                    obj.kind = "Group".into();
                    // The factory names a new group "Group"; an empty label clears it.
                    obj.common.name = match child_text(n, "label", true) {
                        Some(l) => non_empty(Some(l)),
                        None => Some("Group".into()),
                    };
                    obj.common.documentation = non_empty(child_text(n, "documentation", false));
                    obj.common.extra_attrs.push(("textAlignment".into(), "1".into()));
                    container = true;
                } else if t == Some("Label") && n.child("viewRef").is_some() {
                    obj.kind = "DiagramModelReference".into();
                    let r = n.child("viewRef").and_then(|v| v.attr("ref")).map(str::to_string);
                    self.view_refs.push((self.nodes.len(), r));
                } else {
                    obj.kind = "Note".into();
                    obj.common.extra_attrs.push(("textAlignment".into(), "1".into()));
                    if let Some(text) = non_empty(child_text(n, "label", false)) {
                        let mut c = Node::new("content");
                        c.text = text;
                        obj.common.extra_children.push(c);
                    }
                }
            }
            let id = n.attr("identifier").map(str::to_string);
            obj.common.id = id.clone().unwrap_or_default();

            // Bounds: absolute in the file, relative to the parent in the model.
            let (x, y, w, h) = (has_value(n.attr("x")), has_value(n.attr("y")), has_value(n.attr("w")), has_value(n.attr("h")));
            let (Some(x), Some(y), Some(w), Some(h)) = (x, y, w, h) else {
                return Err(OefError::Parse("Co-ordinate value not found".into()));
            };
            let abs = Bounds { x: java_int(x)?, y: java_int(y)?, width: java_int(w)?, height: java_int(h)? };
            let origin = parent.map(|p| (self.nodes[p].abs.x, self.nodes[p].abs.y)).unwrap_or((0, 0));
            obj.bounds = Some(Bounds { x: abs.x - origin.0, y: abs.y - origin.1, ..abs });

            if let Some(style) = n.child("style") {
                let fill = style.child("fillColor");
                let line = style.child("lineColor");
                if let Some(c) = rgb_string(fill)? {
                    obj.common.extra_attrs.push(("fillColor".into(), c));
                }
                let alpha = rgb_alpha(fill)?;
                if alpha != 255 {
                    obj.common.extra_attrs.push(("alpha".into(), alpha.to_string()));
                }
                if let Some(c) = rgb_string(line)? {
                    obj.common.extra_attrs.push(("lineColor".into(), c));
                }
                let line_alpha = rgb_alpha(line)?;
                if line_alpha != 255 {
                    let f = Node::new("feature")
                        .with_attr("name", Some("lineAlpha"))
                        .with_attr("value", Some(&line_alpha.to_string()));
                    obj.common.extra_children.insert(0, f);
                }
                add_font(&mut obj.common, style.child("font"))?;
            }

            let idx = self.nodes.len();
            self.nodes.push(NodeRec { obj, children: Vec::new(), source_connections: Vec::new(), abs });
            if let Some(p) = parent {
                self.nodes[p].children.push(idx);
            }
            out.push(idx);
            self.lookup.insert(id, End::Node(idx));
            if container {
                self.nodes(n, Some(idx))?;
            }
        }
        Ok(out)
    }

    fn is_archimate(&self, e: End) -> bool {
        match e {
            End::Node(i) => self.nodes[i].obj.kind == "DiagramObject",
            End::Conn(i) => self.conns[i].c.kind == "Connection",
        }
    }

    fn end_id(&self, e: End) -> String {
        match e {
            End::Node(i) => self.nodes[i].obj.common.id.clone(),
            End::Conn(i) => self.conns[i].c.common.id.clone(),
        }
    }

    /// The concept of an ArchiMate node or connection.
    fn end_concept(&self, e: End) -> Option<Key> {
        let id = match e {
            End::Node(i) => self.nodes[i].obj.archimate_element.as_ref(),
            End::Conn(i) => self.conns[i].c.archimate_relationship.as_ref(),
        };
        id.and_then(|id| self.concepts.get(id).copied())
    }

    /// `connection.connect(source, target)`: contained in the source, listed in the target's
    /// `targetConnections`; for ArchiMate connections `reconnect` also sets the relationship's ends.
    fn connect(&mut self, ci: usize, s: End, t: End) {
        self.conns[ci].ends = Some((s, t));
        let cid = self.conns[ci].c.common.id.clone();
        match s {
            End::Node(i) => self.nodes[i].source_connections.push(ci),
            End::Conn(i) => self.conns[i].source_connections.push(ci),
        }
        match t {
            End::Node(i) => self.nodes[i].obj.target_connections.push(cid),
            End::Conn(i) => self.conns[i].c.target_connections.push(cid),
        }
        if self.conns[ci].c.kind == "Connection" {
            let rel = self.conns[ci].c.archimate_relationship.as_ref().and_then(|id| self.concepts.get(id).copied());
            if let Some(Key::Rel(r)) = rel {
                let (sc, tc) = (self.end_concept(s), self.end_concept(t));
                self.set_source(r, sc);
                self.rel_ends[r].1 = tc;
            }
        }
    }

    fn connections(&mut self, view: &RNode) -> Result<(), OefError> {
        let mut pending = Vec::new();
        for el in view.all("connection") {
            let mut c = Connection::default();
            if let Some(rref) = has_value(el.attr("relationshipRef")) {
                match self.concepts.get(rref) {
                    Some(Key::Rel(i)) => {
                        c.kind = "Connection".into();
                        c.archimate_relationship = Some(self.rels[*i].common.id.clone());
                    }
                    _ => return Err(parse_err("Relationship not found for id: ", Some(rref))),
                }
            } else {
                c.kind = "DiagramModelConnection".into();
            }
            let id = el.attr("identifier").map(str::to_string);
            c.common.id = id.clone().unwrap_or_default();
            let ci = self.conns.len();
            self.conns.push(ConnRec { c, source_connections: Vec::new(), ends: None });
            self.lookup.insert(id, End::Conn(ci));
            pending.push((ci, el));
        }
        for (ci, el) in pending {
            let sref = el.attr("source").map(str::to_string);
            let Some(&s) = self.lookup.get(&sref) else {
                return Err(parse_err("Source concept not found for id: ", sref.as_deref()));
            };
            let tref = el.attr("target").map(str::to_string);
            let Some(&t) = self.lookup.get(&tref) else {
                return Err(parse_err("Target concept not found for id: ", tref.as_deref()));
            };
            if self.conns[ci].c.kind == "Connection" {
                if !self.is_archimate(s) {
                    return Err(parse_err("Source is not an ArchiMate component for id: ", sref.as_deref()));
                }
                if !self.is_archimate(t) {
                    return Err(parse_err("Target is not an ArchiMate component for id: ", tref.as_deref()));
                }
            } else if (self.is_archimate(s) && self.is_archimate(t)) || matches!(s, End::Conn(_)) || matches!(t, End::Conn(_)) {
                // Plain lines only between notes/groups/refs and other objects: silently dropped.
                continue;
            }
            self.connect(ci, s, t);
            self.bendpoints(ci, el)?;
            if let Some(style) = el.child("style") {
                let c = &mut self.conns[ci].c.common;
                if let Some(lw) = has_value(style.attr("lineWidth")) {
                    let w = java_int(lw)?;
                    let w = if w < 0 { 1 } else { w.min(3) };
                    if w != 1 {
                        c.extra_attrs.push(("lineWidth".into(), w.to_string()));
                    }
                }
                if let Some(col) = rgb_string(style.child("lineColor"))? {
                    c.extra_attrs.push(("lineColor".into(), col));
                }
                add_font(c, style.child("font"))?;
            }
        }
        Ok(())
    }

    /// `addBendpoints` with `createBendPointFromAbsolutePosition`.
    fn bendpoints(&mut self, ci: usize, el: &RNode) -> Result<(), OefError> {
        let Some((End::Node(s), End::Node(t))) = self.conns[ci].ends else { return Ok(()) };
        let (sb, tb) = (self.nodes[s].abs, self.nodes[t].abs);
        let make = |(x, y): (i32, i32)| Bendpoint {
            start_x: x - (sb.x + sb.width / 2),
            start_y: y - (sb.y + sb.height / 2),
            end_x: x - (tb.x + tb.width / 2),
            end_y: y - (tb.y + tb.height / 2),
        };
        let point = |n: &RNode| -> Result<(i32, i32), OefError> {
            match (has_value(n.attr("x")), has_value(n.attr("y"))) {
                (Some(x), Some(y)) => Ok((java_int(x)?, java_int(y)?)),
                _ => Err(OefError::Parse("Bendpoint co-ordinate value not found".into())),
            }
        };
        let mid = |a: (i32, i32), b: (i32, i32)| (a.0 + (b.0 - a.0) / 2, a.1 + (b.1 - a.1) / 2);
        let src_att = el.child("sourceAttachment");
        let tgt_att = el.child("targetAttachment");
        let points: Vec<&RNode> = el.all("bendpoint").collect();
        let mut out = Vec::new();
        if let (Some(sa), Some(ta), true) = (src_att, tgt_att, points.is_empty()) {
            out.push(make(mid(point(sa)?, point(ta)?)));
        } else {
            if let (Some(sa), Some(first)) = (src_att, points.first()) {
                out.push(make(mid(point(sa)?, point(first)?)));
            }
            for p in &points {
                out.push(make(point(p)?));
            }
            if let (Some(ta), Some(last)) = (tgt_att, points.last()) {
                out.push(make(mid(point(ta)?, point(last)?)));
            }
        }
        self.conns[ci].c.bendpoints = out;
        Ok(())
    }

    /// `addNestedConnections`: every relationship between an ArchiMate node and a direct ArchiMate
    /// child gets a connection if it has none (over all views read so far).
    fn nested_connections(&mut self) {
        fn preorder(nodes: &[NodeRec], list: &[usize], out: &mut Vec<usize>) {
            for &i in list {
                out.push(i);
                preorder(nodes, &nodes[i].children, out);
            }
        }
        let mut order = Vec::new();
        for (_, top) in &self.views {
            preorder(&self.nodes, top, &mut order);
        }
        for p in order {
            if self.nodes[p].obj.kind != "DiagramObject" {
                continue;
            }
            for c in self.nodes[p].children.clone() {
                if self.nodes[c].obj.kind != "DiagramObject" {
                    continue;
                }
                let (Some(pe), Some(ce)) = (self.end_concept(End::Node(p)), self.end_concept(End::Node(c))) else { continue };
                for (src, tgt, se, te) in [(p, c, pe, ce), (c, p, ce, pe)] {
                    // Archi works on a copy of the list; `connect` reorders the original.
                    for r in self.source_rels.get(&se).cloned().unwrap_or_default() {
                        if self.rel_ends[r].1 == Some(te) && !self.has_connection(src, tgt, r) {
                            let conn = Connection {
                                common: Common { id: self.ids.next_id(), ..Default::default() },
                                kind: "Connection".into(),
                                archimate_relationship: Some(self.rels[r].common.id.clone()),
                                ..Default::default()
                            };
                            let ci = self.conns.len();
                            self.conns.push(ConnRec { c: conn, source_connections: Vec::new(), ends: None });
                            self.connect(ci, End::Node(src), End::Node(tgt));
                        }
                    }
                }
            }
        }
    }

    /// `DiagramModelUtils.hasDiagramModelArchimateConnection`.
    fn has_connection(&self, src: usize, tgt: usize, rel: usize) -> bool {
        self.nodes[src].source_connections.iter().any(|&ci| {
            let c = &self.conns[ci];
            c.c.kind == "Connection"
                && c.c.archimate_relationship.as_ref().and_then(|id| self.concepts.get(id)) == Some(&Key::Rel(rel))
                && c.ends == Some((End::Node(src), End::Node(tgt)))
        })
    }

    // ── organizations (`parseItem`) ──

    /// `getTopLevelArchiFolder` for a top-level item: the folder whose (default) name is its label.
    fn top_level_folder(&self, item: &RNode) -> Option<usize> {
        let label = child_text(item, "label", true)?;
        self.folders.iter().position(|f| f.common.name.as_deref() == Some(label.as_str()))
    }

    /// `getSubFolder`: walk the item hierarchy (top-level item first) starting at `folder`.
    fn sub_folder(&mut self, hierarchy: &[&RNode], folder: Option<usize>) -> Option<Vec<usize>> {
        let mut path = vec![folder?];
        for (depth, el) in hierarchy.iter().enumerate() {
            let name = child_text(el, "label", true).unwrap_or_default();
            let doc = child_text(el, "documentation", true).unwrap_or_default();
            let top = if depth == 0 { self.top_level_folder(el) } else { None };
            if let Some(t) = top {
                self.folders[t].common.documentation = non_empty(Some(doc));
                continue;
            }
            // `createSubFolder`: reuse a child folder with the same name, else create one.
            let existing = self.folder_mut(&path).folders.iter().position(|f| f.common.name.as_deref().unwrap_or("") == name);
            let pos = match existing {
                Some(p) => p,
                None => {
                    let id = self.ids.next_id();
                    let parent = self.folder_mut(&path);
                    parent.folders.push(TFolder {
                        common: Common { id, name: non_empty(Some(name)), documentation: non_empty(Some(doc)), ..Default::default() },
                        kind: None,
                        folders: Vec::new(),
                        items: Vec::new(),
                    });
                    parent.folders.len() - 1
                }
            };
            path.push(pos);
        }
        Some(path)
    }

    fn folder_mut(&mut self, path: &[usize]) -> &mut TFolder {
        let mut f = &mut self.folders[path[0]];
        for &i in &path[1..] {
            f = &mut f.folders[i];
        }
        f
    }

    fn remove_item(folders: &mut [TFolder], key: Key) {
        for f in folders {
            f.items.retain(|k| *k != key);
            Self::remove_item(&mut f.folders, key);
        }
    }

    /// `getItemObject`: a concept or view, only for items without child items.
    fn item_object(&self, item: &RNode) -> Option<Key> {
        let idref = has_value(item.attr("identifierRef"))?;
        if item.child("item").is_some() {
            return None;
        }
        self.concepts.get(idref).copied().or_else(|| self.view_lookup.get(idref).map(|&i| Key::Diag(i)))
    }

    /// `chain` = the item's ancestors below `<organizations>`, then the item itself.
    fn parse_item(&mut self, chain: &mut Vec<&RNode>) {
        let item = *chain.last().unwrap();
        if let Some(key) = self.item_object(item) {
            let start = self.default_folder(key);
            let ancestors: Vec<&RNode> = chain[..chain.len() - 1].to_vec();
            if let Some(path) = self.sub_folder(&ancestors, Some(start)) {
                // EMF containment `add`: a no-op if already there, else a move (appended).
                if !self.folder_mut(&path).items.contains(&key) {
                    Self::remove_item(&mut self.folders, key);
                    self.folder_mut(&path).items.push(key);
                }
            }
        } else {
            let top = self.top_level_folder(chain[0]);
            let full: Vec<&RNode> = chain.clone();
            self.sub_folder(&full, top);
        }
        for child in item.all("item") {
            chain.push(child);
            self.parse_item(chain);
            chain.pop();
        }
    }

    // ── assembly ──

    fn build_object(&self, i: usize) -> DiagramObject {
        let n = &self.nodes[i];
        let mut o = n.obj.clone();
        o.source_connections = n.source_connections.iter().map(|&c| self.build_connection(c)).collect();
        o.children = n.children.iter().map(|&c| self.build_object(c)).collect();
        o
    }

    fn build_connection(&self, ci: usize) -> Connection {
        let rec = &self.conns[ci];
        let mut c = rec.c.clone();
        if let Some((s, t)) = rec.ends {
            c.source = self.end_id(s);
            c.target = self.end_id(t);
        }
        for &n in &rec.source_connections {
            c.common.extra_children.push(connection_node(&self.build_connection(n)));
        }
        c
    }

    fn concept_id(&self, k: Option<Key>) -> String {
        match k {
            Some(Key::El(j)) => self.elements[j].common.id.clone(),
            Some(Key::Rel(j)) => self.rels[j].common.id.clone(),
            _ => String::new(),
        }
    }

    fn build_item(&self, key: Key) -> Item {
        match key {
            Key::El(i) => Item::Element(Box::new(self.elements[i].clone())),
            Key::Rel(i) => {
                let mut r = self.rels[i].clone();
                r.source = self.concept_id(self.rel_ends[i].0);
                r.target = self.concept_id(self.rel_ends[i].1);
                Item::Relationship(Box::new(r))
            }
            Key::Diag(i) => {
                let (d, top) = &self.views[i];
                let mut d = d.clone();
                d.children = top.iter().map(|&n| self.build_object(n)).collect();
                Item::Diagram(Box::new(d))
            }
        }
    }

    fn build_folder(&self, f: &TFolder) -> Folder {
        Folder {
            common: f.common.clone(),
            kind: f.kind.clone(),
            folders: f.folders.iter().map(|s| self.build_folder(s)).collect(),
            items: f.items.iter().map(|&k| self.build_item(k)).collect(),
        }
    }
}

/// A connection attached to a connection, in `.archimate` form (Beam keeps those raw in the
/// owning connection's `extra_children`, as io.rs reads them).
fn connection_node(c: &Connection) -> Node {
    let mut n = Node::new("sourceConnection");
    n.set_attr("xsi:type", format!("archimate:{}", c.kind));
    n.set_attr("id", c.common.id.clone());
    if !c.target_connections.is_empty() {
        n.set_attr("targetConnections", c.target_connections.join(" "));
    }
    n.attrs.extend(c.common.extra_attrs.iter().cloned());
    n.set_attr("source", c.source.clone());
    n.set_attr("target", c.target.clone());
    if let Some(r) = &c.archimate_relationship {
        n.set_attr("archimateRelationship", r.clone());
    }
    n.children.extend(c.common.extra_children.iter().cloned());
    n
}

/// `getRGBColorString`: `#rrggbb`, or `None` when the element is absent.
fn rgb_string(el: Option<&RNode>) -> Result<Option<String>, OefError> {
    let Some(el) = el else { return Ok(None) };
    let (Some(r), Some(g), Some(b)) = (has_value(el.attr("r")), has_value(el.attr("g")), has_value(el.attr("b"))) else {
        return Err(OefError::Parse("RGB value not found".into()));
    };
    let (r, g, b) = (java_int(r)?, java_int(g)?, java_int(b)?);
    if [r, g, b].iter().any(|v| !(0..=255).contains(v)) {
        // SWT `new RGB(...)` throws IllegalArgumentException.
        return Err(OefError::Parse("Argument not valid".into()));
    }
    Ok(Some(rgb_hex((r, g, b))))
}

/// `getRGBAlphaValue`: `a` (0..100) → 0..255, default 255.
fn rgb_alpha(el: Option<&RNode>) -> Result<i32, OefError> {
    match el.and_then(|e| has_value(e.attr("a"))) {
        Some(a) => Ok(((java_int(a)? as f32 * 255f32) / 100f32 + 0.5f32).floor() as i32),
        None => Ok(255),
    }
}

/// `addFont`: start from the default view font, apply name/size/style; the font becomes explicit
/// as an SWT (win32) `FontData.toString()`.
fn add_font(c: &mut Common, font: Option<&RNode>) -> Result<(), OefError> {
    let Some(font) = font else { return Ok(()) };
    let name = has_value(font.attr("name")).unwrap_or(DEFAULT_FONT_NAME).to_string();
    let height = match has_value(font.attr("size")) {
        Some(s) => s.trim().parse::<f64>().map_err(|_| OefError::Parse(format!("For input string: \"{s}\"")))? as i32,
        None => DEFAULT_FONT_HEIGHT,
    };
    let style_attr = has_value(font.attr("style"));
    let bold = style_attr.is_some_and(|s| s.contains("bold"));
    let italic = style_attr.is_some_and(|s| s.contains("italic"));
    let style = i32::from(bold) | (i32::from(italic) << 1);
    let weight = if bold { 700 } else { 0 };
    c.extra_attrs.push((
        "font".into(),
        format!("1|{name}|{height}.0|{style}|WINDOWS|1|0|0|0|0|{weight}|{}|0|0|1|0|0|0|0|{name}", i32::from(italic)),
    ));
    if let Some(col) = rgb_string(font.child("color"))? {
        c.extra_attrs.push(("fontColor".into(), col));
    }
    Ok(())
}

/// Import an Open Exchange Format document as a new model, as Archi's `XMLModelImporter` does.
/// `ids` supplies the ids Archi generates randomly (model fallback, folders, profiles, implicit
/// nested connections, objects without an `identifier`).
pub fn import_oef(xml_text: &str, ids: &mut IdGen) -> Result<Model, OefError> {
    let text = xml_text.strip_prefix('\u{feff}').unwrap_or(xml_text);
    let doc = xml::parse(text).map_err(|e| OefError::Xml(e.to_string()))?;
    let root = resolve(&doc, &HashMap::new());
    if root.ns != NS_ARCHIMATE3 || root.local != "model" {
        // What Archi's XSD validation (Xerces) reports before the importer runs.
        return Err(OefError::NotOef(format!("cvc-elt.1.a: Cannot find the declaration of element '{}'.", root.qname)));
    }

    let mut model = empty_model(ids, None);
    let folders = std::mem::take(&mut model.folders)
        .into_iter()
        .map(|f| TFolder { common: f.common, kind: f.kind, folders: Vec::new(), items: Vec::new() })
        .collect();
    let mut im = Importer {
        ids,
        prop_defs: HashMap::new(),
        elements: Vec::new(),
        rels: Vec::new(),
        rel_ends: Vec::new(),
        source_rels: HashMap::new(),
        views: Vec::new(),
        concepts: HashMap::new(),
        view_lookup: HashMap::new(),
        folders,
        profiles: Vec::new(),
        nodes: Vec::new(),
        conns: Vec::new(),
        lookup: HashMap::new(),
        view_refs: Vec::new(),
    };

    if let Some(defs) = root.child("propertyDefinitions") {
        for d in defs.all("propertyDefinition") {
            if let (Some(id), Some(name)) = (d.attr("identifier"), child_text(d, "name", false)) {
                im.prop_defs.insert(id.to_string(), name);
            }
        }
    }

    if let Some(id) = root.attr("identifier") {
        model.common.id = id.to_string();
    }
    model.common.name = non_empty(child_text(&root, "name", true));
    model.purpose = non_empty(child_text(&root, "documentation", false));
    model.common.properties = im.properties(&root, None);

    im.elements(&root)?;
    im.relationships(&root)?;
    im.views(&root)?;
    for orgs in root.all("organizations") {
        for item in orgs.all("item") {
            im.parse_item(&mut vec![item]);
        }
    }

    model.folders = im.folders.iter().map(|f| im.build_folder(f)).collect();
    for (id, name, ctype) in &im.profiles {
        let mut n = Node::new("profile");
        if let Some(name) = name {
            n.set_attr("name", name.clone());
        }
        n.set_attr("id", id.clone());
        n.set_attr("conceptType", ctype.clone());
        model.common.extra_children.push(n);
    }
    Ok(model)
}
