//! The Magic Connector's "Create Element" (story 90a): `MagicConnectionCreationTool.createElementAndConnection`,
//! a `CompoundCommand` of `CreateNewDiagramObjectCommand` + `CreateNewConnectionCommand`. Oracle:
//! `tests/build-fixture-magic-connector.ajs` runs those commands in real Archi (`tests/magic_oracle.rs`).

use super::*;
use crate::validator::default_name;

impl Editor {
    /// The Magic Connector's menu for a connection from diagram component `source` (a figure or a
    /// relationship's connection) to empty space; empty when `source` shows no concept.
    pub fn magic_new_target_menu(&self, source: &str) -> Vec<crate::magic::MagicRelation> {
        let at = self.indexed();
        let concept = at
            .object(source)
            .and_then(|(_, o)| o.archimate_element.clone())
            .or_else(|| at.connection(source).and_then(|(_, _, c)| c.archimate_relationship.clone()));
        concept.map(|c| crate::magic::new_target_menu(&self.rules(), &c)).unwrap_or_default()
    }

    /// A new element of type `kind` at `(x, y)` in `parent` (relative to it) and a relationship of
    /// type `relationship` from the concept of `source` (a figure, or a relationship's connection,
    /// of the same view) to it, with its connection; one undo step "Create Element".
    ///
    /// As Archi's `ArchimateDiagramModelFactory` makes them: the element has its type's default
    /// name ("Business Role", "Course of Action", "Junction") and goes into its default folder;
    /// its figure has the explicit default size and the type's text alignment; the relationship
    /// has no name and goes into the Relations folder. Checked with Archi's rules for a new target.
    pub(crate) fn cmd_create_element_and_connection(
        &mut self,
        parent: &str,
        kind: &str,
        x: i32,
        y: i32,
        source: &str,
        relationship: &str,
    ) -> Result<Vec<Created>, EditError> {
        let t = catalog::element_type(kind).ok_or_else(|| EditError::UnknownType { kind: kind.to_string() })?;
        let folder = self.top_folder(t.folder)?;
        let relations = self.top_folder(FOLDER_RELATIONS)?;
        let view = self.container_view(parent)?;
        let at = self.indexed();
        let source_concept = at
            .object(source)
            .filter(|(d, _)| d.common.id == view)
            .and_then(|(_, o)| o.archimate_element.clone())
            .or_else(|| at.connection(source).filter(|(d, _, _)| d.common.id == view).and_then(|(_, _, c)| c.archimate_relationship.clone()))
            .ok_or_else(|| EditError::NotFound { id: source.to_string() })?;
        let owner = connection_owner(at, source).ok_or_else(|| EditError::NotFound { id: source.to_string() })?;
        self.rules().check_new_target(&source_concept, kind, relationship).map_err(|violation| EditError::NotAllowed { violation })?;

        let element = Element { common: Common { id: self.ids.next_id(), name: Some(default_name(kind)), ..Default::default() }, kind: kind.to_string() };
        let element_id = element.common.id.clone();
        let object = self.new_object(&element_id, kind, x, y, None);
        let object_id = object.common.id.clone();
        let rel = Relationship {
            common: Common { id: self.ids.next_id(), ..Default::default() },
            kind: relationship.to_string(),
            source: source_concept,
            target: element_id.clone(),
        };
        let rel_id = rel.common.id.clone();
        let connection = arm::new_connection(&mut self.ids, source, &object_id, &rel_id);
        let created = vec![
            Created { concept: Some(element_id), diagram: object_id },
            Created { concept: Some(rel_id), diagram: connection.common.id.clone() },
        ];
        self.commit(
            "Create Element",
            vec![
                Op::InsertItem { folder, index: None, item: Item::Element(Box::new(element)) },
                Op::InsertObject { parent: parent.to_string(), index: None, object: Box::new(object) },
                Op::InsertItem { folder: relations, index: None, item: Item::Relationship(Box::new(rel)) },
                Op::InsertConnection { owner, index: None, target_index: None, connection: Box::new(connection) },
            ],
        )?;
        Ok(created)
    }
}
