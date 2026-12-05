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
  - Patroni/etcd cannot converge: the TLS material is never issued and both data directories are not provisioned.
  - Sandbox on a separate host can miss the Fake Rails seed and blueprint sync; a fresh sandbox is seeded from base data only.
  - The pre-migration backup requires `python3` on the backup host (used to parse the daemon JSON); a host without it fails closed before migrating.
  - The pre-migration failure path has no explicit operator override; a maintenance run without a backup must disable `services.backup` deliberately.
  - `--only`/`--nodes` do not scope every mutation stage, checkpoints carry no selection/release fingerprint, and stage-15 verification checks listeners rather than the expected release.
  - Preflight does not honor `--accept-new-host-keys`; `LAN_ALLOWED_CIDRS` is shared between SSH and admin/portal allowlists, so an empty or broad value can expose or lock out SSH.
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

### 3.6 Parallel audit findings and disposition

A parallel read-only audit covered PKI/storage TLS, config/env adaptation, the 16-stage orchestrator, firewall/network/preflight, service/handoff/verify, migrations/seeds, the GitHub workflow and the docs/test matrix. The confirmed findings are tracked here; fixed items are in the current tree, the rest are the implementation backlog.

| Area | Finding | Severity | Status |
| :--- | :--- | :--- | :--- |
| Firewall | A restricted rule emitted an unqualified accept line for the IP family with no sources, opening SSH/DB/edge ports to any address of that family. | P0 | Fixed: only the restricted family is rendered, with regression tests. |
| Object storage | Remote core never received `OBJECT_STORAGE_ORPHAN_SWEEP_ENABLED`, GC/trash/KEK flags; with a shared Live/Sandbox vault a plane's sweep could trash the other plane's active blobs. | P0 | Fixed: core env renders the flags and disables the destructive sweep when Sandbox shares the vault. |
| PKI/Redis | `tls-auth-clients yes` rejected the provisioner's own PING/ACL probes and the core because only the CA was delivered. | P0 | Fixed: client leaf uploaded beside server material, probes use it, core receives it through `LoadCredential`, verify fails closed. |
| PKI/audit-log | Dedicated audit/log HBA omitted the tier owner/writer roles used by remote core/backup. | P0 | Fixed for dedicated clusters; shared-primary writer rules remain. |
| Runtime config | Generated `runtime-config.js` used SCREAMING_SNAKE keys while the admin SPA reads camelCase; the Academy certificate URL was never emitted. | P1 | Fixed: camelCase payload, `academyCertificateVerifyUrl` from the checkout public host. |
| Force-fresh | `--fresh/--force-fresh` runs the destructive pre-wipe without a `--only` scope guard and dumps only the Live DB; Sandbox/audit/log and object-vault blobs can be destroyed without a dump. | P0 | Fixed: the pre-wipe refuses a selection without both storage and migration tiers, dumps every existing database and snapshots the shared vault/Fake Rails state; an unreachable data directory fails closed. |
| Pre-migration backup | The update backup trigger is fire-and-forget (`|| true`), so migrations can run without a verified backup. | P0 | Fixed: the trigger posts a JSON job, polls the daemon catalog and aborts the deploy on a missing daemon, rejected trigger, FAILED run or timeout. |
| PostgreSQL/PgBouncer | A dedicated PgBouncer host is unusable: `[databases]` points at its own loopback and runtime URLs target the primary host's pooler port. | P0 | Fixed: `pgbouncer.ini` points at the primary peer address and runtime DSNs select the pooler host (loopback only when the service is co-located). |
| Patroni/etcd | Patroni/etcd TLS material is required but never issued or uploaded. | P0 | Backlog: PKI leaves, both TLS dirs, SAN/EKU checks. |
| Backup daemon | Remote backup daemon lacks PG/AUDIT/REPLICATION settings, PostgreSQL client certs and the object-storage URL/KEK; pre-migration trigger paths are never populated. | P1 | Fixed: env renders primary/audit/replication endpoints, `verify-full` TLS and the vault URL; owner/audit client leaves, PG passwords and the KEK arrive through `LoadCredential`, and the launcher exports them. The trigger uses the daemon's private bind address. |
| Sandbox multi-host | Sandbox migrate/seed can run without `EXECUTION_PLANE=SANDBOX`, Fake Rails seed is not run for Sandbox, and a remote sandbox core lacks a reachable Fake Rails control URL. | P0/P1 | Fixed the control URL and `FAKE_RAILS_ENABLED` for the sandbox core; the sandbox DSN already carries `app.execution_plane=SANDBOX`. Blueprint sync remains a feature gap. |
| Orchestrator selection | `--only`/`--nodes` do not scope storage/firewall/auxiliary/nginx/migrations; a partial admin deploy can switch `/opt/pg/current` and upload core binaries. | P0/P1 | Backlog: thread one host/service allowlist through every mutation stage; the destructive fresh path is now guarded. |
| Checkpoints/verify | Checkpoints carry no config/selection/release fingerprint; verify only checks listener health, not the expected release; watch rollback is not selection- or schema-guarded. | P1 | Partial: fresh runs skip watch (no prior release exists), and a watch breach without state now reports a failed rollback instead of a successful one. Full selection/release fingerprints remain backlog. |
| Preflight/host keys | `--accept-new-host-keys` is not applied to preflight; an empty/whitespace `LAN_ALLOWED_CIDRS` opens SSH; the runner IP is added to the full LAN allowlist rather than SSH-only. | P0/P1 | Partly fixed: preflight honours the flag, the workflow override still adds the runner IP, cleanup is `if: always()`, and a `/0` LAN allowlist is rejected without the public-admin acknowledgement. Backlog: a dedicated SSH-only allowlist. |
| CI/tooling | Portal/test jobs did not install `packages/ui`, UAT tested before building `dist`, and the test-inventory walker included `node_modules`, making the design gate machine-dependent. | P1 | Fixed: CI dependency order, build-before-test, walker skips build/dependency trees. |
| Speed | Frontend installs/builds are repeated every run, the release archive is timestamped, and the Rust profile is memory-sensitive. | P2 | Improved: Bun/`node_modules` cache, parallel installs, combined Rust/portal memory budget, `--locked`, deterministic `debug=0`, pinned Bun and a larger-runner input. Backlog: deterministic archive timestamps. |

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
