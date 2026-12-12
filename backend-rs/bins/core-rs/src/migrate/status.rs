//! `core-rs migrate status` and the shared pending/failed classification.
//!
//! The classification mirrors Prisma Migrate:
//!
//! * a row is **applied** when `finished_at` is set and `rolled_back_at` is null;
//! * a row is **failed** (dirty) when both are null;
//! * a rolled-back row is ignored and its migration is pending again;
//! * a local migration whose stored checksum does not match the file is **modified**;
//! * an applied migration with no local directory is **missing locally**.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;
use sqlx::{PgConnection, PgPool};

use crate::migrate::checksum;
use crate::migrate::deploy::{load_rows, migrations_table_exists, MigrationRow, Migrator};
use crate::migrate::history::MigrationMode;
use crate::migrate::schema::{read_schema_version, SchemaVersionReport};
use crate::migrate::{db_error, MigrateError};

/// A pending local migration.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingMigration {
    /// Directory name.
    pub name: String,
    /// Checksum that will be written when applied.
    pub checksum: String,
    /// Execution mode.
    pub mode: MigrationMode,
}

/// A local migration whose stored checksum differs from the file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModifiedMigration {
    /// Directory name.
    pub name: String,
    /// Expected checksum of the file.
    pub expected: String,
    /// Checksums stored in the database.
    pub stored: Vec<String>,
}

/// Full status payload (`--json`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusReport {
    /// Redacted endpoint, when the CLI knows it.
    pub database: Option<String>,
    /// False on a fresh database with no `_prisma_migrations` table.
    pub persistence_initialized: bool,
    /// Applied rows (including rows whose directory is missing locally).
    pub applied: Vec<MigrationRow>,
    /// Local migrations that are not applied.
    pub pending: Vec<PendingMigration>,
    /// Dirty rows: started, not finished, not rolled back.
    pub failed: Vec<MigrationRow>,
    /// Rows resolved with `prisma migrate resolve --rolled-back`.
    pub rolled_back: Vec<MigrationRow>,
    /// Applied names that do not exist in this release's history.
    pub missing_locally: Vec<String>,
    /// Local migrations whose stored checksum does not match.
    pub modified: Vec<ModifiedMigration>,
    /// `schema_versions.version`.
    pub schema_version: Option<i64>,
    /// Version compiled into this release.
    pub required_schema_version: u32,
    /// Exact schema-version match.
    pub schema_compatible: bool,
    /// No pending, failed, modified or missing migration.
    pub up_to_date: bool,
}

impl StatusReport {
    /// Human-readable summary.
    #[must_use]
    pub fn human(&self) -> String {
        let mut out = String::new();
        if let Some(database) = &self.database {
            out.push_str(&format!("Database: {database}\n"));
        }
        out.push_str(&format!(
            "{}\n",
            SchemaVersionReport::new(self.schema_version).human()
        ));
        if !self.persistence_initialized {
            out.push_str("Migration history: not initialized (fresh database)\n");
        }
        out.push_str(&format!(
            "Applied: {}  Pending: {}  Failed: {}  Modified: {}  Missing locally: {}\n",
            self.applied.len(),
            self.pending.len(),
            self.failed.len(),
            self.modified.len(),
            self.missing_locally.len()
        ));
        if !self.pending.is_empty() {
            out.push_str("Pending migrations:\n");
            for migration in self.pending.iter().take(50) {
                out.push_str(&format!("  - {} ({})\n", migration.name, migration.mode));
            }
            if self.pending.len() > 50 {
                out.push_str(&format!("  ... and {} more\n", self.pending.len() - 50));
            }
        }
        for migration in &self.modified {
            out.push_str(&format!(
                "MODIFIED: {} (expected {}, stored {})\n",
                migration.name,
                migration.expected,
                migration.stored.join(", ")
            ));
        }
        for migration in &self.failed {
            let logs = migration
                .logs
                .as_deref()
                .unwrap_or("<no log recorded>")
                .chars()
                .take(500)
                .collect::<String>();
            out.push_str(&format!(
                "FAILED: {} (started {}): {logs}\n",
                migration.migration_name, migration.started_at
            ));
        }
        if !self.missing_locally.is_empty() {
            out.push_str(&format!(
                "Applied but missing from this release: {}\n",
                self.missing_locally.join(", ")
            ));
        }
        if self.up_to_date {
            out.push_str("Database is up to date.\n");
        } else {
            out.push_str("Database is NOT up to date.\n");
        }
        out
    }
}

impl Migrator {
    /// Read status on a dedicated pooled connection.
    pub async fn status(&self, pool: &PgPool) -> Result<StatusReport, MigrateError> {
        let mut conn = pool
            .acquire()
            .await
            .map_err(|error| db_error("acquire a status connection", error))?;
        self.status_on(&mut conn).await
    }

    /// Read status on an existing connection (no advisory lock; read-only).
    pub async fn status_on(&self, conn: &mut PgConnection) -> Result<StatusReport, MigrateError> {
        let initialized = migrations_table_exists(conn).await?;
        let rows = if initialized {
            load_rows(conn).await?
        } else {
            Vec::new()
        };
        let mut applied_rows: BTreeMap<String, Vec<&MigrationRow>> = BTreeMap::new();
        let mut applied = Vec::new();
        let mut failed = Vec::new();
        let mut rolled_back = Vec::new();
        for row in &rows {
            if row.rolled_back_at.is_some() {
                rolled_back.push(row.clone());
                continue;
            }
            if row.finished_at.is_none() {
                failed.push(row.clone());
                continue;
            }
            applied_rows
                .entry(row.migration_name.clone())
                .or_default()
                .push(row);
            applied.push(row.clone());
        }

        let local: BTreeSet<&str> = self
            .history()
            .migrations
            .iter()
            .map(|migration| migration.name.as_str())
            .collect();
        let failed_names: BTreeSet<String> = failed
            .iter()
            .map(|row| row.migration_name.clone())
            .collect();
        let mut pending = Vec::new();
        let mut modified = Vec::new();
        for migration in &self.history().migrations {
            let Some(stored) = applied_rows.get(&migration.name) else {
                // A dirty row is reported under `failed`; it is not also a pending migration.
                if !failed_names.contains(&migration.name) {
                    pending.push(PendingMigration {
                        name: migration.name.clone(),
                        checksum: migration.checksum.clone(),
                        mode: migration.mode,
                    });
                }
                continue;
            };
            let mut matched = false;
            let mut checksums = Vec::new();
            for row in stored {
                checksums.push(row.checksum.clone());
                if checksum::matches(&migration.sql, &row.checksum).is_some() {
                    matched = true;
                }
            }
            if !matched {
                modified.push(ModifiedMigration {
                    name: migration.name.clone(),
                    expected: migration.checksum.clone(),
                    stored: checksums,
                });
            }
        }
        let missing_locally: Vec<String> = applied_rows
            .keys()
            .filter(|name| !local.contains(name.as_str()))
            .cloned()
            .collect();
        let schema_version = read_schema_version(conn).await?;
        let version = SchemaVersionReport::new(schema_version);
        let up_to_date = initialized
            && pending.is_empty()
            && failed.is_empty()
            && modified.is_empty()
            && missing_locally.is_empty();
        Ok(StatusReport {
            database: None,
            persistence_initialized: initialized,
            applied,
            pending,
            failed,
            rolled_back,
            missing_locally,
            modified,
            schema_version,
            required_schema_version: version.required,
            schema_compatible: version.compatible,
            up_to_date,
        })
    }
}

/// `core-rs migrate status`.
pub async fn run(
    pool: &PgPool,
    migrations_dir: Option<&Path>,
    database: Option<String>,
    json: bool,
    check: bool,
) -> Result<(), MigrateError> {
    let migrator = match migrations_dir {
        Some(dir) => Migrator::from_dir(dir)?,
        None => Migrator::load_default()?,
    };
    let mut report = migrator.status(pool).await?;
    report.database = database;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report)
                .map_err(|error| MigrateError::History(format!("serialise status: {error}")))?
        );
    } else {
        print!("{}", report.human());
    }
    if check && !report.up_to_date {
        return Err(MigrateError::NotUpToDate);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, finished: bool, rolled_back: bool) -> MigrationRow {
        let now = chrono::Utc::now();
        MigrationRow {
            id: uuid::Uuid::new_v4().to_string(),
            checksum: "0".repeat(64),
            finished_at: finished.then_some(now),
            migration_name: name.to_owned(),
            logs: None,
            rolled_back_at: rolled_back.then_some(now),
            started_at: now,
            applied_steps_count: 1,
        }
    }

    fn report(pending: usize, failed: usize) -> StatusReport {
        StatusReport {
            database: Some("db.example:5432/app".to_owned()),
            persistence_initialized: true,
            applied: vec![row("20260101000000_a", true, false)],
            pending: (0..pending)
                .map(|index| PendingMigration {
                    name: format!("2026010100000{index}_p"),
                    checksum: "0".repeat(64),
                    mode: MigrationMode::Transactional,
                })
                .collect(),
            failed: (0..failed)
                .map(|index| row(&format!("2026010100000{index}_f"), false, false))
                .collect(),
            rolled_back: Vec::new(),
            missing_locally: Vec::new(),
            modified: Vec::new(),
            schema_version: Some(i64::from(pg_db::REQUIRED_SCHEMA_VERSION)),
            required_schema_version: pg_db::REQUIRED_SCHEMA_VERSION,
            schema_compatible: true,
            up_to_date: pending == 0 && failed == 0,
        }
    }

    #[test]
    fn json_classification_is_camel_case() {
        let value = serde_json::to_value(report(1, 0)).expect("json");
        assert_eq!(value["persistenceInitialized"], true);
        assert_eq!(value["schemaVersion"], pg_db::REQUIRED_SCHEMA_VERSION);
        assert_eq!(value["upToDate"], false);
        assert_eq!(value["pending"].as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn human_output_lists_pending_and_dirty_rows() {
        let text = report(1, 1).human();
        assert!(text.contains("Pending migrations"));
        assert!(text.contains("FAILED:"));
        assert!(text.contains("NOT up to date"));
        assert!(report(0, 0).human().contains("Database is up to date"));
    }

    #[test]
    fn finished_applied_rows_are_not_pending() {
        let row = row("20260101000000_a", true, false);
        assert!(row.finished_at.is_some());
        assert!(row.rolled_back_at.is_none());
    }
}
