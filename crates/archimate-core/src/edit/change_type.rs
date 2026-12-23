//! Change the type of concepts: Archi's "Set Concept Type" (`SetConceptTypeCommandFactory`, story
//! 97, knowledge/archi-internals/commands-and-editing.md §4.7). Oracle:
//! tests/build-fixture-change-type.ajs.
//!
//! A concept of another type is a new concept with a new id: name, documentation, properties and
//! features are copied, the specialization and the type's own attributes are not. Relationships and
//! figures move to it, and the old one goes. Relationships that the new type makes invalid become
//! Associations. Everything is checked against the model as it is when the command runs.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::rules;

const ASSOCIATION: &str = "AssociationRelationship";
const JUNCTION: &str = "Junction";

impl Editor {
    /// Change the type of `ids`: an element type changes the elements among them (junctions stay),
    /// a relationship type the relationships. `convert`: the relationships the user agreed to turn
    /// into Associations; if others would become invalid by now, nothing changes
    /// ([`EditError::Changed`]). `note`: "(Changed from …)" in their documentation. Returns the ids
    /// of the new concepts, in the order of `ids`.
    pub(crate) fn cmd_change_type(&mut self, ids: &[String], kind: &str, convert: Option<&[String]>, note: bool) -> Result<Vec<String>, EditError> {
        if kind.ends_with("Relationship") {
            return self.change_relationship_type(ids, kind);
        }
        if kind == JUNCTION || catalog::element_type(kind).is_none() {
            return Err(EditError::UnknownType { kind: kind.to_string() });
        }
        let elements = self.elements_to_change(ids, kind)?;
        if elements.is_empty() {
            return Err(EditError::Empty);
        }
        let folder = catalog::element_type(kind).map_or("other", |t| t.folder);
        let map: Vec<(String, String)> = elements.into_iter().map(|id| (id, self.ids.next_id())).collect();
        let mut ops = Vec::new();
        for (old, new) in &map {
            let old_element = self.indexed().element(old).ok_or_else(|| not_found(old))?;
            let item = Item::Element(Box::new(Element { common: copied(&old_element.common, new), kind: kind.to_string() }));
            let folder = self.folder_for(self.indexed().parent(old), folder)?;
            ops.push(Op::InsertItem { folder, index: None, item });
        }
        ops.extend(replace_ops(self.indexed(), &map));
        let created: Vec<String> = map.into_iter().map(|(_, new)| new).collect();
        let changed = created.clone();
        self.commit_staged("Set Element Type", ops, move |at, next| {
            // `changeInvalidRelations`, on the model with the new elements in place.
            let invalid = invalid_relationships(at, &changed);
            if let Some(id) = convert.and_then(|agreed| invalid.iter().find(|id| !agreed.contains(id))) {
                return Err(EditError::Changed { id: id.clone() });
            }
            let map: Vec<(String, String)> = invalid.into_iter().map(|id| (id, next.next_id())).collect();
            relationship_ops(at, &map, ASSOCIATION, note)
        })?;
        Ok(created)
    }

    /// `createSetRelationTypeCommand`: relationships already of the type, or that may not have it,
    /// stay as they are; if that leaves nothing to do, the first refusal is the error.
    fn change_relationship_type(&mut self, ids: &[String], kind: &str) -> Result<Vec<String>, EditError> {
        let at = self.indexed();
        let mut refused = None;
        let mut change = Vec::new();
        for id in unique(ids) {
            match at.kind(id).ok_or_else(|| not_found(id))? {
                Kind::Relationship if at.concept_type(id) != Some(kind) => match valid_for_relationship(at, id, kind) {
                    Ok(()) => change.push(id.clone()),
                    Err(v) => refused = refused.or(Some(v)),
                },
                _ => {}
            }
        }
        if change.is_empty() {
            return Err(refused.map_or(EditError::Empty, |violation| EditError::NotAllowed { violation }));
        }
        let map: Vec<(String, String)> = change.into_iter().map(|id| (id, self.ids.next_id())).collect();
        let ops = relationship_ops(self.indexed(), &map, kind, false)?;
        self.commit("Set Relation Type", ops)?;
        Ok(map.into_iter().map(|(_, new)| new).collect())
    }

    /// The elements among `ids` that a change to `kind` changes.
    fn elements_to_change(&self, ids: &[String], kind: &str) -> Result<Vec<String>, EditError> {
        let at = self.indexed();
        let mut out = Vec::new();
        for id in unique(ids) {
            let k = at.kind(id).ok_or_else(|| not_found(id))?;
            if k == Kind::Element && !matches!(at.concept_type(id), Some(t) if t == kind || t == JUNCTION) {
                out.push(id.clone());
            }
        }
        Ok(out)
    }

    /// The relationships that would become Associations if the elements among `ids` got type `kind`
    /// (Archi asks before that, `isValidTypeForElement`).
    pub fn type_change_conversions(&self, ids: &[String], kind: &str) -> Vec<String> {
        let at = self.indexed();
        let changed: HashSet<String> = self.elements_to_change(ids, kind).unwrap_or_default().into_iter().collect();
        let type_of = |id: &str| if changed.contains(id) { kind.to_string() } else { at.concept_type(id).unwrap_or_default().to_string() };
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for id in unique(ids).filter(|id| changed.contains(*id)) {
            for r in relationships_of(at, id) {
                let Some((rk, source, target)) = at.relationship_ends(r) else { continue };
                if !rules::is_allowed(&type_of(source), &type_of(target), rk) && valid_for_relationship_kinds(at, r, &type_of) && seen.insert(r.to_string()) {
                    out.push(r.to_string());
                }
            }
        }
        out
    }

    /// The relationship types at least one of the relationships among `ids` can change to (Archi's
    /// menu enables those), in Archi's order.
    pub fn relationship_type_choices(&self, ids: &[String]) -> Vec<&'static str> {
        let at = self.indexed();
        let relationships: Vec<&String> = unique(ids).filter(|id| at.kind(id) == Some(Kind::Relationship)).collect();
        let fits = |kind: &str| relationships.iter().any(|id| at.concept_type(id) != Some(kind) && valid_for_relationship(at, id, kind).is_ok());
        rules::RELATIONSHIPS.iter().copied().filter(|k| fits(k)).collect()
    }
}

fn not_found(id: &str) -> EditError {
    EditError::NotFound { id: id.to_string() }
}

fn unique(ids: &[String]) -> impl Iterator<Item = &String> {
    let mut seen = HashSet::new();
    ids.iter().filter(move |id| seen.insert(id.as_str()))
}

/// `ids` as they stand in the model. The index lists them in the order this session changed them,
/// which another client or the server need not share; the new ids must come out the same there.
fn in_model_order<'a>(at: Indexed<'a>, ids: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut ids: Vec<&str> = ids.collect();
    ids.sort_by_cached_key(|id| at.route(id));
    ids
}

/// The relationships starting at `concept`, then those ending there.
fn relationships_of<'a>(at: Indexed<'a>, concept: &str) -> Vec<&'a str> {
    let mut out = in_model_order(at, at.outgoing(concept));
    out.extend(in_model_order(at, at.incoming(concept)));
    out
}

/// What a concept of another type takes over: name, documentation, properties and features.
fn copied(old: &Common, id: &str) -> Common {
    Common {
        id: id.to_string(),
        name: old.name.clone(),
        documentation: old.documentation.clone(),
        properties: old.properties.clone(),
        extra_attrs: Vec::new(),
        extra_children: old.extra_children.iter().filter(|n| n.name == "feature").cloned().collect(),
    }
}

/// `isValidTypeForRelationship`: Archi's full rules between its ends. The relationship itself counts
/// among those on a junction, so one that touches a junction can't change (its old type is in the way).
fn valid_for_relationship(at: Indexed<'_>, id: &str, kind: &str) -> Result<(), rules::Violation> {
    let (_, source, target) = at.relationship_ends(id).ok_or_else(|| rules::Violation::DanglingReference { id: id.to_string() })?;
    Rules::indexed(at).check(source, target, kind)?;
    // Relationships from and to a relationship are Associations, which every type allows; checked as Archi does.
    for r in at.outgoing(id).chain(at.incoming(id)) {
        let Some((rk, s, t)) = at.relationship_ends(r) else { continue };
        let type_of = |c: &str| if c == id { kind.to_string() } else { at.concept_type(c).unwrap_or_default().to_string() };
        if !rules::is_allowed(&type_of(s), &type_of(t), rk) {
            return Err(rules::Violation::NotAllowed);
        }
    }
    Ok(())
}

/// Can relationship `id` become an Association when its ends have the types `type_of` gives? Not at
/// a junction (see [`valid_for_relationship`]), unless it is one already.
fn valid_for_relationship_kinds(at: Indexed<'_>, id: &str, type_of: &dyn Fn(&str) -> String) -> bool {
    let Some((kind, source, target)) = at.relationship_ends(id) else { return false };
    let (s, t) = (type_of(source), type_of(target));
    kind != ASSOCIATION && s != JUNCTION && t != JUNCTION && rules::is_allowed(&s, &t, ASSOCIATION)
}

/// The relationships of `concepts` whose type the matrix does not allow between their ends and that
/// can become Associations; the others stay, as in Archi (the Validator reports them).
fn invalid_relationships(at: Indexed<'_>, concepts: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for c in concepts {
        for r in relationships_of(at, c) {
            let Some((kind, source, target)) = at.relationship_ends(r) else { continue };
            let type_of = |id: &str| at.concept_type(id).unwrap_or_default().to_string();
            if rules::is_allowed(&type_of(source), &type_of(target), kind) || !seen.insert(r.to_string()) {
                continue;
            }
            if kind != ASSOCIATION && valid_for_relationship(at, r, ASSOCIATION).is_ok() {
                out.push(r.to_string());
            }
        }
    }
    out
}

/// Ops that give the relationships in `map` (old id, new id) another type.
fn relationship_ops(at: Indexed<'_>, map: &[(String, String)], kind: &str, note: bool) -> Result<Vec<Op>, EditError> {
    let new: HashMap<&str, &str> = map.iter().map(|(o, n)| (o.as_str(), n.as_str())).collect();
    let end = |id: &str| new.get(id).copied().unwrap_or(id).to_string();
    let relations = at.model.folders.iter().find(|f| f.kind.as_deref() == Some("relations")).map(|f| f.common.id.as_str());
    let mut ops = Vec::new();
    for (old, id) in map {
        let r = at.relationship(old).ok_or_else(|| not_found(old))?;
        let mut common = copied(&r.common, id);
        if note {
            let from = format!("(Changed from {})", crate::validator::default_name(&r.kind));
            common.documentation = Some(match common.documentation.as_deref() {
                Some(d) if !d.is_empty() => format!("{from}\n\n{d}"),
                _ => from,
            });
        }
        // Its folder, if that is in the relationships' top-level folder, else that folder.
        let relations = relations.ok_or_else(|| EditError::MissingFolder { folder: "relations".into() })?;
        let folder = at.parent(old).filter(|f| at.index.is_within(f, relations)).unwrap_or(relations).to_string();
        let item = Item::Relationship(Box::new(Relationship { common, kind: kind.to_string(), source: end(&r.source), target: end(&r.target) }));
        ops.push(Op::InsertItem { folder, index: None, item });
    }
    ops.extend(replace_ops(at, map));
    Ok(ops)
}

/// Ops that put the new concepts of `map` (old id, new id) in the place of the old ones, once they
/// are inserted: relationship ends, figures and connections, then the old concepts go.
fn replace_ops(at: Indexed<'_>, map: &[(String, String)]) -> Vec<Op> {
    let new: HashMap<&str, &str> = map.iter().map(|(o, n)| (o.as_str(), n.as_str())).collect();
    let end = |id: &str| new.get(id).copied().unwrap_or(id).to_string();
    let mut ops = Vec::new();
    let mut seen = HashSet::new();
    for (old, _) in map {
        for r in relationships_of(at, old) {
            // One that is replaced itself was inserted with its new ends.
            if new.contains_key(r) || !seen.insert(r) {
                continue;
            }
            if let Some((_, source, target)) = at.relationship_ends(r) {
                ops.push(Op::SetEnds { id: r.to_string(), source: end(source), target: end(target) });
            }
        }
    }
    for (old, id) in map {
        for shown in in_model_order(at, at.shown_by(old)) {
            ops.push(Op::SetConcept { id: shown.to_string(), concept: id.clone() });
            // The figure gets the new type's default figure (`DEFAULT_FIGURE_PREFIX`, 0).
            if at.object(shown).is_some_and(|(_, o)| o.common.extra_attrs.iter().any(|(k, _)| k == "type")) {
                ops.push(Op::SetAttr { id: shown.to_string(), key: "type".into(), value: None });
            }
        }
    }
    ops.extend(map.iter().map(|(old, _)| Op::RemoveItem { id: old.clone() }));
    ops
}
