//! Scale benchmark (backlog 80, first part; budgets in docs/requirements/non-functional.md).
//!
//! Builds the "large model" one command at a time through the editor, as imports, scripts, the
//! API and MCP will: 50,000 elements, 50,000 relationships, 500 views with 30,000 diagram objects
//! and their connections. Then edits, deletes with cascade, undo, redo, questions to the graph index
//! (neighbours, Visualiser, search, validator), save, load and validation.
//! Then graph queries over up to 3 hops.
//! Prints each phase and checks PERF-1 (a command < 1 ms on average and at the 99th percentile),
//! PERF-2 (50k + 50k created in < 2 s) and PERF-5 (a query < 500 ms; the budget is for the browser). Exits with 1 if a budget is missed.
//! `BEAM_BUDGET_FACTOR` scales the budgets for slower machines (CI uses 3 on shared runners).
//!
//! ```sh
//! cargo run --release --example scale            # the large model
//! cargo run --release --example scale -- 5000    # another size (elements = relationships)
//! ```

use std::time::{Duration, Instant};

use archimate_core::analysis::{neighbourhood_indexed, Direction, NeighbourQuery};
use archimate_core::archive;
use archimate_core::compare::compare;
use archimate_core::csv::{export_csv, CsvOptions};
use archimate_core::csv_import::{import_csv, CsvFiles};
use archimate_core::edit::{empty_model, Command, Editor, IdGen};
use archimate_core::graph_query::{run_indexed, GraphQueryOptions};
use archimate_core::import_review::{ImportSelection, ImportSource, ReviewOptions};
use archimate_core::importer::{import_model, ImportOptions};
use archimate_core::merge3::{merge, MergeDecisions};
use archimate_core::query::{search_indexed, SearchQuery};
use archimate_core::sync::{Authority, ServerMsg, SyncClient};
use archimate_core::validator::validate_indexed;
use archimate_core::visualiser::{visualise_indexed, VisualQuery};
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, Item, Model, Property, Relationship};

const ELEMENT_TYPES: [&str; 6] = ["BusinessActor", "BusinessProcess", "ApplicationComponent", "ApplicationService", "Node", "Requirement"];
const PER_VIEW: usize = 60;

/// Graph queries (23) for PERF-5; the same as in web/bench/wasm.mjs.
const QUERIES: [(&str, &str); 8] = [
    ("query: 3 hops from a name", r#"MATCH (a {name: "Element 25"})-[*1..3]-(b) RETURN DISTINCT b"#),
    ("query: 3 hops, two types", "MATCH (a:BusinessActor)-[*1..3]->(b:Requirement) RETURN a, b"),
    ("query: 3 hops, all paths counted", "MATCH (a:Element)-[*1..3]-(b) RETURN count(*)"),
    ("query: 3 steps, sorted", "MATCH (a)-->(b)-->(c)-->(d:Node) RETURN a.name, d.name ORDER BY d.name, a.name LIMIT 100"),
    ("query: most neighbours", "MATCH (a:ApplicationComponent)-[]-(b) RETURN a, count(b) AS n ORDER BY n DESC LIMIT 20"),
    ("query: nothing of a kind next to it", "MATCH (a:Node) WHERE NOT (a)--(:Requirement) RETURN count(a)"),
    ("query: elements per view", "MATCH (v:View)<-[:IN_VIEW]-(e:Element) RETURN v, count(e)"),
    ("query: farthest shortest path", r#"MATCH p = shortestPath((a {name: "Element 25"})-[*]-(b)) RETURN count(b), max(length(p))"#),
];

struct Phase {
    name: &'static str,
    count: usize,
    total: Duration,
    /// Durations of the single commands, for the per-command budget (empty for bulk steps).
    each: Vec<Duration>,
}

impl Phase {
    fn percentile(&self, p: f64) -> Duration {
        let mut v = self.each.clone();
        v.sort();
        v.get(((v.len() as f64 - 1.0) * p).round() as usize).copied().unwrap_or_default()
    }
}

fn timed<T>(phases: &mut Vec<Phase>, name: &'static str, count: usize, mut f: impl FnMut(usize) -> T) -> Vec<T> {
    let mut each = Vec::with_capacity(count);
    let mut out = Vec::with_capacity(count);
    let start = Instant::now();
    for i in 0..count {
        let t = Instant::now();
        out.push(f(i));
        each.push(t.elapsed());
    }
    phases.push(Phase { name, count, total: start.elapsed(), each });
    out
}

fn once<T>(phases: &mut Vec<Phase>, name: &'static str, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = f();
    phases.push(Phase { name, count: 1, total: start.elapsed(), each: Vec::new() });
    out
}

/// Imports into the large model (61, 155), as they are and planned for a review: a small file, a CSV
/// table, and a file as large as the model that comes from elsewhere.
fn imports(phases: &mut Vec<Phase>, model: &Model, n: usize) {
    let mut ed = Editor::new(model.clone(), 21);
    let updating = || ReviewOptions { update: true, ..Default::default() };
    let all = ImportSelection::default();

    // A file made from this model: 1,000 elements renamed, 1,000 added with a relationship each.
    let mut small = Editor::new(model.clone(), 22);
    let some: Vec<String> = model.elements().step_by((n / 1000).max(1)).map(|e| e.common.id.clone()).collect();
    for (i, id) in some.iter().enumerate() {
        small.rename(id, &format!("From the file {i}")).unwrap();
        let new = small.create_concept("Node", &format!("Added {i}"), None).unwrap();
        small.create_relationship("AssociationRelationship", "", &new, id, None).unwrap();
    }
    let source = ImportSource::Model(small.model().clone());
    let review = once(phases, "import: plan, copy with 3,000 changes", || ed.review_import(source, updating()).unwrap());
    assert_eq!(review.plan().comparison.changes.len(), 3 * some.len());
    let reject = ImportSelection { reject: some[..10].to_vec(), ..Default::default() };
    once(phases, "import: check a decision", || ed.check_import(&review, &reject).unwrap());
    once(phases, "import: apply 3,000 changes", || ed.apply_import(&review, &all).unwrap());
    drop((review, small));

    let row = |i: usize| {
        format!(
            ",Node,Row {i},,
"
        )
    };
    let table: String = std::iter::once(
        "ID,Type,Name,Documentation,Specialization
"
        .to_string(),
    )
    .chain((0..1000).map(row))
    .collect();
    let source = ImportSource::Csv(CsvFiles { elements: Some(table), ..Default::default() });
    let options = ReviewOptions { by_name: true, similar_names: true, ..Default::default() };
    let review = once(phases, "import: plan 1,000 CSV rows by name", || ed.review_import(source, options).unwrap());
    assert_eq!(review.plan().comparison.changes.len(), 1000);
    drop(review);

    // The whole model from elsewhere: every id is another one, and some names are nearly the same.
    let other =
        from_archimate_xml(&to_archimate_xml(model).replace("\"id-", "\"x-").replace(" id-", " x-").replace("name=\"Element 1", "name=\"Elemant 1")).unwrap();
    let options = ReviewOptions { by_name: true, similar_names: true, ..updating() };
    let source = ImportSource::Model(other.clone());
    let review = once(phases, "import: plan the model by name", || ed.review_import(source, options).unwrap());
    let plan = review.plan();
    println!("import by name: {} matched, {} suggestions, {} conflicts", plan.matches.len(), plan.suggestions.len(), plan.conflicts.len());
    drop(review);

    // Archi's import without a review (155).
    let import = |target: &Model| import_model(target, &other, ImportOptions { update: true, update_all: false }).unwrap().0;
    let doubled = once(phases, "import: a model as large again", || import(model));
    assert_eq!(doubled.elements().count(), 2 * model.elements().count());
    once(phases, "import: the same, into the editor", || ed.import_model(&other, ImportOptions::default()).unwrap());
    let tables = export_csv(model, &CsvOptions::default());
    let files = CsvFiles { elements: Some(tables[0].1.clone()), relations: Some(tables[1].1.clone()), properties: Some(tables[2].1.clone()) };
    let mut ids = IdGen::new(23);
    let empty = empty_model(&mut ids, None);
    once(phases, "import: the model as CSV, empty one", || import_csv(&empty, &files, &mut ids).unwrap());
    once(phases, "import: the model as CSV, same one", || import_csv(model, &files, &mut ids).unwrap());
}

/// Three-way merge (60): the large model with 1,000 changes on each side, some of them conflicts, and as a
/// change of the open model. Then what would show work that grows with the square: one junction with n
/// relationships and one folder in another order, changed on both sides.
fn merges(phases: &mut Vec<Phase>, model: &Model, n: usize) {
    let some: Vec<String> = model.elements().step_by((n / 1000).max(1)).map(|e| e.common.id.clone()).collect();
    let side = |seed: u64, skip: usize| {
        let mut ed = Editor::new(model.clone(), seed);
        for (i, id) in some.iter().enumerate().skip(skip) {
            match i % 5 {
                0 => ed.rename(id, &format!("Side {seed}, {i}")).unwrap(),
                1 => ed.set_documentation(id, &format!("Side {seed}")).unwrap(),
                2 if seed == 32 && i % 20 == 2 => ed.delete_from_model(std::slice::from_ref(id)).unwrap(),
                _ => drop(ed.create_concept("Node", &format!("Added {seed}, {i}"), None).unwrap()),
            }
        }
        ed.model().clone()
    };
    let (ours, theirs) = (side(32, 0), side(34, some.len() / 2));
    let merged = once(phases, "merge: 1,000 and 500 changes", || merge(model, &ours, &theirs, &MergeDecisions::default()).unwrap());
    println!("merge: {} conflicts to decide", merged.open());
    let changes = once(phases, "merge: as a change of ours", || merged.changes(&ours));
    let mut ed = Editor::new(ours.clone(), 35);
    once(phases, "merge: that change applied", || ed.apply_changes("Merge", &ours.common.id, changes).unwrap());
    drop((ed, merged, ours, theirs));

    let mut ed = Editor::new(empty_model(&mut IdGen::new(36), None), 38);
    let junction = ed.create_concept("Junction", "", None).unwrap();
    let ends: Vec<String> = (0..n).map(|i| ed.create_concept("BusinessProcess", &format!("P{i}"), None).unwrap()).collect();
    let base = ed.model().clone();
    let hub = |kind: &str, half: usize| {
        let mut m = base.clone();
        let relationships = m.folders.iter_mut().find(|f| f.kind.as_deref() == Some("relations")).unwrap();
        for (i, end) in ends.iter().enumerate().skip(half * n / 2).take(n / 2) {
            let common = archimate_core::Common { id: format!("r-{kind}-{i}"), ..Default::default() };
            let r = Relationship { common, kind: kind.into(), source: junction.clone(), target: end.clone() };
            relationships.items.push(Item::Relationship(Box::new(r)));
        }
        for f in m.folders.iter_mut().filter(|f| !f.items.is_empty()) {
            if half == 0 {
                f.items.reverse();
            } else {
                f.items.rotate_left(1);
            }
        }
        m
    };
    let (ours, theirs) = (hub("FlowRelationship", 0), hub("TriggeringRelationship", 1));
    let merged = once(phases, "merge: a junction and an order, both sides", || merge(&base, &ours, &theirs, &MergeDecisions::default()).unwrap());
    println!("merge: one junction with {n} relationships of two types: {} conflict to decide, {} left", merged.open(), merged.model.relationships().count());
}

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(50_000);
    let views = (n * 30 / 50 / PER_VIEW).max(1); // 30,000 objects at n = 50,000
    let factor: f64 = std::env::var("BEAM_BUDGET_FACTOR").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let mut phases = Vec::new();
    let mut ids = IdGen::new(7);
    let mut ed = Editor::new(empty_model(&mut ids, Some("Scale benchmark")), 11);

    let elements =
        timed(&mut phases, "create element", n, |i| ed.create_concept(ELEMENT_TYPES[i % ELEMENT_TYPES.len()], &format!("Element {i}"), None).unwrap());
    // Even relationships link neighbours (shown together on a view), odd ones jump across the model.
    let target = |i: usize| if i.is_multiple_of(2) { (i + 1) % n } else { (i * 7919 + 13) % n };
    let relationships = timed(&mut phases, "create relationship", n, |i| {
        ed.create_relationship("AssociationRelationship", "", &elements[i], &elements[target(i)], None).unwrap()
    });
    let view_ids = timed(&mut phases, "create view", views, |v| ed.create_view(&format!("View {v}"), None).unwrap());
    let objects = timed(&mut phases, "add element to view", views * PER_VIEW, |k| {
        let (v, j) = (k / PER_VIEW, k % PER_VIEW);
        let b = Bounds { x: 20 + (j as i32 % 10) * 150, y: 20 + (j as i32 / 10) * 90, width: -1, height: -1 };
        ed.add_element_to_view(&view_ids[v], &elements[k % n], b).unwrap()
    });
    let pairs: Vec<(usize, usize)> =
        (0..objects.len()).filter(|k| (k % n).is_multiple_of(2) && k % PER_VIEW < PER_VIEW - 1 && k % n + 1 < n).map(|k| (k, k + 1)).collect();
    timed(&mut phases, "add relationship to view", pairs.len(), |p| {
        let (a, b) = pairs[p];
        ed.add_relationship_to_view(&relationships[a % n], &objects[a], &objects[b]).unwrap()
    });

    timed(&mut phases, "rename", 1000, |i| ed.rename(&elements[(i * 37) % n], &format!("Renamed {i}")).unwrap());
    timed(&mut phases, "set properties", 1000, |i| {
        ed.set_properties(&elements[(i * 53) % n], vec![Property { key: Some("owner".into()), value: Some(format!("team {i}")) }]).unwrap()
    });
    timed(&mut phases, "move figure", 1000, |i| {
        ed.set_bounds(&[(objects[(i * 29) % objects.len()].clone(), Bounds { x: 5, y: 5, width: 120, height: 55 })]).unwrap()
    });
    timed(&mut phases, "delete element (cascade)", 100, |i| ed.delete_from_model(&[elements[(i * 499) % n].clone()]).unwrap());
    timed(&mut phases, "undo", 100, |_| ed.undo().unwrap());
    timed(&mut phases, "redo", 100, |_| ed.redo().unwrap());

    // Live collaboration (19.1, 19.6): one message on the large model, no model copies.
    let mut server = Authority::new(ed.model().clone(), 0, 1);
    let mut client = Editor::new(ed.model().clone(), 2);
    let mut sync = SyncClient::new(&mut client, 3, Some(0));
    sync.join("large");
    sync.receive(&mut client, server.join(Some(0), None));
    let rename = |id: &str, name: String| Command::Rename { id: id.to_string(), name };
    // Elements the delete phase above left alone, and figures showing them.
    let deleted: std::collections::HashSet<usize> = (0..100).map(|i| (i * 499) % n).collect();
    let next_live = |mut k: usize, len: usize| {
        while deleted.contains(&(k % len % n)) {
            k += 1;
        }
        k % len
    };
    let live = |k: usize| &elements[next_live(k, n)];
    let live_figure = |k: usize| &objects[next_live(k, objects.len())];
    timed(&mut phases, "sync: someone else's change", 1000, |i| {
        let a = server.submit("bob", &format!("tx-b{i}"), rename(live(i * 41), format!("Bob {i}"))).unwrap();
        sync.receive(&mut client, ServerMsg::Applied { applied: a })
    });
    // Rounds as in real use: three own edits pending, someone else's change arrives (rebase),
    // then the three acks.
    let (mut rebase, mut ack) = (Vec::new(), Vec::new());
    for i in 0..300 {
        client.rename(live(i * 43), &format!("Anna {i}")).unwrap();
        client.set_properties(live(i * 47), vec![Property { key: Some("by".into()), value: Some(format!("anna {i}")) }]).unwrap();
        client.set_bounds(&[(live_figure(i * 31).clone(), Bounds { x: 9, y: 9, width: 120, height: 55 })]).unwrap();
        let mine = sync.flush(&mut client).send;
        let a = server.submit("bob", &format!("tx-c{i}"), rename(live(i * 59), format!("Bob {i}"))).unwrap();
        let t = Instant::now();
        sync.receive(&mut client, ServerMsg::Applied { applied: a });
        rebase.push(t.elapsed());
        for m in &mine {
            let reply = server.handle("anna", &serde_json::from_str(m).unwrap()).unwrap().reply();
            let t = Instant::now();
            sync.receive(&mut client, reply);
            ack.push(t.elapsed());
        }
    }
    phases.push(Phase { name: "sync: rebase of 3 pending", count: rebase.len(), total: rebase.iter().sum(), each: rebase });
    phases.push(Phase { name: "sync: ack as predicted", count: ack.len(), total: ack.iter().sum(), each: ack });
    assert_eq!((sync.state().pending, sync.replaced_acks(), client.version()), (0, 0, server.version()));
    let mut undo = Vec::new();
    for i in 0..100 {
        client.delete_from_model(&[live(i * 997 + 250).clone()]).unwrap();
        sync.flush(&mut client);
        let t = Instant::now();
        sync.undo(&mut client).unwrap();
        undo.push(t.elapsed());
    }
    phases.push(Phase { name: "sync: own undo of a delete", count: undo.len(), total: undo.iter().sum(), each: undo });

    // A script run: the model comes back from XML with one change and is committed as its diff.
    let mut changed = ed.model().clone();
    changed.common.name = Some("After a script".into());
    once(&mut phases, "replace with a changed copy (diff)", || ed.replace_with("Script", changed));
    let issues = once(&mut phases, "validate (rules, whole model)", || archimate_core::rules::validate_with(&ed.rules()).len());
    assert_eq!(issues, 0);

    // The graph index (84): what the analysis, the Visualiser, the search and the validator ask.
    let at = ed.indexed();
    let start = vec![elements[next_live(n / 2, n)].clone()];
    let near = NeighbourQuery { start: start.clone(), depth: 3, direction: Direction::Both, ..Default::default() };
    once(&mut phases, "neighbourhood, 3 hops", || neighbourhood_indexed(at, &near));
    once(&mut phases, "visualiser, 3 hops", || visualise_indexed(at, &VisualQuery { start, depth: 3, ..Default::default() }));
    once(&mut phases, "visualiser, whole model counted", || visualise_indexed(at, &VisualQuery { max_nodes: 1, ..Default::default() }));
    let in_layer = SearchQuery { text: "Element 1".into(), in_name: true, scope: "motivation".into(), ..Default::default() };
    once(&mut phases, "search in one layer", || search_indexed(at, &in_layer));
    once(&mut phases, "validator (all checks)", || validate_indexed(at));

    let mut slowest = (Duration::ZERO, "");
    for (name, query) in QUERIES {
        let result = once(&mut phases, name, || run_indexed(at, query, &GraphQueryOptions::default()).unwrap());
        assert!(!result.rows.is_empty(), "{name}");
        println!("{name}: {} rows{}, {} steps", result.rows.len(), if result.truncated { " (cut)" } else { "" }, result.steps);
        // The last one goes much farther than 3 hops.
        if !name.contains("farthest") {
            slowest = slowest.max((phases.last().unwrap().total, name));
        }
    }

    // Comparing two states (59): with a small change, with every element changed, all of it new.
    let before = once(&mut phases, "model 1,000 versions ago", || ed.model_at(ed.version() - 1000).unwrap());
    let small = once(&mut phases, "compare: a small change", || compare(&before, ed.model(), false));
    assert!(!small.changes.is_empty() && small.changes.len() < 10_000, "{}", small.changes.len());
    let mut other = ed.model().clone();
    other.folders.iter_mut().flat_map(|f| f.items.iter_mut()).for_each(|i| {
        if let archimate_core::Item::Element(e) = i {
            e.common.documentation = Some("Another text".into());
        }
    });
    let all = once(&mut phases, "compare: every element changed", || compare(&other, ed.model(), false));
    assert!(all.changes.len() >= n - 100);
    let nothing = archimate_core::Model { common: archimate_core::Common { id: other.common.id.clone(), ..Default::default() }, ..Default::default() };
    once(&mut phases, "compare: the whole model is new", || compare(&nothing, ed.model(), false));
    drop((before, other, small, all));
    imports(&mut phases, ed.model(), n);
    merges(&mut phases, ed.model(), n);

    let xml = once(&mut phases, "write XML", || to_archimate_xml(ed.model()));
    let bytes = once(&mut phases, "save file", || archive::save(ed.model()));
    let model = once(&mut phases, "read XML", || from_archimate_xml(&xml).unwrap());
    once(&mut phases, "open in editor (index build)", || Editor::new(model, 1));

    println!("Scale benchmark: {n} elements, {n} relationships, {views} views, {} objects; file {:.1} MB", objects.len(), bytes.len() as f64 / 1e6);
    println!("{:<38} {:>8} {:>11} {:>10} {:>10} {:>10}", "phase", "count", "total ms", "avg µs", "p99 µs", "max µs");
    let mut ok = true;
    for p in &phases {
        let us = |d: Duration| d.as_secs_f64() * 1e6;
        if p.each.is_empty() {
            println!("{:<38} {:>8} {:>11.1}", p.name, p.count, p.total.as_secs_f64() * 1e3);
            continue;
        }
        let avg = p.total / p.count as u32;
        let (p99, max) = (p.percentile(0.99), p.each.iter().max().copied().unwrap_or_default());
        // PERF-1: a command < 1 ms (average and 99th percentile).
        let limit = Duration::from_secs_f64(0.001 * factor);
        let within = avg < limit && p99 < limit;
        ok &= within;
        println!(
            "{:<38} {:>8} {:>11.1} {:>10.1} {:>10.1} {:>10.1}{}",
            p.name,
            p.count,
            p.total.as_secs_f64() * 1e3,
            us(avg),
            us(p99),
            us(max),
            if within { "" } else { "  ✗ PERF-1" }
        );
    }
    // PERF-2: 50k elements + 50k relationships one command at a time in < 2 s (scaled to `n`).
    let bulk: Duration = phases.iter().take(2).map(|p| p.total).sum();
    let budget = Duration::from_secs_f64(2.0 * n as f64 / 50_000.0 * factor);
    let within = bulk < budget;
    ok &= within;
    println!("PERF-2: elements + relationships {:.2} s (budget {:.2} s){}", bulk.as_secs_f64(), budget.as_secs_f64(), if within { "" } else { "  ✗" });
    // PERF-5: a query over up to 3 hops < 500 ms in the browser, so here at least.
    let budget = Duration::from_secs_f64(0.5 * factor);
    let within = slowest.0 < budget;
    ok &= within;
    println!(
        "PERF-5: slowest {} {:.0} ms (budget {:.0} ms){}",
        slowest.1,
        slowest.0.as_secs_f64() * 1e3,
        budget.as_secs_f64() * 1e3,
        if within { "" } else { "  ✗" }
    );
    if !ok {
        std::process::exit(1);
    }
}
