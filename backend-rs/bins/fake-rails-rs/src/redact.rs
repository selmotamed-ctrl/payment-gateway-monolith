//! S-SEC-10: redaction of credential-bearing request headers before they are stored or shown.
//!
//! The TypeScript emulator stores the raw inbound header map on `fake_step_events` and returns it
//! from the portal; that makes a leaked bearer token, session cookie or API key readable forever in
//! the tester UI. The Rust port keeps the rest of the header map (gateway simulators need the
//! request shape) but replaces credential values with [`REDACTED`] both when a step event is
//! written and when one is read, so pre-existing rows are hidden too.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde_json::{Map, Value};

/// Replacement written in place of a sensitive header value.
pub const REDACTED: &str = "[REDACTED]";

/// Whether a header name carries a credential.
///
/// The explicit list covers the names the emulator and its clients use today; the suffix rules
/// catch gateway/proxy variants (`x-pg-api-key`, `x-csrf-token`, `x-session-cookie`, …).
#[must_use]
pub fn is_sensitive_header(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "set-cookie"
            | "x-api-key"
            | "api-key"
            | "apikey"
            | "x-auth-token"
            | "x-access-token"
            | "x-fake-rails-control-token"
            | "x-fake-rails-seeder-token"
            | "x-fake-rails-control-signature"
            | "x-fake-rails-seeder-signature"
            | "x-hosted-action-token"
    ) || lower.contains("api-key")
        || lower.contains("apikey")
        || lower.contains("cookie")
        || lower.contains("authorization")
        || lower.ends_with("-token")
        || lower == "token"
}

/// Redacts one header value, keeping the header name (the portal shows which credentials the
/// caller presented without exposing them).
#[must_use]
pub fn redact_header_value(name: &str, value: &str) -> String {
    if is_sensitive_header(name) {
        REDACTED.to_owned()
    } else {
        value.to_owned()
    }
}

/// Redacts a header map.
#[must_use]
pub fn redact_headers(headers: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    headers
        .iter()
        .map(|(name, value)| (name.clone(), redact_header_value(name, value)))
        .collect()
}

/// Redacts a JSON object of headers (the stored `request_headers_json` shape). Returns `None` when
/// the value is not a JSON object so callers keep the original untouched.
#[must_use]
pub fn redact_headers_json(raw: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(raw).ok()?;
    let Value::Object(object) = parsed else {
        return None;
    };
    let mut redacted = Map::with_capacity(object.len());
    for (name, value) in object {
        let value = match value {
            Value::String(text) => Value::String(redact_header_value(&name, &text)),
            // A non-string value still came from the same header name; hide it entirely.
            other => {
                if is_sensitive_header(&name) {
                    Value::String(REDACTED.to_owned())
                } else {
                    other
                }
            }
        };
        redacted.insert(name, value);
    }
    serde_json::to_string(&Value::Object(redacted)).ok()
}

/// Redacts the stored header JSON field of one step-event row (used by the read path).
pub fn redact_step_event(value: &mut Value) {
    let Some(Value::String(raw)) = value.get_mut("request_headers_json") else {
        return;
    };
    if let Some(redacted) = redact_headers_json(raw) {
        *raw = redacted;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("content-type".to_owned(), "application/json".to_owned()),
            ("authorization".to_owned(), "Bearer secret-token".to_owned()),
            ("Authorization ".to_owned(), "Bearer spaced".to_owned()),
            ("cookie".to_owned(), "tester=abc".to_owned()),
            ("x-api-key".to_owned(), "key-123".to_owned()),
            ("x-pg-api-key".to_owned(), "key-456".to_owned()),
            ("x-csrf-token".to_owned(), "csrf-789".to_owned()),
            (
                "x-fake-rails-seeder-token".to_owned(),
                "seed-secret".to_owned(),
            ),
            ("x-gateway-signature".to_owned(), "abc123".to_owned()),
        ])
    }

    #[test]
    fn sensitive_header_values_are_redacted_and_others_kept() {
        let redacted = redact_headers(&headers());
        assert_eq!(redacted["content-type"], "application/json");
        assert_eq!(redacted["authorization"], REDACTED);
        assert_eq!(redacted["cookie"], REDACTED);
        assert_eq!(redacted["x-api-key"], REDACTED);
        assert_eq!(redacted["x-pg-api-key"], REDACTED);
        assert_eq!(redacted["x-csrf-token"], REDACTED);
        assert_eq!(redacted["x-fake-rails-seeder-token"], REDACTED);
        // A gateway HMAC signature is request evidence, not a reusable portal credential.
        assert_eq!(redacted["x-gateway-signature"], "abc123");
    }

    #[test]
    fn json_headers_redact_case_insensitively_and_keep_shape() {
        let raw = r#"{"Content-Type":"application/json","AUTHORIZATION":"Bearer x","cookie":"a=b","x-api-key":42,"accept":"*/*"}"#;
        let redacted: Value =
            serde_json::from_str(&redact_headers_json(raw).expect("json")).expect("parse");
        assert_eq!(redacted["Content-Type"], "application/json");
        assert_eq!(redacted["AUTHORIZATION"], REDACTED);
        assert_eq!(redacted["cookie"], REDACTED);
        assert_eq!(redacted["x-api-key"], REDACTED);
        assert_eq!(redacted["accept"], "*/*");
        assert_eq!(redact_headers_json("not json"), None);
        assert_eq!(redact_headers_json("[]"), None);
    }

    #[test]
    fn stored_step_event_rows_are_redacted_on_read() {
        let mut row = serde_json::json!({
            "id": "event",
            "request_headers_json": r#"{"authorization":"Bearer x","content-type":"application/json"}"#,
            "response_body_raw": "{}",
        });
        redact_step_event(&mut row);
        let raw = row["request_headers_json"].as_str().expect("raw");
        assert!(!raw.contains("Bearer x"), "{raw}");
        assert!(raw.contains("[REDACTED]"), "{raw}");
        assert!(raw.contains("application/json"), "{raw}");
        // A row without the field, or a non-string field, is left alone.
        let mut untouched = serde_json::json!({"id": "event"});
        redact_step_event(&mut untouched);
        assert_eq!(untouched, serde_json::json!({"id": "event"}));
    }
}
