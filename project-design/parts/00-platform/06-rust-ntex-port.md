---
id: platform.rust-ntex-port
title: Backend Architecture on Rust and ntex (Implemented)
status: implemented
confidence: high
last_verified: 2026-12-18
verified_against: fake-rails-sandbox-audit-closure-2026-12-17
code:
  - backend-rs/Cargo.toml
  - backend-rs/crates/pg-config/src/**
  - backend-rs/crates/pg-types/src/**
  - backend-rs/crates/pg-crypto/src/**
  - backend-rs/crates/pg-http/src/**
  - backend-rs/crates/pg-mtls/src/**
  - backend-rs/crates/pg-db/src/**
  - backend-rs/crates/pg-redis/src/**
  - backend-rs/crates/pg-objstore/src/**
  - backend-rs/crates/pg-upstream/src/**
  - backend-rs/crates/pg-edge/src/**
  - backend-rs/crates/pg-domain-auth/src/**
  - backend-rs/crates/pg-domain-flow/src/**
  - backend-rs/crates/pg-domain-ledger/src/**
  - backend-rs/crates/pg-domain-gov/src/**
  - backend-rs/crates/pg-domain-comms/src/**
  - backend-rs/crates/pg-domain-recon/src/**
  - backend-rs/crates/pg-domain-academy/src/**
  - backend-rs/crates/pg-ledger/src/**
  - backend-rs/crates/pg-flow-engine/src/**
  - backend-rs/crates/pg-guard/src/**
  - backend-rs/crates/pg-gov-exec/src/**
  - backend-rs/crates/pg-egress/src/**
  - backend-rs/crates/pg-workers/src/**
  - backend-rs/crates/pg-report-engine/src/**
  - backend-rs/crates/pg-spec-importer/src/**
  - backend-rs/crates/pg-compliance/src/**
  - backend-rs/crates/pg-office/src/**
  - backend-rs/crates/pg-search/src/**
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-deploy-plan/src/**
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/db/migrations/20261217090000_provider_identity_and_plane_policy
  - backend-rs/db/migrations/20261217120000_object_storage_plane_isolation
  - provider-contracts/**
  - scripts/provider-contracts/build.ts
  - scripts/provider-contracts/runtime.ts
  - backend-rs/bins/fake-rails-rs/src/contracts.rs
  - backend-rs/bins/fake-rails-rs/src/sql_compat.rs
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/bins/core-rs/src/seed/sandbox_providers.rs
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/bins/core-rs/src/**
  - backend-rs/bins/core-rs/routes-policy.json
  - backend-rs/bins/admin-edge/src/**
  - backend-rs/bins/merchant-edge/src/**
  - backend-rs/bins/checkout-edge/src/**
  - backend-rs/bins/fake-rails-rs/src/**
  - backend-rs/bins/backup-daemon-rs/src/**
  - backend-rs/bins/object-storage-daemon-rs/src/**
  - backend-rs/bins/pgctl/src/**
  - backend-rs/bins/wal-fetch/src/**
  - backend-rs/db/migrations
  - backend-rs/db/schema-snapshot.sql
  - backend-rs/tests/golden-vectors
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
  - design/14-rust-port/10_retiring_typescript_backend.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
  - design/15-system-finalization/01_residual_execution_plan.md
tests:
  - backend-rs/bins/core-rs/tests/**
  - backend-rs/crates/pg-crypto/tests/**
  - backend-rs/crates/pg-guard/tests/**
  - backend-rs/crates/pg-ledger/tests/live_pg.rs
  - backend-rs/crates/pg-flow-engine/tests/**
  - backend-rs/crates/pg-workers/tests/**
  - backend-rs/crates/pg-db/tests/**
  - backend-rs/crates/pg-deploy-plan/tests/**
  - backend-rs/bins/admin-edge/src/http_tests.rs
  - backend-rs/bins/merchant-edge/tests/**
  - backend-rs/bins/checkout-edge/tests/**
  - backend-rs/bins/fake-rails-rs/tests/**
  - backend-rs/bins/backup-daemon-rs/tests/**
  - backend-rs/bins/object-storage-daemon-rs/src/**
  - backend-rs/bins/pgctl/src/**
  - backend-rs/tests/golden-vectors/MANIFEST.sha256
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/crates/pg-deploy-config/src/policy.rs
  - backend-rs/bins/pgctl/src/attestation.rs
  - tests/unit/provider-contracts.test.ts
gaps:
  - A production-shaped multi-host deploy, rolling handoff across hosts and a two-host backup/object-storage drill are not recorded; single-host live deployments are.
  - `SERVER_PDF` remains the retained TypeScript-parity `501 SERVER_PDF_NOT_CONFIGURED` request mode; reports render client-side with Paged.js.
  - WAL-G and Barman are compiled backup engines but have never run in a live lab; `pg-native` is the default.
  - Hardware HSM/cloud KMS adapters are a trait seam (`pg_crypto::key_provider`); only the local credential provider ships.
  - `pgctl ops vault-rewrap` is an explicit dry-run stub; v1 ciphertext remains readable until a database rewrap loop is compiled.
  - Fake Rails now opens its dedicated PostgreSQL 18 store (`sql_compat`, migrations `0001_init.sql` through `0005_credential_schemes.sql` schema v5, bounded writer/read pools with row locks, 13 real-PG store tests + 1 portal/session PG test) in deploys/launchers; SQLite is embedded dev/test only and refused by production deploy validation. Generated manifest runtime contract tables drive auth/validation/transitions/statements/webhook signing and conformance executes all 20 manifests' endpoints. Residual: multi-instance HA claims/restart recovery and a live multi-host deploy are unrecorded.
  - Deploy seeds all 20 emulated Sandbox provider families via `seed sandbox-providers` with independent Vault-sealed credentials in `pgctl up` and both local launchers; per-plane object-vault/backup isolation is implemented (schema 52 migration 81; schema 53 migration 82 tolerance) with distinct per-plane client certificate leaves and fail-closed KEK keyrings. External official-provider sandbox/attested testing-server certification is `BLOCKED_EXTERNAL`; pre-schema-52 vaults need manual rebuild/copy; no live fresh-deploy or automated live-stack portal/browser journey is recorded (portal has 26 unit tests, 28 mocked Playwright pass and a local live-backend smoke).
---

# Backend Architecture on Rust and ntex (Implemented)

## 1. Status and scope

The backend is implemented in Rust on `ntex` 4 + Tokio with `sqlx` against PostgreSQL 18. The TypeScript services were retired in the R0-R8 retirement, and the F1-F5 system finalization completed the Rust system; the certificates, wire error codes and JSON contracts remain compatible, but every runtime path in this repository is the Rust workspace under `backend-rs/`.

Current facts:

- **31 library crates and 9 binaries.**
- **672 mounted core routes** from one policy table: admin 456, merchant 126, sandbox 67, checkout 20, internal 3.
- **Schema version 54 with 83 core migrations**, 158 models and 133 enums under `backend-rs/db/migrations`, applied by `core-rs migrate`. Schema 51 is the provider identity/plane policy migration; schema 52 adds object-storage plane isolation (migration 81); schema 53 persists `crypto_profiles.tolerance_seconds` (migration 82).
- The 2026-12-02 finalization gate recorded **5,301 passed / 3 skipped / 0 failed**; the 2026-12-17 audit-closure run on fresh PostgreSQL 18.7 + Redis is green (**181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored**) including Fake Rails PostgreSQL 12 tests, provider conformance 11, egress/gateway-contract/worker-remediation/seed tests and deploy crates.

This part describes the Rust architecture: the crate map, the HTTP dispatcher and policy registry, the data/money model, the domain engines, the workers, the deploy tooling and the verification strategy. Detailed API contracts live in the Core Back parts; the topology, security, runtime and observability are in the sibling `00-platform` parts.

## 2. Workspace and crate map

| Layer | Crates | Responsibility |
| :--- | :--- | :--- |
| Foundation | `pg-config`, `pg-types`, `pg-crypto`, `pg-http`, `pg-mtls`, `pg-db`, `pg-redis`, `pg-objstore`, `pg-upstream`, `pg-edge` | Env/credentials, Money4/Decimal and JS-compatible types, Vault/canonicalisation/webhooks, request/error/security/route policy, rustls mTLS+CRL, sqlx pools/replicas/leader/schema gate, Redis cache/velocity/auth state/realtime, `pgos1` object vault and remote client, edge pools/path/header rules, edge client-IP/session-cookie/limits/SSE/OpenAPI |
| Auth domain | `pg-domain-auth` | Sessions (HS256/EdDSA), JWKS, refresh families, MFA, API tokens v1/v2, closed authority catalogue, execution plane, throttles |
| Flow/ledger domain | `pg-domain-flow`, `pg-domain-ledger`, `pg-flow-engine`, `pg-ledger`, `pg-guard` | Flow phases and transitions, ledger scenarios and money rules, the runtime engine (steps/transforms/cursors/egress/DB adapters), the sharded ledger poster/checkpoints/repair, the 22-stage attempt guard |
| Governance | `pg-domain-gov`, `pg-gov-exec` | Approvals, maker-checker, policy evaluation, 27 executable subject families |
| Communications/recon/academy | `pg-domain-comms`, `pg-domain-recon`, `pg-domain-academy` | Templates/tipping-off/SMS, camt.053/MT940 parsers, Academy exam/certificate rules |
| Egress | `pg-egress` | API consumer, pinged-DNS SSRF guard, token cache, multipart and merchant webhook transport |
| Workers | `pg-workers` | Worker runtime/leadership/health, outbox/inbox, ledger checkpoints/scaler, monitor checks, compliance, lifecycle, retention and webhooks |
| Product | `pg-report-engine`, `pg-spec-importer`, `pg-compliance`, `pg-office`, `pg-search` | Read-only report executor/compiler/transforms/verifier/transcripts/assets, Gateway AI spec import, XSD/XML and XLSX/DOCX authoring, 21 search providers |
| Provider policy | `pg-provider-policy` | Deployment × plane × provider-source/environment policy matrix, outbound destination classes and Ed25519 testing-server attestation helpers |
| Deploy | `pg-deploy-config`, `pg-deploy-plan` | Typed `pgctl.toml` including `testing_server`/`allow_official_sandbox_on_live`, env import, validation, mandatory Fake Rails/Sandbox plans, storage/backup/object-storage/systemd/Nginx/nftables plans |

| Binary | Role |
| :--- | :--- |
| `core-rs` | Private Live core (`:4000`) and Sandbox core (`:4005`), 672 routes, ledger, workers, reporting, object client |
| `admin-edge` | LAN-only admin BFF (`:4101`), contract validation, mTLS pool, sandbox proxy |
| `merchant-edge` | Merchant portal and external API (`:4102`), mTLS pools, uploads, sandbox mirror, POS SSE |
| `checkout-edge` | Public checkout (`:4103`), raw inbound, SSE, sandbox inspector |
| `fake-rails-rs` | Mandatory stateful Fake Rails emulator (`:4104`) with dedicated PostgreSQL 18 store in deploys/launchers (SQLite dev/test only), generated manifest runtime contract tables, provider auth/credentials, persisted HTTP idempotency, `/providers` aliases/docs endpoints, lifecycle FSM and migrations |
| `backup-daemon-rs` | Backup control/WAL plane (`:4090`), `pg-native` engine, drills |
| `object-storage-daemon-rs` | `pgos1` shared object vault (`:4095`) |
| `pgctl` | Declarative deploy engine: config, plan, provision, release, PKI, firewall, secrets, testing-server attestation, local/lab/stress, `sandbox sync` |
| `wal-fetch` | PostgreSQL `restore_command` helper for plaintext/`s3://` WAL |

The workspace pins the Rust 1.100.1 toolchain (`rust-toolchain.toml`) with a 1.97 MSRV, `ntex` 4.11, Tokio 1.54, `sqlx` 0.9, `rust_decimal`, `rustls`/`aws-lc-rs`, `chrono`, `serde`, `clap` and `mimalloc`. `deny.toml` is a CI gate.

## 3. HTTP architecture

### 3.1 Dispatcher and route policy

`core-rs` has one `ntex` app. `routes::mounted_routes()` declares every route once with a `Policy`: method, path template, channel (`admin`/`merchant`/`checkout`/`sandbox`/`internal`/`public`), auth (`none`/session/API token/either), authorities (OR semantics), merchant-scope rule, MFA rule, optional maker-checker subject, rate class, body rule, audit rule and a `ts_origin` provenance string.

The dispatcher (`bins/core-rs/src/app.rs`) runs:

1. Request-id validation/minting.
2. Body-limit selection.
3. Mounted-route lookup (an unknown path is a 404; every mounted route has a handler).
4. mTLS channel CN check for `/internal/*`.
5. Authentication, principal guard, MFA re-check, authority check and maker-checker hint.
6. Handler execution.
7. JSON error envelope with the request id as `reference`.
8. Request line and access-log row.

`routes-policy.json` is generated from the table and committed. `core-rs routes check` refuses a policy document that names an unknown route or omits a mounted one. `bins/core-rs/tests/inventory_parity.rs` additionally proves every mounted route exists in the committed historical inventory (with an explicit Evolution allow-list for the Rust-only additions).

### 3.2 Edge BFFs

The three edges are `ntex` servers with no database driver. They validate and translate the portal contract, then call core over a `pg-upstream` pool with a `reqwest`/rustls mTLS client:

- Least-in-flight selection with a round-robin tie-break; one half-open probe; ejection after three consecutive transport failures for five seconds; no URL repeated in one call.
- Safe-method retries only (or explicit opt-in); POSTs are not replayed after send.
- Response byte cap, total deadline, `x-pg-min-lsn` read-your-writes propagation, request-id/traceparent propagation and edge-owned header hygiene.
- Separate Live and Sandbox pools; no cross-plane fallback.
- `admin-edge` adds the LAN guard and advisory authority hints; `merchant-edge` adds the portal/external rate limits and app-scope checks; `checkout-edge` captures the raw inbound body before JSON parsing and mounts the payer SSE stream.

### 3.3 Errors and validation

`pg-http::ApiError` is the single error envelope: HTTP status, stable code, message, optional details and the request id as `reference`. Edge errors mirror core's codes where the contract is shared. PAN/CVV are rejected on the JSON request path (`400 PAN_NOT_ACCEPTED`), and error/log values pass the PAN redactor. The edges validate with their own schemas, but core re-validates every payload.

### 3.4 Health, readiness and metrics

Core `/health` reports queue, leader, worker health, release and commit. The optional loopback readiness listener (`PGCTL_READINESS_PORT`) reports the release for zero-downtime handoff. `METRICS_BIND` starts a loopback Prometheus listener; see `04-observability.md`.

## 4. Data and money architecture

### 4.1 PostgreSQL 18 and sqlx

- `pg-db` parses the URL, opens bounded `sqlx` pools, opens read replicas with lag-aware routing, validates the schema gate `[N-1, N]`, checks the execution plane and provides the leader-election connection.
- Migrations are `backend-rs/db/migrations/*/migration.sql`, checksummed in `migrations.sha256` and applied by the checksummed migration runner in `bins/core-rs/src/migrate` (compatible with the historical migration layout). `migrate status|rehearse|lint|deploy|resolve|reset` are the operator commands. The audit and log histories are separate.
- Schema 54 has 83 migrations. `core-rs schema check-sql-objects --strict` fingerprints the SQL-only objects (triggers, filtered indexes, constraints) against the reviewed allow-list; `schema snapshot` and `schema codegen` keep the snapshot and Rust types current. Fake Rails maintains a separate PostgreSQL schema v4 (`migrations/postgres/0001_init.sql` through `0004_portal_security_lifecycle.sql`) in its own dedicated database.
- `README.md`/`schema-snapshot.sql` are the introspection source for the generated schema catalogue used by the report engine.

### 4.2 Money

Money is `rust_decimal::Decimal` and PostgreSQL `NUMERIC(18,4)`. The `pg-types` Money4 helpers reproduce the historical rounding, Decimal.js-compatible arithmetic and JS JSON/date/id ordering, and are covered by golden vectors. No monetary value is a float. Currency is explicit on the ledger context, wallet, attempt snapshot and settlement path; `LEDGER_STRICT_CONTEXT` makes a missing currency fail instead of silently choosing the first one.

### 4.3 Ledger

`pg-ledger` implements the double-entry poster:

- One transaction per entry with a balanced-lines assertion and a `journal_entry_balanced` deferrable trigger in PostgreSQL.
- Sharded GL accounts: the poster reserves the shard sequence before inserting lines, so commit order equals sequence order and the sequence is gapless.
- Per-shard checkpoints prove parity between the journal and the shard projection; a persistently failing PARITY shard is repaired by recomputing the projection from the immutable journal (RECOMPUTE) or re-baselining a damaged sequence, never by posting an adjustment.
- The shard scaler widens hot accounts by policy; `LEDGER_SHARD_SCALER_DRY_RUN` observes without widening.
- `lockShardsFor` pre-locks in the global `(account, shard)` order; wallet debits take a transaction advisory lock before any shard row, preventing cash-out/confirmation deadlocks.
- Outbox and audit rows are written in the same transaction.

### 4.4 Object storage

`pg-objstore` seals objects as `pgos1` envelopes with a DEK wrapped by the vault KEK. `core-rs` uses `RemoteMtlsBlobStore` when `OBJECT_STORAGE_DAEMON_URL` is set; a production/multi-node core without a daemon is refused. `object-storage-daemon-rs` serves the six `/v1/*` routes and `fsck` over mTLS with CN/SAN allow-lists. The control plane (`storage_objects`, locks, access log) lives in core; the daemon holds ciphertext only.

## 5. Domain coverage

- **Checkout money path:** initiate/confirm/resend/cancel/client-event/return/inbound/sandbox, the 22-stage guard (form, screening, AML, velocity, caps, link/wallet/application state), the flow engine with the declarative phases (`INITIATE`, `SUBMIT`, `VERIFY`, `POLL`, `CAPTURE`, `SETTLEMENT_FETCH`, `CANCEL`), 39 transforms, pinned-DNS egress, trusted-success facts and `FinalizeUnit` atomic finalization.
- **Governance:** maker-checker approvals with 27 executable subjects across commerce, finance, AML, reporting, storage legal hold, gateway/POS and Evolution config/flags/cash-outs; a policy evaluator with domain checker roles.
- **Compliance:** KYB scanning (ClamAV `clamd`/EICAR/none), beneficial owners, screening, AML monitoring, STR drafting, declarative regulatory reporting (XML/XLSX/DOCX) with provisional-schema filing gates, filing adapters and incidents.
- **Reporting:** the dynamic report engine (spec validation, query safety/EXPLAIN layers, read-only executor, transforms, PII masking, chrome, transcripts, assets, admin/merchant Studio, signed asset URLs) and merchant report policies.
- **Communication:** the email-primary/SMS-critical channel policy, SMTP and signed SMS webhook transport, notification templates, outbox notification worker, operator template overrides and tipping-off validation.
- **Search and cases:** 21 global-search providers, type-aware operator cases with append-only events/links and source-clear resolution, route health/circuit breaker and the platform monitor.
- **Sandbox and providers:** a mandatory second core process/database with the database fence, `sbx_`/`pg_test_` plane binding, 67 sandbox routes, Studio UI, Evolution reference sync, explicit provider classification (`provider_source`/`provider_environment`) and policy triggers/snapshots, provider-aware flow/egress and provider-contract manifests for 20 emulator families. See `05-sandbox-execution-plane.md`.
- **Fake Rails and backups:** the mandatory stateful Fake Rails emulator (dedicated PostgreSQL 18 store via `sql_compat`; SQLite dev/test only, 20 provider contracts with generated runtime enforcement, provider credential auth, lifecycle FSM, chaos, accounts/clearing/statements, SDK/hosted pages, control plane, field-aware body redaction) and the backup daemon (`pg-native` full/delta/WAL, S3/SSH/rclone repositories, `pg_receivewal`, object-storage/KEK escrow, restore drills and a live PostgreSQL 18 PITR lab).

## 6. Workers and automation

`pg-workers` provides the runtime and the worker set. The core binary registers the production workers after the listener is bound:

- **Base/platform:** OutboxRelay, AuditShipper, ExpirySweeper, Poll, InboundInbox, LedgerInvariant, LedgerCheckpoint, LedgerShardScaler, JoinRequestExpiry, Retention, JournalPartition, ExpiryHousekeeping, StatementSchedule, ConsistencyAudit, ObjectStorageMaintenance, GatewayHealth, PlatformMonitor.
- **Compliance:** PeriodicScreening, KybExpiry, KybScan, RegulatoryReport, AuditChainAnchor, CommissionNetting, AmlMonitoring.
- **Lifecycle:** OutboxNotification, BackgroundJob, ExpiryNotice, Deadline, MerchantWebhook.

Non-singletons claim rows with `SKIP LOCKED` and leases. Singletons hold a PostgreSQL session advisory lock over `LEADER_ELECTION_DATABASE_URL`, re-prove the backend/lock ownership on every tick and fail closed. The runtime exposes per-worker health, processed/backlog counters and consecutive failures; `worker_controls` can change interval/batch/concurrency/dry-run/pause at runtime (money-critical workers require maker-checker).

## 7. Deploy and operations

`pgctl` is the deploy engine:

- `config import|validate|schema` for the typed TOML (importable from the legacy `deploy.env` key set).
- `plan` renders the desired state; `provision plan|apply` converges PostgreSQL/PgBouncer/Redis/audit/log/ClamAV/MinIO/backup/object storage/Nginx/observability with idempotency markers, credential injection and no secret in a plan or argv.
- `release build|sign|verify` and `deploy|rollback|watch|service|push|route-table|workers` manage signed releases and the SO_REUSEPORT/readiness handoff.
- `pki` issues, renews, revokes and verifies the internal CA and leaves (ECDSA); `secrets` is an age v1 encrypted store; `firewall` renders/applies nftables.
- `local up|down|status|smoke` runs the development stack; `lab` and `stress` are the multi-machine test harnesses; `sandbox sync` performs the Live→Sandbox reference merge.

`wal-fetch` is the standalone plaintext/`s3://` WAL fetcher. The backup daemon replays its encrypted `pg-native` repository through its own `wal-fetch` subcommand; the two argument lists are not interchangeable.

## 8. Verification

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo build --release --workspace`.
- `cargo nextest run --workspace --no-fail-fast` with `DATABASE_URL`/`AUDIT_DATABASE_URL`/`LOG_DATABASE_URL`/`STORAGE_TEST_REDIS_URL`; `REQUIRE_DB_TESTS=1` fails instead of skipping when the services are missing. Finalization: 5,301 passed / 3 skipped / 0 failed across 133 binaries, plus 18 doc tests.
- `core-rs migrate lint` (82 migrations), `core-rs routes check` (672), `core-rs schema check-sql-objects --strict` (544/0/0), `schema snapshot --check`, `schema codegen --check`. Audit-closure integrated run (2026-12-17): fresh PG18.7 + Redis workspace tests green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored), `fake-rails-rs` PostgreSQL 12 + conformance 11 + HTTP 46, deploy crates 121/289+3/7/546+4.
- `bun scripts/provider-contracts/build.ts --check` validates the 20 provider manifests, runtime descriptor/blueprint coverage and generated `docs/providers/**` (manuals, OpenAPI 3.1, AsyncAPI 3.0).
- `sha256sum -c backend-rs/tests/golden-vectors/MANIFEST.sha256` (55 files) pins FNV, Vault, Vault v2, webhooks, canonicalisation, Money4, JS key order/dates, `pgos1`, PGBKv2, sessions, API tokens, MFA, audit hashes, cursors, transforms, screening, templates, Redis messages, flow transitions, outbox payloads and the report/chrome transcript snapshots with their migration prompts.
- The live-shadow parity run in `backend-rs/tools/live` exercises release binaries against a scratch PostgreSQL 18 + Redis; the historical page-level parity report is in `backend-rs/PARITY.md`.
- `bun scripts/project-design/build.ts --check`, `git diff --check`.

## 9. Documented deviations and operational follow-ups

- **Server-side PDF.** `SERVER_PDF` remains an explicit `501 SERVER_PDF_NOT_CONFIGURED` request mode; reports render client-side with Paged.js. The report executor/Studio routes are implemented.
- **Sandbox session continuity.** The Live→Sandbox session mirror is implemented (fail-closed MFA requirement from the token, preserves the maker flag); a mirrored user is still not re-checked against the Live row after creation/refresh.
- **Provider redesign residuals.** Fake Rails dedicated PostgreSQL store, manifest-generated runtime contract tables, 20-family Sandbox provider seed with independent Vault-sealed credentials, per-plane object-vault/backup isolation (schema 52 migration 81), authoritative Live introspection/Sandbox mirror and deploy provisioning/strict verification are implemented and the integrated fresh-PG workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored). Truthful residuals: external official-provider sandbox/attested testing-server live certification is `BLOCKED_EXTERNAL`; no live multi-host deploy, two-host vault/backup drill or automated live-stack browser journey is recorded; pre-schema-52 vaults require documented manual rebuild/copy; admin/merchant cookie mode validates the session-bound `x-pg-csrf` token and edge limiters use shared Redis windows when configured; Fake Rails portal row-level merchant filtering and session pruning are implemented and tested; unavailable XLSX statement parsing remains open (UI/API reject it); the Round 4 live four-portal Playwright matrix passed.
- **Multi-host evidence.** Host plans, PKI, firewalls, provisioners, releases, readiness handoff, `pgctl lab` and `pgctl stress` are implemented and unit-tested; a production-shaped multi-host run, rolling failover and the two-host object-storage/restore drill are not recorded.
- **Backup engines.** `pg-native` has run full/delta/drill cycles in a live lab; WAL-G and Barman are compiled, typed options that have never run live.
- **Hardware keys.** The `KeyProvider` trait is ready for PKCS#11/cloud KMS, but only the local credential provider ships. `pgctl ops vault-rewrap` is a dry-run stub; v1 ciphertext remains readable, and Vault v2 writes are opt-in.
- **PII blind indexes and tenant RLS.** The schema columns/policies and helpers exist; not every write path fills a blind index, and RLS is defense-in-depth until a transaction opts into `UowOptions::with_tenant`.

## 10. Source references

- `design/14-rust-port/porting_to_ntex_rust.md` — the master plan and contract set.
- `design/14-rust-port/{01..09}_*.md` — inventory, contracts, target architecture, database v2, security v2, features, deploy engine v2, verification/cutover and the task catalogue.
- `design/14-rust-port/10_retiring_typescript_backend.md` — the retirement runbook and gates.
- `design/15-system-finalization/{00,01}_*.md` — the final closure plan and residual execution list.

## 11. Change history

- 2026-11-28: P0/P1 foundation, golden vectors and the object-storage daemon.
- 2026-11-29: edges, complete route surface, money path, workers, report executor, seeds and migrator.
- 2026-11-30: monitor/credential/refund ports, CRL/reload, age secrets and the live-shadow harness.
- 2026-12-01: TypeScript backend retirement (R0-R8), schema 46→48 Evolution, 5,107-test re-baseline.
- 2026-12-17: Provider identity and plane policy (schema 51, `pg-provider-policy`, testing-server Ed25519 attestation, mandatory Fake Rails/Sandbox deploy validation/planning, provider-aware flow/API/edge/UI, 20 provider contract manifests and generated docs), Fake Rails provider auth/credentials/lifecycle/plane namespace.
- 2026-12-17 (audit closure): schema 53 / 82 migrations (per-plane object-storage isolation), Fake Rails PG store + manifest-generated runtime contracts, all-20 Sandbox seed with independent Vault-sealed credentials, worker/auth/egress/inbound remediation, per-plane vault/backup isolation; workspace green on fresh PG18 + Redis (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored); external certification `BLOCKED_EXTERNAL`, live multi-host deploy/browser residuals recorded.
- 2026-12-02: F1-F5 system finalization, 653 routes, 59 migrations, Evolution HTTP/BFF/UI wiring and the final 5,301-test gate.
