//! Domain model, generator catalog, body builder and HTTP runner for fakeman.

pub mod body;
pub mod curl;
pub mod generators;
pub mod locale;
pub mod model;
pub mod rng;
pub mod runner;

pub use body::{
    BodyError, EncodeError, QueryError, build_body, build_query, check_names, check_query,
    content_type, encode_body,
};
pub use curl::{CurlError, CurlRequest, parse_curl};
pub use generators::{
    Category, GeneratorDef, GeneratorError, ParamDef, ParamKind, Params, ValueKind, catalog,
    categories, generate, lookup, validate,
};
pub use locale::Locale;
pub use model::{
    BodyFormat, Endpoint, EndpointId, Field, GeneratorRef, Header, Method, RunSettings,
};
pub use rng::GenContext;
pub use runner::{
    CancellationToken, ErrorKind, Outcome, Payload, RequestError, Response, RunError, RunEvent,
    RunEvents, RunRequest, RunSummary, Runner, RunnerConfig, RunnerError, SentBody,
};
