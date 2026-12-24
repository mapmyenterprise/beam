//! Which imported object is which object of the open model: by id, and if the user asks for it by a
//! property that serves as an external key, by type and name, and by what a relationship connects.
//! Similar names are only suggested.
//!
//! Every step looks things up in a map, so the time grows with the size of the models.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::compare::ComparedKind;
use crate::importer::{item_common, item_kind};
use crate::model::*;

use super::{ConflictKind, ConflictOutcome, ImportConflict, ImportMatch, MatchReason, MatchSuggestion, ObjectName, ReviewError, ReviewOptions, SimilarName};

/// Objects a conflict or a suggestion names.
const NAMED: usize = 10;
const SUGGESTED: usize = 3;
/// From this similarity (percent) on a name is suggested.
const SIMILAR: u32 = 60;
/// Of a name's parts the rarest are looked up, and of the names with such a part the first ones: a
/// search among all names would take minutes in a large model.
const PARTS_ASKED: usize = 4;
const NAMES_PER_PART: usize = 64;
/// Characters of a name that count for the similarity.
const NAME_LENGTH: usize = 200;

/// An object that can be matched.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Candidate<'m> {
    pub id: &'m str,
    pub object: ComparedKind,
    /// The type of a concept, the type of a top-level folder, `""` for the others.
    pub kind: &'m str,
    pub name: &'m str,
    /// The value of the property that serves as the key.
    pub key: Option<&'m str>,
    pub ends: Option<(&'m str, &'m str)>,
    /// The folder around it (folders only).
    pub parent: Option<&'m str>,
}

/// The folders, concepts and views of a model, a folder before what is in it.
pub(crate) fn candidates<'m>(model: &'m Model, key: Option<&str>) -> Vec<Candidate<'m>> {
    fn walk<'m>(folders: &'m [Folder], parent: Option<&'m str>, key: Option<&str>, out: &mut Vec<Candidate<'m>>) {
        for f in folders {
            let (id, name) = (f.common.id.as_str(), f.common.name.as_deref().unwrap_or_default());
            out.push(Candidate { id, object: ComparedKind::Folder, kind: f.kind.as_deref().unwrap_or_default(), name, key: None, ends: None, parent });
            for item in &f.items {
                let Some(c) = item_common(item) else { continue };
                let (object, ends) = match item {
                    Item::Element(_) => (ComparedKind::Element, None),
                    Item::Relationship(r) => (ComparedKind::Relationship, Some((r.source.as_str(), r.target.as_str()))),
                    _ => (ComparedKind::View, None),
                };
                let value = key.and_then(|key| c.properties.iter().find(|p| p.key.as_deref() == Some(key))?.value.as_deref());
                out.push(Candidate {
                    id: &c.id,
                    object,
                    kind: item_kind(item),
                    name: c.name.as_deref().unwrap_or_default(),
                    key: value.filter(|v| !v.trim().is_empty()),
                    ends,
                    parent: None,
                });
            }
            walk(&f.folders, Some(id), key, out);
        }
    }
    let mut out = Vec::new();
    walk(&model.folders, None, key, &mut out);
    out
}

#[derive(Default)]
pub(crate) struct Matching {
    /// Imported id -> the id of the same object in the open model, where they are not the same.
    pub renamed: HashMap<String, String>,
    pub matches: Vec<ImportMatch>,
    /// Concepts and views with the same id.
    pub by_id: u32,
    pub conflicts: Vec<ImportConflict>,
    pub suggestions: Vec<MatchSuggestion>,
}

struct Matcher<'m> {
    here: &'m [Candidate<'m>],
    by_id: HashMap<&'m str, usize>,
    /// Object here -> the imported one that is the same.
    claimed: HashMap<usize, &'m str>,
    /// Imported id -> place here.
    found: HashMap<&'m str, usize>,
    out: Matching,
}

fn conflict(kind: ConflictKind, c: &Candidate) -> ImportConflict {
    ImportConflict {
        name: (!c.name.is_empty()).then(|| c.name.to_string()),
        object_type: (!c.kind.is_empty()).then(|| c.kind.to_string()),
        ..ImportConflict::new(kind, ConflictOutcome::AddedAsNew, c.object, c.id)
    }
}

impl<'m> Matcher<'m> {
    fn take(&mut self, c: &Candidate<'m>, at: usize, reason: MatchReason) {
        let existing = self.here[at].id;
        self.claimed.insert(at, c.id);
        self.found.insert(c.id, at);
        if existing != c.id {
            self.out.renamed.insert(c.id.into(), existing.into());
        }
        self.out.matches.push(ImportMatch { imported: c.id.into(), existing: existing.into(), object: c.object, name: name_of(c), reason });
    }

    /// Match `c` with the only one of `places`; several, or one that is taken, are a conflict.
    fn take_only(&mut self, c: &Candidate<'m>, places: &[usize], reason: MatchReason) {
        let names = |places: &[usize]| places.iter().take(NAMED).map(|p| ObjectName { id: self.here[*p].id.into(), name: name_of(&self.here[*p]) }).collect();
        match places {
            [] => {}
            [at] if self.here[*at].kind != c.kind => {
                let existing = Some(self.here[*at].id.to_string());
                self.out.conflicts.push(ImportConflict { existing, ..conflict(ConflictKind::DifferentType, c) });
            }
            [at] => match self.claimed.get(at) {
                Some(other) => {
                    let needs = vec![ObjectName { id: other.to_string(), name: None }];
                    let existing = Some(self.here[*at].id.to_string());
                    self.out.conflicts.push(ImportConflict { existing, needs, ..conflict(ConflictKind::DuplicateMatch, c) });
                }
                None => self.take(c, *at, reason),
            },
            several => {
                let conflict = ImportConflict { needs: names(several), parts: several.len() as u32, ..conflict(ConflictKind::AmbiguousMatch, c) };
                self.out.conflicts.push(conflict);
            }
        }
    }
}

fn name_of(c: &Candidate) -> Option<String> {
    (!c.name.is_empty()).then(|| c.name.to_string())
}

/// What two objects have in common when they are the same: the sort, the type and a text.
type KeyOf<'m> = fn(&Candidate<'m>) -> Option<(ComparedKind, &'m str, &'m str)>;

/// Match `imported` with `here`. Ids in `imported` that come again are passed over.
pub(crate) fn match_up<'m>(imported: &'m [Candidate<'m>], here: &'m [Candidate<'m>], options: &ReviewOptions) -> Result<Matching, ReviewError> {
    let mut by_id = HashMap::new();
    for (i, c) in here.iter().enumerate() {
        by_id.entry(c.id).or_insert(i);
    }
    let mut m = Matcher { here, by_id, claimed: HashMap::new(), found: HashMap::new(), out: Matching::default() };
    let mut met = HashSet::new();
    let mut left: Vec<&Candidate> = imported.iter().filter(|c| !c.id.is_empty() && met.insert(c.id)).collect();
    let theirs: HashMap<&str, &Candidate> = left.iter().map(|c| (c.id, *c)).collect();

    let confirmed: HashSet<&str> = options.confirmed.iter().map(|p| p.imported.as_str()).collect();
    left.retain(|c| {
        let same = m.by_id.get(c.id).copied().filter(|at| !confirmed.contains(c.id) && here[*at].object == c.object && here[*at].kind == c.kind);
        if let Some(at) = same {
            m.claimed.insert(at, c.id);
            m.found.insert(c.id, at);
            m.out.by_id += u32::from(c.object != ComparedKind::Folder);
        }
        same.is_none()
    });
    for pair in &options.confirmed {
        let c = *theirs.get(pair.imported.as_str()).ok_or_else(|| ReviewError::UnknownMatch { id: pair.imported.clone() })?;
        let at = m.by_id.get(pair.existing.as_str()).copied().filter(|at| here[*at].object == c.object);
        m.take_only(c, &[at.ok_or_else(|| ReviewError::UnknownMatch { id: pair.existing.clone() })?], MatchReason::Confirmed);
    }
    let apart: HashSet<&str> = options.apart.iter().map(String::as_str).chain(confirmed).collect();
    left.retain(|c| !apart.contains(c.id));

    let places = |key: KeyOf<'m>| {
        let mut out: HashMap<_, Vec<usize>> = HashMap::new();
        for (i, c) in here.iter().enumerate() {
            if let Some(key) = key(c) {
                out.entry(key).or_default().push(i);
            }
        }
        out
    };
    let mut steps: Vec<(MatchReason, KeyOf<'m>)> = Vec::new();
    if options.key_property.is_some() {
        steps.push((MatchReason::Property, |c| Some((c.object, "", c.key?))));
    }
    if options.by_name {
        steps.push((MatchReason::Name, |c| {
            let named = matches!(c.object, ComparedKind::Element | ComparedKind::View) && !c.name.trim().is_empty();
            named.then_some((c.object, c.kind, c.name))
        }));
    }
    for (reason, key) in steps.iter().copied() {
        let places = places(key);
        left.retain(|c| {
            let conflicts = m.out.conflicts.len();
            if let Some(found) = key(c).and_then(|k| places.get(&k)) {
                m.take_only(c, found, reason);
            }
            // What is undecided for one reason is not decided by a weaker one.
            !m.found.contains_key(c.id) && m.out.conflicts.len() == conflicts
        });
    }
    if options.by_name {
        match_folders(&mut m, &left);
    }
    if !steps.is_empty() || !options.confirmed.is_empty() {
        match_ends(&mut m, &left, &theirs);
    }
    if options.similar_names {
        suggest(&mut m, &left);
    }
    Ok(m.out)
}

/// User folders with the same name in the same folder.
fn match_folders<'m>(m: &mut Matcher<'m>, left: &[&Candidate<'m>]) {
    let here = m.here;
    let mut places: HashMap<(Option<&str>, &str), usize> = HashMap::new();
    let mut tops: HashMap<&str, usize> = HashMap::new();
    for (i, c) in here.iter().enumerate().filter(|(_, c)| c.object == ComparedKind::Folder) {
        if c.kind.is_empty() {
            places.entry((c.parent, c.name)).or_insert(i);
        } else {
            tops.entry(c.kind).or_insert(i);
        }
    }
    let mut top_of: HashMap<&str, &str> = HashMap::new();
    for c in left.iter().filter(|c| c.object == ComparedKind::Folder) {
        if !c.kind.is_empty() {
            top_of.extend(tops.get(c.kind).map(|at| (c.id, here[*at].id)));
            continue;
        }
        let Some(parent) = c.parent else { continue };
        let Some(parent) = m.found.get(parent).map(|at| here[*at].id).or_else(|| top_of.get(parent).copied()) else { continue };
        if let Some(at) = places.get(&(Some(parent), c.name)).filter(|at| !m.claimed.contains_key(at)) {
            m.take(c, *at, MatchReason::Folder);
        }
    }
}

/// Relationships of the same type and name between the same two concepts. One that starts or ends at
/// another relationship waits until that one is decided.
fn match_ends<'m>(m: &mut Matcher<'m>, left: &[&Candidate<'m>], theirs: &HashMap<&'m str, &Candidate<'m>>) {
    let here = m.here;
    let mut places: HashMap<(&str, &str, &str, &str), Vec<usize>> = HashMap::new();
    for (i, c) in here.iter().enumerate().rev() {
        if let Some((source, target)) = c.ends.filter(|_| !m.claimed.contains_key(&i)) {
            places.entry((c.kind, source, target, c.name)).or_default().push(i);
        }
    }
    let mut undecided: HashSet<&str> = left.iter().filter(|c| c.ends.is_some()).map(|c| c.id).collect();
    let mut waiting: HashMap<&str, Vec<&Candidate>> = HashMap::new();
    let mut todo: Vec<&Candidate> = left.iter().rev().filter(|c| c.ends.is_some()).copied().collect();
    while let Some(c) = todo.pop() {
        let (source, target) = c.ends.expect("a relationship");
        if let Some(end) = [source, target].into_iter().find(|end| undecided.contains(end)) {
            if end != c.id {
                waiting.entry(end).or_default().push(c);
            }
            continue;
        }
        // An imported end is what it was matched with; one that is not imported means the object here.
        let end = |id: &'m str| match m.found.get(id) {
            Some(at) => Some(here[*at].id),
            None => (!theirs.contains_key(id)).then_some(id),
        };
        if let (Some(source), Some(target)) = (end(source), end(target)) {
            if let Some(at) = places.get_mut(&(c.kind, source, target, c.name)).and_then(Vec::pop) {
                m.take(c, at, MatchReason::Ends);
            }
        }
        undecided.remove(c.id);
        todo.extend(waiting.remove(c.id).unwrap_or_default());
    }
}

// ───────────────────────── similar names ─────────────────────────

/// A name as it is compared: its words in lower case, its parts of three characters (sorted), and its
/// digits: "Server 1" and "Server 2" are two things.
struct Spelling {
    words: String,
    parts: Vec<u64>,
    digits: String,
}

impl Spelling {
    fn of(name: &str) -> Spelling {
        let mut words = String::from(" ");
        for c in name.chars().take(NAME_LENGTH).flat_map(char::to_lowercase) {
            if c.is_alphanumeric() {
                words.push(c);
            } else if !words.ends_with(' ') {
                words.push(' ');
            }
        }
        if !words.ends_with(' ') {
            words.push(' ');
        }
        let chars: Vec<u64> = words.chars().map(|c| c as u64).collect();
        let mut parts: Vec<u64> = chars.windows(3).map(|w| w[0] << 42 | w[1] << 21 | w[2]).collect();
        parts.sort_unstable();
        parts.dedup();
        let digits = words.chars().filter(char::is_ascii_digit).collect();
        Spelling { words, parts, digits }
    }

    /// In percent: what the two have in common (Dice).
    fn similarity(&self, other: &Spelling) -> u32 {
        if self.words == other.words {
            return 100;
        }
        if self.digits != other.digits || self.parts.len() + other.parts.len() == 0 {
            return 0;
        }
        let (mut a, mut b, mut common) = (0, 0, 0);
        while a < self.parts.len() && b < other.parts.len() {
            match self.parts[a].cmp(&other.parts[b]) {
                std::cmp::Ordering::Less => a += 1,
                std::cmp::Ordering::Greater => b += 1,
                std::cmp::Ordering::Equal => (a, b, common) = (a + 1, b + 1, common + 1),
            }
        }
        // Not quite the same, however much they have in common.
        (200 * common / (self.parts.len() + other.parts.len())).min(99) as u32
    }
}

/// For elements that were not matched, elements here with the same type and a similar name.
fn suggest(m: &mut Matcher, left: &[&Candidate]) {
    let element = |c: &Candidate| c.object == ComparedKind::Element && c.name.chars().any(char::is_alphanumeric);
    let asked: Vec<&&Candidate> = left.iter().filter(|c| element(c) && !m.found.contains_key(c.id)).collect();
    if asked.is_empty() {
        return;
    }
    let mut spellings: BTreeMap<usize, Spelling> = BTreeMap::new();
    let mut same: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
    // How many names have a part, and the first of them.
    let mut with: HashMap<(&str, u64), (usize, Vec<usize>)> = HashMap::new();
    for (i, c) in m.here.iter().enumerate().filter(|(i, c)| element(c) && !m.claimed.contains_key(i)) {
        let spelling = Spelling::of(c.name);
        for part in &spelling.parts {
            let (count, names) = with.entry((c.kind, *part)).or_default();
            *count += 1;
            if names.len() < NAMES_PER_PART {
                names.push(i);
            }
        }
        spellings.insert(i, spelling);
    }
    for (i, s) in &spellings {
        let names = same.entry((m.here[*i].kind, &s.words)).or_default();
        if names.len() < NAMES_PER_PART {
            names.push(*i);
        }
    }
    for c in asked {
        let spelling = Spelling::of(c.name);
        let mut parts: Vec<&(usize, Vec<usize>)> = spelling.parts.iter().filter_map(|p| with.get(&(c.kind, *p))).collect();
        parts.sort_unstable_by_key(|(count, _)| *count);
        let mut near: Vec<usize> = parts.iter().take(PARTS_ASKED).flat_map(|(_, names)| names.iter().copied()).collect();
        near.extend(same.get(&(c.kind, spelling.words.as_str())).into_iter().flatten());
        near.sort_unstable();
        near.dedup();
        let mut similar: Vec<(u32, usize)> = near.into_iter().map(|i| (spelling.similarity(&spellings[&i]), i)).filter(|(s, _)| *s >= SIMILAR).collect();
        similar.sort_unstable_by_key(|(s, i)| (std::cmp::Reverse(*s), *i));
        similar.truncate(SUGGESTED);
        if !similar.is_empty() {
            let similar = similar.into_iter().map(|(percent, i)| SimilarName { id: m.here[i].id.into(), name: m.here[i].name.into(), percent }).collect();
            m.out.suggestions.push(MatchSuggestion { imported: c.id.into(), name: c.name.into(), object_type: c.kind.into(), similar });
        }
    }
}
