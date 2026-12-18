//! Shared helpers of the compliance workers.
//!
//! Ports the parts of `engine/workers/workerCursorStore.ts`, `lib/kybReview.ts` and
//! `lib/joinRequestOnboarding.ts` (`requiredDocumentsFromSetting`) that the six workers need:
//! a durable keyset cursor, the KYB refresh policy, the required-document catalogue and the small
//! date/money formatters that keep TypeScript's exact text forms.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::str::FromStr;

use async_trait::async_trait;
use chrono::{Datelike, Months, NaiveDate, NaiveDateTime};
use parking_lot::Mutex;
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Row};

use crate::runtime::WorkerError;

/// `worker_cursors` key of the KYB grace-suspension pass (AUTO-25).
pub const KYB_SUSPENSION_CURSOR: &str = "kyb_expiry.suspension";

/// `DEFAULT_REQUIRED_KYB_DOCUMENTS` (`joinRequestOnboarding.ts:14-19`).
pub const DEFAULT_REQUIRED_KYB_DOCUMENTS: [&str; 4] = [
    "COMMERCIAL_REGISTRY",
    "TAX_CERTIFICATE",
    "BANK_LETTER",
    "PROOF_OF_ADDRESS",
];

/// `DEFAULT_KYB_REFRESH_POLICY` (`kybReview.ts:86-93`).
pub const DEFAULT_KYB_REFRESH_POLICY: KybRefreshPolicy = KybRefreshPolicy {
    low_months: 36,
    standard_months: 24,
    high_months: 12,
    expiry_grace_days: 30,
    revalidation_due_days: 30,
    duplicate_aml_threshold: 3,
};

/// `KybRefreshPolicy` (`kybReview.ts:95-102`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KybRefreshPolicy {
    pub low_months: i64,
    pub standard_months: i64,
    pub high_months: i64,
    pub expiry_grace_days: i64,
    pub revalidation_due_days: i64,
    pub duplicate_aml_threshold: i64,
}

impl Default for KybRefreshPolicy {
    fn default() -> Self {
        DEFAULT_KYB_REFRESH_POLICY
    }
}

fn positive_number(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64().filter(|value| *value > 0),
        Value::String(text) => text.trim().parse::<i64>().ok().filter(|value| *value > 0),
        _ => None,
    }
}

fn first_number(source: &serde_json::Map<String, Value>, camel: &str, snake: &str) -> Option<i64> {
    positive_number(source.get(camel)).or_else(|| positive_number(source.get(snake)))
}

/// `parseKybRefreshPolicy` (`kybReview.ts:109-122`).
#[must_use]
pub fn parse_kyb_refresh_policy(value: Option<&Value>) -> KybRefreshPolicy {
    let Some(Value::Object(source)) = value else {
        return DEFAULT_KYB_REFRESH_POLICY;
    };
    KybRefreshPolicy {
        low_months: first_number(source, "lowMonths", "low_months")
            .unwrap_or(DEFAULT_KYB_REFRESH_POLICY.low_months),
        standard_months: first_number(source, "standardMonths", "standard_months")
            .unwrap_or(DEFAULT_KYB_REFRESH_POLICY.standard_months),
        high_months: first_number(source, "highMonths", "high_months")
            .unwrap_or(DEFAULT_KYB_REFRESH_POLICY.high_months),
        expiry_grace_days: first_number(source, "expiryGraceDays", "expiry_grace_days")
            .unwrap_or(DEFAULT_KYB_REFRESH_POLICY.expiry_grace_days),
        revalidation_due_days: first_number(source, "revalidationDueDays", "revalidation_due_days")
            .unwrap_or(DEFAULT_KYB_REFRESH_POLICY.revalidation_due_days),
        duplicate_aml_threshold: first_number(
            source,
            "duplicateAmlThreshold",
            "duplicate_aml_threshold",
        )
        .unwrap_or(DEFAULT_KYB_REFRESH_POLICY.duplicate_aml_threshold),
    }
}

/// `readKybRefreshPolicy`: the latest `kyb.refresh_policy` platform setting.
pub async fn read_kyb_refresh_policy(
    conn: &mut PgConnection,
) -> Result<KybRefreshPolicy, WorkerError> {
    let value: Option<Value> = sqlx::query_scalar(
        "SELECT value_json FROM platform_settings
          WHERE key = $1 AND effective_from <= now()
            AND (effective_to IS NULL OR effective_to > now())
          ORDER BY version DESC LIMIT 1",
    )
    .bind("kyb.refresh_policy")
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("kyb refresh policy: {error}")))?;
    Ok(parse_kyb_refresh_policy(value.as_ref()))
}

/// `requiredDocumentsFromSetting` (`joinRequestOnboarding.ts:188-208`).
#[must_use]
pub fn required_documents_from_setting(
    value: Option<&Value>,
    business_category: Option<&str>,
) -> Vec<String> {
    let Some(Value::Object(setting)) = value else {
        return DEFAULT_REQUIRED_KYB_DOCUMENTS
            .iter()
            .map(|value| (*value).to_owned())
            .collect();
    };
    let category = business_category.unwrap_or_default().trim().to_uppercase();
    if !category.is_empty() {
        let by_category = setting
            .get("byCategory")
            .or_else(|| setting.get("by_category"));
        if let Some(Value::Object(map)) = by_category {
            if let Some(Value::Array(configured)) = map.get(&category) {
                return configured
                    .iter()
                    .map(|entry| match entry {
                        Value::String(text) => text.clone(),
                        other => other.to_string(),
                    })
                    .collect();
            }
        }
    }
    if let Some(Value::Array(default)) = setting.get("default") {
        return default
            .iter()
            .map(|entry| match entry {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .collect();
    }
    DEFAULT_REQUIRED_KYB_DOCUMENTS
        .iter()
        .map(|value| (*value).to_owned())
        .collect()
}

/// `readRequiredDocuments`: the latest `onboarding.required_documents` platform setting.
pub async fn read_required_documents(
    conn: &mut PgConnection,
    business_category: Option<&str>,
) -> Result<Vec<String>, WorkerError> {
    let value: Option<Value> = sqlx::query_scalar(
        "SELECT value_json FROM platform_settings
          WHERE key = $1 AND effective_from <= now()
            AND (effective_to IS NULL OR effective_to > now())
          ORDER BY version DESC LIMIT 1",
    )
    .bind("onboarding.required_documents")
    .fetch_optional(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("required documents: {error}")))?;
    Ok(required_documents_from_setting(
        value.as_ref(),
        business_category,
    ))
}

/// `startOfUtcDay` (`kybReview.ts:21`).
#[must_use]
pub fn start_of_utc_day(value: NaiveDateTime) -> NaiveDate {
    value.date()
}

/// `daysUntilExpiry` (`kybReview.ts:24-33`): whole calendar days, `ceil` of the day difference.
#[must_use]
pub fn days_until_expiry(expires_on: Option<NaiveDate>, now: NaiveDate) -> Option<i64> {
    expires_on.map(|expires| (expires - now).num_days())
}

/// `nextKybReviewAt` (`kybReview.ts:132-142`).
///
/// JavaScript `Date.setUTCMonth` overflows an invalid day into the next month (`2026-01-31` plus
/// one month is `2026-03-03`); `chrono::Months` clamps instead. This helper reproduces the JS
/// overflow so a review date never moves earlier than TypeScript would place it.
#[must_use]
pub fn next_kyb_review_at(
    risk_tier: Option<&str>,
    from: NaiveDateTime,
    policy: KybRefreshPolicy,
) -> NaiveDateTime {
    let tier = risk_tier.unwrap_or("STANDARD").to_uppercase();
    let months = if tier == "HIGH" {
        policy.high_months
    } else if tier == "LOW" {
        policy.low_months
    } else {
        policy.standard_months
    };
    let months = u32::try_from(months.max(0)).unwrap_or(0);
    let day = from.day().max(1);
    let first_of_month =
        NaiveDate::from_ymd_opt(from.year(), from.month(), 1).unwrap_or(from.date());
    let shifted = first_of_month + Months::new(months);
    let date = shifted
        .checked_add_signed(chrono::Duration::days(i64::from(day) - 1))
        .unwrap_or(from.date());
    date.and_time(from.time())
}

/// A stable four-decimal text form (TypeScript `toFixed(4)`); no floating point is involved.
#[must_use]
pub fn fixed4(value: Decimal) -> String {
    let rounded = value.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero);
    let negative = rounded.is_sign_negative() && !rounded.is_zero();
    let absolute = rounded.abs();
    let units = absolute.trunc();
    let fraction = (absolute - units)
        .round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero)
        * Decimal::from(10_000);
    let fraction = fraction.round_dp_with_strategy(0, RoundingStrategy::MidpointAwayFromZero);
    let fraction = fraction.to_string();
    let fraction = fraction.split('.').next().unwrap_or("0");
    let fraction = format!("{fraction:0>4}");
    let fraction: String = fraction.chars().take(4).collect();
    format!(
        "{}{}.{}",
        if negative { "-" } else { "" },
        units.trunc(),
        fraction
    )
}

/// Parses a `numeric`/`text` database value; `None` and malformed values become zero.
#[must_use]
pub fn decimal_from(value: Option<&str>) -> Decimal {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .and_then(|value| Decimal::from_str(value).ok())
        .unwrap_or(Decimal::ZERO)
}

/// A keyset cursor persisted between ticks (AUTO-25).
#[async_trait]
pub trait WorkerCursorStore: Send + Sync {
    async fn read(&self, name: &str) -> Result<Option<String>, WorkerError>;
    async fn write(&self, name: &str, value: Option<&str>) -> Result<(), WorkerError>;
}

/// `SqlWorkerCursorStore`: `worker_cursors` with an in-process fallback when the table is
/// unavailable, exactly like the TypeScript store.
pub struct PgWorkerCursorStore {
    pool: PgPool,
    fallback: Mutex<BTreeMap<String, Option<String>>>,
}

impl PgWorkerCursorStore {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            fallback: Mutex::new(BTreeMap::new()),
        }
    }
}

#[async_trait]
impl WorkerCursorStore for PgWorkerCursorStore {
    async fn read(&self, name: &str) -> Result<Option<String>, WorkerError> {
        match sqlx::query_scalar::<_, Option<String>>(
            "SELECT cursor_value FROM worker_cursors WHERE name = $1",
        )
        .bind(name)
        .fetch_optional(&self.pool)
        .await
        {
            Ok(Some(value)) => {
                self.fallback.lock().insert(name.to_owned(), value.clone());
                Ok(value)
            }
            Ok(None) => Ok(self.fallback.lock().get(name).cloned().flatten()),
            Err(error) => {
                tracing::warn!(%error, cursor = name, "worker cursor store unavailable, using memory");
                Ok(self.fallback.lock().get(name).cloned().flatten())
            }
        }
    }

    async fn write(&self, name: &str, value: Option<&str>) -> Result<(), WorkerError> {
        {
            let mut fallback = self.fallback.lock();
            if fallback
                .get(name)
                .is_some_and(|existing| existing.as_deref() == value)
            {
                return Ok(());
            }
            fallback.insert(name.to_owned(), value.map(str::to_owned));
        }
        if let Err(error) = sqlx::query(
            "INSERT INTO worker_cursors (name, cursor_value, updated_at)
             VALUES ($1, $2, now())
             ON CONFLICT (name) DO UPDATE SET cursor_value = EXCLUDED.cursor_value, updated_at = now()",
        )
        .bind(name)
        .bind(value)
        .execute(&self.pool)
        .await
        {
            tracing::warn!(%error, cursor = name, "worker cursor store unavailable, kept in memory");
        }
        Ok(())
    }
}

/// Process-local cursor store (tests and narrow doubles).
#[derive(Default)]
pub struct InMemoryCursorStore {
    values: Mutex<BTreeMap<String, Option<String>>>,
}

impl InMemoryCursorStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl WorkerCursorStore for InMemoryCursorStore {
    async fn read(&self, name: &str) -> Result<Option<String>, WorkerError> {
        Ok(self.values.lock().get(name).cloned().flatten())
    }

    async fn write(&self, name: &str, value: Option<&str>) -> Result<(), WorkerError> {
        self.values
            .lock()
            .insert(name.to_owned(), value.map(str::to_owned));
        Ok(())
    }
}

/// `staffByRole` (`deadlines/common.ts:66-84`): active staff of the roles, at most `limit` per role.
pub async fn staff_by_role(
    conn: &mut PgConnection,
    roles: &[&str],
    exclude: &[uuid::Uuid],
    limit: i64,
) -> Result<Vec<uuid::Uuid>, WorkerError> {
    let roles: Vec<String> = roles.iter().map(|role| (*role).to_owned()).collect();
    let exclude: Vec<String> = exclude.iter().map(uuid::Uuid::to_string).collect();
    let rows = sqlx::query(
        "SELECT id FROM (
           SELECT id, created_at,
                  ROW_NUMBER() OVER (PARTITION BY role ORDER BY created_at ASC, id ASC) AS position
             FROM users
            WHERE status = 'ACTIVE' AND role::text = ANY($1::text[])
              AND NOT (id::text = ANY($2::text[]))
         ) ranked
         WHERE position <= $3 ORDER BY created_at ASC, id ASC",
    )
    .bind(&roles)
    .bind(&exclude)
    .bind(limit.max(1))
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("staff queue: {error}")))?;
    let mut staff = Vec::with_capacity(rows.len());
    for row in &rows {
        let id: uuid::Uuid = Row::try_get(row, "id")
            .map_err(|error| WorkerError::Failed(format!("staff queue: {error}")))?;
        staff.push(id);
    }
    Ok(staff)
}

/// One line, bounded: `sanitizeWorkerError` (`workerRuntime.ts:90-94`).
#[must_use]
pub fn sanitize_error_message(message: &str) -> String {
    let line = message.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = if line.is_empty() {
        "unknown error".to_owned()
    } else {
        line
    };
    if line.chars().count() > 300 {
        let truncated: String = line.chars().take(297).collect();
        format!("{truncated}...")
    } else {
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn test_pool() -> Option<PgPool> {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .ok()?;
        let attempt = async {
            PgPool::connect(&url)
                .await
                .map_err(|error| error.to_string())
        };
        match tokio::time::timeout(std::time::Duration::from_secs(2), attempt).await {
            Ok(Ok(pool)) => Some(pool),
            _ => {
                eprintln!("skip: PostgreSQL not reachable");
                None
            }
        }
    }

    #[tokio::test]
    async fn the_cursor_store_round_trips_in_the_database_when_available() {
        let Some(pool) = test_pool().await else {
            return;
        };
        let store = PgWorkerCursorStore::new(pool.clone());
        let name = format!("compliance-test-cursor-{}", uuid::Uuid::now_v7());
        store.write(&name, Some("2026-11-28")).await.expect("write");
        assert_eq!(
            store.read(&name).await.expect("read").as_deref(),
            Some("2026-11-28")
        );
        store.write(&name, None).await.expect("clear");
        assert_eq!(store.read(&name).await.expect("read"), None);
        let _ = sqlx::query("DELETE FROM worker_cursors WHERE name = $1")
            .bind(&name)
            .execute(&pool)
            .await;
    }

    #[test]
    fn refresh_policy_accepts_camel_and_snake_keys() {
        let policy = parse_kyb_refresh_policy(Some(&json!({
            "lowMonths": 12,
            "standard_months": 6,
            "expiryGraceDays": 10
        })));
        assert_eq!(policy.low_months, 12);
        assert_eq!(policy.standard_months, 6);
        assert_eq!(policy.expiry_grace_days, 10);
        assert_eq!(policy.high_months, 12);
        assert_eq!(policy.revalidation_due_days, 30);
        assert_eq!(parse_kyb_refresh_policy(None), DEFAULT_KYB_REFRESH_POLICY);
        assert_eq!(
            parse_kyb_refresh_policy(Some(&json!({"lowMonths": 0}))),
            DEFAULT_KYB_REFRESH_POLICY
        );
    }

    #[test]
    fn required_documents_follow_category_then_default_then_constant() {
        let setting = json!({
            "byCategory": {"RETAIL": ["TAX_CERTIFICATE"]},
            "default": ["COMMERCIAL_REGISTRY"]
        });
        assert_eq!(
            required_documents_from_setting(Some(&setting), Some("retail")),
            vec!["TAX_CERTIFICATE".to_owned()]
        );
        assert_eq!(
            required_documents_from_setting(Some(&setting), Some("other")),
            vec!["COMMERCIAL_REGISTRY".to_owned()]
        );
        assert_eq!(
            required_documents_from_setting(None, Some("retail")),
            DEFAULT_REQUIRED_KYB_DOCUMENTS
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn next_review_matches_javascript_month_overflow() {
        let from = NaiveDate::from_ymd_opt(2026, 1, 31)
            .expect("date")
            .and_hms_opt(9, 15, 0)
            .expect("time");
        let policy = KybRefreshPolicy {
            standard_months: 1,
            ..DEFAULT_KYB_REFRESH_POLICY
        };
        // JS: 2026-01-31 setUTCMonth(1) === 2026-03-03.
        assert_eq!(
            next_kyb_review_at(Some("STANDARD"), from, policy),
            NaiveDate::from_ymd_opt(2026, 3, 3)
                .expect("date")
                .and_hms_opt(9, 15, 0)
                .expect("time")
        );
        assert_eq!(
            next_kyb_review_at(Some("LOW"), from, policy),
            NaiveDate::from_ymd_opt(2029, 1, 31)
                .expect("date")
                .and_hms_opt(9, 15, 0)
                .expect("time")
        );
        assert_eq!(
            next_kyb_review_at(Some("HIGH"), from, policy),
            NaiveDate::from_ymd_opt(2027, 1, 31)
                .expect("date")
                .and_hms_opt(9, 15, 0)
                .expect("time")
        );
    }

    #[test]
    fn fixed_four_keeps_the_typescript_text_form() {
        assert_eq!(fixed4(Decimal::new(12345, 4)), "1.2345");
        assert_eq!(fixed4(Decimal::new(1, 0)), "1.0000");
        assert_eq!(fixed4(Decimal::ZERO), "0.0000");
        assert_eq!(
            Decimal::from_str("0.00005").map(fixed4).ok().as_deref(),
            Some("0.0001")
        );
        assert_eq!(
            fixed4(Decimal::from_str("-2.5000").expect("decimal")),
            "-2.5000"
        );
    }

    #[test]
    fn error_messages_are_one_bounded_line() {
        assert_eq!(sanitize_error_message(" a\n b "), "a b");
        assert_eq!(sanitize_error_message(""), "unknown error");
        assert_eq!(
            sanitize_error_message(&"x".repeat(400)).chars().count(),
            300
        );
    }

    #[test]
    fn day_difference_is_calendar_days() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 28).expect("date");
        assert_eq!(
            days_until_expiry(NaiveDate::from_ymd_opt(2026, 12, 5), today),
            Some(7)
        );
        assert_eq!(days_until_expiry(None, today), None);
    }
}
