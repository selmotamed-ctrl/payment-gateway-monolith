//! The business calendar behind the Fake Rails daily limits.
//!
//! TS: `engine/accounts/AccountLedgerService.ts::businessDate` formats `new Date()` in
//! `FAKE_RAILS_TIMEZONE` (default `Africa/Tripoli`) with `Intl.DateTimeFormat("en-CA")`, i.e.
//! `YYYY-MM-DD`. The Rust port supports the two zones the rest of the port uses: `Africa/Tripoli`
//! (DST-aware through `chrono-tz`) and `UTC`. Any other IANA zone is refused at configuration load
//! instead of being evaluated at a fixed offset (DEV-078).

#![forbid(unsafe_code)]

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Africa::Tripoli;

/// The accepted `FAKE_RAILS_TIMEZONE` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusinessZone {
    /// `Africa/Tripoli`, the default and the zone the operator-facing dates use.
    Tripoli,
    /// `UTC` (and its common aliases), kept for test and lab deployments.
    Utc,
}

impl BusinessZone {
    /// Parses the configured zone. `None` means "unsupported"; callers must refuse it rather than
    /// silently evaluating another zone at one fixed offset.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        if value.eq_ignore_ascii_case("Africa/Tripoli") {
            return Some(Self::Tripoli);
        }
        if ["UTC", "Etc/UTC", "Etc/GMT", "GMT", "Z"]
            .iter()
            .any(|alias| value.eq_ignore_ascii_case(alias))
        {
            return Some(Self::Utc);
        }
        None
    }

    /// The business date (`YYYY-MM-DD`) for the current instant.
    #[must_use]
    pub fn today(self) -> String {
        self.today_at(Utc::now())
    }

    /// The business date (`YYYY-MM-DD`) for an explicit instant. Exposed so the midnight rollover
    /// can be tested without waiting for the wall clock.
    #[must_use]
    pub fn today_at(self, instant: DateTime<Utc>) -> String {
        let date: NaiveDate = match self {
            Self::Tripoli => instant.with_timezone(&Tripoli).date_naive(),
            Self::Utc => instant.date_naive(),
        };
        date.format("%Y-%m-%d").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instant(value: &str) -> DateTime<Utc> {
        chrono::DateTime::parse_from_rfc3339(value)
            .expect("valid instant")
            .with_timezone(&Utc)
    }

    #[test]
    fn accepts_tripoli_and_the_utc_aliases() {
        assert_eq!(
            BusinessZone::parse(" Africa/Tripoli "),
            Some(BusinessZone::Tripoli)
        );
        assert_eq!(
            BusinessZone::parse("africa/tripoli"),
            Some(BusinessZone::Tripoli)
        );
        assert_eq!(BusinessZone::parse("UTC"), Some(BusinessZone::Utc));
        assert_eq!(BusinessZone::parse("Etc/UTC"), Some(BusinessZone::Utc));
        assert_eq!(BusinessZone::parse("GMT"), Some(BusinessZone::Utc));
        assert_eq!(BusinessZone::parse("Europe/London"), None);
        assert_eq!(BusinessZone::parse(""), None);
    }

    #[test]
    fn tripoli_rolls_at_2200_utc_and_utc_at_midnight() {
        // 2026-11-30T21:59:59Z is 2026-11-30 23:59:59 in Tripoli (UTC+2, no DST since 2013);
        // one second later the business date is 1 December.
        assert_eq!(
            BusinessZone::Tripoli.today_at(instant("2026-11-30T21:59:59Z")),
            "2026-11-30"
        );
        assert_eq!(
            BusinessZone::Tripoli.today_at(instant("2026-11-30T22:00:00Z")),
            "2026-12-01"
        );
        assert_eq!(
            BusinessZone::Utc.today_at(instant("2026-11-30T23:59:59Z")),
            "2026-11-30"
        );
        assert_eq!(
            BusinessZone::Utc.today_at(instant("2026-12-01T00:00:00Z")),
            "2026-12-01"
        );
    }

    #[test]
    fn tripoli_uses_its_historical_offset_changes() {
        // Between 2012-11-10 and 2013-10-25 Libya was UTC+1 outside DST, so this instant was
        // 2013-01-31 23:30 local; the old fixed UTC+2 would have said 2013-02-01.
        assert_eq!(
            BusinessZone::Tripoli.today_at(instant("2013-01-31T22:30:00Z")),
            "2013-01-31"
        );
        // Summer 2013 applied one hour of DST on top of UTC+1 (UTC+2): 2013-08-01 00:30 local.
        assert_eq!(
            BusinessZone::Tripoli.today_at(instant("2013-07-31T22:30:00Z")),
            "2013-08-01"
        );
        // The October 2013 transition restored permanent UTC+2.
        assert_eq!(
            BusinessZone::Tripoli.today_at(instant("2013-12-31T21:30:00Z")),
            "2013-12-31"
        );
    }
}
