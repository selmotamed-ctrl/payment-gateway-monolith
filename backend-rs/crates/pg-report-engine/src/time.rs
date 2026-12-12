//! UTC date/time helpers.
//!
//! The crate deliberately carries no date library (the manifest is fixed): the executor needs
//! `new Date().toISOString()`, `TODAY_START_UTC` and the `default_value` presets of
//! `core-back/lib/reportEngineSdk/compiler/InputFormZodCompiler.ts`
//! (`resolveInputPresetValue`). Everything here is proleptic-Gregorian UTC and works on plain
//! integers (Howard Hinnant's `civil_from_days` / `days_from_civil`), so the values are exact and
//! testable.
//!
//! JS semantics reproduced:
//! - `Date.UTC(year, monthIndex, day)` normalises an out-of-range month/day (used by the presets
//!   for `PREVIOUS_MONTH` and `YESTERDAY`), so every helper takes a possibly out-of-range day and
//!   month and normalises through the day number.
//! - `toISOString()` is always `YYYY-MM-DDTHH:MM:SS.sssZ` with exactly three fraction digits.

#![forbid(unsafe_code)]

use serde_json::{Map, Value};

/// Milliseconds in one day.
pub const MS_PER_DAY: i64 = 86_400_000;

/// `Date.now()`.
#[must_use]
pub fn now_epoch_ms() -> i64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).unwrap_or(i64::MAX),
        Err(error) => -i64::try_from(error.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

fn floor_div(value: i64, divisor: i64) -> i64 {
    let quotient = value / divisor;
    if value % divisor != 0 && (value < 0) != (divisor < 0) {
        quotient - 1
    } else {
        quotient
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date (month is 1-based).
#[must_use]
pub fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = floor_div(year, 400);
    let year_of_era = year - era * 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// `(year, month, day)` for a day number since 1970-01-01.
#[must_use]
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719_468;
    let era = floor_div(shifted, 146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_piece = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_piece + 2) / 5 + 1;
    let month = if month_piece < 10 {
        month_piece + 3
    } else {
        month_piece - 9
    };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// `(year, month, day, hour, minute, second, millisecond)` for an epoch instant.
#[must_use]
pub fn parts_from_epoch_ms(epoch_ms: i64) -> (i64, i64, i64, i64, i64, i64, i64) {
    let days = floor_div(epoch_ms, MS_PER_DAY);
    let mut remainder = epoch_ms - days * MS_PER_DAY;
    let (year, month, day) = civil_from_days(days);
    let hour = remainder / 3_600_000;
    remainder -= hour * 3_600_000;
    let minute = remainder / 60_000;
    remainder -= minute * 60_000;
    let second = remainder / 1_000;
    let millisecond = remainder - second * 1_000;
    (year, month, day, hour, minute, second, millisecond)
}

/// `new Date(epochMs).toISOString()`.
#[must_use]
pub fn iso_from_epoch_ms(epoch_ms: i64) -> String {
    let (year, month, day, hour, minute, second, millisecond) = parts_from_epoch_ms(epoch_ms);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millisecond:03}Z")
}

/// `toISOString().slice(0, 10)`.
#[must_use]
pub fn date_only_from_epoch_ms(epoch_ms: i64) -> String {
    let (year, month, day, ..) = parts_from_epoch_ms(epoch_ms);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The UTC day number of an instant.
#[must_use]
pub fn day_number(epoch_ms: i64) -> i64 {
    floor_div(epoch_ms, MS_PER_DAY)
}

/// `startOfDayUtc(year, monthIndex, day)`, with JS `Date.UTC` normalisation.
#[must_use]
pub fn start_of_day_iso(year: i64, month: i64, day: i64) -> String {
    iso_from_epoch_ms(days_from_civil(year, month, day) * MS_PER_DAY)
}

/// `endOfDayUtc(year, monthIndex, day)`, with JS `Date.UTC` normalisation.
#[must_use]
pub fn end_of_day_iso(year: i64, month: i64, day: i64) -> String {
    iso_from_epoch_ms(days_from_civil(year, month, day) * MS_PER_DAY + MS_PER_DAY - 1)
}

/// `startOfDayUtc(...).slice(0, 10)`.
#[must_use]
pub fn date_only(year: i64, month: i64, day: i64) -> String {
    let (year, month, day) = civil_from_days(days_from_civil(year, month, day));
    format!("{year:04}-{month:02}-{day:02}")
}

/// The `default_value.preset` vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// Today.
    Today,
    /// Yesterday.
    Yesterday,
    /// The last seven days including today.
    Last7Days,
    /// The last thirty days including today.
    Last30Days,
    /// The current month up to today.
    CurrentMonth,
    /// The whole previous month.
    PreviousMonth,
}

impl Preset {
    /// Parses the wire value.
    #[must_use]
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "TODAY" => Some(Self::Today),
            "YESTERDAY" => Some(Self::Yesterday),
            "LAST_7_DAYS" => Some(Self::Last7Days),
            "LAST_30_DAYS" => Some(Self::Last30Days),
            "CURRENT_MONTH" => Some(Self::CurrentMonth),
            "PREVIOUS_MONTH" => Some(Self::PreviousMonth),
            _ => None,
        }
    }
}

/// `resolveInputPresetValue`: a daterange object for `daterange`, a `YYYY-MM-DD` string otherwise.
#[must_use]
pub fn preset_value(preset: Preset, input_type: &str, now_epoch_ms: i64) -> Value {
    let (year, month, day, ..) = parts_from_epoch_ms(now_epoch_ms);
    // `Date.UTC` month index is 0-based in the TS code; the helpers here take 1-based months.
    let range =
        |start_year: i64, start_month: i64, start_day: i64, end_month: i64, end_day: i64| {
            let mut object = Map::new();
            object.insert(
                "start".to_owned(),
                Value::String(start_of_day_iso(start_year, start_month, start_day)),
            );
            object.insert(
                "end".to_owned(),
                Value::String(end_of_day_iso(year, end_month, end_day)),
            );
            Value::Object(object)
        };
    match preset {
        Preset::Today => {
            if input_type == "daterange" {
                range(year, month, day, month, day)
            } else {
                Value::String(date_only(year, month, day))
            }
        }
        Preset::Yesterday => {
            if input_type == "daterange" {
                range(year, month, day - 1, month, day - 1)
            } else {
                Value::String(date_only(year, month, day - 1))
            }
        }
        Preset::Last7Days => range(year, month, day - 6, month, day),
        Preset::Last30Days => range(year, month, day - 29, month, day),
        Preset::CurrentMonth => range(year, month, 1, month, day),
        Preset::PreviousMonth => range(year, month - 1, 1, month, 0),
    }
}

/// Parses the ISO forms `Date.parse` accepts for the inputs (`YYYY-MM-DD`,
/// `YYYY-MM-DDTHH:MM[:SS[.sss]]` with `Z` or `±HH:MM`/`±HHMM`).
///
/// A timezone-less datetime is rejected, like `z.string().datetime()`.
#[must_use]
pub fn parse_iso_epoch_ms(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    let (date_part, rest) = if trimmed.len() == 10 {
        (trimmed, "")
    } else if trimmed.len() > 10 {
        (trimmed.get(..10)?, trimmed.get(10..)?)
    } else {
        return None;
    };
    let mut date_parts = date_part.split('-');
    let year = parse_fixed(date_parts.next()?, 4)?;
    let month = parse_fixed(date_parts.next()?, 2)?;
    let day = parse_fixed(date_parts.next()?, 2)?;
    if date_parts.next().is_some() || !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if civil_from_days(days) != (year, month, day) {
        return None;
    }
    if rest.is_empty() {
        return Some(days * MS_PER_DAY);
    }
    let rest = rest.strip_prefix('T').or_else(|| rest.strip_prefix(' '))?;
    let (time_part, offset_ms) = split_offset(rest)?;
    let mut pieces = time_part.split(':');
    let hour = parse_fixed(pieces.next()?, 2)?;
    let minute = parse_fixed(pieces.next()?, 2)?;
    let second_text = pieces.next().unwrap_or("0");
    if pieces.next().is_some() {
        return None;
    }
    let (second, fraction) = match second_text.split_once('.') {
        Some((second, fraction)) => (second, Some(fraction)),
        None => (second_text, None),
    };
    let second = parse_fixed(second, 2)?;
    let millisecond = match fraction {
        Some(fraction) => {
            if fraction.is_empty()
                || fraction.len() > 9
                || !fraction.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let mut text = fraction.to_owned();
            while text.len() < 3 {
                text.push('0');
            }
            parse_fixed(text.get(..3)?, 3)?
        }
        None => 0,
    };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(
        days * MS_PER_DAY + hour * 3_600_000 + minute * 60_000 + second * 1_000 + millisecond
            - offset_ms,
    )
}

fn parse_fixed(text: &str, digits: usize) -> Option<i64> {
    if text.len() != digits || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn split_offset(text: &str) -> Option<(&str, i64)> {
    if let Some(time) = text.strip_suffix('Z').or_else(|| text.strip_suffix('z')) {
        return Some((time, 0));
    }
    let (time, offset) = if let Some(index) = text.rfind('+') {
        (text.get(..index)?, text.get(index..)?)
    } else {
        let index = text.rfind('-')?;
        (text.get(..index)?, text.get(index..)?)
    };
    let sign = if offset.starts_with('-') { -1 } else { 1 };
    let digits = offset.get(1..)?;
    let (hours, minutes) = match digits.len() {
        2 => (parse_fixed(digits, 2)?, 0),
        4 => (
            parse_fixed(digits.get(..2)?, 2)?,
            parse_fixed(digits.get(2..)?, 2)?,
        ),
        5 if digits.contains(':') => {
            let (hours, minutes) = digits.split_once(':')?;
            (parse_fixed(hours, 2)?, parse_fixed(minutes, 2)?)
        }
        _ => return None,
    };
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some((time, sign * (hours * 3_600_000 + minutes * 60_000)))
}

/// `(end - start) / 86_400_000`, the `max_range_days` comparison of the range validator.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn range_days(start_epoch_ms: i64, end_epoch_ms: i64) -> f64 {
    (end_epoch_ms - start_epoch_ms) as f64 / MS_PER_DAY as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn epoch_round_trips_through_iso() {
        assert_eq!(iso_from_epoch_ms(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            iso_from_epoch_ms(1_767_225_600_000),
            "2026-01-01T00:00:00.000Z"
        );
        assert_eq!(
            iso_from_epoch_ms(1_767_225_599_999),
            "2025-12-31T23:59:59.999Z"
        );
        assert_eq!(date_only_from_epoch_ms(1_767_225_600_000), "2026-01-01");
        assert_eq!(iso_from_epoch_ms(-1), "1969-12-31T23:59:59.999Z");
        assert_eq!(iso_from_epoch_ms(-86_400_000), "1969-12-31T00:00:00.000Z");
    }

    #[test]
    fn civil_arithmetic_handles_leap_years_and_month_rollover() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2024, 2, 29), 19_782);
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(days_from_civil(2026, 1, 1)), (2026, 1, 1));
        assert_eq!(date_only(2026, 1, 0), "2025-12-31");
        assert_eq!(date_only(2026, 3, 0), "2026-02-28");
        assert_eq!(date_only(2024, 3, 0), "2024-02-29");
        assert_eq!(date_only(2026, 0, 1), "2025-12-01");
        assert_eq!(date_only(2026, 13, 1), "2027-01-01");
    }

    #[test]
    fn presets_match_resolve_input_preset_value() {
        // 2026-03-15T10:20:30.400Z
        let now = parse_iso_epoch_ms("2026-03-15T10:20:30.400Z").expect("fixture");
        assert_eq!(
            preset_value(Preset::Today, "daterange", now),
            json!({"start": "2026-03-15T00:00:00.000Z", "end": "2026-03-15T23:59:59.999Z"})
        );
        assert_eq!(
            preset_value(Preset::Today, "date", now),
            json!("2026-03-15")
        );
        assert_eq!(
            preset_value(Preset::Yesterday, "date", now),
            json!("2026-03-14")
        );
        assert_eq!(
            preset_value(Preset::Last7Days, "daterange", now),
            json!({"start": "2026-03-09T00:00:00.000Z", "end": "2026-03-15T23:59:59.999Z"})
        );
        assert_eq!(
            preset_value(Preset::Last30Days, "daterange", now),
            json!({"start": "2026-02-14T00:00:00.000Z", "end": "2026-03-15T23:59:59.999Z"})
        );
        assert_eq!(
            preset_value(Preset::CurrentMonth, "daterange", now),
            json!({"start": "2026-03-01T00:00:00.000Z", "end": "2026-03-15T23:59:59.999Z"})
        );
        assert_eq!(
            preset_value(Preset::PreviousMonth, "daterange", now),
            json!({"start": "2026-02-01T00:00:00.000Z", "end": "2026-02-28T23:59:59.999Z"})
        );
        let january = parse_iso_epoch_ms("2026-01-31T00:00:00.000Z").expect("fixture");
        assert_eq!(
            preset_value(Preset::PreviousMonth, "daterange", january),
            json!({"start": "2025-12-01T00:00:00.000Z", "end": "2025-12-31T23:59:59.999Z"})
        );
        assert_eq!(Preset::from_wire("LAST_7_DAYS"), Some(Preset::Last7Days));
        assert_eq!(Preset::from_wire("TOMORROW"), None);
    }

    #[test]
    fn iso_parsing_accepts_the_date_parse_forms_and_rejects_local_times() {
        assert_eq!(parse_iso_epoch_ms("1970-01-01"), Some(0));
        assert_eq!(
            parse_iso_epoch_ms("2026-01-01T00:00:00Z"),
            Some(1_767_225_600_000)
        );
        assert_eq!(
            parse_iso_epoch_ms("2026-01-01T02:00:00+02:00"),
            Some(1_767_225_600_000)
        );
        assert_eq!(
            parse_iso_epoch_ms("2026-01-01T00:00:00.500Z"),
            Some(1_767_225_600_500)
        );
        assert_eq!(parse_iso_epoch_ms("2026-01-01T00:00:00"), None);
        assert_eq!(parse_iso_epoch_ms("2026-02-30"), None);
        assert_eq!(parse_iso_epoch_ms("not-a-date"), None);
        assert_eq!(range_days(0, MS_PER_DAY), 1.0);
        assert!(
            range_days(
                parse_iso_epoch_ms("2026-01-01T00:00:00.000Z").unwrap(),
                parse_iso_epoch_ms("2026-01-31T23:59:59.999Z").unwrap()
            ) < 31.0
        );
    }
}
