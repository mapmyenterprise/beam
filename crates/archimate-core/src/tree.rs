//! The model tree as Archi's model tree shows it (story 103; `ED/views/tree/TreeModelViewer`,
//! knowledge/archi-internals/workbench.md §4).
//!
//! Each node carries the text Archi's label provider shows: the rendered label expression of the
//! nearest ancestor folder that has one (concepts and views), else the name, else the type's
//! default name ("Business Actor", "Serving relation", "View", "Folder"), newlines as spaces.
//! A relationship's row adds " (source - target)" with the ends' names, unless a folder label
//! expression gave its text. Concepts that no view shows are flagged (Archi: italic,
//! `HIGHLIGHT_UNUSED_ELEMENTS_IN_MODEL_TREE`, on by default).
//!
//! The order stays the model's: Archi sorts with `java.text.Collator`, which the browser's
//! `Intl.Collator` matches; the UI sorts (web/src/tree-model.ts).

use serde::Serialize;

use crate::edit::Editor;
use crate::labels;
use crate::model::{Folder, Item};
use crate::validator::default_name;

/// One row of the model tree: a folder, a concept or a view.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TreeNode {
    pub id: String,
    /// The stored name (`""` when unset).
    pub name: String,
    /// What Archi shows and sorts by: folder label expression text, else the name, else the
    /// type's default name; line breaks as spaces.
    pub label: String,
    /// Relationships: `" (source - target)"`, shown after `label` but not sorted by.
    pub ends: Option<String>,
    /// A concept no view shows (Archi draws it in italics).
    pub unused: bool,
    /// `folder`, `view`, or the concept type (`BusinessActor`, `ServingRelationship`, …).
    pub kind: String,
    /// Folders: Archi's folder type of the top-level folder this one is in (`business`, `diagrams`, …).
    pub folder_type: Option<String>,
    /// Folders: a top-level folder (can't be renamed, moved or deleted; Archi keeps their order).
    pub top: bool,
    pub children: Vec<TreeNode>,
}

/// `StringUtils.normaliseNewLineCharacters`: every run of line breaks becomes one space.
pub fn normalise(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_break = false;
    for ch in text.chars() {
        if ch == '\r' || ch == '\n' {
            if !in_break {
                out.push(' ');
            }
            in_break = true;
        } else {
            out.push(ch);
            in_break = false;
        }
    }
    out
}

/// `ArchiLabelProvider.getLabelNormalised`: the name, or the default name when it is blank.
fn label_of(name: Option<&str>, kind: &str) -> String {
    match name {
        Some(n) if !n.is_empty() => normalise(n),
        _ => default_name(kind),
    }
}

/// The model tree of the editor's model, folders in model order.
pub fn model_tree(editor: &Editor) -> Vec<TreeNode> {
    let model = editor.model();
    let at = editor.indexed();
    // Folder label expressions (Archi's TreeModelViewer.getAncestorFolderRenderText).
    let ix = model.all_folders().iter().any(|f| labels::feature(&f.common, "labelExpression").is_some()).then(|| labels::Index::new(model));
    let end_label = |id: &str| match at.common(id) {
        Some(c) => label_of(c.name.as_deref(), at.concept_type(id).unwrap_or("")),
        None => String::new(),
    };
    let item_node = |item: &Item| -> Option<TreeNode> {
        let (common, kind) = match item {
            Item::Element(e) => (&e.common, e.kind.as_str()),
            Item::Relationship(r) => (&r.common, r.kind.as_str()),
            Item::Diagram(d) => (&d.common, "view"),
            Item::Other(_) => return None,
        };
        let id = &common.id;
        let expression = ix.as_ref().and_then(|ix| labels::tree_label(labels::shared(), ix, id));
        let ends = match item {
            Item::Relationship(r) if expression.is_none() => Some(format!(" ({} - {})", end_label(&r.source), end_label(&r.target))),
            _ => None,
        };
        let concept = !matches!(item, Item::Diagram(_));
        Some(TreeNode {
            id: id.clone(),
            name: common.name.clone().unwrap_or_default(),
            label: expression.unwrap_or_else(|| label_of(common.name.as_deref(), kind)),
            ends,
            unused: concept && at.shown_by(id).next().is_none(),
            kind: kind.to_string(),
            folder_type: None,
            top: false,
            children: vec![],
        })
    };
    fn folder_node(f: &Folder, folder_type: Option<&str>, top: bool, item_node: &dyn Fn(&Item) -> Option<TreeNode>) -> TreeNode {
        let mut children: Vec<TreeNode> = f.folders.iter().map(|s| folder_node(s, folder_type, false, item_node)).collect();
        children.extend(f.items.iter().filter_map(item_node));
        TreeNode {
            id: f.common.id.clone(),
            name: f.common.name.clone().unwrap_or_default(),
            label: label_of(f.common.name.as_deref(), "Folder"),
            ends: None,
            unused: false,
            kind: "folder".into(),
            folder_type: folder_type.map(str::to_string),
            top,
            children,
        }
    }
    model.folders.iter().map(|f| folder_node(f, f.kind.as_deref(), true, &item_node)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_breaks_become_one_space() {
        assert_eq!(normalise("a\r\n\nb\rc"), "a b c");
        assert_eq!(label_of(Some(""), "ServingRelationship"), "Serving relation");
        assert_eq!(label_of(None, "Folder"), "Folder");
    }
}
