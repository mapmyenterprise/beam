//! Read side of jArchi scripts in Beam: every object a jArchi proxy can wrap, in Archi's
//! `eAllContents` order (knowledge/jarchi-in-beam.md §1.3: in a folder sub-folders come before
//! its elements; in a diagram object its source connections come before nested children). The
//! TypeScript runtime (web/src/jarchi) builds `$()`, collections and proxies on this.

use serde::Serialize;

use crate::model::*;

#[derive(Debug, Clone, Serialize, Default)]
pub struct ScriptObject {
    pub id: String,
    /// EClass: `ArchimateModel`, `Folder`, element/relationship type, `ArchimateDiagramModel`,
    /// `DiagramModelArchimateObject`, `DiagramModelArchimateConnection`, `DiagramModelNote`,
    /// `DiagramModelGroup`, `DiagramModelReference`, `DiagramModelConnection`, or another
    /// xsi:type for unmodelled items.
    pub class: String,
    /// Containing object (model, folder, view or diagram object); `None` for the model.
    pub parent: Option<String>,
    pub name: Option<String>,
    pub documentation: Option<String>,
    pub properties: Vec<Property>,
    /// Stored attributes not modelled explicitly (`fillColor`, `accessType`, `profiles`, ...).
    pub attrs: Vec<(String, String)>,
    /// Folder type for top-level folders (`business`, `relations`, ...).
    pub folder_type: Option<String>,
    /// Relationships: source and target concept ids. Connections: source and target object ids.
    pub source: Option<String>,
    pub target: Option<String>,
    /// Diagram components: the concept shown.
    pub concept: Option<String>,
    /// Diagram objects: bounds relative to the parent (`-1` = default size).
    pub bounds: Option<Bounds>,
    /// Diagram components: the view they are on.
    pub view: Option<String>,
    /// Model only: purpose.
    pub purpose: Option<String>,
}

fn diagram_class(kind: &str) -> String {
    match kind {
        "DiagramObject" => "DiagramModelArchimateObject".into(),
        "Group" => "DiagramModelGroup".into(),
        "Note" => "DiagramModelNote".into(),
        other => other.into(),
    }
}

fn connection_class(kind: &str) -> String {
    match kind {
        "Connection" => "DiagramModelArchimateConnection".into(),
        "" => "DiagramModelConnection".into(),
        other => other.into(),
    }
}

/// All objects of the model in `eAllContents` order, the model first.
pub fn snapshot(model: &Model) -> Vec<ScriptObject> {
    let mut out = vec![ScriptObject {
        id: model.common.id.clone(),
        class: "ArchimateModel".into(),
        name: model.common.name.clone(),
        documentation: model.common.documentation.clone(),
        properties: model.common.properties.clone(),
        purpose: model.purpose.clone(),
        ..Default::default()
    }];
    for f in &model.folders {
        folder(f, &model.common.id, &mut out);
    }
    out
}

fn common(c: &Common, class: String, parent: &str) -> ScriptObject {
    ScriptObject {
        id: c.id.clone(),
        class,
        parent: Some(parent.to_string()),
        name: c.name.clone(),
        documentation: c.documentation.clone(),
        properties: c.properties.clone(),
        attrs: c.extra_attrs.clone(),
        ..Default::default()
    }
}

fn folder(f: &Folder, parent: &str, out: &mut Vec<ScriptObject>) {
    let mut o = common(&f.common, "Folder".into(), parent);
    o.folder_type = f.kind.clone();
    out.push(o);
    for sub in &f.folders {
        folder(sub, &f.common.id, out);
    }
    for item in &f.items {
        match item {
            Item::Element(e) => out.push(common(&e.common, e.kind.clone(), &f.common.id)),
            Item::Relationship(r) => {
                let mut o = common(&r.common, r.kind.clone(), &f.common.id);
                o.source = Some(r.source.clone());
                o.target = Some(r.target.clone());
                out.push(o);
            }
            Item::Diagram(d) => {
                let mut o = common(&d.common, "ArchimateDiagramModel".into(), &f.common.id);
                if let Some(vp) = &d.viewpoint {
                    o.attrs.push(("viewpoint".into(), vp.clone()));
                }
                out.push(o);
                for child in &d.children {
                    object(child, &d.common.id, &d.common.id, out);
                }
            }
            Item::Other(n) => out.push(ScriptObject {
                id: n.attr("id").unwrap_or("").to_string(),
                class: n.attr("xsi:type").unwrap_or("").rsplit(':').next().unwrap_or("").to_string(),
                parent: Some(f.common.id.clone()),
                name: n.attr("name").map(str::to_string),
                ..Default::default()
            }),
        }
    }
}

fn object(o: &DiagramObject, parent: &str, view: &str, out: &mut Vec<ScriptObject>) {
    let mut s = common(&o.common, diagram_class(&o.kind), parent);
    s.concept = o.archimate_element.clone();
    s.bounds = Some(o.bounds.unwrap_or_default());
    s.view = Some(view.to_string());
    out.push(s);
    for c in &o.source_connections {
        let mut s = common(&c.common, connection_class(&c.kind), &o.common.id);
        s.concept = c.archimate_relationship.clone();
        s.source = Some(c.source.clone());
        s.target = Some(c.target.clone());
        s.view = Some(view.to_string());
        out.push(s);
    }
    for child in &o.children {
        object(child, &o.common.id, view, out);
    }
}
