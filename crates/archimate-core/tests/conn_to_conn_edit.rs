//! Creating and reconnecting connections that end on another connection (relationship to
//! relationship, backlog 38). The fixture tests/fixtures/conn-to-conn.archimate was built by real
//! Archi (tests/build-fixture-conn-to-conn.ajs); Beam recreates its last association and must write
//! the same XML.

use archimate_core::edit::{EditError, Editor};
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml};

const FIXTURE: &str = include_str!("../../../tests/fixtures/conn-to-conn.archimate");
const VIEW: &str = "id-09346124824a4d31b37920898364db21";
/// Association Rule -> (Event triggers Step), drawn from the Rule figure to the triggering connection.
const ASSOCIATION: &str = "id-2c3ceced6aad4711bbd7fd4fbf458162";
const ASSOCIATION_CONN: &str = "id-c58e14a363b1498bb885febad9367fcb";
const RULE_FIGURE: &str = "id-ca28601f75eb444d9f341fba731cff56";
const TRIGGERING_CONN: &str = "id-1f2f5497d1744ee98f52a7528e3d18ad";
/// Assignment Actor -> Role and its connection (another association already ends on it).
const ASSIGNMENT: &str = "id-ba458e692c304c0199b81a8c5ea81094";
const ASSIGNMENT_CONN: &str = "id-bafde0a42ec641009e6cc745832df2cf";
const ACCESS_CONN: &str = "id-898c16a300ac41d09e50209ff86fba39";

/// Attribute order aside, and without the bendpoint Archi's script added to the association.
fn normalize(mut n: Node) -> Node {
    n.attrs.sort();
    n.text = n.text.replace("\r\n", "\n");
    if n.attr("id") == Some(ASSOCIATION_CONN) {
        n.children.retain(|c| c.name != "bendpoint");
    }
    n.children = n.children.into_iter().map(normalize).collect();
    n
}

fn same(actual: &str, expected: &str) -> bool {
    normalize(xml::parse(actual).unwrap()) == normalize(xml::parse(expected).unwrap())
}

#[test]
fn an_association_to_a_connection_is_written_as_archi_writes_it() {
    let mut ed = Editor::new(from_archimate_xml(FIXTURE).unwrap(), 38);
    ed.delete_from_model(&[ASSOCIATION.to_string()]).unwrap();
    assert!(!same(&to_archimate_xml(ed.model()), FIXTURE));

    let created = ed.create_connection(VIEW, RULE_FIGURE, TRIGGERING_CONN, "AssociationRelationship").unwrap();
    let written = to_archimate_xml(ed.model()).replace(created.concept.as_deref().unwrap(), ASSOCIATION).replace(&created.diagram, ASSOCIATION_CONN);
    assert!(same(&written, FIXTURE), "\n--- beam ---\n{written}");

    // One undo step removes relationship and connection, including the target's list entry.
    ed.undo().unwrap();
    let undone = to_archimate_xml(ed.model());
    assert!(!undone.contains(&created.diagram) && !undone.contains(created.concept.as_deref().unwrap()));
}

#[test]
fn only_relationships_archi_allows_on_a_relationship() {
    let mut ed = Editor::new(from_archimate_xml(FIXTURE).unwrap(), 39);
    // A triggering relationship cannot end on a relationship (Archi's matrix: Relationship column).
    assert!(matches!(ed.create_connection(VIEW, RULE_FIGURE, TRIGGERING_CONN, "TriggeringRelationship"), Err(EditError::NotAllowed { .. })));
}

#[test]
fn reconnecting_a_target_onto_another_connection() {
    let mut ed = Editor::new(from_archimate_xml(FIXTURE).unwrap(), 40);
    // Move the association's end from the triggering connection to the assignment connection.
    ed.reconnect(ASSOCIATION_CONN, ASSIGNMENT_CONN, false).unwrap();
    let rel = ed.model().relationships().find(|r| r.common.id == ASSOCIATION).unwrap();
    assert_eq!(rel.target, ASSIGNMENT);
    let xml = to_archimate_xml(ed.model());
    let doc = xml::parse(&xml).unwrap();
    let mut lists = Vec::new();
    fn walk<'a>(n: &'a Node, out: &mut Vec<(&'a str, &'a str)>) {
        if let (Some(id), Some(t)) = (n.attr("id"), n.attr("targetConnections")) {
            out.push((id, t));
        }
        n.children.iter().for_each(|c| walk(c, out));
    }
    walk(&doc, &mut lists);
    assert!(lists.iter().any(|(id, t)| *id == ASSIGNMENT_CONN && t.contains(ASSOCIATION_CONN)));
    assert!(!lists.iter().any(|(id, _)| *id == TRIGGERING_CONN), "the old target keeps no list");

    // Not onto itself, and not onto a connection that ends on it (no cycles).
    ed.undo().unwrap();
    assert!(ed.reconnect(ASSOCIATION_CONN, ASSOCIATION_CONN, false).is_err());
    // Its source onto the access connection: relationship to relationship, which Archi refuses.
    assert!(ed.reconnect(ASSOCIATION_CONN, ACCESS_CONN, true).is_err());
    assert!(same(&to_archimate_xml(ed.model()), FIXTURE));
}

// ───── connections that start on connections (tests/fixtures/conn-from-conn.archimate) ─────

const FROM: &str = include_str!("../../../tests/fixtures/conn-from-conn.archimate");
const FROM_VIEW: &str = "id-aa2e157d389c4a3fa4baf8c6bfa46c5a";
/// Access App -> Data and its connection (on the App figure).
const ACCESS_REL: &str = "id-2d15049eb2e742eca3c9755784d13e12";
const ACCESS: &str = "id-8e74aa0d5d7b4527863df9ba211ac239";
/// C1 serving Server -> Portal, C2 association C1 -> Goal (with a bendpoint), C3 association C2 -> Owner.
const C1: &str = "id-c36301695e5c4f13884db8f1d684585f";
const C2: &str = "id-ab6a5e208e874e8bb8aa97cfa6f410a1";
const C3: &str = "id-6d8ec82ceb0d4e259ba6a376a9a35050";
const C3_REL: &str = "id-f8f0b974e05042e59d64fb3235e8cc1a";
const OWNER_FIGURE: &str = "id-67fc5e400d164687813544cfb828720c";
/// Plain line C1 -> Note C.
const PLAIN: &str = "id-a0989fbd7f76466ea99cc3cf9fcb4667";
const NOTE_C: &str = "id-89f25e7d6e7f4c1d90962119060c52ac";

fn same_xml(actual: &str, expected: &str) -> bool {
    let n = |s: &str| {
        fn sort(mut n: Node) -> Node {
            n.attrs.sort();
            n.text = n.text.replace("\r\n", "\n");
            n.children = n.children.into_iter().map(sort).collect();
            n
        }
        sort(xml::parse(s).unwrap())
    };
    n(actual) == n(expected)
}

#[test]
fn a_connection_from_a_connection_is_nested_as_archi_writes_it() {
    let mut ed = Editor::new(from_archimate_xml(FROM).unwrap(), 41);
    // C3 starts on C2, which starts on C1: delete and draw it again.
    ed.delete_from_model(&[C3_REL.to_string()]).unwrap();
    let created = ed.create_connection(FROM_VIEW, C2, OWNER_FIGURE, "AssociationRelationship").unwrap();
    let written = to_archimate_xml(ed.model()).replace(created.concept.as_deref().unwrap(), C3_REL).replace(&created.diagram, C3);
    assert!(same_xml(&written, FROM), "\n--- beam ---\n{written}");

    // The plain line from C1 to a note, the same way.
    ed.delete_diagram_component(PLAIN).unwrap();
    let id = ed.create_plain_connection(C1, NOTE_C).unwrap();
    let written = to_archimate_xml(ed.model()).replace(created.concept.as_deref().unwrap(), C3_REL).replace(&created.diagram, C3).replace(&id, PLAIN);
    assert!(same_xml(&written, FROM), "\n--- beam ---\n{written}");

    // Archi's matrix: from a relationship only an association, and never to a relationship.
    assert!(matches!(ed.create_connection(FROM_VIEW, C2, OWNER_FIGURE, "ServingRelationship"), Err(EditError::NotAllowed { .. })));
    assert!(matches!(ed.create_connection(FROM_VIEW, C1, ACCESS, "AssociationRelationship"), Err(EditError::NotAllowed { .. })));
}

#[test]
fn moving_a_source_end_onto_another_connection_takes_its_nested_connections_along() {
    let mut ed = Editor::new(from_archimate_xml(FROM).unwrap(), 42);
    // C2 (with C3 starting on it) moves from C1 to the access connection on another figure.
    ed.reconnect(C2, ACCESS, true).unwrap();
    let rel = ed.model().relationships().find(|r| r.common.id == "id-a3b161d3234c4ff99058f7255e90388e").unwrap();
    assert_eq!(rel.source, ACCESS_REL);
    let doc = xml::parse(&to_archimate_xml(ed.model())).unwrap();
    fn find<'a>(n: &'a Node, id: &str) -> Option<&'a Node> {
        if n.attr("id") == Some(id) {
            return Some(n);
        }
        n.children.iter().find_map(|c| find(c, id))
    }
    let access = find(&doc, ACCESS).unwrap();
    let c2 = access.children.iter().find(|c| c.attr("id") == Some(C2)).expect("C2 nested in the access connection");
    assert!(c2.children.iter().any(|c| c.attr("id") == Some(C3)), "C3 still nested in C2");
    assert!(!find(&doc, C1).unwrap().children.iter().any(|c| c.attr("id") == Some(C2)));

    // Not onto a connection that starts on it (C3), not onto a plain line.
    assert!(ed.reconnect(C2, C3, true).is_err());
    assert!(ed.reconnect(C2, PLAIN, true).is_err());

    ed.undo().unwrap();
    assert!(same_xml(&to_archimate_xml(ed.model()), FROM));
}

/// Found by the property tests of story 144: with a relationship as its own source, its connection
/// became its own source, too, and was gone when the file was read again.
#[test]
fn a_relationship_that_starts_on_itself_loses_its_connection() {
    let mut ed = Editor::new(from_archimate_xml(FIXTURE).unwrap(), 5);
    let actor = ed.indexed().connection(ASSIGNMENT_CONN).unwrap().1.common.id.clone();
    let made = ed.create_connection(VIEW, &actor, RULE_FIGURE, "AssociationRelationship").unwrap();
    let association = made.concept.unwrap();
    ed.set_relationship_end(&association, &association, true).unwrap();
    assert_eq!(ed.indexed().relationship(&association).unwrap().source, association);
    assert!(ed.indexed().connection(&made.diagram).is_none());
    assert!(from_archimate_xml(&to_archimate_xml(ed.model())).unwrap() == *ed.model());
}
