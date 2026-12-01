//! Policy-as-data models (`E-F04`) and regionalisation profiles / business-hours calendar
//! (`E-F05`).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetryPolicy {
    pub name: String,
    pub delays_ms: Vec<i32>,
    pub jitter_pct: i16,
    pub max_attempts: i32,
    pub version: i32,
}

impl RetryPolicy {
    #[must_use]
    pub fn delay_for_attempt(&self, attempt_index: usize) -> Option<u64> {
        if attempt_index >= usize::try_from(self.max_attempts.max(0)).unwrap_or(0) {
            return None;
        }
        let raw = self
            .delays_ms
            .get(attempt_index)
            .or_else(|| self.delays_ms.last())
            .copied()
            .unwrap_or(0)
            .max(0) as u64;
        Some(raw)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlaPolicy {
    pub domain: String,
    pub severity_or_priority: String,
    pub hours: i32,
    pub business_hours: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JurisdictionProfile {
    pub code: String,
    pub timezone: String,
    /// ISO / PG weekday indices (`0 = Sun .. 6 = Sat`; Libya Sun–Thu is `[0,1,2,3,4]`).
    pub business_weekdays: Vec<i16>,
    pub base_currency: String,
    pub regulator_code: String,
    pub active: bool,
}

impl JurisdictionProfile {
    /// Default seeded Libya profile (`LY`, `Africa/Tripoli`, Sun–Thu, `LYD`, `CBL`).
    #[must_use]
    pub fn libya_default() -> Self {
        Self {
            code: "LY".to_owned(),
            timezone: "Africa/Tripoli".to_owned(),
            business_weekdays: vec![0, 1, 2, 3, 4],
            base_currency: "LYD".to_owned(),
            regulator_code: "CBL".to_owned(),
            active: true,
        }
    }

    #[must_use]
    pub fn is_weekday_working(&self, weekday: Weekday) -> bool {
        let idx = match weekday {
            Weekday::Sun => 0,
            Weekday::Mon => 1,
            Weekday::Tue => 2,
            Weekday::Wed => 3,
            Weekday::Thu => 4,
            Weekday::Fri => 5,
            Weekday::Sat => 6,
        };
        self.business_weekdays.contains(&idx)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CalendarDayKind {
    Holiday,
    HalfDay,
    WorkdayOverride,
}

/// Jurisdiction calendar evaluating working days across `business_calendar` overrides (`E-F05`).
#[derive(Debug, Clone)]
pub struct BusinessCalendar {
    profile: JurisdictionProfile,
    overrides: BTreeMap<NaiveDate, CalendarDayKind>,
}

impl BusinessCalendar {
    #[must_use]
    pub fn new(
        profile: JurisdictionProfile,
        overrides: BTreeMap<NaiveDate, CalendarDayKind>,
    ) -> Self {
        Self { profile, overrides }
    }

    #[must_use]
    pub fn is_business_day(&self, date: NaiveDate) -> bool {
        match self.overrides.get(&date) {
            Some(CalendarDayKind::Holiday) => false,
            Some(CalendarDayKind::HalfDay | CalendarDayKind::WorkdayOverride) => true,
            None => self.profile.is_weekday_working(date.weekday()),
        }
    }

    /// Compute SLA deadline stepping forward by `business_days` working days (`E-F04` + `E-F05`).
    #[must_use]
    pub fn add_business_days(&self, start: NaiveDate, mut days: u32) -> NaiveDate {
        let mut cursor = start;
        while days > 0 {
            cursor += Duration::days(1);
            if self.is_business_day(cursor) {
                days -= 1;
            }
        }
        cursor
    }

    /// Compute deadline timestamp cleanly.
    #[must_use]
    pub fn sla_deadline_utc(
        &self,
        start_date: NaiveDate,
        business_days: u32,
    ) -> chrono::DateTime<Utc> {
        let target = self.add_business_days(start_date, business_days);
        let dt = target.and_time(NaiveTime::from_hms_opt(17, 0, 0).unwrap_or_default());
        Utc.from_utc_datetime(&dt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libya_calendar_skips_fri_sat_and_honours_holiday_overrides() {
        // 2026-12-03 is Thursday; +1 business day skips Fri/Sat -> Sunday 2026-12-06.
        let thu = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let sun = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        let mut overrides = BTreeMap::new();
        overrides.insert(sun, CalendarDayKind::Holiday);
        let cal = BusinessCalendar::new(JurisdictionProfile::libya_default(), overrides);
        assert_eq!(
            cal.add_business_days(thu, 1),
            NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()
        );
    }
}
