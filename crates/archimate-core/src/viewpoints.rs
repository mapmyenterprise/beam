//! ArchiMate viewpoints as Archi defines them (`data/viewpoints.xml`, `ViewpointManager`,
//! knowledge/archi-internals/diagram-model.md §9): which element types a view with a viewpoint
//! allows. Disallowed figures are not removed, they are drawn "ghosted".

use serde::Serialize;

use crate::index::{Indexed, Kind, ModelIndex};
use crate::model::Model;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/viewpoints_generated.rs"));
}

#[derive(Debug, Clone, Serialize)]
pub struct ViewpointInfo {
    pub id: &'static str,
    pub name: &'static str,
}

/// All viewpoints in Archi's menu order: "None" (`""`) first, then sorted by name.
pub fn all() -> Vec<ViewpointInfo> {
    let mut list: Vec<ViewpointInfo> = generated::VIEWPOINTS.iter().map(|(id, name, _)| ViewpointInfo { id, name }).collect();
    list.sort_by(|a, b| a.name.encode_utf16().cmp(b.name.encode_utf16()));
    list.insert(0, ViewpointInfo { id: "", name: "None" });
    list
}

/// `Viewpoint.isAllowedConcept`: every concept for no viewpoint or an unknown one; relationships
/// always (viewpoints.xml lists none); Junction and Grouping always; else the listed types.
pub fn is_allowed(viewpoint: &str, kind: &str) -> bool {
    if viewpoint.is_empty() || kind.ends_with("Relationship") || kind == "Junction" || kind == "Grouping" {
        return true;
    }
    match generated::VIEWPOINTS.iter().find(|(id, _, _)| *id == viewpoint) {
        Some((_, _, kinds)) => kinds.is_empty() || kinds.contains(&kind),
        None => true,
    }
}

/// Does the model tree grey out this concept while a view with this viewpoint is active
/// (`TreeViewpointFilterProvider.getTextColor`)? Elements whose type is not allowed, and
/// relationships with a source or target of such a type. The relationship's own type is not checked.
pub fn is_greyed(at: Indexed, viewpoint: &str, id: &str) -> bool {
    let refused = |id: &str| at.kind(id) == Some(Kind::Element) && at.concept_type(id).is_some_and(|kind| !is_allowed(viewpoint, kind));
    match at.relationship_ends(id) {
        Some((_, source, target)) => refused(source) || refused(target),
        None => refused(id),
    }
}

/// Every concept of the model that is greyed ([`is_greyed`]), in model order, elements first.
pub fn greyed_in_tree(model: &Model, viewpoint: &str) -> Vec<String> {
    let index = ModelIndex::build(model);
    let at = Indexed { model, index: &index };
    let concepts = model.elements().map(|e| &e.common.id).chain(model.relationships().map(|r| &r.common.id));
    concepts.filter(|id| is_greyed(at, viewpoint, id)).cloned().collect()
}
