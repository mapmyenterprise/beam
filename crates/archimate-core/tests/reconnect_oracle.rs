//! Reconnecting relationship ends against real Archi: tests/build-fixture-reconnect.ajs sets up
//! tests/fixtures/expected/reconnect-before.archimate, changes ends with jArchi (`rel.source = x`,
//! the same propagation as Archi's GUI reconnect for other views) and saves reconnect.archimate.
//! Beam replays the scenarios A–D by id and must get the same file, child and list order included.

use archimate_core::edit::{EditError, Editor};
use archimate_core::xml::{self, Node};
use archimate_core::{from_archimate_xml, to_archimate_xml};

const BEFORE: &str = include_str!("../../../tests/fixtures/expected/reconnect-before.archimate");
const AFTER: &str = include_str!("../../../tests/fixtures/expected/reconnect.archimate");

const PERFORMS: &str = "id-04b1dceb7af14068bddea011f4604017";
const CUSTOMER_TO_BUYER: &str = "id-63bc0e8a70bd4c7289099687ab248585";
const REALIZATION: &str = "id-2b49316f65534662ab69737469860841";
const COMPOSITION: &str = "id-5ec73869afbc4366b301ac55842abaed";
const CUSTOMER: &str = "id-50a15649314e4be7a303cc1c540020ab";
const PLACE_ORDER: &str = "id-5be61322849e4aba94f2309c17749d26";
const PAYMENT_SERVICE: &str = "id-ba26fa9b34e946109073e2f110203c1a";
const GROW_REVENUE: &str = "id-318c22cfcf464d308ae05eef79d7c72a";

fn normalize(mut n: Node) -> Node {
    n.attrs.sort();
    n.text = n.text.replace("\r\n", "\n");
    n.children = n.children.into_iter().map(normalize).collect();
    n
}

fn assert_same(actual: &str, expected: &str) {
    assert_eq!(normalize(xml::parse(actual).unwrap()), normalize(xml::parse(expected).unwrap()), "\n--- beam ---\n{actual}");
}

#[test]
fn reconnect_scenarios_match_archi() {
    let mut ed = Editor::new(from_archimate_xml(BEFORE).unwrap(), 31);
    // A: source of "performs" Buyer -> Customer (shown once, on Main View): the connection moves.
    ed.set_relationship_end(PERFORMS, CUSTOMER, true).unwrap();
    // B: Customer -> Buyer gets target Place Order, which only Main View shows: moved there,
    //    deleted on Second View together with the association connection attached to it.
    ed.set_relationship_end(CUSTOMER_TO_BUYER, PLACE_ORDER, false).unwrap();
    // C: target to a concept on no view: every connection goes, the model changes.
    ed.set_relationship_end(REALIZATION, PAYMENT_SERVICE, false).unwrap();
    // D: not allowed, nothing changes.
    for (end, concept) in [(false, CUSTOMER), (true, GROW_REVENUE)] {
        assert!(matches!(ed.set_relationship_end(COMPOSITION, concept, end), Err(EditError::NotAllowed { .. })));
    }
    assert_same(&to_archimate_xml(ed.model()), AFTER);

    // Each scenario is one undo step.
    for _ in 0..3 {
        ed.undo().unwrap();
    }
    assert_same(&to_archimate_xml(ed.model()), BEFORE);
}

#[test]
fn dragging_the_end_in_the_ui_gives_the_same_as_archi() {
    // Scenario A through the UI path: drag the source end of the "performs" connection onto the
    // Customer object on Main View.
    let mut ed = Editor::new(from_archimate_xml(BEFORE).unwrap(), 32);
    let mut via_model = Editor::new(from_archimate_xml(BEFORE).unwrap(), 33);
    ed.reconnect("id-df6b2378ac8b411cb7065670d8901d10", "id-84ad6d43d1074faebf554f76ee53059c", true).unwrap();
    via_model.set_relationship_end(PERFORMS, CUSTOMER, true).unwrap();
    assert_same(&to_archimate_xml(ed.model()), &to_archimate_xml(via_model.model()));
    assert_eq!(ed.history().undo.as_deref(), Some("Change Source Connection"));
    // Onto the same object again: nothing to do.
    assert!(matches!(ed.reconnect("id-df6b2378ac8b411cb7065670d8901d10", "id-84ad6d43d1074faebf554f76ee53059c", true), Err(EditError::Empty)));
}

#[test]
fn reconnecting_onto_the_other_end_makes_a_loop_with_bendpoints() {
    let mut ed = Editor::new(from_archimate_xml(BEFORE).unwrap(), 34);
    // Composition App Server -> Runtime: a self-composition on App Server is allowed by Archi.
    let server_obj = "id-35adb8da932b43429f9ac595c836014f";
    ed.reconnect("id-4afe4790085b477597da490a0b6da95e", server_obj, false).unwrap();
    let xml = to_archimate_xml(ed.model());
    let at = xml.find("id=\"id-4afe4790085b477597da490a0b6da95e\"").unwrap();
    let conn = &xml[at..at + xml[at..].find("</sourceConnection>").unwrap()];
    assert_eq!(conn.matches("<bendpoint").count(), 3, "{conn}");
}
