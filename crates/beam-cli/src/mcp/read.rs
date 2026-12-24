//! The tools that only look. Every object comes with its id, type and name, so that the next question
//! can name it; long texts and lists are cut and say so ([`page`](super::page)).

use std::collections::BTreeMap;

use rmcp::schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use archimate_core::analysis::{neighbourhood_indexed, NeighbourQuery};
use archimate_core::compare::{compare, FieldDifference, ObjectChange};
use archimate_core::graph_query::{self, GraphCell, GraphQueryOptions};
use archimate_core::index::{Direction, Indexed};
use archimate_core::query::{inspect_indexed, property_keys, search_indexed, Hit, SearchQuery};
use archimate_core::validator::{validate_indexed, Severity, ValidationIssue};
use archimate_core::{catalog, rules, Connection, DiagramObject, Folder};

use super::page::{first, limit, short, snippet, Cursor};
use super::session::Session;
use super::{Tool, ToolError};
use crate::commands::{only_meaning, summary};
use crate::text::clip;

/// Characters of one documentation that `get_object` gives at a time.
const DOCUMENTATION: usize = 6_000;

/// `{id, type, name}`: how a concept or view is named everywhere.
fn named(at: Indexed, id: &str) -> Value {
    let name = at.common(id).and_then(|c| c.name.as_deref()).unwrap_or_default();
    json!({ "id": id, "type": at.concept_type(id).or_else(|| at.diagram(id).map(|_| "view")), "name": short(name) })
}

fn folder_path(at: Indexed, id: &str) -> String {
    at.folder_path(id).iter().map(|f| f.common.name.as_deref().unwrap_or("?")).collect::<Vec<_>>().join(" / ")
}

/// Without what is empty: it only costs tokens.
fn tidy(value: Value) -> Value {
    match value {
        Value::Object(fields) => {
            let empty = |v: &Value| v.is_null() || v.as_str() == Some("") || v.as_array().is_some_and(Vec::is_empty);
            Value::Object(fields.into_iter().filter(|(_, v)| !empty(v)).collect())
        }
        other => other,
    }
}

fn with(page: Map<String, Value>, more: Value) -> Value {
    let mut out = match more {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
    out.extend(page);
    Value::Object(out)
}

/// `Serving` or `ServingRelationship`, `BusinessActor`: the type's full name.
fn concept_type(name: &str) -> Result<String, ToolError> {
    let known = || catalog::element_types().map(|t| t.kind).chain(rules::RELATIONSHIPS.iter().copied());
    let long = format!("{name}Relationship");
    known().find(|k| k.eq_ignore_ascii_case(name) || k.eq_ignore_ascii_case(&long)).map(str::to_string).ok_or_else(|| {
        let near: Vec<&str> = known().filter(|k| !name.is_empty() && k.to_lowercase().contains(&name.to_lowercase())).collect();
        let hint = if near.is_empty() { String::new() } else { format!(" Similar: {}.", near.join(", ")) };
        ToolError::new(format!("There is no ArchiMate type \"{}\".{hint}", clip(name, 60)))
    })
}

fn no_object(id: &str) -> ToolError {
    ToolError::new(format!("There is no object with the id \"{}\". Use ids from the results of the tools, not names.", clip(id, 80)))
}

// ───────────────────────── model_overview ─────────────────────────

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct ModelOverview {}

impl Tool for ModelOverview {
    fn run(self, session: &mut Session, _client: &str) -> Result<Value, ToolError> {
        let (at, model) = (session.editor.indexed(), session.editor.model());
        let mut elements = BTreeMap::new();
        for e in model.elements() {
            *elements.entry(short(&e.kind).as_str().unwrap_or_default().to_string()).or_insert(0) += 1;
        }
        let mut relationships = BTreeMap::new();
        for r in model.relationships() {
            *relationships.entry(short(&r.kind).as_str().unwrap_or_default().to_string()).or_insert(0) += 1;
        }
        let views: Vec<_> = model.diagrams().collect();
        let specializations = session.editor.specializations();
        fn all(f: &Folder) -> usize {
            f.items.len() + f.folders.iter().map(all).sum::<usize>()
        }
        let folder = |f: &Folder| json!({ "id": f.common.id, "name": short(f.common.name.as_deref().unwrap_or_default()), "objects": all(f) });
        let folders: Vec<Value> = model
            .folders
            .iter()
            .map(|f| {
                let mut top = folder(f);
                if !f.folders.is_empty() {
                    top["folders"] = first(&f.folders, 15, folder);
                }
                top
            })
            .take(20)
            .collect();
        let mut overview = json!({
            "file": short(&session.name),
            "read_only": session.settings.read_only,
            "id": model.common.id,
            "name": short(model.common.name.as_deref().unwrap_or_default()),
            "purpose": snippet(model.purpose.as_deref().unwrap_or_default()),
            "elements": first(&elements.into_iter().collect::<Vec<_>>(), 70, |(k, n)| json!({ "type": k, "count": n })),
            "relationships": first(&relationships.into_iter().collect::<Vec<_>>(), 20, |(k, n)| json!({ "type": k, "count": n })),
            "folders": folders,
            "views": first(&views, 40, |v| json!({ "id": v.common.id, "name": named(at, &v.common.id)["name"] })),
            "property_keys": first(&property_keys(model), 40, |k| short(k)),
            "specializations": first(&specializations, 30, |s| json!({ "id": s.id, "name": short(&s.name), "type": short(&s.concept_type), "used": s.usage })),
        });
        if !session.repaired.is_empty() {
            overview["repaired_ids"] = json!({
                "note": "The file is damaged: these objects had no id, or that of another object. They have new ids here; the file gets them with the next change.",
                "objects": first(&session.repaired, 40, |r| json!({ "id": r.id, "was": r.was, "type": short(&r.kind), "name": short(&r.name) })),
            });
        }
        Ok(overview)
    }
}

// ───────────────────────── search ─────────────────────────

/// What sort of thing to search.
#[derive(Clone, Copy, Default, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars", inline)]
#[serde(rename_all = "snake_case")]
enum Among {
    #[default]
    All,
    Elements,
    Relationships,
    Views,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct Search {
    /// Text in the name, the documentation or a property; case does not matter. Without it: everything the other filters let through.
    text: Option<String>,
    #[serde(default)]
    among: Among,
    /// Only this ArchiMate type, such as ApplicationComponent or ServingRelationship.
    #[serde(rename = "type")]
    kind: Option<String>,
    /// Only objects with this property; text then has to be in its value.
    property: Option<String>,
    /// Only what is in this folder or the folders in it (its id).
    folder: Option<String>,
    /// 1 to 100, 25 if left out.
    limit: Option<u32>,
    /// next_cursor of the page before.
    cursor: Option<String>,
}

impl Tool for Search {
    fn run(self, session: &mut Session, _client: &str) -> Result<Value, ToolError> {
        let cursor = Cursor::read(self.cursor.as_deref(), session.version)?;
        let at = session.editor.indexed();
        let kind = self.kind.as_deref().map(concept_type).transpose()?;
        if let Some(f) = self.folder.as_deref().filter(|f| at.folder(f).is_none()) {
            return Err(no_object(f));
        }
        let scope = match self.among {
            Among::All => "all",
            Among::Elements => "elements",
            Among::Relationships => "relationships",
            Among::Views => "views",
        };
        let query = SearchQuery {
            text: self.text.unwrap_or_default(),
            in_name: self.property.is_none(),
            in_documentation: self.property.is_none(),
            in_properties: true,
            property_key: self.property,
            scope: scope.into(),
        };
        let mut hits = search_indexed(at, &query);
        hits.retain(|h| kind.as_ref().is_none_or(|k| *k == h.kind));
        if let Some(folder) = &self.folder {
            hits.retain(|h| at.folder_path(&h.id).iter().any(|f| f.common.id == *folder));
        }
        let show = |h: &Hit| {
            let ends = at.relationship_ends(&h.id);
            tidy(json!({
                "id": h.id,
                "type": short(&h.kind),
                "name": short(&h.name),
                "source": ends.map(|(_, s, _)| named(at, s)),
                "target": ends.map(|(_, _, t)| named(at, t)),
                "found_in": if h.matched == "name" { "" } else { h.matched },
                "text": snippet(&h.detail),
            }))
        };
        Ok(cursor.page("objects", &hits, limit(self.limit, 25, 100), show).into())
    }
}

// ───────────────────────── get_object ─────────────────────────

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct GetObject {
    /// The id of an element, relationship, view, folder, figure, or of the model.
    id: String,
    /// Begin the documentation at this character, to read on in a long one.
    documentation_from: Option<u32>,
    /// next_cursor of the page before: more relationships.
    cursor: Option<String>,
}

impl Tool for GetObject {
    fn run(self, session: &mut Session, _client: &str) -> Result<Value, ToolError> {
        let cursor = Cursor::read(self.cursor.as_deref(), session.version)?;
        let at = session.editor.indexed();
        let i = inspect_indexed(at, &self.id).ok_or_else(|| no_object(&self.id))?;
        let from = self.documentation_from.unwrap_or(0) as usize;
        let rest: String = i.documentation.chars().skip(from).collect();
        let shown = clip(&rest, DOCUMENTATION);
        let more = rest.chars().count().checked_sub(DOCUMENTATION).filter(|n| *n > 0).map(|_| from + DOCUMENTATION);
        let of = |r: &Option<archimate_core::query::Ref>| r.as_ref().map(|r| named(at, &r.id));
        let specialization = session.editor.specialization_of(&self.id);
        let specialization = specialization.and_then(|id| session.editor.specializations().into_iter().find(|s| s.id == id));
        let object = tidy(json!({
            "id": i.id,
            "type": short(&i.kind),
            "name": short(&i.name),
            "folder": short(&folder_path(at, &i.id)),
            "source": of(&i.source),
            "target": of(&i.target),
            "specialization": specialization.map(|s| json!({ "id": s.id, "name": short(&s.name) })),
            "purpose": i.purpose.as_deref().map(snippet),
            "documentation": shown,
            "documentation_continues_at": more,
            "text": i.text.as_deref().map(snippet),
            "viewpoint": i.viewpoint.as_deref().map(short),
            "access_type": i.access_type.map(|a| ["write", "read", "access", "read/write"].get(a as usize).copied()),
            "strength": i.strength.as_deref().map(short),
            "directed": i.directed,
            "junction_type": i.junction_type,
            "properties": first(&i.properties, 40, |p| json!({ "key": short(p.key.as_deref().unwrap_or_default()), "value": snippet(p.value.as_deref().unwrap_or_default()) })),
            "views": first(&i.views, 20, |v| json!({ "id": v.id, "name": short(&v.name) })),
        }));
        if i.relations.is_empty() {
            return Ok(object);
        }
        let relations = cursor.page("relationships", &i.relations, 25, |r| {
            tidy(json!({ "id": r.id, "type": short(&r.kind), "name": short(&r.name), "direction": r.direction, "other": named(at, &r.other.id) }))
        });
        let total = relations["total"].clone();
        let mut out = with(relations, object);
        if let Value::Object(fields) = &mut out {
            fields.remove("total");
            fields.insert("relationships_total".into(), total);
        }
        Ok(out)
    }
}

// ───────────────────────── traverse ─────────────────────────

/// Which way to go along relationships.
#[derive(Clone, Copy, Default, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars", inline)]
#[serde(rename_all = "snake_case")]
enum Way {
    /// From source to target.
    Out,
    /// From target to source.
    In,
    #[default]
    Both,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct Traverse {
    /// The id of the element or relationship to start from.
    id: String,
    #[serde(default)]
    direction: Way,
    /// Follow only these types, such as ServingRelationship. All if left out.
    #[serde(default)]
    relationship_types: Vec<String>,
    /// Steps to go: 1, 2 or 3. 1 if left out.
    depth: Option<u32>,
    /// 1 to 100, 40 if left out.
    limit: Option<u32>,
    /// next_cursor of the page before.
    cursor: Option<String>,
}

impl Tool for Traverse {
    fn run(self, session: &mut Session, _client: &str) -> Result<Value, ToolError> {
        let cursor = Cursor::read(self.cursor.as_deref(), session.version)?;
        let at = session.editor.indexed();
        if !at.is_concept(&self.id) {
            return Err(no_object(&self.id));
        }
        let depth = self.depth.unwrap_or(1);
        if !(1..=3).contains(&depth) {
            return Err(ToolError::new("depth must be 1, 2 or 3. For longer paths use query with a shortest path."));
        }
        let query = NeighbourQuery {
            start: vec![self.id.clone()],
            depth,
            direction: match self.direction {
                Way::Out => Direction::Out,
                Way::In => Direction::In,
                Way::Both => Direction::Both,
            },
            relationship_kinds: self.relationship_types.iter().map(|k| concept_type(k)).collect::<Result<_, _>>()?,
            exclude_element_kinds: Vec::new(),
        };
        let mut reached = neighbourhood_indexed(at, &query).concepts;
        reached.retain(|r| r.depth > 0);
        let page = cursor.page("reached", &reached, limit(self.limit, 40, 100), |r| {
            json!({
                "id": r.id,
                "type": short(&r.kind),
                "name": short(&r.name),
                "depth": r.depth,
                "via": r.via.as_deref().map(|v| named(at, v)),
                "from": r.from,
            })
        });
        Ok(with(page, json!({ "start": named(at, &self.id) })))
    }
}

// ───────────────────────── get_view ─────────────────────────

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct GetView {
    /// The id of the view.
    id: String,
    /// 1 to 200, 100 if left out: figures and connections together.
    limit: Option<u32>,
    /// next_cursor of the page before.
    cursor: Option<String>,
}

enum OnView<'a> {
    Figure(&'a DiagramObject, Option<&'a str>),
    Connection(&'a Connection),
}

impl Tool for GetView {
    fn run(self, session: &mut Session, _client: &str) -> Result<Value, ToolError> {
        fn walk<'a>(list: &'a [DiagramObject], parent: Option<&'a str>, figures: &mut Vec<OnView<'a>>, connections: &mut Vec<OnView<'a>>) {
            for o in list {
                figures.push(OnView::Figure(o, parent));
                connections.extend(o.source_connections.iter().map(OnView::Connection));
                walk(&o.children, Some(&o.common.id), figures, connections);
            }
        }
        let cursor = Cursor::read(self.cursor.as_deref(), session.version)?;
        let at = session.editor.indexed();
        let view = at.diagram(&self.id).ok_or_else(|| no_object(&self.id))?;
        let (mut all, mut connections) = (Vec::new(), Vec::new());
        walk(&view.children, None, &mut all, &mut connections);
        all.append(&mut connections);
        let page = cursor.page("contents", &all, limit(self.limit, 100, 200), |x| match x {
            OnView::Figure(o, parent) => {
                let b = o.bounds.unwrap_or_default();
                let text = o.common.extra_children.iter().find(|n| n.name == "content").map(|n| snippet(&n.text));
                let element = o.archimate_element.as_deref().map(|e| named(at, e));
                tidy(json!({
                    "figure": o.common.id,
                    "kind": if element.is_some() { Value::Null } else { short(&o.kind) },
                    "element": element,
                    "name": if o.archimate_element.is_some() { Value::Null } else { short(o.common.name.as_deref().unwrap_or_default()) },
                    "text": text,
                    "inside": parent,
                    "bounds": [b.x, b.y, b.width, b.height],
                }))
            }
            OnView::Connection(c) => tidy(json!({
                "connection": c.common.id,
                "relationship": c.archimate_relationship.as_deref().map(|r| named(at, r)),
                "name": if c.archimate_relationship.is_some() { Value::Null } else { short(c.common.name.as_deref().unwrap_or_default()) },
                "source": c.source,
                "target": c.target,
            })),
        });
        Ok(with(
            page,
            tidy(json!({
                "id": view.common.id,
                "name": short(view.common.name.as_deref().unwrap_or_default()),
                "viewpoint": view.viewpoint.as_deref().map(short),
                "documentation": snippet(view.common.documentation.as_deref().unwrap_or_default()),
            })),
        ))
    }
}

// ───────────────────────── query ─────────────────────────

pub const QUERY_DESCRIPTION: &str = r#"Run a read-only graph query, a part of openCypher, for questions the other tools cannot answer in one call: patterns, missing things, counts.

Nodes: (a:ApplicationComponent), (n:BusinessLayer), (e:Element), (v:View); "|" means or. Steps: -[r:Serving]-> along a relationship, -[]- in either direction, -[:Flow]->{1,3} repeated, -[:IN_VIEW]-> from a concept to the views that show it.
Properties: n.name, n.type, n.id, n.documentation, n.specialization, n.prop["Owner"]. What is missing or empty is null: use IS NULL.
Clauses: MATCH, OPTIONAL MATCH, WHERE, WITH, RETURN [DISTINCT], ORDER BY, SKIP, LIMIT; count(), collect(), shortestPath(). Nothing can be changed with a query.

MATCH (a:ApplicationComponent) WHERE NOT (a)-[:IN_VIEW]->() RETURN a
MATCH (a:Element)-[r]->(b:Element) RETURN type(r) AS type, count(r) AS n ORDER BY n DESC"#;

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct Query {
    query: String,
    /// Rows, 1 to 200; 50 if left out.
    limit: Option<u32>,
    /// next_cursor of the page before.
    cursor: Option<String>,
}

/// Rows a query may have in all, over all pages.
const ROWS: usize = 5_000;

impl Tool for Query {
    fn run(self, session: &mut Session, _client: &str) -> Result<Value, ToolError> {
        let cursor = Cursor::read(self.cursor.as_deref(), session.version)?;
        let options = GraphQueryOptions { max_rows: ROWS, ..Default::default() };
        let result = graph_query::run_indexed(session.editor.indexed(), &self.query, &options).map_err(|e| {
            let near = clip(self.query.get(e.bytes.start..).unwrap_or_default(), 40);
            let place = if near.is_empty() { "at the end".to_string() } else { format!("at \"{near}\"") };
            ToolError::new(format!("The query has a mistake {place}: {e}"))
        })?;
        let page = cursor.page("rows", &result.rows, limit(self.limit, 50, 200), |row| row.iter().map(|c| cell(c, 0)).collect());
        let more = result.truncated.then(|| format!("Only the first {ROWS} rows can be read. Use WHERE, LIMIT or count()."));
        Ok(with(page, tidy(json!({ "columns": result.columns.iter().map(|c| short(c)).collect::<Vec<_>>(), "note": more }))))
    }
}

/// A value of a result, short. `depth`: lists in lists.
fn cell(value: &GraphCell, depth: usize) -> Value {
    let list = |items: &[GraphCell]| if depth > 2 { json!("…") } else { first(items, 20, |i| cell(i, depth + 1)) };
    match value {
        GraphCell::Null => Value::Null,
        GraphCell::Bool { value } => json!(value),
        GraphCell::Number { value } => json!(value),
        GraphCell::Text { value } => snippet(value),
        GraphCell::List { items } => list(items),
        GraphCell::Concept { id, name, concept_type } => json!({ "id": id, "type": short(concept_type), "name": short(name) }),
        GraphCell::View { id, name } => json!({ "id": id, "type": "view", "name": short(name) }),
        GraphCell::InView { view, .. } => json!({ "type": "IN_VIEW", "view": view }),
        GraphCell::Path { nodes, relationships } => json!({ "nodes": list(nodes), "relationships": list(relationships) }),
    }
}

// ───────────────────────── validate ─────────────────────────

/// How bad an issue is.
#[derive(Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars", inline)]
#[serde(rename_all = "snake_case")]
enum Bad {
    Error,
    Warning,
    Advice,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct Validate {
    /// Only issues of this severity. All if left out.
    severity: Option<Bad>,
    /// 1 to 100, 25 if left out.
    limit: Option<u32>,
    /// next_cursor of the page before.
    cursor: Option<String>,
}

pub fn issue_entry(i: &ValidationIssue) -> Value {
    json!({ "severity": i.severity, "check": i.name, "object": i.object, "issue": snippet(&i.description) })
}

impl Tool for Validate {
    fn run(self, session: &mut Session, _client: &str) -> Result<Value, ToolError> {
        let cursor = Cursor::read(self.cursor.as_deref(), session.version)?;
        let mut issues = validate_indexed(session.editor.indexed());
        let of = |s: Severity| issues.iter().filter(|i| i.severity == s).count();
        let counts = json!({ "errors": of(Severity::Error), "warnings": of(Severity::Warning), "advice": of(Severity::Advice) });
        let wanted = self.severity.map(|s| match s {
            Bad::Error => Severity::Error,
            Bad::Warning => Severity::Warning,
            Bad::Advice => Severity::Advice,
        });
        issues.retain(|i| wanted.is_none_or(|w| w == i.severity));
        Ok(with(cursor.page("issues", &issues, limit(self.limit, 25, 100), issue_entry), counts))
    }
}

// ───────────────────────── diff ─────────────────────────

/// The two states to compare.
#[derive(Clone, Copy, Default, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars", inline)]
#[serde(rename_all = "snake_case")]
enum Since {
    /// From when this server started to now.
    #[default]
    SessionStart,
    /// From the base file the person gave when starting the server (--base) to now.
    Base,
    /// From now to what the proposal would make of it.
    Proposal,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
pub struct Diff {
    #[serde(default)]
    compare: Since,
    /// The handle from propose_changes, for compare = proposal.
    proposal: Option<String>,
    /// Also positions, colours and orders. false if left out.
    #[serde(default)]
    layout: bool,
    /// 1 to 100, 25 if left out.
    limit: Option<u32>,
    /// next_cursor of the page before.
    cursor: Option<String>,
}

pub fn change_entry(o: &ObjectChange) -> Value {
    let state = o.after.as_ref().or(o.before.as_ref());
    let field = |f: &FieldDifference| {
        tidy(
            json!({ "field": f.field, "key": f.key.as_deref().map(short), "before": f.before.as_deref().map(snippet), "after": f.after.as_deref().map(snippet) }),
        )
    };
    tidy(json!({
        "change": o.change,
        "object": o.object,
        "id": o.id,
        "type": state.and_then(|s| s.kind.as_deref()).map(short),
        "name": state.and_then(|s| s.name.as_deref()).map(short),
        "source": state.and_then(|s| s.ends.as_ref()).map(|e| short(&e.0)),
        "target": state.and_then(|s| s.ends.as_ref()).map(|e| short(&e.1)),
        "view": state.and_then(|s| s.view.as_deref()).map(short),
        "fields": first(&o.fields, 8, field),
    }))
}

impl Tool for Diff {
    fn run(self, session: &mut Session, _client: &str) -> Result<Value, ToolError> {
        let cursor = Cursor::read(self.cursor.as_deref(), session.version)?;
        let mut c = match (self.compare, &self.proposal) {
            (Since::Proposal, Some(handle)) => {
                let (_, after) = session.proposed(handle)?;
                compare(session.editor.model(), &after, true)
            }
            (Since::Proposal, None) => return Err(ToolError::new("Give the handle of the proposal, too.")),
            (_, Some(_)) => return Err(ToolError::new("A proposal goes with compare = proposal.")),
            (Since::SessionStart, None) => compare(&session.at_start()?, session.editor.model(), true),
            (Since::Base, None) => {
                let base = session.base.as_ref().ok_or_else(|| ToolError::new("This server was started without a base file (--base)."))?;
                compare(base, session.editor.model(), true)
            }
        };
        if !self.layout {
            only_meaning(&mut c);
        }
        Ok(with(cursor.page("changes", &c.changes, limit(self.limit, 25, 100), change_entry), json!({ "summary": summary(&c.counts) })))
    }
}
