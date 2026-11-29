//! Schema-version boot gate (S-DB-01).
//!
//! Both cores refuse to start unless `schema_versions.version` is inside the range this release
//! declares: `[REQUIRED_SCHEMA_VERSION - 1, REQUIRED_SCHEMA_VERSION]`. The N-1 lower bound is the
//! rolling-deploy window: a new binary may run against the previous schema while migrations are
//! being applied, but never against an older (or a newer, unknown) one.
//!
//! The failure message is part of the contract:
//!
//! ```text
//! SCHEMA_VERSION_INCOMPATIBLE have=45 need=[46,47]
//! ```
//!
//! A missing table or row reports `have=missing`. The check is a plain read so it can run in a CLI
//! or a test without a server.

#![forbid(unsafe_code)]

use sqlx::PgPool;

use crate::error::DbError;

/// The lower bound of the release window (N-1 compatibility).
pub const REQUIRED_SCHEMA_MIN: u32 = crate::REQUIRED_SCHEMA_VERSION - 1;

/// The upper bound of the release window (the schema this release ships).
pub const REQUIRED_SCHEMA_MAX: u32 = crate::REQUIRED_SCHEMA_VERSION;

/// Exact failure of the boot gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaVersionIncompatible {
    /// `schema_versions.version`, or `None` when the table/row is missing.
    pub have: Option<i64>,
}

impl SchemaVersionIncompatible {
    /// The stable machine line (`SCHEMA_VERSION_INCOMPATIBLE have=X need=[A,B]`).
    #[must_use]
    pub fn message(&self) -> String {
        format!(
            "SCHEMA_VERSION_INCOMPATIBLE have={} need=[{},{}]",
            match self.have {
                Some(version) => version.to_string(),
                None => "missing".to_owned(),
            },
            REQUIRED_SCHEMA_MIN,
            REQUIRED_SCHEMA_MAX
        )
    }
}

impl std::fmt::Display for SchemaVersionIncompatible {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for SchemaVersionIncompatible {}

/// Why the boot gate could not pass.
#[derive(Debug, thiserror::Error)]
pub enum SchemaGateError {
    /// The database could not be read.
    #[error("database: {0}")]
    Database(#[from] DbError),
    /// The version is outside the release window.
    #[error("{0}")]
    Incompatible(#[from] SchemaVersionIncompatible),
}

impl SchemaGateError {
    /// The stable machine code (`SCHEMA_VERSION_INCOMPATIBLE` or `SERVER_ERROR`).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Incompatible(_) => "SCHEMA_VERSION_INCOMPATIBLE",
            Self::Database(_) => "SERVER_ERROR",
        }
    }
}

/// Pure range decision, shared by the binary and the tests.
///
/// # Errors
/// Returns [`SchemaVersionIncompatible`] when `current` is outside
/// `[REQUIRED_SCHEMA_MIN, REQUIRED_SCHEMA_MAX]`.
pub fn check_schema_version(current: Option<i64>) -> Result<i64, SchemaVersionIncompatible> {
    match current {
        Some(version)
            if version >= i64::from(REQUIRED_SCHEMA_MIN)
                && version <= i64::from(REQUIRED_SCHEMA_MAX) =>
        {
            Ok(version)
        }
        other => Err(SchemaVersionIncompatible { have: other }),
    }
}

/// Read `schema_versions.version` (`id = 1`), or `None` when the table/row is absent.
///
/// # Errors
/// Returns [`DbError`] when the query itself fails.
pub async fn read_schema_version(pool: &PgPool) -> Result<Option<i64>, DbError> {
    let exists: bool = sqlx::query_scalar("SELECT to_regclass('schema_versions') IS NOT NULL")
        .fetch_one(pool)
        .await?;
    if !exists {
        return Ok(None);
    }
    let version: Option<i32> =
        sqlx::query_scalar("SELECT version FROM schema_versions WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    Ok(version.map(i64::from))
}

/// The boot gate: refuse to serve a database outside the release window.
///
/// # Errors
/// Returns [`SchemaGateError::Incompatible`] with the exact
/// `SCHEMA_VERSION_INCOMPATIBLE have=X need=[A,B]` message, or
/// [`SchemaGateError::Database`] when `schema_versions` cannot be read.
pub async fn assert_schema_compatible(pool: &PgPool) -> Result<i64, SchemaGateError> {
    let current = read_schema_version(pool).await?;
    Ok(check_schema_version(current)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;
    use std::time::Duration;

    #[test]
    fn the_release_window_is_n_minus_one() {
        assert_eq!(REQUIRED_SCHEMA_MAX, crate::REQUIRED_SCHEMA_VERSION);
        assert_eq!(REQUIRED_SCHEMA_MIN + 1, REQUIRED_SCHEMA_MAX);
    }

    #[test]
    fn versions_inside_the_window_pass() {
        assert_eq!(
            check_schema_version(Some(i64::from(REQUIRED_SCHEMA_MIN))).expect("min"),
            i64::from(REQUIRED_SCHEMA_MIN)
        );
        assert_eq!(
            check_schema_version(Some(i64::from(REQUIRED_SCHEMA_MAX))).expect("max"),
            i64::from(REQUIRED_SCHEMA_MAX)
        );
    }

    #[test]
    fn older_and_newer_versions_fail_with_the_exact_message() {
        let older = check_schema_version(Some(i64::from(REQUIRED_SCHEMA_MIN) - 1))
            .expect_err("older must fail");
        assert_eq!(
            older.message(),
            format!(
                "SCHEMA_VERSION_INCOMPATIBLE have={} need=[{},{}]",
                REQUIRED_SCHEMA_MIN - 1,
                REQUIRED_SCHEMA_MIN,
                REQUIRED_SCHEMA_MAX
            )
        );
        assert_eq!(older.message(), older.to_string());

        let newer = check_schema_version(Some(i64::from(REQUIRED_SCHEMA_MAX) + 1))
            .expect_err("newer must fail");
        assert!(newer
            .message()
            .starts_with("SCHEMA_VERSION_INCOMPATIBLE have="));
    }

    #[test]
    fn a_missing_table_or_row_reports_missing() {
        let error = check_schema_version(None).expect_err("missing must fail");
        assert_eq!(
            error.message(),
            format!(
                "SCHEMA_VERSION_INCOMPATIBLE have=missing need=[{},{}]",
                REQUIRED_SCHEMA_MIN, REQUIRED_SCHEMA_MAX
            )
        );
        assert_eq!(
            SchemaGateError::from(error).code(),
            "SCHEMA_VERSION_INCOMPATIBLE"
        );
    }

    /// DB-gated: reads the real `schema_versions` row and checks the gate accepts it.
    ///
    /// Set `SCHEMA_GATE_DB_TESTS=1` (and optionally `DATABASE_URL`) to run it. Without a
    /// reachable database the test prints `SKIP:` and passes.
    #[tokio::test]
    async fn the_live_database_passes_the_gate() {
        if std::env::var("SCHEMA_GATE_DB_TESTS").ok().as_deref() != Some("1") {
            println!("SKIP: SCHEMA_GATE_DB_TESTS is not 1");
            return;
        }
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
            "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test".to_owned()
        });
        let pool = match PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(2))
            .connect(&url)
            .await
        {
            Ok(pool) => pool,
            Err(error) => {
                println!("SKIP: database is unreachable ({error})");
                return;
            }
        };
        let current = read_schema_version(&pool).await.expect("read version");
        println!("schema_versions.version = {current:?}");
        match assert_schema_compatible(&pool).await {
            Ok(version) => assert!(version >= i64::from(REQUIRED_SCHEMA_MIN)),
            Err(SchemaGateError::Incompatible(error)) => {
                panic!("the test database is outside the release window: {error}")
            }
            Err(error) => panic!("schema gate failed to read the database: {error}"),
        }
    }
}
