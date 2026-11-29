//! S-SEC-07: the PAN/CVV inbound guard and log redaction.
//!
//! The payment gateway is out of CHD scope: a request must never carry a card number (PAN) or a
//! card verification value into core. The guard rejects:
//!
//! - object keys that name a PAN/CVV field (`pan`, `card_number`, `cardNumber`, `cvv`, `cvc`,
//!   `cvv2`, `security_code`, …), whatever their value;
//! - strings and numbers whose digit sequence is 13–19 digits **and** passes the Luhn check (the
//!   classic test-card numbers included).
//!
//! The refusal is `400 PAN_NOT_ACCEPTED`. Rail allowlists: none today; a future rail that must
//! receive card data needs an explicit entry in [`PAN_ALLOWLIST_PREFIXES`] **and** a documented PCI
//! scope change, not a per-handler bypass.
//!
//! ## Wiring (coordinator)
//!
//! - JSON payer/merchant handlers: call [`assert_no_pan_json`] with `request.path()` after parsing,
//!   or use `crate::http::parse_json_body_for_path` (which calls it).
//! - Raw payer bodies (`checkout/inbound_writes.rs` after `http::read_payload`):
//!   `crate::security::pan::guard_bytes(request.path(), content_type, &raw_body)?`.
//! - Logs/step logs/error details: [`redact_text`] / [`redact_json`]. `http::error_response` and
//!   the request logger already apply them.
//!
//! Handlers that bypass these helpers are listed in the implementation report; new ones must use
//! the shared reader.

#![forbid(unsafe_code)]

use serde_json::{Map, Value};

use pg_http::ApiError;

/// Stable refusal code.
pub const PAN_NOT_ACCEPTED: &str = "PAN_NOT_ACCEPTED";

/// Placeholder for a redacted PAN-shaped digit run.
pub const REDACTED_PAN: &str = "[REDACTED_PAN]";

/// Placeholder for a redacted PAN/CVV field value.
pub const REDACTED_FIELD: &str = "[REDACTED]";

/// Path prefixes that may receive PAN data because a rail contract requires it.
///
/// Empty by design: no seeded rail sends a PAN to core (the checkout transmits card fields to the
/// gateway in its own PCI-scoped hop). Adding an entry is a PCI scope decision.
pub const PAN_ALLOWLIST_PREFIXES: &[&str] = &[];

const PAN_FIELD_NAMES: &[&str] = &[
    "pan",
    "primaryaccountnumber",
    "cardnumber",
    "cardno",
    "cardnum",
    "cvv",
    "cvc",
    "cvv2",
    "cvc2",
    "cardverificationvalue",
    "cardverificationcode",
    "cardsecuritycode",
    "securitycode",
    "securitynumber",
    "track1",
    "track2",
    "magstripe",
];

/// The byte ranges of PAN-shaped runs in a text (digit runs with ` -._` separators, 13–19 digits,
/// Luhn-valid).
fn pan_ranges(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    // Start at every digit so an invalid longer run (for example the `1` in `?x=1 3782…`)
    // cannot hide a valid PAN that begins one character later.
    let mut start = 0;
    while start < bytes.len() {
        if !bytes[start].is_ascii_digit() {
            start += 1;
            continue;
        }
        let mut digits = String::new();
        let mut end = start;
        let mut last = start;
        while end < bytes.len() {
            let byte = bytes[end];
            if byte.is_ascii_digit() {
                digits.push(char::from(byte));
                last = end;
                end += 1;
            } else if matches!(byte, b' ' | b'-' | b'.' | b'_')
                && end + 1 < bytes.len()
                && bytes[end + 1].is_ascii_digit()
            {
                end += 1;
            } else {
                break;
            }
        }
        if (13..=19).contains(&digits.len()) && luhn_valid(&digits) {
            ranges.push((start, last + 1));
        }
        start += 1;
    }
    ranges
}

/// Luhn check over an ASCII digit string.
#[must_use]
pub fn luhn_valid(digits: &str) -> bool {
    let bytes = digits.as_bytes();
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let mut sum = 0_u32;
    let mut double = false;
    for byte in bytes.iter().rev() {
        let mut digit = u32::from(byte - b'0');
        if double {
            digit *= 2;
            if digit > 9 {
                digit -= 9;
            }
        }
        sum += digit;
        double = !double;
    }
    sum.is_multiple_of(10)
}

/// True when the whole string (ignoring spaces, hyphens, dots and underscores) is a PAN candidate.
#[must_use]
pub fn is_pan_value(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    let digits: String = trimmed
        .chars()
        .filter(|character| !matches!(character, ' ' | '-' | '.' | '_'))
        .collect();
    if !(13..=19).contains(&digits.len()) {
        return false;
    }
    digits.bytes().all(|byte| byte.is_ascii_digit()) && luhn_valid(&digits)
}

/// Normalise a field name (`cardNumber` → `cardnumber`, `card_number` → `cardnumber`).
fn normalise_field(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// True when the field name names card data.
#[must_use]
pub fn pan_field_name(name: &str) -> bool {
    PAN_FIELD_NAMES.contains(&normalise_field(name).as_str())
}

/// True when the path may be scanned for card data (payer and merchant channels).
#[must_use]
pub fn guard_applies(path: &str) -> bool {
    if PAN_ALLOWLIST_PREFIXES
        .iter()
        .any(|prefix| path == *prefix || path.starts_with(&format!("{prefix}/")))
    {
        return false;
    }
    path.starts_with("/internal/checkout")
        || path.starts_with("/internal/merchant")
        || path.starts_with("/api/public")
}

/// Why and where a value was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanViolation {
    /// JSON-ish path of the offending key (`$.customer.card_number`).
    pub path: String,
}

impl PanViolation {
    fn field_name(path: &str) -> Self {
        Self {
            path: path.to_owned(),
        }
    }
}

/// Find the first PAN/CVV field or value in a JSON document.
#[must_use]
pub fn scan_json(value: &Value) -> Option<PanViolation> {
    scan_value(value, "$")
}

fn scan_value(value: &Value, path: &str) -> Option<PanViolation> {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let child_path = format!("{path}.{key}");
                if pan_field_name(key) {
                    return Some(PanViolation::field_name(&child_path));
                }
                if let Some(found) = scan_value(child, &child_path) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => items
            .iter()
            .enumerate()
            .find_map(|(index, child)| scan_value(child, &format!("{path}[{index}]"))),
        Value::String(text) => {
            if is_pan_value(text) {
                Some(PanViolation::field_name(path))
            } else {
                pan_ranges(text)
                    .first()
                    .map(|_| PanViolation::field_name(path))
            }
        }
        Value::Number(number) => {
            if is_pan_value(&number.to_string()) {
                Some(PanViolation::field_name(path))
            } else {
                None
            }
        }
        Value::Null | Value::Bool(_) => None,
    }
}

/// Refuse a JSON body that contains card data. A no-op outside the payer/merchant channels.
///
/// # Errors
/// `400 PAN_NOT_ACCEPTED` with the offending path in `details`.
pub fn assert_no_pan_json(path: &str, value: &Value) -> Result<(), ApiError> {
    if !guard_applies(path) {
        return Ok(());
    }
    if let Some(violation) = scan_json(value) {
        return Err(ApiError::new(
            400,
            PAN_NOT_ACCEPTED,
            "Card data is not accepted by this endpoint",
        )
        .with_details(serde_json::json!({ "path": violation.path })));
    }
    Ok(())
}

/// Refuse a raw request body that contains card data.
///
/// JSON and urlencoded bodies are parsed and scanned; a text body is scanned as text. A binary
/// content type is not treated as card data (the caller's parser would reject it anyway).
///
/// # Errors
/// `400 PAN_NOT_ACCEPTED` when a candidate is found.
pub fn guard_bytes(path: &str, content_type: Option<&str>, body: &[u8]) -> Result<(), ApiError> {
    if !guard_applies(path) || body.is_empty() {
        return Ok(());
    }
    let base = content_type
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if base == "application/x-www-form-urlencoded" {
        let mut map = Map::new();
        for (key, value) in url::form_urlencoded::parse(body) {
            map.insert(key.into_owned(), Value::String(value.into_owned()));
        }
        return assert_no_pan_json(path, &Value::Object(map));
    }
    if base == "application/json" || base.ends_with("+json") {
        if let Ok(value) = serde_json::from_slice::<Value>(body) {
            return assert_no_pan_json(path, &value);
        }
    }
    let text = String::from_utf8_lossy(body);
    if pan_ranges(&text).is_empty() {
        Ok(())
    } else {
        Err(ApiError::new(
            400,
            PAN_NOT_ACCEPTED,
            "Card data is not accepted by this endpoint",
        ))
    }
}

/// Redact PAN-shaped runs from free text (request paths, messages, error details).
#[must_use]
pub fn redact_text(text: &str) -> String {
    let ranges = pan_ranges(text);
    if ranges.is_empty() {
        return text.to_owned();
    }
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    for (start, end) in ranges {
        output.push_str(&text[cursor..start]);
        output.push_str(REDACTED_PAN);
        cursor = end;
    }
    output.push_str(&text[cursor..]);
    output
}

/// Redact PAN/CVV fields and PAN-shaped values from a JSON document (logs, step logs, errors).
#[must_use]
pub fn redact_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, child)| {
                    if pan_field_name(key) {
                        (key.clone(), Value::String(REDACTED_FIELD.to_owned()))
                    } else {
                        (key.clone(), redact_json(child))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact_json).collect()),
        Value::String(text) => {
            if is_pan_value(text) {
                Value::String(REDACTED_PAN.to_owned())
            } else {
                Value::String(redact_text(text))
            }
        }
        Value::Number(number) => {
            if is_pan_value(&number.to_string()) {
                Value::String(REDACTED_PAN.to_owned())
            } else {
                Value::Number(number.clone())
            }
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luhn_accepts_test_cards_and_rejects_a_typo() {
        for pan in [
            "4111111111111111",
            "5500005555555559",
            "4012888888881881",
            "5555555555554444",
            "378282246310005",
            "4222222222222",
        ] {
            assert!(luhn_valid(pan), "{pan} must pass Luhn");
        }
        assert!(!luhn_valid("4111111111111112"));
        assert!(!luhn_valid(""));
        assert!(!luhn_valid("4111-1111-1111-1111"));
    }

    #[test]
    fn pan_values_accept_separators_and_reject_other_lengths() {
        assert!(is_pan_value("4111 1111 1111 1111"));
        assert!(is_pan_value("4111-1111-1111-1111"));
        assert!(!is_pan_value("411111111111"));
        assert!(!is_pan_value("41111111111111111x"));
        assert!(!is_pan_value("1234567890123456"));
    }

    #[test]
    fn field_names_cover_the_documented_spellings() {
        for name in [
            "pan",
            "PAN",
            "card_number",
            "cardNumber",
            "card-number",
            "cvv",
            "cvc",
            "cvv2",
            "security_code",
            "SecurityCode",
        ] {
            assert!(pan_field_name(name), "{name} must be a card field");
        }
        for name in ["panel", "company", "spin_count", "wallet", "customer_name"] {
            assert!(!pan_field_name(name), "{name} must not be a card field");
        }
    }

    #[test]
    fn a_nested_pan_or_cvv_field_is_a_violation() {
        let value = serde_json::json!({
            "customer": { "name": "A", "card": { "number": "4111111111111111" } },
        });
        let found = scan_json(&value).expect("pan value");
        assert!(found.path.ends_with("number"));
        let value = serde_json::json!({ "order": { "cvv": "123" } });
        let found = scan_json(&value).expect("cvv field");
        assert_eq!(found.path, "$.order.cvv");
    }

    #[test]
    fn ordinary_bodies_pass() {
        let value = serde_json::json!({
            "amount": "100.0000",
            "memo": "INV-2026-0001",
            "customer": { "phone": "0912345678" },
        });
        assert!(scan_json(&value).is_none());
    }

    #[test]
    fn the_guard_is_scoped_to_payer_and_merchant_paths() {
        let value = serde_json::json!({ "pan": "4111111111111111" });
        assert_eq!(
            assert_no_pan_json("/internal/checkout/pay", &value)
                .expect_err("checkout")
                .code,
            "PAN_NOT_ACCEPTED"
        );
        assert_eq!(
            assert_no_pan_json("/internal/merchant/links", &value)
                .expect_err("merchant")
                .code,
            "PAN_NOT_ACCEPTED"
        );
        assert!(assert_no_pan_json("/internal/admin/report-engine/specs", &value).is_ok());
        assert!(assert_no_pan_json("/health", &value).is_ok());
    }

    #[test]
    fn raw_json_and_urlencoded_bodies_are_scanned() {
        let error = guard_bytes(
            "/internal/checkout/inbound/fake/live/token",
            Some("application/json"),
            br#"{"card_number":"4111111111111111"}"#,
        )
        .expect_err("json");
        assert_eq!(error.code, "PAN_NOT_ACCEPTED");

        let error = guard_bytes(
            "/internal/merchant/links",
            Some("application/x-www-form-urlencoded"),
            b"card_number=4111111111111111&amount=10",
        )
        .expect_err("urlencoded");
        assert_eq!(error.code, "PAN_NOT_ACCEPTED");

        assert!(guard_bytes(
            "/internal/checkout/pay",
            Some("application/json"),
            br#"{"amount":"10.0000"}"#,
        )
        .is_ok());
    }

    #[test]
    fn redaction_removes_values_from_text_and_json() {
        let text = "POST /pay?pan=4111111111111111&x=1 378282246310005";
        let redacted = redact_text(text);
        assert!(!redacted.contains("4111111111111111"));
        assert!(!redacted.contains("378282246310005"));
        assert_eq!(redacted.matches(REDACTED_PAN).count(), 2);

        let value = serde_json::json!({
            "cvv": "123",
            "note": "card 4111 1111 1111 1111",
            "nested": ["5500005555555559", "ok", 42],
        });
        let redacted = redact_json(&value);
        assert_eq!(redacted["cvv"], REDACTED_FIELD);
        assert!(redacted["note"]
            .as_str()
            .expect("note")
            .contains(REDACTED_PAN));
        assert_eq!(redacted["nested"][0], REDACTED_PAN);
        assert_eq!(redacted["nested"][1], "ok");
        assert_eq!(redacted["nested"][2], 42);
    }

    #[test]
    fn redaction_leaves_ordinary_identifiers_alone() {
        assert_eq!(
            redact_text("reference INV-2026-000123"),
            "reference INV-2026-000123"
        );
        assert_eq!(redact_text("phone 0912345678"), "phone 0912345678");
    }
}
