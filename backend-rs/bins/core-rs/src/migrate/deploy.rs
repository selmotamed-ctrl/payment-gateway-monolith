//! Prisma-compatible migration application.
//!
//! Deploy protocol (chapter 4 §5, Prisma 7.10 semantics):
//!
//! 1. connect through the session-safe endpoint (the caller resolves it; see
//!    [`crate::migrate::resolve_database_url`]);
//! 2. `SET lock_timeout = '5s'`, take `pg_advisory_lock(72707369)` (Prisma's key, so a concurrent
//!    `prisma migrate deploy` is excluded), then `RESET lock_timeout`;
//! 3. create `_prisma_migrations` only when the schema is empty, exactly like Prisma's
//!    `DatabaseSchemaNotEmpty` refusal;
//! 4. refuse a dirty row (started, not finished, not rolled back) and a changed checksum;
//! 5. apply each pending migration in name order, one transaction per migration (or statement by
//!    statement in autocommit for a `-- pgw:no-transaction` file), inserting the
//!    `_prisma_migrations` row with Prisma's columns and finishing it only after the script
//!    succeeds.
//!
//! Checksum compatibility is delegated to [`crate::migrate::checksum`]: new rows use the padded
//! SHA-256 of the exact script, comparisons also accept CRLF/LF variants and the obsolete unpadded
//! form.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool, Row};
use uuid::Uuid;

use crate::migrate::checksum::{self, ChecksumMatch};
use crate::migrate::history::{MigrationFile, MigrationHistory, MigrationMode};
use crate::migrate::schema::read_schema_version;
use crate::migrate::sql;
use crate::migrate::{db_error, MigrateError};

/// Prisma's migrations table.
pub const MIGRATIONS_TABLE: &str = "_prisma_migrations";
/// Prisma Migrate's advisory-lock key (`SELECT pg_advisory_lock(72707369)`).
pub const PRISMA_MIGRATE_LOCK_KEY: i64 = 72_707_369;
/// The exact PostgreSQL DDL Prisma 7.10 creates (`_prisma_migrations`).
pub const CREATE_MIGRATIONS_TABLE_SQL: &str = r#"CREATE TABLE IF NOT EXISTS "_prisma_migrations" (
    "id"                    VARCHAR(36) PRIMARY KEY NOT NULL,
    "checksum"              VARCHAR(64) NOT NULL,
    "finished_at"           TIMESTAMPTZ,
    "migration_name"        VARCHAR(255) NOT NULL,
    "logs"                  TEXT,
    "rolled_back_at"        TIMESTAMPTZ,
    "started_at"            TIMESTAMPTZ NOT NULL DEFAULT now(),
    "applied_steps_count"   INTEGER NOT NULL DEFAULT 0
)"#;

/// One `_prisma_migrations` row.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationRow {
    /// Random UUID generated before the script runs (Prisma: UUID v4).
    pub id: String,
    /// Stored checksum (padded for every row this migrator writes).
    pub checksum: String,
    /// Set only when the script completed successfully.
    pub finished_at: Option<DateTime<Utc>>,
    /// Migration directory name.
    pub migration_name: String,
    /// Error text of a failed applied step, if any.
    pub logs: Option<String>,
    /// Set by `prisma migrate resolve --rolled-back`; such a row is ignored by deploy.
    pub rolled_back_at: Option<DateTime<Utc>>,
    /// Row creation time (Prisma writes a client timestamp, not the default).
    pub started_at: DateTime<Utc>,
    /// Deprecated; 1 for every successful script this migrator applies.
    pub applied_steps_count: i32,
}

/// One newly applied migration.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedMigration {
    /// Directory name.
    pub name: String,
    /// Checksum written to `_prisma_migrations`.
    pub checksum: String,
    /// Execution mode.
    pub mode: MigrationMode,
    /// Wall-clock duration of the script.
    pub duration_ms: u64,
}

/// Result of one `migrate resolve` run.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveReport {
    /// Redacted endpoint; filled in by the CLI.
    pub database: Option<String>,
    /// Resolution mode (`applied` or `rolled-back`).
    pub action: &'static str,
    /// Target migration name.
    pub migration: String,
    /// Row id updated or inserted in `_prisma_migrations`.
    pub row_id: String,
    /// Checksum recorded on the row.
    pub checksum: String,
}

/// Result of one `migrate reset` run.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetReport {
    /// Redacted endpoint; filled in by the CLI.
    pub database: Option<String>,
    /// Recreated schema name.
    pub dropped_schema: String,
    /// Migrations re-applied after recreating the schema.
    pub deploy: DeployReport,
}

/// Result of one deploy run.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployReport {
    /// Redacted endpoint; filled in by the CLI, `null` for direct library use.
    pub database: Option<String>,
    /// Migrations applied by this run, in order.
    pub applied: Vec<AppliedMigration>,
    /// Local migrations already applied before this run.
    pub already_applied: usize,
    /// Pending migrations found before applying.
    pub pending_before: usize,
    /// Total run duration.
    pub duration_ms: u64,
    /// `schema_versions.version` after the run.
    pub schema_version: Option<i64>,
    /// Version compiled into this release.
    pub required_schema_version: u32,
    /// Exact match with the required version.
    pub schema_compatible: bool,
    /// Non-fatal observations (legacy checksum format, database ahead of this release, ...).
    pub warnings: Vec<String>,
    /// True when there was nothing to apply.
    pub no_op: bool,
}

/// Migration history plus deploy/status entry points.
#[derive(Debug, Clone)]
pub struct Migrator {
    history: MigrationHistory,
}

impl Migrator {
    /// Use a loaded history.
    #[must_use]
    pub fn new(history: MigrationHistory) -> Self {
        Self { history }
    }

    /// Load a history directory.
    pub fn from_dir(dir: impl AsRef<std::path::Path>) -> Result<Self, MigrateError> {
        Ok(Self::new(MigrationHistory::load(dir)?))
    }

    /// Load the shipped history (`db/migrations` or `PG_MIGRATIONS_DIR`).
    pub fn load_default() -> Result<Self, MigrateError> {
        Ok(Self::new(MigrationHistory::load_default()?))
    }

    /// The loaded history.
    #[must_use]
    pub fn history(&self) -> &MigrationHistory {
        &self.history
    }

    /// Apply pending migrations using a dedicated pooled connection.
    ///
    /// The connection is closed afterwards, which guarantees the session advisory lock is released
    /// even if an error left the session in an unknown state.
    pub async fn deploy(&self, pool: &PgPool) -> Result<DeployReport, MigrateError> {
        self.deploy_with_options(pool, &[]).await
    }

    /// Apply pending migrations after setting URL startup options (`app.execution_plane`, ...).
    pub async fn deploy_with_options(
        &self,
        pool: &PgPool,
        session_options: &[(String, String)],
    ) -> Result<DeployReport, MigrateError> {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| db_error("acquire a migration connection", error))?;
        let result = async {
            apply_session_options(&mut conn, session_options).await?;
            self.deploy_on(&mut conn).await
        }
        .await;
        // Closing (rather than returning) the connection releases the session advisory lock.
        let _ = conn.close().await;
        result
    }

    /// Record a migration as already applied in `_prisma_migrations` (`migrate resolve --applied`).
    pub async fn resolve_applied(
        &self,
        pool: &PgPool,
        migration_name: &str,
    ) -> Result<ResolveReport, MigrateError> {
        let migration = self
            .history
            .migrations
            .iter()
            .find(|item| item.name == migration_name)
            .ok_or_else(|| {
                MigrateError::Precondition(format!(
                    "MIGRATION_NOT_FOUND: {migration_name:?} does not exist in {}",
                    self.history.dir.display()
                ))
            })?;
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| db_error("acquire a migration connection", error))?;
        let result = async {
            self.acquire_lock(&mut conn).await?;
            let inner = async {
                self.ensure_persistence(&mut conn).await?;
                let rows = load_rows(&mut conn).await?;
                if rows.iter().any(|row| {
                    row.migration_name == migration.name
                        && row.rolled_back_at.is_none()
                        && row.finished_at.is_some()
                }) {
                    return Err(MigrateError::Precondition(format!(
                        "MIGRATION_ALREADY_APPLIED: {:?} already has a finished row in _prisma_migrations",
                        migration.name
                    )));
                }
                if let Some(failed) = rows.iter().rev().find(|row| {
                    row.migration_name == migration.name
                        && row.rolled_back_at.is_none()
                        && row.finished_at.is_none()
                }) {
                    let finished_at = Utc::now();
                    sqlx::query(
                        r#"UPDATE "_prisma_migrations"
                              SET "finished_at" = $1,
                                  "applied_steps_count" = 1,
                                  "checksum" = $2,
                                  "logs" = COALESCE("logs" || E'\n', '') || 'Marked applied via core-rs migrate resolve'
                            WHERE "id" = $3"#,
                    )
                    .bind(finished_at)
                    .bind(&migration.checksum)
                    .bind(&failed.id)
                    .execute(&mut *conn)
                    .await
                    .map_err(|error| db_error("mark migration applied", error))?;
                    return Ok(ResolveReport {
                        database: None,
                        action: "applied",
                        migration: migration.name.clone(),
                        row_id: failed.id.clone(),
                        checksum: migration.checksum.clone(),
                    });
                }
                let id = Uuid::new_v4().to_string();
                let now = Utc::now();
                sqlx::query(
                    r#"INSERT INTO "_prisma_migrations"
                           ("id", "checksum", "finished_at", "migration_name", "logs", "started_at", "applied_steps_count")
                       VALUES ($1, $2, $3, $4, $5, $6, 1)"#,
                )
                .bind(&id)
                .bind(&migration.checksum)
                .bind(now)
                .bind(&migration.name)
                .bind("Marked applied via core-rs migrate resolve")
                .bind(now)
                .execute(&mut *conn)
                .await
                .map_err(|error| db_error("insert resolved migration row", error))?;
                Ok(ResolveReport {
                    database: None,
                    action: "applied",
                    migration: migration.name.clone(),
                    row_id: id,
                    checksum: migration.checksum.clone(),
                })
            }
            .await;
            let _ = self.release_lock(&mut conn).await;
            inner
        }
        .await;
        let _ = conn.close().await;
        result
    }

    /// Mark a failed un-finished migration row as rolled back (`migrate resolve --rolled-back`).
    pub async fn resolve_rolled_back(
        &self,
        pool: &PgPool,
        migration_name: &str,
    ) -> Result<ResolveReport, MigrateError> {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| db_error("acquire a migration connection", error))?;
        let result = async {
            self.acquire_lock(&mut conn).await?;
            let inner = async {
                if !migrations_table_exists(&mut conn).await? {
                    return Err(MigrateError::Precondition(
                        "MIGRATIONS_TABLE_MISSING: _prisma_migrations does not exist yet"
                            .to_owned(),
                    ));
                }
                let rows = load_rows(&mut conn).await?;
                let failed = rows
                    .iter()
                    .rev()
                    .find(|row| {
                        row.migration_name == migration_name
                            && row.finished_at.is_none()
                            && row.rolled_back_at.is_none()
                    })
                    .ok_or_else(|| {
                        MigrateError::Precondition(format!(
                            "MIGRATION_NOT_FAILED: no failed un-rolled-back row for {migration_name:?} in _prisma_migrations"
                        ))
                    })?;
                let rolled_back_at = Utc::now();
                sqlx::query(
                    r#"UPDATE "_prisma_migrations"
                          SET "rolled_back_at" = $1,
                              "logs" = COALESCE("logs" || E'\n', '') || 'Marked rolled back via core-rs migrate resolve'
                        WHERE "id" = $2"#,
                )
                .bind(rolled_back_at)
                .bind(&failed.id)
                .execute(&mut *conn)
                .await
                .map_err(|error| db_error("mark migration rolled back", error))?;
                Ok(ResolveReport {
                    database: None,
                    action: "rolled-back",
                    migration: failed.migration_name.clone(),
                    row_id: failed.id.clone(),
                    checksum: failed.checksum.clone(),
                })
            }
            .await;
            let _ = self.release_lock(&mut conn).await;
            inner
        }
        .await;
        let _ = conn.close().await;
        result
    }

    /// Drop and recreate the current schema, then re-apply the full migration history.
    pub async fn reset_with_options(
        &self,
        pool: &PgPool,
        session_options: &[(String, String)],
    ) -> Result<ResetReport, MigrateError> {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| db_error("acquire a migration connection", error))?;
        let dropped_schema = async {
            self.acquire_lock(&mut conn).await?;
            let inner = async {
                let has_plane: Option<String> =
                    sqlx::query_scalar("SELECT to_regclass('system_execution_plane')::text")
                        .fetch_one(&mut *conn)
                        .await
                        .map_err(|error| db_error("inspect system_execution_plane", error))?;
                if has_plane.is_some() {
                    let plane: Option<String> = sqlx::query_scalar(
                        "SELECT plane::text FROM system_execution_plane LIMIT 1",
                    )
                    .fetch_optional(&mut *conn)
                    .await
                    .map_err(|error| db_error("read system_execution_plane", error))?;
                    if plane.as_deref() == Some("LIVE") {
                        return Err(MigrateError::Precondition(
                            "REFUSING_RESET_ON_LIVE_PLANE: system_execution_plane is LIVE"
                                .to_owned(),
                        ));
                    }
                }
                let schema: Option<String> = sqlx::query_scalar("SELECT current_schema()")
                    .fetch_one(&mut *conn)
                    .await
                    .map_err(|error| db_error("read the current schema", error))?;
                let schema = schema.ok_or_else(|| {
                    MigrateError::Precondition(
                        "DATABASE_SCHEMA_MISSING: current_schema() is null; set a valid search_path"
                            .to_owned(),
                    )
                })?;
                if !is_safe_pg_identifier(&schema) {
                    return Err(MigrateError::Precondition(format!(
                        "UNSAFE_SCHEMA_NAME: refusing to drop schema {schema:?}"
                    )));
                }
                let drop_sql = format!(r#"DROP SCHEMA IF EXISTS "{schema}" CASCADE"#);
                let create_sql = format!(r#"CREATE SCHEMA "{schema}""#);
                sqlx::raw_sql(AssertSqlSafe(drop_sql))
                    .execute(&mut *conn)
                    .await
                    .map_err(|error| db_error(&format!("drop schema {schema}"), error))?;
                sqlx::raw_sql(AssertSqlSafe(create_sql))
                    .execute(&mut *conn)
                    .await
                    .map_err(|error| db_error(&format!("create schema {schema}"), error))?;
                if schema == "public" {
                    let _ =
                        sqlx::raw_sql("COMMENT ON SCHEMA \"public\" IS 'standard public schema'")
                            .execute(&mut *conn)
                            .await;
                }
                Ok(schema)
            }
            .await;
            let _ = self.release_lock(&mut conn).await;
            inner
        }
        .await;
        let _ = conn.close().await;
        let dropped_schema = dropped_schema?;
        let deploy = self.deploy_with_options(pool, session_options).await?;
        Ok(ResetReport {
            database: None,
            dropped_schema,
            deploy,
        })
    }

    /// Apply pending migrations on an existing session.
    ///
    /// The caller owns the session and must close it if this returns an error, because the
    /// advisory lock is session-scoped.
    pub async fn deploy_on(&self, conn: &mut PgConnection) -> Result<DeployReport, MigrateError> {
        let started = Instant::now();
        self.acquire_lock(conn).await?;
        let result = self.deploy_locked(conn, started).await;
        if let Err(error) = self.release_lock(conn).await {
            tracing::warn!(
                error = %error,
                "migration advisory lock was not released; the session must be closed"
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
            .bind(PRISMA_MIGRATE_LOCK_KEY)
            .execute(&mut *conn)
            .await;
        // Restore the default before any DDL so a long index build is not aborted after 5 s.
        let reset = sqlx::query("RESET lock_timeout").execute(&mut *conn).await;
        if let Err(error) = reset {
            return Err(db_error("reset the migration lock timeout", error));
        }
        match locked {
            Ok(_) => Ok(()),
            Err(error) if is_lock_timeout(&error) => Err(MigrateError::LockTimeout),
            Err(error) => Err(db_error("acquire the migration advisory lock", error)),
        }
    }

    async fn release_lock(&self, conn: &mut PgConnection) -> Result<(), MigrateError> {
        let released: bool = sqlx::query_scalar("SELECT pg_advisory_unlock($1)")
            .bind(PRISMA_MIGRATE_LOCK_KEY)
            .fetch_one(&mut *conn)
            .await
            .map_err(|error| db_error("release the migration advisory lock", error))?;
        if !released {
            return Err(MigrateError::History(
                "the migration advisory lock was not held at release time".to_owned(),
            ));
        }
        Ok(())
    }

    async fn deploy_locked(
        &self,
        conn: &mut PgConnection,
        started: Instant,
    ) -> Result<DeployReport, MigrateError> {
        self.ensure_persistence(conn).await?;
        let rows = load_rows(conn).await?;
        let mut warnings = Vec::new();

        let mut applied_rows: BTreeMap<String, Vec<&MigrationRow>> = BTreeMap::new();
        let mut failed_rows: Vec<&MigrationRow> = Vec::new();
        let mut rolled_back: BTreeSet<String> = BTreeSet::new();
        for row in &rows {
            if row.rolled_back_at.is_some() {
                rolled_back.insert(row.migration_name.clone());
                continue;
            }
            if row.finished_at.is_none() {
                failed_rows.push(row);
            } else {
                applied_rows
                    .entry(row.migration_name.clone())
                    .or_default()
                    .push(row);
            }
        }
        if !failed_rows.is_empty() {
            failed_rows.sort_by(|left, right| left.migration_name.cmp(&right.migration_name));
            let names: Vec<String> = failed_rows
                .iter()
                .map(|row| {
                    let logs = row
                        .logs
                        .as_deref()
                        .unwrap_or("<no log recorded>")
                        .chars()
                        .take(1_000)
                        .collect::<String>();
                    format!(
                        "{} (started {}): {logs}",
                        row.migration_name, row.started_at
                    )
                })
                .collect();
            return Err(MigrateError::FailedMigration {
                detail: names.join("; "),
            });
        }

        let mut modified = Vec::new();
        for migration in &self.history.migrations {
            let Some(rows) = applied_rows.get(&migration.name) else {
                continue;
            };
            for row in rows {
                match checksum::matches(&migration.sql, &row.checksum) {
                    Some(ChecksumMatch::Exact) => {}
                    Some(kind) => {
                        warnings.push(format!(
                            "{} checksum matched in legacy form ({kind:?}); the row was not rewritten",
                            migration.name
                        ));
                    }
                    None => modified.push(format!(
                        "{} stored {} expected {}",
                        migration.name, row.checksum, migration.checksum
                    )),
                }
            }
        }
        if !modified.is_empty() {
            return Err(MigrateError::ChecksumMismatch {
                detail: modified.join("; "),
            });
        }

        let local_names: BTreeSet<&str> = self
            .history
            .migrations
            .iter()
            .map(|migration| migration.name.as_str())
            .collect();
        let missing: Vec<&str> = applied_rows
            .keys()
            .filter(|name| !local_names.contains(name.as_str()))
            .map(String::as_str)
            .collect();
        if !missing.is_empty() {
            warnings.push(format!(
                "the database has migrations missing from this release: {}",
                missing.join(", ")
            ));
        }
        for name in &rolled_back {
            if local_names.contains(name.as_str()) && !applied_rows.contains_key(name) {
                warnings.push(format!(
                    "{name} has a rolled-back row and will be applied again"
                ));
            }
        }

        let pending: Vec<&MigrationFile> = self
            .history
            .migrations
            .iter()
            .filter(|migration| !applied_rows.contains_key(&migration.name))
            .collect();
        let pending_before = pending.len();
        let already_applied = self.history.migrations.len().saturating_sub(pending_before);

        let mut applied = Vec::with_capacity(pending.len());
        for migration in pending {
            let migration_started = Instant::now();
            match migration.mode {
                MigrationMode::Transactional => {
                    apply_transactional(conn, migration).await?;
                }
                MigrationMode::NoTransaction => {
                    apply_no_transaction(conn, migration).await?;
                }
            }
            let duration_ms = elapsed_ms(migration_started);
            applied.push(AppliedMigration {
                name: migration.name.clone(),
                checksum: migration.checksum.clone(),
                mode: migration.mode,
                duration_ms,
            });
            tracing::info!(
                migration = %migration.name,
                mode = %migration.mode,
                duration_ms,
                "migration applied"
            );
        }

        let schema_version = read_schema_version(conn).await?;
        let required = pg_db::REQUIRED_SCHEMA_VERSION;
        let compatible = schema_version == Some(i64::from(required));
        if !compatible {
            warnings.push(format!(
                "schema_versions is {} but this release requires {}",
                schema_version.map_or_else(|| "missing".to_owned(), |value| value.to_string()),
                required
            ));
        }
        Ok(DeployReport {
            database: None,
            applied,
            already_applied,
            pending_before,
            duration_ms: elapsed_ms(started),
            schema_version,
            required_schema_version: required,
            schema_compatible: compatible,
            warnings,
            no_op: pending_before == 0,
        })
    }

    async fn ensure_persistence(&self, conn: &mut PgConnection) -> Result<(), MigrateError> {
        if migrations_table_exists(conn).await? {
            return Ok(());
        }
        let schema: Option<String> = sqlx::query_scalar("SELECT current_schema()")
            .fetch_one(&mut *conn)
            .await
            .map_err(|error| db_error("read the current schema", error))?;
        let schema = schema.ok_or_else(|| {
            MigrateError::Precondition(
                "DATABASE_SCHEMA_MISSING: current_schema() is null; set a valid search_path"
                    .to_owned(),
            )
        })?;
        let empty: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS (
                 SELECT 1
                   FROM pg_class c
                   JOIN pg_namespace n ON n.oid = c.relnamespace
                  WHERE n.nspname = current_schema()
                    AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
                    AND c.relname <> $1
             )",
        )
        .bind(MIGRATIONS_TABLE)
        .fetch_one(&mut *conn)
        .await
        .map_err(|error| db_error("inspect the target schema", error))?;
        if !empty {
            return Err(MigrateError::SchemaNotEmpty { schema });
        }
        sqlx::raw_sql(CREATE_MIGRATIONS_TABLE_SQL)
            .execute(&mut *conn)
            .await
            .map_err(|error| db_error("create _prisma_migrations", error))?;
        Ok(())
    }
}

async fn apply_transactional(
    conn: &mut PgConnection,
    migration: &MigrationFile,
) -> Result<(), MigrateError> {
    let mut tx = conn
        .begin()
        .await
        .map_err(|error| db_error("begin a migration transaction", error))?;
    let id = Uuid::new_v4().to_string();
    let started_at = Utc::now();
    let insert = sqlx::query(
        r#"INSERT INTO "_prisma_migrations"
               ("id", "checksum", "migration_name", "started_at")
           VALUES ($1, $2, $3, $4)"#,
    )
    .bind(&id)
    .bind(&migration.checksum)
    .bind(&migration.name)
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
    let finished_at = Utc::now();
    if let Err(error) = sqlx::query(
        r#"UPDATE "_prisma_migrations"
              SET "finished_at" = $1, "applied_steps_count" = 1
            WHERE "id" = $2"#,
    )
    .bind(finished_at)
    .bind(&id)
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
) -> Result<(), MigrateError> {
    let id = Uuid::new_v4().to_string();
    let started_at = Utc::now();
    // Prisma records the row before running the script; in autocommit mode that makes a failure
    // visible as a dirty row, which deploy refuses until it is resolved. Keep that contract for
    // no-transaction migrations because part of their DDL may already be committed.
    sqlx::query(
        r#"INSERT INTO "_prisma_migrations"
               ("id", "checksum", "migration_name", "started_at")
           VALUES ($1, $2, $3, $4)"#,
    )
    .bind(&id)
    .bind(&migration.checksum)
    .bind(&migration.name)
    .bind(started_at)
    .execute(&mut *conn)
    .await
    .map_err(|error| db_error(&format!("record migration {}", migration.name), error))?;

    let statements = sql::split(&migration.sql);
    for (index, statement) in statements.iter().enumerate() {
        if let Err(error) = sqlx::raw_sql(AssertSqlSafe(statement.sql.as_str()))
            .execute(&mut *conn)
            .await
        {
            let logs = format!(
                "statement {} (line {}): {}",
                index + 1,
                statement.line,
                error
            );
            let truncated: String = logs.chars().take(4_000).collect();
            let update =
                sqlx::query(r#"UPDATE "_prisma_migrations" SET "logs" = $1 WHERE "id" = $2"#)
                    .bind(&truncated)
                    .bind(&id)
                    .execute(&mut *conn)
                    .await;
            if let Err(update_error) = update {
                tracing::warn!(
                    error = %update_error,
                    migration = %migration.name,
                    "could not record the failed migration log"
                );
            }
            return Err(db_error(
                &format!("apply migration {}", migration.name),
                error,
            ));
        }
    }
    sqlx::query(
        r#"UPDATE "_prisma_migrations"
              SET "finished_at" = $1, "applied_steps_count" = 1
            WHERE "id" = $2"#,
    )
    .bind(Utc::now())
    .bind(&id)
    .execute(&mut *conn)
    .await
    .map_err(|error| db_error(&format!("finish migration {}", migration.name), error))?;
    Ok(())
}

/// Whether `_prisma_migrations` resolves through the session search_path.
pub async fn migrations_table_exists(conn: &mut PgConnection) -> Result<bool, MigrateError> {
    sqlx::query_scalar("SELECT to_regclass('_prisma_migrations') IS NOT NULL")
        .fetch_one(&mut *conn)
        .await
        .map_err(|error| db_error("inspect _prisma_migrations", error))
}

/// Read every row, oldest first (Prisma's listing order).
pub async fn load_rows(conn: &mut PgConnection) -> Result<Vec<MigrationRow>, MigrateError> {
    let rows = sqlx::query(
        r#"SELECT "id", "checksum", "finished_at", "migration_name", "logs",
                  "rolled_back_at", "started_at", "applied_steps_count"
             FROM "_prisma_migrations"
            ORDER BY "started_at" ASC, "migration_name" ASC"#,
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| db_error("read _prisma_migrations", error))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(MigrationRow {
            id: row
                .try_get("id")
                .map_err(|error| db_error("decode _prisma_migrations.id", error))?,
            checksum: row
                .try_get("checksum")
                .map_err(|error| db_error("decode _prisma_migrations.checksum", error))?,
            finished_at: row
                .try_get("finished_at")
                .map_err(|error| db_error("decode _prisma_migrations.finished_at", error))?,
            migration_name: row
                .try_get("migration_name")
                .map_err(|error| db_error("decode _prisma_migrations.migration_name", error))?,
            logs: row
                .try_get("logs")
                .map_err(|error| db_error("decode _prisma_migrations.logs", error))?,
            rolled_back_at: row
                .try_get("rolled_back_at")
                .map_err(|error| db_error("decode _prisma_migrations.rolled_back_at", error))?,
            started_at: row
                .try_get("started_at")
                .map_err(|error| db_error("decode _prisma_migrations.started_at", error))?,
            applied_steps_count: row.try_get("applied_steps_count").map_err(|error| {
                db_error("decode _prisma_migrations.applied_steps_count", error)
            })?,
        });
    }
    Ok(out)
}

/// Apply `options=-c key=value` settings from a database URL to this session.
///
/// `pg-db`'s pool normalisation pins `timezone=UTC` but does not forward other URL startup options.
/// The sandbox owner URL carries `app.execution_plane=SANDBOX`, which the v38 migration reads to
/// seed `system_execution_plane`; losing it would mark the sandbox database LIVE. Values are bound,
/// names are validated, and failures are reported without the value.
pub(crate) async fn apply_session_options(
    conn: &mut PgConnection,
    options: &[(String, String)],
) -> Result<(), MigrateError> {
    for (key, value) in options {
        if !is_valid_guc_name(key) {
            return Err(MigrateError::Precondition(format!(
                "DATABASE_URL_OPTION_INVALID: {key:?} is not a valid PostgreSQL setting name"
            )));
        }
        sqlx::query("SELECT set_config($1, $2, false)")
            .bind(key)
            .bind(value)
            .execute(&mut *conn)
            .await
            .map_err(|error| {
                // The error text never includes the bound value; the key is safe.
                db_error(&format!("apply database URL option {key}"), error)
            })?;
    }
    Ok(())
}

fn is_safe_pg_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

fn is_valid_guc_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.')
}

fn is_lock_timeout(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::Database(database) => database.code().as_deref() == Some("55P03"),
        _ => false,
    }
}

pub(crate) fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Parse the `options` query parameter of a PostgreSQL URL into `(key, value)` pairs.
///
/// Accepted forms: `-c key=value`, `-ckey=value`, `--key=value`; values may contain spaces because
/// libpq treats the remainder of the option as the value until the next option.
#[must_use]
pub(crate) fn parse_url_options(url: &str) -> Vec<(String, String)> {
    let Ok(parsed) = url::Url::parse(url) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (key, value) in parsed.query_pairs() {
        if key.as_ref() != "options" {
            continue;
        }
        let text = value.into_owned();
        let tokens: Vec<&str> = text.split_whitespace().collect();
        let mut index = 0_usize;
        while index < tokens.len() {
            let token = tokens[index];
            if token == "-c" || token == "--config" {
                if let Some(pair) = tokens.get(index + 1) {
                    push_option(&mut out, pair);
                }
                index += 2;
                continue;
            }
            if let Some(pair) = token.strip_prefix("-c") {
                if !pair.is_empty() {
                    push_option(&mut out, pair);
                    index += 1;
                    continue;
                }
            }
            if let Some(pair) = token.strip_prefix("--") {
                if pair.contains('=') {
                    push_option(&mut out, pair);
                    index += 1;
                    continue;
                }
            }
            index += 1;
        }
    }
    out
}

fn push_option(out: &mut Vec<(String, String)>, pair: &str) {
    if let Some((key, value)) = pair.split_once('=') {
        if !key.is_empty() {
            out.push((key.to_owned(), value.to_owned()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prisma_schema_is_exactly_the_documented_one() {
        for column in [
            "\"id\"",
            "\"checksum\"",
            "\"finished_at\"",
            "\"migration_name\"",
            "\"logs\"",
            "\"rolled_back_at\"",
            "\"started_at\"",
            "\"applied_steps_count\"",
        ] {
            assert!(
                CREATE_MIGRATIONS_TABLE_SQL.contains(column),
                "missing {column}"
            );
        }
        assert!(CREATE_MIGRATIONS_TABLE_SQL.contains("VARCHAR(36)"));
        assert!(CREATE_MIGRATIONS_TABLE_SQL.contains("INTEGER NOT NULL DEFAULT 0"));
    }

    #[test]
    fn url_options_are_parsed_like_startup_options() {
        assert_eq!(
            parse_url_options("postgresql://u@h/db?options=-c%20app.execution_plane%3DSANDBOX"),
            vec![("app.execution_plane".to_owned(), "SANDBOX".to_owned())]
        );
        assert_eq!(
            parse_url_options("postgresql://u@h/db?options=-capp.allow_fake_rails%3Don"),
            vec![("app.allow_fake_rails".to_owned(), "on".to_owned())]
        );
        assert_eq!(
            parse_url_options("postgresql://u@h/db?options=--search_path%3Dpublic"),
            vec![("search_path".to_owned(), "public".to_owned())]
        );
        assert!(parse_url_options("postgresql://u@h/db?sslmode=no-verify").is_empty());
        assert!(parse_url_options("not a url").is_empty());
    }

    #[test]
    fn guc_names_reject_sql_injection() {
        assert!(is_valid_guc_name("app.execution_plane"));
        assert!(is_valid_guc_name("search_path"));
        assert!(!is_valid_guc_name("app.plane; DROP TABLE x"));
        assert!(!is_valid_guc_name(""));
        assert!(!is_valid_guc_name("1bad"));
    }
}
