//! The read-only PostgreSQL execution line.
//!
//! Port of `core-back/lib/reportEngineSdk/runtime/PostgresReadOnlyExecutor.ts`:
//! - `assertPureSelectSql` runs **before** a connection is acquired (a mutation never reaches the
//!   pool);
//! - the statement timeout is clamped to 500..30 000 ms and the row cap to 1..10 000, and the
//!   compiled query is wrapped as `SELECT * FROM (<sql>) AS _report_q LIMIT <cap>`;
//! - the session opens `BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY`, then
//!   `SET LOCAL statement_timeout`, `lock_timeout = '2000ms'`,
//!   `idle_in_transaction_session_timeout = '5000ms'`, `work_mem = '<n>MB'` and
//!   `timezone = 'UTC'`;
//! - a success commits; any failure rolls back, and a session whose ROLLBACK fails is destroyed
//!   rather than returned to the pool in an unknown transaction state;
//! - `EXPLAIN (FORMAT JSON)` runs in a rolled-back read-only transaction and is summarised by
//!   [`summarize_explain_plan`] (partition children are recognised by parent prefix, so
//!   `journal_lines_2026_01`/`_default` are attributed to `journal_lines`).
//!
//! The crate has no `sqlx` dependency (the manifest is owned by the coordinator), so the driver is
//! injected through [`ReadOnlyConnector`]/[`ReadOnlySession`]. The sqlx adapter is a thin shell:
//! `PgPool::begin()` in `connect`, `sqlx::query(...).bind(...)` in `execute`, and
//! `sqlx::query("COMMIT")`/`("ROLLBACK")`. Every observable rule above lives here and is covered by
//! the in-file tests, and the DB-gated test at the bottom drives the real statements through
//! `psql` against `DATABASE_URL`.

#![forbid(unsafe_code)]

use std::future::Future;
use std::pin::Pin;
use std::time::Instant;

use serde_json::Value;

use crate::sql::{assert_pure_select_sql, Row, SqlBind};

/// A boxed, sendable future (the crate has no `async-trait`).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// `BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY`.
pub const BEGIN_READ_ONLY_TRANSACTION: &str =
    "BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY";
/// `SET LOCAL lock_timeout = '2000ms'`.
pub const LOCK_TIMEOUT: &str = "SET LOCAL lock_timeout = '2000ms'";
/// `SET LOCAL idle_in_transaction_session_timeout = '5000ms'`.
pub const IDLE_IN_TRANSACTION_TIMEOUT: &str =
    "SET LOCAL idle_in_transaction_session_timeout = '5000ms'";
/// `SET LOCAL timezone = 'UTC'`.
pub const TIMEZONE_UTC: &str = "SET LOCAL timezone = 'UTC'";
/// `options.workMemMb ?? 32`.
pub const DEFAULT_WORK_MEM_MB: u32 = 32;
/// `servedBy ?? "primary-readonly-tx"`.
pub const DEFAULT_SERVED_BY: &str = "primary-readonly-tx";
/// `Math.min(Math.max(timeoutMs, 500), 30_000)`.
pub const MIN_TIMEOUT_MS: u32 = 500;
/// The upper statement-timeout clamp.
pub const MAX_TIMEOUT_MS: u32 = 30_000;
/// `Math.min(Math.max(maxRows, 1), 10_000)`.
pub const MIN_MAX_ROWS: u32 = 1;
/// The upper row-cap clamp.
pub const MAX_MAX_ROWS: u32 = 10_000;
/// `DEFAULT_LARGE_TABLES`.
pub const DEFAULT_LARGE_TABLES: &[&str] = &[
    "journal_lines",
    "payment_attempts",
    "journal_entries",
    "audit_log",
    "outbox_events",
];
/// `DEFAULT_PARTITIONED_PARENTS`.
pub const DEFAULT_PARTITIONED_PARENTS: &[&str] = &["journal_lines"];

/// The read-only query a dataset asks the port to run.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadOnlyQuery {
    /// The compiler output.
    pub sql: String,
    /// The binds, in `$n` order.
    pub binds: Vec<SqlBind>,
    /// The host `maxQueryTimeoutMs`.
    pub timeout_ms: u32,
    /// The dataset row cap.
    pub max_rows: u32,
    /// `report_<code>_<dataset>`.
    pub query_label: String,
}

impl ReadOnlyQuery {
    /// A query with the given SQL and bind list.
    #[must_use]
    pub fn new(
        sql: impl Into<String>,
        binds: Vec<SqlBind>,
        timeout_ms: u32,
        max_rows: u32,
    ) -> Self {
        Self {
            sql: sql.into(),
            binds,
            timeout_ms,
            max_rows,
            query_label: String::new(),
        }
    }

    /// Sets the query label.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.query_label = label.into();
        self
    }
}

/// `ReadOnlyQueryResult`.
#[derive(Debug, Clone, PartialEq)]
pub struct ReadOnlyResult {
    /// The rows, in column order.
    pub rows: Vec<Row>,
    /// `res.rowCount ?? res.rows.length`.
    pub row_count: usize,
    /// Wall-clock milliseconds.
    pub duration_ms: u64,
    /// `"replica"` / `"primary-readonly-tx"` / a host label.
    pub served_by: String,
}

/// The `EXPLAIN (FORMAT JSON)` request.
#[derive(Debug, Clone, PartialEq)]
pub struct ExplainQuery {
    /// The SQL.
    pub sql: String,
    /// The binds.
    pub binds: Vec<SqlBind>,
    /// The cost-probe timeout (`min(timeoutMs, 5_000)`).
    pub timeout_ms: u32,
}

impl ExplainQuery {
    /// A query with the given SQL and bind list.
    #[must_use]
    pub fn new(sql: impl Into<String>, binds: Vec<SqlBind>, timeout_ms: u32) -> Self {
        Self {
            sql: sql.into(),
            binds,
            timeout_ms,
        }
    }
}

/// One sequential-scan plan node.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SeqScanNode {
    /// The scanned relation (a partition name for a partitioned table).
    pub table: String,
    /// The partitioned parent, when `table` is a partition.
    pub parent_table: Option<String>,
    /// `"Total Cost"`.
    pub total_cost: f64,
    /// `"Plan Rows"`.
    pub plan_rows: f64,
    /// True when the table (or its parent) is a configured large table.
    pub large_table: bool,
}

/// `ExplainPlanSummary`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExplainPlanSummary {
    /// Root `"Total Cost"`.
    pub total_cost: f64,
    /// Root `"Plan Rows"`.
    pub plan_rows: f64,
    /// True when a large table (or one of its partitions) is sequentially scanned.
    pub has_seq_scan_on_large_table: bool,
    /// Every sequentially scanned relation (a vector, duplicates included, like the TS array).
    pub seq_scan_tables: Vec<String>,
    /// Per-node detail.
    pub seq_scans: Vec<SeqScanNode>,
    /// Distinct partition relation names seen.
    pub partitions_scanned: usize,
    /// The root plan node, for diagnostics.
    pub raw_plan_json: Value,
}

/// The plan-analysis configuration (`partitionedParents`, `largeTables`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanOptions {
    /// Range-partitioned parents.
    pub partitioned_parents: Vec<String>,
    /// Tables whose sequential scan is an error.
    pub large_tables: Vec<String>,
}

impl Default for PlanOptions {
    fn default() -> Self {
        Self {
            partitioned_parents: DEFAULT_PARTITIONED_PARENTS
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            large_tables: DEFAULT_LARGE_TABLES
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
        }
    }
}

/// `kind` of a [`DatabaseError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatabaseErrorKind {
    /// The SQL guard refused the statement before connecting.
    ReadOnlyViolation,
    /// A query or protocol failure.
    Query,
    /// `57014` / statement timeout.
    Timeout,
    /// `55P03` / lock timeout.
    LockTimeout,
    /// The connection could not be established.
    Connection,
}

/// A port failure. `sqlstate` carries the PostgreSQL code when the driver provides one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseError {
    /// What failed.
    pub kind: DatabaseErrorKind,
    /// The driver message (never a secret; the port must not put a bind value in it).
    pub message: String,
    /// The SQLSTATE, when known.
    pub sqlstate: Option<String>,
}

impl DatabaseError {
    /// A query failure with no SQLSTATE.
    #[must_use]
    pub fn query(message: impl Into<String>) -> Self {
        Self {
            kind: DatabaseErrorKind::Query,
            message: message.into(),
            sqlstate: None,
        }
    }

    /// A read-only guard failure (the TS `REPORT_READONLY_VIOLATION` message).
    #[must_use]
    pub fn read_only_violation(message: impl Into<String>) -> Self {
        Self {
            kind: DatabaseErrorKind::ReadOnlyViolation,
            message: message.into(),
            sqlstate: None,
        }
    }

    /// A connection failure.
    #[must_use]
    pub fn connection(message: impl Into<String>) -> Self {
        Self {
            kind: DatabaseErrorKind::Connection,
            message: message.into(),
            sqlstate: None,
        }
    }

    /// Classifies a SQLSTATE and keeps the driver message. `57014` is a statement timeout and
    /// `55P03` a lock timeout; the API maps them to `408 REPORT_QUERY_TIMEOUT` /
    /// `408 REPORT_LOCK_TIMEOUT`.
    #[must_use]
    pub fn from_sqlstate(sqlstate: impl Into<String>, message: impl Into<String>) -> Self {
        let sqlstate = sqlstate.into();
        let kind = match sqlstate.as_str() {
            "57014" => DatabaseErrorKind::Timeout,
            "55P03" => DatabaseErrorKind::LockTimeout,
            _ => DatabaseErrorKind::Query,
        };
        Self {
            kind,
            message: message.into(),
            sqlstate: Some(sqlstate),
        }
    }

    /// True for a statement timeout (`57014`). A lock timeout (`55P03`) is not a statement
    /// timeout even though PostgreSQL also reports it as "canceling statement due to ...".
    #[must_use]
    pub fn is_timeout(&self) -> bool {
        if self.kind == DatabaseErrorKind::LockTimeout || self.sqlstate.as_deref() == Some("55P03")
        {
            return false;
        }
        self.kind == DatabaseErrorKind::Timeout
            || self.sqlstate.as_deref() == Some("57014")
            || (self.sqlstate.is_none() && self.message.contains("statement timeout"))
    }

    /// True for a lock timeout.
    #[must_use]
    pub fn is_lock_timeout(&self) -> bool {
        self.kind == DatabaseErrorKind::LockTimeout || self.sqlstate.as_deref() == Some("55P03")
    }

    /// True when the guard refused the statement.
    #[must_use]
    pub fn is_read_only_violation(&self) -> bool {
        self.kind == DatabaseErrorKind::ReadOnlyViolation
    }
}

impl std::fmt::Display for DatabaseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for DatabaseError {}

/// `ReadOnlyDatabasePort`.
pub trait ReadOnlyDatabasePort: Send + Sync {
    /// Runs a compiled dataset in a read-only transaction.
    fn execute_read_only<'a>(
        &'a self,
        query: ReadOnlyQuery,
    ) -> BoxFuture<'a, Result<ReadOnlyResult, DatabaseError>>;

    /// Runs `EXPLAIN (FORMAT JSON)` in a rolled-back read-only transaction.
    fn explain_read_only<'a>(
        &'a self,
        query: ExplainQuery,
    ) -> BoxFuture<'a, Result<ExplainPlanSummary, DatabaseError>>;
}

/// The raw result of one statement.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QueryOutcome {
    /// Rows (empty for a command).
    pub rows: Vec<Row>,
    /// `rowCount`; defaults to `rows.len()`.
    pub row_count: Option<usize>,
}

impl QueryOutcome {
    /// Rows with the row count taken from their length.
    #[must_use]
    pub fn from_rows(rows: Vec<Row>) -> Self {
        Self {
            row_count: Some(rows.len()),
            rows,
        }
    }

    /// The effective row count.
    #[must_use]
    pub fn effective_row_count(&self) -> usize {
        self.row_count.unwrap_or(self.rows.len())
    }
}

/// One connection of the read-only pool. The sqlx adapter wraps `PoolConnection<Postgres>`.
pub trait ReadOnlySession: Send {
    /// Executes one statement. `COMMIT`/`ROLLBACK`/`SET LOCAL` are passed through unchanged.
    fn execute<'a>(
        &'a mut self,
        sql: &str,
        binds: Vec<SqlBind>,
    ) -> BoxFuture<'a, Result<QueryOutcome, DatabaseError>>;
}

/// The dedicated read-only pool.
pub trait ReadOnlyConnector: Send + Sync {
    /// Acquires a connection.
    fn connect<'a>(&'a self) -> BoxFuture<'a, Result<Box<dyn ReadOnlySession>, DatabaseError>>;
}

/// `PostgresReadOnlyExecutorOptions`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostgresReadOnlyOptions {
    /// `SET LOCAL work_mem = '<n>MB'` (default 32).
    pub work_mem_mb: u32,
    /// `"replica"` only when the pool really points at one.
    pub served_by: String,
    /// Range-partitioned parents.
    pub partitioned_parents: Vec<String>,
    /// Large tables.
    pub large_tables: Vec<String>,
}

impl Default for PostgresReadOnlyOptions {
    fn default() -> Self {
        Self {
            work_mem_mb: DEFAULT_WORK_MEM_MB,
            served_by: DEFAULT_SERVED_BY.to_owned(),
            partitioned_parents: PlanOptions::default().partitioned_parents,
            large_tables: PlanOptions::default().large_tables,
        }
    }
}

impl PostgresReadOnlyOptions {
    /// Options for a labelled serving node.
    #[must_use]
    pub fn with_served_by(mut self, label: impl Into<String>) -> Self {
        self.served_by = label.into();
        self
    }

    /// Options with a different `work_mem`.
    #[must_use]
    pub fn with_work_mem_mb(mut self, megabytes: u32) -> Self {
        self.work_mem_mb = megabytes;
        self
    }
}

/// The `SET LOCAL` statements, in the TS order.
#[must_use]
pub fn session_setup_statements(timeout_ms: u32, work_mem_mb: u32) -> Vec<String> {
    vec![
        format!("SET LOCAL statement_timeout = '{timeout_ms}ms'"),
        LOCK_TIMEOUT.to_owned(),
        IDLE_IN_TRANSACTION_TIMEOUT.to_owned(),
        format!("SET LOCAL work_mem = '{work_mem_mb}MB'"),
        TIMEZONE_UTC.to_owned(),
    ]
}

/// `partitionParentOf`: `journal_lines_2026_01`, `journal_lines_default`, `journal_lines_p3` and
/// `journal_lines_2026q1` are partitions of `journal_lines`; `journal_lines_archive` is not.
#[must_use]
pub fn partition_parent_of(rel_name: &str, parents: &[String]) -> Option<String> {
    for parent in parents {
        let Some(suffix) = rel_name.strip_prefix(parent.as_str()) else {
            continue;
        };
        let Some(suffix) = suffix.strip_prefix('_') else {
            continue;
        };
        if is_partition_suffix(suffix) {
            return Some(parent.clone());
        }
    }
    None
}

fn is_partition_suffix(suffix: &str) -> bool {
    let bytes = suffix.as_bytes();
    // `_default`
    if suffix == "default" {
        return true;
    }
    // `_p<digits>`
    if let Some(rest) = suffix.strip_prefix('p') {
        return !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit());
    }
    // `_<digits>` (six-digit `YYYYMM`)
    if !suffix.is_empty() && bytes.iter().all(u8::is_ascii_digit) {
        return true;
    }
    // `_YYYY_MM`
    if suffix.len() == 7 {
        let (year, month) = suffix.split_at(4);
        if year.bytes().all(|byte| byte.is_ascii_digit()) && month.starts_with('_') {
            return month.get(1..).is_some_and(|digits| {
                digits.len() == 2 && digits.bytes().all(|b| b.is_ascii_digit())
            });
        }
    }
    // `_YYYYq<digit>`
    if suffix.len() == 6 {
        let (year, quarter) = suffix.split_at(4);
        if year.bytes().all(|byte| byte.is_ascii_digit()) {
            if let Some(digit) = quarter.strip_prefix('q') {
                return digit.len() == 1 && digit.bytes().all(|b| b.is_ascii_digit());
            }
        }
    }
    false
}

fn number_of(node: &Value, key: &str) -> f64 {
    node.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

/// `summarizeExplainPlan`: a pure `EXPLAIN (FORMAT JSON)` summariser.
#[must_use]
pub fn summarize_explain_plan(raw_plan: &Value, options: &PlanOptions) -> ExplainPlanSummary {
    let root = match raw_plan {
        Value::Array(items) => items
            .first()
            .and_then(|item| item.get("Plan"))
            .cloned()
            .unwrap_or(Value::Null),
        other => other.get("Plan").cloned().unwrap_or(Value::Null),
    };
    let large_tables: Vec<String> = options.large_tables.clone();
    let mut summary = ExplainPlanSummary {
        total_cost: number_of(&root, "Total Cost"),
        plan_rows: number_of(&root, "Plan Rows"),
        raw_plan_json: root.clone(),
        ..ExplainPlanSummary::default()
    };
    let mut partitions: Vec<String> = Vec::new();
    walk_plan(&root, options, &large_tables, &mut summary, &mut partitions);
    summary.partitions_scanned = partitions.len();
    summary.has_seq_scan_on_large_table = summary.seq_scans.iter().any(|scan| scan.large_table);
    summary
}

fn walk_plan(
    node: &Value,
    options: &PlanOptions,
    large_tables: &[String],
    summary: &mut ExplainPlanSummary,
    partitions: &mut Vec<String>,
) {
    if !node.is_object() {
        return;
    }
    let node_type = node.get("Node Type").and_then(Value::as_str).unwrap_or("");
    let relation_name = node
        .get("Relation Name")
        .and_then(Value::as_str)
        .unwrap_or("");
    let parent = if relation_name.is_empty() {
        None
    } else {
        partition_parent_of(relation_name, &options.partitioned_parents)
    };
    if parent.is_some()
        && !partitions
            .iter()
            .any(|existing| existing.as_str() == relation_name)
    {
        partitions.push(relation_name.to_owned());
    }
    if matches!(node_type, "Seq Scan" | "Parallel Seq Scan") && !relation_name.is_empty() {
        let large_table = large_tables
            .iter()
            .any(|table| table.as_str() == relation_name)
            || parent
                .as_ref()
                .is_some_and(|parent| large_tables.contains(parent));
        summary.seq_scan_tables.push(relation_name.to_owned());
        summary.seq_scans.push(SeqScanNode {
            table: relation_name.to_owned(),
            parent_table: parent,
            total_cost: number_of(node, "Total Cost"),
            plan_rows: number_of(node, "Plan Rows"),
            large_table,
        });
    }
    for key in ["Plans", "Subplans"] {
        if let Some(Value::Array(children)) = node.get(key) {
            for child in children {
                walk_plan(child, options, large_tables, summary, partitions);
            }
        }
    }
}

/// The production read-only executor.
#[derive(Debug, Clone)]
pub struct PostgresReadOnlyExecutor<C: ReadOnlyConnector> {
    connector: C,
    options: PostgresReadOnlyOptions,
}

impl<C: ReadOnlyConnector> PostgresReadOnlyExecutor<C> {
    /// A pool with the default options.
    #[must_use]
    pub fn new(connector: C) -> Self {
        Self {
            connector,
            options: PostgresReadOnlyOptions::default(),
        }
    }

    /// A pool with explicit options.
    #[must_use]
    pub fn with_options(connector: C, options: PostgresReadOnlyOptions) -> Self {
        Self { connector, options }
    }

    /// The serving label.
    #[must_use]
    pub fn served_by(&self) -> &str {
        &self.options.served_by
    }

    /// The plan options.
    #[must_use]
    pub fn plan_options(&self) -> PlanOptions {
        PlanOptions {
            partitioned_parents: self.options.partitioned_parents.clone(),
            large_tables: self.options.large_tables.clone(),
        }
    }

    /// `executeReadOnlyQuery`.
    pub async fn execute_read_only_query(
        &self,
        query: ReadOnlyQuery,
    ) -> Result<ReadOnlyResult, DatabaseError> {
        assert_pure_select_sql(&query.sql).map_err(DatabaseError::read_only_violation)?;
        let timeout_ms = query.timeout_ms.clamp(MIN_TIMEOUT_MS, MAX_TIMEOUT_MS);
        let max_rows = query.max_rows.clamp(MIN_MAX_ROWS, MAX_MAX_ROWS);
        let wrapped = format!(
            "SELECT * FROM ({}) AS _report_q LIMIT {max_rows}",
            query.sql
        );
        let started = Instant::now();
        let mut session = self.connector.connect().await?;

        let prepared = self
            .run_session(&mut session, &wrapped, query.binds, timeout_ms)
            .await;
        match prepared {
            Ok(outcome) => {
                let row_count = outcome.effective_row_count();
                let rows = outcome.rows;
                match session.execute("COMMIT", Vec::new()).await {
                    Ok(_) => Ok(ReadOnlyResult {
                        rows,
                        row_count,
                        duration_ms: elapsed_ms(started),
                        served_by: self.options.served_by.clone(),
                    }),
                    Err(error) => {
                        // TS: a failing COMMIT is caught, rolled back and thrown; a failing
                        // ROLLBACK releases the connection with the error, i.e. destroys it.
                        let _ = session.execute("ROLLBACK", Vec::new()).await;
                        Err(error)
                    }
                }
            }
            Err(error) => {
                let _ = session.execute("ROLLBACK", Vec::new()).await;
                Err(error)
            }
        }
    }

    async fn run_session(
        &self,
        session: &mut Box<dyn ReadOnlySession>,
        sql: &str,
        binds: Vec<SqlBind>,
        timeout_ms: u32,
    ) -> Result<QueryOutcome, DatabaseError> {
        session
            .execute(BEGIN_READ_ONLY_TRANSACTION, Vec::new())
            .await?;
        for statement in session_setup_statements(timeout_ms, self.options.work_mem_mb) {
            session.execute(&statement, Vec::new()).await?;
        }
        session.execute(sql, binds).await
    }

    /// `explainReadOnlyQuery`.
    pub async fn explain_read_only_query(
        &self,
        query: ExplainQuery,
    ) -> Result<ExplainPlanSummary, DatabaseError> {
        assert_pure_select_sql(&query.sql).map_err(DatabaseError::read_only_violation)?;
        let timeout_ms = query.timeout_ms.min(5_000);
        let mut session = self.connector.connect().await?;
        let prepared = async {
            session
                .execute(BEGIN_READ_ONLY_TRANSACTION, Vec::new())
                .await?;
            session
                .execute(
                    &format!("SET LOCAL statement_timeout = '{timeout_ms}ms'"),
                    Vec::new(),
                )
                .await?;
            session
                .execute(&format!("EXPLAIN (FORMAT JSON) {}", query.sql), query.binds)
                .await
        }
        .await;

        match prepared {
            Ok(outcome) => {
                let plan = outcome
                    .rows
                    .first()
                    .and_then(|row| row.get("QUERY PLAN"))
                    .cloned()
                    .unwrap_or(Value::Null);
                session.execute("ROLLBACK", Vec::new()).await?;
                Ok(summarize_explain_plan(&plan, &self.plan_options()))
            }
            Err(error) => {
                let _ = session.execute("ROLLBACK", Vec::new()).await;
                Err(error)
            }
        }
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

impl<C: ReadOnlyConnector> ReadOnlyDatabasePort for PostgresReadOnlyExecutor<C> {
    fn execute_read_only<'a>(
        &'a self,
        query: ReadOnlyQuery,
    ) -> BoxFuture<'a, Result<ReadOnlyResult, DatabaseError>> {
        Box::pin(self.execute_read_only_query(query))
    }

    fn explain_read_only<'a>(
        &'a self,
        query: ExplainQuery,
    ) -> BoxFuture<'a, Result<ExplainPlanSummary, DatabaseError>> {
        Box::pin(self.explain_read_only_query(query))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{BindValue, SqlBind, SqlTypeHint};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Recorder {
        statements: Vec<(String, Vec<SqlBind>)>,
        rows: Vec<Row>,
        dropped: bool,
    }

    struct FakeSession {
        recorder: Arc<Mutex<Recorder>>,
        fail_on: Option<String>,
        fail_rollback: bool,
    }

    impl Drop for FakeSession {
        fn drop(&mut self) {
            if let Ok(mut recorder) = self.recorder.lock() {
                recorder.dropped = true;
            }
        }
    }

    impl ReadOnlySession for FakeSession {
        fn execute<'a>(
            &'a mut self,
            sql: &str,
            binds: Vec<SqlBind>,
        ) -> BoxFuture<'a, Result<QueryOutcome, DatabaseError>> {
            let sql = sql.to_owned();
            let recorder = self.recorder.clone();
            let fail_on = self.fail_on.clone();
            let fail_rollback = self.fail_rollback;
            Box::pin(async move {
                if let Ok(mut state) = recorder.lock() {
                    state.statements.push((sql.clone(), binds));
                }
                if fail_rollback && sql == "ROLLBACK" {
                    return Err(DatabaseError::query("rollback failed"));
                }
                if fail_on.as_deref() == Some(sql.as_str()) {
                    return Err(DatabaseError::query("boom"));
                }
                if sql.starts_with("SELECT * FROM (") || sql.starts_with("EXPLAIN ") {
                    let rows = recorder
                        .lock()
                        .map(|state| state.rows.clone())
                        .unwrap_or_default();
                    return Ok(QueryOutcome::from_rows(rows));
                }
                Ok(QueryOutcome::default())
            })
        }
    }

    struct FakeConnector {
        recorder: Arc<Mutex<Recorder>>,
        fail_on: Option<String>,
        fail_rollback: bool,
        connects: Arc<Mutex<usize>>,
    }

    impl ReadOnlyConnector for FakeConnector {
        fn connect<'a>(&'a self) -> BoxFuture<'a, Result<Box<dyn ReadOnlySession>, DatabaseError>> {
            let recorder = self.recorder.clone();
            let fail_on = self.fail_on.clone();
            let fail_rollback = self.fail_rollback;
            let connects = self.connects.clone();
            Box::pin(async move {
                if let Ok(mut count) = connects.lock() {
                    *count += 1;
                }
                Ok(Box::new(FakeSession {
                    recorder,
                    fail_on,
                    fail_rollback,
                }) as Box<dyn ReadOnlySession>)
            })
        }
    }

    fn fixture(
        rows: Vec<Row>,
        fail_on: Option<String>,
        fail_rollback: bool,
    ) -> (
        PostgresReadOnlyExecutor<FakeConnector>,
        Arc<Mutex<Recorder>>,
        Arc<Mutex<usize>>,
    ) {
        let recorder = Arc::new(Mutex::new(Recorder {
            rows,
            ..Recorder::default()
        }));
        let connects = Arc::new(Mutex::new(0));
        let connector = FakeConnector {
            recorder: recorder.clone(),
            fail_on,
            fail_rollback,
            connects: connects.clone(),
        };
        (PostgresReadOnlyExecutor::new(connector), recorder, connects)
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll};
        let waker = std::task::Waker::noop();
        let mut context = Context::from_waker(waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(output) => return output,
                Poll::Pending => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
    }

    fn statements(recorder: &Arc<Mutex<Recorder>>) -> Vec<String> {
        recorder
            .lock()
            .map(|state| {
                state
                    .statements
                    .iter()
                    .map(|(sql, _)| sql.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn the_guard_refuses_mutations_before_connecting() {
        let (executor, recorder, connects) = fixture(Vec::new(), None, false);
        for sql in [
            "UPDATE merchants SET status = 'ACTIVE'",
            "SELECT 1; COPY merchants TO '/tmp/x'",
            "SELECT pg_sleep(1)",
        ] {
            let error = block_on(executor.execute_read_only_query(ReadOnlyQuery::new(
                sql,
                Vec::new(),
                1_000,
                10,
            )))
            .unwrap_err();
            assert!(error.is_read_only_violation(), "{sql}");
            assert!(error.message.starts_with("REPORT_READONLY_VIOLATION:"));
        }
        assert_eq!(connects.lock().map(|count| *count).unwrap_or(0), 0);
        assert!(statements(&recorder).is_empty());
    }

    #[test]
    fn the_session_uses_the_exact_ts_settings_and_commits() {
        let rows: Vec<Row> =
            serde_json::from_value(json!([{"currency": "LYD", "total": "1000"}])).expect("rows");
        let (executor, recorder, _) = fixture(rows, None, false);
        let binds = vec![SqlBind::text("merchant-1")];
        let result = block_on(
            executor.execute_read_only_query(
                ReadOnlyQuery::new(
                    "SELECT \"t0\".\"id\" FROM \"payment_attempts\" AS \"t0\"",
                    binds.clone(),
                    60_000,
                    999_999,
                )
                .with_label("report_x_d"),
            ),
        )
        .expect("query");
        assert_eq!(result.row_count, 1);
        assert_eq!(result.rows.len(), 1);
        assert_eq!(result.served_by, "primary-readonly-tx");
        let recorded = statements(&recorder);
        assert_eq!(
            recorded,
            vec![
                BEGIN_READ_ONLY_TRANSACTION.to_owned(),
                "SET LOCAL statement_timeout = '30000ms'".to_owned(),
                LOCK_TIMEOUT.to_owned(),
                IDLE_IN_TRANSACTION_TIMEOUT.to_owned(),
                "SET LOCAL work_mem = '32MB'".to_owned(),
                TIMEZONE_UTC.to_owned(),
                "SELECT * FROM (SELECT \"t0\".\"id\" FROM \"payment_attempts\" AS \"t0\") AS _report_q LIMIT 10000".to_owned(),
                "COMMIT".to_owned(),
            ]
        );
        // The binds reach the wrapped query, not a SET statement.
        let wrapped_binds = recorder
            .lock()
            .ok()
            .and_then(|state| {
                state
                    .statements
                    .iter()
                    .find(|(sql, _)| sql.starts_with("SELECT * FROM ("))
                    .map(|(_, binds)| binds.clone())
            })
            .unwrap_or_default();
        assert_eq!(wrapped_binds, binds);
    }

    #[test]
    fn timeouts_and_row_caps_are_clamped() {
        let (executor, recorder, _) = fixture(Vec::new(), None, false);
        block_on(executor.execute_read_only_query(ReadOnlyQuery::new(
            "SELECT 1",
            Vec::new(),
            100,
            0,
        )))
        .expect("query");
        let recorded = statements(&recorder);
        assert_eq!(recorded[1], "SET LOCAL statement_timeout = '500ms'");
        assert!(recorded[6].ends_with("LIMIT 1"));

        let (executor, recorder, _) = fixture(Vec::new(), None, false);
        block_on(executor.execute_read_only_query(ReadOnlyQuery::new(
            "SELECT 1",
            Vec::new(),
            100_000,
            100_000,
        )))
        .expect("query");
        let recorded = statements(&recorder);
        assert_eq!(recorded[1], "SET LOCAL statement_timeout = '30000ms'");
        assert!(recorded[6].ends_with("LIMIT 10000"));
    }

    #[test]
    fn work_mem_and_served_by_are_configurable() {
        let recorder = Arc::new(Mutex::new(Recorder::default()));
        let connects = Arc::new(Mutex::new(0));
        let executor = PostgresReadOnlyExecutor::with_options(
            FakeConnector {
                recorder: recorder.clone(),
                fail_on: None,
                fail_rollback: false,
                connects,
            },
            PostgresReadOnlyOptions::default()
                .with_work_mem_mb(64)
                .with_served_by("replica"),
        );
        let result = block_on(executor.execute_read_only_query(ReadOnlyQuery::new(
            "SELECT 1",
            Vec::new(),
            1_000,
            10,
        )))
        .expect("query");
        assert_eq!(result.served_by, "replica");
        assert_eq!(executor.served_by(), "replica");
        assert!(statements(&recorder).contains(&"SET LOCAL work_mem = '64MB'".to_owned()));
    }

    #[test]
    fn a_failing_query_rolls_back_and_returns_the_original_error() {
        let (executor, recorder, _) = fixture(
            Vec::new(),
            Some("SELECT * FROM (SELECT 1) AS _report_q LIMIT 10".to_owned()),
            false,
        );
        let error = block_on(executor.execute_read_only_query(ReadOnlyQuery::new(
            "SELECT 1",
            Vec::new(),
            1_000,
            10,
        )))
        .unwrap_err();
        assert_eq!(error.message, "boom");
        let recorded = statements(&recorder);
        assert_eq!(recorded.last().map(String::as_str), Some("ROLLBACK"));
        assert!(!recorded.contains(&"COMMIT".to_owned()));
    }

    #[test]
    fn a_failing_rollback_destroys_the_session() {
        let (executor, recorder, _) = fixture(
            Vec::new(),
            Some("SELECT * FROM (SELECT 1) AS _report_q LIMIT 10".to_owned()),
            true,
        );
        let error = block_on(executor.execute_read_only_query(ReadOnlyQuery::new(
            "SELECT 1",
            Vec::new(),
            1_000,
            10,
        )))
        .unwrap_err();
        assert_eq!(error.message, "boom", "the original error is thrown");
        assert!(
            recorder.lock().map(|state| state.dropped).unwrap_or(false),
            "the connection is dropped, not reused"
        );
    }

    #[test]
    fn explain_runs_in_a_rolled_back_transaction_and_summarises_the_plan() {
        let plan = json!([{
            "Plan": {
                "Node Type": "Append",
                "Total Cost": 1200.5,
                "Plan Rows": 100,
                "Plans": [
                    {"Node Type": "Seq Scan", "Relation Name": "journal_lines_2026_01", "Total Cost": 600, "Plan Rows": 50},
                    {"Node Type": "Seq Scan", "Relation Name": "journal_lines_2026_02", "Total Cost": 600, "Plan Rows": 50},
                    {"Node Type": "Index Scan", "Relation Name": "merchants", "Total Cost": 8, "Plan Rows": 1}
                ]
            }
        }]);
        let rows: Vec<Row> = serde_json::from_value(json!([{"QUERY PLAN": plan}])).expect("rows");
        let (executor, recorder, _) = fixture(rows, None, false);
        let summary = block_on(executor.explain_read_only_query(ExplainQuery::new(
            "SELECT 1",
            Vec::new(),
            60_000,
        )))
        .expect("explain");
        assert_eq!(summary.total_cost, 1200.5);
        assert_eq!(summary.plan_rows, 100.0);
        assert_eq!(summary.partitions_scanned, 2);
        assert!(summary.has_seq_scan_on_large_table);
        assert_eq!(summary.seq_scan_tables.len(), 2);
        assert!(summary
            .seq_scans
            .iter()
            .all(|scan| scan.parent_table.as_deref() == Some("journal_lines")));
        assert_eq!(summary.seq_scans[0].total_cost, 600.0);
        let recorded = statements(&recorder);
        assert_eq!(recorded[0], BEGIN_READ_ONLY_TRANSACTION);
        assert_eq!(recorded[1], "SET LOCAL statement_timeout = '5000ms'");
        assert!(recorded[2].starts_with("EXPLAIN (FORMAT JSON) SELECT 1"));
        assert_eq!(recorded.last().map(String::as_str), Some("ROLLBACK"));
        assert!(!recorded.contains(&"COMMIT".to_owned()));
    }

    #[test]
    fn plan_summary_detects_partitions_and_large_tables() {
        assert_eq!(
            partition_parent_of("journal_lines_2026_01", &["journal_lines".to_owned()]),
            Some("journal_lines".to_owned())
        );
        assert_eq!(
            partition_parent_of("journal_lines_2026_12", &["journal_lines".to_owned()]),
            Some("journal_lines".to_owned())
        );
        assert_eq!(
            partition_parent_of("journal_lines_default", &["journal_lines".to_owned()]),
            Some("journal_lines".to_owned())
        );
        assert_eq!(
            partition_parent_of("journal_lines_p3", &["journal_lines".to_owned()]),
            Some("journal_lines".to_owned())
        );
        assert_eq!(
            partition_parent_of("journal_lines_2026q1", &["journal_lines".to_owned()]),
            Some("journal_lines".to_owned())
        );
        assert_eq!(
            partition_parent_of("journal_lines_archive", &["journal_lines".to_owned()]),
            None
        );
        assert_eq!(
            partition_parent_of("journal_lines", &["journal_lines".to_owned()]),
            None
        );

        let plan = json!({"Plan": {
            "Node Type": "Seq Scan",
            "Relation Name": "payment_attempts",
            "Total Cost": 50,
            "Plan Rows": 10
        }});
        let summary = summarize_explain_plan(&plan, &PlanOptions::default());
        assert!(summary.has_seq_scan_on_large_table);
        assert_eq!(summary.partitions_scanned, 0);

        let plan = json!({"Plan": {
            "Node Type": "Seq Scan",
            "Relation Name": "small_table",
            "Total Cost": 5,
            "Plan Rows": 3,
            "Subplans": [{"Node Type": "Seq Scan", "Relation Name": "audit_log", "Total Cost": 9, "Plan Rows": 1}]
        }});
        let summary = summarize_explain_plan(&plan, &PlanOptions::default());
        assert!(summary.has_seq_scan_on_large_table);
        assert_eq!(summary.seq_scan_tables, vec!["small_table", "audit_log"]);
        assert!(!summary.seq_scans[0].large_table);
        assert!(summary.seq_scans[1].large_table);

        let index_only = json!([{"Plan": {"Node Type": "Index Scan", "Relation Name": "journal_entries", "Total Cost": 4, "Plan Rows": 1}}]);
        let summary = summarize_explain_plan(&index_only, &PlanOptions::default());
        assert!(!summary.has_seq_scan_on_large_table);
        assert!(summary.seq_scans.is_empty());
        assert_eq!(summary.total_cost, 4.0);
    }

    #[test]
    fn database_errors_are_classified() {
        let timeout =
            DatabaseError::from_sqlstate("57014", "canceling statement due to statement timeout");
        assert!(timeout.is_timeout());
        assert!(!timeout.is_lock_timeout());
        let lock = DatabaseError::from_sqlstate("55P03", "canceling statement due to lock timeout");
        assert!(lock.is_lock_timeout());
        assert!(!lock.is_timeout());
        assert!(DatabaseError::query("canceling statement due to statement timeout").is_timeout());
        assert!(DatabaseError::connection("refused")
            .to_string()
            .contains("refused"));
        assert!(!DatabaseError::query("other").is_timeout());
    }

    #[test]
    fn the_port_trait_dispatches_to_the_executor() {
        let (executor, _, _) = fixture(Vec::new(), None, false);
        let port: &dyn ReadOnlyDatabasePort = &executor;
        let result =
            block_on(port.execute_read_only(ReadOnlyQuery::new("SELECT 1", Vec::new(), 1_000, 10)))
                .expect("query");
        assert_eq!(result.served_by, "primary-readonly-tx");
        let binds = SqlBind {
            value: BindValue::Array(vec![json!("a"), json!("b")]),
            hint: SqlTypeHint::Uuid,
        };
        assert_eq!(binds.to_json(), json!(["a", "b"]));
    }

    // ---------------------------------------------------------------------------------------
    // DB-gated: drives the real statements through `psql` when DATABASE_URL is set.
    // ---------------------------------------------------------------------------------------

    struct PsqlSession {
        url: String,
        script: Vec<(String, Vec<SqlBind>)>,
    }

    impl PsqlSession {
        fn run_script(&self) -> Result<QueryOutcome, DatabaseError> {
            let mut script = String::new();
            for (sql, binds) in &self.script {
                script.push_str(&render_statement(sql, binds));
                script.push_str(";\n");
            }
            let url = self.url.as_str();
            let output = std::process::Command::new("psql")
                .args([
                    url,
                    "-X",
                    "-q",
                    "-t",
                    "-A",
                    "-F",
                    "\t",
                    "-v",
                    "ON_ERROR_STOP=1",
                    "-c",
                    &script,
                ])
                .output()
                .map_err(|error| DatabaseError::connection(error.to_string()))?;
            if !output.status.success() {
                let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                return Err(DatabaseError::query(message));
            }
            let text = String::from_utf8_lossy(&output.stdout);
            let mut rows = Vec::new();
            for line in text.lines() {
                let mut row = Row::new();
                for (index, cell) in line.split('\t').enumerate() {
                    row.insert(format!("c{index}"), Value::String(cell.to_owned()));
                }
                rows.push(row);
            }
            let row_count = rows.len();
            Ok(QueryOutcome {
                rows,
                row_count: Some(row_count),
            })
        }
    }

    fn render_statement(sql: &str, binds: &[SqlBind]) -> String {
        let mut rendered = sql.to_owned();
        for (index, bind) in binds.iter().enumerate().rev() {
            rendered = rendered.replace(&format!("${}", index + 1), &render_bind(bind));
        }
        rendered
    }

    fn render_bind(bind: &SqlBind) -> String {
        fn literal(value: &Value) -> String {
            match value {
                Value::Null => "NULL".to_owned(),
                Value::Bool(boolean) => if *boolean { "TRUE" } else { "FALSE" }.to_owned(),
                Value::Number(number) => number.to_string(),
                Value::String(text) => format!("'{}'", text.replace('\'', "''")),
                other => format!("'{}'", other.to_string().replace('\'', "''")),
            }
        }
        match &bind.value {
            BindValue::Scalar(value) => literal(value),
            BindValue::Array(values) => {
                let cells: Vec<String> = values
                    .iter()
                    .map(|value| match value {
                        Value::String(text) => format!("\"{}\"", text.replace('"', "\\\"")),
                        other => other.to_string(),
                    })
                    .collect();
                format!("'{{{}}}'", cells.join(","))
            }
        }
    }

    impl ReadOnlySession for PsqlSession {
        fn execute<'a>(
            &'a mut self,
            sql: &str,
            binds: Vec<SqlBind>,
        ) -> BoxFuture<'a, Result<QueryOutcome, DatabaseError>> {
            let sql = sql.to_owned();
            Box::pin(async move {
                if sql == "COMMIT" || sql == "ROLLBACK" {
                    self.script.clear();
                    return Ok(QueryOutcome::default());
                }
                self.script.push((sql, binds));
                // The harness has one connection per statement, so the buffered read-only
                // transaction is replayed with the query and its rows are returned here.
                if self
                    .script
                    .last()
                    .is_some_and(|(statement, _)| statement.starts_with("SELECT "))
                {
                    return self.run_script();
                }
                Ok(QueryOutcome::default())
            })
        }
    }

    struct PsqlConnector {
        url: String,
    }

    impl ReadOnlyConnector for PsqlConnector {
        fn connect<'a>(&'a self) -> BoxFuture<'a, Result<Box<dyn ReadOnlySession>, DatabaseError>> {
            let url = self.url.clone();
            Box::pin(async move {
                Ok(Box::new(PsqlSession {
                    url,
                    script: Vec::new(),
                }) as Box<dyn ReadOnlySession>)
            })
        }
    }

    fn psql_exec(url: &str, script: &str) {
        let output = std::process::Command::new("psql")
            .args([url, "-X", "-q", "-v", "ON_ERROR_STOP=1", "-c", script])
            .output()
            .expect("psql runs");
        assert!(
            output.status.success(),
            "psql failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn live_database_runs_the_compiled_dataset_in_a_read_only_transaction() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            eprintln!("skipping: DATABASE_URL is not set");
            return;
        };
        if std::process::Command::new("psql")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("skipping: psql is not installed");
            return;
        }
        psql_exec(
            &url,
            "DROP TABLE IF EXISTS pg_report_engine_test_lines;
             CREATE TABLE pg_report_engine_test_lines (
                 id uuid NOT NULL,
                 merchant_id uuid NOT NULL,
                 currency text NOT NULL,
                 amount_minor bigint NOT NULL,
                 created_at timestamptz NOT NULL
             );
             INSERT INTO pg_report_engine_test_lines VALUES
                 ('00000000-0000-4000-8000-000000000001', '11111111-1111-4111-8111-111111111111', 'LYD', 1500, '2026-01-02T10:00:00Z'),
                 ('00000000-0000-4000-8000-000000000002', '11111111-1111-4111-8111-111111111111', 'LYD', 2500, '2026-01-03T10:00:00Z'),
                 ('00000000-0000-4000-8000-000000000003', '11111111-1111-4111-8111-111111111111', 'USD', 700, '2026-01-04T10:00:00Z');",
        );

        let catalog = crate::authority::Catalog::new().with_model(
            crate::authority::CatalogModel::new(
                "test_lines",
                "pg_report_engine_test_lines",
                crate::authority::Domain::Ledger,
            )
            .with_column(
                crate::authority::CatalogColumn::new(
                    "currency",
                    crate::authority::Sensitivity::Public,
                )
                .with_type("string"),
            )
            .with_column(
                crate::authority::CatalogColumn::new(
                    "amount_minor",
                    crate::authority::Sensitivity::Internal,
                )
                .with_type("bigint"),
            )
            .with_column(
                crate::authority::CatalogColumn::new(
                    "created_at",
                    crate::authority::Sensitivity::Public,
                )
                .with_type("datetime"),
            ),
        );
        let dataset: crate::spec::DatasetSpec = serde_json::from_value(json!({
            "dataset_id": "totals",
            "from_model": "test_lines",
            "from_alias": "tl",
            "select": [
                {"alias": "currency", "column": "currency"},
                {"alias": "total", "column": "amount_minor", "aggregate": "SUM"}
            ],
            "group_by": ["currency"],
            "order_by": [{"field": "currency", "direction": "ASC"}],
            "limit": 10
        }))
        .expect("dataset");
        let compiled = crate::query::compile_dataset_query(
            &dataset,
            &catalog,
            &serde_json::Map::new(),
            &crate::query::CompilerOptions::new(),
        )
        .expect("compiles");

        let executor = PostgresReadOnlyExecutor::new(PsqlConnector { url: url.clone() });
        let result = block_on(
            executor.execute_read_only_query(
                ReadOnlyQuery::new(compiled.sql.clone(), compiled.binds.clone(), 5_000, 10)
                    .with_label("live-suite"),
            ),
        )
        .expect("live query");
        assert_eq!(result.row_count, 2);
        let cells: Vec<String> = result
            .rows
            .iter()
            .map(|row| {
                format!(
                    "{}={}",
                    row.get("c0").and_then(Value::as_str).unwrap_or(""),
                    row.get("c1").and_then(Value::as_str).unwrap_or("")
                )
            })
            .collect();
        assert_eq!(cells, vec!["LYD=4000", "USD=700"]);

        // A mutation still never reaches the server.
        let violation = block_on(executor.execute_read_only_query(ReadOnlyQuery::new(
            "DELETE FROM pg_report_engine_test_lines",
            Vec::new(),
            1_000,
            10,
        )))
        .unwrap_err();
        assert!(violation.is_read_only_violation());

        psql_exec(&url, "DROP TABLE IF EXISTS pg_report_engine_test_lines;");
    }
}
