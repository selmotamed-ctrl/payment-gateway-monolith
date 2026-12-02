//! Key management abstraction and envelope DEK wrapping (E-SEC-05).
//!
//! Defines the [`KeyProvider`] trait implemented by:
//! - [`LocalEnvelopeKeyProvider`] (default: systemd credentials / master keyrings in memory)
//! - Adapter hooks ready for PKCS#11 HSM (`cryptoki`) or cloud KMS backends without changing
//!   callers or vault envelope serialization.
//!
//! `LocalEnvelopeKeyProvider` is the production default when `KMS_MASTER_KEY` arrives as a systemd
//! credential: KEKs are derived with HKDF-SHA256 from that master key, never stored on disk. It is
//! wired into the Vault through [`crate::vault_v2::VaultV2::encrypt_enveloped`] /
//! `decrypt_enveloped` (`v2e:` wire format), so the abstraction is exercised by a real write path
//! instead of being dead code. An HSM/KMS provider only implements this trait and is passed to the
//! same two methods.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::digest::hkdf_sha256;

pub type DataKey = Zeroizing<[u8; 32]>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyProviderError {
    KeyVersionNotFound { key_id: String, version: u32 },
    WrapFailed(&'static str),
    UnwrapFailed(&'static str),
    InvalidConfiguration(&'static str),
}

impl fmt::Display for KeyProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeyVersionNotFound { key_id, version } => {
                write!(f, "Key version not found for '{key_id}' v{version}")
            }
            Self::WrapFailed(msg) => write!(f, "Key wrap failed: {msg}"),
            Self::UnwrapFailed(msg) => write!(f, "Key unwrap failed: {msg}"),
            Self::InvalidConfiguration(msg) => write!(f, "Invalid key provider config: {msg}"),
        }
    }
}

impl std::error::Error for KeyProviderError {}

/// Serialised envelope-encrypted data encryption key (`WrappedDek`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrappedDek {
    pub provider_id: String,
    pub key_id: String,
    pub key_version: u32,
    pub nonce_b64: String,
    pub wrapped_b64: String,
}

/// Pluggable envelope-encryption backend (local credential, PKCS#11 HSM, or cloud KMS).
pub trait KeyProvider: Send + Sync {
    fn provider_id(&self) -> &'static str;

    fn active_version(&self, key_id: &str) -> Result<u32, KeyProviderError>;

    fn wrap_dek(
        &self,
        key_id: &str,
        plaintext_dek: &[u8; 32],
    ) -> Result<WrappedDek, KeyProviderError>;

    fn unwrap_dek(&self, wrapped: &WrappedDek) -> Result<DataKey, KeyProviderError>;

    /// Generate a fresh random 32-byte DEK and return both the plaintext key and its wrapped
    /// representation under `key_id`'s active version.
    fn generate_data_key(&self, key_id: &str) -> Result<(DataKey, WrappedDek), KeyProviderError> {
        let mut raw = [0_u8; 32];
        rand::rng().fill_bytes(&mut raw);
        let dek = Zeroizing::new(raw);
        let wrapped = self.wrap_dek(key_id, &dek)?;
        Ok((dek, wrapped))
    }
}

/// Local / systemd-credential backed envelope key provider (E-SEC-05 default).
///
/// Wraps DEKs using AES-256-GCM under KEKs derived via HKDF-SHA256 from `(master_kek, key_id,
/// version)` with AAD `pg-envelope-v1|<key_id>|<version>`.
pub struct LocalEnvelopeKeyProvider {
    active_versions: BTreeMap<String, u32>,
    keks: BTreeMap<(String, u32), Zeroizing<[u8; 32]>>,
}

impl fmt::Debug for LocalEnvelopeKeyProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalEnvelopeKeyProvider")
            .field("active_versions", &self.active_versions)
            .field("kek_count", &self.keks.len())
            .finish()
    }
}

impl LocalEnvelopeKeyProvider {
    #[must_use]
    pub fn from_master_key(master_key: &[u8]) -> Self {
        let mut provider = Self {
            active_versions: BTreeMap::new(),
            keks: BTreeMap::new(),
        };
        for key_id in [
            "pii-enc",
            "pii-blind-index",
            "webhook-secrets",
            "gateway-credentials",
            "default",
        ] {
            let _ = provider.register_derived_version(master_key, key_id, 1, true);
        }
        provider
    }

    /// Derive and register a KEK version `(key_id, version)` from raw master material.
    pub fn register_derived_version(
        &mut self,
        master_key: &[u8],
        key_id: &str,
        version: u32,
        make_active: bool,
    ) -> Result<(), KeyProviderError> {
        if master_key.len() < 16 || key_id.is_empty() || version == 0 {
            return Err(KeyProviderError::InvalidConfiguration(
                "master key >= 16 bytes, non-empty key_id, and version >= 1 required",
            ));
        }
        let info = format!("pg-key-provider:kek:v1:{key_id}:{version}");
        let derived = hkdf_sha256(master_key, b"payment-gateway-kek-v1", info.as_bytes(), 32)
            .map_err(|_| KeyProviderError::InvalidConfiguration("HKDF derivation failed"))?;
        let kek: [u8; 32] = derived
            .try_into()
            .map_err(|_| KeyProviderError::InvalidConfiguration("invalid KEK length"))?;
        self.keks
            .insert((key_id.to_owned(), version), Zeroizing::new(kek));
        if make_active || !self.active_versions.contains_key(key_id) {
            self.active_versions.insert(key_id.to_owned(), version);
        }
        Ok(())
    }

    fn resolve_version(&self, key_id: &str) -> Result<(String, u32), KeyProviderError> {
        if let Some(&v) = self.active_versions.get(key_id) {
            return Ok((key_id.to_owned(), v));
        }
        if let Some(&v) = self.active_versions.get("default") {
            return Ok(("default".to_owned(), v));
        }
        Err(KeyProviderError::KeyVersionNotFound {
            key_id: key_id.to_owned(),
            version: 0,
        })
    }

    fn kek_for(&self, key_id: &str, version: u32) -> Result<&[u8; 32], KeyProviderError> {
        self.keks
            .get(&(key_id.to_owned(), version))
            .or_else(|| self.keks.get(&("default".to_owned(), version)))
            .map(|k| &**k)
            .ok_or_else(|| KeyProviderError::KeyVersionNotFound {
                key_id: key_id.to_owned(),
                version,
            })
    }
}

impl KeyProvider for LocalEnvelopeKeyProvider {
    fn provider_id(&self) -> &'static str {
        "local-envelope"
    }

    fn active_version(&self, key_id: &str) -> Result<u32, KeyProviderError> {
        self.resolve_version(key_id).map(|(_, v)| v)
    }

    fn wrap_dek(
        &self,
        key_id: &str,
        plaintext_dek: &[u8; 32],
    ) -> Result<WrappedDek, KeyProviderError> {
        let (resolved_key_id, version) = self.resolve_version(key_id)?;
        let kek = self.kek_for(&resolved_key_id, version)?;
        let cipher = Aes256Gcm::new_from_slice(kek)
            .map_err(|_| KeyProviderError::WrapFailed("cipher init"))?;
        let mut nonce_bytes = [0_u8; 12];
        rand::rng().fill_bytes(&mut nonce_bytes);
        let nonce = aes_gcm::aead::Nonce::<Aes256Gcm>::from(nonce_bytes);
        let aad = format!("pg-envelope-v1|{resolved_key_id}|{version}");
        let ct = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext_dek.as_slice(),
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| KeyProviderError::WrapFailed("AES-GCM encrypt"))?;
        Ok(WrappedDek {
            provider_id: self.provider_id().to_owned(),
            key_id: resolved_key_id,
            key_version: version,
            nonce_b64: STANDARD.encode(nonce_bytes),
            wrapped_b64: STANDARD.encode(ct),
        })
    }

    fn unwrap_dek(&self, wrapped: &WrappedDek) -> Result<DataKey, KeyProviderError> {
        let kek = self.kek_for(&wrapped.key_id, wrapped.key_version)?;
        let cipher = Aes256Gcm::new_from_slice(kek)
            .map_err(|_| KeyProviderError::UnwrapFailed("cipher init"))?;
        let nonce_raw = STANDARD
            .decode(&wrapped.nonce_b64)
            .map_err(|_| KeyProviderError::UnwrapFailed("invalid nonce base64"))?;
        let nonce_arr: [u8; 12] = nonce_raw
            .try_into()
            .map_err(|_| KeyProviderError::UnwrapFailed("nonce must be 12 bytes"))?;
        let ct = STANDARD
            .decode(&wrapped.wrapped_b64)
            .map_err(|_| KeyProviderError::UnwrapFailed("invalid wrapped ciphertext"))?;
        let aad = format!("pg-envelope-v1|{}|{}", wrapped.key_id, wrapped.key_version);
        let pt = cipher
            .decrypt(
                &aes_gcm::aead::Nonce::<Aes256Gcm>::from(nonce_arr),
                Payload {
                    msg: &ct,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| KeyProviderError::UnwrapFailed("authentication failed"))?;
        let raw: [u8; 32] = pt
            .try_into()
            .map_err(|_| KeyProviderError::UnwrapFailed("unwrapped DEK length != 32"))?;
        Ok(Zeroizing::new(raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_wraps_and_rotates_kek_versions() {
        let master = b"0123456789abcdef0123456789abcdef";
        let mut provider = LocalEnvelopeKeyProvider::from_master_key(master);
        let (dek1, wrapped1) = provider.generate_data_key("pii-enc").expect("v1 dek");
        assert_eq!(wrapped1.key_version, 1);
        assert_eq!(*provider.unwrap_dek(&wrapped1).expect("unwrap v1"), *dek1);

        // Rotate to v2; old wrapped DEK still unwraps while new DEKs use v2.
        provider
            .register_derived_version(b"new-master-material-32-bytes-min!", "pii-enc", 2, true)
            .expect("register v2");
        assert_eq!(provider.active_version("pii-enc").unwrap(), 2);
        let (dek2, wrapped2) = provider.generate_data_key("pii-enc").expect("v2 dek");
        assert_eq!(wrapped2.key_version, 2);
        assert_eq!(
            *provider.unwrap_dek(&wrapped1).expect("v1 still works"),
            *dek1
        );
        assert_eq!(*provider.unwrap_dek(&wrapped2).expect("v2 works"), *dek2);
    }
}
