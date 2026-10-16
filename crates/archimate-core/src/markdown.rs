//! Markdown to plain text as Archi does it (`com.archimatetool.markdown.MarkdownConverter.toText`,
//! knowledge/archi-internals/labels.md §6): commonmark-java 0.30's `TextContentRenderer` with
//! `LineBreakRendering.SEPARATE_BLOCKS`, the autolink, ins, strikethrough and tables extensions, and
//! Archi's own node renderer (a link prints its destination only, HTML prints nothing).
//!
//! pulldown-cmark parses (CommonMark plus GFM tables and strikethrough); the writer below follows
//! commonmark-java's `TextContentWriter` and `CoreTextContentNodeRenderer`.
//! Not ported: the autolink extension's bare `www.` and e-mail links (Archi prints them as
//! `http://www…` and `mailto:…`); bare `http(s)://` URLs print the same either way.

use fancy_regex::Regex;
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

/// `TextContentWriter`: block separators are written lazily, before the next text, so the result
/// never ends with one.
struct Writer {
    buf: String,
    separator: Option<&'static str>,
    tight: Vec<bool>,
    /// Inline text since the last block end. A tight list item has no paragraph node in
    /// pulldown-cmark, so its implicit paragraph ends when the next block starts.
    inline: bool,
}

impl Writer {
    fn flush(&mut self) {
        if let Some(s) = self.separator.take() {
            self.buf.push_str(s);
        }
    }
    fn write(&mut self, s: &str) {
        self.flush();
        self.buf.push_str(s);
    }
    fn text(&mut self, s: &str) {
        self.write(s);
        self.inline = true;
    }
    fn whitespace(&mut self) {
        if !self.buf.is_empty() && !self.buf.ends_with(' ') {
            self.write(" ");
        }
    }
    fn colon(&mut self) {
        if !self.buf.is_empty() && !self.buf.ends_with(':') {
            self.write(":");
        }
    }
    fn line(&mut self) {
        if !self.buf.is_empty() && !self.buf.ends_with('\n') {
            self.write("\n");
        }
    }
    fn block(&mut self) {
        self.separator = Some(if self.tight.last() == Some(&true) { "\n" } else { "\n\n" });
        self.inline = false;
    }
    /// A block starts: end the implicit paragraph of a tight list item first.
    fn start_block(&mut self) {
        if self.inline {
            self.block();
        }
    }
}

/// `BulletListHolder` / `OrderedListHolder`.
struct List {
    indent: String,
    bullet: Option<char>,
    counter: u64,
    delimiter: char,
}

/// Archi's `MarkdownConverter.toText`: blank input is returned unchanged.
pub fn to_text(md: &str) -> String {
    if md.trim().is_empty() {
        return md.to_string();
    }
    static INS: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    // The ins extension (`++text++`); pulldown-cmark has none, so it is applied to plain text runs.
    let ins = INS.get_or_init(|| Regex::new(r"\+\+(?=\S)(.+?)(?<=\S)\+\+").expect("ins pattern"));

    let events: Vec<(Event, std::ops::Range<usize>)> = Parser::new_ext(md, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH).into_offset_iter().collect();
    let mut w = Writer { buf: String::new(), separator: None, tight: Vec::new(), inline: false };
    let mut lists: Vec<List> = Vec::new();
    let mut first_cell = true;
    let mut i = 0;
    while i < events.len() {
        let (event, range) = &events[i];
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph | Tag::Heading { .. } => w.start_block(),
                Tag::BlockQuote(_) => {
                    w.start_block();
                    w.write("«");
                }
                Tag::CodeBlock(_) => {
                    w.start_block();
                    let mut literal = String::new();
                    i += 1;
                    while let Some((Event::Text(t), _)) = events.get(i) {
                        literal.push_str(t);
                        i += 1;
                    }
                    let literal = literal.strip_suffix('\n').unwrap_or(&literal);
                    w.write(literal);
                    w.block();
                }
                Tag::HtmlBlock => {
                    // Archi's renderer prints nothing for an HTML block.
                    w.start_block();
                    while !matches!(events.get(i), Some((Event::End(TagEnd::HtmlBlock), _)) | None) {
                        i += 1;
                    }
                }
                Tag::List(start) => {
                    w.start_block();
                    w.tight.push(is_tight(&events, i));
                    let indent = lists.last().map_or(String::new(), |l| format!("{}  ", l.indent));
                    lists.push(List { indent, bullet: if start.is_none() { Some('-') } else { None }, counter: start.unwrap_or(1), delimiter: '.' });
                }
                Tag::Item => {
                    // The marker as written in the source ("-", "*", "+"; "." or ")").
                    let src = md[range.clone()].trim_start();
                    if let Some(l) = lists.last_mut() {
                        let prefix = match l.bullet {
                            Some(_) => {
                                let m = src.chars().next().filter(|c| matches!(c, '-' | '*' | '+')).unwrap_or('-');
                                l.bullet = Some(m);
                                format!("{}{m} ", l.indent)
                            }
                            None => {
                                l.delimiter = src.trim_start_matches(|c: char| c.is_ascii_digit()).chars().next().filter(|c| *c == ')').unwrap_or('.');
                                format!("{}{}{} ", l.indent, l.counter, l.delimiter)
                            }
                        };
                        w.write(&prefix);
                    }
                }
                Tag::Strikethrough => w.text("/"),
                Tag::Link { link_type, dest_url, .. } => {
                    // Archi: the destination only, the link text is dropped.
                    let dest = if *link_type == LinkType::Email { format!("mailto:{dest_url}") } else { dest_url.to_string() };
                    if !dest.is_empty() {
                        w.text(&dest);
                    }
                    let mut depth = 0;
                    loop {
                        i += 1;
                        match events.get(i) {
                            Some((Event::Start(Tag::Link { .. }), _)) => depth += 1,
                            Some((Event::End(TagEnd::Link), _)) if depth == 0 => break,
                            Some((Event::End(TagEnd::Link), _)) => depth -= 1,
                            None => break,
                            _ => {}
                        }
                    }
                }
                Tag::Image { .. } => {
                    // `writeLink`: "alt" (title: destination); the parts follow at the end tag.
                    if !matches!(events.get(i + 1), Some((Event::End(TagEnd::Image), _))) {
                        w.text("\"");
                    }
                }
                Tag::Table(_) => {
                    w.start_block();
                    w.tight.push(true);
                }
                Tag::TableHead | Tag::TableRow => first_cell = true,
                Tag::TableCell => {
                    if !first_cell {
                        w.write("|");
                        w.whitespace();
                    }
                    first_cell = false;
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph | TagEnd::Heading(_) => w.block(),
                TagEnd::BlockQuote(_) => {
                    w.separator = None;
                    w.write("»");
                    w.block();
                }
                TagEnd::List(_) => {
                    w.tight.pop();
                    lists.pop();
                    w.block();
                }
                TagEnd::Item => {
                    w.block();
                    if let Some(l) = lists.last_mut() {
                        l.counter += 1;
                    }
                }
                TagEnd::Strikethrough => w.text("/"),
                TagEnd::Image => {
                    let Some((Event::Start(Tag::Image { dest_url, title, .. }), _)) =
                        events[..i].iter().rev().find(|(e, _)| matches!(e, Event::Start(Tag::Image { .. })))
                    else {
                        unreachable!()
                    };
                    let has_child = !matches!(events.get(i - 1), Some((Event::Start(Tag::Image { .. }), _)));
                    let has_title = !title.is_empty() && title != dest_url;
                    let has_dest = !dest_url.is_empty();
                    if has_child {
                        w.text("\"");
                        if has_title || has_dest {
                            w.whitespace();
                            w.write("(");
                        }
                    }
                    if has_title {
                        w.text(title);
                        if has_dest {
                            w.colon();
                            w.whitespace();
                        }
                    }
                    if has_dest {
                        w.text(dest_url);
                    }
                    if has_child && (has_title || has_dest) {
                        w.write(")");
                    }
                }
                TagEnd::Table => {
                    w.tight.pop();
                    w.block();
                }
                TagEnd::TableHead | TagEnd::TableRow => w.block(),
                _ => {}
            },
            Event::Text(t) => {
                if t.contains("++") {
                    w.text(&ins.replace_all(t, "$1"));
                } else {
                    w.text(t);
                }
            }
            Event::Code(c) => w.text(&format!("\"{c}\"")),
            Event::SoftBreak | Event::HardBreak => w.line(),
            Event::Rule => {
                w.start_block();
                w.write("***");
                w.block();
            }
            // Archi's renderer: inline HTML tags print nothing (the text between them stays).
            Event::Html(_) | Event::InlineHtml(_) => {}
            _ => {}
        }
        i += 1;
    }
    w.buf
}

/// A list is tight unless one of its own items holds a paragraph (pulldown-cmark leaves the
/// paragraph nodes out of tight lists).
fn is_tight(events: &[(Event, std::ops::Range<usize>)], start: usize) -> bool {
    let mut depth = 0;
    for (e, _) in &events[start + 1..] {
        match e {
            Event::Start(Tag::List(_)) => depth += 1,
            Event::End(TagEnd::List(_)) if depth == 0 => return true,
            Event::End(TagEnd::List(_)) => depth -= 1,
            Event::Start(Tag::Paragraph) if depth == 0 => return false,
            _ => {}
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::to_text;

    #[test]
    fn plain_text_and_blank() {
        assert_eq!(to_text("First line\nSecond line\n\nAfter a blank line"), "First line\nSecond line\n\nAfter a blank line");
        assert_eq!(to_text("   "), "   ");
        assert_eq!(to_text("  padded  \n"), "padded");
    }
}
