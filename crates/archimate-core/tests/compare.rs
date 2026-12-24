//! Comparing two states of a model (backlog 59): it reports something exactly when the diff has ops,
//! swapped sides mirror the result (random command sessions), and what files saved by real Archi
//! differ in is told in a reader's words.

mod common;

use archimate_core::compare::{compare, Aspect, ComparedField, ComparedKind, Comparison, FieldDifference, ObjectChange, ObjectChangeKind};
use archimate_core::edit::{diff, Editor};
use archimate_core::xml::Node;
use archimate_core::{from_archimate_xml, Bounds, DiagramObject, Item, Model, Property};
use common::{step, Rng, FIXTURES};

const BASIC: &str = FIXTURES[0];

fn read(xml: &str) -> Model {
    from_archimate_xml(xml).unwrap()
}

/// The comparison with before and after swapped, without what depends on the order of the lists.
fn mirrored(c: Comparison) -> (Vec<String>, Vec<String>, Vec<String>) {
    let field = |f: FieldDifference| FieldDifference { before: f.after, after: f.before, before_id: f.after_id, after_id: f.before_id, ..f };
    let change = |c: ObjectChange| {
        let kind = match c.change {
            ObjectChangeKind::Added => ObjectChangeKind::Removed,
            ObjectChangeKind::Removed => ObjectChangeKind::Added,
            same => same,
        };
        ObjectChange { change: kind, before: c.after, after: c.before, fields: c.fields.into_iter().map(field).collect(), ..c }
    };
    let c = Comparison { changes: c.changes.into_iter().map(change).collect(), ..c };
    let (changes, mut counts, mut views) = lists(c);
    for n in counts.iter_mut().chain(&mut views) {
        *n = n.replace("added", "x").replace("removed", "added").replace('x', "removed");
    }
    (changes, counts, views)
}

fn lists(c: Comparison) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut changes: Vec<String> = c
        .changes
        .into_iter()
        .map(|mut c| {
            c.fields.sort_by_key(|f| format!("{f:?}"));
            format!("{c:?}")
        })
        .collect();
    let counts = c
        .counts
        .iter()
        .map(|n| format!("{:?} added {} removed {} changed {} moved {} looks {}", n.object, n.added, n.removed, n.changed, n.moved, n.looks_only));
    let mut views: Vec<String> =
        c.views.iter().map(|v| format!("{} added {} removed {} changed {} moved {}", v.id, v.added, v.removed, v.changed, v.moved)).collect();
    // "added a removed b" and "removed b added a" are the same line.
    let sorted = |line: String| {
        let mut words: Vec<String> = line.split(' ').map(str::to_string).collect();
        let first = words.remove(0);
        let mut pairs: Vec<String> = words.chunks(2).map(|p| p.join(" ")).collect();
        pairs.sort();
        format!("{first} {}", pairs.join(" "))
    };
    changes.sort();
    let mut counts: Vec<String> = counts.map(sorted).collect();
    views = views.into_iter().map(sorted).collect();
    counts.sort();
    views.sort();
    (changes, counts, views)
}

fn resort((changes, counts, views): (Vec<String>, Vec<String>, Vec<String>)) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut changes = changes;
    let sorted = |list: Vec<String>| {
        let mut list: Vec<String> = list
            .into_iter()
            .map(|line| {
                let mut words: Vec<&str> = line.split(' ').collect();
                let first = words.remove(0);
                let mut pairs: Vec<String> = words.chunks(2).map(|p| p.join(" ")).collect();
                pairs.sort();
                format!("{first} {}", pairs.join(" "))
            })
            .collect();
        list.sort();
        list
    };
    changes.sort();
    (changes, sorted(counts), sorted(views))
}

fn check(a: &Model, b: &Model, context: &str) -> Comparison {
    let there = compare(a, b, false);
    assert_eq!(there.changes.is_empty(), diff(a, b).is_empty(), "{context}: the comparison and the diff disagree: {:?}", diff(a, b));
    assert_eq!(resort(mirrored(compare(b, a, false))), resort(lists(there.clone())), "{context}: mirrored");
    for c in &there.changes {
        let whole = matches!(c.change, ObjectChangeKind::Added | ObjectChangeKind::Removed);
        assert!(whole || !c.fields.is_empty(), "{context}: a change says what changed: {c:?}");
        assert!(
            c.fields.iter().all(|f| matches!(f.field, ComparedField::Stored | ComparedField::Order) || f.before != f.after || f.before_id != f.after_id),
            "{context}: {c:?}"
        );
        // Every place it names can be shown.
        let state = c.after.as_ref().or(c.before.as_ref()).unwrap();
        assert!(state.folder.iter().all(|f| there.folders.iter().any(|x| x.id == *f)), "{context}: folder of {c:?}");
        assert!(state.view.iter().all(|v| there.views.iter().any(|x| x.id == *v)), "{context}: view of {c:?}");
    }
    for f in &there.folders {
        assert!(f.parent.iter().all(|p| there.folders.iter().any(|x| x.id == *p)), "{context}: folder above {f:?}");
    }
    there
}

#[test]
fn reports_something_exactly_when_the_diff_does_and_mirrors_when_swapped() {
    for (f, xml) in FIXTURES.iter().enumerate() {
        let start = read(xml);
        check(&start, &start, "itself");
        for seed in 1..=25u64 {
            let mut ed = Editor::new(start.clone(), seed);
            let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) ^ (f as u64 + 77));
            let mut last = start.clone();
            for round in 0..12 {
                // Mostly single commands: one difference that is overlooked shows only alone.
                let steps = [1, 1, 1, 2, 5, 25][rng.below(6)];
                let what: Vec<String> = (0..steps).map(|_| step(&mut ed, &mut rng)).collect();
                let now = ed.model().clone();
                let context = format!("fixture {f}, seed {seed}, round {round} ({})", what.join("; "));
                check(&last, &now, &context);
                check(&start, &now, &format!("{context}, from the start"));
                last = now;
            }
        }
    }
}

/// `Element Customer: changed Meaning`, then one line per field.
fn told(c: &Comparison) -> Vec<String> {
    c.changes
        .iter()
        .flat_map(|c| {
            let state = c.after.as_ref().or(c.before.as_ref()).unwrap();
            let name = state.name.as_deref().or(state.kind.as_deref()).unwrap_or_default();
            let head = format!("{:?} {name}: {:?} {:?}", c.object, c.change, c.aspect);
            let text = |v: &Option<String>| v.clone().unwrap_or("-".into());
            let fields = c.fields.iter().map(move |f| {
                format!("  {:?}{}: {} > {}", f.field, f.key.as_ref().map(|k| format!(" {k}")).unwrap_or_default(), text(&f.before), text(&f.after))
            });
            std::iter::once(head).chain(fields).collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn files_saved_by_archi_edited_properties() {
    // tests/build-fixture-properties.ajs: real Archi edited names, documentation and properties.
    let after = read(include_str!("../../../tests/fixtures/expected/properties-edits.archimate"));
    let c = check(&read(BASIC), &after, "properties");
    let lines = told(&c);
    let has = |line: &str| assert!(lines.iter().any(|l| l == line), "{line} is not in {lines:#?}");
    has("Element Customer: Changed Meaning");
    has("  Documentation: Line one\nLine two & <special> \"chars\" > Buys things.\nSecond line");
    has("  Property Owner: - > Sales");
    has("  Property Owner: - > Marketing");
    has("  Property Priority: - > ");
    has("  Property : - > x");
    has("  Property A: - > 1");
    has("  Name: Buyer > -");
}

#[test]
fn files_saved_by_archi_new_folders_and_moved_concepts() {
    // tests/build-fixture-structure.ajs: real Archi made folders and moved concepts into them.
    let after = read(include_str!("../../../tests/fixtures/expected/structure.archimate"));
    let c = check(&read(BASIC), &after, "structure");
    let lines = told(&c);
    let has = |line: &str| assert!(lines.iter().any(|l| l == line), "{line} is not in {lines:#?}");
    has("Folder Actors: Added Meaning");
    has("  Folder: - > Business");
    has("Element Customer: Moved Meaning");
    has("  Folder: Business > Business / Actors");
    has("Relationship AssignmentRelationship: Moved Meaning");
    let element = c.changes.iter().find(|c| c.object == ComparedKind::Relationship).unwrap();
    assert_eq!(element.after.as_ref().unwrap().ends, Some(("Customer".into(), "Buyer".into())));
}

/// Changes one thing in a copy of the sample and gives what the comparison tells.
fn after(change: impl FnOnce(&mut Model)) -> Vec<String> {
    let before = read(BASIC);
    let mut now = before.clone();
    change(&mut now);
    told(&check(&before, &now, "one change"))
}

fn view(m: &mut Model) -> &mut archimate_core::Diagram {
    m.folders.iter_mut().flat_map(|f| f.items.iter_mut()).find_map(|i| if let Item::Diagram(d) = i { Some(d) } else { None }).unwrap()
}

fn element<'m>(m: &'m mut Model, name: &str) -> &'m mut archimate_core::Element {
    let id = m.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone();
    m.element_mut(&id).unwrap()
}

#[test]
fn the_layout_of_a_view_is_told_apart_from_the_meaning() {
    let moved = after(|m| view(m).children[0].bounds.as_mut().unwrap().x += 7);
    assert_eq!(moved.len(), 2);
    assert!(moved[0].ends_with(": Moved Layout") && moved[1].starts_with("  Position: "), "{moved:?}");
    let sized = after(|m| view(m).children[0].bounds.as_mut().unwrap().width = 300);
    assert!(sized[0].ends_with(": Changed Layout") && sized[1].starts_with("  Size: "), "{sized:?}");
    let coloured = after(|m| view(m).children[0].common.extra_attrs.push(("fillColor".into(), "#ff0000".into())));
    assert_eq!((coloured[0].ends_with(": Changed Layout"), coloured[1].as_str()), (true, "  Attribute fillColor: - > #ff0000"));
    // Which figure is in front is layout, too; not every figure is told as moved.
    let front = after(|m| view(m).children.swap(0, 1));
    assert_eq!(front.len(), 2, "{front:?}");
    assert!(front[0].starts_with("View ") && front[0].ends_with(": Changed Layout") && front[1].starts_with("  Order figures: "), "{front:?}");
    let viewpoint = after(|m| view(m).viewpoint = Some("layered".into()));
    assert!(viewpoint[0].ends_with(": Changed Meaning") && viewpoint[1] == "  Viewpoint: - > layered", "{viewpoint:?}");
    // On an element the same names are data.
    let data = after(|m| element(m, "Customer").common.extra_attrs.push(("type".into(), "or".into())));
    assert_eq!(data, ["Element Customer: Changed Meaning", "  Attribute type: - > or"]);
}

#[test]
fn an_order_is_marked_as_such() {
    let items = after(|m| m.folders[1].items.swap(0, 2));
    assert_eq!(items, ["Folder Business: Changed Order", "  Order contents: Customer, Buyer, Place Order > Place Order, Buyer, Customer"]);
    let properties = after(|m| element(m, "Shop App").common.properties.reverse());
    assert_eq!(properties, ["Element Shop App: Changed Order", "  Order properties: owner, cost > cost, owner"]);
    // An object put between others does not reorder them.
    let between = after(|m| {
        let item = m.folders[1].items.remove(0);
        m.folders[2].items.insert(1, item);
    });
    assert_eq!(between, ["Element Customer: Moved Meaning", "  Folder: Business > Application"]);
}

#[test]
fn what_beam_does_not_know_is_told_too() {
    let kept = after(|m| {
        let mut n = Node::new("oddity").with_attr("a", Some("<1>"));
        n.children.push(Node::new("inner"));
        element(m, "Customer").common.extra_children.push(n);
    });
    assert_eq!(kept, ["Element Customer: Changed Meaning", "  Other oddity: - > <oddity a=\"&lt;1&gt;\">\n  <inner/>\n</oddity>"]);
    // Unknown data of a figure is not hidden as layout.
    let figure = after(|m| view(m).children[0].common.extra_attrs.push(("secret".into(), "1".into())));
    assert!(figure[0].ends_with(": Changed Meaning"), "{figure:?}");
    // A kept folder entry (a sketch), with and without an id.
    let sketch = |id: Option<&str>, name: &str| {
        let kind = Some("archimate:SketchModel");
        Item::Other(Box::new(Node::new("element").with_attr("xsi:type", kind).with_attr("id", id).with_attr("name", Some(name))))
    };
    let mut before = read(BASIC);
    before.folders[1].items.push(sketch(Some("s1"), "One"));
    let mut now = before.clone();
    now.folders[1].items.pop();
    now.folders[1].items.push(sketch(Some("s1"), "Two"));
    let lines = told(&check(&before, &now, "sketch"));
    assert_eq!(lines[0], "Other Two: Changed Meaning");
    before.folders[1].items.push(sketch(None, "x"));
    now.folders[1].items.insert(0, sketch(None, "y"));
    assert!(!compare(&before, &now, false).changes.is_empty());
    // An attribute written elsewhere changes nothing, but it is not passed over.
    let stored = after(|m| element(m, "Shop App").common.properties.push(Property { key: Some(String::new()), value: None }));
    assert_eq!(stored, ["Element Shop App: Changed Meaning", "  Property : - > "]);
    let mut a = read(BASIC);
    element(&mut a, "Shop App").common.properties[0].value = None;
    let mut b = a.clone();
    element(&mut b, "Shop App").common.properties[0].value = Some(String::new());
    assert_eq!(told(&check(&a, &b, "stored")), ["Element Shop App: Changed Order", "  Stored: - > -"]);
}

#[test]
fn a_type_change_with_the_same_id_is_one_change() {
    let lines = after(|m| element(m, "Customer").kind = "BusinessRole".into());
    assert_eq!(lines, ["Element Customer: Changed Meaning", "  Type: BusinessActor > BusinessRole"]);
}

#[test]
fn a_new_or_removed_view_is_one_change_with_its_contents_counted() {
    let before = read(BASIC);
    let mut now = before.clone();
    let mut gone = None;
    for f in &mut now.folders {
        if let Some(i) = f.items.iter().position(|i| matches!(i, Item::Diagram(_))) {
            gone = Some(f.items.remove(i));
            break;
        }
    }
    let Some(Item::Diagram(d)) = gone else { panic!("a view") };
    let c = check(&before, &now, "view removed");
    assert_eq!(c.changes.len(), 1);
    assert_eq!((c.changes[0].object, c.changes[0].change), (ComparedKind::View, ObjectChangeKind::Removed));
    fn count(list: &[DiagramObject]) -> u32 {
        list.iter().map(|o| 1 + o.source_connections.len() as u32 + count(&o.children)).sum()
    }
    assert_eq!((c.views.len(), c.views[0].in_after, c.views[0].removed), (1, false, count(&d.children)));
    assert_eq!(c.folders.iter().map(|f| f.name.as_deref().unwrap()).collect::<Vec<_>>(), ["Views"]);
}

#[test]
fn a_figure_put_into_another_says_so_and_its_connections_do_not() {
    let before = read(BASIC);
    let mut ed = Editor::new(before.clone(), 5);
    let d = before.diagrams().next().unwrap();
    let group = ed.create_group(&d.common.id, 500, 500, 300, 300).unwrap();
    let with_group = ed.model().clone();
    ed.nest(&group, &[(d.children[0].common.id.clone(), 10, 10)], &[]).unwrap();
    let c = check(&with_group, ed.model(), "nested");
    assert_eq!(c.changes.len(), 1, "{:?}", told(&c));
    assert_eq!((c.changes[0].change, c.changes[0].aspect), (ObjectChangeKind::Moved, Aspect::Layout));
    let parent = c.changes[0].fields.iter().find(|f| f.field == ComparedField::Parent).unwrap();
    assert_eq!((parent.before.as_deref(), parent.after_id.as_deref()), (None, Some(group.as_str())));
}

#[test]
fn two_other_models_are_counted_not_listed() {
    let (basic, other) = (read(BASIC), read(include_str!("../../../tests/fixtures/notation.archimate")));
    let c = compare(&basic, &other, false);
    assert!(!c.related && c.changes.is_empty() && c.counts.is_empty() && c.folders.is_empty());
    assert_eq!((c.shared, c.before.name.as_deref()), (0, Some("Fixture Basic")));
    assert!(c.before.elements > 0 && c.after.elements > 0 && c.before.views > 0);
    // On request everything is listed; the models' ids differ, so the model says it is another one.
    let c = compare(&basic, &other, true);
    let concepts = (basic.elements().count() + other.elements().count()) as u32;
    let elements = c.counts.iter().find(|n| n.object == ComparedKind::Element).unwrap();
    assert_eq!(elements.added + elements.removed, concepts);
    assert!(c.changes[0].object == ComparedKind::Model && c.changes[0].fields.iter().any(|f| f.field == ComparedField::Id));
    // A copy with another model id but the same objects is related.
    let mut copy = basic.clone();
    copy.common.id = "another".into();
    let c = compare(&basic, &copy, false);
    assert!(c.related);
    assert_eq!(c.changes.len(), 1);
}

#[test]
fn a_file_with_an_id_twice_is_compared_without_losing_one() {
    let mut twice = read(BASIC);
    let copy = twice.folders[1].items[0].clone();
    twice.folders[2].items.push(copy);
    assert!(compare(&twice, &twice, false).changes.is_empty());
    let mut one = twice.clone();
    if let Some(Item::Element(e)) = one.folders[2].items.last_mut() {
        e.common.name = Some("The second".into());
    }
    let c = compare(&twice, &one, false);
    assert_eq!(told(&c), ["Element The second: Changed Meaning", "  Name: Customer > The second"]);
    let c = compare(&read(BASIC), &twice, false);
    assert_eq!((c.changes.len(), c.changes[0].change), (1, ObjectChangeKind::Added));
}

#[test]
fn earlier_states_from_the_log() {
    let mut ed = Editor::new(read(BASIC), 1);
    let id = ed.model().elements().next().unwrap().common.id.clone();
    assert_eq!((ed.first_version(), ed.saved_version()), (0, Some(0)));
    ed.rename(&id, "One").unwrap();
    ed.mark_saved();
    ed.rename(&id, "Two").unwrap();
    assert_eq!((ed.first_version(), ed.saved_version(), ed.version()), (0, Some(1), 2));
    let since = |ed: &Editor, v: u64| told(&check(&ed.model_at(v).unwrap(), ed.model(), "since"));
    assert_eq!(since(&ed, 1)[1], "  Name: One > Two");
    assert!(since(&ed, 0)[1].ends_with(" > Two"));
    // Undone up to the saved state: nothing is left to tell.
    ed.undo();
    assert!(since(&ed, 1).is_empty());
    // A working copy whose log begins later does not claim to know the states before.
    let log = ed.log()[2..].to_vec();
    let kept = Editor::restore(ed.model_at(2).unwrap(), 2, &log, Some(1), 9).unwrap();
    assert_eq!((kept.first_version(), kept.saved_version()), (2, None));
    assert!(kept.model_at(1).is_none());
    let kept = Editor::restore(ed.model_at(2).unwrap(), 2, ed.log(), Some(1), 9).unwrap();
    assert_eq!((kept.first_version(), kept.saved_version()), (0, Some(1)));
}

#[test]
fn a_figure_moved_to_another_view_is_listed_once() {
    let before = read(BASIC);
    let mut now = before.clone();
    let mut figure = view(&mut now).children.remove(0);
    figure.source_connections.clear();
    figure.bounds = figure.bounds.map(|b| Bounds { x: 1, y: 2, ..b });
    let id = figure.common.id.clone();
    let views = now.folders.iter_mut().find(|f| f.kind.as_deref() == Some("diagrams")).unwrap();
    views.items.push(Item::Diagram(Box::new(archimate_core::Diagram {
        common: archimate_core::Common { id: "v2".into(), name: Some("Second".into()), ..Default::default() },
        viewpoint: None,
        children: vec![figure],
    })));
    let c = compare(&before, &now, false);
    let of: Vec<_> = c.changes.iter().filter(|c| c.id == id).collect();
    assert_eq!((of.len(), of[0].change), (1, ObjectChangeKind::Moved));
    assert!(of[0].fields.iter().any(|f| f.field == ComparedField::View && f.after_id.as_deref() == Some("v2")));
}
