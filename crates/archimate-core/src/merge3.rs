//! Three-way merge (backlog 60): two states of a model that both come from an earlier one, made into one.
//!
//! - **The merge works on the three models, not on two lists of ops.** A [`Patch`] runs over whatever
//!   it meets: its value counts, what it needs and does not find is left out. That is right for a
//!   command, but a merge has to know that both sides changed something, can bring back what one of
//!   them deleted, and must not depend on which side comes first. So every object is looked up in
//!   the three models (the lists [`compare`](crate::compare) makes, matched by id) and decided:
//!   is it there, where, and with which fields.
//! - **The result goes into the open model as ops** like every other change: [`Merged::changes`] is
//!   the [`Patch`] from `ours` to it.
//! - **What only one side changed is taken**, and what both changed the same way. Lists of properties,
//!   attributes, features and specializations are merged entry by entry, contents of folders and views
//!   object by object. If one side changed nothing, the result is exactly the other one.
//! - **Everything else is a [`MergeConflict`]** with a default, so there always is a result. An id made
//!   of what it is about stays the same in the next merge of the same three models; a decision
//!   ([`MergeDecisions`]) names a conflict, an object, a kind or all.
//! - **Nothing refers to something missing.** What was deleted on one side with everything that went
//!   with it (an element with its relationships and figures) is one conflict and comes back as one.
//! - **The rules are asked again** when all is put together: two changes that are fine alone can make a
//!   relationship Archi forbids, a junction with two types, folders in each other. Then the objects
//!   it is about are taken as one side has them, in rounds, until nothing is left.
//!
//! - `nodes.rs`: which objects there are, what they refer to and where they are.
//! - `fields.rs`: their data and the order of lists.
//!
//! Text is merged as a whole (line by line: story 176). Linear in the size of the models.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::compare::{compare, ComparedField, ComparedKind, Comparison};
use crate::edit::{walk_objects, Patch};
use crate::ids::{self, Keep};
use crate::import_review::matching::{candidates, match_up};
use crate::import_review::{ObjectName, ReviewOptions};
use crate::index::{Indexed, ModelIndex};
use crate::model::*;
use crate::rules::{self, Issue, Rules, Violation};

mod fields;
mod nodes;

use nodes::{Engine, OURS, THEIRS};

/// Objects a conflict names.
const NAMED: usize = 10;
/// From this round on what still does not fit is left out.
const ROUNDS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum MergeConflictKind {
    /// Both changed the same field differently (or added the same object with different data).
    UpdateUpdate,
    /// One side deleted what the other changed: an object with all that went with it, or an entry of
    /// one of its lists (`field`).
    DeleteUpdate,
    /// One side deleted something the other side refers to now (`about`).
    DeleteUse,
    /// Both moved it, to different places.
    MoveMove,
    /// The two sides together give a relationship Archi does not allow (`violation`).
    InvalidRelationship,
    /// The same at a junction: relationships of several types, or a forbidden way through it.
    Junction,
    /// Folders or figures (`about`) that are in each other now.
    Cycle,
    /// One side gave a relationship other ends, the other drew it between the old ones (`about`).
    ConnectionEnds,
    /// An id that was there twice in one of the files: it can mean different objects in them.
    DamagedId,
    /// It could not be kept: what it needs is not there, or (`field`) its specialization is one of another
    /// type. A decision only says that this was seen.
    LeftOut,
    /// Information: both changed the order of a list.
    Order,
    /// Information: a figure in another one without the relationship that is there on one side.
    Nesting,
    /// Suggestion: both sides added this, it seems (`about`: the object of theirs). By default both stay;
    /// for one side the two become one object with that side's id.
    Duplicate,
}

impl MergeConflictKind {
    /// Nothing is lost by the default, nobody has to decide.
    pub fn is_information(self) -> bool {
        matches!(self, MergeConflictKind::Order | MergeConflictKind::Nesting | MergeConflictKind::Duplicate)
    }
}

/// Whose state counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum MergeChoice {
    Ours,
    Theirs,
    /// As it was merged: two duplicates, a nesting.
    Both,
}

impl MergeChoice {
    fn of(side: usize) -> Self {
        if side == THEIRS {
            MergeChoice::Theirs
        } else {
            MergeChoice::Ours
        }
    }

    /// The side; for [`MergeChoice::Both`], which has none, ours.
    fn side(self) -> usize {
        if self == MergeChoice::Theirs {
            THEIRS
        } else {
            OURS
        }
    }
}

/// A value of one of the three states, as a text to read; for a reference with its id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MergeValue {
    /// `None`: not there.
    pub text: Option<String>,
    pub id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MergeConflict {
    /// Kind, object, field and key: the same in every merge of the same three models.
    pub id: String,
    pub kind: MergeConflictKind,
    pub object: ComparedKind,
    pub object_id: String,
    /// Its name and type, those of the concept for a figure.
    pub name: Option<String>,
    pub object_type: Option<String>,
    /// The view of a figure or connection.
    pub view: Option<ObjectName>,
    pub field: Option<ComparedField>,
    pub key: Option<String>,
    pub base: MergeValue,
    pub ours: MergeValue,
    pub theirs: MergeValue,
    /// Other objects it is about: the first ones, and how many there are.
    pub about: Vec<ObjectName>,
    pub about_count: u32,
    pub violation: Option<Violation>,
    /// What counts without a decision.
    pub default: MergeChoice,
    pub chosen: MergeChoice,
    /// Is `chosen` a decision of the user?
    pub decided: bool,
    /// See [`MergeConflictKind::is_information`].
    pub information: bool,
}

/// What the user decided. The most exact one counts: for the conflict, its object, its kind, all.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct MergeDecisions {
    /// By [`MergeConflict::id`].
    pub conflicts: BTreeMap<String, MergeChoice>,
    /// By the object's id.
    pub objects: BTreeMap<String, MergeChoice>,
    pub kinds: BTreeMap<MergeConflictKind, MergeChoice>,
    /// For every conflict; not for nestings and duplicates, where neither side has to go.
    pub all: Option<MergeChoice>,
}

impl MergeDecisions {
    fn on(&self, c: &MergeConflict) -> Option<MergeChoice> {
        let all = || self.all.filter(|_| !matches!(c.kind, MergeConflictKind::Nesting | MergeConflictKind::Duplicate));
        let choice = self.conflicts.get(&c.id).or_else(|| self.objects.get(&c.object_id)).or_else(|| self.kinds.get(&c.kind)).copied().or_else(all);
        // Two values of one field cannot both stay.
        choice.filter(|choice| *choice != MergeChoice::Both || c.default == MergeChoice::Both)
    }

    /// Set what counts for `c`.
    fn decide(&self, c: &mut MergeConflict) -> MergeChoice {
        let decision = self.on(c);
        c.decided = decision.is_some();
        c.chosen = decision.unwrap_or(c.default);
        c.chosen
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MergeError {
    #[error("not versions of one model: the ids are '{ours}' and '{other}'")]
    DifferentModels { ours: String, other: String },
}

/// What a merge gives.
#[derive(Debug, Clone)]
pub struct Merged {
    pub model: Model,
    /// Those to decide first, then information.
    pub conflicts: Vec<MergeConflict>,
}

impl Merged {
    /// The merge as a change of `ours`, for [`Editor::apply_changes`](crate::edit::Editor::apply_changes)
    /// or [`Command::ApplyPatch`](crate::edit::Command::ApplyPatch).
    pub fn changes(&self, ours: &Model) -> Patch {
        Patch::between(ours, &self.within(ours))
    }

    /// The result as it can become of the open model `ours`: a patch takes no image away (saving leaves
    /// unused ones out) and does not change the version of the file format.
    fn within(&self, ours: &Model) -> Cow<'_, Model> {
        let kept: Vec<_> = ours.images.iter().filter(|(path, _)| !self.model.images.contains_key(*path)).collect();
        if kept.is_empty() && self.model.version == ours.version {
            return Cow::Borrowed(&self.model);
        }
        let mut model = self.model.clone();
        model.images.extend(kept.into_iter().map(|(path, bytes)| (path.clone(), bytes.clone())));
        model.version.clone_from(&ours.version);
        Cow::Owned(model)
    }

    /// What to show of it before it goes into `ours`.
    pub fn plan<'a>(&'a self, ours: &Model) -> MergePlan<'a> {
        MergePlan { comparison: compare(ours, &self.within(ours), true), conflicts: Cow::Borrowed(&self.conflicts) }
    }

    /// How many conflicts nobody has decided.
    pub fn open(&self) -> usize {
        self.conflicts.iter().filter(|c| !c.information && !c.decided).count()
    }
}

/// A merge as its review shows it (backlog 177).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MergePlan<'a> {
    /// From ours to the result.
    pub comparison: Comparison,
    pub conflicts: Cow<'a, [MergeConflict]>,
}

/// `m` with ids that tell its objects apart: reading a file sees to that, a model from elsewhere may not.
fn sound(m: &Model) -> Cow<'_, Model> {
    if !ids::is_damaged(m) {
        return Cow::Borrowed(m);
    }
    let mut m = m.clone();
    ids::repair(&mut m, Keep::Last);
    Cow::Owned(m)
}

/// Merge what `ours` and `theirs` made of `base`. See the module documentation.
pub fn merge(base: &Model, ours: &Model, theirs: &Model, decisions: &MergeDecisions) -> Result<Merged, MergeError> {
    let (base, mut ours, mut theirs) = (sound(base), sound(ours), sound(theirs));
    if let Some(other) = [&base, &theirs].into_iter().find(|m| m.common.id != ours.common.id) {
        return Err(MergeError::DifferentModels { ours: ours.common.id.clone(), other: other.common.id.clone() });
    }
    if base == theirs || ours == theirs {
        return Ok(Merged { model: ours.into_owned(), conflicts: Vec::new() });
    }
    if base == ours {
        return Ok(Merged { model: theirs.into_owned(), conflicts: Vec::new() });
    }

    let mut duplicates = duplicates(&base, &ours, &theirs);
    let (mut in_ours, mut in_theirs) = (HashMap::new(), HashMap::new());
    for d in &mut duplicates {
        let (mine, other) = (d.object_id.clone(), d.about[0].id.clone());
        match decisions.decide(d) {
            MergeChoice::Ours => drop(in_theirs.insert(other, mine)),
            MergeChoice::Theirs => drop(in_ours.insert(mine, other)),
            MergeChoice::Both => {}
        }
    }
    for (model, renamed) in [(&mut ours, in_ours), (&mut theirs, in_theirs)] {
        if !renamed.is_empty() {
            rename_ids(model.to_mut(), &renamed);
        }
    }

    let mut engine = Engine::new([&base, &ours, &theirs], decisions);
    // What is wrong on one side already is not the merge's doing.
    let known: HashSet<String> = [&ours, &theirs].into_iter().flat_map(|m| rules::validate(m)).map(|i| i.relationship_id).collect();
    let mut round = 0;
    let model = loop {
        round += 1;
        let Some(model) = engine.round(round > ROUNDS) else { continue };
        let index = ModelIndex::build(&model);
        let at = Indexed { model: &model, index: &index };
        let mut issues = rules::validate_with(&Rules::indexed(at));
        issues.retain(|i| !known.contains(&i.relationship_id));
        // Leaving out only takes violations away, so a few rounds more are always enough.
        if round < 3 * ROUNDS && (engine.make_valid(at, &issues, round > ROUNDS) || engine.check_nesting(at)) {
            continue;
        }
        break model;
    };
    let mut conflicts = engine.conflicts();
    conflicts.append(&mut duplicates);
    conflicts.sort_by_key(|c| c.information);
    Ok(Merged { model, conflicts })
}

impl Engine<'_> {
    /// Take the objects of each violation as one side has them. `false`: there was none.
    fn make_valid(&mut self, at: Indexed, issues: &[Issue], leave_out: bool) -> bool {
        let mut junctions = HashSet::new();
        for issue in issues {
            let r = self.node(&issue.relationship_id);
            let junction = match &issue.violation {
                Violation::JunctionIndirect { junction, .. } | Violation::JunctionMixedTypes { junction, .. } => Some(junction.as_str()),
                _ => None,
            };
            // The first relationship speaks for all of the junction, unless they go one by one.
            if junction.is_some_and(|j| !junctions.insert(j)) && !leave_out {
                continue;
            }
            let (kind, object) = match junction {
                Some(j) => (MergeConflictKind::Junction, self.node(j)),
                None => (MergeConflictKind::InvalidRelationship, r),
            };
            let mut c = self.conflict(kind, object, None, None);
            c.violation = Some(issue.violation.clone());
            (c.base, c.ours, c.theirs) = (self.relation_value(nodes::BASE, r), self.relation_value(OURS, r), self.relation_value(THEIRS, r));
            if junction.is_some() {
                self.name_about(&mut c, &[r]);
            }
            let side = self.decide_later(c).side();
            if leave_out {
                self.leave_out(r);
                continue;
            }
            let mut changed = false;
            if let Some(j) = junction {
                for id in at.outgoing(j).chain(at.incoming(j)) {
                    changed |= self.take_relationship(at, id, side);
                }
            }
            if !changed && !self.take_relationship(at, &issue.relationship_id, side) {
                self.leave_out(r);
            }
        }
        !issues.is_empty()
    }

    /// Figures in figures whose concepts are not related any more, though they are on the side that
    /// put one into the other. `true`: a decision moves one, merge again.
    fn check_nesting(&mut self, at: Indexed) -> bool {
        /// The types a nesting stands for (Archi's `NestedElementsChecker`).
        const NESTING: [&str; 6] = [
            "CompositionRelationship",
            "SpecializationRelationship",
            "AggregationRelationship",
            "AssignmentRelationship",
            "RealizationRelationship",
            "AccessRelationship",
        ];
        fn related(m: &Model) -> HashSet<(&str, &str)> {
            m.relationships().filter(|r| NESTING.contains(&r.kind.as_str())).flat_map(|r| [(&*r.source, &*r.target), (&*r.target, &*r.source)]).collect()
        }
        let now = related(at.model);
        let mut nested = Vec::new();
        for d in at.model.diagrams() {
            walk_objects(&d.children, &mut |parent| {
                for child in &parent.children {
                    let (Some(p), Some(c)) = (parent.archimate_element.as_deref(), child.archimate_element.as_deref()) else { continue };
                    if p != c && !now.contains(&(p, c)) {
                        nested.push((parent.common.id.as_str(), child.common.id.as_str(), p, c));
                    }
                }
            });
        }
        if nested.is_empty() {
            return false;
        }
        let before = [OURS, THEIRS].map(|side| (side, related(self.model(side))));
        let mut again = false;
        for (parent, child, p, c) in nested {
            let child = self.node(child);
            // As it is on one of the sides already: not the merge's doing.
            let related = |related: bool| before.iter().any(|(side, pairs)| pairs.contains(&(p, c)) == related && self.is_in(*side, child, parent));
            if related(true) && !related(false) {
                let mut conflict = self.conflict(MergeConflictKind::Nesting, child, Some(ComparedField::Parent), None);
                self.tell_places(&mut conflict, child);
                conflict.default = MergeChoice::Both;
                let choice = self.decide_later(conflict);
                again |= choice != MergeChoice::Both && self.place_as(child, choice.side());
            }
        }
        again
    }
}

/// What both sides added, it seems: elements and views of one type and name, folders of one name in the
/// same folder, relationships between the same concepts. Found by the matcher of the import (61).
fn duplicates(base: &Model, ours: &Model, theirs: &Model) -> Vec<MergeConflict> {
    let old = candidates(base, None);
    let (mut mine, mut others) = (candidates(ours, None), candidates(theirs, None));
    let ids = |list: &[crate::import_review::matching::Candidate]| list.iter().map(|c| c.id.to_string()).collect::<HashSet<_>>();
    let (old, here, there) = (ids(&old), ids(&mine), ids(&others));
    // Of what is not new only the folders, to know where a new one is.
    mine.retain(|c| c.object == ComparedKind::Folder || !(old.contains(c.id) || there.contains(c.id)));
    others.retain(|c| c.object == ComparedKind::Folder || !(old.contains(c.id) || here.contains(c.id)));
    let Ok(matching) = match_up(&others, &mine, &ReviewOptions { by_name: true, ..Default::default() }) else { return Vec::new() };
    let types: HashMap<&str, &str> = mine.iter().filter(|c| c.object != ComparedKind::View && !c.kind.is_empty()).map(|c| (c.id, c.kind)).collect();
    let known = |id: &String, other: &HashSet<String>| old.contains(id) || other.contains(id);
    let mut found = matching.matches;
    found.retain(|m| m.imported != m.existing && !known(&m.existing, &there) && !known(&m.imported, &here));
    let conflict = |m: crate::import_review::ImportMatch| {
        let (first, second) = if m.existing < m.imported { (&m.existing, &m.imported) } else { (&m.imported, &m.existing) };
        let value = |id: &str| MergeValue { text: m.name.clone(), id: Some(id.to_string()) };
        MergeConflict {
            id: format!("duplicate:{first}:{second}"),
            kind: MergeConflictKind::Duplicate,
            object: m.object,
            object_type: types.get(m.existing.as_str()).map(|kind| kind.to_string()),
            view: None,
            field: None,
            key: None,
            base: MergeValue::default(),
            ours: value(&m.existing),
            theirs: value(&m.imported),
            about: vec![ObjectName { id: m.imported, name: m.name.clone() }],
            about_count: 1,
            object_id: m.existing,
            name: m.name,
            violation: None,
            default: MergeChoice::Both,
            chosen: MergeChoice::Both,
            decided: false,
            information: true,
        }
    };
    found.into_iter().map(conflict).collect()
}

/// Give objects other ids, and all that refers to them.
fn rename_ids(m: &mut Model, renamed: &HashMap<String, String>) {
    fn figures(list: &mut [DiagramObject], new: &dyn Fn(&mut String)) {
        for o in list {
            o.archimate_element.iter_mut().for_each(new);
            o.common.extra_attrs.iter_mut().filter(|(k, _)| k == "model").for_each(|(_, v)| new(v));
            o.source_connections.iter_mut().filter_map(|c| c.archimate_relationship.as_mut()).for_each(new);
            figures(&mut o.children, new);
        }
    }
    fn folders(list: &mut [Folder], new: &dyn Fn(&mut String)) {
        for f in list {
            new(&mut f.common.id);
            for item in &mut f.items {
                match item {
                    Item::Element(e) => new(&mut e.common.id),
                    Item::Relationship(r) => [&mut r.common.id, &mut r.source, &mut r.target].into_iter().for_each(new),
                    Item::Diagram(d) => {
                        new(&mut d.common.id);
                        figures(&mut d.children, new);
                    }
                    Item::Other(_) => {}
                }
            }
            folders(&mut f.folders, new);
        }
    }
    folders(&mut m.folders, &|id| {
        if let Some(new) = renamed.get(id.as_str()) {
            id.clone_from(new);
        }
    });
}
