---
id: deploy.engine-audit
title: Deployment Engine Audit and Optimization
status: partial
confidence: medium
last_verified: 2026-12-18
verified_against: round3-remediation-2026-12-18
code:
  - backend-rs/bins/pgctl/src/**
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/bins/pgctl/src/sandbox_sync.rs
  - backend-rs/bins/pgctl/src/commands_verify.rs
  - backend-rs/bins/pgctl/src/commands_local.rs
  - backend-rs/bins/pgctl/src/orchestrate.rs
  - backend-rs/crates/pg-deploy-config/src/**
  - backend-rs/crates/pg-deploy-config/src/model.rs
  - backend-rs/crates/pg-deploy-config/src/validate.rs
  - backend-rs/crates/pg-deploy-config/src/policy.rs
  - backend-rs/crates/pg-deploy-config/src/import_env.rs
  - backend-rs/crates/pg-deploy-plan/src/**
  - backend-rs/crates/pg-deploy-plan/src/service_env.rs
  - backend-rs/crates/pg-deploy-plan/src/verify.rs
  - backend-rs/crates/pg-deploy-plan/src/object_storage.rs
  - backend-rs/crates/pg-deploy-plan/src/backup_daemon.rs
  - backend-rs/crates/pg-deploy-plan/src/fake_rails.rs
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/bins/core-rs/src/seed/sandbox_providers.rs
  - scripts/adaptive-cargo-env.sh
  - .github/workflows/fresh.yml
  - .github/workflows/ci.yml
design_sources:
  - design/03-deployment/smart_env_driven_deployment_engine_v3_plan.md
  - design/03-deployment/deployment_env_backup_and_restore_drill_plan.md
  - design/14-rust-port/07_deploy_engine_v2.md
  - design/14-rust-port/10_retiring_typescript_backend.md
tests:
  - backend-rs/crates/pg-deploy-plan/src/storage/redis.rs
  - backend-rs/crates/pg-deploy-plan/src/systemd.rs
  - backend-rs/crates/pg-deploy-plan/src/lib.rs
  - backend-rs/crates/pg-deploy-plan/src/service_env.rs
  - backend-rs/crates/pg-deploy-plan/src/fake_rails.rs
  - tests/unit/fresh-deploy-workflow.test.ts
  - tests/unit/adaptive-cargo-env.test.ts
  - tests/unit/deploy-launcher.test.ts
  - backend-rs/bins/pgctl/src/fast_deploy.rs
  - backend-rs/bins/pgctl/src/fast_scope.rs
  - backend-rs/bins/pgctl/src/ssh/pool.rs
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - tests/unit/sandbox-provider-seed-wiring.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
gaps:
  - **Provider redesign + audit closure (2026-12-17) implemented in the engine:** `testing_server`/`allow_official_sandbox_on_live` config + validation + Ed25519 attestation lifecycle with config fingerprint, key ids and rotation-overlap public keys + runtime expiry recheck; shared `pg-provider-policy`/`core_provider_policy` env rendering (Live core receives no Fake Rails credentials; Sandbox core receives scoped env); mandatory Fake Rails/Sandbox validation+planning (dedicated Sandbox host without role), production Fake Rails hardening/secrets/allowlist/SQLite refusal, dedicated Fake Rails PostgreSQL store/provisioning; strict verify (Live/Sandbox/Fake Rails `/ready`, control auth, DB plane flags, seed presence); Nginx/firewall/PKI/storage/verification updates; semantic `pgctl sandbox sync` excluding immutable `gateways`; D-27 per-plane vault/KEK/backup env wiring; provider-aware 20-family Sandbox seed in `pgctl up` and launchers.
  - **Residuals:** no live multi-host fresh/update deploy of the full stage (including the Fake Rails PG store and 20-family Sandbox seed); no live attested testing-server/forged-attestation external run (`BLOCKED_EXTERNAL`); pre-schema-52 vault on-disk layout requires documented rebuild/copy and a live two-host vault drill is unrecorded. External PostgreSQL policy convergence now runs `core-rs migrate plane-policy` through the owner connection and fails closed when the owner DSN is absent. Per-plane client certs/KEK keyrings, introspection rendering, persistent RSA webhook key and Fake Rails DB pre-wipe coverage are implemented and unit/integration tested.
  - The cross-module TLS path contract is not yet enforced by a preflight lint; Redis was fixed, other materials may still drift.
  - Multi-host audit/log authentication now admits the shared-primary owner/writer roles; dedicated writer leaves and per-connection `verify-full` are not wired.
  - Remote Fake Rails is served through an internal-TLS Nginx `/control` vhost with a required client certificate; the synthetic seeder remains co-located-only.
  - External TLS databases accept an operator CA/client leaf/`sslmode`; managed clusters keep the internal CA. A live external-TLS database was not exercised.
  - Hosted runners pin SSH host keys via the `DEPLOY_KNOWN_HOSTS` secret; TOFU is only the explicit fallback when it is absent.
  - PgBouncer's plaintext userlist and pooled `verify-ca` rule remove the owner/app CN binding; a dedicated pooler role with `pg_ident`/CN mapping is the follow-up.
  - Redis Sentinel hosts on separate machines receive their own server leaf and the `redis-client` leaf; a live multi-host Sentinel handshake is still unverified.
  - Patroni/etcd leaves are issued/uploaded per database node; a live three-node cluster remains a lab item.
  - The pre-migration override is logged only; it does not create a database audit row because the deploy engine is outside the business database.
  - `--only`/`--nodes` do not scope every mutation stage; checkpoints fingerprint config/source/selection/PKI rotation, but verify release identity is strict for selected tiers. The destructive fresh `--only` guard runs before build/PKI.
  - `SSH_ALLOWED_CIDRS` is a first-class SSH-only allowlist; the topology matrix still has to exercise restricted-firewall hosted runners.
  - The deployment test matrix does not exercise every topology/OS/TLS/sandbox permutation in one gate; unit/plan/integration suites and a fresh-PG workspace run cover the code, not a distributed fleet.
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
| Pre-migration override | The pre-migration failure path had no explicit override. | P2 | Fixed: `--allow-migration-without-backup` logs and continues; production also requires `--i-know-what-i-am-doing`. |
| PostgreSQL/PgBouncer | A dedicated PgBouncer host is unusable: `[databases]` points at its own loopback and runtime URLs target the primary host's pooler port. | P0 | Fixed: `pgbouncer.ini` points at the primary peer address and runtime DSNs select the pooler host (loopback only when the service is co-located). |
| Patroni/etcd | Patroni/etcd TLS material is required but never issued or uploaded. | P0 | Fixed (DC-13): `patroni-<host>`/`etcd-<host>` server-client leaves, both TLS directories in the storage plan, and `--target postgres` uploads them before `verify-tls-material`; a live three-node cluster is not exercised in CI. |
| Backup daemon | Remote backup daemon lacks PG/AUDIT/REPLICATION settings, PostgreSQL client certs and the object-storage URL/KEK; pre-migration trigger paths are never populated. | P1 | Fixed: env renders primary/audit/replication endpoints, `verify-full` TLS and the vault URL; owner/audit client leaves, PG passwords and the KEK arrive through `LoadCredential`, and the launcher exports them. The trigger uses the daemon's private bind address. |
| Sandbox multi-host | Sandbox migrate/seed can run without `EXECUTION_PLANE=SANDBOX`, Fake Rails seed is not run for Sandbox, and a remote sandbox core lacks a reachable Fake Rails control URL. | P0/P1 | Partly fixed: the control URL uses loopback for a co-located core, the sandbox DSN carries `app.execution_plane=SANDBOX`, and a remote Fake Rails host now reaches `/control` through the internal-TLS Nginx vhost with a client certificate (the synthetic seeder stays co-located-only). Blueprint sync remains a feature gap. |
| Orchestrator selection | `--only`/`--nodes` do not scope storage/firewall/auxiliary/nginx/migrations; a partial admin deploy can switch `/opt/pg/current` and upload core binaries. | P0/P1 | Backlog: thread one host/service allowlist through every mutation stage; the destructive fresh path is now guarded. |
| Checkpoints/verify | Checkpoints carry no config/selection/release fingerprint; verify only checks listener health, not the expected release; watch rollback is not selection- or schema-guarded. | P1 | Partial: a config/source/selection/PKI-rotation fingerprint now resets `--resume` checkpoints, and fresh runs skip watch. Verify still does not assert the expected release for every tier; selection/schema guards for watch remain backlog. |
| Preflight/host keys | `--accept-new-host-keys` is not applied to preflight; an empty/whitespace `LAN_ALLOWED_CIDRS` opens SSH; the runner IP is added to the full LAN allowlist rather than SSH-only. | P0/P1 | Fixed: preflight honours the flag; `SSH_ALLOWED_CIDRS` is a first-class SSH-only allowlist (falling back to `LAN_ALLOWED_CIDRS`), the workflow validates the runner is covered and refuses to widen the durable list, and a `/0` LAN allowlist still requires the public-admin acknowledgement. |
| CI/tooling | Portal/test jobs did not install `packages/ui`, UAT tested before building `dist`, and the test-inventory walker included `node_modules`, making the design gate machine-dependent. | P1 | Fixed: CI dependency order, build-before-test, walker skips build/dependency trees. |
| PKI persistence | A GitHub-hosted runner starts with no PKI. The workflow deleted its state at the end, so the next run generated a new CA and the target's existing certificates became untrusted (`BadSignature`). | P0 | Fixed fail-closed: preflight and the PKI-stage guard compare the control and target CA and refuse a mismatch unless `--rotate-certs` is explicit. The workflow restores `DEPLOY_PKI_TAR` and adds a `rotate_certs` input; `scripts/pki-export-secret.sh` produces the secret. |
| Generated data keys | On an ephemeral runner, auto-generated KMS/KEK/backup/database keys were deleted with the runner; pre-wipe dumps and the preserved backup repository became undecryptable. | P1 | Fixed: the workflow forces `AUTO_GENERATE_MISSING_SECRETS=false`; a missing key fails config validation before mutation. |
| Per-role SSH keys | A `*_SSH_KEY_PATH` in `DEPLOY_ENV` overrode the runner key and pointed at the operator's home. | P1 | Fixed: the workflow rewrites every `*_SSH_KEY_PATH` to the runner key. |
| Allowlist handling | A `lan_allowlist` override containing `0.0.0.0/0` exited before being written; newline/`#` input could inject keys into the secret-bearing `deploy.env`. | P1 | Fixed: the override is written even when broad, and only comma-separated CIDRs are accepted. |
| Launcher | `stat` did not follow a symlinked env file, and the `pgctl` bootstrap build omitted `--locked`. | P2 | Fixed: `stat -L`, `cargo build --locked`; regression tests added. |
| Remote Fake Rails | A Fake Rails host without a core was refused; the control API binds loopback. | P1 | Fixed (DC-07): a dedicated internal-TLS Nginx `/control` vhost with `ssl_verify_client on` proxies to loopback; the core presents `fake-rails-client`; a co-located-only plan is unchanged. Validation allows a remote host with a core and refuses `seed.run_synthetic` (`FAKE_RAILS_REMOTE_SEED_UNSUPPORTED`). |
| Tracked operator env | `deploy/deploy.env.testserver.local` was tracked at 0644 with secret values, despite docs saying it was git-ignored. | P1 | Fixed for future commits: untracked, added to `.gitignore`, mode 0600. Values already in history must be rotated if they were ever active. |
| Remote Fake Rails | Fake Rails always binds `127.0.0.1`, but the control URL used the peer address for a separate Fake Rails host, so a remote core got `ECONNREFUSED`/sandbox 502. | P1 | Fixed: a co-located core uses loopback; a remote core uses the internal-TLS `/control` vhost (DC-07). Both paths are covered by unit tests. |
| Shared audit/log HBA | When audit/log share the primary cluster, the primary HBA admitted only owner/app/worker roles; remote core/backup writer connections (`gw_audit_user`/`gw_logs_user`) were rejected. | P1 | Fixed: the primary plan adds the audit/log **writer** roles for every remote app source; the owner stays loopback-only so it cannot reach every database remotely. Live HBA verified with both writer roles. |
| Backup insecure HTTP | The daemon never received `BACKUP_ALLOW_INSECURE_HTTP`, and the pre-migration trigger always used `https`. | P1 | Fixed: the env renders the flag, and the trigger derives scheme, bind host and planned port from the same config. Live update trigger PASSED. |
| Replica endpoints | `PG_REPLICA_NODES` omitted the port and mangled IPv6; a non-default port or IPv6 replica was misparsed. | P2 | Fixed: render `host:port` with bracketed IPv6; the daemon parser accepts `[v6]:port`. Tests cover both. |
| Mail sink | The generic SMTP block overwrote the plaintext sink's `SMTP_SECURITY=NONE` with STARTTLS. | P2 | Fixed: sink flags win; unit test covers sink and authenticated SMTP. Live core env is `SMTP_SECURITY=NONE`, `SMTP_HOST=127.0.0.1:1025`. |
| Communication secrets | SMTP password, SMS webhook secret and Google client secret were rendered as references but never delivered; authenticated bootstrap could not work. | P2 | Fixed: three `LoadCredential`s + `_PATH` variables + startup hydration. Test asserts the unit and credential paths. |
| Pre-migration tooling | The trigger needs `python3`, but the bootstrap package list did not install it. | P2 | Fixed: `python3` (Debian) / `python` (Arch) in the base package set. |
| Fresh `--only` ordering | An invalid destructive `--only` was rejected after build/PKI/release, so a refused run could mint a new CA. | P2 | Fixed: the guard runs immediately after mode resolution, before stage 4. Regression test asserts `EXIT_PRECONDITION`. |
| Drill audit user | The restore drill paired the audit user with the primary password. | P2 | Fixed: `audit_endpoint` supplies both user and password for the audit target. |
| External TLS database | The backup daemon forces `verify-full` with the internal root for any `database.tls`, including an operator-managed external database. | P2 | Backlog: internal CA only for managed clusters; external databases need an explicit CA/client-leaf reference. |
| Known-hosts TOFU | A hosted runner starts with an empty known-hosts file and trusts the first key (`--accept-new-host-keys`). | P2 | Fixed: the workflow restores `DEPLOY_KNOWN_HOSTS` into a job-local 0600 store and omits `--accept-new-host-keys` when pinned keys exist; TOFU is only the explicit fallback when the secret is absent. |
| PgBouncer CN binding | PgBouncer's plaintext userlist plus the owner/app `verify-ca` rule removes the role CN binding. | P2 | Accepted trade-off for the pooled path; a dedicated pooler role with `pg_ident`/CN mapping or a certificate-per-role pool is the follow-up. |
| RLS bypass | `pgw_app_login` is `BYPASSRLS`; tenant isolation is explicit `merchant_id` filters (GAP-092). | P2 | Open design gap: add a request-scoped `pgw_merchant_rt` context or a dedicated merchant login. The wallet leak was fixed; all merchant `ListSpec`s were audited. |
| Speed | Frontend installs/builds are repeated every run, the release archive is timestamped, and the Rust profile is memory-sensitive. | P2 | Improved: Bun/`node_modules` cache, parallel installs, combined Rust/portal memory budget, `--locked`, deterministic `debug=0`, pinned Bun and a larger-runner input. Backlog: deterministic archive timestamps. |

### 3.7 PKI persistence across ephemeral runners

The PKI is long-lived trust state, not a build artifact. A GitHub-hosted runner is discarded after
every run, so a fresh checkout has no CA and the engine would generate a new one. Uploading that CA
replaces the target's trust root and makes every existing client certificate invalid; the next
deploy with the previous local PKI fails with `invalid peer certificate: BadSignature`.

Fixed fail-closed:

- `pgctl preflight` reads the internal CA installed for a service on each target
  (`/etc/pg/credentials/<service>/internal-ca.crt`) and compares it with the control host's
  `TLS_PKI_DIR/internal-ca.crt`. A missing local CA or a different fingerprint is an error unless
  rotation is explicit.
- `pgctl up --skip-preflight` repeats the same comparison before stage 5; it cannot silently rotate
  the CA by skipping the live checks.
- `--rotate-certs` is the only way to replace the CA; it reports a warning and then rotates every
  leaf.
- The GitHub workflow restores `deploy/pki` from the `DEPLOY_PKI_TAR` repository secret and exposes
  a `rotate_certs` input (default `false`). Without the secret, a target with an existing CA stops
  at preflight with an actionable message instead of rotating.
- `scripts/pki-export-secret.sh deploy/pki --out /tmp/pki.b64` produces the single-line secret and
  writes it mode 0600.


### 3.x Provider redesign deploy batch (2026-12-17)

Implemented: shared policy crate `pg-provider-policy`; deploy policy module/validation (mandatory Fake Rails/Sandbox, production hardening, testing-server production ban); Ed25519 testing-server attestation generation/storage/credential delivery (`pgctl/src/attestation.rs`, state backup bundle inclusion); provider-aware `core_provider_policy` rendering in remote service env and `pgctl local`; Fake Rails planned before core; dedicated Sandbox host (no `core` role) included in core-plane host lists for firewall/Nginx `/control`/PKI/dependencies; Nginx always plans Fake Rails vhost and remote `/control` proxy; firewall scopes Fake Rails tester CIDR and `/control`; storage always plans Sandbox DB/aliases; verify requires mandatory service prefixes and production mTLS fail-closed.

Wired (2026-12-17): `pgctl up` runs `seed sandbox-providers` (20 families) on the Sandbox database, creates/migrates the dedicated Fake Rails PostgreSQL database, and both local launchers do the same. Audit closure adds attestation fingerprint/key-id/rotation-overlap + runtime expiry recheck, strict verify checks, semantic sync excluding immutable `gateways`, D-27 per-plane vault/KEK/backup env wiring, and provider credentials/SSL for the Fake Rails store. Workspace and deploy tests pass on fresh PostgreSQL 18 + Redis; live multi-host deploy and external certification remain `BLOCKED_EXTERNAL`/unrecorded.

## 4. Root-level invariants

1. Every certificate/key path has one shared constant or a single plan field; no module repeats a literal path.
2. Every TLS listener with `tls-auth-clients yes` has a co-located client leaf and every probe uses it.
3. Runtime paths point at `%d/<credential-id>` (systemd credentials), never at the root-only `/etc/pg/credentials/<service>` source directory.
4. A missing required credential is a precondition failure before mutation, not a runtime PING failure.
5. Build settings are derived from the host: jobs, LTO, codegen units, portal concurrency and whether build groups may overlap.
6. The `.env` document is the source of truth; the engine must validate and render it, not assume a fixed topology, OS, TLS mode or node count.
7. Every supported topology has a test matrix cell; a feature is not "implemented" until its topology is exercised.
8. Secrets never enter argv, config files, logs or generated artifacts.
9. A deploy must not replace a target CA or trust root unless `--rotate-certs` is explicit; the control-host and target CA must match before mutation.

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

Implemented (2026-12-10, `pgctl up --fast`):

- Content-addressed changed-target scope: `git diff <last-fast-sha>..HEAD` plus `git status --porcelain -uall`, mapped through `cargo metadata` reverse dependencies; unreadable/unknown changes fall back to every release binary.
- Isolated `[profile.fast-deploy]` (`target/fast-deploy/`, opt-level 0, no LTO, incremental) with ~1 GiB/job adaptive sizing; release/dev caches stay warm.
- Parallel mode-keyed portal builds (`build:fast`, no `vue-tsc`, unminified) and optional Rust+portal overlap when memory permits.
- Pooled SSH sessions per host, cached 24 h telemetry, one batched preflight probe, hard-linked release trees, chunked `zstd -1` delta uploads, hash-skipped service installs, migration-hash stage skipping, direct parallel restarts, filtered 10 s smoke verification and a skipped watch window.
- `deploy/deploy.sh` skips a needless `pgctl` rebuild; `scripts/deploy-localhost.sh --fast` runs the local stack on fast binaries.

Remaining:

- Add per-stage timing budgets and fail/warn when a stage regresses beyond its budget.
- Preflight the target's OS/package manager and resource plan before uploading a release (the fast path reuses telemetry; the regular path already probes).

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

### Phase 6 — mandatory control-host state backup & pre-deploy restore drills (`D-22`)

Implemented on 2026-12-14 per `design/03-deployment/deployment_env_backup_and_restore_drill_plan.md`:

- Default-on `[state_backup]` (`DEPLOY_STATE_BACKUP_ENABLED=true`) across development, test, staging, and production, with non-bypassable enforcement and a multi-layer hard ban on `AUTO_GENERATE_MISSING_SECRETS=true` (and `.pgctl-state/<name>/generated-secrets.env`) in production.
- Identical `age::scrypt` passphrase-encrypted `.tar.zst.age` bundle written locally (`0600`) and mirrored to Google Drive API v3 (supporting both Service Account JSON and OAuth 2.0 refresh tokens via `pgctl state gdrive-auth`).
- Mandatory Stage 6b Google Drive round-trip download + 8-point scratch restore drill (verifying manifest hashes, `AgeStore`, critical data keys, and `pgctl pki verify`) and Stage 6c pre-deploy `backup-daemon-rs` full backup + scratch restore drill before remote host mutations, plus `pgctl state` disaster-recovery CLI and 24 h receipt reuse for `pgctl up --fast`.
- Dual-layer anti-bypass missing-input contract ("Ask, Never Over-Pass"): `pgctl` emits `[INPUT_REQUIRED]` + `ACTION_FOR_AGENT: STOP IMMEDIATELY` on missing sudo passwords, Google Drive credentials, passphrases, SSH keys, or PKI CAs and refuses `--skip-*` / `--rotate-certs` / `--allow-migration-without-backup` inside AI agent sessions (`AGENT_BYPASS_FORBIDDEN`), paired with strict `AGENTS.md` and `.opencode/**` rules.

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
- `preflight` tests cover matching, missing, mismatched and rotation-requested CAs.
- The GitHub workflow test asserts the parallel build, adaptive script, `--skip-build`, `PGCTL_SKIP_BOOTSTRAP`, PKI restore/rotation input, per-role key rewrite and allowlist validation.
- Live verification: `pgctl preflight` passes with the matching `deploy/pg-dev/pki` and returns `PKI_TARGET_MISMATCH` with a deliberately different CA; `pgctl up --skip-preflight` returns exit 3 before mutation.
- The topology matrix is the release gate; a live action run is the integration check, not the primary test.
- Integrated audit-closure verification (2026-12-17): `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; fresh PostgreSQL 18 + Redis `cargo test --workspace --no-fail-fast -- --test-threads=1` exit 0 (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored, including `fake-rails-rs` PostgreSQL 12 tests and provider conformance 11); `core-rs migrate lint` 82/0 failing; `routes check` 672; schema snapshot/codegen/check-sql-objects 544/0/0; golden manifest OK; `pg-deploy-config` 121, `pg-deploy-plan` 289 + 3, `pg-provider-policy` 7, `pgctl` 546 + 4; provider docs `build --check`; UI audit 0 (467/302), `ui:test` 459; mocked Playwright admin+merchant+checkout 176 passed / 11 live skips and fake-rails exhaustive 28 pass; project-design gates. No live multi-host/fresh deploy, live attested testing-server or real official-provider sandbox certification was run (`BLOCKED_EXTERNAL`).
