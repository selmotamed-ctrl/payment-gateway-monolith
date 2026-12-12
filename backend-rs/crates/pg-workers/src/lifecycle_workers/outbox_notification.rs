//! Notification outbox delivery (`core-back/engine/workers/OutboxNotificationWorker.ts`).
//!
//! One tick claims up to `batch_size` due `QUEUED` notifications with `FOR UPDATE SKIP LOCKED` and
//! pushes `next_attempt_at` forward by the claim lease in the same transaction. Delivery runs
//! outside that transaction, and every outcome rewrites `next_attempt_at` / `status`:
//!
//! - `SENT` / `DELIVERED` clear the retry and record the provider id and the timestamps;
//! - a permanent configuration failure is `SUPPRESSED` (no retry can help);
//! - any other failure re-queues with `backoffDelayMs(attempts)` (base 60 s, cap 1 h) until
//!   `max_attempts` (8), then `FAILED`.
//!
//! Before an `EMAIL` row is delivered, the optional SMS copy is fanned out: the policy must allow
//! the template, the SMS template must exist, the recipient must have a phone, and the event id
//! mirrors the e-mail's (`…:EMAIL` → `…:SMS`), so `skipDuplicates` makes the fan-out idempotent.
//!
//! Secrets: the payload of an `INTERNAL` template is never logged, a `codeCiphertext` /
//! `tokenCiphertext` is opened only for delivery, and a delivery error is redacted before it is
//! written to `last_error`.

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use sqlx::{PgPool, Row};
use tracing::{error, warn};
use uuid::Uuid;

use crate::db::now_utc;
use crate::lifecycle_workers::notification::{
    load_communication_configuration, mask_phone, redact_delivery_error, render_notification,
    resolve_notification_template, seal_address, DeliveryResult, DeliveryStatus,
    NotificationAddressVault, NotificationChannelKind, NotificationRow, NotificationTransportPort,
};
use crate::runtime::{Worker, WorkerContext, WorkerError, WorkerOutcome};

/// The TS class name (health key).
pub const WORKER_NAME: &str = "OutboxNotificationWorker";

/// The subscriber table carrying a phone (the SMS fan-out reads it).
const USER_PHONE_SQL: &str = "SELECT phone FROM users WHERE id = $1";

/// The queue configuration. TS has no environment keys for this worker: `workerOptions` supplies the
/// runtime defaults (5 s interval, 50 per batch) and the class adds the retry constants.
#[derive(Debug, Clone)]
pub struct OutboxNotificationConfig {
    pub pool: PgPool,
    pub interval_ms: i64,
    pub batch_size: i64,
    pub claim_lease_seconds: i64,
    pub base_backoff_ms: i64,
    pub max_backoff_ms: i64,
    pub max_attempts: i32,
}

impl OutboxNotificationConfig {
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            interval_ms: 5_000,
            batch_size: 50,
            claim_lease_seconds: 120,
            base_backoff_ms: 60_000,
            max_backoff_ms: 3_600_000,
            max_attempts: 8,
        }
    }
}

/// `backoffDelayMs` (`workerRuntime.ts:266`).
#[must_use]
pub fn backoff_delay_ms(attempt: i32, base_ms: i64, max_ms: i64) -> i64 {
    let exponent = u32::try_from(attempt.max(1) - 1).unwrap_or(0).min(20);
    let factor = 2_i64.pow(exponent);
    base_ms.saturating_mul(factor).min(max_ms)
}

/// The notification outbox worker.
pub struct OutboxNotificationWorker {
    config: OutboxNotificationConfig,
    transport: Arc<dyn NotificationTransportPort>,
    vault: Option<Arc<dyn NotificationAddressVault>>,
}

impl OutboxNotificationWorker {
    #[must_use]
    pub fn new(
        config: OutboxNotificationConfig,
        transport: Arc<dyn NotificationTransportPort>,
    ) -> Self {
        Self {
            config,
            transport,
            vault: None,
        }
    }

    #[must_use]
    pub fn with_vault(mut self, vault: Option<Arc<dyn NotificationAddressVault>>) -> Self {
        self.vault = vault;
        self
    }

    /// One claim + delivery pass. Exposed for tests and the `run_once` CLI.
    pub async fn run_once(&self) -> Result<u64, WorkerError> {
        let claimed = self.claim().await?;
        let count = claimed.len() as u64;
        for notification in claimed {
            self.deliver(notification).await;
        }
        Ok(count)
    }

    async fn claim(&self) -> Result<Vec<NotificationRow>, WorkerError> {
        let now = now_utc();
        let lease_until = now + chrono::Duration::seconds(self.config.claim_lease_seconds.max(1));
        let mut tx = self
            .config
            .pool
            .begin()
            .await
            .map_err(|error| WorkerError::Failed(format!("notification claim: {error}")))?;
        let rows = sqlx::query(
            "WITH claimed AS (
               SELECT id FROM notifications
                WHERE status = 'QUEUED'
                  AND (next_attempt_at IS NULL OR next_attempt_at <= $1)
                ORDER BY next_attempt_at ASC
                LIMIT $2
                FOR UPDATE SKIP LOCKED
             )
             UPDATE notifications n
                SET next_attempt_at = $3, updated_at = now()
               FROM claimed
              WHERE n.id = claimed.id
              RETURNING n.id, n.event_id, n.recipient_user_id, n.recipient_merchant_id,
                        n.address_masked, n.address_ciphertext, n.template_code,
                        n.channel::text AS channel, n.lang::text AS lang, n.payload_json,
                        n.attempts",
        )
        .bind(now)
        .bind(self.config.batch_size.max(1))
        .bind(lease_until)
        .fetch_all(&mut *tx)
        .await
        .map_err(|error| WorkerError::Failed(format!("notification claim: {error}")))?;
        tx.commit()
            .await
            .map_err(|error| WorkerError::Failed(format!("notification claim: {error}")))?;
        let mut notifications = Vec::with_capacity(rows.len());
        for row in rows {
            let channel: String = row
                .try_get("channel")
                .map_err(|error| WorkerError::Failed(format!("notification claim: {error}")))?;
            let lang: String = row
                .try_get("lang")
                .map_err(|error| WorkerError::Failed(format!("notification claim: {error}")))?;
            notifications.push(NotificationRow {
                id: row.try_get("id").map_err(claim_error)?,
                event_id: row.try_get("event_id").map_err(claim_error)?,
                recipient_user_id: row.try_get("recipient_user_id").map_err(claim_error)?,
                recipient_merchant_id: row.try_get("recipient_merchant_id").map_err(claim_error)?,
                address_masked: row.try_get("address_masked").map_err(claim_error)?,
                address_ciphertext: row.try_get("address_ciphertext").map_err(claim_error)?,
                template_code: row.try_get("template_code").map_err(claim_error)?,
                channel: NotificationChannelKind::parse(&channel)
                    .unwrap_or(NotificationChannelKind::InApp),
                lang: crate::lifecycle_workers::notification::NotificationLanguage::parse(&lang)
                    .unwrap_or(crate::lifecycle_workers::notification::NotificationLanguage::En),
                payload_json: row.try_get("payload_json").map_err(claim_error)?,
                attempts: row.try_get("attempts").map_err(claim_error)?,
            });
        }
        Ok(notifications)
    }

    async fn deliver(&self, notification: NotificationRow) {
        if notification.channel == NotificationChannelKind::Email {
            self.fan_out_sms(&notification).await;
        }
        let now = now_utc();
        let template = match resolve_notification_template(
            &self.config.pool,
            &notification.template_code,
            notification.channel,
            notification.lang,
        )
        .await
        {
            Ok(Some(template)) => template,
            Ok(None) => {
                self.fail(
                    &notification,
                    now,
                    &format!("Template not found: {}", notification.template_code),
                    notification.attempts,
                )
                .await;
                return;
            }
            Err(error) => {
                self.fail(
                    &notification,
                    now,
                    &error.to_string(),
                    notification.attempts,
                )
                .await;
                return;
            }
        };

        let payload = match self.delivery_payload(&notification).await {
            Ok(payload) => payload,
            Err(reason) => {
                self.fail(&notification, now, &reason, notification.attempts)
                    .await;
                return;
            }
        };
        let rendered = match render_notification(&template, &payload) {
            Ok(rendered) => rendered,
            Err(reason) => {
                self.fail(&notification, now, &reason, notification.attempts)
                    .await;
                return;
            }
        };
        let result = self.transport.deliver(&notification, &rendered).await;
        match result.status {
            DeliveryStatus::Failed if result.permanent => {
                self.suppress(&notification, &result).await;
            }
            DeliveryStatus::Failed => {
                let reason = result
                    .error
                    .clone()
                    .unwrap_or_else(|| "Sender reported failure".to_owned());
                self.fail(&notification, now, &reason, notification.attempts)
                    .await;
            }
            DeliveryStatus::Sent | DeliveryStatus::Delivered => {
                self.mark_delivered(&notification, now, &result).await;
            }
        }
    }

    /// Opens a sealed one-time code / invitation token for delivery only.
    ///
    /// The ciphertext is row-bound when `VAULT_V2_BOUND_AAD_ENABLED` is on: the writer sealed it
    /// with `VaultAadContext::new("notifications", <column>, <notification id>)`, so the reader uses
    /// the same context and a payload copied to another row cannot be opened.
    async fn delivery_payload(&self, notification: &NotificationRow) -> Result<Value, String> {
        let Value::Object(mut payload) = notification.payload_json.clone() else {
            return Ok(notification.payload_json.clone());
        };
        let row_id = notification.id.to_string();
        for (ciphertext_key, plaintext_key, column, refusal) in [
            (
                "codeCiphertext",
                "code",
                "payload_json.codeCiphertext",
                "MFA code could not be decrypted",
            ),
            (
                "tokenCiphertext",
                "token",
                "payload_json.tokenCiphertext",
                "Invitation token could not be decrypted",
            ),
        ] {
            let Some(Value::String(ciphertext)) = payload.get(ciphertext_key).cloned() else {
                continue;
            };
            let Some(vault) = &self.vault else {
                return Err(refusal.to_owned());
            };
            let Some(plaintext) = vault.open_bound("notifications", column, &row_id, &ciphertext)
            else {
                return Err(refusal.to_owned());
            };
            payload.insert(plaintext_key.to_owned(), Value::String(plaintext));
            payload.remove(ciphertext_key);
        }
        Ok(Value::Object(payload))
    }

    /// The optional SMS copy of an e-mail (`fanOutSms`).
    async fn fan_out_sms(&self, notification: &NotificationRow) {
        if notification.channel != NotificationChannelKind::Email {
            return;
        }
        let outcome: Result<(), WorkerError> = async {
            let configuration =
                load_communication_configuration(&self.config.pool, self.vault.as_deref()).await?;
            if !configuration
                .policy
                .should_send_sms(&notification.template_code, configuration.sms.configured)
            {
                return Ok(());
            }
            let template = resolve_notification_template(
                &self.config.pool,
                &notification.template_code,
                NotificationChannelKind::Sms,
                notification.lang,
            )
            .await?;
            if template.is_none() {
                return Ok(());
            }
            let mut phone: Option<String> = None;
            if let Some(user_id) = notification.recipient_user_id {
                if let Ok(Some(row)) = sqlx::query(USER_PHONE_SQL)
                    .bind(user_id)
                    .fetch_optional(&self.config.pool)
                    .await
                {
                    phone = row
                        .try_get::<Option<String>, _>("phone")
                        .ok()
                        .flatten()
                        .map(|value| value.trim().to_owned())
                        .filter(|value| !value.is_empty());
                }
            }
            if phone.is_none() {
                if let Some(merchant_id) = notification.recipient_merchant_id {
                    if let Ok(Some(row)) =
                        sqlx::query("SELECT contact_phone FROM merchants WHERE id = $1")
                            .bind(merchant_id)
                            .fetch_optional(&self.config.pool)
                            .await
                    {
                        phone = row
                            .try_get::<Option<String>, _>("contact_phone")
                            .ok()
                            .flatten()
                            .map(|value| value.trim().to_owned())
                            .filter(|value| !value.is_empty());
                    }
                }
            }
            let Some(phone) = phone else {
                return Ok(());
            };
            let Some(vault) = &self.vault else {
                warn!(
                    notification_id = %notification.id,
                    "notification vault is not configured; SMS copy skipped"
                );
                return Ok(());
            };
            let sealed = seal_address(Some(vault.as_ref()), &phone).ok_or_else(|| {
                WorkerError::Failed("notification address seal failed".to_owned())
            })?;
            let event_id = if let Some(stem) = notification.event_id.strip_suffix(":EMAIL") {
                format!("{stem}:SMS")
            } else {
                format!("{}:SMS", notification.event_id)
            };
            let event_id: String = event_id.chars().take(191).collect();
            let inserted = sqlx::query(
                "INSERT INTO notifications (
                    id, created_at, updated_at, event_id, recipient_user_id, recipient_merchant_id,
                    address_masked, address_ciphertext, template_code, channel, lang, payload_json,
                    status, attempts
                 ) VALUES ($1, now(), now(), $2, $3, $4, $5, $6, $7, 'SMS'::\"NotificationChannel\",
                           $8::\"NotificationLang\", $9::jsonb, 'QUEUED', 0)
                 ON CONFLICT (event_id) DO NOTHING",
            )
            .bind(Uuid::now_v7())
            .bind(&event_id)
            .bind(notification.recipient_user_id)
            .bind(notification.recipient_merchant_id)
            .bind(mask_phone(&phone))
            .bind(sealed)
            .bind(&notification.template_code)
            .bind(notification.lang.as_str())
            .bind(&notification.payload_json)
            .execute(&self.config.pool)
            .await
            .map_err(|error| WorkerError::Failed(format!("notification fan-out: {error}")))?
            .rows_affected();
            if inserted == 0 {
                return Ok(());
            }
            Ok(())
        }
        .await;
        if let Err(error) = outcome {
            // The e-mail delivery must proceed even when the optional SMS copy cannot be prepared.
            warn!(
                notification_id = %notification.id,
                reason = %redact_delivery_error(&error.to_string()),
                "notification SMS fan-out skipped"
            );
        }
    }

    async fn mark_delivered(
        &self,
        notification: &NotificationRow,
        now: chrono::NaiveDateTime,
        result: &DeliveryResult,
    ) {
        // `sent_at` / `delivered_at` are `timestamptz`; bind a UTC instant, not a naive timestamp.
        let now_tz = chrono::DateTime::<chrono::Utc>::from_naive_utc_and_offset(now, chrono::Utc);
        let delivered = result.status == DeliveryStatus::Delivered;
        let _ = sqlx::query(
            "UPDATE notifications
                SET status = $2::\"NotificationStatus\", provider_message_id = $3, attempts = $4,
                    next_attempt_at = NULL,
                    last_error = NULL, sent_at = $5, delivered_at = $6, updated_at = now()
              WHERE id = $1",
        )
        .bind(notification.id)
        .bind(result.status.as_str())
        .bind(result.provider_message_id.as_deref())
        .bind(notification.attempts.saturating_add(1))
        .bind(if delivered { None } else { Some(now_tz) })
        .bind(if delivered { Some(now_tz) } else { None })
        .execute(&self.config.pool)
        .await;
    }

    async fn suppress(&self, notification: &NotificationRow, result: &DeliveryResult) {
        let reason =
            redact_delivery_error(result.error.as_deref().unwrap_or("Delivery suppressed"));
        let _ = sqlx::query(
            "UPDATE notifications
                SET status = 'SUPPRESSED', attempts = $2, next_attempt_at = NULL, last_error = $3,
                    updated_at = now()
              WHERE id = $1",
        )
        .bind(notification.id)
        .bind(notification.attempts.saturating_add(1))
        .bind(&reason)
        .execute(&self.config.pool)
        .await;
        warn!(
            notification_id = %notification.id,
            reason = %reason,
            "notification suppressed"
        );
    }

    async fn fail(
        &self,
        notification: &NotificationRow,
        now: chrono::NaiveDateTime,
        reason: &str,
        previous_attempts: i32,
    ) {
        let attempts = previous_attempts.saturating_add(1);
        let last_error = redact_delivery_error(reason);
        if attempts >= self.config.max_attempts {
            let _ = sqlx::query(
                "UPDATE notifications
                    SET status = 'FAILED', attempts = $2, next_attempt_at = NULL, last_error = $3,
                        updated_at = now()
                  WHERE id = $1",
            )
            .bind(notification.id)
            .bind(attempts)
            .bind(&last_error)
            .execute(&self.config.pool)
            .await;
            error!(
                notification_id = %notification.id,
                reason = %last_error,
                "notification permanently failed"
            );
            return;
        }
        let delay = backoff_delay_ms(
            attempts,
            self.config.base_backoff_ms,
            self.config.max_backoff_ms,
        );
        let next_attempt_at = now + chrono::Duration::milliseconds(delay);
        let _ = sqlx::query(
            "UPDATE notifications
                SET status = 'QUEUED', attempts = $2, next_attempt_at = $3, last_error = $4,
                    updated_at = now()
              WHERE id = $1",
        )
        .bind(notification.id)
        .bind(attempts)
        .bind(next_attempt_at)
        .bind(&last_error)
        .execute(&self.config.pool)
        .await;
        warn!(
            notification_id = %notification.id,
            attempts,
            retry_in_ms = delay,
            reason = %last_error,
            "notification delivery failed, will retry"
        );
    }
}

fn claim_error(error: sqlx::Error) -> WorkerError {
    WorkerError::Failed(format!("notification claim: {error}"))
}

#[async_trait]
impl Worker for OutboxNotificationWorker {
    fn name(&self) -> &'static str {
        WORKER_NAME
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(u64::try_from(self.config.interval_ms.max(1)).unwrap_or(5_000))
    }

    async fn tick(&self, ctx: &WorkerContext) -> Result<WorkerOutcome, WorkerError> {
        if ctx.shutting_down() {
            return Ok(WorkerOutcome::Skipped);
        }
        let processed = self.run_once().await?;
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
    fn the_retry_schedule_doubles_and_caps() {
        assert_eq!(backoff_delay_ms(1, 60_000, 3_600_000), 60_000);
        assert_eq!(backoff_delay_ms(2, 60_000, 3_600_000), 120_000);
        assert_eq!(backoff_delay_ms(3, 60_000, 3_600_000), 240_000);
        assert_eq!(backoff_delay_ms(7, 60_000, 3_600_000), 3_600_000);
        assert_eq!(backoff_delay_ms(30, 60_000, 3_600_000), 3_600_000);
        // Attempt zero behaves like the first attempt.
        assert_eq!(backoff_delay_ms(0, 60_000, 3_600_000), 60_000);
    }

    #[test]
    fn the_worker_reports_its_typescript_name() {
        assert_eq!(WORKER_NAME, "OutboxNotificationWorker");
    }
}
