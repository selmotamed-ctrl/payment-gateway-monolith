//! Asynchronous outbound webhook dispatcher: delayed/duplicated/out-of-order/corrupt deliveries,
//! retry backoff and the SSRF host allowlist. Ported from `engine/webhooks/WebhookDispatcher.ts`.
//!
//! Transport: outbound HTTP/HTTPS webhook deliveries share a pooled `reqwest::Client`
//! (`pool_max_idle_per_host(64)`, `pool_idle_timeout(30s)`, `tcp_nodelay(true)`, no redirects).

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};

use crate::config::Config;
use crate::crypto::{
    derive_secret, sign, CanonicalizationMode, CryptoAlgorithm, OutputEncoding, SecretEncoding,
    SigningRecipe,
};
use crate::db::{now_iso, text, uuid_v7, Db};
use crate::error::ApiResult;
use crate::events::Hub;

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
            delay_seconds: self.delay_seconds.max(0.0),
            duplicate_count: if self.duplicate_count > 0.0 {
                self.duplicate_count.min(5.0)
            } else {
                1.0
            },
            out_of_order_pending_after_paid: self.out_of_order_pending_after_paid,
            corrupt_signature_chance_percent: self
                .corrupt_signature_chance_percent
                .clamp(0.0, 100.0),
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
    match gateway_code.trim().to_ascii_lowercase().as_str() {
        "cbl_lypay" | "lypay" => "ly_pay".to_owned(),
        "evo" | "evo_pay" => "evopay".to_owned(),
        "yussor_pay" => "yussor".to_owned(),
        "sahara_pay" => "sahara".to_owned(),
        "masrefy_pay" => "masrefy".to_owned(),
        "gpay" => "gpay_libya".to_owned(),
        "numo" => "numo_pay".to_owned(),
        "neompay_wallet" => "neompay".to_owned(),
        other => other.to_owned(),
    }
}

fn profile_for(gateway_code: &str) -> SignatureProfile {
    let canonical = canonical_profile_code(gateway_code);
    match canonical.as_str() {
        "dpay" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::TimestampDotRawBody,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-DPay-Signature",
            timestamp_header: Some("X-DPay-Timestamp"),
        },
        "mypay" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::RawBody,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-MYPAY-SIGNATURE",
            timestamp_header: None,
        },
        "ly_pay" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::SortedKeyValueAmp,
            output_encoding: OutputEncoding::HexUpper,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-LYPAY-Signature",
            timestamp_header: None,
        },
        "plutu" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::SortedValuesHash,
            output_encoding: OutputEncoding::HexUpper,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Plutu-Signature",
            timestamp_header: None,
        },
        "moamalat" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::SortedKeyValueAmp,
            output_encoding: OutputEncoding::HexUpper,
            secret_encoding: SecretEncoding::Hex,
            signature_header: "SecureHash",
            timestamp_header: None,
        },
        "mpgs" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::RawBody,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Notification-Secret",
            timestamp_header: None,
        },
        "edfali" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::SortedKeyValueAmp,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Edfali-Signature",
            timestamp_header: None,
        },
        "sadad" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::TimestampDotRawBody,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Sadad-Signature",
            timestamp_header: Some("X-Sadad-Timestamp"),
        },
        "mobicash" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::SortedKeyValueAmp,
            output_encoding: OutputEncoding::HexUpper,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Mobicash-Signature",
            timestamp_header: None,
        },
        "tlync" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::RawBody,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Tlync-Signature",
            timestamp_header: None,
        },
        "onepay" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::SortedKeyValueAmp,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-OnePay-Signature",
            timestamp_header: None,
        },
        "neompay" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::SortedKeyValueAmp,
            output_encoding: OutputEncoding::HexUpper,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-NeomPay-Signature",
            timestamp_header: None,
        },
        "yussor" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::RawBody,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Yussor-Signature",
            timestamp_header: None,
        },
        "sahara" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::RawBody,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Sahara-Signature",
            timestamp_header: None,
        },
        "masrefy" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::RawBody,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Masrefy-Signature",
            timestamp_header: None,
        },
        "hawelli" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::SortedKeyValueAmp,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Hawelli-Signature",
            timestamp_header: None,
        },
        "gpay_libya" | "numo_pay" | "libyana" => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::SortedKeyValueAmp,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Fake-Rails-Signature",
            timestamp_header: None,
        },
        _ => SignatureProfile {
            algorithm: CryptoAlgorithm::HmacSha256,
            canonicalization_mode: CanonicalizationMode::SortedKeyValueAmp,
            output_encoding: OutputEncoding::HexLower,
            secret_encoding: SecretEncoding::Utf8,
            signature_header: "X-Fake-Rails-Signature",
            timestamp_header: None,
        },
    }
}

fn recipe_for(config: &Config, gateway_code: &str, corrupt: bool) -> SigningRecipe {
    let profile = profile_for(gateway_code);
    let secret = derive_secret(&config.seeder_token, gateway_code, "webhook");
    SigningRecipe {
        algorithm: profile.algorithm,
        canonicalization_mode: profile.canonicalization_mode,
        secret: if corrupt {
            format!("{secret}-tampered")
        } else {
            secret
        },
        secret_key_encoding: profile.secret_encoding,
        output_encoding: profile.output_encoding,
        template_string: None,
        included_fields: None,
        excluded_fields: None,
    }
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
    format!(
        "{}/{}/{}/{}",
        config.core_inbound_base_url.trim_end_matches('/'),
        percent_encode_path(&transaction.gateway_code),
        transaction.env.to_ascii_lowercase(),
        percent_encode_path(&format!("{}-webhook", transaction.gateway_code)),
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
            "max_attempts": 3,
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
        Self {
            db,
            config,
            hub,
            client,
            allowed_hosts,
        }
    }

    /// Re-arms every delivery that was queued before a restart.
    pub fn resume_queued(&self) {
        let Ok(rows) = self.db.query_json(
            "SELECT id, scheduled_for FROM fake_webhook_deliveries WHERE state = 'QUEUED'",
            vec![],
        ) else {
            return;
        };
        for row in rows {
            let (Some(id), Some(scheduled)) = (
                row.get("id").and_then(Value::as_str),
                row.get("scheduled_for").and_then(Value::as_str),
            ) else {
                continue;
            };
            let delay = chrono::DateTime::parse_from_rfc3339(scheduled)
                .map(|instant| instant.timestamp_millis() - chrono::Utc::now().timestamp_millis())
                .unwrap_or(0)
                .max(0) as u64;
            self.schedule(id.to_owned(), delay);
        }
    }

    /// Builds and signs all deliveries for a dispatch without touching the database.
    pub fn prepare_dispatch(&self, input: &DispatchInput<'_>) -> ApiResult<Vec<PreparedDelivery>> {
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
                )?);
            }
        }
        Ok(deliveries)
    }

    /// Inserts prepared deliveries on an explicit SQLite connection (used inside a caller-owned
    /// transaction).
    pub fn insert_deliveries_conn(
        connection: &rusqlite::Connection,
        deliveries: &[PreparedDelivery],
    ) -> ApiResult<()> {
        let mut statement = connection.prepare_cached(
            "INSERT INTO fake_webhook_deliveries (
                id, transaction_id, execution_plane, gateway_code, url, request_headers_json, request_body_raw,
                signature_valid, attempt, max_attempts, state, response_status, response_body_raw,
                scheduled_for, sent_at, error, created_at
             ) VALUES (?,?,?,?,?,?,?,?,1,3,'QUEUED',NULL,NULL,?,NULL,NULL,?)",
        )?;
        for delivery in deliveries {
            statement.execute(rusqlite::params![
                delivery.id,
                delivery.transaction_id,
                delivery.execution_plane,
                delivery.gateway_code,
                delivery.url,
                delivery.request_headers_json,
                delivery.request_body_raw,
                i64::from(delivery.signature_valid),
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
            self.hub.broadcast(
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
            self.hub.broadcast(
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
            self.hub.broadcast(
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
        const MAX_ATTEMPTS: i64 = 3;
        let timeout = Duration::from_millis(self.config.webhook_timeout_ms);
        for attempt in 1..=MAX_ATTEMPTS {
            match http_post_with_client(
                &self.client,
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
                    } else if attempt >= MAX_ATTEMPTS {
                        "FAILED"
                    } else {
                        "QUEUED"
                    };
                    self.hub.broadcast(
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
                    let state = if attempt >= MAX_ATTEMPTS {
                        "FAILED"
                    } else {
                        "QUEUED"
                    };
                    self.hub.broadcast(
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
            let delay_ms = 1000u64.saturating_mul(1u64 << (next_attempt.saturating_sub(1).min(6)));
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        }
    }

    pub fn dispatch(&self, input: &DispatchInput<'_>) -> ApiResult<Vec<Value>> {
        let deliveries = self.prepare_dispatch(input)?;
        self.db
            .transaction(|connection| Self::insert_deliveries_conn(connection, &deliveries))?;
        Ok(self.finalize_dispatch(&deliveries))
    }

    fn prepare_one(
        &self,
        transaction: &crate::db::Transaction,
        event: &str,
        payload: &Value,
        url: &str,
        behavior: &WebhookBehavior,
        extra_headers: &BTreeMap<String, String>,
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
        let signature = sign(
            &recipe_for(&self.config, &transaction.gateway_code, corrupt),
            payload,
            Some(&raw_body),
            Some(&timestamp),
        )?;
        let mut headers = BTreeMap::new();
        headers.insert("content-type".to_owned(), "application/json".to_owned());
        headers.insert(
            "x-fake-rails-signature-valid".to_owned(),
            if corrupt { "false" } else { "true" }.to_owned(),
        );
        headers.insert("x-fake-rails-event".to_owned(), event.to_owned());
        headers.insert(profile.signature_header.to_owned(), signature);
        if let Some(timestamp_header) = profile.timestamp_header {
            headers.insert(timestamp_header.to_owned(), timestamp);
        }
        for (key, value) in extra_headers {
            headers.insert(key.clone(), value.clone());
        }
        let request_headers_json =
            serde_json::to_string(&headers).unwrap_or_else(|_| "{}".to_owned());
        let delay_ms = (behavior.delay_seconds.max(0.0) * 1000.0) as u64;
        let scheduled_for = (chrono::Utc::now()
            + chrono::Duration::milliseconds((behavior.delay_seconds.max(0.0) * 1000.0) as i64))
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
            scheduled_for,
            delay_ms,
            created_at,
        })
    }

    fn schedule(&self, delivery_id: String, delay_ms: u64) {
        let service = self.clone();
        tokio::spawn(async move {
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

    async fn send_inner(&self, delivery_id: &str, fetch_result: bool) -> ApiResult<Option<Value>> {
        let Some(row) = self.get_async(delivery_id).await? else {
            return Ok(None);
        };
        if row["state"] == "SENT" {
            let mut row = row;
            redact_delivery_row(&mut row);
            return Ok(Some(row));
        }
        let url = row["url"].as_str().unwrap_or_default().to_owned();
        let attempt = row["attempt"].as_i64().unwrap_or(1);
        let max_attempts = row["max_attempts"].as_i64().unwrap_or(3);
        let headers: BTreeMap<String, String> = row["request_headers_json"]
            .as_str()
            .and_then(|raw| serde_json::from_str(raw).ok())
            .unwrap_or_default();
        if !webhook_target_allowed(&url, &self.allowed_hosts) {
            self.db
                .execute_async(
                    "UPDATE fake_webhook_deliveries SET state = 'FAILED', error = ? WHERE id = ?"
                        .to_owned(),
                    vec![
                        text("webhook target host is not allowed"),
                        text(delivery_id),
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
            Ok((status, response_body)) => {
                let state = if (200..300).contains(&status) {
                    "SENT"
                } else if attempt >= max_attempts {
                    "FAILED"
                } else {
                    "QUEUED"
                };
                let stored_response = crate::redact::redact_body(
                    &response_body.chars().take(4000).collect::<String>(),
                );
                self.db
                    .execute_async(
                        "UPDATE fake_webhook_deliveries
                            SET state = ?, response_status = ?, response_body_raw = ?, sent_at = ?, error = NULL
                          WHERE id = ?"
                            .to_owned(),
                        vec![
                            text(state),
                            crate::db::int(i64::from(status)),
                            text(stored_response),
                            text(now_iso()),
                            text(delivery_id),
                        ],
                    )
                    .await?;
                self.hub.broadcast(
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
                if state == "QUEUED" {
                    self.retry_async(delivery_id, attempt + 1).await?;
                }
            }
            Err(error) => {
                let state = if attempt >= max_attempts {
                    "FAILED"
                } else {
                    "QUEUED"
                };
                self.db
                    .execute_async(
                        "UPDATE fake_webhook_deliveries SET state = ?, error = ?, sent_at = ? WHERE id = ?"
                            .to_owned(),
                        vec![
                            text(state),
                            text(error.clone()),
                            text(now_iso()),
                            text(delivery_id),
                        ],
                    )
                    .await?;
                self.hub.broadcast(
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
                if state == "QUEUED" {
                    self.retry_async(delivery_id, attempt + 1).await?;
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

    async fn retry_async(&self, delivery_id: &str, next_attempt: i64) -> ApiResult<()> {
        let delay_ms = 1000u64.saturating_mul(1u64 << (next_attempt.saturating_sub(1).min(6)));
        let scheduled = (chrono::Utc::now() + chrono::Duration::milliseconds(delay_ms as i64))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        self.db
            .execute_async(
                "UPDATE fake_webhook_deliveries SET attempt = ?, scheduled_for = ? WHERE id = ?"
                    .to_owned(),
                vec![
                    crate::db::int(next_attempt),
                    text(scheduled),
                    text(delivery_id),
                ],
            )
            .await?;
        self.schedule(delivery_id.to_owned(), delay_ms);
        Ok(())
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
    let response_body: String = String::from_utf8_lossy(capped).chars().take(4000).collect();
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
    fn every_emulated_rail_maps_to_a_profiled_webhook_signer() {
        assert_eq!(canonical_profile_code("cbl_lypay"), "ly_pay");
        assert_eq!(canonical_profile_code("evo_pay"), "evopay");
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
        assert_eq!(profile_for("edfali").signature_header, "X-Edfali-Signature");
        assert_eq!(
            profile_for("sadad").timestamp_header,
            Some("X-Sadad-Timestamp")
        );
        assert_eq!(profile_for("tlync").signature_header, "X-Tlync-Signature");
    }

    #[test]
    fn signature_profiles_match_the_gateway_families() {
        assert_eq!(
            profile_for("cbl_lypay").signature_header,
            "X-LYPAY-Signature"
        );
        assert_eq!(
            profile_for("evo_pay").signature_header,
            "X-Fake-Rails-Signature"
        );
        assert_eq!(profile_for("moamalat").signature_header, "SecureHash");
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
        let now = now_iso();
        let transaction = crate::db::Transaction {
            id: uuid_v7(),
            gateway_code: "tlync".to_owned(),
            rail_code: "tlync".to_owned(),
            execution_plane: "SANDBOX".to_owned(),
            env: "SANDBOX".to_owned(),
            our_reference: "WH-1".to_owned(),
            provider_reference: format!("FK-TLYNC-{}", uuid_v7()),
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
}
