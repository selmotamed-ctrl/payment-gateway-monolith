//! Input defaults and validation.
//!
//! Port of the executor-facing half of `core-back/lib/reportEngineSdk/compiler/InputFormZodCompiler.ts`:
//! `resolveInputPresetValue`, `resolveInputDefaults` and the field builders that decide the
//! `inputsUsed` object `executeReport` binds and hashes.
//!
//! Parity notes:
//! - defaults are `{...resolveInputDefaults(spec), ...inputs}` and the validated object is
//!   **shape-ordered** (the zod object iterates `spec.inputs`), so `inputsUsed` keeps the input
//!   declaration order, not the caller's key order;
//! - the object is `.strict()`: an unknown key is an error, and a non-required field may be
//!   `null`/absent;
//! - `string`/`uuid`/`entity_autocomplete` are `.trim()`ed, which changes the bound value;
//! - `number`/`integer`/`amount_minor` use `z.coerce.number()` (`Number(value)`), so `""`/`null`
//!   become `0` and `"12"` becomes `12`;
//! - a `daterange` is `{start, end}` with both strings at least 10 characters long, `end >= start`
//!   and at most `validation.max_range_days` (default 366) days apart;
//! - an `enum` without `validation.enum_values` accepts only `"DEFAULT"`.
//!
//! Known gap (recorded in the tracker): a `validation.regex` constraint is not evaluated because
//! the crate has no regex dependency; every other constraint is enforced.

#![forbid(unsafe_code)]

use serde_json::{Map, Value};

use crate::spec::{InputSpec, ReportSpec};
use crate::time;

/// `parseDecimal`-safe decimal check for `z.coerce.number()`: JS `Number(value)` then `finite()`.
fn coerce_number(value: &Value) -> Option<f64> {
    match value {
        Value::Null => Some(0.0),
        Value::Bool(boolean) => Some(if *boolean { 1.0 } else { 0.0 }),
        Value::Number(number) => number.as_f64().filter(|float| float.is_finite()),
        Value::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Some(0.0);
            }
            trimmed
                .parse::<f64>()
                .ok()
                .filter(|float| float.is_finite())
        }
        Value::Array(_) | Value::Object(_) => None,
    }
}

/// `Number.isInteger`.
fn is_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0
}

fn json_number(value: f64) -> Value {
    if let Some(integer) = i64_checked(value) {
        return Value::from(integer);
    }
    serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number)
}

fn i64_checked(value: f64) -> Option<i64> {
    if value.is_finite()
        && value.fract() == 0.0
        && (-9_007_199_254_740_992.0..=9_007_199_254_740_992.0).contains(&value)
    {
        #[allow(clippy::cast_possible_truncation)]
        return Some(value as i64);
    }
    None
}

fn is_required(field: &InputSpec) -> bool {
    field.required != Some(false)
}

/// The input `validation` object (`field.validation`).
fn validation(field: &InputSpec) -> Option<&Value> {
    field.extra.get("validation")
}

fn number_of(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64)
}

fn uuid_regex(text: &str) -> bool {
    // `^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$` (case-insensitive).
    let bytes = text.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    let groups = [8, 4, 4, 4, 12];
    let mut index = 0;
    for (position, size) in groups.iter().enumerate() {
        if position > 0 {
            if bytes.get(index) != Some(&b'-') {
                return false;
            }
            index += 1;
        }
        for _ in 0..*size {
            let Some(byte) = bytes.get(index) else {
                return false;
            };
            if !byte.is_ascii_hexdigit() {
                return false;
            }
            index += 1;
        }
    }
    if index != bytes.len() {
        return false;
    }
    let version = bytes.get(14).copied().unwrap_or(b'0');
    if !(b'1'..=b'8').contains(&version) {
        return false;
    }
    let variant = bytes.get(19).copied().unwrap_or(b'0').to_ascii_lowercase();
    matches!(variant, b'8' | b'9' | b'a' | b'b')
}

fn enum_values(field: &InputSpec) -> Vec<String> {
    validation(field)
        .and_then(|validation| validation.get("enum_values"))
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|values| !values.is_empty())
        .unwrap_or_else(|| vec!["DEFAULT".to_owned()])
}

fn is_currency_source(field: &InputSpec) -> bool {
    field
        .autocomplete
        .as_ref()
        .is_some_and(|autocomplete| autocomplete.source == "currencies")
}

/// `resolveInputPresetValue` + `resolveInputDefaults` for one field.
fn resolve_default(field: &InputSpec, now_epoch_ms: i64) -> Option<Value> {
    let raw = field.extra.get("default_value")?;
    if let Some(object) = raw.as_object() {
        if let Some(preset) = object.get("preset").and_then(Value::as_str) {
            return Some(match time::Preset::from_wire(preset) {
                Some(preset) => time::preset_value(preset, &field.input_type, now_epoch_ms),
                None => raw.clone(),
            });
        }
        if let Some(literal) = object.get("literal") {
            return Some(literal.clone());
        }
    }
    Some(raw.clone())
}

/// `resolveInputDefaults`: every field with a `default_value`, in declaration order.
#[must_use]
pub fn resolve_input_defaults(spec: &ReportSpec, now_epoch_ms: i64) -> Map<String, Value> {
    let mut values = Map::new();
    for field in &spec.inputs {
        if let Some(default) = resolve_default(field, now_epoch_ms) {
            values.insert(field.key.clone(), default);
        }
    }
    values
}

/// `ReportInputValidationError`: `<path>: <message>` joined by `"; "`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputError {
    /// One entry per issue.
    pub issues: Vec<String>,
}

impl InputError {
    /// A single-issue error.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            issues: vec![message.into()],
        }
    }

    /// The joined message.
    #[must_use]
    pub fn message(&self) -> String {
        self.issues.join("; ")
    }
}

impl std::fmt::Display for InputError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for InputError {}

fn validate_field(field: &InputSpec, value: &Value) -> Result<Value, String> {
    let key = &field.key;
    let validation = validation(field);
    if value.is_null() {
        if is_required(field) {
            return Err(format!(
                "{key}: expected {}, received null",
                field.input_type
            ));
        }
        return Ok(Value::Null);
    }
    match field.input_type.as_str() {
        "string" => {
            let Value::String(text) = value else {
                return Err(format!("{key}: expected string"));
            };
            let text = text.trim();
            if let Some(min) = number_of(validation.and_then(|v| v.get("min_length"))) {
                if (text.chars().count() as f64) < min {
                    return Err(format!(
                        "{key}: string must contain at least {min} character(s)"
                    ));
                }
            }
            if let Some(max) = number_of(validation.and_then(|v| v.get("max_length"))) {
                if (text.chars().count() as f64) > max {
                    return Err(format!(
                        "{key}: string must contain at most {max} character(s)"
                    ));
                }
            }
            Ok(Value::String(text.to_owned()))
        }
        "uuid" | "entity_autocomplete" => {
            let Value::String(text) = value else {
                return Err(format!("{key}: expected string"));
            };
            let text = text.trim();
            if is_currency_source(field) {
                if text.is_empty() || text.chars().count() > 64 {
                    return Err(format!("{key}: must be 1..=64 characters"));
                }
            } else if !uuid_regex(text) {
                return Err(format!("Field \"{key}\" must be a valid UUID"));
            }
            Ok(Value::String(text.to_owned()))
        }
        "entity_multi_autocomplete" => {
            let Value::Array(items) = value else {
                return Err(format!("{key}: expected array"));
            };
            let minimum = if is_required(field) { 1 } else { 0 };
            if items.len() < minimum {
                return Err(format!(
                    "{key}: array must contain at least {minimum} item(s)"
                ));
            }
            if items.len() > 50 {
                return Err(format!("{key}: array must contain at most 50 item(s)"));
            }
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Value::String(text) = item else {
                    return Err(format!("{key}: expected string items"));
                };
                let text = text.trim();
                if is_currency_source(field) {
                    if text.is_empty() || text.chars().count() > 64 {
                        return Err(format!("{key}: items must be 1..=64 characters"));
                    }
                } else if !uuid_regex(text) {
                    return Err(format!("Field \"{key}\" items must be valid UUIDs"));
                }
                out.push(Value::String(text.to_owned()));
            }
            Ok(Value::Array(out))
        }
        "number" => {
            let number = coerce_number(value).ok_or_else(|| format!("{key}: expected number"))?;
            if let Some(min) = number_of(validation.and_then(|v| v.get("min"))) {
                if number < min {
                    return Err(format!("{key}: number must be >= {min}"));
                }
            }
            if let Some(max) = number_of(validation.and_then(|v| v.get("max"))) {
                if number > max {
                    return Err(format!("{key}: number must be <= {max}"));
                }
            }
            Ok(json_number(number))
        }
        "integer" | "amount_minor" => {
            let number = coerce_number(value).ok_or_else(|| format!("{key}: expected integer"))?;
            if !is_integer(number) {
                return Err(format!("{key}: expected integer"));
            }
            if let Some(min) = number_of(validation.and_then(|v| v.get("min"))) {
                if number < min {
                    return Err(format!("{key}: number must be >= {min}"));
                }
            }
            if let Some(max) = number_of(validation.and_then(|v| v.get("max"))) {
                if number > max {
                    return Err(format!("{key}: number must be <= {max}"));
                }
            }
            Ok(i64_checked(number).map_or_else(|| json_number(number), Value::from))
        }
        "boolean" => match value {
            Value::Bool(boolean) => Ok(Value::Bool(*boolean)),
            _ => Err(format!("{key}: expected boolean")),
        },
        "date" => {
            let Value::String(text) = value else {
                return Err(format!("{key}: expected string"));
            };
            let bytes = text.as_bytes();
            let formatted = bytes.len() == 10
                && bytes.iter().enumerate().all(|(index, byte)| {
                    if index == 4 || index == 7 {
                        *byte == b'-'
                    } else {
                        byte.is_ascii_digit()
                    }
                });
            if !formatted {
                return Err(format!("Field \"{key}\" must be YYYY-MM-DD"));
            }
            Ok(Value::String(text.clone()))
        }
        "datetime" => {
            let Value::String(text) = value else {
                return Err(format!("{key}: expected string"));
            };
            if text.len() <= 10 || !text.contains('T') || time::parse_iso_epoch_ms(text).is_none() {
                return Err(format!("Field \"{key}\" must be an ISO-8601 UTC datetime"));
            }
            Ok(Value::String(text.clone()))
        }
        "daterange" => {
            let Value::Object(range) = value else {
                return Err(format!("{key}: expected an object with start and end"));
            };
            let start = range.get("start").and_then(Value::as_str);
            let end = range.get("end").and_then(Value::as_str);
            let (Some(start), Some(end)) = (start, end) else {
                return Err(format!("{key}: start and end are required strings"));
            };
            if start.len() < 10 || end.len() < 10 {
                return Err(format!(
                    "{key}: start and end must be at least 10 characters"
                ));
            }
            let Some(start_ms) = time::parse_iso_epoch_ms(start) else {
                return Err(format!(
                    "Field \"{key}\" must have a valid start and end date where end >= start."
                ));
            };
            let Some(end_ms) = time::parse_iso_epoch_ms(end) else {
                return Err(format!(
                    "Field \"{key}\" must have a valid start and end date where end >= start."
                ));
            };
            if end_ms < start_ms {
                return Err(format!(
                    "Field \"{key}\" must have a valid start and end date where end >= start."
                ));
            }
            let max_days =
                number_of(validation.and_then(|v| v.get("max_range_days"))).unwrap_or(366.0);
            if time::range_days(start_ms, end_ms) > max_days {
                return Err(format!(
                    "Date range for \"{key}\" cannot exceed {} days (partition safety limit).",
                    max_days.trunc()
                ));
            }
            let mut out = Map::new();
            out.insert("start".to_owned(), Value::String(start.to_owned()));
            out.insert("end".to_owned(), Value::String(end.to_owned()));
            Ok(Value::Object(out))
        }
        "enum" => {
            let Value::String(text) = value else {
                return Err(format!("{key}: expected string"));
            };
            let allowed = enum_values(field);
            if !allowed.iter().any(|candidate| candidate == text) {
                return Err(format!("{key}: expected one of {}", allowed.join(", ")));
            }
            Ok(Value::String(text.clone()))
        }
        "multi_enum" => {
            let Value::Array(items) = value else {
                return Err(format!("{key}: expected array"));
            };
            let allowed = enum_values(field);
            let minimum = if is_required(field) { 1 } else { 0 };
            if items.len() < minimum {
                return Err(format!(
                    "{key}: array must contain at least {minimum} item(s)"
                ));
            }
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Value::String(text) = item else {
                    return Err(format!("{key}: expected string items"));
                };
                if !allowed.iter().any(|candidate| candidate == text) {
                    return Err(format!("{key}: expected one of {}", allowed.join(", ")));
                }
                out.push(Value::String(text.clone()));
            }
            Ok(Value::Array(out))
        }
        other => Err(format!("{key}: unsupported input type \"{other}\"")),
    }
}

/// `synthesizeDefaultInputs`: a valid sample value for every declared input.
///
/// The Studio preview and the Layer 5 dry run execute a draft before a user has filled the form;
/// every sample satisfies the field's validation (UUID version/variant, ISO dates, enum values),
/// which is why the UUID is `00000000-0000-4000-8000-000000000000` and not all zeroes (zod rejects
/// the latter).
#[must_use]
pub fn synthesize_default_inputs(spec: &ReportSpec, now_epoch_ms: i64) -> Map<String, Value> {
    let mut values = Map::new();
    for field in &spec.inputs {
        if let Some(default) = resolve_default(field, now_epoch_ms) {
            values.insert(field.key.clone(), default);
            continue;
        }
        let sample = match field.input_type.as_str() {
            "uuid" | "entity_autocomplete" => {
                if is_currency_source(field) {
                    Value::String("LYD".to_owned())
                } else {
                    Value::String("00000000-0000-4000-8000-000000000000".to_owned())
                }
            }
            "entity_multi_autocomplete" => Value::Array(vec![Value::String(
                "00000000-0000-4000-8000-000000000000".to_owned(),
            )]),
            "date" => Value::String(time::date_only_from_epoch_ms(now_epoch_ms)),
            "datetime" => Value::String(time::iso_from_epoch_ms(now_epoch_ms)),
            "daterange" => {
                let mut range = Map::new();
                range.insert(
                    "start".to_owned(),
                    Value::String(time::iso_from_epoch_ms(
                        now_epoch_ms - 29 * time::MS_PER_DAY,
                    )),
                );
                range.insert(
                    "end".to_owned(),
                    Value::String(time::iso_from_epoch_ms(now_epoch_ms)),
                );
                Value::Object(range)
            }
            "number" | "integer" => Value::from(1),
            "amount_minor" => Value::from(1_000),
            "boolean" => Value::Bool(true),
            "enum" => Value::String(
                enum_values(field)
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "DEFAULT".to_owned()),
            ),
            "multi_enum" => Value::Array(vec![Value::String(
                enum_values(field)
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "DEFAULT".to_owned()),
            )]),
            _ => Value::String("sample".to_owned()),
        };
        values.insert(field.key.clone(), sample);
    }
    values
}

/// `compileReportInputsToZodObject(spec).safeParse({...defaults, ...inputs})`.
pub fn validate_inputs(
    spec: &ReportSpec,
    provided: &Map<String, Value>,
    now_epoch_ms: i64,
) -> Result<Map<String, Value>, InputError> {
    let defaults = resolve_input_defaults(spec, now_epoch_ms);
    let mut merged = defaults;
    for (key, value) in provided {
        merged.insert(key.clone(), value.clone());
    }

    let mut issues: Vec<String> = Vec::new();
    let known: Vec<&str> = spec.inputs.iter().map(|field| field.key.as_str()).collect();
    let unknown: Vec<&str> = merged
        .keys()
        .filter(|key| !known.contains(&key.as_str()))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        let quoted: Vec<String> = unknown.iter().map(|key| format!("'{key}'")).collect();
        issues.push(format!(
            "Unrecognized key(s) in object: {}",
            quoted.join(", ")
        ));
    }

    let mut inputs_used = Map::new();
    for field in &spec.inputs {
        let Some(value) = merged.get(&field.key) else {
            if is_required(field) {
                issues.push(format!("{}: Required", field.key));
            }
            continue;
        };
        match validate_field(field, value) {
            Ok(resolved) => {
                inputs_used.insert(field.key.clone(), resolved);
            }
            Err(message) => issues.push(message),
        }
    }

    if issues.is_empty() {
        Ok(inputs_used)
    } else {
        Err(InputError { issues })
    }
}

/// The first daterange-looking value of `inputsUsed` (`executeReport`'s `periodInput`).
#[must_use]
pub fn first_period(inputs_used: &Map<String, Value>) -> Option<(String, String)> {
    for value in inputs_used.values() {
        if let Value::Object(object) = value {
            let start = object.get("start").and_then(Value::as_str);
            let end = object.get("end").and_then(Value::as_str);
            if let (Some(start), Some(end)) = (start, end) {
                return Some((start.to_owned(), end.to_owned()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spec_with_inputs(inputs: Value) -> ReportSpec {
        serde_json::from_value(json!({"inputs": inputs})).expect("spec")
    }

    fn inputs(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap_or_default()
    }

    fn now() -> i64 {
        time::parse_iso_epoch_ms("2026-03-15T10:20:30.400Z").expect("fixture")
    }

    #[test]
    fn defaults_resolve_presets_and_literals() {
        let spec = spec_with_inputs(json!([
            {"key": "period", "type": "daterange", "default_value": {"preset": "LAST_7_DAYS"}},
            {"key": "day", "type": "date", "default_value": {"preset": "TODAY"}},
            {"key": "currency", "type": "string", "default_value": {"literal": "LYD"}},
            {"key": "limit", "type": "integer", "default_value": 25},
            {"key": "none", "type": "string", "required": false}
        ]));
        let defaults = resolve_input_defaults(&spec, now());
        assert_eq!(
            defaults.get("period"),
            Some(&json!({"start": "2026-03-09T00:00:00.000Z", "end": "2026-03-15T23:59:59.999Z"}))
        );
        assert_eq!(defaults.get("day"), Some(&json!("2026-03-15")));
        assert_eq!(defaults.get("currency"), Some(&json!("LYD")));
        assert_eq!(defaults.get("limit"), Some(&json!(25)));
        assert!(!defaults.contains_key("none"));

        let used = validate_inputs(&spec, &Map::new(), now()).expect("valid");
        // Zod's output follows the shape order.
        let keys: Vec<&str> = used.keys().map(String::as_str).collect();
        assert_eq!(keys, vec!["period", "day", "currency", "limit"]);
    }

    #[test]
    fn provided_values_override_defaults_and_are_coerced() {
        let spec = spec_with_inputs(json!([
            {"key": "currency", "type": "string", "default_value": "LYD"},
            {"key": "count", "type": "integer"},
            {"key": "ratio", "type": "number"},
            {"key": "flag", "type": "boolean"}
        ]));
        let used = validate_inputs(
            &spec,
            &inputs(json!({"currency": "  USD  ", "count": "12", "ratio": true, "flag": false})),
            now(),
        )
        .expect("valid");
        assert_eq!(
            used.get("currency"),
            Some(&json!("USD")),
            "z.string().trim()"
        );
        assert_eq!(used.get("count"), Some(&json!(12)));
        assert_eq!(used.get("ratio"), Some(&json!(1)));
        assert_eq!(used.get("flag"), Some(&json!(false)));
    }

    #[test]
    fn strict_object_rejects_unknown_keys() {
        let spec = spec_with_inputs(json!([{"key": "currency", "type": "string"}]));
        let error = validate_inputs(
            &spec,
            &inputs(json!({"currency": "LYD", "extra": 1})),
            now(),
        )
        .expect_err("unknown key");
        assert_eq!(error.message(), "Unrecognized key(s) in object: 'extra'");
    }

    #[test]
    fn required_and_optional_fields_follow_zod() {
        let spec = spec_with_inputs(json!([
            {"key": "required_text", "type": "string"},
            {"key": "optional_text", "type": "string", "required": false}
        ]));
        let error = validate_inputs(&spec, &Map::new(), now()).expect_err("required");
        assert_eq!(error.message(), "required_text: Required");

        let used = validate_inputs(
            &spec,
            &inputs(json!({"required_text": "x", "optional_text": null})),
            now(),
        )
        .expect("valid");
        assert_eq!(used.get("optional_text"), Some(&Value::Null));

        let error = validate_inputs(&spec, &inputs(json!({"required_text": null})), now())
            .expect_err("null required");
        assert!(error.message().contains("received null"));
    }

    #[test]
    fn uuid_and_currency_entity_inputs_use_the_right_rule() {
        let spec = spec_with_inputs(json!([
            {"key": "merchantId", "type": "entity_autocomplete", "autocomplete": {"source": "merchants"}},
            {"key": "currency", "type": "entity_autocomplete", "autocomplete": {"source": "currencies"}}
        ]));
        let good = inputs(json!({
            "merchantId": "11111111-1111-4111-8111-111111111111",
            "currency": "LYD"
        }));
        assert!(validate_inputs(&spec, &good, now()).is_ok());
        for bad_merchant in [
            "11111111-1111-4111-8111-11111111111",
            "11111111-1111-0111-8111-111111111111",
            "not-a-uuid",
        ] {
            let bad = inputs(json!({"merchantId": bad_merchant, "currency": "LYD"}));
            assert!(
                validate_inputs(&spec, &bad, now()).is_err(),
                "{bad_merchant}"
            );
        }
        let bad_currency = inputs(json!({
            "merchantId": "11111111-1111-4111-8111-111111111111",
            "currency": ""
        }));
        assert!(validate_inputs(&spec, &bad_currency, now()).is_err());
    }

    #[test]
    fn dateranges_enforce_order_and_the_partition_limit() {
        let spec = spec_with_inputs(json!([
            {"key": "period", "type": "daterange", "validation": {"max_range_days": 31}}
        ]));
        let valid = inputs(
            json!({"period": {"start": "2026-01-01T00:00:00.000Z", "end": "2026-01-31T23:59:59.999Z"}}),
        );
        let used = validate_inputs(&spec, &valid, now()).expect("valid");
        assert_eq!(
            used.get("period"),
            Some(&json!({"start": "2026-01-01T00:00:00.000Z", "end": "2026-01-31T23:59:59.999Z"}))
        );
        // Extra keys inside the range object are stripped by z.object.
        let with_extra =
            inputs(json!({"period": {"start": "2026-01-01", "end": "2026-01-02", "x": 1}}));
        let used = validate_inputs(&spec, &with_extra, now()).expect("valid");
        assert_eq!(
            used.get("period"),
            Some(&json!({"start": "2026-01-01", "end": "2026-01-02"}))
        );

        let reversed = inputs(json!({"period": {"start": "2026-02-01", "end": "2026-01-01"}}));
        assert!(validate_inputs(&spec, &reversed, now())
            .unwrap_err()
            .message()
            .contains("end >= start"));
        let too_long = inputs(json!({"period": {"start": "2026-01-01", "end": "2026-03-15"}}));
        assert!(validate_inputs(&spec, &too_long, now())
            .unwrap_err()
            .message()
            .contains("cannot exceed 31 days"));
        let short = inputs(json!({"period": {"start": "2026-01-01", "end": "2026"}}));
        assert!(validate_inputs(&spec, &short, now()).is_err());
    }

    #[test]
    fn enums_multi_enums_dates_and_datetimes() {
        let spec = spec_with_inputs(json!([
            {"key": "env", "type": "enum", "validation": {"enum_values": ["LIVE", "SANDBOX"]}},
            {"key": "states", "type": "multi_enum", "validation": {"enum_values": ["A", "B"]}},
            {"key": "day", "type": "date"},
            {"key": "at", "type": "datetime"}
        ]));
        let used = validate_inputs(
            &spec,
            &inputs(json!({
                "env": "LIVE",
                "states": ["A", "B"],
                "day": "2026-01-01",
                "at": "2026-01-01T10:00:00.000Z"
            })),
            now(),
        )
        .expect("valid");
        assert_eq!(used.get("env"), Some(&json!("LIVE")));

        let bad = inputs(
            json!({"env": "PROD", "states": ["A"], "day": "2026-01-01", "at": "2026-01-01T10:00:00.000Z"}),
        );
        assert!(validate_inputs(&spec, &bad, now())
            .unwrap_err()
            .message()
            .contains("expected one of"));
        let bad = inputs(
            json!({"env": "LIVE", "states": [], "day": "01-01-2026", "at": "2026-01-01T10:00:00.000Z"}),
        );
        let error = validate_inputs(&spec, &bad, now()).expect_err("invalid");
        assert!(error.message().contains("at least 1"));
        assert!(error.message().contains("must be YYYY-MM-DD"));
        let bad = inputs(
            json!({"env": "LIVE", "states": ["A"], "day": "2026-01-01", "at": "2026-01-01 10:00"}),
        );
        assert!(validate_inputs(&spec, &bad, now())
            .unwrap_err()
            .message()
            .contains("ISO-8601"));
    }

    #[test]
    fn an_enum_without_values_accepts_only_default() {
        let spec = spec_with_inputs(json!([{"key": "kind", "type": "enum"}]));
        assert_eq!(
            validate_inputs(&spec, &inputs(json!({"kind": "DEFAULT"})), now())
                .expect("valid")
                .get("kind"),
            Some(&json!("DEFAULT"))
        );
        assert!(validate_inputs(&spec, &inputs(json!({"kind": "OTHER"})), now()).is_err());
    }

    #[test]
    fn coerce_number_matches_javascript() {
        assert_eq!(coerce_number(&json!("12")), Some(12.0));
        assert_eq!(coerce_number(&json!(" 12 ")), Some(12.0));
        assert_eq!(coerce_number(&json!("")), Some(0.0));
        assert_eq!(coerce_number(&Value::Null), Some(0.0));
        assert_eq!(coerce_number(&json!(true)), Some(1.0));
        assert_eq!(coerce_number(&json!("12abc")), None);
        assert_eq!(coerce_number(&json!([1])), None);
        assert!(is_integer(2.0));
        assert!(!is_integer(2.5));
    }

    #[test]
    fn synthesized_sample_inputs_pass_validation() {
        let spec = spec_with_inputs(json!([
            {"key": "merchantId", "type": "entity_autocomplete", "autocomplete": {"source": "merchants"}},
            {"key": "currency", "type": "entity_autocomplete", "autocomplete": {"source": "currencies"}},
            {"key": "period", "type": "daterange", "validation": {"max_range_days": 92}},
            {"key": "day", "type": "date"},
            {"key": "at", "type": "datetime"},
            {"key": "count", "type": "integer"},
            {"key": "amount", "type": "amount_minor"},
            {"key": "flag", "type": "boolean"},
            {"key": "env", "type": "enum", "validation": {"enum_values": ["LIVE", "SANDBOX"]}},
            {"key": "states", "type": "multi_enum", "validation": {"enum_values": ["A", "B"]}},
            {"key": "note", "type": "string"}
        ]));
        let samples = synthesize_default_inputs(&spec, now());
        assert_eq!(
            samples.get("merchantId"),
            Some(&json!("00000000-0000-4000-8000-000000000000"))
        );
        assert_eq!(samples.get("currency"), Some(&json!("LYD")));
        assert_eq!(samples.get("count"), Some(&json!(1)));
        assert_eq!(samples.get("amount"), Some(&json!(1000)));
        assert_eq!(samples.get("flag"), Some(&json!(true)));
        assert_eq!(samples.get("env"), Some(&json!("LIVE")));
        assert_eq!(samples.get("states"), Some(&json!(["A"])));
        assert_eq!(samples.get("day"), Some(&json!("2026-03-15")));
        assert_eq!(samples.get("at"), Some(&json!("2026-03-15T10:20:30.400Z")));
        assert_eq!(samples.get("note"), Some(&json!("sample")));
        // The synthesized set satisfies the compiled schema (including the 92-day range limit).
        let used = validate_inputs(&spec, &samples, now()).expect("samples validate");
        assert_eq!(used.keys().count(), 11);
    }

    #[test]
    fn first_period_finds_the_first_range() {
        let mut inputs_used = Map::new();
        inputs_used.insert("currency".to_owned(), json!("LYD"));
        inputs_used.insert(
            "period".to_owned(),
            json!({"start": "2026-01-01T00:00:00.000Z", "end": "2026-01-31T23:59:59.999Z"}),
        );
        assert_eq!(
            first_period(&inputs_used),
            Some((
                "2026-01-01T00:00:00.000Z".to_owned(),
                "2026-01-31T23:59:59.999Z".to_owned()
            ))
        );
        let mut none = Map::new();
        none.insert("period".to_owned(), json!({"start": 1, "end": 2}));
        assert_eq!(first_period(&none), None);
    }

    #[test]
    fn uuid_regex_matches_the_zod_rule() {
        assert!(uuid_regex("11111111-1111-4111-8111-111111111111"));
        assert!(uuid_regex("ABC00000-0000-4000-8000-000000000001"));
        assert!(!uuid_regex("11111111-1111-4111-8111-11111111111Z"));
        assert!(!uuid_regex("11111111-1111-4111-c111-111111111111"));
        assert!(!uuid_regex("11111111-1111-9111-8111-111111111111"));
        assert!(!uuid_regex(""));
    }
}
