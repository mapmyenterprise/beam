//! Commands no Beam makes, as someone with write access to a shared model could send them: refused by
//! the server and by an editor of its own, without a change (story 154).

mod common;

use archimate_core::edit::{Clip, Command, EditError, Editor, NewImage, Op, Specialization};
use archimate_core::sync::Authority;
use archimate_core::{from_archimate_xml, to_archimate_xml, Common, Element, Item};
use common::FIXTURES;

fn element(id: &str, kind: &str) -> Item {
    Item::Element(Box::new(Element { common: Common { id: id.into(), ..Default::default() }, kind: kind.into() }))
}

fn server() -> Authority {
    Authority::new(from_archimate_xml(FIXTURES[0]).unwrap(), 0, 1)
}

/// `command` is refused by the server and by an editor of its own, and changes nothing.
#[track_caller]
fn assert_refused(server: &mut Authority, command: Command) {
    let before = to_archimate_xml(server.model());
    let version = server.version();
    let mut own = Editor::new(server.model().clone(), 1);
    assert!(own.execute(command.clone()).is_err(), "{command:?}");
    assert!(server.submit("eve", &format!("bad-{command:?}"), command.clone()).is_err(), "{command:?}");
    assert_eq!((server.version(), to_archimate_xml(server.model())), (version, before), "{command:?}");
}

#[test]
fn names_that_would_break_the_file_are_refused_as_attributes() {
    let mut server = server();
    let model = server.model().clone();
    let element = &model.elements().next().unwrap().common.id;
    let relationship = &model.relationships().next().unwrap().common.id;
    let set = |id: &str, key: &str| Command::SetAttribute { id: id.into(), key: key.into(), value: Some("x".into()) };
    for key in ["", "a b", "a=\"1\" b", "<", "id", "name", "xsi:type", "xmlns:x"] {
        assert_refused(&mut server, set(element, key));
    }
    assert_refused(&mut server, set(relationship, "source"));
    assert_refused(&mut server, set(&model.common.id, "version"));
    server.submit("eve", "good", set(relationship, "accessType")).unwrap();
    assert_refused(&mut server, Command::Restore { reverts: 1, command: Box::new(set(element, "id")) });
    from_archimate_xml(&to_archimate_xml(server.model())).unwrap();
}

#[test]
fn a_clip_nobody_copied_is_refused() {
    let mut server = server();
    let model = server.model().clone();
    let view = model.diagrams().find(|d| d.children.iter().any(|o| !o.source_connections.is_empty())).unwrap();
    let ids: Vec<String> = view.children.iter().map(|o| o.common.id.clone()).collect();
    let clip = Editor::new(model.clone(), 1).copy(&ids).unwrap();
    assert!(!clip.connections.is_empty() && !clip.concepts.is_empty());
    let paste = |clip: Clip| Command::Paste { view: view.common.id.clone(), clip, dx: 10, dy: 10 };
    let mut bad = |change: &dyn Fn(&mut Clip)| {
        for model in [clip.model.clone(), "another".to_string()] {
            let mut clip = Clip { model, ..clip.clone() };
            change(&mut clip);
            assert_refused(&mut server, paste(clip));
        }
    };
    bad(&|c| c.connections[0].source = "nothing".into());
    bad(&|c| c.connections[0].archimate_relationship = Some("nothing".into()));
    bad(&|c| c.concepts.clear());
    bad(&|c| c.objects.push(c.objects[0].clone()));
    bad(&|c| c.objects[0].kind = "a b".into());
    bad(&|c| c.objects[0].target_connections.push("x".into()));
    bad(&|c| c.objects[0].common.extra_attrs.push(("a b".into(), "1".into())));
    bad(&|c| c.concepts.push(element("x", "Nonsense")));
    bad(&|c| c.profiles.push(archimate_core::xml::Node { name: "folder".into(), ..Default::default() }));
    server.submit("eve", "good", paste(clip.clone())).unwrap();
    server.submit("eve", "good-2", paste(Clip { model: "another".into(), ..clip })).unwrap();
    assert!(server.editor().index_mismatches().is_empty());
    let xml = to_archimate_xml(server.model());
    assert_eq!(to_archimate_xml(&from_archimate_xml(&xml).unwrap()), xml);
}

#[test]
fn images_go_into_the_images_folder_only() {
    let mut server = server();
    let set = |path: &str| {
        let image = NewImage { path: path.into(), bytes: vec![1, 2, 3] };
        let special = Specialization { id: None, name: "Special".into(), concept_type: "BusinessActor".into(), image_path: Some(path.into()) };
        Command::ChangeSpecializations { specializations: vec![special], images: vec![image], known: None }
    };
    for path in ["model.xml", "images/", "images/../model.xml", "images/a\\b.png", "/etc/x.png"] {
        assert_refused(&mut server, set(path));
    }
    server.submit("eve", "good", set("images/a.png")).unwrap();
}

/// Folders and figures one command at a time: the server stops before a stored log could not be read.
#[test]
fn nesting_by_single_commands_has_an_end_on_the_server() {
    let mut server = server();
    let model = server.model().clone();
    let mut nest = |mut parent: String, name: &str, make: &dyn Fn(&str) -> Command| {
        for i in 0..200 {
            let version = server.version();
            match server.submit("eve", &format!("{name}-{i}"), make(&parent)) {
                Ok(_) => {}
                Err(EditError::InvalidChange { .. }) => {
                    assert_eq!(server.version(), version);
                    return i;
                }
                Err(e) => panic!("{e}"),
            }
            parent = match &server.editor().log().last().unwrap().ops[0] {
                Op::InsertFolder { folder, .. } => folder.common.id.clone(),
                Op::InsertObject { object, .. } => object.common.id.clone(),
                op => panic!("{op:?}"),
            };
        }
        panic!("no end");
    };
    let views = model.folders.iter().find(|f| f.kind.as_deref() == Some("diagrams")).unwrap().common.id.clone();
    let view = model.diagrams().next().unwrap().common.id.clone();
    // The top-level folder counts, too.
    assert_eq!(nest(views, "folder", &|p| Command::CreateFolder { parent: p.into(), name: "F".into() }), 19);
    assert_eq!(nest(view, "group", &|p| Command::CreateGroup { parent: p.into(), x: 0, y: 0, width: 400, height: 140 }), 20);
    let log = server.editor().log();
    assert_eq!(serde_json::from_str::<Vec<archimate_core::edit::LoggedTransaction>>(&serde_json::to_string(log).unwrap()).unwrap(), log);
}
