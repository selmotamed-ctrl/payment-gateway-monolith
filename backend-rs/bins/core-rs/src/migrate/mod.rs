//! Prisma-compatible migrator and schema checks (P10-T01).
//!
//! The TypeScript implementation owns the schema through `prisma migrate deploy`. This module makes
//! the Rust core a drop-in replacement while both run:
//!
//! | Command | Behaviour |
//! | :--- | :--- |
//! | `core-rs migrate deploy` | applies pending migrations, writes Prisma-compatible `_prisma_migrations` rows |
//! | `core-rs migrate status [--json]` | applied / pending / failed / modified / missing classification and `schema_versions` |
//! | `core-rs migrate rehearse` | whole history against a temporary database or schema |
//! | `core-rs migrate lint` | online-migration rules with the imported history baselined |
//! | `core-rs migrate new <name>` | scaffolds a Prisma-shaped migration directory |
//! | `core-rs schema version` | `schema_versions.version` vs the compiled `REQUIRED_SCHEMA_VERSION` |
//! | `core-rs schema check-sql-objects` | reviewed SQL-only object fingerprints (GAP-076) |
//! | `core-rs schema codegen [--check]` | read-only catalog introspection into `db/schema/introspected.rs`, or a diff against the Prisma metadata (P10-T01) |
//!
//! The history in `backend-rs/db/migrations` is a byte-for-byte copy of
//! `core-back/prisma/migrations`; see `backend-rs/db/README.md`.

#![forbid(unsafe_code)]

pub mod auditlog;
pub mod checksum;
pub mod deploy;
pub mod history;
pub mod lint;
pub mod rehearse;
pub mod schema;
pub mod schema_check;
pub mod schema_codegen;
pub mod sql;
pub mod status;

use std::path::{Path, PathBuf};

use clap::{Args, Subcommand};
use pg_config::Env;
use sqlx::PgPool;

use pg_db::{ApplicationName, PoolKind, PoolSpec, PoolTuning};

pub use deploy::{DeployReport, MigrationRow, Migrator, ResetReport, ResolveReport};
pub use history::{MigrationHistory, MigrationMode, MIGRATIONS_DIR_ENV};
pub use lint::{LintBaseline, LintFinding, LintReport};
pub use rehearse::{RehearseOptions, RehearseReport, RehearseTarget};
pub use schema::SchemaVersionReport;
pub use status::{ModifiedMigration, PendingMigration, StatusReport};

pub use auditlog::{
    ProvisioningApplied, ProvisioningArgs, ProvisioningCommand, ProvisioningDatabase,
    ProvisioningDeployArgs, ProvisioningDeployReport, ProvisioningMigrator, ProvisioningStatusArgs,
    ProvisioningStatusReport,
};

/// Errors from the migrator. `Display` never contains a database URL or password; call
/// [`MigrateError::redact`] with the connection URL before printing an error produced by
/// [`run_url`].
#[derive(Debug, thiserror::Error)]
pub enum MigrateError {
    /// The imported history is missing, unreadable or malformed.
    #[error("migration history: {0}")]
    History(String),
    /// PostgreSQL or sqlx failure with a safe context string.
    #[error("database error ({context}): {detail}")]
    Database {
        /// What was being attempted.
        context: String,
        /// Driver/server text (URL-redacted by the CLI).
        detail: String,
    },
    /// A stored checksum does not match the local script.
    #[error("MIGRATION_CHECKSUM_MISMATCH: {detail}")]
    ChecksumMismatch {
        /// Migration names and checksums.
        detail: String,
    },
    /// A migration started but never finished and was not rolled back.
    #[error("MIGRATION_FAILED: {detail}")]
    FailedMigration {
        /// Names, timestamps and recorded logs.
        detail: String,
    },
    /// `_prisma_migrations` is absent but the target schema already has objects.
    #[error(
        "DATABASE_SCHEMA_NOT_EMPTY: schema {schema} has objects but no _prisma_migrations table"
    )]
    SchemaNotEmpty {
        /// Target schema.
        schema: String,
    },
    /// `pg_advisory_lock(72707369)` did not complete within the 5 s lock timeout.
    #[error("MIGRATION_LOCK_TIMEOUT: another migration holds pg_advisory_lock(72707369)")]
    LockTimeout,
    /// `status --check` found pending, failed, modified or missing migrations.
    #[error("DATABASE_NOT_UP_TO_DATE")]
    NotUpToDate,
    /// Non-baseline lint findings.
    #[error("MIGRATION_LINT_FAILED: {failures} finding(s) outside the baseline")]
    LintFailed {
        /// Number of failing findings.
        failures: usize,
    },
    /// The SQL-only object guard found a missing, drifted or unfingerprinted object.
    #[error("SQL_OBJECT_CHECK_FAILED: {detail}")]
    CheckFailed {
        /// Human-readable summary.
        detail: String,
    },
    /// `schema codegen --check` found differences from the committed Prisma metadata.
    #[error("SCHEMA_CODEGEN_MISMATCH: {detail}")]
    CodegenMismatch {
        /// Counts per finding kind.
        detail: String,
    },
    /// A required precondition is not met (exit code 3).
    #[error("PRECONDITION_FAILED: {0}")]
    Precondition(String),
    /// Invalid CLI usage (exit code 2).
    #[error("USAGE: {0}")]
    Usage(String),
}

impl MigrateError {
    /// The plan's CLI exit codes: 2 usage, 3 precondition, 1 everything else.
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Usage(_) => 2,
            Self::Precondition(_) => 3,
            Self::History(_)
            | Self::Database { .. }
            | Self::ChecksumMismatch { .. }
            | Self::FailedMigration { .. }
            | Self::SchemaNotEmpty { .. }
            | Self::LockTimeout
            | Self::NotUpToDate
            | Self::LintFailed { .. }
            | Self::CheckFailed { .. }
            | Self::CodegenMismatch { .. } => 1,
        }
    }

    /// Remove the connection URL and its password from every string in this error.
    #[must_use]
    pub fn redact(self, database_url: &str) -> Self {
        let password = url::Url::parse(database_url)
            .ok()
            .and_then(|url| url.password().map(str::to_owned));
        let clean = |text: String| redact_text(&text, database_url, password.as_deref());
        match self {
            Self::History(text) => Self::History(clean(text)),
            Self::Database { context, detail } => Self::Database {
                context: clean(context),
                detail: clean(detail),
            },
            Self::ChecksumMismatch { detail } => Self::ChecksumMismatch {
                detail: clean(detail),
            },
            Self::FailedMigration { detail } => Self::FailedMigration {
                detail: clean(detail),
            },
            Self::SchemaNotEmpty { schema } => Self::SchemaNotEmpty {
                schema: clean(schema),
            },
            Self::CheckFailed { detail } => Self::CheckFailed {
                detail: clean(detail),
            },
            Self::CodegenMismatch { detail } => Self::CodegenMismatch {
                detail: clean(detail),
            },
            Self::Precondition(text) => Self::Precondition(clean(text)),
            Self::Usage(text) => Self::Usage(clean(text)),
            other => other,
        }
    }
}

fn redact_text(text: &str, database_url: &str, password: Option<&str>) -> String {
    let mut out = if database_url.is_empty() {
        text.to_owned()
    } else {
        text.replace(database_url, "[REDACTED]")
    };
    if let Some(password) = password {
        if !password.is_empty() {
            out = out.replace(password, "[REDACTED]");
            // A reconstructed URL in a driver error may percent-encode the password.
            let encoded: String =
                url::form_urlencoded::byte_serialize(password.as_bytes()).collect();
            if encoded != password {
                out = out.replace(encoded.as_str(), "[REDACTED]");
            }
        }
    }
    out
}

pub(crate) fn db_error(context: &str, error: sqlx::Error) -> MigrateError {
    MigrateError::Database {
        context: context.to_owned(),
        detail: error.to_string(),
    }
}

/// `core-rs migrate …`.
#[derive(Debug, Subcommand)]
pub enum MigrateCommand {
    /// Apply pending migrations (`prisma migrate deploy`).
    Deploy(DeployArgs),
    /// Show applied/pending/failed migrations and the schema version.
    Status(StatusArgs),
    /// Apply the whole history to a throwaway database or schema.
    Rehearse(RehearseArgs),
    /// Reject unsafe DDL in new migrations (the imported history is baselined).
    Lint(LintArgs),
    /// Scaffold a new Prisma-shaped migration directory.
    New(NewArgs),
    /// Mark a failed migration row as rolled back or record one as applied (`prisma migrate resolve`).
    Resolve(ResolveArgs),
    /// Drop and recreate the current schema, then re-apply the full migration history (non-LIVE only).
    Reset(ResetArgs),
    /// Audit-database migrations (`db/audit/migrations`).
    Audit(auditlog::ProvisioningArgs),
    /// Log-database migrations (`db/log/migrations`).
    Log(auditlog::ProvisioningArgs),
    /// Converge the owner-maintained system_execution_plane policy row (external/owner DSN).
    PlanePolicy(PlanePolicyArgs),
}

/// `migrate plane-policy`: writer-side convergence of `system_execution_plane` using the owner
/// connection, so operator-managed external PostgreSQL deployments converge exactly like managed
/// clusters (finding POL-05).
#[derive(Debug, Args)]
pub struct PlanePolicyArgs {
    /// Execution plane (`LIVE` or `SANDBOX`).
    #[arg(long)]
    pub plane: String,
    /// Allow the scoped Fake Rails emulator on the LIVE plane (attested testing server only).
    #[arg(long)]
    pub allow_fake_rails: bool,
    /// Allow official sandbox provider APIs on the LIVE plane (attested testing server only).
    #[arg(long)]
    pub allow_official_sandbox_on_live: bool,
}

/// `migrate deploy`.
#[derive(Debug, Args)]
pub struct DeployArgs {
    /// Migration history directory (default: `db/migrations` or `PG_MIGRATIONS_DIR`).
    #[arg(long)]
    pub dir: Option<PathBuf>,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
}

/// `migrate status`.
#[derive(Debug, Args)]
pub struct StatusArgs {
    /// Migration history directory (default: `db/migrations` or `PG_MIGRATIONS_DIR`).
    #[arg(long)]
    pub dir: Option<PathBuf>,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
    /// Exit 1 when the database is not up to date.
    #[arg(long)]
    pub check: bool,
}

/// `migrate rehearse`.
#[derive(Debug, Args)]
pub struct RehearseArgs {
    /// Scratch target: a temporary database (faithful) or schema (no CREATEDB needed).
    #[arg(long, value_enum, default_value = "database")]
    pub target: RehearseTarget,
    /// Leave the scratch database/schema in place.
    #[arg(long)]
    pub keep: bool,
    /// Explicit scratch name (default: generated `pgw_rehearse_...`).
    #[arg(long)]
    pub name: Option<String>,
    /// Permit database/role-level statements in schema mode.
    #[arg(long = "allow-database-side-effects")]
    pub allow_database_side_effects: bool,
    /// Migration history directory.
    #[arg(long)]
    pub dir: Option<PathBuf>,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
}

/// Which shipped history `migrate lint` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum HistoryKind {
    /// `db/migrations` (Prisma, `_prisma_migrations`).
    Core,
    /// `db/audit/migrations` (`schema_migrations`).
    Audit,
    /// `db/log/migrations` (`schema_migrations`).
    Log,
}

/// `migrate lint`.
#[derive(Debug, Args)]
pub struct LintArgs {
    /// Migration history directory (overrides --history).
    #[arg(long)]
    pub dir: Option<PathBuf>,
    /// Shipped history: core (default), audit or log.
    #[arg(long, value_enum)]
    pub history: Option<HistoryKind>,
    /// Baseline file (default: `lint-baseline.json` next to the history directory).
    #[arg(long)]
    pub baseline: Option<PathBuf>,
    /// Include allowed baseline findings in the human output.
    #[arg(long = "show-all")]
    pub show_all: bool,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
}

/// `migrate new`.
#[derive(Debug, Args)]
pub struct NewArgs {
    /// Migration name (`add_wallet_index`) or a full `<timestamp>_<name>`.
    pub name: String,
    /// Migration history directory.
    #[arg(long)]
    pub dir: Option<PathBuf>,
}

/// `migrate resolve`.
#[derive(Debug, Args)]
pub struct ResolveArgs {
    /// Record this migration as already applied cleanly.
    #[arg(
        long,
        conflicts_with = "rolled_back",
        required_unless_present = "rolled_back"
    )]
    pub applied: Option<String>,
    /// Mark a failed row for this migration as rolled back.
    #[arg(
        long = "rolled-back",
        conflicts_with = "applied",
        required_unless_present = "applied"
    )]
    pub rolled_back: Option<String>,
    /// Migration history directory (used by `--applied` to read checksums).
    #[arg(long)]
    pub dir: Option<PathBuf>,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
}

/// `migrate reset`.
#[derive(Debug, Args)]
pub struct ResetArgs {
    /// Acknowledge dropping and recreating the target schema (refused on LIVE plane).
    #[arg(long)]
    pub force: bool,
    /// Migration history directory (default: `db/migrations` or `PG_MIGRATIONS_DIR`).
    #[arg(long)]
    pub dir: Option<PathBuf>,
    /// Print the report as JSON.
    #[arg(long)]
    pub json: bool,
}

/// `core-rs schema …`.
#[derive(Debug, Subcommand)]
pub enum SchemaCommand {
    /// Compare `schema_versions` with this release's required version.
    Version(VersionArgs),
    /// Fingerprint the reviewed SQL-only objects (GAP-076).
    #[command(name = "check-sql-objects")]
    CheckSqlObjects(CheckSqlObjectsArgs),
    /// Introspect the live catalog, or compare it with the committed metadata / emit pg-types.
    Codegen(CodegenArgs),
    /// Dump or verify a canonical PostgreSQL DDL snapshot (`db/schema-snapshot.sql`).
    Snapshot(SnapshotArgs),
    /// List naive `timestamp without time zone` columns in `public` ordered by relation size (E-DB-01).
    #[command(name = "list-naive-timestamps")]
    ListNaiveTimestamps(VersionArgs),
}

/// `schema version`.
#[derive(Debug, Args)]
pub struct VersionArgs {
    /// Print JSON.
    #[arg(long)]
    pub json: bool,
}

/// `schema check-sql-objects`.
#[derive(Debug, Args)]
pub struct CheckSqlObjectsArgs {
    /// Allowlist path (default: `db/sql-only-objects.allowlist.json`).
    #[arg(long)]
    pub allowlist: Option<PathBuf>,
    /// Record installed fingerprints in the allowlist (review the diff).
    #[arg(long)]
    pub write: bool,
    /// Fail when an object has no reviewed fingerprint.
    #[arg(long = "require-fingerprints")]
    pub require_fingerprints: bool,
    /// Require fingerprints and fail on any unallowlisted TRIGGER, FUNCTION or VIEW.
    #[arg(long)]
    pub strict: bool,
    /// Print JSON.
    #[arg(long)]
    pub json: bool,
}

/// `schema codegen`.
#[derive(Debug, Args)]
pub struct CodegenArgs {
    /// Output directory (default: `db/schema`), or an explicit `.rs` file path.
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Compare the live database with committed metadata (or `--write-pg-types` outputs) instead of writing.
    #[arg(long)]
    pub check: bool,
    /// Emit or verify `crates/pg-types/src/generated/{enums,models,meta}.rs` and `db/report-schema-catalog.json` directly from PostgreSQL introspection.
    #[arg(long = "write-pg-types")]
    pub write_pg_types: bool,
    /// Target directory for `pg-types/src/generated` (used with `--write-pg-types`).
    #[arg(long = "pg-types-dir")]
    pub pg_types_dir: Option<PathBuf>,
    /// Target path for `report-schema-catalog.json` (used with `--write-pg-types`).
    #[arg(long = "catalog-out")]
    pub catalog_out: Option<PathBuf>,
    /// Override schema version written into generated files (defaults to live `schema_versions.version`).
    #[arg(long = "schema-version")]
    pub schema_version: Option<u32>,
    /// Ignore an extra live table that Prisma/pg-types does not model (repeatable).
    #[arg(long = "allow-table")]
    pub allow_table: Vec<String>,
    /// Ignore an extra live enum type that Prisma/pg-types does not model (repeatable).
    #[arg(long = "allow-enum")]
    pub allow_enum: Vec<String>,
    /// Print JSON.
    #[arg(long)]
    pub json: bool,
}

/// `schema snapshot`.
#[derive(Debug, Args)]
pub struct SnapshotArgs {
    /// Output snapshot path (default: `db/schema-snapshot.sql`).
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Fail when the live database DDL differs from the committed snapshot.
    #[arg(long)]
    pub check: bool,
    /// Print JSON.
    #[arg(long)]
    pub json: bool,
}

/// Resolve the migration connection URL.
///
/// Precedence: explicit `--database-url`, then the deploy's owner URL in `DATABASE_URL` when it is
/// session-safe (PgBouncer disabled, a `pgw_session`/`*_session` alias, or the direct sandbox owner
/// URL carrying `app.execution_plane`), then `LEADER_ELECTION_DATABASE_URL`, then `DATABASE_URL`
/// only as a last resort. With `PGBOUNCER_ENABLED=true` the endpoint must be session-safe; Prisma's
/// session advisory lock is not safe through transaction pooling (P1002).
pub fn resolve_database_url(env: &Env, explicit: Option<&str>) -> Result<String, MigrateError> {
    if let Some(explicit) = explicit.map(str::trim).filter(|value| !value.is_empty()) {
        validate_postgres_url(explicit)?;
        return Ok(explicit.to_owned());
    }
    let pgbouncer = env
        .bool("PGBOUNCER_ENABLED", false)
        .map_err(|error| MigrateError::Precondition(error.to_string()))?;
    let database_url = env.get_non_empty("DATABASE_URL");
    let leader_url = env.get_non_empty("LEADER_ELECTION_DATABASE_URL");
    if pgbouncer {
        // The deploy's temporary `.env.owner` sets DATABASE_URL to the owner URL: the
        // deploy-managed session alias (Live) or a direct PostgreSQL URL carrying
        // `app.execution_plane` (Sandbox). Prefer it over the runtime leader URL because it has the
        // owner's credentials; the leader URL normally belongs to the application role.
        if let Some(database) = database_url.as_deref() {
            if is_owner_session_url(database) {
                validate_postgres_url(database)?;
                return Ok(database.to_owned());
            }
        }
        if let Some(error) = pg_db::verify_session_safety_error(
            true,
            leader_url.as_deref(),
            database_url.as_deref().unwrap_or_default(),
        ) {
            return Err(MigrateError::Precondition(format!(
                "SESSION_ENDPOINT_REQUIRED: {error}"
            )));
        }
        let url = leader_url.ok_or_else(|| {
            MigrateError::Precondition(
                "SESSION_ENDPOINT_REQUIRED: LEADER_ELECTION_DATABASE_URL is required when PGBOUNCER_ENABLED=true"
                    .to_owned(),
            )
        })?;
        validate_postgres_url(&url)?;
        return Ok(url);
    }
    // Without a transaction pooler the configured DATABASE_URL is already a direct (session-safe)
    // endpoint. The deploy's `.env.owner` puts the owner URL there, so it must win over the
    // application-role leader URL; fall back to the leader only when DATABASE_URL is absent.
    let url = database_url.or(leader_url).ok_or_else(|| {
        MigrateError::Precondition("DATABASE_URL is required (or pass --database-url)".to_owned())
    })?;
    validate_postgres_url(&url)?;
    Ok(url)
}

pub(crate) fn validate_postgres_url(url: &str) -> Result<(), MigrateError> {
    pg_db::parse_database_url(url, ApplicationName::Custom)
        .map(|_| ())
        .map_err(|error| {
            // Do not echo the URL: it may contain a password.
            MigrateError::Precondition(format!("DATABASE_URL_INVALID: {error}"))
        })
}

/// The owner endpoints a deploy puts in its temporary `.env.owner`:
/// * the PgBouncer session alias (`pgw_session`, `pgw_sandbox_session`);
/// * the direct sandbox owner URL, which carries `options=-c app.execution_plane=SANDBOX`
///   (PgBouncer rejects unknown startup options, so a transaction-pooled runtime URL never does).
fn is_owner_session_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    let database = parsed.path().trim_start_matches('/');
    database.ends_with("_session")
        || parsed
            .query_pairs()
            .any(|(key, value)| key.as_ref() == "options" && value.contains("app.execution_plane"))
}

/// Build a single-connection-friendly `PoolSpec` for CLI / migrator operations.
#[must_use]
pub fn pool_for(url: &str) -> PoolSpec {
    PoolSpec {
        kind: PoolKind::Main,
        url: url.to_owned(),
        tuning: PoolTuning {
            max_connections: 2,
            ..PoolTuning::default()
        },
    }
}

fn database_label(url: &str) -> Option<String> {
    pg_db::parse_database_url(url, ApplicationName::Custom)
        .ok()
        .map(|parsed| parsed.redacted())
}

fn load_history(dir: Option<&Path>) -> Result<MigrationHistory, MigrateError> {
    match dir {
        Some(dir) => MigrationHistory::load(dir),
        None => MigrationHistory::load_default(),
    }
}

/// Run a command against an already-connected pool.
///
/// Deployment through this entry point does not apply URL startup options; prefer
/// [`run_url`] so `app.execution_plane=SANDBOX` is honoured.
pub async fn run(pool: &PgPool, command: MigrateCommand) -> Result<(), MigrateError> {
    match command {
        MigrateCommand::Deploy(args) => run_deploy(pool, &args, None, &[]).await,
        MigrateCommand::Status(args) => run_status(pool, &args, None).await,
        MigrateCommand::Lint(args) => run_lint(&args),
        MigrateCommand::New(args) => run_new(&args),
        MigrateCommand::Audit(args) => {
            auditlog::run(pool, auditlog::ProvisioningDatabase::Audit, args).await
        }
        MigrateCommand::Log(args) => {
            auditlog::run(pool, auditlog::ProvisioningDatabase::Log, args).await
        }
        MigrateCommand::Rehearse(_) => Err(MigrateError::Usage(
            "migrate rehearse needs a connection URL; call migrate::run_url".to_owned(),
        )),
        MigrateCommand::Resolve(args) => run_resolve(pool, &args, None).await,
        MigrateCommand::PlanePolicy(args) => run_plane_policy(pool, &args).await,
        MigrateCommand::Reset(args) => {
            if !args.force {
                return Err(MigrateError::Precondition(
                    "REFUSING_RESET_WITHOUT_FORCE: pass --force to drop and recreate the schema"
                        .to_owned(),
                ));
            }
            run_reset(pool, &args, None, &[]).await
        }
    }
}

/// Run a command with the process environment, resolving the URL only for database commands.
///
/// `migrate lint` and `migrate new` work without `DATABASE_URL`, which lets a CI job lint the
/// history before a database exists.
pub async fn run_env(env: &Env, command: MigrateCommand) -> Result<(), MigrateError> {
    match command {
        MigrateCommand::Lint(args) => run_lint(&args),
        MigrateCommand::New(args) => run_new(&args),
        // Audit/log histories resolve their own URL (`AUDIT_DATABASE_URL`/`LOG_DATABASE_URL`); the
        // core `DATABASE_URL` is never used for them.
        MigrateCommand::Audit(args) => {
            auditlog::run_env(env, auditlog::ProvisioningDatabase::Audit, args).await
        }
        MigrateCommand::Log(args) => {
            auditlog::run_env(env, auditlog::ProvisioningDatabase::Log, args).await
        }
        other => {
            let url = resolve_database_url(env, None)?;
            run_url(&url, other).await
        }
    }
}

/// Run a command with a connection URL.
///
/// The URL is never printed; any error is redacted before it crosses this boundary.
pub async fn run_url(database_url: &str, command: MigrateCommand) -> Result<(), MigrateError> {
    run_url_inner(database_url, command)
        .await
        .map_err(|error| error.redact(database_url))
}

async fn run_url_inner(database_url: &str, command: MigrateCommand) -> Result<(), MigrateError> {
    match command {
        MigrateCommand::Lint(args) => run_lint(&args),
        MigrateCommand::New(args) => run_new(&args),
        MigrateCommand::Audit(args) => {
            auditlog::run_url(auditlog::ProvisioningDatabase::Audit, database_url, args).await
        }
        MigrateCommand::Log(args) => {
            auditlog::run_url(auditlog::ProvisioningDatabase::Log, database_url, args).await
        }
        MigrateCommand::Rehearse(args) => {
            validate_postgres_url(database_url)?;
            let history = load_history(args.dir.as_deref())?;
            let options = RehearseOptions {
                target: args.target,
                keep: args.keep,
                name: args.name.clone(),
                allow_database_side_effects: args.allow_database_side_effects,
            };
            let report = rehearse::run(database_url, &history, &options).await?;
            if args.json {
                print_json(&report)?;
            } else {
                print!("{}", report.human());
            }
            Ok(())
        }
        MigrateCommand::Deploy(args) => {
            validate_postgres_url(database_url)?;
            let pool = connect(database_url).await?;
            let session_options = deploy::parse_url_options(database_url);
            let result =
                run_deploy(&pool, &args, database_label(database_url), &session_options).await;
            let _ = pool.close().await;
            result
        }
        MigrateCommand::Status(args) => {
            validate_postgres_url(database_url)?;
            let pool = connect(database_url).await?;
            let result = run_status(&pool, &args, database_label(database_url)).await;
            let _ = pool.close().await;
            result
        }
        MigrateCommand::Resolve(args) => {
            validate_postgres_url(database_url)?;
            let pool = connect(database_url).await?;
            let result = run_resolve(&pool, &args, database_label(database_url)).await;
            let _ = pool.close().await;
            result
        }
        MigrateCommand::PlanePolicy(args) => {
            validate_postgres_url(database_url)?;
            let pool = connect(database_url).await?;
            let result = run_plane_policy(&pool, &args).await;
            let _ = pool.close().await;
            result
        }
        MigrateCommand::Reset(args) => {
            validate_postgres_url(database_url)?;
            if !args.force {
                return Err(MigrateError::Precondition(
                    "REFUSING_RESET_WITHOUT_FORCE: pass --force to drop and recreate the schema"
                        .to_owned(),
                ));
            }
            let pool = connect(database_url).await?;
            let session_options = deploy::parse_url_options(database_url);
            let result =
                run_reset(&pool, &args, database_label(database_url), &session_options).await;
            let _ = pool.close().await;
            result
        }
    }
}

async fn connect(url: &str) -> Result<PgPool, MigrateError> {
    let spec = pool_for(url);
    pg_db::connect_pool(&spec)
        .await
        .map_err(|error| MigrateError::Database {
            context: "connect to the migration database".to_owned(),
            detail: error.to_string(),
        })
}

async fn run_plane_policy(pool: &PgPool, args: &PlanePolicyArgs) -> Result<(), MigrateError> {
    let plane = args.plane.trim().to_ascii_uppercase();
    if !matches!(plane.as_str(), "LIVE" | "SANDBOX") {
        return Err(MigrateError::Usage(format!(
            "invalid execution plane '{}': expected LIVE or SANDBOX",
            args.plane
        )));
    }
    if plane == "SANDBOX" && (args.allow_fake_rails || args.allow_official_sandbox_on_live) {
        return Err(MigrateError::Precondition(
            "the SANDBOX execution_plane row must keep allow_fake_rails = false and allow_official_sandbox_on_live = false".to_owned(),
        ));
    }
    if args.allow_official_sandbox_on_live && !args.allow_fake_rails {
        return Err(MigrateError::Precondition(
            "allow_official_sandbox_on_live requires allow_fake_rails on a testing-server Live row"
                .to_owned(),
        ));
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| db_error("begin plane policy", error))?;
    sqlx::query(
        "INSERT INTO system_execution_plane
           (id, plane, allow_fake_rails, allow_official_sandbox_on_live, updated_at)
         VALUES (1, $1, $2, $3, now())
         ON CONFLICT (id) DO UPDATE SET
           plane = EXCLUDED.plane,
           allow_fake_rails = EXCLUDED.allow_fake_rails,
           allow_official_sandbox_on_live = EXCLUDED.allow_official_sandbox_on_live,
           updated_at = now()",
    )
    .bind(&plane)
    .bind(args.allow_fake_rails)
    .bind(args.allow_official_sandbox_on_live)
    .execute(&mut *tx)
    .await
    .map_err(|error| db_error("converge system_execution_plane", error))?;
    let verified: (String, bool, bool) = sqlx::query_as(
        "SELECT plane, allow_fake_rails, allow_official_sandbox_on_live
           FROM system_execution_plane WHERE id = 1 FOR SHARE",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| db_error("verify system_execution_plane", error))?;
    if verified.0 != plane
        || verified.1 != args.allow_fake_rails
        || verified.2 != args.allow_official_sandbox_on_live
    {
        return Err(MigrateError::Precondition(
            "the system_execution_plane row did not converge to the requested policy (the DB role may not own the table; run as the migration owner)".to_owned(),
        ));
    }
    tx.commit()
        .await
        .map_err(|error| db_error("commit plane policy", error))
}

async fn run_deploy(
    pool: &PgPool,
    args: &DeployArgs,
    database: Option<String>,
    session_options: &[(String, String)],
) -> Result<(), MigrateError> {
    let migrator = match args.dir.as_deref() {
        Some(dir) => Migrator::from_dir(dir)?,
        None => Migrator::load_default()?,
    };
    let mut report = migrator.deploy_with_options(pool, session_options).await?;
    report.database = database;
    if args.json {
        print_json(&report)?;
    } else {
        print_deploy(&report);
    }
    Ok(())
}

fn print_deploy(report: &DeployReport) {
    if report.no_op {
        println!(
            "No pending migrations ({} already applied).",
            report.already_applied
        );
    } else {
        println!(
            "Applied {} migration(s) in {} ms ({} already applied).",
            report.applied.len(),
            report.duration_ms,
            report.already_applied
        );
        for migration in &report.applied {
            println!(
                "  + {} [{}] {} ms",
                migration.name, migration.mode, migration.duration_ms
            );
        }
    }
    println!(
        "Schema version: {} (required {}{})",
        report
            .schema_version
            .map_or_else(|| "missing".to_owned(), |value| value.to_string()),
        report.required_schema_version,
        if report.schema_compatible {
            ""
        } else {
            ", incompatible"
        }
    );
    for warning in &report.warnings {
        println!("WARNING: {warning}");
    }
}

async fn run_status(
    pool: &PgPool,
    args: &StatusArgs,
    database: Option<String>,
) -> Result<(), MigrateError> {
    status::run(pool, args.dir.as_deref(), database, args.json, args.check).await
}

async fn run_resolve(
    pool: &PgPool,
    args: &ResolveArgs,
    database: Option<String>,
) -> Result<(), MigrateError> {
    let migrator = match args.dir.as_deref() {
        Some(dir) => Migrator::from_dir(dir)?,
        None => Migrator::load_default()?,
    };
    let mut report = match (args.applied.as_deref(), args.rolled_back.as_deref()) {
        (Some(name), None) => migrator.resolve_applied(pool, name).await?,
        (None, Some(name)) => migrator.resolve_rolled_back(pool, name).await?,
        _ => {
            return Err(MigrateError::Usage(
                "specify either --applied <name> or --rolled-back <name>".to_owned(),
            ));
        }
    };
    report.database = database;
    if args.json {
        print_json(&report)?;
    } else {
        println!(
            "Resolved {} as {} (row {}, checksum {}).",
            report.migration, report.action, report.row_id, report.checksum
        );
    }
    Ok(())
}

async fn run_reset(
    pool: &PgPool,
    args: &ResetArgs,
    database: Option<String>,
    session_options: &[(String, String)],
) -> Result<(), MigrateError> {
    let migrator = match args.dir.as_deref() {
        Some(dir) => Migrator::from_dir(dir)?,
        None => Migrator::load_default()?,
    };
    let mut report = migrator.reset_with_options(pool, session_options).await?;
    report.database = database.clone();
    report.deploy.database = database;
    if args.json {
        print_json(&report)?;
    } else {
        println!("Dropped and recreated schema {:?}.", report.dropped_schema);
        print_deploy(&report.deploy);
    }
    Ok(())
}

fn run_lint(args: &LintArgs) -> Result<(), MigrateError> {
    let history = match (args.dir.as_deref(), args.history) {
        (Some(dir), _) => MigrationHistory::load(dir)?,
        (None, Some(HistoryKind::Audit)) => {
            MigrationHistory::load(auditlog::ProvisioningDatabase::Audit.default_dir())?
        }
        (None, Some(HistoryKind::Log)) => {
            MigrationHistory::load(auditlog::ProvisioningDatabase::Log.default_dir())?
        }
        (None, Some(HistoryKind::Core)) | (None, None) => MigrationHistory::load_default()?,
    };
    // Catch an edited imported migration even on a fresh checkout, before a database comparison.
    if let Some(manifest) = history
        .dir
        .parent()
        .map(|parent| parent.join("migrations.sha256"))
    {
        if manifest.is_file() {
            history.verify_manifest(&manifest)?;
        }
    }
    let baseline_path = args.baseline.clone().unwrap_or_else(|| {
        history
            .dir
            .parent()
            .map(|parent| parent.join("lint-baseline.json"))
            .unwrap_or_else(|| PathBuf::from("lint-baseline.json"))
    });
    let baseline = LintBaseline::load(&baseline_path)?;
    let report = lint::lint_history(&history, &baseline);
    if args.json {
        print_json(&report)?;
    } else {
        for finding in &report.findings {
            if finding.baseline && !args.show_all {
                continue;
            }
            println!(
                "{} {}:{} {} {}",
                if finding.baseline { "ALLOWED" } else { "FAIL" },
                finding.migration,
                finding.line,
                finding.rule,
                finding.message
            );
        }
        println!(
            "Lint: {} migrations checked, {} finding(s) allowed by the baseline, {} failing.",
            report.checked, report.allowed, report.failures
        );
    }
    if report.failures > 0 {
        return Err(MigrateError::LintFailed {
            failures: report.failures,
        });
    }
    Ok(())
}

fn run_new(args: &NewArgs) -> Result<(), MigrateError> {
    let stamp = chrono::Utc::now().format("%Y%m%d%H%M%S").to_string();
    let name = normalize_new_name(&args.name, &stamp)?;
    let dir = args
        .dir
        .clone()
        .unwrap_or_else(MigrationHistory::default_dir);
    let target = dir.join(&name);
    if target.exists() {
        return Err(MigrateError::Precondition(format!(
            "MIGRATION_EXISTS: {} already exists",
            target.display()
        )));
    }
    std::fs::create_dir_all(&target).map_err(|error| {
        MigrateError::History(format!("cannot create {}: {error}", target.display()))
    })?;
    let script = format!(
        "-- {name}\n\
         -- Created by `core-rs migrate new` at {stamp}.\n\
         SET lock_timeout = '5s';\n\
         SET statement_timeout = '15min';\n\
         \n\
         -- Add the migration here.\n\
         -- * On an existing table: CREATE INDEX CONCURRENTLY in a `-- pgw:no-transaction` migration.\n\
         -- * Add CHECK/FOREIGN KEY constraints as NOT VALID, then VALIDATE in a later migration.\n\
         -- * Add a NOT NULL column with a constant DEFAULT, or nullable + backfill + SET NOT NULL.\n"
    );
    let path = target.join(history::MIGRATION_SCRIPT_FILENAME);
    std::fs::write(&path, &script).map_err(|error| {
        MigrateError::History(format!("cannot write {}: {error}", path.display()))
    })?;
    let findings = lint::lint_script(&name, &script, MigrationMode::Transactional);
    if !findings.is_empty() {
        // The template is reviewed; a finding here is a template bug, not a user error.
        return Err(MigrateError::Precondition(format!(
            "MIGRATION_TEMPLATE_LINT_FAILED: {}",
            findings
                .iter()
                .map(|finding| finding.rule)
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    println!("Created {}", path.display());
    Ok(())
}

fn normalize_new_name(input: &str, stamp: &str) -> Result<String, MigrateError> {
    let trimmed = input.trim();
    if history::is_valid_migration_name(trimmed) {
        return Ok(trimmed.to_owned());
    }
    let mut slug = String::new();
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if (ch == '_' || ch == '-' || ch.is_whitespace()) && !slug.ends_with('_') {
            slug.push('_');
        } else if !(ch == '_' || ch == '-' || ch.is_whitespace()) {
            return Err(MigrateError::Usage(format!(
                "migration name contains unsupported character {ch:?}; use letters, digits, spaces, '-' or '_'"
            )));
        }
    }
    let slug = slug.trim_matches('_');
    if slug.is_empty() || slug.len() > 80 {
        return Err(MigrateError::Usage(
            "migration name must be 1-80 characters".to_owned(),
        ));
    }
    if slug.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return Err(MigrateError::Usage(
            "migration name must not start with a digit".to_owned(),
        ));
    }
    Ok(format!("{stamp}_{slug}"))
}

fn print_json(value: &impl serde::Serialize) -> Result<(), MigrateError> {
    println!(
        "{}",
        serde_json::to_string_pretty(value)
            .map_err(|error| MigrateError::History(format!("serialise JSON: {error}")))?
    );
    Ok(())
}

/// `core-rs schema …` on an existing pool.
pub async fn run_schema(pool: &PgPool, command: SchemaCommand) -> Result<(), MigrateError> {
    match command {
        SchemaCommand::Version(args) => schema::run_version(pool, args.json).await,
        SchemaCommand::CheckSqlObjects(args) => {
            schema_check::run(
                pool,
                args.allowlist.as_deref(),
                args.write,
                args.require_fingerprints,
                args.strict,
                args.json,
            )
            .await
        }
        SchemaCommand::Codegen(args) => schema_check::codegen(pool, &args).await,
        SchemaCommand::ListNaiveTimestamps(args) => {
            schema_check::list_naive_timestamps(pool, args.json).await
        }
        SchemaCommand::Snapshot(_) => Err(MigrateError::Usage(
            "`schema snapshot` requires a connection URL via `run_schema_url` or DATABASE_URL"
                .to_owned(),
        )),
    }
}

/// `core-rs schema …` with the process environment.
pub async fn run_schema_env(env: &Env, command: SchemaCommand) -> Result<(), MigrateError> {
    let url = resolve_database_url(env, None)?;
    run_schema_url(&url, command).await
}

/// `core-rs schema …` with a connection URL.
pub async fn run_schema_url(
    database_url: &str,
    command: SchemaCommand,
) -> Result<(), MigrateError> {
    validate_postgres_url(database_url)?;
    let result = async {
        match command {
            SchemaCommand::Snapshot(args) => schema_check::snapshot(database_url, &args).await,
            other => {
                let pool = connect(database_url).await?;
                let result = run_schema(&pool, other).await;
                let _ = pool.close().await;
                result
            }
        }
    }
    .await;
    result.map_err(|error| error.redact(database_url))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[derive(Debug, Parser)]
    struct TestCli {
        #[command(subcommand)]
        command: MigrateCommand,
    }

    #[derive(Debug, Parser)]
    struct TestSchemaCli {
        #[command(subcommand)]
        command: SchemaCommand,
    }

    fn make_env(values: &[(&str, &str)]) -> Env {
        let mut env = Env::default();
        for (key, value) in values {
            env = env.with_value(*key, *value);
        }
        env
    }

    #[test]
    fn explicit_url_wins_and_is_not_normalised() {
        let env = make_env(&[
            ("DATABASE_URL", "postgresql://u:p@h:5432/app"),
            (
                "LEADER_ELECTION_DATABASE_URL",
                "postgresql://u:p@h:6432/pgw_session",
            ),
        ]);
        let chosen = resolve_database_url(&env, Some("postgresql://explicit/db?sslmode=no-verify"))
            .expect("explicit");
        assert_eq!(chosen, "postgresql://explicit/db?sslmode=no-verify");
    }

    #[test]
    fn pgbouncer_requires_a_session_endpoint() {
        let env = make_env(&[
            ("PGBOUNCER_ENABLED", "true"),
            ("DATABASE_URL", "postgresql://u:p@h:6432/app"),
        ]);
        let error = resolve_database_url(&env, None).expect_err("missing leader");
        assert!(error.to_string().contains("SESSION_ENDPOINT_REQUIRED"));

        let env = make_env(&[
            ("PGBOUNCER_ENABLED", "true"),
            ("DATABASE_URL", "postgresql://u:p@h:6432/app"),
            (
                "LEADER_ELECTION_DATABASE_URL",
                "postgresql://u:p@h:6432/app",
            ),
        ]);
        assert!(resolve_database_url(&env, None).is_err());

        let env = make_env(&[
            ("PGBOUNCER_ENABLED", "true"),
            ("DATABASE_URL", "postgresql://u:p@h:6432/app"),
            (
                "LEADER_ELECTION_DATABASE_URL",
                "postgresql://u:p@h:6432/pgw_session",
            ),
        ]);
        assert_eq!(
            resolve_database_url(&env, None).expect("leader"),
            "postgresql://u:p@h:6432/pgw_session"
        );
    }

    #[test]
    fn an_owner_session_url_in_database_url_wins_over_the_runtime_leader() {
        // The deploy writes `.env.owner` with the owner URL in DATABASE_URL while the service
        // environment still carries the application-role leader URL. Migrations need the owner.
        let env = make_env(&[
            ("PGBOUNCER_ENABLED", "true"),
            ("DATABASE_URL", "postgresql://owner:pw@h:6432/pgw_session"),
            (
                "LEADER_ELECTION_DATABASE_URL",
                "postgresql://app:pw@h:6432/pgw_session",
            ),
        ]);
        assert_eq!(
            resolve_database_url(&env, None).expect("owner session"),
            "postgresql://owner:pw@h:6432/pgw_session"
        );

        let env = make_env(&[
            ("PGBOUNCER_ENABLED", "true"),
            (
                "DATABASE_URL",
                "postgresql://owner:pw@h:5432/payment_gateway_sandbox?options=-c%20app.execution_plane%3DSANDBOX",
            ),
            (
                "LEADER_ELECTION_DATABASE_URL",
                "postgresql://app:pw@h:6432/pgw_sandbox_session",
            ),
        ]);
        assert!(resolve_database_url(&env, None)
            .expect("sandbox owner")
            .starts_with("postgresql://owner:pw@h:5432/payment_gateway_sandbox"));
    }

    #[test]
    fn without_pgbouncer_database_url_wins_then_the_leader() {
        let env = make_env(&[("DATABASE_URL", "postgresql://u@h/app")]);
        assert_eq!(
            resolve_database_url(&env, None).expect("primary"),
            "postgresql://u@h/app"
        );
        let env = make_env(&[
            ("DATABASE_URL", "postgresql://u@h/app"),
            ("LEADER_ELECTION_DATABASE_URL", "postgresql://u@h/leader"),
        ]);
        // `.env.owner` puts the migration (owner) URL in DATABASE_URL; the leader variable is a
        // fallback, not an override.
        assert_eq!(
            resolve_database_url(&env, None).expect("owner"),
            "postgresql://u@h/app"
        );
        let env = make_env(&[("LEADER_ELECTION_DATABASE_URL", "postgresql://u@h/leader")]);
        assert_eq!(
            resolve_database_url(&env, None).expect("leader fallback"),
            "postgresql://u@h/leader"
        );
    }

    #[test]
    fn a_bad_url_is_refused_without_echoing_it() {
        let error = resolve_database_url(&make_env(&[]), Some("mysql://u:secret@h/db"))
            .expect_err("scheme");
        assert!(!error.to_string().contains("secret"));
        assert!(error.to_string().contains("DATABASE_URL_INVALID"));
        assert_eq!(error.exit_code(), 3);
    }

    #[test]
    fn errors_redact_the_url_and_password() {
        let url = "postgresql://user:s3cret-password@db.example:5432/app?sslmode=no-verify";
        let error = MigrateError::Database {
            context: format!("connect to {url}"),
            detail: format!("password s3cret-password in {url}"),
        }
        .redact(url);
        let text = error.to_string();
        assert!(!text.contains("s3cret-password"));
        assert!(!text.contains("postgresql://"));
        assert!(text.contains("[REDACTED]"));
    }

    #[test]
    fn cli_shapes_parse() {
        let cli = TestCli::try_parse_from(["x", "status", "--json", "--check"]).expect("status");
        assert!(matches!(
            cli.command,
            MigrateCommand::Status(StatusArgs {
                json: true,
                check: true,
                ..
            })
        ));
        let cli = TestCli::try_parse_from(["x", "rehearse", "--target", "schema", "--keep"])
            .expect("rehearse");
        assert!(matches!(
            cli.command,
            MigrateCommand::Rehearse(RehearseArgs {
                target: RehearseTarget::Schema,
                keep: true,
                ..
            })
        ));
        let cli = TestCli::try_parse_from(["x", "lint", "--show-all"]).expect("lint");
        assert!(matches!(
            cli.command,
            MigrateCommand::Lint(LintArgs { show_all: true, .. })
        ));
        let schema =
            TestSchemaCli::try_parse_from(["x", "check-sql-objects", "--require-fingerprints"])
                .expect("schema");
        assert!(matches!(
            schema.command,
            SchemaCommand::CheckSqlObjects(CheckSqlObjectsArgs {
                require_fingerprints: true,
                ..
            })
        ));
    }

    #[test]
    fn codegen_cli_shapes_parse() {
        let schema =
            TestSchemaCli::try_parse_from(["x", "codegen", "--check", "--out", "db/schema"])
                .expect("codegen");
        match schema.command {
            SchemaCommand::Codegen(args) => {
                assert!(args.check);
                assert!(!args.json);
                assert!(args.allow_table.is_empty());
                assert!(args.allow_enum.is_empty());
                assert_eq!(args.out.as_deref(), Some(std::path::Path::new("db/schema")));
            }
            other => panic!("unexpected command: {other:?}"),
        }
        let schema = TestSchemaCli::try_parse_from([
            "x",
            "codegen",
            "--allow-table",
            "local_test_table",
            "--allow-enum",
            "LocalTestEnum",
            "--json",
        ])
        .expect("codegen overrides");
        match schema.command {
            SchemaCommand::Codegen(args) => {
                assert!(!args.check);
                assert!(args.json);
                assert_eq!(args.allow_table, vec!["local_test_table".to_owned()]);
                assert_eq!(args.allow_enum, vec!["LocalTestEnum".to_owned()]);
                assert!(args.out.is_none());
            }
            other => panic!("unexpected command: {other:?}"),
        }
    }

    #[test]
    fn codegen_mismatch_exits_one_with_its_own_code() {
        let error = MigrateError::CodegenMismatch {
            detail: "1 mismatch(es): 1 COLUMN_TYPE".to_owned(),
        };
        assert_eq!(error.exit_code(), 1);
        assert!(error.to_string().contains("SCHEMA_CODEGEN_MISMATCH"));
    }

    #[test]
    fn new_names_are_prisma_shaped() {
        assert_eq!(
            normalize_new_name("Add Wallet Index", "20260101000000").expect("slug"),
            "20260101000000_add_wallet_index"
        );
        assert_eq!(
            normalize_new_name("20260101000000_explicit", "20270101000000").expect("explicit"),
            "20260101000000_explicit"
        );
        assert!(normalize_new_name("", "20260101000000").is_err());
        assert!(normalize_new_name("bad/name", "20260101000000").is_err());
        assert!(normalize_new_name("1starts_with_digit", "20260101000000").is_err());
    }

    #[test]
    fn lint_default_history_passes_and_verifies_the_manifest() {
        let args = LintArgs {
            dir: None,
            history: None,
            baseline: None,
            show_all: false,
            json: false,
        };
        run_lint(&args).expect("the shipped history must pass with its baseline");
    }

    #[test]
    fn audit_and_log_histories_lint_with_their_own_baselines() {
        for history in [HistoryKind::Audit, HistoryKind::Log] {
            let args = LintArgs {
                dir: None,
                history: Some(history),
                baseline: None,
                show_all: false,
                json: false,
            };
            run_lint(&args).unwrap_or_else(|error| {
                panic!(
                    "{} history lint: {error}",
                    if history == HistoryKind::Audit {
                        "audit"
                    } else {
                        "log"
                    }
                )
            });
        }
    }

    #[test]
    fn new_scaffolds_a_lint_clean_migration() {
        let dir =
            std::env::temp_dir().join(format!("pgw-migrate-new-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        run_new(&NewArgs {
            name: "add_test_column".to_owned(),
            dir: Some(dir.clone()),
        })
        .expect("new");
        let created = std::fs::read_dir(&dir)
            .expect("read dir")
            .filter_map(Result::ok)
            .collect::<Vec<_>>();
        assert_eq!(created.len(), 1);
        let script = created[0].path().join(history::MIGRATION_SCRIPT_FILENAME);
        let text = std::fs::read_to_string(&script).expect("script");
        assert!(text.contains("SET lock_timeout = '5s'"));
        let history = MigrationHistory::load(&dir).expect("history");
        let report = lint::lint_history(&history, &LintBaseline::empty());
        assert_eq!(report.failures, 0, "{:?}", report.findings);
        std::fs::remove_dir_all(&dir).ok();
    }
}
