//! Asymmetric Ed25519 session tokens, JWKS, dual-accept verification, and session lifecycle v2
//! (E-SEC-01 & E-SEC-02).
//!
//! - `E-SEC-01`: Signs session JWTs using `EdDSA` (Ed25519) with a key identifier (`kid`) and
//!   publishes the verifying public keys as an RFC 8037 OKP JWKS document so edges verify tokens
//!   without holding any symmetric signing secret. [`SessionVerifier`] supports a dual-accept mode
//!   (`HS256` + `EdDSA`) for rolling cutover across existing 12-hour sessions.
//! - `E-SEC-02`: Pure lifecycle checks for idle timeout (default 30 min for staff), 12-hour
//!   absolute session ceiling, refresh-token rotation with reuse detection, optional device
//!   fingerprint hash validation, and "log out everywhere" cutoffs.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::sync::RwLock;

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::channel::{Audience, Channel, SESSION_ISSUER, SESSION_TTL_SECONDS};
use crate::error::AuthError;
use crate::session::{verify_session, SessionClaims, VerifiedSession};

/// Default staff idle timeout in seconds (30 minutes, E-SEC-02).
pub const DEFAULT_STAFF_IDLE_TIMEOUT_SECONDS: i64 = 1_800;

/// Default merchant idle timeout in seconds (60 minutes, E-SEC-02).
pub const DEFAULT_MERCHANT_IDLE_TIMEOUT_SECONDS: i64 = 3_600;

/// `SESSION_SIGNING_V2_ENABLED=true` switches session signing from HS256 to EdDSA and enables
/// dual-accept verification (`E-SEC-01`).
pub const SESSION_SIGNING_V2_ENABLED_ENV: &str = "SESSION_SIGNING_V2_ENABLED";
/// 32-byte Ed25519 seed, hex or base64url (`SESSION_SIGNING_ED25519_SEED`).
pub const SESSION_SIGNING_ED25519_SEED_ENV: &str = "SESSION_SIGNING_ED25519_SEED";
/// Optional explicit Live-plane seed override (`SESSION_SIGNING_ED25519_SEED_LIVE`). When absent
/// the Live plane keeps using `SESSION_SIGNING_ED25519_SEED` so existing keys remain valid.
pub const SESSION_SIGNING_ED25519_SEED_LIVE_ENV: &str = "SESSION_SIGNING_ED25519_SEED_LIVE";
/// Optional explicit Sandbox-plane seed (`SESSION_SIGNING_ED25519_SEED_SANDBOX`). When absent the
/// Sandbox plane derives a domain-separated seed from `SESSION_SIGNING_ED25519_SEED`, so Sandbox
/// tokens never verify on Live even when the base seed is shared (`P3-T02`, AD-12).
pub const SESSION_SIGNING_ED25519_SEED_SANDBOX_ENV: &str = "SESSION_SIGNING_ED25519_SEED_SANDBOX";
/// Optional explicit `kid`; derived from the public key SHA-256 thumbprint when absent.
pub const SESSION_SIGNING_KEY_ID_ENV: &str = "SESSION_SIGNING_KEY_ID";
/// Independent switch for refresh-token families. Defaults to the value of
/// [`SESSION_SIGNING_V2_ENABLED_ENV`] so a v2 rollout gets rotation automatically.
pub const SESSION_REFRESH_TOKENS_ENABLED_ENV: &str = "SESSION_REFRESH_TOKENS_ENABLED";
/// Refresh-token lifetime in seconds (`SESSION_REFRESH_TTL_SECONDS`, default 30 days).
pub const SESSION_REFRESH_TTL_SECONDS_ENV: &str = "SESSION_REFRESH_TTL_SECONDS";
/// Default refresh-token lifetime (30 days).
pub const DEFAULT_REFRESH_TTL_SECONDS: i64 = 30 * 24 * 60 * 60;
/// Prefix of every opaque refresh token.
pub const REFRESH_TOKEN_PREFIX: &str = "rt_";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JwtHeader<'a> {
    alg: &'a str,
    typ: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    kid: Option<&'a str>,
}

#[derive(Debug, Clone, Deserialize)]
struct DecodedHeader {
    alg: String,
    #[serde(default)]
    kid: Option<String>,
}

/// Asymmetric Ed25519 session signing keypair (held only by `core-rs`, E-SEC-01).
#[derive(Clone)]
pub struct Ed25519SessionKeyPair {
    kid: String,
    signing_key: SigningKey,
}

impl fmt::Debug for Ed25519SessionKeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ed25519SessionKeyPair")
            .field("kid", &self.kid)
            .finish_non_exhaustive()
    }
}

impl Ed25519SessionKeyPair {
    /// Generate a fresh random Ed25519 signing keypair using OS CSPRNG.
    #[must_use]
    pub fn generate(kid: Option<String>) -> Self {
        let mut seed = [0_u8; 32];
        rand::rng().fill_bytes(&mut seed);
        Self::from_seed_bytes(seed, kid)
    }

    /// Construct from a 32-byte Ed25519 private seed, deriving a deterministic SHA-256 `kid` if
    /// none is supplied.
    #[must_use]
    pub fn from_seed_bytes(seed: [u8; 32], kid: Option<String>) -> Self {
        let signing_key = SigningKey::from_bytes(&seed);
        let derived_kid = kid.unwrap_or_else(|| thumbprint_kid(&signing_key.verifying_key()));
        Self {
            kid: derived_kid,
            signing_key,
        }
    }

    /// Parse a base64, base64url or hex 32-byte seed string from systemd credentials/env.
    pub fn parse_seed(raw: &str, kid: Option<String>) -> Result<Self, AuthError> {
        let trimmed = raw.trim();
        let bytes = if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            decode_hex_32(trimmed)
        } else {
            URL_SAFE_NO_PAD
                .decode(trimmed)
                .ok()
                .and_then(|v| <[u8; 32]>::try_from(v).ok())
                .or_else(|| {
                    STANDARD
                        .decode(trimmed)
                        .ok()
                        .and_then(|v| <[u8; 32]>::try_from(v).ok())
                })
        };
        let Some(seed) = bytes else {
            return Err(AuthError::new(
                500,
                "SESSION_KEY_INVALID",
                "Ed25519 session signing key must be 32 raw bytes (base64, base64url or hex)",
            ));
        };
        Ok(Self::from_seed_bytes(seed, kid))
    }

    #[must_use]
    pub fn kid(&self) -> &str {
        &self.kid
    }

    #[must_use]
    pub fn verifying_key(&self) -> VerifyingKey {
        self.signing_key.verifying_key()
    }

    /// Public RFC 8037 OKP JWK representation safe for sharing with edges.
    #[must_use]
    pub fn to_jwk(&self) -> OkpJwk {
        OkpJwk {
            kty: "OKP".to_owned(),
            crv: "Ed25519".to_owned(),
            alg: "EdDSA".to_owned(),
            use_field: "sig".to_owned(),
            kid: self.kid.clone(),
            x: URL_SAFE_NO_PAD.encode(self.signing_key.verifying_key().to_bytes()),
        }
    }
}

/// Public Ed25519 JSON Web Key (RFC 8037 OKP format).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OkpJwk {
    pub kty: String,
    pub crv: String,
    pub alg: String,
    #[serde(rename = "use")]
    pub use_field: String,
    pub kid: String,
    pub x: String,
}

impl OkpJwk {
    pub fn decode_verifying_key(&self) -> Result<VerifyingKey, AuthError> {
        if self.kty != "OKP" || self.crv != "Ed25519" {
            return Err(AuthError::session_invalid());
        }
        let decoded = URL_SAFE_NO_PAD
            .decode(&self.x)
            .map_err(|_| AuthError::session_invalid())?;
        let raw: [u8; 32] = decoded
            .try_into()
            .map_err(|_| AuthError::session_invalid())?;
        VerifyingKey::from_bytes(&raw).map_err(|_| AuthError::session_invalid())
    }
}

/// Public JWKS document published by core and cached by edges (`E-SEC-01`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct JsonWebKeySet {
    pub keys: Vec<OkpJwk>,
}

impl JsonWebKeySet {
    #[must_use]
    pub fn from_pairs(pairs: &[Ed25519SessionKeyPair]) -> Self {
        Self {
            keys: pairs.iter().map(Ed25519SessionKeyPair::to_jwk).collect(),
        }
    }

    #[must_use]
    pub fn find_by_kid(&self, kid: &str) -> Option<&OkpJwk> {
        self.keys.iter().find(|k| k.kid == kid)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

/// Resolved `SESSION_SIGNING_*` / `SESSION_REFRESH_*` configuration (`E-SEC-01`, `E-SEC-02`).
///
/// The seed is held privately and never rendered by [`fmt::Debug`]; the derived keypair only
/// exists in [`SessionSigningSettings::load_keypair`].
#[derive(Clone, PartialEq, Eq)]
pub struct SessionSigningSettings {
    eddsa_enabled: bool,
    refresh_tokens_enabled: bool,
    refresh_ttl_seconds: i64,
    seed: Option<String>,
    key_id: Option<String>,
}

impl fmt::Debug for SessionSigningSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionSigningSettings")
            .field("eddsa_enabled", &self.eddsa_enabled)
            .field("refresh_tokens_enabled", &self.refresh_tokens_enabled)
            .field("refresh_ttl_seconds", &self.refresh_ttl_seconds)
            .field("has_seed", &self.seed.is_some())
            .field("key_id", &self.key_id)
            .finish()
    }
}

impl Default for SessionSigningSettings {
    fn default() -> Self {
        Self {
            eddsa_enabled: false,
            refresh_tokens_enabled: false,
            refresh_ttl_seconds: DEFAULT_REFRESH_TTL_SECONDS,
            seed: None,
            key_id: None,
        }
    }
}

impl SessionSigningSettings {
    /// Read the process environment (including systemd `$CREDENTIALS_DIRECTORY/<KEY>` files for the
    /// seed, like every other secret).
    #[must_use]
    pub fn from_process_env() -> Self {
        let mut values = BTreeMap::new();
        for key in [
            SESSION_SIGNING_V2_ENABLED_ENV,
            SESSION_SIGNING_ED25519_SEED_ENV,
            SESSION_SIGNING_KEY_ID_ENV,
            SESSION_REFRESH_TOKENS_ENABLED_ENV,
            SESSION_REFRESH_TTL_SECONDS_ENV,
        ] {
            let value = credential_or_env(key);
            if let Some(value) = value {
                values.insert(key.to_owned(), value);
            }
        }
        Self::from_map(&values)
    }

    /// Build from an explicit map (tests and embedders).
    #[must_use]
    pub fn from_map(values: &BTreeMap<String, String>) -> Self {
        let eddsa_enabled = values
            .get(SESSION_SIGNING_V2_ENABLED_ENV)
            .is_some_and(|value| env_flag(value));
        let refresh_tokens_enabled = values
            .get(SESSION_REFRESH_TOKENS_ENABLED_ENV)
            .map_or(eddsa_enabled, |value| env_flag(value));
        let refresh_ttl_seconds = values
            .get(SESSION_REFRESH_TTL_SECONDS_ENV)
            .and_then(|value| value.trim().parse::<i64>().ok())
            .filter(|seconds| *seconds > 0)
            .unwrap_or(DEFAULT_REFRESH_TTL_SECONDS);
        let seed = values
            .get(SESSION_SIGNING_ED25519_SEED_ENV)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let key_id = values
            .get(SESSION_SIGNING_KEY_ID_ENV)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        Self {
            eddsa_enabled,
            refresh_tokens_enabled,
            refresh_ttl_seconds,
            seed,
            key_id,
        }
    }

    #[must_use]
    pub fn eddsa_enabled(&self) -> bool {
        self.eddsa_enabled
    }

    #[must_use]
    pub fn refresh_tokens_enabled(&self) -> bool {
        self.refresh_tokens_enabled
    }

    #[must_use]
    pub fn refresh_ttl_seconds(&self) -> i64 {
        self.refresh_ttl_seconds
    }

    #[must_use]
    pub fn has_seed(&self) -> bool {
        self.seed.is_some()
    }

    /// Derive the plane-scoped seed for `plane` (`LIVE` / `SANDBOX`).
    ///
    /// Live keeps the configured base seed (or `SESSION_SIGNING_ED25519_SEED_LIVE`). Sandbox uses
    /// `SESSION_SIGNING_ED25519_SEED_SANDBOX` when supplied, otherwise a SHA-256 domain-separated
    /// derivation from the base seed. A Sandbox core therefore cannot mint an EdDSA token Live
    /// accepts, and a compromised Sandbox configuration does not hand over the Live signing key.
    ///
    /// # Errors
    /// `SESSION_SIGNING_KEY_MISSING` when EdDSA is enabled without any seed.
    pub fn plane_seed(
        values: &BTreeMap<String, String>,
        plane: &str,
    ) -> Result<Option<String>, AuthError> {
        let eddsa_enabled = values
            .get(SESSION_SIGNING_V2_ENABLED_ENV)
            .is_some_and(|value| env_flag(value));
        let read = |key: &str| {
            values
                .get(key)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let base = read(SESSION_SIGNING_ED25519_SEED_ENV);
        if plane.eq_ignore_ascii_case("SANDBOX") {
            if let Some(explicit) = read(SESSION_SIGNING_ED25519_SEED_SANDBOX_ENV) {
                return Ok(Some(explicit));
            }
            if let Some(base) = base {
                return Ok(Some(plane_scoped_seed(&base, "SANDBOX")));
            }
            if eddsa_enabled {
                return Err(AuthError::new(
                    500,
                    "SESSION_SIGNING_KEY_MISSING",
                    "SESSION_SIGNING_V2_ENABLED requires SESSION_SIGNING_ED25519_SEED_SANDBOX or SESSION_SIGNING_ED25519_SEED",
                ));
            }
            return Ok(None);
        }
        if let Some(explicit) = read(SESSION_SIGNING_ED25519_SEED_LIVE_ENV) {
            return Ok(Some(explicit));
        }
        if let Some(base) = base {
            return Ok(Some(base));
        }
        if eddsa_enabled {
            return Err(AuthError::new(
                500,
                "SESSION_SIGNING_KEY_MISSING",
                "SESSION_SIGNING_V2_ENABLED requires SESSION_SIGNING_ED25519_SEED",
            ));
        }
        Ok(None)
    }

    /// Load the plane-scoped signing keypair (`plane`: `LIVE` / `SANDBOX`).
    ///
    /// Returns `Ok(None)` when EdDSA signing is off; a missing or malformed seed while the switch
    /// is on is an error (the process must not silently fall back to a keyless or symmetric-only
    /// posture).
    pub fn load_keypair_for_plane(
        &self,
        values: &BTreeMap<String, String>,
        plane: &str,
    ) -> Result<Option<Ed25519SessionKeyPair>, AuthError> {
        if !self.eddsa_enabled {
            return Ok(None);
        }
        let seed = Self::plane_seed(values, plane)?.ok_or_else(|| {
            AuthError::new(
                500,
                "SESSION_SIGNING_KEY_MISSING",
                "SESSION_SIGNING_V2_ENABLED requires a session Ed25519 seed",
            )
        })?;
        Ed25519SessionKeyPair::parse_seed(&seed, self.key_id.clone()).map(Some)
    }

    /// Load the signing keypair. Returns `Ok(None)` when EdDSA signing is off; a missing or
    /// malformed seed while the switch is on is an error (the process must not silently fall back
    /// to a keyless or symmetric-only posture).
    pub fn load_keypair(&self) -> Result<Option<Ed25519SessionKeyPair>, AuthError> {
        if !self.eddsa_enabled {
            return Ok(None);
        }
        let seed = self.seed.as_deref().ok_or_else(|| {
            AuthError::new(
                500,
                "SESSION_SIGNING_KEY_MISSING",
                "SESSION_SIGNING_V2_ENABLED requires SESSION_SIGNING_ED25519_SEED",
            )
        })?;
        Ed25519SessionKeyPair::parse_seed(seed, self.key_id.clone()).map(Some)
    }
}

fn credential_or_env(key: &str) -> Option<String> {
    if let Some(directory) = std::env::var_os("CREDENTIALS_DIRECTORY") {
        if let Ok(text) = std::fs::read_to_string(Path::new(&directory).join(key)) {
            let trimmed = text.trim().to_owned();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn env_flag(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "on"
    )
}

/// The only keypair this process signs with plus the verifier key set it publishes/caches.
///
/// The DB registration and persistence live in the process (`session_signing_keys`); this type is
/// pure so the domain crate can be tested without a database.
pub struct SessionKeyManager {
    keypair: Ed25519SessionKeyPair,
    jwks: RwLock<JsonWebKeySet>,
}

impl fmt::Debug for SessionKeyManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionKeyManager")
            .field("kid", &self.keypair.kid())
            .field("jwks_keys", &self.jwks().keys.len())
            .finish()
    }
}

impl SessionKeyManager {
    #[must_use]
    pub fn new(keypair: Ed25519SessionKeyPair) -> Self {
        let jwks = JsonWebKeySet::from_pairs(std::slice::from_ref(&keypair));
        Self {
            keypair,
            jwks: RwLock::new(jwks),
        }
    }

    #[must_use]
    pub fn keypair(&self) -> &Ed25519SessionKeyPair {
        &self.keypair
    }

    #[must_use]
    pub fn current_jwk(&self) -> OkpJwk {
        self.keypair.to_jwk()
    }

    /// The cached JWKS: this process's public key followed by every other active key (`kid`
    /// distinct). Older keys stay published during the overlap window so pre-rotation tokens keep
    /// verifying (E-SEC-01).
    #[must_use]
    pub fn jwks(&self) -> JsonWebKeySet {
        self.jwks
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    /// Merge the keys loaded from `session_signing_keys` into the cache. This process's own JWK is
    /// always present first, even when the DB read is stale or unavailable.
    pub fn merge_public_jwks(&self, mut extra: JsonWebKeySet) {
        let own = self.keypair.to_jwk();
        extra.keys.retain(|key| key.kid != own.kid);
        let mut merged = vec![own];
        merged.extend(extra.keys);
        *self
            .jwks
            .write()
            .unwrap_or_else(|poison| poison.into_inner()) = JsonWebKeySet { keys: merged };
    }
}

/// The `alg` of a compact JWT header (`HS256`, `EdDSA`, …), without verifying it.
///
/// Callers use it to choose the verification path before trusting any claim.
pub fn session_algorithm(token: &str) -> Result<String, AuthError> {
    peek_alg(token)
}

/// Create a fresh opaque refresh token for a family: `rt_<familyUuid>_<base64url(32 random bytes)>`.
#[must_use]
pub fn generate_refresh_token(family_id: &str) -> String {
    format!(
        "{REFRESH_TOKEN_PREFIX}{family_id}_{}",
        URL_SAFE_NO_PAD.encode(crate::api_token::random_bytes())
    )
}

/// Derive a plane-scoped Ed25519 seed from the shared base seed (`SHA-256` hex). Domain
/// separation guarantees equality of base seeds never means equality of Live and Sandbox keys.
#[must_use]
pub fn plane_scoped_seed(base_seed: &str, plane: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"payment-gateway-session-signing-plane-v1|");
    hasher.update(plane.as_bytes());
    hasher.update(b"|");
    hasher.update(base_seed.trim().as_bytes());
    hex_encode(&hasher.finalize())
}

/// The family id carried by a refresh token. The token itself is never trusted for anything else.
pub fn parse_refresh_token(token: &str) -> Result<Uuid, AuthError> {
    let rest = token
        .trim()
        .strip_prefix(REFRESH_TOKEN_PREFIX)
        .ok_or_else(AuthError::refresh_token_invalid)?;
    let (family, secret) = rest
        .split_once('_')
        .ok_or_else(AuthError::refresh_token_invalid)?;
    if secret.len() < 22
        || !secret
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(AuthError::refresh_token_invalid());
    }
    Uuid::parse_str(family).map_err(|_| AuthError::refresh_token_invalid())
}

/// The value stored in `refresh_token_families.active_token_id` / `retired_token_ids`: a SHA-256
/// hex digest of the whole token, so a database reader never holds a usable refresh credential.
#[must_use]
pub fn hash_refresh_token(token: &str) -> String {
    hex_encode(&Sha256::digest(token.trim().as_bytes()))
}

/// Absolute-lifetime and revocation check derived from the claims alone (`E-SEC-02`).
///
/// The session JWT carries no server-side "last activity" claim, so `last_activity_at` is
/// supplied by the caller; `None` disables the idle check (absolute lifetime and
/// `sessionsInvalidBefore` still apply).
pub fn check_session_liveness_for_claims(
    now: DateTime<Utc>,
    claims: &SessionClaims,
    sessions_invalid_before: Option<DateTime<Utc>>,
    last_activity_at: Option<DateTime<Utc>>,
    policy: SessionLifecyclePolicy,
) -> Result<(), AuthError> {
    let issued_at = claims
        .issued_at_millis()
        .and_then(|millis| i64::try_from(millis).ok())
        .and_then(DateTime::<Utc>::from_timestamp_millis)
        .or_else(|| {
            claims
                .iat
                .and_then(|seconds| DateTime::<Utc>::from_timestamp(seconds, 0))
        })
        .ok_or_else(AuthError::session_invalid)?;
    let activity = last_activity_at.unwrap_or(now);
    if last_activity_at.is_none() {
        // No activity clock: evaluate the absolute and revocation rules only.
        let mut policy = policy;
        policy.idle_timeout_seconds = i64::MAX;
        return check_session_liveness(
            now,
            issued_at,
            activity,
            sessions_invalid_before,
            None,
            None,
            policy,
        );
    }
    check_session_liveness(
        now,
        issued_at,
        activity,
        sessions_invalid_before,
        None,
        None,
        policy,
    )
}

/// Sign `claims` as an `EdDSA` compact JWT with `kid` in the JOSE header (`E-SEC-01`).
pub fn sign_session_eddsa(
    claims: &SessionClaims,
    keypair: &Ed25519SessionKeyPair,
) -> Result<String, AuthError> {
    if claims.aud.is_none() || claims.iss.is_none() {
        return Err(AuthError::new(
            500,
            crate::session::SESSION_SIGNING_FAILED,
            "Session claims must set issuer and audience before signing",
        ));
    }
    let header = JwtHeader {
        alg: "EdDSA",
        typ: "JWT",
        kid: Some(keypair.kid()),
    };
    let header_json = serde_json::to_vec(&header).map_err(|_| AuthError::session_invalid())?;
    let payload_json = serde_json::to_vec(claims).map_err(|_| AuthError::session_invalid())?;
    let signing_input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header_json),
        URL_SAFE_NO_PAD.encode(payload_json)
    );
    let sig: Signature = keypair.signing_key.sign(signing_input.as_bytes());
    Ok(format!(
        "{signing_input}.{}",
        URL_SAFE_NO_PAD.encode(sig.to_bytes())
    ))
}

/// Verify an `EdDSA` session JWT against the published JWKS without holding private keys.
pub fn verify_session_eddsa(
    token: &str,
    jwks: &JsonWebKeySet,
    expected_audience: Option<Audience>,
    now: DateTime<Utc>,
    sessions_invalid_before: Option<DateTime<Utc>>,
) -> Result<VerifiedSession, AuthError> {
    let mut segments = token.split('.');
    let Some(header_b64) = segments.next() else {
        return Err(AuthError::session_invalid());
    };
    let Some(payload_b64) = segments.next() else {
        return Err(AuthError::session_invalid());
    };
    let Some(sig_b64) = segments.next() else {
        return Err(AuthError::session_invalid());
    };
    if segments.next().is_some() {
        return Err(AuthError::session_invalid());
    }

    let header_bytes = URL_SAFE_NO_PAD
        .decode(header_b64)
        .map_err(|_| AuthError::session_invalid())?;
    let header: DecodedHeader =
        serde_json::from_slice(&header_bytes).map_err(|_| AuthError::session_invalid())?;
    if header.alg != "EdDSA" {
        return Err(AuthError::session_invalid());
    }

    let sig_bytes = URL_SAFE_NO_PAD
        .decode(sig_b64)
        .map_err(|_| AuthError::session_invalid())?;
    let signature = Signature::from_slice(&sig_bytes).map_err(|_| AuthError::session_invalid())?;
    let signing_input = format!("{header_b64}.{payload_b64}");

    let verified = match header.kid.as_deref() {
        Some(kid) => {
            let jwk = jwks
                .find_by_kid(kid)
                .ok_or_else(AuthError::session_invalid)?;
            let vk = jwk.decode_verifying_key()?;
            vk.verify(signing_input.as_bytes(), &signature).is_ok()
        }
        None => jwks.keys.iter().any(|jwk| {
            jwk.decode_verifying_key()
                .map(|vk| vk.verify(signing_input.as_bytes(), &signature).is_ok())
                .unwrap_or(false)
        }),
    };
    if !verified {
        return Err(AuthError::session_invalid());
    }

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| AuthError::session_invalid())?;
    let claims: SessionClaims =
        serde_json::from_slice(&payload_bytes).map_err(|_| AuthError::session_invalid())?;
    // `verify_session` enforces the issuer through `jsonwebtoken`'s validation; the EdDSA path
    // verifies the signature itself, so the issuer must be checked explicitly (E-SEC-01).
    if claims.iss.as_deref() != Some(SESSION_ISSUER) {
        return Err(AuthError::session_invalid());
    }
    claims.validate(expected_audience, now, sessions_invalid_before)?;
    Ok(VerifiedSession {
        channel: claims.channel(),
        claims,
    })
}

/// Rollout verification mode (`E-SEC-01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SessionVerifyMode {
    Hs256Only,
    DualAccept,
    EdDsaOnly,
}

/// Configurable session token verifier supporting HS256 -> EdDSA rollout (`E-SEC-01`).
#[derive(Clone)]
pub struct SessionVerifier {
    mode: SessionVerifyMode,
    hs256_master_key: Option<String>,
    jwks: JsonWebKeySet,
}

impl fmt::Debug for SessionVerifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionVerifier")
            .field("mode", &self.mode)
            .field("has_hs256", &self.hs256_master_key.is_some())
            .field("jwks_keys", &self.jwks.keys.len())
            .finish()
    }
}

impl SessionVerifier {
    #[must_use]
    pub fn new(
        mode: SessionVerifyMode,
        hs256_master_key: Option<String>,
        jwks: JsonWebKeySet,
    ) -> Self {
        Self {
            mode,
            hs256_master_key,
            jwks,
        }
    }

    #[must_use]
    pub fn dual_accept(hs256_master_key: impl Into<String>, jwks: JsonWebKeySet) -> Self {
        Self::new(
            SessionVerifyMode::DualAccept,
            Some(hs256_master_key.into()),
            jwks,
        )
    }

    #[must_use]
    pub fn eddsa_only(jwks: JsonWebKeySet) -> Self {
        Self::new(SessionVerifyMode::EdDsaOnly, None, jwks)
    }

    pub fn verify(
        &self,
        token: &str,
        expected_audience: Option<Audience>,
        now: DateTime<Utc>,
        sessions_invalid_before: Option<DateTime<Utc>>,
    ) -> Result<VerifiedSession, AuthError> {
        let alg = peek_alg(token)?;
        match (self.mode, alg.as_str()) {
            (SessionVerifyMode::EdDsaOnly | SessionVerifyMode::DualAccept, "EdDSA") => {
                verify_session_eddsa(
                    token,
                    &self.jwks,
                    expected_audience,
                    now,
                    sessions_invalid_before,
                )
            }
            (SessionVerifyMode::Hs256Only | SessionVerifyMode::DualAccept, "HS256") => {
                let master_key = self
                    .hs256_master_key
                    .as_deref()
                    .ok_or_else(AuthError::session_invalid)?;
                let verified = verify_session(token, master_key, expected_audience, now)?;
                verified
                    .claims
                    .validate(expected_audience, now, sessions_invalid_before)?;
                Ok(verified)
            }
            _ => Err(AuthError::session_invalid()),
        }
    }
}

/// Session lifecycle policy (`E-SEC-02`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionLifecyclePolicy {
    pub idle_timeout_seconds: i64,
    pub absolute_lifetime_seconds: i64,
    pub require_device_binding: bool,
}

impl SessionLifecyclePolicy {
    #[must_use]
    pub fn for_channel(channel: Channel) -> Self {
        match channel {
            Channel::Admin => Self {
                idle_timeout_seconds: DEFAULT_STAFF_IDLE_TIMEOUT_SECONDS,
                absolute_lifetime_seconds: SESSION_TTL_SECONDS,
                require_device_binding: false,
            },
            Channel::Merchant | Channel::Checkout | Channel::Sandbox => Self {
                idle_timeout_seconds: DEFAULT_MERCHANT_IDLE_TIMEOUT_SECONDS,
                absolute_lifetime_seconds: SESSION_TTL_SECONDS,
                require_device_binding: false,
            },
        }
    }
}

/// Evaluate idle timeout, absolute lifetime cap, device binding, and logout-everywhere cutoffs
/// (`E-SEC-02`).
pub fn check_session_liveness(
    now: DateTime<Utc>,
    issued_at: DateTime<Utc>,
    last_activity_at: DateTime<Utc>,
    sessions_invalid_before: Option<DateTime<Utc>>,
    expected_device_hash: Option<&str>,
    presented_device_hash: Option<&str>,
    policy: SessionLifecyclePolicy,
) -> Result<(), AuthError> {
    if let Some(cutoff) = sessions_invalid_before {
        if issued_at <= cutoff {
            return Err(AuthError::session_revoked(
                "The session was invalidated by a security action",
            ));
        }
    }
    if (now - issued_at).num_seconds() >= policy.absolute_lifetime_seconds {
        return Err(AuthError::session_invalid());
    }
    if (now - last_activity_at).num_seconds() > policy.idle_timeout_seconds {
        return Err(AuthError::session_invalid());
    }
    if policy.require_device_binding {
        match (expected_device_hash, presented_device_hash) {
            (Some(a), Some(b))
                if pg_crypto::timing_safe_string_equal(a.as_bytes(), b.as_bytes()) => {}
            _ => return Err(AuthError::session_invalid()),
        }
    }
    Ok(())
}

/// Hash user-agent + stable client signal for optional session device binding (`E-SEC-02`).
#[must_use]
pub fn device_fingerprint_hash(user_agent: &str, client_ip_prefix: &str, pepper: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(pepper);
    hasher.update(b"|");
    hasher.update(user_agent.trim().as_bytes());
    hasher.update(b"|");
    hasher.update(client_ip_prefix.trim().as_bytes());
    hex_encode(&hasher.finalize())
}

/// Refresh-token family state supporting rotation and automatic reuse detection (`E-SEC-02`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RefreshFamilyState {
    pub family_id: String,
    pub user_id: String,
    pub active_token_id: String,
    pub retired_token_ids: BTreeSet<String>,
    pub revoked: bool,
    pub device_hash: Option<String>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshRotationOutcome {
    Rotated {
        previous_token_id: String,
        new_token_id: String,
    },
    /// Token replay detected: caller must persist `state.revoked = true` and invalidate sessions.
    ReuseDetectedRevokedFamily,
}

impl RefreshFamilyState {
    #[must_use]
    pub fn start(
        family_id: impl Into<String>,
        user_id: impl Into<String>,
        initial_token_id: impl Into<String>,
        device_hash: Option<String>,
        expires_at: DateTime<Utc>,
    ) -> Self {
        Self {
            family_id: family_id.into(),
            user_id: user_id.into(),
            active_token_id: initial_token_id.into(),
            retired_token_ids: BTreeSet::new(),
            revoked: false,
            device_hash,
            expires_at,
        }
    }

    /// Rotate an active refresh token to `next_token_id`. Presenting a retired token revokes the
    /// entire token family immediately (`ReuseDetectedRevokedFamily`).
    pub fn rotate(
        &mut self,
        presented_token_id: &str,
        next_token_id: impl Into<String>,
        presented_device_hash: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<RefreshRotationOutcome, AuthError> {
        if self.revoked || now >= self.expires_at {
            return Err(AuthError::session_revoked(
                "The refresh session was revoked",
            ));
        }
        if let Some(expected) = self.device_hash.as_deref() {
            if presented_device_hash.is_none_or(|p| {
                !pg_crypto::timing_safe_string_equal(expected.as_bytes(), p.as_bytes())
            }) {
                self.revoked = true;
                return Err(AuthError::session_revoked(
                    "Device binding mismatch revoked the refresh session",
                ));
            }
        }
        if self.retired_token_ids.contains(presented_token_id) {
            self.revoked = true;
            return Ok(RefreshRotationOutcome::ReuseDetectedRevokedFamily);
        }
        if presented_token_id != self.active_token_id {
            return Err(AuthError::session_invalid());
        }
        let previous = std::mem::replace(&mut self.active_token_id, next_token_id.into());
        self.retired_token_ids.insert(previous.clone());
        Ok(RefreshRotationOutcome::Rotated {
            previous_token_id: previous,
            new_token_id: self.active_token_id.clone(),
        })
    }

    /// "Log out everywhere": mark family revoked.
    pub fn revoke_family(&mut self) {
        self.revoked = true;
    }
}

/// Optional in-memory registry useful for testing/coordination alongside DB session tables.
#[derive(Debug, Default)]
pub struct SessionRotationStore {
    families: BTreeMap<String, RefreshFamilyState>,
}

impl SessionRotationStore {
    pub fn insert(&mut self, state: RefreshFamilyState) {
        self.families.insert(state.family_id.clone(), state);
    }

    pub fn revoke_all_for_user(&mut self, user_id: &str) -> usize {
        let mut count = 0;
        for state in self.families.values_mut() {
            if state.user_id == user_id && !state.revoked {
                state.revoke_family();
                count += 1;
            }
        }
        count
    }
}

fn peek_alg(token: &str) -> Result<String, AuthError> {
    let header_b64 = token
        .split('.')
        .next()
        .ok_or_else(AuthError::session_invalid)?;
    let header_bytes = URL_SAFE_NO_PAD
        .decode(header_b64)
        .map_err(|_| AuthError::session_invalid())?;
    let header: DecodedHeader =
        serde_json::from_slice(&header_bytes).map_err(|_| AuthError::session_invalid())?;
    Ok(header.alg)
}

fn thumbprint_kid(vk: &VerifyingKey) -> String {
    let digest = Sha256::digest(vk.to_bytes());
    format!("ed25519-{}", hex_encode(&digest[..8]))
}

fn decode_hex_32(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0_u8; 32];
    for (idx, chunk) in hex.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let s = std::str::from_utf8(chunk).ok()?;
        out[idx] = u8::from_str_radix(s, 16).ok()?;
    }
    Some(out)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;
    use crate::session::sign_session_at;

    fn sample_claims(now: DateTime<Utc>) -> SessionClaims {
        let mut claims = SessionClaims::new("user-1", "COMPLIANCE")
            .with_authorities(["merchant:read"])
            .with_mfa(true)
            .with_channel(Channel::Admin)
            .expect("admin channel");
        claims.iat = Some(now.timestamp());
        claims.exp = Some(now.timestamp() + SESSION_TTL_SECONDS);
        claims.jti = Some("jti-1".to_owned());
        claims
    }

    #[test]
    fn eddsa_sign_and_jwks_verify_with_key_rotation_and_dual_accept() {
        let now = Utc::now();
        let claims = sample_claims(now);
        let kp1 = Ed25519SessionKeyPair::generate(Some("key-2026-q4".to_owned()));
        let kp2 = Ed25519SessionKeyPair::generate(Some("key-2027-q1".to_owned()));
        let jwks = JsonWebKeySet::from_pairs(&[kp1.clone(), kp2.clone()]);

        let ed_token = sign_session_eddsa(&claims, &kp1).expect("eddsa sign");
        let master = "test-master-key-at-least-32-chars-long";
        let hs_token = sign_session_at(&claims, master, now).expect("hs sign");

        let dual = SessionVerifier::dual_accept(master, jwks.clone());
        let v_ed = dual
            .verify(&ed_token, Some(Audience::ADMIN), now, None)
            .expect("eddsa verified in dual mode");
        let v_hs = dual
            .verify(&hs_token, Some(Audience::ADMIN), now, None)
            .expect("hs256 verified in dual mode");
        assert_eq!(v_ed.claims.sub, "user-1");
        assert_eq!(v_hs.claims.sub, "user-1");

        // EdDsaOnly rejects legacy HS256 tokens.
        let strict = SessionVerifier::eddsa_only(jwks);
        assert!(strict
            .verify(&ed_token, Some(Audience::ADMIN), now, None)
            .is_ok());
        assert!(strict
            .verify(&hs_token, Some(Audience::ADMIN), now, None)
            .is_err());

        // Tampered token fails verification.
        let tampered = format!("{ed_token}x");
        assert!(strict
            .verify(&tampered, Some(Audience::ADMIN), now, None)
            .is_err());
    }

    #[test]
    fn an_empty_jwks_keeps_hs256_working_and_rejects_eddsa() {
        let now = Utc::now();
        let claims = sample_claims(now);
        let master = "test-master-key-at-least-32-chars-long";
        let hs = sign_session_at(&claims, master, now).expect("hs sign");
        let keypair = Ed25519SessionKeyPair::generate(Some("only-key".to_owned()));
        let ed = sign_session_eddsa(&claims, &keypair).expect("eddsa sign");

        let dual = SessionVerifier::dual_accept(master, JsonWebKeySet::default());
        assert!(dual.verify(&hs, Some(Audience::ADMIN), now, None).is_ok());
        assert!(dual.verify(&ed, Some(Audience::ADMIN), now, None).is_err());
        assert!(JsonWebKeySet::default().is_empty());
    }

    #[test]
    fn idle_timeout_and_refresh_reuse_detection_work() {
        let now = Utc::now();
        let policy = SessionLifecyclePolicy::for_channel(Channel::Admin);
        assert!(check_session_liveness(
            now,
            now - Duration::minutes(10),
            now - Duration::minutes(5),
            None,
            None,
            None,
            policy,
        )
        .is_ok());

        // Exceeded 30m idle timeout.
        assert!(check_session_liveness(
            now,
            now - Duration::hours(1),
            now - Duration::minutes(31),
            None,
            None,
            None,
            policy,
        )
        .is_err());

        // Refresh rotation + reuse detection.
        let dev = device_fingerprint_hash("Mozilla/5.0", "10.0.0", b"pepper");
        let mut family = RefreshFamilyState::start(
            "fam-1",
            "user-1",
            "tok-1",
            Some(dev.clone()),
            now + Duration::days(7),
        );
        let outcome = family
            .rotate("tok-1", "tok-2", Some(&dev), now)
            .expect("first rotation succeeds");
        assert_eq!(
            outcome,
            RefreshRotationOutcome::Rotated {
                previous_token_id: "tok-1".to_owned(),
                new_token_id: "tok-2".to_owned(),
            }
        );

        // Replaying retired tok-1 revokes the whole family.
        let replay = family
            .rotate("tok-1", "tok-3", Some(&dev), now)
            .expect("reuse detection returns outcome");
        assert_eq!(replay, RefreshRotationOutcome::ReuseDetectedRevokedFamily);
        assert!(family.revoked);
    }

    #[test]
    fn plane_scoped_seeds_are_domain_separated() {
        let base = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let values = BTreeMap::from([
            (SESSION_SIGNING_V2_ENABLED_ENV.to_owned(), "true".to_owned()),
            (SESSION_SIGNING_ED25519_SEED_ENV.to_owned(), base.to_owned()),
        ]);
        let live = SessionSigningSettings::plane_seed(&values, "LIVE").expect("live");
        let sandbox = SessionSigningSettings::plane_seed(&values, "SANDBOX").expect("sandbox");
        assert_eq!(live.as_deref(), Some(base));
        assert_ne!(sandbox.as_deref(), Some(base));
        assert_eq!(
            sandbox.as_deref(),
            Some(plane_scoped_seed(base, "SANDBOX").as_str())
        );
        // Explicit plane seeds override the derivation.
        let mut values = values;
        values.insert(
            SESSION_SIGNING_ED25519_SEED_SANDBOX_ENV.to_owned(),
            "abcdefabcdefabcdefabcdefabcdefabcdefabcdefabcdefabcdefabcdefabcd".to_owned(),
        );
        assert_eq!(
            SessionSigningSettings::plane_seed(&values, "SANDBOX")
                .expect("explicit")
                .as_deref(),
            Some("abcdefabcdefabcdefabcdefabcdefabcdefabcdefabcdefabcdefabcdefabcd")
        );
        // Shared seed + EdDSA on still requires a seed; no silent keyless fallback.
        let values = BTreeMap::from([
            (SESSION_SIGNING_V2_ENABLED_ENV.to_owned(), "true".to_owned()),
            (SESSION_SIGNING_ED25519_SEED_ENV.to_owned(), base.to_owned()),
        ]);
        let mut sandbox_values = values.clone();
        sandbox_values.remove(SESSION_SIGNING_ED25519_SEED_ENV);
        assert_eq!(
            SessionSigningSettings::plane_seed(&sandbox_values, "SANDBOX")
                .expect_err("missing")
                .code,
            "SESSION_SIGNING_KEY_MISSING"
        );
    }

    #[test]
    fn signing_settings_parse_env_and_derive_the_key_id() {
        let seed = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let values = BTreeMap::from([
            (SESSION_SIGNING_V2_ENABLED_ENV.to_owned(), "true".to_owned()),
            (SESSION_SIGNING_ED25519_SEED_ENV.to_owned(), seed.to_owned()),
        ]);
        let settings = SessionSigningSettings::from_map(&values);
        assert!(settings.eddsa_enabled());
        // Refresh rotation follows the signing switch unless it is set explicitly.
        assert!(settings.refresh_tokens_enabled());
        assert_eq!(settings.refresh_ttl_seconds(), DEFAULT_REFRESH_TTL_SECONDS);
        let keypair = settings
            .load_keypair()
            .expect("seed parses")
            .expect("keypair");
        assert!(keypair.kid().starts_with("ed25519-"));
        assert_eq!(keypair.verifying_key().to_bytes().len(), 32);
        let jwk = keypair.to_jwk();
        assert_eq!(jwk.kty, "OKP");
        assert_eq!(jwk.crv, "Ed25519");

        // An explicit kid wins and an explicit refresh switch/lifetime overrides the default.
        let values = BTreeMap::from([
            (SESSION_SIGNING_V2_ENABLED_ENV.to_owned(), "true".to_owned()),
            (SESSION_SIGNING_ED25519_SEED_ENV.to_owned(), seed.to_owned()),
            (
                SESSION_SIGNING_KEY_ID_ENV.to_owned(),
                "key-2026-q4".to_owned(),
            ),
            (
                SESSION_REFRESH_TOKENS_ENABLED_ENV.to_owned(),
                "false".to_owned(),
            ),
            (
                SESSION_REFRESH_TTL_SECONDS_ENV.to_owned(),
                "3600".to_owned(),
            ),
        ]);
        let settings = SessionSigningSettings::from_map(&values);
        assert!(!settings.refresh_tokens_enabled());
        assert_eq!(settings.refresh_ttl_seconds(), 3600);
        let keypair = settings.load_keypair().expect("seed").expect("keypair");
        assert_eq!(keypair.kid(), "key-2026-q4");

        // Flag on without a seed must fail closed, never fall back silently.
        let values =
            BTreeMap::from([(SESSION_SIGNING_V2_ENABLED_ENV.to_owned(), "true".to_owned())]);
        let error = SessionSigningSettings::from_map(&values)
            .load_keypair()
            .expect_err("missing seed");
        assert_eq!(error.code, "SESSION_SIGNING_KEY_MISSING");
        // Debug never prints the seed material.
        let rendered = format!("{:?}", SessionSigningSettings::from_map(&values));
        assert!(!rendered.contains(seed));
    }

    #[test]
    fn key_manager_keeps_the_previous_key_during_rotation_overlap() {
        let old = Ed25519SessionKeyPair::generate(Some("old".to_owned()));
        let new = Ed25519SessionKeyPair::generate(Some("new".to_owned()));
        let manager = SessionKeyManager::new(new.clone());
        // Before the DB merge only this process's key is published.
        assert_eq!(manager.jwks().keys.len(), 1);
        assert_eq!(manager.jwks().keys[0].kid, "new");

        // The DB still lists the old active key: both are published so old tokens verify.
        manager.merge_public_jwks(JsonWebKeySet::from_pairs(&[old.clone(), new.clone()]));
        let jwks = manager.jwks();
        assert_eq!(jwks.keys.len(), 2);
        assert_eq!(jwks.keys[0].kid, "new", "this process's key stays first");
        assert!(jwks.find_by_kid("old").is_some());

        // Merging twice is idempotent and never duplicates the own key.
        manager.merge_public_jwks(JsonWebKeySet::from_pairs(std::slice::from_ref(&new)));
        assert_eq!(manager.jwks().keys.len(), 1);
    }

    #[test]
    fn refresh_tokens_are_opaque_family_bound_and_hashed_for_storage() {
        let family = Uuid::new_v4();
        let token = generate_refresh_token(&family.to_string());
        assert!(token.starts_with(REFRESH_TOKEN_PREFIX));
        assert_eq!(parse_refresh_token(&token).expect("family"), family);
        // Two tokens for one family differ (fresh 32-byte secret each time).
        assert_ne!(token, generate_refresh_token(&family.to_string()));
        // The stored value is a SHA-256 digest and cannot be turned back into the token.
        let hash = hash_refresh_token(&token);
        assert_eq!(hash.len(), 64);
        assert_eq!(hash, hash_refresh_token(&format!("  {token}  ")));
        assert!(!hash.contains(&token));

        // Malformed tokens are refused, not guessed at.
        assert!(parse_refresh_token("not-a-token").is_err());
        assert!(parse_refresh_token("rt_not-a-uuid_secretsecretsecretsecret").is_err());
        assert!(parse_refresh_token(&format!("rt_{family}_")).is_err());
        assert!(parse_refresh_token(&format!("rt_{family}_short")).is_err());
    }

    #[test]
    fn eddsa_rejects_a_token_with_a_foreign_issuer() {
        let now = Utc::now();
        let mut claims = sample_claims(now);
        claims.iss = Some("some-other-issuer".to_owned());
        let keypair = Ed25519SessionKeyPair::generate(Some("issuer-check".to_owned()));
        let jwks = JsonWebKeySet::from_pairs(std::slice::from_ref(&keypair));
        let token = sign_session_eddsa(&claims, &keypair).expect("sign");
        let error = verify_session_eddsa(&token, &jwks, Some(Audience::ADMIN), now, None)
            .expect_err("foreign issuer");
        assert_eq!(error.code, "SESSION_INVALID");
    }

    #[test]
    fn claims_liveness_uses_the_prepared_absolute_lifetime() {
        let now = Utc::now();
        let keypair = Ed25519SessionKeyPair::generate(Some("liveness".to_owned()));
        let claims = sample_claims(now).prepared(now).expect("prepared");
        assert!(check_session_liveness_for_claims(
            now,
            &claims,
            None,
            None,
            SessionLifecyclePolicy::for_channel(Channel::Admin),
        )
        .is_ok());
        // A session minted longer ago than the 12-hour ceiling is refused even when exp was
        // extended by a malicious signer (the ceiling is derived from iat here).
        let mut stale = claims.clone();
        stale.iat = Some(now.timestamp() - SESSION_TTL_SECONDS - 1);
        stale.exp = Some(now.timestamp() + 3600);
        assert!(check_session_liveness_for_claims(
            now,
            &stale,
            None,
            None,
            SessionLifecyclePolicy::for_channel(Channel::Admin),
        )
        .is_err());
        // The keypair is used by the test above; keep it referenced.
        assert_eq!(keypair.kid(), "liveness");
    }
}
