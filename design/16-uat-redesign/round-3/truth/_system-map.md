# System map — facts and evidence (Phase 0, round 3)

Date: 2026-12-22. Repository: `/home/salem/payment-gateway-monolith` (HEAD `135f1570`, working tree has only this `design/16-uat-redesign/` folder untracked).
Evidence rule: Rust source and the running local test server are truth. `[src]` = source file:line; `[live]` = command/output in "Checked live". Anything not checked is marked `NOT VERIFIED`.

## 0. Headline counts

| Fact | Value | Evidence |
|---|---|---|
| Schema version | 54 | `backend-rs/crates/pg-types/src/generated/meta.rs:24` (`REQUIRED_SCHEMA_VERSION = 54`) |
| Migrations | 83 directories | `find backend-rs/db/migrations -mindepth 1 -maxdepth 1 -type d | wc -l` = 83 |
| Core HTTP routes | 672 (GET 352, POST 248, PATCH 30, PUT 28, DELETE 14) | `backend-rs/bins/core-rs/routes-policy.json`; authn: session 606, none 52, session_or_api_token 14 |
| Edge route tables | admin-edge 450, merchant-edge 126, checkout-edge 18 | `backend-rs/bins/admin-edge/src/routes.rs:2496`; `merchant-edge/src/routes.rs:1911`; `checkout-edge/src/routes.rs:726` |
| Workspace crates / bins | 29 crates, 10 bins | `ls backend-rs/crates`, `ls backend-rs/bins` (see §1) |
| Schema tables | 245 `CREATE TABLE` statements incl. monthly partitions; 162 non-monthly/non-default; 158 report-catalog models; 133 enums | `backend-rs/db/schema-snapshot.sql`; `backend-rs/db/report-schema-catalog.json` (`models` 158, `enums` 133) |
| Runtime workers | 30 code-defined (29 disable aliases + `SandboxRefundRecoveryWorker`); 29 registered live; `RetentionWorker` off by default | `worker_runtime.rs:281`; `worker_ports/sandbox_refund_recovery.rs:24-43`; `worker_runtime.rs:700`; `[live]` core `/health` |
| Emulated provider families | 20 | `provider-contracts/*/v1/manifest.json`; `backend-rs/bins/core-rs/src/seed/sandbox_providers.rs:67-...` |
| Rust sources | 944 `.rs` files, ~830,939 lines; 820 files contain test attributes | `find backend-rs/crates backend-rs/bins -name '*.rs'` / `grep -l '#[test]'` |

## 1. Binaries, runtime topology and ports

| Component | Binary | Default/local port | Role |
|---|---|---|---|
| Core Live | `backend-rs/bins/core-rs` (`core-rs`) | 4000 (mTLS) | Main API, workers, boot/config, scheduler, auth, checkout, admin/merchant/sandbox handlers |
| Core Sandbox | same `core-rs` with `EXECUTION_PLANE=SANDBOX` / separate DB | 4005 (mTLS) | Isolated Sandbox execution plane |
| Admin edge | `backend-rs/bins/admin-edge` | 4101 | BFF `/api/v1/admin/*` → core `/internal/admin/*`, session/authority/CSRF/upload guards |
| Merchant edge | `backend-rs/bins/merchant-edge` | 4102 | BFF `/api/v1/merchant/*` → core `/internal/merchant/*` + external token API |
| Checkout edge | `backend-rs/bins/checkout-edge` | 4103 | Public payer API `/api/v1/pay/*`, `/return/*`, `/inbound/*`, certificate verify |
| Fake Rails | `backend-rs/bins/fake-rails-rs` | 4104 / Nginx 8447 | Emulator + tester portal API + control API; PG store schema v5 |
| Backup daemon | `backend-rs/bins/backup-daemon-rs` | 4090 (mTLS) | `pg-native` backup control plane, WAL, drills, restore |
| Object storage daemon | `backend-rs/bins/object-storage-daemon-rs` | 4095 (mTLS) | `pgos1`/`pgos2` blob vault, per-plane paths, trash/list/health |
| `wal-fetch` | `backend-rs/bins/wal-fetch` | — | Restore helper for encrypted WAL segments |
| `pgctl` | `backend-rs/bins/pgctl` | — | Deploy engine (`up`, `verify`, `provision`, `state`, `deploy`, `sandbox sync`, PKI/firewall/nginx) |
| `pg-bench` | `backend-rs/bins/pg-bench` | — | Checkout/ledger benchmark and capacity harness |

Source: `backend-rs/Cargo.toml`, `backend-rs/bins/*`; live ports/services in `Checked live` (§11).
Core boot sequence [src]: CLI dispatch `core-rs/src/main.rs:183-251`; listener environment/MFA/attestation config `config.rs:66-157`; listener bind and readiness `main.rs:500-615`; workers start only after listener bound `main.rs:620-624`; mTLS material reload `main.rs:788`; schema boot gate `crates/pg-db/src/schema_gate.rs`; plane fence `core-rs/src/security/plane_fence.rs`; provider policy/attestation `crates/pg-provider-policy/src/lib.rs`.
Config is env/systemd-credential driven: `config.env` keys observed live include `EXECUTION_PLANE`, `TESTING_SERVER`, `ALLOW_OFFICIAL_SANDBOX_ON_LIVE`, `FAKE_RAILS_ALLOWED_HOSTS`, `OBJECT_STORAGE_*`, `WORKER_ENABLED`, `SESSION_SIGNING_V2_ENABLED`, `VAULT_V2_*`, `PGBOUNCER_ENABLED`, `LEDGER_STRICT_CONTEXT` [live `systemctl cat pg-core-back` / config key list].
Deployment tooling [src]: `deploy/deploy.sh` (mode-0600 `.env`, adaptive cargo, delegates to `pgctl up`), `pgctl` stages 1–16 in `bins/pgctl/src/orchestrate.rs` (e.g. stage comments at lines 1348, 1533, 1668, 1770, 2066, 2165, 2245, 2287, 2559, 2611, 2662, 3195), `--fast` path in `bins/pgctl/src/fast_deploy.rs`, `fast_scope.rs`.

## 2. Core API route groups (672 routes; representative endpoints)

Generated contract: `backend-rs/bins/core-rs/routes-policy.json`. Every route carries `method, path, channel, authn, authorities, merchantScope, mfa, makerChecker, rateClass, body, audit, tsOrigin`. Authn split: session 606, none 52, session_or_api_token 14 (only `/internal/merchant/external/*` is token-reachable; test `core-rs/src/routes/merchant.rs:1174-1187`). All route policies have `mfa=not_required`; central MFA guard still enforces `403 MFA_REQUIRED` for sessions (`core-rs/src/security/mfa.rs:61,156-193`). Maker-checker: only one route has `makerChecker=USER` in policy; the rest enforce through handlers/approval requests.

| Group (count) | Representative endpoints |
|---|---|
| `/health` (1) | `GET /health` |
| `internal/admin/academy` (9) | `GET /progress`, `POST /exams/:examId/start`, `GET /team/export` |
| `internal/admin/access-tokens` (2) | `GET /access-tokens`, `/access-tokens/summary` |
| `internal/admin/adjustments` (7) | `GET /adjustments`, `POST /adjustments`, `POST /adjustments/:id/reverse` |
| `internal/admin/aml` (67) | `GET /aml/screenings`, `GET /aml/cases`, `POST /aml/cases/:id/propose`, `POST /aml/cases/:id/evidence`, `POST /aml/rules`, `POST /aml/report-schemas/:id/compile`, `POST /aml/reports/:id/generate-output`, `POST /aml/reports/:id/file`, `POST /aml/filing-adapters` |
| `internal/admin/applications` (5) | `GET /applications`, `PATCH /applications/:id`, `POST /applications/:id/tokens/:tokenId/revoke` |
| `internal/admin/approvals` (9) | `GET /approvals`, `POST /approvals/:id/approve`, `/reject`, `/extend-emergency`, `/withdraw` |
| `internal/admin/assets` (6) | `GET /assets`, `POST /assets/upload`, `GET /assets/:id/content` |
| `internal/admin/attempts` (2) | `GET /attempts/:id`, `POST /attempts/:id/inquire` |
| `internal/admin/audit` (1) | `POST /audit/client-export` |
| `internal/admin/audit-logs` (5) | `GET /audit-logs`, `/export`, `/summary`, `/:id` |
| `internal/admin/auth` (10) | `POST /auth/login`, `/mfa`, `/mfa/resend`, `/refresh`, `/password/forgot`, `/password/reset`, `/accept-invitation`, `/logout`, `/change-password`, `GET /auth/me` |
| `internal/admin/authorities` (1) | `GET /authorities/:key/holders` |
| `internal/admin/cashouts` (6) | `GET /cashouts`, `POST /cashouts/:id/process` |
| `internal/admin/checkout` (1) | `POST /checkout/pay/:linkKey/logs/:attemptId/settlement-fetch` |
| `internal/admin/commission-profiles` (5) | `GET /commission-profiles`, `POST /`, `POST /:id/expire` |
| `internal/admin/config` (5) | `GET /config/v1/definitions`, `/values`, `/history`; `PUT /values`; `POST /rollback` |
| `internal/admin/credential-sets` (6) | `GET /credential-sets`, `POST /:id/verify`, `POST /:id/revoke` |
| `internal/admin/disputes` (11) | `GET /disputes`, `POST /disputes`, `POST /:id/evidence`, `POST /:id/attachments`, `DELETE /:id/attachments/:attachmentId` |
| `internal/admin/feature-flags` (2) | `GET /feature-flags`, `PUT /feature-flags/:key` |
| `internal/admin/finance` (18) | `GET /finance/journal-entries`, `GET /finance/gl-accounts/:id`, `/lines`, `POST .../shards/scale`, `GET /finance/profitability`, `/liquidity`, `/invariant-check` |
| `internal/admin/gateway-inquiries` (7) | `GET /gateway-inquiries`, `POST /:id/run-now`, `/cancel` |
| `internal/admin/gateway-versions` (14) | `GET /:vid`, `POST /:vid/clone`, `PUT /:vid/environments`, `/auth`, `/settings`, `/crypto-profiles` |
| `internal/admin/gateways` (20) | `GET /gateways`, `POST /`, `GET /:id/versions`, `/wire-logs`, `/health` |
| `internal/admin/health` (1) | `GET /internal/admin/health` |
| `internal/admin/inbound-events` (2) | `GET /inbound-events`, `GET /inbound-events/:id` |
| `internal/admin/incidents` (16) | `GET /incidents`, `POST /`, `POST /:id/transition`, `/timeline`, `/responders`, `/actions`, `/links`, `/communications`, `/report` |
| `internal/admin/join-requests` (19) | `GET /`, `POST /admin-assisted`, `POST /:id/kyb-documents`, `/submit`, `/decide`, `/screening/retry`, `/assign` |
| `internal/admin/kyb-documents` (9) | `GET /`, `GET /:id/content`, `POST /:id/review`, `/request-replacement`, `/request-revalidation` |
| `internal/admin/merchants` (28) | `GET /`, `GET /:id`, `/transactions`, `/applications`, `/wallets`, `/cashouts`, `/disputes`, `/adjustments`, `/notifications`, `/audit-events`, `/stats`, `PATCH /:id/descriptive`, `POST /:id/propose-edit`, `/suspend`, `/reinstate`, `/close`, beneficial-owner CRUD |
| `internal/admin/object-storage` (7) | `GET /object-storage/summary`, `/objects`, `/access-logs`, `POST/DELETE /objects/:id/legal-hold`, `POST /maintenance/:job` |
| `internal/admin/operations` (1) | `GET /operations/metrics` |
| `internal/admin/operator-cases` (12) | `GET /`, `/summary`, `/catalog`, `GET /:id`, `PATCH /:id`, `POST /:id/acknowledge`, `/resolve`, `/bulk-inquire`, `/bulk-assign`, `/bulk-state` |
| `internal/admin/options` (1) | `GET /options/:kind` |
| `internal/admin/payment-links` (2) | `GET /payment-links`, `POST /payment-links/:id/state` |
| `internal/admin/policies` (3) | `GET /policies/v1`, `POST /policies/v1/calendar`, `PUT /policies/v1/retry/:name` |
| `internal/admin/pos-terminals` (2) | `GET /pos-terminals`, `POST /pos-terminals/:id/status` |
| `internal/admin/provider-policy` (1) | `GET /provider-policy` |
| `internal/admin/rails` (8) | `GET /rails`, `GET /:id`, `PUT /:id`, `GET /:id/fields` |
| `internal/admin/reconciliation` (10) | `GET /reconciliation/sources`, `/runs`, `/summary`, `POST /sources`, `PATCH /sources/:id`, `POST /upload`, `GET /runs/:id/statement` |
| `internal/admin/report-engine` (31) | `GET /catalog`, `/specs`, `/chrome`, `/executions`, `/merchant-reports`, `/transcript`; `POST /specs/verify`, `/specs/preview`, `/specs/:id/publish`, `/catalog/:code/execute`, `/chrome`, `/merchant-reports/:merchantId/suspend` |
| `internal/admin/roles` (9) | `GET /authority-catalog`, `/roles`, `/summary`, `/export`, `/:id`; `POST /`, `PATCH /:id`, `POST /:id/archive`, `DELETE /:id` |
| `internal/admin/routes` (12) | `GET /routes`, `/summary`, `/:id`, `/:id/health`, `POST /:id/health/probe`, `/health/override`, `/clear` |
| `internal/admin/runtime` (1) | `GET /internal/admin/runtime/auth-limit` |
| `internal/admin/sandbox` (2) | `GET /sandbox/overview`, `POST /sandbox/sync` |
| `internal/admin/search` (1) | `POST /internal/admin/search` |
| `internal/admin/settings` (17) | `GET /settings`, `/summary`, `/communication/status`, `/checkout-support`, `/notification-templates`, `/export`; `PUT /settings`, `/checkout-support`, `/notification-templates/:id`; `POST /communication/test-email`, `/test-sms`, `/restore-preview`, `/restore-apply` |
| `internal/admin/stats` (4) | `GET /stats/overview`, `/recent-activity`, `/export`, `POST /stats/export-audit` |
| `internal/admin/system` (13) | `GET /system/jobs-outbox/summary`, `/jobs`, `/outbox`, `/audit-outbox`, `/notifications`; `POST /jobs/:id/requeue`, `/notifications/retry`, `/backups/trigger`, `/drills`; `GET /backups/overview`, `/catalog`; `PUT /backups/policy` |
| `internal/admin/transactions` (3) | `GET /transactions`, `/summary`, `/summary/export` |
| `internal/admin/users` (9) | `GET /users`, `/summary`, `/:id`, `/export`; `POST /users`, `/:id/invite`; `PATCH /users`, `/users/:id` |
| `internal/admin/velocity-rules` (5) | `GET /velocity-rules`, `/summary`, `/:id/history`, `POST /:id/deactivate` |
| `internal/admin/wallets` (6) | `GET /wallets`, `/:id`, `/summary`, `/:id/statement`, `/:id/audit-events`; `POST /:id/status` |
| `internal/admin/workers` (2) | `GET /workers/v1`, `PUT /workers/v1/:name` |
| `internal/auth` (2) | `POST /internal/auth/introspect`, `GET /internal/auth/jwks.json` |
| `internal/checkout/academy` (1) | `GET /internal/checkout/academy/certificates/:publicId` |
| `internal/checkout/health` (1) | `GET /internal/checkout/health` |
| `internal/checkout/inbound` (1) | `POST /internal/checkout/inbound/:gateway/:env/:pathToken` |
| `internal/checkout/pay` (15) | `GET /pay/:linkKey`, `/logs/:attemptId`, `/status`, `/sandbox-accounts`, `/sandbox-inspector`; `POST /initiate`, `/confirm`, `/resend`, `/cancel`, `/capture`, `/client-event`, `/sandbox-simulate`; `PATCH /sandbox-accounts/:accountId` |
| `internal/checkout/return` (2) | `GET|POST /return/:attemptToken` |
| `internal/merchant/applications` (4) | `GET /`, `POST /`, `GET|PATCH /:id` |
| `internal/merchant/auth` (17) | `POST register`, `verify-identity`, `accept-invitation`, `login`, `google/start`, `google`, `google/exchange`, `email/verify`, `email/resend`, `password/forgot`, `password/reset`, `mfa/verify`, `mfa/resend`, `refresh`, `logout`; `GET google/callback`, `me` |
| `internal/merchant/cashouts` (2) | `GET|POST /cashouts` |
| `internal/merchant/credential-sets` (5) | `GET /`, `GET /:id`, `POST /`, `POST /:id/verify`, `PUT /:id` |
| `internal/merchant/disputes` (7) | `GET /`, `GET /:id`, `POST /:id/evidence`, attachments GET/POST/DELETE/content |
| `internal/merchant/events` (1) | `GET /events` |
| `internal/merchant/external` (16) | `POST|GET /links`, `GET /links/:key`, `POST /links/:key/cancel`, `GET /payments/:reference`, `POST /payments/:reference/refund`, `GET /events`, `/events/schema`, `/openapi.json`, webhook endpoints/deliveries, report catalog/execute/signed asset URL |
| `internal/merchant/health` (1) | `GET /internal/merchant/health` |
| `internal/merchant/links` (5) | `GET /`, `POST /`, `GET /:id`, `GET /:id/attempts`, `POST /:id/cancel` |
| `internal/merchant/onboarding` (9) | join-request GET/PUT, withdraw, kyb-revalidations, beneficial-owners CRUD, kyb-documents, submit |
| `internal/merchant/options` (1) | `GET /options/:kind` |
| `internal/merchant/payments` (1) | `GET /payments` |
| `internal/merchant/pos` (7) | terminals GET/POST/PATCH; `POST /terminals/:id/screens`, `GET /screens/:screenCode/stream`, `POST /screens/:screenCode/cancel` |
| `internal/merchant/report-engine` (23) | Studio specs/chrome/usage/transcript/verify/preview/publish/archive/clone; catalog, autocomplete, execute |
| `internal/merchant/reports` (2) | signed asset URL, asset download |
| `internal/merchant/stats` (1) | `GET /stats/overview` |
| `internal/merchant/tokens` (4) | `GET|POST /tokens`, `PUT|DELETE /tokens/:id`, `POST /tokens/:id/ips` |
| `internal/merchant/users` (4) | `GET|POST /users`, `PATCH /users/:id` |
| `internal/merchant/wallets` (6) | `GET /wallets`, `/:id`, `/:id/balance`, `/:id/statements`, `/:id/statements/:month/export` |
| `internal/merchant/webhooks` (9) | event-types, endpoints CRUD/rotate-secret/test, deliveries/redeliver |
| `internal/sandbox/admin` (24) | overview, merchants/summary, merchants/:id, audits, fake-rails accounts/scenarios/transactions/webhooks/statements, reset, scenario set/reset, webhook fire/replay/dispute |
| `internal/sandbox/fake-rails` (14) | accounts/summary, accounts CRUD/restore/reset, balance/state/movements/holds, clearing pools/generate-statement/settle |
| `internal/sandbox/merchant` (30) | overview, studio overview/wallets/applications/links/payments/tokens summaries+lists, seed-history, seed-demo, reset, simulate-cashout, refund, simulate-dispute, resolve-dispute, webhooks/test-ping, reconciliation/import-fake-rails |

Edge API families [src]:
- Admin edge: 450 registered table rows (10 `/auth/` rows, forward/raw/upload/evolution rows; test `admin-edge/src/routes.rs:2491-2496`), all under `/api/v1/admin/*` (plus `/internal/admin/*` forwarding). Guard enum and authority any-of lists in `admin-edge/src/routes.rs:13-120`; list/query schemas and translators in `schemas.rs`, `contract.rs`; upload parser and limit checks `upload.rs`.
- Merchant edge: 126 routes (125 `/api/v1`, test `merchant-edge/src/routes.rs:1908-1911`): auth, onboarding, options, wallets, applications, links, POS, payments, disputes, cashouts, tokens, credential-sets, users, stats, webhooks, report-engine, external token routes, sandbox mirror proxy.
- Checkout edge: 18 routes (test `checkout-edge/src/routes.rs:726`): `GET /api/v1/pay/:linkKey`, `POST /pay/:linkKey/initiate`, logs GET/status, `confirm`, `resend`, `cancel`, `capture`, `client-event`, `sandbox-inspector`, `sandbox-simulate`, sandbox accounts, `GET|POST /api/v1/return/:attemptToken`, `GET /api/v1/verify/certificate/:publicId`, `POST /api/v1/inbound/:gateway/:env/:pathToken`.
- Fake Rails: path dispatch prefixes `/rails/`, `/providers/`, `/portal-api/v1`, `/control/v1`, plus `/health`, `/ready`, `/sdk` (`fake-rails-rs/src/http.rs:319-411`); 20 providers under `/providers/{provider}/v1/*` and `/rails/{gateway}/*` (`fake-rails-rs/src/rails.rs`, `tests/provider_conformance.rs`).

## 3. Payment attempt states and transitions

14 statuses (`pg-types/src/generated/enums.rs:2963-3006`; Rust enum `pg-domain-flow/src/status.rs:20-35`):
`CREATED, INITIATING, AWAITING_CUSTOMER, AUTHORIZING, VERIFYING, UNKNOWN, SUCCEEDED, FAILED, EXPIRED, CANCELLED, BLOCKED, PARTIALLY_REFUNDED, REFUNDED, DISPUTED`.

Allowed transitions (`pg-domain-flow/src/transition.rs:34-130`, `ALLOWED_TRANSITIONS`):
- `CREATED` → `INITIATING, AWAITING_CUSTOMER, VERIFYING, BLOCKED, CANCELLED, EXPIRED, FAILED` (governance adds `SUCCEEDED, FAILED`: `:132-137`)
- `INITIATING` → `AWAITING_CUSTOMER, VERIFYING, FAILED, BLOCKED, CANCELLED, EXPIRED, UNKNOWN`
- `AWAITING_CUSTOMER` → `AUTHORIZING, AWAITING_CUSTOMER, VERIFYING, FAILED, CANCELLED, EXPIRED, BLOCKED, UNKNOWN`
- `AUTHORIZING` → `VERIFYING, SUCCEEDED, FAILED, UNKNOWN, AWAITING_CUSTOMER`
- `VERIFYING` → `VERIFYING, SUCCEEDED, FAILED, UNKNOWN, AWAITING_CUSTOMER`
- `UNKNOWN` → `VERIFYING, SUCCEEDED, FAILED, UNKNOWN`
- `SUCCEEDED` → `PARTIALLY_REFUNDED, REFUNDED, DISPUTED`
- `FAILED` → `SUCCEEDED`
- `EXPIRED` → `SUCCEEDED`
- `CANCELLED` → none
- `BLOCKED` → none
- `PARTIALLY_REFUNDED` → `PARTIALLY_REFUNDED, REFUNDED, DISPUTED`
- `REFUNDED` → none
- `DISPUTED` → `PARTIALLY_REFUNDED, REFUNDED`
- Self-edge (`current == next`) is always `Idempotent` without consulting the table (`transition.rs:172-181`). Terminal attempts cannot move → `ATTEMPT_TERMINAL`; other illegal edges → `INVALID_ATTEMPT_TRANSITION` (`transition.rs:16-25`).

Other state facts:
- Terminal statuses (8, set `terminal_at`): `SUCCEEDED, FAILED, EXPIRED, CANCELLED, BLOCKED, PARTIALLY_REFUNDED, REFUNDED, DISPUTED` (`status.rs:102-113,218-230`).
- Dashboard success rule: success = `SUCCEEDED, PARTIALLY_REFUNDED, REFUNDED, DISPUTED`; counted = success + `FAILED` + `UNKNOWN`; excluded = `CREATED, INITIATING, AWAITING_CUSTOMER, AUTHORIZING, VERIFYING, EXPIRED, CANCELLED, BLOCKED` (`status.rs:233-260`; live `/stats/overview` returns `attemptsSucceeded`, `attemptsCounted`).
- Substatuses (free-text DB column; closed list): `AML_HOLD`, `AML_VOID`, `SUSPENSE_SETTLEMENT`, `FINALIZING`, `OPERATOR_RESOLVED_SUCCEEDED`, `OPERATOR_RESOLVED_FAILED` (`status.rs:293-345`).
- `payment_attempts` columns include `status`, `substatus`, `point_of_no_return`, `otp_attempts`, `expires_at`, `grace_expires_at`, `next_check_at`, `canonical_error`, `wallet_id`, `provider_source`, `provider_environment` (`schema-snapshot.sql:6538-6597`).
- Flow phases (10): `CREDENTIAL_CHECK, PRE_INITIATE, INITIATE, SUBMIT, VERIFY, CANCEL, REFUND, VOID, CAPTURE, SETTLEMENT_FETCH` (`pg-types/enums.rs:2083-2152`); step types (6): `HTTP, COMPUTE, RENDER, WAIT, ASSERT, BRANCH` (`:2153-2202`).
- Collection modes (9): `OTP_PULL, REDIRECT, EMBEDDED, PUSH_APPROVAL, QR_DISPLAY, PAY_CODE, DEEP_LINK, MANUAL, HYBRID` (`enums.rs:1558-1622`). Canonical provider statuses (5): `AWAITING_CUSTOMER, VERIFYING, SUCCEEDED, FAILED, UNKNOWN` (`:2563-2607`). Error classification (5): `RETRYABLE_OTP, TERMINAL_DECLINE, LIMIT_EXCEEDED, GATEWAY_FAULT, AMBIGUOUS` (`:2608-2652`).
- Other enums: `MerchantStatus` PENDING/ACTIVE/SUSPENDED/REJECTED/CLOSED; `UserStatus` INVITED/ACTIVE/SUSPENDED/DISABLED; `ApplicationStatus` DRAFT/PENDING/ACTIVE/SUSPENDED/CLOSED; `WalletStatus` PENDING/ACTIVE/FROZEN/CLOSED; `PaymentLinkState` PENDING/COMPLETED/EXPIRED/CANCELLED; `PosStatus` ACTIVE/INACTIVE/BLOCKED; `HealthState` HEALTHY/DEGRADED/OPEN_BREAKER; `RouteStatus` ACTIVE/PAUSED/DRAINING (`enums.rs`).

## 4. Roles, authorities, approvals and security model

- Admin roles (7): `GATEWAY_ADMIN, SECURITY_ADMIN, FINANCE, COMPLIANCE, MLRO, OPERATOR, SUPPORT` (`core-rs/src/cli/admin.rs:65-73`). Maker/checker flags (`admin.rs:180-188`): `GATEWAY_ADMIN`/`OPERATOR` maker only; `SECURITY_ADMIN` maker+checker; `FINANCE`/`COMPLIANCE`/`MLRO` checker only; `SUPPORT` neither. `role_authorities` seed lists at `admin.rs:77-178`.
- Admin authority catalogue: 58 keys + `*`, 11 groups (`pg-domain-auth/src/admin_authorities.rs:66-147`, `ADMIN_AUTHORITY_GROUPS:149`). Keys by group:
  - onboarding: `merchant:read/write`, `kyb:read/write`
  - operations: `attempt:read/inquire`, `case:read/write`, `operator:read/write`, `dispute:read/write`
  - finance: `finance:read/write`, `cashout:read/review`, `commission:read/write`, `velocity:read/write`, `reconciliation:read/write`
  - compliance: `compliance:read/write`, `aml:read/write/review/release`, `aml.read_confidential`
  - reporting: `report:review/approve`, `report_engine:run/author`
  - gateways: `gateway:read/write/test`, `credential:read/write`
  - governance: `approval:read/check/write`
  - identity: `user:read/write`, `role:read/write/assign`
  - security: `security:read/write`, `system:storage:read/admin/legal-hold`, `sandbox:read/write/secrets/global_reset`
  - settings: `settings:read/write`, `*`
  Custom RBAC roles exist in `access_roles`, `access_role_authorities`, `user_access_roles` (live 7 roles, 82 role-authority rows).
- Merchant roles (3 of 10 `UserRole` values): `MERCHANT_ADMIN, MERCHANT_STAFF, MERCHANT_CASHIER` (`enums.rs:133-202`). Merchant authorities (17): `merchant:read/write, link:write, payment:read, link:read, wallet:create, application:manage, pos:manage, onboarding:write, dispute:respond, cashout:read/request, user:manage, token:manage, credential:manage, report_engine:run/author` (`pg-domain-auth/src/authorities.rs:28-46`). `merchant:write` implies 8 operational authorities; 4 privileged authorities only for `MERCHANT_ADMIN` with `merchant:write` (`authorities.rs:75-93,256-290`). UI projection map `:139-150`.
- API token scopes: v1 catalogue 3 (`link:write, link:read, payment:read`); v2 catalogue 7 (`link:write, link:read, payment:read, payment:write, event:read, webhook:manage, report:read`) (`authorities.rs:51-66`). Token format `pg_live_…`/`pg_test_…` (`pg-domain-auth/src/api_token.rs:8,27`) plus v2 `pg_<plane>_<publicId>_<secret>` (`api_token.rs:269-384`); IP allowlist table `access_token_ips`.
- Approval subject types (33): JoinRequest, KybDocument, Merchant, Application, Wallet, PosTerminal, Adjustment, CashoutRequest, CommissionProfile, VelocityRule, GlShardRepair, AmlCase, AmlRule, ReportingRule, ReportingRuleSchemaBinding, RegulatoryReport, RegulatoryReportSchema, FilingAdapter, OperatorCase, WorkerControl, GatewayVersion, Gateway, CredentialSet, RouteHealthOverride, User, AccessRole, BackupPolicy, StorageLegalHold, PlatformSetting, FeatureFlag, ConfigDefinitionOverride, ReportAmlBypass, BeneficialOwner (`pg-domain-gov/src/subject.rs:119-162`). Modes: `STANDARD, EMERGENCY_RATIFICATION`; states: `DRAFT, PENDING_REVIEW, APPROVED, EXECUTED, REJECTED, EXPIRED` (`enums.rs:1008-1087`). Maker ≠ checker enforced in domain (`pg-domain-gov/src/approval.rs:224-330`); one open approval per subject via partial unique index `approval_requests_one_open_subject_idx` (`schema-snapshot.sql:10378-10387`, migration `20261209120000_approval_single_open_subject`).
- Sessions/security: Ed25519 (EdDSA) session signing v2 with `kid` and HS256 dual-accept cutover (`pg-domain-auth/src/session_v2.rs:1-7,38-92`); `/internal/auth/jwks.json` + `/internal/auth/introspect`; refresh token families; session revocations table; cookie mode uses per-session CSRF token `x-pg-csrf` (`pg-domain-auth/src/cookie.rs:29,139-172`); central MFA guard `403 MFA_REQUIRED` for MFA-required users and sensitive merchant routes (`core-rs/src/security/mfa.rs:61,156-193`); mTLS on internal services and per-plane certs (`bins/*`, `deploy.pki`); KMS master key + Vault v2 bound AAD + `pgos1/pgos2` object encryption (`pg-crypto`, `pg-objstore`); throttles/login limits (`pg-domain-auth/src/throttle.rs`; live repeated merchant login returned 429 `RATE_LIMITED`).
- Audit: `audit_log` append-only trigger (`20261105090000_append_only_ledger_guards/migration.sql:123`), `audit_outbox` shipped to dedicated audit DB, hash chain, daily anchored `audit_chain_anchors` append-only (`20261109180000_audit_chain_anchors/migration.sql:11-34`), client export audited route `/internal/admin/audit/client-export`.

## 5. Background workers (30 code-defined; 29 live)

Registration/order: `core-rs/src/worker_runtime.rs:115` (`PRODUCTION_ORDER` 17 base) + compliance (7) + lifecycle (5) + `SandboxRefundRecoveryWorker` (`worker_ports/sandbox_refund_recovery.rs:24-43`). `WORKER_DISABLE_ALIASES` has 29 entries incl. `RetentionWorker` (`worker_runtime.rs:281`); `RetentionWorker` is default-off (`:700`). Singleton leader keys: 22 names in `pg-db/src/leader.rs:17-39`; others claim work with `FOR UPDATE SKIP LOCKED` leases. Intervals read from `WORKER_*` env with defaults at `worker_runtime.rs:685-930`; live snapshot confirms [live].

| Worker | Default cadence | Singleton | Purpose (source) |
|---|---|---|---|
| OutboxRelayWorker | 250 ms | no | Deliver transactional outbox to consumers, retry/park after max attempts (default 10), prune (`pg-workers/src/outbox.rs:1-8`) |
| AuditShipperWorker | 500 ms (prune 60 s) | yes | Ship `audit_outbox` to dedicated audit database hash chain (`lifecycle_workers/audit_shipper.rs:1-8`) |
| ExpirySweeper | 5 s | yes | Expire attempts past session expiry; checks gateway when supported; refuses AML-held/terminal/point-of-no-return (turns past-PONR into `UNKNOWN`) (`expiry.rs:1-8`) |
| Poll | 5 s (reconcile every 12 ticks) | no | Poll due gateway statuses; stale `UNKNOWN` escalated to P1 operator case, never auto-failed (`poll.rs:1-9,46-47,667`) |
| InboundInbox | 2 s | yes | Process inbound webhook events with durable claim lease + dedupe; max 3 attempts (`inbox.rs:1-8`; `worker_runtime.rs:832-839`) |
| LedgerInvariant | 60 s | yes | Verify journal/shard system equation and shard parity; papers cases (`platform_workers/ledger.rs:1-30`) |
| LedgerCheckpoint | 30 s | yes | Capture per-shard `(balance, sequence)` checkpoints; auto-repair policy (`checkpoint.rs:1-8`; `worker_runtime.rs:858-866`) |
| LedgerShardScaler | 30 s | yes | Widen hot GL account shard count (`LEDGER_SHARD_SCALER_DRY_RUN` default false; default max width 64) (`platform_workers/ledger.rs`; `worker_runtime.rs:867-876`) |
| JoinRequestExpiryWorker | 5 s | yes | Expire abandoned draft and SLA-overdue join requests with audit (`remaining_workers/join_request_expiry.rs:1-8`) |
| RetentionWorker | 1 h; **off by default** | yes | Bounded regulatory-evidence retention purge in dependency order (`remaining_workers/retention.rs:1-8`; flag `worker_runtime.rs:700`) |
| JournalPartitionWorker | 6 h | yes | Keep future monthly `journal_lines` partitions (`remaining_workers/journal_partition.rs:1-10`) |
| ExpiryHousekeepingWorker | 15 m | yes | Six passes: approvals expire, invitations, links, MFA/session purge, sealed-secret scrub etc (`remaining_workers/expiry_housekeeping.rs:1-10`) |
| StatementScheduleWorker | 5 m | yes | Evaluate statement source cron slots in `Africa/Tripoli`, open missing-statement cases (`remaining_workers/statement_schedule.rs:1-10`) |
| ConsistencyAuditWorker | 1 h | yes | Check/repair `payment_links.active_locked_count` drift (`remaining_workers/consistency_audit.rs:1-10`) |
| ObjectStorageMaintenance | 60 s | yes | GC/quarantine/scrub/trash/orphan sweep and storage housekeeping (`platform_workers/object_storage.rs:1-10`) |
| GatewayHealth | 60 s | yes | Passive route-health sampling, circuit breaker, probe, override expiry (`platform_workers/gateway_health.rs:1-20`) |
| PlatformMonitor | 60 s | yes | Keyed platform/money-path monitor checks → operator cases (`monitor.rs:1-8`) |
| PeriodicScreeningWorker | 60 s | yes | Ongoing merchant/BO screening and event re-screening (`compliance_workers/periodic_screening.rs:1-8`; interval `worker_runtime.rs:1843`) |
| KybExpiryWorker | 6 h | yes | KYB expiry/notices/grace suspension/revalidation (`compliance_workers/kyb_expiry.rs:1-8`) |
| KybScanWorker | 60 s | no | Claim batches and AV-scan KYB documents (`eicar`/`clamd`), quarantine infected (`compliance_workers/kyb_scan.rs:1-8`) |
| RegulatoryReportWorker | 1 h | yes | Draft scheduled regulatory returns from `reporting_rules`; never files (`compliance_workers/regulatory_report.rs:1-6`) |
| AuditChainAnchorWorker | 24 h | yes | Verify live audit chain segment, store signed anchor; optional WORM (`compliance_workers/audit_chain_anchor.rs:1-8`) |
| CommissionNettingWorker | 60 s tick; daily cron `30 0 * * *` `Africa/Tripoli`; dry_run true default | yes | Net merchant-direct commission receivable (`compliance_workers/commission_netting.rs:1-8`; `worker_runtime.rs:802-812`) |
| AmlMonitoringWorker | 24 h | yes | Daily transaction-monitoring sweep, raise confidential AML cases (`compliance_workers/aml_monitoring.rs:1-8`) |
| OutboxNotificationWorker | 5 s | no | Deliver queued notifications via email/SMS/in-app, retry/suppress (`lifecycle_workers/outbox_notification.rs:1-10`) |
| BackgroundJobWorker | 2 s | no | Drain `background_jobs` (reconciliation, adjustments, refund inquiry, statement CSV/MT940/CAMT ingestion) (`lifecycle_workers/background_jobs.rs:1-12`) |
| ExpiryNoticeWorker | 1 h | yes | API-token/credential expiry notices (30/7/1 d) and credential reverify (`lifecycle_workers/expiry_notice.rs:1-12`) |
| DeadlineWorker | 5 m | yes | 7 SLA/deadline rules and unratified emergency actions (`lifecycle_workers/deadline.rs:1-12`) |
| MerchantWebhookWorker | 2 s | no | Standard Webhooks delivery with retries and pinned public egress (`lifecycle_workers/merchant_webhook.rs:1-8`) |
| SandboxRefundRecoveryWorker | 10 s | no | Recover three-phase Sandbox refund operations (live health name; `worker_ports/sandbox_refund_recovery.rs:24-43`) |

## 6. Portal route inventories

All portals use Vue 3 Vapor + `@pg/ui` (shared package `packages/ui`); routes from router files:
- Admin (`admin-front/src/router/index.ts`, 119 path entries, groups from path parsing): public auth `/login`, `/accept-invitation`, `/forgot-password`, `/reset-password`, `/` redirect; app: `dashboard`, `join-requests` (+`new`, `:id`), `kyb` (+`:id`), `merchants` (+`:id`), `sandbox` (39 routes: overview, merchants, fake-rails, mirror dashboard/merchants/wallets/applications/transactions/approvals/audit-logs/operator-cases/disputes/adjustments/cashouts/reconciliation/finance/gateways/rails/routes/reports/settings/system), `wallets` (+`:id`), `applications`, `transactions`, `approvals`, `users` (+`:id`), `roles` (+`new`, `:id`), `audit-logs`, `aml` (cases/screenings/rules/reports/reporting-studio = 5), `incidents`, `filing-adapters`, `operator-cases` (+ `inquiries`, `:id`), `disputes`, `adjustments`, `cashouts`, `reconciliation`, `finance` (pricing/profitability/liquidity/journal-entries/invariant = 5), `credential-sets`, `gateways` (+`ai-import`, `:id`, `wizard/:id`), `rails`, `routes`, `reports` (catalog/studio/chrome/needs-migration/chrome-needs-migration/merchant-reports = 6), `guide` (8), `academy` (10), `settings` (platform, checkout-help = 2), `system` (backups, jobs-outbox, object-storage = 3), catch-all.
- Merchant (`merchant-front/src/router/index.ts`, 58 path entries): public `/`, `/login`, `/register`, `/verify-email`, `/forgot-password`, `/reset-password`, `/auth/google/finish`; protected `/portal` (`dashboard`, `onboarding`, `guide`, `guide/developers`, `wallets`, `statements`, `applications`, `links`, `pos` (+`screen/:code`), `payments`, `disputes`, `cashouts`, `developers/tokens|webhooks|events`, `reports`, `reports/chrome`, `reports/studio`, `reports/chrome/needs-migration`, `reports/needs-migration`, `credentials`, `team`); `sandbox` (26 entries: overview, wallets, applications, links, payments, accounts, tokens + many sandbox/mirror/* routes), catch-all.
- Checkout (`checkout-front/src/router/index.ts`, 5): `/`, `/pay/status`, `/pay/:linkKey`, `/verify/certificate/:publicId`, catch-all.
- Fake Rails tester portal (`fake-rails-front/src/router/index.ts`, 18): `/`, `/login`, `/dashboard`, `/providers`, `/providers/:code`, `/merchants`, `/transactions`, `/accounts`, `/scenarios`, `/chaos-matrix`, `/webhooks`, `/statements`, `/diagnostics`, `/help`, `/hosted/redirect/:sessionId`, `/hosted/widget-frame`, catch-all.

Guide/Academy/Companion/UAT counts (generated metadata; see §10/areas):
- Admin Guide `admin-front/src/content/guide/generated/meta.json`: 15 books, 148 articles, 173 glossary terms, 27 safeguard cards (123 checklist items), 36 situations, 8 reading paths, 75 quick answers, 3 data blocks, 33 context-map screens, 19 error codes, 140 edge cases; Arabic articles present (`articles.ar.json`).
- Academy `admin-front/src/content/academy/generated/meta.json`: 8 tracks, 12 modules, 58 lessons, 116 lesson checks, 242 exam-pool questions (49 critical), 18 labs, 104 lab tasks, 8 exams, 13 drills, 7 pages.
- Companion manifest `companion-app/public/content/manifest.json`: same Guide+Academy counts, bundle 2,499,791 bytes, schema 1, appId `ly.paymentgateway.companion`.
- UAT Studio catalog (live `/api/health`): 18 acts, 80 steps, 550 sub-checks, 33 workers, 26 transcripts, 27 safeguards, 145 routes, 9 known bugs, 10 Rust deviations, 27 Data Lab actions, 9 Evolution features, estimated 1,613 min.

## 7. Major schema domains (83 migrations; schema 54; 245 tables incl. partitions, 162 base-ish, 133 enums)

Evidence: `backend-rs/db/schema-snapshot.sql` (counts and table list via shell), `backend-rs/db/report-schema-catalog.json` (158 models/133 enums). Key tables by domain:

- Identity/access: `users`, `user_identities`, `mfa_challenges`, `refresh_token_families`, `session_revocations`, `session_signing_keys`, `access_roles`, `access_role_authorities`, `user_access_roles`, `access_tokens`, `access_token_ips`, `oauth_states`, `oauth_login_tickets`.
- Merchant/onboarding: `merchants`, `applications`, `wallets`, `payment_links`, `pos_terminals`, `pos_screens`, `join_requests`, `kyb_documents`, `kyb_revalidation_requests`, `beneficial_owners`, `detail_change_logs`, `assets`, `notification_templates`, `notifications` (+v2 partitions).
- Catalog/config: `gateways`, `gateway_versions`, `gateway_environments`, `gateway_auth`, `gateway_settings`, `credential_sets`, `rails`, `rail_fields`, `rail_routes`, `flows`, `flow_steps`, `step_parameters`, `step_outputs`, `status_rules`, `error_maps`, `confirmation_channels`, `poll_policies`, `widget_definitions`, `redirect_definitions`, `crypto_profiles`, `commission_profiles`, `velocity_rules`, `currencies`, `jurisdictions`, `business_calendar`.
- Payments/runtime: `payment_attempts`, `payment_attempts_archive`, `payment_attempt_details`, `attempt_groups`, `attempt_step_logs`, `inbound_events` (+v2), `inbound_event_dedupe`, `idempotency_records`, `gateway_wire_logs`, `gateway_health_samples`, `gateway_health_events`, `gateway_inquiry_schedules`, `route_health_events`, `route_health_probes`.
- Ledger/finance: `gl_accounts`, `gl_account_shards`, `gl_shard_checkpoints`, `gl_shard_repairs`, `journal_entries`, `journal_lines` (+75 monthly/v2 partitions), `ledger_archive_manifests`, `rm_ledger_daily_balances`, `rm_merchant_daily_stats`, `rm_route_daily_volumes`, `cashout_requests`, `adjustments`, `disputes`, `dispute_attachments`, `reconciliation_runs`, `reconciliation_items`, `statement_sources`.
- Governance/compliance: `approval_requests`, `approval_policies`, `audit_log`, `audit_outbox`, `audit_outbox_v2`, `audit_chain_anchors`, `aml_rules`, `aml_policies`, `aml_screenings`, `aml_screening_matches`, `aml_cases`, `aml_case_evidence`, `reporting_rules`, `regulatory_report_schemas`, `regulatory_schema_default_bindings`, `regulatory_rule_schema_bindings`, `regulatory_reports`, `regulatory_report_outputs`, `external_filing_adapters`, `external_submissions`, `incidents` + timeline/responders/actions/links/communications.
- Operators/operations: `operator_cases`, `operator_case_events`, `operator_case_links`, `case_types`, `background_jobs` (+v2), `outbox_events` (+v2), `worker_cursors`, `worker_controls`, `platform_settings`, `platform_setting_secrets`, `config_definitions`, `feature_flags`, `sla_policies`, `retry_policies`, `deadline_stages`, `communication_channel_status`, `merchant_events`, `merchant_webhook_endpoints`, `merchant_webhook_deliveries` (+v2), `webhook_delivery_attempts`.
- Reports: `report_definition_specs`, `report_chrome_specs`, `report_execution_audit`, `report_asset_bundles`, `report_asset_bundle_entries`, `merchant_report_specs`, `merchant_report_chrome_specs`, `merchant_report_asset_bundles`, `merchant_report_execution_audit`, `merchant_report_rate_events`, `merchant_report_studio_status`.
- Storage/sandbox: `storage_objects`, `storage_object_locks`, `storage_object_access_logs`, `system_execution_plane`, `sandbox_sync_audits`, `backup_catalog_runs`, `backup_restore_drills`, `academy_certificates`, `retention_allowlist`, `retention_runs`.
- Constraints/guards: append-only triggers on journal/audit (`20261105090000_append_only_ledger_guards/migration.sql:92-124`); `attempt_groups_single_success CHECK (success_count <= 1)` (`schema-snapshot.sql:3020-3030`) and unique `(link_id, customer_fingerprint)` (`:10432-10435`); `journal_lines` monthly partitions with `shard_id/shard_seq` and deferred balance trigger; RLS roles/tenant policies (`pg-db/src/rls.rs`, migration `20261201090000_evolution_database_v2`); `approval_requests_one_open_subject_idx` (`schema-snapshot.sql:10378-10387`).

## 8. Failure paths (source evidence)

| Failure path | Behaviour / state | Evidence |
|---|---|---|
| Gateway timeout / 5xx / missing required output during a money step | Money step never retries; timeout/5xx/missing required output becomes `UNKNOWN` for money step (`UNKNOWN` is not terminal); `AMBIGUOUS`/`GATEWAY_FAULT` classifications | `pg-flow-engine/src/step.rs:9-12,1058,1426`; `pg-types/enums.rs:2608-2652` |
| Stale `UNKNOWN` | Poll worker never auto-fails `UNKNOWN`; after polling window escalates a P1 operator case (`DEFAULT_UNKNOWN_CASE_SLA_HOURS=24`) | `pg-workers/src/poll.rs:8-10,46-47,120,667-701` |
| Session expires while money in flight | ExpirySweeper asks gateway; refuses AML-held/terminal; past point-of-no-return becomes `UNKNOWN`; terminal writes conditional | `pg-workers/src/expiry.rs:1-8` |
| Operator resolves unknown | Admin routes `POST /internal/admin/attempts/:id/inquire`, operator case actions `MARK_SUCCEEDED`/`MARK_FAILED`, substatus `OPERATOR_RESOLVED_*` | routes-policy `admin/attempts`; `core-rs/src/routes/admin_operations/operator_cases.rs` action arrays; `pg-domain-flow/src/status.rs:293-318` |
| Duplicate checkout initiate | `idempotencyKey` replay returns 201 of existing `(link_id, idempotency_key)` attempt; unique constraint race served by `run_guard_with_replay` | `checkout/initiate_writes.rs:16,223-225,1782-1821`; schema unique constraint |
| Double confirm / finalize | Single-writer `FINALIZING` claim inside one transaction; idempotent finalize guard; `commitSlot` either advances counters or posts `SUSPENSE_SETTLEMENT` + refund draft + P1 case | `pg-flow-engine/src/finalize.rs:1-25,112-175`; `pg-domain-flow/src/transition.rs:16-25` |
| Duplicate payment across attempts | `attempt_groups_single_success CHECK (success_count <= 1)`; unique `(link_id, customer_fingerprint)` | `schema-snapshot.sql:3030,10432-10435`; `20261103000000_postgres18_init/migration.sql:2104,2807` |
| Duplicate webhook/inbound | `inbound_event_dedupe` unique `(gateway_code, dedupe_key)`; inbound processing result `DUPLICATE`; `REPLAY_DUPLICATE_WEBHOOK` confirm outcome | `pg-types/generated/meta.rs` (`InboundEventDedupe`); `checkout/inbound_writes.rs:370,508`; `checkout/confirm_writes.rs:572` |
| Insufficient funds | Fake Rails failure mode `TERMINAL_DECLINE_INSUFFICIENT_FUNDS` / error `INSUFFICIENT_FUNDS` (magic OTP `999999`, phone suffix `9901`); gateway outcome mapped to canonical `FAILED` / `TERMINAL_DECLINE` | `fake-rails-rs/src/chaos.rs:17-38,179-180,220`; `contracts_data.rs:344,437`; `pg-flow-engine/src/step.rs:1623-1637` |
| Screening / AML hold | 22-stage guard in one transaction: screening fail-closed (stage 13), confirmed match (14), velocity (15), AML rules (16), case (20), `substatus=AML_HOLD` (21), audit (22); hold keeps slot, no escrow before capture; decisions `ALLOW|FLAG|HOLD|CASE_ONLY|BLOCK` | `pg-guard/src/pipeline.rs:1-45,196-214,1130,1200`; `pg-guard/src/aml.rs:1-10,83-100` |
| AML release/void | Governance finalize: held `CREATED` attempt → `SUCCEEDED` (release, `AML_RELEASE` ledger template) or `FAILED` (`AML_VOID`, substatus `AML_VOID`), requires escrow for release | `pg-gov-exec/src/finance.rs:2406-2490,2567-2778`; `pg-flow-engine/src/transition.rs:132-137`; `pg-gov-exec/src/templates.rs:17,397` |
| AML confidentiality | Admin AML reads require `COMPLIANCE`/`MLRO` or `aml:read`/`aml:write`/`*`; operator cases refuse AML-confidential with `403 CASE_CONFIDENTIAL`; no-tipping-off guard blocks AML variables/case names to merchant/customer; confidential case types listed | `core-rs/src/routes/admin_aml.rs:1-15`; `admin_operations/support.rs:214`; `operator_cases.rs:8,969-972`; `pg-domain-comms/src/tipping_off.rs:66-84,146-205` |
| Circuit breaker | `HealthState` HEALTHY/DEGRADED/OPEN_BREAKER; GatewayHealth worker computes/expires overrides/probes; visible rails excludes `GATEWAY_OPEN_BREAKER`/`OPEN_BREAKER`; DEGRADED canary 5% default | `pg-types/enums.rs:1858-1892`; `pg-workers/src/platform_workers/gateway_health.rs:16,475-500`; `core-rs/src/routes/checkout/visible_rails.rs:1092-1104,34-45` |
| Reconciliation mismatch | Results `MATCHED, AMOUNT_MISMATCH, MISSING_AT_GATEWAY, MISSING_LOCALLY, DUPLICATE`; sources/runs/items; CSV/MT940/CAMT.053 parsers; missing-statement cases from schedule worker; XLSX parser unavailable | `pg-types/enums.rs:3177-3220`; `pg-domain-recon/src/lib.rs:1-12`; `pg-workers/src/remaining_workers/statement_schedule.rs:1-10`; `lifecycle_workers/background_jobs.rs:66,712-727,1127` |
| Refund | `AdjustmentType` includes REFUND; flow phase REFUND; admin `POST /adjustments` + `/reverse`; merchant external `POST /payments/:reference/refund`; sandbox three-phase refund operations recovered by worker | `enums.rs:863-990`; `routes-policy` external/admin adjustments; `pg-flow-engine/src/engine.rs:1,1397-1460`; `worker_ports/sandbox_refund_recovery.rs:24-43` |
| Dispute / chargeback | Dispute sources `WEBHOOK, STATEMENT, MANUAL`; states `OPENED, EVIDENCE_REQUESTED, EVIDENCE_SUBMITTED, WON, LOST, EXPIRED, WITHDRAWN`; admin/merchant evidence + attachments; chargeback adjustment; `CHARGEBACK_RESERVE` GL account; sandbox simulate/resolve LOST capped at unrefunded principal | `enums.rs:4842-4931,863-990,438-512`; `schema-snapshot.sql:3556-3574`; `sandbox/writes.rs:5449,5938-5970`; `core-rs/src/routes/admin_operations/finance.rs:152` |
| Suspense / late success | Slot already used routes settlement to `SUSPENSE_SETTLEMENT`; late success (`FAILED`/`EXPIRED` observed then success) posts and opens P2 late-success case | `finalize.rs:1-25,169-175`; `pg-types/enums.rs:3067` |
| Route breaker/health degradation | Gateway health derive: all active routes OPEN_BREAKER → OPEN_BREAKER; no healthy active route → DEGRADED | `platform_workers/gateway_health.rs:1206-1230` |

## 9. Integrations and external surfaces

- Fake Rails emulator (`fake-rails-rs`): PostgreSQL store (`storeMode":"postgres"`, schema v5 live; 20 tables incl `fake_accounts`, `fake_transactions`, `fake_rail_scenarios`, `fake_statements`, `fake_webhook_deliveries`, `fake_portal_sessions`), 20 provider contracts/manifests (`provider-contracts/*/v1/manifest.json`, 22 files + 321 docs under `docs/providers`), dedicated hosted/portal/control paths (`http.rs:319-411`); failure modes 10 (`chaos.rs:17-38`); magic inputs (`contracts_data.rs:437`); `/health` reports `executionPlane:"SANDBOX"` on the one live process while `fake_transactions` rows were all `LIVE` (`14,263` then `14,264`). `storeMode` Postgres and provider auth required (`FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true` in local env).
- 20 provider families & collection modes [manifest JSON]: `cbl_lypay` QR_DISPLAY+PUSH_APPROVAL; `dpay` OTP/REDIRECT/EMBEDDED/HYBRID; `edfali` OTP_PULL; `evo_pay` QR/PUSH/REDIRECT; `gpay_libya`, `hawelli`, `libyana`, `numo_pay` OTP/QR/PUSH/DEEP_LINK/HYBRID; `masrefy`, `mobicash`, `sahara`, `yussor` OTP/QR/PAY_CODE/HYBRID; `moamalat`, `mpgs` EMBEDDED+REDIRECT; `mypay` REDIRECT; `neompay` OTP/PUSH/QR/HYBRID; `onepay` QR/PAY_CODE/OTP/HYBRID; `plutu` OTP+REDIRECT; `sadad` OTP; `tlync` REDIRECT. Every manifest lists operations: credential check, pre-initiate, initiate, submit/confirm, verify/inquiry, cancel, void, capture, full/partial refund, reversal, settlement statement fetch.
- Provider policy (`pg-provider-policy/src/lib.rs:1-17,377-427`): four axes deployment env / execution plane / provider source / provider environment; non-production non-testing + Sandbox allows emulated or official sandbox; attested non-production testing-server Live allows emulated always and official sandbox only with `allow_official_sandbox_on_live=true`; production Live only official production; error `PROVIDER_POLICY_VIOLATION`, `TESTING_SERVER_ATTESTATION_INVALID`, `DESTINATION_NOT_ALLOWED`. Live health: plane LIVE, testingServer true, attested true, allowOfficialSandboxOnLive false.
- Object storage: `object-storage-daemon-rs` mTLS `/v1/health`, `/v1/blobs/*`, `/v1/planes/{plane}/blobs/*`, `/v1/trash/*`, `/v1/purge-trash`, `/v1/list/*` (`object-storage-daemon-rs/src/main.rs:719-936`); SDK `pg-objstore` with `pgos1`/`pgos2` envelope, per-plane HKDF KEKs (`plane.rs`), namespaces 9 (`StorageNamespace`), tiers HOT/COLD/QUARANTINE, statuses STAGING/QUARANTINE_PENDING_AV/QUARANTINE_REJECTED/ACTIVE/PURGED, AV scan statuses (`pg-types/enums.rs:5447-5636`); control-plane tables + maintenance worker. Live: `REMOTE_MTLS` at 127.0.0.1:4095, 608 ACTIVE objects, KEK 1, 608 active locks, 0 quarantine/scrub errors.
- Backup/DR: `backup-daemon-rs` pg-native engine, PGBKv3 chunked envelope (PGBKv2 readable) `crypto.rs:35-40`, paths `/v1/overview`, `/v1/backups/trigger`, `/v1/runs`, `/v1/drills`, `/v1/drills/run`, `/v1/policy`, `/v1/wal/*` (`server.rs:727-1132`); backups to local/S3 repositories, restore drills, object-storage manifest+escrow recovery (`object_storage.rs:42`); live overview: `engineMode:"pg-native"`, healthy true, wal lag 0, targets local-repo/postgres-primary present.
- Mail/SMS: SMTP transport (`SMTP_HOST/PORT/SECURITY/FROM...`; `pg-workers/src/lifecycle_workers/notification.rs:18-20,820-884`), SMS webhook payload signed (`pg-domain-comms/src/lib.rs`, `sms.rs`), `SmsMode` OFF/AUTH_ONLY/CRITICAL_ONLY/ALL (`pg-domain-comms/src/lib.rs:79-138`). Live: email enabled/configured source ENV_BOOTSTRAP, last delivery SENT; SMS enabled false missing `webhookUrl`,`webhookSecret`; local Maildev SMTP 1025 / inbox 1080 active, 18 messages.
- Google OAuth: merchant routes `/internal/merchant/auth/google/{start,callback,exchange}` (`routes-policy`; `merchant/auth_writes.rs:3811-4254,4889-5054`); live `GOOGLE_AUTH_ENABLED=false` and merchant `/auth/me` `googleEnabled:false`.
- Merchant outbound webhooks: endpoints/deliveries tables + Standard Webhooks signing/retry worker (`pg-workers/src/lifecycle_workers/merchant_webhook.rs:1-8`; routes `/internal/merchant/webhooks/*`, external webhook endpoints); live 0 endpoints/deliveries.
- Report engine: `pg-report-engine` read-only SQL compiler/executor/verifier/transcript/chrome/assets (`crates/pg-report-engine/src/lib.rs`); admin 31 routes, merchant 23 routes; XLSX/XML/DOCX office renderers for regulatory reports (`pg-office/src/lib.rs`, `pg-compliance/src/{generator,baseline,xml}.rs`); client-side Paged.js preview/print only (`SERVER_PDF` unimplemented; see §10).
- Regulatory reporting: `pg-compliance` baseline schemas (7 provisional: STR/LTR XML, PSP-M/AML-Q/AML-A XLSX, INC DOCX), filing gate (`gate.rs`), filing adapters MANUAL/HTTP (`external_filing_adapters`, `external_submissions`), reporting rules seeded provisional. Live: 6 reports (4 DRAFT, 2 SUBMITTED), 5 reporting rules, 5 AML rules.
- Command/seed tooling: `core-rs` CLI commands (migrate/schema/seed/admin/cases/audit/ledger/comms), `seed base`, `seed fake-rails`, `seed sandbox-providers`, `seed testing-live-providers`, `seed synthetic` (`bins/core-rs/src/seed/`); `provider-contracts` generator/check (`scripts/provider-contracts/`).

## 10. Truthful product limits / constraints observed

1. **XLSX statement parsing is unavailable.** Parser deliberately unwired; `XLSX_PARSER_UNAVAILABLE` 400 when format XLSX (`pg-domain-recon/src/lib.rs:11-12`; `pg-workers/src/lifecycle_workers/background_jobs.rs:66,712-727,1127`). Supported statement inputs: CSV, MT940, CAMT.053 (`pg-domain-recon/src/{csv,mt940,camt053}.rs`).
2. **No server-side PDF.** Report execution request mode `SERVER_PDF` answers `501 SERVER_PDF_NOT_CONFIGURED`; the working mode is `CLIENT_PAGED_VECTOR` (browser Paged.js preview/print) (`core-rs/src/routes/admin_report_engine/writes.rs:30-33,2620,2724-2727`; `backend-rs/PARITY.md:58-59`).
3. **Provisional regulatory schemas cannot file.** Only `CONFIRMED` schema can file; provisional baselines produce `PROVISIONAL_SCHEMA` validation and `409 REPORT_SCHEMA_NOT_CONFIRMED` / `REPORTING_RULE_PROVISIONAL` / `REPORT_OUTPUTS_REQUIRED` (`pg-compliance/src/gate.rs:1-13,160-260`; `baseline_schemas.rs:1-9`). The 7 seeded CBL baselines are provisional.
4. **Sandbox dispute resolution is a simulator.** `POST /internal/sandbox/merchant/payments/:attemptId/simulate-dispute` and `/disputes/:disputeId/resolve` accept outcome `WON|LOST` and notes only; no evidence upload in Sandbox; LOST creates a chargeback adjustment/journal capped at remaining unrefunded principal; open dispute limited to one per attempt (`sandbox/writes.rs:5449-5615,5938-6220`).
5. **Official-provider sandbox on Live is off by default.** Live `providerPolicy.allowOfficialSandboxOnLive=false`; Live emulated providers are permitted only because testing server is attested (`testingServer=true`, `testingServerAttested=true`). Production refuses testing-server mode and emulated providers except official production (`pg-provider-policy/src/lib.rs:240-268,377-427`). External official-provider live certification: `NOT VERIFIED` (not exercised; requires external credentials/hosts).
6. **Google OAuth is code-complete but disabled in the local server** (`GOOGLE_AUTH_ENABLED=false`; merchant `/auth/me` `googleEnabled:false`). Live login/registration without Google: `NOT VERIFIED` end-to-end (only code and disabled config checked).
7. **SMS is code-complete but not configured locally** (`enabled:false`, missing `webhookUrl`,`webhookSecret`; `communication/status` 200). Email is configured via local Maildev (SMTP 1025) and shows last delivery `SENT`.
8. **Fake Rails local footprint:** one Fake Rails process on 4104/8447 with PostgreSQL store v5; `/health` reports `executionPlane:"SANDBOX"` while `fake_transactions` contains 14,263–14,264 `LIVE` rows at checks (concurrent test activity); 201 accounts, 20 scenarios, 0 webhook deliveries. Plane separation for Fake Rails namespaces is implemented in code (`plane.rs`), and live rows observed were LIVE.
9. **Evolution tables are lazily seeded.** `config_definitions`, `feature_flags`, `worker_controls` were 0 rows at check; `ensure_evolution_seeded` seeds built-ins on first Evolution endpoint use (`core-rs/src/routes/admin_evolution.rs:402-439,653`). `platform_settings` 24 rows, `notification_templates` 62 rows.
10. **UAT Studio Data Lab runtime behaviour** (all 27 actions on live server, failure root causes) is `NOT VERIFIED` in this mapping pass (owned by Phase 0 Data Lab investigator; this pass only read the catalog counts and `/api/health`).
11. **Per-page browser interaction/authority enforcement on live portals** was not clicked through exhaustively in this pass; verified HTTP 200 for portals, admin/merchant logins, admin API summaries and DB state. Detailed UI journey: `NOT VERIFIED` here.
12. **External systems:** real bank/provider endpoints, two-host object-storage/backup restore drill, production TLS/ACME, and real Google/SMS providers were not contacted: `NOT VERIFIED`.
13. **TypeScript legacy parity** remains in some source comments/docs (`pg-domain-*` docstrings) and UAT Studio lists 10 "Rust deviations" and 9 "known bugs"; this is legacy documentation metadata, not a claim of working TypeScript backend. Plan R8 asks for removal in redesign.

## 11. Checked live (test server, 2026-12-22 ~19:55–20:00 UTC)

Commands were read-only or normal login/API reads; no product code/config/database writes. Secrets loaded from `deploy/deploy.local.env` in shell, never printed/stored. Exact DB counts can change under concurrent test activity.

- **Services (systemd active):** `pg-core-back`, `pg-core-sandbox`, `pg-admin-back`, `pg-merchant-back`, `pg-checkout-back`, `pg-fake-rails-back`, `pg-backup-daemon`, `pg-object-storage-daemon`, `pg-mail-sink`, `pg-uat-studio`, `postgresql@18-main`, `redis-server`.
- **Ports listening:** 127.0.0.1:4000 core Live (mTLS), 4005 core Sandbox (mTLS), 4090 backup, 4095 object storage, 4101 admin-edge, 4102 merchant-edge, 4103 checkout-edge, 4104 Fake Rails, 5299 UAT Studio, 5432 PostgreSQL, 1080/1025 Maildev, 8447/8448 nginx Fake Rails/UAT, 8080 admin, 8085 merchant, 8083 checkout (`ss -ltn`).
- **HTTP status:** admin `http://127.0.0.1:8080/` 200 (`Payment Gateway · Admin`), merchant `http://127.0.0.1:8085/` 200 (`Payment Gateway · Merchant`), checkout `http://127.0.0.1:8083/` 200 (`Payment Gateway · Checkout`), Fake Rails `https://127.0.0.1:8447/` 200, UAT `http://127.0.0.1:5299/` 200, Maildev `http://127.0.0.1:1080/` 200. UAT nginx `:8448` returns 401 without basic auth (expected).
- **Edge health:** `GET :4101/health` 200 `status:ok service:admin-back release:v0.1.0-e16019f1`; `:4102/health` 200; `:4103/health` 200.
- **Core health (mTLS using admin-edge client cert):** 200 `status:ok service:core-back release:v0.1.0-e16019f1`; 29 workers, `not_running=[]`, `workers_with_error=[]`; leader held 10 keys; queue enabled/queued 0/degraded false; `providerPolicy`: plane LIVE, development, testingServer true, attested true, allowOfficialSandboxOnLive false. Worker ticks include OutboxRelay 22,365, BackgroundJob 22,235, MerchantWebhook 22,245, InboundInbox 11,564, Poll 8,904, etc.; GatewayHealth failures=3 (lastError null).
- **Admin login/API:** `POST /api/v1/admin/auth/login` with `dev-admin@payment-gateway.local` → 200 token; role `COMPLIANCE`. `GET /api/v1/admin/stats/overview?period=30d` 200: attemptsTotal 2,431; succeeded 1,302; counted 1,899; merchantsActive 43, pending 5. `GET /api/v1/admin/system/jobs-outbox/summary` 200: unpublishedOutbox 0, jobs24h all 0, failedNotifications 28, ledger shards 2,847, shardsBehind 0, failedShards 0. `GET /api/v1/admin/merchants/summary` 200: total 66 (ACTIVE 43, PENDING 5, SUSPENDED 6, REJECTED 5, CLOSED 7). `GET /api/v1/admin/approvals/summary` 200: 171 pending (125 ADJUSTMENT, 41 OPERATOR_CASE, 2 GATEWAY_VERSION, 2 MERCHANT, 1 AML_CASE), 121 expired, 41 expiring soon, 2 emergency due, oldest 18,299 h. `GET /api/v1/admin/operator-cases/summary` 200: 1,176 total (417 open, 157 in progress, 41 pending checker, 561 resolved; P1 747, P2 386, P3 43). `GET /api/v1/admin/routes/summary` 200: 20 routes all ACTIVE/HEALTHY/20 rail-gateway pairs. `GET /api/v1/admin/aml/reports/summary` 200: 6 reports (4 DRAFT, 2 SUBMITTED; 4 PERIODIC_RETURN, 2 SUSPICIOUS_ACTIVITY). `GET /api/v1/admin/settings/communication/status` 200: email enabled/configured (ENV_BOOTSTRAP, lastDeliveryAt recent, SENT), sms enabled false configured false missing webhookUrl/webhookSecret. `GET /api/v1/admin/system/backups/overview` 200: engine pg-native, healthy true, wal archiveLagSeconds 0, targets healthy. `GET /api/v1/admin/object-storage/summary` 200: health ok mode REMOTE_MTLS at `https://127.0.0.1:4095`, activeKekVersion 1, 608 ACTIVE objects, activeLocks 608, quarantine 0, scrubErrors 0.
- **Merchant login:** one `POST /api/v1/merchant/auth/login` with `dev-merchant@payment-gateway.local` → 200; `GET /api/v1/merchant/wallets` → 200 total 1; `GET /api/v1/merchant/auth/me` (later) showed `emailConfigured:true, smsConfigured:false, googleEnabled:false`. Repeated login attempts returned 429 `RATE_LIMITED` (limiter working).
- **Checkout:** DB pending link key found; `GET /api/v1/pay/:linkKey` 200; `GET /pay/:linkKey` 200.
- **UAT Studio `/api/health`:** `ok:true service:uat-studio`, catalogSummary 18 acts/80 steps/550 checks/33 workers/26 transcripts/27 safeguards/145 routes/9 known bugs/10 rust deviations/27 data actions/9 evolution features/1,613 min.
- **Maildev `GET /messages`:** 18 messages; local SMTP sink active.
- **Database (`payment_gateway_monolith`, PG 18.7, schema 54, user `gw_core_user`):** merchants 66; payment_links 8,500; payment_attempts 14,915 (SUCCEEDED 8,625; FAILED 2,906; EXPIRED 1,576; CANCELLED 643; BLOCKED 519; DISPUTED 203; UNKNOWN 163; REFUNDED 159; PARTIALLY_REFUNDED 114; CREATED 7); journal_entries 13,546; journal_lines 57,796; unbalanced entries with lines = 0; users 172 (COMPLIANCE 4, FINANCE 3, GATEWAY_ADMIN 5, MERCHANT_ADMIN 66, MERCHANT_CASHIER 25, MERCHANT_STAFF 56, MLRO 3, OPERATOR 6, SECURITY_ADMIN 2, SUPPORT 2); gateways 20 (all EMULATED_FAKE_RAILS/EMULATOR); rail_routes 20 ACTIVE; credential_sets 20; gateway_auth 56; confirmation_channels 60; wallets 96; kyb_documents 448; storage_objects 608 all ACTIVE; operator_cases 1,176; approval_requests 999 (PENDING_REVIEW 171, EXECUTED 741, EXPIRED 60, REJECTED 21, APPROVED 6); aml_cases 133; audit_log 3,819; disputes 203; adjustments 657 (EXECUTED 505, PENDING_REVIEW 125, REJECTED 20, APPROVED 6); cashout_requests 160 (COMPLETE 120, PROCESSING 9, REJECTED 19, PENDING 12); reconciliation_runs 160; reconciliation_items: MATCHED 3,677, AMOUNT_MISMATCH 37, MISSING_AT_GATEWAY 33, DUPLICATE 18, MISSING_LOCALLY 12; notifications 4,470 (DELIVERED 2,663, SUPPRESSED 1,760, FAILED 28, SENT 19); regulatory_reports 6; aml_rules 5; reporting_rules 5; platform_settings 24; notification_templates 62; access_roles 7; access_role_authorities 82; gl_accounts 129 (max shard_count 128); gl_account_shards 2,847; gl_shard_checkpoints 2,847; gl_shard_repairs 0; journal_lines monthly/v2 partitions 75; config_definitions/feature_flags/worker_controls 0 (lazy seed on first Evolution read).
- **Sandbox database (`payment_gateway_sandbox`, schema 54):** at one check 0 merchants/0 attempts/20 gateways/20 routes/9 users/0 wallets; a moment later 1 merchant/1 attempt/20 gateways/20 routes/10 users/1 wallet — concurrent test activity; 20 emulated providers/routes present in both checks.
- **Fake Rails:** `/health` 200 `status:ok release:0.1.0 storeMode:postgres schemaVersion:5 executionPlane:SANDBOX ready:true`; `/rails/edfali` 200 `gateway:edfali collectionModes:[OTP_PULL]`; Fake Rails PG DB tables 20; accounts 201; transactions 14,263 LIVE at first query, 14,264 at later query; scenarios 20; webhook deliveries 0.

### Not verified in this pass
- Live browser interaction tests of every portal screen/authority; only HTTP status, login and API/DB checks.
- All 27 UAT Studio Data Lab actions end-to-end.
- Real external provider/sandbox certification, Google OAuth, SMS delivery, two-host backup/object-storage restore drill, production deployment.
- Source-inspected behaviours marked `[src]` were not each executed live.
