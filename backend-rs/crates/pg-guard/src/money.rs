//! Exact money helpers shared by the guard, the AML rules and the screening service.
//!
//! Port of `core-back/engine/db/money.ts`. The TypeScript layer keeps money as a bigint of
//! 1/10 000 units; the Rust port uses `rust_decimal::Decimal` (chapter 3 §2 rule 2: no `f32`/`f64`
//! in money). Every conversion here therefore goes through the decimal parser, never through a
//! floating point value, and rounding is `MidpointAwayFromZero` (the TS `roundHalfUp`).

#![forbid(unsafe_code)]

use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::Value;

/// `MONEY_DECIMALS`.
pub const MONEY_DECIMALS: u32 = 4;

/// The TS money pattern `^-?\d{1,18}(?:\.\d{1,18})?$` (`money.ts:8`), checked without a regex.
#[must_use]
pub fn is_money_text(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut index = 0;
    if bytes.first() == Some(&b'-') {
        index = 1;
    }
    let mut integer_digits = 0;
    while let Some(byte) = bytes.get(index) {
        if byte.is_ascii_digit() {
            integer_digits += 1;
            index += 1;
        } else {
            break;
        }
    }
    if integer_digits == 0 || integer_digits > 18 {
        return false;
    }
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let mut fraction_digits = 0;
        while let Some(byte) = bytes.get(index) {
            if byte.is_ascii_digit() {
                fraction_digits += 1;
                index += 1;
            } else {
                break;
            }
        }
        if fraction_digits == 0 || fraction_digits > 18 {
            return false;
        }
    }
    index == bytes.len()
}

/// Round to the money scale with the TS `roundHalfUp` (away from zero at the midpoint).
#[must_use]
pub fn round_money(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(MONEY_DECIMALS, RoundingStrategy::MidpointAwayFromZero)
}

/// Truncate to the money scale (the TS integer division of a scaled bigint).
#[must_use]
pub fn truncate_money(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(MONEY_DECIMALS, RoundingStrategy::ToZero)
}

/// `moneyToString`: four decimals, always.
#[must_use]
pub fn money_text(value: &Decimal) -> String {
    format!("{:.4}", round_money(*value))
}

/// `moneyFromString`: strict pattern, half-up rounding at the fifth decimal.
#[must_use]
pub fn money_from_string(raw: &str) -> Option<Decimal> {
    let trimmed = raw.trim();
    if !is_money_text(trimmed) {
        return None;
    }
    let parsed: Decimal = trimmed.parse().ok()?;
    Some(round_money(parsed))
}

/// `moneyFromDecimal`: accepts the JSON shapes the TS helper accepts (string or number).
///
/// A JSON `bigint` is a number for this purpose (JSON has no bigint), and a Date/object input is
/// impossible in a database-backed payload, so `null`, booleans, arrays and objects are refused
/// exactly like the TS `INVALID_AMOUNT` throw.
#[must_use]
pub fn money_from_json(value: &Value) -> Option<Decimal> {
    match value {
        Value::Null => None,
        Value::String(raw) => money_from_string(raw),
        Value::Number(number) => money_from_string(&number.to_string()),
        _ => None,
    }
}

/// `moneyFromDecimal` for a database column that may be absent.
#[must_use]
pub fn money_from_opt(value: Option<Decimal>) -> Option<Decimal> {
    value.map(round_money)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_pattern_matches_the_ts_regex() {
        for valid in [
            "0",
            "1",
            "-1",
            "123456789012345678",
            "1.0",
            "1.2345",
            "-0.0001",
        ] {
            assert!(is_money_text(valid), "{valid}");
        }
        for invalid in [
            "",
            "-",
            ".5",
            "1.",
            "1.2345678901234567890",
            "1e5",
            " 1",
            "+1",
            "1,5",
        ] {
            assert!(!is_money_text(invalid), "{invalid}");
        }
        assert!(is_money_text("123456789012345678.123456789012345678"));
        assert!(!is_money_text("1234567890123456789"));
    }

    #[test]
    fn string_parsing_rounds_half_up_at_the_fifth_decimal() {
        assert_eq!(
            money_text(&money_from_string("12.34565").expect("money")),
            "12.3457"
        );
        assert_eq!(
            money_text(&money_from_string("-12.34565").expect("money")),
            "-12.3457"
        );
        assert_eq!(
            money_text(&money_from_string("0.00004").expect("money")),
            "0.0000"
        );
        assert_eq!(
            money_text(&money_from_string("1000").expect("money")),
            "1000.0000"
        );
        assert!(money_from_string("1e5").is_none());
        assert!(money_from_string("").is_none());
    }

    #[test]
    fn json_numbers_never_go_through_a_float() {
        let value = serde_json::json!(110.25);
        assert_eq!(
            money_text(&money_from_json(&value).expect("money")),
            "110.2500"
        );
        assert!(money_from_json(&serde_json::json!(null)).is_none());
        assert!(money_from_json(&serde_json::json!(true)).is_none());
    }

    #[test]
    fn truncation_matches_the_ts_integer_division() {
        // 12.3456 × 95 / 100 = 11.72832 → TS bigint division truncates to 11.7283.
        let band =
            truncate_money(Decimal::new(123_456, 4) * Decimal::from(95) / Decimal::from(100));
        assert_eq!(money_text(&band), "11.7283");
        let negative =
            truncate_money(Decimal::new(-123_456, 4) * Decimal::from(95) / Decimal::from(100));
        assert_eq!(money_text(&negative), "-11.7283");
    }
}
