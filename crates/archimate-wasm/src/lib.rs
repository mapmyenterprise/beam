//! JS-facing API. Data crosses the boundary as plain JS objects via serde-wasm-bindgen;
//! the model itself stays on the Rust side behind [`ArchiModel`], which wraps the core
//! [`Editor`] (every change is an undoable command).

use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use archimate_core::catalog;
use archimate_core::edit::{EditError, Editor};
use archimate_core::rules;
use std::collections::HashMap;

use archimate_core::graph_query;
use archimate_core::import_review::{ImportSource, ReviewError};
use archimate_core::query;
use archimate_core::snap;
use archimate_core::sync::{ServerMsg, SyncClient};
use archimate_core::tree;
use archimate_core::view::{render_view, render_view_indexed, Preview};
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds};

fn to_js<T: Serialize>(value: &T) -> Result<JsValue, JsError> {
    // Plain objects instead of ES Maps, so the TS side can use normal property access.
    let ser = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
    value.serialize(&ser).map_err(|e| JsError::new(&e.to_string()))
}

/// As [`to_js`], with `None` as `null` (not `undefined`), as the types generated for the sync
/// reports say (`T | null`).
fn to_js_nulls<T: Serialize>(value: &T) -> Result<JsValue, JsError> {
    let ser = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true).serialize_missing_as_null(true);
    value.serialize(&ser).map_err(|e| JsError::new(&e.to_string()))
}

/// How the CSV files of an export are written.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Csv {
    delimiter: Option<String>,
    prefix: String,
    encoding: String,
    strip_newlines: bool,
    excel_compatible: bool,
}

impl Csv {
    /// File names and contents, one per table.
    fn files(self, tables: &[archimate_core::tables::Table]) -> Vec<(String, Vec<u8>)> {
        let options = archimate_core::csv::CsvOptions {
            delimiter: self.delimiter.and_then(|d| d.chars().next()).unwrap_or(','),
            prefix: self.prefix,
            bom: self.encoding == "UTF-8 BOM",
            strip_newlines: self.strip_newlines,
            excel_compatible: self.excel_compatible,
        };
        let ansi = self.encoding == "Windows-1252";
        archimate_core::csv::tables_to_csv(tables, &options)
            .into_iter()
            .map(|(name, text)| (name, if ansi { archimate_core::csv::encode_windows_1252(&text) } else { text.into_bytes() }))
            .collect()
    }
}

/// A table from `rows` as JSON: one list of texts and numbers per row.
fn rows_table(name: &str, headers: Vec<String>, rows: &str) -> Result<archimate_core::tables::Table, JsError> {
    use archimate_core::tables::{Cell, Table};
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Whole(i64),
        Decimal(f64),
        Text(String),
    }
    let rows: Vec<Vec<Value>> = serde_json::from_str(rows).map_err(|e| JsError::new(&e.to_string()))?;
    let cell = |v| match v {
        Value::Whole(n) => Cell::Number(n),
        Value::Decimal(n) => Cell::Decimal(n),
        Value::Text(s) => Cell::Text(s),
    };
    let rows = rows.into_iter().map(|row| row.into_iter().map(cell).collect()).collect();
    Ok(Table { name: name.into(), headers, rows })
}

/// Long lists of rows go to JS as JSON text: `JSON.parse` makes the objects several times faster
/// than setting each field across the boundary.
fn to_json<T: Serialize>(value: &T) -> Result<String, JsError> {
    serde_json::to_string(value).map_err(|e| JsError::new(&e.to_string()))
}

fn from_js<T: serde::de::DeserializeOwned>(value: JsValue) -> Result<T, JsError> {
    serde_wasm_bindgen::from_value(value).map_err(|e| JsError::new(&e.to_string()))
}

/// Edit errors reach JS as `Error` objects whose message is JSON, e.g.
/// `{"error":"not-allowed","violation":{"reason":"junction-mixed-types",...}}`, so the UI can
/// explain *why*.
fn edit_err(e: EditError) -> JsError {
    JsError::new(&serde_json::to_string(&e).unwrap_or_else(|_| e.to_string()))
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = Date)]
    fn now() -> f64;
}

/// Runs when the module loads: a Rust panic is logged with its message and place (backlog 51); the
/// UI then stops editing (`ModelSession`, `RuntimeError`).
#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

/// The browser's clock for the transaction log (the core has none).
fn clock() -> i64 {
    now() as i64
}

fn editor(model: archimate_core::Model, seed: u64) -> Editor {
    let mut editor = Editor::new(model, seed);
    editor.set_clock(clock);
    editor
}

#[derive(Serialize)]
struct Summary {
    id: String,
    name: String,
    version: Option<String>,
    elements: usize,
    relationships: usize,
    views: usize,
}

#[derive(Serialize)]
struct IssueView {
    #[serde(flatten)]
    issue: rules::Issue,
    source_name: String,
    target_name: String,
}

#[derive(Deserialize)]
struct BoundsChange {
    id: String,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(Deserialize)]
struct NestMove {
    id: String,
    x: i32,
    y: i32,
}

#[derive(Deserialize)]
struct NestRelation {
    child: String,
    kind: String,
}

#[derive(Serialize)]
struct NestOption {
    element: String,
    kinds: Vec<&'static str>,
}

#[wasm_bindgen]
pub struct ArchiModel {
    editor: Editor,
    /// Live collaboration (backlog 19): the sync state when the model is shared through a server
    /// (`docs/architecture/collaboration-client.md`).
    sync: Option<SyncClient>,
}

// ── live collaboration (backlog 19.1, 19.3, 19.6; docs/architecture/collaboration-client.md) ──

#[wasm_bindgen]
impl ArchiModel {
    /// A shared model: empty until the server's `snapshot` arrives (`syncJoin`, then
    /// `syncReceive`). `seed`: crypto-random bits, as for the other constructors.
    #[wasm_bindgen(js_name = forCollaboration)]
    pub fn for_collaboration(seed: u64) -> ArchiModel {
        let mut ids = archimate_core::edit::IdGen::new(seed);
        let model = archimate_core::edit::empty_model(&mut ids, None);
        let mut editor = editor(model, seed.rotate_left(17));
        let sync = SyncClient::new(&mut editor, seed.rotate_left(41), None);
        ArchiModel { editor, sync: Some(sync) }
    }

    /// Is this model shared through a server?
    #[wasm_bindgen(js_name = isShared)]
    pub fn is_shared(&self) -> bool {
        self.sync.is_some()
    }

    /// The `join` message (JSON) for model `modelId`, to send first on every new connection.
    #[wasm_bindgen(js_name = syncJoin)]
    pub fn sync_join(&mut self, model_id: &str) -> Result<String, JsError> {
        Ok(self.need_sync()?.join(model_id))
    }

    /// A message from the server (the WebSocket's text, JSON): `SyncReport` with the change for
    /// the listeners, `reload`, the messages to send now, notices and the status.
    #[wasm_bindgen(js_name = syncReceive)]
    pub fn sync_receive(&mut self, message: &str) -> Result<JsValue, JsError> {
        let msg: ServerMsg = serde_json::from_str(message).map_err(|e| JsError::new(&format!("server message: {e}")))?;
        let sync = self.sync.as_mut().ok_or_else(|| JsError::new("not a shared model"))?;
        to_js_nulls(&sync.receive(&mut self.editor, msg))
    }

    /// After every local change (a command, undo, redo): `SyncReport` with the messages to send.
    #[wasm_bindgen(js_name = syncFlush)]
    pub fn sync_flush(&mut self) -> Result<JsValue, JsError> {
        let sync = self.sync.as_mut().ok_or_else(|| JsError::new("not a shared model"))?;
        to_js_nulls(&sync.flush(&mut self.editor))
    }

    /// The connection closed: edits are kept and sent again after the next `syncJoin`.
    #[wasm_bindgen(js_name = syncDisconnected)]
    pub fn sync_disconnected(&mut self) -> Result<(), JsError> {
        self.need_sync()?.disconnected();
        Ok(())
    }

    /// `SyncState`: `{ status, version, pending }`.
    #[wasm_bindgen(js_name = syncState)]
    pub fn sync_state(&self) -> Result<JsValue, JsError> {
        to_js_nulls(&self.sync.as_ref().ok_or_else(|| JsError::new("not a shared model"))?.state())
    }
}

/// A planned import (backlog 61), made by `planImport…` of the open model. It holds the file, not the
/// open model; free it after use.
#[wasm_bindgen]
pub struct ImportReview(archimate_core::import_review::ImportReview);

#[wasm_bindgen]
impl ImportReview {
    /// `ImportPlan` as JSON text.
    pub fn plan(&self) -> Result<String, JsError> {
        to_json(self.0.plan())
    }
}

/// Two versions of a model made into one (backlog 177), by `ArchiModel.mergeVersions`. It holds the
/// result, not the versions; free it after use.
#[wasm_bindgen]
pub struct MergedVersions(archimate_core::merge3::Merged);

#[wasm_bindgen]
impl MergedVersions {
    /// `MergePlan` as JSON text. `ours`: the version it was merged into.
    pub fn plan(&self, ours: &ArchiModel) -> Result<String, JsError> {
        to_json(&self.0.plan(ours.editor.model()))
    }

    /// The merge as a change of `ours` (a `Patch` as JSON text) for `applyChanges`.
    pub fn changes(&self, ours: &ArchiModel) -> Result<String, JsError> {
        to_json(&self.0.changes(ours.editor.model()))
    }
}

/// `ReviewError` as JSON, as [`edit_err`].
fn review_err(e: ReviewError) -> JsError {
    match e {
        ReviewError::Refused(e) => edit_err(e),
        e => JsError::new(&serde_json::to_string(&e).unwrap_or_else(|_| e.to_string())),
    }
}

/// A file that is not what it should be.
fn unreadable(e: impl std::fmt::Display) -> JsError {
    review_err(ReviewError::Import { message: e.to_string() })
}

impl ArchiModel {
    fn plan_import(&mut self, source: ImportSource, options: JsValue) -> Result<ImportReview, JsError> {
        self.editor.review_import(source, from_js(options)?).map(ImportReview).map_err(review_err)
    }

    fn render(&self, view_id: &str, preview: &HashMap<String, Preview>) -> Result<JsValue, JsError> {
        let at = self.editor.indexed();
        let diagram = at.diagram(view_id).ok_or_else(|| JsError::new(&format!("no view with id {view_id}")))?;
        to_js(&render_view_indexed(at, diagram, preview))
    }

    fn need_sync(&mut self) -> Result<&mut SyncClient, JsError> {
        self.sync.as_mut().ok_or_else(|| JsError::new("not a shared model"))
    }
}

#[wasm_bindgen]
impl ArchiModel {
    /// Parse the XML content of an (uncompressed) `.archimate` file. `seed` feeds the id
    /// generator (pass crypto-random bits from JS).
    #[wasm_bindgen(js_name = fromXml)]
    pub fn from_xml(xml: &str, seed: u64) -> Result<ArchiModel, JsError> {
        let model = from_archimate_xml(xml).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(ArchiModel { sync: None, editor: editor(model, seed) })
    }

    /// A new empty model as Archi creates it (nine top-level folders, no views).
    #[wasm_bindgen(js_name = newModel)]
    pub fn new_model(name: &str, seed: u64) -> ArchiModel {
        let mut ids = archimate_core::edit::IdGen::new(seed);
        let model = archimate_core::edit::empty_model(&mut ids, Some(name).filter(|n| !n.is_empty()));
        ArchiModel { sync: None, editor: editor(model, seed.rotate_left(17)) }
    }

    // ── scripting (jArchi API in web/src/jarchi) ──

    /// All relationship types (EClass names), in Archi's order.
    #[wasm_bindgen(js_name = relationshipTypes)]
    pub fn relationship_types() -> Vec<String> {
        rules::RELATIONSHIPS.iter().map(|s| s.to_string()).collect()
    }

    /// Type-level check (jArchi `$.model.isAllowedRelationship`), EClass names.
    #[wasm_bindgen(js_name = isAllowed)]
    pub fn is_allowed(source_kind: &str, target_kind: &str, relationship_kind: &str) -> bool {
        rules::is_allowed(source_kind, target_kind, relationship_kind)
    }

    /// Every object a jArchi proxy can wrap, in Archi's `eAllContents` order.
    pub fn snapshot(&self) -> Result<JsValue, JsError> {
        to_js(&archimate_core::script::snapshot(self.editor.model()))
    }

    #[wasm_bindgen(js_name = createConcept)]
    pub fn create_concept(&mut self, kind: &str, name: &str, folder: Option<String>) -> Result<String, JsError> {
        self.editor.create_concept(kind, name, folder.as_deref()).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = createRelationship)]
    pub fn create_relationship(&mut self, kind: &str, name: &str, source: &str, target: &str, folder: Option<String>) -> Result<String, JsError> {
        self.editor.create_relationship(kind, name, source, target, folder.as_deref()).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = createView)]
    pub fn create_view(&mut self, name: &str, folder: Option<String>) -> Result<String, JsError> {
        self.editor.create_view(name, folder.as_deref()).map_err(edit_err)
    }

    /// New Group (Archi's palette defaults); bounds relative to `parent`, -1 = default size.
    #[wasm_bindgen(js_name = createGroup)]
    pub fn create_group(&mut self, parent: &str, x: i32, y: i32, width: i32, height: i32) -> Result<String, JsError> {
        self.editor.create_group(parent, x, y, width, height).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = createNote)]
    pub fn create_note(&mut self, parent: &str, x: i32, y: i32, width: i32, height: i32, text: &str) -> Result<String, JsError> {
        self.editor.create_note(parent, x, y, width, height, text).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = setNoteText)]
    pub fn set_note_text(&mut self, id: &str, text: &str) -> Result<(), JsError> {
        self.editor.set_note_text(id, text).map_err(edit_err)
    }

    /// Plain connection (no relationship), e.g. from a note to an element.
    #[wasm_bindgen(js_name = createPlainConnection)]
    pub fn create_plain_connection(&mut self, source: &str, target: &str) -> Result<String, JsError> {
        self.editor.create_plain_connection(source, target).map_err(edit_err)
    }

    /// Set a relationship's source or target concept (jArchi `rel.source = x`), updating views.
    #[wasm_bindgen(js_name = setRelationshipEnd)]
    pub fn set_relationship_end(&mut self, relationship: &str, concept: &str, source_end: bool) -> Result<(), JsError> {
        match self.editor.set_relationship_end(relationship, concept, source_end) {
            Err(archimate_core::edit::EditError::Empty) => Ok(()),
            r => r.map_err(edit_err),
        }
    }

    /// Copy diagram objects (Archi's CopySnapshot): a plain-data clip the UI keeps.
    pub fn copy(&self, ids: Vec<String>) -> Result<JsValue, JsError> {
        to_js(&self.editor.copy(&ids).map_err(edit_err)?)
    }

    /// Paste a clip onto a view, moved by (dx, dy); one undo step. Returns the new top-level ids.
    pub fn paste(&mut self, view: &str, clip: JsValue, dx: i32, dy: i32) -> Result<Vec<String>, JsError> {
        let clip: archimate_core::edit::Clip = serde_wasm_bindgen::from_value(clip)?;
        self.editor.paste(view, &clip, dx, dy).map_err(edit_err)
    }

    /// Move the source (`source_end`) or target end of a connection to another diagram object.
    /// ArchiMate connections change the relationship and every view showing it (as Archi).
    pub fn reconnect(&mut self, connection: &str, object: &str, source_end: bool) -> Result<(), JsError> {
        self.editor.reconnect(connection, object, source_end).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = createFolder)]
    pub fn create_folder(&mut self, parent: &str, name: &str) -> Result<String, JsError> {
        self.editor.create_folder(parent, name).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = moveToFolder)]
    pub fn move_to_folder(&mut self, id: &str, folder: &str) -> Result<(), JsError> {
        self.editor.move_to_folder(id, folder).map_err(edit_err)
    }

    /// Element on a view or into a diagram object, no ARM; bounds relative, -1 = default size.
    #[wasm_bindgen(js_name = addElementToView)]
    pub fn add_element_to_view(&mut self, parent: &str, element: &str, x: i32, y: i32, width: i32, height: i32) -> Result<String, JsError> {
        self.editor.add_element_to_view(parent, element, Bounds { x, y, width, height }).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = addRelationshipToView)]
    pub fn add_relationship_to_view(&mut self, relationship: &str, source: &str, target: &str) -> Result<String, JsError> {
        self.editor.add_relationship_to_view(relationship, source, target).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = deleteView)]
    pub fn delete_view(&mut self, id: &str) -> Result<(), JsError> {
        self.editor.delete_view(id).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = deleteFolder)]
    pub fn delete_folder(&mut self, id: &str) -> Result<(), JsError> {
        self.editor.delete_folder(id).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = deleteDiagramComponent)]
    pub fn delete_diagram_component(&mut self, id: &str) -> Result<(), JsError> {
        self.editor.delete_diagram_component(id).map_err(edit_err)
    }

    /// `[{ key, value }]` replaces the list; no-op if unchanged.
    #[wasm_bindgen(js_name = setProperties)]
    pub fn set_properties(&mut self, id: &str, properties: JsValue) -> Result<(), JsError> {
        #[derive(Deserialize)]
        struct P {
            key: Option<String>,
            value: Option<String>,
        }
        let list: Vec<P> = serde_wasm_bindgen::from_value(properties)?;
        let props =
            list.into_iter().map(|p| archimate_core::Property { key: p.key.filter(|k| !k.is_empty()), value: p.value.filter(|v| !v.is_empty()) }).collect();
        match self.editor.set_properties(id, props) {
            Err(archimate_core::edit::EditError::Empty) => Ok(()),
            r => r.map_err(edit_err),
        }
    }

    /// Set (or with `undefined` remove) a stored attribute such as `fillColor` or `accessType`.
    #[wasm_bindgen(js_name = setAttribute)]
    pub fn set_attribute(&mut self, id: &str, key: &str, value: Option<String>) -> Result<(), JsError> {
        self.editor.set_attribute(id, key, value.as_deref()).map_err(edit_err)
    }

    /// Run one command (backlog 46; the types are in web/src/commands.ts): `{ type, ...fields }` in,
    /// the outcome out (`undefined`, an id, ids, or created `{ concept, diagram }` pairs). One
    /// undo step. Errors are `EditError` JSON, as for the other edits.
    pub fn execute(&mut self, command: JsValue) -> Result<JsValue, JsError> {
        let command: archimate_core::edit::Command = from_js(command)?;
        let outcome = self.editor.execute(command).map_err(edit_err)?;
        to_js(&outcome)
    }

    /// The model's version: the number of the last logged change (backlog 47).
    pub fn version(&self) -> f64 {
        self.editor.version() as f64
    }

    /// What changed after `version` (backlog 48): `[{ seq, kind, label, touched }]`, oldest first.
    #[wasm_bindgen(js_name = changesSince)]
    pub fn changes_since(&self, version: f64) -> Result<JsValue, JsError> {
        to_js(&self.editor.changes_since(version as u64))
    }

    /// Who the following changes are logged for.
    #[wasm_bindgen(js_name = setAuthor)]
    pub fn set_author(&mut self, author: &str) {
        self.editor.set_author(author);
    }

    /// The transaction log as a JSON file (`beamFormat` 1).
    #[wasm_bindgen(js_name = exportLog)]
    pub fn export_log(&self) -> String {
        self.editor.export_log()
    }

    /// Change history of one object (backlog 24): `HistoryEntry[]`, newest first.
    #[wasm_bindgen(js_name = objectHistory)]
    pub fn object_history(&self, id: &str) -> Result<JsValue, JsError> {
        to_js(&self.editor.object_history(id))
    }

    /// A view as it was after version `seq` (`RenderView`); `null` when the log does not reach
    /// back that far or the view did not exist then.
    #[wasm_bindgen(js_name = renderViewAt)]
    pub fn render_view_at(&self, view_id: &str, seq: f64) -> Result<JsValue, JsError> {
        let Some(m) = self.editor.model_at(seq as u64) else { return Ok(JsValue::NULL) };
        let shown = m.diagrams().find(|d| d.common.id == view_id).map(|d| render_view(&m, d));
        shown.map_or(Ok(JsValue::NULL), |v| to_js(&v))
    }

    // ── comparing two states (backlog 59) ──

    /// What is different from `before` to `after` (`Comparison` as JSON text). `anyway`: list the
    /// changes also of two models with (nearly) nothing in common. Neither model is changed.
    pub fn compare(before: &ArchiModel, after: &ArchiModel, anyway: bool) -> Result<String, JsError> {
        to_json(&archimate_core::compare::compare(before.editor.model(), after.editor.model(), anyway))
    }

    /// Merge what `ours` and `theirs` made of `base` (backlog 177); none of them is changed.
    /// `decisions`: `MergeDecisions` as JSON text. The error `different-models` (JSON): they are not
    /// versions of one model.
    #[wasm_bindgen(js_name = mergeVersions)]
    pub fn merge_versions(base: &ArchiModel, ours: &ArchiModel, theirs: &ArchiModel, decisions: &str) -> Result<MergedVersions, JsError> {
        let decisions = serde_json::from_str(decisions).map_err(|e| JsError::new(&e.to_string()))?;
        let [base, ours, theirs] = [base, ours, theirs].map(|m| m.editor.model());
        let merged = archimate_core::merge3::merge(base, ours, theirs, &decisions).map_err(|_| JsError::new(r#"{"error":"different-models"}"#))?;
        Ok(MergedVersions(merged))
    }

    /// This model as it was after version `version`, as a model of its own to read (free it after
    /// use); `undefined` when the log does not reach back that far.
    #[wasm_bindgen(js_name = modelAt)]
    pub fn model_at(&self, version: f64) -> Option<ArchiModel> {
        let model = self.editor.model_at(version as u64)?;
        Some(ArchiModel { sync: None, editor: editor(model, 1) })
    }

    /// The oldest version `modelAt` can give: the state when the model was opened, unless the log
    /// begins later.
    #[wasm_bindgen(js_name = firstVersion)]
    pub fn first_version(&self) -> f64 {
        self.editor.first_version() as f64
    }

    /// The version last saved to a file (the one opened counts as saved); `undefined` when it is not
    /// known any more.
    #[wasm_bindgen(js_name = savedVersion)]
    pub fn saved_version(&self) -> Option<f64> {
        self.editor.saved_version().map(|v| v as f64)
    }

    /// What was changed since this model was opened (a `Patch` as JSON text), `undefined` = nothing:
    /// what a script did to the copy in its worker (story 50).
    pub fn changes(&self) -> Result<Option<String>, JsError> {
        self.editor.changes().map(|patch| to_json(&patch)).transpose()
    }

    /// Make the changes a script did to its copy of the model `model` (its id): `changes` of that copy,
    /// which can be anything and is checked. They go into the model as it is now, one undo step
    /// labelled `label`, also in a shared model. Returns how many objects were left out because they, or
    /// what they need, were deleted meanwhile. Errors are `EditError` JSON: `changed` when another model
    /// is open now, `invalid-patch`, `too-large` when a shared model's server does not take it.
    #[wasm_bindgen(js_name = applyChanges)]
    pub fn apply_changes(&mut self, changes: &str, label: &str, model: &str) -> Result<usize, JsError> {
        let patch = archimate_core::edit::Patch::from_json(changes).map_err(edit_err)?;
        self.editor.apply_changes(label, model, patch).map_err(edit_err)
    }

    /// Go back to a release (story 56): `bytes` is the `.archimate` file kept of this model. One undo
    /// step labelled `label`; `false`: the model is in that state already. Errors are `EditError` JSON.
    #[wasm_bindgen(js_name = restoreState)]
    pub fn restore_state(&mut self, bytes: &[u8], label: &str) -> Result<bool, JsError> {
        let state = archimate_core::archive::load(bytes).map_err(|e| JsError::new(&e.to_string()))?;
        self.editor.restore_state(label, state).map_err(edit_err)
    }

    // ── exchange formats ──

    /// Archi's Open Exchange Format export. `folders` = organizations; `lang` = xml:lang.
    #[wasm_bindgen(js_name = exportOef)]
    pub fn export_oef(&self, folders: bool, lang: Option<String>) -> String {
        let opts = archimate_core::oef::OefExportOptions { folders, lang: lang.filter(|l| !l.is_empty()) };
        archimate_core::oef::export_oef(self.editor.model(), &opts)
    }

    /// Archi's Open Exchange Format import: always a new model. Errors carry Archi's text.
    #[wasm_bindgen(js_name = fromOef)]
    pub fn from_oef(xml: &str, seed: u64) -> Result<ArchiModel, JsError> {
        let mut ids = archimate_core::edit::IdGen::new(seed);
        let model = archimate_core::oef::import_oef(xml, &mut ids).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(ArchiModel { sync: None, editor: editor(model, seed.rotate_left(29)) })
    }

    /// Table export (Archi's CSV and Beam's tables, CSV or Excel): `[{ name, data: Uint8Array }]`.
    /// `request`: `{ tables: [{ table, columns?, headers? }], scope: { items, related },
    /// format: "csv" | "csv-zip" | "xlsx", csv: { delimiter, prefix, encoding: "UTF-8" |
    /// "UTF-8 BOM" | "Windows-1252", strip_newlines, excel_compatible } }`. "csv" gives one file
    /// per table; "csv-zip" and "xlsx" one file (`tables.zip`, `tables.xlsx`).
    #[wasm_bindgen(js_name = exportTables)]
    pub fn export_tables(&self, request: JsValue) -> Result<JsValue, JsError> {
        use archimate_core::tables::{self, Scope, TableSpec};
        #[derive(Deserialize)]
        struct Request {
            tables: Vec<TableSpec>,
            #[serde(default)]
            scope: Scope,
            format: String,
            #[serde(default)]
            csv: Csv,
        }
        struct Bytes(Vec<u8>);
        impl Serialize for Bytes {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_bytes(&self.0) // a Uint8Array on the JS side
            }
        }
        #[derive(Serialize)]
        struct File {
            name: String,
            data: Bytes,
        }
        let r: Request = from_js(request)?;
        let built = tables::build(self.editor.model(), &r.scope, &r.tables).map_err(|e| JsError::new(&e))?;
        if r.format == "xlsx" {
            return to_js(&[File { name: "tables.xlsx".into(), data: Bytes(archimate_core::xlsx::write_xlsx(&built)) }]);
        }
        let files = r.csv.files(&built);
        if r.format == "csv-zip" {
            return to_js(&[File { name: "tables.zip".into(), data: Bytes(tables::zip_files(&files)) }]);
        }
        to_js(&files.into_iter().map(|(name, data)| File { name, data: Bytes(data) }).collect::<Vec<_>>())
    }

    /// A table that is not one of the model's, such as the result of a graph query (story 23.2), as a CSV
    /// file: `rows` is JSON, one list of texts and numbers per row; `csv` as in [`Self::export_tables`].
    #[wasm_bindgen(js_name = rowsToCsv)]
    pub fn rows_to_csv(headers: Vec<String>, rows: &str, csv: JsValue) -> Result<Vec<u8>, JsError> {
        let table = rows_table("rows", headers, rows)?;
        Ok(from_js::<Csv>(csv)?.files(&[table]).remove(0).1)
    }

    /// The same as an Excel workbook with one sheet, `sheet` (story 28).
    #[wasm_bindgen(js_name = rowsToXlsx)]
    pub fn rows_to_xlsx(sheet: &str, headers: Vec<String>, rows: &str) -> Result<Vec<u8>, JsError> {
        Ok(archimate_core::xlsx::write_xlsx(&[rows_table(sheet, headers, rows)?]))
    }

    /// One table of the model for the SQL engine (story 28), as `tables::packed` writes it.
    #[wasm_bindgen(js_name = packedTable)]
    pub fn packed_table(&self, table: &str) -> Result<Vec<u8>, JsError> {
        archimate_core::tables::packed(self.editor.model(), table).map_err(|e| JsError::new(&e))
    }

    /// The exportable tables `{ name, columns, archi }` (the first `archi` columns are Archi's).
    #[wasm_bindgen(js_name = tableCatalogue)]
    pub fn table_catalogue() -> Result<JsValue, JsError> {
        to_js(&archimate_core::tables::TABLES)
    }

    /// Archi's CSV import into this model (one undo step). Any file may be missing. Returns the
    /// status messages; errors carry Archi's message text, or `EditError` JSON when a shared model
    /// did not take it (`too-large`).
    #[wasm_bindgen(js_name = importCsv)]
    pub fn import_csv(&mut self, elements: Option<String>, relations: Option<String>, properties: Option<String>) -> Result<Vec<String>, JsError> {
        let files = archimate_core::csv_import::CsvFiles { elements, relations, properties };
        let status = self.editor.import_csv(&files).map_err(|e| JsError::new(&e.0))?;
        Ok(status.iter().map(|s| s.message()).collect())
    }

    /// Archi's "Import Model…": merge another `.archimate` file (plain or an archive, with its
    /// images) into this model (one undo step; errors as in `importCsv`).
    #[wasm_bindgen(js_name = importModel)]
    pub fn import_model(&mut self, bytes: &[u8], update: bool, update_all: bool) -> Result<Vec<String>, JsError> {
        let imported = archimate_core::archive::load(bytes).map_err(|e| JsError::new(&e.to_string()))?;
        let opts = archimate_core::importer::ImportOptions { update, update_all };
        let status = self.editor.import_model(&imported, opts).map_err(|e| match e {
            archimate_core::importer::ImportError::Refused(e) => edit_err(e),
            e => JsError::new(&e.to_string()),
        })?;
        Ok(status.iter().map(|s| s.message()).collect())
    }

    // ── import with a review (backlog 61) ──

    /// Plan the import of another `.archimate` file (plain or an archive). Nothing changes until
    /// `applyImport`. `options`: `ReviewOptions`; fields that are left out are off. Errors of all
    /// these functions are `ReviewError` JSON.
    #[wasm_bindgen(js_name = planImportModel)]
    pub fn plan_import_model(&mut self, bytes: &[u8], options: JsValue) -> Result<ImportReview, JsError> {
        let model = archimate_core::archive::load(bytes).map_err(unreadable)?;
        self.plan_import(ImportSource::Model(model), options)
    }

    /// Plan the import of an Open Exchange file. `seed`: crypto-random bits, as for `fromOef`.
    #[wasm_bindgen(js_name = planImportOef)]
    pub fn plan_import_oef(&mut self, xml: &str, seed: u64, options: JsValue) -> Result<ImportReview, JsError> {
        let mut ids = archimate_core::edit::IdGen::new(seed);
        let model = archimate_core::oef::import_oef(xml, &mut ids).map_err(unreadable)?;
        self.plan_import(ImportSource::OpenExchange(model), options)
    }

    /// Plan the import of CSV files as for `importCsv`.
    #[wasm_bindgen(js_name = planImportCsv)]
    pub fn plan_import_csv(
        &mut self,
        elements: Option<String>,
        relations: Option<String>,
        properties: Option<String>,
        options: JsValue,
    ) -> Result<ImportReview, JsError> {
        self.plan_import(ImportSource::Csv(archimate_core::csv_import::CsvFiles { elements, relations, properties }), options)
    }

    /// The same import planned again, as a new review: with other options (a confirmed match), or on
    /// the model as it is now after the error `outdated`.
    #[wasm_bindgen(js_name = planImportAgain)]
    pub fn plan_import_again(&self, review: &ImportReview, options: JsValue) -> Result<ImportReview, JsError> {
        self.editor.review_again(&review.0, from_js(options)?).map(ImportReview).map_err(review_err)
    }

    /// What `applyImport` would do with `selection` (`ImportSelection`; fields may be left out):
    /// `ImportOutcome` as JSON text, with what does not come in because of what was rejected.
    #[wasm_bindgen(js_name = checkImport)]
    pub fn check_import(&self, review: &ImportReview, selection: JsValue) -> Result<String, JsError> {
        to_json(&self.editor.check_import(&review.0, &from_js(selection)?).map_err(review_err)?)
    }

    /// Import what `selection` takes, one undo step, also in a shared model: `ImportOutcome` as JSON
    /// text. Errors: `outdated` when an accepted change is not what the plan shows any more (nothing
    /// changed; plan again), or `EditError` JSON when a shared model did not take it (`too-large`).
    #[wasm_bindgen(js_name = applyImport)]
    pub fn apply_import(&mut self, review: &ImportReview, selection: JsValue) -> Result<String, JsError> {
        to_json(&self.editor.apply_import(&review.0, &from_js(selection)?).map_err(review_err)?)
    }

    /// The ids that were repaired in the file this model was opened from, or since then in what was
    /// imported, restored or given back by a script: `RepairedId[]` as JSON text. Each is told once.
    #[wasm_bindgen(js_name = takeRepairs)]
    pub fn take_repairs(&mut self) -> Result<String, JsError> {
        to_json(&self.editor.take_repairs())
    }

    /// Load a `.archimate` file as bytes: plain XML or Archi's ZIP archive with images.
    #[wasm_bindgen(js_name = fromBytes)]
    pub fn from_bytes(bytes: &[u8], seed: u64) -> Result<ArchiModel, JsError> {
        let model = archimate_core::archive::load(bytes).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(ArchiModel { sync: None, editor: editor(model, seed) })
    }

    /// The file to save: a ZIP archive if the model has images (as Archi), else plain XML.
    /// Archi's "New Model from Template": the `.architemplate`'s model, named "(new) …", new ids.
    #[wasm_bindgen(js_name = fromTemplate)]
    pub fn from_template(bytes: &[u8], seed: u64) -> Result<ArchiModel, JsError> {
        let mut ids = archimate_core::edit::IdGen::new(seed);
        let model = archimate_core::template::new_model(bytes, &mut ids).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(ArchiModel { sync: None, editor: editor(model, seed.rotate_left(17)) })
    }

    /// `{name, description, key_thumbnail, thumbnails}` of an `.architemplate`.
    #[wasm_bindgen(js_name = templateInfo)]
    pub fn template_info(bytes: &[u8]) -> Result<JsValue, JsError> {
        to_js(&archimate_core::template::read(bytes).map_err(|e| JsError::new(&e.to_string()))?.info)
    }

    /// One file of an `.architemplate` (e.g. its key thumbnail).
    #[wasm_bindgen(js_name = templateFile)]
    pub fn template_file(bytes: &[u8], path: &str) -> Option<Vec<u8>> {
        archimate_core::template::read(bytes).ok()?.files.remove(path)
    }

    /// Archi's "Save As Template": `thumbnails` = PNG byte arrays, the first is the key thumbnail.
    #[wasm_bindgen(js_name = saveAsTemplate)]
    pub fn save_as_template(&self, name: &str, description: &str, thumbnails: JsValue, timestamp_ms: f64, seed: u64) -> Result<Vec<u8>, JsError> {
        let thumbs: Vec<Vec<u8>> = from_js(thumbnails)?;
        let mut ids = archimate_core::edit::IdGen::new(seed);
        Ok(archimate_core::template::write(self.editor.model(), name, description, &thumbs, timestamp_ms as u64, &mut ids))
    }

    #[wasm_bindgen(js_name = toBytes)]
    pub fn to_bytes(&self) -> Vec<u8> {
        archimate_core::archive::save(self.editor.model())
    }

    /// The base of a working copy in the browser (autosave, backlog 52): like `toBytes`, but with
    /// every loaded image. `restore` reads it.
    #[wasm_bindgen(js_name = workingCopyBytes)]
    pub fn working_copy_bytes(&self) -> Vec<u8> {
        archimate_core::archive::save_with_all_images(self.editor.model())
    }

    /// The transactions after `version`, each as JSON, for the working copy's journal. Kept as
    /// text: a transaction's `ids` can be above 2^53, which a JavaScript number would round.
    #[wasm_bindgen(js_name = transactionsSince)]
    pub fn transactions_since(&self, version: f64) -> Vec<String> {
        let after = version as u64;
        self.editor.log().iter().filter(|t| t.seq > after).map(|t| serde_json::to_string(t).expect("transaction to JSON")).collect()
    }

    /// A working copy after a reload or crash: `base` (from `workingCopyBytes`) at `baseVersion`,
    /// then `log`, a JSON array of the journal's transactions in order. `saved` is the version last
    /// saved, if any. Model, log, undo and redo come back as they were.
    pub fn restore(base: &[u8], base_version: f64, log: &str, saved: Option<f64>, seed: u64) -> Result<ArchiModel, JsError> {
        let model = archimate_core::archive::load_kept(base).map_err(|e| JsError::new(&e.to_string()))?;
        let log: Vec<archimate_core::edit::LoggedTransaction> = serde_json::from_str(log).map_err(|e| JsError::new(&format!("journal: {e}")))?;
        let mut editor = Editor::restore(model, base_version as u64, &log, saved.map(|v| v as u64), seed).map_err(|e| JsError::new(&e))?;
        editor.set_clock(clock);
        Ok(ArchiModel { editor, sync: None })
    }

    /// Archive paths of all images the model holds.
    #[wasm_bindgen(js_name = imagePaths)]
    pub fn image_paths(&self) -> Vec<String> {
        self.editor.model().images.keys().cloned().collect()
    }

    /// Bytes of an image in the model (`images/…`), for display.
    pub fn image(&self, path: &str) -> Option<Vec<u8>> {
        self.editor.model().images.get(path).cloned()
    }

    #[wasm_bindgen(js_name = toXml)]
    pub fn to_xml(&self) -> String {
        to_archimate_xml(self.editor.model())
    }

    #[wasm_bindgen(js_name = markSaved)]
    pub fn mark_saved(&mut self) {
        self.editor.mark_saved();
    }

    pub fn summary(&self) -> Result<JsValue, JsError> {
        let m = self.editor.model();
        to_js(&Summary {
            id: m.common.id.clone(),
            name: m.common.name.clone().unwrap_or_default(),
            version: m.version.clone(),
            elements: m.elements().count(),
            relationships: m.relationships().count(),
            views: m.diagrams().count(),
        })
    }

    /// Model tree (folders → items) for the sidebar.
    pub fn tree(&self) -> Result<JsValue, JsError> {
        // Labels, relationship ends and unused concepts as Archi's tree shows them (story 103).
        to_js(&tree::model_tree(&self.editor))
    }

    // The tree in parts (story 54), each `TreeRow[]` as JSON text.

    /// Every folder, a folder before the folders in it, in the model's order.
    #[wasm_bindgen(js_name = treeFolders)]
    pub fn tree_folders(&self) -> Result<String, JsError> {
        to_json(&tree::folders(&self.editor))
    }

    /// The concepts and views directly in a folder, in the model's order.
    #[wasm_bindgen(js_name = treeItems)]
    pub fn tree_items(&self, folder: &str) -> Result<String, JsError> {
        to_json(&tree::items(&self.editor, folder))
    }

    /// Every view, a folder's folders before its own views.
    #[wasm_bindgen(js_name = treeViews)]
    pub fn tree_views(&self) -> Result<String, JsError> {
        to_json(&tree::views(&self.editor))
    }

    /// The rows of these folders, concepts and views, without those that are gone.
    #[wasm_bindgen(js_name = treeRows)]
    pub fn tree_rows(&self, ids: Vec<String>) -> Result<String, JsError> {
        to_json(&tree::rows(&self.editor, &ids))
    }

    /// The rows that can look different after a change (`ids`: the change's `rows`).
    #[wasm_bindgen(js_name = treeAffected)]
    pub fn tree_affected(&self, ids: Vec<String>) -> Result<String, JsError> {
        to_json(&tree::affected(&self.editor, &ids))
    }

    /// The position of a row among its siblings in the model now.
    #[wasm_bindgen(js_name = treePosition)]
    pub fn tree_position(&self, id: &str) -> Option<usize> {
        tree::position(&self.editor, id)
    }

    /// Does a folder have a label expression (then a row's text can depend on anything)?
    #[wasm_bindgen(js_name = treeHasExpressions)]
    pub fn tree_has_expressions(&self) -> bool {
        tree::has_label_expressions(&self.editor)
    }

    /// The view that shows this figure, if it is one.
    #[wasm_bindgen(js_name = viewOfFigure)]
    pub fn view_of_figure(&self, id: &str) -> Option<String> {
        self.editor.indexed().object(id).map(|(d, _)| d.common.id.clone())
    }

    /// Ids of the views a model tree Delete of `ids` would change (they show a selected concept or
    /// refer to a selected view), in model order: Archi warns before such a delete.
    #[wasm_bindgen(js_name = viewsReferencing)]
    pub fn views_referencing(&self, ids: Vec<String>) -> Vec<String> {
        self.editor.views_referencing(&ids)
    }

    /// Relationships that would become Associations if the elements among `ids` got type `kind`.
    #[wasm_bindgen(js_name = typeChangeConversions)]
    pub fn type_change_conversions(&self, ids: Vec<String>, kind: &str) -> Vec<String> {
        self.editor.type_change_conversions(&ids, kind)
    }

    /// The relationship types that at least one of the relationships among `ids` can change to.
    #[wasm_bindgen(js_name = relationshipTypeChoices)]
    pub fn relationship_type_choices(&self, ids: Vec<String>) -> Vec<String> {
        self.editor.relationship_type_choices(&ids).into_iter().map(String::from).collect()
    }

    /// Absolute geometry of one view, ready to draw.
    #[wasm_bindgen(js_name = renderView)]
    pub fn render_view(&self, view_id: &str) -> Result<JsValue, JsError> {
        self.render(view_id, &HashMap::new())
    }

    /// As `renderView` with dragged objects moved/resized: `{ [objectId]: { dx, dy, dw?, dh? } }`.
    /// For live feedback while dragging; the model is not changed.
    #[wasm_bindgen(js_name = renderViewPreview)]
    pub fn render_view_preview(&self, view_id: &str, preview: JsValue) -> Result<JsValue, JsError> {
        let preview: HashMap<String, Preview> = serde_wasm_bindgen::from_value(preview)?;
        self.render(view_id, &preview)
    }

    /// Relationships Archi would refuse to create as they stand (invalid type, junction rules,
    /// dangling references). Archi itself does not check this on load.
    pub fn validate(&self) -> Result<JsValue, JsError> {
        let at = self.editor.indexed();
        let name = |id: &str| {
            at.element(id)
                .map(|e| e.common.name.clone().unwrap_or_else(|| e.kind.clone()))
                .or_else(|| at.relationship(id).map(|r| r.kind.clone()))
                .unwrap_or_else(|| format!("<missing {id}>"))
        };
        let issues: Vec<IssueView> = rules::validate_with(&self.editor.rules())
            .into_iter()
            .map(|issue| IssueView { source_name: name(&issue.source), target_name: name(&issue.target), issue })
            .collect();
        to_js(&issues)
    }

    /// Relationship types Archi would allow between two concepts (by id), in Archi's menu order.
    #[wasm_bindgen(js_name = validRelationships)]
    pub fn valid_relationships(&self, source_id: &str, target_id: &str) -> Result<JsValue, JsError> {
        to_js(&self.editor.rules().valid_relationships(source_id, target_id))
    }

    /// The Magic Connector's menu for a connection from diagram component `source` to empty space:
    /// `MagicRelation[]` (relationship types, each with groups of new element types; story 90a).
    #[wasm_bindgen(js_name = magicMenu)]
    pub fn magic_menu(&self, source: &str) -> Result<JsValue, JsError> {
        to_js(&self.editor.magic_new_target_menu(source))
    }

    /// A view's connection router: `true` for Manhattan (`connectionRouterType` 2), else manual.
    #[wasm_bindgen(js_name = isManhattan)]
    pub fn is_manhattan(&self, view: &str) -> bool {
        self.editor
            .indexed()
            .diagram(view)
            .and_then(|d| d.common.extra_attrs.iter().find(|(k, _)| k == "connectionRouterType"))
            .is_some_and(|(_, v)| v == archimate_core::manhattan::ROUTER_MANHATTAN)
    }

    /// Format Painter: the appearance of a figure or connection (`FormatSource`), or `undefined`
    /// for what Archi does not paint (junctions, images). Paste it with the `pasteFormat` command.
    #[wasm_bindgen(js_name = copyFormat)]
    pub fn copy_format(&self, id: &str) -> Result<JsValue, JsError> {
        match self.editor.copy_format(id) {
            Some(format) => to_js(&format),
            None => Ok(JsValue::UNDEFINED),
        }
    }

    /// The Magic Connector's element groups `{ label, kinds }` in its order (Physical apart).
    #[wasm_bindgen(js_name = magicGroups)]
    pub fn magic_groups() -> Result<JsValue, JsError> {
        let groups: Vec<archimate_core::magic::MagicGroup> = archimate_core::magic::GROUPS
            .iter()
            .map(|(label, kinds)| archimate_core::magic::MagicGroup { label: label.to_string(), kinds: kinds.iter().map(|k| k.to_string()).collect() })
            .collect();
        to_js(&groups)
    }

    /// The name Archi gives a new concept of this type (`ArchiLabelProvider.getDefaultName`):
    /// "Business Actor", "Course of Action", "Junction".
    #[wasm_bindgen(js_name = defaultName)]
    pub fn default_name(kind: &str) -> String {
        archimate_core::validator::default_name(kind)
    }

    /// One ZIP (deflated) of several files, e.g. those a script wrote (backlog 121): file `i` is
    /// named `names[i]` and holds the next `sizes[i]` bytes of `data`.
    #[wasm_bindgen(js_name = zipFiles)]
    pub fn zip_files(names: Vec<String>, sizes: Vec<u32>, data: &[u8]) -> Result<Vec<u8>, JsError> {
        if names.len() != sizes.len() || sizes.iter().map(|s| *s as usize).sum::<usize>() != data.len() {
            return Err(JsError::new("zipFiles: names, sizes and data do not match"));
        }
        let mut at = 0;
        let mut files = Vec::with_capacity(names.len());
        for (name, size) in names.into_iter().zip(sizes) {
            let end = at + size as usize;
            files.push((name, data[at..end].to_vec()));
            at = end;
        }
        Ok(archimate_core::tables::zip_files(&files))
    }

    /// The 61 element types with their default folder, for the palette.
    #[wasm_bindgen(js_name = elementTypes)]
    pub fn element_types() -> Result<JsValue, JsError> {
        to_js(&catalog::element_types().collect::<Vec<_>>())
    }

    /// Viewpoints `{ id, name }` in Archi's menu order, "None" (`""`) first.
    pub fn viewpoints() -> Result<JsValue, JsError> {
        to_js(&archimate_core::viewpoints::all())
    }

    /// Whether a view with this viewpoint allows the concept type (EClass name).
    #[wasm_bindgen(js_name = isAllowedInViewpoint)]
    pub fn is_allowed_in_viewpoint(viewpoint: &str, kind: &str) -> bool {
        archimate_core::viewpoints::is_allowed(viewpoint, kind)
    }

    /// Set or clear a feature (e.g. `labelExpression`); an empty value removes it (one undo step).
    #[wasm_bindgen(js_name = setFeature)]
    pub fn set_feature(&mut self, id: &str, name: &str, value: Option<String>) -> Result<(), JsError> {
        self.editor.set_feature(id, name, value.as_deref()).map_err(edit_err)
    }

    /// A feature's value (`undefined` if not set), e.g. `nameVisible`.
    #[wasm_bindgen(js_name = featureValue)]
    pub fn feature_value(&self, id: &str, name: &str) -> Option<String> {
        self.editor.indexed().common(id).and_then(|c| archimate_core::labels::feature(c, name)).map(str::to_string)
    }

    /// The label expression of an object (`undefined` if none).
    #[wasm_bindgen(js_name = labelExpression)]
    pub fn label_expression(&self, id: &str) -> Option<String> {
        self.editor.indexed().common(id).and_then(|c| archimate_core::labels::feature(c, "labelExpression")).map(str::to_string)
    }

    /// jArchi `labelValue`: the label expression rendered for this object, `""` without one.
    #[wasm_bindgen(js_name = labelValue)]
    pub fn label_value(&self, id: &str) -> String {
        let ix = archimate_core::labels::Index::of(self.editor.indexed());
        match (ix.obj(id), self.label_expression(id)) {
            (Some(o), Some(expr)) => archimate_core::labels::shared().render(&ix, o, &expr),
            _ => String::new(),
        }
    }

    /// Archi's model Validator: `[{severity, name, description, explanation, object, object_label}]`,
    /// errors, then warnings, then advice.
    pub fn validator(&self) -> Result<JsValue, JsError> {
        to_js(&archimate_core::validator::validate_indexed(self.editor.indexed()))
    }

    /// Archi's Navigator: the root node for a concept, `null` if it is not one.
    #[wasm_bindgen(js_name = navigatorRoot)]
    pub fn navigator_root(&self, id: &str, down: bool) -> Result<JsValue, JsError> {
        to_js(&archimate_core::analysis::navigator_root_indexed(self.editor.indexed(), id, down))
    }

    /// Archi's Navigator children (`down` = show target relations).
    pub fn navigator(&self, id: &str, down: bool) -> Result<JsValue, JsError> {
        to_js(&archimate_core::analysis::navigator_indexed(self.editor.indexed(), id, down))
    }

    /// Neighbourhood by depth: `{start, depth, direction: "out"|"in"|"both", relationship_kinds,
    /// exclude_element_kinds}` -> `{concepts: [{id, name, kind, depth, via, from}], relationships}`.
    pub fn neighbourhood(&self, query: JsValue) -> Result<JsValue, JsError> {
        to_js(&archimate_core::analysis::neighbourhood_indexed(self.editor.indexed(), &from_js(query)?))
    }

    /// Visualiser graph (core `visualiser::VisualQuery`): `{nodes: [{id, name, kind, depth, fixed}],
    /// edges: [{id, kind, source, target}], view}`; `view` is drawn like any view.
    pub fn visualise(&self, query: JsValue) -> Result<JsValue, JsError> {
        to_js(&archimate_core::visualiser::visualise_indexed(self.editor.indexed(), &from_js(query)?))
    }

    /// Names of the model's specializations, sorted.
    #[wasm_bindgen(js_name = specializationNames)]
    pub fn specialization_names(&self) -> Vec<String> {
        archimate_core::visualiser::specialization_names(self.editor.model())
    }

    /// A new view with what the visualiser shows (one undo step). Returns its id.
    #[wasm_bindgen(js_name = generateView)]
    pub fn generate_view(&mut self, query: JsValue, name: &str, viewpoint: &str) -> Result<String, JsError> {
        let query: archimate_core::visualiser::VisualQuery = from_js(query)?;
        self.editor.generate_view(&query, name, viewpoint).map_err(edit_err)
    }

    /// Which of these ids the model tree shows greyed while a view with this viewpoint is active.
    #[wasm_bindgen(js_name = greyedAmong)]
    pub fn greyed_among(&self, viewpoint: &str, ids: Vec<String>) -> Vec<String> {
        let at = self.editor.indexed();
        ids.into_iter().filter(|id| archimate_core::viewpoints::is_greyed(at, viewpoint, id)).collect()
    }

    /// Snap a move (GEF `SnapToGeometry` then `SnapToGrid`): rectangles `{x, y, width, height}`
    /// in the target container's coordinates, settings `{grid: number | null, geometry: bool}`.
    /// Returns `{correction: {x, y, width, height}, guides: [{vertical, at}]}`.
    #[wasm_bindgen(js_name = snapMove)]
    pub fn snap_move(primary: JsValue, joint: JsValue, siblings: JsValue, settings: JsValue) -> Result<JsValue, JsError> {
        let siblings: Vec<snap::Rect> = from_js(siblings)?;
        to_js(&snap::snap_move(from_js(primary)?, from_js(joint)?, &siblings, &from_js(settings)?))
    }

    /// Snap a resize; `direction` = draw2d `PositionConstants` of the dragged edges.
    #[wasm_bindgen(js_name = snapResize)]
    pub fn snap_resize(rect: JsValue, direction: u32, siblings: JsValue, settings: JsValue) -> Result<JsValue, JsError> {
        let siblings: Vec<snap::Rect> = from_js(siblings)?;
        to_js(&snap::snap_resize(from_js(rect)?, direction, &siblings, &from_js(settings)?))
    }

    // ── editing (each call = one undo step) ──

    /// Align figures to the last id (GEF primary selection): `left|center|right|top|middle|bottom`.
    pub fn align(&mut self, ids: Vec<String>, how: &str) -> Result<(), JsError> {
        self.editor.align(&ids, from_js(JsValue::from_str(how))?).map_err(edit_err)
    }

    /// Match `width|height|size` of the last id.
    #[wasm_bindgen(js_name = matchSize)]
    pub fn match_size(&mut self, ids: Vec<String>, what: &str) -> Result<(), JsError> {
        self.editor.match_size(&ids, from_js(JsValue::from_str(what))?).map_err(edit_err)
    }

    /// Equal gaps between three or more figures of one parent.
    pub fn distribute(&mut self, ids: Vec<String>, horizontal: bool) -> Result<(), JsError> {
        self.editor.distribute(&ids, horizontal).map_err(edit_err)
    }

    /// Archi's "Default Size".
    #[wasm_bindgen(js_name = defaultSize)]
    pub fn default_size(&mut self, ids: Vec<String>) -> Result<(), JsError> {
        self.editor.default_size(&ids).map_err(edit_err)
    }

    /// Z-order: `bring-to-front|bring-forward|send-backward|send-to-back`.
    pub fn reorder(&mut self, ids: Vec<String>, how: &str) -> Result<(), JsError> {
        self.editor.reorder(&ids, from_js(JsValue::from_str(how))?).map_err(edit_err)
    }

    /// Set a view's viewpoint (`""` = none).
    #[wasm_bindgen(js_name = setViewpoint)]
    pub fn set_viewpoint(&mut self, view: &str, viewpoint: &str) -> Result<(), JsError> {
        self.editor.set_viewpoint(view, viewpoint).map_err(edit_err)
    }

    /// `{ undo: label | null, redo: label | null, dirty }`; in a shared model the user's own
    /// changes only, never dirty.
    pub fn history(&self) -> Result<JsValue, JsError> {
        match &self.sync {
            Some(sync) => to_js(&sync.history(&self.editor)),
            None => to_js(&self.editor.history()),
        }
    }

    /// Undo the last change; in a shared model the user's own last change (per-user undo, 19.6),
    /// `undefined` also when it was skipped (the notice comes with the next `syncFlush`).
    pub fn undo(&mut self) -> Option<String> {
        match &mut self.sync {
            Some(sync) => sync.undo(&mut self.editor),
            None => self.editor.undo(),
        }
    }

    /// Undo the user's own change at version `seq` of a shared model as a whole (`HistoryEntry.undoable`).
    #[wasm_bindgen(js_name = undoVersion)]
    pub fn undo_version(&mut self, seq: f64) -> Option<String> {
        self.sync.as_mut()?.undo_version(&mut self.editor, seq as u64)
    }

    pub fn redo(&mut self) -> Option<String> {
        match &mut self.sync {
            Some(sync) => sync.redo(&mut self.editor),
            None => self.editor.redo(),
        }
    }

    /// New element on a view; `parent` is the view id or a diagram object to nest into.
    /// `relation`: relationship type picked in the nesting dialog (parent -> new element), or null.
    /// Returns `{ concept, diagram }` ids.
    #[wasm_bindgen(js_name = createElement)]
    pub fn create_element(&mut self, parent: &str, kind: &str, name: &str, x: i32, y: i32, relation: Option<String>) -> Result<JsValue, JsError> {
        let created = self.editor.create_element(parent, kind, name, x, y, None, relation.as_deref()).map_err(edit_err)?;
        to_js(&created)
    }

    #[wasm_bindgen(js_name = addToView)]
    pub fn add_to_view(&mut self, parent: &str, element_id: &str, x: i32, y: i32, relation: Option<String>) -> Result<JsValue, JsError> {
        let created = self.editor.add_to_view(parent, element_id, x, y, relation.as_deref()).map_err(edit_err)?;
        to_js(&created)
    }

    /// Drag objects into another container or onto the view (`parent`), with ARM.
    /// `moves`: `[{ id, x, y }]` relative to `parent`; `relations`: `[{ child, kind }]` picked in the
    /// nesting dialog. One undo step. Returns the created relationships `[{ concept, diagram }]`.
    pub fn nest(&mut self, parent: &str, moves: JsValue, relations: JsValue) -> Result<JsValue, JsError> {
        let moves: Vec<NestMove> = serde_wasm_bindgen::from_value(moves)?;
        let relations: Vec<NestRelation> = serde_wasm_bindgen::from_value(relations)?;
        let moves: Vec<(String, i32, i32)> = moves.into_iter().map(|m| (m.id, m.x, m.y)).collect();
        let relations: Vec<(String, String)> = relations.into_iter().map(|r| (r.child, r.kind)).collect();
        to_js(&self.editor.nest(parent, &moves, &relations).map_err(edit_err)?)
    }

    /// For the nesting dialog: `[{ element, kinds }]`, the relationship types (parent -> child) Archi
    /// offers when nesting these elements (ids) into diagram object `parent`. Elements without options are left out.
    #[wasm_bindgen(js_name = nestingOptions)]
    pub fn nesting_options(&self, parent: &str, child_elements: Vec<String>) -> Result<JsValue, JsError> {
        let options: Vec<NestOption> =
            self.editor.nesting_options(parent, &child_elements).into_iter().map(|(element, kinds)| NestOption { element, kinds }).collect();
        to_js(&options)
    }

    /// Ids of the elements that dropping tree items on `parent` adds (for `nestingOptions`; story 98).
    #[wasm_bindgen(js_name = dropElements)]
    pub fn drop_elements(&self, parent: &str, items: Vec<String>) -> Vec<String> {
        self.editor.drop_elements(parent, &items)
    }

    /// The relationships of type `kind` from the concept of diagram component `source` to that of
    /// `target` as `Ref[]`: ones a new connection could show instead (story 99).
    #[wasm_bindgen(js_name = existingRelationships)]
    pub fn existing_relationships(&self, kind: &str, source: &str, target: &str) -> Result<JsValue, JsError> {
        to_js(&self.editor.existing_relationships(kind, source, target))
    }

    /// As `nestingOptions` for a new element of type `kind` (palette create).
    #[wasm_bindgen(js_name = nestingOptionsForNew)]
    pub fn nesting_options_for_new(&self, parent: &str, kind: &str) -> Result<JsValue, JsError> {
        to_js(&self.editor.nesting_options_for_new(parent, kind))
    }

    /// New relationship + connection between two diagram objects, checked with Archi's rules.
    #[wasm_bindgen(js_name = createConnection)]
    pub fn create_connection(&mut self, view: &str, source: &str, target: &str, kind: &str) -> Result<JsValue, JsError> {
        let created = self.editor.create_connection(view, source, target, kind).map_err(edit_err)?;
        to_js(&created)
    }

    /// `[{ id, x, y, width, height }]`, bounds relative to the parent; one undo step.
    #[wasm_bindgen(js_name = setBounds)]
    pub fn set_bounds(&mut self, changes: JsValue) -> Result<(), JsError> {
        let changes: Vec<BoundsChange> = serde_wasm_bindgen::from_value(changes)?;
        let changes: Vec<(String, Bounds)> = changes.into_iter().map(|c| (c.id, Bounds { x: c.x, y: c.y, width: c.width, height: c.height })).collect();
        self.editor.set_bounds(&changes).map_err(edit_err)
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), JsError> {
        self.editor.rename(id, name).map_err(edit_err)
    }

    // ── inspector / properties ──

    /// Everything the inspector shows for one object (model, folder, concept, view, diagram
    /// object): name, documentation, properties, relations, views it appears in.
    pub fn inspect(&self, id: &str) -> Result<JsValue, JsError> {
        let i = query::inspect_indexed(self.editor.indexed(), id).ok_or_else(|| JsError::new(&format!("no object with id {id}")))?;
        to_js(&i)
    }

    #[wasm_bindgen(js_name = setDocumentation)]
    pub fn set_documentation(&mut self, id: &str, text: &str) -> Result<(), JsError> {
        self.editor.set_documentation(id, text).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = setPurpose)]
    pub fn set_purpose(&mut self, text: &str) -> Result<(), JsError> {
        self.editor.set_purpose(text).map_err(edit_err)
    }

    /// Insert a user property at `index` (undefined = append).
    #[wasm_bindgen(js_name = addProperty)]
    pub fn add_property(&mut self, id: &str, index: Option<usize>, key: &str, value: &str) -> Result<(), JsError> {
        self.editor.add_property(id, index, key, value).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = removeProperties)]
    pub fn remove_properties(&mut self, id: &str, indices: Vec<usize>) -> Result<(), JsError> {
        self.editor.remove_properties(id, &indices).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = setPropertyKey)]
    pub fn set_property_key(&mut self, id: &str, index: usize, key: &str) -> Result<(), JsError> {
        self.editor.set_property_key(id, index, key).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = setPropertyValue)]
    pub fn set_property_value(&mut self, id: &str, index: usize, value: &str) -> Result<(), JsError> {
        self.editor.set_property_value(id, index, value).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = moveProperty)]
    pub fn move_property(&mut self, id: &str, from: usize, to: usize) -> Result<(), JsError> {
        self.editor.move_property(id, from, to).map_err(edit_err)
    }

    // ── bendpoints & appearance ──

    /// New bendpoint at absolute view position `(x, y)`, inserted at `index`.
    #[wasm_bindgen(js_name = createBendpoint)]
    pub fn create_bendpoint(&mut self, connection: &str, index: usize, x: i32, y: i32) -> Result<(), JsError> {
        self.editor.create_bendpoint(connection, index, x, y).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = moveBendpoint)]
    pub fn move_bendpoint(&mut self, connection: &str, index: usize, x: i32, y: i32) -> Result<(), JsError> {
        self.editor.move_bendpoint(connection, index, x, y).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = deleteBendpoint)]
    pub fn delete_bendpoint(&mut self, connection: &str, index: usize) -> Result<(), JsError> {
        self.editor.delete_bendpoint(connection, index).map_err(edit_err)
    }

    #[wasm_bindgen(js_name = clearBendpoints)]
    pub fn clear_bendpoints(&mut self, connection: &str) -> Result<(), JsError> {
        self.editor.clear_bendpoints(connection).map_err(edit_err)
    }

    /// `key`: an appearance attribute or feature by Archi's name (fillColor, textPosition, …); `value` null =
    /// default (attribute removed). One undo step for all `ids`.
    #[wasm_bindgen(js_name = setAppearance)]
    pub fn set_appearance(&mut self, ids: Vec<String>, key: &str, value: Option<String>) -> Result<(), JsError> {
        self.editor.set_appearance(&ids, key, value.as_deref()).map_err(edit_err)
    }

    // ── search ──

    /// `query`: `{ text, in_name, in_documentation, in_properties, property_key, scope }`.
    /// Returns `[{ id, name, kind, matched, detail }]` as JSON text.
    pub fn search(&self, query: JsValue) -> Result<String, JsError> {
        let q: query::SearchQuery = serde_wasm_bindgen::from_value(query)?;
        to_json(&query::search_indexed(self.editor.indexed(), &q))
    }

    /// Runs a graph query (docs/query-language.md). `options`: `GraphQueryOptions`, `undefined` for
    /// the defaults. Returns a `GraphQueryResult` as JSON text; a query that does not run is an
    /// `Error` whose message is a `GraphQueryError` as JSON text, with the place in the query in
    /// UTF-16 code units.
    #[wasm_bindgen(js_name = graphQuery)]
    pub fn graph_query(&self, query: &str, options: JsValue) -> Result<String, JsError> {
        let options: Option<graph_query::GraphQueryOptions> = from_js(options)?;
        match graph_query::run_indexed(self.editor.indexed(), query, &options.unwrap_or_default()) {
            Ok(result) => to_json(&result),
            Err(e) => Err(JsError::new(&to_json(&e)?)),
        }
    }

    #[wasm_bindgen(js_name = propertyKeys)]
    pub fn property_keys(&self) -> Result<JsValue, JsError> {
        to_js(&query::property_keys(self.editor.model()))
    }

    /// Remove diagram objects/connections from a view only.
    #[wasm_bindgen(js_name = deleteFromView)]
    pub fn delete_from_view(&mut self, view: &str, ids: Vec<String>) -> Result<(), JsError> {
        self.editor.delete_from_view(view, &ids).map_err(edit_err)
    }

    /// Delete concepts (elements/relationships) from the model, with Archi's cascade.
    #[wasm_bindgen(js_name = deleteFromModel)]
    pub fn delete_from_model(&mut self, ids: Vec<String>) -> Result<(), JsError> {
        self.editor.delete_from_model(&ids).map_err(edit_err)
    }

    // ── Find/Replace, specializations (backlog 90c, 14) ──

    /// Find/Replace: `FindQuery` → `[FindMatch]` in the model tree's order.
    pub fn find(&self, query: JsValue) -> Result<JsValue, JsError> {
        to_js(&self.editor.find(&from_js(query)?))
    }

    /// The model's specializations with their usage (`[SpecializationInfo]`).
    pub fn specializations(&self) -> Result<JsValue, JsError> {
        to_js(&self.editor.specializations())
    }

    /// The specialization id of a concept (its first `profiles` entry), if any.
    #[wasm_bindgen(js_name = specializationOf)]
    pub fn specialization_of(&self, id: &str) -> Option<String> {
        self.editor.specialization_of(id)
    }

    /// The concept types a specialization can be restricted to.
    #[wasm_bindgen(js_name = specializationTypes)]
    pub fn specialization_types() -> Vec<String> {
        archimate_core::edit::concept_types().into_iter().map(str::to_string).collect()
    }
}
