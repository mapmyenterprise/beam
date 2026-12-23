//! Graph queries (backlog 23): a read-only subset of openCypher / ISO GQL that runs directly on the
//! model. The reference for users is `docs/query-language.md`; its examples run in
//! `tests/graph_query.rs`.
//!
//! ```text
//! MATCH (a:ApplicationComponent)-[:Serving|Flow]->{1,3}(b:BusinessLayer)
//! WHERE a.prop["Owner"] IS NULL
//! RETURN a, count(b) AS reached ORDER BY reached DESC
//! ```
//!
//! **The graph.** Elements, relationships and views are nodes; a relationship is a node *and* what a
//! step goes along, because ArchiMate relationships can end at relationships. `IN_VIEW` leads from a
//! concept to a view that shows it and is only followed when it is named.
//!
//! **Parts.** [`lexer`] and [`parser`] make the syntax tree ([`ast`]), [`plan`] resolves names and
//! types and chooses the order of steps, [`exec`] runs them over [`graph`], which asks the editor's
//! index ([`crate::index`]) and keeps what this query already asked. There is no copy of the model.
//!
//! **Order.** Without `ORDER BY` rows come as nested loops over the pattern would find them: by the
//! place in the model of the first node as written, then of the first relationship, and so on through
//! the pattern, then the next pattern after a comma, then the next `MATCH`. A repeated relationship
//! gives a path before the paths that go on from it. `ORDER BY` keeps this order among equal rows,
//! groups come in the order of their first row. How a query is run never shows in its result.
//!
//! **Limits.** A query can neither hang nor fill the memory: it has a budget of steps and one of
//! values it keeps ([`GraphQueryOptions`]), and fails with [`Code::Limit`] when one is used up,
//! because half a result could be a wrong one. Only the number of rows is cut, with
//! [`GraphQueryResult::truncated`]: the rows there are the first ones of the full result.

mod ast;
mod exec;
mod graph;
mod lexer;
mod names;
mod parser;
mod plan;
mod value;

use serde::{Deserialize, Serialize};

use crate::index::{with_index, Indexed};
use crate::model::Model;
use ast::Span;

pub use parser::{MAX_DEPTH, MAX_PARTS};

/// Longest query text, in bytes: enough for a list of some thousand ids.
pub const MAX_TEXT: usize = 256 * 1024;

/// How much a query may do. The defaults are for the browser, where it runs on the main thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GraphQueryOptions {
    /// Rows in the result; more are cut off, and the result says so.
    #[cfg_attr(feature = "ts", ts(as = "Option<usize>", optional))]
    pub max_rows: usize,
    /// Work: nodes and relationships looked at, conditions checked, rows passed on.
    #[cfg_attr(feature = "ts", ts(as = "Option<usize>", optional))]
    pub max_steps: usize,
    /// Values kept at one time, for sorting, grouping and the result.
    #[cfg_attr(feature = "ts", ts(as = "Option<usize>", optional))]
    pub max_values: usize,
}

impl Default for GraphQueryOptions {
    fn default() -> Self {
        GraphQueryOptions { max_rows: 10_000, max_steps: 10_000_000, max_values: 2_000_000 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GraphQueryResult {
    pub columns: Vec<String>,
    /// One cell per column.
    pub rows: Vec<Vec<GraphCell>>,
    /// There are more rows than `max_rows`; these are the first.
    pub truncated: bool,
    /// The work it took, to compare with `max_steps`.
    pub steps: usize,
}

/// One value of a result.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum GraphCell {
    /// No value.
    Null,
    Bool {
        value: bool,
    },
    Number {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        value: GraphNumber,
    },
    Text {
        value: String,
    },
    List {
        items: Vec<GraphCell>,
    },
    /// An element or a relationship.
    Concept {
        id: String,
        name: String,
        /// `BusinessActor`, `ServingRelationship`, …
        #[serde(rename = "type")]
        concept_type: String,
    },
    View {
        id: String,
        name: String,
    },
    /// An `IN_VIEW` step: the ids of the concept and the view.
    InView {
        concept: String,
        view: String,
    },
    /// `nodes` are concepts and views, one more than `relationships` (concepts and `in-view`), from
    /// the start of the path as written to its end.
    Path {
        nodes: Vec<GraphCell>,
        relationships: Vec<GraphCell>,
    },
}

/// A whole number, or one with a fraction. JavaScript has only one kind: whole numbers beyond 2^53
/// lose digits there.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(untagged)]
pub enum GraphNumber {
    Whole(i64),
    Fraction(f64),
}

/// What kind of mistake it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "GraphQueryErrorCode"))]
pub enum Code {
    /// The text is not a query.
    Syntax,
    /// Valid in openCypher or GQL, but not part of Beam's subset.
    Unsupported,
    /// `CREATE`, `SET`, `DELETE` and the like.
    ReadOnly,
    /// An unknown type, property, function or variable.
    UnknownName,
    /// A value of the wrong type, as far as the text shows it.
    Type,
    /// Too long, too deep, or it takes more than [`GraphQueryOptions`] allow.
    Limit,
}

/// Why a query did not run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GraphQueryError {
    pub code: Code,
    /// English, one or two sentences.
    pub message: String,
    /// Where in the query, in **UTF-16 code units** as JavaScript counts text. With the code
    /// `limit` this is the clause that was running.
    pub offset: usize,
    /// UTF-16 code units; 0 at the end of the query.
    pub length: usize,
    /// The nearest name there is, for a mistyped one.
    pub suggestion: Option<String>,
    /// `offset` and `length` in bytes, for Rust.
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub bytes: std::ops::Range<usize>,
}

impl std::fmt::Display for GraphQueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}", self.message)?;
        self.suggestion.as_ref().map_or(Ok(()), |s| write!(f, " Did you mean {s}?"))
    }
}

impl std::error::Error for GraphQueryError {}

/// An error on its way out: byte offsets, or no place yet.
#[derive(Debug)]
struct Fault {
    code: Code,
    message: String,
    span: Option<Span>,
    suggestion: Option<String>,
}

impl Fault {
    fn new(code: Code, message: impl Into<String>) -> Fault {
        Fault { code, message: message.into(), span: None, suggestion: None }
    }

    fn at(code: Code, span: Span, message: impl Into<String>) -> Fault {
        Fault { span: Some(span), ..Fault::new(code, message) }
    }

    fn suggest<'n>(mut self, word: &str, names: impl Iterator<Item = &'n str>) -> Fault {
        self.suggestion = names::nearest(word, names);
        self
    }

    fn into_error(self, query: &str) -> GraphQueryError {
        let span = self.span.unwrap_or_default();
        let units = |text: &str| text.encode_utf16().count();
        GraphQueryError {
            code: self.code,
            message: self.message,
            offset: units(&query[..span.start]),
            length: units(&query[span.start..span.end]),
            suggestion: self.suggestion,
            bytes: span.start..span.end,
        }
    }
}

/// What is left of [`GraphQueryOptions`].
struct Budget {
    steps: usize,
    max_steps: usize,
    values: usize,
    max_values: usize,
}

impl Budget {
    fn spend(&mut self, steps: usize) -> Result<(), Fault> {
        self.steps = self.steps.saturating_add(steps);
        if self.steps <= self.max_steps {
            return Ok(());
        }
        let message = format!(
            "The query takes more than {} steps. Narrow it down: a type for every node, shorter repeated relationships, or a shortest path instead of all paths.",
            self.max_steps
        );
        Err(Fault::new(Code::Limit, message))
    }

    fn hold(&mut self, values: usize) -> Result<(), Fault> {
        self.values = self.values.saturating_add(values);
        if self.values <= self.max_values {
            return Ok(());
        }
        let message = format!("The query has to keep more than {} values. Narrow it down, or use LIMIT without ORDER BY.", self.max_values);
        Err(Fault::new(Code::Limit, message))
    }

    fn release(&mut self, values: usize) {
        self.values -= values;
    }
}

/// As [`run_indexed`] for a model without an index: builds one.
pub fn run(model: &Model, query: &str, options: &GraphQueryOptions) -> Result<GraphQueryResult, GraphQueryError> {
    with_index(model, |at| run_indexed(at, query, options))
}

/// Runs a query. The same query on the same model always gives the same result.
pub fn run_indexed(at: Indexed, query: &str, options: &GraphQueryOptions) -> Result<GraphQueryResult, GraphQueryError> {
    let answer = || {
        let parsed = parser::parse(query)?;
        let graph = graph::Graph::new(at);
        let plan = plan::plan(&parsed, &graph)?;
        let budget = Budget { steps: 0, max_steps: options.max_steps, values: 0, max_values: options.max_values };
        let mut exec = exec::Exec::new(graph, budget, &plan, options.max_rows);
        if let Err(mut fault) = exec.run() {
            fault.span.get_or_insert(exec.span);
            return Err(fault);
        }
        let (rows, truncated, steps) = (exec.rows, exec.truncated, exec.budget.steps);
        Ok(GraphQueryResult { columns: plan.columns, rows, truncated, steps })
    };
    answer().map_err(|fault: Fault| fault.into_error(query))
}
