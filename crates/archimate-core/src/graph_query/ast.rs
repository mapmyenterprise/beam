//! What the parser makes of a query. Names are not resolved yet; every part knows its place in the
//! text (byte offsets), for error messages.

use crate::index::Direction;

/// A part of the query text: byte offsets, `start..end`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn to(self, end: Span) -> Span {
        Span { start: self.start, end: end.end.max(self.start) }
    }
}

#[derive(Debug, Clone)]
pub struct Name {
    pub text: String,
    pub span: Span,
}

#[derive(Debug)]
pub struct Query {
    /// Ends with a `Return`, the only one.
    pub clauses: Vec<Clause>,
}

#[derive(Debug)]
pub enum Clause {
    Match(Match),
    With(Projection),
    Return(Projection),
}

#[derive(Debug)]
pub struct Match {
    pub optional: bool,
    pub paths: Vec<PathPattern>,
    pub filter: Option<Expr>,
    pub span: Span,
}

/// `WITH` or `RETURN`.
#[derive(Debug)]
pub struct Projection {
    pub distinct: bool,
    /// `*`: all variables, before the items.
    pub all: bool,
    pub items: Vec<Item>,
    /// Expressions, `true` = descending.
    pub order: Vec<(Expr, bool)>,
    pub skip: u64,
    pub limit: Option<u64>,
    /// `WITH … WHERE`.
    pub filter: Option<Expr>,
    pub span: Span,
}

#[derive(Debug)]
pub struct Item {
    pub expr: Expr,
    pub alias: Option<Name>,
    /// The expression as written: the column name without an alias.
    pub text: String,
}

/// Which of the matching paths count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Search {
    All,
    AnyShortest,
    AllShortest,
}

/// `(a)-[r]->(b)…`: one node more than steps.
#[derive(Debug)]
pub struct PathPattern {
    pub name: Option<Name>,
    pub search: Search,
    pub nodes: Vec<NodePattern>,
    pub steps: Vec<StepPattern>,
    pub span: Span,
}

#[derive(Debug)]
pub struct NodePattern {
    pub name: Option<Name>,
    /// Alternatives; empty = any.
    pub labels: Vec<Name>,
    pub properties: Vec<(Name, Expr)>,
}

#[derive(Debug)]
pub struct StepPattern {
    pub name: Option<Name>,
    pub types: Vec<Name>,
    pub properties: Vec<(Name, Expr)>,
    /// Seen from the node on the left.
    pub direction: Direction,
    pub repeat: Option<Repeat>,
    pub span: Span,
}

/// `{min,max}`; without `max` as many as there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repeat {
    pub min: u32,
    pub max: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextOp {
    StartsWith,
    EndsWith,
    Contains,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
}

#[derive(Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
    /// Levels from here down. The parser refuses deep expressions, so that every walk over one can
    /// recurse.
    pub depth: u32,
}

#[derive(Debug)]
pub enum ExprKind {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Variable(String),
    /// `n.name`
    Property(Box<Expr>, Name),
    /// `n.prop["Owner"]`; `true` = `n.props["Owner"]`, all values of a repeated key.
    UserProperty(Box<Expr>, Box<Expr>, bool),
    /// `n:Label|Label`
    HasLabel(Box<Expr>, Vec<Name>),
    List(Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    And(Vec<Expr>),
    Or(Vec<Expr>),
    Xor(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Compare(CompareOp, Box<Expr>, Box<Expr>),
    /// `true` = `IS NOT NULL`
    IsNull(Box<Expr>, bool),
    In(Box<Expr>, Box<Expr>),
    TextMatch(TextOp, Box<Expr>, Box<Expr>),
    Regex(Box<Expr>, Box<Expr>),
    Math(MathOp, Box<Expr>, Box<Expr>),
    Negate(Box<Expr>),
    /// `count(*)` has no arguments and `star`.
    Call {
        name: Name,
        distinct: bool,
        star: bool,
        args: Vec<Expr>,
    },
    /// `(n)--()` as a condition: `false`; `EXISTS { … }`: `true`, may name new variables.
    Exists(Box<Match>, bool),
}

impl Expr {
    pub fn children(&self) -> Vec<&Expr> {
        use ExprKind::*;
        match &self.kind {
            Null | Bool(_) | Int(_) | Float(_) | Text(_) | Variable(_) | Exists(..) => Vec::new(),
            Property(a, _) | HasLabel(a, _) | Not(a) | IsNull(a, _) | Negate(a) => vec![a],
            UserProperty(a, b, _) | Index(a, b) | Xor(a, b) | Compare(_, a, b) | In(a, b) | TextMatch(_, a, b) | Regex(a, b) | Math(_, a, b) => vec![a, b],
            List(v) | And(v) | Or(v) => v.iter().collect(),
            Call { args, .. } => args.iter().collect(),
        }
    }

    /// The same expression, wherever it stands in the text. Patterns never count as the same.
    pub fn same(&self, other: &Expr) -> bool {
        use ExprKind::*;
        let alike = match (&self.kind, &other.kind) {
            (Null, Null) | (List(_), List(_)) | (And(_), And(_)) | (Or(_), Or(_)) | (Xor(..), Xor(..)) | (Not(_), Not(_)) => true,
            (Index(..), Index(..)) | (In(..), In(..)) | (Regex(..), Regex(..)) | (Negate(_), Negate(_)) => true,
            (Bool(a), Bool(b)) => a == b,
            (Int(a), Int(b)) => a == b,
            (Float(a), Float(b)) => a == b,
            (Text(a), Text(b)) | (Variable(a), Variable(b)) => a == b,
            (Property(_, a), Property(_, b)) => a.text == b.text,
            (UserProperty(_, _, a), UserProperty(_, _, b)) | (IsNull(_, a), IsNull(_, b)) => a == b,
            (HasLabel(_, a), HasLabel(_, b)) => a.iter().map(|n| &n.text).eq(b.iter().map(|n| &n.text)),
            (Compare(a, ..), Compare(b, ..)) => a == b,
            (TextMatch(a, ..), TextMatch(b, ..)) => a == b,
            (Math(a, ..), Math(b, ..)) => a == b,
            (Call { name: a, distinct: c, star: e, .. }, Call { name: b, distinct: d, star: f, .. }) => {
                a.text.eq_ignore_ascii_case(&b.text) && c == d && e == f
            }
            _ => false,
        };
        let (mine, theirs) = (self.children(), other.children());
        alike && self.depth == other.depth && mine.len() == theirs.len() && mine.iter().zip(theirs).all(|(a, b)| a.same(b))
    }
}
