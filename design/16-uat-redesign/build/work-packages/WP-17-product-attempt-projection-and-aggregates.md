# WP-17 — Product fixes: attempt enum projection, attempt-group success counter, transaction link filter

**Goal:** make the Case A live verifier contract truthful and working on real state. The current
product returns blank `attempt.status`, `attempt.env`, `attempt.feeBearer`,
`attempt.settlementTarget`, `attempt.providerSource` and `attempt.providerEnvironment` on the
attempt detail; `attempt_groups.success_count` is never incremented by runtime finalization; and
`GET /api/v1/admin/transactions?linkId=<uuid>` silently ignores `linkId`. Fix all three in the
product with named Rust tests so the verifiers in `data/verifiers.md` pass without weakening them.
The successful commit returns the existing domain error contract on a second group success:
typed `409 ATTEMPT_GROUP_ALREADY_SUCCEEDED` (not `500 STORE_FAILURE`).

**Requirements / coverage:** R3, R6, C-13, C-14, C-15, C-17, C-18, C-57; BL-02. **Depends on:**
nothing for source; deploy core together with WP-05..WP-08 before gate-04. **Read first:**
`backend-rs/bins/core-rs/src/routes/admin_operations/attempts.rs` (`list`, `detail`, `text`);
`backend-rs/bins/core-rs/src/routes/admin_operations/support.rs` (`text` decodes
`Option<String>`, which is `None` for PostgreSQL enum columns);
`backend-rs/crates/pg-flow-engine/src/adapters/slots.rs` (`PgSlotStore::commit_on`);
`backend-rs/crates/pg-flow-engine/src/finalize.rs` (`finalize_success_with_patch`);
`backend-rs/crates/pg-flow-engine/src/ports.rs` (`Attempt` has no `attempt_group_id`; query
`payment_attempts.attempt_group_id`); `backend-rs/db/schema-snapshot.sql`
(`payment_attempts.env/status/fee_bearer/settlement_target/provider_source/provider_environment`
are PostgreSQL enums, `attempt_groups_single_success CHECK (success_count <= 1)`);
`backend-rs/bins/core-rs/src/routes/admin_operations/tests.rs`;
`backend-rs/crates/pg-flow-engine/tests/adapters_db.rs`
(`slot_reservation_commit_and_suspense_overflow_are_atomic`).

**Change (exact):**
1. **Attempt detail enum casts** in `backend-rs/bins/core-rs/src/routes/admin_operations/attempts.rs`
   `detail` SELECT: keep `a.*` but append six explicit casts with aliases:
   ```sql
   SELECT a.*,
          a.status::text AS status_text,
          a.env::text AS env_text,
          a.fee_bearer::text AS fee_bearer_text,
          a.settlement_target::text AS settlement_target_text,
          a.provider_source::text AS provider_source_text,
          a.provider_environment::text AS provider_environment_text,
          ...
   ```
   Read the attempt projection from those aliases:
   - status: `text(&row, "status_text")` (also pass this to `inquiry_eligibility`)
   - env: `text(&row, "env_text")`
   - feeBearer: `text(&row, "fee_bearer_text")`
   - settlementTarget: `text(&row, "settlement_target_text")`
   - providerSource: `super::support::text_value(&row, "provider_source_text")`
   - providerEnvironment: `super::support::text_value(&row, "provider_environment_text")`
   Leave every other field and the `support` redaction paths unchanged. Do not change the shared
   `support::text` helper (other routes rely on its strictness); do not change the list projection
   (it already casts `a.status::text`, `a.provider_source::text`, `a.provider_environment::text`).
   Add a DB-backed test in `admin_operations/tests.rs`
   `attempt_detail_projects_enum_columns_as_text` (**strict DB gate**): update that file’s
   `async fn state_or_skip() -> Option<Arc<AppState>>` so when `AppState::connect` fails and
   `std::env::var("REQUIRE_DB_TESTS").as_deref() == Ok("1")` it panics with
   `REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {url}: {error}`; only when the variable is
   unset/unreachable print `SKIP:` and return `None` (never silently skip under the strict gate).
   **Exact fixture recipe (the scratch `uat_test` DB is migrated but empty — no seeding, no
   "test-server fixture" exists):** add local struct `AttemptFixture` and helper
   `async fn insert_attempt_fixture(state: &AppState, label: &str, status: &str, fee_bearer: &str, settlement_target: &str) -> AttemptFixture`
   in `admin_operations/tests.rs`, using `state.pools.main` and `Uuid::new_v4()` ids, inserting
   one complete FK-valid graph in this exact order (columns/values copied from the proven
   `checkout/tests.rs` fixture; do not use raw `SET session_replication_role`):
   ```sql
   INSERT INTO users (id, updated_at, email, role, authorities_map, status)
     VALUES ($user, now(), $email, 'COMPLIANCE'::"UserRole", '{}'::jsonb, 'ACTIVE'::"UserStatus");
   INSERT INTO merchants (id, updated_at, legal_name, trade_name, status, onboarding_channel, country, risk_tier)
     VALUES ($merchant, now(), $legal, $trade, 'ACTIVE'::"MerchantStatus", 'SELF_SERVICE', 'LY', 'STANDARD'::"RiskTier");
   INSERT INTO gl_accounts (id, updated_at, account_type, currency, shard_count)
     VALUES ($gl, now(), 'MERCHANT_WALLET'::"GlAccountType", 'LYD', 1);
   INSERT INTO wallets (id, updated_at, merchant_id, gl_account_id, currency, status)
     VALUES ($wallet, now(), $merchant, $gl, 'LYD', 'ACTIVE'::"WalletStatus");
   INSERT INTO applications (id, updated_at, merchant_id, name, assigned_wallet_id, status)
     VALUES ($app, now(), $merchant, 'Ops Test App', $wallet, 'ACTIVE'::"ApplicationStatus");
   INSERT INTO gateways (id, updated_at, code, name, operator, aliases, kind, status, verification_state, risk_class, provider_source, provider_environment)
     VALUES ($gateway, now(), $code, 'Ops Test Gateway', 'Test', '{}'::jsonb, 'DIRECT'::"GatewayKind", 'DRAFT'::"GatewayStatus", 'UNVERIFIED'::"GatewayVerificationState", 'NORMAL'::"GatewayRiskClass", 'OFFICIAL_PROVIDER'::"ProviderSource", 'PRODUCTION'::"ProviderEnvironment");
   INSERT INTO gateway_versions (id, updated_at, gateway_id, version_number, snapshot_ciphertext, content_hash, state, created_by)
     VALUES ($gv, now(), $gateway, 1, 'snapshot', $hash64, 'DRAFT'::"GatewayVersionState", $user);
   INSERT INTO rails (id, updated_at, code, name_ar, name_en, collection_mode, currency, capabilities)
     VALUES ($rail, now(), $rail_code, 'اختبار', 'Ops Test Rail', 'OTP_PULL'::"CollectionMode", 'LYD', '{}'::jsonb);
   INSERT INTO rail_routes (id, updated_at, rail_id, gateway_id, credential_policy, priority, routing_strategy, weight, cost_model, mismatch_policy, min_amount, status, health_state, health_computed_state, scope)
     VALUES ($route, now(), $rail, $gateway, 'PLATFORM'::"CredentialPolicy", 0, 'EFFECTIVE_COST'::"RoutingStrategy", 100, '{}'::jsonb, '{}'::jsonb, 0, 'ACTIVE'::"RouteStatus", 'HEALTHY'::"HealthState", 'HEALTHY'::"HealthState", '{}'::jsonb);
   INSERT INTO credential_sets (id, updated_at, gateway_id, env, owner_type, settlement_target, entries_ciphertext, status)
     VALUES ($cred, now(), $gateway, 'LIVE'::"GatewayEnvironmentType", 'PLATFORM'::"CredentialOwnerType", 'PLATFORM_CLEARING'::"SettlementTarget", '{}'::jsonb, 'VERIFIED'::"CredentialStatus");
   INSERT INTO commission_profiles (id, updated_at, rail_code, calc_type, flat_fee, percentage_rate, min_fee, fee_bearer_default, rounding_mode, effective_from)
     VALUES ($profile, now(), $rail_code, 'FLAT'::"CommissionCalcType", 0, 0, 0, 'MERCHANT_ABSORBS'::"FeeBearer", 'HALF_UP', now());
   INSERT INTO payment_links (id, updated_at, key, application_id, wallet_id, amount, currency, fee_bearer, env, state)
     VALUES ($link, now(), $link_key, $app, $wallet, 125.0000, 'LYD', 'MERCHANT_ABSORBS'::"FeeBearer", 'LIVE'::"GatewayEnvironmentType", 'PENDING'::"PaymentLinkState");
   INSERT INTO attempt_groups (id, updated_at, link_id, customer_fingerprint)
     VALUES ($group, now(), $link, $fingerprint64);
   INSERT INTO payment_attempts (id, updated_at, reference, link_id, attempt_group_id, application_id, merchant_id, rail_id, route_id, credential_set_id, gateway_version_id, commission_profile_id, env, mode, status, requested_amount, total_charged_amount, fee_bearer, settlement_target, wallet_id, wallet_gl_account_id, currency, customer_fields_masked, context_ciphertext, expires_at, grace_expires_at)
     VALUES ($attempt, now(), $reference, $link, $group, $app, $merchant, $rail, $route, $cred, $gv, $profile, 'LIVE'::"GatewayEnvironmentType", 'OTP_PULL', $status::"AttemptStatus", 125.0000, 125.0000, $fee_bearer::"FeeBearer", $settlement_target::"SettlementTarget", $wallet, $gl, 'LYD', '{}'::jsonb, '', now() + interval '30 minutes', now() + interval '2 hours');
   ```
   (`$code`/`$rail_code` unique via label+UUID suffix; `$hash64`/`$fingerprint64` unique 64-char
   strings; `$merchant`/`$link`/`$attempt` fresh UUIDs; `$email` unique
   `<uuid>@ops-fixture.test`). Trigger `trg_provider_identity_payment_attempts` copies the inserted
   gateway's `OFFICIAL_PROVIDER`/`PRODUCTION` onto the attempt on the LIVE scratch DB. The helper
   returns every id plus the expected values (`status`, `env = "LIVE"`, `fee_bearer`,
   `settlement_target`, `provider_source = "OFFICIAL_PROVIDER"`, `provider_environment =
   "PRODUCTION"`, `attempt_group_id`, `link_id`, `merchant_id`, etc.). Add
   `async fn cleanup_attempt_fixture(state: &AppState, f: &AttemptFixture)` deleting in reverse
   order: `payment_attempts`, `attempt_groups`, `payment_links`, `commission_profiles`,
   `credential_sets`, `rail_routes`, `rails`, `gateway_versions`, `gateways`, `applications`,
   `wallets`, `gl_shard_checkpoints`, `gl_shard_repairs`, `gl_account_shards`, `gl_accounts`,
   `merchants`, `users` by the fixture ids (ignore missing rows; safe on partial failure).
   In `attempt_detail_projects_enum_columns_as_text`: insert one fixture with status
   `AWAITING_CUSTOMER`, fee_bearer `PAYER_SURCHARGE`, settlement_target `PROVIDER_HELD` (non-default
   enums so blank/default bugs fail), call `GET /internal/admin/attempts/:id` with `attempt:read`
   through `call(&state, &format!("/internal/admin/attempts/{}", f.attempt), &["attempt:read"])`;
   also select the row directly (`SELECT status::text AS status, env::text AS env,
   fee_bearer::text AS fee_bearer, settlement_target::text AS settlement_target,
   provider_source::text AS provider_source, provider_environment::text AS provider_environment
   FROM payment_attempts WHERE id = $1`) and use those selected values as the expected strings;
   cleanup the fixture; then assert HTTP 200, every one of `attempt.status`, `attempt.env`,
   `attempt.feeBearer`, `attempt.settlementTarget`, `attempt.providerSource`,
   `attempt.providerEnvironment` is a non-empty string and equals the corresponding inserted/selected
   row value (`status == "AWAITING_CUSTOMER"`, `env == "LIVE"`, `feeBearer == "PAYER_SURCHARGE"`,
   `settlementTarget == "PROVIDER_HELD"`, `providerSource == "OFFICIAL_PROVIDER"`,
   `providerEnvironment == "PRODUCTION"`), `attempt.linkId == f.link`, `attempt.attemptGroupId ==
   f.group`, `attemptGroup` is a non-null object with `id == f.group`, `successCount == 0` and an
   `attempts` array containing `f.attempt`. Never accept empty strings or `null` as a pass. Also
   update/keep a DB-free unit test if a handler-level fixture exists. The gate commands run under
   `REQUIRE_DB_TESTS=1` (sourced from `gates/test-env.sh setup`), so an early return without DB
   execution is impossible; no "test-server fixture" is assumed.
2. **Attempt-group success counter on finalization** in
   `backend-rs/crates/pg-flow-engine/src/adapters/slots.rs` `PgSlotStore::commit_on`:
   - After the `UPDATE payment_links ...` returns `updated > 0` (the committed-slot branch, before
     returning `Ok(SlotCommit::committed())`), look up the attempt's group id:
     ```sql
     SELECT attempt_group_id FROM payment_attempts WHERE id = $1::uuid
     ```
     (parse `attempt.id` with existing `parse_uuid`; if the row is absent/group id null, keep
     current committed behavior).
   - Then in the same transaction:
     ```sql
     UPDATE attempt_groups
        SET success_count = success_count + 1, updated_at = now()
      WHERE id = $1::uuid AND success_count = 0
     ```
     If exactly one row updates, return `SlotCommit::committed()`. If zero rows update (group
     already has a success), return the **typed** error, not a generic backend string:
     add `StoreError::AttemptGroupAlreadySucceeded { link_id: String, customer_fingerprint: String }`
     to `StoreError` in `backend-rs/crates/pg-flow-engine/src/ports.rs` (add its `Display` arm in
     `ports.rs`: e.g. `attempt group already succeeded for link {link_id}`), and map it in
     `backend-rs/crates/pg-flow-engine/src/error.rs` `impl From<StoreError> for EngineError`:
     `StoreError::AttemptGroupAlreadySucceeded { link_id, customer_fingerprint } => pg_domain_flow::FlowError::attempt_group_already_succeeded(&link_id, &customer_fingerprint).into()`
     — which yields HTTP `409`, code `ATTEMPT_GROUP_ALREADY_SUCCEEDED`, the existing domain
     message and `details = {constraint:"attempt_groups_single_success", linkId, customerFingerprint}`.
     In `commit_on`, populate `link_id` from the resolved link id (`link_id.to_string()`) and
     `customer_fingerprint` by reading `SELECT customer_fingerprint FROM attempt_groups WHERE id = $1`
     (fallback `attempt.customer_fingerprint.clone().unwrap_or_default()`). `finalize_success_with_patch`
     propagates the `EngineError` and the caller transaction rolls back the whole finalize
     (including the link update/posting); `confirm_writes::engine_api_error` already preserves
     status `409`, code and details, so no confirm-route change is needed. Never post money for a
     second success in a group, and never return `500 STORE_FAILURE` for this business rule. The
     `attempt_groups_single_success` CHECK remains the database backstop. Do not increment on the
     `route_to_suspense` path.
   - Strict DB helper: update
     `backend-rs/crates/pg-flow-engine/tests/adapters_support/mod.rs::test_pool()` so when
     `REQUIRE_DB_TESTS=1` a missing URL, connect timeout/error or probe failure panics
     (`REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {url}`) instead of returning `None`;
     when `REQUIRE_DB_TESTS` is unset keep the `SKIP:` + `None` behavior. All `adapters_db.rs`
     tests keep `let Some(pool) = test_pool().await else { return; };`, which is now a failure
     under `REQUIRE_DB_TESTS=1`.
   - Add DB-gated test in `pg-flow-engine/tests/adapters_db.rs`
     `slot_commit_increments_attempt_group_success_count_once`: after `commit_on` on the fixture
     attempt (single-use link) assert `attempt_groups.success_count == 1`; create a fresh
     multi-slot link/group/attempt fixture (or reuse with a non-infinite link with `use_count = 2`
     — update `payment_links.use_count = 2` — and insert a second `payment_attempts` row sharing
     the same `attempt_group_id`/`link_id` with a new id/reference), commit first attempt →
     success_count 1 and link confirmed 1; create a `SAVEPOINT` (e.g. `SAVEPOINT second_commit`)
     before committing the second attempt in the same group → `commit_on` returns
     `Err(StoreError::AttemptGroupAlreadySucceeded { .. })`, converting it with
     `EngineError::from(err)` yields `status == 409`, `code == "ATTEMPT_GROUP_ALREADY_SUCCEEDED"`
     and `details["constraint"] == "attempt_groups_single_success"`; `ROLLBACK TO SAVEPOINT
     second_commit`; then assert link confirmed/counters and `success_count` remain 1 (no double
     increment, no money posted), and roll back the outer transaction. Keep the existing
     `slot_reservation_commit_and_suspense_overflow_are_atomic` passing; extend its assertions to
     check `success_count == 1` after the first commit and still `1` after the suspense second
     commit.
3. **Real `linkId` filter** in `backend-rs/bins/core-rs/src/routes/admin_operations/attempts.rs`:
   - Add `.with("linkId", "a.link_id", ColumnKind::Uuid)` to `list_columns()`.
   - Add `.with_in("linkId", "linkId")` to `list_spec(support)`.
   - Validate `uuid_list_filter(request, "linkId")?` in `list()` alongside the other UUID comma
     filters. `build_list` will emit `a.link_id IN (...)` and bind; `linkId` is on
     `payment_attempts`, so both the count and list queries use it unchanged. The existing
     `search` extra predicate and currency predicate must remain composable (placeholders after
     `built.binds` stay correct because `build_list` handles filter binds before extras as
     today). Add DB test `transaction_list_filters_by_link_id` in
     `admin_operations/tests.rs` (strict DB gate via the updated `state_or_skip` above): insert two
     independent fixtures with the exact `insert_attempt_fixture` helper (`fixture_a` on link A and
     `fixture_b` on link B, each with its own merchant/gateway/route/rail/application/link/group/
     attempt graph; fresh UUIDs); call
     `GET /internal/admin/transactions?linkId=<linkA>&page=1&pageSize=20` with `attempt:read` and
     collect the response; call with an unknown random UUID `<random>` and with malformed
     `linkId=not-a-uuid`; run `cleanup_attempt_fixture` for both fixtures before assertions; then
     assert HTTP 200, `total == 1`, `transactions.length == 1`, only the attempt on linkA is
     returned (`transactions[0].id == fixture_a.attempt`, and `fixture_b.attempt` is absent), the
     unknown UUID returns HTTP 200 with `total == 0` and an empty array (not unfiltered total), and
     the malformed `linkId` returns HTTP 400 with code `INVALID_FILTER`. Mirror the
     `.with("linkId", "linkId")`/filter in
     `backend-rs/bins/core-rs/src/routes/admin_commerce/transactions.rs` (the private DB-test
     implementation) only for consistency if its tests use the same spec; it is not mounted. Do
     not change `/transactions` ordering or redaction.
**Must NOT touch:** attempt status transitions, money-movement rules, ledger posting, Fake Rails
code, UAT verifier code/specs, response field names other than fixing the blank enum values,
schema/migrations (no schema change is needed), `build/**`.
**Gate commands / expected:**
```bash
cd /home/salem/payment-gateway-monolith
bash design/16-uat-redesign/build/gates/test-env.sh setup
source /tmp/opencode/uat-test-env/env.sh   # sets REQUIRE_DB_TESTS=1; never run these DB tests without it
cd backend-rs
cargo fmt --all --check
cargo clippy -p core-rs -p pg-flow-engine --all-targets -- -D warnings
REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib admin_operations::tests::attempt_detail_projects_enum_columns_as_text
REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib admin_operations::tests::transaction_list_filters_by_link_id
cargo test -p pg-flow-engine --lib
REQUIRE_DB_TESTS=1 cargo test -p pg-flow-engine --test adapters_db slot_commit_increments_attempt_group_success_count_once
# strict DB tests require the migrated scratch PG18+Redis from test-env.sh above (REQUIRE_DB_TESTS=1 makes unreachable DB panic, not skip)
cd /home/salem/payment-gateway-monolith
./deploy/deploy.sh deploy/deploy.local.env --update --only=core --yes --verbose
bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh  # full Case A Actions 1–7
```
Live after deploy: on a fresh prepared Sandbox Edfali attempt, `GET
/api/v1/admin/sandbox/mirror/attempts/<id>` returns non-empty `attempt.status` (`AWAITING_CUSTOMER`
before confirm, `UNKNOWN` after timeout, `SUCCEEDED` after inquiry), `attempt.env`, `attempt.feeBearer`,
`attempt.settlementTarget`, `attempt.providerSource`, `attempt.providerEnvironment`;
`attemptGroup.successCount == 1` after success; `GET /api/v1/admin/transactions?linkId=<attempt.linkId>`
returns only that link's attempt (`total 1`). A second group success attempt must return HTTP 409
`ATTEMPT_GROUP_ALREADY_SUCCEEDED` with rollback (not 500 `STORE_FAILURE`).
**Browser steps:** Case A Action 2 after timeout shows the Admin transaction/attempt detail with
status `UNKNOWN` (not blank); Action 6/7 show `SUCCEEDED` with one attempt/entry; Admin
Transactions filtered by link (if used in URL) shows the one row. **Evidence:** test outputs,
live attempt JSON (redacted ids only), transaction list total.
**Stop and ask:** if an existing test asserts `attempt_groups.success_count` should stay 0 on a
manual commit (record it and stop; do not weaken it), or if the DB schema lacks
`attempt_groups.success_count`/`attempt_group_id` as above (record exact schema and stop).
