//! Turns a pasted cURL command, such as the one browsers produce with
//! "Copy as cURL", into an endpoint.
//!
//! Both shells browsers copy for are understood: POSIX shells (Chrome and Edge
//! "Copy as cURL (bash)", Firefox "Copy as cURL" / "(POSIX)") with single,
//! double and `$'...'` quoting and backslash line continuations, and Windows
//! cmd (Chrome and Edge "Copy as cURL (cmd)", Firefox "Copy as cURL
//! (Windows)") with `^` escapes and caret line continuations.
//!
//! Body values become fields bound to the static generators, so the request
//! replays unchanged until a field is switched to a fake generator:
//!
//! - A JSON object body becomes the JSON format with one field per value.
//!   Nested objects are flattened into dotted names (`{"user":{"name":"x"}}`
//!   becomes `user.name`), which the body builder nests again when sending.
//!   Arrays, empty objects and keys that contain a dot or are empty cannot be
//!   expressed as fields; they are imported as disabled `static.string` fields
//!   holding the original JSON text, and a note says so.
//! - A form-urlencoded body becomes the form format with one `static.string`
//!   field per pair. A repeated or empty name is imported disabled.
//! - Query pairs become static string fields in order, including repeated
//!   names. Queries with empty names, bare keys, or non-UTF-8 values stay in
//!   the URL because the query editor cannot reproduce them.
//! - Any other body (XML, plain text that is not a JSON object, multipart) is
//!   an error, because fakeman only sends JSON and form bodies.

use reqwest::Url;
use serde_json::{Map, Value, json};

use crate::model::{
    BodyFormat, Endpoint, EndpointId, Field, GeneratorRef, Header, Method, RunSettings,
};

/// Why a pasted command could not be imported.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CurlError {
    #[error("paste a command that starts with `curl`")]
    NotCurl,
    #[error("this is a PowerShell command; use \"Copy as cURL\" instead of \"Copy as PowerShell\"")]
    PowerShell,
    #[error("a quote is never closed")]
    UnterminatedQuote,
    #[error("`{0}` needs a value")]
    MissingValue(String),
    #[error("the command has no URL")]
    MissingUrl,
    #[error("the command has more than one URL: `{0}` and `{1}`")]
    MultipleUrls(String, String),
    #[error("method {0} is not supported; fakeman knows GET, POST, PUT, PATCH and DELETE")]
    UnsupportedMethod(String),
    #[error("multipart form data (`{0}`) is not supported")]
    Multipart(String),
    #[error("`{option} {value}` reads from a file, which import cannot do")]
    FileReference { option: String, value: String },
    #[error("header `{0}` has no `:` between name and value")]
    InvalidHeader(String),
    #[error("the body is not valid JSON: {0}")]
    InvalidJson(String),
    #[error("the JSON body is {0}, but only an object can be split into fields")]
    JsonNotObject(&'static str),
    #[error(
        "a body of type `{0}` cannot be imported; fakeman sends JSON or form-urlencoded bodies"
    )]
    UnsupportedContentType(String),
}

/// A request parsed from a cURL command.
#[derive(Debug, Clone, PartialEq)]
pub struct CurlRequest {
    pub method: Method,
    pub url: String,
    pub body_format: BodyFormat,
    pub headers: Vec<Header>,
    pub fields: Vec<Field>,
    pub query: Vec<Field>,
    /// Things the import changed or could not carry over, for the user to read.
    pub notes: Vec<String>,
}

impl CurlRequest {
    /// A name for the new endpoint: the URL's host and path.
    pub fn suggested_name(&self) -> String {
        let name = match Url::parse(&self.url) {
            Ok(url) => {
                let path = url.path().trim_end_matches('/');
                format!("{}{path}", url.host_str().unwrap_or_default())
            }
            Err(_) => self.url.clone(),
        };
        match name.char_indices().nth(80) {
            Some((end, _)) => format!("{}…", &name[..end]),
            None if name.is_empty() => "Imported request".into(),
            None => name,
        }
    }

    pub fn into_endpoint(self, id: EndpointId, name: impl Into<String>) -> Endpoint {
        Endpoint {
            id,
            name: name.into(),
            method: self.method,
            url: self.url,
            body_format: self.body_format,
            headers: self.headers,
            fields: self.fields,
            query: self.query,
            run: RunSettings::default(),
            locale: Default::default(),
        }
    }
}

/// Parses a cURL command as copied from a browser's network panel.
pub fn parse_curl(input: &str) -> Result<CurlRequest, CurlError> {
    let text = input.trim().trim_start_matches("$ ");
    if text.starts_with("$session") || text.to_ascii_lowercase().contains("invoke-webrequest") {
        return Err(CurlError::PowerShell);
    }
    let args = split_args(text)?;
    let (program, args) = args.split_first().ok_or(CurlError::NotCurl)?;
    let program = program.to_ascii_lowercase();
    let program = program.rsplit(['/', '\\']).next().unwrap_or_default();
    if program != "curl" && program != "curl.exe" {
        return Err(CurlError::NotCurl);
    }
    Options::parse(args)?.into_request()
}

// --- Command-line splitting -------------------------------------------------

fn split_args(text: &str) -> Result<Vec<String>, CurlError> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let cmd = is_cmd(&text);
    let continuation = if cmd { '^' } else { '\\' };
    let text = text
        .split('\n')
        .map(|line| {
            let trimmed = line.trim_end();
            if trimmed.ends_with(continuation) {
                trimmed
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    if cmd {
        split_cmd(&text)
    } else {
        split_posix(&text)
    }
}

/// Whether the command was copied for Windows cmd rather than a POSIX shell.
fn is_cmd(text: &str) -> bool {
    let ends_with = |c| text.lines().any(|line| line.trim_end().ends_with(c));
    ends_with('^') || (!ends_with('\\') && text.contains("^\""))
}

fn split_posix(text: &str) -> Result<Vec<String>, CurlError> {
    let chars: Vec<char> = text.chars().collect();
    let mut args = Vec::new();
    let mut word: Option<String> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        match c {
            ' ' | '\t' | '\n' => args.extend(word.take()),
            '\\' => match chars.get(i) {
                Some('\n') => i += 1,
                Some(&next) => {
                    word.get_or_insert_default().push(next);
                    i += 1;
                }
                None => {}
            },
            '\'' => {
                let end = find(&chars, i, '\'')?;
                word.get_or_insert_default().extend(&chars[i..end]);
                i = end + 1;
            }
            '$' if chars.get(i) == Some(&'\'') => {
                let (value, end) = ansi_c(&chars, i + 1)?;
                word.get_or_insert_default().push_str(&value);
                i = end + 1;
            }
            '"' => {
                let word = word.get_or_insert_default();
                loop {
                    match chars.get(i) {
                        None => return Err(CurlError::UnterminatedQuote),
                        Some('"') => break,
                        Some('\\') => match chars.get(i + 1) {
                            Some('\n') => i += 1,
                            Some(&next @ ('$' | '`' | '"' | '\\')) => {
                                word.push(next);
                                i += 1;
                            }
                            _ => word.push('\\'),
                        },
                        Some(&other) => word.push(other),
                    }
                    i += 1;
                }
                i += 1;
            }
            other => word.get_or_insert_default().push(other),
        }
    }
    args.extend(word);
    Ok(args)
}

fn find(chars: &[char], from: usize, target: char) -> Result<usize, CurlError> {
    chars[from..]
        .iter()
        .position(|c| *c == target)
        .map(|pos| from + pos)
        .ok_or(CurlError::UnterminatedQuote)
}

/// Decodes the body of a `$'...'` string starting at `i`; returns the text
/// and the index of the closing quote.
fn ansi_c(chars: &[char], mut i: usize) -> Result<(String, usize), CurlError> {
    fn push(bytes: &mut Vec<u8>, c: char) {
        let mut buf = [0; 4];
        bytes.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    }
    let mut bytes = Vec::new();
    let mut pending_high: Option<u32> = None;
    loop {
        let c = *chars.get(i).ok_or(CurlError::UnterminatedQuote)?;
        i += 1;
        if c == '\'' {
            if pending_high.is_some() {
                push(&mut bytes, '\u{FFFD}');
            }
            break;
        }
        if c != '\\' {
            push(&mut bytes, c);
            continue;
        }
        let e = *chars.get(i).ok_or(CurlError::UnterminatedQuote)?;
        i += 1;
        let simple = match e {
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            'a' => Some('\x07'),
            'b' => Some('\x08'),
            'e' | 'E' => Some('\x1b'),
            'f' => Some('\x0c'),
            'v' => Some('\x0b'),
            '\\' | '\'' | '"' | '?' => Some(e),
            _ => None,
        };
        if let Some(c) = simple {
            push(&mut bytes, c);
            continue;
        }
        let (radix, max) = match e {
            'x' => (16, 2),
            'u' => (16, 4),
            'U' => (16, 8),
            '0'..='7' => {
                i -= 1;
                (8, 3)
            }
            other => {
                push(&mut bytes, '\\');
                push(&mut bytes, other);
                continue;
            }
        };
        let digits: String = chars[i..]
            .iter()
            .take(max)
            .take_while(|c| c.is_digit(radix))
            .collect();
        i += digits.len();
        let Ok(code) = u32::from_str_radix(&digits, radix) else {
            push(&mut bytes, '\\');
            push(&mut bytes, e);
            continue;
        };
        match e {
            'x' | '0'..='7' => bytes.push(code as u8),
            _ => match (pending_high.take(), code) {
                (None, 0xD800..=0xDBFF) => pending_high = Some(code),
                (Some(high), 0xDC00..=0xDFFF) => {
                    let combined = 0x10000 + ((high - 0xD800) << 10) + (code - 0xDC00);
                    push(&mut bytes, char::from_u32(combined).unwrap_or('\u{FFFD}'));
                }
                (high, code) => {
                    if high.is_some() {
                        push(&mut bytes, '\u{FFFD}');
                    }
                    push(&mut bytes, char::from_u32(code).unwrap_or('\u{FFFD}'));
                }
            },
        }
    }
    Ok((String::from_utf8_lossy(&bytes).into_owned(), i - 1))
}

/// Splits a cmd.exe command line: first cmd's own `^` escapes and caret
/// continuations, then the Microsoft C runtime's quoting rules that curl.exe
/// applies to its command line.
///
/// Browsers double every backslash when they escape for cmd, while the C
/// runtime only halves backslashes in front of a quote. When the command has
/// browser escaping (`^"`), other even runs of backslashes are halved too, so
/// the import gets the request the browser made rather than what curl.exe
/// would send.
fn split_cmd(text: &str) -> Result<Vec<String>, CurlError> {
    let browser = text.contains("^\"");
    // An unescaped line break separates words like a space; an escaped one
    // (Chrome writes `^` + two line breaks) is a literal newline in a value.
    const SEPARATOR: char = ' ';
    let chars: Vec<char> = text.chars().collect();
    let mut line = String::new();
    let mut quoted = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        match c {
            '^' if !quoted => match chars.get(i) {
                Some('\n') => {
                    i += 1;
                    if chars.get(i) == Some(&'\n') {
                        line.push('\n');
                        i += 1;
                    }
                }
                Some(&next) => {
                    line.push(next);
                    i += 1;
                }
                None => {}
            },
            '"' => {
                quoted = !quoted;
                line.push(c);
            }
            '\n' => line.push(SEPARATOR),
            other => line.push(other),
        }
    }

    let chars: Vec<char> = line.chars().collect();
    let mut args = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                let run = chars[i..].iter().take_while(|c| **c == '\\').count();
                let word = word.get_or_insert_default();
                i += run;
                if chars.get(i) == Some(&'"') {
                    word.extend(std::iter::repeat_n('\\', run / 2));
                    if run % 2 == 1 {
                        word.push('"');
                        i += 1;
                    }
                } else if browser {
                    word.extend(std::iter::repeat_n('\\', run / 2 + run % 2));
                } else {
                    word.extend(std::iter::repeat_n('\\', run));
                }
                continue;
            }
            '"' => {
                let word = word.get_or_insert_default();
                if quoted && chars.get(i + 1) == Some(&'"') {
                    word.push('"');
                    i += 1;
                } else {
                    quoted = !quoted;
                }
            }
            ' ' | '\t' if !quoted => args.extend(word.take()),
            other => word.get_or_insert_default().push(other),
        }
        i += 1;
    }
    if quoted {
        return Err(CurlError::UnterminatedQuote);
    }
    args.extend(word);
    Ok(args)
}

// --- Option parsing ---------------------------------------------------------

#[derive(Clone, Copy)]
enum Opt {
    Request,
    Header,
    Data,
    DataRaw,
    DataBinary,
    DataUrlEncode,
    Json,
    Cookie,
    User,
    Url,
    UserAgent,
    Referer,
    Bearer,
    Form,
    Upload,
    Get,
    Head,
    /// A known option whose value is irrelevant to the request, such as `--max-time 5`.
    Skip,
    /// A flag without a value, such as `--compressed` or `-k`; also every unknown option.
    Flag,
}

impl Opt {
    fn long(name: &str) -> Opt {
        match name {
            "request" => Opt::Request,
            "header" => Opt::Header,
            "data" | "data-ascii" => Opt::Data,
            "data-raw" => Opt::DataRaw,
            "data-binary" => Opt::DataBinary,
            "data-urlencode" => Opt::DataUrlEncode,
            "json" => Opt::Json,
            "cookie" => Opt::Cookie,
            "user" => Opt::User,
            "url" => Opt::Url,
            "user-agent" => Opt::UserAgent,
            "referer" => Opt::Referer,
            "oauth2-bearer" => Opt::Bearer,
            "form" | "form-string" => Opt::Form,
            "upload-file" => Opt::Upload,
            "get" => Opt::Get,
            "head" => Opt::Head,
            "output"
            | "max-time"
            | "connect-timeout"
            | "write-out"
            | "proxy"
            | "proxy-user"
            | "proxy-header"
            | "cert"
            | "cert-type"
            | "key"
            | "key-type"
            | "pass"
            | "cacert"
            | "capath"
            | "cookie-jar"
            | "dump-header"
            | "resolve"
            | "connect-to"
            | "retry"
            | "retry-delay"
            | "retry-max-time"
            | "limit-rate"
            | "max-redirs"
            | "max-filesize"
            | "interface"
            | "local-port"
            | "range"
            | "config"
            | "trace"
            | "trace-ascii"
            | "stderr"
            | "unix-socket"
            | "abstract-unix-socket"
            | "keepalive-time"
            | "expect100-timeout"
            | "dns-servers"
            | "doh-url"
            | "ciphers"
            | "tls-max"
            | "continue-at"
            | "speed-limit"
            | "speed-time"
            | "time-cond"
            | "netrc-file"
            | "pinnedpubkey"
            | "aws-sigv4"
            | "variable"
            | "url-query"
            | "output-dir"
            | "happy-eyeballs-timeout-ms"
            | "noproxy"
            | "preproxy"
            | "socks5"
            | "socks5-hostname"
            | "proxy-cacert"
            | "proto"
            | "proto-redir"
            | "request-target"
            | "service-name"
            | "sasl-authzid"
            | "login-options"
            | "mail-from"
            | "mail-rcpt"
            | "telnet-option"
            | "quote"
            | "ftp-port"
            | "krb"
            | "engine"
            | "random-file"
            | "egd-file"
            | "hostpubmd5"
            | "pubkey"
            | "delegation"
            | "parallel-max"
            | "rate"
            | "etag-save"
            | "etag-compare"
            | "alt-svc"
            | "hsts" => Opt::Skip,
            _ => Opt::Flag,
        }
    }

    fn short(c: char) -> Opt {
        match c {
            'X' => Opt::Request,
            'H' => Opt::Header,
            'd' => Opt::Data,
            'b' => Opt::Cookie,
            'u' => Opt::User,
            'A' => Opt::UserAgent,
            'e' => Opt::Referer,
            'F' => Opt::Form,
            'T' => Opt::Upload,
            'G' => Opt::Get,
            'I' => Opt::Head,
            'o' | 'm' | 'w' | 'x' | 'U' | 'E' | 'r' | 'c' | 'D' | 'C' | 'K' | 'Y' | 'y' | 'z'
            | 'Q' | 'P' | 't' => Opt::Skip,
            _ => Opt::Flag,
        }
    }

    fn takes_value(self) -> bool {
        !matches!(self, Opt::Get | Opt::Head | Opt::Flag)
    }
}

#[derive(Default)]
struct Options {
    method: Option<String>,
    url: Option<String>,
    headers: Vec<(String, String)>,
    /// Body pieces and whether each joins the previous one with `&`.
    data: Vec<(String, bool)>,
    json: bool,
    cookies: Vec<String>,
    user: Option<String>,
    user_agent: Option<String>,
    referer: Option<String>,
    bearer: Option<String>,
    get: bool,
    head: bool,
}

impl Options {
    fn parse(args: &[String]) -> Result<Options, CurlError> {
        let mut options = Options::default();
        let mut args = args.iter();
        let mut only_urls = false;
        while let Some(arg) = args.next() {
            if only_urls || arg == "-" || !arg.starts_with('-') {
                options.set_url(arg)?;
            } else if arg == "--" {
                only_urls = true;
            } else if let Some(name) = arg.strip_prefix("--") {
                let opt = Opt::long(name);
                let value = if opt.takes_value() {
                    Some(
                        args.next()
                            .ok_or_else(|| CurlError::MissingValue(arg.clone()))?,
                    )
                } else {
                    None
                };
                options.apply(opt, arg, value.map(String::as_str))?;
            } else {
                let flags = &arg[1..];
                for (ix, c) in flags.char_indices() {
                    let opt = Opt::short(c);
                    if !opt.takes_value() {
                        options.apply(opt, arg, None)?;
                        continue;
                    }
                    let rest = &flags[ix + c.len_utf8()..];
                    let value = if rest.is_empty() {
                        args.next()
                            .ok_or_else(|| CurlError::MissingValue(format!("-{c}")))?
                    } else {
                        rest
                    };
                    options.apply(opt, &format!("-{c}"), Some(value))?;
                    break;
                }
            }
        }
        Ok(options)
    }

    fn set_url(&mut self, url: &str) -> Result<(), CurlError> {
        match &self.url {
            Some(first) => Err(CurlError::MultipleUrls(first.clone(), url.to_owned())),
            None => {
                self.url = Some(url.to_owned());
                Ok(())
            }
        }
    }

    fn apply(&mut self, opt: Opt, name: &str, value: Option<&str>) -> Result<(), CurlError> {
        let value = value.unwrap_or_default();
        let file = |value: &str| CurlError::FileReference {
            option: name.to_owned(),
            value: value.to_owned(),
        };
        match opt {
            Opt::Request => self.method = Some(value.to_owned()),
            Opt::Url => self.set_url(value)?,
            Opt::Header => {
                if value.starts_with('@') {
                    return Err(file(value));
                }
                if let Some(header) = parse_header(value)? {
                    self.headers.push(header);
                }
            }
            Opt::Data | Opt::DataBinary => {
                if value.starts_with('@') {
                    return Err(file(value));
                }
                self.data.push((value.to_owned(), true));
            }
            Opt::DataRaw => self.data.push((value.to_owned(), true)),
            Opt::DataUrlEncode => self
                .data
                .push((url_encode_data(value).map_err(file)?, true)),
            Opt::Json => {
                if value.starts_with('@') {
                    return Err(file(value));
                }
                let joins = !self.json;
                self.json = true;
                self.data.push((value.to_owned(), joins));
            }
            Opt::Cookie => {
                if !value.contains('=') {
                    return Err(file(value));
                }
                self.cookies
                    .push(value.trim().trim_end_matches(';').to_owned());
            }
            Opt::User => self.user = Some(value.to_owned()),
            Opt::UserAgent => self.user_agent = Some(value.to_owned()),
            Opt::Referer => {
                let value = value.strip_suffix(";auto").unwrap_or(value);
                self.referer = Some(value.to_owned()).filter(|v| !v.is_empty());
            }
            Opt::Bearer => self.bearer = Some(value.to_owned()),
            Opt::Form => return Err(CurlError::Multipart(name.to_owned())),
            Opt::Upload => return Err(file(value)),
            Opt::Get => self.get = true,
            Opt::Head => self.head = true,
            Opt::Skip | Opt::Flag => {}
        }
        Ok(())
    }

    fn into_request(mut self) -> Result<CurlRequest, CurlError> {
        let mut url = self.url.take().ok_or(CurlError::MissingUrl)?;
        if !url.contains("://") {
            url.insert_str(0, "http://");
        }
        let body = (!self.data.is_empty()).then(|| {
            let mut body = String::new();
            for (ix, (piece, joins)) in self.data.iter().enumerate() {
                if ix > 0 && *joins {
                    body.push('&');
                }
                body.push_str(piece);
            }
            body
        });

        let method = match (&self.method, self.head, self.get, &body) {
            (Some(method), ..) => method.to_ascii_uppercase(),
            (None, true, ..) => "HEAD".into(),
            (None, false, true, _) => "GET".into(),
            (None, false, false, Some(_)) => "POST".into(),
            (None, false, false, None) => "GET".into(),
        };
        let method = Method::from_name(&method).ok_or(CurlError::UnsupportedMethod(method))?;

        let mut body = body;
        if self.get
            && let Some(query) = body.take()
        {
            let (base, fragment) = match url.split_once('#') {
                Some((base, fragment)) => (base.to_owned(), format!("#{fragment}")),
                None => (url.clone(), String::new()),
            };
            let separator = if base.contains('?') { '&' } else { '?' };
            url = format!("{base}{separator}{query}{fragment}");
        }

        let mut headers = std::mem::take(&mut self.headers);
        let has = |headers: &[(String, String)], name: &str| {
            headers
                .iter()
                .any(|(key, _)| key.eq_ignore_ascii_case(name))
        };
        if !self.cookies.is_empty() {
            headers.push(("Cookie".into(), self.cookies.join("; ")));
        }
        if !has(&headers, "authorization") {
            if let Some(token) = self.bearer.take() {
                headers.push(("Authorization".into(), format!("Bearer {token}")));
            } else if let Some(user) = self.user.take() {
                let credentials = if user.contains(':') {
                    user
                } else {
                    format!("{user}:")
                };
                headers.push((
                    "Authorization".into(),
                    format!("Basic {}", base64(credentials.as_bytes())),
                ));
            }
        }
        if let Some(agent) = self
            .user_agent
            .take()
            .filter(|_| !has(&headers, "user-agent"))
        {
            headers.push(("User-Agent".into(), agent));
        }
        if let Some(referer) = self.referer.take().filter(|_| !has(&headers, "referer")) {
            headers.push(("Referer".into(), referer));
        }
        if self.json {
            for name in ["Content-Type", "Accept"] {
                if !has(&headers, name) {
                    headers.push((name.into(), "application/json".into()));
                }
            }
        }

        let mut notes = Vec::new();
        let content_type = headers
            .iter()
            .rev()
            .find(|(key, value)| {
                key.eq_ignore_ascii_case("content-type") && !value.trim().is_empty()
            })
            .map(|(_, value)| essence(value));
        let (body_format, fields) =
            parse_body(body.as_deref(), content_type.as_deref(), &mut notes)?;

        let default_type = content_type.as_deref() == Some(body_format.default_content_type());
        let keep = |key: &str| {
            let key = key.to_ascii_lowercase();
            !(key.starts_with(':')
                || key == "content-length"
                || key == "accept-encoding"
                || (key == "content-type" && default_type))
        };
        if headers
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case("accept-encoding"))
        {
            notes.push("Dropped Accept-Encoding: fakeman does not decompress responses.".into());
        }
        let headers = headers
            .into_iter()
            .filter(|(key, _)| keep(key))
            .map(|(key, value)| Header {
                key,
                value,
                enabled: true,
            })
            .collect();

        let (url, query) = split_query(url, &mut notes);
        Ok(CurlRequest {
            method,
            url,
            body_format,
            headers,
            fields,
            query,
            notes,
        })
    }
}

fn split_query(url: String, notes: &mut Vec<String>) -> (String, Vec<Field>) {
    let (base, fragment) = url
        .find('#')
        .map_or((url.as_str(), ""), |fragment| url.split_at(fragment));
    let Some((base, query)) = base.split_once('?') else {
        return (url, Vec::new());
    };
    if query.is_empty() {
        return (url, Vec::new());
    }
    let pairs: Vec<_> = form_urlencoded::parse(query.as_bytes()).collect();
    if query.split('&').any(|part| !part.contains('='))
        || pairs.iter().any(|(name, value)| {
            name.is_empty() || name.contains('\u{fffd}') || value.contains('\u{fffd}')
        })
    {
        notes.push(
            "Kept the query string in the URL because not all pairs can be represented in Params."
                .into(),
        );
        return (url, Vec::new());
    }
    let fields = pairs
        .into_iter()
        .map(|(name, value)| Field {
            name: name.into_owned(),
            generator: GeneratorRef::with_params("static.string", json!({ "value": value })),
            enabled: true,
        })
        .collect();
    (format!("{base}{fragment}"), fields)
}

/// Splits `Name: value`. Returns `None` for `Name:`, which tells curl to
/// leave the header out; `Name;` is a header with an empty value.
fn parse_header(text: &str) -> Result<Option<(String, String)>, CurlError> {
    let colon = text.char_indices().skip(1).find(|(_, c)| *c == ':');
    if let Some((ix, _)) = colon
        && !text[..ix].trim().is_empty()
    {
        let (name, value) = (&text[..ix], &text[ix + 1..]);
        let value = value.trim();
        return Ok((!value.is_empty()).then(|| (name.trim().to_owned(), value.to_owned())));
    }
    match text.trim().strip_suffix(';') {
        Some(name) if !name.trim().is_empty() && !name.contains(':') => {
            Ok(Some((name.trim().to_owned(), String::new())))
        }
        _ => Err(CurlError::InvalidHeader(text.to_owned())),
    }
}

/// The value of `--data-urlencode`: `content`, `=content` or `name=content`
/// with the content percent-encoded. The file forms fail with their argument.
fn url_encode_data(value: &str) -> Result<String, &str> {
    let encode = |text: &str| form_urlencoded::byte_serialize(text.as_bytes()).collect::<String>();
    if let Some((name, content)) = value.split_once('=') {
        return Ok(if name.is_empty() {
            encode(content)
        } else {
            format!("{name}={}", encode(content))
        });
    }
    if value.contains('@') {
        return Err(value);
    }
    Ok(encode(value))
}

/// A media type without its parameters, lower-cased.
fn essence(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (ix, b)| n | u32::from(*b) << (16 - 8 * ix));
        for ix in 0..4 {
            if ix <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * ix) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

// --- Body -------------------------------------------------------------------

fn parse_body(
    body: Option<&str>,
    content_type: Option<&str>,
    notes: &mut Vec<String>,
) -> Result<(BodyFormat, Vec<Field>), CurlError> {
    let is_form = content_type == Some(BodyFormat::FormUrlEncoded.default_content_type());
    let is_json = content_type.is_some_and(|ct| ct.ends_with("/json") || ct.ends_with("+json"));
    if let Some(ct) = content_type.filter(|ct| ct.starts_with("multipart/")) {
        return Err(CurlError::Multipart(ct.to_owned()));
    }
    let Some(body) = body.filter(|body| !body.trim().is_empty()) else {
        let format = if is_form {
            BodyFormat::FormUrlEncoded
        } else {
            BodyFormat::Json
        };
        return Ok((format, Vec::new()));
    };
    if is_form {
        return Ok((BodyFormat::FormUrlEncoded, form_fields(body, notes)));
    }
    let looks_like_json = body.trim_start().starts_with(['{', '[']);
    if is_json || looks_like_json {
        match serde_json::from_str::<Value>(body) {
            Ok(Value::Object(map)) => {
                if content_type.is_none() {
                    notes.push("The body is JSON but the command set no Content-Type; it was imported as JSON.".into());
                }
                let mut fields = Vec::new();
                json_fields("", &map, &mut fields, notes);
                return Ok((BodyFormat::Json, fields));
            }
            Ok(other) if is_json || looks_like_json => {
                return Err(CurlError::JsonNotObject(json_kind(&other)));
            }
            Err(error) if is_json => return Err(CurlError::InvalidJson(error.to_string())),
            _ => {}
        }
    }
    match content_type {
        None => Ok((BodyFormat::FormUrlEncoded, form_fields(body, notes))),
        Some(ct) => Err(CurlError::UnsupportedContentType(ct.to_owned())),
    }
}

fn json_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

fn json_fields(
    prefix: &str,
    map: &Map<String, Value>,
    fields: &mut Vec<Field>,
    notes: &mut Vec<String>,
) {
    for (key, value) in map {
        let name = format!("{prefix}{key}");
        let unusable = match value {
            _ if key.is_empty() => Some("has an empty key"),
            _ if key.contains('.') => Some("has a dot in its key, which fakeman reads as nesting"),
            Value::Array(_) => Some("is an array, which fakeman bodies cannot hold"),
            Value::Object(inner) if inner.is_empty() => {
                Some("is an empty object, which fakeman bodies cannot hold")
            }
            _ => None,
        };
        let static_value = |key: &str| GeneratorRef::with_params(key, json!({ "value": value }));
        let generator = match value {
            _ if unusable.is_some() => {
                GeneratorRef::with_params("static.string", json!({ "value": value.to_string() }))
            }
            Value::Object(inner) => {
                json_fields(&format!("{name}."), inner, fields, notes);
                continue;
            }
            Value::String(_) | Value::Array(_) => static_value("static.string"),
            Value::Number(_) => static_value("static.number"),
            Value::Bool(_) => static_value("static.boolean"),
            Value::Null => GeneratorRef::new("static.null"),
        };
        if let Some(reason) = unusable {
            notes.push(format!(
                "`{name}` {reason}; it was imported disabled, with its JSON as text."
            ));
        }
        fields.push(Field {
            name,
            generator,
            enabled: unusable.is_none(),
        });
    }
}

fn form_fields(body: &str, notes: &mut Vec<String>) -> Vec<Field> {
    let mut fields: Vec<Field> = Vec::new();
    for (name, value) in form_urlencoded::parse(body.trim().as_bytes()) {
        let repeated = fields.iter().any(|field| field.name == name);
        let enabled = !name.is_empty() && !repeated;
        if !enabled {
            let reason = if repeated {
                "is repeated"
            } else {
                "has an empty name"
            };
            notes.push(format!(
                "Form field `{name}` {reason}; it was imported disabled."
            ));
        }
        fields.push(Field {
            name: name.into_owned(),
            generator: GeneratorRef::with_params("static.string", json!({ "value": value })),
            enabled,
        });
    }
    fields
}
