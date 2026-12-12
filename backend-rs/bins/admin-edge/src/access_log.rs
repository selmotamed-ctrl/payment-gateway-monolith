//! Request-id echo and the structured, redacted access log.
//!
//! Port of the observability half of `admin-back/lib/requestLogger/index.ts` (`resolveRequestId`,
//! `redactUrl`) and of `core-back/lib/storageEngine/dedicatedLogSink` (`HttpAccessLogRecord`):
//! one line per request with the request id, method, redacted path, status, duration, channel,
//! client address, actor and the core node that answered.
//!
//! The TypeScript edges resolve and forward `x-request-id` but never set the response header
//! (chapter 2 §2 says they should), and each `resolveRequestId(req)` call mints a *different*
//! UUID when the caller sent none. Track P follows the chapter and the stronger contract: the id
//! is resolved once per request, forwarded to core, used as the error `reference` and echoed on
//! the response with `insert` semantics (never twice).
//!
//! The fields mirror `HttpAccessLogRecord` (`core-back/lib/storageEngine/ports.ts`). The admin
//! edge issues no SQL (every read/write goes through core), so `db_queries`/`db_duration_ms` are
//! always zero and exist only so a collector can index one uniform record shape.
//!
//! Never logged: request or response bodies, cookies, credentials, card/PAN/CVV data, vault
//! material or any other secret. Only the fields on [`AccessRecord`] reach the log, and the URL
//! is passed through [`redacted_url`] first.

#![forbid(unsafe_code)]

use ntex::http::header::{HeaderName, HeaderValue};
use ntex::http::HeaderMap;
use ntex::web::HttpResponse;

use crate::client::CoreResponse;

/// The response header carrying the request id (also the accepted request header).
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// The core header naming the node that answered (`relayResponseHeaders`).
pub const UPSTREAM_HEADER: &str = "x-pg-served-by";

/// The channel name used by the access log.
pub const CHANNEL: &str = "admin";

/// Core response headers that keep their meaning through the edge.
///
/// `retry-after` and the `express-rate-limit` draft-6 set are produced by core (rate limits,
/// `503` redelivery hints). The TypeScript edge drops them when it maps an error; preserving them
/// is safe and observable (a client can honour the retry window instead of retrying at once).
pub const RELAYED_RATE_LIMIT_HEADERS: [&str; 5] = [
    "retry-after",
    "ratelimit-policy",
    "ratelimit-limit",
    "ratelimit-remaining",
    "ratelimit-reset",
];

/// Total characters of the logged URL (path + redacted query).
const MAX_LOGGED_URL: usize = 512;
/// Characters kept from one non-sensitive query value (`value.slice(0, 64)`).
const MAX_QUERY_VALUE: usize = 64;
/// Characters kept from a parsed session subject.
const MAX_ACTOR: usize = 128;

const REDACTED: &str = "[REDACTED]";

/// `SENSITIVE_KEY_PATTERN`, as a case-insensitive substring predicate.
///
/// The TypeScript pattern is one large alternation (`e[_-]?mail`, `card[_-]?number`,
/// `account[_-]?(number|no)`, `^name$`, …); spelling out the separator-less variants keeps the
/// same outcomes. `key` is included exactly like the original, so `apiKey` and `monkey` are
/// redacted.
const SENSITIVE_KEY_PARTS: [&str; 66] = [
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
    "encryptionkey",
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
    "account-no",
    "accountno",
    "accountnumber",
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

/// One logged request.
#[derive(Debug, Clone)]
pub struct AccessRecord<'a> {
    pub request_id: &'a str,
    pub method: &'a str,
    /// The raw request path (`req.path`), before redaction.
    pub path: &'a str,
    /// The raw query string without the leading `?`.
    pub query: &'a str,
    pub status: u16,
    pub duration_ms: u64,
    /// SQL statements issued while serving the request. Always `0` at an edge (no SQL).
    pub db_queries: u32,
    /// Time spent in those statements. Always `0` at an edge.
    pub db_duration_ms: u64,
    /// The resolved client address (`resolveClientIp`), never a raw forwarded header.
    pub client_ip: &'a str,
    /// The session subject when a session was parsed, never the token.
    pub actor_id: Option<&'a str>,
    /// The core node that answered, when the edge knows it.
    pub upstream: Option<&'a str>,
}

/// The exact fields of one access-log line, after redaction.
///
/// Kept separate from [`record`] so the shape can be asserted in tests without installing a
/// tracing subscriber. Absent actor/upstream values use the same `-` placeholder as the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggedFields {
    pub request_id: String,
    pub channel: &'static str,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub duration_ms: u64,
    pub db_queries: u32,
    pub db_duration_ms: u64,
    pub client_ip: String,
    pub actor_id: String,
    pub upstream: String,
}

impl LoggedFields {
    /// Build the fields of one record, redacting the URL.
    #[must_use]
    pub fn from_record(entry: &AccessRecord<'_>) -> Self {
        Self {
            request_id: entry.request_id.to_owned(),
            channel: CHANNEL,
            method: entry.method.to_owned(),
            path: redacted_url(entry.path, entry.query),
            status: entry.status,
            duration_ms: entry.duration_ms,
            db_queries: entry.db_queries,
            db_duration_ms: entry.db_duration_ms,
            client_ip: entry.client_ip.to_owned(),
            actor_id: entry.actor_id.unwrap_or("-").to_owned(),
            upstream: entry.upstream.unwrap_or("-").to_owned(),
        }
    }
}

/// `redactUrl`: mask sensitive query values, truncate the rest and bound the whole line.
#[must_use]
pub fn redacted_url(path: &str, query: &str) -> String {
    let mut parts = Vec::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, value) = pair.split_once('=').unwrap_or((pair, ""));
        // `URLSearchParams` decodes the key before the sensitive test, so `to%6ben=...` is the
        // same capability as `token=...`. Decode first and log the decoded name.
        let key = decode_form_component(raw_key);
        if sensitive_key(&key) {
            parts.push(format!("{key}={REDACTED}"));
        } else {
            parts.push(format!("{key}={}", encode_value(value)));
        }
    }
    let mut output = path.to_owned();
    if !parts.is_empty() {
        output.push('?');
        output.push_str(&parts.join("&"));
    }
    truncate(output, MAX_LOGGED_URL)
}

fn decode_form_component(value: &str) -> String {
    url::form_urlencoded::parse(format!("x={value}").as_bytes())
        .next()
        .map(|(_, value)| value.into_owned())
        .unwrap_or_else(|| value.to_owned())
}

/// `encodeURIComponent(value.slice(0, 64))` after URLSearchParams decoding.
///
/// `form_urlencoded::byte_serialize` is close, but it writes a space as `+` and escapes `!'()~`,
/// which `encodeURIComponent` leaves alone. The log is compared with the TS line, so the exact
/// `encodeURIComponent` alphabet is emitted.
fn encode_value(value: &str) -> String {
    let decoded = decode_form_component(value);
    let truncated: String = decoded.chars().take(MAX_QUERY_VALUE).collect();
    let mut encoded = String::with_capacity(truncated.len());
    for byte in truncated.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    encoded
}

fn truncate(mut value: String, max: usize) -> String {
    if value.chars().count() <= max {
        return value;
    }
    let keep = max.saturating_sub(3);
    value = value.chars().take(keep).collect();
    value.push_str("...");
    value
}

/// Emit the one access-log line of a request.
///
/// 5xx lines log at `error`, 4xx at `warn`, everything else at `info` — the same routing as the
/// TypeScript logger (`hasError || statusCode >= 500` → `console.error`, `hasWarn || >= 400` →
/// `console.warn`). The fields are structured, so a log shipper can index them without parsing
/// the message.
pub fn record(entry: &AccessRecord<'_>) {
    let fields = LoggedFields::from_record(entry);
    if fields.status >= 500 {
        tracing::error!(
            target: "admin_edge::request",
            request_id = %fields.request_id,
            channel = fields.channel,
            method = %fields.method,
            path = %fields.path,
            status = fields.status,
            duration_ms = fields.duration_ms,
            db_queries = fields.db_queries,
            db_duration_ms = fields.db_duration_ms,
            client_ip = %fields.client_ip,
            actor_id = %fields.actor_id,
            upstream = %fields.upstream,
            "request"
        );
    } else if fields.status >= 400 {
        tracing::warn!(
            target: "admin_edge::request",
            request_id = %fields.request_id,
            channel = fields.channel,
            method = %fields.method,
            path = %fields.path,
            status = fields.status,
            duration_ms = fields.duration_ms,
            db_queries = fields.db_queries,
            db_duration_ms = fields.db_duration_ms,
            client_ip = %fields.client_ip,
            actor_id = %fields.actor_id,
            upstream = %fields.upstream,
            "request"
        );
    } else {
        tracing::info!(
            target: "admin_edge::request",
            request_id = %fields.request_id,
            channel = fields.channel,
            method = %fields.method,
            path = %fields.path,
            status = fields.status,
            duration_ms = fields.duration_ms,
            db_queries = fields.db_queries,
            db_duration_ms = fields.db_duration_ms,
            client_ip = %fields.client_ip,
            actor_id = %fields.actor_id,
            upstream = %fields.upstream,
            "request"
        );
    }
}

/// The session subject of a request, for the access log only (never trusted for authorization).
///
/// Accepts the bearer header and, in cookie mode, the admin session cookie. The signature is not
/// verified here: core re-verifies every credential, and this value only names the actor.
#[must_use]
pub fn actor_of(headers: &HeaderMap) -> Option<String> {
    let authorization = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if let Some(subject) = crate::auth::subject_of(authorization.as_deref()) {
        return sanitize_subject(subject);
    }
    if authorization.is_some() {
        // A credential was supplied but is not a readable session (for example an API token):
        // do not attribute the request to an unrelated cookie.
        return None;
    }
    let cookie = headers.get("cookie").and_then(|value| value.to_str().ok());
    let token = pg_edge::read_session_cookie(cookie, pg_edge::ADMIN_SESSION_COOKIE_NAME)?;
    let header = format!("Bearer {token}");
    crate::auth::subject_of(Some(header.as_str())).and_then(sanitize_subject)
}

fn sanitize_subject(subject: String) -> Option<String> {
    let cleaned: String = subject
        .chars()
        .filter(|character| character.is_ascii_graphic() && !matches!(character, '"' | '\\'))
        .take(MAX_ACTOR)
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// Echo the resolved request id on a response, exactly once (`insert` replaces).
pub fn apply_request_id(headers: &mut HeaderMap, request_id: &str) {
    if let Ok(value) = HeaderValue::from_str(request_id) {
        headers.insert(HeaderName::from_static(REQUEST_ID_HEADER), value);
    }
}

/// The caller's `x-request-id`, when exactly one readable line is present.
///
/// Node joins duplicate header lines into `a, b`, which fails `resolveRequestId`'s alphabet
/// check and produces a fresh UUID. Treating a repeated line the same way keeps the edge from
/// preferring one of two conflicting ids.
#[must_use]
pub fn incoming_request_id(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(REQUEST_ID_HEADER);
    let first = values.next()?.to_str().ok()?;
    if values.next().is_some() {
        return None;
    }
    Some(first)
}

/// Copy the core rate-limit/retry headers onto an edge response.
///
/// Only the fixed allow-list is copied, each with `insert` semantics, so a header can never be
/// duplicated and no other core header leaks to the client.
pub fn relay_rate_limit_headers(upstream: &CoreResponse, response: &mut HttpResponse) {
    for name in RELAYED_RATE_LIMIT_HEADERS {
        let Some(value) = upstream.header(name) else {
            continue;
        };
        let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(value),
        ) else {
            continue;
        };
        response.headers_mut().insert(name, value);
    }
}

/// `true` when a query value must never be logged (`token`, `cookie`, `otp`, …).
#[cfg(test)]
fn is_sensitive_key(name: &str) -> bool {
    sensitive_key(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;
    use ntex::http::StatusCode;
    use pg_upstream::HeaderSet;

    fn core_response(headers: &[(&str, &str)]) -> CoreResponse {
        CoreResponse {
            status: 200,
            headers: HeaderSet::from_pairs(headers),
            body: Bytes::new(),
        }
    }

    #[test]
    fn request_ids_are_echoed_exactly_once() {
        let mut response = HttpResponse::new(StatusCode::OK);
        apply_request_id(response.headers_mut(), "req-1");
        assert_eq!(
            response
                .headers()
                .get(REQUEST_ID_HEADER)
                .and_then(|value| value.to_str().ok()),
            Some("req-1")
        );
        // A second application replaces instead of appending.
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
    fn a_repeated_request_id_is_not_preferred() {
        let mut headers = HeaderMap::new();
        let name = HeaderName::from_static(REQUEST_ID_HEADER);
        headers.append(name.clone(), HeaderValue::from_static("req-1"));
        headers.append(name.clone(), HeaderValue::from_static("req-2"));
        assert_eq!(incoming_request_id(&headers), None);

        let mut single = HeaderMap::new();
        single.insert(name, HeaderValue::from_static("  req-3  "));
        // The value itself is trimmed by `request_id_from_header`, not here.
        assert_eq!(incoming_request_id(&single), Some("  req-3  "));
        assert_eq!(
            pg_http::request_id::request_id_from_header(incoming_request_id(&single)).as_str(),
            "req-3"
        );
    }

    #[test]
    fn query_tokens_cookies_and_otps_are_redacted() {
        let url = redacted_url(
            "/api/v1/admin/search",
            "q=merchant&token=pg_live_secret&cookie=session%3Dabc&otp=123456&page=2",
        );
        assert_eq!(
            url,
            "/api/v1/admin/search?q=merchant&token=[REDACTED]&cookie=[REDACTED]&otp=[REDACTED]&page=2"
        );
        assert!(!url.contains("pg_live_secret"));
        assert!(!url.contains("123456"));
    }

    /// `URLSearchParams` decodes the key before the sensitive test, so a percent-encoded name is
    /// still the same capability. The old implementation tested the raw `to%6ben` and leaked the
    /// token value.
    #[test]
    fn a_percent_encoded_sensitive_key_is_redacted() {
        let url = redacted_url(
            "/api/v1/admin/search",
            "to%6ben=pg_live_secret&pa%73sword=hunter2&oauth_token=abc",
        );
        assert_eq!(
            url,
            "/api/v1/admin/search?token=[REDACTED]&password=[REDACTED]&oauth_token=[REDACTED]"
        );
        assert!(!url.contains("pg_live_secret"));
        assert!(!url.contains("hunter2"));
        assert!(!url.contains("abc"));
    }

    #[test]
    fn non_sensitive_values_survive_and_are_bounded() {
        let long = "x".repeat(200);
        let url = redacted_url("/api/v1/admin/merchants", &format!("note={long}"));
        assert!(url.starts_with("/api/v1/admin/merchants?note="));
        assert!(url.chars().count() < 120, "one value is capped at 64 chars");

        let path = "/api/v1/admin/".to_owned() + &"a".repeat(2_000);
        let bounded = redacted_url(&path, "");
        assert!(bounded.chars().count() <= MAX_LOGGED_URL);
        assert!(bounded.ends_with("..."));
    }

    /// `encodeURIComponent`, not `form_urlencoded`: a space is `%20` and `!'()~` stay literal.
    #[test]
    fn query_values_are_encoded_like_encode_uri_component() {
        let url = redacted_url("/api/v1/admin/merchants", "search=a%20b%2Fc%21d~e-f.g_h");
        assert_eq!(url, "/api/v1/admin/merchants?search=a%20b%2Fc!d~e-f.g_h");
    }

    #[test]
    fn the_actor_is_the_subject_never_the_token() {
        use base64::Engine as _;
        let header = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(
            br#"{"typ":"session","sub":"11111111-2222-4333-8444-555555555555","exp":9999999999}"#,
        );
        let token = format!("{header}.{payload}.signature");
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("authorization"),
            HeaderValue::from_str(&format!("Bearer {token}")).expect("value"),
        );
        assert_eq!(
            actor_of(&headers).as_deref(),
            Some("11111111-2222-4333-8444-555555555555")
        );
        assert!(!actor_of(&headers)
            .unwrap_or_default()
            .contains(token.as_str()));

        let mut cookie_only = HeaderMap::new();
        cookie_only.insert(
            HeaderName::from_static("cookie"),
            HeaderValue::from_str(&format!("pg_admin_session={token}")).expect("value"),
        );
        assert_eq!(
            actor_of(&cookie_only).as_deref(),
            Some("11111111-2222-4333-8444-555555555555")
        );
    }

    #[test]
    fn a_cookie_that_is_not_a_session_yields_no_actor() {
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("cookie"),
            HeaderValue::from_static("other=1"),
        );
        assert!(actor_of(&headers).is_none());
    }

    #[test]
    fn rate_limit_headers_are_preserved_without_duplicates() {
        let upstream = core_response(&[
            ("retry-after", "30"),
            ("ratelimit-limit", "10"),
            ("ratelimit-remaining", "0"),
            ("x-secret", "do-not-relay"),
        ]);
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
    }

    #[test]
    fn a_missing_rate_limit_header_is_not_invented() {
        let upstream = core_response(&[("content-type", "application/json")]);
        let mut response = HttpResponse::new(StatusCode::OK);
        relay_rate_limit_headers(&upstream, &mut response);
        assert!(response.headers().get("retry-after").is_none());
        assert!(response.headers().get("ratelimit-limit").is_none());
    }

    #[test]
    fn sensitive_names_match_the_typescript_pattern() {
        for name in [
            "token",
            "linkKey",
            "api_key",
            "session",
            "otp",
            "pan",
            "email",
            "e-mail",
            "e_mail",
            "fullname",
            "firstname",
            "lastname",
            "holdername",
            "accountnumber",
            "nationalid",
            "idnumber",
            "encryptionkey",
        ] {
            assert!(is_sensitive_key(name), "{name}");
        }
        for name in ["page", "status", "q", "currency", "from", "to"] {
            assert!(!is_sensitive_key(name), "{name}");
        }
    }

    #[test]
    fn the_logged_shape_carries_every_access_log_field() {
        let fields = LoggedFields::from_record(&AccessRecord {
            request_id: "req-1",
            method: "POST",
            path: "/api/v1/admin/merchants",
            query: "token=secret&page=2",
            status: 500,
            duration_ms: 42,
            db_queries: 0,
            db_duration_ms: 0,
            client_ip: "10.1.2.3",
            actor_id: Some("u-1"),
            upstream: Some("core-1"),
        });
        assert_eq!(fields.request_id, "req-1");
        assert_eq!(fields.channel, "admin");
        assert_eq!(fields.method, "POST");
        assert_eq!(
            fields.path,
            "/api/v1/admin/merchants?token=[REDACTED]&page=2"
        );
        assert_eq!(fields.status, 500);
        assert_eq!(fields.duration_ms, 42);
        assert_eq!(fields.db_queries, 0);
        assert_eq!(fields.db_duration_ms, 0);
        assert_eq!(fields.client_ip, "10.1.2.3");
        assert_eq!(fields.actor_id, "u-1");
        assert_eq!(fields.upstream, "core-1");
        // Absent values use the same placeholder as the line.
        let anonymous = LoggedFields::from_record(&AccessRecord {
            request_id: "req-2",
            method: "GET",
            path: "/health",
            query: "",
            status: 200,
            duration_ms: 1,
            db_queries: 0,
            db_duration_ms: 0,
            client_ip: "127.0.0.1",
            actor_id: None,
            upstream: None,
        });
        assert_eq!(anonymous.actor_id, "-");
        assert_eq!(anonymous.upstream, "-");
        assert_eq!(anonymous.path, "/health");
    }
}
