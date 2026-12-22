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

mod common;

use archimate_core::edit::{Command, Op};
use archimate_core::sync::{Applied, ClientMsg, ServerMsg};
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
    *version += 1;
    let n = *version;
    send(&mut clients[who], &ClientMsg::Submit { tx: format!("tx-{n}"), base: n - 1, ids: None, command: Box::new(command) }).await;
    let ServerMsg::Ack { applied } = recv(&mut clients[who]).await else { panic!("step {n} was not acknowledged") };
    for (i, c) in clients.iter_mut().enumerate() {
        if i != who {
            assert!(matches!(recv(c).await, ServerMsg::Applied { applied: a } if a == applied), "step {n}");
        }
    }
    applied
}

#[tokio::test]
async fn a_multi_user_session_exports_a_file_archi_opens() {
    let (server, _) = start().await;
    let addr = server.addr;
    let admin = login(addr, ADMIN.0, ADMIN.1).await;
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

    // The export: Archi's archive format again (the images are referenced), version 10.
    let r = http(addr, "GET", &format!("/api/models/{model}/file"), &[("cookie", &bob)], "").await;
    assert_eq!(r.headers["x-beam-version"], "10");
    assert!(archimate_core::archive::is_archive(&r.body));
    let out = archimate_core::archive::load(&r.body).unwrap();
    assert_eq!(out.images, archimate_core::archive::load(&zip).unwrap().images);
    let names: Vec<&str> = out.elements().filter_map(|e| e.common.name.as_deref()).collect();
    for name in ["Senior Clerk", "Order Desk", "CRM", "Client"] {
        assert!(names.contains(&name), "{name} missing: {names:?}");
    }
    assert!(!names.contains(&"Customer"));
    assert_eq!(out.elements().count(), start.elements().count() + 3);
    assert_eq!(out.relationships().count(), start.relationships().count() + 1);
    eprintln!("export: {} elements, {} relationships, {} views", out.elements().count(), out.relationships().count(), out.diagrams().count());
    assert_eq!(out.diagrams().count(), start.diagrams().count() + 1);

    if let Ok(path) = std::env::var("BEAM_SESSION_OUT") {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &r.body).unwrap();
        eprintln!("wrote {}", path.display());
    }
    server.stop().await;
}
