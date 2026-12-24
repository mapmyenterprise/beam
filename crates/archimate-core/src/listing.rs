//! Lists of a model for programs, not for the screen: what the MCP tools of `beam mcp` (story 66) and
//! the REST API of the server (story 65) have in common. Pages with a cursor, type names as people
//! write them, search within a folder, and the contents of a view as one flat list. How an entry
//! looks is up to each of them.

use serde_json::Value;

use crate::index::Indexed;
use crate::model::{Connection, Diagram, DiagramObject};
use crate::query::{search_indexed, Hit, SearchQuery};
use crate::{catalog, rules};

/// Where the next page begins. It holds the version of the model it was made for, because the
/// positions in a changed model are others.
#[derive(Debug, Clone, Copy)]
pub struct Cursor {
    version: u64,
    from: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorError {
    /// Made for another state of the model.
    Stale,
    /// No cursor at all.
    Malformed,
}

/// The entries of one page.
#[derive(Debug)]
pub struct Page {
    pub entries: Vec<Value>,
    /// Entries on all pages.
    pub total: usize,
    /// The cursor of the next page; `None` on the last.
    pub next: Option<String>,
}

impl Cursor {
    /// The cursor a client sent, or the beginning.
    pub fn read(text: Option<&str>, version: u64) -> Result<Cursor, CursorError> {
        let Some(text) = text else { return Ok(Cursor { version, from: 0 }) };
        let parsed = text.split_once('-').and_then(|(v, from)| Some((v.parse::<u64>().ok()?, from.parse::<usize>().ok()?)));
        match parsed {
            Some((v, from)) if v == version => Ok(Cursor { version, from }),
            Some(_) => Err(CursorError::Stale),
            None => Err(CursorError::Malformed),
        }
    }

    /// One page of `items`: full with `limit` entries or `bytes` of JSON, but never empty while there
    /// is more. Entries are only built for the page.
    pub fn page<T>(self, items: &[T], limit: usize, bytes: usize, show: impl Fn(&T) -> Value) -> Page {
        let mut entries = Vec::new();
        let mut size = 0;
        for item in items.iter().skip(self.from).take(limit) {
            let value = show(item);
            size += value.to_string().len();
            if size > bytes && !entries.is_empty() {
                break;
            }
            entries.push(value);
        }
        let next = self.from.saturating_add(entries.len());
        Page { entries, total: items.len(), next: (next < items.len()).then(|| format!("{}-{next}", self.version)) }
    }
}

/// `Serving` or `servingrelationship`, `BusinessActor`: the type's full name. If there is none: the
/// types that contain `name`.
pub fn concept_type(name: &str) -> Result<&'static str, Vec<&'static str>> {
    let known = || catalog::element_types().map(|t| t.kind).chain(rules::RELATIONSHIPS.iter().copied());
    let long = format!("{name}Relationship");
    known()
        .find(|k| k.eq_ignore_ascii_case(name) || k.eq_ignore_ascii_case(&long))
        .ok_or_else(|| known().filter(|k| !name.is_empty() && k.to_lowercase().contains(&name.to_lowercase())).collect())
}

/// [`search_indexed`], and of that only the type `kind`, and only what is in `folder` or a folder in it.
pub fn search_within(at: Indexed, query: &SearchQuery, kind: Option<&str>, folder: Option<&str>) -> Vec<Hit> {
    let mut hits = search_indexed(at, query);
    hits.retain(|h| kind.is_none_or(|k| k == h.kind));
    if let Some(folder) = folder {
        hits.retain(|h| at.folder_path(&h.id).iter().any(|f| f.common.id == folder));
    }
    hits
}

/// Something on a view.
pub enum OnView<'a> {
    /// A figure and the id of the figure it is inside.
    Figure(&'a DiagramObject, Option<&'a str>),
    Connection(&'a Connection),
}

/// Everything on a view: the figures, each before those inside it, then the connections.
pub fn view_contents(view: &Diagram) -> Vec<OnView<'_>> {
    fn walk<'a>(list: &'a [DiagramObject], parent: Option<&'a str>, figures: &mut Vec<OnView<'a>>, connections: &mut Vec<OnView<'a>>) {
        for o in list {
            figures.push(OnView::Figure(o, parent));
            connections.extend(o.source_connections.iter().map(OnView::Connection));
            walk(&o.children, Some(&o.common.id), figures, connections);
        }
    }
    let (mut all, mut connections) = (Vec::new(), Vec::new());
    walk(&view.children, None, &mut all, &mut connections);
    all.append(&mut connections);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const BYTES: usize = 20_000;

    #[test]
    fn a_page_ends_after_enough_entries_or_enough_text() {
        let start = Cursor::read(None, 7).unwrap();
        let numbers: Vec<usize> = (0..60).collect();
        let page = start.page(&numbers, 25, BYTES, |n| json!(n));
        assert_eq!((page.entries.len(), page.total, page.next.as_deref()), (25, 60, Some("7-25")));
        let last = Cursor::read(Some("7-50"), 7).unwrap().page(&numbers, 25, BYTES, |n| json!(n));
        assert_eq!((last.entries.len(), last.next), (10, None));

        let long = start.page(&numbers, 60, BYTES, |_| json!("x".repeat(9_000)));
        assert_eq!((long.entries.len(), long.next.as_deref()), (2, Some("7-2")));
        // One entry always comes, or nobody would get past it.
        assert_eq!(start.page(&numbers, 60, BYTES, |_| json!("x".repeat(90_000))).entries.len(), 1);
    }

    #[test]
    fn a_cursor_of_another_model_or_none_at_all_is_refused() {
        assert_eq!(Cursor::read(Some("6-0"), 7).unwrap_err(), CursorError::Stale);
        for wrong in ["7", "7--1", "", "7-99999999999999999999999"] {
            assert_eq!(Cursor::read(Some(wrong), 7).unwrap_err(), CursorError::Malformed, "{wrong}");
        }
        // Beyond the end is just empty.
        let far = Cursor::read(Some(&format!("7-{}", usize::MAX)), 7).unwrap();
        assert!(far.page(&[1], 25, BYTES, |n| json!(n)).entries.is_empty());
    }

    #[test]
    fn types_are_found_as_people_write_them() {
        assert_eq!(concept_type("businessactor"), Ok("BusinessActor"));
        assert_eq!(concept_type("Serving"), Ok("ServingRelationship"));
        assert!(concept_type("actor").unwrap_err().contains(&"BusinessActor"));
        assert_eq!(concept_type(""), Err(vec![]));
    }
}
