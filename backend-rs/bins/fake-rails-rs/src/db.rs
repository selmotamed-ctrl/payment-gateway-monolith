//! The isolated SQLite store of the emulator (WAL, foreign keys, 5 s busy timeout).
//!
//! TS: `engine/db/index.ts` + `engine/db/schema.sql`. The schema is embedded; a connection is
//! shared behind a mutex because the emulator is a single-box tester service (the TS Bun SQLite
//! driver is also a single connection).

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, RwLock};

use chrono::{SecondsFormat, Utc};
use rusqlite::types::Value as SqlValue;
use rusqlite::{params_from_iter, Connection, OpenFlags};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::chaos::Scenario;
use crate::clock::BusinessZone;
use crate::error::{ApiError, ApiResult};

/// Legacy baseline SQL (kept for documentation; the runtime applies versioned migrations).
pub const SCHEMA_SQL: &str = include_str!("schema.sql");

/// RFC 3339 with milliseconds and `Z`, the exact shape of JS `new Date().toISOString()`.
#[must_use]
pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// RFC 9562 UUIDv7 (time ordered), the primary key of every row.
#[must_use]
pub fn uuid_v7() -> String {
    Uuid::now_v7().to_string()
}

const READ_POOL_SIZE: usize = 4;

fn env_is_truthy(key: &str) -> bool {
    std::env::var(key).ok().is_some_and(|value| {
        let trimmed = value.trim();
        trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
    })
}

type WriteCallback = Box<dyn FnOnce(ApiResult<&mut Connection>) -> bool + Send>;

struct WriteJob {
    run: WriteCallback,
}

fn run_writer_loop(connection: Arc<Mutex<Connection>>, rx: mpsc::Receiver<WriteJob>) {
    const MAX_BATCH: usize = 128;
    while let Ok(first) = rx.recv() {
        let mut batch = Vec::with_capacity(16);
        batch.push(first);
        while batch.len() < MAX_BATCH {
            match rx.try_recv() {
                Ok(job) => batch.push(job),
                Err(_) => break,
            }
        }
        let Ok(mut conn) = connection.lock() else {
            for job in batch {
                let _ = (job.run)(Err(ApiError::new(
                    500,
                    "DB_LOCK_POISONED",
                    "The database lock is poisoned",
                )));
            }
            continue;
        };
        if let Err(err) = conn.execute_batch("BEGIN IMMEDIATE") {
            let msg = err.to_string();
            for job in batch {
                let _ = (job.run)(Err(ApiError::new(
                    500,
                    "DB_BEGIN_FAILED",
                    format!("failed to begin SQLite write transaction: {msg}"),
                )));
            }
            continue;
        }
        if batch.len() == 1 {
            if let Some(job) = batch.pop() {
                let ok = (job.run)(Ok(&mut conn));
                if ok {
                    if let Err(err) = conn.execute_batch("COMMIT") {
                        tracing::error!(error = %err, "sqlite writer COMMIT failed");
                        let _ = conn.execute_batch("ROLLBACK");
                    }
                } else {
                    let _ = conn.execute_batch("ROLLBACK");
                }
            }
        } else {
            for job in batch {
                let sp_ok = conn.execute_batch("SAVEPOINT batch_job").is_ok();
                let ok = (job.run)(Ok(&mut conn));
                if sp_ok {
                    if ok {
                        let _ = conn.execute_batch("RELEASE SAVEPOINT batch_job");
                    } else {
                        let _ = conn.execute_batch(
                            "ROLLBACK TO SAVEPOINT batch_job; RELEASE SAVEPOINT batch_job",
                        );
                    }
                }
            }
            if let Err(err) = conn.execute_batch("COMMIT") {
                tracing::error!(error = %err, "sqlite group-commit COMMIT failed");
                let _ = conn.execute_batch("ROLLBACK");
            }
        }
    }
}

#[derive(Clone)]
pub struct Db {
    connection: Arc<Mutex<Connection>>,
    writer_tx: Arc<Mutex<mpsc::Sender<WriteJob>>>,
    read_pool: Arc<Vec<Mutex<Connection>>>,
    read_cursor: Arc<AtomicUsize>,
    /// The configured business calendar. The emulator has a single store per process, so the
    /// zone travels with the handle instead of being re-read from the environment per request.
    business_zone: BusinessZone,
    /// Default execution-plane namespace (`SANDBOX` unless configured to `LIVE`).
    default_plane: String,
    /// In-memory scenario cache keyed by canonical rail code, invalidated on save/reset.
    scenario_cache: Arc<RwLock<HashMap<String, Arc<Scenario>>>>,
    /// Guards default account seeding per execution plane (cleared after a plane-scoped reset).
    default_accounts_seeded: Arc<RwLock<HashSet<String>>>,
    /// Guards `ensure_merchant_presets` per (plane, merchant_id).
    seeded_merchants: Arc<RwLock<HashSet<String>>>,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db").finish_non_exhaustive()
    }
}

impl Db {
    pub fn open(path: &str) -> ApiResult<Self> {
        Self::open_with_zone(path, BusinessZone::TRIPOLI)
    }

    /// Opens (and migrates) the store with the process's configured business calendar.
    pub fn open_with_zone(path: &str, business_zone: BusinessZone) -> ApiResult<Self> {
        Self::open_with_zone_and_plane(path, business_zone, "SANDBOX")
    }

    /// Opens (and migrates) the store with the process calendar and default plane namespace.
    pub fn open_with_zone_and_plane(
        path: &str,
        business_zone: BusinessZone,
        default_plane: &str,
    ) -> ApiResult<Self> {
        let default_plane = default_plane.trim().to_ascii_uppercase();
        if !matches!(default_plane.as_str(), "SANDBOX" | "LIVE") {
            return Err(ApiError::new(
                500,
                "CONFIG_ERROR",
                "execution plane must be SANDBOX or LIVE",
            ));
        }
        if path != ":memory:" {
            if let Some(parent) = Path::new(path).parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|error| {
                        ApiError::new(
                            500,
                            "DB_DIRECTORY",
                            format!("could not create the data directory: {error}"),
                        )
                    })?;
                }
            }
        }
        let mut connection = Connection::open(path).map_err(|error| {
            ApiError::new(
                500,
                "DB_OPEN_FAILED",
                format!("could not open the Fake Rails database: {error}"),
            )
        })?;
        let fast_sync =
            env_is_truthy("FAKE_RAILS_NO_SYNC") || env_is_truthy("FAKE_RAILS_FAST_TEST");
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;\n\
             PRAGMA synchronous = NORMAL;\n\
             PRAGMA foreign_keys = ON;\n\
             PRAGMA busy_timeout = 5000;\n\
             PRAGMA cache_size = -64000;\n\
             PRAGMA temp_store = MEMORY;\n\
             PRAGMA mmap_size = 268435456;",
        )?;
        if fast_sync {
            connection.execute_batch(
                "PRAGMA synchronous = OFF;\n\
                 PRAGMA wal_autocheckpoint = 10000;\n\
                 PRAGMA temp_store = MEMORY;\n\
                 PRAGMA mmap_size = 268435456;\n\
                 PRAGMA cache_size = -64000;",
            )?;
        }
        let previous_schema_version = crate::migrations::schema_version(&connection)?;
        crate::migrations::apply_sqlite_migrations(&mut connection)?;
        // Existing pre-namespace rows inherit the configured default plane on upgrade.
        if default_plane == "LIVE" && previous_schema_version > 0 && previous_schema_version < 5 {
            for table in [
                "fake_transactions",
                "fake_step_events",
                "fake_webhook_deliveries",
                "fake_statements",
                "fake_portal_audit",
                "fake_accounts",
                "fake_account_holds",
                "fake_account_movements",
                "fake_clearing_entries",
                "fake_account_resets",
                "fake_merchant_clearing_pools",
                "fake_rail_scenarios",
                "fake_provider_credentials",
            ] {
                connection.execute_batch(&format!(
                    "UPDATE {table} SET execution_plane = 'LIVE' WHERE execution_plane = 'SANDBOX'"
                ))?;
            }
        }
        let connection = Arc::new(Mutex::new(connection));
        let (writer_tx, writer_rx) = mpsc::channel::<WriteJob>();
        let writer_conn = Arc::clone(&connection);
        std::thread::Builder::new()
            .name("fake-rails-db-writer".to_owned())
            .spawn(move || run_writer_loop(writer_conn, writer_rx))
            .map_err(|error| {
                ApiError::new(
                    500,
                    "DB_WRITER_SPAWN_FAILED",
                    format!("could not spawn Fake Rails writer thread: {error}"),
                )
            })?;
        let mut db = Self {
            connection,
            writer_tx: Arc::new(Mutex::new(writer_tx)),
            read_pool: Arc::new(Vec::new()),
            read_cursor: Arc::new(AtomicUsize::new(0)),
            business_zone,
            default_plane,
            scenario_cache: Arc::new(RwLock::new(HashMap::new())),
            default_accounts_seeded: Arc::new(RwLock::new(HashSet::new())),
            seeded_merchants: Arc::new(RwLock::new(HashSet::new())),
        };
        if path != ":memory:" {
            let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_URI
                | OpenFlags::SQLITE_OPEN_NO_MUTEX;
            let mut readers = Vec::with_capacity(READ_POOL_SIZE);
            for _ in 0..READ_POOL_SIZE {
                let reader = Connection::open_with_flags(path, flags).map_err(|error| {
                    ApiError::new(
                        500,
                        "DB_READ_OPEN_FAILED",
                        format!("could not open Fake Rails read connection: {error}"),
                    )
                })?;
                reader.execute_batch(
                    "PRAGMA query_only = ON;\n\
                     PRAGMA busy_timeout = 5000;\n\
                     PRAGMA cache_size = -16000;\n\
                     PRAGMA temp_store = MEMORY;\n\
                     PRAGMA mmap_size = 268435456;",
                )?;
                readers.push(Mutex::new(reader));
            }
            db.read_pool = Arc::new(readers);
        }
        Ok(db)
    }

    pub fn memory() -> ApiResult<Self> {
        Self::open(":memory:")
    }

    /// The business calendar this store was opened with.
    #[must_use]
    pub fn business_zone(&self) -> BusinessZone {
        self.business_zone
    }

    /// The default execution-plane namespace for unscoped helpers.
    #[must_use]
    pub fn plane(&self) -> &str {
        &self.default_plane
    }

    /// Current applied SQLite schema version.
    pub fn schema_version(&self) -> ApiResult<i64> {
        self.with(|connection| crate::migrations::schema_version(connection))
    }

    /// The current business date (`YYYY-MM-DD`) in the configured zone.
    #[must_use]
    pub fn business_date(&self) -> String {
        self.business_zone.today()
    }

    /// Runs a closure while holding the connection. Never `.await` inside.
    pub fn with<T>(&self, f: impl FnOnce(&mut Connection) -> ApiResult<T>) -> ApiResult<T> {
        let mut guard: MutexGuard<'_, Connection> = self
            .connection
            .lock()
            .map_err(|_| ApiError::new(500, "DB_LOCK_POISONED", "The database lock is poisoned"))?;
        f(&mut guard)
    }

    /// Runs a read-only closure on a round-robin connection from `read_pool`, falling back to
    /// the writer connection when opened as `:memory:`. Never `.await` inside.
    pub fn with_read<T>(&self, f: impl FnOnce(&mut Connection) -> ApiResult<T>) -> ApiResult<T> {
        if self.read_pool.is_empty() {
            return self.with(f);
        }
        let idx = self.read_cursor.fetch_add(1, Ordering::Relaxed) % self.read_pool.len();
        let mut guard: MutexGuard<'_, Connection> = self.read_pool[idx].lock().map_err(|_| {
            ApiError::new(
                500,
                "DB_READ_LOCK_POISONED",
                "The read database lock is poisoned",
            )
        })?;
        f(&mut guard)
    }

    pub(crate) fn cached_scenario(&self, canonical_code: &str) -> Option<Arc<Scenario>> {
        self.scenario_cache
            .read()
            .ok()
            .and_then(|guard| guard.get(canonical_code).cloned())
    }

    pub(crate) fn cache_scenario(&self, canonical_code: String, scenario: Arc<Scenario>) {
        if let Ok(mut guard) = self.scenario_cache.write() {
            guard.insert(canonical_code, scenario);
        }
    }

    pub(crate) fn clear_scenario_cache(&self) {
        if let Ok(mut guard) = self.scenario_cache.write() {
            guard.clear();
        }
    }

    pub(crate) fn default_accounts_seeded(&self, plane: &str) -> bool {
        self.default_accounts_seeded
            .read()
            .ok()
            .is_some_and(|guard| guard.contains(plane))
    }

    pub(crate) fn mark_default_accounts_seeded(&self, plane: &str) {
        if let Ok(mut guard) = self.default_accounts_seeded.write() {
            guard.insert(plane.to_owned());
        }
    }

    pub(crate) fn clear_default_accounts_seeded(&self, plane: &str) {
        if let Ok(mut guard) = self.default_accounts_seeded.write() {
            guard.remove(plane);
        }
        let prefix = format!("{plane}\0");
        if let Ok(mut guard) = self.seeded_merchants.write() {
            guard.retain(|key| !key.starts_with(&prefix));
        }
    }

    pub(crate) fn is_merchant_seeded(&self, plane: &str, merchant_id: &str) -> bool {
        let key = format!("{plane}\0{merchant_id}");
        self.seeded_merchants
            .read()
            .ok()
            .is_some_and(|guard| guard.contains(&key))
    }

    pub(crate) fn mark_merchant_seeded(&self, plane: &str, merchant_id: String) {
        if let Ok(mut guard) = self.seeded_merchants.write() {
            guard.insert(format!("{plane}\0{merchant_id}"));
        }
    }

    pub(crate) fn clear_merchant_seeded(&self, plane: &str, merchant_id: &str) {
        if let Ok(mut guard) = self.seeded_merchants.write() {
            guard.remove(&format!("{plane}\0{merchant_id}"));
        }
    }

    pub fn execute(&self, sql: &str, params: Vec<SqlValue>) -> ApiResult<usize> {
        self.with(|connection| {
            let mut statement = connection.prepare_cached(sql)?;
            Ok(statement.execute(params_from_iter(params))?)
        })
    }

    pub fn query_json(&self, sql: &str, params: Vec<SqlValue>) -> ApiResult<Vec<Value>> {
        self.with(|connection| {
            let mut statement = connection.prepare_cached(sql)?;
            let mut rows = statement.query(params_from_iter(params))?;
            let mut output = Vec::new();
            while let Some(row) = rows.next()? {
                output.push(row_to_json(row)?);
            }
            Ok(output)
        })
    }

    pub fn query_one_json(&self, sql: &str, params: Vec<SqlValue>) -> ApiResult<Option<Value>> {
        self.with(|connection| {
            let mut statement = connection.prepare_cached(sql)?;
            let mut rows = statement.query(params_from_iter(params))?;
            match rows.next()? {
                Some(row) => Ok(Some(row_to_json(row)?)),
                None => Ok(None),
            }
        })
    }

    pub fn count(&self, sql: &str, params: Vec<SqlValue>) -> ApiResult<i64> {
        self.with(|connection| {
            let mut statement = connection.prepare_cached(sql)?;
            let value: i64 = statement.query_row(params_from_iter(params), |row| row.get(0))?;
            Ok(value)
        })
    }

    pub fn transaction<T>(&self, f: impl FnOnce(&mut Connection) -> ApiResult<T>) -> ApiResult<T> {
        self.with(|connection| {
            connection.execute_batch("BEGIN IMMEDIATE")?;
            match f(connection) {
                Ok(value) => {
                    connection.execute_batch("COMMIT")?;
                    Ok(value)
                }
                Err(error) => {
                    let _ = connection.execute_batch("ROLLBACK");
                    Err(error)
                }
            }
        })
    }

    async fn enqueue_write<T, F>(&self, f: F) -> ApiResult<T>
    where
        F: FnOnce(&mut Connection) -> ApiResult<T> + Send + 'static,
        T: Send + 'static,
    {
        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        let job = WriteJob {
            run: Box::new(move |conn_res| match conn_res {
                Ok(conn) => {
                    let res = f(conn);
                    let ok = res.is_ok();
                    let _ = resp_tx.send(res);
                    ok
                }
                Err(err) => {
                    let _ = resp_tx.send(Err(err));
                    false
                }
            }),
        };
        {
            let sender = self.writer_tx.lock().map_err(|_| {
                ApiError::new(
                    500,
                    "DB_WRITER_LOCK_POISONED",
                    "The database writer channel lock is poisoned",
                )
            })?;
            sender.send(job).map_err(|_| {
                ApiError::new(
                    500,
                    "DB_WRITER_STOPPED",
                    "The database writer thread has stopped",
                )
            })?;
        }
        resp_rx.await.map_err(|_| {
            ApiError::new(
                500,
                "DB_WRITER_DROPPED",
                "database writer dropped response before completing job",
            )
        })?
    }

    /// Runs a database write closure on the dedicated single-writer background thread (coalesced
    /// into a group-commit transaction when multiple jobs are queued).
    pub async fn with_async<T, F>(&self, f: F) -> ApiResult<T>
    where
        F: FnOnce(&mut Connection) -> ApiResult<T> + Send + 'static,
        T: Send + 'static,
    {
        self.enqueue_write(f).await
    }

    /// Runs a `BEGIN IMMEDIATE` transaction on the dedicated single-writer background thread
    /// (coalesced into a group-commit transaction when multiple jobs are queued).
    pub async fn transaction_async<T, F>(&self, f: F) -> ApiResult<T>
    where
        F: FnOnce(&mut Connection) -> ApiResult<T> + Send + 'static,
        T: Send + 'static,
    {
        self.enqueue_write(f).await
    }

    /// Runs a blocking read-only database closure on Tokio's blocking thread pool using
    /// `read_pool` so concurrent reads do not contend on the writer mutex.
    pub async fn read_async<T, F>(&self, f: F) -> ApiResult<T>
    where
        F: FnOnce(&mut Connection) -> ApiResult<T> + Send + 'static,
        T: Send + 'static,
    {
        let db = self.clone();
        tokio::task::spawn_blocking(move || db.with_read(f))
            .await
            .map_err(|error| {
                ApiError::new(
                    500,
                    "DB_TASK_JOIN_FAILED",
                    format!("database read task failed: {error}"),
                )
            })?
    }

    pub async fn execute_async(&self, sql: String, params: Vec<SqlValue>) -> ApiResult<usize> {
        self.with_async(move |connection| {
            let mut statement = connection.prepare_cached(&sql)?;
            Ok(statement.execute(params_from_iter(params))?)
        })
        .await
    }

    pub async fn query_json_async(
        &self,
        sql: String,
        params: Vec<SqlValue>,
    ) -> ApiResult<Vec<Value>> {
        self.read_async(move |connection| {
            let mut statement = connection.prepare_cached(&sql)?;
            let mut rows = statement.query(params_from_iter(params))?;
            let mut output = Vec::new();
            while let Some(row) = rows.next()? {
                output.push(row_to_json(row)?);
            }
            Ok(output)
        })
        .await
    }

    pub async fn query_one_json_async(
        &self,
        sql: String,
        params: Vec<SqlValue>,
    ) -> ApiResult<Option<Value>> {
        self.read_async(move |connection| {
            let mut statement = connection.prepare_cached(&sql)?;
            let mut rows = statement.query(params_from_iter(params))?;
            match rows.next()? {
                Some(row) => Ok(Some(row_to_json(row)?)),
                None => Ok(None),
            }
        })
        .await
    }
}

fn row_to_json(row: &rusqlite::Row<'_>) -> ApiResult<Value> {
    let names = row.as_ref().column_names();
    let mut object = Map::new();
    for (index, name) in names.enumerate() {
        let value = row.get::<_, SqlValue>(index)?;
        object.insert((*name).to_owned(), sql_to_json(value));
    }
    Ok(Value::Object(object))
}

#[must_use]
pub fn sql_to_json(value: SqlValue) -> Value {
    match value {
        SqlValue::Null => Value::Null,
        SqlValue::Integer(number) => Value::from(number),
        SqlValue::Real(number) => Value::from(number),
        SqlValue::Text(text) => Value::String(text),
        SqlValue::Blob(bytes) => Value::String(String::from_utf8_lossy(&bytes).into_owned()),
    }
}

#[must_use]
pub fn json_to_sql(value: &Value) -> SqlValue {
    match value {
        Value::Null => SqlValue::Null,
        Value::Bool(flag) => SqlValue::Integer(i64::from(*flag)),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                SqlValue::Integer(integer)
            } else {
                SqlValue::Real(number.as_f64().unwrap_or_default())
            }
        }
        Value::String(text) => SqlValue::Text(text.clone()),
        other => SqlValue::Text(other.to_string()),
    }
}

#[must_use]
pub fn text(value: impl Into<String>) -> SqlValue {
    SqlValue::Text(value.into())
}

#[must_use]
pub fn int(value: i64) -> SqlValue {
    SqlValue::Integer(value)
}

/// Typed view of one `fake_transactions` row.
#[derive(Debug, Clone)]
pub struct Transaction {
    pub id: String,
    pub gateway_code: String,
    pub rail_code: String,
    pub execution_plane: String,
    pub env: String,
    pub our_reference: String,
    pub provider_reference: String,
    pub network_reference: Option<String>,
    pub idempotency_key: Option<String>,
    pub requested_amount_wire: String,
    pub normalized_amount_lyd: String,
    pub settled_amount_lyd: Option<String>,
    pub gateway_fee_lyd: String,
    pub currency: String,
    pub collection_mode: String,
    pub customer_identifier_masked: Option<String>,
    pub expected_otp: Option<String>,
    pub merchant_id: Option<String>,
    pub qr_payload: Option<String>,
    pub deep_link_url: Option<String>,
    pub redirect_url: Option<String>,
    pub account_id: Option<String>,
    pub held_amount_lyd: Option<String>,
    pub status: String,
    pub assigned_fail_phase: Option<String>,
    pub assigned_failure_mode: Option<String>,
    pub inquiry_override_status: Option<String>,
    pub return_url: Option<String>,
    pub cancel_url: Option<String>,
    pub webhook_url: Option<String>,
    pub is_seeded_historical: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl Transaction {
    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            gateway_code: row.get("gateway_code")?,
            rail_code: row.get("rail_code")?,
            execution_plane: row.get("execution_plane")?,
            env: row.get("env")?,
            our_reference: row.get("our_reference")?,
            provider_reference: row.get("provider_reference")?,
            network_reference: row.get("network_reference")?,
            idempotency_key: row.get("idempotency_key")?,
            requested_amount_wire: row.get("requested_amount_wire")?,
            normalized_amount_lyd: row.get("normalized_amount_lyd")?,
            settled_amount_lyd: row.get("settled_amount_lyd")?,
            gateway_fee_lyd: row.get("gateway_fee_lyd")?,
            currency: row.get("currency")?,
            collection_mode: row.get("collection_mode")?,
            customer_identifier_masked: row.get("customer_identifier_masked")?,
            expected_otp: row.get("expected_otp")?,
            merchant_id: row.get("merchant_id")?,
            qr_payload: row.get("qr_payload")?,
            deep_link_url: row.get("deep_link_url")?,
            redirect_url: row.get("redirect_url")?,
            account_id: row.get("account_id")?,
            held_amount_lyd: row.get("held_amount_lyd")?,
            status: row.get("status")?,
            assigned_fail_phase: row.get("assigned_fail_phase")?,
            assigned_failure_mode: row.get("assigned_failure_mode")?,
            inquiry_override_status: row.get("inquiry_override_status")?,
            return_url: row.get("return_url")?,
            cancel_url: row.get("cancel_url")?,
            webhook_url: row.get("webhook_url")?,
            is_seeded_historical: row.get("is_seeded_historical")?,
            created_at: row.get("created_at")?,
            updated_at: row.get("updated_at")?,
        })
    }
}

pub fn insert_transaction(db: &Db, row: &Transaction) -> ApiResult<()> {
    db.with(|connection| insert_transaction_conn(connection, row))
}

/// Inserts a transaction on an explicit connection (used inside a caller-owned transaction).
pub fn insert_transaction_conn(
    connection: &rusqlite::Connection,
    row: &Transaction,
) -> ApiResult<()> {
    let mut statement = connection.prepare_cached(
        "INSERT OR REPLACE INTO fake_transactions (
            id, gateway_code, rail_code, execution_plane, env, our_reference, provider_reference, network_reference,
            idempotency_key, requested_amount_wire, normalized_amount_lyd, settled_amount_lyd,
            gateway_fee_lyd, currency, collection_mode, customer_identifier_masked, expected_otp,
            merchant_id, qr_payload, deep_link_url, redirect_url, account_id, held_amount_lyd,
            status, assigned_fail_phase, assigned_failure_mode, inquiry_override_status,
            return_url, cancel_url, webhook_url, is_seeded_historical, created_at, updated_at
         ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )?;
    statement.execute(rusqlite::params![
        row.id,
        row.gateway_code,
        row.rail_code,
        row.execution_plane,
        row.env,
        row.our_reference,
        row.provider_reference,
        row.network_reference,
        row.idempotency_key,
        row.requested_amount_wire,
        row.normalized_amount_lyd,
        row.settled_amount_lyd,
        row.gateway_fee_lyd,
        row.currency,
        row.collection_mode,
        row.customer_identifier_masked,
        row.expected_otp,
        row.merchant_id,
        row.qr_payload,
        row.deep_link_url,
        row.redirect_url,
        row.account_id,
        row.held_amount_lyd,
        row.status,
        row.assigned_fail_phase,
        row.assigned_failure_mode,
        row.inquiry_override_status,
        row.return_url,
        row.cancel_url,
        row.webhook_url,
        row.is_seeded_historical,
        row.created_at,
        row.updated_at,
    ])?;
    Ok(())
}

fn find_transaction_conn(
    connection: &Connection,
    sql: &str,
    params: Vec<SqlValue>,
) -> ApiResult<Option<Transaction>> {
    let mut statement = connection.prepare_cached(sql)?;
    let mut rows = statement.query(params_from_iter(params))?;
    match rows.next()? {
        Some(row) => Ok(Some(Transaction::from_row(row)?)),
        None => Ok(None),
    }
}

fn find_transaction(db: &Db, sql: &str, params: Vec<SqlValue>) -> ApiResult<Option<Transaction>> {
    db.with(|connection| find_transaction_conn(connection, sql, params))
}

pub fn find_transaction_by_reference_conn(
    connection: &Connection,
    gateway_code: &str,
    reference: &str,
) -> ApiResult<Option<Transaction>> {
    if let Some(tx) = find_transaction_conn(
        connection,
        "SELECT * FROM fake_transactions
         WHERE gateway_code = ? AND our_reference = ?
         ORDER BY created_at DESC LIMIT 1",
        vec![text(gateway_code), text(reference)],
    )? {
        return Ok(Some(tx));
    }
    if let Some(tx) = find_transaction_conn(
        connection,
        "SELECT * FROM fake_transactions
         WHERE gateway_code = ? AND provider_reference = ?
         LIMIT 1",
        vec![text(gateway_code), text(reference)],
    )? {
        return Ok(Some(tx));
    }
    find_transaction_conn(
        connection,
        "SELECT * FROM fake_transactions
         WHERE gateway_code = ? AND network_reference = ?
         ORDER BY created_at DESC LIMIT 1",
        vec![text(gateway_code), text(reference)],
    )
}

pub fn find_transaction_by_reference_in_plane_conn(
    connection: &Connection,
    gateway_code: &str,
    reference: &str,
    execution_plane: &str,
) -> ApiResult<Option<Transaction>> {
    if let Some(tx) = find_transaction_conn(
        connection,
        "SELECT * FROM fake_transactions
         WHERE gateway_code = ? AND execution_plane = ? AND our_reference = ?
         ORDER BY created_at DESC LIMIT 1",
        vec![text(gateway_code), text(execution_plane), text(reference)],
    )? {
        return Ok(Some(tx));
    }
    if let Some(tx) = find_transaction_conn(
        connection,
        "SELECT * FROM fake_transactions
         WHERE gateway_code = ? AND execution_plane = ? AND provider_reference = ?
         LIMIT 1",
        vec![text(gateway_code), text(execution_plane), text(reference)],
    )? {
        return Ok(Some(tx));
    }
    find_transaction_conn(
        connection,
        "SELECT * FROM fake_transactions
         WHERE gateway_code = ? AND execution_plane = ? AND network_reference = ?
         ORDER BY created_at DESC LIMIT 1",
        vec![text(gateway_code), text(execution_plane), text(reference)],
    )
}

pub fn find_transaction_any_in_plane(
    db: &Db,
    reference: &str,
    execution_plane: &str,
) -> ApiResult<Option<Transaction>> {
    find_transaction(
        db,
        "SELECT * FROM fake_transactions
         WHERE execution_plane = ? AND (our_reference = ? OR provider_reference = ? OR network_reference = ? OR id = ?)
         ORDER BY created_at DESC LIMIT 1",
        vec![
            text(execution_plane),
            text(reference),
            text(reference),
            text(reference),
            text(reference),
        ],
    )
}

pub fn find_transaction_by_id_in_plane(
    db: &Db,
    id: &str,
    execution_plane: &str,
) -> ApiResult<Option<Transaction>> {
    find_transaction(
        db,
        "SELECT * FROM fake_transactions WHERE id = ? AND execution_plane = ? LIMIT 1",
        vec![text(id), text(execution_plane)],
    )
}

pub fn find_transaction_by_reference(
    db: &Db,
    gateway_code: &str,
    reference: &str,
) -> ApiResult<Option<Transaction>> {
    find_transaction(
        db,
        "SELECT * FROM fake_transactions
         WHERE gateway_code = ? AND (our_reference = ? OR provider_reference = ? OR network_reference = ?)
         ORDER BY created_at DESC LIMIT 1",
        vec![
            text(gateway_code),
            text(reference),
            text(reference),
            text(reference),
        ],
    )
}

pub fn find_transaction_any(db: &Db, reference: &str) -> ApiResult<Option<Transaction>> {
    find_transaction(
        db,
        "SELECT * FROM fake_transactions
         WHERE our_reference = ? OR provider_reference = ? OR network_reference = ? OR id = ?
         ORDER BY created_at DESC LIMIT 1",
        vec![
            text(reference),
            text(reference),
            text(reference),
            text(reference),
        ],
    )
}

pub fn find_transaction_by_id(db: &Db, id: &str) -> ApiResult<Option<Transaction>> {
    find_transaction(
        db,
        "SELECT * FROM fake_transactions WHERE id = ? LIMIT 1",
        vec![text(id)],
    )
}

const TRANSACTION_COLUMNS: &[&str] = &[
    "gateway_code",
    "rail_code",
    "execution_plane",
    "env",
    "our_reference",
    "provider_reference",
    "network_reference",
    "idempotency_key",
    "requested_amount_wire",
    "normalized_amount_lyd",
    "settled_amount_lyd",
    "gateway_fee_lyd",
    "currency",
    "collection_mode",
    "customer_identifier_masked",
    "expected_otp",
    "merchant_id",
    "qr_payload",
    "deep_link_url",
    "redirect_url",
    "account_id",
    "held_amount_lyd",
    "status",
    "assigned_fail_phase",
    "assigned_failure_mode",
    "inquiry_override_status",
    "return_url",
    "cancel_url",
    "webhook_url",
    "is_seeded_historical",
];

/// Updates the given columns on an explicit connection (used inside a caller-owned transaction).
pub fn update_transaction_conn(
    connection: &Connection,
    id: &str,
    patch: &[(&str, Value)],
) -> ApiResult<()> {
    let mut assignments = Vec::new();
    let mut params = Vec::new();
    for (column, value) in patch {
        if !TRANSACTION_COLUMNS.contains(column) {
            return Err(ApiError::new(
                500,
                "INVALID_UPDATE_COLUMN",
                format!("unknown transaction column '{column}'"),
            ));
        }
        assignments.push(format!("{column} = ?"));
        params.push(json_to_sql(value));
    }
    if assignments.is_empty() {
        return Ok(());
    }
    assignments.push("updated_at = ?".to_owned());
    params.push(text(now_iso()));
    params.push(text(id));
    let sql = format!(
        "UPDATE fake_transactions SET {} WHERE id = ?",
        assignments.join(", ")
    );
    let mut statement = connection.prepare_cached(&sql)?;
    statement.execute(params_from_iter(params))?;
    Ok(())
}

/// Updates the given columns and always refreshes `updated_at`. Column names are validated
/// against the table's own allowlist, so no caller can inject SQL.
pub fn update_transaction(db: &Db, id: &str, patch: &[(&str, Value)]) -> ApiResult<()> {
    db.with(|connection| update_transaction_conn(connection, id, patch))
}

pub struct NewStepEvent<'a> {
    pub transaction_id: Option<&'a str>,
    pub gateway_code: &'a str,
    pub phase: &'a str,
    pub method: &'a str,
    pub path: &'a str,
    pub request_headers_json: &'a str,
    pub request_body_raw: &'a str,
    pub response_status: Option<i64>,
    pub response_body_raw: Option<&'a str>,
    pub injected_fault: Option<&'a str>,
    pub duration_ms: i64,
}

/// A seeded historical step event with its own id and timestamps.
pub struct SeedStepEvent {
    pub id: String,
    pub transaction_id: Option<String>,
    pub gateway_code: String,
    pub phase: String,
    pub method: String,
    pub path: String,
    pub request_headers_json: String,
    pub request_body_raw: String,
    pub response_status: Option<i64>,
    pub response_body_raw: Option<String>,
    pub injected_fault: Option<String>,
    pub duration_ms: i64,
    pub created_at: String,
}

fn step_event_plane(connection: &Connection, transaction_id: Option<&str>) -> ApiResult<String> {
    let Some(transaction_id) = transaction_id else {
        return Ok("SANDBOX".to_owned());
    };
    let plane: Option<String> = connection
        .query_row(
            "SELECT execution_plane FROM fake_transactions WHERE id = ?",
            rusqlite::params![transaction_id],
            |row| row.get(0),
        )
        .ok();
    Ok(plane.unwrap_or_else(|| "SANDBOX".to_owned()))
}

pub fn insert_step_event_new_conn(
    connection: &Connection,
    event: &NewStepEvent<'_>,
) -> ApiResult<String> {
    let id = uuid_v7();
    // S-SEC-10: the write layer enforces redaction too, so a future caller cannot bypass it.
    let request_headers_json = crate::redact::redact_headers_json(event.request_headers_json)
        .unwrap_or_else(|| event.request_headers_json.to_owned());
    let request_body_raw = crate::redact::redact_body(event.request_body_raw);
    let response_body_raw = event.response_body_raw.map(crate::redact::redact_body);
    let plane =
        step_event_plane(connection, event.transaction_id).unwrap_or_else(|_| "SANDBOX".to_owned());
    let mut statement = connection.prepare_cached(
        "INSERT OR REPLACE INTO fake_step_events (
            id, transaction_id, execution_plane, gateway_code, phase, method, path, request_headers_json,
            request_body_raw, response_status, response_body_raw, injected_fault, duration_ms, created_at
         ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
    )?;
    statement.execute(params_from_iter(vec![
        text(id.clone()),
        event.transaction_id.map_or(SqlValue::Null, text),
        text(plane),
        text(event.gateway_code),
        text(event.phase),
        text(event.method),
        text(event.path),
        text(request_headers_json),
        text(request_body_raw),
        event.response_status.map_or(SqlValue::Null, int),
        response_body_raw.map_or(SqlValue::Null, text),
        event.injected_fault.map_or(SqlValue::Null, text),
        int(event.duration_ms),
        text(now_iso()),
    ]))?;
    Ok(id)
}

pub fn insert_step_event(db: &Db, event: &NewStepEvent<'_>) -> ApiResult<String> {
    db.with(|connection| insert_step_event_new_conn(connection, event))
}

/// Inserts a seeded historical event on an explicit connection.
pub fn insert_step_event_conn(
    connection: &rusqlite::Connection,
    event: &SeedStepEvent,
) -> ApiResult<()> {
    // S-SEC-10: seeded history goes through the same header/body redaction as live events.
    let request_headers_json = crate::redact::redact_headers_json(&event.request_headers_json)
        .unwrap_or_else(|| event.request_headers_json.clone());
    let request_body_raw = crate::redact::redact_body(&event.request_body_raw);
    let response_body_raw = event
        .response_body_raw
        .as_deref()
        .map(crate::redact::redact_body);
    let plane = step_event_plane(connection, event.transaction_id.as_deref())
        .unwrap_or_else(|_| "SANDBOX".to_owned());
    connection.execute(
        "INSERT OR REPLACE INTO fake_step_events (
            id, transaction_id, execution_plane, gateway_code, phase, method, path, request_headers_json,
            request_body_raw, response_status, response_body_raw, injected_fault, duration_ms, created_at
         ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
        rusqlite::params![
            event.id,
            event.transaction_id,
            plane,
            event.gateway_code,
            event.phase,
            event.method,
            event.path,
            request_headers_json,
            request_body_raw,
            event.response_status,
            response_body_raw,
            event.injected_fault,
            event.duration_ms,
            event.created_at,
        ],
    )?;
    Ok(())
}

pub fn list_step_events(db: &Db, transaction_id: &str) -> ApiResult<Vec<Value>> {
    let mut rows = db.query_json(
        "SELECT * FROM fake_step_events WHERE transaction_id = ? ORDER BY created_at ASC",
        vec![text(transaction_id)],
    )?;
    // S-SEC-10: pre-existing rows (and seeded history) may still contain raw credentials; the read
    // path redacts them so no portal view can display a token or cookie.
    for row in &mut rows {
        crate::redact::redact_step_event(row);
    }
    Ok(rows)
}

#[derive(Debug, Default, Clone)]
pub struct TransactionFilters {
    pub execution_plane: Option<String>,
    pub rail_code: Option<String>,
    pub gateway_code: Option<String>,
    pub status: Option<String>,
    pub reference: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

pub fn list_transactions(db: &Db, filters: &TransactionFilters) -> ApiResult<(Vec<Value>, i64)> {
    let mut clauses: Vec<&str> = Vec::new();
    let mut params: Vec<SqlValue> = Vec::new();
    if let Some(value) = &filters.execution_plane {
        clauses.push("execution_plane = ?");
        params.push(text(value));
    }
    if let Some(value) = &filters.rail_code {
        clauses.push("rail_code = ?");
        params.push(text(value));
    }
    if let Some(value) = &filters.gateway_code {
        clauses.push("gateway_code = ?");
        params.push(text(value));
    }
    if let Some(value) = &filters.status {
        clauses.push("status = ?");
        params.push(text(value));
    }
    if let Some(value) = &filters.reference {
        clauses.push(
            "(our_reference LIKE ? OR provider_reference LIKE ? OR network_reference LIKE ?)",
        );
        let term = format!("%{value}%");
        params.push(text(term.clone()));
        params.push(text(term.clone()));
        params.push(text(term));
    }
    if let Some(value) = &filters.from {
        clauses.push("created_at >= ?");
        params.push(text(value));
    }
    if let Some(value) = &filters.to {
        clauses.push("created_at <= ?");
        params.push(text(value));
    }
    let where_clause = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let limit = i64::from(filters.limit.unwrap_or(100).clamp(1, 1000));
    let offset = i64::from(filters.offset.unwrap_or(0));
    let total = db.count(
        &format!("SELECT COUNT(*) FROM fake_transactions {where_clause}"),
        params.clone(),
    )?;
    let mut page_params = params;
    page_params.push(int(limit));
    page_params.push(int(offset));
    let rows = db.query_json(
        &format!(
            "SELECT * FROM fake_transactions {where_clause} ORDER BY created_at DESC LIMIT ? OFFSET ?"
        ),
        page_params,
    )?;
    Ok((rows, total))
}

pub fn list_step_events_optional(db: &Db, transaction_id: &str) -> ApiResult<Option<Vec<Value>>> {
    Ok(Some(list_step_events(db, transaction_id)?))
}

pub fn table_exists(db: &Db, table: &str) -> ApiResult<bool> {
    let row = db.query_one_json(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?",
        vec![text(table)],
    )?;
    Ok(row.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transaction(reference: &str) -> Transaction {
        Transaction {
            id: uuid_v7(),
            gateway_code: "edfali".to_owned(),
            rail_code: "edfali".to_owned(),
            execution_plane: "SANDBOX".to_owned(),
            env: "SANDBOX".to_owned(),
            our_reference: reference.to_owned(),
            provider_reference: format!("FK-EDFALI-{reference}"),
            network_reference: None,
            idempotency_key: None,
            requested_amount_wire: "100.00".to_owned(),
            normalized_amount_lyd: "100.0000".to_owned(),
            settled_amount_lyd: None,
            gateway_fee_lyd: "0.0000".to_owned(),
            currency: "LYD".to_owned(),
            collection_mode: "OTP_PULL".to_owned(),
            customer_identifier_masked: None,
            expected_otp: Some("1234".to_owned()),
            merchant_id: None,
            qr_payload: None,
            deep_link_url: None,
            redirect_url: None,
            account_id: None,
            held_amount_lyd: None,
            status: "INITIATED".to_owned(),
            assigned_fail_phase: None,
            assigned_failure_mode: None,
            inquiry_override_status: None,
            return_url: None,
            cancel_url: None,
            webhook_url: None,
            is_seeded_historical: 0,
            created_at: now_iso(),
            updated_at: now_iso(),
        }
    }

    #[test]
    fn schema_is_created_and_round_trips_a_transaction() {
        let db = Db::memory().expect("db");
        let row = transaction("TEST-1");
        insert_transaction(&db, &row).expect("insert");
        let found = find_transaction_by_reference(&db, "edfali", "TEST-1")
            .expect("query")
            .expect("row");
        assert_eq!(found.our_reference, "TEST-1");
        update_transaction(
            &db,
            &row.id,
            &[("status", Value::String("PAID".to_owned()))],
        )
        .expect("update");
        let updated = find_transaction_by_id(&db, &row.id)
            .expect("query")
            .expect("row");
        assert_eq!(updated.status, "PAID");
    }

    #[test]
    fn legacy_columns_are_added_idempotently() {
        let path = std::env::temp_dir().join(format!(
            "fake-rails-legacy-{}.sqlite",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        {
            let connection = Connection::open(&path).expect("open");
            connection
                .execute_batch(
                    "CREATE TABLE fake_transactions (id TEXT PRIMARY KEY, gateway_code TEXT NOT NULL,
                     rail_code TEXT NOT NULL, env TEXT NOT NULL DEFAULT 'SANDBOX',
                     our_reference TEXT NOT NULL, provider_reference TEXT NOT NULL UNIQUE,
                     network_reference TEXT, idempotency_key TEXT, requested_amount_wire TEXT NOT NULL,
                     normalized_amount_lyd TEXT NOT NULL, settled_amount_lyd TEXT,
                     gateway_fee_lyd TEXT NOT NULL DEFAULT '0.0000', currency TEXT NOT NULL DEFAULT 'LYD',
                     collection_mode TEXT NOT NULL, customer_identifier_masked TEXT, expected_otp TEXT,
                     status TEXT NOT NULL, assigned_fail_phase TEXT, assigned_failure_mode TEXT,
                     inquiry_override_status TEXT, return_url TEXT, cancel_url TEXT, webhook_url TEXT,
                     is_seeded_historical INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL,
                     updated_at TEXT NOT NULL);",
                )
                .expect("legacy schema");
        }
        let db = Db::open(path.to_string_lossy().as_ref()).expect("migrate");
        let columns = db
            .query_json("PRAGMA table_info(fake_transactions)", vec![])
            .expect("columns");
        assert!(columns
            .iter()
            .any(|column| column["name"] == Value::String("account_id".to_owned())));
        drop(db);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn step_events_are_redacted_on_write_and_read() {
        let db = Db::memory().expect("db");
        insert_step_event(
            &db,
            &NewStepEvent {
                transaction_id: Some("TX-REDACT"),
                gateway_code: "edfali",
                phase: "INITIATE",
                method: "POST",
                path: "/verify",
                request_headers_json: r#"{"authorization":"Bearer secret","cookie":"a=b","x-api-key":"k","accept":"*/*"}"#,
                request_body_raw: "{}",
                response_status: Some(200),
                response_body_raw: Some("{}"),
                injected_fault: None,
                duration_ms: 1,
            },
        )
        .expect("insert");
        let rows = db
            .query_json("SELECT request_headers_json FROM fake_step_events", vec![])
            .expect("rows");
        let stored = rows[0]["request_headers_json"]
            .as_str()
            .expect("stored headers");
        assert!(!stored.contains("Bearer secret"), "{stored}");
        assert!(!stored.contains("\"a=b\""), "{stored}");
        assert!(stored.contains("[REDACTED]"), "{stored}");
        // A pre-existing row (written before the redaction change) is hidden on read too.
        db.execute(
            "UPDATE fake_step_events SET request_headers_json = ?",
            vec![text(
                r#"{"authorization":"Bearer legacy-secret","accept":"*/*"}"#,
            )],
        )
        .expect("legacy row");
        let events = list_step_events(&db, "TX-REDACT").expect("list");
        let raw = events[0]["request_headers_json"]
            .as_str()
            .expect("read headers");
        assert!(!raw.contains("legacy-secret"), "{raw}");
        assert!(raw.contains("[REDACTED]"), "{raw}");
    }

    #[test]
    fn list_transactions_filters_and_counts() {
        let db = Db::memory().expect("db");
        for index in 0..3 {
            let mut row = transaction(&format!("LIST-{index}"));
            row.status = if index == 0 { "PAID" } else { "INITIATED" }.to_owned();
            insert_transaction(&db, &row).expect("insert");
        }
        let (rows, total) = list_transactions(
            &db,
            &TransactionFilters {
                status: Some("PAID".to_owned()),
                ..TransactionFilters::default()
            },
        )
        .expect("list");
        assert_eq!(total, 1);
        assert_eq!(rows.len(), 1);
    }

    #[tokio::test]
    async fn read_pool_serves_file_backed_reads_with_query_only() {
        let path = std::env::temp_dir().join(format!(
            "fake-rails-read-pool-{}.sqlite",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        let db = Db::open(path.to_string_lossy().as_ref()).expect("open");
        assert_eq!(db.read_pool.len(), READ_POOL_SIZE);
        let row = transaction("READ-POOL-1");
        insert_transaction(&db, &row).expect("insert");
        let found = db
            .query_one_json_async(
                "SELECT our_reference FROM fake_transactions WHERE our_reference = ?".to_owned(),
                vec![text("READ-POOL-1")],
            )
            .await
            .expect("query_one")
            .expect("row");
        assert_eq!(
            found["our_reference"],
            Value::String("READ-POOL-1".to_owned())
        );
        let query_only: i64 = db
            .read_async(|conn| Ok(conn.query_row("PRAGMA query_only", [], |r| r.get(0))?))
            .await
            .expect("pragma");
        assert_eq!(query_only, 1);
        drop(db);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.to_string_lossy()));
        }
    }
}
