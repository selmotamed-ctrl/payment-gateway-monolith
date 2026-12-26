# UAT Redesign Audit

Date: 2026-12-22 (Africa/Tripoli). Planner: `deepseek-v4.1-flash` session.
Scope: the current UAT Studio (`uat-studio/`) and the test server described by `deploy/deploy.local.env`.
This audit changes no product code and no live data. Read-only checks only.

**Evidence rule.** Every statement below is either verified by a command/file/line noted here, or explicitly marked **not verified**. The Rust code in `backend-rs/` is the source of truth. Old documents and old UAT prose were treated as unconfirmed until checked against code or the live stack.

---

## 0. Executive verdict

The current UAT fails the redesign brief on every mandatory requirement. It is a 18-act, 80-step, 550-check narrative with a card wall, manual self-graded checkboxes, a parity taxonomy that only makes sense for the retired TypeScript port, and a Data Lab whose live actions fail on the test server.

| Requirement | Current verdict | Decisive evidence |
| :--- | :--- | :--- |
| R1 start from scratch | **FAIL** | 18 acts, 80 steps, same story cast/acts/cards remain (`uat-studio/catalog/*`, `/api/catalog`). |
| R2 standalone steps + direct links | **FAIL** | No URL/history routing in `uat-studio/web/src/main.ts`; reload returns to Dashboard. 72/80 steps link to dead `localhost:5101–5104`. |
| R3 cold-reader clarity + system-judged pass | **FAIL** | 0 auto-evaluated checks; all 550 are manual checkboxes and the verdict is a separate manual button. Only 1/550 checks has the "Explain" fold. Default run already has 8 passed steps / 16 checked checks with blank notes/evidence. |
| R4 plain surface + engineering folds | **FAIL** | 0 `<details>` folds in Story; engineering references, raw endpoints, 130 commands (~46k chars) and a "Platform Note" on all 80 steps are always visible. |
| R5 no junk, one obvious action | **FAIL** | Story step at 1440 px = 9 card sections, 74 buttons, 18,143 chars, 5,608 px tall; Dashboard = 23 cards, horizontal overflow (1,523 px vs 1,440 viewport); Data Lab = 27 cards + duplicate docs, 5,713 px tall; phone widths break. |
| R6 complete coverage incl. failures | **FAIL / NOT DEMONSTRATED** | Coverage matrices are hardcoded lists checked only against themselves; 44 checks delegate to `cargo` in a repo checkout; 9 checks/10 steps allow `BLOCKED`; no capability→proof matrix. |
| R7 Data Lab works on test server | **FAIL** | 0/27 actions work out-of-box as configured; details in §4. |
| R8 remove parity | **FAIL** | 63 `PARITY` checks in 47 steps, 26/80 non-EXACT steps, Platform Note on 80/80, parity tab/badges/comparator, 10 deviation entries, parity files/tests/scripts elsewhere in repo; inventory in §5. |
| R9 new out-of-box teaching method | **FAIL** | No game, map, simulator, or new learning model exists in UAT Studio. |

---

## 1. Test server under test (from `deploy/` and live read-only checks)

The only deployment document present in the tree is `deploy/deploy.local.env` (mode `0600`, gitignored). It describes a single-host local test stack on `MoHANED` (WSL2 Ubuntu 24.04, 12 CPU, ~14 GiB RAM), release `v0.1.0-e16019f1`. The older `docs/runbooks/testserver-deployment.md` describes a different host (`102.203.203.96`) and stale accounts; it is not the running test server.

| Component | Live state / address | Evidence |
| :--- | :--- | :--- |
| PostgreSQL 18.7 | `127.0.0.1:5432`, external-managed; Live `payment_gateway_monolith` (schema 54, 83 migrations), Sandbox `payment_gateway_sandbox`, Fake Rails DB, audit/log DBs | psql read-only; `config validate` says `database.mode = external` |
| Redis | `127.0.0.1:6379` | `ss -ltn`; unit active |
| Core Live | `https://127.0.0.1:4000` (mTLS) | `/health` with internal client cert 200; without cert TLS rejects |
| Core Sandbox | `https://127.0.0.1:4005` (mTLS) | `/health` 200; DB `payment_gateway_sandbox`; plane `SANDBOX` |
| Admin edge / portal | `:4101` / `http://127.0.0.1:8080` | `/health` 200; portal 200 |
| Merchant edge / portals | `:4102` / `:8082` public, `:8085` LAN | `/health` 200; portal 200 |
| Checkout edge / portals | `:4103` / `:8083` public, `:8086` LAN | `/health` 200; portal 200 |
| Fake Rails | `:4104` API, `https://127.0.0.1:8447` tester portal (self-signed) | `/health` 200 `storeMode=postgres schemaVersion=5` |
| Object vault / backup | `https://127.0.0.1:4095` / `https://127.0.0.1:4090` (mTLS) | `/v1/health` 200; backup `/health` 200; overview healthy |
| Mail sink | SMTP `:1025`, inbox `:1080` | HTTP 200; in-memory |
| UAT Studio | direct `http://127.0.0.1:5299` (no auth), nginx `http://127.0.0.1:8448` basic auth | `/api/health` 200 (18 acts/80 steps/550 checks); `:8448` 401 without auth |
| Portals with LAN hostnames | `admin.pg.lan`, `merchant.pg.lan`, `checkout.pg.lan`, `uat.pg.lan`, `fakerails.internal` are not in `/etc/hosts`/DNS | use loopback/IP |

Verified live seed counts (psql read-only):
- Live: 66 merchants, 172 users, 20 gateways/rails/routes, 14,915 attempts (8,625 SUCCEEDED, 2,906 FAILED, 1,576 EXPIRED, 643 CANCELLED, 519 BLOCKED, 203 DISPUTED, 163 UNKNOWN, 159 REFUNDED, 114 PARTIALLY_REFUNDED, 7 CREATED), 8,500 links, 13,546 journal entries / 57,796 lines, 608 storage objects, 448 KYB documents, 1,049 operator cases.
- Sandbox: plane `SANDBOX`; 20 gateways / 20 credential sets; 0 attempts, 0 links, 0 merchants (demo fixtures not seeded). UAT/Data Lab must be able to prepare this.

Test-server defects that block a complete UAT experience (read-only checks):
1. **UAT default runs point to dead URLs.** `run-local-default` and `run-staging-default` use `http://localhost:5101..5104` (`uat-studio/server/db.ts:30-48,503-540`). `POST /api/runs/run-local-default/probe` returns 11/15 reachable; all four portal probes time out. 72/80 steps have Open Route buttons to these dead URLs.
2. **Data Lab service is unconfigured** (`pg-uat-studio.service` has only `UAT_HOST/PORT/UAT_DB_PATH/NODE_ENV`; no DB URL, Fake Rails token, KMS or repo path). See §4.
3. **Backup gap.** Scheduled delta `2026-12-22T07:33Z` FAILED because `summarize_wal=off`; latest PASSED full backup is `2026-12-20T12:47Z` (11,316,703 bytes), before the synthetic seed finished 12:53:10Z; `summarize_wal=off`, `archive_mode=off`, `shared_buffers=128MB` on the external DB. Verified via mTLS `/v1/overview` and psql `SHOW`.
4. **Fake Rails portal shows Degraded.** `https://127.0.0.1:8447/ready` is served the SPA `index.html`; backend `:4104/ready` returns valid ready JSON. Nginx has no `/ready` proxy (`/etc/nginx/sites-enabled/pg-fake-rails.conf`). Verified by curl.
5. **Core leader health stale counter** (`backendPid` cached at connect vs changed backend PID; `lostCount` > 8k; repeated `WORKER_STALE` cases). Reported by the environment sub-audit; treat as an environment issue to raise with the test-server owner, not a UAT content bug.

Test accounts that actually exist in the live DB: `dev-admin@payment-gateway.local` (`COMPLIANCE`, active, maker+checker, MFA off), `dev-checker@payment-gateway.local` (`MLRO`, active, MFA off), `super-admin-1@pg.dev`/`super-admin-2@pg.dev` (`GATEWAY_ADMIN`), `dev-merchant@payment-gateway.local` (`MERCHANT_ADMIN`, active, app-scoped; dashboard stats return `403 APP_SCOPE_RESTRICTED`), Fake Rails tester `tester_admin`. The `alaa@pg.dev`, `ayoub@pg.dev`, `moatasem@pg.dev`, `salem@pg.dev`, `security@pg.dev` accounts in the old runbook do not exist. Passwords live only in `deploy/deploy.local.env` / `.pgctl-state` and must never be written into tests, docs or screenshots.

Browser/test tooling verified: Playwright 1.64.1 and Chromium 156 (cached at `~/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`), Bun 1.4.4, Rust/Cargo 1.90 (`/home/salem/.cargo/bin/cargo`, not in the `pguat` service PATH), Vitest 5.0.5, node_modules present in all portals/tests/uat-studio/companion-app. UAT live tests (`cd uat-studio && bun test`) pass 11 tests / 7,168 assertions but only test static catalog strings and dry-run responses; they execute no live Data Lab action.

---

## 2. System map (from Rust source and route policy)

`backend-rs/bins/core-rs/routes-policy.json` contains **672 routes**: 352 GET, 248 POST, 30 PATCH, 28 PUT, 14 DELETE; channels admin 456, merchant 126, sandbox 67, checkout 20, internal 3. `pg-types` generated enums contain ~131 enums and the DB schema snapshot has 247 public tables (current schema 54 / 83 migrations).

### 2.1 Runtime topology and trust boundaries

- **Portals** (admin-front, merchant-front, checkout-front, fake-rails-front) are browser SPAs. They call only their edge BFFs under `/api`. They never hold DB credentials or KMS keys.
- **Edges** (`admin-edge`, `merchant-edge`, `checkout-edge`) authenticate sessions, enforce route guards/limiters/uploads/CORS/security headers, translate contracts, and call core over mTLS with per-edge client certificates. Edges have no database connection.
- **Core** (`core-rs`) owns PostgreSQL 18, Vault/KMS encryption, business rules, ledger, governance, workers, report engine, compliance, object-storage control plane, Fake Rails control, and provider egress. Live and Sandbox cores use separate databases, planes and KMS/KEK contexts; Fake Rails is a shared process with per-plane namespaces and provider credentials.
- **Daemons**: `fake-rails-rs` (dedicated PostgreSQL store, 20 emulated provider families, portal/control API), `backup-daemon-rs` (pg-native full/delta/WAL, restore drills, object-storage backup/KEK escrow), `object-storage-daemon-rs` (mTLS pgos2 vault, per-plane live/sandbox stores), `wal-fetch`.
- **Operator tooling**: `pgctl` (deploy, config import/validate, plan, provision, release, local, stress/lab, cutover historical, state backup/restore), `core-rs` CLI (migrate, schema, seed, admin, cases, audit, ledger, comms).

### 2.2 Domain capabilities and code locations (evidence)

| Area | Capabilities incl. failure paths | Main code locations |
| :--- | :--- | :--- |
| Platform/security | startup schema check, plane fence, mTLS CN auth, JWT sessions (EdDSA + legacy HS256 during window), refresh-token family rotation/reuse detection, logout/allSessions revocation, MFA challenge + resend cooldown + lockout, email verification, password reset, Google OAuth PKCE, CSRF double-submit cookie mode, API tokens v2 (`pg_<plane>_<id>_<secret>`) with IP allowlist, rate limiters (edge Redis sliding/fixed), JWKS/introspection | `backend-rs/bins/core-rs/src/{config,auth,auth_v2}.rs`, `crates/pg-domain-auth/src/**`, `crates/pg-mtls/src/**`, `crates/pg-http/src/**`, edge servers |
| Staff/RBAC/governance | users/roles/direct authorities, invitation/activation, maker-checker approvals (33 subject types incl. USER, WALLET, APPLICATION, POS_TERMINAL, GL_SHARD_REPAIR, REPORT_AML_BYPASS, PLATFORM_SETTING, WORKER_CONTROL, FEATURE_FLAG, CONFIG_DEFINITION_OVERRIDE, CASHOUT_REQUEST...), approval execute/withdraw/expiry, emergency suspensions/ratification/auto-lift, audit log + hash chain + anchors + retention, legal holds | `routes/admin_system/{users,roles}.rs`, `routes/admin_operations/{approvals,approval_actions}.rs`, `crates/pg-gov-exec/src/**`, `pg-domain-gov`, `pg-domain-auth` |
| Settings/communications | platform_settings registry + typed definitions, secret sealing, restore-apply, scheduled versions/effective windows, communication settings/email SMTP/SMS webhook/policy/templates, outbox notifications, communication monitor cases, payment webhook fanout | `routes/admin_system/settings.rs`, `routes/admin_writes/settings.rs`, `routes/merchant/auth_writes.rs`, `crates/pg-domain-comms`, `pg-redis`, `pg-workers` |
| Merchant lifecycle | public register/verify/login/OAuth, onboarding wizard, beneficial owners/payout details, join requests + four-eyes review/SLA pause, KYB documents upload + AV scan/quarantine/expiry/revalidation, merchant status/suspend/reinstate/close, merchant 360, wallets/applications/links/tokens/team/webhooks/POS/reports | `routes/admin_operations/onboarding.rs`, `routes/merchant/{onboarding_writes,auth_writes,account*,commerce*,report_writes}.rs`, `routes/admin_writes/merchants.rs`, `crates/pg-gov-exec`, `pg-workers` |
| Payment catalog | gateways (provider source/environment/classification, policy matrix), environments/credentials (write-only vault, rotation, expiry), gateway versions + flow builder + 12 go-live gates + simulator, AI spec importer (transcript/generate/verify/import), rails + customer fields + logos, rail routes/weights/health overrides/circuit breaker, commission profiles, velocity rules | `routes/admin_gateways/**`, `routes/admin_writes/catalog.rs`, `routes/admin_writes/spec_importer.rs`, `crates/pg-provider-policy`, `pg-spec-importer`, `pg-domain-flow` |
| Sandbox + Fake Rails | parallel Sandbox plane control, seed demo/history, global/merchant reset, all 20 emulator provider contracts, fake accounts/holds/daily limits, clearing pools/statements/settlement, scenario presets/chaos magic inputs, webhook delivery + replay, hosted checkout/redirect/widget, provider auth/credentials, testing-live-emulator seeding on attested test server | `routes/sandbox/**`, `bins/fake-rails-rs/src/{rails,portal,chaos,accounts,webhooks,statements,provider_auth,contracts_data}.rs`, `seed/sandbox_providers.rs`, `seed/data/emulator/providers.json` |
| Checkout/payments | hosted pay summary, visible rails (health/cost/priority/weighted/maintenance/limits), link/QR/POS SSE, 9 collection modes × 5 client-action renderers, initiate/confirm/resend/cancel/capture/client-event/return, inbound callbacks with signature/IP/env/channel binding + dedupe + async flag, attempt state machine (`CREATED`, `INITIATING`, `AWAITING_CUSTOMER`, `AUTHORIZING`, `VERIFYING`, `UNKNOWN`, `SUCCEEDED`, `FAILED`, `EXPIRED`, `CANCELLED`, `BLOCKED`, `PARTIALLY_REFUNDED`, `REFUNDED`, `DISPUTED`), timeout→UNKNOWN, late success, conflicts, slot reservation/grace, sandbox inspector/simulation | `routes/checkout/**`, `crates/pg-guard/src/**`, `pg-flow-engine/src/**`, `pg-domain-flow/src/{status,transition,slots,visible_rails}.rs`, `pg-egress`, `pg-upstream` |
| Money | double-entry ledger templates + poster, 128/64/16 shard widths, sequenced per-shard checkpoints, invariant, shard repair (auto/manual CAS + approvals), wallet locks, payment link slots, commission netting, cash-out state machine + Libyan business-hours SLA, adjustments/refunds, disputes/chargebacks + evidence vault, reconciliation uploads (CSV/MT940/camt.053), settlement sweeps, fee variances, statements, currency isolation | `crates/pg-ledger/src/**`, `crates/pg-domain-ledger`, `pg-gov-exec/src/{commerce,finance}.rs`, `pg-workers/src/{checkpoint,ledger...}`, `routes/admin_ledger/**`, `routes/admin_operations/{finance,reconciliation}.rs`, `crates/pg-domain-recon` |
| Case management / AML / compliance | type-aware operator cases (66 types, refs/timeline/links/actions/source-clear), gateway inquiries/schedules, AML screening rules/cases/hold-escrow/resolution, SAR/STR/LTR reporting, CBL regulatory schemas (XML/XLSX/DOCX), report drafting/approval/filing adapters/incidents, confidentiality/anti-tipping-off, academy certificates | `lib/operatorCases` port in `crates/pg-workers/src/{cases,monitor}.rs`, `routes/admin_aml/**`, `routes/admin_writes/aml.rs`, `crates/pg-compliance`, `pg-office`, `routes/admin_operations/incidents.rs` |
| Report engine | catalog/specs/assets/chrome/transcripts, AI transcript validation 5 layers, read-only query executor + SQL safety, PII/AML redaction, maker-checker AML bypass, versioning/migration queues, merchant report runner/host allow-list/quotas/kill switch, client Paged.js A4 vector preview/print/Excel | `crates/pg-report-engine/src/**`, `routes/admin_report_engine/**`, `routes/report_host/**`, `routes/merchant/report_*.rs`, `tests/report_transcripts.rs` |
| Evolution v2 | scoped Config Registry + rollback, feature flags, policies/retry/calendar, worker controls/money-critical guards/ops metrics, sandbox reference sync, v2 tokens + external event feed + OpenAPI/AsyncAPI, MT940/camt.053 source preview, Ed25519 JWKS/introspection, dynamic report/evolution UI | `routes/admin_evolution.rs`, `routes/merchant_evolution.rs`, `routes/auth_v2.rs`, `pg-config`, `pg-gov-exec`, `pg-deploy-config` |
| Object storage/backup/ops | pgos2 encrypted vault, plane isolation, locks/retention/legal holds/quarantine/GC/scrub/rewrap, backup overview/catalog/policy/trigger/drill, pg-native full/delta/WAL + restore drill invariants, platform monitor (14 checks), workers/outbox/jobs/audit/log/replica health, metrics | `crates/pg-objstore/src/**`, `bins/{object-storage-daemon-rs,backup-daemon-rs}/src/**`, `routes/admin_extras/{backups,storage}.rs`, `pg-workers/src/{monitor,platform_workers,compliance_workers,lifecycle_workers}.rs` |
| Guide/Academy/companion | Admin Guide v2 (books/articles/glossary/playbooks/safeguards/edge cases/tools/simulators), Academy tracks/modules/lessons/labs/exams/certificates/public verification/team governance, merchant Guide + developer API studio, offline Android companion content bundle & OTA | `admin-front/src/{content,pages,components}/guide|academy`, `crates/pg-domain-academy`, `routes/admin_academy/**`, `routes/checkout/academy.rs`, `companion-app/**` |

### 2.3 Background workers (Rust truth vs current UAT)

`backend-rs/bins/core-rs/src/worker_runtime.rs` defines 30 worker names (29 registered by default: `RetentionWorker` is off unless `WORKER_RETENTION_ENABLED=true`) including `AmlMonitoringWorker` and `SandboxRefundRecoveryWorker` (`:1610`). The current UAT lists 33 "workers", of which 2 are retired TypeScript timers marked `N/A` (`DedicatedPostgresLogSink`, `PostgresReplicaReadStore`), and it omits `AmlMonitoringWorker` and `SandboxRefundRecoveryWorker`; several names/cadences also differ from runtime names. The UAT worker matrix must be regenerated from the Rust registry. Worker families: outbox relay/audit shipper/ledger invariant/checkpoint/shard scaler/partition maintenance/anchor/object vault, expiry sweeper/poll/inbound inbox/notification/join expiry/screening/KYB expiry & scan/retention/background jobs/expiry notice/deadline/housekeeping/statement schedule/consistency/webhook/regulatory report/commission netting/gateway health/platform monitor/AML monitoring/sandbox refund recovery.

### 2.4 Payment failure paths that must be taught and proved

- Wrong OTP (retryable; 3rd failure terminal `FAILED`), OTP resend cooldown, OTP expiry, cancel/expire.
- Timeout/5xx on a money step → `UNKNOWN`; never resubmit; slot held; case + inquiry; late success/conflict handling; manual resolution with evidence and maker-checker.
- Duplicate callback / duplicate confirm idempotency; slot single-use conflict (`409`), link slot counter audit.
- Insufficient funds/limit exceeded/terminal decline; malformed/unmapped success body; amount mismatch/rounding; currency mismatch isolation; negative/over cap refund refusal; partial refund capability/window; refund idempotency and recovery.
- Chargeback/chargeback-reversed, reserve debit, ceiling check; merchant-direct no-wallet-credit paths; suspense settlement for late payment after link reuse.
- AML hold/escrow after capture, release/reject/escalate, anti-tipping-off; suspended/frozen application/wallet/POS block; maintenance/circuit breaker route exclusion.
- Backup restore restores full object manifest, not only a sample; object storage plane isolation; legal hold blocks GC.

### 2.5 Gaps found while mapping (to carry into coverage matrix)

- **Product behavior that currently fails or is unavailable and must be taught truthfully:** XLSX statement parsing is unavailable (`XLSX_PARSER_UNAVAILABLE` from `parse_statement_rows` and the background job; `routes/admin_writes/finance.rs:67-75`, `crates/pg-workers/src/lifecycle_workers/background_jobs.rs`); manual object-storage `rewrap`/`av-scan` are implemented in `routes/admin_extras/writes.rs` (`run_rewrap_batch`/`run_av_scan_batch`) and return real `{rewrappedCount}`/`{scannedCount}` results, not refusals; all 7 regulatory report baselines are `PROVISIONAL` and cannot file (`crates/pg-compliance/src/{baseline_schemas,gate}.rs`); `SERVER_PDF` is intentionally not offered (`501 SERVER_PDF_NOT_CONFIGURED` in admin/merchant report execution, client-side Paged.js is the supported renderer); `payment.authorized`/`payment.captured` fanout topics have no direct producer found (only tests/fanout); admin edge does not expose 3 core admin routes (`GET /internal/admin/health`, `GET /internal/admin/runtime/auth-limit`, `PUT /internal/admin/gateway-versions/:vid/rollback-version`); merchant edge lacks direct credential verify route; cash-out query uses `status` vs core `state` and vocabularies differ; `ApprovalSubjectType::is_executable_by_dispatcher` omits `GATEWAY` while dispatcher handles it; credential set writes are direct+audited (not maker-checker). None of these may be hidden or turned into a false "green" check.

- Current UAT has no proof that any of the above is exercised; coverage counts are hardcoded and stale.
- Some capabilities are only exercised by build-time CLI tests in the current UAT (e.g. 44 `cargo` checks), not against the deployed test server.
- Official-provider sandbox and attested testing-server live certification remain externally blocked by lack of external credentials/hosts (documented in project tracker); on the test server all providers are emulated Fake Rails. The new UAT should mark those rows `blocked-external` with a reason, never blank.
- There is no live demo fixture for a fast, deterministic happy-or-failure payment except what Data Lab would prepare; Sandbox DB currently has 0 merchants/links/attempts.

---

## 3. Newcomer / current UAT audit (evidence)

Method: walked the live UAT API and rendered UI in headless Chromium at 1440/1280/390 px, read catalog text and source; no code access assumptions for the cold-reader findings. Full act-by-act evidence came from the independent newcomer pass; key claims below were re-checked.

### 3.1 Structural failures

- **No direct links.** `uat-studio/web/src/main.ts` contains no `pushState`, `replaceState`, `popstate` or hash routing. Selecting a step leaves URL at `http://127.0.0.1:5299/`; reload resets to Dashboard. Prerequisite instructions rely on earlier acts and artifacts (e.g. "from Act 5", "from Scene 8.4", `/tmp/admin-auth.txt`).
- **Pass/fail is self-graded.** All 550 checks are checkboxes (`StoryView.ts:443-600`), the verdict is a manual button (`StoryView.ts:696-725`, `main.ts:1210-1225`), and the server accepts any verdict with no evidence requirement (`server/index.ts:428-448`). Default run `run-local-default` already has `act01-s01`–`act02-s04` (8 steps) PASSED, 16/550 checks, all with `notes=""`, `evidence=""`, `observedStatus=""`.
- **Zero system evaluation.** Only one check has a help/explain fold (`act02-s04-c6`, `catalog.test.ts:136-151`); 0 checks execute automatically or judge from real state. `stackProbe` only tests TCP connect/HTTP reachability and is not connected to any step verdict.
- **Card walls and no single next action.** Live Story step `act03-s01` at 1440 px: 9 card sections, 74 buttons, 18,143 visible chars, 5,608 px tall, 0 `<details>` folds. Dashboard: 23 cards, scrollWidth 1523 vs 1440 viewport, 4,869 px tall. Data Lab: 27 action cards + 2 duplicate Evolution cards, 5,713 px tall. Phone 390 px: Story width 719, Data Lab width 445 / height 14,959, Dashboard width 564 / height 11,743.
- **Story premise.** All 80 steps render a story prologue/persona/Platform Note; the cast and acts are retained narrative, not standalone system explanation. Terms like `mTLS`, `systemd`, `LoadCredential`, `EMULATED_FAKE_RAILS`, `OFFICIAL_PROVIDER`, `Ed25519 attestation`, `plane-guard triggers`, `pgos2`, `DEK/KEK` appear in prose/checks before plain definitions; glossary is a collapsed alternate tab.
- **Parity noise everywhere.** 63 `PARITY` checks in 47 steps; 54 EXACT / 22 KNOWN_DEVIATION / 4 CLI_GATE; Platform Note on all 80; badges/pills; Coverage tab "Deviations & 501 Boundaries"; Compare tab "Baseline vs Candidate Run Comparator"; deviation list only 10 entries while steps reference 34 DEV IDs and `DEVIATIONS.md` has 114.
- **Dead/misnamed links and stale counts.** `{{fakeRailsFront}}/chaos` (actual `/scenarios`), `{{adminFront}}/cases` (actual `/operator-cases`), `/audit` (actual `/audit-logs`), `/system/workers` (actual `/jobs-outbox?tab=workers`), `/assets` (no route), `/invariant` (actual `/finance/invariant`); Merchant 360 tab names don't match; "Scenes 18.3–18.5" inside Act 7; Act 17 counts contradict metadata (14 vs 15 books, 32 vs 36 playbooks, 25 vs 27 safeguards, 16 vs 18 labs, 11 vs 13 drills).
- **Stale/answered known-bug register.** 9 bugs including 3 marked `[Resolved]`; several checks pass by "recording" a bug (BUG-10, BUG-03, BUG-04, BUG-08, BUG-02). Code inspection shows BUG-02/05/08 likely stale while BUG-10 still looks real.
- **Conditional / non-deterministic checks.** 93 checks use conditional wording ("if …"); 9 checks across 10 steps tell tester to mark `BLOCKED`; some acceptance criteria allow "either" outcome. At least 76 checks contain placeholders like `<MERCHANT_EMAIL>`, `<ADMIN_TOKEN>`.
- **Commands as surface.** 130 checks carry commands (46,386 chars), some 932 chars of SSH/systemd/sudo/TLS extraction; only 1/550 has help. 44 checks in 25 steps require `cargo`/repo; 37 checks in 24 steps require SSH/systemctl/journalctl/sudo.
- **No reset progress.** No reset control exists for a step/run; only run switching/deletion.

### 3.2 Act-level examples (verbatim quotes)

| Act/step | Cold-read failure example |
| :--- | :--- |
| act01-s01-c1 | 932-character SSH/systemd/sudo/curl script to "auto-discover" mTLS cert paths; asks to inspect `leader.endpoint.database`; undefined `mTLS`, `systemd`, `LoadCredential`. |
| act01-s02-c6 | "If the login response uses a bearer token instead of Set-Cookie, cookie mode is off: record this check BLOCKED/N/A." |
| act01-s03-c5 | Pass condition is that "known BUG-10 payment-attempt click behavior is observed and documented." |
| act02-s04-c3/c4 | "If a failed job exists…" / "if a failed notification exists…" — clean stack has no deterministic action. |
| act03-s01 | Opens with `EMULATED_FAKE_RAILS`, `OFFICIAL_PROVIDER`, Ed25519 attestation, provider-policy triggers; destructive Reset buried in 8-check list. |
| act04-s02-c6 | "15 scenarios pass deterministically for every configuration; the suite does not call Fake Rails or verify provider credentials" — mocked green pass used as gate evidence. |
| act05-s03-c8 | Points to "System → Workers" and `/api/v1/admin/system/workers` (actual `/workers/v1`, menu Jobs & Outbox). |
| act06-s04-c1 | Lists "8 tab names" for Merchant 360 that differ from the actual tabs. |
| act07-s03-c3/c4 | Requires copy-pasted `TOKEN='<ADMIN_TOKEN>'`, `VERSION_ID='<V1_DRAFT_VERSION_UUID>'` API blocks and says mark BLOCKED if no token. |
| act07-s06 | "ready from Scenes 18.3–18.5" (wrong act); BLOCKED allowed for prerequisite roles. |
| act07-s09-c5 | "Mark BLOCKED if no delivery is configured for your plan." |
| act09-s02 | Repeated dead link `/chaos` instead of `/scenarios`; expired window waits. |
| act10-s04 | Dead `/cases`; `cargo test --workspace statement_schedule`. |
| act12-s02 | Introduces new "Security Admin Karim"; all six checks are CLI/parity gates. |
| act13-s03-c3 | "Temporarily introduce a syntax typo … revert the typo" with no sample workbook for XLSX upload. |
| act14-s01-c8 | A check exists only to verify the intentional `SERVER_PDF` 501 parity boundary. |
| act15-s03-c5 | Asks to stop a systemd service on shared staging and wait for 60 s ticks. |
| act16-s04 | Requires `pgctl` and DB URLs on CLI; no browser equivalent. |
| act17-s01-c1 | "count the 14 listed books" vs expected "All 15 books"; similar contradictions for playbooks/safeguards. |
| act18-s01..03 | All 20 checks are parity/CLI/deviation sign-off; final button name in prose does not exist. |

### 3.3 Data Lab UI defects (visible to newcomer)

- Requires pasting a raw Admin/Merchant JWT for Sandbox API actions (`bearerToken` text input), a raw Fake Rails control token for FAKE_RAILS actions, and a raw PostgreSQL connection URL for PG resets.
- Default `merchantId` is `demo-merchant` (invalid UUID); default rail code is `MDF` (not in the 20 provider families); preset options include 5 names Fake Rails does not implement; `months` parameter is ignored.
- Preview endpoint strings are stale (`/portal-api/...`, `/api/v1/sandbox/...`) and differ from execution endpoints (`/control/...`, `/api/v1/admin/sandbox/...`).
- Dry-run always returns `ok:true` and even logs a row to SQLite despite saying "No side effects were performed"; live execution failures can return HTTP 200 with `ok:false` or HTTP 500 with no log.
- No full output drawer for execution history (only 140-char tooltip).
- UAT direct `:5299` API has no authentication; destructive action phrases are constants returned by `/api/catalog`; `allowLivePlane=true` and arbitrary `databaseUrl` are accepted from the request.

---

## 4. Data Lab audit: all 27 actions, root cause and fix

Definitions verified from code and live test server. "Out-of-box" means run through the deployed UAT Studio on this test server without manually pasting secrets. **0/27 succeed out-of-box.**

### 4.1 Root causes (systemic)

1. **Deployed release has no repo/toolchain.** `pgctl/src/service_uat.rs:58-88` packages only `uat-studio/{package.json,server,catalog,dist}` + `scripts/local-mail-sink.py`; `REPO_ROOT` resolves to `/opt/pg-uat/current` (`server/db.ts:7-8`); live directory has no `backend-rs`, `companion-app`, or `prepare-databases.sh`; `pg-uat-studio.service` runs as `pguat`, `ProtectHome=true`, no `/home/salem/.cargo/bin` in PATH, no DB/KMS/Redis env. Result: 13 CLI/verification actions fail or 500 (`cargo` not found / cwd absent); live `POST .../actions/cli-verify-route-inventory` returned HTTP 500 `{"error":"Executable not found in $PATH: \"cargo\""}`; `cli-seed-sandbox-providers` returned 400 `ACTION_NOT_ALLOWLISTED`.
2. **No server-side credentials/session.** Unit env has only `UAT_HOST`, `PORT`, `UAT_PORT`, `UAT_DB_PATH`, `NODE_ENV`. No `FAKE_RAILS_CONTROL_TOKEN`, no `UAT_SANDBOX_DATABASE_URL`, no KMS/DB secrets.
3. **Request builders drifted from the real Rust/admin API.** Defaults/paths/bodies are wrong (table below).
4. **SQL reset plans have wrong schema/enums/guards.** Invalid enum literals (`APPROVED`, `PENDING`) proven by read-only psql on both DBs; wrong tables for academy progress; FK-restricted link deletion; fail-open when `system_execution_plane` query fails; malformed UUID silently widens to global deletes; client-supplied DB URL and `allowLivePlane=true` bypass; missing `statement_timeout`.
5. **Dry-run and success semantics lie.** Dry-run always `ok:true`; full sandbox reset without script returns `ok:true` with guidance; HTTP errors wrapped in status 200; action logs skip confirmation failures and uncaught exceptions.
6. **Stale run URLs / no Data Lab link to run settings.** Default runs use `localhost:5101–5104`; Data Lab ignores run URLs for DB/CLI and requires user input.
7. **Tests only verify dry-run.** 11 UAT tests pass; only `server.test.ts:189-231` touches Data Lab (dry-run + missing confirmation); no live action, no allowlist coverage, no builder contract, no SQL against schema.

### 4.2 Action-by-action matrix (ID, symptom, root cause file:line, fix in redesign)

| ID | Out-of-box status | Symptom / root cause | Required fix |
| :--- | :--- | :--- | :--- |
| `cli-dev-users` | FAILS | `cargo` absent; cwd `/opt/pg-uat/current/backend-rs` absent → HTTP 500; no DB/KMS env. `dataControl.ts:135-140,379,395` | Replace with server-side lab action/endpoint in `core-rs` (or dedicated released binary) that runs idempotent dev-user seed with server-held DB/KMS; no cargo/repo; structured result/log. |
| `cli-db-seed` | FAILS | Same. `dataControl.ts:120-126` | Server lab action invoking `seed base` core function on the configured test DB; async if >timeout; no arbitrary DB URL. |
| `cli-seed-sandbox-providers` | FAILS | No allowlist recipe at all → 400 `ACTION_NOT_ALLOWLISTED`. `coverage.ts:1010-1020`; `dataControl.ts:119-323` | Server lab action invoking Sandbox-only provider seed with `EXECUTION_PLANE=SANDBOX` check; test proves 20 providers/credentials. |
| `cli-seed-case-showcase` | FAILS | Recipe `cases backfill`; no showcase seeder exists (`cli/cases.rs:13-22` only Backfill); spawned CLI fails as above. | Implement explicit `cases showcase` or lab fixture action creating deterministic representative operator cases; idempotent; test counts/types. |
| `cli-seed-synthetic-compact` | FAILS | Spawn fails; 120 s timeout shorter than real seed (~230 s+); `months` param ignored; `databaseUrl` env override arbitrary. `dataControl.ts:14,149-161,354-371` | Async server-side lab job with progress polling and long timeout; map parameters to real args/env; allow only test/Sandbox target; restrict profiles. |
| `cli-verify-transcripts` | FAILS | `cargo test` in missing repo. `dataControl.ts:220-226` | Replace with server-side release self-check endpoint verifying embedded transcript snapshots/hashes; if build-only, expose read-only release check result (no repo/toolchain). |
| `cli-verify-route-inventory` | FAILS | `cargo run` in missing repo; no recipe path. Live HTTP 500 cargo missing. | Server self-check calling core `routes check` compiled function against `routes-policy.json`; return route count/hash. |
| `cli-verify-golden` | FAILS | `sha256sum` in missing repo; manifest not shipped. | Ship frozen manifest + assets in release (or embed hashes) and verify server-side through lab action/read-only check; report mismatches. |
| `cli-verify-codegen` | FAILS | `cargo run schema codegen --check` + no DB URL. | Server self-check calling schema codegen check function against live DB read-only; no cargo. |
| `cli-verify-companion` | FAILS | `bun run content:check` in missing companion-app. | Server lab action verifying shipped companion snapshot hash/zero exam leak via packaged artifact; or read-only release metadata check. |
| `cli-live-shadow-smoke` | FAILS | Missing `backend-rs/tools/live/run.ts`; needs DB/Redis. | Replace with black-box test-server smoke: real HTTP/mTLS health, auth, payer flow, ledger check against this stack. |
| `cli-evolution-e2e` | FAILS | `cargo test evolution_e2e` missing repo; without `REQUIRE_DB_TESTS=1` tests skip; arbitrary DB URL param. | Server lab action running Evolution v2 checks against test server APIs/DB with `REQUIRE_DB_TESTS=1`-equivalent fail-on-skip; or dedicated black-box e2e. |
| `cli-pgctl-sandbox-sync` | FAILS | `cargo run pgctl` missing; execute needs LIVE/SANDBOX URLs not in env/params; plan requires confirm phrase unnecessarily. | Use existing core API `/internal/admin/sandbox/sync` through server lab proxy; plan mode read-only without confirm; execute confirmed + Sandbox-only. |
| `sbx-seed-demo` | FAILS | Requires pasted JWT; default `demo-merchant` invalid UUID (`admin-edge/src/sandbox.rs:90-96,144-152`); preview path wrong. | Server session/lab action with valid fixture merchant UUID; no pasted token; fix path/body and test. |
| `sbx-seed-history` | FAILS | Requires JWT; invalid merchant; body `{days:14}` rejected (core expects `count` 1..100, checklist; `sandbox/writes.rs:1520-1539`) and requires existing link. | Fixture-aware lab action creating link then history; send `count`; real UUID; test. |
| `sbx-reset-merchant` | FAILS | Admin edge has no `/merchants/:id/reset` mapping (falls to admin path 404, `sandbox.rs:47-55,105-111`); core expects `POST /internal/sandbox/merchant/reset` body `confirm:"RESET"` (`writes.rs:2586-2621`); Data Lab sends `{}` on wrong URL. | Use admin contract `POST /api/v1/admin/sandbox/reset {merchantId, confirm:"RESET", checklist}`; server-side auth; align phrase. |
| `sbx-reset-global` | FAILS | Sends `{confirm:true}` boolean; core requires string `"RESET SANDBOX"` (`writes.rs:7611-7620`); UI phrase differs; needs JWT. | Send `{confirm:"RESET SANDBOX"}` via lab action; align phrase/confirmation; test destructive guard. |
| `fr-reset-accounts` | FAILS | Direct `/control/...` needs `x-fake-rails-control-token`; UAT env lacks it → live 401 `FAKE_RAILS_CONTROL_UNAUTHORIZED`. | Server lab proxy/Fake Rails token via systemd LoadCredential; select plane explicitly; no user token field. |
| `fr-chaos-preset` | FAILS | Same 401; options `timeout/decline/slow-webhook/unknown-drift/duplicate-callback` don't exist in Rust (`chaos.rs:1232-1305`: healthy, clean, flaky, timeout_on_confirm, outage); default rail `MDF` invalid; healthy resets all; preview stale. | Fix presets/rails from provider contracts; separate reset vs target scope; server token; test each preset. |
| `fr-generate-statement` | FAILS | No `fakeRailsToken` param and no env token → always 401; route ignores `railCode` (uses gatewayCode/merchant/dates/currency per `portal.rs:4422-4595`); catalog claims download formats but response is JSON inline. | Server lab action invoking control API/DB; align params/response/download; test statement generation. |
| `fr-settle-clearing` | FAILS | No token param → 401; default `MDF` matches 0 rows silently; preview stale. | Server action with valid/empty rail default; reject unknown rail; test non-zero settlement. |
| `pg-reset-onboarding` | FAILS | Missing DB URL; SQL uses invalid enum `APPROVED` and `PENDING` (`dataControl.ts:884-927`; verified psql errors); malformed merchantId silently global; UI description says DRAFT/REJECTED. | Server lab action using actual enums (`ACCEPTED`, `PENDING_CHECKER` or explicit DRAFT/REJECTED), require UUID, fail closed, audit; test transaction rollback/commit. |
| `pg-reset-links-pos` | FAILS | Missing URL; deletes `payment_links` with FK RESTRICT to `attempt_groups`/`payment_attempts` (`dataControl.ts:930-969`); description promises attempt_groups cleanup missing; malformed UUID global. | Delete/filter FK-safe with explicit no-attempt guards or dependency order; server URL; require UUID; test populated DB. |
| `pg-reset-webhooks-notifs` | FAILS | Missing URL; deletes all notifications and all inbound_events including unprocessed/claimed; merchant scope omits inbound; malformed UUID global. | Server action; scope by merchant and processed state; preserve unprocessed inbound; tests. |
| `pg-reset-jobs-inquiries` | FAILS | Missing URL; deletes all background_jobs (including RUNNING/PENDING) plus hidden route_health_probes/gateway_health_samples not in description. | Server action; restrict statuses or stop workers; match docs; test. |
| `pg-reset-academy-progress` | FAILS | Missing URL; only deletes `academy_certificates`; `academy_user_progress`/`academy_exam_attempts` tables do not exist; progress is `users.academy_progress_json` (`dataControl.ts:1040-1059`). | Server action clearing `academy_progress_json` + related state/certificates for selected user/run; test via Academy routes. |
| `pg-reset-full-sandbox-db` | FAILS | Default `runScript=true` tries missing `scripts/prepare-databases.sh`; with `false` returns `ok:true` without doing anything (`dataControl.ts:1088-1126`); script doesn't drop/recreate and has stale defaults. | Server lab action performing guarded Sandbox reset (recreate/re-migrate/reseed) with Sandbox-only fence, explicit confirm, job progress; never fake success. |

### 4.3 Redesign requirement for Data Lab

Data Lab becomes **Test Bench** inside Atlas (no 27-card wall). It is backed by a small set of test-server-only server actions in `core-rs`/UAT bridge, not by repo subprocesses or pasted secrets. Each action has: exact title, what it changes, scope badge (`Sandbox`, `Test fixtures`, `Read-only proof`), duration/timeout, one primary Run button, preflight/dry-run preview showing resolved command/request with secrets redacted, progress, result evidence, and a link to the station that uses it. All 27 legacy action IDs remain addressable or have a documented mapping (none dropped, none shrunken). See `plan.md` §5 and WP-03/WP-04.

---

## 5. Parity inventory (R8)

"Parity" here means **TS→Rust migration parity**. Domain parity (ledger shard parity, backup balance parity, object-storage backup parity) is a real product concept and must be kept.

### 5.1 UAT parity UI/data/code to remove

- Types/fields: `RustParityStatus` (`catalog/types.ts:16-20`), `CheckKind="PARITY"` (`:40`), `UatStep.rustParity` (`:112-116`), `TranscriptCoverageItem.rustParity` (`:176`), `RustDeviationItem` (`:196-202`), `totalRustDeviations` (`:231`).
- Data: `rustParity` block on all 80 steps across `catalog/act-*.ts` (80 occurrences) and all 26 transcripts; `RUST_DEVIATIONS` 10 entries (`coverage.ts:731-815`); parity checks/notes; parity-derived verification strings.
- Paradigm: all 63 `PARITY` checks across 47 steps; Platform Note on 80/80; badges/pills.
- UI: `CoverageView.ts` parity tab/table (`:8,17,87,112,241,399-435`); `DashboardView.ts` 501/deviation tags (`:72-96,274`); `StoryView.ts` parity badges/notes (`:15,50,59,77,146,167-198,343,367-373`); `ExportView.ts` parity comparator labels/categories (`:10,31-33,77,154-155,184`); `i18n.ts` parity labels/badges (`:1,89,92,181,183,207-262`); `api.ts` parity types/categories (`:10,30,89,214-225,660-664,960-964`).
- Server: `server/parityRunner.ts` (whole TS parity/orchestration logic — remove `ParityClassification`, `compareRunsParity` or replace with generic run comparison; remove `RUST_501_EXPECTED`, `KNOWN_DEVIATION`), `server/index.ts` `/api/compare` parity wording and exports lines; UAT tests `catalog.test.ts:153-229,223-228,301-334`, `server.test.ts:87,157`.
- README/package metadata references; any parity text in `uat-studio/catalog/*`.
- Note: `Compare & Export` can survive as **Compare runs** if it compares generic pass/fail/blocked/defect outcomes between test-server tracks (no Rust/TS, no 501/deviation taxonomy). If kept, all labels and server classifications must be rewritten; otherwise remove the comparator and keep only exports.

### 5.2 Repo parity artifacts (outside UAT)

| Path/type | What it is | Action under R8 |
| :--- | :--- | :--- |
| `backend-rs/PARITY.md` | Stale port tracker (611 routes vs 672 now; `tools/parity` absent) | Delete; update `backend-rs/README.md` references. |
| `backend-rs/tests/parity/` (`README.md`, `run-ci.sh`) | Broken TS-vs-Rust replay CI script referencing missing `tools/parity/*` | Delete; remove references. |
| `backend-rs/tests/parity-fixtures/reads`, `core-reads`, `writes`, `db-smoke`, `planner` | Stale TS replay fixtures (db-smoke schema 46/51 vs current 54/83) | Delete, except planner fixture replaced by Rust-owned expected plan test before deletion. |
| `backend-rs/tools/live/**` parity ledger hooks | Live-shadow smoke itself is useful Rust smoke; references deleted `tools/parity/status.json`/scripts and `covers` ledger output | Keep live-shadow smoke, remove parity-ledger hooks/wording (`collection.ts:14`, `run.ts:4,8,909-910`, `README.md:79`, `lib/http-client.ts:61`). |
| `backend-rs/crates/pg-upstream/src/shadow.rs` + exports + 16 tests | Dead TS/Rust shadow route comparison code, no production callers | Remove if TS coexistence retired; replace with Rust-only canary test if feature kept. |
| `backend-rs/bins/pgctl/src/cutover.rs`, `cutover/*`, `commands_cutover.rs`, tests | Historical TS→Rust cutover, retired (`apply/rollback` refuse unless env), still parses parity ledger `ParitySummary`/`--parity-ledger` | Remove parity ledger parsing/flags/types/tests; keep read-only historical cutover state only if needed or retire module cleanly; update blueprints/docs. |
| `backend-rs/bins/core-rs/tests/inventory_parity.rs` + consumers (`core-rs` routes tests, `merchant-edge/tests/inventory.rs`, `admin-edge/src/routes.rs`, `scripts/project-design/build.ts` edge route matrix) + `tests/golden-vectors/route-inventory/{routes,edge-routes,env-schemas,error-codes}.json` | Asserts mounted Rust routes exist in TS route inventory; feeds project-design matrix and tests | Replace with Rust-owned route inventory/policy assertions; update `scripts/project-design/build.ts` generator source; regenerate design docs; update `MANIFEST.sha256`. |
| `backend-rs/crates/pg-deploy-plan/tests/planner_parity.rs` + `tests/parity-fixtures/planner/*` | Whole-plan import projection against TS-generated plan | Rewrite as Rust-owned expected-plan snapshot/assertions; keep all expectations; delete parity fixture. |
| `backend-rs/crates/pg-guard/tests/resolver_parity.rs` | Fallback resolver equivalence to checkout visible-rails resolver; skips silently if DB unreachable | Rewrite as Rust resolver behavior test; make DB requirement explicit/fail-closed under gates; retain all cases. |
| `backend-rs/crates/pg-report-engine/tests/spec_hash_parity.rs` | TS spec-hash golden; overlaps inline `spec_hash.rs` tests | Keep canonicalization/hash cases as Rust golden tests; rename/remove TS framing. |
| `backend-rs/crates/pg-spec-importer/tests/{schema_parity,transcript_parity,importer,materializer,golden_spec_schema}.rs` + fixtures | TS Zod/markdown/JSON snapshots; only broad negative schema/materializer coverage | Re-cover all assertions as Rust-owned behavior/golden tests (new names, Rust fixtures); preserve layer 2/3/4/defaults/materializer coverage. |
| `backend-rs/bins/core-rs/tests/report_transcripts.rs` + `tests/golden-vectors/report-transcripts/**` + inline transcripts | TS-generated transcript golden snapshots | Keep frozen content as Rust golden snapshots; rewrite test names/source provenance; update manifest if bytes change (prefer keep bytes). |
| `backend-rs/tests/golden-vectors/spec-importer-schema.json` | TS-generated spec importer golden | Replace/keep as Rust-owned golden after spec-importer rewrite; update manifest. |
| `companion-app/tests/{crypto-parity,transform-parity}.test.ts` | Only coverage of companion crypto/transform simulators | Rewrite as behavior tests (new names) using Rust-owned golden vectors; preserve 19+14 tests' assertions/coverage. |
| `backend-rs/IMPLEMENTATION_TRACKER.md`, `DEVIATIONS.md`, `ITERATIVE_*`, bin README/blueprint, `project-design/parts/**` parity claims, `design/14-rust-port/**` historical specs | Docs/history with parity references | Update active docs/README/blueprints/parts; keep `TRACKER.md` as append-only history; mark design/14 historical if retained; regenerate project-design via generator. |
| `backend-rs/tests/golden-vectors/MANIFEST.sha256` | Includes parity-era golden files | Update after fixture removals/replacements; keep `sha256sum -c` gate green. |

**Behavior currently covered only by parity tests must be re-covered against Rust**, enumerated above (route inventory, planner projection, fallback resolver, spec hash, spec importer schema/transcripts/materializer, report transcripts, companion crypto/transforms). No parity UI/script/doc/parity-only test may remain.

---

## 6. UAT inventory (current) — summary

- 18 acts, 80 steps, 550 checks, 1,613 estimated minutes (~26h53m); 43 steps ≥20 min.
- Check kinds: UI_BUTTON 118, INVARIANT 101, ROUTE 79, DIALOG 73, **PARITY 63**, API 61, WORKER 42, TRANSCRIPT 8, LINK 5.
- Workers 33 (2 N/A, 2 live Rust workers missing), transcripts/schemas 26, safeguards 27 (2 not referenced; 1 `wiredInUi:false`), known bugs 9 (3 resolved/stale), Rust deviation entries 10 (steps reference 34 DEV IDs; DEVIATIONS.md 114), portal routes 145 (admin 79, merchant 42, checkout 4, fake-rails 14, companion 6), Evolution features 9, Data Lab actions 27.
- Server endpoints: `/api/health`, `/api/catalog`, `/api/compare`, `/api/runs` (+ import, CRUD, progress, steps, checks bulk/single, defects, probe, actions, exports markdown/json/defects.csv), static SPA.
- Pass/fail: all manual; sign-off can emit GO when all steps are SKIPPED (completedSteps includes SKIPPED/RUST_501_EXPECTED; `parityRunner.ts:193-230,592-601`); snapshot import accepts arbitrary step/check IDs without catalog validation.
- Live SQLite currently: 2 runs (`run-local-default`, `run-staging-default`), 8 step results (all PASSED, blank notes/evidence), 16 checks, 0 defects, action logs with failures. UAT `data/uat-studio.sqlite` (gitignored) is stale TS-era (`stack_profile DEFAULT 'TS'`, runs `run-ts-default`, `run-rust-default`).
- Tests: 11 pass / 7,168 expect calls; 7 static catalog tests + 4 server tests (persistence/manual pass, compare, exports, dry-run only); no live action execution test.

---

## 7. Key claims re-check log

| Claim | How checked | Result |
| :--- | :--- | :--- |
| Current UAT counts/status | `curl /api/health`, `/api/catalog`, python parse | Verified: 18/80/550, 27 actions, 9 evolution, 63 PARITY, 1 help, 130 commands, 54 EXACT/22 KNOWN_DEVIATION/4 CLI_GATE |
| Default run points to dead URLs, probe 11/15 | `POST /api/runs/run-local-default/probe`; `ss -ltn` | Verified |
| Manual passing without proof | `/api/runs/run-local-default/progress`; source `StoryView.ts`, `server/index.ts` | Verified: 8 PASSED with empty notes/evidence; no history routing |
| Data Lab live failures | curl dry-run/live on safe actions; `/api/.../actions` logs; `systemctl show`; `ls /opt/pg-uat/current` | Verified: `cli-seed-sandbox-providers` 400 no allowlist; `cli-verify-route-inventory` 500 cargo missing; `fr-chaos-preset` 401; `sbx-seed-demo` skipped missing bearer; PG resets missing URL; CLI failures match missing repo/env |
| SQL invalid enums | psql read-only on Sandbox DB | Verified: `KybDocumentStatus "APPROVED"` and `JoinRequestStatus "PENDING"` errors |
| Fake Rails preset/rail drift | source `fake-rails-rs/src/chaos.rs:1232-1305`, `provider-contracts/*` | Verified: PRESETS 5 names; `MDF` not in 20 providers |
| Fake Rails `/ready` not proxied | curl `:8447/ready` vs `:4104/ready` | Verified: SPA HTML vs ready JSON |
| Backup delta failure and pre-seed backup | mTLS `/v1/overview`; psql `SHOW summarize_wal` | Verified: failed delta `summarize_wal=off`; latest PASSED 2026-12-20T12:47Z |
| Parity files/inventory | `find`, grep, `ls backend-rs/tools`, route count; read `PARITY.md`, scripts, tests | Verified: `tools/parity` absent, `PARITY.md` stale, parity fixture/tests/scripts exist, UAT parity artifacts listed |
| System route/worker counts | `routes-policy.json` parse; `worker_runtime.rs` read | Verified: 672 routes; 29+1 worker names vs UAT 33 with missing live workers; DB counts via psql |
| Test accounts | psql users query; live admin/merchant login probes | Verified: dev accounts/super-admin exist; old `@pg.dev` listed in old runbook absent; merchant works |

---

## 8. What is unresolved / not verified (for the user at Gate A)

1. **Test server identity.** All present deploy evidence points to the local single-host deployment (`deploy/deploy.local.env`); the old 102.203.203.96 runbook is stale. If another test server is intended, provide its non-secret coordinates in `deploy/`.
2. **Environment remediation before UAT.** The backup gap (`summarize_wal=off`; no post-seed backup), Fake Rails `/ready` nginx route, core leader stale health, and sandbox fixture absence affect UAT "health" and backup stations. They should be fixed as test-server maintenance; this is recorded as a question/risk, not silently hidden.
3. **External provider certification** remains blocked by absence of official-provider credentials/hosts (documented `BLOCKED_EXTERNAL` in project tracker). The redesign covers emulated providers completely and marks external official certification as a clearly labelled blocked-external row, never a blank or mocked pass.
4. **No live browser click-through of every current UAT step** was done by the planner; the newcomer pass walked the live UI and catalog and one step per act/representative screenshots, not all 80 interactively. Claims about current step text are from the catalog/source and rendered DOM where cited.
5. **Current full Rust/Playwright test suites were not rerun** in this audit (read-only); last gate evidence is in `project-design/TRACKER.md` dated 2026-12-20. New gates will be authored in `gates/` and run against today's code per planner steps.
