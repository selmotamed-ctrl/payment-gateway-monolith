//! Request-id echo and the structured, redacted access log.
//!
//! Port of the observability half of `admin-back/lib/requestLogger/index.ts` (`resolveRequestId`,
//! `redactUrl`) and of `core-back/lib/storageEngine/dedicatedLogSink` (`HttpAccessLogRecord`):
//! one line per request with the request id, method, redacted path, status, duration, channel,
//! actor and the core node that answered.
//!
//! The TypeScript edges resolve and forward `x-request-id` but never set the response header
//! (chapter 2 §2 says they should). Track P now follows the chapter: the resolved id is echoed on
//! every response with `insert` semantics, so a response never carries the header twice.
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
/// The TypeScript pattern is one large alternation; matching substrings keeps the same outcomes
/// for the query names the edge logs. `key` is included exactly like the original, so `apiKey`
/// and `monkey` are redacted.
const SENSITIVE_KEY_PARTS: [&str; 56] = [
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
    "phone",
    "msisdn",
    "mobile",
    "iban",
    "account_number",
    "account-no",
    "accountno",
    "full_name",
    "full-name",
    "first_name",
    "first-name",
    "last_name",
    "last-name",
    "holder_name",
    "holder-name",
    "identity",
    "national_id",
    "national-id",
    "id_number",
    "id-number",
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
    /// The session subject when a session was parsed, never the token.
    pub actor_id: Option<&'a str>,
    /// The core node that answered, when the edge knows it.
    pub upstream: Option<&'a str>,
}

/// `redactUrl`: mask sensitive query values, truncate the rest and bound the whole line.
#[must_use]
pub fn redacted_url(path: &str, query: &str) -> String {
    let mut parts = Vec::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if sensitive_key(key) {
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

/// `encodeURIComponent(value.slice(0, 64))` after URLSearchParams decoding.
fn encode_value(value: &str) -> String {
    let decoded = url::form_urlencoded::parse(format!("x={value}").as_bytes())
        .next()
        .map(|(_, value)| value.into_owned())
        .unwrap_or_default();
    let truncated: String = decoded.chars().take(MAX_QUERY_VALUE).collect();
    url::form_urlencoded::byte_serialize(truncated.as_bytes()).collect()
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
/// 4xx/5xx lines log at `warn` (the TypeScript logger routes them to `console.warn`/`error`),
/// everything else at `info`. The fields are structured, so a log shipper can index them without
/// parsing the message.
pub fn record(entry: &AccessRecord<'_>) {
    let url = redacted_url(entry.path, entry.query);
    let actor = entry.actor_id.unwrap_or("-");
    let upstream = entry.upstream.unwrap_or("-");
    if entry.status >= 400 {
        tracing::warn!(
            target: "admin_edge::request",
            request_id = entry.request_id,
            channel = CHANNEL,
            method = entry.method,
            path = %url,
            status = entry.status,
            duration_ms = entry.duration_ms,
            actor_id = actor,
            upstream = upstream,
            "request"
        );
    } else {
        tracing::info!(
            target: "admin_edge::request",
            request_id = entry.request_id,
            channel = CHANNEL,
            method = entry.method,
            path = %url,
            status = entry.status,
            duration_ms = entry.duration_ms,
            actor_id = actor,
            upstream = upstream,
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
            "token", "linkKey", "api_key", "session", "otp", "pan", "email",
        ] {
            assert!(is_sensitive_key(name), "{name}");
        }
        for name in ["page", "status", "q", "currency", "from", "to"] {
            assert!(!is_sensitive_key(name), "{name}");
        }
    }
}
