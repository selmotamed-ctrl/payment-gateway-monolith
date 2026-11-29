//! Durable record of successful synthetic seed runs.
//!
//! Port of `core-back/prisma/syntheticSeeder/seedRunRegistry.ts`. A run is keyed by
//! `SYNTHETIC_SEED_KEY`; the marker is a `platform_settings` row (`scope = SYNTHETIC_SEED`) and is
//! written only after the post-seed audit passed. Failed or interrupted runs never write it, so
//! they are retried. A completed run under a *different* key in the same namespace blocks a second
//! history, because generated rows carry key-independent unique values (emails, names).

use chrono::NaiveDateTime;
use sqlx::{PgPool, Row as SqlRow};
use uuid::Uuid;

use crate::synthetic_seed::config::SyntheticSeedConfig;
use crate::synthetic_seed::context::truncate_millis;
use crate::synthetic_seed::error::SyntheticSeedError;

/// The settings scope of the registry.
pub const SYNTHETIC_SEED_SCOPE: &str = "SYNTHETIC_SEED";

/// The registry key of a seed key (`seedRunKey`).
#[must_use]
pub fn seed_run_key(seed_key: &str) -> String {
    format!("synthetic.seed.completed:{seed_key}")
}

/// A completed seed run.
#[derive(Debug, Clone, PartialEq)]
pub struct CompletedSeedRun {
    pub seed_key: String,
    pub namespace: String,
    pub profile: String,
    pub years_span: f64,
    pub completed_at: String,
    pub attempts: Option<u64>,
    pub journal_lines: Option<u64>,
    pub ledger_drift: Option<String>,
}

fn parse_completed(value: &serde_json::Value) -> Option<CompletedSeedRun> {
    let object = value.as_object()?;
    let seed_key = object.get("seedKey")?.as_str()?.to_string();
    Some(CompletedSeedRun {
        seed_key,
        namespace: object
            .get("namespace")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        profile: object
            .get("profile")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        years_span: object
            .get("yearsSpan")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or_default(),
        completed_at: object
            .get("completedAt")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        attempts: object.get("attempts").and_then(serde_json::Value::as_u64),
        journal_lines: object
            .get("journalLines")
            .and_then(serde_json::Value::as_u64),
        ledger_drift: object
            .get("ledgerDrift")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string),
    })
}

/// `findCompletedSeedRun`.
pub async fn find_completed_seed_run(
    pool: &PgPool,
    seed_key: &str,
) -> Result<Option<CompletedSeedRun>, SyntheticSeedError> {
    let row = sqlx::query(
        r#"SELECT value_json FROM platform_settings
           WHERE key = $1 AND scope = $2
           ORDER BY version DESC LIMIT 1"#,
    )
    .bind(seed_run_key(seed_key))
    .bind(SYNTHETIC_SEED_SCOPE)
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let value: serde_json::Value = row.try_get("value_json")?;
    Ok(parse_completed(&value))
}

/// `findOtherCompletedSeedRun`: a completed history under another key in the same namespace.
pub async fn find_other_completed_seed_run(
    pool: &PgPool,
    seed_key: &str,
    namespace: &str,
) -> Result<Option<CompletedSeedRun>, SyntheticSeedError> {
    let own = seed_run_key(seed_key);
    let rows = sqlx::query(
        r#"SELECT value_json FROM platform_settings
           WHERE scope = $1 AND key LIKE 'synthetic.seed.completed:%' AND key <> $2
           ORDER BY effective_from DESC"#,
    )
    .bind(SYNTHETIC_SEED_SCOPE)
    .bind(own)
    .fetch_all(pool)
    .await?;
    for row in &rows {
        let value: serde_json::Value = row.try_get("value_json")?;
        if let Some(run) = parse_completed(&value) {
            if run.namespace == namespace {
                return Ok(Some(run));
            }
        }
    }
    Ok(None)
}

/// `clearCompletedSeedRun`: deletes the marker for one seed key.
///
/// Only the registry row is removed; generated rows are untouched. A caller uses it to retry a
/// seed after an operator manually cleaned the data, or to prove the idempotency gate in a test.
pub async fn reset_completed_seed_run(
    pool: &PgPool,
    seed_key: &str,
) -> Result<bool, SyntheticSeedError> {
    let result = sqlx::query(
        r#"DELETE FROM platform_settings
           WHERE key = $1 AND scope = $2"#,
    )
    .bind(seed_run_key(seed_key))
    .bind(SYNTHETIC_SEED_SCOPE)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// `recordCompletedSeedRun`: upsert version 1 of the marker.
pub async fn record_completed_seed_run(
    pool: &PgPool,
    config: &SyntheticSeedConfig,
    attempts: u64,
    journal_lines: u64,
    ledger_drift: &str,
) -> Result<(), SyntheticSeedError> {
    let now = truncate_millis(chrono::Utc::now().naive_utc());
    let completed_at = format_iso(now);
    let value = serde_json::json!({
        "seedKey": config.seed_key,
        "namespace": config.namespace,
        "profile": config.profile.as_str(),
        "yearsSpan": config.volumes.years_span,
        "completedAt": completed_at,
        "attempts": attempts,
        "journalLines": journal_lines,
        "ledgerDrift": ledger_drift,
    });
    sqlx::query(
        r#"INSERT INTO platform_settings
             (id, created_at, updated_at, key, scope, value_json, version, source, effective_from)
           VALUES ($1, now(), now(), $2, $3, $4, 1, 'SEED', now())
           ON CONFLICT (key, scope, version) DO UPDATE
             SET value_json = EXCLUDED.value_json, updated_at = now(),
                 effective_from = EXCLUDED.effective_from"#,
    )
    .bind(Uuid::now_v7())
    .bind(seed_run_key(&config.seed_key))
    .bind(SYNTHETIC_SEED_SCOPE)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

/// Formats a naive UTC timestamp the way `Date#toISOString` does.
#[must_use]
pub fn format_iso(value: NaiveDateTime) -> String {
    value.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_key_is_stable() {
        assert_eq!(seed_run_key("libya"), "synthetic.seed.completed:libya");
    }

    #[test]
    fn completed_run_parses_the_typescript_shape() {
        let value = serde_json::json!({
            "seedKey": "k",
            "namespace": "synthv1",
            "profile": "COMPACT",
            "yearsSpan": 3.5,
            "completedAt": "2026-11-28T10:00:00.000Z",
            "attempts": 10,
            "journalLines": 20,
            "ledgerDrift": "0.0000"
        });
        let run = parse_completed(&value).expect("run");
        assert_eq!(run.seed_key, "k");
        assert_eq!(run.attempts, Some(10));
        assert_eq!(run.ledger_drift.as_deref(), Some("0.0000"));
        assert!(parse_completed(&serde_json::json!({"nope": true})).is_none());
    }

    #[test]
    fn iso_format_has_three_fraction_digits() {
        let value = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(10, 0, 0))
            .expect("date");
        assert_eq!(format_iso(value), "2026-11-28T10:00:00.000Z");
    }
}
