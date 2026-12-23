//! Dropping things from the model tree on a view (story 98), after Archi's
//! `ArchimateDNDEditPolicy.getDropCommand`: elements, relationships (with the ends that are missing on
//! the view) and views (as view references), laid out in a grid, with connections to what the view
//! already shows. Oracle: `tests/build-fixture-tree-drop.ajs` runs the policy in real Archi
//! (`tests/tree_drop_oracle.rs`).
//!
//! Archi collects relationships and figures in hash sets, so the order of the connections it adds
//! differs from run to run; Beam adds them in the model's order.

use super::*;
use crate::query::Ref;
use crate::validator::default_name;

/// What a drop adds, in Archi's order.
#[derive(Debug, Default, PartialEq)]
struct Dropped {
    /// Element ids; an element can be in it twice (both ends of a relationship to itself).
    elements: Vec<String>,
    relationships: Vec<String>,
    views: Vec<String>,
}

/// A figure or connection the drop adds.
struct Added {
    id: String,
    concept: String,
    /// The figure that holds connections starting here.
    owner: String,
}

fn push_unique(list: &mut Vec<String>, id: &str) {
    if !list.iter().any(|x| x == id) {
        list.push(id.to_string());
    }
}

/// Figures and connections of `view` that show `concept` (`findDiagramModelComponentsForArchimateConcept`).
fn shown_on(at: Indexed, view: &str, concept: &str) -> Vec<String> {
    at.in_model_order(at.shown_by(concept)).into_iter().filter(|id| at.diagram_of(id).is_some_and(|d| d.common.id == view)).map(str::to_string).collect()
}

/// `DiagramModelUtils.shouldBeHiddenConnection` with Archi's default preferences: a connection between
/// a figure and one directly in it, or on such a connection.
fn is_hidden(at: Indexed, connection: &str) -> bool {
    let Some((_, _, c)) = at.connection(connection) else { return false };
    if at.object(&c.source).is_some() && at.object(&c.target).is_some() {
        return at.parent(&c.source) == Some(&c.target) || at.parent(&c.target) == Some(&c.source);
    }
    let end = if at.connection(&c.source).is_some() { &c.source } else { &c.target };
    is_hidden(at, end)
}

/// `getElementsToAdd`: what the dropped tree items add to `view`. Folders and unknown ids add nothing.
fn gather(at: Indexed, view: &str, items: &[String]) -> Dropped {
    let mut out = Dropped::default();
    for id in items {
        if at.element(id).is_some() {
            push_unique(&mut out.elements, id);
        } else if let Some((_, source, target)) = at.relationship_ends(id) {
            let relationship_end = [source, target].into_iter().find(|e| at.kind(e) == Some(Kind::Relationship));
            // To or from another relationship: only if the view shows that one (not hidden by nesting).
            if relationship_end.is_some_and(|r| shown_on(at, view, r).iter().all(|c| is_hidden(at, c))) {
                continue;
            }
            push_unique(&mut out.relationships, id);
            for end in [source, target] {
                if at.element(end).is_some() && shown_on(at, view, end).is_empty() {
                    push_unique(&mut out.elements, end);
                }
            }
            // A relationship from an element to itself needs two figures.
            if source == target && at.element(source).is_some() {
                let figures = shown_on(at, view, source).len() + out.elements.iter().filter(|e| *e == source).count();
                if figures < 2 {
                    out.elements.push(source.to_string());
                }
            }
        } else if at.diagram(id).is_some() && id != view {
            push_unique(&mut out.views, id);
        }
    }
    out
}

impl Editor {
    /// The elements that dropping `items` (tree item ids) into `parent` adds, each once: the ones the
    /// nesting dialog can ask about ([`Editor::nesting_options`]).
    pub fn drop_elements(&self, parent: &str, items: &[String]) -> Vec<String> {
        let Ok(view) = self.container_view(parent) else { return Vec::new() };
        let mut elements = Vec::new();
        for e in gather(self.indexed(), &view, items).elements {
            push_unique(&mut elements, &e);
        }
        elements
    }

    /// Drop tree items on `parent` (a view or a figure to nest into) at `(x, y)` relative to it; one
    /// undo step "Add Elements". Items are laid out in rows, 150 px apart and 100 px down after 400 px.
    ///
    /// `connections`: also connect the new figures to everything on the view they have a
    /// relationship with (not while Ctrl is held); dropped relationships are always drawn.
    /// `relations`: the relationship types picked in the nesting dialog, `(element, type)`.
    /// Returns the new figures, then the connections of dropped relationships.
    pub(crate) fn cmd_drop_on_view(
        &mut self,
        parent: &str,
        items: &[String],
        x: i32,
        y: i32,
        connections: bool,
        relations: &[(String, String)],
    ) -> Result<Vec<String>, EditError> {
        let view = self.container_view(parent)?;
        let what = gather(self.indexed(), &view, items);
        let mut ops = Vec::new();
        let mut added: Vec<Added> = Vec::new();
        let mut result = Vec::new();

        // Elements first, then view references, in one grid.
        let (mut px, mut py) = (x, y);
        let mut next = || {
            let at = (px, py);
            px += 150;
            if px > x + 400 {
                px = x;
                py += 100;
            }
            at
        };
        for e in &what.elements {
            let kind = self.indexed().element(e).map(|e| e.kind.clone()).unwrap_or_default();
            let (px, py) = next();
            let object = self.new_object(e, &kind, px, py, None);
            let id = object.common.id.clone();
            added.push(Added { id: id.clone(), concept: e.clone(), owner: id.clone() });
            result.push(id);
            ops.push(Op::InsertObject { parent: parent.to_string(), index: None, object: Box::new(object) });
        }
        let figures = result.clone();
        for v in &what.views {
            let (x, y) = next();
            let (width, height) = catalog::default_size("DiagramModelReference");
            let object = DiagramObject {
                common: Common { id: self.ids.next_id(), extra_attrs: vec![("model".into(), v.clone())], ..Default::default() },
                kind: "DiagramModelReference".into(),
                bounds: Some(Bounds { x, y, width, height }),
                ..Default::default()
            };
            result.push(object.common.id.clone());
            ops.push(Op::InsertObject { parent: parent.to_string(), index: None, object: Box::new(object) });
        }

        let at = Indexed { model: &self.model, index: &self.index };
        let ids = &mut self.ids;
        let mut connect = |source: (&str, &str), target: &str, relationship: &str| {
            let connection = arm::new_connection(ids, source.0, target, relationship);
            let id = connection.common.id.clone();
            ops.push(Op::InsertConnection { owner: source.1.to_string(), index: None, target_index: None, connection: Box::new(connection) });
            id
        };
        let owner_of = |id: &str| connection_owner(at, id).unwrap_or_else(|| id.to_string());

        // Dropped relationships between figures the view already shows.
        for r in &what.relationships {
            let Some((_, source, target)) = at.relationship_ends(r) else { continue };
            for s in &shown_on(at, &view, source) {
                for t in &shown_on(at, &view, target) {
                    let drawn = shown_on(at, &view, r).iter().any(|c| at.connection(c).is_some_and(|(_, _, c)| &c.source == s && &c.target == t));
                    if s == t || drawn || is_hidden(at, s) || is_hidden(at, t) {
                        continue;
                    }
                    let owner = owner_of(s);
                    let id = connect((s, &owner), t, r);
                    result.push(id.clone());
                    added.push(Added { id, concept: r.clone(), owner });
                }
            }
        }

        // The relationships of everything added, to what was there and to each other.
        for (i, a) in added.iter().enumerate() {
            // One from the concept to itself is in both lists.
            let mut seen = std::collections::HashSet::new();
            for r in at.relationships_of(&a.concept).into_iter().filter(|r| seen.insert(*r)) {
                if !connections && !what.relationships.iter().any(|x| x == r) {
                    continue;
                }
                let Some((_, source, target)) = at.relationship_ends(r) else { continue };
                if target == a.concept {
                    for s in &shown_on(at, &view, source) {
                        connect((s, &owner_of(s)), &a.id, r);
                    }
                    // Only from here to there: the other direction comes when the other one's turn is.
                    for s in added.iter().enumerate().filter(|(j, s)| *j != i && s.concept == source).map(|(_, s)| s) {
                        connect((&s.id, &s.owner), &a.id, r);
                    }
                }
                if source == a.concept {
                    for t in &shown_on(at, &view, target) {
                        connect((&a.id, &a.owner), t, r);
                    }
                }
            }
        }

        // The nesting dialog's picks, for the (first) new figure of each element.
        let chosen: Vec<(String, String)> =
            relations.iter().map(|(e, kind)| (added.iter().find(|a| &a.concept == e).map_or_else(|| e.clone(), |a| a.id.clone()), kind.clone())).collect();
        self.commit_staged("Add Elements", ops, |at, ids| arm_ops(at, ids, parent, &figures, &chosen, &mut Vec::new()))?;
        Ok(result)
    }

    /// Relationships of type `kind` between the concepts of two diagram components, in that direction
    /// (`CreateDiagramArchimateConnectionWithDialogCommand.getExistingRelationshipsOfType`): Archi offers
    /// to show one of them instead of creating another (story 99). The name is as in Archi's dialog:
    /// the default name if there is none, and the specialization in brackets.
    pub fn existing_relationships(&self, kind: &str, source: &str, target: &str) -> Vec<Ref> {
        let at = self.indexed();
        let (Some(s), Some(t)) = (concept_shown(at, source), concept_shown(at, target)) else { return Vec::new() };
        at.in_model_order(at.outgoing(&s))
            .into_iter()
            .filter(|r| at.relationship_ends(r).is_some_and(|(k, _, end)| k == kind && end == t))
            .filter_map(|r| self.relationship_ref(r))
            .collect()
    }

    fn relationship_ref(&self, id: &str) -> Option<Ref> {
        let r = self.indexed().relationship(id)?;
        let mut name = r.common.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| default_name(&r.kind));
        let specialization = crate::tables::specialization(&self.model, &r.common);
        if !specialization.is_empty() {
            name = format!("{name} ({specialization})");
        }
        Some(Ref { id: id.to_string(), name, kind: r.kind.clone() })
    }
}

/// The concept a figure or connection shows.
pub(super) fn concept_shown(at: Indexed, id: &str) -> Option<String> {
    match at.kind(id)? {
        Kind::Object => at.object(id)?.1.archimate_element.clone(),
        Kind::Connection => at.connection(id)?.2.archimate_relationship.clone(),
        _ => None,
    }
}
