# Plan: Redesigning OpenCode `/quick` Mode & Baking Fast Deploy into `pgctl`

## Executive Summary

This plan redesigns the OpenCode `/quick` workflow and embeds a first-class **Fast Deploy (`--fast`)** execution path directly into the Rust deployment engine (`pgctl`), `deploy/deploy.sh`, and `scripts/deploy-localhost.sh`.

Two principles govern the entire design:

1. **Quick does not mean sloppy.** In `/quick` mode, OpenCode writes the same clean, invariant-compliant production code and clean unit/targeted tests as in `/full` mode. "Quick" strictly means **implement cleanly, run only the bare-minimum targeted verification for the touched area, and defer broad workspace/E2E/doc gates to `/full`**.
2. **Fast Deploy cuts wall-clock time from every single stage of deployment.** When asked to deploy to a target environment in `/quick` mode, OpenCode explicitly asks whether to run a **Fast Deploy** (development/test speed-first) or a **Regular Deploy** (current production-grade 16-stage pipeline). Fast Deploy is baked directly into `pgctl up --fast` and optimizes compilation (`[profile.fast-deploy]` + `vite build --minify false`), packaging (eliminating `zstd -19` monolithic archives), transport (SSH session pooling + `zstd -1 -T0` chunked delta upload + remote hard-links), orchestration (skipping unchanged infra/storage/unit/backup/seeding stages), activation (parallel `systemctl restart` instead of sequential `SO_REUSEPORT` double-starts), and verification (filtered fast smoke probe, no watch window) — while **hard-refusing `ENVIRONMENT=production`**.

### Expected End-to-End Latency Impact (Warm Development Server)

Every bottleneck below was verified directly against `backend-rs/Cargo.toml`, `backend-rs/bins/pgctl/src/{build.rs,orchestrate.rs,release/build.rs,ssh/mod.rs,commands_verify.rs,commands_local.rs}`, `deploy/deploy.sh`, `scripts/deploy-localhost.sh`, and `{admin,merchant,checkout,fake-rails}-front/{package.json,vite.config.ts}`.

| Pipeline Stage | Current Regular Deploy (`pgctl up`) | Redesigned Fast Deploy (`pgctl up --fast`) | Primary Bottleneck Eliminated |
| :--- | :--- | :--- | :--- |
| Launcher (`deploy.sh`) | Rebuilds `pgctl` in `--release` every run unless `PGCTL_SKIP_BOOTSTRAP=1` | Auto-skips `pgctl` rebuild when binary is newer than deploy crate sources | Unnecessary `pgctl` recompilation |
| Stage 2 (Preflight) | Full SSH P0–P3 telemetry & port probes across all hosts | Cached telemetry + single pooled SSH connectivity, `state.json`, & CA check | Repeated SSH telemetry round-trips |
| Stage 4a (Rust Build) | All 8 binaries, `--release` (`opt-level=3`, fat/thin LTO, `incremental=false`) | Only changed binaries, `--profile fast-deploy` (`opt-level=0`, `debug=0`, `lto=false`, `codegen-units=256`, `incremental=true`) | LLVM release optimization, LTO, and compiling untouched binaries |
| Stage 4b (Portals) | Sequential `bun run build` (`vue-tsc --build` + minified Vite) | Parallel `bun run build:fast` (`vite build --mode fast --minify false`), changed portals only, overlapped with Rust when RAM permits | `vue-tsc` typechecking, JS/CSS minification, sequential loop |
| Stage 5 (PKI) | Runs `pki init` / `pki issue` check | Skipped when local CA + leaf certs exist and are valid >7 days | Redundant PKI generation/verification |
| Stage 6 (Release Pkg) | Stages all 8 binaries + SBOM + **single-threaded `zstd -19`** archive | **Bypassed** — direct delta manifest + per-binary `zstd -1 -T0` compression | 30–120s `zstd -19` compression & copying untouched binaries |
| Stages 7–9 (Infra/Storage/Aux) | Runs apt/dnf bootstrap, sysctl, nftables, storage provisioners, aux tiers | Skipped on already-bootstrapped hosts unless infra/config hash changed | Repeated remote OS/storage convergence checks |
| Stage 10 (Upload) | Uploads full 45+ MB archive; new SSH connection per stage | Pooled SSH session per host; uploads only changed `.zst` binaries/portals via `upload_file_streamed`; hard-links unchanged remote binaries | Re-uploading unchanged binaries & 10+ SSH handshakes |
| Stage 11 (Units/Env) | Loops `run_service(Install)` (6+ separate SSH handshakes & `daemon-reload`s) | Hash-checked per service against `.pgctl-state/<name>/service-install-hashes.json`; skips unchanged units | 6+ SSH handshakes, credential re-uploads & `daemon-reload`s |
| Stage 12 (Backup/Migrate/Seed) | Triggers **full backup** (polls up to 1800s) + runs migrations + seeding | Compares `migrations.sha256`; skips stage if unchanged; skips pre-migration backup & seeding on non-prod `--fast` | Full pre-migration backup on every update & redundant seeding |
| Stage 13 (Nginx/UAT) | Re-renders Nginx vhosts/ACME + UAT Studio | Skipped unless Nginx config or `uat-studio/` changed (portal symlink flip needs no Nginx reload) | Redundant Nginx/certbot/UAT runs |
| Stage 14 (Activation) | Sequential `SO_REUSEPORT` `@next` double-start + readiness poll + 15s drain | Atomic symlink flip + single parallel `systemctl restart` for changed units only (including `pg-core-sandbox` when `core-rs` changes) | 2x service startups + sequential drain waits |
| Stages 15–16 (Verify/Watch) | Full cross-host mTLS matrix (45s timeout) + multi-minute `/metrics` watch window | Filtered `verification_checks()` for restarted units only (10s timeout) + watch skipped | Slow verification matrix & multi-minute watch wait |

---

## Part 1: Redesigning OpenCode `/quick` Mode

### 1.1 Core Philosophy & Behavioral Contract

The current `.opencode/agents/quick.md` and `.opencode/quick-mode.md` tell OpenCode to *"write tests, do not run them"* and leave deployment behavior unspecified beyond *"if asked to deploy, report the deploy result plus one health check."* This creates two problems: broken unit tests slip into `.opencode/quick-changes.md` unexecuted, and deployments default to the slow production pipeline even during active dev iteration.

The redesigned `/quick` mode enforces four strict rules:

1. **Clean Code (Zero Quality Shortcuts):** Every edit must meet the exact same architectural, security, error-handling, and invariant standards as `/full` mode (`AGENTS.md` non-negotiable invariants: PostgreSQL 18 only, `Decimal`/`rust_decimal`/`NUMERIC(18,4)` money, server-side maker-checker, `core-rs` authority enforcement, edge isolation, atomic ledger/outbox/audit writes, zero secret/AML-confidential logging, English/Arabic catalogue sync, shared XLSX pipeline, strict `@pg/ui` governance with zero forbidden raw HTML controls).
2. **Clean Tests (Written and Minimally Executed):** Write clean, focused unit/component tests covering the new or modified behavior. **Do not** skip running them — instead, run **only the bare-minimum targeted test(s)** for the exact module/file you changed, once at the end after all edits are complete. Never interleave compiles or test runs between individual file edits.
3. **Bare-Minimum Verification Scope:** Skip workspace-wide suites (`cargo test --workspace`, full Vitest/Playwright runs), `cargo clippy --workspace`, full `vue-tsc` sweeps, UI audit/icon gates, benchmarks, and `project-design/` + `TRACKER.md` updates — and log every deferred item in `.opencode/quick-changes.md` for `/full`.
4. **Interactive Deploy Mode Gate:** Never commit or deploy unless explicitly instructed. Whenever the user asks to deploy to a target environment while in `/quick` mode — and has not already specified `fast` or `regular` in the prompt — OpenCode **must pause and ask** before running `deploy/deploy.sh` or `pgctl`:

> **Deploy mode for `<target-env>`:**
>
> 1. **Fast deploy (development)** — skips production optimizations, uses `[profile.fast-deploy]` + unminified portal builds + delta upload + parallel restart + smoke check (non-production only).
> 2. **Regular deploy** — full production-grade 16-stage `pgctl up` release pipeline.
>
> Which mode should I use?

**Safety Override Rule for OpenCode:** Before asking or executing, OpenCode inspects the target `.env` / `pgctl.toml` for `ENVIRONMENT=production` (or `environment = "production"`). If the target is production, OpenCode **must not offer Fast Deploy** — it informs the user that production targets only permit Regular Deploy and asks for confirmation to proceed with Regular Deploy.

### 1.2 Bare-Minimum Verification Matrix (Single End-of-Edit Pass)

After finishing **all** code edits and new/updated test files, OpenCode runs **only** the matching row(s) below — never broad workspace commands:

| Area Touched | Bare-Minimum Compile / Typecheck | Bare-Minimum Test Command | Deferred to `/full` |
| :--- | :--- | :--- | :--- |
| Rust crate (`backend-rs/crates/<pkg>`) | `cargo check -p <pkg> --tests` | `cargo nextest run -p <pkg> -E 'test(<filter>)'` (fallback: `cargo test -p <pkg> <filter> -- --nocapture`) | `cargo fmt --check`, `cargo clippy --workspace`, `cargo test --workspace`, golden vector manifest |
| Rust binary (`backend-rs/bins/<bin>`) | `cargo check -p <bin> --tests` | `cargo nextest run -p <bin> -E 'test(<filter>)'` | Full workspace tests, `migrate lint`, `routes check` |
| SQL migration (`backend-rs/db/**`) | `cargo check -p core-rs` | `cargo run -p core-rs -- migrate lint` (only when migration files changed) | Full live-DB migration/rollback suite |
| Frontend portal (`*-front/`) | `bun run build:fast` (in touched portal) | `bun test <touched-test-file>` or `npx vitest run <touched-test-file>` | `vue-tsc --build`, `ui:audit`, `ui:icons:check`, Playwright E2E |
| Shared UI (`packages/ui/`) | `bun run typecheck` (scoped to `packages/ui`) | `bun test <touched-test-file>` (in `packages/ui`) | Cross-portal builds, `ui:audit`, `ui:icons:check` |
| `uat-studio/` or `companion-app/` | `bun run build` (in touched package) | `bun test <touched-test-file>` | Full package test suite, `content:check` |
| OpenCode / deploy scripts | `bash -n <script>` / `cargo check -p pgctl --tests` | Targeted `pgctl` unit test(s) or `bun test tests/unit/deploy-launcher.test.ts` | Full `tests/unit/` suite, `project-design/build.ts --check` |

### 1.3 Exact File Updates for OpenCode Configuration

Implement the following six file updates verbatim (preserving existing frontmatter conventions).

#### 1. `.opencode/agents/quick.md`

```markdown
---
description: Clean, fast implementation mode with bare-minimum targeted tests and fast/regular deploy selection
mode: primary
color: "#d97706"
---

You are the **Quick Change** agent for the Payment Gateway monorepo.

Start every response with `Mode: QUICK CHANGE`.

Follow `.opencode/quick-mode.md` and the `Operating modes` section of `AGENTS.md`.

Rules:

- **Quick does not mean sloppy**: write clean, idiomatic, production-grade code and clean, focused tests. Never take shortcuts that weaken security, validation, error handling, readability, or data integrity.
- **Honor all non-negotiable invariants and `@pg/ui` rules** in `AGENTS.md` (PostgreSQL 18 only, `Decimal`/`rust_decimal`/`NUMERIC(18,4)` money, server-side maker-checker, `core-rs` authority enforcement, edge isolation, atomic ledger/outbox/audit, no secrets/ciphertext/AML-confidential data in logs, English/Arabic catalogue sync, shared XLSX pipeline, no forbidden raw HTML controls).
- **Batch all writes first, then run bare-minimum verification once**: finish every code edit and new/updated test file before executing any build or test command. Never interleave compiles, typechecks, or test runs between edits.
- **Test only the bare minimum**: after all edits are complete, run only the single smallest compile/check and targeted test command for the touched crate/file (preferring `cargo nextest run -p <pkg> -E 'test(<filter>)'` for Rust and single-file `bun test` / `vitest run` for TS/Vue). Skip workspace-wide test suites, `cargo clippy`, full `vue-tsc` sweeps, lint/UI audit/icon gates, benchmarks, Playwright, `project-design/` regeneration, and `TRACKER.md`/parts edits unless explicitly requested.
- **Deploy mode confirmation gate**: do **not** commit or deploy unless explicitly instructed. When asked to deploy to a target environment:
  1. Check whether the target config has `ENVIRONMENT=production` (if so, refuse Fast Deploy and only offer Regular Deploy).
  2. If the user has not explicitly specified **fast** or **regular** deploy, pause and ask: *"Should I run a **fast deploy** (development speed-first: `pgctl up --fast`) or a **regular deploy** (full production-grade 16-stage `pgctl up`)?"*
  3. Execute the chosen mode (`./deploy/deploy.sh <env> --fast ...` or `./deploy/deploy.sh <env> ...`) and report the deploy mode, elapsed time, changed tiers, and smoke/health result.
- **Log every quick change** in `.opencode/quick-changes.md` (date, summary, touched files, targeted test/build command run, deploy mode if any, and deferred checks/docs) for a later `/full` sweep.
- End concisely with: files changed, bare-minimum check/test result, deploy result (if requested), and deferred checks. Do not narrate skipped checks.
```

#### 2. `.opencode/commands/quick.md`

```markdown
---
description: Enter QUICK CHANGE mode (clean code, bare-minimum tests, fast/regular deploy choice)
agent: quick
---

Enter **QUICK CHANGE** mode for: $ARGUMENTS

Follow `.opencode/quick-mode.md` and the `Operating modes` section of `AGENTS.md`.

1. Write clean, invariant-compliant code and clean, focused tests — quick does not mean sloppy.
2. Complete all code and test edits before running any command; never interleave builds or tests with editing.
3. Run only the bare-minimum compile check and targeted test(s) for the touched crate/file at the end.
4. Do not commit or deploy unless explicitly instructed in `$ARGUMENTS`. If deployment is requested without specifying `fast` or `regular`, ask the user whether to run **fast deploy** (`--fast`, non-production only) or **regular deploy** before executing.
5. Append a concise entry to `.opencode/quick-changes.md` so a later `/full` sweep handles all deferred gates and `project-design/` + `TRACKER.md` updates.
```

#### 3. `.opencode/quick-mode.md`

Update `.opencode/quick-mode.md` to mirror the contract in §1.1 and §1.2, explicitly documenting:
- The **Quick ≠ Sloppy** rule (clean code + clean tests, zero invariant relaxation).
- The **Bare-Minimum Verification Matrix** (§1.2), replacing the old *"write tests, do not run them"* rule with *"write clean tests and execute only the targeted test(s) for the touched module once at the end."*
- The **Deploy Mode Prompt** (`fast` vs `regular`) and the exact commands invoked (`./deploy/deploy.sh <env> --fast --yes` vs `./deploy/deploy.sh <env> --yes`, or `./scripts/deploy-localhost.sh --fast` vs `./scripts/deploy-localhost.sh`).
- The **Production Guardrail** (never offer or run `--fast` against `ENVIRONMENT=production`).

#### 4. `.opencode/quick-changes.md`

Extend the bullet format to capture targeted test execution and deploy mode:

```markdown
- YYYY-MM-DD — **<short title>** · files: <paths> · verified: <targeted build/test command run> · deploy: <fast|regular|none> · deferred: <workspace tests, clippy, typechecks, UI audit, project-design/TRACKER updates>
```

#### 5. `.opencode/commands/full.md`

Add one explicit check to `/full`: if any pending entry in `.opencode/quick-changes.md` recorded `deploy: fast`, remind the user at the end of the `/full` summary that the target environment is currently running unoptimized fast-deploy artifacts and can be promoted with a regular `./deploy/deploy.sh <env>` when ready.

#### 6. `AGENTS.md`

Update the `## Operating modes: FULL vs QUICK CHANGE` paragraph to match the redesigned `/quick` contract (clean code, clean tests, bare-minimum targeted test execution at the end of edits, mandatory fast-vs-regular deploy prompt when deploying to non-production targets, and `.opencode/quick-changes.md` logging).

---

## Part 2: Baking Fast Deploy Directly into the Deploy Engine (`pgctl`)

### 2.1 Non-Negotiable Safety Guardrails

Fast Deploy optimizes aggressively for wall-clock developer velocity, **never** at the expense of production safety or data integrity:

| Guardrail | Enforcement Mechanism in `pgctl` | Exit Code / Behavior |
| :--- | :--- | :--- |
| **Hard Production Refusal** | In `orchestrate.rs::run_up()` Stage 1 (right after config load), if `args.fast` and `loaded.config.deployment.environment.is_production()` -> immediate refusal. **No `--i-know-what-i-am-doing` bypass.** | `EXIT_PRECONDITION (3)` with clear message: `"--fast deploy is strictly forbidden for production environments; run a regular deploy instead."` |
| **No Destructive Fresh + Fast** | Refuse `args.fast` combined with `--fresh`, `--force-fresh`, or `--rotate-certs`. Initial provisioning and PKI rotation must always run the full regular pipeline. | `EXIT_USAGE (2)` |
| **First-Time Host Detection** | In Stage 2/3, if remote `/var/lib/pgctl/state.json` is missing or `bootstrapped_at_unix == 0`, refuse `--fast` with a clear hint to run a regular deploy first. | `EXIT_PRECONDITION (3)` |
| **PKI CA Identity Guard Preserved** | Even when Stage 2 skips full P1–P3 telemetry, `pki_identity_errors()` (or the batched remote CA fingerprint check) still runs before any upload or restart so a stale local CA can never silently break mTLS. | `EXIT_PRECONDITION (3)` on mismatch |
| **Checkpoint Isolation** | Include `"fast": args.fast` in `orchestrate.rs::run_fingerprint()` so `--resume` checkpoints from a fast deploy never collide with or poison a regular deploy. | Deterministic fingerprint separation |
| **Runtime Safety Invariants** | `[profile.fast-deploy]` keeps `panic = "unwind"` (AD-10: a single request panic must never kill a payment daemon). Portal `build:fast` keeps `assetsInlineLimit: 0` (strict CSP). | Enforced in `Cargo.toml` and `vite.config.ts` |
| **Global Symlink & Rollback Safety** | Fast releases still live in `/opt/pg/releases/<fast-release-id>/` with unchanged binaries hard-linked from `/opt/pg/current/bin/`. Preserve `switch_global_release(&effective_only)` so edge-only fast deploys only move `/opt/pg/services/<edge>/current` and leave `/opt/pg/current` untouched. Update `RemoteDeployState.previous_release` so `pgctl rollback` works identically. | Standard `/opt/pg/releases/` layout |
| **Explicit Fast Artifact Marker** | Every fast release writes `/opt/pg/releases/<fast-release-id>/.fast-deploy.json` (recording profile `fast-deploy`, git SHA, timestamp, changed binaries/portals). `pgctl status` (`orchestrate.rs::run_status`) checks both `/opt/pg/current/.fast-deploy.json` and `/opt/pg/services/*/current/.fast-deploy.json`, surfacing `"fast_deploy": true` in JSON and a visible `[FAST-DEV]` badge in text output. | Visible in `pgctl status` |

### 2.2 Stage-by-Stage Acceleration Matrix (`pgctl up --fast`)

| Stage | Current Regular Implementation | Fast Deploy (`--fast`) Implementation | Exact Code Location |
| :--- | :--- | :--- | :--- |
| **Launcher** | `cargo build --quiet --release --locked -p pgctl` every run | Skip rebuild if `target/release/pgctl` exists and is newer than `bins/pgctl`, `crates/pg-deploy-config`, `crates/pg-deploy-plan`, `Cargo.lock` (override with `PGCTL_REBUILD_CLI=1`) | `deploy/deploy.sh` |
| **Stage 1: Config Load** | Full schema & secret validation | **Unchanged** (milliseconds, critical safety gate) + enforce `!environment.is_production()` + include `fast` in `run_fingerprint()` | `orchestrate.rs`, `cli.rs` |
| **Stage 2: Preflight** | Full SSH P0–P3 hardware/port/disk telemetry | Reuse cached `HostTelemetry` from `.pgctl-state/<name>/telemetry-cache.json` (if <24h old); open **pooled SSH session** per host (`HostSessionPool`); verify connectivity + remote `state.json` bootstrapped + remote CA fingerprint in **one** batched SSH call | `orchestrate.rs`, `preflight.rs`, new `ssh/pool.rs` |
| **Stage 3: Mode & Resources** | Mode detection + resource allocation | Force `mode = update` (refuse `fresh`); reuse cached `ResourcePlan` unless `config` hash changed | `orchestrate.rs` |
| **Stage 4a: Rust Build** | `cargo build --release --locked` for all 8 binaries (or `--only` subset) | **Auto-scope** to changed binaries only (via git/hash delta + `cargo metadata` dep graph, unless `--only` or `--no-auto-scope`); compile with `cargo build --profile fast-deploy --bins --locked` into isolated `target/fast-deploy/`; optional `wild`/`mold` linker if installed; skip `strip` | `backend-rs/Cargo.toml`, `build.rs`, `scripts/adaptive-cargo-env.sh` |
| **Stage 4b: Portal Builds** | Sequential `bun run build` (`vue-tsc` + minified Vite) | **Parallel** (`std::thread::scope` capped at `PGCTL_PORTAL_BUILD_PARALLEL`) `bun run build:fast` (`vite build --mode fast --minify false`) for **only changed portals**; overlap concurrently with Rust build when `PGCTL_BUILD_CONCURRENT=1` | `build.rs`, `*-front/package.json`, `*-front/vite.config.ts` |
| **Stage 5: Internal PKI** | Runs `pki init` + `pki issue` | Skip if `internal-ca.crt` + all planned leaf certs exist locally and have `>7 days` remaining validity | `orchestrate.rs` |
| **Stage 6: Release Package** | Copies all 8 bins + `share/db`, computes full SBOM, compresses with **`zstd -19`** | **Bypass monolithic archive & SBOM completely.** Compute SHA-256 only for built binaries + `share/db/migrations.sha256` | `orchestrate.rs`, `release/build.rs` |
| **Stage 7: Bootstrap & Firewall** | Runs `apt`/`dnf` package install, sysctl, `nftables` apply | **Skip** when remote `state.json` has `bootstrapped_at_unix > 0` and firewall/host config hash matches `.pgctl-state/<name>/infra.sha256` (override with `--fast-include-infra`) | `orchestrate.rs` |
| **Stage 8: Storage Provisioners** | Runs postgres/pgbouncer/redis/audit-log provisioners | **Skip** when storage config hash matches cached `infra.sha256` (override with `--fast-include-infra`) | `orchestrate.rs` |
| **Stage 9: Aux Services** | Converges MinIO, Object Storage, Backup Daemon, Observability | **Skip** unless `backup-daemon-rs` / `object-storage-daemon-rs` changed or aux config hash changed | `orchestrate.rs` |
| **Stage 10: Upload** | Uploads full 45+ MB `release.tar.zst` + portal tarballs (`tar --zstd` default) | **One batched SSH hash probe** on remote `/opt/pg/current/bin/*` and portal `.source.sha256`. On remote host, hard-link (`cp -al`) unchanged bins into `/opt/pg/releases/<fast-id>/bin/`. Compress each changed binary locally with `zstd -1 -T0`, upload via chunked `upload_file_streamed`, and decompress remotely after unlinking the hard-link. Package changed portals with `zstd -1 -T0` | `orchestrate.rs`, `build.rs`, `ssh/mod.rs` |
| **Stage 11: Units & Creds** | Calls `commands_ops::run_service(Install)` per service (6+ separate SSH handshakes & `daemon-reload`s) | Hash `(service_name, rendered_unit, rendered_config_env, credential_hashes)` per service against `.pgctl-state/<name>/service-install-hashes.json`; skip `run_service` entirely for unchanged services | `orchestrate.rs` |
| **Stage 12: Backup, Migrate & Seed** | Triggers **full backup** (polls up to 1800s) + runs `core-rs migrate deploy` + base/fake-rails/synthetic seeding | Compare local `{db,db/audit,db/log}/migrations.sha256` vs remote. If identical, **skip entire Stage 12**. If migrations changed: **skip pre-migration full backup** (non-prod only!), upload `share/db/`, run `core-rs migrate deploy`. Skip all seeding unless `--with-seed` | `orchestrate.rs` |
| **Stage 13: Nginx & UAT** | Re-renders Nginx vhosts/ACME + deploys UAT Studio | Skip Nginx unless Nginx/domain config hash changed (portal `current` symlink flip requires no reload). Skip UAT Studio unless `uat-studio/` hash changed or `--only uat-studio` | `orchestrate.rs` |
| **Stage 14: Activation** | Sequential `SO_REUSEPORT` `@next` start -> readiness poll -> drain (15s) -> main restart -> `@next` stop | **Direct Parallel Restart**: Flip `/opt/pg/services/<svc>/current` symlinks (and `/opt/pg/current` only when `switch_global_release` is true), then run **one** `systemctl restart <changed-units...>` command per host (including `pg-core-sandbox` whenever `core-rs` changed). Prune old releases asynchronously | `orchestrate.rs` |
| **Stage 15: Verify** | Full cross-host mTLS verification matrix (`DEFAULT_VERIFY_TIMEOUT = 45s`) | **Filtered Fast Smoke Probe**: Reuse `verification_checks(&plan_data)` filtered strictly to restarted services (skipping untouched services, storage, and public ACME checks) with a 10s timeout | `orchestrate.rs`, `commands_verify.rs` |
| **Stage 16: Watch Window** | Multi-minute live `/metrics` polling + auto-rollback | **Automatically skipped** (`skip_watch = true`) | `orchestrate.rs` |

---

### 2.3 Compilation Acceleration Layer (Deep Technical Spec)

#### A. Dedicated Rust Cargo Profile: `[profile.fast-deploy]`

Add `[profile.fast-deploy]` to `backend-rs/Cargo.toml`. Using a named custom profile gives it an **isolated artifact directory (`backend-rs/target/fast-deploy/`)** so fast deploys never evict or invalidate `target/release/` (regular deploys) or `target/debug/` (local tests).

```toml
# Fast development deployment profile (`pgctl up --fast`).
# Isolated under `backend-rs/target/fast-deploy/` so regular `--release` and `dev` caches stay warm.
# Strictly forbidden for production environments (enforced by `pgctl`).
[profile.fast-deploy]
inherits = "dev"
opt-level = 0
debug = 0
lto = false
codegen-units = 256
incremental = true
overflow-checks = false
panic = "unwind"   # Preserves AD-10: single request panic must not crash payment process
strip = "none"     # Unnecessary when debug = 0

# Optimize only CPU-bound crypto/compression dependencies once into target/fast-deploy/deps
# so login (bcrypt), mTLS (ring/rsa), vault (aes-gcm), and HTTP compression remain responsive
# at runtime without slowing down cold builds of all ~400 crates or incremental workspace edits.
[profile.fast-deploy.package.bcrypt]
opt-level = 2
[profile.fast-deploy.package.aes-gcm]
opt-level = 2
[profile.fast-deploy.package.rsa]
opt-level = 2
[profile.fast-deploy.package.ring]
opt-level = 2
[profile.fast-deploy.package.sha2]
opt-level = 2
[profile.fast-deploy.package.ed25519-dalek]
opt-level = 2
[profile.fast-deploy.package.brotli]
opt-level = 2
[profile.fast-deploy.package.flate2]
opt-level = 2
```

#### B. Linker, Cache & Toolchain Rules (Grounded in 2026 Rust Research)

1. **Linker (`rust-lld` default + optional `wild`/`mold`):**
   - `backend-rs/rust-toolchain.toml` pins Rust `1.100.1`. Since Rust 1.90.0, `rust-lld` is already the default linker on `x86_64-unknown-linux-gnu` (eliminating GNU `ld` overhead).
   - In `build.rs`, support an optional opt-in env var `PGCTL_FAST_LINKER=auto|lld|wild|mold`. When `auto`, if `wild` or `mold` is detected on `$PATH` (and `clang` is present for `mold`), inject `-C link-arg=-fuse-ld=<path>` into `RUSTFLAGS` only for `--profile fast-deploy`. Otherwise stay on default `rust-lld` (avoiding brittle missing-tool failures).
2. **Local Incremental vs Ephemeral CI `sccache` (Mutually Exclusive Rule):**
   - Research confirms `sccache` skips caching any `rustc` invocation containing `-C incremental`.
   - Therefore, in `build.rs`:
     - **Default local workstation `--fast`:** keep `CARGO_INCREMENTAL=1` (from `incremental = true`) and **do not** force `RUSTC_WRAPPER=sccache` (gives sub-2s incremental rebuilds on local disk).
     - **If operator explicitly sets `RUSTC_WRAPPER=sccache` (or `CI=true` with `sccache`):** automatically export `CARGO_INCREMENTAL=0` so `sccache` achieves high cache hit rates instead of silently bypassing cache.
3. **Memory-Aware Concurrency (`adaptive-cargo-env.sh` & `build.rs`):**
   - Because `[profile.fast-deploy]` disables LTO and uses `opt-level = 0`, peak RAM per `rustc` job drops from ~2 GiB (release fat LTO) to ~0.75–1.0 GiB.
   - Update `adaptive_cargo_env()` for `RustBuildProfile::FastDeploy` to compute `jobs = (mem_kb / 1_048_576).clamp(1, cpus)` — doubling compile parallelism on 4–8 GiB WSL/laptops without risking OOM.
4. **Optional Follow-Up (Workspace Hygiene):**
   - `backend-rs/Cargo.toml` currently uses `edition = "2021"` while pinning `rust-version = "1.97"` / toolchain `1.100.1`. Upgrading to `edition = "2024"` enables merged doctests on stable Rust (zero downside, faster `/full` doctest runs).

#### C. Changed-Target Auto-Scoping (`backend-rs/bins/pgctl/src/fast_scope.rs`)

When `pgctl up --fast` is invoked **without** `--only` (and without `--no-auto-scope`):

1. Read the last deployed git commit SHA from `.pgctl-state/<name>/fast-deploy-state.json` (keyed per deployment name & host).
2. Run `git diff --name-only <last_sha>..HEAD` plus `git status --porcelain` (to include uncommitted working-tree changes — essential for `/quick`!).
3. Map every dirty path onto affected targets:
   - `backend-rs/bins/<bin>/**` -> include `<bin>`.
   - `backend-rs/crates/<crate>/**` -> resolve reverse workspace dependencies via `cargo metadata --no-deps --format-version 1` (cached by `Cargo.lock` SHA-256) and include every release binary in `RELEASE_BINARIES` that transitively depends on `<crate>`.
   - `backend-rs/Cargo.toml` or `backend-rs/Cargo.lock` -> include all enabled release binaries.
   - `backend-rs/db/**` -> mark `migrations_dirty = true` and include `core-rs`.
   - `admin-front/**`, `merchant-front/**`, `checkout-front/**`, `fake-rails-front/**` -> include only that specific portal.
   - `packages/ui/**` -> include all enabled portals.
   - `uat-studio/**` -> include `uat-studio`.
   - `deploy/**` or `pgctl.toml` -> mark `infra_config_dirty = true`.
4. **Sandbox Co-Restart Rule:** When `core-rs` is included in changed binaries and `plan_data.services` contains `pg-core-sandbox`, automatically include both `pg-core-back` and `pg-core-sandbox` in Stage 14 restart units (both execute the `core-rs` binary).
5. If no previous fast-deploy state exists (first fast deploy after a regular deploy), fall back to compiling all enabled roles with `[profile.fast-deploy]` and record the baseline state.
6. Print a single concise summary line at Stage 4:
   `[4/16] fast auto-scope: rust=[core-rs] portals=[admin-front] migrations=unchanged infra=unchanged`

#### D. Frontend Fast Build (`build:fast`) & Parallelism

1. Add a `build:fast` script to all four portal `package.json` files (`admin-front`, `merchant-front`, `checkout-front`, `fake-rails-front`):
   ```json
   "build:fast": "vite build --mode fast --minify false"
   ```
   - Skips `vue-tsc --build` (already deferred to `/full` or checked separately).
   - Disables JS and CSS minification (`cssMinify` automatically turns off in Vite/Rolldown when `minify` is `false`).
   - Preserves `build.assetsInlineLimit: 0` from `vite.config.ts` so strict CSP is never violated.
   - In all four portals' `vite.config.ts` (`admin-front`, `merchant-front`, `checkout-front`, `fake-rails-front` — verified all four export `({ mode }) => defineConfig(...)`), update `build` to:
     ```ts
     build: {
       assetsInlineLimit: 0,
       reportCompressedSize: mode !== "fast",
       sourcemap: false,
     }
     ```
2. **Parallel Portal Builds in `build.rs`:**
   - Replace the sequential `for dir_name in targets` loop in `build_frontends()` with a bounded `std::thread::scope` worker pool sized by `PGCTL_PORTAL_BUILD_PARALLEL` (default `min(targets.len(), max(1, mem_gb / 3))`).
   - Key the frontend build cache marker by mode (`{dir_name}.fast.sha256` vs `{dir_name}.release.sha256`) so switching between fast and regular deploys never serves an unminified `dist/` bundle in a regular deploy.
3. **Concurrent Rust + Portal Overlap:**
   - In `orchestrate.rs` Stage 4, when both Rust binaries and portals need rebuilding and `PGCTL_BUILD_CONCURRENT=1` (or `fast` mode with `mem_kb >= 8 GiB`), run `build_rust_release()` and `build_frontends()` concurrently in two scoped threads.

---

### 2.4 Packaging, Transport & Activation Acceleration (Deep Technical Spec)

#### A. SSH Connection Pooling (`backend-rs/bins/pgctl/src/ssh/pool.rs`)

Currently, `orchestrate.rs` calls `connect_host()` separately in Stage 2, Stage 5 (CA check), Stage 7 (bootstrap), Stage 7 (firewall), Stage 8 (storage), Stage 10 (upload), Stage 9 (aux), Stage 12 (migrate), Stage 11 (units — 6+ times via `run_service`), Stage 13 (nginx), Stage 14 (handoff), and Stage 15 (verify) — opening **10+ sequential SSH handshakes** to the same host.

Introduce a lightweight `HostSessionPool`:
- `BTreeMap<String, RemoteRunner>` keyed by `host.name`, wrapped in `Mutex` for parallel host closures.
- Methods: `take_or_connect(host, ...)`, `return_session(host_name, runner)`, `close_all()`.
- Automatically reconnects once if a pooled session returns an EOF/broken-pipe transport error.
- Used in `--fast` mode first (and safe to reuse in regular mode as a follow-up).

#### B. Eliminating `zstd -19` & Implementing Chunked `zstd -1 -T0` Delta Upload

> **Transport Safety Note (Verified in `ssh/mod.rs`):** `run_privileged_with_stdin()` prepends `sudo_password + '\n'` into a single in-memory `Vec<u8>` with no chunk retry. For multi-megabyte binaries over WAN links (such as `102.203.203.96`), **never** pipe raw binaries through `run_privileged_with_stdin()`. Instead, compress locally with `zstd -1 -T0` (~0.1s) and reuse `runner.upload_file_streamed()` (1 MiB chunks, 3x retry, SHA-256 verified, already skips identical remote files).

In `orchestrate.rs` Stage 6 + Stage 10 when `args.fast` is true:

1. **Skip `release::build::build()`** (no temp staging of all 8 binaries, no SBOM, no `zstd -19` archive).
2. **Generate a fast release ID:** `fast-<short_commit>-<unix_ts>` (e.g., `fast-831dcebc-1796915000`).
3. **Single Batched Remote Hash Probe:** Execute one SSH command on the target host that prints:
   - `sha256sum /opt/pg/current/bin/* 2>/dev/null || true`
   - `cat /opt/pg/current/share/db/migrations.sha256 /opt/pg/current/share/db/audit/migrations.sha256 /opt/pg/current/share/db/log/migrations.sha256 2>/dev/null || true`
   - `cat /var/www/pg-{admin,merchant,checkout,fake-rails}/current/.source.sha256 2>/dev/null || true`
4. **Remote Hard-Link Base Tree:** Create `/opt/pg/releases/<fast-id>/bin` and hard-link all unchanged binaries and `share/db` from `/opt/pg/current/` (`cp -al /opt/pg/current/bin/. /opt/pg/releases/<fast-id>/bin/ && cp -al /opt/pg/current/share /opt/pg/releases/<fast-id>/share`). Cost: **<5 ms**.
5. **Chunked `zstd -1 -T0` Delta Binary Upload:** For each binary in `changed_bins` whose local SHA-256 differs from remote:
   - Compress locally into a temp file via `zstd -q -1 -T0 -f <local_bin> -o <state_root>/fast-tmp/<bin>.zst`.
   - Upload `<bin>.zst` via `runner.upload_file_streamed(&zst_path, &remote_zst, 0o600, 1024 * 1024)`.
   - After all changed `.zst` files finish uploading, run **one** batched remote unpack script that **first unlinks** each hard-linked target (`rm -f /opt/pg/releases/<fast-id>/bin/<bin>` — critical so the previous release's inode is never mutated!), decompresses via `zstd -d -f --rm <remote_zst> -o /opt/pg/releases/<fast-id>/bin/<bin>`, and sets `chmod 0755` + `chown root:root`.
   - Fallback: if `zstd` is absent locally or remotely, stream the uncompressed binary directly via `upload_file_streamed()`.
6. **Fast Portal Packaging:** Update `package_portal_dist_tarball()` to accept a `fast: bool` flag:
   - Regular: `tar --zstd -cf ...`
   - Fast: `tar -C <dist_dir> -cf - . | zstd -1 -T0 -q -f -o <out_archive>` and write `.source.sha256` inside `dist/` so subsequent fast deploys skip unchanged portals on the remote host too.

#### C. Stage 12 Migration Fast-Path

In `orchestrate.rs` Stage 12 when `args.fast` is true:
1. Compare local `backend-rs/db/migrations.sha256`, `audit/migrations.sha256`, and `log/migrations.sha256` against the hashes returned by the Stage 10 batched probe.
2. If all three match: log `[12/16] migrations unchanged (fast skip)` and skip Stage 12 + 12b completely.
3. If any differ:
   - Sync updated `backend-rs/db/` into `/opt/pg/releases/<fast-id>/share/db/`.
   - **Skip the pre-migration full backup trigger** (safe because Stage 1 already hard-refused `Environment::Production`).
   - Run `core-rs migrate deploy` against the target DBs.
   - Skip base/fake-rails/synthetic seeding unless `--with-seed` was explicitly passed.

#### D. Stage 14 Direct Parallel Restart & Stage 15 Filtered Fast Smoke Probe

In `orchestrate.rs` Stage 14 when `args.fast` is true:
1. Determine `changed_units`: only systemd units whose binary was uploaded (including both `pg-core-back` and `pg-core-sandbox` when `core-rs` changed) OR whose `config.env`/unit hash changed in Stage 11.
2. Execute **one** batched privileged SSH command per host:
   ```bash
   set -eu
   # Atomic per-service symlink switches for changed units
   ln -sfn /opt/pg/releases/<fast-id> /opt/pg/services/<svc>/current
   # Switch /opt/pg/current ONLY when switch_global_release(&effective_only) is true
   ln -sfn /opt/pg/releases/<fast-id> /opt/pg/current
   # Parallel restart of ONLY changed services (systemd restarts listed units concurrently)
   systemctl restart <changed-units...>
   ```
3. Write `.fast-deploy.json` into `/opt/pg/releases/<fast-id>/` and update `/var/lib/pgctl/state.json` (preserving `previous_release` for rollback).
4. In Stage 15 (`commands_verify.rs`): reuse `verification_checks(&plan_data)` filtered strictly to `changed_units` (preserving all existing mTLS client-cert logic for `core-rs`, `backup-daemon-rs`, and `object-storage-daemon-rs`), with a fast 10-second timeout instead of `DEFAULT_VERIFY_TIMEOUT` (45s).

---

### 2.5 Exact CLI & API Contract Additions

#### 1. `backend-rs/bins/pgctl/src/cli.rs` (`UpArgs`)

```rust
    /// Fast development deploy: uses `[profile.fast-deploy]`, unminified parallel portal builds,
    /// changed-target auto-scoping, delta `zstd -1` upload, parallel direct restarts, and fast
    /// smoke verification. Hard-refused on production environments and `--fresh`/`--rotate-certs`.
    #[arg(long)]
    pub fast: bool,

    /// With `--fast`, disable git/hash changed-target auto-scoping and build/deploy all enabled tiers.
    #[arg(long, requires = "fast")]
    pub no_auto_scope: bool,

    /// With `--fast`, still run infrastructure/storage/firewall/nginx convergence stages.
    #[arg(long, requires = "fast")]
    pub fast_include_infra: bool,

    /// With `--fast`, run idempotent database/Fake Rails seeding even when skipped by default.
    #[arg(long, requires = "fast")]
    pub with_seed: bool,
```

> **Backward Compatibility:** Keep existing `--fast-build` / `PGCTL_BUILD_FAST=1` unchanged so existing CI/operator scripts that want a thin-LTO release build continue to work identically.

#### 2. `backend-rs/bins/pgctl/src/build.rs` (`RustBuildProfile`)

Replace the `fast_build: bool` parameter in `build_rust_release()` with an explicit enum:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RustBuildProfile {
    /// Production release (`--release`, fat LTO, cgu=1, stripped).
    Release,
    /// Legacy `--fast-build` (`--release` with thin LTO, cgu=16, debug=0).
    FastRelease,
    /// Development fast deploy (`--profile fast-deploy`, opt-level=0, debug=0, lto=false, incremental=true).
    FastDeploy,
}
```

Output binary directory resolution:
- `Release` / `FastRelease` -> `backend-rs/target/release`
- `FastDeploy` -> `backend-rs/target/fast-deploy`

#### 3. `deploy/deploy.sh` Smart `pgctl` Bootstrap

Add automatic staleness detection before rebuilding `pgctl`:
- If `PGCTL_BIN` is unset and `PGCTL_SKIP_BOOTSTRAP` is not `1`:
  - Check if `backend-rs/target/release/pgctl` exists AND has no newer source files under `backend-rs/bins/pgctl`, `backend-rs/crates/pg-deploy-config`, `backend-rs/crates/pg-deploy-plan`, or `backend-rs/Cargo.lock` (`find ... -newer "${PGCTL_BIN}" -print -quit`).
  - If up to date, skip `cargo build --release -p pgctl` immediately (saves 5–30s on every deploy).
  - Allow forcing a rebuild via `PGCTL_REBUILD_CLI=1`.

#### 4. `scripts/deploy-localhost.sh --fast`

Add `--fast` flag support to `scripts/deploy-localhost.sh`:
- Builds Rust binaries with `cargo build --profile fast-deploy` instead of `--release` (pointing `CORE_BIN` and `PGCTL_BIN` to `backend-rs/target/fast-deploy/`).
- **Critical (`commands_local.rs` compatibility):** Export `PGCTL_LOCAL_BIN_DIR="$ROOT/backend-rs/target/fast-deploy"` when invoking `"$PGCTL_BIN" local up --profile full --config "$PGCTL_TOML"` so `pgctl local up` launches the fast-deploy binaries instead of falling back to `target/release`.
- Builds only changed portals in parallel with `bun run build:fast`.
- Skips `seed base`, `admin dev-users`, and `seed fake-rails` when a local `.local/.seeded` marker already exists (unless `--reseed` is passed).

---

## Part 3: Phased Implementation Roadmap

Execute in five dependency-ordered phases so every phase compiles and passes targeted tests before moving to the next:

| Phase | Scope | Exact Files to Modify / Create | Key Deliverable |
| :--- | :--- | :--- | :--- |
| **Phase 1: OpenCode `/quick` Redesign** | Agent, commands, quick-mode spec, AGENTS.md | `.opencode/agents/quick.md`, `.opencode/commands/quick.md`, `.opencode/commands/full.md`, `.opencode/quick-mode.md`, `.opencode/quick-changes.md`, `AGENTS.md` | Clean-code + bare-minimum-test `/quick` mode with mandatory fast-vs-regular deploy prompt |
| **Phase 2: Build Profiles & Launcher** | Cargo profile, frontend fast build, adaptive env, launcher | `backend-rs/Cargo.toml`, `scripts/adaptive-cargo-env.sh`, `deploy/deploy.sh`, `{admin,merchant,checkout,fake-rails}-front/package.json`, `{admin,merchant,checkout,fake-rails}-front/vite.config.ts` | `[profile.fast-deploy]`, `build:fast`, smart `pgctl` skip-rebuild in `deploy.sh` |
| **Phase 3: `pgctl` Build & Delta Engine** | `RustBuildProfile`, parallel portals, auto-scoping, chunked `zstd -1 -T0` delta upload, SSH pool | `backend-rs/bins/pgctl/src/build.rs`, `backend-rs/bins/pgctl/src/ssh/pool.rs` (new), `backend-rs/bins/pgctl/src/ssh/mod.rs`, `backend-rs/bins/pgctl/src/fast_scope.rs` (new) | Changed-target auto-scoping, concurrent Rust+Portal builds, pooled SSH, chunked delta upload |
| **Phase 4: `pgctl up --fast` Orchestrator** | CLI flags, prod guardrail, checkpoint isolation, fast stage skips, fast migrate, parallel restart, filtered smoke verify, `status` badge | `backend-rs/bins/pgctl/src/cli.rs`, `backend-rs/bins/pgctl/src/orchestrate.rs`, `backend-rs/bins/pgctl/src/commands_verify.rs`, `backend-rs/bins/pgctl/src/state.rs` | Complete end-to-end `pgctl up --fast` baked into the deploy engine |
| **Phase 5: Localhost, Tests & Canonical Docs** | Localhost `--fast` (`PGCTL_LOCAL_BIN_DIR`), unit tests, `project-design/` + `TRACKER.md` | `scripts/deploy-localhost.sh`, `tests/unit/deploy-launcher.test.ts`, `backend-rs/bins/pgctl/src/{build,orchestrate,cli}.rs` tests, `project-design/parts/07-deploy/**`, `project-design/TRACKER.md`, `docs/runbooks/testserver-deployment.md` | Full test coverage, updated canonical design docs, and verified test-server runbook |

---

## Part 4: Verification, Testing & Benchmarking Plan

### 4.1 Required Unit & Integration Tests

Add the following deterministic tests (no live SSH or production hosts required):

1. **Production Refusal Test (`orchestrate.rs`):** `fast_deploy_refused_on_production_even_with_override_flag` — asserts `run_up()` with `Environment::Production`, `args.fast = true`, and `args.i_know_what_i_am_doing = true` returns `EXIT_PRECONDITION` before any build or SSH call.
2. **Incompatible Flag & Checkpoint Tests (`orchestrate.rs` / `cli.rs`):** Asserts `--fast` combined with `--fresh`, `--force-fresh`, or `--rotate-certs` exits with `EXIT_USAGE`, and `run_fingerprint()` produces distinct hashes for `fast = true` vs `fast = false`.
3. **Profile Resolution Tests (`build.rs`):** Asserts `RustBuildProfile::FastDeploy` targets `backend-rs/target/fast-deploy`, passes `--profile fast-deploy`, skips `strip`, and sets `CARGO_INCREMENTAL=0` only when `RUSTC_WRAPPER=sccache` is active.
4. **Auto-Scope Dependency Mapping Tests (`fast_scope.rs`):**
   - Editing `backend-rs/crates/pg-ledger/src/lib.rs` selects `core-rs` (and includes both `pg-core-back` and `pg-core-sandbox` in restart units when sandbox is enabled).
   - Editing `admin-front/src/pages/foo.tsx` selects **zero** Rust packages and only `admin-front`.
   - Editing `packages/ui/src/PgButton.tsx` selects all enabled portals and zero Rust packages.
   - Editing `backend-rs/db/migrations/...` sets `migrations_dirty = true` and selects `core-rs`.
5. **Mode-Isolated Portal Cache Test (`build.rs`):** Asserts a `build:fast` marker (`admin-front.fast.sha256`) never satisfies a regular release build check (`admin-front.release.sha256`).
6. **Launcher Skip-Rebuild Test (`tests/unit/deploy-launcher.test.ts`):** Asserts `deploy/deploy.sh` skips `cargo build -p pgctl` when `target/release/pgctl` is newer than deploy crate sources, and rebuilds when a source file is touched or `PGCTL_REBUILD_CLI=1` is set.
7. **Hard-Link & Global Symlink Safety Tests (`orchestrate.rs`):** Asserts the generated remote delta script unlinks `/opt/pg/releases/<fast-id>/bin/<changed>` before decompressing the new binary (preserving the previous release's inode), and leaves `/opt/pg/current` unchanged on edge-only fast deploys.

### 4.2 Real-World Benchmark Protocol (Test Server `102.203.203.96`)

After implementation, run and record three timed comparisons against `deploy/deploy.testserver.env` with `--verbose` (which prints per-stage durations):

1. **Single-line Rust edit (`bins/core-rs`):** Compare `./deploy/deploy.sh deploy/deploy.testserver.env --only core --yes` (regular) vs `./deploy/deploy.sh deploy/deploy.testserver.env --fast --yes` (warm fast deploy). Target: **< 25 seconds** end-to-end.
2. **Single-line Frontend edit (`admin-front`):** Compare regular `--only admin` vs `--fast`. Target: **< 15 seconds** end-to-end (zero Rust compilation, single portal unminified Vite build + delta upload).
3. **Full Multi-Tier Warm Fast Deploy (`--fast --no-auto-scope`):** Verify all services restart cleanly, `pgctl status` shows the `[FAST-DEV]` badge, `pgctl rollback` reverts cleanly to the previous release, and a subsequent regular deploy restores production-optimized release binaries.

### 4.3 Completeness Gate (Before Marking Implementation Done)

```bash
cd backend-rs && cargo fmt --all --check
cd backend-rs && cargo clippy -p pgctl -p pg-deploy-config -p pg-deploy-plan --all-targets -- -D warnings
cd backend-rs && cargo nextest run -p pgctl -p pg-deploy-config -p pg-deploy-plan
bun test tests/unit/deploy-launcher.test.ts
cd admin-front && bun run build:fast
bun scripts/project-design/build.ts --check
git diff --check
```