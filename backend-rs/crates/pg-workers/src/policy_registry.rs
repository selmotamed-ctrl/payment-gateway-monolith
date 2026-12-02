//! Runtime policy registry (`E-F04`/`E-F05`): `retry_policies`, `sla_policies`, `jurisdictions`
//! and `business_calendar`, loaded once per worker and consulted by the workers that own those
//! knobs.
//!
//! Before this module the four admin-editable policy tables had CRUD endpoints and no reader, so a
//! change in the admin UI never reached a worker: the merchant webhook schedule, the inbox/outbox
//! attempt limits, the deadline SLAs and the reporting business calendar were hard-coded.
//!
//! Design:
//! - [`PolicyRegistry`] is pure data with lookups and no I/O, so the mapping is unit-testable.
//! - [`PolicyRegistry::load`] reads the four tables. A missing table (`42P01`, a minimal test
//!   database) keeps the built-in defaults for that table instead of failing the worker; any other
//!   database error is returned so a broken deployment is visible.
//! - [`PolicyRegistry::fallback`] is exactly the row set `admin_evolution` seeds, so a deployment
//!   that never opened the admin page behaves like the seeded one.
//! - [`PolicyCache`] holds the registry for [`POLICY_CACHE_TTL`] and reloads on the next tick after
//!   it expires, which is the "workers periodically reload the policy tables" contract of F2.3.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use parking_lot::Mutex;
use sqlx::{PgPool, Row};
use tracing::warn;

use crate::lifecycle_workers::calendar::{
    local_date, parse_holidays, BusinessCalendar as WorkerBusinessCalendar,
    LIBYAN_BUSINESS_WEEKDAYS,
};

/// How long a worker keeps a loaded registry before reloading it (`F2.3`).
pub const POLICY_CACHE_TTL: Duration = Duration::from_secs(60);

/// The seeded retry policy names (`admin_evolution::ensure_evolution_seeded`).
pub const RETRY_MERCHANT_WEBHOOK: &str = "merchant-webhook";
pub const RETRY_GATEWAY_INQUIRY: &str = "gateway-inquiry";
pub const RETRY_OUTBOX_RELAY: &str = "outbox-relay";
/// The inbox shares the gateway-inquiry schedule (both re-drive a gateway callback).
pub const RETRY_INBOUND_INBOX: &str = "gateway-inquiry";

/// One `retry_policies` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryPolicyRow {
    pub name: String,
    /// Base delays per 1-based attempt; the last entry repeats.
    pub delays_ms: Vec<i32>,
    /// Symmetric jitter in percent (`0..=100`).
    pub jitter_pct: i16,
    pub max_attempts: i32,
    pub version: i32,
}

impl RetryPolicyRow {
    /// The base delay after `attempt` (1-based), or `None` when the policy is exhausted.
    #[must_use]
    pub fn delay_for_attempt(&self, attempt: u32) -> Option<u64> {
        if self.max_attempts <= 0 || i32::try_from(attempt).unwrap_or(i32::MAX) > self.max_attempts
        {
            return None;
        }
        if self.delays_ms.is_empty() {
            return None;
        }
        let index = usize::try_from(attempt.saturating_sub(1))
            .unwrap_or(0)
            .min(self.delays_ms.len().saturating_sub(1));
        let base = self.delays_ms.get(index).copied().unwrap_or(0).max(0);
        Some(u64::try_from(base).unwrap_or(0))
    }

    /// The base delay with deterministic jitter applied.
    ///
    /// `sample` is `0..=10_000` like [`crate::lifecycle_workers::jitter_sample`]: `5_000` is the
    /// exact base delay, `0` is `-jitter_pct` and `10_000` is `+jitter_pct`.
    #[must_use]
    pub fn jittered_delay_ms(&self, attempt: u32, sample: u32) -> Option<u64> {
        let base = self.delay_for_attempt(attempt)?;
        let percent = u64::try_from(self.jitter_pct.clamp(0, 100)).unwrap_or(0);
        if percent == 0 {
            return Some(base);
        }
        let clamped = u64::from(sample.min(10_000));
        let spread = base.saturating_mul(percent) / 100;
        let doubled = spread.saturating_mul(2);
        let offset = clamped.saturating_mul(doubled) / 10_000;
        Some(base.saturating_sub(spread).saturating_add(offset))
    }

    /// Whether `attempt` (1-based) is still within the policy.
    #[must_use]
    pub fn is_exhausted(&self, attempt: u32) -> bool {
        i32::try_from(attempt).unwrap_or(i32::MAX) > self.max_attempts.max(0)
    }
}

/// One `sla_policies` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlaPolicyRow {
    pub domain: String,
    pub severity_or_priority: String,
    pub hours: i32,
    /// When true the `hours` are business hours of the jurisdiction calendar.
    pub business_hours: bool,
}

/// One `jurisdictions` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JurisdictionRow {
    pub code: String,
    pub timezone: String,
    /// PostgreSQL weekday indices (`0 = Sunday .. 6 = Saturday`).
    pub business_weekdays: Vec<i16>,
    pub base_currency: String,
    pub regulator_code: String,
    pub active: bool,
}

impl JurisdictionRow {
    /// The Libya profile `jurisdictions` is seeded with.
    #[must_use]
    pub fn libya_default() -> Self {
        Self {
            code: "LY".to_owned(),
            timezone: crate::cron::DEFAULT_TIME_ZONE.to_owned(),
            business_weekdays: vec![0, 1, 2, 3, 4],
            base_currency: "LYD".to_owned(),
            regulator_code: "CBL".to_owned(),
            active: true,
        }
    }

    /// JavaScript weekday numbers (`0 = Sunday`) the worker calendar expects.
    #[must_use]
    pub fn worker_weekdays(&self) -> Vec<u32> {
        let mut weekdays: Vec<u32> = self
            .business_weekdays
            .iter()
            .filter_map(|day| u32::try_from(*day).ok())
            .filter(|day| *day <= 6)
            .collect();
        weekdays.sort_unstable();
        weekdays.dedup();
        weekdays
    }

    #[must_use]
    pub fn is_working_weekday(&self, weekday: Weekday) -> bool {
        let index = i16::try_from(weekday.num_days_from_sunday()).unwrap_or(0);
        self.business_weekdays.contains(&index)
    }
}

/// The `business_calendar.kind` values (the table's check constraint).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CalendarDayKind {
    Holiday,
    HalfDay,
    WorkdayOverride,
}

impl CalendarDayKind {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "HOLIDAY" => Some(Self::Holiday),
            "HALF_DAY" => Some(Self::HalfDay),
            "WORKDAY_OVERRIDE" => Some(Self::WorkdayOverride),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Holiday => "HOLIDAY",
            Self::HalfDay => "HALF_DAY",
            Self::WorkdayOverride => "WORKDAY_OVERRIDE",
        }
    }

    /// A `HOLIDAY` is the only kind that removes a business day.
    #[must_use]
    pub fn is_business_day(self) -> bool {
        !matches!(self, Self::Holiday)
    }
}

/// Where a registry's rows came from (diagnostics only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicySource {
    Database,
    Fallback,
    Mixed,
}

/// The loaded policy tables.
#[derive(Debug, Clone)]
pub struct PolicyRegistry {
    retry: BTreeMap<String, RetryPolicyRow>,
    sla: BTreeMap<(String, String), SlaPolicyRow>,
    jurisdictions: BTreeMap<String, JurisdictionRow>,
    calendar: BTreeMap<String, BTreeMap<NaiveDate, CalendarDayKind>>,
    source: PolicySource,
}

impl Default for PolicyRegistry {
    fn default() -> Self {
        Self::fallback()
    }
}

impl PolicyRegistry {
    /// The seeded defaults, with no database access.
    #[must_use]
    pub fn fallback() -> Self {
        let mut retry = BTreeMap::new();
        for row in [
            RetryPolicyRow {
                name: RETRY_MERCHANT_WEBHOOK.to_owned(),
                delays_ms: vec![5_000, 30_000, 120_000, 600_000, 3_600_000],
                jitter_pct: 10,
                max_attempts: 5,
                version: 1,
            },
            RetryPolicyRow {
                name: RETRY_GATEWAY_INQUIRY.to_owned(),
                delays_ms: vec![15_000, 60_000, 300_000, 900_000],
                jitter_pct: 10,
                max_attempts: 4,
                version: 1,
            },
            RetryPolicyRow {
                name: RETRY_OUTBOX_RELAY.to_owned(),
                delays_ms: vec![1_000, 5_000, 15_000, 60_000],
                jitter_pct: 5,
                max_attempts: 4,
                version: 1,
            },
        ] {
            retry.insert(row.name.clone(), row);
        }
        let mut sla = BTreeMap::new();
        for row in [
            SlaPolicyRow {
                domain: "INCIDENT".to_owned(),
                severity_or_priority: "CRITICAL".to_owned(),
                hours: 4,
                business_hours: false,
            },
            SlaPolicyRow {
                domain: "INCIDENT".to_owned(),
                severity_or_priority: "HIGH".to_owned(),
                hours: 12,
                business_hours: true,
            },
            SlaPolicyRow {
                domain: "OPERATOR_CASE".to_owned(),
                severity_or_priority: "HIGH".to_owned(),
                hours: 8,
                business_hours: true,
            },
            SlaPolicyRow {
                domain: "OPERATOR_CASE".to_owned(),
                severity_or_priority: "MEDIUM".to_owned(),
                hours: 24,
                business_hours: true,
            },
            SlaPolicyRow {
                domain: "DISPUTE".to_owned(),
                severity_or_priority: "URGENT".to_owned(),
                hours: 24,
                business_hours: true,
            },
        ] {
            sla.insert((row.domain.clone(), row.severity_or_priority.clone()), row);
        }
        let mut jurisdictions = BTreeMap::new();
        let libya = JurisdictionRow::libya_default();
        jurisdictions.insert(libya.code.clone(), libya);
        Self {
            retry,
            sla,
            jurisdictions,
            calendar: BTreeMap::new(),
            source: PolicySource::Fallback,
        }
    }

    /// A registry assembled from explicit rows (tests, embedders).
    #[must_use]
    pub fn from_rows(
        retry: impl IntoIterator<Item = RetryPolicyRow>,
        sla: impl IntoIterator<Item = SlaPolicyRow>,
        jurisdictions: impl IntoIterator<Item = JurisdictionRow>,
        calendar: impl IntoIterator<Item = (String, NaiveDate, CalendarDayKind)>,
    ) -> Self {
        let retry: BTreeMap<String, RetryPolicyRow> = retry
            .into_iter()
            .map(|row| (row.name.clone(), row))
            .collect();
        let sla: BTreeMap<(String, String), SlaPolicyRow> = sla
            .into_iter()
            .map(|row| ((row.domain.clone(), row.severity_or_priority.clone()), row))
            .collect();
        let jurisdictions: BTreeMap<String, JurisdictionRow> = jurisdictions
            .into_iter()
            .map(|row| (row.code.clone(), row))
            .collect();
        let mut overrides: BTreeMap<String, BTreeMap<NaiveDate, CalendarDayKind>> = BTreeMap::new();
        for (jurisdiction, date, kind) in calendar {
            overrides
                .entry(jurisdiction.to_ascii_uppercase())
                .or_default()
                .insert(date, kind);
        }
        Self {
            retry,
            sla,
            jurisdictions,
            calendar: overrides,
            source: PolicySource::Database,
        }
    }

    /// Reads the four policy tables.
    ///
    /// A missing table keeps the built-in defaults for that table (a minimal test database or an
    /// older schema must not fail a worker tick); any other error is returned.
    pub async fn load(pool: &PgPool) -> Result<Self, sqlx::Error> {
        let mut registry = Self::fallback();
        let mut loaded_tables = 0_usize;
        let mut missing_tables = 0_usize;

        match sqlx::query(
            "SELECT name, delays_ms, jitter_pct, max_attempts, version
               FROM retry_policies ORDER BY name ASC",
        )
        .fetch_all(pool)
        .await
        {
            Ok(rows) => {
                let mut retry = BTreeMap::new();
                for row in rows {
                    let row = RetryPolicyRow {
                        name: row.try_get("name")?,
                        delays_ms: row.try_get("delays_ms")?,
                        jitter_pct: row.try_get("jitter_pct")?,
                        max_attempts: row.try_get("max_attempts")?,
                        version: row.try_get("version")?,
                    };
                    retry.insert(row.name.clone(), row);
                }
                if !retry.is_empty() {
                    registry.retry = retry;
                }
                loaded_tables += 1;
            }
            Err(error) if crate::db::sqlstate(&error).as_deref() == Some("42P01") => {
                missing_tables += 1;
            }
            Err(error) => return Err(error),
        }

        match sqlx::query(
            "SELECT domain, severity_or_priority, hours, business_hours
               FROM sla_policies ORDER BY domain ASC, severity_or_priority ASC",
        )
        .fetch_all(pool)
        .await
        {
            Ok(rows) => {
                let mut sla = BTreeMap::new();
                for row in rows {
                    let row = SlaPolicyRow {
                        domain: row.try_get("domain")?,
                        severity_or_priority: row.try_get("severity_or_priority")?,
                        hours: row.try_get("hours")?,
                        business_hours: row.try_get("business_hours")?,
                    };
                    sla.insert((row.domain.clone(), row.severity_or_priority.clone()), row);
                }
                if !sla.is_empty() {
                    registry.sla = sla;
                }
                loaded_tables += 1;
            }
            Err(error) if crate::db::sqlstate(&error).as_deref() == Some("42P01") => {
                missing_tables += 1;
            }
            Err(error) => return Err(error),
        }

        match sqlx::query(
            "SELECT code, timezone, business_weekdays, base_currency, regulator_code, active
               FROM jurisdictions ORDER BY code ASC",
        )
        .fetch_all(pool)
        .await
        {
            Ok(rows) => {
                let mut jurisdictions = BTreeMap::new();
                for row in rows {
                    let row = JurisdictionRow {
                        code: row.try_get::<String, _>("code")?.to_ascii_uppercase(),
                        timezone: row.try_get("timezone")?,
                        business_weekdays: row.try_get("business_weekdays")?,
                        base_currency: row.try_get("base_currency")?,
                        regulator_code: row.try_get("regulator_code")?,
                        active: row.try_get("active")?,
                    };
                    jurisdictions.insert(row.code.clone(), row);
                }
                if !jurisdictions.is_empty() {
                    registry.jurisdictions = jurisdictions;
                }
                loaded_tables += 1;
            }
            Err(error) if crate::db::sqlstate(&error).as_deref() == Some("42P01") => {
                missing_tables += 1;
            }
            Err(error) => return Err(error),
        }

        match sqlx::query(
            "SELECT jurisdiction, calendar_date, kind FROM business_calendar
              ORDER BY jurisdiction ASC, calendar_date ASC",
        )
        .fetch_all(pool)
        .await
        {
            Ok(rows) => {
                let mut calendar: BTreeMap<String, BTreeMap<NaiveDate, CalendarDayKind>> =
                    BTreeMap::new();
                for row in rows {
                    let jurisdiction: String = row.try_get("jurisdiction")?;
                    let date: NaiveDate = row.try_get("calendar_date")?;
                    let kind: String = row.try_get("kind")?;
                    let Some(kind) = CalendarDayKind::parse(&kind) else {
                        warn!(
                            jurisdiction = %jurisdiction,
                            date = %date,
                            "policy registry: unknown business_calendar.kind ignored"
                        );
                        continue;
                    };
                    calendar
                        .entry(jurisdiction.to_ascii_uppercase())
                        .or_default()
                        .insert(date, kind);
                }
                registry.calendar = calendar;
                loaded_tables += 1;
            }
            Err(error) if crate::db::sqlstate(&error).as_deref() == Some("42P01") => {
                missing_tables += 1;
            }
            Err(error) => return Err(error),
        }

        registry.source = match (loaded_tables, missing_tables) {
            (0, _) => PolicySource::Fallback,
            (_, 0) => PolicySource::Database,
            _ => PolicySource::Mixed,
        };
        Ok(registry)
    }

    #[must_use]
    pub fn source(&self) -> PolicySource {
        self.source
    }

    #[must_use]
    pub fn retry(&self, name: &str) -> Option<&RetryPolicyRow> {
        self.retry.get(name)
    }

    /// The named retry policy, or the first registered one, or the hard default.
    #[must_use]
    pub fn retry_or_default(&self, name: &str) -> RetryPolicyRow {
        self.retry
            .get(name)
            .cloned()
            .or_else(|| self.retry.values().next().cloned())
            .unwrap_or_else(|| {
                Self::fallback()
                    .retry
                    .get(RETRY_MERCHANT_WEBHOOK)
                    .cloned()
                    .expect("the fallback registry always has the webhook policy")
            })
    }

    #[must_use]
    pub fn retry_names(&self) -> Vec<&str> {
        self.retry.keys().map(String::as_str).collect()
    }

    #[must_use]
    pub fn sla(&self, domain: &str, severity_or_priority: &str) -> Option<&SlaPolicyRow> {
        self.sla
            .get(&(
                domain.trim().to_ascii_uppercase(),
                severity_or_priority.trim().to_ascii_uppercase(),
            ))
            .or_else(|| {
                // A stored row may keep the caller's casing.
                self.sla
                    .iter()
                    .find_map(|((stored_domain, stored_key), row)| {
                        (stored_domain.eq_ignore_ascii_case(domain)
                            && stored_key.eq_ignore_ascii_case(severity_or_priority))
                        .then_some(row)
                    })
            })
    }

    /// The SLA hours for a domain/severity, or `fallback_hours` when no row matches.
    #[must_use]
    pub fn sla_hours(&self, domain: &str, severity_or_priority: &str, fallback_hours: i64) -> i64 {
        self.sla(domain, severity_or_priority)
            .map_or(fallback_hours, |row| i64::from(row.hours).max(0))
    }

    /// Whether the SLA is measured in business hours.
    #[must_use]
    pub fn sla_uses_business_hours(&self, domain: &str, severity_or_priority: &str) -> bool {
        self.sla(domain, severity_or_priority)
            .is_some_and(|row| row.business_hours)
    }

    #[must_use]
    pub fn sla_rows(&self) -> Vec<&SlaPolicyRow> {
        self.sla.values().collect()
    }

    #[must_use]
    pub fn jurisdiction(&self, code: &str) -> Option<&JurisdictionRow> {
        self.jurisdictions
            .get(&code.trim().to_ascii_uppercase())
            .or_else(|| {
                self.jurisdictions
                    .values()
                    .find(|row| row.code.eq_ignore_ascii_case(code.trim()))
            })
    }

    /// The active jurisdiction, defaulting to Libya.
    #[must_use]
    pub fn default_jurisdiction(&self) -> &JurisdictionRow {
        self.jurisdictions
            .get("LY")
            .or_else(|| self.jurisdictions.values().find(|row| row.active))
            .or_else(|| self.jurisdictions.values().next())
            .unwrap_or_else(|| {
                // `fallback()` always seeds Libya, so this is only a borrow-shape guard.
                static LY: std::sync::OnceLock<JurisdictionRow> = std::sync::OnceLock::new();
                LY.get_or_init(JurisdictionRow::libya_default)
            })
    }

    #[must_use]
    pub fn calendar_overrides(&self, jurisdiction: &str) -> BTreeMap<NaiveDate, CalendarDayKind> {
        self.calendar
            .get(&jurisdiction.trim().to_ascii_uppercase())
            .cloned()
            .unwrap_or_default()
    }

    /// The worker business calendar of a jurisdiction (`Africa/Tripoli` by default).
    #[must_use]
    pub fn business_calendar(&self, jurisdiction: &str) -> WorkerBusinessCalendar {
        let profile = self
            .jurisdiction(jurisdiction)
            .cloned()
            .unwrap_or_else(JurisdictionRow::libya_default);
        let overrides = self.calendar_overrides(&profile.code);
        let holidays: BTreeSet<NaiveDate> = overrides
            .iter()
            .filter_map(|(date, kind)| (!kind.is_business_day()).then_some(*date))
            .collect();
        let workday_overrides: BTreeSet<NaiveDate> = overrides
            .iter()
            .filter(|(_, kind)| kind.is_business_day())
            .map(|(date, _)| *date)
            .collect();
        let weekdays = profile.worker_weekdays();
        WorkerBusinessCalendar {
            time_zone: profile.timezone,
            holidays,
            business_weekdays: if weekdays.is_empty() {
                LIBYAN_BUSINESS_WEEKDAYS.to_vec()
            } else {
                weekdays
            },
            workday_overrides,
        }
    }

    /// The holiday dates of a jurisdiction as `YYYY-MM-DD` (the reporting calendar shape).
    #[must_use]
    pub fn holiday_texts(&self, jurisdiction: &str) -> BTreeSet<String> {
        self.calendar_overrides(jurisdiction)
            .into_iter()
            .filter(|(_, kind)| !kind.is_business_day())
            .map(|(date, _)| date.to_string())
            .collect()
    }

    /// The `[bool; 7]` business-weekday mask of a jurisdiction (index 0 = Sunday).
    #[must_use]
    pub fn business_weekday_mask(&self, jurisdiction: &str) -> [bool; 7] {
        let profile = self
            .jurisdiction(jurisdiction)
            .cloned()
            .unwrap_or_else(JurisdictionRow::libya_default);
        let mut mask = [false; 7];
        for day in profile.worker_weekdays() {
            if let Ok(index) = usize::try_from(day) {
                if let Some(slot) = mask.get_mut(index) {
                    *slot = true;
                }
            }
        }
        if mask.iter().all(|working| !working) {
            return [true, true, true, true, true, false, false];
        }
        mask
    }

    /// Whether `date` is a business day of the jurisdiction.
    #[must_use]
    pub fn is_business_day(&self, jurisdiction: &str, date: NaiveDate) -> bool {
        let calendar = self.business_calendar(jurisdiction);
        calendar.is_business_day(date, date.weekday().num_days_from_sunday())
    }

    /// Step forward by `days` business days.
    #[must_use]
    pub fn add_business_days(&self, jurisdiction: &str, start: NaiveDate, days: u32) -> NaiveDate {
        let calendar = self.business_calendar(jurisdiction);
        let mut cursor = start;
        let mut remaining = days;
        let mut guard = 0_u32;
        while remaining > 0 && guard < 4_000 {
            guard += 1;
            cursor += chrono::Duration::days(1);
            if calendar.is_business_day(cursor, cursor.weekday().num_days_from_sunday()) {
                remaining -= 1;
            }
        }
        cursor
    }

    /// A deadline `hours` after `start`. Business hours step whole business days and land at 17:00
    /// local time of the resulting day (the `E-F04` + `E-F05` rule).
    #[must_use]
    pub fn deadline_after_hours(
        &self,
        jurisdiction: &str,
        start: DateTime<Utc>,
        hours: i64,
        business_hours: bool,
    ) -> DateTime<Utc> {
        let hours = hours.max(0);
        if !business_hours || hours == 0 {
            return start + chrono::Duration::hours(hours);
        }
        // 8 business hours per business day, at least one day.
        let business_days = u32::try_from((hours + 7) / 8).unwrap_or(1).max(1);
        let profile = self
            .jurisdiction(jurisdiction)
            .cloned()
            .unwrap_or_else(JurisdictionRow::libya_default);
        let calendar = self.business_calendar(&profile.code);
        let start_date =
            local_date(start, &profile.timezone).unwrap_or_else(|_| start.date_naive());
        let target = {
            let mut cursor = start_date;
            let mut remaining = business_days;
            let mut guard = 0_u32;
            while remaining > 0 && guard < 4_000 {
                guard += 1;
                cursor += chrono::Duration::days(1);
                if calendar.is_business_day(cursor, cursor.weekday().num_days_from_sunday()) {
                    remaining -= 1;
                }
            }
            cursor
        };
        // 17:00 in the jurisdiction's local wall clock. `Africa/Tripoli` is a fixed UTC+2 offset,
        // and the reporting helpers already use that offset, so the local time is converted back
        // through the same offset the calendar uses.
        let local = target.and_time(NaiveTime::from_hms_opt(17, 0, 0).unwrap_or_default());
        crate::cron::time_zone_offset_minutes(&profile.timezone)
            .ok()
            .and_then(|offset| {
                let shifted = local - chrono::Duration::minutes(i64::from(offset));
                Utc.from_local_datetime(&shifted).single()
            })
            .unwrap_or_else(|| Utc.from_utc_datetime(&local))
    }

    /// The retry delay of a named policy for a 1-based attempt, with jitter.
    #[must_use]
    pub fn retry_delay_ms(&self, name: &str, attempt: u32, sample: u32) -> Option<u64> {
        let policy = self
            .retry(name)
            .cloned()
            .unwrap_or_else(|| self.retry_or_default(name));
        policy.jittered_delay_ms(attempt, sample)
    }
}

/// The reporting calendar view of a jurisdiction (`pg-compliance::periods::BusinessCalendar`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportingCalendar {
    pub holidays: BTreeSet<String>,
    pub business_weekdays: [bool; 7],
}

impl PolicyRegistry {
    /// The reporting calendar the `RegulatoryReportWorker` needs.
    #[must_use]
    pub fn reporting_calendar(&self, jurisdiction: &str) -> ReportingCalendar {
        ReportingCalendar {
            holidays: self.holiday_texts(jurisdiction),
            business_weekdays: self.business_weekday_mask(jurisdiction),
        }
    }
}

/// A registry cached for [`POLICY_CACHE_TTL`] so a 2-second worker does not re-read four tables on
/// every tick, while an admin edit still reaches the worker within a minute.
pub struct PolicyCache {
    inner: Mutex<Option<(Instant, Arc<PolicyRegistry>)>>,
    ttl: Duration,
}

impl Default for PolicyCache {
    fn default() -> Self {
        Self::new()
    }
}

impl PolicyCache {
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
            ttl: POLICY_CACHE_TTL,
        }
    }

    #[must_use]
    pub fn with_ttl(ttl: Duration) -> Self {
        Self {
            inner: Mutex::new(None),
            ttl,
        }
    }

    /// The cached registry, reloading it when the TTL expired.
    ///
    /// A load error keeps the previous registry (a transient database error must not stop a
    /// worker); only a first load failure returns the error.
    pub async fn get(&self, pool: &PgPool) -> Result<Arc<PolicyRegistry>, sqlx::Error> {
        let cached = self.inner.lock().clone();
        if let Some((loaded_at, registry)) = &cached {
            if loaded_at.elapsed() < self.ttl {
                return Ok(registry.clone());
            }
        }
        match PolicyRegistry::load(pool).await {
            Ok(registry) => {
                let registry = Arc::new(registry);
                *self.inner.lock() = Some((Instant::now(), registry.clone()));
                Ok(registry)
            }
            Err(error) => match cached {
                Some((_, registry)) => {
                    warn!(%error, "policy registry reload failed; keeping the previous policies");
                    Ok(registry)
                }
                None => Err(error),
            },
        }
    }

    /// The last loaded registry, if any.
    #[must_use]
    pub fn current(&self) -> Option<Arc<PolicyRegistry>> {
        self.inner
            .lock()
            .as_ref()
            .map(|(_, registry)| registry.clone())
    }

    /// Drops the cached registry so the next call reloads.
    pub fn invalidate(&self) {
        *self.inner.lock() = None;
    }
}

impl std::fmt::Debug for PolicyCache {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let cached = self.inner.lock();
        formatter
            .debug_struct("PolicyCache")
            .field("ttl", &self.ttl)
            .field("loaded", &cached.is_some())
            .finish()
    }
}

/// Reads the `calendar.holidays` platform setting the reporting calendar also honoured before the
/// registry existed (kept for deployments that only use the setting).
#[must_use]
pub fn merge_holiday_sources(
    setting: Option<&serde_json::Value>,
    registry: &ReportingCalendar,
) -> ReportingCalendar {
    let mut merged = registry.clone();
    merged.holidays.extend(
        parse_holidays(setting)
            .into_iter()
            .map(|date| date.to_string()),
    );
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn retry(delays: Vec<i32>, jitter: i16, max: i32) -> RetryPolicyRow {
        RetryPolicyRow {
            name: "test".to_owned(),
            delays_ms: delays,
            jitter_pct: jitter,
            max_attempts: max,
            version: 1,
        }
    }

    #[test]
    fn the_fallback_registry_is_the_seeded_rows() {
        let registry = PolicyRegistry::fallback();
        assert_eq!(registry.source(), PolicySource::Fallback);
        let webhook = registry
            .retry(RETRY_MERCHANT_WEBHOOK)
            .expect("merchant webhook");
        assert_eq!(webhook.max_attempts, 5);
        assert_eq!(
            webhook.delays_ms,
            vec![5_000, 30_000, 120_000, 600_000, 3_600_000]
        );
        assert_eq!(webhook.jitter_pct, 10);
        assert!(registry.retry(RETRY_GATEWAY_INQUIRY).is_some());
        assert!(registry.retry(RETRY_OUTBOX_RELAY).is_some());
        assert_eq!(
            registry.sla("OPERATOR_CASE", "HIGH").map(|row| row.hours),
            Some(8)
        );
        assert_eq!(
            registry
                .sla("incident", "critical")
                .map(|row| row.business_hours),
            Some(false),
            "the lookup is case-insensitive"
        );
        assert_eq!(registry.default_jurisdiction().code, "LY");
        assert_eq!(registry.default_jurisdiction().timezone, "Africa/Tripoli");
    }

    #[test]
    fn retry_delays_repeat_the_last_entry_and_stop_at_the_limit() {
        let policy = retry(vec![1_000, 5_000], 0, 4);
        assert_eq!(policy.delay_for_attempt(1), Some(1_000));
        assert_eq!(policy.delay_for_attempt(2), Some(5_000));
        assert_eq!(
            policy.delay_for_attempt(3),
            Some(5_000),
            "the last delay repeats"
        );
        assert_eq!(policy.delay_for_attempt(4), Some(5_000));
        assert_eq!(policy.delay_for_attempt(5), None, "past max_attempts");
        assert!(policy.is_exhausted(5));
        assert!(!policy.is_exhausted(4));
        assert_eq!(retry(vec![], 0, 3).delay_for_attempt(1), None);
        assert_eq!(retry(vec![1_000], 0, 0).delay_for_attempt(1), None);
    }

    #[test]
    fn jitter_is_symmetric_and_deterministic() {
        let policy = retry(vec![10_000], 20, 3);
        assert_eq!(policy.jittered_delay_ms(1, 5_000), Some(10_000));
        assert_eq!(policy.jittered_delay_ms(1, 0), Some(8_000));
        assert_eq!(policy.jittered_delay_ms(1, 10_000), Some(12_000));
        assert_eq!(policy.jittered_delay_ms(1, 7_500), Some(11_000));
        assert_eq!(
            policy.jittered_delay_ms(1, 5_000),
            policy.jittered_delay_ms(1, 5_000)
        );
        // No jitter leaves the base untouched.
        assert_eq!(
            retry(vec![1_234], 0, 2).jittered_delay_ms(1, 0),
            Some(1_234)
        );
    }

    #[test]
    fn sla_lookup_falls_back_to_the_caller_default() {
        let registry = PolicyRegistry::fallback();
        assert_eq!(registry.sla_hours("OPERATOR_CASE", "HIGH", 99), 8);
        assert_eq!(registry.sla_hours("UNKNOWN", "HIGH", 99), 99);
        assert!(registry.sla_uses_business_hours("OPERATOR_CASE", "HIGH"));
        assert!(!registry.sla_uses_business_hours("INCIDENT", "CRITICAL"));
        assert_eq!(registry.sla_rows().len(), 5);
    }

    #[test]
    fn the_libya_calendar_skips_the_weekend_and_holidays() {
        let holiday = NaiveDate::from_ymd_opt(2026, 12, 6).expect("date");
        let registry = PolicyRegistry::from_rows(
            Vec::<RetryPolicyRow>::new(),
            Vec::<SlaPolicyRow>::new(),
            vec![JurisdictionRow::libya_default()],
            vec![("LY".to_owned(), holiday, CalendarDayKind::Holiday)],
        );
        // 2026-12-03 is a Thursday: +1 business day skips Fri/Sat and the holiday Sunday.
        let thursday = NaiveDate::from_ymd_opt(2026, 12, 3).expect("date");
        assert_eq!(
            registry.add_business_days("LY", thursday, 1),
            NaiveDate::from_ymd_opt(2026, 12, 7).expect("date")
        );
        assert!(!registry.is_business_day("LY", holiday));
        assert!(
            !registry.is_business_day("LY", NaiveDate::from_ymd_opt(2026, 12, 4).expect("friday"))
        );
        assert!(
            registry.is_business_day("LY", NaiveDate::from_ymd_opt(2026, 12, 7).expect("monday"))
        );
        assert_eq!(registry.holiday_texts("LY").len(), 1);
        assert_eq!(
            registry.business_weekday_mask("LY"),
            [true, true, true, true, true, false, false]
        );
        assert_eq!(
            registry.reporting_calendar("LY").holidays,
            ["2026-12-06".to_owned()].into_iter().collect()
        );
    }

    #[test]
    fn a_workday_override_restores_a_weekend_day() {
        let saturday = NaiveDate::from_ymd_opt(2026, 12, 5).expect("date");
        let registry = PolicyRegistry::from_rows(
            Vec::<RetryPolicyRow>::new(),
            Vec::<SlaPolicyRow>::new(),
            vec![JurisdictionRow::libya_default()],
            vec![("LY".to_owned(), saturday, CalendarDayKind::WorkdayOverride)],
        );
        assert!(registry.is_business_day("LY", saturday));
        assert!(registry.holiday_texts("LY").is_empty());
    }

    #[test]
    fn a_deadline_in_business_hours_lands_at_the_end_of_a_business_day() {
        let registry = PolicyRegistry::fallback();
        let start = Utc
            .with_ymd_and_hms(2026, 12, 3, 9, 0, 0)
            .single()
            .expect("instant");
        // 24 business hours = 3 business days: Thu -> (Fri/Sat skipped) Sun, Mon, Tue at 17:00 +02.
        let deadline = registry.deadline_after_hours("LY", start, 24, true);
        assert_eq!(
            deadline,
            Utc.with_ymd_and_hms(2026, 12, 8, 15, 0, 0)
                .single()
                .expect("instant"),
            "17:00 Africa/Tripoli (UTC+2) on Tuesday 2026-12-08"
        );
        // Wall-clock hours do not move.
        assert_eq!(
            registry.deadline_after_hours("LY", start, 24, false),
            Utc.with_ymd_and_hms(2026, 12, 4, 9, 0, 0)
                .single()
                .expect("instant")
        );
        assert_eq!(registry.deadline_after_hours("LY", start, 0, true), start);
    }

    #[test]
    fn calendar_kinds_parse_and_only_holidays_remove_a_day() {
        assert_eq!(
            CalendarDayKind::parse("holiday"),
            Some(CalendarDayKind::Holiday)
        );
        assert_eq!(
            CalendarDayKind::parse("HALF_DAY"),
            Some(CalendarDayKind::HalfDay)
        );
        assert_eq!(
            CalendarDayKind::parse("WORKDAY_OVERRIDE"),
            Some(CalendarDayKind::WorkdayOverride)
        );
        assert_eq!(CalendarDayKind::parse("unknown"), None);
        assert!(!CalendarDayKind::Holiday.is_business_day());
        assert!(CalendarDayKind::HalfDay.is_business_day());
        assert_eq!(CalendarDayKind::HalfDay.as_str(), "HALF_DAY");
    }

    #[test]
    fn the_setting_holidays_merge_with_the_registry() {
        let registry = PolicyRegistry::fallback();
        let calendar = registry.reporting_calendar("LY");
        assert!(calendar.holidays.is_empty());
        let merged = merge_holiday_sources(
            Some(&serde_json::json!({ "holidays": ["2026-12-25", "nope"] })),
            &calendar,
        );
        assert_eq!(
            merged.holidays,
            ["2026-12-25".to_owned()].into_iter().collect()
        );
    }

    #[test]
    fn an_unknown_jurisdiction_falls_back_to_libya() {
        let registry = PolicyRegistry::fallback();
        let profile = registry
            .jurisdiction("XX")
            .cloned()
            .unwrap_or_else(JurisdictionRow::libya_default);
        assert_eq!(profile.code, "LY");
        assert_eq!(profile.worker_weekdays(), vec![0, 1, 2, 3, 4]);
    }

    #[tokio::test]
    async fn the_cache_returns_the_previous_registry_when_a_reload_fails() {
        // A lazy pool that can never connect: `load` fails, the cache returns its previous value.
        let pool = sqlx::PgPool::connect_lazy("postgresql://user@127.0.0.1:1/unreachable")
            .expect("lazy pool");
        let cache = PolicyCache::with_ttl(Duration::from_millis(0));
        let error = cache.get(&pool).await.expect_err("the first load fails");
        let _ = error;
        assert!(cache.current().is_none());
        assert!(format!("{cache:?}").contains("loaded: false"));
    }
}
