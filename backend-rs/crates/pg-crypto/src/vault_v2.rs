//! Column-encryption Vault v2 with row/column-bound AAD and versioned key rotation (E-SEC-03).
//!
//! Wire format:
//! `v2:<keyId>:<keyVersion>:<base64(iv12)>:<base64(ct||tag16)>`
//!
//! AAD = `<table_name>|<column_name>|<row_id>|<keyId>|<keyVersion>`
//! preventing ciphertext substitution across rows, columns, tables, or key versions.
//!
//! Backward-compatible reader (`decrypt_any`) accepts both v1 (`<keyId>:<iv>:<tag>:<ct>`) and v2
//! formats; [`VaultV2::rewrap_if_needed`] migrates v1 or older v2 versions to active v2 one row at
//! a time.
//!
//! Envelope-encrypted rows (`v2e:<keyId>:<version>:<iv>:<ct>:<b64(WrappedDek)>`) wrap a random DEK
//! with a [`crate::key_provider::KeyProvider`] and are handled by
//! [`VaultV2::encrypt_enveloped`] / [`VaultV2::decrypt_enveloped`]; they bind the same
//! table/column/row AAD.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use rand::RngCore;
use zeroize::Zeroizing;

use crate::digest::hkdf_sha256;
use crate::key_provider::{KeyProvider, KeyProviderError, WrappedDek};
use crate::vault::{assert_valid_key_id, Vault, VaultError, VaultKey, VaultKeyResolver};

pub const KEY_CLASS_PII_ENC: &str = "pii-enc";
pub const KEY_CLASS_PII_BLIND_INDEX: &str = "pii-blind-index";
pub const KEY_CLASS_WEBHOOK_SECRETS: &str = "webhook-secrets";
pub const KEY_CLASS_GATEWAY_CREDENTIALS: &str = "gateway-credentials";

/// Prefix of the envelope-encrypted Vault v2 wire format (`KeyProvider` DEK wrapper, E-SEC-05).
pub const ENVELOPE_PREFIX: &str = "v2e";

/// Batch result of [`Vault::rewrap_batch`] (`index` in the input order).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultRewrapBatch {
    pub rewritten: Vec<(usize, String)>,
    pub unchanged: usize,
}

/// Column/row binding context included in Vault v2 AEAD associated data (`E-SEC-03`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultAadContext<'a> {
    pub table: &'a str,
    pub column: &'a str,
    pub row_id: &'a str,
}

impl<'a> VaultAadContext<'a> {
    #[must_use]
    pub const fn new(table: &'a str, column: &'a str, row_id: &'a str) -> Self {
        Self {
            table,
            column,
            row_id,
        }
    }

    #[must_use]
    pub fn format_aad(&self, key_id: &str, key_version: u32) -> Vec<u8> {
        format!(
            "{}|{}|{}|{}|{}",
            self.table, self.column, self.row_id, key_id, key_version
        )
        .into_bytes()
    }
}

/// Metadata parsed from a `v2:<keyId>:<keyVersion>:<iv>:<ct||tag>` string without decrypting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultV2Header {
    pub key_id: String,
    pub key_version: u32,
}

/// Versioned key ring supporting multiple versions per `key_id` plus dual-read against Vault v1.
#[derive(Clone, Default)]
pub struct VersionedVaultKeyRing {
    active_versions: BTreeMap<String, u32>,
    keys: BTreeMap<(String, u32), Zeroizing<VaultKey>>,
}

impl std::fmt::Debug for VersionedVaultKeyRing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VersionedVaultKeyRing")
            .field("active_versions", &self.active_versions)
            .field("key_count", &self.keys.len())
            .finish()
    }
}

impl VersionedVaultKeyRing {
    /// Register an explicit 32-byte key for `(key_id, version)`.
    pub fn insert_key(
        &mut self,
        key_id: &str,
        version: u32,
        key: VaultKey,
        make_active: bool,
    ) -> Result<(), VaultError> {
        assert_valid_key_id(key_id)?;
        if version == 0 {
            return Err(VaultError::InvalidPayload(
                "Vault v2 key_version must be >= 1",
            ));
        }
        self.keys
            .insert((key_id.to_owned(), version), Zeroizing::new(key));
        if make_active || !self.active_versions.contains_key(key_id) {
            self.active_versions.insert(key_id.to_owned(), version);
        }
        Ok(())
    }

    /// Derive and register a 32-byte key from master secret material.
    pub fn register_from_master(
        &mut self,
        key_id: &str,
        version: u32,
        master: &[u8],
        make_active: bool,
    ) -> Result<(), VaultError> {
        assert_valid_key_id(key_id)?;
        let info = format!("payment-gateway:vault:aes-256-gcm:v2:{key_id}:{version}");
        let derived = hkdf_sha256(master, b"payment-gateway-vault-v2", info.as_bytes(), 32)
            .map_err(|_| VaultError::InvalidMasterKey("HKDF derivation failed"))?;
        let raw: [u8; 32] = derived
            .try_into()
            .map_err(|_| VaultError::InvalidMasterKey("derived key must be 32 bytes"))?;
        self.insert_key(key_id, version, raw, make_active)
    }

    #[must_use]
    pub fn active_version(&self, key_id: &str) -> Option<u32> {
        self.active_versions.get(key_id).copied()
    }

    #[must_use]
    pub fn key_for(&self, key_id: &str, version: u32) -> Option<&VaultKey> {
        self.keys.get(&(key_id.to_owned(), version)).map(|k| &**k)
    }
}

/// Vault v2 reader/writer with v1 dual-read and batch rewrap support (`E-SEC-03`).
pub struct VaultV2<R: VaultKeyResolver> {
    ring: VersionedVaultKeyRing,
    legacy_v1: Option<Vault<R>>,
}

impl<R: VaultKeyResolver> std::fmt::Debug for VaultV2<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultV2")
            .field("ring", &self.ring)
            .field("has_legacy_v1", &self.legacy_v1.is_some())
            .finish()
    }
}

impl<R: VaultKeyResolver> VaultV2<R> {
    #[must_use]
    pub fn new(ring: VersionedVaultKeyRing, legacy_v1: Option<Vault<R>>) -> Self {
        Self { ring, legacy_v1 }
    }

    #[must_use]
    pub fn is_v2_ciphertext(payload: &str) -> bool {
        payload.starts_with("v2:")
    }

    pub fn parse_v2_header(payload: &str) -> Result<VaultV2Header, VaultError> {
        let parts: Vec<&str> = payload.split(':').collect();
        if parts.len() != 5 || parts[0] != "v2" {
            return Err(VaultError::InvalidPayload(
                "Vault v2 payload must have 5 ':' parts",
            ));
        }
        assert_valid_key_id(parts[1])?;
        let version: u32 = parts[2]
            .parse()
            .map_err(|_| VaultError::InvalidPayload("Vault v2 keyVersion invalid"))?;
        if version == 0 {
            return Err(VaultError::InvalidPayload(
                "Vault v2 keyVersion must be >= 1",
            ));
        }
        Ok(VaultV2Header {
            key_id: parts[1].to_owned(),
            key_version: version,
        })
    }

    /// Encrypt plaintext with the active version of `key_id` bound to `aad_ctx`.
    pub fn encrypt(
        &self,
        plaintext: &str,
        key_id: &str,
        aad_ctx: VaultAadContext<'_>,
    ) -> Result<String, VaultError> {
        assert_valid_key_id(key_id)?;
        let version = self
            .ring
            .active_version(key_id)
            .ok_or_else(|| VaultError::KeyNotFound(key_id.to_owned()))?;
        let key = self
            .ring
            .key_for(key_id, version)
            .ok_or_else(|| VaultError::KeyNotFound(key_id.to_owned()))?;
        let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| VaultError::CryptoLength)?;
        let mut iv = [0_u8; 12];
        rand::rng().fill_bytes(&mut iv);
        let aad = aad_ctx.format_aad(key_id, version);
        let ct_and_tag = cipher
            .encrypt(
                &aes_gcm::aead::Nonce::<Aes256Gcm>::from(iv),
                Payload {
                    msg: plaintext.as_bytes(),
                    aad: &aad,
                },
            )
            .map_err(|_| VaultError::AuthenticationFailed)?;
        Ok(format!(
            "v2:{key_id}:{version}:{}:{}",
            STANDARD.encode(iv),
            STANDARD.encode(ct_and_tag)
        ))
    }

    /// Decrypt a Vault v2 ciphertext checking exact `aad_ctx` binding.
    pub fn decrypt_v2(
        &self,
        payload: &str,
        aad_ctx: VaultAadContext<'_>,
    ) -> Result<String, VaultError> {
        let parts: Vec<&str> = payload.split(':').collect();
        if parts.len() != 5 || parts[0] != "v2" {
            return Err(VaultError::InvalidPayload(
                "Vault v2 payload must have 5 ':' parts",
            ));
        }
        let key_id = parts[1];
        assert_valid_key_id(key_id)?;
        let version: u32 = parts[2]
            .parse()
            .map_err(|_| VaultError::InvalidPayload("Vault v2 keyVersion invalid"))?;
        let iv: [u8; 12] = STANDARD
            .decode(parts[3])
            .map_err(|_| VaultError::InvalidPayload("Vault v2 iv invalid"))?
            .try_into()
            .map_err(|_| VaultError::CryptoLength)?;
        let ct_and_tag = STANDARD
            .decode(parts[4])
            .map_err(|_| VaultError::InvalidPayload("Vault v2 ciphertext invalid"))?;
        let key = self
            .ring
            .key_for(key_id, version)
            .ok_or_else(|| VaultError::KeyNotFound(format!("{key_id}@v{version}")))?;
        let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| VaultError::CryptoLength)?;
        let aad = aad_ctx.format_aad(key_id, version);
        let pt = cipher
            .decrypt(
                &aes_gcm::aead::Nonce::<Aes256Gcm>::from(iv),
                Payload {
                    msg: &ct_and_tag,
                    aad: &aad,
                },
            )
            .map_err(|_| VaultError::AuthenticationFailed)?;
        String::from_utf8(pt).map_err(|_| VaultError::InvalidPlaintext)
    }

    /// Dual-read decrypt: opens Vault v2 (`v2:...`) with AAD verification, or falls back to Vault
    /// v1 when configured (`E-SEC-03` migration helper).
    pub fn decrypt_any(
        &self,
        payload: &str,
        aad_ctx: VaultAadContext<'_>,
    ) -> Result<String, VaultError> {
        if Self::is_v2_ciphertext(payload) {
            self.decrypt_v2(payload, aad_ctx)
        } else {
            let legacy = self.legacy_v1.as_ref().ok_or(VaultError::InvalidPayload(
                "Legacy Vault v1 reader unavailable",
            ))?;
            legacy.decrypt_secret(payload)
        }
    }

    /// Returns `true` if `payload` is v1 or encrypted under an older v2 version than `target_key_id`'s
    /// active version.
    #[must_use]
    pub fn needs_rewrap(&self, payload: &str, target_key_id: &str) -> bool {
        if Self::is_enveloped(payload) {
            // Envelope payloads are rewrapped by rotating the provider KEK, not by this helper.
            return false;
        }
        if !Self::is_v2_ciphertext(payload) {
            return true;
        }
        let Some(active) = self.ring.active_version(target_key_id) else {
            return false;
        };
        match Self::parse_v2_header(payload) {
            Ok(hdr) => hdr.key_id != target_key_id || hdr.key_version != active,
            Err(_) => false,
        }
    }

    /// `true` for an envelope-encrypted payload (`v2e:...`).
    #[must_use]
    pub fn is_enveloped(payload: &str) -> bool {
        payload
            .strip_prefix(ENVELOPE_PREFIX)
            .is_some_and(|rest| rest.starts_with(':'))
    }

    /// Encrypt with a fresh DEK that is wrapped by a [`KeyProvider`] (`E-SEC-05`).
    ///
    /// Wire format:
    /// `v2e:<keyId>:<keyVersion>:<b64(iv12)>:<b64(ct||tag)>:<b64(json(WrappedDek))>`.
    /// The AAD still binds table/column/row and the logical key id/version, so a wrapped-DEK row
    /// cannot be moved to another row either.
    pub fn encrypt_enveloped(
        &self,
        plaintext: &str,
        key_id: &str,
        aad_ctx: VaultAadContext<'_>,
        provider: &dyn KeyProvider,
    ) -> Result<String, VaultError> {
        assert_valid_key_id(key_id)?;
        let version = self
            .ring
            .active_version(key_id)
            .or_else(|| provider.active_version(key_id).ok())
            .ok_or_else(|| VaultError::KeyNotFound(key_id.to_owned()))?;
        let (dek, wrapped) = provider
            .generate_data_key(key_id)
            .map_err(map_key_provider_error)?;
        let cipher = Aes256Gcm::new_from_slice(&dek[..]).map_err(|_| VaultError::CryptoLength)?;
        let mut iv = [0_u8; 12];
        rand::rng().fill_bytes(&mut iv);
        let aad = aad_ctx.format_aad(key_id, version);
        let ct_and_tag = cipher
            .encrypt(
                &aes_gcm::aead::Nonce::<Aes256Gcm>::from(iv),
                Payload {
                    msg: plaintext.as_bytes(),
                    aad: &aad,
                },
            )
            .map_err(|_| VaultError::AuthenticationFailed)?;
        let wrapped_json = serde_json::to_vec(&wrapped).map_err(|_| {
            VaultError::InvalidPayload("Vault envelope header could not be serialised")
        })?;
        Ok(format!(
            "{ENVELOPE_PREFIX}:{key_id}:{version}:{}:{}:{}",
            STANDARD.encode(iv),
            STANDARD.encode(ct_and_tag),
            STANDARD.encode(wrapped_json)
        ))
    }

    /// Decrypt an envelope-encrypted payload with the provider that owns its wrapped DEK.
    pub fn decrypt_enveloped(
        &self,
        payload: &str,
        aad_ctx: VaultAadContext<'_>,
        provider: &dyn KeyProvider,
    ) -> Result<String, VaultError> {
        let parts: Vec<&str> = payload.split(':').collect();
        if parts.len() != 6 || parts[0] != ENVELOPE_PREFIX {
            return Err(VaultError::InvalidPayload(
                "Vault envelope payload must have 6 ':' parts",
            ));
        }
        let key_id = parts[1];
        assert_valid_key_id(key_id)?;
        let version: u32 = parts[2]
            .parse()
            .map_err(|_| VaultError::InvalidPayload("Vault envelope keyVersion invalid"))?;
        if version == 0 {
            return Err(VaultError::InvalidPayload(
                "Vault envelope keyVersion must be >= 1",
            ));
        }
        let iv: [u8; 12] = STANDARD
            .decode(parts[3])
            .map_err(|_| VaultError::InvalidPayload("Vault envelope iv invalid"))?
            .try_into()
            .map_err(|_| VaultError::CryptoLength)?;
        let ct_and_tag = STANDARD
            .decode(parts[4])
            .map_err(|_| VaultError::InvalidPayload("Vault envelope ciphertext invalid"))?;
        let wrapped_json = STANDARD
            .decode(parts[5])
            .map_err(|_| VaultError::InvalidPayload("Vault envelope header invalid"))?;
        let wrapped: WrappedDek = serde_json::from_slice(&wrapped_json)
            .map_err(|_| VaultError::InvalidPayload("Vault envelope header is not a WrappedDek"))?;
        if wrapped.provider_id != provider.provider_id() {
            return Err(VaultError::InvalidPayload(
                "Vault envelope was wrapped by a different key provider",
            ));
        }
        let dek = provider
            .unwrap_dek(&wrapped)
            .map_err(map_key_provider_error)?;
        let cipher = Aes256Gcm::new_from_slice(&dek[..]).map_err(|_| VaultError::CryptoLength)?;
        let aad = aad_ctx.format_aad(key_id, version);
        let pt = cipher
            .decrypt(
                &aes_gcm::aead::Nonce::<Aes256Gcm>::from(iv),
                Payload {
                    msg: &ct_and_tag,
                    aad: &aad,
                },
            )
            .map_err(|_| VaultError::AuthenticationFailed)?;
        String::from_utf8(pt).map_err(|_| VaultError::InvalidPlaintext)
    }

    /// Rewrap one ciphertext from v1 or an old v2 version into the active v2 version of
    /// `target_key_id`. Returns `None` when already on the active version.
    pub fn rewrap_if_needed(
        &self,
        payload: &str,
        target_key_id: &str,
        aad_ctx: VaultAadContext<'_>,
    ) -> Result<Option<String>, VaultError> {
        if !self.needs_rewrap(payload, target_key_id) {
            return Ok(None);
        }
        let plaintext = self.decrypt_any(payload, aad_ctx)?;
        let fresh = self.encrypt(&plaintext, target_key_id, aad_ctx)?;
        Ok(Some(fresh))
    }
}

/// Map a [`KeyProvider`] failure onto the Vault error vocabulary.
///
/// An unwrap failure is an authentication failure (do not leak whether the KEK or the ciphertext
/// was wrong); a missing version is reported as such.
fn map_key_provider_error(error: KeyProviderError) -> VaultError {
    match error {
        KeyProviderError::KeyVersionNotFound { key_id, version } => {
            VaultError::KeyNotFound(format!("{key_id}@v{version}"))
        }
        KeyProviderError::UnwrapFailed(_) => VaultError::AuthenticationFailed,
        KeyProviderError::WrapFailed(message) | KeyProviderError::InvalidConfiguration(message) => {
            VaultError::InvalidKmsKeys(message)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::EnvironmentKeyResolver;

    #[test]
    fn vault_v2_binds_row_column_and_rotates_from_v1() {
        let env = [(
            "KMS_MASTER_KEY".to_owned(),
            "test-master-key-with-plenty-of-entropy-123456".to_owned(),
        )]
        .into_iter()
        .collect();
        let legacy = Vault::new(EnvironmentKeyResolver::from_map(env));
        let v1_ct = legacy
            .encrypt_secret("secret-bank-iban", "payout")
            .expect("v1 encrypt");

        let mut ring = VersionedVaultKeyRing::default();
        ring.register_from_master(
            KEY_CLASS_PII_ENC,
            1,
            b"vault-v2-master-secret-v1-32bytes!",
            true,
        )
        .expect("v1 ring");
        let v2 = VaultV2::new(ring, Some(legacy));

        let ctx_row1 = VaultAadContext::new("merchants", "payout_bank_details_json", "row-1");
        let ctx_row2 = VaultAadContext::new("merchants", "payout_bank_details_json", "row-2");

        // Rewrap v1 -> v2
        let upgraded = v2
            .rewrap_if_needed(&v1_ct, KEY_CLASS_PII_ENC, ctx_row1)
            .expect("rewrap")
            .expect("should rewrap v1");
        assert!(upgraded.starts_with("v2:pii-enc:1:"));
        assert_eq!(
            v2.decrypt_any(&upgraded, ctx_row1).expect("row1 ok"),
            "secret-bank-iban"
        );
        // Swapping ciphertext to row-2 fails AEAD verification!
        assert!(matches!(
            v2.decrypt_v2(&upgraded, ctx_row2),
            Err(VaultError::AuthenticationFailed)
        ));
    }

    #[test]
    fn envelope_key_provider_wraps_the_dek_and_binds_the_row() {
        use crate::key_provider::LocalEnvelopeKeyProvider;

        let provider =
            LocalEnvelopeKeyProvider::from_master_key(b"envelope-test-master-key-32-bytes!");
        let mut ring = VersionedVaultKeyRing::default();
        ring.register_from_master(
            KEY_CLASS_GATEWAY_CREDENTIALS,
            1,
            b"vault-v2-master-secret-v1-32bytes!",
            true,
        )
        .expect("ring");
        let vault = VaultV2::<EnvironmentKeyResolver>::new(ring, None);

        let row1 = VaultAadContext::new("gateways", "auth_config_enc", "gateway-1");
        let row2 = VaultAadContext::new("gateways", "auth_config_enc", "gateway-2");
        let sealed = vault
            .encrypt_enveloped(
                "api-key-material",
                KEY_CLASS_GATEWAY_CREDENTIALS,
                row1,
                &provider,
            )
            .expect("envelope encrypt");
        assert!(sealed.starts_with("v2e:gateway-credentials:1:"));
        assert!(VaultV2::<EnvironmentKeyResolver>::is_enveloped(&sealed));
        assert!(!VaultV2::<EnvironmentKeyResolver>::is_enveloped(
            "v2enc:iv:tag:ct"
        ));
        assert!(vault.needs_rewrap("v2enc:iv:tag:ct", KEY_CLASS_GATEWAY_CREDENTIALS));
        assert_eq!(
            vault
                .decrypt_enveloped(&sealed, row1, &provider)
                .expect("envelope decrypt"),
            "api-key-material"
        );
        // The row binding is part of the AEAD, so a wrapped DEK cannot be moved to another row.
        assert!(matches!(
            vault.decrypt_enveloped(&sealed, row2, &provider),
            Err(VaultError::AuthenticationFailed)
        ));
        // A different provider (different KEK) cannot unwrap the DEK.
        let other = LocalEnvelopeKeyProvider::from_master_key(b"another-master-key-material-32b!");
        assert!(vault.decrypt_enveloped(&sealed, row1, &other).is_err());
    }
}
