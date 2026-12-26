---
id: platform.overview
title: Platform Overview
status: implemented
confidence: high
last_verified: 2026-12-18
verified_against: round3-remediation-2026-12-18
code:
  - backend-rs/Cargo.toml
  - backend-rs/bins/core-rs/src/**
  - backend-rs/bins/core-rs/src/routes/**
  - backend-rs/bins/admin-edge/src/**
  - backend-rs/bins/merchant-edge/src/**
  - backend-rs/bins/checkout-edge/src/**
  - backend-rs/crates/pg-http/src/**
  - backend-rs/crates/pg-db/src/**
  - backend-rs/crates/pg-workers/src/**
  - backend-rs/bins/fake-rails-rs/src/**
  - backend-rs/bins/pgctl/src/**
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/db/migrations/20261217090000_provider_identity_and_plane_policy
  - backend-rs/db/migrations/20261217120000_object_storage_plane_isolation
  - provider-contracts/**
  - scripts/provider-contracts/build.ts
  - scripts/provider-contracts/runtime.ts
  - backend-rs/bins/fake-rails-rs/src/sql_compat.rs
  - backend-rs/bins/fake-rails-rs/src/contracts.rs
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/bins/pgctl/src/attestation.rs
  - packages/ui/src/lib/providerIdentity.ts
  - packages/ui/src/data/PgProviderIdentity.tsx
  - admin-front/package.json
  - merchant-front/package.json
  - checkout-front/package.json
  - packages/ui/package.json
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#1-executive-summary-and-architectural-vision
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#2-zero-trust-7-service-split-architecture-mtls--reverse-proxy-topology
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#1-executive-summary-and-architectural-vision
  - design/90-archive/superseded-architecture/Dynamic-Payment-Gateway-Management-Design-v2.md#1-summary
  - design/90-archive/delivery-logs/opencode_technical_delivery_design.md#28-delivery-run-4--postgresql-18-storage-engine-backups-and-horizontal-scaling
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#1-flexible-1n-compute--storage-topology-model-same-server-vs-fully-distributed
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#1-executive-summary--architectural-philosophy
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - backend-rs/bins/core-rs/tests/**
  - backend-rs/crates/pg-guard/tests/**
  - backend-rs/crates/pg-ledger/tests/live_pg.rs
  - backend-rs/crates/pg-flow-engine/tests/**
  - backend-rs/crates/pg-workers/tests/**
  - backend-rs/bins/admin-edge/src/**
  - backend-rs/bins/merchant-edge/tests/**
  - backend-rs/bins/checkout-edge/tests/**
  - backend-rs/bins/pgctl/src/**
  - backend-rs/crates/pg-deploy-plan/tests/**
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/crates/pg-deploy-config/src/policy.rs
  - backend-rs/bins/pgctl/src/attestation.rs
  - packages/ui/test/provider-identity.test.tsx
  - tests/unit/sandbox-provider-ui.test.ts
  - tests/unit/provider-contracts.test.ts
gaps:
  - A production-shaped multi-host deployment, rolling failover and a two-host backup/object-storage restore drill have not been recorded; single-host live runs and single-host restore drills are.
  - The Voucher Provider Management System and its Smart AI half remain design-only in `09-future-and-unimplemented/`.
  - Server-side PDF generation remains the retained `501 SERVER_PDF_NOT_CONFIGURED` request mode; reports render client-side with Paged.js.
  - WAL-G and Barman are retained as explicit backup engines but have never run in a live lab; `pg-native` is the default.
  - The object vault is a single mTLS daemon node serving physically plane-scoped `live/`/`sandbox/` roots with `pgos2` plane AAD, per-plane KEK keyrings and distinct Live/Sandbox client certificates, per-plane backup manifests/escrow and restore drills (migration 81, schema 52; migration 82 schema 53 tolerance); parity/escrow exist but the daemon itself has no intra-cluster replication, pre-schema-52 vaults need the documented rebuild/copy, and a live two-host vault/backup drill is unrecorded.
  - Fake Rails is mandatory infrastructure and runs on its dedicated PostgreSQL 18 store in deploys/launchers (`sql_compat`, `migrations/postgres/0001_init.sql` through `0005_credential_schemes.sql` (schema v5), bounded writer/read pools with row locks and queue bound, 13 real-PG store tests + 1 portal/session PG test; SQLite is dev/test embedded only and refused by production validation) with manifest-generated runtime contract tables (`contracts.rs`/`contracts_data.rs`, 20 manifests, HTTP conformance 12 pass). Sandbox emulated provider seeding runs `seed sandbox-providers` for all 20 families with independent Vault-sealed credentials; a single-host three-guest fresh deploy of the full stage is recorded in Round 4, while a live multi-host fresh deploy remains unrecorded.
  - Official-provider sandbox execution, attested testing-server live external certification and multi-host Sandbox/Fake Rails deployment are `BLOCKED_EXTERNAL`/unrecorded; pre-schema-52 vault on-disk migration is a documented manual maintenance procedure and a live two-host vault drill is not recorded. Fake Rails runs a bounded PostgreSQL writer/read pool with row locks, bounded ntex request-path blocking pool, atomic auto-approval/webhook claim leases and a passing Round 4 reference benchmark suite (6 paired C=64 trials 666–675 journeys/s plus one 2,551 journeys/s burst, max p99 150.72 ms, 0 errors; 31-min C=64 sustained soak 2,452.94 journeys/s, p99 31.50 ms, 0 errors/deadlocks, 4,451,316 exact captures, peak RSS 302 MiB, threads 108–127; mixed soak in `testing.benchmarks`). Guide/Academy/Companion/merchant guide/UAT content and the Fake Rails portal were updated: the portal has 26 unit tests, 28 mocked Playwright pass and a local live-backend smoke with revocable cookie/CSRF sessions, multi-user roles, logout and durable lockout, while portal row scoping/session pruning is implemented and the Round 4 real-backend four-portal Playwright matrix passed.
---

# Platform Overview

## 1. Purpose and scope

The repository is a multi-rail payment gateway and payment-links platform written in Rust on `ntex` + `sqlx` with Vue 3.6 Vapor portals. One private core binary (`core-rs`) owns PostgreSQL 18, the encryption keys, the double-entry ledger, the workers and outbound gateway execution. Three mutually-authenticated edge BFFs (`admin-edge`, `merchant-edge`, `checkout-edge`) serve the admin, merchant and payer surfaces.

This part owns the product-level map: the workspaces and binaries, the service topology including the mandatory parallel Sandbox plane and Fake Rails emulator, the provider-identity model, the implemented versus unimplemented capabilities, the non-negotiable invariants and the lineage from the historical design corpus. Detailed contracts live in the owning parts; the Rust architecture is summarized in `06-rust-ntex-port.md`.

The primary users are:

- Platform operators in the admin portal: onboarding, KYB, AML, approvals, gateways/rails/routes, reconciliation, finance, disputes, reporting, object storage and backups.
- Merchants and merchant staff in the merchant portal and through the external `pg_live_` server API: onboarding, wallets, applications, links, POS, payments, disputes, cash-outs, tokens, webhooks and report Studio.
- Anonymous payers on the hosted checkout: link resolution, rail selection, OTP/redirect/embedded/QR/push flows and status polling.
- Internal edge services, which are not human users but callers whose identity is a client-certificate common name.

## 2. Design intent (extracted and synthesized from ./design)

The historical corpus describes a national payment switch for the Libyan market with a first-party wallet rail plus direct and aggregator integrations. The product is not a redirect wrapper: the customer is in the loop, confirmations arrive late or twice, through a browser or a statement, and money may settle days after the attempt. The design therefore adds a declarative flow engine, an attempt state machine, a trusted-confirmation layer and an ownership-aware double-entry ledger.

The stable design intent, corrected where the code has moved on, is:

1. **Four catalog layers.** A `Gateway` is one technical integration. A `CredentialSet` is whose account and secrets are used, per environment, with ownership and settlement target. A `Rail` is what the customer sees. A `Route` binds a rail to a gateway through a credential set with priority, cost, limits, health and scope.
2. **Two independent axes.** Collection mode is what the customer does (`OTP_PULL`, `REDIRECT`, `EMBEDDED`, `PUSH_APPROVAL`, `QR_DISPLAY`, `PAY_CODE`, `DEEP_LINK`, `MANUAL`, `HYBRID`). Confirmation channel is how the platform learns the result (sync response, webhook, inquiry/poll, return URL, browser callback, statement, operator confirmation).
3. **Zero-trust split.** `core-rs` is the only service with database credentials, the KMS master key, ledger authority and outbound gateway execution. The edges have no database driver or credentials and call core only over mutual TLS.
4. **Declarative engine plus escape hatch.** The engine supports a closed transform library, declarative phases (`INITIATE`, `SUBMIT`, `VERIFY`, `POLL`, `CAPTURE`, `SETTLEMENT_FETCH`, `CANCEL` and the flow-specific phases) and native adapters that still go through the same attempt state machine, inbox, verifier and ledger poster.
5. **Nothing browser-side is trusted.** Widget callbacks and return URLs are hints that trigger a server inquiry; money is posted only after the trusted-success facts match.
6. **Immutable configuration.** Gateway versions are snapshots; an attempt pins its gateway version, route, credential set, wallet snapshot and commission profile at creation.
7. **Uncertain outcomes become `UNKNOWN`.** A timeout, reset, 5xx or extraction failure on a money-moving step is not retried blindly.
8. **Ownership-aware ledger.** Platform-held settlement uses gateway clearing accounts; merchant-direct settlement books commission only; internal rails clear through treasury.
9. **Governance and compliance.** Maker-checker, KYB, beneficial-owner screening, AML rules/cases, confidential AML access, disputes, adjustments, cash-outs, reconciliation and regulatory reporting are part of the product.
10. **Operational safety.** Durable workers, a webhook inbox, statement reconciliation, backups/PITR drills, metrics and horizontal deployment are part of the architecture.

The target scale stated in the historical design is a national switch with tens to hundreds of millions of records, `1..N` compute nodes per tier, `0..N` PostgreSQL streaming replicas, PgBouncer in transaction mode, Redis for cache/velocity, dedicated audit and log databases, and 5 to 30+ dedicated hosts. The code supports the node arrays and storage ports; no production-shaped multi-host run is recorded in the repository.

### Design lineage

- `design/90-archive/superseded-architecture/Dynamic-Payment-Gateway-Management-Design-v2.md` introduced the four catalog layers, the two axes, the declarative engine, the ownership-aware ledger and the `UNKNOWN` rule.
- `design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md` restored the operational/compliance program: roles, four-eyes matrix, onboarding/KYB, AML, disputes, ledger-derived reporting and the 140-case catalog.
- `design/01-platform-architecture/payment_gateway_final_design-v5.md` is the consolidated multi-service narrative. It is authoritative for intent but stale on counts and some runtime behavior; this part set corrects those.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` and `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` are the storage/backup/scaling and deployment intent.
- The historical Rust port plan documents were removed in the 2026-12-23 R8 cleanup (the Rust port is implemented and documented in `06-rust-ntex-port.md`); `design/15-system-finalization/**` records the final F1-F5 closure.
- `design/**` remains historical/reference only. Canonical current behavior is `project-design/parts/**` and the code.

## 3. As-built architecture

The repository contains the Rust backend workspace, four Vue portals, the shared design system, the provider-contract manifests/manuals, the test suites, the offline Companion and the UAT Studio.

| Workspace | Runtime | Role | Evidence |
| :--- | :--- | :--- | :--- |
| `backend-rs/` | Rust 1.100 toolchain (1.97 MSRV), `ntex` 4, `sqlx`, Tokio | Nine binaries and 31 library crates (including `pg-provider-policy`): core, three edges, Fake Rails, backup daemon, object-storage daemon, `pgctl`, `wal-fetch` | `backend-rs/Cargo.toml`, `backend-rs/bins/**`, `backend-rs/crates/**` |
| `backend-rs/bins/core-rs` | Rust/ntex | Private Live core on `:4000` and Sandbox core on `:4005`; PostgreSQL owner, ledger, guards, workers, reporting, object storage client | `backend-rs/bins/core-rs/src/**` |
| `backend-rs/bins/admin-edge` | Rust/ntex | LAN-only admin BFF on `:4101`; contract validation and mTLS forwarding | `backend-rs/bins/admin-edge/src/**` |
| `backend-rs/bins/merchant-edge` | Rust/ntex | Public merchant portal and external API on `:4102` | `backend-rs/bins/merchant-edge/src/**` |
| `backend-rs/bins/checkout-edge` | Rust/ntex | Public checkout, SSE and raw webhook intake on `:4103` | `backend-rs/bins/checkout-edge/src/**` |
| `backend-rs/bins/fake-rails-rs` | Rust/ntex + PostgreSQL 18 (dedicated store; SQLite embedded dev/test only) | Mandatory stateful rail emulator on `:4104` with manifest-generated provider contracts/auth/credentials, lifecycle FSM, migrations, plane namespace and rebuilt tester portal | `backend-rs/bins/fake-rails-rs/src/**` |
| `backend-rs/bins/backup-daemon-rs` | Rust/ntex | mTLS backup control plane and WAL plane on `:4090` | `backend-rs/bins/backup-daemon-rs/src/**` |
| `backend-rs/bins/object-storage-daemon-rs` | Rust/ntex | Shared `pgos1` object vault on `:4095` | `backend-rs/bins/object-storage-daemon-rs/src/**` |
| `backend-rs/bins/pgctl` | Rust | Declarative deploy engine: config, plan, provision, release, PKI, firewall, secrets, local/lab/stress, Sandbox sync | `backend-rs/bins/pgctl/src/**` |
| `backend-rs/bins/wal-fetch` | Rust | PostgreSQL `restore_command` helper for plaintext or `s3://` WAL archives | `backend-rs/bins/wal-fetch/src/**` |
| `admin-front/` | Vue 3.6 Vapor + TSX + `@pg/ui` | LAN admin back office SPA | `admin-front/package.json`, `admin-front/src/**` |
| `merchant-front/` | Vue 3.6 Vapor + TSX + `@pg/ui` | Merchant portal SPA | `merchant-front/package.json`, `merchant-front/src/**` |
| `checkout-front/` | Vue 3.6 Vapor + TSX + `@pg/ui` | Hosted payer checkout SPA | `checkout-front/package.json`, `checkout-front/src/**` |
| `fake-rails-front/` | Vue 3.6 Vapor + TSX + `@pg/ui` | Fake Rails tester portal (mandatory tier; rebuilt on `@pg/ui` with provider docs, credentials/personas, accounts/clearing, scenarios, webhooks, diagnostics, help and EN/AR + theme controls) | `fake-rails-front/package.json` |
| `provider-contracts/` | JSON manifests + Bun generator | 20 versioned provider manifests with generated `docs/providers/**` manuals, OpenAPI 3.1 and AsyncAPI 3.0 | `provider-contracts/**`, `scripts/provider-contracts/**` |
| `packages/ui/` | Vue 3.6 Vapor | Shared `@pg/ui` tokens, primitives, table family and UI audit | `packages/ui/**` |
| `tests/` | Playwright + Vitest | Cross-workspace, mocked-API and live-stack journeys | `tests/**` |
| `companion-app/` | Capacitor + Vue | Offline Guide + Academy companion with a signed APK build | `companion-app/**` |
| `uat-studio/` | Bun + SPA | The Part Wall UAT Studio — 42-screen tutorial wall, 40 read-only verifiers and 3-action Data Lab on loopback SQLite | `uat-studio/**` |
| `scripts/` | Bun/shell | Local launch, exhaustive suite, benchmarks and design gates | `scripts/**` |

The topology is `core-rs`, the three edge binaries, the three portals and the mandatory Fake Rails service/portal plus the Sandbox core. The Sandbox core is a second `core-rs` process with its own database, not a separate codebase; Fake Rails is mandatory in every deployment environment and is reachable from the Sandbox plane (and from an attested testing-server Live plane through the normal provider configuration).

Current implementation facts:

- The Rust workspace has **31 library crates and nine binaries** (`core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `backup-daemon-rs`, `object-storage-daemon-rs`, `pgctl`, `wal-fetch`; `pg-provider-policy` is the shared policy crate).
- `core-rs` mounts **672 routes** from one policy table: admin 456, merchant 126, sandbox 67, checkout 20 and internal 3. `core-rs routes check` fails when a handler exists without a policy or a policy without a handler.
- PostgreSQL 18 is the only database. The schema is **version 54** with **83 core migrations**, 158 models and 133 enums under `backend-rs/db/migrations`; `core-rs migrate deploy|status|rehearse|lint` is the migration tool. A separate audit history and log history are applied by the same binary. Schema 51 (`20261217090000_provider_identity_and_plane_policy` + `20261217091000_provider_identity_indexes`) adds explicit provider source/environment classification, immutable classification triggers, attempt/wire-log/route snapshots, channel execution-plane binding, owner-maintained `system_execution_plane` and unconditional plane fences; schema 52 (`20261217120000_object_storage_plane_isolation`) adds per-plane object-storage columns, fence triggers and GC claim recovery; schema 53 (`20261217130000_crypto_profile_tolerance_seconds`) persists `crypto_profiles.tolerance_seconds` (default 300, 0–86400); schema 54 (`20261218100000_sandbox_refund_operations`) adds durable Sandbox refund intent/provider-evidence/reconciliation columns and concurrent unique/recovery indexes on `adjustments`.
- The product scope implemented in code includes:
  - Payment links with single-use and multi-use slots, link cancellation, visible rails and fee breakdowns.
  - A universal rail engine with the declarative phases, 39 transforms, crypto profiles, a scoped SSRF guard and spec importer.
  - A double-entry ledger with sharded GL accounts, sequenced per-shard checkpoints, automatic parity repair and a hot-account shard scaler.
  - Merchant onboarding, KYB scanning, beneficial owners, screening, AML rules/cases, STR drafting, declarative regulatory reporting (XML/XLSX/DOCX), disputes, adjustments, cash-outs and reconciliation including `camt.053`/MT940 parsing.
  - Admin and merchant authentication with email/SMS codes, optional MFA, session JWTs (HS256 or Ed25519), refresh-token families and `pg_live_`/`pg_test_` API tokens.
  - Maker-checker approvals with **27 executable subject families** in `pg-gov-exec`.
  - Background workers for outbox/relay, inbox, expiry, polling, ledger invariants/checkpoints/scaler, platform monitoring, journal partitions, statements, consistency, retention, KYB, screening, regulatory reporting, merchant webhooks, deadlines and communication.
  - The shared object vault: `storage_objects`, `pgos1` envelopes, quarantine/AV, retention, legal hold, KEK rotation and backup escrow.
  - The dynamic report engine and Report Studio, including merchant-owned reports and signed asset URLs.
  - Global search (21 providers), route health/circuit breaker, type-aware operator cases, provider identity/policy classification and the mandatory parallel Sandbox plane.
  - The Part Wall UAT Studio (`parts/08-testing/06-story-uat-studio.md`): loopback Bun server, 42 authored screens, 40 read-only verifiers and a 3-action Data Lab.
  - Provider contracts (`provider-contracts/<provider>/v1/manifest.json`), generated manuals/OpenAPI 3.1/AsyncAPI 3.0 under `docs/providers/**` (20 families) and testing-server Ed25519 attestation.
  - The `pgctl` deploy engine with typed TOML config, provisioning, releases, PKI, firewall, secrets, local/lab/stress tools and `pgctl sandbox sync`; Fake Rails and Sandbox are mandatory and production Fake Rails hardening is validated.
  - Loopback Prometheus metrics, `tracing` logs, `gateway_wire_logs`, a worker health registry, queue health and daily audit-chain anchors.
  - Release-identity verification (`APP_RELEASE`/`APP_COMMIT`) in every service health payload.

The product scope intentionally not implemented is listed in section 7 and in `project-design/appendices/stale-claims-register.md`.

## 4. Contracts and invariants

The platform-level non-negotiables are:

1. **PostgreSQL 18 is the only runtime database.** `sqlx` talks PostgreSQL only; the deploy provisioner installs PGDG PostgreSQL 18; MySQL and MariaDB are absent from the tree.
2. **Money is decimal.** Runtime money uses `rust_decimal::Decimal` and PostgreSQL `NUMERIC(18,4)`; floating point is not used for money, and the transform library rejects lossy numeric conversions on monetary outputs.
3. **Database exclusivity.** Only `core-rs` holds `DATABASE_URL`, `DATABASE_REPLICA_URLS`, `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL`, `REDIS_URL` and `KMS_MASTER_KEY`. Edge manifests and env schemas contain none of them; their only upstream is `CORE_BACK_URL(S)` and the separate Sandbox pool.
4. **mTLS and channel identity.** `core-rs` requires a client certificate signed by the internal CA and binds each internal namespace to one common name: `/internal/admin/*` only `admin-back`, `/internal/merchant/*` only `merchant-back`, `/internal/checkout/*` only `checkout-back`; `/internal/sandbox/*` accepts `merchant-back` or `admin-back`. The names are wire identifiers preserved from the retired TypeScript services, not process names.
5. **Authorities are enforced by core.** Edge checks are advisory. `core-rs` re-authenticates the bearer credential, re-reads the user/merchant/authority state from the database, re-checks MFA where required and re-validates the payload.
6. **Maker-checker is server-side.** The approval routes and `pg-gov-exec` require a human checker, a domain checker role, and checker ≠ maker; the database also has a check constraint and a trigger on `approval_requests`.
7. **Atomic critical writes.** The ledger, outbox and audit outbox are written in one transaction on the critical path; the unit-of-work owns the commit LSN, and the shard sequence is reserved before the lines are inserted so commit order equals sequence order.
8. **Secrets and confidential data never reach logs.** Vault redaction covers sensitive field names, literal decrypted secrets, Luhn-valid PANs and PII keys; the PAN/CVV guard rejects card data on the JSON request path.
9. **Object storage is the only evidence store.** KYB documents, reconciliation files, dispute/AML evidence, report bundles and regulatory outputs are `pgos1` objects referenced by `storage_object_id`; no route stores file bytes in a database column.
10. **Bilingual catalogues stay in sync.** User-facing text is maintained in English and Arabic.
11. **Release identity is deploy-controlled.** `pgctl` injects `APP_RELEASE`/`APP_COMMIT` into every service; `/health` reports them and the deploy verification requires the expected release. Admin UI visibility flags remain source/build defaults (see `03-runtime-and-config.md`).

## 5. Data / API / config / deployment surface

The platform surface is split by trust boundary:

- **Human frontends:** `admin-front` calls `admin-edge`; `merchant-front` calls `merchant-edge`; `checkout-front` calls `checkout-edge`. None calls core directly.
- **Edge HTTP surfaces:** admin `/api/v1/admin/*`; merchant `/api/v1/merchant/*` and `/api/v1/external/*`; checkout `/api/v1/pay/*`, `/api/v1/return/*` and `/api/v1/inbound/*`.
- **Core internal surfaces:** `/internal/admin/*`, `/internal/merchant/*`, `/internal/checkout/*`, `/internal/sandbox/*`, `/internal/auth/*`, plus `GET /health`.
- **Core data surfaces:** PostgreSQL primary and replicas, optional PgBouncer, Redis, `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL`, the object vault and the backup daemon.
- **Deployment surface:** a typed `pgctl.toml` document (importable from the legacy `deploy.env` key set), with compute node arrays, PostgreSQL primary/replicas/PgBouncer, Redis nodes, audit/log nodes, backup node, object-storage node, Sandbox node, mTLS PKI, firewall and Nginx/service units.

The request paths are:

- Payer: browser -> `checkout-front` -> public TLS -> `checkout-edge` -> mTLS -> `core-rs` `/internal/checkout/*` -> PostgreSQL and, for payment execution, an external gateway through `pg-egress`.
- Merchant portal: browser -> `merchant-front` -> public TLS -> `merchant-edge` -> mTLS -> `core-rs` `/internal/merchant/*`.
- External merchant server: HTTPS + `Authorization: Bearer pg_live_...` -> `merchant-edge` `/api/v1/external/*` -> mTLS -> `core-rs` `/internal/merchant/external/*`; core checks the token hash/HMAC, revocation, plane, expiry and optional CIDR allowlist.
- Admin: LAN browser -> LAN-only nginx `:8443` -> `admin-edge` `:4101` -> mTLS -> `core-rs` `/internal/admin/*`.
- Gateway callback: gateway -> public `checkout-edge` `/api/v1/inbound/{gateway}/{env}/{pathToken}` with the raw body -> mTLS -> `core-rs` `/internal/checkout/inbound/...`; core verifies the signature and dedupes before enqueuing.
- Return URL: payer browser -> `checkout-edge` `/api/v1/return/{attemptToken}` -> core inquiry -> status redirect.
- Backups: admin UI -> admin edge `/api/v1/admin/system/backups/*` -> core backup router -> mTLS backup daemon `:4090`.
- Objects: core (and the backup daemon) -> mTLS object-storage daemon `:4095`.

## 6. Operational usage

The supported local stack is the one-command launcher or `pgctl`:

```bash
./scripts/deploy-localhost.sh          # provision, migrate, seed, build portals, pgctl local up
# or, against an existing PostgreSQL 18:
cd backend-rs
cargo run -p pgctl -- pki dev --dir ../.local/certs
cargo run -p core-rs -- migrate deploy
cargo run -p core-rs -- seed base
cargo run -p core-rs -- serve
```

Each edge needs its core URL pool (`CORE_BACK_URLS`, optionally `SANDBOX_CORE_BACK_URLS`) and its client certificate, key and CA. Frontends need their API base URL; the deploy engine injects the admin visibility flags. The full key-by-key surface is generated in `project-design/appendices/env-and-config-matrix.md`; the runtime part documents the groups.

Production operation uses `pgctl` (`pgctl plan`, `provision apply`, `deploy`, `service`, `firewall`, `pki`, `secrets`, `local`, `lab`, `stress`). The backup daemon is optional but the admin backup write routes return `503 BACKUP_DAEMON_NOT_CONFIGURED` when it is absent; the overview still returns the local catalog. The object vault is required in production and multi-node deployments: a missing `OBJECT_STORAGE_DAEMON_URL` leaves storage routes unavailable (`503 STORAGE_UNAVAILABLE`) on a single-node production core and refuses a multi-node boot.

Verification gates:

```bash
cd backend-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace --no-fail-fast   # with PostgreSQL 18 + Redis
cargo run -p core-rs -- migrate lint
cargo run -p core-rs -- routes check
cargo run -p core-rs -- schema check-sql-objects --strict
```

## 7. Status and deviations

### Implemented

- The Rust workspace, nine binaries, 31 crates and the four Vapor portals.
- PostgreSQL 18 schema version 54 with 83 migrations and the full platform domain.
- The 672-route core surface, the edge pools and the three mTLS channels plus the Sandbox channel.
- The double-entry ledger, sharded checkpoints, repair and the shard scaler.
- Onboarding, KYB, AML, disputes, adjustments, cash-outs, reconciliation and regulatory reporting.
- The 27-subject approval engine, the report engine, object storage, workers, merchant webhooks and communication.
- The parallel Sandbox plane, route health, operator cases and global search.
- The `pgctl` deploy engine and the live single-host deployments recorded in the tracker.

### Partial

- **Multi-host evidence.** Node arrays, host plans, PKI SANs, rolling service handoff, `pgctl lab` and `pgctl stress` exist and pass unit tests; only single-host live deployments and single-host restore drills are recorded.
- **Backup engines.** `pg-native` is the default and has run full/delta/drill cycles; WAL-G and Barman remain explicit options with no live run.
- **Sandbox/provider residuals.** The Live→Sandbox session mirror resolves authoritative Live introspection/shared-Redis context and fails closed; Fake Rails runs on its dedicated PostgreSQL 18 store with manifest-generated runtime contract tables; 20 Sandbox provider families are seeded with independent Vault-sealed credentials; per-plane object vault/KEK/ACL/client-cert/backup isolation is implemented and fail-closed in production (schema 54 / 83 migrations: migration 81 adds schema 52 plane isolation, migration 82 adds tolerance, migration 83 adds durable Sandbox refund operations); deploy provisions the Fake Rails store and persistent webhook RSA key, strict-verifies both planes and excludes immutable gateways from semantic sync. External official-provider sandbox/attested testing-server live certification is `BLOCKED_EXTERNAL`; no live multi-host deploy, two-host vault/backup drill or automated live-stack browser journey is recorded; pre-schema-52 vaults need the documented maintenance rebuild/copy (see `05-sandbox-execution-plane.md` and `06-fake-rails/**`).
- **Observability depth.** Metrics are request/worker/pool/leader and four database-backed money-path alert gauges; there is no per-route histogram, distributed tracing exporter or alert router in the binary (see `04-observability.md`).
- **Provider/docs residuals.** The 20 provider manifests, 321 generated manuals/specs (including Arabic overview, quick-start, authentication and error guides for all 20 providers) and embedded Rust runtime contract tables drive Fake Rails endpoint/alias resolution, auth families, validation, canonical responses/transitions, statements and webhook signing; `tests/provider_conformance.rs` calls every endpoint of all 20 manifests over HTTP and the rebuilt tester portal passes 26 unit tests, 28 mocked Playwright tests and a local live-backend smoke. Residual: endpoint/lifecycle/reconciliation provider manuals remain English (Arabic overview/quick-start/authentication/error docs are generated for all 20), optional XLSX statement parsing is unavailable (the admin UI/API reject it), no automated live-stack portal/browser journey is recorded, and Fake Rails portal row-level merchant-scope/session-prune hardening remains open.

### Missing / deferred

- Voucher Provider Management System: absent (`09-future-and-unimplemented/00-voucher-provider-system.md`).
- Smart AI voucher onboarding: absent (`09-future-and-unimplemented/02-smart-ai-voucher-half.md`).
- Server-side PDF rendering: `501 SERVER_PDF_NOT_CONFIGURED` by design; Paged.js renders client-side.
- Hardware HSM/cloud KMS: the `KeyProvider` trait has the adapter seam, but only the local credential provider ships.
- A multi-host production rollout and the two-host object-storage/restore lab are not recorded.

### Known bugs / risks

- **Data migration risk:** the v36 object-storage migration dropped the legacy KYB/reconciliation ciphertext columns without a backfill; a populated pre-v36 database can lose evidence on upgrade. Run the legacy-evidence check before upgrading (`01-core-back/13-object-storage.md`).
- **Deployment risk:** the vault is one node. A vault loss is covered by the backup daemon's object-storage mirror and KEK escrow, not by live replication.
- **Documentation gap:** historical counts (13-state lifecycle, 10-phase runtime, 15 ledger templates, 119 models) are lineage only and are superseded by this document set.

## 8. Verification and tests

The platform-level evidence is:

- `backend-rs/bins/core-rs/tests/route_contract.rs` proves every mounted core route matches its `routes-policy.json` entry (method, path, channel and authentication) and `routes check` proves the policy document matches the binary.
- `backend-rs/bins/core-rs/tests/migrate_pg.rs` and `backend-rs/db/migrations` cover the migrator and schema history; `migrate lint` validates the chain.
- `backend-rs/crates/pg-mtls/src/test_pki.rs`, `backend-rs/crates/pg-http/src/policy.rs` tests and the edge `env_isolation`/`mtls_handshake` tests cover the channel boundary.
- `backend-rs/crates/pg-guard/tests/**`, `backend-rs/crates/pg-ledger/tests/live_pg.rs` and `backend-rs/crates/pg-flow-engine/tests/**` cover the money path against PostgreSQL 18.
- `backend-rs/crates/pg-workers/tests/**` and `backend-rs/bins/core-rs/tests/evolution_e2e.rs` cover the workers and the Evolution surfaces.
- `backend-rs/bins/pgctl/src/**` tests and `backend-rs/crates/pg-deploy-plan/tests/**` cover the deploy engine.

The finalization run recorded in `TRACKER.md` executed `cargo nextest run --workspace --no-fail-fast` against a fresh PostgreSQL 18 + Redis: **5,301 passed / 3 skipped / 0 failed**, plus doc tests, `cargo clippy --workspace --all-targets -- -D warnings`, `core-rs migrate lint` (59), `core-rs routes check` (653), the schema gates, the golden-vector manifest and `git diff --check`.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §1 executive summary and architectural vision; §2 seven-service split, mTLS topology and reverse proxies.
- `design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md` §1 executive summary; §15 roles, interfaces and the four-eyes matrix.
- `design/90-archive/superseded-architecture/Dynamic-Payment-Gateway-Management-Design-v2.md` §1 summary; §3 gateway/credential-set/rail/route concepts and collection modes.
- `design/90-archive/delivery-logs/opencode_technical_delivery_design.md` §28 as-built PostgreSQL 18 storage/backups/horizontal delivery record.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` §1 flexible topology and §6 ordered deployment pipeline.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` executive summary and topology.
- `design/15-system-finalization/00_full_system_finalization_plan.md`, `06-rust-ntex-port.md` and `design/16-uat-redesign/build/plan.md` (the historical Rust port plan documents were removed in the 2026-12-23 R8 cleanup).

### Code paths

- `backend-rs/Cargo.toml` for the workspace members.
- `backend-rs/bins/core-rs/src/main.rs` for the listener, metrics, readiness and worker startup.
- `backend-rs/bins/core-rs/src/app.rs` for the dispatcher pipeline.
- `backend-rs/bins/core-rs/src/routes/mod.rs` for the mounted route table and policies.
- `backend-rs/bins/{admin-edge,merchant-edge,checkout-edge}/src/**` for the edge apps.
- `backend-rs/crates/pg-db`, `pg-ledger`, `pg-flow-engine`, `pg-guard`, `pg-gov-exec`, `pg-workers`, `pg-report-engine`, `pg-objstore` for the domain libraries.
- `backend-rs/bins/pgctl/src/**` and `backend-rs/crates/pg-deploy-*` for the deploy engine.
- `backend-rs/bins/fake-rails-rs/src/**` and `fake-rails-front/` for the mandatory Fake Rails tier.

### Generated appendices

- `project-design/appendices/design-source-map.md`
- `project-design/appendices/stale-claims-register.md`
- `project-design/appendices/schema-catalog.md` (generated)
- `project-design/appendices/api-route-matrix.md` (generated)
- `project-design/appendices/env-and-config-matrix.md` (generated)
- `project-design/appendices/test-inventory.md` (generated)

## 10. Change history

- 2026-11-03: Initial canonical part written against `5a24f6f+working-tree`. The historical claims corrected here are listed in `project-design/appendices/stale-claims-register.md` and `project-design/TRACKER.md`.
- 2026-12-17: Updated for the Fake Rails/Sandbox provider redesign (schema 51, 80 migrations, 158 models, 133 enums, `pg-provider-policy`, mandatory Fake Rails/Sandbox deploy validation/planning, testing-server attestation, 20 provider contracts and generated provider docs, provider identity across APIs/edges/UI).
- 2026-12-17 (audit closure): schema 53 / 82 migrations (per-plane object-storage isolation), 672 routes, Fake Rails dedicated PostgreSQL 18 store with generated manifest contract tables, all-20 Sandbox provider seed with Vault-sealed credentials, mandatory Fake Rails/Sandbox deploy/verify/sync hardening, per-plane vault/KEK/backup isolation; integrated fresh-PG18 + Redis workspace suite green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored). External live certification remains `BLOCKED_EXTERNAL` and multi-host/live-browser residuals are recorded in §7.
- 2026-12-02: Rewritten for the completed Rust/ntex system finalization (schema 48, 59 migrations, 653 routes, nine binaries, 30 crates), the parallel Sandbox plane, Evolution features and the current gap set.
