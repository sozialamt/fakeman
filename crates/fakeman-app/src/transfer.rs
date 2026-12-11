//! The JSON file format for importing and exporting endpoints.
//!
//! An export is `{"fakeman": 1, "endpoints": [...]}` with each endpoint in
//! the core `Endpoint` shape minus its database id. Import also accepts a
//! bare array of endpoints or a single endpoint object, such as the runner's
//! `examples/endpoint.json`. Ids in the file are ignored.

use anyhow::{Context as _, Result, bail};
use fakeman_core::{Endpoint, EndpointId};
use serde_json::{Map, Value, json};

/// The format version written by this build.
pub const FORMAT_VERSION: u64 = 1;

pub const DEFAULT_FILE_NAME: &str = "fakeman-endpoints.json";

pub fn to_json(endpoints: &[Endpoint]) -> Result<String> {
    let endpoints = endpoints
        .iter()
        .map(|endpoint| {
            let mut value = serde_json::to_value(endpoint)?;
            if let Value::Object(map) = &mut value {
                map.remove("id");
            }
            Ok(value)
        })
        .collect::<Result<Vec<_>, serde_json::Error>>()?;
    let file = json!({ "fakeman": FORMAT_VERSION, "endpoints": endpoints });
    Ok(serde_json::to_string_pretty(&file)?)
}

pub fn from_json(text: &str) -> Result<Vec<Endpoint>> {
    let value: Value = serde_json::from_str(text).context("the file is not valid JSON")?;
    let items = match value {
        Value::Array(items) => items,
        Value::Object(mut map) if map.contains_key("endpoints") => {
            let version = map.get("fakeman").and_then(Value::as_u64).unwrap_or(1);
            if version > FORMAT_VERSION {
                bail!("the file was made by a newer version of fakeman (format {version})");
            }
            match map.remove("endpoints") {
                Some(Value::Array(items)) => items,
                _ => bail!("`endpoints` must be a list"),
            }
        }
        Value::Object(map) => vec![Value::Object(map)],
        _ => bail!("expected an endpoint, a list of endpoints or a fakeman export"),
    };
    items
        .into_iter()
        .enumerate()
        .map(|(ix, item)| endpoint(item).with_context(|| format!("endpoint {}", ix + 1)))
        .collect()
}

fn endpoint(item: Value) -> Result<Endpoint> {
    let Value::Object(mut map) = item else {
        bail!("expected an object");
    };
    map.insert("id".into(), json!(0));
    fill_defaults(&mut map);
    let mut endpoint: Endpoint = serde_json::from_value(Value::Object(map))?;
    endpoint.id = EndpointId(0);
    endpoint.run.count = endpoint.run.count.max(1);
    if endpoint.name.trim().is_empty() {
        endpoint.name = crate::state::NEW_ENDPOINT_NAME.to_owned();
    }
    Ok(endpoint)
}

/// Lets hand-written files leave out everything but a name and fields.
fn fill_defaults(map: &mut Map<String, Value>) {
    let defaults = [
        ("method", json!("POST")),
        ("url", json!("")),
        ("body_format", json!("json")),
        ("headers", json!([])),
        ("fields", json!([])),
        ("run", json!({ "count": 1, "delay_ms": 0 })),
    ];
    for (key, value) in defaults {
        map.entry(key).or_insert(value);
    }
    // Accept `"get"` as well as `"GET"` in hand-written files.
    if let Some(Value::String(method)) = map.get_mut("method") {
        *method = method.trim().to_ascii_uppercase();
    }
}

#[cfg(test)]
mod tests {
    use fakeman_core::{BodyFormat, Endpoint, EndpointId, Field, GeneratorRef, Header};
    use fakeman_core::{Locale, Method, RunSettings};

    use super::{from_json, to_json};

    fn sample(id: i64, name: &str) -> Endpoint {
        Endpoint {
            id: EndpointId(id),
            name: name.into(),
            method: Method::Put,
            url: "http://localhost:8080/users".into(),
            body_format: BodyFormat::FormUrlEncoded,
            headers: vec![Header {
                key: "X-Test".into(),
                value: "1".into(),
                enabled: false,
            }],
            fields: vec![Field {
                name: "firstname".into(),
                generator: GeneratorRef::new("person.firstName"),
                enabled: true,
            }],
            query: vec![Field {
                name: "page".into(),
                generator: GeneratorRef::new("number.int"),
                enabled: false,
            }],
            run: RunSettings {
                count: 10,
                delay_ms: 500,
            },
            locale: Locale::FrFr,
        }
    }

    #[test]
    fn an_export_imports_back_without_ids() {
        let endpoints = vec![sample(4, "Create user"), sample(9, "Signup")];
        let text = to_json(&endpoints).unwrap();
        assert!(!text.contains("\"id\""));
        let imported = from_json(&text).unwrap();
        let expected: Vec<_> = endpoints
            .into_iter()
            .map(|e| Endpoint {
                id: EndpointId(0),
                ..e
            })
            .collect();
        assert_eq!(imported, expected);
    }

    #[test]
    fn a_single_endpoint_or_a_bare_list_imports() {
        let example = include_str!("../../fakeman-core/examples/endpoint.json");
        let imported = from_json(example).unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].name, "Create user");
        assert_eq!(imported[0].fields.len(), 5);

        let minimal = r#"[{"name": "Bare", "fields": []}, {"name": " ", "method": "get"}]"#;
        let imported = from_json(minimal).unwrap();
        assert_eq!(imported[0].url, "");
        assert_eq!(imported[0].method, Method::Post);
        assert!(imported[0].query.is_empty());
        assert_eq!(imported[1].method, Method::Get);
        assert_eq!(imported[0].run.count, 1);
        assert_eq!(imported[0].locale, Locale::En);
        assert_eq!(imported[1].name, "New endpoint");
    }

    #[test]
    fn bad_files_are_rejected_with_a_reason() {
        let error = |text: &str| format!("{:#}", from_json(text).unwrap_err());
        assert!(error("nope").contains("not valid JSON"));
        assert!(error(r#"{"fakeman": 99, "endpoints": []}"#).contains("newer version"));
        assert!(error(r#"[{"name": "x", "body_format": "xml"}]"#).contains("endpoint 1"));
        assert!(error("42").contains("expected an endpoint"));
    }
}
