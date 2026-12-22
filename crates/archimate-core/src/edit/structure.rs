//! Model-structure commands: concepts without a view, relationships, views, folders, adding to a
//! view without ARM, deleting views and folders. Used by jArchi scripts (`model.createElement`,
//! `folder.createFolder`, `view.add`, `delete()`, ...; knowledge/jarchi-in-beam.md §1.7) and by the
//! model tree. Errors are structural; callers word them (scripts use jArchi's texts).

use super::*;

impl Editor {
    /// Folder for a new object: `folder` if it is the top-level folder of `kind` or inside it,
    /// else that top-level folder (jArchi: a wrong folder silently means the default one).
    fn folder_for(&self, folder: Option<&str>, kind: &str) -> Result<String, EditError> {
        let top = self.model.folders.iter().find(|f| f.kind.as_deref() == Some(kind)).ok_or_else(|| EditError::MissingFolder { folder: kind.to_string() })?;
        fn contains(f: &Folder, id: &str) -> bool {
            f.common.id == id || f.folders.iter().any(|s| contains(s, id))
        }
        Ok(match folder {
            Some(id) if contains(top, id) => id.to_string(),
            _ => top.common.id.clone(),
        })
    }

    /// New element in a folder (no view). Returns its id.
    pub(crate) fn cmd_create_concept(&mut self, kind: &str, name: &str, folder: Option<&str>) -> Result<String, EditError> {
        let t = catalog::element_type(kind).ok_or_else(|| EditError::UnknownType { kind: kind.to_string() })?;
        let folder = self.folder_for(folder, t.folder)?;
        let element = Element { common: Common { id: self.ids.next_id(), name: non_empty(name), ..Default::default() }, kind: kind.to_string() };
        let id = element.common.id.clone();
        self.commit(&format!("New {}", spaced(kind)), vec![Op::InsertItem { folder, index: None, item: Item::Element(Box::new(element)) }])?;
        Ok(id)
    }

    /// New relationship between two concepts, checked with Archi's rules (junctions included).
    pub(crate) fn cmd_create_relationship(&mut self, kind: &str, name: &str, source: &str, target: &str, folder: Option<&str>) -> Result<String, EditError> {
        if !crate::rules::RELATIONSHIPS.contains(&kind) {
            return Err(EditError::UnknownType { kind: kind.to_string() });
        }
        self.rules().check(source, target, kind).map_err(|violation| EditError::NotAllowed { violation })?;
        let folder = self.folder_for(folder, FOLDER_RELATIONS)?;
        let r = Relationship {
            common: Common { id: self.ids.next_id(), name: non_empty(name), ..Default::default() },
            kind: kind.to_string(),
            source: source.to_string(),
            target: target.to_string(),
        };
        let id = r.common.id.clone();
        self.commit(
            &format!("New {}", spaced(kind.trim_end_matches("Relationship"))),
            vec![Op::InsertItem { folder, index: None, item: Item::Relationship(Box::new(r)) }],
        )?;
        Ok(id)
    }

    /// New, empty ArchiMate view.
    pub(crate) fn cmd_create_view(&mut self, name: &str, folder: Option<&str>) -> Result<String, EditError> {
        let folder = self.folder_for(folder, catalog::FOLDER_DIAGRAMS)?;
        let d = Diagram { common: Common { id: self.ids.next_id(), name: non_empty(name), ..Default::default() }, viewpoint: None, children: vec![] };
        let id = d.common.id.clone();
        self.commit("New View", vec![Op::InsertItem { folder, index: None, item: Item::Diagram(Box::new(d)) }])?;
        Ok(id)
    }

    /// A new view with what the visualiser shows for `query` (Archi's Generate View, laid out as
    /// the visualiser does), in the Views folder; one undo step. Returns the view id.
    pub(crate) fn cmd_generate_view(&mut self, query: &crate::visualiser::VisualQuery, name: &str, viewpoint: &str) -> Result<String, EditError> {
        let folder = self.folder_for(None, catalog::FOLDER_DIAGRAMS)?;
        let id = self.ids.next_id();
        let ids = &mut self.ids;
        let d = crate::visualiser::generate_diagram(&self.model, query, &id, name, viewpoint, |_| ids.next_id());
        self.commit("Generate View", vec![Op::InsertItem { folder, index: None, item: Item::Diagram(Box::new(d)) }])?;
        Ok(id)
    }

    /// New user folder at the end of `parent`'s sub-folders.
    pub(crate) fn cmd_create_folder(&mut self, parent: &str, name: &str) -> Result<String, EditError> {
        let f = Folder { common: Common { id: self.ids.next_id(), name: non_empty(name), ..Default::default() }, kind: None, ..Default::default() };
        let id = f.common.id.clone();
        self.commit("New Folder", vec![Op::InsertFolder { parent: parent.to_string(), index: None, folder: Box::new(f) }])?;
        Ok(id)
    }

    /// Top-level folder that holds `id` (a folder, concept or view).
    fn top_of(&self, id: &str) -> Option<&Folder> {
        let at = self.indexed();
        if !matches!(at.kind(id)?, Kind::Folder | Kind::Element | Kind::Relationship | Kind::Diagram | Kind::Other) {
            return None;
        }
        let mut cur = id;
        while let Some(parent) = at.parent(cur).filter(|p| *p != self.model.common.id) {
            cur = parent;
        }
        self.model.folders.iter().find(|t| t.common.id == cur)
    }

    /// Move a concept, view or user folder into `folder` (end of the list). The folder must be
    /// in the same top-level folder, and a folder can't go into itself (`InvalidParent`).
    pub(crate) fn cmd_move_to_folder(&mut self, id: &str, folder: &str) -> Result<(), EditError> {
        let invalid = || EditError::InvalidParent { id: folder.to_string() };
        let (from_top, to_top) = (self.top_of(id).ok_or_else(|| EditError::NotFound { id: id.to_string() })?, self.top_of(folder).ok_or_else(invalid)?);
        if from_top.common.id != to_top.common.id {
            return Err(invalid());
        }
        let at = self.indexed();
        let ops = if let Some(f) = at.folder(id) {
            if from_top.common.id == id || self.index.is_within(folder, id) {
                return Err(invalid());
            }
            vec![Op::RemoveFolder { id: id.to_string() }, Op::InsertFolder { parent: folder.to_string(), index: None, folder: Box::new(f.clone()) }]
        } else {
            let item = at.item(id).ok_or_else(|| EditError::NotFound { id: id.to_string() })?.clone();
            vec![Op::RemoveItem { id: id.to_string() }, Op::InsertItem { folder: folder.to_string(), index: None, item }]
        };
        self.commit("Move", ops)
    }

    /// Put an element on a view without ARM (jArchi `view.add(element, x, y, w, h)`). `parent` is
    /// the view or a diagram object; bounds relative to it; -1 = the type's default size.
    pub(crate) fn cmd_add_element_to_view(&mut self, parent: &str, element: &str, b: Bounds) -> Result<String, EditError> {
        let kind = self.indexed().element(element).map(|e| e.kind.clone()).ok_or_else(|| EditError::NotFound { id: element.to_string() })?;
        self.container_view(parent)?;
        let (dw, dh) = catalog::default_size(&kind);
        let size = (if b.width < 0 { dw } else { b.width }, if b.height < 0 { dh } else { b.height });
        let object = self.new_object(element, &kind, b.x, b.y, Some(size));
        let id = object.common.id.clone();
        self.commit("Add to View", vec![Op::InsertObject { parent: parent.to_string(), index: None, object: Box::new(object) }])?;
        Ok(id)
    }

    /// Show a relationship on a view between two of its objects, which must show the
    /// relationship's source and target (jArchi `view.add(relationship, src, tgt)`).
    pub(crate) fn cmd_add_relationship_to_view(&mut self, relationship: &str, source: &str, target: &str) -> Result<String, EditError> {
        let at = self.indexed();
        let r = at.relationship(relationship).cloned().ok_or_else(|| EditError::NotFound { id: relationship.to_string() })?;
        let (sv, so) = at.object(source).ok_or_else(|| EditError::NotFound { id: source.to_string() })?;
        let (tv, to) = at.object(target).ok_or_else(|| EditError::NotFound { id: target.to_string() })?;
        if sv.common.id != tv.common.id {
            return Err(EditError::InvalidParent { id: target.to_string() });
        }
        if so.archimate_element.as_deref() != Some(r.source.as_str()) || to.archimate_element.as_deref() != Some(r.target.as_str()) {
            return Err(EditError::EndsMismatch);
        }
        let connection = crate::arm::new_connection(&mut self.ids, source, target, relationship);
        let id = connection.common.id.clone();
        self.commit(
            "Add to View",
            vec![Op::InsertConnection { owner: source.to_string(), index: None, target_index: None, connection: Box::new(connection) }],
        )?;
        Ok(id)
    }

    /// Ops that delete a view: view references to it on other views, then the view.
    pub(super) fn view_deletion_ops(&self, id: &str) -> Vec<Op> {
        let mut ops = Vec::new();
        for d in self.model.diagrams().filter(|d| d.common.id != id) {
            let refers = |o: &DiagramObject| o.kind == "DiagramModelReference" && o.common.extra_attrs.iter().any(|(k, v)| k == "model" && v == id);
            ops.extend(view_removal_ops(d, refers, |_| false));
        }
        ops.push(Op::RemoveItem { id: id.to_string() });
        ops
    }

    pub(crate) fn cmd_delete_view(&mut self, id: &str) -> Result<(), EditError> {
        self.diagram(id)?;
        let ops = self.view_deletion_ops(id);
        self.commit("Delete", ops)
    }

    /// Delete a user folder with everything in it: concepts with Archi's cascade, views with
    /// their references, then the folder.
    pub(crate) fn cmd_delete_folder(&mut self, id: &str) -> Result<(), EditError> {
        let ops = self.folder_deletion_ops(id)?;
        self.commit("Delete", ops)
    }

    /// Ops that delete a user folder with everything in it (see [`Editor::delete_folder`]).
    pub(super) fn folder_deletion_ops(&self, id: &str) -> Result<Vec<Op>, EditError> {
        let f = self.indexed().folder(id).ok_or_else(|| EditError::NotFound { id: id.to_string() })?;
        if f.kind.is_some() {
            return Err(EditError::InvalidParent { id: id.to_string() });
        }
        let mut concepts = Vec::new();
        let mut views = Vec::new();
        fn collect(f: &Folder, concepts: &mut Vec<String>, views: &mut Vec<String>) {
            for item in &f.items {
                match item {
                    Item::Element(e) => concepts.push(e.common.id.clone()),
                    Item::Relationship(r) => concepts.push(r.common.id.clone()),
                    Item::Diagram(d) => views.push(d.common.id.clone()),
                    Item::Other(_) => {}
                }
            }
            for s in &f.folders {
                collect(s, concepts, views);
            }
        }
        collect(f, &mut concepts, &mut views);
        let mut ops = if concepts.is_empty() { Vec::new() } else { self.model_deletion_ops(&concepts)? };
        for v in &views {
            // Views in the folder go with it; references to them elsewhere are removed.
            ops.extend(self.view_deletion_ops(v).into_iter().filter(|op| !matches!(op, Op::RemoveItem { id } if id == v)));
        }
        ops.push(Op::RemoveFolder { id: id.to_string() });
        Ok(ops)
    }

    /// Delete one diagram object or connection from its view (with attached connections).
    pub(crate) fn cmd_delete_diagram_component(&mut self, id: &str) -> Result<(), EditError> {
        let view = self
            .model
            .diagrams()
            .find(|d| {
                let mut found = false;
                walk_objects(&d.children, &mut |o| found |= o.common.id == id || o.source_connections.iter().any(|c| c.common.id == id));
                found
            })
            .map(|d| d.common.id.clone())
            .ok_or_else(|| EditError::NotFound { id: id.to_string() })?;
        self.cmd_delete_from_view(&view, &[id.to_string()])
    }

    /// Replace a whole property list (jArchi `prop()` writes, which can touch several entries).
    pub(crate) fn cmd_set_properties(&mut self, id: &str, properties: Vec<Property>) -> Result<(), EditError> {
        if self.properties(id)? == properties {
            return Err(EditError::Empty);
        }
        self.commit("Properties", vec![Op::SetProperties { id: id.to_string(), properties }])
    }

    /// Set or remove any stored attribute (`None` = back to the default).
    pub(crate) fn cmd_set_attribute(&mut self, id: &str, key: &str, value: Option<&str>) -> Result<(), EditError> {
        self.commit("Set", vec![Op::SetAttr { id: id.to_string(), key: key.to_string(), value: value.map(str::to_string) }])
    }

    /// Set or clear (`""` or `None`) a feature, like Archi's `FeatureCommand` (an empty value
    /// removes it): `labelExpression` on figures, connections and folders, `nameVisible` …
    /// The same feature on several objects is one step (a label expression for a multi-selection).
    pub(crate) fn cmd_set_feature(&mut self, ids: &[String], name: &str, value: Option<&str>) -> Result<(), EditError> {
        let label = if name == "labelExpression" { "Label Expression" } else { "Set" };
        let value = value.filter(|v| !v.is_empty()).map(str::to_string);
        let ops = ids.iter().map(|id| Op::SetFeature { id: id.clone(), name: name.to_string(), value: value.clone() }).collect();
        self.commit(label, ops)
    }
}

impl Editor {
    /// New Group on a view or in a container (Archi's palette "Group": name "Group", text left,
    /// 400 x 140 by default; `ArchimateDiagramModelFactory`, `GroupUIProvider`).
    pub(crate) fn cmd_create_group(&mut self, parent: &str, x: i32, y: i32, width: i32, height: i32) -> Result<String, EditError> {
        self.container_view(parent)?;
        let object = DiagramObject {
            common: Common {
                id: self.ids.next_id(),
                name: Some("Group".into()),
                extra_attrs: vec![("textAlignment".into(), "1".into())],
                ..Default::default()
            },
            kind: "Group".into(),
            bounds: Some(Bounds { x, y, width: if width < 0 { 400 } else { width }, height: if height < 0 { 140 } else { height } }),
            ..Default::default()
        };
        let id = object.common.id.clone();
        self.commit("New Group", vec![Op::InsertObject { parent: parent.to_string(), index: None, object: Box::new(object) }])?;
        Ok(id)
    }

    /// New Note (text left, 185 x 80 by default; `NoteUIProvider`).
    pub(crate) fn cmd_create_note(&mut self, parent: &str, x: i32, y: i32, width: i32, height: i32, text: &str) -> Result<String, EditError> {
        self.container_view(parent)?;
        let mut common = Common { id: self.ids.next_id(), extra_attrs: vec![("textAlignment".into(), "1".into())], ..Default::default() };
        if !text.is_empty() {
            let mut n = crate::xml::Node::new("content");
            n.text = text.to_string();
            common.extra_children.push(n);
        }
        let object = DiagramObject {
            common,
            kind: "Note".into(),
            bounds: Some(Bounds { x, y, width: if width < 0 { 185 } else { width }, height: if height < 0 { 80 } else { height } }),
            ..Default::default()
        };
        let id = object.common.id.clone();
        self.commit("New Note", vec![Op::InsertObject { parent: parent.to_string(), index: None, object: Box::new(object) }])?;
        Ok(id)
    }

    /// A note's text.
    pub(crate) fn cmd_set_note_text(&mut self, id: &str, text: &str) -> Result<(), EditError> {
        self.commit("Note Text", vec![Op::SetContent { id: id.to_string(), content: non_empty(text) }])
    }

    /// Plain connection (no relationship) between two objects of one view, e.g. from a note.
    pub(crate) fn cmd_create_plain_connection(&mut self, source: &str, target: &str) -> Result<String, EditError> {
        // Either end may be a relationship's connection (a note attached to a relationship); a
        // plain connection cannot be an end (jArchi createConnection, conn-from-conn oracle).
        let at = self.indexed();
        let view_of = |id: &str| {
            at.object(id)
                .map(|(d, _)| d)
                .or_else(|| at.connection(id).filter(|(_, _, c)| c.archimate_relationship.is_some()).map(|(d, _, _)| d))
                .ok_or_else(|| EditError::NotFound { id: id.to_string() })
        };
        let (sv, tv) = (view_of(source)?, view_of(target)?);
        let owner = connection_owner(at, source).ok_or_else(|| EditError::NotFound { id: source.to_string() })?;
        if sv.common.id != tv.common.id || source == target {
            return Err(EditError::InvalidParent { id: target.to_string() });
        }
        let connection = Connection {
            common: Common { id: self.ids.next_id(), ..Default::default() },
            kind: String::new(),
            source: source.to_string(),
            target: target.to_string(),
            ..Default::default()
        };
        let id = connection.common.id.clone();
        self.commit("New Connection", vec![Op::InsertConnection { owner, index: None, target_index: None, connection: Box::new(connection) }])?;
        Ok(id)
    }
}
