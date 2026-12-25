//! Three-way merge (backlog 60): one test per kind of conflict, with what is taken by default and what the
//! decisions make of it. What holds for any merge is in `merge3_random.rs`.

mod common;

use archimate_core::compare::ComparedField;
use archimate_core::edit::{Command, Editor, NewImage, Specialization};
use archimate_core::ids::is_damaged;
use archimate_core::merge3::{merge, MergeChoice, MergeConflict, MergeConflictKind as Kind, MergeDecisions, MergeError, Merged};
use archimate_core::rules::validate;
use archimate_core::xml::Node;
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, Element, Item, Model, Property};
use common::{faults, objects};

/// The top-level folder of the business elements.
const BUSINESS: usize = 1;

/// A small model: three business elements, a relationship from the first to the second, a view with all.
struct Start {
    model: Model,
    a: String,
    b: String,
    c: String,
    r: String,
    view: String,
    /// The figures of `a` and `c`.
    fa: String,
    fc: String,
    folder: String,
}

fn start() -> Start {
    let mut ed = Editor::new(archimate_core::edit::empty_model(&mut archimate_core::edit::IdGen::new(1), Some("Shop")), 2);
    let [a, b, c] = ["Customer", "Clerk", "Boss"].map(|name| ed.create_concept("BusinessActor", name, None).unwrap());
    let r = ed.create_relationship("AssociationRelationship", "", &a, &b, None).unwrap();
    let view = ed.create_view("Overview", None).unwrap();
    let [fa, fb, fc] = [(&a, 0), (&b, 200), (&c, 400)].map(|(e, x)| {
        ed.add_element_to_view(&view, e, Bounds { x, y: 0, width: 120, height: 55 }).unwrap();
        figure_of(ed.model(), e)
    });
    ed.add_relationship_to_view(&r, &fa, &fb).unwrap();
    let business = ed.model().folders[BUSINESS].clone();
    assert!(business.items.iter().any(|i| i.id() == Some(&a)), "{:?}", business.common.name);
    let folder = ed.create_folder(&business.common.id, "Sales").unwrap();
    let c2 = ed.create_concept("BusinessRole", "Buyer", Some(&folder)).unwrap();
    assert!(!c2.is_empty());
    Start { model: ed.model().clone(), a, b, c, r, view, fa, fc, folder }
}

fn figure_of(m: &Model, element: &str) -> String {
    let mut figures = Vec::new();
    m.diagrams().for_each(|d| objects(&d.children, &mut figures));
    figures.iter().rfind(|o| o.archimate_element.as_deref() == Some(element)).unwrap().common.id.clone()
}

fn edit(m: &Model, seed: u64, change: impl FnOnce(&mut Editor)) -> Model {
    // Neighbours make the same ids.
    let mut ed = Editor::new(m.clone(), 2 * seed);
    change(&mut ed);
    ed.model().clone()
}

fn run(base: &Model, ours: &Model, theirs: &Model, decisions: &MergeDecisions) -> Merged {
    let merged = merge(base, ours, theirs, decisions).unwrap();
    assert_eq!(faults(&merged.model), Default::default());
    assert_eq!(validate(&merged.model), []);
    let xml = to_archimate_xml(&merged.model);
    assert_eq!(to_archimate_xml(&from_archimate_xml(&xml).unwrap()), xml);
    merged
}

fn undecided() -> MergeDecisions {
    MergeDecisions::default()
}

fn choose(c: &MergeConflict, choice: MergeChoice) -> MergeDecisions {
    MergeDecisions { conflicts: [(c.id.clone(), choice)].into(), ..Default::default() }
}

#[track_caller]
fn only(merged: &Merged, kind: Kind) -> &MergeConflict {
    assert_eq!(merged.conflicts.iter().map(|c| c.kind).collect::<Vec<_>>(), [kind], "{:#?}", merged.conflicts);
    &merged.conflicts[0]
}

/// Both decisions about the only conflict: the models for ours and for theirs.
fn both_ways(base: &Model, ours: &Model, theirs: &Model, kind: Kind) -> [Model; 2] {
    let merged = run(base, ours, theirs, &undecided());
    let conflict = only(&merged, kind);
    [MergeChoice::Ours, MergeChoice::Theirs].map(|choice| {
        let decided = run(base, ours, theirs, &choose(conflict, choice));
        assert_eq!(decided.open(), 0, "{:#?}", decided.conflicts);
        assert_eq!((&decided.conflicts[0].id, decided.conflicts[0].chosen, decided.conflicts[0].decided), (&conflict.id, choice, true));
        if choice == conflict.default {
            assert!(decided.model == merged.model);
        }
        decided.model
    })
}

fn name<'m>(m: &'m Model, id: &str) -> Option<&'m str> {
    m.element(id)?.common.name.as_deref()
}

#[test]
fn changes_of_different_things_are_all_in() {
    let s = start();
    let ours = edit(&s.model, 10, |ed| {
        ed.rename(&s.a, "Client").unwrap();
        ed.set_properties(&s.b, vec![Property { key: Some("Owner".into()), value: Some("X".into()) }]).unwrap();
        ed.create_concept("Node", "Server", None).unwrap();
    });
    let theirs = edit(&s.model, 11, |ed| {
        ed.set_documentation(&s.a, "Buys things").unwrap();
        ed.set_properties(&s.b, vec![Property { key: Some("Phase".into()), value: Some("1".into()) }]).unwrap();
        ed.create_concept("Node", "Database", None).unwrap();
        ed.set_bounds(&[(s.fa.clone(), Bounds { x: 10, y: 10, width: 120, height: 55 })]).unwrap();
        ed.delete_from_model(std::slice::from_ref(&s.c)).unwrap();
    });
    let merged = run(&s.model, &ours, &theirs, &undecided());
    assert_eq!(merged.conflicts, []);
    let m = &merged.model;
    let a = m.element(&s.a).unwrap();
    assert_eq!((a.common.name.as_deref(), a.common.documentation.as_deref()), (Some("Client"), Some("Buys things")));
    assert_eq!(m.element(&s.b).unwrap().common.properties.len(), 2);
    assert_eq!(m.elements().filter(|e| e.kind == "Node").count(), 2);
    assert!(m.element(&s.c).is_none());
    assert!(m.diagrams().next().unwrap().children.iter().all(|o| o.common.id != s.fc), "its figure went with it");
    assert!(run(&s.model, &theirs, &ours, &undecided()).model == *m, "the same whichever side is ours");
    // As a change of the open model, in one undo step.
    let mut ed = Editor::new(ours.clone(), 5);
    ed.apply_changes("Merge", &ours.common.id, merged.changes(&ours)).unwrap();
    assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(m));
    ed.undo();
    assert!(*ed.model() == ours);
}

#[test]
fn a_field_both_changed() {
    let s = start();
    let ours = edit(&s.model, 10, |ed| ed.rename(&s.a, "Client").unwrap());
    let theirs = edit(&s.model, 11, |ed| ed.rename(&s.a, "Buyer").unwrap());
    let merged = run(&s.model, &ours, &theirs, &undecided());
    let c = only(&merged, Kind::UpdateUpdate);
    assert_eq!(c.id, format!("updateUpdate:{}:name", s.a));
    let texts = [&c.base, &c.ours, &c.theirs].map(|v| v.text.as_deref().unwrap());
    assert_eq!((c.field, texts), (Some(ComparedField::Name), ["Customer", "Client", "Buyer"]));
    let [o, t] = both_ways(&s.model, &ours, &theirs, Kind::UpdateUpdate);
    assert_eq!((name(&o, &s.a), name(&t, &s.a)), (Some("Client"), Some("Buyer")));
    // The same change on both sides is none.
    assert_eq!(run(&s.model, &ours, &edit(&ours, 12, |ed| ed.rename(&s.b, "B").unwrap()), &undecided()).conflicts, []);

    // By object, by kind, for all: the most exact one counts.
    let decide = |json: &str| run(&s.model, &ours, &theirs, &serde_json::from_str(&json.replace("ID", &s.a)).unwrap()).model;
    assert_eq!(name(&decide(r#"{"all":"theirs"}"#), &s.a), Some("Buyer"));
    assert_eq!(name(&decide(r#"{"all":"theirs","kinds":{"updateUpdate":"ours"}}"#), &s.a), Some("Client"));
    assert_eq!(name(&decide(r#"{"kinds":{"updateUpdate":"ours"},"objects":{"ID":"theirs"}}"#), &s.a), Some("Buyer"));
    assert_eq!(name(&decide(r#"{"objects":{"ID":"theirs"},"conflicts":{"updateUpdate:ID:name":"ours"}}"#), &s.a), Some("Client"));
}

#[test]
fn a_property_both_changed_and_one_only_one_did() {
    let s = start();
    let with = |list: &[(&str, &str)]| {
        let list = list.iter().map(|(k, v)| Property { key: Some(k.to_string()), value: Some(v.to_string()) }).collect();
        edit(&s.model, 9, |ed| ed.set_properties(&s.a, list).unwrap())
    };
    let base = with(&[("Tag", "x"), ("Tag", "y"), ("Cost", "1")]);
    let ours = with(&[("Tag", "x"), ("Tag", "o"), ("Cost", "1"), ("New", "1")]);
    let theirs = with(&[("Tag", "a"), ("Tag", "t")]);
    let merged = run(&base, &ours, &theirs, &undecided());
    let c = only(&merged, Kind::UpdateUpdate);
    assert_eq!((c.key.as_deref(), c.ours.text.as_deref(), c.theirs.text.as_deref()), (Some("Tag#2"), Some("o"), Some("t")));
    let list = |m: &Model| {
        let one = |p: &Property| format!("{}={}", p.key.as_deref().unwrap(), p.value.as_deref().unwrap());
        m.element(&s.a).unwrap().common.properties.iter().map(one).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(list(&merged.model), "Tag=a Tag=o New=1");

    // Deleted there, changed here: the value stays unless decided otherwise.
    let [kept, gone] = both_ways(&base, &with(&[("Tag", "x"), ("Tag", "y"), ("Cost", "2")]), &with(&[("Tag", "x"), ("Tag", "y")]), Kind::DeleteUpdate);
    assert_eq!((list(&kept).as_str(), list(&gone).as_str()), ("Tag=x Tag=y Cost=2", "Tag=x Tag=y"));
}

#[test]
fn what_one_side_deleted_and_the_other_changed_is_one_question() {
    let s = start();
    let ours = edit(&s.model, 10, |ed| ed.delete_from_model(std::slice::from_ref(&s.a)).unwrap());
    let theirs = edit(&s.model, 11, |ed| {
        ed.set_bounds(&[(s.fa.clone(), Bounds { x: 50, y: 50, width: 120, height: 55 })]).unwrap();
        ed.rename(&s.r, "knows").unwrap();
    });
    let merged = run(&s.model, &ours, &theirs, &undecided());
    let c = only(&merged, Kind::DeleteUpdate);
    assert_eq!((c.object_id.as_str(), c.default, c.about_count), (s.a.as_str(), MergeChoice::Theirs, 2));
    assert_eq!((c.ours.text.as_deref(), c.theirs.text.as_deref()), (None, Some("Customer")));
    let [gone, kept] = both_ways(&s.model, &ours, &theirs, Kind::DeleteUpdate);
    assert!(gone == ours);
    assert!(kept == theirs, "with its relationship, figure and connection");
}

#[test]
fn what_one_side_deleted_and_the_other_refers_to_now() {
    let s = start();
    let ours = edit(&s.model, 10, |ed| ed.delete_from_model(std::slice::from_ref(&s.c)).unwrap());
    let mut new = String::new();
    let theirs = edit(&s.model, 11, |ed| new = ed.create_relationship("AssociationRelationship", "", &s.a, &s.c, None).unwrap());
    let merged = run(&s.model, &ours, &theirs, &undecided());
    let c = only(&merged, Kind::DeleteUse);
    assert_eq!((c.object_id.as_str(), c.about[0].id.as_str()), (s.c.as_str(), new.as_str()));
    let [gone, kept] = both_ways(&s.model, &ours, &theirs, Kind::DeleteUse);
    assert!(gone == ours && kept == theirs);

    // A relationship that got the deleted one as its end has the other end again.
    let theirs = edit(&s.model, 12, |ed| ed.set_relationship_end(&s.r, &s.c, false).unwrap());
    let [gone, _] = both_ways(&s.model, &ours, &theirs, Kind::DeleteUse);
    assert_eq!(gone.relationships().find(|r| r.common.id == s.r).unwrap().target, s.b);

    // A specialization.
    let special = |ed: &mut Editor, keep: bool| {
        let one = Specialization { id: None, name: "VIP".into(), concept_type: "BusinessActor".into(), image_path: None };
        let now = ed.specializations();
        let specializations = if keep { vec![one] } else { Vec::new() };
        ed.execute(Command::ChangeSpecializations { specializations, images: vec![], known: Some(now.iter().map(|s| s.id.clone()).collect()) }).unwrap();
    };
    let base = edit(&s.model, 13, |ed| special(ed, true));
    let ours = edit(&base, 14, |ed| special(ed, false));
    let theirs = edit(&base, 15, |ed| {
        let specialization = Some(ed.specializations()[0].id.clone());
        ed.execute(Command::SetSpecialization { ids: vec![s.a.clone()], specialization }).unwrap();
    });
    let [gone, kept] = both_ways(&base, &ours, &theirs, Kind::DeleteUse);
    assert!(gone == ours && kept == theirs);

    // Of a type the concept does not have any more: Archi would not save that.
    let mut ours = base.clone();
    ours.element_mut(&s.a).unwrap().kind = "BusinessRole".into();
    let merged = run(&base, &ours, &theirs, &undecided());
    let c = only(&merged, Kind::LeftOut);
    assert_eq!((c.field, c.theirs.text.as_deref()), (Some(ComparedField::Specialization), Some("VIP")));
    assert!(merged.model == ours);
}

#[test]
fn a_deleted_folder_that_is_used_comes_back_or_its_contents_move_up() {
    let s = start();
    let business = s.model.folders[BUSINESS].common.id.clone();
    let ours = edit(&s.model, 10, |ed| ed.delete_folder(&s.folder).unwrap());
    let mut new = String::new();
    let theirs = edit(&s.model, 11, |ed| {
        let sub = ed.create_folder(&s.folder, "Online").unwrap();
        new = ed.create_concept("BusinessRole", "Visitor", Some(&sub)).unwrap();
    });
    let parent = |m: &Model, id: &str| {
        let all = m.all_folders();
        all.iter().find(|f| f.folders.iter().any(|f| f.common.id == id) || f.items.iter().any(|i| i.id() == Some(id))).map(|f| f.common.id.clone())
    };
    let [gone, kept] = both_ways(&s.model, &ours, &theirs, Kind::DeleteUse);
    assert!(gone.element(&new).is_some(), "no work is lost with a folder");
    let sub = parent(&gone, &new).unwrap();
    assert_eq!(parent(&gone, &sub), Some(business));
    assert_eq!(parent(&kept, &sub), Some(s.folder.clone()));
}

#[test]
fn both_moved_it() {
    let s = start();
    let business = s.model.folders[BUSINESS].common.id.clone();
    let mut folders = [String::new(), String::new()];
    let base = edit(&s.model, 9, |ed| folders = ["One", "Two"].map(|n| ed.create_folder(&business, n).unwrap()));
    let [ours, theirs] = [(10, 0), (11, 1)].map(|(seed, i): (u64, usize)| edit(&base, seed, |ed| ed.move_to_folder(&s.a, &folders[i]).unwrap()));
    let [o, t] = both_ways(&base, &ours, &theirs, Kind::MoveMove);
    assert!(o == ours && t == theirs);

    // One folder into the other, and the other into the one.
    let ours = edit(&base, 12, |ed| ed.move_to_folder(&folders[0], &folders[1]).unwrap());
    let theirs = edit(&base, 13, |ed| ed.move_to_folder(&folders[1], &folders[0]).unwrap());
    let [o, t] = both_ways(&base, &ours, &theirs, Kind::Cycle);
    assert!(o == ours && t == theirs);
    // The same with figures.
    let ours = edit(&s.model, 14, |ed| drop(ed.nest(&s.fc, &[(s.fa.clone(), 5, 5)], &[]).unwrap()));
    let theirs = edit(&s.model, 15, |ed| drop(ed.nest(&s.fa, &[(s.fc.clone(), 5, 5)], &[]).unwrap()));
    let merged = run(&s.model, &ours, &theirs, &undecided());
    assert_eq!(merged.conflicts[0].kind, Kind::Cycle);
}

#[test]
fn the_rules_are_asked_after_the_merge() {
    // One side makes the element something the other side's new relationship cannot end at.
    let s = start();
    let with_type = |m: &Model, kind: &str| {
        let mut m = m.clone();
        m.element_mut(&s.c).unwrap().kind = kind.into();
        m
    };
    let base = with_type(&s.model, "BusinessRole");
    let ours = edit(&base, 10, |ed| drop(ed.create_relationship("AssignmentRelationship", "", &s.a, &s.c, None).unwrap()));
    let theirs = with_type(&base, "BusinessObject");
    let [o, t] = both_ways(&base, &ours, &theirs, Kind::InvalidRelationship);
    assert_eq!((o.element(&s.c).unwrap().kind.as_str(), o.relationships().count()), ("BusinessRole", 2));
    assert_eq!((t.element(&s.c).unwrap().kind.as_str(), t.relationships().count()), ("BusinessObject", 1));

    // Each side uses the junction for relationships of another type.
    let mut junction = String::new();
    let base = edit(&s.model, 12, |ed| junction = ed.create_concept("Junction", "", None).unwrap());
    let ours = edit(&base, 13, |ed| drop(ed.create_relationship("FlowRelationship", "", &s.a, &junction, None).unwrap()));
    let theirs = edit(&base, 14, |ed| drop(ed.create_relationship("TriggeringRelationship", "", &junction, &s.b, None).unwrap()));
    let [o, t] = both_ways(&base, &ours, &theirs, Kind::Junction);
    assert!(o == ours && t == theirs);
}

#[test]
fn a_connection_drawn_for_a_relationship_that_ends_elsewhere_now() {
    let s = start();
    let mut second = String::new();
    let base = edit(&s.model, 9, |ed| {
        second = ed.create_view("Second", None).unwrap();
        for (e, x) in [(&s.a, 0), (&s.b, 200)] {
            ed.add_element_to_view(&second, e, Bounds { x, y: 0, width: 120, height: 55 }).unwrap();
        }
    });
    let ours = edit(&base, 10, |ed| ed.set_relationship_end(&s.r, &s.c, false).unwrap());
    let theirs = edit(&base, 11, |ed| {
        let [from, to] = [&s.a, &s.b].map(|e| figure_of(ed.model(), e));
        ed.add_relationship_to_view(&s.r, &from, &to).unwrap();
    });
    let [o, t] = both_ways(&base, &ours, &theirs, Kind::ConnectionEnds);
    assert!(o == ours);
    let drawn = |m: &Model| {
        let d = m.diagrams().find(|d| d.common.id == second).unwrap();
        d.children.iter().map(|o| o.source_connections.len()).sum::<usize>()
    };
    assert_eq!((drawn(&t), t.relationships().next().unwrap().target.as_str()), (1, s.b.as_str()));
}

#[test]
fn what_both_added_is_suggested_as_one() {
    let s = start();
    let add = |seed: u64, documentation: &str| {
        edit(&s.model, seed, |ed| {
            let id = ed.create_concept("ApplicationComponent", "CRM", None).unwrap();
            ed.set_documentation(&id, documentation).unwrap();
            ed.create_relationship("ServingRelationship", "", &id, &s.a, None).unwrap();
        })
    };
    let (ours, theirs) = (add(10, "one"), add(11, "other"));
    let merged = run(&s.model, &ours, &theirs, &undecided());
    assert_eq!(
        merged.conflicts.iter().map(|c| (c.kind, c.object_type.as_deref().unwrap())).collect::<Vec<_>>(),
        [(Kind::Duplicate, "ApplicationComponent"), (Kind::Duplicate, "ServingRelationship")]
    );
    assert_eq!((merged.open(), merged.model.elements().filter(|e| e.kind == "ApplicationComponent").count()), (0, 2));
    // "All" says which side wins, not that something is the same.
    let all = MergeDecisions { all: Some(MergeChoice::Theirs), ..Default::default() };
    assert!(run(&s.model, &ours, &theirs, &all).model == merged.model);

    // Made one: with the id of the side that was chosen; what differs is a conflict of its own.
    let mut decisions = MergeDecisions { kinds: [(Kind::Duplicate, MergeChoice::Theirs)].into(), ..Default::default() };
    let one = run(&s.model, &ours, &theirs, &decisions);
    let id = theirs.elements().find(|e| e.kind == "ApplicationComponent").unwrap().common.id.clone();
    assert_eq!(one.conflicts.iter().map(|c| c.kind).collect::<Vec<_>>(), [Kind::UpdateUpdate, Kind::Duplicate, Kind::Duplicate]);
    assert_eq!((one.model.elements().count(), one.model.relationships().count()), (theirs.elements().count(), theirs.relationships().count()));
    decisions.objects.insert(id, MergeChoice::Theirs);
    assert!(run(&s.model, &ours, &theirs, &decisions).model == theirs);
}

#[test]
fn an_order_both_changed_is_only_told() {
    let s = start();
    let reorder = |first: usize| {
        let mut m = s.model.clone();
        let items = &mut m.folders[BUSINESS].items;
        let item = items.remove(first);
        items.insert(0, item);
        m
    };
    let (ours, theirs) = (reorder(1), reorder(2));
    let merged = run(&s.model, &ours, &theirs, &undecided());
    assert_eq!((only(&merged, Kind::Order).information, merged.open()), (true, 0));
    let [o, t] = both_ways(&s.model, &ours, &theirs, Kind::Order);
    assert!(o == ours && t == theirs);
}

#[test]
fn a_figure_nested_for_a_relationship_that_is_gone() {
    let s = start();
    let mut part = String::new();
    let base = edit(&s.model, 9, |ed| part = ed.create_relationship("CompositionRelationship", "", &s.a, &s.c, None).unwrap());
    let ours = edit(&base, 10, |ed| ed.delete_from_model(std::slice::from_ref(&part)).unwrap());
    // Without a connection for the relationship, which would need it.
    let mut theirs = base.clone();
    for item in theirs.folders.iter_mut().flat_map(|f| &mut f.items) {
        if let Item::Diagram(d) = item {
            let child = d.children.pop().unwrap();
            assert_eq!(child.common.id, s.fc);
            d.children[0].children.push(child);
        }
    }
    let merged = run(&base, &ours, &theirs, &undecided());
    let c = only(&merged, Kind::Nesting);
    assert_eq!((c.object_id.as_str(), c.default, merged.open()), (s.fc.as_str(), MergeChoice::Both, 0));
    let on_view = |m: &Model| m.diagrams().next().unwrap().children.len();
    let apart = run(&base, &ours, &theirs, &choose(c, MergeChoice::Ours)).model;
    assert_eq!((on_view(&merged.model), on_view(&apart)), (2, 3));
}

#[test]
fn views_deleted_and_worked_on_and_references_to_them() {
    let s = start();
    let ours = edit(&s.model, 10, |ed| ed.delete_view(&s.view).unwrap());
    let theirs = edit(&s.model, 11, |ed| drop(ed.create_note(&s.view, 0, 200, 100, 50, "Look").unwrap()));
    let [gone, kept] = both_ways(&s.model, &ours, &theirs, Kind::DeleteUse);
    assert!(gone == ours && kept == theirs, "the view with all its figures");

    let theirs = edit(&s.model, 12, |ed| {
        let other = ed.create_view("Other", None).unwrap();
        ed.drop_on_view(&other, std::slice::from_ref(&s.view), 0, 0, false).unwrap();
    });
    let [gone, kept] = both_ways(&s.model, &ours, &theirs, Kind::DeleteUse);
    assert!(kept == theirs);
    assert_eq!(gone.diagrams().map(|d| d.children.len()).collect::<Vec<_>>(), [0], "a view without the reference");
}

#[test]
fn images_and_what_beam_only_keeps() {
    let s = start();
    let image = |ed: &mut Editor, bytes: &[u8]| {
        let image = NewImage { path: "images/x.png".into(), bytes: bytes.to_vec() };
        ed.execute(Command::SetFigureImage { ids: vec![s.fa.clone()], path: Some(image.path.clone()), image: Some(image) }).unwrap();
    };
    let canvas = |m: &Model, text: &str| {
        let mut m = m.clone();
        m.folders.last_mut().unwrap().items.retain(|i| !matches!(i, Item::Other(_)));
        let node = Node::new("element").with_attr("xsi:type", Some("archimate:SketchModel")).with_attr("name", Some(text)).with_attr("id", Some("id-sketch"));
        m.folders.last_mut().unwrap().items.push(Item::Other(Box::new(node)));
        m
    };
    let base = canvas(&s.model, "Sketch");
    let ours = edit(&base, 10, |ed| image(ed, &[1]));
    let theirs = canvas(&base, "Sketch 2");
    let merged = run(&base, &ours, &theirs, &undecided());
    assert_eq!(merged.conflicts, []);
    assert_eq!(merged.model.images["images/x.png"], [1]);
    assert!(to_archimate_xml(&merged.model).contains("Sketch 2"));

    // One side takes the image out, in a file of another version of Archi: the open model still takes the merge.
    let mut newer = canvas(&s.model, "Sketch");
    newer.version = Some("9.9.9".into());
    let merged = run(&ours, &edit(&ours, 13, |ed| ed.rename(&s.a, "A").unwrap()), &newer, &undecided());
    assert!(merged.model.images.is_empty());
    let mut ed = Editor::new(edit(&ours, 13, |ed| ed.rename(&s.a, "A").unwrap()), 14);
    let changes = merged.changes(ed.model());
    ed.apply_changes("Merge", &s.model.common.id, changes).unwrap();
    assert_eq!((name(ed.model(), &s.a), ed.model().version == ours.version), (Some("A"), true));
    assert!(!to_archimate_xml(ed.model()).contains("images/x.png"));

    let theirs = edit(&base, 11, |ed| image(ed, &[2, 3]));
    let [o, t] = both_ways(&base, &ours, &theirs, Kind::UpdateUpdate);
    assert_eq!((&o.images["images/x.png"], &t.images["images/x.png"]), (&vec![1], &vec![2, 3]));

    // Taken out by one, used anew by the other: it is still there.
    let mut without = canvas(&ours, "Sketch 3");
    without.images.clear();
    let merged = merge(&ours, &without, &edit(&ours, 12, |ed| ed.rename(&s.a, "A").unwrap()), &undecided()).unwrap();
    assert_eq!(merged.model.images["images/x.png"], [1]);
}

#[test]
fn files_of_one_model_only() {
    let s = start();
    let mut other = s.model.clone();
    other.common.id = "id-other".into();
    let refused = merge(&s.model, &s.model, &other, &undecided()).unwrap_err();
    assert_eq!(refused, MergeError::DifferentModels { ours: s.model.common.id.clone(), other: "id-other".into() });
}

/// An id that two elements have (story 159). Reading gives one of them a new id that follows from the file.
#[test]
fn damaged_ids() {
    let s = start();
    let twice = |ids: usize| {
        let mut m = s.model.clone();
        let items = &mut m.folders[BUSINESS].items;
        for i in 0..ids {
            let common = archimate_core::Common { id: "id-twice".into(), name: Some(format!("Twin {i}")), ..Default::default() };
            items.push(Item::Element(Box::new(Element { common, kind: "BusinessRole".into() })));
        }
        to_archimate_xml(&m)
    };
    let read = |xml: &str| from_archimate_xml(xml).unwrap();
    // The same damage in all three: each twin is itself.
    let xml = twice(2);
    let (ours, theirs) = (read(&xml.replace("Twin 0", "Ours 0")), read(&xml.replace("Twin 1", "Theirs 1")));
    let merged = run(&read(&xml), &ours, &theirs, &undecided());
    assert_eq!(merged.conflicts, []);
    let names = |m: &Model| m.elements().filter(|e| e.kind == "BusinessRole").map(|e| e.common.name.clone().unwrap()).collect::<Vec<_>>();
    assert_eq!(names(&merged.model), ["Ours 0", "Theirs 1", "Buyer"]);

    // One side has fewer of them, so an id means another twin there: they are not mixed up unnoticed.
    let (xml, two) = (twice(3), twice(3).replace("Twin 0", "Ours 0"));
    let line = |xml: &str, name: &str| xml.lines().find(|l| l.contains(name)).unwrap().to_string();
    let theirs = xml.replace(&format!("{}\n", line(&xml, "Twin 0")), "");
    assert_ne!(theirs, xml);
    let [o, t] = both_ways(&read(&xml), &read(&two), &read(&theirs), Kind::DamagedId);
    assert_eq!(names(&o), ["Ours 0", "Twin 1", "Twin 2", "Buyer"]);
    assert_eq!(names(&t), ["Twin 1", "Twin 2", "Buyer"]);
    assert!(!is_damaged(&o) && !is_damaged(&t));
}
