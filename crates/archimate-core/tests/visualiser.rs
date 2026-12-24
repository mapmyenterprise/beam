//! Visualiser (backlog 42) on the Archi-written basic fixture: depth, direction, filters, the
//! three layouts, and Generate View. Archi's own rules are in knowledge/archi-internals/visualiser.md.
//!
//! The basic fixture's relationships:
//! Customer -assigned-> Buyer -performs-> Place Order -access-> Order <-realizes- Order Record;
//! Order Service -serves-> Place Order; Shop App -realizes-> Order Service; Place Order -triggers->
//! Junction; App Server -composed of-> Runtime; Sales -influences-> Grow Revenue.

use std::collections::HashSet;

use archimate_core::analysis::Direction;
use archimate_core::edit::Editor;
use archimate_core::visualiser::{generate_diagram, visualise, Fixed, Layout, Visual, VisualQuery};
use archimate_core::{from_archimate_xml, to_archimate_xml, viewpoints, Model};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn model() -> Model {
    from_archimate_xml(BASIC).unwrap()
}

fn id(m: &Model, name: &str) -> String {
    m.elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

fn names(v: &Visual) -> Vec<String> {
    v.nodes.iter().map(|n| if n.name.is_empty() { n.kind.clone() } else { n.name.clone() }).collect()
}

fn from(m: &Model, name: &str, depth: u32) -> VisualQuery {
    VisualQuery { start: vec![id(m, name)], depth, ..Default::default() }
}

#[test]
/// Outgoing relationships first, then incoming, each in model order.
fn depth_is_the_shortest_distance_and_zero_means_all() {
    let m = model();
    let v = visualise(&m, &from(&m, "Buyer", 1));
    assert_eq!(names(&v), ["Buyer", "Place Order", "Customer"]);
    assert_eq!(v.nodes.iter().map(|n| n.depth).collect::<Vec<_>>(), [0, 1, 1]);
    let v = visualise(&m, &from(&m, "Buyer", 2));
    assert_eq!(names(&v), ["Buyer", "Place Order", "Customer", "Order", "Junction", "Order Service"]);
    let v = visualise(&m, &from(&m, "Buyer", 3));
    assert_eq!(names(&v), ["Buyer", "Place Order", "Customer", "Order", "Junction", "Order Service", "Order Record", "Shop App"]);
    // No limit: the whole connected part, nothing more.
    let all = visualise(&m, &from(&m, "Buyer", 0));
    assert_eq!(names(&all), names(&v));
    let deep = visualise(&m, &from(&m, "Buyer", 99));
    assert_eq!(names(&deep), names(&v));
    assert_eq!(all.edges.len(), 7);
}

#[test]
fn edges_join_shown_nodes_and_the_last_ring_is_not_expanded() {
    let m = model();
    let v = visualise(&m, &from(&m, "Buyer", 1));
    let kinds: Vec<&str> = v.edges.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, ["AssignmentRelationship", "AssignmentRelationship"]);
    // The view draws them: one figure per node, one connection per edge.
    assert_eq!(v.view.nodes.len(), 3);
    assert_eq!(v.view.connections.len(), 2);
    assert!(v.view.nodes.iter().all(|n| n.element_id.as_deref() == Some(n.id.as_str())));
}

#[test]
fn direction() {
    let m = model();
    let out = visualise(&m, &VisualQuery { direction: Direction::Out, ..from(&m, "Buyer", 0) });
    assert_eq!(names(&out), ["Buyer", "Place Order", "Order", "Junction"]);
    let inc = visualise(&m, &VisualQuery { direction: Direction::In, ..from(&m, "Buyer", 0) });
    assert_eq!(names(&inc), ["Buyer", "Customer"]);
}

#[test]
fn relationship_types() {
    let m = model();
    let v = visualise(&m, &VisualQuery { relationship_kinds: vec!["AssignmentRelationship".into()], ..from(&m, "Buyer", 0) });
    assert_eq!(names(&v), ["Buyer", "Place Order", "Customer"]);
}

#[test]
fn element_types_hide_but_pass_through_like_archi_or_block() {
    let m = model();
    let shown = vec!["BusinessActor".to_string(), "BusinessObject".to_string()];
    let v = visualise(&m, &VisualQuery { element_kinds: shown.clone(), ..from(&m, "Buyer", 0) });
    // The start is always shown; Order is reached through the hidden Place Order.
    assert_eq!(names(&v), ["Buyer", "Customer", "Order"]);
    assert_eq!(v.nodes[2].depth, 2);
    // Only relationships between shown elements.
    assert_eq!(v.edges.len(), 1);
    let v = visualise(&m, &VisualQuery { element_kinds: shown, pass_through: false, ..from(&m, "Buyer", 0) });
    assert_eq!(names(&v), ["Buyer", "Customer"]);
}

#[test]
fn viewpoint_blocks_disallowed_types() {
    let m = model();
    assert!(!viewpoints::is_allowed("organization", "BusinessProcess"));
    assert!(viewpoints::is_allowed("organization", "BusinessActor"));
    let v = visualise(&m, &VisualQuery { viewpoint: "organization".into(), ..from(&m, "Buyer", 0) });
    assert_eq!(names(&v), ["Buyer", "Customer"]);
    assert!(v.view.nodes.iter().all(|n| !n.ghost));
}

#[test]
fn text_property_and_specialization_filters() {
    let m = model();
    let whole = |q: VisualQuery| names(&visualise(&m, &q));
    let mut by_text = whole(VisualQuery { text: "ORDER".into(), ..Default::default() });
    by_text.sort();
    assert_eq!(by_text, ["Order", "Order Record", "Order Service", "Place Order"]);
    // Documentation counts too (Customer's documentation has "special").
    assert_eq!(whole(VisualQuery { text: "special".into(), ..Default::default() }), ["Customer"]);
    assert_eq!(whole(VisualQuery { property_key: "owner".into(), ..Default::default() }), ["Shop App"]);
    assert_eq!(whole(VisualQuery { property_value: "team".into(), ..Default::default() }), ["Shop App"]);
    assert!(whole(VisualQuery { property_key: "cost".into(), property_value: "team".into(), ..Default::default() }).is_empty());
    assert!(whole(VisualQuery { specialization: "Nothing".into(), ..Default::default() }).is_empty());
}

#[test]
fn hidden_nodes_are_not_shown_or_passed() {
    let m = model();
    let v = visualise(&m, &VisualQuery { hidden: vec![id(&m, "Place Order")], ..from(&m, "Buyer", 0) });
    assert_eq!(names(&v), ["Buyer", "Customer"]);
}

#[test]
fn a_relationship_starts_from_both_ends() {
    let m = model();
    let performs = m.relationships().find(|r| r.common.name.as_deref() == Some("performs")).unwrap().common.id.clone();
    let v = visualise(&m, &VisualQuery { start: vec![performs], depth: 1, ..Default::default() });
    assert_eq!(names(&v)[..2], ["Buyer", "Place Order"]);
    assert_eq!(v.nodes.iter().filter(|n| n.depth == 0).count(), 2);
}

#[test]
fn within_shows_only_the_start_and_what_joins_it() {
    let m = model();
    let start = |names: &[&str]| names.iter().map(|n| id(&m, n)).collect::<Vec<_>>();
    let mut q = VisualQuery { start: start(&["Buyer", "Order", "Place Order"]), within: true, ..Default::default() };
    let v = visualise(&m, &q);
    assert_eq!(names(&v), ["Buyer", "Order", "Place Order"]);
    assert_eq!(v.edges.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["AssignmentRelationship", "AccessRelationship"]);
    // The filters and hiding work on the set; a centre would always be shown.
    q.element_kinds = vec!["BusinessRole".into(), "BusinessProcess".into()];
    assert_eq!(names(&visualise(&m, &q)), ["Buyer", "Place Order"]);
    q.element_kinds.clear();
    q.hidden = start(&["Place Order"]);
    assert_eq!(names(&visualise(&m, &q)), ["Buyer", "Order"]);
    q.hidden.clear();
    // Without a relationship between them they stand alone; one that is gone is left out.
    q.start = start(&["Buyer", "Order"]);
    q.start.push("gone".into());
    let v = visualise(&m, &q);
    assert_eq!((v.nodes.len(), v.edges.len()), (2, 0));
}

#[test]
fn whole_model() {
    let m = model();
    let v = visualise(&m, &VisualQuery::default());
    assert_eq!(v.nodes.len(), m.elements().count());
    assert_eq!(v.edges.len(), m.relationships().count());
}

fn boxes(v: &Visual) -> Vec<(f64, f64, f64, f64)> {
    v.view.nodes.iter().map(|n| (n.x, n.y, n.width, n.height)).collect()
}

fn assert_no_overlap(v: &Visual, what: &str) {
    let b = boxes(v);
    for i in 0..b.len() {
        assert!(b[i].0 >= 0.0 && b[i].1 >= 0.0, "{what}: negative position {:?}", b[i]);
        assert_eq!(b[i].0 % 12.0, 0.0, "{what}: on the grid");
        for j in (i + 1)..b.len() {
            let (a, c) = (b[i], b[j]);
            let apart = a.0 + a.2 <= c.0 || c.0 + c.2 <= a.0 || a.1 + a.3 <= c.1 || c.1 + c.3 <= a.1;
            assert!(apart, "{what}: {} and {} overlap", v.view.nodes[i].name, v.view.nodes[j].name);
        }
    }
}

#[test]
fn layouts_are_deterministic_and_do_not_overlap() {
    let m = model();
    for layout in [Layout::Force, Layout::Layers, Layout::Radial] {
        for q in [VisualQuery { layout, ..Default::default() }, VisualQuery { layout, ..from(&m, "Place Order", 0) }] {
            let a = visualise(&m, &q);
            assert_eq!(boxes(&a), boxes(&visualise(&m, &q)), "{layout:?} deterministic");
            assert_no_overlap(&a, &format!("{layout:?}"));
        }
    }
}

#[test]
fn layers_go_top_down() {
    let m = model();
    let v = visualise(&m, &VisualQuery { layout: Layout::Layers, ..Default::default() });
    let y = |name: &str| v.view.nodes.iter().find(|n| n.name == name).unwrap().y;
    let order = ["Grow Revenue", "Sales", "Customer", "Shop App", "App Server", "Shop Rollout"];
    for w in order.windows(2) {
        assert!(y(w[0]) < y(w[1]), "{} above {}", w[0], w[1]);
    }
    assert_eq!(y("Customer"), y("Order"));
}

#[test]
fn radial_rings_by_depth() {
    let m = model();
    let v = visualise(&m, &VisualQuery { layout: Layout::Radial, ..from(&m, "Place Order", 0) });
    let centre = |name: &str| {
        let n = v.view.nodes.iter().find(|n| n.name == name).unwrap();
        (n.x + n.width / 2.0, n.y + n.height / 2.0)
    };
    let c = centre("Place Order");
    let dist = |name: &str| {
        let p = centre(name);
        (p.0 - c.0).hypot(p.1 - c.1)
    };
    let ring1 = ["Buyer", "Order", "Order Service"].map(dist);
    let ring2 = ["Customer", "Order Record", "Shop App"].map(dist);
    assert!(ring1.iter().fold(0.0f64, |a, b| a.max(*b)) < ring2.iter().fold(f64::MAX, |a, b| a.min(*b)));
}

#[test]
fn pinned_nodes_keep_their_place() {
    let m = model();
    let buyer = id(&m, "Buyer");
    for layout in [Layout::Force, Layout::Layers, Layout::Radial] {
        let q = VisualQuery { layout, fixed: vec![Fixed { id: buyer.clone(), x: 600, y: 480 }], ..from(&m, "Buyer", 0) };
        let v = visualise(&m, &q);
        let n = v.view.nodes.iter().find(|n| n.id == buyer).unwrap();
        assert_eq!((n.x, n.y), (600.0, 480.0), "{layout:?}");
        assert!(v.nodes.iter().find(|n| n.id == buyer).unwrap().fixed);
        assert_no_overlap(&v, &format!("{layout:?} pinned"));
    }
}

#[test]
fn generate_view_stores_what_is_shown_in_one_step() {
    let m = model();
    let q = VisualQuery { layout: Layout::Layers, ..from(&m, "Buyer", 0) };
    let shown = visualise(&m, &q);
    let mut ed = Editor::new(m, 42);
    let views = ed.model().diagrams().count();
    let view = ed.generate_view(&q, "Generated View for Buyer", "").unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Generate View"));
    let d = ed.model().diagrams().find(|d| d.common.id == view).unwrap();
    assert_eq!(d.common.name.as_deref(), Some("Generated View for Buyer"));
    assert_eq!(d.viewpoint, None);
    let drawn = archimate_core::view::render_view(ed.model(), d);
    assert_eq!(boxes(&shown), drawn.nodes.iter().map(|n| (n.x, n.y, n.width, n.height)).collect::<Vec<_>>());
    let rels: HashSet<_> = drawn.connections.iter().map(|c| c.relationship_id.clone().unwrap()).collect();
    assert_eq!(rels, shown.edges.iter().map(|e| e.id.clone()).collect());
    // Every connection is listed on its target (`targetConnections`), and ids are fresh.
    for o in &d.children {
        for c in &o.source_connections {
            let t = d.children.iter().find(|t| t.common.id == c.target).unwrap();
            assert!(t.target_connections.contains(&c.common.id));
            assert_ne!(Some(&c.common.id), c.archimate_relationship.as_ref());
        }
        assert_ne!(Some(&o.common.id), o.archimate_element.as_ref());
    }
    // Written and read back unchanged.
    let xml = to_archimate_xml(ed.model());
    if let Ok(dir) = std::env::var("VISUALISER_DUMP") {
        std::fs::write(format!("{dir}/visualiser-generated.archimate"), &xml).unwrap();
    }
    assert_eq!(to_archimate_xml(&from_archimate_xml(&xml).unwrap()), xml);
    ed.undo();
    assert_eq!(ed.model().diagrams().count(), views);
}

#[test]
fn generate_view_with_a_viewpoint() {
    let m = model();
    let q = VisualQuery { viewpoint: "organization".into(), ..from(&m, "Buyer", 0) };
    let d = generate_diagram(&m, &q, "v", "Org", "organization", |old| format!("n-{old}"));
    assert_eq!(d.viewpoint.as_deref(), Some("organization"));
    assert_eq!(d.children.len(), 2);
}

#[test]
fn layers_keep_a_chain_in_order() {
    // Customer -> Buyer -> Place Order are all Business: Buyer sits between the other two, so no
    // connection runs through a figure.
    let m = model();
    let v = visualise(&m, &VisualQuery { layout: Layout::Layers, ..from(&m, "Buyer", 1) });
    let x = |name: &str| v.view.nodes.iter().find(|n| n.name == name).unwrap().x;
    let (c, b, p) = (x("Customer"), x("Buyer"), x("Place Order"));
    assert!((c < b && b < p) || (p < b && b < c), "{c} {b} {p}");
}

#[test]
fn layers_keep_a_chain_in_order_in_the_whole_model() {
    let m = model();
    let v = visualise(&m, &VisualQuery { layout: Layout::Layers, ..Default::default() });
    let x = |name: &str| v.view.nodes.iter().find(|n| n.name == name).unwrap().x;
    // Customer -> Buyer -> Place Order -> Order, all in the Business row.
    let row = ["Customer", "Buyer", "Place Order", "Order"].map(x);
    assert!(row.windows(2).all(|w| w[0] < w[1]) || row.windows(2).all(|w| w[0] > w[1]), "{row:?}");
    // No horizontal line inside a row runs through a figure.
    for c in v.view.connections.iter().filter(|c| c.points.len() == 2 && c.points[0].1 == c.points[1].1) {
        let (a, b) = (c.points[0].0.min(c.points[1].0), c.points[0].0.max(c.points[1].0));
        let y = c.points[0].1;
        for n in &v.view.nodes {
            let inside = n.x > a && n.x + n.width < b && n.y < y && y < n.y + n.height;
            assert!(!inside, "{} crosses {}", c.relationship_kind.clone().unwrap_or_default(), n.name);
        }
    }
}

/// A synthetic model: `n` elements of all types, about two relationships per element, mostly
/// between near neighbours (a model has structure) plus some long links.
fn synthetic(n: usize) -> Model {
    use archimate_core::edit::{empty_model, IdGen};
    use archimate_core::{Common, Element, Item, Relationship};
    let mut ids = IdGen::new(1);
    let mut m = empty_model(&mut ids, Some("Synthetic"));
    let kinds: Vec<_> = archimate_core::catalog::element_types().filter(|t| t.kind != "Junction").collect();
    let mut seed = 12345u64;
    let mut rnd = move |k: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % k
    };
    let mut elems = Vec::new();
    for i in 0..n {
        let t = kinds[i % kinds.len()];
        let id = format!("e{i}");
        let folder = m.folders.iter_mut().find(|f| f.kind.as_deref() == Some(t.folder)).unwrap();
        folder.items.push(Item::Element(Box::new(Element {
            common: Common { id: id.clone(), name: Some(format!("Element {i}")), ..Default::default() },
            kind: t.kind.to_string(),
        })));
        elems.push(id);
    }
    let rels = m.folders.iter_mut().find(|f| f.kind.as_deref() == Some("relations")).unwrap();
    for i in 0..n * 2 {
        let a = rnd(n);
        let b = if i % 5 == 0 { rnd(n) } else { (a + 1 + rnd(8)) % n };
        rels.items.push(Item::Relationship(Box::new(Relationship {
            common: Common { id: format!("r{i}"), ..Default::default() },
            kind: "AssociationRelationship".into(),
            source: elems[a].clone(),
            target: elems[b].clone(),
        })));
    }
    m
}

#[test]
fn over_the_limit_nothing_is_laid_out() {
    let m = synthetic(3000);
    let t = std::time::Instant::now();
    let v = visualise(&m, &VisualQuery { max_nodes: 1000, max_edges: 3000, ..Default::default() });
    let size = v.too_large.expect("over the limit");
    assert_eq!((size.nodes, size.edges), (3000, 6000));
    assert!(v.nodes.is_empty() && v.view.nodes.is_empty());
    // Counting is linear: fast even in a debug build.
    assert!(t.elapsed().as_secs_f64() < 2.0, "{:?}", t.elapsed());
    // The relationship limit alone.
    assert!(visualise(&m, &VisualQuery { max_edges: 100, ..from(&m, "Element 7", 6) }).too_large.is_some());
    // Within the limit as usual.
    let small = visualise(&m, &VisualQuery { max_nodes: 1000, max_edges: 3000, ..from(&m, "Element 7", 1) });
    assert!(small.too_large.is_none() && !small.nodes.is_empty());
}

/// Big graphs are laid out on a work budget, so the time stays bounded (and the result
/// deterministic).
#[test]
fn big_graphs_stay_deterministic() {
    let m = synthetic(1500);
    for layout in [Layout::Force, Layout::Layers] {
        let q = VisualQuery { layout, ..Default::default() };
        assert_eq!(boxes(&visualise(&m, &q)), boxes(&visualise(&m, &q)), "{layout:?}");
    }
}

/// Timings for the size limit (run with `cargo test --release --test visualiser timing -- --ignored --nocapture`).
#[test]
#[ignore]
fn timing() {
    for n in [100, 200, 400, 800, 1600, 3200] {
        let m = synthetic(n);
        if let Ok(dir) = std::env::var("VISUALISER_DUMP") {
            std::fs::write(format!("{dir}/synthetic-{n}.archimate"), to_archimate_xml(&m)).unwrap();
        }
        for layout in [Layout::Force, Layout::Layers, Layout::Radial] {
            let t = std::time::Instant::now();
            let v = visualise(&m, &VisualQuery { layout, ..Default::default() });
            println!("n={n:5} edges={:5} {layout:?}: {:?}", v.edges.len(), t.elapsed());
        }
    }
}
