---
id: deploy.engine-audit
title: Deployment Engine Audit and Optimization
status: partial
confidence: medium
last_verified: 2026-12-05
verified_against: rust-deploy-engine-pgctl-v3+working-tree
code:
  - backend-rs/bins/pgctl/src/**
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-deploy-plan/src/**
  - scripts/adaptive-cargo-env.sh
  - .github/workflows/fresh.yml
design_sources:
  - design/03-deployment/smart_env_driven_deployment_engine_v3_plan.md
  - design/14-rust-port/07_deploy_engine_v2.md
  - design/14-rust-port/10_retiring_typescript_backend.md
tests:
  - backend-rs/crates/pg-deploy-plan/src/storage/redis.rs
  - backend-rs/crates/pg-deploy-plan/src/systemd.rs
  - backend-rs/crates/pg-deploy-plan/src/lib.rs
  - backend-rs/crates/pg-deploy-plan/src/service_env.rs
  - tests/unit/fresh-deploy-workflow.test.ts
  - tests/unit/adaptive-cargo-env.test.ts
gaps:
  - The cross-module TLS path contract is not yet enforced by a preflight lint; Redis was fixed, other materials may still drift.
  - Multi-host audit/log authentication uses the app-role client leaf with `verify-ca`; dedicated writer leaves and `verify-full` per connection are not wired. A shared primary cluster still needs the writer rules in the primary HBA.
  - Redis Sentinel hosts on separate machines do not receive the Redis client leaf through the current storage credential binding.
  - The deployment test matrix does not exercise every topology/OS/TLS/sandbox permutation in one gate.
---

# Deployment Engine Audit and Optimization

## 1. Purpose

This part records the root-cause audit of the Rust deployment engine (`pgctl`, `pg-deploy-config`, `pg-deploy-plan`, the GitHub fresh workflow and `deploy/deploy.sh`) and the optimization roadmap. It exists because repeated live failures were being fixed one symptom at a time. The goal is to make the engine adaptive and correct across topologies, node counts and locations, and to make failures visible before a host is mutated.

## 2. Audit method

- Parallel read-only audits of PKI/storage TLS, config import/validation, the 16-stage orchestrator, network/firewall/preflight, service install/handoff/verify, migrations/seeds, the GitHub workflow and the docs/test matrix.
- Reproduction from the live GitHub Actions logs and direct read-only inspection of the remote host.
- Static cross-checks of rendered paths, credential ids, update scripts and environment keys.
- No local compilation on the WSL host during the audit; builds run on the GitHub runner.

## 3. Confirmed root causes and fixes

### 3.1 Redis mTLS client material was never delivered

`tls-auth-clients yes` rejects a client that presents no certificate. The Redis server was healthy, but the provisioner's `redis-cli` PING/ACL probes and the core service only received `ca.crt`. The live journal showed `peer did not return a certificate` every second.

Fixed:

- the PKI storage plan and the Redis provisioner share `REDIS_TLS_DIR`;
- `build_storage_tls_bindings` uploads `redis-client.crt/key` as `/etc/pg-redis/tls/client.crt/key`;
- `redis_apply_script`, `redis_checked_script`, Sentinel apply and Sentinel monitor pass `--cert/--key`;
- `verify-tls-material` fails closed when the client leaf is missing;
- Redis verify probes run privileged and read-only so the 0600 client key is not exposed to the deploy account;
- core receives `redis-client.crt/key` through `LoadCredential` and reads `REDIS_CA_CERT_PATH`, `REDIS_CLIENT_CERT_PATH`, `REDIS_CLIENT_KEY_PATH` from `%d/`, not the root-only source directory.

### 3.2 Path drift between modules

The PKI plan installed Redis material under `/etc/redis/tls`; the provisioner verified `/etc/pg-redis/tls`. The fix uses a single public constant (`REDIS_TLS_DIR`) in both modules and a test that asserts the generated install paths. This is the class of bug to prevent everywhere: a path must have one owner and be consumed, not copied.

### 3.3 Builds were resource-blind

The workspace release profile uses fat LTO and one codegen unit. On a 16 GiB WSL host with no swap, eight rustc jobs plus portal builds can exhaust memory. The engine and the workflow now call `scripts/adaptive-cargo-env.sh`:

- `CARGO_BUILD_JOBS = min(cpus, MemAvailable / 2 GiB)`;
- below 12 GiB available: thin LTO, 16 codegen units, no debug info;
- portal builds are bounded by available memory;
- Rust and portal builds are sequential below 16 GiB and may overlap above it;
- explicit `CARGO_*` operator settings always win.

`pgctl` implements the same sizing for its own `cargo build`, and `deploy.sh` sources the shared script before building `pgctl`.

### 3.4 GitHub Actions had redundant sequential work

The workflow now pre-builds the nine release binaries and all portals/UAT, then deploys with `PGCTL_SKIP_BOOTSTRAP=1` and `--skip-build`. The deploy reuses the pre-built artifacts and does not rebuild them inside `pgctl`. The `runner` input selects a larger runtime; `portal_build_parallel` is an upper bound that the adaptive script may lower.

### 3.5 Audit/log remote HBA

The dedicated audit/log cluster HBA only admitted the primary's owner/app/worker roles. A remote core connects as `gw_audit_writer`/`gw_log_writer`, and the backup daemon uses the tier owner role, so those rules were missing. The audit/log `pg_hba` now appends the tier owner and writer roles for the core/backup/primary sources with `clientcert=verify-ca` (one process presents one client leaf, so the CN cannot be matched per role). A shared primary cluster still needs the same writer rules in the primary HBA; that remains a documented gap.

## 4. Root-level invariants

1. Every certificate/key path has one shared constant or a single plan field; no module repeats a literal path.
2. Every TLS listener with `tls-auth-clients yes` has a co-located client leaf and every probe uses it.
3. Runtime paths point at `%d/<credential-id>` (systemd credentials), never at the root-only `/etc/pg/credentials/<service>` source directory.
4. A missing required credential is a precondition failure before mutation, not a runtime PING failure.
5. Build settings are derived from the host: jobs, LTO, codegen units, portal concurrency and whether build groups may overlap.
6. The `.env` document is the source of truth; the engine must validate and render it, not assume a fixed topology, OS, TLS mode or node count.
7. Every supported topology has a test matrix cell; a feature is not "implemented" until its topology is exercised.
8. Secrets never enter argv, config files, logs or generated artifacts.

## 5. Optimization roadmap

### Phase 0 — stop the bleeding (implemented in this pass)

- Redis mTLS material end to end.
- Adaptive Rust/portal builds.
- Workflow pre-build + `--skip-build` reuse.
- CI compiles and tests on GitHub, not on the fragile WSL host.

### Phase 1 — correctness and fail-closed wiring

- Add a deployment wiring lint that renders every storage/service plan and checks:
  - every `tls-auth-clients yes` listener has a client leaf;
  - every provisioner verify path exists in the PKI install map;
  - every `%d` credential id is present in `LoadCredential`;
  - every env key consumed by a service is rendered or has a documented default.
- Extend the lint to the multi-host topology: audit/log writer leaves, Sentinel hosts, replicas, external storage and object storage.
- Replace remaining literal paths with shared constants.
- Add a `pgctl validate --deep` mode that runs the lint before stage 1 and refuses to mutate on any unresolved contract.

### Phase 2 — speed

- Keep the Rust build cache across failed deploys; add a content-addressed build cache for untouched crates.
- Build the portal matrix in parallel on separate runners when the selected runner is small, or on one large runner when memory permits.
- Parallelize independent host operations (`--parallel`) and keep stateful stages serialized.
- Add per-stage timing budgets and fail/warn when a stage regresses beyond its budget.
- Preflight the target's OS/package manager and resource plan before uploading a release.

### Phase 3 — adaptivity

- Generate the effective plan from the env and fail with a field-level diagnostic, never a generic runtime error.
- Support topology/detection-driven defaults for single-host, co-located storage, multi-host, IPv4/IPv6 and local/remote targets.
- Version the `.env` schema and accept older keys with deprecation warnings instead of breaking.
- Make external storage, object storage, Redis HA and backup modes first-class topology choices, with the same validation path.

### Phase 4 — topology matrix

- One gate per combination: single-host local, single-host remote, multi-host, co-located versus dedicated storage, IPv4/IPv6, certbot/custom/self-signed TLS, Redis standalone/Sentinel/disabled, PostgreSQL/PgBouncer/audit/log, object storage, backup, sandbox, fresh/update/repair.
- Live convergence assertions: after a deploy, every service's health and mTLS checks pass; after a second no-op deploy, nothing is restarted.
- A force-fresh drill that proves the pre-wipe dump and reset on an existing database.

### Phase 5 — observability

- Structured stage/timing output with a machine-readable run summary.
- Capture the failing step's stdout/stderr and the exact remote path/command in the error.
- Keep a redacted deploy transcript per run for post-mortems.

## 6. Performance targets

| Area | Target |
| :--- | :--- |
| Rust release build on a 7 GB runner | under 12 minutes after cache; no OOM |
| Portal/UAT builds | bounded by memory; no more than `PGCTL_PORTAL_BUILD_PARALLEL` at once |
| No-op deploy | under 2 minutes on one host |
| Full fresh deploy | dominated by seed/nginx/TLS; report per-stage budgets |
| Failure diagnosis | the first error names the stage, host, step and path |

## 7. Verification

- `scripts/adaptive-cargo-env.sh` unit-checked for high/low memory and explicit overrides.
- Redis tests assert client certs in apply/PING/ACL/Sentinel scripts and PKI paths.
- `systemd` tests assert `%d/redis-client-*` environment lines.
- `credentials_for_config` tests assert the Redis client leaf is only delivered when Redis TLS is enabled.
- The GitHub workflow test asserts the parallel build, adaptive script, `--skip-build` and `PGCTL_SKIP_BOOTSTRAP`.
- The topology matrix is the release gate; a live action run is the integration check, not the primary test.
