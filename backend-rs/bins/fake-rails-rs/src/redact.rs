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
            | "x-api-secret"
            | "x-provider-api-secret"
            | "x-fake-rails-api-secret"
            | "x-provider-api-key"
            | "x-fake-rails-api-key"
    ) || lower.contains("secret")
        || lower.contains("api-key")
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

/// Whether a body field name carries a payment credential, OTP, PIN, PAN or secret.
#[must_use]
pub fn is_sensitive_field(name: &str) -> bool {
    let compact: String = name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if compact.is_empty() {
        return false;
    }
    matches!(
        compact.as_str(),
        "otp"
            | "pin"
            | "pan"
            | "cvv"
            | "cvc"
            | "secret"
            | "password"
            | "passcode"
            | "token"
            | "accesstoken"
            | "refreshtoken"
            | "idtoken"
            | "sessiontoken"
            | "apikey"
            | "authorization"
            | "cookie"
            | "setcookie"
            | "card"
            | "cardnumber"
            | "cardno"
            | "cardnum"
            | "cardholder"
            | "secretpin"
            | "securitycode"
    ) || compact.ends_with("otp")
        || compact.starts_with("otp")
        || compact.ends_with("pin")
        || compact.starts_with("pin")
        || compact.ends_with("pan")
        || compact.starts_with("pan")
        || compact.ends_with("cvv")
        || compact.ends_with("cvc")
        || compact.contains("secret")
        || compact.contains("password")
        || compact.contains("passcode")
        || compact.contains("token")
        || compact.contains("apikey")
        || compact.contains("cardnumber")
        || compact.contains("cardno")
        || compact.contains("cvv")
        || compact.contains("cvc")
        || compact.contains("authorization")
}

fn redact_json_in_place(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, entry) in map.iter_mut() {
                if is_sensitive_field(key) {
                    *entry = Value::String(REDACTED.to_owned());
                } else {
                    redact_json_in_place(entry);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_json_in_place(item);
            }
        }
        _ => {}
    }
}

/// Field-aware redaction of a raw request/response body before it is stored or displayed.
///
/// JSON bodies are parsed and every credential-bearing field (`otp`, `pin`, `pan`,
/// `card_number`, `cvv`, tokens, secrets, passwords, cookies, authorization values) is replaced
/// recursively, including nested objects (for example `transAmount`, `payment`, `headers`).
/// `application/x-www-form-urlencoded` bodies are redacted key by key. Unparseable bodies are
/// returned unchanged so request evidence for non-credential payloads is preserved.
#[must_use]
pub fn redact_body(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return raw.to_owned();
    }
    if let Ok(mut parsed) = serde_json::from_str::<Value>(trimmed) {
        redact_json_in_place(&mut parsed);
        return parsed.to_string();
    }
    // Form-encoded or `key=value&...` payloads.
    if raw.contains('=') && !raw.contains('\n') {
        let mut changed = false;
        let pairs: Vec<String> = raw
            .split('&')
            .map(|pair| {
                if let Some((key, value)) = pair.split_once('=') {
                    let key_decoded = crate::rails::percent_decode(key);
                    if is_sensitive_field(&key_decoded) && !value.is_empty() {
                        changed = true;
                        return format!("{key}={REDACTED}");
                    }
                }
                pair.to_owned()
            })
            .collect();
        if changed {
            return pairs.join("&");
        }
    }
    raw.to_owned()
}

/// Redacts the stored header/body JSON fields of one step-event row (used by the read path).
pub fn redact_step_event(value: &mut Value) {
    if let Some(Value::String(raw)) = value.get_mut("request_headers_json") {
        if let Some(redacted) = redact_headers_json(raw) {
            *raw = redacted;
        }
    }
    for field in ["request_body_raw", "response_body_raw"] {
        if let Some(Value::String(raw)) = value.get_mut(field) {
            *raw = redact_body(raw);
        }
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
    fn body_fields_are_redacted_recursively_for_json_and_forms() {
        let raw = r#"{
            "reference":"ORDER-1","amount":"10.00",
            "otp":"123456","pin":"9999","pan":"6280000100000017",
            "card_number":"5123450000000008","cvv":"123",
            "customer":{"mobile_number":"0910000001","password":"pw-secret","access_token":"tok-abc"},
            "payment":{"status":"PENDING","accept":"ok"},
            "nested":[{"expected_otp":"777777","api_key":"key-123"}]
        }"#;
        let redacted = redact_body(raw);
        for secret in [
            "123456",
            "9999",
            "6280000100000017",
            "5123450000000008",
            "\"123\"",
            "pw-secret",
            "tok-abc",
            "777777",
            "key-123",
        ] {
            assert!(!redacted.contains(secret), "leaked {secret}: {redacted}");
        }
        let parsed: Value = serde_json::from_str(&redacted).expect("json");
        assert_eq!(parsed["reference"], "ORDER-1");
        assert_eq!(parsed["amount"], "10.00");
        assert_eq!(parsed["otp"], REDACTED);
        assert_eq!(parsed["customer"]["mobile_number"], "0910000001");
        assert_eq!(parsed["customer"]["access_token"], REDACTED);
        assert_eq!(parsed["payment"]["status"], "PENDING");
        assert_eq!(parsed["nested"][0]["expected_otp"], REDACTED);
        // Shipping is not a PIN field.
        assert!(!is_sensitive_field("shipping_address"));
        assert_eq!(
            redact_body("otp=1234&amount=10.00&pin=9999"),
            format!("otp={REDACTED}&amount=10.00&pin={REDACTED}")
        );
        assert_eq!(redact_body("plain-body"), "plain-body");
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
        let mut body_row = serde_json::json!({
            "id": "event",
            "request_body_raw": r#"{"reference":"R1","otp":"123456","pan":"6280000100000017"}"#,
            "response_body_raw": r#"{"status":"AWAITING_CUSTOMER","expected_otp":"123456"}"#,
        });
        redact_step_event(&mut body_row);
        let bodies = format!(
            "{} {}",
            body_row["request_body_raw"], body_row["response_body_raw"]
        );
        assert!(!bodies.contains("123456"), "{bodies}");
        assert!(!bodies.contains("6280000100000017"), "{bodies}");
        assert!(bodies.contains("R1"), "{bodies}");
        // A row without the field, or a non-string field, is left alone.
        let mut untouched = serde_json::json!({"id": "event"});
        redact_step_event(&mut untouched);
        assert_eq!(untouched, serde_json::json!({"id": "event"}));
    }
}
