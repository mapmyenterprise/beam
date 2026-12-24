//! Visualiser (backlog 42): the model as a graph around a concept, or the whole model, with any
//! depth, filters and three layouts. Archi's Visualiser (`com.archimatetool.zest`) is the
//! baseline (knowledge/archi-internals/visualiser.md): depth, direction, viewpoint, element and
//! relationship type filters, drill down. Beam differs on purpose where Archi's result depends on
//! hash order: depth is the shortest distance (breadth-first, Archi walks depth-first with one
//! visited set), and the layouts are deterministic.
//!
//! The graph is drawn as a real ArchiMate view (a [`Diagram`] that is not in the model), so the
//! picture uses Beam's normal renderer, and "Generate View" stores exactly what is shown.

use std::collections::{HashMap, HashSet, VecDeque};
use std::f64::consts::TAU;

use serde::{Deserialize, Serialize};

use crate::catalog;
use crate::index::{with_index, Direction, Indexed, Kind, Neighbour};
use crate::model::*;
use crate::view::{render_view_indexed, RenderView};
use crate::viewpoints;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum Layout {
    /// Springs and repulsion, like Archi's `SpringLayoutAlgorithm` (but deterministic).
    #[default]
    Force,
    /// One band per ArchiMate layer, top to bottom.
    Layers,
    /// The start in the centre, one ring per depth.
    Radial,
}

/// A position the user pinned (top-left corner, view coordinates).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Fixed {
    pub id: String,
    pub x: i32,
    pub y: i32,
}

fn both() -> Direction {
    Direction::Both
}

/// What to show. Empty lists and strings mean "no restriction".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct VisualQuery {
    /// Start concepts (a relationship starts from its two ends); empty = the whole model.
    pub start: Vec<String>,
    /// Relationship steps from the start; 0 = no limit.
    pub depth: u32,
    /// Only the start elements and the relationships between them, whatever the depth: a set that
    /// was chosen elsewhere, such as the result of a graph query (story 23.2).
    pub within: bool,
    #[serde(default = "both")]
    pub direction: Direction,
    /// Viewpoint id: element types it does not allow are neither shown nor passed through.
    pub viewpoint: String,
    /// Only these relationship types are followed and shown.
    pub relationship_kinds: Vec<String>,
    /// Only elements of these types are shown.
    pub element_kinds: Vec<String>,
    /// Text in the name, documentation or a property value (case-insensitive).
    pub text: String,
    /// Elements must have this property key …
    pub property_key: String,
    /// … (or any property, if no key) with a value containing this (case-insensitive).
    pub property_value: String,
    /// Elements must have this specialization (name).
    pub specialization: String,
    /// Elements the type, text, property and specialization filters hide are still walked
    /// through (Archi's element filter works this way).
    pub pass_through: bool,
    /// Hidden by the user: neither shown nor passed through.
    pub hidden: Vec<String>,
    pub layout: Layout,
    pub fixed: Vec<Fixed>,
    /// Above this many elements or relationships nothing is laid out or drawn (0 = no limit):
    /// layout and drawing grow with the size, and a browser page that draws tens of thousands of
    /// figures stops responding.
    pub max_nodes: usize,
    pub max_edges: usize,
}

impl Default for VisualQuery {
    fn default() -> Self {
        VisualQuery {
            start: Vec::new(),
            depth: 1,
            within: false,
            direction: Direction::Both,
            viewpoint: String::new(),
            relationship_kinds: Vec::new(),
            element_kinds: Vec::new(),
            text: String::new(),
            property_key: String::new(),
            property_value: String::new(),
            specialization: String::new(),
            pass_through: true,
            hidden: Vec::new(),
            layout: Layout::Force,
            fixed: Vec::new(),
            max_nodes: 0,
            max_edges: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct VisualNode {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// Steps from the nearest start element (0 = start; all 0 for the whole model).
    pub depth: u32,
    pub fixed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct VisualEdge {
    pub id: String,
    pub kind: String,
    pub source: String,
    pub target: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Visual {
    /// Start elements first, then by depth in the order found (model order for the whole model).
    pub nodes: Vec<VisualNode>,
    /// In model order.
    pub edges: Vec<VisualEdge>,
    /// The graph as a view: diagram object ids are the element ids, connection ids the
    /// relationship ids.
    pub view: RenderView,
    /// Set when the graph is over the limit: its size; `nodes`, `edges` and `view` are then empty.
    pub too_large: Option<Size>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Size {
    pub nodes: usize,
    pub edges: usize,
}

fn over_limit(g: &Graph, q: &VisualQuery) -> Option<Size> {
    let size = Size { nodes: g.nodes.len(), edges: g.edges.len() };
    ((q.max_nodes > 0 && size.nodes > q.max_nodes) || (q.max_edges > 0 && size.edges > q.max_edges)).then_some(size)
}

struct Graph {
    nodes: Vec<VisualNode>,
    edges: Vec<VisualEdge>,
    /// Who each node was first reached from (radial layout keeps branches together).
    parent: HashMap<String, String>,
}

fn contains_ci(hay: &str, needle_lower: &str) -> bool {
    hay.to_lowercase().contains(needle_lower)
}

fn build_graph(at: Indexed, q: &VisualQuery) -> Graph {
    let is_element = |id: &str| at.kind(id) == Some(Kind::Element);
    let hidden: HashSet<&str> = q.hidden.iter().map(String::as_str).collect();
    let text = q.text.trim().to_lowercase();
    let value = q.property_value.trim().to_lowercase();
    let key = q.property_key.trim();
    let spec = q.specialization.trim();

    let allowed = |e: &Element| viewpoints::is_allowed(&q.viewpoint, &e.kind) && !hidden.contains(e.common.id.as_str());
    let visible = |e: &Element| {
        let c = &e.common;
        (q.element_kinds.is_empty() || q.element_kinds.contains(&e.kind))
            && (text.is_empty()
                || c.name.as_deref().is_some_and(|n| contains_ci(n, &text))
                || c.documentation.as_deref().is_some_and(|d| contains_ci(d, &text))
                || c.properties.iter().any(|p| p.value.as_deref().is_some_and(|v| contains_ci(v, &text))))
            && ((key.is_empty() && value.is_empty())
                || c.properties.iter().any(|p| {
                    (key.is_empty() || p.key.as_deref() == Some(key)) && (value.is_empty() || p.value.as_deref().is_some_and(|v| contains_ci(v, &value)))
                }))
            && (spec.is_empty() || crate::tables::specialization(at.model, c) == spec)
    };
    // Archi's Visualiser shows elements as nodes; relationships between them are the edges.
    let followed = |kind: &str| kind.ends_with("Relationship") && (q.relationship_kinds.is_empty() || q.relationship_kinds.iter().any(|k| k == kind));
    let node = |e: &Element, depth: u32| VisualNode {
        id: e.common.id.clone(),
        name: e.common.name.clone().unwrap_or_default(),
        kind: e.kind.clone(),
        depth,
        fixed: false,
    };

    // Start elements: a relationship starts from both its ends.
    let mut start: Vec<&str> = Vec::new();
    for s in &q.start {
        if is_element(s) {
            start.push(s);
        } else if let Some((_, source, target)) = at.relationship_ends(s) {
            for end in [source, target] {
                if is_element(end) {
                    start.push(end);
                }
            }
        }
    }
    if q.within {
        // No centre that is always shown: the filters and hiding work on the whole set.
        start.retain(|s| at.element(s).is_some_and(|e| allowed(e) && visible(e)));
    }
    let mut seen_start = HashSet::new();
    start.retain(|s| seen_start.insert(*s));

    let mut nodes = Vec::new();
    let mut parent = HashMap::new();
    let mut passed: HashSet<&str> = HashSet::new();
    if q.start.is_empty() {
        for item in at.concepts_of(|kind| q.element_kinds.is_empty() || q.element_kinds.iter().any(|k| k == kind)) {
            if let Item::Element(e) = item {
                if allowed(e) && visible(e) {
                    nodes.push(node(e, 0));
                }
            }
        }
    } else {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut queue: VecDeque<(&str, u32)> = VecDeque::new();
        for s in &start {
            seen.insert(s);
            nodes.extend(at.element(s).map(|e| node(e, 0)));
            queue.push_back((s, 0));
        }
        while let Some((id, d)) = queue.pop_front() {
            if q.depth > 0 && d >= q.depth {
                continue;
            }
            for Neighbour { relationship, other, .. } in at.neighbours(id, q.direction, followed) {
                let Some(e) = at.element(other) else { continue };
                if !allowed(e) {
                    continue;
                }
                let is_start = seen_start.contains(other);
                if q.within && !is_start {
                    continue;
                }
                let shown = visible(e) || is_start;
                if !shown && !q.pass_through {
                    continue;
                }
                passed.insert(relationship);
                if seen.insert(other) {
                    if shown {
                        nodes.push(node(e, d + 1));
                    }
                    parent.insert(other.to_string(), id.to_string());
                    queue.push_back((other, d + 1));
                }
            }
        }
    }
    let shown: HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
    let edge = |id: &str, kind: &str, source: &str, target: &str| {
        (shown.contains(source) && shown.contains(target)).then(|| VisualEdge {
            id: id.into(),
            kind: kind.into(),
            source: source.into(),
            target: target.into(),
        })
    };
    let edges = if q.start.is_empty() {
        let relationships = at.concepts_of(followed).into_iter();
        relationships
            .filter_map(|item| match item {
                Item::Relationship(r) => edge(&r.common.id, &r.kind, &r.source, &r.target),
                _ => None,
            })
            .collect()
    } else {
        let relationships = at.in_model_order(passed.into_iter()).into_iter();
        relationships.filter_map(|id| at.relationship_ends(id).and_then(|(kind, source, target)| edge(id, kind, source, target))).collect()
    };
    Graph { nodes, edges, parent }
}

// ───────────────────────── layouts ─────────────────────────

/// Space between figures.
const GAP_X: f64 = 70.0;
const GAP_Y: f64 = 60.0;
const MARGIN: f64 = 24.0;
const GRID: f64 = 12.0;
/// Work budget of the force layout: node pairs looked at over all iterations.
const FORCE_WORK: f64 = 8.0e6;
/// Work budget of pushing overlapping boxes apart: node pairs looked at over all passes.
const SEPARATE_WORK: usize = 6_000_000;

/// Band order of the layered layout (Archi `FolderType` literals), top to bottom.
const BANDS: [&str; 7] = ["motivation", "strategy", "business", "application", "technology", "implementation_migration", "other"];

fn size_of(kind: &str) -> (f64, f64) {
    let (w, h) = catalog::default_size(kind);
    (w as f64, h as f64)
}

/// Centres of the nodes, in node order.
type Centres = Vec<(f64, f64)>;

fn neighbours(g: &Graph, index: &HashMap<&str, usize>) -> Vec<Vec<usize>> {
    let mut adj = vec![Vec::new(); g.nodes.len()];
    for e in &g.edges {
        let (a, b) = (index[e.source.as_str()], index[e.target.as_str()]);
        if a != b {
            adj[a].push(b);
            adj[b].push(a);
        }
    }
    adj
}

/// Depth per node for the radial layout: the query's depth, or (whole model) the distance from
/// the most connected node of each connected part, parts one after another.
fn ring_depths(g: &Graph, adj: &[Vec<usize>], whole_model: bool) -> (Vec<u32>, Vec<Option<usize>>) {
    let n = g.nodes.len();
    let index: HashMap<&str, usize> = g.nodes.iter().enumerate().map(|(i, v)| (v.id.as_str(), i)).collect();
    if !whole_model {
        let depth = g.nodes.iter().map(|v| v.depth).collect();
        let parent = g.nodes.iter().map(|v| g.parent.get(&v.id).and_then(|p| index.get(p.as_str()).copied())).collect();
        return (depth, parent);
    }
    let mut depth = vec![u32::MAX; n];
    let mut parent = vec![None; n];
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(adj[i].len()));
    let mut base = 0;
    for &root in order.iter().filter(|&&i| !adj[i].is_empty()) {
        if depth[root] != u32::MAX {
            continue;
        }
        let mut deepest = base;
        depth[root] = base;
        let mut queue = VecDeque::from([root]);
        while let Some(i) = queue.pop_front() {
            deepest = deepest.max(depth[i]);
            for &j in &adj[i] {
                if depth[j] == u32::MAX {
                    depth[j] = depth[i] + 1;
                    parent[j] = Some(i);
                    queue.push_back(j);
                }
            }
        }
        base = deepest + 1;
    }
    // Unconnected nodes share the outer ring.
    for d in depth.iter_mut().filter(|d| **d == u32::MAX) {
        *d = base;
    }
    (depth, parent)
}

fn radial(g: &Graph, adj: &[Vec<usize>], whole_model: bool) -> Centres {
    let n = g.nodes.len();
    let (depth, parent) = ring_depths(g, adj, whole_model);
    let mut rings: Vec<Vec<usize>> = Vec::new();
    for (i, &d) in depth.iter().enumerate().take(n) {
        let d = d as usize;
        if rings.len() <= d {
            rings.resize(d + 1, Vec::new());
        }
        rings[d].push(i);
    }
    let mut pos = vec![(0.0, 0.0); n];
    let mut angle = vec![0.0f64; n];
    let mut radius = 0.0f64;
    let step = 120.0 + GAP_X + 60.0;
    for (d, ring) in rings.iter_mut().enumerate() {
        if ring.is_empty() {
            continue;
        }
        if d > 0 {
            // Keep branches together: order by the parent's angle, then as found.
            ring.sort_by(|&a, &b| {
                let pa = parent[a].map_or(0.0, |p| angle[p]);
                let pb = parent[b].map_or(0.0, |p| angle[p]);
                pa.partial_cmp(&pb).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        let arc: f64 = ring.iter().map(|&i| size_of(&g.nodes[i].kind).0 + GAP_X).sum();
        radius = if d == 0 && ring.len() == 1 { 0.0 } else { (radius + step).max(arc / TAU) };
        for (k, &i) in ring.iter().enumerate() {
            let a = if ring.len() == 1 && d > 0 { parent[i].map_or(0.0, |p| angle[p]) } else { TAU * k as f64 / ring.len() as f64 - TAU / 4.0 };
            angle[i] = a;
            pos[i] = (radius * a.cos(), radius * a.sin() * 0.75);
        }
    }
    pos
}

fn layers(g: &Graph, adj: &[Vec<usize>], whole_model: bool) -> Centres {
    let n = g.nodes.len();
    let band_of = |kind: &str| catalog::element_type(kind).map_or(BANDS.len() - 1, |t| BANDS.iter().position(|b| *b == t.folder).unwrap_or(BANDS.len() - 1));
    let mut bands: Vec<Vec<usize>> = vec![Vec::new(); BANDS.len()];
    for (i, v) in g.nodes.iter().enumerate() {
        // A Junction stays in "Other" (its Archi folder): in its neighbour's row a branch to it
        // would run straight through the figures in between.
        bands[band_of(&v.kind)].push(i);
    }
    // Left to right as a force layout with each layer on its own line puts them: related
    // elements stay close and a chain keeps its order (a barycentre sweep tends to swap the ends
    // of a chain).
    let mut line = vec![0.0; n];
    for (k, band) in bands.iter().filter(|b| !b.is_empty()).enumerate() {
        for &i in band {
            line[i] = k as f64 * 160.0;
        }
    }
    let free = force(g, adj, whole_model, &vec![None; n], Some(&line));
    // Relationships inside one layer are drawn along its row, so each group of connected elements
    // in a layer is put in a line, from one end of it (breadth-first from an outermost element,
    // as Cuthill–McKee): a chain keeps its order and no line runs through a figure in between.
    // Groups and their direction follow the force layout's left to right.
    let fx = |i: usize| free[i].0;
    let by_x = |a: &usize, b: &usize| fx(*a).partial_cmp(&fx(*b)).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(b));
    for band in bands.iter_mut() {
        let members: HashSet<usize> = band.iter().copied().collect();
        let walk = |from: usize| -> Vec<usize> {
            let mut seen = HashSet::from([from]);
            let mut order = vec![from];
            let mut k = 0;
            while k < order.len() {
                let mut next: Vec<usize> = adj[order[k]].iter().copied().filter(|j| members.contains(j) && !seen.contains(j)).collect();
                next.sort_by(by_x);
                next.dedup();
                for j in next {
                    if seen.insert(j) {
                        order.push(j);
                    }
                }
                k += 1;
            }
            order
        };
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut placed: HashSet<usize> = HashSet::new();
        let mut sorted = band.clone();
        sorted.sort_by(by_x);
        for &i in &sorted {
            if placed.contains(&i) {
                continue;
            }
            let far = *walk(i).last().unwrap();
            let mut order = walk(far);
            if fx(order[0]) > fx(*order.last().unwrap()) {
                order.reverse();
            }
            placed.extend(order.iter().copied());
            groups.push(order);
        }
        let mean = |g: &Vec<usize>| g.iter().map(|&i| fx(i)).sum::<f64>() / g.len() as f64;
        groups.sort_by(|a, b| mean(a).partial_cmp(&mean(b)).unwrap_or(std::cmp::Ordering::Equal));
        *band = groups.concat();
    }
    let cols = ((n as f64).sqrt() * 1.5).ceil().max(6.0) as usize;
    let mut pos = vec![(0.0, 0.0); n];
    let mut y = 0.0;
    for band in bands.iter().filter(|b| !b.is_empty()) {
        for row in band.chunks(cols) {
            let width: f64 = row.iter().map(|&i| size_of(&g.nodes[i].kind).0).sum::<f64>() + GAP_X * (row.len() - 1) as f64;
            let height = row.iter().map(|&i| size_of(&g.nodes[i].kind).1).fold(0.0, f64::max);
            // Rows are centred on x = 0.
            let mut x = -width / 2.0;
            for &i in row {
                let w = size_of(&g.nodes[i].kind).0;
                pos[i] = (x + w / 2.0, y + height / 2.0);
                x += w + GAP_X;
            }
            y += height + GAP_Y;
        }
        // A wider gap between layers than between rows of one layer.
        y += GAP_Y / 2.0;
    }
    pos
}

/// Fruchterman–Reingold from the radial positions; pinned nodes stay.
/// With `lines`, each node stays at its y and moves only sideways.
fn force(g: &Graph, adj: &[Vec<usize>], whole_model: bool, pinned: &[Option<(f64, f64)>], lines: Option<&[f64]>) -> Centres {
    let n = g.nodes.len();
    let mut pos = radial(g, adj, whole_model);
    if let Some(ys) = lines {
        for (p, y) in pos.iter_mut().zip(ys) {
            p.1 = *y;
        }
    }
    for (i, p) in pinned.iter().enumerate() {
        if let Some(p) = p {
            pos[i] = *p;
        }
    }
    if n < 2 {
        return pos;
    }
    let k = 190.0f64;
    let edges: Vec<(usize, usize)> = adj.iter().enumerate().flat_map(|(a, js)| js.iter().filter(move |&&b| a < b).map(move |&b| (a, b))).collect();
    // Gravity weakens for big graphs: they need more room, and a dense blob costs more pairs.
    let gravity = 0.02 * (200.0 / n as f64).min(1.0).sqrt();
    // At most 300 steps and a fixed amount of work, counted (not timed, so the result stays
    // deterministic): the temperature falls with whichever is further used up, so big graphs get
    // fewer, larger steps.
    let mut work = 0.0f64;
    for it in 0..300 {
        let progress = (it as f64 / 300.0).max(work / FORCE_WORK);
        if progress >= 1.0 {
            break;
        }
        let temp = k * (1.0 - progress).max(0.01);
        let mut disp = vec![(0.0f64, 0.0f64); n];
        // Repulsion only between nodes closer than 2k (grid cells): linear instead of quadratic
        // in the number of nodes; further apart it is weak anyway, and gravity holds parts together.
        let near = near_pairs(&pos, 2.0 * k);
        // Building the grid costs about ten lookups per node.
        work += (near.len() + edges.len() + 10 * n) as f64;
        for (a, b) in near {
            {
                let (mut dx, mut dy) = (pos[a].0 - pos[b].0, pos[a].1 - pos[b].1);
                if dx == 0.0 && dy == 0.0 {
                    // Same spot: separate in a fixed direction (deterministic).
                    dx = 1.0 + (a % 7) as f64;
                    dy = 1.0 + (b % 5) as f64;
                }
                let d2 = (dx * dx + dy * dy).max(1.0);
                let f = k * k / d2;
                disp[a].0 += dx * f;
                disp[a].1 += dy * f;
                disp[b].0 -= dx * f;
                disp[b].1 -= dy * f;
            }
        }
        for &(a, b) in &edges {
            let (dx, dy) = (pos[a].0 - pos[b].0, pos[a].1 - pos[b].1);
            let d = (dx * dx + dy * dy).sqrt().max(1.0);
            let f = d / k;
            disp[a].0 -= dx * f;
            disp[a].1 -= dy * f;
            disp[b].0 += dx * f;
            disp[b].1 += dy * f;
        }
        for i in 0..n {
            if pinned[i].is_some() {
                continue;
            }
            // A little gravity keeps unconnected parts near.
            disp[i].0 -= pos[i].0 * gravity;
            disp[i].1 -= pos[i].1 * gravity;
            if lines.is_some() {
                disp[i].1 = 0.0;
            }
            let len = (disp[i].0 * disp[i].0 + disp[i].1 * disp[i].1).sqrt();
            if len > 0.0 {
                let m = len.min(temp) / len;
                pos[i].0 += disp[i].0 * m;
                pos[i].1 += disp[i].1 * m;
            }
        }
    }
    pos
}

/// Pairs `(a, b)`, `a < b`, of points in the same or a neighbouring grid cell of size `cell`
/// (every pair closer than `cell` on both axes is among them). In index order, so layouts stay
/// deterministic.
fn near_pairs(pos: &[(f64, f64)], cell: f64) -> Vec<(usize, usize)> {
    let key = |p: &(f64, f64)| ((p.0 / cell).floor() as i64, (p.1 / cell).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, p) in pos.iter().enumerate() {
        grid.entry(key(p)).or_default().push(i);
    }
    let mut pairs = Vec::new();
    for (a, p) in pos.iter().enumerate() {
        let (cx, cy) = key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(cell) = grid.get(&(cx + dx, cy + dy)) {
                    pairs.extend(cell.iter().filter(|&&b| b > a).map(|&b| (a, b)));
                }
            }
        }
    }
    pairs
}

/// Push overlapping boxes apart (pinned ones stay), along the axis that needs less movement.
fn separate(g: &Graph, pos: &mut Centres, pinned: &[Option<(f64, f64)>]) {
    let half: Vec<(f64, f64)> = g
        .nodes
        .iter()
        .map(|v| {
            let (w, h) = size_of(&v.kind);
            ((w + GAP_X / 2.0) / 2.0, (h + GAP_Y / 2.0) / 2.0)
        })
        .collect();
    // Boxes can only overlap within one grid cell of each other.
    let cell = half.iter().fold(1.0f64, |m, h| m.max(2.0 * h.0).max(2.0 * h.1));
    // Also on a work budget: in a very dense graph some overlap may remain rather than the page
    // hanging.
    let mut work = 0usize;
    for _ in 0..60 {
        let mut moved = false;
        let near = near_pairs(pos, cell);
        work += near.len();
        if work > SEPARATE_WORK {
            break;
        }
        for (a, b) in near {
            {
                let ox = half[a].0 + half[b].0 - (pos[a].0 - pos[b].0).abs();
                let oy = half[a].1 + half[b].1 - (pos[a].1 - pos[b].1).abs();
                if ox <= 0.0 || oy <= 0.0 {
                    continue;
                }
                moved = true;
                let (fa, fb) = match (pinned[a].is_some(), pinned[b].is_some()) {
                    (true, true) => continue,
                    (true, false) => (0.0, 1.0),
                    (false, true) => (1.0, 0.0),
                    _ => (0.5, 0.5),
                };
                if ox < oy {
                    let s = if pos[a].0 < pos[b].0 || (pos[a].0 == pos[b].0 && a < b) { -1.0 } else { 1.0 };
                    pos[a].0 += s * ox * fa;
                    pos[b].0 -= s * ox * fb;
                } else {
                    let s = if pos[a].1 < pos[b].1 || (pos[a].1 == pos[b].1 && a < b) { -1.0 } else { 1.0 };
                    pos[a].1 += s * oy * fa;
                    pos[b].1 -= s * oy * fb;
                }
            }
        }
        if !moved {
            break;
        }
    }
}

/// Top-left corners in view coordinates, on the grid, inside the margin.
fn place(g: &mut Graph, q: &VisualQuery) -> Vec<(i32, i32)> {
    let index: HashMap<&str, usize> = g.nodes.iter().enumerate().map(|(i, v)| (v.id.as_str(), i)).collect();
    let adj = neighbours(g, &index);
    let whole_model = q.start.is_empty();
    let fixed: HashMap<&str, (i32, i32)> = q.fixed.iter().map(|f| (f.id.as_str(), (f.x, f.y))).collect();
    let pinned: Vec<Option<(f64, f64)>> = g
        .nodes
        .iter()
        .map(|v| {
            fixed.get(v.id.as_str()).map(|&(x, y)| {
                let (w, h) = size_of(&v.kind);
                (x as f64 + w / 2.0, y as f64 + h / 2.0)
            })
        })
        .collect();
    let mut pos = match q.layout {
        Layout::Force => force(g, &adj, whole_model, &pinned, None),
        Layout::Layers => layers(g, &adj, whole_model),
        Layout::Radial => radial(g, &adj, whole_model),
    };
    let any_pinned = pinned.iter().any(Option::is_some);
    if q.layout != Layout::Force && any_pinned {
        // Computed without the pinned nodes in mind: move the rest next to them.
        let (min_x, min_y) = pos.iter().enumerate().filter(|(i, _)| pinned[*i].is_none()).fold((f64::MAX, f64::MAX), |(mx, my), (i, p)| {
            let (w, h) = size_of(&g.nodes[i].kind);
            (mx.min(p.0 - w / 2.0), my.min(p.1 - h / 2.0))
        });
        for (i, p) in pos.iter_mut().enumerate() {
            match pinned[i] {
                Some(fp) => *p = fp,
                None => *p = (p.0 - min_x + MARGIN, p.1 - min_y + MARGIN),
            }
        }
    }
    separate(g, &mut pos, &pinned);
    let corners: Vec<(f64, f64)> = pos
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (w, h) = size_of(&g.nodes[i].kind);
            (p.0 - w / 2.0, p.1 - h / 2.0)
        })
        .collect();
    // Shift into view: by the free nodes only when some are pinned (pinned ones keep their place).
    let (min_x, min_y) = corners
        .iter()
        .enumerate()
        .filter(|(i, _)| !any_pinned || pinned[*i].is_none())
        .fold((f64::MAX, f64::MAX), |(mx, my), (_, c)| (mx.min(c.0), my.min(c.1)));
    let (dx, dy) = if min_x == f64::MAX {
        (0.0, 0.0)
    } else if any_pinned {
        ((MARGIN - min_x).max(0.0), (MARGIN - min_y).max(0.0))
    } else {
        (MARGIN - min_x, MARGIN - min_y)
    };
    let snap = |v: f64| ((v / GRID).round() * GRID) as i32;
    g.nodes
        .iter_mut()
        .enumerate()
        .map(|(i, v)| {
            if let Some(&(x, y)) = fixed.get(v.id.as_str()) {
                v.fixed = true;
                return (x.max(0), y.max(0));
            }
            (snap(corners[i].0 + dx).max(0), snap(corners[i].1 + dy).max(0))
        })
        .collect()
}

/// The graph as a diagram: one object per node, connections in the order Archi's Generate View
/// adds them (per object, its element's source relationships in model order).
fn diagram(g: &Graph, at: &[(i32, i32)], id: &str, name: &str, viewpoint: &str, mut next_id: impl FnMut(&str) -> String) -> Diagram {
    let mut children: Vec<DiagramObject> = g
        .nodes
        .iter()
        .zip(at)
        .map(|(v, &(x, y))| {
            let (w, h) = catalog::default_size(&v.kind);
            DiagramObject {
                common: Common { id: next_id(&v.id), ..Default::default() },
                kind: "DiagramObject".into(),
                archimate_element: Some(v.id.clone()),
                bounds: Some(Bounds { x, y, width: w, height: h }),
                ..Default::default()
            }
        })
        .collect();
    let object_of: HashMap<String, usize> = g.nodes.iter().enumerate().map(|(i, v)| (v.id.clone(), i)).collect();
    let mut by_source: HashMap<&str, Vec<&VisualEdge>> = HashMap::new();
    for e in &g.edges {
        by_source.entry(&e.source).or_default().push(e);
    }
    for i in 0..children.len() {
        for r in by_source.get(g.nodes[i].id.as_str()).into_iter().flatten() {
            let t = object_of[&r.target];
            let c = Connection {
                common: Common { id: next_id(&r.id), ..Default::default() },
                kind: "Connection".into(),
                source: children[i].common.id.clone(),
                target: children[t].common.id.clone(),
                archimate_relationship: Some(r.id.clone()),
                ..Default::default()
            };
            children[t].target_connections.push(c.common.id.clone());
            children[i].source_connections.push(c);
        }
    }
    Diagram {
        common: Common { id: id.to_string(), name: Some(name.to_string()).filter(|n| !n.is_empty()), ..Default::default() },
        viewpoint: Some(viewpoint.to_string()).filter(|v| !v.is_empty()),
        children,
    }
}

/// As [`visualise_indexed`] for a model without an index: builds one.
pub fn visualise(model: &Model, q: &VisualQuery) -> Visual {
    with_index(model, |at| visualise_indexed(at, q))
}

/// The graph for a query, laid out and drawn.
pub fn visualise_indexed(at: Indexed, q: &VisualQuery) -> Visual {
    let draw = |d: &Diagram| render_view_indexed(at, d, &HashMap::new());
    let mut g = build_graph(at, q);
    if let Some(size) = over_limit(&g, q) {
        let view = draw(&Diagram { common: Common { id: "visualiser".into(), ..Default::default() }, viewpoint: None, children: Vec::new() });
        return Visual { nodes: Vec::new(), edges: Vec::new(), view, too_large: Some(size) };
    }
    let places = place(&mut g, q);
    let view = draw(&diagram(&g, &places, "visualiser", "Visualiser", &q.viewpoint, |id| id.to_string()));
    Visual { nodes: g.nodes, edges: g.edges, view, too_large: None }
}

/// As [`generate_diagram_indexed`] for a model without an index: builds one.
pub fn generate_diagram(model: &Model, q: &VisualQuery, id: &str, name: &str, viewpoint: &str, next_id: impl FnMut(&str) -> String) -> Diagram {
    with_index(model, |at| generate_diagram_indexed(at, q, id, name, viewpoint, next_id))
}

/// A new view showing what the visualiser shows (Archi's Generate View, with the visualiser's
/// layout); ids from `next_id`.
pub fn generate_diagram_indexed(at: Indexed, q: &VisualQuery, id: &str, name: &str, viewpoint: &str, next_id: impl FnMut(&str) -> String) -> Diagram {
    let mut g = build_graph(at, q);
    let places = place(&mut g, q);
    diagram(&g, &places, id, name, viewpoint, next_id)
}

/// Names of the model's specializations (Archi `profile`s), for the filter.
pub fn specialization_names(model: &Model) -> Vec<String> {
    let mut names: Vec<String> =
        model.common.extra_children.iter().filter(|n| n.name == "profile").filter_map(|n| n.attr("name")).map(str::to_string).collect();
    names.sort();
    names.dedup();
    names
}
