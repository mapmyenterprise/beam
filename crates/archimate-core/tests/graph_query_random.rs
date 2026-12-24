//! Graph queries (backlog 23) against a matcher that is too simple to be wrong: nested loops over all
//! nodes and relationships of the model, in the order of the pattern as written. On randomly edited
//! models both have to give the same rows in the same order, whatever order of steps the query was
//! run in. And the same question asked in another way has to give the same rows.

mod common;

use std::fmt::Write;

use archimate_core::edit::Editor;
use archimate_core::graph_query::{run_indexed, GraphCell, GraphQueryOptions};
use archimate_core::{from_archimate_xml, DiagramObject, Item, Model};
use common::{pools, step, Rng, FIXTURES};

struct Node {
    id: String,
    kind: String,
    name: String,
}

#[derive(Clone)]
struct Edge {
    /// As the result shows it.
    id: String,
    kind: String,
    source: usize,
    target: usize,
}

/// The model as two lists, from a walk over it.
struct Lists {
    nodes: Vec<Node>,
    /// Relationships in model order, then `IN_VIEW`.
    edges: Vec<Edge>,
}

fn shown(list: &[DiagramObject], out: &mut Vec<String>) {
    for o in list {
        out.extend(o.archimate_element.clone());
        out.extend(o.source_connections.iter().filter_map(|c| c.archimate_relationship.clone()));
        shown(&o.children, out);
    }
}

fn lists(m: &Model) -> Lists {
    let items: Vec<&Item> = m.all_folders().into_iter().flat_map(|f| &f.items).collect();
    let mut nodes = Vec::new();
    for item in &items {
        let (c, kind) = match item {
            Item::Element(e) => (&e.common, e.kind.as_str()),
            Item::Relationship(r) => (&r.common, r.kind.as_str()),
            Item::Diagram(d) => (&d.common, "View"),
            Item::Other(_) => continue,
        };
        nodes.push(Node { id: c.id.clone(), kind: kind.into(), name: c.name.clone().unwrap_or_default() });
    }
    let at = |id: &str| nodes.iter().position(|n| n.id == id);
    let mut edges = Vec::new();
    for item in &items {
        if let Item::Relationship(r) = item {
            if let (Some(source), Some(target)) = (at(&r.source), at(&r.target)) {
                edges.push(Edge { id: r.common.id.clone(), kind: r.kind.clone(), source, target });
            }
        }
    }
    let mut memberships = Vec::new();
    for item in &items {
        if let Item::Diagram(d) = item {
            let mut ids = Vec::new();
            shown(&d.children, &mut ids);
            memberships.extend(ids.iter().filter_map(|id| Some((at(id)?, at(&d.common.id)?))));
        }
    }
    memberships.sort();
    memberships.dedup();
    edges.extend(memberships.into_iter().map(|(source, target)| Edge {
        id: format!("{}@{}", nodes[source].id, nodes[target].id),
        kind: "IN_VIEW".into(),
        source,
        target,
    }));
    Lists { nodes, edges }
}

#[derive(Clone, Debug)]
struct NodeP {
    name: String,
    label: Option<&'static str>,
}

#[derive(Clone, Debug)]
struct StepP {
    name: String,
    types: Vec<&'static str>,
    /// `>`, `<` or `-`
    direction: char,
    repeat: Option<(usize, usize)>,
}

#[derive(Clone, Debug)]
struct PathP {
    nodes: Vec<NodeP>,
    steps: Vec<StepP>,
}

#[derive(Clone, Debug)]
enum Condition {
    /// The node has this name; `true` = written into the node.
    Name(String, String, bool),
    Id(String, String),
    SameName(String, String),
    /// Nothing starts or ends at the node.
    Alone(String),
}

#[derive(Clone, Debug)]
struct Pattern {
    paths: Vec<PathP>,
    conditions: Vec<Condition>,
}

const LABELS: [&str; 10] = [
    "Element",
    "Relationship",
    "View",
    "BusinessActor",
    "BusinessLayer",
    "ApplicationComponent",
    "Junction",
    "AssociationRelationship",
    "Node",
    "BusinessRole|TechnologyLayer",
];
const TYPES: [&str; 6] = ["Association", "AssignmentRelationship", "Triggering", "Access", "IN_VIEW", "Relationship"];

fn random_pattern(l: &Lists, rng: &mut Rng) -> Pattern {
    let mut names = vec!["a", "b", "c", "d", "e", "f"].into_iter();
    let mut known: Vec<String> = Vec::new();
    let mut steps = 0;
    let mut paths = Vec::new();
    for _ in 0..1 + rng.below(2) {
        let mut path = PathP { nodes: Vec::new(), steps: Vec::new() };
        let length = if paths.is_empty() { rng.below(4) } else { rng.below(3) };
        for i in 0..=length {
            if i > 0 {
                let repeat = if rng.below(4) == 0 {
                    let min = rng.below(3);
                    Some((min, min + rng.below(3 - min.min(2)) + usize::from(min == 0)))
                } else {
                    None
                };
                let types = (0..rng.below(6).saturating_sub(2)).map(|_| TYPES[rng.below(TYPES.len())]).collect();
                path.steps.push(StepP { name: format!("r{steps}"), types, direction: ['>', '<', '-'][rng.below(3)], repeat });
                steps += 1;
            }
            // A second path mostly hangs on the first, else the result is a product.
            let again = !known.is_empty() && (rng.below(6) == 0 || (i == 0 && !paths.is_empty() && rng.below(4) > 0));
            let name = if again { known[rng.below(known.len())].clone() } else { names.next().unwrap_or("a").to_string() };
            known.push(name.clone());
            path.nodes.push(NodeP { name, label: (rng.below(5) == 0).then(|| LABELS[rng.below(LABELS.len())]) });
        }
        paths.push(path);
    }
    // A single relationship written as a node too.
    if rng.below(5) == 0 {
        let single = paths.iter().flat_map(|p| &p.steps).find(|s| s.repeat.is_none() && !s.types.contains(&"IN_VIEW")).map(|s| s.name.clone());
        if let Some(name) = single {
            let to = NodeP { name: "x".into(), label: None };
            let step = StepP { name: "rx".into(), types: Vec::new(), direction: '-', repeat: None };
            paths.push(PathP { nodes: vec![NodeP { name, label: None }, to], steps: vec![step] });
        }
    }
    let mut conditions = Vec::new();
    for _ in 0..rng.below(5).saturating_sub(2) {
        let of = known[rng.below(known.len())].clone();
        let node = &l.nodes[rng.below(l.nodes.len())];
        conditions.push(match rng.below(5) {
            0 => Condition::Name(of, node.name.clone(), false),
            1 => Condition::Name(of, node.name.clone(), true),
            2 => Condition::Id(of, node.id.clone()),
            3 => Condition::SameName(of, known[rng.below(known.len())].clone()),
            _ => Condition::Alone(of),
        });
    }
    Pattern { paths, conditions }
}

fn text(p: &Pattern) -> String {
    let mut out = String::new();
    let mut written = Vec::new();
    for (i, path) in p.paths.iter().enumerate() {
        out.push_str(if i == 0 { "MATCH " } else { ", " });
        for (i, node) in path.nodes.iter().enumerate() {
            if let Some(step) = i.checked_sub(1).map(|i| &path.steps[i]) {
                let types = if step.types.is_empty() { String::new() } else { format!(":{}", step.types.join("|")) };
                let repeat = step.repeat.map_or(String::new(), |(min, max)| format!("*{min}..{max}"));
                let (left, right) = (if step.direction == '<' { "<-" } else { "-" }, if step.direction == '>' { "->" } else { "-" });
                write!(out, "{left}[{}{types}{repeat}]{right}", step.name).unwrap();
            }
            write!(out, "({}{}", node.name, node.label.map_or(String::new(), |l| format!(":{l}"))).unwrap();
            if !written.contains(&node.name) {
                written.push(node.name.clone());
                let maps: Vec<String> = p
                    .conditions
                    .iter()
                    .filter_map(|c| match c {
                        Condition::Name(of, name, true) if *of == node.name => Some(format!("name: {name:?}")),
                        _ => None,
                    })
                    .collect();
                if !maps.is_empty() {
                    write!(out, " {{{}}}", maps.join(", ")).unwrap();
                }
            }
            out.push(')');
        }
    }
    let conditions: Vec<String> = p
        .conditions
        .iter()
        .filter_map(|c| match c {
            Condition::Name(_, _, true) => None,
            Condition::Name(of, name, false) => Some(format!("{of}.name = {name:?}")),
            Condition::Id(of, id) => Some(format!("{id:?} = {of}.id")),
            Condition::SameName(a, b) => Some(format!("{a}.name = {b}.name")),
            Condition::Alone(of) => Some(format!("NOT ({of})--()")),
        })
        .collect();
    if !conditions.is_empty() {
        write!(out, " WHERE {}", conditions.join(" AND ")).unwrap();
    }
    out
}

/// What is bound so far: nodes and relationships by name. A relationship written as a node is in
/// both.
#[derive(Clone, Default)]
struct Found {
    nodes: Vec<(String, usize)>,
    edges: Vec<(String, Vec<usize>)>,
    used: Vec<usize>,
}

struct Naive<'l> {
    l: &'l Lists,
    p: &'l Pattern,
    out: Vec<Found>,
}

fn has_label(kind: &str, label: Option<&str>) -> bool {
    let is_relationship = kind.ends_with("Relationship");
    label.is_none_or(|label| {
        label.split('|').any(|l| match l {
            "Element" => !is_relationship && kind != "View",
            "Relationship" => is_relationship,
            "BusinessLayer" => kind.starts_with("Business"),
            "TechnologyLayer" => kind == "Node" || kind == "SystemSoftware",
            l => kind == l,
        })
    })
}

impl Naive<'_> {
    fn named(&self, f: &Found, name: &str) -> Option<usize> {
        let node = f.nodes.iter().find(|(n, _)| n == name).map(|(_, at)| *at);
        node.or_else(|| {
            let (_, edges) = f.edges.iter().find(|(n, _)| n == name)?;
            self.l.nodes.iter().position(|n| n.id == self.l.edges[edges[0]].id)
        })
    }

    fn bind(&self, f: &Found, node: &NodeP, at: usize) -> Option<Found> {
        let mut f = f.clone();
        match self.named(&f, &node.name) {
            Some(there) if there != at => return None,
            Some(_) => {}
            None => f.nodes.push((node.name.clone(), at)),
        }
        has_label(&self.l.nodes[at].kind, node.label).then_some(f)
    }

    fn path(&mut self, path: usize, f: Found) {
        let Some(p) = self.p.paths.get(path) else {
            if self.p.conditions.iter().all(|c| self.holds(c, &f)) {
                self.out.push(f);
            }
            return;
        };
        for at in 0..self.l.nodes.len() {
            if let Some(f) = self.bind(&f, &p.nodes[0], at) {
                self.step(path, 0, at, f);
            }
        }
    }

    /// Edges from `from` that a step can take, with the other end, in order.
    fn ways(&self, step: &StepP, from: usize, used: &[usize]) -> Vec<(usize, usize)> {
        let fits = |kind: &str| {
            let of = |t: &&str| *t == kind || (kind != "IN_VIEW" && (*t == "Relationship" || format!("{t}Relationship") == kind));
            if step.types.is_empty() {
                kind != "IN_VIEW"
            } else {
                step.types.iter().any(of)
            }
        };
        let mut out = Vec::new();
        for (i, e) in self.l.edges.iter().enumerate() {
            if !fits(&e.kind) || used.contains(&i) {
                continue;
            }
            if e.source == from && step.direction != '<' {
                out.push((i, e.target));
            } else if e.target == from && step.direction != '>' {
                out.push((i, e.source));
            }
        }
        out
    }

    fn step(&mut self, path: usize, at: usize, from: usize, f: Found) {
        let p = &self.p.paths[path];
        let Some(step) = p.steps.get(at) else { return self.path(path + 1, f) };
        let (min, max) = step.repeat.unwrap_or((1, 1));
        self.go_on(path, at, (min, max), from, Vec::new(), f);
    }

    fn go_on(&mut self, path: usize, at: usize, (min, max): (usize, usize), here: usize, edges: Vec<usize>, f: Found) {
        let (p, step) = (&self.p.paths[path], &self.p.paths[path].steps[at]);
        if edges.len() >= min {
            let mut f = f.clone();
            f.edges.push((step.name.clone(), edges.clone()));
            if let Some(f) = self.bind(&f, &p.nodes[at + 1], here) {
                self.step(path, at + 1, here, f);
            }
        }
        if edges.len() < max {
            for (edge, other) in self.ways(step, here, &f.used) {
                let mut f = f.clone();
                f.used.push(edge);
                self.go_on(path, at, (min, max), other, [&edges[..], &[edge]].concat(), f);
            }
        }
    }

    fn holds(&self, c: &Condition, f: &Found) -> bool {
        let node = |name: &str| &self.l.nodes[self.named(f, name).unwrap()];
        match c {
            // An empty name is no name, and that is equal to nothing.
            Condition::Name(of, name, _) => !name.is_empty() && node(of).name == *name,
            Condition::Id(of, id) => node(of).id == *id,
            Condition::SameName(a, b) => !node(a).name.is_empty() && node(a).name == node(b).name,
            Condition::Alone(of) => {
                let at = self.named(f, of).unwrap();
                !self.l.edges.iter().any(|e| e.kind != "IN_VIEW" && (e.source == at || e.target == at))
            }
        }
    }
}

fn naive(l: &Lists, p: &Pattern) -> Vec<Found> {
    let mut n = Naive { l, p, out: Vec::new() };
    n.path(0, Found::default());
    n.out
}

/// The variables of a pattern: nodes, then relationships, each once.
fn variables(p: &Pattern) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in p.paths.iter().flat_map(|p| p.nodes.iter().map(|n| &n.name)).chain(p.paths.iter().flat_map(|p| p.steps.iter().map(|s| &s.name))) {
        if !out.contains(name) {
            out.push(name.clone());
        }
    }
    out
}

fn show(cell: &GraphCell) -> String {
    match cell {
        GraphCell::Concept { id, .. } | GraphCell::View { id, .. } => id.clone(),
        GraphCell::InView { concept, view } => format!("{concept}@{view}"),
        GraphCell::List { items } => format!("[{}]", items.iter().map(show).collect::<Vec<_>>().join(" ")),
        GraphCell::Null => "null".into(),
        GraphCell::Number { value } => format!("{value:?}"),
        other => panic!("{other:?}"),
    }
}

fn expected(l: &Lists, p: &Pattern, found: &[Found]) -> Vec<Vec<String>> {
    let variables = variables(p);
    let row = |f: &Found| {
        let value = |name: &String| {
            let repeated = p.paths.iter().flat_map(|p| &p.steps).any(|s| s.name == *name && s.repeat.is_some());
            let edges = f.edges.iter().find(|(n, _)| n == name).map(|(_, e)| e.iter().map(|e| l.edges[*e].id.clone()).collect::<Vec<_>>().join(" "));
            match edges {
                Some(edges) if repeated => format!("[{edges}]"),
                Some(edge) => edge,
                None => l.nodes[f.nodes.iter().find(|(n, _)| n == name).unwrap().1].id.clone(),
            }
        };
        variables.iter().map(value).collect()
    };
    found.iter().map(row).collect()
}

fn ask(ed: &Editor, query: &str) -> Vec<Vec<String>> {
    let options = GraphQueryOptions { max_rows: usize::MAX, ..Default::default() };
    let result = run_indexed(ed.indexed(), query, &options).unwrap_or_else(|e| panic!("{query}\n{e:?}"));
    result.rows.iter().map(|row| row.iter().map(show).collect()).collect()
}

fn random_model(xml: &str, seed: u64) -> (Editor, Rng) {
    let mut ed = Editor::new(from_archimate_xml(xml).unwrap(), seed);
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    for _ in 0..40 {
        step(&mut ed, &mut rng);
    }
    // More of what is rare: loops, parallel relationships, relationships at relationships.
    for _ in 0..6 {
        let p = pools(ed.model());
        let from = rng.pick(&p.elements);
        let to = match rng.below(3) {
            0 => from.clone(),
            1 => rng.pick(&p.relationships),
            _ => rng.pick(&p.elements),
        };
        for _ in 0..1 + rng.below(2) {
            let _ = ed.create_relationship("AssociationRelationship", "", &from, &to, None);
        }
    }
    (ed, rng)
}

#[test]
fn patterns_find_what_nested_loops_find_in_the_same_order() {
    let (mut queries, mut with_rows, mut rows, mut loops) = (0, 0, 0, 0);
    for (f, xml) in FIXTURES.iter().enumerate() {
        for seed in 1..=12u64 {
            let (ed, mut rng) = random_model(xml, seed * 31 + f as u64);
            let l = lists(ed.model());
            loops += l.edges.iter().filter(|e| e.source == e.target).count();
            for _ in 0..60 {
                let p = random_pattern(&l, &mut rng);
                let expected = expected(&l, &p, &naive(&l, &p));
                if expected.len() > 60_000 {
                    continue; // a product of everything; the budgets are tested elsewhere
                }
                let pattern = text(&p);
                let query = format!("{pattern} RETURN {}", variables(&p).join(", "));
                let found = ask(&ed, &query);
                assert!(found == expected, "fixture {f}, seed {seed}: {query}\n{} rows, expected {}", found.len(), expected.len());
                assert_eq!(ask(&ed, &format!("{pattern} RETURN count(*)")), [[format!("Whole({})", expected.len())]], "{query}");
                let first = ask(&ed, &format!("{query} SKIP 2 LIMIT 3"));
                assert_eq!(first, expected.iter().skip(2).take(3).cloned().collect::<Vec<_>>(), "{query}");
                queries += 1;
                with_rows += usize::from(!expected.is_empty());
                rows += expected.len();
            }
        }
    }
    println!("{queries} queries, {with_rows} with rows, {rows} rows, {loops} loops");
    assert!(with_rows * 4 > queries && loops > 5, "the test no longer tests much");
}

#[test]
fn the_same_question_in_other_words_finds_the_same() {
    for (f, xml) in FIXTURES.iter().enumerate() {
        for seed in 1..=8u64 {
            let (ed, mut rng) = random_model(xml, seed * 57 + f as u64);
            let l = lists(ed.model());
            for _ in 0..40 {
                let p = random_pattern(&l, &mut rng);
                if naive(&l, &p).len() > 20_000 {
                    continue;
                }
                let columns = variables(&p).join(", ");
                let sorted = |p: &Pattern| {
                    let mut rows = ask(&ed, &format!("{} RETURN {columns}", text(p)));
                    rows.sort();
                    rows
                };
                // Read from right to left, and the paths in the other order.
                let mut turned = p.clone();
                turned.paths.reverse();
                for path in &mut turned.paths {
                    path.nodes.reverse();
                    path.steps.reverse();
                    for s in &mut path.steps {
                        s.direction = match s.direction {
                            '<' => '>',
                            '>' => '<',
                            d => d,
                        };
                    }
                }
                // A list of relationships follows the pattern: turned, it is the other way round.
                let has_lists = p.paths.iter().flat_map(|p| &p.steps).any(|s| s.repeat.is_some());
                let written_as_node = p.paths.iter().any(|p| p.nodes[0].name.starts_with('r'));
                if !has_lists && !written_as_node {
                    assert_eq!(sorted(&p), sorted(&turned), "{} / {}", text(&p), text(&turned));
                }
                // Conditions in the node or after the pattern.
                let mut moved = p.clone();
                for c in &mut moved.conditions {
                    if let Condition::Name(_, _, inline) = c {
                        *inline = !*inline;
                    }
                }
                let rows = |p: &Pattern| ask(&ed, &format!("{} RETURN {columns}", text(p)));
                assert_eq!(rows(&p), rows(&moved), "{} / {}", text(&p), text(&moved));
            }
        }
    }
}

#[test]
fn shortest_paths_are_the_shortest_of_all() {
    let mut found = 0;
    for (f, xml) in FIXTURES.iter().enumerate() {
        for seed in 1..=10u64 {
            let (ed, mut rng) = random_model(xml, seed * 91 + f as u64);
            let l = lists(ed.model());
            for _ in 0..12 {
                let label = |rng: &mut Rng| (rng.below(3) > 0).then(|| LABELS[rng.below(LABELS.len())]);
                let types: Vec<&str> = (0..rng.below(3)).map(|_| TYPES[rng.below(TYPES.len())]).collect();
                let min = rng.below(2);
                let step = StepP { name: "r".into(), types, direction: ['>', '<', '-'][rng.below(3)], repeat: Some((min, 3)) };
                let nodes = vec![NodeP { name: "a".into(), label: label(&mut rng) }, NodeP { name: "b".into(), label: label(&mut rng) }];
                let p = Pattern { paths: vec![PathP { nodes, steps: vec![step] }], conditions: Vec::new() };
                // From a node to itself only the path without relationships counts.
                let all = expected(&l, &p, &naive(&l, &p));
                let length = |row: &Vec<String>| if row[2] == "[]" { 0 } else { 1 + row[2].matches(' ').count() };
                let all: Vec<Vec<String>> = all.into_iter().filter(|row| row[0] != row[1] || length(row) == 0).collect();
                let least = |row: &Vec<String>| all.iter().filter(|r| r[..2] == row[..2]).map(length).min() == Some(length(row));
                let shortest: Vec<Vec<String>> = all.iter().filter(|row| least(row)).cloned().collect();
                let first = |i: usize| !shortest[..i].iter().any(|r| r[..2] == shortest[i][..2]);
                let any: Vec<Vec<String>> = (0..shortest.len()).filter(|i| first(*i)).map(|i| shortest[i].clone()).collect();
                let pattern = text(&p);
                let pattern = pattern.strip_prefix("MATCH ").unwrap();
                for (function, words, expected) in [("shortestPath", "ANY SHORTEST", &any), ("allShortestPaths", "ALL SHORTEST", &shortest)] {
                    assert_eq!(&ask(&ed, &format!("MATCH {function}({pattern}) RETURN a, b, r")), expected, "{pattern}");
                    assert_eq!(&ask(&ed, &format!("MATCH {words} {pattern} RETURN a, b, r")), expected, "{pattern}");
                    // Both ends known, one row after the other.
                    let from = |n: usize| p.paths[0].nodes[n].label.map_or(String::new(), |l| format!(":{l}"));
                    let bound = format!("MATCH (a{}), (b{}) MATCH {function}({pattern}) RETURN a, b, r", from(0), from(1));
                    assert_eq!(&ask(&ed, &bound), &{
                        let mut rows = expected.clone();
                        let at = |id: &String| l.nodes.iter().position(|n| n.id == *id);
                        rows.sort_by_key(|r| (at(&r[0]), at(&r[1]))); // stable: paths keep their order
                        rows
                    });
                }
                found += shortest.len();
            }
        }
    }
    assert!(found > 1000, "{found}");
}

#[test]
fn optional_match_and_exists_agree_with_the_pattern() {
    for (f, xml) in FIXTURES.iter().enumerate() {
        for seed in 1..=10u64 {
            let (ed, mut rng) = random_model(xml, seed * 17 + f as u64);
            for _ in 0..10 {
                let (from, to) = (LABELS[rng.below(LABELS.len())], LABELS[rng.below(LABELS.len())]);
                let types = TYPES[rng.below(TYPES.len())];
                let step = format!("(a)-[:{types}]-(b:{to})");
                let all = ask(&ed, &format!("MATCH (a:{from}) RETURN a"));
                let pairs = ask(&ed, &format!("MATCH (a:{from}), {step} RETURN a, b"));
                let mut expected = Vec::new();
                for a in &all {
                    let mine: Vec<&Vec<String>> = pairs.iter().filter(|p| p[0] == a[0]).collect();
                    expected.extend(mine.iter().map(|p| p.to_vec()));
                    if mine.is_empty() {
                        expected.push(vec![a[0].clone(), "null".into()]);
                    }
                }
                assert_eq!(ask(&ed, &format!("MATCH (a:{from}) OPTIONAL MATCH {step} RETURN a, b")), expected, "{from} {types} {to}");
                let with: Vec<&Vec<String>> = all.iter().filter(|a| pairs.iter().any(|p| p[0] == a[0])).collect();
                let exists = [
                    format!("(a)-[:{types}]-(:{to})"),
                    format!("EXISTS {{ {step} }}"),
                    format!("EXISTS {{ MATCH (a)-[:{types}]-(b) WHERE b:{}", to.replace('|', " OR b:")) + " }",
                ];
                for condition in &exists {
                    let found = ask(&ed, &format!("MATCH (a:{from}) WHERE {condition} RETURN a"));
                    assert_eq!(found.iter().collect::<Vec<_>>(), with, "{condition}");
                    let others = ask(&ed, &format!("MATCH (a:{from}) WHERE NOT {condition} RETURN a"));
                    assert_eq!(others.len() + with.len(), all.len(), "{condition}");
                }
            }
        }
    }
}
