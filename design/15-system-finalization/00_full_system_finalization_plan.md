# Full System Finalization Implementation Plan (Rust + Edges + Frontends + Guide/Academy + UAT + Docs)

**Status:** Active Execution Plan (`2026-12-02`)  
**Supersedes:** Historical TS-porting and partial-remediation backlogs (excluding the greenfield Voucher Provider System vertical in [`project-design/parts/09-future-and-unimplemented/00-voucher-provider-system.md`](../../project-design/parts/09-future-and-unimplemented/00-voucher-provider-system.md) & [`02-smart-ai-voucher-half.md`](../../project-design/parts/09-future-and-unimplemented/02-smart-ai-voucher-half.md) and external multi-host physical DR benchmarks).

---

## Executive Summary of Audit Findings

An exhaustive parallel audit across `admin-front`, `merchant-front`, `checkout-front`, `fake-rails-front`, `backend-rs` (`core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `pgctl`, `backup-daemon-rs`, `object-storage-daemon-rs`, `wal-fetch`, and all crates), `design/07-guides-and-academy/**`, `admin-front/src/content/{guide,academy}/**`, `merchant-front/src/content/**`, `companion-app/**`, `uat-studio/**`, `tests/**`, `project-design/**`, `.github/workflows/**`, `scripts/**`, and `docs/**` surfaced five classes of unfinished work:

1. **Live API <-> Edge <-> Frontend Breakages:** `/sandbox/sync` routed through `sandbox_proxy` to a missing URL; `.strict()` schema rejections (`externalDisputeRef` on adjustments, `applicationId` on tokens, `links` create/display field mismatches, `disputes` status enums, `onboarding` Step 4 bank details unsaved + field mismatches, `pos` / `credentials` / `team` `appScopeIds`, `dashboard` `today` period); broken `/v1/merchant/reports/assets/download` streaming & missing bundle ownership verification; `checkout` SSE missing `id:` frames (breaking `Last-Event-ID`), `clientAction: null` on resume, `fake-rails:*` widget event rejection, no-op `showNotice()`, corrupted Arabic strings & `00918` typo.
2. **Unwired Evolution V2 Runtime & Broken Governance SQL:** `pg-gov-exec/src/evolution.rs` queries non-existent `status`/`"CashoutStatus"`/`currency` on `cashout_requests` and misbinds `scope_type` into `scope`; missing checker role/domain/UI filters for `WORKER_CONTROL`, `FEATURE_FLAG`, `CONFIG_DEFINITION_OVERRIDE`; unwired `*_v2` queue consumers (`inbound_events_v2` write-only), empty `merchant_events` & `webhook_delivery_attempts` tables, unwired `rm_ledger_daily_balances` (+ `jl.currency` SQL bug), unwired `worker_controls` hot-reload, unused policy/calendar/flag/tenant-RLS/session-v2/VaultV2 modules, and unexposed external token scopes (`payment:write`, `webhook:manage`, `report:read`).
3. **Guide-Recorded Core & UI Gaps:** `JoinRequestExpiryWorker` still expiring `INFO_REQUESTED` despite `sla_paused_at`; `rail_fields.normalizer` unexecuted server-side; `suppress_future`/`suppress_until` ignored by screening; `counts_toward_otp_lockout` & `grace_expires_at` unenforced; cooldown-only OTP resend; missing Statement Source Create UI, Safeguard cards UI wiring (`backups`, `object-storage`, `adjustments` reversal), generic approval withdraw + `base_version` on `USER`/`APPLICATION`, admin self-service change-password, keyset cursors on remaining list endpoints, `gateway_wire_logs` persistence, and AML daily monitoring / automatic STR drafts.
4. **Deploy CLI, Daemons & CI Bugs:** `pgctl sandbox sync --execute` dry-run stub; missing `--execute`/`--config` on `pgctl deploy`; `ImplKind::Ts` / `WorkerTarget::Ts` defaults; `LoadCredential=kms-master-key` vs `KMS_MASTER_KEY` mismatch + missing `KMS_KEYS_JSON`; missing `NOBYPASSRLS` & E-DB-05 PostgreSQL role provisioning/PgBouncer entries; `WAL_FETCH_BIN` & `pg-native` S3 propagation mismatch; undefined `BUN_VERSION` in `.github/workflows/release.yml`.
5. **Stale Guide, Academy, Companion, UAT Studio & Docs:** Extensive references to retired `core-back`/`admin-back`/`merchant-back`/`checkout-back`/`deploy/`/`prisma`/`pm2`; factually wrong `l-m8-3` (`CAPTURE`/`SETTLEMENT_FETCH`) and `b12-03` (storage TLS); missing Arabic Guide bodies (`articles.ar.json`); zero Guide/Academy/Companion/UAT/Playwright coverage for Track E Evolution features; UAT Studio stuck on TS-vs-Rust parity & schema v46; 62/65 `project-design/parts/**` files carrying TS-era prose or closed gaps.

---

## Phase F1 — Critical Edge-to-Core-to-UI Contract & Live Bug Remediation

### F1.1 Admin Stack (`admin-edge`, `core-rs`, `admin-front`)
- **`admin-edge/src/dispatch.rs` & `routes.rs`:**
  - Exempt `/sandbox/sync` (and exact admin-prefixed Evolution routes) from the `relative.starts_with("/sandbox/")` hijack in `dispatch.rs:507` so `GET|POST /v1/admin/sandbox/sync` forwards to Live `core-rs /internal/admin/sandbox/sync`.
  - Allow optional `externalDisputeRef` in `.strict()` `schemas::adjustment_create` (`schemas.rs:1667`).
  - Fix dropped parameters in `schemas.rs` & `contract.rs`: preserve `suppressFuture`/`suppressUntil` (`aml_disposition`), align `reconciliation_source_create` (`code`, `name`, `active`, `scheduleCron`, `settlementLagDays`, `dedupeKeyTemplate`), forward `fullName`/`locale`/`reason`/`baseVersion` (`user_create`, `user_patch`), `dueAt`/`note`/`checklist`/`baseVersion`/`checkerUserId` + `REQUEST_INFO`/`WITHDRAW` decisions (`join_request_*`), `severity`/`reportingRuleId` (`aml_case_propose`), `environment`/`active`/`limitCurrency` (`route_create`), `gatewayId`/`active`/`feeBearer`/`labels` (`rail_create`), and `baseVersion`/`checkerUserId`/`comment`/`outcome`/`riskAcceptanceNote` (`approval_decision`).
  - Add `.relay()` to `POST /routes/:id/health/override`, `POST /routes/:id/health/override/clear`, and `POST /report-engine/specs/:id/authority-override` so `202 Accepted` propagates cleanly.
  - Align `admin-edge` authority guards (`G_SETTINGS` + `ops:read`/`system:read` on Evolution read routes, `G_AUDIT_EXPORT` matching core read/write union, `GET /merchants/:id/beneficial-owners` + `kyb:write`, `G_OBJECT_STORAGE` legal hold requiring `system:storage:legal-hold`), expose `PUT /gateway-versions/:vid/rollback-version` if used or document intentionally internal, and add/clean reference endpoints (`statsMetric`, `reference/branches`, `reference/currencies`) so zero dead `urlsMap` keys exist.
- **`admin-front`:**
  - `pages/reconciliation/index.tsx`: Fix integer `drift` row-count rendering (numeric count badge instead of `<MoneyDisplay currency="LYD" />`), add **Create Statement Source** modal wired to `POST /v1/admin/reconciliation/sources` (using `useSafeguard` / `PgFormChecklist`), and include `checklist` in `PATCH` body on `saveSourceEdit`.
  - `pages/system/object-storage/index.tsx` + `core-rs/routes/admin_extras/writes.rs` + `object-storage-daemon-rs`: Implement real KEK rewrap (`rewrap` using `KeyProvider`/`VaultV2`) and content/clamav AV maintenance scan (`av-scan`) or clear daemon capability execution so maintenance buttons succeed cleanly instead of returning `500`, and wire `useSafeguard` on `sg-place-legal-hold`.
  - `pages/system/backups/index.tsx`: Wire `useSafeguard` (`sg-trigger-backup`, `sg-run-restore-drill`, `sg-update-backup-policy`) into the backup actions.
  - `pages/adjustments/index.tsx` + `core-rs` (`admin_writes/finance.rs`): Add adjustment reversal action & core endpoint (`POST /internal/admin/adjustments/:id/reverse`, ledger offsetting entry + `sg-reverse-adjustment`).
  - `pages/settings/platform/components/EvolutionConfigTab.tsx` & `EvolutionFlagsPoliciesTab.tsx`: Render `slaPolicies`, `jurisdictions`, and `regulatorProfiles` tables/cards; add `startsAt`/`endsAt` on flag rules and `effectiveFrom`/`effectiveTo` on config overrides; display inline form errors in all 3 modals; prevent `Number(v || 0)` silent zeroing on optional numeric config inputs.
  - `pages/system/jobs-outbox/components/RuntimeWorkersOpsTab.tsx`: Add `pausedUntil` datetime picker to worker edit modal.
  - `pages/approvals/index.tsx` & `tables/tableRegistry.ts`: Add `WORKER_CONTROL`, `FEATURE_FLAG`, `CONFIG_DEFINITION_OVERRIDE`, `BACKUP_POLICY`, `CASHOUT_REQUEST`, `COMMISSION_PROFILE`, `VELOCITY_RULE`, `ADJUSTMENT` to `APPROVAL_SUBJECT_TYPE`, `subjectRoute`, and `contextRows`.
  - `pages/settings/account` (or profile menu) + `core-rs/routes/admin_writes/users.rs`: Add authenticated **Change Password** dialog (`POST /v1/admin/auth/change-password`).

### F1.2 Merchant Stack (`merchant-edge`, `core-rs`, `merchant-front`)
- **`merchant-edge` & `core-rs/src/routes/merchant_evolution.rs`:**
  - **Fix signed report download (`GET /api/v1/merchant/reports/assets/download`):** Handle signed URL downloads via a dedicated unauthenticated stream/relay action that forwards the full query string (`bundleId`, `assetKey`, `expires`, `sig`) to `core-rs`.
  - In `merchant_evolution.rs`: enforce strict `KMS_MASTER_KEY` requirement for report asset signing (no hardcoded fallback string in non-test builds), verify bundle existence & tenant `merchant_id` ownership before issuing signed URLs, stream real rendered/stored bundle bytes instead of synthetic JSON, and log DB errors cleanly in `get_jwks` instead of swallowing them.
  - Allow optional `applicationId` in `token_create_schema`; align `dispute_query_schema` statuses with DB (`OPENED`, `EVIDENCE_REQUESTED`, `EVIDENCE_SUBMITTED`, `WON`, `LOST`, `EXPIRED`, `WITHDRAWN`); accept `today` in `stats_overview_query_schema` (with UTC today window in `merchant.rs`); fix plural `"webhooks:manage"` -> `"webhook:manage"` + authority implication expansion in `core-rs/src/routes/mod.rs` (`merchant:write` implies `merchant:read`, `payment:read`, `link:write`, `event:read`, `report:read`); align `contract.rs` and list DTO fields (`createdAt`, `tokenPrefix`, `currency`, timestamps); implement external routes for `payment:write` (`POST /external/links/:key/cancel`, `POST /external/payments/:reference/refund`), `webhook:manage` (`GET|POST|PATCH|DELETE /external/webhooks*`, `POST .../redeliver`), and `report:read` (`GET /external/reports/catalog`, `POST /external/reports/:code/execute`, `GET /external/reports/bundles/:bundleId/assets/:assetKey/signed-url`).
  - Expose `/reference/branches`, `/reference/currencies`, `/stats/metrics/:mk` (or align `urlsMap`) cleanly.
- **`merchant-front`:**
  - Fix `features/sandbox/SandboxBanner.tsx:25` (`to="/portal/dashboard?live=1"`), `pages/developers/events/index.tsx` sandbox mirror route alias, `pages/sandbox/accounts/index.tsx` summary endpoint, and `pages/reports/index.tsx` passing actual execution/bundle ID rather than spec ID for signed asset URLs.
  - Fix `pages/onboarding/index.tsx`: remove literal ternary syntax at line 354 (`{...}`), wire Step 4 **Save Bank Details** persistence, remove `expiresAt: ""` on empty document upload, and align `join-request` / `beneficial-owners` / GET response mappings with `merchant-edge` & `core-rs`.
  - Fix `pages/links/index.tsx`: align create form (`title`, `maxUses`, `allowedRails`, `applicationId`, `feeBearer`, remove forbidden `redirectUrl`) and list rendering (`key`, `state`).
  - Fix `pages/developers/tokens/index.tsx`: add explicit IP whitelist enable toggle + `allowedCidrs` forwarding + `applicationId` selector; fix `pages/sandbox/tokens/index.tsx` invalid scopes (`cashout:read`/`dispute:read` -> real `API_TOKEN_V2_SCOPE_CATALOGUE` scopes) and editable CIDR controls.
  - Fix `pages/pos/index.tsx` & `pages/pos/screen/[code].tsx`: add `applicationId` selector, align `screenCode` / `railId` fields, render live payment QR + countdown timer + cashier cancel action.
  - Fix `pages/credentials/index.tsx`, `pages/team/index.tsx` (`appScopeIds` fetched from applications and sent on save), `pages/disputes/index.tsx`, `pages/cashouts/index.tsx`, `pages/payments/index.tsx`, `pages/wallets/index.tsx`, `pages/statements/index.tsx`, and `pages/developers/webhooks/index.tsx` authority checks.

### F1.3 Checkout & FakeRails Stack (`core-rs/routes/checkout`, `checkout-edge`, `checkout-front`, `fake-rails-*`)
- **`core-rs/src/routes/checkout/{sse.rs, checkout.rs, initiate_writes.rs, confirm_writes.rs}`:**
  - Emit `id: <seq>` on every SSE frame (including initial frame recorded into `sse_rings()`) so browser `EventSource` populates `Last-Event-ID` cleanly for resume/replay.
  - Persist structured `clientAction` & `publicOutputs` into `payment_attempt_details` (or attempt snapshot) on `initiate` & `confirm`, and hydrate them in `logs_handler` and `replay_body` so reloading mid-`AWAITING_CUSTOMER` restores OTP/QR/Push/Redirect/Embedded flows.
  - Dispatch real OTP resend through `pg-flow-engine` (or re-trigger challenge) in `confirm_writes.rs` while enforcing cooldown & resend cap (`otp_resend_max_attempts`).
- **`checkout-edge` & `checkout-front`:**
  - Support `fake-rails:complete`, `fake-rails:error`, `fake-rails:cancel` in `checkout-front/src/pages/pay/[linkKey]/index.tsx` (`CLIENT_EVENT_ALIASES`) + handle safely in `checkout-edge/src/validation.rs`.
  - Fix `checkout-front/src/pages/public/not-found/index.tsx` (remove broken `Dashboard` route link), implement real toast/alert in `showNotice()`, surface `loadError` / `actionError` instead of swallowing them, reset state cleanly on `"Try Another Method"`, fix `CONFIRMING` redirect copy for non-redirect rails, wrap `buildRailFieldSchema` error strings in `t(...)`, make `wallet_id` validator configurable per rail field schema, fix `EmbeddedWidgetRenderer` loading state & global JS SDK `.configure(...)` hookup, wire `PushOrTransferRenderer` Cancel button (`onCancel`) & optional proof upload (`onProof`), fix `checkout-front/src/utils/arabic.ts:74` (`00918` -> `00218`), and fix corrupted Arabic strings in `checkout-front/src/constants/i18nCatalogue.ts:95,175,471`.

---

## Phase F2 — Evolution V2 Runtime Wiring, Queue Consumers, Security & Governance Closure

### F2.1 Governance & Maker-Checker Completion
- Register `WorkerControl`, `FeatureFlag`, `ConfigDefinitionOverride` in `pg-domain-gov/src/subject.rs` (`ApprovalSubjectType`, `domain_checker_roles`), `core-rs/src/routes/admin_operations/approvals.rs` (`DOMAIN_SUBJECTS` + string-safe `subject_context` for string keys/IDs + `BACKUP_POLICY`, `CASHOUT_REQUEST`, `PLATFORM_SETTING`, etc.), and fix `CashoutRequest` `is_executable_by_dispatcher = true`.
- Fix `pg-gov-exec/src/evolution.rs`:
  - Fix `execute_cashout_request` to use real `state::"CashoutState"` (and lookup wallet currency / execute GL ledger posting & commission netting matching `admin_writes/finance.rs::execute_cashout`!).
  - Fix `execute_config_override` to bind formatted scope string `"MERCHANT:<id>"` (not raw `scope_type`) for `platform_settings.scope`.
- Enforce approval proposals where policy/definition requires it: `CONFIG_DEFINITION_OVERRIDE` (when `requires_approval.is_some()` or `proposeApproval: true`), `FEATURE_FLAG` (optionally or on high-risk prod flags via `proposeApproval` / toggle guard), `PLATFORM_SETTING` executor (`execute_platform_setting` in `pg-gov-exec`), `COMMISSION_PROFILE` create (`COMMISSION_PROFILE_CREATE` or `COMMISSION_PROFILE`), `VELOCITY_RULE` create (`VELOCITY_RULE_CREATE` or `VELOCITY_RULE`), and duplicate-pending-approval + normalized `redirectDomainAllowlist` check on merchant `APPLICATION` updates.
- Add generic `POST /internal/admin/approvals/:id/withdraw` (maker self-withdraw while `PENDING_REVIEW`), carry `base_version` on `USER` and `APPLICATION` approvals (validated cleanly on execute), and notify `WORKER_CONTROL` runtime reload on approval execution.

### F2.2 Workers, Partitioned V2 Queues & Domain Event Projections
- Wire `InboundInboxWorker` (`pg-workers/src/inbox.rs`) to also drain queued rows from partitioned `inbound_events_v2` (using claim/lease -> decode -> process -> `PROCESSED`/`FAILED`), closing the write-only queue hole!
- Wire `MerchantWebhookWorker` (`pg-workers/src/lifecycle_workers/merchant_webhook.rs`) to insert an immutable attempt row into `webhook_delivery_attempts` on every HTTP attempt (attempt_number, status_code, latency_ms, error_message, request_id).
- Emit `merchant_events` rows atomically alongside critical state transitions (payment initiated/authorized/captured/succeeded/failed, refund, dispute opened/resolved, cashout requested/completed, payment link created/cancelled) so `GET /merchant/events` and `GET /external/events` serve real live streams!
- Fix SQL bug in `pg-workers/src/platform_workers/ledger.rs:935` (`apply_entry_to_daily_balances`: join `gl_accounts` for `currency` instead of `jl.currency`), re-export in `platform_workers/mod.rs`, and wire `rm_ledger_daily_balances` projection maintenance into ledger posting / projection worker!
- Populate `payment_attempt_details` on payment initiate/confirm/state updates cleanly (`client_action_json`, `public_outputs_json`, normalized rail metadata).

### F2.3 Runtime Policy, Flag, Security, RLS, Flow & Template Store Activation
- **Worker hot-reload & Policy engines:** Have `WorkerRuntime` / workers periodically reload `worker_controls` (`enabled`, `paused_until`, `interval_ms`, `batch_size`, `concurrency`, `dry_run`) and consult `retry_policies`, `sla_policies`, and `business_calendar` (`pg-config/src/policies.rs`) in `MerchantWebhookWorker`, `InboundInboxWorker`, `OutboxRelayWorker`, `DeadlineWorker`, and `RegulatoryReportWorker`.
- **Feature Flags enforcement:** Check `sse_ring_buffer_v2`, `api_tokens_v2_default` (default token version in `account_writes.rs`), and `arabic_fts_search` (`search/providers.rs`) via `feature_flags` evaluation at runtime.
- **Security & Crypto V2:** Wire `pg_crypto::{vault_v2, key_provider}` (`LocalEnvelopeKeyProvider` / `VersionedVaultKeyRing`), `pg_crypto::pii::blind_index` (email/phone blind index search where applicable), `pg_domain_auth::session_v2` (`SessionVerifier` Ed25519 signing/dual-verify + `SESSION_SIGNING_V2_ENABLED` / active `session_signing_keys` + refresh-token rotation endpoint), `pg_crypto::audit_anchor::WormObjectLockPayload` inside `AuditChainAnchorWorker` when object-storage WORM is enabled, `pg_db::rls::apply_merchant_tenant_context` in merchant portal read/write paths (controlled cleanly via `PG_RLS_ENABLED`), `pg_domain_comms::template_store` in notification rendering, and `pg_flow_engine::{cancel_at_gateway, capture, fetch_settlement}` in cancel/capture/settlement inquiry paths!

---

## Phase F3 — Guide-Documented Core & Compliance Defect Closures

- **SLA & Expiry Fixes:**
  - Fix `JoinRequestExpiryWorker` (`pg-workers/src/remaining_workers/join_request_expiry.rs:75`) so `'INFO_REQUESTED'` requests with `sla_paused_at IS NOT NULL` do not expire until resumed (matching Guide `b05-03` & Academy `l-m4-2`).
  - Enforce `grace_expires_at` late-confirmation grace window in `ExpiryWorker` (`pg-workers/src/expiry.rs`).
- **Checkout & Validation Fixes:**
  - Execute `rail_fields.normalizer` (`trim`, `digits`, `arabic_digits`, `e164_ly`, `uppercase`, `lowercase`) server-side in `pg-guard/src/form.rs` during `validate_rail_fields`.
  - Enforce `counts_toward_otp_lockout` on gateway error maps in `confirm_writes.rs`.
  - Pin Sandbox routes cleanly against `Fake Rails` targets (block non-sandbox/live gateway URLs when `execution_plane == SANDBOX`).
- **Screening & Compliance Fixes:**
  - Update `pg-guard/src/screening.rs` / compliance screening workers to honor active `suppress_future` + `suppress_until > now()` suppressions on re-screening runs.
  - Add daily AML transaction-monitoring pass (`AmlMonitoringWorker` in `pg-workers/src/compliance_workers/`) + optional automatic STR draft generation on confirmed sanctions match + `corrected_from_report_id` lineage linking on AML report resubmissions (or safe additive migration + UI display!).
  - Add `gateway_wire_logs` persistence table (online-safe migration if needed, PII-redacted) + keyset pagination cursors across remaining list routes (`disputes`, `incidents`, `aml/rules`, `storage/objects`, `storage/access-logs`, `admin_report_engine` merchant specs, `config/history`, `sandbox/sync`).

---

## Phase F4 — Deploy Tooling (`pgctl`), Daemons, CI & Infra Docs

- **`pgctl` & `pg-deploy-config`:**
  - Implement real PG copy in `pgctl sandbox sync --execute` (reading `SANDBOX_SYNC_SAFE_TABLES` from Live DB, upserting into Sandbox DB, writing `sandbox_sync_audits` row).
  - Add `--execute` and `--config` flags to `DeployArgs` (`backend-rs/bins/pgctl/src/cli.rs:490`); default service implementations to `ImplKind::Rust` & `WorkerTarget::Rust`; clean stale `D0` `not_implemented` wording & PM2 TS cutover stubs.
- **`pg-deploy-plan` & `backup-daemon-rs`:**
  - Fix `systemd.rs:88` `LoadCredential=KMS_MASTER_KEY:...` (exact env-var name matching `pg_config::CredentialsDirectory`), plus support `KMS_KEYS_JSON` credential loading.
  - Fix `storage/render.rs:219` (`NOBYPASSRLS` on `pgw_app_login`) and provision E-DB-05 runtime roles (`pgw_core_rt`, `pgw_merchant_rt`, `pgw_worker_rt`, `pgw_report_ro`) + PgBouncer auth entries.
  - Fix `pg-deploy-plan/src/backup_daemon.rs` + `backup-daemon-rs/src/engine/pg_native.rs`: propagate S3 env vars (`BACKUP_PRIMARY_S3_*`, `BACKUP_*_S3_PREFIX`) for `PgNative` and set consistent `WAL_FETCH_BIN` / standalone `wal-fetch` invocation syntax (plus optional gated HTTP restore trigger endpoint on `backup-daemon-rs`).
- **CI & Docs:**
  - Pin `BUN_VERSION` in `.github/workflows/release.yml:37`.
  - Rewrite root `README.md`, `docs/{architecture/object-storage-engine.md, developer/platform-settings.md, developer/rust-release.md, runbooks/object-storage-operations-and-dr.md, runbooks/dev-cutover-to-rust.md}`, and `scripts/{dev-cutover-to-rust.sh, prepare-databases.sh}` comments to accurately document the pure Rust/ntex workspace, `core-rs migrate deploy`, `pgctl`, Schema v48, and active CLI/test paths.

---

## Phase F5 — Guide, Academy, Companion App, UAT Studio, Tests & Project Design

- **F5.1 Guide & Merchant Guide:**
  - Purge all `core-back`/`admin-back`/`merchant-back`/`checkout-back`/`Prisma`/`PM2` references and factually outdated claims (`b12-03` storage TLS, `b03-08` statement source UI, closed maker-checker/screening/normalizer/grace-window gaps) from `design/07-guides-and-academy/guide_system_design_and_content.md` and `admin-front/src/content/guide/{booksPart1,booksPart2,glossaryData}.ts`.
  - Add Guide articles & glossary/FAQ/playbook entries covering Evolution (`Config Registry v1`, `Feature Flags`, `Policies & Regional Calendar`, `Workers Ops & Metrics`, `Sandbox Reference Sync`, `v2 API Tokens`, `Event Feed`, `MT940`/`camt.053`, `Ed25519 JWKS`, `Vault v2`, `RLS`) + generate full Arabic translations (`admin-front/src/content/guide/generated/articles.ar.json`) + re-run `admin-front` extractors!
  - Fix all contradictions in `merchant-front/src/content/guide/{merchantOperationsGuide,merchantDeveloperApiGuide}.ts` (`M-01` 5-step onboarding, `M-03`/`D-03` allowlist & `maxUses`, `M-05` real POS flow, `M-07` XLSX export, `M-10` real `appScopeIds`, `D-02` v2 recommended tokens + app selector, `D-05` live code generator variables + `Events`/`Webhooks`/`OpenAPI 3.1`).
- **F5.2 Academy & Companion App:**
  - Update `design/07-guides-and-academy/academy_system_design_and_content.md` (fix `l-m8-3` false claim on `CAPTURE`/`SETTLEMENT_FETCH`, replace `*-back`/`PM2` with Rust services/`pgctl`, add Evolution lessons, labs, drills, and exam/check items), regenerate `admin-front/src/content/academy/generated/**`, add parity tests, sync `companion-app` via `bun run content:sync`, and upgrade `companion-app/src/features/tools/**` (`CryptoLab` + `TransformSandbox` full canonicalization/digest/transform parity + Evolution Policy/Flag simulator).
- **F5.3 UAT Studio Modernization:**
  - Retire `TS` / `HYBRID` parity framing (`run-ts-default`, deleted `backend-rs/tools/parity/*`, `core-back`, `deploy/`), bump schema refs to v48, register `/portal/developers/events` in `PORTAL_ROUTE_COVERAGE`, and add Evolution Story Acts/scenes, coverage matrices, and Data Lab actions (`evolution_e2e`, `pgctl sandbox sync`).
- **F5.4 Full Test Suite & Canonical `project-design/**`:**
  - Add Vitest unit tests + Playwright E2E specs for every fixed UI/API/Evolution flow across `tests/**`, rewrite `tests/README.md` for pure Rust stack, fix any `ui-audit`/i18n baseline updates.
  - Update all stale `project-design/parts/**` YAML frontmatter & prose (`status`, `last_verified`, `gaps`), remove resolved TS-era gap noise, move `05-rust-ntex-port.md` to completed platform docs or mark migrated cleanly, append dated verification entries in `project-design/TRACKER.md`, rebuild via `bun scripts/project-design/build.ts`, and verify **all** Rust (`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, live PG18 + Redis `cargo test --workspace`, `migrate lint`, `routes check`, `golden-vectors`) + Frontend (`ui:audit`, `ui:icons:check`, `ui:typecheck`, `ui:test`, all 4 portal builds, `companion-app`, `uat-studio`, `tests` unit suite) + `project-design` + `git diff --check` pass cleanly!

---

## Execution Status & Resumption Plan (audit `2026-12-02`, after interruption)

The first execution pass was interrupted during F3. A read-only audit of every bullet against the working tree (not against comments or docs) gives the status below. **F3 is now closed.** F1/F2/F4/F5 carry the residual items listed under "Next steps", ordered by severity.

### Closed in the resumption pass
- **F3 (complete):** join-request SLA pause, `grace_expires_at`, server-side `rail_fields.normalizer`, `error_maps.counts_toward_lockout`, `suppress_future`/`suppress_until`, `AmlMonitoringWorker`, STR auto-draft, `corrected_from_report_id` (now shown on the AML report drawer), `gateway_wire_logs` (+ retention). Added in this pass: Sandbox-plane pinning (`StepExecutorOptions::sandbox_plane_pinned`, `SANDBOX_TARGET_NOT_FAKE_RAILS`, set when `EXECUTION_PLANE=SANDBOX`) and keyset `nextCursor` on `incidents`, `aml/rules`, `object-storage/objects`, `object-storage/access-logs` and `report-engine/merchant-reports` (`disputes`, `config/history`, `sandbox/sync` already had one).
- **F1 breakages fixed:** Reconciliation *Create Statement Source* (sent no `type`, `checklist` rejected by the strict schema); `fake-rails:cancel` rejected by checkout-edge and checkout-front (and underscore aliases never matched); merchant onboarding never reloaded saved profile/owners/documents/bank details (core GET now returns `merchantProfile` with masked payout identifiers).
- **Test drift:** migration manifest (57 migrations), schema-catalogue table count (152) and route-count assertions updated for the F1–F3 additions.

### Next steps (ordered)
1. **F1 residuals**
   - admin-edge translators still drop fields: `user_create`/`user_patch` (`fullName`, `locale`, `reason`, `baseVersion`), `join_request_*` (`REQUEST_INFO`/`WITHDRAW`, `dueAt`, `note`, `checklist`, `baseVersion`, `checkerUserId`), `aml_case_propose` (`severity`, `reportingRuleId`), `route_create` (`environment`, `active`, `limitCurrency`), `rail_create` (`gatewayId`, `active`, `feeBearer`, `labels`), `approval_decision` (`baseVersion`, `checkerUserId`; reject path). Core must accept each.
   - Guards: `G_OBJECT_STORAGE` legal hold must require `system:storage:legal-hold`; `G_MERCHANT_KYB` on beneficial owners; document `rollback-version` as internal.
   - Approvals `subjectRoute` for `BACKUP_POLICY`/`CASHOUT_REQUEST`/`ADJUSTMENT` + per-type `contextRows`.
   - Merchant: external `PATCH /external/webhooks/endpoints/:id`; authority checks on disputes/cashouts/payments/wallets/statements/webhooks pages; POS screen QR + countdown + cashier cancel; `tokenPrefix` DTO; Decimal (not float) sums in sandbox accounts; onboarding `address` persistence (no column today).
   - Checkout-front: "Try Another Method" state reset, configurable `wallet_id` validator, `EmbeddedWidgetRenderer` loading + `.configure()`, `onProof` wiring, corrupted Arabic strings (`i18nCatalogue.ts:95,175,471`); OTP resend cap/cooldown under a conditional UPDATE.
   - Review: `merchant:write` now implies `payment:write`/`webhook:manage`.
2. **F2 residuals**
   - Security V2 wiring is still library-only: `session_v2` dual-verify + refresh rotation, `vault_v2`/`key_provider`, blind-index search, RLS tenant context behind `PG_RLS_ENABLED`, WORM anchor payload, `template_store`, flow-engine `cancel_at_gateway`/`capture`/`fetch_settlement` routes.
   - Ledger projection: `commission_netting.rs` and `cli/ledger.rs` bypass `rm_ledger_daily_balances`; dead `ledger.entry_posted` consumer would double-count if enabled; no backfill.
   - Approval paths: `PLATFORM_SETTING` executor; `COMMISSION_PROFILE`/`VELOCITY_RULE` create via approval; enforce `requires_approval` on config overrides; prod flag guard; string-safe `subject_context`; USER `base_version`; no producer for `CASHOUT_REQUEST` approvals.
   - Reliability: `inbound_events_v2` lease reclaim, working dedupe key, real signature verification, surfaced update errors; cashout executor `let _` inserts inside the checker transaction; atomic/non-duplicated `merchant_events` (+ refund, link created/cancelled, cashout requested); `webhook_delivery_attempts` 42P01 fallback inside a transaction.
   - Runtime: `worker_controls.batch_size`/`concurrency`/`dry_run`; `retry_policies`/`sla_policies`/`business_calendar` consumption; flag `rules_json` evaluation; `payment_attempt_details.public_outputs` written in-transaction.
3. **F4 residuals:** `pgctl deploy --config`; `ImplKind` enum default + `WorkerTarget` docs; D0/PM2 stub wording; `KMS_KEYS_JSON` credential; PgBouncer auth entries for E-DB-05 roles and review of granting BYPASSRLS `pgw_core_rt` to the NOBYPASSRLS app login; sandbox sync reading the live allowlist, upsert instead of TRUNCATE CASCADE, real audit row; `docs/developer/rust-release.md`, dev-cutover runbook/script, Schema v48 mentions.
4. **F5 residuals:** correct Academy `l-m8-3` and Guide `b03-08`/`b12-03`, remove "pm2 restart"; merchant guide M-01..M-10/D-02..D-05; Evolution Guide articles + `articles.ar.json`; Evolution Academy lessons/labs/exams + parity tests + companion sync; companion `CryptoLab`/`TransformSandbox`; UAT Studio TS/HYBRID retirement, `/portal/developers/events`, Evolution acts and Data Lab actions; real Vitest/Playwright specs; relocate `05-rust-ntex-port.md`; `TRACKER.md` entry; regenerate `project-design` (`build.ts --check` currently reports stale generated files); full gate.
