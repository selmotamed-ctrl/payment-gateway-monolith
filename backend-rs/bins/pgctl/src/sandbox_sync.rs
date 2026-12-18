//! `pgctl sandbox sync`: copy reference/catalog data from the LIVE database into the SANDBOX
//! database (`E-F19`).
//!
//! The command is deliberately narrow:
//!
//! - the table set is the compiled-in live allowlist [`pg_config::SANDBOX_SYNC_SAFE_TABLES`]; PII,
//!   credential, token, ledger and merchant-balance tables are refused before a connection opens;
//! - the target database must carry `system_execution_plane.plane = 'SANDBOX'` and the source
//!   `plane = 'LIVE'`, so a swapped pair of URLs cannot copy sandbox state into production;
//! - the LIVE and SANDBOX schemas are introspected (tables, non-generated columns, primary key)
//!   before any row moves; a table missing in either database, a column mismatch or a table without
//!   a primary key is skipped and reported, never silently half-copied;
//! - rows are streamed with `COPY … TO STDOUT` into a staging table in the SANDBOX transaction and
//!   merged with `INSERT … ON CONFLICT (pk) DO UPDATE`. Reference rows are updated, never truncated
//!   (the retired TypeScript tool used `TRUNCATE … CASCADE`, which could delete sandbox-only state
//!   and silently drop dependent rows);
//! - the merge, the `sandbox_sync_audits` row and the `system_execution_plane.live_sync_revision`
//!   bump commit together, so a failed sync leaves no partial rows and no audit claim behind.
//!
//! The staging schema is created and dropped inside the transaction. The operator role therefore
//! needs `CREATE` on the SANDBOX database (the owner role has it); `DATABASE_URL` for the sandbox
//! is normally the owner URL for this command, not the transaction-pooled application URL.

#![forbid(unsafe_code)]

use std::str::FromStr;

use futures_util::TryStreamExt;
use pg_config::SandboxSyncPlan;
use serde::Serialize;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgPool, Row};

/// Staging schema created, used and dropped inside the SANDBOX transaction.
const STAGING_SCHEMA: &str = "pgctl_sync_staging";
/// Audit table written by every executed sync.
const AUDIT_TABLE: &str = "sandbox_sync_audits";

/// One table of the schema introspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveTable {
    /// Unquoted table name (`currencies`).
    pub table: String,
    /// Non-generated columns in catalogue order.
    pub columns: Vec<String>,
    /// Primary-key columns in key order.
    pub primary_key: Vec<String>,
}

/// One merged table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TableSyncSummary {
    /// Table name.
    pub table: String,
    /// LIVE rows copied and merged.
    pub rows: u64,
    /// Primary-key columns used for the conflict target.
    pub primary_key: Vec<String>,
}

/// One allowlisted table that was not copied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkippedTable {
    /// Table name.
    pub table: String,
    /// Why it was skipped.
    pub reason: String,
}

/// Result of an executed sync (also stored in `sandbox_sync_audits.summary_json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SandboxSyncSummary {
    /// `database@server` identity of the LIVE connection.
    pub source_database: String,
    /// `database@server` identity of the SANDBOX connection.
    pub target_database: String,
    /// `live_sync_revision` before this sync.
    pub previous_revision: i32,
    /// `live_sync_revision` recorded by this sync (unchanged when nothing was copied).
    pub blueprint_revision: i32,
    /// Merged tables.
    pub tables: Vec<TableSyncSummary>,
    /// Skipped tables (missing, drifting or without a primary key).
    pub skipped: Vec<SkippedTable>,
    /// Operator-facing note (`None` when every allowlisted table was merged).
    pub note: Option<String>,
}

/// Tables whose raw rows are intentionally excluded from the raw-copy allowlist even if a
/// caller names them. Provider classification/provenance is immutable by trigger and must be
/// provisioned through the provider seed/bootstrap (`seed sandbox-providers`), never copied from
/// Live; a raw PK copy would bypass credential/output scoping and trip the database trigger.
const SEMANTIC_SYNC_EXCLUDED_TABLES: &[(&str, &str)] = &[(
    "gateways",
    "provider classification is immutable provisioned data (seed sandbox-providers); gateways are never raw-copied",
)];

/// Apply the semantic exclusions to a planned raw table list.
fn semantic_sync_tables(allowed: &[String]) -> (Vec<String>, Vec<SkippedTable>) {
    let mut keep = Vec::new();
    let mut skipped = Vec::new();
    for table in allowed {
        if let Some((_, reason)) = SEMANTIC_SYNC_EXCLUDED_TABLES
            .iter()
            .find(|(name, _)| *name == table.as_str())
        {
            skipped.push(SkippedTable {
                table: table.clone(),
                reason: (*reason).to_owned(),
            });
        } else {
            keep.push(table.clone());
        }
    }
    (keep, skipped)
}

/// Execute a reference sync from LIVE into SANDBOX.
///
/// The caller has already computed [`SandboxSyncPlan`] from the requested tables, so the allowlist
/// and the forbidden-table refusal cannot drift between the CLI and this module.
pub async fn execute(
    live_url: &str,
    sandbox_url: &str,
    plan: &SandboxSyncPlan,
) -> Result<SandboxSyncSummary, String> {
    if !plan.rejected_tables.is_empty() {
        return Err(format!(
            "refusing protected/PII/ledger tables: {}",
            plan.rejected_tables.join(", ")
        ));
    }
    let live_url = live_url.trim();
    let sandbox_url = sandbox_url.trim();
    ensure_distinct_urls(live_url, sandbox_url)?;

    let live = connect(live_url, "LIVE").await?;
    let sandbox = connect(sandbox_url, "SANDBOX").await?;
    let source_identity = database_identity(&live, "LIVE").await?;
    let target_identity = database_identity(&sandbox, "SANDBOX").await?;
    if source_identity == target_identity {
        return Err(format!(
            "refusing to sync {source_identity} onto itself: the LIVE and SANDBOX URLs resolve to \
             the same database"
        ));
    }
    require_plane(&live, "LIVE", &source_identity).await?;
    require_plane(&sandbox, "SANDBOX", &target_identity).await?;

    let (effective_allowed, mut skipped) = semantic_sync_tables(&plan.allowed_tables);
    let live_tables = introspect(&live, &effective_allowed, "LIVE").await?;
    let target_tables = introspect(&sandbox, &effective_allowed, "SANDBOX").await?;
    let mut copyable = Vec::new();
    for table in &live_tables {
        match check_table(table, &target_tables) {
            Ok(()) => copyable.push(table.clone()),
            Err(reason) => skipped.push(SkippedTable {
                table: table.table.clone(),
                reason,
            }),
        }
    }
    let empty_allowlist = effective_allowed.is_empty();
    let nothing_copied = copyable.is_empty();

    let mut tx = sandbox
        .begin()
        .await
        .map_err(|error| format!("SANDBOX: cannot begin the sync transaction: {error}"))?;
    sqlx::query("SET LOCAL statement_timeout = '15min'")
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("SANDBOX: cannot set statement_timeout: {error}"))?;
    if !nothing_copied {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE SCHEMA IF NOT EXISTS \"{STAGING_SCHEMA}\""
        )))
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            format!(
                "SANDBOX: cannot create the staging schema {STAGING_SCHEMA} (the role needs CREATE \
                 on the database): {error}"
            )
        })?;
    }
    let previous_revision = read_revision(&mut tx).await?;
    let blueprint_revision = if nothing_copied {
        previous_revision
    } else {
        previous_revision.saturating_add(1)
    };
    let note = if empty_allowlist && skipped.is_empty() {
        Some(
            "empty allowlist: no table was requested, so nothing was copied; this audit row \
             records the attempt explicitly"
                .to_owned(),
        )
    } else if effective_allowed.is_empty() {
        Some(format!(
            "nothing was copied: every requested table is excluded from raw semantic sync ({})",
            skipped
                .iter()
                .map(|entry| format!("{}: {}", entry.table, entry.reason))
                .collect::<Vec<_>>()
                .join("; ")
        ))
    } else if nothing_copied {
        Some(format!(
            "nothing was copied: every allowlisted table was skipped ({})",
            skipped
                .iter()
                .map(|entry| format!("{}: {}", entry.table, entry.reason))
                .collect::<Vec<_>>()
                .join("; ")
        ))
    } else if skipped.is_empty() {
        None
    } else {
        Some(format!(
            "{} table(s) were not copied; see the skipped list and the audit summary",
            skipped.len()
        ))
    };
    let mut summary = SandboxSyncSummary {
        source_database: source_identity,
        target_database: target_identity,
        previous_revision,
        blueprint_revision,
        tables: Vec::with_capacity(copyable.len()),
        skipped,
        note,
    };

    for table in &copyable {
        let data = copy_out(&live, table).await?;
        let rows = count_copy_rows(&data);
        stage_and_merge(&mut tx, table, &data).await?;
        summary.tables.push(TableSyncSummary {
            table: table.table.clone(),
            rows,
            primary_key: table.primary_key.clone(),
        });
    }

    write_audit(&mut tx, &summary).await?;
    if !nothing_copied {
        sqlx::query(
            "UPDATE system_execution_plane \
                SET live_sync_revision = $1, last_synced_from_live = NOW(), updated_at = NOW() \
              WHERE id = 1",
        )
        .bind(blueprint_revision)
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("SANDBOX: cannot record the sync revision: {error}"))?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DROP SCHEMA IF EXISTS \"{STAGING_SCHEMA}\""
        )))
        .execute(&mut *tx)
        .await
        .map_err(|error| format!("SANDBOX: cannot drop the staging schema: {error}"))?;
    }
    tx.commit()
        .await
        .map_err(|error| format!("SANDBOX: cannot commit the sync: {error}"))?;

    Ok(summary)
}

async fn connect(url: &str, label: &str) -> Result<PgPool, String> {
    let options = PgConnectOptions::from_str(url)
        .map_err(|error| format!("{label}: invalid PostgreSQL URL: {error}"))?;
    PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|error| format!("{label}: cannot connect: {error}"))
}

/// Refuse empty or identical URLs before a connection opens.
pub fn ensure_distinct_urls(live_url: &str, sandbox_url: &str) -> Result<(), String> {
    if live_url.is_empty() || sandbox_url.is_empty() {
        return Err("sandbox sync requires a LIVE and a SANDBOX database URL".to_owned());
    }
    if live_url == sandbox_url {
        return Err(
            "refusing to sync a database onto itself: the LIVE and SANDBOX URLs are identical"
                .to_owned(),
        );
    }
    Ok(())
}

async fn database_identity(pool: &PgPool, label: &str) -> Result<String, String> {
    let row = sqlx::query(
        "SELECT current_database() AS database, \
                COALESCE(inet_server_addr()::text, 'local') AS server",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| format!("{label}: cannot read the database identity: {error}"))?;
    let database: String = row.try_get("database").unwrap_or_default();
    let server: String = row.try_get("server").unwrap_or_default();
    if database.is_empty() {
        return Err(format!("{label}: the database did not report its name"));
    }
    Ok(format!("{database}@{server}"))
}

/// Refuse a swapped plane pair: a sandbox sync must never write to a LIVE database.
async fn require_plane(pool: &PgPool, expected: &str, identity: &str) -> Result<(), String> {
    let row = sqlx::query("SELECT plane FROM system_execution_plane WHERE id = 1")
        .fetch_optional(pool)
        .await
        .map_err(|error| format!("{identity}: cannot read system_execution_plane: {error}"))?;
    let Some(row) = row else {
        return Err(format!(
            "{identity}: system_execution_plane row 1 is missing; apply the committed migrations \
             before syncing"
        ));
    };
    let plane: String = row.try_get("plane").unwrap_or_default();
    if plane != expected {
        return Err(format!(
            "{identity}: expected a {expected} database but the plane fence says {plane}; \
             refusing to copy reference data across execution planes"
        ));
    }
    Ok(())
}

async fn introspect(
    pool: &PgPool,
    tables: &[String],
    label: &str,
) -> Result<Vec<LiveTable>, String> {
    let columns = sqlx::query(
        "SELECT table_name, column_name \
           FROM information_schema.columns \
          WHERE table_schema = 'public' AND table_name::text = ANY($1) AND is_generated = 'NEVER' \
          ORDER BY table_name, ordinal_position",
    )
    .bind(tables.to_vec())
    .fetch_all(pool)
    .await
    .map_err(|error| format!("{label}: cannot read information_schema.columns: {error}"))?;
    let mut grouped: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for row in columns {
        let table: String = row.try_get("table_name").unwrap_or_default();
        let column: String = row.try_get("column_name").unwrap_or_default();
        grouped.entry(table).or_default().push(column);
    }

    let primary = sqlx::query(
        "SELECT c.relname AS table_name, a.attname AS column_name, \
                array_position(i.indkey::int2[], a.attnum) AS position \
           FROM pg_index i \
           JOIN pg_class c ON c.oid = i.indrelid \
           JOIN pg_namespace n ON n.oid = c.relnamespace \
           JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = ANY(i.indkey) \
          WHERE n.nspname = 'public' AND c.relname::text = ANY($1) AND i.indisprimary \
          ORDER BY c.relname, position",
    )
    .bind(tables.to_vec())
    .fetch_all(pool)
    .await
    .map_err(|error| format!("{label}: cannot read the primary keys: {error}"))?;
    let mut keys: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for row in primary {
        let table: String = row.try_get("table_name").unwrap_or_default();
        let column: String = row.try_get("column_name").unwrap_or_default();
        keys.entry(table).or_default().push(column);
    }

    Ok(tables
        .iter()
        .map(|table| LiveTable {
            table: table.clone(),
            columns: grouped.remove(table).unwrap_or_default(),
            primary_key: keys.remove(table).unwrap_or_default(),
        })
        .collect())
}

fn check_table(live: &LiveTable, target: &[LiveTable]) -> Result<(), String> {
    if live.columns.is_empty() {
        return Err("missing from the LIVE schema".to_owned());
    }
    if live.primary_key.is_empty() {
        return Err("no primary key (an upsert conflict target is required)".to_owned());
    }
    let Some(remote) = target
        .iter()
        .find(|candidate| candidate.table == live.table)
    else {
        return Err("missing from the SANDBOX schema".to_owned());
    };
    if remote.columns.is_empty() {
        return Err("missing from the SANDBOX schema".to_owned());
    }
    if remote.columns != live.columns {
        return Err(
            "different columns in LIVE and SANDBOX; deploy both sides from the same migration set"
                .to_owned(),
        );
    }
    if remote.primary_key != live.primary_key {
        return Err("different primary key in LIVE and SANDBOX".to_owned());
    }
    Ok(())
}

async fn read_revision(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Result<i32, String> {
    let row = sqlx::query(
        "SELECT live_sync_revision FROM system_execution_plane WHERE id = 1 FOR UPDATE",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| format!("SANDBOX: cannot lock live_sync_revision: {error}"))?;
    Ok(row.try_get::<i32, _>("live_sync_revision").unwrap_or(0))
}

/// Stream one table out of LIVE in PostgreSQL `COPY` text format.
async fn copy_out(live: &PgPool, table: &LiveTable) -> Result<Vec<u8>, String> {
    let columns = quoted_list(&table.columns);
    let sql = format!(
        "COPY (SELECT {columns} FROM public.{}) TO STDOUT",
        quote_ident(&table.table)
    );
    let mut connection = live
        .acquire()
        .await
        .map_err(|error| format!("LIVE: cannot acquire a connection: {error}"))?;
    let mut stream = connection
        .copy_out_raw(&sql)
        .await
        .map_err(|error| format!("LIVE: cannot copy {} out: {error}", table.table))?;
    let mut data = Vec::new();
    while let Some(chunk) = stream
        .try_next()
        .await
        .map_err(|error| format!("LIVE: cannot read the {} copy stream: {error}", table.table))?
    {
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

/// Copy the `COPY` text bytes into a staging table and merge them into the target table.
async fn stage_and_merge(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    table: &LiveTable,
    data: &[u8],
) -> Result<(), String> {
    let target = quote_ident(&table.table);
    let staging = format!("\"{STAGING_SCHEMA}\".{target}");
    let columns = quoted_list(&table.columns);
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP TABLE IF EXISTS {staging}; \
         CREATE TABLE {staging} (LIKE public.{target})"
    )))
    .execute(&mut **tx)
    .await
    .map_err(|error| format!("SANDBOX: cannot create {staging}: {error}"))?;
    let copy_sql = format!("COPY {staging} ({columns}) FROM STDIN");
    let mut copy = tx
        .copy_in_raw(&copy_sql)
        .await
        .map_err(|error| format!("SANDBOX: cannot copy into {staging}: {error}"))?;
    copy.send(data)
        .await
        .map_err(|error| format!("SANDBOX: cannot stream rows into {staging}: {error}"))?;
    copy.finish()
        .await
        .map_err(|error| format!("SANDBOX: cannot finish the copy into {staging}: {error}"))?;

    let updatable: Vec<&String> = table
        .columns
        .iter()
        .filter(|column| !table.primary_key.contains(column))
        .collect();
    let conflict = if updatable.is_empty() {
        "ON CONFLICT DO NOTHING".to_owned()
    } else {
        format!(
            "ON CONFLICT ({}) DO UPDATE SET {}",
            quoted_list(&table.primary_key),
            updatable
                .iter()
                .map(|column| format!("{} = EXCLUDED.{}", quote_ident(column), quote_ident(column)))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO public.{target} ({columns}) SELECT {columns} FROM {staging} {conflict}"
    )))
    .execute(&mut **tx)
    .await
    .map_err(|error| format!("SANDBOX: cannot merge {}: {error}", table.table))?;
    sqlx::query(sqlx::AssertSqlSafe(format!("DROP TABLE {staging}")))
        .execute(&mut **tx)
        .await
        .map_err(|error| format!("SANDBOX: cannot drop {staging}: {error}"))?;
    Ok(())
}

async fn write_audit(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    summary: &SandboxSyncSummary,
) -> Result<(), String> {
    let encoded = serde_json::to_value(summary)
        .map_err(|error| format!("cannot encode the sync summary: {error}"))?;
    sqlx::query(
        "INSERT INTO public.sandbox_sync_audits \
         (id, sync_type, actor_id, actor_role, blueprint_revision, summary_json) \
         VALUES (gen_random_uuid()::text, 'REFERENCE_SYNC', NULL, 'pgctl', $1, $2)",
    )
    .bind(summary.blueprint_revision)
    .bind(sqlx::types::Json(encoded))
    .execute(&mut **tx)
    .await
    .map_err(|error| format!("SANDBOX: cannot write {AUDIT_TABLE}: {error}"))?;
    Ok(())
}

/// CP437-safe `COPY` text rows end with `\n`; embedded newlines are escaped as `\n`.
#[must_use]
pub fn count_copy_rows(data: &[u8]) -> u64 {
    data.iter().filter(|byte| **byte == b'\n').count() as u64
}

fn quoted_list(columns: &[String]) -> String {
    columns
        .iter()
        .map(|column| quote_ident(column))
        .collect::<Vec<_>>()
        .join(", ")
}

fn quote_ident(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> LiveTable {
        LiveTable {
            table: "currencies".to_owned(),
            columns: vec![
                "code".to_owned(),
                "minor_unit".to_owned(),
                "active".to_owned(),
            ],
            primary_key: vec!["code".to_owned()],
        }
    }

    #[test]
    fn gateways_are_excluded_from_semantic_sync() {
        let (kept, skipped) =
            semantic_sync_tables(&["currencies".to_owned(), "gateways".to_owned()]);
        assert_eq!(kept, vec!["currencies".to_owned()]);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].table, "gateways");
        assert!(skipped[0].reason.contains("immutable"));
        let (kept, skipped) = semantic_sync_tables(&["gateways".to_owned()]);
        assert!(kept.is_empty());
        assert_eq!(skipped.len(), 1);
    }

    #[test]
    fn a_dry_run_plan_keeps_only_safe_tables() {
        let plan = pg_config::plan_sandbox_sync(&["currencies", "gateways", "users"], true);
        assert_eq!(plan.allowed_tables, vec!["currencies", "gateways"]);
        assert_eq!(plan.rejected_tables, vec!["users"]);
        assert!(plan.dry_run);
    }

    #[test]
    fn the_allowlist_is_the_live_catalog() {
        assert!(pg_config::SANDBOX_SYNC_SAFE_TABLES.contains(&"currencies"));
        assert!(pg_config::SANDBOX_SYNC_SAFE_TABLES.contains(&"gateways"));
        assert!(!pg_config::SANDBOX_SYNC_SAFE_TABLES.contains(&"users"));
    }

    #[test]
    fn a_table_without_a_primary_key_is_skipped_not_truncated() {
        let mut live = table();
        live.primary_key.clear();
        let reason = check_table(&live, &[table()]).expect_err("no pk");
        assert!(reason.contains("no primary key"));
    }

    #[test]
    fn a_table_missing_from_the_target_is_skipped() {
        let reason = check_table(&table(), &[]).expect_err("missing");
        assert!(reason.contains("SANDBOX"));
    }

    #[test]
    fn an_identical_or_empty_target_is_refused_before_connecting() {
        let url = "postgresql://app:secret@db-1:5432/payment_gateway_sandbox";
        let error = ensure_distinct_urls(url, url).expect_err("same url");
        assert!(error.contains("identical"), "{error}");
        assert!(ensure_distinct_urls("", url).is_err());
        assert!(ensure_distinct_urls(
            "postgresql://app@db-1/payment_gateway_prod",
            "postgresql://app@db-1/payment_gateway_sandbox"
        )
        .is_ok());
    }

    #[test]
    fn an_empty_allowlist_still_produces_an_audit_payload_with_a_note() {
        let summary = SandboxSyncSummary {
            source_database: "payment_gateway_prod@10.0.0.21".to_owned(),
            target_database: "payment_gateway_sandbox@10.0.0.21".to_owned(),
            previous_revision: 9,
            blueprint_revision: 9,
            tables: Vec::new(),
            skipped: Vec::new(),
            note: Some(
                "empty allowlist: no table was requested, so nothing was copied; this audit row \
                 records the attempt explicitly"
                    .to_owned(),
            ),
        };
        let value = serde_json::to_value(&summary).expect("json");
        assert_eq!(value["blueprint_revision"], 9);
        assert!(value["note"]
            .as_str()
            .is_some_and(|note| note.contains("empty allowlist")));
        assert!(value["tables"].as_array().is_some_and(Vec::is_empty));
    }

    #[test]
    fn schema_drift_is_skipped() {
        let mut remote = table();
        remote.columns.pop();
        let reason = check_table(&table(), &[remote]).expect_err("drift");
        assert!(reason.contains("different columns"));
    }

    #[test]
    fn identifiers_are_escaped() {
        assert_eq!(quote_ident("a\"b"), "\"a\"\"b\"");
        assert_eq!(
            quoted_list(&["a".to_owned(), "b".to_owned()]),
            "\"a\", \"b\""
        );
    }

    #[test]
    fn copy_rows_are_counted_by_newline() {
        assert_eq!(count_copy_rows(b""), 0);
        assert_eq!(count_copy_rows(b"a\nb\n"), 2);
        assert_eq!(count_copy_rows(b"a\\nb\n"), 1);
    }

    #[test]
    fn the_summary_serializes_the_audit_payload() {
        let summary = SandboxSyncSummary {
            source_database: "payment_gateway_prod@10.0.0.21".to_owned(),
            target_database: "payment_gateway_sandbox@10.0.0.21".to_owned(),
            previous_revision: 4,
            blueprint_revision: 5,
            tables: vec![TableSyncSummary {
                table: "currencies".to_owned(),
                rows: 8,
                primary_key: vec!["code".to_owned()],
            }],
            skipped: Vec::new(),
            note: None,
        };
        let value = serde_json::to_value(&summary).expect("json");
        assert_eq!(value["previous_revision"], 4);
        assert_eq!(value["tables"][0]["table"], "currencies");
    }
}
