//! Deterministic spec hashing.
//!
//! Port of `core-back/lib/reportEngineSdk/specHash.ts`.
//!
//! The spec is stored in a PostgreSQL `jsonb` column, and `jsonb` does not keep the key order of
//! the document it was given (it orders keys by length, then bytes), so the hash must be a
//! function of the content only:
//! - Every object's keys are sorted recursively to match JavaScript's
//!   `JSON.stringify(sortKeys(value))`: ECMA-262 canonical array-index keys (`"0"`..=`"4294967294"`,
//!   i.e. `0..=2^32 - 2`, no leading zeros) come first in ascending numeric order, followed by all
//!   other string keys in ascending UTF-16 code-unit order (`Object.keys(...).sort()`).
//! - Arrays keep their element order.
//! - Numbers are formatted with ECMAScript `Number::toString` (`pg_types::js_number_to_string`,
//!   backed by `ryu-js`), matching `JSON.stringify` byte-for-byte including `-0` (`"0"`) and
//!   extreme exponents (`1e21` → `"1e+21"`, `1e-7` → `"1e-7"`, `1e-6` → `"0.000001"`).
//! - `spec_sha256` is the lower-case hex [`sha2::Sha256`] digest of that canonical JSON,
//!   reproducible from the stored row.

#![forbid(unsafe_code)]

use std::cmp::Ordering;
use std::fmt::Write as _;

use pg_types::js_number::js_number_to_string;
use pg_types::json_order::is_array_index;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// JavaScript's UTF-16 string sort order (`Array.prototype.sort` on strings):
/// UTF-16 code units, ascending.
///
/// Port of the `Object.keys(source).sort()` order in
/// `core-back/lib/reportEngineSdk/specHash.ts:sortKeys`.
#[must_use]
pub fn cmp_utf16(left: &str, right: &str) -> Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

fn parse_array_index(key: &str) -> Option<u32> {
    if is_array_index(key) {
        key.parse::<u32>().ok()
    } else {
        None
    }
}

/// Canonical object key order matching `JSON.stringify(sortKeys(value))` in JavaScript
/// (ECMA-262 `OrdinaryOwnPropertyKeys` applied to the object populated by `sortKeys`).
///
/// Port of `core-back/lib/reportEngineSdk/specHash.ts:sortKeys` + `JSON.stringify`:
/// 1. Canonical array-index keys (`"0"`..=`"4294967294"`, i.e. `0..=2^32 - 2`, no leading zeros)
///    come first in ascending numeric order, regardless of property insertion order.
/// 2. All other string keys follow in ascending UTF-16 code-unit order.
#[must_use]
pub fn cmp_canonical_key(left: &str, right: &str) -> Ordering {
    match (parse_array_index(left), parse_array_index(right)) {
        (Some(l), Some(r)) => l.cmp(&r),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => cmp_utf16(left, right),
    }
}

/// `JSON.stringify(sortKeys(value))`.
///
/// Port of `core-back/lib/reportEngineSdk/specHash.ts:canonicalJson`.
#[must_use]
pub fn canonical_json(value: &Value) -> String {
    let mut out = String::new();
    write_value(value, &mut out);
    out
}

/// SHA-256 (lower-case hex) of a report spec's content; reproducible from the stored `spec_json`.
///
/// Port of `core-back/lib/reportEngineSdk/specHash.ts:specContentSha256`.
#[must_use]
pub fn spec_hash(spec: &Value) -> String {
    let canonical = canonical_json(spec);
    let hash = Sha256::digest(canonical.as_bytes());
    let bytes: &[u8] = &hash;
    let mut out = String::with_capacity(64);
    for &byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Parses a stored `spec_json` string and hashes it. `None` when the text is not JSON.
///
/// Port of `core-back/lib/reportEngineSdk/specHash.ts:specContentSha256` over a JSON string.
#[must_use]
pub fn spec_hash_from_str(spec_json: &str) -> Option<String> {
    serde_json::from_str::<Value>(spec_json)
        .ok()
        .map(|value| spec_hash(&value))
}

fn write_value(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => write_number(number, out),
        Value::String(text) => write_string(text, out),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
            keys.sort_by(|left, right| cmp_canonical_key(left, right));
            out.push('{');
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_string(key, out);
                out.push(':');
                if let Some(entry) = map.get(*key) {
                    write_value(entry, out);
                }
            }
            out.push('}');
        }
    }
}

/// `JSON.stringify` string escaping (ECMA-262 `QuoteJSONString`):
/// quote, backslash and C0 control characters (`U+0000..=U+001F`); valid UTF-8 is kept as is.
fn write_string(text: &str, out: &mut String) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            control if u32::from(control) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(control));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

/// ECMAScript `JSON.stringify` number formatting (`Number::toString` via `ryu-js`).
///
/// JavaScript represents every JSON number as an IEEE-754 double (`f64`), so integers and floats
/// both convert via `as_f64()` and format with [`js_number_to_string`]:
/// - `-0.0` emits `"0"` (never `"-0"`).
/// - `1e20` emits `"100000000000000000000"`, while `1e21` emits `"1e+21"`.
/// - `1e-6` emits `"0.000001"`, while `1e-7` emits `"1e-7"`.
/// - Non-finite values (if any ever occurred) emit `"null"`, matching `JSON.stringify`.
fn write_number(number: &serde_json::Number, out: &mut String) {
    if let Some(value) = number.as_f64() {
        if value.is_finite() {
            out.push_str(&js_number_to_string(value));
            return;
        }
    }
    // serde_json cannot hold NaN/Infinity; JSON.stringify writes null if it ever did.
    out.push_str("null");
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn object_keys_are_sorted_recursively_and_arrays_keep_order() {
        let left = json!({"b": 1, "a": {"z": [3, 1, 2], "y": true}, "c": null});
        let right = json!({"c": null, "a": {"y": true, "z": [3, 1, 2]}, "b": 1});
        assert_eq!(
            canonical_json(&left),
            r#"{"a":{"y":true,"z":[3,1,2]},"b":1,"c":null}"#
        );
        assert_eq!(canonical_json(&left), canonical_json(&right));
        assert_eq!(spec_hash(&left), spec_hash(&right));
    }

    #[test]
    fn key_order_uses_utf16_code_units_not_utf8_bytes() {
        // U+10000 is a surrogate pair (D800 DC00) and sorts BEFORE U+FFFD in JavaScript,
        // while UTF-8 byte order puts U+FFFD first.
        let value = json!({"\u{FFFD}": 1, "\u{10000}": 2});
        assert_eq!(canonical_json(&value), "{\"\u{10000}\":2,\"\u{FFFD}\":1}");
        assert_eq!(cmp_utf16("\u{10000}", "\u{FFFD}"), Ordering::Less);
    }

    #[test]
    fn integer_keys_sort_numerically_before_string_keys_like_v8() {
        let value = json!({
            "": 1,
            "!": 2,
            "-1": 3,
            "01": 4,
            "00": 5,
            "0": 6,
            "4294967294": 7,
            "4294967295": 8,
            "4294967296": 9,
            "10": 10,
            "2": 11,
            "a": 12
        });
        assert_eq!(
            canonical_json(&value),
            r#"{"0":6,"2":11,"10":10,"4294967294":7,"":1,"!":2,"-1":3,"00":5,"01":4,"4294967295":8,"4294967296":9,"a":12}"#
        );
    }

    #[test]
    fn numbers_render_like_json_stringify_including_neg_zero_and_extreme_exponents() {
        let value = json!({
            "whole": 1.0,
            "fraction": 0.5,
            "integer": 800,
            "negative": -12.25,
            "big": 4_000_000_000u64,
            "neg_zero": -0.0,
            "e20": 1e20_f64,
            "e21": 1e21_f64,
            "neg_e21": -1e21_f64,
            "e_neg6": 1e-6_f64,
            "e_neg7": 1e-7_f64,
            "neg_e_neg7": -1e-7_f64
        });
        assert_eq!(
            canonical_json(&value),
            r#"{"big":4000000000,"e20":100000000000000000000,"e21":1e+21,"e_neg6":0.000001,"e_neg7":1e-7,"fraction":0.5,"integer":800,"neg_e21":-1e+21,"neg_e_neg7":-1e-7,"neg_zero":0,"negative":-12.25,"whole":1}"#
        );
    }

    #[test]
    fn parsed_negative_zero_hashes_identically_to_zero() {
        let neg_zero = serde_json::from_str::<Value>(r#"{"x": -0}"#).expect("valid json");
        let pos_zero = serde_json::from_str::<Value>(r#"{"x": 0}"#).expect("valid json");
        assert_eq!(canonical_json(&neg_zero), r#"{"x":0}"#);
        assert_eq!(spec_hash(&neg_zero), spec_hash(&pos_zero));
    }

    #[test]
    fn strings_are_escaped_and_utf8_is_preserved() {
        let value = json!({
            "text": "خطأ \"quoted\"\nline\t\\\u{0000}\u{0008}\u{000b}\u{000c}\r\u{001f}/"
        });
        assert_eq!(
            canonical_json(&value),
            "{\"text\":\"خطأ \\\"quoted\\\"\\nline\\t\\\\\\u0000\\b\\u000b\\f\\r\\u001f/\"}"
        );
    }

    #[test]
    fn spec_hash_is_stable_and_hex() {
        let spec = json!({"spec_kind": "REPORT_DESCRIPTOR", "spec_version": "1.0", "datasets": [], "sections": []});
        let first = spec_hash(&spec);
        assert_eq!(first.len(), 64);
        assert!(first
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')));
        assert_eq!(first, spec_hash(&spec));
        assert_ne!(
            first,
            spec_hash(
                &json!({"datasets": [], "sections": [], "spec_version": "1.0", "spec_kind": "REPORT_DESCRIPTOR", "x": 1})
            )
        );
        assert_eq!(spec_hash_from_str(&spec.to_string()), Some(first));
        assert_eq!(spec_hash_from_str("not json"), None);
    }

    #[test]
    fn the_released_spec_hash_golden_vector() {
        // Computed by the TS SDK (`specContentSha256`) for this exact descriptor; a regression in
        // the canonical JSON (key order, escaping, number text) changes it.
        let spec = json!({
            "spec_kind": "REPORT_DESCRIPTOR",
            "spec_version": "1.0",
            "report": {"code": "ops-daily", "audience_scope": "BACKOFFICE_INTERNAL"},
            "datasets": [{"dataset_id": "daily", "from_model": "paymentAttempt", "select": [{"alias": "volume", "column": "total_charged_amount"}]}],
            "sections": [{"section_id": "kpis", "section_type": "KPI_GRID", "cards": [{"dataset_id": "daily", "value_field": "volume"}]}]
        });
        assert_eq!(
            spec_hash(&spec),
            "7942fcd2c1e4f80df61cb7caaedb6801564eb05ab99be9d0ddbca49d284a4f3f"
        );
    }

    #[test]
    fn a_changed_value_changes_the_hash() {
        let before = json!({"datasets": [{"dataset_id": "daily", "limit": 1000}]});
        let after = json!({"datasets": [{"dataset_id": "daily", "limit": 1001}]});
        assert_ne!(spec_hash(&before), spec_hash(&after));
    }
}
