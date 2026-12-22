//! Post-generation passes: Vault encryption, read models and Fake Rails synchronisation.
//!
//! Ports:
//!
//! * `sync/encryptSecrets.ts` — every pending sensitive column is encrypted with the real Vault
//!   (`Vault::encrypt_secret`) so decrypting code works on synthetic rows exactly as on live rows;
//! * `sync/readModels.ts` — `rm_merchant_daily_stats` / `rm_route_daily_volumes`, projected like
//!   `projectAttemptTransition` (the outbox itself is deliberately not seeded);
//! * `sync/fakeRailsBulkSyncClient.ts` — transactions then events, batches of 5 000, status map,
//!   UNKNOWN truth in `inquiry_override_status`, hex-aware OTP selection.
//!
//! Fake Rails handshake/bulk-sync requests carry the explicit target execution plane
//! (`x-pg-plane`) and support both the co-located loopback `http://` backend and the internal-CA
//! `https://` provider vhost. HTTPS verification uses the internal CA from
//! `FAKE_RAILS_CA_CERT_PATH` (fallback `FAKE_RAILS_CONTROL_CA_PATH`); missing/invalid material
//! fails closed and never disables certificate verification.
//!
//! The object-storage passes (`sync/attachReconciliationStatements.ts` and
//! `sync/enrichKybDocuments.ts`) live in [`crate::synthetic_seed::enrich`] and
//! [`crate::synthetic_seed::objstore`]; the runner calls them after the read models and before the
//! Fake Rails sync, in the TypeScript order.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use chrono::{NaiveDate, NaiveDateTime};
use rust_decimal::Decimal;
use sqlx::PgPool;
use url::Url;

use crate::synthetic_seed::catalog::OTP_CODES;
use crate::synthetic_seed::context::{truncate_millis, SeederContext};
use crate::synthetic_seed::dataset::Field;
use crate::synthetic_seed::error::SyntheticSeedError;

/// A minimal HTTP response.
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub ok: bool,
    pub body: Vec<u8>,
}

/// The Fake Rails handshake shape (`FakeRailsHealthReport`).
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct FakeRailsHealth {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub service: Option<String>,
    #[serde(default)]
    pub ready: Option<bool>,
    #[serde(default)]
    pub rails: Option<u64>,
    #[serde(default)]
    pub transaction_count: Option<u64>,
    #[serde(default, rename = "executionPlane")]
    pub execution_plane: Option<String>,
    #[serde(default)]
    pub at: Option<String>,
}

/// Encrypts every pending secret with the Vault (`encryptPendingSecrets`).
///
/// The pending list holds `(collection, row id, field)` rather than a mutable row borrow, so the
/// encryption can run while the dataset is owned by the context. Indices are stable (generators
/// only append), ids are not.
pub fn encrypt_pending_secrets(ctx: &mut SeederContext) -> Result<u64, SyntheticSeedError> {
    let pending = std::mem::take(&mut ctx.meta.pending_secrets);
    if pending.is_empty() {
        return Ok(0);
    }
    let vault = pg_crypto::Vault::new(pg_crypto::vault::EnvironmentKeyResolver::from_process_env());
    let mut by_collection: BTreeMap<
        &'static str,
        BTreeMap<String, Vec<&crate::synthetic_seed::context::PendingSecret>>,
    > = BTreeMap::new();
    for secret in &pending {
        by_collection
            .entry(secret.collection)
            .or_default()
            .entry(secret.row_id.clone())
            .or_default()
            .push(secret);
    }
    let mut encrypted = 0_u64;
    for (collection, rows) in by_collection {
        let Some(target) = ctx.dataset.collection_mut(collection) else {
            return Err(SyntheticSeedError::generation(format!(
                "pending secret references unknown collection '{collection}'"
            )));
        };
        for row in target.iter_mut() {
            let Some(id) = row.id().map(str::to_string) else {
                continue;
            };
            let Some(secrets) = rows.get(&id) else {
                continue;
            };
            for secret in secrets {
                let ciphertext = vault
                    .encrypt_secret(&secret.plaintext, &secret.key_id)
                    .map_err(|error| {
                        SyntheticSeedError::Vault(format!(
                            "{}:{}: {error}",
                            secret.collection, secret.field
                        ))
                    })?;
                row.put(secret.field, ciphertext);
                encrypted += 1;
                let _ = secret.mode;
            }
        }
    }
    Ok(encrypted)
}

/// Applies every pending secret as plain text (`--plaintext`, development only).
///
/// The TypeScript seeder always encrypts; a lab run without a Vault key would otherwise fail
/// before the bulk write. Rows are marked through the same `(collection, row id, field)` list, so
/// the plaintext and encrypted paths cannot drift in which columns they fill.
pub fn apply_pending_secrets_plaintext(ctx: &mut SeederContext) -> Result<u64, SyntheticSeedError> {
    let pending = std::mem::take(&mut ctx.meta.pending_secrets);
    if pending.is_empty() {
        return Ok(0);
    }
    let mut by_collection: BTreeMap<
        &'static str,
        BTreeMap<String, Vec<&crate::synthetic_seed::context::PendingSecret>>,
    > = BTreeMap::new();
    for secret in &pending {
        by_collection
            .entry(secret.collection)
            .or_default()
            .entry(secret.row_id.clone())
            .or_default()
            .push(secret);
    }
    let mut applied = 0_u64;
    for (collection, rows) in by_collection {
        let Some(target) = ctx.dataset.collection_mut(collection) else {
            return Err(SyntheticSeedError::generation(format!(
                "pending secret references unknown collection '{collection}'"
            )));
        };
        for row in target.iter_mut() {
            let Some(id) = row.id().map(str::to_string) else {
                continue;
            };
            let Some(secrets) = rows.get(&id) else {
                continue;
            };
            for secret in secrets {
                row.put(secret.field, secret.plaintext.clone());
                applied += 1;
            }
        }
    }
    Ok(applied)
}

/// A merchant-day read-model row.
#[derive(Debug, Clone, PartialEq)]
pub struct MerchantDailyStat {
    pub merchant_id: String,
    pub day: NaiveDate,
    pub currency: String,
    pub attempt_count: i64,
    pub success_count: i64,
    pub failure_count: i64,
    pub gross: Decimal,
    pub net: Decimal,
}

/// A route-day read-model row.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteDailyVolume {
    pub route_id: String,
    pub day: NaiveDate,
    pub currency: String,
    pub attempt_count: i64,
    pub success_count: i64,
    pub volume: Decimal,
}

/// Builds the read models from the dataset (`buildReadModels`).
#[must_use]
pub fn build_read_models(ctx: &SeederContext) -> (Vec<MerchantDailyStat>, Vec<RouteDailyVolume>) {
    let mut merchants: BTreeMap<(String, NaiveDate, String), MerchantDailyStat> = BTreeMap::new();
    let mut routes: BTreeMap<(String, NaiveDate, String), RouteDailyVolume> = BTreeMap::new();
    for attempt in &ctx.dataset.payment_attempts {
        let currency = attempt.text_or("currency", "LYD").to_string();
        let Some(merchant_id) = attempt.text("merchantId") else {
            continue;
        };
        let Some(route_id) = attempt.text("routeId") else {
            continue;
        };
        let Some(created_at) = attempt.time("createdAt") else {
            continue;
        };
        let total = attempt.amount("totalChargedAmount").unwrap_or_default();
        let net = attempt.amount("netMerchantAmount").unwrap_or_default();
        let day = created_at.date();
        let mrow = merchants
            .entry((merchant_id.to_string(), day, currency.clone()))
            .or_insert_with(|| MerchantDailyStat {
                merchant_id: merchant_id.to_string(),
                day,
                currency: currency.clone(),
                attempt_count: 0,
                success_count: 0,
                failure_count: 0,
                gross: Decimal::ZERO,
                net: Decimal::ZERO,
            });
        mrow.attempt_count += 1;
        mrow.gross += total;
        mrow.net += net;
        let rrow = routes
            .entry((route_id.to_string(), day, currency.clone()))
            .or_insert_with(|| RouteDailyVolume {
                route_id: route_id.to_string(),
                day,
                currency: currency.clone(),
                attempt_count: 0,
                success_count: 0,
                volume: Decimal::ZERO,
            });
        rrow.attempt_count += 1;
        rrow.volume += total;
        let status = attempt.text_or("status", "");
        if let Some(terminal_at) = attempt.time("terminalAt") {
            let terminal_day = terminal_at.date();
            if matches!(
                status,
                "SUCCEEDED" | "REFUNDED" | "PARTIALLY_REFUNDED" | "DISPUTED"
            ) {
                let success = merchants
                    .entry((merchant_id.to_string(), terminal_day, currency.clone()))
                    .or_insert_with(|| MerchantDailyStat {
                        merchant_id: merchant_id.to_string(),
                        day: terminal_day,
                        currency: currency.clone(),
                        attempt_count: 0,
                        success_count: 0,
                        failure_count: 0,
                        gross: Decimal::ZERO,
                        net: Decimal::ZERO,
                    });
                success.success_count += 1;
                let route_success = routes
                    .entry((route_id.to_string(), terminal_day, currency.clone()))
                    .or_insert_with(|| RouteDailyVolume {
                        route_id: route_id.to_string(),
                        day: terminal_day,
                        currency: currency.clone(),
                        attempt_count: 0,
                        success_count: 0,
                        volume: Decimal::ZERO,
                    });
                route_success.success_count += 1;
            } else if matches!(status, "FAILED" | "EXPIRED" | "CANCELLED") {
                let failure = merchants
                    .entry((merchant_id.to_string(), terminal_day, currency.clone()))
                    .or_insert_with(|| MerchantDailyStat {
                        merchant_id: merchant_id.to_string(),
                        day: terminal_day,
                        currency,
                        attempt_count: 0,
                        success_count: 0,
                        failure_count: 0,
                        gross: Decimal::ZERO,
                        net: Decimal::ZERO,
                    });
                failure.failure_count += 1;
            }
        }
    }
    (
        merchants.into_values().collect(),
        routes.into_values().collect(),
    )
}

/// Project the read models into the database (`writeReadModels`).
pub async fn write_read_models(
    pool: &PgPool,
    ctx: &SeederContext,
) -> Result<(u64, u64), SyntheticSeedError> {
    let (merchants, routes) = build_read_models(ctx);
    for row in &merchants {
        sqlx::query(
            r#"INSERT INTO rm_merchant_daily_stats
                 (merchant_id, day, currency, attempt_count, success_count, failure_count,
                  gross_amount, net_amount, updated_at)
               VALUES ($1::uuid, $2::date, $3, $4, $5, $6, $7::numeric, $8::numeric, now())
               ON CONFLICT (merchant_id, day, currency) DO UPDATE SET
                 attempt_count = rm_merchant_daily_stats.attempt_count + EXCLUDED.attempt_count,
                 success_count = rm_merchant_daily_stats.success_count + EXCLUDED.success_count,
                 failure_count = rm_merchant_daily_stats.failure_count + EXCLUDED.failure_count,
                 gross_amount = rm_merchant_daily_stats.gross_amount + EXCLUDED.gross_amount,
                 net_amount = rm_merchant_daily_stats.net_amount + EXCLUDED.net_amount,
                 updated_at = now()"#,
        )
        .bind(&row.merchant_id)
        .bind(row.day)
        .bind(&row.currency)
        .bind(row.attempt_count)
        .bind(row.success_count)
        .bind(row.failure_count)
        .bind(row.gross)
        .bind(row.net)
        .execute(pool)
        .await?;
    }
    for row in &routes {
        sqlx::query(
            r#"INSERT INTO rm_route_daily_volumes
                 (route_id, day, currency, attempt_count, success_count, volume_amount, updated_at)
               VALUES ($1::uuid, $2::date, $3, $4, $5, $6::numeric, now())
               ON CONFLICT (route_id, day, currency) DO UPDATE SET
                 attempt_count = rm_route_daily_volumes.attempt_count + EXCLUDED.attempt_count,
                 success_count = rm_route_daily_volumes.success_count + EXCLUDED.success_count,
                 volume_amount = rm_route_daily_volumes.volume_amount + EXCLUDED.volume_amount,
                 updated_at = now()"#,
        )
        .bind(&row.route_id)
        .bind(row.day)
        .bind(&row.currency)
        .bind(row.attempt_count)
        .bind(row.success_count)
        .bind(row.volume)
        .execute(pool)
        .await?;
    }
    Ok((merchants.len() as u64, routes.len() as u64))
}

fn status_map(status: &str) -> &'static str {
    match status {
        "SUCCEEDED" => "PAID",
        "FAILED" => "FAILED",
        "EXPIRED" => "EXPIRED",
        "CANCELLED" => "CANCELLED",
        "REFUNDED" => "REFUNDED",
        "PARTIALLY_REFUNDED" => "PAID",
        "DISPUTED" => "PAID",
        "CREATED" => "INITIATED",
        "INITIATING" => "INITIATED",
        "AWAITING_CUSTOMER" => "AWAITING_ACTION",
        "AUTHORIZING" => "AWAITING_ACTION",
        "VERIFYING" => "AWAITING_ACTION",
        "UNKNOWN" => "AWAITING_ACTION",
        _ => "INITIATED",
    }
}

fn otp_for(attempt_id: &str) -> &'static str {
    let tail = attempt_id
        .chars()
        .rev()
        .take(2)
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>();
    let index = usize::from_str_radix(&tail, 16).unwrap_or(0) % OTP_CODES.len();
    OTP_CODES.get(index).copied().unwrap_or("1234")
}

fn json_text(value: Option<&Field>) -> Option<String> {
    match value {
        Some(Field::Text(text)) => Some(text.clone()),
        Some(Field::Json(json)) => Some(json.to_string()),
        _ => None,
    }
}

/// Streams the seeded attempts and step logs into Fake Rails (`fakeRailsBulkSync`).
pub async fn fake_rails_bulk_sync(
    ctx: &SeederContext,
    plane: &str,
) -> Result<(u64, u64), SyntheticSeedError> {
    let base = std::env::var("FAKE_RAILS_PUBLIC_BASE_URL")
        .ok()
        .filter(|v| !v.is_empty());
    let token = std::env::var("FAKE_RAILS_SEEDER_TOKEN")
        .ok()
        .filter(|v| !v.is_empty());
    let Some(base) = base else {
        return Err(SyntheticSeedError::FakeRails(
            "FAKE_RAILS_PUBLIC_BASE_URL and FAKE_RAILS_SEEDER_TOKEN are required for the bulk sync"
                .to_string(),
        ));
    };
    let Some(token) = token else {
        return Err(SyntheticSeedError::FakeRails(
            "FAKE_RAILS_PUBLIC_BASE_URL and FAKE_RAILS_SEEDER_TOKEN are required for the bulk sync"
                .to_string(),
        ));
    };
    let endpoint = format!(
        "{}/portal-api/internal/bulk-seed",
        base.trim_end_matches('/')
    );
    let route_by_id: BTreeMap<&str, &crate::synthetic_seed::context::RouteRef> = ctx
        .refs
        .routes
        .iter()
        .map(|route| (route.id.as_str(), route))
        .collect();
    let rail_by_id: BTreeMap<&str, &crate::synthetic_seed::context::RailRef> = ctx
        .refs
        .rails
        .iter()
        .map(|rail| (rail.id.as_str(), rail))
        .collect();
    let mut transactions = Vec::new();
    let mut synced_ids: BTreeSet<String> = BTreeSet::new();
    for attempt in &ctx.dataset.payment_attempts {
        let Some(id) = attempt.text("id") else {
            continue;
        };
        let status = attempt.text_or("status", "");
        let reached = ctx
            .meta
            .attempts
            .get(id)
            .map(|meta| meta.reached_gateway)
            .unwrap_or(status != "BLOCKED");
        if !reached {
            continue;
        }
        synced_ids.insert(id.to_string());
        let route = attempt
            .text("routeId")
            .and_then(|route_id| route_by_id.get(route_id).copied());
        let rail = route.and_then(|route| rail_by_id.get(route.rail_id.as_str()).copied());
        let provider_reference = attempt
            .text("providerReference")
            .map(str::to_string)
            .unwrap_or_else(|| {
                let tail = id.chars().rev().take(12).collect::<String>();
                format!(
                    "FK-SEED-{}",
                    tail.chars().rev().collect::<String>().to_uppercase()
                )
            });
        let inquiry_override = if status == "UNKNOWN" {
            ctx.meta
                .attempts
                .get(id)
                .and_then(|meta| meta.gateway_truth)
                .map(|truth| truth.as_str())
        } else {
            None
        };
        transactions.push(serde_json::json!({
            "id": id,
            "gateway_code": route.map(|value| value.gateway_code.clone()).unwrap_or_else(|| "neompay".to_string()),
            "rail_code": route.map(|value| value.rail_code.clone()).or_else(|| rail.map(|value| value.code.clone())).unwrap_or_else(|| "neompay".to_string()),
            "env": attempt.text_or("env", plane),
            "our_reference": attempt.text_or("reference", ""),
            "provider_reference": provider_reference,
            "network_reference": attempt.text("networkReference"),
            "idempotency_key": attempt.text("idempotencyKey"),
            "requested_amount_wire": attempt.text("gatewayAmountWire").or_else(|| attempt.text("totalChargedAmount")),
            "normalized_amount_lyd": attempt.text_or("totalChargedAmount", "0.0000"),
            "settled_amount_lyd": attempt.text("settledAmount"),
            "gateway_fee_lyd": attempt.money("gatewayFeeAmount").unwrap_or_else(|| "0.0000".to_string()),
            "currency": attempt.text_or("currency", "LYD"),
            "collection_mode": rail.map(|value| value.collection_mode.clone()).unwrap_or_else(|| "HYBRID".to_string()),
            "customer_identifier_masked": attempt.json("customerFieldsMasked").and_then(|value| value.get("phone")).and_then(serde_json::Value::as_str),
            "expected_otp": otp_for(id),
            "status": status_map(status),
            "assigned_fail_phase": null,
            "assigned_failure_mode": null,
            "inquiry_override_status": inquiry_override,
            "return_url": null,
            "cancel_url": null,
            "webhook_url": null,
            "is_seeded_historical": 1,
            "created_at": crate::synthetic_seed::registry::format_iso(attempt.time("createdAt").unwrap_or(ctx.timeline.end)),
            "updated_at": crate::synthetic_seed::registry::format_iso(attempt.time("updatedAt").unwrap_or(ctx.timeline.end)),
        }));
    }
    let mut events = Vec::new();
    for log in &ctx.dataset.attempt_step_logs {
        let Some(attempt_id) = log.text("attemptId") else {
            continue;
        };
        if !synced_ids.contains(attempt_id) {
            continue;
        }
        let route = ctx
            .dataset
            .payment_attempts
            .iter()
            .find(|attempt| attempt.id() == Some(attempt_id))
            .and_then(|attempt| attempt.text("routeId"))
            .and_then(|route_id| route_by_id.get(route_id).copied());
        events.push(serde_json::json!({
            "id": log.text_or("id", ""),
            "transaction_id": attempt_id,
            "gateway_code": route.map(|value| value.gateway_code.clone()).unwrap_or_else(|| "neompay".to_string()),
            "phase": log.text_or("phase", ""),
            "method": "POST",
            "path": format!("/rails/{}/{}", route.map(|value| value.gateway_code.as_str()).unwrap_or("neompay"), log.text_or("phase", "").to_lowercase()),
            "request_headers_json": "{\"content-type\":\"application/json\"}",
            "request_body_raw": json_text(log.get("redactedRequestJson")).unwrap_or_else(|| "{}".to_string()),
            "response_status": log.int("httpStatus").unwrap_or(200),
            "response_body_raw": log.text_or("redactedResponseText", ""),
            "injected_fault": null,
            "duration_ms": log.int("durationMs").unwrap_or(0),
            "created_at": crate::synthetic_seed::registry::format_iso(log.time("createdAt").unwrap_or(ctx.timeline.end)),
        }));
    }
    let mut synced_transactions = 0_u64;
    for chunk in transactions.chunks(5_000) {
        let body = serde_json::json!({"transactions": chunk, "events": []});
        let response = http_post_json(&endpoint, Some(&token), plane, &body, 60_000).await?;
        if !response.ok {
            return Err(SyntheticSeedError::FakeRails(format!(
                "Fake Rails bulk sync failed (transactions): HTTP {} {}",
                response.status,
                String::from_utf8_lossy(&response.body)
            )));
        }
        synced_transactions += chunk.len() as u64;
    }
    let mut synced_events = 0_u64;
    for chunk in events.chunks(5_000) {
        let body = serde_json::json!({"transactions": [], "events": chunk});
        let response = http_post_json(&endpoint, Some(&token), plane, &body, 60_000).await?;
        if !response.ok {
            return Err(SyntheticSeedError::FakeRails(format!(
                "Fake Rails bulk sync failed (events): HTTP {} {}",
                response.status,
                String::from_utf8_lossy(&response.body)
            )));
        }
        synced_events += chunk.len() as u64;
    }
    Ok((synced_transactions, synced_events))
}

/// POSTs a JSON body to Fake Rails over HTTP or internal-CA HTTPS.
///
/// Every request carries the explicit target execution plane (`x-pg-plane`), so the emulator
/// writes to the matching plane namespace and never falls back to its configured default plane.
/// HTTPS requires internal CA material (`FAKE_RAILS_CA_CERT_PATH`, fallback
/// `FAKE_RAILS_CONTROL_CA_PATH`); missing/invalid CA material fails closed.
pub async fn http_post_json(
    url: &str,
    token: Option<&str>,
    plane: &str,
    body: &serde_json::Value,
    timeout_ms: u64,
) -> Result<HttpResponse, SyntheticSeedError> {
    let parsed = Url::parse(url)
        .map_err(|error| SyntheticSeedError::FakeRails(format!("invalid URL '{url}': {error}")))?;
    let scheme = parsed.scheme();
    if !matches!(scheme, "http" | "https") {
        return Err(SyntheticSeedError::Unsupported(format!(
            "Fake Rails sync only supports http:// or https:// URLs, got '{}'",
            scheme
        )));
    }
    let timeout = Duration::from_millis(timeout_ms.clamp(1, 120_000));
    pg_mtls::install_crypto_provider();
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .https_only(false)
        .connect_timeout(timeout)
        .read_timeout(timeout)
        .timeout(timeout)
        .tls_backend_rustls();
    if scheme == "https" {
        let ca_path = std::env::var("FAKE_RAILS_CA_CERT_PATH")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| {
                std::env::var("FAKE_RAILS_CONTROL_CA_PATH")
                    .ok()
                    .filter(|value| !value.trim().is_empty())
            })
            .ok_or_else(|| {
                SyntheticSeedError::FakeRails(
                    "FAKE_RAILS_CA_CERT_PATH (or FAKE_RAILS_CONTROL_CA_PATH) is required for HTTPS Fake Rails sync"
                        .to_owned(),
                )
            })?;
        let ca_pem = std::fs::read_to_string(&ca_path).map_err(|error| {
            SyntheticSeedError::FakeRails(format!(
                "cannot read Fake Rails CA certificate '{ca_path}': {error}"
            ))
        })?;
        if ca_pem.trim().is_empty() {
            return Err(SyntheticSeedError::FakeRails(format!(
                "Fake Rails CA certificate '{ca_path}' is empty"
            )));
        }
        let roots = reqwest::Certificate::from_pem_bundle(ca_pem.as_bytes()).map_err(|error| {
            SyntheticSeedError::FakeRails(format!(
                "invalid Fake Rails CA certificate '{ca_path}': {error}"
            ))
        })?;
        // Pin the trust store to the supplied internal CA; public roots never vouch for it.
        builder = builder.tls_certs_only(roots);
    }
    let client = builder.build().map_err(|error| {
        SyntheticSeedError::FakeRails(format!("cannot build Fake Rails HTTP client: {error}"))
    })?;
    let mut request = client
        .post(url)
        .header("x-pg-plane", plane)
        .header("content-type", "application/json")
        .json(body);
    if let Some(token) = token {
        request = request.header("x-fake-rails-seeder-token", token);
    }
    let response = request.send().await.map_err(|error| {
        SyntheticSeedError::FakeRails(format!("Fake Rails request to '{url}' failed: {error}"))
    })?;
    let status = response.status().as_u16();
    let bytes = response.bytes().await.map_err(|error| {
        SyntheticSeedError::FakeRails(format!("reading Fake Rails response failed: {error}"))
    })?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(SyntheticSeedError::FakeRails(format!(
            "Fake Rails response exceeded 8 MiB ({})",
            bytes.len()
        )));
    }
    Ok(HttpResponse {
        status,
        ok: (200..300).contains(&status),
        body: bytes.to_vec(),
    })
}

/// Truncates a timestamp for a `timestamp(3)` comparison in tests.
#[must_use]
pub fn millis(value: NaiveDateTime) -> NaiveDateTime {
    truncate_millis(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_map_matches_the_typescript_table() {
        assert_eq!(status_map("SUCCEEDED"), "PAID");
        assert_eq!(status_map("REFUNDED"), "REFUNDED");
        assert_eq!(status_map("UNKNOWN"), "AWAITING_ACTION");
        assert_eq!(status_map("BLOCKED"), "INITIATED");
    }

    #[test]
    fn otp_is_hex_aware() {
        let one = "00000000-0000-7000-8000-000000000011";
        let two = "00000000-0000-7000-8000-000000000022";
        assert_eq!(otp_for(one), OTP_CODES[0x11 % OTP_CODES.len()]);
        assert_eq!(otp_for(two), OTP_CODES[0x22 % OTP_CODES.len()]);
    }

    #[tokio::test]
    async fn https_without_internal_ca_fails_closed() {
        std::env::remove_var("FAKE_RAILS_CA_CERT_PATH");
        std::env::remove_var("FAKE_RAILS_CONTROL_CA_PATH");
        let error = http_post_json(
            "https://127.0.0.1:1/x",
            None,
            "LIVE",
            &serde_json::json!({}),
            100,
        )
        .await
        .expect_err("https without CA must fail closed");
        match error {
            SyntheticSeedError::FakeRails(message) => {
                assert!(message.contains("FAKE_RAILS_CA_CERT_PATH"), "{message}");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[tokio::test]
    async fn http_sends_explicit_plane_and_token_headers() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut buf = vec![0_u8; 8192];
            let n = socket.read(&mut buf).await.expect("read");
            let request = String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase();
            assert!(request.contains("x-pg-plane: live"), "{request}");
            assert!(
                request.contains("x-fake-rails-seeder-token: test-token"),
                "{request}"
            );
            let body = r#"{"ok":true,"executionPlane":"LIVE"}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.expect("write");
        });
        let response = http_post_json(
            &format!("http://{addr}/portal-api/internal/seeder-handshake"),
            Some("test-token"),
            "LIVE",
            &serde_json::json!({"check": "test"}),
            5_000,
        )
        .await
        .expect("request succeeds");
        assert_eq!(response.status, 200);
        assert!(response.ok);
        let health: FakeRailsHealth = serde_json::from_slice(&response.body).expect("json");
        assert_eq!(health.execution_plane.as_deref(), Some("LIVE"));
        server.await.expect("server");
    }
}
