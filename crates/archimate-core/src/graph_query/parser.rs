//! Tokens to [`Query`]: recursive descent, one function per part of the grammar, and binding powers
//! for the operators. It stops at the first error.
//!
//! What a query may nest is limited ([`MAX_DEPTH`], [`MAX_PARTS`]): parsing, resolving and running
//! recurse over it, and none of them may run out of stack.

use super::ast::*;
use super::lexer::{tokens, Tok, Token};
use super::names::nearest;
use super::{Code, Fault, MAX_TEXT};
use crate::index::Direction;

/// Levels of parentheses, operators, function calls and patterns inside each other.
pub const MAX_DEPTH: u32 = 64;
/// Nodes and relationships in all patterns of a query, together with its clauses; and items in one
/// `RETURN`, `WITH` or `ORDER BY`.
pub const MAX_PARTS: usize = 100;

/// Not usable as names of variables without backticks.
const RESERVED: [&str; 28] = [
    "MATCH", "OPTIONAL", "WHERE", "WITH", "RETURN", "ORDER", "BY", "SKIP", "OFFSET", "LIMIT", "AS", "DISTINCT", "AND", "OR", "XOR", "NOT", "IN", "IS", "NULL",
    "TRUE", "FALSE", "STARTS", "ENDS", "CONTAINS", "EXISTS", "CASE", "ASC", "DESC",
];
const WRITING: [&str; 10] = ["CREATE", "SET", "DELETE", "DETACH", "MERGE", "REMOVE", "INSERT", "DROP", "FOREACH", "ALTER"];
const OTHER_CLAUSES: [&str; 17] = [
    "UNION",
    "UNWIND",
    "CALL",
    "FILTER",
    "LET",
    "FOR",
    "NEXT",
    "USE",
    "FINISH",
    "EXCEPT",
    "INTERSECT",
    "LOAD",
    "PROFILE",
    "EXPLAIN",
    "SHOW",
    "SELECT",
    "YIELD",
];
/// What follows `MATCH` in GQL to choose the kind of path.
const PATH_MODES: [&str; 10] = ["ANY", "ALL", "SHORTEST", "TRAIL", "WALK", "ACYCLIC", "SIMPLE", "REPEATABLE", "DIFFERENT", "PATH"];

type Res<T> = Result<T, Fault>;

pub fn parse(text: &str) -> Res<Query> {
    if text.len() > MAX_TEXT {
        return Err(Fault::new(Code::Limit, format!("The query is longer than {MAX_TEXT} bytes.")));
    }
    let mut p = Parser { text, tokens: tokens(text)?, at: 0, level: 0, parts: 0 };
    p.query()
}

struct Parser<'t> {
    text: &'t str,
    tokens: Vec<Token>,
    at: usize,
    level: u32,
    parts: usize,
}

// Binding powers; a prefix or an infix operator takes operands that bind tighter.
const OR: u8 = 1;
const XOR: u8 = 2;
const AND: u8 = 3;
const COMPARE: u8 = 5;
const TEST: u8 = 6;
const SUM: u8 = 7;
const PRODUCT: u8 = 8;
const SIGN: u8 = 9;

impl Parser<'_> {
    // ── tokens ──

    fn tok(&self) -> &Tok {
        &self.tokens[self.at].tok
    }

    fn ahead(&self, n: usize) -> &Tok {
        &self.tokens[(self.at + n).min(self.tokens.len() - 1)].tok
    }

    fn span(&self) -> Span {
        self.tokens[self.at].span
    }

    /// The span of the token before the current one.
    fn last(&self) -> Span {
        self.tokens[self.at.saturating_sub(1)].span
    }

    fn step(&mut self) {
        if self.at + 1 < self.tokens.len() {
            self.at += 1;
        }
    }

    fn is(&self, sym: &str) -> bool {
        matches!(self.tok(), Tok::Sym(s) if *s == sym)
    }

    fn eat(&mut self, sym: &str) -> bool {
        let there = self.is(sym);
        if there {
            self.step();
        }
        there
    }

    fn expect(&mut self, sym: &str, what: &str) -> Res<()> {
        if self.eat(sym) {
            return Ok(());
        }
        Err(self.expected(what))
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self.tok(), Tok::Ident(w) if w.eq_ignore_ascii_case(word))
    }

    fn word_ahead(&self, n: usize, word: &str) -> bool {
        matches!(self.ahead(n), Tok::Ident(w) if w.eq_ignore_ascii_case(word))
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let there = self.is_word(word);
        if there {
            self.step();
        }
        there
    }

    /// The current word, if it is one of `list`.
    fn one_of(&self, list: &[&'static str]) -> Option<&'static str> {
        list.iter().copied().find(|w| self.is_word(w))
    }

    fn found(&self) -> String {
        match self.tok() {
            Tok::End => "the end of the query".into(),
            _ => format!("“{}”", shorten(&self.text[self.span().start..self.span().end])),
        }
    }

    fn expected(&self, what: &str) -> Fault {
        Fault::at(Code::Syntax, self.span(), format!("Expected {what}, found {}.", self.found()))
    }

    fn unsupported(&self, message: &str) -> Fault {
        Fault::at(Code::Unsupported, self.span(), message)
    }

    fn enter(&mut self) -> Res<()> {
        self.level += 1;
        if self.level > MAX_DEPTH {
            return Err(self.too_deep(self.span()));
        }
        Ok(())
    }

    fn too_deep(&self, span: Span) -> Fault {
        Fault::at(Code::Limit, span, format!("The query nests more than {MAX_DEPTH} levels here."))
    }

    fn count_part(&mut self) -> Res<()> {
        self.parts += 1;
        if self.parts > MAX_PARTS {
            return Err(Fault::at(Code::Limit, self.span(), format!("The query has more than {MAX_PARTS} clauses, nodes and relationships.")));
        }
        Ok(())
    }

    fn limit_items(&self, count: usize) -> Res<()> {
        if count <= MAX_PARTS {
            return Ok(());
        }
        Err(Fault::at(Code::Limit, self.last(), format!("There can be at most {MAX_PARTS} items here.")))
    }

    // ── clauses ──

    fn query(&mut self) -> Res<Query> {
        let mut clauses = Vec::new();
        loop {
            self.count_part()?;
            let start = self.span();
            if self.is_word("MATCH") || self.is_word("OPTIONAL") {
                let optional = self.eat_word("OPTIONAL");
                if !self.eat_word("MATCH") {
                    return Err(self.expected("MATCH after OPTIONAL"));
                }
                clauses.push(Clause::Match(self.pattern(optional, start)?));
            } else if self.eat_word("WITH") {
                clauses.push(Clause::With(self.projection(start, true)?));
            } else if self.eat_word("RETURN") {
                clauses.push(Clause::Return(self.projection(start, false)?));
                self.eat(";");
                if *self.tok() == Tok::End {
                    return Ok(Query { clauses });
                }
                return Err(self.no_clause("the end of the query after RETURN"));
            } else if *self.tok() == Tok::End {
                return Err(self.expected(if clauses.is_empty() { "a query, for example MATCH (n:Element) RETURN n" } else { "RETURN: a query ends with it" }));
            } else {
                return Err(self.no_clause("MATCH, OPTIONAL MATCH, WITH or RETURN"));
            }
        }
    }

    /// The error for what stands where a clause should.
    fn no_clause(&self, what: &str) -> Fault {
        if let Some(word) = self.one_of(&WRITING) {
            return Fault::at(
                Code::ReadOnly,
                self.span(),
                format!("Queries only read the model: {word} is not possible. Change the model with Beam's commands."),
            );
        }
        if let Some(word) = self.one_of(&OTHER_CLAUSES) {
            return self.unsupported(&format!("{word} is not supported."));
        }
        let mut fault = self.expected(what);
        if let Tok::Ident(word) = self.tok() {
            fault.suggestion = nearest(word, ["MATCH", "OPTIONAL", "WHERE", "WITH", "RETURN", "ORDER", "SKIP", "LIMIT"].into_iter());
        }
        fault
    }

    fn projection(&mut self, start: Span, with: bool) -> Res<Projection> {
        let distinct = self.eat_word("DISTINCT");
        let mut p = Projection { distinct, all: false, items: Vec::new(), order: Vec::new(), skip: 0, limit: None, filter: None, span: start };
        p.all = self.eat("*");
        if !p.all || self.eat(",") {
            loop {
                let expr = self.expr(0)?;
                let text = self.text[expr.span.start..expr.span.end].to_string();
                let alias = if self.eat_word("AS") { Some(self.name("a name after AS")?) } else { None };
                if with && alias.is_none() && !matches!(expr.kind, ExprKind::Variable(_)) {
                    return Err(Fault::at(Code::Syntax, expr.span, "WITH needs a name for this: add AS and a name."));
                }
                p.items.push(Item { expr, alias, text });
                self.limit_items(p.items.len())?;
                if !self.eat(",") {
                    break;
                }
            }
        }
        if self.eat_word("ORDER") {
            if !self.eat_word("BY") {
                return Err(self.expected("BY after ORDER"));
            }
            loop {
                let expr = self.expr(0)?;
                let descending = self.eat_word("DESC") || self.eat_word("DESCENDING");
                if !descending && !self.eat_word("ASC") {
                    self.eat_word("ASCENDING");
                }
                if self.is_word("NULLS") {
                    return Err(self.unsupported("NULLS FIRST and NULLS LAST are not supported: missing values come last, with DESC first."));
                }
                p.order.push((expr, descending));
                self.limit_items(p.order.len())?;
                if !self.eat(",") {
                    break;
                }
            }
        }
        if self.eat_word("SKIP") || self.eat_word("OFFSET") {
            p.skip = self.count("SKIP")?;
        }
        if self.eat_word("LIMIT") {
            p.limit = Some(self.count("LIMIT")?);
        }
        if with && self.eat_word("WHERE") {
            p.filter = Some(self.expr(0)?);
        }
        p.span = start.to(self.last());
        Ok(p)
    }

    fn count(&mut self, after: &str) -> Res<u64> {
        let Tok::Int(n) = *self.tok() else { return Err(self.expected(&format!("a whole number after {after}"))) };
        self.step();
        Ok(n as u64) // the lexer reads no signs
    }

    /// The patterns after `MATCH`, and their `WHERE`.
    fn pattern(&mut self, optional: bool, start: Span) -> Res<Match> {
        let mut paths = vec![self.path()?];
        while self.eat(",") {
            paths.push(self.path()?);
        }
        let filter = if self.eat_word("WHERE") { Some(self.expr(0)?) } else { None };
        Ok(Match { optional, paths, filter, span: start.to(self.last()) })
    }

    // ── names ──

    fn name(&mut self, what: &str) -> Res<Name> {
        let text = match self.tok() {
            Tok::Quoted(w) => w.clone(),
            Tok::Ident(w) => match RESERVED.iter().find(|r| r.eq_ignore_ascii_case(w)) {
                Some(_) => {
                    let message = format!("Expected {what}, found the keyword {w}. To use it as a name, write it in backticks: `{w}`.");
                    return Err(Fault::at(Code::Syntax, self.span(), message));
                }
                None => w.clone(),
            },
            _ => return Err(self.expected(what)),
        };
        let span = self.span();
        self.step();
        Ok(Name { text, span })
    }

    /// After a dot or a colon, and as a key, every word is a name.
    fn any_name(&mut self, what: &str) -> Res<Name> {
        let (Tok::Ident(text) | Tok::Quoted(text)) = self.tok() else { return Err(self.expected(what)) };
        let name = Name { text: text.clone(), span: self.span() };
        self.step();
        Ok(name)
    }

    /// `:A|B`, after the first colon.
    fn labels(&mut self) -> Res<Vec<Name>> {
        let mut out = Vec::new();
        loop {
            if self.is("!") || self.is("%") || self.is("(") {
                return Err(self.unsupported("Labels can only be alternatives, as in A|B. Use WHERE NOT n:A for “not A”."));
            }
            out.push(self.any_name("a type name after “:”")?);
            if !self.eat("|") {
                break;
            }
            self.eat(":"); // the older form `:A|:B`
        }
        if self.is("&") || self.is(":") {
            return Err(self.unsupported("Labels can only be alternatives, as in A|B. Use WHERE n:A AND n:B for “both”."));
        }
        Ok(out)
    }

    // ── patterns ──

    fn path(&mut self) -> Res<PathPattern> {
        let start = self.span();
        let named = matches!(self.tok(), Tok::Ident(_) | Tok::Quoted(_)) && matches!(self.ahead(1), Tok::Sym("="));
        let name = if named { Some(self.name("a name for the path")?) } else { None };
        if named {
            self.step();
        }
        let call = match self.ahead(1) {
            Tok::Sym("(") if self.is_word("shortestPath") => Some(Search::AnyShortest),
            Tok::Sym("(") if self.is_word("allShortestPaths") => Some(Search::AllShortest),
            _ => None,
        };
        let mut search = call.unwrap_or(Search::All);
        if call.is_some() {
            self.step();
            self.step();
        } else if self.word_ahead(1, "SHORTEST") && (self.is_word("ANY") || self.is_word("ALL")) {
            search = if self.is_word("ANY") { Search::AnyShortest } else { Search::AllShortest };
            self.step();
            self.step();
        } else if self.one_of(&PATH_MODES).is_some() {
            return Err(self.unsupported("Of the path selectors only ANY SHORTEST and ALL SHORTEST are supported."));
        }
        let mut path = PathPattern { name, search, nodes: vec![self.node()?], steps: Vec::new(), span: start };
        while self.at_step(0) {
            path.steps.push(self.relationship()?);
            path.nodes.push(self.node()?);
        }
        if call.is_some() {
            self.expect(")", "“)” at the end of the path")?;
        }
        path.span = start.to(self.last());
        if search != Search::All {
            if path.steps.len() != 1 {
                return Err(Fault::at(Code::Unsupported, path.span, "A shortest path needs two nodes and one relationship between them, as in (a)-[*]-(b)."));
            }
            if path.steps[0].repeat.is_some_and(|r| r.min > 1) {
                return Err(Fault::at(Code::Unsupported, path.steps[0].span, "The smallest length of a shortest path can only be 0 or 1."));
            }
        }
        Ok(path)
    }

    /// Does a relationship start `n` tokens ahead: `-` or `<-`, then `[` or `-`?
    fn at_step(&self, n: usize) -> bool {
        let n = if matches!(self.ahead(n), Tok::Sym("<")) { n + 1 } else { n };
        matches!(self.ahead(n), Tok::Sym("-")) && matches!(self.ahead(n + 1), Tok::Sym("[" | "-"))
    }

    fn node(&mut self) -> Res<NodePattern> {
        self.count_part()?;
        self.expect("(", "“(”: a node is written in round brackets")?;
        if self.is("(") {
            return Err(self.unsupported("Repeating a part of a path in brackets is not supported; only one relationship can be repeated: -[:Flow]->{1,3}."));
        }
        let name = match self.tok() {
            Tok::Ident(w) if w.eq_ignore_ascii_case("WHERE") => None,
            Tok::Ident(_) | Tok::Quoted(_) => Some(self.name("a variable")?),
            _ => None,
        };
        let labels = if self.eat(":") { self.labels()? } else { Vec::new() };
        let properties = self.properties()?;
        self.end_of_part(")")?;
        Ok(NodePattern { name, labels, properties })
    }

    fn end_of_part(&mut self, close: &str) -> Res<()> {
        if self.is_word("WHERE") {
            return Err(self.unsupported("WHERE inside a node or relationship is not supported; write it after the pattern."));
        }
        self.expect(close, &format!("“{close}”"))
    }

    fn relationship(&mut self) -> Res<StepPattern> {
        self.count_part()?;
        let start = self.span();
        let left = self.eat("<");
        self.expect("-", "“-”")?;
        let mut step = StepPattern { name: None, types: Vec::new(), properties: Vec::new(), direction: Direction::Both, repeat: None, span: start };
        if self.eat("[") {
            if matches!(self.tok(), Tok::Ident(w) if !w.eq_ignore_ascii_case("WHERE")) || matches!(self.tok(), Tok::Quoted(_)) {
                step.name = Some(self.name("a variable")?);
            }
            if self.eat(":") {
                step.types = self.labels()?;
            }
            if self.eat("*") {
                step.repeat = Some(self.star_range()?);
            }
            step.properties = self.properties()?;
            self.end_of_part("]")?;
        }
        self.expect("-", "“-”")?;
        step.direction = match (left, self.eat(">")) {
            (false, true) => Direction::Out,
            (true, false) => Direction::In,
            _ => Direction::Both,
        };
        let quantified = self.span();
        if let Some(repeat) = self.quantifier()? {
            if step.repeat.is_some() {
                return Err(Fault::at(Code::Syntax, quantified, "This relationship has two lengths: use either [*1..5] or {1,5}."));
            }
            step.repeat = Some(repeat);
        }
        step.span = start.to(self.last());
        if step.repeat.is_some_and(|r| r.max.is_some_and(|max| max < r.min)) {
            return Err(Fault::at(Code::Syntax, step.span, "The largest length is smaller than the smallest."));
        }
        Ok(step)
    }

    fn length(&mut self) -> Res<Option<u32>> {
        let Tok::Int(n) = *self.tok() else { return Ok(None) };
        let n = u32::try_from(n).map_err(|_| Fault::at(Code::Syntax, self.span(), "This length is too large."))?;
        self.step();
        Ok(Some(n))
    }

    /// Cypher's `*`, `*2`, `*1..5`, `*..5`, `*2..`, after the star.
    fn star_range(&mut self) -> Res<Repeat> {
        let min = self.length()?;
        if self.eat("..") {
            return Ok(Repeat { min: min.unwrap_or(1), max: self.length()? });
        }
        Ok(Repeat { min: min.unwrap_or(1), max: min })
    }

    /// GQL's `{1,5}`, `{3}`, `{,5}`, `{2,}`, `+` and `*` after the arrow.
    fn quantifier(&mut self) -> Res<Option<Repeat>> {
        if self.eat("+") {
            return Ok(Some(Repeat { min: 1, max: None }));
        }
        if self.eat("*") {
            return Ok(Some(Repeat { min: 0, max: None }));
        }
        if !self.eat("{") {
            return Ok(None);
        }
        let min = self.length()?;
        let repeat = if self.eat(",") {
            Repeat { min: min.unwrap_or(0), max: self.length()? }
        } else {
            let Some(n) = min else { return Err(self.expected("a length, as in {1,5}")) };
            Repeat { min: n, max: Some(n) }
        };
        self.expect("}", "“}” after the length, as in {1,5}")?;
        Ok(Some(repeat))
    }

    /// `{name: "X", …}`
    fn properties(&mut self) -> Res<Vec<(Name, Expr)>> {
        let mut out: Vec<(Name, Expr)> = Vec::new();
        if !self.eat("{") {
            return Ok(out);
        }
        while !self.eat("}") {
            if !out.is_empty() {
                self.expect(",", "“,” or “}”")?;
            }
            let key = self.any_name("a property name")?;
            self.expect(":", "“:” after the property name")?;
            out.push((key, self.expr(0)?));
        }
        Ok(out)
    }

    // ── expressions ──

    fn make(&self, kind: ExprKind, span: Span) -> Res<Expr> {
        let below = match &kind {
            ExprKind::Exists(m, _) => {
                let maps = m.paths.iter().flat_map(|p| p.nodes.iter().map(|n| &n.properties).chain(p.steps.iter().map(|s| &s.properties)));
                maps.flatten().map(|(_, e)| e.depth).chain(m.filter.as_ref().map(|e| e.depth)).max()
            }
            _ => None,
        };
        let mut e = Expr { kind, span, depth: 0 };
        e.depth = 1 + e.children().iter().map(|c| c.depth).chain(below).max().unwrap_or(0);
        if e.depth > MAX_DEPTH {
            return Err(self.too_deep(span));
        }
        Ok(e)
    }

    fn expr(&mut self, min: u8) -> Res<Expr> {
        self.enter()?;
        let mut left = self.operand()?;
        while let Some(next) = self.infix(&mut left, min)? {
            left = next;
        }
        self.level -= 1;
        Ok(left)
    }

    /// `left` with the operator that follows it, if it binds at least as tight as `min`.
    fn infix(&mut self, left: &mut Expr, min: u8) -> Res<Option<Expr>> {
        let compare = match self.tok() {
            Tok::Sym("=") => Some(CompareOp::Eq),
            Tok::Sym("<>") => Some(CompareOp::Ne),
            Tok::Sym("<") => Some(CompareOp::Lt),
            Tok::Sym("<=") => Some(CompareOp::Le),
            Tok::Sym(">") => Some(CompareOp::Gt),
            Tok::Sym(">=") => Some(CompareOp::Ge),
            Tok::Sym("!=") => return Err(Fault::at(Code::Syntax, self.span(), "“Not equal” is written <>.")),
            Tok::Sym("^") => return Err(self.unsupported("Powers are not supported.")),
            Tok::Sym("||") => return Err(self.unsupported("Join texts with +.")),
            _ => None,
        };
        let math = match self.tok() {
            Tok::Sym("+") => Some((MathOp::Add, SUM)),
            Tok::Sym("-") => Some((MathOp::Subtract, SUM)),
            Tok::Sym("*") => Some((MathOp::Multiply, PRODUCT)),
            Tok::Sym("/") => Some((MathOp::Divide, PRODUCT)),
            Tok::Sym("%") => Some((MathOp::Modulo, PRODUCT)),
            _ => None,
        };
        let power = if compare.is_some() {
            COMPARE
        } else if let Some((_, power)) = math {
            power
        } else if self.is_word("OR") {
            OR
        } else if self.is_word("XOR") {
            XOR
        } else if self.is_word("AND") {
            AND
        } else if ["IN", "IS", "STARTS", "ENDS", "CONTAINS"].iter().any(|w| self.is_word(w)) || self.is("=~") {
            TEST
        } else {
            return Ok(None);
        };
        if power < min {
            return Ok(None);
        }
        let start = left.span;
        let taken = std::mem::replace(left, Expr { kind: ExprKind::Null, span: start, depth: 1 });
        let word = self.span();
        let is_test = |p: &Self, w: &str| p.text[word.start..word.end].eq_ignore_ascii_case(w);
        self.step();
        let kind = if let Some(op) = compare {
            let right = self.expr(COMPARE + 1)?;
            if matches!(self.tok(), Tok::Sym("=" | "<>" | "<" | "<=" | ">" | ">=")) {
                return Err(self.unsupported("Comparisons cannot be chained; join them with AND: 1 < x AND x < 5."));
            }
            ExprKind::Compare(op, Box::new(taken), Box::new(right))
        } else if let Some((op, power)) = math {
            ExprKind::Math(op, Box::new(taken), Box::new(self.expr(power + 1)?))
        } else if power == OR || power == AND {
            let right = self.expr(power + 1)?;
            let (mut list, rest) = match taken {
                Expr { kind: ExprKind::Or(v), .. } if power == OR => (v, None),
                Expr { kind: ExprKind::And(v), .. } if power == AND => (v, None),
                other => (Vec::new(), Some(other)),
            };
            list.extend(rest);
            list.push(right);
            if power == OR {
                ExprKind::Or(list)
            } else {
                ExprKind::And(list)
            }
        } else if power == XOR {
            ExprKind::Xor(Box::new(taken), Box::new(self.expr(power + 1)?))
        } else if is_test(self, "IS") {
            let not = self.eat_word("NOT");
            if !self.eat_word("NULL") {
                return Err(self.expected("NULL after IS"));
            }
            ExprKind::IsNull(Box::new(taken), not)
        } else {
            let text_op =
                [("STARTS", TextOp::StartsWith), ("ENDS", TextOp::EndsWith), ("CONTAINS", TextOp::Contains)].into_iter().find(|(w, _)| is_test(self, w));
            if matches!(text_op, Some((_, TextOp::StartsWith | TextOp::EndsWith))) && !self.eat_word("WITH") {
                return Err(self.expected("WITH"));
            }
            let right = Box::new(self.expr(TEST + 1)?);
            match text_op {
                Some((_, op)) => ExprKind::TextMatch(op, Box::new(taken), right),
                None if is_test(self, "IN") => ExprKind::In(Box::new(taken), right),
                None => ExprKind::Regex(Box::new(taken), right),
            }
        };
        self.make(kind, start.to(self.last())).map(Some)
    }

    /// A value with the signs before it and the dots, brackets and labels after it.
    fn operand(&mut self) -> Res<Expr> {
        let start = self.span();
        if self.eat_word("NOT") {
            let inner = self.expr(COMPARE)?;
            return self.make(ExprKind::Not(Box::new(inner)), start.to(self.last()));
        }
        if self.eat("-") {
            let inner = self.expr(SIGN)?;
            return self.make(ExprKind::Negate(Box::new(inner)), start.to(self.last()));
        }
        if self.eat("+") {
            return self.expr(SIGN);
        }
        let mut e = self.value()?;
        loop {
            let kind = if self.eat(".") {
                let name = self.any_name("a property name after “.”")?;
                if self.is("(") {
                    return Err(Fault::at(Code::Unsupported, start.to(self.last()), "Functions with a dot in their name are not supported."));
                }
                if name.text == "prop" || name.text == "props" {
                    if !self.eat("[") {
                        return Err(self.expected(&format!("the key of the property, as in .{}[\"Owner\"]", name.text)));
                    }
                    let key = self.expr(0)?;
                    self.expect("]", "“]”")?;
                    ExprKind::UserProperty(Box::new(e), Box::new(key), name.text == "props")
                } else {
                    ExprKind::Property(Box::new(e), name)
                }
            } else if self.eat("[") {
                if self.is("..") {
                    return Err(self.unsupported("Parts of lists are not supported, only single entries: list[0]."));
                }
                let index = self.expr(0)?;
                if self.is("..") {
                    return Err(self.unsupported("Parts of lists are not supported, only single entries: list[0]."));
                }
                self.expect("]", "“]”")?;
                ExprKind::Index(Box::new(e), Box::new(index))
            } else if matches!(e.kind, ExprKind::Variable(_)) && self.eat(":") {
                ExprKind::HasLabel(Box::new(e), self.labels()?)
            } else {
                return Ok(e);
            };
            e = self.make(kind, start.to(self.last()))?;
        }
    }

    fn value(&mut self) -> Res<Expr> {
        let start = self.span();
        let literal = match self.tok().clone() {
            Tok::Int(n) => Some(ExprKind::Int(n)),
            Tok::Float(n) => Some(ExprKind::Float(n)),
            Tok::Text(t) => Some(ExprKind::Text(t)),
            Tok::Ident(_) if self.is_word("NULL") => Some(ExprKind::Null),
            Tok::Ident(_) if self.is_word("TRUE") => Some(ExprKind::Bool(true)),
            Tok::Ident(_) if self.is_word("FALSE") => Some(ExprKind::Bool(false)),
            _ => None,
        };
        if let Some(kind) = literal {
            self.step();
            return self.make(kind, start);
        }
        if self.is("(") {
            if self.at_pattern() {
                let path = self.path()?;
                let span = path.span;
                return self.make(ExprKind::Exists(Box::new(Match { optional: false, paths: vec![path], filter: None, span }), false), span);
            }
            self.step();
            let mut e = self.expr(0)?;
            self.expect(")", "“)”")?;
            e.span = start.to(self.last());
            return Ok(e);
        }
        if self.eat("[") {
            let mut items = Vec::new();
            while !self.eat("]") {
                if !items.is_empty() {
                    if self.is("|") || self.is_word("WHERE") {
                        return Err(self.unsupported("Lists built from other lists ([x IN list | …]) are not supported."));
                    }
                    self.expect(",", "“,” or “]”")?;
                }
                items.push(self.expr(0)?);
            }
            return self.make(ExprKind::List(items), start.to(self.last()));
        }
        if self.is("{") {
            return Err(self.unsupported("Maps are supported in patterns only, as in (n {name: \"X\"})."));
        }
        if self.is("$") {
            return Err(self.unsupported("Parameters ($name) are not supported; write the value into the query."));
        }
        if self.is_word("CASE") {
            return Err(self.unsupported("CASE is not supported."));
        }
        if self.is_word("EXISTS") {
            return self.exists();
        }
        if matches!(self.tok(), Tok::Ident(_)) && matches!(self.ahead(1), Tok::Sym("(")) && !RESERVED.iter().any(|r| self.is_word(r)) {
            return self.call();
        }
        if matches!(self.tok(), Tok::Ident(_)) && matches!(self.ahead(1), Tok::Sym("{")) {
            return Err(self.unsupported("Of the subqueries in braces only EXISTS { … } is supported."));
        }
        let name = self.name("a value")?;
        self.make(ExprKind::Variable(name.text), name.span)
    }

    /// At `(`: is this a pattern like `(n)-->()`, not a value in brackets?
    fn at_pattern(&self) -> bool {
        if !matches!(self.ahead(1), Tok::Ident(_) | Tok::Quoted(_) | Tok::Sym(":" | "{" | ")")) {
            return false;
        }
        let mut open = 0;
        for n in 0..self.tokens.len() - self.at {
            match self.ahead(n) {
                Tok::Sym("(") => open += 1,
                Tok::Sym(")") => open -= 1,
                _ => {}
            }
            if open == 0 {
                return self.at_step(n + 1);
            }
        }
        false
    }

    /// `EXISTS { (n)-->(m) WHERE … }`, with or without `MATCH`.
    fn exists(&mut self) -> Res<Expr> {
        let start = self.span();
        self.step();
        if self.is("(") {
            return Err(self.unsupported("exists(…) is not supported: use n.name IS NOT NULL, the pattern alone, or EXISTS { … }."));
        }
        self.expect("{", "“{” after EXISTS")?;
        self.enter()?;
        self.eat_word("MATCH");
        let inner = self.pattern(false, start)?;
        self.level -= 1;
        if !self.is("}") && matches!(self.tok(), Tok::Ident(_)) {
            return Err(self.unsupported("EXISTS { … } can hold one MATCH with its WHERE."));
        }
        self.expect("}", "“}”")?;
        self.make(ExprKind::Exists(Box::new(inner), true), start.to(self.last()))
    }

    fn call(&mut self) -> Res<Expr> {
        let start = self.span();
        let name = self.any_name("a function")?;
        self.step(); // the bracket
        let distinct = self.eat_word("DISTINCT");
        let star = self.is("*") && matches!(self.ahead(1), Tok::Sym(")"));
        let mut args = Vec::new();
        if star {
            self.step();
        }
        while !self.eat(")") {
            if !args.is_empty() || star {
                if self.is("|") || self.is_word("WHERE") {
                    return Err(self.unsupported("Conditions over lists (any, all, none, reduce …) are not supported."));
                }
                self.expect(",", "“,” or “)”")?;
            }
            args.push(self.expr(0)?);
        }
        self.make(ExprKind::Call { name, distinct, star, args }, start.to(self.last()))
    }
}

/// For messages: long texts cut.
fn shorten(text: &str) -> String {
    match text.char_indices().nth(30) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_string(),
    }
}
