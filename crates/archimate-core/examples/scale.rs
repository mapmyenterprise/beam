//! Scale benchmark (backlog 80, first part; budgets in docs/requirements/non-functional.md).
//!
//! Builds the "large model" one command at a time through the editor, as imports, scripts, the
//! API and MCP will: 50,000 elements, 50,000 relationships, 500 views with 30,000 diagram objects
//! and their connections. Then edits, deletes with cascade, undo, redo, save, load and validation.
//! Prints each phase and checks PERF-1 (a command < 1 ms on average and at the 99th percentile)
//! and PERF-2 (50k + 50k created in < 2 s). Exits with 1 if a budget is missed.
//! `BEAM_BUDGET_FACTOR` scales the budgets for slower machines (CI uses 3 on shared runners).
//!
//! ```sh
//! cargo run --release --example scale            # the large model
//! cargo run --release --example scale -- 5000    # another size (elements = relationships)
//! ```

use std::time::{Duration, Instant};

use archimate_core::archive;
use archimate_core::edit::{empty_model, Editor, IdGen};
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, Property};

const ELEMENT_TYPES: [&str; 6] = ["BusinessActor", "BusinessProcess", "ApplicationComponent", "ApplicationService", "Node", "Requirement"];
const PER_VIEW: usize = 60;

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

    // A script run: the model comes back from XML with one change and is committed as its diff.
    let mut changed = ed.model().clone();
    changed.common.name = Some("After a script".into());
    once(&mut phases, "replace with a changed copy (diff)", || ed.replace_with("Script", changed));
    let issues = once(&mut phases, "validate (rules, whole model)", || archimate_core::rules::validate_with(&ed.rules()).len());
    assert_eq!(issues, 0);
    let xml = once(&mut phases, "write XML", || to_archimate_xml(ed.model()));
    let bytes = once(&mut phases, "save file", || archive::save(ed.model()));
    let model = once(&mut phases, "read XML", || from_archimate_xml(&xml).unwrap());
    once(&mut phases, "open in editor (index build)", || Editor::new(model, 1));

    println!("Scale benchmark: {n} elements, {n} relationships, {views} views, {} objects; file {:.1} MB", objects.len(), bytes.len() as f64 / 1e6);
    println!("{:<32} {:>8} {:>11} {:>10} {:>10} {:>10}", "phase", "count", "total ms", "avg µs", "p99 µs", "max µs");
    let mut ok = true;
    for p in &phases {
        let us = |d: Duration| d.as_secs_f64() * 1e6;
        if p.each.is_empty() {
            println!("{:<32} {:>8} {:>11.1}", p.name, p.count, p.total.as_secs_f64() * 1e3);
            continue;
        }
        let avg = p.total / p.count as u32;
        let (p99, max) = (p.percentile(0.99), p.each.iter().max().copied().unwrap_or_default());
        // PERF-1: a command < 1 ms (average and 99th percentile).
        let limit = Duration::from_secs_f64(0.001 * factor);
        let within = avg < limit && p99 < limit;
        ok &= within;
        println!(
            "{:<32} {:>8} {:>11.1} {:>10.1} {:>10.1} {:>10.1}{}",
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
    if !ok {
        std::process::exit(1);
    }
}
