//! JS-facing API. Data crosses the boundary as plain JS objects via serde-wasm-bindgen;
//! the model itself stays on the Rust side behind [`ArchiModel`].

use serde::Serialize;
use wasm_bindgen::prelude::*;

use archimate_core::rules::{self, Rules};
use archimate_core::view::render_view;
use archimate_core::{from_archimate_xml, to_archimate_xml, Item, Model};

fn to_js<T: Serialize>(value: &T) -> Result<JsValue, JsError> {
    // Plain objects instead of ES Maps, so the TS side can use normal property access.
    let ser = serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true);
    value.serialize(&ser).map_err(|e| JsError::new(&e.to_string()))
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
    /// `folder`, `view`, `relationship`, or the element type (`BusinessActor`, …).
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

#[wasm_bindgen]
pub struct ArchiModel {
    model: Model,
}

#[wasm_bindgen]
impl ArchiModel {
    /// Parse the XML content of an (uncompressed) `.archimate` file.
    #[wasm_bindgen(js_name = fromXml)]
    pub fn from_xml(xml: &str) -> Result<ArchiModel, JsError> {
        let model = from_archimate_xml(xml).map_err(|e| JsError::new(&e.to_string()))?;
        Ok(ArchiModel { model })
    }

    #[wasm_bindgen(js_name = toXml)]
    pub fn to_xml(&self) -> String {
        to_archimate_xml(&self.model)
    }

    pub fn summary(&self) -> Result<JsValue, JsError> {
        to_js(&Summary {
            name: self.model.common.name.clone().unwrap_or_default(),
            version: self.model.version.clone(),
            elements: self.model.elements().count(),
            relationships: self.model.relationships().count(),
            views: self.model.diagrams().count(),
        })
    }

    /// Model tree (folders → items) for the sidebar.
    pub fn tree(&self) -> Result<JsValue, JsError> {
        to_js(&self.model.folders.iter().map(folder_tree).collect::<Vec<_>>())
    }

    /// Absolute geometry of one view, ready to draw.
    #[wasm_bindgen(js_name = renderView)]
    pub fn render_view(&self, view_id: &str) -> Result<JsValue, JsError> {
        let diagram = self
            .model
            .diagrams()
            .find(|d| d.common.id == view_id)
            .ok_or_else(|| JsError::new(&format!("no view with id {view_id}")))?;
        to_js(&render_view(&self.model, diagram))
    }

    /// Relationships Archi would refuse to create as they stand (invalid type, junction rules,
    /// dangling references). Archi itself does not check this on load.
    pub fn validate(&self) -> Result<JsValue, JsError> {
        let names: std::collections::HashMap<&str, String> = self
            .model
            .elements()
            .map(|e| (e.common.id.as_str(), e.common.name.clone().unwrap_or_else(|| e.kind.clone())))
            .chain(self.model.relationships().map(|r| (r.common.id.as_str(), r.kind.clone())))
            .collect();
        let name = |id: &str| names.get(id).cloned().unwrap_or_else(|| format!("<missing {id}>"));
        let issues: Vec<IssueView> = rules::validate(&self.model)
            .into_iter()
            .map(|issue| IssueView { source_name: name(&issue.source), target_name: name(&issue.target), issue })
            .collect();
        to_js(&issues)
    }

    /// Relationship types Archi would allow between two concepts (by id), in Archi's menu order.
    #[wasm_bindgen(js_name = validRelationships)]
    pub fn valid_relationships(&self, source_id: &str, target_id: &str) -> Result<JsValue, JsError> {
        to_js(&Rules::new(&self.model).valid_relationships(source_id, target_id))
    }

    /// First editing operation; real editing will go through a command/undo layer.
    #[wasm_bindgen(js_name = renameElement)]
    pub fn rename_element(&mut self, id: &str, name: &str) -> Result<(), JsError> {
        let el = self.model.element_mut(id).ok_or_else(|| JsError::new(&format!("no element with id {id}")))?;
        el.common.name = Some(name.to_string());
        Ok(())
    }
}
