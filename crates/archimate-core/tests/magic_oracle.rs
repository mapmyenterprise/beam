//! The Magic Connector (story 90a) against real Archi: tests/build-fixture-magic-connector.ajs runs the
//! tool's own "Create Element" commands on basic.archimate and writes what its menus offer. Beam must
//! write the same XML tree (one undo step, exact undo/redo) and offer the same menus.

use archimate_core::edit::{Created, EditError, Editor};
use archimate_core::magic::MagicRelation;
use archimate_core::rules::Violation;
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");
const MENUS: &str = include_str!("../../../tests/fixtures/expected/magic-connector-menus.txt");

fn normalize(mut n: Node) -> Node {
    n.attrs.sort();
    n.children = n.children.into_iter().map(normalize).collect();
    n
}

/// Ids in `xml` that `base` doesn't have, in order of first appearance.
fn new_ids(xml: &str, base: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, _) in xml.match_indices("\"id-") {
        let id: String = xml[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        if !base.contains(&id) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// Compare as XML trees; ids Beam generated are mapped onto the ones Archi generated, by position.
fn assert_same_xml(actual: &str, expected: &str) {
    let (ours, theirs) = (new_ids(actual, BASIC), new_ids(expected, BASIC));
    assert_eq!(ours.len(), theirs.len(), "new ids: Beam {ours:?}, Archi {theirs:?}\n--- actual ---\n{actual}");
    let mut mapped = actual.to_string();
    for (o, t) in ours.iter().zip(&theirs) {
        mapped = mapped.replace(o.as_str(), t);
    }
    let (a, e) = (normalize(xml::parse(&mapped).unwrap()), normalize(xml::parse(expected).unwrap()));
    assert_eq!(a, e, "\n--- actual ---\n{mapped}");
}

fn editor() -> Editor {
    Editor::new(from_archimate_xml(BASIC).unwrap(), 11)
}

fn element_id(m: &Model, name: &str) -> String {
    m.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

fn view_id(m: &Model) -> String {
    m.diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap().common.id.clone()
}

/// Figure on the Main View showing the element called `name`.
fn object_id(m: &Model, name: &str) -> String {
    let el = element_id(m, name);
    let d = m.diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap();
    fn find(objs: &[archimate_core::DiagramObject], el: &str) -> Option<String> {
        objs.iter().find_map(|o| if o.archimate_element.as_deref() == Some(el) { Some(o.common.id.clone()) } else { find(&o.children, el) })
    }
    find(&d.children, &el).unwrap()
}

fn group_id(m: &Model) -> String {
    let d = m.diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap();
    d.children.iter().find(|o| o.kind == "Group").unwrap().common.id.clone()
}

fn check_scenario(expected: &str, action: impl FnOnce(&mut Editor) -> Vec<Created>) {
    let mut ed = editor();
    let created = action(&mut ed);
    assert_eq!(created.len(), 2);
    assert_same_xml(&to_archimate_xml(ed.model()), expected);
    assert_eq!(ed.history().undo.as_deref(), Some("Create Element"));
    assert!(ed.index_mismatches().is_empty());

    ed.undo().unwrap();
    assert_same_xml(&to_archimate_xml(ed.model()), BASIC);
    assert!(!ed.history().dirty);

    ed.redo().unwrap();
    assert_same_xml(&to_archimate_xml(ed.model()), expected);
}

#[test]
fn new_element_on_the_view_matches_archi() {
    check_scenario(include_str!("../../../tests/fixtures/expected/magic-new-role.archimate"), |ed| {
        let (v, customer) = (view_id(ed.model()), object_id(ed.model(), "Customer"));
        ed.create_element_and_connection(&v, "BusinessRole", 840, 40, &customer, "AssignmentRelationship").unwrap()
    });
}

#[test]
fn new_grouping_in_a_group_matches_archi() {
    // A Grouping figure gets textAlignment="1" (GroupingUIProvider), and a Group can take it.
    check_scenario(include_str!("../../../tests/fixtures/expected/magic-into-group.archimate"), |ed| {
        let (g, customer) = (group_id(ed.model()), object_id(ed.model(), "Customer"));
        ed.create_element_and_connection(&g, "Grouping", 24, 36, &customer, "AssociationRelationship").unwrap()
    });
}

#[test]
fn new_junction_matches_archi() {
    // Archi names it "Junction" (getDefaultName) and gives it 15 x 15.
    check_scenario(include_str!("../../../tests/fixtures/expected/magic-junction.archimate"), |ed| {
        let (v, order) = (view_id(ed.model()), object_id(ed.model(), "Place Order"));
        ed.create_element_and_connection(&v, "Junction", 840, 200, &order, "TriggeringRelationship").unwrap()
    });
}

#[test]
fn from_a_relationship_matches_archi() {
    // The source is the assignment's connection: Archi nests the new connection in it.
    check_scenario(include_str!("../../../tests/fixtures/expected/magic-from-relation.archimate"), |ed| {
        let m = ed.model();
        let v = view_id(m);
        let d = m.diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap();
        let customer = object_id(m, "Customer");
        let conn = d.children.iter().find(|o| o.common.id == customer).unwrap().source_connections[0].common.id.clone();
        ed.create_element_and_connection(&v, "CourseOfAction", 840, 320, &conn, "AssociationRelationship").unwrap()
    });
}

#[test]
fn refuses_what_archi_does_not_offer() {
    let mut ed = editor();
    let (v, customer) = (view_id(ed.model()), object_id(ed.model(), "Customer"));
    // Actor -> Goal: no assignment in the matrix.
    let err = ed.create_element_and_connection(&v, "Goal", 840, 40, &customer, "AssignmentRelationship").unwrap_err();
    assert_eq!(err, EditError::NotAllowed { violation: Violation::NotAllowed });
    assert!(ed.history().undo.is_none());
    // Not a container: a Note.
    let note = ed.model().diagrams().find(|d| d.common.id == v).unwrap().children.iter().find(|o| o.kind == "Note").unwrap().common.id.clone();
    assert!(matches!(
        ed.create_element_and_connection(&note, "BusinessRole", 0, 0, &customer, "AssignmentRelationship"),
        Err(EditError::InvalidParent { .. })
    ));
}

fn menu_lines(label: &str, menu: &[MagicRelation]) -> Vec<String> {
    menu.iter()
        .flat_map(|r| r.groups.iter().map(move |g| format!("new|{label}|{}|{}|{}", r.kind, g.label, g.kinds.join(","))))
        .collect()
}

#[test]
fn menus_match_archi() {
    let ed = editor();
    let m = ed.model();
    let fig = |name: &str| object_id(m, name);
    let d = m.diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap();
    let junction = d.children.iter().find(|o| o.archimate_element.as_deref().is_some_and(|e| m.elements().any(|x| x.common.id == e && x.kind == "Junction"))).unwrap();
    let performs = d.children.iter().find(|o| o.common.id == fig("Buyer")).unwrap().source_connections[0].common.id.clone();
    let sales = {
        let sv = m.diagrams().find(|d| d.common.name.as_deref() == Some("Second View")).unwrap();
        sv.children[0].common.id.clone()
    };
    let mut lines = Vec::new();
    lines.extend(menu_lines("Customer", &ed.magic_new_target_menu(&fig("Customer"))));
    lines.extend(menu_lines("Junction", &ed.magic_new_target_menu(&junction.common.id)));
    lines.extend(menu_lines("performs", &ed.magic_new_target_menu(&performs)));
    lines.extend(menu_lines("Sales", &ed.magic_new_target_menu(&sales)));

    let rules = ed.rules();
    let concept = |name: &str| {
        m.elements()
            .find(|e| e.common.name.as_deref() == Some(name))
            .map(|e| e.common.id.clone())
            .or_else(|| m.relationships().find(|r| r.common.name.as_deref() == Some(name)).map(|r| r.common.id.clone()))
            .unwrap_or_else(|| m.elements().find(|e| e.kind == "Junction").unwrap().common.id.clone())
    };
    for (s, t) in [("Customer", "Buyer"), ("Place Order", "Customer"), ("Buyer", "Junction"), ("Customer", "performs"), ("Sales", "Place Order")] {
        let (sc, tc) = (concept(s), concept(t));
        lines.push(format!("pair|{s}|{t}|{}|{}", rules.valid_relationships(&sc, &tc).join(","), rules.valid_relationships(&tc, &sc).join(",")));
    }
    let expected: Vec<&str> = MENUS.lines().collect();
    assert_eq!(lines, expected);
}
