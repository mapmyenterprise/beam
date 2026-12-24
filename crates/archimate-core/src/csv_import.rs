//! Archi's CSV import (`CSVImporter`): rows are applied to a copy of the model, which is then
//! merged into the model with the model importer (`updateAll`), so the whole import is one undo
//! step and all or nothing. Specification: knowledge/archi-internals/csv-format.md §4. Oracle:
//! tests/fixtures/exchange/csv-import-*.archimate.

use std::collections::{HashMap, HashSet};

use crate::compare::{ComparedField, ComparedKind};
use crate::csv::{ACCESS_TYPES, ELEMENT_HEADER, PROPERTY_HEADER, RELATION_HEADER};
use crate::edit::IdGen;
use crate::import_review::matching::{candidates, match_up, Candidate};
use crate::import_review::{ConflictKind, ConflictOutcome, ImportConflict, ObjectName, Prepared, ReviewError, ReviewOptions};
use crate::importer::{import_model, item_common_mut, item_kind, ImportError, ImportOptions, Status};
use crate::model::*;

/// An import error, with Archi's message text (`CSVImporter` messages.properties).
#[derive(Debug, Clone, PartialEq, thiserror::Error, serde::Serialize)]
#[error("{0}")]
pub struct CsvError(pub String);

impl From<ImportError> for CsvError {
    fn from(e: ImportError) -> Self {
        CsvError(e.to_string())
    }
}

/// A shared model did not take the result: the error as JSON, as it reaches the UI for a command.
impl From<crate::edit::EditError> for CsvError {
    fn from(e: crate::edit::EditError) -> Self {
        CsvError(serde_json::to_string(&e).unwrap_or_else(|_| e.to_string()))
    }
}

/// The files of one CSV set (any may be missing), already decoded as UTF-8.
#[derive(Debug, Clone, Default)]
pub struct CsvFiles {
    pub elements: Option<String>,
    pub relations: Option<String>,
    pub properties: Option<String>,
}

enum ParseError {
    /// commons-csv "Invalid character between encapsulated token and delimiter": try the next delimiter.
    BetweenTokenAndDelimiter,
    Other(String),
}

/// One file parsed like Archi's `getRecords`: BOM stripped, `#` comment lines and empty lines
/// skipped, quotes with `""` escapes, CR / LF / CRLF end a record. The delimiter is found by
/// trying `,`, then `;`, then TAB.
pub(crate) fn records(text: &str) -> Result<Vec<Vec<String>>, CsvError> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut last = String::new();
    for delimiter in [',', ';', '\t'] {
        match parse(text, delimiter) {
            Ok(r) => return Ok(r),
            Err(ParseError::BetweenTokenAndDelimiter) => last = "Invalid character between encapsulated token and delimiter".into(),
            Err(ParseError::Other(m)) => return Err(CsvError(m)),
        }
    }
    Err(CsvError(last))
}

fn parse(text: &str, delimiter: char) -> Result<Vec<Vec<String>>, ParseError> {
    let chars: Vec<char> = text.chars().collect();
    let eol = |c: char| c == '\r' || c == '\n';
    let mut i = 0;
    let mut out = Vec::new();
    while i < chars.len() {
        // At the start of a record: skip empty lines and comment lines.
        if eol(chars[i]) {
            i += 1;
            continue;
        }
        if chars[i] == '#' {
            while i < chars.len() && !eol(chars[i]) {
                i += 1;
            }
            continue;
        }
        let mut record = Vec::new();
        loop {
            let mut field = String::new();
            if chars.get(i) == Some(&'"') {
                i += 1;
                loop {
                    match chars.get(i) {
                        None => return Err(ParseError::Other("EOF reached before encapsulated token finished".into())),
                        Some('"') if chars.get(i + 1) == Some(&'"') => {
                            field.push('"');
                            i += 2;
                        }
                        Some('"') => {
                            i += 1;
                            break;
                        }
                        Some(c) => {
                            field.push(*c);
                            i += 1;
                        }
                    }
                }
                // Only whitespace may follow the closing quote.
                while i < chars.len() && chars[i] != delimiter && !eol(chars[i]) {
                    if !chars[i].is_whitespace() {
                        return Err(ParseError::BetweenTokenAndDelimiter);
                    }
                    i += 1;
                }
            } else {
                while i < chars.len() && chars[i] != delimiter && !eol(chars[i]) {
                    field.push(chars[i]);
                    i += 1;
                }
            }
            record.push(field);
            if chars.get(i) == Some(&delimiter) {
                i += 1;
                continue;
            }
            if chars.get(i) == Some(&'\r') && chars.get(i + 1) == Some(&'\n') {
                i += 2;
            } else if i < chars.len() {
                i += 1;
            }
            break;
        }
        out.push(record);
    }
    Ok(out)
}

/// `isHeaderRecord`: each present field matches the expected header, case-insensitively.
fn is_header(record: &[String], header: &[&str]) -> bool {
    record.len() <= header.len() && record.iter().zip(header).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

fn check_id(id: &str) -> Result<(), CsvError> {
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
        Ok(())
    } else {
        Err(CsvError(format!("Invalid character found in ID: {id}")))
    }
}

/// `normalise` on import: CR, LF, CRLF and TAB become one space each.
fn flatten(s: &str) -> String {
    s.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ")
}

/// EMF writes an empty String feature as unset.
fn opt(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn record_text(n: usize, r: &[String]) -> String {
    format!("CSVRecord [comment='null', recordNumber={n}, values=[{}]]", r.join(", "))
}

/// Where a folder or concept of the copy is: its folder, and its place there (`None`: the folder
/// itself). Concepts are only added at the end of a folder, so places stay right.
#[derive(Clone, Copy)]
struct Spot {
    folder: u32,
    item: Option<u32>,
}

/// The copy's folders and concepts by id. A re-ended relationship exists twice in the copy;
/// `objectLookup` then points at the newer object.
#[derive(Default)]
struct Places {
    /// Indices from the model down to each folder.
    paths: Vec<Vec<usize>>,
    by_id: HashMap<String, Spot>,
    /// Top-level folders by type.
    tops: HashMap<String, u32>,
    /// Ids of specializations by concept type and lower-case name.
    profiles: HashMap<(String, String), String>,
}

impl Places {
    fn of(model: &Model) -> Self {
        fn walk(folders: &[Folder], path: &[usize], out: &mut Places) {
            for (i, f) in folders.iter().enumerate() {
                let folder = out.paths.len() as u32;
                let path = [path, &[i]].concat();
                if let (Some(kind), 1) = (&f.kind, path.len()) {
                    out.tops.entry(kind.clone()).or_insert(folder);
                }
                out.paths.push(path.clone());
                out.by_id.entry(f.common.id.clone()).or_insert(Spot { folder, item: None });
                for (at, item) in f.items.iter().enumerate() {
                    if let Item::Element(_) | Item::Relationship(_) = item {
                        out.by_id.insert(item.id().unwrap_or_default().to_string(), Spot { folder, item: Some(at as u32) });
                    }
                }
                walk(&f.folders, &path, out);
            }
        }
        let mut out = Places::default();
        walk(&model.folders, &[], &mut out);
        for n in model.common.extra_children.iter().filter(|n| n.name == "profile") {
            let (kind, name) = (n.attr("conceptType").unwrap_or_default(), n.attr("name").unwrap_or_default());
            out.profiles.entry((kind.to_string(), name.to_lowercase())).or_insert_with(|| n.attr("id").unwrap_or_default().to_string());
        }
        out
    }
}

/// What an import with a review leaves out and tells, instead of ending with Archi's error.
#[derive(Default)]
struct Lenient {
    conflicts: Vec<ImportConflict>,
    /// Ids of rows that were left out; what refers to them is, too.
    blocked: HashSet<String>,
    /// Ids that stand for something else in the model: views, what is on them, the model itself.
    taken: HashSet<String>,
}

struct CsvImport<'a> {
    model: Model,
    places: Places,
    ids: &'a mut IdGen,
    lenient: Option<Lenient>,
    /// Ids of model rows in elements.csv: properties.csv may address the model by them.
    model_aliases: Vec<String>,
}

fn row_conflict(kind: ConflictKind, object: ComparedKind, id: &str, object_type: &str, name: &str) -> ImportConflict {
    ImportConflict { name: opt(&flatten(name)), object_type: opt(object_type), ..ImportConflict::new(kind, ConflictOutcome::LeftOut, object, id) }
}

impl<'a> CsvImport<'a> {
    /// `copyModel`: views are removed from the copy, so the import never touches them.
    fn new(target: &Model, ids: &'a mut IdGen, lenient: Option<Lenient>) -> Self {
        let bare = |f: &Folder| Folder { common: f.common.clone(), kind: f.kind.clone(), ..Default::default() };
        let is_views = |f: &Folder| f.kind.as_deref() == Some(crate::catalog::FOLDER_DIAGRAMS);
        let model = Model {
            common: target.common.clone(),
            version: target.version.clone(),
            purpose: target.purpose.clone(),
            folders: target.folders.iter().map(|f| if is_views(f) { bare(f) } else { f.clone() }).collect(),
            images: Default::default(),
        };
        CsvImport { places: Places::of(&model), model, ids, lenient, model_aliases: Vec::new() }
    }

    fn folder_mut(&mut self, folder: u32) -> &mut Folder {
        let (first, rest) = self.places.paths[folder as usize].split_first().expect("a path to a folder");
        rest.iter().fold(&mut self.model.folders[*first], |f, i| &mut f.folders[*i])
    }

    fn concept(&self, id: &str) -> Option<&Item> {
        let Spot { folder, item } = *self.places.by_id.get(id)?;
        let (first, rest) = self.places.paths[folder as usize].split_first()?;
        rest.iter().fold(&self.model.folders[*first], |f, i| &f.folders[*i]).items.get(item? as usize)
    }

    fn concept_common(&mut self, id: &str) -> &mut Common {
        let Spot { folder, item } = self.places.by_id[id];
        let item = item.expect("a concept") as usize;
        item_common_mut(&mut self.folder_mut(folder).items[item]).expect("a concept")
    }

    /// Add a concept to the top-level folder of this type.
    fn add(&mut self, kind: &str, item: Item) -> Result<(), CsvError> {
        let folder = *self.places.tops.get(kind).ok_or_else(|| CsvError(format!("model has no '{kind}' folder")))?;
        let id = item.id().unwrap_or_default().to_string();
        let items = &mut self.folder_mut(folder).items;
        items.push(item);
        let item = Some(items.len() as u32 - 1);
        self.places.by_id.insert(id, Spot { folder, item });
        Ok(())
    }

    fn id_or_new(&mut self, id: &str) -> Result<String, CsvError> {
        if id.is_empty() {
            return Ok(self.ids.next_id());
        }
        check_id(id)?;
        Ok(id.to_string())
    }

    /// Class of the object with `id` in the copy (`objectLookup`).
    fn class_of(&self, id: &str) -> Option<String> {
        if let Some(item) = self.concept(id) {
            return Some(item_kind(item).to_string());
        }
        let taken = self.lenient.as_ref().is_some_and(|l| l.taken.contains(id));
        (taken || self.places.by_id.contains_key(id)).then(|| "Folder".into())
    }

    fn is_blocked(&self, id: &str) -> bool {
        self.lenient.as_ref().is_some_and(|l| l.blocked.contains(id))
    }

    /// Leave a row out and tell why, or end the import with Archi's `error`.
    fn leave(&mut self, conflict: ImportConflict, error: String) -> Result<(), CsvError> {
        let Some(lenient) = &mut self.lenient else { return Err(CsvError(error)) };
        if lenient.blocked.insert(conflict.id.clone()) {
            lenient.conflicts.push(conflict);
        }
        Ok(())
    }

    /// Tell that several rows have the same id.
    fn repeated(&mut self, met: &mut HashSet<String>, object: ComparedKind, r: &[String]) {
        if let Some(lenient) = self.lenient.as_mut().filter(|_| !met.insert(r[0].clone())) {
            let conflict = row_conflict(ConflictKind::DuplicateMatch, object, &r[0], &r[1], &r[2]);
            let ends = if object == ComparedKind::Relationship { r[4..6].iter().map(|end| ObjectName::unnamed(end)).collect() } else { Vec::new() };
            lenient.conflicts.push(ImportConflict { outcome: ConflictOutcome::LaterWins, existing: Some(r[0].clone()), ends, ..conflict });
        }
    }

    /// `setProfileForNewConcept`: find (type + case-insensitive name) or create the profile, then
    /// append it to the concept's profiles.
    fn add_profile(&mut self, id: &str, kind: &str, name: &str) {
        if name.is_empty() {
            return;
        }
        let key = (kind.to_string(), name.to_lowercase());
        let profile = match self.places.profiles.get(&key) {
            Some(p) => p.clone(),
            None => {
                let pid = self.ids.next_id();
                let node = crate::xml::Node::new("profile").with_attr("name", Some(name)).with_attr("id", Some(&pid)).with_attr("conceptType", Some(kind));
                let children = &mut self.model.common.extra_children;
                let pos = children.iter().rposition(|n| n.name == "profile").map_or(children.len(), |i| i + 1);
                children.insert(pos, node);
                self.places.profiles.insert(key, pid.clone());
                pid
            }
        };
        let c = self.concept_common(id);
        match c.extra_attrs.iter_mut().find(|(k, _)| k == "profiles") {
            Some((_, v)) if v.split_whitespace().any(|p| p == profile) => {}
            Some((_, v)) => {
                v.push(' ');
                v.push_str(&profile);
            }
            None => c.extra_attrs.push(("profiles".into(), profile)),
        }
    }

    fn elements(&mut self, recs: &[Vec<String>]) -> Result<(), CsvError> {
        let Some(header) = recs.first() else { return Err(CsvError("No element records in file.".into())) };
        // Only the Specialization may be missing. Archi reads the others unchecked and throws.
        if !is_header(header, &ELEMENT_HEADER) || header.len() < ELEMENT_HEADER.len() - 1 {
            return Err(CsvError("Incorrect Header in Elements file".into()));
        }
        let mut met = HashSet::new();
        for (n, r) in recs.iter().enumerate().skip(1) {
            if r.len() != header.len() {
                return Err(CsvError(format!("Incorrect record size - {}", record_text(n + 1, r))));
            }
            let (id, kind, name, doc) = (&r[0], &r[1], &r[2], &r[3]);
            if kind == "ArchimateModel" {
                if !id.is_empty() {
                    self.model_aliases.push(id.clone());
                }
                self.model.common.name = opt(name);
                self.model.purpose = opt(doc);
                continue;
            }
            let id = self.id_or_new(id)?;
            let Some(t) = crate::catalog::element_type(kind) else {
                return Err(CsvError("Type should be of ArchiMate element type".into()));
            };
            self.repeated(&mut met, ComparedKind::Element, r);
            match self.class_of(&id) {
                Some(k) if k == *kind => {
                    let c = self.concept_common(&id);
                    c.name = opt(&flatten(name));
                    c.documentation = opt(doc);
                }
                Some(_) => {
                    let conflict = row_conflict(ConflictKind::DifferentType, ComparedKind::Element, &id, kind, name);
                    let error = format!("Found concept with same id but different class: {id}");
                    self.leave(ImportConflict { existing: Some(id), ..conflict }, error)?;
                    continue;
                }
                None => {
                    let e = Element {
                        common: Common { id: id.clone(), name: opt(&flatten(name)), documentation: opt(doc), ..Default::default() },
                        kind: kind.clone(),
                    };
                    self.add(t.folder, Item::Element(Box::new(e)))?;
                }
            }
            self.add_profile(&id, kind, r.get(4).map_or("", String::as_str));
        }
        Ok(())
    }

    fn relations(&mut self, recs: &[Vec<String>]) -> Result<(), CsvError> {
        // Archi calls `records.get(0)` unchecked: an empty file throws.
        let Some(header) = recs.first() else { return Err(CsvError("Index 0 out of bounds for length 0".into())) };
        if !is_header(header, &RELATION_HEADER) || header.len() < RELATION_HEADER.len() - 1 {
            return Err(CsvError("Incorrect Header in Relations file".into()));
        }
        let mut met = HashSet::new();
        // Relationships created here, in order; their ends are checked when all are known.
        let mut new: Vec<String> = Vec::new();
        let mut declared: HashSet<String> = HashSet::new();
        for (n, r) in recs.iter().enumerate().skip(1) {
            if r.len() != header.len() {
                return Err(CsvError(format!("Incorrect record size - {}", record_text(n + 1, r))));
            }
            let (id, kind, name, doc, src, tgt) = (&r[0], &r[1], &r[2], &r[3], &r[4], &r[5]);
            let id = self.id_or_new(id)?;
            if !crate::rules::RELATIONSHIPS.contains(&kind.as_str()) {
                return Err(CsvError(format!("Type should be of ArchiMate relationship type: {id}")));
            }
            if declared.contains(&id) && self.lenient.is_none() {
                return Err(CsvError(format!("Duplicate relation declared with Id: {id}")));
            }
            self.repeated(&mut met, ComparedKind::Relationship, r);
            let ends = || vec![ObjectName::unnamed(src), ObjectName::unnamed(tgt)];
            if self.class_of(&id).is_some_and(|k| k != *kind) {
                let conflict = row_conflict(ConflictKind::DifferentType, ComparedKind::Relationship, &id, kind, name);
                let error = format!("Found concept with same id but different class: {id}");
                self.leave(ImportConflict { existing: Some(id), ends: ends(), ..conflict }, error)?;
                continue;
            }
            if let Some(end) = [src, tgt].into_iter().find(|end| self.is_blocked(end)) {
                let conflict = row_conflict(ConflictKind::DanglingReference, ComparedKind::Relationship, &id, kind, name).needing(end, None);
                self.leave(ImportConflict { ends: ends(), ..conflict }, String::new())?;
                continue;
            }
            let same_ends = matches!(self.concept(&id), Some(Item::Relationship(now)) if now.source == *src && now.target == *tgt);
            if same_ends {
                let c = self.concept_common(&id);
                c.name = opt(&flatten(name));
                c.documentation = opt(doc);
            } else {
                // New, or re-ended: a new object with this id goes into the Relations folder (the
                // old one stays; the model importer lets the newer one win).
                let rel = Relationship {
                    common: Common { id: id.clone(), name: opt(&flatten(name)), documentation: opt(doc), ..Default::default() },
                    kind: kind.clone(),
                    source: src.clone(),
                    target: tgt.clone(),
                };
                self.add(crate::catalog::FOLDER_RELATIONS, Item::Relationship(Box::new(rel)))?;
                declared.insert(id.clone());
                new.push(id.clone());
            }
            self.add_profile(&id, kind, r.get(6).map_or("", String::as_str));
        }
        // With a review the importer looks at the ends.
        for id in new.iter().filter(|_| self.lenient.is_none()) {
            let Some(Item::Relationship(r)) = self.concept(id) else { continue };
            let end = |e: &str| match self.concept(e) {
                Some(item) => Ok(item_kind(item)),
                None if self.class_of(e).is_some() => Err(CsvError(format!("Type should be of ArchiMate concept type: {e}"))),
                None => Err(CsvError(format!("Could not find concept: {e}"))),
            };
            if !crate::rules::is_allowed(end(&r.source)?, end(&r.target)?, &r.kind) {
                return Err(CsvError(format!("Invalid relationship: {id}")));
            }
        }
        Ok(())
    }

    fn properties(&mut self, recs: &[Vec<String>]) -> Result<(), CsvError> {
        let mut queued: Vec<(String, Property)> = Vec::new();
        let model_id = self.model.common.id.clone();
        for (n, r) in recs.iter().enumerate() {
            if r.len() != 3 {
                // The `{0}` placeholder is not bound here in Archi.
                return Err(CsvError("Incorrect record size - {0}".into()));
            }
            if n == 0 && is_header(r, &PROPERTY_HEADER) {
                continue;
            }
            let (id, key, value) = (&r[0], flatten(&r[1]), flatten(&r[2]));
            if id.is_empty() {
                return Err(CsvError("ID not found".into()));
            }
            check_id(id)?;
            let target = if *id == model_id || self.model_aliases.contains(id) { model_id.clone() } else { id.clone() };
            if self.is_blocked(&target) {
                continue;
            }
            let kind = if target == model_id { Some("ArchimateModel".to_string()) } else { self.class_of(&target) };
            let known = target == model_id || self.places.by_id.contains_key(&target);
            let Some(kind) = kind.filter(|_| known) else {
                let conflict = ImportConflict::new(ConflictKind::DanglingReference, ConflictOutcome::LeftOut, ComparedKind::Other, id);
                let conflict = ImportConflict { field: Some(ComparedField::Property), key: opt(&key), ..conflict }.needing(id, None);
                self.leave(conflict, format!("Could not locate concept from Property id: {id}"))?;
                continue;
            };
            let common = self.common_mut(&target, &kind);
            let mut set = |k: &str, v: Option<String>| {
                common.extra_attrs.retain(|(a, _)| a != k);
                if let Some(v) = v {
                    common.extra_attrs.push((k.to_string(), v));
                }
            };
            // Special keys consume the row (defaults are not written, so they unset the attribute).
            match kind.as_str() {
                "InfluenceRelationship" if key == "Influence_Strength" => {
                    set("strength", opt(&value));
                    continue;
                }
                "AccessRelationship" if key == "Access_Type" => {
                    let t = ACCESS_TYPES.iter().position(|a| *a == value).map_or(-1, |i| i as i32);
                    set("accessType", (t != 0).then(|| t.to_string()));
                    continue;
                }
                // Archi tests `"Directed".endsWith(key)`: any suffix (even an empty key) counts.
                "AssociationRelationship" if "Directed".ends_with(key.as_str()) => {
                    set("directed", value.eq_ignore_ascii_case("true").then(|| "true".into()));
                    continue;
                }
                "Junction" if key == "Junction_Type" => {
                    set("type", (value != "And").then(|| "or".into()));
                    continue;
                }
                _ => {}
            }
            match common.properties.iter_mut().find(|p| p.key == opt(&key)) {
                // An existing key: its first entry gets the value.
                Some(p) => p.value = opt(&value),
                None => queued.push((target, Property { key: opt(&key), value: opt(&value) })),
            }
        }
        for (id, p) in queued {
            let kind = if id == model_id { "ArchimateModel".to_string() } else { self.class_of(&id).unwrap_or_default() };
            self.common_mut(&id, &kind).properties.push(p);
        }
        Ok(())
    }

    fn common_mut(&mut self, id: &str, kind: &str) -> &mut Common {
        match kind {
            "ArchimateModel" => &mut self.model.common,
            "Folder" => {
                let folder = self.places.by_id[id].folder;
                &mut self.folder_mut(folder).common
            }
            _ => self.concept_common(id),
        }
    }
}

const OPTIONS: ImportOptions = ImportOptions { update: true, update_all: true };

/// Import a CSV set into `target`. Returns the new model and the model importer's messages.
pub fn import_csv(target: &Model, files: &CsvFiles, ids: &mut IdGen) -> Result<(Model, Vec<Status>), CsvError> {
    let mut im = CsvImport::new(target, ids, None);
    if let Some(t) = &files.elements {
        im.elements(&records(t)?)?;
    }
    if let Some(t) = &files.relations {
        im.relations(&records(t)?)?;
    }
    if let Some(t) = &files.properties {
        im.properties(&records(t)?)?;
    }
    Ok(import_model(target, &im.model, OPTIONS)?)
}

// ───────────────────────── with a review ─────────────────────────

type Table = Option<Vec<Vec<String>>>;

/// The rows after the header that name a concept. A row with too few columns ends the import later.
fn rows(table: &Table, columns: usize) -> impl Iterator<Item = &Vec<String>> {
    table.iter().flatten().skip(1).filter(move |r| r.len() >= columns && r[1] != "ArchimateModel")
}

fn rows_mut(table: &mut Table, columns: usize) -> impl Iterator<Item = &mut Vec<String>> {
    table.iter_mut().flatten().skip(1).filter(move |r| r.len() >= columns && r[1] != "ArchimateModel")
}

/// The CSV set as a model to merge into `target`: the copy with the rows applied, as in
/// [`import_csv`]. The rows are matched with the objects of `target` before that and get their ids;
/// what cannot be imported is a conflict. A row without an id gets a new one.
pub(crate) fn prepare(target: &Model, files: &CsvFiles, options: &ReviewOptions, ids: &mut IdGen) -> Result<Prepared, ReviewError> {
    let read = |text: &Option<String>| text.as_deref().map(records).transpose();
    let (mut elements, mut relations, mut properties) = (read(&files.elements)?, read(&files.relations)?, read(&files.properties)?);
    for r in rows_mut(&mut elements, 4).chain(rows_mut(&mut relations, 6)) {
        if r[0].is_empty() {
            r[0] = ids.next_id();
        }
        r[2] = flatten(&r[2]);
    }
    let mut keys: HashMap<&str, String> = HashMap::new();
    for r in properties.iter().flatten().filter(|r| r.len() == 3) {
        if options.key_property.as_deref() == Some(flatten(&r[1]).as_str()) && !r[2].trim().is_empty() {
            keys.insert(&r[0], flatten(&r[2]));
        }
    }
    let mut theirs: Vec<Candidate> = Vec::new();
    for (object, r) in rows(&elements, 4).map(|r| (ComparedKind::Element, r)).chain(rows(&relations, 6).map(|r| (ComparedKind::Relationship, r))) {
        let ends = (object == ComparedKind::Relationship).then(|| (r[4].as_str(), r[5].as_str()));
        theirs.push(Candidate { id: &r[0], object, kind: &r[1], name: &r[2], key: keys.get(r[0].as_str()).map(String::as_str), ends, parent: None });
    }
    let matching = match_up(&theirs, &candidates(target, options.key_property.as_deref()), options)?;
    let refer = |id: &mut String| {
        if let Some(existing) = matching.renamed.get(id) {
            *id = existing.clone();
        }
    };
    rows_mut(&mut elements, 4).for_each(|r| refer(&mut r[0]));
    rows_mut(&mut relations, 6).for_each(|r| [0, 4, 5].into_iter().for_each(|i| refer(&mut r[i])));
    properties.iter_mut().flatten().filter(|r| r.len() == 3).for_each(|r| refer(&mut r[0]));

    let mut taken = HashSet::from([target.common.id.clone()]);
    for f in target.all_folders() {
        taken.extend(f.items.iter().filter(|i| !matches!(i, Item::Element(_) | Item::Relationship(_))).filter_map(Item::id).map(str::to_string));
    }
    for d in target.diagrams() {
        crate::edit::walk_objects(&d.children, &mut |o| {
            taken.insert(o.common.id.clone());
            taken.extend(o.source_connections.iter().map(|c| c.common.id.clone()));
        });
    }
    let mut im = CsvImport::new(target, ids, Some(Lenient { taken, ..Default::default() }));
    if let Some(rows) = &elements {
        im.elements(rows)?;
    }
    if let Some(rows) = &relations {
        im.relations(rows)?;
    }
    if let Some(rows) = &properties {
        im.properties(rows)?;
    }
    let mut out = Prepared {
        model: Some(im.model),
        options: OPTIONS,
        originals: matching.renamed.iter().map(|(imported, existing)| (existing.clone(), imported.clone())).collect(),
        matches: matching.matches,
        matched_by_id: matching.by_id,
        suggestions: matching.suggestions,
        ..Default::default()
    };
    out.conflicts = matching.conflicts;
    out.conflicts.extend(out.told(im.lenient.unwrap_or_default().conflicts));
    Ok(out)
}
