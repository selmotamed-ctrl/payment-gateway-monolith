# Chapter 10 — Retiring the TypeScript Backend Codebase

> **Status:** ACTIVE retirement plan (2026-12-01), grounded in a full repository audit of branch `rust-completion` (`b6a8dd21+working-tree`).
> **Part of:** `design/14-rust-port/porting_to_ntex_rust.md` (Master Plan v2).
> **Canonical tracking part:** `project-design/parts/09-future-and-unimplemented/05-rust-ntex-port.md`.
> **Audience:** the engineer or AI agent executing Phases P10 (`P10-T01`–`P10-T10`) and D6–D7 (`D6-T01`–`D7-T01`) to safely cut over to Rust, decouple every monorepo consumer, archive history, and delete the legacy TypeScript backend and deploy workspaces.

---

## 1. Executive Summary & Core Principle

### 1.1 Why "Ported in Code" ≠ "Safe to Delete"

As of 2026-12-01, the Rust workspace (`backend-rs/`) has ported the entire functional backend surface: all 9 server/daemon binaries build, 611 unique core routes and all 544 edge routes are mounted, all 28 background workers are registered, `pg-report-engine`/`pg-compliance`/`pg-office`/`pg-search`/`fake-rails-rs`/`backup-daemon-rs`/`object-storage-daemon-rs` are implemented, 53 Prisma-compatible migrations + 5 audit/log migrations live in `backend-rs/db/`, and 5,092+ workspace tests pass.

However, a repository-wide static and operational audit shows that **deleting the TypeScript backend workspaces today would immediately break CI, release builds, documentation gates, unit tests, UAT Studio, `pgctl` itself, local/Codespaces startup, and unverified production assumptions**. Five concrete blocker classes must be closed in order before a single TS directory is removed:

1. **Zero live operational and benchmark proof:** `0 / 1,154` routes are `live-rs`; `backend-rs/BENCHMARKS.md` has zero Rust runtime measurements (`BL-1`..`BL-9`, targets `S1`–`S8` unverified); no dual-DB parity replay, Playwright live run, two-host backup/object-storage restore drill, or multi-host `pgctl` lab run has completed end to end.
2. **Parity ledger:** `backend-rs/tools/parity/status.json` marked 2 implemented routes (`POST /internal/admin/audit/client-export` and `POST /api/v1/admin/audit/client-export`) as `todo`, blocking `pgctl cutover` with `PARITY_TODO`; both were marked `ported` and the ledger regenerated on 2026-12-01 (0 todo).
3. **Hard code/test/tool couplings into TS backend paths across the entire monorepo:**
   - Inside `backend-rs/` itself (`pg-deploy-config` panics without `deploy/deploy.env.example`; `pgctl stress` shells out to `bun deploy/deploy.ts` and `pm2 jlist`; `pgctl pki dev` & `pgctl local` default to `core-back/certs`).
   - Across `backend-rs/tools/` (8 tool families importing 30+ TS modules and scanning TS source trees), `scripts/project-design/build.ts` (validating **989** strict TS frontmatter paths across **53** canonical parts and parsing Prisma/TS sources), `scripts/` (6 shell/TS launchers), `tests/unit/` (3 files breaking CI `tests-workspace`) + `tests/e2e/admin/academy-live.ts`, `uat-studio/server/dataControl.ts` (14 direct + 6 transitive TS recipes), `admin-front/scripts/extract-academy-content.ts` (actively recreating `core-back/content/academy/` via `COMPAT_MIRROR`), `.devcontainer/post-create.sh`, and `.github/workflows/{ci,release}.yml`.
4. **Incomplete `pgctl` operational surface vs `deploy/`:** Missing unified `pgctl apply|preflight|verify|status|seed|backup|logs`, SPA frontend build + `runtime-config.js` distribution (`deploy/lib/frontendBuild.ts`), multi-host remote rolling `deploy`/`rollback`, 4+ lab gates + Rust open-loop checkout-stress HDR load generator, `pgctl local down|--codespaces` + Postgres/Redis bootstrap, and the `deploy/test/ci-workflows.test.ts` port.
5. **Incomplete Prisma retirement (`P10-T01`):** Missing `db/schema-snapshot.sql`, `core-rs migrate new|reset|resolve`, true DB-introspection `core-rs schema codegen` replacing `tools/codegen/gen.ts`, and Rust-native discovery of newly introduced unmanaged SQL objects.

This document specifies the **complete, ordered, verifiable plan** (`Phases R0–R9`) to close every blocker, prove production readiness, decouple every consumer, rewrite documentation and CI, archive the legacy codebase with immutable git tags, and delete the TS backends cleanly with zero regressions.

---

### 1.2 Scope Boundary: Retire vs Freeze vs Keep

| Disposition | Workspaces / Paths | Rationale & End-State Owner |
| :--- | :--- | :--- |
| **RETIRE (Delete in R7)** | `core-back/`, `admin-back/`, `merchant-back/`, `checkout-back/`, `fake-rails-back/` | Replaced by `backend-rs/bins/{core-rs,admin-edge,merchant-edge,checkout-edge,fake-rails-rs}` and `backend-rs/db/`. Tagged `ts-backend-final` before deletion. |
| **RETIRE (Delete in R7, first)** | `deploy/` (incl. `deploy/backup-daemon/`, `deploy/object-storage-daemon/`, `deploy/test-matrix/`, `deploy/stress/`, `deploy/provisioners/`, `deploy/templates/`) | Replaced by `backend-rs/bins/{pgctl,backup-daemon-rs,wal-fetch,object-storage-daemon-rs}`. Tagged `ts-deploy-final` before deletion. |
| **RETIRE (Delete in R4/R7)** | TS-oracle generators in `backend-rs/tools/{codegen,golden,route-inventory,seed-snapshot,report-transcripts,spec-transcript}/` and TS-launching modules in `backend-rs/tools/parity/` | Replaced by Rust-native generators (`core-rs schema codegen`, `core-rs routes export`, `core-rs schema check-sql-objects`) and frozen regression fixtures. |
| **FREEZE & KEEP (Immutable Rust Fixtures)** | `backend-rs/tests/golden-vectors/*.json` (27 files, 1,523 cases), `backend-rs/tests/golden-vectors/route-inventory/*.json`, `backend-rs/bins/core-rs/src/seed/data/*.json` (10 snapshots), 31 report authoring transcripts, spec-importer JSON schema snapshot | **NEVER DELETE.** They preserve byte-level compatibility proof against pre-retirement TS formats forever; protected by a SHA-256 manifest + Rust integration tests. |
| **KEEP (Remains TypeScript/Bun)** | `admin-front/`, `merchant-front/`, `checkout-front/`, `fake-rails-front/`, `packages/ui/` (`@pg/ui`), `companion-app/`, `uat-studio/`, `tests/` (Playwright/Vitest), `scripts/project-design/`, `scripts/ui-*.ts`, `scripts/generate-ui-icons.ts`, `scripts/release/sbom.ts` | Frontends, design system, Android companion, UAT Studio, browser/UI test suites, and documentation tooling stay TypeScript/Bun. Only their TS-backend couplings are rewritten. |
| **KEEP (Rust Workspace)** | `backend-rs/`, `db/` (or `backend-rs/db/` — see RD-02), `content/` (or `backend-rs/content/` — see RD-02), `backend-rs/tools/{live,allocator-bench}/`, `backend-rs/tools/lab/vm/` (retargeted to `pgctl lab`) | Sole production backend, schema, deploy engine, and operational CLI codebase. |

---

## 2. Baseline Inventory & Retirement Footprint (Audited 2026-12-01)

### 2.1 Workspace Footprint & Replacement Map

*(Clean Disk excludes `node_modules`, `target`, `generated`, `dist`, `.turbo`; Rust inline `#[cfg(test)]` modules are counted in Src LOC.)*

| Legacy Workspace | Total Disk | Clean Disk | Src Files | Src LOC | Test Files | Test LOC | Rust Replacement | Current Readiness |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- | :--- |
| `core-back/` | 582 MB | 12 MB *(+14 MB `generated/`)* | 398 | 141,469 | 269 | 71,472 | `bins/core-rs` + 25 crates + `db/` | 611/611 routes mounted, 28/28 workers, seeds/migrator/CLIs done; 0 live-rs, 0 benchmarks |
| `admin-back/` | 58 MB | 1.1 MB | 53 | 11,426 | 21 | 7,994 | `bins/admin-edge` + `pg-edge` + `pg-upstream` | 419/419 routes + sandbox catch-all ported (102 tests); 0 live-rs |
| `merchant-back/` | 57 MB | 600 KB | 38 | 5,302 | 16 | 3,370 | `bins/merchant-edge` | 106/106 routes ported (153 tests); 0 live-rs |
| `checkout-back/` | 56 MB | 408 KB | 18 | 2,560 | 11 | 2,258 | `bins/checkout-edge` | 19/19 routes ported (179 tests); 0 live-rs |
| `fake-rails-back/` | 56 MB | 664 KB | 48 | 6,676 | 8 | 1,502 | `bins/fake-rails-rs` | 20 rails, chaos, portal, SSE, accounts/clearing ported (86 tests); no live Playwright run |
| `deploy/` *(incl. `backup-daemon`, `object-storage-daemon`, `test-matrix`, `stress`)* | 54 MB | 2.6 MB | 73 | 25,871 | 58 | 13,259 | `bins/pgctl`, `bins/backup-daemon-rs`, `bins/wal-fetch`, `bins/object-storage-daemon-rs` | Daemons ported (275+10+daemon tests); `pgctl` missing orchestrator/SPA/lab-stress parity & live multi-host runs |
| **Total Retired** | **~863 MB** | **~17.4 MB** | **628** | **193,304** | **383** | **99,855** | **`backend-rs/`** *(35 MB clean, 863 src files / 641,594 LOC, 110 test files / 57,632 LOC)* | **Code-ported; certification, decoupling & cutover remain** |

### 2.2 `core-back/scripts/` Complete Disposal Map

Every utility script in `core-back/scripts/` must have an explicit Rust replacement or explicit retirement record before deletion:

| Legacy Script (`core-back/scripts/`) | Disposition | Rust Replacement / Target | Action Required Before R7 |
| :--- | :--- | :--- | :--- |
| `create-admin.ts` + `createAdminPlan.ts` | Replaced | `core-rs admin create` | Verified; wire into `uat-studio` and docs |
| `create-dev-users.ts` + `devUsersPlan.ts` | Replaced | `core-rs admin dev-users` | Verified; wire into `uat-studio` and `pgctl local` |
| `generate-mtls-certs.ts` | Replaced | `pgctl pki dev` | Change default output dir from `core-back/certs` to `.local/certs` |
| `backfillOperatorCases.ts` | Replaced | `core-rs cases backfill` | Verified; wire into `uat-studio` |
| `bootstrapCommunication.ts` | Replaced | `core-rs comms bootstrap` | Verified; wire into `uat-studio` |
| `checkLegacyEvidence.ts` | Replaced | `core-rs audit legacy-evidence` | Verified; wire into `uat-studio` |
| `auditCurrencyMismatches.ts` | Replaced | `core-rs audit currency-mismatch` | Verified; wire into `uat-studio` |
| `checkSqlOnlyObjects.ts` | Replaced (partial) | `core-rs schema check-sql-objects` | Add unmanaged-object discovery for *new* SQL-only objects (R3-T04) |
| `repair-journal-default-partition.ts` | Replaced | `core-rs ledger repair-default-partition` | Verified |
| `rehearse-migrations-pglite.ts` | Replaced | `core-rs migrate rehearse` | Uses real PostgreSQL 18 (stronger than PGlite) |
| `seedOperatorCaseShowcase.ts` | **Retired (`P9-T07`)** | Replaced by `core-rs seed synthetic` | Remove recipe from `uat-studio/server/dataControl.ts:161-166` |
| `prepare-databases.sh` | **Must Port/Move** | Move to `scripts/prepare-databases.sh` (or `pgctl local prepare-db`) | Currently called by `uat-studio` & `tests/README.md`; decouple from `core-back/` (R4-T07) |
| `scrubLegacyNotificationCodes.ts` | **Audit & Decide (RD-05)** | Added 2026-11-30; one-off data hygiene script | Either port to `core-rs audit scrub-legacy-notifications` or run to completion in prod before R2 and document retirement |

### 2.3 Database & Content Asset Parity Snapshot

| Asset | Legacy TS Path | Current Rust Path | Status (2026-12-01) | Retirement Gap |
| :--- | :--- | :--- | :--- | :--- |
| Main SQL migrations | `core-back/prisma/migrations/` (53 dirs) | `backend-rs/db/migrations/` (53 dirs + `migrations.sha256` + `lint-baseline.json`) | **Byte-identical** (`diff -rq` = 0 diffs; latest `20261130140000_db_integrity_hardening`) | Decide top-level `db/` vs `backend-rs/db/` (RD-02); bundle in release archive (no `CARGO_MANIFEST_DIR`) |
| SQL-only allowlist | `core-back/prisma/sql-only-objects.allowlist.json` (142, no hashes) | `backend-rs/db/sql-only-objects.allowlist.json` (145, all MD5-fingerprinted) | Rust is strictly stronger (GAP-076) | Add discovery of new unmanaged objects |
| Schema definition | `core-back/prisma/schema.prisma` (189 KB) + `schemaVersion.ts` (v46) | None (`db/schema-snapshot.sql` missing) | **BLOCKER** — `tools/codegen/gen.ts` & `scripts/project-design/build.ts` still parse `schema.prisma` | Implement `db/schema-snapshot.sql` + DB-introspection `core-rs schema codegen` (R3) |
| Audit & Log DDL | Inline in `deploy/provisioners/auditAndLogDbProvisioner.ts` | `backend-rs/db/audit/migrations/` (3) + `backend-rs/db/log/migrations/` (2) | Complete & verified idempotent | Ensure `pgctl` runs `core-rs migrate audit|log deploy` on live hosts |
| Base seeds | `core-back/prisma/seed*.ts` | `backend-rs/bins/core-rs/src/seed/data/*.json` (10 snapshots, 360 KB) | Snapshots match TS | Freeze snapshots as Rust fixtures; retire `tools/seed-snapshot/gen.ts` |
| Synthetic seeder | `core-back/prisma/syntheticSeeder/` | `backend-rs/bins/core-rs/src/synthetic_seed/` (24 files) | Ported + DB-tested | Run semantic parity comparison vs TS once in R1 before retiring TS |
| Academy content | `core-back/content/academy/{catalog,exam-bank}.json` | `backend-rs/content/academy/{catalog,exam-bank}.json` | **Byte-identical** | Remove `COMPAT_MIRROR` in `admin-front/scripts/extract-academy-content.ts`; retarget `tests/` |

### 2.4 Open Deviations & Stale Ledger Items Requiring Closure

| Item | Current State | Retirement Impact | Target Phase |
| :--- | :--- | :--- | :--- |
| `tools/parity/status.json` `audit/client-export` (2 rows) | Marked `todo` even though implemented; fixed 2026-12-01 (`0 todo`) | Unblocks `pgctl cutover` | **R0-T01 (done)** |
| `backend-rs/PARITY.md:41` | Still claims "97 untyped `[extra]` keys remain" (contradicts `DEV-026` empty allow-list) | Documentation drift | **R0-T01** |
| `tools/live` matrix | 32/32 pass on the release binaries (2026-12-01); the earlier 19/20 API-token row was a stale binary and is fixed in `routes/mod.rs` | Keep 32/32 green on every release binary | **R1-T01 (done)** |
| `DEV-031` | `RusshTransport` tested only via scripted mock, never live `sshd` | High deployment risk | **R1-T06** |
| `DEV-048` | `backup-daemon-rs` shells out to system `zstd` CLI | Document `zstd` host prerequisite in `pgctl preflight` / OS bootstrap | **R0-T03** |
| `DEV-049` | `wal-g` / `barman` engines never tested on a live host | Must pass lab drill if those engines are supported | **R1-T05** |
| `DEV-051` | `checkout-edge` shares one `reqwest` pool (no separate 64/128 SSE pool) | Verify under `BL-7` (5k concurrent SSE streams); split pool if degraded | **R1-T03** |
| `DEV-058` | Egress token endpoint HTTPS relaxation / 5xx single retry | Confirm owner sign-off as accepted parity deviation | **R0-T02** |
| `DEV-097` / `DEV-103` | D5/D6 provisioners, `lab`, `stress`, `cutover` never executed live | Must complete real multi-host lab + staging cutover | **R1-T06** |
| `DEV-098` | Standalone `wal-fetch` S3 downloads raw object only (not pg-native encrypted envelope) | Verify PITR restore drill uses daemon subcommand or extend `wal-fetch` | **R0-T02 / R1-T05** |
| `DEV-102` / `S-OPS-02` | `/metrics` loopback wiring on edges & backup daemon still finishing | Complete before `pgctl watch` / Prometheus alert verification | **R0-T02** |
| `DEV-108` | `.github/workflows/release.yml` never executed on a real tag | Execute staging tag `v0.0.0-rc.1` dry-run (`publish: false`) | **R1-T07** |

---

## 3. Exhaustive Coupling & Blast-Radius Matrix

Every non-backend file in the repository that references TS backends or `deploy/` is catalogued below with its exact failure severity and required decoupling edit.

### 3.1 Inside `backend-rs/` (Rust Code & Tests)

| File & Lines | Severity | Current TS Dependency | Decoupling Action | Phase |
| :--- | :--- | :--- | :--- | :--- |
| `backend-rs/crates/pg-deploy-config/src/import_env.rs:2385-2386, 2568` | **HARD BREAK** | Unit tests read `../../../deploy/deploy.env.example` with `.expect(...)` | Copy frozen fixture to `crates/pg-deploy-config/tests/fixtures/deploy.env.example` and update paths | R4-T02 |
| `backend-rs/bins/pgctl/src/stress/context.rs:665, 680, 862` | **HARD BREAK** | `pgctl stress` spawns `bun deploy/deploy.ts --env=...` and `pm2 jlist` | Rewrite `pgctl stress` to invoke `pgctl` native deploy/provision and `systemctl` | R0-T05 |
| `backend-rs/bins/pgctl/src/pki/commands.rs:916-920` | **HARD BREAK** | `pgctl pki dev` checks `core-back/` + `deploy/` and writes to `<repo>/core-back/certs` | Detect repo via `.git` + `backend-rs/Cargo.toml`; default cert dir to `.local/certs` (with `--out` override) | R4-T02 |
| `backend-rs/bins/pgctl/src/commands_local.rs:523, 3003` | **HARD BREAK** | `detect_repo_root` checks `core-back/package.json`; cert fallback looks in `core-back/certs` | Default to `backend-rs/Cargo.toml` and `.local/certs` | R4-T02 |
| `backend-rs/bins/pgctl/src/cutover/exec.rs:422, 973` | **SOFT / DEAD CODE** | Runs `pm2 restart` for TS worker handover during coexistence | Keep during R2 cutover; remove TS coexistence branch in R7 (or gate behind `--legacy-ts` deprecation) | R7-T01 |
| `backend-rs/bins/core-rs/src/migrate/{history.rs:205,auditlog.rs:146,schema_check.rs:759}` | **PACKAGING RISK** | Defaults migration/allowlist paths to `env!("CARGO_MANIFEST_DIR")/../../db/...` (build-host path) | Bundle `db/` in release tarball (`share/db/`) and resolve relative to executable `/opt/pg/current/share/db` + `PG_MIGRATIONS_DIR` env before `CARGO_MANIFEST_DIR` fallback | R0-T06 |
| `backend-rs/bins/core-rs/src/migrate/history.rs:473` | **SOFT** | Test compares against `core-back/prisma/migrations` if present | Remove TS directory comparison test in R7; rely on `migrations.sha256` | R7-T02 |
| `backend-rs/crates/pg-mtls/src/lib.rs:74` & `bins/core-rs/src/config.rs:272` | **STALE HINT** | Error messages mention `bun run generate-mtls-certs` | Point solely to `pgctl pki dev` (`S-OPS-03`) | R0-T02 |
| `backend-rs/crates/pg-domain-comms/src/sms.rs:39` | **DO NOT TOUCH** | Wire header constant `"core-back/notification-webhook/v1"` | **Keep verbatim** — external SMS webhook signature contract (RD-07) | — |

### 3.2 `backend-rs/tools/**` (8 Tool Families)

| Tool Directory | Severity | Current TS Imports / Reads | Disposition & Replacement | Phase |
| :--- | :--- | :--- | :--- | :--- |
| `tools/codegen/` (`gen.ts:40-41,60-61`) | **HARD BREAK** | Reads `core-back/prisma/schema.prisma`, `schemaVersion.ts` | Replace with DB-introspection `core-rs schema codegen` (R3-T03); delete `tools/codegen/` in R7 | R3-T03 / R7 |
| `tools/golden/` (`generate.ts`, `check.ts`, `lib/{extra-vectors,flow-transitions,outbox-payloads}.ts`) | **HARD BREAK** | Imports 30+ TS modules across `core-back/`, `deploy/backup-daemon/`, `fake-rails-back/` + reads 7 TS files | **Keep the 27 JSON vector files in `tests/golden-vectors/` forever**; add `MANIFEST.sha256` immutability verifier; delete TS generator scripts in R7 (RD-01) | R4-T01 / R7 |
| `tools/route-inventory/` (`index.ts:959-1663`) | **HARD BREAK** | Scans `{core,admin,merchant,checkout,fake-rails}-back` & `deploy/{backup,object-storage}-daemon` | Keep committed `tests/golden-vectors/route-inventory/*.json` as historical baseline; move live route-policy CI check to `core-rs routes check` + edge/fake-rails route self-checks; delete TS scanner in R7 | R4-T01 / R7 |
| `tools/seed-snapshot/` (`gen.ts:23-181`) | **HARD BREAK** | Imports/hashes 8 files in `core-back/prisma/` & `core-back/engine/` | Freeze 10 JSON snapshots in `bins/core-rs/src/seed/data/` as Rust-owned source of truth; delete TS snapshot diff script in R7 | R4-T01 / R7 |
| `tools/report-transcripts/` (`gen.ts:39-56`) | **HARD BREAK** | Imports 5 TS SDK/Studio modules from `core-back/` | Freeze 31 golden transcript artefacts (already verified by `bins/core-rs/tests/report_transcripts.rs` — never overwrite released transcripts per `AGENTS.md`); delete TS generator in R7 | R4-T01 / R7 |
| `tools/spec-transcript/` (`gen.ts:25-32`) | **HARD BREAK** | Imports `specSchema.ts`, `TranscriptBuilder.ts`, `zod` from `core-back/` | Freeze committed spec-importer JSON schema & transcript golden fixture; delete TS generator in R7 | R4-T01 / R7 |
| `tools/parity/` (`binaries,core-auth,core-pki,database-prep,edge-launcher,core-launcher,dual-db-replay,replay,planner-fixture`) | **HARD BREAK** | Spawns TS core/edges, Prisma migrate/seed, `generate-mtls-certs.ts`; imports `deploy/lib/{configSchema,hostPlanner}` | Keep `db-fixture.{sh,ts}`, `fake-rails-launcher.ts`, `webhook-bridge.ts`, `normalize.ts` (for Rust-vs-Rust regression & smoke fixtures); retire TS-launching modes and `planner-fixture.ts` in R7 | R4-T01 / R7 |
| `tools/lab/vm/` (`matrix.sh:45-49`, `render-configs.sh:35,54`, `lab.json:2`) | **HARD BREAK** | Invokes `cd deploy && bun run test-matrix:*` and references `deploy/test-matrix/machines.schema.json` | Retarget to `pgctl lab validate|plan|bootstrap|run|teardown` and `pgctl lab schema` | R4-T02 |
| `tools/live/` & `tools/allocator-bench/` | **CLEAN** | Pure Rust binary & OpenSSL harness | Keep as permanent live-stack smoke & allocator benchmark tools | Keep |

### 3.3 `scripts/**`

| Script | Severity | Current TS Dependency | Action | Phase |
| :--- | :--- | :--- | :--- | :--- |
| `scripts/project-design/build.ts` (+ `check.ts`) | **HARD BREAK** | 989 frontmatter path checks; 7 TS `blueprint.md` outputs; reads `schema.prisma`, `schemaVersion.ts`, `core-back/prisma/migrations`, 16 TS route files, `deploy/deploy.env.example`, 6 TS env schemas, 7 TS test dirs | Rewrite generators to source from `db/`, `backend-rs/bins/core-rs/routes-policy.json`, `pgctl config schema`, Rust env registries, and `backend-rs/**/*.rs` tests | R5-T01 |
| `scripts/run-benchmarks.sh` | **HARD BREAK** | `cd core-back && bun test test/storage-engine/...` | Rewrite to execute Rust storage/ledger/backup benchmarks (`cargo bench`, `pgctl bench ledger`, `pg-db`/`pg-ledger` perf suites) | R4-T07 |
| `scripts/run-exhaustive-suite.sh` | **HARD BREAK** | Runs `bun test` in 8 TS backend workspaces + TS `backend-rs/tools/*` + `deploy-localhost.sh` | Rewrite to run Rust (`cargo nextest`, `cargo deny`, `core-rs` schema/migration/route checks), frontends, `@pg/ui`, `tests/`, `companion-app`, `uat-studio`, `project-design` | R4-T07 |
| `scripts/deploy-localhost.sh` | **HARD BREAK** | Runs Prisma/seeds/certs in `core-back` and PM2 over 5 TS backends | Replace with thin wrapper calling `pgctl local up` (or retire and document `pgctl local up`) | R4-T07 |
| `scripts/codespaces-start.sh` | **HARD BREAK** | Installs & spawns 6 TS processes + Prisma + `core-back/certs` | Replace with Rust-native launcher backed by `pgctl local up --codespaces` | R4-T07 |
| `scripts/install-packages.sh` | **HARD BREAK** | `PROJECTS` array includes 8 TS backend/deploy workspaces | Remove TS backend entries; keep `packages/ui`, 4 frontends, `tests`, `companion-app`, `uat-studio` | R4-T07 |
| `scripts/drop-database.sh` | **SOFT** | Optionally reads `deploy/deploy.env` | Read `pgctl.toml` / env defaults instead | R4-T07 |
| `scripts/codespaces-smoke.ts`, `scripts/release/*`, `scripts/ui-*.ts` | **CLEAN** | Pure HTTP or Rust release verification or frontend UI audit | Keep (verify `codespaces-smoke.ts` against Rust binaries in R1) | Keep |

### 3.4 `tests/**`

| File & Lines | Severity | Current TS Dependency | Action | Phase |
| :--- | :--- | :--- | :--- | :--- |
| `tests/unit/platform-settings.test.ts:2` | **HARD BREAK** (breaks CI `tests-workspace`) | `import { platformSettings } from "../../core-back/prisma/platformSettingsSeed"` | Read committed JSON snapshot `backend-rs/bins/core-rs/src/seed/data/platform_settings.json` | R4-T03 |
| `tests/unit/ui-authorities.test.ts:2-7` | **HARD BREAK** (breaks CI `tests-workspace`) | Imports 4 functions from `../../core-back/lib/auth/uiAuthorities` | Port server-side authority map checks into Rust unit tests in `pg-domain-auth`/`core-rs`; have `tests/unit/ui-authorities.test.ts` assert frontend UI authority consumers against a Rust-exported golden fixture | R4-T03 |
| `tests/unit/academy-content.test.ts:11-12, 62` | **HARD BREAK** (breaks CI `tests-workspace`) | Reads `core-back/content/academy/{exam-bank,catalog}.json` | Point to canonical `content/academy/` (or `backend-rs/content/academy/`) | R4-T03 |
| `tests/e2e/admin/academy-live.ts:62` | **HARD BREAK** (breaks live E2E) | Reads `../../../core-back/content/academy/exam-bank.json` | Point to canonical `content/academy/exam-bank.json` | R4-T03 |
| `tests/README.md` | **DOCS** | References TS backend tests, `prepare-databases.sh`, `core-back/certs`, `deploy/deploy.env` | Rewrite for Rust test commands, `pgctl local`, and `scripts/prepare-databases.sh` | R5-T04 |
| `tests/playwright*.config.ts`, `tests/e2e-live/`, `tests/vitest.config.ts` | **CLEAN (HTTP ONLY)** | Frontend previews + HTTP against `PG_*_URL` / ports `4101–4104` | Verify full suite green against Rust binaries in R1 | R1-T02 |

### 3.5 `uat-studio/**`

| File & Lines | Severity | Current TS Dependency | Action | Phase |
| :--- | :--- | :--- | :--- | :--- |
| `uat-studio/server/dataControl.ts:118-194, 258-277, 300-305` | **HARD BREAK** | **14 allowlisted CLI recipes** run directly in `cwdRelative: "core-back"` (`prisma`, `seed*`, `create-admin`, `create-dev-users`, `syntheticSeeder`, `seedOperatorCaseShowcase`, `backfillOperatorCases`, `bootstrapCommunication`, `generate-mtls-certs`, `checkSqlOnlyObjects`, `checkLegacyEvidence`, `auditCurrencyMismatches`, `prepare-databases.sh`) | Retarget all 13 active recipes to `core-rs` / `pgctl` / `scripts/prepare-databases.sh`; drop retired `seedOperatorCaseShowcase` recipe | R4-T05 |
| `uat-studio/server/dataControl.ts:196-242` | **INDIRECT BREAK** | **6 allowlisted verification recipes** invoke `tools/parity/replay.ts`, `tools/report-transcripts`, `tools/codegen`, `tools/route-inventory`, `tools/golden`, `scripts/project-design/build.ts` | Replace TS-oracle recipes with Rust-native checks (`core-rs schema codegen --check`, `core-rs routes check`, `cargo nextest`, `scripts/project-design/check.ts`) | R4-T05 |
| `uat-studio/server/dataControl.ts:848, 1086-1089`, `catalog/*.ts`, `test/server.test.ts:77`, `README.md` | **DOCS / TESTS** | Operator guidance strings and test assertions referencing `core-back` commands | Update commands and test assertions to `core-rs` / `pgctl` | R4-T05 |

### 3.6 Frontends, `@pg/ui`, and `companion-app/`

| Workspace / File | Severity | Current TS Dependency | Action | Phase |
| :--- | :--- | :--- | :--- | :--- |
| `admin-front/scripts/extract-academy-content.ts:36, 44-47, 936-941` | **SILENT RECREATION** | `COMPAT_MIRROR = true` writes to `core-back/content/academy/` and `mkdirSync` recreates `core-back/`! | Remove `LEGACY_ACADEMY_DIR` and `COMPAT_MIRROR` logic; write exclusively to canonical `content/academy/` (or `backend-rs/content/academy/`) | R4-T04 |
| `admin-front`, `merchant-front`, `checkout-front`, `fake-rails-front` (`vite.config.ts`) | **CLEAN (HTTP ONLY)** | Dev proxies point to localhost `4101–4104` | Works identically with Rust edges & `fake-rails-rs`; zero code imports; zero `@prisma/client` deps | Keep |
| `packages/ui/`, `companion-app/` | **CLEAN** | Zero TS backend file dependencies (`companion-app/scripts/sync-content.ts` overrides academy paths) | Keep; optionally refresh prose in Guide/Academy/Companion (see RD-06) | Keep |

### 3.7 CI/CD Workflows & Devcontainer

| File | Severity | Current TS Dependency | Action | Phase |
| :--- | :--- | :--- | :--- | :--- |
| `.github/workflows/ci.yml` — `design` (`:33-34`) | **HARD BREAK** | Runs `scripts/project-design/{build,check}.ts` | Passes once R5 updates `build.ts` and parts | R6-T01 |
| `.github/workflows/ci.yml` — `rust-tools` (`:45-59`) | **HARD BREAK** | Installs `core-back` and runs 5 TS generator `--check` scripts | Replace with Rust-native checks (`core-rs migrate lint`, `schema check-sql-objects`, `schema codegen --check`, `routes check`, `db/schema-snapshot.sql` diff, golden-vector SHA-256 manifest check) | R6-T01 |
| `.github/workflows/ci.yml` — `core-back` (`:150-224`) & `backend` (`:226-256`) | **HARD BREAK** | Typechecks and tests 8 TS backend/deploy workspaces | Remove both jobs in R6 once `rust` job is authoritative and TS backends enter deletion | R6-T01 |
| `.github/workflows/ci.yml` — `tests-workspace` (`:276-291`) | **INDIRECT BREAK** | Runs `tests/unit/*` (3 files importing `core-back`) | Fixed by R4-T03 | R4-T03 |
| `.github/workflows/ci.yml` — `codespaces` (`:317-366`) | **HARD BREAK** | Boots TS `core-back` via `./scripts/codespaces-start.sh start core` | Switch to Rust `core-rs` via `pgctl local up --codespaces --profile core` (keep mTLS rejection + idempotency checks!) | R6-T01 |
| `.github/workflows/release.yml` — `gates` (`:271-292`) | **HARD BREAK** | Installs `core-back` and runs 5 TS generator `--check` scripts | Replace with Rust-native checks matching `ci.yml` | R6-T02 |
| `.devcontainer/post-create.sh:23-37` | **HARD BREAK** | Installs 8 TS backend workspaces, runs Prisma migrate/generate and `generate-mtls-certs` | Install Rust toolchain (from `backend-rs/rust-toolchain.toml`), `cargo-nextest`, `cargo-deny`, `zstd`; bootstrap DB/certs with `core-rs migrate deploy` + `pgctl pki dev`; install only frontend/test/UI Bun workspaces | R4-T08 |
| `.devcontainer/{devcontainer.json,docker-compose.yml}` | **STALE CONFIG** | Lists `Prisma.prisma` extension, TS comments | Replace with `rust-lang.rust-analyzer`, `tamasfe.even-better-toml`, Rust `target/` volume cache | R4-T08 |

### 3.8 Canonical Documentation, Runbooks & Agent Rules

| Area | Scope | Action | Phase |
| :--- | :--- | :--- | :--- |
| `project-design/parts/**/*.md` | **62 / 65** parts reference TS paths; **53 / 65** have **989** existence-checked frontmatter paths (`542` `code:` + `447` `tests:`) | Rewrite frontmatter and as-built sections to point to `backend-rs/` & `db/`; move `05-rust-ntex-port.md` out of `09-future-and-unimplemented/` | R5-T02 |
| Generated `*/blueprint.md` | 7 TS blueprints (`core-back`, `admin-back`, `merchant-back`, `checkout-back`, `fake-rails-back`, `deploy`, `deploy/backup-daemon`) | Replace in `scripts/project-design/build.ts` with Rust blueprints (`backend-rs/blueprint.md` or per-binary); delete TS ones with their directories | R5-T01 / R7 |
| `docs/**` (4 files) | `architecture/object-storage-engine.md`, `runbooks/object-storage-operations-and-dr.md`, `developer/platform-settings.md`, `developer/rust-release.md` | Replace `deploy.env`/`deploy.sh`/`core-back` instructions with `pgctl.toml`/`pgctl`/`core-rs` | R5-T03 |
| Root repo & agent docs | `AGENTS.md`, `CLAUDE.md`, `README.md`, `CONTRIBUTING.md`, `.rules`, `.opencode/{compaction-context.md,plugins/compaction.ts}`, `.gitignore` | Update project map, verification commands, architecture diagrams, and onboarding instructions to Rust-only backend; drop TS backend commands | R5-T04 |

---

## 4. Master Phased Retirement Roadmap (Phases R0–R9)

```mermaid
flowchart TD
    R0["R0: Ledger Hygiene, Track S Finish & pgctl Completion"]
    R1["R1: Parity Proof, Benchmarks S1-S8, Soak/Chaos & Lab Certification"]
    GATE_A{"GATE A: Certified for Production Cutover"}
    R2["R2: Production Cutover, Port Reclaim 4000/4005 & 30-Day Cold Standby"]
    R3["R3: Prisma Retirement — DB Introspection Codegen & Schema Snapshot"]
    R4["R4: Decouple Tests, UAT Studio, Frontends, Tools, Scripts & Devcontainer"]
    R5["R5: Rewrite project-design Generator, 53 Canonical Parts & Docs"]
    R6["R6: CI & Release Pipeline Cutover (Dry-Run Before Deletion)"]
    GATE_B{"GATE B: Zero Remaining TS Dependencies & Green CI"}
    R7A["R7a: Tag ts-deploy-final & Delete deploy/ (D7-T01)"]
    R7B["R7b: Tag ts-backend-final & Delete *-back/ + TS Generators (P10-T09)"]
    R8["R8: Clean-Checkout Verification, Supply-Chain Audit & Sign-Off"]
    R9["R9: Track E Evolution Unlocked"]

    R0 --> R1 --> GATE_A --> R2
    R0 --> R3
    R3 --> R4 --> R5 --> R6
    R2 --> GATE_B
    R6 --> GATE_B
    GATE_B --> R7A --> R7B --> R8 --> R9
```

> **Parallelism insight:** Engineering work for **R3** (Prisma retirement), **R4** (monorepo decoupling), and **R5** (documentation generator & parts rewrite) can proceed on preparation branches **in parallel with R1/R2** (staging certification and the 30-day production cold-standby soak) so that once the 30-day production watch window clears, **R6–R8** execute cleanly within days instead of weeks.

---

### Phase R0 — Ledger Hygiene, Residual Track S Closure & `pgctl` Feature Completion

**Goal:** Eliminate every code-level blocker that prevents running certification, production cutover, or operating without `deploy/`.

1. **Reconcile parity ledger & docs (`R0-T01`):**
   - Update `backend-rs/tools/parity/status.json` for `POST /internal/admin/audit/client-export` and `POST /api/v1/admin/audit/client-export` from `todo` → `ported`, then run `bun backend-rs/tools/parity/parity-md.ts` so `status.json` and `tools/parity/PARITY.md` report `0 todo, 0 deferred, 0 scaffold` and `pgctl cutover` preflight unblocks.
   - Fix stale line in `backend-rs/PARITY.md:41` (remove obsolete "97 untyped `[extra]` keys remain" note) and sync the `DEV-094`..`DEV-108` entries into the audit summary table in `backend-rs/DEVIATIONS.md`.
2. **Close residual Track S & deviation items (`R0-T02`):**
   - Finish `S-OPS-02` (`/metrics` loopback endpoints on `admin-edge`, `merchant-edge`, `checkout-edge`, `backup-daemon-rs` — `DEV-102`).
   - Apply `S-OPS-03`: update startup certificate hints in `crates/pg-mtls/src/lib.rs:74` and `bins/core-rs/src/config.rs:272` to `pgctl pki dev`.
   - Execute `db/audits/constraint-candidates.sql` against staging/prod snapshots and land `S-DB-07` (`NOT VALID` FKs/CHECKs + separate `VALIDATE CONSTRAINT` migration).
   - Resolve `DEV-098` (`wal-fetch` S3 pg-native encrypted envelope handling or document daemon-mediated restore path) and sign off `DEV-058` in `DEVIATIONS.md`.
   - Audit `core-back/scripts/scrubLegacyNotificationCodes.ts` (RD-05): either port into `core-rs audit scrub-legacy-notifications` or run to completion in all environments and mark retired.
3. **Complete `pgctl` operational parity with `deploy/` (`R0-T03`..`R0-T05`):**
   - **Unified operator CLI (`R0-T03`):** Wire missing top-level orchestration commands from Chapter 7 §3: `pgctl init`, `pgctl apply` (converging storage + services + Nginx + verification), `pgctl preflight` (SSH/sudo, tools incl. `zstd` per `DEV-048`, disk/memory/clock skew, port classification), `pgctl verify` (full superset of `healthVerifier.ts`), `pgctl status`, `pgctl db migrate|status|rehearse|dump|promote`, `pgctl seed base|fake-rails|synthetic`, `pgctl backup trigger|drill|status`, and `pgctl logs`.
   - **Frontend SPA build & `runtime-config.js` (`R0-T04`):** Port `deploy/lib/frontendBuild.ts` into `pgctl` (`--skip-build` / `--rebuild` cache stamps, parallel Bun builds of the 4 SPAs, `runtime-config.js` injection with `ADMIN_SHOW_CHECKLISTS` / `ADMIN_SHOW_HELP_PANELS` and portal URLs, inclusion under `frontends/<portal>/dist` in release archives or SSH upload).
   - **Remote rolling `deploy`/`rollback` & `SO_REUSEPORT` zero-downtime handoff (`R0-T04`):** Wire `--execute` on remote hosts in `pgctl deploy` and `pgctl rollback` with `--rolling-batch`, `@next` systemd template unit swap (`D3-T02`), private health probe, drain ≤ 10 s, and post-deploy `watch` auto-rollback.
   - **Decouple `pgctl stress`, finish `pgctl lab` & `pgctl local` (`R0-T05`):**
     - Remove `bun deploy/deploy.ts` and `pm2 jlist` from `bins/pgctl/src/stress/context.rs:665-680, 862`; drive all 11 stress scenarios natively through `pgctl` + `systemd`.
     - Add remaining lab gates to `GateId::all()` (reaching full 12 TS + 5 new Chapter 7 gates) and implement the Rust open-loop coordinated-omission-safe checkout-stress load generator with HDR histograms (`D6-T01`).
     - Complete `pgctl local down`, `--codespaces` mode, and local PostgreSQL/Redis readiness bootstrap (`D6-T03`).
4. **Fix packaged binary asset resolution (`R0-T06`):**
   - Remove runtime dependence on `env!("CARGO_MANIFEST_DIR")` in `bins/core-rs/src/migrate/{history,auditlog,schema_check}.rs`. Ship `db/` inside `pg-release-*.tar.zst` at `share/db/` and resolve in priority order: `--dir` CLI flag → `PG_MIGRATIONS_DIR` env → `<exe_dir>/../share/db/` → `CARGO_MANIFEST_DIR/../../db/` (dev fallback only).

**Phase R0 Exit Gate:** `pgctl` can execute a full fresh + update + rollback deploy (including frontend SPAs) with zero references to `deploy/deploy.ts` or `pm2` in its Rust execution paths; `status.json` has `0 todo`.

---

### Phase R1 — End-to-End Parity Proof, Benchmarks & Certification (The Evidence Gate)

**Goal:** Convert "code ported" into irrefutable empirical proof across parity, E2E browsers, benchmarks (`S1`–`S8`), soak, chaos, DR drills, and multi-host deployment.

1. **Automated Parity & Live-Shadow Suite (`R1-T01`):**
   - Build fresh release binaries (`cargo build --release --workspace`).
   - Run full `backend-rs/tools/parity/RUNBOOK.md`:
     - Edge pair TS-vs-Rust (`replay.ts --edge-pair=ts-rs` across `admin`, `merchant`, `checkout`) → **0 diffs**.
     - Core read replay (`dual-db-replay.ts --skip-journeys`) → **0 diffs**.
     - Dual-DB write replay + semantic DB diff across all critical write scenarios (checkout OTP/redirect/QR/embedded/cancel/refund/chargeback, governance approvals, onboarding, cash-out, adjustments, reconciliation, report studio) → **0 ledger/balance/audit/outbox diffs**.
     - Full Fake Rails journey matrix (`dual-db-replay.ts --journeys all`) → 100% of runnable rails pass; every skip explicitly verified as a documented emulator limit.
     - Live-shadow matrix (`tools/live/run.ts`) → **20/20 green** (confirming `API_TOKEN_SCOPE_VIOLATION` passes on fresh binary).
   - Run TS-vs-Rust semantic comparison of `core-rs seed base`, `core-rs seed fake-rails`, and `core-rs seed synthetic` (same profile & seed) verifying zero invariant/database audit differences.
2. **Browser E2E & UAT Studio Proof Against 100% Rust Stack (`R1-T02`):**
   - Boot the full Rust stack (`core-rs` Live + Sandbox, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `object-storage-daemon-rs`, `backup-daemon-rs`) and frontends.
   - Run `tests/playwright.live.config.ts` (`E2E_LIVE=1`), `tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts`, `tests/e2e/admin/academy-*.spec.ts`, `scripts/codespaces-smoke.ts`, and representative UAT Studio journeys.
   - Any frontend contract mismatch is fixed in Rust before proceeding.
3. **Benchmarks `BL-1`..`BL-9` & Targets `S1`–`S8` (`R1-T03`):**
   - Run and append results to `backend-rs/BENCHMARKS.md` on identical hardware to TS baselines:
     - `BL-1` Ledger postings (`S1`: ≥ 4,500 postings/s single core node; `S2`: ≤ 1.0 ms app CPU/posting).
     - `BL-2` Storage engine (UoW p95, shard query, audit append + verify; compare vs TS 27/27 baseline).
     - `BL-3` Checkout initiate/confirm open-loop stress (`S3`: ≥ 2,000 TPS at p95 < 35 ms; 0 oversells).
     - `BL-4` Edge overhead via `oha` (`S4`: ≤ 0.3 ms p50, ≤ 1.5 ms p99).
     - `BL-5` Hot GETs (merchant payments/links, admin attempts, global search, ledger account).
     - `BL-6` Memory RSS/PSS (`S5`: ≤ 35% of TS at identical load).
     - `BL-7` 1k/5k concurrent SSE streams (`DEV-051` check: ≤ 16 KiB/stream, ≤ 100 ms latency).
     - `BL-8` Worker throughput (outbox relay, merchant webhook fan-out, batched audit shipper).
     - `BL-9` Deploy outage window (`pgctl stress noop-redeploy` target: **0 ms** single-node via `SO_REUSEPORT`).
   - Run `S-DB-12` synchronous replication latency benchmark (`BL-1`/`BL-3` with `synchronous_standby_names = 'ANY 1'`).
   - Evaluate `P10-T07` (PGO — keep only if ≥ 5% gain) and `P10-T08` (`io_uring` edge runtime) and record decisions in `DEVIATIONS.md` / `TRACKER.md`.
4. **72-Hour Soak & Chaos Certification (`R1-T04`):**
   - 72 h soak at 60% of measured Rust max TPS with realistic mixed traffic + all 28 workers; verify `S6` (< 5% RSS growth after hour 1, zero FD growth) and `S7` (zero unexpected 5xx, hourly invariant gates green: system equation drift = 0, shard checkpoints, `verify_audit_chain()`, slot consistency, 0 parked outbox, 0 DEFAULT-partition rows).
   - Full chaos suite (PG primary kill/restart, Patroni switchover, Redis down 2 min, 500 ms replica lag, core kill under load, object-storage disk full, hot cert rotation + CRL revocation, edge↔core partition, clock skew alarm).
5. **Cross-Implementation Backup, PITR & Object-Storage DR Drills (`R1-T05`):**
   - Restore a **TS-produced** backup with `backup-daemon-rs` + `wal-fetch` (full + PITR + object-storage blob decrypt/parity).
   - Restore a **Rust-produced** backup with TS `deploy/backup-daemon` (proving emergency rollback compatibility during R2).
   - Two-host object-storage backup/escrow/restore drill (closing `GAP-067` / `GAP-077` live evidence).
   - Live WAL-G / Barman drill if non-pg-native engines are retained (`DEV-049`).
6. **Multi-Host `pgctl` Lab Certification (`R1-T06`):**
   - Run `pgctl lab` across `single-host`, `split`, `replicated`, and `ha` topologies over real `sshd` (`RusshTransport`, closing `DEV-031`), proving fresh provision, update, rolling batch, rollback, `nftables` auto-revert lockout test, storage TLS negative tests (`verify-full`, Redis ACL), and PKI hot rotation without restarts.
7. **Security & Signed Release Dry-Run (`R1-T07`):**
   - Run IDOR test matrix, TLS negative tests, secrets-in-logs scan (`/proc/*/environ` + journald check proving `LoadCredential=` isolation), and `cargo deny check`.
   - Execute `.github/workflows/release.yml` on a pre-release tag (e.g., `v0.0.0-rc.1`, `publish: false`) to prove end-to-end deterministic build, SBOM, minisign signing, and `scripts/release/verify.sh` (`DEV-108`).

**GATE A (Certified for Production Cutover):** All S1–S8 targets measured and passed (or explicit owner sign-off recorded in `project-design/TRACKER.md`), 72 h soak/chaos/DR drills green, 20/20 live-shadow + Playwright E2E green, and signed release verified.

---

### Phase R2 — Production Cutover, Port Reclaim & 30-Day Cold-Standby Window

> **Dev-only shortcut (2026-12-01).** When the installation has no production traffic or data, the
> duration/risk controls of R2 can be waived by the owner: tag TS (`ts-dev-final`), stop its
> backends, start the Rust backends against the same database and run the real smoke/E2E suite. The
> implemented path is `scripts/dev-cutover-to-rust.sh` plus
> `docs/runbooks/dev-cutover-to-rust.md`; it still keeps TS restartable and does not delete it.
> Deletion remains gated by R4-R6 (tests, UAT Studio, scripts, CI, docs).

**Goal:** Move 100% of production traffic, workers, and daemons to Rust reversibly, then prove sustained stability before permanently deleting TS code.

1. **Pre-Cutover Preparation (`R2-T01`):**
   - Import production `deploy.env` into `pgctl.toml` + `secrets.age` via `pgctl config import`; run `pgctl config validate` and `pgctl plan --json`; enrol all production hosts via `pgctl hosts enrol` (pinned SSH host keys).
   - Deploy signed Rust release side-by-side (`impl = "both"`: TS core on `4000/4005`, `core-rs` on `4010/4015`) with empty route table (`default: ts`) and `WORKER_ENABLED_LIST=""` on Rust.
2. **Progressive Strangler Cutover (`R2-T02`):**
   - **Step 1 — Daemons:** Cut over `object-storage-daemon-rs` (`:4095`), `backup-daemon-rs` (`:4090`), and `fake-rails-rs` (staging/sandbox `:4104`); observe 24–48 h and confirm backup drill green.
   - **Step 2 — Edges:** Switch `checkout-edge`, `merchant-edge`, `admin-edge` to `impl = "rs"` (still routing 100% to TS core pool); observe 24 h; rehearse rollback once in staging.
   - **Step 3 — Read Routes:** Move GET route groups through `shadow` (24 h production, 0 diffs) → `rs` (`fallback: ts` initially) in batches (merchant → checkout → admin reads → search/academy/reports).
   - **Step 4 — Money Path & Write Routes:** Cut over checkout initiate/confirm/inbound/SSE, then merchant writes, admin writes, governance, report studio, regulatory authoring, and sandbox (`fallback: none` on writes to prevent double execution).
   - **Step 5 — Workers (28/28):** Hand over singleton and queue workers via `pgctl workers handover <name> --to rs` (shared advisory lock contention, then add worker to TS `WORKER_DISABLED`). Once all 28 are Rust, set `WORKER_BACKGROUND_JOBS_DRAINED_EXTERNALLY=true` on TS core.
   - Record every cutover group in `backend-rs/tools/parity/status.json` (`ported` → `live-rs`) and `project-design/TRACKER.md`.
3. **7-Day All-Rust Production Soak (`R2-T03`, `P10-T04`):**
   - Zero rollbacks for 7 consecutive days with 100% of routes (`1,154/1,154 live-rs`) and 28/28 workers on Rust.
   - Daily invariant verification (ledger drift = 0, shard checkpoints, `verify_audit_chain()`, slot consistency, outbox/job lag, backup drills).
4. **Port Reclaim & TS Process Shutdown (`R2-T04`, `P10-T05`):**
   - Stop TS core (`pm2 stop pg-core-back pg-core-sandbox`) and disable PM2 autostart on backend nodes.
   - Deploy a `pgctl` release moving `core-rs` from `4010/4015` to canonical `4000/4005` and switching all edges to `impl = "rs"` with single-pool `CORE_RS_BACK_URLS` → `CORE_BACK_URLS` (`default: rs`, route table retired or trivial).
   - Run `pgctl verify` + live smoke checks.
5. **30-Day Cold-Standby Observation Window (`R2-T05`, `P10-T09` prerequisite):**
   - Keep TS release artefacts cold on disk (stopped, never started) for 30 calendar days across at least one full monthly operational cycle (month-end journal partition rollover, monthly/quarterly regulatory reporting, monthly statement schedules, commission netting, full + incremental backup/restore drills, and certificate renewal).
   - Provision at least one fresh staging/DR host purely via `pgctl` with **no Bun / Node / PM2 installed** (`P10-T03`).
   - Run `S-DB-08` 14-day index-usage collection (`db/audits/index-usage.sql`) during this window.
   - At Day 30 with zero TS rollbacks and clean invariants, record formal **Retirement Sign-Off** in `project-design/TRACKER.md`.

---

### Phase R3 — Schema, Migrations & Codegen Ownership Transfer (Prisma Retirement — `P10-T01`)

**Goal:** Sever every remaining build-time and operational dependency on `core-back/prisma/schema.prisma`, `schemaVersion.ts`, and Prisma CLI.

1. **Finalize Canonical `db/` & `content/` Layout (`R3-T01`, RD-02):**
   - Execute the agreed layout decision (recommended: keep `backend-rs/db/` and `backend-rs/content/` or promote both to top-level `db/` and `content/` as written in Master Plan §6 — pick one and update all relative paths once, consistently).
   - Confirm `db/migrations/` (53+ migrations), `db/audit/migrations/` (3+), `db/log/migrations/` (2+), `db/sql-only-objects.allowlist.json`, `db/audits/`, and `migrations.sha256` are the sole authoritative schema sources.
2. **Complete `core-rs migrate` Operational Subcommands & `db/schema-snapshot.sql` (`R3-T02`):**
   - Implement `core-rs migrate new <name>` (scaffolds timestamped directory + lock/statement timeout header + updates `migrations.sha256` + runs `migrate lint`), `core-rs migrate resolve --applied|--rolled-back <name>` (for incident recovery of `_prisma_migrations`), and `core-rs migrate reset` (gated behind `ALLOW_DESTRUCTIVE_RESET=1` + non-production refusal).
   - Implement `core-rs schema snapshot [--out db/schema-snapshot.sql] [--check]` running normalized `pg_dump --schema-only` against a freshly migrated scratch database and checking deterministic equality in CI.
   - Commit the initial `db/schema-snapshot.sql` and verify `core-rs migrate status --json` agrees 100% with `_prisma_migrations` on live and sandbox databases.
3. **Replace Prisma-Based Codegen with Live-DB Introspection (`R3-T03`):**
   - Extend `core-rs schema codegen` (currently only comparing `pg_catalog` against `report-schema-catalog.json`) to generate all Rust artefacts directly from a migrated PostgreSQL 18 schema:
     - `backend-rs/crates/pg-types/src/generated/enums.rs`
     - `backend-rs/crates/pg-types/src/generated/models.rs`
     - `backend-rs/crates/pg-types/src/generated/meta.rs` (including `REQUIRED_SCHEMA_VERSION`, `updated_at` metadata, ID kinds, JSON nullability)
     - `backend-rs/tools/codegen/report-schema-catalog.json` (moved to `backend-rs/crates/pg-report-engine/data/report-schema-catalog.json` or `db/report-schema-catalog.json`)
   - **Equivalence proof:** Diff the output of `core-rs schema codegen` against the final Prisma-based `tools/codegen/gen.ts` output across all 123 models / 131 enums / schema metadata; require zero semantic or compile regressions across `cargo nextest run --workspace`.
4. **Rust-Native Unmanaged SQL Object Discovery (`R3-T04`):**
   - Upgrade `core-rs schema check-sql-objects` so it not only verifies MD5 fingerprints of allowlisted objects (145 objects) but also **discovers any newly added SQL-only function, trigger, view, partial/expression index, or constraint** not present in `sql-only-objects.allowlist.json` and fails closed — completely replacing `core-back/scripts/checkSqlOnlyObjects.ts`.

**Phase R3 Exit Gate:** A fresh database can be migrated, snapshotted, verified for SQL-only objects, and used to regenerate `pg-types` and the report schema catalog with **zero** reads of `core-back/prisma/`.

---

### Phase R4 — Decouple All Non-Backend Workspaces, Tools, Tests & Launchers

**Goal:** Eliminate every single hard-break dependency listed in §3 while the TS backend directories still exist on disk, so every change can be verified before deletion.

1. **Freeze Golden Vectors, Seed Snapshots, Transcripts & Route Baselines (`R4-T01`, RD-01):**
   - Generate and commit `backend-rs/tests/golden-vectors/MANIFEST.sha256` covering all 27 golden vector files (1,523 cases), `route-inventory/*.json`, `bins/core-rs/src/seed/data/*.json` (10 snapshots), the 31 released report authoring transcripts, and the spec-importer JSON schema snapshot.
   - Add a Rust test (or lightweight checker binary/subcommand `core-rs routes check` + manifest check) that verifies:
     - No frozen golden vector or released transcript was silently altered.
     - `bins/core-rs/routes-policy.json` matches the mounted `core-rs` route table (611+ routes, every route has an explicit `Policy`).
     - Edge and `fake-rails-rs` route tables match their respective committed inventories.
   - Mark TS-importing scripts under `backend-rs/tools/{codegen,golden,route-inventory,seed-snapshot,report-transcripts,spec-transcript,parity}` for deletion in R7b; preserve `backend-rs/tools/parity/{db-fixture.sh,db-fixture.ts,fake-rails-launcher.ts,webhook-bridge.ts,normalize.ts,db-diff.ts}` for Rust-vs-Rust regression testing.
2. **Decouple `backend-rs/` Rust Code, Tests & VM Lab (`R4-T02`):**
   - Copy `deploy/deploy.env.example` → `backend-rs/crates/pg-deploy-config/tests/fixtures/deploy.env.example` and update `import_env.rs:2385-2386, 2568` (keeps `pgctl config import` backward compatibility for legacy `.env` files even after `deploy/` is deleted!).
   - Update `bins/pgctl/src/pki/commands.rs:916-920` and `commands_local.rs:523, 3003` to detect repo root via `backend-rs/Cargo.toml` and store dev certs in `.local/certs/` (with `PG_DEV_CERTS_DIR` / `--out` override).
   - Update `backend-rs/tools/lab/vm/{matrix.sh,render-configs.sh,lab.json,README.md}` to invoke `pgctl lab` and `pgctl lab schema` instead of `deploy/test-matrix`.
   - Port the CI workflow structural assertions from `deploy/test/ci-workflows.test.ts` into a Rust integration test in `backend-rs/bins/pgctl/tests/ci_workflows.rs` (`D7-T01`).
3. **Decouple `tests/` (`R4-T03`):**
   - `tests/unit/platform-settings.test.ts`: load defaults from `backend-rs/bins/core-rs/src/seed/data/platform_settings.json` instead of importing `core-back/prisma/platformSettingsSeed.ts`.
   - `tests/unit/ui-authorities.test.ts`: export a Rust-generated authority-map fixture (or verify via `pg-domain-auth` Rust tests + frontend contract test) and remove the import from `core-back/lib/auth/uiAuthorities.ts`.
   - `tests/unit/academy-content.test.ts` and `tests/e2e/admin/academy-live.ts`: point directly to canonical `content/academy/` (or `backend-rs/content/academy/`).
   - Run `cd tests && bun run test:unit` and confirm 100% pass.
4. **Decouple `admin-front/` Content Extractor (`R4-T04`):**
   - Remove `LEGACY_ACADEMY_DIR` and `COMPAT_MIRROR` from `admin-front/scripts/extract-academy-content.ts:36, 44-47, 936-941` so running the extractor never writes to or recreates `core-back/content/academy/`.
   - Verify `cd admin-front && bun run test:unit && bun run build` and `cd companion-app && bun run content:check && bun run typecheck && bun test && bun run build`.
5. **Decouple `uat-studio/` (`R4-T05`):**
   - Migrate all 13 active `core-back` allowlisted recipes in `uat-studio/server/dataControl.ts` to Rust CLIs (`core-rs migrate deploy`, `core-rs seed base`, `core-rs seed fake-rails`, `core-rs seed synthetic`, `core-rs admin create`, `core-rs admin dev-users`, `core-rs cases backfill`, `core-rs comms bootstrap`, `pgctl pki dev`, `core-rs schema check-sql-objects`, `core-rs audit legacy-evidence`, `core-rs audit currency-mismatch`, `scripts/prepare-databases.sh`).
   - Remove the retired `seedOperatorCaseShowcase.ts` recipe (`P9-T07`).
   - Replace the 6 transitive TS-tool verification recipes with Rust-native gates (`core-rs routes check`, `core-rs schema codegen --check`, `cargo nextest`, `scripts/project-design/check.ts`).
   - Update operator guidance strings, `uat-studio/catalog/*.ts` preview commands, `uat-studio/README.md`, and `uat-studio/test/server.test.ts`.
   - Run UAT Studio unit tests and verify data-control recipes work against live Rust binaries.
6. **Decouple `scripts/` (`R4-T06`):**
   - Move `core-back/scripts/prepare-databases.sh` → `scripts/prepare-databases.sh` and remove any `core-back` path assumptions inside it.
   - Rewrite `scripts/run-benchmarks.sh` for Rust storage/ledger/backup benchmarks.
   - Rewrite `scripts/run-exhaustive-suite.sh` to drop the 8 TS backend test blocks and TS generator blocks, running the full Rust + Frontend + UI + Tests + Companion + UAT Studio + Design gates instead.
   - Rewrite `scripts/deploy-localhost.sh` and `scripts/codespaces-start.sh` to wrap `pgctl local up [--codespaces]` (using Rust binaries & `.local/certs`).
   - Remove the 8 TS backend/deploy entries from `scripts/install-packages.sh`.
   - Update `scripts/drop-database.sh` to drop the `deploy/deploy.env` fallback.
7. **Update `.devcontainer/` (`R4-T07`):**
   - Rewrite `.devcontainer/post-create.sh`: install Rust toolchain matching `backend-rs/rust-toolchain.toml`, `cargo-nextest`, `cargo-deny`, `zstd`; install Bun packages only for frontends, `packages/ui`, `tests`, `companion-app`, `uat-studio`; run `core-rs migrate deploy` and `pgctl pki dev`.
   - Update `.devcontainer/devcontainer.json` (replace Prisma extension with `rust-lang.rust-analyzer`, `tamasfe.even-better-toml`, add Cargo `target/` mount/cache) and `.devcontainer/docker-compose.yml` comments.

**Phase R4 Exit Gate:** Running a dry-run check where TS directories are temporarily unavailable (e.g., in an isolated worktree or test check) passes `tests/unit`, `uat-studio`, `admin-front` extractors, `companion-app`, `pgctl`, and `scripts/*` with zero references to TS backend paths.

---

### Phase R5 — Rewrite `scripts/project-design/build.ts`, 53 Canonical Parts & Repository Docs (`P10-T10`)

**Goal:** Make the canonical documentation system (`project-design/`), `docs/`, and root instruction files 100% Rust-native so `bun scripts/project-design/check.ts` passes after TS deletion.

1. **Upgrade `scripts/project-design/build.ts` (`R5-T01`):**
   - `blueprintGroups`: remove the 7 TS backend blueprint entries (`core-back`, `admin-back`, `merchant-back`, `checkout-back`, `fake-rails-back`, `deploy`, `deploy/backup-daemon`); add `backend-rs/blueprint.md` (or per-tier blueprints: `backend-rs/bins/core-rs/blueprint.md`, `backend-rs/bins/pgctl/blueprint.md`, etc.) while keeping the 4 frontend `blueprint.md` outputs unchanged.
   - `renderSchemaCatalog()`: parse `db/schema-snapshot.sql` + `db/migrations/` + `backend-rs/crates/pg-types/src/generated/` (`REQUIRED_SCHEMA_VERSION`, models, enums).
   - `renderMigrationCatalog()`: walk `db/migrations/`, `db/audit/migrations/`, and `db/log/migrations/`.
   - `renderRouteMatrix()`: read `backend-rs/bins/core-rs/routes-policy.json` plus edge and `fake-rails-rs` exported route manifests instead of regex-parsing 16 TS Express router files.
   - `renderEnvMatrix()`: read `pgctl config schema` JSON + Rust binary env schema exports (`core-rs config schema` or `pg-config` inventory) instead of `deploy/deploy.env.example` and 6 TS `lib/env/index.ts` files.
   - `renderTestInventory()`: walk `backend-rs/{crates,bins}/**/*.rs` (counting `#[test]`, `#[tokio::test]`, `#[ntex::test]`) alongside `tests/{e2e,e2e-live,unit}`, `packages/ui/test`, `admin-front`, `merchant-front`, `companion-app`, and `uat-studio`.
2. **Rewrite Canonical `project-design/parts/**` (`R5-T02`):**
   - Update all **53** parts that contain **989** strict TS frontmatter `code:`/`tests:` paths (`00-platform/*`, `01-core-back/*` → consider keeping folder IDs stable or updating `01-core-back` prose to describe `core-rs`, `02-edge-services/*`, `03-admin-front/*`, `04-merchant-front/*`, `05-checkout-front/*`, `06-fake-rails/*`, `07-deploy/*` → `pgctl`, `08-testing/*`, `09-future-and-unimplemented/*`, `10-companion/*`).
   - Update `00-platform/*`, `01-core-back/*`, `02-edge-services/*`, `06-fake-rails/*`, `07-deploy/*`, and `08-testing/*` as-built architecture sections (ntex 4 + Tokio + sqlx + rustls + systemd + `LoadCredential=` + `pgctl` + `nftables` + `core-rs migrate`), updating `last_verified` and `verified_against`.
   - Promote `project-design/parts/09-future-and-unimplemented/05-rust-ntex-port.md` out of `09-future-and-unimplemented/` (marking status `implemented` and moving to `00-platform/` or `historical` record once Track E tracking separates cleanly).
   - Run `bun scripts/project-design/build.ts` and `bun scripts/project-design/check.ts`.
3. **Update `docs/**` Runbooks & Guides (`R5-T03`):**
   - `docs/architecture/object-storage-engine.md` & `docs/runbooks/object-storage-operations-and-dr.md` (replace `deploy/deploy.env`, `./deploy/deploy.sh`, and `core-back` paths with `pgctl.toml`, `pgctl`, and `object-storage-daemon-rs`).
   - `docs/developer/platform-settings.md` (reference `backend-rs/bins/core-rs/src/seed/data/platform_settings.json` and `core-rs`).
   - `docs/developer/rust-release.md` (remove remaining `TS engine` references at line 144 and TS generator mentions at line 27).
4. **Update Root Repo & AI-Agent Instructions (`R5-T04`):**
   - `AGENTS.md`: replace TS backend workspace rows (`core-back/`, `*-back/`, `deploy/`) with `backend-rs/` (servers, daemons, `pgctl`) and `db/`; remove Prisma/Bun backend verification commands; replace with Rust + `core-rs` + `pgctl` gates; refresh or remove stale TS Gortex community table entries.
   - `CLAUDE.md`, `README.md`, `CONTRIBUTING.md`, `.rules`, `.opencode/compaction-context.md`, `.opencode/plugins/compaction.ts`, `tests/README.md`: update workspace maps, architecture diagrams, local launch commands (`pgctl local up`), and verification commands.

**Phase R5 Exit Gate:** `bun scripts/project-design/build.ts --check` and `bun scripts/project-design/check.ts` pass with **zero** TS backend paths in any part frontmatter or generated appendix.

---

### Phase R6 — CI/CD & Release Pipeline Cutover (Before Physical Deletion)

**Goal:** Switch GitHub Actions CI and Release pipelines to Rust-only backend gates and verify them green **before** deleting TS backend directories.

1. **Update `.github/workflows/ci.yml` (`R6-T01`):**
   - Remove the `core-back` job (lines 150–224) and `backend` 7-workspace TS matrix job (lines 226–256).
   - Replace the `rust-tools` job (lines 39–60) with a Rust-native `rust-contracts` job (or fold into `rust` job) running:
     - `core-rs migrate lint`
     - `core-rs schema check-sql-objects --strict`
     - `core-rs schema snapshot --check`
     - `core-rs schema codegen --check`
     - `core-rs routes check` (verifies `routes-policy.json` + edge/fake-rails route manifests)
     - Frozen golden-vector & transcript SHA-256 manifest verification (`sha256sum -c backend-rs/tests/golden-vectors/MANIFEST.sha256`)
   - Update the `codespaces` job (lines 317–366) to boot Rust `core-rs` via `./scripts/codespaces-start.sh start core` (now backed by `pgctl local up --codespaces --profile core`), keeping the mTLS no-cert rejection check and idempotent second-start check.
   - Keep `design`, `rust` (with PG18 + Redis + `REQUIRE_DB_TESTS=1` + `cargo nextest` + `cargo deny` + doc tests), `ui`, `unit-tests`, `tests-workspace`, `frontend`, and `companion.yml` active and required.
   - Update the ported CI-workflow test in `backend-rs/bins/pgctl/tests/ci_workflows.rs` to assert the new job layout.
2. **Update `.github/workflows/release.yml` (`R6-T02`):**
   - Remove `Install core-back dependencies` (`:271-273`) and the 5 TS generator `--check` steps (`:275-291`) from the `gates` job.
   - Replace with the exact same Rust-native `migrate lint`, `schema check-sql-objects`, `schema snapshot --check`, `schema codegen --check`, `routes check`, and frozen golden-vector manifest checks.
   - Ensure `pgctl release build` includes `share/db/` (migrations + allowlist) and built frontend SPAs when configured.

**GATE B (Ready for Physical Deletion):**
- Phase R2 30-day production cold-standby sign-off recorded in `TRACKER.md`.
- Phases R3–R6 merged and **all CI jobs green** on `master` without touching any TS backend workspace.
- Automated grep confirms zero code, test, script, CI, or frontmatter dependencies on `core-back/`, `admin-back/`, `merchant-back/`, `checkout-back/`, `fake-rails-back/`, or `deploy/`.

---

### Phase R7 — Archival Tagging & Physical Deletion (`D7-T01` + `P10-T09`)

**Goal:** Preserve permanent, cryptographically navigable history of the TS deploy engine and TS backend services, then delete them in two clean, independently reviewable PRs (RD-03).

#### Stage R7a — Retire TypeScript Deploy Engine (`D7-T01`)
1. Create and push an annotated archive tag on the last commit where `deploy/` is intact and green:
   ```bash
   git tag -a ts-deploy-final -m "Archive: final commit containing TypeScript deploy engine (deploy/, backup-daemon, object-storage-daemon, test-matrix, stress) before D7-T01 retirement"
   git push origin ts-deploy-final
   ```
2. Remove `deploy/` and any TS-only deploy helpers:
   ```bash
   git rm -rf deploy/
   git rm -f backend-rs/tools/parity/planner-fixture.ts
   ```
3. Remove TS coexistence PM2 restart branches from `backend-rs/bins/pgctl/src/cutover/exec.rs` (if no longer needed) and clean `.gitignore` entry for `deploy.env` if desired (keeping `*.env` / `secrets.age` protections).
4. Verify full CI + `pgctl` tests + `scripts/project-design/check.ts` + `git diff --check`. Merge PR 1.

#### Stage R7b — Retire TypeScript Backend Services & TS Oracle Generators (`P10-T09`)
1. Create and push an annotated archive tag on the last commit where the 5 TS backend workspaces exist:
   ```bash
   git tag -a ts-backend-final -m "Archive: final commit containing TypeScript backend services (core-back, admin-back, merchant-back, checkout-back, fake-rails-back) and TS parity generators before P10-T09 retirement"
   git push origin ts-backend-final
   ```
2. Remove the 5 TS backend workspaces and the retired TS-oracle generator scripts (keeping the frozen JSON/transcript fixtures in `backend-rs/tests/golden-vectors/` and `backend-rs/bins/core-rs/src/seed/data/`!):
   ```bash
   git rm -rf core-back/ admin-back/ merchant-back/ checkout-back/ fake-rails-back/
   git rm -rf \
     backend-rs/tools/codegen/ \
     backend-rs/tools/golden/ \
     backend-rs/tools/route-inventory/ \
     backend-rs/tools/seed-snapshot/ \
     backend-rs/tools/report-transcripts/ \
     backend-rs/tools/spec-transcript/
   git rm -f \
     backend-rs/tools/parity/binaries.ts \
     backend-rs/tools/parity/core-auth.ts \
     backend-rs/tools/parity/core-pki.ts \
     backend-rs/tools/parity/database-prep.ts \
     backend-rs/tools/parity/edge-launcher.ts \
     backend-rs/tools/parity/core-launcher.ts \
     backend-rs/tools/parity/dual-db-replay.ts \
     backend-rs/tools/parity/replay.ts
   ```
3. Remove the soft `core-back/prisma/migrations` check from `backend-rs/bins/core-rs/src/migrate/history.rs:473`.
4. Verify zero dangling code/config/CI references across the entire repository (see §8 Gate C). Merge PR 2.

---

### Phase R8 — Post-Retirement Verification, Supply-Chain Audit & Operational Sign-Off

**Goal:** Prove the clean Rust-only backend repository builds, tests, deploys, and releases from scratch with zero residual TS artifacts.

1. **Fresh-Clone Full Verification Gate (`R8-T01`):**
   - Perform a clean `git clone` (ensuring no untracked `core-back/node_modules`, `core-back/certs`, or `deploy/deploy.env` mask missing dependencies).
   - Execute every command in §8 Gate C (Rust fmt/clippy/nextest/doc/deny/release, DB migrations + schema checks, frozen golden-vector manifest check, all 4 frontends build + unit tests, `@pg/ui` audit/icons/typecheck/test, `tests/` unit + Playwright live against Rust, `companion-app`, `uat-studio`, `scripts/project-design/check.ts`, `git diff --check`).
2. **Supply-Chain & Runtime Host Closure (`R8-T02`):**
   - Run `bun audit` across remaining frontend/UI/test workspaces; confirm `GAP-081` (Prisma transitive `effect`/`deepmerge-ts`/`mysql2` advisories) is **permanently closed** and high/critical advisories = 0.
   - Run `cargo deny check` and confirm zero advisories/license/ban violations.
   - Verify production and staging hosts no longer have Bun, PM2, or `/var/www/pg-core` TS release trees installed (cleaning cold-standby directories after final sign-off).
   - Tag and publish the first **Rust-only production release** via `.github/workflows/release.yml` and verify `scripts/release/verify.sh` passes on the artefact.
3. **Final Documentation & Governance Closure (`R8-T03`):**
   - Record final retirement completion entry in `project-design/TRACKER.md` (closing `P10-T09`, `P10-T10`, `D7-T01`, `GAP-065`, `GAP-081`, and referencing tags `ts-deploy-final` and `ts-backend-final`).
   - Update `backend-rs/IMPLEMENTATION_TRACKER.md`, `design/README.md` (`14-rust-port/` relevance → `IMPLEMENTED` / `ARCHIVE`), and `project-design/appendices/design-source-map.md`.

---

### Phase R9 — Post-Retirement Handoff: Track E Evolution Unlocked

Once Phase R8 passes, the single-codebase constraint is satisfied and Track E evolution items from Chapters 4, 5, and 6 can proceed without maintaining TS parity:
1. `E-OPS-01` OpenTelemetry distributed tracing.
2. `E-DB-05` + `E-DB-04` per-service roles & PostgreSQL Row Level Security (RLS) on tenant tables.
3. `E-SEC-03` Vault v2 (row/column AAD) → `E-DB-03` PII blind indexes → `E-DB-02` hot attempt detail split.
4. `E-DB-01` online `timestamp(3)` → `timestamptz(3)` conversion.
5. `E-F01`–`E-F06` server-owned typed configuration registry, runtime worker control, feature flags, policy-as-data, regionalisation, approvals v2.
6. *(Optional future tidy-up, separate PR)* Evaluate whether to keep `backend-rs/` named `backend-rs/` or rename to `backend/` (explicitly deferred out of retirement — see RD-04).

---

## 5. Key Architectural Decisions for Retirement (RD-01..RD-08)

| ID | Decision | Rationale |
| :--- | :--- | :--- |
| **RD-01** | **Keep all 27 golden vector files, 10 seed snapshots, 31 report transcripts, and route baseline JSONs forever; delete only their TS generators.** | Golden vectors encode byte-level crypto, Vault, `pgos1`, `PGBKv2`, FNV, rounding, canonical JSON, and released transcript compatibility with existing production data and external partners. Deleting them would erase regression protection. Protect them with `MANIFEST.sha256` + Rust tests. |
| **RD-02** | **Canonicalize `db/` and `content/` in one location before R5** (Recommended: keep `backend-rs/db/` and `backend-rs/content/` and update Master Plan §6, OR move to top-level `db/` and `content/` in a single dedicated R3 PR). | Right now `backend-rs/db/` (53+5 migrations) and `backend-rs/content/academy/` are already wired into `core-rs`, CI, and `extract-academy-content.ts`. Keeping them under `backend-rs/` avoids touching `include_str!` paths and Cargo packaging; moving them top-level makes schema/content language-neutral. Pick one explicitly in R3-T01 and never maintain two copies. |
| **RD-03** | **Two-stage deletion (`ts-deploy-final` → delete `deploy/`, then `ts-backend-final` → delete `*-back/`).** | Isolates deploy-engine blast radius from application-backend blast radius, keeps PR diffs reviewable, and produces clean independent git tags for forensics. |
| **RD-04** | **Do NOT rename `backend-rs/` during retirement.** | Renaming `backend-rs/` in the same window as deleting 6 TS workspaces breaks GitHub Actions caches, `release.yml`, `pgctl` scripts, IDE configs, and git blame simultaneously for zero functional benefit. Revisit only as an isolated post-retirement housekeeping PR if ever desired. |
| **RD-05** | **Audit `core-back/scripts/scrubLegacyNotificationCodes.ts` before R2.** | Added 2026-11-30 after the original inventory (`01_current_system_inventory.md`). Either port it to `core-rs audit scrub-legacy-notifications` if ongoing re-runs are needed, or execute it across all live DBs before R2 and record its one-off completion in `TRACKER.md`. |
| **RD-06** | **Preserve conceptual naming in Admin Guide/Academy/Companion prose unless it specifies shell/CLI commands.** | User-facing educational articles in `admin-front/src/content/` and `companion-app/` explain platform roles (core/edge/backup). Update any concrete operator CLI commands (`deploy/deploy.sh`, `bun run generate-mtls-certs`, `pm2`) to `pgctl`/`core-rs`, but do not churn 128 translated EN/AR guide articles over internal directory names. |
| **RD-07** | **DO NOT rename wire-compatibility & PKI identifiers!** | The following strings look like TS directory names but are **live wire/TLS/auth contracts** and MUST remain unchanged during retirement: (1) mTLS certificate CNs `core-back.internal`, `admin-back`, `merchant-back`, `checkout-back`; (2) SMS webhook header `"core-back/notification-webhook/v1"` (`crates/pg-domain-comms/src/sms.rs:39`); (3) `/health` JSON `service` names expected by monitoring/tests (`"core-back"`, `"admin-back"`, `"merchant-back"`, `"checkout-back"`); (4) PostgreSQL `_prisma_migrations` table name and advisory lock key `72707369`; (5) env var names (`CORE_BACK_URLS`, `ADMIN_BACK_PORT`, etc.) until versioned in Track E. **Never run blind search-and-replace across `backend-rs/`!** |
| **RD-08** | **Post-deletion emergency forensics procedure.** | If a subtle historical TS behaviour question arises after R7, inspect without restoring into the repo: `git show ts-backend-final:core-back/<path>` or `git worktree add /tmp/ts-archive ts-backend-final` (read-only reference). Never re-merge TS backend code onto `master`. |

---

## 6. Risk Register, Failure Modes & Rollback Matrix

| # | Risk / Failure Mode | Likelihood | Impact | Preventive Control | Rollback / Mitigation |
| :--- | :--- | :---: | :---: | :--- | :--- |
| 1 | **Accidental wire/mTLS break via blind rename** (renaming CN `admin-back` or `"core-back/notification-webhook/v1"`) | Medium | Critical | Enforce RD-07 allowlist; keep `tools/live/run.ts` + mTLS CN tests + golden webhook tests mandatory in CI | Revert commit immediately; re-run `tools/live/run.ts` and golden tests |
| 2 | **Silent `core-back/` recreation** by `admin-front/scripts/extract-academy-content.ts` (`COMPAT_MIRROR`) | High (if missed) | Medium | Remove `COMPAT_MIRROR` in R4-T04 before R7 deletion; add CI check rejecting `core-back/` directory creation | Delete recreated dir and remove mirror code |
| 3 | **Packaged `core-rs` fails to locate `db/migrations/` on production hosts** (`CARGO_MANIFEST_DIR` points to CI build runner path) | High (if missed) | High | Fix in R0-T06 (`share/db/` inside release tarball + exe-relative resolution); verify on a fresh clean VM in R1-T06 | Pass `--dir /opt/pg/current/share/db` or `PG_MIGRATIONS_DIR` |
| 4 | **`pgctl cutover` blocked by a stale `status.json`** (`2 todo` for `audit/client-export`) — fixed 2026-12-01 | Was certain | Medium | R0-T01 done; `parity-md.ts --check --strict` stays in CI | `status.json` + `PARITY.md` regenerated (0 todo) |
| 5 | **CI `tests-workspace` fails after deleting `core-back/`** due to 3 `tests/unit/*.test.ts` imports | Certain (if missed) | High | Decouple all 3 unit tests + `academy-live.ts` in R4-T03 before R6 | Revert deletion PR; complete R4-T03 |
| 6 | **CI `design` fails on 989 missing TS frontmatter paths** in `scripts/project-design/build.ts` | Certain (if missed) | High | Rewrite `build.ts` + all 53 parts in R5 before R7 | Complete R5 before running R7 |
| 7 | **Tag push to `.github/workflows/release.yml` fails** because `gates` still runs `cd core-back && bun install` | Certain (if missed) | High | Update `release.yml` in R6-T02 and dry-run tag before R7 | Patch `release.yml` and push new tag |
| 8 | **`pg-deploy-config` unit tests panic** after deleting `deploy/deploy.env.example` | Certain (if missed) | High | Move frozen fixture into `crates/pg-deploy-config/tests/fixtures/` in R4-T02 | Restore fixture from `ts-deploy-final` |
| 9 | **`pgctl stress` breaks after deleting `deploy/`** (`stress/context.rs` invokes `bun deploy/deploy.ts`) | Certain (if missed) | Medium | Port `pgctl stress` to native `pgctl` + `systemd` in R0-T05 | Complete R0-T05 before R7a |
| 10 | **Production parity defect discovered after cutover** (e.g., month-end report, regulatory XML/XLSX, rare rail edge case) | Medium | Critical | Full R1 parity + 72 h soak + 7 d live soak + **30-day cold-standby window** covering a full monthly cycle | During R2: `pgctl cutover rollback` / re-enable TS via `impl = "both"` or cold-standby start. Post-R7: forward-fix in Rust (N-1 rollback to prior Rust release via `pgctl rollback`) |
| 11 | **`_prisma_migrations` checksum drift** between TS Prisma and `core-rs migrate` | Low | High | Verify `core-rs migrate status --json` against live & sandbox DBs in R3; never edit applied migration SQL | Use `core-rs migrate resolve` only with explicit DBA audit |
| 12 | **Loss of regression oracle after deleting TS golden generators** | Medium | Medium | Freeze 27 golden vector files + 31 report transcripts + 10 seed snapshots under `MANIFEST.sha256` (RD-01); keep Rust integration tests mandatory in CI | Restore any corrupted fixture from `ts-backend-final` |

---

## 7. Master Retirement Task Catalogue (`R0`–`R8`)

Sizing legend (matching Chapter 9): `S` ≤ 1 day, `M` ≤ 1 week, `L` ≤ 3 weeks.

### Phase R0 — Ledger Hygiene, Track S Closure & `pgctl` Completion

| ID | Size | Depends | Goal & Key Files | Definition of Done |
| :--- | :---: | :--- | :--- | :--- |
| **R0-T01** | S | — | Mark `POST /internal/admin/audit/client-export` & `POST /api/v1/admin/audit/client-export` as `ported` in `backend-rs/tools/parity/status.json`; regenerate `tools/parity/PARITY.md`; fix `backend-rs/PARITY.md:41` (`[extra]` note) and sync `DEV-094..108` into `DEVIATIONS.md` audit table | `bun run rs:parity` passes with `0 todo, 0 deferred, 0 scaffold`; `pgctl cutover preflight` reports no `PARITY_TODO` |
| **R0-T02** | M | — | Finish `S-OPS-02` (`/metrics` on all 3 edges + `backup-daemon-rs`, `DEV-102`), `S-OPS-03` (`pg-mtls/src/lib.rs:74`, `core-rs/src/config.rs:272`), `S-DB-07` (`NOT VALID` + `VALIDATE` constraints after running `db/audits/constraint-candidates.sql`), `DEV-098` (`wal-fetch` restore path decision), `DEV-058` sign-off, and `scrubLegacyNotificationCodes.ts` disposition (RD-05) | All listed S-items and deviations closed in `DEVIATIONS.md` & `TRACKER.md`; `cargo nextest` green |
| **R0-T03** | L | — | Complete `pgctl` unified operator CLI (`init`, `apply`, `preflight` incl. `zstd` check for `DEV-048`, `verify`, `status`, `db migrate|status|rehearse|dump|promote`, `seed`, `backup`, `logs`) | All commands implemented with unit + scripted-transport tests |
| **R0-T04** | L | R0-T03 | Port `deploy/lib/frontendBuild.ts` (parallel SPA builds, cache stamps, `runtime-config.js`) into `pgctl`; wire remote multi-host rolling `pgctl deploy --execute` / `rollback --execute` + `SO_REUSEPORT` `@next` zero-downtime handoff (`D3-T02`) | Single-node & multi-node rolling deploy + rollback with frontend SPAs passes scripted & container tests |
| **R0-T05** | L | R0-T04 | Decouple `bins/pgctl/src/stress/context.rs` from `deploy/deploy.ts` and `pm2`; complete all 12+5 `pgctl lab` gates + Rust open-loop HDR checkout-stress generator (`D6-T01`); complete `pgctl local down|--codespaces` + Postgres/Redis bootstrap (`D6-T03`) | Zero references to `deploy/deploy.ts` or `pm2` in `pgctl/src/stress/`; `pgctl lab` & `pgctl local` tests green |
| **R0-T06** | S | — | Package `db/` into `pg-release-*.tar.zst` at `share/db/`; update `core-rs/src/migrate/{history,auditlog,schema_check}.rs` to resolve `--dir` → `PG_MIGRATIONS_DIR` → `<exe>/../share/db` before `CARGO_MANIFEST_DIR` | Packaged release binary unpacked to `/tmp/isolated-rel` executes `core-rs migrate status` & `schema check-sql-objects` outside repo |

### Phase R1 — Parity Proof, Benchmarks & Certification

| ID | Size | Depends | Goal & Key Files | Definition of Done |
| :--- | :---: | :--- | :--- | :--- |
| **R1-T01** | M | R0-T01, R0-T02 | Run full `backend-rs/tools/parity/RUNBOOK.md`: edge-pair TS-vs-Rust, core read replay, dual-DB write replay + semantic DB diff, full Fake Rails journey matrix, `tools/live/run.ts` (20/20 green), and TS-vs-Rust base + synthetic seed semantic comparison | Zero unexplained diffs; 20/20 live-shadow green; signed JSON/MD reports archived in `TRACKER.md` |
| **R1-T02** | M | R1-T01 | Execute `tests/playwright.live.config.ts` (`E2E_LIVE=1`), `full-platform-lifecycle-journeys.spec.ts`, `academy-*.spec.ts`, `scripts/codespaces-smoke.ts`, and UAT Studio acts against a 100% Rust backend stack | All live E2E journeys and smoke checks pass against Rust |
| **R1-T03** | M | R0-T05, R1-T01 | Measure and record Rust `BL-1`..`BL-9` in `backend-rs/BENCHMARKS.md` against TS baselines; verify targets `S1`–`S8` (incl. `DEV-051` 5k SSE check & `S-DB-12` sync-standby benchmark); evaluate `P10-T07` (PGO) & `P10-T08` (`io_uring`) | All `BL-1`..`BL-9` rows populated; S1–S8 pass (or signed off); PGO/`io_uring` decisions recorded |
| **R1-T04** | L | R1-T03 | Run 72-hour certification soak (60% max TPS, mixed traffic, 28 workers, hourly invariants) and full chaos suite (PG kill, Patroni switchover, Redis outage, replica lag, core kill, disk full, cert rotation + CRL, partition, clock skew) | `S6`/`S7` pass; 0 ledger drift; 0 unexpected 5xx; all invariants green |
| **R1-T05** | M | R0-T02, R0-T06 | Run bidirectional backup/PITR drills (`TS backup → Rust restore`, `Rust backup → TS restore`), two-host object-storage backup/escrow/restore drill (`GAP-067`/`077`), and live WAL-G/Barman drill if retained (`DEV-049`) | Both restore directions pass drift/shard/audit/object-parity checks |
| **R1-T06** | L | R0-T03..06 | Execute live multi-host `pgctl lab` across `single-host`, `split`, `replicated`, `ha` over real `sshd` (`DEV-031`), proving fresh, update, rolling, rollback, `nftables` auto-revert, storage TLS negative tests, and PKI hot rotation | All topologies and gates green; `DEV-031`/`097`/`103` closed |
| **R1-T07** | S | R1-T06 | Run security certification (IDOR matrix, TLS negative suite, `/proc/*/environ` + journald secrets scan, `cargo deny check`) and dry-run `.github/workflows/release.yml` on `v0.0.0-rc.1` (`publish: false`) (`DEV-108`) | Security checklist clean; signed tarball verified by `scripts/release/verify.sh`; **GATE A signed off** |

### Phase R2 — Production Cutover & 30-Day Cold-Standby

| ID | Size | Depends | Goal & Key Files | Definition of Done |
| :--- | :---: | :--- | :--- | :--- |
| **R2-T01** | S | Gate A | Import prod `deploy.env` → `pgctl.toml` + `secrets.age`; enrol all prod hosts; deploy signed Rust release side-by-side (`impl = "both"`, `4010/4015`, `default: ts`, Rust workers off) | `pgctl verify` green with both implementations healthy |
| **R2-T02** | L | R2-T01 | Progressive production strangler cutover: daemons → edges → read routes (24 h shadow → `rs`) → money path & write routes → 28/28 workers (`pgctl workers handover`); update `status.json` to `live-rs` | `1,154/1,154` routes `live-rs`; 28/28 workers Rust; TS receives 0 traffic |
| **R2-T03** | M | R2-T02 | 7-day zero-rollback all-Rust production soak (`P10-T04`) with daily invariant audits | 7 consecutive days clean; 0 rollbacks; 0 invariant violations |
| **R2-T04** | S | R2-T03 | Stop TS processes & disable PM2; reclaim ports `4000/4005` for `core-rs` (`P10-T05`); switch edges to single Rust pool (`impl = "rs"`) | `pgctl verify` green on canonical `4000/4005` |
| **R2-T05** | L | R2-T04 | 30-day cold-standby observation window spanning full monthly cycle (partitions, regulatory reports, statements, netting, DR drills, cert renewal) + fresh no-Bun host deploy (`P10-T03`) + `S-DB-08` 14-day index stats | 30 days zero TS rollbacks; fresh Bun-free host verified; formal Retirement Sign-Off in `TRACKER.md` |

### Phase R3 — Prisma Retirement (`P10-T01`)

| ID | Size | Depends | Goal & Key Files | Definition of Done |
| :--- | :---: | :--- | :--- | :--- |
| **R3-T01** | S | R0 | Finalize canonical `db/` & `content/` directory decision (RD-02) and align all Rust/script references | Single authoritative location documented and verified |
| **R3-T02** | M | R3-T01 | Implement `core-rs migrate new|resolve|reset` and `core-rs schema snapshot [--out db/schema-snapshot.sql] [--check]`; commit initial normalized `db/schema-snapshot.sql` | `migrate new/deploy/status/rehearse/lint/resolve` + `schema snapshot --check` pass on live PG18 |
| **R3-T03** | L | R3-T02 | Extend `core-rs schema codegen [--check]` to introspect live migrated PG18 and emit `pg-types/src/generated/{enums,models,meta}.rs` + `report-schema-catalog.json` without `schema.prisma` | Generated Rust files & catalog match final Prisma codegen output; full workspace tests pass |
| **R3-T04** | S | R3-T02 | Extend `core-rs schema check-sql-objects --strict` to fail on newly added unmanaged SQL-only functions/triggers/views/indexes/constraints | Intentional unallowlisted SQL object test fails closed without `checkSqlOnlyObjects.ts` |

### Phase R4 — Monorepo Decoupling

| ID | Size | Depends | Goal & Key Files | Definition of Done |
| :--- | :---: | :--- | :--- | :--- |
| **R4-T01** | S | R3-T03 | Commit `backend-rs/tests/golden-vectors/MANIFEST.sha256` covering 27 golden vector files, route inventories, 10 seed snapshots, 31 report transcripts, and spec-importer schema; add Rust `core-rs routes check` + edge/fake-rails route checks | Frozen fixtures verified by SHA-256 + Rust integration tests without running TS generators |
| **R4-T02** | M | R0-T05 | Move `deploy.env.example` fixture into `crates/pg-deploy-config/tests/fixtures/`; update `pgctl pki dev` & `pgctl local` default certs to `.local/certs`; retarget `tools/lab/vm/` to `pgctl lab`; port `deploy/test/ci-workflows.test.ts` to `bins/pgctl/tests/ci_workflows.rs` | `cargo nextest` passes with zero file reads outside `backend-rs/` (and `db/`/`content/`) |
| **R4-T03** | S | R3-T01 | Decouple `tests/unit/{platform-settings,ui-authorities,academy-content}.test.ts` and `tests/e2e/admin/academy-live.ts` from `core-back/` | `cd tests && bun run test:unit` green with zero `core-back/` imports |
| **R4-T04** | S | R3-T01 | Remove `LEGACY_ACADEMY_DIR` and `COMPAT_MIRROR` from `admin-front/scripts/extract-academy-content.ts` | Running academy extractor touches only canonical `content/academy/` and never creates `core-back/` |
| **R4-T05** | M | R3-T04, R4-T06 | Migrate all 13 active `core-back` recipes & 6 verification recipes in `uat-studio/server/dataControl.ts` to `core-rs`/`pgctl`/`scripts/prepare-databases.sh`; remove `seedOperatorCaseShowcase`; update `uat-studio/{catalog,test,README.md}` | UAT Studio tests & data-control recipes pass against Rust CLIs |
| **R4-T06** | M | R0-T05 | Move `prepare-databases.sh` → `scripts/prepare-databases.sh`; rewrite `scripts/{run-benchmarks.sh,run-exhaustive-suite.sh,deploy-localhost.sh,codespaces-start.sh,install-packages.sh,drop-database.sh}` for Rust-only backend | All scripts syntax-checked (`bash -n`) and verified against Rust binaries |
| **R4-T07** | S | R4-T06 | Update `.devcontainer/{post-create.sh,devcontainer.json,docker-compose.yml}` for Rust toolchain, `cargo-nextest`, `cargo-deny`, `zstd`, `core-rs migrate deploy`, `pgctl pki dev` | Devcontainer syntax/JSONC/compose checks and `post-create.sh` pass |

### Phase R5 — Canonical Docs & Generator Rewrite (`P10-T10`)

| ID | Size | Depends | Goal & Key Files | Definition of Done |
| :--- | :---: | :--- | :--- | :--- |
| **R5-T01** | M | R3-T03, R4-T01 | Rewrite `scripts/project-design/build.ts` to read `db/`, `routes-policy.json`, `pgctl config schema`, Rust env schemas, and `backend-rs/**/*.rs` tests; replace 7 TS `blueprint.md` targets with Rust blueprints | `bun scripts/project-design/build.ts` generates accurate Rust appendices |
| **R5-T02** | L | R5-T01 | Rewrite all 53 `project-design/parts/**/*.md` files (989 frontmatter paths + as-built architecture prose); promote `05-rust-ntex-port.md` out of `09-future-and-unimplemented/` | `bun scripts/project-design/check.ts` passes with 0 TS backend frontmatter paths |
| **R5-T03** | S | R5-T02 | Update `docs/architecture/object-storage-engine.md`, `docs/runbooks/object-storage-operations-and-dr.md`, `docs/developer/{platform-settings,rust-release}.md` | Zero legacy `deploy.sh`/`deploy.env`/`core-back` operational instructions remain |
| **R5-T04** | S | R5-T02 | Update `AGENTS.md`, `CLAUDE.md`, `README.md`, `CONTRIBUTING.md`, `.rules`, `.opencode/*`, `tests/README.md` | All root guides & verification blocks reflect Rust-only backend |

### Phase R6 — CI & Release Cutover

| ID | Size | Depends | Goal & Key Files | Definition of Done |
| :--- | :---: | :--- | :--- | :--- |
| **R6-T01** | M | R4, R5 | Update `.github/workflows/ci.yml`: remove `core-back` and `backend` TS jobs; convert `rust-tools` to Rust-native contract checks; switch `codespaces` job to Rust `core-rs`; update `bins/pgctl/tests/ci_workflows.rs` | All CI jobs green on PR with zero TS backend executions |
| **R6-T02** | S | R6-T01 | Update `.github/workflows/release.yml`: remove `core-back` install & TS generator checks from `gates`; run Rust-native checks + verify `share/db/` in release tarball | Release workflow dry-run (`publish: false`) passes end to end; **GATE B signed off** |

### Phase R7 — Archival Tagging & Physical Deletion

| ID | Size | Depends | Goal & Key Files | Definition of Done |
| :--- | :---: | :--- | :--- | :--- |
| **R7-T01** | S | Gate B | Tag `ts-deploy-final`; delete `deploy/` & `tools/parity/planner-fixture.ts` (`D7-T01`); strip legacy PM2 coexistence code from `pgctl` | Tag pushed; PR 1 merged with all CI jobs green |
| **R7-T02** | S | R7-T01 | Tag `ts-backend-final`; delete `core-back/`, `admin-back/`, `merchant-back/`, `checkout-back/`, `fake-rails-back/`, retired TS-oracle generators in `backend-rs/tools/`, and soft TS migration test in `history.rs` (`P10-T09`) | Tag pushed; PR 2 merged with all CI jobs green and zero dangling TS code refs |

### Phase R8 — Post-Retirement Verification & Sign-Off

| ID | Size | Depends | Goal & Key Files | Definition of Done |
| :--- | :---: | :--- | :--- | :--- |
| **R8-T01** | M | R7-T02 | Fresh-clone verification of every command in §8 Gate C (Rust, DB, frontends, `@pg/ui`, `tests/` unit + live Playwright, `companion-app`, `uat-studio`, `project-design`) | 100% green on clean clone |
| **R8-T02** | S | R8-T01 | Supply-chain closure (`bun audit` high=0 closing `GAP-081`, `cargo deny check` clean); verify production hosts Bun-free and clean cold-standby dirs; publish first Rust-only signed release tag | Signed release verified; host hygiene confirmed |
| **R8-T03** | S | R8-T02 | Final updates to `project-design/TRACKER.md`, `backend-rs/IMPLEMENTATION_TRACKER.md`, `design/README.md`, and `project-design/appendices/design-source-map.md` | `scripts/project-design/check.ts` and `git diff --check` clean; Track E unlocked |

---

## 8. Executable Gate Checklists

### Gate A — Ready for Production Cutover (End of R1)

```bash
# 1. Rust workspace quality & live DB/Redis test suite (no silent skips)
cd backend-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
DATABASE_URL=... AUDIT_DATABASE_URL=... LOG_DATABASE_URL=... STORAGE_TEST_REDIS_URL=... \
  REQUIRE_DB_TESTS=1 SCHEMA_GATE_DB_TESTS=1 EXECUTION_PLANE=LIVE \
  cargo nextest run --workspace --no-fail-fast
cargo test --workspace --doc
cargo build --release --workspace --locked

# 2. Parity ledger & live-shadow proof
cd ..
bun run rs:parity                                                      # 0 todo, 0 deferred, 0 scaffold
bun backend-rs/tools/live/run.ts --admin-url "$PG_ADMIN" --redis-url "$REDIS_URL" --report-dir /tmp/parity-live  # 20/20
bun backend-rs/tools/parity/replay.ts --edge-pair=ts-rs --json=/tmp/parity-edge.json                             # 0 diffs
bun backend-rs/tools/parity/dual-db-replay.ts --template "$PG_ADMIN" --journeys all --json=/tmp/parity-journeys.json

# 3. Verify BENCHMARKS.md records BL-1..BL-9, S1..S8, 72h soak, chaos, DR drills, and multi-host lab pass
```

### Gate B — Ready for Repository Deletion (End of R6)

```bash
# Confirm zero non-historical code/test/script/CI/frontmatter references to TS backend dirs
grep -rnE '(core-back|admin-back|merchant-back|checkout-back|fake-rails-back|\bdeploy/)' \
  .github/ .devcontainer/ scripts/ tests/ uat-studio/ packages/ \
  admin-front/scripts/ merchant-front/ checkout-front/ fake-rails-front/ companion-app/ \
  backend-rs/crates/ backend-rs/bins/ backend-rs/tools/live/ backend-rs/tools/lab/ \
  project-design/parts/ \
  | grep -vE '(core-back\.internal|core-back/notification-webhook/v1|"admin-back"|"merchant-back"|"checkout-back"|"core-back"|design/)'
# Expected: ZERO functional matches (every remaining hit must be an explicitly reviewed RD-07 wire/PKI constant or historical prose)

# Confirm frozen fixtures and docs gate pass
sha256sum -c backend-rs/tests/golden-vectors/MANIFEST.sha256
bun scripts/project-design/check.ts
```

### Gate C — Post-Retirement Clean-Clone Verification (End of R8)

```bash
# 1. Confirm legacy directories are gone and archive tags exist
for d in core-back admin-back merchant-back checkout-back fake-rails-back deploy; do
  test ! -e "$d" || { echo "FAIL: $d still exists"; exit 1; }
done
git rev-parse --verify refs/tags/ts-deploy-final refs/tags/ts-backend-final

# 2. Rust backend, schema, migrations, routes, golden vectors & security
cd backend-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
DATABASE_URL=... AUDIT_DATABASE_URL=... LOG_DATABASE_URL=... STORAGE_TEST_REDIS_URL=... \
  REQUIRE_DB_TESTS=1 SCHEMA_GATE_DB_TESTS=1 EXECUTION_PLANE=LIVE \
  cargo nextest run --workspace --no-fail-fast
cargo test --workspace --doc
cargo build --release --workspace --locked
target/release/core-rs migrate lint
target/release/core-rs schema check-sql-objects --strict
target/release/core-rs schema snapshot --check
target/release/core-rs schema codegen --check
target/release/core-rs routes check
cd ..
sha256sum -c backend-rs/tests/golden-vectors/MANIFEST.sha256

# 3. Frontends, @pg/ui, Tests, Companion & UAT Studio
bun run ui:audit
bun run ui:icons:check
bun run ui:typecheck
bun run ui:test
for f in admin-front merchant-front checkout-front fake-rails-front; do
  (cd "$f" && bun install --frozen-lockfile && bun run build)
done
(cd admin-front && bun run test:unit)
(cd merchant-front && bun run test:unit)
(cd tests && bun install --frozen-lockfile && bun run test:unit)
(cd companion-app && bun run content:check && bun run typecheck && bun test && bun run build)
(cd uat-studio && bun test)

# 4. Canonical documentation & whitespace gates
bun scripts/project-design/build.ts --check
bun scripts/project-design/check.ts
git diff --check
```
