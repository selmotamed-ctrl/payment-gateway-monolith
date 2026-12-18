---
id: platform.observability
title: Observability
status: implemented
confidence: high
last_verified: 2026-12-18
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - backend-rs/bins/core-rs/src/health.rs
  - backend-rs/bins/core-rs/src/logging.rs
  - backend-rs/bins/core-rs/src/http.rs
  - backend-rs/bins/core-rs/src/main.rs
  - backend-rs/bins/core-rs/src/routes/health.rs
  - backend-rs/bins/core-rs/src/routes/admin_system/system.rs
  - backend-rs/bins/core-rs/src/routes/admin_extras/backups.rs
  - backend-rs/bins/core-rs/src/routes/admin_system/storage.rs
  - backend-rs/bins/core-rs/src/routes/admin_ledger/audit.rs
  - backend-rs/bins/core-rs/src/routes/admin_evolution.rs
  - backend-rs/bins/core-rs/src/routes/admin_gateways/gateways.rs
  - backend-rs/crates/pg-http/src/metrics.rs
  - backend-rs/crates/pg-http/src/trace.rs
  - backend-rs/crates/pg-workers/src/health.rs
  - backend-rs/crates/pg-workers/src/monitor_checks.rs
  - backend-rs/crates/pg-workers/src/compliance_workers/audit_chain_anchor.rs
  - backend-rs/crates/pg-workers/src/remaining_workers/retention.rs
  - backend-rs/crates/pg-flow-engine/src/adapters/store.rs
  - backend-rs/crates/pg-crypto/src/audit_anchor.rs
  - backend-rs/bins/backup-daemon-rs/src/**
  - backend-rs/bins/object-storage-daemon-rs/src/**
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#11-service-level-objectives-slos-incident-runbooks--dr-replay
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#11-service-level-objectives-slos-incident-runbooks--dr-replay
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#24-non-blocking-buffered-log-sink--dedicated-audit-shipper
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#5-segment-4--backup-management-orchestrator--admin-control-plane-pg-backup-daemon--core-back--admin-front
  - design/90-archive/superseded-architecture/Dynamic-Payment-Gateway-Management-Design-v2.md#15-api-surface-and-observability
  - design/14-rust-port/03_target_architecture.md
tests:
  - backend-rs/bins/core-rs/tests/**
  - backend-rs/bins/core-rs/src/routes/admin_system/system.rs
  - backend-rs/crates/pg-workers/tests/**
  - backend-rs/crates/pg-http/src/metrics.rs
  - backend-rs/crates/pg-flow-engine/tests/adapters_db.rs
  - backend-rs/bins/backup-daemon-rs/tests/**
  - backend-rs/bins/object-storage-daemon-rs/src/**
gaps:
  - Prometheus is a loopback scrape endpoint only; there is no alert router, long-term metrics store or mandatory OTLP backend. The provisioned observability plan ships Prometheus/Alertmanager/Grafana units, baseline alert rules and dashboard panels, but no live monitoring stack was deployed in this environment.
  - Access-log `actor_id`, `db_queries` and `db_duration_ms` are plumbed but not populated, so they read null/0.
  - Step logs are written to the core database; the partitioned `attempt_step_logs` table in the dedicated log database is not populated by the current flow store.
  - A step-log insert failure propagates through the flow engine and can fail the step; the access and wire sinks remain best-effort.
  - The audit-chain anchor runs only when a dedicated audit database is configured; without one there is no anchor, though the legacy audit table still exists.
  - WORM object retention is advisory (sidecar + no-overwrite) because the object-storage daemon cannot enforce S3 Object Lock.
  - The log sink drops access records when its buffer is full; there is no disk spool or dropped-record counter.
  - There is no per-route histogram label or gateway-success-rate metric; the registry avoids unbounded cardinality.
---

# Observability

## 1. Purpose and scope

This part documents what the Rust platform actually exposes and records for operations: the `/health` contract (queue, leader, workers and release), channel and daemon health, the loopback Prometheus metrics, request and access logging, step logs, gateway wire logs, the dedicated audit database with its hash chain and daily anchor, object-storage health, the backup overview and the admin operational views.

It covers core, edges and the daemons. It does not define on-call procedures or dashboards that are not in the repository. The historical SLOs and alert catalog are design intent; the application emits the signals listed here.

## 2. Design intent (extracted and synthesized from ./design)

The historical design requires:

- A liveness/readiness distinction and a health endpoint that detects a stuck queue.
- Per-route metrics: initiate/confirm success rates, latency, OTP failures, `UNKNOWN` count/age, webhook lag, polling load, breaker state, fee variance and settlement lag.
- Alerts for stale `UNKNOWN`, late success, conflicting signals, rejected callbacks, signature spikes, unmapped response codes, reconciliation mismatch, token-refresh failures, credential-check failures, clearing drift and receivable above ceiling.
- Dashboards for volume/success by gateway, rail and merchant; funnel by collection mode; operator queues.
- A dedicated audit database with an append-only SHA-256 hash chain, an integrity verifier and a signed anchor.
- A dedicated operational log database with `attempt_step_logs`, `http_access_logs` and `gateway_wire_logs`, fed by a non-blocking bounded buffer.
- A backup control plane with WAL lag, target health, run catalog, drill reports and an admin overview.
- SLOs for attempt availability, OTP confirmation, webhook processing, `UNKNOWN` resolution, reconciliation freshness and zero ledger drift.

## 3. As-built architecture

### 3.1 Core `/health`

`GET /health` is registered on the TLS listener only (not proxied by an edge). It is not a public endpoint.

It computes:

```text
thresholdMs = WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS
workersEnabled = WORKER_ENABLED && WORKER_BACKGROUND_JOBS_ENABLED
queue = read_background_job_queue(pool, probe budget 2 s)
degraded = !workersEnabled || !queueReachable || queue.oldest > threshold
```

The payload is:

```json
{
  "msg": "OK" | "DEGRADED",
  "status": "ok" | "degraded",
  "service": "core-back",
  "release": "20261202120000",
  "commit": "…",
  "leader": {
    "endpoint": { "host": "…", "port": 6432, "database": "…" },
    "held": ["worker:ledger-invariant"],
    "expected": ["worker:…"],
    "backendPid": 12345,
    "lastProbeAt": "…",
    "lostCount": 0,
    "probeOk": true
  },
  "queue": {
    "enabled": true,
    "queued": 0,
    "oldestQueuedAgeMs": null,
    "thresholdMs": 300000,
    "degraded": false,
    "error": "QUEUE_HEALTH_UNAVAILABLE"
  },
  "workers": [ { "name": "Poll", "running": true, "leader": true, "ticks": 10, "failures": 0, "consecutiveFailures": 0, "lastSuccessAt": "…", "lastError": null, "backlog": 0 } ],
  "implementation": "rust"
}
```

The `error` key is present only when the queue probe fails. The leader endpoint is a sanitised host/port/database view, never the URL or credentials. The worker array exposes interval, timestamps, processed/backlog and consecutive failures, which is the data the `worker_stale` monitor uses. The wire `service` value stays `core-back` for compatibility with the historical health contract; the running binary is `core-rs` (`implementation: "rust"`).

HTTP status is always 200, so a load balancer cannot distinguish degraded from healthy by status code (the deploy verifier reads the JSON `status`).

What `/health` does **not** check:

- PostgreSQL replica lag (exposed by `/internal/admin/operations/metrics`, see 3.4).
- Redis reachability in the payload (a Redis outage is logged; cache falls back to memory).
- Audit/log database reachability.
- Backup daemon health (use the backup overview or the monitor cases).
- External gateway/route health (use route health and the gateway health worker).
- `RUNNING` jobs with an expired lease (the worker requeues them; the monitor can raise a case).

### 3.2 Channel, edge and daemon health

| Route | Auth | Response |
| :--- | :--- | :--- |
| `GET /internal/admin/health` | mTLS channel only | `{ status: "ok", channel: "admin", release, commit }` |
| `GET /internal/merchant/health` | mTLS channel only | `{ status: "ok", channel: "merchant", release, commit }` |
| `GET /internal/checkout/health` | mTLS channel only | `{ status: "ok", channel: "checkout", release, commit }` |
| `GET /health` on each edge | None | `{ status, service, release, commit, uptime }` (service keeps the historical `admin-back`/`merchant-back`/`checkout-back` wire name) |
| `GET /health` on backup daemon | mTLS | status, engine mode, version |
| `GET /v1/overview` on backup daemon | mTLS | engine mode, WAL health, targets, schedule/policy, backups, drills |
| `GET /health` on object daemon | mTLS (or explicit dev mode) | vault status |
| `GET /health`, `GET /hosted/health` on Fake Rails | None/internal | emulator liveness |

A healthy edge `/health` does not prove core reachability; it is a process liveness check. The deploy verifier additionally checks the release identity on each edge and core.

### 3.3 Prometheus metrics (loopback)

When `METRICS_BIND` is set to a loopback `ip:port`, the process starts a dedicated metrics listener that serves only `GET /metrics` in Prometheus text format `0.0.4`. The request path observes every response with relaxed atomics, so metrics cost nothing when disabled. Core registers the registry as `pg_core`; the edges use `pg_admin_edge`, `pg_merchant_edge` and `pg_checkout_edge`.

Families:

| Metric | Type | Scope |
| :--- | :--- | :--- |
| `<prefix>_http_requests_total` | counter | every service |
| `<prefix>_http_request_duration_ms` | histogram (`1..10000` ms buckets) | every service |
| `<prefix>_http_responses_total{class="2xx,3xx,4xx,5xx"}` | counter | every service |
| `<prefix>_uptime_seconds` | gauge | every service |
| `pg_core_workers_registered`, `pg_core_workers_unhealthy` | gauge | core |
| `pg_core_db_pool_connections`, `pg_core_db_pool_idle` | gauge | core |
| `pg_core_leader`, `pg_core_leader_keys_held`, `pg_core_leader_held{key="…"}` | gauge | core |
| `pg_ledger_checkpoint_age_seconds`, `pg_outbox_pending_total`, `pg_routes_open_breaker`, `pg_ledger_shard_parity_mismatch` | gauge | core (refreshed every 15 s off the scrape path from PostgreSQL) |

Per-route labels are deliberately omitted to avoid unbounded cardinality. The listener is loopback-only and refuses `0.0.0.0`/hostnames with `METRICS_BIND_NOT_LOOPBACK`.

### 3.4 Worker health registry and operations metrics

Each worker registers a state in `pg_workers::WorkerSnapshot`. The runtime records start, success, failure, duration, processed count and backlog per tick; `/health.workers` serialises the snapshot.

`GET /internal/admin/operations/metrics` (`E-F18`) returns `OpsMetricsSummary`:

- `totalWorkers`, `runningWorkers`, `failingWorkers`, `totalBacklog`.
- `replicaLags` (per replica: healthy, lag ms, last replay LSN).
- `expiringCerts` (TLS/PKI expiry with critical flags).
- `degraded` (any failing worker, lagging replica or critical certificate).

The platform monitor (`PlatformMonitorWorker`) runs the standard checks: worker staleness, checkpoint staleness, background-job/outbox/audit-outbox lag, journal default partition, stale `UNKNOWN` attempts, unscheduled refunds, KYB scan backlog, certificate expiry, Redis reachability, backup freshness (including WAL lag and drill freshness), communication readiness and object-storage health. Findings open keyed operator cases; a recovered condition resolves its case. Invalid monitoring-adapter configuration now fails worker-runtime startup instead of silently skipping checks. The four database-backed baseline alert gauges are registered on `pg_core` and refreshed by a bounded background task so scrapes never query PostgreSQL.

### 3.5 Request logger and access log

`RequestId` is accepted from `x-request-id` (validated) or minted; the console short id is derived from it, so the console line, response header and access row share one correlation value.

On response finish the access sink writes one `http_access_logs` row:

```text
request_id, channel, method, route_pattern, status_code, duration_ms,
db_queries, db_duration_ms, actor_id, client_ip, created_at
```

Important actual behavior:

- `channel` is derived from the path prefix (`/internal/admin` -> `admin`, merchant, checkout, otherwise `webhook`).
- `route_pattern` is the policy template (`/internal/admin/merchants/:id`), not the raw path.
- `actor_id` is plumbed (`RequestMeta::set_actor`) but the dispatcher does not populate it yet, so it reads null even for authenticated calls.
- `db_queries`/`db_duration_ms` are plumbed but no driver sets them yet, so they read 0.
- `client_ip` is the edge-reported `x-real-client-ip` when it is a valid IP, otherwise the peer address.
- The write is best-effort and never fails a request.
- The sink is bounded and batched (250 ms, up to 500 rows/flush). With no `LOG_DATABASE_URL`, access rows are dropped; step logs are unaffected because they are written to the core database (see 3.6).

### 3.6 Step logs and gateway wire logs

`pg-flow-engine::adapters::store` writes step logs with redacted request/response text to `attempt_step_logs` in the **core database**, inside the step transaction: attempt, gateway version, phase, step id/order, outcome, HTTP status, duration and timestamps. The dedicated log database also defines a partitioned `attempt_step_logs` table (`db/log` migrations); the current Rust flow store does not write to that copy. Unlike the fire-and-forget access/wire sinks, a step-log insert error propagates through `record_logs` into the engine error path and can fail the step; this is a known risk.

The same adapter inserts **`gateway_wire_logs`** for each gateway HTTP step: attempt, gateway, phase, method, URL, redacted request headers/body, response status and a redacted body snippet, latency and error code. The table is in the core database (migration `20261202100000_gateway_wire_logs`) with attempt/created and created indexes. The insert is observability, not the money path: a failure is written to stderr and does not fail the step. The admin edge exposes `GET /api/v1/admin/gateways/:id/wire-logs`; the RetentionWorker purges wire logs with the other operational tables.

The access-log sink buffers and flushes `http_access_logs` rows; it drops access records when its channel is full.

### 3.7 Audit database, chain and anchor

When `AUDIT_DATABASE_URL` is set, audited writes insert into the transactional `audit_outbox` in the same transaction as the business change. `AuditShipperWorker`:

1. Claims a batch of unshipped outbox rows ordered by `created_at`/`id` with a lease.
2. Appends the batch to the audit database with an idempotent source id.
3. Marks the outbox rows shipped.

The audit database stores an append-only SHA-256 chain: each row's `row_hash` covers the previous hash and the row identity/action/entity/before/after payload. `pg_db::audit` can recompute the chain and report the first broken row. The application role cannot update/delete audit rows; retention uses a dedicated role/GUC.

`AuditChainAnchorWorker` (daily singleton, dedicated audit database only):

1. Loads the newest anchor and verifies its HMAC.
2. Checks the anchored row/hash still exists (a removed tail is detected).
3. Verifies the rows added since the anchor in bounded segments, linking the first new row to the anchored hash.
4. Stores a new signed anchor and writes `AUDIT_CHAIN_ANCHORED`.

Any failure opens one keyed P1 case (`audit.anchor_invalid`, `audit.chain_rewritten`, `audit.chain_broken`) and never advances the anchor. When `AUDIT_ANCHOR_WORM_ENABLED` is set, the anchor is also published to object storage as a compliance-lock payload; retention is advisory metadata plus a no-overwrite rule.

Admin audit reads (`GET /internal/admin/audit-logs`, `/summary`, `/:id`, exports) use the dedicated `audit_records` table when configured, otherwise the legacy `audit_log` table joined to `users`. `POST /internal/admin/audit/client-export` is the audited client-side export path.

### 3.8 Object-storage health

`GET /internal/admin/object-storage/summary` returns counts by status and namespace, active locks, legal holds, quarantine backlog, bytes, and a health block. When the remote daemon is configured, health is the daemon's `healthCheck`; when it is not (development/unavailable), the console reports `ok:false` with an explicit "shared storage is required" detail instead of faking success.

The object-storage maintenance worker reports scrub, GC and lock-reconcile outcomes; the platform monitor opens `storage` cases when health or quarantine backlog crosses the configured threshold.

### 3.9 Backup observability

The core backup router is under `/internal/admin/system/backups` after admin authentication:

| Route | Authority | Behavior |
| :--- | :--- | :--- |
| `GET /overview` | `security:read` or `gateway:read` | Calls daemon `/v1/overview` when configured; reads local `backup_catalog_runs` and `backup_restore_drills`; returns configured/reachable/error, engine mode, healthy, WAL, targets, schedule, policy, backups, latest drill, drills and local catalog |
| `GET /catalog` | `security:read` or `gateway:read` | Local runs/drills only |
| `POST /trigger` | `security:write` | Requires the daemon; queues full/delta for the selected target; writes a local catalog run |
| `POST /drill` | `security:write` | Requires the daemon; queues a restore/invariant drill; writes a local drill row |
| `PUT /policy` | `security:write` | Maker-checker `BACKUP_POLICY`; with an approved request it checks maker ≠ checker and calls the daemon |

The daemon overview includes engine mode (`pg-native` default, `wal-g`, `barman`), WAL archive/stream lag, current and last archived LSN, lag bytes, targets (S3/SSH/Redis/database/object storage) with health, schedule/policy, backups/drills and the object-storage active manifest. The scheduler is UTC; full/delta/drill crons run there.

### 3.10 Admin operational views

- `/internal/admin/system/*` (background jobs, outbox, audit outbox, notifications) shows queue and outbox lag/counts.
- `/internal/admin/operations/metrics` shows the worker/replica/certificate summary.
- `/internal/admin/object-storage/*` shows vault and quarantine state.
- `/internal/admin/audit-logs*` shows governance evidence.
- Attempt detail reads step logs; gateway detail reads wire logs.
- The admin dashboard consumes the stats/route-health/queue summary.

## 4. Contracts and invariants

1. **Core health is private.** It is served only on the mTLS listener.
2. **Core health always responds 200.** Degradation is in the JSON, not the status code.
3. **Queue and worker health expose aggregates only.** No tenant rows, secrets or ciphertext.
4. **A database failure in health does not crash the process.** It reports `QUEUE_HEALTH_UNAVAILABLE`.
5. **Access and wire logging never block a payment.** Those writes are best-effort; step-log persistence is inside the engine path and an error propagates (see the risk below).
6. **Step and wire logs are redacted before persistence.** PAN/long-secret redaction runs first.
7. **Audit outbox shipping is idempotent.** The audit database ignores duplicate source ids; `shipped_at` is set only after append.
8. **The audit chain is append-only and anchored.** A broken/rewritten chain is a P1 incident and is never auto-resolved.
9. **Metrics are loopback-only.** A public or hostname bind is refused before a socket opens.
10. **Backup writes require the daemon.** The local catalog alone is not a control plane.
11. **Wire logs are observability, not the money path.** A failed insert is reported to stderr and never fails the step.

## 5. Data / API / config / deployment surface

### 5.1 Observability endpoints

| Surface | Method/path | Auth | Purpose |
| :--- | :--- | :--- | :--- |
| Core | `GET /health` | mTLS client cert only | Queue/leader/worker health |
| Core | `GET /metrics` | loopback only | Prometheus exposition |
| Admin channel | `GET /internal/admin/health` | mTLS CN `admin-back` | Channel liveness |
| Merchant channel | `GET /internal/merchant/health` | mTLS CN `merchant-back` | Channel liveness |
| Checkout channel | `GET /internal/checkout/health` | mTLS CN `checkout-back` | Channel liveness |
| Admin | `GET /internal/admin/operations/metrics` | staff authority | Worker/replica/cert summary |
| Admin | `GET /internal/admin/object-storage/summary` | storage authority | Vault health |
| Admin | `GET /internal/admin/system/backups/overview` | security/gateway read | Backup overview |
| Edges | `GET /health`, `GET /metrics` | none / loopback | Liveness and metrics |
| Backup daemon | `GET /health`, `GET /v1/overview` | mTLS | Backup/PITR overview |
| Object daemon | `GET /health` | mTLS | Vault liveness |
| Fake Rails | `GET /health`, `GET /hosted/health` | none/internal | Emulator liveness |

There is no public `/ready` on the service port; the optional `PGCTL_READINESS_PORT` loopback listener serves `GET /health` and `GET /ready` for the `pgctl` handoff.

### 5.2 Log and audit stores

| Store | Driver | Tables | Enabled by |
| :--- | :--- | :--- | :--- |
| Core operational log DB | access-log sink | `http_access_logs` | `LOG_DATABASE_URL` |
| Core database | `pg-flow-engine` adapter | `attempt_step_logs` | always |
| Core database | `pg-flow-engine` adapter | `gateway_wire_logs` | always (migration `20261202100000_gateway_wire_logs`) |
| Dedicated audit DB | audit driver | `audit_records` append-only chain | `AUDIT_DATABASE_URL` |
| Legacy audit | main DB | `audit_log` | always |
| Transactional outbox | main DB | `outbox_events` | always (projection) |
| Transactional audit outbox | main DB | `audit_outbox` | audited writes |
| Audit anchors | main DB + optional object | `audit_chain_anchors` + WORM object | dedicated audit DB |

### 5.3 Relevant env keys

- `WORKER_BACKGROUND_JOBS_MAX_QUEUE_AGE_MS` for health degradation.
- `METRICS_BIND` for the loopback listener.
- `LOG_DATABASE_URL`, `STORAGE_LOG_BUFFER_MAX`, `STORAGE_LOG_FLUSH_INTERVAL_MS`, `STORAGE_OUTBOX_RETENTION_MS`, `STORAGE_AUDIT_OUTBOX_RETENTION_MS`.
- `AUDIT_DATABASE_URL`, `AUDIT_ANCHOR_*`, `AUDIT_ANCHOR_WORM_*`.
- `BACKUP_DAEMON_URL`, `BACKUP_DAEMON_*` cert paths and timeout.
- `OBJECT_STORAGE_DAEMON_URL`, `OBJECT_STORAGE_*` TLS/KEK.
- `RUST_LOG` for tracing verbosity; `LOG_LEVEL` only for Fake Rails.
- `PORT`, `HOST`, `MTLS_*`, `PGCTL_READINESS_PORT`.

## 6. Operational usage

### 6.1 Check health over mTLS

```bash
curl --cert .local/certs/admin-back-client.crt \
     --key .local/certs/admin-back-client.key \
     --cacert .local/certs/internal-ca.crt \
     https://127.0.0.1:4000/health
```

A healthy response has `status: "ok"`, `queue.degraded: false`, `leader.probeOk: true` and every expected worker running. A degraded response has `status: "degraded"` with a queue error/age or a failing worker.

### 6.2 Scrape metrics

```bash
curl http://127.0.0.1:9200/metrics   # core METRICS_BIND example
curl http://127.0.0.1:9201/metrics   # admin edge example
```

The metrics listener is separate from the service listener, accepts one scrape connection at a time and releases its port on shutdown.

### 6.3 Inspect queues, jobs and workers

`GET /internal/admin/system/*` exposes the background-job, outbox, audit-outbox and notification views. For a deeper diagnosis use the core database credentials:

```sql
SELECT state, count(*), min(created_at), max(created_at)
FROM background_jobs
GROUP BY state;
```

`GET /internal/admin/operations/metrics` shows per-worker failures, backlog, replica lag and certificate expiry in one payload.

### 6.4 Inspect logs and wire logs

Step logs (core database):

```sql
SELECT phase, step_id, http_status, outcome, duration_ms, created_at
FROM attempt_step_logs
WHERE attempt_id = $1
ORDER BY step_order, created_at;
```

Wire logs (core database):

```sql
SELECT phase, method, url, response_status, latency_ms, error_code, created_at
FROM gateway_wire_logs
WHERE attempt_id = $1
ORDER BY created_at;
```

Access logs (`LOG_DATABASE_URL`):

```sql
SELECT request_id, channel, method, route_pattern, status_code, duration_ms, actor_id, client_ip, created_at
FROM http_access_logs
ORDER BY created_at DESC
LIMIT 100;
```

Request/response bodies are redacted; secrets and PANs never appear.

### 6.5 Verify the audit chain and anchor

Use `pg_db::audit::first_broken_chain_row` / the anchor worker path from an operational shell or test. The worker verifies the newest anchor, the anchored row and the segment since it, then writes a new anchor and `AUDIT_CHAIN_ANCHORED`. A failure is a P1 case and must not be auto-resolved; use the admin operator cases view.

### 6.6 Inspect backups and object storage

1. Ensure `BACKUP_DAEMON_URL` and the mTLS material are configured.
2. `GET /internal/admin/system/backups/overview` for engine mode, WAL lag, targets, schedule/policy, backups and drills.
3. `POST /trigger` for a full/delta run and `POST /drill` for a restore/invariant drill.
4. `GET /internal/admin/object-storage/summary` and the objects/quarantine/audit tabs for the vault.
5. Policy changes require a `BACKUP_POLICY` approval; the route refuses self-check.

### 6.7 External monitoring

An external system can poll:

- Core `/health` JSON over mTLS and the loopback `/metrics`.
- Edge `/health` and `/metrics`.
- Backup daemon `/health` and `/v1/overview`.
- Object daemon `/health`.
- PostgreSQL/Redis directly with their own exporters.
- The queue/outbox/audit/inbound tables directly.

The historical alert catalog is implemented as monitor checks that open operator cases, not as an external alert router.

## 7. Status and deviations

### Implemented

- Core `/health` with queue, leader, worker, release and commit.
- Channel, edge, daemon health endpoints and the loopback readiness listener.
- Loopback Prometheus metrics for core and all three edges, with HTTP/latency/status/uptime and core worker/pool/leader gauges.
- Structured request logging and the access-log sink.
- Redacted step logs and `gateway_wire_logs` with retention.
- Dedicated audit database, audit outbox shipping, hash chain and daily signed anchor (with optional WORM publication).
- The worker health registry and `OpsMetricsSummary`.
- Object-storage console health, backup overview/trigger/drill/policy and the local catalog.
- Platform-monitor checks that open and auto-resolve keyed operator cases.

### Partial

- **Access-log enrichment.** The actor and SQL counters are not populated.
- **Step-log placement.** Step logs are written to the core database, not the partitioned copy in the dedicated log database.
- **Step-log failure path.** A step-log insert error propagates into the engine and can fail the step.
- **Audit anchoring.** Requires a dedicated audit database; without one no anchor is written.
- **WORM.** Advisory retention and no-overwrite; the daemon cannot enforce S3 Object Lock.
- **Log durability.** A full access-log buffer drops records; there is no disk spool or dropped counter.
- **Metrics depth.** Counters/histograms are process-wide; there are no per-route or per-gateway labels and no built-in alert router.

### Missing / deferred

- An OTLP/OpenTelemetry exporter as a supported backend (W3C `traceparent` propagation exists).
- A storage-health HTTP contract for the primary/replica/cache/audit/log probes (the operations metrics and object summary cover part of it).
- A `gateway_wire_logs` body viewer with retention policy UI beyond the raw table.
- A dropped-log counter and disk-spool backpressure.

### Known bugs / risks

- **Code risk:** a step-log insert failure propagates through the engine and can fail the step; only access/wire writes are best-effort.
- **Operational risk:** core `/health` stays HTTP 200 when degraded; a naive probe must read the JSON.
- **Operational risk:** a healthy edge `/health` does not imply core reachability or certificate validity.
- **Operational risk:** an unanchored audit database has no external proof of the chain tail.
- **Documentation gap:** historical runbooks and SLO dashboards are not implemented as code or configuration.

## 8. Verification and tests

- `backend-rs/crates/pg-workers/tests/**` and `backend-rs/crates/pg-workers/src/health.rs` cover worker snapshots and the monitor checks.
- `backend-rs/crates/pg-http/src/metrics.rs` covers loopback binding, exposition format and the metric families.
- `backend-rs/crates/pg-flow-engine/tests/adapters_db.rs` covers step and wire-log persistence.
- `backend-rs/bins/core-rs/tests/**` covers health, the CLI, the audit routes and Evolution end-to-end.
- `backend-rs/bins/core-rs/src/routes/admin_system/system.rs` and `admin_extras/backups.rs` cover queue/outbox/backup views.
- `backend-rs/bins/backup-daemon-rs/tests/**` covers the daemon health/overview, catalog and drill surface.
- The in-file tests of `backend-rs/bins/object-storage-daemon-rs/src/main.rs` cover vault health, scrub and the access log.

The finalization run executed the full workspace suite against PostgreSQL 18 + Redis (5,301 passed / 3 skipped / 0 failed), including the live database/log/audit tests. No live monitoring stack, long scrape soak or alert-router test was run for this documentation change.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §11 SLOs and runbooks.
- `design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md` §11.1 SLOs, §11.2 runbooks.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` §2.4 log/audit adapters, §5 backup control plane.
- `design/90-archive/superseded-architecture/Dynamic-Payment-Gateway-Management-Design-v2.md` §15 API surface and observability.
- `design/14-rust-port/03_target_architecture.md`, `design/14-rust-port/06_features_and_dynamic_configuration.md`.

### Code paths

- `backend-rs/bins/core-rs/src/{health,logging,http,main}.rs` for `/health`, logs and metrics wiring.
- `backend-rs/bins/core-rs/src/routes/health.rs` for the health handlers.
- `backend-rs/bins/core-rs/src/routes/admin_system/system.rs`, `admin_extras/backups.rs`, `admin_system/storage.rs`, `admin_ledger/audit.rs`, `admin_evolution.rs`.
- `backend-rs/crates/pg-http/src/{metrics,trace}.rs`.
- `backend-rs/crates/pg-workers/src/{health,monitor_checks}.rs` and `compliance_workers/audit_chain_anchor.rs`.
- `backend-rs/crates/pg-flow-engine/src/adapters/store.rs` for step/wire logs.
- `backend-rs/crates/pg-crypto/src/audit_anchor.rs`.
- `backend-rs/bins/backup-daemon-rs/src/**`, `backend-rs/bins/object-storage-daemon-rs/src/**`.

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/stale-claims-register.md`

## 10. Change history

- 2026-11-03: Initial canonical observability part written against `5a24f6f+working-tree`.
- 2026-11-05: Redaction and client-IP hardening.
- 2026-12-01/02: Rewritten for the Rust runtime: leader/worker health, loopback Prometheus, `gateway_wire_logs`, worker registry and `OpsMetricsSummary`, audit chain anchor and WORM publication, object-storage and backup views.
