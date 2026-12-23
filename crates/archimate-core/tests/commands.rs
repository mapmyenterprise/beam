//! Commands as data (backlog 46): the JSON wire format, outcomes, refused stale property edits,
//! and serialisable ops. Every other test exercises `Editor::execute` too: the typed methods build
//! a command, and debug builds send each one through JSON and back.

use archimate_core::edit::{Command, EditError, Editor, FindQuery, NestRelation, NewImage, Op, Outcome, Patch, Specialization};
use archimate_core::{from_archimate_xml, Bounds, Common, Element, Item, Property};

const BASIC: &str = include_str!("../../../tests/fixtures/basic.archimate");

fn editor() -> Editor {
    Editor::new(from_archimate_xml(BASIC).unwrap(), 7)
}

fn id_of(ed: &Editor, name: &str) -> String {
    ed.model().elements().find(|e| e.common.name.as_deref() == Some(name)).unwrap().common.id.clone()
}

fn command(json: &str) -> Command {
    serde_json::from_str(json).unwrap_or_else(|e| panic!("{e}: {json}"))
}

#[test]
fn commands_arrive_as_json_and_answer_as_json() {
    let mut ed = editor();
    let out = ed.execute(command(r#"{ "type": "createConcept", "kind": "BusinessActor", "name": "Supplier", "folder": null }"#)).unwrap();
    let Outcome::Id(supplier) = &out else { panic!("{out:?}") };
    assert_eq!(serde_json::to_value(&out).unwrap(), serde_json::json!(supplier));
    assert_eq!(ed.history().undo.as_deref(), Some("New Business Actor"));

    let view = ed.model().diagrams().next().unwrap().common.id.clone();
    let json = format!(r#"{{ "type": "addToView", "parent": "{view}", "element": "{supplier}", "x": 40, "y": 400, "relation": null }}"#);
    let out = ed.execute(command(&json)).unwrap();
    let value = serde_json::to_value(&out).unwrap();
    assert_eq!(value["concept"], serde_json::Value::Null);
    assert!(value["diagram"].as_str().unwrap().starts_with("id-"));

    let figure = value["diagram"].as_str().unwrap();
    let json = format!(r#"{{ "type": "setBounds", "changes": [{{ "id": "{figure}", "x": 60, "y": 420, "width": 120, "height": 55 }}] }}"#);
    let out = ed.execute(command(&json)).unwrap();
    assert_eq!(serde_json::to_value(&out).unwrap(), serde_json::Value::Null);
    assert_eq!(ed.history().undo.as_deref(), Some("Move"));
}

#[test]
fn one_gesture_is_one_step_a_label_expression_for_several_figures() {
    let mut ed = editor();
    let figures: Vec<String> = ed.model().diagrams().next().unwrap().children.iter().take(3).map(|o| o.common.id.clone()).collect();
    ed.execute(Command::SetFeature { ids: figures.clone(), name: "labelExpression".into(), value: Some("${name}".into()) }).unwrap();
    assert_eq!(ed.history().undo.as_deref(), Some("Label Expression"));
    ed.undo();
    assert_eq!(ed.history().undo, None, "all three in one undo step");
}

#[test]
fn a_property_edit_naming_a_value_that_changed_meanwhile_is_refused() {
    let mut ed = editor();
    let id = id_of(&ed, "Customer");
    ed.set_properties(&id, vec![Property { key: Some("Owner".into()), value: Some("Anna".into()) }]).unwrap();
    let seen = Property { key: Some("Owner".into()), value: Some("Anna".into()) };

    // Someone else changes the value; the edit that saw "Anna" no longer applies.
    ed.set_property_value(&id, 0, "Bob").unwrap();
    let stale = Command::SetPropertyValue { id: id.clone(), index: 0, value: "Carla".into(), expected: Some(seen.clone()) };
    assert_eq!(ed.execute(stale), Err(EditError::Changed { id: id.clone() }));
    assert_eq!(ed.properties(&id).unwrap()[0].value.as_deref(), Some("Bob"));

    // With the current value it goes through.
    let current = Property { key: Some("Owner".into()), value: Some("Bob".into()) };
    ed.execute(Command::SetPropertyValue { id: id.clone(), index: 0, value: "Carla".into(), expected: Some(current.clone()) }).unwrap();
    assert_eq!(ed.execute(Command::RemoveProperties { id: id.clone(), indices: vec![0], expected: Some(vec![current]) }), Err(EditError::Changed { id }));
}

#[test]
fn errors_explain_themselves_in_json() {
    let mut ed = editor();
    let err = ed.execute(command(r#"{ "type": "rename", "id": "no-such-id", "name": "x" }"#)).unwrap_err();
    assert_eq!(serde_json::to_value(&err).unwrap(), serde_json::json!({ "error": "not-found", "id": "no-such-id" }));
}

#[test]
fn ops_are_serialisable() {
    let element = Element { common: Common { id: "id-1".into(), name: Some("A".into()), ..Default::default() }, kind: "BusinessActor".into() };
    let ops = vec![
        Op::InsertItem { folder: "id-f".into(), index: None, item: Item::Element(Box::new(element)) },
        Op::SetName { id: "id-1".into(), name: Some("B".into()) },
        Op::SetBounds { id: "id-o".into(), bounds: Some(Bounds { x: 1, y: 2, width: 3, height: 4 }) },
    ];
    let json = serde_json::to_string(&ops).unwrap();
    assert!(json.contains(r#""op":"setName""#), "{json}");
    assert_eq!(serde_json::from_str::<Vec<Op>>(&json).unwrap(), ops);
}

/// One example per command type, so a new command without serde support fails here. The match is
/// exhaustive: adding a variant without an example does not compile.
#[test]
fn every_command_type_survives_json() {
    let s = |v: &str| v.to_string();
    let samples = vec![
        Command::CreateElement {
            parent: s("v"),
            kind: s("BusinessActor"),
            name: s("n"),
            x: 1,
            y: 2,
            size: Some((120, 55)),
            relation: Some(s("CompositionRelationship")),
        },
        Command::AddToView { parent: s("v"), element: s("e"), x: 1, y: 2, relation: None },
        Command::Nest {
            parent: s("p"),
            moves: vec![archimate_core::edit::NestMove { id: s("o"), x: 1, y: 2 }],
            relations: vec![archimate_core::edit::NestRelation { child: s("o"), kind: s("AggregationRelationship") }],
        },
        Command::CreateConnection { view: s("v"), source: s("a"), target: s("b"), kind: s("ServingRelationship") },
        Command::SetBounds { changes: vec![archimate_core::edit::BoundsChange { id: s("o"), x: 1, y: 2, width: -1, height: -1 }] },
        Command::CreateBendpoint { connection: s("c"), index: 0, x: 1, y: 2 },
        Command::MoveBendpoint { connection: s("c"), index: 0, x: 1, y: 2 },
        Command::DeleteBendpoint { connection: s("c"), index: 0 },
        Command::ClearBendpoints { connection: s("c") },
        Command::SetAppearance { ids: vec![s("o")], key: s("fillColor"), value: Some(s("#ff0000")) },
        Command::DeleteFromView { view: s("v"), ids: vec![s("o")] },
        Command::Paste {
            view: s("v"),
            clip: archimate_core::edit::Clip { model: s("m"), objects: vec![], connections: vec![], concepts: vec![], profiles: vec![] },
            dx: 10,
            dy: 10,
        },
        Command::Align { ids: vec![s("a")], align: archimate_core::edit::Align::Left },
        Command::MatchSize { ids: vec![s("a")], what: archimate_core::edit::Match::Size },
        Command::Distribute { ids: vec![s("a")], horizontal: true },
        Command::DefaultSize { ids: vec![s("a")] },
        Command::Reorder { ids: vec![s("a")], order: archimate_core::edit::Order::BringToFront },
        Command::Reconnect { connection: s("c"), object: s("o"), source_end: true },
        Command::AddElementToView { parent: s("v"), element: s("e"), bounds: Bounds { x: 1, y: 2, width: -1, height: -1 } },
        Command::AddRelationshipToView { relationship: s("r"), source: s("a"), target: s("b") },
        Command::DeleteDiagramComponent { id: s("o") },
        Command::CreateGroup { parent: s("v"), x: 1, y: 2, width: -1, height: -1 },
        Command::CreateNote { parent: s("v"), x: 1, y: 2, width: -1, height: -1, text: s("t") },
        Command::CreateLegend { parent: s("v"), x: 1, y: 2, width: -1, height: -1 },
        Command::SetLegendOptions { ids: vec![s("n")], options: Default::default() },
        Command::SetNoteText { id: s("o"), text: s("t") },
        Command::CreatePlainConnection { source: s("a"), target: s("b") },
        Command::CreateElementAndConnection { parent: s("v"), kind: s("BusinessRole"), x: 1, y: 2, source: s("a"), relationship: s("AssignmentRelationship") },
        Command::PasteFormat {
            format: archimate_core::edit::FormatSource {
                kind: s("element"),
                element: Some(s("BusinessActor")),
                attrs: vec![(s("fillColor"), s("#ff0000"))],
                features: vec![(s("gradient"), s("1"))],
            },
            target: s("o"),
        },
        Command::SetConnectionRouter { view: s("v"), manhattan: true },
        Command::PasteSpecial {
            view: s("v"),
            clip: archimate_core::edit::Clip { model: s("m"), objects: vec![], connections: vec![], concepts: vec![], profiles: vec![] },
            dx: 0,
            dy: 0,
        },
        Command::DropOnView {
            parent: s("v"),
            items: vec![s("e"), s("r")],
            x: 1,
            y: 2,
            connections: true,
            relations: vec![NestRelation { child: s("e"), kind: s("CompositionRelationship") }],
        },
        Command::ResetAspectRatio { ids: vec![s("o")] },
        Command::SetFigureImage { ids: vec![s("o")], path: Some(s("images/a.png")), image: Some(NewImage { path: s("images/a.png"), bytes: vec![137, 80] }) },
        Command::CreateConcept { kind: s("Goal"), name: s("g"), folder: None },
        Command::CreateRelationship { kind: s("InfluenceRelationship"), name: s(""), source: s("a"), target: s("b"), folder: Some(s("f")) },
        Command::SetRelationshipEnd { relationship: s("r"), concept: s("e"), source_end: false },
        Command::CreateView { name: s("v"), folder: None },
        Command::GenerateView { query: Default::default(), name: s("v"), viewpoint: s("") },
        Command::CreateFolder { parent: s("f"), name: s("n") },
        Command::MoveToFolder { id: s("e"), folder: s("f") },
        Command::DeleteFromModel { ids: vec![s("e")] },
        Command::DeleteView { id: s("v") },
        Command::DeleteFolder { id: s("f") },
        Command::Duplicate { ids: vec![s("e"), s("v")] },
        Command::ChangeSpecializations {
            specializations: vec![Specialization { id: None, name: s("VIP"), concept_type: s("BusinessActor"), image_path: Some(s("images/a.png")) }],
            images: vec![NewImage { path: s("images/a.png"), bytes: vec![137, 80] }],
            known: Some(vec![s("p")]),
        },
        Command::DeleteModelObjects { ids: vec![s("e"), s("v"), s("f")] },
        Command::MoveItemsToFolder { ids: vec![s("e"), s("f")], folder: s("g") },
        Command::ChangeType { ids: vec![s("e")], kind: s("Goal"), convert: Some(vec![s("r")]), note: true },
        Command::Rename { id: s("e"), name: s("n") },
        Command::SetDocumentation { id: s("e"), text: s("t") },
        Command::SetPurpose { text: s("t") },
        Command::SetViewpoint { view: s("v"), viewpoint: s("layered") },
        Command::AddProperty { id: s("e"), index: Some(0), key: s("k"), value: s("v") },
        Command::RemoveProperties { id: s("e"), indices: vec![0], expected: Some(vec![Property::default()]) },
        Command::SetPropertyKey { id: s("e"), index: 0, key: s("k"), expected: None },
        Command::SetPropertyValue { id: s("e"), index: 0, value: s("v"), expected: Some(Property::default()) },
        Command::MoveProperty { id: s("e"), from: 0, to: 1, expected: None },
        Command::SetProperties { id: s("e"), properties: vec![Property { key: Some(s("k")), value: None }] },
        Command::SetAttribute { id: s("o"), key: s("accessType"), value: None },
        Command::SetFeature { ids: vec![s("a"), s("b")], name: s("nameVisible"), value: Some(s("false")) },
        Command::Replace { query: FindQuery { text: s("a"), whole_word: true, ..Default::default() }, replacement: s("b"), ids: None },
        Command::SetSpecialization { ids: vec![s("e")], specialization: Some(s("p")) },
        Command::SetAttributes { ids: vec![s("r1"), s("r2")], key: s("accessType"), value: Some(s("1")) },
        Command::Restore { reverts: 12, command: Box::new(Command::Rename { id: s("e"), name: s("n") }) },
        Command::ApplyPatch {
            label: s("Script"),
            patch: Patch {
                ops: vec![Op::SetProperties { id: s("e"), properties: vec![] }],
                before: vec![Op::SetProperties { id: s("e"), properties: vec![] }],
            },
        },
    ];
    let mut types = std::collections::BTreeSet::new();
    for c in &samples {
        let json = serde_json::to_value(c).unwrap();
        types.insert(json["type"].as_str().unwrap().to_string());
        assert_eq!(&serde_json::from_value::<Command>(json.clone()).unwrap(), c, "{json}");
        // Exhaustive on purpose (see the doc comment).
        match c {
            Command::CreateElement { .. }
            | Command::AddToView { .. }
            | Command::Nest { .. }
            | Command::CreateConnection { .. }
            | Command::SetBounds { .. }
            | Command::CreateBendpoint { .. }
            | Command::MoveBendpoint { .. }
            | Command::DeleteBendpoint { .. }
            | Command::ClearBendpoints { .. }
            | Command::SetAppearance { .. }
            | Command::DeleteFromView { .. }
            | Command::Paste { .. }
            | Command::Align { .. }
            | Command::MatchSize { .. }
            | Command::Distribute { .. }
            | Command::DefaultSize { .. }
            | Command::Reorder { .. }
            | Command::Reconnect { .. }
            | Command::AddElementToView { .. }
            | Command::AddRelationshipToView { .. }
            | Command::DeleteDiagramComponent { .. }
            | Command::CreateGroup { .. }
            | Command::CreateNote { .. }
            | Command::CreateLegend { .. }
            | Command::SetLegendOptions { .. }
            | Command::SetNoteText { .. }
            | Command::CreatePlainConnection { .. }
            | Command::CreateElementAndConnection { .. }
            | Command::PasteFormat { .. }
            | Command::SetConnectionRouter { .. }
            | Command::PasteSpecial { .. }
            | Command::DropOnView { .. }
            | Command::ResetAspectRatio { .. }
            | Command::SetFigureImage { .. }
            | Command::CreateConcept { .. }
            | Command::CreateRelationship { .. }
            | Command::SetRelationshipEnd { .. }
            | Command::CreateView { .. }
            | Command::GenerateView { .. }
            | Command::CreateFolder { .. }
            | Command::MoveToFolder { .. }
            | Command::DeleteFromModel { .. }
            | Command::DeleteView { .. }
            | Command::DeleteFolder { .. }
            | Command::Duplicate { .. }
            | Command::ChangeSpecializations { .. }
            | Command::DeleteModelObjects { .. }
            | Command::MoveItemsToFolder { .. }
            | Command::ChangeType { .. }
            | Command::Rename { .. }
            | Command::SetDocumentation { .. }
            | Command::SetPurpose { .. }
            | Command::SetViewpoint { .. }
            | Command::AddProperty { .. }
            | Command::RemoveProperties { .. }
            | Command::SetPropertyKey { .. }
            | Command::SetPropertyValue { .. }
            | Command::MoveProperty { .. }
            | Command::SetProperties { .. }
            | Command::SetAttribute { .. }
            | Command::SetFeature { .. }
            | Command::Replace { .. }
            | Command::SetSpecialization { .. }
            | Command::SetAttributes { .. }
            | Command::Restore { .. }
            | Command::ApplyPatch { .. } => {}
        }
    }
    assert_eq!(types.len(), samples.len(), "one sample per type");
    // The TypeScript union generated for the UI (backlog 51) names the same types; regenerate it
    // with `cargo test -p archimate-core --features ts` when this fails.
    let ts = include_str!("../../../web/src/generated/Command.ts");
    for t in &types {
        assert!(ts.contains(&format!("\"type\": \"{t}\"")), "web/src/generated/Command.ts lacks {t}");
    }
}
