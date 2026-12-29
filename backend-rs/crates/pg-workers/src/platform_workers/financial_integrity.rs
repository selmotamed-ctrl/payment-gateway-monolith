//! Automated, incremental financial integrity monitoring worker (§20).
//!
//! Runs on a leader-elected singleton tick with a durable cursor in `worker_cursors` and a
//! commit-safe lookback window so late-committing transactions are never skipped. Findings are
//! upserted idempotently into `financial_integrity_findings`, and new `P0` findings open a keyed
//! `MISMATCH` operator case. This worker is strictly read/detect/alert — it never modifies
//! balances, journals, or shard projections.

#![forbid(unsafe_code)]

use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pg_ledger::integrity::{persist_audit_run, run_read_only_audit, AuditFilter, AuditMode};
use sqlx::PgPool;
use tracing::{info, warn};

use crate::cases::{raise_keyed_case, CaseKind, KeyedCaseInput, MonitorPriority};
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

pub const FINANCIAL_INTEGRITY_CURSOR: &str = "financial_integrity_audit";

/// Commit-safe lookback overlap so transactions that started before the previous cutoff and
/// committed after it are re-checked on the next tick.
const LOOKBACK_MINUTES: i64 = 15;

#[derive(Debug, Clone)]
pub struct FinancialIntegrityConfig {
    pub interval_ms: u64,
    pub batch_limit: i64,
    pub execution_plane: String,
    pub enabled: bool,
}

impl Default for FinancialIntegrityConfig {
    fn default() -> Self {
        Self {
            interval_ms: 120_000,
            batch_limit: 500,
            execution_plane: "LIVE".to_owned(),
            enabled: true,
        }
    }
}

pub struct FinancialIntegrityWorker {
    pool: PgPool,
    config: FinancialIntegrityConfig,
}

impl FinancialIntegrityWorker {
    #[must_use]
    pub fn new(pool: PgPool, config: FinancialIntegrityConfig) -> Self {
        Self { pool, config }
    }

    pub async fn tick_once(&self) -> Result<u64, WorkerError> {
        if !self.config.enabled {
            return Ok(0);
        }
        let prev_cursor: Option<String> =
            sqlx::query_scalar("SELECT cursor_value FROM worker_cursors WHERE name = $1")
                .bind(FINANCIAL_INTEGRITY_CURSOR)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| WorkerError::Failed(format!("financial integrity cursor read: {e}")))?
                .flatten();

        let from: Option<DateTime<Utc>> = prev_cursor
            .as_deref()
            .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
            .map(|dt| dt.with_timezone(&Utc) - chrono::Duration::minutes(LOOKBACK_MINUTES));

        let filter = AuditFilter {
            execution_plane: self.config.execution_plane.clone(),
            mode: Some(AuditMode::Incremental),
            from,
            limit: Some(self.config.batch_limit),
            ..AuditFilter::default()
        };

        let report = run_read_only_audit(&self.pool, &filter)
            .await
            .map_err(|e| WorkerError::Failed(format!("financial integrity audit: {e}")))?;

        persist_audit_run(&self.pool, &report, None)
            .await
            .map_err(|e| WorkerError::Failed(format!("financial integrity persist: {e}")))?;

        // Open keyed P0 operator cases for critical findings (idempotent on subject_key).
        let mut critical_opened = 0u64;
        for f in &report.findings {
            if f.severity != "P0" {
                continue;
            }
            let summary = format!(
                "{} detected on {} ({})",
                f.code,
                f.source_reference
                    .as_deref()
                    .or(f.source_entity_id.as_deref())
                    .unwrap_or("unknown"),
                f.remediation_category
            );
            let mut tx =
                self.pool.begin().await.map_err(|e| {
                    WorkerError::Failed(format!("financial integrity case tx: {e}"))
                })?;
            let _ = raise_keyed_case(
                &mut tx,
                &KeyedCaseInput {
                    kind: CaseKind::Mismatch,
                    priority: MonitorPriority::P1,
                    subject_key: &format!("fi:{}", f.finding_key),
                    attempt_id: (f.source_entity_type == "PAYMENT_ATTEMPT")
                        .then_some(f.source_entity_id.as_deref())
                        .flatten()
                        .and_then(|s| uuid::Uuid::parse_str(s).ok()),
                    reconciliation_item_id: None,
                    notes: &summary,
                    sla_hours: 4,
                    now: Utc::now().naive_utc(),
                    dedupe_on_attempt: false,
                    title: Some(&f.code),
                },
            )
            .await;
            tx.commit().await.map_err(|e| {
                WorkerError::Failed(format!("financial integrity case commit: {e}"))
            })?;
            critical_opened += 1;
        }

        // Advance cursor atomically to the snapshot cutoff so no late-committed rows are lost.
        sqlx::query(
            "INSERT INTO worker_cursors (name, cursor_value, updated_at)
             VALUES ($1, $2, now())
             ON CONFLICT (name) DO UPDATE SET cursor_value = EXCLUDED.cursor_value, updated_at = now()",
        )
        .bind(FINANCIAL_INTEGRITY_CURSOR)
        .bind(report.cutoff_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| WorkerError::Failed(format!("financial integrity cursor write: {e}")))?;

        if critical_opened > 0 {
            warn!(
                run_id = %report.run_id,
                plane = %report.execution_plane,
                payments = report.payments_checked,
                findings = report.findings.len(),
                critical = critical_opened,
                "financial integrity worker detected critical findings"
            );
        } else {
            info!(
                run_id = %report.run_id,
                plane = %report.execution_plane,
                payments = report.payments_checked,
                findings = report.findings.len(),
                "financial integrity incremental audit completed"
            );
        }
        Ok(report.payments_checked + report.shards_checked)
    }
}

#[async_trait]
impl Worker for FinancialIntegrityWorker {
    fn name(&self) -> &'static str {
        "FinancialIntegrity"
    }

    fn leader_key(&self) -> &'static str {
        "FinancialIntegrityWorker"
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(self.config.interval_ms.max(10_000))
    }

    fn singleton(&self) -> bool {
        true
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() || !self.config.enabled {
            return Ok(WorkerOutcome::Deferred);
        }
        let processed = self.tick_once().await?;
        if processed == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(processed))
        }
    }
}
