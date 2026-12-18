# Round 3 — Fake Rails / Sandbox remediation and verification record

Date: 2026-12-18
Workspace: `/home/salem/payment-gateway-monolith` (branch worktree at baseline `1f949631`; all changes are uncommitted)
Authorization: no commit, push, deploy, or external credential use was requested or performed.

## 1. Scope delivered in this round

| Area | Delivered change |
| :--- | :--- |
| Schema | Added `20261218100000_sandbox_refund_operations` (schema 54, 83 core migrations; `-- pgw:no-transaction` + `CREATE [UNIQUE] INDEX CONCURRENTLY` on `adjustments`) with durable refund intent, provider evidence, retry/reconciliation columns and uniqueness indexes. Updated snapshot, generated `pg-types`, catalog and SHA-256 manifest. |
| Core Sandbox refunds/disputes | Durable three-phase Sandbox refund reserve → provider dispatch outside any transaction → atomic finalization with recovery worker; cumulative chargeback/refund caps, prior commission netting, single-transaction dispute outcome/adjustment/ledger/outbox/audit; attempt lock ordering hardened; fake/real tests cover chargeback cap. |
| Core security/auth | Login/MFA/scope throttles fail closed on shared-store failure; session idle and 90-day absolute lifetime enforcement; MFA-required state no longer cached across requests; refresh/session tests updated and passing. |
| Edge security/limits | Session-bound cookie CSRF: `hex(SHA-256("pgw-csrf-v1:" || session))` exposed in readable `pg_csrf`, required in `x-pg-csrf`; refreshToken omitted in cookie mode; admin/merchant frontend helpers read `pg_csrf`. Shared Redis fixed/sliding windows (`pg_redis::DistributedFixedWindow`) wired to admin/merchant/checkout limiters with bounded local fallback; deploy plan delivers Redis URL/client material to edges and firewall/Redis provisioner allows edge hosts. |
| Fake Rails | Fresh authoritative credential lookups (DB/transaction connection, no process cache); preloaded webhook signing key ids outside write transactions; portal/control idempotency only after authentication/authorization scoped to actor/merchant/hosted token; revocable portal session endpoint; durable stored provider refunds with random reference tails and CAS amount protection; bounded PG writer queue (`DB_WRITER_BUSY`) and pool sizing env; partial reversal with amount caps and `DISPUTED` open/duplicate handling; PostgreSQL schema v4 (`0003_refunds_and_mtls.sql`, `0004_portal_security_lifecycle.sql`) with pinned per-credential mTLS certificates. |
| Provider contracts/docs | Aligned manifest/runtime contract tables: rotation paths `/control/credentials*`, mTLS pinned self-signed certificate truth, dpay no-SDK truth, statement schedule truth, partial-reversal/dispute semantics, collection-mode descriptors; runtime tables now expose capabilities, lifecycle, hosted, testing and examples. Added 4 generated Arabic docs per provider (overview, getting-started, authentication, errors) — 321 generated files total. |
| Lifecycle/webhooks | Terminal `attempt.transitioned`/SUCCEEDED flows emit `payment.authorized`/`payment.captured` atomically; cancel/void/reversal flows emit `payment.cancelled`/`payment.voided`/`payment.reversed`; portal CANCEL/VOID dispatch webhooks; fanout prefers durable `dedupeKey` event ids; AML void keeps immutable `payment.failed` golden-vector contract. |
| Ledger | Posting rejects any resolved account whose currency differs from the journal template (`LEDGER_CURRENCY_MISMATCH`), including explicit/context/cache overrides; live-PG test added. |
| Backup/attestation | Object-storage backup manifests are HMAC-authenticated with a master-derived plane-separated key; restore/drill rejects unsigned/tampered/missing manifests and cross-plane DB identity. Runtime testing-server attestation re-verified on health/policy/checkout decisions; Live non-production testing server may use plain-HTTP Fake Rails egress. |
| Deploy/verify | Verify requires Fake Rails latest PostgreSQL schema v4; external PostgreSQL policy convergence runs owner-side `core-rs migrate plane-policy` (fail-closed without owner DSN); edge Redis firewall + credentials; backup manifest signing. |
| Observability | Core `/metrics` exports `pg_ledger_checkpoint_age_seconds`, `pg_outbox_pending_total`, `pg_routes_open_breaker`, `pg_ledger_shard_parity_mismatch` from a bounded background refresh; monitor-adapter config errors fail worker startup instead of silently skipping checks. |
| Admin/checkout | Statement-source parser builder/wizard/types reject XLSX (XLSX parser unavailable) with updated Arabic guide; sandbox provider rails seed bilingual help guides unless an operator copy exists. |
| Documentation | Updated `project-design/parts/**`, generated `PROJECT_DESIGN.md`/`STATUS.md`/`blueprint.md`, `TRACKER.md`, and provider docs; added this evidence report. |

## 2. Verification executed (final tree, scratch PG18.7 :55434 + Valkey :56379)

| Check | Result |
| :--- | :--- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass (exit 0) |
| `cargo check --workspace --all-targets` | pass |
| `core-rs migrate lint` | 83 checked, 0 failing (157 baseline-allowed) |
| `core-rs routes check` | 672 routes OK |
| `core-rs schema snapshot --check` | matches `db/schema-snapshot.sql` |
| `core-rs schema codegen --check --write-pg-types` | 162 tables, 133 enums, 2149 columns introspected; matches 158 committed models / 133 enums |
| `core-rs schema check-sql-objects --strict` | 544 checked / 0 missing / 0 drifted / 0 unfingerprinted |
| `sha256sum -c db/migrations/migrations.sha256` | all 84 entries OK (incl. migration 83 and `migration_lock.toml`) |
| `sha256sum -c tests/golden-vectors/MANIFEST.sha256` | all OK |
| `bun scripts/provider-contracts/build.ts --check` | 20 manifests, 321 generated files up to date |
| `fake-rails-rs` tests | lib 168, http 47, provider_conformance 12, postgres 12 (real PG), portal_postgres 1, golden_prng 2 — all pass |
| `core-rs --lib --test-threads=4` | 1387 passed / 0 failed / 1 ignored (serial isolation rechecked for the 3 shared-DB count tests after one parallel flake; all pass) |
| `core-rs` integration targets | admin_ledger 11, evolution_e2e 5, migrate_pg 7, shell 13, inventory_parity 2, report_transcripts 7, seed_base_db 2, seed_sandbox_providers_db 1, worker_remediation 3 — all pass |
| Core targeted tests | auth_v2 10, auth_writes 24, MFA 8, sandbox chargeback cap 1, metrics_gauges 1, seed_sandbox_providers_db 1 — pass |
| Edge binaries | admin-edge 152 pass; merchant-edge all suites (incl. 27 security/sandbox, limits tests) pass; checkout-edge suites pass (with `REDIS_URL` unset for local paths; shared Redis behavior unit-tested) |
| Shared/native crates | pg-redis, pg-edge, pg-ledger (incl. 17 live-PG), pg-deploy-config, pg-deploy-plan (289+3+6), pg-flow-engine, pg-workers lib 347 + golden outbox 4, backup-daemon-rs, pgctl 547+4 — all pass |
| Frontend/UI | `ui:audit` 0 violations (467 sources/302 icons); `ui:icons:check`, `ui:typecheck`, `ui:test` 459; admin/merchant/checkout/fake-rails `type-check`/build pass; admin content 3, merchant content 23, admin/merchant sessionToken 3+3; targeted root Vitest 29 pass (incl. migrations-contracts/provider-contracts/builders parser) |
| Guide/content | admin guide extraction regenerated (148/148 Arabic overlays); `overhaul-guide-and-academy-clarity.ts --check` passed |
| Project design | `bun scripts/project-design/build.ts`, `--check`, `check.ts` pass; `git diff --check` clean |

### Verification limits observed

- A full `cargo test --workspace --no-fail-fast -- --test-threads=1` attempt on the clean scratch database exceeded the 900 s wall-clock limit in this session; targeted modified-crate and core library/integration suites above were run and passed afterward. The first full run (with `REDIS_URL`/`EXECUTION_PLANE` exported globally) surfaced environment-induced failures in tests that assume no shared Redis/unconfigured plane; those were re-run correctly without global edge env and pass. Unmodified crates were covered by `cargo check --workspace --all-targets`/clippy and targeted suites where touched.
- `pg-objstore`/`golden_pgos1` tests expect the default LIVE plane and fail if `EXECUTION_PLANE=SANDBOX` is exported globally; no pg-objstore code was changed in this round.

## 3. Not executed / external blockers (truthful readiness)

| Blocker | Status |
| :--- | :--- |
| External official-provider sandbox certification / attested testing-server live execution | `BLOCKED_EXTERNAL` — no external provider credentials, endpoints or authorized testing host supplied. |
| Real multi-host deployment (`dragon`/`mohaned`), two-host distributed/HA, two-host vault/backup DR drill, real-stack four-portal Playwright/browser and W1–W9/Fake Rails long performance soak evidence | Not executed — no explicit deployment authorization was granted and required deployment secrets/host prerequisites were not supplied. The campaign rule forbids bypassing missing prerequisites or fabricating evidence. |
| Full serial workspace test gate | Wall-time limit reached in this session (see above); targeted suites pass. |
| Remaining code/security residuals | One Fake Rails process/database still serves both plane namespaces (plane-qualified rows); portal background session pruning and full row-level merchant list/detail filtering remain open; full Arabic translation of endpoint/lifecycle/reconciliation provider manuals remains English (overview/getting-started/authentication/errors are Arabic for all 20); XLSX statement parser is unavailable by decision (UI/API reject it); pre-schema-52 object-vault on-disk layout requires documented manual rebuild/copy. |

**Verdict:** The round-3 code remediation and local verification gates listed in §2 pass on the final uncommitted tree. Production certification is **not** claimed: live multi-host/DR/distributed/browser/soak evidence and external official-provider/testing-server certification remain blocked/unrecorded, so the overall campaign status remains `BLOCKED_EXTERNAL` / unverified for production readiness.
