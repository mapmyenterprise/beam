//! Import with a review (backlog 61): first a plan of what an import would change, with what does not
//! fit; then the user decides; then the result goes into the model as one undo step.
//!
//! - **One importer.** A plan is what [`crate::importer`] makes of a copy of the model, told by
//!   [`compare`](crate::compare::compare). A decision runs the importer again and passes over what
//!   was rejected, so accepted changes come in exactly as without a review, and what needs something
//!   rejected is left out and named.
//! - **Matching** (`matching.rs`): by id, as Archi. If asked for, also by a property that serves as
//!   an external key, by type and name, and relationships by what they connect. A matched object
//!   gets the id it has here before the import starts. Similar names are only suggested; the caller
//!   confirms a suggestion by planning again with it.
//! - **Safe.** Nothing that comes in refers to something missing, and no relationship comes in that
//!   Archi would refuse; both are conflicts. [`ImportSelection::as_archi`] does what Archi does
//!   with the file instead, or ends with its error.
//! - **Conflicts.** Two models side by side cannot tell who changed a field. With the state of the
//!   open model the file was made from ([`ReviewOptions::base_version`]) the plan says so.
//! - **A model that moved on.** [`Editor::apply_import`] plans again on the model as it is. It
//!   refuses ([`ReviewError::Outdated`]) if an accepted change is not what the user saw any more, and
//!   makes no change the user did not see. So nobody's later change is overwritten unnoticed.
//!
//! What a two-way import can never do is remove an object: no format says that something is gone.
//! Archi's importer replaces the contents of a view and lists of properties, so figures, connections
//! and properties do go; those are changes of the view or concept.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::compare::{compare, ComparedField, ComparedKind, Comparison, FieldDifference, ObjectChange, ObjectChangeKind};
use crate::csv_import::{self, CsvError, CsvFiles};
use crate::edit::{EditError, Editor, IdGen};
use crate::importer::{self, item_common, item_kind, run_import, Choices, ImportError, ImportOptions, Imported, Status};
use crate::model::*;
use crate::rules::Violation;

pub(crate) mod matching;
mod prepare;

pub(crate) use prepare::Prepared;

/// Characters of a file name in an undo label.
const LABEL_NAME: usize = 80;
/// Times the import runs again without the relationships that do not fit; then all of them go.
const ROUNDS: usize = 6;

/// What is imported.
#[derive(Debug, Clone)]
pub enum ImportSource {
    /// Another model, from a plain or an archive file ([`crate::archive::load`]).
    Model(Model),
    /// A model read from an Open Exchange file ([`crate::oef::import_oef`]).
    OpenExchange(Model),
    /// Archi's CSV files.
    Csv(CsvFiles),
}

/// How an import is planned. The default is Archi's: matched by id, nothing existing updated.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReviewOptions {
    /// The name of the file, for the undo label and the history.
    pub source: String,
    /// Archi's options for a model: overwrite what exists, and also the model itself and the
    /// top-level folders. A CSV import always does both.
    pub update: bool,
    pub update_all: bool,
    /// Match elements by type and name, views and folders by name.
    pub by_name: bool,
    /// Suggest elements with similar names for those that were not matched.
    pub similar_names: bool,
    /// Match by the value of this property (e.g. the id in a CMDB).
    pub key_property: Option<String>,
    /// Matches the user confirmed; they come before a match by id.
    pub confirmed: Vec<MatchPair>,
    /// Imported objects (ids in the file) that are new whatever their name or key says.
    pub apart: Vec<String>,
    /// The version of the open model the file was made from: conflicts then tell who changed what.
    #[cfg_attr(feature = "ts", ts(type = "number | null"))]
    pub base_version: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MatchPair {
    /// The id in the file.
    pub imported: String,
    /// The id in the open model.
    pub existing: String,
}

/// Why an imported object is one of the open model's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum MatchReason {
    /// The user said so.
    Confirmed,
    /// The same value of the property that serves as the key.
    Property,
    /// The same type and name.
    Name,
    /// A folder with the same name in the same folder.
    Folder,
    /// A relationship of the same type and name between the same concepts.
    Ends,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImportMatch {
    /// The id in the file.
    pub imported: String,
    /// The id in the open model, and in the plan.
    pub existing: String,
    pub object: ComparedKind,
    /// The name in the file.
    pub name: Option<String>,
    pub reason: MatchReason,
}

/// Elements an imported one could be the same as. It is imported as a new one unless the user
/// confirms one of them ([`ReviewOptions::confirmed`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MatchSuggestion {
    /// The id in the file.
    pub imported: String,
    pub name: String,
    pub object_type: String,
    /// The most similar first.
    pub similar: Vec<SimilarName>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SimilarName {
    pub id: String,
    pub name: String,
    /// 100: the same but for capitals and punctuation.
    pub percent: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ConflictKind {
    /// It needs something (`needs`) that is neither in the model nor coming in.
    DanglingReference,
    /// Archi's rules do not allow the relationship (`violation`).
    InvalidRelationship,
    /// Its id or key belongs to an object of another type (`existing`).
    DifferentType,
    /// Another imported object is `existing` already.
    DuplicateMatch,
    /// Several objects here could be the same (`needs` names some, `parts` counts them).
    AmbiguousMatch,
    /// The id is used by something else here.
    IdTaken,
    /// An element type ArchiMate does not have.
    UnknownType,
    /// A sketch or a canvas: Beam cannot import those.
    NotSupported,
    /// Changed here since the file was made; the file has the old value and would undo the change
    /// (only with a base).
    ChangedHere,
    /// Changed here and in the file since then, differently (only with a base).
    ChangedOnBoth,
    /// Deleted here since then, unchanged in the file, which brings it back (only with a base).
    DeletedHere,
    /// Deleted here and changed in the file since then (only with a base).
    DeletedHereChangedThere,
}

/// What the import does about a conflict, unless the user decides otherwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ConflictOutcome {
    /// The object does not come in.
    LeftOut,
    /// `parts` figures and connections of the view do not come in.
    PartsLeftOut,
    /// The relationship keeps the ends it has here; its other changes come in.
    EndsKept,
    /// Not matched: it comes in as a new object.
    AddedAsNew,
    /// It comes in with another id.
    NewId,
    /// Both change the same object, the later one counts.
    LaterWins,
    /// The value in the file is taken.
    Taken,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ObjectName {
    pub id: String,
    pub name: Option<String>,
}

impl ObjectName {
    /// An object whose name is looked up later ([`name_ends`]).
    pub(crate) fn unnamed(id: &str) -> Self {
        ObjectName { id: id.to_string(), name: None }
    }
}

/// Something about an import the user should know.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImportConflict {
    pub kind: ConflictKind,
    pub outcome: ConflictOutcome,
    pub object: ComparedKind,
    /// The id the object has in the plan, or would have.
    pub id: String,
    /// The id in the file, if that is another one.
    pub imported: Option<String>,
    pub name: Option<String>,
    /// The type of a concept.
    pub object_type: Option<String>,
    /// What a relationship connects in the file (nothing for the others). A name is empty if the object
    /// has none, `None` if it is not known.
    pub ends: Vec<ObjectName>,
    /// The object of the open model it is about.
    pub existing: Option<String>,
    pub needs: Vec<ObjectName>,
    pub parts: u32,
    pub field: Option<ComparedField>,
    pub key: Option<String>,
    pub violation: Option<Violation>,
}

impl ImportConflict {
    pub(crate) fn new(kind: ConflictKind, outcome: ConflictOutcome, object: ComparedKind, id: &str) -> Self {
        ImportConflict {
            kind,
            outcome,
            object,
            id: id.to_string(),
            imported: None,
            name: None,
            object_type: None,
            ends: Vec::new(),
            existing: None,
            needs: Vec::new(),
            parts: 0,
            field: None,
            key: None,
            violation: None,
        }
    }

    pub(crate) fn of(kind: ConflictKind, outcome: ConflictOutcome, item: &Item) -> Self {
        let object = match item {
            Item::Element(_) => ComparedKind::Element,
            Item::Relationship(_) => ComparedKind::Relationship,
            Item::Diagram(_) => ComparedKind::View,
            Item::Other(_) => ComparedKind::Other,
        };
        let name = match item {
            Item::Other(n) => n.attr("name").map(str::to_string),
            item => item_common(item).and_then(|c| c.name.clone()),
        };
        let object_type = (object != ComparedKind::View).then(|| item_kind(item).to_string());
        let ends = match item {
            Item::Relationship(r) => vec![ObjectName::unnamed(&r.source), ObjectName::unnamed(&r.target)],
            _ => Vec::new(),
        };
        ImportConflict { name, object_type, ends, ..Self::new(kind, outcome, object, item.id().unwrap_or_default()) }
    }

    pub(crate) fn needing(mut self, id: &str, name: Option<String>) -> Self {
        self.needs.push(ObjectName { id: id.to_string(), name });
        self
    }
}

/// What an import would do.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImportPlan {
    /// The undo label the import will have.
    pub label: String,
    /// The open model before, and after everything is accepted. An object that was matched has its id
    /// in the open model.
    pub comparison: Comparison,
    /// The objects matched otherwise than by id.
    pub matches: Vec<ImportMatch>,
    /// How many concepts and views have the same id here.
    pub matched_by_id: u32,
    pub suggestions: Vec<MatchSuggestion>,
    pub conflicts: Vec<ImportConflict>,
}

/// What the user decided. The default takes everything as the plan shows it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImportSelection {
    /// Import the file exactly as Archi does, or fail with its error: matched by id only, also
    /// relationships Archi's rules forbid. All else here is ignored.
    pub as_archi: bool,
    /// Objects not to import: a new one is not added, an existing one stays as it is (a view with
    /// its figures). A figure or connection stands for the drawing of its view.
    pub reject: Vec<String>,
    /// Whole kinds of changes not to take.
    pub rules: Vec<RejectRule>,
    /// Objects the rules do not apply to. Also a relationship the plan leaves out because it does not
    /// fit another imported one: it comes in if it fits now.
    pub accept: Vec<String>,
    /// Single fields not to take.
    pub fields: Vec<RejectedField>,
    /// Existing views that keep their figures and connections; their other fields are taken.
    pub drawings: Vec<String>,
}

/// Do not take the changes that all the parts given apply to; with a `field` only that field of
/// them. The drawing of an existing view counts as a changed view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RejectRule {
    pub object: Option<ComparedKind>,
    pub change: Option<ObjectChangeKind>,
    pub field: Option<ComparedField>,
}

/// A field as the comparison names it. Several entries of a list with one key are decided together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct RejectedField {
    pub id: String,
    pub field: ComparedField,
    #[serde(default)]
    pub key: Option<String>,
}

/// What came of an import with a selection.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImportOutcome {
    /// Archi's messages (`[Info] Element added: 'A'`).
    pub status: Vec<String>,
    /// What was accepted and still does not come in, because of what was rejected.
    pub left_out: Vec<ImportConflict>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize)]
#[serde(tag = "error", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ReviewError {
    /// The file cannot be imported at all, in Archi's words.
    #[error("{message}")]
    Import { message: String },
    /// The model changed since the plan, and an accepted change is another one now: plan again.
    #[error("the model changed since the import was planned")]
    Outdated,
    /// The plan was made for another model.
    #[error("the import was planned for another model")]
    OtherModel,
    /// The log does not reach back to the base version.
    #[error("the version the file was made from is not known any more")]
    NoBase,
    /// A confirmed match names an object that is not there, or two of different sorts.
    #[error("no such match: {id}")]
    UnknownMatch { id: String },
    /// A shared model did not take the result.
    #[error("{0}")]
    #[serde(skip)]
    Refused(EditError),
}

impl From<ImportError> for ReviewError {
    fn from(e: ImportError) -> Self {
        ReviewError::Import { message: e.to_string() }
    }
}

impl From<CsvError> for ReviewError {
    fn from(e: CsvError) -> Self {
        ReviewError::Import { message: e.0 }
    }
}

/// The result of a selection, before it goes into the model.
#[derive(Debug, Clone)]
pub struct Decided {
    pub model: Model,
    pub outcome: ImportOutcome,
}

/// A planned import: what is imported, how, and the plan. It does not hold the open model.
#[derive(Clone)]
pub struct ImportReview {
    source: Arc<ImportSource>,
    options: ReviewOptions,
    /// Where the ids of new CSV rows start: planning again gives them the same.
    seed: u64,
    prepared: Prepared,
    plan: ImportPlan,
    model_id: String,
    /// The version of the model it was planned on (in an editor).
    version: Option<u64>,
}

/// The undo label: what kind of import, and the file.
fn label(source: &ImportSource, name: &str) -> String {
    let what = match source {
        ImportSource::Model(_) => "Import Model",
        ImportSource::OpenExchange(_) => "Import Open Exchange File",
        ImportSource::Csv(_) => "Import CSV",
    };
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(LABEL_NAME).collect();
    if name.is_empty() {
        what.to_string()
    } else {
        // At most 200 bytes, or a shared model refuses the label.
        let cut = name.char_indices().map(|(i, c)| i + c.len_utf8()).take_while(|end| *end <= 160).last().unwrap_or(0);
        format!("{what}: {}", &name[..cut])
    }
}

/// Give the ends of the relationships in `conflicts` their names: as the file has them, else as they are here.
fn name_ends(conflicts: &mut [ImportConflict], target: &Model, imported: &Model) {
    let wanted: HashSet<String> = conflicts.iter().flat_map(|c| &c.ends).map(|e| e.id.clone()).collect();
    if wanted.is_empty() {
        return;
    }
    let mut names: HashMap<&str, &str> = HashMap::new();
    for model in [imported, target] {
        for item in model.all_folders().into_iter().flat_map(|f| &f.items) {
            if let Some(c) = item_common(item).filter(|c| wanted.contains(&c.id)) {
                names.entry(&c.id).or_insert(c.name.as_deref().unwrap_or_default());
            }
        }
    }
    for end in conflicts.iter_mut().flat_map(|c| &mut c.ends) {
        end.name = names.get(end.id.as_str()).map(|n| n.to_string());
    }
}

/// Run the import until no relationship in it breaks Archi's rules.
fn settle(target: &Model, imported: &Model, options: ImportOptions, mut choices: Choices) -> Result<Imported, ImportError> {
    let mut invalid: Vec<ImportConflict> = Vec::new();
    for round in 0.. {
        let mut out = run_import(target, imported, options, &choices)?;
        if out.invalid.is_empty() {
            out.conflicts.extend(invalid);
            name_ends(&mut out.conflicts, target, imported);
            return Ok(out);
        }
        let mut wrong: HashMap<&str, Option<&Violation>> = out.invalid.iter().map(|i| (i.relationship.as_str(), Some(&i.violation))).collect();
        if round >= ROUNDS {
            for (id, _) in &out.related {
                wrong.entry(id).or_default();
            }
        }
        let relationships: HashMap<&str, &Item> = imported.all_folders().into_iter().flat_map(|f| &f.items).filter_map(|i| Some((i.id()?, i))).collect();
        for (id, new) in out.related.iter().filter(|(id, _)| wrong.contains_key(id.as_str())) {
            if *new {
                choices.objects.insert(id.clone());
            } else {
                let fields = [(ComparedField::Source, None), (ComparedField::Target, None)];
                choices.fields.entry(id.clone()).or_default().extend(fields);
            }
            let outcome = if *new { ConflictOutcome::LeftOut } else { ConflictOutcome::EndsKept };
            let conflict = match relationships.get(id.as_str()) {
                Some(item) => ImportConflict::of(ConflictKind::InvalidRelationship, outcome, item),
                None => ImportConflict::new(ConflictKind::InvalidRelationship, outcome, ComparedKind::Relationship, id),
            };
            invalid.push(ImportConflict { violation: wrong[id.as_str()].cloned(), ..conflict });
        }
    }
    unreachable!("the last round leaves out every relationship")
}

impl ImportReview {
    /// Plan an import into `target`. `base`: the model the file was made from. `seed`: random bits
    /// for the ids of CSV rows without one.
    pub fn new(target: &Model, source: Arc<ImportSource>, options: ReviewOptions, base: Option<&Model>, seed: u64) -> Result<Self, ReviewError> {
        let mut prepared = match &*source {
            ImportSource::Model(m) | ImportSource::OpenExchange(m) => prepare::model(target, m, &options)?,
            ImportSource::Csv(files) => csv_import::prepare(target, files, &options, &mut IdGen::new(seed))?,
        };
        prepared.options.update |= prepared.options.update_all;
        let out = settle(target, prepared.model(&source), prepared.options, prepared.choices())?;
        let comparison = compare(target, &out.model, true);
        let mut conflicts = std::mem::take(&mut prepared.conflicts);
        name_ends(&mut conflicts, target, prepared.model(&source));
        conflicts.extend(prepared.told(out.conflicts));
        conflicts.extend(base.map(|base| against_base(base, target, &comparison)).unwrap_or_default());
        let plan = ImportPlan {
            label: label(&source, &options.source),
            comparison,
            matches: std::mem::take(&mut prepared.matches),
            matched_by_id: prepared.matched_by_id,
            suggestions: std::mem::take(&mut prepared.suggestions),
            conflicts,
        };
        Ok(ImportReview { source, options, seed, prepared, plan, model_id: target.common.id.clone(), version: None })
    }

    pub fn plan(&self) -> &ImportPlan {
        &self.plan
    }

    pub fn options(&self) -> &ReviewOptions {
        &self.options
    }

    /// What the import comes to with `selection`. `target` is the model it was planned on.
    pub fn decide(&self, target: &Model, selection: &ImportSelection) -> Result<Decided, ReviewError> {
        self.decide_seen(target, selection, None)
    }

    /// As [`ImportReview::decide`], for a user who saw the earlier plan `seen`.
    fn decide_seen(&self, target: &Model, selection: &ImportSelection, seen: Option<&ImportPlan>) -> Result<Decided, ReviewError> {
        let done = |model, status: &[Status], left_out| {
            let status = status.iter().map(Status::message).collect();
            Decided { model, outcome: ImportOutcome { status, left_out } }
        };
        if selection.as_archi {
            let (model, status) = match &*self.source {
                ImportSource::Model(m) | ImportSource::OpenExchange(m) => importer::import_model(target, m, self.prepared.options)?,
                ImportSource::Csv(files) => csv_import::import_csv(target, files, &mut IdGen::new(self.seed))?,
            };
            return Ok(done(model, &status, Vec::new()));
        }
        let out = settle(target, self.prepared.model(&self.source), self.prepared.options, self.choices(selection, seen))?;
        let known: HashSet<&ImportConflict> = self.plan.conflicts.iter().collect();
        let left_out = self.prepared.told(out.conflicts).into_iter().filter(|c| !known.contains(c)).collect();
        Ok(done(out.model, &out.status, left_out))
    }

    /// `selection` in terms of the importer.
    fn choices<'a>(&self, selection: &ImportSelection, seen: Option<&'a ImportPlan>) -> Choices {
        let mut choices = self.prepared.choices();
        if seen.is_none() && *selection == ImportSelection::default() {
            return choices;
        }
        let set = |ids: &[String]| ids.iter().cloned().collect::<HashSet<String>>();
        let (rejected, accepted) = (set(&selection.reject), set(&selection.accept));
        choices.drawings = set(&selection.drawings);
        let mut fields: HashMap<&str, Vec<(ComparedField, Option<&str>)>> = HashMap::new();
        for f in &selection.fields {
            fields.entry(&f.id).or_default().push((f.field, f.key.as_deref()));
        }
        for c in &self.plan.comparison.changes {
            if matches!(c.object, ComparedKind::Figure | ComparedKind::Connection) {
                if rejected.contains(&c.id) {
                    choices.drawings.extend([&c.before, &c.after].into_iter().flatten().filter_map(|s| s.view.clone()));
                }
                continue;
            }
            let rules = selection.rules.iter().filter(|_| !accepted.contains(&c.id));
            let rules: Vec<&RejectRule> = rules.filter(|r| r.object.is_none_or(|o| o == c.object) && r.change.is_none_or(|k| k == c.change)).collect();
            if rules.iter().any(|r| r.field.is_none()) {
                choices.objects.insert(c.id.clone());
                continue;
            }
            let own = fields.get(c.id.as_str());
            let kept =
                |f: &&FieldDifference| own.is_some_and(|own| own.contains(&(f.field, f.key.as_deref()))) || rules.iter().any(|r| r.field == Some(f.field));
            let kept: HashSet<_> = c.fields.iter().filter(kept).map(|f| (f.field, f.key.clone())).collect();
            let whole = !kept.is_empty() && c.fields.iter().all(|f| kept.contains(&(f.field, f.key.clone())));
            if whole && c.before.is_some() && c.object != ComparedKind::View {
                choices.objects.insert(c.id.clone());
            } else if !kept.is_empty() {
                choices.fields.insert(c.id.clone(), kept);
            }
            // Ends the plan does not show as changed stay, too.
            if c.object == ComparedKind::Relationship && c.before.is_some() {
                let ends = [ComparedField::Source, ComparedField::Target].into_iter().filter(|end| !c.fields.iter().any(|f| f.field == *end));
                choices.fields.entry(c.id.clone()).or_default().extend(ends.map(|end| (end, None)));
            }
        }
        // What the plan does not show does not happen: one rejected change can undo what made another
        // one unnecessary or impossible. An object the plan leaves out can be asked for by its id.
        fn shown(plan: &ImportPlan) -> HashSet<&str> {
            let Comparison { changes, views, .. } = &plan.comparison;
            changes.iter().map(|c| c.id.as_str()).chain(views.iter().map(|v| v.id.as_str())).collect()
        }
        let mut shown_now = shown(&self.plan);
        if let Some(seen) = seen {
            // Nor does what the earlier plan did not show: someone else's change stays.
            let before = shown(seen);
            shown_now.retain(|id| before.contains(id));
            let fields: HashMap<&str, &ObjectChange> = seen.comparison.changes.iter().map(|c| (c.id.as_str(), c)).collect();
            for c in self.plan.comparison.changes.iter().filter(|c| c.before.is_some()) {
                let before = |f: &FieldDifference| fields.get(c.id.as_str()).is_some_and(|old| old.fields.iter().any(|o| o.field == f.field && o.key == f.key));
                let new = c.fields.iter().filter(|f| !before(f)).map(|f| (f.field, f.key.clone()));
                choices.fields.entry(c.id.clone()).or_default().extend(new);
            }
            let on_view = |c: &'a ObjectChange| [&c.before, &c.after].into_iter().flatten().filter_map(|s| s.view.as_deref());
            let mut drawn: HashSet<&str> = seen.comparison.changes.iter().flat_map(on_view).collect();
            let reordered = |f: &FieldDifference| f.field == ComparedField::Order && f.key.as_deref() == Some("figures");
            drawn.extend(seen.comparison.changes.iter().filter(|c| c.fields.iter().any(reordered)).map(|c| c.id.as_str()));
            let undrawn = self.plan.comparison.views.iter().filter(|v| v.in_before && !drawn.contains(v.id.as_str()));
            choices.drawings.extend(undrawn.map(|v| v.id.clone()));
        }
        for f in self.prepared.model(&self.source).all_folders() {
            let ids = std::iter::once(f.common.id.as_str()).chain(f.items.iter().filter_map(Item::id));
            choices.objects.extend(ids.filter(|id| !shown_now.contains(id) && !accepted.contains(*id)).map(str::to_string));
        }
        let drawing = |r: &RejectRule| {
            matches!(r.object, None | Some(ComparedKind::View | ComparedKind::Figure | ComparedKind::Connection))
                && matches!(r.change, None | Some(ObjectChangeKind::Changed))
                && r.field.is_none()
        };
        if selection.rules.iter().any(drawing) {
            let views = self.plan.comparison.views.iter().filter(|v| v.in_before && !accepted.contains(&v.id));
            choices.drawings.extend(views.map(|v| v.id.clone()));
        }
        choices.objects.extend(rejected);
        choices
    }

    /// The changes `selection` takes over, as far as they matter to who decided.
    fn accepted(&self, selection: &ImportSelection) -> Accepted {
        let choices = self.choices(selection, None);
        let mut out = Accepted::default();
        for c in &self.plan.comparison.changes {
            let view = c.after.as_ref().or(c.before.as_ref()).and_then(|s| s.view.as_deref());
            if choices.objects.contains(&c.id) || view.is_some_and(|v| choices.objects.contains(v) || choices.drawings.contains(v)) {
                continue;
            }
            let own = choices.fields.get(&c.id);
            let told = |f: &&FieldDifference| {
                !matches!(f.field, ComparedField::Order | ComparedField::Stored) && !own.is_some_and(|o| o.contains(&(f.field, f.key.clone())))
            };
            let mut lines = vec![format!("{:?} {:?} {}", c.object, c.change, c.id)];
            lines.extend(c.fields.iter().filter(told).map(|f| format!("{} {:?}", c.id, (f.field, &f.key, before_of(f), after_of(f)))));
            match view {
                Some(view) => out.drawings.entry(view.to_string()).or_default().extend(lines),
                // Another field that changed can make a move a change; the fields tell enough.
                None => out.objects.extend(lines.into_iter().skip(usize::from(c.before.is_some() && c.after.is_some()))),
            }
        }
        out
    }
}

/// What a user accepted, one line for each change.
#[derive(Debug, Default)]
struct Accepted {
    objects: BTreeSet<String>,
    /// By view: figures and connections.
    drawings: BTreeMap<String, BTreeSet<String>>,
}

/// The id of a reference, else the text.
fn before_of(f: &FieldDifference) -> Option<&str> {
    f.before_id.as_deref().or(f.before.as_deref())
}

fn after_of(f: &FieldDifference) -> Option<&str> {
    f.after_id.as_deref().or(f.after.as_deref())
}

/// What the plan's changes mean for someone who knows the state both sides started from.
fn against_base(base: &Model, target: &Model, plan: &Comparison) -> Vec<ImportConflict> {
    let here = compare(base, target, true);
    let changed_here: HashMap<&str, &ObjectChange> = here.changes.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut out = Vec::new();
    let mut tell = |c: &ObjectChange, kind, field: Option<&FieldDifference>| {
        let state = c.after.as_ref().or(c.before.as_ref());
        out.push(ImportConflict {
            name: state.and_then(|s| s.name.clone()),
            object_type: state.and_then(|s| s.kind.clone()),
            field: field.map(|f| f.field),
            key: field.and_then(|f| f.key.clone()),
            ..ImportConflict::new(kind, ConflictOutcome::Taken, c.object, &c.id)
        });
    };
    for c in plan.changes.iter().filter(|c| !matches!(c.object, ComparedKind::Figure | ComparedKind::Connection)) {
        let Some(mine) = changed_here.get(c.id.as_str()).filter(|m| m.object == c.object) else { continue };
        match (c.change, mine.change) {
            (ObjectChangeKind::Added, ObjectChangeKind::Removed) => {
                fn data(c: &ObjectChange, value: fn(&FieldDifference) -> Option<&str>) -> BTreeSet<(ComparedField, Option<&str>, Option<&str>)> {
                    c.fields.iter().map(|f| (f.field, f.key.as_deref(), value(f))).collect()
                }
                let name = |s: &Option<crate::compare::ObjectState>| s.as_ref().map(|s| (s.name.clone(), s.kind.clone()));
                let same = name(&c.after) == name(&mine.before) && data(c, after_of) == data(mine, before_of);
                tell(c, if same { ConflictKind::DeletedHere } else { ConflictKind::DeletedHereChangedThere }, None);
            }
            (ObjectChangeKind::Changed | ObjectChangeKind::Moved, ObjectChangeKind::Changed | ObjectChangeKind::Moved) => {
                for f in c.fields.iter().filter(|f| !matches!(f.field, ComparedField::Order | ComparedField::Stored)) {
                    if let Some(before) = mine.fields.iter().find(|m| m.field == f.field && m.key == f.key) {
                        let old = before_of(before) == after_of(f);
                        tell(c, if old { ConflictKind::ChangedHere } else { ConflictKind::ChangedOnBoth }, Some(f));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

impl Editor {
    /// Plan an import into the open model, which stays as it is.
    pub fn review_import(&mut self, source: ImportSource, options: ReviewOptions) -> Result<ImportReview, ReviewError> {
        let seed = self.id_seed();
        self.plan_import(Arc::new(source), options, seed)
    }

    /// The same import planned again: on the model as it is now, or with other options.
    pub fn review_again(&self, review: &ImportReview, options: ReviewOptions) -> Result<ImportReview, ReviewError> {
        self.plan_import(review.source.clone(), options, review.seed)
    }

    fn plan_import(&self, source: Arc<ImportSource>, options: ReviewOptions, seed: u64) -> Result<ImportReview, ReviewError> {
        let base = options.base_version.map(|v| self.model_at(v).ok_or(ReviewError::NoBase)).transpose()?;
        let mut review = ImportReview::new(self.model(), source, options, base.as_ref(), seed)?;
        review.version = Some(self.version());
        Ok(review)
    }

    /// What `selection` comes to on the model as it is now.
    fn decide_now(&self, review: &ImportReview, selection: &ImportSelection) -> Result<Decided, ReviewError> {
        if review.model_id != self.model().common.id {
            return Err(ReviewError::OtherModel);
        }
        // In a shared model the same version number can stand for another state after a rebase.
        if selection.as_archi || (review.version == Some(self.version()) && !self.is_collaborative()) {
            return review.decide(self.model(), selection);
        }
        let options = ReviewOptions { base_version: None, similar_names: false, ..review.options.clone() };
        let again = self.plan_import(review.source.clone(), options, review.seed)?;
        let (seen, now) = (review.accepted(selection), again.accepted(selection));
        if !seen.objects.is_subset(&now.objects) || seen.drawings.iter().any(|(view, changes)| now.drawings.get(view) != Some(changes)) {
            return Err(ReviewError::Outdated);
        }
        again.decide_seen(self.model(), selection, Some(&review.plan))
    }

    /// What [`Editor::apply_import`] would do.
    pub fn check_import(&self, review: &ImportReview, selection: &ImportSelection) -> Result<ImportOutcome, ReviewError> {
        Ok(self.decide_now(review, selection)?.outcome)
    }

    /// Import what `selection` takes, as one undo step (in a shared model the command
    /// [`Command::ApplyPatch`](crate::edit::Command::ApplyPatch)). Nothing to change: no step.
    pub fn apply_import(&mut self, review: &ImportReview, selection: &ImportSelection) -> Result<ImportOutcome, ReviewError> {
        let Decided { model, outcome } = self.decide_now(review, selection)?;
        let before = self.version();
        self.replace_since(&review.plan.label, None, model).map_err(ReviewError::Refused)?;
        if let ImportSource::Model(m) | ImportSource::OpenExchange(m) = &*review.source {
            self.note_repairs(m, before);
        }
        Ok(outcome)
    }
}
