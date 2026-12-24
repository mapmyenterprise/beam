//! Values while a query runs: equality with "unknown", the order of `ORDER BY`, and keys for
//! grouping and `DISTINCT`.

use std::cmp::Ordering;
use std::rc::Rc;

/// Place of an element, relationship or view in the model: the folder's number in model order, then
/// the position in the folder. So handles sort in model order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Handle(pub u64);

impl Handle {
    pub fn new(folder: u32, at: u32) -> Handle {
        Handle(u64::from(folder) << 32 | u64::from(at))
    }

    pub fn folder(self) -> usize {
        (self.0 >> 32) as usize
    }

    pub fn at(self) -> usize {
        self.0 as u32 as usize
    }
}

/// What a step of a pattern goes along. Relationships come before views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Edge {
    Relationship(Handle),
    /// A concept is on a view. No object of its own in the model.
    InView {
        concept: Handle,
        view: Handle,
    },
}

/// A text of the model, or one made by the query.
#[derive(Debug, Clone)]
pub enum Text<'a> {
    Model(&'a str),
    Made(Rc<str>),
}

impl PartialEq for Text<'_> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for Text<'_> {}

/// As the text itself: so a set of texts can be asked with a `&str`.
impl std::hash::Hash for Text<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (**self).hash(state);
    }
}

impl std::borrow::Borrow<str> for Text<'_> {
    fn borrow(&self) -> &str {
        self
    }
}

impl std::ops::Deref for Text<'_> {
    type Target = str;
    fn deref(&self) -> &str {
        match self {
            Text::Model(s) => s,
            Text::Made(s) => s,
        }
    }
}

#[derive(Debug)]
pub struct List<'a> {
    pub items: Vec<Value<'a>>,
    /// See [`Value::weight`].
    weight: usize,
    /// Lists inside lists.
    pub depth: u32,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Path {
    /// One more than edges.
    pub nodes: Vec<Handle>,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone)]
pub enum Value<'a> {
    Null,
    Bool(bool),
    Int(i64),
    /// Always finite: what is not becomes `Null`.
    Float(f64),
    Text(Text<'a>),
    /// An element, a relationship or a view.
    Node(Handle),
    InView {
        concept: Handle,
        view: Handle,
    },
    List(Rc<List<'a>>),
    Path(Rc<Path>),
}

impl From<Edge> for Value<'_> {
    fn from(e: Edge) -> Self {
        match e {
            Edge::Relationship(r) => Value::Node(r),
            Edge::InView { concept, view } => Value::InView { concept, view },
        }
    }
}

impl<'a> Value<'a> {
    pub fn list(items: Vec<Value<'a>>) -> Value<'a> {
        let weight = items.iter().map(Value::weight).fold(1, usize::saturating_add);
        let depth = 1 + items.iter().map(|v| if let Value::List(l) = v { l.depth } else { 0 }).max().unwrap_or(0);
        Value::List(Rc::new(List { items, weight, depth }))
    }

    pub fn made(text: impl Into<Rc<str>>) -> Value<'a> {
        Value::Text(Text::Made(text.into()))
    }

    pub fn float(v: f64) -> Value<'a> {
        if v.is_finite() {
            Value::Float(v)
        } else {
            Value::Null
        }
    }

    /// How much comparing or writing out the value costs, in values. A list counts what is in it as
    /// often as it is there, although in memory it is shared.
    pub fn weight(&self) -> usize {
        match self {
            Value::Text(t) => 1 + t.len() / 32,
            Value::List(l) => l.weight,
            Value::Path(p) => 1 + p.nodes.len() * 2,
            _ => 1,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    fn number(&self) -> Option<f64> {
        match self {
            Value::Int(n) => Some(*n as f64),
            Value::Float(n) => Some(*n),
            _ => None,
        }
    }

    /// `=`: `None` = unknown, because one side or a part of it is null. Values of different types are
    /// not equal.
    pub fn equals(&self, other: &Value) -> Option<bool> {
        match (self, other) {
            (Value::Null, _) | (_, Value::Null) => None,
            (Value::List(a), Value::List(b)) => {
                if a.items.len() != b.items.len() {
                    return Some(false);
                }
                let mut unknown = false;
                for (a, b) in a.items.iter().zip(&b.items) {
                    match a.equals(b) {
                        Some(false) => return Some(false),
                        None => unknown = true,
                        Some(true) => {}
                    }
                }
                (!unknown).then_some(true)
            }
            _ => Some(self.order(other) == Ordering::Equal),
        }
    }

    /// `<` and the like: only numbers with numbers, texts with texts, booleans with booleans.
    pub fn compares(&self, other: &Value) -> Option<Ordering> {
        match (self, other) {
            (Value::Text(_), Value::Text(_)) | (Value::Bool(_), Value::Bool(_)) => Some(self.order(other)),
            _ if self.number().is_some() && other.number().is_some() => Some(self.order(other)),
            _ => None,
        }
    }

    /// Place of the type in the order below, from openCypher: nodes, relationships, lists, paths,
    /// texts, booleans, numbers, null.
    fn rank(&self) -> u8 {
        match self {
            Value::Node(_) => 0,
            Value::InView { .. } => 1,
            Value::List(_) => 2,
            Value::Path(_) => 3,
            Value::Text(_) => 4,
            Value::Bool(_) => 5,
            Value::Int(_) | Value::Float(_) => 6,
            Value::Null => 7,
        }
    }

    /// The order of `ORDER BY`, `min` and `max`: total, null last. Texts by character code, objects
    /// of the model in model order.
    pub fn order(&self, other: &Value) -> Ordering {
        match (self, other) {
            (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
            (Value::Int(a), Value::Int(b)) => a.cmp(b),
            (Value::Int(a), Value::Float(b)) => int_float(*a, *b),
            (Value::Float(a), Value::Int(b)) => int_float(*b, *a).reverse(),
            (Value::Float(a), Value::Float(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
            (Value::Text(a), Value::Text(b)) => (**a).cmp(b),
            (Value::Node(a), Value::Node(b)) => a.cmp(b),
            (Value::InView { concept: a, view: v }, Value::InView { concept: b, view: w }) => (a, v).cmp(&(b, w)),
            (Value::List(a), Value::List(b)) => {
                let parts = a.items.iter().zip(&b.items).map(|(a, b)| a.order(b)).find(|o| o.is_ne());
                parts.unwrap_or_else(|| a.items.len().cmp(&b.items.len()))
            }
            (Value::Path(a), Value::Path(b)) => a.cmp(b),
            _ => self.rank().cmp(&other.rank()),
        }
    }

    /// Bytes that are the same for values that count as one in `DISTINCT` and as a grouping key:
    /// here null is the same as null, and 1 as 1.0.
    pub fn key(&self, out: &mut Vec<u8>) {
        out.push(self.rank());
        let mut number = |n: u64| out.extend(n.to_le_bytes());
        match self {
            Value::Null => {}
            Value::Bool(b) => out.push(*b as u8),
            Value::Int(n) => {
                out.push(0);
                out.extend(n.to_le_bytes());
            }
            Value::Float(f) => {
                let whole = *f as i64;
                let is_whole = int_float(whole, *f).is_eq();
                out.push(!is_whole as u8);
                out.extend(if is_whole { whole.to_le_bytes() } else { f.to_le_bytes() });
            }
            Value::Text(t) => {
                number(t.len() as u64);
                out.extend(t.as_bytes());
            }
            Value::Node(h) => number(h.0),
            Value::InView { concept, view } => {
                number(concept.0);
                number(view.0);
            }
            Value::List(l) => {
                number(l.items.len() as u64);
                for v in &l.items {
                    v.key(out);
                }
            }
            Value::Path(p) => {
                number(p.nodes.len() as u64);
                p.nodes.iter().for_each(|n| number(n.0));
                for e in &p.edges {
                    Value::from(*e).key(out);
                }
            }
        }
    }
}

/// Exact, also where a float cannot hold the whole number.
fn int_float(a: i64, b: f64) -> Ordering {
    if b >= 9_223_372_036_854_775_808.0 {
        return Ordering::Less;
    }
    if b < -9_223_372_036_854_775_808.0 {
        return Ordering::Greater;
    }
    let whole = b.trunc();
    a.cmp(&(whole as i64)).then(0.0_f64.partial_cmp(&(b - whole)).unwrap_or(Ordering::Equal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_numbers_and_floats_compare_exactly() {
        let big = (1_i64 << 53) + 1;
        assert_eq!(int_float(big, (1_i64 << 53) as f64), Ordering::Greater);
        assert_eq!(int_float(i64::MAX, 9.3e18), Ordering::Less);
        assert_eq!(int_float(i64::MIN, -9.3e18), Ordering::Greater);
        assert_eq!(int_float(-1, -1.5), Ordering::Greater);
        assert_eq!(int_float(1, 1.5), Ordering::Less);
        assert_eq!(int_float(2, 2.0), Ordering::Equal);
    }

    #[test]
    fn keys_are_the_same_exactly_for_equal_values() {
        let key = |v: &Value| {
            let mut out = Vec::new();
            v.key(&mut out);
            out
        };
        let values = [
            Value::Null,
            Value::Bool(true),
            Value::Int(1),
            Value::Float(1.0),
            Value::Float(1.5),
            Value::Float(1e300),
            Value::made("1"),
            Value::made(""),
            Value::Node(Handle(1)),
            Value::list(vec![Value::Int(1), Value::Null]),
            Value::list(vec![Value::Int(1)]),
            Value::list(vec![]),
        ];
        for a in &values {
            for b in &values {
                assert_eq!(key(a) == key(b), a.order(b).is_eq(), "{a:?} {b:?}");
            }
        }
    }
}
