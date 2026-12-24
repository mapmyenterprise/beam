//! From the parsed query to what [`super::exec`] runs: names become places in a row, types are
//! checked as far as the text tells them, and every `MATCH` gets an order of steps.
//!
//! **The order of steps.** A `MATCH` starts at the node with the fewest candidates (a variable that
//! is already bound, an id, a rare type, an equality on a name or property), or at the relationships
//! of a rare type, and goes on from what is bound: relationships between two bound nodes first,
//! then single ones, then repeated ones, then shortest paths. As long as the first node as written
//! has at most [`WRITTEN_FIRST`] times the candidates of the best one, the pattern runs as written.
//! Every `AND` part of `WHERE` is checked as soon as its variables are bound.
//!
//! The result does not depend on any of this: rows come in the order of the pattern as written
//! ([`super`], "Order"), and if the steps ran in another order, the matches are sorted.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::rc::Rc;

use regex_automata::meta::Regex;

use super::ast::{self, Clause, CompareOp, Expr, ExprKind, MathOp, Name, Repeat, Search, Span, TextOp};
use super::graph::Graph;
use super::names::{node_kinds, relationship_kinds, Kinds, IN_VIEW};
use super::value::{Text, Value};
use super::{Code, Fault};
use crate::index::Direction;

const WRITTEN_FIRST: usize = 4;

type Res<T> = Result<T, Fault>;

/// What is known about a value before the query runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    Any,
    Null,
    Bool,
    Number,
    Text,
    /// An element, relationship, view, or `IN_VIEW`.
    Node,
    List,
    Path,
}

impl Ty {
    fn may_be(self, wanted: &[Ty]) -> bool {
        matches!(self, Ty::Any | Ty::Null) || wanted.contains(&self)
    }

    fn describe(self) -> &'static str {
        match self {
            Ty::Any => "a value",
            Ty::Null => "null",
            Ty::Bool => "true or false",
            Ty::Number => "a number",
            Ty::Text => "a text",
            Ty::Node => "a node or relationship",
            Ty::List => "a list",
            Ty::Path => "a path",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Id,
    Name,
    Documentation,
    Type,
    Specialization,
}

const FIELDS: [(&str, Field); 5] =
    [("name", Field::Name), ("documentation", Field::Documentation), ("type", Field::Type), ("id", Field::Id), ("specialization", Field::Specialization)];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func {
    ToLower,
    ToUpper,
    Size,
    Length,
    Coalesce,
    Labels,
    Nodes,
    Relationships,
    ToInteger,
    ToFloat,
    ToText,
    StartNode,
    EndNode,
}

/// Name, function, what it takes, what it gives. `type` and `id` are fields.
const FUNCTIONS: [(&str, Func, &[Ty], Ty); 13] = [
    ("toLower", Func::ToLower, &[Ty::Text], Ty::Text),
    ("toUpper", Func::ToUpper, &[Ty::Text], Ty::Text),
    ("size", Func::Size, &[Ty::Text, Ty::List], Ty::Number),
    ("length", Func::Length, &[Ty::Path], Ty::Number),
    ("coalesce", Func::Coalesce, &[], Ty::Any),
    ("labels", Func::Labels, &[Ty::Node], Ty::List),
    ("nodes", Func::Nodes, &[Ty::Path], Ty::List),
    ("relationships", Func::Relationships, &[Ty::Path], Ty::List),
    ("toInteger", Func::ToInteger, &[Ty::Text, Ty::Number], Ty::Number),
    ("toFloat", Func::ToFloat, &[Ty::Text, Ty::Number], Ty::Number),
    ("toString", Func::ToText, &[Ty::Text, Ty::Number, Ty::Bool], Ty::Text),
    ("startNode", Func::StartNode, &[Ty::Node], Ty::Node),
    ("endNode", Func::EndNode, &[Ty::Node], Ty::Node),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fold {
    Count,
    Collect,
    Min,
    Max,
    Sum,
    Avg,
}

const FOLDS: [(&str, Fold); 6] =
    [("count", Fold::Count), ("collect", Fold::Collect), ("min", Fold::Min), ("max", Fold::Max), ("sum", Fold::Sum), ("avg", Fold::Avg)];

/// An expression over a row of values.
#[derive(Debug, Clone)]
pub enum Ex {
    Const(Value<'static>),
    Slot(usize),
    Field(Box<Ex>, Field),
    UserProperty(Box<Ex>, Box<Ex>, bool),
    HasKind(Box<Ex>, Kinds),
    List(Vec<Ex>),
    Index(Box<Ex>, Box<Ex>),
    And(Vec<Ex>),
    Or(Vec<Ex>),
    Xor(Box<Ex>, Box<Ex>),
    Not(Box<Ex>),
    Compare(CompareOp, Box<Ex>, Box<Ex>),
    IsNull(Box<Ex>, bool),
    In(Box<Ex>, Box<Ex>),
    /// `In` a list of texts written in the query: looked up instead of compared one by one, because
    /// such a list can hold thousands of ids. The value is the list again.
    AmongTexts(Box<Ex>, Rc<HashSet<Text<'static>>>, Value<'static>),
    TextMatch(TextOp, Box<Ex>, Box<Ex>),
    /// The number says how many steps 32 bytes of text cost.
    Regex(Box<Ex>, Regex, usize),
    Math(MathOp, Box<Ex>, Box<Ex>),
    Negate(Box<Ex>),
    Call(Func, Vec<Ex>),
    Exists(Rc<MatchPlan>),
}

impl Ex {
    /// The places in the row it reads.
    fn slots(&self, out: &mut BTreeSet<usize>) {
        match self {
            Ex::Const(_) => {}
            Ex::Slot(s) => drop(out.insert(*s)),
            Ex::Field(a, _) | Ex::HasKind(a, _) | Ex::Not(a) | Ex::IsNull(a, _) | Ex::Regex(a, ..) | Ex::Negate(a) | Ex::AmongTexts(a, ..) => a.slots(out),
            Ex::UserProperty(a, b, _) | Ex::Index(a, b) | Ex::Xor(a, b) | Ex::Compare(_, a, b) | Ex::In(a, b) | Ex::TextMatch(_, a, b) | Ex::Math(_, a, b) => {
                a.slots(out);
                b.slots(out);
            }
            Ex::List(v) | Ex::And(v) | Ex::Or(v) | Ex::Call(_, v) => v.iter().for_each(|e| e.slots(out)),
            Ex::Exists(plan) => out.extend(plan.reads.iter()),
        }
    }

    fn has_exists(&self) -> bool {
        match self {
            Ex::Exists(_) => true,
            Ex::Not(a) => a.has_exists(),
            Ex::And(v) | Ex::Or(v) => v.iter().any(Ex::has_exists),
            _ => false,
        }
    }
}

/// A node variable (or an unnamed node) of a `MATCH`, with what all places that name it ask for.
#[derive(Debug)]
pub struct NodeVar {
    pub slot: usize,
    pub kinds: Kinds,
    pub properties: Vec<(Field, Ex)>,
}

#[derive(Debug)]
pub struct StepVar {
    pub slot: usize,
    /// Indexes into [`MatchPlan::nodes`].
    pub left: usize,
    pub right: usize,
    /// The relationship is also written as a node, as `r` in `(a)-[r]->(b), (r)--(c)`.
    pub node: Option<usize>,
    pub kinds: Kinds,
    pub properties: Vec<(Field, Ex)>,
    pub direction: Direction,
    pub repeat: Option<Repeat>,
    pub search: Search,
    /// The list of relationships is needed later (it has a name or is part of a named path).
    pub keep: bool,
    /// Unique in the query.
    pub number: usize,
}

#[derive(Debug)]
pub struct PathVar {
    pub slot: Option<usize>,
    pub first: usize,
    pub steps: std::ops::Range<usize>,
}

#[derive(Debug)]
pub enum OpKind {
    /// Bound before this `MATCH`: check it.
    Bound(usize),
    /// Nodes with an id, or with one of a list of ids.
    ByIds(usize, Ex),
    Scan(usize),
    /// Go over relationships of the step's types, or take the one that is bound, and look at its
    /// ends. The flags: relationship, left and right node are bound.
    Relationships {
        step: usize,
        bound: [bool; 3],
    },
    /// Go along a step from one end, to a node that may be bound.
    Step {
        step: usize,
        from_left: bool,
        other_bound: bool,
    },
    /// All of a named path is bound: make it.
    Path(usize),
}

#[derive(Debug)]
pub struct Op {
    pub kind: OpKind,
    /// What can be checked once it is done.
    pub filters: Vec<Ex>,
}

#[derive(Debug)]
pub struct MatchPlan {
    pub optional: bool,
    pub nodes: Vec<NodeVar>,
    pub steps: Vec<StepVar>,
    pub paths: Vec<PathVar>,
    /// Conditions on what was bound before.
    pub before: Vec<Ex>,
    pub ops: Vec<Op>,
    /// The steps do not run in the order as written, and the order of the rows matters.
    pub sorted: bool,
    /// Places in the row this `MATCH` fills.
    pub fills: Vec<usize>,
    /// Places it reads that were filled before.
    reads: BTreeSet<usize>,
    /// Length of the row.
    pub width: usize,
    pub span: Span,
}

#[derive(Debug)]
pub struct Aggregate {
    pub fold: Fold,
    pub distinct: bool,
    /// `None`: `count(*)`.
    pub of: Option<Ex>,
}

#[derive(Debug)]
pub struct Grouping {
    pub keys: Vec<Ex>,
    pub folds: Vec<Aggregate>,
}

#[derive(Debug)]
pub struct Projection {
    /// With `grouping` over the row of keys and aggregates, else over the row before.
    pub items: Vec<Ex>,
    pub grouping: Option<Grouping>,
    pub distinct: bool,
    /// `true` = descending.
    pub order: Vec<(Ex, bool)>,
    /// `ORDER BY` sees the row before, with the items from here on; `None` = only the items.
    pub order_after: Option<usize>,
    pub skip: u64,
    pub limit: Option<u64>,
    pub filter: Option<Ex>,
    pub span: Span,
}

#[derive(Debug)]
pub enum Stage {
    Match(MatchPlan),
    Project(Projection),
}

#[derive(Debug)]
pub struct Plan {
    pub stages: Vec<Stage>,
    pub columns: Vec<String>,
}

pub fn plan(query: &ast::Query, graph: &Graph) -> Res<Plan> {
    let mut c = Planner { graph, scope: Scope::default(), known: Vec::new(), grouped: None, in_fold: false, steps: 0 };
    let mut stages = Vec::new();
    let mut columns = Vec::new();
    for clause in &query.clauses {
        match clause {
            Clause::Match(m) => stages.push(Stage::Match(c.pattern(m, true)?)),
            Clause::With(p) => stages.push(Stage::Project(c.projection(p)?)),
            Clause::Return(p) => {
                stages.push(Stage::Project(c.projection(p)?));
                columns = c.scope.vars.iter().map(|v| v.name.clone()).collect();
            }
        }
    }
    // One row that counts, or finds the smallest or largest: the order of what goes in is nothing.
    let mut order_matters = true;
    for stage in stages.iter_mut().rev() {
        match stage {
            Stage::Match(m) => m.sorted &= order_matters,
            Stage::Project(p) => match &p.grouping {
                Some(g) => order_matters = !g.keys.is_empty() || !g.folds.iter().all(|f| matches!(f.fold, Fold::Count | Fold::Min | Fold::Max)),
                None => order_matters |= p.skip > 0 || p.limit.is_some() || p.distinct,
            },
        }
    }
    Ok(Plan { stages, columns })
}

#[derive(Debug, Clone)]
struct Var {
    name: String,
    slot: usize,
    ty: Ty,
}

/// The variables that can be named here, and how many places of the row are taken.
#[derive(Debug, Clone, Default)]
struct Scope {
    vars: Vec<Var>,
    width: usize,
}

impl Scope {
    fn find(&self, name: &str) -> Option<&Var> {
        self.vars.iter().find(|v| v.name == name)
    }

    fn take(&mut self) -> usize {
        self.width += 1;
        self.width - 1
    }

    fn declare(&mut self, name: &str, ty: Ty) -> usize {
        let slot = self.take();
        self.vars.push(Var { name: name.to_string(), slot, ty });
        slot
    }
}

/// While the items of a projection with aggregates are compiled.
struct Grouped {
    /// What the aggregates see.
    inner: Scope,
    keys: usize,
    folds: Vec<Aggregate>,
}

struct Planner<'q, 'g, 'a> {
    graph: &'g Graph<'a>,
    scope: Scope,
    /// Expressions that are already in the row: grouping keys, items for `ORDER BY`.
    known: Vec<(&'q Expr, usize, Ty)>,
    grouped: Option<Grouped>,
    in_fold: bool,
    steps: usize,
}

fn fold_named(name: &str) -> Option<Fold> {
    FOLDS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, f)| *f)
}

fn has_fold(e: &Expr) -> bool {
    matches!(&e.kind, ExprKind::Call { name, .. } if fold_named(&name.text).is_some()) || e.children().into_iter().any(has_fold)
}

fn type_fault(span: Span, message: String) -> Fault {
    Fault::at(Code::Type, span, message)
}

impl<'q> Planner<'q, '_, '_> {
    // ── expressions ──

    fn condition(&mut self, e: &'q Expr) -> Res<Ex> {
        let (ex, ty) = self.expr(e)?;
        if !ty.may_be(&[Ty::Bool]) {
            return Err(type_fault(e.span, format!("A condition has to be true or false, this is {}.", ty.describe())));
        }
        Ok(ex)
    }

    fn boxed(&mut self, e: &'q Expr) -> Res<(Box<Ex>, Ty)> {
        self.expr(e).map(|(ex, ty)| (Box::new(ex), ty))
    }

    fn of_type(&mut self, e: &'q Expr, wanted: &[Ty], what: &str) -> Res<Box<Ex>> {
        let (ex, ty) = self.boxed(e)?;
        if !ty.may_be(wanted) {
            let list: Vec<&str> = wanted.iter().map(|t| t.describe()).collect();
            return Err(type_fault(e.span, format!("{what} needs {}, this is {}.", list.join(" or "), ty.describe())));
        }
        Ok(ex)
    }

    fn list(&mut self, v: &'q [Expr]) -> Res<Vec<(Ex, Ty)>> {
        v.iter().map(|e| self.expr(e)).collect()
    }

    /// Values of different types are never equal or in an order; property values are texts, so this
    /// is a common mistake, and the result would just be empty.
    fn comparable(&self, a: Ty, b: Ty, ordered: bool, span: Span) -> Res<()> {
        let open = |t| matches!(t, Ty::Any | Ty::Null);
        if ordered {
            if let Some(t) = [a, b].into_iter().find(|t| !t.may_be(&[Ty::Bool, Ty::Number, Ty::Text])) {
                return Err(type_fault(span, format!("Only numbers, texts and booleans can be compared with <, <=, > and >=, not {}.", t.describe())));
            }
        }
        if a == b || open(a) || open(b) {
            return Ok(());
        }
        let hint = if matches!((a, b), (Ty::Text, Ty::Number) | (Ty::Number, Ty::Text)) {
            " Property values are texts: use toInteger(…) or toFloat(…)."
        } else {
            ""
        };
        Err(type_fault(span, format!("This compares {} with {}, which is never true.{hint}", a.describe(), b.describe())))
    }

    fn unknown_variable(&self, name: &str, span: Span) -> Fault {
        let message = if self.grouped.is_some() && !self.in_fold {
            format!("“{name}” is not one value here: beside count, collect and the like, only what is an item of its own can be used. Add {name} as an item.")
        } else {
            format!("There is no variable “{name}” here.")
        };
        Fault::at(Code::UnknownName, span, message).suggest(name, self.scope.vars.iter().map(|v| v.name.as_str()))
    }

    fn field(&self, name: &Name) -> Res<Field> {
        if let Some((_, f)) = FIELDS.iter().find(|(n, _)| *n == name.text) {
            return Ok(*f);
        }
        let message = format!("There is no property “{}”. A user property is written as n.prop[\"{}\"].", name.text, name.text);
        Err(Fault::at(Code::UnknownName, name.span, message).suggest(&name.text, FIELDS.iter().map(|(n, _)| *n)))
    }

    fn expr(&mut self, e: &'q Expr) -> Res<(Ex, Ty)> {
        if let Some((_, slot, ty)) = self.known.iter().find(|(known, ..)| known.same(e)) {
            return Ok((Ex::Slot(*slot), *ty));
        }
        let constant = |v| Ex::Const(v);
        Ok(match &e.kind {
            ExprKind::Null => (constant(Value::Null), Ty::Null),
            ExprKind::Bool(b) => (constant(Value::Bool(*b)), Ty::Bool),
            ExprKind::Int(n) => (constant(Value::Int(*n)), Ty::Number),
            ExprKind::Float(n) => (constant(Value::float(*n)), Ty::Number),
            ExprKind::Text(t) => (constant(Value::made(t.as_str())), Ty::Text),
            ExprKind::Variable(name) => match self.scope.find(name) {
                Some(v) => (Ex::Slot(v.slot), v.ty),
                None => return Err(self.unknown_variable(name, e.span)),
            },
            ExprKind::Property(of, name) => {
                let field = self.field(name)?;
                let of = self.of_type(of, &[Ty::Node], "A property")?;
                (Ex::Field(of, field), Ty::Text)
            }
            ExprKind::UserProperty(of, key, all) => {
                let of = self.of_type(of, &[Ty::Node], "A property")?;
                let key = self.of_type(key, &[Ty::Text], "The key of a property")?;
                (Ex::UserProperty(of, key, *all), if *all { Ty::List } else { Ty::Text })
            }
            ExprKind::HasLabel(of, labels) => {
                let of = self.of_type(of, &[Ty::Node], "A label")?;
                // For a relationship variable also its short type names and IN_VIEW make sense.
                let kinds = if labels.iter().any(|l| l.text == IN_VIEW) { relationship_kinds(labels)? } else { node_kinds(labels)? };
                (Ex::HasKind(of, kinds), Ty::Bool)
            }
            ExprKind::List(v) => {
                let items: Vec<Ex> = self.list(v)?.into_iter().map(|(ex, _)| ex).collect();
                // A list of plain values (often ids) is made once.
                let fixed: Option<Vec<Value>> = items.iter().map(|i| if let Ex::Const(v) = i { Some(v.clone()) } else { None }).collect();
                (fixed.map_or(Ex::List(items), |v| Ex::Const(Value::list(v))), Ty::List)
            }
            ExprKind::Index(list, index) => {
                let list = self.of_type(list, &[Ty::List], "An index in brackets")?;
                let index = self.of_type(index, &[Ty::Number], "An index in brackets")?;
                (Ex::Index(list, index), Ty::Any)
            }
            ExprKind::And(v) => (Ex::And(v.iter().map(|e| self.condition(e)).collect::<Res<_>>()?), Ty::Bool),
            ExprKind::Or(v) => (Ex::Or(v.iter().map(|e| self.condition(e)).collect::<Res<_>>()?), Ty::Bool),
            ExprKind::Xor(a, b) => (Ex::Xor(Box::new(self.condition(a)?), Box::new(self.condition(b)?)), Ty::Bool),
            ExprKind::Not(a) => (Ex::Not(Box::new(self.condition(a)?)), Ty::Bool),
            ExprKind::Compare(op, a, b) => {
                let ((a, x), (b, y)) = (self.boxed(a)?, self.boxed(b)?);
                self.comparable(x, y, !matches!(op, CompareOp::Eq | CompareOp::Ne), e.span)?;
                (Ex::Compare(*op, a, b), Ty::Bool)
            }
            ExprKind::IsNull(a, not) => (Ex::IsNull(self.boxed(a)?.0, *not), Ty::Bool),
            ExprKind::In(a, list) => {
                let (a, ty) = self.boxed(a)?;
                if let ExprKind::List(items) = &list.kind {
                    for (item, (_, item_ty)) in items.iter().zip(self.list(items)?) {
                        self.comparable(ty, item_ty, false, item.span)?;
                    }
                }
                let list = self.of_type(list, &[Ty::List], "IN")?;
                let texts = match &*list {
                    Ex::Const(Value::List(l)) => l.items.iter().map(|v| if let Value::Text(t) = v { Some(t.clone()) } else { None }).collect(),
                    _ => None,
                };
                let ex = match (texts, *list) {
                    (Some(texts), Ex::Const(list)) if !HashSet::is_empty(&texts) => Ex::AmongTexts(a, Rc::new(texts), list),
                    (_, list) => Ex::In(a, Box::new(list)),
                };
                (ex, Ty::Bool)
            }
            ExprKind::TextMatch(op, a, b) => {
                let name = match op {
                    TextOp::StartsWith => "STARTS WITH",
                    TextOp::EndsWith => "ENDS WITH",
                    TextOp::Contains => "CONTAINS",
                };
                (Ex::TextMatch(*op, self.of_type(a, &[Ty::Text], name)?, self.of_type(b, &[Ty::Text], name)?), Ty::Bool)
            }
            ExprKind::Regex(a, pattern) => {
                let a = self.of_type(a, &[Ty::Text], "=~")?;
                let ExprKind::Text(text) = &pattern.kind else {
                    return Err(Fault::at(Code::Unsupported, pattern.span, "The regular expression after =~ has to be a text in quotes."));
                };
                let (regex, cost) = regex(text, pattern.span)?;
                (Ex::Regex(a, regex, cost), Ty::Bool)
            }
            ExprKind::Math(op, a, b) => {
                let ((a, x), (b, y)) = (self.boxed(a)?, self.boxed(b)?);
                (Ex::Math(*op, a, b), math_type(*op, x, y, e.span)?)
            }
            ExprKind::Negate(a) => match *self.of_type(a, &[Ty::Number], "“-”")? {
                Ex::Const(Value::Int(n)) => (constant(n.checked_neg().map_or(Value::Null, Value::Int)), Ty::Number),
                Ex::Const(Value::Float(n)) => (constant(Value::Float(-n)), Ty::Number),
                a => (Ex::Negate(Box::new(a)), Ty::Number),
            },
            ExprKind::Call { name, distinct, star, args } => return self.call(e, name, *distinct, *star, args),
            ExprKind::Exists(inner, may_name) => {
                if self.grouped.is_some() && !self.in_fold {
                    return Err(Fault::at(Code::Unsupported, e.span, "A pattern beside count, collect and the like is not supported."));
                }
                let vars = self.scope.vars.len();
                let mut plan = self.pattern(inner, *may_name)?;
                plan.sorted = false;
                self.scope.vars.truncate(vars);
                (Ex::Exists(Rc::new(plan)), Ty::Bool)
            }
        })
    }

    fn call(&mut self, e: &'q Expr, name: &Name, distinct: bool, star: bool, args: &'q [Expr]) -> Res<(Ex, Ty)> {
        if let Some(fold) = fold_named(&name.text) {
            return self.fold(e, name, fold, distinct, star, args);
        }
        if distinct || star {
            return Err(Fault::at(Code::Syntax, e.span, "Only count, collect and the like take DISTINCT, and only count takes *."));
        }
        let count = |n: usize| {
            if args.len() == n {
                return Ok(());
            }
            Err(Fault::at(Code::Syntax, e.span, format!("{} takes {n} value{}, here are {}.", name.text, if n == 1 { "" } else { "s" }, args.len())))
        };
        // Both read a field.
        for (function, field) in [("type", Field::Type), ("id", Field::Id)] {
            if name.text.eq_ignore_ascii_case(function) {
                count(1)?;
                return Ok((Ex::Field(self.of_type(&args[0], &[Ty::Node], function)?, field), Ty::Text));
            }
        }
        let Some((_, func, takes, gives)) = FUNCTIONS.iter().find(|(n, ..)| n.eq_ignore_ascii_case(&name.text)) else {
            if ["shortestPath", "allShortestPaths"].iter().any(|n| n.eq_ignore_ascii_case(&name.text)) {
                return Err(Fault::at(Code::Unsupported, e.span, "A shortest path is found by MATCH: MATCH p = shortestPath((a)-[*]-(b))."));
            }
            let known = FUNCTIONS.iter().map(|f| f.0).chain(FOLDS.iter().map(|f| f.0)).chain(["type", "id"]);
            return Err(Fault::at(Code::UnknownName, name.span, format!("There is no function “{}”.", name.text)).suggest(&name.text, known));
        };
        if *func == Func::Coalesce {
            if args.is_empty() {
                count(1)?;
            }
            let args = self.list(args)?;
            let mut types = args.iter().map(|(_, ty)| *ty).filter(|ty| *ty != Ty::Null);
            let first = types.next().unwrap_or(Ty::Null);
            let ty = if types.all(|ty| ty == first) { first } else { Ty::Any };
            return Ok((Ex::Call(*func, args.into_iter().map(|(ex, _)| ex).collect()), ty));
        }
        count(1)?;
        Ok((Ex::Call(*func, vec![*self.of_type(&args[0], takes, &name.text)?]), *gives))
    }

    fn fold(&mut self, e: &'q Expr, name: &Name, fold: Fold, distinct: bool, star: bool, args: &'q [Expr]) -> Res<(Ex, Ty)> {
        let Some(grouped) = self.grouped.as_mut().filter(|_| !self.in_fold) else {
            let message = if self.in_fold {
                format!("{} cannot stand inside another function of its kind. Use WITH for the inner one.", name.text)
            } else {
                format!("{} can only be used for the items of RETURN and WITH. To sort by it, make it an item; to filter by it, use WITH … WHERE.", name.text)
            };
            return Err(Fault::at(Code::Syntax, e.span, message));
        };
        if star && (fold != Fold::Count || distinct) || args.len() != usize::from(!star) {
            return Err(Fault::at(Code::Syntax, e.span, format!("{} takes one value{}.", name.text, if fold == Fold::Count { ", or *" } else { "" })));
        }
        let mut of = None;
        let mut ty = Ty::Any;
        if let Some(arg) = args.first() {
            std::mem::swap(&mut self.scope, &mut grouped.inner);
            let known = std::mem::take(&mut self.known);
            self.in_fold = true;
            let (ex, arg_ty) = self.expr(arg)?;
            if matches!(fold, Fold::Sum | Fold::Avg) && !arg_ty.may_be(&[Ty::Number]) {
                let message = format!("{} needs numbers, this is {}. Property values are texts: use toFloat(…).", name.text, arg_ty.describe());
                return Err(type_fault(arg.span, message));
            }
            (of, ty) = (Some(ex), arg_ty);
            self.in_fold = false;
            self.known = known;
        }
        let Some(grouped) = self.grouped.as_mut() else { unreachable!("set above") };
        if of.is_some() {
            std::mem::swap(&mut self.scope, &mut grouped.inner);
        }
        grouped.folds.push(Aggregate { fold, distinct, of });
        let slot = grouped.keys + grouped.folds.len() - 1;
        let ty = match fold {
            Fold::Count | Fold::Sum | Fold::Avg => Ty::Number,
            Fold::Collect => Ty::List,
            Fold::Min | Fold::Max => ty,
        };
        Ok((Ex::Slot(slot), ty))
    }

    // ── WITH and RETURN ──

    fn projection(&mut self, p: &'q ast::Projection) -> Res<Projection> {
        let mut names: Vec<(String, Span)> = Vec::new();
        let star: Vec<Var> = if p.all { self.scope.vars.clone() } else { Vec::new() };
        if p.all && star.is_empty() {
            return Err(Fault::at(Code::Syntax, p.span, "There are no variables that * could stand for."));
        }
        names.extend(star.iter().map(|v| (v.name.clone(), p.span)));
        for item in &p.items {
            let (name, span) = match (&item.alias, &item.expr.kind) {
                (Some(alias), _) => (alias.text.clone(), alias.span),
                (None, ExprKind::Variable(name)) => (name.clone(), item.expr.span),
                (None, _) => (item.text.clone(), item.expr.span),
            };
            if names.iter().any(|(n, _)| *n == name) {
                return Err(Fault::at(Code::Syntax, span, format!("Two columns are named “{name}”. Give one another name with AS.")));
            }
            names.push((name, span));
        }

        // Items without an aggregate are the grouping keys.
        let folded = p.items.iter().any(|i| has_fold(&i.expr));
        let mut keys: Vec<(Ex, Ty)> = star.iter().map(|v| (Ex::Slot(v.slot), v.ty)).collect();
        let mut key_of: Vec<Option<usize>> = (0..star.len()).map(Some).collect();
        for item in &p.items {
            let is_key = !has_fold(&item.expr);
            key_of.push(is_key.then_some(keys.len()));
            if is_key {
                keys.push(self.expr(&item.expr)?);
            }
        }
        let types: Vec<Ty>;
        let (items, grouping) = if folded {
            let visible = star.iter().enumerate().map(|(slot, v)| Var { slot, ..v.clone() }).collect();
            let inner = std::mem::replace(&mut self.scope, Scope { vars: visible, width: 0 });
            self.known = p.items.iter().zip(&key_of[star.len()..]).filter_map(|(i, key)| key.map(|k| (&i.expr, k, keys[k].1))).collect();
            self.grouped = Some(Grouped { inner, keys: keys.len(), folds: Vec::new() });
            let mut items: Vec<(Ex, Ty)> = (0..star.len()).map(|i| (Ex::Slot(i), keys[i].1)).collect();
            for item in &p.items {
                items.push(self.expr(&item.expr)?);
            }
            let Some(grouped) = self.grouped.take() else { unreachable!("set above") };
            self.scope = grouped.inner;
            self.known.clear();
            types = items.iter().map(|(_, ty)| *ty).collect();
            let keys = keys.into_iter().map(|(ex, _)| ex).collect();
            (items.into_iter().map(|(ex, _)| ex).collect::<Vec<_>>(), Some(Grouping { keys, folds: grouped.folds }))
        } else {
            types = keys.iter().map(|(_, ty)| *ty).collect();
            (keys.into_iter().map(|(ex, _)| ex).collect(), None)
        };

        // ORDER BY sees the items, and without grouping also what was there before.
        let order_after = (!folded && !p.distinct && !p.order.is_empty()).then_some(self.scope.width);
        let first = order_after.unwrap_or(0);
        let column = |(i, (name, _)): (usize, &(String, Span))| Var { name: name.clone(), slot: first + i, ty: types[i] };
        let mut vars: Vec<Var> = names.iter().enumerate().map(column).collect();
        if order_after.is_some() {
            vars.append(&mut self.scope.vars);
        }
        self.scope = Scope { vars, width: first + names.len() };
        self.known = p.items.iter().enumerate().map(|(i, item)| (&item.expr, first + star.len() + i, types[star.len() + i])).collect();
        let order = p.order.iter().map(|(e, descending)| Ok((self.expr(e)?.0, *descending))).collect::<Res<_>>()?;
        self.known.clear();

        self.scope = Scope::default();
        for ((name, _), ty) in names.iter().zip(&types) {
            self.scope.declare(name, *ty);
        }
        let filter = p.filter.as_ref().map(|e| self.condition(e)).transpose()?;
        Ok(Projection { items, grouping, distinct: p.distinct, order, order_after, skip: p.skip, limit: p.limit, filter, span: p.span })
    }

    // ── MATCH ──

    /// Fields and values of `{name: "X"}`. The values can only use what is bound before the `MATCH`,
    /// so that they do not depend on the order of the steps.
    fn map(&mut self, properties: &'q [(Name, Expr)]) -> Res<Vec<(Field, Ex)>> {
        let one = |(name, e): &'q (Name, Expr)| {
            let field = self.field(name)?;
            let (ex, ty) = self.expr(e)?;
            self.comparable(Ty::Text, ty, false, e.span)?;
            Ok((field, ex))
        };
        properties.iter().map(one).collect()
    }

    fn node_variable(&mut self, name: Option<&Name>, may_name: bool) -> Res<usize> {
        let Some(name) = name else { return Ok(self.scope.take()) };
        if let Some(v) = self.scope.find(&name.text) {
            if !v.ty.may_be(&[Ty::Node]) {
                return Err(type_fault(name.span, format!("“{}” is {}, not a node.", name.text, v.ty.describe())));
            }
            return Ok(v.slot);
        }
        if !may_name {
            return Err(self.unknown_variable(&name.text, name.span));
        }
        Ok(self.scope.declare(&name.text, Ty::Node))
    }

    /// The node's place in the list; a second place that names the same variable adds what it asks for.
    fn node(&mut self, nodes: &mut Vec<NodeVar>, node: &'q ast::NodePattern, map: Vec<(Field, Ex)>, may_name: bool) -> Res<usize> {
        let kinds = node_kinds(&node.labels)?;
        let slot = self.node_variable(node.name.as_ref(), may_name)?;
        let at = nodes.iter().position(|n| n.slot == slot).unwrap_or_else(|| {
            nodes.push(NodeVar { slot, kinds: Kinds::NODES, properties: Vec::new() });
            nodes.len() - 1
        });
        nodes[at].kinds = nodes[at].kinds.and(kinds);
        nodes[at].properties.extend(map);
        Ok(at)
    }

    fn pattern(&mut self, m: &'q ast::Match, may_name: bool) -> Res<MatchPlan> {
        let first_new = self.scope.width;
        let mut maps = VecDeque::new();
        for path in &m.paths {
            maps.push_back(self.map(&path.nodes[0].properties)?);
            for (step, node) in path.steps.iter().zip(&path.nodes[1..]) {
                maps.push_back(self.map(&step.properties)?);
                maps.push_back(self.map(&node.properties)?);
            }
        }
        let mut map = || maps.pop_front().unwrap_or_default();
        let (mut nodes, mut steps, mut paths): (Vec<NodeVar>, Vec<StepVar>, Vec<PathVar>) = Default::default();
        for path in &m.paths {
            let first_step = steps.len();
            let first = self.node(&mut nodes, &path.nodes[0], map(), may_name)?;
            let mut left = first;
            for (step, node) in path.steps.iter().zip(&path.nodes[1..]) {
                let slot = self.step_variable(step, path.search, may_name, &steps)?;
                let properties = map();
                let right = self.node(&mut nodes, node, map(), may_name)?;
                self.steps += 1;
                // A shortest path without a length is one relationship long.
                let single = (path.search != Search::All).then_some(Repeat { min: 1, max: Some(1) });
                steps.push(StepVar {
                    slot,
                    left,
                    right,
                    node: None,
                    kinds: relationship_kinds(&step.types)?,
                    properties,
                    direction: step.direction,
                    repeat: step.repeat.or(single),
                    search: path.search,
                    keep: step.name.is_some() || path.name.is_some(),
                    number: self.steps,
                });
                left = right;
            }
            paths.push(PathVar { slot: None, first, steps: first_step..steps.len() });
        }
        for (path, var) in m.paths.iter().zip(&mut paths) {
            let Some(name) = &path.name else { continue };
            if self.scope.find(&name.text).is_some() {
                return Err(Fault::at(Code::Syntax, name.span, format!("The name “{}” is already used.", name.text)));
            }
            var.slot = Some(self.scope.declare(&name.text, Ty::Path));
        }
        for step in &mut steps {
            step.node = if step.repeat.is_none() { nodes.iter().position(|n| n.slot == step.slot) } else { None };
        }
        let mut conditions = match &m.filter {
            None => Vec::new(),
            Some(e) => match self.condition(e)? {
                Ex::And(v) => v,
                one => vec![one],
            },
        };
        conditions.sort_by_key(Ex::has_exists); // cheap ones first
        let fills = nodes.iter().map(|n| n.slot).chain(steps.iter().map(|s| s.slot)).chain(paths.iter().filter_map(|p| p.slot));
        let mut reads = BTreeSet::new();
        nodes.iter().flat_map(|n| &n.properties).chain(steps.iter().flat_map(|s| &s.properties)).for_each(|(_, ex)| ex.slots(&mut reads));
        conditions.iter().for_each(|ex| ex.slots(&mut reads));
        reads.extend(nodes.iter().map(|n| n.slot).chain(steps.iter().map(|s| s.slot)));
        reads.retain(|s| *s < first_new);
        let mut plan = MatchPlan {
            optional: m.optional,
            before: Vec::new(),
            ops: Vec::new(),
            sorted: false,
            fills: fills.filter(|s| *s >= first_new).collect(),
            reads,
            width: 0,
            span: m.span,
            nodes,
            steps,
            paths,
        };
        self.order_steps(&mut plan, conditions, first_new);
        plan.width = self.scope.width;
        Ok(plan)
    }

    fn step_variable(&mut self, step: &'q ast::StepPattern, search: Search, may_name: bool, steps: &[StepVar]) -> Res<usize> {
        let Some(name) = &step.name else { return Ok(self.scope.take()) };
        let several = step.repeat.is_some() || search != Search::All;
        let Some(v) = self.scope.find(&name.text) else {
            if !may_name {
                return Err(self.unknown_variable(&name.text, name.span));
            }
            return Ok(self.scope.declare(&name.text, if several { Ty::List } else { Ty::Node }));
        };
        if several || steps.iter().any(|s| s.slot == v.slot) {
            return Err(Fault::at(Code::Syntax, name.span, format!("The relationship variable “{}” is already used.", name.text)));
        }
        if !v.ty.may_be(&[Ty::Node]) {
            return Err(type_fault(name.span, format!("“{}” is {}, not a relationship.", name.text, v.ty.describe())));
        }
        Ok(v.slot)
    }

    /// About how many candidates a node has, and the ids it is limited to.
    fn candidates(&self, node: &NodeVar, conditions: &[Condition], first_new: usize) -> (usize, Option<Ex>) {
        let is_node = |e: &Ex| matches!(e, Ex::Slot(s) if *s == node.slot);
        let known = |e: &Ex| {
            let mut slots = BTreeSet::new();
            e.slots(&mut slots);
            slots.range(first_new..).next().is_none()
        };
        let mut equal = !node.properties.is_empty();
        let mut limited = false;
        let mut ids = node.properties.iter().find(|(f, _)| *f == Field::Id).map(|(_, ex)| ex.clone());
        for (needs, c) in conditions {
            let (field, value) = match c {
                Ex::Compare(CompareOp::Eq, a, b) if known(b) => (a, (**b).clone()),
                Ex::Compare(CompareOp::Eq, a, b) if known(a) => (b, (**a).clone()),
                Ex::In(a, b) if known(b) => (a, (**b).clone()),
                Ex::AmongTexts(a, _, list) => (a, Ex::Const(list.clone())),
                _ => {
                    limited |= needs.iter().eq([&node.slot]);
                    continue;
                }
            };
            match &**field {
                Ex::Field(of, Field::Id) if is_node(of) => ids = ids.or(Some(value)),
                Ex::Field(of, _) | Ex::UserProperty(of, ..) if is_node(of) => equal = true,
                _ => {}
            }
        }
        if ids.is_some() {
            return (1, ids);
        }
        let views = if node.kinds.has(Kinds::VIEWS) { 100 } else { 0 };
        let all = self.graph.count(node.kinds) + views;
        let count = if equal {
            all / 100 + 1
        } else if limited {
            all / 2 + 1
        } else {
            all
        };
        (count, None)
    }

    /// See the module documentation.
    fn order_steps(&self, plan: &mut MatchPlan, conditions: Vec<Ex>, first_new: usize) {
        let needs = |c: Ex| {
            let mut slots = BTreeSet::new();
            c.slots(&mut slots);
            slots.retain(|s| *s >= first_new);
            (slots, c)
        };
        let mut conditions: Vec<Condition> = conditions.into_iter().map(needs).collect();
        let mut candidates: Vec<(usize, Option<Ex>)> = plan.nodes.iter().map(|n| self.candidates(n, &conditions, first_new)).collect();
        // Takes the conditions that can be checked now.
        let mut ready = |bound: &BTreeSet<usize>| -> Vec<Ex> {
            let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut conditions).into_iter().partition(|(needs, _)| needs.is_subset(bound));
            conditions = later;
            now.into_iter().map(|(_, c)| c).collect()
        };
        let mut bound = BTreeSet::new();
        plan.before = ready(&bound);
        for (i, node) in plan.nodes.iter().enumerate().filter(|(_, n)| n.slot < first_new) {
            bound.insert(node.slot);
            plan.ops.push(Op { kind: OpKind::Bound(i), filters: Vec::new() });
        }
        bound.extend(plan.steps.iter().map(|s| s.slot).filter(|s| *s < first_new));
        let mut done = vec![false; plan.steps.len()];
        let mut made = vec![false; plan.paths.len()];
        // Where each choice stands in the pattern as written, to see if they are made in that order.
        let mut written: Vec<Option<(usize, usize)>> = Vec::new();
        loop {
            for (i, path) in plan.paths.iter().enumerate() {
                let complete = path.steps.clone().all(|s| done[s]) && bound.contains(&plan.nodes[path.first].slot);
                if let (Some(slot), false, true) = (path.slot, made[i], complete) {
                    made[i] = true;
                    bound.insert(slot);
                    plan.ops.push(Op { kind: OpKind::Path(i), filters: ready(&bound) });
                }
            }
            let has = |n: usize| bound.contains(&plan.nodes[n].slot);
            let next = (0..plan.steps.len()).filter(|s| !done[*s]).filter_map(|i| {
                let s = &plan.steps[i];
                let (left, right) = (has(s.left), has(s.right));
                let class = match (s.search, s.repeat) {
                    (Search::All, None) if bound.contains(&s.slot) || (left && right) => 0,
                    _ if !left && !right => return None,
                    (Search::All, None) => 1,
                    (Search::All, _) => 3 - usize::from(left && right),
                    _ => 4,
                };
                Some((class, i))
            });
            let (kind, place) = if let Some((_, i)) = next.min() {
                let s = &plan.steps[i];
                done[i] = true;
                if s.repeat.is_none() && bound.contains(&s.slot) {
                    (take_edge(plan, i, &mut bound), None)
                } else {
                    let from_left = has(s.left);
                    bound.insert(s.slot);
                    let other_bound = !bound.insert(plan.nodes[if from_left { s.right } else { s.left }].slot);
                    // A search finds the ends by distance, and all paths to an end from there.
                    let as_written = from_left && (s.search == Search::All || (s.search == Search::AnyShortest && other_bound));
                    let path = plan.paths.iter().position(|p| p.steps.contains(&i)).unwrap_or(0);
                    (OpKind::Step { step: i, from_left, other_bound }, as_written.then_some((path, 1 + i)))
                }
            } else {
                let mut open = (0..plan.nodes.len()).filter(|n| !has(*n));
                let Some(first) = open.next() else { break };
                let best = open.fold(first, |best, n| if candidates[n].0 < candidates[best].0 { n } else { best });
                let scannable = |s: &StepVar| s.search == Search::All && s.repeat.is_none() && !s.kinds.has(Kinds::IN_VIEW);
                let edges = plan.steps.iter().enumerate().filter(|(i, s)| !done[*i] && scannable(s));
                let edge = edges.map(|(i, s)| (self.graph.count(s.kinds), i)).min().filter(|(n, _)| *n < candidates[best].0);
                let better = |n: usize| candidates[first].0 / WRITTEN_FIRST > n;
                match edge {
                    Some((n, step)) if better(n) => {
                        done[step] = true;
                        (take_edge(plan, step, &mut bound), None)
                    }
                    _ => {
                        let node = if better(candidates[best].0) { best } else { first };
                        bound.insert(plan.nodes[node].slot);
                        let kind = candidates[node].1.take().map_or(OpKind::Scan(node), |ids| OpKind::ByIds(node, ids));
                        (kind, plan.paths.iter().position(|p| p.first == node).map(|p| (p, 0)))
                    }
                }
            };
            written.push(place);
            plan.ops.push(Op { kind, filters: ready(&bound) });
        }
        plan.sorted = written.contains(&None) || !written.windows(2).all(|w| w[0] < w[1]);
    }
}

/// A part of `WHERE` with the places it needs from this `MATCH`.
type Condition = (BTreeSet<usize>, Ex);

/// The relationship first, then its ends; each is bound already or becomes it.
fn take_edge(plan: &MatchPlan, step: usize, bound: &mut BTreeSet<usize>) -> OpKind {
    let s = &plan.steps[step];
    let slots = [s.slot, plan.nodes[s.left].slot, plan.nodes[s.right].slot];
    OpKind::Relationships { step, bound: slots.map(|slot| !bound.insert(slot)) }
}

fn math_type(op: MathOp, a: Ty, b: Ty, span: Span) -> Res<Ty> {
    if op == MathOp::Add {
        if a == Ty::Any || b == Ty::Any {
            return Ok(Ty::Any);
        }
        let joins = |t: Ty| t.may_be(&[Ty::Text, Ty::Number, Ty::Bool]);
        if (a == Ty::Text && joins(b)) || (b == Ty::Text && joins(a)) {
            return Ok(Ty::Text);
        }
        if (a == Ty::List || b == Ty::List) && a.may_be(&[Ty::List]) && b.may_be(&[Ty::List]) {
            return Ok(Ty::List);
        }
    }
    for t in [a, b] {
        if !t.may_be(&[Ty::Number]) {
            return Err(type_fault(
                span,
                format!("This calculates with {}. It works with numbers{}.", t.describe(), if op == MathOp::Add { ", texts and lists" } else { "" }),
            ));
        }
    }
    Ok(Ty::Number)
}

/// The expression has to match the whole text, as in Cypher. No look-around and no back references:
/// so a search takes a time that grows with the text only.
fn regex(text: &str, span: Span) -> Res<(Regex, usize)> {
    let config = Regex::config().nfa_size_limit(Some(1 << 20)).onepass_size_limit(Some(1 << 18)).hybrid_cache_capacity(1 << 20);
    let bad = |e| Fault::at(Code::Syntax, span, format!("This regular expression cannot be used: {}.", why(&e)));
    let build = |text: &str| Regex::builder().configure(config.clone()).build(text).map_err(bad);
    build(text)?; // first as written, for the message
    let whole = build(&format!("\\A(?:{text})\\z"))?;
    let cost = 1 + whole.memory_usage() / (1 << 16);
    Ok((whole, cost))
}

fn why(e: &regex_automata::meta::BuildError) -> String {
    if let Some(syntax) = e.syntax_error() {
        // The long form draws the place below the pattern; the last line says what is wrong.
        let text = syntax.to_string();
        return text.lines().last().unwrap_or_default().trim_start_matches("error: ").to_string();
    }
    "it is too large".into()
}
