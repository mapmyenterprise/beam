//! Read/write Archi's native `.archimate` XML (EMF XMI, namespace `http://www.archimatetool.com/archimate`).
//!
//! Child order on write follows the EMF feature order in `archimate.ecore`
//! (features, documentation, properties for concepts).

use std::collections::HashMap;

use crate::ids::{self, Keep};
use crate::model::*;
use crate::nesting;
use crate::xml::{self, Node};
use crate::Error;

const NS_ARCHIMATE: &str = "http://www.archimatetool.com/archimate";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

// ───────────────────────────── reading ─────────────────────────────

fn parse_i32(v: Option<&str>, default: i32) -> i32 {
    v.and_then(|s| s.parse().ok()).unwrap_or(default)
}

/// `archimate:BusinessActor` → `BusinessActor`
fn local_type(node: &Node) -> String {
    let t = node.attr("xsi:type").unwrap_or("");
    t.rsplit(':').next().unwrap_or(t).to_string()
}

/// Read the shared fields; `known_attrs` / `known_children` are handled by the caller.
fn read_common(node: &Node, known_attrs: &[&str], known_children: &[&str]) -> Common {
    let mut c = Common { id: node.attr("id").unwrap_or_default().to_string(), name: node.attr("name").map(str::to_string), ..Default::default() };
    for (k, v) in &node.attrs {
        if !matches!(k.as_str(), "id" | "name" | "xsi:type") && !known_attrs.contains(&k.as_str()) {
            c.extra_attrs.push((k.clone(), v.clone()));
        }
    }
    for child in &node.children {
        match child.name.as_str() {
            "documentation" => c.documentation = Some(child.text.clone()),
            "property" => c.properties.push(Property { key: child.attr("key").map(str::to_string), value: child.attr("value").map(str::to_string) }),
            n if known_children.contains(&n) => {}
            _ => c.extra_children.push(child.clone()),
        }
    }
    c
}

fn read_folder(node: &Node) -> Folder {
    let mut folder = Folder { common: read_common(node, &["type"], &["folder", "element"]), kind: node.attr("type").map(str::to_string), ..Default::default() };
    for child in &node.children {
        match child.name.as_str() {
            "folder" => folder.folders.push(read_folder(child)),
            "element" => folder.items.push(read_item(child)),
            _ => {}
        }
    }
    folder
}

fn read_item(node: &Node) -> Item {
    let xsi = node.attr("xsi:type").unwrap_or("");
    let kind = local_type(node);
    if !xsi.starts_with("archimate:") {
        return Item::Other(Box::new(node.clone()));
    }
    if kind == "ArchimateDiagramModel" {
        let mut d =
            Diagram { common: read_common(node, &["viewpoint"], &["child"]), viewpoint: node.attr("viewpoint").map(str::to_string), ..Default::default() };
        d.children = node.children.iter().filter(|c| c.name == "child").map(read_object).collect();
        Item::Diagram(Box::new(d))
    } else if kind == "SketchModel" {
        Item::Other(Box::new(node.clone()))
    } else if kind.ends_with("Relationship") {
        Item::Relationship(Box::new(Relationship {
            common: read_common(node, &["source", "target"], &[]),
            source: node.attr("source").unwrap_or_default().to_string(),
            target: node.attr("target").unwrap_or_default().to_string(),
            kind,
        }))
    } else {
        Item::Element(Box::new(Element { common: read_common(node, &[], &[]), kind }))
    }
}

/// Would a folder entry `node` be kept as it is (a sketch, a canvas), not read as a concept or view?
pub(crate) fn is_kept_item(node: &Node) -> bool {
    node.name == "element" && matches!(read_item(node), Item::Other(_))
}

fn read_object(node: &Node) -> DiagramObject {
    let mut o = DiagramObject {
        common: read_common(node, &["archimateElement", "targetConnections"], &["bounds", "child", "sourceConnection"]),
        kind: local_type(node),
        archimate_element: node.attr("archimateElement").map(str::to_string),
        target_connections: id_list(node.attr("targetConnections")),
        ..Default::default()
    };
    for child in &node.children {
        match child.name.as_str() {
            "bounds" => {
                o.bounds = Some(Bounds {
                    x: parse_i32(child.attr("x"), 0),
                    y: parse_i32(child.attr("y"), 0),
                    width: parse_i32(child.attr("width"), -1),
                    height: parse_i32(child.attr("height"), -1),
                })
            }
            "child" => o.children.push(read_object(child)),
            "sourceConnection" => read_connections(child, &mut o.source_connections),
            _ => {}
        }
    }
    o
}

/// Space-separated id list (EMF multi-valued reference).
fn id_list(value: Option<&str>) -> Vec<String> {
    value.map(|v| v.split_whitespace().map(str::to_string).collect()).unwrap_or_default()
}

/// A connection and the connections that start on it. Archi nests those (`<sourceConnection>` inside
/// `<sourceConnection>`, any depth); Beam keeps them flat in the owning figure's list, each right
/// after its source connection (document order), with `source` = that connection's id.
/// `write_object` nests them again.
fn read_connections(node: &Node, out: &mut Vec<Connection>) {
    out.push(read_connection(node));
    for child in node.children.iter().filter(|c| c.name == "sourceConnection") {
        read_connections(child, out);
    }
}

fn read_connection(node: &Node) -> Connection {
    Connection {
        common: read_common(node, &["source", "target", "archimateRelationship", "targetConnections"], &["bendpoint", "sourceConnection"]),
        kind: local_type(node),
        target_connections: id_list(node.attr("targetConnections")),
        source: node.attr("source").unwrap_or_default().to_string(),
        target: node.attr("target").unwrap_or_default().to_string(),
        archimate_relationship: node.attr("archimateRelationship").map(str::to_string),
        bendpoints: node
            .children
            .iter()
            .filter(|c| c.name == "bendpoint")
            .map(|b| Bendpoint {
                start_x: parse_i32(b.attr("startX"), 0),
                start_y: parse_i32(b.attr("startY"), 0),
                end_x: parse_i32(b.attr("endX"), 0),
                end_y: parse_i32(b.attr("endY"), 0),
            })
            .collect(),
    }
}

/// Parse an uncompressed `.archimate` document.
///
/// Archive-format files (a zip with `model.xml` + images) must be unzipped by the caller.
///
/// Ids that are missing or there twice are repaired; [`Model::repaired`] says which ([`crate::ids`]).
pub fn from_archimate_xml(input: &str) -> Result<Model, Error> {
    read_keeping(input, Keep::Last)
}

pub(crate) fn read_keeping(input: &str, keep: Keep) -> Result<Model, Error> {
    let root = xml::parse(input)?;
    if root.name != "archimate:model" && root.name != "model" {
        return Err(Error::Format(format!("unexpected root element <{}>", root.name)));
    }
    let mut model = Model {
        common: read_common(&root, &["version", "xmlns:xsi", "xmlns:archimate"], &["folder", "purpose"]),
        version: root.attr("version").map(str::to_string),
        ..Default::default()
    };
    for child in &root.children {
        match child.name.as_str() {
            "folder" => model.folders.push(read_folder(child)),
            "purpose" => model.purpose = Some(child.text.clone()),
            _ => {}
        }
    }
    ids::repair(&mut model, keep);
    nesting::sort_all(&mut model);
    Ok(model)
}

// ───────────────────────────── writing ─────────────────────────────

fn typed(name: &str, xsi_type: &str) -> Node {
    Node::new(name).with_attr("xsi:type", Some(&format!("archimate:{xsi_type}")))
}

/// Append name/id, then the caller's specific attrs, then extras; and the shared children.
fn write_common_attrs(node: &mut Node, c: &Common) {
    if let Some(n) = &c.name {
        node.set_attr("name", n.clone());
    }
    node.set_attr("id", c.id.clone());
}

fn write_common_children(node: &mut Node, c: &Common) {
    for (k, v) in &c.extra_attrs {
        if node.attr(k).is_none() {
            node.attrs.push((k.clone(), v.clone()));
        }
    }
    // EMF order: features (kept in extra_children) before documentation and properties.
    let (features, rest): (Vec<_>, Vec<_>) = c.extra_children.iter().partition(|n| n.name == "feature");
    node.children.extend(features.into_iter().cloned());
    if let Some(doc) = &c.documentation {
        let mut d = Node::new("documentation");
        d.text = doc.clone();
        node.children.push(d);
    }
    for p in &c.properties {
        node.children.push(Node::new("property").with_attr("key", p.key.as_deref()).with_attr("value", p.value.as_deref()));
    }
    node.children.extend(rest.into_iter().cloned());
}

fn write_folder(f: &Folder) -> Node {
    let mut n = Node::new("folder");
    write_common_attrs(&mut n, &f.common);
    if let Some(k) = &f.kind {
        n.set_attr("type", k.clone());
    }
    write_common_children(&mut n, &f.common);
    n.children.extend(f.folders.iter().map(write_folder));
    n.children.extend(f.items.iter().map(write_item));
    n
}

fn write_item(item: &Item) -> Node {
    match item {
        Item::Element(e) => {
            let mut n = typed("element", &e.kind);
            write_common_attrs(&mut n, &e.common);
            write_common_children(&mut n, &e.common);
            n
        }
        Item::Relationship(r) => {
            let mut n = typed("element", &r.kind);
            write_common_attrs(&mut n, &r.common);
            // EMF order: `profiles` (ArchimateConcept) before `source`/`target` (fixture
            // expected/specializations-noimages.archimate); write_common_children skips it then.
            if let Some((_, v)) = r.common.extra_attrs.iter().find(|(k, _)| k == "profiles") {
                n.set_attr("profiles", v.clone());
            }
            n.set_attr("source", r.source.clone());
            n.set_attr("target", r.target.clone());
            write_common_children(&mut n, &r.common);
            n
        }
        Item::Diagram(d) => {
            let mut n = typed("element", "ArchimateDiagramModel");
            write_common_attrs(&mut n, &d.common);
            if let Some(vp) = &d.viewpoint {
                n.set_attr("viewpoint", vp.clone());
            }
            write_common_children(&mut n, &d.common);
            // EMF order for DiagramModel: features, then `child*` (DiagramModelContainer), then
            // documentation and properties (Documentable, Properties come later in the supertype
            // list). Confirmed by tests/fixtures/expected/properties-edits.archimate.
            let (doc_props, rest): (Vec<Node>, Vec<Node>) =
                std::mem::take(&mut n.children).into_iter().partition(|c| c.name == "documentation" || c.name == "property");
            let (features, other): (Vec<Node>, Vec<Node>) = rest.into_iter().partition(|c| c.name == "feature");
            let targets = target_connections(&d.children);
            n.children = features;
            n.children.extend(d.children.iter().map(|o| write_object(o, &targets)));
            n.children.extend(doc_props);
            n.children.extend(other);
            n
        }
        Item::Other(node) => (**node).clone(),
    }
}

/// Target id -> ids of connections ending there, in document order.
fn target_connections(objects: &[DiagramObject]) -> HashMap<String, Vec<String>> {
    fn walk(objects: &[DiagramObject], out: &mut HashMap<String, Vec<String>>) {
        for o in objects {
            for c in &o.source_connections {
                out.entry(c.target.clone()).or_default().push(c.common.id.clone());
            }
            walk(&o.children, out);
        }
    }
    let mut out = HashMap::new();
    walk(objects, &mut out);
    out
}

/// `targetConnections` value: the stored list order (Archi's EList order), restricted to
/// connections that really end at `id`; any others follow in document order.
fn target_list(id: &str, stored: &[String], targets: &HashMap<String, Vec<String>>) -> Option<String> {
    let actual = targets.get(id)?;
    let mut ids: Vec<&str> = stored.iter().map(String::as_str).filter(|s| actual.iter().any(|a| a == s)).collect();
    for a in actual {
        if !ids.contains(&a.as_str()) {
            ids.push(a);
        }
    }
    Some(ids.join(" "))
}

fn write_object(o: &DiagramObject, targets: &HashMap<String, Vec<String>>) -> Node {
    let mut n = typed("child", &o.kind);
    // EMF order for diagram objects: `id` (Identifier) before `name` (Nameable), unlike concepts
    // and folders (fixtures: basic.archimate Group, expected/structure.archimate).
    n.set_attr("id", o.common.id.clone());
    if let Some(name) = &o.common.name {
        n.set_attr("name", name.clone());
    }
    if let Some(ids) = target_list(&o.common.id, &o.target_connections, targets) {
        n.set_attr("targetConnections", ids);
    }
    if let Some(el) = &o.archimate_element {
        n.set_attr("archimateElement", el.clone());
    }
    if let Some(b) = &o.bounds {
        let mut bn = Node::new("bounds");
        bn.set_attr("x", b.x.to_string());
        bn.set_attr("y", b.y.to_string());
        if b.width != -1 {
            bn.set_attr("width", b.width.to_string());
        }
        if b.height != -1 {
            bn.set_attr("height", b.height.to_string());
        }
        n.children.push(bn);
    }
    // Archi writes bounds first, then connections, then content/docs/properties, then children.
    let (features, rest): (Vec<_>, Vec<_>) = o.common.extra_children.iter().partition(|c| c.name == "feature");
    n.children.extend(features.into_iter().cloned());
    write_connections(&o.source_connections, targets, &mut n);
    let mut tail = Node::new("");
    write_common_children(&mut tail, &Common { extra_children: rest.into_iter().cloned().collect(), ..o.common.clone() });
    n.attrs.extend(tail.attrs);
    emf_attribute_order(&mut n.attrs, OBJECT_ATTRIBUTE_ORDER);
    n.children.extend(tail.children);
    n.children.extend(o.children.iter().map(|c| write_object(c, targets)));
    n
}

/// EMF feature order of the attributes of diagram objects (`eAllStructuralFeatures` of
/// `DiagramModelArchimateObject`, `Group`, `Note`, `DiagramModelReference`, `DiagramModelImage`
/// in `archimate.ecore`; one list fits all of them). Oracle: tests/fixtures/expected/appearance.archimate
/// (`… font fontColor lineWidth lineColor textAlignment fillColor alpha textPosition archimateElement`).
const OBJECT_ATTRIBUTE_ORDER: &[&str] = &[
    "id",
    "name",
    "targetConnections",
    "font",
    "fontColor",
    "lineWidth",
    "lineColor",
    "textAlignment",
    "fillColor",
    "alpha",
    "borderColor",
    "textPosition",
    "borderType",
    "imagePath",
    "imagePosition",
    "archimateElement",
    "model",
    "type",
];

/// The same for connections (`DiagramModelConnection`, `DiagramModelArchimateConnection`).
const CONNECTION_ATTRIBUTE_ORDER: &[&str] = &[
    "id",
    "name",
    "targetConnections",
    "font",
    "fontColor",
    "lineWidth",
    "lineColor",
    "textAlignment",
    "textPosition",
    "source",
    "target",
    "type",
    "archimateRelationship",
];

/// Put the attributes named in `order` into that order, in the places they already take; any
/// others stay where they are. A file Archi wrote is already in this order and does not change.
fn emf_attribute_order(attrs: &mut [(String, String)], order: &[&str]) {
    let rank = |k: &str| order.iter().position(|o| *o == k);
    let slots: Vec<usize> = attrs.iter().enumerate().filter(|(_, (k, _))| rank(k).is_some()).map(|(i, _)| i).collect();
    let mut known: Vec<(String, String)> = slots.iter().map(|&i| attrs[i].clone()).collect();
    known.sort_by_key(|(k, _)| rank(k));
    for (slot, attr) in slots.into_iter().zip(known) {
        attrs[slot] = attr;
    }
}

/// Every connection of a figure, in list order, those that start on another one inside it.
fn write_connections(list: &[Connection], targets: &HashMap<String, Vec<String>>, figure: &mut Node) {
    /// Deeper ones are written beside each other, which reads as the same list. (A file can name as many as it
    /// likes, and its reader refuses elements inside each other without end.)
    const MAX_DEPTH: usize = 64;
    // The connections around the next one, each with its bendpoints, which come after what is nested in it.
    let mut open: Vec<(Node, Vec<Node>)> = Vec::new();
    let mut close = |open: &mut Vec<(Node, Vec<Node>)>, depth: usize| {
        while open.len() > depth {
            let (mut node, bendpoints) = open.pop().expect("one is open");
            node.children.extend(bendpoints);
            open.last_mut().map_or(&mut *figure, |(around, _)| around).children.push(node);
        }
    };
    for (i, depth) in nesting::file_order(list) {
        close(&mut open, depth.min(MAX_DEPTH));
        open.push((write_connection(&list[i], targets), write_bendpoints(&list[i])));
    }
    close(&mut open, 0);
}

/// A connection without its bendpoints and the connections that start on it.
fn write_connection(c: &Connection, targets: &HashMap<String, Vec<String>>) -> Node {
    // A plain line (DiagramModelConnection) is the declared type of sourceConnections: no xsi:type.
    let mut n = if c.kind.is_empty() { Node::new("sourceConnection") } else { typed("sourceConnection", &c.kind) };
    write_common_attrs(&mut n, &c.common);
    if let Some(ids) = target_list(&c.common.id, &c.target_connections, targets) {
        n.set_attr("targetConnections", ids);
    }
    n.set_attr("source", c.source.clone());
    n.set_attr("target", c.target.clone());
    if let Some(r) = &c.archimate_relationship {
        n.set_attr("archimateRelationship", r.clone());
    }
    write_common_children(&mut n, &c.common);
    emf_attribute_order(&mut n.attrs, CONNECTION_ATTRIBUTE_ORDER);
    n
}

fn write_bendpoints(c: &Connection) -> Vec<Node> {
    let mut out = Vec::with_capacity(c.bendpoints.len());
    for b in &c.bendpoints {
        let mut bn = Node::new("bendpoint");
        for (k, v) in [("startX", b.start_x), ("startY", b.start_y), ("endX", b.end_x), ("endY", b.end_y)] {
            if v != 0 {
                bn.set_attr(k, v.to_string());
            }
        }
        out.push(bn);
    }
    out
}

pub fn to_archimate_xml(model: &Model) -> String {
    let mut root = Node::new("archimate:model");
    root.set_attr("xmlns:xsi", NS_XSI);
    root.set_attr("xmlns:archimate", NS_ARCHIMATE);
    write_common_attrs(&mut root, &model.common);
    if let Some(v) = &model.version {
        root.set_attr("version", v.clone());
    }
    root.children.extend(model.folders.iter().map(write_folder));
    // EMF order: properties (ArchimateModelObject) before purpose.
    write_common_children(&mut root, &model.common);
    if let Some(p) = &model.purpose {
        let mut pn = Node::new("purpose");
        pn.text = p.clone();
        let at = root.children.iter().position(|c| c.name != "folder" && c.name != "feature" && c.name != "property").unwrap_or(root.children.len());
        root.children.insert(at, pn);
    }
    xml::write(&root)
}
