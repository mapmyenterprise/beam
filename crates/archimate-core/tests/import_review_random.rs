//! Import with a review (backlog 61), property tests: random models, random options, random decisions
//! and mangled files. Whatever is decided, the result is a model Archi would open: every reference
//! leads somewhere and no relationship breaks a rule that did not before. Rejecting everything
//! changes nothing, accepting everything is Archi's import, and one undo takes all of it back.

mod common;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use archimate_core::compare::{ComparedKind, ObjectChangeKind};
use archimate_core::csv_import::CsvFiles;
use archimate_core::edit::{diff, Editor};
use archimate_core::import_review::{ImportReview, ImportSelection, ImportSource, MatchPair, RejectRule, RejectedField, ReviewError, ReviewOptions};
use archimate_core::importer::{import_model, ImportOptions};
use archimate_core::{from_archimate_xml, to_archimate_xml, DiagramObject, Folder, Item, Model, Property};
use common::{step, Rng, FIXTURES};

fn objects<'m>(list: &'m [DiagramObject], out: &mut Vec<&'m DiagramObject>) {
    for o in list {
        out.push(o);
        objects(&o.children, out);
    }
}

/// What is wrong in a model: ids used twice, references to nothing, relationships Archi refuses.
fn faults(m: &Model) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut kinds: HashMap<&str, &str> = HashMap::from([(m.common.id.as_str(), "model")]);
    let add = |id: &str, out: &mut HashSet<String>, fresh: bool| {
        if !fresh || id.is_empty() {
            out.insert(format!("id {id} twice"));
        }
    };
    for f in m.all_folders() {
        add(&f.common.id, &mut out, kinds.insert(&f.common.id, "folder").is_none());
        for i in &f.items {
            let kind = match i {
                Item::Element(_) => "element",
                Item::Relationship(_) => "relationship",
                Item::Diagram(_) => "view",
                Item::Other(_) => "other",
            };
            let id = i.id().unwrap_or_default();
            add(id, &mut out, kinds.insert(id, kind).is_none());
        }
    }
    let profiles: HashSet<&str> = m.common.extra_children.iter().filter(|n| n.name == "profile").filter_map(|n| n.attr("id")).collect();
    if profiles.len() < m.common.extra_children.iter().filter(|n| n.name == "profile").count() {
        out.insert("two specializations with one id".into());
    }
    let commons = m.elements().map(|e| &e.common).chain(m.relationships().map(|r| &r.common));
    for c in commons {
        let links = c.extra_attrs.iter().filter(|(k, _)| k == "profiles").flat_map(|(_, v)| v.split_whitespace());
        out.extend(links.filter(|p| !profiles.contains(p)).map(|p| format!("{} has no specialization {p}", c.id)));
    }
    for r in m.relationships() {
        for end in [&r.source, &r.target] {
            if !matches!(kinds.get(end.as_str()), Some(&("element" | "relationship"))) {
                out.insert(format!("{} ends at {end}", r.common.id));
            }
        }
    }
    out.extend(archimate_core::rules::validate(m).into_iter().map(|i| format!("{} is not allowed", i.relationship_id)));
    let ends: HashMap<&str, (&str, &str)> = m.relationships().map(|r| (r.common.id.as_str(), (r.source.as_str(), r.target.as_str()))).collect();
    for d in m.diagrams() {
        let mut figures = Vec::new();
        objects(&d.children, &mut figures);
        let mut shows: HashMap<&str, &str> = HashMap::new();
        for o in &figures {
            add(&o.common.id, &mut out, kinds.insert(&o.common.id, "drawn").is_none());
            shows.insert(&o.common.id, o.archimate_element.as_deref().unwrap_or_default());
            for c in &o.source_connections {
                add(&c.common.id, &mut out, kinds.insert(&c.common.id, "drawn").is_none());
                shows.insert(&c.common.id, c.archimate_relationship.as_deref().unwrap_or_default());
            }
        }
        for o in &figures {
            if o.archimate_element.as_ref().is_some_and(|e| kinds.get(e.as_str()) != Some(&"element")) {
                out.insert(format!("{} shows {:?}", o.common.id, o.archimate_element));
            }
            let view = o.common.extra_attrs.iter().find(|(k, _)| k == "model" && o.kind == "DiagramModelReference");
            if view.is_some_and(|(_, v)| kinds.get(v.as_str()) != Some(&"view")) {
                out.insert(format!("{} refers to {view:?}", o.common.id));
            }
            for c in &o.source_connections {
                if !shows.contains_key(c.source.as_str()) || !shows.contains_key(c.target.as_str()) {
                    out.insert(format!("connection {} from {} to {}", c.common.id, c.source, c.target));
                }
                if let Some(r) = &c.archimate_relationship {
                    let shown = (shows.get(c.source.as_str()).copied().unwrap_or_default(), shows.get(c.target.as_str()).copied().unwrap_or_default());
                    if ends.get(r.as_str()) != Some(&shown) {
                        out.insert(format!("connection {} shows {r} between others", c.common.id));
                    }
                }
            }
        }
    }
    out
}

fn assert_sound(base: &Model, result: &Model, context: &str) {
    let (before, after) = (faults(base), faults(result));
    let new: Vec<&String> = after.difference(&before).collect();
    assert!(new.is_empty(), "{context}: {new:#?}");
    let xml = to_archimate_xml(result);
    assert_eq!(to_archimate_xml(&from_archimate_xml(&xml).unwrap()), xml, "{context}: saved and opened");
}

/// The same file; if not, the lines only one of them has.
#[track_caller]
fn same_file(a: &Model, b: &Model, context: &str) {
    let (a, b) = (to_archimate_xml(a), to_archimate_xml(b));
    let only = |a: &str, b: &str| {
        let b: HashSet<&str> = b.lines().collect();
        a.lines().filter(|l| !b.contains(l)).map(str::to_string).collect::<Vec<_>>()
    };
    assert!(a == b, "{context}: only the first: {:#?}, only the second: {:#?}", only(&a, &b), only(&b, &a));
}

/// Two models that have the same start and went their own ways.
fn pair(f: usize, seed: u64) -> (Model, Model, Rng) {
    let start = from_archimate_xml(FIXTURES[f]).unwrap();
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (f as u64 + 3));
    let mut sides = [seed, seed + 1000].map(|seed| Editor::new(start.clone(), seed));
    for ed in &mut sides {
        for _ in 0..rng.below(60) {
            step(ed, &mut rng);
        }
    }
    let [a, b] = sides.map(|ed| ed.model().clone());
    (a, b, rng)
}

/// Give everything in `m` another id, as if it came from somewhere else.
fn with_other_ids(m: &Model) -> Model {
    let ids: Vec<String> = common::pools(m).all.into_iter().map(|(id, ..)| id).collect();
    let mut xml = to_archimate_xml(m);
    for id in ids {
        xml = xml.replace(&id, &format!("x-{}", id.trim_start_matches("id-")));
    }
    from_archimate_xml(&xml).unwrap()
}

/// Break a file in ways nobody's program would.
fn mangle(m: &mut Model, foreign: &Model, rng: &mut Rng) {
    let mut ids: Vec<String> = common::pools(m).all.into_iter().chain(common::pools(foreign).all).map(|(id, ..)| id).collect();
    ids.extend(["".into(), "nowhere".into()]);
    let kinds = ["BusinessActor", "Junction", "Grouping", "Nonsense", "Node"];
    fn folders(list: &mut [Folder], f: &mut dyn FnMut(&mut Folder)) {
        for x in list {
            f(x);
            folders(&mut x.folders, f);
        }
    }
    fn figures(list: &mut [DiagramObject], f: &mut dyn FnMut(&mut DiagramObject)) {
        for x in list {
            f(x);
            figures(&mut x.children, f);
        }
    }
    let mut hit = |n: usize| (rng.below(12) == 0).then(|| rng.below(n));
    folders(&mut m.folders, &mut |f| {
        if let Some(i) = hit(ids.len()) {
            f.common.id = ids[i].clone();
        }
        if hit(1).is_some() {
            f.kind = [None, Some("business".into()), Some("nonsense".into())][hit(3).unwrap_or(0)].clone();
        }
        for item in &mut f.items {
            match item {
                Item::Element(e) => {
                    hit(ids.len()).into_iter().for_each(|i| e.common.id = ids[i].clone());
                    hit(kinds.len()).into_iter().for_each(|i| e.kind = kinds[i].into());
                }
                Item::Relationship(r) => {
                    hit(ids.len()).into_iter().for_each(|i| r.common.id = ids[i].clone());
                    hit(ids.len()).into_iter().for_each(|i| r.source = ids[i].clone());
                    hit(ids.len()).into_iter().for_each(|i| r.target = ids[i].clone());
                    hit(2).into_iter().for_each(|i| r.kind = ["CompositionRelationship", "NonsenseRelationship"][i].into());
                }
                Item::Diagram(d) => {
                    hit(ids.len()).into_iter().for_each(|i| d.common.id = ids[i].clone());
                    figures(&mut d.children, &mut |o| {
                        hit(ids.len()).into_iter().for_each(|i| o.common.id = ids[i].clone());
                        hit(ids.len()).into_iter().for_each(|i| o.archimate_element = Some(ids[i].clone()));
                        for c in &mut o.source_connections {
                            hit(ids.len()).into_iter().for_each(|i| c.common.id = ids[i].clone());
                            hit(ids.len()).into_iter().for_each(|i| c.source = ids[i].clone());
                            hit(ids.len()).into_iter().for_each(|i| c.target = ids[i].clone());
                            hit(ids.len()).into_iter().for_each(|i| c.archimate_relationship = Some(ids[i].clone()));
                        }
                    });
                }
                Item::Other(_) => {}
            }
        }
        if let Some(i) = hit(f.items.len().max(1)).filter(|i| *i < f.items.len()) {
            let again = f.items[i].clone();
            f.items.push(again);
        }
    });
}

fn some_options(rng: &mut Rng) -> ReviewOptions {
    let update = rng.below(3);
    ReviewOptions {
        source: "random.archimate".into(),
        update: update > 0,
        update_all: update > 1,
        by_name: rng.below(2) == 0,
        similar_names: rng.below(2) == 0,
        key_property: (rng.below(3) == 0).then(|| "p".to_string()),
        ..Default::default()
    }
}

fn some_selection(review: &ImportReview, rng: &mut Rng) -> ImportSelection {
    let mut s = ImportSelection::default();
    for c in &review.plan().comparison.changes {
        match rng.below(6) {
            0 => s.reject.push(c.id.clone()),
            1 => s.accept.push(c.id.clone()),
            2 if !c.fields.is_empty() => {
                let f = &c.fields[rng.below(c.fields.len())];
                s.fields.push(RejectedField { id: c.id.clone(), field: f.field, key: f.key.clone() });
            }
            _ => {}
        }
    }
    s.drawings = review.plan().comparison.views.iter().filter(|_| rng.below(4) == 0).map(|v| v.id.clone()).collect();
    if rng.below(3) == 0 {
        let objects = [ComparedKind::Folder, ComparedKind::Element, ComparedKind::Relationship, ComparedKind::View, ComparedKind::Figure];
        let changes = [ObjectChangeKind::Added, ObjectChangeKind::Changed, ObjectChangeKind::Moved];
        s.rules.push(RejectRule { object: Some(objects[rng.below(objects.len())]), change: (rng.below(2) == 0).then(|| changes[rng.below(3)]), field: None });
    }
    s
}

fn plan(target: &Model, source: &Model, options: ReviewOptions) -> ImportReview {
    ImportReview::new(target, Arc::new(ImportSource::Model(source.clone())), options, None, 5).unwrap()
}

/// Everything that must hold whatever is imported.
fn check(target: &Model, source: &Model, options: ReviewOptions, rng: &mut Rng, context: &str) {
    let review = plan(target, source, options);
    let all = review.decide(target, &ImportSelection::default()).unwrap();
    assert!(all.outcome.left_out.is_empty(), "{context}: {:?}", all.outcome.left_out);
    assert_sound(target, &all.model, &format!("{context}, all"));
    let nothing = ImportSelection { rules: vec![RejectRule::default()], ..Default::default() };
    let none = review.decide(target, &nothing).unwrap();
    assert!(diff(target, &none.model).is_empty(), "{context}, nothing: {:#?}", diff(target, &none.model));
    // The same decided object by object.
    let each = ImportSelection { reject: review.plan().comparison.changes.iter().map(|c| c.id.clone()).collect(), ..Default::default() };
    assert_same(target, &review.decide(target, &each).unwrap().model, &format!("{context}, each rejected"));

    let selection = some_selection(&review, rng);
    let context = format!("{context}, {selection:?}");
    let some = review.decide(target, &selection).unwrap();
    assert_sound(target, &some.model, &context);

    let mut ed = Editor::new(target.clone(), 9);
    let before = to_archimate_xml(ed.model());
    // Planned outside the editor: it looks again whether the plan still holds.
    let outcome = ed.apply_import(&review, &selection).unwrap();
    assert_eq!(outcome.left_out, some.outcome.left_out, "{context}");
    same_file(ed.model(), &some.model, &format!("{context}, applied"));
    assert!(ed.index_mismatches().is_empty(), "{context}: {:?}", ed.index_mismatches());
    if ed.version() > 0 {
        assert_eq!((ed.version(), ed.history().undo.as_deref()), (1, Some("Import Model: random.archimate")), "{context}");
        ed.undo().unwrap();
        assert!(to_archimate_xml(ed.model()) == before && *ed.model() == *target, "{context}: undo");
        ed.redo().unwrap();
        same_file(ed.model(), &some.model, &format!("{context}, redo"));
    }
}

fn assert_same(a: &Model, b: &Model, context: &str) {
    let ops = diff(a, b);
    assert!(ops.is_empty(), "{context}: {ops:#?}");
}

#[test]
fn whatever_is_decided_the_result_is_sound() {
    for f in 0..FIXTURES.len() {
        for seed in 1..=60 {
            let (a, b, mut rng) = pair(f, seed);
            let options = some_options(&mut rng);
            check(&a, &b, options, &mut rng, &format!("fixture {f}, seed {seed}"));
            let options = ReviewOptions { by_name: true, ..some_options(&mut rng) };
            check(&a, &with_other_ids(&b), options, &mut rng, &format!("fixture {f}, seed {seed}, other ids"));
        }
    }
}

#[test]
fn a_mangled_file_breaks_nothing() {
    for f in 0..FIXTURES.len() {
        for seed in 1..=120 {
            let (a, mut b, mut rng) = pair(f, seed);
            mangle(&mut b, &a, &mut rng);
            let options = some_options(&mut rng);
            check(&a, &b, options, &mut rng, &format!("mangled fixture {f}, seed {seed}"));
            // Archi's way: a result or an error, never a crash.
            let mut ed = Editor::new(a.clone(), 3);
            let _ = ed.import_model(&b, ImportOptions { update: rng.below(2) == 0, update_all: false });
        }
    }
}

/// Someone else works on between the plan and the decision: what they did stays, unless it is what the
/// user was asked about.
#[test]
fn a_model_that_moved_on_keeps_what_the_plan_did_not_show() {
    let (mut applied, mut refused) = (0, 0);
    for f in 0..FIXTURES.len() {
        for seed in 1..=100 {
            let (a, b, mut rng) = pair(f, seed);
            let mut ed = Editor::new(a, seed + 7);
            let review = ed.review_import(ImportSource::Model(b), some_options(&mut rng)).unwrap();
            let selection = if seed % 2 == 0 { some_selection(&review, &mut rng) } else { ImportSelection::default() };
            for _ in 0..1 + rng.below(3) {
                step(&mut ed, &mut rng);
            }
            let (now, context) = (ed.model().clone(), format!("moved on, fixture {f}, seed {seed}"));
            match ed.apply_import(&review, &selection) {
                Ok(_) => {
                    applied += 1;
                    assert_sound(&now, ed.model(), &context);
                    let asked: HashSet<&str> = review.plan().comparison.changes.iter().map(|c| c.id.as_str()).collect();
                    let elements: HashMap<&str, _> = ed.model().elements().map(|e| (e.common.id.as_str(), e)).collect();
                    for e in now.elements().filter(|e| !asked.contains(e.common.id.as_str())) {
                        assert_eq!(elements.get(e.common.id.as_str()), Some(&e), "{context}");
                    }
                    let added = elements.keys().filter(|id| now.element(id).is_none() && !asked.contains(*id));
                    assert_eq!(added.count(), 0, "{context}: an element nobody asked for");
                }
                Err(e) => {
                    refused += 1;
                    assert_eq!(e, ReviewError::Outdated);
                    assert!(*ed.model() == now);
                }
            }
        }
    }
    assert!(applied > 100 && refused > 5, "{applied} applied, {refused} refused");
}

#[test]
fn everything_accepted_is_archis_import() {
    let mut same = 0;
    for f in 0..FIXTURES.len() {
        for seed in 1..=60 {
            let (a, b, _) = pair(f, seed);
            for (update, update_all) in [(false, false), (true, false), (true, true)] {
                let review = plan(&a, &b, ReviewOptions { update, update_all, ..Default::default() });
                let archi = import_model(&a, &b, ImportOptions { update, update_all });
                let as_archi = review.decide(&a, &ImportSelection { as_archi: true, ..Default::default() });
                match archi {
                    Ok((model, status)) => {
                        let as_archi = as_archi.unwrap();
                        same_file(&as_archi.model, &model, "as Archi");
                        assert_eq!(as_archi.outcome.status, status.iter().map(|s| s.message()).collect::<Vec<_>>());
                        // What the plan calls a conflict may come out differently, all else may not.
                        if review.plan().conflicts.is_empty() && faults(&model).is_subset(&faults(&a)) {
                            let all = review.decide(&a, &ImportSelection::default()).unwrap();
                            same_file(&all.model, &model, &format!("fixture {f}, seed {seed}, {update} {update_all}"));
                            assert_eq!(all.outcome.status, as_archi.outcome.status);
                            same += 1;
                        }
                    }
                    Err(e) => assert_eq!(as_archi.unwrap_err(), ReviewError::Import { message: e.to_string() }),
                }
            }
        }
    }
    assert!(same > 300, "{same} of 540 without a conflict");
}

#[test]
fn a_foreign_copy_of_the_model_matches_as_a_whole() {
    for f in 0..FIXTURES.len() {
        for seed in 1..=20 {
            let (a, _, _) = pair(f, seed);
            // Where every name is there once, a copy with other ids is found again and changes nothing.
            let mut names = HashSet::new();
            let unique = a.elements().all(|e| names.insert((e.kind.clone(), e.common.name.clone())) && e.common.name.is_some())
                && a.diagrams().all(|d| names.insert(("view".into(), d.common.name.clone())));
            let review = plan(&a, &with_other_ids(&a), ReviewOptions { by_name: true, ..Default::default() });
            if unique {
                assert!(review.plan().comparison.changes.is_empty(), "fixture {f}, seed {seed}: {:#?}", review.plan().comparison.changes);
            }
        }
    }
}

#[test]
fn random_csv_files_are_sound_and_mangled_ones_end_in_words() {
    for f in 0..FIXTURES.len() {
        for seed in 1..=60 {
            let (a, b, mut rng) = pair(f, seed);
            let out = archimate_core::csv::export_csv(&b, &Default::default());
            let mut texts: Vec<String> = out.into_iter().map(|(_, text)| text).collect();
            if seed % 2 == 0 {
                // Swap ids and types somewhere in the files.
                let ids: Vec<String> = common::pools(&a).all.into_iter().chain(common::pools(&b).all).map(|(id, ..)| id).collect();
                for _ in 0..4 {
                    let (t, from, to) = (rng.below(texts.len()), rng.below(ids.len()), rng.below(ids.len()));
                    texts[t] = texts[t].replacen(&ids[from], [&ids[to], "", "nowhere"][rng.below(3)], 1);
                }
            }
            let mut texts = texts.into_iter();
            let files = CsvFiles { elements: texts.next(), relations: texts.next(), properties: texts.next() };
            let options = ReviewOptions { by_name: rng.below(2) == 0, ..Default::default() };
            let context = format!("CSV, fixture {f}, seed {seed}");
            match ImportReview::new(&a, Arc::new(ImportSource::Csv(files)), options, None, 5) {
                Ok(review) => {
                    let all = review.decide(&a, &ImportSelection::default()).unwrap();
                    assert_sound(&a, &all.model, &context);
                    let selection = some_selection(&review, &mut rng);
                    assert_sound(&a, &review.decide(&a, &selection).unwrap().model, &format!("{context}, {selection:?}"));
                    let none = review.decide(&a, &ImportSelection { rules: vec![RejectRule::default()], ..Default::default() }).unwrap();
                    assert_same(&a, &none.model, &format!("{context}, nothing"));
                }
                Err(e) => assert!(seed % 2 == 0, "{context}: {e}"),
            }
        }
    }
}

#[test]
fn random_confirmations_are_sound() {
    for f in 0..FIXTURES.len() {
        for seed in 1..=60 {
            let (mut a, b, mut rng) = pair(f, seed);
            let mut b = with_other_ids(&b);
            // Keys in both, some of them the same.
            for m in [&mut a, &mut b] {
                for folder in &mut m.folders {
                    for item in &mut folder.items {
                        if let Item::Element(e) = item {
                            e.common.properties.push(Property { key: Some("p".into()), value: Some(rng.below(30).to_string()) });
                        }
                    }
                }
            }
            let ids = |m: &Model| m.elements().map(|e| e.common.id.clone()).collect::<Vec<_>>();
            let (theirs, ours) = (ids(&b), ids(&a));
            let confirmed = (0..3).map(|_| MatchPair { imported: rng.pick(&theirs), existing: rng.pick(&ours) }).collect();
            let options = ReviewOptions { confirmed, apart: vec![rng.pick(&theirs)], ..some_options(&mut rng) };
            check(&a, &b, options, &mut rng, &format!("confirmed, fixture {f}, seed {seed}"));
        }
    }
}
