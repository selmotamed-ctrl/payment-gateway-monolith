//! SQLite/PostgreSQL compatibility layer for the Fake Rails store.
//!
//! The emulator's domain code is synchronous and historically targeted embedded SQLite. This
//! module preserves that internal API while providing a real PostgreSQL 18 backend for deployed
//! environments: a dedicated worker thread owns the `sqlx` connection, executes statements through
//! the async pool driver, serialises writer transactions with a PostgreSQL advisory transaction
//! lock, and maps types/placeholders between the two dialects. The SQLite backend remains available
//! only for local/embedded tests and development (`FAKE_RAILS_STORE=sqlite`).

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::marker::PhantomData;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::Value as JsonValue;
use sqlx::postgres::{PgArgumentBuffer, PgArguments, PgConnection, PgRow, PgTypeInfo, Postgres};
use sqlx::Arguments as _;
use sqlx::{Column as _, Connection as _, Encode, Row as _, Type, TypeInfo as _, ValueRef as _};

pub type Result<T> = std::result::Result<T, Error>;

/// The value type historically exposed as `rusqlite::types::Value`.
pub mod types {
    pub use super::SqlValue as Value;
}

#[derive(Debug, Clone, PartialEq)]
pub enum SqlValue {
    Null,
    Integer(i64),
    /// Exact decimal parameter (NUMERIC columns, money). Never routed through f64.
    Decimal(Decimal),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl SqlValue {
    fn to_sqlite(&self) -> rusqlite::types::Value {
        match self {
            Self::Null => rusqlite::types::Value::Null,
            Self::Integer(value) => rusqlite::types::Value::Integer(*value),
            Self::Decimal(value) => rusqlite::types::Value::Text(decimal_text(value)),
            Self::Real(value) => rusqlite::types::Value::Real(*value),
            Self::Text(value) => rusqlite::types::Value::Text(value.clone()),
            Self::Blob(value) => rusqlite::types::Value::Blob(value.clone()),
        }
    }

    fn from_sqlite(value: rusqlite::types::Value) -> Self {
        match value {
            rusqlite::types::Value::Null => Self::Null,
            rusqlite::types::Value::Integer(value) => Self::Integer(value),
            rusqlite::types::Value::Real(value) => Self::Real(value),
            rusqlite::types::Value::Text(value) => Self::Text(value),
            rusqlite::types::Value::Blob(value) => Self::Blob(value),
        }
    }
}

#[derive(Debug, Clone)]
enum ErrorKind {
    Other,
    QueryReturnedNoRows,
    InvalidColumnName,
    InvalidColumnType,
    ConnectionLost,
}

#[derive(Debug, Clone)]
pub struct Error {
    message: String,
    kind: ErrorKind,
}

impl Error {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: ErrorKind::Other,
        }
    }

    fn query_returned_no_rows() -> Self {
        Self {
            message: "Query returned no rows".to_owned(),
            kind: ErrorKind::QueryReturnedNoRows,
        }
    }

    fn invalid_column(name: &str) -> Self {
        Self {
            message: format!("Invalid column name: {name}"),
            kind: ErrorKind::InvalidColumnName,
        }
    }

    fn invalid_type(expected: &str) -> Self {
        Self {
            message: format!("Invalid column type while decoding {expected}"),
            kind: ErrorKind::InvalidColumnType,
        }
    }

    fn is_query_returned_no_rows(&self) -> bool {
        matches!(self.kind, ErrorKind::QueryReturnedNoRows)
    }

    fn connection_lost(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: ErrorKind::ConnectionLost,
        }
    }

    /// True when the PostgreSQL connection was terminated/lost and the operation must be
    /// retried on a fresh connection (or the current transaction rolled back by its owner).
    #[must_use]
    pub fn is_connection_lost(&self) -> bool {
        matches!(self.kind, ErrorKind::ConnectionLost)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        match error {
            rusqlite::Error::QueryReturnedNoRows => Self::query_returned_no_rows(),
            other => Self::new(other.to_string()),
        }
    }
}

fn sqlx_error_is_connection_lost(error: &sqlx::Error) -> bool {
    match error {
        sqlx::Error::Io(_)
        | sqlx::Error::Tls(_)
        | sqlx::Error::Protocol(_)
        | sqlx::Error::WorkerCrashed
        | sqlx::Error::PoolClosed => true,
        sqlx::Error::Database(database) => database.code().as_deref().is_some_and(|code| {
            code.starts_with("08") || matches!(code, "57P01" | "57P02" | "57P03" | "57P04")
        }),
        _ => false,
    }
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        if sqlx_error_is_connection_lost(&error) {
            Self::connection_lost(format!("PostgreSQL connection lost: {error}"))
        } else {
            Self::new(error.to_string())
        }
    }
}

impl From<Decimal> for SqlValue {
    fn from(value: Decimal) -> Self {
        Self::Decimal(value)
    }
}

/// A value that can be bound to a SQL placeholder.
pub trait ToSql {
    fn to_sql_value(&self) -> SqlValue;
}

impl<T: ToSql + ?Sized> ToSql for &T {
    fn to_sql_value(&self) -> SqlValue {
        (**self).to_sql_value()
    }
}

impl ToSql for SqlValue {
    fn to_sql_value(&self) -> SqlValue {
        self.clone()
    }
}

impl ToSql for str {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Text(self.to_owned())
    }
}

impl ToSql for String {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Text(self.clone())
    }
}

impl ToSql for bool {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Integer(i64::from(*self))
    }
}

impl ToSql for i8 {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Integer(i64::from(*self))
    }
}
impl ToSql for i16 {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Integer(i64::from(*self))
    }
}
impl ToSql for i32 {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Integer(i64::from(*self))
    }
}
impl ToSql for i64 {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Integer(*self)
    }
}
impl ToSql for isize {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Integer(*self as i64)
    }
}
impl ToSql for u8 {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Integer(i64::from(*self))
    }
}
impl ToSql for u16 {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Integer(i64::from(*self))
    }
}
impl ToSql for u32 {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Integer(i64::from(*self))
    }
}
impl ToSql for u64 {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Integer(i64::try_from(*self).unwrap_or(i64::MAX))
    }
}
impl ToSql for usize {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Integer(i64::try_from(*self).unwrap_or(i64::MAX))
    }
}
impl ToSql for f32 {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Real(f64::from(*self))
    }
}
impl ToSql for f64 {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Real(*self)
    }
}
impl ToSql for Decimal {
    fn to_sql_value(&self) -> SqlValue {
        SqlValue::Decimal(*self)
    }
}
impl ToSql for JsonValue {
    fn to_sql_value(&self) -> SqlValue {
        match self {
            JsonValue::Null => SqlValue::Null,
            JsonValue::Bool(value) => SqlValue::Integer(i64::from(*value)),
            JsonValue::Number(number) => number
                .as_i64()
                .map(SqlValue::Integer)
                .or_else(|| number.as_f64().map(SqlValue::Real))
                .unwrap_or_else(|| SqlValue::Text(number.to_string())),
            JsonValue::String(value) => SqlValue::Text(value.clone()),
            other => SqlValue::Text(other.to_string()),
        }
    }
}

impl<T: ToSql> ToSql for Option<T> {
    fn to_sql_value(&self) -> SqlValue {
        match self {
            Some(value) => value.to_sql_value(),
            None => SqlValue::Null,
        }
    }
}

/// Internal helper used by the `params!` macro.
#[doc(hidden)]
pub fn to_sql<T: ToSql + ?Sized>(value: &T) -> SqlValue {
    value.to_sql_value()
}

/// SQLite/PostgreSQL parameter list builder compatible with `rusqlite::params!`.
#[macro_export]
macro_rules! params {
    () => {
        ::std::vec::Vec::<$crate::sql_compat::SqlValue>::new()
    };
    ($($arg:expr),+ $(,)?) => {
        vec![$($crate::sql_compat::to_sql(&$arg)),+]
    };
}

pub use crate::params as params_macro;

/// Compatibility conversion used where code passes `Vec<SqlValue>` through `params_from_iter`.
#[derive(Debug, Clone)]
pub struct OwnedParams(pub Vec<SqlValue>);

pub fn params_from_iter<I>(iter: I) -> OwnedParams
where
    I: IntoIterator<Item = SqlValue>,
{
    OwnedParams(iter.into_iter().collect())
}

pub trait IntoParams {
    fn into_params(self) -> Vec<SqlValue>;
}

impl IntoParams for Vec<SqlValue> {
    fn into_params(self) -> Vec<SqlValue> {
        self
    }
}

impl IntoParams for OwnedParams {
    fn into_params(self) -> Vec<SqlValue> {
        self.0
    }
}

impl<const N: usize> IntoParams for [SqlValue; N] {
    fn into_params(self) -> Vec<SqlValue> {
        self.into_iter().collect()
    }
}

impl IntoParams for () {
    fn into_params(self) -> Vec<SqlValue> {
        Vec::new()
    }
}

/// Decodes a single column from a row.
pub trait FromSql: Sized {
    fn from_sql(value: &SqlValue) -> Result<Self>;
}

impl FromSql for SqlValue {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        Ok(value.clone())
    }
}

impl FromSql for String {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        match value {
            SqlValue::Text(text) => Ok(text.clone()),
            SqlValue::Decimal(number) => Ok(number.to_string()),
            SqlValue::Integer(number) => Ok(number.to_string()),
            SqlValue::Real(number) => Ok(number.to_string()),
            SqlValue::Blob(bytes) => Ok(String::from_utf8_lossy(bytes).into_owned()),
            SqlValue::Null => Err(Error::invalid_type("String")),
        }
    }
}

impl FromSql for Option<String> {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        match value {
            SqlValue::Null => Ok(None),
            other => String::from_sql(other).map(Some),
        }
    }
}

impl FromSql for i64 {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        match value {
            SqlValue::Integer(number) => Ok(*number),
            SqlValue::Real(number) => Ok(*number as i64),
            SqlValue::Text(text) => text.parse::<i64>().map_err(|_| Error::invalid_type("i64")),
            _ => Err(Error::invalid_type("i64")),
        }
    }
}

impl FromSql for Option<i64> {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        match value {
            SqlValue::Null => Ok(None),
            other => i64::from_sql(other).map(Some),
        }
    }
}

impl FromSql for i32 {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        i64::from_sql(value)
            .and_then(|number| i32::try_from(number).map_err(|_| Error::invalid_type("i32")))
    }
}

impl FromSql for Option<i32> {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        match value {
            SqlValue::Null => Ok(None),
            other => i32::from_sql(other).map(Some),
        }
    }
}

impl FromSql for f64 {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        match value {
            SqlValue::Real(number) => Ok(*number),
            SqlValue::Integer(number) => Ok(*number as f64),
            SqlValue::Decimal(number) => number.to_f64().ok_or_else(|| Error::invalid_type("f64")),
            SqlValue::Text(text) => text.parse::<f64>().map_err(|_| Error::invalid_type("f64")),
            _ => Err(Error::invalid_type("f64")),
        }
    }
}

impl FromSql for Option<f64> {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        match value {
            SqlValue::Null => Ok(None),
            other => f64::from_sql(other).map(Some),
        }
    }
}

impl FromSql for Decimal {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        match value {
            SqlValue::Decimal(number) => Ok(*number),
            SqlValue::Integer(number) => Ok(Decimal::from(*number)),
            SqlValue::Real(number) => {
                Decimal::from_f64_retain(*number).ok_or_else(|| Error::invalid_type("Decimal"))
            }
            SqlValue::Text(text) => text
                .trim()
                .parse::<Decimal>()
                .map_err(|_| Error::invalid_type("Decimal")),
            _ => Err(Error::invalid_type("Decimal")),
        }
    }
}

impl FromSql for Option<Decimal> {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        match value {
            SqlValue::Null => Ok(None),
            other => Decimal::from_sql(other).map(Some),
        }
    }
}

impl FromSql for bool {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        match value {
            SqlValue::Integer(number) => Ok(*number != 0),
            SqlValue::Real(number) => Ok(*number != 0.0),
            SqlValue::Text(text) => match text.to_ascii_lowercase().as_str() {
                "true" | "1" | "t" | "yes" => Ok(true),
                "false" | "0" | "f" | "no" => Ok(false),
                _ => Err(Error::invalid_type("bool")),
            },
            _ => Err(Error::invalid_type("bool")),
        }
    }
}

impl FromSql for Option<bool> {
    fn from_sql(value: &SqlValue) -> Result<Self> {
        match value {
            SqlValue::Null => Ok(None),
            other => bool::from_sql(other).map(Some),
        }
    }
}

/// Compatibility trait for `rusqlite::OptionalExtension`.
pub trait OptionalExtension<T> {
    fn optional(self) -> Result<Option<T>>;
}

impl<T> OptionalExtension<T> for Result<T> {
    fn optional(self) -> Result<Option<T>> {
        match self {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.is_query_returned_no_rows() => Ok(None),
            Err(error) => Err(error),
        }
    }
}

pub trait RowIndex {
    fn index(self, columns: &[String]) -> Option<usize>;
}

impl RowIndex for usize {
    fn index(self, columns: &[String]) -> Option<usize> {
        if self < columns.len() {
            Some(self)
        } else {
            None
        }
    }
}

impl RowIndex for &str {
    fn index(self, columns: &[String]) -> Option<usize> {
        columns
            .iter()
            .position(|name| name.eq_ignore_ascii_case(self))
    }
}

impl RowIndex for &String {
    fn index(self, columns: &[String]) -> Option<usize> {
        self.as_str().index(columns)
    }
}

pub struct Row<'a> {
    columns: &'a [String],
    values: &'a [SqlValue],
    _marker: PhantomData<&'a ()>,
}

impl<'a> Row<'a> {
    pub fn get<I: RowIndex, T: FromSql>(&self, index: I) -> Result<T> {
        let position = index
            .index(self.columns)
            .ok_or_else(|| Error::invalid_column("<unknown>"))?;
        let value = self
            .values
            .get(position)
            .ok_or_else(|| Error::invalid_type("column"))?;
        T::from_sql(value)
    }

    pub fn get_unchecked(&self, index: usize) -> SqlValue {
        self.values.get(index).cloned().unwrap_or(SqlValue::Null)
    }

    pub fn columns(&self) -> &[String] {
        self.columns
    }

    pub fn column_names(&self) -> impl Iterator<Item = &str> {
        self.columns.iter().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

pub struct Rows {
    columns: Vec<String>,
    rows: Vec<Vec<SqlValue>>,
    position: usize,
}

impl Rows {
    fn new(columns: Vec<String>, rows: Vec<Vec<SqlValue>>) -> Self {
        Self {
            columns,
            rows,
            position: 0,
        }
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<Row<'_>>> {
        if self.position >= self.rows.len() {
            return Ok(None);
        }
        let values = &self.rows[self.position];
        self.position += 1;
        Ok(Some(Row {
            columns: &self.columns,
            values,
            _marker: PhantomData,
        }))
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

pub struct MappedRows<T> {
    inner: std::vec::IntoIter<Result<T>>,
}

impl<T> Iterator for MappedRows<T> {
    type Item = Result<T>;

    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next()
    }
}

pub struct Statement<'conn> {
    connection: &'conn Connection,
    sql: String,
}

impl<'conn> Statement<'conn> {
    pub fn execute<P: IntoParams>(&mut self, params: P) -> Result<usize> {
        self.connection.execute(&self.sql, params)
    }

    pub fn query<P: IntoParams>(&mut self, params: P) -> Result<Rows> {
        self.connection.query_rows(&self.sql, params)
    }

    pub fn query_row<P, F, T>(&mut self, params: P, f: F) -> Result<T>
    where
        P: IntoParams,
        F: FnOnce(&Row<'_>) -> Result<T>,
    {
        let mut rows = self.query(params)?;
        let row = rows.next()?.ok_or_else(Error::query_returned_no_rows)?;
        f(&row)
    }

    pub fn query_map<P, F, T>(&mut self, params: P, mut f: F) -> Result<MappedRows<T>>
    where
        P: IntoParams,
        F: FnMut(&Row<'_>) -> Result<T>,
    {
        let mut rows = self.query(params)?;
        let mut mapped = Vec::new();
        while let Some(row) = rows.next()? {
            mapped.push(f(&row));
        }
        Ok(MappedRows {
            inner: mapped.into_iter(),
        })
    }
}

struct PgRawRows {
    columns: Vec<String>,
    rows: Vec<Vec<SqlValue>>,
    rows_affected: u64,
}

enum PgCommand {
    ExecuteBatch {
        sql: String,
        reply: Sender<Result<()>>,
    },
    Execute {
        sql: String,
        params: Vec<SqlValue>,
        reply: Sender<Result<usize>>,
    },
    Query {
        sql: String,
        params: Vec<SqlValue>,
        reply: Sender<Result<PgRawRows>>,
    },
}

impl fmt::Debug for PgCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ExecuteBatch { sql, .. } => {
                f.debug_struct("ExecuteBatch").field("sql", sql).finish()
            }
            Self::Execute { sql, .. } => f.debug_struct("Execute").field("sql", sql).finish(),
            Self::Query { sql, .. } => f.debug_struct("Query").field("sql", sql).finish(),
        }
    }
}

fn decimal_text(value: &Decimal) -> String {
    value.to_string()
}

/// Converts a PostgreSQL NUMERIC value to exact 4-decimal micros. Rounds half-up at 4 dp and
/// returns an error on overflow instead of silently truncating to zero.
fn decimal_to_micros_checked(value: Decimal) -> Result<i64> {
    let rounded = value.round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero);
    let scaled = rounded
        .checked_mul(Decimal::from(10_000))
        .ok_or_else(|| Error::new(format!("numeric value {value} is out of range")))?;
    scaled.to_i64().ok_or_else(|| {
        Error::new(format!(
            "numeric value {value} is out of range for 4-decimal money"
        ))
    })
}

fn format_fixed4(value: Decimal) -> Result<String> {
    Ok(crate::money::lyd(decimal_to_micros_checked(value)?))
}

#[cfg(test)]
fn looks_like_4dp_money(value: &str) -> bool {
    let bytes = value.as_bytes();
    let Some(dot) = value.rfind('.') else {
        return false;
    };
    if bytes.len() != dot + 5 {
        return false;
    }
    if !bytes[..dot]
        .iter()
        .all(|b| b.is_ascii_digit() || *b == b'-')
    {
        return false;
    }
    if bytes[0] == b'-' && dot <= 1 {
        return false;
    }
    if bytes[1..dot].iter().any(|b| !b.is_ascii_digit()) {
        return false;
    }
    bytes[dot + 1..].iter().all(|b| b.is_ascii_digit())
}

/// Whether a SQL parameter position targets a PostgreSQL NUMERIC column/expression. `None`
/// means the SQL shape was not understood and the compatibility shape heuristic applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParamTarget {
    Numeric,
    NonNumeric,
}

#[derive(Debug, Default)]
struct ColumnMetadata {
    loaded: bool,
    /// Ordered column names per lower-case table name -> `true` when the column is NUMERIC.
    tables: HashMap<String, Vec<(String, bool)>>,
    /// Global lower-case column name -> `Some(is_numeric)` when every occurrence agrees, `None`
    /// when the schema uses the same name with different types.
    columns: HashMap<String, Option<bool>>,
    /// Tables already re-checked after a metadata refresh (avoids unbounded refreshes).
    unknown_tables_checked: HashSet<String>,
}

impl ColumnMetadata {
    async fn load(connection: &mut PgConnection) -> Result<Self> {
        let rows = sqlx::query(
            "SELECT table_name, column_name, data_type
             FROM information_schema.columns
             WHERE table_schema = current_schema()
             ORDER BY table_name, ordinal_position",
        )
        .fetch_all(&mut *connection)
        .await
        .map_err(Error::from)?;
        let mut metadata = Self {
            loaded: true,
            ..Self::default()
        };
        for row in rows {
            let table: String = row
                .try_get(0)
                .map_err(|error| Error::new(error.to_string()))?;
            let column: String = row
                .try_get(1)
                .map_err(|error| Error::new(error.to_string()))?;
            let data_type: String = row
                .try_get(2)
                .map_err(|error| Error::new(error.to_string()))?;
            let lower_type = data_type.to_ascii_lowercase();
            let is_numeric = matches!(lower_type.as_str(), "numeric" | "money");
            let table = table.to_ascii_lowercase();
            let column = column.to_ascii_lowercase();
            metadata
                .tables
                .entry(table)
                .or_default()
                .push((column.clone(), is_numeric));
            match metadata.columns.get_mut(&column) {
                Some(entry) => {
                    if let Some(existing) = entry {
                        if *existing != is_numeric {
                            *entry = None;
                        }
                    }
                }
                None => {
                    metadata.columns.insert(column, Some(is_numeric));
                }
            }
        }
        Ok(metadata)
    }

    fn table_column_kind(&self, table: Option<&str>, column: &str) -> Option<bool> {
        if let Some(table) = table {
            if let Some(columns) = self.tables.get(table) {
                if let Some((_, numeric)) = columns
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(column))
                {
                    return Some(*numeric);
                }
            }
        }
        self.columns
            .get(&column.to_ascii_lowercase())
            .copied()
            .flatten()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SqlTok {
    Ident(String),
    Placeholder(usize),
    LParen,
    RParen,
    Comma,
    Dot,
    DoubleColon,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Other,
}

fn tokenize_sql(sql: &str) -> Vec<SqlTok> {
    let bytes = sql.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    let mut placeholder = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        match byte {
            b'\'' => {
                // String literal: skip with doubled-quote escapes, matching translate_sql.
                index += 1;
                while index < bytes.len() {
                    if bytes[index] == b'\'' {
                        if bytes.get(index + 1) == Some(&b'\'') {
                            index += 2;
                            continue;
                        }
                        index += 1;
                        break;
                    }
                    index += 1;
                }
                tokens.push(SqlTok::Other);
            }
            b'"' => {
                // Quoted identifier: double up escapes.
                index += 1;
                let mut ident = String::new();
                while index < bytes.len() {
                    if bytes[index] == b'"' {
                        if bytes.get(index + 1) == Some(&b'"') {
                            ident.push('"');
                            index += 2;
                            continue;
                        }
                        index += 1;
                        break;
                    }
                    ident.push(bytes[index] as char);
                    index += 1;
                }
                tokens.push(SqlTok::Ident(ident.to_ascii_lowercase()));
            }
            b'?' => {
                tokens.push(SqlTok::Placeholder(placeholder));
                placeholder += 1;
                index += 1;
            }
            b'(' => {
                tokens.push(SqlTok::LParen);
                index += 1;
            }
            b')' => {
                tokens.push(SqlTok::RParen);
                index += 1;
            }
            b',' => {
                tokens.push(SqlTok::Comma);
                index += 1;
            }
            b'.' => {
                tokens.push(SqlTok::Dot);
                index += 1;
            }
            b':' if bytes.get(index + 1) == Some(&b':') => {
                tokens.push(SqlTok::DoubleColon);
                index += 2;
            }
            b'=' => {
                tokens.push(SqlTok::Eq);
                index += 1;
            }
            b'!' if bytes.get(index + 1) == Some(&b'=') => {
                tokens.push(SqlTok::Ne);
                index += 2;
            }
            b'<' => match bytes.get(index + 1) {
                Some(b'>') => {
                    tokens.push(SqlTok::Ne);
                    index += 2;
                }
                Some(b'=') => {
                    tokens.push(SqlTok::Le);
                    index += 2;
                }
                _ => {
                    tokens.push(SqlTok::Lt);
                    index += 1;
                }
            },
            b'>' => {
                if bytes.get(index + 1) == Some(&b'=') {
                    tokens.push(SqlTok::Ge);
                    index += 2;
                } else {
                    tokens.push(SqlTok::Gt);
                    index += 1;
                }
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let start = index;
                index += 1;
                while index < bytes.len()
                    && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
                {
                    index += 1;
                }
                tokens.push(SqlTok::Ident(sql[start..index].to_ascii_lowercase()));
            }
            b'0'..=b'9' => {
                while index < bytes.len()
                    && (bytes[index].is_ascii_alphanumeric()
                        || bytes[index] == b'.'
                        || bytes[index] == b'_')
                {
                    index += 1;
                }
                tokens.push(SqlTok::Other);
            }
            byte if byte.is_ascii_whitespace() => {
                index += 1;
            }
            _ => {
                tokens.push(SqlTok::Other);
                index += 1;
            }
        }
    }
    tokens
}

fn matching_rparen(tokens: &[SqlTok], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, token) in tokens[open..].iter().enumerate() {
        match token {
            SqlTok::LParen => depth += 1,
            SqlTok::RParen => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn read_table_name(tokens: &[SqlTok], start: usize) -> Option<String> {
    let SqlTok::Ident(first) = tokens.get(start)? else {
        return None;
    };
    if matches!(tokens.get(start + 1), Some(SqlTok::Dot)) {
        if let Some(SqlTok::Ident(second)) = tokens.get(start + 2) {
            return Some(second.clone());
        }
    }
    Some(first.clone())
}

fn leading_table_name(tokens: &[SqlTok]) -> Option<String> {
    let word = |index: usize| match tokens.get(index) {
        Some(SqlTok::Ident(value)) => Some(value.as_str()),
        _ => None,
    };
    match word(0)? {
        "insert" => {
            let mut index = 1usize;
            if word(index) == Some("or") {
                index += 1;
                if matches!(
                    word(index),
                    Some("ignore" | "replace" | "abort" | "fail" | "rollback")
                ) {
                    index += 1;
                }
            }
            if word(index) == Some("into") {
                index += 1;
            }
            read_table_name(tokens, index)
        }
        "update" => {
            let mut index = 1usize;
            if word(index) == Some("or") {
                index += 1;
                if matches!(
                    word(index),
                    Some("abort" | "fail" | "ignore" | "replace" | "rollback")
                ) {
                    index += 1;
                }
            }
            read_table_name(tokens, index)
        }
        "delete" => {
            let mut index = 1usize;
            if word(index) == Some("from") {
                index += 1;
            }
            read_table_name(tokens, index)
        }
        "select" => {
            let mut depth = 0usize;
            for (index, token) in tokens.iter().enumerate().skip(1) {
                match token {
                    SqlTok::LParen => depth += 1,
                    SqlTok::RParen => depth = depth.saturating_sub(1),
                    SqlTok::Ident(word) if depth == 0 && word == "from" => {
                        return read_table_name(tokens, index + 1);
                    }
                    _ => {}
                }
            }
            None
        }
        _ => None,
    }
}

fn cast_target(type_name: &str) -> ParamTarget {
    match type_name.to_ascii_lowercase().as_str() {
        "numeric" | "decimal" | "money" => ParamTarget::Numeric,
        _ => ParamTarget::NonNumeric,
    }
}

fn assign_hint(hints: &mut [Option<ParamTarget>], index: usize, target: Option<ParamTarget>) {
    if let Some(target) = target {
        if let Some(slot) = hints.get_mut(index) {
            if slot.is_none() {
                *slot = Some(target);
            }
        }
    }
}

fn assign_col_hint(hints: &mut [Option<ParamTarget>], index: usize, column_target: Option<bool>) {
    if let Some(numeric) = column_target {
        assign_hint(
            hints,
            index,
            Some(if numeric {
                ParamTarget::Numeric
            } else {
                ParamTarget::NonNumeric
            }),
        );
    }
}

fn hint_from_expr(expr: &[SqlTok], column_target: Option<bool>, hints: &mut [Option<ParamTarget>]) {
    let mut start = 0usize;
    let mut end = expr.len();
    while end - start >= 2
        && expr[start] == SqlTok::LParen
        && matching_rparen(expr, start) == Some(end - 1)
    {
        start += 1;
        end -= 1;
    }
    let slice = &expr[start..end];
    if let [SqlTok::Placeholder(index)] = slice {
        assign_col_hint(hints, *index, column_target);
        return;
    }
    if let [SqlTok::Placeholder(index), SqlTok::DoubleColon, SqlTok::Ident(type_name), ..] = slice {
        assign_hint(hints, *index, Some(cast_target(type_name)));
        return;
    }
    if let Some(SqlTok::Ident(kind)) = slice.first() {
        if kind == "cast" && slice.get(1) == Some(&SqlTok::LParen) {
            if let Some(SqlTok::Placeholder(index)) = slice.get(2) {
                if matches!(slice.get(3), Some(SqlTok::Ident(word)) if word == "as") {
                    if let Some(SqlTok::Ident(type_name)) = slice.get(4) {
                        assign_hint(hints, *index, Some(cast_target(type_name)));
                    }
                }
            }
        }
    }
}

fn split_top_level_commas(tokens: &[SqlTok]) -> Vec<&[SqlTok]> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        match token {
            SqlTok::LParen => depth += 1,
            SqlTok::RParen => depth = depth.saturating_sub(1),
            SqlTok::Comma if depth == 0 => {
                parts.push(&tokens[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&tokens[start..]);
    parts
}

fn parse_insert_value_hints(
    tokens: &[SqlTok],
    metadata: &ColumnMetadata,
    hints: &mut [Option<ParamTarget>],
) {
    let word = |index: usize| match tokens.get(index) {
        Some(SqlTok::Ident(value)) => Some(value.as_str()),
        _ => None,
    };
    if word(0) != Some("insert") {
        return;
    }
    let mut index = 1usize;
    if word(index) == Some("or") {
        index += 1;
        if matches!(
            word(index),
            Some("ignore" | "replace" | "abort" | "fail" | "rollback")
        ) {
            index += 1;
        }
    }
    if word(index) == Some("into") {
        index += 1;
    }
    let Some(table) = read_table_name(tokens, index) else {
        return;
    };
    // Advance past the table name (and optional schema qualifier).
    index += 1;
    if matches!(tokens.get(index), Some(SqlTok::Dot)) {
        index += 2;
    }
    let mut columns: Vec<(String, Option<bool>)> = Vec::new();
    if matches!(tokens.get(index), Some(SqlTok::LParen)) {
        if let Some(close) = matching_rparen(tokens, index) {
            for part in split_top_level_commas(&tokens[index + 1..close]) {
                let name = part.iter().find_map(|token| match token {
                    SqlTok::Ident(name) => Some(name.clone()),
                    _ => None,
                });
                let Some(name) = name else {
                    continue;
                };
                let target = metadata.table_column_kind(Some(&table), &name);
                columns.push((name, target));
            }
            index = close + 1;
        }
    } else if let Some(table_columns) = metadata.tables.get(&table) {
        columns = table_columns
            .iter()
            .map(|(name, numeric)| (name.clone(), Some(*numeric)))
            .collect();
    }
    // Find VALUES at top level (there may be nothing between the column list and VALUES).
    while index < tokens.len() {
        match &tokens[index] {
            SqlTok::Ident(value) if value == "values" => break,
            SqlTok::LParen => {
                if let Some(close) = matching_rparen(tokens, index) {
                    index = close + 1;
                    continue;
                }
                index += 1;
            }
            SqlTok::Other => index += 1,
            _ => index += 1,
        }
    }
    if index >= tokens.len() {
        return;
    }
    index += 1; // skip VALUES
    while matches!(tokens.get(index), Some(SqlTok::LParen)) {
        let Some(close) = matching_rparen(tokens, index) else {
            break;
        };
        let expressions = split_top_level_commas(&tokens[index + 1..close]);
        for (column_index, expression) in expressions.iter().enumerate() {
            if let Some((_, target)) = columns.get(column_index) {
                hint_from_expr(expression, *target, hints);
            }
        }
        index = close + 1;
        if matches!(tokens.get(index), Some(SqlTok::Comma)) {
            index += 1;
            continue;
        }
        break;
    }
}

fn build_param_hints(
    tokens: &[SqlTok],
    metadata: &ColumnMetadata,
    placeholder_count: usize,
) -> Vec<Option<ParamTarget>> {
    let mut hints = vec![None; placeholder_count];
    parse_insert_value_hints(tokens, metadata, &mut hints);
    let statement_table = leading_table_name(tokens);
    let mut index = 0usize;
    while index < tokens.len() {
        // Explicit CAST(? AS type) / ?::type.
        if let SqlTok::Ident(word) = &tokens[index] {
            if word == "cast"
                && matches!(tokens.get(index + 1), Some(SqlTok::LParen))
                && matches!(tokens.get(index + 2), Some(SqlTok::Placeholder(_)))
                && matches!(tokens.get(index + 3), Some(SqlTok::Ident(as_word)) if as_word == "as")
            {
                if let (Some(SqlTok::Placeholder(placeholder)), Some(SqlTok::Ident(type_name))) =
                    (tokens.get(index + 2), tokens.get(index + 4))
                {
                    assign_hint(&mut hints, *placeholder, Some(cast_target(type_name)));
                }
            }
        }
        if let SqlTok::Placeholder(placeholder) = &tokens[index] {
            if matches!(tokens.get(index + 1), Some(SqlTok::DoubleColon)) {
                if let Some(SqlTok::Ident(type_name)) = tokens.get(index + 2) {
                    assign_hint(&mut hints, *placeholder, Some(cast_target(type_name)));
                }
            }
        }
        // Column [::cast] comparison operator placeholder.
        if let SqlTok::Ident(first) = &tokens[index] {
            let mut cursor = index;
            let mut column = first.clone();
            let mut explicit: Option<ParamTarget> = None;
            if matches!(tokens.get(cursor + 1), Some(SqlTok::Dot)) {
                if let Some(SqlTok::Ident(second)) = tokens.get(cursor + 2) {
                    column = second.clone();
                    cursor += 2;
                }
            }
            if matches!(tokens.get(cursor + 1), Some(SqlTok::DoubleColon)) {
                if let Some(SqlTok::Ident(type_name)) = tokens.get(cursor + 2) {
                    explicit = Some(cast_target(type_name));
                    cursor += 2;
                }
            }
            let column_target = match explicit {
                Some(ParamTarget::Numeric) => Some(true),
                Some(ParamTarget::NonNumeric) => Some(false),
                None => metadata.table_column_kind(statement_table.as_deref(), &column),
            };
            let operator_index = cursor + 1;
            let mut op_index = operator_index;
            let mut keyword = None;
            if let Some(SqlTok::Ident(word)) = tokens.get(op_index) {
                if word == "not" {
                    op_index += 1;
                    if let Some(SqlTok::Ident(next)) = tokens.get(op_index) {
                        keyword = Some(next.as_str());
                    }
                } else {
                    keyword = Some(word.as_str());
                }
            }
            let direct_placeholder = |offset: usize| -> Option<usize> {
                match tokens.get(offset) {
                    Some(SqlTok::Placeholder(placeholder)) => Some(*placeholder),
                    _ => None,
                }
            };
            let operator_is_comparison = matches!(
                tokens.get(operator_index),
                Some(SqlTok::Eq | SqlTok::Ne | SqlTok::Lt | SqlTok::Gt | SqlTok::Le | SqlTok::Ge)
            );
            if operator_is_comparison {
                if let Some(placeholder) = direct_placeholder(operator_index + 1) {
                    assign_col_hint(&mut hints, placeholder, column_target);
                } else if matches!(tokens.get(operator_index + 1), Some(SqlTok::LParen)) {
                    if let Some(placeholder) = direct_placeholder(operator_index + 2) {
                        if matches!(tokens.get(operator_index + 3), Some(SqlTok::RParen)) {
                            assign_col_hint(&mut hints, placeholder, column_target);
                        }
                    }
                } else if matches!(
                    tokens.get(operator_index + 1),
                    Some(SqlTok::Ident(word)) if word == "cast"
                ) && matches!(tokens.get(operator_index + 2), Some(SqlTok::LParen))
                    && matches!(tokens.get(operator_index + 3), Some(SqlTok::Placeholder(_)))
                {
                    if let Some(SqlTok::Placeholder(placeholder)) = tokens.get(operator_index + 3) {
                        if matches!(
                            tokens.get(operator_index + 4),
                            Some(SqlTok::Ident(word)) if word == "as"
                        ) {
                            if let Some(SqlTok::Ident(type_name)) = tokens.get(operator_index + 5) {
                                assign_hint(&mut hints, *placeholder, Some(cast_target(type_name)));
                            }
                        }
                    }
                }
            }
            match keyword {
                Some("in") => {
                    let paren_index = if matches!(tokens.get(op_index + 1), Some(SqlTok::LParen)) {
                        op_index + 1
                    } else {
                        op_index
                    };
                    if matches!(tokens.get(paren_index), Some(SqlTok::LParen)) {
                        if let Some(close) = matching_rparen(tokens, paren_index) {
                            let mut depth = 0usize;
                            for token in &tokens[paren_index + 1..close] {
                                match token {
                                    SqlTok::LParen => depth += 1,
                                    SqlTok::RParen => depth = depth.saturating_sub(1),
                                    SqlTok::Placeholder(placeholder) if depth == 0 => {
                                        assign_col_hint(&mut hints, *placeholder, column_target);
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                Some("like" | "ilike") => {
                    if let Some(placeholder) = direct_placeholder(op_index + 1) {
                        let target = column_target.or(Some(false));
                        assign_col_hint(&mut hints, placeholder, target);
                    }
                }
                Some("between") => {
                    if let Some(first) = direct_placeholder(op_index + 1) {
                        assign_col_hint(&mut hints, first, column_target);
                        let mut cursor = op_index + 2;
                        while cursor < tokens.len() {
                            if matches!(&tokens[cursor], SqlTok::Ident(word) if word == "and") {
                                if let Some(second) = direct_placeholder(cursor + 1) {
                                    assign_col_hint(&mut hints, second, column_target);
                                }
                                break;
                            }
                            cursor += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        // Reverse form: ? = column
        if let SqlTok::Placeholder(placeholder) = &tokens[index] {
            if matches!(
                tokens.get(index + 1),
                Some(SqlTok::Eq | SqlTok::Ne | SqlTok::Lt | SqlTok::Gt | SqlTok::Le | SqlTok::Ge)
            ) {
                if let Some(SqlTok::Ident(first)) = tokens.get(index + 2) {
                    let mut column = first.clone();
                    if matches!(tokens.get(index + 3), Some(SqlTok::Dot)) {
                        if let Some(SqlTok::Ident(second)) = tokens.get(index + 4) {
                            column = second.clone();
                        }
                    }
                    let target = metadata.table_column_kind(statement_table.as_deref(), &column);
                    assign_col_hint(&mut hints, *placeholder, target);
                }
            }
        }
        index += 1;
    }
    hints
}

#[derive(Debug)]
struct SqlPlan {
    translated: String,
    hints: Vec<Option<ParamTarget>>,
}

impl SqlPlan {
    fn new(sql: &str, tokens: &[SqlTok], metadata: &ColumnMetadata) -> Self {
        let placeholder_count = tokens
            .iter()
            .filter_map(|token| match token {
                SqlTok::Placeholder(index) => Some(*index + 1),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        Self {
            translated: translate_sql(sql),
            hints: build_param_hints(tokens, metadata, placeholder_count),
        }
    }
}

async fn ensure_connected<'a>(
    slot: &'a mut Option<PgConnection>,
    url: &str,
) -> Result<&'a mut PgConnection> {
    if slot.is_none() {
        let connection = PgConnection::connect(url).await.map_err(|error| {
            Error::connection_lost(format!("could not connect to PostgreSQL: {error}"))
        })?;
        *slot = Some(connection);
    }
    Ok(slot.as_mut().expect("connection is present"))
}

async fn planned_command(
    connection: &mut PgConnection,
    metadata: &mut ColumnMetadata,
    plans: &mut HashMap<String, Arc<SqlPlan>>,
    sql: &str,
    params: &[SqlValue],
    is_query: bool,
) -> Result<PgRawRows> {
    if !metadata.loaded {
        let mut fresh = ColumnMetadata::load(connection).await?;
        fresh.unknown_tables_checked = std::mem::take(&mut metadata.unknown_tables_checked);
        *metadata = fresh;
        plans.clear();
    }
    let plan = if let Some(plan) = plans.get(sql) {
        plan.clone()
    } else {
        let tokens = tokenize_sql(sql);
        if let Some(table) = leading_table_name(&tokens) {
            if !metadata.tables.contains_key(&table)
                && metadata.unknown_tables_checked.insert(table.clone())
            {
                let checked = std::mem::take(&mut metadata.unknown_tables_checked);
                let mut fresh = ColumnMetadata::load(connection).await?;
                fresh.unknown_tables_checked = checked;
                *metadata = fresh;
                plans.clear();
            }
        }
        let tokens = if tokens.is_empty() {
            tokenize_sql(sql)
        } else {
            tokens
        };
        let plan = Arc::new(SqlPlan::new(sql, &tokens, metadata));
        if plans.len() >= 1024 {
            plans.clear();
        }
        plans.insert(sql.to_owned(), plan.clone());
        plan
    };
    run_pg_command(connection, &plan, params, is_query).await
}

fn add_pg_param(args: &mut PgArguments, value: &SqlValue, hint: Option<ParamTarget>) -> Result<()> {
    match value {
        SqlValue::Null => {
            // A zero OID asks PostgreSQL to infer the target type for NULL parameters, so the
            // same NULL placeholder works for TEXT, NUMERIC and integer columns.
            struct NullParam;
            impl Type<Postgres> for NullParam {
                fn type_info() -> PgTypeInfo {
                    PgTypeInfo::with_oid(sqlx::postgres::types::Oid(0))
                }
            }
            impl Encode<'_, Postgres> for NullParam {
                fn encode_by_ref(
                    &self,
                    _buf: &mut PgArgumentBuffer,
                ) -> std::result::Result<
                    sqlx::encode::IsNull,
                    Box<dyn std::error::Error + Send + Sync>,
                > {
                    Ok(sqlx::encode::IsNull::Yes)
                }
            }
            args.add(NullParam)
                .map_err(|error| Error::new(error.to_string()))?;
        }
        SqlValue::Integer(number) => {
            args.add(*number)
                .map_err(|error| Error::new(error.to_string()))?;
        }
        SqlValue::Decimal(number) => {
            args.add(*number)
                .map_err(|error| Error::new(error.to_string()))?;
        }
        SqlValue::Real(number) => {
            args.add(*number)
                .map_err(|error| Error::new(error.to_string()))?;
        }
        SqlValue::Text(text) => match hint {
            Some(ParamTarget::Numeric) => {
                let decimal = text.trim().parse::<Decimal>().map_err(|_| {
                    Error::new(format!(
                        "invalid numeric parameter '{text}': expected an exact decimal"
                    ))
                })?;
                args.add(decimal)
                    .map_err(|error| Error::new(error.to_string()))?;
            }
            Some(ParamTarget::NonNumeric) => {
                args.add(text.as_str())
                    .map_err(|error| Error::new(error.to_string()))?;
            }
            None => {
                // Never shape-sniff a string parameter into NUMERIC: a TEXT value such as
                // "1234.0000" must stay TEXT. Numeric targets are inferred from the SQL +
                // schema, or bound explicitly with `SqlValue::Decimal`.
                args.add(text.as_str())
                    .map_err(|error| Error::new(error.to_string()))?;
            }
        },
        SqlValue::Blob(bytes) => {
            args.add(bytes.as_slice())
                .map_err(|error| Error::new(error.to_string()))?;
        }
    }
    Ok(())
}

fn pg_row_to_values(row: &PgRow) -> Result<(Vec<String>, Vec<SqlValue>)> {
    let columns = row.columns();
    let mut names = Vec::with_capacity(columns.len());
    let mut values = Vec::with_capacity(columns.len());
    for (index, column) in columns.iter().enumerate() {
        names.push(column.name().to_owned());
        let type_name = column.type_info().name();
        let raw = row
            .try_get_raw(index)
            .map_err(|error| Error::new(error.to_string()))?;
        if raw.is_null() {
            values.push(SqlValue::Null);
            continue;
        }
        drop(raw);
        let value = match type_name {
            "NUMERIC" | "MONEY" => {
                let value: Decimal = row
                    .try_get(index)
                    .map_err(|error| Error::new(error.to_string()))?;
                SqlValue::Text(format_fixed4(value)?)
            }
            "INT8" => SqlValue::Integer(
                row.try_get::<i64, _>(index)
                    .map_err(|error| Error::new(error.to_string()))?,
            ),
            "INT4" => SqlValue::Integer(i64::from(
                row.try_get::<i32, _>(index)
                    .map_err(|error| Error::new(error.to_string()))?,
            )),
            "INT2" => SqlValue::Integer(i64::from(
                row.try_get::<i16, _>(index)
                    .map_err(|error| Error::new(error.to_string()))?,
            )),
            "BOOL" => SqlValue::Integer(i64::from(
                row.try_get::<bool, _>(index)
                    .map_err(|error| Error::new(error.to_string()))?,
            )),
            "FLOAT8" => SqlValue::Real(
                row.try_get::<f64, _>(index)
                    .map_err(|error| Error::new(error.to_string()))?,
            ),
            "FLOAT4" => SqlValue::Real(f64::from(
                row.try_get::<f32, _>(index)
                    .map_err(|error| Error::new(error.to_string()))?,
            )),
            "JSON" | "JSONB" => SqlValue::Text(
                row.try_get::<JsonValue, _>(index)
                    .map_err(|error| Error::new(error.to_string()))?
                    .to_string(),
            ),
            "TIMESTAMPTZ" => {
                let value: DateTime<Utc> = row
                    .try_get(index)
                    .map_err(|error| Error::new(error.to_string()))?;
                SqlValue::Text(value.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            }
            "DATE" => {
                let value: NaiveDate = row
                    .try_get(index)
                    .map_err(|error| Error::new(error.to_string()))?;
                SqlValue::Text(value.to_string())
            }
            "BYTEA" => SqlValue::Blob(
                row.try_get::<Vec<u8>, _>(index)
                    .map_err(|error| Error::new(error.to_string()))?,
            ),
            _ => SqlValue::Text(
                row.try_get::<String, _>(index)
                    .map_err(|error| Error::new(error.to_string()))?,
            ),
        };
        values.push(value);
    }
    Ok((names, values))
}

async fn run_pg_command(
    connection: &mut PgConnection,
    plan: &SqlPlan,
    params: &[SqlValue],
    is_query: bool,
) -> Result<PgRawRows> {
    let mut args = PgArguments::default();
    for (index, value) in params.iter().enumerate() {
        let hint = plan.hints.get(index).copied().flatten();
        add_pg_param(&mut args, value, hint)?;
    }
    let statement =
        sqlx::query_with::<Postgres, _>(sqlx::AssertSqlSafe(plan.translated.as_str()), args);
    if !is_query {
        let result = statement
            .execute(&mut *connection)
            .await
            .map_err(Error::from)?;
        return Ok(PgRawRows {
            columns: Vec::new(),
            rows: Vec::new(),
            rows_affected: result.rows_affected(),
        });
    }
    let rows = statement
        .fetch_all(&mut *connection)
        .await
        .map_err(Error::from)?;
    let mut columns = Vec::new();
    let mut out_rows = Vec::with_capacity(rows.len());
    for row in rows {
        let (names, values) = pg_row_to_values(&row)?;
        if columns.is_empty() {
            columns = names;
        }
        out_rows.push(values);
    }
    Ok(PgRawRows {
        columns,
        rows: out_rows,
        rows_affected: 0,
    })
}

struct PgWorker {
    url: String,
    runtime: tokio::runtime::Runtime,
    connection: Option<PgConnection>,
    in_transaction: bool,
    transaction_lost: bool,
    metadata: ColumnMetadata,
    plans: HashMap<String, Arc<SqlPlan>>,
}

impl PgWorker {
    fn execute_batch(&mut self, sql: &str) -> Result<()> {
        let Self {
            url,
            runtime,
            connection,
            in_transaction,
            transaction_lost,
            metadata,
            plans,
        } = self;
        runtime.block_on(async move {
            if is_pragma_batch(sql) {
                return Ok(());
            }
            let trimmed = sql.trim();
            let begin_immediate = trimmed.eq_ignore_ascii_case("BEGIN IMMEDIATE");
            let is_begin = begin_immediate || trimmed.eq_ignore_ascii_case("BEGIN");
            let is_commit = trimmed.eq_ignore_ascii_case("COMMIT");
            let is_rollback = trimmed.eq_ignore_ascii_case("ROLLBACK");
            if is_rollback {
                // A rollback always leaves the connection in a clean, non-transaction state.
                // If the old socket died, dropping it is equivalent to a server rollback.
                *in_transaction = false;
                *transaction_lost = false;
                let rollback_failed = if let Some(connection) = connection.as_mut() {
                    sqlx::raw_sql("ROLLBACK")
                        .execute(&mut *connection)
                        .await
                        .is_err()
                } else {
                    false
                };
                if rollback_failed {
                    *connection = None;
                }
                return Ok(());
            }
            if *transaction_lost {
                if is_begin {
                    // Begin a brand new transaction on a fresh socket (the lost one is gone).
                    *transaction_lost = false;
                    *in_transaction = false;
                    *connection = None;
                    *metadata = ColumnMetadata::default();
                    plans.clear();
                } else if is_commit {
                    return Err(Error::connection_lost(
                        "database transaction was lost before COMMIT",
                    ));
                } else {
                    return Err(Error::connection_lost(
                        "database transaction was lost; statement aborted",
                    ));
                }
            }
            if is_begin {
                let script = if begin_immediate {
                    "BEGIN; SELECT pg_advisory_xact_lock(919001);"
                } else {
                    "BEGIN"
                };
                let first = {
                    let connection = ensure_connected(connection, url).await?;
                    sqlx::raw_sql(script).execute(&mut *connection).await
                };
                match first {
                    Ok(_) => {
                        *in_transaction = true;
                        Ok(())
                    }
                    Err(error) if sqlx_error_is_connection_lost(&error) && !*in_transaction => {
                        // No row was written yet: reconnect and retry the transaction begin once.
                        *connection = None;
                        *metadata = ColumnMetadata::default();
                        plans.clear();
                        let retry = {
                            let connection = ensure_connected(connection, url).await?;
                            sqlx::raw_sql(script).execute(&mut *connection).await
                        };
                        match retry {
                            Ok(_) => {
                                *in_transaction = true;
                                Ok(())
                            }
                            Err(error) => {
                                if sqlx_error_is_connection_lost(&error) {
                                    *connection = None;
                                }
                                *in_transaction = false;
                                Err(Error::from(error))
                            }
                        }
                    }
                    Err(error) => {
                        let lost = sqlx_error_is_connection_lost(&error);
                        if !lost {
                            // The advisory lock statement may have failed after BEGIN; clean up
                            // the aborted transaction so the socket is reusable.
                            if let Some(connection) = connection.as_mut() {
                                let _ = sqlx::raw_sql("ROLLBACK").execute(&mut *connection).await;
                            }
                        } else {
                            *connection = None;
                        }
                        *in_transaction = false;
                        Err(Error::from(error))
                    }
                }
            } else if is_commit {
                let result = {
                    let connection = ensure_connected(connection, url).await?;
                    sqlx::raw_sql("COMMIT").execute(&mut *connection).await
                };
                match result {
                    Ok(_) => {
                        *in_transaction = false;
                        Ok(())
                    }
                    Err(error) => {
                        if sqlx_error_is_connection_lost(&error) {
                            *connection = None;
                            if *in_transaction {
                                *transaction_lost = true;
                            }
                        }
                        Err(Error::from(error))
                    }
                }
            } else {
                let result = {
                    let connection = ensure_connected(connection, url).await?;
                    let translated = translate_sql(sql);
                    sqlx::raw_sql(sqlx::AssertSqlSafe(translated.as_str()))
                        .execute(&mut *connection)
                        .await
                };
                match result {
                    Ok(_) => Ok(()),
                    Err(error) => {
                        if sqlx_error_is_connection_lost(&error) {
                            *connection = None;
                            if *in_transaction {
                                *transaction_lost = true;
                            }
                        }
                        Err(Error::from(error))
                    }
                }
            }
        })
    }

    fn execute(&mut self, sql: &str, params: &[SqlValue]) -> Result<usize> {
        let Self {
            url,
            runtime,
            connection,
            in_transaction,
            transaction_lost,
            metadata,
            plans,
        } = self;
        runtime.block_on(async move {
            if *transaction_lost {
                return Err(Error::connection_lost(
                    "database transaction was lost; statement aborted",
                ));
            }
            let result = {
                let connection = ensure_connected(connection, url).await?;
                planned_command(connection, metadata, plans, sql, params, false).await
            };
            match result {
                Ok(raw) => Ok(raw.rows_affected as usize),
                Err(error) => {
                    if error.is_connection_lost() {
                        *connection = None;
                        *metadata = ColumnMetadata::default();
                        plans.clear();
                        if *in_transaction {
                            *transaction_lost = true;
                        }
                    }
                    Err(error)
                }
            }
        })
    }

    fn query(&mut self, sql: &str, params: &[SqlValue]) -> Result<PgRawRows> {
        let Self {
            url,
            runtime,
            connection,
            in_transaction,
            transaction_lost,
            metadata,
            plans,
        } = self;
        runtime.block_on(async move {
            if *transaction_lost {
                return Err(Error::connection_lost(
                    "database transaction was lost; query aborted",
                ));
            }
            for attempt in 0..2usize {
                let result = {
                    let connection = ensure_connected(connection, url).await?;
                    planned_command(connection, metadata, plans, sql, params, true).await
                };
                match result {
                    Ok(rows) => return Ok(rows),
                    Err(error) if error.is_connection_lost() => {
                        *connection = None;
                        *metadata = ColumnMetadata::default();
                        plans.clear();
                        if *in_transaction {
                            *transaction_lost = true;
                            return Err(error);
                        }
                        if attempt == 1 {
                            return Err(error);
                        }
                    }
                    Err(error) => return Err(error),
                }
            }
            Err(Error::connection_lost(
                "PostgreSQL query failed after reconnect",
            ))
        })
    }
}

fn worker_loop(
    url: String,
    startup: Sender<Result<Arc<Mutex<PgWorker>>>>,
    rx: Receiver<PgCommand>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = startup.send(Err(Error::new(format!(
                "could not start PostgreSQL runtime: {error}"
            ))));
            return;
        }
    };
    let connection = runtime.block_on(async { PgConnection::connect(url.as_str()).await });
    let connection = match connection {
        Ok(connection) => connection,
        Err(error) => {
            let _ = startup.send(Err(Error::new(format!(
                "could not connect to PostgreSQL: {error}"
            ))));
            return;
        }
    };
    let worker = PgWorker {
        url,
        runtime,
        connection: Some(connection),
        in_transaction: false,
        transaction_lost: false,
        metadata: ColumnMetadata::default(),
        plans: HashMap::new(),
    };
    let shared = Arc::new(Mutex::new(worker));
    if startup.send(Ok(shared.clone())).is_err() {
        return;
    }
    // Fallback path for callers already inside a Tokio runtime (async HTTP handlers and
    // spawn_blocking tasks). Non-Tokio callers (notably the database writer thread) execute
    // directly on the shared worker without a thread hop or per-command reply channel.
    for command in rx {
        let mut guard = match shared.lock() {
            Ok(guard) => guard,
            Err(_) => {
                match command {
                    PgCommand::ExecuteBatch { reply, .. } => {
                        let _ =
                            reply.send(Err(Error::new("PostgreSQL worker state lock is poisoned")));
                    }
                    PgCommand::Execute { reply, .. } => {
                        let _ =
                            reply.send(Err(Error::new("PostgreSQL worker state lock is poisoned")));
                    }
                    PgCommand::Query { reply, .. } => {
                        let _ =
                            reply.send(Err(Error::new("PostgreSQL worker state lock is poisoned")));
                    }
                }
                continue;
            }
        };
        match command {
            PgCommand::ExecuteBatch { sql, reply } => {
                let result = guard.execute_batch(&sql);
                let _ = reply.send(result);
            }
            PgCommand::Execute { sql, params, reply } => {
                let result = guard.execute(&sql, &params);
                let _ = reply.send(result);
            }
            PgCommand::Query { sql, params, reply } => {
                let result = guard.query(&sql, &params);
                let _ = reply.send(result);
            }
        }
    }
}

/// Direct execution is used from plain OS threads (the single-writer thread and synchronous
/// callers). Tokio worker threads must use the fallback thread because `Runtime::block_on`
/// cannot start a runtime inside an async execution context.
fn direct_pg_execution_allowed() -> bool {
    tokio::runtime::Handle::try_current().is_err()
}

fn is_pragma_batch(sql: &str) -> bool {
    let statements: Vec<&str> = sql
        .split(';')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect();
    !statements.is_empty()
        && statements
            .iter()
            .all(|item| item.to_ascii_uppercase().starts_with("PRAGMA"))
}

fn rewrite_insert_sql(sql: &str) -> String {
    let trimmed = sql.trim();
    let upper = trimmed.to_ascii_uppercase();
    let body = trimmed.trim_end_matches(';').trim();
    if upper.starts_with("INSERT OR IGNORE INTO ") {
        let rest = &body["INSERT OR IGNORE INTO ".len()..];
        return format!("INSERT INTO {rest} ON CONFLICT DO NOTHING");
    }
    if upper.starts_with("INSERT OR REPLACE INTO ") {
        let rest = &body["INSERT OR REPLACE INTO ".len()..];
        if let Some(open) = rest.find('(') {
            if let Some(close_rel) = rest[open + 1..].find(')') {
                let close = open + 1 + close_rel;
                let columns: Vec<&str> = rest[open + 1..close]
                    .split(',')
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .collect();
                if let Some(first) = columns.first() {
                    let table_and_before = rest[..open].trim_end();
                    let after = &rest[close + 1..];
                    let updates: Vec<String> = columns[1..]
                        .iter()
                        .map(|column| format!("{column}=excluded.{column}"))
                        .collect();
                    if !updates.is_empty() {
                        return format!(
                            "INSERT INTO {table_and_before} ({}){after} ON CONFLICT ({first}) DO UPDATE SET {}",
                            columns.join(", "),
                            updates.join(", ")
                        );
                    }
                    return format!(
                        "INSERT INTO {table_and_before} ({}){after} ON CONFLICT ({first}) DO NOTHING",
                        columns.join(", ")
                    );
                }
            }
        }
    }
    sql.to_owned()
}

/// Converts SQLite `?` placeholders to PostgreSQL `$n` placeholders, respecting quoted strings.
fn translate_sql(sql: &str) -> String {
    if sql.contains("PRAGMA table_info(") {
        // Handled by the PostgreSQL backend's information_schema path at call sites.
        return sql.to_owned();
    }
    let rewritten = rewrite_insert_sql(sql);
    let sql = rewritten.as_str();
    let mut out = String::with_capacity(sql.len() + 16);
    let mut chars = sql.chars().peekable();
    let mut parameter = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    while let Some(ch) = chars.next() {
        if in_single {
            out.push(ch);
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    out.push(chars.next().unwrap_or('\''));
                } else {
                    in_single = false;
                }
            }
            continue;
        }
        if in_double {
            out.push(ch);
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    out.push(chars.next().unwrap_or('"'));
                } else {
                    in_double = false;
                }
            }
            continue;
        }
        match ch {
            '\'' => {
                in_single = true;
                out.push(ch);
            }
            '"' => {
                in_double = true;
                out.push(ch);
            }
            '?' => {
                parameter += 1;
                out.push('$');
                out.push_str(&parameter.to_string());
            }
            other => out.push(other),
        }
    }
    out
}

enum Backend {
    Sqlite(Arc<Mutex<rusqlite::Connection>>),
    Postgres(Arc<PostgresHandle>),
}

struct PostgresHandle {
    state: Arc<Mutex<PgWorker>>,
    sender: Sender<PgCommand>,
}

impl PostgresHandle {
    fn open(url: &str) -> Result<Self> {
        let (sender, receiver) = mpsc::channel::<PgCommand>();
        let (startup_tx, startup_rx) = mpsc::channel::<Result<Arc<Mutex<PgWorker>>>>();
        let url_owned = url.to_owned();
        thread::Builder::new()
            .name("fake-rails-pg".to_owned())
            .spawn(move || worker_loop(url_owned, startup_tx, receiver))
            .map_err(|error| Error::new(format!("could not spawn PostgreSQL worker: {error}")))?;
        let state = startup_rx
            .recv()
            .map_err(|_| Error::new("PostgreSQL worker exited during startup"))??;
        Ok(Self { state, sender })
    }

    fn batch(&self, sql: &str) -> Result<()> {
        if direct_pg_execution_allowed() {
            let mut worker = self
                .state
                .lock()
                .map_err(|_| Error::new("PostgreSQL worker state lock is poisoned"))?;
            return worker.execute_batch(sql);
        }
        let (reply, rx) = mpsc::channel();
        self.sender
            .send(PgCommand::ExecuteBatch {
                sql: sql.to_owned(),
                reply,
            })
            .map_err(|_| Error::new("PostgreSQL worker is unavailable"))?;
        rx.recv()
            .map_err(|_| Error::new("PostgreSQL worker dropped the reply"))?
    }

    fn execute(&self, sql: &str, params: Vec<SqlValue>) -> Result<usize> {
        if direct_pg_execution_allowed() {
            let mut worker = self
                .state
                .lock()
                .map_err(|_| Error::new("PostgreSQL worker state lock is poisoned"))?;
            return worker.execute(sql, &params);
        }
        let (reply, rx) = mpsc::channel();
        self.sender
            .send(PgCommand::Execute {
                sql: sql.to_owned(),
                params,
                reply,
            })
            .map_err(|_| Error::new("PostgreSQL worker is unavailable"))?;
        rx.recv()
            .map_err(|_| Error::new("PostgreSQL worker dropped the reply"))?
    }

    fn query(&self, sql: &str, params: Vec<SqlValue>) -> Result<PgRawRows> {
        if direct_pg_execution_allowed() {
            let mut worker = self
                .state
                .lock()
                .map_err(|_| Error::new("PostgreSQL worker state lock is poisoned"))?;
            return worker.query(sql, &params);
        }
        let (reply, rx) = mpsc::channel();
        self.sender
            .send(PgCommand::Query {
                sql: sql.to_owned(),
                params,
                reply,
            })
            .map_err(|_| Error::new("PostgreSQL worker is unavailable"))?;
        rx.recv()
            .map_err(|_| Error::new("PostgreSQL worker dropped the reply"))?
    }

    fn in_transaction(&self) -> bool {
        self.state
            .lock()
            .map(|worker| worker.in_transaction)
            .unwrap_or(false)
    }
}

pub type OpenFlags = rusqlite::OpenFlags;

#[derive(Default)]
struct DeferredStatement {
    sql: String,
    params: Vec<SqlValue>,
    /// Deterministic lock order for derived aggregate updates. Transactions that queue
    /// updates for several aggregate rows must acquire row locks in the same order, or two
    /// group-commit batches touching the same rows in opposite orders deadlock.
    order_key: String,
}

#[derive(Default)]
struct DeferredState {
    statements: Vec<DeferredStatement>,
}

pub struct Connection {
    backend: Backend,
    deferred: Mutex<DeferredState>,
}

impl Connection {
    pub fn open<P: AsRef<std::path::Path>>(path: P) -> Result<Self> {
        let connection = rusqlite::Connection::open(path.as_ref())?;
        Ok(Self {
            backend: Backend::Sqlite(Arc::new(Mutex::new(connection))),
            deferred: Mutex::new(DeferredState::default()),
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::open(":memory:")
    }

    pub fn open_with_flags<P: AsRef<std::path::Path>>(path: P, flags: OpenFlags) -> Result<Self> {
        let connection = rusqlite::Connection::open_with_flags(path.as_ref(), flags)?;
        Ok(Self {
            backend: Backend::Sqlite(Arc::new(Mutex::new(connection))),
            deferred: Mutex::new(DeferredState::default()),
        })
    }

    pub fn open_postgres(url: &str) -> Result<Self> {
        Ok(Self {
            backend: Backend::Postgres(Arc::new(PostgresHandle::open(url)?)),
            deferred: Mutex::new(DeferredState::default()),
        })
    }

    pub fn is_postgres(&self) -> bool {
        matches!(self.backend, Backend::Postgres(_))
    }

    /// True when this PostgreSQL connection is currently inside an explicit transaction.
    #[must_use]
    pub fn is_postgres_transaction_active(&self) -> bool {
        match &self.backend {
            Backend::Postgres(handle) => handle.in_transaction(),
            Backend::Sqlite(_) => false,
        }
    }

    fn sqlite(&self) -> Result<std::sync::MutexGuard<'_, rusqlite::Connection>> {
        match &self.backend {
            Backend::Sqlite(connection) => connection
                .lock()
                .map_err(|_| Error::new("SQLite connection lock is poisoned")),
            Backend::Postgres(_) => Err(Error::new("not a SQLite connection")),
        }
    }

    fn postgres(&self) -> Result<&PostgresHandle> {
        match &self.backend {
            Backend::Postgres(handle) => Ok(handle),
            Backend::Sqlite(_) => Err(Error::new("not a PostgreSQL connection")),
        }
    }

    /// Queues a derived aggregate update to run at the end of the current PostgreSQL
    /// transaction, immediately before COMMIT. It therefore shares the commit's WAL flush and
    /// rolls back with its transaction instead of locking a hot aggregate row while earlier
    /// statements (webhooks, step events) finish. Outside a PostgreSQL transaction the update
    /// runs synchronously.
    pub fn defer_until_commit(&self, sql: &str, params: Vec<SqlValue>) -> Result<()> {
        self.defer_until_commit_ordered(sql, params, String::new())
    }

    /// Queues a derived aggregate update with an explicit lock-order key. Deferred updates are
    /// flushed in ascending key order immediately before COMMIT so a writer batch spanning
    /// several aggregate rows always locks those rows in the same global order.
    pub fn defer_until_commit_ordered(
        &self,
        sql: &str,
        params: Vec<SqlValue>,
        order_key: String,
    ) -> Result<()> {
        if self.is_postgres() && self.is_postgres_transaction_active() {
            let mut state = self
                .deferred
                .lock()
                .map_err(|_| Error::new("deferred statement lock is poisoned"))?;
            state.statements.push(DeferredStatement {
                sql: sql.to_owned(),
                params,
                order_key,
            });
            return Ok(());
        }
        self.execute(sql, params)?;
        Ok(())
    }

    #[must_use]
    pub fn deferred_checkpoint(&self) -> usize {
        self.deferred
            .lock()
            .map(|state| state.statements.len())
            .unwrap_or(0)
    }

    pub fn truncate_deferred(&self, checkpoint: usize) {
        if let Ok(mut state) = self.deferred.lock() {
            state.statements.truncate(checkpoint);
        }
    }

    pub fn discard_deferred(&self) {
        if let Ok(mut state) = self.deferred.lock() {
            state.statements.clear();
        }
    }

    /// Runs queued post-commit statements in order (each executes in autocommit mode so hot
    /// aggregate rows are not locked for the lifetime of the business transaction). A statement
    /// interrupted by a lost connection is retried on a fresh connection; each statement is a
    /// single atomic upsert so a retry cannot double-apply.
    pub fn flush_deferred(&self) -> Result<()> {
        let mut statements = {
            let mut state = self
                .deferred
                .lock()
                .map_err(|_| Error::new("deferred statement lock is poisoned"))?;
            std::mem::take(&mut state.statements)
        };
        // `sort_by` is stable: equal keys keep their enqueue order.
        statements.sort_by(|left, right| left.order_key.cmp(&right.order_key));
        for DeferredStatement { sql, params, .. } in statements {
            let mut attempt = 0usize;
            loop {
                match self.execute(&sql, params.clone()) {
                    Ok(_) => break,
                    Err(error) if error.is_connection_lost() && attempt < 2 => {
                        attempt += 1;
                    }
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(())
    }

    pub fn execute_batch(&self, sql: &str) -> Result<()> {
        match &self.backend {
            Backend::Sqlite(_) => {
                let connection = self.sqlite()?;
                connection.execute_batch(sql)?;
                Ok(())
            }
            Backend::Postgres(_) => {
                let trimmed = sql.trim();
                let is_commit = trimmed.eq_ignore_ascii_case("COMMIT");
                let is_rollback = trimmed.eq_ignore_ascii_case("ROLLBACK");
                if is_rollback {
                    let result = self.postgres()?.batch(sql);
                    self.discard_deferred();
                    return result;
                }
                if is_commit {
                    // Apply deferred derived-aggregate updates inside the transaction right
                    // before COMMIT: they share the commit's WAL flush (and a writer batch
                    // shares one commit across many jobs), and a flush failure rolls the whole
                    // transaction back instead of losing an aggregate update after commit.
                    if let Err(error) = self.flush_deferred() {
                        tracing::error!(
                            error = %error,
                            "deferred aggregate update before COMMIT failed"
                        );
                        return Err(error);
                    }
                    let result = self.postgres()?.batch(sql);
                    if result.is_err() {
                        self.discard_deferred();
                    }
                    return result;
                }
                self.postgres()?.batch(sql)
            }
        }
    }

    pub fn execute<P: IntoParams>(&self, sql: &str, params: P) -> Result<usize> {
        let params = params.into_params();
        match &self.backend {
            Backend::Sqlite(_) => {
                let connection = self.sqlite()?;
                let values: Vec<rusqlite::types::Value> =
                    params.iter().map(SqlValue::to_sqlite).collect();
                let mut statement = connection.prepare(sql)?;
                Ok(statement.execute(rusqlite::params_from_iter(values))?)
            }
            Backend::Postgres(_) => self.postgres()?.execute(sql, params),
        }
    }

    pub fn query_rows<P: IntoParams>(&self, sql: &str, params: P) -> Result<Rows> {
        let params = params.into_params();
        match &self.backend {
            Backend::Sqlite(_) => {
                let connection = self.sqlite()?;
                let values: Vec<rusqlite::types::Value> =
                    params.iter().map(SqlValue::to_sqlite).collect();
                let mut statement = connection.prepare(sql)?;
                let columns: Vec<String> = statement.column_names().map(str::to_owned).collect();
                let column_count = columns.len();
                let mut raw_rows = Vec::new();
                {
                    let mut rows = statement.query(rusqlite::params_from_iter(values))?;
                    while let Some(row) = rows.next()? {
                        let mut values = Vec::with_capacity(column_count);
                        for index in 0..column_count {
                            let value: rusqlite::types::Value = row.get(index)?;
                            values.push(SqlValue::from_sqlite(value));
                        }
                        raw_rows.push(values);
                    }
                }
                Ok(Rows::new(columns, raw_rows))
            }
            Backend::Postgres(_) => {
                let raw = self.postgres()?.query(sql, params)?;
                Ok(Rows::new(raw.columns, raw.rows))
            }
        }
    }

    pub fn query_row<P, F, T>(&self, sql: &str, params: P, f: F) -> Result<T>
    where
        P: IntoParams,
        F: FnOnce(&Row<'_>) -> Result<T>,
    {
        let mut rows = self.query_rows(sql, params)?;
        let row = rows.next()?.ok_or_else(Error::query_returned_no_rows)?;
        f(&row)
    }

    pub fn prepare_cached(&self, sql: &str) -> Result<Statement<'_>> {
        Ok(Statement {
            connection: self,
            sql: sql.to_owned(),
        })
    }

    pub fn prepare(&self, sql: &str) -> Result<Statement<'_>> {
        self.prepare_cached(sql)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_translate_outside_quotes() {
        assert_eq!(
            translate_sql("SELECT * FROM t WHERE a = ? AND b = '?' AND c = ?"),
            "SELECT * FROM t WHERE a = $1 AND b = '?' AND c = $2"
        );
        assert_eq!(
            translate_sql("SELECT 'it''s ?' WHERE x = ?"),
            "SELECT 'it''s ?' WHERE x = $1"
        );
    }

    #[test]
    fn insert_or_forms_rewrite_to_on_conflict() {
        assert_eq!(
            translate_sql("INSERT OR IGNORE INTO t (a, b) VALUES (?, ?)"),
            "INSERT INTO t (a, b) VALUES ($1, $2) ON CONFLICT DO NOTHING"
        );
        assert_eq!(
            translate_sql("INSERT OR REPLACE INTO t (id, name, n) VALUES (?, ?, ?)"),
            "INSERT INTO t (id, name, n) VALUES ($1, $2, $3) ON CONFLICT (id) DO UPDATE SET name=excluded.name, n=excluded.n"
        );
    }

    #[test]
    fn money_detection_is_strict() {
        assert!(looks_like_4dp_money("5000.0000"));
        assert!(looks_like_4dp_money("-0.0005"));
        assert!(!looks_like_4dp_money("0910000001"));
        assert!(!looks_like_4dp_money("1234.00"));
        assert!(!looks_like_4dp_money("2026-12-17T10:00:00.000Z"));
    }

    #[test]
    fn sqlite_roundtrip_works_through_the_compat_layer() {
        let connection = Connection::open_in_memory().expect("open");
        connection
            .execute_batch("CREATE TABLE t (id TEXT PRIMARY KEY, n INTEGER, amount TEXT)")
            .expect("schema");
        connection
            .execute(
                "INSERT INTO t (id, n, amount) VALUES (?, ?, ?)",
                crate::params![String::from("a"), 2_i64, "10.0000"],
            )
            .expect("insert");
        let mut statement = connection
            .prepare_cached("SELECT id, n, amount FROM t WHERE id = ?")
            .expect("prepare");
        let row: (String, i64, String) = statement
            .query_row(crate::params!["a"], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .expect("row");
        assert_eq!(row, ("a".to_owned(), 2, "10.0000".to_owned()));
    }

    #[test]
    fn decimal_binding_is_exact_in_sqlite_and_checked_in_memory() {
        let connection = Connection::open_in_memory().expect("open");
        connection
            .execute_batch("CREATE TABLE money_test (id TEXT PRIMARY KEY, amount TEXT)")
            .expect("schema");
        connection
            .execute(
                "INSERT INTO money_test (id, amount) VALUES (?, ?)",
                crate::params![String::from("a"), Decimal::new(123456, 4)],
            )
            .expect("insert");
        let mut statement = connection
            .prepare_cached("SELECT amount FROM money_test WHERE id = ?")
            .expect("prepare");
        let stored: String = statement
            .query_row(crate::params!["a"], |row| row.get(0))
            .expect("row");
        assert_eq!(stored, "12.3456");
        let decoded: Decimal = statement
            .query_row(crate::params!["a"], |row| row.get(0))
            .expect("decimal decode");
        assert_eq!(decoded, Decimal::new(123456, 4));
        assert_eq!(
            decimal_to_micros_checked(Decimal::new(105000, 4)).expect("micros"),
            105_000
        );
        assert!(decimal_to_micros_checked(Decimal::MAX).is_err());
    }

    #[test]
    fn sql_parameter_targets_distinguish_text_from_numeric_columns() {
        let mut metadata = ColumnMetadata {
            loaded: true,
            ..ColumnMetadata::default()
        };
        metadata.tables.insert(
            "fake_test".to_owned(),
            vec![
                ("id".to_owned(), false),
                ("txt".to_owned(), false),
                ("amount".to_owned(), true),
            ],
        );
        metadata.columns.insert("id".to_owned(), Some(false));
        metadata.columns.insert("txt".to_owned(), Some(false));
        metadata.columns.insert("amount".to_owned(), Some(true));

        let tokens = tokenize_sql("INSERT INTO fake_test (id, txt, amount) VALUES (?, ?, ?)");
        assert_eq!(
            build_param_hints(&tokens, &metadata, 3),
            vec![
                Some(ParamTarget::NonNumeric),
                Some(ParamTarget::NonNumeric),
                Some(ParamTarget::Numeric),
            ]
        );
        let tokens = tokenize_sql(
            "SELECT * FROM fake_test WHERE txt = ? AND amount >= ? AND amount IN (?, ?)",
        );
        assert_eq!(
            build_param_hints(&tokens, &metadata, 4),
            vec![
                Some(ParamTarget::NonNumeric),
                Some(ParamTarget::Numeric),
                Some(ParamTarget::Numeric),
                Some(ParamTarget::Numeric),
            ]
        );
        let tokens = tokenize_sql(
            "UPDATE fake_test SET txt = ?, amount = ? WHERE id = ? AND amount BETWEEN ? AND ?",
        );
        assert_eq!(
            build_param_hints(&tokens, &metadata, 5),
            vec![
                Some(ParamTarget::NonNumeric),
                Some(ParamTarget::Numeric),
                Some(ParamTarget::NonNumeric),
                Some(ParamTarget::Numeric),
                Some(ParamTarget::Numeric),
            ]
        );
        let tokens = tokenize_sql("SELECT CAST(? AS numeric), ?::text");
        assert_eq!(
            build_param_hints(&tokens, &metadata, 2),
            vec![Some(ParamTarget::Numeric), Some(ParamTarget::NonNumeric)]
        );
    }

    #[test]
    fn optional_maps_missing_rows_to_none() {
        let connection = Connection::open_in_memory().expect("open");
        connection
            .execute_batch("CREATE TABLE t (id TEXT PRIMARY KEY)")
            .expect("schema");
        let value: Option<String> = connection
            .query_row(
                "SELECT id FROM t WHERE id = ?",
                crate::params!["x"],
                |row| row.get(0),
            )
            .optional()
            .expect("optional");
        assert_eq!(value, None);
    }
}
