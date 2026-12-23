# WP-03 — UAT deployment provisioning: credentials, accounts, service unit env

**Goal:** deploy the new UAT server with server-held credentials and deterministic test accounts
on the local test server (`deploy/deploy.local.env`), never in the browser, never printed, and
never on production. Add `core-rs admin seed-uat`.

**Requirements / coverage:** R7, I3, I8; C-05, C-07, C-42, C-56. **Depends on:** WP-01, WP-02.

**Read first:** `backend-rs/bins/core-rs/src/cli/admin.rs`; `backend-rs/bins/core-rs/src/main.rs`
(`admin_command` loads `CoreConfig` and connects the owner/pool DB);
`backend-rs/bins/pgctl/src/service_uat.rs`; `backend-rs/crates/pg-deploy-plan/src/systemd.rs`
(`Credential`, `Credential::new`, `credentials_for`);
`backend-rs/crates/pg-deploy-config/src/{storage_model,model,import_env,validate,secrets_registry}.rs`;
`backend-rs/bins/pgctl/src/{orchestrate,credentials,db_urls,ssh/mod,service_uat}.rs`;
`backend-rs/bins/pgctl/src/ssh/mod.rs` (`RemoteRunner::upload`);
`deploy/deploy.env.example`; `deploy/deploy.local.env` (read-only; it is git-ignored operator env;
do NOT commit it or print its secrets).

**Credential source decision (no new operator secret required for Phase 4):**
`deploy/deploy.local.env` already contains `DEV_PASSWORD` (mapped by `import_env` to
`admin_bootstrap.dev_password` as a secret reference). The four UAT fixture passwords resolve in
this exact order in non-production local/test deployments:
1. explicit `UAT_DATA_LAB_PASSWORD` / `UAT_OPERATOR_PASSWORD` / `UAT_VERIFIER_PASSWORD` /
   `UAT_CASE_B_OWNER_PASSWORD` when set in the env file (optional distinct overrides); the
   importer stores each as `secret:uat_data_lab_password`, `secret:uat_operator_password`,
   `secret:uat_verifier_password`, `secret:uat_case_b_owner_password`;
2. otherwise `DEV_PASSWORD` (`admin_bootstrap.dev_password`, normally `secret:dev_password`) for
   each of the four accounts.
**Per-key resolution and validation semantics:** each of the four effective passwords resolves as
`explicit_ref || admin_bootstrap.dev_password` independently. If an explicit `UAT_*_PASSWORD` ref
is present but is not present in the secret store, that is an **error** naming only the key/ref
(never fall back to `DEV_PASSWORD`, never print the value). If neither an explicit key nor
`DEV_PASSWORD` is present, print `[INPUT_REQUIRED] Missing DEV_PASSWORD (or explicit
UAT_*_PASSWORD) in deploy/deploy.local.env; the operator must add it.` and stop. Never generate,
invent or write any secret yourself. Production always refuses UAT
(`UAT_STUDIO_IN_PRODUCTION`) and never resolves or delivers these credentials. Do not require
`CHECKOUT_PUBLIC_BASE_URL` here (WP-06 owns it).

**Changes:**
1. **`core-rs admin seed-uat`** (`backend-rs/bins/core-rs/src/cli/admin.rs`, `main.rs` CLI wiring
   and dispatch):
   - Add `AdminCommand::SeedUat(SeedUatArgs)` (`#[command(name = "seed-uat")]`, no
     `--allow-production` flag). `SeedUatArgs` has no secret options; it reads the four passwords
     from process env only: `UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`,
     `UAT_VERIFIER_PASSWORD`, `UAT_CASE_B_OWNER_PASSWORD`. Any missing key exits non-zero naming
     only the env key (never a value). Refuse when
     `config.deployment_environment.is_production()` (field
     `CoreConfig::deployment_environment: pg_provider_policy::DeploymentEnvironment`;
     `DeploymentEnvironment::is_production()` is the real API — there is no
     `CoreConfig::environment` field) or `NODE_ENV=production`, with exact code/text
     `SEED_UAT_FORBIDDEN_IN_PRODUCTION`, before any DB write. `main.rs` `admin_command` connects
     the pool with `CoreConfig` as today.
   - Upsert using one transaction and the existing `cli/admin.rs::upsert_user` +
     `sync_user_access_roles` helpers (extend `upsert_user` visibility or add a local equivalent; it
     must populate `direct_authorities`/`denied_authorities` through `sync_user_access_roles` for
     staff users). Every user: bcrypt cost 12, `status='ACTIVE'`, `mfa_required=false`,
     `mfa_secret_ciphertext=NULL`:
     - `uat.operator@pg.dev`: `role='OPERATOR'`, `merchant_id=NULL`,
       `authorities_map = role_authorities("OPERATOR")` (8 keys: `attempt:read`,
       `attempt:inquire`, `case:read`, `case:write`, `merchant:read`, `kyb:read`, `kyb:write`,
       `report_engine:run`), effective exactly those 8, `direct_authorities=[]`,
       `denied_authorities=[]`, `is_maker=true`, `is_checker=false`.
     - `uat.datalab@pg.dev`: `role='OPERATOR'`, `merchant_id=NULL`; effective
       `authorities_map` exactly 8 keys `sandbox:read`, `sandbox:write`, `sandbox:secrets`,
       `sandbox:global_reset`, `attempt:read`, `merchant:read`, `case:read`,
       `report_engine:run`; because the OPERATOR role grants 8 keys, `sync_user_access_roles`
       derives `direct_authorities = ["sandbox:global_reset","sandbox:read","sandbox:secrets","sandbox:write"]`
       and `denied_authorities = ["attempt:inquire","case:write","kyb:read","kyb:write"]` so the
       materialized effective set is exactly those 8; `is_maker=true`, `is_checker=false`.
     - `uat.verifier@pg.dev`: `role='OPERATOR'`, `merchant_id=NULL`; effective
       `authorities_map` exactly 13 keys in deterministic sorted order: `aml:read`,
       `approval:read`, `attempt:read`, `case:read`, `cashout:read`, `finance:read`,
       `gateway:read`, `kyb:read`, `merchant:read`, `sandbox:read`, `security:read`,
       `settings:read`, `system:storage:read`. The OPERATOR role gives 4 of these
       (`attempt:read`, `case:read`, `kyb:read`, `merchant:read`); `sync_user_access_roles`
       derives `direct_authorities` = the other 9 (`aml:read`, `approval:read`, `cashout:read`,
       `finance:read`, `gateway:read`, `sandbox:read`, `security:read`, `settings:read`,
       `system:storage:read`) and `denied_authorities` = the unwanted OPERATOR grants
       (`attempt:inquire`, `case:write`, `kyb:write`, `report_engine:run`); `is_maker=false`,
       `is_checker=false`. Every listed key must exist in
       `pg_domain_auth::ADMIN_AUTHORITY_CATALOGUE` (`admin_authorities.rs`); if a key is not in the
       catalogue fail loudly naming the exact unknown key (never add `*`, `aml:write`,
       `aml.read_confidential`, `approval:check`, `cashout:review` or any `sandbox:write` to the
       verifier). `system:read`, `ops:read` and `security:storage:read` are not catalogue keys and
       must not appear.
     - `uat.caseb.owner@uat.local`: merchant user bound to the Case B merchant: resolve
       `merchant_id` by `SELECT pa.merchant_id FROM aml_cases c JOIN payment_attempts pa ON
       pa.id::text = c.subject_id WHERE c.id = '10be6c18-d37b-747e-8889-000000021565' AND
       c.subject_type = 'PAYMENT_ATTEMPT'`, falling back to the canonical merchant UUID
       `10be6c18-d37b-747e-8889-0000000000e2` only if the case row is absent; verify the merchant
       exists (`SELECT 1 FROM merchants WHERE id = $1`); `role='MERCHANT_ADMIN'`,
       `merchant_id=<resolved>`, `authorities_map = merchant_all_authorities()`
       (`["*","link:write","merchant:read","merchant:write","payment:read"]`),
       `direct_authorities=[]`, `denied_authorities=[]` (no `access_roles` row for merchant roles;
       leave `user_access_roles` untouched), `is_maker=false`, `is_checker=false`,
       `mfa_required=false`, active. If neither the case nor the canonical merchant exists (for
       example a fresh DB before the synthetic seed), print `CASE_B_MERCHANT_NOT_FOUND` and exit 0
       without creating that user (deploy runs `seed-uat` after the synthetic seed stage 13c on
       every deploy).
   - Expose `pub struct SeedUatOutcome { pub processed_emails: Vec<String>, pub case_b_merchant_not_found: bool }`
     and `pub async fn run_seed_uat(pool: &PgPool, config: &CoreConfig) -> Result<SeedUatOutcome, String>`
     reading the four passwords from process env (the CLI dispatch calls it; production refusal
     happens before any DB write, and the error names only the env key). Also expose
     `pub async fn run_seed_uat_with_passwords(pool: &PgPool, config: &CoreConfig, passwords: &[&str; 4]) -> Result<SeedUatOutcome, String>`
     (order: datalab, operator, verifier, case B owner) used by `run_seed_uat` after env reads and
     by DB tests to avoid env races; it performs the same transaction and prints nothing.
   - The command reports only counts and emails, never password values. Add unit tests in
     `cli/admin.rs` for env-required error naming only the key, production refusal before DB
     write, exact authority sets/catalogue membership (including direct/denied derivation), and
     idempotent re-run.
   - **DB test `backend-rs/bins/core-rs/tests/seed_uat_db.rs` (strict gate):** define a local
     `async fn test_pool() -> Option<PgPool>` that connects `PG_TEST_DATABASE_URL` then
     `DATABASE_URL` (default `postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test`);
     when `REQUIRE_DB_TESTS=1` and connect/`SELECT 1` fails (or times out after 3 s) **panic** with
     `REQUIRE_DB_TESTS=1 but PostgreSQL is unreachable at {url}: {error}`; only when
     `REQUIRE_DB_TESTS` is unset print `SKIP:` and return `None`. Use
     `CoreConfig::for_tests(&url, MASTER_KEY)` with non-production `deployment_environment`
     (local/test). Write three `#[tokio::test]`s using
     `run_seed_uat_with_passwords(pool, &config, &["Dl-Test-Password-123","Op-Test-Password-123","Vr-Test-Password-123","Cb-Test-Password-123"])`
     (serialise tests with a static `tokio::sync::Mutex` because they share the migrated DB; clean
     up every row they create in reverse FK order even on assertion failure):
     1. `seed_uat_on_empty_db_creates_three_staff_accounts_and_reports_case_b_not_found`: on the
        migrated empty `uat_test` DB (no fixture inserted), assert the result is `Ok` with
        `case_b_merchant_not_found == true`; query `users` and assert exactly:
        `uat.operator@pg.dev` (role `OPERATOR`, `merchant_id IS NULL`, `status='ACTIVE'`,
        `mfa_required=false`, `authorities_map` sorted exactly the 8 OPERATOR keys
        `attempt:inquire`, `attempt:read`, `case:read`, `case:write`, `kyb:read`, `kyb:write`,
        `merchant:read`, `report_engine:run`; `direct_authorities=[]`, `denied_authorities=[]`,
        `is_maker=true`, `is_checker=false`);
        `uat.datalab@pg.dev` (role `OPERATOR`, `merchant_id IS NULL`, `status='ACTIVE'`,
        `mfa_required=false`, effective `authorities_map` sorted exactly the 8 keys
        `attempt:read`, `case:read`, `merchant:read`, `report_engine:run`, `sandbox:global_reset`,
        `sandbox:read`, `sandbox:secrets`, `sandbox:write`; `direct_authorities` sorted exactly
        `["sandbox:global_reset","sandbox:read","sandbox:secrets","sandbox:write"]`,
        `denied_authorities` sorted exactly `["attempt:inquire","case:write","kyb:read","kyb:write"]`,
        `is_maker=true`, `is_checker=false`); and `uat.verifier@pg.dev` (role `OPERATOR`,
        `merchant_id IS NULL`, `status='ACTIVE'`, `mfa_required=false`, effective sorted exactly the
        13 keys `aml:read`, `approval:read`, `attempt:read`, `case:read`, `cashout:read`,
        `finance:read`, `gateway:read`, `kyb:read`, `merchant:read`, `sandbox:read`,
        `security:read`, `settings:read`, `system:storage:read`; `direct_authorities` sorted exactly
        `["aml:read","approval:read","cashout:read","finance:read","gateway:read","sandbox:read","security:read","settings:read","system:storage:read"]`,
        `denied_authorities` sorted exactly
        `["attempt:inquire","case:write","kyb:write","report_engine:run"]`, `is_maker=false`,
        `is_checker=false`); assert `uat.caseb.owner@uat.local` does **not** exist and every
        authority key is in `pg_domain_auth::ADMIN_AUTHORITY_CATALOGUE` (no unknown key).
     2. `seed_uat_binds_case_b_owner_to_canonical_merchant_when_no_case_row`: insert one fixture
        merchant row with the canonical id:
        `INSERT INTO merchants (id, updated_at, legal_name, trade_name, status, onboarding_channel, country, risk_tier) VALUES ('10be6c18-d37b-747e-8889-0000000000e2', now(), 'Case B Legal', 'زينب الغرياني للمواد الغذائية - مصراتة', 'ACTIVE'::"MerchantStatus", 'SELF_SERVICE', 'LY', 'STANDARD'::"RiskTier")`;
        run `seed-uat`; assert the Case B owner user exists with `role='MERCHANT_ADMIN'`,
        `merchant_id = '10be6c18-d37b-747e-8889-0000000000e2'`, `status='ACTIVE'`,
        `mfa_required=false`, `is_maker=false`, `is_checker=false`, `authorities_map` sorted
        exactly `["*","link:write","merchant:read","merchant:write","payment:read"]`,
        `direct_authorities=[]`, `denied_authorities=[]`, and **no** `user_access_roles` row for
        that user, and `case_b_merchant_not_found == false`; cleanup deletes the owner then the
        merchant.
     3. `seed_uat_resolves_case_b_owner_from_the_aml_case_attempt_join`: insert a complete
        FK-valid graph for a second merchant `M2 = '10be6c18-d37b-747e-8889-0000000000e3'` on one
        transaction then commit before calling `seed-uat`; insert `aml_cases` id
        `'10be6c18-d37b-747e-8889-000000021565'`, `subject_type='PAYMENT_ATTEMPT'`,
        `subject_id = <attempt id>::text`, `trigger_reason='AML_RULE:AML-SINGLE-LARGE-SYNTHV1'`,
        `severity='HIGH'`, `severity_inputs_json='{}'::jsonb`, `status='IN_REVIEW'`,
        `confidential=true`; run `seed-uat`; assert the Case B owner binds to `M2` (not the canonical
        UUID) with the same exact role/authorities as test 2 and `case_b_merchant_not_found == false`;
        cleanup deletes in reverse order: `aml_cases`, `payment_attempts`, `attempt_groups`,
        `payment_links`, `commission_profiles`, `credential_sets`, `rail_routes`, `rails`,
        `gateway_versions`, `gateways`, `applications`, `wallets`, `gl_shard_checkpoints`,
        `gl_shard_repairs`, `gl_account_shards`, `gl_accounts`, `merchants`, fixture `users`, and
        the seed-uat owner row and the three seeded staff users' `user_access_roles`/`users`
        rows as appropriate (never delete pre-existing rows).
        Exact fixture statements (ids are fresh UUIDs except `M2`, `gateway_code`/`rail_code`
        unique per run; `$9` is a 64-hex content hash, `$18` a 64-char fingerprint):
        ```sql
        INSERT INTO users (id, updated_at, email, role, authorities_map, status)
          VALUES ($1, now(), $2, 'GATEWAY_ADMIN'::"UserRole", '{}'::jsonb, 'ACTIVE'::"UserStatus");
        INSERT INTO merchants (id, updated_at, legal_name, trade_name, status, onboarding_channel, country, risk_tier)
          VALUES ('10be6c18-d37b-747e-8889-0000000000e3', now(), 'Case B Join Legal', 'Case B Join', 'ACTIVE'::"MerchantStatus", 'SELF_SERVICE', 'LY', 'STANDARD'::"RiskTier");
        INSERT INTO gl_accounts (id, updated_at, account_type, currency, shard_count)
          VALUES ($3, now(), 'MERCHANT_WALLET'::"GlAccountType", 'LYD', 1);
        INSERT INTO wallets (id, updated_at, merchant_id, gl_account_id, currency, status)
          VALUES ($4, now(), '10be6c18-d37b-747e-8889-0000000000e3', $3, 'LYD', 'ACTIVE'::"WalletStatus");
        INSERT INTO applications (id, updated_at, merchant_id, name, assigned_wallet_id, status)
          VALUES ($5, now(), '10be6c18-d37b-747e-8889-0000000000e3', 'Case B Join App', $4, 'ACTIVE'::"ApplicationStatus");
        INSERT INTO gateways (id, updated_at, code, name, operator, aliases, kind, status, verification_state, risk_class)
          VALUES ($6, now(), $7, 'Case B Join Gateway', 'Test', '{}'::jsonb, 'DIRECT'::"GatewayKind", 'DRAFT'::"GatewayStatus", 'UNVERIFIED'::"GatewayVerificationState", 'NORMAL'::"GatewayRiskClass");
        INSERT INTO gateway_versions (id, updated_at, gateway_id, version_number, snapshot_ciphertext, content_hash, state, created_by)
          VALUES ($8, now(), $6, 1, 'snapshot', $9, 'DRAFT'::"GatewayVersionState", $1);
        INSERT INTO rails (id, updated_at, code, name_ar, name_en, collection_mode, currency, capabilities)
          VALUES ($10, now(), $11, 'اختبار', 'Case B Join Rail', 'OTP_PULL'::"CollectionMode", 'LYD', '{}'::jsonb);
        INSERT INTO rail_routes (id, updated_at, rail_id, gateway_id, credential_policy, priority, routing_strategy, weight, cost_model, mismatch_policy, min_amount, status, health_state, health_computed_state, scope)
          VALUES ($12, now(), $10, $6, 'PLATFORM'::"CredentialPolicy", 0, 'EFFECTIVE_COST'::"RoutingStrategy", 100, '{}'::jsonb, '{}'::jsonb, 0, 'ACTIVE'::"RouteStatus", 'HEALTHY'::"HealthState", 'HEALTHY'::"HealthState", '{}'::jsonb);
        INSERT INTO credential_sets (id, updated_at, gateway_id, env, owner_type, settlement_target, entries_ciphertext, status)
          VALUES ($13, now(), $6, 'LIVE'::"GatewayEnvironmentType", 'PLATFORM'::"CredentialOwnerType", 'PLATFORM_CLEARING'::"SettlementTarget", '{}'::jsonb, 'VERIFIED'::"CredentialStatus");
        INSERT INTO commission_profiles (id, updated_at, rail_code, calc_type, flat_fee, percentage_rate, min_fee, fee_bearer_default, rounding_mode, effective_from)
          VALUES ($14, now(), $11, 'FLAT'::"CommissionCalcType", 0, 0, 0, 'MERCHANT_ABSORBS'::"FeeBearer", 'HALF_UP', now());
        INSERT INTO payment_links (id, updated_at, key, application_id, wallet_id, amount, currency, fee_bearer, env, state)
          VALUES ($15, now(), $16, $5, $4, 125.0000, 'LYD', 'MERCHANT_ABSORBS'::"FeeBearer", 'LIVE'::"GatewayEnvironmentType", 'PENDING'::"PaymentLinkState");
        INSERT INTO attempt_groups (id, updated_at, link_id, customer_fingerprint)
          VALUES ($17, now(), $15, $18);
        INSERT INTO payment_attempts (id, updated_at, reference, link_id, attempt_group_id, application_id, merchant_id, rail_id, route_id, credential_set_id, gateway_version_id, commission_profile_id, env, mode, status, requested_amount, total_charged_amount, fee_bearer, settlement_target, currency, customer_fields_masked, context_ciphertext, expires_at, grace_expires_at)
          VALUES ($19, now(), $20, $15, $17, $5, '10be6c18-d37b-747e-8889-0000000000e3', $10, $12, $13, $8, $14, 'LIVE'::"GatewayEnvironmentType", 'OTP_PULL', 'AWAITING_CUSTOMER'::"AttemptStatus", 125.0000, 125.0000, 'MERCHANT_ABSORBS'::"FeeBearer", 'PLATFORM_CLEARING'::"SettlementTarget", 'LYD', '{}'::jsonb, '', now() + interval '30 minutes', now() + interval '2 hours');
        INSERT INTO aml_cases (id, updated_at, subject_type, subject_id, trigger_reason, severity, severity_inputs_json, status, confidential)
          VALUES ('10be6c18-d37b-747e-8889-000000021565', now(), 'PAYMENT_ATTEMPT'::"AmlSubjectType", $19::text, 'AML_RULE:AML-SINGLE-LARGE-SYNTHV1', 'HIGH'::"AmlSeverity", '{}'::jsonb, 'IN_REVIEW'::"AmlCaseStatus", true);
        ```
        Gateway/route provider fields default from the gateway trigger to
        `OFFICIAL_PROVIDER`/`PRODUCTION` on the LIVE scratch DB. This is the only fixture graph
        `seed_uat_db.rs` creates; the empty-DB test above asserts the honest
        `CASE_B_MERCHANT_NOT_FOUND` behavior without inventing rows. Clean up seed-uat's own
        `user_access_roles` rows for the seeded staff user ids before deleting those `users` rows
        (and any `user_access_roles` row for the Case B owner), so the three tests are
        order-independent.
2. **Deploy config + service env**: extend `UatStudioConfig` (`storage_model.rs`) with optional
   explicit refs `data_lab_password`, `operator_password`, `verifier_password`,
   `case_b_owner_password: Option<String>`, emails defaulting exactly to
   `uat.datalab@pg.dev`, `uat.operator@pg.dev`, `uat.verifier@pg.dev`,
   `uat.caseb.owner@uat.local`; `lab_merchant_id: String` default
   `"0192f6a0-1111-7111-8111-111111111111"` (a validated String field, **not `Uuid`**: the struct
   derives `JsonSchema` and `schemars = "1.2.3"` has no uuid feature configured; add
   `uuid.workspace = true` under `[dependencies]` of
   `backend-rs/crates/pg-deploy-config/Cargo.toml` so validation parses it with
   `uuid::Uuid::parse_str`); URLs with defaults
   `admin_api_url = "http://127.0.0.1:4101"`, `merchant_api_url = "http://127.0.0.1:4102"`,
   `checkout_api_url = "http://127.0.0.1:4103"`,
   `public_checkout_url = "http://127.0.0.1:8083"`,
   `admin_portal_url = "http://127.0.0.1:8080"`,
   `merchant_portal_url = "http://127.0.0.1:8085"`,
   `checkout_portal_url = "http://127.0.0.1:8083"`,
   `fake_rails_portal_url = "https://127.0.0.1:8447"`; `allowed_hosts: Vec<String>` default
   `["127.0.0.1","localhost","[::1]","uat.pg.lan"]`; `public_origin: Option<String>` default
   `None`.
   - `import_env.rs` env keys (optional explicit overrides): secret keys
     `UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_VERIFIER_PASSWORD`,
     `UAT_CASE_B_OWNER_PASSWORD` (import via `take_secret`, yielding
     `secret:uat_*_password` refs); non-secret keys `UAT_LAB_MERCHANT_ID` (raw string, trimmed,
     mapped to `uat_studio.lab_merchant_id`), `UAT_ALLOWED_HOSTS`
     (comma list), `UAT_PUBLIC_ORIGIN`, `UAT_ADMIN_PORTAL_URL`, `UAT_MERCHANT_PORTAL_URL`,
     `UAT_CHECKOUT_PORTAL_URL`, `UAT_FAKE_RAILS_PORTAL_URL`, `UAT_DATA_LAB_EMAIL`,
     `UAT_OPERATOR_EMAIL`, `UAT_VERIFIER_EMAIL`, `UAT_CASE_B_OWNER_EMAIL`, `UAT_ADMIN_API`,
     `UAT_MERCHANT_API`, `UAT_CHECKOUT_API`, `UAT_PUBLIC_CHECKOUT_URL` (map to the matching config
     URLs). Add them to `ENV_KEY_MAP` and `import_auxiliary`; secret extraction goes through
     `take_secret`.
   - Add a small public helper in `pg-deploy-config` (new module `uat.rs` exported from `lib.rs`):
     `pub fn uat_password_reference<'a>(config: &'a PgctlConfig, explicit_ref: Option<&'a str>) -> Option<&'a str>`
     returning trimmed non-empty `explicit_ref` else trimmed non-empty
     `config.admin_bootstrap.dev_password.as_deref()`. Validation (`validate.rs`, when
     `uat_studio.enabled`) requires that this helper returns `Some` for each of the four fields; if
     any is `None` push error with exact wording `[INPUT_REQUIRED] Missing DEV_PASSWORD (or
     explicit UAT_*_PASSWORD) in deploy/deploy.local.env; the operator must add it.` (test both
     fallback and explicit override presence). Validate `lab_merchant_id` is a UUID via
     `uuid::Uuid::parse_str(&config.uat_studio.lab_merchant_id)` when `uat_studio.enabled` is true
     (push a `ConfigProblem` error naming `uat_studio.lab_merchant_id` on failure) and
     `allowed_hosts` non-empty. Production still refuses `uat_studio.enabled` entirely. In
     `validate_secrets` also check any explicit UAT password reference that is present resolves in
     the secret map (error naming ref only; never fall back when explicit exists); include the
     four optional `uat_studio.*_password` fields in the secret-reference fields list/check the
     same way as `uat_studio.basic_auth_password`. Also construct `UatStudioConfig::default()` with
     the String default above.
   - Add `pub struct UatPasswords { pub data_lab: String, pub operator: String, pub verifier: String, pub case_b_owner: String }`
     with a redacting `Debug` (never prints values) and
     `pub fn resolve_uat_passwords(config: &PgctlConfig, secrets: &crate::secrets::SecretMap) -> Result<UatPasswords, String>`
     in `pgctl/src/service_uat.rs` (uses `db_urls::SecretLookup::value` and
     `pg_deploy_config::uat_password_reference`): per key, if explicit ref exists and lookup is
     `None` → `Err` naming key/ref only; if no explicit, look up
     `admin_bootstrap.dev_password` and use it; if absent → `Err` with the exact `[INPUT_REQUIRED]`
     message above. Production never calls it. Add unit tests: explicit overrides win; fallback
     per key works; an explicit missing ref errors instead of falling back; missing both errors
     with exact message; Debug redacts.
3. **Credentials / unit / deploy (use existing `Credential` model and `RemoteRunner::upload`):**
   - `pg-deploy-plan/src/systemd.rs`: add a `pg-uat-studio` branch to `credentials_for`
     returning exactly these four `Credential` values via `Credential::new(id, "pg-uat-studio", file)`:
     `UAT_DATA_LAB_PASSWORD` → `/etc/pg/credentials/pg-uat-studio/uat_data_lab_password`,
     `UAT_OPERATOR_PASSWORD` → `/etc/pg/credentials/pg-uat-studio/uat_operator_password`,
     `UAT_VERIFIER_PASSWORD` → `/etc/pg/credentials/pg-uat-studio/uat_verifier_password`,
     `UAT_CASE_B_OWNER_PASSWORD` → `/etc/pg/credentials/pg-uat-studio/uat_case_b_owner_password`.
     Do **not** change the `Credential` struct (`{id, path}`) or `Actuator::write_file`; add a
     test asserting exact ids/paths. `credentials_for_config(config, "pg-uat-studio")` returns the
     same four (it delegates to `credentials_for` for non-core/non-edge/non-backup names).
   - `pgctl/src/service_uat.rs`:
     - `uat_unit(config)` adds the four exact `LoadCredential=<UPPERCASE_ID>:<path>` lines (from
       `credentials_for_config(config, "pg-uat-studio")`) and renders **inline** non-secret
       `Environment=` lines (no `EnvironmentFile=`, no `/etc/pg/pg-uat-studio/config.env` file is
       created or expected): existing `UAT_HOST=127.0.0.1`, `PORT=<port>`, `UAT_PORT=<port>`,
       `UAT_DB_PATH=/var/lib/pg-uat/uat-studio.sqlite`, `NODE_ENV=<config.deployment.environment.as_str()>`
       plus exact configured values for `UAT_ADMIN_API`, `UAT_MERCHANT_API`, `UAT_CHECKOUT_API`,
       `UAT_PUBLIC_CHECKOUT_URL`, `UAT_ADMIN_PORTAL_URL`, `UAT_MERCHANT_PORTAL_URL`,
       `UAT_CHECKOUT_PORTAL_URL`, `UAT_FAKE_RAILS_PORTAL_URL`, `UAT_LAB_MERCHANT_ID` (renders
       `config.uat_studio.lab_merchant_id` verbatim),
       `UAT_ALLOWED_HOSTS` (comma-joined in config order), `UAT_PUBLIC_ORIGIN` (when non-empty),
       `UAT_DATA_LAB_EMAIL`, `UAT_OPERATOR_EMAIL`, `UAT_VERIFIER_EMAIL`,
       `UAT_CASE_B_OWNER_EMAIL`. Never put a password value in the unit. Keep `User=pguat`,
       `ProtectSystem=strict`, `ProtectHome=true`, `ReadWritePaths=/var/lib/pg-uat`,
       `NoNewPrivileges=true`, `PrivateTmp=true`. Add unit tests for the four exact
       `LoadCredential=` lines, inline env values and absence of any secret value.
     - Change `deploy(runner, config, bundle, release_id, basic_auth_password, passwords:
       &UatPasswords)` to upload the four credential files **before** uploading/restarting the
       unit using `runner.upload("/etc/pg/credentials/pg-uat-studio/<lower_file>", 0o400,
       password_bytes)` for each (the existing upload creates the parent dir, installs mode `0400`
       root-owned via sudo, verifies SHA-256 and never logs bytes). `0400 root:root` is correct:
       systemd PID1 reads the source file as root and mounts its own per-service credential copy
       for `pguat`, exactly like every other service's `LoadCredential`; do not add owner/group to
       `Actuator`, do not add `0440 pguat`.
     - Do **not** add `pg-uat-studio` to `pg-deploy-plan::plan`, `Role`, `service_env`, or
       `LocalProfile`; do **not** add a `pgctl local up` UAT profile or test. `pg-uat-studio` is
       deployed only by `pgctl up` orchestration below (live Phase 4 path is
       `./deploy/deploy.sh deploy/deploy.local.env --update ...`; `--only=uat-studio` remains the
       supported UAT-only rebuild). Do not add UAT secret mappings to `credential_upload.rs`.
   - Orchestration (`pgctl/src/orchestrate.rs`): keep the existing UAT deploy stage but move it to
     **Stage 13e** and add a separate, always-run-after-13c **Stage 13d `seed-uat`** with its own
     marker `"seed-uat"` and no dependency on the `"uat"` marker:
     - Stage 13d condition: `service_uat::enabled(&loaded.config)` and
       `want_tier(&args.only, &["core","storage","postgres","migrate","seed","seed-uat","uat-studio","uat"])`
       and the `core_host` selected; execute on every deploy including `--fast` and resumed runs
       (do not skip via `should_skip(&cp, effective_resume, "seed-uat")`; idempotent, cheap; mark
       `"seed-uat"` after success for observability only). Locate the Live core host as stage 13c
       does. Load the secret map from `effective_secrets_path`; call
       `service_uat::resolve_uat_passwords`. On error return `Report::failure("[INPUT_REQUIRED] ...")`
       or the exact naming error (no bypass). Build the remote env from the same sources stage
       13c uses for `seed base`/`synthetic`: `pg_deploy_plan::service_env::render_service_env_map`
       for the planned Live `pg-core-back` service (`EnvTargetMode::RemoteSystemd`, release/commit),
       extended with `crate::db_urls::migration_env(&loaded.config, &core_host.name, false, &secret_map)`
       (owner `DATABASE_URL`), `KMS_MASTER_KEY` / `KMS_KEYS_JSON` resolved from
       `loaded.config.services.core` when configured, and the four resolved values under keys
       `UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_VERIFIER_PASSWORD`,
       `UAT_CASE_B_OWNER_PASSWORD`. Send the environment **only on stdin** with
       `crate::db_urls::stdin_env_block(&env)` and `runner.run_privileged_with_stdin(script, ...)`
       where `script` is `set -eu\n{STDIN_ENV_PRELUDE}\n{release_root}/bin/core-rs admin seed-uat\n`
       (unset the mTLS credential path variables as in the other seed helpers; no inline
       assignment in the script/argv). Require success; log only `seed-uat` exit/status or the
       command's count/email output (never passwords). `--only` tiers that exclude core/storage/
       migrate/uat/seed skip this stage.
     - Stage 13e (existing UAT Studio + mail sink **only — no tracks**): resolve `UatPasswords`
       again (same secret map) and pass `&passwords` to `service_uat::deploy`; keep the existing
       condition and marker `"uat"`, its `want_tier(&args.only, &["uat-studio","uat"])`, and does
       not run `seed-uat`. Order: 13a sandbox providers, 13b testing-live providers (if enabled),
       13c synthetic seed, 13d `admin seed-uat`, 13e UAT Studio + mail sink.
     - **Remove the stale `/api/runs` tracks path from `service_uat.rs`** (WP-01 removed `/api/runs`
       and the old `uat_runs` tables): delete `track_body`, delete the loop in `deploy()` that calls
       `GET /api/runs`/`POST /api/runs`, and delete the `track_body_points_at_public_portals` unit
       test. Do **not** create tracks through any other endpoint. Keep `UatStudioConfig.tracks`
       only as an input for explicit fail-closed validation: when `uat_studio.enabled` and any
       `tracks` entry is non-empty, `validate.rs` pushes a config error on `uat_studio.tracks` with
       exact message `UAT_STUDIO_TRACKS is not supported by the UAT v2 server; remove it from the
       env file.` (empty/default `UAT_STUDIO_TRACKS=""` remains valid; update the existing
       validation test that set `["salem"]` to assert the error instead of success). Add a
       `service_uat.rs` unit test `v2_deploy_has_no_tracks_api_calls` clearing both the production
       source and the test source itself: gate-03 greps the **entire** `service_uat.rs` file
       (including `#[cfg(test)]`, string literals and comments) for the forbidden lexemes, so the
       test must build its needles dynamically with `concat!` and contain no literal `/api/runs`,
       `fn track_body`, or `track_body(` anywhere. Exact test shape:
       ```rust
       #[test]
       fn v2_deploy_has_no_tracks_api_calls() {
           let source = include_str!("service_uat.rs");
           let runs_endpoint = concat!("/api/", "runs");
           let track_helper = concat!("track", "_body");
           let track_call = format!("{track_helper}(");
           let track_definition = format!("fn {track_helper}");
           assert!(source.contains("pub fn deploy("), "expected service_uat source");
           assert!(!source.contains(runs_endpoint), "removed tracks endpoint returned");
           assert!(!source.contains(&track_call), "removed tracks helper call returned");
           assert!(!source.contains(&track_definition), "removed tracks helper definition returned");
       }
       ```
       Do not write the banned lexemes in comments above the test either; gate-03's grep is
       intentionally strict over active source (the assertion is source honesty, not a replacement
       for the removal). Also add a `pg-deploy-config` test that non-empty tracks is rejected while
       empty passes. Update the stage doc comment/verification expectation: stage 13e starts the
       UAT Studio + mail sink, calls no tracks API, and never fails on tracks.
   - Update `deploy/deploy.env.example` with the new key names and placeholder comments only
     (commented `# UAT_DATA_LAB_PASSWORD=`, `# UAT_OPERATOR_PASSWORD=`,
     `# UAT_VERIFIER_PASSWORD=`, `# UAT_CASE_B_OWNER_PASSWORD=`, plus non-secret URL/email keys
     with defaults and a note that omitted local-test password overrides resolve from
     `DEV_PASSWORD`); never write a real value into it. Do not edit `deploy/deploy.local.env`.
4. **Tests / gates:** `service_uat.rs` tests for `uat_unit` credential lines + inline env + no
   secret; `resolve_uat_passwords` tests; `v2_deploy_has_no_tracks_api_calls`; `systemd::credentials_for("pg-uat-studio")` test in
   `pg-deploy-plan`; `pg-deploy-config` tests for import/validate/helper (including non-empty
   `UAT_STUDIO_TRACKS` rejection); `core-rs cli::admin`
   unit tests + `tests/seed_uat_db.rs` (the three DB tests above; strict `REQUIRE_DB_TESTS=1`);
   orchestrate selection test for stage 13d marker
   independence if existing test harness supports it. Do not add UAT to `service_env` tests.
   **Writable identity reconciliation:** the UAT service receives exactly the four credential files
   above; no `UAT_ADMIN_PASSWORD`/`UAT_MERCHANT_PASSWORD` credential env key, credential file, or fifth account is added.
   WP-02's `datalab` identity uses `UAT_DATA_LAB_PASSWORD`; Data Lab admin writes use that account;
   `caseBOwner` uses `UAT_CASE_B_OWNER_PASSWORD`. `DEV_PASSWORD` is only the WP-03 deploy-time
   fallback that fills these same four files; the UAT process never reads `DEV_PASSWORD`.
**Must NOT touch:** production deploy config; other services' credentials; `deploy/deploy.sh`
secrets handling; `deploy/deploy.local.env`; `LocalProfile`/`commands_local.rs`; do not commit
`deploy/deploy.local.env` (git-ignored); do not print secret values in command output/logs/tests.
**Gate commands:**
```bash
cd /home/salem/payment-gateway-monolith/backend-rs
cargo fmt --all --check
cargo clippy -p core-rs -p pgctl -p pg-deploy-config -p pg-deploy-plan --all-targets -- -D warnings
cargo test -p core-rs --lib cli::admin
cargo test -p pgctl --bin pgctl
cargo test -p pg-deploy-config --lib
cargo test -p pg-deploy-plan --lib
# DB tests (strict gate; source /tmp/opencode/uat-test-env/env.sh after gates/test-env.sh setup):
REQUIRE_DB_TESTS=1 cargo test -p core-rs --test seed_uat_db
# preconditions: deploy/deploy.local.env has DEV_PASSWORD (present) or explicit UAT_* passwords
cd /home/salem/payment-gateway-monolith
./deploy/deploy.sh deploy/deploy.local.env --update --yes --verbose
# expect exit 0, 16/16 verify, pg-uat-studio active, stage 13d seed-uat logs emails only,
# stage 13e makes no removed tracks API request (verify: grep -nE '["'\'']/api/runs|fn track_body\b|track_body\s*\(' backend-rs/bins/pgctl/src/service_uat.rs returns no match; the test constructs those needles via concat!)
curl -s http://127.0.0.1:5299/api/health
# expect {"ok":true,...,"schemaVersion":2,...}
```
**Browser steps:** open `http://127.0.0.1:8448/` (nginx basic auth) → new UAT loads;
`/api/bootstrap` 200; Data Lab preflight 5/5 green; `systemctl show -p LoadCredential pg-uat-studio`
lists the four uppercase IDs; `systemctl cat pg-uat-studio` shows no password value.
**Evidence:** gate outputs, `systemctl is-active pg-uat-studio`, preflight result (no secret values).
**Stop and ask:** missing both `DEV_PASSWORD` and explicit `UAT_*_PASSWORD` in operator env; deploy
demands sudo password; any deploy anti-bypass guard fires. Do not bypass; record `[INPUT_REQUIRED]`
in `questions.md` and stop.
