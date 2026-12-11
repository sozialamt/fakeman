//! cURL import tests, built from commands as Chrome, Edge and Firefox copy them.
//! Every credential below is made up.

use fakeman_core::{
    BodyFormat, CurlError, CurlRequest, EndpointId, Field, GenContext, Header, Method, build_body,
    build_query, encode_body, parse_curl,
};
use serde_json::{Value, json};

fn header<'a>(request: &'a CurlRequest, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|h| h.key.eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

fn field<'a>(request: &'a CurlRequest, name: &str) -> &'a Field {
    request
        .fields
        .iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no field {name}"))
}

/// The body the imported fields generate, which is the original body for
/// everything static fields can express.
fn body(request: &CurlRequest) -> Value {
    build_body(
        &request.fields,
        request.body_format,
        &mut GenContext::seeded(1),
    )
    .unwrap()
}

fn err(command: &str) -> CurlError {
    parse_curl(command).unwrap_err()
}

fn query(request: &CurlRequest) -> Vec<(String, String)> {
    build_query(&request.query, &mut GenContext::seeded(1)).unwrap()
}

const CHROME_BASH: &str = r#"curl 'https://api.example.com/v1/users?team=7' \
  -H 'accept: application/json, text/plain, */*' \
  -H 'accept-language: en-US,en;q=0.9,de;q=0.8' \
  -H 'authorization: Bearer eyJhbGciOiJIUzI1NiJ9.e30.c2lnbmF0dXJl' \
  -H 'content-type: application/json' \
  -b 'session=abc123; theme=dark' \
  -H 'origin: https://app.example.com' \
  -H 'priority: u=1, i' \
  -H 'referer: https://app.example.com/users/new' \
  -H 'sec-ch-ua: "Chromium";v="131", "Not_A Brand";v="24"' \
  -H 'sec-ch-ua-mobile: ?0' \
  -H 'sec-ch-ua-platform: "Windows"' \
  -H 'sec-fetch-mode: cors' \
  -H 'user-agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36' \
  --data-raw '{"firstname":"Lena","lastname":"Ström","age":31,"score":9.5,"admin":false,"manager":null,"address":{"city":"Berlin","geo":{"lat":52.52}},"tags":["a","b"]}'"#;

#[test]
fn chrome_bash() {
    let request = parse_curl(CHROME_BASH).unwrap();
    assert_eq!(request.method, Method::Post);
    assert_eq!(request.url, "https://api.example.com/v1/users");
    assert_eq!(query(&request), [("team".into(), "7".into())]);
    assert_eq!(request.body_format, BodyFormat::Json);
    assert_eq!(
        header(&request, "authorization"),
        Some("Bearer eyJhbGciOiJIUzI1NiJ9.e30.c2lnbmF0dXJl")
    );
    assert_eq!(
        header(&request, "sec-ch-ua"),
        Some(r#""Chromium";v="131", "Not_A Brand";v="24""#)
    );
    assert_eq!(
        header(&request, "cookie"),
        Some("session=abc123; theme=dark")
    );
    assert_eq!(
        header(&request, "content-type"),
        None,
        "the JSON format sends application/json already"
    );
    assert_eq!(request.headers.len(), 12);

    let names: Vec<_> = request.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "firstname",
            "lastname",
            "age",
            "score",
            "admin",
            "manager",
            "address.city",
            "address.geo.lat",
            "tags"
        ]
    );
    assert_eq!(field(&request, "firstname").generator.key, "static.string");
    assert_eq!(field(&request, "age").generator.key, "static.number");
    assert_eq!(field(&request, "admin").generator.key, "static.boolean");
    assert_eq!(field(&request, "manager").generator.key, "static.null");
    let tags = field(&request, "tags");
    assert!(!tags.enabled);
    assert_eq!(tags.generator.params, json!({ "value": r#"["a","b"]"# }));
    assert_eq!(request.notes.len(), 1, "{:?}", request.notes);

    assert_eq!(
        body(&request),
        json!({
            "firstname": "Lena",
            "lastname": "Ström",
            "age": 31,
            "score": 9.5,
            "admin": false,
            "manager": null,
            "address": { "city": "Berlin", "geo": { "lat": 52.52 } }
        })
    );
    for field in request.fields.iter().filter(|f| f.enabled) {
        fakeman_core::validate(&field.generator).unwrap();
    }
}

/// Chrome's "Copy as cURL (cmd)" for a JSON body with a quote-heavy header, a
/// percent sign, ampersands and a Windows path.
const CHROME_CMD: &str = r#"curl ^"https://api.example.com/v1/users?team=7^&sort=name^" ^
  -H ^"accept: application/json, text/plain, */*^" ^
  -H ^"content-type: application/json^" ^
  -b ^"session=abc123; theme=dark^" ^
  -H ^"sec-ch-ua: ^\^"Chromium^\^";v=^\^"131^\^", ^\^"Not_A Brand^\^";v=^\^"24^\^"^" ^
  -H ^"user-agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36^" ^
  --data-raw ^"^{^\^"firstname^\^":^\^"Lena^\^",^\^"age^\^":31,^\^"note^\^":^\^"50^% off ^&^& 100^%^25 more^\^",^\^"path^\^":^\^"C:^\^\^\^\temp^\^",^\^"quote^\^":^\^"say ^\^\^\^"hi^\^\^\^"^\^"^}^""#;

#[test]
fn chrome_cmd() {
    let request = parse_curl(CHROME_CMD).unwrap();
    assert_eq!(request.method, Method::Post);
    assert_eq!(request.url, "https://api.example.com/v1/users");
    assert_eq!(
        query(&request),
        [("team".into(), "7".into()), ("sort".into(), "name".into())]
    );
    assert_eq!(
        header(&request, "sec-ch-ua"),
        Some(r#""Chromium";v="131", "Not_A Brand";v="24""#)
    );
    assert_eq!(
        header(&request, "cookie"),
        Some("session=abc123; theme=dark")
    );
    assert_eq!(header(&request, "content-type"), None);
    assert_eq!(
        body(&request),
        json!({
            "firstname": "Lena",
            "age": 31,
            "note": "50% off && 100%25 more",
            "path": r"C:\temp",
            "quote": r#"say "hi""#
        })
    );
}

/// Chrome's cmd output for a form body: newlines become caret + two line breaks.
#[test]
fn chrome_cmd_form_with_newline() {
    let command = "curl ^\"https://example.com/comment^\" ^\r\n  -H ^\"content-type: application/x-www-form-urlencoded^\" ^\r\n  --data-raw ^\"text=line one^\r\n\r\nline two^&id=4^\"";
    let request = parse_curl(command).unwrap();
    assert_eq!(request.body_format, BodyFormat::FormUrlEncoded);
    assert_eq!(
        body(&request),
        json!({ "text": "line one\nline two", "id": "4" })
    );
}

const FIREFOX: &str = r#"curl 'https://api.example.com/v1/login' \
  --compressed \
  -X POST \
  -H 'User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0' \
  -H 'Accept: */*' \
  -H 'Accept-Language: en-US,en;q=0.5' \
  -H 'Accept-Encoding: gzip, deflate, br, zstd' \
  -H 'Content-Type: application/x-www-form-urlencoded; charset=UTF-8' \
  -H 'X-Requested-With: XMLHttpRequest' \
  -H 'Origin: https://app.example.com' \
  -H 'Connection: keep-alive' \
  -H 'Referer: https://app.example.com/login' \
  -H 'Cookie: session=abc123' \
  -H 'Sec-Fetch-Dest: empty' \
  -H 'Priority: u=0' \
  --data-raw 'username=lena%40example.com&password=p%26ss+word&remember=on'"#;

#[test]
fn firefox() {
    let request = parse_curl(FIREFOX).unwrap();
    assert_eq!(request.method, Method::Post);
    assert_eq!(request.body_format, BodyFormat::FormUrlEncoded);
    assert_eq!(header(&request, "accept-encoding"), None);
    assert_eq!(header(&request, "content-type"), None);
    assert_eq!(header(&request, "cookie"), Some("session=abc123"));
    assert_eq!(request.headers.len(), 10);
    assert_eq!(
        body(&request),
        json!({ "username": "lena@example.com", "password": "p&ss word", "remember": "on" })
    );
    assert_eq!(
        encode_body(&body(&request), request.body_format).unwrap(),
        "username=lena%40example.com&password=p%26ss+word&remember=on"
    );
    assert!(request.notes.iter().any(|n| n.contains("Accept-Encoding")));
}

/// Firefox's "Copy as cURL (Windows)" escapes like Chrome's cmd variant.
#[test]
fn firefox_windows() {
    let command = r#"curl ^"https://api.example.com/v1/items^" ^
  -X PATCH ^
  -H ^"Content-Type: application/json^" ^
  --data-raw ^"^{^\^"done^\^":true^}^""#;
    let request = parse_curl(command).unwrap();
    assert_eq!(request.method, Method::Patch);
    assert_eq!(body(&request), json!({ "done": true }));
}

#[test]
fn ansi_c_quoting_as_chrome_writes_it() {
    let command = r#"curl 'https://example.com/notes' \
  -H 'content-type: application/json' \
  --data-raw $'{"text":"it\'s here\u0021","escaped":"a\\nb","smile":"\ud83d\ude00","hex":"\x41"}'"#;
    let request = parse_curl(command).unwrap();
    assert_eq!(
        body(&request),
        json!({ "text": "it's here!", "escaped": "a\nb", "smile": "😀", "hex": "A" })
    );
}

#[test]
fn posix_quotes_concatenate_and_escape() {
    let request = parse_curl(
        r#"curl "https://example.com/a b" -H 'X-Quote: it'\''s' -H "X-Double: \"q\" \$HOME \x" -H X-Bare:\ one"#,
    )
    .unwrap();
    assert_eq!(request.url, "https://example.com/a b");
    assert_eq!(header(&request, "x-quote"), Some("it's"));
    assert_eq!(header(&request, "x-double"), Some(r#""q" $HOME \x"#));
    assert_eq!(header(&request, "x-bare"), Some("one"));
}

#[test]
fn continuations_with_trailing_spaces_and_crlf() {
    let request = parse_curl("curl https://example.com/x \\  \r\n  -X DELETE \\\r\n  -k").unwrap();
    assert_eq!(request.method, Method::Delete);
    assert_eq!(request.url, "https://example.com/x");

    let request =
        parse_curl("curl https://example.com/x ^  \r\n  -X PUT ^\r\n  -d \"a=1\"").unwrap();
    assert_eq!(request.method, Method::Put);
    assert_eq!(body(&request), json!({ "a": "1" }));
}

#[test]
fn method_is_inferred() {
    assert_eq!(
        parse_curl("curl https://e.com").unwrap().method,
        Method::Get
    );
    assert_eq!(
        parse_curl("curl https://e.com -d a=1").unwrap().method,
        Method::Post
    );
    assert_eq!(
        parse_curl("curl -XPUT https://e.com -d a=1")
            .unwrap()
            .method,
        Method::Put
    );
    assert_eq!(
        parse_curl("curl --request delete https://e.com")
            .unwrap()
            .method,
        Method::Delete
    );
    assert_eq!(
        err("curl -I https://e.com"),
        CurlError::UnsupportedMethod("HEAD".into())
    );
    assert_eq!(
        err("curl -X OPTIONS https://e.com"),
        CurlError::UnsupportedMethod("OPTIONS".into())
    );
}

#[test]
fn get_moves_data_into_the_query() {
    let request =
        parse_curl("curl -G https://e.com/search?x=1#top -d q=cats --data-urlencode 'tag=a b&c'")
            .unwrap();
    assert_eq!(request.method, Method::Get);
    assert_eq!(request.url, "https://e.com/search#top");
    assert_eq!(
        query(&request),
        [
            ("x".into(), "1".into()),
            ("q".into(), "cats".into()),
            ("tag".into(), "a b&c".into()),
        ]
    );
    assert!(request.fields.is_empty());
}

#[test]
fn query_preserves_repeated_names_empty_values_and_order() {
    let request = parse_curl("curl 'https://e.com/?tag=a&other=&tag=b%2Bc'").unwrap();
    assert_eq!(request.url, "https://e.com/");
    assert_eq!(
        query(&request),
        [
            ("tag".into(), "a".into()),
            ("other".into(), "".into()),
            ("tag".into(), "b+c".into()),
        ]
    );
}

#[test]
fn queries_that_cannot_be_represented_stay_in_the_url() {
    for url in [
        "https://e.com/?a=1&=2&a=3",
        "https://e.com/?flag",
        "https://e.com/?a=%FF",
    ] {
        let request = parse_curl(&format!("curl '{url}'")).unwrap();
        assert_eq!(request.url, url);
        assert!(request.query.is_empty());
        assert_eq!(request.notes.len(), 1);
    }
}

#[test]
fn user_cookie_agent_and_referer_become_headers() {
    let request = parse_curl(
        "curl -u lena:s3cret -b a=1 -b 'b=2;' -A agent/1 -e https://ref.example/;auto https://e.com",
    )
    .unwrap();
    assert_eq!(
        header(&request, "authorization"),
        Some("Basic bGVuYTpzM2NyZXQ=")
    );
    assert_eq!(header(&request, "cookie"), Some("a=1; b=2"));
    assert_eq!(header(&request, "user-agent"), Some("agent/1"));
    assert_eq!(header(&request, "referer"), Some("https://ref.example/"));

    let request = parse_curl("curl --user a https://e.com").unwrap();
    assert_eq!(header(&request, "authorization"), Some("Basic YTo="));
    let request = parse_curl("curl -u a:b -H 'Authorization: Bearer t' https://e.com").unwrap();
    assert_eq!(header(&request, "authorization"), Some("Bearer t"));
    assert_eq!(request.headers.len(), 1);
}

#[test]
fn json_flag_sets_headers_and_format() {
    let request = parse_curl(r#"curl --json '{"a":1}' --json '' https://e.com"#).unwrap();
    assert_eq!(request.method, Method::Post);
    assert_eq!(request.body_format, BodyFormat::Json);
    assert_eq!(header(&request, "accept"), Some("application/json"));
    assert_eq!(header(&request, "content-type"), None);
    assert_eq!(body(&request), json!({ "a": 1 }));
}

#[test]
fn body_formats_without_content_type() {
    let form = parse_curl("curl https://e.com -d a=1 -d b=two%20words").unwrap();
    assert_eq!(form.body_format, BodyFormat::FormUrlEncoded);
    assert_eq!(body(&form), json!({ "a": "1", "b": "two words" }));
    assert!(form.notes.is_empty());

    let json = parse_curl(r#"curl https://e.com -d '{"a":"1"}'"#).unwrap();
    assert_eq!(json.body_format, BodyFormat::Json);
    assert_eq!(json.notes.len(), 1);
}

#[test]
fn unusual_content_types_are_kept_or_refused() {
    let request = parse_curl(
        r#"curl https://e.com -H 'Content-Type: application/vnd.api+json' -d '{"a":1}'"#,
    )
    .unwrap();
    assert_eq!(request.body_format, BodyFormat::Json);
    assert_eq!(
        header(&request, "content-type"),
        Some("application/vnd.api+json")
    );

    let request = parse_curl(
        r#"curl https://e.com -H 'Content-Type: text/plain;charset=UTF-8' --data-raw '{"a":1}'"#,
    )
    .unwrap();
    assert_eq!(request.body_format, BodyFormat::Json);
    assert_eq!(
        header(&request, "content-type"),
        Some("text/plain;charset=UTF-8")
    );

    assert_eq!(
        err("curl https://e.com -H 'Content-Type: application/xml' -d '<a/>'"),
        CurlError::UnsupportedContentType("application/xml".into())
    );
    assert!(matches!(
        err("curl https://e.com -H 'Content-Type: application/json' -d '{oops'"),
        CurlError::InvalidJson(_)
    ));
    assert_eq!(
        err("curl https://e.com --json '[1,2]'"),
        CurlError::JsonNotObject("an array")
    );
    assert_eq!(
        err("curl https://e.com -H 'Content-Type: multipart/form-data; boundary=x' -d x"),
        CurlError::Multipart("multipart/form-data".into())
    );
}

#[test]
fn awkward_fields_are_imported_disabled() {
    let request =
        parse_curl(r#"curl https://e.com --json '{"a.b":1,"":2,"empty":{},"ok":3}'"#).unwrap();
    let enabled: Vec<_> = request
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.enabled))
        .collect();
    assert_eq!(
        enabled,
        [("a.b", false), ("", false), ("empty", false), ("ok", true)]
    );
    assert_eq!(request.notes.len(), 3);
    assert_eq!(body(&request), json!({ "ok": 3 }));

    let form = parse_curl("curl https://e.com -d 'a=1&a=2&=3'").unwrap();
    let enabled: Vec<_> = form.fields.iter().map(|f| f.enabled).collect();
    assert_eq!(enabled, [true, false, false]);
    assert_eq!(body(&form), json!({ "a": "1" }));
}

#[test]
fn transport_headers_are_dropped() {
    let request = parse_curl(
        "curl https://e.com -H 'Content-Length: 99' -H ':authority: e.com' -H 'X-Empty;' -H 'X-Removed:' -d a=1",
    )
    .unwrap();
    let keys: Vec<_> = request.headers.iter().map(|h| h.key.as_str()).collect();
    assert_eq!(keys, ["X-Empty"]);
    assert_eq!(request.headers[0].value, "");
}

#[test]
fn unknown_flags_are_ignored() {
    let request = parse_curl(
        "curl -sSLk --compressed --http2 --max-time 5 -o out.json --connect-timeout=3 --no-buffer --url https://e.com/x -w '%{http_code}' -m 4",
    )
    .unwrap();
    assert_eq!(request.url, "https://e.com/x");
    assert_eq!(request.method, Method::Get);
}

#[test]
fn errors() {
    assert_eq!(err("wget https://e.com"), CurlError::NotCurl);
    assert_eq!(err(""), CurlError::NotCurl);
    assert_eq!(err("curl -H 'Accept: x'"), CurlError::MissingUrl);
    assert_eq!(err("curl 'https://e.com"), CurlError::UnterminatedQuote);
    assert_eq!(err("curl \"https://e.com"), CurlError::UnterminatedQuote);
    assert_eq!(
        err("curl https://e.com -H"),
        CurlError::MissingValue("-H".into())
    );
    assert_eq!(
        err("curl https://e.com https://f.com"),
        CurlError::MultipleUrls("https://e.com".into(), "https://f.com".into())
    );
    assert_eq!(
        err("curl https://e.com -H nocolon"),
        CurlError::InvalidHeader("nocolon".into())
    );
    assert_eq!(
        err("curl https://e.com -F file=@a.png"),
        CurlError::Multipart("-F".into())
    );
    assert_eq!(
        err("curl https://e.com --form-string a=b"),
        CurlError::Multipart("--form-string".into())
    );
    assert_eq!(
        err("curl https://e.com -d @body.json"),
        CurlError::FileReference {
            option: "-d".into(),
            value: "@body.json".into()
        }
    );
    assert_eq!(
        err("curl https://e.com -b cookies.txt"),
        CurlError::FileReference {
            option: "-b".into(),
            value: "cookies.txt".into()
        }
    );
    assert_eq!(
        err(
            "$session = New-Object Microsoft.PowerShell.Commands.WebRequestSession\nInvoke-WebRequest -UseBasicParsing -Uri \"https://e.com\""
        ),
        CurlError::PowerShell
    );
}

#[test]
fn bare_hosts_get_a_scheme_and_names_come_from_the_url() {
    let request = parse_curl("curl.exe example.com/api/users/").unwrap();
    assert_eq!(request.url, "http://example.com/api/users/");
    assert_eq!(request.suggested_name(), "example.com/api/users");

    let endpoint = request.into_endpoint(EndpointId(3), "Users");
    assert_eq!(endpoint.id, EndpointId(3));
    assert_eq!(endpoint.name, "Users");
    assert_eq!(endpoint.method, Method::Get);
    assert_eq!(endpoint.run.count, 1);
}

#[test]
fn header_values_survive_into_the_model() {
    let request = parse_curl("curl https://e.com -H 'X-A:  spaced  '").unwrap();
    assert_eq!(
        request.headers,
        [Header {
            key: "X-A".into(),
            value: "spaced".into(),
            enabled: true
        }]
    );
}
