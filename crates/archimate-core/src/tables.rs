//! The model as tables, for CSV and Excel exports: Archi's three CSV tables (elements, relations,
//! properties) plus views, view objects, view connections and folders, with a chosen scope
//! (whole model, folders, views, single concepts) and chosen columns.
//!
//! Archi's own CSV export is these three tables with their first (Archi) columns over the whole
//! model (`csv::export_csv`), checked byte for byte against Archi. The other tables and columns
//! are Beam's own (knowledge/archi-internals/csv-format.md §"Beam's table export").

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Write};

use serde::{Deserialize, Serialize};

use crate::csv::ACCESS_TYPES;
use crate::model::*;

/// One table cell. Numbers stay numbers in Excel.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Cell {
    Text(String),
    Number(i64),
    Decimal(f64),
}

impl Cell {
    pub fn as_text(&self) -> String {
        match self {
            Cell::Text(s) => s.clone(),
            Cell::Number(n) => n.to_string(),
            Cell::Decimal(n) => n.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub name: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

/// A table Beam can export and its columns, in default order.
#[derive(Debug, Clone, Serialize)]
pub struct TableInfo {
    pub name: &'static str,
    pub columns: &'static [&'static str],
    /// The first `archi` columns are Archi's CSV columns (0: not an Archi table).
    pub archi: usize,
}

pub const TABLES: &[TableInfo] = &[
    TableInfo { name: "elements", columns: &["ID", "Type", "Name", "Documentation", "Specialization", "Folder", "Views"], archi: 5 },
    TableInfo {
        name: "relations",
        columns: &[
            "ID",
            "Type",
            "Name",
            "Documentation",
            "Source",
            "Target",
            "Specialization",
            "Source Name",
            "Source Type",
            "Target Name",
            "Target Type",
            "Access Type",
            "Directed",
            "Strength",
            "Folder",
            "Views",
        ],
        archi: 7,
    },
    TableInfo { name: "properties", columns: &["ID", "Key", "Value", "Owner Type", "Owner Name"], archi: 3 },
    TableInfo { name: "views", columns: &["ID", "Type", "Name", "Documentation", "Viewpoint", "Folder"], archi: 0 },
    TableInfo {
        name: "view_objects",
        columns: &["View", "ID", "Type", "Name", "Element", "Element Type", "Referenced View", "Parent", "X", "Y", "Width", "Height"],
        archi: 0,
    },
    TableInfo { name: "view_connections", columns: &["View", "ID", "Type", "Name", "Relationship", "Relationship Type", "Source", "Target"], archi: 0 },
    TableInfo { name: "folders", columns: &["ID", "Name", "Type", "Parent", "Path", "Documentation"], archi: 0 },
];

/// Which table to write, with which columns (`None`: all, in default order) and header texts
/// (column → header; default: the column name).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct TableSpec {
    pub table: String,
    pub columns: Option<Vec<String>>,
    pub headers: HashMap<String, String>,
}

impl TableSpec {
    pub fn new(table: &str, columns: &[&str]) -> Self {
        TableSpec { table: table.to_string(), columns: Some(columns.iter().map(|c| c.to_string()).collect()), headers: HashMap::new() }
    }
}

/// Archi's CSV export: the three tables with Archi's columns.
pub fn archi_specs() -> Vec<TableSpec> {
    TABLES.iter().filter(|t| t.archi > 0).map(|t| TableSpec::new(t.name, &t.columns[..t.archi])).collect()
}

/// What to export: `items` are folder, element, relationship and view ids (empty: the whole
/// model). A folder brings everything in it; a view brings the concepts it shows. `related` adds
/// the relationships between exported concepts.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Scope {
    pub items: Vec<String>,
    pub related: bool,
}

/// Build the requested tables, in the requested order.
pub fn build(model: &Model, scope: &Scope, specs: &[TableSpec]) -> Result<Vec<Table>, String> {
    let wanted: HashSet<&str> = specs.iter().map(|s| s.table.as_str()).collect();
    let b = Builder::new(model, scope, &wanted, &wanted);
    specs
        .iter()
        .map(|spec| {
            let info = TABLES.iter().find(|t| t.name == spec.table).ok_or_else(|| format!("Unknown table: {}", spec.table))?;
            let columns: Vec<usize> = match &spec.columns {
                None => (0..info.columns.len()).collect(),
                Some(cols) => cols
                    .iter()
                    .map(|c| info.columns.iter().position(|k| k == c).ok_or_else(|| format!("Unknown column in {}: {c}", spec.table)))
                    .collect::<Result<_, _>>()?,
            };
            let rows = b.rows(info.name);
            Ok(Table {
                name: info.name.to_string(),
                headers: columns.iter().map(|&i| spec.headers.get(info.columns[i]).cloned().unwrap_or_else(|| info.columns[i].to_string())).collect(),
                rows: rows.into_iter().map(|row| columns.iter().map(|&i| row[i].clone()).collect()).collect(),
            })
        })
        .collect()
}

/// One table of the whole model for the SQL engine (story 28), which reads it without parsing: for
/// each cell its length in bytes (u32, little endian), then its text in UTF-8, row by row. An empty
/// cell has length 0. The rows are those of an export of all tables, so `properties` has the
/// properties of views and folders.
pub fn packed(model: &Model, table: &str) -> Result<Vec<u8>, String> {
    let info = TABLES.iter().find(|t| t.name == table).ok_or_else(|| format!("Unknown table: {table}"))?;
    let b = Builder::new(model, &Scope::default(), &TABLES.iter().map(|t| t.name).collect(), &HashSet::from([info.name]));
    let mut out = Vec::new();
    for cell in b.rows(info.name).iter().flatten() {
        let number;
        let text = match cell {
            Cell::Text(s) => s,
            _ => {
                number = cell.as_text();
                &number
            }
        };
        out.extend((text.len() as u32).to_le_bytes());
        out.extend(text.as_bytes());
    }
    Ok(out)
}

/// Files in one ZIP (deflated, fixed timestamps).
pub fn zip_files(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in files {
        zip.start_file(name.as_str(), opts).expect("zip in memory");
        zip.write_all(data).expect("zip in memory");
    }
    zip.finish().expect("zip in memory").into_inner()
}

/// Top-level folders written to elements.csv, in this order (Archi's `writeModelAndElements`).
const ELEMENT_FOLDERS: [&str; 7] = ["strategy", "business", "application", "technology", "motivation", "implementation_migration", "other"];

fn attr<'a>(c: &'a Common, key: &str) -> Option<&'a str> {
    c.extra_attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn text(s: impl Into<String>) -> Cell {
    Cell::Text(s.into())
}

fn opt(s: Option<&str>) -> Cell {
    text(s.unwrap_or(""))
}

/// A concept as the exporter sees it.
struct Concept<'a> {
    common: &'a Common,
    kind: &'a str,
    /// Relationships only.
    ends: Option<(&'a str, &'a str)>,
}

/// Java `String.trim()`: strips chars ≤ U+0020 at both ends.
fn java_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

/// `CSVExporter.sort`: same class → lower-cased trimmed name; else lower-cased class name. Stable.
/// Java compares UTF-16 code units.
fn sort_concepts(list: &mut [Concept]) {
    let key = |s: &str| s.to_lowercase().encode_utf16().collect::<Vec<u16>>();
    list.sort_by_cached_key(|c| (key(c.kind), key(java_trim(c.common.name.as_deref().unwrap_or("")))));
}

/// `getConcepts`: the folder's own concepts, then each sub-folder depth-first.
fn collect<'a>(f: &'a Folder, out: &mut Vec<Concept<'a>>) {
    for item in &f.items {
        match item {
            Item::Element(e) => out.push(Concept { common: &e.common, kind: &e.kind, ends: None }),
            Item::Relationship(r) => out.push(Concept { common: &r.common, kind: &r.kind, ends: Some((&r.source, &r.target)) }),
            _ => {}
        }
    }
    for sub in &f.folders {
        collect(sub, out);
    }
}

/// Name of the primary (first) specialization: `profiles` IDREFs → the model's `<profile>` children.
pub(crate) fn specialization(model: &Model, c: &Common) -> String {
    let Some(first) = attr(c, "profiles").and_then(|v| v.split_whitespace().next()) else {
        return String::new();
    };
    model.common.extra_children.iter().find(|n| n.name == "profile" && n.attr("id") == Some(first)).and_then(|n| n.attr("name")).unwrap_or("").to_string()
}

/// Sketch and canvas views are kept as raw XML nodes.
fn other_view(n: &crate::xml::Node) -> Option<(&str, &str, &str)> {
    let kind = n.attr("xsi:type")?.trim_start_matches("archimate:").trim_start_matches("canvas:");
    Some((n.attr("id")?, kind, n.attr("name").unwrap_or("")))
}

/// What is exported (`None` = everything).
struct Selected {
    concepts: HashSet<String>,
    views: HashSet<String>,
    folders: HashSet<String>,
}

struct Builder<'a> {
    model: &'a Model,
    selected: Option<Selected>,
    /// Folder path of every folder (its own path) and of every item (its folder's path).
    paths: HashMap<&'a str, String>,
    /// Parent folder of every folder (not top-level ones) and every item.
    parents: HashMap<&'a str, &'a str>,
    /// Concept id → number of views showing it.
    view_counts: HashMap<&'a str, i64>,
    names: HashMap<&'a str, (&'a str, &'a str)>,
    with_views: bool,
    with_folders: bool,
}

impl<'a> Builder<'a> {
    /// `wanted`: the tables of the export; `now`: those whose rows this builder makes.
    fn new(model: &'a Model, scope: &Scope, wanted: &HashSet<&str>, now: &HashSet<&str>) -> Self {
        let mut b = Builder {
            model,
            selected: None,
            paths: HashMap::new(),
            parents: HashMap::new(),
            view_counts: HashMap::new(),
            names: HashMap::new(),
            with_views: wanted.contains("views"),
            with_folders: wanted.contains("folders"),
        };
        fn walk<'a>(f: &'a Folder, parent: Option<&'a str>, prefix: &str, b: &mut Builder<'a>) {
            let path =
                if prefix.is_empty() { f.common.name.clone().unwrap_or_default() } else { format!("{prefix}/{}", f.common.name.as_deref().unwrap_or("")) };
            if let Some(p) = parent {
                b.parents.insert(&f.common.id, p);
            }
            for item in &f.items {
                let id = match item {
                    Item::Element(e) => &e.common.id,
                    Item::Relationship(r) => &r.common.id,
                    Item::Diagram(d) => &d.common.id,
                    Item::Other(n) => match n.attr("id") {
                        Some(id) => id,
                        None => continue,
                    },
                };
                b.paths.insert(id, path.clone());
                b.parents.insert(id, &f.common.id);
            }
            for sub in &f.folders {
                walk(sub, Some(&f.common.id), &path, b);
            }
            b.paths.insert(&f.common.id, path);
        }
        // Only what the tables need; a scope needs everything.
        let needed = |tables: &[&str]| !scope.items.is_empty() || tables.iter().any(|t| now.contains(t));
        if needed(&["elements", "relations", "views", "folders"]) {
            for f in &model.folders {
                walk(f, None, "", &mut b);
            }
        }
        if needed(&["elements", "relations", "view_objects", "view_connections"]) {
            for e in model.elements() {
                b.names.insert(&e.common.id, (e.common.name.as_deref().unwrap_or(""), &e.kind));
            }
            for r in model.relationships() {
                b.names.insert(&r.common.id, (r.common.name.as_deref().unwrap_or(""), &r.kind));
            }
        }
        if needed(&["elements", "relations"]) {
            for d in model.diagrams() {
                let mut shown = HashSet::new();
                view_concepts(d, &mut shown);
                for id in shown {
                    if let Some((id, _)) = b.names.get_key_value(id.as_str()) {
                        *b.view_counts.entry(id).or_default() += 1;
                    }
                }
            }
        }
        if !scope.items.is_empty() {
            b.selected = Some(b.select(scope));
        }
        b
    }

    fn select(&self, scope: &Scope) -> Selected {
        let mut s = Selected { concepts: HashSet::new(), views: HashSet::new(), folders: HashSet::new() };
        let folders = self.model.all_folders();
        let diagrams: HashMap<&str, &Diagram> = self.model.diagrams().map(|d| (d.common.id.as_str(), d)).collect();
        fn add_folder(f: &Folder, s: &mut Selected, diagrams: &HashMap<&str, &Diagram>) {
            s.folders.insert(f.common.id.clone());
            for item in &f.items {
                match item {
                    Item::Element(e) => {
                        s.concepts.insert(e.common.id.clone());
                    }
                    Item::Relationship(r) => {
                        s.concepts.insert(r.common.id.clone());
                    }
                    Item::Diagram(d) => add_view(diagrams[d.common.id.as_str()], s),
                    Item::Other(n) => {
                        if let Some((id, _, _)) = other_view(n) {
                            s.views.insert(id.to_string());
                        }
                    }
                }
            }
            for sub in &f.folders {
                add_folder(sub, s, diagrams);
            }
        }
        fn add_view(d: &Diagram, s: &mut Selected) {
            s.views.insert(d.common.id.clone());
            view_concepts(d, &mut s.concepts);
        }
        for id in &scope.items {
            if let Some(f) = folders.iter().find(|f| &f.common.id == id) {
                add_folder(f, &mut s, &diagrams);
            } else if let Some(d) = diagrams.get(id.as_str()) {
                add_view(d, &mut s);
            } else if self.names.contains_key(id.as_str()) {
                s.concepts.insert(id.clone());
            } else if self.paths.contains_key(id.as_str()) {
                s.views.insert(id.clone()); // a sketch or canvas view
            }
        }
        if scope.related {
            // Relationships between exported concepts, also those ending on added relationships.
            loop {
                let added: Vec<String> = self
                    .model
                    .relationships()
                    .filter(|r| !s.concepts.contains(&r.common.id) && s.concepts.contains(&r.source) && s.concepts.contains(&r.target))
                    .map(|r| r.common.id.clone())
                    .collect();
                if added.is_empty() {
                    break;
                }
                s.concepts.extend(added);
            }
        }
        // The folders holding exported things, up to the top.
        let mut up: Vec<String> = s.concepts.iter().chain(&s.views).chain(&s.folders).cloned().collect();
        while let Some(id) = up.pop() {
            if let Some(p) = self.parents.get(id.as_str()) {
                if s.folders.insert(p.to_string()) {
                    up.push(p.to_string());
                }
            }
        }
        s
    }

    fn has_concept(&self, id: &str) -> bool {
        self.selected.as_ref().is_none_or(|s| s.concepts.contains(id))
    }
    fn has_view(&self, id: &str) -> bool {
        self.selected.as_ref().is_none_or(|s| s.views.contains(id))
    }
    fn has_folder(&self, id: &str) -> bool {
        self.selected.as_ref().is_none_or(|s| s.folders.contains(id))
    }

    fn path(&self, id: &str) -> Cell {
        text(self.paths.get(id).cloned().unwrap_or_default())
    }

    fn rows(&self, table: &str) -> Vec<Vec<Cell>> {
        match table {
            "elements" => self.elements(),
            "relations" => self.relations(),
            "properties" => self.properties(),
            "views" => self.views(),
            "view_objects" => self.view_objects(),
            "view_connections" => self.view_connections(),
            "folders" => self.folders(),
            _ => Vec::new(),
        }
    }

    /// Archi: the model row (whole model only), then the 7 element folders, each sorted.
    fn elements(&self) -> Vec<Vec<Cell>> {
        let m = self.model;
        let mut rows = Vec::new();
        if self.selected.is_none() {
            rows.push(vec![text(&m.common.id), text("ArchimateModel"), opt(m.common.name.as_deref()), opt(m.purpose.as_deref()), text(""), text(""), text("")]);
        }
        for kind in ELEMENT_FOLDERS {
            let Some(folder) = m.folders.iter().find(|f| f.kind.as_deref() == Some(kind)) else { continue };
            let mut concepts = Vec::new();
            collect(folder, &mut concepts);
            concepts.retain(|c| c.ends.is_none() && self.has_concept(&c.common.id));
            sort_concepts(&mut concepts);
            for c in concepts {
                let id = c.common.id.as_str();
                rows.push(vec![
                    text(id),
                    text(c.kind),
                    opt(c.common.name.as_deref()),
                    opt(c.common.documentation.as_deref()),
                    text(specialization(m, c.common)),
                    self.path(id),
                    Cell::Number(self.view_counts.get(id).copied().unwrap_or(0)),
                ]);
            }
        }
        rows
    }

    /// Archi: the relations folder only, sorted.
    fn relations(&self) -> Vec<Vec<Cell>> {
        let m = self.model;
        let Some(folder) = m.folders.iter().find(|f| f.kind.as_deref() == Some("relations")) else { return Vec::new() };
        let mut concepts = Vec::new();
        collect(folder, &mut concepts);
        concepts.retain(|c| c.ends.is_some() && self.has_concept(&c.common.id));
        sort_concepts(&mut concepts);
        concepts
            .into_iter()
            .map(|c| {
                let (s, t) = c.ends.unwrap();
                let id = c.common.id.as_str();
                let (sn, sk) = self.names.get(s).copied().unwrap_or(("", ""));
                let (tn, tk) = self.names.get(t).copied().unwrap_or(("", ""));
                let (access, directed, strength) = special(c.kind, c.common);
                vec![
                    text(id),
                    text(c.kind),
                    opt(c.common.name.as_deref()),
                    opt(c.common.documentation.as_deref()),
                    text(s),
                    text(t),
                    text(specialization(m, c.common)),
                    text(sn),
                    text(sk),
                    text(tn),
                    text(tk),
                    text(access),
                    text(directed),
                    text(strength),
                    self.path(id),
                    Cell::Number(self.view_counts.get(id).copied().unwrap_or(0)),
                ]
            })
            .collect()
    }

    /// Archi's `eAllContents` order: per folder its sub-folders (recursively) first, then its
    /// concepts, each followed by its special rows. Folders and views only when those tables are
    /// exported too (Archi has neither).
    fn properties(&self) -> Vec<Vec<Cell>> {
        let m = self.model;
        let mut rows = Vec::new();
        let props = |id: &str, c: &Common, kind: &str, rows: &mut Vec<Vec<Cell>>| {
            for p in &c.properties {
                rows.push(vec![text(id), opt(p.key.as_deref()), opt(p.value.as_deref()), text(kind), opt(c.name.as_deref())]);
            }
        };
        if self.selected.is_none() {
            props(&m.common.id, &m.common, "ArchimateModel", &mut rows);
        }
        type Props<'p> = dyn Fn(&str, &Common, &str, &mut Vec<Vec<Cell>>) + 'p;
        fn walk<'a>(b: &Builder<'a>, f: &'a Folder, rows: &mut Vec<Vec<Cell>>, props: &Props) {
            if b.with_folders && b.has_folder(&f.common.id) {
                props(&f.common.id, &f.common, "Folder", rows);
            }
            for sub in &f.folders {
                walk(b, sub, rows, props);
            }
            for item in &f.items {
                let (c, kind) = match item {
                    Item::Element(e) => (&e.common, e.kind.as_str()),
                    Item::Relationship(r) => (&r.common, r.kind.as_str()),
                    Item::Diagram(d) => {
                        if b.with_views && b.has_view(&d.common.id) {
                            props(&d.common.id, &d.common, "ArchimateDiagramModel", rows);
                        }
                        continue;
                    }
                    Item::Other(_) => continue,
                };
                if !b.has_concept(&c.id) {
                    continue;
                }
                props(&c.id, c, kind, rows);
                let row = |key: &str, value: &str| vec![text(&c.id), text(key), text(value), text(kind), opt(c.name.as_deref())];
                match kind {
                    "InfluenceRelationship" => {
                        if let Some(s) = attr(c, "strength").filter(|s| !s.is_empty()) {
                            rows.push(row("Influence_Strength", s));
                        }
                    }
                    "AccessRelationship" => rows.push(row("Access_Type", special(kind, c).0)),
                    "AssociationRelationship" => rows.push(row("Directed", special(kind, c).1)),
                    "Junction" => {
                        let or = attr(c, "type").is_some_and(|t| !t.is_empty());
                        rows.push(row("Junction_Type", if or { "Or" } else { "And" }));
                    }
                    _ => {}
                }
            }
        }
        for f in &m.folders {
            walk(self, f, &mut rows, &props);
        }
        rows
    }

    /// Views in tree order (sub-folders first), sketch and canvas views included.
    fn views(&self) -> Vec<Vec<Cell>> {
        let mut rows = Vec::new();
        fn walk(b: &Builder, f: &Folder, rows: &mut Vec<Vec<Cell>>) {
            for sub in &f.folders {
                walk(b, sub, rows);
            }
            for item in &f.items {
                let row = match item {
                    Item::Diagram(d) => vec![
                        text(&d.common.id),
                        text("ArchimateDiagramModel"),
                        opt(d.common.name.as_deref()),
                        opt(d.common.documentation.as_deref()),
                        opt(d.viewpoint.as_deref()),
                        b.path(&d.common.id),
                    ],
                    Item::Other(n) => match other_view(n) {
                        Some((id, kind, name)) => {
                            let doc = n.children.iter().find(|c| c.name == "documentation").map(|c| c.text.as_str());
                            vec![text(id), text(kind), text(name), opt(doc), text(""), b.path(id)]
                        }
                        None => continue,
                    },
                    _ => continue,
                };
                if let Cell::Text(id) = &row[0] {
                    if b.has_view(id) {
                        rows.push(row);
                    }
                }
            }
        }
        for f in &self.model.folders {
            walk(self, f, &mut rows);
        }
        rows
    }

    fn exported_diagrams(&self) -> Vec<&'a Diagram> {
        let mut out = Vec::new();
        fn walk<'a>(f: &'a Folder, out: &mut Vec<&'a Diagram>) {
            for sub in &f.folders {
                walk(sub, out);
            }
            for item in &f.items {
                if let Item::Diagram(d) = item {
                    out.push(d);
                }
            }
        }
        for f in &self.model.folders {
            walk(f, &mut out);
        }
        out.retain(|d| self.has_view(&d.common.id));
        out
    }

    /// Every figure of the exported views, parents before children, with absolute bounds
    /// (default size for `-1`, as drawn).
    fn view_objects(&self) -> Vec<Vec<Cell>> {
        let mut rows = Vec::new();
        fn walk(b: &Builder, view: &str, objs: &[DiagramObject], parent: Option<&str>, origin: (i32, i32), rows: &mut Vec<Vec<Cell>>) {
            for o in objs {
                let bounds = o.bounds.unwrap_or_default();
                let (dw, dh) = DEFAULT_FIGURE_SIZE;
                let (x, y) = (origin.0 + bounds.x, origin.1 + bounds.y);
                let element = o.archimate_element.as_deref();
                let (element_name, element_kind) = element.and_then(|id| b.names.get(id).copied()).unwrap_or(("", ""));
                let name = o
                    .common
                    .name
                    .clone()
                    .or_else(|| element.map(|_| element_name.to_string()))
                    .or_else(|| o.common.extra_children.iter().find(|c| c.name == "content").map(|c| c.text.clone()))
                    .unwrap_or_default();
                rows.push(vec![
                    text(view),
                    text(&o.common.id),
                    text(&o.kind),
                    text(name),
                    opt(element),
                    text(element_kind),
                    opt(if o.kind == "DiagramModelReference" { attr(&o.common, "model") } else { None }),
                    opt(parent),
                    Cell::Number(x as i64),
                    Cell::Number(y as i64),
                    Cell::Number(if bounds.width < 0 { dw } else { bounds.width } as i64),
                    Cell::Number(if bounds.height < 0 { dh } else { bounds.height } as i64),
                ]);
                walk(b, view, &o.children, Some(&o.common.id), (x, y), rows);
            }
        }
        for d in self.exported_diagrams() {
            walk(self, &d.common.id, &d.children, None, (0, 0), &mut rows);
        }
        rows
    }

    /// Every connection of the exported views, in the order of their source figures.
    fn view_connections(&self) -> Vec<Vec<Cell>> {
        let mut rows = Vec::new();
        for d in self.exported_diagrams() {
            crate::edit::walk_objects(&d.children, &mut |o| {
                for c in &o.source_connections {
                    let rel = c.archimate_relationship.as_deref();
                    let (rel_name, rel_kind) = rel.and_then(|id| self.names.get(id).copied()).unwrap_or(("", ""));
                    let name = c.common.name.as_deref().or(rel.map(|_| rel_name)).unwrap_or("");
                    rows.push(vec![
                        text(&d.common.id),
                        text(&c.common.id),
                        text(&c.kind),
                        text(name),
                        opt(rel),
                        text(rel_kind),
                        text(&c.source),
                        text(&c.target),
                    ]);
                }
            });
        }
        rows
    }

    fn folders(&self) -> Vec<Vec<Cell>> {
        self.model
            .all_folders()
            .into_iter()
            .filter(|f| self.has_folder(&f.common.id))
            .map(|f| {
                let id = f.common.id.as_str();
                vec![
                    text(id),
                    opt(f.common.name.as_deref()),
                    opt(f.kind.as_deref()),
                    text(self.parents.get(id).copied().unwrap_or("")),
                    self.path(id),
                    opt(f.common.documentation.as_deref()),
                ]
            })
            .collect()
    }
}

/// Access type name, directed flag and influence strength, each empty when not that relationship.
fn special<'c>(kind: &str, c: &'c Common) -> (&'static str, &'static str, &'c str) {
    match kind {
        "AccessRelationship" => {
            let t: usize = attr(c, "accessType").and_then(|v| v.parse().ok()).unwrap_or(0);
            (ACCESS_TYPES.get(t).copied().unwrap_or("Write"), "", "")
        }
        "AssociationRelationship" => ("", if attr(c, "directed") == Some("true") { "true" } else { "false" }, ""),
        "InfluenceRelationship" => ("", "", attr(c, "strength").unwrap_or("")),
        _ => ("", "", ""),
    }
}

/// The elements and relationships a view shows.
fn view_concepts(d: &Diagram, out: &mut HashSet<String>) {
    crate::edit::walk_objects(&d.children, &mut |o| {
        if let Some(e) = &o.archimate_element {
            out.insert(e.clone());
        }
        for c in &o.source_connections {
            if let Some(r) = &c.archimate_relationship {
                out.insert(r.clone());
            }
        }
    });
}
