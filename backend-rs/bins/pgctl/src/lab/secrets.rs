//! Lab-internal secrets: generation, 0600 persistence, environment references and redaction.
//!
//! The TypeScript lab generated a JSON file with `node:crypto.randomBytes`. The Rust harness reads
//! the same kind of file but takes entropy from `/dev/urandom` (no new dependency) and stores hex
//! instead of base64url, because every consumer here accepts an opaque high-entropy string. The
//! file is created once per lab, mode 0600, under the git-ignored lab state directory, and is
//! reused on later runs so a redeploy does not rotate the database passwords.
//!
//! Object-store credentials are the only values that may come from the environment
//! (`services.objectStore.accessKeyEnv`/`secretKeyEnv`), matching the TypeScript behaviour for an
//! externally managed store.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::lab::model::{LabDocument, LabError};
use crate::util;

/// KMS master key (hex, 32 bytes).
pub const KMS_MASTER_KEY_HEX: &str = "KMS_MASTER_KEY_HEX";
/// Backup encryption key (hex, 32 bytes).
pub const BACKUP_ENCRYPTION_KEY_HEX: &str = "BACKUP_ENCRYPTION_KEY_HEX";
/// PostgreSQL owner password.
pub const PG_DB_PASSWORD: &str = "PG_DB_PASSWORD";
/// PostgreSQL streaming replication password.
pub const PG_REPLICATION_PASSWORD: &str = "PG_REPLICATION_PASSWORD";
/// Redis `requirepass`/ACL password.
pub const REDIS_PASSWORD: &str = "REDIS_PASSWORD";
/// Dedicated audit database password.
pub const AUDIT_DB_PASSWORD: &str = "AUDIT_DB_PASSWORD";
/// Dedicated log database password.
pub const LOG_DB_PASSWORD: &str = "LOG_DB_PASSWORD";
/// Fake Rails portal administrator password.
pub const FAKE_RAILS_ADMIN_PASSWORD: &str = "FAKE_RAILS_ADMIN_PASSWORD";
/// Fake Rails JWT secret.
pub const FAKE_RAILS_JWT_SECRET: &str = "FAKE_RAILS_JWT_SECRET";
/// Fake Rails seeder token.
pub const FAKE_RAILS_SEEDER_TOKEN: &str = "FAKE_RAILS_SEEDER_TOKEN";
/// Object-store access key.
pub const OBJECT_STORE_ACCESS_KEY: &str = "OBJECT_STORE_ACCESS_KEY";
/// Object-store secret key.
pub const OBJECT_STORE_SECRET_KEY: &str = "OBJECT_STORE_SECRET_KEY";

const REQUIRED: [&str; 12] = [
    KMS_MASTER_KEY_HEX,
    BACKUP_ENCRYPTION_KEY_HEX,
    PG_DB_PASSWORD,
    PG_REPLICATION_PASSWORD,
    REDIS_PASSWORD,
    AUDIT_DB_PASSWORD,
    LOG_DB_PASSWORD,
    FAKE_RAILS_ADMIN_PASSWORD,
    FAKE_RAILS_JWT_SECRET,
    FAKE_RAILS_SEEDER_TOKEN,
    OBJECT_STORE_ACCESS_KEY,
    OBJECT_STORE_SECRET_KEY,
];

/// The lab's generated secret values, keyed by their canonical environment-variable name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabSecrets {
    values: BTreeMap<String, String>,
}

impl LabSecrets {
    /// Build from an explicit map (tests and environment-provided stores).
    #[must_use]
    pub fn from_map(values: BTreeMap<String, String>) -> Self {
        Self { values }
    }

    /// A value by name, when present.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    /// A value by name, or the empty string (validation guarantees the required ones exist).
    #[must_use]
    pub fn value(&self, name: &str) -> &str {
        self.get(name).unwrap_or("")
    }

    /// True when the named value is present and non-empty.
    #[must_use]
    pub fn has(&self, name: &str) -> bool {
        self.get(name).is_some_and(|value| !value.is_empty())
    }

    /// Number of stored values.
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// True when the store is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Every value long enough to be worth redacting.
    #[must_use]
    pub fn secret_values(&self) -> Vec<String> {
        let mut values: Vec<String> = self
            .values
            .values()
            .filter(|value| value.len() >= 6)
            .cloned()
            .collect();
        values.sort_by_key(|value| std::cmp::Reverse(value.len()));
        values.dedup();
        values
    }

    /// The names, sorted (safe to print; never the values).
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.values.keys().map(String::as_str).collect()
    }

    /// The derived object-storage KEK keyring (`v1:<sha256(kms:object-storage)>`).
    #[must_use]
    pub fn object_storage_keyring(&self) -> String {
        let seed = format!("{}:object-storage", self.value(KMS_MASTER_KEY_HEX));
        format!("v1:{}", util::sha256_bytes(seed.as_bytes()))
    }

    /// Secret names the D5 storage plans reference, with the lab value under each alias.
    ///
    /// The plans use `{{secret:<name>}}` and `secret:<name>`; the executor's store lowercases keys,
    /// so the names here are lowercase. One owner role owns the live, audit and log databases in a
    /// lab, which is why several aliases share one generated value.
    #[must_use]
    pub fn provisioner_map(&self) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        let owner = self.value(PG_DB_PASSWORD);
        let replication = self.value(PG_REPLICATION_PASSWORD);
        let redis = self.value(REDIS_PASSWORD);
        let audit = self.value(AUDIT_DB_PASSWORD);
        let log = self.value(LOG_DB_PASSWORD);
        for name in ["pgw_owner_password", "pg_db_password", "pg_app_password"] {
            map.insert(name.to_owned(), owner.to_owned());
        }
        map.insert("pg_replication_password".to_owned(), replication.to_owned());
        for name in [
            "redis_password",
            "redis_core_password",
            "redis_backup_password",
            "redis_worker_password",
        ] {
            map.insert(name.to_owned(), redis.to_owned());
        }
        for name in [
            "audit_db_password",
            "audit_owner_password",
            "audit_writer_password",
        ] {
            map.insert(name.to_owned(), audit.to_owned());
        }
        for name in ["log_db_password", "log_writer_password"] {
            map.insert(name.to_owned(), log.to_owned());
        }
        map
    }

    /// `NAME=value` text for a 0600 env file consumed by `pgctl secrets`/the provisioner executor.
    #[must_use]
    pub fn env_file_text(&self) -> String {
        let mut text = String::from("# generated by pgctl lab; never commit this file\n");
        for (name, value) in &self.values {
            text.push_str(name);
            text.push('=');
            text.push_str(value);
            text.push('\n');
        }
        text
    }

    /// Write the env projection (0600, atomic).
    pub fn write_env_file(&self, path: &Path) -> Result<(), LabError> {
        util::write_atomic(path, self.env_file_text().as_bytes(), 0o600).map_err(|error| {
            LabError::Io {
                path: path.display().to_string(),
                message: error.to_string(),
            }
        })
    }

    fn fill_missing(
        &mut self,
        bytes: fn(usize) -> Result<String, LabError>,
    ) -> Result<(), LabError> {
        for name in REQUIRED {
            if !self.has(name) {
                let value = match name {
                    KMS_MASTER_KEY_HEX | BACKUP_ENCRYPTION_KEY_HEX => bytes(32)?,
                    FAKE_RAILS_ADMIN_PASSWORD => format!("Lab-{}-9a!", bytes(18)?),
                    FAKE_RAILS_JWT_SECRET | FAKE_RAILS_SEEDER_TOKEN => bytes(48)?,
                    OBJECT_STORE_ACCESS_KEY => format!("pglab{}", bytes(6)?),
                    _ => bytes(24)?,
                };
                self.values.insert(name.to_owned(), value);
            }
        }
        self.values.insert(
            "OBJECT_STORAGE_KEK_KEYRING".to_owned(),
            self.object_storage_keyring(),
        );
        Ok(())
    }
}

/// Path of the JSON secrets file for a lab.
#[must_use]
pub fn secrets_path(doc: &LabDocument, directory: &Path) -> PathBuf {
    directory.join(format!("lab-secrets.{}.json", doc.lab.name))
}

/// Read, complete and persist the lab secrets (0600). The file is created once and reused.
pub fn load_or_create_lab_secrets(
    doc: &LabDocument,
    directory: &Path,
    env: &BTreeMap<String, String>,
) -> Result<LabSecrets, LabError> {
    std::fs::create_dir_all(directory).map_err(|error| LabError::Io {
        path: directory.display().to_string(),
        message: error.to_string(),
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o700));
    }
    let path = secrets_path(doc, directory);
    let mut secrets = match std::fs::read_to_string(&path) {
        Ok(text) => {
            let values: BTreeMap<String, String> =
                serde_json::from_str(&text).map_err(|error| {
                    LabError::config(
                        path.display().to_string(),
                        format!("invalid lab secrets file: {error}; delete it to regenerate"),
                    )
                })?;
            LabSecrets::from_map(values)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            LabSecrets::from_map(BTreeMap::new())
        }
        Err(error) => {
            return Err(LabError::Io {
                path: path.display().to_string(),
                message: error.to_string(),
            })
        }
    };
    secrets.fill_missing(random_hex)?;
    if let Some(store) = &doc.services.object_store {
        if let Some(name) = &store.access_key_env {
            if let Some(value) = env.get(name).filter(|value| !value.is_empty()) {
                secrets
                    .values
                    .insert(OBJECT_STORE_ACCESS_KEY.to_owned(), value.clone());
            }
        }
        if let Some(name) = &store.secret_key_env {
            if let Some(value) = env.get(name).filter(|value| !value.is_empty()) {
                secrets
                    .values
                    .insert(OBJECT_STORE_SECRET_KEY.to_owned(), value.clone());
            }
        }
    }
    let json = serde_json::to_string_pretty(&secrets.values).unwrap_or_else(|_| "{}".to_owned());
    util::write_atomic(&path, format!("{json}\n").as_bytes(), 0o600).map_err(|error| {
        LabError::Io {
            path: path.display().to_string(),
            message: error.to_string(),
        }
    })?;
    Ok(secrets)
}

/// Hex of `bytes` bytes read from the operating-system CSPRNG.
pub fn random_hex(bytes: usize) -> Result<String, LabError> {
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut file = std::fs::File::open("/dev/urandom").map_err(|error| LabError::Io {
            path: "/dev/urandom".to_owned(),
            message: error.to_string(),
        })?;
        let mut buffer = vec![0u8; bytes];
        file.read_exact(&mut buffer).map_err(|error| LabError::Io {
            path: "/dev/urandom".to_owned(),
            message: error.to_string(),
        })?;
        Ok(util::hex_lower(&buffer))
    }
    #[cfg(not(unix))]
    {
        let _ = bytes;
        Err(LabError::precondition(
            "this build has no /dev/urandom; provide the lab secrets file explicitly",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::model::parse_lab_document;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    const DOC: &str = r#"
    {
      "version": 1,
      "lab": { "name": "secrets-lab" },
      "ssh": { "user": "lab", "keyPath": "~/.ssh/lab" },
      "machines": [
        { "id": "vm1", "address": "10.0.0.10",
          "roles": ["core", "storage", "cache", "logs", "backup", "object"] }
      ],
      "services": { "objectStore": { "machine": "vm1" } }
    }
    "#;

    fn temp_dir(name: &str) -> PathBuf {
        let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "pgctl-lab-{name}-{}-{}-{unique}",
            std::process::id(),
            util::now_unix()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        path
    }

    #[test]
    fn secrets_are_generated_persisted_and_reused() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let dir = temp_dir("secrets");
        let env = BTreeMap::new();
        let first = load_or_create_lab_secrets(&doc, &dir, &env).expect("create");
        for name in REQUIRED {
            assert!(first.has(name), "{name}");
            assert!(first.value(name).len() >= 6, "{name}");
        }
        assert!(first.object_storage_keyring().starts_with("v1:"));
        let path = secrets_path(&doc, &dir);
        assert!(path.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777,
                0o600
            );
        }
        let second = load_or_create_lab_secrets(&doc, &dir, &env).expect("reload");
        assert_eq!(first.value(PG_DB_PASSWORD), second.value(PG_DB_PASSWORD));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn environment_references_override_the_object_store_credentials() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let mut document = doc.clone();
        if let Some(store) = &mut document.services.object_store {
            store.access_key_env = Some("LAB_S3_KEY".to_owned());
            store.secret_key_env = Some("LAB_S3_SECRET".to_owned());
        }
        let dir = temp_dir("secrets-env");
        let env = BTreeMap::from([
            ("LAB_S3_KEY".to_owned(), "external-access".to_owned()),
            ("LAB_S3_SECRET".to_owned(), "external-secret".to_owned()),
        ]);
        let secrets = load_or_create_lab_secrets(&document, &dir, &env).expect("create");
        assert_eq!(secrets.value(OBJECT_STORE_ACCESS_KEY), "external-access");
        assert_eq!(secrets.value(OBJECT_STORE_SECRET_KEY), "external-secret");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn provisioner_aliases_cover_every_secret_the_storage_plans_reference() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let dir = temp_dir("secrets-aliases");
        let secrets = load_or_create_lab_secrets(&doc, &dir, &BTreeMap::new()).expect("create");
        let map = secrets.provisioner_map();
        for name in [
            "pgw_owner_password",
            "pg_db_password",
            "pg_app_password",
            "pg_replication_password",
            "redis_password",
            "redis_core_password",
            "audit_db_password",
            "audit_writer_password",
            "log_db_password",
        ] {
            assert!(
                map.get(name).is_some_and(|value| !value.is_empty()),
                "{name}"
            );
        }
        let store = crate::provision_exec::Secrets::from_map(&map);
        assert!(store.get("PGW_OWNER_PASSWORD").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_env_projection_round_trips_through_the_provisioner_parser() {
        let doc = parse_lab_document(DOC, "test", false).expect("doc");
        let dir = temp_dir("secrets-envfile");
        let secrets = load_or_create_lab_secrets(&doc, &dir, &BTreeMap::new()).expect("create");
        let path = dir.join("secrets.env");
        secrets.write_env_file(&path).expect("write");
        let parsed = pg_deploy_config::parse_env_file(&path).expect("parse");
        assert_eq!(
            parsed.get(PG_DB_PASSWORD),
            Some(&secrets.value(PG_DB_PASSWORD).to_owned())
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777,
                0o600
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn short_values_are_not_used_for_redaction() {
        let secrets = LabSecrets::from_map(BTreeMap::from([
            ("A".to_owned(), "abc".to_owned()),
            ("B".to_owned(), "abcdef".to_owned()),
        ]));
        assert_eq!(secrets.secret_values(), vec!["abcdef".to_owned()]);
        assert_eq!(secrets.len(), 2);
        assert!(!secrets.is_empty());
        assert_eq!(secrets.names(), vec!["A", "B"]);
    }
}
