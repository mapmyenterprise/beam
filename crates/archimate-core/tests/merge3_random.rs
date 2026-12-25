//! Three-way merge (backlog 60) of random models: two sides change copies of one model, each with random
//! commands of the editor, then the merge has to keep what it promises whatever they did.

mod common;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use archimate_core::catalog::element_type;
use archimate_core::edit::{diff, Editor};
use archimate_core::ids::is_damaged;
use archimate_core::merge3::{merge, MergeChoice, MergeConflictKind, MergeDecisions, Merged};
use archimate_core::{from_archimate_xml, to_archimate_xml, DiagramObject, Folder, Item, Model, Property};
use common::{damage, faults, mangle, objects, pools, step, Rng, FIXTURES};

/// Starts per fixture; `BEAM_SEEDS=1-2000 cargo test --release --test merge3_random` looks longer.
fn seeds() -> std::ops::RangeInclusive<u64> {
    let given = std::env::var("BEAM_SEEDS").ok();
    let range = given.as_deref().and_then(|s| s.split_once('-')).and_then(|(from, to)| Some(from.parse().ok()?..=to.parse().ok()?));
    range.unwrap_or(1..=100)
}

/// A model as its file has it. An editor can hold what no file does: connections that end at each other in a
/// circle (backlog 178), and their ids in the lists of figures, which are gone after the second time.
fn as_file(m: &Model) -> Model {
    let again = |m: &Model| from_archimate_xml(&to_archimate_xml(m)).unwrap();
    Model { images: m.images.clone(), ..again(&again(m)) }
}

/// The file with every list of incoming connections sorted. A patch that takes a figure out and puts it in
/// again can leave the lists of the figures its connections end at in another order (about 1 in 3,000 here).
fn incoming_sorted(m: &Model) -> Model {
    fn sort(list: &mut [DiagramObject]) {
        for o in list {
            o.target_connections.sort_unstable();
            o.source_connections.iter_mut().for_each(|c| c.target_connections.sort_unstable());
            sort(&mut o.children);
        }
    }
    fn walk(folders: &mut [Folder]) {
        for f in folders {
            f.items.iter_mut().for_each(|i| {
                if let Item::Diagram(d) = i {
                    sort(&mut d.children)
                }
            });
            walk(&mut f.folders);
        }
    }
    let mut m = m.clone();
    walk(&mut m.folders);
    m
}

/// Does a connection end at itself, directly or over others (backlog 178)? A merge keeps one that is there,
/// a patch does not bring it.
fn has_circle(m: &Model) -> bool {
    let mut figures = Vec::new();
    m.diagrams().for_each(|d| objects(&d.children, &mut figures));
    let connections = figures.iter().flat_map(|o| &o.source_connections);
    let mut ends: BTreeMap<&str, [&str; 2]> = connections.map(|c| (c.common.id.as_str(), [c.source.as_str(), c.target.as_str()])).collect();
    // Take away what ends at no connection, again and again.
    loop {
        let free: Vec<&str> = ends.iter().filter(|(_, e)| !e.iter().any(|e| ends.contains_key(e))).map(|(id, _)| *id).collect();
        if free.is_empty() {
            return !ends.is_empty();
        }
        for id in free {
            ends.remove(id);
        }
    }
}

/// A base and what two sides made of it.
fn three(f: usize, seed: u64, most: usize) -> ([Model; 3], Rng) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (f as u64 + 11));
    let mut before = Editor::new(from_archimate_xml(FIXTURES[f]).unwrap(), seed + 5000);
    for _ in 0..rng.below(80) {
        step(&mut before, &mut rng);
    }
    let base = as_file(before.model());
    let p = pools(&base);
    let hot = [p.elements, p.user_folders, p.objects].map(|mut ids| (0..ids.len().min(3)).map(|_| ids.swap_remove(rng.below(ids.len()))).collect::<Vec<_>>());
    let [ours, theirs] = [seed, seed + 1000].map(|seed| {
        let mut ed = Editor::new(base.clone(), seed);
        for _ in 0..1 + rng.below(most) {
            step(&mut ed, &mut rng);
            touch(&mut ed, &mut rng);
            (0..3).for_each(|_| meet(&mut ed, &mut rng, &hot));
        }
        as_file(ed.model())
    });
    ([base, ours, theirs], rng)
}

/// Now and then a property or a text, which the random commands leave alone.
fn touch(ed: &mut Editor, rng: &mut Rng) {
    if rng.below(3) > 0 {
        return;
    }
    let p = pools(ed.model());
    // Not figures: Archi has no texts of their own for those that show an element.
    let all: Vec<String> = [p.folders, p.elements, p.relationships, p.views].concat();
    let id = rng.pick(&all);
    let value = format!("{}", rng.below(4));
    if rng.below(2) == 0 {
        let _ = ed.set_documentation(&id, &value);
    } else if let Ok(mut list) = ed.properties(&id) {
        match rng.below(3) {
            0 if !list.is_empty() => drop(list.remove(rng.below(list.len()))),
            1 if !list.is_empty() => {
                let at = rng.below(list.len());
                list[at].value = Some(value);
            }
            _ => list.push(Property { key: Some(format!("k{}", rng.below(4))), value: Some(value) }),
        }
        let _ = ed.set_properties(&id, list);
    }
}

/// Now and then a change of one of a few elements, folders and figures both sides know, so that they meet.
fn meet(ed: &mut Editor, rng: &mut Rng, [elements, folders, figures]: &[Vec<String>; 3]) {
    let p = pools(ed.model());
    match rng.below(24) {
        0 => drop(ed.move_to_folder(&rng.pick(elements), &rng.pick(&p.folders))),
        1 | 2 => drop(ed.move_to_folder(&rng.pick(folders), &rng.pick(folders))),
        3 | 4 => drop(ed.nest(&rng.pick(figures), &[(rng.pick(figures), 5, 5)], &[])),
        5 => drop(ed.rename(&rng.pick(elements), &format!("n{}", rng.below(5)))),
        6 | 7 => {
            let kind = ["FlowRelationship", "TriggeringRelationship", "ServingRelationship"][rng.below(3)];
            let junctions: Vec<String> = ed.model().elements().filter(|e| e.kind == "Junction").map(|e| e.common.id.clone()).collect();
            drop(ed.create_relationship(kind, "", &rng.pick(elements), &rng.pick(&junctions), None));
        }
        8 | 9 => {
            // Another type under the same id, as a program or an import can give it.
            let (mut model, id) = (ed.model().clone(), rng.pick(elements));
            fn take(folders: &mut [Folder], id: &str) -> Option<Item> {
                folders.iter_mut().find_map(|f| match f.items.iter().position(|i| i.id() == Some(id)) {
                    Some(at) => Some(f.items.remove(at)),
                    None => take(&mut f.folders, id),
                })
            }
            if let Some(Item::Element(mut e)) = take(&mut model.folders, &id) {
                e.kind = ["BusinessRole", "Node", "Goal", "Grouping"][rng.below(4)].into();
                e.common.extra_attrs.retain(|(k, _)| k != "profiles");
                let folder = element_type(&e.kind).unwrap().folder;
                model.folders.iter_mut().find(|f| f.kind.as_deref() == Some(folder)).unwrap().items.push(Item::Element(e));
            }
            ed.replace_with("Type", model);
        }
        10 => {
            let mut model = ed.model().clone();
            for f in &mut model.folders {
                let n = f.items.len().max(1);
                f.items.rotate_left(rng.below(n));
            }
            ed.replace_with("Order", model);
        }
        _ => {}
    }
}

fn run([base, ours, theirs]: &[Model; 3], decisions: &MergeDecisions) -> Merged {
    merge(base, ours, theirs, decisions).unwrap()
}

/// The same model; if not, what turns the one into the other.
#[track_caller]
fn assert_same(a: &Model, b: &Model, context: &str) {
    assert!(a == b, "{context}: {:#?}", diff(a, b));
}

/// Connections to something that is not on their view.
fn leaving(m: &Model) -> Vec<String> {
    let mut out = Vec::new();
    for d in m.diagrams() {
        let mut figures = Vec::new();
        objects(&d.children, &mut figures);
        let own: HashSet<&str> = figures.iter().flat_map(|o| o.source_connections.iter().map(|c| c.common.id.as_str()).chain([o.common.id.as_str()])).collect();
        let connections = figures.iter().flat_map(|o| &o.source_connections);
        out.extend(connections.filter(|c| !own.contains(c.source.as_str()) || !own.contains(c.target.as_str())).map(|c| c.common.id.clone()));
    }
    out
}

/// Nothing is wrong that was not wrong on a side, and the file holds it.
#[track_caller]
fn assert_sound(sides: &[Model; 3], merged: &Merged, context: &str) {
    let mut known: HashSet<String> = sides[1..].iter().flat_map(faults).collect();
    // Two objects made one: what was wrong with one of them can have the id of the other now.
    for c in merged.conflicts.iter().filter(|c| c.kind == MergeConflictKind::Duplicate && c.chosen != MergeChoice::Both) {
        let (ours, theirs) = (c.object_id.as_str(), c.about[0].id.as_str());
        let renamed: Vec<String> = known.iter().flat_map(|f| [f.replace(ours, theirs), f.replace(theirs, ours)]).collect();
        known.extend(renamed);
    }
    let merged = &merged.model;
    if !has_circle(merged) {
        assert_same(merged, &as_file(merged), &format!("{context}: as it is and as its file"));
    }
    // Archi: "Object is in wrong folder type".
    fn misplaced(folders: &[Folder], top: &str, out: &mut Vec<String>) {
        for f in folders {
            let elements = f.items.iter().filter_map(|i| if let Item::Element(e) = i { Some(e) } else { None });
            out.extend(elements.filter(|e| element_type(&e.kind).unwrap().folder != top).map(|e| e.common.id.clone()));
            misplaced(&f.folders, top, out);
        }
    }
    // Archi: "Profile must have matching concept type".
    let types: BTreeMap<&str, &str> =
        merged.common.extra_children.iter().filter(|n| n.name == "profile").filter_map(|n| n.attr("id").zip(n.attr("conceptType"))).collect();
    let concepts = merged.elements().map(|e| (&e.kind, &e.common)).chain(merged.relationships().map(|r| (&r.kind, &r.common)));
    for (kind, c) in concepts {
        let used = c.extra_attrs.iter().filter(|(k, _)| k == "profiles").flat_map(|(_, v)| v.split_whitespace());
        used.for_each(|p| assert_eq!(types.get(p), Some(&kind.as_str()), "{context}: the specialization of {}", c.id));
    }
    let mut wrong = Vec::new();
    merged.folders.iter().for_each(|f| misplaced(std::slice::from_ref(f), f.kind.as_deref().unwrap_or_default(), &mut wrong));
    assert!(wrong.is_empty(), "{context}: in a folder for another type: {wrong:?}");
    let new: Vec<String> = faults(merged).into_iter().filter(|f| !known.contains(f)).collect();
    assert!(new.is_empty(), "{context}: {new:#?}");
    let xml = to_archimate_xml(merged);
    assert_eq!(to_archimate_xml(&from_archimate_xml(&xml).unwrap()), xml, "{context}: saved and opened");
    assert_eq!(Editor::new(merged.clone(), 1).index_mismatches(), Vec::<String>::new(), "{context}");
    let known: HashSet<String> = sides[1..].iter().flat_map(leaving).collect();
    let new: Vec<String> = leaving(merged).into_iter().filter(|c| !known.contains(c)).collect();
    assert!(new.is_empty(), "{context}: connections that leave their view: {new:?}");
}

/// One line per object: what it is and has, without the order of anything.
fn lines(m: &Model) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut add = |id: &str, c: Option<&archimate_core::Common>, rest: String| {
        let text = c.map(|c| {
            let set = |list: Vec<String>| list.into_iter().collect::<BTreeSet<_>>();
            let attrs = set(c.extra_attrs.iter().filter(|(k, _)| k != "profiles").map(|a| format!("{a:?}")).collect());
            let children = set(c.extra_children.iter().map(|n| format!("{n:?}")).collect());
            let properties = set(c.properties.iter().map(|p| format!("{p:?}")).collect());
            format!("{:?} {:?} {properties:?} {attrs:?} {children:?}", c.name, c.documentation)
        });
        out.insert(id.to_string(), format!("{rest} {text:?}"));
    };
    for f in m.all_folders() {
        add(&f.common.id, Some(&f.common), format!("folder {:?}", f.kind));
        for item in &f.items {
            match item {
                Item::Element(e) => add(&e.common.id, Some(&e.common), e.kind.clone()),
                Item::Relationship(r) => add(&r.common.id, Some(&r.common), format!("{} {} {}", r.kind, r.source, r.target)),
                Item::Diagram(d) => {
                    add(&d.common.id, Some(&d.common), format!("view {:?}", d.viewpoint));
                    let mut figures = Vec::new();
                    objects(&d.children, &mut figures);
                    for o in figures {
                        add(&o.common.id, Some(&o.common), format!("{} {:?} {:?} on {}", o.kind, o.archimate_element, o.bounds, d.common.id));
                        for c in &o.source_connections {
                            let ends = format!("{} {} {:?}", c.source, c.target, c.archimate_relationship);
                            add(&c.common.id, Some(&c.common), format!("{} {ends} {:?} on {}", c.kind, c.bendpoints, d.common.id));
                        }
                    }
                }
                Item::Other(n) => add(item.id().unwrap_or_default(), None, format!("{n:?}")),
            }
        }
    }
    out
}

/// An object that only one side changed, added or deleted is as that side has it, and one that nobody
/// changed as it was.
#[track_caller]
fn assert_takes_each_change([base, ours, theirs]: &[Model; 3], merged: &Model, context: &str) {
    let [b, o, t, m] = [base, ours, theirs, merged].map(lines);
    for id in b.keys().chain(o.keys()).chain(t.keys()) {
        let (b, o, t, m) = (b.get(id), o.get(id), t.get(id), m.get(id));
        if o == b {
            assert_eq!(m, t, "{context}: {id}, changed in theirs or not at all");
        } else if t == b || t == o {
            assert_eq!(m, o, "{context}: {id}, changed in ours");
        }
    }
    assert!(m.keys().all(|id| o.contains_key(id) || t.contains_key(id)), "{context}: something new");
}

#[test]
fn a_side_that_changed_nothing_leaves_exactly_the_other() {
    for f in 0..FIXTURES.len() {
        for seed in seeds() {
            let ([base, ours, _], _) = three(f, seed, 40);
            let context = format!("fixture {f}, seed {seed}");
            for sides in [[&base, &ours, &base], [&base, &base, &ours], [&base, &ours, &ours]] {
                let merged = run(&sides.map(Model::clone), &MergeDecisions::default());
                assert!(merged.model == ours && merged.conflicts.is_empty(), "{context}");
            }
            // One field of the model itself, so that the merge has something to do.
            let with = |m: &Model| Model { purpose: Some("changed".into()), ..m.clone() };
            for sides in [[base.clone(), ours.clone(), with(&base)], [base.clone(), with(&base), ours.clone()]] {
                let merged = run(&sides, &MergeDecisions::default());
                assert_eq!(merged.conflicts, [], "{context}");
                assert_same(&merged.model, &with(&ours), &context);
            }
        }
    }
}

#[test]
fn whatever_two_sides_did_and_is_decided_the_result_is_sound() {
    let mut met: BTreeMap<MergeConflictKind, usize> = BTreeMap::new();
    let mut without = 0;
    for f in 0..FIXTURES.len() {
        for seed in seeds() {
            let most = [4, 12, 60][seed as usize % 3];
            let (sides, mut rng) = three(f, seed, most);
            let context = format!("fixture {f}, seed {seed}");
            let merged = run(&sides, &MergeDecisions::default());
            assert_sound(&sides, &merged, &context);
            merged.conflicts.iter().for_each(|c| *met.entry(c.kind).or_default() += 1);
            let ids: BTreeSet<&str> = merged.conflicts.iter().map(|c| c.id.as_str()).collect();
            assert_eq!(ids.len(), merged.conflicts.len(), "{context}: {:#?}", merged.conflicts);

            // The other way round it is the same model, unless somebody has to decide.
            let [base, ours, theirs] = sides.clone();
            let swapped = run(&[base, theirs, ours.clone()], &MergeDecisions::default());
            if merged.open() == 0 {
                without += 1;
                assert_takes_each_change(&sides, &merged.model, &context);
                assert_eq!(swapped.open(), 0, "{context}: {:#?}", swapped.conflicts);
            }
            if merged.conflicts.iter().all(|c| c.kind == MergeConflictKind::Duplicate) {
                assert_same(&merged.model, &swapped.model, &format!("{context}, swapped"));
            }

            // As a change of ours: one step, there and back.
            let mut ed = Editor::new(ours.clone(), 3);
            let changes = merged.changes(&ours);
            if !changes.ops.is_empty() && !has_circle(&merged.model) {
                let left_out = ed.apply_changes("Merge", &ours.common.id, changes).unwrap_or_else(|e| panic!("{context}: {e}"));
                assert_eq!(left_out, 0, "{context}");
                assert_same(&incoming_sorted(ed.model()), &incoming_sorted(&merged.model), &format!("{context}, as ops"));
                ed.undo().unwrap();
                assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(&ours), "{context}, undone");
            }

            // Any decisions.
            for round in 0..4 {
                let mut decisions = MergeDecisions::default();
                match round {
                    0 => decisions.all = Some(MergeChoice::Ours),
                    1 => decisions.all = Some(MergeChoice::Theirs),
                    _ => {
                        for c in &merged.conflicts {
                            let choice = [MergeChoice::Ours, MergeChoice::Theirs, MergeChoice::Both][rng.below(3)];
                            decisions.conflicts.insert(c.id.clone(), choice);
                        }
                    }
                }
                let context = format!("{context}, {decisions:?}");
                let decided = run(&sides, &decisions);
                assert_sound(&sides, &decided, &context);
                if round < 2 {
                    assert_eq!(decided.open(), 0, "{context}");
                }
            }
        }
    }
    println!("{without} without a conflict to decide, {met:?}");
    assert!(without > 50, "{without}");
    use MergeConflictKind::*;
    for kind in [UpdateUpdate, DeleteUpdate, DeleteUse, MoveMove, InvalidRelationship, Junction, Cycle, ConnectionEnds, Order, Duplicate] {
        assert!(met.contains_key(&kind), "never {kind:?}: {met:?}");
    }
}

#[test]
fn damaged_and_mangled_files_end_in_a_model() {
    for f in 0..FIXTURES.len() {
        for seed in seeds() {
            let (sides, mut rng) = three(f, seed, 20);
            let context = format!("fixture {f}, seed {seed}");
            let foreign = sides[1].clone();
            let break_file = |m: &Model, rng: &mut Rng| from_archimate_xml(&damage(&to_archimate_xml(m), rng)).unwrap();
            // Damaged before the two went their ways, or some of the files on their own.
            let damaged = if seed % 2 == 0 {
                let base = break_file(&sides[0], &mut rng);
                let [ours, theirs] = [1, 2].map(|side| {
                    let mut ed = Editor::new(base.clone(), seed + side);
                    (0..10).for_each(|_| drop(step(&mut ed, &mut rng)));
                    Model { repaired: base.repaired.clone(), ..ed.model().clone() }
                });
                [base, ours, theirs]
            } else {
                sides.clone().map(|m| if rng.below(2) == 0 { break_file(&m, &mut rng) } else { m })
            };
            let mut mangled = sides;
            for m in &mut mangled {
                if rng.below(3) > 0 {
                    mangle(m, &foreign, &mut rng);
                }
            }
            for [base, ours, theirs] in [&damaged, &mangled] {
                for all in [None, Some(MergeChoice::Ours), Some(MergeChoice::Theirs)] {
                    // An error only if the damage is in the model's own id: then it is another model.
                    let Ok(merged) = merge(base, ours, theirs, &MergeDecisions { all, ..Default::default() }) else { continue };
                    assert!(!is_damaged(&merged.model), "{context}");
                    assert_eq!(Editor::new(merged.model.clone(), 1).index_mismatches(), Vec::<String>::new(), "{context}");
                    from_archimate_xml(&to_archimate_xml(&merged.model)).unwrap_or_else(|e| panic!("{context}: {e}"));
                }
            }
        }
    }
}

/// Three files with conflicts of several kinds for real Archi (`tests/probe-resave.ajs`):
/// `cargo test --test merge3_random -- --ignored`, then `beam merge3` with some decisions.
#[test]
#[ignore = "writes files into tests/models"]
fn files_for_archi() {
    let kinds = |m: &Merged| m.conflicts.iter().map(|c| c.kind).collect::<BTreeSet<_>>().len();
    // Archi opens no file with a reference to nothing or a view without a figure's element.
    let all = seeds().map(|seed| three(0, seed, 25).0).filter(|sides| sides.iter().all(|m| faults(m).is_empty()));
    let sides = all.max_by_key(|sides| kinds(&run(sides, &MergeDecisions::default()))).unwrap();
    for (m, name) in sides.iter().zip(["base", "ours", "theirs"]) {
        let path = format!("{}/../../tests/models/merge3-{name}.archimate", env!("CARGO_MANIFEST_DIR"));
        std::fs::write(path, archimate_core::archive::save(m)).unwrap();
    }
}
