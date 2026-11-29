//! SQL primitives shared by the read-only compiler and the read-only executor.
//!
//! Port of the identifier/bind helpers of
//! `core-back/lib/reportEngineSdk/compiler/QueryAstToSqlCompiler.ts` and of the
//! `assertPureSelectSql` guard in
//! `core-back/lib/reportEngineSdk/runtime/PostgresReadOnlyExecutor.ts`.
//!
//! Two rules matter for parity:
//! - An identifier is quoted only after the TS regex `^[a-zA-Z_][a-zA-Z0-9_]*$` accepts it;
//!   anything else is `UNSAFE_SQL_IDENTIFIER`.
//! - Values are never interpolated: every predicate value becomes a `$n` bind, and the bind keeps
//!   the column type hint the sqlx adapter needs (node-postgres leaves the type to the column, so
//!   the SQL text stays the TS one and the adapter binds the typed value).

#![forbid(unsafe_code)]

use serde_json::{Map, Value};

/// A result row: an insertion-ordered object, exactly like a node-postgres row / JS object.
pub type Row = Map<String, Value>;

/// `UNSAFE_SQL_IDENTIFIER`, `UNKNOWN_MODEL`, ... — the TS compiler throws a plain `Error` whose
/// message is `<CODE>: "<detail>"`. The API maps it to `422 REPORT_COMPILE_ERROR` with that
/// reason, so the message text is part of the response contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    message: String,
}

impl CompileError {
    /// Builds an error from an already-formatted TS message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// The `CODE` prefix (the token before the first `": "`), when the message has one.
    #[must_use]
    pub fn code(&self) -> &str {
        match self.message.find(':') {
            Some(index) => self.message.get(..index).unwrap_or(&self.message),
            None => &self.message,
        }
    }

    /// The TS message, verbatim.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CompileError {}

/// `^[a-zA-Z_][a-zA-Z0-9_]*$`.
#[must_use]
pub fn is_safe_identifier(identifier: &str) -> bool {
    let bytes = identifier.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || *first == b'_') {
        return false;
    }
    bytes
        .iter()
        .skip(1)
        .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
}

/// The TS `quoteIdent`: validate, then double-quote.
pub fn quote_ident(identifier: &str) -> Result<String, CompileError> {
    if !is_safe_identifier(identifier) {
        return Err(CompileError::new(format!(
            "UNSAFE_SQL_IDENTIFIER: \"{identifier}\""
        )));
    }
    Ok(format!("\"{identifier}\""))
}

/// The column type a bind should be encoded as by the SQL adapter.
///
/// node-postgres sends `unknown` for a JS string and lets PostgreSQL infer the type from the
/// column. A typed driver has to know it, so the compiler derives the hint from the catalog
/// (`CatalogColumn.column_type` / `enum_name`). [`SqlTypeHint::Auto`] means "let the adapter
/// decide" (numeric CASE literals, literals without a column, casts already present in the SQL).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SqlTypeHint {
    /// No column context.
    Auto,
    /// `text` / `varchar`.
    Text,
    /// `uuid`.
    Uuid,
    /// `int` / `bigint`.
    Integer,
    /// `numeric` / `decimal`.
    Numeric,
    /// `boolean`.
    Boolean,
    /// `timestamp` / `timestamptz`.
    Timestamp,
    /// `date`.
    Date,
    /// A PostgreSQL enum; the name is the `enumName` from the catalog.
    Enum(String),
}

impl SqlTypeHint {
    /// True for [`Self::Auto`].
    #[must_use]
    pub const fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }
}

/// A bound value: a scalar (string, number, boolean or null) or an array for `IN (...)` /
/// `= ANY(...)`. It mirrors the JS `values: unknown[]` array, whose elements may themselves be
/// arrays.
#[derive(Debug, Clone, PartialEq)]
pub enum BindValue {
    /// A scalar bind; `Value::Null` binds SQL NULL.
    Scalar(Value),
    /// An array bind (`$n::uuid[]`, `IN ($1, $2)` uses scalars instead).
    Array(Vec<Value>),
}

impl BindValue {
    /// The JS value, for callers that only need the data (array binds become a JSON array).
    #[must_use]
    pub fn to_json(&self) -> Value {
        match self {
            Self::Scalar(value) => value.clone(),
            Self::Array(values) => Value::Array(values.clone()),
        }
    }

    /// True for an empty array bind.
    #[must_use]
    pub const fn is_empty_array(&self) -> bool {
        matches!(self, Self::Array(values) if values.is_empty())
    }

    /// The bound text of a scalar string, when the bind is one.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Scalar(Value::String(text)) => Some(text),
            _ => None,
        }
    }
}

/// One `$n` bind plus the type hint the adapter should encode it with.
#[derive(Debug, Clone, PartialEq)]
pub struct SqlBind {
    /// The value.
    pub value: BindValue,
    /// The column-derived type hint.
    pub hint: SqlTypeHint,
}

impl SqlBind {
    /// A scalar bind with an explicit hint.
    #[must_use]
    pub fn scalar(value: Value, hint: SqlTypeHint) -> Self {
        Self {
            value: BindValue::Scalar(value),
            hint,
        }
    }

    /// A text bind.
    #[must_use]
    pub fn text(value: impl Into<String>) -> Self {
        Self::scalar(Value::String(value.into()), SqlTypeHint::Text)
    }

    /// A scalar bind with no column context.
    #[must_use]
    pub fn auto(value: Value) -> Self {
        Self {
            value: BindValue::Scalar(value),
            hint: SqlTypeHint::Auto,
        }
    }

    /// An array bind (`$n::type[]`).
    #[must_use]
    pub fn array(values: Vec<Value>, hint: SqlTypeHint) -> Self {
        Self {
            value: BindValue::Array(values),
            hint,
        }
    }

    /// The JS value.
    #[must_use]
    pub fn to_json(&self) -> Value {
        self.value.to_json()
    }
}

/// `escapeLikePattern`: backslash, `%` and `_` are escaped for `ESCAPE '\'`.
#[must_use]
pub fn escape_like_pattern(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        if matches!(character, '\\' | '%' | '_') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// JS `String(value)`.
#[must_use]
pub fn js_string_of(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(boolean) => boolean.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string_of(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// `String(value ?? "")`.
#[must_use]
pub fn js_string_or_empty(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(other) => js_string_of(other),
    }
}

/// JS `String.prototype.slice` on UTF-16 code units (so `maskPii` slices exactly like the TS
/// engine, including a split surrogate pair).
#[must_use]
pub fn js_slice_utf16(text: &str, start: usize, end: Option<usize>) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let len = units.len();
    let begin = start.min(len);
    let stop = match end {
        Some(value) => value.min(len),
        None => len,
    };
    if begin >= stop {
        return String::new();
    }
    String::from_utf16_lossy(units.get(begin..stop).unwrap_or(&[]))
}

/// JS `String.prototype.slice(-n)`.
#[must_use]
pub fn js_slice_last_utf16(text: &str, count: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let len = units.len();
    js_slice_utf16(text, len.saturating_sub(count), None)
}

/// Everything the executor's `assertPureSelectSql` blocks, as words (matched with JS `\b`
/// semantics: the bytes around the token must not be `[A-Za-z0-9_]`).
const FORBIDDEN_WORDS: &[&str] = &[
    "INSERT",
    "UPDATE",
    "DELETE",
    "MERGE",
    "DROP",
    "ALTER",
    "TRUNCATE",
    "CREATE",
    "GRANT",
    "REVOKE",
    "COPY",
    "CALL",
    "DO",
    "EXECUTE",
    "PREPARE",
    "LOCK",
    "VACUUM",
    "ANALYZE",
    "PG_SLEEP",
    "PG_READ_FILE",
    "PG_LS_DIR",
    "LO_IMPORT",
    "LO_EXPORT",
    "DBLINK",
];

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn find_word(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    let first = needle.first().copied().unwrap_or(0);
    for index in 0..=(haystack.len() - needle.len()) {
        if haystack.get(index).copied() != Some(first) {
            continue;
        }
        let candidate = haystack.get(index..index + needle.len()).unwrap_or(&[]);
        if candidate != needle {
            continue;
        }
        let before_ok = index == 0
            || haystack
                .get(index - 1)
                .is_none_or(|byte| !is_word_byte(*byte));
        let after_index = index + needle.len();
        let after_ok = after_index >= haystack.len()
            || haystack
                .get(after_index)
                .is_none_or(|byte| !is_word_byte(*byte));
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

fn find_set_role_like(haystack: &[u8]) -> bool {
    // `SET\s+ROLE` / `SET\s+SESSION`.
    let mut index = 0;
    while let Some(found) = haystack
        .get(index..)
        .and_then(|tail| find_subslice(tail, b"SET"))
    {
        let start = index + found;
        let before_ok = start == 0
            || haystack
                .get(start - 1)
                .is_none_or(|byte| !is_word_byte(*byte));
        if before_ok {
            let mut cursor = start + 3;
            let mut whitespace = 0;
            while haystack
                .get(cursor)
                .is_some_and(|byte| byte.is_ascii_whitespace())
            {
                cursor += 1;
                whitespace += 1;
            }
            if whitespace > 0 {
                let rest = haystack.get(cursor..).unwrap_or(&[]);
                for keyword in [b"ROLE".as_slice(), b"SESSION".as_slice()] {
                    if rest.starts_with(keyword) {
                        let after = rest.get(keyword.len()).copied();
                        if after.is_none_or(|byte| !is_word_byte(byte)) {
                            return true;
                        }
                    }
                }
            }
        }
        index = start + 3;
        if index >= haystack.len() {
            break;
        }
    }
    false
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// True when the SQL contains a mutation/DDL/system-function token (the TS guard regex).
#[must_use]
pub fn contains_forbidden_sql_token(sql: &str) -> bool {
    let upper = sql.to_ascii_uppercase();
    let bytes = upper.as_bytes();
    FORBIDDEN_WORDS
        .iter()
        .any(|word| find_word(bytes, word.as_bytes()))
        || find_set_role_like(bytes)
}

/// `assertPureSelectSql`: a single `SELECT` statement, no `;`, no forbidden token.
///
/// The returned message is the TS one; the executor prefixes nothing.
pub fn assert_pure_select_sql(sql: &str) -> Result<(), String> {
    let trimmed = sql.trim();
    let upper = trimmed
        .get(..6)
        .map_or(String::new(), str::to_ascii_uppercase);
    let starts_with_select = upper == "SELECT"
        && trimmed
            .as_bytes()
            .get(6)
            .is_none_or(|byte| !is_word_byte(*byte));
    if !starts_with_select {
        return Err(
            "REPORT_READONLY_VIOLATION: Only SELECT statements may execute on the Report Engine DB line."
                .to_owned(),
        );
    }
    if trimmed.contains(';') {
        return Err(
            "REPORT_READONLY_VIOLATION: Multi-statement SQL strings are prohibited.".to_owned(),
        );
    }
    if contains_forbidden_sql_token(trimmed) {
        return Err(
            "REPORT_READONLY_VIOLATION: SQL contains forbidden mutation or system-function tokens."
                .to_owned(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn identifiers_follow_the_ts_regex() {
        assert!(is_safe_identifier("merchant_id"));
        assert!(is_safe_identifier("_t0"));
        assert!(is_safe_identifier("A1"));
        assert!(!is_safe_identifier("1a"));
        assert!(!is_safe_identifier("a-b"));
        assert!(!is_safe_identifier("a\"b"));
        assert!(!is_safe_identifier("a b"));
        assert!(!is_safe_identifier(""));
        assert_eq!(quote_ident("t0").unwrap(), "\"t0\"");
        let error = quote_ident("t0; DROP TABLE x").unwrap_err();
        assert_eq!(error.code(), "UNSAFE_SQL_IDENTIFIER");
        assert_eq!(
            error.message(),
            "UNSAFE_SQL_IDENTIFIER: \"t0; DROP TABLE x\""
        );
    }

    #[test]
    fn js_string_and_utf16_slices_match_javascript() {
        assert_eq!(js_string_of(&json!(12.5)), "12.5");
        assert_eq!(js_string_of(&json!(true)), "true");
        assert_eq!(js_string_of(&Value::Null), "null");
        assert_eq!(js_string_of(&json!([1, null, 2])), "1,,2");
        assert_eq!(js_string_of(&json!({"a": 1})), "[object Object]");
        assert_eq!(js_string_or_empty(None), "");
        assert_eq!(js_string_or_empty(Some(&Value::Null)), "");
        assert_eq!(js_string_or_empty(Some(&json!("x"))), "x");
        assert_eq!(js_slice_utf16("payment@example.test", 0, Some(1)), "p");
        assert_eq!(js_slice_last_utf16("payment@example.test", 2), "st");
        // A 4-byte emoji is two UTF-16 units; JS slice can split it.
        assert_eq!(js_slice_utf16("😀ab", 0, Some(2)), "😀");
        assert_eq!(js_slice_utf16("😀ab", 0, Some(1)).chars().count(), 1);
    }

    #[test]
    fn like_metacharacters_are_escaped() {
        assert_eq!(escape_like_pattern("50%_off\\"), "50\\%\\_off\\\\");
        assert_eq!(escape_like_pattern("plain"), "plain");
    }

    #[test]
    fn guard_accepts_the_compiled_select_shape() {
        let sql = "SELECT \"t0\".\"id\" AS \"id\", COUNT(*)::bigint AS \"n\" FROM \"payment_attempts\" AS \"t0\" \
                   WHERE (\"t0\".\"created_at\" BETWEEN $1 AND $2) GROUP BY \"t0\".\"id\" ORDER BY \"n\" DESC LIMIT 10";
        assert_eq!(assert_pure_select_sql(sql), Ok(()));
        assert!(assert_pure_select_sql("  select 1").is_ok());
    }

    #[test]
    fn guard_rejects_mutations_system_functions_and_multi_statements() {
        for sql in [
            "UPDATE merchants SET status = 'ACTIVE'",
            "WITH x AS (SELECT 1) SELECT * FROM x",
            "SELECT 1; COPY merchants TO '/tmp/leak'",
            "SELECT pg_sleep(10)",
            "SELECT dblink('x')",
            "SELECT * FROM delete",
        ] {
            assert!(
                assert_pure_select_sql(sql).is_err(),
                "{sql} must be rejected"
            );
        }
        assert!(
            assert_pure_select_sql("SELECT * FROM \"locked_at\"").is_ok(),
            "a column named locked_at is not the LOCK keyword"
        );
        assert!(assert_pure_select_sql("SELECT * FROM t SET ROLE admin").is_err());
        assert!(assert_pure_select_sql("SELECT * FROM t SET   SESSION AUTHORIZATION x").is_err());
        assert!(assert_pure_select_sql("SELECT * FROM t SET STORAGE").is_ok());
    }

    #[test]
    fn forbidden_tokens_respect_word_boundaries() {
        // `updated_at` is one identifier: the token is `UPDATE`, the next byte is a word byte, so
        // there is no `\b` boundary and no match (the TS regex behaves the same way).
        assert!(!contains_forbidden_sql_token("SELECT updated_at FROM t"));
        assert!(contains_forbidden_sql_token(
            "SELECT * FROM t WHERE a = 1 -- DELETE"
        ));
        assert!(!contains_forbidden_sql_token(
            "SELECT \"t0\".\"created_at\" AS \"created_at\" FROM \"payment_attempts\" AS \"t0\""
        ));
        assert!(!contains_forbidden_sql_token(
            "SELECT CASE WHEN \"d\" = 'DEBIT' THEN 1 ELSE 0 END AS \"x\""
        ));
    }
}
