//! Online-migration linter (S-DB-10).
//!
//! `core-rs migrate lint` rejects the patterns that can lock or rewrite a populated production
//! table. The imported Prisma history predates the policy, so every finding in a migration listed
//! in `db/lint-baseline.json` is reported as *allowed*; a finding in any other migration fails the
//! gate.
//!
//! Rules:
//!
//! * `CREATE INDEX` without `CONCURRENTLY` on a table that existed before this migration
//! * `CREATE INDEX CONCURRENTLY` inside a transactional migration (it would fail at apply time)
//! * `ADD CONSTRAINT ... CHECK|FOREIGN KEY` without `NOT VALID` on an existing table
//! * `ALTER COLUMN ... TYPE` on an existing table (rewrite; use expand/contract)
//! * `ADD COLUMN ... DEFAULT <volatile function>` (rewrite; add nullable, backfill, then set NOT NULL)
//! * a lock-taking statement before any `SET lock_timeout`
//! * a migration directory name that is not Prisma-shaped
//!
//! A statement that creates the table in the same migration is exempt from the first, third and
//! fourth rules, exactly as the recipe in chapter 4 §6 allows.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::migrate::history::{is_valid_migration_name, MigrationHistory, MigrationMode};
use crate::migrate::sql::{self, SqlStatement};
use crate::migrate::MigrateError;

/// Rule identifiers, stable for CI output and baselines.
pub mod rule {
    pub const CREATE_INDEX_NOT_CONCURRENT: &str = "CREATE_INDEX_NOT_CONCURRENT";
    pub const CREATE_INDEX_CONCURRENT_IN_TRANSACTION: &str =
        "CREATE_INDEX_CONCURRENT_IN_TRANSACTION";
    pub const CONSTRAINT_NOT_VALID_MISSING: &str = "CONSTRAINT_NOT_VALID_MISSING";
    pub const LOCK_TIMEOUT_MISSING: &str = "LOCK_TIMEOUT_MISSING";
    pub const ALTER_COLUMN_TYPE_REWRITE: &str = "ALTER_COLUMN_TYPE_REWRITE";
    pub const ADD_COLUMN_VOLATILE_DEFAULT: &str = "ADD_COLUMN_VOLATILE_DEFAULT";
    pub const MIGRATION_NAME_INVALID: &str = "MIGRATION_NAME_INVALID";
}

/// Findings in migrations listed here are allowed (the imported Prisma history).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct LintBaseline {
    /// Baseline format version.
    #[serde(default)]
    pub version: u32,
    /// Human-readable purpose.
    #[serde(default)]
    pub description: String,
    /// Migration directory names whose findings are allowed.
    #[serde(default)]
    pub migrations: Vec<String>,
}

impl LintBaseline {
    /// Read a baseline file.
    pub fn load(path: &Path) -> Result<Self, MigrateError> {
        let text = std::fs::read_to_string(path).map_err(|error| {
            MigrateError::Precondition(format!(
                "LINT_BASELINE_MISSING: cannot read lint baseline {}: {error}",
                path.display()
            ))
        })?;
        serde_json::from_str(&text).map_err(|error| {
            MigrateError::Precondition(format!(
                "LINT_BASELINE_INVALID: {} is not valid JSON: {error}",
                path.display()
            ))
        })
    }

    /// An empty baseline: every finding fails.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    fn contains(&self, name: &str) -> bool {
        self.migrations.iter().any(|entry| entry == name)
    }
}

/// One lint finding.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LintFinding {
    /// Migration directory name.
    pub migration: String,
    /// Stable rule identifier.
    pub rule: &'static str,
    /// One-based source line (`0` for a name-level finding).
    pub line: usize,
    /// Zero-based statement index.
    pub statement: usize,
    /// Human-readable explanation.
    pub message: String,
    /// True when the migration is in the imported baseline.
    pub baseline: bool,
}

/// Lint result for a whole history.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LintReport {
    /// Migrations inspected.
    pub checked: usize,
    /// Number of migrations in the baseline.
    pub baselined: usize,
    /// Findings that allow the migration (baseline only).
    pub allowed: usize,
    /// Findings that fail the gate.
    pub failures: usize,
    /// Every finding, unless filtered by the caller.
    pub findings: Vec<LintFinding>,
}

impl LintReport {
    /// True when no non-baseline finding exists.
    #[must_use]
    pub fn ok(&self) -> bool {
        self.failures == 0
    }

    fn push(&mut self, finding: LintFinding) {
        if finding.baseline {
            self.allowed += 1;
        } else {
            self.failures += 1;
        }
        self.findings.push(finding);
    }
}

/// Lint every migration in `history` against `baseline`.
#[must_use]
pub fn lint_history(history: &MigrationHistory, baseline: &LintBaseline) -> LintReport {
    let mut report = LintReport {
        checked: history.migrations.len(),
        baselined: baseline
            .migrations
            .iter()
            .filter(|name| history.get(name).is_some())
            .count(),
        allowed: 0,
        failures: 0,
        findings: Vec::new(),
    };
    for migration in &history.migrations {
        let baselined = baseline.contains(&migration.name);
        if !is_valid_migration_name(&migration.name) {
            report.push(LintFinding {
                migration: migration.name.clone(),
                rule: rule::MIGRATION_NAME_INVALID,
                line: 0,
                statement: 0,
                message: "expected <14 digit UTC timestamp>_<lower_snake_case>".to_owned(),
                baseline: baselined,
            });
        }
        for finding in lint_script(&migration.name, &migration.sql, migration.mode) {
            report.push(LintFinding {
                baseline: baselined,
                ..finding
            });
        }
    }
    report
}

/// Lint one script. Public for fixtures and `migrate new --check`.
#[must_use]
pub fn lint_script(name: &str, script: &str, mode: MigrationMode) -> Vec<LintFinding> {
    let statements = sql::split(script);
    let created = created_tables(&statements);
    let mut findings = Vec::new();

    let first_lock = statements
        .iter()
        .position(|statement| is_lock_taking(&tokenize(&statement.masked)));
    if let Some(index) = first_lock {
        let guarded = statements[..index].iter().any(sets_lock_timeout);
        if !guarded {
            findings.push(finding(
                name,
                rule::LOCK_TIMEOUT_MISSING,
                &statements[index],
                index,
                "set `SET lock_timeout = '5s'` before the first lock-taking statement",
            ));
        }
    }

    for (index, statement) in statements.iter().enumerate() {
        let tokens = tokenize(&statement.masked);
        if tokens.is_empty() {
            continue;
        }
        if let Some(create_index) = parse_create_index(&tokens) {
            if create_index.concurrently && mode == MigrationMode::Transactional {
                findings.push(finding(
                    name,
                    rule::CREATE_INDEX_CONCURRENT_IN_TRANSACTION,
                    statement,
                    index,
                    "CREATE INDEX CONCURRENTLY needs a `-- pgw:no-transaction` migration",
                ));
            }
            if !create_index.concurrently && !created.contains(&create_index.table) {
                findings.push(finding(
                    name,
                    rule::CREATE_INDEX_NOT_CONCURRENT,
                    statement,
                    index,
                    &format!(
                        "CREATE INDEX on existing table `{}` blocks writes; use CONCURRENTLY in a `-- pgw:no-transaction` migration",
                        create_index.table
                    ),
                ));
            }
            continue;
        }
        if let Some((start, table)) = parse_alter_table(&tokens) {
            if created.contains(&table) {
                continue;
            }
            analyze_alter_table(name, statement, index, &tokens, start, &mut findings);
        }
    }
    findings
}

fn analyze_alter_table(
    name: &str,
    statement: &SqlStatement,
    index: usize,
    tokens: &[Token],
    start: usize,
    findings: &mut Vec<LintFinding>,
) {
    let mut cursor = start;
    while cursor < tokens.len() {
        if tokens[cursor].is("ADD") {
            let end = next_add(tokens, cursor + 1);
            analyze_add(name, statement, index, &tokens[cursor + 1..end], findings);
            // Continue scanning inside the segment: PostgreSQL allows
            // `ADD COLUMN ..., ALTER COLUMN ... TYPE ...` in one ALTER TABLE.
            cursor += 1;
            continue;
        }
        if tokens[cursor].is("ALTER") {
            let mut after = cursor + 1;
            if tokens.get(after).is_some_and(|token| token.is("COLUMN")) {
                after += 1;
            }
            // `ALTER [COLUMN] name TYPE ...` or `... SET DATA TYPE ...`.
            if let Some(column) = tokens.get(after) {
                if !column.quoted
                    && matches!(
                        column.text.to_ascii_uppercase().as_str(),
                        "CONSTRAINT"
                            | "DEFAULT"
                            | "DROP"
                            | "SET"
                            | "RESET"
                            | "OPTIONS"
                            | "OWNER"
                            | "RENAME"
                    )
                {
                    cursor += 1;
                    continue;
                }
                let type_at = after + 1;
                if tokens.get(type_at).is_some_and(|token| token.is("TYPE"))
                    || (tokens.get(type_at).is_some_and(|token| token.is("SET"))
                        && tokens
                            .get(type_at + 1)
                            .is_some_and(|token| token.is("DATA"))
                        && tokens
                            .get(type_at + 2)
                            .is_some_and(|token| token.is("TYPE")))
                {
                    findings.push(finding(
                        name,
                        rule::ALTER_COLUMN_TYPE_REWRITE,
                        statement,
                        index,
                        &format!(
                            "ALTER COLUMN `{}` TYPE rewrites the table; use add column + backfill + swap",
                            column.text
                        ),
                    ));
                }
            }
        }
        cursor += 1;
    }
}

fn analyze_add(
    name: &str,
    statement: &SqlStatement,
    index: usize,
    segment: &[Token],
    findings: &mut Vec<LintFinding>,
) {
    let mut cursor = 0_usize;
    if segment
        .get(cursor)
        .is_some_and(|token| token.is("CONSTRAINT"))
    {
        cursor += 2; // CONSTRAINT <name>
    }
    let Some(kind) = segment.get(cursor) else {
        return;
    };
    if kind.is("CHECK")
        || (kind.is("FOREIGN") && segment.get(cursor + 1).is_some_and(|token| token.is("KEY")))
    {
        let mut not_valid = false;
        let mut scan = cursor;
        while scan + 1 < segment.len() {
            if segment[scan].is("NOT") && segment[scan + 1].is("VALID") {
                not_valid = true;
                break;
            }
            scan += 1;
        }
        if !not_valid {
            findings.push(finding(
                name,
                rule::CONSTRAINT_NOT_VALID_MISSING,
                statement,
                index,
                "ADD CONSTRAINT CHECK/FOREIGN KEY scans the table; add it `NOT VALID`, then VALIDATE in a later migration",
            ));
        }
        return;
    }
    if kind.is("PRIMARY") || kind.is("UNIQUE") || kind.is("EXCLUDE") {
        // PostgreSQL has no NOT VALID form; the rule does not apply. (A unique constraint still
        // builds an index, which the recipe covers separately.)
        return;
    }
    // ADD [COLUMN] [IF NOT EXISTS] name type ...
    let mut scan = cursor;
    if segment.get(scan).is_some_and(|token| token.is("COLUMN")) {
        scan += 1;
    }
    if segment.get(scan).is_some_and(|token| token.is("IF"))
        && segment.get(scan + 1).is_some_and(|token| token.is("NOT"))
        && segment
            .get(scan + 2)
            .is_some_and(|token| token.is("EXISTS"))
    {
        scan += 3;
    }
    let Some(column) = segment.get(scan) else {
        return;
    };
    let default_at = segment.iter().position(|token| token.is("DEFAULT"));
    let Some(default_at) = default_at else {
        return;
    };
    if let Some(volatile) = segment[default_at + 1..].windows(2).find_map(|window| {
        let token = &window[0];
        let paren = &window[1];
        if paren.is_punct('(') && is_volatile_function(&token.text) {
            Some(token.text.to_ascii_uppercase())
        } else {
            None
        }
    }) {
        findings.push(finding(
            name,
            rule::ADD_COLUMN_VOLATILE_DEFAULT,
            statement,
            index,
            &format!(
                "ADD COLUMN `{}` DEFAULT {volatile}() rewrites the table; add it nullable, backfill in batches, then SET NOT NULL",
                column.text
            ),
        ));
    }
}

fn finding(
    migration: &str,
    rule: &'static str,
    statement: &SqlStatement,
    index: usize,
    message: &str,
) -> LintFinding {
    LintFinding {
        migration: migration.to_owned(),
        rule,
        line: statement.line,
        statement: index,
        message: message.to_owned(),
        baseline: false,
    }
}

fn next_add(tokens: &[Token], from: usize) -> usize {
    let mut index = from;
    while index < tokens.len() {
        if tokens[index].is("ADD") {
            return index;
        }
        index += 1;
    }
    tokens.len()
}

fn created_tables(statements: &[SqlStatement]) -> HashSet<String> {
    let mut set = HashSet::new();
    for statement in statements {
        let tokens = tokenize(&statement.masked);
        if let Some(table) = parse_create_table(&tokens) {
            set.insert(table);
        }
    }
    set
}

fn is_volatile_function(name: &str) -> bool {
    matches!(
        name.to_ascii_uppercase().as_str(),
        "GEN_RANDOM_UUID"
            | "UUID_GENERATE_V1"
            | "UUID_GENERATE_V4"
            | "UUID_GENERATE_V5"
            | "UUIDV7"
            | "RANDOM"
            | "CLOCK_TIMESTAMP"
            | "TIMEOFDAY"
            | "TXID_CURRENT"
            | "NEXTVAL"
    )
}

fn is_lock_taking(tokens: &[Token]) -> bool {
    let head = |index: usize, word: &str| {
        tokens
            .get(index)
            .is_some_and(|token| !token.quoted && token.text.eq_ignore_ascii_case(word))
    };
    if head(0, "ALTER") && (head(1, "TABLE") || head(1, "INDEX")) {
        return true;
    }
    if head(0, "CREATE") {
        let mut index = 1;
        if head(index, "UNIQUE") {
            index += 1;
        }
        return head(index, "INDEX");
    }
    if head(0, "DROP") && (head(1, "TABLE") || head(1, "INDEX")) {
        return true;
    }
    head(0, "TRUNCATE") || (head(0, "LOCK") && head(1, "TABLE")) || head(0, "REINDEX")
}

fn sets_lock_timeout(statement: &SqlStatement) -> bool {
    let tokens = tokenize(&statement.masked);
    if tokens
        .first()
        .is_some_and(|token| !token.quoted && token.text.eq_ignore_ascii_case("SET"))
    {
        let mut index = 1;
        let local_or_session = tokens.get(index).is_some_and(|token| {
            if token.quoted {
                return false;
            }
            let keyword = token.text.to_ascii_uppercase();
            keyword == "LOCAL" || keyword == "SESSION"
        });
        if local_or_session {
            index += 1;
        }
        if tokens
            .get(index)
            .is_some_and(|token| !token.quoted && token.text.eq_ignore_ascii_case("LOCK_TIMEOUT"))
        {
            return true;
        }
    }
    // `SELECT set_config('lock_timeout', ...)`: the literal is masked, so check the raw text.
    let lower = statement.sql.to_ascii_lowercase();
    lower.contains("set_config") && lower.contains("lock_timeout")
}

#[derive(Debug, Clone)]
struct Token {
    text: String,
    quoted: bool,
}

impl Token {
    fn is(&self, word: &str) -> bool {
        !self.quoted && self.text.eq_ignore_ascii_case(word)
    }

    fn is_punct(&self, punct: char) -> bool {
        !self.quoted && self.text.len() == punct.len_utf8() && self.text.starts_with(punct)
    }
}

fn tokenize(masked: &str) -> Vec<Token> {
    let chars: Vec<char> = masked.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0_usize;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_whitespace() {
            index += 1;
            continue;
        }
        if ch == '"' {
            let mut text = String::new();
            index += 1;
            while index < chars.len() {
                if chars[index] == '"' {
                    if chars.get(index + 1) == Some(&'"') {
                        text.push('"');
                        index += 2;
                        continue;
                    }
                    index += 1;
                    break;
                }
                text.push(chars[index]);
                index += 1;
            }
            tokens.push(Token { text, quoted: true });
            continue;
        }
        if ch == '\'' {
            // A masked statement should not contain a literal; skip defensively.
            index += 1;
            while index < chars.len() {
                if chars[index] == '\'' {
                    if chars.get(index + 1) == Some(&'\'') {
                        index += 2;
                        continue;
                    }
                    index += 1;
                    break;
                }
                index += 1;
            }
            continue;
        }
        if ch.is_alphanumeric() || ch == '_' || ch == '$' {
            let start = index;
            while index < chars.len()
                && (chars[index].is_alphanumeric() || chars[index] == '_' || chars[index] == '$')
            {
                index += 1;
            }
            tokens.push(Token {
                text: chars[start..index].iter().collect(),
                quoted: false,
            });
            continue;
        }
        tokens.push(Token {
            text: ch.to_string(),
            quoted: false,
        });
        index += 1;
    }
    tokens
}

#[derive(Debug)]
struct CreateIndex {
    concurrently: bool,
    table: String,
}

fn parse_create_table(tokens: &[Token]) -> Option<String> {
    let mut index = 0_usize;
    if !tokens.get(index)?.is("CREATE") {
        return None;
    }
    index += 1;
    while tokens
        .get(index)
        .is_some_and(|token| token.is("UNLOGGED") || token.is("TEMP") || token.is("TEMPORARY"))
    {
        index += 1;
    }
    if !tokens.get(index)?.is("TABLE") {
        return None;
    }
    index += 1;
    if tokens.get(index).is_some_and(|token| token.is("IF"))
        && tokens.get(index + 1).is_some_and(|token| token.is("NOT"))
        && tokens
            .get(index + 2)
            .is_some_and(|token| token.is("EXISTS"))
    {
        index += 3;
    }
    take_name(tokens, &mut index)
}

fn parse_alter_table(tokens: &[Token]) -> Option<(usize, String)> {
    let mut index = 0_usize;
    if !tokens.get(index)?.is("ALTER") {
        return None;
    }
    index += 1;
    if !tokens.get(index)?.is("TABLE") {
        return None;
    }
    index += 1;
    if tokens.get(index).is_some_and(|token| token.is("IF"))
        && tokens
            .get(index + 1)
            .is_some_and(|token| token.is("EXISTS"))
    {
        index += 2;
    }
    if tokens.get(index).is_some_and(|token| token.is("ONLY")) {
        index += 1;
    }
    let table = take_name(tokens, &mut index)?;
    Some((index, table))
}

fn parse_create_index(tokens: &[Token]) -> Option<CreateIndex> {
    let mut index = 0_usize;
    if !tokens.get(index)?.is("CREATE") {
        return None;
    }
    index += 1;
    if tokens.get(index).is_some_and(|token| token.is("UNIQUE")) {
        index += 1;
    }
    if !tokens.get(index)?.is("INDEX") {
        return None;
    }
    index += 1;
    let concurrently = tokens
        .get(index)
        .is_some_and(|token| token.is("CONCURRENTLY"));
    if concurrently {
        index += 1;
    }
    let if_not_exists = tokens.get(index).is_some_and(|token| token.is("IF"))
        && tokens.get(index + 1).is_some_and(|token| token.is("NOT"))
        && tokens
            .get(index + 2)
            .is_some_and(|token| token.is("EXISTS"));
    if if_not_exists {
        index += 3;
    }
    take_name(tokens, &mut index)?;
    if !tokens.get(index)?.is("ON") {
        return None;
    }
    index += 1;
    if tokens.get(index).is_some_and(|token| token.is("ONLY")) {
        index += 1;
    }
    let table = take_name(tokens, &mut index)?;
    Some(CreateIndex {
        concurrently,
        table,
    })
}

fn take_name(tokens: &[Token], index: &mut usize) -> Option<String> {
    let first = tokens.get(*index)?;
    if first.is_punct('.') || first.is_punct('(') || first.is_punct(',') {
        return None;
    }
    let mut name = name_of(first);
    *index += 1;
    while tokens.get(*index).is_some_and(|token| token.is_punct('.')) {
        let Some(next) = tokens.get(*index + 1) else {
            break;
        };
        if next.is_punct('.') || next.is_punct('(') {
            break;
        }
        name = name_of(next);
        *index += 2;
    }
    Some(name)
}

fn name_of(token: &Token) -> String {
    if token.quoted {
        token.text.clone()
    } else {
        base_name(&token.text)
    }
}

fn base_name(name: &str) -> String {
    name.rsplit_once('.')
        .map_or_else(|| name.to_owned(), |(_, tail)| tail.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrate::history::{MigrationFile, MigrationMode};
    use std::path::PathBuf;

    fn lint(name: &str, script: &str, mode: MigrationMode) -> LintReport {
        let history = MigrationHistory {
            dir: PathBuf::from("."),
            migrations: vec![MigrationFile {
                name: name.to_owned(),
                dir: PathBuf::from(name),
                sql: script.to_owned(),
                checksum: String::new(),
                mode,
                bytes: script.len(),
            }],
            lockfile: None,
        };
        lint_history(&history, &LintBaseline::empty())
    }

    fn rules(report: &LintReport) -> Vec<&'static str> {
        report.findings.iter().map(|finding| finding.rule).collect()
    }

    #[test]
    fn non_concurrent_index_on_existing_table_fails() {
        let report = lint(
            "20260101000000_index",
            "SET lock_timeout = '5s';\nCREATE INDEX \"i\" ON \"payment_attempts\" (\"status\");\n",
            MigrationMode::Transactional,
        );
        assert!(rules(&report).contains(&rule::CREATE_INDEX_NOT_CONCURRENT));
        assert_eq!(report.findings[0].line, 2);
    }

    #[test]
    fn index_on_a_table_created_in_the_same_migration_is_allowed() {
        let report = lint(
            "20260101000000_table",
            "SET lock_timeout = '5s';\nCREATE TABLE \"t\" (\"id\" uuid);\nCREATE INDEX \"i\" ON \"t\" (\"id\");\n",
            MigrationMode::Transactional,
        );
        assert!(!rules(&report).contains(&rule::CREATE_INDEX_NOT_CONCURRENT));
    }

    #[test]
    fn schema_qualified_new_table_is_exempt() {
        let report = lint(
            "20260101000000_table",
            "SET lock_timeout = '5s';\nCREATE TABLE public.t (id uuid);\nALTER TABLE public.t ADD COLUMN a int;\nCREATE INDEX i ON public.t (a);\n",
            MigrationMode::Transactional,
        );
        assert!(report.findings.is_empty(), "{:?}", report.findings);
    }

    #[test]
    fn concurrent_index_inside_a_transaction_fails() {
        let report = lint(
            "20260101000000_concurrent",
            "SET lock_timeout = '5s';\nCREATE INDEX CONCURRENTLY \"i\" ON \"t\" (\"a\");\n",
            MigrationMode::Transactional,
        );
        assert_eq!(
            rules(&report),
            vec![rule::CREATE_INDEX_CONCURRENT_IN_TRANSACTION]
        );
        let report = lint(
            "20260101000000_concurrent",
            "-- pgw:no-transaction\nSET lock_timeout = '5s';\nCREATE INDEX CONCURRENTLY \"i\" ON \"t\" (\"a\");\n",
            MigrationMode::NoTransaction,
        );
        assert!(report.findings.is_empty(), "{:?}", report.findings);
    }

    #[test]
    fn constraints_need_not_valid() {
        let report = lint(
            "20260101000000_fk",
            "SET lock_timeout = '5s';\nALTER TABLE \"t\" ADD CONSTRAINT \"t_fkey\" FOREIGN KEY (\"a\") REFERENCES \"x\" (\"id\");\n",
            MigrationMode::Transactional,
        );
        assert!(rules(&report).contains(&rule::CONSTRAINT_NOT_VALID_MISSING));
        let report = lint(
            "20260101000000_fk",
            "SET lock_timeout = '5s';\nALTER TABLE \"t\" ADD CONSTRAINT \"c\" CHECK (\"a\" > 0) NOT VALID;\n",
            MigrationMode::Transactional,
        );
        assert!(!rules(&report).contains(&rule::CONSTRAINT_NOT_VALID_MISSING));
    }

    #[test]
    fn column_type_changes_and_volatile_defaults_fail() {
        let report = lint(
            "20260101000000_types",
            "SET lock_timeout = '5s';\nALTER TABLE \"t\" ALTER COLUMN \"a\" TYPE text;\nALTER TABLE \"t\" ADD COLUMN \"b\" uuid DEFAULT gen_random_uuid();\n",
            MigrationMode::Transactional,
        );
        assert!(rules(&report).contains(&rule::ALTER_COLUMN_TYPE_REWRITE));
        assert!(rules(&report).contains(&rule::ADD_COLUMN_VOLATILE_DEFAULT));
        let report = lint(
            "20260101000000_types",
            "SET lock_timeout = '5s';\nALTER TABLE \"t\" ADD COLUMN \"b\" timestamptz NOT NULL DEFAULT now();\n",
            MigrationMode::Transactional,
        );
        assert!(!rules(&report).contains(&rule::ADD_COLUMN_VOLATILE_DEFAULT));
        let report = lint(
            "20260101000000_types",
            "SET lock_timeout = '5s';\nALTER TABLE \"t\" ADD COLUMN \"a\" int, ALTER COLUMN \"b\" TYPE text;\n",
            MigrationMode::Transactional,
        );
        assert!(rules(&report).contains(&rule::ALTER_COLUMN_TYPE_REWRITE));
    }

    #[test]
    fn lock_timeout_must_precede_ddl() {
        let report = lint(
            "20260101000000_lock",
            "ALTER TABLE \"t\" ADD COLUMN \"a\" int;\nSET lock_timeout = '5s';\n",
            MigrationMode::Transactional,
        );
        assert!(rules(&report).contains(&rule::LOCK_TIMEOUT_MISSING));
        let report = lint(
            "20260101000000_lock",
            "SET lock_timeout = '5s';\nALTER TABLE \"t\" ADD COLUMN \"a\" int;\n",
            MigrationMode::Transactional,
        );
        assert!(!rules(&report).contains(&rule::LOCK_TIMEOUT_MISSING));
    }

    #[test]
    fn function_bodies_and_comments_are_ignored() {
        let report = lint(
            "20260101000000_function",
            "SET lock_timeout = '5s';\n-- CREATE INDEX i ON t (a);\nCREATE FUNCTION f() RETURNS void LANGUAGE plpgsql AS $$\nBEGIN\n  CREATE INDEX i ON t (a);\nEND;\n$$;\n",
            MigrationMode::Transactional,
        );
        assert!(report.findings.is_empty(), "{:?}", report.findings);
    }

    #[test]
    fn imported_history_has_no_unbaselined_findings() {
        let history = MigrationHistory::load_default().expect("history");
        let baseline = LintBaseline {
            version: 1,
            description: String::new(),
            migrations: history
                .names()
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
        };
        let report = lint_history(&history, &baseline);
        assert_eq!(report.failures, 0, "{:?}", report.findings);
        assert!(
            report.allowed > 0,
            "the imported history should produce findings"
        );
        assert!(report.findings.iter().any(|finding| finding.migration
            == "20261126100000_communication_channels"
            && finding.rule == rule::CREATE_INDEX_NOT_CONCURRENT));
    }

    #[test]
    fn a_new_migration_is_not_silently_baselined() {
        let history = MigrationHistory::load_default().expect("history");
        let mut baseline = LintBaseline {
            version: 1,
            description: String::new(),
            migrations: history
                .names()
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
        };
        baseline
            .migrations
            .retain(|name| name != "20261126100000_communication_channels");
        let report = lint_history(&history, &baseline);
        assert!(report.failures > 0);
    }
}
