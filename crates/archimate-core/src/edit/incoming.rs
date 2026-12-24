//! Commands that carry free names or whole objects, checked before they run (story 154): in a shared
//! model they come from another machine, and must not be able to break the saved file, the stored log
//! or the server. Beam's own pages never make what is refused here.
//!
//! Only a new command is checked, not one that runs again from a log: what a stored log holds was
//! accepted once, and the model must still open.

use std::collections::{HashMap, HashSet};

use crate::xml::Node;

use super::specializations::NewImage;
use super::*;

/// Folders in folders and figures in figures: at most this deep. A stored transaction is JSON,
/// whose reader stops at 128 levels, and walks over the model are recursive.
const MAX_DEPTH: usize = 20;
/// Child nodes in kept child nodes (`metadata`).
const MAX_NODE_DEPTH: usize = 8;
const MAX_ID: usize = 256;

fn invalid(reason: impl Into<String>) -> EditError {
    EditError::InvalidChange { reason: reason.into() }
}

fn check_id(id: &str) -> Result<(), EditError> {
    // `targetConnections` separates ids with spaces.
    if id.is_empty() || id.len() > MAX_ID || id.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(invalid(format!("unusable id '{}'", id.chars().take(60).collect::<String>())));
    }
    Ok(())
}

fn xml_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_') && chars.all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
}

/// Attributes and child nodes to keep on an object of `kind`: names XML allows, none twice, and
/// none that stands for a field of its own (the file would read back as another model).
fn check_kept(kind: Kind, attrs: &[(String, String)], children: &[Node]) -> Result<(), EditError> {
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

/// Images are entries of the archive next to `model.xml`.
fn check_images(images: &[NewImage]) -> Result<(), EditError> {
    let usable = |path: &str| {
        path.strip_prefix("images/").is_some_and(|name| !name.is_empty() && !name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | '"' | '<' | '&')))
    };
    match images.iter().find(|i| !usable(&i.path)) {
        Some(i) => Err(invalid(format!("unusable image path '{}'", i.path.chars().take(60).collect::<String>()))),
        None => Ok(()),
    }
}

/// Is `clip` one that [`Editor::copy`] could have made?
fn check_clip(at: Indexed, clip: &Clip) -> Result<(), EditError> {
    let mut concepts: HashMap<&str, Kind> = HashMap::new();
    for item in &clip.concepts {
        let (kind, common, known) = match item {
            Item::Element(e) => (Kind::Element, &e.common, catalog::element_type(&e.kind).is_some()),
            Item::Relationship(r) => (Kind::Relationship, &r.common, crate::rules::RELATIONSHIPS.contains(&r.kind.as_str())),
            _ => return Err(invalid("only concepts can be pasted")),
        };
        if !known {
            return Err(invalid("a concept of an unknown type"));
        }
        check_kept(kind, &common.extra_attrs, &common.extra_children)?;
        // Within a model, the figures may show the concept itself.
        if clip.model == at.model.common.id && at.kind(&common.id).is_some_and(|k| k != kind) {
            return Err(invalid(format!("'{}' is something else", common.id)));
        }
        concepts.insert(&common.id, kind);
    }
    let shows = |id: &Option<String>, kind| id.as_deref().is_none_or(|id| concepts.get(id) == Some(&kind));

    let mut objects = Vec::new();
    walk_objects(&clip.objects, &mut |o| objects.push(o));
    let mut ids = HashSet::new();
    for o in objects {
        if !ids.insert(o.common.id.as_str()) {
            return Err(EditError::DuplicateId { id: o.common.id.clone() });
        }
        if !xml_name(&o.kind) || !o.source_connections.is_empty() || !o.target_connections.is_empty() || !shows(&o.archimate_element, Kind::Element) {
            return Err(invalid("not a copied figure"));
        }
        check_kept(Kind::Object, &o.common.extra_attrs, &o.common.extra_children)?;
    }
    for c in &clip.connections {
        let ends = ids.contains(c.source.as_str()) && ids.contains(c.target.as_str());
        if !ends || !(c.kind.is_empty() || xml_name(&c.kind)) || !shows(&c.archimate_relationship, Kind::Relationship) {
            return Err(invalid("not a copied connection"));
        }
        check_kept(Kind::Connection, &c.common.extra_attrs, &c.common.extra_children)?;
    }
    if clip.profiles.iter().any(|p| p.name != "profile") {
        return Err(invalid("not a specialization"));
    }
    check_kept(Kind::Model, &[], &clip.profiles)
}

impl Editor {
    /// Refuse a command no Beam makes (see the module documentation).
    pub(crate) fn check_command(&self, command: &Command) -> Result<(), EditError> {
        let at = self.indexed();
        match command {
            Command::SetAttribute { id, key, .. } => match at.kind(id) {
                Some(kind) => check_kept(kind, &[(key.clone(), String::new())], &[]),
                None => Ok(()),
            },
            Command::Paste { clip, .. } | Command::PasteSpecial { clip, .. } => check_clip(at, clip),
            Command::ChangeSpecializations { images, .. } => check_images(images),
            Command::Restore { command, .. } => match **command {
                // Refused when it runs; not followed here, however deep it goes.
                Command::Restore { .. } => Ok(()),
                _ => self.check_command(command),
            },
            _ => Ok(()),
        }
    }

    /// Did the last transaction put folders into folders, or figures into figures, deeper than a
    /// stored log can be read back with? Then the server takes it back.
    pub(crate) fn last_nests_too_deep(&self) -> bool {
        fn folders(list: &[Folder]) -> usize {
            list.iter().map(|f| 1 + folders(&f.folders)).max().unwrap_or(0)
        }
        fn figures(list: &[DiagramObject]) -> usize {
            list.iter().map(|o| 1 + figures(&o.children)).max().unwrap_or(0)
        }
        let at = self.indexed();
        let above = |id: &str| {
            let kind = at.kind(id);
            std::iter::successors(at.parent(id), |p| at.parent(p)).take_while(|p| at.kind(p) == kind).count()
        };
        let folder = |id: &str| at.folder(id).map(|f| above(id) + 1 + folders(&f.folders));
        let figure = |id: &str| at.object(id).map(|(_, o)| above(id) + 1 + figures(&o.children));
        let depth = |op: &Op| match op {
            Op::InsertFolder { folder: f, .. } => folder(&f.common.id),
            Op::MoveFolder { id, .. } => folder(id),
            Op::InsertObject { object, .. } => figure(&object.common.id),
            Op::MoveObject { id, .. } => figure(id),
            _ => None,
        };
        self.log().last().is_some_and(|t| t.ops.iter().filter_map(depth).any(|d| d > MAX_DEPTH))
    }

    /// The refusal for [`Editor::last_nests_too_deep`].
    pub(crate) fn too_deep() -> EditError {
        invalid(format!("nested more than {MAX_DEPTH} levels deep"))
    }
}
