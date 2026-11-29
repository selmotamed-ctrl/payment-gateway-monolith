//! Secrets store and rotation (`pgctl secrets`, D4-T04).
//!
//! The store is a `NAME=value` file with mode 0600 read by the executor
//! ([`crate::provision_exec::Secrets`]). It is the cleartext staging format for the encrypted
//! `secrets.age` store of chapter 7 §8: `age` is not a workspace dependency yet (the port plan
//! forbids adding one in this milestone), so `pgctl` writes and reads the 0600 file and the
//! operator moves it into the age store with `age -e -r <recipient> -o secrets.age secrets.env`
//! and deletes the cleartext. The module also owns the rotation procedures that do not need the
//! age layer: generate a new random value, replace it atomically, and tell the operator which
//! services must be restarted.
//!
//! Values are never printed unless the operator asks for them explicitly (`secrets get --reveal`)
//! and never appear in a log line. `list` prints names and a truncated SHA-256 fingerprint.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::util;

/// Length of a generated secret in bytes (base64url has no padding; 32 bytes = 43 chars).
pub const GENERATED_BYTES: usize = 32;

/// A loaded store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretStore {
    /// File path.
    pub path: PathBuf,
    /// Values by upper-case name (`DB_PASSWORD`).
    pub values: BTreeMap<String, String>,
}

impl SecretStore {
    /// Load and validate a store: regular file, mode 0600, `NAME=value` lines.
    pub fn load(path: &Path) -> Result<Self, String> {
        let metadata =
            std::fs::metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
        if !metadata.is_file() {
            return Err(format!("{} is not a regular file", path.display()));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o077 != 0 {
                return Err(format!(
                    "{} must be mode 0600 (not readable by group/others)",
                    path.display()
                ));
            }
        }
        let parsed = pg_deploy_config::parse_env_file(path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        let mut values = BTreeMap::new();
        for (name, value) in parsed {
            let name = name.trim().to_ascii_uppercase();
            if name.is_empty() || value.trim().is_empty() {
                continue;
            }
            values.insert(name, value);
        }
        Ok(Self {
            path: path.to_path_buf(),
            values,
        })
    }

    /// Create an empty store (or keep an existing one) with mode 0600.
    pub fn init(path: &Path, force: bool) -> Result<Self, String> {
        if path.exists() && !force {
            return Self::load(path);
        }
        let store = Self {
            path: path.to_path_buf(),
            values: BTreeMap::new(),
        };
        store.save()?;
        Ok(store)
    }

    /// Persist atomically with mode 0600.
    pub fn save(&self) -> Result<(), String> {
        let mut text = String::from(
            "# pgctl secrets: NAME=value, mode 0600. Move into secrets.age and delete this file.\n",
        );
        for (name, value) in &self.values {
            text.push_str(name);
            text.push('=');
            text.push_str(value);
            text.push('\n');
        }
        util::write_atomic(&self.path, text.as_bytes(), 0o600)
            .map_err(|error| format!("{}: {error}", self.path.display()))
    }

    /// Names, sorted (the map already is).
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.values.keys().map(String::as_str).collect()
    }

    /// A short fingerprint that identifies a value without revealing it.
    #[must_use]
    pub fn fingerprint(&self, name: &str) -> Option<String> {
        let value = self.values.get(&name.to_ascii_uppercase())?;
        let digest = util::sha256_bytes(value.as_bytes());
        Some(format!(
            "sha256:{} ({} chars)",
            &digest[..12],
            value.chars().count()
        ))
    }

    /// Insert or replace a value. Refuses an empty value.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let name = name.trim().to_ascii_uppercase();
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            return Err(format!("'{name}' is not a valid secret name ([A-Z0-9_])"));
        }
        if value.trim().is_empty() {
            return Err("a secret value must not be empty".to_owned());
        }
        if value.chars().any(|ch| ch == '\n' || ch == '\r') {
            return Err("a secret value must be one line".to_owned());
        }
        self.values.insert(name, value.to_owned());
        Ok(())
    }

    /// Rotate a value: generate a strong replacement and save. Returns the new fingerprint.
    pub fn rotate(&mut self, name: &str) -> Result<String, String> {
        let name = name.trim().to_ascii_uppercase();
        if !self.values.contains_key(&name) {
            return Err(format!("'{name}' is not in {}", self.path.display()));
        }
        let value = generate()?;
        self.values.insert(name.clone(), value);
        self.save()?;
        Ok(self
            .fingerprint(&name)
            .unwrap_or_else(|| "sha256:unavailable".to_owned()))
    }

    /// Values that look weak (placeholder words, low entropy). Names only.
    #[must_use]
    pub fn weak(&self) -> Vec<(String, String)> {
        let mut weak = Vec::new();
        for (name, value) in &self.values {
            if let Some(reason) = pg_deploy_config::weak_secret_reason(value) {
                weak.push((name.clone(), reason));
            }
        }
        weak
    }
}

/// Generate a base64url secret from the OS CSPRNG.
pub fn generate() -> Result<String, String> {
    let mut bytes = [0u8; GENERATED_BYTES];
    let mut source =
        std::fs::File::open("/dev/urandom").map_err(|error| format!("/dev/urandom: {error}"))?;
    source
        .read_exact(&mut bytes)
        .map_err(|error| format!("/dev/urandom: {error}"))?;
    Ok(base64url(&bytes))
}

/// Unpadded base64url (RFC 4648 §5), implemented here to avoid a new dependency.
#[must_use]
pub fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0] as u32;
        let second = chunk.get(1).copied().unwrap_or(0) as u32;
        let third = chunk.get(2).copied().unwrap_or(0) as u32;
        let combined = (first << 16) | (second << 8) | third;
        out.push(ALPHABET[((combined >> 18) & 0x3f) as usize] as char);
        out.push(ALPHABET[((combined >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((combined >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(combined & 0x3f) as usize] as char);
        }
    }
    out
}

/// Read a secret value from stdin (never argv), trimming the trailing newline.
pub fn read_stdin_value() -> Result<String, String> {
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .map_err(|error| format!("stdin: {error}"))?;
    let value = text.trim_end_matches(['\n', '\r']).to_owned();
    if value.is_empty() {
        return Err("no value on stdin".to_owned());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_in(dir: &Path) -> SecretStore {
        let path = dir.join("secrets.env");
        SecretStore::init(&path, false).expect("init")
    }

    #[test]
    fn init_creates_a_private_file_and_round_trips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = store_in(dir.path());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&store.path)
                .expect("metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        store
            .set("db_password", "Kf9#mQ2vLx7$Rw4nZt8B")
            .expect("set");
        store.save().expect("save");
        let reloaded = SecretStore::load(&store.path).expect("load");
        assert_eq!(
            reloaded.values.get("DB_PASSWORD").map(String::as_str),
            Some("Kf9#mQ2vLx7$Rw4nZt8B")
        );
    }

    #[test]
    fn a_public_store_is_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("secrets.env");
        std::fs::write(&path, "DB_PASSWORD=abc\n").expect("write");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("mode");
        }
        let error = SecretStore::load(&path).expect_err("refused");
        assert!(error.contains("0600"), "{error}");
    }

    #[test]
    fn rotation_replaces_the_value_and_reports_a_fingerprint() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = store_in(dir.path());
        store.set("REDIS_PASSWORD", "old").expect("set");
        store.save().expect("save");
        let before = store.fingerprint("REDIS_PASSWORD").expect("fingerprint");
        let after = store.rotate("redis_password").expect("rotate");
        assert_ne!(before, after);
        let reloaded = SecretStore::load(&store.path).expect("load");
        let value = reloaded
            .values
            .get("REDIS_PASSWORD")
            .expect("rotated value");
        assert_ne!(value, "old");
        assert!(value.len() >= 32, "{value}");
        // The fingerprint never contains the value.
        assert!(!after.contains(value.as_str()));
    }

    #[test]
    fn names_are_normalised_and_empty_values_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = store_in(dir.path());
        store.set(" smtp_password ", "x").expect("set");
        assert!(store.values.contains_key("SMTP_PASSWORD"));
        assert!(store.set("SMTP_PASSWORD", "  ").is_err());
        assert!(store.set("bad name", "x").is_err());
        assert!(store.rotate("MISSING").is_err());
    }

    #[test]
    fn weak_values_are_reported_by_name_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = store_in(dir.path());
        store.set("DB_PASSWORD", "change-me-please").expect("set");
        let weak = store.weak();
        assert_eq!(weak.len(), 1);
        assert_eq!(weak[0].0, "DB_PASSWORD");
        assert!(!weak[0].1.contains("change-me-please"));
    }

    #[test]
    fn base64url_matches_the_rfc_vectors() {
        assert_eq!(base64url(b""), "");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn generated_values_are_long_and_unique() {
        let first = generate().expect("generate");
        let second = generate().expect("generate");
        assert_ne!(first, second);
        assert_eq!(first.len(), 43);
        assert!(first
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'));
    }
}
