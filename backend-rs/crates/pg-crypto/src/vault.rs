//! Column-encryption vault.
//!
//! Port of `core-back/engine/crypto/Vault.ts`. Stored form: `keyId:b64(iv12):b64(tag16):b64(ct)`.
//! AES-256-GCM with AAD = keyId. Key resolution order is identical to the TS implementation.
//!
//! Vault v2 (E-SEC-03) dual-read: [`Vault::decrypt_secret`] also opens `v2:<keyId>:<ver>:..`
//! payloads (through [`crate::vault_v2::VaultV2`]) so a reader never depends on which format a
//! row was written in. Writes stay v1 unless the resolver reports v2 writes as enabled
//! (`VAULT_V2_WRITE_ENABLED=true` for [`EnvironmentKeyResolver::from_process_env`]). The v2 key
//! of `(keyId, version)` is HKDF-derived from the v1 key of `keyId` (see
//! [`VaultKeyResolver::resolve_v2_key`]), so every deployment that can read v1 can read v2.
//!
//! Callers without a row binding use [`UNBOUND_AAD`]; callers that know the table/column/row use
//! [`Vault::encrypt_secret_bound`] / [`Vault::decrypt_secret_bound`].

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use rand::RngCore;

use crate::digest::{
    decode_base64_strict, hkdf_sha256, hmac_sha256, sha256, timing_safe_string_equal,
};

pub const VAULT_KEY_ID_REGEX: &str = r"^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$";
const VAULT_INFO: &[u8] = b"payment-gateway:vault:aes-256-gcm:v1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VaultError {
    InvalidKeyId,
    InvalidPayload(&'static str),
    InvalidKmsKeys(&'static str),
    InvalidMasterKey(&'static str),
    KeyNotFound(String),
    AuthenticationFailed,
    InvalidPlaintext,
    CryptoLength,
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKeyId => f.write_str("Vault key ID is invalid"),
            Self::InvalidPayload(message) => write!(f, "{message}"),
            Self::InvalidKmsKeys(message) => write!(f, "{message}"),
            Self::InvalidMasterKey(message) => write!(f, "{message}"),
            Self::KeyNotFound(key) => write!(f, "No vault key is available for key ID '{key}'"),
            Self::AuthenticationFailed => f.write_str("Vault payload authentication failed"),
            Self::InvalidPlaintext => f.write_str("Vault plaintext must be a string"),
            Self::CryptoLength => f.write_str("Vault nonce has an invalid length"),
        }
    }
}

impl std::error::Error for VaultError {}

/// `assertValidVaultKeyId`; implemented without a regex dependency.
pub fn assert_valid_key_id(key_id: &str) -> Result<(), VaultError> {
    if key_id.is_empty() || key_id.len() > 64 {
        return Err(VaultError::InvalidKeyId);
    }
    let mut bytes = key_id.bytes();
    let first = bytes.next().ok_or(VaultError::InvalidKeyId)?;
    if !first.is_ascii_alphanumeric() {
        return Err(VaultError::InvalidKeyId);
    }
    if !bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-') {
        return Err(VaultError::InvalidKeyId);
    }
    Ok(())
}

/// A 32-byte AES key.
pub type VaultKey = [u8; 32];

/// Resolve a vault key by id. The environment resolver below is the default; KMS/HSM resolvers
/// plug in through this trait.
pub trait VaultKeyResolver: Send + Sync {
    fn resolve_key(&self, key_id: &str) -> Result<VaultKey, VaultError>;

    /// True when new ciphertext must be written in the Vault v2 format (E-SEC-03). Defaults to
    /// `false` so existing resolvers keep writing v1.
    fn v2_write_enabled(&self) -> bool {
        false
    }

    /// The active Vault v2 key version for `key_id` (defaults to `1`).
    fn v2_active_version(&self, _key_id: &str) -> u32 {
        1
    }

    /// The Vault v2 key of `(key_id, version)`: HKDF-SHA256 over the v1 key of `key_id` with the
    /// version in the info string (`VersionedVaultKeyRing::register_from_master`). Every version
    /// is derivable, so old versions stay readable after the active version moves on.
    fn resolve_v2_key(&self, key_id: &str, version: u32) -> Result<VaultKey, VaultError> {
        let master = zeroize::Zeroizing::new(self.resolve_key(key_id)?);
        let mut ring = crate::vault_v2::VersionedVaultKeyRing::default();
        ring.register_from_master(key_id, version, master.as_slice(), true)?;
        ring.key_for(key_id, version)
            .copied()
            .ok_or_else(|| VaultError::KeyNotFound(key_id.to_owned()))
    }

    /// True when callers must bind ciphertext to its table/column/row before writing
    /// (`VAULT_V2_BOUND_AAD_ENABLED`). Defaults to `false` so readers that do not yet supply row
    /// context keep working. Enable only together with every reader's row-bound decrypt.
    fn bound_aad_enabled(&self) -> bool {
        false
    }
}

/// The AAD binding used when the caller has no table/column/row context.
pub const UNBOUND_AAD: crate::vault_v2::VaultAadContext<'static> =
    crate::vault_v2::VaultAadContext {
        table: "_vault",
        column: "_secret",
        row_id: "_",
    };

/// Environment switch that turns Vault v2 writes on.
pub const VAULT_V2_WRITE_ENABLED_ENV: &str = "VAULT_V2_WRITE_ENABLED";
/// Optional JSON object `{"keyId": activeVersion}` selecting the active Vault v2 versions.
pub const VAULT_V2_ACTIVE_VERSIONS_ENV: &str = "VAULT_V2_ACTIVE_VERSIONS";
/// Opt-in: bind every v2 write to `table|column|row` AAD. Requires every reader of those columns to
/// decrypt with the same binding; defaults to `false`.
pub const VAULT_V2_BOUND_AAD_ENABLED_ENV: &str = "VAULT_V2_BOUND_AAD_ENABLED";

/// Resolved Vault v2 configuration, exposed so the core configuration and the deploy docs read the
/// same keys the resolver does (E-SEC-03).
///
/// `VAULT_V2_WRITE_ENABLED` defaults to false (v1 writes) and `VAULT_V2_ACTIVE_VERSIONS` defaults to
/// version 1 for every key. A malformed active-version document is reported by
/// [`VaultV2Settings::invalid_active_versions`] instead of silently changing the key version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultV2Settings {
    pub write_enabled: bool,
    pub active_versions: BTreeMap<String, u32>,
    pub bound_aad_enabled: bool,
    invalid_active_versions: bool,
}

impl VaultV2Settings {
    /// Read the process environment (these values are configuration, not secrets).
    #[must_use]
    pub fn from_process_env() -> Self {
        let mut map = BTreeMap::new();
        for key in [
            VAULT_V2_WRITE_ENABLED_ENV,
            VAULT_V2_ACTIVE_VERSIONS_ENV,
            VAULT_V2_BOUND_AAD_ENABLED_ENV,
        ] {
            if let Ok(value) = std::env::var(key) {
                map.insert(key.to_owned(), value);
            }
        }
        Self::from_map(&map)
    }

    /// Build from an explicit map (tests and embedders).
    #[must_use]
    pub fn from_map(values: &BTreeMap<String, String>) -> Self {
        let write_enabled = values.get(VAULT_V2_WRITE_ENABLED_ENV).is_some_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            )
        });
        let bound_aad_enabled = values
            .get(VAULT_V2_BOUND_AAD_ENABLED_ENV)
            .is_some_and(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "true" | "1" | "yes" | "on"
                )
            });
        let mut active_versions = BTreeMap::new();
        let mut invalid_active_versions = false;
        if let Some(raw) = values.get(VAULT_V2_ACTIVE_VERSIONS_ENV) {
            match serde_json::from_str::<serde_json::Value>(raw) {
                Ok(serde_json::Value::Object(entries)) => {
                    for (key_id, version) in entries {
                        match version.as_u64().and_then(|value| u32::try_from(value).ok()) {
                            Some(version)
                                if version >= 1 && assert_valid_key_id(&key_id).is_ok() =>
                            {
                                active_versions.insert(key_id, version);
                            }
                            _ => invalid_active_versions = true,
                        }
                    }
                }
                _ => invalid_active_versions = true,
            }
        }
        Self {
            write_enabled,
            active_versions,
            bound_aad_enabled,
            invalid_active_versions,
        }
    }

    /// True when `VAULT_V2_ACTIVE_VERSIONS` was present but not a `{"keyId": version>=1}` object.
    #[must_use]
    pub fn invalid_active_versions(&self) -> bool {
        self.invalid_active_versions
    }

    /// Active version for `key_id` (matching [`VaultKeyResolver::v2_active_version`]).
    #[must_use]
    pub fn active_version(&self, key_id: &str) -> u32 {
        self.active_versions.get(key_id).copied().unwrap_or(1)
    }
}

/// Environment-backed resolver (`KMS_KEYS_JSON`, `KMS_MASTER_KEY`).
#[derive(Default)]
pub struct EnvironmentKeyResolver {
    source: BTreeMap<String, String>,
    material: OnceLock<Result<KeyMaterial, VaultError>>,
    v2_write_enabled: bool,
    v2_active_versions: HashMap<String, u32>,
    bound_aad_enabled: bool,
    derived_v1_cache: RwLock<HashMap<String, VaultKey>>,
    derived_v2_cache: RwLock<HashMap<(String, u32), VaultKey>>,
}

impl fmt::Debug for EnvironmentKeyResolver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never print `source` or the decoded key bytes: both are key material.
        f.debug_struct("EnvironmentKeyResolver")
            .field("keys", &self.source.len())
            .field("material_loaded", &self.material.get().is_some())
            .finish()
    }
}

#[derive(Debug, Default)]
struct KeyMaterial {
    direct_keys: BTreeMap<String, VaultKey>,
    master_key: Option<VaultKey>,
}

impl Clone for EnvironmentKeyResolver {
    fn clone(&self) -> Self {
        // The material cache is derived from the source, so a fresh resolver is equivalent.
        Self::from_map(self.source.clone())
    }
}

impl EnvironmentKeyResolver {
    /// Build from an explicit map (tests, embedders). Mirrors reading `process.env`.
    #[must_use]
    pub fn from_map(env: BTreeMap<String, String>) -> Self {
        let v2_write_enabled = env
            .get(VAULT_V2_WRITE_ENABLED_ENV)
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"));
        let bound_aad_enabled = env
            .get(VAULT_V2_BOUND_AAD_ENABLED_ENV)
            .is_some_and(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "true" | "1" | "yes" | "on"
                )
            });
        let mut v2_active_versions = HashMap::new();
        if let Some(serde_json::Value::Object(entries)) = env
            .get(VAULT_V2_ACTIVE_VERSIONS_ENV)
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
        {
            for (key_id, value) in entries {
                if let Some(version) = value
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .filter(|v| *v >= 1)
                {
                    v2_active_versions.insert(key_id, version);
                }
            }
        }
        Self {
            source: env,
            material: OnceLock::new(),
            v2_write_enabled,
            v2_active_versions,
            bound_aad_enabled,
            derived_v1_cache: RwLock::new(HashMap::new()),
            derived_v2_cache: RwLock::new(HashMap::new()),
        }
    }

    /// Build from the process environment.
    ///
    /// The key material (`KMS_KEYS_JSON`, `KMS_MASTER_KEY`) may also arrive as systemd
    /// credentials (`LoadCredential=KMS_KEYS_JSON:...`): a non-empty
    /// `$CREDENTIALS_DIRECTORY/<KEY>` file wins over the environment, exactly like
    /// `pg_config::CredentialsDirectory`.
    #[must_use]
    pub fn from_process_env() -> Self {
        let mut map = BTreeMap::new();
        for key in [
            "KMS_KEYS_JSON",
            "KMS_MASTER_KEY",
            VAULT_V2_WRITE_ENABLED_ENV,
            VAULT_V2_ACTIVE_VERSIONS_ENV,
            VAULT_V2_BOUND_AAD_ENABLED_ENV,
        ] {
            let credential = matches!(key, "KMS_KEYS_JSON" | "KMS_MASTER_KEY")
                .then(|| read_systemd_credential(key))
                .flatten();
            if let Some(value) = credential.or_else(|| std::env::var(key).ok()) {
                map.insert(key.to_owned(), value);
            }
        }
        Self::from_map(map)
    }

    fn material(&self) -> Result<&KeyMaterial, VaultError> {
        self.material
            .get_or_init(|| load_material(&self.source))
            .as_ref()
            .map_err(Clone::clone)
    }
}

impl VaultKeyResolver for EnvironmentKeyResolver {
    fn resolve_key(&self, key_id: &str) -> Result<VaultKey, VaultError> {
        assert_valid_key_id(key_id)?;
        let material = self.material()?;
        if let Some(key) = material.direct_keys.get(key_id) {
            return Ok(*key);
        }
        if let Some(master) = material.master_key {
            if let Some(cached) = self
                .derived_v1_cache
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .get(key_id)
                .copied()
            {
                return Ok(cached);
            }
            let derived = hkdf_sha256(&master, key_id.as_bytes(), VAULT_INFO, 32)
                .map_err(|_| VaultError::InvalidMasterKey("HKDF failed"))?;
            let mut key = [0_u8; 32];
            key.copy_from_slice(&derived);
            let mut cache = self
                .derived_v1_cache
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            if cache.len() >= 256 && !cache.contains_key(key_id) {
                cache.clear();
            }
            cache.insert(key_id.to_owned(), key);
            return Ok(key);
        }
        Err(VaultError::KeyNotFound(key_id.to_owned()))
    }

    fn resolve_v2_key(&self, key_id: &str, version: u32) -> Result<VaultKey, VaultError> {
        assert_valid_key_id(key_id)?;
        {
            let cache = self
                .derived_v2_cache
                .read()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(cached) = cache.get(&(key_id.to_owned(), version)).copied() {
                return Ok(cached);
            }
        }
        let master = zeroize::Zeroizing::new(self.resolve_key(key_id)?);
        let mut ring = crate::vault_v2::VersionedVaultKeyRing::default();
        ring.register_from_master(key_id, version, master.as_slice(), true)?;
        let key = ring
            .key_for(key_id, version)
            .copied()
            .ok_or_else(|| VaultError::KeyNotFound(key_id.to_owned()))?;
        let mut cache = self
            .derived_v2_cache
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert((key_id.to_owned(), version), key);
        Ok(key)
    }

    fn v2_write_enabled(&self) -> bool {
        self.v2_write_enabled
    }

    fn v2_active_version(&self, key_id: &str) -> u32 {
        self.v2_active_versions.get(key_id).copied().unwrap_or(1)
    }

    fn bound_aad_enabled(&self) -> bool {
        self.bound_aad_enabled
    }
}

/// `$CREDENTIALS_DIRECTORY/<key>` (systemd `LoadCredential=`), trailing newlines trimmed; a
/// missing, unreadable, empty or non-UTF-8 file is `None` so the environment stays the fallback.
fn read_systemd_credential(key: &str) -> Option<String> {
    let dir = std::env::var_os("CREDENTIALS_DIRECTORY")?;
    let text = std::fs::read_to_string(std::path::Path::new(&dir).join(key)).ok()?;
    let trimmed = text.trim_end_matches(['\r', '\n']);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn load_material(source: &BTreeMap<String, String>) -> Result<KeyMaterial, VaultError> {
    let mut direct = BTreeMap::new();
    let mut master = None;
    // TS `if (encoded)`: an empty string is absent, a whitespace-only value is not.
    match source.get("KMS_KEYS_JSON") {
        Some(encoded) if !encoded.is_empty() => direct = parse_environment_keys(encoded)?,
        _ => {}
    }
    if let Some(master_raw) = source.get("KMS_MASTER_KEY") {
        let trimmed = master_raw.trim();
        // TS `if (!master) return`: a present-but-blank KMS_MASTER_KEY is ignored, so a
        // deployment that supplies KMS_KEYS_JSON with an empty master key still works.
        match trimmed {
            "" => {}
            value if value.starts_with('{') => direct = parse_environment_keys(value)?,
            value => match value.split_once(':') {
                Some((key_id, encoded)) => {
                    assert_valid_key_id(key_id)?;
                    let key = decode_strict_key(encoded)?;
                    direct.insert(key_id.to_owned(), key);
                }
                None => master = Some(normalize_master_key(value.as_bytes())?),
            },
        }
    }
    Ok(KeyMaterial {
        direct_keys: direct,
        master_key: master,
    })
}

fn parse_environment_keys(value: &str) -> Result<BTreeMap<String, VaultKey>, VaultError> {
    let parsed: serde_json::Value = serde_json::from_str(value)
        .map_err(|_| VaultError::InvalidKmsKeys("KMS_KEYS_JSON must contain a JSON object"))?;
    let object = parsed.as_object().ok_or(VaultError::InvalidKmsKeys(
        "KMS_KEYS_JSON must contain a JSON object",
    ))?;
    let mut keys = BTreeMap::new();
    for (key_id, encoded) in object {
        assert_valid_key_id(key_id)?;
        let encoded = encoded.as_str().ok_or(VaultError::InvalidKmsKeys(
            "KMS key values must be base64 strings",
        ))?;
        let bytes = decode_base64_strict(encoded)
            .map_err(|_| VaultError::InvalidKmsKeys("KMS key values must be base64 strings"))?;
        keys.insert(key_id.clone(), to_key(&bytes)?);
    }
    Ok(keys)
}

fn decode_strict_key(value: &str) -> Result<VaultKey, VaultError> {
    let bytes = decode_base64_strict(value)
        .map_err(|_| VaultError::InvalidKmsKeys("KMS key values must be base64 strings"))?;
    to_key(&bytes)
}

fn to_key(bytes: &[u8]) -> Result<VaultKey, VaultError> {
    if bytes.len() != 32 {
        return Err(VaultError::InvalidKmsKeys(
            "KMS key values must decode to 32 bytes",
        ));
    }
    let mut key = [0_u8; 32];
    key.copy_from_slice(bytes);
    Ok(key)
}

/// `normalizeMasterKey`: 32 raw bytes, else canonical base64 decoding to 32 bytes, else SHA-256.
pub fn normalize_master_key(raw: &[u8]) -> Result<VaultKey, VaultError> {
    if raw.len() == 32 {
        return to_key(raw);
    }
    if raw.is_empty() {
        return Err(VaultError::InvalidMasterKey(
            "KMS master key cannot be empty",
        ));
    }
    let text = String::from_utf8_lossy(raw);
    let trimmed = text.trim();
    if let Ok(bytes) = decode_base64_strict(trimmed) {
        if bytes.len() == 32 {
            return to_key(&bytes);
        }
    }
    let digest = sha256(raw);
    to_key(&digest)
}

/// A configured vault.
pub struct Vault<R: VaultKeyResolver> {
    resolver: R,
    cipher_cache: RwLock<HashMap<VaultKey, Arc<Aes256Gcm>>>,
}

impl<R: VaultKeyResolver> Vault<R> {
    #[must_use]
    pub fn new(resolver: R) -> Self {
        Self {
            resolver,
            cipher_cache: RwLock::new(HashMap::new()),
        }
    }

    fn cipher_for_key(&self, key: VaultKey) -> Result<Arc<Aes256Gcm>, VaultError> {
        if let Some(cipher) = self
            .cipher_cache
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            .cloned()
        {
            return Ok(cipher);
        }
        let cipher = Arc::new(
            Aes256Gcm::new_from_slice(&key)
                .map_err(|_| VaultError::InvalidKmsKeys("invalid key"))?,
        );
        let mut cache = self
            .cipher_cache
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if cache.len() >= 64 && !cache.contains_key(&key) {
            cache.clear();
        }
        cache.insert(key, Arc::clone(&cipher));
        Ok(cipher)
    }

    /// True when callers should bind new ciphertext to its table/column/row
    /// (`VAULT_V2_BOUND_AAD_ENABLED`).
    #[must_use]
    pub fn bound_aad_enabled(&self) -> bool {
        self.resolver.bound_aad_enabled()
    }

    /// Encrypt `plaintext` under `key_id`: v1 by default, v2 (with [`UNBOUND_AAD`]) when the
    /// resolver enables v2 writes.
    pub fn encrypt_secret(&self, plaintext: &str, key_id: &str) -> Result<String, VaultError> {
        if self.resolver.v2_write_enabled() {
            return self.encrypt_secret_bound(plaintext, key_id, UNBOUND_AAD);
        }
        self.encrypt_secret_v1(plaintext, key_id)
    }

    /// Always write Vault v2 bound to `aad` (table/column/row).
    pub fn encrypt_secret_bound(
        &self,
        plaintext: &str,
        key_id: &str,
        aad: crate::vault_v2::VaultAadContext<'_>,
    ) -> Result<String, VaultError> {
        assert_valid_key_id(key_id)?;
        let version = self.resolver.v2_active_version(key_id);
        self.v2_for(key_id, version)?
            .encrypt(plaintext, key_id, aad)
    }

    /// Dual-read with an explicit binding: v1 payloads open as v1, v2 payloads must match `aad`.
    pub fn decrypt_secret_bound(
        &self,
        payload: &str,
        aad: crate::vault_v2::VaultAadContext<'_>,
    ) -> Result<String, VaultError> {
        if !crate::vault_v2::VaultV2::<EnvironmentKeyResolver>::is_v2_ciphertext(payload) {
            return self.decrypt_secret_v1(payload);
        }
        let header = crate::vault_v2::VaultV2::<EnvironmentKeyResolver>::parse_v2_header(payload)?;
        self.v2_for(&header.key_id, header.key_version)?
            .decrypt_v2(payload, aad)
    }

    fn v2_for(
        &self,
        key_id: &str,
        version: u32,
    ) -> Result<crate::vault_v2::VaultV2<EnvironmentKeyResolver>, VaultError> {
        let key = zeroize::Zeroizing::new(self.resolver.resolve_v2_key(key_id, version)?);
        let mut ring = crate::vault_v2::VersionedVaultKeyRing::default();
        ring.insert_key(key_id, version, *key, true)?;
        Ok(crate::vault_v2::VaultV2::new(ring, None))
    }

    fn encrypt_secret_v1(&self, plaintext: &str, key_id: &str) -> Result<String, VaultError> {
        assert_valid_key_id(key_id)?;
        let key = self.resolver.resolve_key(key_id)?;
        let cipher = self.cipher_for_key(key)?;
        let mut iv = [0_u8; 12];
        rand::rng().fill_bytes(&mut iv);
        let nonce = Nonce::from(iv);
        let ciphertext = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext.as_bytes(),
                    aad: key_id.as_bytes(),
                },
            )
            .map_err(|_| VaultError::AuthenticationFailed)?;
        // aes-gcm appends the 16-byte tag; `saturating_sub` keeps the impossible case panic-free.
        let split = ciphertext.len().saturating_sub(16);
        let (body, tag) = ciphertext.split_at(split);
        Ok(format!(
            "{key_id}:{}:{}:{}",
            STANDARD.encode(iv),
            STANDARD.encode(tag),
            STANDARD.encode(body)
        ))
    }

    /// Dual-read decrypt: v1 `keyId:iv:tag:ct` or v2 `v2:keyId:ver:iv:ct` (unbound AAD).
    pub fn decrypt_secret(&self, payload: &str) -> Result<String, VaultError> {
        self.decrypt_secret_bound(payload, UNBOUND_AAD)
    }

    /// Rewrap one ciphertext into the active v2 version of `key_id` with an explicit row binding.
    ///
    /// Returns `None` when the row is already `v2:<key_id>:<activeVersion>`. Works on v1 and older
    /// v2 payloads; the plaintext is decrypted with the same binding before it is rewritten, so a
    /// ciphertext moved to another row cannot be laundered into a fresh one.
    ///
    /// Call site for the operations CLI (`pgctl ops vault-rewrap`): select
    /// `(table_name, column_name, row_id, ciphertext)` rows, call this per row with
    /// [`crate::vault_v2::VaultAadContext::new`], and `UPDATE` only the returned `Some` values inside
    /// the same transaction that re-reads the row (compare-and-swap on the old ciphertext).
    pub fn rewrap_secret_bound(
        &self,
        payload: &str,
        key_id: &str,
        aad: crate::vault_v2::VaultAadContext<'_>,
    ) -> Result<Option<String>, VaultError> {
        assert_valid_key_id(key_id)?;
        let active = self.resolver.v2_active_version(key_id);
        if crate::vault_v2::VaultV2::<EnvironmentKeyResolver>::is_v2_ciphertext(payload) {
            if let Ok(header) =
                crate::vault_v2::VaultV2::<EnvironmentKeyResolver>::parse_v2_header(payload)
            {
                if header.key_id == key_id && header.key_version == active {
                    return Ok(None);
                }
            }
        }
        let plaintext = self.decrypt_secret_bound(payload, aad)?;
        let rewritten = self.encrypt_secret_bound(&plaintext, key_id, aad)?;
        Ok(Some(rewritten))
    }

    /// Rewrap a batch of bound ciphertexts, keeping row indexes so a CLI can map results back.
    ///
    /// This is the pure half of the `vault-rewrap` operator command; it performs no I/O and leaves
    /// every database write to the caller. `rows` are `(aad, ciphertext)` pairs.
    pub fn rewrap_batch<'a, I>(
        &self,
        key_id: &str,
        rows: I,
    ) -> Result<crate::vault_v2::VaultRewrapBatch, VaultError>
    where
        I: IntoIterator<Item = (crate::vault_v2::VaultAadContext<'a>, &'a str)>,
    {
        let mut batch = crate::vault_v2::VaultRewrapBatch::default();
        for (index, (aad, payload)) in rows.into_iter().enumerate() {
            match self.rewrap_secret_bound(payload, key_id, aad)? {
                Some(rewritten) => batch.rewritten.push((index, rewritten)),
                None => batch.unchanged += 1,
            }
        }
        Ok(batch)
    }

    fn decrypt_secret_v1(&self, payload: &str) -> Result<String, VaultError> {
        let parts: Vec<&str> = payload.split(':').collect();
        if parts.len() != 4 {
            return Err(VaultError::InvalidPayload(
                "Vault payload must contain keyId:iv:authTag:ciphertext",
            ));
        }
        let (key_id, iv_encoded, tag_encoded, ciphertext_encoded) =
            (parts[0], parts[1], parts[2], parts[3]);
        assert_valid_key_id(key_id)?;
        let iv = decode_base64_strict(iv_encoded)
            .map_err(|_| VaultError::InvalidPayload("Vault payload contains invalid base64"))?;
        let tag = decode_base64_strict(tag_encoded)
            .map_err(|_| VaultError::InvalidPayload("Vault payload contains invalid base64"))?;
        let ciphertext = decode_base64_strict(ciphertext_encoded)
            .map_err(|_| VaultError::InvalidPayload("Vault payload contains invalid base64"))?;
        if iv.len() != 12 || tag.len() != 16 {
            return Err(VaultError::InvalidPayload(
                "Vault IV or authentication tag has an invalid length",
            ));
        }
        let key = self.resolver.resolve_key(key_id)?;
        let cipher = self.cipher_for_key(key)?;
        let mut sealed = ciphertext;
        sealed.extend_from_slice(&tag);
        let nonce = Nonce::try_from(iv.as_slice()).map_err(|_| VaultError::CryptoLength)?;
        let plaintext = cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: &sealed,
                    aad: key_id.as_bytes(),
                },
            )
            .map_err(|_| VaultError::AuthenticationFailed)?;
        String::from_utf8(plaintext).map_err(|_| VaultError::AuthenticationFailed)
    }

    /// HMAC-SHA256 (hex) under the derived key; used by the audit anchor.
    pub fn sign(&self, data: &str, key_id: &str) -> Result<String, VaultError> {
        assert_valid_key_id(key_id)?;
        let key = self.resolver.resolve_key(key_id)?;
        Ok(hex::encode(hmac_sha256(&key, data.as_bytes())))
    }

    pub fn verify_signature(
        &self,
        data: &str,
        signature: &str,
        key_id: &str,
    ) -> Result<bool, VaultError> {
        // The TS contract is lowercase hex only; an uppercase digest is rejected, not normalised.
        if signature.len() != 64
            || !signature
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Ok(false);
        }
        let expected = self.sign(data, key_id)?;
        Ok(timing_safe_string_equal(
            expected.as_bytes(),
            signature.to_ascii_lowercase().as_bytes(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resolver() -> EnvironmentKeyResolver {
        let mut map = BTreeMap::new();
        let key = STANDARD.encode([7_u8; 32]);
        map.insert(
            "KMS_KEYS_JSON".to_owned(),
            format!(r#"{{"test-key":"{key}"}}"#),
        );
        EnvironmentKeyResolver::from_map(map)
    }

    #[test]
    fn round_trip_and_format() {
        let vault = Vault::new(resolver());
        let sealed = vault.encrypt_secret("hello", "test-key").expect("seal");
        assert_eq!(sealed.split(':').count(), 4);
        assert_eq!(vault.decrypt_secret(&sealed).expect("open"), "hello");
    }

    #[test]
    fn wrong_aad_or_tamper_fails() {
        let vault = Vault::new(resolver());
        let sealed = vault.encrypt_secret("hello", "test-key").expect("seal");
        let mut parts: Vec<&str> = sealed.split(':').collect();
        parts[3] = "AAAA";
        assert!(matches!(
            vault.decrypt_secret(&parts.join(":")),
            Err(VaultError::AuthenticationFailed)
        ));
    }

    #[test]
    fn unknown_key_is_rejected() {
        let vault = Vault::new(resolver());
        assert!(matches!(
            vault.encrypt_secret("x", "missing"),
            Err(VaultError::KeyNotFound(_))
        ));
    }

    #[test]
    fn master_key_derivation_is_stable() {
        let master = normalize_master_key(b"a-master-key-that-is-not-32-bytes").expect("key");
        assert_eq!(master, sha256(b"a-master-key-that-is-not-32-bytes")[..]);
    }

    #[test]
    fn a_blank_master_key_is_ignored_when_direct_keys_exist() {
        let key = STANDARD.encode([7_u8; 32]);
        let mut map = BTreeMap::new();
        map.insert(
            "KMS_KEYS_JSON".to_owned(),
            format!(r#"{{"test-key":"{key}"}}"#),
        );
        map.insert("KMS_MASTER_KEY".to_owned(), "  ".to_owned());
        let vault = Vault::new(EnvironmentKeyResolver::from_map(map));
        let sealed = vault.encrypt_secret("hello", "test-key").expect("seal");
        assert_eq!(vault.decrypt_secret(&sealed).expect("open"), "hello");
    }

    #[test]
    fn v2_writes_are_opt_in_and_reads_accept_both_formats() {
        let key = STANDARD.encode([7_u8; 32]);
        let mut map = BTreeMap::new();
        map.insert(
            "KMS_KEYS_JSON".to_owned(),
            format!(r#"{{"test-key":"{key}"}}"#),
        );
        let v1_vault = Vault::new(EnvironmentKeyResolver::from_map(map.clone()));
        let v1 = v1_vault.encrypt_secret("hello", "test-key").expect("v1");
        assert!(!v1.starts_with("v2:"));

        map.insert(VAULT_V2_WRITE_ENABLED_ENV.to_owned(), "true".to_owned());
        map.insert(
            VAULT_V2_ACTIVE_VERSIONS_ENV.to_owned(),
            r#"{"test-key":3}"#.to_owned(),
        );
        let v2_vault = Vault::new(EnvironmentKeyResolver::from_map(map));
        let v2 = v2_vault.encrypt_secret("hello", "test-key").expect("v2");
        assert!(v2.starts_with("v2:test-key:3:"), "{v2}");
        // Both vaults read both formats.
        assert_eq!(v1_vault.decrypt_secret(&v2).expect("v1 reads v2"), "hello");
        assert_eq!(v2_vault.decrypt_secret(&v1).expect("v2 reads v1"), "hello");

        // Row-bound ciphertext cannot be moved to another row.
        let row1 = crate::vault_v2::VaultAadContext::new("merchants", "contact_email_enc", "r1");
        let row2 = crate::vault_v2::VaultAadContext::new("merchants", "contact_email_enc", "r2");
        let bound = v1_vault
            .encrypt_secret_bound("x@example.com", "test-key", row1)
            .expect("bound");
        assert_eq!(
            v1_vault.decrypt_secret_bound(&bound, row1).expect("row1"),
            "x@example.com"
        );
        assert!(v1_vault.decrypt_secret_bound(&bound, row2).is_err());
        assert!(v1_vault.decrypt_secret(&bound).is_err());
    }

    #[test]
    fn the_resolver_debug_never_prints_key_material() {
        let map = BTreeMap::from([(
            "KMS_MASTER_KEY".to_owned(),
            "super-secret-master-key-material".to_owned(),
        )]);
        let resolver = EnvironmentKeyResolver::from_map(map);
        resolver.resolve_key("test-key").expect("derives");
        let rendered = format!("{resolver:?}");
        assert!(!rendered.contains("super-secret"), "{rendered}");
        assert!(!rendered.contains("KMS_MASTER_KEY"), "{rendered}");
    }

    #[test]
    fn rewrap_batch_upgrades_v1_to_the_active_v2_binding() {
        let key = STANDARD.encode([9_u8; 32]);
        let map = BTreeMap::from([(
            "KMS_KEYS_JSON".to_owned(),
            format!(r#"{{"test-key":"{key}"}}"#),
        )]);
        let vault = Vault::new(EnvironmentKeyResolver::from_map(map));
        let v1 = vault.encrypt_secret("iban", "test-key").expect("v1");
        assert!(!v1.starts_with("v2:"));
        let row1 = crate::vault_v2::VaultAadContext::new("merchants", "payout", "m1");
        let row2 = crate::vault_v2::VaultAadContext::new("merchants", "payout", "m2");

        let report = vault
            .rewrap_batch("test-key", [(row1, v1.as_str()), (row1, v1.as_str())])
            .expect("rewrap batch");
        assert_eq!(report.rewritten.len(), 2);
        let (_, upgraded) = &report.rewritten[0];
        assert!(upgraded.starts_with("v2:test-key:1:"), "{upgraded}");
        assert_eq!(
            vault.decrypt_secret_bound(upgraded, row1).expect("row1"),
            "iban"
        );
        // A row swap is refused, and an already-active payload is left untouched.
        assert!(vault.decrypt_secret_bound(upgraded, row2).is_err());
        assert_eq!(
            vault
                .rewrap_secret_bound(upgraded, "test-key", row1)
                .expect("already active"),
            None
        );
    }

    #[test]
    fn vault_v2_settings_expose_the_environment_contract() {
        let settings = VaultV2Settings::from_map(&BTreeMap::from([
            (VAULT_V2_WRITE_ENABLED_ENV.to_owned(), "true".to_owned()),
            (
                VAULT_V2_ACTIVE_VERSIONS_ENV.to_owned(),
                r#"{"pii-enc":3,"bad key":2,"webhook-secrets":0}"#.to_owned(),
            ),
        ]));
        assert!(settings.write_enabled);
        assert_eq!(settings.active_version("pii-enc"), 3);
        // Version 0 and an invalid key id are rejected, which marks the document as invalid but
        // never silently changes the active version of the rejected key.
        assert_eq!(settings.active_version("webhook-secrets"), 1);
        assert!(settings.invalid_active_versions());
        assert!(!VaultV2Settings::default().write_enabled);
        assert_eq!(VaultV2Settings::default().active_version("pii-enc"), 1);
    }
}
