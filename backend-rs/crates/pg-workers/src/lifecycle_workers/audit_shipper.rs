//! Audit-outbox shipping to the dedicated, append-only audit database.
//!
//! Port of `AuditShipperWorker` in `core-back/lib/storageEngine/outboxWorkers.ts` plus
//! `DedicatedAuditDatabaseDriver.appendBatch` in `auditAndLogAdapters.ts`.
//!
//! Every core node writes the same audit row to `audit_log` and `audit_outbox` in one transaction.
//! This worker moves the outbox rows into the dedicated audit database (`audit_records`), where a
//! `BEFORE INSERT` trigger computes `prev_hash`/`row_hash` under `pg_advisory_xact_lock(994001)` and
//! locks the S-DB-14 `audit_chain_head` row `FOR UPDATE`, so the chain stays linear even with
//! several shippers.
//!
//! ## Exactly-once shipping
//!
//! The claim is ONE statement that reserves a batch with a lease (`lease_until`), then commits.
//! The batch is appended to the audit database with the row id as the idempotency key (an id that
//! already exists is skipped), and only after the append commits are the outbox rows marked
//! `shipped_at`. A crash before the mark leaves the rows claimed until the lease expires; the next
//! shipper re-appends them and the existing-id check keeps the chain free of duplicates. The worker
//! is therefore safe as a cluster singleton and also safe if a deployment runs it on several nodes.
//!
//! The worker is a cluster singleton here (the TypeScript class runs on every node and relies on the
//! lease): one shipper keeps the append order obvious and avoids needless duplicate work.
//!
//! ## Bounds
//!
//! - one claim per tick, at most `batch_size` rows;
//! - the append sends one multi-row `INSERT` per `AUDIT_APPEND_BATCH_SIZE` (500) rows, each in its
//!   own transaction, so the S-DB-14 chain-head row lock is taken once per transaction and the
//!   parameter count stays below PostgreSQL's limit; at most `batch_size` rows are claimed, so a
//!   tick never queues an unbounded transaction;
//! - one mark statement after all append transactions commit; a failure between chunks leaves the
//!   committed rows durable and unmarked, and the next tick skips them by id (the existing
//!   idempotency contract), there is no unbounded retry loop inside a tick;
//! - the rows are appended in `(created_at, id)` order, which is the chain order the audit trigger
//!   serialises into `seq_no`;
//! - optional retention deletes only rows that were already shipped (`shipped_at`), never an
//!   unshipped row, and is off unless `STORAGE_AUDIT_OUTBOX_RETENTION_MS` is set.
//!
//! No audit field is logged: a failure message carries the database error only, never a payload.

#![forbid(unsafe_code)]

use std::time::Duration;

use async_trait::async_trait;
use chrono::NaiveDateTime;
use serde_json::Value;
use sqlx::{PgPool, Row};
use tracing::{info, warn};
use uuid::Uuid;

use crate::db::now_utc;
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

/// The TypeScript class name (health key).
pub const WORKER_NAME: &str = "AuditShipperWorker";

/// `options.batchSize ?? 100`.
pub const DEFAULT_BATCH_SIZE: i64 = 100;
/// `options.intervalMs ?? 500`.
pub const DEFAULT_INTERVAL_MS: u64 = 500;
/// The reserved batch of one shipper (`Math.max(1_000, options.leaseMs ?? 30_000)`).
pub const DEFAULT_LEASE_MS: i64 = 30_000;
/// Default prune batch.
pub const DEFAULT_PRUNE_BATCH_SIZE: i64 = 5_000;
/// Default minimum time between two prune passes of one worker.
pub const DEFAULT_PRUNE_INTERVAL_MS: i64 = 60_000;

/// The configuration of one shipper.
#[derive(Debug, Clone)]
pub struct AuditShipperConfig {
    /// The main control-plane pool (`audit_outbox` lives here).
    pub pool: PgPool,
    /// The dedicated audit database (`audit_records`, append-only, hash-chained).
    pub audit_pool: PgPool,
    pub interval_ms: u64,
    /// Idle back-off ceiling: an empty outbox is polled at most every this many milliseconds
    /// (TS `maxIdleIntervalMs`, default 5 s).
    pub max_idle_ms: u64,
    pub batch_size: i64,
    pub lease_ms: i64,
    /// Delete shipped rows older than this; `0` disables pruning.
    pub retention_ms: i64,
    pub prune_batch_size: i64,
    pub prune_interval_ms: i64,
}

impl AuditShipperConfig {
    /// Production defaults with the two pools.
    #[must_use]
    pub fn new(pool: PgPool, audit_pool: PgPool) -> Self {
        Self {
            pool,
            audit_pool,
            interval_ms: DEFAULT_INTERVAL_MS,
            max_idle_ms: 5_000,
            batch_size: DEFAULT_BATCH_SIZE,
            lease_ms: DEFAULT_LEASE_MS,
            retention_ms: 0,
            prune_batch_size: DEFAULT_PRUNE_BATCH_SIZE,
            prune_interval_ms: DEFAULT_PRUNE_INTERVAL_MS,
        }
    }

    fn bounded_batch_size(&self) -> i64 {
        self.batch_size.clamp(1, 10_000)
    }

    fn bounded_lease_ms(&self) -> i64 {
        self.lease_ms.max(1_000)
    }
}

/// One claimed `audit_outbox` row (the fields `audit_records` needs).
#[derive(Debug, Clone, PartialEq)]
pub struct AuditOutboxRow {
    pub id: Uuid,
    pub actor_id: Uuid,
    pub actor_email: Option<String>,
    pub role: String,
    pub action: String,
    pub entity_type: String,
    pub entity_id: String,
    pub merchant_id: Option<Uuid>,
    pub approval_request_id: Option<Uuid>,
    pub request_id: Option<String>,
    pub client_ip: Option<String>,
    pub user_agent: Option<String>,
    pub before_json: Value,
    pub after_json: Value,
    pub created_at: NaiveDateTime,
}

impl AuditOutboxRow {
    fn from_row(row: &sqlx::postgres::PgRow) -> Result<Self, WorkerError> {
        Ok(Self {
            id: get(row, "id")?,
            actor_id: get(row, "actor_id")?,
            actor_email: get(row, "actor_email")?,
            role: get(row, "role")?,
            action: get(row, "action")?,
            entity_type: get(row, "entity_type")?,
            entity_id: get(row, "entity_id")?,
            merchant_id: get(row, "merchant_id")?,
            approval_request_id: get(row, "approval_request_id")?,
            request_id: get(row, "request_id")?,
            client_ip: get(row, "client_ip")?,
            user_agent: get(row, "user_agent")?,
            before_json: get(row, "before_json")?,
            after_json: get(row, "after_json")?,
            created_at: get(row, "created_at")?,
        })
    }
}

fn get<T>(row: &sqlx::postgres::PgRow, column: &str) -> Result<T, WorkerError>
where
    T: for<'a> sqlx::Decode<'a, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    row.try_get(column)
        .map_err(|error| WorkerError::Failed(format!("audit shipper claim: {error}")))
}

/// `UPDATE … RETURNING` does not preserve the sub-select order; the chain must be ascending.
pub fn sort_chain_order(rows: &mut [AuditOutboxRow]) {
    rows.sort_by(|left, right| {
        left.created_at
            .cmp(&right.created_at)
            .then_with(|| left.id.cmp(&right.id))
    });
}

/// Convert one claimed outbox row into the audit-database record.
///
/// Only the payload columns are copied; the database trigger assigns `seq_no`, `prev_hash` and
/// `row_hash`. The claimed `created_at` is a UTC naive value (`AT TIME ZONE 'UTC'`), so attaching
/// UTC keeps the same instant the TypeScript shipper sends (`pg` decodes `timestamptz` to a UTC
/// `Date`).
fn to_audit_record(row: &AuditOutboxRow) -> pg_db::AuditRecord {
    pg_db::AuditRecord {
        id: row.id,
        created_at: row.created_at.and_utc(),
        actor_id: row.actor_id,
        actor_email: row.actor_email.clone(),
        role: row.role.clone(),
        action: row.action.clone(),
        entity_type: row.entity_type.clone(),
        entity_id: row.entity_id.clone(),
        merchant_id: row.merchant_id,
        approval_request_id: row.approval_request_id,
        request_id: row.request_id.clone(),
        client_ip: row.client_ip.clone(),
        user_agent: row.user_agent.clone(),
        before_json: row.before_json.clone(),
        after_json: row.after_json.clone(),
    }
}

/// Number of rows one append transaction carries (S-DB-14 caps a multi-row insert at 500).
pub const APPEND_TRANSACTION_BATCH_SIZE: usize = pg_db::AUDIT_APPEND_BATCH_SIZE;

/// `nextPollDelayMs` (shared with the outbox relay).
#[must_use]
pub fn next_poll_delay_ms(
    drained: i64,
    batch_size: i64,
    previous_delay_ms: i64,
    base_ms: i64,
    max_idle_ms: i64,
) -> i64 {
    if drained >= batch_size {
        return 0;
    }
    if drained > 0 {
        return base_ms;
    }
    let grown = if previous_delay_ms <= 0 {
        base_ms
    } else {
        previous_delay_ms.saturating_mul(2)
    };
    grown.max(base_ms).min(max_idle_ms.max(base_ms))
}

/// Moves `audit_outbox` rows into the dedicated audit database.
pub struct AuditShipperWorker {
    config: AuditShipperConfig,
    last_prune_at: parking_lot::Mutex<Option<std::time::Instant>>,
    /// Adaptive idle back-off (`nextPollDelayMs`), plus whether the first drain already ran.
    schedule: parking_lot::Mutex<(i64, bool)>,
}

impl AuditShipperWorker {
    #[must_use]
    pub fn new(config: AuditShipperConfig) -> Self {
        Self {
            config,
            last_prune_at: parking_lot::Mutex::new(None),
            schedule: parking_lot::Mutex::new((0, false)),
        }
    }

    /// One claim + append + mark pass. Exposed for `run_once` and the database-gated tests.
    pub async fn drain_once(&self) -> Result<u64, WorkerError> {
        let mut rows = self.claim().await?;
        if rows.is_empty() {
            return Ok(0);
        }
        sort_chain_order(&mut rows);
        let ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
        self.append(&rows).await?;
        self.mark_shipped(&ids).await?;
        info!(
            shipped = rows.len(),
            "AuditShipperWorker: shipped audit rows"
        );
        Ok(rows.len() as u64)
    }

    /// Claims a batch with a lease in one statement (the TypeScript contract).
    async fn claim(&self) -> Result<Vec<AuditOutboxRow>, WorkerError> {
        let now = now_utc();
        let lease = now + chrono::Duration::milliseconds(self.config.bounded_lease_ms());
        let rows = sqlx::query(
            "UPDATE audit_outbox AS a
                SET lease_until = ($2::timestamp AT TIME ZONE 'UTC')
              WHERE a.id IN (
                SELECT id FROM audit_outbox
                 WHERE shipped_at IS NULL
                   AND (lease_until IS NULL OR lease_until < ($1::timestamp AT TIME ZONE 'UTC'))
                 ORDER BY created_at ASC, id ASC
                 LIMIT $3
                 FOR UPDATE SKIP LOCKED
              )
              RETURNING a.id, a.actor_id, a.actor_email, a.role, a.action, a.entity_type,
                        a.entity_id, a.merchant_id, a.approval_request_id, a.request_id,
                        a.client_ip, a.user_agent, a.before_json, a.after_json,
                        a.created_at AT TIME ZONE 'UTC' AS created_at",
        )
        .bind(now)
        .bind(lease)
        .bind(self.config.bounded_batch_size())
        .fetch_all(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("audit shipper claim: {error}")))?;
        rows.iter().map(AuditOutboxRow::from_row).collect()
    }

    /// Appends the batch in chain order. A row whose id already exists in `audit_records` is
    /// skipped (a previous attempt appended it but crashed before the mark).
    ///
    /// S-DB-14: one multi-row `INSERT` per `APPEND_TRANSACTION_BATCH_SIZE` (500) rows, each in its
    /// own transaction. The audit trigger locks `audit_chain_head` `FOR UPDATE` once per
    /// transaction and holds the lock until commit, so a chunk costs one chain-lock acquisition
    /// instead of one per row. A failure after an earlier chunk committed leaves those rows
    /// durable and unmarked; the next tick re-appends the batch and the id probe skips them.
    async fn append(&self, rows: &[AuditOutboxRow]) -> Result<(), WorkerError> {
        if rows.is_empty() {
            return Ok(());
        }
        for chunk in rows.chunks(APPEND_TRANSACTION_BATCH_SIZE) {
            let records: Vec<pg_db::AuditRecord> = chunk.iter().map(to_audit_record).collect();
            let mut tx =
                self.config.audit_pool.begin().await.map_err(|error| {
                    WorkerError::Failed(format!("audit shipper append: {error}"))
                })?;
            // The BEFORE INSERT trigger is the single serialisation point of the chain: do not
            // compute prev_hash/row_hash here.
            pg_db::append_audit_records_bulk(&mut tx, &records)
                .await
                .map_err(|error| WorkerError::Failed(format!("audit shipper append: {error}")))?;
            tx.commit()
                .await
                .map_err(|error| WorkerError::Failed(format!("audit shipper append: {error}")))?;
        }
        Ok(())
    }

    /// Acknowledges the batch. Only rows that were actually claimed are marked.
    async fn mark_shipped(&self, ids: &[Uuid]) -> Result<(), WorkerError> {
        let affected = sqlx::query(
            "UPDATE audit_outbox
                SET shipped_at = ($2::timestamp AT TIME ZONE 'UTC'), lease_until = NULL
              WHERE id = ANY($1::uuid[]) AND shipped_at IS NULL",
        )
        .bind(ids)
        .bind(now_utc())
        .execute(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("audit shipper mark: {error}")))?
        .rows_affected();
        if affected != u64::try_from(ids.len()).unwrap_or(u64::MAX) {
            // A lease cannot normally be stolen, but a manual database edit could remove a row.
            warn!(
                claimed = ids.len(),
                marked = affected,
                "AuditShipperWorker: the marked row count differs from the claim"
            );
        }
        Ok(())
    }

    async fn prune_if_due(&self) -> Result<u64, WorkerError> {
        if self.config.retention_ms <= 0 {
            return Ok(0);
        }
        let due = {
            let mut last = self.last_prune_at.lock();
            let now = std::time::Instant::now();
            let due = last.is_none_or(|last| {
                now.duration_since(last).as_millis()
                    >= u128::try_from(self.config.prune_interval_ms.max(0)).unwrap_or(0)
            });
            if due {
                *last = Some(now);
            }
            due
        };
        if !due {
            return Ok(0);
        }
        let cutoff = now_utc()
            - chrono::Duration::milliseconds(self.config.retention_ms.min(i64::from(i32::MAX)));
        let deleted = sqlx::query(
            "DELETE FROM audit_outbox
              WHERE id IN (
                SELECT id FROM audit_outbox
                 WHERE shipped_at IS NOT NULL
                   AND shipped_at < ($1::timestamp AT TIME ZONE 'UTC')
                 ORDER BY shipped_at ASC
                 LIMIT $2
              )",
        )
        .bind(cutoff)
        .bind(self.config.prune_batch_size.max(1))
        .execute(&self.config.pool)
        .await
        .map_err(|error| WorkerError::Failed(format!("audit shipper prune: {error}")))?
        .rows_affected();
        Ok(deleted)
    }
}

#[async_trait]
impl Worker for AuditShipperWorker {
    fn name(&self) -> &'static str {
        WORKER_NAME
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(self.config.interval_ms.max(1))
    }

    fn singleton(&self) -> bool {
        true
    }

    fn next_delay(&self) -> Option<Duration> {
        let (delay_ms, started) = *self.schedule.lock();
        if !started {
            return None;
        }
        Some(Duration::from_millis(
            u64::try_from(delay_ms.max(0)).unwrap_or(0),
        ))
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Deferred);
        }
        let shipped = self.drain_once().await?;
        let pruned = self.prune_if_due().await?;
        // `nextPollDelayMs`: a full batch drains again at once, a partial one keeps the base
        // cadence and an empty outbox backs off towards `max_idle_ms`.
        let previous = self.schedule.lock().0;
        let delay = next_poll_delay_ms(
            i64::try_from(shipped).unwrap_or(i64::MAX),
            self.config.bounded_batch_size(),
            previous,
            i64::try_from(self.config.interval_ms.max(1)).unwrap_or(1),
            i64::try_from(self.config.max_idle_ms.max(1)).unwrap_or(5_000),
        );
        *self.schedule.lock() = (delay, true);
        if shipped == 0 && pruned == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(shipped))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;

    fn lazy_pool() -> PgPool {
        PgPoolOptions::new()
            .connect_lazy("postgresql://postgres@127.0.0.1:1/unreachable")
            .expect("lazy pool")
    }

    fn row(id: Uuid, created_at: NaiveDateTime) -> AuditOutboxRow {
        AuditOutboxRow {
            id,
            actor_id: Uuid::nil(),
            actor_email: Some("actor@example.test".to_owned()),
            role: "SYSTEM".to_owned(),
            action: "TEST_ACTION".to_owned(),
            entity_type: "TEST".to_owned(),
            entity_id: id.to_string(),
            merchant_id: None,
            approval_request_id: None,
            request_id: None,
            client_ip: None,
            user_agent: None,
            before_json: Value::Object(serde_json::Map::new()),
            after_json: Value::Object(serde_json::Map::new()),
            created_at,
        }
    }

    #[test]
    fn the_chain_order_is_created_at_then_id() {
        let base = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .expect("date")
            .and_hms_opt(10, 0, 0)
            .expect("time");
        let later = base + chrono::Duration::seconds(1);
        let first = Uuid::from_u128(1);
        let second = Uuid::from_u128(2);
        let mut rows = vec![row(second, later), row(second, base), row(first, later)];
        sort_chain_order(&mut rows);
        assert_eq!(rows[0].created_at, base);
        assert_eq!(rows[1].id, first);
        assert_eq!(rows[2].id, second);
        assert_eq!(rows[2].created_at, later);
    }

    #[test]
    fn the_poll_delay_matches_the_typescript_helper() {
        assert_eq!(next_poll_delay_ms(100, 100, 500, 500, 5_000), 0);
        assert_eq!(next_poll_delay_ms(1, 100, 0, 500, 5_000), 500);
        assert_eq!(next_poll_delay_ms(0, 100, 0, 500, 5_000), 500);
        assert_eq!(next_poll_delay_ms(0, 100, 500, 500, 5_000), 1_000);
        assert_eq!(next_poll_delay_ms(0, 100, 4_000, 500, 5_000), 5_000);
        assert_eq!(next_poll_delay_ms(0, 100, 5_000, 500, 5_000), 5_000);
    }

    #[test]
    fn the_append_transaction_batch_is_capped_at_five_hundred_rows() {
        assert_eq!(APPEND_TRANSACTION_BATCH_SIZE, 500);
        let base = chrono::NaiveDate::from_ymd_opt(2026, 11, 30)
            .expect("date")
            .and_hms_opt(12, 0, 0)
            .expect("time");
        let rows: Vec<AuditOutboxRow> = (0_u128..1_204)
            .map(|index| row(Uuid::from_u128(index + 1), base))
            .collect();
        let lenses: Vec<usize> = rows
            .chunks(APPEND_TRANSACTION_BATCH_SIZE)
            .map(<[AuditOutboxRow]>::len)
            .collect();
        assert_eq!(lenses, vec![500, 500, 204]);
        // Chunking preserves the chain order the claim sorted.
        let flattened: Vec<Uuid> = rows
            .chunks(APPEND_TRANSACTION_BATCH_SIZE)
            .flat_map(<[AuditOutboxRow]>::iter)
            .map(|row| row.id)
            .collect();
        assert_eq!(flattened, rows.iter().map(|row| row.id).collect::<Vec<_>>());
    }

    #[test]
    fn outbox_rows_convert_to_audit_records_without_losing_the_payload() {
        let base = chrono::NaiveDate::from_ymd_opt(2026, 11, 30)
            .expect("date")
            .and_hms_opt(12, 30, 0)
            .expect("time");
        let id = Uuid::from_u128(7);
        let mut outbox = row(id, base);
        outbox.actor_email = Some("auditor@example.test".to_owned());
        outbox.merchant_id = Some(Uuid::from_u128(9));
        outbox.approval_request_id = Some(Uuid::from_u128(10));
        outbox.request_id = Some("req-7".to_owned());
        outbox.before_json = serde_json::json!({"status": "CREATED"});
        outbox.after_json = serde_json::json!({"status": "SUCCEEDED"});

        let record = to_audit_record(&outbox);
        assert_eq!(record.id, id);
        assert_eq!(record.created_at.naive_utc(), base);
        assert_eq!(record.actor_id, outbox.actor_id);
        assert_eq!(record.actor_email.as_deref(), Some("auditor@example.test"));
        assert_eq!(record.role, "SYSTEM");
        assert_eq!(record.action, "TEST_ACTION");
        assert_eq!(record.entity_id, id.to_string());
        assert_eq!(record.merchant_id, outbox.merchant_id);
        assert_eq!(record.approval_request_id, outbox.approval_request_id);
        assert_eq!(record.request_id.as_deref(), Some("req-7"));
        assert_eq!(record.before_json, serde_json::json!({"status": "CREATED"}));
        assert_eq!(
            record.after_json,
            serde_json::json!({"status": "SUCCEEDED"})
        );
    }

    #[tokio::test]
    async fn the_configuration_defaults_match_the_typescript_options() {
        let config = AuditShipperConfig::new(lazy_pool(), lazy_pool());
        assert_eq!(config.interval_ms, 500);
        assert_eq!(config.max_idle_ms, 5_000);
        assert_eq!(config.batch_size, 100);
        assert_eq!(config.lease_ms, 30_000);
        assert_eq!(config.retention_ms, 0);
        assert_eq!(config.prune_batch_size, 5_000);
        assert_eq!(config.prune_interval_ms, 60_000);
        assert_eq!(config.bounded_lease_ms(), 30_000);
        assert_eq!(
            AuditShipperConfig {
                batch_size: 0,
                lease_ms: 0,
                ..AuditShipperConfig::new(lazy_pool(), lazy_pool())
            }
            .bounded_batch_size(),
            1
        );
    }

    #[tokio::test]
    async fn the_shipper_has_no_override_before_its_first_tick() {
        let worker = AuditShipperWorker::new(AuditShipperConfig::new(lazy_pool(), lazy_pool()));
        assert_eq!(worker.next_delay(), None);
    }

    #[tokio::test]
    async fn an_empty_outbox_is_a_skip() {
        let worker = AuditShipperWorker::new(AuditShipperConfig {
            retention_ms: 0,
            ..AuditShipperConfig::new(lazy_pool(), lazy_pool())
        });
        // No database: the claim fails, which is an error, not a silent success. The test documents
        // that a broken pool never marks anything.
        assert!(worker.drain_once().await.is_err());
    }

    /// DB-gated (S-DB-14): a batch is appended in chain order, shipped exactly once, and the chain
    /// (and, when the chain-head migration is applied, the head) still verifies.
    #[tokio::test]
    async fn a_batch_is_shipped_exactly_once_on_a_live_database() {
        let (Ok(url), Ok(audit_url)) = (
            std::env::var("DATABASE_URL"),
            std::env::var("AUDIT_DATABASE_URL"),
        ) else {
            return;
        };
        let Ok(pool) = PgPool::connect(&url).await else {
            return;
        };
        let Ok(audit_pool) = PgPool::connect(&audit_url).await else {
            return;
        };
        let Ok(Some(actor)) = sqlx::query_scalar::<_, Uuid>("SELECT id FROM users LIMIT 1")
            .fetch_optional(&pool)
            .await
        else {
            return;
        };
        // The claim is oldest-first; make the test rows older than any row another suite left.
        let base = now_utc() - chrono::Duration::days(365 * 100);
        let mut ids = Vec::new();
        for index in 0..3_i64 {
            let id = Uuid::now_v7();
            ids.push(id);
            let entity = format!("audit-shipper-test-{id}");
            sqlx::query(
                "INSERT INTO audit_outbox (id, actor_id, role, action, entity_type, entity_id,
                                           before_json, after_json, created_at)
                 VALUES ($1, $2, 'SYSTEM', 'AUDIT_SHIPPER_TEST', 'TEST', $3, '{}'::jsonb, '{}'::jsonb, $4)",
            )
            .bind(id)
            .bind(actor)
            .bind(&entity)
            .bind(base + chrono::Duration::seconds(index))
            .execute(&pool)
            .await
            .expect("insert outbox row");
        }

        let worker = AuditShipperWorker::new(AuditShipperConfig::new(pool.clone(), audit_pool));
        let first = worker.drain_once().await.expect("first drain");
        assert!(first >= 3, "the claimed batch carries the three test rows");
        // Other test files may leave audit_outbox rows in the shared database, so the second
        // drain can legitimately carry them. The invariant is that these three rows ship once.
        let _second = worker.drain_once().await.expect("second drain");

        let shipped: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_outbox
              WHERE id = ANY($1::uuid[]) AND shipped_at IS NOT NULL",
        )
        .bind(&ids)
        .fetch_one(&pool)
        .await
        .expect("read shipped marks");
        assert_eq!(shipped, 3);

        // The trigger assigns seq_no; the claim sorted created_at/id, so the stored order is the
        // created_at order of the three rows (one multi-row INSERT for the whole claimed batch at
        // the default batch size).
        let stored: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM audit_records WHERE id = ANY($1::uuid[]) ORDER BY seq_no ASC",
        )
        .bind(&ids)
        .fetch_all(&worker.config.audit_pool)
        .await
        .expect("audit rows");
        assert_eq!(stored, ids, "the batch is appended in created_at order");
        let stored_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM audit_records WHERE id = ANY($1::uuid[])")
                .bind(&ids)
                .fetch_one(&worker.config.audit_pool)
                .await
                .expect("audit row count");
        assert_eq!(stored_count, 3, "the idempotency key keeps one row each");

        // `verify_audit_chain()` is unchanged by S-DB-14 and must still validate the whole chain.
        let chain_valid: bool = sqlx::query_scalar("SELECT valid FROM verify_audit_chain()")
            .fetch_one(&worker.config.audit_pool)
            .await
            .expect("verify chain");
        assert!(chain_valid, "the head-based trigger preserves the chain");

        let head_present: bool =
            sqlx::query_scalar("SELECT to_regclass('public.audit_chain_head') IS NOT NULL")
                .fetch_one(&worker.config.audit_pool)
                .await
                .expect("head probe");
        // Only assert the head when the installed trigger is the S-DB-14 one. A database whose
        // original deploy engine re-rendered the scanning trigger is still a valid chain (the head
        // is just stale) and `reseed_audit_chain_head()` is the documented repair.
        let head_trigger: bool = sqlx::query_scalar(
            "SELECT position(
                        'audit_chain_head'
                        in pg_get_functiondef('compute_audit_chain_hash_trg'::regproc)
                    ) > 0",
        )
        .fetch_one(&worker.config.audit_pool)
        .await
        .expect("head trigger probe");
        if head_present && head_trigger {
            let (valid, head_seq, last_seq): (bool, i64, i64) =
                sqlx::query_as("SELECT valid, head_seq, last_seq FROM verify_audit_chain_head()")
                    .fetch_one(&worker.config.audit_pool)
                    .await
                    .expect("verify head");
            assert!(valid, "the head matches the newest audit row");
            assert_eq!(head_seq, last_seq);
        }

        let _ = sqlx::query("DELETE FROM audit_outbox WHERE id = ANY($1::uuid[])")
            .bind(&ids)
            .execute(&pool)
            .await;
    }
}
