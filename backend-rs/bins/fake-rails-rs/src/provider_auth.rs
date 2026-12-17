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
use crate::crypto::{constant_time_eq, hex_lower, hmac_sha256};
use crate::db::{now_iso, text, uuid_v7, Db};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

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
        })
    }
}

#[derive(Debug, Clone)]
pub struct IssuedCredential {
    pub credential: ProviderCredential,
    /// Plaintext secret returned exactly once by issue/rotate.
    pub secret: String,
    /// `key_id.secret` convenience token accepted as `Authorization: Bearer`.
    pub token: String,
}

impl IssuedCredential {
    #[must_use]
    pub fn json(&self) -> Value {
        json!({
            "credential": self.credential.json(),
            "keyId": self.credential.key_id,
            "apiKey": self.credential.key_id,
            "secret": self.secret,
            "apiSecret": self.secret,
            "token": self.token,
        })
    }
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

const SELECT_COLUMNS: &str = "id, provider, merchant_id, execution_plane, label, key_id, scheme, status, expires_at, rotated_from, created_at, updated_at, revoked_at";

pub fn list_credentials(
    db: &Db,
    plane: Option<&str>,
    provider: Option<&str>,
) -> ApiResult<Vec<ProviderCredential>> {
    let mut clauses: Vec<String> = Vec::new();
    let mut params: Vec<rusqlite::types::Value> = Vec::new();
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

fn find_by_key_id(db: &Db, key_id: &str) -> ApiResult<Option<ProviderCredential>> {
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
    let scheme = input
        .scheme
        .as_deref()
        .unwrap_or("API_KEY")
        .trim()
        .to_ascii_uppercase();
    if !matches!(scheme.as_str(), "API_KEY" | "BEARER" | "HMAC") {
        return Err(ApiError::new(
            400,
            "INVALID_CREDENTIAL_SCHEME",
            "scheme must be API_KEY, BEARER or HMAC",
        ));
    }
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
    let secret = random_token(SECRET_PREFIX);
    let token = format!("{key_id}{TOKEN_SEPARATOR}{secret}");
    let hash = secret_hash(pepper, &key_id, &secret);
    let now = now_iso();
    let expires_at = input.expires_in_seconds.map(|seconds| {
        (chrono::Utc::now() + chrono::Duration::seconds(seconds))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    });
    db.execute(
        "INSERT INTO fake_provider_credentials
           (id, provider, merchant_id, execution_plane, label, key_id, scheme, secret_hash,
            status, expires_at, rotated_from, created_at, updated_at, revoked_at)
         VALUES (?,?,?,?,?,?,?,?,?,?,NULL,?,?,NULL)",
        vec![
            text(id.clone()),
            text(provider.clone()),
            input
                .merchant_id
                .clone()
                .map_or(rusqlite::types::Value::Null, text),
            text(plane),
            input
                .label
                .clone()
                .map_or(rusqlite::types::Value::Null, text),
            text(key_id.clone()),
            text(scheme.clone()),
            text(hash),
            text(STATUS_ACTIVE),
            expires_at.map_or(rusqlite::types::Value::Null, text),
            text(now.clone()),
            text(now.clone()),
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
    })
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
    let secret = random_token(SECRET_PREFIX);
    let token = format!("{key_id}{TOKEN_SEPARATOR}{secret}");
    let hash = secret_hash(pepper, &key_id, &secret);
    let now = now_iso();
    let new_id = uuid_v7();
    let mut expires_at = current.expires_at.clone();
    if let Some(existing) = &current.expires_at {
        if existing.as_str() <= now.as_str() {
            return Err(ApiError::new(
                403,
                "PROVIDER_CREDENTIAL_EXPIRED",
                "An expired credential cannot be rotated; issue a new credential",
            ));
        }
        expires_at = Some(existing.clone());
    }
    db.transaction(|connection| {
        connection.execute(
            "UPDATE fake_provider_credentials SET status = ?, revoked_at = ?, updated_at = ?
             WHERE id = ? AND status = ?",
            rusqlite::params![STATUS_REVOKED, now, now_iso(), current.id, STATUS_ACTIVE],
        )?;
        connection.execute(
            "INSERT INTO fake_provider_credentials
               (id, provider, merchant_id, execution_plane, label, key_id, scheme, secret_hash,
                status, expires_at, rotated_from, created_at, updated_at, revoked_at)
             VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,NULL)",
            rusqlite::params![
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
    if current.status != STATUS_REVOKED {
        let now = now_iso();
        db.execute(
            "UPDATE fake_provider_credentials SET status = ?, revoked_at = ?, updated_at = ? WHERE id = ?",
            vec![text(STATUS_REVOKED), text(now.clone()), text(now), text(id)],
        )?;
    }
    find_credential(db, id)?.ok_or_else(|| {
        ApiError::new(
            404,
            "CREDENTIAL_NOT_FOUND",
            format!("Credential {id} not found"),
        )
    })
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
        "SELECT id, provider, execution_plane FROM fake_provider_credentials WHERE key_id = ?",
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
        // Keep the deterministic bootstrap secret authoritative for this key id.
        db.execute(
            "UPDATE fake_provider_credentials SET secret_hash = ?, status = ?, updated_at = ? WHERE key_id = ?",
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

fn same_provider(credential_provider: &str, gateway_code: &str) -> bool {
    if credential_provider == "*" {
        return true;
    }
    let left = credential_provider.trim().to_ascii_lowercase();
    let right = gateway_code.trim().to_ascii_lowercase();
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

fn header<'a>(headers: &'a BTreeMap<String, String>, name: &str) -> Option<&'a str> {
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

enum PresentedCredential {
    KeyPair { key_id: String, secret: String },
    SecretOnly { secret: String },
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

fn extract_presented(headers: &BTreeMap<String, String>) -> Option<PresentedCredential> {
    let api_key = header(headers, "x-api-key")
        .or_else(|| header(headers, "x-provider-api-key"))
        .or_else(|| header(headers, "x-fake-rails-api-key"));
    let api_secret = header(headers, "x-api-secret")
        .or_else(|| header(headers, "x-provider-api-secret"))
        .or_else(|| header(headers, "x-fake-rails-api-secret"));
    let bearer_token = header(headers, "authorization").and_then(|auth| {
        auth.strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
            .or_else(|| auth.strip_prefix("BEARER "))
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    });
    if let (Some(key), Some(secret)) = (api_key, api_secret) {
        let key_id = split_key_secret(key)
            .map(|(combined_key, _)| combined_key)
            .unwrap_or_else(|| key.to_owned());
        return Some(PresentedCredential::KeyPair {
            key_id,
            secret: secret.to_owned(),
        });
    }
    if let (Some(token_value), Some(secret)) = (bearer_token.as_deref(), api_secret) {
        let key_id = split_key_secret(token_value)
            .map(|(combined_key, _)| combined_key)
            .unwrap_or_else(|| token_value.to_owned());
        return Some(PresentedCredential::KeyPair {
            key_id,
            secret: secret.to_owned(),
        });
    }
    if let Some(key) = api_key {
        if let Some((key_id, secret)) = split_key_secret(key) {
            return Some(PresentedCredential::KeyPair { key_id, secret });
        }
        return Some(PresentedCredential::SecretOnly {
            secret: key.to_owned(),
        });
    }
    if let Some(auth) = header(headers, "authorization") {
        if let Some((key_id, secret)) = basic_auth_credentials(auth) {
            return Some(PresentedCredential::KeyPair { key_id, secret });
        }
        let token_value = bearer_token?;
        if let Some((key_id, secret)) = split_key_secret(&token_value) {
            return Some(PresentedCredential::KeyPair { key_id, secret });
        }
        return Some(PresentedCredential::SecretOnly {
            secret: token_value,
        });
    }
    None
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

fn authorize_credential(
    credential: &ProviderCredential,
    gateway_code: &str,
    plane: &str,
    merchant_header: Option<&str>,
) -> ApiResult<AuthenticatedProvider> {
    if credential.status == STATUS_REVOKED {
        return Err(ApiError::new(
            403,
            "PROVIDER_CREDENTIAL_REVOKED",
            "The provider credential has been revoked",
        ));
    }
    if is_expired(credential) {
        return Err(ApiError::new(
            403,
            "PROVIDER_CREDENTIAL_EXPIRED",
            "The provider credential has expired",
        ));
    }
    let gateway = gateway_code.to_ascii_lowercase();
    if !same_provider(&credential.provider, &gateway) {
        return Err(ApiError::new(
            403,
            "PROVIDER_CREDENTIAL_SCOPE_DENIED",
            "The provider credential is not valid for this provider",
        ));
    }
    if credential.execution_plane != plane {
        return Err(ApiError::new(
            403,
            "PROVIDER_CREDENTIAL_SCOPE_DENIED",
            "The provider credential is not valid for this execution plane",
        ));
    }
    if let Some(expected_merchant) = &credential.merchant_id {
        if merchant_header != Some(expected_merchant.as_str()) {
            return Err(ApiError::new(
                403,
                "PROVIDER_CREDENTIAL_SCOPE_DENIED",
                "The provider credential is scoped to a different merchant",
            ));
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

/// Authenticates a provider API request. Returns `Ok(None)` only when authentication is neither
/// configured (`FAKE_RAILS_REQUIRE_PROVIDER_AUTH=false`) nor implied by any issued credential for
/// the provider/plane. In every other case missing/invalid credentials fail closed.
pub fn authenticate_provider_request(
    state: &AppState,
    gateway_code: &str,
    execution_plane: &str,
    headers: &BTreeMap<String, String>,
) -> ApiResult<Option<AuthenticatedProvider>> {
    let gateway = gateway_code.to_ascii_lowercase();
    let required =
        state.config.require_provider_auth || credential_exists_for_provider(&state.db, &gateway)?;
    if !required {
        // Legacy-compatible unconfigured dev/test mode: arbitrary Authorization headers (e.g.
        // tester JWTs or redaction fixtures) are ignored rather than treated as provider auth.
        return Ok(None);
    }
    let presented = extract_presented(headers).ok_or_else(|| {
        ApiError::new(
            401,
            "PROVIDER_AUTH_REQUIRED",
            "Provider authentication is required (Authorization: Bearer <keyId>.<secret> or X-Api-Key/X-Api-Secret)",
        )
    })?;
    let pepper = &state.config.seeder_token;
    let merchant_header =
        header(headers, "x-pg-merchant-id").or_else(|| header(headers, "x-merchant-id"));
    match presented {
        PresentedCredential::KeyPair { key_id, secret } => {
            let credential = find_by_key_id(&state.db, &key_id)?.ok_or_else(|| {
                ApiError::new(401, "PROVIDER_AUTH_INVALID", "Unknown provider API key")
            })?;
            let supplied_hash = secret_hash(pepper, &credential.key_id, &secret);
            let stored_hash: Option<String> = state
                .db
                .query_one_json(
                    "SELECT secret_hash FROM fake_provider_credentials WHERE id = ?",
                    vec![text(credential.id.clone())],
                )?
                .and_then(|row| {
                    row.get("secret_hash")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
            // Check revocation/scope before comparing the secret so revoked credentials return 403.
            if credential.status == STATUS_REVOKED {
                return Err(ApiError::new(
                    403,
                    "PROVIDER_CREDENTIAL_REVOKED",
                    "The provider credential has been revoked",
                ));
            }
            if stored_hash
                .as_deref()
                .is_none_or(|stored| !constant_time_eq(&supplied_hash, stored))
            {
                return Err(ApiError::new(
                    401,
                    "PROVIDER_AUTH_INVALID",
                    "Invalid provider API secret",
                ));
            }
            authorize_credential(&credential, &gateway, execution_plane, merchant_header).map(Some)
        }
        PresentedCredential::SecretOnly { secret } => {
            let rows = state.db.query_json(
                "SELECT id, provider, merchant_id, execution_plane, label, key_id, scheme, status,
                        expires_at, rotated_from, created_at, updated_at, revoked_at, secret_hash
                 FROM fake_provider_credentials",
                vec![],
            )?;
            let rows: Vec<Value> = rows
                .into_iter()
                .filter(|row| {
                    row.get("provider")
                        .and_then(Value::as_str)
                        .is_some_and(|provider| same_provider(provider, &gateway))
                })
                .collect();
            if rows.is_empty() {
                return Err(ApiError::new(
                    401,
                    "PROVIDER_AUTH_INVALID",
                    "Invalid provider credential",
                ));
            }
            let mut matched_revoked = false;
            let mut matched_expired = false;
            for row in &rows {
                let Some(credential) = ProviderCredential::from_row(row) else {
                    continue;
                };
                let stored_hash = row.get("secret_hash").and_then(Value::as_str).unwrap_or("");
                let supplied_hash = secret_hash(pepper, &credential.key_id, &secret);
                if !constant_time_eq(&supplied_hash, stored_hash) {
                    continue;
                }
                if credential.status == STATUS_REVOKED {
                    matched_revoked = true;
                    continue;
                }
                if is_expired(&credential) {
                    matched_expired = true;
                    continue;
                }
                return authorize_credential(
                    &credential,
                    &gateway,
                    execution_plane,
                    merchant_header,
                )
                .map(Some);
            }
            if matched_revoked {
                return Err(ApiError::new(
                    403,
                    "PROVIDER_CREDENTIAL_REVOKED",
                    "The provider credential has been revoked",
                ));
            }
            if matched_expired {
                return Err(ApiError::new(
                    403,
                    "PROVIDER_CREDENTIAL_EXPIRED",
                    "The provider credential has expired",
                ));
            }
            Err(ApiError::new(
                401,
                "PROVIDER_AUTH_INVALID",
                "Invalid provider credential",
            ))
        }
    }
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
        assert_eq!(err.code, "PROVIDER_AUTH_REQUIRED");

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
        assert_eq!(err.code, "PROVIDER_AUTH_INVALID");

        // Wrong provider/plane scope is denied (including a SANDBOX credential used with LIVE).
        let err =
            authenticate_provider_request(&state, "sadad", "SANDBOX", &bearer).expect_err("scope");
        assert_eq!(err.status, 403);
        assert_eq!(err.code, "PROVIDER_CREDENTIAL_SCOPE_DENIED");
        let err =
            authenticate_provider_request(&state, "edfali", "LIVE", &bearer).expect_err("scope");
        assert_eq!(err.status, 403);
        assert_eq!(err.code, "PROVIDER_CREDENTIAL_SCOPE_DENIED");
        // Missing auth on a plane where no credential was issued still fails closed because the
        // provider has credentials configured in the other plane.
        let err = authenticate_provider_request(&state, "edfali", "LIVE", &BTreeMap::new())
            .expect_err("requires auth");
        assert_eq!(err.status, 401);
        assert_eq!(err.code, "PROVIDER_AUTH_REQUIRED");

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
        assert_eq!(err.code, "PROVIDER_CREDENTIAL_REVOKED");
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
                provider: "onepay".to_owned(),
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
        let err = authenticate_provider_request(&state, "onepay", "SANDBOX", &expired_bearer)
            .expect_err("expired");
        assert_eq!(err.status, 403);
        assert_eq!(err.code, "PROVIDER_CREDENTIAL_EXPIRED");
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
        // Production validates secured provider auth.
        let mut prod = Config::test_config(":memory:");
        prod.node_env = "production".to_owned();
        prod.control_token = Some("control-secret-Rk7Qm2Xv9Lp4Zn8Bc3Wd".to_owned());
        prod.require_provider_auth = false;
        assert_eq!(
            prod.validate().expect_err("prod").code,
            "FAKE_RAILS_INSECURE_PROVIDER_AUTH"
        );
        prod.require_provider_auth = true;
        assert!(prod.validate().is_ok());
    }
}
