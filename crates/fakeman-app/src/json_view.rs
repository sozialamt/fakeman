//! Formatting and syntax colouring for JSON shown in the app: response
//! bodies, sent payloads and the body preview.
//!
//! Both the tokenizer and the re-indenter are tolerant, so a body that was
//! cut off mid-document still gets formatted and coloured as far as it goes.

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::{HighlightStyle, SharedString, StyledText};
use serde_json::Value;

use crate::theme::Tokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonToken {
    Key,
    String,
    Number,
    /// `true`, `false` and `null`.
    Literal,
    Punctuation,
}

/// Text for display with the coloured spans of its JSON tokens. Text that
/// is not JSON has no spans and is shown plain.
#[derive(Debug, Clone, PartialEq)]
pub struct Highlighted {
    pub text: SharedString,
    pub spans: Arc<[(Range<usize>, JsonToken)]>,
}

impl Highlighted {
    pub fn plain(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            spans: Arc::from([]),
        }
    }

    /// Formats `text` as JSON with two-space indentation and colours it.
    /// Valid JSON is pretty-printed exactly. Text that only looks like JSON
    /// (an object or array, for example one cut off) is re-indented token by
    /// token. Anything else stays as it is, uncoloured.
    pub fn format(text: &str) -> Self {
        if let Ok(value) = serde_json::from_str::<Value>(text)
            && let Ok(pretty) = serde_json::to_string_pretty(&value)
        {
            return Self::json(pretty);
        }
        if looks_like_json(text) {
            Self::json(reindent(text))
        } else {
            Self::plain(text.to_owned())
        }
    }

    fn json(text: String) -> Self {
        let spans = tokenize(&text).into();
        Self {
            text: text.into(),
            spans,
        }
    }

    /// Adds a plain note, such as a cut-off notice, after the text.
    pub fn with_note(mut self, note: &str) -> Self {
        self.text = format!("{}{note}", self.text).into();
        self
    }

    /// Puts `heading` and a blank line before the text, keeping its colours.
    pub fn with_heading(self, heading: &str) -> Self {
        if self.text.is_empty() {
            return Self::plain(heading.to_owned());
        }
        let shift = heading.len() + 2;
        Self {
            text: format!("{heading}\n\n{}", self.text).into(),
            spans: self
                .spans
                .iter()
                .map(|(range, token)| (range.start + shift..range.end + shift, *token))
                .collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The text as an element, coloured with the theme's JSON colours.
    pub fn element(&self, t: &Tokens) -> StyledText {
        StyledText::new(self.text.clone()).with_highlights(self.spans.iter().map(
            |(range, token)| {
                let color = match token {
                    JsonToken::Key => t.json_key,
                    JsonToken::String => t.json_string,
                    JsonToken::Number => t.json_number,
                    JsonToken::Literal => t.json_literal,
                    JsonToken::Punctuation => t.text_muted,
                };
                (
                    range.clone(),
                    HighlightStyle {
                        color: Some(color),
                        ..Default::default()
                    },
                )
            },
        ))
    }
}

fn looks_like_json(text: &str) -> bool {
    matches!(text.trim_start().as_bytes().first(), Some(b'{' | b'['))
}

/// Byte ranges of the JSON tokens in `text`. Whitespace and anything that is
/// not a JSON token are left out. A string followed by `:` is a key.
pub fn tokenize(text: &str) -> Vec<(Range<usize>, JsonToken)> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let token = match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    match bytes[i] {
                        b'\\' => i += 2,
                        b'"' => {
                            i += 1;
                            break;
                        }
                        _ => i += 1,
                    }
                }
                i = i.min(bytes.len());
                let next = bytes[i..].iter().find(|b| !b.is_ascii_whitespace());
                if next == Some(&b':') {
                    JsonToken::Key
                } else {
                    JsonToken::String
                }
            }
            b'{' | b'}' | b'[' | b']' | b':' | b',' => {
                i += 1;
                JsonToken::Punctuation
            }
            b'-' | b'0'..=b'9' => {
                i += 1;
                while i < bytes.len()
                    && matches!(bytes[i], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
                {
                    i += 1;
                }
                JsonToken::Number
            }
            b'a'..=b'z' => {
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                if matches!(&text[start..i], "true" | "false" | "null") {
                    JsonToken::Literal
                } else {
                    continue;
                }
            }
            _ => {
                i += 1;
                continue;
            }
        };
        // A string cut off inside a multi-byte character ends at the text's end.
        let mut end = i;
        while !text.is_char_boundary(end) {
            end += 1;
        }
        i = end;
        spans.push((start..end, token));
    }
    spans
}

/// Re-indents JSON-like text token by token without parsing it, so text
/// that is not valid JSON (for example cut off) still comes out readable.
pub fn reindent(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.extend(std::iter::repeat_n("  ", depth));
    };
    let next_significant = |from: usize| chars[from..].iter().find(|c| !c.is_whitespace());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '{' | '[' => {
                out.push(c);
                let close = if c == '{' { '}' } else { ']' };
                if next_significant(i) == Some(&close) {
                    // An empty container stays on one line.
                    while chars[i] != close {
                        i += 1;
                    }
                    out.push(close);
                    i += 1;
                } else {
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Highlighted, JsonToken, reindent, tokenize};

    fn tokens(text: &str) -> Vec<(&str, JsonToken)> {
        tokenize(text)
            .into_iter()
            .map(|(range, token)| (&text[range], token))
            .collect()
    }

    #[test]
    fn tokens_are_classified() {
        use JsonToken::*;
        assert_eq!(
            tokens(r#"{"a\"b": "x", "n": -1.5e3, "ok": [true, null]}"#),
            [
                ("{", Punctuation),
                (r#""a\"b""#, Key),
                (":", Punctuation),
                (r#""x""#, String),
                (",", Punctuation),
                (r#""n""#, Key),
                (":", Punctuation),
                ("-1.5e3", Number),
                (",", Punctuation),
                (r#""ok""#, Key),
                (":", Punctuation),
                ("[", Punctuation),
                ("true", Literal),
                (",", Punctuation),
                ("null", Literal),
                ("]", Punctuation),
                ("}", Punctuation),
            ]
        );
    }

    #[test]
    fn tokenizing_cut_off_or_unicode_text_stays_on_char_boundaries() {
        // Cut off inside a string, and a backslash before a multi-byte character.
        for text in [r#"{"name": "Jürgen 日本", "cut": "ab日"#, r#"{"a": "x\日"#] {
            for (range, _) in tokenize(text) {
                assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
            }
        }
        assert_eq!(tokens(r#""日本": 1"#)[0], (r#""日本""#, JsonToken::Key));
        assert!(tokens("hello world").is_empty());
    }

    #[test]
    fn valid_json_is_pretty_printed_in_order() {
        let formatted = Highlighted::format(r#"{"b":1,"a":[true,{}]}"#);
        assert_eq!(
            formatted.text.as_ref(),
            "{\n  \"b\": 1,\n  \"a\": [\n    true,\n    {}\n  ]\n}"
        );
        assert!(!formatted.spans.is_empty());
    }

    #[test]
    fn cut_off_json_is_reindented() {
        assert_eq!(
            reindent(r#"{"a":{"b":[1,2],"c":{}},"d":"x, {y}"#),
            "{\n  \"a\": {\n    \"b\": [\n      1,\n      2\n    ],\n    \"c\": {}\n  },\n  \"d\": \"x, {y}"
        );
        let formatted = Highlighted::format(r#"[{"a": 1}, {"b"#);
        assert!(formatted.text.starts_with("[\n  {\n    \"a\": 1\n  },"));
        assert!(!formatted.spans.is_empty());
    }

    #[test]
    fn other_text_is_left_plain() {
        let form = Highlighted::format("a=1&b=two");
        assert_eq!(form.text.as_ref(), "a=1&b=two");
        assert!(form.spans.is_empty());
        let html = Highlighted::format("<html>{}</html>");
        assert!(html.spans.is_empty());
    }

    #[test]
    fn a_heading_shifts_the_colours_with_the_text() {
        let text = Highlighted::format(r#"{"a":1}"#).with_heading("POST http://x/");
        assert!(text.text.starts_with("POST http://x/\n\n{"));
        let key = text
            .spans
            .iter()
            .find(|(_, token)| *token == JsonToken::Key)
            .unwrap();
        assert_eq!(&text.text[key.0.clone()], "\"a\"");
        let bare = Highlighted::plain("").with_heading("GET http://x/?q=1");
        assert_eq!(bare.text.as_ref(), "GET http://x/?q=1");
    }

    #[test]
    fn a_note_is_appended_without_colour() {
        let text = Highlighted::format("[1]").with_note("\n…");
        assert_eq!(text.text.as_ref(), "[\n  1\n]\n…");
        assert!(text.spans.iter().all(|(range, _)| range.end <= 7));
    }
}
