---
id: future.deferred
title: Deferred and Partial Features
status: deferred
confidence: medium
last_verified: 2026-12-14
verified_against: 2d3be466 + deployment_env_backup_and_restore_drill_plan (D-22)
code:
  - packages/ui/src
  - backend-rs/crates/pg-config/src
  - backend-rs/crates/pg-deploy-config/src
  - backend-rs/crates/pg-deploy-plan/src
  - backend-rs/bins/pgctl/src
  - backend-rs/crates/pg-ledger/src
  - backend-rs/crates/pg-egress/src
  - backend-rs/bins/core-rs/src/routes/merchant
  - backend-rs/bins/fake-rails-rs/src
  - backend-rs/bins/backup-daemon-rs/src
  - backend-rs/bins/core-rs/src/synthetic_seed
design_sources:
  - design/00-process/blueprint-management.md#5-documentation-corrections-backlog
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md
  - design/03-deployment/deployment_env_backup_and_restore_drill_plan.md
  - design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md
  - design/06-ui/dark_first_portal_comfort_plan.md
  - design/14-rust-port/09_task_catalog.md
tests:
  - tests/e2e/admin/table-and-padding-geometry.spec.ts
  - tests/e2e/admin/ui-polish.spec.ts
  - backend-rs/crates/pg-ledger/tests
  - backend-rs/bins/backup-daemon-rs/tests
  - backend-rs/crates/pg-db/tests
  - backend-rs/bins/core-rs/tests
gaps:
  - D-21 is a proposed dark-first redesign. Its concept images and target measurements are not implemented UI.
  - D-22 (`design/03-deployment/deployment_env_backup_and_restore_drill_plan.md`) is implemented: mandatory control-host `.tar.zst.age` local + Google Drive state backup, Stage 6b/6c pre-deploy restore drills, production ban on `AUTO_GENERATE_MISSING_SECRETS=true`, `pgctl state` CLI, and `[INPUT_REQUIRED]`/`AGENT_BYPASS_FORBIDDEN` agent guard.
  - This register is not a commitment or a schedule; it records current implementation gaps.
  - Some items are code gaps, some are documentation gaps, and some are intentional deferrals.
  - The voucher and smart-AI voucher halves have dedicated future parts and are only cross-referenced here; the admin guide v2 is implemented and lives under `03-admin-front/06-guide-v2.md`.
  - Voucher/Smart-AI voucher (D-01/D-03), replica read adoption (D-07), Fake Rails rail coverage (D-11), seeder breadth (D-15) and browser coverage (D-19) remain open; hourly Redis and a production restore drill (D-09/D-10) are deferred.
---

# Deferred and Partial Features

## 1. Purpose and scope

This part is the catch-all register for missing or partial features that are not large enough for their own future part. It distinguishes:

- `missing`: designed or expected but absent.
- `partial`: present but narrow or incomplete.
- `deferred`: intentionally postponed with a recorded decision.
- `historical`: a gap that the architecture change retired rather than solved.

The voucher system and the voucher half of the Smart AI importer have dedicated parts in this directory. The admin guide v2 is implemented and is documented under `03-admin-front/06-guide-v2.md`.

## 2. Design intent

The historical backlog identified schema counts, attempt lifecycle, engine phases, ledger scenarios, transforms, CQRS, replica reads, pagination, audit outbox, backup scheduling, deploy prune, process-supervisor templates, storage mTLS, admin/merchant routes, fake rails, voucher, exhaustive tests and stale frontend notes. Most of those were resolved before or during the Rust port; the register below reflects the Rust-only tree.

## 3. Deferred feature register

| ID | Feature | Status | Current evidence | Acceptance criteria |
| :--- | :--- | :--- | :--- | :--- |
| D-01 | Voucher Provider Management System | `missing` | No voucher code, schema, API or UI | See `future.voucher`; all phases and tests delivered as a separate service |
| D-02 | Admin Guide v2 | `implemented` | 15 books, 147 articles, 147 Arabic overlays, 166 terms, 27 safeguard cards, 36 situations, 73 quick answers, 33 context screens, 8 routes with generated content and contextual help | Only a new accuracy pass or additional Arabic copy would reopen it |
| D-03 | Smart AI voucher importer half | `missing` | Gateway importer only (`pg-spec-importer`) | See `future.smart-ai-voucher`; voucher schema/validator/simulator/materializer/transcript/UI/tests |
| D-04 | Merchant Google OIDC login | `implemented` | `core-rs` merchant auth routes: `/auth/google/start`, `/auth/google`, `/auth/google/callback`, `/auth/google/exchange`; Google start/PKCE/ticket in `pg-domain-auth`; `auth.google` platform setting | Success/failure/cancel cases and a real provider smoke on staging |
| D-05 | Keyset pagination | `implemented (targeted)` | Opaque `cursor`/`nextCursor` on admin incidents, AML rules, object-storage objects/access logs, report-engine merchant specs, config history, sandbox sync, gateway wire logs and merchant payments | Expand to remaining high-volume admin tables only as needed |
| D-06 | CQRS ledger read models | `implemented` | `pg-ledger::post_entry` calls `apply_entry_to_daily_balances` in the same transaction; `rm_ledger_daily_balances` supports rebuild from `journal_lines` | Lag/consistency monitoring and dashboard adoption if more read models are added |
| D-07 | Replica read routing | `partial` | `pg-db` replica router with lag/LSN/fallback; admin journal/list/summary reads and several merchant lists use it | Document the routing matrix; add live replica lag/failover tests and `servedBy` telemetry per endpoint |
| D-08 | Storage mTLS/TLS | `implemented (deploy)` | `pg-deploy-plan` renders PostgreSQL TLS, Redis TLS in production, PgBouncer `server_tls`/`client_tls = verify-full`, and per-role runtime logins | A live multi-host handshake test and certificate rotation drill |
| D-09 | Hourly Redis / schedule breadth | `deferred` | Backup scheduler is UTC full/delta/drill; Redis is captured during a triggered backup (`BGSAVE` + RDB upload), not hourly | Add an hourly policy if still required, with retention, metrics and tests |
| D-10 | Production restore drill | `deferred` | Rust live PITR tests and the two-host lab exist; no production/staging drill is recorded | Run a scratch restore on staging, record duration/LSN/row counts/invariant/audit chain, sign the report |
| D-11 | Fake Rails protocol fidelity | `partial` | `fake-rails-rs` implements 20 rails, accounts/clearing/statements, chaos, portal/JWT/SSE and webhooks; only Edfali and Sadad were driven end to end | Drive every seeded rail through the Sandbox plane and align per-rail response contracts |
| D-12 | Fake Rails gateway seeding | `implemented` | `core-rs seed fake-rails` seeds the 20 rails/versions/flows/routes/credentials | Re-run after any rail catalogue change |
| D-13 | Fake Rails webhook callback | `implemented (targeted)` | Async dispatcher with retry/backoff, duplicate/out-of-order/corrupt modes, HMAC/RSA signing and an SSRF host allowlist | End-to-end webhook test for every rail shape |
| D-14 | Embedded fake widgets | `implemented (targeted)` | Checkout `RENDER_EMBEDDED` contract with deterministic mount id and sandboxed iframe; Fake Rails `/hosted/widget-frame` and SDK | Browser test of the widget + lightbox/3DS flow |
| D-15 | Synthetic seeder breadth | `partial` | 9 chronological generators, COMPACT/STANDARD/STRESS profiles, safety gates and post-seed audit (drift 0.0000) | Enforce profile volumes; cover remaining models or document the intentional subset |
| D-16 | Exhaustive suite 09 | `historical` | The numbered TypeScript suite no longer exists; storage/backup is covered by `pg-db`, `pg-ledger`, `pg-workers` and the backup daemon suites | None; keep the current map in `testing.suites` |
| D-17 | Claimed 38,500 assertion volume | `historical` | Executed evidence is 5,301 Rust tests, 570 root Vitest, 437 `@pg/ui`, 72 Companion, 7 UAT | None; the claim is replaced by measured counts |
| D-18 | Fake Rails production hardening | `partial` | Loopback/allowlist by default, HTTPS webhook targets, control tokens; it is still a test emulator with SQLite | Keep it out of production or add TLS/shared limiter/redaction requirements |
| D-19 | Merchant/checkout IDOR and schema fuzz | `partial` | Checkout zero-trust matrix, merchant security/sandbox forwarding, admin strict schemas and authority tests | Add explicit cross-tenant IDOR and Zod/JSON-schema fuzz matrices if new surfaces appear |
| D-20 | Backup/audit retention | `implemented (targeted)` | `RetentionWorker` (ledger excluded), audit shipper retention, object GC/trash retention and backup retention policies | Define a single retention matrix per data class and test purge dry-runs |
| D-21 | Dark-first portal comfort | `deferred` | At 1440 × 900 the first mocked Admin Users row starts at y=1173. The proposed view fits six full rows. | Follow `design/06-ui/dark_first_portal_comfort_plan.md` §6: verify first-viewport tasks, contrast, EN/AR, light/dark, guarded actions and sustained-use comfort. |
| D-22 | Mandatory control-host deployment state backup, Google Drive mirror & pre-deploy restore drill | `implemented` | `pg-deploy-config` + `pgctl state_backup` + `agent_guard` + `orchestrate` Stage 6b/6c + `AGENTS.md`/`.opencode/**` + `.github/workflows/fresh.yml` + Guide/UAT docs | Default-on `[state_backup]` (`age::scrypt` `.tar.zst.age` local + Google Drive API v3 Service Account/OAuth 2.0), Stage 6b round-trip Drive drill + Stage 6c `backup-daemon-rs` scratch drill, hard production ban on `AUTO_GENERATE_MISSING_SECRETS=true`, `[INPUT_REQUIRED]` + `AGENT_BYPASS_FORBIDDEN`, `--fast` 24h receipt reuse, and `pgctl state` CLI. |

## 4. Detail on the material gaps

### 4.1 Voucher system (D-01, D-03)

No voucher provider model, code, API or UI exists in the Rust tree. The Smart AI importer only handles gateway specs. Both remain future parts with their own acceptance criteria; do not describe them as current.

### 4.2 Replica reads (D-07)

`pg-db::replica` supports primary, replica and `{ atLeastLsn }` modes, lag thresholds, round-robin and primary fallback, with tests using fake replica handles. The mounted adoption is admin journal lists/summaries, application lists/summaries, merchant lists and selected reads. Most dashboards, exports and detail reads stay on the primary.

Acceptance: a documented routing matrix per endpoint; read-your-own-writes through `x-pg-min-lsn`; live replica lag/failure/fallback tests; dashboard/list/export parity; `servedBy` metrics.

### 4.3 Restore scheduling (D-09, D-10, D-20)

The backup daemon supports full, delta and drill runs, a policy, a catalog, object-storage parity and restore-drill verification. The design's "weekly drill at Tripoli 03:00" and "hourly Redis BGSAVE" are not current behaviour: the scheduler is UTC and Redis is captured during a triggered backup. Retention exists per data class but is not documented as one matrix.

### 4.4 Fake Rails fidelity and seeding (D-11, D-12, D-13, D-14, D-18)

The Rust emulator is broad: 20 rails, accounts/holds/capture/release/refund/clearing, statements, chaos, portal/JWT/SSE, signed webhooks and hosted widgets. The remaining risk is per-rail contract drift and real browser coverage. The minimum acceptance path is: drive every seeded rail through the Sandbox plane, keep webhook targets allowlisted, keep the emulator out of production, and add a browser test for the embedded widget.

### 4.5 Synthetic seeder breadth (D-15)

The seeder covers a documented subset with safety gates and a post-seed audit. Acceptance requires either full model coverage or an explicit, tested subset contract; enforcement of profile volumes; correct ledger reference coverage; and an audit that fails on any uncovered invariant.

## 5. Data / API / config / deployment surface

| ID | Primary surface |
| :--- | :--- |
| D-04 | `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs`, `backend-rs/crates/pg-domain-auth` |
| D-05 | `backend-rs/crates/pg-db/src/list_query.rs`, list handlers |
| D-06 | `backend-rs/crates/pg-ledger/src/projection.rs`, `rm_ledger_daily_balances` |
| D-07 | `backend-rs/crates/pg-db/src/replica.rs`, `bins/core-rs/src/routes/common.rs` |
| D-08 | `backend-rs/crates/pg-deploy-plan/src/storage/**`, PostgreSQL/Redis/PgBouncer configs |
| D-09/D-10/D-20 | `backend-rs/bins/backup-daemon-rs/src/**`, `pg-workers` retention |
| D-11–D-14/D-18 | `backend-rs/bins/fake-rails-rs/src/**`, `bins/core-rs` checkout embedded contract |
| D-15 | `backend-rs/bins/core-rs/src/synthetic_seed/**` |
| D-16/D-17/D-19 | `backend-rs/crates/**/tests`, `tests/**`, edge suites |
| D-21 | `packages/ui/src`, `admin-front`, `merchant-front`, `checkout-front`, `fake-rails-front` |
| D-22 | `backend-rs/crates/pg-deploy-config/src/**`, `backend-rs/bins/pgctl/src/**`, `deploy/deploy.env.example`, `.github/workflows/fresh.yml` |

## 6. Operational usage

There is no runtime switch that enables these features. Track them as engineering work:

```bash
# Pagination/list behaviour
cd backend-rs && cargo test -p pg-db list_query

# Fake Rails
cargo test -p fake-rails-rs

# Backup daemon
cargo test -p backup-daemon-rs

# Ledger/read models
cargo test -p pg-ledger
```

## 7. Status and deviations

### Implemented (with targeted scope)

D-02, D-04, D-05, D-06, D-08, D-12, D-13, D-14, D-20, D-22.

### Partial

D-07, D-11, D-15, D-18, D-19.

### Missing / deferred

D-01, D-03, D-09, D-10, D-21.

### Historical

D-16, D-17 (retired with the TypeScript test tree).

### Known bugs / risks

- **Code gap:** voucher/Smart-AI voucher are absent; Google OIDC is now implemented.
- **Coverage gap:** only two Fake Rails rails are proven end to end.
- **Operational gap:** no production restore drill or hourly Redis policy.
- **Documentation risk:** the older register listed storage mTLS, CQRS and Google login as missing; they are implemented or deploy-provided now.

## 8. Verification and tests

Each item's acceptance criteria are the tests to add. Current partial evidence:

- `backend-rs/crates/pg-db/tests/live_pg.rs` for list cursors and replica routing primitives.
- `backend-rs/crates/pg-ledger/tests/live_pg.rs` for posting/projection/repair.
- `backend-rs/bins/backup-daemon-rs/tests` for pg-native, retention and restore drill logic.
- `backend-rs/bins/fake-rails-rs/tests` for rails, chaos, accounts and webhooks.
- `backend-rs/bins/core-rs/tests/evolution_e2e.rs` for config, flags, policies and sandbox sync.

No test currently verifies a production restore, an hourly Redis policy, every Fake Rails rail end to end or the voucher halves.

## 9. Source references

### Design sections

- `design/00-process/blueprint-management.md` section 5.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` sections 5–7.
- `design/04-fake-rails-and-seeder/fake_payment_rails_service_architecture.md` sections 2–7.
- `design/09-voucher-system-external/Voucher-Provider-Management-System-Technical-Design.md`.
- `design/08-ai-onboarding/smart_ai_rail_and_voucher_onboarding_plan.md`.
- `design/14-rust-port/09_task_catalog.md`.

### Code paths

- `backend-rs/crates/pg-db/src/{list_query,replica}.rs`
- `backend-rs/crates/pg-ledger/src/projection.rs`
- `backend-rs/crates/pg-deploy-plan/src/storage/**`
- `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs`
- `backend-rs/bins/core-rs/src/synthetic_seed/**`
- `backend-rs/bins/fake-rails-rs/src/**`
- `backend-rs/bins/backup-daemon-rs/src/**`

### Generated appendices

- `project-design/appendices/stale-claims-register.md`
- `project-design/appendices/test-inventory.md`
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-11-03: initial deferred/partial register.
- 2026-12-02: rewritten for the Rust tree; Google OIDC, keyset pagination, CQRS and storage TLS marked implemented; test-suite items marked historical; voucher and restore/scheduling gaps retained.
- 2026-12-14: added D-22 referencing `design/03-deployment/deployment_env_backup_and_restore_drill_plan.md` (mandatory local + Google Drive passphrase-encrypted control-host state bundle, dual OAuth 2.0 Drive client, two-leg pre-deploy restore drill, default-on in development and non-bypassable in production).
