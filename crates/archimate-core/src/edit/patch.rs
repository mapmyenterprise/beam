//! What an import, a merge or a script run changed, as a command (story 144;
//! docs/collaboration-concept.md §3.5 and §3.6).
//!
//! These compute a whole new model. A [`Patch`] is the difference between the model they started
//! from and that result: the ops of the model diff, plus the values before where they are needed to
//! merge. On the model it was made from it does exactly what the ops say. On a model that moved on
//! (a script that ran while its user or others kept working, a rebase, the server) every op is
//! resolved against the model as it is now, the same way on every machine:
//!
//! - what is already there is not inserted again;
//! - a field gets the patch's value, also over a later change (as every command does), but only
//!   the fields the patch really changes;
//! - property lists, kept attributes, kept child nodes (features, specializations) and
//!   `targetConnections` are merged entry by entry;
//! - what targets something deleted meanwhile is left out, and so is an insert that needs something
//!   that is gone, with everything that depends on it;
//! - a removal takes Archi's cascade as it is now: relationships, figures and connections others
//!   attached meanwhile go too. Nothing refers to something missing afterwards.
//!
//! Undo and redo of a patch ([`Editor::revert`]) step its inverses through the same merge, so one
//! object someone deleted meanwhile does not keep a whole import from being undone.
//!
//! A patch comes from a client, so it is checked first ([`check`]): only the kinds of ops a diff
//! makes, one object per insert, usable ids, names that do not break the file, no change to the
//! top-level folders' structure or the file version, and no endless nesting.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::rc::Rc;

use crate::xml::Node;

use super::diff::{connection_shell, folder_shell, gentle_diff, item_shell, object_shell};
use super::*;

/// See the module documentation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Patch {
    /// The difference, in order.
    pub ops: Vec<Op>,
    /// How it was before, in the shape of ops: the lists and relationship ends `ops` replace, and
    /// the objects they take out and put in again.
    pub before: Vec<Op>,
}

/// Folders in folders and figures in figures: at most this deep. A stored transaction is JSON,
/// whose reader stops at 128 levels, and walks over the model are recursive.
const MAX_DEPTH: usize = 20;
/// Child nodes in kept child nodes (`metadata`), and in a sketch or canvas, which is one node.
const MAX_NODE_DEPTH: usize = 8;
const MAX_KEPT_ITEM_DEPTH: usize = 24;
const MAX_ID: usize = 256;
const MAX_LABEL: usize = 200;
/// Connections on connections: longer chains are left out.
const MAX_CHAIN: usize = 20;
/// Passes over a patch until nothing it inserts refers to something missing (normally one or two).
const MAX_PASSES: usize = 8;

fn invalid(reason: impl Into<String>) -> EditError {
    EditError::InvalidPatch { reason: reason.into() }
}

fn is_insert(op: &Op) -> bool {
    matches!(op, Op::InsertItem { .. } | Op::InsertObject { .. } | Op::InsertConnection { .. } | Op::InsertFolder { .. })
}

// ───────────────────────── making a patch ─────────────────────────

/// What an entry of [`Patch::before`] is about: the kind of op and the object.
fn subject(op: &Op) -> Option<(&'static str, &str)> {
    Some(match op {
        Op::InsertItem { item, .. } => ("item", item.id()?),
        Op::InsertObject { object, .. } => ("object", &object.common.id),
        Op::InsertConnection { connection, .. } => ("connection", &connection.common.id),
        Op::InsertFolder { folder, .. } => ("folder", &folder.common.id),
        Op::SetProperties { id, .. } => ("properties", id),
        Op::SetAttrs { id, .. } => ("attrs", id),
        Op::SetExtraChildren { id, .. } => ("children", id),
        Op::SetEnds { id, .. } => ("ends", id),
        _ => return None,
    })
}

/// What `op` replaces or puts in again, as it is in the model at `at`.
fn value_before(at: Indexed, op: &Op) -> Option<Op> {
    let (_, id) = subject(op)?;
    let (parent, id_) = (|| at.parent(id).unwrap_or_default().to_string(), id.to_string());
    Some(match op {
        Op::InsertItem { .. } => Op::InsertItem { folder: parent(), index: None, item: item_shell(at.item(id)?) },
        Op::InsertObject { .. } => Op::InsertObject { parent: parent(), index: None, object: Box::new(object_shell(at.object(id)?.1)) },
        Op::InsertConnection { .. } => {
            Op::InsertConnection { owner: parent(), index: None, target_index: None, connection: Box::new(connection_shell(at.connection(id)?.2)) }
        }
        Op::InsertFolder { .. } => Op::InsertFolder { parent: parent(), index: None, folder: Box::new(folder_shell(at.folder(id)?)) },
        Op::SetProperties { .. } => Op::SetProperties { id: id_, properties: at.common(id)?.properties.clone() },
        Op::SetAttrs { .. } => Op::SetAttrs { id: id_, attrs: at.common(id)?.extra_attrs.clone() },
        Op::SetExtraChildren { .. } => Op::SetExtraChildren { id: id_, children: at.common(id)?.extra_children.clone() },
        Op::SetEnds { .. } => {
            let r = at.relationship(id)?;
            Op::SetEnds { id: id_, source: r.source.clone(), target: r.target.clone() }
        }
        _ => return None,
    })
}

impl Patch {
    /// The difference that turns `base` into `result` (the same model, so the same model id).
    pub fn between(base: &Model, result: &Model) -> Patch {
        Self::indexed(base, ModelIndex::build(base), result)
    }

    fn indexed(base: &Model, index: ModelIndex, result: &Model) -> Patch {
        let ops = gentle_diff(base, index.clone(), result);
        let at = Indexed { model: base, index: &index };
        let before = ops.iter().filter_map(|op| value_before(at, op)).collect();
        Patch { ops, before }
    }

    fn steps(self) -> Vec<Step> {
        let mut before: HashMap<(&'static str, String), Op> = HashMap::new();
        for op in self.before {
            if let Some((what, id)) = subject(&op).map(|(what, id)| (what, id.to_string())) {
                before.entry((what, id)).or_insert(op);
            }
        }
        let known = |op: &Op| subject(op).and_then(|(what, id)| before.get(&(what, id.to_string())).cloned());
        self.ops.into_iter().map(|op| Step { before: known(&op), op }).collect()
    }
}

/// An insert as one insert per object: a container first, then what is in it, so that each part can
/// be there already, or be left out. Any other op as it is.
fn shells(op: &Op) -> Vec<Op> {
    fn folder(parent: &str, index: Option<usize>, f: &Folder, out: &mut Vec<Op>) {
        out.push(Op::InsertFolder { parent: parent.into(), index, folder: Box::new(folder_shell(f)) });
        f.folders.iter().enumerate().for_each(|(i, s)| folder(&f.common.id, Some(i), s, out));
        f.items.iter().enumerate().for_each(|(i, x)| item(&f.common.id, Some(i), x, out));
    }
    fn item(parent: &str, index: Option<usize>, x: &Item, out: &mut Vec<Op>) {
        out.push(Op::InsertItem { folder: parent.into(), index, item: item_shell(x) });
        if let Item::Diagram(d) = x {
            d.children.iter().enumerate().for_each(|(i, o)| object(&d.common.id, Some(i), o, out));
            connections(&d.children, out);
        }
    }
    fn object(parent: &str, index: Option<usize>, o: &DiagramObject, out: &mut Vec<Op>) {
        out.push(Op::InsertObject { parent: parent.into(), index, object: Box::new(object_shell(o)) });
        o.children.iter().enumerate().for_each(|(i, c)| object(&o.common.id, Some(i), c, out));
    }
    fn connections(list: &[DiagramObject], out: &mut Vec<Op>) {
        let mut targets = Vec::new();
        walk_objects(list, &mut |o| {
            targets.extend(targets_of(&o.common.id, &o.target_connections));
            for (i, c) in o.source_connections.iter().enumerate() {
                let connection = Box::new(connection_shell(c));
                out.push(Op::InsertConnection { owner: o.common.id.clone(), index: Some(i), target_index: None, connection });
                targets.extend(targets_of(&c.common.id, &c.target_connections));
            }
        });
        out.extend(targets);
    }
    fn targets_of(id: &str, ids: &[String]) -> Option<Op> {
        (!ids.is_empty()).then(|| Op::SetTargetConnections { id: id.into(), ids: ids.to_vec() })
    }
    let mut out = Vec::new();
    match op {
        Op::InsertFolder { parent, index, folder: f } => folder(parent, *index, f, &mut out),
        Op::InsertItem { folder, index, item: x } => item(folder, *index, x, &mut out),
        Op::InsertObject { parent, index, object: o } => {
            object(parent, *index, o, &mut out);
            connections(std::slice::from_ref(o), &mut out);
        }
        Op::InsertConnection { owner, index, target_index, connection: c } => {
            let connection = Box::new(connection_shell(c));
            out.push(Op::InsertConnection { owner: owner.clone(), index: *index, target_index: *target_index, connection });
            out.extend(targets_of(&c.common.id, &c.target_connections));
        }
        other => out.push(other.clone()),
    }
    out
}

// ───────────────────────── checking one from a client ─────────────────────────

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
fn check(label: &str, patch: &Patch) -> Result<(), EditError> {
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
            // Never in an import or a script's result: images are not in the XML they work on.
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

// ───────────────────────── merging lists ─────────────────────────

/// An entry's name in a list: its key, and the how-many-eth with that key it is.
type Entry<K> = (Rc<K>, usize);

fn entries<'t, T, K: Eq + Hash>(list: &'t [T], key: &impl Fn(&T) -> K) -> Vec<(Entry<K>, &'t T)> {
    let mut count: HashMap<Rc<K>, usize> = HashMap::new();
    let mut out = Vec::with_capacity(list.len());
    for t in list {
        let k = Rc::new(key(t));
        let n = count.entry(k.clone()).or_default();
        out.push(((k, *n), t));
        *n += 1;
    }
    out
}

/// `now` with the change that made `after` out of `before`, entry by entry: what it removed goes, what
/// it changed gets its value, what it added comes behind the entry it stands behind in `after` (or
/// at the end). Everything else stays as it is now.
fn merge_list<T: Clone + PartialEq, K: Eq + Hash>(before: &[T], after: &[T], now: &[T], key: impl Fn(&T) -> K) -> Vec<T> {
    if now == before {
        return after.to_vec();
    }
    let (before, after, now) = (entries(before, &key), entries(after, &key), entries(now, &key));
    let was: HashMap<&Entry<K>, &T> = before.iter().map(|(k, t)| (k, *t)).collect();
    let wanted: HashMap<&Entry<K>, &T> = after.iter().map(|(k, t)| (k, *t)).collect();
    let there: HashSet<&Entry<K>> = now.iter().map(|(k, _)| k).collect();
    let mut behind: HashMap<Option<&Entry<K>>, Vec<T>> = HashMap::new();
    let mut last = None;
    for (k, t) in &after {
        if there.contains(k) {
            last = Some(k);
        } else if !was.contains_key(k) {
            behind.entry(last).or_default().push((*t).clone());
        }
    }
    let mut out = Vec::new();
    for (k, t) in &now {
        match (was.get(k), wanted.get(k)) {
            (Some(_), None) => {}
            (Some(b), Some(a)) if a != b => out.push((*a).clone()),
            (None, Some(a)) => out.push((*a).clone()),
            _ => out.push((*t).clone()),
        }
        out.extend(behind.remove(&Some(k)).unwrap_or_default());
    }
    out.extend(behind.remove(&None).unwrap_or_default());
    out
}

fn merge_attrs(before: &[(String, String)], after: &[(String, String)], now: &[(String, String)]) -> Vec<(String, String)> {
    merge_list(before, after, now, |(k, _)| k.clone())
}

/// Kept child nodes: a feature by its name, a specialization by its id, others by their place.
fn merge_nodes(before: &[Node], after: &[Node], now: &[Node]) -> Vec<Node> {
    merge_list(before, after, now, |n| {
        let own = match n.name.as_str() {
            "feature" => n.attr("name"),
            "profile" => n.attr("id"),
            _ => None,
        };
        (n.name.clone(), own.map(str::to_string))
    })
}

fn merge_properties(before: &[Property], after: &[Property], now: &[Property]) -> Vec<Property> {
    // Taking the change `after` → `before` back is making the change `before` → `after`.
    property_merge::revert_properties(after, before, now)
}

/// The patch's value if it changes it, else the one there is now.
fn pick<T: Clone + PartialEq>(before: &T, after: &T, now: &T) -> T {
    if before == after { now } else { after }.clone()
}

fn merge_common(before: &Common, after: &Common, now: &Common) -> Common {
    Common {
        id: after.id.clone(),
        name: pick(&before.name, &after.name, &now.name),
        documentation: pick(&before.documentation, &after.documentation, &now.documentation),
        properties: merge_properties(&before.properties, &after.properties, &now.properties),
        extra_attrs: merge_attrs(&before.extra_attrs, &after.extra_attrs, &now.extra_attrs),
        extra_children: merge_nodes(&before.extra_children, &after.extra_children, &now.extra_children),
    }
}

/// An object the patch takes out (`before`) and puts in again (`after`), with what others changed
/// in it meanwhile (`now`: as it was when the patch took it out).
fn merge_insert(before: &Op, mut after: Op, now: &Op) -> Op {
    match (before, &mut after, now) {
        (Op::InsertItem { item: b, .. }, Op::InsertItem { item: a, .. }, Op::InsertItem { item: n, .. }) => match (b, a, n) {
            (Item::Element(b), Item::Element(a), Item::Element(n)) => a.common = merge_common(&b.common, &a.common, &n.common),
            (Item::Relationship(b), Item::Relationship(a), Item::Relationship(n)) => {
                a.common = merge_common(&b.common, &a.common, &n.common);
                a.source = pick(&b.source, &a.source, &n.source);
                a.target = pick(&b.target, &a.target, &n.target);
            }
            _ => {}
        },
        (Op::InsertObject { object: b, .. }, Op::InsertObject { object: a, .. }, Op::InsertObject { object: n, .. }) => {
            a.common = merge_common(&b.common, &a.common, &n.common);
            a.archimate_element = pick(&b.archimate_element, &a.archimate_element, &n.archimate_element);
            a.bounds = pick(&b.bounds, &a.bounds, &n.bounds);
        }
        (Op::InsertConnection { connection: b, .. }, Op::InsertConnection { connection: a, .. }, Op::InsertConnection { connection: n, .. }) => {
            a.common = merge_common(&b.common, &a.common, &n.common);
            a.source = pick(&b.source, &a.source, &n.source);
            a.target = pick(&b.target, &a.target, &n.target);
            a.archimate_relationship = pick(&b.archimate_relationship, &a.archimate_relationship, &n.archimate_relationship);
            a.bendpoints = pick(&b.bendpoints, &a.bendpoints, &n.bendpoints);
            // The connections at it stayed where they are.
            a.target_connections = n.target_connections.clone();
        }
        (Op::InsertFolder { folder: b, .. }, Op::InsertFolder { folder: a, .. }, Op::InsertFolder { folder: n, .. }) => {
            a.common = merge_common(&b.common, &a.common, &n.common);
        }
        _ => {}
    }
    after
}

// ───────────────────────── applying ─────────────────────────

/// One op of a patch, with the value before it.
#[derive(Debug, Clone)]
struct Step {
    op: Op,
    before: Option<Op>,
}

/// What a patch came to on the model as it is.
struct Merged {
    applied: Vec<Op>,
    inverses: Vec<Op>,
    /// The objects it could not change or insert, because they or what they need are gone.
    left_out: BTreeSet<String>,
}

/// One pass over a patch.
struct Merge<'e> {
    ed: &'e mut Editor,
    /// It comes from a client: refuse what a diff would not do to this model.
    checked: bool,
    /// Objects not to insert (or relationships not to give other ends): they need something
    /// that is missing, as an earlier pass found.
    skip: &'e HashSet<String>,
    /// Objects the patch takes out and puts in again.
    again: &'e HashSet<String>,
    applied: Vec<Op>,
    inverses: Vec<Op>,
    left_out: BTreeSet<String>,
    inserted: HashSet<String>,
    /// Relationships that got other ends.
    ended: HashSet<String>,
    /// Concepts whose `profiles` the patch may set.
    profiled: Vec<String>,
    /// What was taken out, as it was then.
    removed: HashMap<String, Op>,
    /// Views in which figures or connections came, went or moved.
    views: HashSet<String>,
    /// The model's specializations at the start.
    profiles: Vec<String>,
}

fn profile_ids(m: &Model) -> Vec<String> {
    m.common.extra_children.iter().filter(|n| n.name == "profile").filter_map(|n| n.attr("id").map(str::to_string)).collect()
}

/// Levels of containers in `list`.
fn height<T>(list: &[T], children: fn(&T) -> &Vec<T>) -> usize {
    list.iter().map(|x| 1 + height(children(x), children)).max().unwrap_or(0)
}

/// Does connection `id` start or end on itself, directly or over others, or over too long a chain?
fn on_itself(at: Indexed, id: &str) -> bool {
    let ends = |c: &str| at.connection(c).map(|(_, _, c)| (c.source.as_str(), c.target.as_str()));
    let mut todo: Vec<(&str, usize)> = ends(id).into_iter().flat_map(|(s, t)| [(s, 1), (t, 1)]).collect();
    let mut seen = HashSet::new();
    while let Some((x, depth)) = todo.pop() {
        if x == id || depth > MAX_CHAIN || seen.len() > 4 * MAX_CHAIN {
            return true;
        }
        if seen.insert(x) {
            todo.extend(ends(x).into_iter().flat_map(|(s, t)| [(s, depth + 1), (t, depth + 1)]));
        }
    }
    false
}

impl<'e> Merge<'e> {
    fn new(ed: &'e mut Editor, checked: bool, skip: &'e HashSet<String>, again: &'e HashSet<String>) -> Self {
        let profiles = profile_ids(&ed.model);
        Merge {
            ed,
            checked,
            skip,
            again,
            applied: Vec::new(),
            inverses: Vec::new(),
            left_out: BTreeSet::new(),
            inserted: HashSet::new(),
            ended: HashSet::new(),
            profiled: Vec::new(),
            removed: HashMap::new(),
            views: HashSet::new(),
            profiles,
        }
    }

    fn at(&self) -> Indexed<'_> {
        self.ed.indexed()
    }

    /// Apply `op`; one that changes nothing is not kept.
    fn run(&mut self, op: Op) -> Result<(), EditError> {
        let inverse = apply(&mut self.ed.model, &mut self.ed.index, op.clone())?;
        if inverse == op {
            return Ok(());
        }
        match &inverse {
            Op::InsertConnection { connection, .. } => {
                self.removed.insert(connection.common.id.clone(), inverse.clone());
            }
            op if is_insert(op) => {
                for shell in shells(op).into_iter().filter(is_insert) {
                    if let Some(id) = subject(&shell).map(|(_, id)| id.to_string()) {
                        self.removed.insert(id, shell);
                    }
                }
            }
            _ => {}
        }
        self.applied.push(op);
        self.inverses.push(inverse);
        Ok(())
    }

    fn roll_back(&mut self) {
        for inv in std::mem::take(&mut self.inverses).into_iter().rev() {
            apply(&mut self.ed.model, &mut self.ed.index, inv).expect("rollback of a just-applied op cannot fail");
        }
    }

    fn leave(&mut self, id: &str) {
        self.left_out.insert(id.to_string());
    }

    /// Apply `op` to `id`, or leave it out if that (or what it needs) is not there.
    fn run_or_leave(&mut self, id: &str, op: Op) -> bool {
        let done = self.run(op).is_ok();
        if !done {
            self.leave(id);
        }
        done
    }

    /// Figures or connections change in the view `id` is, or is on.
    fn touch_view(&mut self, id: &str) {
        let at = self.at();
        let view = if at.kind(id) == Some(Kind::Diagram) { Some(id.to_string()) } else { at.diagram_of(id).map(|d| d.common.id.clone()) };
        self.views.extend(view);
    }

    /// Refuse a patch that puts something `height` levels high into `parent` when that nests too
    /// deep (figures in figures, folders in folders).
    fn check_depth(&self, parent: &str, height: usize) -> Result<(), EditError> {
        let at = self.at();
        let kind = at.kind(parent).filter(|k| matches!(k, Kind::Folder | Kind::Object));
        let mut depth = height;
        let mut cur = Some(parent);
        while let Some(c) = cur.filter(|c| kind.is_some() && at.kind(c) == kind) {
            depth += 1;
            cur = at.parent(c);
        }
        if self.checked && depth > MAX_DEPTH {
            return Err(invalid(format!("nested more than {MAX_DEPTH} levels deep")));
        }
        Ok(())
    }

    fn is_top_folder(&self, id: &str) -> bool {
        self.at().parent(id) == Some(self.ed.model.common.id.as_str())
    }

    /// Does `item` belong into the top-level folder that `folder` is in?
    fn takes(&self, folder: &str, item: &Item) -> bool {
        let kind = self.ed.top_of(folder).and_then(|f| f.kind.as_deref()).unwrap_or_default();
        match item {
            Item::Element(_) => kind != FOLDER_RELATIONS && kind != catalog::FOLDER_DIAGRAMS,
            Item::Relationship(_) => kind == FOLDER_RELATIONS,
            Item::Diagram(_) | Item::Other(_) => kind == catalog::FOLDER_DIAGRAMS,
        }
    }

    fn step(&mut self, step: Step) -> Result<(), EditError> {
        let Step { op, before } = step;
        match op {
            op if is_insert(&op) => return self.insert(op, before),
            Op::RemoveItem { ref id } | Op::RemoveFolder { ref id } | Op::RemoveObject { ref id } | Op::RemoveConnection { ref id } => {
                let id = id.clone();
                if !self.skip.contains(&id) {
                    self.remove(&id, op)?;
                }
            }
            Op::MoveItem { ref id, ref folder, .. } => {
                let id = id.clone();
                let same_top = self.ed.top_of(&id).map(|f| &f.common.id) == self.ed.top_of(folder).map(|f| &f.common.id);
                if same_top || !self.checked || self.at().item(&id).is_some_and(|item| self.takes(folder, item)) {
                    self.run_or_leave(&id, op);
                } else {
                    self.leave(&id);
                }
            }
            Op::MoveFolder { ref id, ref parent, .. } => {
                let id = id.clone();
                if self.checked && (self.is_top_folder(&id) || *parent == self.ed.model.common.id) {
                    return Err(invalid("the top-level folders stay where they are"));
                }
                let height = self.at().folder(&id).map_or(1, |f| height(&f.folders, |f| &f.folders) + 1);
                self.check_depth(parent, height)?;
                self.run_or_leave(&id, op);
            }
            Op::MoveObject { ref id, ref parent, .. } => {
                let id = id.clone();
                let height = self.at().object(&id).map_or(1, |(_, o)| height(&o.children, |o| &o.children) + 1);
                self.check_depth(parent, height)?;
                self.touch_view(&id);
                self.touch_view(parent);
                self.run_or_leave(&id, op);
            }
            Op::SetProperties { id, properties } => {
                let merged = self.at().common(&id).map(|c| &c.properties).map(|now| match &before {
                    Some(Op::SetProperties { properties: before, .. }) => merge_properties(before, &properties, now),
                    _ => properties.clone(),
                });
                match merged {
                    Some(properties) => drop(self.run_or_leave(&id.clone(), Op::SetProperties { id, properties })),
                    None => self.leave(&id),
                }
            }
            Op::SetAttrs { id, attrs } => {
                let merged = self.at().common(&id).map(|c| &c.extra_attrs).map(|now| match &before {
                    Some(Op::SetAttrs { attrs: before, .. }) => merge_attrs(before, &attrs, now),
                    _ => attrs.clone(),
                });
                match merged {
                    Some(attrs) => {
                        self.check_set(&id, &attrs, &[])?;
                        self.profiled.push(id.clone());
                        self.set_attrs(&id.clone(), &attrs.clone(), Op::SetAttrs { id, attrs });
                    }
                    None => self.leave(&id),
                }
            }
            Op::SetAttr { id, key, value } => {
                self.check_set(&id, &[(key.clone(), String::new())], &[])?;
                if key == "profiles" {
                    self.profiled.push(id.clone());
                }
                let set: Vec<(String, String)> = value.iter().map(|v| (key.clone(), v.clone())).collect();
                self.set_attrs(&id.clone(), &set, Op::SetAttr { id, key, value });
            }
            Op::SetExtraChildren { id, children } => {
                let merged = self.at().common(&id).map(|c| &c.extra_children).map(|now| match &before {
                    Some(Op::SetExtraChildren { children: before, .. }) => merge_nodes(before, &children, now),
                    _ => children.clone(),
                });
                match merged {
                    Some(children) => {
                        self.check_set(&id, &[], &children)?;
                        self.run_or_leave(&id.clone(), Op::SetExtraChildren { id, children });
                    }
                    None => self.leave(&id),
                }
            }
            Op::SetTargetConnections { id, ids } => {
                let at = self.at();
                let now = match at.kind(&id) {
                    Some(Kind::Object) => at.object(&id).map(|(_, o)| &o.target_connections),
                    Some(Kind::Connection) => at.connection(&id).map(|(_, _, c)| &c.target_connections),
                    _ => None,
                };
                // The patch says the order; which connections end here is what the model says.
                let merged = now.map(|now| {
                    let ends_here = |c: &str| at.connection(c).is_some_and(|(_, _, c)| c.target == id);
                    let mut listed = HashSet::new();
                    let mut list: Vec<String> = ids.into_iter().filter(|c| ends_here(c) && listed.insert(c.clone())).collect();
                    list.extend(now.iter().filter(|c| !listed.contains(*c)).cloned());
                    list
                });
                match merged {
                    Some(ids) => drop(self.run_or_leave(&id.clone(), Op::SetTargetConnections { id, ids })),
                    None => self.leave(&id),
                }
            }
            Op::SetEnds { id, source, target } => {
                let merged = self.at().relationship(&id).filter(|_| !self.skip.contains(&id)).map(|now| match &before {
                    Some(Op::SetEnds { source: s, target: t, .. }) => (pick(s, &source, &now.source), pick(t, &target, &now.target)),
                    _ => (source, target),
                });
                match merged {
                    Some((source, target)) => {
                        if self.run_or_leave(&id, Op::SetEnds { id: id.clone(), source, target }) {
                            self.ended.insert(id);
                        }
                    }
                    None => self.leave(&id),
                }
            }
            Op::SetImage { .. } | Op::SetModelVersion { .. } | Op::SetPurpose { .. } => self.run(op)?,
            Op::SetBounds { ref id, .. }
            | Op::SetName { ref id, .. }
            | Op::SetDocumentation { ref id, .. }
            | Op::SetViewpoint { ref id, .. }
            | Op::SetContent { ref id, .. }
            | Op::SetBendpoints { ref id, .. }
            | Op::SetFeature { ref id, .. } => {
                self.run_or_leave(&id.clone(), op);
            }
            _ => return Err(invalid("an operation that is not part of a patch")),
        }
        Ok(())
    }

    fn check_set(&self, id: &str, attrs: &[(String, String)], children: &[Node]) -> Result<(), EditError> {
        match self.at().kind(id).filter(|_| self.checked) {
            Some(kind) => check_kept(kind, attrs, children),
            None => Ok(()),
        }
    }

    /// Run `op`, which sets `attrs` on `id`; not if it would make a view reference refer to a view
    /// that is gone.
    fn set_attrs(&mut self, id: &str, attrs: &[(String, String)], op: Op) {
        let at = self.at();
        let reference = at.object(id).is_some_and(|(_, o)| o.kind == "DiagramModelReference");
        if reference && attrs.iter().any(|(k, v)| k == "model" && at.kind(v) != Some(Kind::Diagram)) {
            self.leave(id);
        } else {
            self.run_or_leave(id, op);
        }
    }

    /// Take out `id`, if it is still there. What refers to it is dealt with at the end
    /// ([`Merge::dangling`]): the patch may put it in again.
    fn remove(&mut self, id: &str, op: Op) -> Result<(), EditError> {
        let kind = self.at().kind(id);
        match op {
            Op::RemoveItem { .. } if matches!(kind, Some(Kind::Element | Kind::Relationship | Kind::Diagram | Kind::Other)) => self.run(op),
            Op::RemoveFolder { .. } if kind == Some(Kind::Folder) => {
                if self.checked && self.is_top_folder(id) {
                    return Err(invalid("the top-level folders stay"));
                }
                self.run(op)
            }
            Op::RemoveConnection { .. } if kind == Some(Kind::Connection) => {
                self.touch_view(id);
                self.run(op)
            }
            Op::RemoveObject { .. } if kind == Some(Kind::Object) => {
                self.touch_view(id);
                let Some((d, o)) = self.at().object(id) else { return Ok(()) };
                let (mut again, mut connections) = (false, Vec::new());
                walk_objects(std::slice::from_ref(o), &mut |o| {
                    again |= self.again.contains(&o.common.id);
                    connections.extend(o.source_connections.iter().map(|c| c.common.id.clone()));
                });
                let ops = if again {
                    // It comes back: what is attached to it stays, but for its own connections.
                    connections.into_iter().map(|id| Op::RemoveConnection { id }).chain([op]).collect()
                } else {
                    view_removal_ops(d, |o| o.common.id == id, |_| false)
                };
                ops.into_iter().try_for_each(|op| self.run(op))
            }
            _ => Ok(()),
        }
    }

    fn insert(&mut self, op: Op, before: Option<Op>) -> Result<(), EditError> {
        let Some(id) = subject(&op).map(|(_, id)| id.to_string()) else { return Err(invalid("an object without an id")) };
        // Taken out above to be put in again: if it was not there, someone deleted it.
        let deleted = before.is_some() && !self.removed.contains_key(&id);
        if self.skip.contains(&id) || (deleted && self.at().kind(&id).is_none()) {
            self.leave(&id);
            return Ok(());
        }
        if self.at().kind(&id).is_some() {
            // Already there: the same import by someone else, or this one coming a second time.
            return Ok(());
        }
        let mut op = match (&before, self.removed.get(&id)) {
            (Some(before), Some(now)) => merge_insert(before, op, now),
            _ => op,
        };
        match &mut op {
            Op::InsertItem { folder, index, item } => {
                let concept = match &*item {
                    Item::Element(e) => Some((&e.common, catalog::element_type(&e.kind).map_or("", |t| t.folder))),
                    Item::Relationship(r) => Some((&r.common, FOLDER_RELATIONS)),
                    _ => None,
                };
                if concept.is_some_and(|(c, _)| c.extra_attrs.iter().any(|(k, _)| k == "profiles")) {
                    self.profiled.push(id.clone());
                }
                if self.checked && self.at().folder(folder).is_some() && !self.takes(folder, item) {
                    // In a folder of another type: into the one for its type instead.
                    match self.ed.top_folder(concept.map_or(catalog::FOLDER_DIAGRAMS, |(_, folder)| folder)) {
                        Ok(own) => (*folder, *index) = (own, None),
                        Err(_) => {
                            self.leave(&id);
                            return Ok(());
                        }
                    }
                }
            }
            Op::InsertFolder { parent, .. } => {
                if self.checked && *parent == self.ed.model.common.id {
                    return Err(invalid("a new top-level folder"));
                }
                self.check_depth(parent, 1)?;
            }
            Op::InsertObject { parent, .. } => {
                self.check_depth(parent, 1)?;
                self.touch_view(parent);
            }
            Op::InsertConnection { owner, connection, .. } => {
                // It belongs to the figure its source is (or is on) now.
                if let Some(now) = connection_owner(self.at(), &connection.source) {
                    *owner = now;
                }
                let at = self.ed.indexed();
                connection.target_connections.retain(|c| at.connection(c).is_some_and(|(_, _, c)| c.target == id));
                self.touch_view(owner);
            }
            _ => {}
        }
        if self.run_or_leave(&id, op) {
            self.inserted.insert(id);
        }
        Ok(())
    }

    // ── what refers to something missing ──

    /// The ops that remove everything that refers to something this pass left missing, with Archi's
    /// cascade, and the ids of all they remove. Only what this pass touched is looked at: a
    /// reference that was broken before stays as it is.
    fn dangling(&self) -> (Vec<Op>, HashSet<String>) {
        let at = self.at();
        let gone: HashSet<&str> = self.removed.keys().map(String::as_str).filter(|id| at.kind(id).is_none()).collect();
        let mut dead: HashSet<&str> = HashSet::new();
        let mut todo: Vec<&str> = gone.iter().copied().collect();
        for id in self.inserted.iter().chain(&self.ended).map(String::as_str) {
            if self.is_broken(id) && dead.insert(id) {
                todo.push(id);
            }
        }
        // Relationships of missing concepts, recursively, and what shows any of them.
        while let Some(id) = todo.pop() {
            for r in at.outgoing(id).chain(at.incoming(id)) {
                if at.kind(r).is_some() && dead.insert(r) {
                    todo.push(r);
                }
            }
            dead.extend(at.shown_by(id).filter(|s| at.kind(s).is_some()));
        }
        // References to missing views.
        if self.removed.iter().any(|(id, op)| matches!(op, Op::InsertItem { item: Item::Diagram(_), .. }) && gone.contains(id.as_str())) {
            for d in at.model.diagrams() {
                walk_objects(&d.children, &mut |o| {
                    if crate::view::referenced_view(o).is_some_and(|v| gone.contains(v)) {
                        dead.insert(&o.common.id);
                    }
                });
            }
        }

        // In the views: with their contents and every connection attached.
        let mut views: HashSet<&str> = self.views.iter().map(String::as_str).filter(|v| at.diagram(v).is_some()).collect();
        views.extend(dead.iter().filter_map(|id| at.diagram_of(id)).map(|d| d.common.id.as_str()));
        views.extend(self.ended.iter().flat_map(|r| at.shown_by(r)).filter_map(|c| at.diagram_of(c)).map(|d| d.common.id.as_str()));
        let mut ops = Vec::new();
        let mut ids = HashSet::new();
        for d in at.in_model_order(views.into_iter()).into_iter().filter_map(|v| at.diagram(v)) {
            let mut on_view = HashSet::new();
            walk_objects(&d.children, &mut |o| {
                on_view.insert(o.common.id.as_str());
                on_view.extend(o.source_connections.iter().map(|c| c.common.id.as_str()));
            });
            let missing_end =
                |c: &Connection, end: &str| !on_view.contains(end) && (self.inserted.contains(&c.common.id) || gone.contains(end) || at.kind(end).is_some());
            let removals = view_removal_ops(
                d,
                |o| dead.contains(o.common.id.as_str()),
                |c| dead.contains(c.common.id.as_str()) || missing_end(c, &c.source) || missing_end(c, &c.target) || self.shows_old_ends(c),
            );
            for op in &removals {
                match op {
                    Op::RemoveObject { id } => walk_objects(at.object(id).map(|(_, o)| std::slice::from_ref(o)).unwrap_or_default(), &mut |o| {
                        ids.insert(o.common.id.clone());
                    }),
                    Op::RemoveConnection { id } => drop(ids.insert(id.clone())),
                    _ => {}
                }
            }
            ops.extend(removals);
        }
        for id in at.in_model_order(dead.iter().copied().filter(|id| at.kind(id) == Some(Kind::Relationship))) {
            ids.insert(id.to_string());
            ops.push(Op::RemoveItem { id: id.to_string() });
        }
        (ops, ids)
    }

    /// Does an object the patch inserted (or a relationship it gave other ends) refer to something
    /// that is not there, or to itself? A connection's ends are looked at per view.
    fn is_broken(&self, id: &str) -> bool {
        let at = self.at();
        match at.kind(id) {
            Some(Kind::Relationship) => at.relationship_ends(id).is_some_and(|(_, s, t)| !at.is_concept(s) || !at.is_concept(t)),
            Some(Kind::Object) => at.object(id).is_some_and(|(_, o)| {
                o.archimate_element.as_deref().is_some_and(|e| at.kind(e) != Some(Kind::Element))
                    || crate::view::referenced_view(o).is_some_and(|v| at.kind(v) != Some(Kind::Diagram))
            }),
            Some(Kind::Connection) => at.connection(id).is_some_and(|(_, owner, c)| {
                c.archimate_relationship.as_deref().is_some_and(|r| at.kind(r) != Some(Kind::Relationship))
                    || on_itself(at, id)
                    || connection_owner(at, &c.source).as_deref() != Some(owner.common.id.as_str())
            }),
            _ => false,
        }
    }

    /// Does a connection someone else drew show a relationship between its ends before the patch
    /// gave it others? (Changing a relationship by hand takes such a connection off, too.)
    fn shows_old_ends(&self, c: &Connection) -> bool {
        let Some(r) = c.archimate_relationship.as_deref().filter(|r| self.ended.contains(*r) && !self.inserted.contains(&c.common.id)) else {
            return false;
        };
        let at = self.at();
        let concept = |end: &str| match at.kind(end) {
            Some(Kind::Object) => at.object(end).and_then(|(_, o)| o.archimate_element.as_deref()),
            Some(Kind::Connection) => at.connection(end).and_then(|(_, _, c)| c.archimate_relationship.as_deref()),
            _ => None,
        };
        at.relationship(r).is_some_and(|r| concept(&c.source) != Some(&r.source) || concept(&c.target) != Some(&r.target))
    }

    /// Take missing specializations off the concepts: off all that use one this patch removed, and
    /// off those the patch gave one that is gone.
    fn clean_profiles(&mut self) -> Result<(), EditError> {
        let now: HashSet<String> = profile_ids(&self.ed.model).into_iter().collect();
        let gone: Vec<&str> = self.profiles.iter().filter(|p| !now.contains(*p)).map(String::as_str).collect();
        let mut concepts: Vec<String> = if gone.is_empty() { Vec::new() } else { self.ed.profile_users(&gone).into_iter().map(|(id, _)| id).collect() };
        let profiled = std::mem::take(&mut self.profiled);
        let given: HashSet<&String> = profiled.iter().collect();
        concepts.extend(profiled.iter().cloned());
        for id in concepts {
            let Some(attrs) = self.at().common(&id).and_then(|c| specializations::without_missing(c, &now)) else { continue };
            if given.contains(&id) {
                self.leave(&id);
            }
            self.run(Op::SetAttrs { id, attrs })?;
        }
        Ok(())
    }
}

impl Editor {
    /// Run `steps` against the model as it is, all or nothing. Nothing is logged yet.
    fn merge(&mut self, steps: &[Step], checked: bool) -> Result<Merged, EditError> {
        let mut skip: HashSet<String> = HashSet::new();
        let again = steps.iter().filter(|s| s.before.is_some() && is_insert(&s.op)).filter_map(|s| subject(&s.op)).map(|(_, id)| id.to_string()).collect();
        let mut pass = 1;
        loop {
            let mut m = Merge::new(self, checked, &skip, &again);
            let mut result = steps.iter().try_for_each(|s| m.step(s.clone()));
            if result.is_ok() {
                let (ops, ids) = m.dangling();
                let back: Vec<String> = ids.into_iter().filter(|id| m.inserted.contains(id) || m.ended.contains(id)).collect();
                if !back.is_empty() && pass < MAX_PASSES {
                    // Again without what cannot be there, instead of inserting and removing it.
                    m.roll_back();
                    skip.extend(back);
                    pass += 1;
                    continue;
                }
                m.left_out.extend(back);
                result = ops.into_iter().try_for_each(|op| m.run(op)).and_then(|()| m.clean_profiles());
            }
            if result.is_ok() && m.applied.is_empty() {
                result = Err(m.left_out.first().map_or(EditError::Empty, |id| EditError::NotFound { id: id.clone() }));
            }
            if let Err(e) = result {
                m.roll_back();
                return Err(e);
            }
            return Ok(Merged { applied: m.applied, inverses: m.inverses, left_out: m.left_out });
        }
    }

    fn commit_merged(&mut self, label: &str, merged: Merged) {
        self.finish(label, TxKind::Replace, merged.applied, merged.inverses);
        self.left_out = (self.version(), merged.left_out.len());
    }

    /// Apply a patch someone made (see the module documentation).
    pub(crate) fn cmd_apply_patch(&mut self, label: &str, patch: Patch) -> Result<(), EditError> {
        check(label, &patch)?;
        let merged = self.merge(&patch.steps(), true)?;
        self.commit_merged(label, merged);
        Ok(())
    }

    /// How many objects transaction `seq` left out, if it is the newest one here that ran a patch
    /// (or stepped back over one).
    pub fn left_out(&self, seq: u64) -> usize {
        Some(self.left_out).filter(|(of, _)| *of == seq).map_or(0, |(_, n)| n)
    }

    /// The largest message the shared model's server takes, in bytes.
    pub(crate) fn set_message_limit(&mut self, limit: Option<usize>) {
        self.message_limit = limit;
    }

    /// Refuse `command` if its message would be larger than the server takes.
    pub(crate) fn check_size(&self, command: &Command) -> Result<(), EditError> {
        /// Room for the rest of the message (ids, version).
        const ENVELOPE: usize = 512;
        struct Count(usize);
        impl std::io::Write for Count {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0 += buf.len();
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let Some(limit) = self.message_limit else { return Ok(()) };
        let mut size = Count(ENVELOPE);
        serde_json::to_writer(&mut size, command).expect("command to JSON");
        if size.0 > limit {
            return Err(EditError::TooLarge { size: size.0, limit });
        }
        Ok(())
    }

    /// Make the changes that turned `base` into `result` on the model as it is now, one undo step: a
    /// script works on a copy while its user (and others) keep editing. Returns how many objects
    /// were left out because they, or what they need, were deleted meanwhile. `base` = `None`: the
    /// model as it is. In a shared model it is the command [`Command::ApplyPatch`], refused before
    /// it changes anything if it is larger than the server takes. Nothing changed: no step.
    pub fn replace_since(&mut self, label: &str, base: Option<&Model>, mut result: Model) -> Result<usize, EditError> {
        let id = &self.model.common.id;
        if base.is_some_and(|b| b.common.id != *id) || result.common.id != *id {
            return Err(EditError::Changed { id: id.clone() });
        }
        // Images are not part of the XML, so a model read from XML (a script's result) has none: it
        // keeps those there are (backlog 44). Saving writes only the referenced ones.
        for (path, bytes) in &base.unwrap_or(&self.model).images {
            result.images.entry(path.clone()).or_insert_with(|| bytes.clone());
        }
        let patch = match base {
            Some(base) => Patch::between(base, &result),
            None if self.is_collaborative() => Patch::indexed(&self.model, self.index.clone(), &result),
            None => {
                let ops = diff::diff_indexed(&self.model, self.index.clone(), &result);
                if !ops.is_empty() {
                    self.commit(label, ops)?;
                }
                return Ok(0);
            }
        };
        if patch.ops.is_empty() {
            return Ok(0);
        }
        if self.is_collaborative() {
            let command = Command::ApplyPatch { label: label.to_string(), patch };
            self.check_size(&command)?;
            self.execute(command)?;
        } else {
            let merged = self.merge(&patch.steps(), false)?;
            self.commit_merged(label, merged);
        }
        Ok(self.left_out(self.version()))
    }

    /// Did a patch make logged transaction `seq`, or is it the undo or redo of one?
    pub(super) fn is_patch(&self, mut seq: u64) -> bool {
        while let Some(t) = self.logged(seq) {
            match (t.kind, t.of) {
                (TxKind::Replace, _) => return true,
                (_, Some(of)) if of < seq => seq = of,
                _ => return false,
            }
        }
        false
    }

    /// [`Editor::revert`] for a patch: its inverses, merged into the model as it is now.
    pub(super) fn revert_patch(&mut self, seq: u64, kind: TxKind) -> Result<(), EditError> {
        let t = self.logged(seq).ok_or(EditError::NotUndoable { seq })?;
        let label = t.label.clone();
        // What the patch put in: for an object it had taken out before, that is how it left it.
        let inserted: HashMap<String, Op> = t
            .ops
            .iter()
            .filter(|op| is_insert(op))
            .flat_map(shells)
            .filter(is_insert)
            .filter_map(|op| subject(&op).map(|(_, id)| id.to_string()).map(|id| (id, op)))
            .collect();
        let mut steps = Vec::new();
        for (inverse, op) in t.inverse.iter().zip(&t.ops).rev() {
            if is_insert(inverse) {
                steps.extend(shells(inverse).into_iter().map(|op| {
                    let before = subject(&op).filter(|_| is_insert(&op)).and_then(|(_, id)| inserted.get(id).cloned());
                    Step { op, before }
                }));
            } else {
                steps.push(Step { op: inverse.clone(), before: Some(op.clone()) });
            }
        }
        let merged = self.merge(&steps, false)?;
        self.record(&label, kind, Some(seq), merged.applied, Arc::new(merged.inverses));
        self.left_out = (self.version(), merged.left_out.len());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<(String, String)> {
        text.split_whitespace().filter_map(|p| p.split_once('=')).map(|(k, v)| (k.into(), v.into())).collect()
    }

    #[test]
    fn lists_are_merged_entry_by_entry() {
        let check = |before: &str, after: &str, now: &str, expected: &str| {
            assert_eq!(merge_attrs(&list(before), &list(after), &list(now)), list(expected), "{before} -> {after} on {now}");
        };
        check("a=1 b=2", "b=2 a=3", "a=1 b=2", "b=2 a=3"); // unchanged: exactly the patch's list
        check("a=1 b=2", "a=9 b=2", "a=1 b=7 c=3", "a=9 b=7 c=3");
        check("a=1 b=2", "a=9 b=2", "a=5 b=2", "a=9 b=2"); // the patch's value over a later one
        check("a=1 b=2", "b=2", "a=5 b=2 c=3", "b=2 c=3");
        check("a=1", "a=1 n=5", "a=2 c=3", "a=2 n=5 c=3");
        check("", "n=5", "n=6", "n=5"); // added by both
        check("a=1 b=2", "a=9 b=2", "b=2", "b=2"); // removed by someone else: stays removed
        check("a=1", "n=5", "c=3", "c=3 n=5");
    }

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
