//! Generator 03 — later gateway versions, channels, statement sources and route health.
//!
//! Port of `core-back/prisma/syntheticSeeder/generators/03_gatewayLifecycleGenerator.ts`. The
//! blueprint seed owns version 1 of every gateway (LIVE and `gateways.active_version_id`); every
//! attempt pins it. The history only adds LATER versions that are not live: a rolled-back
//! promotion, a sandbox-verified or draft revision and, for two gateways, a revision waiting for a
//! checker. The previous TypeScript generator added a SUPERSEDED v2 and a second LIVE v3 next to
//! the active v1, which no lifecycle can produce.
//!
//! `generateRouteHealth` derives the last-30-day samples from the generated attempts (not
//! independent random numbers), so the routes page agrees with the attempt history.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Duration, NaiveDateTime, Timelike};

use crate::synthetic_seed::builders::{add_days, between, sha256_like};
use crate::synthetic_seed::context::SeederContext;
use crate::synthetic_seed::dataset::{Field, Row};
use crate::synthetic_seed::error::SyntheticSeedError;
use crate::synthetic_seed::lifecycle::{is_in_flight, is_settled};

fn fake_rails_base() -> String {
    std::env::var("FAKE_RAILS_PUBLIC_BASE_URL")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "http://127.0.0.1:8444".to_string())
}

fn fake_rails_hosts() -> Vec<String> {
    std::env::var("FAKE_RAILS_ALLOWED_HOSTS")
        .unwrap_or_else(|_| "127.0.0.1".to_string())
        .split(',')
        .map(|entry| entry.trim().to_string())
        .filter(|entry| !entry.is_empty())
        .collect()
}

fn hostname_of(url: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_string))
}

/// Runs the gateway lifecycle part of generator 03.
pub fn generate_gateway_lifecycle(ctx: &mut SeederContext) -> Result<(), SyntheticSeedError> {
    let start = ctx.timeline.start;
    let end = ctx.timeline.end;
    let maker = ctx
        .dataset
        .users
        .iter()
        .find(|user| {
            user.text("merchantId").is_none()
                && user.text("status") == Some("ACTIVE")
                && user.text("role") == Some("GATEWAY_ADMIN")
        })
        .and_then(|user| user.id().map(str::to_string))
        .or_else(|| {
            ctx.refs
                .admin_users
                .iter()
                .find(|user| user.role == "GATEWAY_ADMIN")
                .map(|user| user.id.clone())
        })
        .ok_or_else(|| {
            SyntheticSeedError::generation("No GATEWAY_ADMIN available to author gateway versions")
        })?;
    let base_root = fake_rails_base().trim_end_matches('/').to_string();
    let allowed_hosts = fake_rails_hosts();
    let gateways = ctx.refs.gateways.clone();
    let versions = ctx.refs.versions.clone();
    let mut gateway_index = 0_i64;

    for gateway in &gateways {
        gateway_index += 1;
        let gateway_versions: Vec<_> = versions
            .iter()
            .filter(|version| version.gateway_id == gateway.id)
            .collect();
        let active = gateway
            .active_version_id
            .as_ref()
            .and_then(|active_id| {
                gateway_versions
                    .iter()
                    .find(|version| version.id == *active_id)
                    .copied()
            })
            .or_else(|| {
                gateway_versions
                    .iter()
                    .find(|version| version.state == "LIVE")
                    .copied()
            })
            .or_else(|| gateway_versions.first().copied());
        let Some(active) = active else {
            continue;
        };
        let highest = gateway_versions
            .iter()
            .map(|version| version.version_number)
            .max()
            .unwrap_or(0)
            .max(0);
        let base_url = format!("{base_root}/rails/{}", gateway.code);

        struct PlanEntry {
            state: &'static str,
            created_at: NaiveDateTime,
            note: &'static str,
        }
        let mut plan: Vec<PlanEntry> = Vec::new();
        if gateway_index % 3 != 0 {
            plan.push(PlanEntry {
                state: "ROLLED_BACK",
                created_at: between(ctx, add_days(start, 120), add_days(end, -200)),
                note: "Promoted, then rolled back to the active version after a timeout spike.",
            });
        }
        plan.push(PlanEntry {
            state: if gateway_index % 2 == 0 {
                "SANDBOX_VERIFIED"
            } else {
                "DRAFT"
            },
            created_at: between(ctx, add_days(end, -150), add_days(end, -20)),
            note: "Revision in sandbox verification.",
        });
        if gateway_index <= 2 {
            plan.push(PlanEntry {
                state: "PENDING_APPROVAL",
                created_at: between(ctx, add_days(end, -12), add_days(end, -1)),
                note: "Sandbox-verified revision waiting for a checker.",
            });
        }

        for (offset, entry) in plan.iter().enumerate() {
            let version_number = highest + offset as i32 + 1;
            let version_id = ctx.next_id("gateway-version")?;
            let snapshot = serde_json::json!({
                "gateway": gateway.code,
                "version": version_number,
                "synthetic": true,
            });
            crate::push_row!(
                ctx.dataset.gateway_versions,
                Row::new()
                    .set("id", version_id.clone())
                    .set("createdAt", entry.created_at)
                    .set("updatedAt", entry.created_at)
                    .set("gatewayId", gateway.id.clone())
                    .set("versionNumber", version_number)
                    .set("snapshotCiphertext", snapshot.to_string())
                    .set(
                        "contentHash",
                        sha256_like(ctx, &format!("version:{}:{version_number}", gateway.id)),
                    )
                    .set("state", entry.state.to_string())
                    .set("createdById", maker.clone())
                    .set("approvalRequestId", Field::Null)
                    .set("changeNote", entry.note.to_string())
                    .set(
                        "rollbackVersionId",
                        if entry.state == "ROLLED_BACK" {
                            Field::from(active.id.clone())
                        } else {
                            Field::Null
                        },
                    ),
            );
            if entry.state == "PENDING_APPROVAL" {
                ctx.meta.pending_version_ids.push(version_id.clone());
            }
            if entry.state == "ROLLED_BACK" {
                ctx.meta.rolled_back_version_ids.push(version_id.clone());
            }
            {
                let env = ctx.execution_plane.clone();
                let mut hosts: Vec<String> = Vec::new();
                if let Some(host) = hostname_of(&base_url) {
                    hosts.push(host);
                }
                for host in &allowed_hosts {
                    if !hosts.contains(host) {
                        hosts.push(host.clone());
                    }
                }
                crate::push_row!(
                    ctx.dataset.gateway_environments,
                    Row::new()
                        .set("id", ctx.next_id("gateway-env")?)
                        .set("createdAt", entry.created_at)
                        .set("updatedAt", entry.created_at)
                        .set("gatewayVersionId", version_id.clone())
                        .set("env", env.clone())
                        .set("baseUrls", serde_json::json!({"api": base_url}))
                        .set("allowedHosts", serde_json::json!(hosts))
                        .set("inboundIpAllowlist", serde_json::json!(["127.0.0.1/32"]))
                        .set("outboundEgressIps", serde_json::json!([]))
                        .set("enabled", env == "SANDBOX" || entry.state != "DRAFT"),
                );
                crate::push_row!(
                    ctx.dataset.gateway_auths,
                    Row::new()
                        .set("id", ctx.next_id("gateway-auth")?)
                        .set("createdAt", entry.created_at)
                        .set("updatedAt", entry.created_at)
                        .set("gatewayVersionId", version_id.clone())
                        .set("env", env)
                        .set("method", "API_KEY")
                        .set("authApply", "HEADER")
                        .set("refreshConfigJson", Field::Null),
                );
            }
            let (amount_scale, amount_precision, amount_format) = match gateway.code.as_str() {
                "moamalat" => (1_000_i64, 0_i64, "INTEGER_MINOR"),
                "ly_pay" | "neompay" => (1_000_i64, 3_i64, "STRING_DECIMAL"),
                _ => (100_i64, 2_i64, "STRING_DECIMAL"),
            };
            crate::push_row!(
                ctx.dataset.gateway_settings,
                Row::new()
                    .set("id", ctx.next_id("gateway-setting")?)
                    .set("createdAt", entry.created_at)
                    .set("updatedAt", entry.created_at)
                    .set("gatewayVersionId", version_id.clone())
                    .set("amountScale", amount_scale)
                    .set("amountPrecision", amount_precision)
                    .set("amountRounding", "NEAREST")
                    .set("amountFormat", amount_format)
                    .set(
                        "referenceFormat",
                        serde_json::json!({"prefix": "PA", "template": "{attempt.reference}"}),
                    )
                    .set("sessionTtlSeconds", 1_200_i64)
                    .set("otpTtlSeconds", 300_i64)
                    .set("otpResendCooldownSeconds", 60_i64)
                    .set("maxOtpAttempts", 3_i64)
                    .set("supportsStatusCheck", true)
                    .set("statusCheckMinAgeSeconds", 30_i64)
                    .set("supportsIdempotencyKey", true)
                    .set("supportsCancel", true)
                    .set("rateLimitPerSecond", 50_i64)
                    .set("concurrencyCap", 200_i64)
                    .set("timeoutMs", 15_000_i64)
                    .set("maxResponseBytes", 2_097_152_i64)
                    .set("gatewayTimezone", "Africa/Tripoli"),
            );
            if matches!(
                entry.state,
                "ROLLED_BACK" | "PENDING_APPROVAL" | "SANDBOX_VERIFIED"
            ) {
                let gates: Vec<serde_json::Value> = (1..=12)
                    .map(|gate| serde_json::json!({"gate": gate, "passed": true}))
                    .collect();
                crate::push_row!(ctx.dataset.gateway_version_evidence,
                    Row::new()
                        .set("id", ctx.next_id("gateway-evidence")?)
                        .set("createdAt", entry.created_at)
                        .set("updatedAt", entry.created_at)
                        .set("gatewayVersionId", version_id.clone())
                        .set(
                            "evidenceJson",
                            serde_json::json!({"gates": gates, "sandboxSuite": {"total": 15, "passed": 15}}),
                        )
                        .set("ranAt", entry.created_at),
                );
            }
        }
    }

    // A webhook channel only for a baseline version that has none.
    let existing: BTreeSet<(String, String)> = ctx
        .refs
        .confirmation_channels
        .iter()
        .map(|channel| {
            (
                channel.gateway_version_id.clone(),
                channel.channel_type.clone(),
            )
        })
        .collect();
    let routes = ctx.refs.routes.clone();
    for version in &versions {
        if existing.contains(&(version.id.clone(), "WEBHOOK".to_string())) {
            continue;
        }
        let route_id = routes
            .iter()
            .find(|route| route.gateway_id == version.gateway_id)
            .map(|route| route.id.clone());
        crate::push_row!(
            ctx.dataset.confirmation_channels,
            Row::new()
                .set("id", ctx.next_id("confirmation-channel")?)
                .set("createdAt", start)
                .set("updatedAt", start)
                .set("gatewayVersionId", version.id.clone())
                .set("routeId", route_id.map(Field::from).unwrap_or(Field::Null))
                .set("type", "WEBHOOK")
                .set(
                    "pathToken",
                    format!("synth-{}-{}-webhook", ctx.config.namespace, version.id),
                )
                .set("cryptoProfileId", Field::Null)
                .set("verifyMethod", "HMAC_BODY")
                .set("signatureHeader", "x-fake-rails-signature")
                .set("timestampSelector", "timestamp")
                .set("timestampToleranceSec", 300_i64)
                .set("ipAllowlist", serde_json::json!(["127.0.0.1/32"]))
                .set("bodyFormat", "JSON")
                .set("correlationSelector", "our_reference")
                .set("dedupeKeySelector", "event_id")
                .set(
                    "eventMap",
                    serde_json::json!({
                        "PAID": "SUCCEEDED",
                        "FAILED": "FAILED",
                        "EXPIRED": "EXPIRED",
                        "REFUNDED": "REFUNDED",
                        "DISPUTED": "DISPUTED"
                    }),
                )
                .set("mustInquire", false)
                .set("ackStatus", 200_i64)
                .set("ackBodyTemplate", "{\"ok\":true}")
                .set("executionPlane", ctx.execution_plane.clone()),
        );
    }

    // A T+1 statement source for every gateway that has none.
    let gateways = ctx.refs.gateways.clone();
    for gateway in &gateways {
        if ctx
            .refs
            .statement_sources
            .iter()
            .any(|source| source.gateway_id == gateway.id)
        {
            continue;
        }
        let source_id = ctx.next_id("statement-source")?;
        let parser = serde_json::json!({
            "format": "CSV",
            "columns": ["provider_reference", "our_reference", "amount", "fee", "currency", "status", "settled_at"],
            "supports_batch_net": true
        });
        crate::push_row!(
            ctx.dataset.statement_sources,
            Row::new()
                .set("id", source_id.clone())
                .set("createdAt", start)
                .set("updatedAt", start)
                .set("gatewayId", gateway.id.clone())
                .set("type", "API")
                .set("scheduleCron", "0 6 * * *")
                .set("parserConfig", parser.clone())
                .set("settlementLagDays", 1_i64)
                .set("dedupeKeyTemplate", "{provider_reference}"),
        );
        ctx.refs
            .statement_sources
            .push(crate::synthetic_seed::context::StatementSourceRef {
                id: source_id,
                gateway_id: gateway.id.clone(),
                gateway_code: gateway.code.clone(),
                settlement_lag_days: 1,
                parser_config: Some(serde_json::json!({"supports_batch_net": true})),
            });
    }
    Ok(())
}

/// `generateRouteHealth`: last-30-day samples derived from the attempts.
pub fn generate_route_health(ctx: &mut SeederContext) -> Result<(), SyntheticSeedError> {
    let end = ctx.timeline.end;
    let window_start = (end - Duration::days(30))
        .with_minute(0)
        .and_then(|value| value.with_second(0))
        .and_then(|value| value.with_nanosecond(0))
        .unwrap_or(end - Duration::days(30));

    let mut durations: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    for log in &ctx.dataset.attempt_step_logs {
        let Some(attempt_id) = log.text("attemptId") else {
            continue;
        };
        if let Some(duration) = log.int("durationMs") {
            durations
                .entry(attempt_id.to_string())
                .or_default()
                .push(duration);
        }
    }

    struct Bucket {
        successes: i64,
        failures: i64,
        unknowns: i64,
        durations: Vec<i64>,
    }
    let mut buckets: BTreeMap<(String, i64), Bucket> = BTreeMap::new();
    for attempt in &ctx.dataset.payment_attempts {
        let Some(route_id) = attempt.text("routeId") else {
            continue;
        };
        let at = attempt
            .time("terminalAt")
            .or_else(|| attempt.time("createdAt"))
            .unwrap_or(window_start);
        let delta = at - window_start;
        if delta.num_milliseconds() < 0 {
            continue;
        }
        let hour = delta.num_hours();
        let status = attempt.text_or("status", "");
        let entry = buckets
            .entry((route_id.to_string(), hour))
            .or_insert_with(|| Bucket {
                successes: 0,
                failures: 0,
                unknowns: 0,
                durations: Vec::new(),
            });
        if is_settled(status) {
            entry.successes += 1;
        } else if status == "FAILED" {
            entry.failures += 1;
        } else if status == "UNKNOWN" {
            entry.unknowns += 1;
        } else if is_in_flight(status) {
            continue;
        }
        if let Some(values) = durations.get(attempt.text_or("id", "")) {
            entry.durations.extend(values.iter().copied());
        }
    }

    fn percentile(values: &[i64], p: f64) -> Option<i64> {
        if values.is_empty() {
            return None;
        }
        let mut sorted = values.to_vec();
        sorted.sort_unstable();
        let index = ((p * sorted.len() as f64).floor() as usize).min(sorted.len() - 1);
        sorted.get(index).copied()
    }

    let routes = ctx.refs.routes.clone();
    for route in &routes {
        for hour in 0_i64..(30 * 24) {
            let sample_at = window_start + Duration::hours(hour);
            if sample_at > end {
                break;
            }
            let Some(bucket) = buckets.get(&(route.id.clone(), hour)) else {
                continue;
            };
            crate::push_row!(
                ctx.dataset.gateway_health_samples,
                Row::new()
                    .set("id", ctx.next_id("health")?)
                    .set("createdAt", sample_at)
                    .set("updatedAt", sample_at)
                    .set("routeId", route.id.clone())
                    .set("windowStart", sample_at)
                    .set("definitiveFailures", bucket.failures)
                    .set("ambiguousUnknowns", bucket.unknowns)
                    .set("rateLimits429", 0_i64)
                    .set("successes", bucket.successes)
                    .set(
                        "p50Ms",
                        percentile(&bucket.durations, 0.5)
                            .map(Field::from)
                            .unwrap_or(Field::Null),
                    )
                    .set(
                        "p95Ms",
                        percentile(&bucket.durations, 0.95)
                            .map(Field::from)
                            .unwrap_or(Field::Null),
                    )
                    .set(
                        "p99Ms",
                        percentile(&bucket.durations, 0.99)
                            .map(Field::from)
                            .unwrap_or(Field::Null),
                    ),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic_seed::config::{SyntheticProfile, PROFILES};
    use crate::synthetic_seed::context::{
        GatewayRef, RailRef, RouteRef, SeedReferences, VersionRef,
    };

    fn context() -> SeederContext {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 28)
            .and_then(|date| date.and_hms_opt(12, 0, 0))
            .expect("date");
        let gateway_id = "00000000-0000-7000-8000-000000000001".to_string();
        let version_id = "00000000-0000-7000-8000-000000000002".to_string();
        let refs = SeedReferences {
            gateways: vec![GatewayRef {
                id: gateway_id.clone(),
                code: "testgw".to_string(),
                kind: "EXTERNAL".to_string(),
                active_version_id: Some(version_id.clone()),
            }],
            versions: vec![VersionRef {
                id: version_id,
                gateway_id,
                gateway_code: "testgw".to_string(),
                version_number: 1,
                state: "LIVE".to_string(),
                environments: vec![],
            }],
            rails: vec![RailRef {
                id: "rail".to_string(),
                code: "testrail".to_string(),
                collection_mode: "OTP_PULL".to_string(),
            }],
            routes: vec![RouteRef {
                id: "route".to_string(),
                rail_id: "rail".to_string(),
                rail_code: "testrail".to_string(),
                gateway_id: "00000000-0000-7000-8000-000000000001".to_string(),
                gateway_code: "testgw".to_string(),
                credential_policy: "PLATFORM".to_string(),
                cost_model: Some(serde_json::json!({})),
                status: "ACTIVE".to_string(),
                health_state: "HEALTHY".to_string(),
                min_amount: None,
                max_amount: None,
            }],
            ..SeedReferences::default()
        };
        SeederContext::build(
            crate::synthetic_seed::config::SyntheticSeedConfig {
                profile: SyntheticProfile::Compact,
                seed_key: "g03".to_string(),
                namespace: "synthv1".to_string(),
                volumes: PROFILES.compact,
                now,
            },
            refs,
        )
    }

    #[test]
    fn lifecycle_adds_non_live_versions_and_channels() {
        let mut ctx = context();
        crate::synthetic_seed::generators::g01_admin::generate_admin_and_staff(&mut ctx)
            .expect("staff");
        generate_gateway_lifecycle(&mut ctx).expect("gateway lifecycle");
        assert!(!ctx.dataset.gateway_versions.is_empty());
        assert!(ctx
            .dataset
            .gateway_versions
            .iter()
            .all(|row| row.text("state") != Some("LIVE")));
        assert_eq!(ctx.dataset.confirmation_channels.len(), 1);
        assert_eq!(ctx.dataset.statement_sources.len(), 1);
        assert_eq!(ctx.dataset.gateway_versions.len(), 3);
    }
}
