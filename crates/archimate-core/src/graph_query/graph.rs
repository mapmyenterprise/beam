//! The model as the matcher sees it: handles in model order instead of ids, and what one query has
//! already looked up in the index ([`Indexed`]).

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::Rc;

use super::names::{kinds_by_name, layers_of, unknown_kind, Kinds};
use super::value::{Edge, Handle, Text, Value};
use super::{Budget, Fault};
use crate::index::{Direction, Indexed};
use crate::model::*;

/// For the names of the concept types, looked up for every object a query goes over. Only these names
/// are ever keys; ids come from a file and use the default hasher, which no chosen ids can slow down.
#[derive(Default)]
pub struct QuickHasher(u64);

impl Hasher for QuickHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(8) {
            let mut n = [0; 8];
            n[..part.len()].copy_from_slice(part);
            self.write_u64(u64::from_le_bytes(n));
        }
    }
    fn write_u64(&mut self, n: u64) {
        let mixed = (self.0 ^ n).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = mixed ^ (mixed >> 32);
    }
}

type Quick = BuildHasherDefault<QuickHasher>;

/// One way on from a node.
#[derive(Debug, Clone, Copy)]
pub struct Hop {
    pub edge: Edge,
    pub kind: Kinds,
    /// It starts here / it ends here. Both for a relationship from a concept to itself.
    pub out: bool,
    pub into: bool,
    pub other: Handle,
}

impl Hop {
    /// Does a step of these kinds go along here, in this direction as seen from the node?
    pub fn fits(&self, kinds: Kinds, direction: Direction) -> bool {
        self.kind.has(kinds)
            && match direction {
                Direction::Out => self.out,
                Direction::In => self.into,
                Direction::Both => true,
            }
    }
}

/// The ways on from one node, a part of a list that may hold those of others too.
#[derive(Debug, Clone)]
pub struct Hops {
    list: Rc<[Hop]>,
    from: usize,
    to: usize,
}

impl std::ops::Deref for Hops {
    type Target = [Hop];
    fn deref(&self) -> &[Hop] {
        &self.list[self.from..self.to]
    }
}

impl From<Vec<Hop>> for Hops {
    fn from(list: Vec<Hop>) -> Hops {
        Hops { from: 0, to: list.len(), list: list.into() }
    }
}

pub struct Graph<'a> {
    pub at: Indexed<'a>,
    /// In model order; a handle has the position here.
    folders: Vec<&'a Folder>,
    folder_numbers: HashMap<&'a str, u32>,
    /// Items in the folders before each folder.
    before: Vec<usize>,
    pub items: usize,
    kinds: HashMap<&'static str, Kinds, Quick>,
    specializations: HashMap<&'a str, &'a str>,
    /// What has been asked for, with one place for every item of the model, made with the first: the
    /// relationships at a concept; the views of a concept or the concepts on a view.
    hops: Vec<Option<Hops>>,
    memberships: Vec<Option<Hops>>,
    /// How many of `hops` were asked for one by one.
    asked: usize,
    /// The nodes of some kinds.
    nodes: HashMap<Kinds, Rc<[Handle]>>,
}

impl<'a> Graph<'a> {
    pub fn new(at: Indexed<'a>) -> Self {
        let folders = at.model.all_folders();
        let mut folder_numbers = HashMap::with_capacity(folders.len());
        for (i, f) in folders.iter().enumerate() {
            folder_numbers.entry(f.common.id.as_str()).or_insert(i as u32);
        }
        let mut items = 0;
        let mut before = Vec::with_capacity(folders.len());
        for f in &folders {
            before.push(items);
            items += f.items.len();
        }
        let profiles = at.model.common.extra_children.iter().filter(|n| n.name == "profile");
        let specializations = profiles.filter_map(|n| Some((n.attr("id")?, n.attr("name")?))).collect();
        Graph {
            at,
            folders,
            folder_numbers,
            kinds: kinds_by_name().collect(),
            specializations,
            before,
            items,
            hops: Vec::new(),
            asked: 0,
            memberships: Vec::new(),
            nodes: HashMap::new(),
        }
    }

    fn kind_named(&self, name: &str) -> Kinds {
        self.kinds.get(name).copied().unwrap_or_else(|| unknown_kind(name))
    }

    /// The element, relationship or view with this id.
    pub fn resolve(&self, id: &str) -> Option<Handle> {
        let (folder, at) = self.at.locate(id, |f| self.folder_numbers.get(f).map(|n| (*n, self.folders[*n as usize])))?;
        Some(Handle::new(folder, at as u32))
    }

    pub fn item(&self, h: Handle) -> &'a Item {
        &self.folders[h.folder()].items[h.at()]
    }

    pub fn common(&self, h: Handle) -> &'a Common {
        match self.item(h) {
            Item::Element(e) => &e.common,
            Item::Relationship(r) => &r.common,
            Item::Diagram(d) => &d.common,
            Item::Other(_) => unreachable!("handles are made for concepts and views only"),
        }
    }

    pub fn kind(&self, h: Handle) -> Kinds {
        match self.item(h) {
            Item::Element(e) => self.kind_named(&e.kind),
            Item::Relationship(r) => self.kind_named(&r.kind),
            _ => Kinds::VIEWS,
        }
    }

    pub fn kind_name(&self, h: Handle) -> &'a str {
        match self.item(h) {
            Item::Element(e) => &e.kind,
            Item::Relationship(r) => &r.kind,
            _ => "View",
        }
    }

    /// The labels a query can use for this node: its type, its layers, what it is.
    pub fn labels(&self, h: Handle) -> Vec<&'a str> {
        let kind = self.kind_name(h);
        let mut out = vec![kind];
        match self.item(h) {
            Item::Element(_) => {
                out.extend(layers_of(kind));
                out.push("Element");
            }
            Item::Relationship(_) => out.push("Relationship"),
            _ => {}
        }
        out
    }

    /// The name of its (first) specialization.
    pub fn specialization(&self, h: Handle) -> Option<&'a str> {
        let (_, ids) = self.common(h).extra_attrs.iter().find(|(k, _)| k == "profiles")?;
        self.specializations.get(ids.split_whitespace().next()?).copied()
    }

    pub fn ends(&self, h: Handle) -> Option<(Handle, Handle)> {
        let Item::Relationship(r) = self.item(h) else { return None };
        Some((self.resolve(&r.source)?, self.resolve(&r.target)?))
    }

    /// How many nodes of these kinds there are, without the views.
    pub fn count(&self, kinds: Kinds) -> usize {
        self.at.count_of(|name| self.kind_named(name).has(kinds))
    }

    /// The nodes of these kinds, in model order.
    pub fn nodes(&mut self, kinds: Kinds, budget: &mut Budget) -> Result<Rc<[Handle]>, Fault> {
        if let Some(list) = self.nodes.get(&kinds) {
            return Ok(list.clone());
        }
        let count = self.count(kinds);
        let views = kinds.has(Kinds::VIEWS);
        let mut out: Vec<Handle>;
        if count < self.count(Kinds::NODES) / 32 && !views {
            // Few: by id, and sorted by the index.
            let items = self.at.concepts_of(|name| self.kind_named(name).has(kinds));
            out = items.into_iter().filter_map(|i| self.resolve(i.id()?)).collect();
        } else {
            out = Vec::with_capacity(count);
            let mut concepts = 0;
            for (f, folder) in self.folders.iter().enumerate() {
                for (i, item) in folder.items.iter().enumerate() {
                    let h = Handle::new(f as u32, i as u32);
                    let wanted = match item {
                        Item::Element(e) => self.kind_named(&e.kind).has(kinds),
                        Item::Relationship(r) => self.kind_named(&r.kind).has(kinds),
                        Item::Diagram(d) => {
                            out.extend((views && self.resolve(&d.common.id) == Some(h)).then_some(h));
                            continue;
                        }
                        Item::Other(_) => continue,
                    };
                    if wanted {
                        concepts += 1;
                        out.push(h);
                    }
                }
            }
            // In a broken file with an id twice, the index knows the first object only: then there
            // are more here than there.
            if concepts != count {
                out.retain(|h| self.resolve(&self.common(*h).id) == Some(*h));
            }
        }
        budget.spend(out.len())?;
        let list: Rc<[Handle]> = out.into();
        self.nodes.insert(kinds, list.clone());
        Ok(list)
    }

    /// The relationships at a concept, by their place in the model. One whose other end does not
    /// exist (a broken file) leads nowhere and is left out.
    pub fn hops(&mut self, from: Handle, budget: &mut Budget) -> Result<Hops, Fault> {
        let place = self.place(from);
        if let Some(Some(list)) = self.hops.get(place) {
            return Ok(list.clone());
        }
        if self.hops.is_empty() {
            self.hops.resize(self.items, None);
        }
        self.asked += 1;
        if self.asked == 2 + self.count(Kinds::NODES) / 32 && self.all_hops(budget)? {
            return Ok(self.hops[place].clone().unwrap_or_else(|| Vec::new().into()));
        }
        let id = &self.common(from).id;
        let (outgoing, incoming) = (self.at.outgoing(id), self.at.incoming(id));
        let count = outgoing.len() + incoming.len();
        budget.spend(1 + count)?;
        let mut out: Vec<Hop> = Vec::with_capacity(count);
        for (id, outgoing) in outgoing.map(|r| (r, true)).chain(incoming.map(|r| (r, false))) {
            let Some(h) = self.resolve(id) else { continue };
            let Item::Relationship(r) = self.item(h) else { continue };
            let Some(other) = self.resolve(if outgoing { &r.target } else { &r.source }) else { continue };
            let is_loop = other == from;
            out.push(Hop { edge: Edge::Relationship(h), kind: self.kind_named(&r.kind), out: outgoing || is_loop, into: !outgoing || is_loop, other });
        }
        out.sort_by_key(|h| h.edge);
        out.dedup_by_key(|h| h.edge); // from a concept to itself: in both lists
        let list = Hops::from(out);
        self.hops[place] = Some(list.clone());
        Ok(list)
    }

    /// The position of an item among all items.
    pub fn place(&self, h: Handle) -> usize {
        self.before[h.folder()] + h.at()
    }

    /// The relationships at every concept, from one walk over the model: for a query that goes
    /// everywhere this is several times faster than asking the index for each. `false` = the file is
    /// broken (an id twice); only the index knows which object an id names then.
    fn all_hops(&mut self, budget: &mut Budget) -> Result<bool, Fault> {
        let concepts = self.count(Kinds::NODES);
        budget.spend(concepts)?;
        let mut ids: HashMap<&str, Handle> = HashMap::with_capacity(concepts);
        let mut relationships: Vec<(Handle, &Relationship)> = Vec::new();
        for (f, folder) in self.folders.iter().enumerate() {
            for (i, item) in folder.items.iter().enumerate() {
                let h = Handle::new(f as u32, i as u32);
                match item {
                    Item::Element(e) => drop(ids.insert(&e.common.id, h)),
                    Item::Relationship(r) => {
                        ids.insert(&r.common.id, h);
                        relationships.push((h, r));
                    }
                    _ => {}
                }
            }
        }
        if ids.len() != concepts || relationships.len() != self.count(Kinds::RELATIONSHIPS) {
            return Ok(false);
        }
        let mut found: Vec<(usize, Hop)> = Vec::with_capacity(relationships.len() * 2);
        let mut ends = vec![0; self.hops.len() + 1];
        for (h, r) in relationships {
            let (Some(&source), Some(&target)) = (ids.get(r.source.as_str()), ids.get(r.target.as_str())) else { continue };
            let (edge, kind, is_loop) = (Edge::Relationship(h), self.kind_named(&r.kind), source == target);
            found.push((self.place(source), Hop { edge, kind, out: true, into: is_loop, other: target }));
            if !is_loop {
                found.push((self.place(target), Hop { edge, kind, out: false, into: true, other: source }));
            }
        }
        // Sorted by node, each node's in the order found: by the relationship's place.
        found.iter().for_each(|(place, _)| ends[place + 1] += 1);
        for i in 1..ends.len() {
            ends[i] += ends[i - 1];
        }
        let mut next = ends.clone();
        let mut order = vec![0; found.len()];
        for (i, (place, _)) in found.iter().enumerate() {
            order[next[*place]] = i;
            next[*place] += 1;
        }
        let list: Rc<[Hop]> = order.into_iter().map(|i| found[i].1).collect();
        self.hops = ends.windows(2).map(|w| Some(Hops { list: list.clone(), from: w[0], to: w[1] })).collect();
        Ok(true)
    }

    /// The number of relationships at a node, without looking at them.
    pub fn degree(&self, h: Handle) -> usize {
        if let Some(Some(known)) = self.hops.get(self.place(h)) {
            return known.len();
        }
        let id = &self.common(h).id;
        self.at.outgoing(id).len() + self.at.incoming(id).len()
    }

    /// The views a concept is on, or the concepts on a view.
    pub fn memberships(&mut self, from: Handle, budget: &mut Budget) -> Result<Hops, Fault> {
        let place = self.place(from);
        if let Some(Some(list)) = self.memberships.get(place) {
            return Ok(list.clone());
        }
        let mut others: Vec<Handle> = Vec::new();
        let on_view = if let Item::Diagram(d) = self.item(from) {
            fn walk<'m>(list: &'m [DiagramObject], out: &mut Vec<&'m str>) {
                for o in list {
                    out.extend(o.archimate_element.as_deref());
                    out.extend(o.source_connections.iter().filter_map(|c| c.archimate_relationship.as_deref()));
                    walk(&o.children, out);
                }
            }
            let mut ids = Vec::new();
            walk(&d.children, &mut ids);
            budget.spend(1 + ids.len())?;
            others.extend(ids.into_iter().filter(|id| self.at.is_concept(id)).filter_map(|id| self.resolve(id)));
            true
        } else {
            let id = &self.common(from).id;
            budget.spend(1 + self.at.shown_by(id).len())?;
            others.extend(self.at.views_showing(id).iter().filter_map(|d| self.resolve(&d.common.id)));
            false
        };
        others.sort();
        others.dedup();
        let hop = |other: Handle| {
            let (concept, view) = if on_view { (other, from) } else { (from, other) };
            Hop { edge: Edge::InView { concept, view }, kind: Kinds::IN_VIEW, out: !on_view, into: on_view, other }
        };
        let list = Hops::from(others.into_iter().map(hop).collect::<Vec<_>>());
        if self.memberships.is_empty() {
            self.memberships.resize(self.items, None);
        }
        self.memberships[place] = Some(list.clone());
        Ok(list)
    }

    /// The node at the other end of an edge.
    pub fn across(&self, edge: Edge, from: Handle) -> Option<Handle> {
        let (a, b) = match edge {
            Edge::Relationship(r) => self.ends(r)?,
            Edge::InView { concept, view } => (concept, view),
        };
        Some(if a == from { b } else { a })
    }
}

/// A text of the model; empty is the same as not there (Archi writes neither).
pub fn text_or_null<'a>(text: Option<&'a str>) -> Value<'a> {
    text.filter(|t| !t.is_empty()).map_or(Value::Null, |t| Value::Text(Text::Model(t)))
}
