//! The chronological clock of the simulation.
//!
//! Port of `core-back/prisma/syntheticSeeder/timelineClock.ts`. Every "local" hour is an
//! `Africa/Tripoli` wall-clock hour. Libya has used UTC+2 all year (no DST) since 2013, so a local
//! instant is stored as `local - 2h` UTC. Libya has not changed that since; if it ever does this
//! module is the single place to update.
//!
//! The model covers the multi-year adoption curve, the Friday prayer dip, Ramadan / pre-Eid /
//! salary-day spikes and the Eid holiday trough. Ramadan and Eid tables are the Libyan
//! moon-sighting approximations used by the TypeScript seeder (2021-2028).

use chrono::{Datelike, Duration, Months, NaiveDate, NaiveDateTime, Timelike};

use crate::synthetic_seed::prng::Prng;

/// Libya is UTC+2 all year (`timelineClock.ts:16`).
pub const TRIPOLI_UTC_OFFSET_HOURS: i64 = 2;
const OFFSET_MINUTES: i64 = TRIPOLI_UTC_OFFSET_HOURS * 60;

/// The simulation span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeline {
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub months: u32,
}

/// Builds `start = now - round(years*12) months at 08:00 Tripoli`, `end = now`.
pub fn build_timeline(now: NaiveDateTime, years_span: f64) -> Timeline {
    let months = ((years_span * 12.0).round() as i64).clamp(1, 1_000) as u32;
    let shifted = now.checked_sub_months(Months::new(months)).unwrap_or(now);
    let start = shifted
        .date()
        .and_hms_opt(8 - TRIPOLI_UTC_OFFSET_HOURS as u32, 0, 0)
        .unwrap_or(shifted);
    Timeline {
        start,
        end: now,
        months,
    }
}

/// The Tripoli calendar day of a UTC instant.
#[must_use]
pub fn tripoli_day(instant: NaiveDateTime) -> NaiveDate {
    (instant + Duration::minutes(OFFSET_MINUTES)).date()
}

/// The Tripoli wall-clock hour (0-23) of a UTC instant.
#[must_use]
pub fn tripoli_hour(instant: NaiveDateTime) -> u32 {
    (instant + Duration::minutes(OFFSET_MINUTES)).hour()
}

/// Converts a Tripoli calendar day + wall-clock time into the UTC instant.
#[must_use]
pub fn tripoli_date_time(
    day: NaiveDate,
    hour: u32,
    minute: u32,
    second: u32,
) -> Option<NaiveDateTime> {
    let local = day.and_hms_opt(hour, minute, second)?;
    local.checked_sub_signed(Duration::minutes(OFFSET_MINUTES))
}

/// Legacy alias (`dateAt`).
#[must_use]
pub fn date_at(day: NaiveDate, hour: u32, minute: u32, second: u32) -> Option<NaiveDateTime> {
    tripoli_date_time(day, hour, minute, second)
}

fn ymd(date: NaiveDate) -> i64 {
    i64::from(date.year()) * 10_000 + i64::from(date.month()) * 100 + i64::from(date.day())
}

/// Ramadan (first day, last day) per Gregorian year.
const RAMADAN: [(i32, i64, i64); 8] = [
    (2021, 20_210_413, 20_210_512),
    (2022, 20_220_402, 20_220_501),
    (2023, 20_230_323, 20_230_420),
    (2024, 20_240_311, 20_240_409),
    (2025, 20_250_301, 20_250_329),
    (2026, 20_260_218, 20_260_319),
    (2027, 20_270_208, 20_270_309),
    (2028, 20_280_128, 20_280_225),
];

/// Eid al-Fitr and Eid al-Adha (first day) per year.
const EIDS: [(i32, i64, i64); 8] = [
    (2021, 20_210_513, 20_210_720),
    (2022, 20_220_502, 20_220_709),
    (2023, 20_230_421, 20_230_628),
    (2024, 20_240_410, 20_240_616),
    (2025, 20_250_330, 20_250_606),
    (2026, 20_260_320, 20_260_527),
    (2027, 20_270_310, 20_270_516),
    (2028, 20_280_226, 20_280_505),
];

fn ramadan_window(year: i32) -> Option<(i64, i64)> {
    RAMADAN
        .iter()
        .find(|(candidate, _, _)| *candidate == year)
        .map(|(_, from, to)| (*from, *to))
}

fn eid_window(year: i32) -> Option<(i64, i64)> {
    EIDS.iter()
        .find(|(candidate, _, _)| *candidate == year)
        .map(|(_, fitr, adha)| (*fitr, *adha))
}

fn day_number_from_ymd(value: i64) -> Option<i64> {
    let year = i32::try_from(value / 10_000).ok()?;
    let month = u32::try_from((value % 10_000) / 100).ok()?;
    let day = u32::try_from(value % 100).ok()?;
    NaiveDate::from_ymd_opt(year, month, day).map(|date| i64::from(date.num_days_from_ce()))
}

/// `isRamadan(day)` on a Tripoli day key.
#[must_use]
pub fn is_ramadan(day: NaiveDate) -> bool {
    let Some((from, to)) = ramadan_window(day.year()) else {
        return false;
    };
    let value = ymd(day);
    value >= from && value <= to
}

/// The ten days before Eid al-Adha (`isPreEidAdha`).
#[must_use]
pub fn is_pre_eid_adha(day: NaiveDate) -> bool {
    let Some((_, adha)) = eid_window(day.year()) else {
        return false;
    };
    let Some(adha_day) = day_number_from_ymd(adha) else {
        return false;
    };
    let delta = adha_day - i64::from(day.num_days_from_ce());
    (1..=10).contains(&delta)
}

/// The first three Eid days (`isEidHoliday`).
#[must_use]
pub fn is_eid_holiday(day: NaiveDate) -> bool {
    let Some((fitr, adha)) = eid_window(day.year()) else {
        return false;
    };
    let today = i64::from(day.num_days_from_ce());
    [fitr, adha].into_iter().any(|eid| {
        day_number_from_ymd(eid).is_some_and(|eid_day| {
            let delta = today - eid_day;
            (0..=2).contains(&delta)
        })
    })
}

/// 1.0 at launch, growing to 8x by the end of the simulation (`adoptionMultiplier`).
#[must_use]
pub fn adoption_multiplier(month_index: i64, months: u32) -> f64 {
    let progress = (month_index as f64 / (months.max(1) as f64 - 1.0).max(1.0)).clamp(0.0, 1.0);
    1.0 + 7.0 * progress * progress
}

/// The per-day volume multiplier of a Tripoli calendar day (`dayVolumeMultiplier`).
#[must_use]
pub fn day_volume_multiplier(date: NaiveDateTime, month_index: i64, months: u32) -> f64 {
    let day = tripoli_day(date);
    let weekday = day.weekday().num_days_from_sunday(); // 0 Sunday, 5 Friday, 6 Saturday
    let mut multiplier = adoption_multiplier(month_index, months);
    if weekday == 5 {
        multiplier *= 0.72;
    }
    if weekday == 6 {
        multiplier *= 1.05;
    }
    let dom = day.day();
    if !(4..=24).contains(&dom) {
        multiplier *= 1.35;
    }
    if is_eid_holiday(day) {
        multiplier *= 0.55;
    } else if is_ramadan(day) {
        multiplier *= 1.8;
    } else if is_pre_eid_adha(day) {
        multiplier *= 1.5;
    }
    multiplier
}

/// The Tripoli local hour of a generated event (`businessHour`).
#[must_use]
pub fn business_hour(rng: &mut Prng, day: Option<NaiveDate>) -> u32 {
    let ramadan = day.is_some_and(is_ramadan);
    let friday = day.is_some_and(|value| value.weekday().num_days_from_sunday() == 5);
    let roll = rng.next();
    let mut hour: i64 = if ramadan {
        if roll < 0.05 {
            rng.int(2, 9)
        } else if roll < 0.25 {
            rng.int(10, 15)
        } else if roll < 0.35 {
            rng.int(16, 18)
        } else if roll < 0.85 {
            rng.int(19, 23)
        } else {
            rng.int(0, 1)
        }
    } else if roll < 0.04 {
        rng.int(0, 7)
    } else if roll < 0.2 {
        rng.int(8, 11)
    } else if roll < 0.55 {
        rng.int(12, 16)
    } else if roll < 0.93 {
        rng.int(17, 21)
    } else {
        rng.int(22, 23)
    };
    if friday && (11..=14).contains(&hour) && rng.chance(80.0) {
        hour = rng.int(15, 21);
    }
    hour.clamp(0, 23) as u32
}

/// A Tripoli calendar day with its volume multiplier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayBucket {
    pub date: NaiveDate,
    pub month_index: i64,
    pub multiplier: f64,
}

/// Every Tripoli day of the simulation (`iterateDays`).
#[must_use]
pub fn iterate_days(timeline: &Timeline) -> Vec<DayBucket> {
    let mut days = Vec::new();
    let mut cursor = tripoli_day(timeline.start);
    let last = tripoli_day(timeline.end);
    let mut month_index = 0_i64;
    let mut last_month = cursor.month();
    while cursor <= last {
        if cursor.month() != last_month {
            month_index += 1;
            last_month = cursor.month();
        }
        let mid = cursor
            .and_hms_opt(12, 0, 0)
            .and_then(|value| value.checked_sub_signed(Duration::minutes(OFFSET_MINUTES)))
            .unwrap_or(timeline.start);
        days.push(DayBucket {
            date: cursor,
            month_index,
            multiplier: day_volume_multiplier(mid, month_index, timeline.months),
        });
        let Some(next) = cursor.succ_opt() else {
            break;
        };
        cursor = next;
    }
    days
}

/// Never later than the simulation clock (`clampToEnd`).
#[must_use]
pub fn clamp_to_end(timeline: &Timeline, value: NaiveDateTime) -> NaiveDateTime {
    if value > timeline.end {
        timeline.end
    } else {
        value
    }
}

/// Milliseconds since the Unix epoch, like `Date#getTime()`.
#[must_use]
pub fn epoch_millis(value: NaiveDateTime) -> i64 {
    value.and_utc().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("valid date")
    }

    #[test]
    fn timeline_starts_at_0800_tripoli() {
        let timeline = build_timeline(now(), 0.5);
        assert_eq!(timeline.months, 6);
        assert_eq!(tripoli_hour(timeline.start), 8);
        assert_eq!(timeline.end, now());
    }

    #[test]
    fn tripoli_round_trip() {
        let day = NaiveDate::from_ymd_opt(2026, 11, 28).expect("date");
        let instant = tripoli_date_time(day, 12, 30, 0).expect("instant");
        assert_eq!(tripoli_hour(instant), 12);
        assert_eq!(tripoli_day(instant), day);
    }

    #[test]
    fn ramadan_and_eid_tables() {
        assert!(is_ramadan(
            NaiveDate::from_ymd_opt(2026, 3, 1).expect("date")
        ));
        assert!(!is_ramadan(
            NaiveDate::from_ymd_opt(2026, 5, 1).expect("date")
        ));
        assert!(is_eid_holiday(
            NaiveDate::from_ymd_opt(2026, 3, 20).expect("date")
        ));
        assert!(is_pre_eid_adha(
            NaiveDate::from_ymd_opt(2026, 5, 20).expect("date")
        ));
        assert!(!is_pre_eid_adha(
            NaiveDate::from_ymd_opt(2026, 6, 20).expect("date")
        ));
    }

    #[test]
    fn salary_window_multiplies_volume() {
        let mid_month = NaiveDate::from_ymd_opt(2026, 11, 15)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        // 2026-11-26 is a Thursday; 27 November is a Friday (the prayer dip would mask the
        // salary-window increase).
        let salary_day = NaiveDate::from_ymd_opt(2026, 11, 26)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        assert!(day_volume_multiplier(salary_day, 0, 12) > day_volume_multiplier(mid_month, 0, 12));
    }

    #[test]
    fn iterate_days_covers_the_span_and_advances_months() {
        let timeline = build_timeline(now(), 0.25);
        let days = iterate_days(&timeline);
        assert!(days.len() >= 80);
        assert!(days.first().expect("first").month_index == 0);
        assert!(days.last().expect("last").month_index >= 1);
    }

    #[test]
    fn business_hours_stay_in_range() {
        let mut rng = Prng::new("hours");
        let day = NaiveDate::from_ymd_opt(2026, 3, 10).expect("date");
        for _ in 0..500 {
            assert!(business_hour(&mut rng, Some(day)) <= 23);
        }
    }
}
