//! Results that fit into a language model's context (NFR MCP-2): long texts are cut, long lists come
//! in pages, and a page is full when it has enough entries **or** enough text.

use serde_json::{json, Map, Value};

use super::ToolError;
use crate::text::clip;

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

/// Where the next page begins. It holds the version of the model it was made for, because the
/// positions in a changed model are others.
#[derive(Debug, Clone, Copy)]
pub struct Cursor {
    pub version: u64,
    pub from: usize,
}

impl Cursor {
    /// The cursor a client sent, or the beginning.
    pub fn read(text: Option<&str>, version: u64) -> Result<Cursor, ToolError> {
        let Some(text) = text else { return Ok(Cursor { version, from: 0 }) };
        let parsed = text.split_once('-').and_then(|(v, from)| Some((v.parse::<u64>().ok()?, from.parse::<usize>().ok()?)));
        match parsed {
            Some((v, from)) if v == version => Ok(Cursor { version, from }),
            Some(_) => Err(ToolError::new("The model changed since this cursor was made. Ask again without a cursor.")),
            None => Err(ToolError::new("Not a cursor: pass next_cursor exactly as it came, with the same other arguments.")),
        }
    }

    /// One page of `items`: `{ <name>: […], total, next_cursor? }`. Entries are only built for the page.
    pub fn page<T>(self, name: &str, items: &[T], limit: usize, show: impl Fn(&T) -> Value) -> Map<String, Value> {
        let mut out = Vec::new();
        let mut size = 0;
        for item in items.iter().skip(self.from).take(limit) {
            let value = show(item);
            size += value.to_string().len();
            if size > PAGE_BYTES && !out.is_empty() {
                break;
            }
            out.push(value);
        }
        let next = self.from.saturating_add(out.len());
        let mut page = Map::new();
        page.insert("total".into(), items.len().into());
        if next < items.len() {
            page.insert("next_cursor".into(), format!("{}-{next}", self.version).into());
        }
        page.insert(name.into(), out.into());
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
    fn a_page_ends_after_enough_entries_or_enough_text() {
        let start = Cursor::read(None, 7).unwrap();
        let numbers: Vec<usize> = (0..60).collect();
        let page = start.page("n", &numbers, 25, |n| json!(n));
        assert_eq!((page["n"].as_array().unwrap().len(), page["next_cursor"].as_str()), (25, Some("7-25")));
        let last = Cursor::read(Some("7-50"), 7).unwrap().page("n", &numbers, 25, |n| json!(n));
        assert_eq!((last["n"].as_array().unwrap().len(), last.get("next_cursor")), (10, None));

        let long = start.page("n", &numbers, 60, |_| json!("x".repeat(9_000)));
        assert_eq!((long["n"].as_array().unwrap().len(), long["next_cursor"].as_str()), (2, Some("7-2")));
        // One entry always comes, or nobody would get past it.
        assert_eq!(start.page("n", &numbers, 60, |_| json!("x".repeat(90_000)))["n"].as_array().unwrap().len(), 1);
        assert!(check(json!("x".repeat(90_000))).is_err());
    }

    #[test]
    fn a_cursor_of_another_model_or_none_at_all_is_refused() {
        for wrong in ["6-0", "7", "7--1", "", "7-99999999999999999999999"] {
            assert!(Cursor::read(Some(wrong), 7).is_err(), "{wrong}");
        }
        // Beyond the end is just empty.
        let far = Cursor::read(Some(&format!("7-{}", usize::MAX)), 7).unwrap();
        assert_eq!(far.page("n", &[1], 25, |n| json!(n))["n"], json!([]));
    }
}
