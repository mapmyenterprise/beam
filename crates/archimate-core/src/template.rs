//! Archi model templates (`.architemplate`, `com.archimatetool.templates`; knowledge/archi-internals/templates.md):
//! a ZIP with `manifest.xml`, `model.archimate` (plain XML, or Archi's archive format when the model
//! has images) and optional `Thumbnails/<n>.png`.
//!
//! "New Model from Template" (`NewArchimateModelFromTemplateWizard.createNewModel`) names the model
//! "(new) <name>", sets the current model version and gives every object a new id
//! (`UUIDFactory.generateNewIDs`). "Save As Template" (`SaveArchimateModelAsTemplateWizard`) also
//! stores the model with new ids.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

use crate::edit::IdGen;
use crate::model::*;
use crate::xml::Node;
use crate::{archive, Error};

/// Archi `ModelVersion.VERSION` (5.10).
pub const MODEL_VERSION: &str = "5.0.0";

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct TemplateInfo {
    pub name: String,
    pub description: String,
    /// Zip path of the key thumbnail, e.g. `Thumbnails/1.png`.
    pub key_thumbnail: Option<String>,
    /// All thumbnails in the zip, in zip order.
    pub thumbnails: Vec<String>,
}

pub struct Template {
    pub info: TemplateInfo,
    /// `model.archimate` as stored (XML or archive bytes).
    pub model: Vec<u8>,
    pub files: HashMap<String, Vec<u8>>,
}

fn bad(e: impl std::fmt::Display) -> Error {
    Error::Format(format!("bad template: {e}"))
}

/// Read an `.architemplate`.
pub fn read(bytes: &[u8]) -> Result<Template, Error> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(bad)?;
    let mut files = HashMap::new();
    let mut order = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(bad)?;
        let name = entry.name().to_string();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).map_err(bad)?;
        order.push(name.clone());
        files.insert(name, data);
    }
    let model = files.remove("model.archimate").ok_or_else(|| bad("no model.archimate"))?;
    let manifest = files.get("manifest.xml").ok_or_else(|| bad("no manifest.xml"))?;
    let root = crate::xml::parse(std::str::from_utf8(manifest).map_err(bad)?).map_err(bad)?;
    let text = |name: &str| root.children.iter().find(|c| c.name == name).map(|c| c.text.clone());
    let info = TemplateInfo {
        name: text("name").unwrap_or_default(),
        description: text("description").unwrap_or_default(),
        key_thumbnail: text("key-thumbnail"),
        thumbnails: order.into_iter().filter(|n| n.starts_with("Thumbnails/")).collect(),
    };
    Ok(Template { info, model, files })
}

/// "New Model from Template": the template's model with new ids, named "(new) <name>".
pub fn new_model(bytes: &[u8], ids: &mut IdGen) -> Result<Model, Error> {
    let t = read(bytes)?;
    let mut model = archive::load(&t.model)?;
    model.common.name = Some(format!("(new) {}", model.common.name.clone().unwrap_or_default()));
    model.version = Some(MODEL_VERSION.to_string());
    generate_new_ids(&mut model, ids);
    Ok(model)
}

/// JDOM `Format.getPrettyFormat()` text: `&`, `<`, `>` escaped, CR as `&#xD;`, LF as the CRLF
/// line separator.
fn jdom_text(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#xD;"),
            '\n' => out.push_str("\r\n"),
            c => out.push(c),
        }
    }
    out
}

/// `AbstractTemplate.createManifestDocument` as JDOM pretty-prints it.
pub fn manifest(name: &str, description: &str, key_thumbnail: Option<&str>, timestamp_ms: u64) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n");
    s.push_str(&format!("<manifest type=\"model\" timestamp=\"{timestamp_ms}\">\r\n"));
    s.push_str(&format!("  <name>{}</name>\r\n", jdom_text(name)));
    s.push_str(&format!("  <description>{}</description>\r\n", jdom_text(description)));
    if let Some(k) = key_thumbnail {
        s.push_str(&format!("  <key-thumbnail>{}</key-thumbnail>\r\n", jdom_text(k)));
    }
    s.push_str("</manifest>\r\n");
    s
}

/// "Save As Template": manifest, thumbnails (the first one is the key thumbnail, `Thumbnails/1.png`),
/// then the model with new ids, in Archi's order.
pub fn write(model: &Model, name: &str, description: &str, thumbnails: &[Vec<u8>], timestamp_ms: u64, ids: &mut IdGen) -> Vec<u8> {
    let mut copy = model.clone();
    generate_new_ids(&mut copy, ids);
    let model_bytes = if copy.images.is_empty() { crate::to_archimate_xml(&copy).into_bytes() } else { archive::save(&copy) };
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let key = (!thumbnails.is_empty()).then_some("Thumbnails/1.png");
    zip.start_file("manifest.xml", opts).expect("zip in memory");
    zip.write_all(manifest(name, description, key, timestamp_ms).as_bytes()).expect("zip in memory");
    for (i, png) in thumbnails.iter().enumerate() {
        zip.start_file(format!("Thumbnails/{}.png", i + 1), opts).expect("zip in memory");
        zip.write_all(png).expect("zip in memory");
    }
    zip.start_file("model.archimate", opts).expect("zip in memory");
    zip.write_all(&model_bytes).expect("zip in memory");
    zip.finish().expect("zip in memory").into_inner()
}

/// Attributes that hold ids or lists of ids in Archi's format (besides `id`).
const REF_ATTRS: &[&str] = &["source", "target", "archimateElement", "archimateRelationship", "targetConnections", "profiles", "model", "id"];

/// `UUIDFactory.generateNewIDs`: every identified object gets a new id, and every reference to it
/// follows. Names, documentation and property values are left alone even if they look like ids.
pub fn generate_new_ids(model: &mut Model, ids: &mut IdGen) {
    let mut map: HashMap<String, String> = HashMap::new();
    collect_model_ids(model, &mut |id| {
        map.entry(id.to_string()).or_insert_with(|| ids.next_id());
    });
    rewrite_model(model, &map);
}

fn collect_node_ids(n: &Node, f: &mut dyn FnMut(&str)) {
    if let Some((_, id)) = n.attrs.iter().find(|(k, _)| k == "id") {
        f(id);
    }
    for c in &n.children {
        collect_node_ids(c, f);
    }
}

fn collect_common(c: &Common, f: &mut dyn FnMut(&str)) {
    f(&c.id);
    for n in &c.extra_children {
        collect_node_ids(n, f);
    }
}

fn collect_objects(list: &[DiagramObject], f: &mut dyn FnMut(&str)) {
    for o in list {
        collect_common(&o.common, f);
        for c in &o.source_connections {
            collect_common(&c.common, f);
        }
        collect_objects(&o.children, f);
    }
}

fn collect_folder(folder: &Folder, f: &mut dyn FnMut(&str)) {
    collect_common(&folder.common, f);
    for item in &folder.items {
        match item {
            Item::Element(e) => collect_common(&e.common, f),
            Item::Relationship(r) => collect_common(&r.common, f),
            Item::Diagram(d) => {
                collect_common(&d.common, f);
                collect_objects(&d.children, f);
            }
            Item::Other(n) => collect_node_ids(n, f),
        }
    }
    for sub in &folder.folders {
        collect_folder(sub, f);
    }
}

fn collect_model_ids(model: &Model, f: &mut dyn FnMut(&str)) {
    collect_common(&model.common, f);
    for folder in &model.folders {
        collect_folder(folder, f);
    }
}

fn map_tokens(value: &str, map: &HashMap<String, String>) -> String {
    value.split(' ').map(|t| map.get(t).map_or(t, String::as_str)).collect::<Vec<_>>().join(" ")
}

fn map_id(value: &mut String, map: &HashMap<String, String>) {
    if let Some(new) = map.get(value.as_str()) {
        *value = new.clone();
    }
}

fn rewrite_attrs(attrs: &mut [(String, String)], map: &HashMap<String, String>) {
    for (k, v) in attrs.iter_mut() {
        if REF_ATTRS.contains(&k.as_str()) {
            *v = map_tokens(v, map);
        }
    }
}

fn rewrite_node(n: &mut Node, map: &HashMap<String, String>) {
    rewrite_attrs(&mut n.attrs, map);
    for c in &mut n.children {
        rewrite_node(c, map);
    }
}

fn rewrite_common(c: &mut Common, map: &HashMap<String, String>) {
    map_id(&mut c.id, map);
    rewrite_attrs(&mut c.extra_attrs, map);
    for n in &mut c.extra_children {
        rewrite_node(n, map);
    }
}

fn rewrite_objects(list: &mut [DiagramObject], map: &HashMap<String, String>) {
    for o in list {
        rewrite_common(&mut o.common, map);
        if let Some(e) = &mut o.archimate_element {
            map_id(e, map);
        }
        for t in &mut o.target_connections {
            map_id(t, map);
        }
        for c in &mut o.source_connections {
            rewrite_common(&mut c.common, map);
            map_id(&mut c.source, map);
            map_id(&mut c.target, map);
            if let Some(r) = &mut c.archimate_relationship {
                map_id(r, map);
            }
            for t in &mut c.target_connections {
                map_id(t, map);
            }
        }
        rewrite_objects(&mut o.children, map);
    }
}

fn rewrite_folder(folder: &mut Folder, map: &HashMap<String, String>) {
    rewrite_common(&mut folder.common, map);
    for item in &mut folder.items {
        match item {
            Item::Element(e) => rewrite_common(&mut e.common, map),
            Item::Relationship(r) => {
                rewrite_common(&mut r.common, map);
                map_id(&mut r.source, map);
                map_id(&mut r.target, map);
            }
            Item::Diagram(d) => {
                rewrite_common(&mut d.common, map);
                rewrite_objects(&mut d.children, map);
            }
            Item::Other(n) => rewrite_node(n, map),
        }
    }
    for sub in &mut folder.folders {
        rewrite_folder(sub, map);
    }
}

fn rewrite_model(model: &mut Model, map: &HashMap<String, String>) {
    rewrite_common(&mut model.common, map);
    for folder in &mut model.folders {
        rewrite_folder(folder, map);
    }
}
