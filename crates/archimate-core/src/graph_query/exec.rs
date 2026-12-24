//! Runs a [`Plan`]. Rows are pushed from clause to clause: a match goes through all later clauses
//! before the next one is looked for, so a `LIMIT` ends the search and a `count` keeps nothing.
//! Rows are only kept where they have to be: for sorting, grouping and `DISTINCT`.
//!
//! Everything that takes time spends steps, everything that is kept is counted ([`Budget`]). Steps
//! along a repeated relationship use a stack of their own; what recurses is limited by the length of
//! the query (`parser::MAX_DEPTH`, `parser::MAX_PARTS`).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::ast::{CompareOp, MathOp, Search, Span, TextOp};
use super::graph::{text_or_null, Graph, Hop, Hops};
use super::names::Kinds;
use super::plan::{Aggregate, Ex, Field, Fold, Func, MatchPlan, NodeVar, OpKind, Plan, Projection, Stage, StepVar};
use super::value::{Edge, Handle, Path, Text, Value};
use super::{Budget, Code, Fault, GraphCell, GraphNumber};
use crate::index::Direction;
use crate::model::Item;

/// Largest single value (see [`Value::weight`]) and deepest list in a list a query can make.
const MAX_WEIGHT: usize = 1_000_000;
const MAX_LISTS: u32 = 16;
/// Steps for a node that a breadth-first search finds: remembering it takes longer than looking at it.
const DISCOVERY: usize = 5;
/// Steps to look up the two ends of a relationship.
const ACROSS: usize = 5;

type Res<T> = Result<T, Fault>;
type Row<'a> = Vec<Value<'a>>;
/// Called for every match, with the row it filled.
type Emit<'e, 'a, 'p> = &'e mut dyn FnMut(&mut Exec<'a, 'p>, &mut Row<'a>) -> Res<Flow>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    Go,
    /// Nobody needs more rows.
    Stop,
}

pub struct Exec<'a, 'p> {
    graph: Graph<'a>,
    pub budget: Budget,
    plan: &'p Plan,
    sinks: Vec<Sink<'a>>,
    /// The last search of each step for shortest paths: the next row often asks from the same node.
    searches: HashMap<usize, Breadth>,
    /// The clause that runs, for errors about limits.
    pub span: Span,
    max_rows: usize,
    pub rows: Vec<Vec<GraphCell>>,
    pub truncated: bool,
}

/// What a `WITH` or `RETURN` keeps.
#[derive(Default)]
struct Sink<'a> {
    seen: HashSet<Vec<u8>>,
    groups: HashMap<Vec<u8>, usize>,
    /// Keys and aggregates, in the order the groups came up.
    folded: Vec<(Row<'a>, Vec<State<'a>>)>,
    /// Sort keys and items.
    sorting: Vec<(Row<'a>, Row<'a>)>,
    skipped: u64,
    passed: u64,
}

#[derive(Default)]
struct State<'a> {
    count: u64,
    /// `min`, `max`
    best: Option<Value<'a>>,
    items: Vec<Value<'a>>,
    /// The sum while it is whole; `None` once a fraction came or it got too large.
    whole: Option<i64>,
    sum: f64,
    seen: HashSet<Vec<u8>>,
}

/// Breadth-first search from one node, continued as far as needed.
struct Breadth {
    root: Handle,
    /// What was found, from near to far; the root first.
    order: Vec<Reached>,
    /// The first in `order` not gone on from.
    next: usize,
    /// For every item of the model the number of the search that found it last, and its place in
    /// `order`. With the number the list serves the next search without being cleared.
    marks: Vec<(u32, u32)>,
    number: u32,
}

#[derive(Clone, Copy)]
struct Reached {
    node: Handle,
    distance: u32,
    /// The place in `order` it was first reached from, and over what.
    from: Option<(u32, Edge)>,
}

impl Breadth {
    fn start(&mut self, root: Handle, place: usize) {
        self.root = root;
        self.number += 1;
        self.next = 0;
        self.order.clear();
        self.reach(place, Reached { node: root, distance: 0, from: None });
    }

    fn reach(&mut self, place: usize, reached: Reached) {
        self.marks[place] = (self.number, self.order.len() as u32);
        self.order.push(reached);
    }

    fn find(&self, place: usize) -> Option<Reached> {
        let (number, at) = self.marks[place];
        (number == self.number).then(|| self.order[at as usize])
    }
}

/// The ways on from a node: relationships, then views.
struct Ways {
    lists: [Option<Hops>; 2],
    direction: Direction,
    list: usize,
    at: usize,
}

impl Iterator for Ways {
    type Item = Hop;
    fn next(&mut self) -> Option<Hop> {
        while self.list < 2 {
            if let Some(hop) = self.lists[self.list].as_ref().and_then(|l| l.get(self.at)) {
                self.at += 1;
                return Some(*hop);
            }
            self.list += 1;
            self.at = 0;
        }
        None
    }
}

fn opposite(d: Direction) -> Direction {
    match d {
        Direction::Out => Direction::In,
        Direction::In => Direction::Out,
        Direction::Both => Direction::Both,
    }
}

impl<'a, 'p> Exec<'a, 'p> {
    pub fn new(graph: Graph<'a>, budget: Budget, plan: &'p Plan, max_rows: usize) -> Self {
        let sinks = plan.stages.iter().map(|_| Sink::default()).collect();
        Exec { graph, budget, plan, sinks, searches: HashMap::new(), span: Span::default(), max_rows, rows: Vec::new(), truncated: false }
    }

    pub fn run(&mut self) -> Res<()> {
        self.feed(0, &mut Vec::new())?;
        for stage in 0..self.plan.stages.len() {
            self.finish(stage)?;
        }
        Ok(())
    }

    // ── clauses ──

    /// One row into a clause.
    fn feed(&mut self, stage: usize, row: &mut Row<'a>) -> Res<Flow> {
        self.budget.spend(1)?;
        let Some(clause) = self.plan.stages.get(stage) else { return self.deliver(row) };
        let outer = self.span;
        let flow = match clause {
            Stage::Match(m) => {
                self.span = m.span;
                self.feed_match(stage, m, row)
            }
            Stage::Project(p) => {
                self.span = p.span;
                self.feed_projection(stage, p, row)
            }
        }?;
        self.span = outer;
        Ok(flow)
    }

    fn feed_match(&mut self, stage: usize, plan: &'p MatchPlan, row: &mut Row<'a>) -> Res<Flow> {
        let mut found = false;
        if plan.sorted {
            let mut matches: Vec<(Vec<u64>, Row<'a>)> = Vec::new();
            let mut kept = 0;
            self.matches(plan, row, &mut |exec, row| {
                let place = exec.place(plan, row);
                exec.budget.spend(place.len() * ACROSS)?;
                let values: Row = plan.fills.iter().map(|slot| row[*slot].clone()).collect();
                let weight = 2 + place.len() / 2 + values.iter().map(Value::weight).sum::<usize>();
                exec.budget.hold(weight)?;
                kept += weight;
                matches.push((place, values));
                Ok(Flow::Go)
            })?;
            self.spend_sorting(matches.len())?;
            matches.sort_unstable_by(|a, b| a.0.cmp(&b.0)); // the places are all different
            for (_, values) in matches {
                found = true;
                for (slot, value) in plan.fills.iter().zip(values) {
                    row[*slot] = value;
                }
                if self.feed(stage + 1, row)? == Flow::Stop {
                    return Ok(Flow::Stop);
                }
            }
            self.budget.release(kept);
        } else {
            let flow = self.matches(plan, row, &mut |exec, row| {
                found = true;
                exec.feed(stage + 1, row)
            })?;
            if flow == Flow::Stop {
                return Ok(Flow::Stop);
            }
        }
        if plan.optional && !found {
            plan.fills.iter().for_each(|slot| row[*slot] = Value::Null);
            return self.feed(stage + 1, row);
        }
        Ok(Flow::Go)
    }

    fn feed_projection(&mut self, stage: usize, p: &'p Projection, row: &mut Row<'a>) -> Res<Flow> {
        if p.limit == Some(0) {
            return Ok(Flow::Stop);
        }
        let Some(grouping) = &p.grouping else {
            let items = self.values(&p.items, row)?;
            return self.project(stage, p, items, Some(row));
        };
        let keys = self.values(&grouping.keys, row)?;
        let key = self.key(&keys)?;
        let sink = &self.sinks[stage];
        // Without keys there is one group.
        let known = if keys.is_empty() { (!sink.folded.is_empty()).then_some(0) } else { sink.groups.get(&key).copied() };
        let group = match known {
            Some(group) => group,
            None => {
                self.budget.hold(4 + key.len() / 16 + keys.iter().map(Value::weight).sum::<usize>())?;
                let sink = &mut self.sinks[stage];
                sink.folded.push((keys, new_states(&grouping.folds)));
                sink.groups.insert(key, sink.folded.len() - 1);
                sink.folded.len() - 1
            }
        };
        for (i, fold) in grouping.folds.iter().enumerate() {
            let value = match &fold.of {
                None => Value::Bool(true),
                Some(of) => self.eval(of, row)?,
            };
            if value.is_null() {
                continue; // no aggregate counts what is not there
            }
            let state = &mut self.sinks[stage].folded[group].1[i];
            if fold.distinct {
                let mut key = Vec::new();
                value.key(&mut key);
                self.budget.spend(value.weight())?;
                self.budget.hold(1 + key.len() / 16)?;
                if !state.seen.insert(key) {
                    continue;
                }
            }
            state.count += 1;
            match fold.fold {
                Fold::Count => {}
                Fold::Collect => {
                    self.budget.hold(value.weight())?;
                    state.items.push(value);
                }
                Fold::Min | Fold::Max => {
                    let better = if fold.fold == Fold::Min { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
                    if state.best.as_ref().is_none_or(|best| value.order(best) == better) {
                        state.best = Some(value);
                    }
                }
                Fold::Sum | Fold::Avg => match value {
                    Value::Int(n) => {
                        state.whole = state.whole.and_then(|sum| sum.checked_add(n));
                        state.sum += n as f64;
                    }
                    Value::Float(n) => {
                        state.whole = None;
                        state.sum += n;
                    }
                    _ => {} // not a number, as far as a query can still get here
                },
            }
        }
        Ok(Flow::Go)
    }

    /// The items of one row: to the next clause, or kept for `ORDER BY`. `before` is the row they
    /// were made from.
    fn project(&mut self, stage: usize, p: &'p Projection, items: Row<'a>, before: Option<&mut Row<'a>>) -> Res<Flow> {
        if p.distinct {
            let key = self.key(&items)?;
            self.budget.hold(1 + key.len() / 16)?;
            if !self.sinks[stage].seen.insert(key) {
                return Ok(Flow::Go);
            }
        }
        if p.order.is_empty() {
            return self.pass(stage, p, items);
        }
        let mut alone = Vec::new();
        let (row, first) = match (before, p.order_after) {
            (Some(row), Some(first)) => (row, first),
            _ => (&mut alone, 0),
        };
        row.resize(first, Value::Null);
        row.extend(items.iter().cloned());
        let keys = p.order.iter().map(|(ex, _)| self.eval(ex, row)).collect::<Res<Row>>()?;
        row.truncate(first);
        self.budget.hold(2 + keys.iter().chain(&items).map(Value::weight).sum::<usize>())?;
        self.sinks[stage].sorting.push((keys, items));
        Ok(Flow::Go)
    }

    /// `SKIP`, `LIMIT`, then the `WHERE` of `WITH`, then the next clause.
    fn pass(&mut self, stage: usize, p: &'p Projection, mut items: Row<'a>) -> Res<Flow> {
        let sink = &mut self.sinks[stage];
        if sink.skipped < p.skip {
            sink.skipped += 1;
            return Ok(Flow::Go);
        }
        if p.limit.is_some_and(|limit| sink.passed >= limit) {
            return Ok(Flow::Stop);
        }
        sink.passed += 1;
        let last = p.limit == Some(sink.passed);
        let wanted = match &p.filter {
            Some(filter) => self.truth(filter, &mut items)? == Some(true),
            None => true,
        };
        if wanted && self.feed(stage + 1, &mut items)? == Flow::Stop || last {
            return Ok(Flow::Stop);
        }
        Ok(Flow::Go)
    }

    /// No more rows come into this clause: what it kept goes on.
    fn finish(&mut self, stage: usize) -> Res<()> {
        let Stage::Project(p) = &self.plan.stages[stage] else { return Ok(()) };
        self.span = p.span;
        if let Some(grouping) = &p.grouping {
            let mut folded = std::mem::take(&mut self.sinks[stage].folded);
            self.sinks[stage].groups.clear();
            if folded.is_empty() && grouping.keys.is_empty() {
                folded.push((Vec::new(), new_states(&grouping.folds))); // one group, of no rows
            }
            for (mut row, states) in folded {
                for (fold, state) in grouping.folds.iter().zip(states) {
                    row.push(checked(state.result(fold.fold))?);
                }
                let items = self.values(&p.items, &mut row)?;
                if self.project(stage, p, items, None)? == Flow::Stop {
                    break;
                }
            }
        }
        if !p.order.is_empty() {
            let mut rows = std::mem::take(&mut self.sinks[stage].sorting);
            self.spend_sorting(rows.len())?;
            rows.sort_by(|(a, _), (b, _)| {
                let columns = a.iter().zip(b).zip(&p.order);
                let first = columns.map(|((a, b), (_, descending))| if *descending { b.order(a) } else { a.order(b) }).find(|o| o.is_ne());
                first.unwrap_or(std::cmp::Ordering::Equal)
            });
            for (_, items) in rows {
                if self.pass(stage, p, items)? == Flow::Stop {
                    break;
                }
            }
        }
        Ok(())
    }

    /// One row of the result.
    fn deliver(&mut self, row: &Row<'a>) -> Res<Flow> {
        if self.rows.len() >= self.max_rows {
            self.truncated = true;
            return Ok(Flow::Stop);
        }
        let weight = row.iter().map(Value::weight).sum::<usize>();
        self.budget.spend(weight)?;
        self.budget.hold(weight)?;
        let cells = row.iter().map(|v| self.cell(v)).collect();
        self.rows.push(cells);
        Ok(Flow::Go)
    }

    fn spend_sorting(&mut self, rows: usize) -> Res<()> {
        self.budget.spend(rows * (usize::BITS - rows.leading_zeros()) as usize / 4)
    }

    /// Equal for rows that `DISTINCT` and grouping take as one.
    fn key(&mut self, row: &[Value<'a>]) -> Res<Vec<u8>> {
        self.budget.spend(row.iter().map(Value::weight).sum())?;
        let mut key = Vec::new();
        row.iter().for_each(|v| v.key(&mut key));
        Ok(key)
    }

    // ── patterns ──

    /// Every match of the pattern, for one row.
    fn matches(&mut self, plan: &'p MatchPlan, row: &mut Row<'a>, emit: Emit<'_, 'a, 'p>) -> Res<Flow> {
        if row.len() < plan.width {
            row.resize(plan.width, Value::Null);
        }
        if !self.passes(&plan.before, row)? {
            return Ok(Flow::Go);
        }
        self.op(plan, 0, row, &mut Vec::new(), emit)
    }

    fn passes(&mut self, conditions: &'p [Ex], row: &mut Row<'a>) -> Res<bool> {
        for c in conditions {
            if self.truth(c, row)? != Some(true) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Step `at` is done: its conditions, then the next step.
    fn next(&mut self, plan: &'p MatchPlan, at: usize, row: &mut Row<'a>, used: &mut Vec<Edge>, emit: Emit<'_, 'a, 'p>) -> Res<Flow> {
        if self.passes(&plan.ops[at].filters, row)? {
            return self.op(plan, at + 1, row, used, emit);
        }
        Ok(Flow::Go)
    }

    /// `used`: the relationships of this match so far; none is used twice.
    fn op(&mut self, plan: &'p MatchPlan, at: usize, row: &mut Row<'a>, used: &mut Vec<Edge>, emit: Emit<'_, 'a, 'p>) -> Res<Flow> {
        let Some(op) = plan.ops.get(at) else { return emit(self, row) };
        match &op.kind {
            OpKind::Bound(node) => {
                let node = &plan.nodes[*node];
                let Value::Node(h) = row[node.slot] else { return Ok(Flow::Go) }; // null, from an OPTIONAL MATCH
                if self.node_fits(node, h, row)? {
                    return self.next(plan, at, row, used, emit);
                }
                Ok(Flow::Go)
            }
            OpKind::ByIds(node, ids) => {
                let ids = self.eval(ids, row)?;
                self.budget.spend(ids.weight())?;
                let one = std::slice::from_ref(&ids);
                let list = if let Value::List(l) = &ids { &l.items } else { one };
                let mut found: Vec<Handle> = list.iter().filter_map(|id| if let Value::Text(id) = id { self.graph.resolve(id) } else { None }).collect();
                found.sort();
                found.dedup();
                self.candidates(plan, at, *node, &found, row, used, emit)
            }
            OpKind::Scan(node) => {
                let list = self.graph.nodes(plan.nodes[*node].kinds, &mut self.budget)?;
                self.candidates(plan, at, *node, &list, row, used, emit)
            }
            OpKind::Relationships { step, bound } => self.relationships(plan, at, &plan.steps[*step], *bound, row, used, emit),
            OpKind::Step { step, from_left, other_bound } => {
                let step = &plan.steps[*step];
                let from = &plan.nodes[if *from_left { step.left } else { step.right }];
                let Value::Node(from) = row[from.slot] else { return Ok(Flow::Go) };
                match (step.search, step.repeat) {
                    (Search::All, None) => self.single(plan, at, step, from, *from_left, *other_bound, row, used, emit),
                    (Search::All, Some(_)) => self.repeated(plan, at, step, from, *from_left, *other_bound, row, used, emit),
                    _ => self.shortest(plan, at, step, from, *from_left, *other_bound, row, used, emit),
                }
            }
            OpKind::Path(path) => {
                let path = &plan.paths[*path];
                if let Some(slot) = path.slot {
                    let Some(made) = self.path(plan, path.first, &plan.steps[path.steps.clone()], row)? else { return Ok(Flow::Go) };
                    row[slot] = Value::Path(Rc::new(made));
                }
                self.next(plan, at, row, used, emit)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn candidates(
        &mut self,
        plan: &'p MatchPlan,
        at: usize,
        node: usize,
        list: &[Handle],
        row: &mut Row<'a>,
        used: &mut Vec<Edge>,
        emit: Emit<'_, 'a, 'p>,
    ) -> Res<Flow> {
        let node = &plan.nodes[node];
        for h in list {
            self.budget.spend(1)?;
            if self.node_fits(node, *h, row)? {
                row[node.slot] = Value::Node(*h);
                if self.next(plan, at, row, used, emit)? == Flow::Stop {
                    return Ok(Flow::Stop);
                }
            }
        }
        Ok(Flow::Go)
    }

    fn node_fits(&mut self, node: &'p NodeVar, h: Handle, row: &mut Row<'a>) -> Res<bool> {
        Ok((node.kinds == Kinds::NODES || self.graph.kind(h).has(node.kinds)) && self.has_values(&node.properties, Value::Node(h), row)?)
    }

    fn has_values(&mut self, properties: &'p [(Field, Ex)], of: Value<'a>, row: &mut Row<'a>) -> Res<bool> {
        for (field, wanted) in properties {
            let wanted = self.eval(wanted, row)?;
            if self.field(&of, *field).equals(&wanted) != Some(true) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The far end of a step: is it the node that is bound, or can it become it?
    fn reaches(&mut self, node: &'p NodeVar, bound: bool, h: Handle, row: &mut Row<'a>) -> Res<bool> {
        if bound {
            return Ok(matches!(row[node.slot], Value::Node(there) if there == h));
        }
        let fits = self.node_fits(node, h, row)?;
        if fits {
            row[node.slot] = Value::Node(h);
        }
        Ok(fits)
    }

    fn is_used(&mut self, used: &[Edge], edge: Edge) -> Res<bool> {
        self.budget.spend(used.len() / 16)?;
        Ok(used.contains(&edge))
    }

    fn ways(&mut self, step: &StepVar, from: Handle, from_left: bool) -> Res<Ways> {
        let relationships = step.kinds.has(Kinds::RELATIONSHIPS).then(|| self.graph.hops(from, &mut self.budget)).transpose()?;
        let views = step.kinds.has(Kinds::IN_VIEW).then(|| self.graph.memberships(from, &mut self.budget)).transpose()?;
        let direction = if from_left { step.direction } else { opposite(step.direction) };
        Ok(Ways { lists: [relationships, views], direction, list: 0, at: 0 })
    }

    fn edge_of(&self, value: &Value) -> Option<Edge> {
        match *value {
            Value::Node(h) if matches!(self.graph.item(h), Item::Relationship(_)) => Some(Edge::Relationship(h)),
            Value::InView { concept, view } => Some(Edge::InView { concept, view }),
            _ => None,
        }
    }

    /// The relationship is bound, or all of its types are gone through; then its ends.
    #[allow(clippy::too_many_arguments)]
    fn relationships(
        &mut self,
        plan: &'p MatchPlan,
        at: usize,
        step: &'p StepVar,
        [edge_bound, left_bound, right_bound]: [bool; 3],
        row: &mut Row<'a>,
        used: &mut Vec<Edge>,
        emit: Emit<'_, 'a, 'p>,
    ) -> Res<Flow> {
        let edges: Vec<Edge> = if edge_bound {
            self.edge_of(&row[step.slot]).into_iter().collect()
        } else {
            self.graph.nodes(step.kinds, &mut self.budget)?.iter().map(|h| Edge::Relationship(*h)).collect()
        };
        for edge in edges {
            self.budget.spend(1)?;
            let (kind, ends) = match edge {
                Edge::Relationship(h) => (self.graph.kind(h), self.graph.ends(h)),
                Edge::InView { concept, view } => (Kinds::IN_VIEW, Some((concept, view))),
            };
            let Some((source, target)) = ends.filter(|_| kind.has(step.kinds)) else { continue };
            if self.is_used(used, edge)? || !self.has_values(&step.properties, edge.into(), row)? {
                continue;
            }
            if !edge_bound {
                if !self.edge_is_node(plan, step, edge, row)? {
                    continue;
                }
                row[step.slot] = edge.into();
            }
            let ways: &[(Handle, Handle)] = match step.direction {
                Direction::Out => &[(source, target)],
                Direction::In => &[(target, source)],
                Direction::Both if source == target => &[(source, target)],
                Direction::Both => &[(source, target), (target, source)],
            };
            for (left, right) in ways {
                if !self.reaches(&plan.nodes[step.left], left_bound, *left, row)? || !self.reaches(&plan.nodes[step.right], right_bound, *right, row)? {
                    continue;
                }
                used.push(edge);
                let flow = self.next(plan, at, row, used, emit)?;
                used.pop();
                if flow == Flow::Stop {
                    return Ok(Flow::Stop);
                }
            }
        }
        Ok(Flow::Go)
    }

    /// If the relationship is written as a node too: does it fit there?
    fn edge_is_node(&mut self, plan: &'p MatchPlan, step: &StepVar, edge: Edge, row: &mut Row<'a>) -> Res<bool> {
        match (step.node, edge) {
            (None, _) => Ok(true),
            (Some(node), Edge::Relationship(h)) => self.node_fits(&plan.nodes[node], h, row),
            (Some(_), Edge::InView { .. }) => Ok(false),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn single(
        &mut self,
        plan: &'p MatchPlan,
        at: usize,
        step: &'p StepVar,
        from: Handle,
        from_left: bool,
        other_bound: bool,
        row: &mut Row<'a>,
        used: &mut Vec<Edge>,
        emit: Emit<'_, 'a, 'p>,
    ) -> Res<Flow> {
        let other = &plan.nodes[if from_left { step.right } else { step.left }];
        // Between two bound nodes: look from the one with fewer ways on. The relationships between
        // them come in the same order.
        let (mut from, mut from_left, mut to) = (from, from_left, None);
        // As in (a)-[r]->(r): the far node is the relationship itself.
        let is_edge = other.slot == step.slot;
        if other_bound && !is_edge {
            let Value::Node(there) = row[other.slot] else { return Ok(Flow::Go) };
            let is_view = |h| matches!(self.graph.item(h), Item::Diagram(_));
            let turn = if is_view(from) != is_view(there) {
                is_view(from)
            } else {
                step.kinds.has(Kinds::RELATIONSHIPS) && self.graph.degree(there) < self.graph.degree(from)
            };
            to = Some(if turn { from } else { there });
            if turn {
                (from, from_left) = (there, !from_left);
            }
        }
        let ways = self.ways(step, from, from_left)?;
        let direction = ways.direction;
        for hop in ways {
            self.budget.spend(1)?;
            if !hop.fits(step.kinds, direction) || to.is_some_and(|to| to != hop.other) || self.is_used(used, hop.edge)? {
                continue;
            }
            if !self.has_values(&step.properties, hop.edge.into(), row)? || !self.edge_is_node(plan, step, hop.edge, row)? {
                continue;
            }
            row[step.slot] = hop.edge.into();
            if to.is_none() && !self.reaches(other, other_bound, hop.other, row)? {
                continue;
            }
            used.push(hop.edge);
            let flow = self.next(plan, at, row, used, emit)?;
            used.pop();
            if flow == Flow::Stop {
                return Ok(Flow::Stop);
            }
        }
        Ok(Flow::Go)
    }

    /// Every way of `min` to `max` relationships, depth first: a way comes before the ways that go
    /// on from it.
    #[allow(clippy::too_many_arguments)]
    fn repeated(
        &mut self,
        plan: &'p MatchPlan,
        at: usize,
        step: &'p StepVar,
        from: Handle,
        from_left: bool,
        other_bound: bool,
        row: &mut Row<'a>,
        used: &mut Vec<Edge>,
        emit: Emit<'_, 'a, 'p>,
    ) -> Res<Flow> {
        let other = &plan.nodes[if from_left { step.right } else { step.left }];
        let (min, max) = lengths(step);
        let first = used.len();
        let mut stack: Vec<Ways> = Vec::new();
        let mut here = from;
        loop {
            // At `here`, over `used[first..]`.
            let length = used.len() - first;
            if length >= min && self.reaches(other, other_bound, here, row)? {
                self.keep_edges(plan, step, &used[first..], !from_left, row)?;
                if self.next(plan, at, row, used, emit)? == Flow::Stop {
                    return Ok(Flow::Stop);
                }
            }
            if length < max {
                stack.push(self.ways(step, here, from_left)?);
            } else if used.len() > first {
                used.pop();
            }
            // The next way on, from the deepest node that has one.
            loop {
                let Some(ways) = stack.last_mut() else { return Ok(Flow::Go) };
                let direction = ways.direction;
                let Some(hop) = ways.next() else {
                    stack.pop();
                    if !stack.is_empty() {
                        used.pop();
                    }
                    continue;
                };
                self.budget.spend(1)?;
                if hop.fits(step.kinds, direction) && !self.is_used(used, hop.edge)? && self.has_values(&step.properties, hop.edge.into(), row)? {
                    used.push(hop.edge);
                    here = hop.other;
                    break;
                }
            }
        }
    }

    /// The relationships of a repeated step into the row, as the pattern has them from left to right.
    fn keep_edges(&mut self, plan: &MatchPlan, step: &StepVar, edges: &[Edge], reversed: bool, row: &mut Row<'a>) -> Res<()> {
        if step.keep || plan.sorted {
            self.budget.spend(edges.len())?;
            let mut items: Row = edges.iter().map(|e| (*e).into()).collect();
            if reversed {
                items.reverse();
            }
            row[step.slot] = Value::list(items);
        }
        Ok(())
    }

    /// Goes on until `goal` is found, or everything within `max` steps.
    fn search_on(&mut self, b: &mut Breadth, step: &'p StepVar, from_left: bool, goal: Option<Handle>, row: &mut Row<'a>) -> Res<()> {
        let max = lengths(step).1;
        let goal = goal.map(|g| self.graph.place(g));
        while let Some(&Reached { node, distance, .. }) = b.order.get(b.next) {
            if distance as usize >= max || goal.is_some_and(|goal| b.find(goal).is_some()) {
                break;
            }
            let from = b.next as u32;
            b.next += 1;
            let ways = self.ways(step, node, from_left)?;
            let direction = ways.direction;
            for hop in ways {
                self.budget.spend(1)?;
                let place = self.graph.place(hop.other);
                if hop.fits(step.kinds, direction) && b.find(place).is_none() && self.has_values(&step.properties, hop.edge.into(), row)? {
                    self.budget.spend(DISCOVERY)?;
                    b.reach(place, Reached { node: hop.other, distance: distance + 1, from: Some((from, hop.edge)) });
                }
            }
        }
        Ok(())
    }

    /// Of several shortest paths, `ANY SHORTEST` takes the first in the order of rows; so it does not
    /// depend on the end the search starts at.
    #[allow(clippy::too_many_arguments)]
    fn shortest(
        &mut self,
        plan: &'p MatchPlan,
        at: usize,
        step: &'p StepVar,
        root: Handle,
        from_left: bool,
        other_bound: bool,
        row: &mut Row<'a>,
        used: &mut Vec<Edge>,
        emit: Emit<'_, 'a, 'p>,
    ) -> Res<Flow> {
        let other = &plan.nodes[if from_left { step.right } else { step.left }];
        let goal = match (other_bound, &row[other.slot]) {
            (false, _) => None,
            (true, Value::Node(h)) => Some(*h),
            (true, _) => return Ok(Flow::Go),
        };
        // Values asked for in the step can depend on the row: then every row searches again.
        let known = self.searches.remove(&step.number);
        let again = known.as_ref().is_some_and(|b| b.root == root) && step.properties.is_empty();
        let mut b = known.unwrap_or_else(|| Breadth { root, order: Vec::new(), next: 0, marks: vec![(0, 0); self.graph.items], number: 0 });
        if !again {
            b.start(root, self.graph.place(root));
        }
        self.search_on(&mut b, step, from_left, goal, row)?;
        let zero = lengths(step).0 == 0;
        let ends = match goal {
            Some(goal) => b.find(self.graph.place(goal)).into_iter().collect(),
            None => b.order.clone(),
        };
        for Reached { node: end, distance, from } in ends {
            self.budget.spend(1)?;
            if (end == root && !zero) || !self.reaches(other, other_bound, end, row)? {
                continue;
            }
            // Back from the end, always to a node one step nearer to the root.
            let from_end = !from_left;
            if step.search == Search::AnyShortest && from_left {
                let mut edges = Vec::new();
                let mut back = from.filter(|_| step.keep || plan.sorted);
                while let Some((before, edge)) = back {
                    edges.push(edge);
                    back = b.order[before as usize].from;
                }
                self.keep_edges(plan, step, &edges, true, row)?;
                if self.next(plan, at, row, used, emit)? == Flow::Stop {
                    self.searches.insert(step.number, b);
                    return Ok(Flow::Stop);
                }
                continue;
            }
            let mut edges: Vec<Edge> = Vec::new();
            let mut stack = Vec::new();
            let (mut here, mut left) = (end, distance);
            'paths: loop {
                if left == 0 {
                    self.keep_edges(plan, step, &edges, from_left, row)?;
                    if self.next(plan, at, row, used, emit)? == Flow::Stop {
                        self.searches.insert(step.number, b);
                        return Ok(Flow::Stop);
                    }
                    if step.search == Search::AnyShortest || edges.pop().is_none() {
                        break;
                    }
                } else {
                    stack.push((self.ways(step, here, from_end)?, left));
                }
                loop {
                    let Some((ways, distance)) = stack.last_mut() else { break 'paths };
                    let (direction, distance) = (ways.direction, *distance);
                    let Some(hop) = ways.next() else {
                        stack.pop();
                        edges.pop();
                        continue;
                    };
                    self.budget.spend(1)?;
                    let nearer = b.find(self.graph.place(hop.other)).is_some_and(|r| r.distance + 1 == distance);
                    if nearer && hop.fits(step.kinds, direction) && self.has_values(&step.properties, hop.edge.into(), row)? {
                        edges.push(hop.edge);
                        (here, left) = (hop.other, distance - 1);
                        break;
                    }
                }
            }
        }
        self.searches.insert(step.number, b);
        Ok(Flow::Go)
    }

    /// The edges in the row for a step: one, or a list.
    fn edges(&self, value: &Value) -> Vec<Edge> {
        match value {
            Value::List(l) => l.items.iter().filter_map(|v| self.edge_of(v)).collect(),
            v => self.edge_of(v).into_iter().collect(),
        }
    }

    fn path(&mut self, plan: &MatchPlan, first: usize, steps: &[StepVar], row: &Row<'a>) -> Res<Option<Path>> {
        let Value::Node(first) = row[plan.nodes[first].slot] else { return Ok(None) };
        let mut path = Path { nodes: vec![first], edges: Vec::new() };
        let mut here = first;
        for step in steps {
            for edge in self.edges(&row[step.slot]) {
                self.budget.spend(ACROSS)?;
                let Some(next) = self.graph.across(edge, here) else { return Ok(None) };
                path.edges.push(edge);
                path.nodes.push(next);
                here = next;
            }
        }
        Ok(Some(path))
    }

    /// The match's place in the order of rows: what each part of the pattern is bound to, from left
    /// to right. A list of relationships ends with 0, so it comes before those that go on from it.
    fn place(&self, plan: &MatchPlan, row: &Row<'a>) -> Vec<u64> {
        let mut out = Vec::new();
        for path in &plan.paths {
            let Value::Node(mut here) = row[plan.nodes[path.first].slot] else { continue };
            out.push(here.0);
            for step in &plan.steps[path.steps.clone()] {
                for edge in self.edges(&row[step.slot]) {
                    here = self.graph.across(edge, here).unwrap_or(here);
                    out.push(match edge {
                        Edge::Relationship(h) => h.0 + 1,
                        Edge::InView { .. } => (1 << 63) + here.0 + 1,
                    });
                }
                if step.repeat.is_some() {
                    out.push(0);
                }
            }
        }
        out
    }

    // ── values ──

    fn values(&mut self, list: &'p [Ex], row: &mut Row<'a>) -> Res<Row<'a>> {
        list.iter().map(|ex| self.eval(ex, row)).collect()
    }

    fn truth(&mut self, ex: &'p Ex, row: &mut Row<'a>) -> Res<Option<bool>> {
        Ok(if let Value::Bool(b) = self.eval(ex, row)? { Some(b) } else { None })
    }

    fn field(&self, of: &Value<'a>, field: Field) -> Value<'a> {
        let h = match *of {
            Value::Node(h) => h,
            Value::InView { .. } if field == Field::Type => return Value::Text(Text::Model(super::names::IN_VIEW)),
            _ => return Value::Null,
        };
        match field {
            Field::Id => Value::Text(Text::Model(&self.graph.common(h).id)),
            Field::Name => text_or_null(self.graph.common(h).name.as_deref()),
            Field::Documentation => text_or_null(self.graph.common(h).documentation.as_deref()),
            Field::Type => Value::Text(Text::Model(self.graph.kind_name(h))),
            Field::Specialization => text_or_null(self.graph.specialization(h)),
        }
    }

    /// Never fails because of a value: what cannot be worked out is null. Only limits end it.
    fn eval(&mut self, ex: &'p Ex, row: &mut Row<'a>) -> Res<Value<'a>> {
        self.budget.spend(1)?;
        let truth = |b: Option<bool>| b.map_or(Value::Null, Value::Bool);
        Ok(match ex {
            Ex::Const(v) => v.clone(),
            Ex::Slot(slot) => row[*slot].clone(),
            Ex::Field(of, field) => {
                let of = self.eval(of, row)?;
                self.field(&of, *field)
            }
            Ex::UserProperty(of, key, all) => {
                let (of, key) = (self.eval(of, row)?, self.eval(key, row)?);
                let (Value::Node(h), Value::Text(key)) = (of, key) else { return Ok(Value::Null) };
                let properties = &self.graph.common(h).properties;
                self.budget.spend(properties.len())?;
                let mut values = properties.iter().filter(|p| p.key.as_deref().unwrap_or("") == &*key).map(|p| p.value.as_deref().unwrap_or(""));
                if *all {
                    checked(Value::list(values.map(|v| Value::Text(Text::Model(v))).collect()))?
                } else {
                    values.next().map_or(Value::Null, |v| Value::Text(Text::Model(v)))
                }
            }
            Ex::HasKind(of, kinds) => match self.eval(of, row)? {
                Value::Node(h) => Value::Bool(self.graph.kind(h).has(*kinds)),
                Value::InView { .. } => Value::Bool(Kinds::IN_VIEW.has(*kinds)),
                _ => Value::Null,
            },
            Ex::List(items) => checked(Value::list(self.values(items, row)?))?,
            Ex::Index(list, index) => match (self.eval(list, row)?, self.eval(index, row)?) {
                (Value::List(l), Value::Int(i)) => {
                    let from_end = if i < 0 { l.items.len() as i64 } else { 0 };
                    usize::try_from(i.saturating_add(from_end)).ok().and_then(|i| l.items.get(i).cloned()).unwrap_or(Value::Null)
                }
                _ => Value::Null,
            },
            // As in SQL: what is unknown stays unknown, unless the rest decides.
            Ex::And(list) | Ex::Or(list) => {
                let decides = matches!(ex, Ex::Or(_));
                let mut result = Some(!decides);
                for part in list {
                    match self.truth(part, row)? {
                        Some(b) if b == decides => return Ok(Value::Bool(decides)),
                        Some(_) => {}
                        None => result = None,
                    }
                }
                truth(result)
            }
            Ex::Xor(a, b) => {
                let (a, b) = (self.truth(a, row)?, self.truth(b, row)?);
                truth(a.zip(b).map(|(a, b)| a != b))
            }
            Ex::Not(a) => truth(self.truth(a, row)?.map(|b| !b)),
            Ex::Compare(op, a, b) => {
                let (a, b) = (self.eval(a, row)?, self.eval(b, row)?);
                self.budget.spend(a.weight().min(b.weight()) - 1)?;
                truth(match op {
                    CompareOp::Eq => a.equals(&b),
                    CompareOp::Ne => a.equals(&b).map(|b| !b),
                    CompareOp::Lt => a.compares(&b).map(|o| o.is_lt()),
                    CompareOp::Le => a.compares(&b).map(|o| o.is_le()),
                    CompareOp::Gt => a.compares(&b).map(|o| o.is_gt()),
                    CompareOp::Ge => a.compares(&b).map(|o| o.is_ge()),
                })
            }
            Ex::IsNull(a, not) => Value::Bool(self.eval(a, row)?.is_null() != *not),
            Ex::In(a, list) => {
                let a = self.eval(a, row)?;
                let Value::List(list) = self.eval(list, row)? else { return Ok(Value::Null) };
                let mut result = Some(false);
                for item in &list.items {
                    self.budget.spend(a.weight().min(item.weight()))?;
                    match a.equals(item) {
                        Some(true) => return Ok(Value::Bool(true)),
                        Some(false) => {}
                        None => result = None,
                    }
                }
                truth(result)
            }
            Ex::AmongTexts(a, texts, _) => match self.eval(a, row)? {
                Value::Null => Value::Null,
                Value::Text(t) => Value::Bool(texts.contains(&*t)),
                _ => Value::Bool(false),
            },
            Ex::TextMatch(op, a, b) => {
                let (a, b) = (self.eval(a, row)?, self.eval(b, row)?);
                let (Value::Text(a), Value::Text(b)) = (a, b) else { return Ok(Value::Null) };
                self.budget.spend((a.len() + b.len()) / 64)?;
                Value::Bool(match op {
                    TextOp::StartsWith => a.starts_with(&*b),
                    TextOp::EndsWith => a.ends_with(&*b),
                    TextOp::Contains => a.contains(&*b),
                })
            }
            Ex::Regex(a, regex, cost) => {
                let Value::Text(a) = self.eval(a, row)? else { return Ok(Value::Null) };
                self.budget.spend((1 + a.len() / 32) * cost)?;
                Value::Bool(regex.is_match(&*a))
            }
            Ex::Math(op, a, b) => {
                let (a, b) = (self.eval(a, row)?, self.eval(b, row)?);
                self.math(*op, a, b)?
            }
            Ex::Negate(a) => match self.eval(a, row)? {
                Value::Int(n) => n.checked_neg().map_or(Value::Null, Value::Int),
                Value::Float(n) => Value::Float(-n),
                _ => Value::Null,
            },
            Ex::Call(Func::Coalesce, args) => {
                for arg in args {
                    let value = self.eval(arg, row)?;
                    if !value.is_null() {
                        return Ok(value);
                    }
                }
                Value::Null
            }
            Ex::Call(func, args) => {
                let arg = self.eval(&args[0], row)?;
                self.call(*func, arg)?
            }
            Ex::Exists(plan) => {
                let mut found = false;
                self.matches(plan, row, &mut |_, _| {
                    found = true;
                    Ok(Flow::Stop)
                })?;
                Value::Bool(found)
            }
        })
    }

    fn call(&mut self, func: Func, arg: Value<'a>) -> Res<Value<'a>> {
        self.budget.spend(arg.weight())?;
        Ok(match (func, arg) {
            (Func::ToLower, Value::Text(t)) => Value::made(t.to_lowercase()),
            (Func::ToUpper, Value::Text(t)) => Value::made(t.to_uppercase()),
            (Func::Size, Value::Text(t)) => Value::Int(t.chars().count() as i64),
            (Func::Size, Value::List(l)) => Value::Int(l.items.len() as i64),
            (Func::Length, Value::Path(p)) => Value::Int(p.edges.len() as i64),
            (Func::Labels, Value::Node(h)) => Value::list(self.graph.labels(h).into_iter().map(|l| Value::Text(Text::Model(l))).collect()),
            (Func::Nodes, Value::Path(p)) => checked(Value::list(p.nodes.iter().map(|h| Value::Node(*h)).collect()))?,
            (Func::Relationships, Value::Path(p)) => checked(Value::list(p.edges.iter().map(|e| (*e).into()).collect()))?,
            (Func::ToInteger, Value::Text(t)) => match t.trim().parse() {
                Ok(n) => Value::Int(n),
                Err(_) => t.trim().parse().ok().filter(|_| looks_like_a_number(&t)).map_or(Value::Null, whole),
            },
            (Func::ToInteger, Value::Float(n)) => whole(n),
            (Func::ToInteger, n @ Value::Int(_)) => n,
            (Func::ToFloat, Value::Text(t)) => t.trim().parse().ok().filter(|_| looks_like_a_number(&t)).map_or(Value::Null, Value::float),
            (Func::ToFloat, Value::Int(n)) => Value::Float(n as f64),
            (Func::ToFloat, n @ Value::Float(_)) => n,
            (Func::ToText, v) => as_text(&v).map_or(Value::Null, Value::Text),
            (Func::StartNode | Func::EndNode, v) => {
                let ends = match self.edge_of(&v) {
                    Some(Edge::Relationship(h)) => self.graph.ends(h),
                    Some(Edge::InView { concept, view }) => Some((concept, view)),
                    None => None,
                };
                ends.map_or(Value::Null, |(start, end)| Value::Node(if func == Func::StartNode { start } else { end }))
            }
            _ => Value::Null,
        })
    }

    fn math(&mut self, op: MathOp, a: Value<'a>, b: Value<'a>) -> Res<Value<'a>> {
        Ok(match (op, a, b) {
            (_, Value::Null, _) | (_, _, Value::Null) => Value::Null,
            (_, Value::Int(a), Value::Int(b)) => match op {
                MathOp::Add => a.checked_add(b),
                MathOp::Subtract => a.checked_sub(b),
                MathOp::Multiply => a.checked_mul(b),
                MathOp::Divide => a.checked_div(b),
                MathOp::Modulo => a.checked_rem(b),
            }
            .map_or(Value::Null, Value::Int),
            (MathOp::Add, Value::List(a), Value::List(b)) => {
                self.budget.spend(a.items.len() + b.items.len())?;
                checked(Value::list(a.items.iter().chain(&b.items).cloned().collect()))?
            }
            (op, a, b) => match (as_float(&a), as_float(&b)) {
                (Some(a), Some(b)) => Value::float(match op {
                    MathOp::Add => a + b,
                    MathOp::Subtract => a - b,
                    MathOp::Multiply => a * b,
                    MathOp::Divide => a / b,
                    MathOp::Modulo => a % b,
                }),
                _ if op == MathOp::Add && (matches!(a, Value::Text(_)) || matches!(b, Value::Text(_))) => match (as_text(&a), as_text(&b)) {
                    (Some(a), Some(b)) => {
                        let weight = (a.len() + b.len()) / 32;
                        self.budget.spend(weight)?;
                        if weight > MAX_WEIGHT {
                            return Err(too_large());
                        }
                        Value::made([&*a, &*b].concat())
                    }
                    _ => Value::Null,
                },
                _ => Value::Null,
            },
        })
    }

    // ── the result ──

    fn cell(&self, value: &Value<'a>) -> GraphCell {
        match value {
            Value::Null => GraphCell::Null,
            Value::Bool(value) => GraphCell::Bool { value: *value },
            Value::Int(n) => GraphCell::Number { value: GraphNumber::Whole(*n) },
            Value::Float(n) => GraphCell::Number { value: GraphNumber::Fraction(*n) },
            Value::Text(t) => GraphCell::Text { value: t.to_string() },
            Value::List(l) => GraphCell::List { items: l.items.iter().map(|v| self.cell(v)).collect() },
            Value::Node(h) => {
                let c = self.graph.common(*h);
                let (id, name) = (c.id.clone(), c.name.clone().unwrap_or_default());
                match self.graph.item(*h) {
                    Item::Diagram(_) => GraphCell::View { id, name },
                    _ => GraphCell::Concept { id, name, concept_type: self.graph.kind_name(*h).to_string() },
                }
            }
            Value::InView { concept, view } => GraphCell::InView { concept: self.graph.common(*concept).id.clone(), view: self.graph.common(*view).id.clone() },
            Value::Path(p) => GraphCell::Path {
                nodes: p.nodes.iter().map(|h| self.cell(&Value::Node(*h))).collect(),
                relationships: p.edges.iter().map(|e| self.cell(&(*e).into())).collect(),
            },
        }
    }
}

/// Smallest and largest number of relationships of a step.
fn lengths(step: &StepVar) -> (usize, usize) {
    step.repeat.map_or((1, 1), |r| (r.min as usize, r.max.map_or(usize::MAX, |max| max as usize)))
}

fn new_states<'a>(folds: &[Aggregate]) -> Vec<State<'a>> {
    folds.iter().map(|_| State { whole: Some(0), ..Default::default() }).collect()
}

impl<'a> State<'a> {
    fn result(self, fold: Fold) -> Value<'a> {
        match fold {
            Fold::Count => Value::Int(self.count as i64),
            Fold::Collect => Value::list(self.items),
            Fold::Min | Fold::Max => self.best.unwrap_or(Value::Null),
            Fold::Sum => self.whole.map_or_else(|| Value::float(self.sum), Value::Int),
            Fold::Avg if self.count == 0 => Value::Null,
            Fold::Avg => Value::float(self.sum / self.count as f64),
        }
    }
}

fn too_large() -> Fault {
    Fault::new(Code::Limit, "The query makes a list or text that is too large.")
}

/// Shared lists cost little to make and much to go through: so the size is limited where they are
/// made.
fn checked(v: Value) -> Res<Value> {
    match &v {
        Value::List(l) if v.weight() > MAX_WEIGHT || l.depth > MAX_LISTS => Err(too_large()),
        _ => Ok(v),
    }
}

fn whole<'a>(n: f64) -> Value<'a> {
    if n.abs() < i64::MAX as f64 {
        Value::Int(n as i64)
    } else {
        Value::Null
    }
}

/// Rust also reads "inf" and "nan".
fn looks_like_a_number(t: &str) -> bool {
    t.bytes().any(|b| b.is_ascii_digit())
}

fn as_float(v: &Value) -> Option<f64> {
    match v {
        Value::Int(n) => Some(*n as f64),
        Value::Float(n) => Some(*n),
        _ => None,
    }
}

fn as_text<'a>(v: &Value<'a>) -> Option<Text<'a>> {
    match v {
        Value::Text(t) => Some(t.clone()),
        Value::Int(n) => Some(Text::Made(n.to_string().into())),
        Value::Float(n) => Some(Text::Made(format!("{n:?}").into())),
        Value::Bool(b) => Some(Text::Made(b.to_string().into())),
        _ => None,
    }
}
