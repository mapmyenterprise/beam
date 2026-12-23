//! Oracle for backlog 19.4: a scripted session of three users on a shared model with images
//! (Archi's archive format), exported through the REST download, must open in real Archi with
//! the expected contents.
//!
//! The test checks the export in Rust. To check it in Archi, write it out and probe it with the
//! release-check probe (load diagnostics, Archi's ModelChecker, counts, images, one line per object):
//!
//! ```text
//! BEAM_SESSION_OUT=tests/models/server-session.archimate cargo test -p beam-server --test archi_session
//! powershell -ExecutionPolicy Bypass -File tools/run-jarchi.ps1 -Script tests/probe-release-check.ajs `
//!     -Model tests/models/server-session.archimate -TimeoutSec 180
//! ```
//!
//! Archi 5.10 (2026-12-22): "File format: ZIP archive", "EMF load errors: 0, warnings: 0",
//! "ModelChecker: OK", 16 elements, 10 relationships, 3 views, both images loaded; the concepts
//! the users made (Senior Clerk, Order Desk, CRM with its two-line documentation, the assignment
//! with `since=2026`, "Collaboration view", Customer renamed to Client) read back as sent.
//!
//! The MVP acceptance (story 141) runs the same session, with the features of 0.3.0 added, against
//! the Docker image: `BEAM_SESSION_SERVER=127.0.0.1:8080` uses a server that is running already and
//! `BEAM_SESSION_PASSWORD` its administrator's password (CI's Docker job; the export is an artefact).

mod common;

use archimate_core::edit::{Command, Editor, LoggedTransaction, Op, Specialization};
use archimate_core::sync::{Applied, ClientMsg, ServerMsg};
use archimate_core::to_archimate_xml;
use common::*;

/// Ids of what a transaction inserted: figures and folder entries.
fn inserted(applied: &Applied) -> (Vec<String>, Vec<String>) {
    let mut figures = Vec::new();
    let mut items = Vec::new();
    for op in &applied.ops {
        match op {
            Op::InsertObject { object, .. } => figures.push(object.common.id.clone()),
            Op::InsertItem { item, .. } => items.extend(item.id().map(String::from)),
            _ => {}
        }
    }
    (figures, items)
}

/// One step: client `who` (0 anna, 1 bob) submits; the other two (the viewer included) get it.
async fn step(clients: &mut [Ws; 3], version: &mut u64, who: usize, command: Command) -> Applied {
    let (tx, base) = (format!("tx-{}", *version + 1), *version);
    message(clients, version, who, ClientMsg::Submit { tx, base, ids: None, command: Box::new(command) }).await
}

async fn message(clients: &mut [Ws; 3], version: &mut u64, who: usize, msg: ClientMsg) -> Applied {
    *version += 1;
    let n = *version;
    send(&mut clients[who], &msg).await;
    let ServerMsg::Ack { applied } = recv(&mut clients[who]).await else { panic!("step {n} was not acknowledged") };
    for (i, c) in clients.iter_mut().enumerate() {
        if i != who {
            assert!(matches!(recv(c).await, ServerMsg::Applied { applied: a } if a == applied), "step {n}");
        }
    }
    applied
}

/// A committed transaction as an editor logs it (it works the inverses out itself).
fn logged(a: &Applied) -> LoggedTransaction {
    LoggedTransaction {
        seq: a.version,
        id: a.tx.clone(),
        time: a.time,
        author: a.author.clone(),
        label: a.label.clone(),
        kind: a.kind,
        command: None,
        of: a.of,
        restores: a.restores,
        ids: 0,
        ops: a.ops.clone(),
        inverse: Default::default(),
    }
}

/// The session going on, with a copy of the model that follows what the server commits.
struct Steps<'a> {
    clients: [Ws; 3],
    version: u64,
    seen: &'a mut Editor,
}

impl Steps<'_> {
    async fn go(&mut self, who: usize, command: Command) -> Applied {
        let applied = step(&mut self.clients, &mut self.version, who, command).await;
        self.follow(applied)
    }

    async fn undo(&mut self, who: usize, of: u64) {
        let (tx, base) = (format!("tx-{}", self.version + 1), self.version);
        let applied = message(&mut self.clients, &mut self.version, who, ClientMsg::Undo { tx, base, of }).await;
        self.follow(applied);
    }

    fn follow(&mut self, applied: Applied) -> Applied {
        self.seen.apply_committed(logged(&applied)).expect("the server's ops apply");
        applied
    }
}

#[tokio::test]
async fn a_multi_user_session_exports_a_file_archi_opens() {
    let running = std::env::var("BEAM_SESSION_SERVER").ok();
    let (server, addr) = match &running {
        Some(at) => (None, at.parse().expect("BEAM_SESSION_SERVER is host:port")),
        None => {
            let (server, _) = start().await;
            let addr = server.addr;
            (Some(server), addr)
        }
    };
    let password = std::env::var("BEAM_SESSION_PASSWORD").ok().filter(|_| running.is_some());
    let admin = login(addr, ADMIN.0, password.as_deref().unwrap_or(ADMIN.1)).await;
    let anna = user(addr, &admin, "anna").await;
    let bob = user(addr, &admin, "bob").await;
    let zip = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/expected/specializations.archimate")).unwrap();
    let r = http(addr, "POST", "/api/models?name=Server%20session", &[("cookie", &anna), ("origin", &origin(addr))], zip.clone()).await;
    let model = r.json()["id"].as_str().unwrap().to_string();
    grant(addr, &anna, &model, "bob", "editor").await;
    grant(addr, &anna, &model, "admin", "viewer").await;

    let (mut a, _, state) = joined(addr, &model, &anna, None).await;
    let (mut b, _, _) = joined(addr, &model, &bob, None).await;
    let (v, _, _) = joined(addr, &model, &admin, None).await;
    for _ in 0..2 {
        assert!(matches!(recv(&mut a).await, ServerMsg::PeerJoined { .. }));
    }
    assert!(matches!(recv(&mut b).await, ServerMsg::PeerJoined { .. }));
    let start = snapshot_model(&state).1;
    let view = start.diagrams().next().unwrap().common.id.clone();
    let customer = element(&start, "Customer");

    let mut clients = [a, b, v];
    let mut version = 0;
    let clerk = step(
        &mut clients,
        &mut version,
        0,
        Command::CreateElement { parent: view.clone(), kind: "BusinessActor".into(), name: "Clerk".into(), x: 40, y: 320, size: None, relation: None },
    )
    .await;
    let desk = step(
        &mut clients,
        &mut version,
        1,
        Command::CreateElement { parent: view.clone(), kind: "BusinessRole".into(), name: "Order Desk".into(), x: 320, y: 320, size: None, relation: None },
    )
    .await;
    let (clerk_figure, clerk_items) = inserted(&clerk);
    let (desk_figure, _) = inserted(&desk);
    let link = step(
        &mut clients,
        &mut version,
        0,
        Command::CreateConnection {
            view: view.clone(),
            source: clerk_figure[0].clone(),
            target: desk_figure[0].clone(),
            kind: "AssignmentRelationship".into(),
        },
    )
    .await;
    let relationship = inserted(&link).1[0].clone();
    step(&mut clients, &mut version, 1, Command::Rename { id: clerk_items[0].clone(), name: "Senior Clerk".into() }).await;
    step(&mut clients, &mut version, 0, Command::AddProperty { id: relationship.clone(), index: None, key: "since".into(), value: "2026".into() }).await;
    let crm = step(&mut clients, &mut version, 1, Command::CreateConcept { kind: "ApplicationComponent".into(), name: "CRM".into(), folder: None }).await;
    step(&mut clients, &mut version, 0, Command::SetDocumentation { id: inserted(&crm).1[0].clone(), text: "Customer records\nsecond line".into() }).await;
    step(&mut clients, &mut version, 1, Command::CreateView { name: "Collaboration view".into(), folder: None }).await;
    step(&mut clients, &mut version, 0, Command::Rename { id: customer.clone(), name: "Client".into() }).await;
    let group = step(&mut clients, &mut version, 1, Command::CreateGroup { parent: view.clone(), x: 20, y: 280, width: 600, height: 200 }).await;
    assert_eq!(inserted(&group).0.len(), 1);

    // What 0.3.0 adds. A second pair of eyes keeps the model as it goes, to look ids up.
    let mut seen = Editor::new(start.clone(), 1);
    let mut steps = Steps { clients, version, seen: &mut seen };
    let (_, _, state) = joined(addr, &model, &admin, None).await;
    *steps.seen = Editor::new(snapshot_model(&state).1, 1);
    // The viewer's second window came and went: the others hear of it.
    for c in steps.clients.iter_mut() {
        assert!(matches!(recv(c).await, ServerMsg::PeerJoined { .. }));
        assert!(matches!(recv(c).await, ServerMsg::PeerLeft { .. }));
    }

    // Change Type: the desk becomes an actor, so the assignment to it becomes an association (97), directed (95).
    let desk = element(steps.seen.model(), "Order Desk");
    steps.go(0, Command::ChangeType { ids: vec![desk], kind: "BusinessActor".into(), convert: None, note: true }).await;
    let association = steps
        .seen
        .model()
        .relationships()
        .find(|r| r.kind == "AssociationRelationship" && r.common.properties.iter().any(|p| p.key.as_deref() == Some("since")));
    let association = association.expect("the assignment became an association").common.id.clone();
    steps.go(1, Command::SetAttributes { ids: vec![association], key: "directed".into(), value: Some("true".into()) }).await;
    // A legend (100), the look of one figure painted on another (90b), a borderless note (101).
    steps.go(0, Command::CreateLegend { parent: view.clone(), x: 700, y: 20, width: 210, height: 320 }).await;
    steps.go(1, Command::SetAppearance { ids: vec![clerk_figure[0].clone()], key: "fillColor".into(), value: Some("#c0e0ff".into()) }).await;
    let format = steps.seen.copy_format(&clerk_figure[0]).expect("a figure's look can be copied");
    steps.go(0, Command::PasteFormat { format, target: desk_figure[0].clone() }).await;
    let note = steps.go(1, Command::CreateNote { parent: view.clone(), x: 40, y: 500, width: 200, height: 40, text: "Agreed on 23 December".into() }).await;
    steps.go(0, Command::SetAttributes { ids: vec![inserted(&note).0[0].clone()], key: "borderType".into(), value: Some("2".into()) }).await;
    // Elements dropped from the tree onto the new view, with their relationships (98); Manhattan lines (90f).
    let second = steps.seen.model().diagrams().find(|d| d.common.name.as_deref() == Some("Collaboration view")).unwrap().common.id.clone();
    let dropped = ["Senior Clerk", "Order Desk", "CRM"].map(|n| element(steps.seen.model(), n)).to_vec();
    steps.go(1, Command::DropOnView { parent: second.clone(), items: dropped, x: 20, y: 20, connections: true, relations: vec![] }).await;
    steps.go(0, Command::SetConnectionRouter { view: second.clone(), manhattan: true }).await;
    // Specializations (14), Find/Replace (90c), Duplicate (90d).
    let now = steps.seen.specializations();
    let mut specializations: Vec<Specialization> = now
        .iter()
        .map(|s| Specialization { id: Some(s.id.clone()), name: s.name.clone(), concept_type: s.concept_type.clone(), image_path: s.image_path.clone() })
        .collect();
    specializations.push(Specialization { id: None, name: "Team".into(), concept_type: "BusinessActor".into(), image_path: None });
    steps.go(1, Command::ChangeSpecializations { specializations, images: vec![], known: Some(now.into_iter().map(|s| s.id).collect()) }).await;
    let team = steps.seen.specializations().into_iter().find(|s| s.name == "Team").unwrap().id;
    let desk = element(steps.seen.model(), "Order Desk");
    steps.go(0, Command::SetSpecialization { ids: vec![desk], specialization: Some(team) }).await;
    let query = serde_json::from_value(serde_json::json!({ "text": "Order Desk", "case_sensitive": true, "whole_word": true })).unwrap();
    steps.go(1, Command::Replace { query, replacement: "Order Team".into(), ids: None }).await;
    steps.go(0, Command::Duplicate { ids: vec![second] }).await;
    // Each takes back only their own: Bob renames, Anna deletes the CRM, Bob undoes his rename, Anna her delete.
    let clerk = element(steps.seen.model(), "Senior Clerk");
    let renamed = steps.go(1, Command::Rename { id: clerk, name: "Nobody".into() }).await;
    let crm = element(steps.seen.model(), "CRM");
    let deleted = steps.go(0, Command::DeleteFromModel { ids: vec![crm] }).await;
    steps.undo(1, renamed.version).await;
    steps.undo(0, deleted.version).await;
    let Steps { version, .. } = steps;

    // The export: Archi's archive format again (the images are referenced), and what everyone has.
    let r = http(addr, "GET", &format!("/api/models/{model}/file"), &[("cookie", &bob)], "").await;
    assert_eq!(r.headers["x-beam-version"], version.to_string().as_str());
    assert!(archimate_core::archive::is_archive(&r.body));
    let out = archimate_core::archive::load(&r.body).unwrap();
    assert_eq!(out.images, archimate_core::archive::load(&zip).unwrap().images);
    let names: Vec<&str> = out.elements().filter_map(|e| e.common.name.as_deref()).collect();
    assert_eq!(to_archimate_xml(&out), to_archimate_xml(seen.model()));
    for name in ["Senior Clerk", "Order Team", "CRM", "Client"] {
        assert!(names.contains(&name), "{name} missing: {names:?}");
    }
    assert!(!names.iter().any(|n| ["Customer", "Nobody", "Order Desk"].contains(n)));
    assert_eq!(out.elements().count(), start.elements().count() + 3);
    assert_eq!(out.relationships().count(), start.relationships().count() + 1);
    eprintln!("export: {} elements, {} relationships, {} views", out.elements().count(), out.relationships().count(), out.diagrams().count());
    assert_eq!(out.diagrams().count(), start.diagrams().count() + 2);

    if let Ok(path) = std::env::var("BEAM_SESSION_OUT") {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &r.body).unwrap();
        eprintln!("wrote {}", path.display());
    }
    if let Some(server) = server {
        server.stop().await;
    }
}
