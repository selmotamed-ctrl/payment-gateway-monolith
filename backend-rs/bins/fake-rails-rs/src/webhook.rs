//! Asynchronous outbound webhook dispatcher: delayed/duplicated/out-of-order/corrupt deliveries,
//! retry backoff and the SSRF host allowlist. Ported from `engine/webhooks/WebhookDispatcher.ts`.
//!
//! Transport: outbound HTTP/HTTPS webhook deliveries share a pooled `reqwest::Client`
//! (`pool_max_idle_per_host(64)`, `pool_idle_timeout(30s)`, `tcp_nodelay(true)`, no redirects).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};

use crate::config::Config;
use crate::contracts;
use crate::crypto::{
    derive_secret, hmac_sha256, sign, CanonicalizationMode, CryptoAlgorithm, OutputEncoding,
    SecretEncoding, SigningRecipe,
};
use crate::db::{now_iso, text, uuid_v7, Db};
use crate::error::{ApiError, ApiResult};
use crate::events::Hub;

/// Minimum reclaim window for a claimed (`SENDING`) webhook delivery. The delivery's
/// `scheduled_for` column holds the lease expiry while `SENDING`; a crash leaves the row
/// reclaimable after the lease expires.
const MIN_SENDING_LEASE_MS: u64 = 30_000;
const SENDING_LEASE_GRACE_MS: u64 = 5_000;

#[derive(Debug, Clone, Default)]
pub struct WebhookBehavior {
    pub delay_seconds: f64,
    pub duplicate_count: f64,
    pub out_of_order_pending_after_paid: bool,
    pub corrupt_signature_chance_percent: f64,
}

impl WebhookBehavior {
    fn normalized(&self) -> Self {
        Self {
            delay_seconds: if self.delay_seconds.is_finite() {
                self.delay_seconds
                    .clamp(0.0, crate::chaos::MAX_WEBHOOK_DELAY_SECONDS)
            } else {
                0.0
            },
            duplicate_count: if self.duplicate_count.is_finite() && self.duplicate_count > 0.0 {
                self.duplicate_count.clamp(1.0, 5.0)
            } else {
                1.0
            },
            out_of_order_pending_after_paid: self.out_of_order_pending_after_paid,
            corrupt_signature_chance_percent: if self.corrupt_signature_chance_percent.is_finite() {
                self.corrupt_signature_chance_percent.clamp(0.0, 100.0)
            } else {
                0.0
            },
        }
    }
}

struct SignatureProfile {
    algorithm: CryptoAlgorithm,
    canonicalization_mode: CanonicalizationMode,
    output_encoding: OutputEncoding,
    secret_encoding: SecretEncoding,
    signature_header: &'static str,
    timestamp_header: Option<&'static str>,
}

fn canonical_profile_code(gateway_code: &str) -> String {
    contracts::provider(gateway_code)
        .map(|contract| contract.code.to_owned())
        .unwrap_or_else(|| crate::chaos::canonical_rail_code(gateway_code))
}

fn contract_for_gateway(gateway_code: &str) -> &'static contracts::ProviderContract {
    contracts::provider(gateway_code)
        .or_else(|| contracts::provider(&crate::chaos::canonical_rail_code(gateway_code)))
        .expect("every emulated gateway has a provider contract manifest")
}

fn profile_for(gateway_code: &str) -> SignatureProfile {
    let contract = contract_for_gateway(gateway_code);
    let webhooks = &contract.webhooks;
    SignatureProfile {
        algorithm: CryptoAlgorithm::parse(webhooks.algorithm)
            .unwrap_or(CryptoAlgorithm::HmacSha256),
        canonicalization_mode: CanonicalizationMode::parse(webhooks.canonicalization_mode)
            .unwrap_or(CanonicalizationMode::SortedKeyValueAmp),
        output_encoding: OutputEncoding::parse(webhooks.output_encoding)
            .unwrap_or(OutputEncoding::HexLower),
        secret_encoding: SecretEncoding::parse(webhooks.secret_encoding)
            .unwrap_or(SecretEncoding::Utf8),
        signature_header: webhooks.signature_header,
        timestamp_header: webhooks.timestamp_header,
    }
}

fn legacy_webhook_secret(config: &Config, gateway_code: &str) -> String {
    let canonical = canonical_profile_code(gateway_code);
    if let Some(secret) = &config.webhook_signing_secret {
        // AD-06: independent webhook signing credential, provider-scoped derivation.
        return hmac_sha256(
            secret.as_bytes(),
            format!("webhook:v1:{canonical}").as_bytes(),
        )
        .map(|bytes| crate::crypto::hex_lower(&bytes))
        .unwrap_or_default();
    }
    derive_secret(&config.seeder_token, &canonical, "webhook")
}

fn webhook_secret(
    config: &Config,
    transaction: &crate::db::Transaction,
    signing_key_id: Option<&str>,
) -> String {
    if let Some(key_id) = signing_key_id {
        return crate::provider_auth::derived_webhook_secret(&config.seeder_token, key_id);
    }
    legacy_webhook_secret(config, &transaction.gateway_code)
}

/// How a prepared webhook resolves its signing credential.
///
/// `Resolve` performs an authoritative DB lookup (never a cross-replica stale cache). Callers
/// that already run inside a write transaction must preload the key id (with the transaction's
/// own connection) and pass `KeyId` or `Legacy` so webhook preparation never waits on the writer.
#[derive(Clone, Copy, Debug, Default)]
pub enum WebhookSigner<'a> {
    #[default]
    Resolve,
    Legacy,
    KeyId(&'a str),
}

#[derive(Clone)]
struct RsaKeyMaterial {
    private_pem: String,
    public_pem: String,
}

fn derive_rsa_public_pem(private_pem: &str) -> Result<String, String> {
    let mut child = std::process::Command::new("openssl")
        .args(["pkey", "-pubout"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("openssl pkey failed: {error}"))?;
    if let Some(mut input) = child.stdin.take() {
        input
            .write_all(private_pem.as_bytes())
            .map_err(|error| format!("openssl pkey stdin failed: {error}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| format!("openssl pkey wait failed: {error}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!("openssl pkey exited non-zero: {}", detail.trim()));
    }
    String::from_utf8(output.stdout)
        .map_err(|_| "openssl public key output is not UTF-8".to_owned())
}

fn generate_rsa_key_material() -> Result<RsaKeyMaterial, String> {
    let output = std::process::Command::new("openssl")
        .args([
            "genpkey",
            "-algorithm",
            "RSA",
            "-pkeyopt",
            "rsa_keygen_bits:2048",
        ])
        .output()
        .map_err(|error| format!("openssl genpkey failed: {error}"))?;
    if !output.status.success() {
        return Err("openssl genpkey exited non-zero".to_owned());
    }
    let private_pem = String::from_utf8(output.stdout)
        .map_err(|_| "openssl private key output is not UTF-8".to_owned())?;
    let public_pem = derive_rsa_public_pem(&private_pem)?;
    Ok(RsaKeyMaterial {
        private_pem,
        public_pem,
    })
}

static PROCESS_RSA_KEY: OnceLock<Result<RsaKeyMaterial, String>> = OnceLock::new();

/// Resolves the process RSA signing key: configured/environment path when present, otherwise a
/// per-process ephemeral key generated at runtime. No committed key is ever embedded.
fn process_rsa_key(path_hint: Option<&str>) -> ApiResult<&'static RsaKeyMaterial> {
    let result = PROCESS_RSA_KEY.get_or_init(|| {
        let configured = path_hint
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                std::env::var("FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH")
                    .ok()
                    .map(|value| value.trim().to_owned())
                    .filter(|value| !value.is_empty())
            });
        match configured {
            Some(path) => std::fs::read_to_string(&path)
                .map_err(|error| {
                    format!("cannot read FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH {path}: {error}")
                })
                .and_then(|private_pem| {
                    let public_pem = derive_rsa_public_pem(&private_pem)?;
                    Ok(RsaKeyMaterial {
                        private_pem,
                        public_pem,
                    })
                }),
            None => generate_rsa_key_material(),
        }
    });
    result.as_ref().map_err(|error| {
        ApiError::new(
            500,
            "WEBHOOK_SIGNING_KEY_MISSING",
            format!("no RSA webhook signing key configured: {error}"),
        )
    })
}

/// Initializes the process RSA key from the service configuration path when one is configured.
pub(crate) fn initialize_rsa_key(path_hint: Option<&str>) {
    let _ = process_rsa_key(path_hint);
}

/// Active RSA public key PEM exposed by credential issuance for RSA webhook providers.
pub fn active_webhook_public_key() -> Option<String> {
    process_rsa_key(None).ok().map(|key| key.public_pem.clone())
}

fn rsa_private_key(config: &Config) -> ApiResult<String> {
    if let Some(path) = &config.webhook_rsa_private_key_path {
        return std::fs::read_to_string(path).map_err(|error| {
            ApiError::new(
                500,
                "WEBHOOK_SIGNING_KEY_MISSING",
                format!("cannot read FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH {path}: {error}"),
            )
        });
    }
    Ok(process_rsa_key(None)?.private_pem.clone())
}

fn recipe_for(
    config: &Config,
    transaction: &crate::db::Transaction,
    profile: &SignatureProfile,
    signing_key_id: Option<&str>,
) -> ApiResult<SigningRecipe> {
    let secret = if profile.algorithm == CryptoAlgorithm::RsaSha256 {
        rsa_private_key(config)?
    } else {
        webhook_secret(config, transaction, signing_key_id)
    };
    Ok(SigningRecipe {
        algorithm: profile.algorithm,
        canonicalization_mode: profile.canonicalization_mode,
        secret,
        secret_key_encoding: profile.secret_encoding,
        output_encoding: profile.output_encoding,
        template_string: None,
        included_fields: None,
        excluded_fields: None,
    })
}

fn retry_backoff_ms(gateway_code: &str, next_attempt: i64) -> u64 {
    let contract = contract_for_gateway(gateway_code);
    let index = usize::try_from((next_attempt - 1).max(0)).unwrap_or(0);
    let seconds = contract
        .webhooks
        .backoff_seconds
        .get(index)
        .copied()
        .unwrap_or(16);
    seconds.saturating_mul(1000)
}

/// Hosts a webhook may target: `CORE_INBOUND_BASE_URL` plus `FAKE_RAILS_WEBHOOK_ALLOWED_HOSTS`.
#[must_use]
pub fn allowed_webhook_hosts(config: &Config) -> Vec<String> {
    let mut hosts = std::collections::BTreeSet::new();
    if let Ok(url) = url::Url::parse(&config.core_inbound_base_url) {
        if url.host_str().is_some() {
            hosts.insert(format_host(&url));
        }
    }
    for entry in config.webhook_allowed_hosts.split(',') {
        let host = entry.trim().to_ascii_lowercase();
        if !host.is_empty() {
            hosts.insert(host);
        }
    }
    hosts.into_iter().collect()
}

fn format_host(url: &url::Url) -> String {
    let hostname = url.host_str().unwrap_or_default().to_ascii_lowercase();
    url.port()
        .map_or(hostname.clone(), |port| format!("{hostname}:{port}"))
}

/// Plain http(s), no credentials, and the host (or host:port) must be on the allowlist.
#[must_use]
pub fn webhook_target_allowed(value: &str, allowed: &[String]) -> bool {
    let Ok(url) = url::Url::parse(value) else {
        return false;
    };
    if url.scheme() != "http" && url.scheme() != "https" {
        return false;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let host = format_host(&url);
    let hostname = url.host_str().unwrap_or_default().to_ascii_lowercase();
    allowed
        .iter()
        .any(|entry| *entry == host || (!entry.contains(':') && *entry == hostname))
}

/// Returns true when an address is in a private, loopback, link-local, CGNAT,
/// documentation, multicast, unspecified or reserved range that must never be
/// reached by a hostname-based webhook target.
fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_non_public_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_non_public_ipv4(mapped);
            }
            let segments = v6.segments();
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (segments[0] & 0xfe00) == 0xfc00 // unique local
                || (segments[0] & 0xffc0) == 0xfe80 // link-local
                || (segments[0] == 0x2001 && segments[1] == 0x0db8) // documentation
                || (segments[0] == 0x0064 && segments[1] == 0xff9b) // NAT64
                || segments[0] == 0x2002 // 6to4
                || (segments[0] == 0x2001 && segments[1] == 0x0000) // Teredo
                || segments[..6].iter().all(|segment| *segment == 0) // IPv4-compatible ::/96
                || (segments[0] & 0xffc0) == 0xfec0 // deprecated site-local fec0::/10
                || (segments[0] == 0x2001 && segments[1] == 0x0002 && segments[2] == 0) // 2001:2::/48
                || (segments[0] == 0x0100 && segments[1] == 0 && segments[2] == 0 && segments[3] == 0) // 100::/64
                || ((segments[0] & 0xfff0) == 0x3ff0 && (segments[1] & 0xf000) == 0)
            // 3fff::/20
        }
    }
}

fn is_non_public_ipv4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
        || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT 100.64.0.0/10
        || (o[0] == 0) // 0.0.0.0/8
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // benchmarking
        || o[0] >= 240 // reserved/broadcast
}

/// Resolves a hostname target and rejects any non-public resolution result. Returns the
/// validated socket addresses so the request can be pinned to the exact resolved address
/// (preventing DNS-rebinding between validation and connect). Literal IP targets explicitly
/// placed on the allowlist are returned as `None` and connect directly.
async fn resolve_webhook_target(url: &url::Url) -> Result<Option<Vec<SocketAddr>>, String> {
    let host = url
        .host_str()
        .ok_or_else(|| "webhook URL has no host".to_owned())?;
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if bare.parse::<IpAddr>().is_ok() {
        return Ok(None);
    }
    let port = url
        .port_or_known_default()
        .ok_or_else(|| "webhook URL has no port".to_owned())?;
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((bare, port))
        .await
        .map_err(|error| format!("webhook target resolution failed: {error}"))?
        .collect();
    if addrs.is_empty() {
        return Err("webhook target did not resolve to any address".to_owned());
    }
    if let Some(blocked) = addrs.iter().find(|addr| is_non_public_ip(addr.ip())) {
        return Err(format!(
            "webhook target resolves to non-public address {}",
            blocked.ip()
        ));
    }
    Ok(Some(addrs))
}

/// Custom `reqwest::dns::Resolve` installed on the shared webhook `reqwest::Client`.
/// Rejects any non-public resolution result right before connect (preventing DNS rebinding)
/// while preserving HTTP keep-alive connection pooling across deliveries.
/// Literal IP targets explicitly placed on the allowlist bypass `dns_resolver` in reqwest.
struct ValidatingResolver;

impl reqwest::dns::Resolve for ValidatingResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let bare = host
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .trim_end_matches('.');
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((bare, 0))
                .await
                .map_err(|error| -> Box<dyn std::error::Error + Send + Sync> {
                    Box::new(std::io::Error::new(
                        error.kind(),
                        format!("webhook target resolution failed: {error}"),
                    ))
                })?
                .collect();
            if addrs.is_empty() {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "webhook target did not resolve to any address",
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            if let Some(blocked) = addrs.iter().find(|addr| is_non_public_ip(addr.ip())) {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!(
                        "webhook target resolves to non-public address {}",
                        blocked.ip()
                    ),
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            let iter: reqwest::dns::Addrs = Box::new(addrs.into_iter());
            Ok(iter)
        })
    }
}

fn percent_encode_path(value: &str) -> String {
    let mut output = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(char::from(byte));
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

fn default_url(config: &Config, transaction: &crate::db::Transaction) -> String {
    if let Some(url) = &transaction.webhook_url {
        return url.clone();
    }
    let path_token = contracts::provider(&transaction.gateway_code)
        .and_then(|contract| contract.webhooks.default_path_token)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}-webhook", transaction.gateway_code));
    format!(
        "{}/{}/{}/{}",
        config.core_inbound_base_url.trim_end_matches('/'),
        percent_encode_path(&transaction.gateway_code),
        transaction.env.to_ascii_lowercase(),
        percent_encode_path(&path_token),
    )
}

#[derive(Debug, Clone)]
pub struct DispatchInput<'a> {
    pub transaction: &'a crate::db::Transaction,
    pub event: &'a str,
    pub payload: Value,
    pub url: Option<&'a str>,
    pub behavior: WebhookBehavior,
    pub headers: BTreeMap<String, String>,
    pub signer: WebhookSigner<'a>,
}

#[derive(Clone)]
pub struct WebhookService {
    db: Db,
    config: Arc<Config>,
    hub: Hub,
    client: reqwest::Client,
    allowed_hosts: Vec<String>,
}

impl std::fmt::Debug for WebhookService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebhookService").finish_non_exhaustive()
    }
}

/// A signed webhook delivery ready to be persisted in `fake_webhook_deliveries`.
pub struct PreparedDelivery {
    pub id: String,
    pub transaction_id: String,
    pub gateway_code: String,
    pub execution_plane: String,
    pub event: String,
    pub url: String,
    pub request_headers_json: String,
    pub headers: BTreeMap<String, String>,
    pub request_body_raw: String,
    pub signature_valid: bool,
    pub max_attempts: i64,
    pub scheduled_for: String,
    pub delay_ms: u64,
    pub created_at: String,
}

impl PreparedDelivery {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "transaction_id": self.transaction_id,
            "gateway_code": self.gateway_code,
            "execution_plane": self.execution_plane,
            "url": self.url,
            "request_headers_json": self.request_headers_json,
            "request_body_raw": self.request_body_raw,
            "signature_valid": i64::from(self.signature_valid),
            "attempt": 1,
            "max_attempts": self.max_attempts,
            "state": "QUEUED",
            "response_status": Value::Null,
            "response_body_raw": Value::Null,
            "scheduled_for": self.scheduled_for,
            "sent_at": Value::Null,
            "error": Value::Null,
            "created_at": self.created_at,
        })
    }
}

impl WebhookService {
    #[must_use]
    pub fn new(db: Db, config: Arc<Config>, hub: Hub) -> Self {
        let allowed_hosts = allowed_webhook_hosts(&config);
        let client = build_webhook_client();
        if config.webhook_rsa_private_key_path.is_some() {
            initialize_rsa_key(config.webhook_rsa_private_key_path.as_deref());
        }
        Self {
            db,
            config,
            hub,
            client,
            allowed_hosts,
        }
    }

    /// Public PEM of this service's RSA webhook signing key (used by tests and control responses).
    pub fn rsa_public_key_pem(&self) -> ApiResult<String> {
        if self.config.webhook_rsa_private_key_path.is_some() {
            let private_pem = rsa_private_key(&self.config)?;
            derive_rsa_public_pem(&private_pem)
                .map_err(|error| ApiError::new(500, "WEBHOOK_SIGNING_KEY_MISSING", error))
        } else {
            Ok(process_rsa_key(None)?.public_pem.clone())
        }
    }

    /// Re-arms queued deliveries and any `SENDING` claim (a crashed sender or an expired lease)
    /// before a restart. `scheduled_for` holds the lease expiry while `SENDING`; when the timer
    /// fires at/after that instant the conditional claim reclaims the row.
    pub fn resume_queued(&self) {
        let Ok(rows) = self.db.query_json(
            "SELECT id, scheduled_for FROM fake_webhook_deliveries \
             WHERE state IN ('QUEUED', 'SENDING')",
            vec![],
        ) else {
            return;
        };
        for row in rows {
            let Some(id) = row.get("id").and_then(Value::as_str) else {
                continue;
            };
            let delay = row
                .get("scheduled_for")
                .and_then(Value::as_str)
                .and_then(|scheduled| chrono::DateTime::parse_from_rfc3339(scheduled).ok())
                .map(|instant| instant.timestamp_millis() - chrono::Utc::now().timestamp_millis())
                .unwrap_or(0)
                .max(0) as u64;
            self.schedule(id.to_owned(), delay);
        }
    }

    /// Builds and signs all deliveries for a dispatch without touching the database.
    pub fn prepare_dispatch(&self, input: &DispatchInput<'_>) -> ApiResult<Vec<PreparedDelivery>> {
        let resolved_key_id: Option<String> = match input.signer {
            WebhookSigner::Resolve => crate::provider_auth::resolve_signing_key_id_db(
                &self.db,
                &input.transaction.gateway_code,
                &input.transaction.rail_code,
                &input.transaction.execution_plane,
                input.transaction.merchant_id.as_deref(),
            )?,
            WebhookSigner::Legacy => None,
            WebhookSigner::KeyId(key_id) => Some(key_id.to_owned()),
        };
        let behavior = input.behavior.normalized();
        let url = input.url.map_or_else(
            || default_url(&self.config, input.transaction),
            str::to_owned,
        );
        let mut deliveries = Vec::new();
        let copies = behavior.duplicate_count.clamp(1.0, 5.0) as i64;
        for _ in 0..copies {
            deliveries.push(self.prepare_one(
                input.transaction,
                input.event,
                &input.payload,
                &url,
                &behavior,
                &input.headers,
                resolved_key_id.as_deref(),
            )?);
        }
        if behavior.out_of_order_pending_after_paid {
            let lower = input.event.to_ascii_lowercase();
            let paid =
                lower.contains("paid") || lower.contains("success") || lower.contains("captured");
            if paid {
                let mut pending = input.payload.clone();
                if let Some(object) = pending.as_object_mut() {
                    object.insert("status".to_owned(), json!("PENDING"));
                    object.insert("event".to_owned(), json!("transaction.pending"));
                }
                let mut pending_behavior = behavior.clone();
                pending_behavior.delay_seconds += 2.0;
                pending_behavior.duplicate_count = 1.0;
                pending_behavior.out_of_order_pending_after_paid = false;
                deliveries.push(self.prepare_one(
                    input.transaction,
                    "transaction.pending",
                    &pending,
                    &url,
                    &pending_behavior,
                    &input.headers,
                    resolved_key_id.as_deref(),
                )?);
            }
        }
        Ok(deliveries)
    }

    /// Inserts prepared deliveries on an explicit SQLite connection (used inside a caller-owned
    /// transaction).
    pub fn insert_deliveries_conn(
        connection: &crate::sql_compat::Connection,
        deliveries: &[PreparedDelivery],
    ) -> ApiResult<()> {
        let mut statement = connection.prepare_cached(
            "INSERT INTO fake_webhook_deliveries (
                id, transaction_id, execution_plane, gateway_code, url, request_headers_json, request_body_raw,
                signature_valid, attempt, max_attempts, state, response_status, response_body_raw,
                scheduled_for, sent_at, error, created_at
             ) VALUES (?,?,?,?,?,?,?,?,1,?,'QUEUED',NULL,NULL,?,NULL,NULL,?)",
        )?;
        for delivery in deliveries {
            statement.execute(crate::params![
                delivery.id,
                delivery.transaction_id,
                delivery.execution_plane,
                delivery.gateway_code,
                delivery.url,
                delivery.request_headers_json,
                delivery.request_body_raw,
                i64::from(delivery.signature_valid),
                delivery.max_attempts,
                delivery.scheduled_for,
                delivery.created_at,
            ])?;
        }
        Ok(())
    }

    /// Broadcasts `webhook.queued` and spawns delivery timers after the transaction commits.
    pub fn finalize_dispatch(&self, deliveries: &[PreparedDelivery]) -> Vec<Value> {
        let mut values = Vec::with_capacity(deliveries.len());
        for delivery in deliveries {
            self.hub.broadcast_in_plane(
                &delivery.execution_plane,
                "webhook.queued",
                json!({
                    "type": "webhook.queued",
                    "deliveryId": delivery.id,
                    "transactionId": delivery.transaction_id,
                    "gatewayCode": delivery.gateway_code,
                    "event": delivery.event,
                    "state": "QUEUED",
                    "detail": {
                        "scheduledFor": delivery.scheduled_for,
                        "signatureValid": delivery.signature_valid
                    },
                }),
            );
            self.schedule(delivery.id.clone(), delivery.delay_ms);
            values.push(delivery.to_json());
        }
        values
    }

    /// Broadcasts `webhook.queued` and spawns in-memory delivery tasks without touching SQLite.
    pub fn finalize_dispatch_in_memory(&self, deliveries: Vec<PreparedDelivery>) -> Vec<Value> {
        let mut values = Vec::with_capacity(deliveries.len());
        for delivery in deliveries {
            self.hub.broadcast_in_plane(
                &delivery.execution_plane,
                "webhook.queued",
                json!({
                    "type": "webhook.queued",
                    "deliveryId": delivery.id,
                    "transactionId": delivery.transaction_id,
                    "gatewayCode": delivery.gateway_code,
                    "event": delivery.event,
                    "state": "QUEUED",
                    "detail": {
                        "scheduledFor": delivery.scheduled_for,
                        "signatureValid": delivery.signature_valid
                    },
                }),
            );
            values.push(delivery.to_json());
            let service = self.clone();
            tokio::spawn(async move {
                service.deliver_in_memory(delivery).await;
            });
        }
        values
    }

    async fn deliver_in_memory(&self, delivery: PreparedDelivery) {
        if delivery.delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(delivery.delay_ms)).await;
        }
        if !webhook_target_allowed(&delivery.url, &self.allowed_hosts) {
            self.hub.broadcast_in_plane(
                &delivery.execution_plane,
                "webhook.failed",
                json!({
                    "type": "webhook.failed",
                    "deliveryId": delivery.id,
                    "transactionId": delivery.transaction_id,
                    "gatewayCode": delivery.gateway_code,
                    "event": delivery.event,
                    "state": "FAILED",
                    "detail": { "error": "webhook target host is not allowed" },
                }),
            );
            return;
        }
        let parsed_url = match url::Url::parse(&delivery.url) {
            Ok(parsed) => parsed,
            Err(_) => {
                self.hub.broadcast_in_plane(
                    &delivery.execution_plane,
                    "webhook.failed",
                    json!({
                        "type": "webhook.failed",
                        "deliveryId": delivery.id,
                        "transactionId": delivery.transaction_id,
                        "gatewayCode": delivery.gateway_code,
                        "event": delivery.event,
                        "state": "FAILED",
                        "detail": { "error": "webhook target URL is invalid" },
                    }),
                );
                return;
            }
        };
        if let Err(error) = resolve_webhook_target(&parsed_url).await {
            self.hub.broadcast_in_plane(
                &delivery.execution_plane,
                "webhook.failed",
                json!({
                    "type": "webhook.failed",
                    "deliveryId": delivery.id,
                    "transactionId": delivery.transaction_id,
                    "gatewayCode": delivery.gateway_code,
                    "event": delivery.event,
                    "state": "FAILED",
                    "detail": { "error": error },
                }),
            );
            return;
        }
        let client = &self.client;
        let max_attempts = contract_for_gateway(&delivery.gateway_code)
            .webhooks
            .max_attempts
            .max(1);
        let timeout = Duration::from_millis(self.config.webhook_timeout_ms);
        for attempt in 1..=max_attempts {
            match http_post_with_client(
                client,
                &delivery.url,
                &delivery.headers,
                &delivery.request_body_raw,
                timeout,
            )
            .await
            {
                Ok((status, _response_body)) => {
                    let state = if (200..300).contains(&status) {
                        "SENT"
                    } else if attempt >= max_attempts {
                        "FAILED"
                    } else {
                        "QUEUED"
                    };
                    self.hub.broadcast_in_plane(
                        &delivery.execution_plane,
                        if state == "SENT" {
                            "webhook.sent"
                        } else {
                            "webhook.failed"
                        },
                        json!({
                            "type": if state == "SENT" { "webhook.sent" } else { "webhook.failed" },
                            "deliveryId": delivery.id,
                            "transactionId": delivery.transaction_id,
                            "gatewayCode": delivery.gateway_code,
                            "event": delivery.event,
                            "state": state,
                            "detail": { "status": status },
                        }),
                    );
                    if state != "QUEUED" {
                        return;
                    }
                }
                Err(error) => {
                    let state = if attempt >= max_attempts {
                        "FAILED"
                    } else {
                        "QUEUED"
                    };
                    self.hub.broadcast_in_plane(
                        &delivery.execution_plane,
                        "webhook.failed",
                        json!({
                            "type": "webhook.failed",
                            "deliveryId": delivery.id,
                            "transactionId": delivery.transaction_id,
                            "gatewayCode": delivery.gateway_code,
                            "event": delivery.event,
                            "state": state,
                            "detail": { "error": error },
                        }),
                    );
                    if state != "QUEUED" {
                        return;
                    }
                }
            }
            let next_attempt = attempt + 1;
            let delay_ms = retry_backoff_ms(&delivery.gateway_code, next_attempt);
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
    }

    pub fn dispatch(&self, input: &DispatchInput<'_>) -> ApiResult<Vec<Value>> {
        let deliveries = self.prepare_dispatch(input)?;
        self.db
            .transaction(|connection| Self::insert_deliveries_conn(connection, &deliveries))?;
        Ok(self.finalize_dispatch(&deliveries))
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_one(
        &self,
        transaction: &crate::db::Transaction,
        event: &str,
        payload: &Value,
        url: &str,
        behavior: &WebhookBehavior,
        extra_headers: &BTreeMap<String, String>,
        signing_key_id: Option<&str>,
    ) -> ApiResult<PreparedDelivery> {
        let profile = profile_for(&transaction.gateway_code);
        let mut prng =
            crate::chaos::Prng::new(&format!("{}:{}:{}", transaction.id, event, uuid_v7()));
        let corrupt = prng.chance(behavior.corrupt_signature_chance_percent);
        let timestamp = chrono::Utc::now().timestamp().to_string();
        let mut raw_object = payload.clone();
        if let Some(object) = raw_object.as_object_mut() {
            object.insert("event".to_owned(), json!(event));
        }
        let raw_body = raw_object.to_string();
        let recipe = recipe_for(&self.config, transaction, &profile, signing_key_id)?;
        let mut signature = sign(&recipe, &raw_object, Some(&raw_body), Some(&timestamp))?;
        let mut headers = BTreeMap::new();
        headers.insert("content-type".to_owned(), "application/json".to_owned());
        headers.insert(
            "x-fake-rails-signature-valid".to_owned(),
            if corrupt { "false" } else { "true" }.to_owned(),
        );
        headers.insert("x-fake-rails-event".to_owned(), event.to_owned());
        if corrupt {
            let mut chars: Vec<char> = signature.chars().collect();
            if let Some(first) = chars.first_mut() {
                *first = if *first == '0' { '1' } else { '0' };
            }
            signature = chars.into_iter().collect();
        }
        headers.insert(profile.signature_header.to_owned(), signature.clone());
        if let Some(timestamp_header) = profile.timestamp_header {
            headers.insert(timestamp_header.to_owned(), timestamp);
        }
        for (key, value) in extra_headers {
            headers.insert(key.clone(), value.clone());
        }
        let request_headers_json =
            serde_json::to_string(&headers).unwrap_or_else(|_| "{}".to_owned());
        let delay_secs = if behavior.delay_seconds.is_finite() {
            // Allow the +2s out-of-order pending-after-paid offset above MAX_WEBHOOK_DELAY_SECONDS.
            behavior
                .delay_seconds
                .clamp(0.0, crate::chaos::MAX_WEBHOOK_DELAY_SECONDS + 60.0)
        } else {
            0.0
        };
        let delay_ms = (delay_secs * 1000.0).round() as u64;
        let scheduled_for =
            chrono::TimeDelta::try_milliseconds(delay_ms.min(i64::MAX as u64) as i64)
                .and_then(|delta| chrono::Utc::now().checked_add_signed(delta))
                .unwrap_or_else(chrono::Utc::now)
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let id = uuid_v7();
        let created_at = now_iso();
        Ok(PreparedDelivery {
            id,
            transaction_id: transaction.id.clone(),
            gateway_code: transaction.gateway_code.clone(),
            execution_plane: transaction.execution_plane.clone(),
            event: event.to_owned(),
            url: url.to_owned(),
            request_headers_json,
            headers,
            request_body_raw: raw_body,
            signature_valid: !corrupt,
            max_attempts: contract_for_gateway(&transaction.gateway_code)
                .webhooks
                .max_attempts
                .max(1),
            scheduled_for,
            delay_ms,
            created_at,
        })
    }

    fn schedule(&self, delivery_id: String, delay_ms: u64) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            // Synchronous callers (unit tests/CLI helpers) have no timer reactor; the delivery
            // remains QUEUED and is picked up by resume_queued/background loops when available.
            return;
        };
        let service = self.clone();
        handle.spawn(async move {
            if delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            let _ = service.send_background(&delivery_id).await;
        });
    }

    /// Sends one queued delivery in the background without re-fetching the updated row.
    async fn send_background(&self, delivery_id: &str) -> ApiResult<()> {
        self.send_inner(delivery_id, false).await.map(|_| ())
    }

    /// Sends one queued delivery (or returns it unchanged when already sent).
    pub async fn send(&self, delivery_id: &str) -> ApiResult<Option<Value>> {
        self.send_inner(delivery_id, true).await
    }

    fn sending_lease_ms(&self) -> u64 {
        self.config
            .webhook_timeout_ms
            .saturating_add(SENDING_LEASE_GRACE_MS)
            .max(MIN_SENDING_LEASE_MS)
    }

    /// Atomically claims a QUEUED delivery or reclaims a stale `SENDING` lease. Returns the lease
    /// expiry timestamp used to fence later updates by this owner.
    async fn claim_delivery(&self, delivery_id: &str) -> ApiResult<Option<String>> {
        let lease_until = (chrono::Utc::now()
            + chrono::Duration::milliseconds(self.sending_lease_ms() as i64))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let now = now_iso();
        let claimed = self
            .db
            .execute_async(
                "UPDATE fake_webhook_deliveries
                    SET state = 'SENDING', scheduled_for = ?, sent_at = NULL
                  WHERE id = ?
                    AND (state = 'QUEUED'
                         OR (state = 'SENDING'
                             AND (scheduled_for IS NULL OR scheduled_for = '' OR scheduled_for <= ?)))"
                    .to_owned(),
                vec![
                    text(lease_until.clone()),
                    text(delivery_id),
                    text(now),
                ],
            )
            .await?;
        Ok((claimed == 1).then_some(lease_until))
    }

    async fn send_inner(&self, delivery_id: &str, fetch_result: bool) -> ApiResult<Option<Value>> {
        let Some(row) = self.get_async(delivery_id).await? else {
            return Ok(None);
        };
        if row["state"] == "SENT" {
            let mut row = row;
            redact_delivery_row(&mut row);
            return Ok(Some(row));
        }
        // Atomically claim QUEUED (or a stale SENDING lease) so concurrent schedulers/tests
        // cannot send the same webhook twice.
        let Some(lease_until) = self.claim_delivery(delivery_id).await? else {
            let row = self.get_async(delivery_id).await?;
            return Ok(if fetch_result {
                row.map(|mut value| {
                    redact_delivery_row(&mut value);
                    value
                })
            } else {
                None
            });
        };
        let gateway_code = row["gateway_code"].as_str().unwrap_or_default().to_owned();
        let plane = row["execution_plane"]
            .as_str()
            .unwrap_or("SANDBOX")
            .to_owned();
        let url = row["url"].as_str().unwrap_or_default().to_owned();
        let attempt = row["attempt"].as_i64().unwrap_or(1);
        let manifest_max = contract_for_gateway(row["gateway_code"].as_str().unwrap_or_default())
            .webhooks
            .max_attempts
            .max(1);
        let max_attempts = row["max_attempts"]
            .as_i64()
            .filter(|value| *value > 1)
            .unwrap_or(manifest_max);
        let headers: BTreeMap<String, String> = row["request_headers_json"]
            .as_str()
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_default();
        let target_error = if !webhook_target_allowed(&url, &self.allowed_hosts) {
            Some("webhook target host is not allowed".to_owned())
        } else {
            match url::Url::parse(&url) {
                Ok(parsed) => resolve_webhook_target(&parsed).await.err(),
                Err(_) => Some("webhook target URL is invalid".to_owned()),
            }
        };
        if let Some(error) = target_error {
            self.db
                .execute_async(
                    "UPDATE fake_webhook_deliveries
                        SET state = 'FAILED', error = ?, sent_at = NULL, scheduled_for = ?
                      WHERE id = ? AND state = 'SENDING' AND scheduled_for = ?"
                        .to_owned(),
                    vec![
                        text(error),
                        text(now_iso()),
                        text(delivery_id),
                        text(lease_until.clone()),
                    ],
                )
                .await?;
            if fetch_result {
                let mut row = self.get_async(delivery_id).await?;
                if let Some(value) = row.as_mut() {
                    redact_delivery_row(value);
                }
                return Ok(row);
            }
            return Ok(None);
        }
        let body = row["request_body_raw"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let timeout = Duration::from_millis(self.config.webhook_timeout_ms);
        match http_post_with_client(&self.client, &url, &headers, &body, timeout).await {
            Ok((status, stored_response)) => {
                let state = if (200..300).contains(&status) {
                    "SENT"
                } else if attempt >= max_attempts {
                    "FAILED"
                } else {
                    "QUEUED"
                };
                let now = now_iso();
                let changed = if state == "SENT" {
                    self.db
                        .execute_async(
                            "UPDATE fake_webhook_deliveries
                                SET state = 'SENT', response_status = ?, response_body_raw = ?,
                                    sent_at = ?, error = NULL, scheduled_for = ?
                              WHERE id = ? AND state = 'SENDING' AND scheduled_for = ?"
                                .to_owned(),
                            vec![
                                crate::db::int(i64::from(status)),
                                text(stored_response),
                                text(now.clone()),
                                text(now),
                                text(delivery_id),
                                text(lease_until.clone()),
                            ],
                        )
                        .await?
                } else if state == "FAILED" {
                    self.db
                        .execute_async(
                            "UPDATE fake_webhook_deliveries
                                SET state = 'FAILED', response_status = ?, response_body_raw = ?,
                                    sent_at = NULL, error = NULL, scheduled_for = ?
                              WHERE id = ? AND state = 'SENDING' AND scheduled_for = ?"
                                .to_owned(),
                            vec![
                                crate::db::int(i64::from(status)),
                                text(stored_response),
                                text(now),
                                text(delivery_id),
                                text(lease_until.clone()),
                            ],
                        )
                        .await?
                } else {
                    let next_attempt = attempt + 1;
                    let delay_ms = retry_backoff_ms(&gateway_code, next_attempt);
                    let scheduled = (chrono::Utc::now()
                        + chrono::Duration::milliseconds(delay_ms as i64))
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                    let changed = self
                        .db
                        .execute_async(
                            "UPDATE fake_webhook_deliveries
                                SET state = 'QUEUED', attempt = ?, scheduled_for = ?,
                                    response_status = ?, response_body_raw = ?,
                                    sent_at = NULL, error = ?
                              WHERE id = ? AND state = 'SENDING' AND scheduled_for = ?"
                                .to_owned(),
                            vec![
                                crate::db::int(next_attempt),
                                text(scheduled),
                                crate::db::int(i64::from(status)),
                                text(stored_response),
                                text(format!("HTTP {status}")),
                                text(delivery_id),
                                text(lease_until.clone()),
                            ],
                        )
                        .await?;
                    if changed > 0 {
                        self.schedule(delivery_id.to_owned(), delay_ms);
                    }
                    changed
                };
                if changed > 0 {
                    self.hub.broadcast_in_plane(
                        &plane,
                        if state == "SENT" {
                            "webhook.sent"
                        } else {
                            "webhook.failed"
                        },
                        json!({
                            "type": if state == "SENT" { "webhook.sent" } else { "webhook.failed" },
                            "deliveryId": delivery_id,
                            "transactionId": row["transaction_id"],
                            "gatewayCode": row["gateway_code"],
                            "event": headers.get("x-fake-rails-event").cloned().unwrap_or_else(|| "unknown".to_owned()),
                            "state": state,
                            "detail": { "status": status },
                        }),
                    );
                }
            }
            Err(error) => {
                let state = if attempt >= max_attempts {
                    "FAILED"
                } else {
                    "QUEUED"
                };
                let now = now_iso();
                let changed = if state == "FAILED" {
                    self.db
                        .execute_async(
                            "UPDATE fake_webhook_deliveries
                                SET state = 'FAILED', error = ?, sent_at = NULL, scheduled_for = ?
                              WHERE id = ? AND state = 'SENDING' AND scheduled_for = ?"
                                .to_owned(),
                            vec![
                                text(error.clone()),
                                text(now),
                                text(delivery_id),
                                text(lease_until.clone()),
                            ],
                        )
                        .await?
                } else {
                    let next_attempt = attempt + 1;
                    let delay_ms = retry_backoff_ms(&gateway_code, next_attempt);
                    let scheduled = (chrono::Utc::now()
                        + chrono::Duration::milliseconds(delay_ms as i64))
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
                    let changed = self
                        .db
                        .execute_async(
                            "UPDATE fake_webhook_deliveries
                                SET state = 'QUEUED', attempt = ?, scheduled_for = ?,
                                    error = ?, sent_at = NULL
                              WHERE id = ? AND state = 'SENDING' AND scheduled_for = ?"
                                .to_owned(),
                            vec![
                                crate::db::int(next_attempt),
                                text(scheduled),
                                text(error.clone()),
                                text(delivery_id),
                                text(lease_until.clone()),
                            ],
                        )
                        .await?;
                    if changed > 0 {
                        self.schedule(delivery_id.to_owned(), delay_ms);
                    }
                    changed
                };
                if changed > 0 {
                    self.hub.broadcast_in_plane(
                        &plane,
                        "webhook.failed",
                        json!({
                            "type": "webhook.failed",
                            "deliveryId": delivery_id,
                            "transactionId": row["transaction_id"],
                            "gatewayCode": row["gateway_code"],
                            "event": headers.get("x-fake-rails-event").cloned().unwrap_or_else(|| "unknown".to_owned()),
                            "state": state,
                            "detail": { "error": error },
                        }),
                    );
                }
            }
        }
        if fetch_result {
            let mut row = self.get_async(delivery_id).await?;
            if let Some(value) = row.as_mut() {
                redact_delivery_row(value);
            }
            Ok(row)
        } else {
            Ok(None)
        }
    }

    fn raw_row(&self, delivery_id: &str) -> ApiResult<Option<Value>> {
        self.db.query_one_json(
            "SELECT * FROM fake_webhook_deliveries WHERE id = ?",
            vec![text(delivery_id)],
        )
    }

    pub async fn get_async(&self, delivery_id: &str) -> ApiResult<Option<Value>> {
        self.db
            .query_one_json_async(
                "SELECT * FROM fake_webhook_deliveries WHERE id = ?".to_owned(),
                vec![text(delivery_id)],
            )
            .await
    }

    pub fn get(&self, delivery_id: &str) -> ApiResult<Option<Value>> {
        Ok(self.raw_row(delivery_id)?.map(|mut row| {
            redact_delivery_row(&mut row);
            row
        }))
    }

    pub fn list(&self, transaction_id: Option<&str>) -> ApiResult<Vec<Value>> {
        let plane = self.db.plane().to_owned();
        self.list_in_plane(transaction_id, &plane)
    }

    pub fn list_in_plane(
        &self,
        transaction_id: Option<&str>,
        plane: &str,
    ) -> ApiResult<Vec<Value>> {
        let mut rows = if let Some(transaction_id) = transaction_id {
            self.db.query_json(
                "SELECT * FROM fake_webhook_deliveries WHERE transaction_id = ? AND execution_plane = ? ORDER BY created_at DESC",
                vec![text(transaction_id), text(plane)],
            )?
        } else {
            self.db.query_json(
                "SELECT * FROM fake_webhook_deliveries WHERE execution_plane = ? ORDER BY created_at DESC LIMIT 500",
                vec![text(plane)],
            )?
        };
        for row in &mut rows {
            redact_delivery_row(row);
        }
        Ok(rows)
    }

    pub fn replay(&self, delivery_id: &str, tamper: bool) -> ApiResult<Option<Value>> {
        let Some(original) = self.raw_row(delivery_id)? else {
            return Ok(None);
        };
        let mut headers: BTreeMap<String, Value> = original["request_headers_json"]
            .as_str()
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_default();
        if tamper {
            for (key, value) in headers.iter_mut() {
                let lower = key.to_ascii_lowercase();
                if lower.contains("signature")
                    || lower.contains("securehash")
                    || lower.contains("notification-secret")
                {
                    *value = json!("forged-signature-0000");
                }
            }
            headers.insert("x-fake-rails-signature-valid".to_owned(), json!("false"));
        }
        let headers_json = Value::Object(headers.into_iter().collect()).to_string();
        self.db.execute(
            "UPDATE fake_webhook_deliveries
                SET request_headers_json = ?, state = 'QUEUED', attempt = 1, scheduled_for = ?,
                    sent_at = NULL, error = NULL
              WHERE id = ?",
            vec![text(headers_json), text(now_iso()), text(delivery_id)],
        )?;
        self.schedule(delivery_id.to_owned(), 0);
        self.get(delivery_id)
    }

    /// Records a delivery for a URL that is not even attempted (used by tests and by the seeded
    /// historical rows).
    pub fn force_state(&self, delivery_id: &str, state: &str) -> ApiResult<()> {
        self.db.execute(
            "UPDATE fake_webhook_deliveries SET state = ? WHERE id = ?",
            vec![text(state), text(delivery_id)],
        )?;
        Ok(())
    }
}

fn redact_delivery_row(row: &mut Value) {
    if let Some(Value::String(raw)) = row.get_mut("request_headers_json") {
        if let Some(redacted) = crate::redact::redact_headers_json(raw) {
            *raw = redacted;
        }
    }
    for field in ["request_body_raw", "response_body_raw"] {
        if let Some(Value::String(raw)) = row.get_mut(field) {
            *raw = crate::redact::redact_body(raw);
        }
    }
}

fn validate_headers(headers: &BTreeMap<String, String>) -> Result<(), String> {
    for (key, value) in headers {
        if key.is_empty()
            || key
                .bytes()
                .any(|byte| byte == b'\r' || byte == b'\n' || byte == b':')
            || value.bytes().any(|byte| byte == b'\r' || byte == b'\n')
        {
            return Err(format!("invalid webhook header '{key}'"));
        }
    }
    Ok(())
}

fn build_webhook_client() -> reqwest::Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(false)
        .dns_resolver(ValidatingResolver)
        .pool_max_idle_per_host(64)
        .pool_idle_timeout(Duration::from_secs(30))
        .tcp_nodelay(true)
        .build()
        .expect("webhook reqwest::Client")
}

/// Pooled HTTP/HTTPS POST using a shared `reqwest::Client` (no redirects, capped response).
pub async fn http_post_with_client(
    client: &reqwest::Client,
    url: &str,
    headers: &BTreeMap<String, String>,
    body: &str,
    timeout: Duration,
) -> Result<(u16, String), String> {
    let parsed = url::Url::parse(url).map_err(|error| error.to_string())?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err(format!(
            "unsupported webhook scheme '{}': only http and https are delivered",
            parsed.scheme()
        ));
    }
    if parsed.host_str().is_none() {
        return Err("webhook URL has no host".to_owned());
    }
    validate_headers(headers)?;

    let mut request = client.post(url).timeout(timeout);
    let mut has_content_type = false;
    for (key, value) in headers {
        if key.eq_ignore_ascii_case("content-type") {
            has_content_type = true;
        }
        request = request.header(key.as_str(), value.as_str());
    }
    if !has_content_type {
        request = request.header("content-type", "application/json");
    }

    let response = request
        .body(body.to_owned())
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                "webhook delivery timed out".to_owned()
            } else {
                error.to_string()
            }
        })?;
    let status = response.status().as_u16();
    let bytes = response.bytes().await.map_err(|error| error.to_string())?;
    let capped = &bytes[..bytes.len().min(64 * 1024)];
    let response_body = crate::redact::redact_and_truncate(&String::from_utf8_lossy(capped), 4000);
    Ok((status, response_body))
}

/// Pooled HTTP/HTTPS POST using a process-wide fallback `reqwest::Client`.
pub async fn http_post(
    url: &str,
    headers: &BTreeMap<String, String>,
    body: &str,
    timeout: Duration,
) -> Result<(u16, String), String> {
    static FALLBACK_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = FALLBACK_CLIENT.get_or_init(build_webhook_client);
    http_post_with_client(client, url, headers, body, timeout).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config::test_config("/tmp/webhook-test.sqlite")
    }

    #[test]
    fn allowlist_matches_the_ts_behaviour() {
        let allowed = allowed_webhook_hosts(&config());
        assert!(allowed.contains(&"core.lab.internal:4103".to_owned()));
        assert!(allowed.contains(&"receiver.lab.internal".to_owned()));
        assert!(allowed.contains(&"hook.lab.internal:9443".to_owned()));
        for ok in [
            "http://core.lab.internal:4103/api/v1/inbound/webhook/x",
            "https://receiver.lab.internal/hook",
            "http://receiver.lab.internal:8080/hook",
            "https://hook.lab.internal:9443/a",
        ] {
            assert!(webhook_target_allowed(ok, &allowed), "{ok}");
        }
        for bad in [
            "http://169.254.169.254/latest/meta-data/",
            "http://127.0.0.1:4000/internal",
            "http://localhost/admin",
            "http://[::1]/",
            "http://core.lab.internal:4999/other-port",
            "http://hook.lab.internal:9444/wrong-port",
            "http://user:pass@receiver.lab.internal/hook",
            "http://receiver.lab.internal.evil.example/hook",
            "http://evil.example/?receiver.lab.internal",
            "file:///etc/passwd",
            "ftp://receiver.lab.internal/x",
            "javascript:alert(1)",
            "not a url",
            "",
        ] {
            assert!(!webhook_target_allowed(bad, &allowed), "{bad}");
        }
    }

    #[tokio::test]
    async fn unsupported_scheme_is_rejected_before_connecting() {
        let error = http_post(
            "ftp://hook.lab.internal/a",
            &BTreeMap::new(),
            "{}",
            Duration::from_millis(200),
        )
        .await
        .expect_err("unsupported scheme");
        assert!(error.contains("unsupported webhook scheme"), "{error}");
    }

    #[tokio::test]
    async fn header_injection_is_rejected_before_connecting() {
        let headers = BTreeMap::from([("X-Test".to_owned(), "ok\r\nInjected: 1".to_owned())]);
        let error = http_post(
            "http://127.0.0.1:9/hook",
            &headers,
            "{}",
            Duration::from_millis(200),
        )
        .await
        .expect_err("header injection");
        assert!(error.contains("invalid webhook header"), "{error}");
    }

    #[test]
    fn webhook_ssrf_guard_rejects_non_public_addresses() {
        for blocked in [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.1.1",
            "192.168.1.108",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "198.18.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fc00::1",
            "fe80::1",
            "ff02::1",
            "::ffff:127.0.0.1",
        ] {
            let ip: IpAddr = blocked.parse().expect("ip");
            assert!(is_non_public_ip(ip), "{blocked} must be non-public");
        }
        for public in [
            "8.8.8.8",
            "1.1.1.1",
            "93.184.216.34",
            "2606:4700:4700::1111",
        ] {
            let ip: IpAddr = public.parse().expect("ip");
            assert!(!is_non_public_ip(ip), "{public} should be public");
        }
    }

    #[tokio::test]
    async fn webhook_resolution_rejects_localhost_and_literal_targets_skip_dns() {
        let parsed = url::Url::parse("http://localhost/hook").expect("url");
        let error = resolve_webhook_target(&parsed)
            .await
            .expect_err("localhost resolves to loopback");
        assert!(error.contains("non-public"), "{error}");
        let literal = url::Url::parse("http://10.0.0.1/hook").expect("url");
        assert!(resolve_webhook_target(&literal)
            .await
            .expect("literal")
            .is_none());
    }

    #[test]
    fn every_emulated_rail_maps_to_a_profiled_webhook_signer() {
        assert_eq!(canonical_profile_code("cbl_lypay"), "cbl_lypay");
        assert_eq!(canonical_profile_code("evo_pay"), "evo_pay");
        assert_eq!(canonical_profile_code("yussor_pay"), "yussor");
        assert_eq!(
            profile_for("cbl_lypay").signature_header,
            profile_for("ly_pay").signature_header
        );
        for rail in &crate::chaos::RAIL_DESCRIPTORS {
            let profile = profile_for(rail.gateway_code);
            assert!(!profile.signature_header.is_empty());
            assert!(!profile_for(rail.rail_code).signature_header.is_empty());
        }
        assert_eq!(profile_for("edfali").signature_header, "X-Signature");
        assert_eq!(profile_for("sadad").timestamp_header, None);
        assert_eq!(profile_for("tlync").signature_header, "X-Signature");
    }

    #[test]
    fn signature_profiles_match_the_gateway_families() {
        assert_eq!(profile_for("cbl_lypay").signature_header, "X-Signature");
        assert_eq!(profile_for("evo_pay").signature_header, "X-Signature");
        assert_eq!(profile_for("moamalat").signature_header, "X-Signature");
        assert_eq!(
            profile_for("dpay").timestamp_header,
            Some("X-DPay-Timestamp")
        );
    }

    #[tokio::test]
    async fn forbidden_stored_target_fails_without_a_request() {
        let db = Db::memory().expect("db");
        let config = Arc::new(config());
        let service = WebhookService::new(db.clone(), config, Hub::new());
        let id = uuid_v7();
        db.execute(
            "INSERT INTO fake_webhook_deliveries
               (id, transaction_id, gateway_code, url, request_headers_json, request_body_raw,
                attempt, max_attempts, state, scheduled_for, created_at)
             VALUES (?, 't-1', 'tlync', 'http://127.0.0.1:9/pwned', '{}', '{}', 1, 3, 'QUEUED', ?, ?)",
            vec![text(id.clone()), text(now_iso()), text(now_iso())],
        )
        .expect("insert");
        let row = service.send(&id).await.expect("send").expect("row");
        assert_eq!(row["state"], "FAILED");
        assert!(row["error"]
            .as_str()
            .unwrap_or_default()
            .contains("not allowed"));
    }

    #[tokio::test]
    async fn dispatch_creates_duplicates_and_out_of_order_pending() {
        let db = Db::memory().expect("db");
        let config = Arc::new(Config {
            webhook_allowed_hosts: "127.0.0.1:9".to_owned(),
            core_inbound_base_url: "http://127.0.0.1:9/api/v1/inbound".to_owned(),
            ..config()
        });
        let service = WebhookService::new(db.clone(), config, Hub::new());
        let transaction = transaction(&db);
        let deliveries = service
            .dispatch(&DispatchInput {
                transaction: &transaction,
                event: "payment.paid",
                payload: json!({"reference": "REF-1", "status": "PAID"}),
                url: Some("http://127.0.0.1:9/hook"),
                behavior: WebhookBehavior {
                    duplicate_count: 3.0,
                    out_of_order_pending_after_paid: true,
                    ..WebhookBehavior::default()
                },
                headers: BTreeMap::new(),
                signer: WebhookSigner::Resolve,
            })
            .expect("dispatch");
        assert_eq!(deliveries.len(), 4);
        let pending = &deliveries[3];
        assert!(pending["request_body_raw"]
            .as_str()
            .unwrap_or_default()
            .contains("transaction.pending"));
    }

    fn transaction(db: &Db) -> crate::db::Transaction {
        transaction_with(db, "tlync", "tlync", "SANDBOX")
    }

    fn transaction_with(
        db: &Db,
        gateway_code: &str,
        rail_code: &str,
        execution_plane: &str,
    ) -> crate::db::Transaction {
        let now = now_iso();
        let transaction = crate::db::Transaction {
            id: uuid_v7(),
            gateway_code: gateway_code.to_owned(),
            rail_code: rail_code.to_owned(),
            execution_plane: execution_plane.to_owned(),
            env: execution_plane.to_owned(),
            our_reference: format!("WH-{}", uuid_v7()),
            provider_reference: format!("FK-{}-{}", gateway_code.to_uppercase(), uuid_v7()),
            network_reference: None,
            idempotency_key: None,
            requested_amount_wire: "10.00".to_owned(),
            normalized_amount_lyd: "10.0000".to_owned(),
            settled_amount_lyd: Some("10.0000".to_owned()),
            gateway_fee_lyd: "0.0000".to_owned(),
            currency: "LYD".to_owned(),
            collection_mode: "REDIRECT".to_owned(),
            customer_identifier_masked: None,
            expected_otp: Some("123456".to_owned()),
            merchant_id: None,
            qr_payload: None,
            deep_link_url: None,
            redirect_url: None,
            account_id: None,
            held_amount_lyd: None,
            status: "PAID".to_owned(),
            assigned_fail_phase: None,
            assigned_failure_mode: None,
            inquiry_override_status: None,
            return_url: None,
            cancel_url: None,
            webhook_url: None,
            is_seeded_historical: 0,
            created_at: now.clone(),
            updated_at: now,
        };
        crate::db::insert_transaction(db, &transaction).expect("insert");
        transaction
    }

    fn issue_provider_credential(
        db: &Db,
        config: &Config,
        provider: &str,
    ) -> crate::provider_auth::IssuedCredential {
        crate::provider_auth::issue_credential(
            db,
            &config.seeder_token,
            &crate::provider_auth::IssueInput {
                provider: provider.to_owned(),
                merchant_id: None,
                execution_plane: "SANDBOX".to_owned(),
                label: Some("webhook-test".to_owned()),
                scheme: None,
                expires_in_seconds: None,
            },
        )
        .expect("issue credential")
    }

    #[test]
    fn hmac_dispatch_uses_the_active_credential_webhook_secret_and_aliases() {
        let db = Db::memory().expect("db");
        let config = Arc::new(config());
        let service = WebhookService::new(db.clone(), config.clone(), Hub::new());
        let issued = issue_provider_credential(&db, &config, "yussor");
        assert_eq!(
            issued.webhook_secret,
            crate::provider_auth::derived_webhook_secret(
                &config.seeder_token,
                &issued.credential.key_id
            )
        );
        assert_ne!(issued.webhook_secret, issued.secret);
        // `yussor_pay` is an alias of the canonical `yussor` provider contract.
        let transaction = transaction_with(&db, "yussor_pay", "yussor_pay", "SANDBOX");
        let deliveries = service
            .prepare_dispatch(&DispatchInput {
                transaction: &transaction,
                event: "payment.paid",
                payload: json!({"reference": "REF-1", "network_reference": null}),
                url: Some("http://core.lab.internal:4103/api/v1/inbound/yussor_pay/sandbox/x"),
                behavior: WebhookBehavior::default(),
                headers: BTreeMap::new(),
                signer: WebhookSigner::Resolve,
            })
            .expect("prepare");
        let delivery = &deliveries[0];
        let timestamp = delivery.headers.get("timestamp").expect("timestamp header");
        let canonical = format!("{timestamp}.{}", delivery.request_body_raw);
        let expected = crate::crypto::hex_lower(
            &crate::crypto::hmac_sha256(issued.webhook_secret.as_bytes(), canonical.as_bytes())
                .expect("hmac"),
        );
        assert_eq!(
            delivery.headers.get("X-Signature").map(String::as_str),
            Some(expected.as_str())
        );
        let legacy = derive_secret(&config.seeder_token, "yussor", "webhook");
        let legacy_signature = crate::crypto::hex_lower(
            &crate::crypto::hmac_sha256(legacy.as_bytes(), canonical.as_bytes()).expect("hmac"),
        );
        assert_ne!(expected, legacy_signature);
    }

    #[test]
    fn dpay_dispatch_sends_the_manifest_timestamp_header() {
        let db = Db::memory().expect("db");
        let config = Arc::new(config());
        let service = WebhookService::new(db.clone(), config.clone(), Hub::new());
        let issued = issue_provider_credential(&db, &config, "dpay");
        let transaction = transaction_with(&db, "dpay", "dpay", "SANDBOX");
        let deliveries = service
            .prepare_dispatch(&DispatchInput {
                transaction: &transaction,
                event: "payment.paid",
                payload: json!({"reference": "REF-DPAY", "network_reference": null}),
                url: Some("http://core.lab.internal:4103/api/v1/inbound/dpay/sandbox/dpay-webhook"),
                behavior: WebhookBehavior::default(),
                headers: BTreeMap::new(),
                signer: WebhookSigner::Resolve,
            })
            .expect("prepare");
        let delivery = &deliveries[0];
        let timestamp = delivery
            .headers
            .get("X-DPay-Timestamp")
            .expect("DPay timestamp header");
        let canonical = format!("{timestamp}.{}", delivery.request_body_raw);
        let expected = crate::crypto::hex_lower(
            &crate::crypto::hmac_sha256(issued.webhook_secret.as_bytes(), canonical.as_bytes())
                .expect("hmac"),
        );
        assert_eq!(
            delivery.headers.get("X-DPay-Signature").map(String::as_str),
            Some(expected.as_str())
        );
    }

    #[test]
    fn rsa_dispatch_uses_a_runtime_key_and_control_response_exposes_its_public_key() {
        // Default config: the service uses the generated per-process RSA key, and credential
        // issuance returns the matching public PEM.
        let db = Db::memory().expect("db");
        let config = Arc::new(config());
        let service = WebhookService::new(db.clone(), config.clone(), Hub::new());
        let issued = issue_provider_credential(&db, &config, "evo_pay");
        let issued_json = issued.json();
        let public_key = issued_json["webhookPublicKey"]
            .as_str()
            .expect("webhookPublicKey")
            .to_owned();
        assert!(public_key.starts_with("-----BEGIN PUBLIC KEY-----"));
        assert_eq!(
            service.rsa_public_key_pem().expect("service public key"),
            public_key
        );
        assert_eq!(issued_json["webhookSecret"], json!(issued.webhook_secret));
        let transaction = transaction_with(&db, "evo_pay", "evo_pay", "SANDBOX");
        let deliveries = service
            .prepare_dispatch(&DispatchInput {
                transaction: &transaction,
                event: "payment.paid",
                payload: json!({"reference": "REF-EVO", "status": "PAID"}),
                url: Some(
                    "http://core.lab.internal:4103/api/v1/inbound/evo_pay/sandbox/evo_pay-webhook",
                ),
                behavior: WebhookBehavior::default(),
                headers: BTreeMap::new(),
                signer: WebhookSigner::Resolve,
            })
            .expect("prepare");
        let delivery = &deliveries[0];
        let signature = delivery.headers.get("X-Signature").expect("X-Signature");
        let payload: Value = serde_json::from_str(&delivery.request_body_raw).expect("body json");
        let profile = profile_for("evo_pay");
        let recipe = SigningRecipe {
            algorithm: profile.algorithm,
            canonicalization_mode: profile.canonicalization_mode,
            secret: public_key.clone(),
            secret_key_encoding: SecretEncoding::Pem,
            output_encoding: profile.output_encoding,
            template_string: None,
            included_fields: None,
            excluded_fields: None,
        };
        assert!(crate::crypto::verify(
            &recipe,
            &payload,
            signature,
            Some(&delivery.request_body_raw),
            None
        ));
    }

    #[test]
    fn rsa_dispatch_can_use_an_injected_test_key_path() {
        use std::process::Command;
        let generated = Command::new("openssl")
            .args([
                "genpkey",
                "-algorithm",
                "RSA",
                "-pkeyopt",
                "rsa_keygen_bits:2048",
            ])
            .output()
            .expect("openssl genpkey");
        assert!(generated.status.success());
        let path = std::env::temp_dir().join(format!("fake-rails-webhook-rsa-{}.pem", uuid_v7()));
        std::fs::write(&path, &generated.stdout).expect("write test key");
        let mut config = config();
        config.webhook_rsa_private_key_path = Some(path.to_string_lossy().into_owned());
        let db = Db::memory().expect("db");
        let service = WebhookService::new(db.clone(), Arc::new(config), Hub::new());
        let transaction = transaction_with(&db, "evo_pay", "evo_pay", "SANDBOX");
        let deliveries = service
            .prepare_dispatch(&DispatchInput {
                transaction: &transaction,
                event: "payment.paid",
                payload: json!({"reference": "REF-EVO-PATH"}),
                url: Some(
                    "http://core.lab.internal:4103/api/v1/inbound/evo_pay/sandbox/evo_pay-webhook",
                ),
                behavior: WebhookBehavior::default(),
                headers: BTreeMap::new(),
                signer: WebhookSigner::Resolve,
            })
            .expect("prepare");
        let public_key = service.rsa_public_key_pem().expect("public key");
        let delivery = &deliveries[0];
        let signature = delivery
            .headers
            .get("X-Signature")
            .expect("signature")
            .as_str();
        let payload: Value = serde_json::from_str(&delivery.request_body_raw).expect("body json");
        let profile = profile_for("evo_pay");
        let recipe = SigningRecipe {
            algorithm: profile.algorithm,
            canonicalization_mode: profile.canonicalization_mode,
            secret: public_key,
            secret_key_encoding: SecretEncoding::Pem,
            output_encoding: profile.output_encoding,
            template_string: None,
            included_fields: None,
            excluded_fields: None,
        };
        assert!(crate::crypto::verify(
            &recipe,
            &payload,
            signature,
            Some(&delivery.request_body_raw),
            None
        ));
        let _ = std::fs::remove_file(path);
    }

    #[tokio::test]
    async fn stale_sending_claim_is_reclaimed_but_active_lease_is_respected() {
        let db = Db::memory().expect("db");
        let service = WebhookService::new(db.clone(), Arc::new(config()), Hub::new());
        let stale_id = uuid_v7();
        let active_id = uuid_v7();
        for (id, lease) in [
            (&stale_id, "2000-01-01T00:00:00.000Z"),
            (&active_id, "2999-01-01T00:00:00.000Z"),
        ] {
            db.execute(
                "INSERT INTO fake_webhook_deliveries
                   (id, transaction_id, gateway_code, url, request_headers_json, request_body_raw,
                    attempt, max_attempts, state, scheduled_for, sent_at, created_at)
                 VALUES (?, 't-1', 'tlync', 'http://127.0.0.1:9/pwned', '{}', '{}', 1, 3, 'SENDING', ?, NULL, ?)",
                vec![text(id.clone()), text(lease), text(now_iso())],
            )
            .expect("insert");
        }
        let stale = service.send(&stale_id).await.expect("send").expect("row");
        assert_eq!(stale["state"], "FAILED");
        assert!(stale["error"]
            .as_str()
            .unwrap_or_default()
            .contains("not allowed"));
        let active = service.send(&active_id).await.expect("send").expect("row");
        assert_eq!(active["state"], "SENDING");
        assert!(active["sent_at"].is_null());
        assert!(active["error"].is_null());
        let raw_active = service.get(&active_id).expect("get").expect("row");
        assert_eq!(raw_active["state"], "SENDING");
    }

    #[tokio::test]
    async fn concurrent_senders_claim_a_delivery_once_and_sent_at_is_only_for_sent() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let address = listener.local_addr().expect("addr");
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let requests_task = requests.clone();
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                requests_task.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut buffer = [0_u8; 2048];
                let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut buffer).await;
                let _ = tokio::io::AsyncWriteExt::write_all(
                    &mut stream,
                    b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}",
                )
                .await;
            }
        });
        let db = Db::memory().expect("db");
        let config = Arc::new(Config {
            webhook_allowed_hosts: address.to_string(),
            core_inbound_base_url: format!("http://{address}/api/v1/inbound"),
            ..config()
        });
        let service = WebhookService::new(db.clone(), config, Hub::new());
        let id = uuid_v7();
        db.execute(
            "INSERT INTO fake_webhook_deliveries
               (id, transaction_id, gateway_code, url, request_headers_json, request_body_raw,
                attempt, max_attempts, state, scheduled_for, created_at)
             VALUES (?, 't-1', 'tlync', ?, '{}', '{}', 1, 3, 'QUEUED', ?, ?)",
            vec![
                text(id.clone()),
                text(format!("http://{address}/hook")),
                text(now_iso()),
                text(now_iso()),
            ],
        )
        .expect("insert");
        let (first, second) = tokio::join!(service.send(&id), service.send(&id));
        first.expect("first");
        second.expect("second");
        let row = service.get(&id).expect("get").expect("row");
        assert_eq!(row["state"], "SENT");
        assert!(row["sent_at"].as_str().is_some());
        assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 1);
        server.abort();
    }

    #[tokio::test]
    async fn non_2xx_failure_requeues_with_backoff_and_no_sent_at() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let address = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut buffer = [0_u8; 2048];
                let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut buffer).await;
                let _ = tokio::io::AsyncWriteExt::write_all(
                    &mut stream,
                    b"HTTP/1.1 500 Internal Server Error\r\ncontent-type: text/plain\r\ncontent-length: 4\r\nconnection: close\r\n\r\nfail",
                )
                .await;
            }
        });
        let db = Db::memory().expect("db");
        let config = Arc::new(Config {
            webhook_allowed_hosts: address.to_string(),
            core_inbound_base_url: format!("http://{address}/api/v1/inbound"),
            ..config()
        });
        let service = WebhookService::new(db.clone(), config, Hub::new());
        let id = uuid_v7();
        let now = now_iso();
        db.execute(
            "INSERT INTO fake_webhook_deliveries
               (id, transaction_id, gateway_code, url, request_headers_json, request_body_raw,
                attempt, max_attempts, state, scheduled_for, created_at)
             VALUES (?, 't-1', 'tlync', ?, '{}', '{}', 1, 3, 'QUEUED', ?, ?)",
            vec![
                text(id.clone()),
                text(format!("http://{address}/hook")),
                text(now.clone()),
                text(now),
            ],
        )
        .expect("insert");
        let row = service.send(&id).await.expect("send").expect("row");
        assert_eq!(row["state"], "QUEUED");
        assert_eq!(row["attempt"], 2);
        assert!(row["sent_at"].is_null());
        assert_eq!(row["response_status"], 500);
        assert_eq!(row["error"], "HTTP 500");
        let raw = service.get(&id).expect("get").expect("row");
        assert!(raw["scheduled_for"]
            .as_str()
            .is_some_and(|value| value > now_iso().as_str()));
        server.abort();
    }
}
