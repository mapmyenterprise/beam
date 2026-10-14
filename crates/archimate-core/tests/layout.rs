//! Layout commands (align, match size, distribute, default size, z-order). There is no headless
//! oracle for Archi's GUI actions; the rules are read from GEF and Archi
//! (knowledge/archi-internals/canvas.md §6, crates/archimate-core/src/edit/layout.rs).

use archimate_core::edit::{Align, EditError, Editor, Match, Order};
use archimate_core::from_archimate_xml;
use archimate_core::view::render_view;
use archimate_core::Model;

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn editor() -> Editor {
    Editor::new(from_archimate_xml(BASIC).unwrap(), 7)
}

fn main_view(m: &Model) -> &archimate_core::Diagram {
    m.diagrams().find(|d| d.common.name.as_deref() == Some("Main View")).unwrap()
}

/// Diagram object id of the figure called `name` on the Main View.
fn id(m: &Model, name: &str) -> String {
    render_view(m, main_view(m)).nodes.into_iter().find(|n| n.name == name).unwrap().id
}

/// Absolute bounds (x, y, width, height) of a figure.
fn at(m: &Model, name: &str) -> (f64, f64, f64, f64) {
    let n = render_view(m, main_view(m)).nodes.into_iter().find(|n| n.name == name).unwrap();
    (n.x, n.y, n.width, n.height)
}

fn ids(m: &Model, names: &[&str]) -> Vec<String> {
    names.iter().map(|n| id(m, n)).collect()
}

/// Names of the Main View's top-level figures in child order.
fn order(m: &Model) -> Vec<String> {
    let v = render_view(m, main_view(m));
    v.nodes.iter().filter(|n| n.parent_id.is_none()).map(|n| if n.name.is_empty() { n.kind.clone() } else { n.name.clone() }).collect()
}

#[test]
fn align_to_the_primary_selection() {
    // Customer (40,40 120x55), Buyer (240,40 120x55), Place Order (440,40 140x60), Order (440,180 120x55).
    let mut ed = editor();
    let sel = ids(ed.model(), &["Buyer", "Customer"]); // primary = Customer (last)
    ed.align(&sel, Align::Left).unwrap();
    assert_eq!(at(ed.model(), "Buyer").0, 40.0);
    assert_eq!(ed.history().undo.as_deref(), Some("Align Left"));

    // Centre: x = ref.x + ref.w/2 - w/2 in doubles, then floor (Draw2d PrecisionRectangle).
    let mut ed = editor();
    ed.align(&ids(ed.model(), &["Customer", "Place Order"]), Align::Center).unwrap();
    assert_eq!(at(ed.model(), "Customer").0, 450.0); // 440 + 70 - 60
    let mut ed = editor();
    ed.align(&ids(ed.model(), &["Place Order", "Customer"]), Align::Middle).unwrap();
    assert_eq!(at(ed.model(), "Place Order").1, 37.0); // floor(40 + 27.5 - 30)
    let mut ed = editor();
    ed.align(&ids(ed.model(), &["Customer", "Place Order"]), Align::Bottom).unwrap();
    assert_eq!(at(ed.model(), "Customer").1, 45.0); // 40 + 60 - 55
    let mut ed = editor();
    ed.align(&ids(ed.model(), &["Customer", "Order"]), Align::Right).unwrap();
    assert_eq!(at(ed.model(), "Customer").0, 440.0);
    let mut ed = editor();
    ed.align(&ids(ed.model(), &["Order", "Customer"]), Align::Top).unwrap();
    assert_eq!(at(ed.model(), "Order").1, 40.0);
}

#[test]
fn align_needs_two_figures_with_one_parent() {
    let mut ed = editor();
    // Shop App is inside App Server: different parents, nothing happens (GEF disables the action).
    assert_eq!(ed.align(&ids(ed.model(), &["Shop App", "Customer"]), Align::Left), Err(EditError::Empty));
    assert_eq!(ed.align(&ids(ed.model(), &["Customer"]), Align::Left), Err(EditError::Empty));
    // A figure inside another selected one is dropped (getSelectionWithoutDependants).
    ed.align(&ids(ed.model(), &["App Server", "Shop App", "Customer"]), Align::Right).unwrap();
    assert_eq!(at(ed.model(), "App Server").0, -240.0); // 40 + 120 - 400
    assert_eq!(at(ed.model(), "Shop App").0, -240.0 + 20.0); // moved with its parent only
}

#[test]
fn locked_figures_stay() {
    let mut ed = editor();
    let buyer = id(ed.model(), "Buyer");
    ed.set_attribute(&buyer, "locked", Some("true")).unwrap();
    let sel = ids(ed.model(), &["Buyer", "Order", "Customer"]);
    ed.align(&sel, Align::Left).unwrap();
    assert_eq!(at(ed.model(), "Buyer").0, 240.0);
    assert_eq!(at(ed.model(), "Order").0, 40.0);
}

#[test]
fn match_size_takes_the_primarys_size() {
    let mut ed = editor();
    ed.match_size(&ids(ed.model(), &["Customer", "Shop App", "Place Order"]), Match::Width).unwrap();
    assert_eq!(at(ed.model(), "Customer"), (40.0, 40.0, 140.0, 55.0));
    assert_eq!(at(ed.model(), "Shop App").2, 140.0); // other parent is fine for match
    assert_eq!(ed.history().undo.as_deref(), Some("Match Width"));
    ed.match_size(&ids(ed.model(), &["Customer", "Place Order"]), Match::Height).unwrap();
    assert_eq!(at(ed.model(), "Customer"), (40.0, 40.0, 140.0, 60.0));
    let mut ed = editor();
    ed.match_size(&ids(ed.model(), &["Place Order", "Customer"]), Match::Size).unwrap();
    assert_eq!(at(ed.model(), "Place Order"), (440.0, 40.0, 120.0, 55.0));
    assert_eq!(ed.match_size(&ids(ed.model(), &["Place Order", "Customer"]), Match::Size), Err(EditError::Empty));
}

#[test]
fn distribute_gives_equal_gaps() {
    let mut ed = editor();
    let buyer = id(ed.model(), "Buyer");
    ed.set_bounds(&[(buyer.clone(), archimate_core::Bounds { x: 300, y: 40, width: 120, height: 55 })]).unwrap();
    // Customer 40..160, Buyer 300..420, Place Order 440..580: span 540, widths 380, gap 80.
    ed.distribute(&ids(ed.model(), &["Place Order", "Buyer", "Customer"]), true).unwrap();
    assert_eq!(at(ed.model(), "Customer").0, 40.0);
    assert_eq!(at(ed.model(), "Buyer").0, 240.0);
    assert_eq!(at(ed.model(), "Place Order").0, 440.0);
    assert_eq!(ed.history().undo.as_deref(), Some("Distribute Horizontally"));
    // Vertically: Customer (y 40), Order (180), App Server (300..500); y only.
    ed.distribute(&ids(ed.model(), &["Customer", "Order", "App Server"]), false).unwrap();
    // span 40..500 = 460, heights 55+55+200 = 310, gap 75: Order at 40 + 55 + 75 = 170.
    assert_eq!(at(ed.model(), "Order"), (440.0, 170.0, 120.0, 55.0));
    assert_eq!(ed.distribute(&ids(ed.model(), &["Customer", "Order"]), true), Err(EditError::Empty));
}

#[test]
fn default_size_per_figure_type() {
    let mut ed = editor();
    ed.default_size(&ids(ed.model(), &["Place Order", "App Server", "Customer"])).unwrap();
    assert_eq!(at(ed.model(), "Place Order"), (440.0, 40.0, 120.0, 55.0));
    assert_eq!(at(ed.model(), "App Server"), (40.0, 300.0, 120.0, 55.0));
    assert_eq!(ed.history().undo.as_deref(), Some("Default Size"));
    assert_eq!(archimate_core::edit::default_figure_size("DiagramObject", Some("BusinessFunction"), 1), (55, 55));
    assert_eq!(archimate_core::edit::default_figure_size("DiagramObject", Some("BusinessFunction"), 0), (120, 55));
    assert_eq!(archimate_core::edit::default_figure_size("DiagramObject", Some("Principle"), 1), (55, 55));
    assert_eq!(archimate_core::edit::default_figure_size("DiagramObject", Some("Junction"), 0), (15, 15));
    assert_eq!(archimate_core::edit::default_figure_size("Note", None, 0), (185, 80));
    assert_eq!(archimate_core::edit::default_figure_size("Group", None, 0), (400, 140));
}

#[test]
fn z_order_like_archi() {
    let mut ed = editor();
    let before = order(ed.model());
    let first = before[0].clone();
    ed.reorder(&ids(ed.model(), &[&first]), Order::BringToFront).unwrap();
    let after = order(ed.model());
    assert_eq!(after.last(), Some(&first));
    assert_eq!(ed.history().undo.as_deref(), Some("Bring To Front"));
    ed.undo();
    assert_eq!(order(ed.model()), before);

    // Already at the back: nothing to do.
    assert_eq!(ed.reorder(&ids(ed.model(), &[&first]), Order::SendToBack), Err(EditError::Empty));

    // Two figures brought forward one after the other, in selection order.
    let (a, b) = (before[0].clone(), before[1].clone());
    ed.reorder(&ids(ed.model(), &[&a, &b]), Order::BringForward).unwrap();
    let mut expected = before.clone();
    expected.swap(0, 1); // a forward: [b, a, …]
    let pos_b = expected.iter().position(|n| *n == b).unwrap();
    expected.swap(pos_b, pos_b + 1); // then b forward: [a, b, …]
    assert_eq!(order(ed.model()), expected);
}
