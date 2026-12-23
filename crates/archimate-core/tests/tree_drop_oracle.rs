//! Dropping model tree items on a view (story 98) against Archi's own `ArchimateDNDEditPolicy`
//! (tests/build-fixture-tree-drop.ajs): the same figures, places and connections on every view.
//! Archi adds the connections in the order of its hash sets, so they are compared without order.

use std::collections::HashMap;

use archimate_core::edit::{EditError, Editor};
use archimate_core::view::render_view;
use archimate_core::{from_archimate_xml, to_archimate_xml, Diagram, DiagramObject, Model};

const BEFORE: &str = include_str!("../../../tests/fixtures/tree-drop.archimate");
const AFTER: &str = include_str!("../../../tests/fixtures/expected/tree-drop.archimate");
const SCENARIOS: &str = include_str!("../../../tests/fixtures/expected/tree-drop.txt");

/// A view without the ids Archi and Beam make up: figures by their place in the tree, then the
/// connections in alphabetical order.
fn describe(d: &Diagram) -> Vec<String> {
    fn figures(list: &[DiagramObject], path: &str, out: &mut Vec<String>, names: &mut HashMap<String, String>) {
        for (i, o) in list.iter().enumerate() {
            let path = format!("{path}/{i}");
            let mut attrs: Vec<String> = o.common.extra_attrs.iter().map(|(k, v)| format!("{k}={v}")).collect();
            attrs.sort();
            out.push(format!("{path} {} {:?} {:?} {}", o.kind, o.archimate_element, o.bounds, attrs.join(" ")));
            names.insert(o.common.id.clone(), path.clone());
            figures(&o.children, &path, out, names);
        }
    }
    fn connections<'a>(list: &'a [DiagramObject], out: &mut Vec<&'a archimate_core::Connection>) {
        for o in list {
            out.extend(&o.source_connections);
            connections(&o.children, out);
        }
    }
    let (mut out, mut names, mut conns) = (Vec::new(), HashMap::new(), Vec::new());
    figures(&d.children, "", &mut out, &mut names);
    connections(&d.children, &mut conns);
    for c in &conns {
        names.insert(c.common.id.clone(), format!("({})", c.archimate_relationship.as_deref().unwrap_or("")));
    }
    let mut lines: Vec<String> =
        conns.iter().map(|c| format!("{} -> {} {:?} {:?}", names[&c.source], names[&c.target], c.archimate_relationship, c.common.extra_attrs)).collect();
    lines.sort();
    out.extend(lines);
    out
}

fn view<'m>(m: &'m Model, name: &str) -> &'m Diagram {
    m.diagrams().find(|d| d.common.name.as_deref() == Some(name)).unwrap()
}

#[test]
fn drops_add_what_archi_adds() {
    let expected = from_archimate_xml(AFTER).unwrap();
    let mut ed = Editor::new(from_archimate_xml(BEFORE).unwrap(), 98);
    let mut steps = 0;
    for line in SCENARIOS.lines() {
        let f: Vec<&str> = line.split('|').collect();
        let [name, container, at, connections, items, command] = f[..] else { panic!("{line}") };
        let (x, y) = at.split_once(',').unwrap();
        let (mut x, mut y): (i32, i32) = (x.parse().unwrap(), y.parse().unwrap());
        // As the canvas does it: relative to the container's figure.
        if let Some(n) = render_view(ed.model(), view(ed.model(), name)).nodes.iter().find(|n| n.id == container) {
            (x, y) = (x - n.x as i32, y - n.y as i32);
        }
        let items: Vec<String> = items.split(',').map(str::to_string).collect();
        let result = ed.drop_on_view(container, &items, x, y, connections == "true");
        if command == "true" {
            assert!(!result.unwrap_or_else(|e| panic!("{name}: {e:?}")).is_empty());
            assert_eq!(ed.history().undo.as_deref(), Some("Add Elements"));
            steps += 1;
        } else {
            assert_eq!(result, Err(EditError::Empty), "{name}");
        }
        assert_eq!(describe(view(ed.model(), name)), describe(view(&expected, name)), "{name}");
    }
    assert_eq!(steps, 17, "scenarios with a command");
    assert!(ed.index_mismatches().is_empty());

    let done = to_archimate_xml(ed.model());
    for _ in 0..steps {
        ed.undo().unwrap();
    }
    assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(&from_archimate_xml(BEFORE).unwrap()));
    for _ in 0..steps {
        ed.redo().unwrap();
    }
    assert_eq!(to_archimate_xml(ed.model()), done);
}

#[test]
fn the_nesting_dialog_asks_about_the_dropped_elements() {
    let mut ed = Editor::new(from_archimate_xml(BEFORE).unwrap(), 98);
    let m = ed.model().clone();
    let v = view(&m, "partial");
    let element = |name: &str| m.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone();
    let relationship = |name: &str| m.relationships().find(|r| r.common.name.as_deref() == Some(name)).unwrap().common.id.clone();
    let app = v.children.iter().find(|o| o.archimate_element == Some(element("App"))).unwrap().common.id.clone();

    // A relationship's missing end is an element of the drop too; folders add nothing.
    let items = [relationship("realizes"), element("Lone"), m.folders[0].common.id.clone()];
    assert_eq!(ed.drop_elements(&app, &items), [element("Service"), element("Lone")]);

    let command = archimate_core::edit::Command::DropOnView {
        parent: app.clone(),
        items: vec![element("Service")],
        x: 20,
        y: 40,
        connections: false,
        relations: vec![archimate_core::edit::NestRelation { child: element("Service"), kind: "RealizationRelationship".into() }],
    };
    ed.execute(command).unwrap();
    assert_eq!(ed.model().relationships().count(), m.relationships().count() + 1);
    let r = ed.model().relationships().last().unwrap();
    assert_eq!((r.source.clone(), r.target.clone()), (element("App"), element("Service")));
    ed.undo().unwrap();
    assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(&m));
}

/// Story 99: Archi's `getExistingRelationshipsOfType`, and "Select" in its dialog, also when an end
/// is a relationship.
#[test]
fn an_existing_relationship_can_be_shown_again() {
    let mut ed = Editor::new(from_archimate_xml(BEFORE).unwrap(), 99);
    let m = ed.model().clone();
    let v = view(&m, "to relation");
    let figure = |name: &str| {
        let e = m.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone();
        v.children.iter().find(|o| o.archimate_element.as_ref() == Some(&e)).unwrap()
    };
    let (actor, role) = (figure("Actor").common.id.clone(), figure("Role").common.id.clone());
    let names = |ed: &Editor, kind: &str, a: &str, b: &str| ed.existing_relationships(kind, a, b).into_iter().map(|r| r.name).collect::<Vec<_>>();
    assert_eq!(names(&ed, "AssociationRelationship", &actor, &role), ["second"]);
    assert_eq!(names(&ed, "AssociationRelationship", &role, &actor), [""; 0], "only in this direction");
    assert_eq!(names(&ed, "TriggeringRelationship", &actor, &role), [""; 0]);

    let assigned = ed.existing_relationships("AssignmentRelationship", &actor, &role).remove(0);
    ed.rename(&assigned.id, "").unwrap();
    assert_eq!(names(&ed, "AssignmentRelationship", &actor, &role), ["Assignment relation"]);
    ed.undo().unwrap();

    ed.add_relationship_to_view(&assigned.id, &actor, &role).unwrap();
    assert_eq!(ed.model().relationships().count(), m.relationships().count());
    ed.undo().unwrap();

    // Object -> the connection of "assigned".
    let object = ed.drop_on_view(&v.common.id, &[m.elements().find(|e| e.common.name.as_deref() == Some("Object")).unwrap().common.id.clone()], 0, 300, false);
    let object = object.unwrap().remove(0);
    let connection = figure("Actor").source_connections[0].common.id.clone();
    let about = ed.existing_relationships("AssociationRelationship", &object, &connection).remove(0);
    assert_eq!(about.name, "about");
    ed.add_relationship_to_view(&about.id, &object, &connection).unwrap();
    assert_eq!(ed.add_relationship_to_view(&about.id, &connection, &object), Err(EditError::EndsMismatch));
    assert!(ed.index_mismatches().is_empty());
}
