//! Specializations Manager and the inspector's Specialization (backlog 14) against real Archi:
//! tests/build-fixture-specializations-manager.ajs creates, renames, retypes, deletes
//! specializations, gives one an image and sets them on concepts. Beam's commands on the same model
//! give the same file and the same images (ids and image names aside).

use std::collections::{HashMap, HashSet};

use archimate_core::archive::load;
use archimate_core::edit::{Command, EditError, Editor, NewImage, Outcome, Specialization};
use archimate_core::{from_archimate_xml, to_archimate_xml, Model};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");
const RED: &[u8] = include_bytes!("../../../tests/fixtures/images/red-circle-32x32.png");
const BLUE: &[u8] = include_bytes!("../../../tests/fixtures/images/blue-rect-48x24.png");

fn archi() -> (Model, String) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/expected/specializations-manager.archimate");
    let bytes = std::fs::read(path).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.clone())).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("model.xml").unwrap(), &mut xml).unwrap();
    (load(&bytes).unwrap(), xml)
}

/// Ids not in `known` and image paths renamed by first appearance; attributes sorted (their order
/// is the writer's business, appearance_oracle.rs); compared as trees.
fn normalized(xml: &str, known: &HashSet<String>) -> archimate_core::xml::Node {
    let mut names: HashMap<String, String> = HashMap::new();
    let mut out = String::new();
    let mut rest = xml.replace("\r\n", "\n");
    loop {
        let id = rest.find("id-");
        let img = rest.find("images/");
        let (at, len) = match (id, img) {
            (Some(i), Some(j)) if j < i => (j, rest[j..].find('"').unwrap()),
            (None, Some(j)) => (j, rest[j..].find('"').unwrap()),
            (Some(i), _) => (i, 35),
            (None, None) => break,
        };
        let token: String = rest[at..].chars().take(len).collect();
        let is_id = token.starts_with("images/") || (token.len() == 35 && token[3..].chars().all(|c| c.is_ascii_hexdigit()));
        out.push_str(&rest[..at]);
        if is_id && !known.contains(&token) {
            let n = names.len() + 1;
            out.push_str(names.entry(token.clone()).or_insert_with(|| format!("new-{n}")));
            rest = rest[at + token.len()..].to_string();
        } else {
            out.push_str(&rest[at..at + 3]);
            rest = rest[at + 3..].to_string();
        }
    }
    out.push_str(&rest);
    fn sort(mut n: archimate_core::xml::Node) -> archimate_core::xml::Node {
        n.attrs.sort();
        n.children = n.children.into_iter().map(sort).collect();
        n
    }
    sort(archimate_core::xml::parse(&out).unwrap())
}

fn concept(m: &Model, name: &str) -> String {
    m.elements().map(|e| &e.common).find(|c| c.name.as_deref() == Some(name)).unwrap().id.clone()
}

fn serving(m: &Model) -> String {
    let (s, t) = (concept(m, "Order Service"), concept(m, "Place Order"));
    m.relationships().find(|r| r.kind == "ServingRelationship" && r.source == s && r.target == t).unwrap().common.id.clone()
}

fn spec(id: Option<&str>, name: &str, kind: &str, image: Option<&str>) -> Specialization {
    Specialization { id: id.map(str::to_string), name: name.into(), concept_type: kind.into(), image_path: image.map(str::to_string) }
}

fn change(ed: &mut Editor, list: Vec<Specialization>, images: Vec<NewImage>) -> Result<Vec<String>, EditError> {
    match ed.execute(Command::ChangeSpecializations { specializations: list, images, known: None })? {
        Outcome::Ids(ids) => Ok(ids),
        other => panic!("{other:?}"),
    }
}

fn set(ed: &mut Editor, ids: Vec<String>, specialization: Option<&str>) -> Result<Outcome, EditError> {
    ed.execute(Command::SetSpecialization { ids, specialization: specialization.map(str::to_string) })
}

#[test]
fn the_manager_and_the_inspector_give_archis_file() {
    let base = from_archimate_xml(BASIC).unwrap();
    let mut ed = Editor::new(base.clone(), 3);
    // 1. Create (the manager's OK).
    let red = NewImage { path: "images/red.png".into(), bytes: RED.to_vec() };
    let ids = change(
        &mut ed,
        vec![
            spec(None, "VIP", "BusinessActor", None),
            spec(None, "Gateway", "ApplicationComponent", Some("images/red.png")),
            spec(None, "Owner", "ServingRelationship", None),
            spec(None, "Temp", "Goal", None),
            spec(None, "Old", "BusinessRole", None),
        ],
        vec![red],
    )
    .unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Change Specializations"));
    let [vip, gateway, owner, temp, old] = <[String; 5]>::try_from(ids).unwrap();
    // 2. Assign (the inspector).
    let m = ed.model().clone();
    set(&mut ed, vec![concept(&m, "Customer")], Some(&vip)).unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Set Specialization"));
    set(&mut ed, vec![concept(&m, "Shop App")], Some(&gateway)).unwrap();
    set(&mut ed, vec![serving(&m)], Some(&owner)).unwrap();
    set(&mut ed, vec![concept(&m, "Buyer")], Some(&old)).unwrap();
    let usage: Vec<(String, usize)> = ed.specializations().into_iter().map(|s| (s.name, s.usage)).collect();
    assert_eq!(usage, [("VIP".into(), 1), ("Gateway".into(), 1), ("Owner".into(), 1), ("Temp".into(), 0), ("Old".into(), 1)]);
    // 3. Rename VIP with a new image, retype the unused Temp, delete Old (used by Buyer); clear and set Shop App again.
    let blue = NewImage { path: "images/blue.png".into(), bytes: BLUE.to_vec() };
    change(
        &mut ed,
        vec![
            spec(Some(&vip), "Key Customer", "BusinessActor", Some("images/blue.png")),
            spec(Some(&gateway), "Gateway", "ApplicationComponent", Some("images/red.png")),
            spec(Some(&owner), "Owner", "ServingRelationship", None),
            spec(Some(&temp), "Temp", "Outcome", None),
        ],
        vec![blue],
    )
    .unwrap();
    set(&mut ed, vec![concept(&m, "Shop App")], None).unwrap();
    set(&mut ed, vec![concept(&m, "Shop App")], Some(&gateway)).unwrap();

    let (archi, xml) = archi();
    let known: HashSet<String> = HashSet::from_iter(BASIC.match_indices("id-").map(|(i, _)| BASIC[i..i + 35].to_string()));
    assert_eq!(normalized(&to_archimate_xml(ed.model()), &known), normalized(&xml, &known));
    // The same images in the archive.
    let saved = load(&archimate_core::archive::save(ed.model())).unwrap();
    let mut ours: Vec<&Vec<u8>> = saved.images.values().collect();
    let mut theirs: Vec<&Vec<u8>> = archi.images.values().collect();
    ours.sort();
    theirs.sort();
    assert_eq!(ours, theirs);
}

#[test]
fn the_dialogs_rules() {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 3);
    let ids = change(&mut ed, vec![spec(None, "VIP", "BusinessActor", None), spec(None, "Hub", "Node", None)], vec![]).unwrap();
    let customer = concept(ed.model(), "Customer");
    let buyer = concept(ed.model(), "Buyer");
    // Blank names, the same name (ignoring case) for one type, unknown types are refused.
    let err = |r: Result<Vec<String>, EditError>| r.unwrap_err();
    assert!(matches!(err(change(&mut ed, vec![spec(None, "  ", "Goal", None)], vec![])), EditError::InvalidSpecialization { .. }));
    let twice = vec![spec(Some(&ids[0]), "VIP", "BusinessActor", None), spec(None, "vip", "BusinessActor", None)];
    assert!(matches!(err(change(&mut ed, twice, vec![])), EditError::InvalidSpecialization { .. }));
    assert!(matches!(err(change(&mut ed, vec![spec(None, "X", "Nonsense", None)], vec![])), EditError::UnknownType { .. }));
    // The same name for another type is fine.
    change(&mut ed, vec![spec(Some(&ids[0]), "VIP", "BusinessActor", None), spec(Some(&ids[1]), "VIP", "Node", None)], vec![]).unwrap();
    // In use: the type stays.
    set(&mut ed, vec![customer.clone(), buyer.clone()], Some(&ids[0])).unwrap();
    assert!(ed.indexed().element(&buyer).unwrap().common.extra_attrs.is_empty(), "another type is skipped");
    let retype = vec![spec(Some(&ids[0]), "VIP", "BusinessRole", None), spec(Some(&ids[1]), "VIP", "Node", None)];
    assert!(matches!(err(change(&mut ed, retype, vec![])), EditError::InvalidSpecialization { .. }));
    // Setting it again is nothing to do; an image on a relationship type is dropped.
    assert_eq!(set(&mut ed, vec![customer.clone()], Some(&ids[0])), Err(EditError::Empty));
    let img = NewImage { path: "images/r.png".into(), bytes: RED.to_vec() };
    change(&mut ed, vec![spec(Some(&ids[0]), "VIP", "BusinessActor", None), spec(Some(&ids[1]), "Flow", "FlowRelationship", Some("images/r.png"))], vec![img])
        .unwrap();
    assert_eq!(ed.specializations()[1].image_path, None);
    // The same file chosen for two specializations is stored once.
    let before = ed.model().images.len();
    let two = ["images/a.png", "images/b.png"].map(|p| NewImage { path: p.into(), bytes: BLUE.to_vec() });
    let mut list = vec![spec(Some(&ids[0]), "VIP", "BusinessActor", Some("images/a.png")), spec(Some(&ids[1]), "Flow", "FlowRelationship", None)];
    list.push(spec(None, "Twin", "Node", Some("images/b.png")));
    change(&mut ed, list, two.to_vec()).unwrap();
    assert_eq!(ed.model().images.len(), before + 1);
    assert_eq!(ed.specializations()[2].image_path.as_deref(), Some("images/a.png"));
    ed.undo().unwrap();
    // Deleting one in use takes it off the concept; undo puts both back.
    change(&mut ed, vec![spec(Some(&ids[1]), "Flow", "FlowRelationship", None)], vec![]).unwrap();
    assert!(!to_archimate_xml(ed.model()).contains("profiles="));
    ed.undo();
    assert!(to_archimate_xml(ed.model()).contains(&format!("profiles=\"{}\"", ids[0])));
    // The same image bytes are stored once.
    let a = NewImage { path: "images/a.png".into(), bytes: BLUE.to_vec() };
    let b = NewImage { path: "images/b.png".into(), bytes: BLUE.to_vec() };
    change(&mut ed, vec![spec(Some(&ids[0]), "VIP", "BusinessActor", Some("images/a.png"))], vec![a]).unwrap();
    change(&mut ed, vec![spec(Some(&ids[0]), "VIP", "BusinessActor", None), spec(None, "Hub", "Node", Some("images/b.png"))], vec![b]).unwrap();
    assert_eq!(ed.specializations()[1].image_path.as_deref(), Some("images/a.png"));
}

/// Two deleted at once that one concept has both; and one a collaborator added while the manager was
/// open, which its OK must not delete.
#[test]
fn deletes_only_what_the_manager_knew_and_takes_all_of_it_off() {
    let mut ed = Editor::new(from_archimate_xml(BASIC).unwrap(), 3);
    let ids = change(&mut ed, vec![spec(None, "A", "BusinessActor", None), spec(None, "B", "BusinessActor", None)], vec![]).unwrap();
    let customer = concept(ed.model(), "Customer");
    let xml = to_archimate_xml(ed.model()).replacen(&format!("id=\"{customer}\""), &format!("id=\"{customer}\" profiles=\"{} {}\"", ids[0], ids[1]), 1);
    let mut ed = Editor::new(from_archimate_xml(&xml).unwrap(), 4);
    assert_eq!(ed.specializations().iter().map(|s| s.usage).collect::<Vec<_>>(), [1, 1]);

    let known = Some(ids.clone());
    let list = ids.iter().zip(["A", "B"]).map(|(id, n)| spec(Some(id), n, "BusinessActor", None)).chain([spec(None, "Theirs", "Goal", None)]).collect();
    change(&mut ed, list, vec![]).unwrap();
    ed.execute(Command::ChangeSpecializations { specializations: vec![], images: vec![], known }).unwrap();
    assert_eq!(ed.specializations().into_iter().map(|s| s.name).collect::<Vec<_>>(), ["Theirs"]);
    assert!(!to_archimate_xml(ed.model()).contains("profiles="));
    ed.undo().unwrap();
    assert_eq!(ed.specializations().iter().map(|s| s.usage).collect::<Vec<_>>(), [1, 1, 0]);
}
