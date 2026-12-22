//! Actions of the model tree (knowledge/archi-internals/commands-and-editing.md §4.6):
//! Duplicate (Archi `DuplicateCommandHandler`).

use std::collections::HashMap;

use super::*;

impl Editor {
    /// Archi's Duplicate: a copy of each element and view among `ids` with new ids, named
    /// "<name> (copy)", appended to the original's folder. An element keeps its documentation,
    /// properties, features and specialization, but gets no relationships and no figures. A view is
    /// copied with everything on it (new ids for figures and connections, the same concepts, the
    /// connections rewired to the copied figures). Other ids (relationships, folders) are skipped,
    /// as Archi does. One undo step "Duplicate"; returns the copies' ids in selection order.
    pub(crate) fn cmd_duplicate(&mut self, ids: &[String]) -> Result<Vec<String>, EditError> {
        let at = self.indexed();
        let mut originals: Vec<(String, Item)> = Vec::new();
        for id in ids {
            let item = match at.kind(id) {
                Some(Kind::Element) => at.item(id),
                Some(Kind::Diagram) => at.item(id),
                Some(_) => None,
                None => return Err(EditError::NotFound { id: id.clone() }),
            };
            if let (Some(item), Some(folder)) = (item, at.parent(id)) {
                originals.push((folder.to_string(), item.clone()));
            }
        }
        let mut ops = Vec::new();
        let mut copies = Vec::new();
        for (folder, item) in originals {
            let copy = match item {
                Item::Element(mut e) => {
                    e.common.id = self.ids.next_id();
                    e.common.name = Some(copy_name(e.common.name.as_deref()));
                    Item::Element(e)
                }
                Item::Diagram(d) => Item::Diagram(Box::new(copy_diagram(&d, &mut self.ids))),
                _ => continue,
            };
            copies.push(copy.id().unwrap_or_default().to_string());
            ops.push(Op::InsertItem { folder, index: None, item: copy });
        }
        if ops.is_empty() {
            return Err(EditError::Empty);
        }
        self.commit("Duplicate", ops)?;
        Ok(copies)
    }
}

/// `name + " " + "(copy)"`; Archi's empty name gives " (copy)" (`DuplicateCommandHandler_3`).
fn copy_name(name: Option<&str>) -> String {
    format!("{} (copy)", name.unwrap_or(""))
}

/// `EcoreUtil.copy` + `UUIDFactory.generateNewIDs`: the view and everything on it get new ids;
/// references inside the copy (connection ends, `targetConnections`, a view reference to the view
/// itself) follow the copies, references to concepts and other views stay.
fn copy_diagram(d: &Diagram, ids: &mut IdGen) -> Diagram {
    let mut map: HashMap<String, String> = HashMap::new();
    map.insert(d.common.id.clone(), ids.next_id());
    fn collect(list: &[DiagramObject], ids: &mut IdGen, map: &mut HashMap<String, String>) {
        for o in list {
            map.insert(o.common.id.clone(), ids.next_id());
            for c in &o.source_connections {
                map.insert(c.common.id.clone(), ids.next_id());
            }
            collect(&o.children, ids, map);
        }
    }
    collect(&d.children, ids, &mut map);
    let new = |id: &str| map.get(id).cloned().unwrap_or_else(|| id.to_string());
    fn rewrite(list: &mut [DiagramObject], new: &dyn Fn(&str) -> String) {
        for o in list {
            o.common.id = new(&o.common.id);
            o.target_connections = o.target_connections.iter().map(|t| new(t)).collect();
            // A view reference (`model` attribute) to the duplicated view itself follows the copy.
            for (k, v) in o.common.extra_attrs.iter_mut() {
                if k == "model" {
                    *v = new(v);
                }
            }
            for c in &mut o.source_connections {
                c.common.id = new(&c.common.id);
                c.source = new(&c.source);
                c.target = new(&c.target);
                c.target_connections = c.target_connections.iter().map(|t| new(t)).collect();
            }
            rewrite(&mut o.children, new);
        }
    }
    let mut copy = d.clone();
    copy.common.id = new(&d.common.id);
    copy.common.name = Some(copy_name(d.common.name.as_deref()));
    rewrite(&mut copy.children, &new);
    copy
}

// ───────────────────────── Find / Replace ─────────────────────────
//
// Archi's Find/Replace dialog with the model tree's provider (`ED/ui/findreplace/FindReplaceDialog`,
// `ED/views/tree/TreeModelViewerFindReplaceProvider`; knowledge/archi-internals/commands-and-editing.md
// §4.7): names of the model, elements, views, and with the options relationships and user folders;
// a literal, by default case-insensitive "contains", optionally whole word. Beyond Archi: the
// documentation and the property values can be searched too.

/// What Find/Replace looks for.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FindQuery {
    pub text: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    /// User folders (top-level folders are never found, as in Archi).
    pub include_folders: bool,
    pub include_relations: bool,
    /// Beyond Archi: search the documentation (the model's purpose) too.
    pub in_documentation: bool,
    /// Beyond Archi: search property values too.
    pub in_properties: bool,
}

/// One place the text was found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FindMatch {
    /// Model, folder, concept or view.
    pub id: String,
    /// `name`, `documentation` or `property`.
    pub field: String,
    /// The property's position for `property`.
    pub index: Option<usize>,
    /// The field's text.
    pub text: String,
}

/// ASCII word characters, as `\b` in Java's and JavaScript's regular expressions.
fn word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Byte ranges of the occurrences of `needle` in `hay`, left to right, not overlapping.
fn occurrences(hay: &str, needle: &str, case_sensitive: bool, whole_word: bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let same = |a: char, b: char| if case_sensitive { a == b } else { a == b || a.to_lowercase().eq(b.to_lowercase()) };
    let n: Vec<char> = needle.chars().collect();
    let mut at = 0;
    while at < hay.len() {
        let mut end = None;
        let mut chars = hay[at..].char_indices();
        for (i, &c) in n.iter().enumerate() {
            match chars.next() {
                Some((off, h)) if same(h, c) => {
                    if i + 1 == n.len() {
                        end = Some(at + off + h.len_utf8());
                    }
                }
                _ => break,
            }
        }
        if let Some(e) = end {
            // `\b` before and after the text: a change between word and non-word characters.
            let before = hay[..at].chars().next_back();
            let after = hay[e..].chars().next();
            let ok = !whole_word || (word(before) != word(n.first().copied()) && word(after) != word(n.last().copied()));
            if ok {
                out.push((at, e));
                at = e;
                continue;
            }
        }
        at += hay[at..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// `hay` with every occurrence replaced (Archi replaces each occurrence of the found text).
fn replaced(hay: &str, query: &FindQuery, with: &str) -> String {
    let mut out = String::new();
    let mut last = 0;
    for (s, e) in occurrences(hay, &query.text, query.case_sensitive, query.whole_word) {
        out.push_str(&hay[last..s]);
        out.push_str(with);
        last = e;
    }
    out.push_str(&hay[last..]);
    out
}

type Look<'q> = dyn FnMut(&str, &Common, Option<&str>, &mut Vec<FindMatch>) + 'q;

impl Editor {
    /// Every place `query` matches, in the model tree's order: the model, then each top-level
    /// folder's sub-folders (depth first) and items.
    pub fn find(&self, query: &FindQuery) -> Vec<FindMatch> {
        let mut out = Vec::new();
        if query.text.is_empty() {
            return out;
        }
        let hit = |s: &str| !occurrences(s, &query.text, query.case_sensitive, query.whole_word).is_empty();
        let mut look = |id: &str, c: &Common, doc: Option<&str>, out: &mut Vec<FindMatch>| {
            if let Some(name) = c.name.as_deref().filter(|n| hit(n)) {
                out.push(FindMatch { id: id.into(), field: "name".into(), index: None, text: name.into() });
            }
            if query.in_documentation {
                if let Some(d) = doc.filter(|d| hit(d)) {
                    out.push(FindMatch { id: id.into(), field: "documentation".into(), index: None, text: d.into() });
                }
            }
            if query.in_properties {
                for (i, p) in c.properties.iter().enumerate() {
                    if let Some(v) = p.value.as_deref().filter(|v| hit(v)) {
                        out.push(FindMatch { id: id.into(), field: "property".into(), index: Some(i), text: v.into() });
                    }
                }
            }
        };
        let m = &self.model;
        look(&m.common.id, &m.common, m.purpose.as_deref(), &mut out);
        fn walk(f: &Folder, top: bool, q: &FindQuery, look: &mut Look, out: &mut Vec<FindMatch>) {
            // `RenameCommandHandler.canRename`: top-level folders are never found.
            if !top && q.include_folders {
                look(&f.common.id, &f.common, f.common.documentation.as_deref(), out);
            }
            for sub in &f.folders {
                walk(sub, false, q, look, out);
            }
            for item in &f.items {
                let c = match item {
                    Item::Element(e) => &e.common,
                    Item::Relationship(r) if q.include_relations => &r.common,
                    Item::Diagram(d) => &d.common,
                    _ => continue,
                };
                look(&c.id, c, c.documentation.as_deref(), out);
            }
        }
        for f in &m.folders {
            walk(f, true, query, &mut look, &mut out);
        }
        out
    }

    /// Replace the found text by `with` in every match of `query`, or only in the matches on the
    /// objects in `only` (Archi's Replace on the selected object), as one undo step "Rename"
    /// (Archi's label). Unlike Archi, a match whose text would not change is skipped instead of
    /// cancelling the whole replace, `with` is taken literally, and Whole Word also limits what
    /// is replaced. Returns the changed objects.
    pub(crate) fn cmd_replace(&mut self, query: &FindQuery, with: &str, only: Option<&[String]>) -> Result<Vec<String>, EditError> {
        let mut ops = Vec::new();
        let mut ids: Vec<String> = Vec::new();
        let mut props: HashMap<String, Vec<Property>> = HashMap::new();
        for m in self.find(query) {
            if only.is_some_and(|o| !o.contains(&m.id)) {
                continue;
            }
            let new = replaced(&m.text, query, with);
            if new == m.text {
                continue;
            }
            match m.field.as_str() {
                "name" => ops.push(Op::SetName { id: m.id.clone(), name: non_empty(&new) }),
                "documentation" if m.id == self.model.common.id => ops.push(Op::SetPurpose { purpose: non_empty(&new) }),
                "documentation" => ops.push(Op::SetDocumentation { id: m.id.clone(), documentation: non_empty(&new) }),
                _ => {
                    if !props.contains_key(&m.id) {
                        props.insert(m.id.clone(), self.properties(&m.id)?);
                    }
                    if let Some(p) = m.index.and_then(|i| props.get_mut(&m.id).and_then(|l| l.get_mut(i))) {
                        p.value = non_empty(&new);
                    }
                }
            }
            if !ids.contains(&m.id) {
                ids.push(m.id);
            }
        }
        // Property lists last, one op per object, in the order the objects were found.
        for id in &ids {
            if let Some(list) = props.remove(id) {
                ops.push(Op::SetProperties { id: id.clone(), properties: list });
            }
        }
        if ops.is_empty() {
            return Err(EditError::Empty);
        }
        self.commit("Rename", ops)?;
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(text: &str, case_sensitive: bool, whole_word: bool) -> FindQuery {
        FindQuery { text: text.into(), case_sensitive, whole_word, ..Default::default() }
    }

    #[test]
    fn literal_contains_like_archi() {
        assert_eq!(occurrences("Business Actor", "actor", false, false), vec![(9, 14)]);
        assert!(occurrences("Business Actor", "actor", true, false).is_empty());
        // The text is literal, not a pattern.
        assert_eq!(occurrences("a.b (copy)", "(copy)", false, false), vec![(4, 10)]);
        assert_eq!(occurrences("Ärger ärger", "ÄRGER", false, false), vec![(0, 6), (7, 13)]);
        // Whole word: \b on both sides (ASCII word characters).
        assert_eq!(occurrences("Car Carpet car", "car", false, true), vec![(0, 3), (11, 14)]);
        assert!(occurrences("Business Role", "Business Rol", false, true).is_empty());
        assert_eq!(replaced("Car Carpet", &q("car", false, true), "Bus"), "Bus Carpet");
        assert_eq!(replaced("Car Carpet", &q("car", false, false), "Bus"), "Bus Buspet");
        assert_eq!(replaced("Actor (copy)", &q(" (copy)", false, false), ""), "Actor");
        assert_eq!(replaced("aaa", &q("aa", false, false), "$1"), "$1a");
    }
}
