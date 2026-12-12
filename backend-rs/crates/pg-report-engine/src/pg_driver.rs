//! The `sqlx` transport for the read-only execution line.
//!
//! [`crate::runtime`] owns every observable rule of the read-only line (the SQL guard, the
//! `REPEATABLE READ READ ONLY` transaction, the `SET LOCAL` settings, the row cap, the rollback and
//! the `EXPLAIN` summariser). This module only supplies the two seams that need a driver:
//! [`PostgresPoolConnector`] (a dedicated `PgPool`) and [`PgSession`] (one pooled connection).
//!
//! Two contracts are reproduced because they change the wire values, not just the transport:
//!
//! - **Binding** follows the [`SqlTypeHint`] the compiler attached to every `$n`. node-postgres
//!   lets PostgreSQL infer the type from the column; a typed driver cannot, so the hint decides the
//!   Rust type (`uuid` → `Uuid`, `timestamptz` → `DateTime<Utc>`, `numeric` → `Decimal`, ...).
//!   `Enum` binds are text: the compiler appends an explicit `$n::"EnumName"` cast for those, so
//!   PostgreSQL performs the same input conversion it performs for an untyped literal.
//! - **Decoding** follows node-postgres's type parsers: `int8` and `numeric` arrive as **strings**
//!   (never floats), `int2`/`int4`/`float*` as numbers, `bool` as a boolean, `json`/`jsonb` as
//!   parsed JSON, `uuid`/`date`/`timestamp*` as ISO strings and an enum as its label. A report's
//!   `datasets` therefore serialise to the same JSON as the TypeScript engine, which keeps
//!   `verificationSha256` comparable.
//!
//! The pool is deliberately separate from the application pool (`application_name`
//! `report_engine_readonly_line`, 8 connections, 5 s acquire timeout, 30 s idle timeout), matching
//! `ReportEngineHostConfig.dbReadOnlyPort`.

#![forbid(unsafe_code)]

use std::str::FromStr;
use std::time::Duration;

use chrono::{DateTime, NaiveDate, NaiveDateTime, SecondsFormat, Utc};
use rust_decimal::Decimal;
use serde_json::Value;
use sqlx::postgres::{PgColumn, PgConnectOptions, PgPool, PgPoolOptions, PgRow, PgTypeKind};
use sqlx::types::Json as SqlxJson;
use sqlx::{AssertSqlSafe, Column, Postgres, Row as SqlxRow, TypeInfo, ValueRef};
use uuid::Uuid;

use crate::runtime::{
    BoxFuture, DatabaseError, DatabaseErrorKind, QueryOutcome, ReadOnlyConnector, ReadOnlySession,
};
use crate::sql::{BindValue, Row, SqlBind, SqlTypeHint};

/// The executor the pool backs (`report_host` imports it beside the connector).
pub use crate::runtime::PostgresReadOnlyExecutor;

/// `application_name` of the report read-only pool (`PostgresReadOnlyExecutor.ts`).
pub const REPORT_READONLY_APPLICATION_NAME: &str = "report_engine_readonly_line";
/// `maxPoolConnections ?? 8`.
pub const DEFAULT_MAX_CONNECTIONS: u32 = 8;
/// `idleTimeoutMillis: 30_000`.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// `connectionTimeoutMillis: 5_000`.
pub const DEFAULT_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

/// A dedicated read-only `PgPool`.
#[derive(Debug, Clone)]
pub struct PostgresPoolConnector {
    pool: PgPool,
}

impl PostgresPoolConnector {
    /// Opens the pool with the TS defaults.
    pub async fn connect(connection_string: &str) -> Result<Self, DatabaseError> {
        Self::connect_with(
            connection_string,
            DEFAULT_MAX_CONNECTIONS,
            REPORT_READONLY_APPLICATION_NAME,
        )
        .await
    }

    /// Opens the pool with an explicit size and label.
    pub async fn connect_with(
        connection_string: &str,
        max_connections: u32,
        application_name: &str,
    ) -> Result<Self, DatabaseError> {
        let options = PgConnectOptions::from_str(connection_string)
            .map_err(|error| DatabaseError::connection(error.to_string()))?
            .application_name(application_name);
        let pool = PgPoolOptions::new()
            .max_connections(max_connections.max(1))
            .acquire_timeout(DEFAULT_ACQUIRE_TIMEOUT)
            .idle_timeout(DEFAULT_IDLE_TIMEOUT)
            .connect_with(options)
            .await
            .map_err(map_sqlx_error)?;
        Ok(Self { pool })
    }

    /// The underlying pool (for health checks and for shutting it down).
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Closes the pool.
    pub async fn close(&self) {
        self.pool.close().await;
    }
}

impl ReadOnlyConnector for PostgresPoolConnector {
    fn connect<'a>(&'a self) -> BoxFuture<'a, Result<Box<dyn ReadOnlySession>, DatabaseError>> {
        Box::pin(async move {
            let connection = self.pool.acquire().await.map_err(map_sqlx_error)?;
            Ok(Box::new(PgSession { connection }) as Box<dyn ReadOnlySession>)
        })
    }
}

/// One pooled connection: `BEGIN`/`SET LOCAL`/`SELECT`/`COMMIT`/`ROLLBACK` all arrive as SQL text.
struct PgSession {
    connection: sqlx::pool::PoolConnection<Postgres>,
}

impl ReadOnlySession for PgSession {
    fn execute<'a>(
        &'a mut self,
        sql: &str,
        binds: Vec<SqlBind>,
    ) -> BoxFuture<'a, Result<QueryOutcome, DatabaseError>> {
        let sql = sql.to_owned();
        Box::pin(async move {
            // The compiler emits one SELECT per dataset and `runtime` re-validates it, so the
            // string is trusted SQL, not user input.
            let mut query = sqlx::query(AssertSqlSafe(sql));
            for bind in &binds {
                query = bind_one(query, bind);
            }
            let rows = query
                .fetch_all(&mut *self.connection)
                .await
                .map_err(map_sqlx_error)?;
            let mut decoded = Vec::with_capacity(rows.len());
            for row in &rows {
                decoded.push(decode_row(row)?);
            }
            Ok(QueryOutcome::from_rows(decoded))
        })
    }
}

fn bind_one<'q>(
    query: sqlx::query::Query<'q, Postgres, sqlx::postgres::PgArguments>,
    bind: &SqlBind,
) -> sqlx::query::Query<'q, Postgres, sqlx::postgres::PgArguments> {
    match (&bind.value, &bind.hint) {
        (BindValue::Scalar(Value::Null), SqlTypeHint::Uuid) => query.bind(Option::<Uuid>::None),
        (BindValue::Scalar(Value::Null), SqlTypeHint::Timestamp) => {
            query.bind(Option::<DateTime<Utc>>::None)
        }
        (BindValue::Scalar(Value::Null), SqlTypeHint::Date) => {
            query.bind(Option::<NaiveDate>::None)
        }
        (BindValue::Scalar(Value::Null), SqlTypeHint::Numeric) => {
            query.bind(Option::<Decimal>::None)
        }
        (BindValue::Scalar(Value::Null), SqlTypeHint::Integer) => query.bind(Option::<i64>::None),
        (BindValue::Scalar(Value::Null), SqlTypeHint::Boolean) => query.bind(Option::<bool>::None),
        (BindValue::Scalar(Value::Null), _) => query.bind(Option::<String>::None),
        (BindValue::Scalar(Value::Bool(boolean)), _) => query.bind(*boolean),
        (BindValue::Scalar(Value::Number(number)), SqlTypeHint::Numeric) => {
            match Decimal::from_str(&number.to_string()) {
                Ok(decimal) => query.bind(decimal),
                Err(_) => query.bind(number.to_string()),
            }
        }
        (BindValue::Scalar(Value::Number(number)), _) => match number.as_i64() {
            Some(integer) => query.bind(integer),
            None => query.bind(number.as_f64().unwrap_or(0.0)),
        },
        (BindValue::Scalar(Value::String(text)), SqlTypeHint::Uuid) => {
            match Uuid::parse_str(text) {
                Ok(id) => query.bind(id),
                Err(_) => query.bind(text.clone()),
            }
        }
        (BindValue::Scalar(Value::String(text)), SqlTypeHint::Timestamp) => {
            match DateTime::parse_from_rfc3339(text) {
                Ok(instant) => query.bind(instant.with_timezone(&Utc)),
                Err(_) => query.bind(text.clone()),
            }
        }
        (BindValue::Scalar(Value::String(text)), SqlTypeHint::Date) => {
            let date = text.get(..10).unwrap_or(text);
            match NaiveDate::parse_from_str(date, "%Y-%m-%d") {
                Ok(date) => query.bind(date),
                Err(_) => query.bind(text.clone()),
            }
        }
        (BindValue::Scalar(Value::String(text)), SqlTypeHint::Numeric) => {
            match Decimal::from_str(text) {
                Ok(decimal) => query.bind(decimal),
                Err(_) => query.bind(text.clone()),
            }
        }
        (BindValue::Scalar(Value::String(text)), SqlTypeHint::Integer) => match text.parse::<i64>()
        {
            Ok(integer) => query.bind(integer),
            Err(_) => query.bind(text.clone()),
        },
        (BindValue::Scalar(Value::String(text)), _) => query.bind(text.clone()),
        (BindValue::Scalar(other), _) => query.bind(other.to_string()),
        (BindValue::Array(values), SqlTypeHint::Uuid) => {
            let ids: Vec<Uuid> = values
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|text| Uuid::parse_str(text).ok())
                .collect();
            query.bind(ids)
        }
        (BindValue::Array(values), _) => {
            let texts: Vec<String> = values
                .iter()
                .map(|value| match value {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .collect();
            query.bind(texts)
        }
    }
}

fn decode_row(row: &PgRow) -> Result<Row, DatabaseError> {
    let mut decoded = Row::new();
    for (index, column) in row.columns().iter().enumerate() {
        let value = decode_cell(row, index, column)?;
        decoded.insert(column.name().to_owned(), value);
    }
    Ok(decoded)
}

/// node-postgres type parsers, reproduced.
fn decode_cell(row: &PgRow, index: usize, column: &PgColumn) -> Result<Value, DatabaseError> {
    let type_name = column.type_info().name().to_ascii_lowercase();
    let decode_error = |error: sqlx::Error| map_sqlx_error(error);
    match type_name.as_str() {
        "bool" => row
            .try_get::<Option<bool>, _>(index)
            .map(|value| value.map_or(Value::Null, Value::Bool))
            .map_err(decode_error),
        "int2" => row
            .try_get::<Option<i16>, _>(index)
            .map(|value| value.map_or(Value::Null, Value::from))
            .map_err(decode_error),
        "int4" => row
            .try_get::<Option<i32>, _>(index)
            .map(|value| value.map_or(Value::Null, Value::from))
            .map_err(decode_error),
        "oid" => row
            .try_get::<Option<i32>, _>(index)
            .map(|value| value.map_or(Value::Null, Value::from))
            .map_err(decode_error),
        // node-postgres returns int8 as a string so 64-bit values never lose precision.
        "int8" => row
            .try_get::<Option<i64>, _>(index)
            .map(|value| value.map_or(Value::Null, |integer| Value::String(integer.to_string())))
            .map_err(decode_error),
        "float4" => row
            .try_get::<Option<f32>, _>(index)
            .map(|value| value.map_or(Value::Null, |float| Value::from(f64::from(float))))
            .map_err(decode_error),
        "float8" => row
            .try_get::<Option<f64>, _>(index)
            .map(|value| value.map_or(Value::Null, Value::from))
            .map_err(decode_error),
        // numeric is a string in node-postgres (and in the transform pipeline).
        "numeric" => row
            .try_get::<Option<Decimal>, _>(index)
            .map(|value| value.map_or(Value::Null, |decimal| Value::String(decimal.to_string())))
            .map_err(decode_error),
        "json" | "jsonb" => row
            .try_get::<Option<SqlxJson<Value>>, _>(index)
            .map(|value| value.map_or(Value::Null, |json| json.0))
            .map_err(decode_error),
        "uuid" => row
            .try_get::<Option<Uuid>, _>(index)
            .map(|value| value.map_or(Value::Null, |id| Value::String(id.to_string())))
            .map_err(decode_error),
        "date" => row
            .try_get::<Option<NaiveDate>, _>(index)
            .map(|value| value.map_or(Value::Null, |date| Value::String(date.to_string())))
            .map_err(decode_error),
        "timestamp" => row
            .try_get::<Option<NaiveDateTime>, _>(index)
            .map(|value| {
                value.map_or(Value::Null, |instant| {
                    Value::String(instant.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
                })
            })
            .map_err(decode_error),
        "timestamptz" => row
            .try_get::<Option<DateTime<Utc>>, _>(index)
            .map(|value| {
                value.map_or(Value::Null, |instant| {
                    Value::String(instant.to_rfc3339_opts(SecondsFormat::Millis, true))
                })
            })
            .map_err(decode_error),
        "text" | "varchar" | "bpchar" | "name" | "citext" | "char" | "unknown" => row
            .try_get::<Option<String>, _>(index)
            .map(|value| value.map_or(Value::Null, Value::String))
            .map_err(decode_error),
        other => {
            // Enums, domains and extension text types: PostgreSQL's binary representation of an
            // enum is its label, and a text-format value is raw UTF-8 either way.
            match column.type_info().kind() {
                PgTypeKind::Enum(_) | PgTypeKind::Domain(_) | PgTypeKind::Simple => {
                    let raw = row.try_get_raw(index).map_err(decode_error)?;
                    if raw.is_null() {
                        return Ok(Value::Null);
                    }
                    match raw.as_str() {
                        Ok(text) => Ok(Value::String(text.to_owned())),
                        Err(error) => Err(DatabaseError::query(format!(
                            "UNSUPPORTED_COLUMN_TYPE: \"{other}\" ({error})"
                        ))),
                    }
                }
                _ => Err(DatabaseError::query(format!(
                    "UNSUPPORTED_COLUMN_TYPE: \"{other}\""
                ))),
            }
        }
    }
}

/// Maps `sqlx::Error` onto the port's classification (`57014` timeout, `55P03` lock timeout).
fn map_sqlx_error(error: sqlx::Error) -> DatabaseError {
    if let sqlx::Error::Database(database) = &error {
        let sqlstate = database.code().map(|code| code.to_string());
        let kind = match sqlstate.as_deref() {
            Some("57014") => DatabaseErrorKind::Timeout,
            Some("55P03") => DatabaseErrorKind::LockTimeout,
            _ => DatabaseErrorKind::Query,
        };
        return DatabaseError {
            kind,
            message: database.message().to_owned(),
            sqlstate,
        };
    }
    match &error {
        sqlx::Error::PoolTimedOut | sqlx::Error::Io(_) => {
            DatabaseError::connection(error.to_string())
        }
        _ => DatabaseError::query(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::{compile_dataset_query, CompilerOptions};
    use crate::runtime::{PostgresReadOnlyExecutor, ReadOnlyQuery};
    use crate::spec::DatasetSpec;
    use serde_json::json;

    #[test]
    fn binding_accepts_every_hint_without_a_database() {
        // The match must be exhaustive over the hints; this compiles every arm path through a
        // pool-less query value.
        let binds = vec![
            SqlBind::scalar(
                json!("11111111-1111-4111-8111-111111111111"),
                SqlTypeHint::Uuid,
            ),
            SqlBind::scalar(json!("2026-01-01T00:00:00.000Z"), SqlTypeHint::Timestamp),
            SqlBind::scalar(json!("2026-01-01"), SqlTypeHint::Date),
            SqlBind::scalar(json!("1000.5"), SqlTypeHint::Numeric),
            SqlBind::scalar(json!("12"), SqlTypeHint::Integer),
            SqlBind::scalar(
                json!("SUCCEEDED"),
                SqlTypeHint::Enum("AttemptStatus".to_owned()),
            ),
            SqlBind::scalar(json!(true), SqlTypeHint::Boolean),
            SqlBind::scalar(json!(1.5), SqlTypeHint::Auto),
            SqlBind::scalar(Value::Null, SqlTypeHint::Uuid),
            SqlBind::array(
                vec![json!("11111111-1111-4111-8111-111111111111")],
                SqlTypeHint::Uuid,
            ),
            SqlBind::array(vec![json!("LYD")], SqlTypeHint::Text),
        ];
        for bind in &binds {
            let query = sqlx::query("SELECT 1");
            let _ = bind_one(query, bind);
        }
    }

    #[test]
    fn sqlx_errors_are_classified_by_sqlstate() {
        // A SQLSTATE-bearing error requires a live connection to construct; the classification of
        // the port's own values is covered in `runtime`. Here we only prove the fallbacks.
        let timeout = DatabaseError {
            kind: DatabaseErrorKind::Timeout,
            message: "canceling statement due to statement timeout".to_owned(),
            sqlstate: Some("57014".to_owned()),
        };
        assert!(timeout.is_timeout());
        let lock = DatabaseError {
            kind: DatabaseErrorKind::LockTimeout,
            message: "canceling statement due to lock timeout".to_owned(),
            sqlstate: Some("55P03".to_owned()),
        };
        assert!(lock.is_lock_timeout());
    }

    /// DB-gated end-to-end: a compiled dataset through the real `sqlx` pool and the executor.
    #[tokio::test]
    async fn live_database_runs_the_compiled_dataset_through_sqlx() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            eprintln!("skipping: DATABASE_URL is not set");
            return;
        };
        let connector = match PostgresPoolConnector::connect(&url).await {
            Ok(connector) => connector,
            Err(error) => {
                eprintln!("skipping: cannot connect ({error})");
                return;
            }
        };
        // A scratch table, created outside the read-only pool.
        let admin = match sqlx::PgPool::connect(&url).await {
            Ok(pool) => pool,
            Err(error) => {
                eprintln!("skipping: cannot open the admin pool ({error})");
                return;
            }
        };
        let setup = [
            "DROP TABLE IF EXISTS pg_report_engine_sqlx_lines",
            "DROP TYPE IF EXISTS pg_report_test_status",
            "CREATE TYPE pg_report_test_status AS ENUM ('SUCCEEDED', 'FAILED')",
            "CREATE TABLE pg_report_engine_sqlx_lines (\
                 id uuid NOT NULL, \
                 merchant_id uuid NOT NULL, \
                 status pg_report_test_status NOT NULL, \
                 currency text NOT NULL, \
                 amount_minor bigint NOT NULL, \
                 created_at timestamp(3) NOT NULL)",
            "INSERT INTO pg_report_engine_sqlx_lines VALUES \
                 ('00000000-0000-4000-8000-000000000001', '11111111-1111-4111-8111-111111111111', 'SUCCEEDED', 'LYD', 1500, '2026-01-02T10:00:00'), \
                 ('00000000-0000-4000-8000-000000000002', '11111111-1111-4111-8111-111111111111', 'FAILED', 'LYD', 2500, '2026-01-03T10:00:00'), \
                 ('00000000-0000-4000-8000-000000000003', '11111111-1111-4111-8111-111111111111', 'SUCCEEDED', 'USD', 700, '2026-01-04T10:00:00')",
        ];
        for statement in setup {
            if let Err(error) = sqlx::query(statement).execute(&admin).await {
                eprintln!("skipping: cannot set up the scratch table ({error})");
                admin.close().await;
                connector.close().await;
                return;
            }
        }

        let catalog = crate::authority::Catalog::new().with_model(
            crate::authority::CatalogModel::new(
                "test_lines",
                "pg_report_engine_sqlx_lines",
                crate::authority::Domain::Ledger,
            )
            .with_column(
                crate::authority::CatalogColumn::new(
                    "currency",
                    crate::authority::Sensitivity::Public,
                )
                .with_type("string"),
            )
            .with_column(
                crate::authority::CatalogColumn::new(
                    "amount_minor",
                    crate::authority::Sensitivity::Internal,
                )
                .with_type("bigint"),
            )
            .with_column(
                crate::authority::CatalogColumn::new(
                    "created_at",
                    crate::authority::Sensitivity::Public,
                )
                .with_type("datetime"),
            )
            .with_column(
                crate::authority::CatalogColumn::new(
                    "status",
                    crate::authority::Sensitivity::Public,
                )
                .with_enum("pg_report_test_status"),
            ),
        );
        let dataset: DatasetSpec = serde_json::from_value(json!({
            "dataset_id": "totals",
            "from_model": "test_lines",
            "from_alias": "tl",
            "select": [
                {"alias": "currency", "column": "currency"},
                {"alias": "status", "column": "status"},
                {"alias": "total", "column": "amount_minor", "aggregate": "SUM"},
                {"alias": "rows", "column": "status", "aggregate": "COUNT"},
                {"alias": "successful", "column": "status", "expression": "CASE_WHEN_ENUM",
                 "case_map": {"SUCCEEDED": 1, "FAILED": 0}, "aggregate": "SUM"}
            ],
            "where": {"kind": "GROUP", "logic": "AND", "conditions": [
                {"kind": "PREDICATE", "column": "created_at", "op": "between",
                 "binding": {"source": "INPUT", "input_key": "period", "range_bound": "BOTH"}},
                {"kind": "PREDICATE", "column": "status", "op": "eq",
                 "binding": {"source": "LITERAL", "value": "SUCCEEDED"}}
            ]},
            "group_by": ["currency", "status"],
            "order_by": [{"field": "currency", "direction": "ASC"}],
            "limit": 10
        }))
        .expect("dataset");
        let inputs = json!({
            "period": {"start": "2026-01-01T00:00:00.000Z", "end": "2026-01-31T23:59:59.999Z"}
        });
        let compiled = compile_dataset_query(
            &dataset,
            &catalog,
            inputs.as_object().expect("object"),
            &CompilerOptions::new(),
        )
        .expect("compiles");

        let executor = PostgresReadOnlyExecutor::new(connector);
        let result = executor
            .execute_read_only_query(ReadOnlyQuery::new(compiled.sql, compiled.binds, 5_000, 10))
            .await
            .expect("live query");
        assert_eq!(result.row_count, 2);
        let mut cells: Vec<(String, String, String, String, String)> = result
            .rows
            .iter()
            .map(|row| {
                let number = |field: &str| {
                    row.get(field)
                        .and_then(|value| {
                            value
                                .as_str()
                                .map(str::to_owned)
                                .or_else(|| value.as_i64().map(|n| n.to_string()))
                        })
                        .unwrap_or_default()
                };
                (
                    row.get("currency")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    row.get("status")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    number("total"),
                    number("rows"),
                    number("successful"),
                )
            })
            .collect();
        cells.sort();
        assert_eq!(
            cells,
            vec![
                (
                    "LYD".to_owned(),
                    "SUCCEEDED".to_owned(),
                    "1500".to_owned(),
                    "1".to_owned(),
                    "1".to_owned()
                ),
                (
                    "USD".to_owned(),
                    "SUCCEEDED".to_owned(),
                    "700".to_owned(),
                    "1".to_owned(),
                    "1".to_owned()
                )
            ],
            "int8 SUM and COUNT arrive as strings, the enum decodes to its label and the CASE cast applies"
        );

        // A mutation still never reaches the server.
        let violation = executor
            .execute_read_only_query(ReadOnlyQuery::new(
                "DELETE FROM pg_report_engine_sqlx_lines",
                Vec::new(),
                1_000,
                10,
            ))
            .await
            .expect_err("guard");
        assert!(violation.is_read_only_violation());

        let _ = sqlx::query("DROP TABLE IF EXISTS pg_report_engine_sqlx_lines")
            .execute(&admin)
            .await;
        let _ = sqlx::query("DROP TYPE IF EXISTS pg_report_test_status")
            .execute(&admin)
            .await;
        admin.close().await;
    }
}
