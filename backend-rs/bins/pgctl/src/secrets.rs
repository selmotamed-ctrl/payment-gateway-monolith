//! Secrets store and rotation (`pgctl secrets`, D4-T04).
//!
//! Chapter 7 §8 requires the deploy secrets to live in an age-encrypted store that is decrypted
//! in memory by the deploy engine, never written to disk on the target host. This module owns
//! that store:
//!
//! - [`SecretStore`] is the legacy `NAME=value` staging file with mode 0600. It is still read and
//!   written so existing deployments keep working, and it is the plaintext source for
//!   [`AgeStore::encrypt_map_to`] / the destination of [`write_private_map`].
//! - [`AgeStore`] implements age v1 encryption to X25519 recipients (`age1…`) and decryption with
//!   X25519 identities (`AGE-SECRET-KEY-1…`). Output is ASCII-armored (the format the `age` CLI
//!   writes by default), so `age -d -i secrets.agekey secrets.age` can read it and vice versa.
//! - [`SecretsPaths`] resolves the environment contract (`AGE_FILE`, `AGE_IDENTITY_FILE`,
//!   `AGE_IDENTITY`, `AGE_RECIPIENTS`/`AGE_RECIPIENT`, `AGE_RECIPIENTS_FILE`,
//!   `AGE_PLAINTEXT_FILE`, `PGCTL_SECRETS_FILE`) and merges the encrypted store over the
//!   plaintext staging file.
//! - [`load_secret_map`] is the in-memory entry point for the provision/release paths; it never
//!   writes decrypted bytes to disk.
//!
//! Values are never printed unless the operator asks for them explicitly (`secrets get --reveal`)
//! and never appear in a log line. `list`/`status` print names and truncated SHA-256 fingerprints
//! only. Error messages name paths and key *names*, never values or identity material.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use age::secrecy::ExposeSecret;

use crate::util;

/// Length of a generated secret in bytes (base64url has no padding; 32 bytes = 43 chars).
pub const GENERATED_BYTES: usize = 32;

/// Default encrypted store path (`AGE_FILE`).
pub const DEFAULT_AGE_FILE: &str = "secrets.age";
/// Default age identity path (`AGE_IDENTITY_FILE`).
pub const DEFAULT_IDENTITY_FILE: &str = "secrets.agekey";

/// Largest accepted age file (the age identity file itself is capped separately).
const MAX_AGE_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// Largest accepted identity/plaintext/recipients file.
const MAX_TEXT_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Secret values by upper-case name (`DB_PASSWORD`).
pub type SecretMap = BTreeMap<String, String>;

/// A loaded plaintext store. `Debug` is redacted: it never prints values.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretStore {
    /// File path.
    pub path: PathBuf,
    /// Values by upper-case name (`DB_PASSWORD`).
    pub values: SecretMap,
}

impl SecretStore {
    /// Load and validate a store: regular file (not a symlink), mode 0600, `NAME=value` lines.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = read_private_text(path, "secret store", MAX_TEXT_FILE_BYTES)?;
        Ok(Self {
            path: path.to_path_buf(),
            values: parse_secret_map(&text),
        })
    }

    /// Create an empty store (or keep an existing one) with mode 0600.
    pub fn init(path: &Path, force: bool) -> Result<Self, String> {
        if path_exists_no_follow(path) && !force {
            return Self::load(path);
        }
        let store = Self {
            path: path.to_path_buf(),
            values: BTreeMap::new(),
        };
        store.save()?;
        Ok(store)
    }

    /// Persist atomically with mode 0600 (temp file in the same directory, fsync, rename).
    pub fn save(&self) -> Result<(), String> {
        write_private_map(&self.path, &self.values)
    }

    /// Names, sorted (the map already is).
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.values.keys().map(String::as_str).collect()
    }

    /// A short fingerprint that identifies a value without revealing it.
    #[must_use]
    #[allow(dead_code)] // Used by the legacy `rotate` API and tests; commands use `fingerprint_value`.
    pub fn fingerprint(&self, name: &str) -> Option<String> {
        self.values
            .get(&name.to_ascii_uppercase())
            .map(String::as_str)
            .map(fingerprint_value)
    }

    /// Insert or replace a value. Refuses an invalid name or an empty/multi-line value.
    #[allow(dead_code)] // Legacy programmatic API; `secrets set` uses `insert_secret`.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        insert_secret(&mut self.values, name, value)?;
        Ok(())
    }

    /// Rotate a value: generate a strong replacement and save. Returns the new fingerprint.
    #[allow(dead_code)] // Legacy plaintext API; `secrets rotate` rotates the merged map.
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
    #[allow(dead_code)] // Kept for callers that hold a `SecretStore`; commands use `weak_values`.
    pub fn weak(&self) -> Vec<(String, String)> {
        weak_values(&self.values)
    }
}

impl std::fmt::Debug for SecretStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SecretStore")
            .field("path", &self.path)
            .field("count", &self.values.len())
            .finish()
    }
}

/// Paths for one secrets store, resolved from the environment contract.
#[derive(Clone)]
pub struct SecretsPaths {
    /// Encrypted age store.
    pub age_file: PathBuf,
    /// Operator age identity (`AGE-SECRET-KEY-1…`).
    pub identity_file: PathBuf,
    /// Public recipients file written by `secrets init`.
    pub recipients_file: PathBuf,
    /// Plaintext `NAME=value` staging file.
    pub plaintext_file: PathBuf,
    /// Optional inline identity material (`AGE_IDENTITY`); never printed.
    inline_identity: Option<String>,
    /// Optional inline recipients (`AGE_RECIPIENTS`, `AGE_RECIPIENT`).
    inline_recipients: Vec<String>,
    /// Write encrypted even before the age file exists (explicit `AGE_FILE` or `--store *.age`).
    encrypt_on_write: bool,
}

impl SecretsPaths {
    /// Explicit paths (tests and callers that do not use the environment contract).
    #[must_use]
    #[allow(dead_code)] // Public construction for tests and future `--secrets` wiring.
    pub fn new(
        age_file: PathBuf,
        identity_file: PathBuf,
        recipients_file: PathBuf,
        plaintext_file: PathBuf,
    ) -> Self {
        Self {
            age_file,
            identity_file,
            recipients_file,
            plaintext_file,
            inline_identity: None,
            inline_recipients: Vec::new(),
            encrypt_on_write: false,
        }
    }

    /// Force encrypted writes even before the age file exists (`AGE_FILE` or `--store *.age`).
    #[must_use]
    pub fn with_encrypt_on_write(mut self, enabled: bool) -> Self {
        self.encrypt_on_write = enabled;
        self
    }

    /// Resolve the global contract: `AGE_FILE` (default `secrets.age`), `AGE_IDENTITY_FILE`
    /// (default `secrets.agekey` beside the encrypted file), `AGE_RECIPIENTS_FILE`
    /// (default `<AGE_FILE>.recipients`), `AGE_PLAINTEXT_FILE`/`PGCTL_SECRETS_FILE` and the
    /// plaintext file derived from `AGE_FILE` (default `secrets.env`).
    #[must_use]
    pub fn from_env() -> Self {
        let age_configured = env_path("AGE_FILE").is_some();
        let age_file = env_path("AGE_FILE").unwrap_or_else(|| PathBuf::from(DEFAULT_AGE_FILE));
        let plaintext_file = env_path("AGE_PLAINTEXT_FILE")
            .or_else(|| env_path("PGCTL_SECRETS_FILE"))
            .unwrap_or_else(|| plaintext_for_age(&age_file));
        Self::assemble(age_file, plaintext_file).with_encrypt_on_write(age_configured)
    }

    /// Resolve for an explicit `--store` path. A `.age` path is the encrypted store; anything
    /// else is the plaintext staging file whose sibling `.age` is used. `AGE_FILE` overrides the
    /// derived encrypted path only when `--store` names a plaintext file.
    #[must_use]
    pub fn for_store(store: &Path) -> Self {
        if is_age_path(store) {
            let plaintext = env_path("AGE_PLAINTEXT_FILE")
                .or_else(|| env_path("PGCTL_SECRETS_FILE"))
                .unwrap_or_else(|| plaintext_for_age(store));
            return Self::assemble(store.to_path_buf(), plaintext).with_encrypt_on_write(true);
        }
        let age_configured = env_path("AGE_FILE");
        let encrypt_on_write = age_configured.is_some();
        let age_file = age_configured.unwrap_or_else(|| age_for_plaintext(store));
        Self::assemble(age_file, store.to_path_buf()).with_encrypt_on_write(encrypt_on_write)
    }

    fn assemble(age_file: PathBuf, plaintext_file: PathBuf) -> Self {
        let identity_file = env_path("AGE_IDENTITY_FILE")
            .or_else(|| env_path("PGCTL_IDENTITY_FILE"))
            .unwrap_or_else(|| sibling(&age_file, DEFAULT_IDENTITY_FILE));
        let recipients_file = env_path("AGE_RECIPIENTS_FILE")
            .unwrap_or_else(|| append_suffix(&age_file, ".recipients"));
        Self {
            age_file,
            identity_file,
            recipients_file,
            plaintext_file,
            inline_identity: env_non_empty("AGE_IDENTITY"),
            inline_recipients: inline_recipients_from_env(),
            encrypt_on_write: false,
        }
    }

    /// The age store bound to these paths.
    #[must_use]
    pub fn age_store(&self) -> AgeStore {
        AgeStore::from_paths(self)
    }

    /// True when an encrypted store is present (a symlink counts, so decryption fails loudly
    /// instead of silently falling back to the plaintext file).
    #[must_use]
    pub fn encrypted(&self) -> bool {
        path_exists_no_follow(&self.age_file)
    }

    /// The store `save_map` will write: encrypted when it exists, otherwise the plaintext file.
    #[must_use]
    pub fn active_store(&self) -> &Path {
        if self.encrypted() {
            &self.age_file
        } else {
            &self.plaintext_file
        }
    }

    /// Load the merged map: plaintext staging first, then the decrypted age store (age wins on a
    /// duplicate name). Both files are optional; an absent pair yields an empty map.
    pub fn load_map(&self) -> Result<SecretMap, String> {
        let mut map = if path_exists_no_follow(&self.plaintext_file) {
            read_private_text(
                &self.plaintext_file,
                "plaintext secret store",
                MAX_TEXT_FILE_BYTES,
            )
            .map(|text| parse_secret_map(&text))?
        } else {
            SecretMap::new()
        };
        if self.encrypted() {
            let encrypted = self.age_store().decrypt_map()?;
            map.extend(encrypted);
        }
        Ok(map)
    }

    /// Write the map back to its active store. When an age store exists the whole map is
    /// re-encrypted (atomic replacement); an existing plaintext staging file is kept in sync.
    pub fn save_map(&self, map: &SecretMap) -> Result<(), String> {
        if self.encrypted() || self.encrypt_on_write {
            self.age_store().encrypt_map_to(&self.age_file, map)?;
            if path_exists_no_follow(&self.plaintext_file) {
                write_private_map(&self.plaintext_file, map)?;
            }
            return Ok(());
        }
        write_private_map(&self.plaintext_file, map)
    }
}

/// age v1 store: ASCII-armored ciphertext, X25519 recipients/identities.
///
/// The type deliberately does not implement `Debug`: it can carry inline identity material.
pub struct AgeStore {
    /// Encrypted file.
    pub age_file: PathBuf,
    /// Identity file (mode 0600).
    pub identity_file: PathBuf,
    /// Public recipients file written by `init_identity`.
    pub recipients_file: PathBuf,
    inline_identity: Option<String>,
    inline_recipients: Vec<String>,
}

/// Result of identity initialisation (public material only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityMaterial {
    /// Identity file path.
    pub identity_file: PathBuf,
    /// Recipients file path.
    pub recipients_file: PathBuf,
    /// The public recipient (`age1…`).
    pub recipient: String,
    /// True when a new identity was generated.
    pub created: bool,
}

/// Non-secret description of an encrypted store, used by `secrets status`/`verify`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct AgeSummary {
    /// Encrypted file path.
    pub age_file: String,
    /// Identity file path.
    pub identity_file: String,
    /// Recipients file path.
    pub recipients_file: String,
    /// Public recipients the store is encrypted to.
    pub recipients: Vec<String>,
    /// Public keys of the identities that can decrypt it.
    pub identities: Vec<String>,
    /// Number of keys in the decrypted store.
    pub key_count: usize,
    /// `sha256:<12 hex>` of the ciphertext (not of any value).
    pub ciphertext_fingerprint: String,
    /// Plaintext staging file when present.
    pub plaintext_file: Option<String>,
    /// Number of keys in the plaintext staging file.
    pub plaintext_key_count: usize,
    /// Names present with identical values in both stores.
    pub shared_keys: usize,
    /// Names present only in the encrypted store.
    pub age_only: Vec<String>,
    /// Names present only in the plaintext staging file.
    pub plaintext_only: Vec<String>,
    /// Names present in both with different values.
    pub drifted: Vec<String>,
    /// Weak values, by name and reason (never the value).
    pub weak: Vec<String>,
}

impl AgeStore {
    /// Build from explicit paths without reading the environment.
    #[must_use]
    pub fn new(age_file: PathBuf, identity_file: PathBuf, recipients_file: PathBuf) -> Self {
        Self {
            age_file,
            identity_file,
            recipients_file,
            inline_identity: None,
            inline_recipients: Vec::new(),
        }
    }

    /// Build from resolved [`SecretsPaths`] (includes inline environment material).
    #[must_use]
    pub fn from_paths(paths: &SecretsPaths) -> Self {
        let mut store = Self::new(
            paths.age_file.clone(),
            paths.identity_file.clone(),
            paths.recipients_file.clone(),
        );
        store.inline_identity = paths.inline_identity.clone();
        store.inline_recipients = paths.inline_recipients.clone();
        store
    }

    /// Generate an identity + recipient file when absent. An existing identity is reused; with
    /// `regenerate` it is only replaced when no encrypted store exists yet (replacing it would
    /// make the ciphertext unreadable). The recipients file is always rewritten to match.
    pub fn init_identity(&self, regenerate: bool) -> Result<IdentityMaterial, String> {
        if is_regular_file(&self.identity_file) && !regenerate {
            let identities = self.load_identities()?;
            let first = identities
                .first()
                .ok_or_else(|| "the identity file contains no identity".to_owned())?;
            let recipient = first.to_public().to_string();
            if !is_regular_file(&self.recipients_file) {
                self.write_recipients_file(&recipient)?;
            }
            return Ok(IdentityMaterial {
                identity_file: self.identity_file.clone(),
                recipients_file: self.recipients_file.clone(),
                recipient,
                created: false,
            });
        }
        if path_exists_no_follow(&self.age_file) {
            return Err(format!(
                "refusing to replace {} while {} exists; decrypt and re-encrypt first",
                self.identity_file.display(),
                self.age_file.display()
            ));
        }
        let identity = age::x25519::Identity::generate();
        let secret = identity.to_string();
        let recipient = identity.to_public().to_string();
        let text = format!(
            "# created: {}\n# public key: {recipient}\n{}\n",
            util::now_unix(),
            secret.expose_secret()
        );
        atomic_write_private(&self.identity_file, text.as_bytes())?;
        self.write_recipients_file(&recipient)?;
        Ok(IdentityMaterial {
            identity_file: self.identity_file.clone(),
            recipients_file: self.recipients_file.clone(),
            recipient,
            created: true,
        })
    }

    fn write_recipients_file(&self, recipient: &str) -> Result<(), String> {
        let text = format!(
            "# pgctl age recipients (public keys); one per line\n# created: {}\n{recipient}\n",
            util::now_unix()
        );
        atomic_write_private(&self.recipients_file, text.as_bytes())
    }

    /// Public recipients: `AGE_RECIPIENTS`/`AGE_RECIPIENT`, else the recipients file, else the
    /// public keys of the configured identities (encrypt-to-self).
    pub fn recipients(&self) -> Result<Vec<String>, String> {
        if !self.inline_recipients.is_empty() {
            let parsed = parse_recipients(&self.inline_recipients.join(","))?;
            return Ok(parsed.iter().map(ToString::to_string).collect());
        }
        if path_exists_no_follow(&self.recipients_file) {
            let text = read_public_text(
                &self.recipients_file,
                "age recipients file",
                MAX_TEXT_FILE_BYTES,
            )?;
            let recipients = parse_recipients(&text)?;
            if !recipients.is_empty() {
                return Ok(recipients.iter().map(ToString::to_string).collect());
            }
        }
        let identities = self.load_identities()?;
        if identities.is_empty() {
            return Err(
                "no age recipients: set AGE_RECIPIENTS, add a recipients file, or create an identity"
                    .to_owned(),
            );
        }
        Ok(identities
            .iter()
            .map(|identity| identity.to_public().to_string())
            .collect())
    }

    /// Public keys of the identities that can decrypt the store.
    pub fn identity_public_keys(&self) -> Result<Vec<String>, String> {
        Ok(self
            .load_identities()?
            .iter()
            .map(|identity| identity.to_public().to_string())
            .collect())
    }

    fn load_identities(&self) -> Result<Vec<age::x25519::Identity>, String> {
        let mut text = String::new();
        if path_exists_no_follow(&self.identity_file) {
            text.push_str(&read_private_text(
                &self.identity_file,
                "age identity file",
                MAX_TEXT_FILE_BYTES,
            )?);
            text.push('\n');
        }
        if let Some(inline) = &self.inline_identity {
            text.push_str(inline);
            text.push('\n');
        }
        if text.trim().is_empty() {
            return Err(format!(
                "no age identity at {} (set AGE_IDENTITY_FILE or run `pgctl secrets init`)",
                self.identity_file.display()
            ));
        }
        parse_identities(&text)
    }

    /// Encrypt the map to every configured recipient. Output is ASCII-armored age v1.
    pub fn encrypt_map(&self, map: &SecretMap) -> Result<Vec<u8>, String> {
        let recipients = self.recipients()?;
        let parsed: Vec<age::x25519::Recipient> = parse_recipients(&recipients.join(","))?;
        if parsed.is_empty() {
            return Err("no age recipients to encrypt to".to_owned());
        }
        let encryptor = age::Encryptor::with_recipients(
            parsed
                .iter()
                .map(|recipient| recipient as &dyn age::Recipient),
        )
        .map_err(encrypt_error)?;
        let plaintext = encode_secret_map(map);
        let mut ciphertext = Vec::with_capacity(plaintext.len() + 512);
        let armored =
            age::armor::ArmoredWriter::wrap_output(&mut ciphertext, age::armor::Format::AsciiArmor)
                .map_err(|error| format!("age armor: {error}"))?;
        let mut writer = encryptor
            .wrap_output(armored)
            .map_err(|error| format!("age encryption: {error}"))?;
        writer
            .write_all(plaintext.as_bytes())
            .map_err(|error| format!("age encryption: {error}"))?;
        writer
            .finish()
            .map_err(|error| format!("age encryption: {error}"))?
            .finish()
            .map_err(|error| format!("age armor: {error}"))?;
        Ok(ciphertext)
    }

    /// Encrypt and atomically replace `path` (mode 0600, parent directory fsynced).
    pub fn encrypt_map_to(&self, path: &Path, map: &SecretMap) -> Result<(), String> {
        let ciphertext = self.encrypt_map(map)?;
        atomic_write_private(path, &ciphertext)
    }

    /// Decrypt and parse the store in memory. The plaintext never touches the filesystem.
    pub fn decrypt_map(&self) -> Result<SecretMap, String> {
        if !path_exists_no_follow(&self.age_file) {
            return Err(format!(
                "{}: no encrypted age store",
                self.age_file.display()
            ));
        }
        let ciphertext = read_private_bytes(&self.age_file, "age store", MAX_AGE_FILE_BYTES)?;
        self.decrypt_bytes(&ciphertext)
    }

    /// Decrypt an in-memory age file (armored or binary).
    pub fn decrypt_bytes(&self, ciphertext: &[u8]) -> Result<SecretMap, String> {
        let identities = self.load_identities()?;
        if identities.is_empty() {
            return Err("no age identities".to_owned());
        }
        let decryptor = age::Decryptor::new_buffered(age::armor::ArmoredReader::new(ciphertext))
            .map_err(decrypt_error)?;
        let reader = decryptor
            .decrypt(
                identities
                    .iter()
                    .map(|identity| identity as &dyn age::Identity),
            )
            .map_err(decrypt_error)?;
        let mut plaintext = Vec::new();
        reader
            .take(MAX_TEXT_FILE_BYTES + 1)
            .read_to_end(&mut plaintext)
            .map_err(|error| format!("{}: {error}", self.age_file.display()))?;
        if plaintext.len() as u64 > MAX_TEXT_FILE_BYTES {
            return Err(format!(
                "{}: decrypted store is larger than {} bytes",
                self.age_file.display(),
                MAX_TEXT_FILE_BYTES
            ));
        }
        let text = String::from_utf8(plaintext)
            .map_err(|_| "the decrypted age store is not valid UTF-8".to_owned())?;
        Ok(parse_secret_map(&text))
    }

    /// Describe the encrypted store and compare it with the plaintext staging file. Contains no
    /// secret values.
    pub fn summary(&self, plaintext: Option<&Path>) -> Result<AgeSummary, String> {
        let ciphertext = read_private_bytes(&self.age_file, "age store", MAX_AGE_FILE_BYTES)?;
        let decrypted = self.decrypt_bytes(&ciphertext)?;
        let recipients = self.recipients()?;
        let identities = self.identity_public_keys()?;
        let mut plaintext_map = SecretMap::new();
        let plaintext_file = match plaintext {
            Some(path) if path_exists_no_follow(path) => {
                plaintext_map =
                    read_private_text(path, "plaintext secret store", MAX_TEXT_FILE_BYTES)
                        .map(|text| parse_secret_map(&text))?;
                Some(path.display().to_string())
            }
            _ => None,
        };
        let mut shared_keys = 0usize;
        let mut age_only = Vec::new();
        let mut drifted = Vec::new();
        for (name, value) in &decrypted {
            match plaintext_map.get(name) {
                None => age_only.push(name.clone()),
                Some(plain) if plain == value => shared_keys += 1,
                Some(_) => drifted.push(name.clone()),
            }
        }
        let plaintext_only = plaintext_map
            .keys()
            .filter(|name| !decrypted.contains_key(*name))
            .cloned()
            .collect();
        let weak = weak_values(&decrypted)
            .into_iter()
            .map(|(name, reason)| format!("{name}: {reason}"))
            .collect();
        Ok(AgeSummary {
            age_file: self.age_file.display().to_string(),
            identity_file: self.identity_file.display().to_string(),
            recipients_file: self.recipients_file.display().to_string(),
            recipients,
            identities,
            key_count: decrypted.len(),
            ciphertext_fingerprint: format!("sha256:{}", &util::sha256_bytes(&ciphertext)[..12]),
            plaintext_file,
            plaintext_key_count: plaintext_map.len(),
            shared_keys,
            age_only,
            plaintext_only,
            drifted,
            weak,
        })
    }
}

/// The in-memory entry point for callers that need the secret map but must not write plaintext to
/// disk (provision apply, release/ship). Resolves [`SecretsPaths::from_env`] and merges age over
/// the plaintext staging file.
#[allow(dead_code)]
pub fn load_secret_map() -> Result<SecretMap, String> {
    SecretsPaths::from_env().load_map()
}

/// Like [`load_secret_map`] but with explicit paths (tests and `--secrets` callers).
pub fn load_secret_map_from(paths: &SecretsPaths) -> Result<SecretMap, String> {
    paths.load_map()
}

/// Load a store named by a `--secrets`/`[secrets].age_file` path: `.age` is decrypted in memory,
/// anything else is treated as the plaintext staging file next to its sibling `.age`.
pub fn load_secret_map_at(store: &Path) -> Result<SecretMap, String> {
    load_secret_map_from(&SecretsPaths::for_store(store))
}

/// Validate and normalise a secret name (`[A-Z0-9_]`, upper-case).
pub fn normalise_secret_name(name: &str) -> Result<String, String> {
    let name = name.trim().to_ascii_uppercase();
    if name.is_empty()
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return Err(format!("'{name}' is not a valid secret name ([A-Z0-9_])"));
    }
    Ok(name)
}

/// Reject empty or multi-line values (a value must be one line).
pub fn validate_secret_value(value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err("a secret value must not be empty".to_owned());
    }
    if value.chars().any(|ch| ch == '\n' || ch == '\r') {
        return Err("a secret value must be one line".to_owned());
    }
    Ok(())
}

/// Insert into a map, returning the normalised name.
pub fn insert_secret(map: &mut SecretMap, name: &str, value: &str) -> Result<String, String> {
    let name = normalise_secret_name(name)?;
    validate_secret_value(value)?;
    map.insert(name.clone(), value.to_owned());
    Ok(name)
}

/// A short fingerprint that identifies a value without revealing it.
#[must_use]
pub fn fingerprint_value(value: &str) -> String {
    let digest = util::sha256_bytes(value.as_bytes());
    format!("sha256:{} ({} chars)", &digest[..12], value.chars().count())
}

/// Weak values, by name and reason; never the value.
#[must_use]
pub fn weak_values(map: &SecretMap) -> Vec<(String, String)> {
    let mut weak = Vec::new();
    for (name, value) in map {
        if let Some(reason) = pg_deploy_config::weak_secret_reason(value) {
            weak.push((name.clone(), reason));
        }
    }
    weak
}

/// Parse `NAME=value` text (same rules as `deploy.env`), normalising names.
#[must_use]
pub fn parse_secret_map(text: &str) -> SecretMap {
    let mut values = SecretMap::new();
    for (name, value) in pg_deploy_config::parse_env_source(text) {
        let name = name.trim().to_ascii_uppercase();
        if name.is_empty() || value.trim().is_empty() {
            continue;
        }
        values.insert(name, value);
    }
    values
}

/// Serialise a map as `NAME=value` lines (mode 0600 when written with [`write_private_map`]).
#[must_use]
pub fn encode_secret_map(map: &SecretMap) -> String {
    let mut text = String::from(
        "# pgctl secrets: NAME=value, mode 0600. Encrypt with `pgctl secrets encrypt`.\n",
    );
    for (name, value) in map {
        text.push_str(name);
        text.push('=');
        text.push_str(value);
        text.push('\n');
    }
    text
}

/// Atomically write a plaintext map with mode 0600.
pub fn write_private_map(path: &Path, map: &SecretMap) -> Result<(), String> {
    atomic_write_private(path, encode_secret_map(map).as_bytes())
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

fn parse_identities(text: &str) -> Result<Vec<age::x25519::Identity>, String> {
    let mut identities = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let identity: age::x25519::Identity = line.parse().map_err(|_| {
            format!(
                "identity line {} is not an AGE-SECRET-KEY-1 age identity",
                index + 1
            )
        })?;
        identities.push(identity);
    }
    Ok(identities)
}

fn parse_recipients(text: &str) -> Result<Vec<age::x25519::Recipient>, String> {
    let mut recipients = Vec::new();
    let mut index = 0usize;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default();
        for token in line.split(|ch: char| ch.is_whitespace() || ch == ',') {
            let token = token.trim();
            if token.is_empty() {
                continue;
            }
            index += 1;
            if !token.starts_with("age1") {
                return Err(format!("recipient #{index} is not an age1 recipient"));
            }
            let recipient: age::x25519::Recipient = token
                .parse()
                .map_err(|_| format!("recipient #{index} is not a valid age1 recipient"))?;
            recipients.push(recipient);
        }
    }
    Ok(recipients)
}

fn encrypt_error(error: age::EncryptError) -> String {
    match error {
        age::EncryptError::MissingRecipients => "no age recipients".to_owned(),
        age::EncryptError::MixedRecipientAndPassphrase => {
            "cannot mix age recipients and passphrases".to_owned()
        }
        age::EncryptError::IncompatibleRecipients { .. } => {
            "the age recipients are incompatible with each other".to_owned()
        }
        age::EncryptError::InvalidRecipientLabels(_) => {
            "an age recipient has invalid labels".to_owned()
        }
        _ => "age encryption failed".to_owned(),
    }
}

fn decrypt_error(error: age::DecryptError) -> String {
    match error {
        age::DecryptError::NoMatchingKeys => {
            "no configured age identity can decrypt this store".to_owned()
        }
        age::DecryptError::InvalidHeader | age::DecryptError::UnknownFormat => {
            "the file is not a valid age v1 encrypted store".to_owned()
        }
        age::DecryptError::InvalidMac | age::DecryptError::DecryptionFailed => {
            "age decryption failed (wrong identity or corrupted ciphertext)".to_owned()
        }
        _ => "age decryption failed".to_owned(),
    }
}

fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn env_path(name: &str) -> Option<PathBuf> {
    env_non_empty(name).map(PathBuf::from)
}

fn inline_recipients_from_env() -> Vec<String> {
    let mut value = String::new();
    for name in ["AGE_RECIPIENTS", "AGE_RECIPIENT"] {
        if let Some(raw) = env_non_empty(name) {
            value.push_str(&raw);
            value.push(',');
        }
    }
    value
        .split(|ch: char| ch.is_whitespace() || ch == ',')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn is_age_path(path: &Path) -> bool {
    path.extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("age"))
}

/// True when a `--store` path names the encrypted store (`.age`).
#[must_use]
pub fn looks_like_age_file(path: &Path) -> bool {
    is_age_path(path)
}

fn sibling(path: &Path, name: &str) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
        _ => PathBuf::from(name),
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_os_string();
    value.push(suffix);
    PathBuf::from(value)
}

fn age_for_plaintext(path: &Path) -> PathBuf {
    if path
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("env"))
    {
        return path.with_extension("age");
    }
    append_suffix(path, ".age")
}

fn plaintext_for_age(path: &Path) -> PathBuf {
    if is_age_path(path) {
        return path.with_extension("env");
    }
    append_suffix(path, ".env")
}

fn path_exists_no_follow(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

fn is_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
}

/// Open a regular file without following a symlink.
fn open_no_follow(path: &Path, what: &str) -> Result<std::fs::File, String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::libc::O_NOFOLLOW);
    }
    let file = options.open(path).map_err(|error| {
        if error.raw_os_error() == Some(nix::libc::ELOOP) {
            format!("{}: refusing to follow a symlink", path.display())
        } else {
            format!("{}: {error}", path.display())
        }
    })?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!("{} is not a regular file ({what})", path.display()));
    }
    Ok(file)
}

/// Open without following a symlink and require a regular file with no group/other access.
fn read_private_bytes(path: &Path, what: &str, max: u64) -> Result<Vec<u8>, String> {
    let file = open_no_follow(path, what)?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(format!(
                "{} must be mode 0600 (not readable by group/others) ({what})",
                path.display()
            ));
        }
    }
    if metadata.len() > max {
        return Err(format!(
            "{} is larger than the {max}-byte limit ({what})",
            path.display()
        ));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(metadata.len()).unwrap_or(0));
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if bytes.len() as u64 > max {
        return Err(format!(
            "{} is larger than the {max}-byte limit ({what})",
            path.display()
        ));
    }
    Ok(bytes)
}

fn read_private_text(path: &Path, what: &str, max: u64) -> Result<String, String> {
    let bytes = read_private_bytes(path, what, max)?;
    String::from_utf8(bytes).map_err(|_| format!("{} is not valid UTF-8 ({what})", path.display()))
}

/// Recipients are public; only reject symlinks and oversized files, not file modes.
fn read_public_text(path: &Path, what: &str, max: u64) -> Result<String, String> {
    let file = open_no_follow(path, what)?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if metadata.len() > max {
        return Err(format!(
            "{} is larger than the {max}-byte limit ({what})",
            path.display()
        ));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(metadata.len()).unwrap_or(0));
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    if bytes.len() as u64 > max {
        return Err(format!(
            "{} is larger than the {max}-byte limit ({what})",
            path.display()
        ));
    }
    String::from_utf8(bytes).map_err(|_| format!("{} is not valid UTF-8 ({what})", path.display()))
}

/// Atomic private write: mode 0600 from creation, fsync the file, rename, fsync the directory.
fn atomic_write_private(path: &Path, data: &[u8]) -> Result<(), String> {
    if path.file_name().is_none() {
        return Err(format!("{}: not a file path", path.display()));
    }
    let is_symlink =
        std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink());
    if is_symlink {
        return Err(format!("{}: refusing to replace a symlink", path.display()));
    }
    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let parent_is_symlink =
        std::fs::symlink_metadata(parent).is_ok_and(|metadata| metadata.file_type().is_symlink());
    if parent_is_symlink {
        return Err(format!(
            "{}: refusing a symlinked parent directory",
            path.display()
        ));
    }
    std::fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let suffix = generate().unwrap_or_else(|_| format!("{}", std::process::id()));
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "secrets".to_owned());
    let temp = parent.join(format!(".{name}.pgctl-tmp-{}-{suffix}", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp)?;
        file.write_all(data)?;
        file.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&temp, path)?;
        #[cfg(unix)]
        {
            std::fs::File::open(parent)?.sync_all()?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result.map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_in(dir: &Path) -> SecretStore {
        let path = dir.join("secrets.env");
        SecretStore::init(&path, false).expect("init")
    }

    fn age_store(dir: &Path) -> AgeStore {
        AgeStore::new(
            dir.join("secrets.age"),
            dir.join("secrets.agekey"),
            dir.join("secrets.age.recipients"),
        )
    }

    fn private_mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777
    }

    fn sample_map() -> SecretMap {
        let mut map = SecretMap::new();
        map.insert("DB_PASSWORD".to_owned(), "Kf9#mQ2vLx7$Rw4nZt8B".to_owned());
        map.insert("SMTP_PASSWORD".to_owned(), "another-value-9dK2".to_owned());
        map
    }

    #[test]
    fn init_creates_a_private_file_and_round_trips() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = store_in(dir.path());
        #[cfg(unix)]
        assert_eq!(private_mode(&store.path), 0o600);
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

    #[test]
    fn age_round_trip_is_armored_and_private() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = age_store(dir.path());
        let material = store.init_identity(false).expect("identity");
        assert!(material.created);
        assert!(material.recipient.starts_with("age1"));
        assert_eq!(private_mode(&store.identity_file), 0o600);
        assert_eq!(private_mode(&store.recipients_file), 0o600);

        let map = sample_map();
        store
            .encrypt_map_to(&store.age_file, &map)
            .expect("encrypt");
        assert_eq!(private_mode(&store.age_file), 0o600);
        let ciphertext = std::fs::read_to_string(&store.age_file).expect("read");
        assert!(ciphertext.starts_with("-----BEGIN AGE ENCRYPTED FILE-----"));
        assert!(!ciphertext.contains("Kf9#mQ2vLx7"));

        let decrypted = store.decrypt_map().expect("decrypt");
        assert_eq!(decrypted, map);
    }

    #[test]
    fn the_wrong_identity_cannot_decrypt() {
        let dir = tempfile::tempdir().expect("tempdir");
        let other = AgeStore::new(
            dir.path().join("secrets.age"),
            dir.path().join("other.agekey"),
            dir.path().join("other.recipients"),
        );
        // Create the second identity first: `init_identity` refuses to replace an existing age file.
        other.init_identity(false).expect("other identity");
        let store = age_store(dir.path());
        store.init_identity(false).expect("identity");
        store
            .encrypt_map_to(&store.age_file, &sample_map())
            .expect("encrypt");

        let error = other.decrypt_map().expect_err("wrong identity");
        assert!(error.contains("identity"), "{error}");
    }

    #[test]
    fn atomic_replacement_leaves_no_temp_file_and_keeps_0600() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = age_store(dir.path());
        store.init_identity(false).expect("identity");
        let mut map = sample_map();
        store
            .encrypt_map_to(&store.age_file, &map)
            .expect("encrypt");
        let first = std::fs::read(&store.age_file).expect("read");
        map.insert("NEW_VALUE".to_owned(), "rotated-7Yq2".to_owned());
        store
            .encrypt_map_to(&store.age_file, &map)
            .expect("re-encrypt");
        let second = std::fs::read(&store.age_file).expect("read");
        assert_ne!(first, second);
        assert_eq!(private_mode(&store.age_file), 0o600);
        let leftovers: Vec<String> = std::fs::read_dir(dir.path())
            .expect("list")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("pgctl-tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        assert_eq!(
            store
                .decrypt_map()
                .expect("decrypt")
                .get("NEW_VALUE")
                .map(String::as_str),
            Some("rotated-7Yq2")
        );
    }

    #[test]
    fn summary_never_contains_values() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = age_store(dir.path());
        store.init_identity(false).expect("identity");
        let map = sample_map();
        store
            .encrypt_map_to(&store.age_file, &map)
            .expect("encrypt");
        write_private_map(&dir.path().join("secrets.env"), &map).expect("plaintext");
        let summary = store
            .summary(Some(&dir.path().join("secrets.env")))
            .expect("summary");
        assert_eq!(summary.key_count, 2);
        assert_eq!(summary.shared_keys, 2);
        assert!(summary.drifted.is_empty());
        let json = serde_json::to_string(&summary).expect("json");
        assert!(!json.contains("Kf9#mQ2vLx7"));
        assert!(!json.contains("another-value-9dK2"));
        assert!(json.contains("key_count"));
        assert!(json.contains("age1"));
    }

    #[test]
    fn paths_merge_the_encrypted_store_over_the_plaintext_staging_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let paths = SecretsPaths::new(
            dir.path().join("secrets.age"),
            dir.path().join("secrets.agekey"),
            dir.path().join("secrets.age.recipients"),
            dir.path().join("secrets.env"),
        );
        let store = paths.age_store();
        store.init_identity(false).expect("identity");
        let mut encrypted = SecretMap::new();
        encrypted.insert("DB_PASSWORD".to_owned(), "encrypted-value".to_owned());
        encrypted.insert("ONLY_AGE".to_owned(), "age-only".to_owned());
        store
            .encrypt_map_to(&paths.age_file, &encrypted)
            .expect("encrypt");
        let mut plaintext = SecretMap::new();
        plaintext.insert("DB_PASSWORD".to_owned(), "stale-value".to_owned());
        plaintext.insert("ONLY_PLAIN".to_owned(), "plain-only".to_owned());
        write_private_map(&paths.plaintext_file, &plaintext).expect("plaintext");

        let merged = paths.load_map().expect("merge");
        assert_eq!(
            merged.get("DB_PASSWORD").map(String::as_str),
            Some("encrypted-value")
        );
        assert_eq!(
            merged.get("ONLY_PLAIN").map(String::as_str),
            Some("plain-only")
        );
        assert_eq!(merged.get("ONLY_AGE").map(String::as_str), Some("age-only"));
    }

    #[test]
    fn a_configured_age_store_encrypts_on_write() {
        let dir = tempfile::tempdir().expect("tempdir");
        let paths = SecretsPaths::new(
            dir.path().join("secrets.age"),
            dir.path().join("secrets.agekey"),
            dir.path().join("secrets.age.recipients"),
            dir.path().join("secrets.env"),
        )
        .with_encrypt_on_write(true);
        paths.age_store().init_identity(false).expect("identity");
        let map = sample_map();
        paths.save_map(&map).expect("save");
        assert!(paths.age_file.is_file());
        assert!(!paths.plaintext_file.exists());
        assert_eq!(private_mode(&paths.age_file), 0o600);
        assert_eq!(paths.load_map().expect("load"), map);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_refused() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().expect("tempdir");
        let store = age_store(dir.path());
        store.init_identity(false).expect("identity");
        let target = dir.path().join("target.age");
        std::fs::write(&target, b"not an age file").expect("target");
        symlink(&target, &store.age_file).expect("symlink");
        let error = store
            .encrypt_map_to(&store.age_file, &sample_map())
            .expect_err("refused");
        assert!(error.contains("symlink"), "{error}");
        let error = store.decrypt_map().expect_err("refused");
        assert!(error.contains("symlink"), "{error}");
    }
}
