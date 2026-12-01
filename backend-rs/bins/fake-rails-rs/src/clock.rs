//! The business calendar behind the Fake Rails daily limits.
//!
//! TS: `engine/accounts/AccountLedgerService.ts::businessDate` formats `new Date()` in
//! `FAKE_RAILS_TIMEZONE` (default `Africa/Tripoli`) with `Intl.DateTimeFormat("en-CA")`, i.e.
//! `YYYY-MM-DD`. `Intl` accepts any valid IANA zone (and applies its DST rules); the port does the
//! same through `chrono-tz`, so only an invalid zone is refused at configuration load. There is no
//! fixed-offset fallback: a zone is always evaluated with its historical transitions.

#![forbid(unsafe_code)]

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::{Tz, TZ_VARIANTS};

/// The configured business calendar (`FAKE_RAILS_TIMEZONE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusinessZone {
    zone: Tz,
}

impl BusinessZone {
    /// `Africa/Tripoli`, the TS default.
    pub const TRIPOLI: Self = Self {
        zone: Tz::Africa__Tripoli,
    };
    /// `UTC`, kept as a convenient constant for tests and lab deployments.
    pub const UTC: Self = Self { zone: Tz::UTC };

    /// Creates a zone from a `chrono-tz` value.
    #[must_use]
    pub const fn new(zone: Tz) -> Self {
        Self { zone }
    }

    /// Parses the configured zone. Every valid IANA name is accepted, including the aliases in the
    /// tz database, and matching is case-insensitive like `Intl.DateTimeFormat` (ICU canonicalises
    /// the name). `None` means "invalid zone"; callers must refuse it rather than silently
    /// evaluating another zone.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        if value.is_empty() {
            return None;
        }
        if let Ok(zone) = value.parse::<Tz>() {
            return Some(Self { zone });
        }
        TZ_VARIANTS
            .iter()
            .copied()
            .find(|zone| zone.name().eq_ignore_ascii_case(value))
            .map(|zone| Self { zone })
    }

    /// The underlying `chrono-tz` zone.
    #[must_use]
    pub const fn tz(self) -> Tz {
        self.zone
    }

    /// The canonical IANA name of the zone.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.zone.name()
    }

    /// The business date (`YYYY-MM-DD`) for the current instant.
    #[must_use]
    pub fn today(self) -> String {
        self.today_at(Utc::now())
    }

    /// The business date (`YYYY-MM-DD`) for an explicit instant. Exposed so the midnight rollover
    /// and DST boundaries can be tested without waiting for the wall clock.
    #[must_use]
    pub fn today_at(self, instant: DateTime<Utc>) -> String {
        let date: NaiveDate = instant.with_timezone(&self.zone).date_naive();
        date.format("%Y-%m-%d").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Offset;

    fn instant(value: &str) -> DateTime<Utc> {
        chrono::DateTime::parse_from_rfc3339(value)
            .expect("valid instant")
            .with_timezone(&Utc)
    }

    #[test]
    fn accepts_any_valid_iana_zone_and_rejects_only_invalid_ones() {
        assert_eq!(
            BusinessZone::parse(" Africa/Tripoli "),
            Some(BusinessZone::TRIPOLI)
        );
        assert_eq!(
            BusinessZone::parse("africa/tripoli"),
            Some(BusinessZone::TRIPOLI)
        );
        assert_eq!(BusinessZone::parse("UTC"), Some(BusinessZone::UTC));
        assert_eq!(
            BusinessZone::parse("Etc/UTC").map(BusinessZone::name),
            Some("Etc/UTC")
        );
        assert_eq!(
            BusinessZone::parse("GMT").map(BusinessZone::name),
            Some("GMT")
        );
        assert_eq!(
            BusinessZone::parse("Europe/London").map(BusinessZone::name),
            Some("Europe/London")
        );
        assert_eq!(
            BusinessZone::parse("europe/london").map(BusinessZone::name),
            Some("Europe/London")
        );
        assert_eq!(
            BusinessZone::parse("America/New_York").map(BusinessZone::name),
            Some("America/New_York")
        );
        assert_eq!(
            BusinessZone::parse("Asia/Riyadh").map(BusinessZone::name),
            Some("Asia/Riyadh")
        );
        assert_eq!(BusinessZone::parse("Europe/Atlantis"), None);
        assert_eq!(BusinessZone::parse("+02:00"), None);
        assert_eq!(BusinessZone::parse(""), None);
    }

    #[test]
    fn tripoli_rolls_at_2200_utc_and_utc_at_midnight() {
        // 2026-11-30T21:59:59Z is 2026-11-30 23:59:59 in Tripoli (UTC+2, no DST since 2013);
        // one second later the business date is 1 December.
        assert_eq!(
            BusinessZone::TRIPOLI.today_at(instant("2026-11-30T21:59:59Z")),
            "2026-11-30"
        );
        assert_eq!(
            BusinessZone::TRIPOLI.today_at(instant("2026-11-30T22:00:00Z")),
            "2026-12-01"
        );
        assert_eq!(
            BusinessZone::UTC.today_at(instant("2026-11-30T23:59:59Z")),
            "2026-11-30"
        );
        assert_eq!(
            BusinessZone::UTC.today_at(instant("2026-12-01T00:00:00Z")),
            "2026-12-01"
        );
    }

    #[test]
    fn tripoli_uses_its_historical_offset_changes() {
        // Between 2012-11-10 and 2013-10-25 Libya was UTC+1 outside DST, so this instant was
        // 2013-01-31 23:30 local; the old fixed UTC+2 would have said 2013-02-01.
        assert_eq!(
            BusinessZone::TRIPOLI.today_at(instant("2013-01-31T22:30:00Z")),
            "2013-01-31"
        );
        // Summer 2013 applied one hour of DST on top of UTC+1 (UTC+2): 2013-08-01 00:30 local.
        assert_eq!(
            BusinessZone::TRIPOLI.today_at(instant("2013-07-31T22:30:00Z")),
            "2013-08-01"
        );
        // The October 2013 transition restored permanent UTC+2.
        assert_eq!(
            BusinessZone::TRIPOLI.today_at(instant("2013-12-31T21:30:00Z")),
            "2013-12-31"
        );
    }

    #[test]
    fn london_applies_its_dst_transitions_and_date_rollover() {
        let london = BusinessZone::parse("Europe/London").expect("london");
        // Winter (GMT, UTC+0): 23:30 UTC is still the same local day.
        assert_eq!(
            london.today_at(instant("2026-01-31T23:30:00Z")),
            "2026-01-31"
        );
        // Summer (BST, UTC+1): 23:30 UTC has already rolled over to the next local day.
        assert_eq!(
            london.today_at(instant("2026-06-30T23:30:00Z")),
            "2026-07-01"
        );
        // Spring forward 2026-03-29 01:00 UTC: 00:59:59 is GMT and 01:00:00 is BST.
        assert_eq!(
            london.today_at(instant("2026-03-29T00:59:59Z")),
            "2026-03-29"
        );
        assert_eq!(
            london.today_at(instant("2026-03-29T01:00:00Z")),
            "2026-03-29"
        );
        // The local wall clock jumps from 00:59:59 to 02:00:00 (the 01:00 hour does not exist).
        let before = instant("2026-03-29T00:59:59Z").with_timezone(&london.tz());
        let after = instant("2026-03-29T01:00:00Z").with_timezone(&london.tz());
        assert_eq!(before.format("%H:%M:%S").to_string(), "00:59:59");
        assert_eq!(after.format("%H:%M:%S").to_string(), "02:00:00");
        // Fall back 2026-10-25 01:00 UTC: 00:59:59 is BST and 01:00:00 is GMT.
        assert_eq!(
            london.today_at(instant("2026-10-25T00:30:00Z")),
            "2026-10-25"
        );
        assert_eq!(
            london.today_at(instant("2026-10-25T01:30:00Z")),
            "2026-10-25"
        );
        let first = instant("2026-10-25T00:30:00Z").with_timezone(&london.tz());
        let second = instant("2026-10-25T01:30:00Z").with_timezone(&london.tz());
        // 01:30 BST and 01:30 GMT are both 01:30 local on the repeated hour.
        assert_eq!(first.format("%H:%M").to_string(), "01:30");
        assert_eq!(second.format("%H:%M").to_string(), "01:30");
        assert_ne!(
            first.offset().fix().local_minus_utc(),
            second.offset().fix().local_minus_utc()
        );
    }

    #[test]
    fn new_york_uses_negative_offsets() {
        let new_york = BusinessZone::parse("America/New_York").expect("new york");
        // 2026-01-01T04:30:00Z is 2025-12-31 23:30 EST.
        assert_eq!(
            new_york.today_at(instant("2026-01-01T04:30:00Z")),
            "2025-12-31"
        );
        // 2026-07-01T03:30:00Z is 2026-06-30 23:30 EDT.
        assert_eq!(
            new_york.today_at(instant("2026-07-01T03:30:00Z")),
            "2026-06-30"
        );
    }
}
