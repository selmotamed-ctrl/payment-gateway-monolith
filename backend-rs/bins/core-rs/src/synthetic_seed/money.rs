//! Exact money helpers for the synthetic seeder.
//!
//! Port of `core-back/prisma/syntheticSeeder/money.ts`. Every amount is a [`Decimal`] rendered
//! with four fraction digits (`DECIMAL(18,4)`); no `f32`/`f64` ever holds money. The three
//! pricing functions mirror the private checkout pricing (`api/internal/checkout.ts`
//! `commissionForProfile`, `buildBreakdown`, `gatewayFeeForRoute`) so the synthetic history is
//! priced exactly like a live checkout. `test/synthetic-seeder-realism.test.ts` pins them in the
//! TypeScript tree; the Rust unit tests below pin the same examples.
//!
//! [`money_from_string`] is the audit representation: an `i128` scaled by 10^4 (the TypeScript
//! `Money` bigint), with the same one-digit look-ahead rounding on a fifth fraction digit.

use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::Value;

use crate::synthetic_seed::error::SyntheticSeedError;

/// Four-decimal rounding used by every money field (`toFixed(4)`).
#[must_use]
pub fn round4(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero)
}

/// Formats a money value with exactly four fraction digits.
///
/// The mantissa is formatted directly instead of relying on `Display` precision so the result is
/// exactly `toFixed(4)` on every rust_decimal version.
#[must_use]
pub fn money(value: Decimal) -> String {
    fixed(value, 4)
}

fn fixed(value: Decimal, scale: u32) -> String {
    let factor = 10_i128.pow(scale);
    let mut rounded = value.round_dp_with_strategy(scale, RoundingStrategy::MidpointAwayFromZero);
    rounded.rescale(scale);
    let mantissa = rounded.mantissa();
    let negative = mantissa < 0;
    let magnitude = mantissa.unsigned_abs();
    let integer = magnitude / factor as u128;
    let fraction = magnitude % factor as u128;
    if scale == 0 {
        format!("{}{integer}", if negative { "-" } else { "" })
    } else {
        format!(
            "{}{integer}.{fraction:0width$}",
            if negative { "-" } else { "" },
            width = scale as usize
        )
    }
}

/// Parses a decimal without any implicit default.
pub fn decimal_of(value: &str) -> Result<Decimal, SyntheticSeedError> {
    Decimal::from_str_exact(value.trim()).map_err(|_| {
        SyntheticSeedError::generation(format!("'{value}' is not a valid decimal money value"))
    })
}

/// Parses a JSON scalar (string or number) into a decimal; strings are exact, numbers are
/// rendered through their JSON text first.
pub fn decimal_json(value: &Value) -> Result<Decimal, SyntheticSeedError> {
    match value {
        Value::String(text) => decimal_of(text),
        Value::Number(number) => decimal_of(&number.to_string()),
        _ => Err(SyntheticSeedError::generation(
            "money JSON value must be a string or a number".to_string(),
        )),
    }
}

/// `commissionForProfile` (`checkout.ts`): FLAT/PERCENTAGE/HYBRID/TIERED with min/max.
#[must_use]
pub fn commission_for_profile(profile: &CommissionProfileLike, amount: Decimal) -> Decimal {
    let mut value = Decimal::ZERO;
    if profile.calc_type == "FLAT" || profile.calc_type == "HYBRID" {
        value += profile.flat_fee;
    }
    if profile.calc_type == "PERCENTAGE" || profile.calc_type == "HYBRID" {
        value += amount * profile.percentage_rate;
    }
    if profile.calc_type == "TIERED" {
        if let Some(Value::Array(tiers)) = &profile.tiers_json {
            for tier in tiers {
                let up_to = tier.get("upTo").or_else(|| tier.get("up_to"));
                let applies = match up_to {
                    None | Some(Value::Null) => true,
                    Some(raw) => match decimal_json(raw) {
                        Ok(limit) => amount <= limit,
                        Err(_) => false,
                    },
                };
                if applies {
                    if let Some(flat) = tier.get("flat").and_then(|raw| decimal_json(raw).ok()) {
                        value += flat;
                    }
                    if let Some(percent) =
                        tier.get("percent").and_then(|raw| decimal_json(raw).ok())
                    {
                        value += amount * percent;
                    }
                    break;
                }
            }
        }
    }
    if value < profile.min_fee {
        value = profile.min_fee;
    }
    if let Some(max_fee) = profile.max_fee {
        if value > max_fee {
            value = max_fee;
        }
    }
    value
}

/// The commission profile shape the pricing functions need.
#[derive(Debug, Clone, PartialEq)]
pub struct CommissionProfileLike {
    pub calc_type: String,
    pub flat_fee: Decimal,
    pub percentage_rate: Decimal,
    pub min_fee: Decimal,
    pub max_fee: Option<Decimal>,
    pub tiers_json: Option<Value>,
}

/// A checkout fee breakdown (`Breakdown`).
#[derive(Debug, Clone, PartialEq)]
pub struct Breakdown {
    pub commission: String,
    pub payer_surcharge: String,
    pub total_charged: String,
    pub merchant_credited: String,
    pub fee_bearer: String,
}

fn split_ratio(value: Option<&Value>) -> Decimal {
    let fallback = Decimal::new(5, 1); // 0.5
    let Some(Value::Object(record)) = value else {
        return fallback;
    };
    let raw = record
        .get("platformShare")
        .or_else(|| record.get("platform_share"))
        .or_else(|| record.get("share"));
    let Some(raw) = raw else {
        return fallback;
    };
    let Ok(parsed) = decimal_json(raw) else {
        return fallback;
    };
    if parsed < Decimal::ZERO || parsed > Decimal::ONE {
        return fallback;
    }
    parsed
}

/// `buildBreakdown` (`checkout.ts`): MERCHANT_ABSORBS / PAYER_SURCHARGE / SPLIT.
#[must_use]
pub fn build_breakdown(
    amount: Decimal,
    fee_bearer: &str,
    split_ratio_json: Option<&Value>,
    profile: &CommissionProfileLike,
) -> Breakdown {
    let commission = commission_for_profile(profile, amount);
    match fee_bearer {
        "PAYER_SURCHARGE" => Breakdown {
            commission: money(commission),
            payer_surcharge: money(commission),
            total_charged: money(amount + commission),
            merchant_credited: money(amount),
            fee_bearer: "PAYER_SURCHARGE".to_string(),
        },
        "SPLIT" => {
            let platform_share = split_ratio(split_ratio_json);
            let payer_share = commission * platform_share;
            Breakdown {
                commission: money(commission),
                payer_surcharge: money(payer_share),
                total_charged: money(amount + payer_share),
                merchant_credited: money(amount - (commission - payer_share)),
                fee_bearer: "SPLIT".to_string(),
            }
        }
        _ => Breakdown {
            commission: money(commission),
            payer_surcharge: "0.0000".to_string(),
            total_charged: money(amount),
            merchant_credited: money(amount - commission),
            fee_bearer: "MERCHANT_ABSORBS".to_string(),
        },
    }
}

/// `gatewayFeeForRoute` (`checkout.ts`): the pinned route cost model, percent interpreted as a
/// percentage (divided by 100), with min/max and TIERED/HYBRID support.
#[must_use]
pub fn gateway_fee_for_route(cost_model: Option<&Value>, amount: Decimal) -> String {
    let Some(Value::Object(model)) = cost_model else {
        return "0.0000".to_string();
    };
    let number = |key: &str| model.get(key).and_then(|raw| decimal_json(raw).ok());
    let mut cost = Decimal::ZERO;
    if let Some(flat) = number("flat") {
        cost += flat;
    }
    if let Some(percent) = number("percent") {
        cost += amount * percent / Decimal::ONE_HUNDRED;
    }
    let calc_type = model
        .get("calc_type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if calc_type == "TIERED" || calc_type == "HYBRID" {
        if let Some(Value::Array(tiers)) = model.get("tiers") {
            for tier in tiers {
                let up_to = tier.get("up_to");
                let applies = match up_to {
                    None | Some(Value::Null) => true,
                    Some(raw) => match decimal_json(raw) {
                        Ok(limit) => amount <= limit,
                        Err(_) => false,
                    },
                };
                if applies {
                    if let Some(flat) = tier.get("flat").and_then(|raw| decimal_json(raw).ok()) {
                        cost += flat;
                    }
                    if let Some(percent) =
                        tier.get("percent").and_then(|raw| decimal_json(raw).ok())
                    {
                        cost += amount * percent / Decimal::ONE_HUNDRED;
                    }
                    break;
                }
            }
        }
    }
    if let Some(min) = number("min") {
        if min > cost {
            cost = min;
        }
    }
    if let Some(max) = number("max") {
        if cost > max {
            cost = max;
        }
    }
    money(cost)
}

/// `feeAccrualOf`: `rail_routes.cost_model.accrue_fee_at_confirm`.
#[must_use]
pub fn fee_accrual_of(cost_model: Option<&Value>) -> bool {
    let Some(Value::Object(model)) = cost_model else {
        return false;
    };
    let Some(value) = model
        .get("accrue_fee_at_confirm")
        .or_else(|| model.get("accrueFeeAtConfirm"))
    else {
        return false;
    };
    match value {
        Value::Bool(flag) => *flag,
        Value::String(text) => text == "true",
        Value::Number(number) => number.as_i64() == Some(1),
        _ => false,
    }
}

/// The wire amount the gateway receives (`wireAmount`), mirroring Fake Rails' amount
/// normalisation. Returns `(wire, settled)` where `settled` is the LYD value the emulator
/// settles and the engine stores.
#[must_use]
pub fn wire_amount(gateway_code: &str, total: Decimal) -> (String, String) {
    if gateway_code == "moamalat" {
        let mut dirhams = (total * Decimal::ONE_THOUSAND)
            .round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
        dirhams.rescale(0);
        let wire = dirhams.to_string();
        let settled = decimal_of(&wire)
            .map(|value| value / Decimal::ONE_THOUSAND)
            .unwrap_or(Decimal::ZERO);
        return (wire, money(settled));
    }
    if gateway_code == "ly_pay" || gateway_code == "neompay" {
        let wire = fixed(total, 3);
        let settled = decimal_of(&wire)
            .map(money)
            .unwrap_or_else(|_| money(total));
        return (wire, settled);
    }
    let wire = fixed(total, 2);
    let settled = decimal_of(&wire)
        .map(money)
        .unwrap_or_else(|_| money(total));
    (wire, settled)
}

/// Two-decimal rounding for wire amounts.
#[must_use]
pub fn round2(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

/// Three-decimal rounding for wire amounts.
#[must_use]
pub fn round3(value: Decimal) -> Decimal {
    value.round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero)
}

/// A realistic price point in `[min, max]` with a log-uniform shape (`pricePoint`).
///
/// The float only chooses the half-dinar / dinar / five-dinar step, as in the TypeScript
/// implementation; the amount itself is built from integers and is exact.
#[must_use]
pub fn price_point(roll: f64, min: f64, max: f64) -> String {
    let (log_min, log_max) = (min.max(0.001).ln(), max.max(min.max(0.001)).ln());
    let raw = (log_min + roll.clamp(0.0, 1.0) * (log_max - log_min)).exp();
    let step_milli: i64 = if raw < 100.0 {
        500
    } else if raw < 1_000.0 {
        1_000
    } else {
        5_000
    };
    let steps = ((raw * 1_000.0) / step_milli as f64).round().max(1.0) as i64;
    let amount_milli = steps.saturating_mul(step_milli);
    let amount = Decimal::from(amount_milli) / Decimal::ONE_THOUSAND;
    money(amount)
}

/// The audit money representation: an `i128` scaled by 10^4.
pub const MONEY_SCALE: i128 = 10_000;

/// Parses a money string into the scaled `i128`, rounding a fifth fraction digit like the
/// TypeScript `moneyFromString` helper.
pub fn money_from_string(value: &str) -> Result<i128, SyntheticSeedError> {
    let trimmed = value.trim();
    let (negative, unsigned) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    let mut parts = unsigned.split('.');
    let int_part = parts.next().unwrap_or_default();
    let frac_part = parts.next().unwrap_or_default();
    if parts.next().is_some()
        || int_part.is_empty()
        || !int_part.bytes().all(|byte| byte.is_ascii_digit())
        || !frac_part.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(SyntheticSeedError::invariant(format!(
            "'{value}' is not a money value"
        )));
    }
    let integer: i128 = int_part
        .parse()
        .map_err(|_| SyntheticSeedError::invariant(format!("'{value}' exceeds the money range")))?;
    let mut scaled = integer.checked_mul(MONEY_SCALE).ok_or_else(|| {
        SyntheticSeedError::invariant(format!("'{value}' exceeds the money range"))
    })?;
    let mut fraction = frac_part.to_string();
    while fraction.len() < 4 {
        fraction.push('0');
    }
    let kept = fraction.get(0..4).unwrap_or("0000");
    let rest = fraction.get(4..).unwrap_or_default();
    let kept_value: i128 = kept
        .parse()
        .map_err(|_| SyntheticSeedError::invariant(format!("'{value}' has an invalid fraction")))?;
    scaled = scaled.checked_add(kept_value).ok_or_else(|| {
        SyntheticSeedError::invariant(format!("'{value}' exceeds the money range"))
    })?;
    if rest.as_bytes().first().is_some_and(|digit| *digit >= b'5') {
        scaled += 1;
    }
    Ok(if negative { -scaled } else { scaled })
}

/// Formats the scaled audit money back to four fraction digits.
#[must_use]
pub fn money_to_string(scaled: i128) -> String {
    let negative = scaled < 0;
    let magnitude = scaled.unsigned_abs();
    let integer = magnitude / MONEY_SCALE as u128;
    let fraction = magnitude % MONEY_SCALE as u128;
    format!("{}{integer}.{fraction:04}", if negative { "-" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(calc: &str, flat: &str, rate: &str, min: &str) -> CommissionProfileLike {
        CommissionProfileLike {
            calc_type: calc.to_string(),
            flat_fee: decimal_of(flat).expect("flat"),
            percentage_rate: decimal_of(rate).expect("rate"),
            min_fee: decimal_of(min).expect("min"),
            max_fee: None,
            tiers_json: None,
        }
    }

    #[test]
    fn money_is_always_four_decimals() {
        assert_eq!(money(decimal_of("25").expect("value")), "25.0000");
        assert_eq!(money(decimal_of("0.1").expect("value")), "0.1000");
        assert_eq!(money(decimal_of("1.00005").expect("value")), "1.0001");
        assert_eq!(money(decimal_of("-1.00005").expect("value")), "-1.0001");
    }

    #[test]
    fn commission_hierarchy_matches_the_checkout() {
        let percentage = profile("PERCENTAGE", "0", "0.025", "0.25");
        assert_eq!(
            commission_for_profile(&percentage, decimal_of("100").expect("amount")),
            decimal_of("2.5").expect("expected")
        );
        let hybrid = profile("HYBRID", "1", "0.01", "0.25");
        assert_eq!(
            commission_for_profile(&hybrid, decimal_of("100").expect("amount")),
            decimal_of("2").expect("expected")
        );
        let capped = CommissionProfileLike {
            max_fee: Some(decimal_of("5").expect("max")),
            ..percentage.clone()
        };
        assert_eq!(
            commission_for_profile(&capped, decimal_of("1000").expect("amount")),
            decimal_of("5").expect("expected")
        );
        let tiered = CommissionProfileLike {
            calc_type: "TIERED".to_string(),
            flat_fee: Decimal::ZERO,
            percentage_rate: Decimal::ZERO,
            min_fee: decimal_of("0.25").expect("min"),
            max_fee: None,
            tiers_json: Some(serde_json::json!([
                {"upTo": "100", "percent": "0.030"},
                {"upTo": "1000", "percent": "0.025"},
                {"percent": "0.018"}
            ])),
        };
        assert_eq!(
            commission_for_profile(&tiered, decimal_of("200").expect("amount")),
            decimal_of("5").expect("expected")
        );
    }

    #[test]
    fn breakdown_three_bearers() {
        let profile = profile("PERCENTAGE", "0", "0.02", "0.25");
        let amount = decimal_of("100").expect("amount");
        let absorbs = build_breakdown(amount, "MERCHANT_ABSORBS", None, &profile);
        assert_eq!(absorbs.total_charged, "100.0000");
        assert_eq!(absorbs.merchant_credited, "98.0000");
        let surcharge = build_breakdown(amount, "PAYER_SURCHARGE", None, &profile);
        assert_eq!(surcharge.total_charged, "102.0000");
        assert_eq!(surcharge.merchant_credited, "100.0000");
        let split = build_breakdown(
            amount,
            "SPLIT",
            Some(&serde_json::json!({"platformShare": "0.5"})),
            &profile,
        );
        assert_eq!(split.payer_surcharge, "1.0000");
        assert_eq!(split.total_charged, "101.0000");
        assert_eq!(split.merchant_credited, "99.0000");
    }

    #[test]
    fn gateway_fee_percent_is_divided_by_100() {
        let model =
            serde_json::json!({"flat": "0.5000", "percent": "1.5", "min": "0.8", "max": "3"});
        assert_eq!(
            gateway_fee_for_route(Some(&model), decimal_of("100").expect("amount")),
            "2.0000"
        );
        assert_eq!(gateway_fee_for_route(None, Decimal::ZERO), "0.0000");
    }

    #[test]
    fn fee_accrual_flag_variants() {
        assert!(fee_accrual_of(Some(
            &serde_json::json!({"accrue_fee_at_confirm": true})
        )));
        assert!(fee_accrual_of(Some(
            &serde_json::json!({"accrueFeeAtConfirm": "true"})
        )));
        assert!(!fee_accrual_of(Some(
            &serde_json::json!({"accrue_fee_at_confirm": false})
        )));
        assert!(!fee_accrual_of(None));
    }

    #[test]
    fn wire_amount_rounds_like_fake_rails() {
        let total = decimal_of("12.3456").expect("amount");
        assert_eq!(
            wire_amount("moamalat", total),
            ("12346".to_string(), "12.3460".to_string())
        );
        assert_eq!(
            wire_amount("ly_pay", total),
            ("12.346".to_string(), "12.3460".to_string())
        );
        assert_eq!(
            wire_amount("edfali", total),
            ("12.35".to_string(), "12.3500".to_string())
        );
    }

    #[test]
    fn price_point_uses_libyan_steps() {
        assert!(price_point(0.0, 15.0, 1200.0).ends_with(".0000"));
        let high = price_point(1.0, 15.0, 1200.0);
        let value = decimal_of(&high).expect("value");
        assert!(value >= decimal_of("1000").expect("min"));
        assert_eq!(value % Decimal::from(5), Decimal::ZERO);
    }

    #[test]
    fn audit_money_matches_bigint_scaling() {
        assert_eq!(money_from_string("0.0000").expect("money"), 0);
        assert_eq!(money_from_string("-1.5000").expect("money"), -15_000);
        assert_eq!(money_from_string("12.34567").expect("money"), 123_457);
        assert_eq!(money_to_string(123_457), "12.3457");
        assert_eq!(money_to_string(-15_000), "-1.5000");
        assert!(money_from_string("abc").is_err());
    }
}
