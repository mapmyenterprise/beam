//! A simulated network for the live-collaboration tests (backlog 19.1, 19.6): one server
//! (`sync::Authority`), clients (an `Editor` with a `SyncClient` each) and one FIFO queue per
//! direction and client, like a WebSocket. A test delivers messages in any order it likes; a
//! message delivered later is a delayed one. Everything travels as JSON text, as on the wire.
#![allow(dead_code)]

use std::collections::VecDeque;

use archimate_core::edit::{ChangeInfo, Command, EditError, Editor, LoggedTransaction, Outcome};
use archimate_core::sync::{Authority, ClientMsg, Notice, Peer, Role, ServerMsg, SyncClient, SyncStatus};
use archimate_core::{from_archimate_xml, to_archimate_xml};

pub const BASIC: &str = include_str!("../../../../tests/fixtures/basic.archimate");

pub struct Client {
    pub ed: Editor,
    pub sync: SyncClient,
    pub user: String,
    /// To the server, oldest first.
    pub up: VecDeque<String>,
    /// From the server, oldest first.
    pub down: VecDeque<String>,
    pub online: bool,
    /// The server processed this connection's join (it broadcasts only to joined connections).
    pub joined: bool,
    /// How often the client lost track of the server (never, unless messages get lost).
    pub resyncs: usize,
    /// Answer the next join with the whole model, as a server whose log no longer reaches back.
    pub snapshot_on_join: bool,
    pub notices: Vec<Notice>,
    pub changes: Vec<ChangeInfo>,
    pub reloads: usize,
}

pub struct Net {
    pub server: Authority,
    pub clients: Vec<Client>,
    pub model: String,
    /// The file the server started with (version 0).
    start: String,
    /// The largest message the server takes, as it says in `joined`.
    pub max_message: Option<usize>,
}

fn json<T: serde::Serialize>(msg: &T) -> String {
    serde_json::to_string(msg).unwrap()
}

impl Net {
    /// A server and one client per user, all on the model in `xml` at version 0, joined.
    pub fn new(xml: &str, users: &[&str]) -> Net {
        let server = Authority::new(from_archimate_xml(xml).unwrap(), 0, 1);
        let model = server.model().common.id.clone();
        let clients = users
            .iter()
            .enumerate()
            .map(|(i, user)| {
                let mut ed = Editor::new(from_archimate_xml(xml).unwrap(), 100 + 2 * i as u64);
                let sync = SyncClient::new(&mut ed, 7_000 + i as u64, Some(0)); // neighbouring seeds on purpose: they must not share id streams
                Client {
                    ed,
                    sync,
                    user: user.to_string(),
                    up: VecDeque::new(),
                    down: VecDeque::new(),
                    online: false,
                    joined: false,
                    resyncs: 0,
                    snapshot_on_join: false,
                    notices: Vec::new(),
                    changes: Vec::new(),
                    reloads: 0,
                }
            })
            .collect();
        let mut net = Net { server, clients, model, start: xml.to_string(), max_message: None };
        for c in 0..users.len() {
            net.connect(c);
        }
        net.settle();
        net
    }

    /// Client `c` runs `command` at once (optimistic) and queues it for the server.
    pub fn exec(&mut self, c: usize, command: Command) -> Result<Outcome, EditError> {
        let result = self.clients[c].ed.execute(command);
        self.flush(c);
        result
    }

    /// Client `c` changes its model in any other way (typed editor methods, a script run).
    pub fn local<T>(&mut self, c: usize, f: impl FnOnce(&mut Editor) -> T) -> T {
        let out = f(&mut self.clients[c].ed);
        self.flush(c);
        out
    }

    pub fn undo(&mut self, c: usize) -> Option<String> {
        let cl = &mut self.clients[c];
        let label = cl.sync.undo(&mut cl.ed);
        self.flush(c);
        label
    }

    pub fn redo(&mut self, c: usize) -> Option<String> {
        let cl = &mut self.clients[c];
        let label = cl.sync.redo(&mut cl.ed);
        self.flush(c);
        label
    }

    pub fn flush(&mut self, c: usize) {
        let cl = &mut self.clients[c];
        let report = cl.sync.flush(&mut cl.ed);
        Self::take(cl, report);
    }

    fn take(cl: &mut Client, report: archimate_core::sync::SyncReport) {
        if !cl.online {
            assert!(report.send.is_empty(), "nothing is sent while offline");
        }
        cl.up.extend(report.send);
        cl.notices.extend(report.notices);
        cl.changes.extend(report.change);
        cl.reloads += usize::from(report.reload);
    }

    /// Deliver client `c`'s oldest message to the server; `false` if there is none.
    pub fn deliver_up(&mut self, c: usize) -> bool {
        let Some(text) = self.clients[c].up.pop_front() else { return false };
        let msg: ClientMsg = serde_json::from_str(&text).unwrap();
        let user = self.clients[c].user.clone();
        match &msg {
            ClientMsg::Join { version, mark, .. } => {
                let you = Peer { session: format!("s-{c}"), user: user.clone(), name: user.clone(), color: "#e11d48".into(), role: Role::Editor };
                self.clients[c].joined = true;
                let down = &mut self.clients[c].down;
                down.push_back(json(&ServerMsg::Joined { you, peers: Vec::new(), max_message: self.max_message }));
                let answer =
                    if std::mem::take(&mut self.clients[c].snapshot_on_join) { self.server.snapshot() } else { self.server.join(*version, mark.as_deref()) };
                self.clients[c].down.push_back(json(&answer));
            }
            _ => {
                if let Some(answer) = self.server.handle(&user, &msg) {
                    self.clients[c].down.push_back(json(&answer.reply()));
                    if let Some(b) = answer.broadcast() {
                        let text = json(&b);
                        for (i, other) in self.clients.iter_mut().enumerate() {
                            if i != c && other.joined {
                                other.down.push_back(text.clone());
                            }
                        }
                    }
                }
            }
        }
        true
    }

    /// Deliver the server's oldest message to client `c`; `false` if there is none.
    pub fn deliver_down(&mut self, c: usize) -> bool {
        let cl = &mut self.clients[c];
        let Some(text) = cl.down.pop_front() else { return false };
        let msg: ServerMsg = serde_json::from_str(&text).unwrap();
        let report = cl.sync.receive(&mut cl.ed, msg);
        cl.resyncs += usize::from(report.status.status == SyncStatus::Resync);
        Self::take(cl, report);
        true
    }

    /// Everything client `c` sent reaches the server, then everything the server sent reaches it.
    pub fn sync(&mut self, c: usize) {
        while self.deliver_up(c) {}
        while self.deliver_down(c) {}
    }

    /// The connection of client `c` breaks. `delivered`: what it had sent still reaches the server
    /// (the answers are lost); else that is lost too.
    pub fn disconnect(&mut self, c: usize, delivered: bool) {
        if delivered {
            while self.deliver_up(c) {}
        }
        let cl = &mut self.clients[c];
        cl.up.clear();
        cl.down.clear();
        cl.online = false;
        cl.joined = false;
        cl.sync.disconnected();
    }

    /// Client `c` connects (again) and sends `join`.
    pub fn connect(&mut self, c: usize) {
        let model = self.model.clone();
        let cl = &mut self.clients[c];
        cl.online = true;
        let join = cl.sync.join(&model);
        cl.up.push_back(join);
    }

    /// Reconnect whoever is offline or out of sync, then deliver everything until all is quiet.
    pub fn settle(&mut self) {
        for _round in 0..10 {
            let mut moved = false;
            for c in 0..self.clients.len() {
                let cl = &self.clients[c];
                if !cl.online || cl.sync.state().status == SyncStatus::Resync {
                    if cl.online {
                        self.disconnect(c, true);
                    }
                    self.connect(c);
                }
            }
            loop {
                let mut more = false;
                for c in 0..self.clients.len() {
                    more |= self.deliver_up(c);
                    more |= self.deliver_down(c);
                }
                moved |= more;
                if !more {
                    break;
                }
            }
            if !moved && self.clients.iter().all(|cl| cl.sync.state().status != SyncStatus::Resync) {
                return;
            }
        }
    }

    /// Everyone loses the connection and the server's store is put back to what it was at `version`
    /// (a restored backup, story 171): the model and the log up to there, loaded as after a start.
    pub fn put_back(&mut self, version: u64) {
        for c in 0..self.clients.len() {
            self.disconnect(c, true);
        }
        let log = &self.server.editor().log()[..version as usize];
        self.server = Authority::restore(from_archimate_xml(&self.start).unwrap(), 0, log, 5).unwrap();
    }

    pub fn xml(&self, c: usize) -> String {
        to_archimate_xml(self.clients[c].ed.model())
    }

    /// Every client is synced at the server's version with exactly the server's model, and every
    /// index is consistent.
    pub fn assert_converged(&self) {
        let server = to_archimate_xml(self.server.model());
        assert!(self.server.editor().index_mismatches().is_empty(), "server index: {:?}", self.server.editor().index_mismatches());
        for (c, cl) in self.clients.iter().enumerate() {
            let state = cl.sync.state();
            assert_eq!((state.status, state.pending), (SyncStatus::Synced, 0), "client {c} ({}) is not synced", cl.user);
            assert_eq!(state.version, self.server.version(), "client {c} ({}) version", cl.user);
            assert_eq!(cl.ed.version(), self.server.version(), "client {c} ({}) editor version", cl.user);
            assert!(cl.ed.index_mismatches().is_empty(), "client {c} index: {:?}", cl.ed.index_mismatches());
            // The same history: who, what, and which change an undo or a restore names.
            for t in cl.ed.log() {
                let s = self.server.editor().logged(t.seq).expect("the server's log goes back to version 0");
                let entry = |t: &LoggedTransaction| (t.seq, t.id.clone(), t.author.clone(), t.label.clone(), t.kind, t.of, t.restores);
                assert_eq!(entry(t), entry(s), "client {c} ({}) logged another transaction", cl.user);
            }
            if to_archimate_xml(cl.ed.model()) != server {
                panic!("client {c} ({}) differs from the server:\n{}", cl.user, first_difference(&to_archimate_xml(cl.ed.model()), &server));
            }
        }
    }

    /// Element id by name, in client `c`'s model.
    pub fn element(&self, c: usize, name: &str) -> String {
        self.clients[c].ed.model().elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap_or_else(|| panic!("no element {name}")).common.id.clone()
    }

    /// The first figure showing element `element` in client `c`'s model.
    pub fn figure(&self, c: usize, element: &str) -> String {
        let at = self.clients[c].ed.indexed();
        at.shown_by(element).find(|id| at.object(id).is_some()).unwrap_or_else(|| panic!("{element} is not on a view")).to_string()
    }

    pub fn view(&self) -> String {
        self.server.model().diagrams().next().unwrap().common.id.clone()
    }
}

fn first_difference(a: &str, b: &str) -> String {
    for (i, (x, y)) in a.lines().zip(b.lines()).enumerate() {
        if x != y {
            return format!("line {}:\n  client: {x}\n  server: {y}", i + 1);
        }
    }
    format!("lengths {} vs {} lines", a.lines().count(), b.lines().count())
}
