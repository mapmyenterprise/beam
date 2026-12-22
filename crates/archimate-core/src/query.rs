//! Read-only queries for the UI: the inspector (one object with its relations and the views it
//! appears in) and model search with filters, like Archi's Properties view, "Model Relations"
//! (Analysis tab) and the model tree's search filter (`SearchFilter`: name, documentation,
//! property values, property key, concept types, views).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::catalog;
use crate::model::*;

/// Shared fields of any object with an id: the model, a folder, a concept, a view, a diagram
/// object or a connection.
pub fn common<'a>(model: &'a Model, id: &str) -> Option<&'a Common> {
    fn in_objects<'a>(list: &'a [DiagramObject], id: &str) -> Option<&'a Common> {
        list.iter().find_map(|o| {
            if o.common.id == id {
                return Some(&o.common);
            }
            o.source_connections.iter().find(|c| c.common.id == id).map(|c| &c.common).or_else(|| in_objects(&o.children, id))
        })
    }
    if model.common.id == id {
        return Some(&model.common);
    }
    model.all_folders().into_iter().find_map(|f| {
        if f.common.id == id {
            return Some(&f.common);
        }
        f.items.iter().find_map(|item| match item {
            Item::Element(e) if e.common.id == id => Some(&e.common),
            Item::Relationship(r) if r.common.id == id => Some(&r.common),
            Item::Diagram(d) if d.common.id == id => Some(&d.common),
            Item::Diagram(d) => in_objects(&d.children, id),
            _ => None,
        })
    })
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Ref {
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Relation {
    pub id: String,
    pub kind: String,
    pub name: String,
    /// `out` = this concept is the source, `in` = the target.
    #[cfg_attr(feature = "ts", ts(type = "\"in\" | \"out\""))]
    pub direction: &'static str,
    pub other: Ref,
}

/// Everything the inspector shows for one object.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Inspection {
    pub id: String,
    /// `model`, `folder`, `view`, a concept type (`BusinessActor`, `ServingRelationship`, …), or a
    /// diagram object/connection type (`Note`, `Group`, `DiagramModelConnection`, …).
    pub kind: String,
    /// `model`, `folder`, `element`, `relationship`, `view`, `diagram-object`.
    #[cfg_attr(feature = "ts", ts(type = "\"model\" | \"folder\" | \"element\" | \"relationship\" | \"view\" | \"diagram-object\""))]
    pub category: &'static str,
    pub name: String,
    pub documentation: String,
    pub properties: Vec<Property>,
    /// Model only.
    pub purpose: Option<String>,
    /// Notes only: the text.
    pub text: Option<String>,
    /// The name can't be changed (top-level folders).
    pub fixed_name: bool,
    /// Relationship only: source and target concepts.
    pub source: Option<Ref>,
    pub target: Option<Ref>,
    /// Concepts: relationships attached to it (Archi "Model Relations").
    pub relations: Vec<Relation>,
    /// Concepts: views that show it ("Analysis" tab, `DiagramModelUtils.findReferencedDiagramsForArchimateConcept`).
    pub views: Vec<Ref>,
    /// Views only: the viewpoint id as stored (`""` = none).
    pub viewpoint: Option<String>,
    /// Access relationships only: `accessType` (0 write, the default; 1 read; 2 access; 3 read/write).
    pub access_type: Option<u8>,
    /// Influence relationships only: `strength` (`""` = none).
    pub strength: Option<String>,
    /// Association relationships only: `directed`.
    pub directed: Option<bool>,
    /// Junctions only: `"and"` or `"or"`.
    pub junction_type: Option<String>,
    /// Legends only (a note with the feature `legend`): the options.
    pub legend: Option<crate::legend::LegendOptions>,
}

/// A stored attribute of a concept.
fn concept_attr<'a>(c: &'a Common, key: &str) -> Option<&'a str> {
    c.extra_attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn concept_ref(model: &Model, id: &str) -> Ref {
    if let Some(e) = model.element(id) {
        return Ref { id: id.into(), name: e.common.name.clone().unwrap_or_default(), kind: e.kind.clone() };
    }
    if let Some(r) = model.relationships().find(|r| r.common.id == id) {
        return Ref { id: id.into(), name: r.common.name.clone().unwrap_or_default(), kind: r.kind.clone() };
    }
    Ref { id: id.into(), name: format!("<missing {id}>"), kind: String::new() }
}

fn view_shows(d: &Diagram, concept: &str) -> bool {
    fn walk(objs: &[DiagramObject], concept: &str) -> bool {
        objs.iter().any(|o| {
            o.archimate_element.as_deref() == Some(concept)
                || o.source_connections.iter().any(|c| c.archimate_relationship.as_deref() == Some(concept))
                || walk(&o.children, concept)
        })
    }
    walk(&d.children, concept)
}

pub fn inspect(model: &Model, id: &str) -> Option<Inspection> {
    let c = common(model, id)?;
    let base = |kind: String, category| Inspection {
        id: id.into(),
        kind,
        category,
        name: c.name.clone().unwrap_or_default(),
        documentation: c.documentation.clone().unwrap_or_default(),
        properties: c.properties.clone(),
        purpose: None,
        text: c.extra_children.iter().find(|n| n.name == "content").map(|n| n.text.clone()),
        fixed_name: model.folders.iter().any(|f| f.common.id == id),
        source: None,
        target: None,
        relations: Vec::new(),
        views: Vec::new(),
        viewpoint: None,
        access_type: None,
        strength: None,
        directed: None,
        junction_type: None,
        legend: crate::legend::options_in(c),
    };
    let concept_extras = |mut i: Inspection| {
        i.relations = model
            .relationships()
            .filter_map(|r| {
                let (direction, other) = if r.source == id {
                    ("out", &r.target)
                } else if r.target == id {
                    ("in", &r.source)
                } else {
                    return None;
                };
                Some(Relation {
                    id: r.common.id.clone(),
                    kind: r.kind.clone(),
                    name: r.common.name.clone().unwrap_or_default(),
                    direction,
                    other: concept_ref(model, other),
                })
            })
            .collect();
        i.views = model
            .diagrams()
            .filter(|d| view_shows(d, id))
            .map(|d| Ref { id: d.common.id.clone(), name: d.common.name.clone().unwrap_or_default(), kind: "view".into() })
            .collect();
        i
    };

    if model.common.id == id {
        let mut i = base("model".into(), "model");
        i.purpose = Some(model.purpose.clone().unwrap_or_default());
        return Some(i);
    }
    if model.all_folders().iter().any(|f| f.common.id == id) {
        return Some(base("folder".into(), "folder"));
    }
    if let Some(e) = model.element(id) {
        let mut i = concept_extras(base(e.kind.clone(), "element"));
        if e.kind == "Junction" {
            i.junction_type = Some(if concept_attr(&e.common, "type") == Some("or") { "or" } else { "and" }.into());
        }
        return Some(i);
    }
    if let Some(r) = model.relationships().find(|r| r.common.id == id) {
        let mut i = concept_extras(base(r.kind.clone(), "relationship"));
        i.source = Some(concept_ref(model, &r.source));
        i.target = Some(concept_ref(model, &r.target));
        // As Archi's sections show them: a value out of range is Write (AccessRelationshipSection#update).
        match r.kind.as_str() {
            "AccessRelationship" => i.access_type = Some(concept_attr(&r.common, "accessType").and_then(|v| v.parse().ok()).filter(|v| *v <= 3).unwrap_or(0)),
            "InfluenceRelationship" => i.strength = Some(concept_attr(&r.common, "strength").unwrap_or_default().to_string()),
            "AssociationRelationship" => i.directed = Some(concept_attr(&r.common, "directed") == Some("true")),
            _ => {}
        }
        return Some(i);
    }
    if let Some(d) = model.diagrams().find(|d| d.common.id == id) {
        let mut i = base("view".into(), "view");
        i.viewpoint = Some(d.viewpoint.clone().unwrap_or_default());
        return Some(i);
    }
    // A diagram object or connection that is not an ArchiMate concept (note, group, plain line).
    let kind = crate::arm::find_object(model, id).map_or_else(|| "DiagramModelConnection".into(), |(_, o)| o.kind.clone());
    Some(base(kind, "diagram-object"))
}

/// What to look for. Mirrors Archi's tree filter: text matched in name, documentation and/or
/// property values; optionally only concepts carrying a property key; restricted by type.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SearchQuery {
    pub text: String,
    pub in_name: bool,
    pub in_documentation: bool,
    pub in_properties: bool,
    /// Only objects that have a property with this key (the text then also matches its value).
    pub property_key: Option<String>,
    /// `all`, `elements`, `relationships`, `views`, or a layer folder (`business`, `application`, …).
    pub scope: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// Where the text matched: `name`, `documentation`, `property` (empty when only filters apply).
    pub matched: &'static str,
    /// The matching snippet (documentation line or `key = value`), for display.
    pub detail: String,
}

pub fn search(model: &Model, q: &SearchQuery) -> Vec<Hit> {
    let needle = q.text.trim().to_lowercase();
    let contains = |s: &str| s.to_lowercase().contains(&needle);
    let mut candidates: Vec<(&Common, String, &str)> = Vec::new();
    for e in model.elements() {
        candidates.push((&e.common, e.kind.clone(), catalog::element_type(&e.kind).map_or("other", |t| t.folder)));
    }
    for r in model.relationships() {
        candidates.push((&r.common, r.kind.clone(), "relationships"));
    }
    for d in model.diagrams() {
        candidates.push((&d.common, "view".into(), "views"));
    }

    candidates
        .into_iter()
        .filter(|(_, _, group)| match q.scope.as_str() {
            "" | "all" => true,
            "elements" => *group != "relationships" && *group != "views",
            scope => *group == scope,
        })
        .filter_map(|(c, kind, _)| {
            let props: Vec<&Property> = match &q.property_key {
                Some(k) => c.properties.iter().filter(|p| p.key.as_deref().unwrap_or("") == k).collect(),
                None => c.properties.iter().collect(),
            };
            if q.property_key.is_some() && props.is_empty() {
                return None;
            }
            let hit = |matched, detail: String| Hit { id: c.id.clone(), name: c.name.clone().unwrap_or_default(), kind: kind.clone(), matched, detail };
            if needle.is_empty() {
                let detail = props.first().map(|p| prop_text(p)).filter(|_| q.property_key.is_some()).unwrap_or_default();
                return Some(hit("", detail));
            }
            if q.in_name && contains(c.name.as_deref().unwrap_or("")) {
                return Some(hit("name", String::new()));
            }
            if q.in_documentation {
                if let Some(line) = c.documentation.as_deref().unwrap_or("").lines().find(|l| contains(l)) {
                    return Some(hit("documentation", line.trim().to_string()));
                }
            }
            if q.in_properties || q.property_key.is_some() {
                if let Some(p) =
                    props.iter().find(|p| contains(p.value.as_deref().unwrap_or("")) || (q.property_key.is_none() && contains(p.key.as_deref().unwrap_or(""))))
                {
                    return Some(hit("property", prop_text(p)));
                }
            }
            None
        })
        .collect()
}

fn prop_text(p: &Property) -> String {
    format!("{} = {}", p.key.as_deref().unwrap_or(""), p.value.as_deref().unwrap_or(""))
}

/// All property keys used anywhere in the model, sorted (for the key filter and autocompletion).
pub fn property_keys(model: &Model) -> Vec<String> {
    let mut keys = BTreeSet::new();
    let mut add = |c: &Common| {
        for p in &c.properties {
            if let Some(k) = &p.key {
                keys.insert(k.clone());
            }
        }
    };
    add(&model.common);
    for f in model.all_folders() {
        add(&f.common);
        for item in &f.items {
            match item {
                Item::Element(e) => add(&e.common),
                Item::Relationship(r) => add(&r.common),
                Item::Diagram(d) => add(&d.common),
                Item::Other(_) => {}
            }
        }
    }
    keys.into_iter().collect()
}
