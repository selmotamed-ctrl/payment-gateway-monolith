//! Database schema version (S-DB-01 groundwork).
//!
//! `schema_versions` is a singleton row owned by the migrations; the TypeScript
//! `ensureSchemaVersion` requires an exact match with `REQUIRED_SCHEMA_VERSION`. The Rust migrator
//! reads the same row for `migrate status`, `migrate deploy` warnings and `schema version`.

#![forbid(unsafe_code)]

use serde::Serialize;
use sqlx::{PgConnection, PgPool};

use crate::migrate::{db_error, MigrateError};

/// Read `schema_versions.version` (`id = 1`), or `None` when the table is absent.
pub async fn read_schema_version(conn: &mut PgConnection) -> Result<Option<i64>, MigrateError> {
    let exists: bool = sqlx::query_scalar("SELECT to_regclass('schema_versions') IS NOT NULL")
        .fetch_one(&mut *conn)
        .await
        .map_err(|error| db_error("read schema_versions", error))?;
    if !exists {
        return Ok(None);
    }
    let version: Option<i32> =
        sqlx::query_scalar("SELECT version FROM schema_versions WHERE id = 1")
            .fetch_optional(&mut *conn)
            .await
            .map_err(|error| db_error("read schema_versions.version", error))?;
    Ok(version.map(i64::from))
}

/// Version comparison used by the CLI and status JSON.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaVersionReport {
    /// Value in the database, `null` when the row/table is missing.
    pub current: Option<i64>,
    /// `pg_db::REQUIRED_SCHEMA_VERSION` compiled into this release.
    pub required: u32,
    /// True only for an exact match, like `ensureSchemaVersion`.
    pub compatible: bool,
}

impl SchemaVersionReport {
    /// Build the comparison for a database value.
    #[must_use]
    pub fn new(current: Option<i64>) -> Self {
        let required = pg_db::REQUIRED_SCHEMA_VERSION;
        Self {
            current,
            required,
            compatible: current == Some(i64::from(required)),
        }
    }

    /// Human-readable summary.
    #[must_use]
    pub fn human(&self) -> String {
        match self.current {
            Some(current) if self.compatible => {
                format!("Schema version: {current} (required {})", self.required)
            }
            Some(current) => format!(
                "Schema version: {current} (required {} - incompatible)",
                self.required
            ),
            None => format!(
                "Schema version: missing (required {}; the database is not migrated)",
                self.required
            ),
        }
    }
}

/// `core-rs schema version`.
pub async fn run_version(pool: &PgPool, json: bool) -> Result<(), MigrateError> {
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| db_error("acquire a connection", error))?;
    let version = read_schema_version(&mut conn).await?;
    let report = SchemaVersionReport::new(version);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|error| MigrateError::History(
                format!("serialise schema version: {error}")
            ))?
        );
    } else {
        println!("{}", report.human());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compatibility_is_exact_like_the_typescript_gate() {
        let report = SchemaVersionReport::new(Some(i64::from(pg_db::REQUIRED_SCHEMA_VERSION)));
        assert!(report.compatible);
        let older = SchemaVersionReport::new(Some(i64::from(pg_db::REQUIRED_SCHEMA_VERSION) - 1));
        assert!(!older.compatible);
        assert!(older.human().contains("incompatible"));
        let missing = SchemaVersionReport::new(None);
        assert!(!missing.compatible);
        assert!(missing.human().contains("not migrated"));
    }

    #[test]
    fn json_uses_camel_case_and_null_for_missing() {
        let value = serde_json::to_value(SchemaVersionReport::new(None)).expect("json");
        assert_eq!(value["current"], serde_json::Value::Null);
        assert_eq!(value["required"], pg_db::REQUIRED_SCHEMA_VERSION);
        assert_eq!(value["compatible"], false);
    }
}
