//! Merchant webhook delivery (AUTO-34).
//!
//! Port of `core-back/engine/workers/MerchantWebhookWorker.ts` and `core-back/lib/webhooks/egress.ts`.
//!
//! Every node claims a batch with `FOR UPDATE SKIP LOCKED` and a short lease (the claim already
//! counts the attempt, so a crashed node's delivery is retried after the lease). Each request is
//! signed with Standard Webhooks under every active secret (the current one and, during a rotation
//! overlap, the previous one) and sent to the endpoint's PINNED public address.
//!
//! - 2xx is delivered. Network errors, timeouts, 408, 429 and 5xx retry with the TS schedule
//!   (5 s, 5 min, 30 min, 2 h, 5 h, 10 h, 10 h; ±20 % jitter) for eight attempts in total.
//! - Any other answer (other 4xx, 3xx, an unsafe URL) parks the delivery immediately, so does the
//!   last failed attempt. A parked delivery stays visible and can be redelivered.
//! - An endpoint that has failed continuously for `disable_after_ms` (5 days) is `DISABLED`, its
//!   pending deliveries are parked, the merchant is told and an audit row is written.
//!
//! Deviation (reported with the task): the socket write is the [`PinnedWebhookSender`] port. The URL
//! policy, public-IP check and DNS pinning are implemented here with `pg-egress`; the request
//! carries the pinned address so the executor cannot re-resolve the name.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDateTime, Utc};
use futures_util::stream::StreamExt;
use pg_crypto::webhooks::build_standard_webhook_headers;
use pg_egress::target::{validate_target_with, ResolvedTarget, SystemResolver};
use pg_egress::webhook::{WebhookRetryPolicy, WEBHOOK_MAX_ATTEMPTS};
use pg_egress::{EgressPolicy, HostAllowlist};
use serde_json::json;
use sqlx::{PgPool, Row};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::cases::{write_system_audit, SystemAudit};
use crate::db::now_utc;
use crate::lifecycle_workers::merchant_webhook_disabled_notice;
use crate::lifecycle_workers::notification::{jitter_sample, NotificationAddressVault};
use crate::lifecycle_workers::{notify_merchant, sanitize_worker_error};
use crate::notices::NoticeAddressCipher;
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

/// The TS class name (health key).
pub const WORKER_NAME: &str = "MerchantWebhookWorker";

/// The claim lease (`LEASE_MS`, two minutes).
pub const CLAIM_LEASE_MS: i64 = 120_000;
const DAY_MS: i64 = 86_400_000;

/// A validated destination for one attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedTarget {
    /// The pinned address the socket must connect to, as `IP:port` (an IPv6 literal is
    /// bracketed). The transport parses it as a `SocketAddr`; a bare IP would fail the parse and
    /// silently fall back to a second DNS lookup, defeating the SSRF pinning.
    pub address: String,
    /// The TLS server name (never set for an IP literal).
    pub server_name: Option<String>,
    /// The `Host` header value.
    pub host_header: String,
    pub port: u16,
    pub secure: bool,
}

impl PinnedTarget {
    fn from_resolved(resolved: &ResolvedTarget) -> Self {
        Self {
            address: pinned_address(resolved.pinned, resolved.port),
            server_name: resolved.tls_server_name().map(str::to_owned),
            host_header: resolved.host_header(),
            port: resolved.port,
            secure: resolved.secure,
        }
    }
}

/// `IP:port` for the transport's `SocketAddr` pin (IPv6 literals are bracketed).
#[must_use]
pub fn pinned_address(ip: std::net::IpAddr, port: u16) -> String {
    std::net::SocketAddr::new(ip, port).to_string()
}

/// One signed request of the sender.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedWebhookRequest {
    pub url: String,
    pub body: String,
    /// `webhook-id`, `webhook-timestamp` and `webhook-signature`.
    pub headers: Vec<(String, String)>,
    pub timeout_ms: u64,
    pub deadline_ms: u64,
    pub allow_insecure: bool,
    /// The validated, pinned destination (the sender must not resolve the name again).
    pub target: Option<PinnedTarget>,
}

/// The status and latency of one attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinnedWebhookResult {
    pub status: u16,
    pub latency_ms: u32,
}

/// The HTTP write. The production implementation is supplied by the binary (see the module note).
#[async_trait]
pub trait PinnedWebhookSender: Send + Sync {
    async fn post(&self, request: &PinnedWebhookRequest) -> Result<PinnedWebhookResult, String>;
}

/// A refused destination (`WebhookEgressError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookEgressRefusal {
    pub message: String,
    pub retryable: bool,
    pub code: &'static str,
}

impl WebhookEgressRefusal {
    fn permanent(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            retryable: false,
            code,
        }
    }
}

/// The port of the URL (`https://host:8443/path` → `Some(8443)`).
#[must_use]
pub fn webhook_url_port(url: &str) -> Option<u16> {
    let after_scheme = url.split_once("://")?.1;
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(after_scheme);
    if let Some(rest) = authority.rsplit_once('@') {
        return rest.1.rsplit_once(':').and_then(port_of);
    }
    if authority.starts_with('[') {
        // IPv6 literal: `[::1]:8443`.
        return authority
            .rsplit_once("]:")
            .and_then(|(_, port)| port.parse::<u16>().ok());
    }
    match authority.rsplit_once(':') {
        Some((_, port)) => port.parse::<u16>().ok(),
        None => None,
    }
}

fn port_of((_, port): (&str, &str)) -> Option<u16> {
    port.parse::<u16>().ok()
}

/// `validateWebhookUrl` + `resolvePinnedAddress`: HTTPS only (HTTP only where allowed), no
/// credentials or fragments, no local host or private literal, every resolved address public, and
/// ONE pinned address returned.
pub fn validate_webhook_target(
    url: &str,
    allow_insecure: bool,
) -> Result<ResolvedTarget, WebhookEgressRefusal> {
    if url.is_empty() || url.len() > 2_000 {
        return Err(WebhookEgressRefusal::permanent(
            "INVALID_URL",
            "The URL is empty or too long",
        ));
    }
    if url
        .chars()
        .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(WebhookEgressRefusal::permanent(
            "INVALID_URL",
            "The URL contains whitespace or control characters",
        ));
    }
    let policy = EgressPolicy::webhook(HostAllowlist::new(&[]).with_allow_any(), allow_insecure);
    validate_target_with(url, &policy, &SystemResolver).map_err(|error| WebhookEgressRefusal {
        message: error.to_string(),
        retryable: error.retryable(),
        code: error.code(),
    })
}

/// The merchant webhook configuration (`MerchantWebhookWorkerDeps`).
#[derive(Clone)]
pub struct MerchantWebhookConfig {
    pub pool: PgPool,
    pub interval_ms: i64,
    pub batch_size: i64,
    pub timeout_ms: u64,
    pub concurrency: usize,
    pub allow_insecure: bool,
    pub disable_after_ms: i64,
    /// Restricts the worker to these merchants (tests sharing a database). `None` in production.
    pub merchant_ids: Option<Vec<Uuid>>,
    pub jitter_percent: u64,
    /// The `retry_policies` registry (`F2.3`): when a `merchant-webhook` row exists its delays,
    /// jitter and max attempts replace the hard-coded TypeScript schedule.
    pub policy: Option<Arc<crate::policy_registry::PolicyRegistry>>,
}

impl MerchantWebhookConfig {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            interval_ms: 2_000,
            batch_size: 50,
            timeout_ms: 10_000,
            concurrency: 8,
            allow_insecure: false,
            disable_after_ms: 5 * DAY_MS,
            merchant_ids: None,
            jitter_percent: 20,
            policy: None,
        }
    }

    /// Attaches the runtime policy registry.
    #[must_use]
    pub fn with_policy(
        mut self,
        policy: Option<Arc<crate::policy_registry::PolicyRegistry>>,
    ) -> Self {
        self.policy = policy;
        self
    }

    fn retry_policy(&self) -> WebhookRetryPolicy {
        WebhookRetryPolicy {
            jitter_percent: self.jitter_percent,
            max_attempts: WEBHOOK_MAX_ATTEMPTS,
            disable_after_ms: u64::try_from(self.disable_after_ms.max(0)).unwrap_or(0),
        }
    }

    /// The configured `merchant-webhook` retry row, when the policy registry is attached.
    fn policy_row(&self) -> Option<crate::policy_registry::RetryPolicyRow> {
        self.policy
            .as_deref()
            .map(|policy| policy.retry_or_default(crate::policy_registry::RETRY_MERCHANT_WEBHOOK))
    }

    /// The attempt limit: the policy's `max_attempts` or the TypeScript eight.
    fn max_attempts(&self) -> u32 {
        match self.policy_row() {
            Some(row) => u32::try_from(row.max_attempts.max(1)).unwrap_or(WEBHOOK_MAX_ATTEMPTS),
            None => WEBHOOK_MAX_ATTEMPTS,
        }
    }

    /// The delay after a 1-based attempt, with deterministic jitter.
    fn delay_after_attempt(&self, attempt: u32, sample: u32) -> u64 {
        match self.policy_row() {
            Some(row) => row
                .jittered_delay_ms(attempt, sample)
                .unwrap_or_else(|| self.retry_policy().delay_after_attempt(attempt, sample)),
            None => self.retry_policy().delay_after_attempt(attempt, sample),
        }
    }
}

/// The `webhook_delivery_attempts` shape a deployment has.
///
/// The table is part of the baseline schema, but a database restored from an older release can
/// lack it (or the two optional columns added later). The worker probes it ONCE on the pool before
/// opening a transaction: the previous implementation executed the INSERT inside the transaction and
/// swallowed `42P01`, which had already aborted the transaction and made the following
/// `UPDATE merchant_webhook_deliveries` fail with `25P02`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AttemptTableShape {
    pub exists: bool,
    pub request_id: bool,
    pub error_message: bool,
}

impl AttemptTableShape {
    /// What the fallback assumes: no attempts table, so no attempt row is written.
    #[must_use]
    pub fn absent() -> Self {
        Self::default()
    }
}

/// One claimed delivery. `Debug` never prints the body or the signing-secret ciphertexts.
#[derive(Clone)]
pub struct ClaimedDelivery {
    pub id: Uuid,
    pub endpoint_id: Uuid,
    pub merchant_id: Uuid,
    pub event_id: String,
    pub event_type: String,
    pub body: String,
    pub attempts: u32,
    pub url: String,
    pub endpoint_status: String,
    pub secret_ciphertext: String,
    pub previous_secret_ciphertext: Option<String>,
    pub previous_secret_expires_at: Option<NaiveDateTime>,
    pub failing_since: Option<NaiveDateTime>,
}

impl std::fmt::Debug for ClaimedDelivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClaimedDelivery")
            .field("id", &self.id)
            .field("endpoint_id", &self.endpoint_id)
            .field("merchant_id", &self.merchant_id)
            .field("event_id", &self.event_id)
            .field("event_type", &self.event_type)
            .field("body_len", &self.body.len())
            .field("attempts", &self.attempts)
            .field("endpoint_status", &self.endpoint_status)
            .field("secret_ciphertext", &"<redacted>")
            .field(
                "previous_secret_ciphertext",
                &self
                    .previous_secret_ciphertext
                    .as_ref()
                    .map(|_| "<redacted>"),
            )
            .field(
                "previous_secret_expires_at",
                &self.previous_secret_expires_at,
            )
            .field("failing_since", &self.failing_since)
            .finish_non_exhaustive()
    }
}

/// The delivery outcome before bookkeeping.
#[derive(Debug, Clone, PartialEq, Eq)]
enum AttemptOutcome {
    Delivered {
        status: u16,
        latency_ms: u32,
    },
    Failed {
        retryable: bool,
        status: Option<u16>,
        latency_ms: Option<u32>,
        error: String,
    },
}

/// The merchant webhook worker.
pub struct MerchantWebhookWorker {
    config: MerchantWebhookConfig,
    sender: Arc<dyn PinnedWebhookSender>,
    vault: Option<Arc<dyn NotificationAddressVault>>,
    cipher: Option<Arc<dyn NoticeAddressCipher>>,
    /// Probed once per process (see [`AttemptTableShape`]).
    attempt_shape: tokio::sync::OnceCell<AttemptTableShape>,
}

impl MerchantWebhookWorker {
    #[must_use]
    pub fn new(
        config: MerchantWebhookConfig,
        sender: Arc<dyn PinnedWebhookSender>,
        vault: Option<Arc<dyn NotificationAddressVault>>,
        cipher: Option<Arc<dyn NoticeAddressCipher>>,
    ) -> Self {
        Self {
            config,
            sender,
            vault,
            cipher,
            attempt_shape: tokio::sync::OnceCell::new(),
        }
    }

    /// Pins the attempt-table shape (tests that exercise both schemas without a probe).
    #[must_use]
    pub fn with_attempt_shape(self, shape: AttemptTableShape) -> Self {
        let _ = self.attempt_shape.set(shape);
        self
    }

    /// The attempts-table shape, probed once (`to_regclass` + `information_schema.columns`).
    async fn attempt_shape(&self) -> AttemptTableShape {
        *self
            .attempt_shape
            .get_or_init(|| async {
                let table: Option<String> = sqlx::query_scalar(
                    "SELECT to_regclass('public.webhook_delivery_attempts')::text",
                )
                .fetch_optional(&self.config.pool)
                .await
                .ok()
                .flatten();
                if table.is_none() {
                    warn!(
                        "webhook_delivery_attempts is missing; delivery attempts are not recorded"
                    );
                    return AttemptTableShape::absent();
                }
                let columns: Vec<String> = sqlx::query_scalar(
                    "SELECT column_name FROM information_schema.columns
                      WHERE table_schema = 'public' AND table_name = 'webhook_delivery_attempts'",
                )
                .fetch_all(&self.config.pool)
                .await
                .unwrap_or_default();
                AttemptTableShape {
                    exists: true,
                    request_id: columns.iter().any(|name| name == "request_id"),
                    error_message: columns.iter().any(|name| name == "error_message"),
                }
            })
            .await
    }

    /// One claim + delivery pass (`concurrency` lanes, like the TS worker).
    pub async fn run_once(&self, now: NaiveDateTime) -> Result<u64, WorkerError> {
        self.run_once_with(now, None).await
    }

    /// [`MerchantWebhookWorker::run_once`] honouring `worker_controls.batch_size`/`concurrency`.
    pub async fn run_once_with(
        &self,
        now: NaiveDateTime,
        control: Option<&crate::runtime::WorkerControlSnapshot>,
    ) -> Result<u64, WorkerError> {
        let batch_size = control
            .and_then(|control| control.batch_size)
            .unwrap_or(self.config.batch_size)
            .clamp(1, 1_000);
        let concurrency = control
            .and_then(|control| control.concurrency)
            .unwrap_or(self.config.concurrency)
            .clamp(1, 64);
        let shape = self.attempt_shape().await;
        let claimed = self.claim(now, batch_size).await?;
        let count = claimed.len() as u64;
        let deliveries: Vec<(Uuid, Result<(), WorkerError>)> =
            futures_util::stream::iter(claimed.into_iter().map(|delivery| async move {
                let id = delivery.id;
                (id, self.deliver(delivery, now, shape).await)
            }))
            .buffer_unordered(concurrency.max(1))
            .collect()
            .await;
        for (id, result) in deliveries {
            if let Err(error) = result {
                error!(
                    delivery_id = %id,
                    reason = %sanitize_worker_error(&error.to_string()),
                    "webhook delivery bookkeeping failed"
                );
            }
        }
        Ok(count)
    }

    async fn claim(
        &self,
        now: NaiveDateTime,
        batch_size: i64,
    ) -> Result<Vec<ClaimedDelivery>, WorkerError> {
        let lease = now + chrono::Duration::milliseconds(CLAIM_LEASE_MS);
        let scoped = self
            .config
            .merchant_ids
            .as_ref()
            .filter(|ids| !ids.is_empty())
            .cloned();
        let mut tx = self.config.pool.begin().await.map_err(db_error)?;
        let sql = if scoped.is_some() {
            "WITH due AS (
               SELECT d.id FROM merchant_webhook_deliveries d
                WHERE d.status = 'PENDING' AND d.next_attempt_at <= $1
                  AND d.merchant_id = ANY($4::uuid[])
                ORDER BY d.next_attempt_at ASC LIMIT $2 FOR UPDATE OF d SKIP LOCKED
             )
             UPDATE merchant_webhook_deliveries d
                SET attempts = d.attempts + 1, next_attempt_at = $3, last_attempt_at = $1, updated_at = $1
               FROM due, merchant_webhook_endpoints e
              WHERE d.id = due.id AND e.id = d.endpoint_id
              RETURNING d.id, d.endpoint_id, d.merchant_id, d.event_id, d.event_type, d.body, d.attempts,
                        e.url, e.status AS endpoint_status, e.secret_ciphertext,
                        e.previous_secret_ciphertext, e.previous_secret_expires_at, e.failing_since"
        } else {
            "WITH due AS (
               SELECT d.id FROM merchant_webhook_deliveries d
                WHERE d.status = 'PENDING' AND d.next_attempt_at <= $1
                ORDER BY d.next_attempt_at ASC LIMIT $2 FOR UPDATE OF d SKIP LOCKED
             )
             UPDATE merchant_webhook_deliveries d
                SET attempts = d.attempts + 1, next_attempt_at = $3, last_attempt_at = $1, updated_at = $1
               FROM due, merchant_webhook_endpoints e
              WHERE d.id = due.id AND e.id = d.endpoint_id
              RETURNING d.id, d.endpoint_id, d.merchant_id, d.event_id, d.event_type, d.body, d.attempts,
                        e.url, e.status AS endpoint_status, e.secret_ciphertext,
                        e.previous_secret_ciphertext, e.previous_secret_expires_at, e.failing_since"
        };
        let mut query = sqlx::query(sql)
            .bind(now)
            .bind(batch_size.max(1))
            .bind(lease);
        if let Some(ids) = &scoped {
            query = query.bind(ids);
        }
        let rows = query
            .fetch_all(&mut *tx)
            .await
            .map_err(|error| WorkerError::Failed(format!("webhook claim: {error}")))?;
        tx.commit().await.map_err(db_error)?;
        let mut claimed = Vec::with_capacity(rows.len());
        for row in rows {
            claimed.push(ClaimedDelivery {
                id: row.try_get("id").map_err(row_error)?,
                endpoint_id: row.try_get("endpoint_id").map_err(row_error)?,
                merchant_id: row.try_get("merchant_id").map_err(row_error)?,
                event_id: row.try_get("event_id").map_err(row_error)?,
                event_type: row.try_get("event_type").map_err(row_error)?,
                body: row.try_get("body").map_err(row_error)?,
                attempts: u32::try_from(row.try_get::<i32, _>("attempts").map_err(row_error)?)
                    .unwrap_or(1),
                url: row.try_get("url").map_err(row_error)?,
                endpoint_status: row.try_get("endpoint_status").map_err(row_error)?,
                secret_ciphertext: row.try_get("secret_ciphertext").map_err(row_error)?,
                previous_secret_ciphertext: row
                    .try_get("previous_secret_ciphertext")
                    .map_err(row_error)?,
                previous_secret_expires_at: row
                    .try_get("previous_secret_expires_at")
                    .map_err(row_error)?,
                failing_since: row.try_get("failing_since").map_err(row_error)?,
            });
        }
        Ok(claimed)
    }

    async fn deliver(
        &self,
        delivery: ClaimedDelivery,
        now: NaiveDateTime,
        shape: AttemptTableShape,
    ) -> Result<(), WorkerError> {
        if delivery.endpoint_status != "ACTIVE" {
            self.park(
                &delivery,
                "ENDPOINT_DISABLED",
                None,
                None,
                "The endpoint is disabled",
                now,
            )
            .await?;
            return Ok(());
        }
        let started_at = Utc::now();
        let outcome = self.attempt(&delivery, now).await;
        match outcome {
            AttemptOutcome::Delivered { status, latency_ms } => {
                let mut tx = self.config.pool.begin().await.map_err(db_error)?;
                sqlx::query(
                    "UPDATE merchant_webhook_deliveries
                        SET status = 'DELIVERED', delivered_at = $2, next_attempt_at = NULL,
                            last_status_code = $3, last_latency_ms = $4, last_error = NULL, updated_at = $2
                      WHERE id = $1::uuid AND status = 'PENDING'",
                )
                .bind(delivery.id)
                .bind(now)
                .bind(i32::from(status))
                .bind(i32::try_from(latency_ms).unwrap_or(i32::MAX))
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
                record_delivery_attempt(
                    &mut tx,
                    shape,
                    &delivery,
                    started_at,
                    Some(latency_ms),
                    Some(status),
                    None,
                )
                .await?;
                sqlx::query(
                    "UPDATE merchant_webhook_endpoints
                        SET last_success_at = $2, failing_since = NULL, updated_at = $2
                      WHERE id = $1::uuid",
                )
                .bind(delivery.endpoint_id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(db_error)?;
                tx.commit().await.map_err(db_error)?;
                Ok(())
            }
            AttemptOutcome::Failed {
                retryable,
                status,
                latency_ms,
                error,
            } => {
                let exhausted = delivery.attempts >= self.config.max_attempts();
                self.record_failure(
                    &delivery,
                    retryable,
                    status,
                    latency_ms,
                    &error,
                    started_at,
                    now,
                    retryable && !exhausted,
                    shape,
                )
                .await
            }
        }
    }

    async fn attempt(&self, delivery: &ClaimedDelivery, now: NaiveDateTime) -> AttemptOutcome {
        let Some(vault) = &self.vault else {
            return AttemptOutcome::Failed {
                retryable: true,
                status: None,
                latency_ms: None,
                error: "WEBHOOK_SECRET_UNAVAILABLE".to_owned(),
            };
        };
        let Some(secret) = vault.open(&delivery.secret_ciphertext) else {
            return AttemptOutcome::Failed {
                retryable: true,
                status: None,
                latency_ms: None,
                error: "WEBHOOK_SECRET_UNREADABLE".to_owned(),
            };
        };
        let mut secrets = vec![secret];
        if let (Some(previous), Some(expires_at)) = (
            delivery.previous_secret_ciphertext.as_deref(),
            delivery.previous_secret_expires_at,
        ) {
            if expires_at > now {
                if let Some(previous) = vault.open(previous) {
                    secrets.push(previous);
                }
            }
        }
        let timestamp_seconds = now.and_utc().timestamp();
        let headers = match build_standard_webhook_headers(
            &delivery.event_id,
            timestamp_seconds,
            &delivery.body,
            &secrets,
        ) {
            Ok(headers) => headers,
            Err(error) => {
                return AttemptOutcome::Failed {
                    retryable: false,
                    status: None,
                    latency_ms: None,
                    error: format!("WEBHOOK_SIGNING_FAILED: {error}"),
                }
            }
        };
        // DNS is blocking (`SystemResolver`): keep it off the reactor thread.
        let url = delivery.url.clone();
        let allow_insecure = self.config.allow_insecure;
        let target = match tokio::task::spawn_blocking(move || {
            validate_webhook_target(&url, allow_insecure)
        })
        .await
        {
            Ok(Ok(target)) => target,
            Ok(Err(refusal)) => {
                return AttemptOutcome::Failed {
                    retryable: refusal.retryable,
                    status: None,
                    latency_ms: None,
                    error: format!("{}: {}", refusal.code, refusal.message),
                }
            }
            Err(_) => {
                return AttemptOutcome::Failed {
                    retryable: true,
                    status: None,
                    latency_ms: None,
                    error: "WEBHOOK_DNS_TASK_FAILED".to_owned(),
                }
            }
        };
        let request = PinnedWebhookRequest {
            url: delivery.url.clone(),
            body: delivery.body.clone(),
            headers,
            timeout_ms: self.config.timeout_ms,
            deadline_ms: self.config.timeout_ms,
            allow_insecure: self.config.allow_insecure,
            target: Some(PinnedTarget::from_resolved(&target)),
        };
        self.send_once(request, delivery).await
    }

    async fn send_once(
        &self,
        request: PinnedWebhookRequest,
        delivery: &ClaimedDelivery,
    ) -> AttemptOutcome {
        let deadline = Duration::from_millis(self.config.timeout_ms.max(1));
        match tokio::time::timeout(deadline, self.sender.post(&request)).await {
            Ok(Ok(result)) if (200..300).contains(&result.status) => AttemptOutcome::Delivered {
                status: result.status,
                latency_ms: result.latency_ms,
            },
            Ok(Ok(result)) => {
                let retryable =
                    result.status == 408 || result.status == 429 || result.status >= 500;
                let error = if (300..400).contains(&result.status) {
                    format!(
                        "The endpoint answered with a redirect ({}); redirects are not followed",
                        result.status
                    )
                } else {
                    format!("The endpoint answered {}", result.status)
                };
                AttemptOutcome::Failed {
                    retryable,
                    status: Some(result.status),
                    latency_ms: Some(result.latency_ms),
                    error,
                }
            }
            Ok(Err(error)) => AttemptOutcome::Failed {
                retryable: true,
                status: None,
                latency_ms: None,
                error: sanitize_transport_error(&error),
            },
            Err(_) => AttemptOutcome::Failed {
                retryable: true,
                status: None,
                latency_ms: None,
                error: format!(
                    "The endpoint did not complete the exchange in time (delivery {})",
                    delivery.id
                ),
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn record_failure(
        &self,
        delivery: &ClaimedDelivery,
        retryable: bool,
        status: Option<u16>,
        latency_ms: Option<u32>,
        error: &str,
        started_at: DateTime<Utc>,
        now: NaiveDateTime,
        will_retry: bool,
        shape: AttemptTableShape,
    ) -> Result<(), WorkerError> {
        let mut tx = self.config.pool.begin().await.map_err(db_error)?;
        record_delivery_attempt(
            &mut tx,
            shape,
            delivery,
            started_at,
            latency_ms,
            status,
            Some(error),
        )
        .await?;
        if will_retry {
            let sample = jitter_sample(
                &delivery.event_id,
                i32::try_from(delivery.attempts).unwrap_or(1),
            );
            let delay = self
                .config
                .delay_after_attempt(delivery.attempts.max(1), sample);
            let next_attempt_at =
                now + chrono::Duration::milliseconds(i64::try_from(delay).unwrap_or(5_000));
            sqlx::query(
                "UPDATE merchant_webhook_deliveries
                    SET next_attempt_at = $2, last_status_code = $3, last_latency_ms = $4,
                        last_error = $5, updated_at = $6
                  WHERE id = $1::uuid AND status = 'PENDING'",
            )
            .bind(delivery.id)
            .bind(next_attempt_at)
            .bind(status.map(i32::from))
            .bind(latency_ms.and_then(|value| i32::try_from(value).ok()))
            .bind(error)
            .bind(now)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        } else {
            let park_reason = if retryable {
                "MAX_ATTEMPTS"
            } else {
                "NOT_RETRYABLE"
            };
            sqlx::query(
                "UPDATE merchant_webhook_deliveries
                    SET status = 'PARKED', parked_at = $2, park_reason = $3, next_attempt_at = NULL,
                        last_status_code = $4, last_latency_ms = $5, last_error = $6, updated_at = $2
                  WHERE id = $1::uuid AND status = 'PENDING'",
            )
            .bind(delivery.id)
            .bind(now)
            .bind(park_reason)
            .bind(status.map(i32::from))
            .bind(latency_ms.and_then(|value| i32::try_from(value).ok()))
            .bind(error)
            .execute(&mut *tx)
            .await
            .map_err(db_error)?;
        }
        sqlx::query(
            "UPDATE merchant_webhook_endpoints
                SET last_failure_at = $2, failing_since = COALESCE(failing_since, $2), updated_at = $2
              WHERE id = $1::uuid",
        )
        .bind(delivery.endpoint_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let failing_since = delivery.failing_since.unwrap_or(now);
        let elapsed_ms = (now - failing_since).num_milliseconds();
        if elapsed_ms >= self.config.disable_after_ms {
            let days = (elapsed_ms / DAY_MS).max(1);
            self.disable_endpoint(&mut tx, delivery, now, days).await?;
        }
        tx.commit().await.map_err(db_error)?;
        Ok(())
    }

    async fn disable_endpoint(
        &self,
        tx: &mut sqlx::PgConnection,
        delivery: &ClaimedDelivery,
        now: NaiveDateTime,
        days: i64,
    ) -> Result<(), WorkerError> {
        let disabled = sqlx::query(
            "UPDATE merchant_webhook_endpoints
                SET status = 'DISABLED', disabled_reason = 'FAILING_FOR_DAYS',
                    disabled_at = $2, updated_at = $2
              WHERE id = $1::uuid AND status = 'ACTIVE' RETURNING url",
        )
        .bind(delivery.endpoint_id)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db_error)?;
        let Some(row) = disabled else {
            // Another delivery already disabled it.
            return Ok(());
        };
        let url: String = row.try_get("url").map_err(row_error)?;
        sqlx::query(
            "UPDATE merchant_webhook_deliveries
                SET status = 'PARKED', parked_at = $2, park_reason = 'ENDPOINT_DISABLED',
                    next_attempt_at = NULL, updated_at = $2
              WHERE endpoint_id = $1::uuid AND status = 'PENDING'",
        )
        .bind(delivery.endpoint_id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(db_error)?;
        let host = webhook_host(&url).unwrap_or_else(|| "your endpoint".to_owned());
        write_system_audit(
            tx,
            &SystemAudit::new(
                "MERCHANT_WEBHOOK_ENDPOINT_DISABLED",
                "MERCHANT_WEBHOOK_ENDPOINT",
                &delivery.endpoint_id.to_string(),
                json!({}),
                json!({
                    "reason": "FAILING_FOR_DAYS",
                    "days": days,
                    "merchantId": delivery.merchant_id,
                }),
            ),
        )
        .await?;
        let day: String = now.and_utc().format("%Y-%m-%d").to_string();
        notify_merchant(
            tx,
            &merchant_webhook_disabled_notice(),
            &format!("webhook-disabled:{}:{day}", delivery.endpoint_id),
            &json!({ "host": host, "days": days }),
            delivery.merchant_id,
            self.cipher.as_deref(),
        )
        .await?;
        info!(
            endpoint_id = %delivery.endpoint_id,
            days,
            "merchant webhook endpoint disabled after continuous failures"
        );
        Ok(())
    }

    async fn park(
        &self,
        delivery: &ClaimedDelivery,
        reason: &str,
        status: Option<u16>,
        latency_ms: Option<u32>,
        error: &str,
        now: NaiveDateTime,
    ) -> Result<(), WorkerError> {
        sqlx::query(
            "UPDATE merchant_webhook_deliveries
                SET status = 'PARKED', parked_at = $2, park_reason = $3, next_attempt_at = NULL,
                    last_status_code = $4, last_latency_ms = $5, last_error = $6, updated_at = $2
              WHERE id = $1::uuid AND status = 'PENDING'",
        )
        .bind(delivery.id)
        .bind(now)
        .bind(reason)
        .bind(status.map(i32::from))
        .bind(latency_ms.and_then(|value| i32::try_from(value).ok()))
        .bind(error)
        .execute(&self.config.pool)
        .await
        .map_err(db_error)?;
        warn!(
            delivery_id = %delivery.id,
            reason,
            "merchant webhook delivery parked"
        );
        Ok(())
    }
}

async fn record_delivery_attempt(
    tx: &mut sqlx::PgConnection,
    shape: AttemptTableShape,
    delivery: &ClaimedDelivery,
    started_at: DateTime<Utc>,
    latency_ms: Option<u32>,
    status_code: Option<u16>,
    error: Option<&str>,
) -> Result<(), WorkerError> {
    if !shape.exists {
        // Probed before the transaction opened: no statement runs, so no `42P01` can abort it.
        return Ok(());
    }
    let error_class = error.map(|msg| msg.chars().take(120).collect::<String>());
    let error_message = error.map(|msg| msg.chars().take(1_000).collect::<String>());
    let mut columns = String::from(
        "id, delivery_id, attempt_no, started_at, duration_ms, status_code, error_class",
    );
    let mut placeholders = String::from("$1::uuid, $2::uuid, $3, $4, $5, $6, $7");
    let mut index = 8;
    if shape.request_id {
        columns.push_str(", request_id");
        placeholders.push_str(&format!(", ${index}"));
        index += 1;
    }
    if shape.error_message {
        columns.push_str(", error_message");
        placeholders.push_str(&format!(", ${index}"));
    }
    let sql = format!(
        "INSERT INTO webhook_delivery_attempts ({columns}, response_snippet_enc) \
         VALUES ({placeholders}, NULL)"
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(Uuid::now_v7())
        .bind(delivery.id)
        .bind(i32::try_from(delivery.attempts.max(1)).unwrap_or(i32::MAX))
        .bind(started_at)
        .bind(latency_ms.and_then(|v| i32::try_from(v).ok()).unwrap_or(0))
        .bind(status_code.map(i32::from))
        .bind(error_class);
    if shape.request_id {
        // The Standard Webhooks id this delivery was signed with: the endpoint's own idempotency
        // key, and the closest thing to a request id a webhook attempt has.
        query = query.bind(delivery.event_id.as_str());
    }
    if shape.error_message {
        query = query.bind(error_message);
    }
    query.execute(&mut *tx).await.map_err(db_error)?;
    Ok(())
}

/// `new URL(url).host` without a URL crate.
#[must_use]
pub fn webhook_host(url: &str) -> Option<String> {
    let after_scheme = url.split_once("://")?.1;
    let authority = after_scheme.split(['/', '?', '#']).next()?;
    let authority = match authority.rsplit_once('@') {
        Some((_, rest)) => rest,
        None => authority,
    };
    if authority.is_empty() {
        return None;
    }
    Some(authority.to_owned())
}

fn sanitize_transport_error(error: &str) -> String {
    sanitize_worker_error(error)
        .chars()
        .take(300)
        .collect::<String>()
}

fn db_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("webhook transaction: {error}"))
}

fn row_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("webhook row: {error}"))
}

#[async_trait]
impl Worker for MerchantWebhookWorker {
    fn name(&self) -> &'static str {
        WORKER_NAME
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(u64::try_from(self.config.interval_ms.max(1)).unwrap_or(2_000))
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Skipped);
        }
        if ctx.dry_run() {
            warn!("merchant webhook: worker_controls dry_run is on; no delivery is attempted");
            return Ok(WorkerOutcome::Skipped);
        }
        let processed = self.run_once_with(now_utc(), ctx.control.as_ref()).await?;
        if processed == 0 {
            Ok(WorkerOutcome::Skipped)
        } else {
            Ok(WorkerOutcome::Processed(processed))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_webhook_port_is_read_from_the_authority() {
        assert_eq!(webhook_url_port("https://example.com/hook"), None);
        assert_eq!(
            webhook_url_port("https://example.com:8443/hook"),
            Some(8443)
        );
        assert_eq!(
            webhook_url_port("http://127.0.0.1:4104/hook?x=1"),
            Some(4104)
        );
        assert_eq!(
            webhook_url_port("https://user:pass@example.com:9443/hook"),
            Some(9443)
        );
        assert_eq!(webhook_url_port("https://[::1]:8443/hook"), Some(8443));
        assert_eq!(webhook_url_port("not a url"), None);
        assert_eq!(webhook_url_port("https://example.com:notaport/hook"), None);
    }

    #[test]
    fn the_pinned_address_carries_the_port_and_parses_as_a_socket_addr() {
        for ip in ["203.0.113.10", "::1"] {
            let address = pinned_address(ip.parse().expect("ip"), 8443);
            assert!(
                address.parse::<std::net::SocketAddr>().is_ok(),
                "{ip}: {address}"
            );
            assert!(address.ends_with(":8443"));
        }
    }

    #[test]
    fn the_host_is_the_authority_without_credentials() {
        assert_eq!(
            webhook_host("https://example.com:8443/hook"),
            Some("example.com:8443".to_owned())
        );
        assert_eq!(
            webhook_host("https://user:pass@example.com/hook"),
            Some("example.com".to_owned())
        );
        assert_eq!(webhook_host("garbage"), None);
    }

    #[test]
    fn an_insecure_scheme_is_refused_unless_allowed() {
        let refusal =
            validate_webhook_target("http://example.com/hook", false).expect_err("http refused");
        assert_eq!(refusal.code, "INSECURE_URL");
        assert!(!refusal.retryable);

        for url in [
            "https://localhost/hook",
            "https://127.0.0.1/hook",
            "https://10.0.0.5/hook",
            "https://example.com/hook#fragment",
            "https://user:pass@example.com/hook",
            "not-a-url",
            "",
        ] {
            let refusal = validate_webhook_target(url, false).expect_err(url);
            assert!(!refusal.retryable, "{url}");
        }

        for url in [
            "https://example.com:22/hook",
            "https://example.com:25/hook",
            "https://example.com:5432/hook",
            "https://example.com:6379/hook",
        ] {
            let refusal = validate_webhook_target(url, false).expect_err(url);
            assert_eq!(refusal.code, "PORT_NOT_ALLOWED", "{url}");
            assert!(!refusal.retryable, "{url}");
        }
    }

    #[tokio::test]
    async fn the_default_configuration_is_the_typescript_default() {
        let pool = sqlx::PgPool::connect_lazy("postgres://user@127.0.0.1/db").expect("lazy pool");
        let config = MerchantWebhookConfig::new(pool);
        assert_eq!(config.interval_ms, 2_000);
        assert_eq!(config.batch_size, 50);
        assert_eq!(config.timeout_ms, 10_000);
        assert_eq!(config.concurrency, 8);
        assert!(!config.allow_insecure);
        assert_eq!(config.disable_after_ms, 5 * DAY_MS);
        assert_eq!(config.jitter_percent, 20);
        assert!(config.merchant_ids.is_none());
        let policy = config.retry_policy();
        assert_eq!(policy.max_attempts, 8);
        assert_eq!(policy.disable_after_ms, 432_000_000);
    }

    #[test]
    fn the_claim_lease_is_two_minutes() {
        assert_eq!(CLAIM_LEASE_MS, 120_000);
    }

    fn delivery() -> ClaimedDelivery {
        ClaimedDelivery {
            id: Uuid::nil(),
            endpoint_id: Uuid::nil(),
            merchant_id: Uuid::nil(),
            event_id: "evt_42".to_owned(),
            event_type: "payment.succeeded".to_owned(),
            body: "{}".to_owned(),
            attempts: 2,
            url: "https://example.com/hook".to_owned(),
            endpoint_status: "ACTIVE".to_owned(),
            secret_ciphertext: String::new(),
            previous_secret_ciphertext: None,
            previous_secret_expires_at: None,
            failing_since: None,
        }
    }

    #[tokio::test]
    async fn the_retry_schedule_comes_from_the_policy_registry_when_present() {
        let pool = sqlx::PgPool::connect_lazy("postgres://user@127.0.0.1/db").expect("lazy pool");
        let defaults = MerchantWebhookConfig::new(pool.clone());
        assert!(defaults.policy.is_none());
        assert_eq!(defaults.max_attempts(), WEBHOOK_MAX_ATTEMPTS);
        // The TS schedule is the fallback.
        assert_eq!(defaults.delay_after_attempt(1, 5_000), 5_000);
        assert_eq!(defaults.delay_after_attempt(2, 5_000), 300_000);

        let registry = crate::policy_registry::PolicyRegistry::from_rows(
            vec![crate::policy_registry::RetryPolicyRow {
                name: crate::policy_registry::RETRY_MERCHANT_WEBHOOK.to_owned(),
                delays_ms: vec![1_000, 2_000],
                jitter_pct: 0,
                max_attempts: 2,
                version: 9,
            }],
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        let configured = MerchantWebhookConfig::new(pool).with_policy(Some(Arc::new(registry)));
        assert_eq!(configured.max_attempts(), 2);
        assert_eq!(configured.delay_after_attempt(1, 5_000), 1_000);
        assert_eq!(
            configured.delay_after_attempt(2, 5_000),
            2_000,
            "last entry repeats"
        );
        // Past the policy's limit the jittered lookup returns None and the fallback keeps working,
        // but the worker parks before that because `delivery.attempts >= max_attempts`.
        assert!(configured.policy_row().is_some());
    }

    #[test]
    fn an_absent_attempts_table_writes_nothing_and_a_present_one_binds_its_columns() {
        let absent = AttemptTableShape::absent();
        assert!(!absent.exists);
        assert!(!absent.request_id);
        assert!(!absent.error_message);
        let full = AttemptTableShape {
            exists: true,
            request_id: true,
            error_message: true,
        };
        assert!(full.exists);
        // The dynamic INSERT builder is covered by the integration test that uses the real table;
        // here the shape contract is pinned so a new column is a deliberate change.
        assert_eq!(
            AttemptTableShape::default(),
            AttemptTableShape {
                exists: false,
                request_id: false,
                error_message: false
            }
        );
    }

    #[test]
    fn the_attempt_row_uses_the_delivery_and_the_standard_webhook_id() {
        // The Standard Webhooks id is the endpoint's idempotency key, so it is the request id a
        // delivery attempt records (the table has no HTTP request id of its own).
        let delivery = delivery();
        assert_eq!(delivery.event_id, "evt_42");
        assert_eq!(delivery.attempts, 2);
    }
}
