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

use serde_json::Value;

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
    // `redact.ts` treats the bare `card` key as card data (a nested `{ card: { number } }`
    // object is refused before the inner value is even inspected).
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

/// The byte ranges of PAN-shaped runs in a text (digit runs with ` -._` separators, 13–19 digits,
/// Luhn-valid).
///
/// The scan starts at every digit so an invalid longer run (for example the `1` in
/// `?x=1 3782…`) cannot hide a valid PAN that begins one character later. A candidate is capped at
/// the 19 digits a PAN can have, which keeps the work linear in the input length: a body made of
/// one long digit run is a routine fuzz case, and rescanning the whole run from every digit would
/// be quadratic (seconds of CPU for a 1 MB body, a cheap denial of service).
fn pan_ranges(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        if !bytes[start].is_ascii_digit() {
            start += 1;
            continue;
        }
        let mut digits = [0_u8; 19];
        let mut count = 0_usize;
        let mut end = start;
        let mut last_digit_end = start;
        while end < bytes.len() && count < digits.len() {
            let byte = bytes[end];
            if byte.is_ascii_digit() {
                digits[count] = byte - b'0';
                count += 1;
                last_digit_end = end + 1;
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
        if count >= 13 && luhn_digits(&digits[..count]) {
            // Two starts inside one long run can both pass Luhn (for example the 20-digit
            // "89444124316631467810" matches at 1 and at 6). Keep the ranges sorted and
            // non-overlapping: `redact_text` slices between them, and an earlier implementation
            // panicked on `text[cursor..start]` when a later range started before the cursor.
            match ranges.last_mut() {
                Some((_, previous_end)) if start <= *previous_end => {
                    *previous_end = (*previous_end).max(last_digit_end);
                }
                _ => ranges.push((start, last_digit_end)),
            }
        }
        start += 1;
    }
    ranges
}

/// Check whether a text contains any PAN-shaped run without allocating a `Vec`.
///
/// Same linear-time window (capped at 19 digits per starting digit) as [`pan_ranges`],
/// returning `true` on the first Luhn-valid candidate.
#[must_use]
fn has_pan_run(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        if !bytes[start].is_ascii_digit() {
            start += 1;
            continue;
        }
        let mut digits = [0_u8; 19];
        let mut count = 0_usize;
        let mut end = start;
        while end < bytes.len() && count < digits.len() {
            let byte = bytes[end];
            if byte.is_ascii_digit() {
                digits[count] = byte - b'0';
                count += 1;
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
        if count >= 13 && luhn_digits(&digits[..count]) {
            return true;
        }
        start += 1;
    }
    false
}

/// Luhn check over ASCII digit values.
#[must_use]
fn luhn_digits(digits: &[u8]) -> bool {
    if digits.is_empty() || digits.iter().any(|digit| *digit > 9) {
        return false;
    }
    let mut sum = 0_u32;
    let mut double = false;
    for digit in digits.iter().rev() {
        let mut value = u32::from(*digit);
        if double {
            value *= 2;
            if value > 9 {
                value -= 9;
            }
        }
        sum += value;
        double = !double;
    }
    sum.is_multiple_of(10)
}

/// Luhn check over an ASCII digit string.
#[must_use]
pub fn luhn_valid(digits: &str) -> bool {
    let bytes = digits.as_bytes();
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return false;
    }
    let values: Vec<u8> = bytes.iter().map(|byte| byte - b'0').collect();
    luhn_digits(&values)
}

/// True when the whole string (ignoring spaces, hyphens, dots and underscores) is a PAN candidate.
#[must_use]
pub fn is_pan_value(value: &str) -> bool {
    let bytes = value.trim().as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut digits = [0_u8; 19];
    let mut count = 0_usize;
    for &byte in bytes {
        if matches!(byte, b' ' | b'-' | b'.' | b'_') {
            continue;
        }
        if !byte.is_ascii_digit() || count >= digits.len() {
            return false;
        }
        digits[count] = byte - b'0';
        count += 1;
    }
    count >= 13 && luhn_digits(&digits[..count])
}

/// Maximum byte length of any entry in [`PAN_FIELD_NAMES`].
const MAX_PAN_FIELD_LEN: usize = 21;

/// Normalise a field name (`cardNumber` → `cardnumber`, `card_number` → `cardnumber`).
fn normalise_field(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// True when the field name names card data (stack-only fast path for ASCII names).
#[must_use]
pub fn pan_field_name(name: &str) -> bool {
    if name.is_ascii() {
        let mut buf = [0_u8; MAX_PAN_FIELD_LEN];
        let mut len = 0_usize;
        for byte in name.bytes() {
            if byte.is_ascii_alphanumeric() {
                if len >= buf.len() {
                    return false;
                }
                buf[len] = byte.to_ascii_lowercase();
                len += 1;
            }
        }
        return std::str::from_utf8(&buf[..len])
            .is_ok_and(|normalised| PAN_FIELD_NAMES.contains(&normalised));
    }
    PAN_FIELD_NAMES.contains(&normalise_field(name).as_str())
}

/// True when the path may be scanned for card data (payer and merchant channels).
#[must_use]
pub fn guard_applies(path: &str) -> bool {
    if PAN_ALLOWLIST_PREFIXES.iter().any(|prefix| {
        path == *prefix
            || (path.starts_with(prefix) && path.as_bytes().get(prefix.len()) == Some(&b'/'))
    }) {
        return false;
    }
    path.starts_with("/internal/checkout")
        || path.starts_with("/internal/merchant")
        || path.starts_with("/api/public")
}

/// Raw merchant uploads are evidence/document bytes, never card forms (`panGuard.ts:33-44`).
///
/// The TypeScript guard skips these paths outright: a PDF or a bank statement can legitimately
/// contain a number that happens to pass the Luhn check, and a merchant must still be able to
/// upload it.
#[must_use]
pub fn is_raw_upload(path: &str) -> bool {
    let path = path.trim_end_matches('/');
    if path.ends_with("/onboarding/kyb-documents")
        || path.ends_with("/reconciliation/upload")
        || path.ends_with("/assets/upload")
    {
        return true;
    }
    // `/disputes/:id/attachments` and `/disputes/:id/evidence` (exactly one id segment).
    if let Some((_, rest)) = path.split_once("/disputes/") {
        let mut segments = rest.split('/');
        let id = segments.next().unwrap_or_default();
        let leaf = segments.next().unwrap_or_default();
        let extra = segments.next();
        if !id.is_empty() && matches!(leaf, "attachments" | "evidence") && extra.is_none() {
            return true;
        }
    }
    false
}

/// Deepest JSON nesting the guard and the redactor inspect (`panGuard.ts:52`, `redact.ts:116`).
const MAX_SCAN_DEPTH: usize = 32;

/// Why and where a value was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanViolation {
    /// JSON-ish path of the offending key (`$.customer.card_number`).
    pub path: String,
    /// Whether a field name or a value triggered the refusal.
    pub reason: PanReason,
}

/// The two refusal reasons of `panGuard.ts`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanReason {
    /// A key names card data (`cvv`, `card_number`, …).
    FieldName,
    /// A value is (or contains) a Luhn-valid 13–19 digit run.
    Value,
}

impl PanReason {
    /// The TypeScript wire value (`FIELD_NAME` / `VALUE`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FieldName => "FIELD_NAME",
            Self::Value => "VALUE",
        }
    }
}

impl PanViolation {
    fn field_name(path: &str) -> Self {
        Self {
            path: path.to_owned(),
            reason: PanReason::FieldName,
        }
    }

    fn value(path: &str) -> Self {
        Self {
            path: path.to_owned(),
            reason: PanReason::Value,
        }
    }
}

/// Stack-linked path node so [`scan_json`] never allocates while traversing valid JSON.
enum PathNode<'a> {
    Root,
    Key(&'a PathNode<'a>, &'a str),
    Index(&'a PathNode<'a>, usize),
}

impl PathNode<'_> {
    fn format_path(&self) -> String {
        let mut segments = Vec::new();
        let mut current = self;
        while !matches!(current, PathNode::Root) {
            match current {
                PathNode::Key(parent, key) => {
                    segments.push(Ok(*key));
                    current = parent;
                }
                PathNode::Index(parent, index) => {
                    segments.push(Err(*index));
                    current = parent;
                }
                PathNode::Root => unreachable!(),
            }
        }
        let mut out = String::from("$");
        for segment in segments.into_iter().rev() {
            match segment {
                Ok(key) => {
                    out.push('.');
                    out.push_str(key);
                }
                Err(index) => {
                    use std::fmt::Write;
                    let _ = write!(out, "[{index}]");
                }
            }
        }
        out
    }
}

/// Find the first PAN/CVV field or value in a JSON document without cloning or allocating on the
/// clean path.
#[must_use]
pub fn scan_json(value: &Value) -> Option<PanViolation> {
    scan_value(value, &PathNode::Root, 0)
}

fn scan_value(value: &Value, path: &PathNode<'_>, depth: usize) -> Option<PanViolation> {
    if depth > MAX_SCAN_DEPTH {
        // `panGuard.ts:52`: an arbitrarily deep body is refused rather than traversed.
        return Some(PanViolation::value(&path.format_path()));
    }
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let child_path = PathNode::Key(path, key.as_str());
                if pan_field_name(key) {
                    return Some(PanViolation::field_name(&child_path.format_path()));
                }
                if let Some(found) = scan_value(child, &child_path, depth + 1) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => items.iter().enumerate().find_map(|(index, child)| {
            let child_path = PathNode::Index(path, index);
            scan_value(child, &child_path, depth + 1)
        }),
        Value::String(text) => {
            if is_pan_value(text) || has_pan_run(text) {
                Some(PanViolation::value(&path.format_path()))
            } else {
                None
            }
        }
        Value::Number(number) => {
            if let Some(u) = number.as_u64() {
                if u < 1_000_000_000_000 {
                    return None;
                }
            } else if let Some(i) = number.as_i64() {
                if i.unsigned_abs() < 1_000_000_000_000 {
                    return None;
                }
            }
            if is_pan_value(&number.to_string()) {
                Some(PanViolation::value(&path.format_path()))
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
    if !guard_applies(path) || is_raw_upload(path) {
        return Ok(());
    }
    if let Some(violation) = scan_json(value) {
        return Err(ApiError::new(
            400,
            PAN_NOT_ACCEPTED,
            "Card data is not accepted by this endpoint",
        )
        .with_details(serde_json::json!({
            "path": violation.path,
            "reason": violation.reason.as_str(),
        })));
    }
    Ok(())
}

/// Refuse a raw request body that contains card data.
///
/// JSON and urlencoded bodies are parsed and scanned; any other body is scanned as text. Raw
/// document uploads (`is_raw_upload`) are never scanned: their bytes are evidence, not a card
/// form (`panGuard.ts` `RAW_UPLOAD_PATHS`).
///
/// # Errors
/// `400 PAN_NOT_ACCEPTED` when a candidate is found.
pub fn guard_bytes(path: &str, content_type: Option<&str>, body: &[u8]) -> Result<(), ApiError> {
    if !guard_applies(path) || body.is_empty() || is_raw_upload(path) {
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
        for (key, value) in url::form_urlencoded::parse(body) {
            if pan_field_name(&key) {
                return Err(ApiError::new(
                    400,
                    PAN_NOT_ACCEPTED,
                    "Card data is not accepted by this endpoint",
                )
                .with_details(serde_json::json!({
                    "path": format!("$.{key}"),
                    "reason": PanReason::FieldName.as_str(),
                })));
            }
            if is_pan_value(&value) || has_pan_run(&value) {
                return Err(ApiError::new(
                    400,
                    PAN_NOT_ACCEPTED,
                    "Card data is not accepted by this endpoint",
                )
                .with_details(serde_json::json!({
                    "path": format!("$.{key}"),
                    "reason": PanReason::Value.as_str(),
                })));
            }
        }
        return Ok(());
    }
    if base == "application/json" || base.ends_with("+json") {
        if let Ok(value) = serde_json::from_slice::<Value>(body) {
            return assert_no_pan_json(path, &value);
        }
    }
    let text = String::from_utf8_lossy(body);
    if has_pan_run(&text) {
        Err(ApiError::new(
            400,
            PAN_NOT_ACCEPTED,
            "Card data is not accepted by this endpoint",
        ))
    } else {
        Ok(())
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
    redact_value(value, 0)
}

fn redact_value(value: &Value, depth: usize) -> Value {
    if depth > MAX_SCAN_DEPTH {
        // `redact.ts:116`: an over-deep document is replaced wholesale, never traversed further.
        return Value::String(REDACTED_FIELD.to_owned());
    }
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, child)| {
                    if pan_field_name(key) {
                        (key.clone(), Value::String(REDACTED_FIELD.to_owned()))
                    } else {
                        (key.clone(), redact_value(child, depth + 1))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| redact_value(item, depth + 1))
                .collect(),
        ),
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
            "card",
            "Card",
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
            "customer": { "name": "A", "payment": { "number": "4111111111111111" } },
        });
        let found = scan_json(&value).expect("pan value");
        assert!(found.path.ends_with("number"));
        assert_eq!(found.reason, PanReason::Value);
        let value = serde_json::json!({ "order": { "cvv": "123" } });
        let found = scan_json(&value).expect("cvv field");
        assert_eq!(found.path, "$.order.cvv");
        assert_eq!(found.reason, PanReason::FieldName);
        // `redact.ts` also refuses the bare `card` key, whatever it holds.
        let found =
            scan_json(&serde_json::json!({ "card": { "last4": "1234" } })).expect("card field");
        assert_eq!(found.path, "$.card");
        assert_eq!(found.reason, PanReason::FieldName);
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
    fn the_refusal_carries_the_reason() {
        let error = assert_no_pan_json(
            "/internal/checkout/pay",
            &serde_json::json!({ "cvv": "123" }),
        )
        .expect_err("cvv");
        let details = error.details.expect("details");
        assert_eq!(details["path"], "$.cvv");
        assert_eq!(details["reason"], "FIELD_NAME");

        let error = assert_no_pan_json(
            "/internal/merchant/links",
            &serde_json::json!({ "note": "4111 1111 1111 1111" }),
        )
        .expect_err("value");
        assert_eq!(error.details.expect("details")["reason"], "VALUE");
    }

    #[test]
    fn raw_document_uploads_are_not_scanned() {
        // The same bytes are refused on a JSON route and accepted on a document upload.
        let body = br#"card_number=4111111111111111"#;
        assert!(guard_bytes(
            "/internal/merchant/disputes/abc/attachments",
            Some("application/pdf"),
            body,
        )
        .is_ok());
        assert!(guard_bytes(
            "/internal/merchant/onboarding/kyb-documents",
            Some("application/octet-stream"),
            body,
        )
        .is_ok());
        assert!(assert_no_pan_json(
            "/internal/merchant/onboarding/kyb-documents",
            &serde_json::json!({ "card_number": "4111111111111111" }),
        )
        .is_ok());
        assert!(guard_bytes(
            "/internal/admin/reconciliation/upload",
            Some("text/csv"),
            body,
        )
        .is_ok());
        // A nested path that only happens to contain `/disputes/` is still scanned.
        assert!(guard_bytes(
            "/internal/merchant/disputes/abc/attachments/extra",
            Some("text/plain"),
            body,
        )
        .is_err());
        assert!(guard_bytes("/internal/merchant/links", Some("text/plain"), body,).is_err());
    }

    #[test]
    fn over_deep_documents_are_refused_instead_of_traversed() {
        let mut value = serde_json::json!("ok");
        for _ in 0..(MAX_SCAN_DEPTH + 2) {
            value = serde_json::json!({ "n": value });
        }
        let found = scan_json(&value).expect("depth");
        assert_eq!(found.reason, PanReason::Value);
        let redacted = redact_json(&value);
        assert!(redacted.to_string().contains(REDACTED_FIELD));
    }

    #[test]
    fn overlapping_matches_are_merged_and_never_panic() {
        // One digit run with two Luhn-valid windows: (1, 20) and (6, 20). The redactor must not
        // slice backwards (`text[cursor..start]` with start < cursor panics).
        let text = "89444124316631467810";
        let ranges = pan_ranges(text);
        assert_eq!(ranges, vec![(1, 20)]);
        assert_eq!(redact_text(text), format!("8{REDACTED_PAN}"));
    }

    #[test]
    fn a_long_digit_run_does_not_hide_a_suffix_pan() {
        // An invalid 20-digit run whose last 16 digits are a valid PAN must still be found.
        let text = "99994111111111111111";
        assert!(redact_text(text).contains(REDACTED_PAN));
        // A body made of one long digit run stays linear (this would be quadratic before).
        let body = "7".repeat(200_000);
        let started = std::time::Instant::now();
        assert!(!redact_text(&body).contains(REDACTED_PAN));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "the PAN scan must stay linear on a long digit run"
        );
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
