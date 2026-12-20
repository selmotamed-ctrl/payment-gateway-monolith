//! The isolated SQLite store of the emulator (WAL, foreign keys, 5 s busy timeout).
//!
//! TS: `engine/db/index.ts` + `engine/db/schema.sql`. The schema is embedded; a connection is
//! shared behind a mutex because the emulator is a single-box tester service (the TS Bun SQLite
//! driver is also a single connection).

#![forbid(unsafe_code)]

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, RwLock};

use crate::sql_compat::types::Value as SqlValue;
use crate::sql_compat::{params_from_iter, Connection, OpenFlags};
use chrono::{SecondsFormat, Utc};
use serde_json::{json, Map, Value};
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
const MAX_READ_POOL_SIZE: usize = 32;

/// Deployed connection budget (`FAKE_RAILS_DB_POOL_SIZE`, 1..=256) provisioned by pgctl.
#[must_use]
fn database_pool_size() -> Option<usize> {
    std::env::var("FAKE_RAILS_DB_POOL_SIZE")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .map(|value| value.clamp(1, 256))
}

/// Bounded PostgreSQL read-connection pool size (`FAKE_RAILS_PG_READ_POOL_SIZE`, 1..=32).
/// When only the deployed `FAKE_RAILS_DB_POOL_SIZE` budget is provided, a third of it is used
/// for read-only connections (at least one); the rest goes to the writer pool.
#[must_use]
pub fn pg_read_pool_size() -> usize {
    std::env::var("FAKE_RAILS_PG_READ_POOL_SIZE")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .map(|value| value.clamp(1, MAX_READ_POOL_SIZE))
        .or_else(|| database_pool_size().map(|total| (total / 3).clamp(1, MAX_READ_POOL_SIZE)))
        .unwrap_or(READ_POOL_SIZE)
}

const DEFAULT_PG_WRITERS: usize = 8;
const MAX_PG_WRITERS: usize = 16;

/// Bounded PostgreSQL writer pool size (`FAKE_RAILS_PG_WRITER_CONNECTIONS`, 1..=16). Falls
/// back to the remainder of the deployed `FAKE_RAILS_DB_POOL_SIZE` budget (default 8 writers
/// plus the read pool; the synchronous control-plane connection is separate).
#[must_use]
pub fn pg_writer_pool_size() -> usize {
    std::env::var("FAKE_RAILS_PG_WRITER_CONNECTIONS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .map(|value| value.clamp(1, MAX_PG_WRITERS))
        .or_else(|| {
            database_pool_size().map(|total| {
                let reads = pg_read_pool_size();
                total.saturating_sub(reads).clamp(1, MAX_PG_WRITERS)
            })
        })
        .unwrap_or(DEFAULT_PG_WRITERS)
}

const DEFAULT_PG_WRITER_QUEUE_MAX: usize = 4_096;
const MAX_PG_WRITER_QUEUE_MAX: usize = 65_536;

/// Bound on pending PostgreSQL writer jobs (`FAKE_RAILS_PG_WRITER_QUEUE_MAX`). A full queue
/// answers `503 DB_WRITER_BUSY` instead of growing memory without limit under a request flood.
#[must_use]
pub fn pg_writer_queue_max() -> usize {
    std::env::var("FAKE_RAILS_PG_WRITER_QUEUE_MAX")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .map(|value| value.clamp(16, MAX_PG_WRITER_QUEUE_MAX))
        .unwrap_or(DEFAULT_PG_WRITER_QUEUE_MAX)
}

fn env_is_truthy(key: &str) -> bool {
    std::env::var(key).ok().is_some_and(|value| {
        let trimmed = value.trim();
        trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
    })
}

type BoxedWriteResult = ApiResult<Box<dyn Any + Send>>;
type BoxedReply = tokio::sync::oneshot::Sender<BoxedWriteResult>;

struct WriteJob {
    run: Box<dyn FnOnce(&mut Connection) -> BoxedWriteResult + Send>,
    reply: BoxedReply,
    /// A closure that is exactly one SQL statement may run in autocommit mode on a PostgreSQL
    /// writer-pool connection (no explicit BEGIN/COMMIT round trips).
    autocommit_single_statement: bool,
}

#[derive(Clone)]
enum WriterDispatch {
    /// Single writer thread (SQLite or PostgreSQL with one configured writer connection).
    Single(Arc<Mutex<mpsc::Sender<WriteJob>>>),
    /// Bounded PostgreSQL writer pool: N worker threads, each owning its own connection and
    /// grouping queued jobs into one savepoint-isolated transaction (`FAKE_RAILS_PG_WRITER_BATCH_MAX`).
    /// Row locks in accounts/idempotency paths preserve correctness.
    PgPool(Arc<PgWriterPool>),
}

struct PgWriterQueue {
    state: Mutex<PgWriterQueueState>,
    available: Condvar,
    max_batch: usize,
    max_queue: usize,
}

struct PgWriterQueueState {
    jobs: VecDeque<WriteJob>,
    closed: bool,
}

struct PgWriterPool {
    queue: Arc<PgWriterQueue>,
}

impl PgWriterPool {
    fn start(url: &str, connections: usize) -> ApiResult<Self> {
        let queue = Arc::new(PgWriterQueue {
            state: Mutex::new(PgWriterQueueState {
                jobs: VecDeque::new(),
                closed: false,
            }),
            available: Condvar::new(),
            max_batch: pg_writer_batch_max(),
            max_queue: pg_writer_queue_max(),
        });
        let mut opened = Vec::with_capacity(connections);
        for _ in 0..connections {
            let connection = Connection::open_postgres(url).map_err(|error| {
                ApiError::new(
                    500,
                    "DB_WRITER_OPEN_FAILED",
                    format!("could not open Fake Rails PostgreSQL writer connection: {error}"),
                )
            })?;
            opened.push(connection);
        }
        for connection in opened {
            let worker_queue = queue.clone();
            if let Err(error) = std::thread::Builder::new()
                .name("fake-rails-pg-writer".to_owned())
                .spawn(move || pg_writer_worker(connection, worker_queue))
            {
                if let Ok(mut state) = queue.state.lock() {
                    state.closed = true;
                    queue.available.notify_all();
                }
                return Err(ApiError::new(
                    500,
                    "DB_WRITER_SPAWN_FAILED",
                    format!("could not spawn Fake Rails PostgreSQL writer thread: {error}"),
                ));
            }
        }
        Ok(Self { queue })
    }

    fn enqueue(&self, job: WriteJob) -> ApiResult<()> {
        let mut state = self.queue.state.lock().map_err(|_| {
            ApiError::new(
                500,
                "DB_WRITER_LOCK_POISONED",
                "The database writer queue lock is poisoned",
            )
        })?;
        if state.closed {
            return Err(ApiError::new(
                500,
                "DB_WRITER_STOPPED",
                "The database writer pool has stopped",
            ));
        }
        if state.jobs.len() >= self.queue.max_queue {
            return Err(ApiError::new(
                503,
                "DB_WRITER_BUSY",
                "The database writer queue is full; retry shortly",
            )
            .with_details(serde_json::json!({
                "capacity": self.queue.max_queue,
            })));
        }
        state.jobs.push_back(job);
        self.queue.available.notify_one();
        Ok(())
    }
}

impl Drop for PgWriterPool {
    fn drop(&mut self) {
        if let Ok(mut state) = self.queue.state.lock() {
            state.closed = true;
            self.queue.available.notify_all();
        }
    }
}

const DEFAULT_PG_WRITER_BATCH_MAX: usize = 16;
const MAX_PG_WRITER_BATCH: usize = 128;

/// Maximum jobs coalesced into one PostgreSQL writer transaction
/// (`FAKE_RAILS_PG_WRITER_BATCH_MAX`, 1..=128). Grouping jobs amortises the commit WAL flush
/// and the single hot clearing-pool aggregate row across all jobs in the batch.
#[must_use]
pub fn pg_writer_batch_max() -> usize {
    std::env::var("FAKE_RAILS_PG_WRITER_BATCH_MAX")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .map(|value| value.clamp(1, MAX_PG_WRITER_BATCH))
        .unwrap_or(DEFAULT_PG_WRITER_BATCH_MAX)
}

fn next_pg_writer_batch(queue: &PgWriterQueue) -> Option<Vec<WriteJob>> {
    let mut state = queue.state.lock().ok()?;
    loop {
        if let Some(job) = state.jobs.pop_front() {
            let max_batch = queue.max_batch.max(1);
            let mut jobs = Vec::with_capacity(max_batch);
            jobs.push(job);
            while jobs.len() < max_batch {
                match state.jobs.pop_front() {
                    Some(job) => jobs.push(job),
                    None => break,
                }
            }
            return Some(jobs);
        }
        if state.closed {
            return None;
        }
        state = queue.available.wait(state).ok()?;
    }
}

fn pg_writer_worker(mut connection: Connection, queue: Arc<PgWriterQueue>) {
    while let Some(jobs) = next_pg_writer_batch(&queue) {
        run_writer_batch(&mut connection, jobs, "BEGIN");
    }
}

fn writer_error(error: &crate::sql_compat::Error, code: &str, context: &str) -> ApiError {
    if error.is_connection_lost() {
        ApiError::new(500, "DB_CONNECTION_LOST", format!("{context}: {error}"))
    } else {
        ApiError::new(500, code, format!("{context}: {error}"))
    }
}

fn rollback_best_effort(conn: &mut Connection) {
    if let Err(error) = conn.execute_batch("ROLLBACK") {
        tracing::error!(error = %error, "database writer ROLLBACK failed");
    }
}

fn run_writer_batch(conn: &mut Connection, mut jobs: Vec<WriteJob>, begin_sql: &str) {
    if jobs.is_empty() {
        return;
    }
    if begin_sql == "BEGIN" && jobs.len() == 1 && jobs[0].autocommit_single_statement {
        let Some(job) = jobs.pop() else { return };
        let result =
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (job.run)(conn))) {
                Ok(result) => result,
                Err(_) => {
                    rollback_best_effort(conn);
                    Err(ApiError::new(
                        500,
                        "DB_JOB_PANIC",
                        "database write job panicked; connection reset",
                    ))
                }
            };
        let _ = job.reply.send(result);
        return;
    }
    if let Err(err) = conn.execute_batch(begin_sql) {
        tracing::error!(error = %err, "database writer BEGIN failed");
        rollback_best_effort(conn);
        let error = writer_error(
            &err,
            "DB_BEGIN_FAILED",
            "failed to begin database write transaction",
        );
        for job in jobs {
            let _ = job.reply.send(Err(error.clone()));
        }
        return;
    }
    if jobs.len() == 1 {
        // Single-job transaction: run, commit or roll back as one unit. Panics are caught so
        // the writer thread and pooled connection stay usable.
        let Some(job) = jobs.pop() else { return };
        let result =
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (job.run)(conn))) {
                Ok(result) => result,
                Err(_) => Err(ApiError::new(
                    500,
                    "DB_JOB_PANIC",
                    "database write job panicked; transaction rolled back",
                )),
            };
        match result {
            Ok(value) => match conn.execute_batch("COMMIT") {
                Ok(()) => {
                    let _ = job.reply.send(Ok(value));
                }
                Err(err) => {
                    tracing::error!(error = %err, "database writer COMMIT failed");
                    rollback_best_effort(conn);
                    let _ = job.reply.send(Err(writer_error(
                        &err,
                        "DB_COMMIT_FAILED",
                        "database writer COMMIT failed",
                    )));
                }
            },
            Err(error) => {
                rollback_best_effort(conn);
                let _ = job.reply.send(Err(error));
            }
        }
        return;
    }
    // Multi-job batch: one transaction, one savepoint per job. Savepoints are chained
    // (`RELEASE; SAVEPOINT`) in a single round trip between successful jobs and the final
    // savepoint is left for COMMIT to discard. If the connection or a savepoint is lost,
    // every job in the batch fails (no partial COMMIT is ever sent to the caller), then the
    // whole transaction is rolled back.
    let mut completed: Vec<(BoxedReply, BoxedWriteResult)> = Vec::with_capacity(jobs.len());
    let total_jobs = jobs.len();
    let mut tx_ok = true;
    let mut abort_error: Option<ApiError> = None;
    let mut savepoint_pending = true;
    for (position, job) in jobs.into_iter().enumerate() {
        let has_more = position + 1 < total_jobs;
        let WriteJob { run, reply, .. } = job;
        if !tx_ok {
            let error = abort_error.clone().unwrap_or_else(|| {
                ApiError::new(
                    500,
                    "DB_TRANSACTION_ABORTED",
                    "database transaction was aborted before completion",
                )
            });
            let _ = reply.send(Err(error));
            continue;
        }
        let deferred_checkpoint = conn.deferred_checkpoint();
        if savepoint_pending {
            if let Err(err) = conn.execute_batch("SAVEPOINT batch_job") {
                tracing::error!(error = %err, "database writer SAVEPOINT failed");
                abort_error = Some(writer_error(
                    &err,
                    "DB_SAVEPOINT_FAILED",
                    "database writer SAVEPOINT failed",
                ));
                tx_ok = false;
                let _ = reply.send(Err(abort_error.clone().expect("abort error set")));
                continue;
            }
            savepoint_pending = false;
        }
        let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(conn))) {
            Ok(result) => result,
            Err(_) => Err(ApiError::new(
                500,
                "DB_JOB_PANIC",
                "database write job panicked; savepoint rolled back",
            )),
        };
        match &result {
            Ok(_) => {
                if has_more {
                    if let Err(err) =
                        conn.execute_batch("RELEASE SAVEPOINT batch_job; SAVEPOINT batch_job")
                    {
                        tracing::error!(
                            error = %err,
                            "database writer savepoint rotation failed"
                        );
                        abort_error = Some(writer_error(
                            &err,
                            "DB_SAVEPOINT_FAILED",
                            "database writer savepoint rotation failed",
                        ));
                        tx_ok = false;
                    }
                }
            }
            Err(error) => {
                conn.truncate_deferred(deferred_checkpoint);
                if error.code == "DB_CONNECTION_LOST" {
                    tx_ok = false;
                    abort_error = Some(error.clone());
                }
                if let Err(err) = conn
                    .execute_batch("ROLLBACK TO SAVEPOINT batch_job; RELEASE SAVEPOINT batch_job")
                {
                    tracing::error!(error = %err, "database writer savepoint rollback failed");
                    if tx_ok {
                        tx_ok = false;
                        abort_error = Some(writer_error(
                            &err,
                            "DB_SAVEPOINT_FAILED",
                            "database writer savepoint rollback failed",
                        ));
                    }
                }
                savepoint_pending = true;
            }
        }
        completed.push((reply, result));
    }
    if tx_ok {
        match conn.execute_batch("COMMIT") {
            Ok(()) => {
                for (reply, result) in completed {
                    let _ = reply.send(result);
                }
            }
            Err(err) => {
                tracing::error!(error = %err, "database writer group COMMIT failed");
                rollback_best_effort(conn);
                let error = writer_error(
                    &err,
                    "DB_COMMIT_FAILED",
                    "database writer group COMMIT failed",
                );
                for (reply, _) in completed {
                    let _ = reply.send(Err(error.clone()));
                }
            }
        }
    } else {
        rollback_best_effort(conn);
        let error = abort_error.unwrap_or_else(|| {
            ApiError::new(
                500,
                "DB_TRANSACTION_ABORTED",
                "database transaction was aborted before COMMIT",
            )
        });
        for (reply, _) in completed {
            let _ = reply.send(Err(error.clone()));
        }
    }
}

fn run_writer_loop(connection: Arc<Mutex<Connection>>, rx: mpsc::Receiver<WriteJob>) {
    const MAX_BATCH: usize = 128;
    while let Ok(first) = rx.recv() {
        let mut jobs = Vec::with_capacity(16);
        jobs.push(first);
        while jobs.len() < MAX_BATCH {
            match rx.try_recv() {
                Ok(job) => jobs.push(job),
                Err(_) => break,
            }
        }
        let mut conn = match connection.lock() {
            Ok(conn) => conn,
            Err(_) => {
                for job in jobs {
                    let _ = job.reply.send(Err(ApiError::new(
                        500,
                        "DB_LOCK_POISONED",
                        "The database lock is poisoned",
                    )));
                }
                continue;
            }
        };
        run_writer_batch(&mut conn, jobs, "BEGIN IMMEDIATE");
    }
}

#[derive(Clone)]
pub struct Db {
    connection: Arc<Mutex<Connection>>,
    writer: WriterDispatch,
    read_pool: Arc<Vec<Mutex<Connection>>>,
    read_cursor: Arc<AtomicUsize>,
    /// The configured business calendar. The emulator has a single store per process, so the
    /// zone travels with the handle instead of being re-read from the environment per request.
    business_zone: BusinessZone,
    /// Default execution-plane namespace (`SANDBOX` unless configured to `LIVE`).
    default_plane: String,
    /// In-memory scenario cache keyed by canonical rail code, invalidated on save/reset.
    scenario_cache: Arc<RwLock<HashMap<String, Arc<Scenario>>>>,
    /// True when the store is a PostgreSQL backend.
    postgres: bool,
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
            writer: WriterDispatch::Single(Arc::new(Mutex::new(writer_tx))),
            read_pool: Arc::new(Vec::new()),
            read_cursor: Arc::new(AtomicUsize::new(0)),
            business_zone,
            default_plane,
            scenario_cache: Arc::new(RwLock::new(HashMap::new())),
            postgres: false,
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

    /// Opens (and migrates) a PostgreSQL 18 store using the dedicated Fake Rails database URL.
    pub fn open_postgres_with_zone_and_plane(
        database_url: &str,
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
        let connection = Connection::open_postgres(database_url).map_err(|error| {
            ApiError::new(
                500,
                "DB_OPEN_FAILED",
                format!("could not open the Fake Rails PostgreSQL database: {error}"),
            )
        })?;
        crate::migrations::apply_postgres_migrations(&connection)?;
        let connection = Arc::new(Mutex::new(connection));
        let writer_pool = PgWriterPool::start(database_url, pg_writer_pool_size())?;
        let read_pool_size = pg_read_pool_size();
        let mut readers = Vec::with_capacity(read_pool_size);
        for _ in 0..read_pool_size {
            let reader = Connection::open_postgres(database_url).map_err(|error| {
                ApiError::new(
                    500,
                    "DB_READ_OPEN_FAILED",
                    format!("could not open Fake Rails PostgreSQL read connection: {error}"),
                )
            })?;
            // Read-pool sessions are read-only; a write statement can never leak through
            // `read_async` into an autocommit connection.
            reader.execute_batch("SET default_transaction_read_only = on")?;
            readers.push(Mutex::new(reader));
        }
        Ok(Self {
            connection,
            writer: WriterDispatch::PgPool(Arc::new(writer_pool)),
            read_pool: Arc::new(readers),
            read_cursor: Arc::new(AtomicUsize::new(0)),
            business_zone,
            default_plane,
            scenario_cache: Arc::new(RwLock::new(HashMap::new())),
            postgres: true,
        })
    }

    #[must_use]
    pub fn is_postgres(&self) -> bool {
        self.postgres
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
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut guard))) {
            Ok(result) => result,
            Err(_) => {
                // A panicking closure must not poison the shared connection mutex or leave an
                // open transaction behind.
                let _ = guard.execute_batch("ROLLBACK");
                Err(ApiError::new(
                    500,
                    "DB_JOB_PANIC",
                    "database operation panicked; changes rolled back",
                ))
            }
        }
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
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut guard))) {
            Ok(result) => result,
            Err(_) => Err(ApiError::new(
                500,
                "DB_JOB_PANIC",
                "database read operation panicked",
            )),
        }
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
        let expected = (crate::chaos::RAIL_DESCRIPTORS.len() * 5) as i64;
        self.count(
            "SELECT COUNT(*) FROM fake_accounts WHERE execution_plane = ? AND merchant_id IS NULL",
            vec![text(plane)],
        )
        .is_ok_and(|count| count >= expected)
    }

    pub(crate) fn mark_default_accounts_seeded(&self, _plane: &str) {}

    pub(crate) fn clear_default_accounts_seeded(&self, _plane: &str) {}

    pub(crate) fn is_merchant_seeded(&self, plane: &str, merchant_id: &str) -> bool {
        let globals = self
            .count(
                "SELECT COUNT(*) FROM fake_accounts WHERE execution_plane = ? AND merchant_id IS NULL",
                vec![text(plane)],
            )
            .unwrap_or(0);
        if globals <= 0 {
            return false;
        }
        let copies = self
            .count(
                "SELECT COUNT(*) FROM fake_accounts m
                  WHERE m.execution_plane = ? AND m.merchant_id = ?
                    AND EXISTS (
                        SELECT 1 FROM fake_accounts g
                         WHERE g.execution_plane = m.execution_plane
                           AND g.merchant_id IS NULL
                           AND g.rail_code = m.rail_code
                           AND g.identifier = m.identifier
                    )",
                vec![text(plane), text(merchant_id.to_owned())],
            )
            .unwrap_or(0);
        copies >= globals
    }

    pub(crate) fn mark_merchant_seeded(&self, _plane: &str, _merchant_id: String) {}

    pub(crate) fn clear_merchant_seeded(&self, _plane: &str, _merchant_id: &str) {}

    pub fn execute(&self, sql: &str, params: Vec<SqlValue>) -> ApiResult<usize> {
        self.with(|connection| {
            let mut statement = connection.prepare_cached(sql)?;
            Ok(statement.execute(params_from_iter(params))?)
        })
    }

    pub fn query_json(&self, sql: &str, params: Vec<SqlValue>) -> ApiResult<Vec<Value>> {
        self.with_read(|connection| {
            let mut statement = connection.prepare_cached(sql)?;
            let mut rows = statement.query(params_from_iter(params))?;
            let mut output = Vec::new();
            while let Some(row) = rows.next()? {
                output.push(row_to_json(&row)?);
            }
            Ok(output)
        })
    }

    pub fn query_one_json(&self, sql: &str, params: Vec<SqlValue>) -> ApiResult<Option<Value>> {
        self.with_read(|connection| {
            let mut statement = connection.prepare_cached(sql)?;
            let mut rows = statement.query(params_from_iter(params))?;
            match rows.next()? {
                Some(row) => Ok(Some(row_to_json(&row)?)),
                None => Ok(None),
            }
        })
    }

    pub fn count(&self, sql: &str, params: Vec<SqlValue>) -> ApiResult<i64> {
        self.with_read(|connection| {
            let mut statement = connection.prepare_cached(sql)?;
            let value: i64 = statement.query_row(params_from_iter(params), |row| row.get(0))?;
            Ok(value)
        })
    }

    pub fn transaction<T>(&self, f: impl FnOnce(&mut Connection) -> ApiResult<T>) -> ApiResult<T> {
        let mut connection: MutexGuard<'_, Connection> = self
            .connection
            .lock()
            .map_err(|_| ApiError::new(500, "DB_LOCK_POISONED", "The database lock is poisoned"))?;
        if let Err(error) = connection.execute_batch("BEGIN IMMEDIATE") {
            rollback_best_effort(&mut connection);
            return Err(writer_error(
                &error,
                "DB_BEGIN_FAILED",
                "failed to begin database transaction",
            ));
        }
        let result =
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&mut connection))) {
                Ok(result) => result,
                Err(_) => Err(ApiError::new(
                    500,
                    "DB_JOB_PANIC",
                    "database transaction closure panicked; changes rolled back",
                )),
            };
        match result {
            Ok(value) => match connection.execute_batch("COMMIT") {
                Ok(()) => Ok(value),
                Err(error) => {
                    rollback_best_effort(&mut connection);
                    Err(writer_error(
                        &error,
                        "DB_COMMIT_FAILED",
                        "database transaction COMMIT failed",
                    ))
                }
            },
            Err(error) => {
                rollback_best_effort(&mut connection);
                Err(error)
            }
        }
    }

    async fn enqueue_write<T, F>(&self, f: F, autocommit_single_statement: bool) -> ApiResult<T>
    where
        F: FnOnce(&mut Connection) -> ApiResult<T> + Send + 'static,
        T: Send + 'static,
    {
        let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
        let job = WriteJob {
            run: Box::new(move |conn| f(conn).map(|value| Box::new(value) as Box<dyn Any + Send>)),
            reply: resp_tx,
            autocommit_single_statement,
        };
        match &self.writer {
            WriterDispatch::Single(sender) => {
                let sender = sender.lock().map_err(|_| {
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
            WriterDispatch::PgPool(pool) => {
                pool.enqueue(job)?;
            }
        }
        let boxed = resp_rx.await.map_err(|_| {
            ApiError::new(
                500,
                "DB_WRITER_DROPPED",
                "database writer dropped response before completing job",
            )
        })??;
        boxed.downcast::<T>().map(|value| *value).map_err(|_| {
            ApiError::new(
                500,
                "DB_WRITER_BAD_RESULT",
                "database writer returned an unexpected result type",
            )
        })
    }

    /// Runs a database write closure on the dedicated single-writer background thread (coalesced
    /// into a group-commit transaction when multiple jobs are queued).
    pub async fn with_async<T, F>(&self, f: F) -> ApiResult<T>
    where
        F: FnOnce(&mut Connection) -> ApiResult<T> + Send + 'static,
        T: Send + 'static,
    {
        self.enqueue_write(f, false).await
    }

    /// Runs a `BEGIN IMMEDIATE` transaction on the dedicated single-writer background thread
    /// (coalesced into a group-commit transaction when multiple jobs are queued).
    pub async fn transaction_async<T, F>(&self, f: F) -> ApiResult<T>
    where
        F: FnOnce(&mut Connection) -> ApiResult<T> + Send + 'static,
        T: Send + 'static,
    {
        self.enqueue_write(f, false).await
    }

    /// Runs a blocking read-only database closure on Tokio's blocking thread pool using
    /// `read_pool` so concurrent reads do not contend on the writer mutex.
    pub async fn read_async<T, F>(&self, f: F) -> ApiResult<T>
    where
        F: FnOnce(&mut Connection) -> ApiResult<T> + Send + 'static,
        T: Send + 'static,
    {
        let db = self.clone();
        ntex::rt::spawn_blocking(move || db.with_read(f))
            .await
            .map_err(|error| {
                ApiError::new(
                    500,
                    "DB_TASK_JOIN_FAILED",
                    format!("database read task failed: {error}"),
                )
            })?
    }

    pub async fn count_async(&self, sql: String, params: Vec<SqlValue>) -> ApiResult<i64> {
        self.read_async(move |connection| {
            let mut statement = connection.prepare_cached(&sql)?;
            let value: i64 = statement.query_row(params_from_iter(params), |row| row.get(0))?;
            Ok(value)
        })
        .await
    }

    pub async fn execute_async(&self, sql: String, params: Vec<SqlValue>) -> ApiResult<usize> {
        self.enqueue_write(
            move |connection| {
                let mut statement = connection.prepare_cached(&sql)?;
                Ok(statement.execute(params_from_iter(params))?)
            },
            true,
        )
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
                output.push(row_to_json(&row)?);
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
                Some(row) => Ok(Some(row_to_json(&row)?)),
                None => Ok(None),
            }
        })
        .await
    }
}

pub(crate) fn row_to_json(row: &crate::sql_compat::Row<'_>) -> ApiResult<Value> {
    let names = row.column_names();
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
        SqlValue::Decimal(number) => Value::String(number.to_string()),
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
    fn from_row(row: &crate::sql_compat::Row<'_>) -> crate::sql_compat::Result<Self> {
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
    connection: &crate::sql_compat::Connection,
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
    statement.execute(crate::params![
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
        Some(row) => Ok(Some(Transaction::from_row(&row)?)),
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
    // One index-friendly query (BitmapOr over the reference indexes) instead of up to three
    // sequential lookups; priority preserves our_reference > provider_reference > network_reference.
    find_transaction_conn(
        connection,
        "SELECT * FROM fake_transactions
         WHERE gateway_code = ?
           AND (our_reference = ? OR provider_reference = ? OR network_reference = ?)
         ORDER BY CASE
             WHEN our_reference = ? THEN 0
             WHEN provider_reference = ? THEN 1
             ELSE 2
           END,
           created_at DESC
         LIMIT 1",
        vec![
            text(gateway_code),
            text(reference),
            text(reference),
            text(reference),
            text(reference),
            text(reference),
        ],
    )
}

fn reference_advisory_key(gateway_code: &str, execution_plane: &str, reference: &str) -> i64 {
    // Stable FNV-1a key for a per-reference transaction advisory lock; kept away from the
    // single-writer key (919001).
    let mut hash = 14_695_981_039_346_656_037u64;
    for part in [gateway_code, execution_plane, reference] {
        for byte in part.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(1_099_511_628_211);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(1_099_511_628_211);
    }
    ((hash & 0x3fff_ffff_ffff_ffff) as i64).max(1_000_001)
}

fn find_transaction_by_reference_in_plane_query(
    connection: &Connection,
    gateway_code: &str,
    reference: &str,
    execution_plane: &str,
) -> ApiResult<Option<Transaction>> {
    find_transaction_conn(
        connection,
        "SELECT * FROM fake_transactions
         WHERE gateway_code = ? AND execution_plane = ?
           AND (our_reference = ? OR provider_reference = ? OR network_reference = ?)
         ORDER BY CASE
             WHEN our_reference = ? THEN 0
             WHEN provider_reference = ? THEN 1
             ELSE 2
           END,
           created_at DESC
         LIMIT 1",
        vec![
            text(gateway_code),
            text(execution_plane),
            text(reference),
            text(reference),
            text(reference),
            text(reference),
            text(reference),
        ],
    )
}

pub fn find_transaction_by_reference_in_plane_conn(
    connection: &Connection,
    gateway_code: &str,
    reference: &str,
    execution_plane: &str,
) -> ApiResult<Option<Transaction>> {
    let existing = find_transaction_by_reference_in_plane_query(
        connection,
        gateway_code,
        reference,
        execution_plane,
    )?;
    if existing.is_some() || !connection.is_postgres_transaction_active() {
        return Ok(existing);
    }
    // A new reference is being initiated inside a PostgreSQL write transaction. Serialize
    // concurrent first-time initiations for the same reference with a transaction-scoped
    // advisory lock, then re-check after the winner commits.
    let key = reference_advisory_key(gateway_code, execution_plane, reference);
    connection.query_row(
        "SELECT count(*)::int8 FROM (SELECT pg_advisory_xact_lock(?)) locked",
        crate::params![key],
        |_| Ok(()),
    )?;
    find_transaction_by_reference_in_plane_query(
        connection,
        gateway_code,
        reference,
        execution_plane,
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

/// Locks one transaction row inside a caller-owned transaction (PostgreSQL `FOR UPDATE`;
/// SQLite is serialized by its single writer) and scopes it to the execution plane.
pub fn lock_transaction_in_plane_conn(
    connection: &Connection,
    id: &str,
    execution_plane: &str,
) -> ApiResult<Option<Transaction>> {
    let sql = if connection.is_postgres() {
        "SELECT * FROM fake_transactions WHERE id = ? AND execution_plane = ? FOR UPDATE"
    } else {
        "SELECT * FROM fake_transactions WHERE id = ? AND execution_plane = ?"
    };
    find_transaction_conn(connection, sql, vec![text(id), text(execution_plane)])
}

/// Compare-and-set update of one transaction row: succeeds only when the row is still in
/// `expected_status` in `execution_plane`. Concurrent portal/hosted/checkout-simulate actions
/// therefore cannot overwrite each other's state or duplicate ledger effects.
pub fn update_transaction_cas_conn(
    connection: &Connection,
    id: &str,
    execution_plane: &str,
    expected_status: &str,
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
    params.push(text(execution_plane));
    params.push(text(expected_status));
    let sql = format!(
        "UPDATE fake_transactions SET {} WHERE id = ? AND execution_plane = ? AND status = ?",
        assignments.join(", ")
    );
    let changed = connection
        .prepare_cached(&sql)?
        .execute(params_from_iter(params))?;
    if changed != 1 {
        return Err(ApiError::new(
            409,
            "TRANSACTION_STATE_INVALID",
            "The transaction state changed concurrently; reload and retry",
        )
        .with_details(json!({
            "expectedStatus": expected_status,
            "cause": "concurrent state transition",
        })));
    }
    Ok(())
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
            crate::params![transaction_id],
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
    let transaction_id_value = event.transaction_id.map_or(SqlValue::Null, text);
    // Derive the plane in the INSERT itself (single round trip); a missing transaction falls
    // back to SANDBOX exactly like the former lookup helper.
    let mut statement = connection.prepare_cached(
        "INSERT OR REPLACE INTO fake_step_events (
            id, transaction_id, execution_plane, gateway_code, phase, method, path, request_headers_json,
            request_body_raw, response_status, response_body_raw, injected_fault, duration_ms, created_at
         ) VALUES (?, ?, COALESCE((SELECT execution_plane FROM fake_transactions WHERE id = ?), 'SANDBOX'), ?,?,?,?,?,?,?,?,?,?,?)",
    )?;
    statement.execute(params_from_iter(vec![
        text(id.clone()),
        transaction_id_value.clone(),
        transaction_id_value,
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
    connection: &crate::sql_compat::Connection,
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
        crate::params![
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
    pub merchant_id: Option<String>,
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
    if let Some(value) = &filters.merchant_id {
        clauses.push("merchant_id = ?");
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
            "(LOWER(our_reference) LIKE LOWER(?) OR LOWER(provider_reference) LIKE LOWER(?) OR LOWER(network_reference) LIKE LOWER(?))",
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
    let row = if db.is_postgres() {
        db.query_one_json(
            "SELECT table_name AS name FROM information_schema.tables WHERE table_schema = current_schema() AND table_name = ?",
            vec![text(table)],
        )?
    } else {
        db.query_one_json(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?",
            vec![text(table)],
        )?
    };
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
            .read_async(|conn| {
                Ok(conn.query_row("PRAGMA query_only", crate::params![], |r| r.get(0))?)
            })
            .await
            .expect("pragma");
        assert_eq!(query_only, 1);
        drop(db);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.to_string_lossy()));
        }
    }
}
