//! PAN/CVV redaction for the error envelope (S-SEC-07).
//!
//! Port of `core-back/lib/security/redact.ts`. The TS `toErrorEnvelope` runs every message and
//! every `details` value through these functions, so a validation error can never echo a card
//! number into a response or a log. This module is dependency-free on purpose: the envelope is the
//! security boundary and must not pull the crypto crate into every service.

#![forbid(unsafe_code)]

use serde_json::{Map, Value};

pub const REDACTED_PAN: &str = "[REDACTED_PAN]";
pub const REDACTED_FIELD: &str = "[REDACTED]";

/// Field names that may never carry a card value (normalised: lowercase, alphanumeric only).
const PAN_FIELD_NAMES: &[&str] = &[
    "pan",
    "primaryaccountnumber",
    "cardnumber",
    "cardno",
    "cardnum",
    "card",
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

fn normalize_field(name: &str) -> String {
    name.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

/// True when the key names PAN/CVV data (`cardNumber`, `card_number`, `cvv`, …).
#[must_use]
pub fn pan_field_name(name: &str) -> bool {
    PAN_FIELD_NAMES.contains(&normalize_field(name).as_str())
}

fn luhn_valid_bytes(digits: &[u8]) -> bool {
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let mut sum = 0_u32;
    let mut double = false;
    for &byte in digits.iter().rev() {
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

fn luhn_valid(digits: &str) -> bool {
    luhn_valid_bytes(digits.as_bytes())
}

/// True when the whole value is a 13–19 digit Luhn-valid PAN (separators allowed).
#[must_use]
pub fn is_pan_value(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    let digits: String = trimmed
        .chars()
        .filter(|ch| !matches!(*ch, ' ' | '.' | '_' | '-'))
        .collect();
    (13..=19).contains(&digits.len()) && luhn_valid(&digits)
}

/// Byte ranges of PAN-shaped runs in arbitrary text (`/\d(?:[ ._-]?\d){12,18}/` with Luhn).
fn pan_ranges(text: &str) -> Vec<(usize, usize)> {
    // O(N) fast-path: a 13..=19 digit PAN cannot exist when the input has fewer than 13 digits.
    if text.bytes().filter(u8::is_ascii_digit).count() < 13 {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let start = index;
        let mut digits = [0_u8; 20];
        let mut digit_len = 0_usize;
        let mut end = index;
        let mut last_digit_end: Option<usize> = None;
        while end < bytes.len() {
            let byte = bytes[end];
            if byte.is_ascii_digit() {
                if digit_len < digits.len() {
                    digits[digit_len] = byte;
                }
                digit_len += 1;
                last_digit_end = Some(end + 1);
                end += 1;
            } else if matches!(byte, b' ' | b'.' | b'_' | b'-') && digit_len > 0 {
                end += 1;
            } else {
                break;
            }
        }
        let candidate_end = last_digit_end.unwrap_or(start);
        if (13..=19).contains(&digit_len) && luhn_valid_bytes(&digits[..digit_len]) {
            ranges.push((start, candidate_end));
        }
        index = if candidate_end > start {
            candidate_end
        } else {
            (start + 1).max(end)
        };
    }
    ranges
}

/// Replace PAN-shaped runs in free text.
#[must_use]
pub fn redact_pan_text(text: &str) -> String {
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

/// Deep-redact a JSON-like value: PAN/CVV keys and PAN-shaped values.
#[must_use]
pub fn redact_pan_value(value: &Value) -> Value {
    redact_value(value, 0)
}

fn redact_value(value: &Value, depth: usize) -> Value {
    if depth > 32 {
        return Value::String(REDACTED_FIELD.to_owned());
    }
    match value {
        Value::String(text) => {
            if is_pan_value(text) {
                Value::String(REDACTED_PAN.to_owned())
            } else {
                Value::String(redact_pan_text(text))
            }
        }
        Value::Number(number) => {
            if is_pan_value(&number.to_string()) {
                Value::String(REDACTED_PAN.to_owned())
            } else {
                value.clone()
            }
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| redact_value(item, depth + 1))
                .collect(),
        ),
        Value::Object(map) => {
            let mut output = Map::new();
            for (key, entry) in map {
                output.insert(
                    key.clone(),
                    if pan_field_name(key) {
                        Value::String(REDACTED_FIELD.to_owned())
                    } else {
                        redact_value(entry, depth + 1)
                    },
                );
            }
            Value::Object(output)
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_luhn_pans_with_separators() {
        assert!(is_pan_value("4111 1111 1111 1111"));
        assert!(is_pan_value("4111-1111-1111-1111"));
        assert!(!is_pan_value("4111 1111 1111 1112"));
        assert!(!is_pan_value("12345"));
    }

    #[test]
    fn redacts_embedded_pans() {
        assert_eq!(
            redact_pan_text("card 4111 1111 1111 1111 declined"),
            "card [REDACTED_PAN] declined"
        );
        assert_eq!(redact_pan_text("reference 12345"), "reference 12345");
        // Fewer than 13 digits hits the O(N) fast-path.
        assert_eq!(
            redact_pan_text("order 123456789012 ok"),
            "order 123456789012 ok"
        );
        // 20+ digits exceeds the 13..=19 PAN range without panicking or false-matching.
        let twenty = "12345678901234567890";
        assert_eq!(redact_pan_text(twenty), twenty);
    }

    #[test]
    fn redacts_fields_and_values() {
        let value = json!({
            "message": "card 4111 1111 1111 1111",
            "nested": { "cardNumber": "4111111111111111", "cvv": "123", "note": "ok" },
            "safe": "1.0000"
        });
        let redacted = redact_pan_value(&value);
        assert_eq!(redacted["message"], "card [REDACTED_PAN]");
        assert_eq!(redacted["nested"]["cardNumber"], REDACTED_FIELD);
        assert_eq!(redacted["nested"]["cvv"], REDACTED_FIELD);
        assert_eq!(redacted["nested"]["note"], "ok");
        assert_eq!(redacted["safe"], "1.0000");
    }
}
