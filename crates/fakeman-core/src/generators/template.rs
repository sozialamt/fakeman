//! Text templates: literal text with `{{generator.key}}` placeholders, each replaced by a
//! value from that generator, as in `{{person.firstName}}-{{number.int}}`.
//!
//! A placeholder may set parameters after the key as `name=value` pairs separated by spaces:
//! `{{number.int min=1000 max=9999}}`. A value is read as JSON when it parses as JSON
//! (`5`, `true`, `"two words"`) and as plain text otherwise (`abc`). A `{{` without a
//! closing `}}` is an error; a lone `{` or `}` is literal text.

use serde_json::{Map, Value};

use super::{GeneratorDef, ParamIssue, Params, lookup};
use crate::rng::GenContext;

/// The key of the template generator. Templates may not nest, so this key is not
/// allowed inside a placeholder.
pub const KEY: &str = "template.string";

pub const DEFAULT: &str = "{{person.firstName}}-{{number.int min=1 max=999}}";

/// A parsed template.
#[derive(Debug)]
enum Part<'a> {
    Text(&'a str),
    Placeholder {
        def: &'static GeneratorDef,
        params: Params,
    },
}

/// Parses `text`, checking every placeholder's key and parameters.
fn parse(text: &str) -> Result<Vec<Part<'_>>, String> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        if start > 0 {
            parts.push(Part::Text(&rest[..start]));
        }
        let inner_start = start + 2;
        let Some(len) = rest[inner_start..].find("}}") else {
            return Err("has a `{{` without a closing `}}`".into());
        };
        parts.push(placeholder(rest[inner_start..inner_start + len].trim())?);
        rest = &rest[inner_start + len + 2..];
    }
    if !rest.is_empty() {
        parts.push(Part::Text(rest));
    }
    Ok(parts)
}

fn placeholder(inner: &str) -> Result<Part<'static>, String> {
    let mut words = split_words(inner)?.into_iter();
    let Some(key) = words.next() else {
        return Err("has an empty `{{}}`".into());
    };
    if key == KEY {
        return Err("cannot contain another template".into());
    }
    let def = lookup(&key).map_err(|_| format!("uses unknown generator `{key}`"))?;
    let mut given = Map::new();
    for word in words {
        let Some((name, value)) = word.split_once('=') else {
            return Err(format!(
                "`{word}` in `{{{{{key}}}}}` must look like name=value"
            ));
        };
        if !def.params.iter().any(|param| param.name == name) {
            return Err(format!("`{key}` has no parameter `{name}`"));
        }
        let value = serde_json::from_str(value).unwrap_or_else(|_| Value::from(value));
        given.insert(name.to_owned(), value);
    }
    let params = def
        .resolve_params(&Value::Object(given))
        .map_err(|error| format!("{{{{{key}}}}}: {error}"))?;
    Ok(Part::Placeholder { def, params })
}

/// Splits on whitespace, keeping double-quoted runs (with `\"` escapes) in one word.
fn split_words(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.push(c);
            }
            '\\' if quoted => {
                word.push(c);
                word.extend(chars.next());
            }
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if quoted {
        return Err("has an unclosed `\"`".into());
    }
    if !word.is_empty() {
        words.push(word);
    }
    Ok(words)
}

/// The `check` of the template generator.
pub fn check(params: &Params) -> Result<(), ParamIssue> {
    parse(params.str("template"))
        .map(drop)
        .map_err(|reason| ParamIssue {
            param: "template",
            reason,
        })
}

/// The `generate` of the template generator. Placeholder values are inserted as text;
/// `null` inserts nothing.
pub fn generate(params: &Params, ctx: &mut GenContext) -> Value {
    // `check` has already accepted the template, so parsing cannot fail here.
    let parts = parse(params.str("template")).unwrap_or_default();
    let mut out = String::new();
    for part in parts {
        match part {
            Part::Text(text) => out.push_str(text),
            Part::Placeholder { def, params } => match (def.generate)(&params, ctx) {
                Value::String(text) => out.push_str(&text),
                Value::Null => {}
                value => out.push_str(&value.to_string()),
            },
        }
    }
    Value::String(out)
}
