//! Checking a patch that comes from a client: is it one a diff could have made? What depends on the
//! model it meets is checked while it is applied (`apply.rs`).

use std::collections::HashSet;

use crate::xml::Node;

use super::*;

/// Child nodes in kept child nodes (`metadata`), and in a sketch or canvas, which is one node.
const MAX_NODE_DEPTH: usize = 8;
const MAX_KEPT_ITEM_DEPTH: usize = 24;
const MAX_ID: usize = 256;
const MAX_LABEL: usize = 200;

fn check_id(id: &str) -> Result<(), EditError> {
    // `targetConnections` separates ids with spaces.
    if id.is_empty() || id.len() > MAX_ID || id.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(invalid(format!("unusable id '{}'", id.chars().take(60).collect::<String>())));
    }
    Ok(())
}

pub(in crate::edit) fn xml_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_') && chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
}

/// Attributes and child nodes to keep on an object of `kind`: names XML allows, none twice, and
/// none that stands for a field of its own (the file would read back as another model).
pub(in crate::edit) fn check_kept(kind: Kind, attrs: &[(String, String)], children: &[Node]) -> Result<(), EditError> {
    let own_attrs: &[&str] = match kind {
        Kind::Model => &["version"],
        Kind::Folder => &["type"],
        Kind::Relationship => &["source", "target"],
        Kind::Diagram => &["viewpoint"],
        Kind::Object => &["archimateElement", "targetConnections"],
        Kind::Connection => &["source", "target", "archimateRelationship", "targetConnections"],
        Kind::Element | Kind::Other => &[],
    };
    let own_children: &[&str] = match kind {
        Kind::Model => &["folder", "purpose"],
        Kind::Folder => &["folder", "element"],
        Kind::Diagram => &["child"],
        Kind::Object => &["bounds", "child", "sourceConnection"],
        Kind::Connection => &["bendpoint", "sourceConnection"],
        Kind::Element | Kind::Relationship | Kind::Other => &[],
    };
    check_attr_names(attrs)?;
    for (k, _) in attrs {
        if matches!(k.as_str(), "id" | "name" | "xsi:type") || k.starts_with("xmlns") || own_attrs.contains(&k.as_str()) {
            return Err(invalid(format!("attribute '{k}' cannot be set")));
        }
    }
    let mut profiles = HashSet::new();
    for n in children {
        if matches!(n.name.as_str(), "documentation" | "property") || own_children.contains(&n.name.as_str()) {
            return Err(invalid(format!("child '{}' cannot be set", n.name)));
        }
        if kind == Kind::Model && n.name == "profile" {
            let id = n.attr("id").unwrap_or_default();
            check_id(id)?;
            if !profiles.insert(id) {
                return Err(EditError::DuplicateId { id: id.to_string() });
            }
        }
        check_node(n, MAX_NODE_DEPTH)?;
    }
    Ok(())
}

fn check_attr_names(attrs: &[(String, String)]) -> Result<(), EditError> {
    let mut seen = HashSet::new();
    match attrs.iter().find(|(k, _)| !xml_name(k) || !seen.insert(k.as_str())) {
        Some((k, _)) => Err(invalid(format!("unusable attribute '{k}'"))),
        None => Ok(()),
    }
}

fn check_node(n: &Node, depth: usize) -> Result<(), EditError> {
    if !xml_name(&n.name) || depth == 0 {
        return Err(invalid(format!("unusable node '{}'", n.name)));
    }
    check_attr_names(&n.attrs)?;
    n.children.iter().try_for_each(|c| check_node(c, depth - 1))
}

fn check_common(kind: Kind, c: &Common) -> Result<(), EditError> {
    check_id(&c.id)?;
    check_kept(kind, &c.extra_attrs, &c.extra_children)
}

fn check_item(item: &Item) -> Result<(), EditError> {
    match item {
        Item::Element(e) => {
            catalog::element_type(&e.kind).ok_or_else(|| EditError::UnknownType { kind: e.kind.clone() })?;
            check_common(Kind::Element, &e.common)
        }
        Item::Relationship(r) => {
            if !crate::rules::RELATIONSHIPS.contains(&r.kind.as_str()) {
                return Err(EditError::UnknownType { kind: r.kind.clone() });
            }
            check_common(Kind::Relationship, &r.common)
        }
        Item::Diagram(d) if !d.children.is_empty() => Err(invalid("a view is inserted without its figures")),
        Item::Diagram(d) => check_common(Kind::Diagram, &d.common),
        Item::Other(n) => {
            check_id(n.attr("id").unwrap_or_default())?;
            check_node(n, MAX_KEPT_ITEM_DEPTH)?;
            if !crate::io::is_kept_item(n) {
                return Err(invalid("not a kept item"));
            }
            Ok(())
        }
    }
}

/// Is this a patch a diff could have made? See the module documentation. What depends on the model
/// it meets is checked while it is applied.
pub(super) fn check(label: &str, patch: &Patch) -> Result<(), EditError> {
    if label.is_empty() || label.len() > MAX_LABEL || label.chars().any(char::is_control) {
        return Err(invalid("unusable label"));
    }
    let mut inserted = HashSet::new();
    for op in &patch.ops {
        match op {
            Op::InsertItem { item, .. } => check_item(item)?,
            Op::InsertObject { object: o, .. } => {
                if !(o.children.is_empty() && o.source_connections.is_empty() && o.target_connections.is_empty()) {
                    return Err(invalid("a figure is inserted without its contents"));
                }
                if !xml_name(&o.kind) || (o.kind == "DiagramObject") != o.archimate_element.is_some() {
                    return Err(EditError::UnknownType { kind: o.kind.clone() });
                }
                check_common(Kind::Object, &o.common)?;
            }
            Op::InsertConnection { connection: c, .. } => {
                if !c.target_connections.is_empty() {
                    return Err(invalid("a connection is inserted without the connections at it"));
                }
                if !(c.kind.is_empty() || xml_name(&c.kind)) {
                    return Err(EditError::UnknownType { kind: c.kind.clone() });
                }
                check_common(Kind::Connection, &c.common)?;
            }
            Op::InsertFolder { folder: f, .. } => {
                if f.kind.is_some() || !f.folders.is_empty() || !f.items.is_empty() {
                    return Err(invalid("only empty user folders can be inserted"));
                }
                check_common(Kind::Folder, &f.common)?;
            }
            Op::RemoveItem { .. }
            | Op::RemoveObject { .. }
            | Op::RemoveConnection { .. }
            | Op::RemoveFolder { .. }
            | Op::MoveItem { .. }
            | Op::MoveObject { .. }
            | Op::MoveFolder { .. }
            | Op::SetBounds { .. }
            | Op::SetName { .. }
            | Op::SetDocumentation { .. }
            | Op::SetProperties { .. }
            | Op::SetPurpose { .. }
            | Op::SetViewpoint { .. }
            | Op::SetContent { .. }
            | Op::SetBendpoints { .. }
            | Op::SetAttr { .. }
            | Op::SetAttrs { .. }
            | Op::SetFeature { .. }
            | Op::SetExtraChildren { .. }
            | Op::SetEnds { .. }
            | Op::SetTargetConnections { .. } => {}
            // An import brings the images of its file; none is ever taken away.
            Op::SetImage { path, bytes: Some(_) } if is_image_path(path) => {}
            Op::SetImage { .. }
            | Op::SetModelVersion { .. }
            | Op::InsertProfile { .. }
            | Op::RemoveProfile { .. }
            | Op::MoveConnectionEnd { .. }
            | Op::SetConcept { .. } => {
                return Err(invalid("an operation that is not part of a patch"));
            }
        }
        if let (true, Some((_, id))) = (is_insert(op), subject(op)) {
            if !inserted.insert(id) {
                return Err(EditError::DuplicateId { id: id.to_string() });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_ids_that_would_break_the_file_are_refused() {
        for name in ["fillColor", "xsi:type", "_a", "a-b.c"] {
            assert!(xml_name(name), "{name}");
        }
        for name in ["", "a b", "1a", "a=\"", "<a", "a\n"] {
            assert!(!xml_name(name), "{name}");
        }
        for id in ["", "a b", "a\tb", "a\u{0}", &"x".repeat(MAX_ID + 1)] {
            assert!(check_id(id).is_err(), "{id:?}");
        }
        assert!(check_id("id-50a15649314e4be7a303cc1c540020ab").is_ok());
    }
}
