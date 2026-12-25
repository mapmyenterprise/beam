//! Specializations (Archi's profiles, backlog 14): Archi's Specializations Manager
//! (`ED/tools/ProfilesManagerDialog`, one "Change Specializations" step on OK) and the inspector's
//! Specialization section (`ED/propertysections/SpecializationSection`, `SetProfileCommand`).
//! Knowledge: knowledge/archi-internals/metamodel.md §3, file-format.md §4.2.
//!
//! In the file a specialization is `<profile name=… id=… imagePath=… conceptType=…/>`, the last
//! children of the model; a concept names its specialization in `profiles="id"` right after its id
//! (only the first one counts, Archi sets one).

use std::collections::HashMap;

use crate::xml::Node;

use super::*;

/// A specialization as the manager edits it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Specialization {
    /// `None` for a new one (the core gives it an id).
    pub id: Option<String>,
    pub name: String,
    /// The concept type it is restricted to (EClass name, e.g. `BusinessActor`).
    pub concept_type: String,
    /// Archive path of its image (elements only, not Junctions).
    pub image_path: Option<String>,
}

/// A specialization with the number of concepts that use it (the manager's "Instances").
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SpecializationInfo {
    pub id: String,
    pub name: String,
    pub concept_type: String,
    pub image_path: Option<String>,
    pub usage: usize,
}

/// Image bytes a command brings into the model (a new image chosen in the manager).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct NewImage {
    /// Archive path the command's specializations use for it (`images/…`).
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Concept types a specialization can be restricted to: every element type (Junction included)
/// and every relationship type (`ProfilesManagerDialog#getAllConceptTypes`).
pub fn concept_types() -> Vec<&'static str> {
    crate::catalog::element_types().map(|t| t.kind).chain(crate::rules::RELATIONSHIPS.iter().copied()).collect()
}

/// Only elements other than a Junction can show a specialization's image.
fn can_have_image(concept_type: &str) -> bool {
    crate::catalog::element_type(concept_type).is_some() && concept_type != "Junction"
}

fn profiles(m: &Model) -> impl Iterator<Item = &Node> {
    m.common.extra_children.iter().filter(|n| n.name == "profile")
}

/// The specialization ids a concept names (`profiles` attribute).
fn concept_profiles(c: &Common) -> Vec<&str> {
    c.extra_attrs.iter().find(|(k, _)| k == "profiles").map(|(_, v)| v.split_whitespace().collect()).unwrap_or_default()
}

/// Id and name of the specialization of the concept `id`, if the model has it.
pub fn specialization<'a>(at: crate::index::Indexed<'a>, id: &str) -> Option<(&'a str, &'a str)> {
    let named = concept_profiles(at.common(id)?).first().copied()?;
    let profile = profiles(at.model).find(|n| n.attr("id") == Some(named))?;
    Some((named, profile.attr("name").unwrap_or_default()))
}

/// The concept's attributes with `profiles` set to `ids` (removed when empty), placed first as in
/// Archi's files (EMF: `profiles` of ArchimateConcept before an element's own attributes).
fn with_profiles(c: &Common, ids: &[&str]) -> Vec<(String, String)> {
    let mut attrs: Vec<(String, String)> = c.extra_attrs.iter().filter(|(k, _)| k != "profiles").cloned().collect();
    if !ids.is_empty() {
        attrs.insert(0, ("profiles".into(), ids.join(" ")));
    }
    attrs
}

/// The concept's attributes without the specializations that are not in `there`; `None` if it names
/// no missing one.
pub(crate) fn without_missing(c: &Common, there: &std::collections::HashSet<String>) -> Option<Vec<(String, String)>> {
    let named = concept_profiles(c);
    let kept: Vec<&str> = named.iter().copied().filter(|p| there.contains(*p)).collect();
    (kept.len() < named.len()).then(|| with_profiles(c, &kept))
}

/// The model's specializations in their order, with their usage.
pub fn specializations(m: &Model) -> Vec<SpecializationInfo> {
    if profiles(m).next().is_none() {
        return Vec::new();
    }
    let mut usage: HashMap<&str, usize> = HashMap::new();
    for c in m.elements().map(|e| &e.common).chain(m.relationships().map(|r| &r.common)) {
        for p in concept_profiles(c) {
            *usage.entry(p).or_default() += 1;
        }
    }
    profiles(m)
        .map(|n| {
            let id = n.attr("id").unwrap_or_default().to_string();
            SpecializationInfo {
                usage: usage.get(id.as_str()).copied().unwrap_or(0),
                id,
                name: n.attr("name").unwrap_or_default().to_string(),
                concept_type: n.attr("conceptType").unwrap_or_default().to_string(),
                image_path: n.attr("imagePath").map(str::to_string),
            }
        })
        .collect()
}

impl Editor {
    /// See [`specializations`].
    pub fn specializations(&self) -> Vec<SpecializationInfo> {
        specializations(&self.model)
    }

    /// A concept's specialization: the first entry of its `profiles` (Archi's primary profile).
    pub fn specialization_of(&self, id: &str) -> Option<String> {
        self.indexed().common(id).and_then(|c| concept_profiles(c).first().map(|p| p.to_string()))
    }

    /// The concepts (elements and relationships) that use one of the specializations `ids`, in model
    /// order, with their attributes without them.
    pub(super) fn profile_users(&self, ids: &[&str]) -> Vec<(String, Vec<(String, String)>)> {
        let m = &self.model;
        m.elements()
            .map(|e| &e.common)
            .chain(m.relationships().map(|r| &r.common))
            .filter(|c| concept_profiles(c).iter().any(|p| ids.contains(p)))
            .map(|c| {
                let rest: Vec<&str> = concept_profiles(c).into_iter().filter(|p| !ids.contains(p)).collect();
                (c.id.clone(), with_profiles(c, &rest))
            })
            .collect()
    }

    /// Archi's Specializations Manager on OK: `list` is the complete new list. Changed ones are
    /// replaced in place, new ones appended, missing ones deleted after they are taken off every
    /// concept that uses them (`DeleteProfileCommand`). One undo step "Change Specializations".
    /// Refused like the dialog refuses: a blank name, a name used twice for one type (ignoring
    /// case), an unknown type, a new type for a specialization in use. An image on a type that
    /// cannot show one is dropped. `images` are new image bytes; identical bytes already in the
    /// model are reused (Archi's `ArchiveManager`). Returns the ids, new ones included.
    pub(crate) fn cmd_change_specializations(
        &mut self,
        list: &[Specialization],
        images: &[NewImage],
        known: Option<&[String]>,
    ) -> Result<Vec<String>, EditError> {
        let current = self.specializations();
        let types = concept_types();
        let mut seen: Vec<(String, &str)> = Vec::new();
        for s in list {
            let name = s.name.trim();
            if name.is_empty() {
                return Err(EditError::InvalidSpecialization { name: s.name.clone() });
            }
            if !types.contains(&s.concept_type.as_str()) {
                return Err(EditError::UnknownType { kind: s.concept_type.clone() });
            }
            let key = (s.name.to_lowercase(), s.concept_type.as_str());
            if seen.contains(&key) {
                return Err(EditError::InvalidSpecialization { name: s.name.clone() });
            }
            seen.push(key);
            if let Some(old) = s.id.as_deref().and_then(|id| current.iter().find(|c| c.id == id)) {
                if old.usage > 0 && old.concept_type != s.concept_type {
                    return Err(EditError::InvalidSpecialization { name: s.name.clone() });
                }
            } else if let Some(id) = &s.id {
                return Err(EditError::NotFound { id: id.clone() });
            }
        }

        let (mut ops, paths) = self.new_images(images);

        let nodes: Vec<&Node> = profiles(&self.model).collect();
        let position = |id: &str| self.model.common.extra_children.iter().position(|n| n.name == "profile" && n.attr("id") == Some(id));
        let mut ids = Vec::new();
        let mut later = Vec::new();
        for s in list {
            let image = s.image_path.as_ref().filter(|_| can_have_image(&s.concept_type)).map(|p| paths.get(p.as_str()).cloned().unwrap_or_else(|| p.clone()));
            let id = s.id.clone().unwrap_or_else(|| self.ids.next_id());
            // An existing node keeps whatever else it holds (attributes Beam does not edit, features).
            let mut node = nodes.iter().find(|n| n.attr("id") == Some(id.as_str())).map(|n| (*n).clone()).unwrap_or_else(|| Node::new("profile"));
            let keep: Vec<(String, String)> =
                node.attrs.iter().filter(|(k, _)| !matches!(k.as_str(), "name" | "id" | "imagePath" | "conceptType")).cloned().collect();
            node.attrs = vec![("name".into(), s.name.clone()), ("id".into(), id.clone())];
            if let Some(p) = image {
                node.attrs.push(("imagePath".into(), p));
            }
            node.attrs.extend(keep);
            node.attrs.push(("conceptType".into(), s.concept_type.clone()));
            match s.id.as_deref().and_then(|i| nodes.iter().find(|n| n.attr("id") == Some(i))) {
                Some(old) if **old == node => {}
                Some(_) => {
                    let at = position(&id);
                    ops.push(Op::RemoveProfile { id: id.clone() });
                    ops.push(Op::InsertProfile { index: at, profile: Box::new(node) });
                }
                None => later.push(Op::InsertProfile { index: None, profile: Box::new(node) }),
            }
            ids.push(id);
        }
        ops.extend(later);
        // Deleted: off every concept first, then out of the model.
        let kept = |id: &str| list.iter().any(|s| s.id.as_deref() == Some(id)) || known.is_some_and(|k| !k.iter().any(|x| x == id));
        let deleted: Vec<&str> = current.iter().map(|s| s.id.as_str()).filter(|id| !kept(id)).collect();
        ops.extend(self.profile_users(&deleted).into_iter().map(|(id, attrs)| Op::SetAttrs { id, attrs }));
        ops.extend(deleted.iter().map(|id| Op::RemoveProfile { id: id.to_string() }));
        self.commit("Change Specializations", ops)?;
        Ok(ids)
    }

    /// The ops that bring images into the model; the same bytes under another path are that path
    /// (new path → the one to use).
    fn new_images<'i>(&self, images: &'i [NewImage]) -> (Vec<Op>, HashMap<&'i str, String>) {
        let mut ops = Vec::new();
        let mut paths = HashMap::new();
        for (i, img) in images.iter().enumerate() {
            let known = self.model.images.iter().find(|(_, b)| **b == img.bytes).map(|(p, _)| p.clone());
            let same = known.or_else(|| images[..i].iter().find(|b| b.bytes == img.bytes).map(|b| b.path.clone()));
            match same {
                Some(existing) => {
                    paths.insert(img.path.as_str(), existing);
                }
                None => ops.push(Op::SetImage { path: img.path.clone(), bytes: Some(img.bytes.clone()) }),
            }
        }
        (ops, paths)
    }

    /// `ImageChooserSection.doImagePathCommand` ("Set Image", "Clear Image") on image objects and
    /// everything `IIconic`: element figures, groups, notes and view references, no Junction.
    pub(crate) fn cmd_set_figure_image(&mut self, ids: &[String], path: Option<&str>, image: Option<&NewImage>) -> Result<(), EditError> {
        let at = self.indexed();
        for id in ids {
            let (_, o) = at.object(id).ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let kind = o.archimate_element.as_deref().and_then(|e| at.element(e)).map(|e| e.kind.as_str());
            if kind == Some("Junction") {
                return Err(EditError::UnknownType { kind: "Junction".into() });
            }
        }
        let image = image.filter(|i| Some(i.path.as_str()) == path);
        if let Some(p) = path.filter(|p| image.is_none() && !self.model.images.contains_key(*p)) {
            return Err(EditError::NotFound { id: p.to_string() });
        }
        let (mut ops, paths) = self.new_images(image.map(std::slice::from_ref).unwrap_or_default());
        let value = path.map(|p| paths.get(p).cloned().unwrap_or_else(|| p.to_string()));
        ops.extend(ids.iter().map(|id| Op::SetAttr { id: id.clone(), key: "imagePath".into(), value: value.clone() }));
        self.commit(if path.is_some() { "Set Image" } else { "Clear Image" }, ops)
    }

    /// The inspector's Specialization (`SetProfileCommand`): the concepts among `ids` whose type
    /// the specialization is restricted to get it as their only one; `None` takes it off. Concepts
    /// of another type, and ones already set that way, are skipped as in Archi. One undo step
    /// "Set Specialization".
    pub(crate) fn cmd_set_specialization(&mut self, ids: &[String], profile: Option<&str>) -> Result<(), EditError> {
        let restricted = match profile {
            Some(p) => {
                let n = profiles(&self.model).find(|n| n.attr("id") == Some(p)).ok_or_else(|| EditError::NotFound { id: p.to_string() })?;
                Some(n.attr("conceptType").unwrap_or_default().to_string())
            }
            None => None,
        };
        let at = self.indexed();
        let mut ops = Vec::new();
        for id in ids {
            let (c, kind) = match at.kind(id) {
                Some(Kind::Element) => at.element(id).map(|e| (&e.common, e.kind.as_str())),
                Some(Kind::Relationship) => at.relationship(id).map(|r| (&r.common, r.kind.as_str())),
                _ => None,
            }
            .ok_or_else(|| EditError::NotFound { id: id.clone() })?;
            let now = concept_profiles(c);
            let attrs = match (profile, &restricted) {
                // `SetProfileCommand.canExecute`: not when it already is the primary one.
                (Some(p), Some(t)) if t == kind && now.first() != Some(&p) => with_profiles(c, &[p]),
                (None, _) if !now.is_empty() => with_profiles(c, &[]),
                _ => continue,
            };
            ops.push(Op::SetAttrs { id: id.clone(), attrs });
        }
        self.commit("Set Specialization", ops)
    }
}
