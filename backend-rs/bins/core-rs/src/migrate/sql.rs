//! SQL statement splitting and masking.
//!
//! The migrator needs two things the `sqlx` raw-SQL executor cannot provide:
//!
//! * execute a `-- pgw:no-transaction` migration statement by statement in autocommit mode (a
//!   multi-statement simple query is still one implicit transaction, so `CREATE INDEX
//!   CONCURRENTLY` would fail), and
//! * analyse DDL for the online-migration lint without being fooled by keywords inside comments,
//!   quoted strings, dollar-quoted PL/pgSQL bodies or quoted identifiers.
//!
//! The splitter is a small PostgreSQL lexical scanner, not a parser. It understands line comments,
//! nested block comments, ordinary and `E''` strings, quoted identifiers and dollar quoting, which
//! covers every construct in the Prisma history and the documented migration recipes.

#![forbid(unsafe_code)]

/// One top-level SQL statement.
#[derive(Clone)]
pub struct SqlStatement {
    /// Original text, trimmed, without the terminating semicolon.
    pub sql: String,
    /// Same byte length as `sql`, with comments and string/dollar bodies replaced by spaces (line
    /// breaks are preserved). Quoted identifiers are kept so `ALTER TABLE "t"` can be analysed.
    pub masked: String,
    /// Byte offset of the first non-whitespace character in the source.
    pub start: usize,
    /// One-based source line of the statement.
    pub line: usize,
}

impl std::fmt::Debug for SqlStatement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqlStatement")
            .field("line", &self.line)
            .field("len", &self.sql.len())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    Normal,
    LineComment,
    BlockComment(usize),
    Single { e_string: bool, escaped: bool },
    Double,
    Dollar(String),
}

/// Split `sql` into top-level statements.
#[must_use]
pub fn split(sql: &str) -> Vec<SqlStatement> {
    let chars: Vec<(usize, char)> = sql.char_indices().collect();
    let mut statements = Vec::new();
    let mut state = State::Normal;
    let mut index = 0_usize;
    let mut original = String::new();
    let mut masked = String::new();
    let mut buffer_start = 0_usize;

    while index < chars.len() {
        let (byte, ch) = chars[index];
        if original.is_empty() {
            buffer_start = byte;
        }
        let next = chars.get(index + 1).map(|(_, next)| *next);
        match &mut state {
            State::Normal => {
                if ch == '-' && next == Some('-') {
                    push_masked(&mut original, &mut masked, ch);
                    index += 1;
                    push_masked(&mut original, &mut masked, chars[index].1);
                    state = State::LineComment;
                    index += 1;
                    continue;
                }
                if ch == '/' && next == Some('*') {
                    push_masked(&mut original, &mut masked, ch);
                    index += 1;
                    push_masked(&mut original, &mut masked, chars[index].1);
                    state = State::BlockComment(1);
                    index += 1;
                    continue;
                }
                if ch == '\'' {
                    let e_string = is_e_string_prefix(&chars, index);
                    push_masked(&mut original, &mut masked, ch);
                    state = State::Single {
                        e_string,
                        escaped: false,
                    };
                    index += 1;
                    continue;
                }
                if ch == '"' {
                    push_both(&mut original, &mut masked, ch);
                    state = State::Double;
                    index += 1;
                    continue;
                }
                if ch == '$' && !previous_is_identifier(&chars, index) {
                    if let Some(end) = dollar_tag_end(&chars, index) {
                        let tag: String = chars[index + 1..end].iter().map(|(_, c)| *c).collect();
                        push_masked(&mut original, &mut masked, ch);
                        for (_, tag_ch) in chars[index + 1..=end].iter() {
                            push_masked(&mut original, &mut masked, *tag_ch);
                        }
                        state = State::Dollar(tag);
                        index = end + 1;
                        continue;
                    }
                }
                if ch == ';' {
                    finish_statement(
                        &mut statements,
                        &mut original,
                        &mut masked,
                        buffer_start,
                        sql,
                    );
                    index += 1;
                    continue;
                }
                push_both(&mut original, &mut masked, ch);
            }
            State::LineComment => {
                push_masked(&mut original, &mut masked, ch);
                if ch == '\n' {
                    state = State::Normal;
                }
            }
            State::BlockComment(depth) => {
                push_masked(&mut original, &mut masked, ch);
                if ch == '/' && next == Some('*') {
                    index += 1;
                    push_masked(&mut original, &mut masked, chars[index].1);
                    *depth += 1;
                } else if ch == '*' && next == Some('/') {
                    index += 1;
                    push_masked(&mut original, &mut masked, chars[index].1);
                    *depth -= 1;
                    if *depth == 0 {
                        state = State::Normal;
                    }
                }
            }
            State::Single { e_string, escaped } => {
                push_masked(&mut original, &mut masked, ch);
                if *escaped {
                    *escaped = false;
                } else if *e_string && ch == '\\' {
                    *escaped = true;
                } else if ch == '\'' {
                    if next == Some('\'') {
                        index += 1;
                        push_masked(&mut original, &mut masked, chars[index].1);
                    } else {
                        state = State::Normal;
                    }
                }
            }
            State::Double => {
                push_both(&mut original, &mut masked, ch);
                if ch == '"' {
                    if next == Some('"') {
                        index += 1;
                        push_both(&mut original, &mut masked, chars[index].1);
                    } else {
                        state = State::Normal;
                    }
                }
            }
            State::Dollar(tag) => {
                if ch == '$' {
                    let terminator = format!("${tag}$");
                    if let Some(rest) = sql.get(byte..) {
                        if rest.starts_with(terminator.as_str()) {
                            for close_ch in terminator.chars() {
                                push_masked(&mut original, &mut masked, close_ch);
                            }
                            state = State::Normal;
                            index += terminator.chars().count();
                            continue;
                        }
                    }
                }
                push_masked(&mut original, &mut masked, ch);
            }
        }
        index += 1;
    }
    finish_statement(
        &mut statements,
        &mut original,
        &mut masked,
        buffer_start,
        sql,
    );
    statements
}

fn finish_statement(
    statements: &mut Vec<SqlStatement>,
    original: &mut String,
    masked: &mut String,
    buffer_start: usize,
    source: &str,
) {
    // Start at the first real SQL byte, not at a leading comment: the masked view blanks comments
    // and strings, so its first non-whitespace byte is the first token the linter may act on.
    let Some(start) = masked
        .as_bytes()
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
    else {
        original.clear();
        masked.clear();
        return;
    };
    let end = original.trim_end().len();
    if start < end {
        let sql = original.get(start..end).unwrap_or_default().to_owned();
        let mask = masked.get(start..end).unwrap_or_default().to_owned();
        if !mask.trim().is_empty() {
            let absolute_start = buffer_start.saturating_add(start);
            let line = 1 + source[..absolute_start]
                .bytes()
                .filter(|byte| *byte == b'\n')
                .count();
            statements.push(SqlStatement {
                sql,
                masked: mask,
                start: absolute_start,
                line,
            });
        }
    }
    original.clear();
    masked.clear();
}

/// Keep the character in both views (normal SQL and quoted identifiers).
fn push_both(original: &mut String, masked: &mut String, ch: char) {
    original.push(ch);
    masked.push(ch);
}

/// Keep the character in the original but blank it in the masked view; line breaks are preserved.
fn push_masked(original: &mut String, masked: &mut String, ch: char) {
    original.push(ch);
    if ch == '\n' || ch == '\r' {
        masked.push(ch);
    } else {
        // Preserve byte offsets for diagnostics.
        for _ in 0..ch.len_utf8() {
            masked.push(' ');
        }
    }
}

fn previous_is_identifier(chars: &[(usize, char)], index: usize) -> bool {
    index
        .checked_sub(1)
        .and_then(|previous| chars.get(previous))
        .is_some_and(|(_, ch)| ch.is_alphanumeric() || *ch == '_' || *ch == '$')
}

fn is_e_string_prefix(chars: &[(usize, char)], quote_index: usize) -> bool {
    let Some((quote_byte, _)) = chars.get(quote_index) else {
        return false;
    };
    let Some((prefix_byte, prefix)) = quote_index.checked_sub(1).and_then(|i| chars.get(i)) else {
        return false;
    };
    if *quote_byte != prefix_byte + prefix.len_utf8() {
        return false;
    }
    if !matches!(prefix, 'e' | 'E') {
        return false;
    }
    match quote_index.checked_sub(2).and_then(|i| chars.get(i)) {
        Some((_, before)) => !(before.is_alphanumeric() || *before == '_' || *before == '$'),
        None => true,
    }
}

/// Index of the closing `$` of a dollar-quote tag starting at `chars[open]` (`$`).
fn dollar_tag_end(chars: &[(usize, char)], open: usize) -> Option<usize> {
    let mut index = open + 1;
    let mut tag_len = 0_usize;
    while let Some((_, ch)) = chars.get(index) {
        if *ch == '$' {
            return Some(index);
        }
        let valid = if tag_len == 0 {
            ch.is_ascii_alphabetic() || *ch == '_'
        } else {
            ch.is_ascii_alphanumeric() || *ch == '_'
        };
        if !valid || tag_len >= 63 {
            return None;
        }
        tag_len += 1;
        index += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_simple_statements_and_keeps_lines() {
        let statements = split(
            "-- header\nSET lock_timeout = '5s';\n\nCREATE TABLE t (id int);\nALTER TABLE t ADD COLUMN a int;\n",
        );
        assert_eq!(statements.len(), 3);
        assert_eq!(statements[0].sql, "SET lock_timeout = '5s'");
        assert_eq!(statements[0].line, 2);
        assert_eq!(statements[1].sql, "CREATE TABLE t (id int)");
        assert_eq!(statements[1].line, 4);
        assert_eq!(statements[2].line, 5);
    }

    #[test]
    fn dollar_quoted_bodies_do_not_split() {
        let sql = "CREATE OR REPLACE FUNCTION f() RETURNS void LANGUAGE plpgsql AS $$\n\
                   BEGIN\n\
                     ALTER TABLE t ADD COLUMN x int;\n\
                     PERFORM 1;\n\
                   END;\n\
                   $$;\n\
                   SELECT 1;";
        let statements = split(sql);
        assert_eq!(statements.len(), 2);
        assert!(statements[0].sql.contains("ALTER TABLE"));
        assert!(!statements[0].masked.contains("ALTER TABLE"));
        assert_eq!(statements[1].sql, "SELECT 1");
    }

    #[test]
    fn tagged_dollar_quotes_and_nested_comments() {
        let sql = "SELECT $body$ ; $body$;\n\
                   /* outer /* inner ; */ still */\n\
                   SELECT 2;";
        let statements = split(sql);
        assert_eq!(statements.len(), 2);
        assert_eq!(statements[0].sql, "SELECT $body$ ; $body$");
        assert_eq!(statements[1].sql, "SELECT 2");
    }

    #[test]
    fn strings_identifiers_and_escaped_quotes() {
        let sql = "INSERT INTO \"weird;name\" VALUES ('a;b', E'c\\';d');\nSELECT 1;";
        let statements = split(sql);
        assert_eq!(statements.len(), 2);
        assert!(statements[0].sql.contains("\"weird;name\""));
        assert!(statements[0].masked.contains("\"weird;name\""));
        assert!(!statements[0].masked.contains("a;b"));
        assert_eq!(statements[1].sql, "SELECT 1");
    }

    #[test]
    fn comment_only_input_has_no_statements() {
        assert!(split("-- one\n/* two */\n").is_empty());
        assert!(split("   ;  ; ").is_empty());
    }

    #[test]
    fn masking_keeps_byte_length_and_keywords() {
        let statements = split("ALTER TABLE \"t\" ADD COLUMN a text DEFAULT 'é;';");
        assert_eq!(statements.len(), 1);
        assert_eq!(statements[0].sql.len(), statements[0].masked.len());
        assert!(statements[0].masked.contains("ALTER TABLE \"t\""));
        assert!(statements[0].masked.contains("DEFAULT"));
        assert!(!statements[0].masked.contains('é'));
    }
}
