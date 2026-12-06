//! `core-rs schema check-sql-objects` (GAP-076 / S-DB-13) and `core-rs schema codegen` (P10-T01).
//!
//! ## `check-sql-objects`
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
//!
//! ## `codegen`
//!
//! `schema codegen` reads `pg_catalog` in a `READ ONLY` transaction (no DDL, no DML, bounded
//! result sizes) and either writes a deterministic snapshot (`db/schema/introspected.rs` by
//! default) or, with `--check`, compares the live database with the committed Prisma metadata:
//!
//! | Compared | Committed source |
//! | :--- | :--- |
//! | model → table | `pg-types::generated::meta::TABLES` |
//! | column name, type class, nullability | `tools/codegen/report-schema-catalog.json` |
//! | enum name and ordered labels | `tools/codegen/report-schema-catalog.json` |
//!
//! The catalogue is emitted by the same generator as `pg-types::generated`
//! (`backend-rs/tools/codegen/gen.ts`) and is embedded at compile time, so `--check` never parses
//! `schema.prisma` at runtime and cannot disagree with the Rust types about the schema version.
//! A `schema.prisma` change that was never regenerated is caught by
//! `bun backend-rs/tools/codegen/gen.ts --check`, not here; this command compares the **database**
//! with the committed metadata. Defaults and foreign keys are introspected into the snapshot for
//! review but are not part of the Prisma comparison: the Prisma metadata carries no equivalent.
//!
//! Excluded structurally: views, materialised views, foreign tables and partitions
//! (`pg_class.relkind` / `relispartition`). Excluded by an explicit allowlist: the
//! database-internal and Rust-only tables that Prisma does not model ([`NON_MODEL_TABLES`], plus
//! `--allow-table`) and any extra enum type (`NON_MODEL_ENUMS`, plus `--allow-enum`).
//!
//! Type classes are the Report Studio scalar vocabulary (`uuid`, `string`, `int`, `bigint`,
//! `decimal`, `boolean`, `datetime`, `date`, `time`, `json`, `bytes`, `float`) plus
//! `enum:<Name>`, `array:<class>` and `other:<type>`. `datetime` covers `timestamp` and
//! `timestamptz`, `string` covers `text`/`varchar`/`char`, and `int` covers `int2`/`int4`; the
//! Prisma metadata does not distinguish them either.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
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
    /// Unallowlisted TRIGGER, FUNCTION or VIEW objects detected under `--strict`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unexpected: Vec<String>,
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
    strict: bool,
    json: bool,
) -> Result<(), MigrateError> {
    let require_fingerprints = require_fingerprints || strict;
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
    let mut kinds = required_kinds(&allowlist);
    if strict {
        for required_kind in ["TRIGGER", "FUNCTION", "VIEW"] {
            if !kinds.iter().any(|k| k == required_kind) {
                kinds.push(required_kind.to_owned());
            }
        }
    }
    for kind in kinds {
        let definitions = load_definitions(&mut conn, &schema, &kind).await?;
        for (name, fingerprint) in definitions {
            found.insert(key(&kind, &name), fingerprint);
        }
    }

    let allowlisted_keys: BTreeSet<String> = allowlist
        .objects
        .iter()
        .map(|object| key(&object.kind, &object.name))
        .collect();
    let mut unexpected = Vec::new();
    if strict {
        for found_key in found.keys() {
            if (found_key.starts_with("TRIGGER:")
                || found_key.starts_with("FUNCTION:")
                || found_key.starts_with("VIEW:"))
                && !allowlisted_keys.contains(found_key)
            {
                unexpected.push(found_key.clone());
            }
        }
        unexpected.sort();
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
        if strict {
            for item in &unexpected {
                if let Some((kind, name)) = item.split_once(':') {
                    let fp = found.get(item).and_then(Clone::clone);
                    if fp.is_some() {
                        fingerprints_written += 1;
                    }
                    allowlist.objects.push(SqlObject {
                        kind: kind.to_owned(),
                        name: name.to_owned(),
                        fingerprint: fp,
                    });
                }
            }
            unexpected.clear();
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
    ) && unexpected.is_empty();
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
        unexpected,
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
        for object in &report.unexpected {
            println!("  UNEXPECTED {object}");
        }
    }
    if !ok {
        return Err(MigrateError::CheckFailed {
            detail: format!(
                "{} missing, {} drifted, {} unfingerprinted, {} unexpected",
                report.missing.len(),
                report.drift.len(),
                report.unfingerprinted.len(),
                report.unexpected.len()
            ),
        });
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// `schema codegen` (P10-T01): read-only catalog introspection and the Prisma metadata comparison.
// ---------------------------------------------------------------------------------------------

/// File written inside `--out` when it names a directory.
pub const CODEGEN_FILE_NAME: &str = "introspected.rs";

/// Database-internal and Rust-only tables that Prisma does not model.
///
/// * `_prisma_migrations` — the Prisma migration ledger.
/// * `schema_versions` — the singleton version row (also in `db/sql-only-objects.allowlist.json`).
/// * `retention_allowlist` and `retention_runs` — created by the Rust-only retention migration
///   `db/migrations/20261129160000_retention_role_and_purge`.
///
/// Views, materialised views, foreign tables and partitions are excluded structurally by the
/// catalog query, so they need no entry here.
pub const NON_MODEL_TABLES: &[&str] = &[
    "_prisma_migrations",
    "schema_versions",
    "retention_allowlist",
    "retention_runs",
];

/// Enum types created by migrations that Prisma does not model (none today).
pub const NON_MODEL_ENUMS: &[&str] = &[];

/// Hard cap on the rows one catalog query may return.
const MAX_CATALOG_ROWS: i64 = 50_000;

/// The Prisma-derived metadata embedded at compile time.
///
/// `tools/codegen/gen.ts` writes this file together with `pg-types::generated`, so the comparison
/// target is the exact artefact the Rust types were generated from.
const REPORT_SCHEMA_CATALOG: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../db/report-schema-catalog.json"
));

const TABLE_SQL: &str = "
SELECT c.relname AS table_name
  FROM pg_class c
  JOIN pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname = $1
   AND c.relkind IN ('r', 'p')
   AND NOT c.relispartition
 ORDER BY c.relname
 LIMIT $2";

const COLUMN_SQL: &str = "
SELECT c.relname AS table_name,
       a.attname AS column_name,
       format_type(a.atttypid, a.atttypmod) AS type_name,
       t.typname AS type_name_raw,
       t.typtype::text AS type_kind,
       t.typcategory::text AS type_category,
       et.typname AS element_type_name,
       et.typtype::text AS element_type_kind,
       a.attnotnull AS not_null,
       pg_get_expr(d.adbin, d.adrelid) AS default_expr
  FROM pg_class c
  JOIN pg_namespace n ON n.oid = c.relnamespace
  JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
  JOIN pg_type t ON t.oid = a.atttypid
  LEFT JOIN pg_type et ON et.oid = t.typelem AND t.typcategory = 'A'
  LEFT JOIN pg_attrdef d ON d.adrelid = c.oid AND d.adnum = a.attnum
 WHERE n.nspname = $1
   AND c.relkind IN ('r', 'p')
   AND NOT c.relispartition
 ORDER BY c.relname, a.attnum
 LIMIT $2";

const FOREIGN_KEY_SQL: &str = "
SELECT c.relname AS table_name,
       a.attname AS column_name,
       fn.nspname AS target_schema,
       fc.relname AS target_table,
       fa.attname AS target_column
  FROM pg_constraint con
  JOIN pg_class c ON c.oid = con.conrelid
  JOIN pg_namespace n ON n.oid = c.relnamespace
  JOIN pg_class fc ON fc.oid = con.confrelid
  JOIN pg_namespace fn ON fn.oid = fc.relnamespace
  CROSS JOIN LATERAL unnest(con.conkey, con.confkey) AS k(attnum, foreign_attnum)
  JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.attnum
  JOIN pg_attribute fa ON fa.attrelid = fc.oid AND fa.attnum = k.foreign_attnum
 WHERE n.nspname = $1
   AND con.contype = 'f'
   AND c.relkind IN ('r', 'p')
   AND NOT c.relispartition
 ORDER BY c.relname, a.attname, fn.nspname, fc.relname, fa.attname
 LIMIT $2";

const ENUM_SQL: &str = "
SELECT t.typname AS enum_name, e.enumlabel AS enum_label
  FROM pg_type t
  JOIN pg_namespace n ON n.oid = t.typnamespace
  JOIN pg_enum e ON e.enumtypid = t.oid
 WHERE n.nspname = $1 AND t.typtype = 'e'
 ORDER BY t.typname, e.enumsortorder
 LIMIT $2";

/// One introspected column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntrospectedColumn {
    /// Column name.
    pub name: String,
    /// `format_type(atttypid, atttypmod)`, e.g. `numeric(18,4)` or `"ReportOutputFormat"[]`.
    pub type_name: String,
    /// Canonical class compared with the Prisma metadata.
    pub type_class: String,
    /// True when the column accepts `NULL`.
    pub nullable: bool,
    /// `pg_get_expr(adbin, adrelid)`, when the column has a default.
    pub default: Option<String>,
    /// Foreign-key targets as `<table>.<column>` (schema-qualified outside the introspected schema).
    pub references: Vec<String>,
}

/// One introspected table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntrospectedTable {
    /// Table name.
    pub table: String,
    /// Columns in `attnum` order.
    pub columns: Vec<IntrospectedColumn>,
}

/// One introspected enum type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntrospectedEnum {
    /// Database type name.
    pub name: String,
    /// Labels in `pg_enum.enumsortorder` order.
    pub labels: Vec<String>,
}

/// The live catalog snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Introspected {
    /// Schema inspected (`current_schema()`).
    pub schema: String,
    /// Tables in name order.
    pub tables: Vec<IntrospectedTable>,
    /// Enum types in name order.
    pub enums: Vec<IntrospectedEnum>,
}

impl Introspected {
    /// Number of columns across every table.
    #[must_use]
    pub fn column_count(&self) -> usize {
        self.tables.iter().map(|table| table.columns.len()).sum()
    }
}

/// One mismatch between the live database and the committed Prisma metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaDiff {
    /// `MISSING_TABLE`, `EXTRA_TABLE`, `MISSING_COLUMN`, `EXTRA_COLUMN`, `COLUMN_TYPE`,
    /// `COLUMN_NULLABILITY`, `MISSING_ENUM`, `EXTRA_ENUM`, `ENUM_LABEL_MISSING`,
    /// `ENUM_LABEL_EXTRA`, `ENUM_LABEL_ORDER` or `STALE_FILE`.
    pub kind: &'static str,
    /// Fully-qualified object: `table`, `table.column`, `Enum`, `Enum.LABEL` or a file path.
    pub object: String,
    /// Expected value, when the finding has one.
    pub expected: Option<String>,
    /// Observed value, when the finding has one.
    pub actual: Option<String>,
}

impl SchemaDiff {
    pub(super) fn new(
        kind: &'static str,
        object: &str,
        expected: Option<String>,
        actual: Option<String>,
    ) -> Self {
        Self {
            kind,
            object: object.to_owned(),
            expected,
            actual,
        }
    }
}

/// Report printed by `schema codegen` (`--json`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodegenReport {
    /// No mismatch (check mode) or the snapshot was written (write mode).
    pub ok: bool,
    /// True for `--check`.
    pub check: bool,
    /// Schema inspected.
    pub schema: String,
    /// Schema version of the embedded Prisma catalogue.
    pub catalog_schema_version: u32,
    /// Models in the committed metadata.
    pub expected_tables: usize,
    /// Enums in the committed metadata.
    pub expected_enums: usize,
    /// Tables in the live database.
    pub live_tables: usize,
    /// Enum types in the live database.
    pub live_enums: usize,
    /// Columns in the live database.
    pub live_columns: usize,
    /// Live tables ignored by the explicit allowlist.
    pub ignored_tables: Vec<String>,
    /// Live enums ignored by the explicit allowlist.
    pub ignored_enums: Vec<String>,
    /// Every mismatch, in a deterministic order.
    pub diffs: Vec<SchemaDiff>,
    /// Snapshot path written, or the path compared in check mode.
    pub out: Option<String>,
    /// Bytes written in write mode.
    pub bytes_written: Option<usize>,
}

const KIND_MISSING_TABLE: &str = "MISSING_TABLE";
const KIND_EXTRA_TABLE: &str = "EXTRA_TABLE";
const KIND_MISSING_COLUMN: &str = "MISSING_COLUMN";
const KIND_EXTRA_COLUMN: &str = "EXTRA_COLUMN";
const KIND_COLUMN_TYPE: &str = "COLUMN_TYPE";
const KIND_COLUMN_NULLABILITY: &str = "COLUMN_NULLABILITY";
const KIND_MISSING_ENUM: &str = "MISSING_ENUM";
const KIND_EXTRA_ENUM: &str = "EXTRA_ENUM";
const KIND_ENUM_LABEL_MISSING: &str = "ENUM_LABEL_MISSING";
const KIND_ENUM_LABEL_EXTRA: &str = "ENUM_LABEL_EXTRA";
const KIND_ENUM_LABEL_ORDER: &str = "ENUM_LABEL_ORDER";
const KIND_STALE_FILE: &str = "STALE_FILE";

#[derive(Debug, Deserialize)]
struct Catalog {
    #[serde(rename = "schemaVersion")]
    schema_version: u32,
    models: Vec<CatalogModel>,
    enums: Vec<CatalogEnum>,
}

#[derive(Debug, Deserialize)]
struct CatalogModel {
    name: String,
    table: String,
    fields: Vec<CatalogField>,
}

#[derive(Debug, Deserialize)]
struct CatalogField {
    column: String,
    #[serde(rename = "type")]
    scalar: String,
    nullable: bool,
    #[serde(default)]
    list: bool,
    #[serde(default, rename = "enum")]
    enum_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CatalogEnum {
    #[serde(rename = "dbName")]
    db_name: String,
    values: Vec<CatalogEnumValue>,
}

#[derive(Debug, Deserialize)]
struct CatalogEnumValue {
    #[serde(rename = "dbValue")]
    db_value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ExpectedColumn {
    column: String,
    type_class: String,
    nullable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExpectedTable {
    model: String,
    table: String,
    columns: Vec<ExpectedColumn>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ExpectedEnum {
    pub(super) name: String,
    pub(super) labels: Vec<String>,
}

/// The committed metadata, normalised for comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Expected {
    pub(super) schema_version: u32,
    pub(super) tables: Vec<ExpectedTable>,
    pub(super) enums: Vec<ExpectedEnum>,
}

impl Expected {
    /// Parse the embedded catalogue and cross-check it with `pg-types::generated::meta`.
    fn load() -> Result<Self, MigrateError> {
        let catalog: Catalog = serde_json::from_str(REPORT_SCHEMA_CATALOG).map_err(|error| {
            MigrateError::Precondition(format!(
                "SCHEMA_CATALOG_INVALID: db/report-schema-catalog.json: {error}"
            ))
        })?;
        let generated_version = pg_types::generated::meta::GENERATED_SCHEMA_VERSION;
        if catalog.schema_version != generated_version {
            return Err(MigrateError::Precondition(format!(
                "SCHEMA_METADATA_MISMATCH: the catalogue is schema version {} but pg-types was generated for {generated_version}; run `core-rs schema codegen --write-pg-types`",
                catalog.schema_version
            )));
        }
        let generated: HashMap<&str, &str> = pg_types::generated::meta::TABLES
            .iter()
            .map(|table| (table.model, table.table))
            .collect();

        let mut tables = Vec::with_capacity(catalog.models.len());
        for model in &catalog.models {
            match generated.get(model.name.as_str()) {
                Some(table) if *table == model.table.as_str() => {}
                Some(table) => {
                    return Err(MigrateError::Precondition(format!(
                        "SCHEMA_METADATA_MISMATCH: catalogue model {} maps to table {} but pg-types maps it to {table}; run `bun backend-rs/tools/codegen/gen.ts`",
                        model.name, model.table
                    )))
                }
                None => {
                    return Err(MigrateError::Precondition(format!(
                        "SCHEMA_METADATA_MISMATCH: catalogue model {} is absent from pg-types::generated::meta::TABLES; run `bun backend-rs/tools/codegen/gen.ts`",
                        model.name
                    )))
                }
            }
            let mut columns = Vec::with_capacity(model.fields.len());
            for field in &model.fields {
                let base = if field.scalar == "enum" {
                    let name = field.enum_name.as_deref().ok_or_else(|| {
                        MigrateError::Precondition(format!(
                            "SCHEMA_CATALOG_INVALID: {}.{} is an enum without a name",
                            model.table, field.column
                        ))
                    })?;
                    format!("enum:{name}")
                } else {
                    scalar_class(&field.scalar)?.to_owned()
                };
                columns.push(ExpectedColumn {
                    column: field.column.clone(),
                    type_class: if field.list {
                        format!("array:{base}")
                    } else {
                        base
                    },
                    // Prisma scalar lists have no `?` form: the column is never null.
                    nullable: field.nullable && !field.list,
                });
            }
            tables.push(ExpectedTable {
                model: model.name.clone(),
                table: model.table.clone(),
                columns,
            });
        }
        let enums = catalog
            .enums
            .iter()
            .map(|item| ExpectedEnum {
                name: item.db_name.clone(),
                labels: item
                    .values
                    .iter()
                    .map(|value| value.db_value.clone())
                    .collect(),
            })
            .collect();
        Ok(Self {
            schema_version: catalog.schema_version,
            tables,
            enums,
        })
    }
}

/// Validate a Prisma scalar name and return the canonical class.
fn scalar_class(scalar: &str) -> Result<&'static str, MigrateError> {
    match scalar {
        "uuid" => Ok("uuid"),
        "string" => Ok("string"),
        "int" => Ok("int"),
        "bigint" => Ok("bigint"),
        "decimal" => Ok("decimal"),
        "boolean" => Ok("boolean"),
        "datetime" => Ok("datetime"),
        "date" => Ok("date"),
        "time" => Ok("time"),
        "json" => Ok("json"),
        "bytes" => Ok("bytes"),
        "float" => Ok("float"),
        other => Err(MigrateError::Precondition(format!(
            "SCHEMA_CATALOG_INVALID: unknown Prisma scalar type {other:?}"
        ))),
    }
}

/// Canonical class of a PostgreSQL type.
fn base_class(type_name: &str, type_kind: &str) -> String {
    if type_kind == "e" {
        return format!("enum:{type_name}");
    }
    let class = match type_name {
        "uuid" => "uuid",
        "text" | "varchar" | "bpchar" | "char" | "name" => "string",
        "int2" | "int4" => "int",
        "int8" => "bigint",
        "numeric" => "decimal",
        "bool" => "boolean",
        "timestamp" | "timestamptz" => "datetime",
        "date" => "date",
        "time" | "timetz" => "time",
        "json" | "jsonb" => "json",
        "bytea" => "bytes",
        "float4" | "float8" => "float",
        other => return format!("other:{other}"),
    };
    class.to_owned()
}

/// Canonical class of a column type, unwrapping one array level.
fn type_class(
    type_name: &str,
    type_kind: &str,
    type_category: &str,
    element: Option<(&str, &str)>,
) -> String {
    if type_category == "A" {
        return match element {
            Some((name, kind)) => format!("array:{}", base_class(name, kind)),
            None => format!("array:other:{type_name}"),
        };
    }
    base_class(type_name, type_kind)
}

/// The allowlist: the fixed non-model names plus the CLI overrides.
fn allowed<'a>(fixed: &'a [&'a str], extra: &'a [String]) -> BTreeSet<&'a str> {
    let mut set: BTreeSet<&str> = fixed.iter().copied().collect();
    set.extend(extra.iter().map(String::as_str));
    set
}

/// Default snapshot directory (`share/db/schema` or `backend-rs/db/schema`).
#[must_use]
pub fn default_output_dir() -> PathBuf {
    MigrationHistory::resolve_db_subpath("schema")
}

/// Resolve `--out`: a directory gets [`CODEGEN_FILE_NAME`], an `.rs` path is used verbatim.
fn output_path(out: &Path) -> PathBuf {
    match out.extension().and_then(std::ffi::OsStr::to_str) {
        Some(extension) if extension.eq_ignore_ascii_case("rs") => out.to_path_buf(),
        _ => out.join(CODEGEN_FILE_NAME),
    }
}

fn nullability(nullable: bool) -> &'static str {
    if nullable {
        "NULL"
    } else {
        "NOT NULL"
    }
}

fn ensure_bounded(what: &str, rows: usize) -> Result<(), MigrateError> {
    if rows >= usize::try_from(MAX_CATALOG_ROWS).unwrap_or(usize::MAX) {
        return Err(MigrateError::Precondition(format!(
            "SCHEMA_INTROSPECTION_LIMIT_EXCEEDED: at least {MAX_CATALOG_ROWS} {what} rows; the catalog query is bounded on purpose"
        )));
    }
    Ok(())
}

/// Introspect the catalog in a `READ ONLY` transaction.
async fn introspect_read_only(pool: &PgPool) -> Result<Introspected, MigrateError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| db_error("begin the schema introspection transaction", error))?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|error| db_error("make the schema introspection transaction read-only", error))?;
    let schema: Option<String> = sqlx::query_scalar("SELECT current_schema()")
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| db_error("read the current schema", error))?;
    let schema = schema.ok_or_else(|| {
        MigrateError::Precondition(
            "DATABASE_SCHEMA_MISSING: current_schema() is null; set a valid search_path".to_owned(),
        )
    })?;
    let live = introspect(&mut tx, &schema).await?;
    tx.rollback()
        .await
        .map_err(|error| db_error("close the schema introspection transaction", error))?;
    Ok(live)
}

async fn introspect(conn: &mut PgConnection, schema: &str) -> Result<Introspected, MigrateError> {
    let table_rows = sqlx::query(TABLE_SQL)
        .bind(schema)
        .bind(MAX_CATALOG_ROWS)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| db_error("list the schema tables", error))?;
    ensure_bounded("table", table_rows.len())?;
    let mut table_names = Vec::with_capacity(table_rows.len());
    for row in &table_rows {
        table_names.push(
            row.try_get::<String, _>("table_name")
                .map_err(|error| db_error("decode a table name", error))?,
        );
    }

    let column_rows = sqlx::query(COLUMN_SQL)
        .bind(schema)
        .bind(MAX_CATALOG_ROWS)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| db_error("list the schema columns", error))?;
    ensure_bounded("column", column_rows.len())?;

    let mut references: HashMap<(String, String), Vec<String>> = HashMap::new();
    let foreign_key_rows = sqlx::query(FOREIGN_KEY_SQL)
        .bind(schema)
        .bind(MAX_CATALOG_ROWS)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| db_error("list the schema foreign keys", error))?;
    ensure_bounded("foreign-key", foreign_key_rows.len())?;
    for row in &foreign_key_rows {
        let table: String = row
            .try_get("table_name")
            .map_err(|error| db_error("decode a foreign-key table", error))?;
        let column: String = row
            .try_get("column_name")
            .map_err(|error| db_error("decode a foreign-key column", error))?;
        let target_schema: String = row
            .try_get("target_schema")
            .map_err(|error| db_error("decode a foreign-key schema", error))?;
        let target_table: String = row
            .try_get("target_table")
            .map_err(|error| db_error("decode a foreign-key target table", error))?;
        let target_column: String = row
            .try_get("target_column")
            .map_err(|error| db_error("decode a foreign-key target column", error))?;
        let target = if target_schema == schema {
            format!("{target_table}.{target_column}")
        } else {
            format!("{target_schema}.{target_table}.{target_column}")
        };
        let entry = references.entry((table, column)).or_default();
        if !entry.contains(&target) {
            entry.push(target);
        }
    }

    let mut columns: HashMap<String, Vec<IntrospectedColumn>> = HashMap::new();
    for row in &column_rows {
        let table: String = row
            .try_get("table_name")
            .map_err(|error| db_error("decode a column table", error))?;
        let name: String = row
            .try_get("column_name")
            .map_err(|error| db_error("decode a column name", error))?;
        let type_name: String = row
            .try_get("type_name")
            .map_err(|error| db_error("decode a column type", error))?;
        let type_name_raw: String = row
            .try_get("type_name_raw")
            .map_err(|error| db_error("decode a column type name", error))?;
        let type_kind: String = row
            .try_get("type_kind")
            .map_err(|error| db_error("decode a column type kind", error))?;
        let type_category: String = row
            .try_get("type_category")
            .map_err(|error| db_error("decode a column type category", error))?;
        let element_type_name: Option<String> = row
            .try_get("element_type_name")
            .map_err(|error| db_error("decode a column element type", error))?;
        let element_type_kind: Option<String> = row
            .try_get("element_type_kind")
            .map_err(|error| db_error("decode a column element type kind", error))?;
        let not_null: bool = row
            .try_get("not_null")
            .map_err(|error| db_error("decode a column nullability", error))?;
        let default: Option<String> = row
            .try_get("default_expr")
            .map_err(|error| db_error("decode a column default", error))?;
        let element = element_type_name
            .as_deref()
            .zip(element_type_kind.as_deref());
        let class = type_class(&type_name_raw, &type_kind, &type_category, element);
        columns
            .entry(table.clone())
            .or_default()
            .push(IntrospectedColumn {
                name: name.clone(),
                type_name,
                type_class: class,
                nullable: !not_null,
                default,
                references: references.remove(&(table, name)).unwrap_or_default(),
            });
    }

    let mut tables = Vec::with_capacity(table_names.len());
    for table in table_names {
        let table_columns = columns.remove(&table).unwrap_or_default();
        tables.push(IntrospectedTable {
            table,
            columns: table_columns,
        });
    }
    if let Some(leftover) = columns.keys().next() {
        return Err(MigrateError::Precondition(format!(
            "SCHEMA_INTROSPECTION_INCONSISTENT: columns for unknown table {leftover}"
        )));
    }

    let enum_rows = sqlx::query(ENUM_SQL)
        .bind(schema)
        .bind(MAX_CATALOG_ROWS)
        .fetch_all(&mut *conn)
        .await
        .map_err(|error| db_error("list the schema enum types", error))?;
    ensure_bounded("enum label", enum_rows.len())?;
    let mut enums: Vec<IntrospectedEnum> = Vec::new();
    for row in &enum_rows {
        let name: String = row
            .try_get("enum_name")
            .map_err(|error| db_error("decode an enum name", error))?;
        let label: String = row
            .try_get("enum_label")
            .map_err(|error| db_error("decode an enum label", error))?;
        if let Some(current) = enums.last_mut() {
            if current.name == name {
                current.labels.push(label);
                continue;
            }
        }
        enums.push(IntrospectedEnum {
            name,
            labels: vec![label],
        });
    }

    Ok(Introspected {
        schema: schema.to_owned(),
        tables,
        enums,
    })
}

/// Differences found by [`diff`].
#[derive(Debug, Clone, Default)]
struct DiffResult {
    diffs: Vec<SchemaDiff>,
    ignored_tables: Vec<String>,
    ignored_enums: Vec<String>,
}

/// Compare the live catalog with the committed Prisma metadata.
fn diff(
    expected: &Expected,
    live: &Introspected,
    allow_tables: &BTreeSet<&str>,
    allow_enums: &BTreeSet<&str>,
) -> DiffResult {
    let mut result = DiffResult::default();
    let live_tables: HashMap<&str, &IntrospectedTable> = live
        .tables
        .iter()
        .map(|table| (table.table.as_str(), table))
        .collect();

    let mut expected_tables: BTreeSet<&str> = BTreeSet::new();
    for table in &expected.tables {
        expected_tables.insert(table.table.as_str());
        let Some(live_table) = live_tables.get(table.table.as_str()) else {
            result.diffs.push(SchemaDiff::new(
                KIND_MISSING_TABLE,
                &table.table,
                None,
                None,
            ));
            continue;
        };
        let live_columns: HashMap<&str, &IntrospectedColumn> = live_table
            .columns
            .iter()
            .map(|column| (column.name.as_str(), column))
            .collect();
        let mut expected_columns: BTreeSet<&str> = BTreeSet::new();
        for column in &table.columns {
            expected_columns.insert(column.column.as_str());
            let object = format!("{}.{}", table.table, column.column);
            let Some(live_column) = live_columns.get(column.column.as_str()) else {
                result
                    .diffs
                    .push(SchemaDiff::new(KIND_MISSING_COLUMN, &object, None, None));
                continue;
            };
            if live_column.type_class != column.type_class {
                result.diffs.push(SchemaDiff::new(
                    KIND_COLUMN_TYPE,
                    &object,
                    Some(column.type_class.clone()),
                    Some(live_column.type_class.clone()),
                ));
            }
            if live_column.nullable != column.nullable {
                result.diffs.push(SchemaDiff::new(
                    KIND_COLUMN_NULLABILITY,
                    &object,
                    Some(nullability(column.nullable).to_owned()),
                    Some(nullability(live_column.nullable).to_owned()),
                ));
            }
        }
        for column in &live_table.columns {
            if !expected_columns.contains(column.name.as_str()) {
                result.diffs.push(SchemaDiff::new(
                    KIND_EXTRA_COLUMN,
                    &format!("{}.{}", table.table, column.name),
                    None,
                    None,
                ));
            }
        }
    }
    for table in &live.tables {
        if expected_tables.contains(table.table.as_str()) {
            continue;
        }
        if allow_tables.contains(table.table.as_str()) {
            result.ignored_tables.push(table.table.clone());
        } else {
            result
                .diffs
                .push(SchemaDiff::new(KIND_EXTRA_TABLE, &table.table, None, None));
        }
    }

    let live_enums: HashMap<&str, &IntrospectedEnum> = live
        .enums
        .iter()
        .map(|item| (item.name.as_str(), item))
        .collect();
    let mut expected_enums: BTreeSet<&str> = BTreeSet::new();
    for expected_enum in &expected.enums {
        expected_enums.insert(expected_enum.name.as_str());
        let Some(live_enum) = live_enums.get(expected_enum.name.as_str()) else {
            result.diffs.push(SchemaDiff::new(
                KIND_MISSING_ENUM,
                &expected_enum.name,
                None,
                None,
            ));
            continue;
        };
        let live_labels: BTreeSet<&str> = live_enum.labels.iter().map(String::as_str).collect();
        let expected_labels: BTreeSet<&str> =
            expected_enum.labels.iter().map(String::as_str).collect();
        for label in &expected_enum.labels {
            if !live_labels.contains(label.as_str()) {
                result.diffs.push(SchemaDiff::new(
                    KIND_ENUM_LABEL_MISSING,
                    &format!("{}.{label}", expected_enum.name),
                    None,
                    None,
                ));
            }
        }
        for label in &live_enum.labels {
            if !expected_labels.contains(label.as_str()) {
                result.diffs.push(SchemaDiff::new(
                    KIND_ENUM_LABEL_EXTRA,
                    &format!("{}.{label}", expected_enum.name),
                    None,
                    None,
                ));
            }
        }
        if expected_labels == live_labels && expected_enum.labels != live_enum.labels {
            result.diffs.push(SchemaDiff::new(
                KIND_ENUM_LABEL_ORDER,
                &expected_enum.name,
                Some(expected_enum.labels.join(", ")),
                Some(live_enum.labels.join(", ")),
            ));
        }
    }
    for item in &live.enums {
        if expected_enums.contains(item.name.as_str()) {
            continue;
        }
        if allow_enums.contains(item.name.as_str()) {
            result.ignored_enums.push(item.name.clone());
        } else {
            result
                .diffs
                .push(SchemaDiff::new(KIND_EXTRA_ENUM, &item.name, None, None));
        }
    }
    result
}

/// A Rust string literal with quotes, backslashes and control characters escaped.
pub(super) fn rust_literal(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 || ch == '\u{7f}' => {
                out.push_str(&format!("\\u{{{:x}}}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn rust_literal_option(value: Option<&str>) -> String {
    match value {
        Some(value) => format!("Some({})", rust_literal(value)),
        None => "None".to_owned(),
    }
}

fn rust_literal_slice(values: &[String]) -> String {
    if values.is_empty() {
        return "&[]".to_owned();
    }
    let items = values
        .iter()
        .map(|value| rust_literal(value))
        .collect::<Vec<_>>()
        .join(", ");
    format!("&[{items}]")
}

fn rank(ranks: &HashMap<&str, usize>, name: &str) -> usize {
    ranks.get(name).copied().unwrap_or(usize::MAX)
}

/// Render the deterministic `introspected.rs` snapshot.
///
/// Tables and enums follow the committed metadata order (so the file diffs line by line against
/// `pg-types::generated`); names that are not Prisma models are appended in alphabetical order.
#[must_use]
fn render(live: &Introspected, expected: &Expected) -> String {
    let models: HashMap<&str, &str> = expected
        .tables
        .iter()
        .map(|table| (table.table.as_str(), table.model.as_str()))
        .collect();
    let table_ranks: HashMap<&str, usize> = expected
        .tables
        .iter()
        .enumerate()
        .map(|(index, table)| (table.table.as_str(), index))
        .collect();
    let enum_ranks: HashMap<&str, usize> = expected
        .enums
        .iter()
        .enumerate()
        .map(|(index, item)| (item.name.as_str(), index))
        .collect();

    let mut tables: Vec<&IntrospectedTable> = live.tables.iter().collect();
    tables.sort_by(|left, right| {
        rank(&table_ranks, &left.table)
            .cmp(&rank(&table_ranks, &right.table))
            .then_with(|| left.table.cmp(&right.table))
    });
    let mut enums: Vec<&IntrospectedEnum> = live.enums.iter().collect();
    enums.sort_by(|left, right| {
        rank(&enum_ranks, &left.name)
            .cmp(&rank(&enum_ranks, &right.name))
            .then_with(|| left.name.cmp(&right.name))
    });

    let mut out = String::new();
    out.push_str("// @generated by `core-rs schema codegen` from the live PostgreSQL catalog.\n");
    out.push_str(
        "// Do not edit this file by hand: run `core-rs schema codegen` again after a migration.\n",
    );
    out.push_str(&format!(
        "// Schema `{}`: {} tables, {} enums, {} columns.\n",
        live.schema,
        live.tables.len(),
        live.enums.len(),
        live.column_count()
    ));
    out.push_str(
        "//\n\
         // Read-only `pg_catalog` introspection (P10-T01). `TableMeta` and `EnumMeta` mirror\n\
         // `pg-types::generated::meta` and `pg-types::generated::enums`; `core-rs schema codegen\n\
         // --check` compares the live database with the committed Prisma metadata. `default` and\n\
         // `references` are recorded for review but are not part of that comparison.\n\n",
    );

    out.push_str(
        "/// One introspected column.\n\
         #[derive(Debug, Clone, PartialEq, Eq)]\n\
         pub struct ColumnMeta {\n\
         \x20   /// Column name.\n\
         \x20   pub name: &'static str,\n\
         \x20   /// `format_type(atttypid, atttypmod)`, e.g. `numeric(18,4)` or `\"ReportOutputFormat\"[]`.\n\
         \x20   pub type_name: &'static str,\n\
         \x20   /// Canonical class: `uuid`, `string`, `int`, `bigint`, `decimal`, `boolean`,\n\
         \x20   /// `datetime`, `date`, `time`, `json`, `bytes`, `float`, `enum:<Name>`,\n\
         \x20   /// `array:<class>` or `other:<type>`.\n\
         \x20   pub type_class: &'static str,\n\
         \x20   /// True when the column accepts `NULL`.\n\
         \x20   pub nullable: bool,\n\
         \x20   /// `pg_get_expr(adbin, adrelid)`, when the column has a default.\n\
         \x20   pub default: Option<&'static str>,\n\
         \x20   /// Foreign-key targets as `<table>.<column>` (schema-qualified outside the schema).\n\
         \x20   pub references: &'static [&'static str],\n\
         }\n\n",
    );
    out.push_str(
        "/// One introspected table.\n\
         #[derive(Debug, Clone, PartialEq, Eq)]\n\
         pub struct TableMeta {\n\
         \x20   /// Table name.\n\
         \x20   pub table: &'static str,\n\
         \x20   /// Prisma model name, `None` for a database-internal table.\n\
         \x20   pub model: Option<&'static str>,\n\
         \x20   /// Columns in `attnum` order.\n\
         \x20   pub columns: &'static [ColumnMeta],\n\
         }\n\n",
    );
    out.push_str(
        "/// One introspected enum type.\n\
         #[derive(Debug, Clone, PartialEq, Eq)]\n\
         pub struct EnumMeta {\n\
         \x20   /// Database type name.\n\
         \x20   pub name: &'static str,\n\
         \x20   /// Labels in `pg_enum.enumsortorder` order.\n\
         \x20   pub labels: &'static [&'static str],\n\
         }\n\n",
    );

    out.push_str("/// Schema the snapshot was taken from.\n");
    out.push_str(&format!(
        "pub const SCHEMA: &str = {};\n",
        rust_literal(&live.schema)
    ));
    out.push_str("/// Tables in the snapshot.\n");
    out.push_str(&format!(
        "pub const TABLE_COUNT: usize = {};\n",
        live.tables.len()
    ));
    out.push_str("/// Enum types in the snapshot.\n");
    out.push_str(&format!(
        "pub const ENUM_COUNT: usize = {};\n\n",
        live.enums.len()
    ));

    out.push_str("#[rustfmt::skip]\npub const ENUMS: &[EnumMeta] = &[\n");
    for item in enums {
        out.push_str("    EnumMeta {\n");
        out.push_str(&format!("        name: {},\n", rust_literal(&item.name)));
        out.push_str(&format!(
            "        labels: {},\n",
            rust_literal_slice(&item.labels)
        ));
        out.push_str("    },\n");
    }
    out.push_str("];\n\n");

    out.push_str("#[rustfmt::skip]\npub const TABLES: &[TableMeta] = &[\n");
    for table in tables {
        out.push_str("    TableMeta {\n");
        out.push_str(&format!("        table: {},\n", rust_literal(&table.table)));
        out.push_str(&format!(
            "        model: {},\n",
            rust_literal_option(models.get(table.table.as_str()).copied())
        ));
        out.push_str("        columns: &[\n");
        for column in &table.columns {
            out.push_str("            ColumnMeta {\n");
            out.push_str(&format!(
                "                name: {},\n",
                rust_literal(&column.name)
            ));
            out.push_str(&format!(
                "                type_name: {},\n",
                rust_literal(&column.type_name)
            ));
            out.push_str(&format!(
                "                type_class: {},\n",
                rust_literal(&column.type_class)
            ));
            out.push_str(&format!("                nullable: {},\n", column.nullable));
            out.push_str(&format!(
                "                default: {},\n",
                rust_literal_option(column.default.as_deref())
            ));
            out.push_str(&format!(
                "                references: {},\n",
                rust_literal_slice(&column.references)
            ));
            out.push_str("            },\n");
        }
        out.push_str("        ],\n");
        out.push_str("    },\n");
    }
    out.push_str("];\n");
    out
}

fn write_snapshot(path: &Path, text: &str) -> Result<(), MigrateError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|error| {
                MigrateError::Precondition(format!(
                    "SCHEMA_CODEGEN_WRITE_FAILED: cannot create {}: {error}",
                    parent.display()
                ))
            })?;
        }
    }
    std::fs::write(path, text.as_bytes()).map_err(|error| {
        MigrateError::Precondition(format!(
            "SCHEMA_CODEGEN_WRITE_FAILED: cannot write {}: {error}",
            path.display()
        ))
    })
}

fn print_schema_diff(diff: &SchemaDiff) {
    match (&diff.expected, &diff.actual) {
        (Some(expected), Some(actual)) => {
            println!(
                "  {} {} expected {expected} actual {actual}",
                diff.kind, diff.object
            );
        }
        (Some(expected), None) => {
            println!("  {} {} expected {expected}", diff.kind, diff.object);
        }
        (None, Some(actual)) => {
            println!("  {} {} actual {actual}", diff.kind, diff.object);
        }
        (None, None) => println!("  {} {}", diff.kind, diff.object),
    }
}

/// `core-rs schema codegen`: introspect the live catalog (P10-T01).
///
/// Without `--check` the snapshot is written to `<out>/introspected.rs` (an `--out` ending in
/// `.rs` is used verbatim). With `--check` the live database is compared with the committed Prisma
/// metadata and every difference is reported; when `--out` is also given, the committed snapshot
/// must match the live database too.
pub async fn codegen(
    pool: &PgPool,
    args: &crate::migrate::CodegenArgs,
) -> Result<(), MigrateError> {
    let expected = Expected::load()?;
    let live = introspect_read_only(pool).await?;
    if live.tables.is_empty() {
        return Err(MigrateError::Precondition(format!(
            "SCHEMA_INTROSPECTION_EMPTY: schema {:?} has no tables; is the database migrated?",
            live.schema
        )));
    }
    let allow_tables = allowed(NON_MODEL_TABLES, &args.allow_table);
    let allow_enums = allowed(NON_MODEL_ENUMS, &args.allow_enum);
    let result = diff(&expected, &live, &allow_tables, &allow_enums);
    let mut diffs = result.diffs;
    let mut out_path: Option<PathBuf> = None;
    let mut bytes_written: Option<usize> = None;

    if args.write_pg_types {
        let (pg_diffs, paths, written) = crate::migrate::schema_codegen::run_write_pg_types(
            pool,
            args,
            &live,
            &expected,
            &allow_tables,
            &allow_enums,
        )
        .await?;
        diffs.extend(pg_diffs);
        out_path = paths.into_iter().next();
        if !args.check {
            bytes_written = Some(written);
        }
    } else {
        let stale_out = if args.check {
            args.out.as_deref()
        } else {
            None
        };
        if let Some(out) = stale_out {
            let path = output_path(out);
            let text = render(&live, &expected);
            let current = std::fs::read_to_string(&path).ok();
            if current.as_deref() != Some(text.as_str()) {
                let actual = if current.is_some() {
                    "differs from the live database"
                } else {
                    "missing or unreadable"
                };
                diffs.push(SchemaDiff::new(
                    KIND_STALE_FILE,
                    &path.display().to_string(),
                    Some("current snapshot".to_owned()),
                    Some(actual.to_owned()),
                ));
            }
            out_path = Some(path);
        } else if !args.check {
            let target = args.out.clone().unwrap_or_else(default_output_dir);
            let path = output_path(&target);
            let text = render(&live, &expected);
            write_snapshot(&path, &text)?;
            bytes_written = Some(text.len());
            out_path = Some(path);
        }
    }

    // In check mode `ok` means "no mismatch"; in write mode it means "the snapshot was written".
    let ok = if args.check { diffs.is_empty() } else { true };
    let report = CodegenReport {
        ok,
        check: args.check,
        schema: live.schema.clone(),
        catalog_schema_version: expected.schema_version,
        expected_tables: expected.tables.len(),
        expected_enums: expected.enums.len(),
        live_tables: live.tables.len(),
        live_enums: live.enums.len(),
        live_columns: live.column_count(),
        ignored_tables: result.ignored_tables,
        ignored_enums: result.ignored_enums,
        diffs,
        out: out_path.as_deref().map(|path| path.display().to_string()),
        bytes_written,
    };

    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|error| MigrateError::Precondition(
                format!("serialise report: {error}")
            ))?
        );
    } else if args.check {
        println!(
            "Schema codegen: {} tables, {} enums, {} columns introspected from schema {:?} (catalogue schema version {}).",
            report.live_tables,
            report.live_enums,
            report.live_columns,
            report.schema,
            report.catalog_schema_version
        );
        for diff in &report.diffs {
            print_schema_diff(diff);
        }
        if ok {
            println!(
                "Schema codegen: the live database matches the committed Prisma metadata ({} models, {} enums).",
                report.expected_tables, report.expected_enums
            );
        } else {
            println!(
                "Schema codegen: {} mismatch(es) against the committed Prisma metadata.",
                report.diffs.len()
            );
        }
    } else {
        println!(
            "Wrote {} ({} tables, {} enums, {} columns, {} bytes).",
            report.out.as_deref().unwrap_or("<none>"),
            report.live_tables,
            report.live_enums,
            report.live_columns,
            report.bytes_written.unwrap_or(0)
        );
        if !report.diffs.is_empty() {
            println!(
                "Schema codegen: {} difference(s) from the committed Prisma metadata (run with --check for details).",
                report.diffs.len()
            );
        }
    }

    if ok {
        return Ok(());
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for diff in &report.diffs {
        *counts.entry(diff.kind).or_default() += 1;
    }
    let detail = counts
        .iter()
        .map(|(kind, count)| format!("{count} {kind}"))
        .collect::<Vec<_>>()
        .join(", ");
    Err(MigrateError::CodegenMismatch {
        detail: format!("{} mismatch(es): {detail}", report.diffs.len()),
    })
}

/// Result of `core-rs schema snapshot`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotReport {
    /// True when the snapshot matches (under `--check`) or was written.
    pub ok: bool,
    /// Snapshot check mode.
    pub check: bool,
    /// Snapshot file path.
    pub path: String,
    /// Normalized DDL byte count.
    pub bytes: usize,
    /// True when `--check` found differences.
    pub differs: bool,
}

/// `core-rs schema snapshot`: canonical `pg_dump --schema-only` snapshot / diff (`R3-T02`).
pub async fn snapshot(
    database_url: &str,
    args: &crate::migrate::SnapshotArgs,
) -> Result<(), MigrateError> {
    let target = args
        .out
        .clone()
        .unwrap_or_else(|| MigrationHistory::resolve_db_subpath("schema-snapshot.sql"));
    let clean_url = strip_schema_query_param(database_url);
    let output = std::process::Command::new("pg_dump")
        .arg(format!("--dbname={clean_url}"))
        .arg("--schema-only")
        .arg("--no-owner")
        .arg("--no-privileges")
        .arg("--schema=public")
        .output()
        .map_err(|error| {
            MigrateError::Precondition(format!("PG_DUMP_FAILED: cannot invoke pg_dump: {error}"))
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(MigrateError::Precondition(format!(
            "PG_DUMP_FAILED: pg_dump exited with {}: {}",
            output.status,
            stderr.trim()
        )));
    }
    let raw = String::from_utf8(output.stdout)
        .map_err(|error| MigrateError::Precondition(format!("PG_DUMP_NON_UTF8: {error}")))?;
    let normalized = normalize_pg_dump(&raw);

    let mut differs = false;
    if args.check {
        let current = std::fs::read_to_string(&target).map_err(|error| {
            MigrateError::Precondition(format!(
                "SCHEMA_SNAPSHOT_MISSING: cannot read {}: {error}",
                target.display()
            ))
        })?;
        differs = normalize_pg_dump(&current) != normalized;
    } else {
        write_snapshot(&target, &normalized)?;
    }

    let ok = !args.check || !differs;
    let report = SnapshotReport {
        ok,
        check: args.check,
        path: target.display().to_string(),
        bytes: normalized.len(),
        differs,
    };
    if args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|error| {
                MigrateError::Precondition(format!("serialise snapshot report: {error}"))
            })?
        );
    } else if args.check {
        if ok {
            println!(
                "Schema snapshot matches {} ({} bytes).",
                report.path, report.bytes
            );
        } else {
            println!(
                "Schema snapshot differs from {} (run `core-rs schema snapshot` to update).",
                report.path
            );
        }
    } else {
        println!(
            "Wrote schema snapshot {} ({} bytes).",
            report.path, report.bytes
        );
    }

    if ok {
        Ok(())
    } else {
        Err(MigrateError::CheckFailed {
            detail: format!("live schema differs from {}", report.path),
        })
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NaiveTimestampColumn {
    pub table: String,
    pub column: String,
    pub data_type: String,
    pub total_bytes: i64,
}

/// List every naive `timestamp without time zone` column in schema `public` ordered by relation
/// size descending so E-DB-01 timestamptz waves can prioritize tables (`core-rs schema list-naive-timestamps`).
pub async fn list_naive_timestamps(pool: &PgPool, json: bool) -> Result<(), MigrateError> {
    let rows = sqlx::query(
        "SELECT c.relname AS table_name,
                a.attname AS column_name,
                pg_catalog.format_type(a.atttypid, a.atttypmod) AS data_type,
                pg_total_relation_size(c.oid) AS total_bytes
           FROM pg_attribute a
           JOIN pg_class c ON c.oid = a.attrelid
           JOIN pg_namespace n ON n.oid = c.relnamespace
          WHERE n.nspname = 'public'
            AND c.relkind IN ('r', 'p')
            AND NOT c.relispartition
            AND a.attnum > 0
            AND NOT a.attisdropped
            AND pg_catalog.format_type(a.atttypid, a.atttypmod) LIKE 'timestamp(%without time zone%'
          ORDER BY pg_total_relation_size(c.oid) DESC, c.relname, a.attnum",
    )
    .fetch_all(pool)
    .await
    .map_err(|error| db_error("list naive timestamp columns", error))?;

    let columns: Vec<NaiveTimestampColumn> = rows
        .into_iter()
        .map(|row| NaiveTimestampColumn {
            table: row.try_get("table_name").unwrap_or_default(),
            column: row.try_get("column_name").unwrap_or_default(),
            data_type: row.try_get("data_type").unwrap_or_default(),
            total_bytes: row.try_get("total_bytes").unwrap_or(0),
        })
        .collect();

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "count": columns.len(),
                "columns": columns,
            }))
            .map_err(|e| MigrateError::Precondition(format!("serialize naive timestamps: {e}")))?
        );
    } else {
        for col in &columns {
            println!(
                "{}.{} ({}, {} bytes)",
                col.table, col.column, col.data_type, col.total_bytes
            );
        }
        println!("Total naive timestamp columns: {}", columns.len());
    }
    Ok(())
}

fn strip_schema_query_param(url: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(url) else {
        return url.to_owned();
    };
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| k != "schema" && k != "options")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if pairs.is_empty() {
        parsed.set_query(None);
    } else {
        let mut ser = parsed.query_pairs_mut();
        ser.clear();
        for (k, v) in pairs {
            ser.append_pair(&k, &v);
        }
    }
    parsed.to_string()
}

/// Remove the auto-generated name of a `NOT NULL` constraint from a `pg_dump` column line.
///
/// PostgreSQL 18 catalogues `NOT NULL` constraints and `pg_dump` may or may not print their
/// generated `<table>_<column>_not_null` names, depending on the minor version and on whether the
/// column was created with the table or added later. The name is not semantically meaningful, and
/// keeping it makes `schema snapshot --check` fail after a benign table swap (for example a
/// development shim that created the table under a temporary name and renamed it). The `NOT NULL`
/// keyword itself is preserved.
fn strip_auto_not_null_constraint(line: &str) -> String {
    let Some(index) = line.find(" CONSTRAINT ") else {
        return line.to_owned();
    };
    let rest = &line[index + " CONSTRAINT ".len()..];
    let Some(name_end) = rest.find(' ') else {
        return line.to_owned();
    };
    let name = rest[..name_end].trim_matches('"');
    if !name.ends_with("_not_null") {
        return line.to_owned();
    }
    let tail = &rest[name_end..];
    if !tail.starts_with(" NOT NULL") {
        return line.to_owned();
    }
    format!("{}{}", &line[..index], tail)
}

pub(crate) fn normalize_pg_dump(raw: &str) -> String {
    let mut out = Vec::new();
    let mut prev_blank = false;
    for line in raw.lines() {
        let trimmed_end = strip_auto_not_null_constraint(line.trim_end());
        if trimmed_end.starts_with("-- Dumped from database version")
            || trimmed_end.starts_with("-- Dumped by pg_dump version")
            || trimmed_end.starts_with("\\restrict ")
            || trimmed_end.starts_with("\\unrestrict ")
        {
            continue;
        }
        let is_blank = trimmed_end.is_empty();
        if is_blank && (out.is_empty() || prev_blank) {
            continue;
        }
        out.push(trimmed_end);
        prev_blank = is_blank;
    }
    while out.last().is_some_and(|line| line.is_empty()) {
        out.pop();
    }
    let mut joined = out.join("\n");
    if !joined.is_empty() {
        joined.push('\n');
    }
    joined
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
            "SELECT c.relname || '.' || t.tgname AS name, md5(pg_get_triggerdef(t.oid, true)) AS fingerprint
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
              WHERE n.nspname = $1
                AND p.prokind IN ('f', 'p')
                AND NOT EXISTS (
                    SELECT 1 FROM pg_depend d
                     WHERE d.classid = 'pg_proc'::regclass
                       AND d.objid = p.oid
                       AND d.deptype = 'e'
                )"
        }
        "VIEW" => {
            "SELECT c.relname AS name, md5(pg_get_viewdef(c.oid, true)) AS fingerprint
               FROM pg_class c
               JOIN pg_namespace n ON n.oid = c.relnamespace
              WHERE n.nspname = $1
                AND c.relkind IN ('v', 'm')
                AND NOT EXISTS (
                    SELECT 1 FROM pg_depend d
                     WHERE d.classid = 'pg_class'::regclass
                       AND d.objid = c.oid
                       AND d.deptype = 'e'
                )"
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
        assert!(allowlist.objects.len() >= 145);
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

    fn expected_from_catalog() -> Expected {
        Expected::load().expect("committed Prisma catalogue")
    }

    fn no_overrides() -> BTreeSet<&'static str> {
        BTreeSet::new()
    }

    #[test]
    fn the_committed_catalogue_matches_the_generated_table_metadata() {
        let expected = expected_from_catalog();
        assert_eq!(
            expected.schema_version,
            pg_types::generated::meta::GENERATED_SCHEMA_VERSION
        );
        assert_eq!(
            expected.tables.len(),
            pg_types::generated::meta::TABLES.len()
        );
        assert_eq!(expected.tables.len(), 153);
        assert_eq!(expected.enums.len(), 131);
        for table in &expected.tables {
            let meta = pg_types::generated::meta::TABLES
                .iter()
                .find(|meta| meta.model == table.model.as_str())
                .expect("every catalogue model has a TableMeta");
            assert_eq!(meta.table, table.table.as_str());
        }
    }

    const GENERATED_ENUMS: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/pg-types/src/generated/enums.rs"
    ));

    #[test]
    fn the_catalogue_enums_match_the_generated_rust_enums() {
        let expected = expected_from_catalog();
        assert_eq!(expected.enums.len(), pg_types::generated::enums::ENUM_COUNT);
        assert_eq!(
            GENERATED_ENUMS.matches("#[sqlx(type_name = ").count(),
            expected.enums.len()
        );
        for item in &expected.enums {
            let needle = format!("#[sqlx(type_name = \"\\\"{}\\\"\")]", item.name);
            assert!(
                GENERATED_ENUMS.contains(needle.as_str()),
                "{} is missing from pg-types::generated::enums",
                item.name
            );
        }
    }

    #[test]
    fn the_catalogue_vocabulary_maps_to_the_canonical_classes() {
        for scalar in [
            "uuid", "string", "int", "bigint", "decimal", "boolean", "datetime", "date", "time",
            "json", "bytes", "float",
        ] {
            assert_eq!(scalar_class(scalar).expect("known scalar"), scalar);
        }
        let error = scalar_class("enum").expect_err("enum needs a name");
        assert!(error.to_string().contains("SCHEMA_CATALOG_INVALID"));
        let expected = expected_from_catalog();
        for table in &expected.tables {
            for column in &table.columns {
                let class = column.type_class.as_str();
                assert!(
                    class.starts_with("array:")
                        || class.starts_with("enum:")
                        || scalar_class(class).is_ok(),
                    "{}.{} has an unexpected class {class}",
                    table.table,
                    column.column
                );
            }
        }
    }

    #[test]
    fn postgres_types_map_to_the_catalogue_vocabulary() {
        assert_eq!(base_class("uuid", "b"), "uuid");
        assert_eq!(base_class("text", "b"), "string");
        assert_eq!(base_class("varchar", "b"), "string");
        assert_eq!(base_class("bpchar", "b"), "string");
        assert_eq!(base_class("int2", "b"), "int");
        assert_eq!(base_class("int4", "b"), "int");
        assert_eq!(base_class("int8", "b"), "bigint");
        assert_eq!(base_class("numeric", "b"), "decimal");
        assert_eq!(base_class("bool", "b"), "boolean");
        assert_eq!(base_class("timestamp", "b"), "datetime");
        assert_eq!(base_class("timestamptz", "b"), "datetime");
        assert_eq!(base_class("date", "b"), "date");
        assert_eq!(base_class("time", "b"), "time");
        assert_eq!(base_class("jsonb", "b"), "json");
        assert_eq!(base_class("bytea", "b"), "bytes");
        assert_eq!(base_class("float8", "b"), "float");
        assert_eq!(base_class("MerchantStatus", "e"), "enum:MerchantStatus");
        assert_eq!(base_class("money", "b"), "other:money");
        assert_eq!(
            type_class("_text", "b", "A", Some(("text", "b"))),
            "array:string"
        );
        assert_eq!(
            type_class("_MerchantStatus", "b", "A", Some(("MerchantStatus", "e"))),
            "array:enum:MerchantStatus"
        );
        assert_eq!(type_class("_int4", "b", "A", None), "array:other:_int4");
    }

    #[test]
    fn rust_literals_escape_quotes_backslashes_and_controls() {
        assert_eq!(rust_literal("plain"), "\"plain\"");
        assert_eq!(rust_literal("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(rust_literal("line\nbreak"), "\"line\\nbreak\"");
        assert_eq!(rust_literal("\u{1}"), "\"\\u{1}\"");
        assert_eq!(rust_literal_option(None), "None");
        assert_eq!(rust_literal_option(Some("x")), "Some(\"x\")");
        assert_eq!(rust_literal_slice(&[]), "&[]");
        assert_eq!(
            rust_literal_slice(&["merchants.id".to_owned(), "users.id".to_owned()]),
            "&[\"merchants.id\", \"users.id\"]"
        );
    }

    fn sample_live() -> Introspected {
        Introspected {
            schema: "public".to_owned(),
            tables: vec![
                IntrospectedTable {
                    table: "merchants".to_owned(),
                    columns: vec![
                        IntrospectedColumn {
                            name: "id".to_owned(),
                            type_name: "uuid".to_owned(),
                            type_class: "uuid".to_owned(),
                            nullable: false,
                            default: None,
                            references: Vec::new(),
                        },
                        IntrospectedColumn {
                            name: "note".to_owned(),
                            type_name: "text".to_owned(),
                            type_class: "string".to_owned(),
                            nullable: true,
                            default: Some("'a\"b\\c'::text".to_owned()),
                            references: vec!["merchants.id".to_owned()],
                        },
                    ],
                },
                IntrospectedTable {
                    table: "schema_versions".to_owned(),
                    columns: Vec::new(),
                },
            ],
            enums: vec![IntrospectedEnum {
                name: "MerchantStatus".to_owned(),
                labels: vec!["PENDING".to_owned(), "ACTIVE".to_owned()],
            }],
        }
    }

    fn sample_expected() -> Expected {
        Expected {
            schema_version: 46,
            tables: vec![ExpectedTable {
                model: "Merchant".to_owned(),
                table: "merchants".to_owned(),
                columns: vec![
                    ExpectedColumn {
                        column: "id".to_owned(),
                        type_class: "uuid".to_owned(),
                        nullable: false,
                    },
                    ExpectedColumn {
                        column: "note".to_owned(),
                        type_class: "string".to_owned(),
                        nullable: true,
                    },
                ],
            }],
            enums: vec![ExpectedEnum {
                name: "MerchantStatus".to_owned(),
                labels: vec!["PENDING".to_owned(), "ACTIVE".to_owned()],
            }],
        }
    }

    #[test]
    fn render_is_deterministic_and_mirrors_the_metadata_shape() {
        let live = sample_live();
        let expected = sample_expected();
        let first = render(&live, &expected);
        assert_eq!(first, render(&live, &expected));

        assert!(first.contains("pub struct ColumnMeta"));
        assert!(first.contains("pub struct TableMeta"));
        assert!(first.contains("pub struct EnumMeta"));
        assert!(first.contains("pub const SCHEMA: &str = \"public\";"));
        assert!(first.contains("pub const TABLE_COUNT: usize = 2;"));
        assert!(first.contains("pub const ENUM_COUNT: usize = 1;"));
        assert!(first.contains("table: \"merchants\""));
        assert!(first.contains("model: Some(\"Merchant\")"));
        assert!(first.contains("model: None"));
        assert!(first.contains("name: \"note\""));
        assert!(first.contains("type_name: \"text\""));
        assert!(first.contains(r#"default: Some("'a\"b\\c'::text")"#));
        assert!(first.contains("references: &[\"merchants.id\"]"));
        assert!(first.contains("labels: &[\"PENDING\", \"ACTIVE\"]"));
        // The Prisma model comes first; the database-internal table follows.
        assert!(first.find("table: \"merchants\"") < first.find("table: \"schema_versions\""));
    }

    #[test]
    fn the_snapshot_ignores_auto_generated_not_null_constraint_names() {
        let named = "    shard_id smallint DEFAULT 0 CONSTRAINT rm_ledger_daily_balances_shards_shard_id_not_null NOT NULL,";
        let plain = "    shard_id smallint DEFAULT 0 NOT NULL,";
        assert_eq!(normalize_pg_dump(named), normalize_pg_dump(plain));
        assert_eq!(
            normalize_pg_dump(named),
            "    shard_id smallint DEFAULT 0 NOT NULL,\n"
        );

        // A constraint that is not an auto-generated NOT NULL constraint keeps its name.
        let check =
            "    CONSTRAINT rm_ledger_daily_balances_shard_id_range CHECK ((shard_id < 256))";
        assert!(
            normalize_pg_dump(check).contains("CONSTRAINT rm_ledger_daily_balances_shard_id_range")
        );
    }

    #[test]
    fn the_rendered_snapshot_is_syntactically_balanced() {
        // The template is text, so guard the delimiters that a broken template would unbalance.
        // This holds for the sample because no default expression carries an unmatched bracket.
        let text = render(&sample_live(), &sample_expected());
        for (open, close) in [('{', '}'), ('(', ')'), ('[', ']')] {
            assert_eq!(
                text.matches(open).count(),
                text.matches(close).count(),
                "unbalanced {open}{close}"
            );
        }
        assert!(text.starts_with("// @generated by `core-rs schema codegen`"));
        assert!(text.ends_with("];\n"));
        assert!(!text.lines().any(|line| line.ends_with('\\')));
        assert_eq!(text.matches("\n            ColumnMeta {").count(), 2);
        assert_eq!(text.matches("\n    TableMeta {").count(), 2);
        assert_eq!(text.matches("\n    EnumMeta {").count(), 1);
    }

    #[test]
    fn diff_reports_precise_table_column_and_enum_drift() {
        let expected = Expected {
            schema_version: 46,
            tables: vec![
                ExpectedTable {
                    model: "Merchant".to_owned(),
                    table: "merchants".to_owned(),
                    columns: vec![
                        ExpectedColumn {
                            column: "id".to_owned(),
                            type_class: "uuid".to_owned(),
                            nullable: false,
                        },
                        ExpectedColumn {
                            column: "status".to_owned(),
                            type_class: "enum:MerchantStatus".to_owned(),
                            nullable: false,
                        },
                        ExpectedColumn {
                            column: "name".to_owned(),
                            type_class: "string".to_owned(),
                            nullable: true,
                        },
                    ],
                },
                ExpectedTable {
                    model: "Refund".to_owned(),
                    table: "refunds".to_owned(),
                    columns: Vec::new(),
                },
            ],
            enums: vec![
                ExpectedEnum {
                    name: "MerchantStatus".to_owned(),
                    labels: vec!["PENDING".to_owned(), "ACTIVE".to_owned()],
                },
                ExpectedEnum {
                    name: "MissingEnum".to_owned(),
                    labels: vec!["A".to_owned()],
                },
            ],
        };
        let live = Introspected {
            schema: "public".to_owned(),
            tables: vec![
                IntrospectedTable {
                    table: "merchants".to_owned(),
                    columns: vec![
                        IntrospectedColumn {
                            name: "id".to_owned(),
                            type_name: "text".to_owned(),
                            type_class: "string".to_owned(),
                            nullable: false,
                            default: None,
                            references: Vec::new(),
                        },
                        IntrospectedColumn {
                            name: "name".to_owned(),
                            type_name: "text".to_owned(),
                            type_class: "string".to_owned(),
                            nullable: false,
                            default: None,
                            references: Vec::new(),
                        },
                        IntrospectedColumn {
                            name: "surprise".to_owned(),
                            type_name: "text".to_owned(),
                            type_class: "string".to_owned(),
                            nullable: true,
                            default: None,
                            references: Vec::new(),
                        },
                    ],
                },
                IntrospectedTable {
                    table: "schema_versions".to_owned(),
                    columns: Vec::new(),
                },
                IntrospectedTable {
                    table: "rogue".to_owned(),
                    columns: Vec::new(),
                },
            ],
            enums: vec![
                IntrospectedEnum {
                    name: "MerchantStatus".to_owned(),
                    labels: vec!["PENDING".to_owned(), "SUSPENDED".to_owned()],
                },
                IntrospectedEnum {
                    name: "RogueEnum".to_owned(),
                    labels: vec!["X".to_owned()],
                },
            ],
        };
        let allow_tables = allowed(NON_MODEL_TABLES, &[]);
        let result = diff(&expected, &live, &allow_tables, &no_overrides());

        let kinds = result
            .diffs
            .iter()
            .map(|diff| diff.kind)
            .collect::<Vec<_>>();
        assert!(kinds.contains(&KIND_COLUMN_TYPE));
        assert!(kinds.contains(&KIND_MISSING_COLUMN));
        assert!(kinds.contains(&KIND_COLUMN_NULLABILITY));
        assert!(kinds.contains(&KIND_EXTRA_COLUMN));
        assert!(kinds.contains(&KIND_EXTRA_TABLE));
        assert!(kinds.contains(&KIND_MISSING_TABLE));
        assert!(kinds.contains(&KIND_ENUM_LABEL_MISSING));
        assert!(kinds.contains(&KIND_ENUM_LABEL_EXTRA));
        assert!(kinds.contains(&KIND_MISSING_ENUM));
        assert!(kinds.contains(&KIND_EXTRA_ENUM));
        assert_eq!(result.ignored_tables, vec!["schema_versions"]);

        let type_diff = result
            .diffs
            .iter()
            .find(|diff| diff.kind == KIND_COLUMN_TYPE)
            .expect("type mismatch");
        assert_eq!(type_diff.object, "merchants.id");
        assert_eq!(type_diff.expected.as_deref(), Some("uuid"));
        assert_eq!(type_diff.actual.as_deref(), Some("string"));

        let null_diff = result
            .diffs
            .iter()
            .find(|diff| diff.kind == KIND_COLUMN_NULLABILITY)
            .expect("nullability mismatch");
        assert_eq!(null_diff.object, "merchants.name");
        assert_eq!(null_diff.expected.as_deref(), Some("NULL"));
        assert_eq!(null_diff.actual.as_deref(), Some("NOT NULL"));

        let label = result
            .diffs
            .iter()
            .find(|diff| diff.kind == KIND_ENUM_LABEL_MISSING)
            .expect("missing label");
        assert_eq!(label.object, "MerchantStatus.ACTIVE");
    }

    #[test]
    fn enum_label_order_is_reported_only_when_the_labels_match() {
        let expected = Expected {
            schema_version: 46,
            tables: Vec::new(),
            enums: vec![ExpectedEnum {
                name: "E".to_owned(),
                labels: vec!["A".to_owned(), "B".to_owned()],
            }],
        };
        let live = Introspected {
            schema: "public".to_owned(),
            tables: Vec::new(),
            enums: vec![IntrospectedEnum {
                name: "E".to_owned(),
                labels: vec!["B".to_owned(), "A".to_owned()],
            }],
        };
        let result = diff(&expected, &live, &no_overrides(), &no_overrides());
        assert_eq!(result.diffs.len(), 1);
        assert_eq!(result.diffs[0].kind, KIND_ENUM_LABEL_ORDER);
        assert_eq!(result.diffs[0].expected.as_deref(), Some("A, B"));
        assert_eq!(result.diffs[0].actual.as_deref(), Some("B, A"));
    }

    #[test]
    fn extra_tables_and_enums_can_be_allowlisted() {
        let expected = Expected {
            schema_version: 46,
            tables: Vec::new(),
            enums: Vec::new(),
        };
        let live = Introspected {
            schema: "public".to_owned(),
            tables: vec![IntrospectedTable {
                table: "local_test_table".to_owned(),
                columns: Vec::new(),
            }],
            enums: vec![IntrospectedEnum {
                name: "LocalTestEnum".to_owned(),
                labels: vec!["X".to_owned()],
            }],
        };
        let overrides = vec!["local_test_table".to_owned()];
        let result = diff(
            &expected,
            &live,
            &allowed(NON_MODEL_TABLES, &overrides),
            &allowed(NON_MODEL_ENUMS, &["LocalTestEnum".to_owned()]),
        );
        assert!(result.diffs.is_empty());
        assert_eq!(result.ignored_tables, vec!["local_test_table"]);
        assert_eq!(result.ignored_enums, vec!["LocalTestEnum"]);
    }

    #[test]
    fn a_database_built_from_the_catalogue_has_no_differences() {
        let expected = expected_from_catalog();
        let live = Introspected {
            schema: "public".to_owned(),
            tables: expected
                .tables
                .iter()
                .map(|table| IntrospectedTable {
                    table: table.table.clone(),
                    columns: table
                        .columns
                        .iter()
                        .map(|column| IntrospectedColumn {
                            name: column.column.clone(),
                            type_name: column.type_class.clone(),
                            type_class: column.type_class.clone(),
                            nullable: column.nullable,
                            default: None,
                            references: Vec::new(),
                        })
                        .collect(),
                })
                .collect(),
            enums: expected
                .enums
                .iter()
                .map(|item| IntrospectedEnum {
                    name: item.name.clone(),
                    labels: item.labels.clone(),
                })
                .collect(),
        };
        let result = diff(
            &expected,
            &live,
            &allowed(NON_MODEL_TABLES, &[]),
            &no_overrides(),
        );
        assert!(result.diffs.is_empty(), "{:?}", result.diffs);
    }

    #[test]
    fn output_paths_accept_a_directory_or_an_explicit_file() {
        assert_eq!(
            output_path(Path::new("db/schema")),
            PathBuf::from("db/schema/introspected.rs")
        );
        assert_eq!(
            output_path(Path::new("snapshot.rs")),
            PathBuf::from("snapshot.rs")
        );
        assert!(default_output_dir().ends_with("db/schema"));
    }

    #[test]
    fn the_allowlist_covers_the_database_internal_tables() {
        let allow = allowed(NON_MODEL_TABLES, &[]);
        assert!(allow.contains("_prisma_migrations"));
        assert!(allow.contains("schema_versions"));
        assert!(allow.contains("retention_allowlist"));
        assert!(allow.contains("retention_runs"));
        assert_eq!(NON_MODEL_ENUMS.len(), 0);
        assert!(ensure_bounded("table", 0).is_ok());
        let error = ensure_bounded("table", usize::try_from(MAX_CATALOG_ROWS).expect("limit"))
            .expect_err("bounded");
        assert!(error
            .to_string()
            .contains("SCHEMA_INTROSPECTION_LIMIT_EXCEEDED"));
    }

    #[test]
    fn the_codegen_allowlist_covers_the_sql_only_tables() {
        // A new SQL-only TABLE entry must be reviewed for the codegen allowlist too.
        let reviewed = allowlist();
        for object in &reviewed.objects {
            if object.kind == "TABLE" {
                assert!(
                    NON_MODEL_TABLES.contains(&object.name.as_str()),
                    "SQL-only table {} is not in NON_MODEL_TABLES",
                    object.name
                );
            }
        }
        // A non-model table must never also be a Prisma model.
        let expected = expected_from_catalog();
        for table in NON_MODEL_TABLES {
            assert!(
                !expected.tables.iter().any(|model| model.table == *table),
                "{table} is both a Prisma model and a codegen exemption"
            );
        }
    }

    /// Live introspection against a migrated database.
    ///
    /// Ignored by default: the other tests are pure. Run it with
    /// `PG_TEST_DATABASE_URL=postgresql://... cargo test -p core-rs -- --ignored live_introspection`.
    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (PG_TEST_DATABASE_URL or DATABASE_URL); run with --ignored"]
    async fn live_introspection_covers_every_prisma_model() {
        let url = std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| {
                "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test".to_owned()
            });
        let pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .expect("live PostgreSQL (set PG_TEST_DATABASE_URL)");
        let live = introspect_read_only(&pool)
            .await
            .expect("read-only introspection");
        let expected = expected_from_catalog();

        assert!(!live.schema.is_empty());
        assert!(live.tables.len() >= expected.tables.len());
        assert!(live.enums.len() >= expected.enums.len());
        assert!(live.column_count() > 0);

        let result = diff(
            &expected,
            &live,
            &allowed(NON_MODEL_TABLES, &[]),
            &no_overrides(),
        );
        assert!(
            !result
                .diffs
                .iter()
                .any(|diff| diff.kind == KIND_MISSING_TABLE),
            "every Prisma model table must exist: {:?}",
            result.diffs
        );
        for diff in &result.diffs {
            assert!(!diff.kind.is_empty() && !diff.object.is_empty());
        }

        let text = render(&live, &expected);
        assert_eq!(text, render(&live, &expected));
        assert!(text.contains("pub const TABLES"));
        pool.close().await;
    }
}
