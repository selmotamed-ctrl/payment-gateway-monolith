//! Environment keys introduced by the security-v2 finalization (E-SEC-01/02/03).
//!
//! This module is a small, code-owned catalogue so deploy tooling, documentation and tests can
//! enumerate the new keys without scraping the readers. It never reads values; `Env` remains the
//! single loader (`.env`, process environment, systemd credentials).

#![forbid(unsafe_code)]

/// `SESSION_SIGNING_V2_ENABLED`: switch session signing from HS256 to Ed25519/EdDSA.
pub const SESSION_SIGNING_V2_ENABLED: &str = "SESSION_SIGNING_V2_ENABLED";
/// `SESSION_SIGNING_ED25519_SEED`: 32-byte Ed25519 seed (hex or base64url). Secret.
pub const SESSION_SIGNING_ED25519_SEED: &str = "SESSION_SIGNING_ED25519_SEED";
/// `SESSION_SIGNING_KEY_ID`: optional explicit `kid`; derived from the key thumbprint otherwise.
pub const SESSION_SIGNING_KEY_ID: &str = "SESSION_SIGNING_KEY_ID";
/// `SESSION_REFRESH_TOKENS_ENABLED`: issue/rotate refresh-token families. Defaults to the signing
/// switch, so a v2 rollout gets rotation automatically.
pub const SESSION_REFRESH_TOKENS_ENABLED: &str = "SESSION_REFRESH_TOKENS_ENABLED";
/// `SESSION_REFRESH_TTL_SECONDS`: refresh-token lifetime (default 30 days).
pub const SESSION_REFRESH_TTL_SECONDS: &str = "SESSION_REFRESH_TTL_SECONDS";
/// `VAULT_V2_WRITE_ENABLED`: write `v2:` ciphertext instead of the legacy v1 format.
pub const VAULT_V2_WRITE_ENABLED: &str = "VAULT_V2_WRITE_ENABLED";
/// `VAULT_V2_ACTIVE_VERSIONS`: JSON object `{"keyId": version}` selecting active v2 versions.
pub const VAULT_V2_ACTIVE_VERSIONS: &str = "VAULT_V2_ACTIVE_VERSIONS";
/// `VAULT_V2_BOUND_AAD_ENABLED`: bind new v2 ciphertext to table/column/row AAD.
pub const VAULT_V2_BOUND_AAD_ENABLED: &str = "VAULT_V2_BOUND_AAD_ENABLED";

/// One new key and its deployment contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecurityEnvKey {
    pub key: &'static str,
    /// Documented value when the key is absent.
    pub default: &'static str,
    /// True when the value is key material and must never be logged or echoed.
    pub secret: bool,
    /// A key that must be present when [`SecurityEnvKey::key`] is `true`.
    pub required_when: Option<&'static str>,
}

/// Every security-v2 key, in documentation order.
pub const SECURITY_V2_ENV_KEYS: &[SecurityEnvKey] = &[
    SecurityEnvKey {
        key: SESSION_SIGNING_V2_ENABLED,
        default: "false",
        secret: false,
        required_when: None,
    },
    SecurityEnvKey {
        key: SESSION_SIGNING_ED25519_SEED,
        default: "(none)",
        secret: true,
        required_when: Some(SESSION_SIGNING_V2_ENABLED),
    },
    SecurityEnvKey {
        key: SESSION_SIGNING_KEY_ID,
        default: "derived ed25519-<thumbprint8>",
        secret: false,
        required_when: None,
    },
    SecurityEnvKey {
        key: SESSION_REFRESH_TOKENS_ENABLED,
        default: "value of SESSION_SIGNING_V2_ENABLED",
        secret: false,
        required_when: None,
    },
    SecurityEnvKey {
        key: SESSION_REFRESH_TTL_SECONDS,
        default: "2592000",
        secret: false,
        required_when: None,
    },
    SecurityEnvKey {
        key: VAULT_V2_WRITE_ENABLED,
        default: "false",
        secret: false,
        required_when: None,
    },
    SecurityEnvKey {
        key: VAULT_V2_ACTIVE_VERSIONS,
        default: "{} (every key version 1)",
        secret: false,
        required_when: None,
    },
    SecurityEnvKey {
        key: VAULT_V2_BOUND_AAD_ENABLED,
        default: "false",
        secret: false,
        required_when: None,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_names_unique_keys_and_marks_only_the_seed_secret() {
        let keys: Vec<&str> = SECURITY_V2_ENV_KEYS.iter().map(|spec| spec.key).collect();
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), keys.len(), "duplicate key in the catalogue");
        let secrets: Vec<&str> = SECURITY_V2_ENV_KEYS
            .iter()
            .filter(|spec| spec.secret)
            .map(|spec| spec.key)
            .collect();
        assert_eq!(secrets, vec![SESSION_SIGNING_ED25519_SEED]);
        assert_eq!(
            SECURITY_V2_ENV_KEYS
                .iter()
                .find(|spec| spec.key == SESSION_SIGNING_ED25519_SEED)
                .and_then(|spec| spec.required_when),
            Some(SESSION_SIGNING_V2_ENABLED)
        );
    }
}
