//! Live collaboration, randomised (backlog 19.1, 19.6): three clients and the server, random edits
//! from a realistic generator (create, rename, move, nest, connect, reconnect, delete, properties,
//! folders, paste, script runs on a model that changes meanwhile, …), per-user undo and redo, and random interleavings,
//! delays, disconnects and reconnects. When everything is delivered, every client must have exactly
//! the server's model (the same XML), with a consistent index, and every acknowledgement must have
//! matched what the client predicted (same code, same model, same ids: no ops replaced). A server
//! restarted from its log, or from a snapshot and the log, must hold the same model and log.

mod common;
mod sync_net;

use proptest::prelude::*;

use archimate_core::archive;
use archimate_core::edit::{Command, Editor};
use archimate_core::sync::Authority;
use common::{Rng, FIXTURES};
use sync_net::Net;

#[derive(Debug, Clone)]
enum Step {
    /// A random edit on client `c` (`common::step`, also refused ones).
    Edit(usize),
    Undo(usize),
    Redo(usize),
    /// Client `c` restores a value from the history (24c), often of a change still pending.
    Restore(usize),
    /// Deliver client `c`'s oldest message to the server.
    Up(usize),
    /// Deliver the server's oldest message to client `c`.
    Down(usize),
    /// Client `c`'s connection breaks; what it sent arrives (`true`) or is lost.
    Disconnect(usize, bool),
    /// Client `c` connects again; `true`: the server answers with the whole model.
    Connect(usize, bool),
}

fn step() -> impl Strategy<Value = Step> {
    let c = 0..3usize;
    prop_oneof![
        5 => c.clone().prop_map(Step::Edit),
        1 => c.clone().prop_map(Step::Undo),
        1 => c.clone().prop_map(Step::Redo),
        1 => c.clone().prop_map(Step::Restore),
        5 => c.clone().prop_map(Step::Up),
        5 => c.clone().prop_map(Step::Down),
        1 => (c.clone(), any::<bool>()).prop_map(|(c, d)| Step::Disconnect(c, d)),
        1 => (c, any::<bool>()).prop_map(|(c, s)| Step::Connect(c, s)),
    ]
}

/// What a run went through, to check the tests reach the interesting cases.
#[derive(Debug, Default)]
struct Seen {
    notices: std::collections::BTreeMap<String, usize>,
    remote_changes: usize,
    reloads: usize,
    undone: usize,
    restored: usize,
    /// Restores of an own change the server had not confirmed.
    restored_pending: usize,
}

/// A restore the history offers for one of the newest changes in `ed`, and the version it names.
fn restore(ed: &Editor, rng: &mut Rng) -> Option<(u64, Command)> {
    let recent = ed.log().iter().rev().take(6);
    let ids: std::collections::BTreeSet<String> = recent.flat_map(|t| t.change("").touched).collect();
    let entries = ids.iter().flat_map(|id| ed.object_history(id));
    let offers: Vec<_> = entries.flat_map(|e| e.changes.into_iter().filter_map(move |c| Some((e.seq, c.restore?)))).collect();
    (!offers.is_empty()).then(|| offers[rng.below(offers.len())].clone())
}

fn run(fixture: usize, seed: u64, steps: &[Step]) -> Seen {
    let mut seen = Seen::default();
    let mut net = Net::new(FIXTURES[fixture], &["anna", "bob", "carol"]);
    let mut rng = Rng(seed | 1);
    let mut snapshots = vec![(0, archive::save_with_all_images(net.server.model()))];
    for (i, s) in steps.iter().enumerate() {
        if i == steps.len() / 2 {
            snapshots.push((net.server.version(), archive::save_with_all_images(net.server.model())));
        }
        match *s {
            Step::Edit(c) => {
                net.local(c, |ed| common::step(ed, &mut rng));
            }
            Step::Undo(c) => {
                seen.undone += usize::from(net.undo(c).is_some());
            }
            Step::Redo(c) => {
                net.redo(c);
            }
            Step::Restore(c) => {
                if let Some((seq, command)) = restore(&net.clients[c].ed, &mut rng) {
                    let pending = seq > net.clients[c].sync.state().version;
                    let done = net.exec(c, command).is_ok();
                    seen.restored += usize::from(done);
                    seen.restored_pending += usize::from(done && pending);
                }
            }
            Step::Up(c) => {
                net.deliver_up(c);
            }
            Step::Down(c) => {
                net.deliver_down(c);
            }
            Step::Disconnect(c, delivered) if net.clients[c].online => net.disconnect(c, delivered),
            Step::Connect(c, snapshot) if !net.clients[c].online => {
                net.clients[c].snapshot_on_join = snapshot;
                net.connect(c)
            }
            _ => {}
        }
    }
    net.settle();
    net.assert_converged();
    for (version, file) in snapshots {
        let again = Authority::restore(archive::load(&file).unwrap(), version, net.server.editor().log(), 77).unwrap();
        for (a, b) in again.editor().log().iter().zip(net.server.editor().log()) {
            assert_eq!(a, b, "transaction {} after a restart from version {version}", b.seq);
        }
        assert_eq!(again.version(), net.server.version());
        assert_eq!(archive::save_with_all_images(again.model()), archive::save_with_all_images(net.server.model()), "restart from version {version}");
    }
    for cl in &net.clients {
        assert_eq!(cl.sync.replaced_acks(), 0, "{}: an ack carried other ops than predicted", cl.user);
        assert_eq!(cl.resyncs, 0, "{}: lost track of the server", cl.user);
        for n in &cl.notices {
            *seen.notices.entry(format!("{:?}", n.kind)).or_default() += 1;
        }
        seen.remote_changes += cl.changes.len();
        seen.reloads += cl.reloads;
    }
    seen
}

/// 96 sessions; `PROPTEST_CASES=3000 cargo test --release` looks harder.
fn cases() -> u32 {
    std::env::var("PROPTEST_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(96)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(), max_shrink_iters: 2_000, ..ProptestConfig::default() })]

    #[test]
    fn every_client_converges_to_the_server(fixture in 0..FIXTURES.len(), seed in any::<u64>(), steps in prop::collection::vec(step(), 1..90)) {
        run(fixture, seed, &steps);
    }
}

/// A long fixed session, so a run covers many conflicts even with few proptest cases.
#[test]
fn a_long_busy_session_converges() {
    let mut rng = Rng(0x5eed);
    let mut total = Seen::default();
    for fixture in 0..FIXTURES.len() {
        let steps: Vec<Step> = (0..800)
            .map(|_| {
                let c = rng.below(3);
                match rng.below(24) {
                    0..=6 => Step::Edit(c),
                    7..=8 => Step::Undo(c),
                    9 => Step::Redo(c),
                    10..=14 => Step::Up(c),
                    15..=19 => Step::Down(c),
                    20 => Step::Disconnect(c, rng.below(2) == 0),
                    21..=22 => Step::Restore(c),
                    _ => Step::Connect(c, rng.below(3) == 0),
                }
            })
            .collect();
        let seen = run(fixture, rng.next(), &steps);
        for (k, n) in seen.notices {
            *total.notices.entry(k).or_default() += n;
        }
        total.restored += seen.restored;
        total.restored_pending += seen.restored_pending;
        (total.remote_changes, total.reloads, total.undone) =
            (total.remote_changes + seen.remote_changes, total.reloads + seen.reloads, total.undone + seen.undone);
    }
    eprintln!("{total:?}");
    for kind in ["Discarded", "Partial"] {
        assert!(total.notices.get(kind).is_some_and(|n| *n > 0), "no {kind} notice in the whole session: {total:?}");
    }
    assert!(!total.notices.contains_key("Unsupported"), "every edit can be shared: {total:?}");
    assert!(total.remote_changes > 100 && total.undone > 10 && total.reloads > 0, "{total:?}");
    assert!(total.restored > 10 && total.restored_pending > 0, "{total:?}");
}

/// Found by the property test on CI (2026-12-22): a connection starting on another connection stood
/// at the end of its figure's list on the running server, but after its source connection once the
/// snapshot was loaded, so the restarted server logged another position for the undo.
#[test]
fn a_connection_on_a_connection_keeps_its_place_over_a_restart() {
    use Step::{Edit, Undo, Up};
    run(0, 1546602447191202652, &[Edit(1), Undo(1), Edit(0), Edit(0), Up(1), Edit(0), Edit(0), Edit(0), Edit(0), Edit(0)]);
}
