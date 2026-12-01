//! Audit and log database migrations (P10-T02).
//!
//! The audit and log databases are not Prisma-managed: the TypeScript deploy engine rendered their
//! DDL inline (`deploy/provisioners/auditAndLogDbProvisioner.ts`, `AUDIT_DB_BASE`/`LOG_DB_BASE`) and
//! re-applied it on every deploy, so a change could never be released together with the code that
//! expects it. This module runs `db/audit/migrations/**` and `db/log/migrations/**` through the
//! same history/checksum protocol as [`crate::migrate::Migrator`], with a small
//! `schema_migrations` table instead of Prisma's `_prisma_migrations`:
//!
//! ```text
//! core-rs migrate audit deploy  [--dir <history>] [--database-url <url>] [--writer-role <role>] [--reapply] [--json]
//! core-rs migrate audit status  [--dir <history>] [--database-url <url>] [--json] [--check]
//! core-rs migrate log   deploy  ...
//! core-rs migrate log   status  ...
//! ```
//!
//! Differences from the core history, all deliberate:
//!
//! * **adoption**: a database provisioned by the TypeScript engine already has the objects but no
//!   history table. `deploy` creates `schema_migrations` even when the schema is not empty and
//!   applies every migration; the scripts are idempotent, so adoption recreates nothing.
//! * **no schema-version gate**: `schema_versions` is a core (Prisma) concept; these databases have
//!   no compiled version.
//! * **reapply**: `--reapply` runs every local migration again (checksum-checked first). It restores
//!   the objects if an older deploy engine rendered its own DDL again — for example
//!   `ensure_log_partitions()` — without deleting rows.
//!
//! Checksums are Prisma's ([`crate::migrate::checksum`]), so a migration is identified and verified
//! exactly like the core history, and `migrations.sha256` next to each history is checked by
//! `migrate lint`.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::time::Instant;

use chrono::{DateTime, Utc};
use clap::{Args, Subcommand};
use pg_config::Env;
use serde::Serialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::migrate::checksum::{self, ChecksumMatch};
use crate::migrate::deploy::{apply_session_options, elapsed_ms};
use crate::migrate::history::{MigrationFile, MigrationHistory, MigrationMode};
use crate::migrate::sql;
use crate::migrate::{db_error, MigrateError};

/// The history table of an audit/log database.
pub const HISTORY_TABLE: &str = "schema_migrations";

/// Environment override for the audit history directory.
pub const AUDIT_MIGRATIONS_DIR_ENV: &str = "PG_AUDIT_MIGRATIONS_DIR";
/// Environment override for the log history directory.
pub const LOG_MIGRATIONS_DIR_ENV: &str = "PG_LOG_MIGRATIONS_DIR";
/// The audit database URL (`AUDIT_DATABASE_URL` in the core environment).
pub const AUDIT_DATABASE_URL_ENV: &str = "AUDIT_DATABASE_URL";
/// The log database URL (`LOG_DATABASE_URL` in the core environment).
pub const LOG_DATABASE_URL_ENV: &str = "LOG_DATABASE_URL";

/// Advisory lock keys. Distinct from Prisma's `72707369` so a core deploy and an audit deploy can
/// run at the same time against different databases on one server.
const AUDIT_LOCK_KEY: i64 = 72_707_370;
const LOG_LOCK_KEY: i64 = 72_707_371;

/// Which database the command targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProvisioningDatabase {
    /// The append-only audit database.
    Audit,
    /// The partitioned operational log database.
    Log,
}

impl ProvisioningDatabase {
    /// CLI/JSON spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Audit => "audit",
            Self::Log => "log",
        }
    }

    /// The environment variable that carries the history directory override.
    #[must_use]
    pub fn migrations_dir_env(self) -> &'static str {
        match self {
            Self::Audit => AUDIT_MIGRATIONS_DIR_ENV,
            Self::Log => LOG_MIGRATIONS_DIR_ENV,
        }
    }

    /// The environment variable that carries the database URL.
    #[must_use]
    pub fn database_url_env(self) -> &'static str {
        match self {
            Self::Audit => AUDIT_DATABASE_URL_ENV,
            Self::Log => LOG_DATABASE_URL_ENV,
        }
    }

    /// The environment variable that names the runtime writer role.
    #[must_use]
    pub fn writer_role_env(self) -> &'static str {
        match self {
            Self::Audit => "AUDIT_DB_USER",
            Self::Log => "LOG_DB_USER",
        }
    }

    /// The session setting the migration scripts read the writer role from.
    #[must_use]
    pub fn writer_role_setting(self) -> &'static str {
        match self {
            Self::Audit => "pgw.audit_writer_role",
            Self::Log => "pgw.log_writer_role",
        }
    }

    /// The writer role when neither `--writer-role` nor the environment names one.
    #[must_use]
    pub fn default_writer_role(self) -> &'static str {
        match self {
            Self::Audit => "gw_audit_writer",
            Self::Log => "gw_log_writer",
        }
    }

    fn lock_key(self) -> i64 {
        match self {
            Self::Audit => AUDIT_LOCK_KEY,
            Self::Log => LOG_LOCK_KEY,
        }
    }

    /// The shipped history directory (`share/db/<kind>/migrations` or `backend-rs/db/<kind>/migrations`).
    #[must_use]
    pub fn default_dir(self) -> PathBuf {
        if let Ok(dir) = std::env::var(self.migrations_dir_env()) {
            if !dir.trim().is_empty() {
                return PathBuf::from(dir);
            }
        }
        crate::migrate::history::MigrationHistory::resolve_db_subpath(&format!(
            "{}/migrations",
            self.as_str()
        ))
    }
}

/// `core-rs migrate audit …` / `core-rs migrate log …`.
#[derive(Debug, Args)]
pub struct ProvisioningArgs {
    /// Deploy or inspect one audit/log database.
    #[command(subcommand)]
    pub command: ProvisioningCommand,
}

/// The provisioning subcommands.
#[derive(Debug, Subcommand)]
pub enum ProvisioningCommand {
    /// Apply pending migrations (idempotent; adopts an existing database).
    Deploy(ProvisioningDeployArgs),
    /// Show applied/pending migrations of the history table.
    Status(ProvisioningStatusArgs),
}

/// `migrate audit|log deploy`.
#[derive(Debug, Args)]
pub struct ProvisioningDeployArgs {
    /// Migration history directory (default: `db/<kind>/migrations` or the `PG_*_MIGRATIONS_DIR`).
    #[arg(long)]
    pub dir: Option<PathBuf>,
    /// Database URL (default: `AUDIT_DATABASE_URL` / `LOG_DATABASE_URL`).
    #[arg(long = "database-url")]
    pub database_url: Option<String>,
    /// Runtime writer role granted by the migrations (default: `*_DB_USER`, then `gw_audit_writer`/`gw_log_writer`).
    #[arg(long = "writer-role")]
    pub writer_role: Option<String>,
    /// Re-run every migration even when it is recorded (repairs DDL rendered again by an older deploy).
    #[arg(long)]
    pub reapply: bool,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
}

/// `migrate audit|log status`.
#[derive(Debug, Args)]
pub struct ProvisioningStatusArgs {
    /// Migration history directory.
    #[arg(long)]
    pub dir: Option<PathBuf>,
    /// Database URL (default: `AUDIT_DATABASE_URL` / `LOG_DATABASE_URL`).
    #[arg(long = "database-url")]
    pub database_url: Option<String>,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
    /// Exit 1 when the database is not up to date.
    #[arg(long)]
    pub check: bool,
}

/// One row of `schema_migrations`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRow {
    /// Row id (uuid).
    pub id: String,
    /// Migration directory name.
    pub name: String,
    /// Stored checksum.
    pub checksum: String,
    /// Transactional or no-transaction.
    pub mode: String,
    /// Start time.
    pub started_at: DateTime<Utc>,
    /// Finish time; `None` means an interrupted run.
    pub finished_at: Option<DateTime<Utc>>,
    /// Duration of the script.
    pub duration_ms: Option<i64>,
    /// Role that applied it.
    pub applied_by: String,
    /// Failure text of an interrupted no-transaction run.
    pub logs: Option<String>,
}

/// One migration applied by this run.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvisioningApplied {
    /// Directory name.
    pub name: String,
    /// Checksum written to `schema_migrations`.
    pub checksum: String,
    /// Execution mode.
    pub mode: MigrationMode,
    /// Wall-clock duration.
    pub duration_ms: u64,
    /// True when the migration was already recorded and `--reapply` ran it again.
    pub replayed: bool,
}

/// Result of one provisioning deploy.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvisioningDeployReport {
    /// `audit` or `log`.
    pub database_kind: &'static str,
    /// Redacted endpoint, filled in by the CLI.
    pub database: Option<String>,
    /// History directory used.
    pub history_dir: String,
    /// Migrations executed by this run, in order.
    pub applied: Vec<ProvisioningApplied>,
    /// Local migrations already recorded before this run.
    pub already_applied: usize,
    /// Pending migrations found before applying.
    pub pending_before: usize,
    /// Overall duration.
    pub duration_ms: u64,
    /// Non-fatal observations.
    pub warnings: Vec<String>,
    /// True when nothing was executed.
    pub no_op: bool,
}

impl ProvisioningDeployReport {
    /// Human-readable summary.
    #[must_use]
    pub fn human(&self) -> String {
        let mut out = String::new();
        if let Some(database) = &self.database {
            out.push_str(&format!("Database: {database}\n"));
        }
        if self.no_op {
            out.push_str(&format!(
                "{} database: no pending migrations ({} already applied).\n",
                self.database_kind, self.already_applied
            ));
        } else {
            out.push_str(&format!(
                "{} database: applied {} migration(s) in {} ms ({} already applied).\n",
                self.database_kind,
                self.applied.len(),
                self.duration_ms,
                self.already_applied
            ));
            for migration in &self.applied {
                out.push_str(&format!(
                    "  + {} [{}]{} {} ms\n",
                    migration.name,
                    migration.mode,
                    if migration.replayed {
                        " (replayed)"
                    } else {
                        ""
                    },
                    migration.duration_ms
                ));
            }
        }
        for warning in &self.warnings {
            out.push_str(&format!("WARNING: {warning}\n"));
        }
        out
    }
}

/// Result of one provisioning status read.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvisioningStatusReport {
    /// `audit` or `log`.
    pub database_kind: &'static str,
    /// Redacted endpoint.
    pub database: Option<String>,
    /// False when `schema_migrations` does not exist yet (nothing was ever deployed).
    pub initialized: bool,
    /// History rows.
    pub applied: Vec<HistoryRow>,
    /// Local migrations with no finished row.
    pub pending: Vec<String>,
    /// Local migrations whose stored checksum differs.
    pub modified: Vec<String>,
    /// Recorded migrations with no local directory.
    pub missing_locally: Vec<String>,
    /// True when nothing is pending, modified, missing or interrupted.
    pub up_to_date: bool,
}

impl ProvisioningStatusReport {
    /// Human-readable summary.
    #[must_use]
    pub fn human(&self) -> String {
        let mut out = String::new();
        if let Some(database) = &self.database {
            out.push_str(&format!("Database: {database}\n"));
        }
        out.push_str(&format!(
            "{} database: {} applied, {} pending, {} modified, {} missing locally\n",
            self.database_kind,
            self.applied.len(),
            self.pending.len(),
            self.modified.len(),
            self.missing_locally.len()
        ));
        for name in &self.pending {
            out.push_str(&format!("  pending: {name}\n"));
        }
        for name in &self.modified {
            out.push_str(&format!("  MODIFIED: {name}\n"));
        }
        if !self.missing_locally.is_empty() {
            out.push_str(&format!(
                "  recorded but missing from this release: {}\n",
                self.missing_locally.join(", ")
            ));
        }
        out.push_str(if self.up_to_date {
            "Database is up to date.\n"
        } else {
            "Database is NOT up to date.\n"
        });
        out
    }
}

/// A loaded provisioning history plus the deploy/status entry points.
#[derive(Debug, Clone)]
pub struct ProvisioningMigrator {
    database: ProvisioningDatabase,
    history: MigrationHistory,
}

impl ProvisioningMigrator {
    /// Use a loaded history.
    #[must_use]
    pub fn new(database: ProvisioningDatabase, history: MigrationHistory) -> Self {
        Self { database, history }
    }

    /// Load a history directory.
    pub fn from_dir(
        database: ProvisioningDatabase,
        dir: impl AsRef<Path>,
    ) -> Result<Self, MigrateError> {
        Ok(Self::new(database, MigrationHistory::load(dir)?))
    }

    /// Load the shipped history (`db/<kind>/migrations` or the environment override).
    pub fn load(database: ProvisioningDatabase) -> Result<Self, MigrateError> {
        Ok(Self::new(
            database,
            MigrationHistory::load(database.default_dir())?,
        ))
    }

    /// The loaded history.
    #[must_use]
    pub fn history(&self) -> &MigrationHistory {
        &self.history
    }

    /// Which database this history belongs to.
    #[must_use]
    pub fn database(&self) -> ProvisioningDatabase {
        self.database
    }

    /// Apply the migrations.
    pub async fn deploy(
        &self,
        pool: &PgPool,
        settings: &[(String, String)],
        reapply: bool,
    ) -> Result<ProvisioningDeployReport, MigrateError> {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| db_error("acquire a migration connection", error))?;
        let result = async {
            apply_session_options(&mut conn, settings).await?;
            self.deploy_on(&mut conn, reapply).await
        }
        .await;
        let _ = conn.close().await;
        result
    }

    /// Apply the migrations on an existing session (the session lock is released here).
    pub async fn deploy_on(
        &self,
        conn: &mut PgConnection,
        reapply: bool,
    ) -> Result<ProvisioningDeployReport, MigrateError> {
        let started = Instant::now();
        self.acquire_lock(conn).await?;
        let result = self.deploy_locked(conn, started, reapply).await;
        if let Err(error) = self.release_lock(conn).await {
            tracing::warn!(
                error = %error,
                "provisioning advisory lock was not released; the session must be closed"
            );
        }
        result
    }

    async fn acquire_lock(&self, conn: &mut PgConnection) -> Result<(), MigrateError> {
        sqlx::query("SET lock_timeout = '5s'")
            .execute(&mut *conn)
            .await
            .map_err(|error| db_error("set the migration lock timeout", error))?;
        let locked = sqlx::query("SELECT pg_advisory_lock($1)")
            .bind(self.database.lock_key())
            .execute(&mut *conn)
            .await;
        let reset = sqlx::query("RESET lock_timeout").execute(&mut *conn).await;
        if let Err(error) = reset {
            return Err(db_error("reset the migration lock timeout", error));
        }
        match locked {
            Ok(_) => Ok(()),
            Err(error) => Err(db_error("acquire the provisioning advisory lock", error)),
        }
    }

    async fn release_lock(&self, conn: &mut PgConnection) -> Result<(), MigrateError> {
        let released: bool = sqlx::query_scalar("SELECT pg_advisory_unlock($1)")
            .bind(self.database.lock_key())
            .fetch_one(&mut *conn)
            .await
            .map_err(|error| db_error("release the provisioning advisory lock", error))?;
        if !released {
            return Err(MigrateError::History(format!(
                "{} provisioning advisory lock was not held at release time",
                self.database.as_str()
            )));
        }
        Ok(())
    }

    async fn deploy_locked(
        &self,
        conn: &mut PgConnection,
        started: Instant,
        reapply: bool,
    ) -> Result<ProvisioningDeployReport, MigrateError> {
        self.ensure_history(conn).await?;
        let rows = load_rows(conn).await?;
        let mut warnings = Vec::new();

        let mut finished: std::collections::BTreeMap<&str, &HistoryRow> =
            std::collections::BTreeMap::new();
        let mut interrupted: Vec<&HistoryRow> = Vec::new();
        for row in &rows {
            if row.finished_at.is_some() {
                finished.insert(row.name.as_str(), row);
            } else {
                interrupted.push(row);
            }
        }

        if !interrupted.is_empty() && !reapply {
            let names: Vec<String> = interrupted
                .iter()
                .map(|row| format!("{} (started {})", row.name, row.started_at))
                .collect();
            return Err(MigrateError::FailedMigration {
                detail: format!(
                    "interrupted migration row(s) in {HISTORY_TABLE}: {}; re-run with --reapply or delete the row",
                    names.join("; ")
                ),
            });
        }

        let mut modified = Vec::new();
        for migration in &self.history.migrations {
            let Some(row) = finished.get(migration.name.as_str()) else {
                continue;
            };
            match checksum::matches(&migration.sql, &row.checksum) {
                Some(ChecksumMatch::Exact) => {}
                Some(kind) => warnings.push(format!(
                    "{} checksum matched in legacy form ({kind:?}); the row was not rewritten",
                    migration.name
                )),
                None => modified.push(format!(
                    "{} stored {} expected {}",
                    migration.name, row.checksum, migration.checksum
                )),
            }
        }
        if !modified.is_empty() && !reapply {
            return Err(MigrateError::ChecksumMismatch {
                detail: modified.join("; "),
            });
        }

        let local: std::collections::BTreeSet<&str> = self
            .history
            .migrations
            .iter()
            .map(|migration| migration.name.as_str())
            .collect();
        let missing: Vec<&str> = finished
            .keys()
            .filter(|name| !local.contains(**name))
            .copied()
            .collect();
        if !missing.is_empty() {
            warnings.push(format!(
                "the database has migrations missing from this release: {}",
                missing.join(", ")
            ));
        }

        // `--reapply` executes every local migration; deploy executes the unrecorded ones. An
        // interrupted row is removed first so the migration can record a clean one.
        let selected: Vec<&MigrationFile> = if reapply {
            for row in &interrupted {
                sqlx::query(DELETE_HISTORY_SQL)
                    .bind(&row.id)
                    .execute(&mut *conn)
                    .await
                    .map_err(|error| db_error("clear an interrupted migration row", error))?;
                warnings.push(format!(
                    "{} had an interrupted row; it is being replayed",
                    row.name
                ));
            }
            self.history.migrations.iter().collect()
        } else {
            self.history
                .migrations
                .iter()
                .filter(|migration| !finished.contains_key(migration.name.as_str()))
                .collect()
        };
        let already_applied = self.history.migrations.len().saturating_sub(
            self.history
                .migrations
                .iter()
                .filter(|migration| !finished.contains_key(migration.name.as_str()))
                .count(),
        );
        let pending_before = selected.len();

        let mut applied = Vec::with_capacity(selected.len());
        for migration in selected {
            let replayed = finished.contains_key(migration.name.as_str());
            let migration_started = Instant::now();
            match migration.mode {
                MigrationMode::Transactional => {
                    apply_transactional(conn, migration, migration_started).await?
                }
                MigrationMode::NoTransaction => {
                    apply_no_transaction(conn, migration, migration_started).await?
                }
            }
            let duration_ms = elapsed_ms(migration_started);
            applied.push(ProvisioningApplied {
                name: migration.name.clone(),
                checksum: migration.checksum.clone(),
                mode: migration.mode,
                duration_ms,
                replayed,
            });
            tracing::info!(
                database = self.database.as_str(),
                migration = %migration.name,
                replayed,
                duration_ms,
                "provisioning migration applied"
            );
        }

        Ok(ProvisioningDeployReport {
            database_kind: self.database.as_str(),
            database: None,
            history_dir: self.history.dir.display().to_string(),
            no_op: applied.is_empty(),
            applied,
            already_applied,
            pending_before,
            duration_ms: elapsed_ms(started),
            warnings,
        })
    }

    async fn ensure_history(&self, conn: &mut PgConnection) -> Result<(), MigrateError> {
        // Unlike the core history, the schema may already hold the objects (adoption): the scripts
        // are idempotent, so the history table is simply added and every migration is applied.
        sqlx::raw_sql(CREATE_HISTORY_TABLE_SQL)
            .execute(&mut *conn)
            .await
            .map_err(|error| db_error("create schema_migrations", error))?;
        Ok(())
    }

    /// Read the status on a dedicated pooled connection.
    pub async fn status(&self, pool: &PgPool) -> Result<ProvisioningStatusReport, MigrateError> {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| db_error("acquire a status connection", error))?;
        self.status_on(&mut conn).await
    }

    /// Read the status on an existing connection (read-only).
    pub async fn status_on(
        &self,
        conn: &mut PgConnection,
    ) -> Result<ProvisioningStatusReport, MigrateError> {
        // Static literal: the history table name is a compile-time constant.
        let initialized: bool =
            sqlx::query_scalar("SELECT to_regclass('public.schema_migrations') IS NOT NULL")
                .fetch_one(&mut *conn)
                .await
                .map_err(|error| db_error("inspect schema_migrations", error))?;
        let rows = if initialized {
            load_rows(conn).await?
        } else {
            Vec::new()
        };
        let mut finished: std::collections::BTreeMap<&str, &HistoryRow> =
            std::collections::BTreeMap::new();
        let mut interrupted = 0_usize;
        for row in &rows {
            if row.finished_at.is_some() {
                finished.insert(row.name.as_str(), row);
            } else {
                interrupted += 1;
            }
        }
        let local: std::collections::BTreeSet<&str> = self
            .history
            .migrations
            .iter()
            .map(|migration| migration.name.as_str())
            .collect();
        let mut pending = Vec::new();
        let mut modified = Vec::new();
        for migration in &self.history.migrations {
            match finished.get(migration.name.as_str()) {
                None => pending.push(migration.name.clone()),
                Some(row) => {
                    if checksum::matches(&migration.sql, &row.checksum).is_none() {
                        modified.push(migration.name.clone());
                    }
                }
            }
        }
        let missing_locally: Vec<String> = finished
            .keys()
            .filter(|name| !local.contains(**name))
            .map(|name| (*name).to_owned())
            .collect();
        let up_to_date = initialized
            && interrupted == 0
            && pending.is_empty()
            && modified.is_empty()
            && missing_locally.is_empty();
        Ok(ProvisioningStatusReport {
            database_kind: self.database.as_str(),
            database: None,
            initialized,
            applied: rows,
            pending,
            modified,
            missing_locally,
            up_to_date,
        })
    }
}

/// The `schema_migrations` DDL. Smaller than Prisma's table: these histories are applied by this
/// binary only, and the columns keep the same meanings (`finished_at` null = interrupted).
pub const CREATE_HISTORY_TABLE_SQL: &str = r#"CREATE TABLE IF NOT EXISTS public.schema_migrations (
    id           UUID PRIMARY KEY,
    name         TEXT NOT NULL UNIQUE,
    checksum     TEXT NOT NULL,
    mode         TEXT NOT NULL,
    started_at   TIMESTAMPTZ NOT NULL,
    finished_at  TIMESTAMPTZ,
    duration_ms  BIGINT,
    applied_by   NAME NOT NULL DEFAULT session_user,
    logs         TEXT
)"#;

/// Record a migration before its script runs.
///
/// `id` is bound as text, so the placeholder **must** be cast: PostgreSQL refuses to assign a
/// `text` expression to the `uuid` column (`column "id" is of type uuid but expression is of type
/// text`). The same cast is used by [`DELETE_HISTORY_SQL`].
pub const INSERT_HISTORY_SQL: &str =
    "INSERT INTO public.schema_migrations (id, name, checksum, mode, started_at)
     VALUES ($1::uuid, $2, $3, $4, $5)
     ON CONFLICT (name) DO UPDATE
        SET checksum = EXCLUDED.checksum,
            mode = EXCLUDED.mode,
            started_at = EXCLUDED.started_at,
            finished_at = NULL,
            duration_ms = NULL,
            logs = NULL,
            applied_by = session_user";

/// Remove an interrupted row before `--reapply` runs its migration again.
pub const DELETE_HISTORY_SQL: &str = "DELETE FROM public.schema_migrations WHERE id = $1::uuid";

async fn apply_transactional(
    conn: &mut PgConnection,
    migration: &MigrationFile,
    started: Instant,
) -> Result<(), MigrateError> {
    let mut tx = conn
        .begin()
        .await
        .map_err(|error| db_error("begin a provisioning transaction", error))?;
    let id = Uuid::new_v4().to_string();
    let started_at = Utc::now();
    let insert = sqlx::query(INSERT_HISTORY_SQL)
        .bind(&id)
        .bind(&migration.name)
        .bind(&migration.checksum)
        .bind(migration.mode.as_str())
        .bind(started_at)
        .execute(&mut *tx)
        .await;
    if let Err(error) = insert {
        let _ = tx.rollback().await;
        return Err(db_error(
            &format!("record migration {}", migration.name),
            error,
        ));
    }
    if let Err(error) = sqlx::raw_sql(AssertSqlSafe(migration.sql.as_str()))
        .execute(&mut *tx)
        .await
    {
        let _ = tx.rollback().await;
        return Err(db_error(
            &format!("apply migration {}", migration.name),
            error,
        ));
    }
    if let Err(error) = sqlx::query(
        "UPDATE public.schema_migrations
            SET finished_at = $1, duration_ms = $2
          WHERE name = $3",
    )
    .bind(Utc::now())
    .bind(i64::try_from(elapsed_ms(started)).unwrap_or(i64::MAX))
    .bind(&migration.name)
    .execute(&mut *tx)
    .await
    {
        let _ = tx.rollback().await;
        return Err(db_error(
            &format!("finish migration {}", migration.name),
            error,
        ));
    }
    tx.commit()
        .await
        .map_err(|error| db_error(&format!("commit migration {}", migration.name), error))
}

async fn apply_no_transaction(
    conn: &mut PgConnection,
    migration: &MigrationFile,
    started: Instant,
) -> Result<(), MigrateError> {
    // Record first, like Prisma: a failure in autocommit mode leaves a visible interrupted row.
    sqlx::query(INSERT_HISTORY_SQL)
        .bind(Uuid::new_v4().to_string())
        .bind(&migration.name)
        .bind(&migration.checksum)
        .bind(migration.mode.as_str())
        .bind(Utc::now())
        .execute(&mut *conn)
        .await
        .map_err(|error| db_error(&format!("record migration {}", migration.name), error))?;
    for (index, statement) in sql::split(&migration.sql).iter().enumerate() {
        if let Err(error) = sqlx::raw_sql(AssertSqlSafe(statement.sql.as_str()))
            .execute(&mut *conn)
            .await
        {
            let logs: String = format!(
                "statement {} (line {}): {}",
                index + 1,
                statement.line,
                error
            )
            .chars()
            .take(4_000)
            .collect();
            let _ = sqlx::query("UPDATE public.schema_migrations SET logs = $1 WHERE name = $2")
                .bind(&logs)
                .bind(&migration.name)
                .execute(&mut *conn)
                .await;
            return Err(db_error(
                &format!("apply migration {}", migration.name),
                error,
            ));
        }
    }
    sqlx::query(
        "UPDATE public.schema_migrations SET finished_at = $1, duration_ms = $2 WHERE name = $3",
    )
    .bind(Utc::now())
    .bind(i64::try_from(elapsed_ms(started)).unwrap_or(i64::MAX))
    .bind(&migration.name)
    .execute(&mut *conn)
    .await
    .map_err(|error| db_error(&format!("finish migration {}", migration.name), error))?;
    Ok(())
}

/// Every row of `schema_migrations`, oldest first.
pub async fn load_rows(conn: &mut PgConnection) -> Result<Vec<HistoryRow>, MigrateError> {
    let rows = sqlx::query(
        "SELECT id::text AS id, name, checksum, mode, started_at, finished_at, duration_ms,
                applied_by::text AS applied_by, logs
           FROM public.schema_migrations
          ORDER BY started_at ASC, name ASC",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| db_error("read schema_migrations", error))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(HistoryRow {
            id: row
                .try_get("id")
                .map_err(|error| db_error("decode schema_migrations.id", error))?,
            name: row
                .try_get("name")
                .map_err(|error| db_error("decode schema_migrations.name", error))?,
            checksum: row
                .try_get("checksum")
                .map_err(|error| db_error("decode schema_migrations.checksum", error))?,
            mode: row
                .try_get("mode")
                .map_err(|error| db_error("decode schema_migrations.mode", error))?,
            started_at: row
                .try_get("started_at")
                .map_err(|error| db_error("decode schema_migrations.started_at", error))?,
            finished_at: row
                .try_get("finished_at")
                .map_err(|error| db_error("decode schema_migrations.finished_at", error))?,
            duration_ms: row
                .try_get("duration_ms")
                .map_err(|error| db_error("decode schema_migrations.duration_ms", error))?,
            applied_by: row
                .try_get("applied_by")
                .map_err(|error| db_error("decode schema_migrations.applied_by", error))?,
            logs: row
                .try_get("logs")
                .map_err(|error| db_error("decode schema_migrations.logs", error))?,
        });
    }
    Ok(out)
}

/// Resolve the audit/log database URL: explicit, then the dedicated environment variable.
///
/// `DATABASE_URL` is deliberately not a fallback: applying audit or log DDL to the core database
/// would create the wrong schema there.
pub fn resolve_database_url(
    env: &Env,
    database: ProvisioningDatabase,
    explicit: Option<&str>,
) -> Result<String, MigrateError> {
    let url = match explicit.map(str::trim).filter(|value| !value.is_empty()) {
        Some(url) => url.to_owned(),
        None => env
            .get_non_empty(database.database_url_env())
            .ok_or_else(|| {
                MigrateError::Precondition(format!(
                    "{} is required (or pass --database-url)",
                    database.database_url_env()
                ))
            })?,
    };
    crate::migrate::validate_postgres_url(&url)?;
    Ok(url)
}

/// Resolve the writer role: `--writer-role`, then `*_DB_USER`, then the documented default.
#[must_use]
pub fn resolve_writer_role(
    env: &Env,
    database: ProvisioningDatabase,
    explicit: Option<&str>,
) -> String {
    explicit
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| env.get_non_empty(database.writer_role_env()))
        .unwrap_or_else(|| database.default_writer_role().to_owned())
}

fn validate_role(role: &str) -> Result<(), MigrateError> {
    let mut chars = role.chars();
    let valid_first = chars
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_');
    if !valid_first || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '$') {
        return Err(MigrateError::Usage(format!(
            "writer role {role:?} is not a valid unquoted PostgreSQL role name"
        )));
    }
    Ok(())
}

async fn connect(url: &str) -> Result<PgPool, MigrateError> {
    crate::migrate::validate_postgres_url(url)?;
    pg_db::connect_pool(&pg_db::PoolSpec {
        kind: pg_db::PoolKind::Main,
        url: url.to_owned(),
        tuning: pg_db::PoolTuning {
            max_connections: 2,
            ..pg_db::PoolTuning::default()
        },
    })
    .await
    .map_err(|error| MigrateError::Database {
        context: "connect to the audit/log database".to_owned(),
        detail: error.to_string(),
    })
}

async fn run_deploy(
    pool: &PgPool,
    database: ProvisioningDatabase,
    args: &ProvisioningDeployArgs,
    env: &Env,
    database_label: Option<String>,
) -> Result<(), MigrateError> {
    let migrator = match args.dir.as_deref() {
        Some(dir) => ProvisioningMigrator::from_dir(database, dir)?,
        None => ProvisioningMigrator::load(database)?,
    };
    let role = resolve_writer_role(env, database, args.writer_role.as_deref());
    validate_role(&role)?;
    let settings = vec![(database.writer_role_setting().to_owned(), role.clone())];
    let mut report = migrator.deploy(pool, &settings, args.reapply).await?;
    report.database = database_label;
    if args.json {
        print_json(&report)?;
    } else {
        print!("{}", report.human());
    }
    Ok(())
}

async fn run_status(
    pool: &PgPool,
    database: ProvisioningDatabase,
    args: &ProvisioningStatusArgs,
    database_label: Option<String>,
) -> Result<(), MigrateError> {
    let migrator = match args.dir.as_deref() {
        Some(dir) => ProvisioningMigrator::from_dir(database, dir)?,
        None => ProvisioningMigrator::load(database)?,
    };
    let mut report = migrator.status(pool).await?;
    report.database = database_label;
    if args.json {
        print_json(&report)?;
    } else {
        print!("{}", report.human());
    }
    if args.check && !report.up_to_date {
        return Err(MigrateError::NotUpToDate);
    }
    Ok(())
}

fn print_json(value: &impl serde::Serialize) -> Result<(), MigrateError> {
    println!(
        "{}",
        serde_json::to_string_pretty(value)
            .map_err(|error| MigrateError::History(format!("serialise JSON: {error}")))?
    );
    Ok(())
}

/// Run a provisioning command with the process environment.
pub async fn run_env(
    env: &Env,
    database: ProvisioningDatabase,
    args: ProvisioningArgs,
) -> Result<(), MigrateError> {
    match args.command {
        ProvisioningCommand::Deploy(args) => {
            let url = resolve_database_url(env, database, args.database_url.as_deref())?;
            run_deploy_url(env, database, &url, &args).await
        }
        ProvisioningCommand::Status(args) => {
            let url = resolve_database_url(env, database, args.database_url.as_deref())?;
            run_status_url(database, &url, &args).await
        }
    }
}

async fn run_deploy_url(
    env: &Env,
    database: ProvisioningDatabase,
    url: &str,
    args: &ProvisioningDeployArgs,
) -> Result<(), MigrateError> {
    let label = database_label(url);
    let pool = connect(url).await?;
    let result = run_deploy(&pool, database, args, env, label).await;
    let _ = pool.close().await;
    result
}

async fn run_status_url(
    database: ProvisioningDatabase,
    url: &str,
    args: &ProvisioningStatusArgs,
) -> Result<(), MigrateError> {
    let label = database_label(url);
    let pool = connect(url).await?;
    let result = run_status(&pool, database, args, label).await;
    let _ = pool.close().await;
    result
}

/// Run a provisioning command against an existing pool (used by tests and the binary).
pub async fn run(
    pool: &PgPool,
    database: ProvisioningDatabase,
    args: ProvisioningArgs,
) -> Result<(), MigrateError> {
    let env = Env::default();
    match args.command {
        ProvisioningCommand::Deploy(args) => run_deploy(pool, database, &args, &env, None).await,
        ProvisioningCommand::Status(args) => run_status(pool, database, &args, None).await,
    }
}

/// Run a provisioning command with an explicit URL.
///
/// The `--database-url` flag inside the command wins over `url`; `url` is the already-resolved
/// audit/log endpoint. The caller owns redaction (as with [`crate::migrate::run_url`]).
pub async fn run_url(
    database: ProvisioningDatabase,
    url: &str,
    args: ProvisioningArgs,
) -> Result<(), MigrateError> {
    let explicit = match &args.command {
        ProvisioningCommand::Deploy(args) => args.database_url.clone(),
        ProvisioningCommand::Status(args) => args.database_url.clone(),
    };
    let url = explicit
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| url.to_owned());
    crate::migrate::validate_postgres_url(&url)?;
    let env = Env::default();
    let result = match args.command {
        ProvisioningCommand::Deploy(args) => run_deploy_url(&env, database, &url, &args).await,
        ProvisioningCommand::Status(args) => run_status_url(database, &url, &args).await,
    };
    result.map_err(|error| error.redact(&url))
}

fn database_label(url: &str) -> Option<String> {
    pg_db::parse_database_url(url, pg_db::ApplicationName::Custom)
        .ok()
        .map(|parsed| parsed.redacted())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Debug, Parser)]
    struct TestCli {
        #[command(subcommand)]
        command: crate::migrate::MigrateCommand,
    }

    fn history(database: ProvisioningDatabase) -> MigrationHistory {
        MigrationHistory::load(database.default_dir()).expect("shipped provisioning history")
    }

    #[test]
    fn audit_history_is_versioned_and_complete() {
        let history = history(ProvisioningDatabase::Audit);
        assert_eq!(
            history.names(),
            vec![
                "20261129130000_audit_database_bootstrap",
                "20261129130100_audit_integrity",
                "20261130140000_audit_chain_head",
            ]
        );
    }

    #[test]
    fn log_history_is_versioned_and_complete() {
        let history = history(ProvisioningDatabase::Log);
        assert_eq!(
            history.names(),
            vec![
                "20261129130000_log_database_bootstrap",
                "20261129130100_log_default_partitions_and_alerts",
            ]
        );
    }

    #[test]
    fn manifests_cover_every_provisioning_migration() {
        for database in [ProvisioningDatabase::Audit, ProvisioningDatabase::Log] {
            let history = history(database);
            let manifest = history
                .dir
                .parent()
                .map(|parent| parent.join("migrations.sha256"))
                .expect("manifest path");
            let checked = history.verify_manifest(&manifest).expect("manifest");
            assert_eq!(
                checked,
                history.migrations.len(),
                "{} manifest must list every migration",
                database.as_str()
            );
        }
    }

    #[test]
    fn audit_sql_contains_the_chain_and_immutability_objects() {
        let history = history(ProvisioningDatabase::Audit);
        let sql = history
            .migrations
            .iter()
            .map(|migration| migration.sql.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        for needle in [
            "CREATE TABLE IF NOT EXISTS audit_records",
            "compute_audit_chain_hash_trg",
            "verify_audit_chain",
            "forbid_audit_mutation",
            "BEFORE UPDATE OR DELETE OR TRUNCATE",
            "pgw.audit_writer_role",
        ] {
            assert!(sql.contains(needle), "audit migrations miss {needle}");
        }
    }

    #[test]
    fn log_sql_contains_default_partitions_and_alerts() {
        let history = history(ProvisioningDatabase::Log);
        let sql = history
            .migrations
            .iter()
            .map(|migration| migration.sql.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        for needle in [
            "PARTITION OF attempt_step_logs DEFAULT",
            "PARTITION OF http_access_logs DEFAULT",
            "log_partition_alerts",
            "pgw_ensure_log_partitions",
            "pgw_repair_log_default_partition",
            "ensure_log_partitions",
        ] {
            assert!(sql.contains(needle), "log migrations miss {needle}");
        }
    }

    #[test]
    fn the_history_table_ddl_matches_the_metadata_columns() {
        for column in [
            "id",
            "name",
            "checksum",
            "mode",
            "started_at",
            "finished_at",
            "duration_ms",
            "applied_by",
            "logs",
        ] {
            assert!(
                CREATE_HISTORY_TABLE_SQL.contains(column),
                "missing {column}"
            );
        }
    }

    #[test]
    fn history_rows_cast_the_text_uuid_parameter() {
        // Regression: `id` is a uuid column but the id is generated as a String and bound as text.
        // Without the cast PostgreSQL rejects the insert with
        // `column "id" is of type uuid but expression is of type text`, and the migration script
        // never runs.
        assert!(
            INSERT_HISTORY_SQL.contains("$1::uuid"),
            "the history insert must cast the text id to uuid"
        );
        assert!(
            DELETE_HISTORY_SQL.contains("$1::uuid"),
            "the interrupted-row delete must cast the text id to uuid"
        );
        assert!(
            CREATE_HISTORY_TABLE_SQL.contains("id           UUID PRIMARY KEY"),
            "schema_migrations.id must stay UUID"
        );
    }

    #[test]
    fn provisioning_history_is_adoptable_and_rerunnable() {
        // A fresh database, a database provisioned by the TypeScript engine, and a database left
        // behind by a failed run must all converge on the same two recorded migrations:
        // - the history table is created with IF NOT EXISTS, never recreated;
        // - the insert updates an existing row for the same name, so a replay is idempotent;
        // - every object-creation statement in both histories is idempotent.
        assert!(CREATE_HISTORY_TABLE_SQL.contains("CREATE TABLE IF NOT EXISTS"));
        assert!(INSERT_HISTORY_SQL.contains("ON CONFLICT (name) DO UPDATE"));
        for database in [ProvisioningDatabase::Audit, ProvisioningDatabase::Log] {
            let history = history(database);
            let expected = match database {
                ProvisioningDatabase::Audit => 3,
                ProvisioningDatabase::Log => 2,
            };
            assert_eq!(
                history.migrations.len(),
                expected,
                "{} history",
                database.as_str()
            );
            let sql = history
                .migrations
                .iter()
                .map(|migration| migration.sql.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let required: &[&str] = match database {
                ProvisioningDatabase::Audit => &[
                    "CREATE TABLE IF NOT EXISTS audit_records",
                    "CREATE OR REPLACE FUNCTION compute_audit_chain_hash_trg",
                    "CREATE OR REPLACE FUNCTION verify_audit_chain",
                ],
                ProvisioningDatabase::Log => &[
                    "CREATE TABLE IF NOT EXISTS attempt_step_logs",
                    "CREATE TABLE IF NOT EXISTS attempt_step_logs_default",
                    "CREATE TABLE IF NOT EXISTS log_partition_alerts",
                    "CREATE OR REPLACE FUNCTION pgw_ensure_log_partitions",
                ],
            };
            for statement in required {
                assert!(
                    sql.contains(statement),
                    "{}: adoption statement {statement} is missing",
                    database.as_str()
                );
            }
        }
    }

    #[test]
    fn cli_shapes_parse() {
        let cli = TestCli::try_parse_from([
            "core-rs",
            "audit",
            "deploy",
            "--reapply",
            "--writer-role",
            "gw_audit_writer",
            "--json",
        ])
        .expect("audit deploy");
        let crate::migrate::MigrateCommand::Audit(args) = cli.command else {
            panic!("expected the audit command");
        };
        let ProvisioningCommand::Deploy(deploy) = args.command else {
            panic!("expected deploy");
        };
        assert!(deploy.reapply);
        assert!(deploy.json);
        assert_eq!(deploy.writer_role.as_deref(), Some("gw_audit_writer"));

        let cli =
            TestCli::try_parse_from(["core-rs", "log", "status", "--check"]).expect("log status");
        let crate::migrate::MigrateCommand::Log(args) = cli.command else {
            panic!("expected the log command");
        };
        let ProvisioningCommand::Status(status) = args.command else {
            panic!("expected status");
        };
        assert!(status.check);
    }

    #[test]
    fn role_resolution_prefers_the_flag_then_the_environment() {
        let env = Env::default().with_value("AUDIT_DB_USER", "gw_audit_custom");
        assert_eq!(
            resolve_writer_role(&env, ProvisioningDatabase::Audit, Some("explicit")),
            "explicit"
        );
        assert_eq!(
            resolve_writer_role(&env, ProvisioningDatabase::Audit, None),
            "gw_audit_custom"
        );
        assert_eq!(
            resolve_writer_role(&Env::default(), ProvisioningDatabase::Log, None),
            "gw_log_writer"
        );
        assert!(validate_role("gw_audit_writer").is_ok());
        assert!(validate_role("evil; DROP ROLE x").is_err());
        assert!(validate_role("").is_err());
        assert!(validate_role("1starts_with_digit").is_err());
    }

    #[test]
    fn the_url_is_required_and_never_falls_back_to_the_core_database() {
        let env = Env::default().with_value("DATABASE_URL", "postgresql://u@h/core");
        let error = resolve_database_url(&env, ProvisioningDatabase::Audit, None)
            .expect_err("audit URL is required");
        assert!(error.to_string().contains("AUDIT_DATABASE_URL"));
        assert_eq!(error.exit_code(), 3);

        let env = env.with_value("AUDIT_DATABASE_URL", "postgresql://u@h/audit");
        assert_eq!(
            resolve_database_url(&env, ProvisioningDatabase::Audit, None).expect("audit"),
            "postgresql://u@h/audit"
        );
        assert_eq!(
            resolve_database_url(
                &env,
                ProvisioningDatabase::Audit,
                Some("postgresql://explicit/audit")
            )
            .expect("explicit"),
            "postgresql://explicit/audit"
        );
    }
}
