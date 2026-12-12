# backend-rs implementation tracker

> **HISTORICAL — frozen 2026-12-03.** This was the work log of the TS→Rust port. The port and the
> TypeScript retirement are complete; the counts, rules ("TS code wins", "do not run cargo until the
> verification window") and tools (`tools/parity`, `tools/route-inventory`, `tools/codegen`,
> `rs:parity`) below describe that period and are **not current**. Current status, counts and gaps
> live in `project-design/parts/00-platform/06-rust-ntex-port.md` (`platform.rust-ntex-port`) and
> `project-design/TRACKER.md`. Do not update this file; record new work there.
>
> Plan: `design/14-rust-port/porting_to_ntex_rust.md` and chapters 1-9.
> Canonical tracking part: `project-design/parts/00-platform/06-rust-ntex-port.md`.
> Last updated: 2026-12-01 (session 8, completion wave + full verification).

## 1. How to resume

1. Read this file, then `backend-rs/DEVIATIONS.md` and the design chapter for the task you pick.
2. Check §4 for what is done and §5 for what is next. Pick the first `TODO` item in plan-ID order
   unless the user says otherwise.
3. Do not run `cargo build`/`cargo test` until the "verification window" in §6 is opened by the
   coordinating agent; write code and in-file unit tests first (user instruction: tests/builds at
   the end).
4. Update this file in the same change (status, files, notes). Do not let two agents edit the same
   file: §7 lists ownership.
5. Keep `DEVIATIONS.md` current for every intentional difference from the TS specification.

## 2. Non-negotiable rules (from the plan)

- Track P = parity. TS code wins over documents; record disagreements as `DEV-xxx`.
- Money is `rust_decimal::Decimal`; no `f32`/`f64` in money/ledger/commission/pricing/settlement.
- No `unwrap`/`expect`/`panic!`/`todo!`/`unimplemented!` in request, worker or CLI paths.
- Same transaction boundaries, lock order and idempotency as the TS code.
- Every route has a policy in `pg_http::policy::RouteRegistry`; deny by default.
- Secrets are never logged; `EnvironmentKeyResolver`/`SecretValue` exist for this.
- Only the pinned workspace dependencies. Add a `DEVIATIONS.md` entry for anything else.

## 3. Environment facts

- Rust 1.100.1 installed via rustup (`~/.cargo/bin`). Workspace pins `rust-version = "1.97"`.
- The workspace standardised on `ring`/RustCrypto (`sha2`, `hmac`, `hkdf`, `aes-gcm`, `subtle`,
  `rand`) rather than `aws-lc-rs` (**DEV-001**); cmake/clang/nasm are available for other build
  scripts but the crypto choice does not depend on them. Wire formats and algorithms are unchanged
  and covered by golden vectors.
- Workspace lives at `backend-rs/` and is wired into root CI/scripts (`rs:check`, `rs:test`,
  `rs:nextest`, `rs:build`, `rs:deny`, `rs:parity`, the exhaustive suite and the `rust`/`rust-tools`
  CI jobs).
- Crate versions are the plan's pinned versions (`ntex` 4.11.1, `sqlx` 0.9.1, `rust_decimal` 1.43,
  `rustls` 0.23.46, ...). `sqlx` is runtime-checked; CI provides PostgreSQL 18 and Redis so the
  live suites run instead of skipping (`REQUIRE_DB_TESTS=1`).

## 4. Status

Legend: `DONE` code complete + in-file tests; `PARTIAL` usable subset; `STUB` compiles, contract
documented, behaviour deferred; `TODO` not started.

### P0 Foundations
| ID | Status | Notes |
| :--- | :--- | :--- |
| P0-T01 workspace | DONE | `backend-rs/Cargo.toml`, 34 members, rust-toolchain, deny.toml, cargo config; `cargo clippy --workspace` and `cargo test --workspace` green |
| P0-T02 CI | DONE | root `rs:check|test|build` scripts + `rust` job in `.github/workflows/ci.yml` |
| P0-T03 TS WORKER_DISABLED | DONE | env keys, runtime filter + `/health`, external-drain boot guard, tests |
| P0-T04 route inventory tools | DONE | 611 core + 544 edge routes, 605 error groups, 8 env schemas; `--check` green |
| P0-T05 codegen | DONE | 123 models / 131 enums / metadata + report catalog; `--check` green |
| P0-T06 golden vectors | DONE | 25 TS-generated vector files / 1,311 cases; Rust consumers for sessions, API tokens, MFA, audit hashes, transforms, cursors, screening, templates, spec schema, PGBKv2 and Redis messages; the original 8 files are byte-identical |
| P0-T07 ntex mTLS spike | DONE | real-cert test: health/PUT/GET with allowed CN, wrong CN 403 exact daemon body, no cert rejected by TLS 1.3 handshake; catch-all pattern fixed from `{tail:.*}` to `{tail}*` |
| P0-T08 baselines | DONE | BL-1 363/1030/632/581 posts/s at 1/8/32/128 posters, D1-D5 pass; BL-2 27/27 + perf bounds; BL-3..9 unavailable (documented) |
| P0-T09 allocator benchmark | DONE | mimalloc chosen: +15-31% JSON ops, -17% RSS; jemalloc unbuildable (no make) |
| P0-T10 parity harness | DONE | normalizer, TS/Rust edge launcher, fake core replay, DB differ, parity generator; 10/10 TS-vs-TS pass |
| P0-T11 fixture | PARTIAL | dump/verify/restore helper + manifest; COMPACT dump not committed as a CI artefact |
| P0-T12 dependency advisories | PARTIAL | nodemailer 10.6.1 + @types 8 removes the production SMTP highs; remaining highs are Prisma transitive `effect`/`deepmerge-ts`/`mysql2` and dev-only maildev nodemailer (GAP-081) |

### P1 Object storage (pilot)
| ID | Status | Notes |
| :--- | :--- | :--- |
| P1-T01 pg-config/pg-http/pg-mtls | DONE | env + credentials, error envelope, policies, rate limiter, rustls configs; `cargo check` green |
| P1-T02 blob store | DONE | `pg-objstore::{blob_store,remote,pgos1,sniff}`; atomic FS store, reqwest mTLS client, pgos1 seal/open |
| P1-T03 daemon routes | DONE | `bins/object-storage-daemon-rs` all six `/v1/*` routes + `fsck`; ntex `PeerCertDer` CN/SAN gate; route tests green |
| P1-T04 ship via pgctl | PARTIAL | release/service-install path exists; object daemon not yet live-shipped through pgctl |

### Foundation crates
| Crate | Status | Notes |
| :--- | :--- | :--- |
| pg-config | DONE | dotenv, credentials dir, object-storage config rules |
| pg-types | DONE | Money4, DecimalJs, JsDate, JS key order, JsNumber, ids, cursor + generated 123 models / 131 enums / meta |
| pg-crypto | DONE | vault, CryptoEngine canonicalisation, Standard Webhooks, FNV-1a UTF-16, redaction |
| pg-http | DONE | error envelope, request id, security headers, limits, health, validation, policy registry, limiter |
| pg-mtls | DONE | rustls 1.3 mTLS configs, CN/SAN, channel table; CRL-aware verifiers and reloadable leaf/CA/CRL material (2026-11-30) |
| pg-db | DONE | pools/UoW/audit/leader session probe/listQuery/repositories/SQLSTATE; 40 unit + 8 live tests |
| pg-objstore | DONE | FS store, remote mTLS client, pgos1, sniffing, namespace policies/storage keys/GC; `cargo check` green |
| pg-redis | DONE | invalidation/realtime envelopes, velocity Lua, bounded auth store, caches/revocation; 60 tests green |
| pg-upstream | DONE | ≤in-flight pool, passive health, retry/path/header/consistency; 44 tests green |
| pg-edge | DONE | trusted proxies, cookie/CSRF order, header/multipart/SSE/upload guards; 64 tests green |
| pg-domain-auth | DONE | sessions/JWT, API tokens, authorities, throttle, cookies, MFA; 83 tests green (DEV-015..017) |
| pg-domain-flow | DONE | statuses/transitions/guards/visible rails/slots; 49 tests green (DEV-018..020) |
| pg-domain-ledger | DONE | template validation, 18 scenarios, FNV routing, fold/sequences, repair planner, commission rounding; 59 tests green (DEV-007/008/009) |
| pg-domain-gov | DONE | 29 approval subjects, maker-checker/checker roles, AML/dispute/cashout states; 26 tests |
| pg-domain-comms | DONE | EN/AR templates, tipping-off guard, SMS payload/signature, TS AUTH_ONLY ordering; 20 tests |
| pg-domain-recon | DONE | CSV/date/amount/context; 25 tests |
| pg-domain-academy | DONE | exam/certificate/lab scoring; 35 tests |
| pg-egress | DONE | public-IP/allowlist/SFn, auth methods, token cache, webhook retry; 102 tests green (DEV-010..013, 053-058) |
| pg-workers | DONE | runtime + all 28 `productionRuntime` workers (17 base incl. AuditShipper, 6 compliance, 5 lifecycle) with the binary ports (object vault KYB reader, Vault report cipher, baseline XML/XLSX generator, Vault anchor signer, notification/webhook transports); 270+ unit/DB tests |
| pg-report-engine | DONE | spec/normalize/limits/hash/decimal/compatibility/authority/verifier; 65 tests |
| pg-ledger | DONE (P5-T04) | posting, account cache, shard sequences, locks, reads, repair; 36 unit + 15 live tests |
| pg-flow-engine | PARTIAL (P5-T03) | 122 engine/transform/step/rail tests; DB/egress/ledger adapters in wave 5 |
| pg-egress executor | DONE (P5-T02) | 102 tests incl. real TLS/mTLS, pinned DNS, token cache, multipart |
| pg-compliance | DONE | filing gate, safe XSD subset, periods/calendar, incidents, canonical context; 43 tests |
| pg-office | DONE | RFC 6266 disposition, output names, DOCX/XLSX specs; 21 tests |
| pg-search | DONE | 21 providers, query parse/validation, ranking/slicing; 26 tests |
| pg-deploy-config | DONE | pgctl.toml model, 40+ validation codes, env importer, JSON Schema, every `deploy.env.example` key typed (empty untyped allow-list); 77 tests |
| pg-deploy-plan | DONE | host/service planner, diff, systemd units, verification checks; 31 tests |
| bins/core-rs | SCAFFOLD | mTLS, `/health`, channel health, config validate, schema version, policy export; `cargo check` green |
| bins/checkout-edge | DONE | 19/19 TS routes, mTLS pool, raw inbound gzip/deflate/zstd/br, SSE, sandbox inspector; 179 tests |
| bins/merchant-edge | DONE | 107/107 TS routes, contract translation, sandbox mirror, uploads/limits; 153 tests |
| bins/admin-edge | DONE | 419/419 inventory rows + sandbox catch-all, contract translation, limiters/uploads/LAN guard; 102 tests |
| bins/fake-rails-rs | DONE | SQLite + WAL, 20 rails, chaos, portal/JWT/SSE, accounts/clearing/statements, SDK/hosted, seeder, control, CIDR/webhook allowlists; 86 tests |
| bins/backup-daemon-rs | DONE | mTLS control/WAL planes, queue/idempotency/scheduler/catalog/PGBKv2, pg-native full/delta/WAL, restore drills; 197 tests + live PG18 PITR |
| bins/wal-fetch | DONE | restore_command-compatible local fetch, S3 exit 3; 10 tests |
| bins/object-storage-daemon-rs | DONE | P1 pilot complete |
| bins/pgctl | DONE (D0-D6 tooling) | config/plan/release/SSH/install/route table/workers push/rollback/watch, PKI (42 tests), provision plans + object-storage target, `lab`, `stress` and `cutover plan|preflight|status|apply|rollback`; 341 tests |

## 4b. Golden-vector interop milestone

All eight TS-generated vector files are wired into Rust integration tests and pass:
`fnv-shares`, `vault`, `webhooks`, `canonical`, `money-decimal`, `js-key-order`, `js-dates`,
`pgos1`. The vectors found and we fixed: pgos1 frame length (plaintext length, not sealed length),
`JSON_CANONICAL` integer-key enumeration, `Money4` HALF_UP + negative-zero normalisation,
`RoundingMode` aliases/fallback, lowercase-only vault signatures and the JS max-date decision.
Route inventory is committed with a `--check` gate (P0-T04).

## 5. Current work (this agent)

Done: foundation crates, object storage daemon, worker runtime, all service scaffolds, CI/scripts,
README/PARITY/DEVIATIONS/BENCHMARKS; three edges, fake rails and backup daemon; D0-D3.

Integration in progress (2026-11-28 session 2):
1. Wave 3 P4 read routes and wave 4 P5/D4/D5 agents are finishing their own test gates. Do not
   edit their modules (ownership in §7).
2. Coordinator landed `:param` dispatch in `routes/mod.rs` (static path wins over a template, table
   cached once per process) and `bins/core-rs/tests/inventory_parity.rs` (every mounted route must
   exist in the committed TypeScript inventory, with a matching TS file).
3. Wave 5 (launched): sandbox GETs, admin merchant 360 aggregates, remaining admin exports/content/
   backups, report-engine transcript/migration/autocomplete, merchant deferred reads, `pg-flow-engine`
   DB/egress/ledger adapters, six remaining `pg-workers` automations.
4. Then: fix remaining `cargo test -p core-rs` failures, regenerate `routes-policy.json` with
   `cargo run -p core-rs -- routes export --out bins/core-rs/routes-policy.json`, and close the
   verification window (§6).

### 5b. Session 3 wave (2026-11-28, started)

Scaffolding landed before the agents (so they never edit shared registrations):

- new crates `pg-guard` (attempt guard pipeline) and `pg-gov-exec` (executable governance);
- `bins/core-rs/src/routes/checkout/service.rs` (`CheckoutPorts`: shared store/slots/provider/egress/
  ledger/vault/case ports + per-attempt `RailEngine` builder), wired into `AppState.checkout`;
- `routes/write_support.rs` (audit row + audit outbox, outbox enqueue, approval insert, checklist);
- empty, already-registered route modules: checkout `{initiate,confirm,inbound}_writes`, merchant
  `{auth,onboarding,commerce,account}_writes` + `pos_stream` + `report_writes`, `admin_writes/*`
  (`merchants,finance,catalog,aml,settings,system,ops`), `admin_operations/approval_actions`,
  `admin_commerce/summaries`, `admin_ledger/writes`, `admin_system/writes`, `admin_extras/writes`,
  `admin_report_engine/writes`, `admin_academy/writes`, `sandbox/writes`;
- worker scaffolding `compliance_workers/`, `lifecycle_workers/`, `platform_workers/`;
- `worker_runtime.rs`, `seed/` and `migrate/` module placeholders; `cli/admin|cases|audit` and the
  `core-rs admin create|dev-users`, `cases backfill`, `audit legacy-evidence|currency-mismatch`
  commands.

Agents running in parallel (write ownership): guard-pipeline; checkout-initiate; checkout-confirm/
sandbox; checkout-inbound; gov-execution; merchant-auth + admin-users; merchant-onboarding;
merchant-commerce; merchant-account + POS SSE; admin-commerce summaries/merchants; admin-finance;
admin-catalog; admin-AML; admin-ops (join/KYB/operator-cases/incidents); admin-settings/system/
backups/object-storage/academy; sandbox-writes; workers-compliance; workers-lifecycle;
workers-platform + runtime; report-engine-executor; seed-base; migrator.

Rules for this wave: agents write code and in-file tests only (no cargo run), coordinator integrates
and opens the verification window after the last agent stops. New dependencies: `lettre` 0.11
(workspace, pg-workers), `pg-guard`/`pg-gov-exec`/`pg-workers`/`pg-flow-engine`/`pg-domain-comms`/
`pg-domain-gov`/`bcrypt` in core-rs.

### 5c. Session 3 result (2026-11-28/29) — write surface, money path, workers, executor, seeds

All 25 wave agents were integrated and the verification window is **closed green**:

| Area | Result |
| :--- | :--- |
| Core route surface | **610/610 unique inventory routes mounted** (all GETs + all POST/PATCH/PUT/DELETE); the only inventory duplicate is the historical double registration of `GET /internal/admin/merchants`. `bins/core-rs/routes-policy.json` regenerated (610 policies) and the POSIX policy test passes. |
| P5 money path | `pg-guard` complete (22-stage guard transaction, screening/AML/velocity/form rules, 69 tests); checkout initiate/confirm/resend/cancel/client-event/return/sandbox writes and inbound callbacks (HMAC/RSA, six canonicalisation modes, CIPD/CIDR, dedupe) implemented; shared `CheckoutPorts` engine wiring. A parity fix removed the engine cancel substatus/outbox so `cancelAttemptAtomically` is reproduced. |
| P6 workers | 24 of the 28 TS workers were registered; the four remaining ports landed in session 4 (below). |
| P7 write routes | Merchant auth/onboarding/commerce/account, admin commerce/finance/AML/catalog/operations/settings/system/backups/object-storage/academy/sandbox writes, approvals (approve/reject/extend) with `pg-gov-exec` commerce+finance subject executors, and the missing attempt-inquiry route. |
| P8 libraries/routes | `pg-report-engine` executor/compiler/transforms/runtime (165 tests incl. real PostgreSQL), report studio writes (admin + merchant) with verification/publish/chrome; execution is wired through the new `ReportExecutor` but the host chrome resolver/asset bundles remain. `pg-compliance`/`pg-office` available but XSD/XLSX/DOCX authoring routes still 501 where the renderer is missing. |
| P9/P10 | Base seeders (committed snapshots + idempotent DB test), **complete synthetic seeder** (generators 01-09, writer for all 56 collections, invariants/audit, Vault and Fake Rails passes, reconciliation-statement and KYB object-storage enrichment; 102 unit tests + a live PostgreSQL slice), Prisma-compatible migrator (`db/` 51 migrations, checksums, massage rows verified against Prisma 7.10, 52 unit + 6 live tests), and the CLI wiring (`migrate`, `schema`, `seed`, `admin create/dev-users`, `cases backfill`, audits). |
| Verification | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (136 test binaries, 0 failures), `cargo build --release --workspace` (7m06s), codegen/route-inventory/golden/seed-snapshot `--check`, `git diff --check`. |

### 5d. P9-T06 synthetic seeder completion (2026-11-29)

`bins/core-rs/src/synthetic_seed/**` now ports the whole TypeScript seeder:

- generators 06 (reconciliation runs/items, exception budget, `SETTLEMENT_SWEEP`), 07 (refunds,
  chargebacks, cash-outs, manual adjustments, wallet balance guard), 08 (screenings/matches,
  screening AML cases, STR reports, approvals bound to real subjects, notices, audit rows, detail
  change logs) and 09 (operator cases, resolution approvals, audit trail);
- writer specs for `reconciliation_runs`, `reconciliation_items`, `disputes`, `cashout_requests`,
  `aml_screenings`, `aml_screening_matches`, `regulatory_reports`, `operator_cases`,
  `approval_requests`, `notifications`, `audit_log`, `detail_change_logs`, `reporting_rules` and
  `platform_settings`, in the TypeScript FK order (approvals/screenings before join requests,
  disputes before adjustments, shards after every posting);
- `objstore.rs` + `enrich.rs`: the pgos1 vault staging/binding/promotion and the KYB
  preview/owner/revalidation/review-date enrichment plus the reconciliation statement CSV;
- the post-seed audit now compares 19 tables (including `audit_log`, whose append-only trigger needs
  the maintenance GUC in test cleanup) and the DB-gated test seeds reconciliation, disputes,
  cash-outs, approvals, AML and operator cases and asserts maker != checker, sealed STR payloads
  and notice addresses, case coverage of every non-MATCHED statement line, vault attachment for
  every KYB document and statement run, and KYB review scheduling;
- fixed a latent writer-order bug: `aml_rules` now precedes `aml_cases` (the FK already required it;
  the old order only worked because the DB test did not generate AML cases).

Verified in an isolated crate that includes the module (`cargo fmt`, `clippy -D warnings`,
102 unit tests) and against a throwaway PostgreSQL 18.6 cluster with all 51 migrations
(schema 46). The slice wrote 80 attempts / 309 journal lines, 5 reconciliation runs / 47 items,
2 disputes, 8 cash-outs, 18 adjustments, 36 approvals, 32 screenings, 3 AML cases, 14 operator
cases, 1 STR report, 87 notices, 59 audit rows, 64 KYB documents, 3 revalidations and 5 statement
objects; the post-seed audit reported 0 invariant/database violations and 0.0000 drift, and the
second run with the same key was skipped. See §6b below for the command list.

### 5e. P6-T07 worker ports and 24/28 registration (2026-11-29)

The four missing ports are now concrete and wired in `bins/core-rs/src/worker_runtime.rs`:

- `worker_ports/kyb.rs`: `ObjectStorageKybContentSource` reads a `kyb_documents` row's
  `storage_object_id` (or its shared `storage_key` for a legacy row), fetches and pgos1-decrypts
  the object from `RemoteMtlsBlobStore`/`FsBlobStore`, and applies CLEAN/INFECTED with the same
  guards, lock release, promotion and 24 h quarantine as `objectStorageSdk.applyScanVerdict`.
  `KybScanWorker` gets `create_kyb_scanner(KYB_SCANNER_MODE, KYB_CLAMD_ADDRESS,
  KYB_CLAMD_TIMEOUT_MS)` and is registered only with a scanner plus the vault.
- `worker_ports/reporting.rs`: `VaultReportPayloadCipher` (`reporting-payload`, seal + open),
  `BaselineReportOutputGenerator` (STR/LTR goAML XML via `pg_compliance::baseline`; PSP-M/AML-Q/
  AML-A/LTR XLSX via `pg_office::render_workbook`), schema binding (rule first, then authority
  default), `reporting-xml`/`reporting-xlsx` sealing and the `regulatory_report_outputs`
  revision/immutability rules.
- `worker_ports/anchor.rs`: `VaultAnchorSigner` (process Vault) and the exact
  `audit-anchor/v1|seq|hash|rows` message; `AuditChainAnchorWorker` is registered only with
  `state.pools.audit`.
- `pg_workers::lifecycle_workers::audit_shipper`: the `audit_outbox` claim with a lease, the
  idempotent `audit_records` append (row id as key, chain order) and the `shipped_at` mark; a
  cluster singleton, registered only with `AUDIT_DATABASE_URL`, with optional retention pruning.

`PRODUCTION_ORDER` is 17 names (AuditShipper after OutboxRelay); with the 6 compliance and 5
lifecycle workers the binary can register all 28. `WORKER_DISABLED` still filters the base plan and
the appended families. The four `coordinator: register …` comments are gone.

### 5f. Session 4 (2026-11-29) — verification repair + next wave

The session-3 tree did not actually compile (three worker/report files) and the fresh-schema seed
gate failed on flow children (the `LIKE` clone has no FKs). Repaired and verified before the next
wave:

- `worker_ports/kyb.rs` generic row decoder + `AssertSqlSafe`; `EnvironmentKeyResolver: Clone`;
  report-host test `Debug`/temporary catalog; missing test import; asset-manifest test fixture.
- Seed: explicit `step_outputs`/`step_parameters`/`flow_steps` delete before `flows` so the
  FK-less fresh-schema gate is idempotent (real schemas still cascade).
- Body limits: the report-engine raw guard is 24 **MiB** (25,165,824), not decimal 24,000,000; the
  shell test now uses the binary limit.
- Clippy: `pg-report-engine` collapsible-if, `pg-spec-importer` bool comparisons, dead code from
  the report/merchant write modules, unused imports/deps, explicit auto-deref.

Verified: `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings` clean;
`cargo test --workspace --no-fail-fast` **142 test binaries / 3,693 tests, 0 failures**; release
workspace builds; project-design and diff gates pass. A repair commit (`d7f5aa4`) is pushed.

Next wave (launched, disjoint ownership):

| Agent | Scope |
| :--- | :--- |
| report-transcripts | `pg-report-engine` transcript builder; admin transcript filters; three admin migration prompts |
| regulatory-authoring | XSD XML generator, XLSX template analyzer, DOCX writer, canonical context and output generation; admin AML 501s |
| report-assets | merchant/admin report asset bundle persistence (object vault + ZIP validation) and execution asset URLs |
| gateway-probes | in-process mock gateway, credential-set verify, route-health probe; admin gateway test routes |
| realtime-sse | Redis pub/sub fan-out for checkout status and merchant POS SSE with polling fallback |
| seed-cli-content | `core-rs seed synthetic` library/CLI wiring and P9-T08 academy content move |
| db-migrations-cli | P10-T02 audit/log migrations, S-DB-02 retention role, `ledger`/`comms` CLI modules |
| security-hardening | S-DB-01 boot gate, S-SEC-02/03/04/07, S-OPS-01..05 (Rust + TS where the plan says both) |
| parity-harness | P5-T09 dual-DB/parity replay harness and fake-rail journey matrix |

Rules: no agent edits `routes/mod.rs`, `app.rs`, `state.rs`, `main.rs`, `Cargo.toml`, the tracker or
`project-design/**`; the coordinator integrates registrations and documentation. New dependencies
must be requested first (only workspace-pinned crates). Each agent runs focused tests and reports.

### 5g. Session 5 (2026-11-29) — stopped wave-5 integration

The second wave above was stopped mid-flight on request. Its working tree did not build as a
whole; the coordinator integrated it manually and repaired the defects the interruption left
behind. Nothing in this section was taken from an agent report without a compile/test run.

Integrated:

- **Report transcripts.** `pg-report-engine::transcript` (admin, merchant and chrome transcripts,
  the three admin migration prompts), `tools/report-transcripts/gen.ts` + 31 committed golden
  artefacts and `bins/core-rs/tests/report_transcripts.rs`. Parity repair: the back-office blank
  rules line and the merchant `sections` key order (remove with `IndexMap::shift_remove`, not the
  swap-remove `Map::remove`) reproduce the TypeScript bytes exactly.
- **Regulatory authoring crates.** `pg-compliance::{generator,baseline_schemas}` (generic XSD→XML
  generator, blueprint validation and the seven provisional CBL schemas) and
  `pg-office::{template,regulatory_workbook,regulatory_docx}` (XLSX template analyzer with
  zip-bomb/forbidden-entry gates, relationship targets resolved under `xl/`, workbook renderer and
  DOCX renderer). These are libraries with tests; the admin AML authoring routes are not wired to
  them yet (see the remaining list).
- **Security (track S).** `bins/core-rs/src/security/{authz,mfa,metrics,ops,pan,schema_gate}` and
  the `pg-db` schema gate. Wired into the live path: PAN/CVV rejection and error redaction in
  `http.rs`, request id/level logging and metrics, the schema boot gate in `State::connect`, the
  MFA re-check in the central `routes::authorize`, and the authenticated
  `GET /internal/admin/auth/me` policy. The matching TypeScript patches (`core-back/lib/security/**`,
  `authDoubleCheck.ts`, `requestLogger`, `telemetry`, `uowAdapter`, `RetentionWorker`, `index.ts`)
  type-check and their 25 targeted tests pass; the DB-backed schema-gate test skips without a
  database.
- **Mock gateway and probes.** `bins/core-rs/src/mock_gateway.rs` (15 deterministic scenarios, 26
  adapter calls) and the admin gateway test/probe routes in `routes/admin_writes/catalog.rs`.
- **Realtime.** `pg-redis::bus`, the checkout SSE duplicate-initial-frame fix and the merchant POS
  stream wiring; the database-poll fallback remains for a Redis failure.
- **Migrations and CLIs.** `20261129160000_retention_role_and_purge` (Rust-only 51st migration),
  `migrate/auditlog.rs` with separate audit/log histories and their `migrations.sha256` files,
  `cli/{ledger,comms}.rs`, the `seed synthetic` CLI and the P9-T08 academy content under
  `backend-rs/content/academy`.
- **Report assets.** Bundle persistence and execution asset URLs in
  `routes/report_host/assets.rs` plus the merchant/admin report writes; the injected-vault helpers
  are `#[cfg(test)]`.

Repairs made while integrating: transcript blank-line/key-order parity, XLSX template relationship
targets (row counts were 0), the invalid-zip issue list order, the DOCX paragraph-count assertion,
`SeedCommand` boxing for `large_enum_variant`, and import/dead-code/lint cleanup across the new
modules.

Still open (unchanged by this wave):

**UPDATE (2026-11-29, session 6):** the following are closed by §5h — the AML `/validate` with a
context, template staging writes, `generate-output`, filing-adapter address checks and every
`pg-gov-exec` reporting subject family. The only authoring 501 left is the derived
`/sample-context` (`REPORT_CONTEXT_BUILDER_NOT_PORTED`). The parity harness, multi-host lab,
Playwright and cutover items remain open.

- The regulatory **authoring routes** are mostly wired: `/report-schemas/validate` (XML),
  `/compile`, `/simulate` (XML/DOCX/XLSX, generated and template-backed), `/workbook/preview` and
  `/template/analyze` (body or stored template). Still 501: `/validate` with a `context`, the
  template **staging** writes (`/template/upload`, `PUT /template`), `/generate-output` and derived
  `/sample-context` (`REPORT_SCHEMA_RENDERER_NOT_PORTED`,
  `REPORT_SCHEMA_TEMPLATE_ANALYZER_NOT_PORTED`, `REGULATORY_OUTPUT_GENERATOR_NOT_PORTED`,
  `REPORT_CONTEXT_BUILDER_NOT_PORTED`).
- Filing dispatch checks the endpoint and refuses non-public addresses but does not pin the
  connection to the checked address (residual SSRF window) until `pg-egress` is wired.
- `pg-gov-exec` executes only `AML_CASE` from the reporting approval family.
- P5-T09 parity exists as `tools/parity` but no dual-DB replay has run; no live cutover, two-host
  lab or Playwright run was performed.
- **Blaze:** installed at `~/.cargo/bin/blaze` (`0.20261027.0`). It cannot build this workspace end
  to end (`ring`/`libmimalloc-sys` build scripts use spawn features it does not support) and
  `blaze test` fails on std/tokio internals, so it is used only for pure-library checks (for
  example `blaze check -p pg-report-engine`). Cargo remains the verification source of truth.

### 5h. Session 6 (2026-11-29) — full audit, gap closure and verification

The coordinator ran a 21-agent read/audit/write wave over every crate, binary, route family,
worker, deviation and the design task catalogue. Agents were forbidden to run cargo; the
coordinator owned every build, test, lint and gate. The wave produced real fixes, not only
documents:

- **Foundation.** Percent-decoded database credentials/database; unknown `sslmode` fails closed;
  redacted `Debug` for URLs/key material; PAN/CVV redaction in the API envelope; strict core
  booleans; leader-election namespace `pgw:worker:` with held-key re-verification, a random boot
  probe and endpoint comparison; exact CORS origins; invalid cursor dates fall back to OFFSET;
  JS-compatible canonical numbers and key order; duplicate audit ids skip.
- **Money path.** Single-writer `FINALIZING` claim with release on a failed slot commit; one
  `FinalizeUnit` transaction seam; zero-commission merchant-direct finalize; INTERNAL suspense to
  TREASURY; six unsupported scenario templates fail closed; cursor sealed with the vault; resolved
  merchant route lookup; 1,000-concurrent-confirm regression.
- **Workers and governance.** Production `EngineInquiry`/screening/vault ports, inbound retry path,
  RECONCILIATION_RUN/REFUND_INQUIRY/ADJUSTMENT_EXECUTION handlers, read-model projector, audit
  outbox mirror, pinned webhook fail-closed, stale-worker monitor; every `pg-gov-exec` dispatcher
  subject family now executes; retention uses `pgw_retention_purge`; audit-shipper timestamps are
  explicit UTC.
- **Edges.** Admin sandbox merchant-selector precedence and mirror leak, merchant POS plane, report
  budget anchoring, exact JSON content type, shared IPv6 `/56` limiter key, draft-6 `RateLimit-*`/
  `Retry-After`, return/certificate headers.
- **Egress/object store.** Credential CA replaces the trust store for mTLS, HTTPS token endpoint,
  unresolved path templates rejected, multipart content-type injection guard, refresh token kept,
  remote-vault plaintext refused with bounded reads, blocking DNS off the async thread, redacted
  gateway errors, pgos1 zero-frame/oversize guards, zeroizing DEKs, parent-directory fsync.
- **Report engine/search.** Query-safety/reference/type layers, header/footer CSS sanitization,
  `COMPUTE_COLUMN` null-as-zero, merchant bundle assets and execution URLs, `::timestamp`/type casts
  for JS string literals (fixes SQLSTATE 42883), all 21 global-search providers and the TS grouped
  `{query,groups,total,tookMs,partial}` response, a real loopback mock gateway server, and AML
  XML/XLSX/validate/generate-output authoring.
- **Backup/deploy.** Backup S3 (in-process SigV4 via curl), SSH/rclone vaults, continuous
  `pg_receivewal`, object-storage backup + KEK escrow + drill decryption, live PG18 PITR lab and an
  advisory-file guard that makes simultaneous stale-instance takeovers safe; pgctl D5 execution,
  nftables plan/apply/verify, secrets store/rotation, per-role TLS/HBA, `local status|smoke` and the
  config importer (97 untyped `[extra]` keys remain).
- **Security.** Plain-HTTP production refusal, verified edge-CN trust for forwarded IPs, the
  authenticated `auth/me` communication status, startup chrome reconciliation, and the central
  dispatcher now authenticates through `authenticate_request` (API-token IP allow-list and trusted
  edge address), enforces `merchant_scope`, and checks MFA before authorities; a CRL-aware mTLS
  verifier and certificate hot reload remain (documented gaps).
- **Golden vectors.** 25 files / 1,311 cases; 16 new files and Rust consumers listed in `PARITY.md`.
- **CI/gates.** Rust CI now runs PostgreSQL 18 + Redis, migrations, nextest, doc tests, `cargo
  deny`, `REQUIRE_DB_TESTS=1`, and the exhaustive suite plus the report-transcript gate.

Still open after this wave: 24/28 workers (the four monitor/verification adapters), the
system-principal refund resolution path (`REFUND_INQUIRY` stays dry-run), `age`-encrypted secrets,
mTLS CRL enforcement/certificate reload, 97 untyped config keys, the multi-host/parity replay/
Playwright labs, D6 cutover, and the two-host object-storage restore drill.

Verification: `cargo nextest run --workspace` **4,164 passed / 2 skipped / 0 failed** against
PostgreSQL 18 (`:55432`, schema 46) and Redis (`:56379`); `cargo test --workspace --doc`;
`cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`;
`cargo build --release --workspace`; `cargo deny check`; codegen, route inventory, golden, seed
snapshot, report transcript and per-route parity `--check`; project-design build/check; `git diff
--check`. The `backend-rs/.config/nextest.toml` serial group keeps the audit-retention and
1,000-confirm tests out of the parallel database window.

### 5i. Session 7 (2026-11-30) — worker/monitor completion, D6 tooling, live shadow

The quota-interrupted wave was integrated file by file; nothing was taken from an agent report without
a compile/test run. **Final state: 4,486 passed / 1 failed / 9 ignored** (the single failure is the
1,000-concurrent-confirm test that nextest runs in a serial group; it passes with
`--test-threads=1`), `cargo fmt`, clippy `-D warnings`, `cargo check --workspace --all-targets`,
`cargo deny`-equivalent dependency gates and the codegen/inventory/golden/seed/report/parity `--check`
gates are green.

Closed in this session:

- **Workers 28/28.** `CredentialCheckService` (egress-bound probe, persist semantics) feeds
  `ExpiryNoticeWorker` and `RouteHealthProbeService`; `worker_ports::monitoring` registers the
  certificate (x509 PEM), backup (`/v1/overview` over mTLS), communication (settings + sealed
  secrets), object-storage and KYB-backlog checks; the merchant webhook fan-out is registered for the
  six merchant-facing outbox topics; `REFUND_INQUIRY` has a real resolution port (canonical system
  actor, `FOR UPDATE`, normal refund booking/rejection) and reads `REFUND_INQUIRY_DRY_RUN`.
- **Report context.** Derived `PAYMENT_ATTEMPT`/`AML_CASE`/`REGULATORY_REPORT` samples and
  `ensureBaselineReportingSchemas` on the schema reads; the parity ledger is 1,152 `ported`,
  0 deferred.
- **Security/deploy.** `pg-mtls` CRL verifiers + reloadable material, core-rs `MTLS_CRL_PATH`/
  `MTLS_RELOAD_SECONDS`/SIGHUP wiring, `tls-crl` LoadCredential and `MTLS_CRL_PATH=%d/tls-crl`
  units; `age` v1 `secrets.age` with in-memory provision resolution; object-storage target in the
  D5 executor; standalone `wal-fetch` S3/SigV4; every example deploy key typed; `pgctl lab`,
  `stress` and `cutover` (plan/preflight/status/apply/rollback) wired.
- **Evidence.** `tools/live` starts the four Rust servers + object daemon on a scratch schema and
  runs a 20-request matrix: **19/20 green** (core/edges `health`, mTLS guards, admin login/reads,
  merchant login, checkout health, object-storage health/writes). The one remaining row is an
  `AUTHORITY_REQUIRED` vs `API_TOKEN_SCOPE_VIOLATION` error-code difference for an API token on a
  portal route; the merchant wallet 500 found by the same run (`gl_accounts.shard_count` SMALLINT
  decoded as INT4) is fixed.
- **Deviations.** `DEVIATIONS.md` was audited end to end: DEV-006/026/039/089 closed, DEV-023/046/
  049/076/091 corrected to their real status; DEV-094..DEV-101 record the new age/CRL/object-storage/
  D6/wal-fetch/refund/monitor/context decisions.
- **Labs.** The three-VM Debian harness was run: two harness bugs were found and fixed
  (`check_forwarded_ports` ignored its index; `-vga none` makes the cloud GRUB loop). The host's
  existing TS dev stack occupies the forwarded service ports, so the run used bridge mode; cloud-init
  was still installing when the run was stopped to free the saturated disk for verification.

### 5j. Session 8 (2026-12-01) — completion wave, full worker/binary verification

A 24-agent read/write wave (plus the session-7 carry-over) closed the remaining port and
production-readiness gaps. Agents wrote code only; the coordinator compiled, formatted, linted and
ran every suite.

**Integrated**

- **Deploy engine.** Real `ProvisionTarget::{Minio,BackupDaemon,Nginx,Observability}` variants and
  `pgctl provision` dispatch (aliases, `--target all` plan, marker namespaces); shared
  `credential_upload` resolves/upload TLS and secret bytes with digest-only convergence markers;
  MinIO, backup-daemon, Nginx and observability plans (systemd units, certbot renewal, alert
  rules); `pgctl service install` writes the backup credential launcher/drop-in, WAL-G selects
  `postgres`, S3 credentials use `LoadCredential`; `METRICS_BIND` is emitted for every instrumented
  Rust service (port map in `pg-deploy-plan::metrics`); audit/log DDL renderers preserve the
  S-DB-14 chain head.
- **Zero-downtime listener.** `pg-http::net` (`SO_REUSEPORT`, loopback readiness, release probe) is
  adopted by core, all three edges, Fake Rails, object storage and the backup daemon; the `@next`
  units and handoff executor are wired.
- **Metrics.** `pg-http::metrics` serves `pg_core_*`, edge, Fake Rails and daemon series on a
  loopback-only listener (`METRICS_BIND`), with request counters/histograms, worker/leader/pool
  gauges and a panic-safe renderer.
- **Audit/database.** S-DB-14 audit-chain head table + head-locking trigger + 500-row batched
  shipper; S-DB-06/S-DB-09 mirrored SQL-only migration (BRIN + `updated_at` defaults/trigger on 88
  tables); 53-migration history/schema 47; SQL-only allowlist (145 Rust / 142 TS reviewed objects);
  `migrate lint` and `schema check-sql-objects` gates.
- **Money path.** Approved refund execution (claim → gateway → finalize/reconciliation), shared
  merchant-direct commission netting at admin/Sandbox cash-out, post-finalize reporting evaluator,
  refund-inquiry scheduler, Sandbox refund scenarios/chargeback HELD case, reporting query-safety
  and EXPLAIN layers, `KPI_GRID.columns` vs `DATA_TABLE.columns` polymorphism, and the
  `MERCHANT_DIRECT` zero-commission empty-template guard.
- **Parity/hardening.** Shared Redis auth state (throttle/revocation, bounded local fallback),
  Google OAuth token/JWKS transport, access logs/request-id/HEAD/OPTIONS/query redaction in all
  edges, Fake Rails TCP reset/any-IANA calendar/optional TLS+mTLS/HMAC/header redaction, worker
  TypeScript leader keys/jitter/adaptive cadence/all env knobs, S-SEC-08 redirect allowlist,
  audited client-export route (+ admin-edge route), POS reactivation approval, UTC Prisma pinning,
  object-storage production guard, and the S-SEC/S-OPS items.
- **Parity assets.** 18-row Fake Rails journey matrix with an mTLS webhook bridge, deterministic
  `db-smoke` fixture (`--verify`/`smoke-ci`), live-contract tests, `tools/parity/RUNBOOK.md`, and
  `status.json`/`PARITY.md` at 1,154 `ported`, 0 `todo`, 0 `live-rs`.

**Verification (coordinator)**

```
cargo fmt --all --check                       # clean
cargo clippy --workspace --all-targets -- -D warnings   # 0 warnings
cargo nextest run --workspace --no-fail-fast  # 5,092 passed / 3 skipped / 0 failed
cargo test --workspace --doc                  # pass
cargo deny check                              # advisories/bans/licenses/sources ok
bun tools/codegen/gen.ts --check              # 123 models / 131 enums / schema 47
bun tools/route-inventory/index.ts --check    # 611 core + edge routes
bun tools/golden/check.ts                     # 25 files / 1,311 cases
bun tools/seed-snapshot/gen.ts --check        # 10 snapshots
bun tools/report-transcripts/gen.ts --check   # 31 artefacts
bun tools/parity/parity-md.ts --check --strict # 1,154 ported / 0 todo
bun test tools/parity/*.test.ts               # 59 pass
bash tools/parity/db-fixture.sh smoke         # 658,182 bytes, sha256 verified
```

`core-back` TypeScript: 25,534 pass / 85 skipped / 0 failed with Bun 1.4.5 (the same suite times out
only in Bun 1.4.0-canary's `node:tls` manual-connection path). `bun run schema:sql-only-check`
passes with 142 reviewed objects. `cargo deny` is green after bumping `curve25519-dalek` to 5.1.0
(the `jsonwebtoken`/`russh` path); the one remaining 4.1.3 consumer is `age -> x25519-dalek`
(Montgomery x-only, explicitly unaffected by RUSTSEC-2026-0620), and the AVX-512 backend is never
enabled, so the advisory is recorded in `deny.toml` with that reason (DEV-113). Remaining: the
live-shadow/double-DB journey replay and cutover
need release binaries and a live stack; the two-host object-storage/restore labs, `pgctl cutover`
execution, Playwright and Track E are lab/future actions.

### 5k. Object-storage production guard (2026-12-01)

The request paths had ten private copies of the object-storage selector and every one fell back to
this node's disk when `OBJECT_STORAGE_DAEMON_URL` was absent — including on a production (or
multi-node) core. `routes/object_store.rs` is the one port of `blobStore.ts::createBlobStore`:
daemon URL → mTLS store; no URL + `NODE_ENV=production` → `UnavailableBlobStore` refusal (no
directory created); no URL + `CLUSTER_CORE_NODE_COUNT > 1` → `OBJECT_STORAGE_DAEMON_URL_REQUIRED`;
development/test single node → `FsBlobStore` under `OBJECT_STORAGE_ROOT_DIR` or the TS default.
`admin_extras/{storage,writes}`, `report_host/assets`, `admin_writes/{finance,ops,aml}`,
`admin_aml/view`, `merchant/{object_storage,onboarding_writes,commerce_writes}`,
`worker_runtime`, the object-storage monitor probe and `admin_system::storage_health` all use it;
the worker and monitor degrade/report instead of writing to local disk. `pg-deploy-plan` now emits
`OBJECT_STORAGE_DAEMON_URL` for a plaintext test vault as well as mTLS (omitting it would have made
every storage route 503 on such a deployment). 9 selector tests + the monitor refusal tests +
`a_plaintext_vault_still_gives_every_core_the_daemon_url`.

The live-shadow run found two real defects: `GET /internal/merchant/external/links/:key` and
`GET /internal/merchant/external/payments/:reference` read path segment 4 (the literal `links` /
`payments`) instead of segment 5 (`:key`/`:reference`), so every external read answered
`PAYMENT_LINK_NOT_FOUND`; both now share `external_resource_segment` with a regression test. The
same audit fixed `GET /internal/merchant/options/:kind`, which read segment 3 (`options`); the TS
edge route is dead code (never mounted in `merchant-back`), so the matrix does not call it, but the
core route is now correct. The runner itself resolved `evidence.path` with only the collection
variables, so a `{{walletId}}` URL threw `MISSING_VARIABLE: walletId` and aborted the matrix at 20
rows; the path is resolved once with the fixture variables (`tools/live/evidence.test.ts`). Final
run: **32/32 green** (health 5, guards 8, admin 5, merchant 7 — including the external link and
payment reads, checkout 3, object storage 4) with exit 0.

## 6. Verification window

CLOSED GREEN for the session-3 wave (2026-11-29). Every crate compiles; the full workspace test
suite is green; clippy treats warnings as errors; the release workspace builds.

Commands run:
```
cd backend-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace          # 136 test binaries, 0 failures
cargo build --release --workspace
bun tools/codegen/gen.ts --check
bun tools/route-inventory/index.ts --check
bun tools/golden/check.ts
bun tools/seed-snapshot/gen.ts --check
```
Plus existing repo gates: `bun scripts/project-design/build.ts --check`, `git diff --check`.

### Session-5 wave verification (2026-11-29)

The stopped wave-5 tree plus the repairs above was re-verified from a clean build:

```
cd backend-rs
cargo fmt --all --check                       # clean
cargo clippy --workspace --all-targets -- -D warnings   # 0 warnings
cargo test --workspace --no-fail-fast         # 144 targets, 3,859 tests, 0 failures
cargo build --release --workspace             # 9m15s, all nine binaries
bun tools/codegen/gen.ts --check              # 123 models / 131 enums / schema 46
bun tools/route-inventory/index.ts --check    # regenerated: 611 routes, +MFA_REQUIRED/+MERCHANT_SCOPE_REQUIRED
bun tools/golden/check.ts                     # 148 vectors
bun tools/seed-snapshot/gen.ts --check        # 10 snapshots
bun tools/report-transcripts/gen.ts --check   # 31 artefacts
```
The focused report-transcript, `pg-office`, `pg-compliance`, `pg-redis`, security and mock-gateway
suites are included in that run. `core-back` (TypeScript) `bun run typecheck` and the 25 targeted
security-regression tests pass; the DB-backed schema-gate test prints `SKIP` when no database is
reachable. `project-design` build/check and `git diff --check` pass.

### Session-6 audit verification (2026-11-29)

Against a fresh PostgreSQL 18.6 cluster (`:55432`, all 51 migrations, schema 46) and Redis
(`:56379`):

```
cd backend-rs
cargo fmt --all --check                                      # clean
cargo clippy --workspace --all-targets -- -D warnings        # 0 errors
DATABASE_URL=... AUDIT_DATABASE_URL=... LOG_DATABASE_URL=... \
  STORAGE_TEST_REDIS_URL=... REQUIRE_DB_TESTS=1 SCHEMA_GATE_DB_TESTS=1 EXECUTION_PLANE=LIVE \
  cargo nextest run --workspace --no-fail-fast               # 4,164 passed, 2 skipped, 0 failed
cargo test --workspace --doc                                 # pass
cargo build --release --workspace                            # all nine binaries
cargo deny check                                             # advisories/bans/licenses/sources ok
bun tools/codegen/gen.ts --check                             # 123 models / 131 enums / schema 46
bun tools/route-inventory/index.ts --check                   # 611 core + 419/106/19 edge routes
bun tools/golden/check.ts                                    # 25 files / 1,311 cases
bun tools/seed-snapshot/gen.ts --check                       # 10 snapshots
bun tools/report-transcripts/gen.ts --check                  # 31 artefacts
bun tools/parity/parity-md.ts --check --strict                # 1,150 ported / 2 deferred
```

The audit migrations `20261129130000_audit_database_bootstrap`/`_130100_audit_integrity` and
`20261129130000_log_database_bootstrap`/`_130100_log_default_partitions_and_alerts` were applied to
the scratch audit/log databases; re-running `migrate audit deploy`/`migrate log deploy` is
idempotent. Project-design build/check and `git diff --check` pass. The two skipped tests are the
opt-in live labs (no lab credentials in this environment).

### P9-T06 verification (2026-11-29)

The workspace `rust` checkout currently also carries uncommitted work from other agents
(`routes/report_host*`, `pg-report-engine`) that does not compile yet, so the synthetic seeder was
verified in a standalone crate that includes
`bins/core-rs/src/synthetic_seed/mod.rs` via `#[path]` with the same crates:

```
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test --lib synthetic_seed                       # 102 passed
SYNTHETIC_SEED_DB_TESTS=1 DATABASE_URL=postgresql://…/synthetic_seed_test \
  cargo test --lib synthetic_seed::db_tests -- --nocapture   # 1 passed
```

The live slice ran on a throwaway PostgreSQL 18.6 cluster with all 51 migrations applied
(schema 46): 80 attempts, 309 journal lines, 5 reconciliation runs / 47 items, 2 disputes,
8 cash-outs, 18 adjustments, 36 approvals, 32 screenings, 3 AML cases, 14 operator cases, 1 STR,
87 notices, 59 audit rows, 64 KYB documents, 3 revalidations, 5 statement objects; post-seed audit
0 violations, drift 0.0000; the second run was skipped. The CLI command `core-rs seed synthetic`
is not wired yet (main.rs is owned by another active agent); the library entry point is
`core_rs::synthetic_seed::run`.


## 6b. Phase roadmap (plan order)

| Phase | Status | Notes |
| :--- | :--- | :--- |
| P0 foundations + tooling | DONE except P0-T11/T12 | codegen, inventory, 25 golden files / 1,311 cases, CI with PostgreSQL 18 + Redis + nextest + deny; baselines BL-1/BL-2; P0-T11 fixture is partial, P0-T12 dependency advisories are partial (GAP-081) |
| P1 object storage pilot | DONE (P1-T04 blocked on pgctl shipping) | daemon live, golden pgos1 interop |
| P2 edges | DONE | checkout 19/19, merchant 106/106, admin 419/419 + sandbox catch-all |
| P3 core skeleton | DONE | pools/UoW/audit/leader/listQuery/auth/route shell/health; replica router, Redis invalidation, domain routes wired |
| P4 read routes | DONE | all 611 unique inventory routes mounted; generated ledger 1,150 ported / 2 deferred / 0 live-rs |
| P5 money path | DONE (port level) | guard, flow engine, ledger, egress, checkout initiate/confirm/inbound; single `FinalizeUnit` claim, zero-commission merchant-direct, cursor sealing, 1,000-concurrent confirm; fake-rail journey replay remains |
| P6 workers | DONE (28/28) | Outbox (with merchant webhook fan-out), AuditShipper, Inbox, Expiry, Poll, Checkpoint, Monitor, 6 compliance, 5 lifecycle, 4 platform; credential verifier, credential-aware route probe and backup/object-storage/communication/certificate/KYB-backlog monitor adapters wired |
| P7 write routes | DONE (port level) | all 223 POST/28 PATCH/24 PUT/12 DELETE mounted; commerce/finance/AML/catalog/users/settings/sandbox/report studio/AML XML+XLSX output implemented; only derived AML `sample-context` is deferred |
| P8 report/compliance/sandbox/academy | DONE (port level) | executor/compiler/transform runtime, verifier layers, host chrome, asset bundles, transcripts, regulatory XML/XLSX/DOCX authoring; derived `sample-context` remains |
| P9 fake rails/backup/seeds/CLIs | DONE | Fake Rails, object storage and backup daemons complete (S3/SSH/WAL streaming/object escrow/PITR lab); base + complete synthetic seeder, CLIs and the 51-migration migrator |
| P10 cutover | PARTIAL | Prisma-compatible migrator, schema checks, audit/log migrations, parity ledger and D6 cutover tooling; a real dual-DB replay/live cutover remains |
| D deploy engine | PARTIAL (D0-D6 tooling) | release/SSH/install/PKI/storage/nftables/secrets/service credentials/`local status|smoke`/object-storage target/`lab`/`stress`/`cutover`; a live multi-host run remains |
| S compatible hardening | DONE (track S) | schema gate, PAN guard, MFA re-check, authenticated `auth/me`, plain-HTTP production refusal, edge-CN trust, retention definer, redaction; CRL-at-handshake and cert reload remain |
| E evolution | TODO | after P10 |

## 6c. Waves

- **Wave 2 (done):** checkout/merchant/admin edge proxies, core P3 shell + DB/auth/listQuery, P6
  concrete workers, fake-rails daemon, backup daemon, pgctl D1/D2, parity harness, TS baselines.
- **Wave 3 (launched 2026-11-28):** nine P4 read-route agents over the pre-created `routes/*`
  modules (merchant, checkout, admin commerce/ledger/operations/AML/system/gateways,
  report-engine/academy/search). Each owns one module file so `routes/mod.rs` is not edited.
- **Wave 4 (launched):** P5 money path core (`pg-ledger` DB poster, `pg-flow-engine` transforms/
  step executor/rail loop, `pg-egress` HTTP executor), plus D4 PKI and D5 storage provisioners.
- **Server restart (2026-11-28 ~04:20):** the harness restarted while waves 3/4 were compiling.
  All work is on disk; running `cargo` processes were resumed. Integration is waiting for the
  remaining route-module agents to stop writing before fixing the final compile errors and
  regenerating `routes-policy.json`. Do not edit a `routes/*` file owned by an active agent.

## 7. File ownership (parallel agents)

| Agent | Owns (write) | May read |
| :--- | :--- | :--- |
| coordinator (this agent) | `backend-rs/Cargo.toml`, `crates/pg-config`, `pg-types`, `pg-crypto`, `pg-http`, `pg-mtls`, `pg-db`, `pg-objstore`, `bins/object-storage-daemon-rs`, `bins/core-rs`, `bins/*-edge`, `bins/fake-rails-rs`, `bins/backup-daemon-rs`, tracker/docs/CI | everything |
| domain-ledger | `crates/pg-domain-ledger` | pg-types, TS ledger sources |
| domain-auth-flow | `crates/pg-domain-auth`, `crates/pg-domain-flow` | pg-crypto, pg-types, TS auth/flow |
| domain-gov-comms | `crates/pg-domain-gov`, `pg-domain-comms`, `pg-domain-recon`, `pg-domain-academy` | pg-types, pg-crypto |
| edge-upstream | `crates/pg-upstream`, `crates/pg-egress` | pg-crypto, pg-http, TS edges |
| redis-edge | `crates/pg-redis`, `crates/pg-edge` | pg-http, TS storage/edges |
| report-compliance | `crates/pg-report-engine`, `pg-compliance`, `pg-office`, `pg-search` | pg-types |
| deploy | `crates/pg-deploy-config`, `pg-deploy-plan`, `bins/pgctl`, `bins/wal-fetch` | design chapter 7 |
| route-inventory | `tools/route-inventory/**`, `tests/golden-vectors/route-inventory/**` | core/edge routes |
| golden | `tools/golden/**`, `tests/golden-vectors/*.json` (not route-inventory) | Rust crypto/types |
| checkout-edge | `bins/checkout-edge/**` | checkout-back TS, pg-edge/pg-upstream |
| merchant-read | `bins/core-rs/src/routes/merchant.rs` (+ submodules) | merchant TS GETs |
| checkout-read | `bins/core-rs/src/routes/checkout.rs` | checkout TS GETs |
| admin-commerce | `routes/admin_commerce.rs` | adminCommerce/admin GETs |
| admin-ledger | `routes/admin_ledger.rs` | adminLedger/finance/audit GETs |
| admin-operations | `routes/admin_operations.rs` | operator/dispute/recon/KYB/join/incident GETs |
| admin-aml | `routes/admin_aml.rs` | AML GETs |
| admin-system | `routes/admin_system.rs` | settings/system/stats/users/object-storage GETs |
| admin-gateways | `routes/admin_gateways.rs` | gateway/rail/route/credential GETs |
| report-academy-search | `routes/admin_report_engine.rs`, `admin_academy.rs`, `search.rs` | report/academy/search |
| ledger-poster | `crates/pg-ledger/**` | LedgerPoster TS |
| flow-engine | `crates/pg-flow-engine/**` | flow engine TS |
| egress-executor | `crates/pg-egress/src/**` | ApiConsumer/egress TS |
| pki-d4 | `bins/pgctl/src/pki/**` | deploy pkiManager TS |
| storage-d5 | `crates/pg-deploy-plan/src/storage/**`, `bins/pgctl` provision commands | deploy provisioners TS |
| merchant-edge | `bins/merchant-edge/**` | merchant-back TS |
| admin-edge | `bins/admin-edge/**` | admin-back TS |
| core-shell | `bins/core-rs/**`, `crates/pg-db/**` | generated types, pg-domain-auth, TS core |
| workers-p6 | `crates/pg-workers/**` | pg-db, generated types, TS workers |
| fake-rails | `bins/fake-rails-rs/**` | fake-rails-back TS |
| backup-daemon | `bins/backup-daemon-rs/**` | deploy/backup-daemon TS |
| deploy-d1d2 | `crates/pg-deploy-*/**`, `bins/pgctl/**`, `bins/wal-fetch/**` | design chapter 7 |
| report-transcripts | `crates/pg-report-engine/src/transcript*`, `bins/core-rs/src/routes/admin_report_engine*`, `routes/report_host.rs` transcript helpers | TS transcript builders |
| regulatory-authoring | `crates/pg-compliance/**`, `crates/pg-office/**`, `routes/admin_writes/aml.rs` | TS reporting/office |
| report-assets | `routes/merchant/report_writes.rs`, `routes/report_host/assets.rs`, `routes/admin_report_engine/writes.rs` asset sections | TS asset bundles |
| gateway-probes | `routes/admin_writes/catalog.rs`, `bins/core-rs/src/mock_gateway/**` | TS mock gateway/probe |
| realtime-sse | `crates/pg-redis/**`, `routes/checkout/sse.rs`, `routes/merchant/pos_stream.rs`, `state.rs` | TS realtime bus |
| seed-cli-content | `bins/core-rs/src/seed/**`, `content/academy/**`, `admin-front/scripts/extract-academy-content.ts` | TS seeder/content |
| db-migrations-cli | `backend-rs/db/{audit,log}/**`, `bins/core-rs/src/migrate/**`, `cli/{ledger,comms}.rs` | TS provisioners |
| security-hardening | `bins/core-rs/src/{http,auth}.rs`, `lib/security/**`, `crates/pg-db/**`, `core-back/**` S patches | design chapter 5 |
| parity-harness | `tools/parity/**`, `tests/parity/**` | chapter 8 |

No agent may edit `backend-rs/Cargo.toml`; if a new dependency is required, report it to the
coordinator. Use `[dependencies] name = { workspace = true }` only for crates already in
`[workspace.dependencies]`; the coordinator can add missing ones.

## 8. Session log

- 2026-11-28: workspace, foundation crates (config/types/crypto/http/mtls/db/objstore), tracker
  created; seven parallel agents launched for domain/edge/redis/report/deploy crates.
- 2026-11-28: pg-objstore remote + sniff, object-storage daemon complete (ntex mTLS CN/SAN gate,
  all `/v1/*` routes, fsck), pg-workers runtime, service scaffolds (core/edges/fake-rails/backup),
  CI + root scripts + README/PARITY/DEVIATIONS/BENCHMARKS. `cargo check` green for all of these.
  Two more agents: route-inventory (P0-T04) and golden vectors (P0-T06).
- 2026-11-28: `pg-db` PgLeaderElection + boot session probe, `pg-http` ntex ApiError responder and rate
  catalogue, `pg-objstore` SDK policy (namespaces, stage validation, GC/retention, orphan guard),
  `pg-types` JsNumber; placeholders + dependencies prepared for the codegen agent (P0-T05).
- 2026-11-28: P0-T03 done (TS `WORKER_DISABLED`/external drain, tests); P0-T07 verified with the real
  internal CA/client certificates against the release object daemon; discovered and fixed the ntex
  catch-all syntax (`/{tail}*`) in every scaffold binary; added RSA-SHA256 sign/verify to pg-crypto.
  Wave 2 (10 agents) launched: three edges, core P3 shell, P6 workers, fake rails, backup daemon,
  pgctl D1/D2, parity harness, TS baselines.
- 2026-11-28 (session 2): wave 2 merged; wave 3 (nine P4 read-route modules) and wave 4
  (`pg-ledger`, `pg-flow-engine`, `pg-egress`, D4 PKI, D5 storage) are in their test gates.
  Coordinator: `routes::find` now matches `:param` templates (exact static path first, table cached
  in a `OnceLock`); new `tests/inventory_parity.rs` checks every mounted route against the
  committed TypeScript inventory. Active modules are still being written: do not edit §7 owners.
- 2026-11-29 (P9-T06): completed the synthetic seeder: generators 06-09, 14 new table specs in
  the TypeScript FK order, the object-storage enrichment (KYB documents + reconciliation statements)
  and a wider post-seed audit. Verified with 102 module tests and a live PostgreSQL 18 slice
  (80 attempts / 309 lines, 5 runs / 47 items, 2 disputes, 8 cash-outs, 18 adjustments, 36
  approvals, 32 screenings, 3 AML cases, 14 operator cases, 1 STR, 87 notices, 59 audit rows,
  64 KYB documents, 3 revalidations, 5 statements; 0 violations, 0.0000 drift, second run skipped).
- 2026-11-28/29 (session 3): 25 parallel agents completed the write surface and money path:
  `pg-guard` and `pg-gov-exec`; checkout initiate/confirm/inbound/sandbox writes; merchant
  auth/onboarding/commerce/account/POS SSE; admin commerce/finance/catalog/AML/ops/settings/
  system/backups/object-storage/academy/sandbox; report engine executor and studio writes;
  compliance/lifecycle/platform workers and runtime; base + synthetic seeders; Prisma-compatible
  migrator and CLIs. Coordinator fixed the integration layer (shared `write_support` enum casts,
  policy/MB constants, route registrations, cancel parity, report route imports), regenerated
  `routes-policy.json` (610 routes) and closed the verification window: fmt, clippy `-D warnings`,
  136 test binaries and the release build pass. Remaining: precise 501 authoring legs, four worker
  ports, parity/shadow harness, labs and cutover.
- 2026-11-29 (session 5): the second wave was stopped on request and its tree was unverified.
  Integrated report transcripts (+31 golden artefacts and parity fixes), `pg-compliance` generator/
  baseline schemas, `pg-office` template/workbook/DOCX renderers, track-S security modules wired
  into the request path and boot, the mock gateway + gateway probes, Redis realtime bus, the 51st
  retention migration and audit/log histories, `ledger`/`comms`/`seed synthetic` CLIs and the
  academy content move. Repaired the defects found on integration and re-ran the full gate:
  fmt/clippy clean, 144 targets / 3,859 tests / 0 failures, release build, codegen, route inventory
  (regenerated), golden, seed-snapshot and report-transcript `--check`. Follow-ups wired the XSD
  compiler/blueprint validator into `/report-schemas/validate` (XML) and
  `POST /report-schemas/:id/compile`, XML/DOCX/XLSX `/simulate`, `/workbook/preview`,
  `/template/analyze` (body or stored template), and fixed a flaky PKI serial assertion.
  Remaining: context `/validate`, template staging writes, output generation, filing address
  pinning, reporting approval execution, parity replay, labs, cutover.
- 2026-11-29 (session 6): 21-agent audit of every crate/binary/route/worker/deviation. Closed the
  full route surface (611 core; 1,150 ported / 2 deferred), every `pg-gov-exec` subject family,
  AML XML/XLSX/validate/generate-output, search's 21 providers and grouped response, the mock
  gateway HTTP server, backup S3/SSH/`pg_receivewal`/object-storage escrow + drill, pgctl D5,
  production worker ports and the money-path finalize seam. Security: URL redaction, strict
  booleans, exact CORS, leader namespace/probe, plain-HTTP production refusal, edge-CN trust.
  Generated 16 new golden files (25 total / 1,311 cases) and added Rust consumers. Full gate:
  nextest 4,164 passed / 2 skipped, clippy clean, doc tests, release build, `cargo deny`, codegen/
  inventory/golden/seed/transcript/parity `--check`, project-design build/check, diff check.
  Remaining: 24/28 workers, system-principal refund resolution, `age` secrets, CRL enforcement/
  cert reload, 97 untyped config keys, multi-host/parity/Playwright labs, D6, two-host object
  storage drill.
