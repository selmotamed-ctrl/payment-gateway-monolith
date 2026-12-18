---
id: deploy.planner
title: Host Planner
status: implemented
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - backend-rs/crates/pg-deploy-plan/src/plan.rs
  - backend-rs/crates/pg-deploy-plan/src/verify.rs
  - backend-rs/crates/pg-deploy-plan/src/diff.rs
  - backend-rs/crates/pg-deploy-plan/src/systemd.rs
  - backend-rs/crates/pg-deploy-plan/src/route.rs
  - backend-rs/crates/pg-deploy-config/src/model.rs
  - backend-rs/bins/pgctl/src/commands.rs
  - backend-rs/bins/pgctl/src/commands_release.rs
design_sources:
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#1-flexible-1n-compute--storage-topology-model-same-server-vs-fully-distributed
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#2-complete-deploy-directory-structure
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#6-segment-5--horizontal-node-scaling--multi-host-storage-orchestration-in-deploydeployenv--deploydeployts
  - design/14-rust-port/07_deploy_engine_v2.md
tests:
  - backend-rs/crates/pg-deploy-plan/src/**
  - backend-rs/crates/pg-deploy-plan/tests/**
  - backend-rs/bins/pgctl/src/**
gaps:
  - Verification now exposes `MANDATORY_SERVICE_PREFIXES` (`pg-core-back`, `pg-core-sandbox`, `pg-fake-rails-back`) and `missing_mandatory_services`; `pgctl verify` refuses an incomplete plan (`MANDATORY_SERVICE_MISSING`). Production mTLS checks refuse the listener-only fallback.
  - A dedicated Sandbox host without the `core` role is included in core-plane host discovery for firewall, Nginx `/control` allowlist, PKI SANs and dependencies.
  - "`PlannedService.host` is `unassigned` when no host carries a role; the plan is printed with a warning (`NO_HOST_FOR_ROLE`, or `NO_HOSTS` when the document has no hosts) and the verification list skips that service."
  - "Service env is not part of the plan: the planner renders names, ports and dependencies; the per-service `config.env` is rendered only by `pgctl local up`."
  - "`remote_dir` from the document is validated but not used by the Rust release layout (`/opt/pg/releases`, `/opt/pg/services/<service>/current`)."
  - "One instance per service row: a host that needs several replicas of the same tier requires several `[[hosts]]` rows carrying the role."
  - "Third-party observability services are planned but their units are rendered by `pg-deploy-plan::observability`, not by the Rust service unit renderer."
---

# Host Planner

## 1. Purpose and scope

The host planner turns a validated `PgctlConfig` into a `Plan`: hosts, services, core upstream pools and warnings. It is pure data: `pgctl plan` prints it, `pgctl release build` embeds it next to the binaries, `pgctl deploy` diffs two releases with it, and the provisioners place storage on the same hosts. It never opens a socket and never reads a secret.

It owns placement and naming only. It does not validate the document (`deploy.topology`), issue certificates (`deploy.pki`), apply the firewall (`deploy.firewall`) or provision storage (`deploy.storage`).

## 2. Design intent (extracted and synthesized from ./design)

The design requires “smart host deduplication”: if two roles share a host, that is one machine. The planner must place each service once per host, keep a stable service identity per node, and preserve the network policy (database reachable only from core/backup/replicas, core only from edges, public vhosts only from their own edge).

The rendered topology is the operator's first confirmation that the `[[hosts]]` table means what they intended.

## 3. As-built architecture

### 3.1 Inputs

`plan(&PgctlConfig) -> Plan`. The builder starts from `[[hosts]]` in document order and runs five placement passes: storage, Fake Rails, core (Live and Sandbox), edges, object storage, backup, observability (Fake Rails is planned before core so dependency names resolve). Every validation problem is copied into `Plan::warnings` with its severity; planner-only codes are added for missing hosts and disabled tiers.

The planner never fails. An invalid document is planned from its defaults with the errors attached, so `pgctl plan` can print a diagnostic instead of an empty page.

### 3.2 Placement

`Builder::placement(base, role, replicas)`:

- collects every host carrying `role`;
- if none, warns `NO_HOST_FOR_ROLE`, then falls back to the first core host (or the first host) and plans the service there (or `unassigned` when the document has no hosts);
- one host → the base name (`pg-core-back`);
- more than one host → every node is suffixed, including the first (`pg-core-back-core-1`, `pg-core-back-core-2`), so no two tiers share a name;
- one host with `replicas > 1` → numbered names (`pg-core-back-1`, `pg-core-back-2`) on the same host.

The Sandbox core is mandatory and always the single name `pg-core-sandbox`. Its host is `[sandbox].host` when it names a host (name, address or private IP, including a dedicated host that carries no `core` role), else the first core host, else the first host; an unknown `sandbox.host` adds a `NO_HOST_FOR_ROLE` warning. Fake Rails is always planned (validation refuses disabled), with replicas resolved by `pg-fake-rails-back*` prefix.

### 3.3 Services and names

| Service | Name | Unit | Default port |
| :--- | :--- | :--- | ---: |
| Live core | `pg-core-back` (or `pg-core-back-<host>`) | `core-rs` release unit | 4000 |
| Sandbox core | `pg-core-sandbox` | `core-rs` release unit | 4005 |
| Admin edge | `pg-admin-back` (suffixed when multi-node) | `admin-edge` | 4101 |
| Merchant edge | `pg-merchant-back` (suffixed) | `merchant-edge` | 4102 |
| Checkout edge | `pg-checkout-back` (suffixed) | `checkout-edge` | 4103 |
| Fake Rails | `pg-fake-rails-back` (suffixed) | `fake-rails-rs` | 4104 |
| PostgreSQL primary | `pg-postgres-primary` | `postgresql` | 5432 |
| PostgreSQL replica | `pg-postgres-replica-<host>` | `postgresql` | 5432 |
| PgBouncer | `pg-pgbouncer` (suffixed when several hosts) | `pgbouncer` | 6432 |
| Redis | `pg-redis` (suffixed when several hosts) | `redis` | 6379 |
| Audit / log DB | `pg-audit-db` / `pg-log-db` | `postgresql` | 5432 |
| Object storage | `pg-object-storage-daemon` | `object-storage-daemon-rs` | 4095 |
| Backup | `pg-backup-daemon` | `backup-daemon-rs` | 4090 |
| Nginx sites | `<backend>-nginx` (`pg-admin-nginx`, `pg-merchant-nginx`, ...) | `nginx` | 8443 / 443 / 8444 |
| Observability | `pg-prometheus`, `pg-alertmanager`, `pg-grafana`, `pg-node-exporter[-<host>]`, `pg-postgres-exporter` | their own units | 9090 / 9093 / 3000 / 9100 / 9187 |

A service carries `host`, `impl` (`rs`; `ts` survives only in historical `both` documents), `port`, `systemd_unit`, `depends_on`, `replicas` and — for edge backends only — `upstreams`/`sandbox_upstreams` (the core pool URLs). `depends_on` is filtered to names that exist in the plan and sorted.

Dependencies are deliberate, not inferred: Live core depends on PgBouncer (or PostgreSQL) and Redis; the mandatory Sandbox core additionally depends on Fake Rails and PgBouncer/PostgreSQL and is always planned even on a co-located host; edges depend on every core name; the backup daemon depends on PostgreSQL and the object-storage daemon. `key_pool`/pool rendering includes both core planes.

### 3.4 Core pools and topology

`Plan::core_pools` contains one `CorePool` per plane. Each pool splits members into `ts` and `rust` names and lists the health/upstream URLs in that order (TypeScript first when a historical `both` document still has one, then Rust). Edge backends receive the Live URLs as `upstreams` and the Sandbox URLs as `sandbox_upstreams`, which is what `pg-deploy-plan::nginx` renders into the `least_conn` upstream blocks.

Hosts are sorted by `deploy_order` (storage first, core, Fake Rails, admin, merchant, checkout) and then by name. `PlannedHost` carries `roles`, the services placed on it, `private_ip` (falling back to `address`) and `public_ip`.

### 3.5 Verification checks

`Plan::verification()` returns one check per planned service (`pg-deploy-plan::verify`):

| Check kind | Used for | Probe |
| :--- | :--- | :--- |
| `mtls-health` | core, backup daemon, object storage | `GET https://<private_ip>:<port>/health` with a client certificate. |
| `http-health` | edge backends, Fake Rails backend and tester vhost | `GET http://<private_ip>:<port>/health`. |
| `https-health` | admin/merchant/checkout Nginx vhosts | `GET https://<public_ip or private_ip>:<port>/health`. |
| `tcp-connect` | PostgreSQL, PgBouncer, Redis, exporters | TCP connect to `<private_ip>:<port>`. |

The list is the deploy engine's health contract (see `deploy.health`); it is data, not execution.

### 3.6 Release diff and handoff

A release embeds `deploy-plan.json` (schema 1) next to `manifest.json`. `pgctl deploy` loads the previous release's sidecar, compares the two plans and the binary hashes (`diff::plan_diff_with_artifacts`) and classifies every service into `Handoff` (stateless Rust service that can start `@next` beside the current one), `Restart`, `Reload` or `Nothing`. `pg-deploy-plan::systemd::supports_handoff` excludes the stateful daemons (Fake Rails PostgreSQL store, backup, object storage), which take a plain restart.

`systemd::binary_for` maps a planned service to its release binary (`core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `backup-daemon-rs`, `object-storage-daemon-rs`); `pgctl` and `wal-fetch` ship in the same archive but are not service units. Provisioner-managed services (PostgreSQL, PgBouncer, Redis, Nginx, Prometheus/Alertmanager/Grafana/exporters) have no release binary; `is_provisioner_managed` keeps them out of the release archive's `bin/` and out of `pgctl deploy --execute`.

### 3.7 Ports and collisions

The planner trusts validation for collisions and only resolves a configured `service_port` per host. That port applies only when the host carries a single service role (ignoring the accessory `pgbouncer` role); on a multi-role host every service keeps its configured/default port. The validation rules that matter to the plan are:

- compute roles on one host may not claim the same listener;
- a storage listener may not collide with a compute listener;
- PostgreSQL family roles (`pg-primary`, `pg-replica`, `audit-db`, `log-db`) may share 5432 on one host;
- merchant and checkout may share 80/443 because Nginx routes by `server_name`;
- core, edge and Fake Rails backend ports differ.

Calling `plan()` directly with a hand-built config that skipped validation can produce collisions; every normal entry point parses and validates first.

## 4. Contracts and invariants

- Service names are stable and encode the role, plus the host when a tier has several nodes. The name is the unit base and the deployment identity.
- Every host appears once; services are attached to the host that carries their role.
- A host's service list is derived from the plan, never hand-written.
- Edge backends receive exactly the core pool URLs of their plane; a missing core degrades to an empty list with a warning.
- Storage services are planned even when they are not managed, so the operator sees the intended topology; `pgctl provision` then decides what to touch.
- The planner does not mutate the config, touch the network or read a secret.
- `depends_on` only names services present in the plan.
- The plan is deterministic: identical input produces byte-identical JSON, which the release archive and the diff rely on.

## 5. Data / API / config / deployment surface

### Types

- `Plan { hosts, services, core_pools, warnings }`.
- `PlannedHost { name, address, ssh_port, ssh_user, private_ip, public_ip, roles, services, deploy_order }`.
- `PlannedService { name, host, impl, port, systemd_unit, depends_on, replicas, upstreams, sandbox_upstreams }`.
- `CorePool { plane, ts, rust, urls }`.
- `PlanWarning { code, path, message, severity }`.
- `VerificationCheck { name, service, host, kind, url, address }`.

### Commands

- `pgctl plan --file pgctl.toml [--json]`: print the plan.
- `pgctl release build --out <dir> --file pgctl.toml`: embed `rendered/plan.json`, `deploy-plan.json`, `route-table.json` and `workers.json` in the archive.
- `pgctl route-table` / `pgctl workers handover`: render the edge route table and the worker ownership document from the plan.
- `pgctl deploy --archive <archive> --file pgctl.toml`: diff against the previous release and plan the handoff.

## 6. Operational usage

```bash
pgctl plan --file pgctl.toml | head -80
pgctl plan --file pgctl.toml --json > plan.json
pgctl release build --out /tmp/release --bin-dir target/release --file pgctl.toml
```

Inspect the printed plan for:

- one row per host, with the roles you intended;
- a suffixed service name on every multi-node tier;
- Nginx sites on the same host as their backend;
- storage names on the hosts that carry their role;
- `core_pools` containing exactly the Live/Sandbox URLs the edges will use.

## 7. Status and deviations

### Implemented

- Host grouping and per-node service names.
- Storage, core (Live and Sandbox), edges, Fake Rails, object storage, backup and observability placement.
- Core pools with Live/Sandbox upstreams for edges.
- Plan-based verification checks.
- Release diff and handoff classification.
- Deterministic JSON output.

### Partial

- Services are planned as one instance; several replicas require several `[[hosts]]` rows.
- The plan does not carry service environment values (only the local supervisor renders `config.env`).
- `remote_dir` is not used by the release layout.

### Missing / deferred

- Per-role SSH credentials on one host.
- Several audit/log/backup nodes (one each).
- A plan diff against a live fleet (the diff is release-to-release).
- Canary or weighted routing between pools.

### Known risks

- A role with no host is placed on the first core host with an error-level warning; a partial deploy may therefore run a service on an unintended machine unless the warning is treated as blocking.
- A historical document with `impl = "both"` still plans a TypeScript service on 4000 beside the Rust one on 4010, even though no TypeScript runtime is shipped.
- A service on `unassigned` is omitted from verification, so `--skip-verify` is not needed to plan an incomplete document, but the deploy cannot verify it either.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p pg-deploy-plan
cargo test -p pgctl --lib
```

The plan crate's tests cover single-host, split and multi-host placements, multi-node naming, per-host ports, Sandbox placement, dependencies, core pools, verification checks, observability and determinism. `diff.rs` covers the handoff classification; `systemd.rs` covers unit rendering and handoff eligibility.

## 9. Source references

### Design sections

- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` sections 1-2.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` section 6.
- `design/14-rust-port/07_deploy_engine_v2.md` (plan, diff, handoff).

### Code paths

- `backend-rs/crates/pg-deploy-plan/src/plan.rs`: placement, naming, pools.
- `backend-rs/crates/pg-deploy-plan/src/verify.rs`: health checks.
- `backend-rs/crates/pg-deploy-plan/src/diff.rs`: release diff and restart/handoff plan.
- `backend-rs/crates/pg-deploy-plan/src/systemd.rs`: service binary, unit, handoff support.
- `backend-rs/bins/pgctl/src/commands.rs` and `commands_release.rs`: CLI consumption.

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-11-03: initial canonical part.
- 2026-12-02: rewritten for the Rust planner (`pg-deploy-plan::plan`); PM2 and TS service names are historical only.

- 2026-12-17 — Mandatory Fake Rails/Sandbox planning, Fake Rails planned before core, dedicated Sandbox-host discovery, mandatory-service verification guard and production fail-closed mTLS verification.
