//! Provider credential domain: hashed, plane/merchant/provider-scoped credentials and request
//! authentication for `/rails/*` and `/providers/{provider}/v1/*`.
//!
//! Secrets are never stored in clear: `secret_hash = HMAC-SHA256(seeder_token,
//! "provider-credential:v1:{key_id}:{secret}")`. Revision/rotation marks the old row `REVOKED`
//! and issues a new `key_id`/secret pair linked through `rotated_from`.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::config::Config;
use crate::contracts;
use crate::crypto::{
    canonicalize, constant_time_eq, hex_lower, hmac_sha256, CanonicalizationMode,
    CanonicalizeOptions, SecretEncoding,
};
use crate::db::{now_iso, text, uuid_v7, Db};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use base64::Engine as _;

pub const STATUS_ACTIVE: &str = "ACTIVE";
pub const STATUS_REVOKED: &str = "REVOKED";
pub const STATUS_EXPIRED: &str = "EXPIRED";
pub const KEY_PREFIX: &str = "frk_";
pub const SECRET_PREFIX: &str = "frs_";
pub const TOKEN_SEPARATOR: &str = ".";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderCredential {
    pub id: String,
    pub provider: String,
    pub merchant_id: Option<String>,
    pub execution_plane: String,
    pub label: Option<String>,
    pub key_id: String,
    pub scheme: String,
    pub status: String,
    pub expires_at: Option<String>,
    pub rotated_from: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub revoked_at: Option<String>,
    /// SHA-256 fingerprint of the pinned client certificate for `MUTUAL_TLS` credentials.
    pub client_certificate_sha256: Option<String>,
}

impl ProviderCredential {
    fn from_row(row: &Value) -> Option<Self> {
        let text = |name: &str| row.get(name).and_then(Value::as_str).map(str::to_owned);
        Some(Self {
            id: text("id")?,
            provider: text("provider")?,
            merchant_id: text("merchant_id"),
            execution_plane: text("execution_plane")?,
            label: text("label"),
            key_id: text("key_id")?,
            scheme: text("scheme").unwrap_or_else(|| "API_KEY".to_owned()),
            status: text("status").unwrap_or_else(|| STATUS_ACTIVE.to_owned()),
            expires_at: text("expires_at"),
            rotated_from: text("rotated_from"),
            created_at: text("created_at").unwrap_or_default(),
            updated_at: text("updated_at").unwrap_or_default(),
            revoked_at: text("revoked_at"),
            client_certificate_sha256: text("client_certificate_sha256"),
        })
    }

    /// Public metadata only; never includes the secret hash or plaintext secret.
    #[must_use]
    pub fn json(&self) -> Value {
        json!({
            "id": self.id,
            "provider": self.provider,
            "merchantId": self.merchant_id,
            "executionPlane": self.execution_plane,
            "label": self.label,
            "keyId": self.key_id,
            "scheme": self.scheme,
            "status": self.status,
            "expiresAt": self.expires_at,
            "rotatedFrom": self.rotated_from,
            "createdAt": self.created_at,
            "updatedAt": self.updated_at,
            "revokedAt": self.revoked_at,
            "clientCertificateSha256": self.client_certificate_sha256,
        })
    }
}

#[derive(Clone)]
pub struct IssuedCredential {
    pub credential: ProviderCredential,
    /// Plaintext secret returned exactly once by issue/rotate.
    pub secret: String,
    /// `key_id.secret` convenience token accepted as `Authorization: Bearer`.
    pub token: String,
    /// Deterministic per-credential HMAC secret used to sign outbound provider webhooks.
    pub webhook_secret: String,
    /// Per-credential client certificate returned once for `MUTUAL_TLS` providers.
    pub client_certificate: Option<String>,
    /// Matching private key returned once for `MUTUAL_TLS` providers; never stored server-side.
    pub private_key: Option<String>,
}

impl std::fmt::Debug for IssuedCredential {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IssuedCredential")
            .field("credential", &self.credential)
            .field("secret", &"[REDACTED]")
            .field("token", &"[REDACTED]")
            .field("webhook_secret", &"[REDACTED]")
            .field(
                "client_certificate",
                &self.client_certificate.as_ref().map(|_| "[CERTIFICATE]"),
            )
            .field(
                "private_key",
                &self.private_key.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

impl IssuedCredential {
    #[must_use]
    pub fn json(&self) -> Value {
        let mut value = json!({
            "credential": self.credential.json(),
            "keyId": self.credential.key_id,
            "apiKey": self.credential.key_id,
            "secret": self.secret,
            "apiSecret": self.secret,
            "token": self.token,
            "webhookSecret": self.webhook_secret,
        });
        if let Some(object) = value.as_object_mut() {
            if let Some(certificate) = &self.client_certificate {
                object.insert(
                    "clientCertificate".to_owned(),
                    Value::String(certificate.clone()),
                );
                object.insert("certificate".to_owned(), Value::String(certificate.clone()));
            }
            if let Some(key) = &self.private_key {
                object.insert("privateKey".to_owned(), Value::String(key.clone()));
            }
        }
        if provider_uses_rsa_webhooks(&self.credential.provider) {
            if let Some(public_key) = crate::webhook::active_webhook_public_key() {
                if let Some(object) = value.as_object_mut() {
                    object.insert("webhookPublicKey".to_owned(), Value::String(public_key));
                }
            }
        }
        value
    }
}

fn provider_uses_rsa_webhooks(provider: &str) -> bool {
    contracts::provider(provider)
        .is_some_and(|contract| contract.webhooks.algorithm == "RSA_SHA256")
}

#[derive(Debug, Clone)]
pub struct IssueInput {
    pub provider: String,
    pub merchant_id: Option<String>,
    pub execution_plane: String,
    pub label: Option<String>,
    pub scheme: Option<String>,
    pub expires_in_seconds: Option<i64>,
}

/// Computes the stored keyed hash for a provider secret.
#[must_use]
pub fn secret_hash(pepper: &str, key_id: &str, secret: &str) -> String {
    let material = format!("provider-credential:v1:{key_id}:{secret}");
    hmac_sha256(pepper.as_bytes(), material.as_bytes())
        .map(|bytes| hex_lower(&bytes))
        .unwrap_or_default()
}

/// Deterministic signing secret for REQUEST_SIGNATURE/HMAC credentials. The secret is returned
/// once at issue time and re-derived server-side from `key_id` + the deployment pepper during
/// verification (the schema stores only the keyed hash, never plaintext).
#[must_use]
pub fn derived_signature_secret(pepper: &str, key_id: &str) -> String {
    let material = format!("provider-signature:v1:{key_id}");
    hmac_sha256(pepper.as_bytes(), material.as_bytes())
        .map(|bytes| hex_lower(&bytes))
        .unwrap_or_default()
}

/// Deterministic per-credential webhook signing secret for HMAC webhook profiles. Returned once
/// as `webhookSecret` at issue/rotate and re-derived when signing outbound webhooks. It is
/// deliberately independent from the API `secret` used for provider request authentication.
#[must_use]
pub fn derived_webhook_secret(pepper: &str, key_id: &str) -> String {
    let material = format!("provider-webhook:v1:{key_id}");
    hmac_sha256(pepper.as_bytes(), material.as_bytes())
        .map(|bytes| hex_lower(&bytes))
        .unwrap_or_default()
}

/// Canonical provider code for scopes, idempotency and diagnostics.
#[must_use]
pub fn canonical_provider_code(provider: &str) -> String {
    let trimmed = provider.trim().to_ascii_lowercase();
    if trimmed == "*" {
        return trimmed;
    }
    contracts::provider(&trimmed)
        .map(|contract| contract.code.to_owned())
        .unwrap_or(trimmed)
}

fn manifest_contract(provider: &str) -> Option<&'static contracts::ProviderContract> {
    let trimmed = provider.trim().to_ascii_lowercase();
    if trimmed == "*" {
        return None;
    }
    contracts::provider(&trimmed)
}

fn default_scheme_for_provider(provider: &str) -> String {
    manifest_contract(provider)
        .and_then(|contract| {
            contract
                .auth
                .profiles
                .iter()
                .find(|profile| profile.required)
                .or_else(|| contract.auth.profiles.first())
        })
        .map(|profile| profile.kind.to_owned())
        .unwrap_or_else(|| "API_KEY".to_owned())
}

fn normalize_scheme(provider: &str, scheme: Option<&str>) -> ApiResult<String> {
    let raw = scheme
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_ascii_uppercase);
    let Some(raw) = raw else {
        return Ok(default_scheme_for_provider(provider));
    };
    let normalized = match raw.as_str() {
        "BEARER" => "PERMANENT_TOKEN".to_owned(),
        "HMAC" => "REQUEST_SIGNATURE".to_owned(),
        other => other.to_owned(),
    };
    if matches!(
        normalized.as_str(),
        "API_KEY"
            | "PERMANENT_TOKEN"
            | "BASIC"
            | "TOKEN_ENDPOINT"
            | "REQUEST_SIGNATURE"
            | "MUTUAL_TLS"
    ) {
        Ok(normalized)
    } else {
        Err(ApiError::new(
            400,
            "INVALID_CREDENTIAL_SCHEME",
            "scheme must be one of API_KEY, PERMANENT_TOKEN/BEARER, BASIC, TOKEN_ENDPOINT, REQUEST_SIGNATURE/HMAC or MUTUAL_TLS",
        ))
    }
}

fn scheme_uses_signature_secret(scheme: &str) -> bool {
    matches!(scheme, "REQUEST_SIGNATURE" | "HMAC")
}

fn random_token(prefix: &str) -> String {
    let id = uuid_v7().replace('-', "");
    format!("{prefix}{id}")
}

fn normalize_provider(provider: &str) -> ApiResult<String> {
    let trimmed = provider.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(ApiError::new(
            400,
            "INVALID_PROVIDER",
            "provider must be 1-64 characters (gateway code or '*')",
        ));
    }
    Ok(trimmed)
}

const SELECT_COLUMNS: &str = "id, provider, merchant_id, execution_plane, label, key_id, scheme, status, expires_at, rotated_from, created_at, updated_at, revoked_at, client_certificate_sha256";

pub fn list_credentials(
    db: &Db,
    plane: Option<&str>,
    provider: Option<&str>,
) -> ApiResult<Vec<ProviderCredential>> {
    let mut clauses: Vec<String> = Vec::new();
    let mut params: Vec<crate::sql_compat::SqlValue> = Vec::new();
    if let Some(plane) = plane {
        clauses.push("execution_plane = ?".to_owned());
        params.push(text(plane));
    }
    if let Some(provider) = provider {
        clauses.push("provider = ?".to_owned());
        params.push(text(provider.trim().to_ascii_lowercase()));
    }
    let where_clause = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let rows = db.query_json(
        &format!(
            "SELECT {SELECT_COLUMNS} FROM fake_provider_credentials {where_clause} ORDER BY created_at DESC"
        ),
        params,
    )?;
    Ok(rows
        .iter()
        .filter_map(ProviderCredential::from_row)
        .collect())
}

pub fn find_credential(db: &Db, id: &str) -> ApiResult<Option<ProviderCredential>> {
    let row = db.query_one_json(
        &format!("SELECT {SELECT_COLUMNS} FROM fake_provider_credentials WHERE id = ?"),
        vec![text(id)],
    )?;
    Ok(row.as_ref().and_then(ProviderCredential::from_row))
}

pub fn find_by_key_id(db: &Db, key_id: &str) -> ApiResult<Option<ProviderCredential>> {
    let row = db.query_one_json(
        &format!("SELECT {SELECT_COLUMNS} FROM fake_provider_credentials WHERE key_id = ?"),
        vec![text(key_id)],
    )?;
    Ok(row.as_ref().and_then(ProviderCredential::from_row))
}

/// Issues a new active credential and returns its plaintext secret once.
pub fn issue_credential(db: &Db, pepper: &str, input: &IssueInput) -> ApiResult<IssuedCredential> {
    let plane = crate::plane::normalize_plane(&input.execution_plane).ok_or_else(|| {
        ApiError::new(
            400,
            "INVALID_EXECUTION_PLANE",
            "executionPlane must be SANDBOX or LIVE",
        )
    })?;
    let provider = normalize_provider(&input.provider)?;
    let provider = canonical_provider_code(&provider);
    if provider != "*" && manifest_contract(&provider).is_none() {
        return Err(ApiError::new(
            400,
            "INVALID_PROVIDER",
            format!("Unknown provider '{provider}'"),
        ));
    }
    let scheme = normalize_scheme(&provider, input.scheme.as_deref())?;
    if let Some(ttl) = input.expires_in_seconds {
        if !(1..=31_536_000).contains(&ttl) {
            return Err(ApiError::new(
                400,
                "INVALID_EXPIRY",
                "expiresInSeconds must be between 1 and 31536000",
            ));
        }
    }
    let id = uuid_v7();
    let key_id = random_token(KEY_PREFIX);
    let secret = if scheme_uses_signature_secret(&scheme) {
        derived_signature_secret(pepper, &key_id)
    } else {
        random_token(SECRET_PREFIX)
    };
    let token = format!("{key_id}{TOKEN_SEPARATOR}{secret}");
    let webhook_secret = derived_webhook_secret(pepper, &key_id);
    let hash = secret_hash(pepper, &key_id, &secret);
    let now = now_iso();
    let mut expires_at = input.expires_in_seconds.map(|seconds| {
        (chrono::Utc::now() + chrono::Duration::seconds(seconds))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    });
    let (client_certificate, private_key, client_certificate_sha256) = if scheme == "MUTUAL_TLS" {
        if expires_at.is_none() {
            // Per-deployment client certificates have a bounded default lifetime so expiry
            // monitoring and rotation are exercised even when no TTL was requested.
            expires_at = Some(
                (chrono::Utc::now() + chrono::Duration::days(365))
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            );
        }
        let (cert, key, fingerprint) = issue_mtls_certificate(&provider, &key_id)?;
        (Some(cert), Some(key), Some(fingerprint))
    } else {
        (None, None, None)
    };
    db.execute(
        "INSERT INTO fake_provider_credentials
           (id, provider, merchant_id, execution_plane, label, key_id, scheme, secret_hash,
            status, expires_at, rotated_from, created_at, updated_at, revoked_at,
            client_certificate_sha256)
         VALUES (?,?,?,?,?,?,?,?,?,?,NULL,?,?,NULL,?)",
        vec![
            text(id.clone()),
            text(provider.clone()),
            input
                .merchant_id
                .clone()
                .map_or(crate::sql_compat::SqlValue::Null, text),
            text(plane),
            input
                .label
                .clone()
                .map_or(crate::sql_compat::SqlValue::Null, text),
            text(key_id.clone()),
            text(scheme.clone()),
            text(hash),
            text(STATUS_ACTIVE),
            expires_at
                .clone()
                .map_or(crate::sql_compat::SqlValue::Null, text),
            text(now.clone()),
            text(now.clone()),
            client_certificate_sha256
                .clone()
                .map_or(crate::sql_compat::SqlValue::Null, text),
        ],
    )?;
    let credential = find_credential(db, &id)?.ok_or_else(|| {
        ApiError::new(
            500,
            "CREDENTIAL_CREATE_FAILED",
            "credential was not created",
        )
    })?;
    Ok(IssuedCredential {
        credential,
        secret,
        token,
        webhook_secret,
        client_certificate,
        private_key,
    })
}

fn issue_mtls_certificate(provider: &str, key_id: &str) -> ApiResult<(String, String, String)> {
    use rcgen::{
        CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, KeyPair,
        KeyUsagePurpose,
    };
    let cert_error =
        |error: rcgen::Error| ApiError::new(500, "CREDENTIAL_CERT_FAILED", error.to_string());
    let mut params =
        CertificateParams::new(vec![format!("{provider}-{key_id}")]).map_err(cert_error)?;
    let mut name = DistinguishedName::new();
    name.push(
        DnType::CommonName,
        format!("fake-rails-provider:{provider}:{key_id}"),
    );
    params.distinguished_name = name;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
    let key = KeyPair::generate().map_err(cert_error)?;
    let certificate = params.self_signed(&key).map_err(cert_error)?;
    let fingerprint = crate::crypto::sha256_hex(certificate.der().as_ref());
    Ok((certificate.pem(), key.serialize_pem(), fingerprint))
}

/// Rotates an active credential: the old row becomes `REVOKED` and a new credential is issued with
/// the same provider/merchant/plane scope linked by `rotated_from`.
pub fn rotate_credential(
    db: &Db,
    pepper: &str,
    id: &str,
    execution_plane: Option<&str>,
) -> ApiResult<IssuedCredential> {
    let current = find_credential(db, id)?.ok_or_else(|| {
        ApiError::new(
            404,
            "CREDENTIAL_NOT_FOUND",
            format!("Credential {id} not found"),
        )
    })?;
    if let Some(plane) = execution_plane {
        if current.execution_plane != plane {
            return Err(ApiError::new(
                404,
                "CREDENTIAL_NOT_FOUND",
                format!("Credential {id} not found in plane {plane}"),
            ));
        }
    }
    if current.status == STATUS_REVOKED {
        return Err(ApiError::new(
            409,
            "CREDENTIAL_ALREADY_REVOKED",
            "A revoked credential cannot be rotated; issue a new credential",
        ));
    }
    let key_id = random_token(KEY_PREFIX);
    let now = now_iso();
    let new_id = uuid_v7();
    let mut expires_at = current.expires_at.clone();
    if let Some(existing) = &current.expires_at {
        if existing.as_str() <= now.as_str() {
            return Err(ApiError::new(
                403,
                "FORBIDDEN_CREDENTIAL",
                "An expired credential cannot be rotated; issue a new credential",
            )
            .with_details(json!({"reason": "PROVIDER_CREDENTIAL_EXPIRED"})));
        }
        expires_at = Some(existing.clone());
    }
    let scheme = current.scheme.clone();
    let secret = if scheme_uses_signature_secret(&scheme) {
        derived_signature_secret(pepper, &key_id)
    } else {
        random_token(SECRET_PREFIX)
    };
    let token = format!("{key_id}{TOKEN_SEPARATOR}{secret}");
    let webhook_secret = derived_webhook_secret(pepper, &key_id);
    let hash = secret_hash(pepper, &key_id, &secret);
    let (client_certificate, private_key, client_certificate_sha256) = if scheme == "MUTUAL_TLS" {
        if expires_at.is_none() {
            expires_at = Some(
                (chrono::Utc::now() + chrono::Duration::days(365))
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            );
        }
        let (cert, key, fingerprint) = issue_mtls_certificate(&current.provider, &key_id)?;
        (Some(cert), Some(key), Some(fingerprint))
    } else {
        (None, None, None)
    };
    db.transaction(|connection| {
        let changed = connection.execute(
            "UPDATE fake_provider_credentials SET status = ?, revoked_at = ?, updated_at = ?
             WHERE id = ? AND status = ?",
            crate::params![STATUS_REVOKED, now, now_iso(), current.id, STATUS_ACTIVE],
        )?;
        if changed != 1 {
            return Err(ApiError::new(
                409,
                "CREDENTIAL_ALREADY_ROTATED",
                "The credential was rotated or revoked concurrently",
            ));
        }
        connection.execute(
            "INSERT INTO fake_provider_credentials
               (id, provider, merchant_id, execution_plane, label, key_id, scheme, secret_hash,
                status, expires_at, rotated_from, created_at, updated_at, revoked_at,
                client_certificate_sha256)
             VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,NULL,?)",
            crate::params![
                new_id,
                current.provider.clone(),
                current.merchant_id.clone(),
                current.execution_plane.clone(),
                current.label.clone(),
                key_id,
                current.scheme.clone(),
                hash,
                STATUS_ACTIVE,
                expires_at,
                current.id.clone(),
                now,
                now_iso(),
                client_certificate_sha256,
            ],
        )?;
        Ok(())
    })?;
    let credential = find_credential(db, &new_id)?.ok_or_else(|| {
        ApiError::new(
            500,
            "CREDENTIAL_ROTATE_FAILED",
            "credential was not rotated",
        )
    })?;
    Ok(IssuedCredential {
        credential,
        secret,
        token,
        webhook_secret,
        client_certificate,
        private_key,
    })
}

/// Revokes a credential (idempotent for an already revoked row).
pub fn revoke_credential(
    db: &Db,
    id: &str,
    execution_plane: Option<&str>,
) -> ApiResult<ProviderCredential> {
    let current = find_credential(db, id)?.ok_or_else(|| {
        ApiError::new(
            404,
            "CREDENTIAL_NOT_FOUND",
            format!("Credential {id} not found"),
        )
    })?;
    if let Some(plane) = execution_plane {
        if current.execution_plane != plane {
            return Err(ApiError::new(
                404,
                "CREDENTIAL_NOT_FOUND",
                format!("Credential {id} not found in plane {plane}"),
            ));
        }
    }
    let now = now_iso();
    db.transaction(|connection| {
        // Always update the row inside the transaction to acquire the row lock (races with
        // rotate_credential serialize here) and preserve an earlier revoked_at timestamp.
        connection.execute(
            "UPDATE fake_provider_credentials
                SET status = ?, revoked_at = CASE WHEN status = ? THEN revoked_at ELSE ? END,
                    updated_at = ?
              WHERE id = ? AND execution_plane = ?",
            crate::params![
                STATUS_REVOKED,
                STATUS_REVOKED,
                now.clone(),
                now.clone(),
                id,
                current.execution_plane.clone(),
            ],
        )?;
        // Explicit revocation of a rotation-revoked credential must end overlap grace now:
        // detach every replacement row that would otherwise keep the old credential usable.
        connection.execute(
            "UPDATE fake_provider_credentials
                SET rotated_from = NULL
              WHERE rotated_from = ? AND execution_plane = ?",
            crate::params![id, current.execution_plane.clone()],
        )?;
        Ok(())
    })?;
    let credential = find_credential(db, id)?.ok_or_else(|| {
        ApiError::new(
            404,
            "CREDENTIAL_NOT_FOUND",
            format!("Credential {id} not found"),
        )
    })?;
    Ok(credential)
}

/// Seeds the deterministic wildcard credential from `FAKE_RAILS_PROVIDER_API_KEY` /
/// `FAKE_RAILS_PROVIDER_API_SECRET` (used by tests and deploy bootstrap).
pub fn ensure_bootstrap_credential(db: &Db, config: &Config) -> ApiResult<()> {
    let (Some(key_id), Some(secret)) = (
        config.provider_api_key.as_deref(),
        config.provider_api_secret.as_deref(),
    ) else {
        return Ok(());
    };
    let plane = crate::plane::default_plane(config);
    let now = now_iso();
    let hash = secret_hash(&config.seeder_token, key_id, secret);
    if let Some(existing) = db.query_one_json(
        "SELECT id, provider, execution_plane, status FROM fake_provider_credentials WHERE key_id = ?",
        vec![text(key_id)],
    )? {
        let existing_plane = existing
            .get("execution_plane")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if existing_plane != plane {
            return Err(ApiError::new(
                500,
                "FAKE_RAILS_WEAK_CREDENTIALS",
                "FAKE_RAILS_PROVIDER_API_KEY is already bound to another execution plane",
            ));
        }
        // An explicitly/administratively revoked bootstrap credential stays revoked across
        // restarts; startup must never resurrect it.
        if existing.get("status").and_then(Value::as_str) == Some(STATUS_REVOKED) {
            return Ok(());
        }
        // Keep the deterministic bootstrap secret authoritative for this key id.
        db.execute(
            "UPDATE fake_provider_credentials
                SET secret_hash = ?, status = ?, updated_at = ?, revoked_at = NULL
              WHERE key_id = ?",
            vec![text(hash), text(STATUS_ACTIVE), text(now), text(key_id)],
        )?;
        return Ok(());
    }
    let id = uuid_v7();
    db.execute(
        "INSERT INTO fake_provider_credentials
           (id, provider, merchant_id, execution_plane, label, key_id, scheme, secret_hash,
            status, expires_at, rotated_from, created_at, updated_at, revoked_at)
         VALUES (?,?,NULL,?,?,?,'API_KEY',?,?,NULL,NULL,?,?,NULL)",
        vec![
            text(id),
            text("*"),
            text(plane),
            text("environment bootstrap"),
            text(key_id),
            text(hash),
            text(STATUS_ACTIVE),
            text(now.clone()),
            text(now),
        ],
    )?;
    Ok(())
}

/// Selects the preferred active credential for a provider/plane/merchant triple.
fn pick_active_credential<'a>(
    credentials: impl Iterator<Item = &'a ProviderCredential>,
    gateway_code: &str,
    execution_plane: &str,
    merchant_id: Option<&str>,
) -> Option<ProviderCredential> {
    let now = now_iso();
    let right = canonical_provider_code(gateway_code);
    let mut best: Option<(u8, ProviderCredential)> = None;
    for credential in credentials {
        let expired = credential.status == STATUS_EXPIRED
            || credential
                .expires_at
                .as_deref()
                .is_some_and(|expires_at| expires_at <= now.as_str());
        if expired
            || credential.status != STATUS_ACTIVE
            || !credential
                .execution_plane
                .eq_ignore_ascii_case(execution_plane)
        {
            continue;
        }
        if !same_provider(&credential.provider, gateway_code) {
            continue;
        }
        if let Some(expected) = credential.merchant_id.as_deref() {
            if merchant_id != Some(expected) {
                continue;
            }
        }
        let exact =
            credential.provider != "*" && canonical_provider_code(&credential.provider) == right;
        let wildcard = credential.provider == "*";
        let rank = match (exact, wildcard, credential.merchant_id.is_some()) {
            (true, _, true) => 0,
            (true, _, false) => 1,
            (false, false, true) => 2,
            (false, false, false) => 3,
            (false, true, true) => 4,
            (false, true, false) => 5,
        };
        let prefer = match &best {
            None => true,
            Some((best_rank, best_credential)) => {
                rank < *best_rank
                    || (rank == *best_rank && credential.created_at > best_credential.created_at)
            }
        };
        if prefer {
            best = Some((rank, credential.clone()));
        }
    }
    best.map(|(_, credential)| credential)
}

/// Fresh authoritative lookup (no cross-replica cache) for request authentication and webhook
/// signing outside an open write transaction.
pub fn active_credential_for_provider_db(
    db: &Db,
    gateway_code: &str,
    execution_plane: &str,
    merchant_id: Option<&str>,
) -> ApiResult<Option<ProviderCredential>> {
    let rows = db.query_json(
        &format!("SELECT {SELECT_COLUMNS} FROM fake_provider_credentials ORDER BY created_at DESC"),
        vec![],
    )?;
    let credentials: Vec<ProviderCredential> = rows
        .iter()
        .filter_map(ProviderCredential::from_row)
        .collect();
    Ok(pick_active_credential(
        credentials.iter(),
        gateway_code,
        execution_plane,
        merchant_id,
    ))
}

/// Fresh authoritative lookup inside a caller-owned write transaction (`FOR UPDATE`-free read;
/// the caller already serialized the writer). Avoids nested writer-channel calls/deadlocks and
/// never observes another replica's stale cache.
pub fn active_credential_for_provider_conn(
    connection: &crate::sql_compat::Connection,
    gateway_code: &str,
    execution_plane: &str,
    merchant_id: Option<&str>,
) -> ApiResult<Option<ProviderCredential>> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT {SELECT_COLUMNS} FROM fake_provider_credentials ORDER BY created_at DESC"
    ))?;
    let mut rows = statement.query(crate::sql_compat::params_from_iter(Vec::<
        crate::sql_compat::SqlValue,
    >::new()))?;
    let mut credentials = Vec::new();
    while let Some(row) = rows.next()? {
        let value = crate::db::row_to_json(&row)?;
        if let Some(credential) = ProviderCredential::from_row(&value) {
            credentials.push(credential);
        }
    }
    Ok(pick_active_credential(
        credentials.iter(),
        gateway_code,
        execution_plane,
        merchant_id,
    ))
}

/// Resolves the signing credential key id for a transaction's gateway (falling back to its
/// rail) from the authoritative database, outside any open writer transaction.
pub fn resolve_signing_key_id_db(
    db: &Db,
    gateway_code: &str,
    rail_code: &str,
    execution_plane: &str,
    merchant_id: Option<&str>,
) -> ApiResult<Option<String>> {
    if let Some(credential) =
        active_credential_for_provider_db(db, gateway_code, execution_plane, merchant_id)?
    {
        return Ok(Some(credential.key_id));
    }
    Ok(
        active_credential_for_provider_db(db, rail_code, execution_plane, merchant_id)?
            .map(|credential| credential.key_id),
    )
}

/// Same resolution using an active transaction connection (no nested writer wait).
pub fn resolve_signing_key_id_conn(
    connection: &crate::sql_compat::Connection,
    gateway_code: &str,
    rail_code: &str,
    execution_plane: &str,
    merchant_id: Option<&str>,
) -> ApiResult<Option<String>> {
    if let Some(credential) =
        active_credential_for_provider_conn(connection, gateway_code, execution_plane, merchant_id)?
    {
        return Ok(Some(credential.key_id));
    }
    Ok(
        active_credential_for_provider_conn(connection, rail_code, execution_plane, merchant_id)?
            .map(|credential| credential.key_id),
    )
}

pub(crate) fn same_provider(credential_provider: &str, gateway_code: &str) -> bool {
    if credential_provider == "*" {
        return true;
    }
    let left = canonical_provider_code(credential_provider);
    let right = canonical_provider_code(gateway_code);
    if left == right {
        return true;
    }
    crate::chaos::canonical_rail_code(&left) == crate::chaos::canonical_rail_code(&right)
}

fn credential_exists_for_provider(db: &Db, gateway_code: &str) -> ApiResult<bool> {
    // Fail closed if credentials are configured for this provider in any plane: a request
    // without credentials must never silently downgrade to legacy unauthenticated access, and a
    // credential from another plane is rejected with 403 by authorize_credential.
    let providers = db.query_json(
        "SELECT DISTINCT provider FROM fake_provider_credentials",
        vec![],
    )?;
    Ok(providers.iter().any(|row| {
        row.get("provider")
            .and_then(Value::as_str)
            .is_some_and(|provider| same_provider(provider, gateway_code))
    }))
}

fn split_key_secret(value: &str) -> Option<(String, String)> {
    let value = value.trim();
    let (key, secret) = value
        .split_once('.')
        .or_else(|| value.split_once(':'))
        .or_else(|| value.split_once('|'))?;
    let key = key.trim();
    let secret = secret.trim();
    if key.is_empty() || secret.is_empty() {
        None
    } else {
        Some((key.to_owned(), secret.to_owned()))
    }
}

fn basic_auth_credentials(value: &str) -> Option<(String, String)> {
    use base64::Engine as _;
    let encoded = value
        .strip_prefix("Basic ")
        .or_else(|| value.strip_prefix("basic "))
        .or_else(|| value.strip_prefix("BASIC "))?
        .trim();
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(encoded.as_bytes())
        .ok()?;
    let decoded = String::from_utf8(decoded).ok()?;
    split_key_secret(&decoded).or_else(|| {
        decoded
            .split_once(':')
            .map(|(key, secret)| (key.to_owned(), secret.to_owned()))
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticatedProvider {
    pub credential_id: String,
    pub key_id: String,
    pub provider: String,
    pub merchant_id: Option<String>,
    pub execution_plane: String,
}

fn is_expired(credential: &ProviderCredential) -> bool {
    if credential.status == STATUS_EXPIRED {
        return true;
    }
    credential
        .expires_at
        .as_deref()
        .is_some_and(|expires_at| expires_at <= now_iso().as_str())
}

fn rotation_overlap_seconds(
    state: &AppState,
    contract: Option<&'static contracts::ProviderContract>,
) -> i64 {
    if let Some(explicit) = state.config.provider_rotation_overlap_seconds {
        return explicit.max(0);
    }
    contract
        .map(|entry| entry.auth.rotation_overlap_seconds)
        .unwrap_or(0)
        .max(0)
}

fn rotation_grace_active(
    state: &AppState,
    contract: Option<&'static contracts::ProviderContract>,
    credential: &ProviderCredential,
) -> ApiResult<bool> {
    if credential.status != STATUS_REVOKED {
        return Ok(false);
    }
    let overlap = rotation_overlap_seconds(state, contract);
    if overlap <= 0 {
        return Ok(false);
    }
    let revoked_at = credential
        .revoked_at
        .as_deref()
        .unwrap_or(credential.updated_at.as_str());
    let Ok(revoked_instant) = chrono::DateTime::parse_from_rfc3339(revoked_at) else {
        return Ok(false);
    };
    if chrono::Utc::now() >= revoked_instant + chrono::Duration::seconds(overlap) {
        return Ok(false);
    }
    let now = now_iso();
    let child = state.db.count(
        "SELECT COUNT(*) FROM fake_provider_credentials
          WHERE rotated_from = ?
            AND execution_plane = ?
            AND provider = ?
            AND COALESCE(merchant_id, '') = ?
            AND status = ?
            AND (expires_at IS NULL OR expires_at > ?)",
        vec![
            text(credential.id.clone()),
            text(credential.execution_plane.clone()),
            text(credential.provider.clone()),
            text(credential.merchant_id.clone().unwrap_or_default()),
            text(STATUS_ACTIVE),
            text(now),
        ],
    )?;
    Ok(child > 0)
}

fn authorize_credential(
    state: &AppState,
    contract: Option<&'static contracts::ProviderContract>,
    credential: &ProviderCredential,
    gateway_code: &str,
    plane: &str,
    merchant_header: Option<&str>,
) -> ApiResult<AuthenticatedProvider> {
    if credential.status == STATUS_REVOKED {
        let grace = rotation_grace_active(state, contract, credential)?;
        if !grace {
            return Err(ApiError::new(
                403,
                "FORBIDDEN_CREDENTIAL",
                "The provider credential has been revoked",
            )
            .with_details(json!({"reason": "PROVIDER_CREDENTIAL_REVOKED"})));
        }
    }
    if is_expired(credential) {
        return Err(ApiError::new(
            403,
            "FORBIDDEN_CREDENTIAL",
            "The provider credential has expired",
        )
        .with_details(json!({"reason": "PROVIDER_CREDENTIAL_EXPIRED"})));
    }
    let gateway = gateway_code.to_ascii_lowercase();
    if !same_provider(&credential.provider, &gateway) {
        return Err(ApiError::new(
            403,
            "FORBIDDEN_CREDENTIAL",
            "The provider credential is not valid for this provider",
        )
        .with_details(json!({"reason": "PROVIDER_CREDENTIAL_SCOPE_DENIED"})));
    }
    if credential.execution_plane != plane {
        return Err(ApiError::new(
            403,
            "FORBIDDEN_CREDENTIAL",
            "The provider credential is not valid for this execution plane",
        )
        .with_details(json!({"reason": "PROVIDER_CREDENTIAL_SCOPE_DENIED"})));
    }
    if let Some(expected_merchant) = &credential.merchant_id {
        if merchant_header != Some(expected_merchant.as_str()) {
            return Err(ApiError::new(
                403,
                "FORBIDDEN_CREDENTIAL",
                "The provider credential is scoped to a different merchant",
            )
            .with_details(json!({"reason": "PROVIDER_CREDENTIAL_SCOPE_DENIED"})));
        }
    }
    Ok(AuthenticatedProvider {
        credential_id: credential.id.clone(),
        key_id: credential.key_id.clone(),
        provider: credential.provider.clone(),
        merchant_id: credential.merchant_id.clone(),
        execution_plane: credential.execution_plane.clone(),
    })
}

/// One provider-authenticated HTTP request context (needed for request-signature verification).
pub struct ProviderAuthRequest<'a> {
    pub headers: &'a BTreeMap<String, String>,
    pub method: &'a str,
    pub path: &'a str,
    pub query: &'a BTreeMap<String, String>,
    pub body: &'a Value,
    pub raw_body: &'a str,
}

#[derive(Debug, Clone)]
pub struct AccessTokenClaims {
    pub credential_id: String,
    pub key_id: String,
    pub provider: String,
    pub execution_plane: String,
    pub scopes: Vec<String>,
    pub expires_at: i64,
}

const ACCESS_TOKEN_PREFIX: &str = "fat1";

/// Issues a stateless HMAC-signed access token for a TOKEN_ENDPOINT profile. The token is bound to
/// the credential row/plane/provider and expires at `ttl_seconds`; revocation and rotation are
/// checked against the live credential row on every request.
#[must_use]
pub fn issue_access_token(
    pepper: &str,
    credential: &ProviderCredential,
    ttl_seconds: i64,
) -> String {
    let now = chrono::Utc::now().timestamp();
    let ttl = ttl_seconds.clamp(1, 86_400);
    let payload = json!({
        "cid": credential.id,
        "kid": credential.key_id,
        "provider": credential.provider,
        "plane": credential.execution_plane,
        "scope": "provider:pay provider:refund provider:status",
        "iat": now,
        "exp": now + ttl,
    });
    let encoded =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload.to_string().as_bytes());
    let signing_input = format!("{ACCESS_TOKEN_PREFIX}.{encoded}");
    let signature = hmac_sha256(pepper.as_bytes(), signing_input.as_bytes())
        .map(|bytes| hex_lower(&bytes))
        .unwrap_or_default();
    format!("{signing_input}.{signature}")
}

/// Verifies an issued access token signature and expiry (the credential row is resolved by the
/// caller). Returns `None` for malformed, tampered or expired tokens.
#[must_use]
pub fn verify_access_token(pepper: &str, token: &str) -> Option<AccessTokenClaims> {
    let mut parts = token.split('.');
    let (Some(prefix), Some(encoded), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    if prefix != ACCESS_TOKEN_PREFIX {
        return None;
    }
    let signing_input = format!("{ACCESS_TOKEN_PREFIX}.{encoded}");
    let expected = hex_lower(&hmac_sha256(pepper.as_bytes(), signing_input.as_bytes()).ok()?);
    if !constant_time_eq(&expected, signature) {
        return None;
    }
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(encoded.as_bytes())
        .ok()?;
    let payload: Value = serde_json::from_slice(&decoded).ok()?;
    let exp = payload.get("exp").and_then(Value::as_i64)?;
    if exp <= chrono::Utc::now().timestamp() {
        return None;
    }
    let text = |name: &str| payload.get(name).and_then(Value::as_str).map(str::to_owned);
    let scopes = payload
        .get("scope")
        .and_then(Value::as_str)
        .map(|value| value.split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();
    Some(AccessTokenClaims {
        credential_id: text("cid")?,
        key_id: text("kid")?,
        provider: text("provider")?,
        execution_plane: text("plane")?,
        scopes,
        expires_at: exp,
    })
}

fn manifest_auth_profiles(
    contract: Option<&'static contracts::ProviderContract>,
) -> &'static [contracts::AuthProfileSpec] {
    contract.map(|entry| entry.auth.profiles).unwrap_or(&[])
}

fn request_signature_profile(
    profiles: &'static [contracts::AuthProfileSpec],
) -> Option<&'static contracts::AuthProfileSpec> {
    profiles
        .iter()
        .find(|profile| profile.kind == "REQUEST_SIGNATURE")
}

fn manifest_header_value<'a>(headers: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
    headers
        .get(name)
        .or_else(|| {
            headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value)
        })
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn header_values_for_profile(
    headers: &BTreeMap<String, String>,
    profile: &'static contracts::AuthProfileSpec,
) -> Vec<(String, String)> {
    let mut values = Vec::new();
    for header in profile.headers {
        if let Some(value) = manifest_header_value(headers, header.name) {
            values.push((header.name.to_owned(), value.to_owned()));
        }
    }
    for name in [
        "authorization",
        "x-api-key",
        "x-api-secret",
        "x-provider-api-key",
        "x-provider-api-secret",
        "x-fake-rails-api-key",
        "x-fake-rails-api-secret",
    ] {
        if let Some(value) = manifest_header_value(headers, name) {
            if !values.iter().any(|(_, existing)| existing == value) {
                values.push((name.to_owned(), value.to_owned()));
            }
        }
    }
    values
}

fn split_token_parts(value: &str) -> Option<(String, String)> {
    split_key_secret(value)
}

#[derive(Debug, Clone)]
enum Candidate {
    Pair { key_id: String, secret: String },
    RawSecret(String),
}

fn collect_candidates(
    headers: &BTreeMap<String, String>,
    profile: Option<&'static contracts::AuthProfileSpec>,
) -> Vec<Candidate> {
    let mut candidates: Vec<Candidate> = Vec::new();
    let push_pair = |key_id: String, secret: String, out: &mut Vec<Candidate>| {
        if !key_id.is_empty()
            && !secret.is_empty()
            && !out.iter().any(|existing| {
                matches!(existing, Candidate::Pair { key_id: k, secret: s } if *k == key_id && *s == secret)
            })
        {
            out.push(Candidate::Pair { key_id, secret });
        }
    };
    let push_raw = |secret: String, out: &mut Vec<Candidate>| {
        if !secret.is_empty()
            && !out
                .iter()
                .any(|existing| matches!(existing, Candidate::RawSecret(s) if *s == secret))
        {
            out.push(Candidate::RawSecret(secret));
        }
    };

    let auth_header = manifest_header_value(headers, "authorization");
    if let Some(auth) = auth_header {
        if let Some((key_id, secret)) = basic_auth_credentials(auth) {
            push_pair(key_id, secret, &mut candidates);
        }
        if let Some(token_value) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
            .or_else(|| auth.strip_prefix("BEARER "))
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if let Some((key_id, secret)) = split_key_secret(token_value) {
                push_pair(key_id, secret, &mut candidates);
            } else {
                push_raw(token_value.to_owned(), &mut candidates);
            }
        }
    }
    let api_key = manifest_header_value(headers, "x-api-key")
        .or_else(|| manifest_header_value(headers, "x-provider-api-key"))
        .or_else(|| manifest_header_value(headers, "x-fake-rails-api-key"));
    let api_secret = manifest_header_value(headers, "x-api-secret")
        .or_else(|| manifest_header_value(headers, "x-provider-api-secret"))
        .or_else(|| manifest_header_value(headers, "x-fake-rails-api-secret"));
    if let (Some(key), Some(secret)) = (api_key, api_secret) {
        let key_id = split_key_secret(key)
            .map(|(combined, _)| combined)
            .unwrap_or_else(|| key.to_owned());
        push_pair(key_id, secret.to_owned(), &mut candidates);
    }
    if let Some(key) = api_key {
        if let Some((key_id, secret)) = split_key_secret(key) {
            push_pair(key_id, secret, &mut candidates);
        } else {
            push_raw(key.to_owned(), &mut candidates);
        }
    }
    if let Some(profile) = profile {
        let values = header_values_for_profile(headers, profile);
        // Manifest-specific header pairs (e.g. X-Store-Id + X-Store-Token). Try both orders so
        // whichever header carries the apiKey and whichever carries the secret resolves.
        for (name_a, value_a) in &values {
            if let Some((key_id, secret)) = split_token_parts(value_a) {
                push_pair(key_id, secret, &mut candidates);
            }
            for (name_b, value_b) in &values {
                if name_a == name_b {
                    continue;
                }
                push_pair(value_a.clone(), value_b.clone(), &mut candidates);
                let _ = name_a;
            }
        }
        let _ = values;
    }
    candidates
}

fn row_secret_hash(state: &AppState, id: &str) -> ApiResult<Option<String>> {
    Ok(state
        .db
        .query_one_json(
            "SELECT secret_hash FROM fake_provider_credentials WHERE id = ?",
            vec![text(id.to_owned())],
        )?
        .and_then(|row| {
            row.get("secret_hash")
                .and_then(Value::as_str)
                .map(str::to_owned)
        }))
}

fn authenticate_pair_candidates(
    state: &AppState,
    contract: Option<&'static contracts::ProviderContract>,
    gateway: &str,
    plane: &str,
    headers: &BTreeMap<String, String>,
    candidates: &[Candidate],
) -> ApiResult<Option<AuthenticatedProvider>> {
    let pepper = &state.config.seeder_token;
    let merchant_header = manifest_header_value(headers, "x-pg-merchant-id")
        .or_else(|| manifest_header_value(headers, "x-merchant-id"));
    let mut last_auth_error: Option<ApiError> = None;
    for candidate in candidates {
        match candidate {
            Candidate::Pair { key_id, secret } => {
                let Some(credential) = find_by_key_id(&state.db, key_id)? else {
                    continue;
                };
                let Some(stored_hash) = row_secret_hash(state, &credential.id)? else {
                    continue;
                };
                let supplied_hash = secret_hash(pepper, &credential.key_id, secret);
                if !constant_time_eq(&supplied_hash, &stored_hash) {
                    continue;
                }
                match authorize_credential(
                    state,
                    contract,
                    &credential,
                    gateway,
                    plane,
                    merchant_header,
                ) {
                    Ok(authorized) => return Ok(Some(authorized)),
                    Err(error) => {
                        if last_auth_error.is_none() {
                            last_auth_error = Some(error);
                        }
                    }
                }
            }
            Candidate::RawSecret(secret) => {
                let rows = state.db.query_json(
                    "SELECT id, provider, merchant_id, execution_plane, label, key_id, scheme, status,
                            expires_at, rotated_from, created_at, updated_at, revoked_at, secret_hash
                     FROM fake_provider_credentials",
                    vec![],
                )?;
                for row in rows {
                    let Some(credential) = ProviderCredential::from_row(&row) else {
                        continue;
                    };
                    if !same_provider(&credential.provider, gateway) {
                        continue;
                    }
                    let stored_hash = row
                        .get("secret_hash")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let supplied_hash = secret_hash(pepper, &credential.key_id, secret);
                    if !constant_time_eq(&supplied_hash, stored_hash) {
                        continue;
                    }
                    match authorize_credential(
                        state,
                        contract,
                        &credential,
                        gateway,
                        plane,
                        merchant_header,
                    ) {
                        Ok(authorized) => return Ok(Some(authorized)),
                        Err(error) => {
                            if last_auth_error.is_none() {
                                last_auth_error = Some(error);
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(error) = last_auth_error {
        return Err(error);
    }
    Ok(None)
}

fn authenticate_access_token(
    state: &AppState,
    contract: Option<&'static contracts::ProviderContract>,
    gateway: &str,
    plane: &str,
    headers: &BTreeMap<String, String>,
    token: &str,
) -> ApiResult<Option<AuthenticatedProvider>> {
    let Some(claims) = verify_access_token(&state.config.seeder_token, token) else {
        return Ok(None);
    };
    let Some(credential) = find_credential(&state.db, &claims.credential_id)? else {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "The access token credential no longer exists",
        ));
    };
    if credential.key_id != claims.key_id {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "The access token credential binding is invalid",
        ));
    }
    if !claims.provider.eq_ignore_ascii_case(&credential.provider)
        || !claims
            .execution_plane
            .eq_ignore_ascii_case(&credential.execution_plane)
    {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "The access token binding is invalid",
        ));
    }
    // A token minted by an explicitly revoked credential is rejected; rotation grace follows the
    // credential row's overlap policy.
    let merchant_header = manifest_header_value(headers, "x-pg-merchant-id")
        .or_else(|| manifest_header_value(headers, "x-merchant-id"));
    authorize_credential(
        state,
        contract,
        &credential,
        gateway,
        plane,
        merchant_header,
    )
    .map(Some)
}

fn authenticate_request_signature(
    state: &AppState,
    contract: Option<&'static contracts::ProviderContract>,
    profile: &'static contracts::AuthProfileSpec,
    gateway: &str,
    plane: &str,
    request: &ProviderAuthRequest<'_>,
) -> ApiResult<Option<AuthenticatedProvider>> {
    let Some(signature_spec) = &profile.signature else {
        return Ok(None);
    };
    let keys = &state.config.seeder_token;
    let signature_header = signature_spec.signature_header;
    let timestamp_header = signature_spec.timestamp_header.or_else(|| {
        profile
            .headers
            .iter()
            .find(|header| {
                header
                    .format
                    .is_some_and(|format| format.contains("unix-seconds"))
            })
            .map(|header| header.name)
    });
    let key_header = profile
        .headers
        .iter()
        .find(|header| {
            header.name != signature_header
                && Some(header.name) != timestamp_header
                && header.format.is_some_and(|format| {
                    !format.contains("unix-seconds") && !format.contains("hex-hmac")
                })
        })
        .map(|header| header.name)
        .or_else(|| {
            profile
                .headers
                .iter()
                .find(|header| {
                    header.name != signature_header && Some(header.name) != timestamp_header
                })
                .map(|header| header.name)
        });
    let signature_value = manifest_header_value(request.headers, signature_header);
    let timestamp_value =
        timestamp_header.and_then(|name| manifest_header_value(request.headers, name));
    let key_value = key_header.and_then(|name| manifest_header_value(request.headers, name));
    let Some(supplied_signature) = signature_value else {
        return Ok(None);
    };
    let Some(timestamp_raw) = timestamp_value else {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            format!(
                "Missing request signature timestamp header {}",
                timestamp_header.unwrap_or("X-Timestamp")
            ),
        ));
    };
    let timestamp: i64 = timestamp_raw.trim().parse().map_err(|_| {
        ApiError::new(
            401,
            "UNAUTHENTICATED",
            "Request signature timestamp must be Unix seconds",
        )
    })?;
    let tolerance = if signature_spec.timestamp_tolerance_seconds > 0 {
        signature_spec.timestamp_tolerance_seconds
    } else {
        300
    };
    let skew = chrono::Utc::now()
        .timestamp()
        .saturating_sub(timestamp)
        .unsigned_abs();
    if skew > tolerance as u64 {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "Request signature timestamp is outside the tolerance window",
        ));
    }
    let Some(key_raw) = key_value else {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            format!(
                "Missing request signature key header {}",
                key_header.unwrap_or("X-API-KEY")
            ),
        ));
    };
    let (key_id, embedded_secret) = match split_key_secret(key_raw) {
        Some((key_id, secret)) => (key_id, Some(secret)),
        None => (key_raw.trim().to_owned(), None),
    };
    let Some(credential) = find_by_key_id(&state.db, &key_id)? else {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "Unknown provider API key",
        ));
    };
    let secret = if let Some(embedded) = embedded_secret {
        let Some(stored_hash) = row_secret_hash(state, &credential.id)? else {
            return Err(ApiError::new(
                401,
                "UNAUTHENTICATED",
                "Invalid request signature secret",
            ));
        };
        let supplied_hash = secret_hash(keys, &credential.key_id, &embedded);
        if !constant_time_eq(&supplied_hash, &stored_hash) {
            return Err(ApiError::new(
                401,
                "UNAUTHENTICATED",
                "Invalid request signature secret",
            ));
        }
        embedded
    } else if scheme_uses_signature_secret(&credential.scheme) {
        derived_signature_secret(keys, &credential.key_id)
    } else {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "Credential is not issued for request-signature authentication",
        ));
    };
    let algorithm =
        crate::crypto::CryptoAlgorithm::parse(signature_spec.algorithm).ok_or_else(|| {
            ApiError::new(
                500,
                "PROVIDER_CONTRACT_INVALID",
                format!(
                    "Unsupported request signature algorithm {}",
                    signature_spec.algorithm
                ),
            )
        })?;
    let mode =
        CanonicalizationMode::parse(signature_spec.canonicalization_mode).ok_or_else(|| {
            ApiError::new(
                500,
                "PROVIDER_CONTRACT_INVALID",
                format!(
                    "Unsupported request signature canonicalization {}",
                    signature_spec.canonicalization_mode
                ),
            )
        })?;
    let output_encoding = crate::crypto::OutputEncoding::parse(signature_spec.output_encoding)
        .ok_or_else(|| {
            ApiError::new(
                500,
                "PROVIDER_CONTRACT_INVALID",
                format!(
                    "Unsupported request signature encoding {}",
                    signature_spec.output_encoding
                ),
            )
        })?;
    let secret_encoding =
        SecretEncoding::parse(signature_spec.secret_encoding).ok_or_else(|| {
            ApiError::new(
                500,
                "PROVIDER_CONTRACT_INVALID",
                format!(
                    "Unsupported request signature secret encoding {}",
                    signature_spec.secret_encoding
                ),
            )
        })?;
    let included_fields: Vec<String> = signature_spec
        .included_fields
        .iter()
        .map(|entry| (*entry).to_owned())
        .collect();
    let excluded_fields: Vec<String> = signature_spec
        .excluded_fields
        .iter()
        .map(|entry| (*entry).to_owned())
        .collect();
    let canonical_payload = request_signature_payload(profile, request);
    let canonical = canonicalize(
        mode,
        &canonical_payload,
        &CanonicalizeOptions {
            raw_body: Some(request.raw_body),
            timestamp: Some(timestamp_raw.trim()),
            template: None,
            included_fields: if included_fields.is_empty() {
                None
            } else {
                Some(included_fields.as_slice())
            },
            excluded_fields: if excluded_fields.is_empty() {
                None
            } else {
                Some(excluded_fields.as_slice())
            },
        },
    );
    let key_bytes = match secret_encoding {
        SecretEncoding::Utf8 => secret.as_bytes().to_vec(),
        SecretEncoding::Hex => {
            let mut bytes = Vec::new();
            let chars: Vec<char> = secret.chars().collect();
            if !chars.len().is_multiple_of(2) {
                return Err(ApiError::new(
                    401,
                    "UNAUTHENTICATED",
                    "Invalid request signature secret",
                ));
            }
            let mut index = 0;
            while index < chars.len() {
                let high = chars[index].to_digit(16).ok_or_else(|| {
                    ApiError::new(401, "UNAUTHENTICATED", "Invalid request signature secret")
                })?;
                let low = chars[index + 1].to_digit(16).ok_or_else(|| {
                    ApiError::new(401, "UNAUTHENTICATED", "Invalid request signature secret")
                })?;
                bytes.push(((high << 4) | low) as u8);
                index += 2;
            }
            bytes
        }
        SecretEncoding::Base64 => base64::engine::general_purpose::STANDARD
            .decode(secret.as_bytes())
            .map_err(|_| {
                ApiError::new(401, "UNAUTHENTICATED", "Invalid request signature secret")
            })?,
        SecretEncoding::Pem => secret.as_bytes().to_vec(),
    };
    let computed_bytes = match algorithm {
        crate::crypto::CryptoAlgorithm::HmacSha256 => {
            hmac_sha256(&key_bytes, canonical.as_bytes())?
        }
        crate::crypto::CryptoAlgorithm::HmacSha512 => {
            crate::crypto::hmac_sha512(&key_bytes, canonical.as_bytes())?
        }
        _ => {
            return Err(ApiError::new(
                500,
                "PROVIDER_CONTRACT_INVALID",
                "Unsupported request signature algorithm",
            ))
        }
    };
    let computed = match output_encoding {
        crate::crypto::OutputEncoding::HexLower => hex_lower(&computed_bytes),
        crate::crypto::OutputEncoding::HexUpper => hex_lower(&computed_bytes).to_ascii_uppercase(),
        crate::crypto::OutputEncoding::Base64 => {
            base64::engine::general_purpose::STANDARD.encode(&computed_bytes)
        }
    };
    let signature_matches = match output_encoding {
        crate::crypto::OutputEncoding::HexLower | crate::crypto::OutputEncoding::HexUpper => {
            constant_time_eq(
                &computed.to_ascii_lowercase(),
                &supplied_signature.trim().to_ascii_lowercase(),
            )
        }
        crate::crypto::OutputEncoding::Base64 => {
            constant_time_eq(&computed, supplied_signature.trim())
        }
    };
    if !signature_matches {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "Request signature does not match",
        ));
    }
    let merchant_header = manifest_header_value(request.headers, "x-pg-merchant-id")
        .or_else(|| manifest_header_value(request.headers, "x-merchant-id"));
    authorize_credential(
        state,
        contract,
        &credential,
        gateway,
        plane,
        merchant_header,
    )
    .map(Some)
}

fn request_signature_payload(
    _profile: &'static contracts::AuthProfileSpec,
    request: &ProviderAuthRequest<'_>,
) -> Value {
    if request.body.is_object()
        && request
            .body
            .as_object()
            .is_some_and(|object| !object.is_empty())
    {
        return request.body.clone();
    }
    if !request.raw_body.trim().is_empty() {
        if let Ok(parsed) = serde_json::from_str::<Value>(request.raw_body) {
            if parsed.is_object() {
                return parsed;
            }
        }
    }
    // GET/DELETE requests carry no body: sign the decoded query fields (possibly none). Both
    // sides canonicalize the transmitted request fields only; method/path are transport context,
    // not signed fields.
    let mut query = serde_json::Map::new();
    for (key, value) in request.query {
        query.insert(key.clone(), Value::String(value.clone()));
    }
    Value::Object(query)
}

/// Authenticates a provider HTTP request. Returns `Ok(None)` only when authentication is neither
/// configured (`FAKE_RAILS_REQUIRE_PROVIDER_AUTH=false`) nor implied by any issued credential for
/// the provider. In production `validate()` requires the flag; test/development servers without
/// credentials keep a documented narrow compatibility waiver.
pub fn authenticate_provider_request_http(
    state: &AppState,
    gateway_code: &str,
    execution_plane: &str,
    request: &ProviderAuthRequest<'_>,
) -> ApiResult<Option<AuthenticatedProvider>> {
    let gateway = gateway_code.to_ascii_lowercase();
    let required =
        state.config.require_provider_auth || credential_exists_for_provider(&state.db, &gateway)?;
    if !required {
        return Ok(None);
    }
    let contract = contracts::provider(&gateway);
    let profiles = manifest_auth_profiles(contract);
    let headers = request.headers;

    // Manifest MUTUAL_TLS profiles authenticate by pinned client-certificate fingerprint. The
    // transport/proxy layer injects `x-fake-rails-client-cert-der` only for a verified TLS peer
    // or a trusted reverse proxy; the credential row binds the certificate to provider/plane/
    // status/expiry, so rotating or revoking the credential revokes the certificate.
    if let Some(profile) = profiles.iter().find(|profile| profile.kind == "MUTUAL_TLS") {
        let certificate_der = manifest_header_value(headers, "x-fake-rails-client-cert-der")
            .and_then(|value| {
                base64::engine::general_purpose::STANDARD
                    .decode(value.as_bytes())
                    .ok()
            });
        let mut last_error: Option<ApiError> = None;
        if let Some(der) = certificate_der {
            let fingerprint = crate::crypto::sha256_hex(&der);
            let rows = state.db.query_json(
                &format!(
                    "SELECT {SELECT_COLUMNS} FROM fake_provider_credentials \
                     WHERE client_certificate_sha256 = ? ORDER BY updated_at DESC"
                ),
                vec![text(fingerprint)],
            )?;
            let merchant_header = manifest_header_value(headers, "x-pg-merchant-id")
                .or_else(|| manifest_header_value(headers, "x-merchant-id"));
            for row in rows {
                let Some(credential) = ProviderCredential::from_row(&row) else {
                    continue;
                };
                if !same_provider(&credential.provider, &gateway) {
                    continue;
                }
                match authorize_credential(
                    state,
                    contract,
                    &credential,
                    &gateway,
                    execution_plane,
                    merchant_header,
                ) {
                    Ok(authorized) => return Ok(Some(authorized)),
                    Err(error) => {
                        if last_error.is_none() {
                            last_error = Some(error);
                        }
                    }
                }
            }
        }
        if let Some(error) = last_error {
            return Err(error);
        }
        if profile.required {
            return Err(ApiError::new(
                401,
                "UNAUTHENTICATED",
                "A valid client certificate is required for this provider",
            )
            .with_details(json!({"reason": "PROVIDER_MTLS_CERTIFICATE_REQUIRED"})));
        }
    }

    // Stateless exchanged OAuth access tokens are accepted first for TOKEN_ENDPOINT profiles.
    if let Some(auth) = manifest_header_value(headers, "authorization") {
        if let Some(token_value) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
            .or_else(|| auth.strip_prefix("BEARER "))
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if token_value.starts_with("fat1.") {
                if let Some(authorized) = authenticate_access_token(
                    state,
                    contract,
                    &gateway,
                    execution_plane,
                    headers,
                    token_value,
                )? {
                    return Ok(Some(authorized));
                }
                return Err(ApiError::new(
                    401,
                    "UNAUTHENTICATED",
                    "Invalid or expired provider access token",
                ));
            }
        }
    }

    // Manifest REQUEST_SIGNATURE profiles verify the signed canonical request body + timestamp.
    if let Some(profile) = request_signature_profile(profiles) {
        let signature_header_present = profile.signature.as_ref().is_some_and(|signature| {
            manifest_header_value(headers, signature.signature_header).is_some()
        });
        if signature_header_present {
            return authenticate_request_signature(
                state,
                contract,
                profile,
                &gateway,
                execution_plane,
                request,
            );
        }
        if profile.required {
            let presented_any = !headers.is_empty() && profiles_has_only_signature(profiles);
            if presented_any {
                return Err(ApiError::new(
                    401,
                    "UNAUTHENTICATED",
                    format!(
                        "Signed provider request required ({})",
                        profile
                            .signature
                            .as_ref()
                            .map(|signature| signature.signature_header)
                            .unwrap_or("X-Signature")
                    ),
                ));
            }
        }
    }

    let primary_profile = profiles
        .iter()
        .find(|profile| profile.required)
        .or_else(|| profiles.first());
    let candidates = collect_candidates(headers, primary_profile);
    if let Some(authorized) = authenticate_pair_candidates(
        state,
        contract,
        &gateway,
        execution_plane,
        headers,
        &candidates,
    )? {
        return Ok(Some(authorized));
    }
    let presented_credentials = headers.iter().any(|(name, value)| {
        let lower = name.to_ascii_lowercase();
        !value.trim().is_empty()
            && (lower == "authorization"
                || lower.contains("api-key")
                || lower.contains("api-secret")
                || lower.contains("token")
                || primary_profile.is_some_and(|profile| {
                    profile
                        .headers
                        .iter()
                        .any(|header| header.name.eq_ignore_ascii_case(&lower))
                }))
    });
    if presented_credentials {
        Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "Invalid provider credential",
        ))
    } else {
        Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "Provider authentication is required",
        ))
    }
}

fn profiles_has_only_signature(profiles: &'static [contracts::AuthProfileSpec]) -> bool {
    profiles
        .iter()
        .filter(|profile| profile.required)
        .all(|profile| profile.kind == "REQUEST_SIGNATURE")
}

/// Validates OAuth-style client credentials for a TOKEN_ENDPOINT profile (token endpoint body).
pub fn verify_client_credentials(
    state: &AppState,
    contract: Option<&'static contracts::ProviderContract>,
    gateway_code: &str,
    execution_plane: &str,
    client_id: &str,
    client_secret: &str,
) -> ApiResult<ProviderCredential> {
    let gateway = gateway_code.to_ascii_lowercase();
    let credential = find_by_key_id(&state.db, client_id.trim())?.ok_or_else(|| {
        ApiError::new(401, "UNAUTHENTICATED", "Invalid client_id or client_secret")
    })?;
    let stored_hash = row_secret_hash(state, &credential.id)?.unwrap_or_default();
    let supplied_hash = secret_hash(
        &state.config.seeder_token,
        &credential.key_id,
        client_secret,
    );
    if !constant_time_eq(&supplied_hash, &stored_hash) {
        return Err(ApiError::new(
            401,
            "UNAUTHENTICATED",
            "Invalid client_id or client_secret",
        ));
    }
    if !same_provider(&credential.provider, &gateway) {
        return Err(ApiError::new(
            403,
            "FORBIDDEN_CREDENTIAL",
            "The provider credential is not valid for this provider",
        ));
    }
    if credential.execution_plane != execution_plane {
        return Err(ApiError::new(
            403,
            "FORBIDDEN_CREDENTIAL",
            "The provider credential is not valid for this execution plane",
        ));
    }
    if credential.status == STATUS_REVOKED && !rotation_grace_active(state, contract, &credential)?
    {
        return Err(ApiError::new(
            403,
            "FORBIDDEN_CREDENTIAL",
            "The provider credential has been revoked",
        ));
    }
    if is_expired(&credential) {
        return Err(ApiError::new(
            403,
            "FORBIDDEN_CREDENTIAL",
            "The provider credential has expired",
        ));
    }
    Ok(credential)
}

/// Backwards-compatible wrapper for callers/tests that only have a header map (no body). Request
/// signature profiles cannot be verified through this entry point; use
/// [`authenticate_provider_request_http`].
pub fn authenticate_provider_request(
    state: &AppState,
    gateway_code: &str,
    execution_plane: &str,
    headers: &BTreeMap<String, String>,
) -> ApiResult<Option<AuthenticatedProvider>> {
    let empty_query = BTreeMap::new();
    let empty_body = Value::Null;
    authenticate_provider_request_http(
        state,
        gateway_code,
        execution_plane,
        &ProviderAuthRequest {
            headers,
            method: "",
            path: "",
            query: &empty_query,
            body: &empty_body,
            raw_body: "",
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn state_with_config(config: Config) -> AppState {
        AppState::new(config).expect("state")
    }

    fn state() -> AppState {
        state_with_config(Config::test_config(":memory:"))
    }

    fn headers(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn issue_rotate_revoke_lifecycle_and_hashing() {
        let state = state();
        let issued = issue_credential(
            &state.db,
            &state.config.seeder_token,
            &IssueInput {
                provider: "edfali".to_owned(),
                merchant_id: None,
                execution_plane: "SANDBOX".to_owned(),
                label: Some("test".to_owned()),
                scheme: None,
                expires_in_seconds: None,
            },
        )
        .expect("issue");
        assert_eq!(issued.credential.status, "ACTIVE");
        assert!(issued.token.contains('.'));
        let stored = state
            .db
            .query_one_json(
                "SELECT secret_hash FROM fake_provider_credentials WHERE id = ?",
                vec![text(issued.credential.id.clone())],
            )
            .expect("row")
            .expect("found");
        let stored_hash = stored["secret_hash"].as_str().expect("hash");
        assert!(!stored_hash.contains(&issued.secret));
        assert_eq!(
            stored_hash,
            secret_hash(
                &state.config.seeder_token,
                &issued.credential.key_id,
                &issued.secret
            )
        );
        let listed = list_credentials(&state.db, Some("SANDBOX"), None).expect("list");
        assert_eq!(listed.len(), 1);
        assert!(!listed[0].json().to_string().contains(stored_hash));

        let rotated = rotate_credential(
            &state.db,
            &state.config.seeder_token,
            &issued.credential.id,
            Some("SANDBOX"),
        )
        .expect("rotate");
        assert_ne!(rotated.credential.key_id, issued.credential.key_id);
        assert_eq!(
            rotated.credential.rotated_from.as_deref(),
            Some(issued.credential.id.as_str())
        );
        let old = find_credential(&state.db, &issued.credential.id)
            .expect("old")
            .expect("found");
        assert_eq!(old.status, "REVOKED");
        let revoked =
            revoke_credential(&state.db, &rotated.credential.id, Some("SANDBOX")).expect("revoke");
        assert_eq!(revoked.status, "REVOKED");
        assert!(revoke_credential(&state.db, &rotated.credential.id, Some("LIVE")).is_err());
    }

    #[test]
    fn auth_missing_invalid_revoked_rotated_expired_and_scope() {
        let mut config = Config::test_config(":memory:");
        config.require_provider_auth = false;
        let state = state_with_config(config);
        // No credential + flag off = legacy allowed.
        let none = authenticate_provider_request(&state, "edfali", "SANDBOX", &BTreeMap::new())
            .expect("legacy");
        assert!(none.is_none());

        // Wildcard credentials in both planes make auth required for every provider/plane so the
        // wrong-provider and wrong-plane scope denials below are exercised.
        for plane in ["SANDBOX", "LIVE"] {
            issue_credential(
                &state.db,
                &state.config.seeder_token,
                &IssueInput {
                    provider: "*".to_owned(),
                    merchant_id: None,
                    execution_plane: plane.to_owned(),
                    label: Some("wildcard".to_owned()),
                    scheme: None,
                    expires_in_seconds: None,
                },
            )
            .expect("wildcard credential");
        }

        let issued = issue_credential(
            &state.db,
            &state.config.seeder_token,
            &IssueInput {
                provider: "edfali".to_owned(),
                merchant_id: None,
                execution_plane: "SANDBOX".to_owned(),
                label: None,
                scheme: None,
                expires_in_seconds: None,
            },
        )
        .expect("issue");
        // Once a credential exists, the provider requires auth even with flag off.
        let err = authenticate_provider_request(&state, "edfali", "SANDBOX", &BTreeMap::new())
            .expect_err("missing");
        assert_eq!(err.status, 401);
        assert_eq!(err.code, "UNAUTHENTICATED");

        let bearer = headers(&[("authorization", &format!("Bearer {}", issued.token))]);
        let ok = authenticate_provider_request(&state, "edfali", "SANDBOX", &bearer)
            .expect("auth")
            .expect("principal");
        assert_eq!(ok.key_id, issued.credential.key_id);

        let split = headers(&[
            ("x-api-key", &issued.credential.key_id),
            ("x-api-secret", &issued.secret),
        ]);
        assert!(
            authenticate_provider_request(&state, "edfali", "SANDBOX", &split)
                .expect("auth")
                .is_some()
        );

        let bad = headers(&[(
            "authorization",
            &format!("Bearer {}.wrong-secret", issued.credential.key_id),
        )]);
        let err =
            authenticate_provider_request(&state, "edfali", "SANDBOX", &bad).expect_err("bad");
        assert_eq!(err.status, 401);
        assert_eq!(err.code, "UNAUTHENTICATED");

        // Wrong provider/plane scope is denied (including a SANDBOX credential used with LIVE).
        let err =
            authenticate_provider_request(&state, "sadad", "SANDBOX", &bearer).expect_err("scope");
        assert_eq!(err.status, 403);
        assert_eq!(err.code, "FORBIDDEN_CREDENTIAL");
        let err =
            authenticate_provider_request(&state, "edfali", "LIVE", &bearer).expect_err("scope");
        assert_eq!(err.status, 403);
        assert_eq!(err.code, "FORBIDDEN_CREDENTIAL");
        // Missing auth on a plane where no credential was issued still fails closed because the
        // provider has credentials configured in the other plane.
        let err = authenticate_provider_request(&state, "edfali", "LIVE", &BTreeMap::new())
            .expect_err("requires auth");
        assert_eq!(err.status, 401);
        assert_eq!(err.code, "UNAUTHENTICATED");

        // Rotated credential: old key revoked (403), new works.
        let rotated = rotate_credential(
            &state.db,
            &state.config.seeder_token,
            &issued.credential.id,
            None,
        )
        .expect("rotate");
        let err = authenticate_provider_request(&state, "edfali", "SANDBOX", &bearer)
            .expect_err("revoked");
        assert_eq!(err.status, 403);
        assert_eq!(err.code, "FORBIDDEN_CREDENTIAL");
        let new_bearer = headers(&[("authorization", &format!("Bearer {}", rotated.token))]);
        assert!(
            authenticate_provider_request(&state, "edfali", "SANDBOX", &new_bearer)
                .expect("rotated")
                .is_some()
        );
        // Raw secret bearer also works.
        let raw = headers(&[("authorization", &format!("Bearer {}", rotated.secret))]);
        assert!(
            authenticate_provider_request(&state, "edfali", "SANDBOX", &raw)
                .expect("raw")
                .is_some()
        );

        // Merchant-scoped credential requires the matching merchant header.
        let merchant_cred = issue_credential(
            &state.db,
            &state.config.seeder_token,
            &IssueInput {
                provider: "sadad".to_owned(),
                merchant_id: Some("11111111-1111-4111-8111-111111111111".to_owned()),
                execution_plane: "SANDBOX".to_owned(),
                label: None,
                scheme: None,
                expires_in_seconds: None,
            },
        )
        .expect("merchant cred");
        let merchant_bearer =
            headers(&[("authorization", &format!("Bearer {}", merchant_cred.token))]);
        assert_eq!(
            authenticate_provider_request(&state, "sadad", "SANDBOX", &merchant_bearer)
                .expect_err("merchant required")
                .status,
            403
        );
        let mut with_merchant = merchant_bearer.clone();
        with_merchant.insert(
            "x-pg-merchant-id".to_owned(),
            "11111111-1111-4111-8111-111111111111".to_owned(),
        );
        assert!(
            authenticate_provider_request(&state, "sadad", "SANDBOX", &with_merchant)
                .expect("merchant ok")
                .is_some()
        );

        // Expired credential is denied.
        let expired = issue_credential(
            &state.db,
            &state.config.seeder_token,
            &IssueInput {
                provider: "edfali".to_owned(),
                merchant_id: None,
                execution_plane: "SANDBOX".to_owned(),
                label: None,
                scheme: None,
                expires_in_seconds: Some(60),
            },
        )
        .expect("expired cred");
        state
            .db
            .execute(
                "UPDATE fake_provider_credentials SET expires_at = '2000-01-01T00:00:00.000Z' WHERE id = ?",
                vec![text(expired.credential.id.clone())],
            )
            .expect("expire");
        let expired_bearer = headers(&[("authorization", &format!("Bearer {}", expired.token))]);
        let err = authenticate_provider_request(&state, "edfali", "SANDBOX", &expired_bearer)
            .expect_err("expired");
        assert_eq!(err.status, 403);
        assert_eq!(err.code, "FORBIDDEN_CREDENTIAL");
    }

    #[test]
    fn bootstrap_env_credential_is_hashed_and_wildcard() {
        let mut config = Config::test_config(":memory:");
        config.provider_api_key = Some("frk_bootstrap_test".to_owned());
        config.provider_api_secret = Some("bootstrap-secret-M9x2Qp7Lm4Tz8Rv3".to_owned());
        config.require_provider_auth = false;
        let state = state_with_config(config);
        let count = state
            .db
            .count("SELECT COUNT(*) FROM fake_provider_credentials", vec![])
            .expect("count");
        assert_eq!(count, 1);
        let row = state
            .db
            .query_one_json("SELECT * FROM fake_provider_credentials", vec![])
            .expect("row")
            .expect("found");
        assert_eq!(row["provider"], "*");
        assert!(!row["secret_hash"]
            .as_str()
            .unwrap_or_default()
            .contains("bootstrap-secret"));
        let bearer = headers(&[(
            "authorization",
            "Bearer frk_bootstrap_test.bootstrap-secret-M9x2Qp7Lm4Tz8Rv3",
        )]);
        assert!(
            authenticate_provider_request(&state, "edfali", "SANDBOX", &bearer)
                .expect("auth")
                .is_some()
        );
        // Production validates secured provider auth (with the production PostgreSQL store).
        let mut prod = Config::test_config(":memory:");
        prod.node_env = "production".to_owned();
        prod.store_mode = "postgres".to_owned();
        prod.database_url =
            Some("postgresql://fake_rails:secret@127.0.0.1:5432/fake_rails".to_owned());
        prod.control_token = Some("control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd".to_owned());
        prod.require_provider_auth = false;
        assert_eq!(
            prod.validate().expect_err("prod").code,
            "FAKE_RAILS_INSECURE_PROVIDER_AUTH"
        );
        prod.require_provider_auth = true;
        assert!(prod.validate().is_ok());
    }

    #[test]
    fn manifest_rotation_overlap_grace_and_explicit_revoke() {
        let mut config = Config::test_config(":memory:");
        config.require_provider_auth = true;
        config.provider_rotation_overlap_seconds = None;
        let state = state_with_config(config);
        let issued = issue_credential(
            &state.db,
            &state.config.seeder_token,
            &IssueInput {
                provider: "edfali".to_owned(),
                merchant_id: None,
                execution_plane: "SANDBOX".to_owned(),
                label: None,
                scheme: None,
                expires_in_seconds: None,
            },
        )
        .expect("issue");
        let old_bearer = headers(&[("authorization", &format!("Bearer {}", issued.token))]);
        assert!(
            authenticate_provider_request(&state, "edfali", "SANDBOX", &old_bearer)
                .expect("old")
                .is_some()
        );

        // Rotated old credential remains usable during the manifest overlap window because a
        // child credential references it via rotated_from.
        let rotated = rotate_credential(
            &state.db,
            &state.config.seeder_token,
            &issued.credential.id,
            Some("SANDBOX"),
        )
        .expect("rotate");
        assert!(
            authenticate_provider_request(&state, "edfali", "SANDBOX", &old_bearer)
                .expect("grace")
                .is_some()
        );
        let new_bearer = headers(&[("authorization", &format!("Bearer {}", rotated.token))]);
        assert!(
            authenticate_provider_request(&state, "edfali", "SANDBOX", &new_bearer)
                .expect("new")
                .is_some()
        );

        // Explicit revoke without a child fails immediately even while overlap is configured.
        let standalone = issue_credential(
            &state.db,
            &state.config.seeder_token,
            &IssueInput {
                provider: "edfali".to_owned(),
                merchant_id: None,
                execution_plane: "SANDBOX".to_owned(),
                label: None,
                scheme: None,
                expires_in_seconds: None,
            },
        )
        .expect("standalone");
        let standalone_bearer =
            headers(&[("authorization", &format!("Bearer {}", standalone.token))]);
        revoke_credential(&state.db, &standalone.credential.id, Some("SANDBOX")).expect("revoke");
        let error = authenticate_provider_request(&state, "edfali", "SANDBOX", &standalone_bearer)
            .expect_err("explicit revoke");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "FORBIDDEN_CREDENTIAL");

        // Token-endpoint credentials follow the same overlap and every request re-reads the row.
        let cbl = issue_credential(
            &state.db,
            &state.config.seeder_token,
            &IssueInput {
                provider: "cbl_lypay".to_owned(),
                merchant_id: None,
                execution_plane: "SANDBOX".to_owned(),
                label: None,
                scheme: None,
                expires_in_seconds: None,
            },
        )
        .expect("cbl");
        assert_eq!(cbl.credential.scheme, "TOKEN_ENDPOINT");
        let contract = contracts::provider("cbl_lypay");
        assert!(verify_client_credentials(
            &state,
            contract,
            "cbl_lypay",
            "SANDBOX",
            &cbl.credential.key_id,
            &cbl.secret,
        )
        .is_ok());
        let old_token = issue_access_token(&state.config.seeder_token, &cbl.credential, 3600);
        let token_headers = headers(&[("authorization", &format!("Bearer {old_token}"))]);
        assert!(
            authenticate_provider_request(&state, "cbl_lypay", "SANDBOX", &token_headers)
                .expect("token")
                .is_some()
        );
        let cbl_rotated = rotate_credential(
            &state.db,
            &state.config.seeder_token,
            &cbl.credential.id,
            Some("SANDBOX"),
        )
        .expect("rotate cbl");
        assert!(verify_client_credentials(
            &state,
            contract,
            "cbl_lypay",
            "SANDBOX",
            &cbl.credential.key_id,
            &cbl.secret,
        )
        .is_ok());
        assert!(verify_client_credentials(
            &state,
            contract,
            "cbl_lypay",
            "SANDBOX",
            &cbl_rotated.credential.key_id,
            &cbl_rotated.secret,
        )
        .is_ok());
        assert!(
            authenticate_provider_request(&state, "cbl_lypay", "SANDBOX", &token_headers)
                .expect("token grace")
                .is_some()
        );
    }

    #[test]
    fn explicit_revoke_ends_grace_and_bootstrap_revocation_survives_restart() {
        let mut config = Config::test_config(":memory:");
        config.require_provider_auth = true;
        config.provider_rotation_overlap_seconds = None;
        let state = state_with_config(config);
        let issue = || {
            issue_credential(
                &state.db,
                &state.config.seeder_token,
                &IssueInput {
                    provider: "edfali".to_owned(),
                    merchant_id: None,
                    execution_plane: "SANDBOX".to_owned(),
                    label: None,
                    scheme: None,
                    expires_in_seconds: None,
                },
            )
            .expect("issue")
        };
        // Revoking the already-REVOKED old credential ends rotation overlap immediately.
        let old = issue();
        let old_bearer = headers(&[("authorization", &format!("Bearer {}", old.token))]);
        let rotated = rotate_credential(
            &state.db,
            &state.config.seeder_token,
            &old.credential.id,
            Some("SANDBOX"),
        )
        .expect("rotate");
        assert!(
            authenticate_provider_request(&state, "edfali", "SANDBOX", &old_bearer)
                .expect("grace")
                .is_some()
        );
        revoke_credential(&state.db, &old.credential.id, Some("SANDBOX")).expect("revoke old");
        let denied = authenticate_provider_request(&state, "edfali", "SANDBOX", &old_bearer)
            .expect_err("explicit revoke ends grace");
        assert_eq!(denied.code, "FORBIDDEN_CREDENTIAL");
        let rotated_bearer = headers(&[("authorization", &format!("Bearer {}", rotated.token))]);
        assert!(
            authenticate_provider_request(&state, "edfali", "SANDBOX", &rotated_bearer)
                .expect("child still active")
                .is_some()
        );

        // Revoking the replacement child also cancels the old credential's grace.
        let old2 = issue();
        let old2_bearer = headers(&[("authorization", &format!("Bearer {}", old2.token))]);
        let child2 = rotate_credential(
            &state.db,
            &state.config.seeder_token,
            &old2.credential.id,
            Some("SANDBOX"),
        )
        .expect("rotate 2");
        assert!(
            authenticate_provider_request(&state, "edfali", "SANDBOX", &old2_bearer)
                .expect("grace 2")
                .is_some()
        );
        revoke_credential(&state.db, &child2.credential.id, Some("SANDBOX")).expect("revoke child");
        let denied2 = authenticate_provider_request(&state, "edfali", "SANDBOX", &old2_bearer)
            .expect_err("revoked child cancels grace");
        assert_eq!(denied2.code, "FORBIDDEN_CREDENTIAL");

        // The bootstrap credential never resurrects on restart after explicit revocation.
        let mut bootstrap = Config::test_config(":memory:");
        bootstrap.provider_api_key = Some("frk_bootstrap_revoke".to_owned());
        bootstrap.provider_api_secret = Some("bootstrap-secret-M9x2Qp7Lm4Tz8Rv3".to_owned());
        bootstrap.require_provider_auth = false;
        let boot_state = state_with_config(bootstrap);
        let row = boot_state
            .db
            .query_one_json("SELECT id FROM fake_provider_credentials", vec![])
            .expect("bootstrap row")
            .expect("exists");
        let id = row["id"].as_str().expect("id").to_owned();
        revoke_credential(&boot_state.db, &id, Some("SANDBOX")).expect("revoke bootstrap");
        ensure_bootstrap_credential(&boot_state.db, &boot_state.config).expect("rerun bootstrap");
        let after = find_credential(&boot_state.db, &id)
            .expect("lookup")
            .expect("exists");
        assert_eq!(after.status, STATUS_REVOKED);
        assert!(after.revoked_at.is_some());
    }

    #[test]
    fn provider_credential_merchant_scope_is_enforced() {
        use crate::db::Transaction;
        let stamp = "2026-06-01T10:00:00.000Z".to_owned();
        let tx = Transaction {
            id: "tx-scope".to_owned(),
            gateway_code: "edfali".to_owned(),
            rail_code: "edfali".to_owned(),
            execution_plane: "SANDBOX".to_owned(),
            env: "SANDBOX".to_owned(),
            our_reference: "SCOPE-1".to_owned(),
            provider_reference: "PRV-SCOPE-1".to_owned(),
            network_reference: None,
            idempotency_key: None,
            requested_amount_wire: "10.0000".to_owned(),
            normalized_amount_lyd: "10.0000".to_owned(),
            settled_amount_lyd: None,
            gateway_fee_lyd: "0.1000".to_owned(),
            currency: "LYD".to_owned(),
            collection_mode: "OTP_PULL".to_owned(),
            customer_identifier_masked: None,
            expected_otp: Some("123456".to_owned()),
            merchant_id: Some("merchant-a".to_owned()),
            qr_payload: None,
            deep_link_url: None,
            redirect_url: None,
            account_id: None,
            held_amount_lyd: None,
            status: "INITIATED".to_owned(),
            assigned_fail_phase: None,
            assigned_failure_mode: None,
            inquiry_override_status: None,
            return_url: None,
            cancel_url: None,
            webhook_url: None,
            is_seeded_historical: 0,
            created_at: stamp.clone(),
            updated_at: stamp,
        };
        assert!(crate::rails::enforce_provider_merchant_scope(&tx, None).is_ok());
        assert!(crate::rails::enforce_provider_merchant_scope(&tx, Some("merchant-a")).is_ok());
        let error = crate::rails::enforce_provider_merchant_scope(&tx, Some("merchant-b"))
            .expect_err("other merchant denied");
        assert_eq!(error.status, 403);
        assert_eq!(error.code, "FORBIDDEN_CREDENTIAL");
    }

    #[test]
    fn request_signature_profile_checks_timestamp_body_and_signature() {
        let mut config = Config::test_config(":memory:");
        config.require_provider_auth = true;
        let state = state_with_config(config);
        let issued = issue_credential(
            &state.db,
            &state.config.seeder_token,
            &IssueInput {
                provider: "gpay_libya".to_owned(),
                merchant_id: None,
                execution_plane: "SANDBOX".to_owned(),
                label: None,
                scheme: None,
                expires_in_seconds: None,
            },
        )
        .expect("issue");
        assert_eq!(issued.credential.scheme, "REQUEST_SIGNATURE");
        let body = json!({"reference": "SIG-1", "amount": "10.00", "currency": "LYD"});
        let canonical = "amount=10.00&currency=LYD&reference=SIG-1";
        let signature = crate::crypto::hex_lower(
            &crate::crypto::hmac_sha256(issued.secret.as_bytes(), canonical.as_bytes())
                .expect("hmac"),
        );
        let query = BTreeMap::new();
        let now = chrono::Utc::now().timestamp().to_string();
        let mut current = headers(&[
            ("x-api-key", &issued.credential.key_id),
            ("x-timestamp", &now),
            ("x-signature", &signature),
        ]);
        let request = ProviderAuthRequest {
            headers: &current,
            method: "POST",
            path: "/request",
            query: &query,
            body: &body,
            raw_body: canonical,
        };
        assert!(
            authenticate_provider_request_http(&state, "gpay_libya", "SANDBOX", &request)
                .expect("signed")
                .is_some()
        );

        // Stale timestamp is rejected.
        current.insert("x-timestamp".to_owned(), "1".to_owned());
        let request = ProviderAuthRequest {
            headers: &current,
            method: "POST",
            path: "/request",
            query: &query,
            body: &body,
            raw_body: canonical,
        };
        let stale = authenticate_provider_request_http(&state, "gpay_libya", "SANDBOX", &request)
            .expect_err("stale");
        assert_eq!(stale.status, 401);

        // Missing timestamp is rejected.
        current.remove("x-timestamp");
        let request = ProviderAuthRequest {
            headers: &current,
            method: "POST",
            path: "/request",
            query: &query,
            body: &body,
            raw_body: canonical,
        };
        let missing = authenticate_provider_request_http(&state, "gpay_libya", "SANDBOX", &request)
            .expect_err("missing");
        assert_eq!(missing.status, 401);

        // Tampered body/signature is rejected.
        current.insert("x-timestamp".to_owned(), now.clone());
        current.insert("x-signature".to_owned(), "00".repeat(32));
        let request = ProviderAuthRequest {
            headers: &current,
            method: "POST",
            path: "/request",
            query: &query,
            body: &body,
            raw_body: canonical,
        };
        let tampered =
            authenticate_provider_request_http(&state, "gpay_libya", "SANDBOX", &request)
                .expect_err("tampered");
        assert_eq!(tampered.status, 401);

        // Signed GET requests transmit no body: the canonical payload is the query fields
        // (empty when there is no query), never synthetic method/path fields.
        let get_signature = crate::crypto::hex_lower(
            &crate::crypto::hmac_sha256(issued.secret.as_bytes(), b"").expect("hmac"),
        );
        let get_headers = headers(&[
            ("x-api-key", &issued.credential.key_id),
            ("x-timestamp", &now),
            ("x-signature", &get_signature),
        ]);
        let empty_query = BTreeMap::new();
        let empty_body = Value::Null;
        let get_request = ProviderAuthRequest {
            headers: &get_headers,
            method: "GET",
            path: "/credential/check",
            query: &empty_query,
            body: &empty_body,
            raw_body: "",
        };
        assert!(
            authenticate_provider_request_http(&state, "gpay_libya", "SANDBOX", &get_request)
                .expect("empty query signed GET")
                .is_some()
        );

        let mut query = BTreeMap::new();
        query.insert("reference".to_owned(), "R-1".to_owned());
        let query_signature = crate::crypto::hex_lower(
            &crate::crypto::hmac_sha256(issued.secret.as_bytes(), b"reference=R-1").expect("hmac"),
        );
        let query_headers = headers(&[
            ("x-api-key", &issued.credential.key_id),
            ("x-timestamp", &now),
            ("x-signature", &query_signature),
        ]);
        let query_request = ProviderAuthRequest {
            headers: &query_headers,
            method: "GET",
            path: "/status/R-1",
            query: &query,
            body: &empty_body,
            raw_body: "",
        };
        assert!(authenticate_provider_request_http(
            &state,
            "gpay_libya",
            "SANDBOX",
            &query_request
        )
        .expect("query signed GET")
        .is_some());
    }

    #[test]
    fn request_signature_rejects_forged_embedded_secret() {
        let mut config = Config::test_config(":memory:");
        config.require_provider_auth = true;
        let state = state_with_config(config);
        let issued = issue_credential(
            &state.db,
            &state.config.seeder_token,
            &IssueInput {
                provider: "gpay_libya".to_owned(),
                merchant_id: None,
                execution_plane: "SANDBOX".to_owned(),
                label: None,
                scheme: None,
                expires_in_seconds: None,
            },
        )
        .expect("issue");
        let body = json!({"reference": "FORGE-1", "amount": "10.00"});
        let canonical = "amount=10.00&reference=FORGE-1";
        let forged_secret = "attacker-chosen-secret";
        let forged_signature = crate::crypto::hex_lower(
            &crate::crypto::hmac_sha256(forged_secret.as_bytes(), canonical.as_bytes())
                .expect("hmac"),
        );
        let forged_key = format!("{}.{forged_secret}", issued.credential.key_id);
        let now = chrono::Utc::now().timestamp().to_string();
        let forged_headers = headers(&[
            ("x-api-key", &forged_key),
            ("x-timestamp", &now),
            ("x-signature", &forged_signature),
        ]);
        let query = BTreeMap::new();
        let forged_request = ProviderAuthRequest {
            headers: &forged_headers,
            method: "POST",
            path: "/request",
            query: &query,
            body: &body,
            raw_body: canonical,
        };
        let err =
            authenticate_provider_request_http(&state, "gpay_libya", "SANDBOX", &forged_request)
                .expect_err("forged embedded secret must be rejected");
        assert_eq!(err.status, 401);
    }
}
