//! Cryptography contracts shared by every service.
//!
//! Ports: `core-back/engine/crypto/Vault.ts`, `core-back/engine/crypto/CryptoEngine.ts`,
//! `core-back/lib/webhooks/standardWebhooks.ts`, `core-back/lib/storageEngine/shardBalances.ts`
//! and the audit-anchor signing rules in chapter 2 §6/§11.
//!
//! Historical build note: hashing/HMAC/AES use the RustCrypto crates instead of `aws-lc-rs` because the
//! build image has no cmake or NASM. The wire formats and algorithms are unchanged.

#![forbid(unsafe_code)]

pub mod audit_anchor;
pub mod canonical;
pub mod digest;
pub mod fnv;
pub mod inbound_auth;
pub mod key_provider;
pub mod pii;
pub mod redact;
pub mod rsa_sign;
pub mod vault;
pub mod vault_v2;
pub mod webhooks;

pub use audit_anchor::{AuditChainAnchorRecord, WormObjectLockPayload};
pub use canonical::{
    canonicalize, canonicalize_with, CanonicalizationInput, CanonicalizationMode, CryptoAlgorithm,
    KeyEncoding, OutputEncoding,
};
pub use digest::{
    decode_base64_strict, decode_hex_strict, decode_key, encode_output, hkdf_sha256, hmac_sha256,
    hmac_sha512, sha256, sha256_hex, sha512, timing_safe_string_equal,
};
pub use fnv::fnv1a32_utf16;
pub use inbound_auth::{
    verify_inbound_callback, InboundAuthError, InboundCallbackInput, InboundSignaturePolicy,
    ReplayNonceWindow,
};
pub use key_provider::{
    DataKey, KeyProvider, KeyProviderError, LocalEnvelopeKeyProvider, WrappedDek,
};
pub use pii::{
    blind_index, normalize_card_alias, normalize_email, normalize_ip_canonical,
    normalize_phone_e164, normalize_pii, PiiFieldKind,
};
pub use redact::{looks_like_pan, redact_payload, redact_text, REDACTED_VALUE};
pub use rsa_sign::{rsa_sha256_sign, rsa_sha256_verify, RsaError};
pub use vault::{
    assert_valid_key_id, Vault, VaultError, VaultV2Settings, UNBOUND_AAD, VAULT_KEY_ID_REGEX,
    VAULT_V2_ACTIVE_VERSIONS_ENV, VAULT_V2_BOUND_AAD_ENABLED_ENV, VAULT_V2_WRITE_ENABLED_ENV,
};
pub use vault_v2::{
    VaultAadContext, VaultRewrapBatch, VaultV2, VaultV2Header, VersionedVaultKeyRing,
    ENVELOPE_PREFIX, KEY_CLASS_GATEWAY_CREDENTIALS, KEY_CLASS_PII_BLIND_INDEX, KEY_CLASS_PII_ENC,
    KEY_CLASS_WEBHOOK_SECRETS,
};
pub use webhooks::{
    sign_standard_webhook, standard_webhook_secret, verify_standard_webhook, WebhookSignatureError,
};
