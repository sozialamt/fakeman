//! Domain types shared by the store, the runner and the UI.

use serde::{Deserialize, Serialize};

use crate::locale::Locale;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EndpointId(pub i64);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Endpoint {
    pub id: EndpointId,
    pub name: String,
    pub method: Method,
    pub url: String,
    pub body_format: BodyFormat,
    pub headers: Vec<Header>,
    pub fields: Vec<Field>,
    /// Query parameters, generated like fields and appended to the URL.
    /// Missing in files from before query parameters existed.
    #[serde(default)]
    pub query: Vec<Field>,
    pub run: RunSettings,
    /// The locale generators use. Missing in files from before locales existed.
    #[serde(default)]
    pub locale: Locale,
}

/// HTTP method. Stored and serialised as its upper-case name, such as `POST`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    Get,
    #[default]
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    pub const ALL: [Method; 5] = [
        Method::Get,
        Method::Post,
        Method::Put,
        Method::Patch,
        Method::Delete,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }
    }

    /// Parses a stored method name, ignoring case.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|method| method.as_str().eq_ignore_ascii_case(name.trim()))
    }

    /// Whether a request with this method carries the generated body. GET never does.
    /// DELETE does only when it has enabled fields, since most servers ignore its body.
    pub fn sends_body(self, fields: &[Field]) -> bool {
        match self {
            Method::Get => false,
            Method::Delete => fields.iter().any(|field| field.enabled),
            Method::Post | Method::Put | Method::Patch => true,
        }
    }
}

/// How the generated body is encoded. Serialised as `json` / `form`, matching the database.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyFormat {
    #[default]
    Json,
    #[serde(rename = "form")]
    FormUrlEncoded,
}

impl BodyFormat {
    pub fn default_content_type(self) -> &'static str {
        match self {
            BodyFormat::Json => "application/json",
            BodyFormat::FormUrlEncoded => "application/x-www-form-urlencoded",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub key: String,
    pub value: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub generator: GeneratorRef,
    pub enabled: bool,
}

/// A catalog key plus its parameters, as stored in the database.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratorRef {
    pub key: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

impl GeneratorRef {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            params: serde_json::Value::Object(Default::default()),
        }
    }

    pub fn with_params(key: impl Into<String>, params: serde_json::Value) -> Self {
        Self {
            key: key.into(),
            params,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSettings {
    pub count: u32,
    pub delay_ms: u64,
}

impl Default for RunSettings {
    fn default() -> Self {
        Self {
            count: 1,
            delay_ms: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn enums_serialise_to_database_values() {
        assert_eq!(serde_json::to_value(Method::Post).unwrap(), json!("POST"));
        assert_eq!(
            serde_json::to_value(Method::Delete).unwrap(),
            json!("DELETE")
        );
        assert_eq!(
            serde_json::to_value(BodyFormat::Json).unwrap(),
            json!("json")
        );
        assert_eq!(
            serde_json::to_value(BodyFormat::FormUrlEncoded).unwrap(),
            json!("form")
        );
    }

    #[test]
    fn endpoint_round_trips_through_serde() {
        let endpoint = Endpoint {
            id: EndpointId(7),
            name: "Create user".into(),
            method: Method::Post,
            url: "https://api.example.com/users".into(),
            body_format: BodyFormat::FormUrlEncoded,
            headers: vec![Header {
                key: "Authorization".into(),
                value: "Bearer x".into(),
                enabled: true,
            }],
            fields: vec![Field {
                name: "address.city".into(),
                generator: GeneratorRef::with_params("number.int", json!({"min": 1, "max": 5})),
                enabled: false,
            }],
            query: vec![Field {
                name: "page".into(),
                generator: GeneratorRef::new("number.int"),
                enabled: true,
            }],
            run: RunSettings {
                count: 3,
                delay_ms: 250,
            },
            locale: Locale::DeDe,
        };
        let text = serde_json::to_string(&endpoint).unwrap();
        assert_eq!(serde_json::from_str::<Endpoint>(&text).unwrap(), endpoint);
    }

    #[test]
    fn method_names_parse_ignoring_case() {
        for method in Method::ALL {
            assert_eq!(Method::from_name(method.as_str()), Some(method));
        }
        assert_eq!(Method::from_name(" patch "), Some(Method::Patch));
        assert_eq!(Method::from_name("TRACE"), None);
    }

    #[test]
    fn only_get_never_sends_a_body() {
        let field = |enabled| Field {
            name: "a".into(),
            generator: GeneratorRef::new("static.string"),
            enabled,
        };
        assert!(!Method::Get.sends_body(&[field(true)]));
        assert!(Method::Post.sends_body(&[]));
        assert!(Method::Put.sends_body(&[]));
        assert!(Method::Patch.sends_body(&[]));
        assert!(!Method::Delete.sends_body(&[field(false)]));
        assert!(Method::Delete.sends_body(&[field(false), field(true)]));
    }

    #[test]
    fn run_settings_default_to_one_send_without_delay() {
        assert_eq!(
            RunSettings::default(),
            RunSettings {
                count: 1,
                delay_ms: 0
            }
        );
    }
}
