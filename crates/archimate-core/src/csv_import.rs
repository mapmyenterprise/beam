//! Archi's CSV import (`CSVImporter`): rows are applied to a copy of the model, which is then
//! merged into the model with the model importer (`updateAll`), so the whole import is one undo
//! step and all or nothing. Specification: knowledge/archi-internals/csv-format.md §4. Oracle:
//! tests/fixtures/exchange/csv-import-*.archimate.

use std::collections::HashMap;

use crate::csv::{ACCESS_TYPES, ELEMENT_HEADER, PROPERTY_HEADER, RELATION_HEADER};
use crate::edit::IdGen;
use crate::importer::{import_model, ImportError, ImportOptions, Status};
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

fn folder_mut<'m>(list: &'m mut [Folder], id: &str) -> Option<&'m mut Folder> {
    for f in list.iter_mut() {
        if f.common.id == id {
            return Some(f);
        }
        if let Some(x) = folder_mut(&mut f.folders, id) {
            return Some(x);
        }
    }
    None
}

/// The concept with `id`. A re-ended relationship exists twice in the copy; `objectLookup` then
/// points at the newer object, which is the later one in the model.
fn concept_mut<'m>(model: &'m mut Model, id: &str) -> Option<&'m mut Common> {
    fn walk<'m>(folders: &'m mut [Folder], id: &str, found: &mut Option<&'m mut Common>) {
        for f in folders.iter_mut() {
            for item in f.items.iter_mut() {
                match item {
                    Item::Element(e) if e.common.id == id => *found = Some(&mut e.common),
                    Item::Relationship(r) if r.common.id == id => *found = Some(&mut r.common),
                    _ => {}
                }
            }
            walk(&mut f.folders, id, found);
        }
    }
    let mut found = None;
    walk(&mut model.folders, id, &mut found);
    found
}

fn relationship_mut<'m>(model: &'m mut Model, id: &str) -> Option<&'m mut Relationship> {
    fn walk<'m>(folders: &'m mut [Folder], id: &str, found: &mut Option<&'m mut Relationship>) {
        for f in folders.iter_mut() {
            for item in f.items.iter_mut() {
                if let Item::Relationship(r) = item {
                    if r.common.id == id {
                        *found = Some(r);
                    }
                }
            }
            walk(&mut f.folders, id, found);
        }
    }
    let mut found = None;
    walk(&mut model.folders, id, &mut found);
    found
}

struct CsvImport<'a> {
    model: Model,
    ids: &'a mut IdGen,
    /// Ids of model rows in elements.csv: properties.csv may address the model by them.
    model_aliases: Vec<String>,
    /// Relationships created by the relations file: (id, source, target), connected afterwards.
    new_relations: Vec<(String, String, String)>,
}

impl CsvImport<'_> {
    fn top_folder_mut(&mut self, kind: &str) -> Result<&mut Folder, CsvError> {
        self.model.folders.iter_mut().find(|f| f.kind.as_deref() == Some(kind)).ok_or_else(|| CsvError(format!("model has no '{kind}' folder")))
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
        if let Some(e) = self.model.element(id) {
            return Some(e.kind.clone());
        }
        if let Some(r) = self.model.relationships().find(|r| r.common.id == id) {
            return Some(r.kind.clone());
        }
        self.model.all_folders().iter().any(|f| f.common.id == id).then(|| "Folder".into())
    }

    /// `setProfileForNewConcept`: find (type + case-insensitive name) or create the profile, then
    /// append it to the concept's profiles.
    fn add_profile(&mut self, id: &str, kind: &str, name: &str) {
        if name.is_empty() {
            return;
        }
        let lname = name.to_lowercase();
        let existing = self
            .model
            .common
            .extra_children
            .iter()
            .find(|n| n.name == "profile" && n.attr("conceptType") == Some(kind) && n.attr("name").is_some_and(|p| p.to_lowercase() == lname))
            .and_then(|n| n.attr("id").map(str::to_string));
        let profile = match existing {
            Some(p) => p,
            None => {
                let pid = self.ids.next_id();
                let node = crate::xml::Node::new("profile").with_attr("name", Some(name)).with_attr("id", Some(&pid)).with_attr("conceptType", Some(kind));
                let children = &mut self.model.common.extra_children;
                let pos = children.iter().rposition(|n| n.name == "profile").map_or(children.len(), |i| i + 1);
                children.insert(pos, node);
                pid
            }
        };
        let Some(c) = concept_mut(&mut self.model, id) else { return };
        match c.extra_attrs.iter_mut().find(|(k, _)| k == "profiles") {
            Some((_, v)) if v.split_whitespace().any(|p| p == profile) => {}
            Some((_, v)) => {
                v.push(' ');
                v.push_str(&profile);
            }
            None => c.extra_attrs.push(("profiles".into(), profile)),
        }
    }

    fn elements(&mut self, text: &str) -> Result<(), CsvError> {
        let recs = records(text)?;
        let Some(header) = recs.first() else { return Err(CsvError("No element records in file.".into())) };
        // Only the Specialization may be missing. Archi reads the others unchecked and throws.
        if !is_header(header, &ELEMENT_HEADER) || header.len() < ELEMENT_HEADER.len() - 1 {
            return Err(CsvError("Incorrect Header in Elements file".into()));
        }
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
            match self.class_of(&id) {
                Some(k) if k == *kind => {
                    let c = concept_mut(&mut self.model, &id).unwrap();
                    c.name = opt(&flatten(name));
                    c.documentation = opt(doc);
                }
                Some(_) => return Err(CsvError(format!("Found concept with same id but different class: {id}"))),
                None => {
                    let e = Element {
                        common: Common { id: id.clone(), name: opt(&flatten(name)), documentation: opt(doc), ..Default::default() },
                        kind: kind.clone(),
                    };
                    self.top_folder_mut(t.folder)?.items.push(Item::Element(Box::new(e)));
                }
            }
            self.add_profile(&id, kind, r.get(4).map_or("", String::as_str));
        }
        Ok(())
    }

    fn relations(&mut self, text: &str) -> Result<(), CsvError> {
        let recs = records(text)?;
        // Archi calls `records.get(0)` unchecked: an empty file throws.
        let Some(header) = recs.first() else { return Err(CsvError("Index 0 out of bounds for length 0".into())) };
        if !is_header(header, &RELATION_HEADER) || header.len() < RELATION_HEADER.len() - 1 {
            return Err(CsvError("Incorrect Header in Relations file".into()));
        }
        for (n, r) in recs.iter().enumerate().skip(1) {
            if r.len() != header.len() {
                return Err(CsvError(format!("Incorrect record size - {}", record_text(n + 1, r))));
            }
            let (id, kind, name, doc, src, tgt) = (&r[0], &r[1], &r[2], &r[3], &r[4], &r[5]);
            let id = self.id_or_new(id)?;
            if !crate::rules::RELATIONSHIPS.contains(&kind.as_str()) {
                return Err(CsvError(format!("Type should be of ArchiMate relationship type: {id}")));
            }
            if self.new_relations.iter().any(|(i, _, _)| *i == id) {
                return Err(CsvError(format!("Duplicate relation declared with Id: {id}")));
            }
            let existing = self.model.relationships().find(|r| r.common.id == id).map(|r| (r.kind.clone(), r.source.clone(), r.target.clone()));
            match (existing, self.class_of(&id)) {
                (Some((k, _, _)), _) if k != *kind => return Err(CsvError(format!("Found concept with same id but different class: {id}"))),
                (Some((_, s, t)), _) if s == *src && t == *tgt => {
                    let c = concept_mut(&mut self.model, &id).unwrap();
                    c.name = opt(&flatten(name));
                    c.documentation = opt(doc);
                }
                (None, Some(_)) => return Err(CsvError(format!("Found concept with same id but different class: {id}"))),
                _ => {
                    // New, or re-ended: a new object with this id goes into the Relations folder (the
                    // old one stays; the model importer lets the newer one win).
                    let rel = Relationship {
                        common: Common { id: id.clone(), name: opt(&flatten(name)), documentation: opt(doc), ..Default::default() },
                        kind: kind.clone(),
                        source: String::new(),
                        target: String::new(),
                    };
                    self.top_folder_mut(crate::catalog::FOLDER_RELATIONS)?.items.push(Item::Relationship(Box::new(rel)));
                    self.new_relations.push((id.clone(), src.clone(), tgt.clone()));
                }
            }
            self.add_profile(&id, kind, r.get(6).map_or("", String::as_str));
        }
        // Second pass: resolve and check the ends of the new relationships, then connect them.
        let kinds: HashMap<String, String> = self
            .model
            .elements()
            .map(|e| (e.common.id.clone(), e.kind.clone()))
            .chain(self.model.relationships().map(|r| (r.common.id.clone(), r.kind.clone())))
            .collect();
        for (id, src, tgt) in std::mem::take(&mut self.new_relations) {
            let end = |e: &str| match kinds.get(e) {
                Some(k) => Ok(k.clone()),
                None if self.class_of(e).is_some() => Err(CsvError(format!("Type should be of ArchiMate concept type: {e}"))),
                None => Err(CsvError(format!("Could not find concept: {e}"))),
            };
            let (sk, tk) = (end(&src)?, end(&tgt)?);
            if !crate::rules::is_allowed(&sk, &tk, &kinds[&id]) {
                return Err(CsvError(format!("Invalid relationship: {id}")));
            }
            let r = relationship_mut(&mut self.model, &id).unwrap();
            r.source = src;
            r.target = tgt;
        }
        Ok(())
    }

    fn properties(&mut self, text: &str) -> Result<(), CsvError> {
        let recs = records(text)?;
        let mut queued: Vec<(String, Property)> = Vec::new();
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
            let model_id = self.model.common.id.clone();
            let target = if *id == model_id || self.model_aliases.contains(id) { model_id.clone() } else { id.clone() };
            let kind = if target == model_id {
                "ArchimateModel".to_string()
            } else {
                self.class_of(&target).ok_or_else(|| CsvError(format!("Could not locate concept from Property id: {id}")))?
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
            let common = self.common_mut(&target, &kind);
            match common.properties.iter_mut().find(|p| p.key == opt(&key)) {
                // An existing key: its first entry gets the value.
                Some(p) => p.value = opt(&value),
                None => queued.push((target, Property { key: opt(&key), value: opt(&value) })),
            }
        }
        for (id, p) in queued {
            let kind = if id == self.model.common.id { "ArchimateModel".to_string() } else { self.class_of(&id).unwrap_or_default() };
            self.common_mut(&id, &kind).properties.push(p);
        }
        Ok(())
    }

    fn common_mut(&mut self, id: &str, kind: &str) -> &mut Common {
        match kind {
            "ArchimateModel" => &mut self.model.common,
            "Folder" => &mut folder_mut(&mut self.model.folders, id).unwrap().common,
            _ => concept_mut(&mut self.model, id).unwrap(),
        }
    }
}

/// Import a CSV set into `target`. Returns the new model and the model importer's messages.
pub fn import_csv(target: &Model, files: &CsvFiles, ids: &mut IdGen) -> Result<(Model, Vec<Status>), CsvError> {
    // `copyModel`: views are removed from the copy, so the import never touches them.
    let mut copy = target.clone();
    if let Some(d) = copy.folders.iter_mut().find(|f| f.kind.as_deref() == Some(crate::catalog::FOLDER_DIAGRAMS)) {
        d.folders.clear();
        d.items.clear();
    }
    let mut im = CsvImport { model: copy, ids, model_aliases: Vec::new(), new_relations: Vec::new() };
    if let Some(t) = &files.elements {
        im.elements(t)?;
    }
    if let Some(t) = &files.relations {
        im.relations(t)?;
    }
    if let Some(t) = &files.properties {
        im.properties(t)?;
    }
    Ok(import_model(target, &im.model, ImportOptions { update: true, update_all: true })?)
}
