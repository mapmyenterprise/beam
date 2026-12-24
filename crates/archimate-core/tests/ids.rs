//! Files in which an id is there twice or missing (story 159): repaired when read, told, and nothing
//! that comes after stops the core.

mod common;

use archimate_core::archive;
use archimate_core::edit::{diff, patch, Editor, Patch};
use archimate_core::ids::is_damaged;
use archimate_core::importer::ImportOptions;
use archimate_core::sync::Authority;
use archimate_core::{from_archimate_xml, to_archimate_xml, DiagramObject, Item, Model};
use common::{step, Rng, FIXTURES};

const ACTOR: &str = "id-50a15649314e4be7a303cc1c540020ab";
const ROLE: &str = "id-0989a2ff30a24f36b98df5525dcd3111";
const ASSIGNMENT: &str = "id-63bc0e8a70bd4c7289099687ab248585";
const VIEW: &str = "id-6d5cd2f2424a4f7c931760487575e115";
const FIGURE: &str = "id-84ad6d43d1074faebf554f76ee53059c";
const NEXT_FIGURE: &str = "id-5fc74e7f7a614701a92612fed962bbd0";

/// The basic fixture, with the id attribute of `from` changed (not the references to it).
fn with_id(from: &str, to: &str) -> String {
    let attribute = format!(" id=\"{from}\"");
    assert_eq!(FIXTURES[0].matches(&attribute).count(), 1);
    FIXTURES[0].replace(&attribute, to)
}

fn read(xml: &str) -> Model {
    let model = from_archimate_xml(xml).unwrap();
    assert!(!is_damaged(&model));
    model
}

fn relationship<'m>(m: &'m Model, id: &str) -> &'m archimate_core::Relationship {
    m.relationships().find(|r| r.common.id == id).unwrap()
}

#[test]
fn a_sound_file_stays_as_it_is() {
    for xml in FIXTURES {
        assert!(read(xml).repaired.0.is_empty());
    }
}

/// Archi resolves a reference to the last object with the id (`tests/probe-duplicate-ids.ajs`).
#[test]
fn references_to_an_id_twice_lead_to_the_last_one() {
    let twin = format!("<element xsi:type=\"archimate:BusinessActor\" name=\"Twin\" id=\"{ACTOR}\"/>");
    let xml = FIXTURES[0].replacen("<element xsi:type=\"archimate:BusinessRole\"", &format!("{twin}<element xsi:type=\"archimate:BusinessRole\""), 1);
    let m = read(&xml);
    assert_eq!(m.element(ACTOR).unwrap().common.name.as_deref(), Some("Twin"));
    assert_eq!(relationship(&m, ASSIGNMENT).source, ACTOR);
    let [repaired] = m.repaired.0.as_slice() else { panic!("{:?}", m.repaired) };
    assert_eq!((repaired.was.as_deref(), repaired.name.as_str(), repaired.kind.as_str()), (Some(ACTOR), "Customer", "BusinessActor"));
    assert_eq!(m.element(&repaired.id).unwrap().common.name.as_deref(), Some("Customer"));
    // The same file gives the same ids, on every machine.
    assert_eq!(repaired.id, "id-bfef81a51d3cc753bd843cabe0e2e607");
    // A state Beam kept: the changes logged after it mean the first one.
    let kept = archive::load_kept(xml.as_bytes()).unwrap();
    assert_eq!(kept.element(ACTOR).unwrap().common.name.as_deref(), Some("Customer"));
    assert_eq!(kept.repaired.0[0].name, "Twin");
}

#[test]
fn a_reference_leads_to_what_it_can_mean() {
    // The relationship comes later in the file and keeps the id; what refers to the actor follows it.
    let m = read(&with_id(ASSIGNMENT, &format!(" id=\"{ACTOR}\"")));
    let assignment = relationship(&m, ACTOR);
    assert_eq!(m.element(&assignment.source).unwrap().common.name.as_deref(), Some("Customer"));
    let figure = &m.diagrams().next().unwrap().children[0];
    assert_eq!(figure.archimate_element.as_ref(), Some(&assignment.source));
    // The model keeps its id whatever else has it.
    let model = "id-fd667ebc0d4c4b1fbbda03667d895592";
    let m = read(&with_id(ACTOR, &format!(" id=\"{model}\"")));
    assert_eq!((m.common.id.as_str(), m.repaired.0[0].name.as_str()), (model, "Customer"));
}

#[test]
fn a_view_twice_is_whole_both_times() {
    let start = FIXTURES[0].find("    <element xsi:type=\"archimate:ArchimateDiagramModel\"").unwrap();
    let end = start + FIXTURES[0][start..].find("    </element>").unwrap() + "    </element>".len();
    let xml = format!("{}\n{}", &FIXTURES[0][..end], &FIXTURES[0][start..]);
    let m = read(&xml);
    let views: Vec<_> = m.diagrams().take(2).collect();
    assert_eq!(views[1].common.id, VIEW);
    // One view with its ids replaced by their places: both are the same picture.
    let shape = |i: usize| {
        let mut ids = Vec::new();
        fn collect(list: &[DiagramObject], ids: &mut Vec<String>) {
            for o in list {
                ids.push(o.common.id.clone());
                ids.extend(o.source_connections.iter().map(|c| c.common.id.clone()));
                collect(&o.children, ids);
            }
        }
        collect(&views[i].children, &mut ids);
        ids.iter().enumerate().fold(format!("{:?}", views[i].children), |text, (n, id)| text.replace(id, &format!("#{n}")))
    };
    assert_eq!(shape(0), shape(1));
    let sound = read(FIXTURES[0]);
    assert_eq!(format!("{:?}", views[1].children), format!("{:?}", sound.diagrams().next().unwrap().children));
    assert_eq!(m.repaired.0.len(), 1 + 11 + 7);
    assert!(m.repaired.0[1..].iter().all(|r| r.view.as_deref() == Some("Main View")));
    assert_eq!(m.repaired.0[1].name, "Customer");
}

#[test]
fn a_missing_id_is_made() {
    for to in ["", " id=\"\""] {
        let m = read(&with_id(ROLE, to));
        let [repaired] = m.repaired.0.as_slice() else { panic!() };
        assert_eq!((repaired.was.as_deref(), repaired.name.as_str()), (None, "Buyer"));
        // Its connections still know what the figure was called.
        let m = read(&with_id(FIGURE, to));
        assert_eq!(m, read(FIXTURES[0]));
        assert_eq!((m.repaired.0[0].id.as_str(), m.repaired.0[0].name.as_str()), (FIGURE, "Customer"));
    }
    let m = read(&with_id("id-fd667ebc0d4c4b1fbbda03667d895592", ""));
    assert_eq!(m.repaired.0[0].kind, "Model");
}

/// A figure with another one's id: its connections still know its own.
#[test]
fn connections_stay_with_their_figure() {
    let m = read(&with_id(NEXT_FIGURE, &format!(" id=\"{FIGURE}\"")));
    assert_eq!(m, read(FIXTURES[0]));
    let view = m.diagrams().next().unwrap();
    for o in &view.children {
        assert!(o.source_connections.iter().all(|c| c.source == o.common.id));
    }
}

#[test]
fn many_ids_in_a_mess_take_no_time() {
    let mut xml = String::from("<archimate:model xmlns:archimate=\"a\" name=\"m\" id=\"m\"><folder name=\"f\" id=\"f\" type=\"business\">");
    for i in 0..60_000 {
        xml += if i % 2 == 0 { "<element xsi:type=\"archimate:Node\" id=\"x\"/>" } else { "<element xsi:type=\"archimate:Node\"/>" };
    }
    xml += "</folder></archimate:model>";
    let start = std::time::Instant::now();
    assert_eq!(read(&xml).repaired.0.len(), 60_000 - 1);
    assert!(start.elapsed().as_secs() < 20);
}

/// Set one to four ids to another object's, to nothing, or take them out; or put an entry in twice.
fn damage(xml: &str, rng: &mut Rng) -> String {
    let mut xml = xml.to_string();
    for _ in 0..1 + rng.below(4) {
        let places: Vec<(usize, usize)> = xml.match_indices(" id=\"").map(|(at, _)| (at, at + 5 + xml[at + 5..].find('"').unwrap() + 1)).collect();
        let (from, to) = places[rng.below(places.len())];
        let (a, b) = places[rng.below(places.len())];
        let new = match rng.below(4) {
            0 => String::new(),
            1 => " id=\"\"".to_string(),
            _ => xml[a..b].to_string(),
        };
        xml.replace_range(from..to, &new);
    }
    if rng.below(4) == 0 {
        // A whole folder there twice.
        let folders: Vec<usize> = xml.match_indices("\n  <folder").map(|(at, _)| at).collect();
        let at = folders[rng.below(folders.len())];
        let end = at + xml[at..].find("\n  </folder>").map_or(0, |e| e + "\n  </folder>".len());
        let again = xml[at..end].to_string();
        xml.insert_str(at, &again);
    }
    xml
}

fn assert_whole(ed: &Editor, context: &str) {
    assert_eq!(ed.index_mismatches(), Vec::<String>::new(), "{context}");
    assert!(!is_damaged(ed.model()), "{context}");
}

/// The file with every `targetConnections` list sorted: undoing the removal of a figure can put the
/// connections it starts at another place in the lists of the figures they end at.
fn in_any_order(m: &Model) -> String {
    let attribute = " targetConnections=\"";
    let mut parts = to_archimate_xml(m).split(attribute).map(str::to_string).collect::<Vec<_>>();
    for part in &mut parts[1..] {
        let (list, rest) = part.split_once('"').unwrap();
        let mut ids: Vec<&str> = list.split(' ').collect();
        ids.sort_unstable();
        *part = format!("{}\"{rest}", ids.join(" "));
    }
    parts.join(attribute)
}

#[test]
fn a_damaged_file_never_stops_the_core() {
    for f in 0..FIXTURES.len() {
        for seed in 1..=150u64 {
            let context = format!("fixture {f}, seed {seed}");
            let mut rng = Rng(seed * 7919 + f as u64);
            let xml = damage(FIXTURES[f], &mut rng);
            let base = read(&xml);
            let start = to_archimate_xml(&base);
            assert_eq!(to_archimate_xml(&read(&start)), start, "{context}: saved and opened");
            let nothing_lost = |m: &Model| m.all_folders().iter().map(|f| 1 + f.items.len()).sum::<usize>();
            assert_eq!(nothing_lost(&base), xml.matches("<folder").count() + xml.matches("<element").count(), "{context}");

            // Edits, and all of them undone.
            let mut ed = Editor::new(base.clone(), seed);
            for _ in 0..25 {
                step(&mut ed, &mut rng);
            }
            assert_whole(&ed, &context);
            let changed = ed.model().clone();
            for (a, b) in [(&base, &changed), (&changed, &base)] {
                assert_eq!(&patch(a.clone(), diff(a, b)).unwrap(), b, "{context}: diff");
            }

            // The working copy after a reload, with undo.
            let log = ed.log().to_vec();
            let mut back = Editor::restore(archive::load(start.as_bytes()).unwrap(), 0, &log, Some(0), 5).unwrap();
            assert_eq!(to_archimate_xml(back.model()), to_archimate_xml(&changed), "{context}: working copy");
            while back.undo().is_some() {}
            assert_eq!(in_any_order(back.model()), in_any_order(&base), "{context}: undone");
            assert_whole(&back, &context);

            // Changes from a damaged copy, and a damaged state of this model.
            let run = damage(&to_archimate_xml(ed.model()), &mut rng);
            let result = from_archimate_xml(&run).unwrap();
            if result.common.id == ed.model().common.id {
                // What a script's worker sends is taken if it is sound, and changes nothing if not.
                let _ = ed.apply_changes("Script", &result.common.id, Patch::between(&changed, &result));
                assert_whole(&ed, &context);
                ed.restore_state("Restore", from_archimate_xml(&run).unwrap()).unwrap();
                assert_eq!(to_archimate_xml(ed.model()), to_archimate_xml(&result), "{context}: restored");
                ed.undo();
            }

            // Imports: a damaged file into a model, a model into the damaged one, one into the other.
            for (target, source) in [(FIXTURES[f], &xml), (&xml, &damage(FIXTURES[f], &mut rng)), (&xml, &FIXTURES[(f + 1) % 3].to_string())] {
                let mut ed = Editor::new(read(target), seed);
                let _ = ed.import_model(&read(source), ImportOptions { update: rng.below(2) == 0, update_all: rng.below(2) == 0 });
                assert_whole(&ed, &context);
                step(&mut ed, &mut rng);
                while ed.undo().is_some() {}
                assert_eq!(in_any_order(ed.model()), in_any_order(&read(target)), "{context}: import undone");
            }
        }
    }
}

/// Changes logged by an older Beam on a model with an id twice, on the server and in a working copy.
#[test]
fn a_kept_state_runs_its_log_again() {
    for (f, fixture) in FIXTURES.iter().enumerate() {
        for seed in 1..=60u64 {
            let mut rng = Rng(seed * 104_729 + f as u64);
            let xml = damage(fixture, &mut rng);
            let mut server = Authority::new(archive::load_kept(xml.as_bytes()).unwrap(), 0, 1);
            let element = server.model().elements().next().unwrap().common.id.clone();
            for n in 0..5 {
                let command = archimate_core::edit::Command::Rename { id: element.clone(), name: format!("n{n}") };
                server.submit("a", &format!("t{n}"), command).unwrap();
            }
            let log = server.editor().log().to_vec();
            let again = Authority::restore(archive::load_kept(xml.as_bytes()).unwrap(), 0, &log, 2).unwrap();
            assert_eq!(to_archimate_xml(again.model()), to_archimate_xml(server.model()));
            // A client from before gets the whole model, not only what is new.
            assert!(is_sound(&xml) || again.since(5).is_none());
            // So the client has the same model, as the server writes it.
            assert_eq!(archive::save(&archive::load(&archive::save(again.model())).unwrap()), archive::save(again.model()));
        }
    }
}

fn is_sound(xml: &str) -> bool {
    from_archimate_xml(xml).unwrap().repaired.0.is_empty()
}

#[test]
fn an_import_tells_what_was_repaired_once() {
    let mut ed = Editor::new(read(FIXTURES[0]), 1);
    assert!(ed.take_repairs().is_empty());
    ed.import_model(&read(&with_id(ROLE, "")), ImportOptions::default()).unwrap();
    assert_eq!(ed.take_repairs().len(), 1);
    assert!(ed.take_repairs().is_empty());
    // A sketch without an id gets one, too: Archi makes one.
    let sketch = "<element xsi:type=\"archimate:SketchModel\" name=\"s\"/>";
    let xml = FIXTURES[0].replacen(
        "    <element xsi:type=\"archimate:ArchimateDiagramModel\"",
        &format!("{sketch}<element xsi:type=\"archimate:ArchimateDiagramModel\""),
        1,
    );
    let m = read(&xml);
    assert!(m.all_folders().iter().flat_map(|f| &f.items).any(|i| matches!(i, Item::Other(n) if n.attr("id").is_some())));
    assert_eq!(m.repaired.0[0].kind, "SketchModel");
}
