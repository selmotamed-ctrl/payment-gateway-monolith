//! Audit append: the dedicated audit database (`audit_records`) and the audit hash-chain probe.
//!
//! Port of `core-back/lib/storageEngine/auditAndLogAdapters.ts`
//! (`DedicatedAuditDatabaseDriver.appendBatch`) and the deploy provisioner's chain trigger.
//!
//! `prev_hash`/`row_hash`/`seq_no` are computed **by the database** inside
//! `pg_advisory_xact_lock(994001)` (`auditAndLogDbProvisioner.ts`), so every core node appends
//! through the same serialization point and the chain stays linear. This module therefore never
//! hashes a row itself: it inserts the payload columns and returns the values the trigger assigned.
//!
//! S-DB-14 (`db/audit/migrations/20261130140000_audit_chain_head`) replaced the per-row table scan
//! with a single `audit_chain_head` row held `FOR UPDATE` until commit. [`append_audit_records_bulk`]
//! is the worker-facing append: it sends one multi-row `INSERT` per [`AUDIT_APPEND_BATCH_SIZE`]
//! rows, so the chain lock is taken once per transaction and the per-row SQL round trip is gone.

#![forbid(unsafe_code)]

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::error::DbError;

/// The audit table name used by the deploy provisioner and the TS driver.
pub const AUDIT_TABLE: &str = "audit_records";

/// S-DB-14: maximum number of rows one multi-row `INSERT` carries.
///
/// 500 rows × 15 binds = 7,500 placeholders, comfortably below PostgreSQL's 65,535 parameter
/// limit. A caller that owns the transaction gets one chain-head lock acquisition per statement.
pub const AUDIT_APPEND_BATCH_SIZE: usize = 500;

/// One audit row to append.
#[derive(Debug, Clone, PartialEq)]
pub struct AuditRecord {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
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
    pub before_json: serde_json::Value,
    pub after_json: serde_json::Value,
}

impl AuditRecord {
    #[must_use]
    pub fn new(actor_id: Uuid, role: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            id: pg_types::new_v7(),
            created_at: Utc::now(),
            actor_id,
            actor_email: None,
            role: role.into(),
            action: action.into(),
            entity_type: String::new(),
            entity_id: String::new(),
            merchant_id: None,
            approval_request_id: None,
            request_id: None,
            client_ip: None,
            user_agent: None,
            before_json: serde_json::json!({}),
            after_json: serde_json::json!({}),
        }
    }

    #[must_use]
    pub fn entity(mut self, entity_type: impl Into<String>, entity_id: impl Into<String>) -> Self {
        self.entity_type = entity_type.into();
        self.entity_id = entity_id.into();
        self
    }

    #[must_use]
    pub fn with_request_id(mut self, request_id: impl Into<String>) -> Self {
        self.request_id = Some(request_id.into());
        self
    }
}

/// What the chain trigger assigned to an appended row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditAppended {
    pub seq_no: i64,
    pub prev_hash: String,
    pub row_hash: String,
}

/// Append one row to `audit_records` and return the assigned chain position.
pub async fn append_audit_record(
    connection: &mut PgConnection,
    record: &AuditRecord,
) -> Result<AuditAppended, DbError> {
    let inserted = append_audit_records(connection, std::slice::from_ref(record)).await?;
    inserted
        .into_iter()
        .next()
        .ok_or_else(|| DbError::InvalidFilter {
            field: "audit_records".to_owned(),
        })
}

/// Append a batch atomically (one transaction owned by the caller; the TS driver opens its own).
///
/// Ids already present are skipped, exactly like `appendBatch` (`requestedIds` probe).
pub async fn append_audit_records(
    connection: &mut PgConnection,
    records: &[AuditRecord],
) -> Result<Vec<AuditAppended>, DbError> {
    if records.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<Uuid> = records.iter().map(|record| record.id).collect();
    let existing: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM audit_records WHERE id = ANY($1::uuid[])")
            .bind(&ids)
            .fetch_all(&mut *connection)
            .await?;

    let mut seen: std::collections::HashSet<Uuid> = existing.into_iter().collect();
    let mut appended = Vec::new();
    for record in records {
        // Skip rows that already exist and duplicates inside the same batch (TS `skipDuplicates`).
        if !seen.insert(record.id) {
            continue;
        }
        let sql = format!(
            "INSERT INTO {AUDIT_TABLE} (
                 id, created_at, actor_id, actor_email, role, action,
                 entity_type, entity_id, merchant_id, approval_request_id,
                 request_id, client_ip, user_agent, before_json, after_json
             ) VALUES (
                 $1::uuid, $2::timestamptz, $3::uuid, $4, $5, $6,
                 $7, $8, $9::uuid, $10::uuid,
                 $11, $12, $13, $14::jsonb, $15::jsonb
             ) RETURNING seq_no, prev_hash, row_hash"
        );
        let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(record.id)
            .bind(record.created_at)
            .bind(record.actor_id)
            .bind(record.actor_email.as_deref())
            .bind(record.role.as_str())
            .bind(record.action.as_str())
            .bind(record.entity_type.as_str())
            .bind(record.entity_id.as_str())
            .bind(record.merchant_id)
            .bind(record.approval_request_id)
            .bind(record.request_id.as_deref())
            .bind(record.client_ip.as_deref())
            .bind(record.user_agent.as_deref())
            .bind(record.before_json.clone())
            .bind(record.after_json.clone())
            .fetch_one(&mut *connection)
            .await?;
        appended.push(AuditAppended {
            seq_no: row.try_get("seq_no")?,
            prev_hash: row.try_get("prev_hash")?,
            row_hash: row.try_get("row_hash")?,
        });
    }
    Ok(appended)
}

/// Rows missing from `audit_records`, in first-seen order.
///
/// Mirrors the TS `requestedIds` probe: ids already stored are skipped, and a duplicate inside the
/// same batch is inserted once (at its first position), which keeps the chain order deterministic.
fn missing_in_order<'a>(records: &'a [AuditRecord], existing: &[Uuid]) -> Vec<&'a AuditRecord> {
    let mut seen: std::collections::HashSet<Uuid> = existing.iter().copied().collect();
    records
        .iter()
        .filter(|record| seen.insert(record.id))
        .collect()
}

/// Chunks rows into `INSERT` statements of at most [`AUDIT_APPEND_BATCH_SIZE`] rows.
fn append_chunks<T>(rows: &[T]) -> impl Iterator<Item = &[T]> {
    rows.chunks(AUDIT_APPEND_BATCH_SIZE)
}

/// Append a batch with one multi-row `INSERT` per [`AUDIT_APPEND_BATCH_SIZE`] rows (S-DB-14).
///
/// The caller owns the transaction: every statement in it sees the same chain-head row lock (a row
/// lock is held until commit), which is the point of the batch. Rows are inserted in the supplied
/// order, which must already be chain order (`created_at ASC, id ASC`, like the TS shipper). Ids
/// already present are skipped, so a replay after a crash appends nothing twice. The number of
/// inserted rows is returned; the chain fields are assigned by the trigger and are not read back.
///
/// The id probe must stay a probe: do **not** replace it with `ON CONFLICT (id) DO NOTHING`. The
/// `BEFORE INSERT` chain trigger advances `audit_chain_head` before PostgreSQL detects the
/// conflict, so a skipped row would commit a head that is one hash ahead of the table and the next
/// row's `prev_hash` would no longer point at its predecessor.
pub async fn append_audit_records_bulk(
    connection: &mut PgConnection,
    records: &[AuditRecord],
) -> Result<u64, DbError> {
    if records.is_empty() {
        return Ok(0);
    }

    let ids: Vec<Uuid> = records.iter().map(|record| record.id).collect();
    let existing: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM audit_records WHERE id = ANY($1::uuid[])")
            .bind(&ids)
            .fetch_all(&mut *connection)
            .await?;
    let missing = missing_in_order(records, &existing);

    let mut inserted = 0_u64;
    for chunk in append_chunks(&missing) {
        let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(format!(
            "INSERT INTO {AUDIT_TABLE} (
                 id, created_at, actor_id, actor_email, role, action,
                 entity_type, entity_id, merchant_id, approval_request_id,
                 request_id, client_ip, user_agent, before_json, after_json
             ) "
        ));
        builder.push_values(chunk.iter(), |mut bind, record| {
            bind.push_bind(record.id)
                .push_bind(record.created_at)
                .push_bind(record.actor_id)
                .push_bind(record.actor_email.as_deref())
                .push_bind(record.role.as_str())
                .push_bind(record.action.as_str())
                .push_bind(record.entity_type.as_str())
                .push_bind(record.entity_id.as_str())
                .push_bind(record.merchant_id)
                .push_bind(record.approval_request_id)
                .push_bind(record.request_id.as_deref())
                .push_bind(record.client_ip.as_deref())
                .push_bind(record.user_agent.as_deref())
                .push_bind(record.before_json.clone())
                .push_bind(record.after_json.clone());
        });
        builder.build().execute(&mut *connection).await?;
        inserted += u64::try_from(chunk.len()).unwrap_or(u64::MAX);
    }
    Ok(inserted)
}

/// Insert a batch into `audit_outbox` (the durable queue the audit shipper drains).
///
/// The UoW flush uses the same shape; this helper is for callers outside a unit of work.
pub async fn enqueue_audit_outbox(
    connection: &mut PgConnection,
    rows: &[crate::uow::AuditEnvelope],
) -> Result<(), DbError> {
    if rows.is_empty() {
        return Ok(());
    }
    let now = Utc::now();
    let mut builder: QueryBuilder<Postgres> = QueryBuilder::new(
        "INSERT INTO audit_outbox (id, actor_id, actor_email, role, action, entity_type, entity_id, merchant_id, approval_request_id, request_id, client_ip, user_agent, before_json, after_json, created_at) ",
    );
    builder.push_values(rows, |mut bind, row| {
        bind.push_bind(row.id)
            .push_bind(row.actor_id)
            .push_bind(row.actor_email.as_deref())
            .push_bind(row.role.as_str())
            .push_bind(row.action.as_str())
            .push_bind(row.entity_type.as_str())
            .push_bind(row.entity_id.as_str())
            .push_bind(row.merchant_id)
            .push_bind(row.approval_request_id)
            .push_bind(row.request_id.as_deref())
            .push_bind(row.client_ip.as_deref())
            .push_bind(row.user_agent.as_deref())
            .push_bind(row.before_json.clone())
            .push_bind(row.after_json.clone())
            .push_bind(now);
    });
    builder.build().execute(connection).await?;
    Ok(())
}

/// Link check: the first row whose `prev_hash` differs from the previous row's `row_hash`.
///
/// This is the cheap full-chain pre-check; it does **not** recompute `row_hash`. The audit anchor
/// worker must run `verify_chain_segment` (which recomputes the nine-field SHA-256) for the
/// tamper-evidence guarantee.
pub async fn first_broken_chain_row(
    connection: &mut PgConnection,
) -> Result<Option<Uuid>, DbError> {
    let row = sqlx::query(
        "WITH ordered AS (
             SELECT id, row_hash, prev_hash,
                    lag(row_hash) OVER (ORDER BY seq_no) AS previous
               FROM audit_records
         )
         SELECT id FROM ordered
          WHERE previous IS NOT NULL AND prev_hash <> previous
          LIMIT 1",
    )
    .fetch_optional(&mut *connection)
    .await?;
    Ok(row.and_then(|row| row.try_get::<Uuid, _>("id").ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: Uuid) -> AuditRecord {
        let mut record =
            AuditRecord::new(Uuid::nil(), "SYSTEM", "TEST_ACTION").entity("test", id.to_string());
        record.id = id;
        record
    }

    #[test]
    fn records_are_v7_and_chain_fields_are_server_assigned() {
        let record = AuditRecord::new(Uuid::new_v4(), "COMPLIANCE", "MERCHANT_UPDATED")
            .entity("merchant", "m-1")
            .with_request_id("req-1");
        assert_eq!(record.id.get_version_num(), 7);
        assert_eq!(record.entity_type, "merchant");
        // Nothing in the record carries a hash: the trigger owns the chain.
        assert_eq!(AUDIT_TABLE, "audit_records");
    }

    #[test]
    fn the_bulk_append_caps_each_statement_at_five_hundred_rows() {
        assert_eq!(AUDIT_APPEND_BATCH_SIZE, 500);
        let records: Vec<AuditRecord> = (0_u128..1_201)
            .map(|index| record(Uuid::from_u128(index + 1)))
            .collect();
        let lenses: Vec<usize> = append_chunks(&records).map(<[AuditRecord]>::len).collect();
        assert_eq!(lenses, vec![500, 500, 201]);
        // The concatenation is the caller's order, which is the chain order.
        let flattened: Vec<Uuid> = append_chunks(&records)
            .flat_map(<[AuditRecord]>::iter)
            .map(|record| record.id)
            .collect();
        assert_eq!(
            flattened,
            records.iter().map(|record| record.id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_bulk_append_keeps_first_seen_order_and_skips_duplicates() {
        let first = record(Uuid::from_u128(1));
        let second = record(Uuid::from_u128(2));
        let third = record(Uuid::from_u128(3));
        let records = vec![first.clone(), second.clone(), first, third.clone()];
        // `second` is already stored; the duplicated `first` is inserted once, at its first position.
        let missing = missing_in_order(&records, &[second.id]);
        let ids: Vec<Uuid> = missing.iter().map(|record| record.id).collect();
        assert_eq!(ids, vec![Uuid::from_u128(1), Uuid::from_u128(3)]);
        assert_eq!(missing.len(), 2);
        assert_eq!(missing_in_order(&records, &[]).len(), 3);
    }

    /// S-DB-14: the audit migration installs the singleton head and rewrites the chain trigger to
    /// lock it instead of scanning `audit_records` for the previous row.
    #[test]
    fn the_chain_head_migration_installs_the_head_trigger() {
        let sql = include_str!(
            "../../../db/audit/migrations/20261130140000_audit_chain_head/migration.sql"
        );
        for needle in [
            "CREATE TABLE IF NOT EXISTS audit_chain_head",
            "ADD CONSTRAINT audit_chain_head_singleton CHECK (id = 1)",
            "FOR UPDATE",
            "LOCK TABLE audit_records IN SHARE ROW EXCLUSIVE MODE",
            "pg_advisory_xact_lock(994001)",
            "CREATE OR REPLACE FUNCTION compute_audit_chain_hash_trg",
            "BEFORE INSERT ON audit_records",
            "ON CONFLICT (id) DO UPDATE",
            "GREATEST(audit_chain_head.seq_no, EXCLUDED.seq_no)",
            "CREATE OR REPLACE FUNCTION verify_audit_chain_head",
            "CREATE OR REPLACE FUNCTION reseed_audit_chain_head",
            "trg_audit_chain_head_immutable",
            "GRANT SELECT, INSERT, UPDATE ON audit_chain_head",
            // The hash contract must not drift with the storage optimisation.
            "v_canonical := concat_ws(",
            "encode(digest(v_canonical, 'sha256'), 'hex')",
            "NEW.prev_hash := v_prev_hash",
        ] {
            assert!(
                sql.contains(needle),
                "audit chain head migration misses {needle}"
            );
        }
        // The table lock must precede the advisory lock: an insert holds ROW EXCLUSIVE and then
        // waits for the advisory lock inside the trigger, so the reverse order deadlocks.
        let table_lock = sql
            .find("LOCK TABLE audit_records IN SHARE ROW EXCLUSIVE MODE")
            .expect("table lock");
        let advisory_lock = sql
            .find("PERFORM pg_advisory_xact_lock(994001)")
            .expect("advisory lock");
        assert!(
            table_lock < advisory_lock,
            "the migration must take the table lock before the chain advisory lock"
        );
        // The head is the previous-row lookup; the only table scan left is the adoption fallback
        // for a database whose head was never seeded, and it runs after the head probe.
        let trigger = sql
            .split("CREATE OR REPLACE FUNCTION compute_audit_chain_hash_trg")
            .nth(1)
            .expect("trigger function");
        let trigger = trigger
            .split("DROP TRIGGER IF EXISTS trg_audit_chain_compute")
            .next()
            .expect("trigger body");
        assert!(trigger.contains("FROM audit_chain_head h"));
        assert!(trigger.contains("IF NOT FOUND THEN"));
        let head_probe = trigger.find("FROM audit_chain_head h").expect("head probe");
        let fallback_scan = trigger.find("FROM audit_records r").expect("fallback scan");
        assert!(
            head_probe < fallback_scan,
            "the chain trigger must read the head before any table scan"
        );
    }
}
