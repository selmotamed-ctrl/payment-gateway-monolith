//! Rail-field validation and the customer extractors of the checkout initiate route.
//!
//! Port of `core-back/api/internal/checkout.ts:563-906`:
//!
//! - `formValue`/`customerPhoneOf`/`customerCardAliasOf`/`customerNameOf`/`customerWalletOf` read the
//!   payer context from the aliases the rails use;
//! - `isValidLuhn` is the check-digit test;
//! - `validateRailFields` enforces `rail_fields` (required, type, length, regex, Luhn and the
//!   wallet-type allow-list) before the guard runs or the gateway is contacted;
//! - `maskedCustomerFields`/`maskIdentifier` are what the attempt stores (PAN-class fields are
//!   never persisted);
//! - `fingerprint` is the `authDoubleCheck.ts:462` SHA-256 helper.
//!
//! The first violation is a `400 RAIL_FIELD_INVALID` with `{field, reason}` details, exactly like the
//! TS `railFieldError`; a pattern that does not compile is a `500 RAIL_FIELD_CONFIGURATION_INVALID`.

#![forbid(unsafe_code)]

use serde_json::{Map, Value};

use crate::error::GuardError;
use crate::jsregex::compile_cached;
use crate::screening::sha256_hex;

/// A `rail_fields` row as the initiate route loads it (`order_index asc`).
///
/// The columns are exactly the ones the route selects: `key`, `type`, `checksum`, `regex`,
/// `min_length`, `max_length`, `options_json` and `required`. `field_type` is carried for the
/// caller (the TS validator does not branch on it either).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RailField {
    pub key: String,
    pub field_type: String,
    pub checksum: Option<String>,
    pub regex: Option<String>,
    pub min_length: Option<i32>,
    pub max_length: Option<i32>,
    /// `options_json` (`wallet_types`, `wallet_type_offset`, `wallet_type_length`).
    pub options_json: Option<Value>,
    pub required: Option<bool>,
    /// Optional `rail_fields.normalizer` (`trim`, `digits`, `arabic_digits`, `e164_ly`, `uppercase`, `lowercase`).
    pub normalizer: Option<Value>,
}

fn apply_normalizer_step(value: &str, step: &str) -> String {
    match step.trim().to_ascii_lowercase().as_str() {
        "trim" => value.trim().to_owned(),
        "digits" => value.chars().filter(char::is_ascii_digit).collect(),
        "arabic_digits" => value
            .chars()
            .map(|c| match c {
                '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
                '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
                _ => c,
            })
            .collect(),
        "uppercase" => value.to_uppercase(),
        "lowercase" => value.to_lowercase(),
        "e164_ly" => {
            let digits: String = value
                .chars()
                .map(|c| match c {
                    '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
                    '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
                    _ => c,
                })
                .filter(char::is_ascii_digit)
                .collect();
            if let Some(rest) = digits.strip_prefix("00218") {
                format!("+218{rest}")
            } else if let Some(rest) = digits.strip_prefix("218") {
                format!("+218{rest}")
            } else if let Some(rest) = digits.strip_prefix('0') {
                format!("+218{rest}")
            } else if digits.is_empty() {
                String::new()
            } else {
                format!("+218{digits}")
            }
        }
        _ => value.to_owned(),
    }
}

/// Apply `rail_fields.normalizer` rules (`trim`, `digits`, `arabic_digits`, `e164_ly`, `uppercase`, `lowercase`).
#[must_use]
pub fn normalize_field_value(raw: &str, normalizer: Option<&Value>) -> String {
    let mut current = raw.to_owned();
    let Some(spec) = normalizer else {
        return current;
    };
    match spec {
        Value::String(step) => {
            current = apply_normalizer_step(&current, step);
        }
        Value::Array(steps) => {
            for step in steps {
                if let Some(name) = step.as_str() {
                    current = apply_normalizer_step(&current, name);
                }
            }
        }
        Value::Object(map) => {
            if map.get("arabicDigits").and_then(Value::as_bool) == Some(true)
                || map.get("arabic_digits").and_then(Value::as_bool) == Some(true)
            {
                current = apply_normalizer_step(&current, "arabic_digits");
            }
            if map.get("trim").and_then(Value::as_bool) == Some(true) {
                current = apply_normalizer_step(&current, "trim");
            }
            if let Some(mode) = map.get("mode").and_then(Value::as_str) {
                current = apply_normalizer_step(&current, mode);
            }
            if map.get("digitsOnly").and_then(Value::as_bool) == Some(true)
                || map.get("digits").and_then(Value::as_bool) == Some(true)
            {
                current = apply_normalizer_step(&current, "digits");
            }
            if map.get("e164Ly").and_then(Value::as_bool) == Some(true)
                || map.get("e164_ly").and_then(Value::as_bool) == Some(true)
            {
                current = apply_normalizer_step(&current, "e164_ly");
            }
        }
        _ => {}
    }
    current
}

/// Normalize string fields in `form` according to `fields[].normalizer` before validation/persistence.
pub fn normalize_rail_fields(fields: &[RailField], form: &mut Map<String, Value>) {
    for field in fields {
        if field.normalizer.is_none() {
            continue;
        }
        if let Some(Value::String(raw)) = form.get(&field.key).cloned() {
            let normalized = normalize_field_value(&raw, field.normalizer.as_ref());
            form.insert(field.key.clone(), Value::String(normalized));
        }
    }
}

const LUHN: &str = "LUHN";

/// `railFieldError`.
fn rail_field_error(field: &str, reason: &str, message: String) -> GuardError {
    GuardError::rail_field_invalid(field, reason, message)
}

/// The JS `value.length` of the submitted text (UTF-16 code units).
fn js_length(value: &str) -> usize {
    value.encode_utf16().count()
}

/// `isValidLuhn`: non-digit separators are ignored.
#[must_use]
pub fn is_valid_luhn(value: &str) -> bool {
    let digits: Vec<u8> = value
        .chars()
        .filter(char::is_ascii_digit)
        .map(|character| character as u8 - b'0')
        .collect();
    if digits.len() < 2 {
        return false;
    }
    let mut sum: u32 = 0;
    let mut double = false;
    for digit in digits.iter().rev() {
        let mut current = u32::from(*digit);
        if double {
            current *= 2;
            if current > 9 {
                current -= 9;
            }
        }
        sum += current;
        double = !double;
    }
    sum.is_multiple_of(10)
}

fn as_options(value: &Option<Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    }
}

/// `walletTypeCodes`: `options.wallet_types` (or `walletTypes`) as strings, `None` when absent.
#[must_use]
pub fn wallet_type_codes(options: &Map<String, Value>) -> Option<Vec<String>> {
    let raw = options
        .get("wallet_types")
        .or_else(|| options.get("walletTypes"))?;
    let Value::Array(items) = raw else {
        return None;
    };
    let codes: Vec<String> = items
        .iter()
        .filter_map(|item| match item {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        })
        .collect();
    if codes.is_empty() {
        None
    } else {
        Some(codes)
    }
}

fn option_integer(options: &Map<String, Value>, key: &str) -> Option<i64> {
    let value = options.get(key)?;
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|value| i64::try_from(value).ok())),
        _ => None,
    }
}

/// `validateRailFields`.
///
/// The rules are driven by the catalog: required, regex, length, the optional Luhn checksum and the
/// optional wallet-type allow-list in `options_json`.
pub fn validate_rail_fields(
    fields: &[RailField],
    form: &Map<String, Value>,
) -> Result<(), GuardError> {
    for field in fields {
        let raw = form.get(&field.key);
        let absent = match raw {
            None | Some(Value::Null) => true,
            Some(Value::String(text)) => text.trim().is_empty(),
            Some(_) => false,
        };
        if absent {
            if field.required.unwrap_or(false) {
                return Err(rail_field_error(
                    &field.key,
                    "REQUIRED",
                    format!("The field '{}' is required", field.key),
                ));
            }
            continue;
        }
        let raw = match raw {
            Some(value) => value,
            None => continue,
        };
        let value = match raw {
            Value::String(text) => normalize_field_value(text, field.normalizer.as_ref()),
            Value::Number(number) => number.to_string(),
            _ => {
                return Err(rail_field_error(
                    &field.key,
                    "INVALID_TYPE",
                    format!("The field '{}' must be a text value", field.key),
                ))
            }
        };
        if let Some(minimum) = field.min_length {
            let minimum = usize::try_from(minimum).unwrap_or(0);
            if js_length(&value) < minimum {
                return Err(rail_field_error(
                    &field.key,
                    "MIN_LENGTH",
                    format!(
                        "The field '{}' must be at least {} characters long",
                        field.key, minimum
                    ),
                ));
            }
        }
        if let Some(maximum) = field.max_length {
            let maximum = usize::try_from(maximum).unwrap_or(usize::MAX);
            if js_length(&value) > maximum {
                return Err(rail_field_error(
                    &field.key,
                    "MAX_LENGTH",
                    format!(
                        "The field '{}' must be at most {} characters long",
                        field.key, maximum
                    ),
                ));
            }
        }
        if let Some(pattern) = field.regex.as_deref() {
            if !pattern.is_empty() {
                let regex = compile_cached(pattern)
                    .map_err(|_| GuardError::rail_field_configuration_invalid(&field.key))?;
                if !regex.is_match(&value) {
                    return Err(rail_field_error(
                        &field.key,
                        "REGEX",
                        format!(
                            "The field '{}' does not match the required format",
                            field.key
                        ),
                    ));
                }
            }
        }
        if field
            .checksum
            .as_deref()
            .unwrap_or("NONE")
            .eq_ignore_ascii_case(LUHN)
            && !is_valid_luhn(&value)
        {
            return Err(rail_field_error(
                &field.key,
                "CHECKSUM",
                format!("The field '{}' fails the check digit validation", field.key),
            ));
        }
        let options = as_options(&field.options_json);
        if let Some(allowed) = wallet_type_codes(&options) {
            let offset = option_integer(&options, "wallet_type_offset")
                .unwrap_or(0)
                .max(0);
            let length = option_integer(&options, "wallet_type_length")
                .unwrap_or(2)
                .max(1);
            let digits: String = value.chars().filter(char::is_ascii_digit).collect();
            let start = usize::try_from(offset).unwrap_or(0);
            let take = usize::try_from(length).unwrap_or(1);
            let type_code: String = digits.chars().skip(start).take(take).collect();
            if !allowed.contains(&type_code) {
                return Err(rail_field_error(
                    &field.key,
                    "WALLET_TYPE_NOT_ALLOWED",
                    format!(
                        "The wallet type of the field '{}' is not allowed",
                        field.key
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// `formValue`: the first non-empty string of the alias list, trimmed.
#[must_use]
pub fn form_value(form: &Map<String, Value>, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(Value::String(text)) = form.get(*key) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// `customerPhoneOf`.
#[must_use]
pub fn customer_phone_of(form: &Map<String, Value>) -> Option<String> {
    form_value(
        form,
        &["phone", "customer_mobile", "mobile", "customer_phone"],
    )
}

/// `customerCardAliasOf`.
#[must_use]
pub fn customer_card_alias_of(form: &Map<String, Value>) -> Option<String> {
    form_value(form, &["card_alias", "cardAlias", "card_bin", "bin"])
}

/// `customerNameOf`.
#[must_use]
pub fn customer_name_of(form: &Map<String, Value>) -> Option<String> {
    form_value(form, &["name", "customer_name", "full_name"])
}

/// `customerWalletOf`.
#[must_use]
pub fn customer_wallet_of(form: &Map<String, Value>) -> Option<String> {
    form_value(form, &["wallet_id", "walletId"])
}

/// The form fields that are never persisted (`SENSITIVE_FORM_FIELDS`).
#[must_use]
pub fn is_sensitive_form_field(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "pan" | "card_number" | "cardnumber" | "cvv" | "cvc" | "expiry" | "exp_month" | "exp_year"
    )
}

/// `maskIdentifier`: keep the last four characters.
#[must_use]
pub fn mask_identifier(value: &str) -> String {
    let trimmed = value.trim();
    let characters: Vec<char> = trimmed.chars().collect();
    if characters.len() <= 4 {
        return "*".repeat(characters.len());
    }
    let keep_from = characters.len() - 4;
    let mut masked = String::with_capacity(trimmed.len());
    for _ in 0..keep_from {
        masked.push('*');
    }
    for character in &characters[keep_from..] {
        masked.push(*character);
    }
    masked
}

/// `maskedCustomerFields`: PAN-class fields are dropped, strings are masked, other values kept.
#[must_use]
pub fn masked_customer_fields(form: &Map<String, Value>) -> Map<String, Value> {
    let mut masked = Map::new();
    for (key, value) in form {
        if is_sensitive_form_field(key) {
            continue;
        }
        let output = match value {
            Value::String(text) => Value::String(mask_identifier(text)),
            other => other.clone(),
        };
        masked.insert(key.clone(), output);
    }
    masked
}

/// `fingerprint`: SHA-256 over the non-empty parts joined with `|` (`authDoubleCheck.ts:462`).
#[must_use]
pub fn fingerprint(parts: &[Option<&str>]) -> String {
    let joined = parts
        .iter()
        .filter_map(|part| part.filter(|value| !value.is_empty()))
        .collect::<Vec<&str>>()
        .join("|");
    sha256_hex(joined.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(key: &str) -> RailField {
        RailField {
            key: key.to_owned(),
            field_type: "STRING".to_owned(),
            checksum: None,
            regex: None,
            min_length: None,
            max_length: None,
            options_json: None,
            required: None,
            normalizer: None,
        }
    }

    fn form(entries: &[(&str, Value)]) -> Map<String, Value> {
        let mut map = Map::new();
        for (key, value) in entries {
            map.insert((*key).to_owned(), value.clone());
        }
        map
    }

    #[test]
    fn luhn_matches_the_ts_check_digit() {
        assert!(is_valid_luhn("4111 1111 1111 1111"));
        assert!(is_valid_luhn("4111111111111111"));
        assert!(!is_valid_luhn("4111111111111112"));
        assert!(!is_valid_luhn("0"));
        assert!(!is_valid_luhn(""));
    }

    #[test]
    fn required_and_optional_fields() {
        let mut phone = field("phone");
        phone.required = Some(true);
        phone.regex = Some("^09[0-9]{8}$".to_owned());
        let error =
            validate_rail_fields(std::slice::from_ref(&phone), &form(&[])).expect_err("required");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "RAIL_FIELD_INVALID");
        assert_eq!(error.details.expect("details")["reason"], "REQUIRED");

        let optional = field("email");
        assert!(validate_rail_fields(&[optional], &form(&[])).is_ok());
        // A blank string counts as absent, like the TS `absent` check.
        let blank = validate_rail_fields(
            std::slice::from_ref(&phone),
            &form(&[("phone", Value::String("   ".to_owned()))]),
        )
        .expect_err("blank");
        assert_eq!(blank.details.expect("details")["reason"], "REQUIRED");
    }

    #[test]
    fn length_type_regex_and_regex_configuration() {
        let mut phone = field("phone");
        phone.min_length = Some(10);
        phone.max_length = Some(10);
        phone.regex = Some("^09[0-9]{8}$".to_owned());
        let short = validate_rail_fields(
            std::slice::from_ref(&phone),
            &form(&[("phone", Value::String("0912".to_owned()))]),
        )
        .expect_err("short");
        assert_eq!(short.details.expect("details")["reason"], "MIN_LENGTH");
        let long = validate_rail_fields(
            std::slice::from_ref(&phone),
            &form(&[("phone", Value::String("09123456789".to_owned()))]),
        )
        .expect_err("long");
        assert_eq!(long.details.expect("details")["reason"], "MAX_LENGTH");
        let bad = validate_rail_fields(
            std::slice::from_ref(&phone),
            &form(&[("phone", Value::String("0812345678".to_owned()))]),
        )
        .expect_err("regex");
        assert_eq!(bad.details.expect("details")["reason"], "REGEX");
        assert!(validate_rail_fields(
            std::slice::from_ref(&phone),
            &form(&[("phone", Value::String("0912345678".to_owned()))])
        )
        .is_ok());
        // A number is accepted as text, like `String(raw)` in TS.
        assert!(validate_rail_fields(
            std::slice::from_ref(&phone),
            &form(&[("phone", Value::from(912_345_678u64))])
        )
        .is_err());
        let type_error = validate_rail_fields(
            std::slice::from_ref(&phone),
            &form(&[("phone", Value::Bool(true))]),
        )
        .expect_err("type");
        assert_eq!(
            type_error.details.expect("details")["reason"],
            "INVALID_TYPE"
        );

        let mut broken = field("phone");
        broken.regex = Some("(unclosed".to_owned());
        let error = validate_rail_fields(
            std::slice::from_ref(&broken),
            &form(&[("phone", Value::String("0912345678".to_owned()))]),
        )
        .expect_err("configuration");
        assert_eq!(error.status, 500);
        assert_eq!(error.code, "RAIL_FIELD_CONFIGURATION_INVALID");
    }

    #[test]
    fn checksum_and_wallet_type_allow_list() {
        let mut pan = field("pan");
        pan.checksum = Some("luhn".to_owned());
        assert!(validate_rail_fields(
            std::slice::from_ref(&pan),
            &form(&[("pan", Value::String("4111111111111111".to_owned()))])
        )
        .is_ok());
        let error = validate_rail_fields(
            std::slice::from_ref(&pan),
            &form(&[("pan", Value::String("4111111111111112".to_owned()))]),
        )
        .expect_err("checksum");
        assert_eq!(error.details.expect("details")["reason"], "CHECKSUM");

        let mut wallet = field("wallet_id");
        wallet.options_json = Some(serde_json::json!({
            "wallet_types": ["01", "02"],
            "wallet_type_offset": 0,
            "wallet_type_length": 2
        }));
        assert!(validate_rail_fields(
            std::slice::from_ref(&wallet),
            &form(&[("wallet_id", Value::String("0112345678".to_owned()))])
        )
        .is_ok());
        let error = validate_rail_fields(
            std::slice::from_ref(&wallet),
            &form(&[("wallet_id", Value::String("0912345678".to_owned()))]),
        )
        .expect_err("wallet type");
        assert_eq!(
            error.details.expect("details")["reason"],
            "WALLET_TYPE_NOT_ALLOWED"
        );
        // A non-digit separator does not shift the type code, like `replace(/\D/g, "")`.
        assert!(validate_rail_fields(
            std::slice::from_ref(&wallet),
            &form(&[("wallet_id", Value::String("01-1234-5678".to_owned()))])
        )
        .is_ok());
    }

    #[test]
    fn customer_aliases_are_read_in_order() {
        let values = form(&[
            ("phone", Value::String("  ".to_owned())),
            ("customer_mobile", Value::String(" 0912345678 ".to_owned())),
            ("mobile", Value::String("0999999999".to_owned())),
            ("card_bin", Value::String("411111".to_owned())),
            ("full_name", Value::String("Ahmed".to_owned())),
            ("walletId", Value::String("W-1".to_owned())),
            ("pan", Value::String("4111111111111111".to_owned())),
        ]);
        assert_eq!(customer_phone_of(&values).as_deref(), Some("0912345678"));
        assert_eq!(customer_card_alias_of(&values).as_deref(), Some("411111"));
        assert_eq!(customer_name_of(&values).as_deref(), Some("Ahmed"));
        assert_eq!(customer_wallet_of(&values).as_deref(), Some("W-1"));
        // A numeric value is not read (the TS helper only accepts strings).
        assert!(customer_phone_of(&form(&[("phone", Value::from(912_345_678u64))])).is_none());
    }

    #[test]
    fn masking_drops_pan_class_fields_and_keeps_four_digits() {
        let values = form(&[
            ("phone", Value::String("0912345678".to_owned())),
            ("cvv", Value::String("123".to_owned())),
            ("card_number", Value::String("4111111111111111".to_owned())),
            ("note", Value::String("ab".to_owned())),
            ("count", Value::from(3)),
        ]);
        let masked = masked_customer_fields(&values);
        assert_eq!(masked["phone"], Value::String("******5678".to_owned()));
        assert_eq!(masked["note"], Value::String("**".to_owned()));
        assert_eq!(masked["count"], Value::from(3));
        assert!(!masked.contains_key("cvv"));
        assert!(!masked.contains_key("card_number"));
        assert_eq!(mask_identifier("abcd"), "****");
        assert_eq!(mask_identifier("abc"), "***");
    }

    #[test]
    fn fingerprint_drops_empty_parts_and_hashes_the_rest() {
        let with_parts = fingerprint(&[Some("1.2.3.4"), Some(""), None, Some("ua")]);
        assert_eq!(
            with_parts,
            sha256_hex(b"1.2.3.4|ua"),
            "the empty and absent parts are dropped"
        );
        assert_eq!(fingerprint(&[]), sha256_hex(b""));
        assert_eq!(fingerprint(&[None, Some("")]), sha256_hex(b""));
    }

    #[test]
    fn wallet_type_codes_accept_both_keys() {
        let snake = as_options(&Some(serde_json::json!({"wallet_types": ["01", 2]})));
        assert_eq!(
            wallet_type_codes(&snake),
            Some(vec!["01".into(), "2".into()])
        );
        let camel = as_options(&Some(serde_json::json!({"walletTypes": ["05"]})));
        assert_eq!(wallet_type_codes(&camel), Some(vec!["05".into()]));
        assert_eq!(wallet_type_codes(&Map::new()), None);
        let empty = as_options(&Some(serde_json::json!({"wallet_types": []})));
        assert_eq!(wallet_type_codes(&empty), None);
    }
}
