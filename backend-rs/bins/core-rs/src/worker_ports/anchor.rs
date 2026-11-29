//! Audit-chain anchor signer (`VaultAnchorSigner`).
//!
//! Port of `AuditChainAnchorWorker.ts`'s `signer` (`Vault.sign`/`Vault.verifySignature`). The
//! message shape is owned by `pg_workers::compliance_workers::anchor_message`; this module only
//! supplies the process Vault and the default key id so the binary never constructs the signer
//! inline with a different environment source.
//!
//! The anchor lives in the core database and verifies the dedicated audit database. When no
//! dedicated audit database is configured the worker is not registered; the signer alone proves
//! nothing.

#![forbid(unsafe_code)]

use pg_crypto::vault::EnvironmentKeyResolver;
use pg_workers::compliance_workers::{
    anchor_message, AnchorMessageInput, AnchorSigner, VaultAnchorSigner, DEFAULT_ANCHOR_KEY_ID,
};
use pg_workers::runtime::WorkerError;

/// The default anchor key id (`AUDIT_ANCHOR_KEY_ID` fallback).
pub const ANCHOR_KEY_ID: &str = DEFAULT_ANCHOR_KEY_ID;

/// Builds the production signer from the process Vault (`KMS_KEYS_JSON`/`KMS_MASTER_KEY`).
#[must_use]
pub fn process_vault_signer() -> VaultAnchorSigner {
    VaultAnchorSigner::new(EnvironmentKeyResolver::from_process_env())
}

/// Signs the exact `audit-anchor/v1|seq|hash|rows` message.
///
/// # Errors
/// A missing key or an invalid key id.
pub async fn sign_anchor(
    signer: &dyn AnchorSigner,
    key_id: &str,
    last_seq_no: i64,
    last_row_hash: &str,
    rows_verified_total: i64,
) -> Result<String, WorkerError> {
    let message = anchor_message(AnchorMessageInput {
        last_seq_no: &last_seq_no.to_string(),
        last_row_hash,
        rows_verified_total: &rows_verified_total.to_string(),
    });
    signer.sign(&message, key_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn signer() -> VaultAnchorSigner {
        let key = pg_crypto::encode_output(&[9_u8; 32], pg_crypto::OutputEncoding::Base64);
        let mut env = BTreeMap::new();
        env.insert(
            "KMS_KEYS_JSON".to_owned(),
            format!(r#"{{"{ANCHOR_KEY_ID}":"{key}"}}"#),
        );
        VaultAnchorSigner::new(EnvironmentKeyResolver::from_map(env))
    }

    #[tokio::test]
    async fn the_signature_is_the_vault_hmac_of_the_anchor_message() {
        let signer = signer();
        let hash = "ab".repeat(32);
        let signature = sign_anchor(&signer, ANCHOR_KEY_ID, 42, &hash, 100)
            .await
            .expect("sign");
        let message = "audit-anchor/v1|42|".to_owned() + &hash + "|100";
        let expected = pg_crypto::Vault::new({
            let key = pg_crypto::encode_output(&[9_u8; 32], pg_crypto::OutputEncoding::Base64);
            let mut env = BTreeMap::new();
            env.insert(
                "KMS_KEYS_JSON".to_owned(),
                format!(r#"{{"{ANCHOR_KEY_ID}":"{key}"}}"#),
            );
            EnvironmentKeyResolver::from_map(env)
        })
        .sign(&message, ANCHOR_KEY_ID)
        .expect("hmac");
        assert_eq!(signature, expected);
        assert_eq!(signature.len(), 64);
        assert!(signature.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert!(signer
            .verify_signature(&message, &signature, ANCHOR_KEY_ID)
            .await
            .expect("verify"));
        assert!(!signer
            .verify_signature("audit-anchor/v1|43|x|1", &signature, ANCHOR_KEY_ID)
            .await
            .expect("verify"));
    }

    #[tokio::test]
    async fn a_missing_key_is_an_error_not_an_unsigned_anchor() {
        let signer = VaultAnchorSigner::new(EnvironmentKeyResolver::from_map(BTreeMap::new()));
        assert!(sign_anchor(&signer, ANCHOR_KEY_ID, 1, "00", 0)
            .await
            .is_err());
    }
}
