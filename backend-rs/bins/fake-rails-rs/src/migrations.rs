//! Versioned SQLite migration runner (development/test store) and the committed PostgreSQL 18
//! schema migrations for the dedicated production runtime store.
//!
//! SQLite databases created by the stateless v1 emulator or the v3 store are upgraded in place;
//! a database advertising a schema version newer than this binary refuses to open. SQLite is a
//! development/test store only; production runs `FAKE_RAILS_STORE=postgres`.

#![forbid(unsafe_code)]

use crate::params;
use crate::sql_compat::{Connection, OptionalExtension};

use crate::db::{now_iso, text};
use crate::error::{ApiError, ApiResult};

/// Latest SQLite schema version known to this binary.
pub const LATEST_SQLITE_VERSION: i64 = 9;
/// Latest PostgreSQL schema version known to this binary.
pub const LATEST_POSTGRES_VERSION: i64 = 5;
/// Backward-compatible alias used by readiness/health reporting.
pub const SCHEMA_VERSION: i64 = LATEST_SQLITE_VERSION;

/// Latest schema version for the selected store mode.
#[must_use]
pub fn latest_schema_version(store_mode: &str) -> i64 {
    if store_mode == "postgres" {
        LATEST_POSTGRES_VERSION
    } else {
        LATEST_SQLITE_VERSION
    }
}

/// Committed PostgreSQL base schema (v1) used by the dedicated PostgreSQL runtime store.
pub const POSTGRES_INIT_SQL: &str = include_str!("../migrations/postgres/0001_init.sql");
/// Forward PostgreSQL migration v2: revocable portal sessions and durable login lockout.
pub const POSTGRES_PORTAL_SESSIONS_SQL: &str =
    include_str!("../migrations/postgres/0002_portal_sessions.sql");
/// Forward PostgreSQL migration v3: durable provider refunds and mTLS certificate binding.
pub const POSTGRES_REFUNDS_AND_MTLS_SQL: &str =
    include_str!("../migrations/postgres/0003_refunds_and_mtls.sql");
/// Forward PostgreSQL migration v4: portal session idle/expiry/fingerprint and shared replay tables.
pub const POSTGRES_PORTAL_SECURITY_SQL: &str =
    include_str!("../migrations/postgres/0004_portal_security_lifecycle.sql");
/// Forward PostgreSQL migration v5: widen the provider credential scheme CHECK constraint to the
/// normalized runtime schemes (token endpoint, signed request, mTLS, basic, permanent token).
pub const POSTGRES_CREDENTIAL_SCHEMES_SQL: &str =
    include_str!("../migrations/postgres/0005_credential_schemes.sql");

const MIGRATION_0001_TABLES: &str = include_str!("../migrations/sqlite/0001_core_tables.sql");
const MIGRATION_0002_INDEXES: &str = include_str!("../migrations/sqlite/0002_indexes.sql");
const MIGRATION_0002_LEGACY_COLUMNS: &[(&str, &str, &str)] = &[
    ("fake_transactions", "account_id", "TEXT"),
    ("fake_transactions", "held_amount_lyd", "TEXT"),
    ("fake_transactions", "merchant_id", "TEXT"),
    ("fake_transactions", "qr_payload", "TEXT"),
    ("fake_transactions", "deep_link_url", "TEXT"),
    ("fake_transactions", "redirect_url", "TEXT"),
    ("fake_account_holds", "expires_at", "TEXT"),
    ("fake_accounts", "daily_spent_date", "TEXT"),
    ("fake_clearing_entries", "our_reference", "TEXT"),
    ("fake_clearing_entries", "provider_reference", "TEXT"),
    (
        "fake_clearing_entries",
        "currency",
        "TEXT NOT NULL DEFAULT 'LYD'",
    ),
    (
        "fake_clearing_entries",
        "status",
        "TEXT NOT NULL DEFAULT 'PAID'",
    ),
    ("fake_clearing_entries", "statement_included_at", "TEXT"),
    ("fake_clearing_entries", "statement_run_id", "TEXT"),
    // Columns added over the life of the v1/v2 emulator that may be missing on a very old DB.
    (
        "fake_transactions",
        "gateway_fee_lyd",
        "TEXT NOT NULL DEFAULT '0.0000'",
    ),
    (
        "fake_transactions",
        "currency",
        "TEXT NOT NULL DEFAULT 'LYD'",
    ),
    (
        "fake_transactions",
        "is_seeded_historical",
        "INTEGER NOT NULL DEFAULT 0",
    ),
    ("fake_transactions", "assigned_fail_phase", "TEXT"),
    ("fake_transactions", "assigned_failure_mode", "TEXT"),
    ("fake_transactions", "inquiry_override_status", "TEXT"),
    ("fake_transactions", "return_url", "TEXT"),
    ("fake_transactions", "cancel_url", "TEXT"),
    ("fake_transactions", "webhook_url", "TEXT"),
    ("fake_accounts", "static_otp", "TEXT"),
    ("fake_accounts", "preset_fault", "TEXT"),
    ("fake_accounts", "notes", "TEXT"),
];

const MIGRATION_0004_CREDENTIALS: &str =
    include_str!("../migrations/sqlite/0004_provider_credentials.sql");
const MIGRATION_0005_PLANE_CURRENCY: &str =
    include_str!("../migrations/sqlite/0005_plane_namespace_and_currency.sql");
const MIGRATION_0006_IDEMPOTENCY: &str =
    include_str!("../migrations/sqlite/0006_idempotency_keys.sql");

/// SQLite v8: durable provider refunds and mTLS certificate fingerprint column.
const MIGRATION_0008_REFUNDS_AND_MTLS: &str = "\
CREATE TABLE IF NOT EXISTS fake_refunds (
  id TEXT PRIMARY KEY,
  transaction_id TEXT NOT NULL REFERENCES fake_transactions(id) ON DELETE CASCADE,
  execution_plane TEXT NOT NULL DEFAULT 'SANDBOX' CHECK (execution_plane IN ('SANDBOX','LIVE')),
  gateway_code TEXT NOT NULL,
  rail_code TEXT NOT NULL,
  our_reference TEXT NOT NULL,
  provider_reference TEXT NOT NULL,
  provider_refund_ref TEXT NOT NULL UNIQUE,
  request_identity TEXT NOT NULL,
  request_hash TEXT NOT NULL,
  amount_lyd TEXT NOT NULL,
  currency TEXT NOT NULL DEFAULT 'LYD',
  status TEXT NOT NULL,
  response_status INTEGER NOT NULL,
  response_json TEXT NOT NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE (execution_plane, gateway_code, transaction_id, request_identity)
);
CREATE INDEX IF NOT EXISTS idx_fake_refunds_tx
  ON fake_refunds(transaction_id, created_at ASC);
CREATE INDEX IF NOT EXISTS idx_fake_refunds_provider_reference
  ON fake_refunds(execution_plane, gateway_code, provider_reference);
CREATE INDEX IF NOT EXISTS idx_fake_refunds_ref
  ON fake_refunds(provider_refund_ref);
";

const MIGRATION_0008_COLUMNS: &[(&str, &str, &str)] = &[(
    "fake_provider_credentials",
    "client_certificate_sha256",
    "TEXT",
)];

/// SQLite v9: portal session lifecycle columns and shared single-use token tables.
const MIGRATION_0009_COLUMNS: &[(&str, &str, &str)] = &[
    (
        "fake_portal_sessions",
        "last_seen_at",
        "INTEGER NOT NULL DEFAULT 0",
    ),
    ("fake_portal_sessions", "user_fingerprint", "TEXT"),
];

const MIGRATION_0009_PORTAL_SECURITY: &str = "\
CREATE INDEX IF NOT EXISTS idx_fake_portal_sessions_expires_jti
  ON fake_portal_sessions(expires_at, jti);
CREATE INDEX IF NOT EXISTS idx_fake_portal_sessions_username_live
  ON fake_portal_sessions(username, revoked_at, expires_at);
UPDATE fake_portal_sessions SET last_seen_at = created_at WHERE last_seen_at = 0;
CREATE TABLE IF NOT EXISTS fake_hosted_action_uses (
  jti TEXT PRIMARY KEY,
  execution_plane TEXT NOT NULL DEFAULT 'SANDBOX' CHECK (execution_plane IN ('SANDBOX','LIVE')),
  expires_at INTEGER NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_fake_hosted_action_uses_expires
  ON fake_hosted_action_uses(expires_at);
CREATE TABLE IF NOT EXISTS fake_sse_ticket_uses (
  jti TEXT PRIMARY KEY,
  execution_plane TEXT NOT NULL DEFAULT 'SANDBOX' CHECK (execution_plane IN ('SANDBOX','LIVE')),
  username TEXT NOT NULL,
  merchant_scope TEXT,
  expires_at INTEGER NOT NULL,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_fake_sse_ticket_uses_expires
  ON fake_sse_ticket_uses(expires_at);
";

/// SQLite v7: revocable tester portal sessions (JWT jti -> session row, CSRF token, optional
/// plane/merchant scope) and durable login attempt buckets used for account/IP lockout.
const MIGRATION_0007_PORTAL_SESSIONS: &str = "\
CREATE TABLE IF NOT EXISTS fake_portal_sessions (
  jti TEXT PRIMARY KEY,
  username TEXT NOT NULL,
  role TEXT NOT NULL,
  execution_plane_scope TEXT,
  merchant_scope TEXT,
  csrf_token TEXT NOT NULL,
  legacy_admin INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  revoked_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_fake_portal_sessions_username
  ON fake_portal_sessions(username);
CREATE INDEX IF NOT EXISTS idx_fake_portal_sessions_expires
  ON fake_portal_sessions(expires_at);

CREATE TABLE IF NOT EXISTS fake_portal_login_attempts (
  id TEXT PRIMARY KEY,
  bucket TEXT NOT NULL,
  attempted_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_fake_portal_login_attempts_bucket
  ON fake_portal_login_attempts(bucket, attempted_at);
";

const MIGRATION_0005_COLUMNS: &[(&str, &str, &str)] = &[
    (
        "fake_transactions",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
    (
        "fake_step_events",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
    (
        "fake_webhook_deliveries",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
    (
        "fake_statements",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
    ("fake_statements", "currency", "TEXT NOT NULL DEFAULT 'LYD'"),
    (
        "fake_portal_audit",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
    (
        "fake_accounts",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
    (
        "fake_account_holds",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
    (
        "fake_account_holds",
        "currency",
        "TEXT NOT NULL DEFAULT 'LYD'",
    ),
    (
        "fake_account_movements",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
    (
        "fake_account_movements",
        "currency",
        "TEXT NOT NULL DEFAULT 'LYD'",
    ),
    (
        "fake_clearing_entries",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
    (
        "fake_account_resets",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
    (
        "fake_merchant_clearing_pools",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
    (
        "fake_merchant_clearing_pools",
        "currency",
        "TEXT NOT NULL DEFAULT 'LYD'",
    ),
    (
        "fake_rail_scenarios",
        "execution_plane",
        "TEXT NOT NULL DEFAULT 'SANDBOX'",
    ),
];

/// Returns the highest applied schema version, or 0 when no version row exists.
pub fn schema_version(connection: &Connection) -> ApiResult<i64> {
    if connection.is_postgres() {
        let version: Option<i64> = match connection.query_row(
            "SELECT MAX(version) FROM fake_schema_version",
            crate::params![],
            |row| row.get(0),
        ) {
            Ok(value) => value,
            Err(_) => return Ok(0),
        };
        return Ok(version.unwrap_or(0));
    }
    let exists: Option<String> = connection
        .query_row(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'fake_schema_version'",
            crate::params![],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Ok(0);
    }
    let version: Option<i64> = connection
        .query_row(
            "SELECT MAX(version) FROM fake_schema_version",
            crate::params![],
            |row| row.get(0),
        )
        .optional()?
        .flatten();
    Ok(version.unwrap_or(0))
}

/// Opens a connection's migration history description for `/ready` and diagnostics.
#[must_use]
pub fn support_report(store_mode: &str) -> serde_json::Value {
    serde_json::json!({
        "engine": if store_mode == "postgres" { "postgres" } else { "sqlite" },
        "latestSchemaVersion": latest_schema_version(store_mode),
        "migrationModel": "versioned-forward-only",
        "postgresSchemaCommitted": true,
        "postgresSchemaBytes": POSTGRES_INIT_SQL.len(),
    })
}

/// Applies the versioned PostgreSQL schema migration(s) transactionally under a schema advisory
/// lock. A newer schema version is refused rather than silently downgraded.
pub fn apply_postgres_migrations(connection: &Connection) -> ApiResult<()> {
    connection.execute_batch("BEGIN IMMEDIATE")?;
    let result = (|| -> ApiResult<()> {
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS fake_schema_version (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL)",
        )?;
        let current: Option<i64> = connection
            .query_row(
                "SELECT MAX(version) FROM fake_schema_version",
                crate::params![],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let current = current.unwrap_or(0);
        if current > LATEST_POSTGRES_VERSION {
            return Err(ApiError::new(
                500,
                "DB_SCHEMA_UNSUPPORTED",
                format!(
                    "Fake Rails database schema version {current} is newer than this binary supports ({LATEST_POSTGRES_VERSION})"
                ),
            ));
        }
        if current < 1 {
            connection
                .execute_batch(POSTGRES_INIT_SQL)
                .map_err(|error| migration_error(1, error))?;
        }
        if current <= 1 {
            connection
                .execute(
                    "INSERT INTO fake_schema_version (version, applied_at) VALUES (?, ?) ON CONFLICT (version) DO NOTHING",
                    params![1_i64, now_iso()],
                )
                .map_err(|error| migration_error(1, error))?;
        }
        if current < 2 {
            connection
                .execute_batch(POSTGRES_PORTAL_SESSIONS_SQL)
                .map_err(|error| migration_error(2, error))?;
            connection
                .execute(
                    "INSERT INTO fake_schema_version (version, applied_at) VALUES (?, ?) ON CONFLICT (version) DO NOTHING",
                    params![2_i64, now_iso()],
                )
                .map_err(|error| migration_error(2, error))?;
        }
        if current < 3 {
            connection
                .execute_batch(POSTGRES_REFUNDS_AND_MTLS_SQL)
                .map_err(|error| migration_error(3, error))?;
            connection
                .execute(
                    "INSERT INTO fake_schema_version (version, applied_at) VALUES (?, ?) ON CONFLICT (version) DO NOTHING",
                    params![3_i64, now_iso()],
                )
                .map_err(|error| migration_error(3, error))?;
        }
        if current < 4 {
            connection
                .execute_batch(POSTGRES_PORTAL_SECURITY_SQL)
                .map_err(|error| migration_error(4, error))?;
            connection
                .execute(
                    "INSERT INTO fake_schema_version (version, applied_at) VALUES (?, ?) ON CONFLICT (version) DO NOTHING",
                    params![4_i64, now_iso()],
                )
                .map_err(|error| migration_error(4, error))?;
        }
        if current < 5 {
            connection
                .execute_batch(POSTGRES_CREDENTIAL_SCHEMES_SQL)
                .map_err(|error| migration_error(5, error))?;
            connection
                .execute(
                    "INSERT INTO fake_schema_version (version, applied_at) VALUES (?, ?) ON CONFLICT (version) DO NOTHING",
                    params![5_i64, now_iso()],
                )
                .map_err(|error| migration_error(5, error))?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            if let Err(error) = connection.execute_batch("COMMIT") {
                let _ = connection.execute_batch("ROLLBACK");
                return Err(ApiError::new(
                    500,
                    "DB_MIGRATION_FAILED",
                    format!("could not commit PostgreSQL schema migration: {error}"),
                ));
            }
            Ok(())
        }
        Err(error) => {
            let _ = connection.execute_batch("ROLLBACK");
            Err(error)
        }
    }
}

/// Applies every migration newer than the database's recorded `fake_schema_version`.
///
/// Each migration is transactional. A version newer than [`LATEST_SQLITE_VERSION`] fails with
/// `DB_SCHEMA_UNSUPPORTED` instead of being silently ignored or downgraded.
pub fn apply_sqlite_migrations(connection: &mut Connection) -> ApiResult<()> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS fake_schema_version (version INTEGER PRIMARY KEY);",
    )?;
    let mut current = schema_version(connection)?;
    if current > LATEST_SQLITE_VERSION {
        return Err(ApiError::new(
            500,
            "DB_SCHEMA_UNSUPPORTED",
            format!(
                "Fake Rails database schema version {current} is newer than this binary supports ({LATEST_SQLITE_VERSION})"
            ),
        ));
    }
    while current < LATEST_SQLITE_VERSION {
        let next = current + 1;
        connection.execute_batch("BEGIN IMMEDIATE")?;
        let result = apply_one(connection, next);
        match result {
            Ok(()) => {
                if let Err(error) = connection.execute_batch("COMMIT") {
                    let _ = connection.execute_batch("ROLLBACK");
                    return Err(ApiError::new(
                        500,
                        "DB_MIGRATION_FAILED",
                        format!("could not commit migration {next}: {error}"),
                    ));
                }
                current = next;
            }
            Err(error) => {
                let _ = connection.execute_batch("ROLLBACK");
                return Err(error);
            }
        }
    }
    Ok(())
}

fn apply_one(connection: &Connection, version: i64) -> ApiResult<()> {
    match version {
        1 => connection
            .execute_batch(MIGRATION_0001_TABLES)
            .map_err(|error| migration_error(version, error))?,
        2 => {
            ensure_columns(connection, version, MIGRATION_0002_LEGACY_COLUMNS)?;
            connection
                .execute_batch(MIGRATION_0002_INDEXES)
                .map_err(|error| migration_error(version, error))?
        }
        // Version 3 was the pre-versioning baseline marker written by the embedded schema.sql.
        3 => {}
        4 => connection
            .execute_batch(MIGRATION_0004_CREDENTIALS)
            .map_err(|error| migration_error(version, error))?,
        5 => {
            ensure_columns(connection, version, MIGRATION_0005_COLUMNS)?;
            connection
                .execute_batch(MIGRATION_0005_PLANE_CURRENCY)
                .map_err(|error| migration_error(version, error))?
        }
        6 => connection
            .execute_batch(MIGRATION_0006_IDEMPOTENCY)
            .map_err(|error| migration_error(version, error))?,
        7 => connection
            .execute_batch(MIGRATION_0007_PORTAL_SESSIONS)
            .map_err(|error| migration_error(version, error))?,
        8 => {
            ensure_columns(connection, version, MIGRATION_0008_COLUMNS)?;
            connection
                .execute_batch(MIGRATION_0008_REFUNDS_AND_MTLS)
                .map_err(|error| migration_error(version, error))?;
            connection
                .execute_batch(
                    "CREATE UNIQUE INDEX IF NOT EXISTS idx_fake_provider_credentials_cert_fingerprint \
                       ON fake_provider_credentials(client_certificate_sha256) \
                       WHERE client_certificate_sha256 IS NOT NULL AND status <> 'REVOKED';",
                )
                .map_err(|error| migration_error(version, error))?
        }
        9 => {
            ensure_columns(connection, version, MIGRATION_0009_COLUMNS)?;
            connection
                .execute_batch(MIGRATION_0009_PORTAL_SECURITY)
                .map_err(|error| migration_error(version, error))?
        }
        other => {
            return Err(ApiError::new(
                500,
                "DB_MIGRATION_FAILED",
                format!("unknown migration version {other}"),
            ));
        }
    }
    connection
        .execute(
            "INSERT OR IGNORE INTO fake_schema_version (version) VALUES (?)",
            params![version],
        )
        .map_err(|error| migration_error(version, error))?;
    Ok(())
}

fn ensure_columns(
    connection: &Connection,
    version: i64,
    columns: &[(&str, &str, &str)],
) -> ApiResult<()> {
    for (table, column, definition) in columns {
        let exists = {
            let mut statement = connection
                .prepare(&format!("PRAGMA table_info({table})"))
                .map_err(|error| migration_error(version, error))?;
            let mut rows = statement
                .query(crate::params![])
                .map_err(|error| migration_error(version, error))?;
            let mut found = false;
            while let Some(row) = rows
                .next()
                .map_err(|error| migration_error(version, error))?
            {
                let name: String = row
                    .get(1)
                    .map_err(|error| migration_error(version, error))?;
                if name == *column {
                    found = true;
                    break;
                }
            }
            found
        };
        if !exists {
            connection
                .execute_batch(&format!(
                    "ALTER TABLE {table} ADD COLUMN {column} {definition}"
                ))
                .map_err(|error| migration_error(version, error))?;
        }
    }
    Ok(())
}

fn migration_error(version: i64, error: crate::sql_compat::Error) -> ApiError {
    ApiError::new(
        500,
        "DB_MIGRATION_FAILED",
        format!("Fake Rails schema migration {version} failed: {error}"),
    )
}

/// Convenience helper used by migration tests.
pub fn mark_version(connection: &Connection, version: i64) -> ApiResult<()> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS fake_schema_version (version INTEGER PRIMARY KEY);",
    )?;
    connection.execute(
        "INSERT OR REPLACE INTO fake_schema_version (version) VALUES (?)",
        params![version],
    )?;
    Ok(())
}

/// Small diagnostics row used by readiness tests (kept here so both store targets share shape).
#[must_use]
pub fn readiness_store_json(store_mode: &str, schema_version: i64) -> serde_json::Value {
    serde_json::json!({
        "mode": store_mode,
        "engine": if store_mode == "postgres" { "postgres" } else { "sqlite" },
        "schemaVersion": schema_version,
        "latestSchemaVersion": latest_schema_version(store_mode),
        "supported": matches!(store_mode, "sqlite" | "postgres"),
        "checkedAt": now_iso(),
    })
}

#[allow(dead_code)]
fn _text(value: &str) -> crate::sql_compat::SqlValue {
    text(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::sql_compat::Connection;

    fn temp_path(label: &str) -> String {
        std::env::temp_dir()
            .join(format!(
                "fake-rails-migration-{label}-{}-{}.sqlite",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or_default()
            ))
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn fresh_database_runs_all_migrations_and_reports_latest_version() {
        let mut connection = Connection::open_in_memory().expect("open");
        apply_sqlite_migrations(&mut connection).expect("migrate");
        assert_eq!(
            schema_version(&connection).expect("version"),
            LATEST_SQLITE_VERSION
        );
        let cred: Option<String> = connection
            .query_row(
                "SELECT name FROM sqlite_master WHERE type='table' AND name='fake_provider_credentials'",
                [],
                |r| r.get(0),
            )
            .optional()
            .expect("query");
        assert_eq!(cred.as_deref(), Some("fake_provider_credentials"));
        let idem: Option<String> = connection
            .query_row(
                "SELECT name FROM sqlite_master WHERE type='table' AND name='fake_idempotency_keys'",
                [],
                |r| r.get(0),
            )
            .optional()
            .expect("query");
        assert_eq!(idem.as_deref(), Some("fake_idempotency_keys"));
        for table in ["fake_portal_sessions", "fake_portal_login_attempts"] {
            let found: Option<String> = connection
                .query_row(
                    "SELECT name FROM sqlite_master WHERE type='table' AND name=?",
                    crate::params![table],
                    |r| r.get(0),
                )
                .optional()
                .expect("query");
            assert_eq!(found.as_deref(), Some(table));
        }
        // Running again is a no-op.
        apply_sqlite_migrations(&mut connection).expect("idempotent");
        assert_eq!(
            schema_version(&connection).expect("version"),
            LATEST_SQLITE_VERSION
        );
    }

    #[test]
    fn legacy_v1_transactions_table_upgrades_with_indexes_ordered_after_columns() {
        let mut connection = Connection::open_in_memory().expect("open");
        connection
            .execute_batch(
                "CREATE TABLE fake_transactions (
                    id TEXT PRIMARY KEY,
                    gateway_code TEXT NOT NULL,
                    rail_code TEXT NOT NULL,
                    env TEXT NOT NULL DEFAULT 'SANDBOX',
                    our_reference TEXT NOT NULL,
                    provider_reference TEXT NOT NULL UNIQUE,
                    network_reference TEXT,
                    idempotency_key TEXT,
                    requested_amount_wire TEXT NOT NULL,
                    normalized_amount_lyd TEXT NOT NULL,
                    settled_amount_lyd TEXT,
                    gateway_fee_lyd TEXT NOT NULL DEFAULT '0.0000',
                    currency TEXT NOT NULL DEFAULT 'LYD',
                    collection_mode TEXT NOT NULL,
                    customer_identifier_masked TEXT,
                    expected_otp TEXT,
                    status TEXT NOT NULL,
                    assigned_fail_phase TEXT,
                    assigned_failure_mode TEXT,
                    inquiry_override_status TEXT,
                    return_url TEXT,
                    cancel_url TEXT,
                    webhook_url TEXT,
                    is_seeded_historical INTEGER NOT NULL DEFAULT 0,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                INSERT INTO fake_transactions
                  (id, gateway_code, rail_code, our_reference, provider_reference, requested_amount_wire,
                   normalized_amount_lyd, collection_mode, status, created_at, updated_at)
                VALUES ('legacy-1', 'edfali', 'edfali', 'OLD-1', 'FK-OLD-1', '10.00', '10.0000',
                        'OTP_PULL', 'PAID', '2024-01-01T00:00:00.000Z', '2024-01-01T00:00:00.000Z');",
            )
            .expect("legacy schema");
        apply_sqlite_migrations(&mut connection).expect("upgrade");
        assert_eq!(
            schema_version(&connection).expect("version"),
            LATEST_SQLITE_VERSION
        );
        let row: (String, String) = connection
            .query_row(
                "SELECT account_id, execution_plane FROM fake_transactions WHERE id = 'legacy-1'",
                [],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                        r.get(1)?,
                    ))
                },
            )
            .expect("row");
        assert_eq!(row.1, "SANDBOX");
        let index: Option<String> = connection
            .query_row(
                "SELECT name FROM sqlite_master WHERE type='index' AND name='idx_fake_tx_our_ref'",
                [],
                |r| r.get(0),
            )
            .optional()
            .expect("index");
        assert_eq!(index.as_deref(), Some("idx_fake_tx_our_ref"));
    }

    #[test]
    fn upgrading_a_legacy_store_with_live_plane_backfills_configured_namespace() {
        let path = temp_path("plane-backfill");
        {
            let db =
                Db::open_with_zone_and_plane(&path, crate::clock::BusinessZone::TRIPOLI, "SANDBOX")
                    .expect("sandbox open");
            let now = now_iso();
            let tx = crate::db::Transaction {
                id: crate::db::uuid_v7(),
                gateway_code: "edfali".to_owned(),
                rail_code: "edfali".to_owned(),
                execution_plane: "SANDBOX".to_owned(),
                env: "SANDBOX".to_owned(),
                our_reference: "LEGACY-PLANE-1".to_owned(),
                provider_reference: "FK-LEGACY-PLANE-1".to_owned(),
                network_reference: None,
                idempotency_key: None,
                requested_amount_wire: "10.00".to_owned(),
                normalized_amount_lyd: "10.0000".to_owned(),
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
                created_at: now.clone(),
                updated_at: now,
            };
            crate::db::insert_transaction(&db, &tx).expect("insert");
            // Simulate a pre-namespace (v3) database by removing the version rows above 3 and
            // forcing the plane back to the legacy default.
            db.execute("DELETE FROM fake_schema_version WHERE version > 3", vec![])
                .expect("version downgrade");
            db.execute(
                "UPDATE fake_transactions SET execution_plane = 'SANDBOX'",
                vec![],
            )
            .expect("legacy plane");
        }
        let live = Db::open_with_zone_and_plane(&path, crate::clock::BusinessZone::TRIPOLI, "LIVE")
            .expect("live reopen");
        let row = crate::db::find_transaction_by_id(&live, "LEGACY-PLANE-1")
            .ok()
            .flatten();
        // The helper above matches reference not id; look up by reference instead.
        assert!(row.is_none());
        let found = crate::db::find_transaction_any_in_plane(&live, "LEGACY-PLANE-1", "LIVE")
            .expect("query")
            .expect("legacy row");
        assert_eq!(found.execution_plane, "LIVE");
        assert_eq!(
            live.schema_version().expect("version"),
            LATEST_SQLITE_VERSION
        );
        drop(live);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{path}{suffix}"));
        }
    }

    #[test]
    fn future_schema_version_fails_with_a_clear_error() {
        let mut connection = Connection::open_in_memory().expect("open");
        mark_version(&connection, LATEST_SQLITE_VERSION + 5).expect("mark");
        let error = apply_sqlite_migrations(&mut connection).expect_err("newer schema");
        assert_eq!(error.code, "DB_SCHEMA_UNSUPPORTED");
        assert!(error.message.contains("newer than this binary supports"));
    }

    #[test]
    fn postgres_schema_artifact_covers_the_provider_domain() {
        for table in [
            "fake_rail_scenarios",
            "fake_transactions",
            "fake_provider_credentials",
            "fake_accounts",
            "fake_account_holds",
            "fake_account_movements",
            "fake_merchant_clearing_pools",
            "fake_clearing_entries",
            "fake_idempotency_keys",
            "fake_webhook_deliveries",
            "fake_statements",
            "fake_portal_audit",
        ] {
            assert!(
                POSTGRES_INIT_SQL.contains(&format!("CREATE TABLE IF NOT EXISTS {table}")),
                "missing {table}"
            );
        }
        assert!(POSTGRES_INIT_SQL.contains("execution_plane"));
        assert!(POSTGRES_INIT_SQL.contains("NUMERIC(18,4)"));
        assert!(POSTGRES_REFUNDS_AND_MTLS_SQL.contains("CREATE TABLE IF NOT EXISTS fake_refunds"));
        assert!(POSTGRES_REFUNDS_AND_MTLS_SQL
            .contains("UNIQUE (execution_plane, gateway_code, transaction_id, request_identity)"));
        assert!(POSTGRES_REFUNDS_AND_MTLS_SQL.contains("client_certificate_sha256 TEXT"));
        assert!(POSTGRES_INIT_SQL
            .contains("UNIQUE (scope, endpoint, idempotency_key, execution_plane)"));
        let _ = temp_path("unused");
    }

    #[test]
    fn postgres_portal_session_migration_is_committed_and_versioned() {
        assert_eq!(LATEST_POSTGRES_VERSION, 5);
        assert!(POSTGRES_CREDENTIAL_SCHEMES_SQL
            .contains("DROP CONSTRAINT IF EXISTS fake_provider_credentials_scheme_check"));
        assert!(POSTGRES_CREDENTIAL_SCHEMES_SQL.contains("'TOKEN_ENDPOINT'"));
        assert!(POSTGRES_CREDENTIAL_SCHEMES_SQL.contains("'REQUEST_SIGNATURE'"));
        assert!(POSTGRES_CREDENTIAL_SCHEMES_SQL.contains("'MUTUAL_TLS'"));
        assert!(POSTGRES_PORTAL_SESSIONS_SQL
            .contains("CREATE TABLE IF NOT EXISTS fake_portal_sessions"));
        assert!(POSTGRES_PORTAL_SESSIONS_SQL
            .contains("CREATE TABLE IF NOT EXISTS fake_portal_login_attempts"));
        assert!(POSTGRES_PORTAL_SESSIONS_SQL.contains("csrf_token"));
        assert!(POSTGRES_PORTAL_SESSIONS_SQL.contains("revoked_at"));
        assert!(POSTGRES_PORTAL_SESSIONS_SQL.contains("expires_at"));
        assert!(POSTGRES_REFUNDS_AND_MTLS_SQL.contains("CREATE TABLE IF NOT EXISTS fake_refunds"));
        assert!(POSTGRES_REFUNDS_AND_MTLS_SQL.contains("provider_refund_ref TEXT NOT NULL UNIQUE"));
        assert!(POSTGRES_REFUNDS_AND_MTLS_SQL.contains("client_certificate_sha256"));
        let report = support_report("postgres");
        assert_eq!(report["latestSchemaVersion"], 5);
        assert_eq!(latest_schema_version("postgres"), 5);
        assert_eq!(latest_schema_version("sqlite"), LATEST_SQLITE_VERSION);
    }
}
