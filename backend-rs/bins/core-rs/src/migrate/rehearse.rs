//! `core-rs migrate rehearse`: apply the whole history to a throwaway target.
//!
//! Two targets:
//!
//! * **database** (default) creates a temporary database from the same server, applies every
//!   migration, reports, and drops it. This is the faithful rehearsal: `CREATE DATABASE` and
//!   database-level settings do not touch the real database.
//! * **schema** creates a temporary schema and sets `search_path` to it. It is faster and works on
//!   a managed server without `CREATEDB`, but a migration that changes database/role state cannot
//!   be undone by dropping a schema. The history is scanned first and the command refuses unless
//!   `--allow-database-side-effects` is passed. Extensions must already be installed so dropping
//!   the schema does not drop them.
//!
//! Neither target touches a backup repository, Redis or object storage.

#![forbid(unsafe_code)]

use std::time::Instant;

use serde::Serialize;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use crate::migrate::deploy::{apply_session_options, parse_url_options};
use crate::migrate::history::MigrationHistory;
use crate::migrate::{db_error, MigrateError, Migrator};
use pg_db::{ApplicationName, PoolKind, PoolSpec, PoolTuning};

/// Where the rehearsal runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum RehearseTarget {
    /// A temporary database on the same PostgreSQL server.
    Database,
    /// A temporary schema in the target database.
    Schema,
}

impl RehearseTarget {
    /// CLI/JSON spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Database => "database",
            Self::Schema => "schema",
        }
    }
}

/// Rehearsal options.
#[derive(Debug, Clone)]
pub struct RehearseOptions {
    /// Database (default) or schema.
    pub target: RehearseTarget,
    /// Leave the scratch target in place.
    pub keep: bool,
    /// Explicit scratch name; generated when `None`.
    pub name: Option<String>,
    /// Permit database/role-level statements in schema mode.
    pub allow_database_side_effects: bool,
}

impl Default for RehearseOptions {
    fn default() -> Self {
        Self {
            target: RehearseTarget::Database,
            keep: false,
            name: None,
            allow_database_side_effects: false,
        }
    }
}

/// Rehearsal result.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RehearseReport {
    /// `database` or `schema`.
    pub target: &'static str,
    /// Redacted endpoint.
    pub database: String,
    /// Scratch database or schema name.
    pub scratch: String,
    /// Whether the scratch target was left in place.
    pub kept: bool,
    /// Overall duration.
    pub duration_ms: u64,
    /// The deploy report for the scratch target.
    pub deploy: crate::migrate::deploy::DeployReport,
}

impl RehearseReport {
    /// Human-readable summary.
    #[must_use]
    pub fn human(&self) -> String {
        let state = if self.kept { "kept" } else { "dropped" };
        let outcome = if self.deploy.no_op {
            "history already fully applied".to_owned()
        } else {
            format!("{} migrations applied", self.deploy.applied.len())
        };
        format!(
            "Rehearsal ({}): {outcome} in {} ms; schema version {} (required {}); target {state}\n",
            self.target,
            self.duration_ms,
            self.deploy
                .schema_version
                .map_or_else(|| "missing".to_owned(), |value| value.to_string()),
            self.deploy.required_schema_version,
        )
    }
}

/// Rehearse the whole history against `database_url`.
pub async fn run(
    database_url: &str,
    history: &MigrationHistory,
    options: &RehearseOptions,
) -> Result<RehearseReport, MigrateError> {
    let parsed = pg_db::parse_database_url(database_url, ApplicationName::Custom)
        .map_err(|error| MigrateError::Precondition(format!("DATABASE_URL_INVALID: {error}")))?;
    let database_label = parsed.redacted();
    let started = Instant::now();
    let scratch = match options.name.clone() {
        Some(name) => {
            validate_scratch_name(&name)?;
            name
        }
        None => generate_scratch_name(),
    };
    let migrator = Migrator::new(history.clone());
    let mut report = match options.target {
        RehearseTarget::Database => {
            rehearse_database(
                database_url,
                &scratch,
                &migrator,
                options,
                database_label,
                started,
            )
            .await?
        }
        RehearseTarget::Schema => {
            rehearse_schema(
                database_url,
                &scratch,
                &migrator,
                options,
                database_label,
                started,
            )
            .await?
        }
    };
    report.duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(report)
}

async fn rehearse_database(
    database_url: &str,
    scratch: &str,
    migrator: &Migrator,
    options: &RehearseOptions,
    database_label: String,
    started: Instant,
) -> Result<RehearseReport, MigrateError> {
    // `CREATE DATABASE` can run from any database, so use the configured one instead of assuming a
    // `postgres` maintenance database exists.
    let maintenance = connect_single(database_url).await?;
    // audited: static fragments only; the only interpolation is a validated identifier.
    let created = sqlx::query(AssertSqlSafe(format!(
        "CREATE DATABASE {}",
        quote_ident(scratch)
    )))
    .execute(&maintenance)
    .await;
    if let Err(error) = created {
        let _ = maintenance.close().await;
        if is_insufficient_privilege(&error) {
            return Err(MigrateError::Precondition(
                "REHEARSE_CREATEDB_REQUIRED: the migration role cannot create a scratch database; use `--target schema` or grant CREATEDB"
                    .to_owned(),
            ));
        }
        return Err(db_error("create the rehearsal database", error));
    }

    let scratch_url = with_database(database_url, scratch)?;
    let session_options = parse_url_options(&scratch_url);
    let deployed = async {
        let pool = connect_single(&scratch_url).await?;
        let result = migrator.deploy_with_options(&pool, &session_options).await;
        let _ = pool.close().await;
        result
    }
    .await;

    let dropped = if options.keep {
        Ok(())
    } else {
        drop_database(&maintenance, scratch).await
    };
    let _ = maintenance.close().await;

    match (deployed, dropped) {
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
        (Ok(deploy), Ok(())) => Ok(RehearseReport {
            target: options.target.as_str(),
            database: database_label,
            scratch: scratch.to_owned(),
            kept: options.keep,
            duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            deploy,
        }),
    }
}

async fn rehearse_schema(
    database_url: &str,
    scratch: &str,
    migrator: &Migrator,
    options: &RehearseOptions,
    database_label: String,
    started: Instant,
) -> Result<RehearseReport, MigrateError> {
    let side_effects = database_side_effects(migrator.history());
    if !side_effects.is_empty() && !options.allow_database_side_effects {
        return Err(MigrateError::Precondition(format!(
            "REHEARSE_SCHEMA_UNSAFE: the history changes database/role state or pins a search_path ({}); use the default database target or pass --allow-database-side-effects",
            side_effects.join(", ")
        )));
    }

    let pool = connect_single(database_url).await?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| db_error("acquire a rehearsal connection", error))?;

    if history_creates_extensions(migrator.history()) {
        let installed: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_extension WHERE extname IN ('pg_trgm', 'btree_gin')",
        )
        .fetch_one(&mut *conn)
        .await
        .map_err(|error| db_error("inspect installed extensions", error))?;
        if installed < 2 {
            drop(conn);
            let _ = pool.close().await;
            return Err(MigrateError::Precondition(
                "REHEARSE_EXTENSION_MISSING: pg_trgm and btree_gin must already be installed in the target database before a schema rehearsal (dropping the schema must not drop them)"
                    .to_owned(),
            ));
        }
    }

    let session_options = parse_url_options(database_url);
    apply_session_options(&mut conn, &session_options).await?;
    // audited: static fragments only; the only interpolation is a validated identifier.
    sqlx::query(AssertSqlSafe(format!(
        "CREATE SCHEMA {}",
        quote_ident(scratch)
    )))
    .execute(&mut *conn)
    .await
    .map_err(|error| db_error("create the rehearsal schema", error))?;
    // Keep `public` second so extension objects/opclasses resolve, but create everything in the
    // scratch schema. `set_config` avoids interpolating the value into SQL.
    let search_path = format!("{}, public", quote_ident(scratch));
    let configured = sqlx::query("SELECT set_config('search_path', $1, false)")
        .bind(&search_path)
        .execute(&mut *conn)
        .await;
    if let Err(error) = configured {
        // audited: static fragments only; the only interpolation is a validated identifier.
        let _ = sqlx::query(AssertSqlSafe(format!(
            "DROP SCHEMA {} CASCADE",
            quote_ident(scratch)
        )))
        .execute(&mut *conn)
        .await;
        drop(conn);
        let _ = pool.close().await;
        return Err(db_error("set the rehearsal search_path", error));
    }

    let deployed = migrator.deploy_on(&mut conn).await;
    let dropped = if options.keep {
        Ok(())
    } else {
        // Leave the scratch schema before dropping it so the session is not inside the object it
        // removes.
        let _ = sqlx::query("SELECT set_config('search_path', 'public', false)")
            .execute(&mut *conn)
            .await;
        // audited: static fragments only; the only interpolation is a validated identifier.
        sqlx::query(AssertSqlSafe(format!(
            "DROP SCHEMA {} CASCADE",
            quote_ident(scratch)
        )))
        .execute(&mut *conn)
        .await
        .map_err(|error| db_error("drop the rehearsal schema", error))
        .map(|_| ())
    };
    drop(conn);
    let _ = pool.close().await;

    let deploy = deployed?;
    dropped?;
    Ok(RehearseReport {
        target: options.target.as_str(),
        database: database_label,
        scratch: scratch.to_owned(),
        kept: options.keep,
        duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        deploy,
    })
}

async fn connect_single(url: &str) -> Result<PgPool, MigrateError> {
    let spec = PoolSpec {
        kind: PoolKind::Main,
        url: url.to_owned(),
        tuning: PoolTuning {
            max_connections: 1,
            ..PoolTuning::default()
        },
    };
    pg_db::connect_pool(&spec)
        .await
        .map_err(|error| MigrateError::Database {
            context: "connect for rehearsal".to_owned(),
            detail: error.to_string(),
        })
}

async fn drop_database(maintenance: &PgPool, name: &str) -> Result<(), MigrateError> {
    // `WITH (FORCE)` terminates any session left by a failed migration; PostgreSQL 13+.
    // audited: static fragments only; the only interpolation is a validated identifier.
    sqlx::query(AssertSqlSafe(format!(
        "DROP DATABASE IF EXISTS {} WITH (FORCE)",
        quote_ident(name)
    )))
    .execute(maintenance)
    .await
    .map_err(|error| {
        MigrateError::Precondition(format!(
            "REHEARSE_CLEANUP_FAILED: drop the scratch database {name} manually: {error}"
        ))
    })?;
    Ok(())
}

fn with_database(url: &str, database: &str) -> Result<String, MigrateError> {
    let mut parsed = url::Url::parse(url)
        .map_err(|_| MigrateError::Precondition("DATABASE_URL_INVALID: not a URL".to_owned()))?;
    parsed.set_path(&format!("/{database}"));
    Ok(parsed.to_string())
}

fn generate_scratch_name() -> String {
    let stamp = chrono::Utc::now().format("%Y%m%d%H%M%S");
    let random: String = Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .take(8)
        .collect();
    format!("pgw_rehearse_{stamp}_{random}")
}

fn validate_scratch_name(name: &str) -> Result<(), MigrateError> {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(MigrateError::Usage("--name must not be empty".to_owned()));
    };
    if !first.is_ascii_lowercase() {
        return Err(MigrateError::Usage(
            "--name must start with a lowercase ASCII letter".to_owned(),
        ));
    }
    if name.len() > 48 {
        return Err(MigrateError::Usage(
            "--name must be at most 48 characters".to_owned(),
        ));
    }
    if !chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_') {
        return Err(MigrateError::Usage(
            "--name may contain only lowercase ASCII letters, digits and underscores".to_owned(),
        ));
    }
    Ok(())
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn is_insufficient_privilege(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::Database(database) => database.code().as_deref() == Some("42501"),
        _ => false,
    }
}

/// Migration files that change state outside a schema.
fn database_side_effects(history: &MigrationHistory) -> Vec<String> {
    let needles = [
        "alter database",
        "alter role",
        "create role",
        "drop role",
        "create database",
        "drop database",
        // Functions pinned to `SET search_path = public` escape a scratch schema (for example the
        // journal partition helper is called during the migration), so a schema rehearsal is not
        // isolated for this history.
        "set search_path",
    ];
    history
        .migrations
        .iter()
        .filter(|migration| {
            let lower = migration.sql.to_ascii_lowercase();
            needles.iter().any(|needle| lower.contains(needle))
        })
        .map(|migration| migration.name.clone())
        .collect()
}

fn history_creates_extensions(history: &MigrationHistory) -> bool {
    history.migrations.iter().any(|migration| {
        migration
            .sql
            .to_ascii_lowercase()
            .contains("create extension")
    })
}

/// Read the rehearsal schema version from the scratch database (used by tests).
pub async fn scratch_schema_version(pool: &PgPool) -> Result<Option<i64>, MigrateError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| db_error("acquire a rehearsal connection", error))?;
    crate::migrate::schema::read_schema_version(&mut conn).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrate::history::MigrationFile;
    use std::path::PathBuf;

    fn history_with(script: &str) -> MigrationHistory {
        MigrationHistory {
            dir: PathBuf::from("."),
            migrations: vec![MigrationFile {
                name: "20260101000000_test".to_owned(),
                dir: PathBuf::from("."),
                sql: script.to_owned(),
                checksum: String::new(),
                mode: crate::migrate::history::MigrationMode::Transactional,
                bytes: script.len(),
            }],
            lockfile: None,
        }
    }

    #[test]
    fn scratch_names_are_safe() {
        assert!(validate_scratch_name("pgw_rehearse_20260101000000_abcdef12").is_ok());
        assert!(validate_scratch_name("Bad").is_err());
        assert!(validate_scratch_name("x; DROP DATABASE y").is_err());
        assert!(validate_scratch_name("a-b").is_err());
        assert_eq!(quote_ident("a\"b"), "\"a\"\"b\"");
    }

    #[test]
    fn database_level_statements_are_detected_even_inside_do_blocks() {
        let history = history_with(
            "DO $$ BEGIN EXECUTE format('ALTER DATABASE %I SET app.plane_fence_strict = %L', current_database(), 'true'); END $$;",
        );
        assert_eq!(database_side_effects(&history), vec!["20260101000000_test"]);
        assert!(database_side_effects(&history_with(
            "SET lock_timeout = '5s'; ALTER TABLE t ADD COLUMN a int;"
        ))
        .is_empty());
    }

    #[test]
    fn the_imported_history_needs_both_targets_documented() {
        let history = MigrationHistory::load_default().expect("history");
        let effects = database_side_effects(&history);
        assert!(
            effects
                .iter()
                .any(|name| name == "20261113120000_v38_sandbox_execution_plane"),
            "v38 changes a database setting"
        );
        assert!(history_creates_extensions(&history));
    }

    #[test]
    fn url_rewriting_keeps_query_parameters() {
        let rewritten = with_database(
            "postgresql://u:p@127.0.0.1:5432/app?sslmode=no-verify&options=-c%20app.execution_plane%3DSANDBOX",
            "pgw_rehearse_x",
        )
        .expect("url");
        assert!(rewritten.contains("/pgw_rehearse_x?"));
        assert!(rewritten.contains("sslmode=no-verify"));
        assert!(rewritten.contains("app.execution_plane"));
    }
}
