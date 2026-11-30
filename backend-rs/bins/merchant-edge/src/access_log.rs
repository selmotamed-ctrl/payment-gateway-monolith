//! Request-id echo and the structured, redacted access log.
//!
//! Port of the observability half of `merchant-back/lib/requestLogger/index.ts`
//! (`resolveRequestId`, `redactUrl`) and of `core-back/lib/storageEngine/dedicatedLogSink`
//! (`HttpAccessLogRecord`): one line per request with the request id, method, redacted path,
//! status, duration, channel, actor and the core node that answered.
//!
//! The TypeScript edges resolve and forward `x-request-id` but never set the response header
//! (chapter 2 §2 says they should). Track P now follows the chapter: the resolved id is echoed on
//! every response with `insert` semantics, so a response never carries the header twice.
//!
//! Never logged: request or response bodies, cookies, credentials, card/PAN/CVV data, vault
//! material or any other secret. Only the fields on [`AccessRecord`] reach the log, and the URL
//! is passed through [`redacted_url`] first. The merchant link key in `/external/links/<key>` is
//! a capability and is masked exactly like the TypeScript `SENSITIVE_PATH_RULES` entry.

#![forbid(unsafe_code)]

use base64::Engine as _;
use http::HeaderMap;
use ntex::http::header::{HeaderName, HeaderValue};
use serde_json::Value;

use crate::upstream::CoreResponse;

/// The response header carrying the request id (also the accepted request header).
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// The core header naming the node that answered.
pub const UPSTREAM_HEADER: &str = "x-pg-served-by";

/// The channel name used by the access log.
pub const CHANNEL: &str = "merchant";

/// Core response headers that keep their meaning through the edge.
///
/// `retry-after` and the `express-rate-limit` draft-6 set are produced by core (rate limits,
/// `503` redelivery hints). The TypeScript edge drops them when it maps an error; preserving them
/// is safe and observable.
pub const RELAYED_RATE_LIMIT_HEADERS: [&str; 5] = [
    "retry-after",
    "ratelimit-policy",
    "ratelimit-limit",
    "ratelimit-remaining",
    "ratelimit-reset",
];

const MAX_LOGGED_URL: usize = 512;
const MAX_QUERY_VALUE: usize = 64;
const MAX_ACTOR: usize = 128;

const REDACTED: &str = "[REDACTED]";

/// `SENSITIVE_KEY_PATTERN`, as a case-insensitive substring predicate.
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
    pub path: &'a str,
    pub query: &'a str,
    pub status: u16,
    pub duration_ms: u64,
    pub actor_id: Option<&'a str>,
    pub upstream: Option<&'a str>,
}

/// `redactUrl`: mask the capability path segment and sensitive query values, bound the line.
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
    let mut output = redact_path(path);
    if !parts.is_empty() {
        output.push('?');
        output.push_str(&parts.join("&"));
    }
    truncate(output, MAX_LOGGED_URL)
}

/// `SENSITIVE_PATH_RULES = [/\/external\/links\/([^/?]+)/]`.
fn redact_path(path: &str) -> String {
    const MARKER: &str = "/external/links/";
    let Some(start) = path.find(MARKER) else {
        return path.to_owned();
    };
    let secret_start = start + MARKER.len();
    let secret_end = path[secret_start..]
        .find('/')
        .map_or(path.len(), |offset| secret_start + offset);
    if secret_end <= secret_start {
        return path.to_owned();
    }
    let mut output = String::with_capacity(path.len());
    output.push_str(&path[..secret_start]);
    output.push_str(REDACTED);
    output.push_str(&path[secret_end..]);
    output
}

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
    value = value.chars().take(max.saturating_sub(3)).collect();
    value.push_str("...");
    value
}

/// Emit the one access-log line of a request.
pub fn record(entry: &AccessRecord<'_>) {
    let url = redacted_url(entry.path, entry.query);
    let actor = entry.actor_id.unwrap_or("-");
    let upstream = entry.upstream.unwrap_or("-");
    if entry.status >= 400 {
        tracing::warn!(
            target: "merchant_edge::request",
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
            target: "merchant_edge::request",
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
/// Accepts the bearer header and, in cookie mode, the merchant session cookie. The signature is
/// not verified here: core re-verifies every credential, and this value only names the actor.
#[must_use]
pub fn actor_of(headers: &HeaderMap) -> Option<String> {
    let authorization = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok());
    if let Some(subject) = authorization.and_then(subject_of) {
        return sanitize_subject(subject);
    }
    if authorization.is_some() {
        // A credential was supplied but is not a readable session (for example an API token):
        // do not attribute the request to an unrelated cookie.
        return None;
    }
    let cookie = crate::http::header_value(headers, "cookie");
    let token =
        pg_edge::read_session_cookie(cookie.as_deref(), pg_edge::MERCHANT_SESSION_COOKIE_NAME)?;
    let header = format!("Bearer {token}");
    subject_of(header.as_str()).and_then(sanitize_subject)
}

fn subject_of(authorization: &str) -> Option<String> {
    let mut parts = authorization.split(' ');
    let scheme = parts.next()?;
    let token = parts.next()?;
    if parts.next().is_some() || !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let payload = token.split('.').nth(1)?;
    let decoded = decode_segment(payload)?;
    let value: Value = serde_json::from_str(&decoded).ok()?;
    let subject = value.as_object()?.get("sub")?.as_str()?;
    Some(subject.to_owned())
}

fn decode_segment(segment: &str) -> Option<String> {
    let padded = match segment.len() % 4 {
        0 => segment.to_owned(),
        2 => format!("{segment}=="),
        3 => format!("{segment}="),
        _ => return None,
    };
    let bytes = base64::engine::general_purpose::URL_SAFE
        .decode(padded.as_bytes())
        .ok()?;
    String::from_utf8(bytes).ok()
}

fn sanitize_subject(subject: String) -> Option<String> {
    let cleaned: String = subject
        .chars()
        .filter(|character| character.is_ascii_graphic() && !matches!(character, '"' | '\\'))
        .take(MAX_ACTOR)
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// Copy the core rate-limit/retry headers onto an edge response (`insert`, never append).
pub fn relay_rate_limit_headers(upstream: &CoreResponse, response: &mut ntex::web::HttpResponse) {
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

/// The rate-limit/retry pairs of a core response, for an [`crate::error::EdgeApiError`] that is
/// rendered later.
#[must_use]
pub fn rate_limit_headers(upstream: &CoreResponse) -> Vec<(String, String)> {
    RELAYED_RATE_LIMIT_HEADERS
        .iter()
        .filter_map(|name| {
            upstream
                .header(name)
                .map(|value| ((*name).to_owned(), value.to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upstream::CoreResponse;
    use http::HeaderValue;
    use ntex::http::StatusCode;
    use ntex::web::HttpResponse;

    fn core_response(headers: &[(&str, &str)]) -> CoreResponse {
        CoreResponse {
            status: 200,
            headers: headers
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
            body: Vec::new(),
        }
    }

    #[test]
    fn the_link_key_is_masked_and_query_tokens_are_redacted() {
        let url = redacted_url(
            "/api/v1/external/links/link_CAPABILITY_KEY/cancel",
            "token=pg_live_secret&cookie=session%3Dabc&otp=123456&note=ok",
        );
        assert_eq!(
            url,
            "/api/v1/external/links/[REDACTED]/cancel?token=[REDACTED]&cookie=[REDACTED]&otp=[REDACTED]&note=ok"
        );
        assert!(!url.contains("CAPABILITY"));
        assert!(!url.contains("pg_live_secret"));
    }

    #[test]
    fn a_link_key_without_a_trailing_segment_is_masked() {
        assert_eq!(
            redacted_url("/api/v1/external/links/link_KEY", ""),
            "/api/v1/external/links/[REDACTED]"
        );
    }

    #[test]
    fn non_sensitive_values_survive_and_are_bounded() {
        let long = "x".repeat(200);
        let url = redacted_url("/api/v1/merchant/wallets", &format!("note={long}"));
        assert!(url.starts_with("/api/v1/merchant/wallets?note="));
        assert!(url.chars().count() < 120, "one value is capped at 64 chars");

        let path = "/api/v1/merchant/".to_owned() + &"a".repeat(2_000);
        let bounded = redacted_url(&path, "");
        assert!(bounded.chars().count() <= MAX_LOGGED_URL);
        assert!(bounded.ends_with("..."));
    }

    #[test]
    fn the_actor_is_the_subject_never_the_token() {
        let header = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(br#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(
            br#"{"typ":"session","sub":"11111111-2222-4333-8444-555555555555","exp":9999999999}"#,
        );
        let token = format!("{header}.{payload}.signature");
        let mut headers = HeaderMap::new();
        headers.insert(
            "authorization",
            HeaderValue::from_str(&format!("Bearer {token}")).expect("value"),
        );
        assert_eq!(
            actor_of(&headers).as_deref(),
            Some("11111111-2222-4333-8444-555555555555")
        );

        let mut cookie_only = HeaderMap::new();
        cookie_only.insert(
            "cookie",
            HeaderValue::from_str(&format!("pg_merchant_session={token}")).expect("value"),
        );
        assert_eq!(
            actor_of(&cookie_only).as_deref(),
            Some("11111111-2222-4333-8444-555555555555")
        );
    }

    #[test]
    fn a_cookie_that_is_not_a_session_yields_no_actor() {
        let mut headers = HeaderMap::new();
        headers.insert("cookie", HeaderValue::from_static("other=1"));
        assert!(actor_of(&headers).is_none());
    }

    #[test]
    fn rate_limit_headers_are_preserved_without_duplicates() {
        let upstream = core_response(&[
            ("retry-after", "30"),
            ("ratelimit-limit", "10"),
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
        assert_eq!(
            rate_limit_headers(&upstream),
            vec![
                ("retry-after".to_owned(), "30".to_owned()),
                ("ratelimit-limit".to_owned(), "10".to_owned())
            ]
        );
    }
}
