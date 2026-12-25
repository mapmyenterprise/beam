//! Texts from a model in a message: on a terminal, in a log, in an answer to a program or a language model.
//! A name can hold anything, also the control sequences that move the cursor, recolour or retitle a
//! terminal, or turn the reading direction round.

use serde::Serialize;

/// Not for a terminal: control characters, and the marks that change the direction of what follows.
fn hidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{2028}' | '\u{2029}')
}

/// A text on one line.
pub fn line(text: &str) -> String {
    text.chars().map(|c| if hidden(c) { ' ' } else { c }).collect()
}

/// A message that may have several lines.
pub fn lines(text: &str) -> String {
    text.chars().map(|c| if c != '\n' && hidden(c) { ' ' } else { c }).collect()
}

/// A name in quotes, or what stands for a missing one.
pub fn name(name: Option<&str>) -> String {
    match name {
        Some(n) if !n.is_empty() => format!("\"{}\"", line(n)),
        _ => "(no name)".into(),
    }
}

/// At most `max` characters, with `…` for the rest.
pub fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_string(),
    }
}

/// The name a serde enum has in JSON, for the readable output.
pub fn word(value: &impl Serialize) -> String {
    let camel = serde_json::to_value(value).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    camel.chars().flat_map(|c| if c.is_uppercase() { vec![' ', c.to_ascii_lowercase()] } else { vec![c] }).collect()
}

/// `1 element`, `2 elements`.
pub fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_control_the_terminal() {
        assert_eq!(line("a\u{1b}[31mb\r\nc\u{202E}d"), "a [31mb  c d");
        assert_eq!(lines("a\nb\u{7}"), "a\nb ");
        assert_eq!(clip("äöü", 2), "äö…");
        assert_eq!(clip("äöü", 3), "äöü");
    }
}
