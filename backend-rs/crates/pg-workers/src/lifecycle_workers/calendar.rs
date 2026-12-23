//! Business time in the Libyan week (`core-back/engine/workers/deadlines/businessTime.ts`).
//!
//! Sunday to Thursday are business days, Friday and Saturday are the weekend, and the
//! `calendar.holidays` platform setting removes further days. Every day boundary is a local wall
//! clock time in `Africa/Tripoli` (UTC+2, no daylight saving), resolved through
//! [`crate::cron`] so this module and the cron evaluator agree on the offset.
//!
//! The TS module formats instants with `Intl.DateTimeFormat` in the configured zone. This port
//! resolves any valid IANA zone through `chrono-tz` (DST and historical transitions included) and
//! refuses an invalid zone, so it matches the TS business calendar (historical compatibility note).

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, Duration as ChronoDuration, NaiveDate, NaiveTime, Utc};

use crate::cron::{local_clock, time_zone_offset_minutes, CronError, DEFAULT_TIME_ZONE};

/// `LIBYAN_BUSINESS_WEEKDAYS` (`businessTime.ts:10`): JavaScript weekday numbers, 0 = Sunday.
pub const LIBYAN_BUSINESS_WEEKDAYS: [u32; 5] = [0, 1, 2, 3, 4];

/// The guard of `businessHoursBetween` (4000 segments, `businessTime.ts:69`).
pub const BUSINESS_HOURS_MAX_SEGMENTS: u32 = 4_000;

/// The guard of `minusBusinessDays` (400 days, `periods.ts:145`).
pub const MINUS_BUSINESS_DAYS_MAX_STEPS: u32 = 400;

/// A business calendar (`BusinessCalendar`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessCalendar {
    /// `Africa/Tripoli` (default) or `UTC`.
    pub time_zone: String,
    /// `YYYY-MM-DD` local dates that are not business days.
    pub holidays: BTreeSet<NaiveDate>,
    /// JavaScript weekday numbers that are business days.
    pub business_weekdays: Vec<u32>,
    /// Weekend dates an operator explicitly declared working days (`business_calendar`
    /// `WorkdayOverride`); they win over the weekday mask.
    pub workday_overrides: BTreeSet<NaiveDate>,
}

impl Default for BusinessCalendar {
    fn default() -> Self {
        Self {
            time_zone: DEFAULT_TIME_ZONE.to_owned(),
            holidays: BTreeSet::new(),
            business_weekdays: LIBYAN_BUSINESS_WEEKDAYS.to_vec(),
            workday_overrides: BTreeSet::new(),
        }
    }
}

impl BusinessCalendar {
    #[must_use]
    pub fn with_time_zone(mut self, time_zone: impl Into<String>) -> Self {
        self.time_zone = time_zone.into();
        self
    }

    #[must_use]
    pub fn with_holidays(mut self, holidays: BTreeSet<NaiveDate>) -> Self {
        self.holidays = holidays;
        self
    }

    #[must_use]
    pub fn with_workday_overrides(mut self, dates: BTreeSet<NaiveDate>) -> Self {
        self.workday_overrides = dates;
        self
    }

    /// Rejects an invalid IANA zone.
    pub fn validate(&self) -> Result<(), CronError> {
        time_zone_offset_minutes(&self.time_zone).map(|_| ())
    }

    /// `isBusinessDay`: a business weekday that is not a holiday.
    #[must_use]
    pub fn is_business_day(&self, date: NaiveDate, weekday: u32) -> bool {
        if self.workday_overrides.contains(&date) {
            return true;
        }
        self.business_weekdays.contains(&weekday) && !self.holidays.contains(&date)
    }
}

/// `parseHolidays`: a raw `YYYY-MM-DD` array or `{ holidays: [...] }`; malformed dates are ignored.
#[must_use]
pub fn parse_holidays(value: Option<&serde_json::Value>) -> BTreeSet<NaiveDate> {
    let source = match value {
        Some(serde_json::Value::Array(items)) => items.clone(),
        Some(serde_json::Value::Object(object)) => match object.get("holidays") {
            Some(serde_json::Value::Array(items)) => items.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let mut holidays = BTreeSet::new();
    for entry in source {
        if let serde_json::Value::String(text) = entry {
            if let Ok(date) = NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d") {
                holidays.insert(date);
            }
        }
    }
    holidays
}

/// The local midnight of `date` as a UTC instant.
pub fn start_of_local_day(date: NaiveDate, time_zone: &str) -> Result<DateTime<Utc>, CronError> {
    let offset = time_zone_offset_minutes(time_zone)?;
    let midnight = DateTime::<Utc>::from_naive_utc_and_offset(
        chrono::NaiveDateTime::new(date, NaiveTime::MIN),
        Utc,
    );
    Ok(midnight - ChronoDuration::minutes(i64::from(offset)))
}

/// `localDate`: the local calendar day of an instant.
pub fn local_date(instant: DateTime<Utc>, time_zone: &str) -> Result<NaiveDate, CronError> {
    Ok(local_clock(instant, time_zone)?.date)
}

/// `businessHoursBetween`: hours of the interval that fall on business days.
///
/// Walks the local days, so a request opened on Thursday evening and still open on Sunday morning
/// has run for the hours of Thursday evening plus Sunday morning only. A weekend or a holiday
/// contributes nothing.
pub fn business_hours_between(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    calendar: &BusinessCalendar,
) -> Result<f64, CronError> {
    if end <= start {
        return Ok(0.0);
    }
    // Validate the zone once; the segment arithmetic below works on local wall-clock minutes.
    time_zone_offset_minutes(&calendar.time_zone)?;
    let end_ms = end.timestamp_millis();
    let mut cursor_ms = start.timestamp_millis();
    let mut total_ms: i128 = 0;
    for _ in 0..BUSINESS_HOURS_MAX_SEGMENTS {
        if cursor_ms >= end_ms {
            break;
        }
        let cursor = DateTime::<Utc>::from_timestamp_millis(cursor_ms).ok_or_else(|| {
            CronError::InvalidField {
                field: "instant",
                value: cursor_ms.to_string(),
            }
        })?;
        let local = local_clock(cursor, &calendar.time_zone)?;
        let since_midnight_ms = i64::from(local.minutes) * 60_000
            + i64::from(local.seconds) * 1_000
            + cursor_ms.rem_euclid(1_000);
        let next_midnight_ms = cursor_ms - since_midnight_ms + 86_400_000;
        let segment_end_ms = next_midnight_ms.min(end_ms);
        if calendar.is_business_day(local.date, local.weekday) {
            total_ms += i128::from(segment_end_ms - cursor_ms);
        }
        cursor_ms = segment_end_ms;
    }
    // Milliseconds to hours; the caller only compares thresholds and rounds to two decimals.
    Ok(total_ms as f64 / 3_600_000.0)
}

/// `minusBusinessDays`: the start of the local day `days` business days before `instant`.
pub fn minus_business_days(
    instant: DateTime<Utc>,
    days: u32,
    calendar: &BusinessCalendar,
) -> Result<DateTime<Utc>, CronError> {
    let mut date = local_date(instant, &calendar.time_zone)?;
    let mut remaining = days;
    for _ in 0..MINUS_BUSINESS_DAYS_MAX_STEPS {
        if remaining == 0 {
            break;
        }
        date = date.pred_opt().ok_or_else(|| CronError::InvalidField {
            field: "date",
            value: "underflow".to_owned(),
        })?;
        let weekday = date.weekday().num_days_from_sunday();
        if calendar.is_business_day(date, weekday) {
            remaining -= 1;
        }
    }
    start_of_local_day(date, &calendar.time_zone)
}

/// `localClock` exposed for the workers (the date as `YYYY-MM-DD`).
#[must_use]
pub fn local_date_text(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// The `businessHours` figure the TS writes into a stage detail (`Number(hours.toFixed(2))`).
#[must_use]
pub fn round_two(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn utc(value: &str) -> DateTime<Utc> {
        chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S")
            .expect("timestamp")
            .and_utc()
    }

    fn date(value: &str) -> NaiveDate {
        NaiveDate::parse_from_str(value, "%Y-%m-%d").expect("date")
    }

    #[test]
    fn weekends_and_holidays_are_not_business_days() {
        let calendar = BusinessCalendar::default();
        // 2026-11-28 is a Saturday, 2026-11-29 a Sunday, 2026-11-30 a Monday.
        assert!(!calendar.is_business_day(date("2026-11-28"), 6));
        assert!(calendar.is_business_day(date("2026-11-29"), 0));
        assert!(calendar.is_business_day(date("2026-11-30"), 1));
        let holiday =
            BusinessCalendar::default().with_holidays(BTreeSet::from([date("2026-11-30")]));
        assert!(!holiday.is_business_day(date("2026-11-30"), 1));
    }

    #[test]
    fn business_hours_skip_the_weekend() {
        let calendar = BusinessCalendar::default();
        // Thursday 2026-11-26 20:00 UTC = 22:00 Tripoli, to Sunday 2026-11-29 08:00 UTC = 10:00.
        // Thursday: 2 h, Friday/Saturday: 0, Sunday: 10 h.
        let hours = business_hours_between(
            utc("2026-11-26T20:00:00"),
            utc("2026-11-29T08:00:00"),
            &calendar,
        )
        .expect("hours");
        assert!((hours - 12.0).abs() < 1e-9, "{hours}");
    }

    #[test]
    fn business_hours_are_zero_for_an_empty_or_reversed_interval() {
        let calendar = BusinessCalendar::default();
        assert_eq!(
            business_hours_between(
                utc("2026-11-30T08:00:00"),
                utc("2026-11-30T08:00:00"),
                &calendar
            )
            .expect("hours"),
            0.0
        );
        assert_eq!(
            business_hours_between(
                utc("2026-11-30T09:00:00"),
                utc("2026-11-30T08:00:00"),
                &calendar
            )
            .expect("hours"),
            0.0
        );
    }

    #[test]
    fn a_holiday_contributes_nothing() {
        let calendar =
            BusinessCalendar::default().with_holidays(BTreeSet::from([date("2026-11-30")]));
        let hours = business_hours_between(
            utc("2026-11-30T07:00:00"),
            utc("2026-11-30T15:00:00"),
            &calendar,
        )
        .expect("hours");
        assert_eq!(hours, 0.0);
    }

    #[test]
    fn minus_business_days_walks_back_over_the_weekend() {
        let calendar = BusinessCalendar::default();
        // Monday 2026-11-30 minus 3 business days is Wednesday 2026-11-25.
        let start = start_of_local_day(date("2026-11-30"), DEFAULT_TIME_ZONE).expect("start");
        let moved = minus_business_days(utc("2026-11-30T09:00:00"), 3, &calendar).expect("minus");
        assert!(moved < start);
        let expected = start_of_local_day(date("2026-11-25"), DEFAULT_TIME_ZONE).expect("expected");
        assert_eq!(moved, expected);
        assert_eq!(
            minus_business_days(utc("2026-11-30T09:00:00"), 0, &calendar).expect("zero"),
            start
        );
    }

    #[test]
    fn holidays_are_parsed_from_both_shapes() {
        let raw = serde_json::json!(["2026-12-24", "2026-13-01", "not-a-date"]);
        let parsed = parse_holidays(Some(&raw));
        assert_eq!(parsed.len(), 1);
        assert!(parsed.contains(&date("2026-12-24")));
        let wrapped = serde_json::json!({ "holidays": ["2026-12-25"] });
        assert!(parse_holidays(Some(&wrapped)).contains(&date("2026-12-25")));
        assert!(parse_holidays(None).is_empty());
        assert!(parse_holidays(Some(&serde_json::json!(42))).is_empty());
    }

    #[test]
    fn an_invalid_zone_is_refused_and_any_iana_zone_is_accepted() {
        let paris = BusinessCalendar::default().with_time_zone("Europe/Paris");
        assert!(paris.validate().is_ok());
        assert!(business_hours_between(
            utc("2026-11-30T08:00:00"),
            utc("2026-11-30T09:00:00"),
            &paris
        )
        .is_ok());
        let invalid = BusinessCalendar::default().with_time_zone("Not/AZone");
        assert!(invalid.validate().is_err());
        assert!(business_hours_between(
            utc("2026-11-30T08:00:00"),
            utc("2026-11-30T09:00:00"),
            &invalid
        )
        .is_err());
    }

    #[test]
    fn rounding_matches_tofixed_two() {
        assert_eq!(round_two(12.345), 12.35);
        assert_eq!(round_two(0.0), 0.0);
        assert!((round_two(23.999) - 24.0).abs() < 1e-9);
        assert_eq!(local_date_text(date("2026-11-30")), "2026-11-30");
        assert_eq!(
            Utc.timestamp_opt(0, 0).single().map(|d| d.timestamp()),
            Some(0)
        );
    }
}
