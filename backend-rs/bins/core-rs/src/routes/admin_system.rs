//! Admin system read routes (P4-T04 chunk): dashboard stats, settings, system monitors, staff
//! users, the object-storage console and shared autocomplete options.
//!
//! Ports the `GET` handlers of `core-back/api/internal/{admin,adminSystem,objectStorage}.ts` that
//! belong to the "system" slice. Paths, channels, authorities and `tsOrigin` line numbers are taken
//! from the committed route inventory (`tests/golden-vectors/route-inventory/routes.json`).
//!
//! | Method | Path | TS authority | TS source |
//! | :--- | :--- | :--- | :--- |
//! | GET | `/internal/admin/stats/recent-activity` | `security:read` | `admin.ts:1270` |
//! | GET | `/internal/admin/stats/overview` | any staff read | `admin.ts:1306` |
//! | GET | `/internal/admin/options/:kind` | `user:read`/`security:read` for users, else staff read | `admin.ts:1552` |
//! | GET | `/internal/admin/users` | `user:read`/`security:read` | `admin.ts:1653` |
//! | GET | `/internal/admin/users/summary` | `user:read`/`security:read` | `admin.ts:1775` |
//! | GET | `/internal/admin/users/:id` | `user:read`/`security:read` | `admin.ts:1815` |
//! | GET | `/internal/admin/settings` | `settings:read` | `admin.ts:20221` |
//! | GET | `/internal/admin/settings/summary` | `settings:read` | `admin.ts:20543` |
//! | GET | `/internal/admin/settings/communication/status` | `settings:read` | `admin.ts:20227` |
//! | GET | `/internal/admin/settings/checkout-support` | `settings:read` | `admin.ts:19792` |
//! | GET | `/internal/admin/settings/checkout-support/history` | `settings:read` | `admin.ts:19806` |
//! | GET | `/internal/admin/settings/checkout-support/summary` | `settings:read` | `admin.ts:19853` |
//! | GET | `/internal/admin/system/jobs-outbox/summary` | `security:read` | `adminSystem.ts:51` |
//! | GET | `/internal/admin/system/jobs` | `security:read` | `adminSystem.ts:159` |
//! | GET | `/internal/admin/system/outbox` | `security:read` | `adminSystem.ts:236` |
//! | GET | `/internal/admin/system/audit-outbox` | `security:read` | `adminSystem.ts:285` |
//! | GET | `/internal/admin/system/notifications` | `security:read` | `adminSystem.ts:354` |
//! | GET | `/internal/admin/settings/notification-templates` | `settings:read` | `adminSystem.ts:470` |
//! | GET | `/internal/admin/object-storage/summary` | storage read/admin/legal-hold | `objectStorage.ts:123` |
//! | GET | `/internal/admin/object-storage/objects` | storage read/admin/legal-hold | `objectStorage.ts:182` |
//! | GET | `/internal/admin/object-storage/objects/:id` | storage read/admin/legal-hold | `objectStorage.ts:226` |
//! | GET | `/internal/admin/object-storage/access-logs` | storage read/admin/legal-hold | `objectStorage.ts:326` |
//!
//! The export variants (`/stats/recent-activity/export`, `/users/export`,
//! `/users/summary/export`, `/settings/export`, `/settings/summary/export`,
//! `/settings/checkout-support/summary/export`) are deliberately left to the export chunk: they
//! write an audit row and belong with the shared XLSX/audit pipeline. `/internal/admin/health`
//! already exists in the P3 shell; TS has no `/internal/admin/system/info` route, so "system
//! information" here is the jobs/outbox/notification monitors plus that health payload.
//!
//! Deviations recorded for this chunk (all inside the allowed read surface):
//!
//! - `/object-storage/summary` probes the configured blob store (`OBJECT_STORAGE_DAEMON_URL` over
//!   mTLS, the development filesystem store, or the documented TS `UnavailableBlobStore.healthCheck()`
//!   fallback when neither applies), like the upload/download paths; the control-plane list/detail/
//!   access-log reads do not need the daemon;
//! - `/users/:id` runs a `publicProgress` subset (drops `_server` and expired exam sessions). Full
//!   catalog validation/content-version resolution lands with P8-T08;
//! - communication configuration uses the presence of the latest `platform_setting_secrets` row
//!   instead of decrypting it: `configured`, `missingFields` and the mask are identical, and the
//!   plaintext is only needed by the transport (P8-T07);
//! - `/options/:kind` enforces its conditional `user:read`/`security:read` gate in the handler; the
//!   policy lists the union of both authority sets so neither branch is refused before the handler.
//!

#![forbid(unsafe_code)]

mod dashboard;
mod helpers;
mod roles;
mod settings;
mod storage;
mod system;
mod users;
mod writes;

use pg_http::{Authn, Channel, Policy};

use super::{Handler, MountedRoute, PrincipalGuard};
use helpers::STAFF_READ_AUTHORITIES;

/// `/options/:kind` enforces its conditional authority inside the handler; the policy lists the
/// union so neither branch is refused before the handler can apply the TS rule.
const OPTION_AUTHORITIES: &[&str] = &[
    "merchant:read",
    "finance:read",
    "gateway:read",
    "case:read",
    "operator:read",
    "kyb:read",
    "compliance:read",
    "aml:read",
    "security:read",
    "reconciliation:read",
    "approval:read",
    "cashout:read",
    "dispute:read",
    "attempt:read",
    "user:read",
];

const STORAGE_AUTHORITIES: &[&str] = &[
    "system:storage:read",
    "system:storage:admin",
    "system:storage:legal-hold",
];

fn route(
    method: &str,
    path: &str,
    origin: &str,
    authorities: &[&str],
    handler: Handler,
) -> MountedRoute {
    MountedRoute {
        policy: Policy::new(method, path, Channel::Admin, Authn::Session, origin)
            .authorities(authorities)
            .body(pg_http::BodyRule::None),
        handler,
        guard: PrincipalGuard::Staff,
    }
}

/// Routes owned by this module.
#[must_use]
pub fn routes() -> Vec<MountedRoute> {
    let mut routes = roles::routes();
    routes.extend(vec![
        // Edge-facing runtime policy. The admin edge calls this with its mTLS identity; it is not
        // reachable through the public edge route table and carries no user session.
        MountedRoute {
            policy: Policy::new(
                "GET",
                "/internal/admin/runtime/auth-limit",
                Channel::Admin,
                Authn::None,
                "feature:security.login_attempt_limit",
            )
            .body(pg_http::BodyRule::None),
            handler: Handler::Custom(settings::auth_limit_policy_handler),
            guard: PrincipalGuard::None,
        },
        route(
            "GET",
            "/internal/admin/stats/recent-activity",
            "core-back/api/internal/admin.ts:1270",
            &["security:read"],
            Handler::Custom(dashboard::recent_activity_handler),
        ),
        route(
            "GET",
            "/internal/admin/stats/overview",
            "core-back/api/internal/admin.ts:1306",
            STAFF_READ_AUTHORITIES,
            Handler::Custom(dashboard::overview_handler),
        ),
        route(
            "GET",
            "/internal/admin/options/:kind",
            "core-back/api/internal/admin.ts:1552",
            OPTION_AUTHORITIES,
            Handler::Custom(users::options_handler),
        ),
        route(
            "GET",
            "/internal/admin/users",
            "core-back/api/internal/admin.ts:1653",
            &["user:read", "security:read"],
            Handler::Custom(users::list_users_handler),
        ),
        route(
            "GET",
            "/internal/admin/users/summary",
            "core-back/api/internal/admin.ts:1775",
            &["user:read", "security:read"],
            Handler::Custom(users::users_summary_handler),
        ),
        route(
            "GET",
            "/internal/admin/users/:id",
            "core-back/api/internal/admin.ts:1815",
            &["user:read", "security:read"],
            Handler::Custom(users::user_detail_handler),
        ),
        route(
            "GET",
            "/internal/admin/settings",
            "core-back/api/internal/admin.ts:20221",
            &["settings:read"],
            Handler::Custom(settings::list_settings_handler),
        ),
        route(
            "GET",
            "/internal/admin/settings/summary",
            "core-back/api/internal/admin.ts:20543",
            &["settings:read"],
            Handler::Custom(settings::settings_summary_handler),
        ),
        route(
            "GET",
            "/internal/admin/settings/communication/status",
            "core-back/api/internal/admin.ts:20227",
            &["settings:read"],
            Handler::Custom(settings::communication_status_handler),
        ),
        route(
            "GET",
            "/internal/admin/settings/checkout-support",
            "core-back/api/internal/admin.ts:19792",
            &["settings:read"],
            Handler::Custom(settings::checkout_support_handler),
        ),
        route(
            "GET",
            "/internal/admin/settings/checkout-support/history",
            "core-back/api/internal/admin.ts:19806",
            &["settings:read"],
            Handler::Custom(settings::checkout_support_history_handler),
        ),
        route(
            "GET",
            "/internal/admin/settings/checkout-support/summary",
            "core-back/api/internal/admin.ts:19853",
            &["settings:read"],
            Handler::Custom(settings::checkout_support_summary_handler),
        ),
        route(
            "GET",
            "/internal/admin/system/jobs-outbox/summary",
            "core-back/api/internal/adminSystem.ts:51",
            &["security:read"],
            Handler::Custom(system::jobs_outbox_summary_handler),
        ),
        route(
            "GET",
            "/internal/admin/system/jobs",
            "core-back/api/internal/adminSystem.ts:159",
            &["security:read"],
            Handler::Custom(system::jobs_handler),
        ),
        route(
            "GET",
            "/internal/admin/system/outbox",
            "core-back/api/internal/adminSystem.ts:236",
            &["security:read"],
            Handler::Custom(system::outbox_handler),
        ),
        route(
            "GET",
            "/internal/admin/system/audit-outbox",
            "core-back/api/internal/adminSystem.ts:285",
            &["security:read"],
            Handler::Custom(system::audit_outbox_handler),
        ),
        route(
            "GET",
            "/internal/admin/system/notifications",
            "core-back/api/internal/adminSystem.ts:354",
            &["security:read"],
            Handler::Custom(system::notifications_handler),
        ),
        route(
            "GET",
            "/internal/admin/settings/notification-templates",
            "core-back/api/internal/adminSystem.ts:470",
            &["settings:read"],
            Handler::Custom(system::notification_templates_handler),
        ),
        route(
            "GET",
            "/internal/admin/object-storage/summary",
            "core-back/api/internal/objectStorage.ts:123",
            STORAGE_AUTHORITIES,
            Handler::Custom(storage::summary_handler),
        ),
        route(
            "GET",
            "/internal/admin/object-storage/objects",
            "core-back/api/internal/objectStorage.ts:182",
            STORAGE_AUTHORITIES,
            Handler::Custom(storage::objects_handler),
        ),
        route(
            "GET",
            "/internal/admin/object-storage/objects/:id",
            "core-back/api/internal/objectStorage.ts:226",
            STORAGE_AUTHORITIES,
            Handler::Custom(storage::object_detail_handler),
        ),
        route(
            "GET",
            "/internal/admin/object-storage/access-logs",
            "core-back/api/internal/objectStorage.ts:326",
            STORAGE_AUTHORITIES,
            Handler::Custom(storage::access_logs_handler),
        ),
    ]);
    routes.extend(writes::routes());
    routes
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::config::CoreConfig;
    use crate::state::AppState;
    use chrono::Utc;
    use ntex::http::Method;
    use ntex::web::test;
    use pg_domain_auth::{sign_session_at, Channel as AuthChannel, SessionClaims};
    use serde_json::{json, Value};
    use uuid::Uuid;

    use super::helpers::SECRET_MASK;
    use super::*;

    const MASTER_KEY: &str = "core-rs-admin-system-test-key-0123456789";
    const DEFAULT_URL: &str = "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";

    fn database_url() -> String {
        std::env::var("PG_TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .unwrap_or_else(|_| DEFAULT_URL.to_owned())
    }

    async fn state_or_skip() -> Option<Arc<AppState>> {
        let url = database_url();
        match AppState::connect(CoreConfig::for_tests(&url, MASTER_KEY)).await {
            Ok(state) => Some(state),
            Err(error) => {
                eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
                None
            }
        }
    }

    fn request(path: &str) -> ntex::web::HttpRequest {
        test::TestRequest::default().uri(path).to_http_request()
    }

    struct CallResult {
        status: u16,
        body: Value,
    }

    async fn call(state: &Arc<AppState>, path: &str, token: Option<&str>) -> CallResult {
        let mut builder = test::TestRequest::default().method(Method::GET).uri(path);
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        let http_request = builder.to_http_request();
        let response = crate::app::dispatch(
            state.clone(),
            http_request,
            ntex::web::types::Payload(ntex::http::Payload::None),
        )
        .await;
        let status = response.status().as_u16();
        let body: ntex::util::Bytes = test::read_body(response).await;
        CallResult {
            status,
            body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        }
    }

    async fn insert_user(state: &AppState, authorities: Value) -> Uuid {
        let id = Uuid::new_v4();
        let email = format!("{id}@admin-system.test");
        sqlx::query(
            "INSERT INTO users (id, updated_at, email, password_hash, role, authorities_map,
                                is_maker, is_checker, mfa_required, mfa_secret_ciphertext, status)
             VALUES ($1, now(), $2, 'test-password-hash', 'COMPLIANCE'::\"UserRole\",
                     $3::jsonb, true, true, false, 'test-mfa-secret', 'ACTIVE'::\"UserStatus\")",
        )
        .bind(id)
        .bind(email)
        .bind(authorities)
        .execute(&state.pools.main)
        .await
        .expect("insert user");
        id
    }

    async fn delete_user(state: &AppState, id: Uuid) {
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(id)
            .execute(&state.pools.main)
            .await
            .expect("delete user");
    }

    fn mint_admin_session(
        user_id: Uuid,
        authorities: &[&str],
        now: chrono::DateTime<Utc>,
    ) -> String {
        let claims = SessionClaims::new(user_id.to_string(), "COMPLIANCE")
            .with_authorities(authorities.iter().copied())
            .with_channel(AuthChannel::Admin)
            .expect("admin channel");
        let mut claims = claims;
        claims.jti = Some(Uuid::new_v4().to_string());
        claims.iat = Some(now.timestamp());
        claims.exp = Some(now.timestamp() + pg_domain_auth::SESSION_TTL_SECONDS);
        sign_session_at(&claims, MASTER_KEY, now).expect("sign")
    }

    fn staff_principal(authorities: &[&str]) -> pg_domain_auth::Principal {
        pg_domain_auth::Principal {
            kind: pg_domain_auth::PrincipalKind::Session,
            user_id: Some(Uuid::new_v4().to_string()),
            role: Some("COMPLIANCE".to_owned()),
            merchant_id: None,
            application_id: None,
            authorities: authorities
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            scopes: Vec::new(),
            token_id: None,
            token_plane: None,
            session_jti: None,
            session_exp: None,
            session_channel: Some(AuthChannel::Admin),
            app_scope_ids: Vec::new(),
        }
    }

    async fn max_communication_version(state: &AppState) -> i32 {
        sqlx::query_scalar(
            "SELECT COALESCE(max(version), 0)::int FROM platform_settings
              WHERE key = 'communication.email' AND scope = 'PLATFORM'",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("max version")
    }

    #[test]
    fn every_route_has_an_exact_origin_and_a_staff_session_guard() {
        let routes = routes();
        assert_eq!(routes.len(), 36);
        for route in &routes {
            // The edge-facing auth-limit policy is deliberately session-less: the admin edge
            // calls it over mTLS and it is not in the public edge route table.
            if route.policy.path == "/internal/admin/runtime/auth-limit" {
                assert_eq!(route.policy.channel, pg_http::Channel::Admin);
                assert_eq!(route.policy.authn, Authn::None);
                assert_eq!(route.guard, PrincipalGuard::None);
                assert_eq!(
                    route.policy.ts_origin,
                    "feature:security.login_attempt_limit"
                );
                assert!(route.policy.authorities.is_empty());
                continue;
            }
            assert_eq!(route.policy.channel, pg_http::Channel::Admin);
            assert_eq!(route.policy.authn, Authn::Session);
            assert_eq!(route.guard, PrincipalGuard::Staff);
            assert!(
                route.policy.ts_origin.contains("core-back/api/internal/")
                    || route
                        .policy
                        .ts_origin
                        .contains("role_and_authority_management_redesign_plan.md"),
                "{}: unexpected origin {}",
                route.key(),
                route.policy.ts_origin,
            );
            assert!(!route.policy.authorities.is_empty(), "{}", route.key());
        }
        assert!(routes
            .iter()
            .any(|route| route.policy.path == "/internal/admin/roles"));
        assert!(routes
            .iter()
            .any(|route| route.policy.path == "/internal/admin/users/:id"));
        assert!(routes
            .iter()
            .any(|route| route.policy.path == "/internal/admin/object-storage/summary"));
    }

    #[tokio::test]
    async fn dashboard_overview_returns_the_ts_shape() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let req = request("/internal/admin/stats/overview?period=90d&currency=LYD");
        let body = dashboard::overview(&state, &req).await.expect("overview");
        for key in [
            "period",
            "since",
            "merchantsActive",
            "merchantsPending",
            "currency",
            "byCurrency",
            "mixedCurrency",
            "attemptsByState",
            "volumeByState",
            "attemptsTotal",
            "attemptsSucceeded",
            "attemptsCounted",
            "successRate",
            "grossVolume",
            "grossVolumeAttempts",
            "unknownBacklog",
            "unknownOldestAgeSeconds",
            "openCircuitBreakers",
            "routeHealth",
            "webhookInboxLagSeconds",
            "reconciliationMatchRate",
            "reconciliationItems",
            "approvalPending",
            "approvalExpired",
            "approvalEmergencyDue",
            "approvalQueueAgeing",
            "joinRequestOpen",
            "joinRequestSlaBreaches",
            "amlOpen",
            "amlSlaBreaches",
            "operatorOpen",
            "operatorP1",
            "operatorSlaBreaches",
        ] {
            assert!(body.get(key).is_some(), "missing {key}");
        }
        // The consolidated scalar statement and the grouped approval aggregate must match the
        // same direct counts the individual queries produced.
        let pending: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM approval_requests
              WHERE state IN ('DRAFT', 'PENDING_REVIEW')",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("approval pending");
        assert_eq!(body["approvalPending"], json!(pending));
        let expired: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM approval_requests
              WHERE state IN ('DRAFT', 'PENDING_REVIEW') AND expires_at < now()",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("approval expired");
        assert_eq!(body["approvalExpired"], json!(expired));
        let emergency: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM approval_requests
              WHERE state IN ('DRAFT', 'PENDING_REVIEW')
                AND mode::text = 'EMERGENCY_RATIFICATION' AND ratify_due_at <= now()",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("approval emergency");
        assert_eq!(body["approvalEmergencyDue"], json!(emergency));
        let ageing_total: i64 = body["approvalQueueAgeing"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|entry| entry["count"].as_i64())
                    .sum()
            })
            .unwrap_or(-1);
        assert_eq!(ageing_total, pending, "queue ageing counts sum to pending");
        // The grouped route-health statement must reproduce the direct effective-health CASE.
        let direct_health: Vec<(String, i64)> = sqlx::query_as(
            "SELECT effective, count(*)::bigint FROM (
                SELECT CASE
                    WHEN health_override_state IS NOT NULL
                         AND (health_override_expires_at IS NULL
                              OR health_override_expires_at > now()::timestamp)
                      THEN health_override_state::text
                    ELSE health_computed_state::text
                  END AS effective
                  FROM rail_routes
              ) rows GROUP BY effective",
        )
        .fetch_all(&state.pools.main)
        .await
        .expect("direct route health");
        let health_sum: i64 = body["routeHealth"]["healthy"].as_i64().unwrap_or(-1)
            + body["routeHealth"]["degraded"].as_i64().unwrap_or(-1)
            + body["routeHealth"]["openBreaker"].as_i64().unwrap_or(-1);
        let health_total: i64 = body["routeHealth"]["healthy"].as_i64().unwrap_or(0)
            + body["routeHealth"]["degraded"].as_i64().unwrap_or(0)
            + body["routeHealth"]["openBreaker"].as_i64().unwrap_or(0);
        assert_eq!(health_sum, health_total);
        let direct_healthy = direct_health
            .iter()
            .find(|(state, _)| state == "HEALTHY")
            .map(|(_, count)| *count)
            .unwrap_or(0);
        assert_eq!(body["routeHealth"]["healthy"], json!(direct_healthy));
        let direct_open = direct_health
            .iter()
            .find(|(state, _)| state == "OPEN_BREAKER")
            .map(|(_, count)| *count)
            .unwrap_or(0);
        assert_eq!(body["openCircuitBreakers"], json!(direct_open));
        let (direct_forced, direct_conflicts): (i64, i64) = sqlx::query_as(
            "SELECT
                count(*) FILTER (WHERE health_override_state IS NOT NULL
                    AND (health_override_expires_at IS NULL
                         OR health_override_expires_at > now()::timestamp))::bigint,
                count(*) FILTER (WHERE health_override_state IS NOT NULL
                    AND (health_override_expires_at IS NULL
                         OR health_override_expires_at > now()::timestamp)
                    AND health_state IS DISTINCT FROM health_computed_state)::bigint
               FROM rail_routes",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("direct forced/conflicts");
        assert_eq!(body["routeHealth"]["forced"], json!(direct_forced));
        assert_eq!(body["routeHealth"]["conflicts"], json!(direct_conflicts));
        let join_open: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM join_requests
              WHERE status IN ('DRAFT','SUBMITTED','IN_REVIEW','INFO_REQUESTED','PENDING_CHECKER')",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("join open");
        assert_eq!(body["joinRequestOpen"], json!(join_open));
        let aml_open: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM aml_cases
              WHERE status IN ('OPEN','IN_REVIEW','PENDING_CHECKER','FROZEN','ESCALATED_STR')",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("aml open");
        assert_eq!(body["amlOpen"], json!(aml_open));
        let operator_open: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM operator_cases
              WHERE state IN ('OPEN','IN_PROGRESS','PENDING_CHECKER')",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("operator open");
        assert_eq!(body["operatorOpen"], json!(operator_open));
        let operator_p1: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM operator_cases
              WHERE state IN ('OPEN','IN_PROGRESS','PENDING_CHECKER') AND priority = 'P1'",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("operator p1");
        assert_eq!(body["operatorP1"], json!(operator_p1));

        // The merged distribution statement must reproduce each former group-by arm.
        let direct_attempts: Vec<(String, i64)> = sqlx::query_as(
            "SELECT status::text, count(*)::bigint FROM payment_attempts
              WHERE created_at >= now()::timestamp - interval '90 days'
              GROUP BY status",
        )
        .fetch_all(&state.pools.main)
        .await
        .expect("direct attempt states");
        let reported_states = body["attemptsByState"]
            .as_object()
            .expect("attemptsByState map");
        assert_eq!(reported_states.len(), direct_attempts.len());
        for (status, count) in &direct_attempts {
            assert_eq!(
                reported_states.get(status),
                Some(&json!(count)),
                "attempt state {status}"
            );
        }
        let direct_total: i64 = direct_attempts.iter().map(|(_, count)| *count).sum();
        assert_eq!(body["attemptsTotal"], json!(direct_total));
        assert_eq!(
            body["volumeByState"].as_object().map(serde_json::Map::len),
            Some(reported_states.len()),
            "volumeByState carries one entry per state"
        );
        let direct_recon: Vec<(String, i64)> = sqlx::query_as(
            "SELECT result::text, count(*)::bigint FROM reconciliation_items
              WHERE created_at >= now()::timestamp - interval '90 days'
              GROUP BY result",
        )
        .fetch_all(&state.pools.main)
        .await
        .expect("direct reconciliation results");
        let recon_total: i64 = direct_recon.iter().map(|(_, count)| *count).sum();
        assert_eq!(body["reconciliationItems"], json!(recon_total));

        assert_eq!(body["period"], "90d");
        assert_eq!(body["currency"], "LYD");
        assert!(body["since"]
            .as_str()
            .is_some_and(|value| value.ends_with('Z')));
        assert!(body["successRate"].is_number());
        assert!(body["grossVolume"].is_string());
        assert!(body["reconciliationMatchRate"].is_string());
        assert!(body["byCurrency"].is_array());
        assert!(body["routeHealth"]["healthy"].is_number());
    }

    #[tokio::test]
    async fn dashboard_empty_currency_slice_is_zeroed() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        // A currency the fixture does not use: the selected slice has no attempts even when the
        // cross-currency `byCurrency` breakdown still lists other currencies.
        let req = request("/internal/admin/stats/overview?period=24h&currency=XTS");
        let body = dashboard::overview(&state, &req).await.expect("overview");
        assert_eq!(body["currency"], "XTS");
        assert_eq!(body["attemptsTotal"], 0);
        assert_eq!(body["attemptsSucceeded"], 0);
        assert_eq!(body["attemptsCounted"], 0);
        assert_eq!(body["successRate"], 0);
        assert_eq!(body["grossVolume"], "0.0000");
        assert_eq!(body["grossVolumeAttempts"], 0);
        assert_eq!(body["attemptsByState"], json!({}));
        assert_eq!(body["volumeByState"], json!({}));
        assert!(body["reconciliationMatchRate"].is_string());
    }

    /// The settings secret carry-over writes all carried fields in one statement and all freshly
    /// sealed fields in another; clears drop the field.
    #[tokio::test]
    async fn setting_secret_carry_over_writes_each_group_once() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let suffix = Uuid::now_v7().simple().to_string();
        let key = format!("test.secret.settings.{suffix}");
        let other = format!("test.secret.settings.{suffix}.other");
        let connection = state.pools.main.acquire().await.expect("connection");
        let mut tx = state.pools.main.begin().await.expect("transaction");
        // Version 1 rows exist for both keys (the secrets table references them).
        for setting_key in [key.as_str(), other.as_str()] {
            sqlx::query(
                "INSERT INTO platform_settings
                   (id, updated_at, key, scope, value_json, version, source, effective_from)
                 VALUES ($1, now(), $2, 'PLATFORM', '{}'::jsonb, 1, 'ADMIN', now())",
            )
            .bind(Uuid::now_v7())
            .bind(setting_key)
            .execute(&mut *tx)
            .await
            .expect("version one setting");
        }
        // Version 1 carries two sealed fields for the key (and one for an unrelated key).
        for (field, key, version) in [
            ("alpha", key.as_str(), 1_i32),
            ("beta", key.as_str(), 1),
            ("gamma", other.as_str(), 1),
        ] {
            sqlx::query(
                "INSERT INTO platform_setting_secrets
                   (id, updated_at, key, scope, version, field, ciphertext)
                 VALUES ($1, now(), $2, 'PLATFORM', $3, $4, $5)",
            )
            .bind(Uuid::now_v7())
            .bind(key)
            .bind(version)
            .bind(field)
            .bind(format!("sealed-{field}"))
            .execute(&mut *tx)
            .await
            .expect("previous secret");
        }
        sqlx::query(
            "INSERT INTO platform_settings
               (id, updated_at, key, scope, value_json, version, source, effective_from)
             VALUES ($1, now(), $2, 'PLATFORM', '{}'::jsonb, 2, 'ADMIN', now())",
        )
        .bind(Uuid::now_v7())
        .bind(&key)
        .execute(&mut *tx)
        .await
        .expect("version two setting");
        let extracted = crate::routes::admin_writes::settings::ExtractedSecrets {
            value_json: serde_json::Map::new(),
            set: [("alpha".to_owned(), "new-alpha".to_owned())]
                .into_iter()
                .collect(),
            clear: vec!["beta".to_owned()],
        };
        let sealer = crate::routes::admin_writes::settings::settings_vault(&state);
        crate::routes::admin_writes::settings::persist_setting_secrets(
            &mut tx,
            &sealer,
            &key,
            "PLATFORM",
            2,
            Some(1),
            &extracted,
        )
        .await
        .expect("persist secrets");
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT field, ciphertext FROM platform_setting_secrets
              WHERE key = $1 AND scope = 'PLATFORM' AND version = 2 ORDER BY field",
        )
        .bind(&key)
        .fetch_all(&mut *tx)
        .await
        .expect("version two secrets");
        // `alpha` is re-sealed, `beta` is cleared, nothing else is carried.
        assert_eq!(
            rows.iter().map(|row| row.0.as_str()).collect::<Vec<_>>(),
            vec!["alpha"]
        );
        assert_ne!(rows[0].1, "new-alpha", "the new value is sealed");
        assert_ne!(rows[0].1, "sealed-alpha", "it is not the old ciphertext");
        tx.rollback().await.expect("rollback");
        drop(connection);
    }

    async fn restore_call(state: &AppState, actor: Uuid, body: serde_json::Value) -> (u16, Value) {
        let bytes = serde_json::to_vec(&body).expect("serialize body");
        let request = ntex::web::test::TestRequest::post()
            .uri("/internal/admin/settings/restore-apply")
            .header("content-type", "application/json")
            .to_http_request();
        let chunk = ntex::util::Bytes::from(bytes);
        let stream = futures_util::stream::once(async move { Ok(chunk) });
        let principal = pg_domain_auth::Principal {
            kind: pg_domain_auth::PrincipalKind::Session,
            user_id: Some(actor.to_string()),
            role: Some("COMPLIANCE".to_owned()),
            merchant_id: None,
            application_id: None,
            authorities: ["settings:write", "settings:read"]
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            scopes: Vec::new(),
            token_id: None,
            token_plane: None,
            session_jti: None,
            session_exp: None,
            session_channel: Some(AuthChannel::Admin),
            app_scope_ids: Vec::new(),
        };
        let response = crate::routes::admin_writes::settings::restore_apply(
            state,
            &request,
            Some(&principal),
            ntex::web::types::Payload(ntex::http::Payload::Stream(Box::pin(stream))),
        )
        .await;
        let status = response.status().as_u16();
        let body = ntex::web::test::read_body(response).await;
        (
            status,
            serde_json::from_slice::<serde_json::Value>(body.as_ref()).unwrap_or_default(),
        )
    }

    /// `POST /settings/restore-apply` resolves all expected versions up front and writes the batch
    /// with one insert; a stale expected version fails the whole restore without writing.
    #[tokio::test]
    async fn restore_apply_versions_every_key_in_one_batch() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let suffix = Uuid::now_v7().simple().to_string();
        let keys = [
            format!("test.restore.settings.{suffix}.a"),
            format!("test.restore.settings.{suffix}.b"),
        ];
        for key in &keys {
            sqlx::query(
                "INSERT INTO platform_settings
                   (id, updated_at, key, scope, value_json, version, source, effective_from)
                 VALUES ($1, now(), $2, 'PLATFORM', '{}'::jsonb, 1, 'ADMIN', now())",
            )
            .bind(Uuid::now_v7())
            .bind(key)
            .execute(&state.pools.main)
            .await
            .expect("version one setting");
        }
        let restore_body = |expected: i64| {
            serde_json::json!({
                "confirm": true,
                "reason": "restore apply test",
                "checklist": [
                    "BACKUP_REVIEWED",
                    "INVALID_ENTRIES_CLEARED",
                    "VERSION_CONFLICTS_REVIEWED",
                    "RESTORE_SCOPE_CONFIRMED"
                ],
                "backup": {
                    "settings": keys.iter().map(|key| serde_json::json!({
                        "key": key,
                        "scope": "PLATFORM",
                        "valueJson": { "restored": true },
                        "expectedCurrentVersion": expected,
                    })).collect::<Vec<_>>()
                }
            })
        };
        // An existing staff user acts as the auditor, so its audit rows keep a real actor and the
        // append-only audit table needs no cleanup.
        let Some(actor) = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM users WHERE merchant_id IS NULL AND status = 'ACTIVE'
              ORDER BY created_at ASC LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .expect("actor lookup") else {
            eprintln!("SKIP: no staff user to act as the auditor");
            return;
        };
        let (status, body) = restore_call(&state, actor, restore_body(1)).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["applied"], 2);
        let stored: Vec<(String, i32, bool)> = sqlx::query_as(
            "SELECT key, version, COALESCE((value_json->>'restored')::boolean, false)
               FROM platform_settings WHERE key = ANY($1) ORDER BY key, version",
        )
        .bind(&keys)
        .fetch_all(&state.pools.main)
        .await
        .expect("restored settings");
        assert_eq!(stored.len(), 4);
        assert!(stored.iter().filter(|row| row.1 == 2).all(|row| row.2));

        // A stale expected version fails the whole restore and writes nothing.
        let (status, body) = restore_call(&state, actor, restore_body(1)).await;
        assert_eq!(status, 409, "{body}");
        assert_eq!(body["code"], "SETTING_VERSION_CONFLICT");
        let versions: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM platform_settings WHERE key = ANY($1)",
        )
        .bind(&keys)
        .fetch_one(&state.pools.main)
        .await
        .expect("version count");
        assert_eq!(versions, 4, "no partial write");

        sqlx::query("DELETE FROM platform_settings WHERE key = ANY($1)")
            .bind(&keys)
            .execute(&state.pools.main)
            .await
            .expect("cleanup settings");
    }

    /// A bulk settings save resolves every key's latest version in one query and writes the batch
    /// with one statement; a second save bumps both keys together.
    #[tokio::test]
    async fn bulk_settings_save_versions_every_key_in_one_batch() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let suffix = Uuid::now_v7().simple().to_string();
        let keys = [
            format!("test.bulk.settings.{suffix}.a"),
            format!("test.bulk.settings.{suffix}.b"),
        ];
        let body = |version_hint: &str| crate::routes::admin_writes::settings::PutSettingsBody {
            settings: keys
                .iter()
                .enumerate()
                .map(
                    |(index, key)| crate::routes::admin_writes::settings::SettingEntry {
                        key: key.clone(),
                        value_json: serde_json::json!({
                            "index": index,
                            "hint": version_hint,
                        })
                        .as_object()
                        .cloned()
                        .unwrap_or_default(),
                        effective_from: None,
                    },
                )
                .collect(),
            checklist: Vec::new(),
            reason: Some("bulk settings test".to_owned()),
        };
        let first =
            crate::routes::admin_writes::settings::settings_transaction(&state, &body("first"))
                .await
                .expect("first save");
        assert_eq!(
            first,
            vec![(keys[0].clone(), 1), (keys[1].clone(), 1)],
            "both keys start at version 1"
        );
        let second =
            crate::routes::admin_writes::settings::settings_transaction(&state, &body("second"))
                .await
                .expect("second save");
        assert_eq!(
            second,
            vec![(keys[0].clone(), 2), (keys[1].clone(), 2)],
            "both keys advance together"
        );
        let stored: Vec<(String, i32, String, String)> = sqlx::query_as(
            "SELECT key, version, source, value_json->>'hint' FROM platform_settings \
              WHERE key = ANY($1) ORDER BY key, version",
        )
        .bind(&keys)
        .fetch_all(&state.pools.main)
        .await
        .expect("stored settings");
        assert_eq!(stored.len(), 4);
        assert!(stored.iter().all(|row| row.2 == "ADMIN"));
        assert_eq!(stored[0].0, keys[0]);
        assert_eq!(stored[0].1, 1);
        assert_eq!(stored[0].3, "first");
        assert_eq!(stored[2].1, 1);
        assert_eq!(stored[3].3, "second");

        sqlx::query("DELETE FROM platform_settings WHERE key = ANY($1)")
            .bind(&keys)
            .execute(&state.pools.main)
            .await
            .expect("cleanup settings");
    }

    #[tokio::test]
    async fn settings_list_masks_secrets_and_summary_counts_versions() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let version = max_communication_version(&state).await + 1;
        sqlx::query(
            "INSERT INTO platform_settings
                (id, updated_at, key, scope, value_json, version, source, effective_from)
             VALUES ($1, now(), 'communication.email', 'PLATFORM',
                     '{\"enabled\": false, \"smtpHost\": \"smtp.test\"}'::jsonb, $2, 'ADMIN', now())",
        )
        .bind(Uuid::new_v4())
        .bind(version)
        .execute(&state.pools.main)
        .await
        .expect("insert setting");
        sqlx::query(
            "INSERT INTO platform_setting_secrets
                (id, updated_at, key, scope, version, field, ciphertext)
             VALUES ($1, now(), 'communication.email', 'PLATFORM', $2, 'smtpPassword', 'sealed')",
        )
        .bind(Uuid::new_v4())
        .bind(version)
        .execute(&state.pools.main)
        .await
        .expect("insert secret");

        let result = settings::list_settings(&state, &request("/internal/admin/settings"))
            .await
            .expect("list settings");
        let row = result["settings"]
            .as_array()
            .expect("settings array")
            .iter()
            .find(|row| row["key"] == "communication.email" && row["version"] == version)
            .expect("inserted setting");
        assert_eq!(row["valueJson"]["smtpPassword"], SECRET_MASK);
        assert_eq!(row["valueJson"]["smtpHost"], "smtp.test");
        // The merged settings statement must mask exactly the sealed fields of this version.
        let direct_fields: Vec<String> = sqlx::query_scalar(
            "SELECT field FROM platform_setting_secrets
              WHERE key = 'communication.email' AND scope = 'PLATFORM' AND version = $1
              ORDER BY field",
        )
        .bind(version)
        .fetch_all(&state.pools.main)
        .await
        .expect("direct secret fields");
        let reported_fields: Vec<String> = row["valueJson"]
            .as_object()
            .map(|object| {
                object
                    .iter()
                    .filter(|(_, value)| value.as_str() == Some(SECRET_MASK))
                    .map(|(key, _)| key.clone())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(reported_fields, direct_fields);
        assert_eq!(direct_fields, vec!["smtpPassword".to_owned()]);
        assert!(result["settings"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty()));

        let summary =
            settings::settings_summary(&state, &request("/internal/admin/settings/summary"))
                .await
                .expect("summary");
        assert!(summary["summary"]["keys"]
            .as_i64()
            .is_some_and(|value| value >= 1));
        assert!(summary["summary"]["versions"]
            .as_i64()
            .is_some_and(|value| value >= 1));
        // The consolidated settings summary must equal the direct counts.
        let direct_keys: i64 =
            sqlx::query_scalar("SELECT count(DISTINCT key)::bigint FROM platform_settings")
                .fetch_one(&state.pools.main)
                .await
                .expect("settings keys");
        assert_eq!(summary["summary"]["keys"], json!(direct_keys));
        let direct_versions: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM platform_settings")
                .fetch_one(&state.pools.main)
                .await
                .expect("settings versions");
        assert_eq!(summary["summary"]["versions"], json!(direct_versions));
        let scope_total: i64 = summary["summary"]["scopes"]
            .as_object()
            .map(|scopes| scopes.values().filter_map(Value::as_i64).sum())
            .unwrap_or(-1);
        assert_eq!(scope_total, direct_versions);

        sqlx::query("DELETE FROM platform_setting_secrets WHERE key = 'communication.email' AND scope = 'PLATFORM' AND version = $1")
            .bind(version)
            .execute(&state.pools.main)
            .await
            .expect("delete secret");
        sqlx::query("DELETE FROM platform_settings WHERE key = 'communication.email' AND scope = 'PLATFORM' AND version = $1")
            .bind(version)
            .execute(&state.pools.main)
            .await
            .expect("delete setting");
    }

    #[tokio::test]
    async fn users_list_and_detail_never_expose_secrets() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let user_id = insert_user(&state, json!(["user:read"])).await;
        let email = format!("{user_id}@admin-system.test");
        // This fixture models an accepted invitation that still awaits activation.
        sqlx::query("UPDATE users SET status = 'INVITED'::\"UserStatus\" WHERE id = $1")
            .bind(user_id)
            .execute(&state.pools.main)
            .await
            .expect("mark invited");

        let list = users::list_users(
            &state,
            &request(&format!(
                "/internal/admin/users?search={email}&pageSize=200"
            )),
        )
        .await
        .expect("list users");
        let row = list["users"]
            .as_array()
            .expect("users array")
            .iter()
            .find(|row| row["id"] == user_id.to_string())
            .expect("inserted user");
        assert_eq!(row["email"], email);
        assert!(row.get("passwordHash").is_none());
        assert!(row.get("mfaSecretCiphertext").is_none());
        assert!(row.get("invitationTokenHash").is_none());
        // The fixture deliberately stores a password hash (and no invitation token) to prove
        // the value is never exposed; the derived booleans still report that state honestly.
        assert_eq!(row["passwordSet"], true);
        assert_eq!(row["invitationAccepted"], true);
        assert_eq!(list["page"], 1);
        assert_eq!(list["pageSize"], 200);

        // The page carries the filtered total; an out-of-range page has no rows and falls back
        // to the count statement.
        let wide = users::list_users(&state, &request("/internal/admin/users?page=1&pageSize=25"))
            .await
            .expect("wide user list");
        let direct_users: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM users")
            .fetch_one(&state.pools.main)
            .await
            .expect("direct users");
        assert!(direct_users >= 1, "the scratch database seeds staff users");
        assert_eq!(wide["total"], json!(direct_users));
        assert_eq!(wide["users"].as_array().map(Vec::len), Some(25));
        let beyond = users::list_users(
            &state,
            &request("/internal/admin/users?page=100000&pageSize=25"),
        )
        .await
        .expect("user list beyond the end");
        assert_eq!(beyond["total"], json!(direct_users));
        assert_eq!(beyond["users"].as_array().map(Vec::len), Some(0));

        let detail_principal = staff_principal(&["user:read", "security:read"]);
        let detail = users::user_detail(
            &state,
            &request(&format!("/internal/admin/users/{user_id}")),
            Some(&detail_principal),
        )
        .await
        .expect("detail");
        assert_eq!(detail["user"]["id"], user_id.to_string());
        assert!(detail["user"].get("passwordHash").is_none());
        assert!(detail["user"].get("mfaSecretCiphertext").is_none());
        assert!(detail["user"].get("invitationTokenHash").is_none());
        assert!(detail["user"]["academyProgressJson"]
            .get("_server")
            .is_none());
        assert!(detail["approvalHistory"].is_array());
        assert!(detail["auditTrail"].is_array());
        assert!(detail["auditSubjectTrail"].is_array());
        assert!(detail["authenticationEvents"].is_array());
        assert_eq!(detail["capabilities"]["viewSecurity"], true);
        assert_eq!(detail["user"]["passwordSet"], true);
        assert_eq!(detail["user"]["invitationAccepted"], true);

        // The batch enrichment used by the list must match the single-user enrichment used by the
        // detail. Assign a real role so assignedRoles/provenance are not trivially empty.
        if let Ok(Some(role_id)) = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM access_roles WHERE status = 'ACTIVE' ORDER BY is_system DESC, lower(name) LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        {
            sqlx::query(
                "INSERT INTO user_access_roles (user_id, role_id, assigned_at)
                 VALUES ($1, $2, now()) ON CONFLICT DO NOTHING",
            )
            .bind(user_id)
            .bind(role_id)
            .execute(&state.pools.main)
            .await
            .expect("assign role");
        }
        let list = users::list_users(
            &state,
            &request(&format!(
                "/internal/admin/users?search={email}&pageSize=200"
            )),
        )
        .await
        .expect("list users after role assignment");
        let row = list["users"]
            .as_array()
            .expect("users array")
            .iter()
            .find(|row| row["id"] == user_id.to_string())
            .expect("inserted user");
        let detail = users::user_detail(
            &state,
            &request(&format!("/internal/admin/users/{user_id}")),
            Some(&detail_principal),
        )
        .await
        .expect("detail after role assignment");
        for key in [
            "assignedRoles",
            "directAuthorities",
            "deniedAuthorities",
            "effectiveAuthorities",
            "authorityProvenance",
            "sodWarnings",
            "version",
        ] {
            assert_eq!(
                row[key], detail["user"][key],
                "list and detail enrichment must agree on {key}"
            );
        }

        // Invitation acceptance persists the password and clears the token while the status
        // remains INVITED until a different security administrator approves activation.
        sqlx::query(
            "UPDATE users SET password_hash = 'accepted-hash', invitation_token_hash = NULL,
                    invitation_expires_at = NULL WHERE id = $1",
        )
        .bind(user_id)
        .execute(&state.pools.main)
        .await
        .expect("mark invitation accepted");
        let accepted = users::user_detail(
            &state,
            &request(&format!("/internal/admin/users/{user_id}")),
            Some(&detail_principal),
        )
        .await
        .expect("accepted detail");
        assert_eq!(accepted["user"]["passwordSet"], true);
        assert_eq!(accepted["user"]["invitationAccepted"], true);
        assert_eq!(accepted["user"]["status"], "INVITED");
        let summary = users::users_summary(&state, &request("/internal/admin/users/summary"))
            .await
            .expect("summary");
        assert!(summary["summary"]["activationPending"]
            .as_i64()
            .is_some_and(|value| value >= 1));

        let read_only_principal = staff_principal(&["user:read"]);
        let read_only = users::user_detail(
            &state,
            &request(&format!("/internal/admin/users/{user_id}")),
            Some(&read_only_principal),
        )
        .await
        .expect("read-only detail");
        assert_eq!(read_only["capabilities"]["viewSecurity"], false);
        assert_eq!(read_only["auditTrail"].as_array().map(Vec::len), Some(0));
        assert_eq!(
            read_only["auditSubjectTrail"].as_array().map(Vec::len),
            Some(0)
        );
        assert_eq!(
            read_only["authenticationEvents"].as_array().map(Vec::len),
            Some(0)
        );
        assert!(read_only["user"].get("sessionsInvalidBefore").is_none());

        let unknown = users::user_detail(
            &state,
            &request(&format!("/internal/admin/users/{}", Uuid::new_v4())),
            Some(&detail_principal),
        )
        .await
        .expect_err("unknown user");
        assert_eq!(unknown.status, 404);
        assert_eq!(unknown.code, "USER_NOT_FOUND");

        delete_user(&state, user_id).await;
    }

    #[tokio::test]
    async fn object_storage_summary_lists_and_404() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let summary = storage::summary(&state, &request("/internal/admin/object-storage/summary"))
            .await
            .expect("summary");
        assert!(summary["health"]["ok"].is_boolean());
        assert!(summary["health"]["mode"].is_string());
        assert!(summary["health"]["rootDirOrUrl"].is_string());
        assert!(summary["health"]["freeBytes"].is_number());
        assert!(summary["health"]["latencyMs"].is_number());
        assert!(summary["activeKekVersion"]
            .as_i64()
            .is_some_and(|value| value >= 1));
        assert!(summary["totalObjects"].as_i64().is_some());
        assert!(summary["countsByStatus"].is_object());
        assert!(summary["bytesByNamespace"].is_object());

        let objects = storage::objects(
            &state,
            &request("/internal/admin/object-storage/objects?page=1&pageSize=1"),
        )
        .await
        .expect("objects");
        assert_eq!(objects["page"], 1);
        assert_eq!(objects["pageSize"], 1);
        assert!(objects["objects"].is_array());
        assert!(objects["total"].as_i64().is_some());
        // A normal page takes the total from the page window (`count(*) OVER ()`); an
        // out-of-range page has no rows and falls back to the count statement.
        let direct_objects: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM storage_objects")
                .fetch_one(&state.pools.main)
                .await
                .expect("direct object count");
        assert_eq!(objects["total"], json!(direct_objects));
        let beyond = storage::objects(
            &state,
            &request("/internal/admin/object-storage/objects?page=100000&pageSize=1"),
        )
        .await
        .expect("objects beyond the end");
        assert_eq!(beyond["objects"].as_array().map(Vec::len), Some(0));
        assert_eq!(beyond["total"], json!(direct_objects));
        // A keyset page counts the remaining rows in its window, so it keeps the count statement
        // and still reports the filtered total.
        if let Some(cursor) = objects["nextCursor"].as_str() {
            let next = storage::objects(
                &state,
                &request(&format!(
                    "/internal/admin/object-storage/objects?pageSize=1&cursor={cursor}"
                )),
            )
            .await
            .expect("objects with cursor");
            assert_eq!(next["page"], 1);
            assert_eq!(next["total"], json!(direct_objects));
        }

        // A bad sort key is refused by the strict query schema.
        let invalid = storage::objects(
            &state,
            &request("/internal/admin/object-storage/objects?sortKey=DROP%20TABLE"),
        )
        .await
        .expect_err("invalid sort");
        assert_eq!(invalid.status, 400);
        assert_eq!(invalid.code, "INVALID_BODY");

        let missing = storage::object_detail(
            &state,
            &request(&format!(
                "/internal/admin/object-storage/objects/{}",
                Uuid::new_v4()
            )),
        )
        .await
        .expect_err("missing object");
        assert_eq!(missing.status, 404);
        assert_eq!(missing.code, "STORAGE_OBJECT_NOT_FOUND");

        let logs = storage::access_logs(
            &state,
            &request("/internal/admin/object-storage/access-logs?page=1&pageSize=5"),
        )
        .await
        .expect("access logs");
        assert!(logs["accessLogs"].is_array());
        assert_eq!(logs["pageSize"], 5);
        // A normal page takes the total from the page window; an out-of-range page and a
        // keyset page keep the count statement and report the same filtered total.
        let direct_logs: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM storage_object_access_logs")
                .fetch_one(&state.pools.main)
                .await
                .expect("direct access-log count");
        assert!(direct_logs >= 1, "the scratch database seeds access logs");
        assert_eq!(logs["total"], json!(direct_logs));
        let beyond = storage::access_logs(
            &state,
            &request("/internal/admin/object-storage/access-logs?page=100000&pageSize=5"),
        )
        .await
        .expect("access logs beyond the end");
        assert_eq!(beyond["accessLogs"].as_array().map(Vec::len), Some(0));
        assert_eq!(beyond["total"], json!(direct_logs));
        if let Some(cursor) = logs["nextCursor"].as_str() {
            let next = storage::access_logs(
                &state,
                &request(&format!(
                    "/internal/admin/object-storage/access-logs?pageSize=5&cursor={cursor}"
                )),
            )
            .await
            .expect("access logs with cursor");
            assert_eq!(next["total"], json!(direct_logs));
        }
    }

    #[tokio::test]
    async fn object_detail_locks_and_logs_match_direct_sql() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some(id): Option<Uuid> = sqlx::query_scalar(
            "SELECT object_id FROM storage_object_locks
             INTERSECT SELECT object_id FROM storage_object_access_logs LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .expect("shared storage object") else {
            return;
        };
        let body = storage::object_detail(
            &state,
            &request(&format!("/internal/admin/object-storage/objects/{id}")),
        )
        .await
        .expect("object detail");
        assert_eq!(body["object"]["id"].as_str(), Some(id.to_string().as_str()));
        let direct_locks: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM storage_object_locks WHERE object_id = $1
              ORDER BY acquired_at DESC, id DESC",
        )
        .bind(id)
        .fetch_all(&state.pools.main)
        .await
        .expect("direct locks");
        let direct_logs: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM storage_object_access_logs WHERE object_id = $1
              ORDER BY occurred_at DESC, id DESC LIMIT 50",
        )
        .bind(id)
        .fetch_all(&state.pools.main)
        .await
        .expect("direct logs");
        let reported_locks: Vec<String> = body["locks"]
            .as_array()
            .expect("locks array")
            .iter()
            .map(|entry| entry["id"].as_str().unwrap_or_default().to_owned())
            .collect();
        let reported_logs: Vec<String> = body["accessLogs"]
            .as_array()
            .expect("access logs array")
            .iter()
            .map(|entry| entry["id"].as_str().unwrap_or_default().to_owned())
            .collect();
        assert!(!reported_locks.is_empty(), "the object carries locks");
        assert!(!reported_logs.is_empty(), "the object carries access logs");
        assert_eq!(
            reported_locks,
            direct_locks
                .iter()
                .map(uuid::Uuid::to_string)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            reported_logs,
            direct_logs
                .iter()
                .map(uuid::Uuid::to_string)
                .collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn system_lists_return_the_list_envelope() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        for (path, key) in [
            ("/internal/admin/system/jobs?pageSize=5", "jobs"),
            ("/internal/admin/system/outbox?pageSize=5", "outbox"),
            (
                "/internal/admin/system/audit-outbox?pageSize=5",
                "auditOutbox",
            ),
            (
                "/internal/admin/system/notifications?status=ALL&pageSize=5",
                "notifications",
            ),
            (
                "/internal/admin/settings/notification-templates?pageSize=5",
                "templates",
            ),
        ] {
            let req = request(path);
            let body = match key {
                "jobs" => system::jobs(&state, &req).await,
                "outbox" => system::outbox(&state, &req).await,
                "auditOutbox" => system::audit_outbox(&state, &req).await,
                "notifications" => system::notifications(&state, &req).await,
                _ => system::notification_templates(&state, &req).await,
            }
            .unwrap_or_else(|error| panic!("{path}: {error:?}"));
            assert!(body.get(key).and_then(Value::as_array).is_some(), "{path}");
            assert!(body["total"].as_i64().is_some(), "{path}");
            assert_eq!(body["page"], 1, "{path}");
            assert_eq!(body["pageSize"], 5, "{path}");
        }
        let summary_module = system::jobs_outbox_summary(
            &state,
            &request("/internal/admin/system/jobs-outbox/summary"),
        )
        .await
        .expect("summary");
        assert!(summary_module["jobs24h"].is_object());
        assert!(summary_module["ledger"]["shards"].is_number());
        // The consolidated scalar query must return exactly what the individual counts say.
        let direct_unpublished: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE processed_at IS NULL",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("unpublished");
        assert_eq!(summary_module["unpublishedOutbox"], direct_unpublished);
        let direct_audit: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_outbox WHERE shipped_at IS NULL",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("audit queued");
        assert_eq!(summary_module["auditOutboxQueued"], direct_audit);
        let direct_failed: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM notifications WHERE status = 'FAILED'",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("failed notifications");
        assert_eq!(summary_module["failedNotifications"], direct_failed);
        // The ledger block reads the shard aggregates and the last scaling in one statement.
        let (direct_shards, direct_failed_shards): (i64, i64) = sqlx::query_as(
            "SELECT COUNT(*)::bigint,
                    COUNT(*) FILTER (WHERE c.status <> 'OK')::bigint
               FROM gl_account_shards s
               LEFT JOIN gl_shard_checkpoints c
                 ON c.gl_account_id = s.gl_account_id AND c.shard_id = s.shard_id",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("direct shard aggregates");
        assert_eq!(summary_module["ledger"]["shards"], json!(direct_shards));
        assert_eq!(
            summary_module["ledger"]["failedShards"],
            json!(direct_failed_shards)
        );
        for (key, state_name) in [
            ("queued", "QUEUED"),
            ("running", "RUNNING"),
            ("succeeded", "SUCCEEDED"),
            ("failed", "FAILED"),
        ] {
            let direct: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM background_jobs
                  WHERE created_at >= now() - interval '24 hours' AND state::text = $1",
            )
            .bind(state_name)
            .fetch_one(&state.pools.main)
            .await
            .expect("job count");
            assert_eq!(
                summary_module["jobs24h"][key], direct,
                "jobs24h.{key} must match the direct count"
            );
        }
    }

    #[tokio::test]
    async fn dynamic_detail_routes_dispatch_through_the_router() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let user_id = insert_user(&state, json!(["user:read", "merchant:read"])).await;
        let now = Utc::now();
        let token = mint_admin_session(user_id, &["user:read", "merchant:read"], now);

        let detail = call(
            &state,
            &format!("/internal/admin/users/{user_id}"),
            Some(&token),
        )
        .await;
        assert_eq!(detail.status, 200);
        assert_eq!(detail.body["user"]["id"], user_id.to_string());

        let summary = call(&state, "/internal/admin/users/summary", Some(&token)).await;
        assert_eq!(summary.status, 200);
        assert!(summary.body["summary"]["total"].is_number());
        // The grouped staff-user summary must equal the direct counts.
        let direct_users: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM users WHERE merchant_id IS NULL")
                .fetch_one(&state.pools.main)
                .await
                .expect("staff users");
        assert_eq!(summary.body["summary"]["total"], json!(direct_users));
        let role_total: i64 = summary.body["summary"]["byRole"]
            .as_object()
            .map(|roles| roles.values().filter_map(Value::as_i64).sum())
            .unwrap_or(-1);
        assert_eq!(role_total, direct_users);
        let status_total: i64 = summary.body["summary"]["byStatus"]
            .as_object()
            .map(|statuses| statuses.values().filter_map(Value::as_i64).sum())
            .unwrap_or(-1);
        assert_eq!(status_total, direct_users);
        let direct_makers: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM users WHERE merchant_id IS NULL AND is_maker",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("makers");
        assert_eq!(summary.body["summary"]["makers"], json!(direct_makers));
        let direct_four_eyes: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM users
              WHERE merchant_id IS NULL AND is_maker AND is_checker",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("four eyes");
        assert_eq!(summary.body["summary"]["fourEyes"], json!(direct_four_eyes));

        let merchants = call(&state, "/internal/admin/options/merchants", Some(&token)).await;
        assert_eq!(merchants.status, 200);
        assert!(merchants.body["items"].is_array());

        let storage_denied = call(
            &state,
            "/internal/admin/object-storage/summary",
            Some(&token),
        )
        .await;
        assert_eq!(storage_denied.status, 403);
        assert_eq!(storage_denied.body["code"], "AUTHORITY_REQUIRED");

        let storage_user = insert_user(&state, json!(["system:storage:read"])).await;
        let storage_token = mint_admin_session(storage_user, &["system:storage:read"], now);
        let storage_summary = call(
            &state,
            "/internal/admin/object-storage/summary",
            Some(&storage_token),
        )
        .await;
        assert_eq!(storage_summary.status, 200);
        assert!(storage_summary.body["health"]["ok"].is_boolean());
        let missing = call(
            &state,
            &format!("/internal/admin/object-storage/objects/{}", Uuid::new_v4()),
            Some(&storage_token),
        )
        .await;
        assert_eq!(missing.status, 404);
        assert_eq!(missing.body["code"], "STORAGE_OBJECT_NOT_FOUND");

        delete_user(&state, user_id).await;
        delete_user(&state, storage_user).await;
    }

    #[tokio::test]
    async fn authority_rejection_and_unknown_option() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let unauthenticated = call(&state, "/internal/admin/settings", None).await;
        assert_eq!(unauthenticated.status, 401);
        assert_eq!(unauthenticated.body["code"], "AUTH_REQUIRED");

        let user_id = insert_user(&state, json!(["merchant:read"])).await;
        let now = Utc::now();
        let token = mint_admin_session(user_id, &["merchant:read"], now);
        let forbidden = call(&state, "/internal/admin/settings", Some(&token)).await;
        assert_eq!(forbidden.status, 403);
        assert_eq!(forbidden.body["code"], "AUTHORITY_REQUIRED");

        let forbidden_users = call(&state, "/internal/admin/users", Some(&token)).await;
        assert_eq!(forbidden_users.status, 403);
        assert_eq!(forbidden_users.body["code"], "AUTHORITY_REQUIRED");

        let principal = staff_principal(&["merchant:read"]);
        let error = users::options(
            &state,
            &request("/internal/admin/options/bogus"),
            Some(&principal),
        )
        .await
        .expect_err("unknown kind");
        assert_eq!(error.status, 400);
        assert_eq!(error.code, "UNKNOWN_OPTION_KIND");

        let users_denied = users::options(
            &state,
            &request("/internal/admin/options/users"),
            Some(&principal),
        )
        .await
        .expect_err("users need user:read");
        assert_eq!(users_denied.status, 403);
        assert_eq!(users_denied.code, "AUTHORITY_REQUIRED");

        let allowed_principal = staff_principal(&["user:read"]);
        let users = users::options(
            &state,
            &request("/internal/admin/options/users"),
            Some(&allowed_principal),
        )
        .await
        .expect("user options");
        assert!(users["items"].is_array());
        assert_eq!(
            users["total"],
            users["items"].as_array().map_or(0, Vec::len)
        );

        let bad_uuid_principal = staff_principal(&["user:read"]);
        let bad_uuid = users::user_detail(
            &state,
            &request("/internal/admin/users/not-a-uuid"),
            Some(&bad_uuid_principal),
        )
        .await
        .expect_err("invalid uuid");
        assert_eq!(bad_uuid.status, 400);
        assert_eq!(bad_uuid.code, "INVALID_BODY");

        delete_user(&state, user_id).await;
    }

    #[tokio::test]
    async fn recent_activity_clamps_the_limit() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let body = dashboard::recent_activity(
            &state,
            &request("/internal/admin/stats/recent-activity?limit=500"),
        )
        .await
        .expect("recent activity");
        let rows = body["recentActivity"].as_array().expect("array");
        assert!(rows.len() <= 20);
        if let Some(row) = rows.first() {
            for key in [
                "id",
                "createdAt",
                "actorEmail",
                "role",
                "action",
                "entityType",
                "entityId",
                "approvalRequestId",
            ] {
                assert!(row.get(key).is_some(), "missing {key}");
            }
        }
    }
    #[tokio::test]
    async fn storage_summary_matches_direct_counts() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let body =
            super::storage::summary(&state, &request("/internal/admin/object-storage/summary"))
                .await
                .expect("storage summary");
        let total_objects: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM storage_objects")
            .fetch_one(&state.pools.main)
            .await
            .expect("total objects");
        assert_eq!(body["totalObjects"], json!(total_objects));
        let active_locks: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM storage_object_locks WHERE released_at IS NULL",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("active locks");
        assert_eq!(body["activeLocksCount"], json!(active_locks));
        let legal_holds: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM storage_objects WHERE legal_hold")
                .fetch_one(&state.pools.main)
                .await
                .expect("legal holds");
        assert_eq!(body["legalHoldCount"], json!(legal_holds));
        let quarantine: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM storage_objects
              WHERE status = 'QUARANTINE_PENDING_AV'",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("quarantine backlog");
        assert_eq!(body["quarantinePendingCount"], json!(quarantine));
        let statuses = body["countsByStatus"].as_object().expect("status counts");
        let status_total: i64 = statuses.values().filter_map(Value::as_i64).sum();
        assert_eq!(status_total, total_objects);
        let namespaces = body["bytesByNamespace"]
            .as_object()
            .expect("namespace counts");
        let namespace_total: i64 = namespaces
            .values()
            .filter_map(|entry| entry["objects"].as_i64())
            .sum();
        assert_eq!(namespace_total, total_objects);
        // Each merged namespace bucket must match its direct object count and byte sum, and each
        // status bucket its direct group count.
        let direct_namespaces: Vec<(String, i64, i64)> = sqlx::query_as(
            "SELECT namespace::text, count(*)::bigint, COALESCE(sum(byte_size), 0)::bigint
               FROM storage_objects GROUP BY namespace",
        )
        .fetch_all(&state.pools.main)
        .await
        .expect("direct namespaces");
        for (namespace, objects, bytes) in &direct_namespaces {
            let entry = namespaces
                .get(namespace.as_str())
                .expect("namespace bucket");
            assert_eq!(entry["objects"], json!(objects));
            assert_eq!(entry["bytes"].as_str(), Some(bytes.to_string().as_str()));
        }
        let direct_statuses: Vec<(String, i64)> = sqlx::query_as(
            "SELECT status::text, count(*)::bigint FROM storage_objects GROUP BY status",
        )
        .fetch_all(&state.pools.main)
        .await
        .expect("direct storage statuses");
        for (status, count) in &direct_statuses {
            assert_eq!(statuses[status.as_str()], json!(count));
        }
    }
    #[tokio::test]
    async fn checkout_support_summary_reads_the_latest_version_only() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let base: i32 = sqlx::query_scalar(
            "SELECT COALESCE(max(version), 0)::int FROM platform_settings
              WHERE key = 'checkout.support_config'",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("latest support version");
        let first = base + 1;
        let second = base + 2;
        for (version, future) in [(first, false), (second, true)] {
            let effective = if future {
                "now() + interval '1 day'"
            } else {
                "now()"
            };
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "INSERT INTO platform_settings
                   (id, updated_at, key, scope, value_json, version, source, effective_from)
                 VALUES ($1, now(), 'checkout.support_config', 'PLATFORM', $2::jsonb, $3,
                         'ADMIN', {effective})"
            )))
            .bind(Uuid::new_v4())
            .bind(json!({
                "enabled": true,
                "faq_items": [
                    { "question": "How do I pay?", "answer": "Use the link." },
                    { "question": "Is it secure?", "answer": "Yes." }
                ],
                "support_phone": "+218910000000"
            }))
            .bind(version)
            .execute(&state.pools.main)
            .await
            .expect("insert support setting");
        }
        let user = insert_user(&state, json!(["settings:read"])).await;
        let now = Utc::now();
        let token = mint_admin_session(user, &["settings:read"], now);
        let response = call(
            &state,
            "/internal/admin/settings/checkout-support/summary",
            Some(&token),
        )
        .await;
        assert_eq!(response.status, 200, "{}", response.body);
        let summary = &response.body["summary"];
        let direct_versions: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM platform_settings
              WHERE key = 'checkout.support_config'",
        )
        .fetch_one(&state.pools.main)
        .await
        .expect("support versions");
        assert_eq!(summary["versions"], json!(direct_versions));
        assert_eq!(summary["currentVersion"], json!(second));
        assert_eq!(summary["faqItems"], json!(2));
        assert_eq!(summary["enabled"], json!(true));
        assert_eq!(summary["futureEffective"], json!(true));
        assert!(summary["effectiveFrom"].is_string());
        assert!(summary["updatedAt"].is_string());
        let channels = summary["channels"].as_array().expect("channels");
        assert!(channels
            .iter()
            .any(|channel| channel.as_str() == Some("support_phone")));

        for version in [first, second] {
            sqlx::query(
                "DELETE FROM platform_settings
                  WHERE key = 'checkout.support_config' AND scope = 'PLATFORM' AND version = $1",
            )
            .bind(version)
            .execute(&state.pools.main)
            .await
            .expect("delete support setting");
        }
        delete_user(&state, user).await;
    }

    #[tokio::test]
    async fn user_detail_audit_trails_match_direct_sql() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some(user_id): Option<Uuid> = sqlx::query_scalar(
            "SELECT al.actor_id FROM audit_log al
              WHERE al.actor_id IS NOT NULL
                AND EXISTS(SELECT 1 FROM audit_log x
                            WHERE x.entity_type = 'USER' AND x.entity_id = al.actor_id::text)
              LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .expect("audited user") else {
            return;
        };
        let principal = staff_principal(&["user:read", "security:read"]);
        let detail = users::user_detail(
            &state,
            &request(&format!("/internal/admin/users/{user_id}")),
            Some(&principal),
        )
        .await
        .expect("user detail");
        let direct_actor: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM audit_log WHERE actor_id = $1
              ORDER BY created_at DESC, id DESC LIMIT 50",
        )
        .bind(user_id)
        .fetch_all(&state.pools.main)
        .await
        .expect("direct actor audit");
        let direct_subject: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM audit_log WHERE entity_type = 'USER' AND entity_id = $1
              ORDER BY created_at DESC, id DESC LIMIT 50",
        )
        .bind(user_id.to_string())
        .fetch_all(&state.pools.main)
        .await
        .expect("direct subject audit");
        let ids = |key: &str| -> Vec<String> {
            detail[key]
                .as_array()
                .expect("audit trail array")
                .iter()
                .map(|entry| entry["id"].as_str().unwrap_or_default().to_owned())
                .collect()
        };
        assert!(!direct_actor.is_empty() && !direct_subject.is_empty());
        assert_eq!(
            ids("auditTrail"),
            direct_actor.iter().map(Uuid::to_string).collect::<Vec<_>>()
        );
        assert_eq!(
            ids("auditSubjectTrail"),
            direct_subject
                .iter()
                .map(Uuid::to_string)
                .collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn user_detail_approval_history_and_pending_match_direct_sql() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some(user_id): Option<Uuid> = sqlx::query_scalar(
            "SELECT maker_user_id FROM approval_requests
              WHERE maker_user_id IS NOT NULL LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .expect("approval maker") else {
            return;
        };
        let principal = staff_principal(&["user:read", "approval:read"]);
        let detail = users::user_detail(
            &state,
            &request(&format!("/internal/admin/users/{user_id}")),
            Some(&principal),
        )
        .await
        .expect("user detail");
        let direct_history: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM approval_requests
              WHERE maker_user_id = $1 OR checker_user_id = $1
              ORDER BY created_at DESC, id DESC LIMIT 25",
        )
        .bind(user_id)
        .fetch_all(&state.pools.main)
        .await
        .expect("direct approval history");
        let reported_history: Vec<String> = detail["approvalHistory"]
            .as_array()
            .expect("approval history array")
            .iter()
            .map(|entry| entry["id"].as_str().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(
            reported_history,
            direct_history
                .iter()
                .map(Uuid::to_string)
                .collect::<Vec<_>>()
        );
        let direct_pending: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM approval_requests
              WHERE subject_type = 'USER' AND subject_id = $1
                AND state IN ('PENDING_REVIEW', 'DRAFT')
              ORDER BY created_at DESC, id DESC LIMIT 1",
        )
        .bind(user_id.to_string())
        .fetch_optional(&state.pools.main)
        .await
        .expect("direct pending approval");
        assert_eq!(
            detail["pendingApproval"]["id"].as_str(),
            direct_pending.map(|id| id.to_string()).as_deref()
        );

        // Without approval access both approval sections stay empty for the same user.
        let reader = staff_principal(&["user:read"]);
        let restricted = users::user_detail(
            &state,
            &request(&format!("/internal/admin/users/{user_id}")),
            Some(&reader),
        )
        .await
        .expect("restricted user detail");
        assert_eq!(
            restricted["approvalHistory"]
                .as_array()
                .map(Vec::len)
                .unwrap_or(1),
            0
        );
        assert_eq!(restricted["pendingApproval"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn dashboard_attempt_buckets_match_direct_sql_for_a_fixture_attempt() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let outcome = crate::routes::admin_commerce::test_support::with_fixture(
            "dashboard-buckets",
            |pool, fixture| async move {
                let body = dashboard::overview(
                    &state,
                    &request("/internal/admin/stats/overview?period=90d&currency=LYD"),
                )
                .await
                .map_err(|error| format!("overview: {} {}", error.status, error.code))?;
                let fixture_status: String =
                    sqlx::query_scalar("SELECT status::text FROM payment_attempts WHERE id = $1")
                        .bind(fixture.attempt)
                        .fetch_one(&pool)
                        .await
                        .map_err(|error| format!("fixture status: {error}"))?;
                let (direct_count, direct_charged): (i64, String) = sqlx::query_as(
                    "SELECT count(*)::bigint, COALESCE(sum(total_charged_amount), 0)::text
                       FROM payment_attempts
                      WHERE created_at >= now()::timestamp - interval '90 days'
                        AND status::text = $1",
                )
                .bind(&fixture_status)
                .fetch_one(&pool)
                .await
                .map_err(|error| format!("direct bucket: {error}"))?;
                let reported = body["attemptsByState"]
                    .get(&fixture_status)
                    .and_then(Value::as_i64);
                if reported != Some(direct_count) {
                    return Err(format!(
                        "state {fixture_status}: reported {reported:?}, direct {direct_count}"
                    ));
                }
                let volume = body["volumeByState"]
                    .get(&fixture_status)
                    .and_then(Value::as_str)
                    .ok_or("volumeByState entry")?;
                let expected: Vec<&str> = direct_charged.split('.').collect();
                let expected =
                    format!("{}.{}", expected[0], expected.get(1).copied().unwrap_or(""));
                if volume != expected {
                    return Err(format!("volume {volume} vs direct {direct_charged}"));
                }
                let total = body["attemptsTotal"].as_i64().unwrap_or(-1);
                if total < direct_count {
                    return Err(format!("attemptsTotal {total} < bucket {direct_count}"));
                }
                Ok(())
            },
        )
        .await;
        if let Err(error) = outcome {
            panic!("{error}");
        }
    }

    #[tokio::test]
    async fn communication_status_reads_the_sealed_password_with_the_settings() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let version = max_communication_version(&state).await + 1;
        sqlx::query(
            "INSERT INTO platform_settings
                (id, updated_at, key, scope, value_json, version, source, effective_from)
             VALUES ($1, now(), 'communication.email', 'PLATFORM',
                     '{\"enabled\": true, \"smtpHost\": \"smtp.test\",
                       \"fromEmail\": \"ops@example.test\",
                       \"smtpUsername\": \"ops\"}'::jsonb, $2, 'ADMIN', now())",
        )
        .bind(Uuid::new_v4())
        .bind(version)
        .execute(&state.pools.main)
        .await
        .expect("insert communication setting");
        sqlx::query(
            "INSERT INTO platform_setting_secrets
                (id, updated_at, key, scope, version, field, ciphertext)
             VALUES ($1, now(), 'communication.email', 'PLATFORM', $2, 'smtpPassword', 'sealed')",
        )
        .bind(Uuid::new_v4())
        .bind(version)
        .execute(&state.pools.main)
        .await
        .expect("insert communication secret");

        let body = settings::communication_status(
            &state,
            &request("/internal/admin/settings/communication/status"),
        )
        .await
        .expect("communication status");
        let configuration = &body["configuration"]["email"];
        assert_eq!(configuration["smtpPassword"], SECRET_MASK);
        assert_eq!(configuration["smtpHost"], "smtp.test");
        assert_eq!(configuration["source"], "ADMIN");
        let missing = body["status"]["email"]["missingFields"]
            .as_array()
            .expect("missing fields");
        assert!(
            !missing.iter().any(|field| field == "smtpPassword"),
            "a sealed password satisfies the field"
        );
        // The merged rows statement must report exactly the sealed fields of this version.
        let direct_fields: Vec<String> = sqlx::query_scalar(
            "SELECT field FROM platform_setting_secrets
              WHERE key = 'communication.email' AND scope = 'PLATFORM' AND version = $1
              ORDER BY field",
        )
        .bind(version)
        .fetch_all(&state.pools.main)
        .await
        .expect("direct communication secret fields");
        assert_eq!(direct_fields, vec!["smtpPassword".to_owned()]);
        assert_eq!(configuration["smtpPassword"].as_str(), Some(SECRET_MASK));

        sqlx::query("DELETE FROM platform_setting_secrets WHERE key = 'communication.email' AND scope = 'PLATFORM' AND version = $1")
            .bind(version)
            .execute(&state.pools.main)
            .await
            .expect("delete communication secret");
        sqlx::query("DELETE FROM platform_settings WHERE key = 'communication.email' AND scope = 'PLATFORM' AND version = $1")
            .bind(version)
            .execute(&state.pools.main)
            .await
            .expect("delete communication setting");
    }

    #[tokio::test]
    async fn ledger_automation_stats_read_the_last_scaling_with_the_shards() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let Some((account_id, shard_count)): Option<(Uuid, i16)> = sqlx::query_as(
            "SELECT id, shard_count FROM gl_accounts
              WHERE shard_scaled_at IS NULL
              ORDER BY id LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .expect("unscaled account") else {
            return;
        };
        sqlx::query("UPDATE gl_accounts SET shard_scaled_at = now() WHERE id = $1")
            .bind(account_id)
            .execute(&state.pools.main)
            .await
            .expect("stamp shard_scaled_at");
        let summary = system::jobs_outbox_summary(
            &state,
            &request("/internal/admin/system/jobs-outbox/summary"),
        )
        .await;
        sqlx::query("UPDATE gl_accounts SET shard_scaled_at = NULL WHERE id = $1")
            .bind(account_id)
            .execute(&state.pools.main)
            .await
            .expect("restore shard_scaled_at");
        let summary = summary.expect("summary");
        let scaling = &summary["ledger"]["lastScaling"];
        assert_eq!(scaling["glAccountId"], json!(account_id));
        assert_eq!(scaling["shardCount"], json!(shard_count));
        assert!(scaling["at"]
            .as_str()
            .is_some_and(|value| value.ends_with('Z')));
        let direct: Option<(Uuid, i16)> = sqlx::query_as(
            "SELECT id, shard_count FROM gl_accounts
              WHERE shard_scaled_at IS NOT NULL
              ORDER BY shard_scaled_at DESC LIMIT 1",
        )
        .fetch_optional(&state.pools.main)
        .await
        .expect("direct last scaling");
        assert_eq!(direct, None, "the stamped account was restored");
        let (shards,): (i64,) = sqlx::query_as("SELECT COUNT(*)::bigint FROM gl_account_shards")
            .fetch_one(&state.pools.main)
            .await
            .expect("direct shards");
        assert_eq!(summary["ledger"]["shards"], json!(shards));
        // After the restore the last scaling is absent again.
        let after = system::jobs_outbox_summary(
            &state,
            &request("/internal/admin/system/jobs-outbox/summary"),
        )
        .await
        .expect("summary after restore");
        assert_eq!(after["ledger"]["lastScaling"], Value::Null);
    }

    #[tokio::test]
    async fn audit_outbox_list_reads_total_with_the_page() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        let wide = system::audit_outbox(
            &state,
            &request("/internal/admin/system/audit-outbox?page=1&pageSize=5"),
        )
        .await
        .expect("audit outbox page");
        let direct: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM audit_outbox")
            .fetch_one(&state.pools.main)
            .await
            .expect("direct audit outbox count");
        assert_eq!(wide["total"], json!(direct));
        assert_eq!(
            wide["auditOutbox"].as_array().map(Vec::len),
            Some(usize::try_from(direct.min(5)).unwrap_or(0))
        );
        // An out-of-range page has no rows, so the list falls back to the count statement.
        let beyond = system::audit_outbox(
            &state,
            &request("/internal/admin/system/audit-outbox?page=100000&pageSize=5"),
        )
        .await
        .expect("audit outbox beyond the end");
        assert_eq!(beyond["total"], json!(direct));
        assert_eq!(beyond["auditOutbox"].as_array().map(Vec::len), Some(0));
    }

    #[tokio::test]
    async fn jobs_outbox_and_notification_lists_carry_their_totals() {
        let Some(state) = state_or_skip().await else {
            return;
        };
        async fn check(state: &AppState, page: Value, beyond: Value, key: &str, table: &str) {
            // The notifications list defaults to `status = FAILED` (the monitor's view), so the
            // comparison uses the same filter instead of the raw row count.
            let sql = if table == "notifications" {
                "SELECT count(*)::bigint FROM notifications WHERE status = 'FAILED'".to_owned()
            } else {
                format!("SELECT count(*)::bigint FROM {table}")
            };
            let direct: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .fetch_one(&state.pools.main)
                .await
                .expect("direct count");
            assert_eq!(page["total"], json!(direct), "{table} total");
            assert!(
                page[key].as_array().is_some_and(|rows| rows.len() <= 5),
                "{table} rows"
            );
            // An out-of-range page has no rows, so the list falls back to the count statement.
            assert_eq!(beyond["total"], json!(direct), "{table} total beyond");
            assert_eq!(
                beyond[key].as_array().map(Vec::len),
                Some(0),
                "{table} beyond rows"
            );
        }

        let page = system::jobs(&state, &request("/internal/admin/system/jobs?pageSize=5"))
            .await
            .expect("jobs page");
        let beyond = system::jobs(
            &state,
            &request("/internal/admin/system/jobs?page=100000&pageSize=5"),
        )
        .await
        .expect("jobs beyond");
        check(&state, page, beyond, "jobs", "background_jobs").await;

        let page = system::outbox(&state, &request("/internal/admin/system/outbox?pageSize=5"))
            .await
            .expect("outbox page");
        let beyond = system::outbox(
            &state,
            &request("/internal/admin/system/outbox?page=100000&pageSize=5"),
        )
        .await
        .expect("outbox beyond");
        check(&state, page, beyond, "outbox", "outbox_events").await;

        let page = system::notifications(
            &state,
            &request("/internal/admin/system/notifications?pageSize=5"),
        )
        .await
        .expect("notifications page");
        let beyond = system::notifications(
            &state,
            &request("/internal/admin/system/notifications?page=100000&pageSize=5"),
        )
        .await
        .expect("notifications beyond");
        check(&state, page, beyond, "notifications", "notifications").await;

        let page = system::notification_templates(
            &state,
            &request("/internal/admin/settings/notification-templates?pageSize=5"),
        )
        .await
        .expect("templates page");
        let beyond = system::notification_templates(
            &state,
            &request("/internal/admin/settings/notification-templates?page=100000&pageSize=5"),
        )
        .await
        .expect("templates beyond");
        check(&state, page, beyond, "templates", "notification_templates").await;
    }
}
