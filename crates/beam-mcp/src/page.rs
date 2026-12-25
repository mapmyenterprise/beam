//! Results that fit into a language model's context (NFR MCP-2): long texts are cut, long lists come
//! in pages, and a page is full when it has enough entries **or** enough text.

use archimate_core::listing::{self, CursorError};
use archimate_core::text::clip;
use serde_json::{json, Map, Value};

use crate::ToolError;

/// Text of the entries of one page, in bytes of JSON. 20,000 tokens are the limit for a whole result,
/// and ids, being random, take a token for less than two bytes.
const PAGE_BYTES: usize = 20_000;
/// A whole result; more is a mistake in a tool, or a single huge row of a query.
const RESULT_BYTES: usize = 34_000;

/// Characters of a name, a type or a key.
const NAME: usize = 160;

/// A name or another short text of the model.
pub fn short(text: &str) -> Value {
    clip(text, NAME).into()
}

/// The longer text beside a name: a value, a line of documentation.
pub fn snippet(text: &str) -> Value {
    clip(text, 300).into()
}

/// The core's cursor, with what a language model needs to be told and pages of the right size.
#[derive(Debug, Clone, Copy)]
pub struct Cursor(listing::Cursor);

impl Cursor {
    /// The cursor a client sent, or the beginning.
    pub fn read(text: Option<&str>, version: u64) -> Result<Cursor, ToolError> {
        listing::Cursor::read(text, version).map(Cursor).map_err(|e| {
            ToolError::new(match e {
                CursorError::Stale => "The model changed since this cursor was made. Ask again without a cursor.",
                CursorError::Malformed => "Not a cursor: pass next_cursor exactly as it came, with the same other arguments.",
            })
        })
    }

    /// One page of `items`: `{ <name>: […], total, next_cursor? }`.
    pub fn page<T>(self, name: &str, items: &[T], limit: usize, show: impl Fn(&T) -> Value) -> Map<String, Value> {
        let listing::Page { entries, total, next } = self.0.page(items, limit, PAGE_BYTES, show);
        let mut page = Map::new();
        page.insert("total".into(), total.into());
        if let Some(next) = next {
            page.insert("next_cursor".into(), next.into());
        }
        page.insert(name.into(), entries.into());
        page
    }
}

/// The entries of a page a client may ask for.
pub fn limit(asked: Option<u32>, default: usize, max: usize) -> usize {
    asked.map_or(default, |n| (n as usize).clamp(1, max))
}

/// The first entries of a list that has no pages of its own.
pub fn first<T>(items: &[T], max: usize, show: impl Fn(&T) -> Value) -> Value {
    let shown: Vec<Value> = items.iter().take(max).map(show).collect();
    if items.len() > max {
        json!({ "total": items.len(), "first": shown })
    } else {
        shown.into()
    }
}

/// The last look at a result before it leaves.
pub fn check(result: Value) -> Result<Value, ToolError> {
    let size = result.to_string().len();
    if size > RESULT_BYTES {
        return Err(ToolError::new(format!("The result is too large ({} KB). Ask for less: a smaller limit, or fewer and shorter columns.", size >> 10)));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_names_its_entries_and_where_to_go_on() {
        let numbers: Vec<usize> = (0..60).collect();
        let page = Cursor::read(None, 7).unwrap().page("n", &numbers, 25, |n| json!(n));
        assert_eq!((page["n"].as_array().unwrap().len(), &page["total"], page["next_cursor"].as_str()), (25, &json!(60), Some("7-25")));
        let last = Cursor::read(Some("7-50"), 7).unwrap().page("n", &numbers, 25, |n| json!(n));
        assert_eq!((last["n"].as_array().unwrap().len(), last.get("next_cursor")), (10, None));
        assert!(Cursor::read(Some("6-0"), 7).unwrap_err().0.contains("changed"));
        assert!(Cursor::read(Some("7"), 7).unwrap_err().0.contains("Not a cursor"));
        assert!(check(json!("x".repeat(90_000))).is_err());
    }
}
