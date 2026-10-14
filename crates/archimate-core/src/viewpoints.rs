//! ArchiMate viewpoints as Archi defines them (`data/viewpoints.xml`, `ViewpointManager`,
//! knowledge/archi-internals/diagram-model.md §9): which element types a view with a viewpoint
//! allows. Disallowed figures are not removed, they are drawn "ghosted".

use serde::Serialize;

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
