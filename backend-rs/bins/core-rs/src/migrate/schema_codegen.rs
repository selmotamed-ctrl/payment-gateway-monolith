//! PostgreSQL-native `pg-types` and report catalog generator (`R3-T03`).
//!
//! Replaces `backend-rs/tools/codegen/gen.ts` by reading PostgreSQL 18 catalog metadata
//! directly via [`Introspected`] + `pg_constraint` / `schema_versions` and rendering deterministic
//! `crates/pg-types/src/generated/{enums,models,meta}.rs` plus `db/report-schema-catalog.json`.

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use serde::Serialize;
use sqlx::{PgPool, Row};

use super::history::MigrationHistory;
use super::schema_check::{
    rust_literal, Expected, Introspected, IntrospectedColumn, IntrospectedEnum, IntrospectedTable,
    SchemaDiff,
};
use super::{db_error, CodegenArgs, MigrateError};

const MAX_PK_ROWS: i64 = 10_000;

const PRIMARY_KEY_SQL: &str = "
SELECT c.relname AS table_name,
       a.attname AS column_name
  FROM pg_constraint con
  JOIN pg_class c ON c.oid = con.conrelid
  JOIN pg_namespace n ON n.oid = c.relnamespace
  CROSS JOIN LATERAL unnest(con.conkey) WITH ORDINALITY AS k(attnum, ord)
  JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.attnum
 WHERE n.nspname = $1
   AND con.contype = 'p'
   AND c.relkind IN ('r', 'p')
   AND NOT c.relispartition
 ORDER BY c.relname, k.ord
 LIMIT $2";

/// Six historical Prisma camelCase field names whose SQL column omitted `_id`.
const LEGACY_FIELD_NAMES: &[(&str, &str, &str)] = &[
    ("users", "invited_by", "invitedById"),
    ("gateway_versions", "created_by", "createdById"),
    ("kyb_documents", "uploaded_by", "uploadedById"),
    ("kyb_documents", "reviewed_by", "reviewedById"),
    ("kyb_revalidation_requests", "requested_by", "requestedById"),
    ("aml_screening_matches", "disposition_by", "dispositionById"),
];

const RUST_KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn",
    "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
    "use", "where", "while", "async", "await", "try", "abstract", "become", "box", "do", "final",
    "macro", "override", "priv", "typeof", "unsized", "virtual", "yield",
];

#[derive(Debug, Clone)]
struct GeneratedOutputs {
    enums_rs: String,
    models_rs: String,
    meta_rs: String,
    catalog_json: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogJson {
    schema_version: u32,
    models: Vec<CatalogModelJson>,
    enums: Vec<CatalogEnumJson>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogModelJson {
    name: String,
    table: String,
    fields: Vec<CatalogFieldJson>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogFieldJson {
    name: String,
    column: String,
    #[serde(rename = "type")]
    scalar_type: String,
    nullable: bool,
    #[serde(skip_serializing_if = "is_false")]
    list: bool,
    #[serde(rename = "enum", skip_serializing_if = "Option::is_none")]
    enum_name: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogEnumJson {
    name: String,
    db_name: String,
    values: Vec<CatalogEnumValueJson>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogEnumValueJson {
    name: String,
    db_value: String,
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone)]
struct ResolvedModel {
    name: String,
    table: String,
    id_column: String,
    id_kind: pg_types::generated::meta::IdKind,
    updated_at_column: Option<String>,
    json_nullable_columns: Vec<String>,
    default_now_columns: Vec<String>,
    fields: Vec<ResolvedField>,
}

#[derive(Debug, Clone)]
struct ResolvedField {
    /// Logical camelCase / Prisma name (`invitedById` for historical FK fields).
    name: String,
    /// Rust struct field identifier (`r#type` when keyword).
    rust_name: String,
    /// Physical column name.
    column: String,
    /// Rust type annotation (`Option<chrono::DateTime<chrono::Utc>>`, ...).
    rust_type: String,
    /// `#[serde(rename = "...")]` when camelCase differs from `name` or raw identifier.
    serde_rename: Option<String>,
    /// `#[sqlx(rename = "...")]` when `column != name`.
    sqlx_rename: Option<String>,
    /// Report Studio catalog scalar/enum type.
    catalog_type: String,
    nullable: bool,
    is_list: bool,
    enum_name: Option<String>,
}

/// Generate or verify `crates/pg-types/src/generated/{enums,models,meta}.rs` and
/// `db/report-schema-catalog.json` directly from the live PostgreSQL catalog.
pub(super) async fn run_write_pg_types(
    pool: &PgPool,
    args: &CodegenArgs,
    live: &Introspected,
    expected: &Expected,
    allow_tables: &BTreeSet<&str>,
    allow_enums: &BTreeSet<&str>,
) -> Result<(Vec<SchemaDiff>, Vec<PathBuf>, usize), MigrateError> {
    let schema_version = resolve_schema_version(pool, args.schema_version).await?;
    let pk_map = load_primary_keys(pool, &live.schema).await?;
    let rendered = render_outputs(
        live,
        expected,
        schema_version,
        &pk_map,
        allow_tables,
        allow_enums,
    );

    let pg_types_dir = args
        .pg_types_dir
        .clone()
        .unwrap_or_else(default_pg_types_dir);
    let catalog_path = args
        .catalog_out
        .clone()
        .unwrap_or_else(|| MigrationHistory::resolve_db_subpath("report-schema-catalog.json"));

    let targets = [
        (pg_types_dir.join("enums.rs"), rendered.enums_rs),
        (pg_types_dir.join("models.rs"), rendered.models_rs),
        (pg_types_dir.join("meta.rs"), rendered.meta_rs),
        (catalog_path, rendered.catalog_json),
    ];

    let mut diffs = Vec::new();
    let mut written_paths = Vec::new();
    let mut bytes_written = 0_usize;

    for (path, content) in targets {
        if args.check {
            let current = std::fs::read_to_string(&path).ok();
            if current.as_deref() != Some(content.as_str()) {
                let actual = if current.is_some() {
                    "differs from live PostgreSQL introspection"
                } else {
                    "missing or unreadable"
                };
                diffs.push(SchemaDiff::new(
                    "STALE_FILE",
                    &path.display().to_string(),
                    Some("generated from PostgreSQL schema".to_owned()),
                    Some(actual.to_owned()),
                ));
            }
        } else {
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
            std::fs::write(&path, content.as_bytes()).map_err(|error| {
                MigrateError::Precondition(format!(
                    "SCHEMA_CODEGEN_WRITE_FAILED: cannot write {}: {error}",
                    path.display()
                ))
            })?;
            bytes_written += content.len();
            written_paths.push(path);
        }
    }

    Ok((diffs, written_paths, bytes_written))
}

fn default_pg_types_dir() -> PathBuf {
    MigrationHistory::resolve_db_subpath("../crates/pg-types/src/generated")
}

async fn resolve_schema_version(
    pool: &PgPool,
    override_version: Option<u32>,
) -> Result<u32, MigrateError> {
    if let Some(version) = override_version {
        return Ok(version);
    }
    let has_table: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('schema_versions')::text")
            .fetch_one(pool)
            .await
            .map_err(|error| db_error("inspect schema_versions", error))?;
    if has_table.is_some() {
        let max_version: Option<i32> =
            sqlx::query_scalar("SELECT MAX(version) FROM schema_versions")
                .fetch_one(pool)
                .await
                .map_err(|error| db_error("read schema_versions.version", error))?;
        if let Some(version) = max_version.and_then(|value| u32::try_from(value).ok()) {
            if version > 0 {
                return Ok(version);
            }
        }
    }
    Ok(pg_types::generated::meta::REQUIRED_SCHEMA_VERSION)
}

async fn load_primary_keys(
    pool: &PgPool,
    schema: &str,
) -> Result<HashMap<String, Vec<String>>, MigrateError> {
    let rows = sqlx::query(PRIMARY_KEY_SQL)
        .bind(schema)
        .bind(MAX_PK_ROWS)
        .fetch_all(pool)
        .await
        .map_err(|error| db_error("inspect primary keys", error))?;
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for row in rows {
        let table: String = row
            .try_get("table_name")
            .map_err(|error| db_error("decode primary key table", error))?;
        let column: String = row
            .try_get("column_name")
            .map_err(|error| db_error("decode primary key column", error))?;
        map.entry(table).or_default().push(column);
    }
    Ok(map)
}

fn render_outputs(
    live: &Introspected,
    expected: &Expected,
    schema_version: u32,
    pk_map: &HashMap<String, Vec<String>>,
    allow_tables: &BTreeSet<&str>,
    allow_enums: &BTreeSet<&str>,
) -> GeneratedOutputs {
    let enum_ranks: HashMap<&str, usize> = expected
        .enums
        .iter()
        .enumerate()
        .map(|(idx, item)| (item.name.as_str(), idx))
        .collect();
    let mut enums: Vec<&IntrospectedEnum> = live
        .enums
        .iter()
        .filter(|item| !allow_enums.contains(item.name.as_str()))
        .collect();
    enums.sort_by(|left, right| {
        let l = enum_ranks
            .get(left.name.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        let r = enum_ranks
            .get(right.name.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        l.cmp(&r).then_with(|| left.name.cmp(&right.name))
    });

    let committed_meta: HashMap<&str, &pg_types::generated::meta::TableMeta> =
        pg_types::generated::meta::TABLES
            .iter()
            .map(|entry| (entry.table, entry))
            .collect();
    let table_ranks: HashMap<&str, usize> = pg_types::generated::meta::TABLES
        .iter()
        .enumerate()
        .map(|(idx, entry)| (entry.table, idx))
        .collect();

    let mut tables: Vec<&IntrospectedTable> = live
        .tables
        .iter()
        .filter(|table| !allow_tables.contains(table.table.as_str()))
        .collect();
    tables.sort_by(|left, right| {
        let l = table_ranks
            .get(left.table.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        let r = table_ranks
            .get(right.table.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        l.cmp(&r).then_with(|| left.table.cmp(&right.table))
    });

    let models: Vec<ResolvedModel> = tables
        .into_iter()
        .map(|table| {
            resolve_model(
                table,
                committed_meta.get(table.table.as_str()).copied(),
                pk_map,
            )
        })
        .collect();

    GeneratedOutputs {
        enums_rs: render_enums(&enums, schema_version),
        models_rs: render_models(&models, schema_version),
        meta_rs: render_meta(&models, schema_version),
        catalog_json: render_catalog(&models, &enums, schema_version),
    }
}

fn resolve_model(
    table: &IntrospectedTable,
    existing_meta: Option<&pg_types::generated::meta::TableMeta>,
    pk_map: &HashMap<String, Vec<String>>,
) -> ResolvedModel {
    let name = existing_meta
        .map(|meta| meta.model.to_owned())
        .unwrap_or_else(|| singular_pascal_case(&table.table));

    let mut fields: Vec<ResolvedField> = table
        .columns
        .iter()
        .map(|col| resolve_field(&table.table, col))
        .collect();
    refine_datetime_type(&mut fields, table);

    let (id_column, id_kind) = match existing_meta {
        Some(meta) => (meta.id_column.to_owned(), meta.id_kind),
        None => infer_id_meta(table, pk_map.get(&table.table).map(Vec::as_slice)),
    };

    let updated_at_column = match existing_meta {
        Some(meta) => meta.updated_at_column.map(str::to_owned),
        None => table
            .columns
            .iter()
            .find(|col| col.name == "updated_at")
            .map(|col| col.name.clone()),
    };

    let json_nullable_columns = table
        .columns
        .iter()
        .filter(|col| col.nullable && matches!(col.type_class.as_str(), "json"))
        .map(|col| col.name.clone())
        .collect();

    let default_now_columns = table
        .columns
        .iter()
        .filter(|col| {
            col.default.as_deref().is_some_and(|expr| {
                let trimmed = expr.trim();
                trimmed.starts_with("CURRENT_TIMESTAMP") || trimmed == "now()"
            })
        })
        .map(|col| col.name.clone())
        .collect();

    ResolvedModel {
        name,
        table: table.table.clone(),
        id_column,
        id_kind,
        updated_at_column,
        json_nullable_columns,
        default_now_columns,
        fields,
    }
}

fn infer_id_meta(
    table: &IntrospectedTable,
    pk_cols: Option<&[String]>,
) -> (String, pg_types::generated::meta::IdKind) {
    use pg_types::generated::meta::IdKind;
    let Some(cols) = pk_cols else {
        return ("id".to_owned(), IdKind::None);
    };
    if cols.is_empty() {
        return ("id".to_owned(), IdKind::None);
    }
    if cols.len() > 1 {
        return (cols.join(","), IdKind::None);
    }
    let pk = &cols[0];
    let col = table.columns.iter().find(|c| &c.name == pk);
    let kind = match col {
        Some(c) if c.type_class == "uuid" => {
            if c.default
                .as_deref()
                .is_some_and(|expr| expr.contains("gen_random_uuid"))
            {
                IdKind::UuidV4
            } else {
                IdKind::UuidV7
            }
        }
        _ => IdKind::None,
    };
    (pk.clone(), kind)
}

fn resolve_field(table_name: &str, col: &IntrospectedColumn) -> ResolvedField {
    let logical_name = LEGACY_FIELD_NAMES
        .iter()
        .find(|(tbl, sql_col, _)| *tbl == table_name && *sql_col == col.name)
        .map(|(_, _, field)| (*field).to_owned())
        .unwrap_or_else(|| lower_camel(&col.name));

    let is_keyword = RUST_KEYWORDS.contains(&logical_name.as_str());
    let rust_name = if is_keyword {
        format!("r#{logical_name}")
    } else {
        logical_name.clone()
    };

    let (base_rust, catalog_type, is_list, enum_name) = map_column_type(&col.type_class);
    let mut rust_type = if is_list {
        format!("Vec<{base_rust}>")
    } else {
        base_rust
    };
    if col.nullable {
        rust_type = format!("Option<{rust_type}>");
    }

    let camel = lower_camel(&logical_name);
    let serde_rename = if camel != logical_name || is_keyword {
        Some(logical_name.clone())
    } else {
        None
    };
    let sqlx_rename = if col.name != logical_name {
        Some(col.name.clone())
    } else {
        None
    };

    ResolvedField {
        name: logical_name,
        rust_name,
        column: col.name.clone(),
        rust_type,
        serde_rename,
        sqlx_rename,
        catalog_type,
        nullable: col.nullable,
        is_list,
        enum_name,
    }
}

fn map_column_type(type_class: &str) -> (String, String, bool, Option<String>) {
    if let Some(inner) = type_class.strip_prefix("array:") {
        let (base, scalar, _, enum_name) = map_scalar_type(inner);
        return (base, scalar, true, enum_name);
    }
    let (base, scalar, _, enum_name) = map_scalar_type(type_class);
    (base, scalar, false, enum_name)
}

fn map_scalar_type(type_class: &str) -> (String, String, bool, Option<String>) {
    if let Some(enum_name) = type_class.strip_prefix("enum:") {
        return (
            format!("enums::{enum_name}"),
            "enum".to_owned(),
            false,
            Some(enum_name.to_owned()),
        );
    }
    let (rust, catalog) = match type_class {
        "uuid" => ("uuid::Uuid", "uuid"),
        "string" => ("String", "string"),
        "int" => ("i32", "int"),
        "bigint" => ("i64", "bigint"),
        "float" => ("f64", "float"),
        "decimal" => ("rust_decimal::Decimal", "decimal"),
        "boolean" => ("bool", "boolean"),
        "datetime" => ("chrono::DateTime<chrono::Utc>", "datetime"),
        "date" => ("chrono::NaiveDate", "date"),
        "time" => ("chrono::NaiveTime", "time"),
        "json" => ("serde_json::Value", "json"),
        "bytes" => ("Vec<u8>", "bytes"),
        other => {
            if other == "other:timestamp" {
                ("chrono::NaiveDateTime", "datetime")
            } else {
                ("String", "string")
            }
        }
    };
    (rust.to_owned(), catalog.to_owned(), false, None)
}

/// Wait: keep NaiveDateTime vs DateTime<Utc> exact per live PG type_name!
fn refine_datetime_type(fields: &mut [ResolvedField], table: &IntrospectedTable) {
    for (field, col) in fields.iter_mut().zip(table.columns.iter()) {
        if col.type_class == "datetime" {
            let base = if col.type_name.contains("with time zone")
                || col.type_name.starts_with("timestamptz")
            {
                "chrono::DateTime<chrono::Utc>"
            } else {
                "chrono::NaiveDateTime"
            };
            let mut ty = base.to_owned();
            if field.is_list {
                ty = format!("Vec<{ty}>");
            }
            if field.nullable {
                ty = format!("Option<{ty}>");
            }
            field.rust_type = ty;
        }
    }
}

fn render_enums(enums: &[&IntrospectedEnum], schema_version: u32) -> String {
    let mut lines = Vec::new();
    lines.extend(header("PostgreSQL enums", schema_version));
    lines.push(String::new());
    lines.push("#![allow(clippy::enum_variant_names)]".to_owned());
    lines.push("#![allow(clippy::upper_case_acronyms)]".to_owned());
    lines.push("#![allow(clippy::wrong_self_convention)]".to_owned());
    lines.push(String::new());

    for entry in enums {
        lines.push("#[derive(".to_owned());
        lines.push(
            "    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, sqlx::Type,"
                .to_owned(),
        );
        lines.push(")]".to_owned());
        lines.push(format!(
            "#[sqlx(type_name = \"{}\")]",
            escape_double_quoted_ident(&entry.name)
        ));
        lines.push(format!("pub enum {} {{", entry.name));
        for label in &entry.labels {
            let variant = upper_camel(label);
            if label != &variant {
                lines.push(format!("    #[serde(rename = {})]", rust_literal(label)));
                lines.push(format!("    #[sqlx(rename = {})]", rust_literal(label)));
            }
            lines.push(format!("    {variant},"));
        }
        lines.push("}".to_owned());
        lines.push(String::new());
        lines.push(format!("impl {} {{", entry.name));
        lines.push("    pub fn as_str(self) -> &'static str {".to_owned());
        lines.push("        match self {".to_owned());
        for label in &entry.labels {
            let variant = upper_camel(label);
            lines.push(format!(
                "            Self::{variant} => {},",
                rust_literal(label)
            ));
        }
        lines.push("        }".to_owned());
        lines.push("    }".to_owned());
        lines.push(String::new());
        lines.push("    pub fn from_db_str(value: &str) -> Option<Self> {".to_owned());
        lines.push("        match value {".to_owned());
        for label in &entry.labels {
            let variant = upper_camel(label);
            lines.push(format!(
                "            {} => Some(Self::{variant}),",
                rust_literal(label)
            ));
        }
        lines.push("            _ => None,".to_owned());
        lines.push("        }".to_owned());
        lines.push("    }".to_owned());
        lines.push("}".to_owned());
        lines.push(String::new());
    }

    lines.push(format!("pub const ENUM_COUNT: usize = {};", enums.len()));
    lines.push(String::new());
    lines.push("#[cfg(test)]".to_owned());
    lines.push("#[rustfmt::skip]".to_owned());
    lines.push("mod tests {".to_owned());
    lines.push("    use super::*;".to_owned());
    lines.push(String::new());
    lines.push("    #[test]".to_owned());
    lines.push("    fn enum_count_matches_generated() {".to_owned());
    lines.push(format!("        assert_eq!(ENUM_COUNT, {});", enums.len()));
    lines.push("    }".to_owned());
    for entry in enums {
        lines.push(String::new());
        lines.push("    #[test]".to_owned());
        lines.push(format!(
            "    fn {}_round_trips() {{",
            enum_test_name(&entry.name)
        ));
        lines.push("        let cases = [".to_owned());
        for label in &entry.labels {
            let variant = upper_camel(label);
            let lit = rust_literal(label);
            lines.push(format!(
                "            ({}::{variant}, {lit}, {lit}),",
                entry.name
            ));
        }
        lines.push("        ];".to_owned());
        lines.push("        for (variant, db_value, prisma_value) in cases {".to_owned());
        lines.push("            assert_eq!(variant.as_str(), db_value);".to_owned());
        lines.push(format!(
            "            assert_eq!({}::from_db_str(db_value), Some(variant));",
            entry.name
        ));
        lines.push(
            "            let encoded = serde_json::to_string(&variant).expect(\"enum serializes\");"
                .to_owned(),
        );
        lines.push(
            "            assert_eq!(encoded, format!(\"\\\"{prisma_value}\\\"\"));".to_owned(),
        );
        lines.push(format!(
            "            let decoded: {} = serde_json::from_str(&encoded).expect(\"enum deserializes\");",
            entry.name
        ));
        lines.push("            assert_eq!(decoded, variant);".to_owned());
        lines.push("        }".to_owned());
        lines.push("    }".to_owned());
    }
    lines.push("}".to_owned());
    lines.push(String::new());
    lines.join("\n")
}

fn render_models(models: &[ResolvedModel], schema_version: u32) -> String {
    let mut lines = Vec::new();
    lines.extend(header("PostgreSQL row models", schema_version));
    lines.push(
        "// Money columns map to `rust_decimal::Decimal`; `Float` maps to `f64` and is never"
            .to_owned(),
    );
    lines.push("// allowed for money.".to_owned());
    lines.push(String::new());
    lines.push("#![allow(non_snake_case)]".to_owned());
    lines.push("#![allow(clippy::struct_excessive_bools)]".to_owned());
    lines.push("#![allow(clippy::struct_field_names)]".to_owned());
    lines.push("#![allow(clippy::upper_case_acronyms)]".to_owned());
    lines.push(String::new());
    lines.push("use crate::generated::enums;".to_owned());
    lines.push(String::new());

    for model in models {
        lines.push(
            "#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, sqlx::FromRow)]"
                .to_owned(),
        );
        lines.push("#[serde(rename_all = \"camelCase\")]".to_owned());
        lines.push(format!("pub struct {} {{", model.name));
        for field in &model.fields {
            if let Some(rename) = &field.serde_rename {
                lines.push(format!("    #[serde(rename = {})]", rust_literal(rename)));
            }
            if let Some(rename) = &field.sqlx_rename {
                lines.push(format!("    #[sqlx(rename = {})]", rust_literal(rename)));
            }
            lines.push(format!("    pub {}: {},", field.rust_name, field.rust_type));
        }
        lines.push("}".to_owned());
        lines.push(String::new());
    }

    lines.push(format!("pub const MODEL_COUNT: usize = {};", models.len()));
    lines.push(String::new());
    lines.push("#[cfg(test)]".to_owned());
    lines.push("#[rustfmt::skip]".to_owned());
    lines.push("mod tests {".to_owned());
    lines.push("    use super::*;".to_owned());
    lines.push(String::new());
    lines.push("    fn assert_from_row<T>()".to_owned());
    lines.push("    where".to_owned());
    lines.push("        T: for<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow>,".to_owned());
    lines.push("    {".to_owned());
    lines.push("    }".to_owned());
    lines.push(String::new());
    lines.push("    #[test]".to_owned());
    lines.push("    fn model_count_matches_generated() {".to_owned());
    lines.push(format!(
        "        assert_eq!(MODEL_COUNT, {});",
        models.len()
    ));
    lines.push("    }".to_owned());
    lines.push(String::new());
    lines.push("    #[test]".to_owned());
    lines.push("    fn row_structs_implement_from_row() {".to_owned());
    for model in models {
        lines.push(format!("        assert_from_row::<{}>();", model.name));
    }
    lines.push("    }".to_owned());
    lines.push("}".to_owned());
    lines.push(String::new());
    lines.join("\n")
}

fn render_meta(models: &[ResolvedModel], schema_version: u32) -> String {
    use pg_types::generated::meta::IdKind;
    let mut lines = Vec::new();
    lines.extend(header("PostgreSQL table metadata", schema_version));
    lines.push(String::new());
    lines.push("#[derive(Debug, Clone, Copy, PartialEq, Eq)]".to_owned());
    lines.push("pub struct TableMeta {".to_owned());
    lines.push("    pub model: &'static str,".to_owned());
    lines.push("    pub table: &'static str,".to_owned());
    lines.push("    pub id_column: &'static str,".to_owned());
    lines.push("    pub id_kind: IdKind,".to_owned());
    lines.push("    pub updated_at_column: Option<&'static str>,".to_owned());
    lines.push("    pub json_nullable_columns: &'static [&'static str],".to_owned());
    lines.push("    pub default_now_columns: &'static [&'static str],".to_owned());
    lines.push("}".to_owned());
    lines.push(String::new());
    lines.push("#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]".to_owned());
    lines.push("pub enum IdKind {".to_owned());
    lines.push("    UuidV7,".to_owned());
    lines.push("    UuidV4,".to_owned());
    lines.push("    Cuid,".to_owned());
    lines.push("    None,".to_owned());
    lines.push("}".to_owned());
    lines.push(String::new());
    lines.push(format!(
        "pub const REQUIRED_SCHEMA_VERSION: u32 = {schema_version};"
    ));
    lines.push(format!(
        "pub const GENERATED_SCHEMA_VERSION: u32 = {schema_version};"
    ));
    lines.push(String::new());
    lines.push("#[rustfmt::skip]".to_owned());
    lines.push("pub const TABLES: &[TableMeta] = &[".to_owned());
    for model in models {
        lines.push("    TableMeta {".to_owned());
        lines.push(format!("        model: {},", rust_literal(&model.name)));
        lines.push(format!("        table: {},", rust_literal(&model.table)));
        lines.push(format!(
            "        id_column: {},",
            rust_literal(&model.id_column)
        ));
        let kind_str = match model.id_kind {
            IdKind::UuidV7 => "UuidV7",
            IdKind::UuidV4 => "UuidV4",
            IdKind::Cuid => "Cuid",
            IdKind::None => "None",
        };
        lines.push(format!("        id_kind: IdKind::{kind_str},"));
        let updated = match &model.updated_at_column {
            Some(col) => format!("Some({})", rust_literal(col)),
            None => "None".to_owned(),
        };
        lines.push(format!("        updated_at_column: {updated},"));
        lines.push(format!(
            "        json_nullable_columns: &[{}],",
            model
                .json_nullable_columns
                .iter()
                .map(|c| rust_literal(c))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        lines.push(format!(
            "        default_now_columns: &[{}],",
            model
                .default_now_columns
                .iter()
                .map(|c| rust_literal(c))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        lines.push("    },".to_owned());
    }
    lines.push("];".to_owned());
    lines.push(String::new());
    lines.push("#[cfg(test)]".to_owned());
    lines.push("#[rustfmt::skip]".to_owned());
    lines.push("mod tests {".to_owned());
    lines.push("    use super::*;".to_owned());
    lines.push(String::new());
    lines.push("    #[test]".to_owned());
    lines.push("    fn schema_versions_agree() {".to_owned());
    lines.push("        assert_eq!(REQUIRED_SCHEMA_VERSION, GENERATED_SCHEMA_VERSION);".to_owned());
    lines.push(format!(
        "        assert_eq!(GENERATED_SCHEMA_VERSION, {schema_version});"
    ));
    lines.push("    }".to_owned());
    lines.push(String::new());
    lines.push("    #[test]".to_owned());
    lines.push("    fn table_metadata_is_unique() {".to_owned());
    lines.push(format!(
        "        assert_eq!(TABLES.len(), {});",
        models.len()
    ));
    lines.push(
        "        let mut table_names = TABLES.iter().map(|entry| entry.table).collect::<Vec<_>>();"
            .to_owned(),
    );
    lines.push("        table_names.sort_unstable();".to_owned());
    lines.push("        table_names.dedup();".to_owned());
    lines.push("        assert_eq!(table_names.len(), TABLES.len());".to_owned());
    lines.push(
        "        let mut model_names = TABLES.iter().map(|entry| entry.model).collect::<Vec<_>>();"
            .to_owned(),
    );
    lines.push("        model_names.sort_unstable();".to_owned());
    lines.push("        model_names.dedup();".to_owned());
    lines.push("        assert_eq!(model_names.len(), TABLES.len());".to_owned());
    lines.push("    }".to_owned());
    lines.push("}".to_owned());
    lines.push(String::new());
    lines.join("\n")
}

fn render_catalog(
    models: &[ResolvedModel],
    enums: &[&IntrospectedEnum],
    schema_version: u32,
) -> String {
    let catalog = CatalogJson {
        schema_version,
        models: models
            .iter()
            .map(|model| CatalogModelJson {
                name: model.name.clone(),
                table: model.table.clone(),
                fields: model
                    .fields
                    .iter()
                    .map(|field| CatalogFieldJson {
                        name: field.name.clone(),
                        column: field.column.clone(),
                        scalar_type: field.catalog_type.clone(),
                        nullable: field.nullable,
                        list: field.is_list,
                        enum_name: field.enum_name.clone(),
                    })
                    .collect(),
            })
            .collect(),
        enums: enums
            .iter()
            .map(|entry| CatalogEnumJson {
                name: entry.name.clone(),
                db_name: entry.name.clone(),
                values: entry
                    .labels
                    .iter()
                    .map(|label| CatalogEnumValueJson {
                        name: label.clone(),
                        db_value: label.clone(),
                    })
                    .collect(),
            })
            .collect(),
    };
    let mut text = serde_json::to_string_pretty(&catalog).unwrap_or_else(|_| "{}".to_owned());
    text.push('\n');
    text
}

fn header(subject: &str, schema_version: u32) -> Vec<String> {
    vec![
        "// @generated by `core-rs schema codegen --write-pg-types` from live PostgreSQL introspection.".to_owned(),
        "// Do not edit this file by hand: run `core-rs schema codegen --write-pg-types` after a migration.".to_owned(),
        format!("// {subject} (schema version {schema_version})."),
    ]
}

fn escape_double_quoted_ident(value: &str) -> String {
    format!(
        "\\\"{}\\\"",
        value.replace('\\', "\\\\").replace('"', "\\\"")
    )
}

fn upper_camel(value: &str) -> String {
    value
        .split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            if part
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => {
                        let rest: String = chars.as_str().to_ascii_lowercase();
                        format!("{first}{rest}")
                    }
                    None => String::new(),
                }
            } else {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            }
        })
        .collect()
}

fn lower_camel(value: &str) -> String {
    if !value.contains('_') {
        let mut chars = value.chars();
        return match chars.next() {
            Some(first) => format!("{}{}", first.to_ascii_lowercase(), chars.as_str()),
            None => String::new(),
        };
    }
    let parts: Vec<&str> = value.split('_').filter(|part| !part.is_empty()).collect();
    if parts.is_empty() {
        return value.to_owned();
    }
    let mut out = String::new();
    let mut first_chars = parts[0].chars();
    if let Some(first) = first_chars.next() {
        out.push(first.to_ascii_lowercase());
        out.push_str(first_chars.as_str());
    }
    for part in &parts[1..] {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

fn singular_pascal_case(table: &str) -> String {
    let singular = if let Some(stem) = table.strip_suffix("ies") {
        format!("{stem}y")
    } else if table.ends_with("statuses") || table.ends_with("aliases") || table.ends_with("boxes")
    {
        table.trim_end_matches("es").to_owned()
    } else if table.ends_with('s') && !table.ends_with("ss") && !table.ends_with("status") {
        table.trim_end_matches('s').to_owned()
    } else {
        table.to_owned()
    };
    singular
        .split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect()
}

fn enum_test_name(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::with_capacity(name.len() + 4);
    for (i, &ch) in chars.iter().enumerate() {
        if i > 0 {
            let prev = chars[i - 1];
            let next = chars.get(i + 1).copied();
            let boundary = (prev.is_ascii_lowercase() || prev.is_ascii_digit())
                && ch.is_ascii_uppercase()
                || (prev.is_ascii_uppercase()
                    && ch.is_ascii_uppercase()
                    && next.is_some_and(|n| n.is_ascii_lowercase()));
            if boundary {
                out.push('_');
            }
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}
