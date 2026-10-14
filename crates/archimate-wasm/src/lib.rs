//! JS-facing API. Data crosses the boundary as plain JS objects via serde-wasm-bindgen;
//! the model itself stays on the Rust side behind [`ArchiModel`], which wraps the core
//! [`Editor`] (every change is an undoable command).

use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use archimate_core::catalog;
use archimate_core::edit::{EditError, Editor};
use archimate_core::rules::{self, Rules};
use archimate_core::view::render_view;
use archimate_core::{from_archimate_xml, to_archimate_xml, Bounds, Item};

fn to_js<T: Serialize>(value: &T) -> Result<JsValue, JsError> {
    // Plain objects instead of ES Maps, so the TS side can use normal property access.
    let ser = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
    value.serialize(&ser).map_err(|e| JsError::new(&e.to_string()))
}

/// Edit errors reach JS as `Error` objects whose message is JSON, e.g.
/// `{"error":"not-allowed","violation":{"reason":"junction-mixed-types",...}}`, so the UI can
/// explain *why*.
fn edit_err(e: EditError) -> JsError {
    JsError::new(&serde_json::to_string(&e).unwrap_or_else(|_| e.to_string()))
}

#[derive(Serialize)]
struct Summary {
    name: String,
    version: Option<String>,
    elements: usize,
    relationships: usize,
    views: usize,
}

#[derive(Serialize)]
struct TreeNode {
    id: String,
    name: String,
    /// `folder`, `view`, or the concept type (`BusinessActor`, `ServingRelationship`, …).
    kind: String,
    children: Vec<TreeNode>,
}

fn folder_tree(f: &archimate_core::Folder) -> TreeNode {
    let mut children: Vec<TreeNode> = f.folders.iter().map(folder_tree).collect();
    for item in &f.items {
        let (id, name, kind) = match item {
            Item::Element(e) => (&e.common.id, &e.common.name, e.kind.clone()),
            Item::Relationship(r) => (&r.common.id, &r.common.name, r.kind.clone()),
            Item::Diagram(d) => (&d.common.id, &d.common.name, "view".to_string()),
            Item::Other(_) => continue,
        };
        children.push(TreeNode { id: id.clone(), name: name.clone().unwrap_or_default(), kind, children: vec![] });
    }
    TreeNode { id: f.common.id.clone(), name: f.common.name.clone().unwrap_or_default(), kind: "folder".into(), children }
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
}

#[wasm_bindgen]
impl ArchiModel {
    /// Parse the XML content of an (uncompressed) `.archimate` file. `seed` feeds the id
    /// generator (pass crypto-random bits from JS).
    #[wasm_bindgen(js_name = fromXml)]
    pub fn from_xml(xml: &str, seed: u64) -> Result<ArchiModel, JsError> {
        let model = from_archimate_xml(xml).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(ArchiModel { editor: Editor::new(model, seed) })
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
            name: m.common.name.clone().unwrap_or_default(),
            version: m.version.clone(),
            elements: m.elements().count(),
            relationships: m.relationships().count(),
            views: m.diagrams().count(),
        })
    }

    /// Model tree (folders → items) for the sidebar.
    pub fn tree(&self) -> Result<JsValue, JsError> {
        to_js(&self.editor.model().folders.iter().map(folder_tree).collect::<Vec<_>>())
    }

    /// Absolute geometry of one view, ready to draw.
    #[wasm_bindgen(js_name = renderView)]
    pub fn render_view(&self, view_id: &str) -> Result<JsValue, JsError> {
        let m = self.editor.model();
        let diagram = m
            .diagrams()
            .find(|d| d.common.id == view_id)
            .ok_or_else(|| JsError::new(&format!("no view with id {view_id}")))?;
        to_js(&render_view(m, diagram))
    }

    /// Relationships Archi would refuse to create as they stand (invalid type, junction rules,
    /// dangling references). Archi itself does not check this on load.
    pub fn validate(&self) -> Result<JsValue, JsError> {
        let m = self.editor.model();
        let names: std::collections::HashMap<&str, String> = m
            .elements()
            .map(|e| (e.common.id.as_str(), e.common.name.clone().unwrap_or_else(|| e.kind.clone())))
            .chain(m.relationships().map(|r| (r.common.id.as_str(), r.kind.clone())))
            .collect();
        let name = |id: &str| names.get(id).cloned().unwrap_or_else(|| format!("<missing {id}>"));
        let issues: Vec<IssueView> = rules::validate(m)
            .into_iter()
            .map(|issue| IssueView { source_name: name(&issue.source), target_name: name(&issue.target), issue })
            .collect();
        to_js(&issues)
    }

    /// Relationship types Archi would allow between two concepts (by id), in Archi's menu order.
    #[wasm_bindgen(js_name = validRelationships)]
    pub fn valid_relationships(&self, source_id: &str, target_id: &str) -> Result<JsValue, JsError> {
        to_js(&Rules::new(self.editor.model()).valid_relationships(source_id, target_id))
    }

    /// The 61 element types with their default folder, for the palette.
    #[wasm_bindgen(js_name = elementTypes)]
    pub fn element_types() -> Result<JsValue, JsError> {
        to_js(&catalog::element_types().collect::<Vec<_>>())
    }

    // ── editing (each call = one undo step) ──

    /// `{ undo: label | null, redo: label | null, dirty }`
    pub fn history(&self) -> Result<JsValue, JsError> {
        to_js(&self.editor.history())
    }

    pub fn undo(&mut self) -> Option<String> {
        self.editor.undo()
    }

    pub fn redo(&mut self) -> Option<String> {
        self.editor.redo()
    }

    /// New element on a view; `parent` is the view id or a diagram object to nest into.
    /// `relation`: relationship type picked in the nesting dialog (parent -> new element), or null.
    /// Returns `{ concept, diagram }` ids.
    #[wasm_bindgen(js_name = createElement)]
    pub fn create_element(
        &mut self,
        parent: &str,
        kind: &str,
        name: &str,
        x: i32,
        y: i32,
        relation: Option<String>,
    ) -> Result<JsValue, JsError> {
        let created = self.editor.create_element(parent, kind, name, x, y, None, relation.as_deref()).map_err(edit_err)?;
        to_js(&created)
    }

    #[wasm_bindgen(js_name = addToView)]
    pub fn add_to_view(
        &mut self,
        parent: &str,
        element_id: &str,
        x: i32,
        y: i32,
        relation: Option<String>,
    ) -> Result<JsValue, JsError> {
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
        let options: Vec<NestOption> = self
            .editor
            .nesting_options(parent, &child_elements)
            .into_iter()
            .map(|(element, kinds)| NestOption { element, kinds })
            .collect();
        to_js(&options)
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
        let changes: Vec<(String, Bounds)> = changes
            .into_iter()
            .map(|c| (c.id, Bounds { x: c.x, y: c.y, width: c.width, height: c.height }))
            .collect();
        self.editor.set_bounds(&changes).map_err(edit_err)
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), JsError> {
        self.editor.rename(id, name).map_err(edit_err)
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
}
