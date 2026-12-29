//! Imported Prisma migration history.
//!
//! `backend-rs/db/migrations/**` is a byte-for-byte copy of
//! `core-back/prisma/migrations/**` (same directory names, same `migration.sql`). Prisma identifies a
//! migration by its directory name, so keeping the names identical lets the TypeScript core and the
//! Rust core share one database during coexistence.
//!
//! The loader is deliberately strict about UTF-8 and path traversal and deliberately lenient about
//! extra files (Prisma ignores them): only directories are migrations, and only `migration.sql`
//! inside them is executed.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use crate::migrate::checksum;
use crate::migrate::MigrateError;

/// Prisma's migration lock file name.
pub const MIGRATION_LOCK_FILENAME: &str = "migration_lock.toml";
/// The script file inside every migration directory.
pub const MIGRATION_SCRIPT_FILENAME: &str = "migration.sql";
/// Marker that asks the Rust migrator to execute the script outside a transaction.
pub const NO_TRANSACTION_MARKER: &str = "-- pgw:no-transaction";
/// Environment override for the packaged history directory.
pub const MIGRATIONS_DIR_ENV: &str = "PG_MIGRATIONS_DIR";

/// How a migration script is executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationMode {
    /// One transaction per migration (Prisma's default and every imported migration).
    Transactional,
    /// Statements are executed one by one in autocommit mode. Required for
    /// `CREATE INDEX CONCURRENTLY` and `VACUUM`, which PostgreSQL refuses inside a transaction.
    NoTransaction,
}

impl MigrationMode {
    /// Stable JSON/CLI spelling.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Transactional => "transaction",
            Self::NoTransaction => "no-transaction",
        }
    }
}

impl fmt::Display for MigrationMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl serde::Serialize for MigrationMode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// One migration directory.
#[derive(Clone)]
pub struct MigrationFile {
    /// Directory name, identical to `_prisma_migrations.migration_name`.
    pub name: String,
    /// Absolute or caller-relative path to the directory.
    pub dir: PathBuf,
    /// Exact script text (UTF-8) used for execution and checksums.
    pub sql: String,
    /// Prisma-compatible zero-padded SHA-256 of `sql`.
    pub checksum: String,
    /// Transactional or autocommit.
    pub mode: MigrationMode,
    /// Script size, for reports only.
    pub bytes: usize,
}

impl fmt::Debug for MigrationFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print the script: a future migration could contain a secret literal.
        f.debug_struct("MigrationFile")
            .field("name", &self.name)
            .field("dir", &self.dir)
            .field("checksum", &self.checksum)
            .field("mode", &self.mode)
            .field("bytes", &self.bytes)
            .finish()
    }
}

/// The complete history in apply order.
#[derive(Clone)]
pub struct MigrationHistory {
    /// Directory the history was loaded from.
    pub dir: PathBuf,
    /// Sorted by directory name (byte order), which is Prisma's order.
    pub migrations: Vec<MigrationFile>,
    /// Contents of `migration_lock.toml` when present.
    pub lockfile: Option<String>,
}

impl fmt::Debug for MigrationHistory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MigrationHistory")
            .field("dir", &self.dir)
            .field("migrations", &self.migrations.len())
            .field("lockfile", &self.lockfile.is_some())
            .finish()
    }
}

impl MigrationHistory {
    /// Load `dir`, sorted by migration name.
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, MigrateError> {
        let dir = dir.as_ref();
        if !dir.is_dir() {
            return Err(MigrateError::History(format!(
                "migrations directory {} does not exist or is not a directory",
                dir.display()
            )));
        }
        let mut directories: Vec<(String, PathBuf)> = Vec::new();
        let mut lockfile = None;
        let entries = std::fs::read_dir(dir).map_err(|error| {
            MigrateError::History(format!(
                "cannot read migrations directory {}: {error}",
                dir.display()
            ))
        })?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                MigrateError::History(format!(
                    "cannot read an entry of {}: {error}",
                    dir.display()
                ))
            })?;
            let path = entry.path();
            let file_type = entry.file_type().map_err(|error| {
                MigrateError::History(format!("cannot stat {}: {error}", path.display()))
            })?;
            if file_type.is_symlink() {
                return Err(MigrateError::History(format!(
                    "{} is a symbolic link; migration directories must be real directories",
                    path.display()
                )));
            }
            if file_type.is_file() {
                if entry.file_name() == MIGRATION_LOCK_FILENAME {
                    lockfile = Some(std::fs::read_to_string(&path).map_err(|error| {
                        MigrateError::History(format!("cannot read {}: {error}", path.display()))
                    })?);
                }
                // Prisma ignores other files (README.md, .DS_Store, ...). Doing the same keeps a
                // packager from having to strip them.
                continue;
            }
            if !file_type.is_dir() {
                continue;
            }
            let name = entry
                .file_name()
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| {
                    MigrateError::History(format!(
                        "migration directory name is not valid UTF-8: {}",
                        path.display()
                    ))
                })?;
            validate_directory_name(&name, &path)?;
            directories.push((name, path));
        }

        directories.sort_by(|left, right| left.0.cmp(&right.0));
        let mut seen = BTreeSet::new();
        let mut migrations = Vec::with_capacity(directories.len());
        for (name, path) in directories {
            if !seen.insert(name.clone()) {
                return Err(MigrateError::History(format!(
                    "duplicate migration directory name {name}"
                )));
            }
            migrations.push(load_one(name, path)?);
        }
        Ok(Self {
            dir: dir.to_path_buf(),
            migrations,
            lockfile,
        })
    }

    /// Resolve a subdirectory or file under the shipped `db/` tree.
    ///
    /// Order: `<exe_dir>/../share/db/<rel>` (for packaged releases), then the compile-time
    /// `backend-rs/db/<rel>` path (for source checkouts and tests).
    #[must_use]
    pub fn resolve_db_subpath(rel: &str) -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(bin_dir) = exe.parent() {
                let packaged = bin_dir.join("../share/db").join(rel);
                if packaged.exists() {
                    return packaged;
                }
            }
        }
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../db")
            .join(rel)
    }

    /// The history shipped in `backend-rs/db/migrations`, `share/db/migrations`, or `PG_MIGRATIONS_DIR`.
    #[must_use]
    pub fn default_dir() -> PathBuf {
        if let Ok(dir) = std::env::var(MIGRATIONS_DIR_ENV) {
            if !dir.trim().is_empty() {
                return PathBuf::from(dir);
            }
        }
        Self::resolve_db_subpath("migrations")
    }

    /// Load the default history.
    pub fn load_default() -> Result<Self, MigrateError> {
        Self::load(Self::default_dir())
    }

    /// Names in apply order.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.migrations
            .iter()
            .map(|migration| migration.name.as_str())
            .collect()
    }

    /// Find one migration by exact directory name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&MigrationFile> {
        self.migrations
            .iter()
            .find(|migration| migration.name == name)
    }

    /// Verify `db/migrations.sha256` (or another manifest) against the loaded bytes.
    ///
    /// The format is `sha256sum`'s: `<64 hex>  <path>`, paths relative to the history directory
    /// (optionally prefixed with `./`). Comment lines start with `#`.
    pub fn verify_manifest(&self, manifest: &Path) -> Result<usize, MigrateError> {
        let text = std::fs::read_to_string(manifest).map_err(|error| {
            MigrateError::History(format!(
                "cannot read manifest {}: {error}",
                manifest.display()
            ))
        })?;
        let mut checked = 0_usize;
        for (line_number, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.splitn(2, char::is_whitespace);
            let expected = parts.next().unwrap_or_default();
            let relative = parts.next().unwrap_or_default().trim();
            if expected.len() != 64 || relative.is_empty() {
                return Err(MigrateError::History(format!(
                    "{}:{}: expected `<sha256>  <migration>/migration.sql`",
                    manifest.display(),
                    line_number + 1
                )));
            }
            let relative = relative.trim_start_matches("./");
            if relative == MIGRATION_LOCK_FILENAME {
                let lock = self.lockfile.as_deref().ok_or_else(|| {
                    MigrateError::History(format!(
                        "{}:{}: manifest lists {MIGRATION_LOCK_FILENAME} but it is missing",
                        manifest.display(),
                        line_number + 1
                    ))
                })?;
                let actual = checksum::render(lock);
                if actual != expected {
                    return Err(MigrateError::History(format!(
                        "{}:{}: checksum mismatch for {MIGRATION_LOCK_FILENAME}",
                        manifest.display(),
                        line_number + 1
                    )));
                }
                checked += 1;
                continue;
            }
            let name = relative
                .strip_suffix(format!("/{MIGRATION_SCRIPT_FILENAME}").as_str())
                .ok_or_else(|| {
                    MigrateError::History(format!(
                        "{}:{}: unsupported manifest path {relative}",
                        manifest.display(),
                        line_number + 1
                    ))
                })?;
            let migration = self.get(name).ok_or_else(|| {
                MigrateError::History(format!(
                    "{}:{}: manifest names unknown migration {name}",
                    manifest.display(),
                    line_number + 1
                ))
            })?;
            if migration.checksum != expected {
                return Err(MigrateError::History(format!(
                    "{}:{}: checksum mismatch for {name} (manifest {expected}, file {})",
                    manifest.display(),
                    line_number + 1,
                    migration.checksum
                )));
            }
            checked += 1;
        }
        Ok(checked)
    }
}

fn validate_directory_name(name: &str, path: &Path) -> Result<(), MigrateError> {
    if name.is_empty() || name == "." || name == ".." {
        return Err(MigrateError::History(format!(
            "invalid migration directory name {name:?}"
        )));
    }
    if name.len() > 255 {
        return Err(MigrateError::History(format!(
            "migration directory name is longer than 255 bytes: {}",
            path.display()
        )));
    }
    if name.contains('/') || name.contains('\\') || name.contains('\0') {
        return Err(MigrateError::History(format!(
            "migration directory name contains a path separator: {name:?}"
        )));
    }
    let path = Path::new(name);
    if path
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(MigrateError::History(format!(
            "migration directory name is not a single path component: {name:?}"
        )));
    }
    Ok(())
}

fn load_one(name: String, dir: PathBuf) -> Result<MigrationFile, MigrateError> {
    let script_path = dir.join(MIGRATION_SCRIPT_FILENAME);
    let metadata = std::fs::symlink_metadata(&script_path).map_err(|error| {
        MigrateError::History(format!(
            "migration {name} has no usable {MIGRATION_SCRIPT_FILENAME}: {error}"
        ))
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(MigrateError::History(format!(
            "migration {name}: {} must be a regular file, not a symlink or directory",
            script_path.display()
        )));
    }
    let bytes = std::fs::read(&script_path).map_err(|error| {
        MigrateError::History(format!("cannot read {}: {error}", script_path.display()))
    })?;
    let sql = String::from_utf8(bytes).map_err(|_| {
        MigrateError::History(format!(
            "{} is not valid UTF-8; Prisma migration scripts must be UTF-8",
            script_path.display()
        ))
    })?;
    let checksum = checksum::render(&sql);
    let mode = detect_mode(&sql);
    let size = sql.len();
    Ok(MigrationFile {
        name,
        dir,
        sql,
        checksum,
        mode,
        bytes: size,
    })
}

/// Detect `-- pgw:no-transaction` in the leading comment block.
#[must_use]
pub fn detect_mode(script: &str) -> MigrationMode {
    let script = script.strip_prefix('\u{feff}').unwrap_or(script);
    let mut comments = 0_usize;
    for line in script.lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix(NO_TRANSACTION_MARKER) {
            if rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with(':') {
                return MigrationMode::NoTransaction;
            }
        }
        // Only the leading comment block is considered; the marker after a statement is ignored.
        if !trimmed.starts_with("--") {
            break;
        }
        comments += 1;
        if comments >= 5 {
            break;
        }
    }
    MigrationMode::Transactional
}

/// Prisma directory name: 14 UTC timestamp digits, `_`, then `[a-z0-9_]+`.
#[must_use]
pub fn is_valid_migration_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.len() < 16 || bytes.len() > 255 {
        return false;
    }
    if !bytes[..14].iter().all(u8::is_ascii_digit) || bytes[14] != b'_' {
        return false;
    }
    let rest = &bytes[15..];
    !rest.is_empty()
        && rest
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
}

/// The 14-digit timestamp of a migration name.
#[must_use]
pub fn timestamp_prefix(name: &str) -> Option<&str> {
    let bytes = name.as_bytes();
    if bytes.len() >= 14 && bytes[..14].iter().all(u8::is_ascii_digit) {
        name.get(..14)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history() -> MigrationHistory {
        MigrationHistory::load_default().expect("shipped migration history")
    }

    #[test]
    fn imported_history_is_complete_and_ordered() {
        let history = history();
        assert_eq!(
            history.migrations.len(),
            91,
            "91 migrations imported (60 baseline + 8 Campaign 1 + 5 Campaign v2 R1/R2/R4 indexes + 1 approval integrity index + 1 access roles + 1 schema version 49 + 1 merchant RLS default privileges + 1 gateway suspension and health + 1 provider identity and plane policy + 1 provider identity indexes + 1 object-storage plane isolation + 1 crypto profile tolerance + 1 sandbox refund operations + 1 outbox aggregate_id index + 1 partial ledger_entry_id unique index + 1 slim attempt search trigram index + 1 drop unused attempt indexes + 1 plane fence update fast path + 1 checkout window abandonment + 2 financial integrity guards and indexes)"
        );
        assert_eq!(
            history.migrations.first().map(|m| m.name.as_str()),
            Some("20261103000000_postgres18_init")
        );
        assert_eq!(
            history.migrations.last().map(|m| m.name.as_str()),
            Some("20261229121000_financial_integrity_indexes")
        );
        let mut names = history.names();
        let sorted = {
            let mut copy = names.clone();
            copy.sort_unstable();
            copy
        };
        assert_eq!(
            names, sorted,
            "apply order is byte order of the directory name"
        );
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), history.migrations.len(), "names are unique");
        assert!(history
            .lockfile
            .as_deref()
            .is_some_and(|lock| lock.contains("provider = \"postgresql\"")));
    }

    #[test]
    fn imported_migrations_match_manifest() {
        let history = history();
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../db/migrations.sha256");
        assert_eq!(
            history.verify_manifest(&manifest).expect("manifest"),
            history.migrations.len() + 1,
            "every migration plus migration_lock.toml"
        );
    }

    #[test]
    fn mode_marker_is_recognised_only_in_the_leading_comment() {
        assert_eq!(
            detect_mode("-- pgw:no-transaction\nCREATE INDEX CONCURRENTLY i ON t (a);"),
            MigrationMode::NoTransaction
        );
        assert_eq!(
            detect_mode("\n-- reason\n-- pgw:no-transaction: concurrent index\nSELECT 1;"),
            MigrationMode::NoTransaction
        );
        assert_eq!(
            detect_mode("SELECT 1;\n-- pgw:no-transaction\nCREATE INDEX i ON t (a);"),
            MigrationMode::Transactional
        );
        assert_eq!(
            detect_mode("CREATE TABLE t (id int);"),
            MigrationMode::Transactional
        );
    }

    #[test]
    fn name_validation_accepts_prisma_names_and_rejects_paths() {
        assert!(is_valid_migration_name(
            "20261126100000_communication_channels"
        ));
        assert!(is_valid_migration_name(
            "20261116130000_case_management_taxonomy"
        ));
        assert!(!is_valid_migration_name("2026112610000_short"));
        assert!(!is_valid_migration_name("20261126100000_BadCase"));
        assert!(!is_valid_migration_name("20261126100000_"));
        assert!(!is_valid_migration_name("../../etc/passwd"));
        assert_eq!(
            timestamp_prefix("20261126100000_communication_channels"),
            Some("20261126100000")
        );
        assert_eq!(timestamp_prefix("nope"), None);
    }

    #[test]
    fn rejects_a_missing_script_and_a_missing_directory() {
        let dir = std::env::temp_dir().join(format!(
            "pgw-migrate-history-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(dir.join("20260101000000_empty")).expect("temp dir");
        let error = MigrationHistory::load(&dir).expect_err("missing migration.sql");
        assert!(error.to_string().contains("migration.sql"));
        std::fs::remove_dir_all(&dir).ok();

        let missing = dir.join("does-not-exist");
        assert!(MigrationHistory::load(&missing).is_err());
    }

    #[test]
    fn rejects_a_changed_manifest() {
        let history = history();
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../db/migrations.sha256");
        let text = std::fs::read_to_string(&manifest).expect("manifest");
        let edited = text.replacen(
            "a3aa86db6995f000f5420bb87411c3d8075986b624b49351408e4cd837c3e88e",
            "0000000000000000000000000000000000000000000000000000000000000000",
            1,
        );
        let dir = std::env::temp_dir().join(format!(
            "pgw-migrate-manifest-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("manifest.sha256");
        std::fs::write(&path, edited).expect("write manifest");
        let error = history
            .verify_manifest(&path)
            .expect_err("checksum mismatch must fail");
        assert!(error.to_string().contains("checksum mismatch"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
