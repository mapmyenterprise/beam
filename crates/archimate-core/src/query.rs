//! Read-only queries for the UI: the inspector (one object with its relations and the views it
//! appears in) and model search with filters, like Archi's Properties view, "Model Relations"
//! (Analysis tab) and the model tree's search filter (`SearchFilter`: name, documentation,
//! property values, property key, concept types, views).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::catalog;
use crate::index::{with_index, Indexed};
use crate::model::*;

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

fn concept_ref(at: Indexed, id: &str) -> Ref {
    match (at.concept_type(id), at.common(id)) {
        (Some(kind), Some(c)) => Ref { id: id.into(), name: c.name.clone().unwrap_or_default(), kind: kind.into() },
        _ => Ref { id: id.into(), name: format!("<missing {id}>"), kind: String::new() },
    }
}

/// As [`inspect_indexed`] for a model without an index: builds one.
pub fn inspect(model: &Model, id: &str) -> Option<Inspection> {
    with_index(model, |at| inspect_indexed(at, id))
}

/// The inspector's data for one object, looked up in the index.
pub fn inspect_indexed(at: Indexed, id: &str) -> Option<Inspection> {
    let model = at.model;
    let c = at.common(id)?;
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
        // In model order; a relationship from the concept to itself is listed once, as outgoing.
        let incoming = at.incoming(id).filter(|r| at.relationship_ends(r).is_some_and(|(_, source, _)| source != id));
        i.relations = at
            .in_model_order(at.outgoing(id).chain(incoming))
            .into_iter()
            .filter_map(|r| at.relationship(r))
            .map(|r| {
                let (direction, other) = if r.source == id { ("out", &r.target) } else { ("in", &r.source) };
                Relation {
                    id: r.common.id.clone(),
                    kind: r.kind.clone(),
                    name: r.common.name.clone().unwrap_or_default(),
                    direction,
                    other: concept_ref(at, other),
                }
            })
            .collect();
        i.views = at
            .views_showing(id)
            .into_iter()
            .map(|d| Ref { id: d.common.id.clone(), name: d.common.name.clone().unwrap_or_default(), kind: "view".into() })
            .collect();
        i
    };

    if model.common.id == id {
        let mut i = base("model".into(), "model");
        i.purpose = Some(model.purpose.clone().unwrap_or_default());
        return Some(i);
    }
    if at.folder(id).is_some() {
        return Some(base("folder".into(), "folder"));
    }
    if let Some(e) = at.element(id) {
        let mut i = concept_extras(base(e.kind.clone(), "element"));
        if e.kind == "Junction" {
            i.junction_type = Some(if concept_attr(&e.common, "type") == Some("or") { "or" } else { "and" }.into());
        }
        return Some(i);
    }
    if let Some(r) = at.relationship(id) {
        let mut i = concept_extras(base(r.kind.clone(), "relationship"));
        i.source = Some(concept_ref(at, &r.source));
        i.target = Some(concept_ref(at, &r.target));
        // As Archi's sections show them: a value out of range is Write (AccessRelationshipSection#update).
        match r.kind.as_str() {
            "AccessRelationship" => i.access_type = Some(concept_attr(&r.common, "accessType").and_then(|v| v.parse().ok()).filter(|v| *v <= 3).unwrap_or(0)),
            "InfluenceRelationship" => i.strength = Some(concept_attr(&r.common, "strength").unwrap_or_default().to_string()),
            "AssociationRelationship" => i.directed = Some(concept_attr(&r.common, "directed") == Some("true")),
            _ => {}
        }
        return Some(i);
    }
    if let Some(d) = at.diagram(id) {
        let mut i = base("view".into(), "view");
        i.viewpoint = Some(d.viewpoint.clone().unwrap_or_default());
        return Some(i);
    }
    // A diagram object or connection that is not an ArchiMate concept (note, group, plain line).
    let kind = at.object(id).map_or_else(|| "DiagramModelConnection".into(), |(_, o)| o.kind.clone());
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

/// As [`search_indexed`] for a model without an index: builds one.
pub fn search(model: &Model, q: &SearchQuery) -> Vec<Hit> {
    with_index(model, |at| search_indexed(at, q))
}

/// The objects that match, in model order: elements, then relationships, then views.
pub fn search_indexed(at: Indexed, q: &SearchQuery) -> Vec<Hit> {
    let needle = q.text.trim().to_lowercase();
    let contains = |s: &str| s.to_lowercase().contains(&needle);
    let in_scope = |group: &str| match q.scope.as_str() {
        "" | "all" => true,
        "elements" => group != "relationships" && group != "views",
        scope => group == scope,
    };
    let is_relationship = |kind: &str| kind.ends_with("Relationship");
    let mut items = at.concepts_of(|kind| !is_relationship(kind) && in_scope(catalog::element_type(kind).map_or("other", |t| t.folder)));
    if in_scope("relationships") {
        items.extend(at.concepts_of(is_relationship));
    }
    let concepts = items.into_iter().filter_map(|item| match item {
        Item::Element(e) => Some((&e.common, e.kind.as_str())),
        Item::Relationship(r) => Some((&r.common, r.kind.as_str())),
        _ => None,
    });
    let views = in_scope("views").then(|| at.model.diagrams().map(|d| (&d.common, "view")));

    concepts
        .chain(views.into_iter().flatten())
        .filter_map(|(c, kind)| {
            let props: Vec<&Property> = match &q.property_key {
                Some(k) => c.properties.iter().filter(|p| p.key.as_deref().unwrap_or("") == k).collect(),
                None => c.properties.iter().collect(),
            };
            if q.property_key.is_some() && props.is_empty() {
                return None;
            }
            let hit = |matched, detail: String| Hit { id: c.id.clone(), name: c.name.clone().unwrap_or_default(), kind: kind.to_string(), matched, detail };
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
