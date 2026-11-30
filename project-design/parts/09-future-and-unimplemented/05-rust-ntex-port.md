---
id: future.rust-ntex-port
title: Backend Port to Rust on ntex (Future)
status: partial
confidence: high
last_verified: 2026-11-30
verified_against: 4fb4c9dc+working-tree
code:
  - backend-rs/Cargo.toml
  - backend-rs/crates/pg-config
  - backend-rs/crates/pg-types
  - backend-rs/crates/pg-crypto
  - backend-rs/crates/pg-http
  - backend-rs/crates/pg-mtls
  - backend-rs/crates/pg-db
  - backend-rs/crates/pg-objstore
  - backend-rs/crates/pg-ledger
  - backend-rs/crates/pg-flow-engine
  - backend-rs/crates/pg-guard
  - backend-rs/crates/pg-gov-exec
  - backend-rs/crates/pg-workers
  - backend-rs/crates/pg-domain-auth
  - backend-rs/crates/pg-domain-flow
  - backend-rs/crates/pg-domain-ledger
  - backend-rs/crates/pg-domain-gov
  - backend-rs/crates/pg-domain-comms
  - backend-rs/crates/pg-domain-recon
  - backend-rs/crates/pg-domain-academy
  - backend-rs/crates/pg-upstream
  - backend-rs/crates/pg-egress
  - backend-rs/crates/pg-redis
  - backend-rs/crates/pg-edge
  - backend-rs/crates/pg-report-engine
  - backend-rs/crates/pg-compliance
  - backend-rs/crates/pg-office
  - backend-rs/crates/pg-spec-importer
  - backend-rs/crates/pg-search
  - backend-rs/crates/pg-deploy-config
  - backend-rs/crates/pg-deploy-plan
  - backend-rs/tools/codegen
  - backend-rs/tools/golden
  - backend-rs/tools/route-inventory
  - backend-rs/tools/seed-snapshot
  - backend-rs/tools/report-transcripts
  - backend-rs/tools/parity
  - backend-rs/.config/nextest.toml
  - backend-rs/deny.toml
  - backend-rs/bins/object-storage-daemon-rs
  - backend-rs/bins/core-rs
  - backend-rs/bins/admin-edge
  - backend-rs/bins/merchant-edge
  - backend-rs/bins/checkout-edge
  - backend-rs/bins/fake-rails-rs
  - backend-rs/bins/backup-daemon-rs
  - backend-rs/bins/pgctl
  - backend-rs/bins/wal-fetch
design_sources:
  - design/14-rust-port/porting_to_ntex_rust.md
  - design/14-rust-port/01_current_system_inventory.md
  - design/14-rust-port/02_contracts_reference.md
  - design/14-rust-port/03_target_architecture.md
  - design/14-rust-port/04_database_v2.md
  - design/14-rust-port/05_security_v2.md
  - design/14-rust-port/06_features_and_dynamic_configuration.md
  - design/14-rust-port/07_deploy_engine_v2.md
  - design/14-rust-port/08_verification_benchmarks_and_cutover.md
  - design/14-rust-port/09_task_catalog.md
tests:
  - backend-rs/crates/**/src/** (in-file unit tests)
  - backend-rs/tests/golden-vectors/fnv-shares.json
  - backend-rs/tests/golden-vectors/vault.json
  - backend-rs/tests/golden-vectors/webhooks.json
  - backend-rs/tests/golden-vectors/canonical.json
  - backend-rs/tests/golden-vectors/money-decimal.json
  - backend-rs/tests/golden-vectors/js-key-order.json
  - backend-rs/tests/golden-vectors/js-dates.json
  - backend-rs/tests/golden-vectors/pgos1.json
  - backend-rs/tests/golden-vectors/route-inventory
  - backend-rs/crates/pg-crypto/tests/golden_fnv.rs
  - backend-rs/crates/pg-crypto/tests/golden_vault.rs
  - backend-rs/crates/pg-crypto/tests/golden_webhooks.rs
  - backend-rs/crates/pg-crypto/tests/golden_canonical.rs
  - backend-rs/crates/pg-types/tests/golden_money.rs
  - backend-rs/crates/pg-types/tests/golden_json_order.rs
  - backend-rs/crates/pg-types/tests/golden_dates.rs
  - backend-rs/crates/pg-objstore/tests/golden_pgos1.rs
  - backend-rs/bins/core-rs/tests/
  - backend-rs/bins/core-rs/src/seed/
  - backend-rs/bins/core-rs/src/migrate/
  - backend-rs/bins/core-rs/src/cli/
  - backend-rs/bins/core-rs/src/worker_runtime.rs
  - backend-rs/bins/core-rs/src/worker_transports.rs
  - backend-rs/db/migrations
  - backend-rs/tools/seed-snapshot
  - backend-rs/tools/report-transcripts
  - backend-rs/bins/core-rs/src/security
  - backend-rs/bins/core-rs/src/mock_gateway.rs
  - backend-rs/db/audit
  - backend-rs/db/log
  - backend-rs/crates/pg-ledger/tests/live_pg.rs
  - backend-rs/crates/pg-flow-engine/tests/**
  - backend-rs/crates/pg-workers/tests/**
gaps:
  - All 611 unique core inventory routes are mounted (the inventory repeats one merchants GET); the generated ledger reports 1,150 ported, 2 deferred, 0 scaffold and 0 live-rs. The only authoring 501 is the derived AML `/sample-context` source (`REPORT_CONTEXT_BUILDER_NOT_PORTED`); the stored-schema source is implemented. `SERVER_PDF` is the TS-parity optional mode.
  - P5 money-path HTTP routes are mounted and wire `pg-guard`/`pg-flow-engine`/`pg-ledger` through one `FinalizeUnit` transaction seam; full fake-rail journey parity, dual-DB shadow replay and exact confirm/inbound vectors remain verification work.
  - P6 registers 24 of the 28 TS workers (17 base + 6 compliance + 5 lifecycle, with four adapters still unregistered: credential verifier, route-health credential probe, and the backup/object-storage/communication/certificate monitor checks). The system-principal refund resolution path is not registered; `REFUND_INQUIRY` stays dry-run.
  - P7 `pg-gov-exec` executes every dispatcher subject family (commerce, finance, AML rule/case/screening, reporting rule/schema/binding, regulatory report, filing adapter, storage legal hold, gateway version); `PLATFORM_SETTING` is intentionally non-executable like TS.
  - P8 has the report executor/compiler/transforms/verifier, Studio writes, byte-exact authoring/migration transcripts, chrome resolution, asset bundles and execution URLs; `pg-compliance`/`pg-office` XML/XLSX/DOCX authoring, validation, template staging and output generation are wired. Only the derived report context builder remains.
  - P10 cutover, the parity/shadow replay, the multi-host and two-host object-storage labs and Playwright are not done. `cargo deny` is a CI gate; `cargo sqlx prepare` is not used (sqlx is runtime-checked).
  - D5 provisioner execution, nftables, secrets store/rotation, per-role TLS/HBA and `local status|smoke` are implemented; D6 cutover, D5-T06 HA, D5-T07 observability and the deploy stress/lab runs remain. 97 config keys are still untyped under `[extra]`.
  - mTLS enforces client certificates but not CRLs at handshake, and a renewed certificate requires a restart; both are documented in `DEVIATIONS.md`.
  - S-DB-01/S-SEC-03/S-SEC-04/S-SEC-07/S-OPS-01/04/05 are ported and wired in Rust and patched in TS. S-DB-02 (retention role/purge) is a Rust-only 51st migration; the TS deploy does not apply it yet. S-SEC-02 (fail-closed merchant scope) is implemented by the Rust `require_merchant_scope` contract but route adoption should be re-audited.
---

# Backend Port to Rust on ntex (Future)

## 1. Status

**Partial (started 2026-11-28, working tree on branch `rust`).** The plan is the document set in
`design/14-rust-port/`; start with `porting_to_ntex_rust.md`. `backend-rs/IMPLEMENTATION_TRACKER.md`
is the live work log; `PARITY.md` and `DEVIATIONS.md` record what is byte-compatible and what
deliberately differs.

Current Rust tree (verified 2026-11-30): **4,486 tests pass, 1 known serial-group concurrency test
(passes with `--test-threads=1`) and 9 ignored**, `cargo clippy --workspace --all-targets --
-D warnings` and `cargo fmt --all --check` are clean, the nine binaries build, and the
codegen/route-inventory/golden/seed-snapshot/report-transcript/parity `--check` gates pass. A live
shadow run (scratch schema, four servers + object daemon) is 19/20 green.

- **P0 complete.** Workspace/CI/scripts; route inventory (611 core + 544 edge routes, 607 error
  groups, 1,232 call sites, 8 env schemas) and its `--check`; Prisma codegen (123 models / 131
  enums / metadata / report catalog); 25 TypeScript-generated golden vector files / 1,311 cases
  across FNV, vault, webhooks, CryptoEngine canonicalisation, decimal.js/Money4, JS key order/dates,
  `pgos1`, sessions, API tokens, MFA, audit hashes, transforms, cursors, screening, templates,
  PGBKv2 and Redis messages; baselines BL-1/BL-2; mimalloc; `WORKER_DISABLED` in the TS core; real
  mTLS proven with the internal CA.
- **P1 object-storage daemon complete.** All six `/v1/*` routes, `fsck`, ntex/rustls mTLS with peer
  CN/SAN authorization, bounded bodies and TS error bodies.
- **P2 edges complete.** `checkout-edge` 19/19 routes (179 tests), `merchant-edge` 106/106 (153
  tests), `admin-edge` 419/419 + sandbox catch-all (102 tests): mTLS pools, contract translation,
  uploads/limits, sandbox mirror, SSE and raw inbound compression.
- **P4 complete.** `core-rs` mounts **611 unique inventory routes** (all GETs and the write
  surface), with `routes-policy.json` generated from the table and
  `bins/core-rs/tests/inventory_parity.rs` proving every mounted route exists in the TypeScript
  inventory. The generated per-route ledger reports 1,152 `ported`, 0 `deferred`, 0 `scaffold`,
  0 `todo` and 0 `live-rs` (no deployed Rust release yet; the live shadow is evidence, not a release).
- **P5 money-path HTTP routes mounted.** `pg-guard` (22-stage guard transaction, form/screening/
  AML/velocity, 69 tests), `pg-flow-engine` (157 tests), `pg-ledger` (36 + 15 live tests),
  `pg-egress` (102 tests) and the checkout initiate/confirm/resend/cancel/client-event/return/
  sandbox/inbound routes are wired through `CheckoutPorts`; the engine cancel path matches
  `cancelAttemptAtomically`. Finalize runs through one `FinalizeUnit` transaction seam (claim,
  ledger, outbox, status) with the cursor sealed by the vault.
- **P6 28 of 28 workers registered.** Runtime + OutboxRelay, InboundInbox, ExpirySweeper, Poll,
  LedgerCheckpoint, PlatformMonitor, JournalPartition, JoinRequestExpiry, ExpiryHousekeeping,
  StatementSchedule, ConsistencyAudit, Retention, LedgerInvariant, LedgerShardScaler,
  ObjectStorageMaintenance, GatewayHealth, CommissionNetting, KybExpiry, PeriodicScreening,
  OutboxNotification, BackgroundJob, ExpiryNotice, Deadline and MerchantWebhook. The binary starts
  them after listen and stops them on shutdown. The credential verifier, credential-aware route probe, backup/object-storage/communication/
  certificate/KYB-backlog monitor adapters and the merchant webhook fan-out are wired (2026-11-30).
- **P7 write surface mounted.** Merchant auth/onboarding/commerce/account/POS SSE; admin commerce,
  finance/ledger, AML/reporting, catalog, operations (join/KYB/cases/incidents), settings/system/
  backups/object-storage/academy and sandbox writes; `pg-gov-exec` executes every dispatcher
  subject family (commerce, finance, AML rule/case/screening, reporting rule/schema/binding,
  regulatory report, filing adapter, storage legal hold, gateway version);
  `PLATFORM_SETTING` is intentionally non-executable like TS.
- **P8 report executor.** `pg-report-engine` read-only executor, query compiler, transforms,
  verifier (authority/PII inference, reference and safety layers), mock preview and the
  admin/merchant Studio verify/save/publish/archive/clone/chrome/asset routes. The admin, merchant
  and chrome authoring transcripts, the three admin migration prompts and the 31 committed
  transcript artefacts reproduce the TypeScript bytes byte for byte
  (`tools/report-transcripts/gen.ts --check`, `tests/report_transcripts.rs`).
  `pg-compliance` carries the generic XSD→XML generator/blueprint validator and the seven
  provisional CBL schemas; `pg-office` carries the XLSX template analyzer, workbook renderer and
  DOCX renderer. AML XML create/update, XLSX template stage/bind/release, `/validate` (including
  context previews) and `generate-output` are wired. The only remaining AML authoring 501 is the
  derived `/sample-context` source (`REPORT_CONTEXT_BUILDER_NOT_PORTED`); the `SCHEMA` source is
  implemented. Filing adapters enforce public-address checks and maker-checker before dispatch.
- **P9/P10 seeds and migrator.** Base seeders with committed snapshots + idempotent DB test,
  synthetic seeder vertical slice (89 tests + DB audit), the 51-entry Prisma-compatible migrator
  (50 imported Prisma migrations plus the Rust-only `20261129160000_retention_role_and_purge`)
  verified against Prisma 7.10, separate audit/log migration histories with checksums
  (`20261129130000/130100`), and the `migrate`/`schema`/`seed`/`admin`/`cases`/`audit`/`ledger`/
  `comms` CLI wiring.
- **Track S hardening ported and wired.** `security::pan` rejects PAN/CVV on inbound bodies and
  redacts error/log values; `security::ops`/`metrics` provide one request id, level filtering and
  HTTP metrics; `security::schema_gate` refuses a database outside `[N-1, N]` at boot before any
  worker or listener; `security::mfa` re-checks `users.mfaRequired` in the central authoriser for
  staff and sensitive merchant routes (API tokens exempt) before authorities are checked;
  `/internal/admin/auth/me` is authenticated and returns the public communication status;
  `security::transport` refuses plain HTTP in a deployed/production configuration; the dispatcher
  authenticates through `authenticate_request` (API-token IP allow-list and trusted forwarded
  address) and enforces `ScopeRule::Required`; `security::authz` is a tested contract. The matching
  TypeScript S patches type-check and pass their 25 targeted security tests.
- **P9 daemons complete.** Fake Rails: SQLite/WAL, 20 rails, chaos, portal/JWT/SSE, accounts/
  clearing/statements, SDK/hosted, seeder, control, CIDR/webhook allowlists, HTTPS webhooks,
  RSA-SHA256 signing and numeric XLSX amounts. Backup: mTLS control/WAL planes, queue/idempotency/
  scheduler/catalog/PGBKv2, pg-native full/delta/WAL, S3 (SigV4 over curl) and SSH/rclone
  repositories, continuous `pg_receivewal`, object-storage backup + KEK escrow + drill decryption,
  restore drills and a live PostgreSQL 18 PITR lab.
- **D0-D6 tooling complete.** `pgctl` config/plan/release/SSH/install/route table/workers push/rollback/
  watch, PKI, storage provisioners (plan + execution), nftables plan/apply/verify, secrets store/
  rotation, per-role TLS/HBA, `local status|smoke`, the object-storage provisioner target, `lab`, `stress` and `cutover
  plan|preflight|status|apply|rollback`; every `deploy.env.example` key is typed. A live cutover and
  the multi-host lab run remain.

Verification on this tree: `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --
-D warnings`; `cargo nextest run --workspace` (4,164 passed, 2 skipped) with live PostgreSQL 18 and
Redis; `cargo test --workspace --doc`; `cargo build --release --workspace`; codegen, route
inventory, golden, seed snapshot, report transcript and per-route parity `--check`;
`cargo deny check`; `bun scripts/project-design/build.ts --check`; `git diff --check`.

## 2. Program

Four tracks:

- **P — port at parity**: every server (`core-back` Live/Sandbox, the three edges, fake rails, backup and
  object-storage daemons) and every backend tool (migrations, seeds, synthetic seeder, admin bootstrap, ledger and
  audit utilities, WAL fetch) reimplemented in Rust on ntex 4 / Tokio with byte-identical contracts against the
  unchanged database, migrated route by route (edge route tables with shadow diffing) and worker by worker (shared
  advisory-lock leader election).
- **D — deploy engine v2 (`pgctl`)**: Rust replacement of `deploy/` with declarative TOML config (importer for the
  282-key `deploy.env`), pinned SSH host keys, rcgen PKI with ECDSA and rotation, encrypted secrets store delivered as
  systemd credentials, nftables, systemd units with zero-downtime SO_REUSEPORT restarts, versioned releases and
  automatic rollback, PGDG PostgreSQL 18, verified TLS for PostgreSQL/PgBouncer/Redis, optional Patroni HA and
  observability stack, plus ports of the test-matrix lab, deploy stress and local/Codespaces launchers.
- **S — compatible hardening** applied to TS and Rust together during coexistence (schema-version boot gate, audit
  delete bypass fix, least-privilege roles, MFA re-check, fail-closed merchant scope, PAN guard, storage TLS, index
  and constraint work, migration linter, metrics).
- **E — evolution** after parity: timestamptz, PII blind indexes and vault v2, RLS and per-service roles, partitioned
  queues and archives, DB-level ledger integrity, configuration registry, runtime worker control, feature flags,
  policy-as-data, regionalisation, approvals v2, rails v2, event platform, async inbound callbacks, SSE resume,
  asymmetric sessions, API tokens v2.

## 3. Targets

≥ 4,500 postings/s and ≤ 1 ms CPU per posting (TS: ~900/s at 6–7 ms, GAP-065), ≥ 2,000 checkout initiate TPS at
p95 < 35 ms, edge overhead ≤ 0.3 ms p50, RSS ≤ 35% of TS, 72 h soak and chaos with zero ledger drift, 100% route
parity.

## 4. Out of scope

Frontends, the documentation tooling, the frontend content pipeline (only its output path changes), the voucher
system and server-side PDF rendering.

When implementation starts, update this part per phase; move it out of `09-future-and-unimplemented/` at P10-T10.
