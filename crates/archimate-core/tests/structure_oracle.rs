//! Model structure against real Archi: folders, views, groups, notes, plain connections, moving
//! into folders, deleting a view and a folder. The same steps as tests/build-fixture-structure.ajs
//! (jArchi uses Archi's own `ArchimateDiagramModelFactory`, as the palette does) must give
//! tests/fixtures/expected/structure.archimate.

use std::collections::{HashMap, HashSet};

use archimate_core::edit::Editor;
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, Model};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");
const EXPECTED: &str = include_str!("../../../tests/fixtures/expected/structure.archimate");

fn is_generated(v: &str) -> bool {
    v.len() == 35 && v.starts_with("id-") && v[3..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Attribute order aside; ids not in basic.archimate become `new-N` by first appearance.
fn normalize(mut n: Node, known: &HashSet<String>, map: &mut HashMap<String, String>) -> Node {
    for (_, v) in n.attrs.iter_mut() {
        *v = v
            .split(' ')
            .map(|t| {
                if is_generated(t) && !known.contains(t) {
                    let next = format!("new-{}", map.len());
                    map.entry(t.to_string()).or_insert(next).clone()
                } else {
                    t.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    n.attrs.sort();
    n.text = n.text.replace("\r\n", "\n");
    n.children = n.children.into_iter().map(|c| normalize(c, known, map)).collect();
    n
}

fn id_of(m: &Model, name: &str) -> String {
    m.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

fn folder(m: &Model, kind: &str) -> String {
    m.folders.iter().find(|f| f.kind.as_deref() == Some(kind)).unwrap().common.id.clone()
}

#[test]
fn structure_edits_match_archi() {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 11);
    let m = ed.model().clone();
    let (customer, buyer) = (id_of(&m, "Customer"), id_of(&m, "Buyer"));
    let assignment = "id-63bc0e8a70bd4c7289099687ab248585";

    // 1. A user folder in Views with a view in it.
    let team = ed.create_folder(&folder(&m, "diagrams"), "Team Views").unwrap();
    let overview = ed.create_view("Overview", Some(&team)).unwrap();
    // 2. Group, note, objects, an ArchiMate connection and a plain one.
    let group = ed.create_group(&overview, 20, 20, -1, -1).unwrap();
    let note = ed.create_note(&overview, 500, 20, -1, -1, "First line\nSecond line").unwrap();
    let c = ed.add_element_to_view(&group, &customer, Bounds { x: 20, y: 40, width: -1, height: -1 }).unwrap();
    let b = ed.add_element_to_view(&overview, &buyer, Bounds { x: 300, y: 300, width: -1, height: -1 }).unwrap();
    ed.add_relationship_to_view(assignment, &c, &b).unwrap();
    ed.create_plain_connection(&note, &b).unwrap();
    // 3. Move into new user folders.
    let actors = ed.create_folder(&folder(&m, "business"), "Actors").unwrap();
    ed.move_to_folder(&customer, &actors).unwrap();
    let assignments = ed.create_folder(&folder(&m, "relations"), "Assignments").unwrap();
    ed.move_to_folder(assignment, &assignments).unwrap();
    // 4. A view created and deleted again.
    let scratch = ed.create_view("Scratch", None).unwrap();
    ed.delete_view(&scratch).unwrap();
    // 5. A folder with a goal, deleted with its content.
    let temp = ed.create_folder(&folder(&m, "motivation"), "Temp").unwrap();
    ed.create_concept("Goal", "Temp Goal", Some(&temp)).unwrap();
    ed.delete_folder(&temp).unwrap();

    let known: HashSet<String> = BASIC.match_indices("id-").map(|(i, _)| BASIC[i..i + 35].to_string()).filter(|s| is_generated(s)).collect();
    let actual = to_archimate_xml(ed.model());
    let a = normalize(xml::parse(&actual).unwrap(), &known, &mut HashMap::new());
    let e = normalize(xml::parse(EXPECTED).unwrap(), &known, &mut HashMap::new());
    assert_eq!(a, e, "\n--- beam ---\n{actual}");

    // Every step undoes back to the original file.
    while ed.undo().is_some() {}
    assert_eq!(
        normalize(xml::parse(&to_archimate_xml(ed.model())).unwrap(), &known, &mut HashMap::new()),
        normalize(xml::parse(BASIC).unwrap(), &known, &mut HashMap::new())
    );
}

#[test]
fn moving_needs_the_same_top_level_folder() {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 12);
    let m = ed.model().clone();
    let strategy_sub = ed.create_folder(&folder(&m, "strategy"), "S").unwrap();
    assert!(ed.move_to_folder(&id_of(&m, "Customer"), &strategy_sub).is_err());
    // A folder can't go into its own sub-folder.
    let inner = ed.create_folder(&strategy_sub, "Inner").unwrap();
    assert!(ed.move_to_folder(&strategy_sub, &inner).is_err());
    // Top-level folders can't be deleted.
    assert!(ed.delete_folder(&folder(&m, "business")).is_err());
}
