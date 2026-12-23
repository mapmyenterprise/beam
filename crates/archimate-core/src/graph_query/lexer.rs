//! Query text to tokens. Arrows are not tokens (`<-` can also be "less than minus"): the parser puts
//! them together.

use super::ast::Span;
use super::{Code, Fault};

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String),
    /// `` `any text` ``: a name, never a keyword.
    Quoted(String),
    Int(i64),
    Float(f64),
    Text(String),
    /// Punctuation: one or two characters.
    Sym(&'static str),
    End,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

/// Longer ones first.
const SYMBOLS: [&str; 30] = [
    "..", "<>", "<=", ">=", "=~", "!=", "||", "(", ")", "[", "]", "{", "}", ",", ".", ":", ";", "|", "+", "-", "*", "/", "%", "^", "=", "<", ">", "$", "&", "!",
];

pub fn tokens(text: &str) -> Result<Vec<Token>, Fault> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let rest = &text[at..];
        let start = at;
        if c.is_whitespace() || c == '\u{feff}' {
            at += c.len_utf8();
            continue;
        }
        if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        if let Some(comment) = rest.strip_prefix("/*") {
            let Some(end) = comment.find("*/") else {
                return Err(Fault::at(Code::Syntax, Span { start, end: start + 2 }, "This comment has no end; write */ after it."));
            };
            at += end + 4;
            continue;
        }
        let tok = if c.is_alphabetic() || c == '_' {
            let len = rest.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(rest.len());
            at += len;
            Tok::Ident(rest[..len].to_string())
        } else if c.is_ascii_digit() {
            let (tok, len) = number(rest, start)?;
            at += len;
            tok
        } else if c == '\'' || c == '"' {
            let (value, len) = quoted_text(rest, c, start)?;
            at += len;
            Tok::Text(value)
        } else if c == '`' {
            let (value, len) = quoted_name(rest, start)?;
            at += len;
            Tok::Quoted(value)
        } else if let Some(sym) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) {
            at += sym.len();
            Tok::Sym(sym)
        } else {
            let span = Span { start, end: start + c.len_utf8() };
            return Err(Fault::at(Code::Syntax, span, format!("The character {c:?} has no meaning here.")));
        };
        out.push(Token { tok, span: Span { start, end: at } });
    }
    out.push(Token { tok: Tok::End, span: Span { start: text.len(), end: text.len() } });
    Ok(out)
}

/// `12`, `1.5`, `2e3`. The dots of `1..5` are not part of the number.
fn number(rest: &str, start: usize) -> Result<(Tok, usize), Fault> {
    let bytes = rest.as_bytes();
    let digits = |mut i: usize| {
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        i
    };
    let mut end = digits(0);
    let mut float = false;
    if bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
        float = true;
        end = digits(end + 1);
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        if bytes.get(end + 1 + sign).is_some_and(u8::is_ascii_digit) {
            float = true;
            end = digits(end + 1 + sign);
        }
    }
    if let Some(c) = rest[end..].chars().next().filter(|c| c.is_alphabetic() || *c == '_') {
        let span = Span { start, end: start + end + c.len_utf8() };
        return Err(Fault::at(Code::Syntax, span, "A name cannot start with a digit."));
    }
    let bad = || Fault::at(Code::Syntax, Span { start, end: start + end }, "This number is too large.");
    let tok = if float {
        Tok::Float(rest[..end].parse().ok().filter(|v: &f64| v.is_finite()).ok_or_else(bad)?)
    } else {
        Tok::Int(rest[..end].parse().map_err(|_| bad())?)
    };
    Ok((tok, end))
}

fn quoted_text(rest: &str, quote: char, start: usize) -> Result<(String, usize), Fault> {
    let mut value = String::new();
    let mut chars = rest.char_indices().skip(1);
    while let Some((i, c)) = chars.next() {
        if c == quote {
            return Ok((value, i + 1));
        }
        if c != '\\' {
            value.push(c);
            continue;
        }
        let Some((_, e)) = chars.next() else { break };
        value.push(match e {
            '\\' | '\'' | '"' | '`' => e,
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'u' | 'U' => {
                let count = if e == 'u' { 4 } else { 8 };
                let hex: String = chars.by_ref().take(count).map(|(_, c)| c).collect();
                let code = if hex.len() == count && hex.bytes().all(|b| b.is_ascii_hexdigit()) { u32::from_str_radix(&hex, 16).ok() } else { None };
                code.and_then(char::from_u32).ok_or_else(|| {
                    let span = Span { start: start + i, end: start + i + 2 };
                    Fault::at(Code::Syntax, span, format!("\\{e} needs {count} hexadecimal digits that name a character."))
                })?
            }
            _ => {
                let span = Span { start: start + i, end: start + i + 1 + e.len_utf8() };
                return Err(Fault::at(Code::Syntax, span, "Unknown escape in a text. A backslash is written \\\\."));
            }
        });
    }
    Err(Fault::at(Code::Syntax, Span { start, end: start + 1 }, format!("This text has no end; write {quote} after it.")))
}

fn quoted_name(rest: &str, start: usize) -> Result<(String, usize), Fault> {
    let mut value = String::new();
    let mut chars = rest.char_indices().skip(1).peekable();
    while let Some((i, c)) = chars.next() {
        if c != '`' {
            value.push(c);
        } else if chars.next_if(|(_, c)| *c == '`').is_some() {
            value.push('`');
        } else if value.is_empty() {
            break;
        } else {
            return Ok((value, i + 1));
        }
    }
    Err(Fault::at(Code::Syntax, Span { start, end: start + 1 }, "This name has no end or is empty; a name in backticks looks like `my name`."))
}
