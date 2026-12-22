//! Live collaboration, randomised (backlog 19.1, 19.6): three clients and the server, random edits
//! from a realistic generator (create, rename, move, nest, connect, reconnect, delete, properties,
//! folders, paste, an unsupported script run, …), per-user undo and redo, and random interleavings,
//! delays, disconnects and reconnects. When everything is delivered, every client must have exactly
//! the server's model (the same XML), with a consistent index, and every acknowledgement must have
//! matched what the client predicted (same code, same model, same ids: no ops replaced).

mod common;
mod sync_net;

use proptest::prelude::*;

use common::{Rng, FIXTURES};
use sync_net::Net;

#[derive(Debug, Clone)]
enum Step {
    /// A random edit on client `c` (`common::step`, also refused ones).
    Edit(usize),
    Undo(usize),
    Redo(usize),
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
}

fn run(fixture: usize, seed: u64, steps: &[Step]) -> Seen {
    let mut seen = Seen::default();
    let mut net = Net::new(FIXTURES[fixture], &["anna", "bob", "carol"]);
    let mut rng = Rng(seed | 1);
    for s in steps {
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

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, max_shrink_iters: 2_000, ..ProptestConfig::default() })]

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
                match rng.below(22) {
                    0..=6 => Step::Edit(c),
                    7..=8 => Step::Undo(c),
                    9 => Step::Redo(c),
                    10..=14 => Step::Up(c),
                    15..=19 => Step::Down(c),
                    20 => Step::Disconnect(c, rng.below(2) == 0),
                    _ => Step::Connect(c, rng.below(3) == 0),
                }
            })
            .collect();
        let seen = run(fixture, rng.next(), &steps);
        for (k, n) in seen.notices {
            *total.notices.entry(k).or_default() += n;
        }
        (total.remote_changes, total.reloads, total.undone) =
            (total.remote_changes + seen.remote_changes, total.reloads + seen.reloads, total.undone + seen.undone);
    }
    eprintln!("{total:?}");
    for kind in ["Discarded", "Unsupported"] {
        assert!(total.notices.get(kind).is_some_and(|n| *n > 0), "no {kind} notice in the whole session: {total:?}");
    }
    assert!(total.remote_changes > 100 && total.undone > 10 && total.reloads > 0, "{total:?}");
}
