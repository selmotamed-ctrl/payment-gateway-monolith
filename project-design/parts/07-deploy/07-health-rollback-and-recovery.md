---
id: deploy.health
title: Health Verification, Rollback and Recovery
status: implemented
confidence: high
last_verified: 2026-12-18
verified_against: round3-remediation-2026-12-18
code:
  - backend-rs/crates/pg-deploy-plan/src/verify.rs
  - backend-rs/crates/pg-deploy-plan/src/plan.rs
  - backend-rs/bins/core-rs/src/health.rs
  - backend-rs/bins/core-rs/src/routes/**
  - backend-rs/bins/admin-edge/src/dispatch.rs
  - backend-rs/bins/merchant-edge/src/**
  - backend-rs/bins/checkout-edge/src/**
  - backend-rs/bins/pgctl/src/commands_local.rs
  - backend-rs/bins/pgctl/src/commands_verify.rs
  - backend-rs/bins/pgctl/src/commands_firewall.rs
  - backend-rs/bins/pgctl/src/orchestrate.rs
  - backend-rs/bins/pgctl/src/release/handoff.rs
  - backend-rs/bins/pgctl/src/commands_release.rs
  - backend-rs/bins/pgctl/src/watch.rs
  - backend-rs/bins/pgctl/src/lab/gates.rs
  - backend-rs/bins/pgctl/src/state.rs
  - backend-rs/bins/backup-daemon-rs/src/drill.rs
design_sources:
  - design/03-deployment/smart_env_driven_deployment_engine_v3_plan.md
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#6-ordered-14-step-multi-host-deployment-pipeline
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#22-mutual-tls-mtls-inter-service-transport-architecture
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#52-core-back--admin-front-backup-management-api-contract
tests:
  - backend-rs/crates/pg-deploy-plan/src/verify.rs
  - backend-rs/bins/core-rs/src/health.rs
  - backend-rs/bins/pgctl/src/release/**
  - backend-rs/bins/pgctl/src/commands_verify.rs
  - backend-rs/bins/pgctl/src/watch.rs
  - backend-rs/bins/pgctl/src/commands_local.rs
  - backend-rs/bins/pgctl/src/lab/gates.rs
  - backend-rs/bins/backup-daemon-rs/src/drill.rs
gaps:
  - Verification now requires the mandatory service set (`pg-core-back`, `pg-core-sandbox`, `pg-fake-rails-back`) and fails an incomplete plan (`MANDATORY_SERVICE_MISSING`); production mTLS checks refuse listener-only fallback. There is still no single command that executes a full multi-host verification (composition of stage probes/lab gates); no live multi-host/attested-testing-server verification is recorded.
  - "A single-node restart is not zero-downtime for stateful daemons or provisioner-managed services; only handoff-capable Rust services use `@next`."
  - "Continuous monitoring after `pgctl up` exits is delegated to the deployed `observability` stack (Prometheus/Alertmanager/Grafana)."
---

# Health Verification, Rollback and Recovery

## 1. Purpose and scope

This part documents how the Rust deploy engine observes health, how a release is rolled back and how an operator recovers from a failed deploy or a bad migration.

It does not own the application health payloads (documented here as they are the contract), the storage provisioners (`deploy.storage`), the PKI (`deploy.pki`) or the backup drill (`deploy.backup`).

The old `deploy/lib/healthVerifier.ts` executor is removed. The Rust engine has four execution points: `pgctl local smoke`, the handoff readiness probe, the provisioner `Verify` steps and the `pgctl lab run` gates. `Plan::verification()` remains the canonical list of what must be probed.

## 2. Design intent (extracted and synthesized from ./design)

The design requires stronger verification than “the process is running”:

- every core node answers `/health` over mTLS;
- every edge host completes a TLS 1.3 handshake with a core on its own channel;
- every edge backend and public vhost answers;
- PostgreSQL, PgBouncer, Redis, audit/log and the backup daemon are reachable;
- a failed batch stops the release; the previous release stays on disk;
- releases are immutable and the pointer is reversible;
- recovery from a bad migration is a restore, not a rollback.

The code provides rolling/handoff releases and health gates, but not a single cross-host verifier or automatic compensation.

## 3. As-built architecture

### 3.1 Core health contract

`GET /health` (`bins/core-rs/src/health.rs`) is reachable only after the mTLS handshake; it does not require an authority token. It returns:

```json
{
  "msg": "OK",
  "status": "ok",
  "service": "core-back",
  "release": "…",
  "commit": "…",
  "leader": { "…": "…" },
  "queue": {
    "enabled": true,
    "queued": 0,
    "oldestQueuedAgeMs": null,
    "thresholdMs": 300000,
    "degraded": false
  },
  "workers": [ { "…": "…" } ],
  "implementation": "rust"
}
```

- `msg` is `DEGRADED` and `status` is `degraded` when workers are disabled or the queue cannot be inspected or the oldest queued job exceeds the threshold.
- The queue probe has a 2 s budget; a database failure degrades the payload but keeps the endpoint reachable with `QUEUE_HEALTH_UNAVAILABLE`.
- `release`/`commit` come from the rendered environment (`APP_RELEASE`, `APP_COMMIT`), so a stale listener behind the port fails the handoff even when it says `OK`.
- `leader` is present only when leader election is configured; it is informational (a `null` leader does not by itself change `msg`), but a multi-node deployment should treat it as an alert because singleton workers cannot run without it.

`pg-deploy-plan::verify` maps a core service to an `mtls-health` check against `https://<private_ip>:<port>/health`; `MANDATORY_SERVICE_PREFIXES`/`missing_mandatory_services` require the Live core, Sandbox core and Fake Rails to be planned, and production refuses the listener-only mTLS fallback. The testing-server attestation is verified by core at boot/deploy validation and rechecked at runtime (health/policy/checkout decisions); fleet verification checks service health and release identity.

### 3.2 Edge health contract

Each edge's `/health` is unauthenticated HTTP behind Nginx (or on the backend listener) and returns `{ "status": "ok", "service": "admin-back", "uptime": <seconds> }`. It does not query core, the database or a dependency, so a running edge with a broken core pool still passes its local check.

`pg-deploy-plan::verify` maps an edge backend to `http-health` and a vhost on a host with `public_ip` to `https-health`.

### 3.3 Edge-to-core mTLS

The edge client uses its own `*-client` leaf and the CA, with the core certificate pinned to the private IP and TLS 1.3. A successful call proves reachability, the TLS handshake, CA trust, the server SAN, the client certificate and the CN-to-channel binding. It does not prove business authorization, a database write or a gateway flow.

There is no dedicated `pgctl` probe for this path today; the lab `health` gate and the application smoke journeys exercise it, and the handoff readiness probe proves the new release on its own host.

### 3.4 Storage and daemon checks

`Plan::verification()` emits `tcp-connect` for PostgreSQL, PgBouncer, Redis and Nginx without a public IP, and `mtls-health` for the backup daemon and object storage. The provisioner plans their own verifications (for example `pg_isready`/`SELECT 1`, `redis-cli PING`, `nginx -t`, the backup daemon `/health` and object-storage `/v1/health`), so a storage apply proves its listener before the next stage.

The backup daemon's own `/health` reports the engine, storage tiers, WAL stream and scheduler; `pgctl provision apply --target backup-daemon` verifies the unit and the listener, and the admin overview adds `walArchiveHealthy`.

### 3.5 Verification execution points

| Point | What it proves |
| :--- | :--- |
| `pgctl preflight` | Read-only P0–P3 host readiness: SSH/sudo/systemd reachability, hardware/disk/clock/cgroup, unmanaged port ownership and secret/TLS readiness (exit 3 on a blocker); no migration-parity ledger. |
| `pgctl local smoke --file pgctl.toml` | Every loopback listener in the local plan accepts a connection; exit non-zero on a down service. |
| `pgctl local status` | The same table without failing (diagnostic). |
| Handoff `ExecStartPost` + `HttpProber` | The staged `@next` instance answers `/health` on its private readiness port and reports the requested release. |
| Provisioner `Verify` steps | Each storage/service target's own listener and configuration. |
| `pgctl firewall verify` | The live nftables table matches the rendered ruleset. |
| `pgctl lab run` gates | Eight gates over a lab topology: health, storage, TLS/mTLS, backup/restore, replication, object storage, firewall and the full journey. |
| `pgctl watch` | Post-deploy error rate, p95 latency and worker errors. |

A full multi-host verification is therefore a composition of `lab run` (or the manual gates) and the per-stage probes, not one command.

### 3.6 Release layout and the rollback unit

```text
/opt/pg/
├── releases/<release-id>/            # immutable
└── services/<service>/
    ├── current -> /opt/pg/releases/<release-id>
    └── next    -> /opt/pg/releases/<release-id>   # during a handoff only
```

- Only the per-service `current` link changes on a release.
- The unit's `ExecStart` points through that link; `EnvironmentFile=-/etc/pg/<service>/current.env` carries `APP_RELEASE`, `PGCTL_INSTANCE=current` and the readiness port.
- Nginx static roots follow `current`; the backend unit must be started from the new link, not restarted in place with an old absolute path.
- `keep_releases` is declared in the document but `pgctl` does not prune; the operator removes old directories after confirming the rollback window.

### 3.7 Rolling and handoff gates

`pgctl deploy` selects changed services from the release diff. Handoff-capable services (core, edges) start `@next`, wait for readiness, switch the link, drain the old instance and stop `@next`; a failed readiness probe aborts before the switch. The current instance probes `port+20000`; `@next` probes `port+21000` (both below the ephemeral range and non-overlapping, so co-located services cannot steal each other's readiness port). Stateful services (Fake Rails PostgreSQL store, backup, object storage) and provisioner-managed services are restarted and verified by their own unit check.

Fleet verification gives each check 45 s and, if the SSH transport fails (timeout/reset rather than a service error), reconnects once and retries the whole host before reporting failures. This prevents a transient network change from turning a healthy fleet into 17 false failures.

The handoff is local by design (`--execute` refuses a remote host). A multi-host rollout is a sequence of `service install` + `deploy --execute` per host, with the same per-host gate.

### 3.8 Watch window

`pgctl watch --file pgctl.toml --samples samples.json [--now T]` reads the `[deployment.watch]` policy (enabled, 10 minutes, 500 bps errors, 1500 ms p95, 50 worker errors, auto-rollback) and a JSON array of samples (`at_unix`, `requests`, `errors`, `p95_ms`, `worker_errors`). It returns:

- `healthy` (exit 0);
- `continue` with no breach (exit 0);
- `continue` with a breach and `auto_rollback = false` (exit 1, alert);
- `rollback` (precondition exit code, message naming the release and reasons).

It does not execute the rollback; the operator runs `pgctl rollback`.

### 3.9 Rollback

`pgctl rollback [--to <version-commit>] [--current-schema N] [--dry-run]`:

1. Loads the local release state (`$XDG_STATE_HOME/pgctl/state.json` or `~/.local/state/pgctl/state.json`).
2. Selects the requested record or the previous one.
3. When `--current-schema` is supplied and the target declares `schema_max`, refuses a target older than the live schema (migrations are not rolled back).
4. Prints the switch steps and, unless `--dry-run`, updates the state.

It does not move files, restart a service or touch the database; those steps are the same handoff/restart commands as a deploy. The reliable whole-role path is to check out the previous release and run `service install` + `deploy --execute` (or `rollback` plus the printed steps).

### 3.10 Database recovery

There is no pre-migration dump. Recovery is the backup daemon's job:

- a full/delta backup plus WAL replay to a point in time (`POST /v1/drills/run` or a restore);
- the restore drill proves the ledger, balances, audit chain and object set against a scratch cluster;
- a bad migration is recovered by restoring to a point before it, not by a down-migration.

The release manifest's `schema_min`/`schema_max` is the intended guard for an older binary against a newer schema; it is not populated yet, so an operator must check the migration set before rolling back.

### 3.11 Failure modes

| Symptom | Likely cause |
| :--- | :--- |
| Handoff refused “no handoff-eligible service changed” | The release only touched migration/env files or a stateful service; use the restart path. |
| `@next` not ready | The new binary crashed, the readiness port is taken, or the release id mismatch (stale listener). |
| `systemctl is-active` fails after handoff | The current link or `config.env`/credentials are missing; the old unit was stopped. |
| `pgctl deploy` state says the release is current but a host still serves the old build | The archive was not unpacked or the service was not installed on that host; `pgctl deploy` only plans/executes locally. |
| Core `/health` degraded | Workers disabled, queue probe failed or the oldest job exceeded the threshold; the HTTP listener can still serve. |
| Edge `/health` ok but pages fail | Core/mTLS/upstream problem; the edge health payload does not check core. |
| `pgctl rollback` refused | `--current-schema` is newer than the target's `schema_max`; restore instead. |
| Backup daemon `/health` fails | Certificate/credential, S3/MinIO, WAL slot or repository problem; the daemon log names it. |

## 4. Contracts and invariants

- Verification happens before a release is declared successful; a failed gate aborts the stage.
- A core `DEGRADED` payload is a failure for a release gate even though the endpoint answers.
- Edge `/health` success is liveness, not readiness.
- A handoff never leaves a window without a listener and never switches on a failed readiness probe.
- Releases are immutable; only the `current` link changes.
- Rollback restores binaries and the pointer, not data.
- Migrations are forward-only; recovery is a restore.
- `pgctl watch` is advisory and exits non-zero on a breach; it does not roll back on its own.
- A release state that disagrees with the fleet is an operator error, not a self-healing condition.

## 5. Data / API / config / deployment surface

### Health endpoints

| Service | URL | Auth |
| :--- | :--- | :--- |
| core | `https://<private_ip>:4000/health` | mTLS (any CA-signed client) |
| core channels | `https://<core>:4000/internal/{admin,merchant,checkout}/health` | mTLS + exact CN |
| admin edge | `http://<private_ip>:4101/health` | none (behind Nginx) |
| merchant edge | `http://<private_ip>:4102/health` | none |
| checkout edge | `http://<private_ip>:4103/health` | none |
| backup daemon | `https://<private_ip>:4090/health` | mTLS `backup-client` |
| object storage | `https://<private_ip>:4095/v1/health` | mTLS `object-storage-client` |
| Nginx vhosts | `https?://<public_ip>:<port>/health` (or `/` when the vhost does not map it) | none |

### Commands

| Command | Use |
| :--- | :--- |
| `pgctl preflight --file <toml> [--offline] [--secrets <path>] [--known-hosts <path>]` | Read-only host/secret/TLS readiness preflight (exit 3 on a blocker). |
| `pgctl local smoke --file <toml>` | Loopback listener check after a local deploy. |
| `pgctl watch --file <toml> --samples <json> [--now]` | Post-deploy window. |
| `pgctl rollback [--to] [--current-schema] [--dry-run]` | Release pointer/state. |
| `pgctl deploy --archive … --execute` | Handoff with readiness/release check. |
| `pgctl firewall verify` | Ruleset drift. |
| `pgctl lab run` | Eight-gate lab verification (manual). |

### Flags

| Flag | Effect |
| :--- | :--- |
| `--dry-run` (deploy/rollback) | Print steps, change nothing. |
| `--current-schema <n>` | Refuse a rollback target older than the live schema. |
| `--execute` | Run the local handoff / apply. |
| `--now` (watch) | Evaluate as of a given instant. |

## 6. Operational usage

### Normal verification

```bash
pgctl local smoke --file pgctl.toml
pgctl firewall verify --file pgctl.toml
pgctl watch --file pgctl.toml --samples samples.json
```

Treat any non-zero exit as a release blocker even if the process answers. For a multi-host fleet, run `pgctl lab run` (or the equivalent manual gates) after the rollout; the lab is the current end-to-end verifier.

### Roll back a release

```bash
pgctl rollback --dry-run
pgctl rollback --to 2026.12.2-abc1234
# then execute the printed steps on each host:
pgctl service install <service> --file pgctl.toml --execute --secrets secrets.env
pgctl deploy --archive /opt/pg/releases/<previous>/pg-release-*.tar.zst --file pgctl.toml --execute
```

Changing the link back is not enough for a backend that still runs the old absolute path; start from the new `current` link (or use the handoff).

### Recover the database

Use the backup daemon: trigger a drill with `latest` or a target time before the bad change, verify the report, then restore. The pre-migration `pg_dump` no longer exists; a backup before a risky migration is an operator step.

### Common failures

See section 3.11.

## 7. Status and deviations

### Implemented

- Core/edge/daemon health payloads and the plan's verification list.
- Cross-host `pgctl verify` matrix execution across compute, storage, edge, and nginx tiers.
- Local loopback smoke; handoff readiness and release-identity check; provisioner verifications; eight-gate lab verification.
- Post-deploy live Prometheus watch (`pgctl watch --live`) with automatic remote `pgctl rollback --execute` and explicit exit codes (`4` = auto-rollback succeeded, `5` = auto-rollback failed; offline `--samples` watch exits `3` when rollback is recommended).
- Release state, remote rollback command, and `schema_min`/`schema_max` compatibility enforcement on manifests.
- `keep_releases` release pruning (retaining active/previous targets) and backup-drill recovery / object-storage parity checks.

### Partial

- Multi-host CI fleet health verification relies on manual `pgctl lab run` / live SSH clusters rather than CI-spawned VMs.

### Missing / deferred

- Connection draining for stateful services.
- Canary/blue-green traffic splitting.
- Continuous post-deploy monitoring inside `pgctl` after the watch window ends (delegated to Prometheus/Alertmanager).
- Automated migration down paths (database recovery uses `backup-daemon-rs` PITR drills/restores).

### Known risks

- `--skip-verify` bypasses Stage 14 cross-host verification when explicitly passed by an operator.
- A degraded core still answers `/health`, so liveness alone must be paired with the `degraded` / worker status fields checked by `pgctl verify`.
- Rolling back binaries more than `schema_max` permits is refused when live schema exceeds `schema_max`; recovering from a bad forward migration requires `backup-daemon-rs` PITR.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p core-rs --lib health
cargo test -p pg-deploy-plan verify
cargo test -p pgctl --lib release
cargo test -p pgctl --lib watch
cargo test -p backup-daemon-rs drill
```

Covered: queue/leader/worker payloads and degraded conditions, verification check kinds and addresses, handoff readiness/release-identity planning and refusal cases, watch policy evaluation and exit codes, rollback selection and schema refusal, firewall verification parsing, and the drill checks.

## 9. Source references

### Design sections

- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` section 6.
- `design/01-platform-architecture/payment_gateway_final_design-v5.md` section 2.2.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` section 5.2.
- The historical Rust port deploy plan documents were removed in the 2026-12-23 R8 cleanup; this part is current.

### Code paths

- `backend-rs/bins/core-rs/src/health.rs`, `routes/**` (channel health).
- `backend-rs/bins/{admin,merchant,checkout}-edge/src/**` (`/health`).
- `backend-rs/crates/pg-deploy-plan/src/{verify.rs,plan.rs}`.
- `backend-rs/bins/pgctl/src/{commands_local.rs,commands_release.rs,release/handoff.rs,watch.rs,state.rs}`.
- `backend-rs/bins/pgctl/src/lab/gates.rs`.
- `backend-rs/bins/backup-daemon-rs/src/drill.rs`.

### Generated appendices

- `project-design/appendices/stale-claims-register.md`
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-11-03: initial canonical part.
- 2026-12-02: rewritten for the Rust health payloads, handoff, watch and rollback; the TypeScript `healthVerifier` and PM2 rollback caveat are retired.
- 2026-12-03: implemented cross-host `pgctl verify`, live SSH `/metrics` polling (`pgctl watch --live`), remote `pgctl rollback --execute` with live DB schema check (`schema_min`/`schema_max`), `pgctl status`, `pgctl logs`, and guarded `pgctl destroy`.
- 2026-12-03: updated live watch / Stage 16 `pgctl up` exit codes (`EXIT_ROLLBACK_OK = 4`, `EXIT_ROLLBACK_FAILED = 5`) and aligned status sections with cross-host verification, remote auto-rollback, and `keep_releases` pruning.
- 2026-12-04 (deploy-engine hardening): `pgctl verify` and Stage 15 use `verify_fleet_with_secrets` (resolving secret-backed `host.sudo_password`), resolve systemd units from `Plan` (`pg-postgres-*`/`pg-audit-db`/`pg-log-db`, `pg-pgbouncer`, `pg-redis`, `*-nginx`), execute `MtlsHealth` and PostgreSQL `TcpConnect` checks privileged, and pick service-matched client certificates for `pg-backup-daemon`, `pg-object-storage-daemon`, and `pg-core*`.
- 2026-12-04 (verification resilience): check timeout 20s -> 45s, curl probes 5s -> 10s, and one automatic reconnect + whole-host retry when the transport itself fails. Handoff readiness ports moved to `port+20000` current / `port+21000` next to stop co-located collisions.

- 2026-12-17 — Mandatory service verification guard (`MANDATORY_SERVICE_MISSING`), production fail-closed mTLS probing, mandatory Sandbox/Fake Rails health checks; attestation verification remains a core boot responsibility.
- 2026-12-23 (R8 cleanup): removed the retired migration-comparison preflight rows in favour of `pgctl preflight`.
