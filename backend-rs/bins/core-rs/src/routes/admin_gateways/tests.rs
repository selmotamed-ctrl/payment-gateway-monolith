//! DB-gated tests for the admin gateway/rail/route read routes.
//!
//! The suite runs against `PG_TEST_DATABASE_URL` (default
//! `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test`, schema 46). When the
//! database is unreachable every test prints `SKIP:` and returns, so `cargo test -p core-rs` stays
//! green on a machine without PostgreSQL. Every fixture uses random ids and removes exactly the
//! rows it created (append-only audit tables are never written by these tests).

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{Duration as ChronoDuration, NaiveDateTime, Utc};
use ntex::web::test::TestRequest;
use ntex::web::types::Payload;
use ntex::web::HttpResponse;
use parking_lot::RwLock;
use pg_domain_auth::{Channel, ExecutionPlane, Principal, PrincipalKind};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::AuthService;
use crate::config::CoreConfig;
use crate::routes::PrincipalGuard;
use crate::state::{AppState, LeaderProbe, Pools};
use crate::workers::WorkerRegistry;

const DEFAULT_TEST_URL: &str =
    "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";
const TEST_MASTER_KEY: &str = "0123456789abcdef0123456789abcdef";
/// The schema the code requires (generated); a stale literal made every DB test here skip.
const EXPECTED_SCHEMA_VERSION: i32 = pg_types::generated::meta::REQUIRED_SCHEMA_VERSION as i32;

fn test_url() -> String {
    std::env::var("PG_TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| DEFAULT_TEST_URL.to_owned())
}

fn request(path: &str) -> ntex::web::HttpRequest {
    TestRequest::get().uri(path).to_http_request()
}

async fn read(response: HttpResponse) -> (u16, Value) {
    let status = response.status().as_u16();
    let body = ntex::web::test::read_body(response).await;
    let value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    (status, value)
}

async fn call(future: super::super::HandlerFuture<'_>) -> (u16, Value) {
    read(future.await).await
}

/// A PUT request carrying a JSON body (the inner handlers read the content type off the request).
fn json_request(path: &str, body: &Value) -> ntex::web::HttpRequest {
    let bytes = serde_json::to_vec(body).expect("serialize body");
    let mut builder = TestRequest::put()
        .uri(path)
        .header("content-type", "application/json");
    builder = builder.header("content-length", bytes.len());
    builder.to_http_request()
}

/// A JSON-body payload for the inner handlers that take one directly.
fn json_payload(body: &Value) -> Payload {
    let bytes = serde_json::to_vec(body).expect("serialize payload");
    let chunk = ntex::util::Bytes::from(bytes);
    let stream = futures_util::stream::once(async move { Ok(chunk) });
    Payload(ntex::http::Payload::Stream(Box::pin(stream)))
}

/// Read a handler result that is not wrapped in `HandlerFuture`.
async fn read_result(result: Result<HttpResponse, crate::http::ApiError>) -> (u16, Value) {
    match result {
        Ok(response) => read(response).await,
        Err(error) => (
            error.status,
            serde_json::from_str(&error.to_json()).unwrap_or(Value::Null),
        ),
    }
}

fn state_for(pool: &PgPool) -> AppState {
    AppState {
        config: Arc::new(CoreConfig::for_tests(&test_url(), TEST_MASTER_KEY)),
        pools: Pools {
            main: pool.clone(),
            worker: None,
            audit: None,
            log: None,
            leader: None,
        },
        auth: AuthService::new(
            pool.clone(),
            TEST_MASTER_KEY.to_owned(),
            ExecutionPlane::Live,
            None,
        ),
        leader: None,
        leader_probe: RwLock::new(LeaderProbe::default()),
        workers: WorkerRegistry::new(),
        checkout: crate::routes::checkout::service::CheckoutPorts::new(pool.clone()),
        log_sink: None,
        started_at: Instant::now(),
    }
}

/// A test database and everything the test created, deleted in FK order.
struct Fixture {
    pool: PgPool,
    users: Vec<Uuid>,
    gateways: Vec<Uuid>,
    versions: Vec<Uuid>,
    credential_sets: Vec<Uuid>,
    rails: Vec<Uuid>,
    rail_fields: Vec<Uuid>,
    routes: Vec<Uuid>,
    widgets: Vec<Uuid>,
    redirects: Vec<Uuid>,
    polls: Vec<Uuid>,
    samples: Vec<Uuid>,
    probes: Vec<Uuid>,
    events: Vec<Uuid>,
    merchants: Vec<Uuid>,
    gl_accounts: Vec<Uuid>,
    wallets: Vec<Uuid>,
    applications: Vec<Uuid>,
    links: Vec<Uuid>,
    attempt_groups: Vec<Uuid>,
    attempts: Vec<Uuid>,
    operator_cases: Vec<Uuid>,
    schedules: Vec<Uuid>,
    commission_profiles: Vec<Uuid>,
    velocity_rules: Vec<Uuid>,
    approvals: Vec<Uuid>,
}

impl Fixture {
    async fn connect() -> Option<Self> {
        let url = test_url();
        let pool = match sqlx::postgres::PgPoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(3))
            .connect(&url)
            .await
        {
            Ok(pool) => pool,
            Err(error) => {
                eprintln!("SKIP: PostgreSQL is unreachable at {url}: {error}");
                return None;
            }
        };
        let version: Option<i32> =
            sqlx::query_scalar("SELECT version FROM schema_versions WHERE id = 1")
                .fetch_one(&pool)
                .await
                .ok();
        if version != Some(EXPECTED_SCHEMA_VERSION) {
            eprintln!(
                "SKIP: test database schema version is {version:?}, expected {EXPECTED_SCHEMA_VERSION}"
            );
            pool.close().await;
            return None;
        }
        Some(Self {
            pool,
            users: Vec::new(),
            gateways: Vec::new(),
            versions: Vec::new(),
            credential_sets: Vec::new(),
            rails: Vec::new(),
            rail_fields: Vec::new(),
            routes: Vec::new(),
            widgets: Vec::new(),
            redirects: Vec::new(),
            polls: Vec::new(),
            samples: Vec::new(),
            probes: Vec::new(),
            events: Vec::new(),
            merchants: Vec::new(),
            gl_accounts: Vec::new(),
            wallets: Vec::new(),
            applications: Vec::new(),
            links: Vec::new(),
            attempt_groups: Vec::new(),
            attempts: Vec::new(),
            operator_cases: Vec::new(),
            schedules: Vec::new(),
            commission_profiles: Vec::new(),
            velocity_rules: Vec::new(),
            approvals: Vec::new(),
        })
    }

    async fn user(&mut self) -> Uuid {
        let id = Uuid::now_v7();
        let email = format!("gw-read-{}@test.invalid", id.simple());
        sqlx::query(
            "INSERT INTO users (id, email, role, authorities_map, status, updated_at)
             VALUES ($1, $2, 'COMPLIANCE', '{}'::jsonb, 'ACTIVE', now())",
        )
        .bind(id)
        .bind(email)
        .execute(&self.pool)
        .await
        .expect("insert user");
        self.users.push(id);
        id
    }

    async fn gateway(&mut self, suffix: &str, status: &str, kind: &str) -> Uuid {
        let id = Uuid::now_v7();
        let code = format!("gw-{suffix}-{}", &id.simple().to_string()[..8]);
        sqlx::query(
            "INSERT INTO gateways
               (id, code, name, operator, country, aliases, kind, status, verification_state, risk_class, updated_at)
             VALUES ($1, $2, $3, 'Test Operator', 'LY', '[\"alias\"]'::jsonb,
                     $4::\"GatewayKind\", $5::\"GatewayStatus\", 'VERIFIED', 'NORMAL', now())",
        )
        .bind(id)
        .bind(&code)
        .bind(format!("Gateway {suffix}"))
        .bind(kind)
        .bind(status)
        .execute(&self.pool)
        .await
        .expect("insert gateway");
        self.gateways.push(id);
        id
    }

    async fn version(&mut self, gateway: Uuid, created_by: Uuid, number: i32, state: &str) -> Uuid {
        let id = Uuid::now_v7();
        let content_hash = format!("{}{}", Uuid::now_v7().simple(), Uuid::now_v7().simple());
        sqlx::query(
            "INSERT INTO gateway_versions
               (id, gateway_id, version_number, snapshot_ciphertext, content_hash, state, created_by, change_note, updated_at)
             VALUES ($1, $2, $3, '{\"seed\":true}', $4, $5::\"GatewayVersionState\", $6, 'fixture', now())",
        )
        .bind(id)
        .bind(gateway)
        .bind(number)
        .bind(content_hash)
        .bind(state)
        .bind(created_by)
        .execute(&self.pool)
        .await
        .expect("insert gateway version");
        self.versions.push(id);
        id
    }

    async fn activate(&mut self, gateway: Uuid, version: Uuid) {
        sqlx::query("UPDATE gateways SET active_version_id = $2 WHERE id = $1")
            .bind(gateway)
            .bind(version)
            .execute(&self.pool)
            .await
            .expect("activate version");
    }

    async fn credential_set(
        &mut self,
        gateway: Uuid,
        env: &str,
        external: &str,
        status: &str,
        entries: Value,
        mtls_marker: &str,
    ) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO credential_sets
               (id, gateway_id, env, owner_type, external_merchant_id, settlement_target,
                entries_ciphertext, mtls_cert_ciphertext, status, updated_at)
             VALUES ($1, $2, $3::\"GatewayEnvironmentType\", 'PLATFORM', $4,
                     'PLATFORM_CLEARING', $5, $6, $7::\"CredentialStatus\", now())",
        )
        .bind(id)
        .bind(gateway)
        .bind(env)
        .bind(external)
        .bind(entries)
        .bind(mtls_marker)
        .bind(status)
        .execute(&self.pool)
        .await
        .expect("insert credential set");
        self.credential_sets.push(id);
        id
    }

    async fn rail(
        &mut self,
        suffix: &str,
        mode: &str,
        blocked: bool,
        display: i32,
        min: Decimal,
    ) -> Uuid {
        let id = Uuid::now_v7();
        let code = format!("rail-{suffix}-{}", &id.simple().to_string()[..8]);
        sqlx::query(
            "INSERT INTO rails
               (id, code, name_ar, name_en, collection_mode, currency, min_amount,
                display_order, blocked, capabilities, updated_at)
             VALUES ($1, $2, 'سكة', $3, $4::\"CollectionMode\", 'LYD', $5, $6, $7,
                     '{\"OTP\":true,\"REFUND\":false}'::jsonb, now())",
        )
        .bind(id)
        .bind(&code)
        .bind(format!("Rail {suffix}"))
        .bind(mode)
        .bind(min)
        .bind(display)
        .bind(blocked)
        .execute(&self.pool)
        .await
        .expect("insert rail");
        self.rails.push(id);
        id
    }

    async fn rail_field(&mut self, rail: Uuid, key: &str, order: i32) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO rail_fields
               (id, rail_id, key, type, checksum, label_ar, label_en, required, order_index,
                sensitivity, options_json, updated_at)
             VALUES ($1, $2, $3, 'PHONE', 'NONE', 'هاتف', 'Phone', true, $4, 'NORMAL',
                     '{\"options\":[\"a\",\"b\"]}'::jsonb, now())",
        )
        .bind(id)
        .bind(rail)
        .bind(key)
        .bind(order)
        .execute(&self.pool)
        .await
        .expect("insert rail field");
        self.rail_fields.push(id);
        id
    }

    async fn route(&mut self, rail: Uuid, gateway: Uuid, priority: i32) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO rail_routes
               (id, rail_id, gateway_id, credential_policy, priority, cost_model, mismatch_policy,
                min_amount, scope, updated_at)
             VALUES ($1, $2, $3, 'PLATFORM', $4,
                     '{\"flatFee\":\"0.5000\",\"percentFee\":\"1.25\",\"minFee\":\"0.1000\",\"maxFee\":\"9.0000\",\"currency\":\"LYD\"}'::jsonb,
                     '{\"tolerance_amount\":\"0.0100\"}'::jsonb, 0, '{}'::jsonb, now())",
        )
        .bind(id)
        .bind(rail)
        .bind(gateway)
        .bind(priority)
        .execute(&self.pool)
        .await
        .expect("insert route");
        self.routes.push(id);
        id
    }

    async fn route_health_override(
        &mut self,
        route: Uuid,
        state: &str,
        expires: NaiveDateTime,
        user: Uuid,
    ) {
        sqlx::query(
            "UPDATE rail_routes
                SET health_state = $2::\"HealthState\",
                    health_computed_state = 'OPEN_BREAKER'::\"HealthState\",
                    health_override_state = $2::\"HealthState\",
                    health_override_reason = 'operator test',
                    health_override_set_at = $3,
                    health_override_set_by = $4,
                    health_override_expires_at = $5
              WHERE id = $1",
        )
        .bind(route)
        .bind(state)
        .bind(Utc::now().naive_utc())
        .bind(user)
        .bind(expires)
        .execute(&self.pool)
        .await
        .expect("override route health");
    }

    async fn widget(&mut self, route: Uuid) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO widget_definitions
               (id, route_id, kind, script_urls, script_sri_hashes, config_template, callbacks_map,
                allowed_origins, iframe_sandbox_attrs, updated_at)
             VALUES ($1, $2, 'LIGHTBOX', '[\"https://cdn.example/widget.js\"]'::jsonb,
                     '[\"sha384-x\"]'::jsonb, '{}'::jsonb, '{}'::jsonb,
                     '[\"https://cdn.example\"]'::jsonb, '[\"allow-scripts\"]'::jsonb, now())",
        )
        .bind(id)
        .bind(route)
        .execute(&self.pool)
        .await
        .expect("insert widget");
        self.widgets.push(id);
        id
    }

    async fn redirect(&mut self, route: Uuid) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO redirect_definitions
               (id, route_id, method, url_source_output, target, return_method_expected, return_params_map, updated_at)
             VALUES ($1, $2, 'POST_FORM', 'redirect_url', 'SAME_WINDOW', 'GET', '{}'::jsonb, now())",
        )
        .bind(id)
        .bind(route)
        .execute(&self.pool)
        .await
        .expect("insert redirect");
        self.redirects.push(id);
        id
    }

    async fn poll(&mut self, route: Uuid) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO poll_policies
               (id, route_id, first_after_seconds, backoff_seconds, max_duration_seconds, stop_on_states, updated_at)
             VALUES ($1, $2, 5, '[5,10,30]'::jsonb, 900, '[]'::jsonb, now())",
        )
        .bind(id)
        .bind(route)
        .execute(&self.pool)
        .await
        .expect("insert poll policy");
        self.polls.push(id);
        id
    }

    async fn commission_profile(&mut self, rail_code: &str) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO commission_profiles
               (id, rail_code, calc_type, flat_fee, percentage_rate, tiers_json, min_fee, max_fee,
                fee_bearer_default, rounding_mode, effective_from, updated_at)
             VALUES ($1, $2, 'TIERED', 0.5000, 1.250000,
                     '[{\"upTo\":\"100.0000\",\"flatFee\":\"0.5000\",\"percentageRate\":\"1.000000\"}]'::jsonb,
                     0.1000, 9.0000, 'MERCHANT_ABSORBS', 'HALF_UP', now(), now())",
        )
        .bind(id)
        .bind(rail_code)
        .execute(&self.pool)
        .await
        .expect("insert commission profile");
        self.commission_profiles.push(id);
        id
    }

    async fn velocity_rule(&mut self) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO velocity_rules
               (id, scope_type, scope_value, window_seconds, max_count, max_amount, action,
                active, version, effective_from, updated_at)
             VALUES ($1, 'END_CLIENT_IP', '10.0.0.0/8', 3600, 10, 5000.0000, 'REJECT', true, 1, now(), now())",
        )
        .bind(id)
        .execute(&self.pool)
        .await
        .expect("insert velocity rule");
        self.velocity_rules.push(id);
        id
    }

    async fn approval(&mut self, subject_type: &str, subject_id: &str, maker: Uuid) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO approval_requests
               (id, subject_type, subject_id, payload_diff_json, maker_reason, maker_user_id,
                state, expires_at, updated_at)
             VALUES ($1, $2, $3, '{\"action\":\"EXPIRE\"}'::jsonb, 'fixture', $4,
                     'PENDING_REVIEW', now() + interval '1 day', now())",
        )
        .bind(id)
        .bind(subject_type)
        .bind(subject_id)
        .bind(maker)
        .execute(&self.pool)
        .await
        .expect("insert approval");
        self.approvals.push(id);
        id
    }

    /// The attempt graph needed by `gateway_inquiries` (merchant → wallet → application →
    /// link → group → commission profile → attempt).
    async fn attempt(
        &mut self,
        _gateway: Uuid,
        version: Uuid,
        rail: Uuid,
        route: Uuid,
        credential: Uuid,
        commission_rail_code: &str,
    ) -> Uuid {
        let merchant = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO merchants
               (id, legal_name, trade_name, onboarding_channel, country, updated_at)
             VALUES ($1, 'Inquiry Legal', 'Inquiry Trade', 'ADMIN', 'LY', now())",
        )
        .bind(merchant)
        .execute(&self.pool)
        .await
        .expect("insert merchant");
        self.merchants.push(merchant);

        let gl = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO gl_accounts (id, account_type, currency, shard_count, updated_at)
             VALUES ($1, 'MERCHANT_WALLET', 'LYD', 1, now())",
        )
        .bind(gl)
        .execute(&self.pool)
        .await
        .expect("insert gl account");
        self.gl_accounts.push(gl);

        let wallet = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO wallets (id, merchant_id, gl_account_id, currency, status, updated_at)
             VALUES ($1, $2, $3, 'LYD', 'ACTIVE', now())",
        )
        .bind(wallet)
        .bind(merchant)
        .bind(gl)
        .execute(&self.pool)
        .await
        .expect("insert wallet");
        self.wallets.push(wallet);

        let application = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO applications (id, merchant_id, name, assigned_wallet_id, status, updated_at)
             VALUES ($1, $2, 'Inquiry App', $3, 'ACTIVE', now())",
        )
        .bind(application)
        .bind(merchant)
        .bind(wallet)
        .execute(&self.pool)
        .await
        .expect("insert application");
        self.applications.push(application);

        let link = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO payment_links
               (id, key, application_id, wallet_id, amount, currency, fee_bearer, state, updated_at)
             VALUES ($1, $2, $3, $4, 10.0000, 'LYD', 'MERCHANT_ABSORBS', 'PENDING', now())",
        )
        .bind(link)
        .bind(format!("inquiry-link-{}", link.simple()))
        .bind(application)
        .bind(wallet)
        .execute(&self.pool)
        .await
        .expect("insert link");
        self.links.push(link);

        let group = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO attempt_groups (id, link_id, customer_fingerprint, updated_at)
             VALUES ($1, $2, $3, now())",
        )
        .bind(group)
        .bind(link)
        .bind("f".repeat(64))
        .execute(&self.pool)
        .await
        .expect("insert attempt group");
        self.attempt_groups.push(group);

        let commission = self.commission_profile(commission_rail_code).await;

        let attempt = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO payment_attempts
               (id, reference, link_id, attempt_group_id, application_id, merchant_id, rail_id,
                route_id, credential_set_id, gateway_version_id, commission_profile_id, env, mode,
                status, requested_amount, total_charged_amount, fee_bearer, currency,
                customer_fields_masked, context_ciphertext, expires_at, grace_expires_at,
                provider_reference, updated_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'LIVE', 'OTP',
                     'UNKNOWN', 10.0000, 10.0000, 'MERCHANT_ABSORBS', 'LYD',
                     '{\"phone\":\"0910000000\"}'::jsonb, '', now() + interval '1 hour',
                     now() + interval '2 hours', 'PROV-1', now())",
        )
        .bind(attempt)
        .bind(format!("ATT-{}", &attempt.simple().to_string()[..12]))
        .bind(link)
        .bind(group)
        .bind(application)
        .bind(merchant)
        .bind(rail)
        .bind(route)
        .bind(credential)
        .bind(version)
        .bind(commission)
        .execute(&self.pool)
        .await
        .expect("insert attempt");
        self.attempts.push(attempt);
        attempt
    }

    async fn inquiry(&mut self, attempt: Uuid, scheduled_by: Uuid) -> (Uuid, Uuid) {
        let case = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO operator_cases
               (id, attempt_id, kind, priority, sla_due_at, state, updated_at)
             VALUES ($1, $2, 'MANUAL_REVIEW', 'P1', now() + interval '2 hours', 'OPEN', now())",
        )
        .bind(case)
        .bind(attempt)
        .execute(&self.pool)
        .await
        .expect("insert operator case");
        self.operator_cases.push(case);

        let schedule = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO gateway_inquiry_schedules
               (id, attempt_id, operator_case_id, source, status, scheduled_by_user_id, reason,
                next_run_at, attempts, updated_at)
             VALUES ($1, $2, $3, 'OPERATOR_CASE', 'SCHEDULED', $4, 'fixture',
                     now() - interval '5 minutes', 0, now())",
        )
        .bind(schedule)
        .bind(attempt)
        .bind(case)
        .bind(scheduled_by)
        .execute(&self.pool)
        .await
        .expect("insert inquiry schedule");
        self.schedules.push(schedule);
        (case, schedule)
    }

    async fn other_schedule_statuses(&mut self, attempt: Uuid) {
        for status in ["COMPLETED", "FAILED", "RETRYING"] {
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO gateway_inquiry_schedules
                   (id, attempt_id, source, status, next_run_at, attempts, updated_at)
                 VALUES ($1, $2, 'AUTOMATIC', $3::\"GatewayInquiryScheduleStatus\",
                         now() + interval '1 hour', 1, now())",
            )
            .bind(id)
            .bind(attempt)
            .bind(status)
            .execute(&self.pool)
            .await
            .expect("insert other schedule");
            self.schedules.push(id);
        }
    }

    async fn delete_ids(&self, table: &str, column: &str, ids: &[Uuid]) {
        if ids.is_empty() {
            return;
        }
        let sql = format!("DELETE FROM {table} WHERE {column} = ANY($1)");
        let _ = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(ids)
            .execute(&self.pool)
            .await;
    }

    async fn cleanup(self) {
        self.delete_ids("gateway_inquiry_schedules", "id", &self.schedules)
            .await;
        self.delete_ids("operator_cases", "id", &self.operator_cases)
            .await;
        self.delete_ids("payment_attempts", "id", &self.attempts)
            .await;
        self.delete_ids("attempt_groups", "id", &self.attempt_groups)
            .await;
        self.delete_ids("payment_links", "id", &self.links).await;
        self.delete_ids("gateway_health_samples", "id", &self.samples)
            .await;
        self.delete_ids("route_health_probes", "id", &self.probes)
            .await;
        self.delete_ids("route_health_events", "id", &self.events)
            .await;
        self.delete_ids("poll_policies", "id", &self.polls).await;
        self.delete_ids("widget_definitions", "id", &self.widgets)
            .await;
        self.delete_ids("redirect_definitions", "id", &self.redirects)
            .await;
        self.delete_ids("rail_routes", "id", &self.routes).await;
        self.delete_ids("gateway_versions", "id", &self.versions)
            .await;
        self.delete_ids("rail_fields", "id", &self.rail_fields)
            .await;
        self.delete_ids("rails", "id", &self.rails).await;
        self.delete_ids("credential_sets", "id", &self.credential_sets)
            .await;
        self.delete_ids("gateways", "id", &self.gateways).await;
        self.delete_ids("applications", "id", &self.applications)
            .await;
        self.delete_ids("wallets", "id", &self.wallets).await;
        self.delete_ids("merchants", "id", &self.merchants).await;
        self.delete_ids("gl_shard_repairs", "gl_account_id", &self.gl_accounts)
            .await;
        self.delete_ids("gl_shard_checkpoints", "gl_account_id", &self.gl_accounts)
            .await;
        self.delete_ids("gl_account_shards", "gl_account_id", &self.gl_accounts)
            .await;
        self.delete_ids("gl_accounts", "id", &self.gl_accounts)
            .await;
        self.delete_ids("commission_profiles", "id", &self.commission_profiles)
            .await;
        self.delete_ids("velocity_rules", "id", &self.velocity_rules)
            .await;
        self.delete_ids("approval_requests", "id", &self.approvals)
            .await;
        self.delete_ids("users", "id", &self.users).await;
        self.pool.close().await;
    }
}

fn random_path(base: &str) -> String {
    format!("{base}/{}", Uuid::now_v7())
}

// ---------------------------------------------------------------------------------------------
// Policy table (no database)
// ---------------------------------------------------------------------------------------------

#[test]
fn mounted_routes_and_authorities_match_typescript() {
    let routes = super::routes();
    assert_eq!(
        routes.len(),
        24,
        "P4-T04 chunk mounts 23 GET routes + F3 gateway wire logs"
    );
    for route in &routes {
        assert_eq!(route.policy.method, "GET");
        assert_eq!(route.policy.channel, pg_http::Channel::Admin);
        assert_eq!(route.policy.authn, pg_http::Authn::Session);
        assert_eq!(route.guard, PrincipalGuard::Staff);
        assert!(!route.policy.ts_origin.trim().is_empty());
        assert!(matches!(route.handler, crate::routes::Handler::Custom(_)));
    }
    let expected = [
        (
            "/internal/admin/gateways",
            vec!["gateway:read"],
            "core-back/api/internal/admin.ts:13006",
        ),
        (
            "/internal/admin/gateway-versions/:vid",
            vec!["gateway:read"],
            "core-back/api/internal/admin.ts:14141",
        ),
        (
            "/internal/admin/credential-sets",
            vec![
                "credential:read",
                "credential:write",
                "gateway:read",
                "gateway:write",
            ],
            "core-back/api/internal/admin.ts:13802",
        ),
        (
            "/internal/admin/gateway-inquiries",
            vec!["case:read", "operator:read"],
            "core-back/api/internal/admin.ts:11868",
        ),
        (
            "/internal/admin/rails",
            vec!["gateway:read"],
            "core-back/api/internal/admin.ts:15854",
        ),
        (
            "/internal/admin/routes",
            vec!["gateway:read"],
            "core-back/api/internal/admin.ts:16299",
        ),
        (
            "/internal/admin/routes/:id/health",
            vec!["gateway:read"],
            "core-back/api/internal/admin.ts:16584",
        ),
        (
            "/internal/admin/commission-profiles",
            vec!["commission:read", "finance:read"],
            "core-back/api/internal/admin.ts:18758",
        ),
        (
            "/internal/admin/velocity-rules",
            vec!["velocity:read", "compliance:read"],
            "core-back/api/internal/admin.ts:18955",
        ),
    ];
    for (path, authorities, origin) in expected {
        let route = routes
            .iter()
            .find(|route| route.policy.path == path)
            .unwrap_or_else(|| panic!("route {path} is not mounted"));
        assert_eq!(route.policy.authorities, authorities, "{path}");
        assert_eq!(route.policy.ts_origin, origin, "{path}");
    }
    for path in [
        "/internal/admin/gateways/summary",
        "/internal/admin/gateways/:id",
        "/internal/admin/gateways/:id/versions",
        "/internal/admin/gateway-inquiries/summary",
        "/internal/admin/gateway-inquiries/:id",
        "/internal/admin/rails/summary",
        "/internal/admin/rails/:id",
        "/internal/admin/routes/summary",
        "/internal/admin/routes/:id",
        "/internal/admin/commission-profiles/summary",
        "/internal/admin/commission-profiles/:id/history",
        "/internal/admin/velocity-rules/summary",
        "/internal/admin/velocity-rules/:id/history",
        "/internal/admin/credential-sets/:id",
    ] {
        assert!(
            routes.iter().any(|route| route.policy.path == path),
            "{path} is not mounted"
        );
    }
}

#[test]
fn authority_guard_rejects_a_principal_without_the_route_authority() {
    let principal = Principal {
        kind: PrincipalKind::Session,
        user_id: Some(Uuid::now_v7().to_string()),
        role: Some("COMPLIANCE".to_owned()),
        merchant_id: None,
        application_id: None,
        authorities: vec!["gateway:read".to_owned()],
        scopes: vec!["gateway:read".to_owned()],
        token_id: None,
        token_plane: None,
        session_jti: None,
        session_exp: None,
        session_channel: None,
        app_scope_ids: Vec::new(),
    };
    let required = ["commission:read".to_owned(), "finance:read".to_owned()];
    let required_refs: Vec<&str> = required.iter().map(String::as_str).collect();
    let error = principal
        .require_authorities(&required_refs)
        .expect_err("gateway:read must not reach commission profiles");
    assert_eq!(error.code, "AUTHORITY_REQUIRED");

    let allowed = Principal {
        authorities: vec!["finance:read".to_owned()],
        scopes: vec!["finance:read".to_owned()],
        ..principal.clone()
    };
    allowed
        .require_authorities(&required_refs)
        .expect("finance:read is one of the OR-ed authorities");

    let velocity = ["velocity:read", "compliance:read"];
    let velocity_refs: Vec<&str> = velocity.to_vec();
    assert!(principal.require_authorities(&velocity_refs).is_err());
    let compliant = Principal {
        authorities: vec!["compliance:read".to_owned()],
        scopes: vec!["compliance:read".to_owned()],
        ..principal
    };
    compliant
        .require_authorities(&velocity_refs)
        .expect("compliance:read reaches velocity rules");
}

// ---------------------------------------------------------------------------------------------
// Gateways
// ---------------------------------------------------------------------------------------------

/// `PUT /internal/admin/gateway-versions/:id/channels` replaces the whole set with one statement;
/// this pins the stored rows and the replace semantics.
#[tokio::test]
async fn put_channels_replaces_the_set_in_one_statement() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let version = fx.version(gateway, user, 1, "DRAFT").await;
    // `confirmation_channels.path_token` is unique across the whole table, so the tokens carry the
    // fixture suffix; the test removes its rows at the end (the fixture does not cover the table).
    let first_token = format!("{suffix}-first");
    let second_token = format!("{suffix}-second");
    let only_token = format!("{suffix}-only");
    let body = json!({
        "channels": [
            {
                "type": "WEBHOOK",
                "pathToken": first_token,
                "verifyMethod": "HMAC_BODY",
                "signatureHeader": "x-signature",
                "bodyFormat": "JSON",
                "mustInquire": false,
                "timestampToleranceSec": 120,
                "ipAllowlist": ["10.0.0.0/8"],
                "ackStatus": 200
            },
            {
                "type": "POLL",
                "pathToken": second_token,
                "verifyMethod": "NONE_PLUS_INQUIRY",
                "bodyFormat": "FORM",
                "mustInquire": true,
                "ackStatus": 202
            }
        ]
    });
    let path = format!("/internal/admin/gateway-versions/{version}/channels");
    let (status, response) = read_result(
        super::super::admin_writes::catalog::put_channels_inner(
            &state,
            &json_request(&path, &body),
            None,
            json_payload(&body),
        )
        .await,
    )
    .await;
    assert_eq!(status, 200, "{response}");
    let created = response["channels"].as_array().expect("created channels");
    assert_eq!(created.len(), 2);
    assert_eq!(created[0]["pathToken"], first_token);
    assert_eq!(created[1]["pathToken"], second_token);

    let rows: Vec<(String, String, String, bool, String)> = sqlx::query_as(
        "SELECT id::text, path_token, verify_method::text, must_inquire, body_format::text \
           FROM confirmation_channels WHERE gateway_version_id = $1 ORDER BY created_at ASC, id ASC",
    )
    .bind(version)
    .fetch_all(&fx.pool)
    .await
    .expect("stored channels");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, created[0]["id"].as_str().unwrap());
    assert_eq!(rows[0].1, first_token);
    assert_eq!(rows[0].2, "HMAC_BODY");
    assert!(!rows[0].3);
    assert_eq!(rows[0].4, "JSON");
    assert_eq!(rows[1].1, second_token);
    assert!(rows[1].3);

    // The second call replaces the set: the first path token is gone.
    let single = json!({
        "channels": [{
            "type": "RETURN_URL",
            "pathToken": only_token,
            "verifyMethod": "NONE_PLUS_INQUIRY",
            "bodyFormat": "XML",
            "mustInquire": true
        }]
    });
    let (status, replaced) = read_result(
        super::super::admin_writes::catalog::put_channels_inner(
            &state,
            &json_request(&path, &single),
            None,
            json_payload(&single),
        )
        .await,
    )
    .await;
    assert_eq!(status, 200, "{replaced}");
    let tokens: Vec<String> = sqlx::query_scalar(
        "SELECT path_token FROM confirmation_channels WHERE gateway_version_id = $1",
    )
    .bind(version)
    .fetch_all(&fx.pool)
    .await
    .expect("replaced channels");
    assert_eq!(tokens, vec![only_token.clone()]);

    sqlx::query("DELETE FROM confirmation_channels WHERE gateway_version_id = $1")
        .bind(version)
        .execute(&fx.pool)
        .await
        .expect("cleanup channels");
}

/// `PUT /internal/admin/gateway-versions/:id/flows` writes flows, steps, parameters and outputs with
/// one statement each; this pins the stored rows and the replace semantics.
#[tokio::test]
async fn put_flows_writes_each_table_once_and_replaces() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let version = fx.version(gateway, user, 1, "DRAFT").await;
    let path = format!("/internal/admin/gateway-versions/{version}/flows");
    let body = json!({
        "flows": [{
            "phase": "INITIATE",
            "steps": [
                {
                    "type": "HTTP",
                    "method": "POST",
                    "urlTemplate": "https://example.test/charge",
                    "contentType": "FORM",
                    "sideEffect": "MOVES_MONEY",
                    "retryPolicy": "NEVER",
                    "pointOfNoReturn": false,
                    "timeoutMs": 15000,
                    "parameters": [
                        {
                            "place": "BODY",
                            "key": "amount",
                            "source": "ATTEMPT",
                            "selector": "amount"
                        },
                        {
                            "place": "HEADERS",
                            "key": "x-key",
                            "source": "CONSTANT",
                            "constantValue": "abc"
                        }
                    ],
                    "outputs": [
                        {
                            "name": "providerRef",
                            "selector": "id",
                            "storeAs": "PROVIDER_REF",
                            "required": true
                        }
                    ]
                },
                {
                    "type": "WAIT",
                    "sideEffect": "READ_ONLY",
                    "retryPolicy": "SAFE",
                    "pointOfNoReturn": true
                }
            ]
        }]
    });
    let (status, response) = read_result(
        super::super::admin_writes::catalog::put_flows_inner(
            &state,
            &json_request(&path, &body),
            None,
            json_payload(&body),
        )
        .await,
    )
    .await;
    assert_eq!(status, 200, "{response}");
    let flow_id = response["flows"][0]["id"].as_str().expect("flow id");
    assert_eq!(response["flows"][0]["phase"], "INITIATE");

    let steps: Vec<(i32, String, String, String, bool, Option<i32>)> = sqlx::query_as(
        "SELECT order_index, type::text, side_effect::text, retry_policy::text,
                point_of_no_return, timeout_ms
           FROM flow_steps WHERE flow_id = $1::uuid ORDER BY order_index",
    )
    .bind(flow_id)
    .fetch_all(&fx.pool)
    .await
    .expect("stored steps");
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].0, 0);
    assert_eq!(steps[0].1, "HTTP");
    assert_eq!(steps[0].2, "MOVES_MONEY");
    assert_eq!(steps[0].3, "NEVER");
    assert!(!steps[0].4);
    assert_eq!(steps[0].5, Some(15_000));
    assert_eq!(steps[1].1, "WAIT");
    assert!(steps[1].4);
    assert_eq!(steps[1].5, None, "an omitted timeout stays null");

    let parameters: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT place::text, key, source::text, constant_value FROM step_parameters \
          WHERE step_id = (SELECT id FROM flow_steps WHERE flow_id = $1::uuid ORDER BY order_index LIMIT 1) \
          ORDER BY key",
    )
    .bind(flow_id)
    .fetch_all(&fx.pool)
    .await
    .expect("stored parameters");
    assert_eq!(parameters.len(), 2);
    assert_eq!(parameters[0].0, "BODY");
    assert_eq!(parameters[0].1, "amount");
    assert_eq!(parameters[0].2, "ATTEMPT");
    assert_eq!(parameters[0].3, None);
    assert_eq!(parameters[1].0, "HEADERS");
    assert_eq!(parameters[1].1, "x-key");
    assert_eq!(parameters[1].2, "CONSTANT");
    assert_eq!(parameters[1].3.as_deref(), Some("abc"));

    let outputs: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT o.name, o.store_as::text, o.required FROM step_outputs o \
           JOIN flow_steps s ON s.id = o.step_id WHERE s.flow_id = $1::uuid",
    )
    .bind(flow_id)
    .fetch_all(&fx.pool)
    .await
    .expect("stored outputs");
    assert_eq!(
        outputs,
        vec![("providerRef".to_owned(), "PROVIDER_REF".to_owned(), true)]
    );

    // The second call replaces everything with a single step-less-free flow.
    let replacement = json!({
        "flows": [{ "phase": "VERIFY", "steps": [] }]
    });
    let (status, replaced) = read_result(
        super::super::admin_writes::catalog::put_flows_inner(
            &state,
            &json_request(&path, &replacement),
            None,
            json_payload(&replacement),
        )
        .await,
    )
    .await;
    assert_eq!(status, 200, "{replaced}");
    let phases: Vec<String> =
        sqlx::query_scalar("SELECT phase::text FROM flows WHERE gateway_version_id = $1")
            .bind(version)
            .fetch_all(&fx.pool)
            .await
            .expect("replaced flows");
    assert_eq!(phases, vec!["VERIFY".to_owned()]);
    let steps_left: i64 =
        sqlx::query_scalar("SELECT count(*)::bigint FROM flow_steps WHERE flow_id = $1::uuid")
            .bind(flow_id)
            .fetch_one(&fx.pool)
            .await
            .expect("old steps removed");
    assert_eq!(steps_left, 0);

    // The fixture does not cover the flow tables; remove this version's rows (children cascade).
    sqlx::query("DELETE FROM flows WHERE gateway_version_id = $1")
        .bind(version)
        .execute(&fx.pool)
        .await
        .expect("cleanup flows");
}

/// The three sibling replace endpoints (crypto profiles, status rules, error maps) each write their
/// whole set with one statement; this pins the stored rows and the replace semantics.
#[tokio::test]
async fn catalog_replace_endpoints_write_each_set_once() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let version = fx.version(gateway, user, 1, "DRAFT").await;
    use crate::routes::admin_writes::catalog;

    // Crypto profiles: two profiles, defaults applied, then replaced by one.
    let profiles_path = format!("/internal/admin/gateway-versions/{version}/crypto-profiles");
    let profiles = json!({
        "profiles": [
            {
                "name": "outbound",
                "purpose": "OUTBOUND_SIGN",
                "algorithm": "HMAC_SHA256",
                "canonicalizationMode": "SORTED_KEY_VALUE_AMP",
                "includedFields": ["amount", "currency"]
            },
            {
                "name": "inbound",
                "purpose": "INBOUND_VERIFY",
                "algorithm": "SHA256",
                "canonicalizationMode": "RAW_BODY",
                "outputEncoding": "BASE64"
            }
        ]
    });
    let (status, body) = read_result(
        catalog::put_crypto_profiles_inner(
            &state,
            &json_request(&profiles_path, &profiles),
            None,
            json_payload(&profiles),
        )
        .await,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["profiles"][0]["name"], "outbound");
    let stored: Vec<(String, String, String, String, Vec<String>)> = sqlx::query_as(
        "SELECT name, purpose::text, algorithm::text, output_encoding::text, \
                ARRAY(SELECT jsonb_array_elements_text(included_fields)) \
           FROM crypto_profiles WHERE gateway_version_id = $1 ORDER BY name",
    )
    .bind(version)
    .fetch_all(&fx.pool)
    .await
    .expect("stored profiles");
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[1].0, "outbound");
    assert_eq!(stored[1].1, "OUTBOUND_SIGN");
    assert_eq!(stored[1].2, "HMAC_SHA256");
    assert_eq!(stored[1].3, "HEX_LOWER", "the default output encoding");
    assert_eq!(
        stored[1].4,
        vec!["amount".to_owned(), "currency".to_owned()]
    );
    let single = json!({
        "profiles": [{
            "name": "only",
            "purpose": "INBOUND_VERIFY",
            "algorithm": "SHA256",
            "canonicalizationMode": "RAW_BODY"
        }]
    });
    let (status, body) = read_result(
        catalog::put_crypto_profiles_inner(
            &state,
            &json_request(&profiles_path, &single),
            None,
            json_payload(&single),
        )
        .await,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let names: Vec<String> =
        sqlx::query_scalar("SELECT name FROM crypto_profiles WHERE gateway_version_id = $1")
            .bind(version)
            .fetch_all(&fx.pool)
            .await
            .expect("replaced profiles");
    assert_eq!(names, vec!["only".to_owned()]);

    // Status rules: order follows the request, then replaced by one.
    let rules_path = format!("/internal/admin/gateway-versions/{version}/status-rules");
    let rules = json!({
        "rules": [
            {"phase": "VERIFY", "selector": "status", "op": "equals",
             "value": "PAID", "canonicalStatus": "SUCCEEDED"},
            {"phase": "VERIFY", "selector": "status", "op": "equals",
             "value": "FAILED", "canonicalStatus": "FAILED",
             "canonicalError": "GATEWAY_DECLINED"}
        ]
    });
    let (status, body) = read_result(
        catalog::put_status_rules_inner(
            &state,
            &json_request(&rules_path, &rules),
            None,
            json_payload(&rules),
        )
        .await,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let stored: Vec<(i32, String, String, Option<String>)> = sqlx::query_as(
        "SELECT order_index, canonical_status::text, op::text, canonical_error \
           FROM status_rules WHERE gateway_version_id = $1 ORDER BY order_index",
    )
    .bind(version)
    .fetch_all(&fx.pool)
    .await
    .expect("stored rules");
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].0, 0);
    assert_eq!(stored[0].1, "SUCCEEDED");
    assert_eq!(stored[0].2, "EQUALS");
    assert_eq!(stored[1].1, "FAILED");
    assert_eq!(stored[1].3.as_deref(), Some("GATEWAY_DECLINED"));

    // Error maps: booleans default false, then replaced.
    let maps_path = format!("/internal/admin/gateway-versions/{version}/error-maps");
    let maps = json!({
        "maps": [
            {"gatewayCode": "OTP_WRONG", "canonicalError": "OTP_INVALID",
             "classification": "RETRYABLE_OTP", "retryable": true,
             "countsTowardLockout": true},
            {"gatewayCode": "DECLINED", "canonicalError": "DECLINED",
             "classification": "TERMINAL_DECLINE"}
        ]
    });
    let (status, body) = read_result(
        catalog::put_error_maps_inner(
            &state,
            &json_request(&maps_path, &maps),
            None,
            json_payload(&maps),
        )
        .await,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let stored: Vec<(String, String, bool, bool)> = sqlx::query_as(
        "SELECT gateway_code, canonical_error, retryable, counts_toward_lockout \
           FROM error_maps WHERE gateway_version_id = $1 ORDER BY gateway_code",
    )
    .bind(version)
    .fetch_all(&fx.pool)
    .await
    .expect("stored error maps");
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[1].0, "OTP_WRONG");
    assert!(stored[1].2);
    assert!(stored[1].3);
    let replacement = json!({
        "maps": [{"gatewayCode": "ONLY", "canonicalError": "ONLY",
                  "classification": "GATEWAY_FAULT"}]
    });
    let (status, body) = read_result(
        catalog::put_error_maps_inner(
            &state,
            &json_request(&maps_path, &replacement),
            None,
            json_payload(&replacement),
        )
        .await,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let codes: Vec<String> =
        sqlx::query_scalar("SELECT gateway_code FROM error_maps WHERE gateway_version_id = $1")
            .bind(version)
            .fetch_all(&fx.pool)
            .await
            .expect("replaced error maps");
    assert_eq!(codes, vec!["ONLY".to_owned()]);

    for table in ["crypto_profiles", "status_rules", "error_maps"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE gateway_version_id = $1"
        )))
        .bind(version)
        .execute(&fx.pool)
        .await
        .expect("cleanup catalog rows");
    }
}

/// A staff principal for the handlers that audit their actor.
fn write_principal(user_id: Uuid) -> Principal {
    Principal {
        kind: PrincipalKind::Session,
        user_id: Some(user_id.to_string()),
        role: Some("COMPLIANCE".to_owned()),
        merchant_id: None,
        application_id: None,
        authorities: ["gateway:write"]
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        scopes: Vec::new(),
        token_id: None,
        token_plane: None,
        session_jti: None,
        session_exp: None,
        session_channel: Some(Channel::Admin),
        app_scope_ids: Vec::new(),
    }
}

/// `PUT /internal/admin/rails/:id/fields` replaces the rail's fields with one statement; this pins
/// the stored rows (order, typed columns, defaults) and the replace semantics.
#[tokio::test]
async fn put_rail_fields_writes_the_set_once_and_replaces() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let rail = fx
        .rail(&suffix, "OTP_PULL", false, 1, Decimal::new(1, 0))
        .await;
    let user = fx.user().await;
    let path = format!("/internal/admin/rails/{rail}/fields");
    let body = json!({
        "fields": [
            {
                "key": "phone",
                "type": "phone",
                "labelAr": "الهاتف",
                "labelEn": "Phone",
                "required": true,
                "orderIndex": 0
            },
            {
                "key": "otp",
                "type": "otp",
                "labelAr": "الرمز",
                "labelEn": "OTP",
                "required": false,
                "orderIndex": 1,
                "minLength": 4,
                "maxLength": 6,
                "sensitivity": "SENSITIVE"
            }
        ]
    });
    let (status, response) = read_result(
        super::super::admin_writes::catalog::put_rail_fields_inner(
            &state,
            &json_request(&path, &body),
            Some(&write_principal(user)),
            json_payload(&body),
        )
        .await,
    )
    .await;
    assert_eq!(status, 200, "{response}");
    assert_eq!(response["fields"][0]["key"], "phone");

    let stored: Vec<(String, String, String, bool, Option<i32>, String)> = sqlx::query_as(
        "SELECT key, type::text, checksum::text, required, max_length, sensitivity::text \
           FROM rail_fields WHERE rail_id = $1 ORDER BY order_index",
    )
    .bind(rail)
    .fetch_all(&fx.pool)
    .await
    .expect("stored fields");
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].0, "phone");
    assert_eq!(stored[0].1, "PHONE");
    assert_eq!(stored[0].2, "NONE", "the default checksum");
    assert!(stored[0].3);
    assert_eq!(stored[1].0, "otp");
    assert_eq!(stored[1].1, "OTP");
    assert_eq!(stored[1].4, Some(6));
    assert_eq!(stored[1].5, "SENSITIVE");

    let replacement = json!({
        "fields": [{
            "key": "wallet",
            "type": "wallet_id",
            "labelAr": "المحفظة",
            "labelEn": "Wallet",
            "required": true,
            "orderIndex": 0
        }]
    });
    let (status, response) = read_result(
        super::super::admin_writes::catalog::put_rail_fields_inner(
            &state,
            &json_request(&path, &replacement),
            Some(&write_principal(user)),
            json_payload(&replacement),
        )
        .await,
    )
    .await;
    assert_eq!(status, 200, "{response}");
    let keys: Vec<String> = sqlx::query_scalar("SELECT key FROM rail_fields WHERE rail_id = $1")
        .bind(rail)
        .fetch_all(&fx.pool)
        .await
        .expect("replaced fields");
    assert_eq!(keys, vec!["wallet".to_owned()]);
    sqlx::query("DELETE FROM rail_fields WHERE rail_id = $1")
        .bind(rail)
        .execute(&fx.pool)
        .await
        .expect("cleanup rail fields");
}

/// Cloning a version copies the crypto profiles, flow steps (with their parameters and outputs) and
/// confirmation channels while remapping every profile reference to the cloned profile; the step
/// parameters and outputs are written one statement per table.
#[tokio::test]
async fn clone_version_remaps_crypto_profiles_and_copies_the_flow_tree() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let version = fx.version(gateway, user, 1, "DRAFT").await;
    let rail = fx
        .rail(&suffix, "OTP_PULL", false, 1, Decimal::new(1, 0))
        .await;
    let route = fx.route(rail, gateway, 1).await;

    let profile = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO crypto_profiles
           (id, gateway_version_id, name, purpose, algorithm, secret_key_ref, secret_key_encoding,
            canonicalization_mode, template_string, included_fields, excluded_fields,
            output_encoding)
         VALUES ($1, $2, 'sig', 'OUTBOUND_SIGN', 'HMAC_SHA256', 'secret', 'UTF8',
                 'SORTED_KEY_VALUE_AMP', NULL, '[]'::jsonb, '[]'::jsonb, 'HEX_LOWER')",
    )
    .bind(profile)
    .bind(version)
    .execute(&fx.pool)
    .await
    .expect("profile");
    let flow = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO flows (id, gateway_version_id, rail_id, sub_mode, phase)
         VALUES ($1, $2, $3, NULL, 'INITIATE')",
    )
    .bind(flow)
    .bind(version)
    .bind(rail)
    .execute(&fx.pool)
    .await
    .expect("flow");
    let step = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO flow_steps (id, flow_id, order_index, type, method, url_template, content_type,
                                 side_effect, retry_policy, idempotency_config, point_of_no_return)
         VALUES ($1, $2, 0, 'HTTP', 'POST', 'https://example.test/charge', 'APPLICATION_JSON',
                 'MOVES_MONEY', 'NEVER', '{\"mode\":\"NONE\"}'::jsonb, false)",
    )
    .bind(step)
    .bind(flow)
    .execute(&fx.pool)
    .await
    .expect("step");
    sqlx::query(
        "INSERT INTO step_parameters (id, step_id, place, key, source, selector, crypto_profile_id,
                                      transforms)
         VALUES ($1, $2, 'BODY', 'signature', 'CRYPTO_SIGNATURE', NULL, $3, '[]'::jsonb)",
    )
    .bind(Uuid::now_v7())
    .bind(step)
    .bind(profile)
    .execute(&fx.pool)
    .await
    .expect("parameter");
    sqlx::query(
        "INSERT INTO step_outputs (id, step_id, name, selector, transforms, store_as, required)
         VALUES ($1, $2, 'providerRef', 'id', '[]'::jsonb, 'PROVIDER_REF', true)",
    )
    .bind(Uuid::now_v7())
    .bind(step)
    .execute(&fx.pool)
    .await
    .expect("output");
    // A second flow with its own step and parameter exercises the flow/step id mapping.
    let verify_flow = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO flows (id, gateway_version_id, rail_id, sub_mode, phase)
         VALUES ($1, $2, $3, NULL, 'VERIFY')",
    )
    .bind(verify_flow)
    .bind(version)
    .bind(rail)
    .execute(&fx.pool)
    .await
    .expect("second flow");
    let verify_step = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO flow_steps (id, flow_id, order_index, type, method, url_template, content_type,
                                 side_effect, retry_policy, idempotency_config, point_of_no_return)
         VALUES ($1, $2, 0, 'HTTP', 'GET', 'https://example.test/inquire', 'APPLICATION_JSON',
                 'READ_ONLY', 'SAFE', '{\"mode\":\"NONE\"}'::jsonb, true)",
    )
    .bind(verify_step)
    .bind(verify_flow)
    .execute(&fx.pool)
    .await
    .expect("second step");
    sqlx::query(
        "INSERT INTO step_parameters (id, step_id, place, key, source, selector, transforms)
         VALUES ($1, $2, 'QUERY', 'reference', 'ATTEMPT', 'reference', '[]'::jsonb)",
    )
    .bind(Uuid::now_v7())
    .bind(verify_step)
    .execute(&fx.pool)
    .await
    .expect("second parameter");
    sqlx::query(
        "INSERT INTO confirmation_channels
           (id, gateway_version_id, route_id, type, path_token, crypto_profile_id, verify_method,
            body_format, event_map, must_inquire)
         VALUES ($1, $2, $3, 'WEBHOOK', $4, $5, 'HMAC_BODY', 'JSON', '{}'::jsonb, false)",
    )
    .bind(Uuid::now_v7())
    .bind(version)
    .bind(route)
    .bind(format!("clone-{suffix}"))
    .bind(profile)
    .execute(&fx.pool)
    .await
    .expect("channel");
    sqlx::query(
        "INSERT INTO confirmation_channels
           (id, gateway_version_id, route_id, type, path_token, crypto_profile_id, verify_method,
            body_format, event_map, must_inquire)
         VALUES ($1, $2, $3, 'WEBHOOK', $4, $5, 'HMAC_BODY', 'JSON', '{}'::jsonb, false)",
    )
    .bind(Uuid::now_v7())
    .bind(version)
    .bind(route)
    .bind(format!("clone-{suffix}-two"))
    .bind(profile)
    .execute(&fx.pool)
    .await
    .expect("second channel");

    let (status, body) = read_result(
        super::super::admin_writes::catalog::clone_gateway_version_inner(
            &state,
            &json_request(
                &format!("/internal/admin/gateway-versions/{version}/clone"),
                &json!({}),
            ),
            Some(&write_principal(user)),
            json_payload(&json!({})),
        )
        .await,
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let cloned = Uuid::parse_str(body["id"].as_str().expect("cloned version id")).expect("uuid");
    assert_ne!(cloned, version);

    let cloned_profile: Uuid = sqlx::query_scalar(
        "SELECT id FROM crypto_profiles WHERE gateway_version_id = $1 AND name = 'sig'",
    )
    .bind(cloned)
    .fetch_one(&fx.pool)
    .await
    .expect("cloned profile");
    assert_ne!(cloned_profile, profile, "the profile is re-created");
    let parameter_profile: Option<Uuid> = sqlx::query_scalar(
        "SELECT p.crypto_profile_id FROM step_parameters p
           JOIN flow_steps s ON s.id = p.step_id JOIN flows f ON f.id = s.flow_id
          WHERE f.gateway_version_id = $1 AND p.key = 'signature'",
    )
    .bind(cloned)
    .fetch_one(&fx.pool)
    .await
    .expect("cloned parameter");
    assert_eq!(
        parameter_profile,
        Some(cloned_profile),
        "remapped to the clone"
    );
    let channel_profile: Option<Uuid> = sqlx::query_scalar(
        "SELECT crypto_profile_id FROM confirmation_channels WHERE gateway_version_id = $1",
    )
    .bind(cloned)
    .fetch_one(&fx.pool)
    .await
    .expect("cloned channel");
    assert_eq!(
        channel_profile,
        Some(cloned_profile),
        "remapped in the channel"
    );
    let cloned_flows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, phase::text FROM flows WHERE gateway_version_id = $1 ORDER BY phase",
    )
    .bind(cloned)
    .fetch_all(&fx.pool)
    .await
    .expect("cloned flows");
    assert_eq!(cloned_flows.len(), 2, "both flows copied");
    assert_eq!(cloned_flows[0].1, "INITIATE");
    assert_eq!(cloned_flows[1].1, "VERIFY");
    let cloned_steps: Vec<(Uuid, i32, bool)> = sqlx::query_as(
        "SELECT flow_id, order_index, point_of_no_return FROM flow_steps \
          WHERE flow_id = ANY($1) ORDER BY flow_id",
    )
    .bind(cloned_flows.iter().map(|row| row.0).collect::<Vec<_>>())
    .fetch_all(&fx.pool)
    .await
    .expect("cloned steps");
    assert_eq!(cloned_steps.len(), 2);
    assert!(cloned_steps
        .iter()
        .all(|row| cloned_flows.iter().any(|flow| flow.0 == row.0)));
    assert!(
        cloned_steps.iter().any(|row| row.2),
        "the VERIFY step keeps its flag"
    );
    let cloned_parameter_keys: Vec<String> = sqlx::query_scalar(
        "SELECT p.key FROM step_parameters p JOIN flow_steps s ON s.id = p.step_id \
          WHERE s.flow_id = ANY($1) ORDER BY p.key",
    )
    .bind(cloned_flows.iter().map(|row| row.0).collect::<Vec<_>>())
    .fetch_all(&fx.pool)
    .await
    .expect("cloned parameters");
    assert_eq!(
        cloned_parameter_keys,
        vec!["reference".to_owned(), "signature".to_owned()]
    );
    let channel_tokens: Vec<String> = sqlx::query_scalar(
        "SELECT path_token FROM confirmation_channels WHERE gateway_version_id = $1",
    )
    .bind(cloned)
    .fetch_all(&fx.pool)
    .await
    .expect("cloned channel tokens");
    assert_eq!(channel_tokens.len(), 2, "both channels copied");
    assert_ne!(
        channel_tokens[0], channel_tokens[1],
        "each clone gets its own path token"
    );
    let outputs: Vec<(String, String, bool)> = sqlx::query_as(
        "SELECT o.name, o.store_as::text, o.required FROM step_outputs o
           JOIN flow_steps s ON s.id = o.step_id JOIN flows f ON f.id = s.flow_id
          WHERE f.gateway_version_id = $1",
    )
    .bind(cloned)
    .fetch_all(&fx.pool)
    .await
    .expect("cloned outputs");
    assert_eq!(
        outputs,
        vec![("providerRef".to_owned(), "PROVIDER_REF".to_owned(), true)]
    );

    // Children cascade with the versions; remove the clone and its source version's flow rows.
    for id in [cloned, version] {
        sqlx::query("DELETE FROM flows WHERE gateway_version_id = $1")
            .bind(id)
            .execute(&fx.pool)
            .await
            .expect("cleanup flows");
        sqlx::query("DELETE FROM confirmation_channels WHERE gateway_version_id = $1")
            .bind(id)
            .execute(&fx.pool)
            .await
            .expect("cleanup channels");
        sqlx::query("DELETE FROM crypto_profiles WHERE gateway_version_id = $1")
            .bind(id)
            .execute(&fx.pool)
            .await
            .expect("cleanup profiles");
    }
    sqlx::query("DELETE FROM gateway_versions WHERE id = $1")
        .bind(cloned)
        .execute(&fx.pool)
        .await
        .expect("cleanup clone");
}

#[tokio::test]
async fn gateways_list_detail_versions_and_summary() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let first = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let second = fx
        .gateway(&format!("b{suffix}"), "LIVE", "AGGREGATOR")
        .await;
    let v1 = fx.version(first, user, 1, "LIVE").await;
    let v2 = fx.version(first, user, 2, "PENDING_APPROVAL").await;
    fx.activate(first, v1).await;
    let credential = fx
        .credential_set(first, "LIVE", "ext-1", "VERIFIED", json!([]), "MTLS-MARKER")
        .await;
    let rail = fx
        .rail(&suffix, "OTP_PULL", false, 1, Decimal::new(1, 0))
        .await;
    let _route = fx.route(rail, first, 1).await;
    let rail2 = fx
        .rail(
            &format!("b{suffix}"),
            "REDIRECT",
            true,
            2,
            Decimal::new(2, 0),
        )
        .await;
    let route2 = fx.route(rail2, second, 2).await;
    fx.route_health_override(
        route2,
        "DEGRADED",
        Utc::now().naive_utc() + ChronoDuration::hours(1),
        user,
    )
    .await;

    // Search the fixture's own suffix: the shared `gw-` prefix matches rows left by earlier runs
    // and the fixture can fall outside the first page on an accumulated scratch database.
    let (status, body) = call(super::gateways::list(
        &state,
        &request(&format!(
            "/internal/admin/gateways?pageSize=50&search={suffix}"
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["total"].as_i64().unwrap_or(0),
        2,
        "both fixture gateways"
    );
    // An out-of-range page keeps the filtered total (the count fallback) and returns no rows.
    let (status, beyond) = call(super::gateways::list(
        &state,
        &request(&format!(
            "/internal/admin/gateways?pageSize=50&search={suffix}&page=100000"
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{beyond}");
    assert_eq!(beyond["total"].as_i64().unwrap_or(0), 2);
    assert!(beyond["gateways"].as_array().is_some_and(Vec::is_empty));
    let row = body["gateways"]
        .as_array()
        .expect("gateways array")
        .iter()
        .find(|row| row["id"] == first.to_string())
        .expect("fixture gateway in the list");
    assert_eq!(row["versionCount"], 2);
    assert_eq!(row["activeVersion"]["versionNumber"], 1);
    assert_eq!(row["pendingVersion"]["versionNumber"], 2);
    assert_eq!(row["pendingVersion"]["id"], v2.to_string());
    assert_eq!(row["routeCount"], 1);
    assert_eq!(row["credentialSetCount"], 1);
    assert_eq!(row["_count"]["credentialSets"], 1);
    assert_eq!(row["routeHealth"]["healthy"], 1);
    assert_eq!(row["routeHealth"]["openBreaker"], 0);
    assert_eq!(row["country"], "LY");
    assert_eq!(row["aliases"][0], "alias");
    assert_eq!(row["versions"].as_array().unwrap().len(), 2);

    // Filters, pagination and sort.
    let (status, body) = call(super::gateways::list(
        &state,
        &request(&format!(
            "/internal/admin/gateways?search={suffix}&kind=DIRECT&status=DRAFT"
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["total"], 1);
    assert_eq!(body["gateways"][0]["id"], first.to_string());

    let (status, page_two) = call(super::gateways::list(
        &state,
        &request("/internal/admin/gateways?pageSize=1&page=2&sortKey=code&sortDirection=asc"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(page_two["page"], 2);
    assert_eq!(page_two["pageSize"], 1);
    assert_eq!(page_two["gateways"].as_array().unwrap().len(), 1);

    let (status, detail) = call(super::gateways::detail(
        &state,
        &request(&format!("/internal/admin/gateways/{first}")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{detail}");
    let gateway = &detail["gateway"];
    assert_eq!(gateway["id"], first.to_string());
    assert_eq!(gateway["versions"].as_array().unwrap().len(), 2);
    assert!(
        gateway["versions"][0].get("snapshotCiphertext").is_none(),
        "the detail projection must not expose the snapshot ciphertext"
    );
    let credential_row = gateway["credentialSets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == credential.to_string())
        .expect("credential set in gateway detail");
    assert_eq!(credential_row["gatewayCode"], gateway["code"]);
    assert_eq!(credential_row["status"], "VERIFIED");

    let (status, versions) = call(super::gateways::versions(
        &state,
        &request(&format!("/internal/admin/gateways/{first}/versions")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(versions["versions"].as_array().unwrap().len(), 2);
    assert_eq!(versions["versions"][0]["versionNumber"], 2);

    let (status, summary) = call(super::gateways::summary(
        &state,
        &request("/internal/admin/gateways/summary"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert!(summary["total"].as_i64().unwrap_or(0) >= 2);
    assert!(summary["pendingVersions"].as_i64().unwrap_or(0) >= 1);
    assert!(summary["byStatus"].is_object());
    // The merged distributions must equal the direct grouped counts.
    let direct_status: Vec<(String, i64)> =
        sqlx::query_as("SELECT status::text, count(*)::bigint FROM gateways GROUP BY status")
            .fetch_all(&state.pools.main)
            .await
            .expect("direct gateway status");
    for (label, count) in &direct_status {
        assert_eq!(
            summary["byStatus"][label.as_str()],
            serde_json::json!(count)
        );
    }
    let status_total: i64 = summary["byStatus"]
        .as_object()
        .map(|rows| rows.values().filter_map(Value::as_i64).sum())
        .unwrap_or(-1);
    assert_eq!(summary["total"].as_i64(), Some(status_total));
    let direct_pending: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM gateway_versions WHERE state = 'PENDING_APPROVAL'",
    )
    .fetch_one(&state.pools.main)
    .await
    .expect("direct pending versions");
    assert_eq!(
        summary["pendingVersions"],
        serde_json::json!(direct_pending)
    );
    let direct_kind: Vec<(String, i64)> =
        sqlx::query_as("SELECT kind::text, count(*)::bigint FROM gateways GROUP BY kind")
            .fetch_all(&state.pools.main)
            .await
            .expect("direct gateway kind");
    for (label, count) in &direct_kind {
        assert_eq!(summary["byKind"][label.as_str()], serde_json::json!(count));
    }
    let direct_health: Vec<(String, i64)> = sqlx::query_as(
        "SELECT health_state::text, count(*)::bigint FROM rail_routes GROUP BY health_state",
    )
    .fetch_all(&state.pools.main)
    .await
    .expect("direct route health states");
    let healthy = direct_health
        .iter()
        .find(|(state, _)| state == "HEALTHY")
        .map(|(_, count)| *count)
        .unwrap_or(0);
    assert_eq!(summary["routes"]["healthy"], serde_json::json!(healthy));

    let (status, missing) = call(super::gateways::detail(
        &state,
        &request(&random_path("/internal/admin/gateways")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 404);
    assert_eq!(missing["code"], "GATEWAY_NOT_FOUND");

    let (status, missing_versions) = call(super::gateways::versions(
        &state,
        &request(&format!(
            "{}/versions",
            random_path("/internal/admin/gateways")
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(missing_versions["versions"].as_array().unwrap().len(), 0);

    fx.cleanup().await;
}

#[tokio::test]
async fn gateway_version_detail_projection_matches_the_wizard_contract() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let version = fx.version(gateway, user, 1, "DRAFT").await;
    let rail = fx
        .rail(&suffix, "OTP_PULL", false, 1, Decimal::new(1, 0))
        .await;
    let _field = fx.rail_field(rail, "phone", 0).await;
    let route = fx.route(rail, gateway, 7).await;
    let _widget = fx.widget(route).await;
    let _redirect = fx.redirect(route).await;
    let _poll = fx.poll(route).await;
    let _credential = fx
        .credential_set(gateway, "LIVE", "ext-v", "VERIFIED", json!([]), "MTLS")
        .await;

    sqlx::query(
        "INSERT INTO gateway_environments
           (id, gateway_version_id, env, base_urls, allowed_hosts, inbound_ip_allowlist, outbound_egress_ips, updated_at)
         VALUES ($1, $2, 'LIVE', '{\"LIVE\":\"https://gw.example\",\"SANDBOX\":\"https://sb.example\"}'::jsonb,
                 '[\"gw.example\"]'::jsonb, '[\"10.0.0.0/8\"]'::jsonb, '[]'::jsonb, now())",
    )
    .bind(Uuid::now_v7())
    .bind(version)
    .execute(&fx.pool)
    .await
    .expect("insert environment");
    sqlx::query(
        "INSERT INTO gateway_auth
           (id, gateway_version_id, env, method, auth_apply, refresh_config_json, updated_at)
         VALUES ($1, $2, 'LIVE', 'TOKEN_ENDPOINT', 'HEADER',
                 '{\"tokenUrl\":\"https://gw.example/token\",\"clientIdRef\":\"client-id\",\"clientSecretRef\":\"client-secret\",\"extraHeaders\":[{\"key\":\"X\",\"value\":\"1\"}]}'::jsonb, now())",
    )
    .bind(Uuid::now_v7())
    .bind(version)
    .execute(&fx.pool)
    .await
    .expect("insert auth");
    sqlx::query(
        "INSERT INTO gateway_settings
           (id, gateway_version_id, amount_scale, amount_precision, amount_rounding, amount_format,
            reference_format, session_ttl_seconds, otp_ttl_seconds, otp_resend_cooldown_seconds, updated_at)
         VALUES ($1, $2, 2, 3, 'HALF_UP', 'DECIMAL', '{}'::jsonb, 3600, 300, 30, now())",
    )
    .bind(Uuid::now_v7())
    .bind(version)
    .execute(&fx.pool)
    .await
    .expect("insert setting");
    let crypto = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO crypto_profiles
           (id, gateway_version_id, name, purpose, algorithm, secret_key_ref, secret_key_encoding,
            canonicalization_mode, included_fields, excluded_fields, output_encoding, updated_at)
         VALUES ($1, $2, 'sig', 'OUTBOUND_SIGN', 'HMAC_SHA256', 'ref-1', 'HEX',
                 'SORTED_KEY_VALUE_AMP', '[\"amount\",\"currency\"]'::jsonb, '[]'::jsonb, 'HEX_LOWER', now())",
    )
    .bind(crypto)
    .bind(version)
    .execute(&fx.pool)
    .await
    .expect("insert crypto profile");
    let flow = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO flows (id, gateway_version_id, rail_id, phase, updated_at)
         VALUES ($1, $2, $3, 'INITIATE', now())",
    )
    .bind(flow)
    .bind(version)
    .bind(rail)
    .execute(&fx.pool)
    .await
    .expect("insert flow");
    sqlx::query(
        "INSERT INTO flow_steps
           (id, flow_id, order_index, type, method, url_template, side_effect, retry_policy, idempotency_config, updated_at)
         VALUES ($1, $2, 0, 'HTTP', 'POST', 'https://gw.example/pay', 'MOVES_MONEY', 'NEVER', '{}'::jsonb, now())",
    )
    .bind(Uuid::now_v7())
    .bind(flow)
    .execute(&fx.pool)
    .await
    .expect("insert flow step");
    sqlx::query(
        "INSERT INTO status_rules
           (id, gateway_version_id, phase, order_index, selector, op, value_json, canonical_status,
            canonical_error, canonical_substatus, updated_at)
         VALUES ($1, $2, 'VERIFY', 0, '$.status', 'EQUALS', '\"PAID\"'::jsonb, 'SUCCEEDED',
                 'PAID', 'OK', now())",
    )
    .bind(Uuid::now_v7())
    .bind(version)
    .execute(&fx.pool)
    .await
    .expect("insert status rule");
    sqlx::query(
        "INSERT INTO error_maps
           (id, gateway_version_id, gateway_code, canonical_error, classification, retryable,
            customer_message_ar, customer_message_en, updated_at)
         VALUES ($1, $2, 'OTP_WRONG', 'OTP_INVALID', 'RETRYABLE_OTP', true, 'خطأ', 'Wrong code', now())",
    )
    .bind(Uuid::now_v7())
    .bind(version)
    .execute(&fx.pool)
    .await
    .expect("insert error map");
    sqlx::query(
        "INSERT INTO confirmation_channels
           (id, gateway_version_id, route_id, type, path_token, crypto_profile_id, verify_method,
            body_format, event_map, must_inquire, updated_at)
         VALUES ($1, $2, $3, 'POLL', $4, $5, 'NONE_PLUS_INQUIRY', 'JSON',
                 '[{\"event\":\"PAID\",\"canonical\":\"SUCCEEDED\"}]'::jsonb, true, now())",
    )
    .bind(Uuid::now_v7())
    .bind(version)
    .bind(route)
    .bind(format!("chan-{}", Uuid::now_v7().simple()))
    .bind(crypto)
    .execute(&fx.pool)
    .await
    .expect("insert confirmation channel");

    let (status, body) = call(super::versions::detail(
        &state,
        &request(&format!("/internal/admin/gateway-versions/{version}")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["versionNumber"], 1);
    assert_eq!(
        body["identity"]["code"],
        format!("gw-{suffix}-{}", &gateway.simple().to_string()[..8])
    );
    assert_eq!(body["identity"]["country"], "LY");
    assert_eq!(body["environments"][0]["env"], "LIVE");
    assert_eq!(body["environments"][0]["baseUrl"], "https://gw.example");
    assert_eq!(body["environments"][0]["allowedHosts"][0], "gw.example");
    assert_eq!(body["auth"]["method"], "TOKEN_ENDPOINT");
    assert_eq!(body["auth"]["tokenUrl"], "https://gw.example/token");
    assert_eq!(body["auth"]["extraHeaders"][0]["key"], "X");
    assert_eq!(body["credentialSets"][0]["label"], "ext-v");
    assert_eq!(body["credentialSets"][0]["secret"], "");
    let rail_code: String = sqlx::query_scalar("SELECT code FROM rails WHERE id = $1")
        .bind(rail)
        .fetch_one(&fx.pool)
        .await
        .expect("rail code");
    assert_eq!(body["rails"][0]["code"], rail_code);
    assert_eq!(body["rails"][0]["fields"][0]["fieldKey"], "phone");
    assert_eq!(body["rails"][0]["fields"][0]["inputType"], "phone");
    assert_eq!(body["rails"][0]["fields"][0]["normalizer"], "NONE");
    assert_eq!(body["rails"][0]["capabilities"][0], "OTP");
    assert_eq!(body["cryptoProfiles"][0]["keyEncoding"], "hex");
    assert_eq!(body["cryptoProfiles"][0]["secretRef"], "ref-1");
    assert_eq!(body["flows"][0]["phase"], "INITIATE");
    assert_eq!(body["flows"][0]["steps"][0]["order"], 0);
    assert_eq!(body["flows"][0]["steps"][0]["name"], "POST");
    assert_eq!(body["statusRules"][0]["terminal"], json!(true));
    assert_eq!(body["errorMaps"][0]["otpRetryable"], json!(true));
    assert_eq!(body["confirmationChannels"][0]["kind"], "INQUIRY_POLL");
    assert_eq!(
        body["confirmationChannels"][0]["eventMap"][0]["event"],
        "PAID"
    );
    assert_eq!(body["confirmationChannels"][0]["mustInquire"], json!(true));
    let kinds: Vec<&str> = body["clientActions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|action| action["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"RENDER_EMBEDDED"));
    assert!(kinds.contains(&"HTTP_REDIRECT"));
    let redirect = body["clientActions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|action| action["kind"] == "HTTP_REDIRECT")
        .unwrap();
    assert_eq!(redirect["redirectMethod"], "POST_FORM");
    assert_eq!(redirect["redirectUrl"], "redirect_url");
    assert_eq!(body["pollPolicies"][0]["maxAttempts"], 3);
    assert_eq!(body["pollPolicies"][0]["backoffSchedule"][1], 10);
    assert_eq!(body["amountPipeline"]["scale"], 2);
    assert_eq!(body["amountPipeline"]["currency"], "LYD");
    assert_eq!(body["costModel"]["flatFee"], "0.5000");
    assert_eq!(body["statementMapping"]["format"], "CSV");

    let (status, missing) = call(super::versions::detail(
        &state,
        &request(&random_path("/internal/admin/gateway-versions")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 404);
    assert_eq!(missing["code"], "GATEWAY_VERSION_NOT_FOUND");

    // Remove the child rows touched here before the cascade-limited cleanup.
    sqlx::query("DELETE FROM confirmation_channels WHERE gateway_version_id = $1")
        .bind(version)
        .execute(&fx.pool)
        .await
        .ok();
    sqlx::query("DELETE FROM error_maps WHERE gateway_version_id = $1")
        .bind(version)
        .execute(&fx.pool)
        .await
        .ok();
    sqlx::query("DELETE FROM status_rules WHERE gateway_version_id = $1")
        .bind(version)
        .execute(&fx.pool)
        .await
        .ok();
    sqlx::query("DELETE FROM flow_steps WHERE flow_id = $1")
        .bind(flow)
        .execute(&fx.pool)
        .await
        .ok();
    sqlx::query("DELETE FROM flows WHERE gateway_version_id = $1")
        .bind(version)
        .execute(&fx.pool)
        .await
        .ok();
    sqlx::query("DELETE FROM crypto_profiles WHERE gateway_version_id = $1")
        .bind(version)
        .execute(&fx.pool)
        .await
        .ok();
    sqlx::query("DELETE FROM gateway_settings WHERE gateway_version_id = $1")
        .bind(version)
        .execute(&fx.pool)
        .await
        .ok();
    sqlx::query("DELETE FROM gateway_auth WHERE gateway_version_id = $1")
        .bind(version)
        .execute(&fx.pool)
        .await
        .ok();
    sqlx::query("DELETE FROM gateway_environments WHERE gateway_version_id = $1")
        .bind(version)
        .execute(&fx.pool)
        .await
        .ok();

    fx.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Rails
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn rails_list_detail_and_summary() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let first = fx
        .rail(&suffix, "OTP_PULL", false, 11, Decimal::new(1, 0))
        .await;
    let second = fx
        .rail(
            &format!("b{suffix}"),
            "REDIRECT",
            true,
            12,
            Decimal::new(50, 0),
        )
        .await;
    let _f1 = fx.rail_field(first, "phone", 1).await;
    let _f2 = fx.rail_field(first, "otp", 2).await;
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let route = fx.route(first, gateway, 1).await;
    let user = fx.user().await;
    fx.route_health_override(
        route,
        "DEGRADED",
        Utc::now().naive_utc() + ChronoDuration::hours(1),
        user,
    )
    .await;

    let (status, body) = call(super::rails::list(
        &state,
        &request(&format!("/internal/admin/rails?search=rail-{suffix}")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 1);
    let rail = &body["rails"][0];
    assert_eq!(rail["id"], first.to_string());
    assert_eq!(rail["fieldCount"], 2);
    assert_eq!(rail["fields"].as_array().unwrap().len(), 2);
    assert_eq!(rail["fields"][0]["key"], "phone");
    assert_eq!(rail["_count"]["routes"], 1);
    assert_eq!(rail["routeHealth"]["degraded"], 1);
    assert_eq!(rail["routeHealth"]["active"], 1);
    assert_eq!(rail["minAmount"], "1");
    assert_eq!(rail["capabilities"]["OTP"], json!(true));

    let (status, blocked) = call(super::rails::list(
        &state,
        &request(&format!(
            "/internal/admin/rails?blocked=true&search=rail-b{suffix}"
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(blocked["total"], 1);
    assert_eq!(blocked["rails"][0]["id"], second.to_string());

    let (status, ranged) = call(super::rails::list(
        &state,
        &request(&format!(
            "/internal/admin/rails?amountMin=40&amountMax=60&search=b{suffix}"
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(ranged["total"], 1);
    assert_eq!(ranged["rails"][0]["id"], second.to_string());

    let (status, paged) = call(super::rails::list(
        &state,
        &request("/internal/admin/rails?pageSize=1&page=2"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(paged["page"], 2);
    assert_eq!(paged["rails"].as_array().unwrap().len(), 1);

    // The list carries its filtered total on the page; an out-of-range page falls back to the
    // count statement and still reports the same total.
    let direct_rails: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM rails")
        .fetch_one(&fx.pool)
        .await
        .expect("direct rails count");
    assert!(direct_rails >= 2, "the fixture creates two rails");
    let (status, wide) = call(super::rails::list(
        &state,
        &request("/internal/admin/rails?page=1&pageSize=25"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{wide}");
    assert_eq!(wide["total"], json!(direct_rails));
    let (status, beyond) = call(super::rails::list(
        &state,
        &request("/internal/admin/rails?page=100000&pageSize=25"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{beyond}");
    assert_eq!(beyond["total"], json!(direct_rails));
    assert_eq!(beyond["rails"].as_array().map(Vec::len), Some(0));

    let (status, detail) = call(super::rails::detail(
        &state,
        &request(&format!("/internal/admin/rails/{first}")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(detail["rail"]["fields"].as_array().unwrap().len(), 2);
    assert_eq!(detail["rail"]["routes"].as_array().unwrap().len(), 1);
    assert_eq!(
        detail["rail"]["routes"][0]["gatewayId"],
        gateway.to_string()
    );

    let (status, summary) = call(super::rails::summary(
        &state,
        &request("/internal/admin/rails/summary"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert!(summary["total"].as_i64().unwrap_or(0) >= 2);
    assert!(summary["blocked"].as_i64().unwrap_or(0) >= 1);
    assert!(summary["byMode"].is_object());
    assert!(summary["routes"].is_object());
    // The merged rail summary must equal the direct grouped counts.
    let (direct_total, direct_blocked): (i64, i64) = sqlx::query_as(
        "SELECT count(*)::bigint, count(*) FILTER (WHERE blocked)::bigint FROM rails",
    )
    .fetch_one(&state.pools.main)
    .await
    .expect("direct rail totals");
    assert_eq!(summary["total"], serde_json::json!(direct_total));
    assert_eq!(summary["blocked"], serde_json::json!(direct_blocked));
    assert_eq!(
        summary["active"],
        serde_json::json!(direct_total - direct_blocked)
    );
    let direct_modes: Vec<(String, i64)> = sqlx::query_as(
        "SELECT collection_mode::text, count(*)::bigint FROM rails GROUP BY collection_mode",
    )
    .fetch_all(&state.pools.main)
    .await
    .expect("direct rail modes");
    for (label, count) in &direct_modes {
        assert_eq!(summary["byMode"][label.as_str()], serde_json::json!(count));
    }

    let (status, missing) = call(super::rails::detail(
        &state,
        &request(&random_path("/internal/admin/rails")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 404);
    assert_eq!(missing["code"], "RAIL_NOT_FOUND");

    fx.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Routes and route health
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn routes_list_detail_and_health_reads() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let rail = fx
        .rail(&suffix, "OTP_PULL", false, 1, Decimal::new(1, 0))
        .await;
    let gateway = fx.gateway(&suffix, "LIVE", "DIRECT").await;
    let active = fx.route(rail, gateway, 5).await;
    let expired_rail = fx
        .rail(
            &format!("b{suffix}"),
            "REDIRECT",
            false,
            2,
            Decimal::new(1, 0),
        )
        .await;
    let expired = fx.route(expired_rail, gateway, 6).await;
    fx.route_health_override(
        active,
        "DEGRADED",
        Utc::now().naive_utc() + ChronoDuration::hours(1),
        user,
    )
    .await;
    fx.route_health_override(
        expired,
        "HEALTHY",
        Utc::now().naive_utc() - ChronoDuration::hours(1),
        user,
    )
    .await;
    // The expired override still has the stored health_state HEALTHY, but the computed state is
    // OPEN_BREAKER: effectiveRouteHealth must fall back to the computed state.
    sqlx::query(
        "UPDATE rail_routes SET health_computed_state = 'DEGRADED'::\"HealthState\" WHERE id = $1",
    )
    .bind(expired)
    .execute(&fx.pool)
    .await
    .expect("set computed health");

    let sample = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO gateway_health_samples
           (id, route_id, window_start, definitive_failures, ambiguous_unknowns, rate_limits_429,
            ignored_outcomes, successes, p50_ms, p95_ms, p99_ms, updated_at)
         VALUES ($1, $2, now() - interval '5 minutes', 2, 1, 0, 0, 8, 100, 250, 400, now())",
    )
    .bind(sample)
    .bind(active)
    .execute(&fx.pool)
    .await
    .expect("insert health sample");
    fx.samples.push(sample);
    let probe = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO route_health_probes
           (id, route_id, method, status, reason, latency_ms)
         VALUES ($1, $2, 'CREDENTIAL_CHECK', 'PASSED', 'ok', 42)",
    )
    .bind(probe)
    .bind(active)
    .execute(&fx.pool)
    .await
    .expect("insert health probe");
    fx.probes.push(probe);
    let event = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO route_health_events
           (id, route_id, from_state, to_state, source, reason, actor_user_id)
         VALUES ($1, $2, 'HEALTHY', 'DEGRADED', 'OVERRIDE', 'operator', $3)",
    )
    .bind(event)
    .bind(active)
    .bind(user)
    .execute(&fx.pool)
    .await
    .expect("insert health event");
    fx.events.push(event);

    let (status, body) = call(super::route_health::list(
        &state,
        &request(&format!(
            "/internal/admin/routes?search={suffix}&railId={rail}&status=ACTIVE"
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 1);
    let row = &body["routes"][0];
    assert_eq!(row["id"], active.to_string());
    assert_eq!(row["healthState"], "DEGRADED");
    assert_eq!(row["healthComputedState"], "OPEN_BREAKER");
    assert_eq!(row["railCode"], row["rail"]["code"]);
    assert_eq!(row["railName"], row["rail"]["nameEn"]);
    assert_eq!(row["gatewayCode"], row["gateway"]["code"]);
    assert_eq!(row["gatewayName"], row["gateway"]["name"]);
    assert_eq!(row["minAmount"], "0");

    let (status, expired_row) = call(super::route_health::list(
        &state,
        &request(&format!("/internal/admin/routes?railId={expired_rail}")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(expired_row["routes"][0]["healthState"], "DEGRADED");

    let (status, page_two) = call(super::route_health::list(
        &state,
        &request("/internal/admin/routes?pageSize=1&page=1&sortKey=priority&sortDirection=asc"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(page_two["pageSize"], 1);
    assert_eq!(page_two["routes"].as_array().unwrap().len(), 1);

    let (status, detail) = call(super::route_health::detail(
        &state,
        &request(&format!("/internal/admin/routes/{active}")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(detail["route"]["id"], active.to_string());
    assert_eq!(detail["route"]["rail"]["nameEn"], row["railName"]);
    assert_eq!(detail["route"]["gateway"]["code"], row["gatewayCode"]);

    let (status, health) = call(super::route_health::health(
        &state,
        &request(&format!("/internal/admin/routes/{active}/health")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{health}");
    assert_eq!(health["routeId"], active.to_string());
    assert_eq!(health["rail"]["code"], row["rail"]["code"]);
    assert_eq!(health["gateway"]["code"], row["gateway"]["code"]);
    assert_eq!(health["health"]["effectiveState"], "DEGRADED");
    assert_eq!(health["health"]["computedState"], "OPEN_BREAKER");
    assert_eq!(health["health"]["overrideSetBy"], user.to_string());
    assert!(health["health"]["overrideSetByName"].is_string());
    assert_eq!(health["samples"].as_array().unwrap().len(), 1);
    assert_eq!(health["samples"][0]["successes"], 8);
    assert_eq!(health["probes"].as_array().unwrap().len(), 1);
    assert_eq!(health["probes"][0]["status"], "PASSED");
    assert_eq!(health["events"].as_array().unwrap().len(), 1);
    assert_eq!(health["events"][0]["toState"], "DEGRADED");
    assert_eq!(health["canary"]["percent"], 5);
    assert_eq!(health["policy"]["sampleBucketSeconds"], 300);

    let (status, summary) = call(super::route_health::summary(
        &state,
        &request("/internal/admin/routes/summary"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert!(summary["total"].as_i64().unwrap_or(0) >= 2);
    assert!(summary["byStatus"].is_object());
    assert!(summary["byHealth"].is_object());
    assert!(summary["railGatewayPairs"].as_i64().unwrap_or(0) >= 2);
    // The SQL effective-health CASE must reproduce the helper's counts exactly.
    let total = summary["total"].as_i64().unwrap_or(-1);
    let status_total: i64 = summary["byStatus"]
        .as_object()
        .map(|rows| rows.values().filter_map(Value::as_i64).sum())
        .unwrap_or(-1);
    assert_eq!(status_total, total);
    let health_total: i64 = summary["byHealth"]
        .as_object()
        .map(|rows| rows.values().filter_map(Value::as_i64).sum())
        .unwrap_or(-1);
    assert_eq!(health_total, total);
    let direct: Vec<(String, i64)> = sqlx::query_as(
        "SELECT effective, count(*)::bigint FROM (
            SELECT CASE
                WHEN health_override_state IS NOT NULL
                     AND (health_override_expires_at IS NULL OR health_override_expires_at > now())
                    THEN health_override_state::text
                ELSE health_computed_state::text
            END AS effective
              FROM rail_routes
        ) rows GROUP BY effective",
    )
    .fetch_all(&state.pools.main)
    .await
    .expect("effective health counts");
    for (state_name, count) in direct {
        assert_eq!(
            summary["byHealth"][state_name.as_str()]
                .as_i64()
                .unwrap_or(0),
            count,
            "byHealth[{state_name}] must match the direct CASE count"
        );
    }

    let (status, missing) = call(super::route_health::detail(
        &state,
        &request(&random_path("/internal/admin/routes")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 404);
    assert_eq!(missing["code"], "ROUTE_NOT_FOUND");

    let (status, missing_health) = call(super::route_health::health(
        &state,
        &request(&format!("{}/health", random_path("/internal/admin/routes"))),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 404);
    assert_eq!(missing_health["code"], "ROUTE_NOT_FOUND");

    // The per-gateway health read batches samples and daily volumes for all its routes in one
    // statement each; the per-route payload must still show the inserted sample.
    let gateway_health = super::super::admin_extras::gateways::gateway_health(
        &state,
        &request(&format!("/internal/admin/gateways/{gateway}/health")),
        None,
    )
    .await
    .expect("gateway health");
    let health_routes = gateway_health["routes"]
        .as_array()
        .expect("health routes array");
    let active_health = health_routes
        .iter()
        .find(|entry| entry["routeId"] == active.to_string())
        .expect("active route health");
    let samples = active_health["samples"].as_array().expect("samples");
    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0]["successes"], 8);
    assert_eq!(samples[0]["definitiveFailures"], 2);
    assert!(
        gateway_health["summary"]["successRate24h"].is_number()
            || gateway_health["summary"]["successRate24h"].is_string()
    );
    assert!(active_health["dailyVolume"].is_array());

    fx.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Credential sets
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn credential_sets_never_expose_secrets() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let secret_marker = format!("SECRET-MARKER-{}", Uuid::now_v7().simple());
    let mtls_marker = format!("MTLS-MARKER-{}", Uuid::now_v7().simple());
    let first = fx
        .credential_set(
            gateway,
            "LIVE",
            &format!("external-{suffix}"),
            "VERIFIED",
            json!([
                {"key": "apiKey", "type": "API_KEY", "value": secret_marker, "isSecret": true, "secretVersion": 1},
                {"key": "merchantId", "type": "STRING", "value": "public-value", "isSecret": false, "secretVersion": 1}
            ]),
            &mtls_marker,
        )
        .await;
    let _second = fx
        .credential_set(
            gateway,
            "SANDBOX",
            &format!("sandbox-{suffix}"),
            "UNTESTED",
            json!([]),
            "x",
        )
        .await;

    let gateway_code = format!("gw-{suffix}-{}", &gateway.simple().to_string()[..8]);
    let (status, list) = call(super::credentials::list(
        &state,
        &request(&format!(
            "/internal/admin/credential-sets?search={suffix}&gatewayCode={gateway_code}"
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{list}");
    assert_eq!(list["total"], 2);
    let rendered = serde_json::to_string(&list).unwrap();
    assert!(
        !rendered.contains(&secret_marker),
        "the secret value leaked"
    );
    assert!(
        !rendered.contains(&mtls_marker),
        "the mTLS ciphertext leaked"
    );
    assert!(list["credentialSets"][0].get("entriesCiphertext").is_none());
    assert!(list["credentialSets"][0]
        .get("mtlsCertCiphertext")
        .is_none());
    assert_eq!(list["credentialSets"][0]["gatewayCode"], gateway_code);

    let (status, filtered) = call(super::credentials::list(
        &state,
        &request(&format!(
            "/internal/admin/credential-sets?env=SANDBOX&search={suffix}"
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(filtered["total"], 1);
    assert_eq!(filtered["credentialSets"][0]["env"], "SANDBOX");

    let (status, paged) = call(super::credentials::list(
        &state,
        &request("/internal/admin/credential-sets?pageSize=1&page=1"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert!(paged["total"].as_i64().unwrap_or(0) >= 2);
    assert_eq!(paged["credentialSets"].as_array().unwrap().len(), 1);

    let (status, detail) = call(super::credentials::detail(
        &state,
        &request(&format!("/internal/admin/credential-sets/{first}")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{detail}");
    let rendered = serde_json::to_string(&detail).unwrap();
    assert!(!rendered.contains(&secret_marker));
    assert!(!rendered.contains(&mtls_marker));
    assert!(detail.get("entriesCiphertext").is_none());
    assert!(detail.get("mtlsCertCiphertext").is_none());
    assert_eq!(detail["entries"][0]["key"], "apiKey");
    assert_eq!(detail["entries"][0]["value"], "[REDACTED]");
    assert_eq!(detail["entries"][0]["isSecret"], json!(true));
    assert_eq!(detail["entries"][1]["value"], "[WRITE_ONLY]");
    assert_eq!(detail["entries"][1]["isSecret"], json!(false));

    let (status, missing) = call(super::credentials::detail(
        &state,
        &request(&random_path("/internal/admin/credential-sets")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 404);
    assert_eq!(missing["code"], "CREDENTIAL_SET_NOT_FOUND");

    fx.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Commission profiles and velocity rules
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn commission_profiles_and_velocity_rules_reads() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let rail_code = format!("rail-{suffix}");
    let profile = fx.commission_profile(&rail_code).await;
    let _approval = fx
        .approval("COMMISSION_PROFILE", &profile.to_string(), user)
        .await;
    let rule = fx.velocity_rule().await;
    let _approval = fx.approval("VELOCITY_RULE", &rule.to_string(), user).await;

    let (status, body) = call(super::pricing::commission_profiles(
        &state,
        &request("/internal/admin/commission-profiles"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{body}");
    let row = body["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == profile.to_string())
        .expect("profile in the list");
    assert_eq!(row["railCode"], rail_code);
    assert_eq!(row["calcType"], "TIERED");
    assert_eq!(row["flatFee"], "0.5");
    assert_eq!(row["percentageRate"], "1.25");
    assert_eq!(row["minFee"], "0.1");
    assert_eq!(row["maxFee"], "9");
    assert_eq!(row["tiersJson"][0]["flatFee"], "0.5000");
    assert!(row["pendingApprovalId"].is_string());

    let (status, summary) = call(super::pricing::commission_summary(
        &state,
        &request("/internal/admin/commission-profiles/summary"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert!(summary["summary"]["total"].as_i64().unwrap_or(0) >= 1);
    assert!(summary["summary"]["pendingLifecycle"].as_i64().unwrap_or(0) >= 1);
    assert!(summary["summary"]["byCalcType"].is_object());
    // The grouped summary must equal the direct counts and sums.
    let summary = &summary["summary"];
    let direct_profiles: i64 =
        sqlx::query_scalar("SELECT count(*)::bigint FROM commission_profiles")
            .fetch_one(&state.pools.main)
            .await
            .expect("commission profiles");
    assert_eq!(summary["total"], json!(direct_profiles));
    let sum_groups = |key: &str| -> i64 {
        summary[key]
            .as_object()
            .map(|groups| groups.values().filter_map(Value::as_i64).sum())
            .unwrap_or(-1)
    };
    assert_eq!(sum_groups("byCalcType"), direct_profiles);
    assert_eq!(sum_groups("byRail"), direct_profiles);
    let direct_pending: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM commission_profiles cp
          WHERE EXISTS (SELECT 1 FROM approval_requests ar
                         WHERE ar.subject_type = 'COMMISSION_PROFILE'
                           AND ar.subject_id = cp.id::text
                           AND ar.state IN ('DRAFT','PENDING_REVIEW'))",
    )
    .fetch_one(&state.pools.main)
    .await
    .expect("pending commission profiles");
    assert_eq!(summary["pendingLifecycle"], json!(direct_pending));

    let (status, history) = call(super::pricing::commission_history(
        &state,
        &request(&format!(
            "/internal/admin/commission-profiles/{profile}/history"
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert!(history["history"].is_array());

    let (status, missing) = call(super::pricing::commission_history(
        &state,
        &request(&format!(
            "{}/history",
            random_path("/internal/admin/commission-profiles")
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 404);
    assert_eq!(missing["code"], "COMMISSION_PROFILE_NOT_FOUND");

    let (status, rules) = call(super::pricing::velocity_rules(
        &state,
        &request("/internal/admin/velocity-rules"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{rules}");
    let rule_row = rules["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == rule.to_string())
        .expect("rule in the list");
    assert_eq!(rule_row["scopeType"], "END_CLIENT_IP");
    assert_eq!(rule_row["action"], "REJECT");
    assert_eq!(rule_row["maxAmount"], "5000");
    assert_eq!(rule_row["active"], json!(true));
    assert!(rule_row["pendingApprovalId"].is_string());

    let (status, summary) = call(super::pricing::velocity_summary(
        &state,
        &request("/internal/admin/velocity-rules/summary"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert!(summary["summary"]["total"].as_i64().unwrap_or(0) >= 1);
    assert!(summary["summary"]["reject"].as_i64().unwrap_or(0) >= 1);
    assert!(
        summary["summary"]["longestWindowSeconds"]
            .as_i64()
            .unwrap_or(0)
            >= 3600
    );
    let summary = &summary["summary"];
    let direct_rules: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM velocity_rules")
        .fetch_one(&state.pools.main)
        .await
        .expect("velocity rules");
    assert_eq!(summary["total"], json!(direct_rules));
    let sum_groups = |key: &str| -> i64 {
        summary[key]
            .as_object()
            .map(|groups| groups.values().filter_map(Value::as_i64).sum())
            .unwrap_or(-1)
    };
    assert_eq!(sum_groups("byScopeType"), direct_rules);
    assert_eq!(sum_groups("byAction"), direct_rules);
    let direct_longest: i64 =
        sqlx::query_scalar("SELECT COALESCE(max(window_seconds), 0)::bigint FROM velocity_rules")
            .fetch_one(&state.pools.main)
            .await
            .expect("longest velocity window");
    assert_eq!(summary["longestWindowSeconds"], json!(direct_longest));

    let (status, history) = call(super::pricing::velocity_history(
        &state,
        &request(&format!("/internal/admin/velocity-rules/{rule}/history")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert!(history["history"].is_array());

    let (status, missing) = call(super::pricing::velocity_history(
        &state,
        &request(&format!(
            "{}/history",
            random_path("/internal/admin/velocity-rules")
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 404);
    assert_eq!(missing["code"], "VELOCITY_RULE_NOT_FOUND");

    fx.cleanup().await;
}

// ---------------------------------------------------------------------------------------------
// Gateway inquiries
// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn gateway_inquiries_list_summary_and_detail() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "LIVE", "DIRECT").await;
    let version = fx.version(gateway, user, 1, "LIVE").await;
    let rail = fx
        .rail(&suffix, "OTP_PULL", false, 1, Decimal::new(1, 0))
        .await;
    let route = fx.route(rail, gateway, 1).await;
    let credential = fx
        .credential_set(
            gateway,
            "LIVE",
            &format!("ext-{suffix}"),
            "VERIFIED",
            json!([]),
            "x",
        )
        .await;
    let attempt = fx
        .attempt(
            gateway,
            version,
            rail,
            route,
            credential,
            &format!("rail-{suffix}"),
        )
        .await;
    let (_case, schedule) = fx.inquiry(attempt, user).await;
    fx.other_schedule_statuses(attempt).await;

    let reference: String =
        sqlx::query_scalar("SELECT reference FROM payment_attempts WHERE id = $1")
            .bind(attempt)
            .fetch_one(&fx.pool)
            .await
            .expect("attempt reference");
    let rail_code: String = sqlx::query_scalar("SELECT code FROM rails WHERE id = $1")
        .bind(rail)
        .fetch_one(&fx.pool)
        .await
        .expect("rail code");
    let gateway_code: String = sqlx::query_scalar("SELECT code FROM gateways WHERE id = $1")
        .bind(gateway)
        .fetch_one(&fx.pool)
        .await
        .expect("gateway code");
    let scheduled_email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(user)
        .fetch_one(&fx.pool)
        .await
        .expect("scheduler email");

    let (status, body) = call(super::inquiries::list(
        &state,
        &request(&format!(
            "/internal/admin/gateway-inquiries?attemptReference={reference}&status=SCHEDULED"
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["total"], 1);
    let row = &body["schedules"][0];
    assert_eq!(row["id"], schedule.to_string());
    assert_eq!(row["status"], "SCHEDULED");
    assert_eq!(row["source"], "OPERATOR_CASE");
    assert_eq!(row["attemptReference"], reference);
    assert_eq!(row["caseRef"], reference);
    assert_eq!(row["casePriority"], "P1");
    assert_eq!(row["caseType"], "MANUAL_REVIEW");
    assert_eq!(row["merchantName"], "Inquiry Trade");
    assert_eq!(row["railCode"], rail_code);
    assert_eq!(row["gatewayCode"], gateway_code);
    assert_eq!(row["gatewaySupportsStatusCheck"], json!(false));
    assert_eq!(row["amount"], "10");
    assert_eq!(row["currency"], "LYD");
    assert_eq!(row["attemptTerminal"], json!(false));
    assert_eq!(row["isOverdue"], json!(true));
    assert_eq!(row["canCancel"], json!(true));
    assert_eq!(row["canRunNow"], json!(true));
    assert_eq!(row["canRetry"], json!(false));
    assert_eq!(row["scheduledByEmail"], scheduled_email);

    let (status, by_gateway) = call(super::inquiries::list(
        &state,
        &request(&format!(
            "/internal/admin/gateway-inquiries?gatewayId={gateway}"
        )),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(by_gateway["total"], 4);
    assert_eq!(by_gateway["schedules"].as_array().unwrap().len(), 4);

    let (status, by_merchant) = call(super::inquiries::list(
        &state,
        &request("/internal/admin/gateway-inquiries?merchantName=Inquiry&pageSize=1"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    assert_eq!(by_merchant["schedules"].as_array().unwrap().len(), 1);

    let (status, summary) = call(super::inquiries::summary(
        &state,
        &request("/internal/admin/gateway-inquiries/summary"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200);
    let summary = &summary["summary"];
    assert!(summary["total"].as_i64().unwrap_or(0) >= 4);
    assert!(summary["scheduled"].as_i64().unwrap_or(0) >= 1);
    assert!(summary["overdue"].as_i64().unwrap_or(0) >= 1);
    assert!(summary["byStatus"]["SCHEDULED"].as_i64().unwrap_or(0) >= 1);
    // The merged summary statement: the status groups must sum to the total and the overdue
    // scalar must equal the direct count.
    let status_total: i64 = summary["byStatus"]
        .as_object()
        .map(|groups| groups.values().filter_map(Value::as_i64).sum())
        .unwrap_or(-1);
    assert_eq!(summary["total"].as_i64(), Some(status_total));
    let direct_overdue: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM gateway_inquiry_schedules
          WHERE status IN ('SCHEDULED','RETRYING') AND next_run_at <= now()",
    )
    .fetch_one(&state.pools.main)
    .await
    .expect("overdue schedules");
    assert_eq!(summary["overdue"].as_i64(), Some(direct_overdue));

    let (status, detail) = call(super::inquiries::detail(
        &state,
        &request(&format!("/internal/admin/gateway-inquiries/{schedule}")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{detail}");
    assert_eq!(detail["schedule"]["id"], schedule.to_string());
    assert!(detail["auditTrail"].is_array());

    let (status, missing) = call(super::inquiries::detail(
        &state,
        &request(&random_path("/internal/admin/gateway-inquiries")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 404);
    assert_eq!(missing["code"], "GATEWAY_INQUIRY_NOT_FOUND");

    fx.cleanup().await;
}

#[tokio::test]
async fn resolve_check_version_prefers_active_then_latest_live() {
    async fn resolve(
        pool: &sqlx::PgPool,
        gateway: Uuid,
        pinned: Option<&str>,
    ) -> Result<Option<Uuid>, pg_http::ApiError> {
        crate::routes::admin_writes::catalog::resolve_check_version(pool, gateway, pinned).await
    }

    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let live_old = fx.version(gateway, user, 1, "LIVE").await;
    let live_new = fx.version(gateway, user, 2, "LIVE").await;

    // Without an active version the newest LIVE version wins.
    let resolved = resolve(&fx.pool, gateway, None).await.expect("latest live");
    assert_eq!(resolved, Some(live_new));
    let direct_live: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM gateway_versions WHERE gateway_id = $1 AND state = 'LIVE'
              ORDER BY version_number DESC LIMIT 1",
    )
    .bind(gateway)
    .fetch_optional(&fx.pool)
    .await
    .expect("direct live version");
    assert_eq!(resolved, direct_live);

    // An active version wins over a newer LIVE one.
    fx.activate(gateway, live_old).await;
    let resolved = resolve(&fx.pool, gateway, None)
        .await
        .expect("active version");
    assert_eq!(resolved, Some(live_old));
    let direct_active: Option<Uuid> =
        sqlx::query_scalar("SELECT active_version_id FROM gateways WHERE id = $1")
            .bind(gateway)
            .fetch_optional(&fx.pool)
            .await
            .expect("direct active version");
    assert_eq!(resolved, direct_active);

    // A pinned version is returned as-is; unknown and malformed pins follow the route rules.
    assert_eq!(
        resolve(&fx.pool, gateway, Some(&live_new.to_string()))
            .await
            .expect("pinned"),
        Some(live_new)
    );
    assert_eq!(
        resolve(&fx.pool, gateway, Some(&Uuid::new_v4().to_string()))
            .await
            .expect("unknown pin"),
        None
    );
    let malformed = resolve(&fx.pool, gateway, Some("not-a-uuid"))
        .await
        .expect_err("malformed pin");
    assert_eq!(malformed.status, 404);
    assert_eq!(malformed.code, "GATEWAY_VERSION_NOT_FOUND");

    fx.cleanup().await;
}

#[tokio::test]
async fn probe_context_reads_the_credential_and_active_version() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let version = fx.version(gateway, user, 1, "LIVE").await;
    fx.activate(gateway, version).await;
    let credential = fx
        .credential_set(gateway, "LIVE", "ext-probe", "VERIFIED", json!([]), "MTLS")
        .await;

    let context = crate::routes::admin_writes::catalog::probe_context(&fx.pool, gateway, "LIVE")
        .await
        .expect("probe context");
    assert_eq!(context, (Some(credential), Some(version)));

    // Both values must match direct SQL.
    let direct_credential: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM credential_sets
          WHERE gateway_id = $1 AND env::text = 'LIVE' AND status = 'VERIFIED'
            AND owner_type = 'PLATFORM'
            AND (expires_at IS NULL OR expires_at > now())
          ORDER BY last_verified_at DESC, updated_at DESC LIMIT 1",
    )
    .bind(gateway)
    .fetch_optional(&fx.pool)
    .await
    .expect("direct credential");
    assert_eq!(context.0, direct_credential);
    let direct_active: Option<Uuid> =
        sqlx::query_scalar("SELECT active_version_id FROM gateways WHERE id = $1")
            .bind(gateway)
            .fetch_optional(&fx.pool)
            .await
            .expect("direct active version");
    assert_eq!(context.1, direct_active);

    // No verified credential: the active version is still resolved.
    let other = fx.gateway(&format!("x{suffix}"), "DRAFT", "DIRECT").await;
    let other_version = fx.version(other, user, 1, "LIVE").await;
    fx.activate(other, other_version).await;
    let context = crate::routes::admin_writes::catalog::probe_context(&fx.pool, other, "LIVE")
        .await
        .expect("probe context without credential");
    assert_eq!(context, (None, Some(other_version)));

    // A SANDBOX-env credential does not satisfy the LIVE lookup.
    let _sandbox = fx
        .credential_set(other, "SANDBOX", "ext-sbx", "VERIFIED", json!([]), "MTLS")
        .await;
    let context = crate::routes::admin_writes::catalog::probe_context(&fx.pool, other, "LIVE")
        .await
        .expect("probe context with sandbox credential");
    assert_eq!(context, (None, Some(other_version)));

    fx.cleanup().await;
}

#[tokio::test]
async fn dry_run_context_resolves_the_version_and_rail() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let version = fx.version(gateway, user, 3, "DRAFT").await;
    let rail = fx
        .rail(&suffix, "REDIRECT", false, 1, Decimal::new(1, 0))
        .await;
    let rail_code: String = sqlx::query_scalar("SELECT code FROM rails WHERE id = $1")
        .bind(rail)
        .fetch_one(&fx.pool)
        .await
        .expect("rail code");

    let context =
        crate::routes::admin_writes::catalog::dry_run_context(&fx.pool, version, Some(&rail_code))
            .await
            .expect("dry-run context");
    assert_eq!(context, Some((3, gateway, Some(rail))));

    // Both values must match direct SQL.
    let direct_version: Option<(i32, Uuid)> =
        sqlx::query_as("SELECT version_number, gateway_id FROM gateway_versions WHERE id = $1")
            .bind(version)
            .fetch_optional(&fx.pool)
            .await
            .expect("direct version");
    assert_eq!(direct_version, Some((3, gateway)));
    let direct_rail: Option<Uuid> = sqlx::query_scalar("SELECT id FROM rails WHERE code = $1")
        .bind(&rail_code)
        .fetch_optional(&fx.pool)
        .await
        .expect("direct rail");
    assert_eq!(direct_rail, Some(rail));

    // An unknown rail code resolves the version without a rail (generic-flow fallback).
    let context = crate::routes::admin_writes::catalog::dry_run_context(
        &fx.pool,
        version,
        Some("no-such-rail-code"),
    )
    .await
    .expect("unknown rail context");
    assert_eq!(context, Some((3, gateway, None)));
    // No rail code, and a missing version.
    let context = crate::routes::admin_writes::catalog::dry_run_context(&fx.pool, version, None)
        .await
        .expect("no rail context");
    assert_eq!(context, Some((3, gateway, None)));
    let missing = crate::routes::admin_writes::catalog::dry_run_context(
        &fx.pool,
        Uuid::new_v4(),
        Some(&rail_code),
    )
    .await
    .expect("missing version context");
    assert_eq!(missing, None);

    fx.cleanup().await;
}

#[tokio::test]
async fn routes_summary_export_shares_the_health_summary() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);

    let (status, summary) = call(super::route_health::summary(
        &state,
        &request("/internal/admin/routes/summary"),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{summary}");

    let checklist =
        "ROUTE_SCOPE_VERIFIED,STATUS_HEALTH_REVIEWED,PAIR_SCOPE_REVIEWED,EXPORT_APPROVAL_CONFIRMED";
    let actor = fx.user().await;
    let principal = Principal {
        kind: PrincipalKind::Session,
        user_id: Some(actor.to_string()),
        role: Some("COMPLIANCE".to_owned()),
        merchant_id: None,
        application_id: None,
        authorities: vec!["gateway:read".to_owned()],
        scopes: vec!["gateway:read".to_owned()],
        token_id: None,
        token_plane: None,
        session_jti: None,
        session_exp: None,
        session_channel: None,
        app_scope_ids: Vec::new(),
    };
    let exported = crate::routes::admin_extras::gateways::routes_summary_export(
        &state,
        &request(&format!(
            "/internal/admin/routes/summary/export?checklist={checklist}"
        )),
        Some(&principal),
    )
    .await
    .expect("routes summary export");
    // The export path delegates to the grouped summary, so every aggregate must match it.
    for key in [
        "total",
        "railGatewayPairs",
        "active",
        "paused",
        "draining",
        "openBreaker",
    ] {
        assert_eq!(exported[key], summary[key], "{key}");
    }
    for key in ["byStatus", "byHealth"] {
        assert_eq!(exported[key], summary[key], "{key}");
    }
    // And the shared aggregation still equals direct SQL.
    let direct_total: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM rail_routes")
        .fetch_one(&fx.pool)
        .await
        .expect("route total");
    assert_eq!(exported["total"], serde_json::json!(direct_total));
}

#[tokio::test]
async fn gateway_detail_versions_and_credentials_match_direct_sql() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let user = fx.user().await;
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let first = fx.version(gateway, user, 1, "LIVE").await;
    let second = fx.version(gateway, user, 2, "DRAFT").await;
    let credential = fx
        .credential_set(gateway, "LIVE", "ext-detail", "VERIFIED", json!([]), "MTLS")
        .await;

    let (status, body) = call(super::gateways::detail(
        &state_for(&fx.pool),
        &request(&format!("/internal/admin/gateways/{gateway}")),
        None,
        Payload(ntex::http::Payload::None),
    ))
    .await;
    assert_eq!(status, 200, "{body}");
    let reported_versions: Vec<String> = body["gateway"]["versions"]
        .as_array()
        .expect("versions array")
        .iter()
        .map(|version| version["id"].as_str().unwrap_or_default().to_owned())
        .collect();
    let direct_versions: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM gateway_versions WHERE gateway_id = $1
          ORDER BY version_number ASC, id ASC",
    )
    .bind(gateway)
    .fetch_all(&fx.pool)
    .await
    .expect("direct versions");
    assert_eq!(
        reported_versions,
        direct_versions
            .iter()
            .map(Uuid::to_string)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        body["gateway"]["versions"][0]["id"].as_str(),
        Some(first.to_string().as_str())
    );
    assert_eq!(
        body["gateway"]["versions"][1]["id"].as_str(),
        Some(second.to_string().as_str())
    );
    let reported_credentials = body["gateway"]["credentialSets"]
        .as_array()
        .expect("credential sets array");
    assert_eq!(reported_credentials.len(), 1);
    assert_eq!(
        reported_credentials[0]["id"].as_str(),
        Some(credential.to_string().as_str())
    );
    assert_eq!(reported_credentials[0]["env"].as_str(), Some("LIVE"));
    assert_eq!(reported_credentials[0]["status"].as_str(), Some("VERIFIED"));
    let direct_code: String = sqlx::query_scalar("SELECT code FROM gateways WHERE id = $1")
        .bind(gateway)
        .fetch_one(&fx.pool)
        .await
        .expect("direct gateway code");
    assert_eq!(
        reported_credentials[0]["gatewayCode"].as_str(),
        Some(direct_code.as_str())
    );
    // The explicit select still keeps the ciphertext columns out of the response.
    assert!(reported_credentials[0].get("entriesCiphertext").is_none());
    assert!(body["gateway"].get("contentCiphertext").is_none());

    fx.cleanup().await;
}

#[tokio::test]
async fn gateway_and_rail_exports_read_total_with_the_rows() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let actor = fx.user().await;
    let principal = Principal {
        kind: PrincipalKind::Session,
        user_id: Some(actor.to_string()),
        role: Some("COMPLIANCE".to_owned()),
        merchant_id: None,
        application_id: None,
        authorities: vec!["gateway:read".to_owned()],
        scopes: vec!["gateway:read".to_owned()],
        token_id: None,
        token_plane: None,
        session_jti: None,
        session_exp: None,
        session_channel: None,
        app_scope_ids: Vec::new(),
    };
    let gateways = crate::routes::admin_extras::gateways::gateways_export(
        &state,
        &request(
            "/internal/admin/gateways/export?checklist=GATEWAY_SCOPE_VERIFIED,VERIFICATION_STATUS_REVIEWED,EXPORT_APPROVAL_CONFIRMED",
        ),
        Some(&principal),
    )
    .await
    .expect("gateway export");
    let rails = crate::routes::admin_extras::gateways::rails_export(
        &state,
        &request(
            "/internal/admin/rails/export?checklist=RAIL_SCOPE_VERIFIED,COLLECTION_MODE_REVIEWED,EXPORT_APPROVAL_CONFIRMED",
        ),
        Some(&principal),
    )
    .await
    .expect("rail export");
    let direct_gateways: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM gateways")
        .fetch_one(&fx.pool)
        .await
        .expect("direct gateway count");
    let direct_rails: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM rails")
        .fetch_one(&fx.pool)
        .await
        .expect("direct rail count");
    fx.cleanup().await;

    assert!(direct_gateways >= 1, "the scratch database seeds gateways");
    assert_eq!(gateways["total"], serde_json::json!(direct_gateways));
    assert_eq!(
        gateways["exported"],
        gateways["gateways"].as_array().map(Vec::len).unwrap_or(0)
    );
    assert_eq!(gateways["truncated"], serde_json::json!(false));

    assert_eq!(rails["total"], serde_json::json!(direct_rails));
    assert_eq!(
        rails["exported"],
        rails["rails"].as_array().map(Vec::len).unwrap_or(0)
    );
    if direct_rails == 0 {
        // An empty export carries no rows and must still report a zero total.
        assert_eq!(rails["total"], serde_json::json!(0));
        assert_eq!(rails["exported"], serde_json::json!(0));
    }
}

fn put_request(path: &str, body: &serde_json::Value) -> (ntex::web::HttpRequest, Payload) {
    let (request, payload, ()) = ntex::web::test::TestRequest::put()
        .uri(path)
        .header("content-type", "application/json")
        .payload(serde_json::to_vec(body).expect("json body"))
        .to_http_parts();
    (request, Payload(payload))
}

#[tokio::test]
async fn rollback_version_patch_reads_both_versions_in_one_statement() {
    let Some(mut fx) = Fixture::connect().await else {
        return;
    };
    let state = state_for(&fx.pool);
    let suffix = Uuid::new_v4().simple().to_string()[..8].to_owned();
    let gateway = fx.gateway(&suffix, "DRAFT", "DIRECT").await;
    let user = fx.user().await;
    let older = fx.version(gateway, user, 1, "DRAFT").await;
    let newer = fx.version(gateway, user, 2, "DRAFT").await;
    let other_gateway = fx.gateway(&format!("o{suffix}"), "DRAFT", "DIRECT").await;
    let foreign = fx.version(other_gateway, user, 1, "DRAFT").await;

    let (request, payload) = put_request(
        &format!("/internal/admin/gateway-versions/{newer}/rollback-version"),
        &serde_json::json!({ "versionId": older.to_string() }),
    );
    let response = super::super::admin_writes::catalog::put_rollback_version_inner(
        &state, &request, None, payload,
    )
    .await
    .expect("rollback patch");
    assert_eq!(response.status().as_u16(), 200);
    let stored: Option<Uuid> =
        sqlx::query_scalar("SELECT rollback_version_id FROM gateway_versions WHERE id = $1")
            .bind(newer)
            .fetch_one(&fx.pool)
            .await
            .expect("rollback column");
    assert_eq!(stored, Some(older), "the rollback target is stored");

    // A target that is not older is refused.
    let (request, payload) = put_request(
        &format!("/internal/admin/gateway-versions/{newer}/rollback-version"),
        &serde_json::json!({ "versionId": newer.to_string() }),
    );
    let error = super::super::admin_writes::catalog::put_rollback_version_inner(
        &state, &request, None, payload,
    )
    .await
    .expect_err("the same version cannot be its own rollback");
    assert_eq!(error.status, 400);
    assert_eq!(error.code, "ROLLBACK_VERSION_INVALID");

    // A target from another gateway takes the not-found path of the absent target row.
    let (request, payload) = put_request(
        &format!("/internal/admin/gateway-versions/{newer}/rollback-version"),
        &serde_json::json!({ "versionId": foreign.to_string() }),
    );
    let error = super::super::admin_writes::catalog::put_rollback_version_inner(
        &state, &request, None, payload,
    )
    .await
    .expect_err("a foreign gateway version is not a rollback target");
    assert_eq!(error.status, 404);
    assert_eq!(error.code, "GATEWAY_VERSION_NOT_FOUND");
    let unchanged: Option<Uuid> =
        sqlx::query_scalar("SELECT rollback_version_id FROM gateway_versions WHERE id = $1")
            .bind(newer)
            .fetch_one(&fx.pool)
            .await
            .expect("rollback column");
    assert_eq!(unchanged, Some(older), "a refused patch writes nothing");
}
