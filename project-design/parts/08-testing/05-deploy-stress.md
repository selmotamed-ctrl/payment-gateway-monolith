---
id: testing.deploy-stress
title: Deploy Stress Harness
status: partial
confidence: high
last_verified: 2026-12-17
verified_against: fake-rails-sandbox-audit-closure-2026-12-17
code:
  - backend-rs/bins/pgctl/src/stress
  - backend-rs/bins/pgctl/src/stress.rs
  - backend-rs/bins/pgctl/src/commands_stress.rs
  - backend-rs/bins/pgctl/src/ssh
  - backend-rs/bins/pgctl/src/lab
design_sources:
  - design/14-rust-port/07_deploy_engine_v2.md
  - design/14-rust-port/08_verification_benchmarks_and_cutover.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - backend-rs/bins/pgctl/src
  - backend-rs/bins/pgctl/tests
  - backend-rs/crates/pg-deploy-plan/tests
gaps:
  - No live run of the Rust stress harness is recorded in this tree; it is exercised against scripted transports.
  - The destructive `fresh-database-stress-seed` has never completed end to end; it needs `--destructive`, `PGCTL_STRESS_CONFIRM=<scenario>` and `PGCTL_STRESS_ALLOW_DB=<PG_DB_NAME>` plus a disposable host.
  - It exercises one machine over SSH; separate-machine firewalls, latency and independent failures are the job of `pgctl lab` (`testing.multi-machine-matrix`).
  - Single-node service restarts are not zero-downtime; the harness measures and bounds the outage, it does not remove it. Only multi-node tiers are zero-downtime.
  - The historical TypeScript measurements in §4 are reference only; no equivalent Rust numbers are recorded.
  - The 2026-12-17 audit-closure deploy/provider-policy workspace and deploy-crate tests pass on fresh PG18 + Redis (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored; `pg-deploy-config` 121, `pg-deploy-plan` 289 + 3, `pg-provider-policy` 7, `pgctl` 546 + 4), but no live stress-harness run with the Fake Rails PostgreSQL store and 20-family Sandbox seed is recorded.
---

# Deploy Stress Harness

## 1. Purpose

`pgctl stress` drives the **real** Rust deploy engine (`pgctl`) against the **real services** of one machine (PostgreSQL, PgBouncer, Redis/Valkey, MinIO, the backup daemon, systemd units, Nginx, Fake Rails) under database load, portal traffic, injected faults and config tampering, and asserts on what the services actually did. Nothing is mocked in a real run: process identity, `pg_settings.pending_restart`, journal lines and measured outage windows are the evidence.

It exists because unit tests mock the runner and therefore cannot see convergence defects such as an unconditional pooler restart or a flip-flopping `archive_command`.

## 2. How it works

- `pgctl stress run --scenario <id>` reads a `deploy.env`-style document (`--env`, default `<repo>/stress.env`), never modifies it, and deploys a throw-away copy with scenario overrides. It always restores the base configuration.
- Deploys run as child processes so in-process load generators keep running. The transport holds long-lived pooled connections through PgBouncer and probes the four portal vhosts.
- A snapshot captures each service's identity (postmaster start time, `pending_restart` count, archive-command hash, `MainPID` + start timestamp, Redis `run_id`) plus the systemd units. Two snapshots differing on a bounce key prove a restart.
- Reports are written under `backend-rs/tools/lab/stress-reports/<run-id>/` (`report.md`, `report.json`): commit, host, seed, per-scenario checks and measurements.
- `--intensity`, `--budget-factor`, `--seed`, `--json`, `--out`, `--known-hosts` and `--sudo-password-env` control the run. Secrets are redacted from every report and log; derived env files are uploaded 0600 and removed.

### Safety contract

Stricter than the retired TypeScript harness:

1. A document whose `DEPLOY_ENV` is absent or `production` is refused (production is the fail-safe default).
2. A destructive scenario needs `--destructive`, `PGCTL_STRESS_CONFIRM=<scenario>` and `PGCTL_STRESS_ALLOW_DB=<PG_DB_NAME>` so the operator names the exact database.
3. Non-loopback hosts must be pinned with `pgctl hosts enrol`; an unpinned host is refused.
4. The sudo password is read from an environment variable (`PGCTL_SUDO_PASSWORD` by default), never argv.

## 3. Scenarios

The registry has 15 scenarios: 11 ported from the TypeScript harness and 4 Rust-only.

| Id | Asserts |
| :--- | :--- |
| `noop-redeploy` | Repeated no-op deploys start/restart nothing, change no service identity, flag no slow command, keep a Redis sentinel key, raise zero DB-client errors and stay within budget. |
| `pgbouncer-reload` | A pool-size change reloads PgBouncer (same process, SIGHUP, new value on disk, zero client errors); restoring it is also a reload. |
| `pgbouncer-restart-under-load` | `systemctl restart pgbouncer` with 30 live clients is fast and the unit stops on SIGINT; a forced PostgreSQL + PgBouncer restart completes in seconds and every client recovers. |
| `postgres-pending-restart` | `PG_RAM_GB=16` restarts PostgreSQL exactly once, PgBouncer follows, nothing stays `pending_restart`; repeating it bounces nothing; the original value is restored. |
| `redis-config-change` | An unchanged redeploy keeps the Redis process and a cache key; a `maxmemory` change restarts it and is applied. |
| `chaos-recovery` | Nine faults, each repaired by one deploy: kill PgBouncer, stop PostgreSQL/Redis/MinIO/the daemon, corrupt `pgbouncer.ini`, delete a drop-in and signature, hand-edit `postgresql.conf`/`pg_hba.conf`; then a final no-op bounces nothing. |
| `deploy-under-traffic` | DB clients see zero errors and each portal outage window is bounded while a full deploy runs. |
| `ssh-transport` | The whole deploy over real SSH + sudo-over-SSH + rsync; a no-op over SSH bounces nothing; multiplexing is not slower; no control master is left behind. |
| `multi-node-rolling` | Two nodes per tier with one-at-a-time rollout: portals stay up; scaling back retires orphaned apps. |
| `soak` | Seeded random fault + deploy cycles under DB load, then a closing no-op that must bounce nothing. |
| `fresh-database-stress-seed` (destructive) | Drops the application, audit and log databases, flushes Redis, deploys from empty with Fake Rails and the `STRESS` synthetic seed, takes a full backup, then a no-op deploy must bounce nothing. |
| `object-storage-restart` (Rust-only) | Restarts the object-storage daemon and proves the vault is unchanged, readable and `fsck`-clean. |
| `backup-restore-under-load` (Rust-only) | Triggers a full backup and restore drill while load runs; backup/drill must pass within budget. |
| `deploy-under-payments` (Rust-only) | Runs a real payment load through Fake Rails during a deploy and checks successes, idempotency and ledger invariants. |
| `resource-pressure` (Rust-only) | Applies disk/memory pressure and checks the deploy fails loudly or converges without corrupting state. |

## 4. Historical measured results

These were measured with the retired TypeScript harness on the 8-core/31 GiB reference box on 2026-11-05. They are reference values for the convergence work, not Rust measurements:

| Measurement | Before | After |
| :--- | ---: | ---: |
| Storage-tier no-op deploy | 4m53s | 5.1 s |
| Full no-op `--update` (build cache warm) | 5m14s | 21-23 s |
| `systemctl restart pgbouncer`, 30 live clients | 90 s (SIGKILL after timeout) | 0.19 s |
| Forced restart of PostgreSQL + PgBouncer | n/a | 4.8 s, longest client outage 2.0 s |
| Longest client outage across two PostgreSQL restarts | n/a | 2.6 s |
| Single-node portal outage during a full deploy | not measured | 0.41 s (`:8080/:8081/:8082`), 0.31 s (Fake Rails) |
| Rolling deploy, two nodes per tier | not measured | 0 s outage, 0 DB errors, 36 s |
| No-op deploy over SSH | not measured | 31 s multiplexed vs 80 s per-command |
| Soak (6 random faults) | n/a | 15,664 queries, longest single-client outage 3.1 s |

The Rust harness keeps the same assertions and safety rules. No Rust run has been recorded yet, so these values must not be presented as current Rust performance.

## 5. Defects the harness found (historical)

- **Redis alias unit:** on Arch `redis.service` is a symlink to `valkey.service`; the unit detector picked `redis` and `systemctl enable` refused a linked unit, so a stopped Redis could not be brought back. Detection now ignores symlinks and the start path does `enable || true` then `start`.
- It also confirmed the pooler SIGTERM hang, unconditional restarts and the flip-flopping `archive_command` that the convergence work fixed.

The Rust deploy planner encodes those fixes (`pg-deploy-plan`); the stress harness is the regression guard.

## 6. Running it

```bash
cd backend-rs
cargo run -p pgctl -- stress list
cargo run -p pgctl -- stress run --scenario noop-redeploy --env ../stress.env
cargo run -p pgctl -- stress run --scenario fresh-database-stress-seed \
  --destructive --env ../stress.env
# with confirmation
PGCTL_STRESS_CONFIRM=fresh-database-stress-seed \
PGCTL_STRESS_ALLOW_DB=payment_gateway_monolith_stress \
cargo run -p pgctl -- stress run --scenario fresh-database-stress-seed --destructive
```

A real run needs a disposable host prepared by `pgctl` storage/provisioner commands, with the audit/log databases and Fake Rails reachable. It is manual and credential-gated; CI does not run it.

## 7. Status and gaps

### Implemented

- 15 scenarios, safety guards, redaction, reports and restoration of the base configuration.
- Scripted-transport tests for the assertion engine, guards, snapshots and report rendering.
- Rust-only object-storage, backup-under-load, deploy-under-payments and resource-pressure scenarios.

### Missing / deferred

- A recorded live Rust run.
- The destructive fresh-database scenario end to end.
- Separate-machine topology (use `pgctl lab`).
- Zero-downtime single-node restarts.

### Known bugs / risks

- **False confidence:** a scenario that skips because the host is missing is not a pass.
- **Destructive risk:** the guard requires the exact database name, but an operator can still name the wrong disposable database.
- **Reference-data risk:** the harness uses the real `deploy.env`; a production document is refused, but a staging document that points at shared services would still exercise them.

## 8. Verification

The harness is verified by `pgctl` unit tests with a scripted transport. These cover: guard decisions (production refusal, missing confirmation, wrong database), bounce-key snapshot diffs, check/measure rendering, report redaction and restoration. A live run must be reported with the host, seed, scenario and report path.

## 9. Source references

### Design sections

- `design/14-rust-port/07_deploy_engine_v2.md` (deploy engine v2 and stress requirements).
- `design/14-rust-port/08_verification_benchmarks_and_cutover.md` (BL-9 deploy outage).
- `design/15-system-finalization/00_full_system_finalization_plan.md`.

### Code paths

- `backend-rs/bins/pgctl/src/stress.rs`
- `backend-rs/bins/pgctl/src/stress/**`
- `backend-rs/bins/pgctl/src/commands_stress.rs`
- `backend-rs/bins/pgctl/src/ssh/**`
- `backend-rs/tools/lab/stress-reports/**` (generated)

## 10. Change history

- 2026-11-05: initial TypeScript harness and measured results.
- 2026-12-02: rewritten for the Rust `pgctl stress` port; 15 scenarios, stricter guards, no live run recorded.
