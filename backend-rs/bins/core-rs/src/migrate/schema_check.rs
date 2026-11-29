//! `core-rs schema check-sql-objects` (GAP-076 / S-DB-13) and the introspection placeholder.
//!
//! Prisma cannot represent composite tenant foreign keys, partial/trigram/BRIN indexes, SQL
//! defaults and the `schema_versions` table. The TypeScript guard compares `prisma migrate diff`
//! against a reviewed name allowlist; the Rust guard fingerprints the installed definitions so a
//! **changed definition with the same name** is detected too:
//!
//! | Kind | Fingerprint |
//! | :--- | :--- |
//! | `INDEX` | `md5(pg_get_indexdef(oid))` |
//! | `CONSTRAINT` | `md5(pg_get_constraintdef(oid, true))` |
//! | `TRIGGER` | `md5(pg_get_triggerdef(oid, true))` |
//! | `FUNCTION` | `md5(pg_get_functiondef(oid))` |
//! | `DEFAULT` | `md5(pg_get_expr(adbin, adrelid))` |
//! | `TABLE` | `md5` of the ordered column/type/nullability list |
//! | `VIEW` / `TYPE` | presence (no stable definition function) |
//!
//! Every reviewed entry carries an md5 fingerprint recorded at P10-T01 (the file started as a
//! copy of the TypeScript name-only allowlist). An entry without a fingerprint is reported as
//! unfingerprinted: a warning by default, a failure with `--require-fingerprints`. `--write`
//! refreshes the installed fingerprints for review; it never runs as part of a check.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool, Row};

use crate::migrate::history::MigrationHistory;
use crate::migrate::{db_error, MigrateError};

/// One reviewed SQL-only object.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SqlObject {
    /// `CONSTRAINT`, `INDEX`, `TABLE`, `DEFAULT`, `TRIGGER`, `FUNCTION`, `VIEW` or `TYPE`.
    pub kind: String,
    /// Constraint/index/trigger/function name, `table.column` for a default, or object name.
    pub name: String,
    /// Installed definition digest, when reviewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
}

/// The reviewed allowlist.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SqlObjectAllowlist {
    /// Format version.
    #[serde(default)]
    pub version: u32,
    /// Purpose of the file.
    #[serde(default)]
    pub description: String,
    /// Reviewed objects.
    #[serde(default)]
    pub objects: Vec<SqlObject>,
}

impl SqlObjectAllowlist {
    /// Read and parse the allowlist (the TypeScript file is accepted unchanged).
    pub fn load(path: &Path) -> Result<Self, MigrateError> {
        let text = std::fs::read_to_string(path).map_err(|error| {
            MigrateError::Precondition(format!(
                "SQL_OBJECT_ALLOWLIST_MISSING: cannot read {}: {error}",
                path.display()
            ))
        })?;
        serde_json::from_str(&text).map_err(|error| {
            MigrateError::Precondition(format!(
                "SQL_OBJECT_ALLOWLIST_INVALID: {} is not valid JSON: {error}",
                path.display()
            ))
        })
    }
}

/// One changed definition.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlObjectDrift {
    /// Object kind.
    pub kind: String,
    /// Object name.
    pub name: String,
    /// Reviewed digest.
    pub expected: Option<String>,
    /// Installed digest.
    pub actual: Option<String>,
}

/// Check result (`--json`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlObjectReport {
    /// No missing object, no drift and (with `--require-fingerprints`) no unfingerprinted entry.
    pub ok: bool,
    /// Allowlist path used.
    pub allowlist: String,
    /// Schema inspected.
    pub schema: String,
    /// Reviewed objects checked.
    pub checked: usize,
    /// Objects in the allowlist that are absent from the database.
    pub missing: Vec<String>,
    /// Objects whose definition changed.
    pub drift: Vec<SqlObjectDrift>,
    /// Drifted objects whose fingerprint `--write` recorded for review.
    pub drift_reviewed: usize,
    /// Objects that exist but have no reviewed fingerprint.
    pub unfingerprinted: Vec<String>,
    /// Fingerprints written by `--write`.
    pub fingerprints_written: usize,
}

/// The default reviewed allowlist next to the shipped migrations.
#[must_use]
pub fn default_allowlist_path() -> PathBuf {
    MigrationHistory::default_dir()
        .parent()
        .map(|parent| parent.join("sql-only-objects.allowlist.json"))
        .unwrap_or_else(|| PathBuf::from("sql-only-objects.allowlist.json"))
}

/// `core-rs schema check-sql-objects`.
pub async fn run(
    pool: &PgPool,
    allowlist_path: Option<&Path>,
    write: bool,
    require_fingerprints: bool,
    json: bool,
) -> Result<(), MigrateError> {
    let path = allowlist_path
        .map(Path::to_path_buf)
        .unwrap_or_else(default_allowlist_path);
    let mut allowlist = SqlObjectAllowlist::load(&path)?;
    let mut conn = pool
        .acquire()
        .await
        .map_err(|error| db_error("acquire a schema-check connection", error))?;
    let schema: Option<String> = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(&mut *conn)
        .await
        .map_err(|error| db_error("read the current schema", error))?;
    let schema = schema.ok_or_else(|| {
        MigrateError::Precondition(
            "DATABASE_SCHEMA_MISSING: current_schema() is null; set a valid search_path".to_owned(),
        )
    })?;

    let mut found: HashMap<String, Option<String>> = HashMap::new();
    for kind in required_kinds(&allowlist) {
        let definitions = load_definitions(&mut conn, &schema, &kind).await?;
        for (name, fingerprint) in definitions {
            found.insert(key(&kind, &name), fingerprint);
        }
    }

    let (missing, drift, unfingerprinted) = compare(&allowlist, &found);
    let drift_reviewed = if write { drift.len() } else { 0 };
    let mut fingerprints_written = 0_usize;
    let unfingerprinted = if write {
        if !missing.is_empty() {
            return Err(MigrateError::CheckFailed {
                detail: format!(
                    "cannot write fingerprints while objects are missing: {}",
                    missing.join(", ")
                ),
            });
        }
        for object in &mut allowlist.objects {
            let object_key = key(&object.kind, &object.name);
            if let Some(Some(actual)) = found.get(&object_key) {
                object.fingerprint = Some(actual.clone());
                fingerprints_written += 1;
            }
        }
        let text = serde_json::to_string_pretty(&allowlist).map_err(|error| {
            MigrateError::Precondition(format!("SQL_OBJECT_ALLOWLIST_WRITE_FAILED: {error}"))
        })?;
        std::fs::write(&path, format!("{text}\n")).map_err(|error| {
            MigrateError::Precondition(format!(
                "SQL_OBJECT_ALLOWLIST_WRITE_FAILED: cannot write {}: {error}",
                path.display()
            ))
        })?;
        // Recompute after writing: an object whose fingerprint was just recorded is no longer
        // unfingerprinted. Presence-only objects (VIEW/TYPE) stay in the list.
        allowlist
            .objects
            .iter()
            .filter(|object| object.fingerprint.is_none())
            .map(|object| key(&object.kind, &object.name))
            .collect::<Vec<_>>()
    } else {
        unfingerprinted
    };

    let ok = check_ok(
        &missing,
        drift.len(),
        &unfingerprinted,
        write,
        require_fingerprints,
    );
    let report = SqlObjectReport {
        ok,
        allowlist: path.display().to_string(),
        schema,
        checked: allowlist.objects.len(),
        missing,
        drift,
        drift_reviewed,
        unfingerprinted,
        fingerprints_written,
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|error| MigrateError::Precondition(
                format!("serialise report: {error}")
            ))?
        );
    } else {
        println!(
            "SQL-only objects: {} checked, {} missing, {} drifted, {} unfingerprinted{}",
            report.checked,
            report.missing.len(),
            report.drift.len(),
            report.unfingerprinted.len(),
            if write {
                format!(", {} fingerprints written", report.fingerprints_written)
            } else {
                String::new()
            }
        );
        for object in &report.missing {
            println!("  MISSING {object}");
        }
        for object in &report.drift {
            println!(
                "  {} {}:{} expected {} actual {}",
                if write { "REVIEWED" } else { "DRIFT" },
                object.kind,
                object.name,
                object.expected.as_deref().unwrap_or("<none>"),
                object.actual.as_deref().unwrap_or("<none>")
            );
        }
        for object in &report.unfingerprinted {
            println!("  UNFINGERPRINTED {object}");
        }
    }
    if !ok {
        return Err(MigrateError::CheckFailed {
            detail: format!(
                "{} missing, {} drifted, {} unfingerprinted",
                report.missing.len(),
                report.drift.len(),
                report.unfingerprinted.len()
            ),
        });
    }
    Ok(())
}

/// `core-rs schema codegen` is P10-T02 introspection work.
pub fn codegen() -> Result<(), MigrateError> {
    Err(MigrateError::Precondition(
        "SCHEMA_CODEGEN_NOT_IMPLEMENTED: introspection codegen (P10-T02) is not ported yet; generated types in pg-types remain the source until then"
            .to_owned(),
    ))
}

fn key(kind: &str, name: &str) -> String {
    format!("{}:{name}", kind.to_ascii_uppercase())
}

fn required_kinds(allowlist: &SqlObjectAllowlist) -> Vec<String> {
    let mut kinds: Vec<String> = allowlist
        .objects
        .iter()
        .map(|object| object.kind.to_ascii_uppercase())
        .collect();
    kinds.sort_unstable();
    kinds.dedup();
    kinds
}

/// The pass/fail rule. `--write` records drifted and previously unfingerprinted definitions for
/// review, so those two findings are accepted in that mode; a missing object always fails.
fn check_ok(
    missing: &[String],
    drift: usize,
    unfingerprinted: &[String],
    write: bool,
    require_fingerprints: bool,
) -> bool {
    missing.is_empty()
        && (write || drift == 0)
        && (!require_fingerprints || write || unfingerprinted.is_empty())
}

fn compare(
    allowlist: &SqlObjectAllowlist,
    found: &HashMap<String, Option<String>>,
) -> (Vec<String>, Vec<SqlObjectDrift>, Vec<String>) {
    let mut missing = Vec::new();
    let mut drift = Vec::new();
    let mut unfingerprinted = Vec::new();
    for object in &allowlist.objects {
        let object_key = key(&object.kind, &object.name);
        let Some(actual) = found.get(&object_key) else {
            missing.push(object_key);
            continue;
        };
        match (&object.fingerprint, actual) {
            (Some(expected), Some(actual)) if expected == actual => {}
            (Some(expected), actual) => drift.push(SqlObjectDrift {
                kind: object.kind.to_ascii_uppercase(),
                name: object.name.clone(),
                expected: Some(expected.clone()),
                actual: actual.as_ref().cloned(),
            }),
            (None, _) => unfingerprinted.push(object_key),
        }
    }
    (missing, drift, unfingerprinted)
}

async fn load_definitions(
    conn: &mut PgConnection,
    schema: &str,
    kind: &str,
) -> Result<Vec<(String, Option<String>)>, MigrateError> {
    let sql = match kind {
        "CONSTRAINT" => {
            "SELECT c.conname AS name, md5(pg_get_constraintdef(c.oid, true)) AS fingerprint
               FROM pg_constraint c
               JOIN pg_namespace n ON n.oid = c.connamespace
              WHERE n.nspname = $1"
        }
        "INDEX" => {
            "SELECT c.relname AS name, md5(pg_get_indexdef(c.oid)) AS fingerprint
               FROM pg_class c
               JOIN pg_namespace n ON n.oid = c.relnamespace
              WHERE n.nspname = $1 AND c.relkind IN ('i', 'I')"
        }
        "TABLE" => {
            "SELECT c.relname AS name,
                    md5(string_agg(a.attname || ':' || format_type(a.atttypid, a.atttypmod) || ':' || a.attnotnull::text, ',' ORDER BY a.attnum)) AS fingerprint
               FROM pg_class c
               JOIN pg_namespace n ON n.oid = c.relnamespace
               JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
              WHERE n.nspname = $1 AND c.relkind IN ('r', 'p')
              GROUP BY c.relname"
        }
        "DEFAULT" => {
            "SELECT c.relname || '.' || a.attname AS name,
                    md5(pg_get_expr(d.adbin, d.adrelid)) AS fingerprint
               FROM pg_attrdef d
               JOIN pg_class c ON c.oid = d.adrelid
               JOIN pg_namespace n ON n.oid = c.relnamespace
               JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = d.adnum
              WHERE n.nspname = $1"
        }
        "TRIGGER" => {
            "SELECT t.tgname AS name, md5(pg_get_triggerdef(t.oid, true)) AS fingerprint
               FROM pg_trigger t
               JOIN pg_class c ON c.oid = t.tgrelid
               JOIN pg_namespace n ON n.oid = c.relnamespace
              WHERE n.nspname = $1 AND NOT t.tgisinternal"
        }
        "FUNCTION" => {
            "SELECT p.proname || '(' || pg_get_function_identity_arguments(p.oid) || ')' AS name,
                    md5(pg_get_functiondef(p.oid)) AS fingerprint
               FROM pg_proc p
               JOIN pg_namespace n ON n.oid = p.pronamespace
              WHERE n.nspname = $1"
        }
        "VIEW" => {
            "SELECT c.relname AS name, NULL::text AS fingerprint
               FROM pg_class c
               JOIN pg_namespace n ON n.oid = c.relnamespace
              WHERE n.nspname = $1 AND c.relkind IN ('v', 'm')"
        }
        "TYPE" => {
            "SELECT t.typname AS name,
                    CASE WHEN t.typtype = 'e'
                         THEN md5(string_agg(e.enumlabel, ',' ORDER BY e.enumsortorder))
                         ELSE NULL::text
                    END AS fingerprint
               FROM pg_type t
               JOIN pg_namespace n ON n.oid = t.typnamespace
               LEFT JOIN pg_enum e ON e.enumtypid = t.oid
              WHERE n.nspname = $1 AND t.typtype IN ('e', 'd')
              GROUP BY t.typname, t.typtype"
        }
        other => {
            return Err(MigrateError::Precondition(format!(
                "SQL_OBJECT_KIND_UNSUPPORTED: {other:?} (supported: CONSTRAINT, INDEX, TABLE, DEFAULT, TRIGGER, FUNCTION, VIEW, TYPE)"
            )))
        }
    };
    let rows = sqlx::query(sql)
        .bind(schema)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| db_error(&format!("inspect SQL-only {kind} objects"), error))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let name: String = row
            .try_get("name")
            .map_err(|error| db_error("decode SQL-only object name", error))?;
        let fingerprint: Option<String> = row
            .try_get("fingerprint")
            .map_err(|error| db_error("decode SQL-only object fingerprint", error))?;
        out.push((name, fingerprint));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowlist() -> SqlObjectAllowlist {
        SqlObjectAllowlist::load(&default_allowlist_path()).expect("shipped allowlist")
    }

    #[test]
    fn the_reviewed_allowlist_parses_with_fingerprints() {
        let allowlist = allowlist();
        assert_eq!(allowlist.objects.len(), 57);
        assert!(allowlist
            .objects
            .iter()
            .any(|object| object.kind == "TABLE" && object.name == "schema_versions"));
        assert!(
            allowlist.objects.iter().all(|object| {
                object.fingerprint.as_deref().is_some_and(|fingerprint| {
                    fingerprint.len() == 32
                        && fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
            }),
            "the reviewed inventory records an md5 fingerprint for every object"
        );
        let kinds = required_kinds(&allowlist);
        assert!(kinds.contains(&"DEFAULT".to_owned()));
        assert!(kinds.contains(&"CONSTRAINT".to_owned()));
    }

    #[test]
    fn compare_detects_missing_changed_and_unfingerprinted() {
        let allowlist = SqlObjectAllowlist {
            version: 1,
            description: String::new(),
            objects: vec![
                SqlObject {
                    kind: "INDEX".to_owned(),
                    name: "a".to_owned(),
                    fingerprint: Some("111".to_owned()),
                },
                SqlObject {
                    kind: "INDEX".to_owned(),
                    name: "b".to_owned(),
                    fingerprint: Some("222".to_owned()),
                },
                SqlObject {
                    kind: "TABLE".to_owned(),
                    name: "c".to_owned(),
                    fingerprint: None,
                },
                SqlObject {
                    kind: "CONSTRAINT".to_owned(),
                    name: "d".to_owned(),
                    fingerprint: None,
                },
            ],
        };
        let mut found = HashMap::new();
        found.insert(key("INDEX", "a"), Some("111".to_owned()));
        found.insert(key("INDEX", "b"), Some("999".to_owned()));
        found.insert(key("TABLE", "c"), Some("333".to_owned()));
        let (missing, drift, unfingerprinted) = compare(&allowlist, &found);
        assert_eq!(missing, vec!["CONSTRAINT:d"]);
        assert_eq!(drift.len(), 1);
        assert_eq!(drift[0].name, "b");
        assert_eq!(unfingerprinted, vec!["TABLE:c"]);
    }

    #[test]
    fn write_accepts_reviewed_drift_but_never_a_missing_object() {
        let none: &[String] = &[];
        assert!(check_ok(none, 0, none, false, true));
        assert!(!check_ok(none, 1, none, false, false));
        assert!(check_ok(none, 1, none, true, false));
        let missing = vec!["INDEX:x".to_owned()];
        assert!(!check_ok(&missing, 0, none, true, false));
        let unfingerprinted = vec!["TABLE:y".to_owned()];
        assert!(!check_ok(none, 0, &unfingerprinted, false, true));
        assert!(check_ok(none, 0, &unfingerprinted, false, false));
    }

    #[test]
    fn codegen_fails_closed_with_a_precondition() {
        let error = codegen().expect_err("codegen is not implemented");
        assert!(error.to_string().contains("SCHEMA_CODEGEN_NOT_IMPLEMENTED"));
        assert_eq!(error.exit_code(), 3);
    }
}
