//! Request ids and log redaction.
//!
//! Port of `checkout-back/lib/requestLogger/index.ts`:
//! * `resolveRequestId` accepts `x-request-id` only when it matches `^[A-Za-z0-9._:-]{1,128}$`
//!   and generates a UUIDv4 otherwise;
//! * `redactUrl` masks capability path segments (link keys, attempt ids/tokens, certificate ids,
//!   inbound path tokens) and sensitive query values before a URL is logged;
//! * `redactSecrets` masks sensitive object keys at any depth and truncates long strings.
//!
//! The edge never logs a request body, a callback body, an authorization header or a payer
//! secret: only the line `<ISO> <request-id> <METHOD> <redacted URL> <status> <duration>` plus
//! the request-id response header. Chapter 2 §2 requires that response header; the TypeScript
//! checkout edge resolves and forwards the id but never echoes it (the same Track P difference
//! recorded for `admin-edge` in historical compatibility notes).
//!
//! The access fields mirror `HttpAccessLogRecord` (`core-back/lib/storageEngine/ports.ts`). An
//! edge issues no SQL, so `db_queries`/`db_duration_ms` are always zero.

#![forbid(unsafe_code)]

use std::borrow::Cow;

use ntex::http::header::{HeaderName, HeaderValue};
use ntex::web::HttpResponse;
use serde_json::{Map, Value};

use crate::core::CoreResponse;

pub const REDACTED: &str = "[REDACTED]";

/// The response header carrying the request id (also the accepted request header).
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// The core header naming the node that answered.
pub const UPSTREAM_HEADER: &str = "x-pg-served-by";

/// The channel name used by the access log.
pub const CHANNEL: &str = "checkout";

/// Core response headers that keep their meaning through the edge.
///
/// `retry-after` and the `express-rate-limit` draft-6 set are produced by core (for example the
/// inbound `503` redelivery hint). The TypeScript edge drops them when it maps an error;
/// preserving them is safe and observable, and a gateway can honour the retry window.
pub const RELAYED_RATE_LIMIT_HEADERS: [&str; 5] = [
    "retry-after",
    "ratelimit-policy",
    "ratelimit-limit",
    "ratelimit-remaining",
    "ratelimit-reset",
];

const MAX_LOGGED_URL: usize = 512;
const MAX_STRING_LENGTH: usize = 256;

/// `SENSITIVE_KEY_PATTERN`, as a case-insensitive substring predicate.
///
/// The TypeScript pattern is a single large alternation; matching substrings keeps the same
/// outcomes for the field names the edge logs (`password`, `token`, `otp`, `email`, `phone`,
/// `authorization`, `apiKey`, `signature`, `cookie`, ...). `key` is included, exactly like the
/// original alternation, so `apiKey` and `monkey` are redacted.
const SENSITIVE_KEY_PARTS: [&str; 65] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "otp",
    "pin",
    "cvv",
    "cvc",
    "pan",
    "card_number",
    "card-number",
    "cardnumber",
    "authorization",
    "api_key",
    "api-key",
    "apikey",
    "private_key",
    "private-key",
    "privatekey",
    "credential",
    "cookie",
    "session",
    "signature",
    "nonce",
    "client_secret",
    "client-secret",
    "clientsecret",
    "encryption_key",
    "mtls",
    "key",
    "email",
    "e-mail",
    "e_mail",
    "phone",
    "msisdn",
    "mobile",
    "iban",
    "account_number",
    "account-number",
    "account-no",
    "accountno",
    "full_name",
    "full-name",
    "fullname",
    "first_name",
    "first-name",
    "firstname",
    "last_name",
    "last-name",
    "lastname",
    "holder_name",
    "holder-name",
    "holdername",
    "identity",
    "national_id",
    "national-id",
    "nationalid",
    "id_number",
    "id-number",
    "idnumber",
    "passport",
    "dob",
    "birth",
    "address",
];

fn sensitive_key(name: &str) -> bool {
    let lower = name.to_lowercase();
    if lower == "name" {
        return true;
    }
    SENSITIVE_KEY_PARTS.iter().any(|part| lower.contains(part))
}

const PATH_REDACTION_MARKERS: [(&str, usize); 5] = [
    ("/inbound/", 3),
    ("/pay/", 1),
    ("/return/", 1),
    ("/logs/", 1),
    ("/verify/certificate/", 1),
];

/// Capability path segments: `/inbound/<gw>/<env>/<token>`, `/pay/<key>`, `/return/<token>`,
/// `/logs/<attempt>`, `/verify/certificate/<id>`.
fn redact_path(path: &str) -> Cow<'_, str> {
    let mut output: Option<String> = None;
    let mut copied_up_to = 0usize;
    let mut pos = 0usize;
    while let Some(rel_slash) = path[pos..].find('/') {
        let slash = pos + rel_slash;
        let rest = &path[slash..];
        let mut matched = None;
        for &(marker, index) in &PATH_REDACTION_MARKERS {
            if rest.starts_with(marker) {
                matched = segment_range_after(path, slash + marker.len(), index);
                break;
            }
        }
        if let Some((seg_start, seg_end)) = matched {
            let out = output.get_or_insert_with(|| String::with_capacity(path.len()));
            out.push_str(&path[copied_up_to..seg_start]);
            out.push_str(REDACTED);
            copied_up_to = seg_end;
            pos = seg_end;
        } else {
            pos = slash + 1;
        }
    }
    match output {
        Some(mut out) => {
            out.push_str(&path[copied_up_to..]);
            Cow::Owned(out)
        }
        None => Cow::Borrowed(path),
    }
}

/// Returns the byte range `(start, end)` of the `index`-th segment starting at `start_pos`.
fn segment_range_after(path: &str, mut search: usize, index: usize) -> Option<(usize, usize)> {
    for _ in 1..index {
        let offset = path[search..].find('/')?;
        search += offset + 1;
    }
    let end = path[search..]
        .find(['/', '?'])
        .map_or(path.len(), |offset| search + offset);
    (end > search).then_some((search, end))
}

/// `redactUrl`: mask capability segments and sensitive query values, truncate others to 64.
#[must_use]
pub fn redact_url(url: &str) -> String {
    let query_index = url.find('?');
    let (path, query) = match query_index {
        Some(index) => (&url[..index], Some(&url[index + 1..])),
        None => (url, None),
    };
    let redacted_path = redact_path(path);
    let Some(query) = query else {
        return redacted_path.into_owned();
    };
    let mut parts = Vec::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, value) = pair.split_once('=').unwrap_or((pair, ""));
        // `URLSearchParams` decodes the key before the sensitive test, so `to%6ben=...` is the
        // same capability as `token=...`.
        let key = url::form_urlencoded::parse(format!("x={raw_key}").as_bytes())
            .next()
            .map(|(_, value)| value.into_owned())
            .unwrap_or_else(|| raw_key.to_owned());
        if sensitive_key(&key) {
            parts.push(format!("{key}={REDACTED}"));
        } else {
            let decoded = url::form_urlencoded::parse(format!("x={value}").as_bytes())
                .next()
                .map(|(_, value)| value.into_owned())
                .unwrap_or_default();
            let truncated: String = decoded.chars().take(64).collect();
            parts.push(format!(
                "{key}={}",
                url::form_urlencoded::byte_serialize(truncated.as_bytes()).collect::<String>()
            ));
        }
    }
    if parts.is_empty() {
        redacted_path.into_owned()
    } else {
        format!("{redacted_path}?{}", parts.join("&"))
    }
}

/// `redactSecrets`: masks sensitive keys at any depth and truncates long strings.
#[must_use]
pub fn redact_secrets(value: &Value) -> Value {
    redact_at(value, 0)
}

fn redact_at(value: &Value, depth: usize) -> Value {
    if depth > 8 {
        return Value::String("[TRUNCATED]".to_owned());
    }
    match value {
        Value::String(text) if text.chars().count() > MAX_STRING_LENGTH => {
            let mut truncated: String = text.chars().take(MAX_STRING_LENGTH).collect();
            truncated.push_str("...[truncated]");
            Value::String(truncated)
        }
        Value::Array(entries) => Value::Array(
            entries
                .iter()
                .map(|entry| redact_at(entry, depth + 1))
                .collect(),
        ),
        Value::Object(object) => {
            let mut output = Map::new();
            for (key, entry) in object {
                if sensitive_key(key) {
                    output.insert(key.clone(), Value::String(REDACTED.to_owned()));
                } else {
                    output.insert(key.clone(), redact_at(entry, depth + 1));
                }
            }
            Value::Object(output)
        }
        other => other.clone(),
    }
}

/// `redactHeaders`: a flat map where sensitive header names are masked.
#[must_use]
pub fn redact_headers(headers: &ntex::http::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            let name = name.as_str().to_owned();
            let value = if sensitive_key(&name) {
                REDACTED.to_owned()
            } else {
                value.to_str().unwrap_or_default().to_owned()
            };
            (name, value)
        })
        .collect()
}

/// One logged request.
#[derive(Debug, Clone)]
pub struct AccessRecord<'a> {
    pub request_id: &'a str,
    pub method: &'a str,
    /// The raw request path, before redaction.
    pub path: &'a str,
    /// The raw query string without the leading `?`.
    pub query: &'a str,
    pub status: u16,
    pub duration_ms: u64,
    /// SQL statements issued while serving the request. Always `0` at an edge (no SQL).
    pub db_queries: u32,
    /// Time spent in those statements. Always `0` at an edge.
    pub db_duration_ms: u64,
    /// The session subject when a session was parsed (checkout payer flows have none).
    pub actor_id: Option<&'a str>,
    /// The core node that answered, when the edge knows it.
    pub upstream: Option<&'a str>,
}

/// The exact fields of one access-log line, after redaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedFields {
    pub request_id: String,
    pub channel: &'static str,
    pub method: String,
    /// The redacted `originalUrl` (`path` plus `?query` when a query was present).
    pub path: String,
    pub status: u16,
    pub duration_ms: u64,
    pub db_queries: u32,
    pub db_duration_ms: u64,
    pub actor_id: String,
    pub upstream: String,
}

impl LoggedFields {
    /// Build the fields of one record, redacting the combined URL exactly like `redactUrl(originalUrl)`.
    #[must_use]
    pub fn from_record(entry: &AccessRecord<'_>) -> Self {
        let url = if entry.query.is_empty() {
            entry.path.to_owned()
        } else {
            format!("{}?{}", entry.path, entry.query)
        };
        Self {
            request_id: entry.request_id.to_owned(),
            channel: CHANNEL,
            method: entry.method.to_owned(),
            path: truncate(redact_url(&url), MAX_LOGGED_URL),
            status: entry.status,
            duration_ms: entry.duration_ms,
            db_queries: entry.db_queries,
            db_duration_ms: entry.db_duration_ms,
            actor_id: entry.actor_id.unwrap_or("-").to_owned(),
            upstream: entry.upstream.unwrap_or("-").to_owned(),
        }
    }
}

/// Emit the one access-log line of a request.
///
/// 5xx lines log at `error`, 4xx at `warn`, everything else at `info` (the TypeScript logger
/// routes `hasError || statusCode >= 500` to `console.error` and `>= 400` to `console.warn`).
///
/// Timing difference: TS logs on `res.finish` (after a stream closes); the edge logs when the
/// response head is ready. For a buffered response the duration is exact; for the status SSE it
/// is time-to-headers, because measuring the stream would require buffering it.
pub fn record(entry: &AccessRecord<'_>) {
    let fields = LoggedFields::from_record(entry);
    if fields.status >= 500 {
        tracing::error!(
            target: "checkout_edge::request",
            request_id = %fields.request_id,
            channel = fields.channel,
            method = %fields.method,
            path = %fields.path,
            status = fields.status,
            duration_ms = fields.duration_ms,
            db_queries = fields.db_queries,
            db_duration_ms = fields.db_duration_ms,
            actor_id = %fields.actor_id,
            upstream = %fields.upstream,
            "request"
        );
    } else if fields.status >= 400 {
        tracing::warn!(
            target: "checkout_edge::request",
            request_id = %fields.request_id,
            channel = fields.channel,
            method = %fields.method,
            path = %fields.path,
            status = fields.status,
            duration_ms = fields.duration_ms,
            db_queries = fields.db_queries,
            db_duration_ms = fields.db_duration_ms,
            actor_id = %fields.actor_id,
            upstream = %fields.upstream,
            "request"
        );
    } else {
        tracing::info!(
            target: "checkout_edge::request",
            request_id = %fields.request_id,
            channel = fields.channel,
            method = %fields.method,
            path = %fields.path,
            status = fields.status,
            duration_ms = fields.duration_ms,
            db_queries = fields.db_queries,
            db_duration_ms = fields.db_duration_ms,
            actor_id = %fields.actor_id,
            upstream = %fields.upstream,
            "request"
        );
    }
}

fn truncate(mut value: String, max: usize) -> String {
    if value.chars().count() <= max {
        return value;
    }
    value = value.chars().take(max.saturating_sub(3)).collect();
    value.push_str("...");
    value
}

/// Echo the resolved request id on a response, exactly once (`insert` replaces).
pub fn apply_request_id(headers: &mut ntex::http::HeaderMap, request_id: &str) {
    if let Ok(value) = HeaderValue::from_str(request_id) {
        headers.insert(HeaderName::from_static(REQUEST_ID_HEADER), value);
    }
}

/// Copy the core rate-limit/retry headers onto an edge response (`insert`, never append).
pub fn relay_rate_limit_headers(upstream: &CoreResponse, response: &mut HttpResponse) {
    for (name, value) in rate_limit_headers(upstream) {
        let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(&value),
        ) else {
            continue;
        };
        response.headers_mut().insert(name, value);
    }
}

/// The rate-limit/retry pairs of a core response.
#[must_use]
pub fn rate_limit_headers(upstream: &CoreResponse) -> Vec<(String, String)> {
    rate_limit_headers_from(&upstream.headers)
}

/// The rate-limit/retry pairs of a raw header list (buffered or streamed core response).
#[must_use]
pub fn rate_limit_headers_from(headers: &[(String, String)]) -> Vec<(String, String)> {
    RELAYED_RATE_LIMIT_HEADERS
        .iter()
        .filter_map(|name| {
            headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| ((*name).to_owned(), value.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ntex::http::StatusCode;
    use serde_json::json;

    #[test]
    fn capability_path_segments_are_masked() {
        assert_eq!(
            redact_url("/api/v1/inbound/gw/live/SECRETPATHTOKEN"),
            "/api/v1/inbound/gw/live/[REDACTED]"
        );
        let pay = redact_url("/api/v1/pay/LNKOKAY0001/logs/att_123/status");
        assert!(!pay.contains("LNKOKAY0001"));
        assert!(!pay.contains("att_123"));
        assert_eq!(
            redact_url("/api/v1/return/ATTEMPTTOKEN123?reference=R1&token=abc"),
            "/api/v1/return/[REDACTED]?reference=R1&token=[REDACTED]"
        );
        assert_eq!(
            redact_url("/api/v1/verify/certificate/opaquePublicId0123456789abcdef"),
            "/api/v1/verify/certificate/[REDACTED]"
        );
        assert!(matches!(redact_path("/health"), Cow::Borrowed("/health")));
        assert!(matches!(
            redact_path("/api/v1/unknown"),
            Cow::Borrowed("/api/v1/unknown")
        ));
    }

    #[test]
    fn non_sensitive_query_values_survive_and_are_capped() {
        let long = "x".repeat(100);
        let redacted = redact_url(&format!("/api/v1/pay/key/status?note={long}"));
        assert!(redacted.contains("note="));
        assert!(redacted.len() < 120);
    }

    #[test]
    fn an_encoded_sensitive_query_key_is_still_redacted() {
        let redacted = redact_url(
            "/api/v1/pay/LNKTESTKEY1/return?to%6ben=pg_live_secret&e%2Dmail=payer%40example.com",
        );
        assert!(redacted.contains("token=[REDACTED]"), "{redacted}");
        assert!(redacted.contains("e-mail=[REDACTED]"), "{redacted}");
        assert!(!redacted.contains("pg_live_secret"));
        assert!(!redacted.contains("payer"));
    }

    #[test]
    fn access_fields_combine_path_and_query_and_are_free_of_payer_secrets() {
        let fields = LoggedFields::from_record(&AccessRecord {
            request_id: "req-9",
            method: "POST",
            path: "/api/v1/pay/LNKTESTKEY1/logs/att_123/confirm",
            query: "token=pg_live_secret&otp=123456&note=ok",
            status: 502,
            duration_ms: 34,
            db_queries: 0,
            db_duration_ms: 0,
            actor_id: None,
            upstream: None,
        });
        assert_eq!(fields.request_id, "req-9");
        assert_eq!(fields.channel, "checkout");
        assert_eq!(fields.method, "POST");
        assert_eq!(
            fields.path,
            "/api/v1/pay/[REDACTED]/logs/[REDACTED]/confirm?token=[REDACTED]&otp=[REDACTED]&note=ok"
        );
        assert_eq!(fields.status, 502);
        assert_eq!(fields.duration_ms, 34);
        assert_eq!(fields.db_queries, 0);
        assert_eq!(fields.db_duration_ms, 0);
        assert_eq!(fields.actor_id, "-");
        assert_eq!(fields.upstream, "-");
        let debug = format!("{fields:?}");
        assert!(!debug.contains("pg_live_secret"));
        assert!(!debug.contains("123456"));
    }

    #[test]
    fn secrets_are_masked_at_any_depth() {
        let redacted = redact_secrets(&json!({
            "email": "merchant@example.com",
            "password": "super-secret",
            "nested": { "token": "pg_live_1", "authorization": "Bearer abc", "otp": "1234" },
            "list": [{ "apiKey": "key-1" }],
            "note": "visible",
            "amount": "100.0000",
        }));
        assert_eq!(redacted["email"], json!(REDACTED));
        assert_eq!(redacted["password"], json!(REDACTED));
        assert_eq!(redacted["nested"]["token"], json!(REDACTED));
        assert_eq!(redacted["nested"]["authorization"], json!(REDACTED));
        assert_eq!(redacted["nested"]["otp"], json!(REDACTED));
        assert_eq!(redacted["list"][0]["apiKey"], json!(REDACTED));
        assert_eq!(redacted["note"], json!("visible"));
        // `amount` is not a sensitive log key: money may be logged in a summary, never a payer secret.
        assert_eq!(redacted["amount"], json!("100.0000"));
    }

    #[test]
    fn long_values_are_truncated() {
        let redacted = redact_secrets(&json!({ "note": "x".repeat(400) }));
        let text = redacted["note"].as_str().expect("string");
        assert!(text.len() < 400);
        assert!(text.contains("[truncated]"));
    }

    #[test]
    fn headers_are_masked() {
        let mut headers = ntex::http::HeaderMap::new();
        headers.insert(
            ntex::http::header::HeaderName::from_static("authorization"),
            "Bearer abc".parse().expect("value"),
        );
        headers.insert(
            ntex::http::header::HeaderName::from_static("user-agent"),
            "checkout-front/1.0".parse().expect("value"),
        );
        let redacted = redact_headers(&headers);
        assert!(redacted.contains(&("authorization".to_owned(), REDACTED.to_owned())));
        assert!(redacted.contains(&("user-agent".to_owned(), "checkout-front/1.0".to_owned())));
    }

    #[test]
    fn request_ids_are_echoed_exactly_once() {
        let mut response = HttpResponse::new(StatusCode::OK);
        apply_request_id(response.headers_mut(), "req-1");
        apply_request_id(response.headers_mut(), "req-2");
        let values: Vec<&str> = response
            .headers()
            .get_all(REQUEST_ID_HEADER)
            .filter_map(|value| value.to_str().ok())
            .collect();
        assert_eq!(values, vec!["req-2"]);
    }

    #[test]
    fn a_header_injection_value_is_ignored() {
        let mut response = HttpResponse::new(StatusCode::OK);
        apply_request_id(response.headers_mut(), "req\r\nx-evil: 1");
        assert!(response.headers().get(REQUEST_ID_HEADER).is_none());
    }

    #[test]
    fn cookies_and_tokens_in_a_query_are_redacted() {
        let redacted = redact_url(
            "/api/v1/pay/key/return?token=pg_live_secret&cookie=session%3Dabc&otp=123456&note=ok",
        );
        assert!(redacted.contains("token=[REDACTED]"));
        assert!(redacted.contains("cookie=[REDACTED]"));
        assert!(redacted.contains("otp=[REDACTED]"));
        assert!(!redacted.contains("pg_live_secret"));
        assert!(!redacted.contains("123456"));
        assert!(redacted.contains("note=ok"));
    }

    #[test]
    fn rate_limit_headers_are_preserved_without_duplicates() {
        let upstream = CoreResponse {
            status: 503,
            headers: vec![
                ("retry-after".to_owned(), "30".to_owned()),
                ("ratelimit-limit".to_owned(), "10".to_owned()),
                ("x-secret".to_owned(), "do-not-relay".to_owned()),
            ],
            body: Vec::new(),
        };
        let mut response = HttpResponse::new(StatusCode::SERVICE_UNAVAILABLE);
        relay_rate_limit_headers(&upstream, &mut response);
        relay_rate_limit_headers(&upstream, &mut response);
        assert_eq!(
            response
                .headers()
                .get("retry-after")
                .and_then(|value| value.to_str().ok()),
            Some("30")
        );
        assert_eq!(response.headers().get_all("ratelimit-limit").count(), 1);
        assert!(response.headers().get("x-secret").is_none());
        assert_eq!(
            rate_limit_headers(&upstream),
            vec![
                ("retry-after".to_owned(), "30".to_owned()),
                ("ratelimit-limit".to_owned(), "10".to_owned())
            ]
        );
    }
}
