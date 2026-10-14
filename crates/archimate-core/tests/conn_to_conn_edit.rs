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
    // The source end cannot be a connection yet (Archi nests such connections; not modelled).
    assert!(ed.reconnect(ASSOCIATION_CONN, ACCESS_CONN, true).is_err());
    assert!(same(&to_archimate_xml(ed.model()), FIXTURE));
}
