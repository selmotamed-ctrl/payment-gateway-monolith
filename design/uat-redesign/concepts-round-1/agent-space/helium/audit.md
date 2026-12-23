# UAT Redesign Audit — Helium

**Date:** 2026-12-22
**Mode:** Read-only parallel audit (5 subagents + direct parent verification)
**Target environment:** Single-host local test server (`payment-gateway-local-test`, release `v0.1.0-e16019f1` vs repo HEAD `135f1570`)
**Secrets policy:** Zero secrets, passwords, tokens, keys, passphrases, or credential emails printed or stored.

---

## 1. Executive Summary

Five parallel read-only audits (System Mapper, Newcomer browser walk on `http://127.0.0.1:5299`, Data Lab investigator, UAT & parity inventory, and Test Environment) confirmed every failure mode reported in `planner-prompt.md`:

1. **The current UAT Studio is a dense card-wall reading like an insider story.** It ships **12 card/panel classes, 5 banner/callout classes, 13 pill/chip classes, and 10 grid classes** in a single 1,964-line stylesheet. Every Story step stacks 8+ boxes above the actual checklist, so you cannot see what to *do* on a 1440×900 screen without scrolling.
2. **Mid-story jumps, broken deep links, and missing explanations break day-one comprehension.** Act 3 references Al-Noor Tech (not introduced until Act 5) and assumes Act 1 sign-in. There is **no URL routing** — reloading drops you to Dashboard, and `/story/act07-s01` hangs on `"Initializing UAT Studio…"` because relative asset paths (`/story/app.js`) 404. Only **1 of 550** sub-checks has inline `help`.
3. **All 27/27 Data Lab actions are broken on the deployed test server** across **7 systemic root causes** (stripped `/opt/pg-uat/current` bundle, `cargo run` recipes under `ProtectHome=yes`, missing env/tokens in `pg-uat-studio.service`, unmapped `cli-seed-sandbox-providers`, Sandbox API path/body/UUID mismatches, Fake Rails token/preset/rail mismatches, and invalid PostgreSQL enum literals / FK constraints).
4. **Both seeded UAT runs point at dead dev-preview ports (`localhost:5101–5104`)** instead of deployed Nginx ports (`8080`, `8082`/`8085`, `8083`/`8086`, `8447`).
5. **Migration "parity" is obsolete — and broken — yet 6 Rust `*_parity.rs` tests and 63 UAT `PARITY` checks actually protect real Rust behavior.** Removing them blindly would violate R8 ("Behaviour covered only by a parity test is re-covered against Rust"). We must remove TS-era parity UI/wording/broken scripts while renaming/reclassifying the live Rust tests and checks.
6. **Live contradictions & rendering bugs undermine trust:** 8 dangling `DEV-*` IDs cited in Acts 1–2 that don't exist in Coverage, literal `{{checkoutFront}}` on Dashboard Act 8 card, literal Markdown backticks in titles/tables, Unicode emoji tofu boxes (`▯`) in Chromium, `LYD` 3-vs-4 decimal confusion, horizontal table overflow cutting off `Evolution v2 Features`, and `run-local-default` showing `Passed` with `0/7` sub-checks ticked.

---

## 2. System Map Summary (Rust Source of Truth)

Verified from `backend-rs/` (full subagent output summarised with direct key checks):

| Area | Count / Detail | Primary Source |
| :--- | :--- | :--- |
| Rust workspace | **31 crates**, **10 binaries** (`core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `backup-daemon-rs`, `wal-fetch`, `object-storage-daemon-rs`, `pgctl`, `pg-bench`) | `backend-rs/Cargo.toml:4-44` |
| Migrations | **84 entries** in `backend-rs/db/migrations/` (plus `db/audit/`, `db/log/`, `db/schema-snapshot.sql`) | `backend-rs/db/` |
| `core-rs` HTTP routes | **672 mounted routes** (352 GET, 248 POST, 30 PATCH, 28 PUT, 14 DELETE) | `backend-rs/bins/core-rs/routes-policy.json`, `routes/mod.rs:95-177` |
| Edge/daemon services | `admin-edge` (2,716 lines), `merchant-edge` (126 `/api/*` literals), `checkout-edge` (`match_route`), `fake-rails-rs` (`/health`, `/hosted/*`, `/sdk/*`, `/control/v1/*`), `backup-daemon-rs` (`/health`, `/v1/*`), `object-storage-daemon-rs` (`/v1/*`, `/v1/planes/<plane>/*`) | `backend-rs/bins/*/src/` |
| Frontend router routes | `admin-front` 119 · `merchant-front` 58 · `checkout-front` 5 · `fake-rails-front` 18 · `companion-app` 22 | `*/src/router/index.ts`, `companion-app/src/router.ts` |
| Roles | **10 roles** (`GATEWAY_ADMIN`, `SECURITY_ADMIN`, `FINANCE`, `OPERATOR`, `COMPLIANCE`, `MLRO`, `SUPPORT`, `MERCHANT_ADMIN`, `MERCHANT_STAFF`, `MERCHANT_CASHIER`) | `crates/pg-domain-gov/src/subject.rs:22-33` |
| Authorities | **58 admin keys** (10 groups + `*`), **17 merchant keys**, v1 (3) & v2 (7) API token scopes | `crates/pg-domain-auth/src/{admin_authorities,authorities}.rs` |
| Maker ≠ Checker | `ensure_maker_checker`, `ensure_checker_role`, automation ban, M-of-N Evolution v2 (`evaluate_multi_approvals`), **33 approval subject types** | `crates/pg-domain-gov/src/{approval,subject,subject_v2}.rs` |
| Payment state machine | **14 `PaymentStatus` values** (6 in-flight incl. `UNKNOWN`, 8 terminal), governance-only AML release/void edges | `crates/pg-domain-flow/src/{status,transition}.rs:21-135` |
| Governance states | `AmlCaseStatus` (7), `AdjustmentType` (6), `AdjustmentState` (6), `DisputeStatus` (7), `CashoutState` (5) | `crates/pg-domain-gov/src/states.rs` |
| Background workers | **29 unique workers** in `WORKER_DISABLE_ALIASES` (17 base + 7 compliance + 5 lifecycle; `RetentionWorker` OFF by default) + core timers + 3 separate daemons | `bins/core-rs/src/worker_runtime.rs:116-132, 223-224, 281-360` |
| Provider families | **20 emulated families** in `provider-contracts/` (`cbl_lypay`, `dpay`, `edfali`, `evo_pay`, `gpay_libya`, `hawelli`, `libyana`, `masrefy`, `moamalat`, `mobicash`, `mpgs`, `mypay`, `neompay`, `numo_pay`, `onepay`, `plutu`, `sadad`, `sahara`, `tlync`, `yussor`) | `provider-contracts/` |
| Money precision | PostgreSQL stores **`numeric(18,4)`** with exact `Decimal` math (`HALF_UP` default); LYD is displayed as **3 decimal places** (`1.000 LYD = 1,000 dirhams`) in daily life | `backend-rs/db/schema-snapshot.sql:2805`, `crates/pg-domain-ledger/src/rounding.rs:33-78` |
| Known `501` boundary | **`SERVER_PDF` → HTTP `501 SERVER_PDF_NOT_CONFIGURED`** (client-side `CLIENT_PAGED_VECTOR` is the supported renderer) | `routes/admin_report_engine/writes.rs:2724-2727`, `routes/merchant/report_writes.rs:4917-4920` |

**Unverified in System Mapper pass (to confirm during Step 3):**
- Exact unique mounted route count inside `admin-edge/src/routes.rs` (AST count not run; 64 method-literal entries + `POST_INVENTORY_ADDITIONS`).
- Exhaustive list of `ClientAction` variants beyond `SHOW_OTP_FORM` and `HTTP_REDIRECT` in `pg-domain-flow/src/phase.rs`.
- Where external AI LLM prompt/generation lives (no LLM API keys in `pg-spec-importer/src/`).
- Live row counts inside PostgreSQL `5432` databases and Fake Rails blueprints (password/`401` gated).
- Minor code doc-comment drifts noted: `worker_runtime.rs:41` says "28 workers" (actually 29); `admin_authorities.rs:9` says "51+3" (line 76 says 58); stale "still 501" doc comments in `routes/{merchant,sandbox,main}.rs`.

---

## 3. Newcomer Browser Audit (`http://127.0.0.1:5299`, No Code Access)

Screenshots saved under `/home/salem/.gemini/antigravity-cli/brain/0c05c8f5-78e8-4ba4-950a-d6a8366fc66e/scratch/newcomer/`.

### High-Impact Findings

| # | Severity | Area | Finding (exact screen evidence) |
| :--- | :--- | :--- | :--- |
| N1 | Critical | Navigation | **No URL routing / broken deep links.** Every tab/step stays on `/`. Reloading drops back to Dashboard. `/story/act07-s01` hangs on `"Initializing UAT Studio…"` (`/story/app.js` 404, `/story/app.css` MIME error). |
| N2 | Critical | UX / Layout | **Card-wall overload pushes actions below the fold.** On `step_a03_s01_vp.png`, prologue banner + scene header + nested `Platform Note` + `WHAT IS HAPPENING` + `BEFORE YOU START` fill the entire 1440×900 viewport before the first checklist item. |
| N3 | Critical | Content | **Mid-story jumps & competing CTAs.** Dashboard highlights `"Continue Story · Act 3"` alongside `"Start provider integration lab"` (Act 7). Act 3 prologue mentions `Al-Noor Tech` (not introduced until Act 5) and `Youssef`/`Nadia` with no role tag. |
| N4 | High | Terminology | **Heavy legacy migration jargon:** `ACCEPTED NOTE`, `KNOWN_DEVIATION`, `PARITY`, `PORTED`, `PARTIAL_DEVIATION`, `501 Boundary: 0`, `STACKS: BOTH`, `"implementation": "rust"`, `"historical names"`. |
| N5 | High | Trust / Accuracy | **Dangling `DEV-*` IDs & contradictions:** Acts 1–2 cite `DEV-003`, `DEV-014`, `DEV-015`, `DEV-021`, `DEV-033`, `DEV-040`, `DEV-041`, `DEV-082` — none exist in Coverage → Deviations (10). `act02-s02` and `act09-s01` say `EXACT` while citing `DEV-082`/`DEV-076`. `act18-s03` omits Scenes 16.3–16.7 and Act 17. Data Lab says `"Verify 31 Report & Chrome Transcript Artefacts"` while Coverage says `26`. |
| N6 | High | Trust / Accuracy | **Money precision mismatch:** Orientation teaches 3 decimals (`125.750 LYD`); Act 13 writes `65,000.000 LYD`; Acts 7 & 9 write `25.0000 LYD` / `+0.0500 LYD`; Act 18 writes `4-decimal HALF_UP`. |
| N7 | High | UX / Data Lab | **Token friction & raw DB table wall.** Top of Data Lab dumps 11 raw snake_case table names. Sandbox/Fake Rails cards demand manually pasted Bearer/Control tokens with no helper. Live execution history already shows `sbx-seed-demo` FAILED: `"Authentication token required"`. |
| N8 | High | Rendering Bugs | Literal `{{checkoutFront}}` on Dashboard Act 8 card; raw Markdown backticks in titles/tables (`` `UNKNOWN` ``, `` `noor_<suffix>` ``, `` `pgctl` ``, `` `evo_pay` ``); Unicode emoji tofu boxes (`▯`) across nav and cards; `Evolution v2 Features` table overflows (`2027px` in `1348px`), hiding `STORY STEPS` off-screen; `Workers & Loops` overflows (`1500px` in `1348px`). |
| N9 | Medium | Progress / UX | `run-local-default` displays `Passed: 8` with `0/8✓` (`act01-s03`), `0/7✓` (`act01-s04`), and all of Act 2 at `0/7..0/6`. `Docs & Academy Links` tab shows raw slugs (`book-4-chapter-4.1`, `GATEWAY_ADMIN`). `act18-s01` and `act18-s03` have `Common Gotchas & Tips (0)`. |
| N10 | Medium | Act 7 Friction | `act07-s03` forces copying CSRF/Bearer tokens from DevTools and pasting into a ~19KB JSON+`curl` blob because of wizard UI gaps; `Platform Note` mistakenly says `"the UI gaps above"` when they appear below. |

---

## 4. Data Lab Root-Cause Audit (All 27/27 Actions Broken)

### Direct Verification Highlights
- `backend-rs/bins/pgctl/src/service_uat.rs:58-87` — verified: `package_bundle()` packs **only** `uat-studio/{package.json,server,catalog,dist}` and `scripts/local-mail-sink.py`.
- `backend-rs/bins/pgctl/src/service_uat.rs:94-126` — verified: `pg-uat-studio.service` sets `User=pguat`, `ProtectSystem=strict`, `ProtectHome=true`, and **zero** DB URLs, `FAKE_RAILS_CONTROL_TOKEN`, `FAKE_RAILS_SEEDER_TOKEN`, or `PATH` overrides.
- `uat-studio/server/dataControl.ts:142` — verified: allowlist only has `idAliases: ["cli-seed-fake-rails", "seed-fake-rails"]`, **missing `cli-seed-sandbox-providers`**.
- `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs:1521` — verified: `seed_history_inner` calls `strict_object(&body, &["count", "amountLyd", "checklist"], true)` — rejects `"days"`.
- `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs:7612` — verified: global reset checks `confirm.as_deref() != Some("RESET SANDBOX")`, NOT boolean `true`.
- `backend-rs/bins/fake-rails-rs/src/chaos.rs:1232` — verified: `PRESETS = ["healthy", "clean", "flaky", "timeout_on_confirm", "outage"]`.
- `uat-studio/server/dataControl.ts:896,906,918,923` — verified: SQL uses invalid enum literal `'PENDING'` for `kyb_revalidation_requests` and `join_requests`.
- `uat-studio/catalog/coverage.ts:1321,1341,1382,1410` — verified: preview text hardcodes `http://127.0.0.1:4104/portal-api/...` while `dataControl.ts` calls `/control/...`.
- `uat-studio/server/db.ts:30-48` — verified: `DEFAULT_STACK_URLS` hardcodes `localhost:5101-5104` (dead on deployed test server).

### The 7 Systemic Root Causes

| ID | Systemic Cause | Affected Actions | Core Fix Direction |
| :--- | :--- | :--- | :--- |
| **SR-1** | Stripped deployment bundle (`/opt/pg-uat/current/` lacks `backend-rs/`, `companion-app/`, `scripts/prepare-databases.sh`, golden vectors) | All 13 CLI/verification actions + `pg-reset-full-sandbox-db` (14) | Separate **test-server runnable actions** (via deployed binaries/APIs + bundled data assets) from **dev-repo/CI-only gates** (explicitly surfaced as repo/CI gates with real CI/attestation status, never fake-run via missing `cargo`). |
| **SR-2** | `cargo run` dev recipes under `ProtectHome=true` systemd unit + no `pgctl`/`cargo` on `PATH` | All 13 CLI/verification actions (13) | Point deployed CLI actions at `/opt/pg/current/bin/core-rs` (or a constrained helper / `admin-edge` endpoint for `sandbox sync`) via env config (`CORE_RS_BIN`). |
| **SR-3** | Missing runtime environment in `pg-uat-studio.service` (no Sandbox DB URL, no Fake Rails control token) | 4 Fake Rails + 6 PG resets + CLI seeders (16+) | Provision **least-privilege** Sandbox-only DB credentials and `FAKE_RAILS_CONTROL_TOKEN` via `LoadCredential` / `0600` env file (NEVER Live DB URL, NEVER `KMS_MASTER_KEY`, never echoed in API/logs). |
| **SR-4** | `core-rs` / `admin-edge` Sandbox API contract mismatches (`demo-merchant` non-UUID, `days` vs `count`, `/merchants/:id/reset` vs `/reset`, `confirm: true` vs `"RESET SANDBOX"`, manual JWT paste) | `sbx-seed-demo`, `sbx-seed-history`, `sbx-reset-merchant`, `sbx-reset-global` (4) | Fix every path/body/confirm string; add Sandbox merchant picker (UUID); expose `portal` selector; support test-server session/token setup cleanly without DevTools fishing. |
| **SR-5** | `fake-rails-rs` contract & auth mismatches (missing token + missing token input on 2 cards, invalid `"MDF"` rail, 5/6 invalid presets, `"healthy"` wipes globally, `gatewayCode` vs `railCode`, unused `poolId`) | `fr-reset-accounts`, `fr-chaos-preset`, `fr-generate-statement`, `fr-settle-clearing` (4) | Use real `PRESETS` array, list all 20 valid rails (default e.g. `edfali`), scope `"healthy"` per rail, align `gatewayCode`/`railCode`, wire `FAKE_RAILS_CONTROL_TOKEN` server-side. |
| **SR-6** | PostgreSQL scoped reset SQL/schema bugs (`'PENDING'` enum error, `ON DELETE RESTRICT` on `payment_links`, incomplete `academy` reset, `buildCliExtraEnv` drops `POSTGRES_HOST`/`POSTGRES_PORT`/`months`) | `pg-reset-onboarding`, `pg-reset-links-pos`, `pg-reset-academy-progress`, `pg-reset-full-sandbox-db`, `cli-seed-synthetic-compact` (5) | Fix enum literals (`'OPEN'`, `'DRAFT'/'REJECTED'`), add `NOT EXISTS` FK guards, delete all academy progress tables or narrow copy, fix `buildCliExtraEnv`. |
| **SR-7** | Stale starter `uat_runs` URLs (`localhost:5101-5104` instead of Nginx `8080/8082/8083/8447`) | Stack Probe + every portal link + `resolveRunText` | Derive starter run URLs from deployed runtime env/Nginx topology in `pgctl` (`service_uat.rs`) and update `DEFAULT_STACK_URLS` / migration on startup. |

*(Full 27-row action-by-action breakdown lives in the Data Lab investigator report and will be turned into exact work-package specs in Step 3.)*

---

## 5. Test Environment Summary

- **Live services (all `active running`):** `pg-core-back` (`4000`, mTLS), `pg-core-sandbox` (`4005`, mTLS), `pg-admin-back` (`4101` HTTP / Nginx `8080`), `pg-merchant-back` (`4102` HTTP / Nginx `8082`+`8085`), `pg-checkout-back` (`4103` HTTP / Nginx `8083`+`8086`), `pg-fake-rails-back` (`4104` HTTP / Nginx `8447` HTTPS self-signed), `pg-backup-daemon` (`4090`, mTLS), `pg-object-storage-daemon` (`4095`, mTLS), `pg-uat-studio` (`5299` HTTP / Nginx `8448` **plain HTTP** + Basic Auth despite port name!), `pg-mail-sink` (SMTP `1025`, HTTP `1080`, in-memory, `/messages` holds 11 messages), `postgresql@18-main` (`5432`), `redis-server` (`6379`).
- **Nginx gotcha:** `/api/health` and `/api/v1/health` return `404` through Nginx (`8080/8082/8083`); edge `/health` only answers directly on `:4101–4104`.
- **Two DB/Redis pairs running:** System PG `5432` (password-gated: `payment_gateway_monolith`, `payment_gateway_sandbox`, `payment_gateway_fake_rails`, `pg_audit_db`, `pg_logs_db`) + Redis `6379` (auth); temp `salem` PG `55432` (`seed_synth_r4`) + Redis `56379` (no auth).
- **Two SQLite files:** Live `/var/lib/pg-uat/uat-studio.sqlite` (`LOCAL`/`STAGING` runs, updated today) vs stale repo `uat-studio/data/uat-studio.sqlite` (Nov 29, legacy `TS`/`RUST` runs).
- **Deploy drift:** Running release is `v0.1.0-e16019f1` (Dec 20); repo `HEAD` is `135f1570`.
- **Checkpoints:** `deploy/.pgctl-state/payment-gateway-local-test/checkpoints.json` reports `migrate`, `seed-sandbox-providers`, `seed-synthetic`, `seed-testing-live-providers`, `services`, `storage`, `nginx`, `uat`, `firewall`, `handoff`, `pki`, `release` all completed.
- **Browser/test tooling:** `bun 1.4.4`, `node v22.21.0`, `cargo 1.90.0`, `rustc 1.90.0`, `@playwright/test 1.64.1`, Chromium `1248` cached in `~/.cache/ms-playwright`. No Docker.
- **Auth var names (values redacted):** `ADMIN_CREATE_DEV_USERS`, `DEV_PASSWORD`, `DEV_EXTRA_ADMIN_EMAILS`, `FAKE_RAILS_ADMIN_USER`, `FAKE_RAILS_ADMIN_PASSWORD`, `FAKE_RAILS_CONTROL_TOKEN`, `UAT_STUDIO_BASIC_AUTH_USER`, `UAT_STUDIO_BASIC_AUTH_PASSWORD` are all `SET` in `deploy/deploy.local.env` (`0600`).

---

## 6. Parity Audit Summary (R8)

- **`[REMOVE-R8]` (migration parity to delete/strip):**
  - `backend-rs/PARITY.md`, `backend-rs/tests/parity/{README.md,run-ci.sh}` (already broken — reference deleted `backend-rs/tools/parity/`).
  - `backend-rs/bins/pgctl/src/commands_cutover.rs` & `cutover/*` parity ledger loader for deleted `tools/parity/status.json`.
  - `backend-rs/tools/live/run.ts:910` stale `"regenerate PARITY.md"`, `crates/pg-upstream/src/shadow.rs:518` stale comment, `scripts/local-deploy/deploy.env.example:50` `RUN_PRISMA_SEED`, stale `prisma/seed*` refs in `admin-front/README.md`, `checkout-front/README.md`, `routeScope.ts`, `session-vault-contracts.test.ts`.
  - `uat-studio/`: `RustParityStatus`, `CheckKind` `"PARITY"`, `UatStep.rustParity`, `EXPECTED_RUST_501`, `KNOWN_DEVIATION_DIFF`, `rustParityBadge`, `tabRustParity`, `cli-seed-fake-rails` / Prisma `matchSubstrings` in `dataControl.ts`.
  - Canonical docs: `project-design/parts/00-platform/{00-overview,06-rust-ntex-port}.md`, `01-core-back/{00-foundations,11-tests-and-benchmarks}.md`, `08-testing/{01-suite-catalog,06-story-uat-studio}.md`, `docs/developer/rust-release.md:27`.
- **`[RENAME-GENERIC]` (keep real functionality, rename away from `parity`):**
  - `uat-studio/server/parityRunner.ts` → split/rename to generic metrics, Run A vs Run B diff, Markdown/CSV/JSON exporters (no `EXPECTED_RUST_501`).
  - **63 UAT checks** with `kind: "PARITY"` → reclassify to `API`, `INVARIANT`, or `CLI_GATE` (preserve all real Rust coverage!).
  - **6 Rust `*_parity.rs` test files** that protect **real Rust behavior**:
    1. `backend-rs/bins/core-rs/tests/inventory_parity.rs` (route policy contract)
    2. `backend-rs/crates/pg-deploy-plan/tests/planner_parity.rs` (env→plan snapshot)
    3. `backend-rs/crates/pg-report-engine/tests/spec_hash_parity.rs` (canonical SHA-256 vectors)
    4. `backend-rs/crates/pg-spec-importer/tests/schema_parity.rs` (50+ schema mutation regressions)
    5. `backend-rs/crates/pg-spec-importer/tests/transcript_parity.rs` (7-rail golden transcripts)
    6. `backend-rs/crates/pg-guard/tests/resolver_parity.rs` (DB-backed dual-resolver check — already Rust-vs-Rust!)
- **`[KEEP-DOMAIN]` (NOT migration parity — DO NOT remove):**
  - Ledger shard balance parity (`LEDGER_SHARD_PARITY_MISMATCH`), backup/object-storage parity (`OBJECT_STORAGE_BACKUP_PARITY_ERROR`), offline companion JS↔Rust vector tests (`crypto-parity.test.ts`, `transform-parity.test.ts`), IPv4/IPv6 dual-stack listeners, `_prisma_migrations` DB compatibility table & advisory lock `72707369`, `ci_workflows.rs` negative assertion.
- **`[HISTORICAL]`:** `backend-rs/DEVIATIONS.md`, `IMPLEMENTATION_TRACKER.md`, `design/**` (33 files) — historical reference only; do not silently edit historical logs.

---

## 7. Current Inventory Discrepancies to Fix in Redesign

- `uat-studio/catalog/coverage.ts:1078` says `"31 Report & Chrome Transcript Artefacts"`, `acts-17-18.ts` says `"24-artefact"`, actual count is **26**.
- `coverage.ts:592` says all 27 safeguards are wired in UI — `sg-release-reservation` (`line 601`) has `wiredInUi: false`.
- `coverage.ts:629` says 10 real bugs — actual count is **9** (3 already `[Resolved]`, `BUG-09` missing).
- `coverage.ts:1003,1072` comments say 5 CLI seeders / 6 gates — actual counts are **6 / 7**.
- `project-design/parts/08-testing/06-story-uat-studio.md:23` mislists `tests/unit/ci-content-playwright-gates.test.ts` (does not touch `uat-studio`) and omits `tests/unit/guide-academy-contracts.test.ts:201-259`.
- `uat-studio/server/parityRunner.ts:401-408` omits `evolution` from live run metrics.
- `uat-studio/web/src/views/DataLabView.ts:75-92` duplicates the 2 Evolution v2 action cards.
- `uat-studio/web/src/i18n.ts` translates ~80 chrome labels; catalog/modals/toasts/verdicts/table headers are English-only (keep EN/AR in sync or clearly scope).
