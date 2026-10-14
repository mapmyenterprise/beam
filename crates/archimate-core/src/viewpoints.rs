//! ArchiMate viewpoints as Archi defines them (`data/viewpoints.xml`, `ViewpointManager`,
//! knowledge/archi-internals/diagram-model.md §9): which element types a view with a viewpoint
//! allows. Disallowed figures are not removed, they are drawn "ghosted".

use serde::Serialize;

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

/// Concepts the model tree greys out while a view with this viewpoint is active
/// (`TreeViewpointFilterProvider.getTextColor`): elements whose type is not allowed, and
/// relationships with a source or target of such a type. The relationship's own type is not checked.
pub fn greyed_in_tree(model: &Model, viewpoint: &str) -> Vec<String> {
    let allowed = |id: &str| model.element(id).map_or(true, |e| is_allowed(viewpoint, &e.kind));
    let elements = model.elements().filter(|e| !is_allowed(viewpoint, &e.kind)).map(|e| e.common.id.clone());
    let relationships = model.relationships().filter(|r| !allowed(&r.source) || !allowed(&r.target)).map(|r| r.common.id.clone());
    elements.chain(relationships).collect()
}
