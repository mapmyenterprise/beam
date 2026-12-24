//! The imported model made fit for the open one before the import: matched objects get the id they
//! have here, and an id that is used twice, or by something else here, a new one.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use crate::compare::ComparedKind;
use crate::importer::{derived_id, each_object, each_view, item_common_mut, item_kind, with_own_figure_ids, Choices, ImportOptions};
use crate::model::*;

use super::matching::{candidates, match_up};
use super::{ConflictKind, ConflictOutcome, ImportConflict, ImportMatch, ImportSource, MatchSuggestion, ReviewError, ReviewOptions};

#[derive(Debug, Clone, Default)]
pub(crate) struct Prepared {
    /// `None`: the file's model as it is.
    pub model: Option<Model>,
    pub options: ImportOptions,
    /// Ids (in `model`) of what cannot come in.
    pub blocked: HashSet<String>,
    /// An id in `model` -> the one in the file, where they are not the same.
    pub originals: HashMap<String, String>,
    pub matches: Vec<ImportMatch>,
    pub matched_by_id: u32,
    pub suggestions: Vec<MatchSuggestion>,
    pub conflicts: Vec<ImportConflict>,
}

impl Prepared {
    /// What is merged.
    pub fn model<'m>(&'m self, source: &'m ImportSource) -> &'m Model {
        match (&self.model, source) {
            (Some(model), _) | (None, ImportSource::Model(model) | ImportSource::OpenExchange(model)) => model,
            (None, ImportSource::Csv(_)) => unreachable!("CSV rows are always made a model"),
        }
    }

    pub fn choices(&self) -> Choices {
        Choices { lenient: true, objects: self.blocked.clone(), ..Default::default() }
    }

    /// Conflicts of the importer with the ids of the file.
    pub fn told(&self, mut conflicts: Vec<ImportConflict>) -> Vec<ImportConflict> {
        for c in &mut conflicts {
            if let Some(original) = self.originals.get(&c.id).filter(|_| c.imported.is_none()) {
                c.imported = Some(original.clone());
            }
            for n in &mut c.needs {
                if let Some(original) = self.originals.get(&n.id) {
                    n.id = original.clone();
                }
            }
        }
        conflicts
    }
}

/// What the ids of the open model stand for: the type of a concept, `None` for a figure or the model.
fn known(target: &Model) -> HashMap<&str, Option<(ComparedKind, &str)>> {
    let mut out = HashMap::from([(target.common.id.as_str(), None)]);
    for f in target.all_folders() {
        out.insert(&f.common.id, Some((ComparedKind::Folder, f.kind.as_deref().unwrap_or_default())));
        for item in &f.items {
            let Some(id) = item.id() else { continue };
            out.insert(id, Some(sort(item)));
            if let Item::Diagram(d) = item {
                crate::edit::walk_objects(&d.children, &mut |o| {
                    out.entry(&o.common.id).or_insert(None);
                    for c in &o.source_connections {
                        out.entry(&c.common.id).or_insert(None);
                    }
                });
            }
        }
    }
    out
}

fn sort(item: &Item) -> (ComparedKind, &str) {
    let object = match item {
        Item::Element(_) => ComparedKind::Element,
        Item::Relationship(_) => ComparedKind::Relationship,
        Item::Diagram(_) => ComparedKind::View,
        Item::Other(_) => ComparedKind::Other,
    };
    (object, item_kind(item))
}

/// An imported folder or item, in the order [`each_id`] meets them.
enum Entry<'m> {
    Folder(&'m Folder),
    Item(&'m Item),
}

impl<'m> Entry<'m> {
    fn id(&self) -> &'m str {
        match self {
            Entry::Folder(f) => &f.common.id,
            Entry::Item(i) => i.id().unwrap_or_default(),
        }
    }
}

fn entries<'m>(folders: &'m [Folder], out: &mut Vec<Entry<'m>>) {
    for f in folders {
        out.push(Entry::Folder(f));
        out.extend(f.items.iter().map(Entry::Item));
        entries(&f.folders, out);
    }
}

fn each_id(folders: &mut [Folder], f: &mut dyn FnMut(&mut String)) {
    for folder in folders {
        f(&mut folder.common.id);
        for item in &mut folder.items {
            match item {
                Item::Other(n) => {
                    let mut id = n.attr("id").unwrap_or_default().to_string();
                    let before = id.clone();
                    f(&mut id);
                    if id != before {
                        n.set_attr("id", id);
                    }
                }
                item => f(&mut item_common_mut(item).expect("a concept or view").id),
            }
        }
        each_id(&mut folder.folders, f);
    }
}

/// `imported` ready to be merged into `target`.
pub(super) fn model(target: &Model, imported: &Model, options: &ReviewOptions) -> Result<Prepared, ReviewError> {
    let key = options.key_property.as_deref();
    let (theirs, ours) = (candidates(imported, key), candidates(target, key));
    let matching = match_up(&theirs, &ours, options)?;
    let mut out = Prepared {
        options: ImportOptions { update: options.update, update_all: options.update_all },
        matches: matching.matches,
        matched_by_id: matching.by_id,
        suggestions: matching.suggestions,
        conflicts: matching.conflicts,
        ..Default::default()
    };
    out.originals.extend(matching.renamed.iter().map(|(imported, existing)| (existing.clone(), imported.clone())));

    let known = known(target);
    let mut list = Vec::new();
    entries(&imported.folders, &mut list);
    let taken = std::cell::LazyCell::new(|| list.iter().map(Entry::id).collect::<HashSet<&str>>());
    // The new id of each entry, and what refers to an id then means (the first that has it).
    let mut own: Vec<Option<String>> = Vec::with_capacity(list.len());
    let mut renamed: HashMap<String, String> = HashMap::new();
    let mut met: HashSet<&str> = HashSet::new();
    for (n, entry) in list.iter().enumerate() {
        let id = entry.id();
        let first = !id.is_empty() && met.insert(id);
        if let Some(existing) = matching.renamed.get(id).filter(|_| first) {
            renamed.insert(id.to_string(), existing.clone());
            own.push(Some(existing.clone()));
            continue;
        }
        let fits = match (entry, known.get(id)) {
            (_, None) => true,
            (Entry::Folder(f), Some(here)) => *here == Some((ComparedKind::Folder, f.kind.as_deref().unwrap_or_default())),
            (Entry::Item(item), Some(here)) => *here == Some(sort(item)),
        };
        if first && fits {
            own.push(None);
            continue;
        }
        let new =
            derived_id(&[&target.common.id, "import", id, &n.to_string()], |x| taken.contains(x) || known.contains_key(x) || out.originals.contains_key(x));
        out.originals.insert(new.clone(), id.to_string());
        if first {
            renamed.insert(id.to_string(), new.clone());
        }
        let conflict = match entry {
            Entry::Folder(f) => (!id.is_empty()).then(|| ImportConflict {
                name: f.common.name.clone(),
                ..ImportConflict::new(ConflictKind::IdTaken, ConflictOutcome::NewId, ComparedKind::Folder, &new)
            }),
            Entry::Item(_) if id.is_empty() => None,
            Entry::Item(item) => {
                out.blocked.insert(new.clone());
                let kind = if first { ConflictKind::DifferentType } else { ConflictKind::DuplicateMatch };
                Some(ImportConflict::of(kind, ConflictOutcome::LeftOut, item))
            }
        };
        out.conflicts.extend(conflict.map(|c| ImportConflict { id: new.clone(), imported: Some(id.to_string()), existing: Some(id.to_string()), ..c }));
        own.push(Some(new));
    }

    if own.iter().any(Option::is_some) {
        let mut model = imported.clone();
        let mut own = own.into_iter();
        each_id(&mut model.folders, &mut |id| {
            if let Some(new) = own.next().flatten() {
                *id = new;
            }
        });
        let refer = |id: &mut String| {
            if let Some(new) = renamed.get(id) {
                *id = new.clone();
            }
        };
        each_relationship(&mut model.folders, &mut |r| {
            refer(&mut r.source);
            refer(&mut r.target);
        });
        each_view(&mut model.folders, &mut |d| {
            each_object(&mut d.children, &mut |o| {
                o.archimate_element.iter_mut().for_each(refer);
                if o.kind == "DiagramModelReference" {
                    o.common.extra_attrs.iter_mut().filter(|(k, _)| k == "model").for_each(|(_, v)| refer(v));
                }
                o.source_connections.iter_mut().filter_map(|c| c.archimate_relationship.as_mut()).for_each(refer);
            });
        });
        out.model = Some(model);
    }
    if let Cow::Owned(own) = with_own_figure_ids(target, out.model.as_ref().unwrap_or(imported)) {
        out.model = Some(own);
    }
    Ok(out)
}

fn each_relationship(folders: &mut [Folder], f: &mut dyn FnMut(&mut Relationship)) {
    for folder in folders {
        for item in &mut folder.items {
            if let Item::Relationship(r) = item {
                f(r);
            }
        }
        each_relationship(&mut folder.folders, f);
    }
}
