//! Prisma migration-script checksums.
//!
//! Port of `schema-engine/connectors/schema-connector/src/checksum.rs` (Prisma 7.10, the version
//! pinned by `core-back`). Prisma stores `sha256(script)` as 64 lowercase hex characters in
//! `_prisma_migrations.checksum`. It covers the raw script string only (no name, timestamp or
//! normalisation), but a **comparison** accepts the same script with CRLF changed to LF and LF
//! changed to CRLF, plus the old unpadded hex form written by Prisma before 2.22.0
//! (prisma-engines#1887). New rows are always written in the zero-padded form.
//!
//! This module is pure so the compatibility vectors can be tested without a database.

#![forbid(unsafe_code)]

use std::fmt::Write as _;

/// Length of a padded SHA-256 checksum in ASCII characters.
pub const CHECKSUM_STR_LEN: usize = 64;

/// How a stored checksum matched the script. Deploy reports the non-`Exact` forms as warnings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumMatch {
    /// Byte-for-byte SHA-256 equality.
    Exact,
    /// The stored checksum is the SHA-256 of the script with CRLF normalised to LF.
    NormalizedLineEndings,
    /// The stored checksum is the SHA-256 of the script with LF normalised to CRLF.
    CrlfLineEndings,
    /// The stored checksum uses the obsolete unpadded hex form.
    LegacyUnpadded,
}

impl ChecksumMatch {
    /// True when a warning should be recorded for an already-applied migration.
    #[must_use]
    pub fn is_legacy(self) -> bool {
        !matches!(self, Self::Exact)
    }
}

/// `checksum::render_checksum`: the zero-padded lowercase hex SHA-256 of the exact script.
#[must_use]
pub fn render(script: &str) -> String {
    format_padded(&pg_crypto::sha256(script.as_bytes()))
}

/// SHA-256 of the exact script bytes (for manifest tests).
#[must_use]
pub fn digest(script: &str) -> [u8; 32] {
    let bytes = pg_crypto::sha256(script.as_bytes());
    let mut out = [0_u8; 32];
    // `sha256` always returns 32 bytes; copy defensively without indexing past the end.
    for (slot, byte) in out.iter_mut().zip(bytes.iter()) {
        *slot = *byte;
    }
    out
}

fn format_padded(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        // Writing into a String cannot fail; `let _` keeps this module panic-free.
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn format_unpadded(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:x}");
    }
    out
}

/// `checksum::script_matches_checksum`, including the two line-ending alternatives and the old
/// unpadded format. An empty stored checksum is compared as a padded checksum (Prisma does this).
#[must_use]
pub fn matches(script: &str, stored: &str) -> Option<ChecksumMatch> {
    let padded = stored.is_empty() || stored.len() == CHECKSUM_STR_LEN;
    // Prisma's algorithm is defined over the replaced string, so the two alternatives need an
    // owned buffer that outlives the comparison loop.
    let lf = normalise_crlf(script);
    let crlf = normalise_lf(script);
    let candidates = [
        (script, ChecksumMatch::Exact),
        (lf.as_str(), ChecksumMatch::NormalizedLineEndings),
        (crlf.as_str(), ChecksumMatch::CrlfLineEndings),
    ];
    for (candidate, kind) in candidates {
        let hash = pg_crypto::sha256(candidate.as_bytes());
        let formatted = if padded {
            format_padded(&hash)
        } else {
            format_unpadded(&hash)
        };
        if formatted == stored {
            return Some(if padded {
                kind
            } else {
                ChecksumMatch::LegacyUnpadded
            });
        }
    }
    None
}

fn normalise_crlf(script: &str) -> String {
    script.replace("\r\n", "\n")
}

fn normalise_lf(script: &str) -> String {
    script.replace('\n', "\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prisma_reference_vector() {
        // From prisma-engines checksum.rs `format_checksum_does_not_strip_zeros`.
        assert_eq!(
            render("hello"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(render("abcd").len(), CHECKSUM_STR_LEN);
    }

    #[test]
    fn imported_migration_checksums_match_sha256sum() {
        // `sha256sum core-back/prisma/migrations/20261103000000_postgres18_init/migration.sql`
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../db/migrations/20261103000000_postgres18_init/migration.sql");
        let sql = std::fs::read_to_string(&path).expect("imported baseline migration");
        assert_eq!(
            render(&sql),
            "a3aa86db6995f000f5420bb87411c3d8075986b624b49351408e4cd837c3e88e"
        );
    }

    #[test]
    fn line_ending_variants_match_both_ways() {
        let unix = "CREATE TABLE t (id int);\nALTER TABLE t ADD COLUMN a int;\n";
        let windows = unix.replace('\n', "\r\n");
        assert_eq!(matches(unix, &render(unix)), Some(ChecksumMatch::Exact));
        assert_eq!(
            matches(unix, &render(&windows)),
            Some(ChecksumMatch::CrlfLineEndings)
        );
        assert_eq!(
            matches(&windows, &render(unix)),
            Some(ChecksumMatch::NormalizedLineEndings)
        );
    }

    #[test]
    fn legacy_unpadded_checksums_are_accepted_but_not_written() {
        // First short string whose SHA-256 starts with a zero byte: the old Prisma writer dropped
        // that leading zero, producing a 63-character checksum.
        let script = "migration-34";
        let padded = render(script);
        assert_eq!(
            padded,
            "0f73be7e8b2dec6f00333b9fec3363573eb0900527f530d359b6da43de19415b"
        );
        assert_eq!(padded.len(), 64);
        // The obsolete writer formatted each byte with `{:x}`, so every zero nibble is dropped,
        // not just the leading one (and a 0x00 byte disappears).
        let unpadded = "f73be7e8b2dec6f0333b9fec3363573eb090527f530d359b6da43de19415b".to_owned();
        assert_eq!(unpadded.len(), 61);
        assert_eq!(
            matches(script, &unpadded),
            Some(ChecksumMatch::LegacyUnpadded)
        );
        assert_eq!(render(script), padded);
    }

    #[test]
    fn edited_scripts_are_refused() {
        assert_eq!(matches("SELECT 1;", &render("SELECT 2;")), None);
        assert_eq!(matches("SELECT 1;", "not-a-checksum"), None);
    }
}
