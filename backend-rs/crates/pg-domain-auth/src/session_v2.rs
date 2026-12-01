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

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::channel::{Audience, Channel, SESSION_TTL_SECONDS};
use crate::error::AuthError;
use crate::session::{verify_session, SessionClaims, VerifiedSession};

/// Default staff idle timeout in seconds (30 minutes, E-SEC-02).
pub const DEFAULT_STAFF_IDLE_TIMEOUT_SECONDS: i64 = 1_800;

/// Default merchant idle timeout in seconds (60 minutes, E-SEC-02).
pub const DEFAULT_MERCHANT_IDLE_TIMEOUT_SECONDS: i64 = 3_600;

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

    /// Parse a base64url or hex 32-byte seed string from systemd credentials/env.
    pub fn parse_seed(raw: &str, kid: Option<String>) -> Result<Self, AuthError> {
        let trimmed = raw.trim();
        let bytes = if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            decode_hex_32(trimmed)
        } else {
            URL_SAFE_NO_PAD
                .decode(trimmed)
                .ok()
                .and_then(|v| <[u8; 32]>::try_from(v).ok())
        };
        let Some(seed) = bytes else {
            return Err(AuthError::new(
                500,
                "SESSION_KEY_INVALID",
                "Ed25519 session signing key must be 32 raw bytes (base64url or hex)",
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
        if issued_at < cutoff {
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
}
