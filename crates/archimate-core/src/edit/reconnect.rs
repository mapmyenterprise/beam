//! Reconnect one end of a connection (Archi: drag a connection's end onto another object;
//! `ArchimateDiagramConnectionPolicy.getReconnectCommand` + `ReconnectDiagramConnectionCommand`,
//! knowledge/archi-internals/commands-and-editing.md §4.3), and set a relationship's end in the
//! model (jArchi `relationship.source = x`). Oracle: tests/fixtures/expected/reconnect*.archimate.
//!
//! An ArchiMate reconnect rewrites the model relationship and propagates to every view:
//! - the edited view (UI only): if the end's concept changes, every connection of the
//!   relationship there moves to the dropped object; same concept on another object: only this
//!   connection moves;
//! - other views (and all views for `set_relationship_end`): each connection moves to the first
//!   object showing the new concept, or is deleted with connections attached to it.
//!
//! `DiagramModelConnection.connect()` is disconnect + reconnect: the connection is taken out at
//! BOTH ends and appended again at both, even at the end that stays (list order changes).
//! A connection that ends up on one object at both ends gets Archi's three "circular" bendpoints.

use super::*;

impl Editor {
    /// Move the source (`source_end`) or target end of `connection` to diagram object `object`.
    pub(crate) fn cmd_reconnect(&mut self, connection: &str, object: &str, source_end: bool) -> Result<(), EditError> {
        let (view, conn) = self.find_connection(connection)?;
        // The dropped-on object: a figure, or a relationship's connection (not one that ends on this
        // connection, which would make a cycle; never a plain connection).
        let at = self.indexed();
        let (target_view, dropped_concept, dropped_plain) = match at.object(object) {
            Some((d, o)) => (d, o.archimate_element.clone(), matches!(o.kind.as_str(), "Note" | "Group" | "DiagramModelReference")),
            None => match at.connection(object) {
                Some((d, _, c)) if c.archimate_relationship.is_some() && !self.attached_to(connection, object) => (d, c.archimate_relationship.clone(), false),
                _ => return Err(EditError::NotFound { id: object.to_string() }),
            },
        };
        if target_view.common.id != view {
            return Err(EditError::InvalidParent { id: object.to_string() });
        }
        if (if source_end { &conn.source } else { &conn.target }) == object {
            return Err(EditError::Empty); // `canExecute`: not onto the same object
        }
        let Some(rel_id) = conn.archimate_relationship.clone() else {
            // Plain line: notes, groups and view references connect to anything.
            let other = if source_end { &conn.target } else { &conn.source };
            let plain_end = |id: &str| at.object(id).is_some_and(|(_, o)| matches!(o.kind.as_str(), "Note" | "Group" | "DiagramModelReference"));
            if !(dropped_plain || plain_end(other)) {
                return Err(EditError::InvalidParent { id: object.to_string() });
            }
            let ops = self.connect_ops(&conn, source_end, object);
            return self.commit(label(source_end), ops);
        };
        let new_concept = dropped_concept.ok_or_else(|| EditError::InvalidParent { id: object.to_string() })?;
        let ops = self.end_change_ops(&rel_id, &new_concept, source_end, Some((&view, connection, object)))?;
        self.commit(label(source_end), ops)
    }

    /// Set a relationship's source or target concept in the model (jArchi `rel.source = x`):
    /// every view's connection moves to the first object showing the new end, or is deleted.
    pub(crate) fn cmd_set_relationship_end(&mut self, relationship: &str, concept: &str, source_end: bool) -> Result<(), EditError> {
        if !self.indexed().is_concept(concept) {
            return Err(EditError::NotFound { id: concept.to_string() });
        }
        let ops = self.end_change_ops(relationship, concept, source_end, None)?;
        if ops.is_empty() {
            return Err(EditError::Empty);
        }
        self.commit(label(source_end), ops)
    }

    /// Ops for changing an end of `rel_id` to `new_concept`. `edited` = (view, connection, object)
    /// for a drag in the UI.
    fn end_change_ops(&self, rel_id: &str, new_concept: &str, source_end: bool, edited: Option<(&str, &str, &str)>) -> Result<Vec<Op>, EditError> {
        let at = self.indexed();
        let rel = at.relationship(rel_id).cloned().ok_or_else(|| EditError::NotFound { id: rel_id.to_string() })?;
        // Allowed between the new ends (the relationship itself ignored for junction rules).
        let (src, tgt) = if source_end { (new_concept, rel.target.as_str()) } else { (rel.source.as_str(), new_concept) };
        self.rules().check_ignoring(src, tgt, &rel.kind, Some(&rel.common.id)).map_err(|violation| EditError::NotAllowed { violation })?;
        let concept_changes = (if source_end { &rel.source } else { &rel.target }) != new_concept;

        // The views showing the relationship, in model order.
        let mut views: Vec<_> = at.shown_by(rel_id).filter_map(|c| at.diagram_of(c)).map(|d| (at.route(&d.common.id), d)).collect();
        views.sort_by(|a, b| a.0.cmp(&b.0));
        views.dedup_by(|a, b| a.1.common.id == b.1.common.id);
        let mut ops = Vec::new();
        for (_, d) in views {
            let mut matching = Vec::new();
            walk_objects(&d.children, &mut |o| {
                matching.extend(o.source_connections.iter().filter(|c| c.archimate_relationship.as_deref() == Some(rel_id)).cloned())
            });
            for m in matching {
                let end = if source_end { &m.source } else { &m.target };
                match edited {
                    Some((view, connection, object)) if d.common.id == view => {
                        if (concept_changes || m.common.id == connection) && end != object {
                            ops.extend(self.connect_ops(&m, source_end, object));
                        }
                    }
                    _ => {
                        // `DiagramModelUtils.findDiagramModelComponentsForArchimateConcept`: figures
                        // for an element, connections for a relationship.
                        let mut first = None;
                        walk_objects(&d.children, &mut |o| {
                            if first.is_none() && o.archimate_element.as_deref() == Some(new_concept) {
                                first = Some(o.common.id.clone());
                            }
                            if first.is_none() {
                                first =
                                    o.source_connections.iter().find(|c| c.archimate_relationship.as_deref() == Some(new_concept)).map(|c| c.common.id.clone());
                            }
                        });
                        // A relationship between itself and something else: its connection cannot end
                        // on itself (the file has no place for it), so it goes, too.
                        match first.filter(|f| !self.attached_to(&m.common.id, f)) {
                            Some(f) => {
                                if concept_changes && *end != f {
                                    ops.extend(self.connect_ops(&m, source_end, &f));
                                }
                            }
                            // The view doesn't show the new end: the connection goes, with the
                            // connections attached to it (their relationships stay in the model).
                            None => ops.extend(view_removal_ops(d, |_| false, |c| c.common.id == m.common.id)),
                        }
                    }
                }
            }
        }
        if concept_changes {
            let (s, t) = if source_end { (new_concept.to_string(), rel.target.clone()) } else { (rel.source.clone(), new_concept.to_string()) };
            ops.push(Op::SetEnds { id: rel_id.to_string(), source: s, target: t });
        }
        Ok(ops)
    }

    /// `connect(newSource, newTarget)`: out at both ends, appended at both ends, plus circular
    /// bendpoints if it now loops on one object.
    fn connect_ops(&self, c: &Connection, source_end: bool, object: &str) -> Vec<Op> {
        let (s, t) = if source_end { (object, c.target.as_str()) } else { (c.source.as_str(), object) };
        let mut ops = vec![
            Op::MoveConnectionEnd { id: c.common.id.clone(), source_end: true, object: s.to_string(), index: None },
            Op::MoveConnectionEnd { id: c.common.id.clone(), source_end: false, object: t.to_string(), index: None },
        ];
        ops.extend(self.circular_bendpoints(c, s, t));
        ops
    }

    /// Is `object` the connection itself, or a connection that ends on it (directly or through
    /// other connections)? Attaching to those would make a connection end on itself.
    fn attached_to(&self, connection: &str, object: &str) -> bool {
        let mut visited = std::collections::HashSet::new();
        let mut todo = vec![object.to_string()];
        while let Some(id) = todo.pop() {
            if id == connection {
                return true;
            }
            if !visited.insert(id.clone()) {
                continue;
            }
            if let Some((_, _, c)) = self.indexed().connection(&id) {
                todo.push(c.source.clone());
                todo.push(c.target.clone());
            }
        }
        false
    }

    /// The view holding `id` and a copy of the connection.
    fn find_connection(&self, id: &str) -> Result<(String, Connection), EditError> {
        let (d, _, c) = self.indexed().connection(id).ok_or_else(|| EditError::NotFound { id: id.to_string() })?;
        Ok((d.common.id.clone(), c.clone()))
    }

    /// `createBendPointsForCircularConnectionCommand`: when a connection without bendpoints ends up
    /// on the same object at both ends, three bendpoints make a loop.
    fn circular_bendpoints(&self, c: &Connection, s: &str, t: &str) -> Vec<Op> {
        if s != t || !c.bendpoints.is_empty() {
            return Vec::new();
        }
        let Some((_, o)) = self.indexed().object(s) else { return Vec::new() };
        let b = o.bounds.unwrap_or_default();
        let w = (if b.width == -1 { 100 } else { b.width } as f64 * 0.6).max(100.0) as i32;
        let h = (if b.height == -1 { 60 } else { b.height } as f64 * 0.6).max(60.0) as i32;
        let bp = |x: i32, y: i32| Bendpoint { start_x: x, start_y: y, end_x: x, end_y: y };
        vec![Op::SetBendpoints { id: c.common.id.clone(), bendpoints: vec![bp(w, 0), bp(w, h), bp(0, h)] }]
    }
}

fn label(source_end: bool) -> &'static str {
    if source_end {
        "Change Source Connection"
    } else {
        "Change Target Connection"
    }
}
