//! Minimal XML tree on top of quick-xml.
//!
//! The typed model in [`crate::model`] is built from this tree, and anything the typed model
//! does not understand is kept as raw [`Node`]s so a load/save round trip loses nothing.

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use crate::Error;

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Node {
    /// Qualified name as written, e.g. `archimate:model`, `element`.
    pub name: String,
    /// Attributes in document order, values unescaped.
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    /// Concatenated text content (unescaped). Archi only uses text in leaf elements
    /// such as `<documentation>` and `<purpose>`.
    pub text: String,
}

impl Node {
    pub fn new(name: impl Into<String>) -> Self {
        Node { name: name.into(), ..Default::default() }
    }

    pub fn attr(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn set_attr(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let key = key.into();
        let value = value.into();
        match self.attrs.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => self.attrs.push((key, value)),
        }
    }

    /// Builder-style variant of [`Node::set_attr`] that skips `None`.
    pub fn with_attr(mut self, key: &str, value: Option<&str>) -> Self {
        if let Some(v) = value {
            self.set_attr(key, v);
        }
        self
    }
}

fn read_start(e: &BytesStart) -> Result<Node, Error> {
    let mut node = Node::new(String::from_utf8_lossy(e.name().as_ref()).into_owned());
    for attr in e.attributes() {
        let attr = attr.map_err(|err| Error::Xml(err.to_string()))?;
        let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
        let value = attr.unescape_value().map_err(|err| Error::Xml(err.to_string()))?;
        node.attrs.push((key, value.into_owned()));
    }
    Ok(node)
}

/// Elements inside each other a file may have. Reading, comparing and drawing walk the tree with one
/// call per level: a crafted file must end in a message, not at the end of the stack.
const MAX_DEPTH: usize = 256;

/// Parse a document and return its root element.
pub fn parse(input: &str) -> Result<Node, Error> {
    let mut reader = Reader::from_str(input);
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<Node> = None;

    loop {
        match reader.read_event().map_err(|e| Error::Xml(e.to_string()))? {
            Event::Start(_) if stack.len() >= MAX_DEPTH => return Err(Error::Xml(format!("more than {MAX_DEPTH} elements inside each other"))),
            Event::Start(e) => stack.push(read_start(&e)?),
            Event::Empty(e) => {
                let node = read_start(&e)?;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(node),
                    None => root = Some(node),
                }
            }
            Event::End(_) => {
                let mut node = stack.pop().ok_or_else(|| Error::Xml("unbalanced end tag".into()))?;
                // Drop pretty-printing whitespace between child elements.
                if node.text.trim().is_empty() && (!node.children.is_empty() || node.text.contains('\n')) {
                    node.text.clear();
                }
                match stack.last_mut() {
                    Some(parent) => parent.children.push(node),
                    None => root = Some(node),
                }
            }
            Event::Text(t) => {
                if let Some(cur) = stack.last_mut() {
                    // XML 1.0 §2.11: normalise literal line breaks before unescaping, so an
                    // escaped `&#xD;` still survives as a real CR.
                    let raw = String::from_utf8_lossy(&t).replace("\r\n", "\n").replace('\r', "\n");
                    let text = quick_xml::escape::unescape(&raw).map_err(|e| Error::Xml(e.to_string()))?;
                    cur.text.push_str(&text);
                }
            }
            Event::CData(t) => {
                if let Some(cur) = stack.last_mut() {
                    cur.text.push_str(&String::from_utf8_lossy(&t));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err(Error::Xml("unexpected end of document".into()));
    }
    root.ok_or_else(|| Error::Xml("document has no root element".into()))
}

fn escape(s: &str, attr: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attr => out.push_str("&quot;"),
            // Line breaks inside attributes would be normalised to spaces by any XML parser.
            '\r' if attr => out.push_str("&#xD;"),
            '\n' if attr => out.push_str("&#xA;"),
            '\t' if attr => out.push_str("&#x9;"),
            '\r' => out.push_str("&#xD;"),
            // XML 1.0 has no place for these, not even escaped: Archi cannot open a file with one, and
            // filters them out of its text fields (`UIUtils.applyInvalidCharacterFilter`). They come
            // with text pasted from other programs.
            '\u{0}'..='\u{8}' | '\u{B}' | '\u{C}' | '\u{E}'..='\u{1F}' | '\u{FFFE}' | '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

fn write_node(node: &Node, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    out.push_str(&indent);
    out.push('<');
    out.push_str(&node.name);
    for (k, v) in &node.attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        out.push_str(&escape(v, true));
        out.push('"');
    }
    if node.children.is_empty() && node.text.is_empty() {
        out.push_str("/>\n");
        return;
    }
    out.push('>');
    if node.children.is_empty() {
        out.push_str(&escape(&node.text, false));
    } else {
        out.push('\n');
        for child in &node.children {
            write_node(child, depth + 1, out);
        }
        out.push_str(&indent);
    }
    out.push_str("</");
    out.push_str(&node.name);
    out.push_str(">\n");
}

/// One element as text, for showing it.
pub(crate) fn fragment(node: &Node) -> String {
    let mut out = String::new();
    write_node(node, 0, &mut out);
    out.truncate(out.trim_end().len());
    out
}

/// Serialise with an XML declaration and two-space indentation, the way Archi writes files.
pub fn write(root: &Node) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    write_node(root, 0, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_survive_round_trip() {
        let mut n = Node::new("a");
        n.set_attr("name", "Tech & \"Physical\"\nline2");
        n.text = "<doc> & more".into();
        let back = parse(&write(&n)).unwrap();
        assert_eq!(back, n);
    }

    #[test]
    fn a_file_nested_without_end_is_refused() {
        let nested = |n: usize| format!("{}{}", "<a>".repeat(n), "</a>".repeat(n));
        assert!(parse(&nested(MAX_DEPTH)).is_ok());
        assert!(parse(&nested(1_000_000)).unwrap_err().to_string().contains("inside each other"));
    }

    #[test]
    fn characters_xml_does_not_allow_are_not_written() {
        let mut n = Node::new("a");
        n.set_attr("name", "Line\u{B}break\u{0}\ttab");
        n.text = "a\u{1}b\u{1F}c\u{FFFF}\nd \u{85}\u{10FFFF}".into();
        let back = parse(&write(&n)).unwrap();
        assert_eq!(back.attr("name"), Some("Linebreak\ttab"));
        assert_eq!(back.text, "abc\nd \u{85}\u{10FFFF}");
    }
}
