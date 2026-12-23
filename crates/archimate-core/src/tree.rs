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

use std::collections::HashSet;

use serde::Serialize;

use crate::edit::Editor;
use crate::index::{Indexed, Kind};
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

/// One row of the model tree without what is below it (story 54): the UI asks for the folders, and
/// for a folder's concepts and views when it opens it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TreeRow {
    pub id: String,
    /// `name` to `top`: as in [`TreeNode`].
    pub name: String,
    pub label: String,
    pub ends: Option<String>,
    pub unused: bool,
    pub kind: String,
    pub folder_type: Option<String>,
    pub top: bool,
    /// The folder it is in; `None` for a top-level folder.
    pub parent: Option<String>,
    /// Its position among the folder's folders, or among the folder's concepts and views: rows with
    /// equal labels keep the model's order.
    pub at: usize,
    /// Folders: how many rows are directly in it.
    pub count: usize,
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

/// Does a folder have a label expression? Then the text of any row below it can depend on anything.
pub fn has_label_expressions(editor: &Editor) -> bool {
    editor.model().all_folders().iter().any(|f| labels::feature(&f.common, "labelExpression").is_some())
}

/// Makes the rows of one model.
struct Rows<'a> {
    at: Indexed<'a>,
    /// Set if a folder has a label expression (Archi's TreeModelViewer.getAncestorFolderRenderText).
    labels: Option<labels::Index<'a>>,
}

impl<'a> Rows<'a> {
    fn of(editor: &'a Editor) -> Self {
        let at = editor.indexed();
        Rows { at, labels: has_label_expressions(editor).then(|| labels::Index::of(at)) }
    }

    /// A concept or view; `None` for what the tree does not show (kept-verbatim items).
    fn item(&self, item: &Item, folder: &str, position: usize) -> Option<TreeRow> {
        let (common, kind) = match item {
            Item::Element(e) => (&e.common, e.kind.as_str()),
            Item::Relationship(r) => (&r.common, r.kind.as_str()),
            Item::Diagram(d) => (&d.common, "view"),
            Item::Other(_) => return None,
        };
        let id = &common.id;
        let end_label = |id: &str| match self.at.common(id) {
            Some(c) => label_of(c.name.as_deref(), self.at.concept_type(id).unwrap_or("")),
            None => String::new(),
        };
        let expression = self.labels.as_ref().and_then(|ix| labels::tree_label(labels::shared(), ix, id));
        let ends = match item {
            Item::Relationship(r) if expression.is_none() => Some(format!(" ({} - {})", end_label(&r.source), end_label(&r.target))),
            _ => None,
        };
        let concept = !matches!(item, Item::Diagram(_));
        Some(TreeRow {
            id: id.clone(),
            name: common.name.clone().unwrap_or_default(),
            label: expression.unwrap_or_else(|| label_of(common.name.as_deref(), kind)),
            ends,
            unused: concept && self.at.shown_by(id).next().is_none(),
            kind: kind.to_string(),
            folder_type: None,
            top: false,
            parent: Some(folder.to_string()),
            at: position,
            count: 0,
        })
    }

    fn items<'s>(&'s self, folder: &'s Folder) -> impl Iterator<Item = TreeRow> + 's {
        folder.items.iter().enumerate().filter_map(|(i, item)| self.item(item, &folder.common.id, i))
    }

    fn folder(&self, f: &Folder, folder_type: Option<&str>, parent: Option<&str>, position: usize) -> TreeRow {
        TreeRow {
            id: f.common.id.clone(),
            name: f.common.name.clone().unwrap_or_default(),
            label: label_of(f.common.name.as_deref(), "Folder"),
            ends: None,
            unused: false,
            kind: "folder".into(),
            folder_type: folder_type.map(str::to_string),
            top: parent.is_none(),
            parent: parent.map(str::to_string),
            at: position,
            count: f.folders.len() + f.items.iter().filter(|i| !matches!(i, Item::Other(_))).count(),
        }
    }

    /// The row of a folder, concept or view, found through the index.
    fn row(&self, id: &str) -> Option<TreeRow> {
        let (at, parent) = (self.at, self.at.parent(id)?);
        match at.kind(id)? {
            Kind::Folder => {
                let mut top = id;
                while let Some(p) = at.parent(top).filter(|p| at.kind(p) == Some(Kind::Folder)) {
                    top = p;
                }
                let parent = (at.kind(parent) == Some(Kind::Folder)).then_some(parent);
                Some(self.folder(at.folder(id)?, at.folder(top)?.kind.as_deref(), parent, at.position(id)?))
            }
            Kind::Element | Kind::Relationship | Kind::Diagram => self.item(at.item(id)?, parent, at.position(id)?),
            _ => None,
        }
    }
}

/// Every folder, a folder before the folders in it, in the model's order.
pub fn folders(editor: &Editor) -> Vec<TreeRow> {
    fn walk(rows: &Rows, list: &[Folder], folder_type: Option<&str>, parent: Option<&str>, out: &mut Vec<TreeRow>) {
        for (i, f) in list.iter().enumerate() {
            let folder_type = if parent.is_none() { f.kind.as_deref() } else { folder_type };
            out.push(rows.folder(f, folder_type, parent, i));
            walk(rows, &f.folders, folder_type, Some(&f.common.id), out);
        }
    }
    let mut out = Vec::new();
    walk(&Rows { at: editor.indexed(), labels: None }, &editor.model().folders, None, None, &mut out);
    out
}

/// The concepts and views directly in a folder, in the model's order.
pub fn items(editor: &Editor, folder: &str) -> Vec<TreeRow> {
    editor.indexed().folder(folder).map_or_else(Vec::new, |f| Rows::of(editor).items(f).collect())
}

/// Every view, in the order of [`model_tree`] (a folder's folders before its own views).
pub fn views(editor: &Editor) -> Vec<TreeRow> {
    fn walk(rows: &Rows, list: &[Folder], out: &mut Vec<TreeRow>) {
        for f in list {
            walk(rows, &f.folders, out);
            out.extend(f.items.iter().enumerate().filter(|(_, i)| matches!(i, Item::Diagram(_))).filter_map(|(at, item)| rows.item(item, &f.common.id, at)));
        }
    }
    let mut out = Vec::new();
    walk(&Rows::of(editor), &editor.model().folders, &mut out);
    out
}

/// The rows of these folders, concepts and views; other ids and ids that are gone are left out.
pub fn rows(editor: &Editor, ids: &[String]) -> Vec<TreeRow> {
    let rows = Rows::of(editor);
    ids.iter().filter_map(|id| rows.row(id)).collect()
}

/// The rows that can look different after a change to `ids` (`ChangeInfo::rows`): theirs, and
/// those of the relationships at a concept among them, which show its name. Each once.
pub fn affected(editor: &Editor, ids: &[String]) -> Vec<TreeRow> {
    let at = editor.indexed();
    let rows = Rows::of(editor);
    let mut seen: HashSet<&str> = HashSet::new();
    ids.iter()
        .flat_map(|id| std::iter::once(id.as_str()).chain(at.outgoing(id)).chain(at.incoming(id)))
        .filter(|id| seen.insert(id))
        .filter_map(|id| rows.row(id))
        .collect()
}

/// The position of a row among its siblings now (`TreeRow::at`).
pub fn position(editor: &Editor, id: &str) -> Option<usize> {
    editor.indexed().position(id)
}

/// The model tree of the editor's model, folders in model order.
pub fn model_tree(editor: &Editor) -> Vec<TreeNode> {
    fn node(row: TreeRow, children: Vec<TreeNode>) -> TreeNode {
        let TreeRow { id, name, label, ends, unused, kind, folder_type, top, .. } = row;
        TreeNode { id, name, label, ends, unused, kind, folder_type, top, children }
    }
    fn folder_node(rows: &Rows, f: &Folder, folder_type: Option<&str>, parent: Option<&str>) -> TreeNode {
        let mut children: Vec<TreeNode> = f.folders.iter().map(|s| folder_node(rows, s, folder_type, Some(&f.common.id))).collect();
        children.extend(rows.items(f).map(|r| node(r, vec![])));
        node(rows.folder(f, folder_type, parent, 0), children)
    }
    let rows = Rows::of(editor);
    editor.model().folders.iter().map(|f| folder_node(&rows, f, f.kind.as_deref(), None)).collect()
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
