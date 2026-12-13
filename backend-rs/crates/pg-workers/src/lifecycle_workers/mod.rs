//! Attempt-lifecycle, notification and webhook workers (P6-T03..T05), owned by the
//! `workers-lifecycle` agent.
//!
//! | Module | TypeScript source |
//! | :--- | :--- |
//! | [`deadline`] | `engine/workers/{DeadlineWorker.ts,deadlines/*}` (AUTO-04, AUTO-22) |
//! | [`expiry_notice`] | `engine/workers/ExpiryNoticeWorker.ts` (AUTO-08, AUTO-26) |
//! | [`outbox_notification`] | `engine/workers/OutboxNotificationWorker.ts` + `engine/notifications/*` |
//! | [`merchant_webhook`] | `engine/workers/MerchantWebhookWorker.ts` + `lib/webhooks/*` (AUTO-34) |
//! | [`background_jobs`] | `engine/workers/{BackgroundJobWorker,BackgroundJobHandlers}.ts` + `StatementIngestor` subset |
//! | [`calendar`] | `engine/workers/deadlines/businessTime.ts` |
//! | [`notification`] | `engine/notifications/{NotificationTransport,CommunicationTransport}.ts` |
//!
//! Every worker is a [`crate::runtime::Worker`]. [`create_lifecycle_workers`] returns them in the
//! `productionRuntime` registration order (OutboxNotification, BackgroundJob, ExpiryNotice,
//! Deadline, MerchantWebhook); a worker whose sub-configuration is `None` is disabled, which is how
//! the binary applies `WORKER_*_ENABLED`.
//!
//! Shared invariants of the family:
//!
//! - every lifecycle action is guarded by a `deadline_stages` row claimed with
//!   `INSERT … ON CONFLICT DO NOTHING` in the SAME transaction as the action, so a repeated tick,
//!   a restart or a second node performs it exactly once;
//! - notices are queued on the notification outbox with a stable event key, so the outbox worker is
//!   the only component that talks to a provider;
//! - secrets, one-time codes, addresses, webhook bodies and AML details are never logged.
//!
//! ## Configuration keys
//!
//! The workers take explicit config structs (the binary config layer owns the environment), matching
//! the existing `remaining_workers` boundary. The keys that fill them:
//!
//! | Worker | Keys |
//! | :--- | :--- |
//! | OutboxNotification | none (TS class defaults: 5 s, 50 per batch, lease 120 s, 8 attempts, 60 s → 1 h backoff) |
//! | BackgroundJob | `WORKER_BACKGROUND_JOBS_{ENABLED,INTERVAL_MS,BATCH_SIZE,LEASE_SECONDS}` |
//! | ExpiryNotice | `WORKER_EXPIRY_NOTICE_{ENABLED,INTERVAL_MS}`, `TOKEN_EXPIRY_NOTICE_DAYS`, `CREDENTIAL_EXPIRY_NOTICE_DAYS`, `CREDENTIAL_EXPIRY_CASE_DAYS`, `CREDENTIAL_REVERIFY_{AFTER_HOURS,BATCH_SIZE,DRY_RUN}`, `DEADLINE_{CATCHUP_HOURS,CASE_SLA_HOURS}` |
//! | Deadline | `WORKER_DEADLINE_{ENABLED,INTERVAL_MS,BATCH_SIZE}`, `DEADLINE_CASE_REMINDER_LEAD_MINUTES`, `DEADLINE_JOIN_REMINDER_LEAD_HOURS`, `DEADLINE_CATCHUP_HOURS`, `DEADLINE_CASE_SLA_HOURS`, `DISPUTE_REMINDER_HOURS`, `DISPUTE_RULING_SLA_DAYS`, `CASHOUT_SLA_{BUSINESS_HOURS,REMINDER_RATIO}`, `EMERGENCY_RATIFICATION_GRACE_HOURS`, `EMERGENCY_ESCALATE_EVERY_HOURS`, `EMERGENCY_REMINDER_HOURS`, `REGULATORY_REPORT_REMINDER_BUSINESS_DAYS` |
//! | MerchantWebhook | `WORKER_MERCHANT_WEBHOOK_{ENABLED,INTERVAL_MS,BATCH_SIZE}`, `MERCHANT_WEBHOOK_{TIMEOUT_MS,CONCURRENCY,ALLOW_INSECURE,DISABLE_AFTER_DAYS,ROTATION_OVERLAP_HOURS}` |
//! | Notifications | `SMTP_*`, `SMS_*`, `COMMUNICATION_*`, `NOTIFICATION_WEBHOOK_{URL,TIMEOUT_MS}` and the `communication.{email,sms,policy}` Platform Settings (with their encrypted secrets) |
//! | Background jobs | `WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS` (platform monitor), `REFUND_INQUIRY_{DRY_RUN,WINDOW_SECONDS}` |

#![forbid(unsafe_code)]

pub mod audit_shipper;
pub mod background_jobs;
pub mod calendar;
pub mod deadline;
pub mod expiry_notice;
pub mod merchant_webhook;
pub mod notification;
pub mod outbox_notification;

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::NaiveDateTime;
use pg_types::generated::enums::ConfidentialityClass;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::notices::{
    bilingual_notice, ensure_notice_templates_cached, has_real_address, mask_notice_address,
    queue_notice, NoticeAddressCipher, NoticeDefinition, QueueNoticeInput, MAX_EVENT_ID_LENGTH,
    NOTICE_ADDRESS_AAD,
};
use crate::runtime::{Worker, WorkerError};

pub use audit_shipper::{
    next_poll_delay_ms, sort_chain_order, AuditOutboxRow, AuditShipperConfig, AuditShipperWorker,
    DEFAULT_BATCH_SIZE as AUDIT_SHIPPER_DEFAULT_BATCH_SIZE,
    DEFAULT_INTERVAL_MS as AUDIT_SHIPPER_DEFAULT_INTERVAL_MS,
    DEFAULT_LEASE_MS as AUDIT_SHIPPER_DEFAULT_LEASE_MS,
    DEFAULT_PRUNE_BATCH_SIZE as AUDIT_SHIPPER_DEFAULT_PRUNE_BATCH_SIZE,
    DEFAULT_PRUNE_INTERVAL_MS as AUDIT_SHIPPER_DEFAULT_PRUNE_INTERVAL_MS,
};
pub use background_jobs::{
    default_background_job_handlers, AdjustmentExecutor, AdjustmentJobHandler, AdjustmentOutcome,
    BackgroundJobConfig, BackgroundJobHandler, BackgroundJobHandlers, BackgroundJobRow,
    BackgroundJobWorker, ObjectReader, ReconciliationHandlerConfig, ReconciliationJobHandler,
    RefundInquiryHandlerConfig, RefundInquiryInput, RefundInquiryJobHandler, RefundInquiryOutcome,
    RefundInquiryPort, RefundResolutionPort, ScenarioPoster,
};
pub use calendar::{
    business_hours_between, minus_business_days, parse_holidays, BusinessCalendar,
    LIBYAN_BUSINESS_WEEKDAYS,
};
pub use deadline::{
    reached_cashout_stages, reset_emergency_stages, DeadlineConfig, DeadlineRule, DeadlineSummary,
    DeadlineWorker, EmergencyApproval, EmergencyReverter,
};
pub use expiry_notice::{
    CredentialVerdict, CredentialVerifier, ExpiryNoticeConfig, ExpiryNoticeWorker,
};
pub use merchant_webhook::{
    AttemptTableShape, MerchantWebhookConfig, MerchantWebhookWorker, PinnedTarget,
    PinnedWebhookRequest, PinnedWebhookResult, PinnedWebhookSender,
};
pub use notification::{
    build_communication_configuration, load_communication_configuration, mask_email, mask_phone,
    DeliveryResult, DeliveryStatus, EmailConfiguration, EmailMessage, EmailSender,
    LegacyWebhookConfiguration, LegacyWebhookRequest, LegacyWebhookSender,
    NotificationAddressVault, NotificationChannelKind, NotificationLanguage, NotificationRow,
    NotificationTemplateRow, NotificationTransportPort, ProcessVault, RenderedNotification,
    RuntimeNotificationTransport, SmsConfiguration, SmsRequest, SmsSender, SmtpEmailSender,
    TransportFailure, VaultNoticeCipher,
};
pub use outbox_notification::{OutboxNotificationConfig, OutboxNotificationWorker};

/// The registration order of `productionRuntime.ts` (the storage family first: the audit shipper
/// must move an audit row before a slow notification backlog can grow the outbox).
pub const LIFECYCLE_WORKER_ORDER: [&str; 6] = [
    audit_shipper::WORKER_NAME,
    outbox_notification::WORKER_NAME,
    background_jobs::WORKER_NAME,
    expiry_notice::WORKER_NAME,
    deadline::WORKER_NAME,
    merchant_webhook::WORKER_NAME,
];

/// Every worker name this family can register.
#[must_use]
pub fn lifecycle_worker_names() -> &'static [&'static str; 6] {
    &LIFECYCLE_WORKER_ORDER
}

/// Missing configuration for a worker that the binary expects to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifecycleWorkerError {
    pub worker: &'static str,
    pub reason: String,
}

impl std::fmt::Display for LifecycleWorkerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.worker, self.reason)
    }
}

impl std::error::Error for LifecycleWorkerError {}

/// The six sub-configurations. `None` disables that worker (`WORKER_*_ENABLED=false`).
#[derive(Clone, Default)]
pub struct LifecycleWorkersConfig {
    /// Registered only on a deployment with the dedicated audit database.
    pub audit_shipper: Option<AuditShipperConfig>,
    pub outbox_notification: Option<OutboxNotificationConfig>,
    pub background_jobs: Option<BackgroundJobConfig>,
    pub expiry_notice: Option<ExpiryNoticeConfig>,
    pub deadline: Option<DeadlineConfig>,
    pub merchant_webhook: Option<MerchantWebhookConfig>,
}

/// The collaborators of the family, injected once.
pub struct LifecyclePorts {
    /// Renders and delivers one notification (production: [`RuntimeNotificationTransport`]).
    pub notification_transport: Arc<dyn NotificationTransportPort>,
    /// The pinned, SSRF-guarded POST of the merchant webhooks.
    pub merchant_webhook_sender: Arc<dyn PinnedWebhookSender>,
    /// Seals an on-demand notice address (the automations prefer the merchant contact row).
    pub notice_cipher: Option<Arc<dyn NoticeAddressCipher>>,
    /// Opens a sealed notification address and a sealed one-time code.
    pub address_vault: Option<Arc<dyn NotificationAddressVault>>,
    /// Re-verifies a credential set against the gateway (AUTO-26).
    pub credential_verifier: Option<Arc<dyn CredentialVerifier>>,
    /// Reverts an emergency change of a subject type (decision D7). Empty today.
    pub emergency_reverters: BTreeMap<String, Arc<dyn EmergencyReverter>>,
    /// Handlers of the durable job queue.
    pub background_jobs: BackgroundJobHandlers,
}

impl Default for LifecyclePorts {
    fn default() -> Self {
        Self {
            notification_transport: Arc::new(UnavailableTransport),
            merchant_webhook_sender: Arc::new(UnavailableWebhookSender),
            notice_cipher: None,
            address_vault: None,
            credential_verifier: None,
            emergency_reverters: BTreeMap::new(),
            background_jobs: BackgroundJobHandlers::default(),
        }
    }
}

/// Builds the enabled workers in the `productionRuntime` order.
#[must_use]
pub fn create_lifecycle_workers(
    config: LifecycleWorkersConfig,
    ports: LifecyclePorts,
) -> Vec<Arc<dyn Worker>> {
    let mut workers: Vec<Arc<dyn Worker>> = Vec::with_capacity(LIFECYCLE_WORKER_ORDER.len());
    if let Some(shipper) = config.audit_shipper {
        workers.push(Arc::new(AuditShipperWorker::new(shipper)));
    }
    if let Some(outbox) = config.outbox_notification {
        workers.push(Arc::new(
            OutboxNotificationWorker::new(outbox, ports.notification_transport.clone())
                .with_vault(ports.address_vault.clone()),
        ));
    }
    if let Some(jobs) = config.background_jobs {
        workers.push(Arc::new(BackgroundJobWorker::new(
            jobs,
            ports.background_jobs.clone(),
        )));
    }
    if let Some(expiry) = config.expiry_notice {
        workers.push(Arc::new(
            ExpiryNoticeWorker::new(
                expiry,
                ports.notice_cipher.clone(),
                ports.credential_verifier.clone(),
            )
            .with_vault(ports.address_vault.clone()),
        ));
    }
    if let Some(deadline) = config.deadline {
        workers.push(Arc::new(DeadlineWorker::new(
            deadline,
            ports.notice_cipher.clone(),
            ports.emergency_reverters.clone(),
        )));
    }
    if let Some(webhook) = config.merchant_webhook {
        workers.push(Arc::new(MerchantWebhookWorker::new(
            webhook,
            ports.merchant_webhook_sender.clone(),
            ports.address_vault.clone(),
            ports.notice_cipher.clone(),
        )));
    }
    workers
}

/// A transport that refuses every delivery: the binary must inject a real one.
struct UnavailableTransport;

#[async_trait]
impl NotificationTransportPort for UnavailableTransport {
    async fn deliver(
        &self,
        _notification: &NotificationRow,
        _rendered: &RenderedNotification,
    ) -> DeliveryResult {
        DeliveryResult::permanent("NOTIFICATION_TRANSPORT_UNAVAILABLE")
    }
}

/// A webhook sender that refuses every request: the binary must inject the egress executor.
struct UnavailableWebhookSender;

#[async_trait]
impl PinnedWebhookSender for UnavailableWebhookSender {
    async fn post(&self, _request: &PinnedWebhookRequest) -> Result<PinnedWebhookResult, String> {
        Err("WEBHOOK_TRANSPORT_UNAVAILABLE".to_owned())
    }
}

// -------------------------------------------------------------------------------------------------
// Shared transaction helpers (the `deadlines/common.ts` surface)
// -------------------------------------------------------------------------------------------------

/// Claims a stage; `true` exactly once per `(subject, stage)` across nodes and restarts.
///
/// `subject_type` is `VarChar(32)` in `deadline_stages`, so the value is a plain string
/// (`OPERATOR_CASE`, `AML_CASE`, `JOIN_REQUEST`, `DISPUTE`, `CASHOUT`, `EMERGENCY_APPROVAL`,
/// `ACCESS_TOKEN`, `CREDENTIAL_SET`, `REPORT`, `WEBHOOK_ENDPOINT`).
pub async fn claim_stage(
    conn: &mut PgConnection,
    subject_type: &str,
    subject_id: &str,
    stage: &str,
    detail: Option<&Value>,
) -> Result<bool, WorkerError> {
    let affected = sqlx::query(
        "INSERT INTO deadline_stages (subject_type, subject_id, stage, detail_json)
         VALUES ($1, $2, $3, $4::jsonb)
         ON CONFLICT (subject_type, subject_id, stage) DO NOTHING",
    )
    .bind(subject_type)
    .bind(subject_id)
    .bind(stage)
    .bind(
        detail
            .cloned()
            .unwrap_or(Value::Object(serde_json::Map::new())),
    )
    .execute(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("deadline stage: {error}")))?
    .rows_affected();
    Ok(affected == 1)
}

/// A tick-scoped cache of [`staff_by_role`] answers, keyed by the role list and the excluded ids.
///
/// The deadline and expiry rules look up the same staff roles (and, for ratifier notices, the same
/// excluded maker) for every subject of a tick; the first lookup queries and the rest reuse the
/// answer until the tick clears the cache.
#[derive(Default)]
pub struct TickStaffCache {
    entries: std::sync::Mutex<std::collections::HashMap<String, Vec<Uuid>>>,
}

impl TickStaffCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The staff of `roles` (20 per role, oldest first) minus `exclude`, querying only on the
    /// first call for that pair.
    pub async fn get(
        &self,
        conn: &mut PgConnection,
        roles: &[&str],
        exclude: &[Uuid],
    ) -> Result<Vec<Uuid>, WorkerError> {
        let key = format!(
            "{}|{}",
            roles.join(","),
            exclude
                .iter()
                .map(Uuid::to_string)
                .collect::<Vec<_>>()
                .join(",")
        );
        if let Some(found) = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&key)
            .cloned()
        {
            return Ok(found);
        }
        let staff = staff_by_role(conn, roles, exclude, 20).await?;
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(key, staff.clone());
        Ok(staff)
    }

    /// Drops every entry; call at the start of a tick.
    pub fn clear(&self) {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}

/// Claims several stages of one subject in one statement (`silent` higher stages of a token or
/// credential). The caller still holds its own transaction, so the exactly-once guarantee is
/// unchanged; the conflict clause makes a repeated claim a no-op.
pub async fn claim_stages(
    conn: &mut PgConnection,
    subject_type: &str,
    subject_id: &str,
    stages: &[String],
    detail: Option<&Value>,
) -> Result<u64, WorkerError> {
    if stages.is_empty() {
        return Ok(0);
    }
    let affected = sqlx::query(
        "INSERT INTO deadline_stages (subject_type, subject_id, stage, detail_json)
         SELECT $1, $2, stage, $4::jsonb FROM unnest($3::text[]) AS stage
         ON CONFLICT (subject_type, subject_id, stage) DO NOTHING",
    )
    .bind(subject_type)
    .bind(subject_id)
    .bind(stages)
    .bind(
        detail
            .cloned()
            .unwrap_or(Value::Object(serde_json::Map::new())),
    )
    .execute(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("deadline stages: {error}")))?
    .rows_affected();
    Ok(affected)
}

/// `staffByRole`: active staff of the roles, at most `limit` PER ROLE (oldest first), never the
/// excluded users.
pub async fn staff_by_role(
    conn: &mut PgConnection,
    roles: &[&str],
    exclude: &[Uuid],
    limit: i64,
) -> Result<Vec<Uuid>, WorkerError> {
    let roles: Vec<String> = roles.iter().map(|role| (*role).to_owned()).collect();
    let exclude: Vec<String> = exclude.iter().map(Uuid::to_string).collect();
    let rows = sqlx::query(
        "SELECT id FROM (
           SELECT id, created_at,
                  ROW_NUMBER() OVER (PARTITION BY role ORDER BY created_at ASC, id ASC) AS position
             FROM users
            WHERE status = 'ACTIVE' AND role::text = ANY($1::text[])
              AND NOT (id::text = ANY($2::text[]))
         ) ranked
         WHERE position <= $3 ORDER BY created_at ASC, id ASC",
    )
    .bind(&roles)
    .bind(&exclude)
    .bind(limit.max(1))
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("staff queue: {error}")))?;
    let mut staff = Vec::with_capacity(rows.len());
    for row in rows {
        let id: Uuid = sqlx::Row::try_get(&row, "id")
            .map_err(|error| WorkerError::Failed(format!("staff queue: {error}")))?;
        staff.push(id);
    }
    Ok(staff)
}

/// `notifyStaff`: one notice per recipient, keyed `<eventKey>:<userId>`.
pub async fn notify_staff(
    conn: &mut PgConnection,
    definition: &NoticeDefinition,
    event_key: &str,
    payload: &Value,
    recipients: &[Uuid],
    cipher: Option<&dyn NoticeAddressCipher>,
) -> Result<u32, WorkerError> {
    if recipients.is_empty() {
        return Ok(0);
    }
    // One statement for the templates, one for every recipient's contact (with the merchant
    // fallback joined) and one for every channel row, instead of a full `queue_notice` per
    // recipient (templates + user + merchant + insert each).
    ensure_notice_templates_cached(conn, definition).await?;
    let contacts = sqlx::query(
        "SELECT u.id AS user_id, u.email, u.merchant_id, m.contact_email
           FROM users u
           LEFT JOIN merchants m ON m.id = u.merchant_id
          WHERE u.id = ANY($1::uuid[])
          ORDER BY u.created_at ASC, u.id ASC",
    )
    .bind(recipients)
    .fetch_all(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("staff notice: {error}")))?;
    let mut rows: Vec<Value> = Vec::with_capacity(contacts.len() * 2);
    for contact in &contacts {
        use sqlx::Row;
        let user_id: Uuid = contact
            .try_get("user_id")
            .map_err(|error| WorkerError::Failed(format!("staff notice: {error}")))?;
        let email: Option<String> = contact
            .try_get("email")
            .map_err(|error| WorkerError::Failed(format!("staff notice: {error}")))?;
        let merchant_id: Option<Uuid> = contact
            .try_get("merchant_id")
            .map_err(|error| WorkerError::Failed(format!("staff notice: {error}")))?;
        let merchant_email: Option<String> = contact
            .try_get("contact_email")
            .map_err(|error| WorkerError::Failed(format!("staff notice: {error}")))?;
        let email = email
            .filter(|value| has_real_address(Some(value)))
            .or_else(|| merchant_email.filter(|value| has_real_address(Some(value))));
        for channel in [
            pg_types::generated::enums::NotificationChannel::InApp,
            pg_types::generated::enums::NotificationChannel::Email,
        ] {
            let address = match channel {
                pg_types::generated::enums::NotificationChannel::Email => email.as_deref(),
                _ => None,
            };
            if channel == pg_types::generated::enums::NotificationChannel::Email
                && address.is_none()
            {
                continue;
            }
            let ciphertext = match (address, cipher) {
                (Some(address), Some(cipher)) => cipher.seal(address, NOTICE_ADDRESS_AAD)?,
                (Some(_), None) => {
                    tracing::warn!(
                        notice = definition.code,
                        "notice address cipher is not configured; skipping e-mail"
                    );
                    continue;
                }
                (None, _) => String::new(),
            };
            let masked = match channel {
                pg_types::generated::enums::NotificationChannel::InApp => "in-app".to_owned(),
                _ => mask_notice_address(address),
            };
            let event_id: String = format!("notice:{event_key}:{user_id}:{}", channel.as_str())
                .chars()
                .take(MAX_EVENT_ID_LENGTH)
                .collect();
            rows.push(serde_json::json!({
                "id": Uuid::now_v7().to_string(),
                "event_id": event_id,
                "recipient_user_id": user_id.to_string(),
                "recipient_merchant_id": merchant_id.map(|id| id.to_string()),
                "address_masked": masked,
                "address_ciphertext": ciphertext,
                "template_code": definition.code,
                "channel": channel.as_str(),
                "lang": pg_types::generated::enums::NotificationLang::En.as_str(),
                "payload": payload,
            }));
        }
    }
    if rows.is_empty() {
        return Ok(0);
    }
    let created = sqlx::query(
        "INSERT INTO notifications (
            id, created_at, updated_at, event_id, recipient_user_id, recipient_merchant_id,
            address_masked, address_ciphertext, template_code, channel, lang, payload_json,
            status, attempts
         )
         SELECT r.id, now(), now(), r.event_id, r.recipient_user_id, r.recipient_merchant_id,
                r.address_masked, r.address_ciphertext, r.template_code,
                r.channel::\"NotificationChannel\", r.lang::\"NotificationLang\", r.payload,
                'QUEUED', 0
           FROM jsonb_to_recordset($1::jsonb) AS r(
                id uuid, event_id text, recipient_user_id uuid, recipient_merchant_id uuid,
                address_masked text, address_ciphertext text, template_code text, channel text,
                lang text, payload jsonb)
         ON CONFLICT (event_id) DO NOTHING",
    )
    .bind(Value::Array(rows))
    .execute(&mut *conn)
    .await
    .map_err(|error| WorkerError::Failed(format!("staff notice: {error}")))?
    .rows_affected();
    Ok(u32::try_from(created).unwrap_or(0))
}

/// A merchant notice (the dispute and expiry rules). The merchant's active admin is the recipient.
pub async fn notify_merchant(
    conn: &mut PgConnection,
    definition: &NoticeDefinition,
    event_key: &str,
    payload: &Value,
    merchant_id: Uuid,
    cipher: Option<&dyn NoticeAddressCipher>,
) -> Result<u32, WorkerError> {
    notify_merchant_cached(
        conn,
        definition,
        event_key,
        payload,
        merchant_id,
        cipher,
        None,
    )
    .await
}

/// [`notify_merchant`] with the tick-scoped merchant contact cache.
pub async fn notify_merchant_cached(
    conn: &mut PgConnection,
    definition: &NoticeDefinition,
    event_key: &str,
    payload: &Value,
    merchant_id: Uuid,
    cipher: Option<&dyn NoticeAddressCipher>,
    merchant_cache: Option<&crate::notices::MerchantContactCache>,
) -> Result<u32, WorkerError> {
    queue_notice(
        conn,
        &QueueNoticeInput {
            definition,
            event_key,
            payload: payload.clone(),
            user_id: None,
            merchant_id: Some(merchant_id),
            channels: None,
            lang: pg_types::generated::enums::NotificationLang::En,
            cipher,
            merchant_cache,
        },
    )
    .await
}

/// `minutesUntil`: a positive whole number of minutes.
#[must_use]
pub fn minutes_until(due: NaiveDateTime, now: NaiveDateTime) -> i64 {
    let delta = due.signed_duration_since(now).num_milliseconds() as f64 / 60_000.0;
    let rounded = delta.round();
    if rounded < 1.0 {
        1
    } else {
        rounded as i64
    }
}

/// `priorityBump`: P3 → P2 → P1.
#[must_use]
pub fn priority_bump(priority: &str) -> &'static str {
    match priority {
        "P3" => "P2",
        "P2" | "P1" => "P1",
        _ => "P1",
    }
}

/// `sanitizeWorkerError`: one bounded line, never a secret.
#[must_use]
pub fn sanitize_worker_error(message: &str) -> String {
    let line = message.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return "unknown error".to_owned();
    }
    let chars: Vec<char> = line.chars().collect();
    if chars.len() > 500 {
        let truncated: String = chars.into_iter().take(497).collect();
        format!("{truncated}...")
    } else {
        line
    }
}

/// Parses a comma list of positive integers (`TOKEN_EXPIRY_NOTICE_DAYS`, `DISPUTE_REMINDER_HOURS`).
///
/// A malformed entry is skipped; when nothing parses the default list is returned, exactly like the
/// `parseHourList` helper of `productionRuntime.ts`.
#[must_use]
pub fn parse_number_list(raw: &str, default: &[i64]) -> Vec<i64> {
    let mut values: Vec<i64> = raw
        .split(',')
        .filter_map(|entry| entry.trim().parse::<i64>().ok())
        .filter(|value| *value > 0)
        .collect();
    if values.is_empty() {
        values = default.to_vec();
    }
    values
}

// -------------------------------------------------------------------------------------------------
// Notice definitions of the lifecycle rules
// -------------------------------------------------------------------------------------------------

/// `SLA_REMINDER_NOTICE` (`deadlines/common.ts:104`).
#[must_use]
pub fn sla_reminder_notice() -> NoticeDefinition {
    bilingual_notice(
        "DEADLINE_REMINDER",
        ConfidentialityClass::Internal,
        (
            "Deadline approaching: {{kind}} {{ref}}",
            "{{kind}} {{ref}} reaches its deadline in about {{minutes}} minutes. Please handle it before then.",
        ),
        (
            "اقتراب الموعد النهائي: {{kind}} {{ref}}",
            "يصل {{kind}} {{ref}} إلى موعده النهائي خلال نحو {{minutes}} دقيقة. يرجى معالجته قبل ذلك.",
        ),
    )
}

/// `SLA_BREACH_NOTICE`.
#[must_use]
pub fn sla_breach_notice() -> NoticeDefinition {
    bilingual_notice(
        "DEADLINE_BREACH",
        ConfidentialityClass::Internal,
        (
            "Deadline passed: {{kind}} {{ref}}",
            "{{kind}} {{ref}} passed its deadline and has been escalated. {{action}}",
        ),
        (
            "تجاوز الموعد النهائي: {{kind}} {{ref}}",
            "تجاوز {{kind}} {{ref}} موعده النهائي وتم تصعيده. {{action}}",
        ),
    )
}

/// `DISPUTE_EVIDENCE_DUE_NOTICE`.
#[must_use]
pub fn dispute_evidence_due_notice() -> NoticeDefinition {
    bilingual_notice(
        "DISPUTE_EVIDENCE_DUE",
        ConfidentialityClass::Merchant,
        (
            "Evidence due for dispute {{reference}}",
            "The evidence for dispute {{reference}} is due in about {{hours}} hours. If it is not submitted in time the dispute is closed in the cardholder's favour.",
        ),
        (
            "موعد تقديم الأدلة للنزاع {{reference}}",
            "يحين موعد تقديم أدلة النزاع {{reference}} خلال نحو {{hours}} ساعة. إذا لم تُقدَّم في الوقت المحدد يُغلق النزاع لصالح حامل البطاقة.",
        ),
    )
}

/// `DISPUTE_EXPIRED_NOTICE`.
#[must_use]
pub fn dispute_expired_notice() -> NoticeDefinition {
    bilingual_notice(
        "DISPUTE_EXPIRED",
        ConfidentialityClass::Merchant,
        (
            "Dispute {{reference}} closed without evidence",
            "The evidence deadline for dispute {{reference}} passed without evidence, so the dispute was closed in the cardholder's favour. If the provider later rules in your favour the amount is released to you.",
        ),
        (
            "أُغلق النزاع {{reference}} دون أدلة",
            "انتهى موعد تقديم أدلة النزاع {{reference}} دون تقديم أدلة، فأُغلق النزاع لصالح حامل البطاقة. إذا حكم المزوّد لاحقا لصالحك فسيُفرج عن المبلغ لك.",
        ),
    )
}

/// `SUSPENSION_ENDED_NOTICE` (`emergencyDeadlines.ts:32`).
#[must_use]
pub fn suspension_ended_notice() -> NoticeDefinition {
    bilingual_notice(
        "MERCHANT_SUSPENSION_ENDED",
        ConfidentialityClass::Merchant,
        (
            "Your account suspension has ended",
            "The suspension of your account has ended and your account is active again.",
        ),
        (
            "انتهى تعليق حسابك",
            "انتهى تعليق حسابك وأصبح حسابك نشطا من جديد.",
        ),
    )
}

/// `API_TOKEN_EXPIRING_NOTICE`.
#[must_use]
pub fn api_token_expiring_notice() -> NoticeDefinition {
    bilingual_notice(
        "API_TOKEN_EXPIRING",
        ConfidentialityClass::Merchant,
        (
            "Your API token expires in {{days}} day(s)",
            "The API token \"{{name}}\" (ending {{lastFour}}) expires in about {{days}} day(s). Create a new token and switch your integration to it before then, or your requests will be refused.",
        ),
        (
            "ينتهي رمز واجهة البرمجة خلال {{days}} يوم",
            "ينتهي رمز واجهة البرمجة \"{{name}}\" (المنتهي بـ {{lastFour}}) خلال نحو {{days}} يوم. أنشئ رمزا جديدا وحوّل تكاملك إليه قبل ذلك، وإلا سترفض طلباتك.",
        ),
    )
}

/// `CREDENTIAL_EXPIRING_NOTICE`.
#[must_use]
pub fn credential_expiring_notice() -> NoticeDefinition {
    bilingual_notice(
        "CREDENTIAL_SET_EXPIRING",
        ConfidentialityClass::Internal,
        (
            "Gateway credentials expire in {{days}} day(s): {{gateway}}",
            "The {{env}} credential set of gateway {{gateway}} expires in about {{days}} day(s). Replace it before then, or the rail stops accepting payments.",
        ),
        (
            "تنتهي صلاحية بيانات اعتماد البوابة خلال {{days}} يوم: {{gateway}}",
            "تنتهي صلاحية بيانات اعتماد البيئة {{env}} للبوابة {{gateway}} خلال نحو {{days}} يوم. استبدلها قبل ذلك وإلا ستتوقف السكة عن قبول المدفوعات.",
        ),
    )
}

/// `CREDENTIAL_EXPIRED_NOTICE`.
#[must_use]
pub fn credential_expired_notice() -> NoticeDefinition {
    bilingual_notice(
        "CREDENTIAL_SET_EXPIRED",
        ConfidentialityClass::Internal,
        (
            "Gateway credentials expired: {{gateway}}",
            "The {{env}} credential set of gateway {{gateway}} has expired and was taken out of use. Routes that depend on it are no longer offered to payers until a verified credential set exists.",
        ),
        (
            "انتهت صلاحية بيانات اعتماد البوابة: {{gateway}}",
            "انتهت صلاحية بيانات اعتماد البيئة {{env}} للبوابة {{gateway}} وتم إيقاف استخدامها. لن تُعرض المسارات المعتمدة عليها للدافعين إلى أن توجد بيانات اعتماد موثقة.",
        ),
    )
}

/// `CREDENTIAL_FAILING_NOTICE`.
#[must_use]
pub fn credential_failing_notice() -> NoticeDefinition {
    bilingual_notice(
        "CREDENTIAL_SET_FAILING",
        ConfidentialityClass::Internal,
        (
            "Gateway credentials failed verification: {{gateway}}",
            "The scheduled re-verification of the {{env}} credential set of gateway {{gateway}} failed and the set was taken out of use. Check the credentials with the provider and verify them again.",
        ),
        (
            "فشل التحقق من بيانات اعتماد البوابة: {{gateway}}",
            "فشل التحقق الدوري من بيانات اعتماد البيئة {{env}} للبوابة {{gateway}} وتم إيقاف استخدامها. راجع البيانات مع المزوّد ثم أعد التحقق منها.",
        ),
    )
}

/// `MERCHANT_WEBHOOK_DISABLED_NOTICE`.
#[must_use]
pub fn merchant_webhook_disabled_notice() -> NoticeDefinition {
    bilingual_notice(
        "MERCHANT_WEBHOOK_DISABLED",
        ConfidentialityClass::Merchant,
        (
            "Your webhook endpoint was disabled",
            "We could not deliver webhooks to {{host}} for {{days}} days, so the endpoint was disabled. Fix the endpoint, enable it again in the portal and redeliver the events you missed.",
        ),
        (
            "تم تعطيل نقطة استقبال الإشعارات",
            "تعذر علينا تسليم الإشعارات إلى {{host}} لمدة {{days}} أيام، لذلك تم تعطيل نقطة الاستقبال. أصلح النقطة ثم فعّلها من جديد في البوابة وأعد إرسال الأحداث الفائتة.",
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registration_order_is_the_production_order() {
        assert_eq!(
            LIFECYCLE_WORKER_ORDER,
            [
                "AuditShipperWorker",
                "OutboxNotificationWorker",
                "BackgroundJobWorker",
                "ExpiryNoticeWorker",
                "DeadlineWorker",
                "MerchantWebhookWorker"
            ]
        );
        assert_eq!(lifecycle_worker_names().len(), 6);
    }

    #[test]
    fn disabled_sub_configurations_register_no_worker() {
        let workers =
            create_lifecycle_workers(LifecycleWorkersConfig::default(), LifecyclePorts::default());
        assert!(workers.is_empty());
    }

    #[tokio::test]
    async fn the_audit_shipper_is_registered_only_with_its_configuration() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgresql://postgres@127.0.0.1:1/unreachable")
            .expect("lazy pool");
        let workers = create_lifecycle_workers(
            LifecycleWorkersConfig {
                audit_shipper: Some(AuditShipperConfig::new(pool.clone(), pool)),
                ..LifecycleWorkersConfig::default()
            },
            LifecyclePorts::default(),
        );
        assert_eq!(workers.len(), 1);
        assert_eq!(workers[0].name(), "AuditShipperWorker");
        assert!(workers[0].singleton());
        assert_eq!(workers[0].interval(), std::time::Duration::from_millis(500));
    }

    #[test]
    fn number_lists_tolerate_bad_entries() {
        assert_eq!(parse_number_list("30,7,1", &[9]), vec![30, 7, 1]);
        assert_eq!(parse_number_list("30, x,0,-1,7", &[9]), vec![30, 7]);
        assert_eq!(parse_number_list("", &[30, 7, 1]), vec![30, 7, 1]);
        assert_eq!(parse_number_list("   ", &[1]), vec![1]);
    }

    #[test]
    fn priority_bumps_cap_at_p1() {
        assert_eq!(priority_bump("P3"), "P2");
        assert_eq!(priority_bump("P2"), "P1");
        assert_eq!(priority_bump("P1"), "P1");
        assert_eq!(priority_bump("unknown"), "P1");
    }

    #[test]
    fn minutes_are_never_below_one() {
        let now = crate::db::now_utc();
        assert_eq!(minutes_until(now, now), 1);
        assert_eq!(minutes_until(now + chrono::Duration::minutes(50), now), 50);
    }

    #[test]
    fn worker_errors_are_one_bounded_line() {
        assert_eq!(sanitize_worker_error("  a\n b\t c  "), "a b c");
        assert_eq!(sanitize_worker_error(""), "unknown error");
        assert!(sanitize_worker_error(&"x".repeat(900)).ends_with("..."));
        assert_eq!(sanitize_worker_error(&"x".repeat(900)).chars().count(), 500);
    }

    /// DB-gated: the stage guard must claim a `(subject, stage)` exactly once.
    #[tokio::test]
    async fn claim_stage_is_exactly_once_on_a_live_database() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            return;
        };
        let pool = match sqlx::PgPool::connect(&url).await {
            Ok(pool) => pool,
            Err(_) => return,
        };
        let subject = format!("lifecycle-test-{}", Uuid::now_v7());
        let mut first = pool.acquire().await.expect("connection");
        assert!(
            claim_stage(&mut first, "OPERATOR_CASE", &subject, "REMINDER", None)
                .await
                .expect("first claim")
        );
        let mut second = pool.acquire().await.expect("connection");
        assert!(
            !claim_stage(&mut second, "OPERATOR_CASE", &subject, "REMINDER", None)
                .await
                .expect("second claim")
        );
        assert!(
            claim_stage(&mut second, "OPERATOR_CASE", &subject, "BREACH", None)
                .await
                .expect("other stage")
        );
        sqlx::query("DELETE FROM deadline_stages WHERE subject_type = $1 AND subject_id = $2")
            .bind("OPERATOR_CASE")
            .bind(&subject)
            .execute(&pool)
            .await
            .expect("cleanup");
    }

    #[test]
    fn every_lifecycle_notice_is_bilingual() {
        for notice in [
            sla_reminder_notice(),
            sla_breach_notice(),
            dispute_evidence_due_notice(),
            dispute_expired_notice(),
            suspension_ended_notice(),
            api_token_expiring_notice(),
            credential_expiring_notice(),
            credential_expired_notice(),
            credential_failing_notice(),
            merchant_webhook_disabled_notice(),
        ] {
            assert_eq!(notice.templates.len(), 4, "{}", notice.code);
            assert!(notice.templates.iter().any(|template| template.channel
                == pg_types::generated::enums::NotificationChannel::Email));
        }
    }
}
