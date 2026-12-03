# Payment Gateway — Deployment Guide

**Status:** verified on the local single-host test deployment (2026-12-03)
**Audience:** operators, SRE/platform engineers, and implementation agents who must plan, build, run, verify, back up and upgrade the Payment Gateway on a provided set of servers.
**Scope:** the Rust/ntex stack (`core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `backup-daemon-rs`, `object-storage-daemon-rs`, `pgctl`), PostgreSQL 18, Redis/Valkey, the four SPA portals and the UAT Studio.

> **Read this first.** The old TypeScript backends (`core-back`, `admin-back`, `merchant-back`, `checkout-back`, `fake-rails-back`) and the old `deploy/deploy.ts` engine are retired. Do not deploy them. The only supported backend is `backend-rs/`; the deployment engine is `pgctl`. The legacy `deploy.env` format is still accepted **as an import format** (`pgctl config import`), but the source of truth is the generated `pgctl.toml` plus the encrypted secret store.

---

## 0. Table of contents

1. [What is deployed](#1-what-is-deployed)
2. [Architecture and topology planning](#2-architecture-and-topology-planning)
3. [Component catalog and ports](#3-component-catalog-and-ports)
4. [Host requirements and baseline](#4-host-requirements-and-baseline)
5. [Configuration model](#5-configuration-model)
6. [PKI and mTLS](#6-pki-and-mtls)
7. [Storage provisioning](#7-storage-provisioning)
8. [Database, roles and migrations](#8-database-roles-and-migrations)
9. [Seeding and test data](#9-seeding-and-test-data)
10. [Users and access](#10-users-and-access)
11. [Running the stack](#11-running-the-stack)
12. [Portals, Mail sink and UAT Studio](#12-portals-mail-sink-and-uat-studio)
13. [Verification and acceptance](#13-verification-and-acceptance)
14. [Backup, restore and disaster recovery](#14-backup-restore-and-disaster-recovery)
15. [Operations runbook](#15-operations-runbook)
16. [Security checklist](#16-security-checklist)
17. [Performance and capacity planning](#17-performance-and-capacity-planning)
18. [Troubleshooting](#18-troubleshooting)
19. [Known gaps and production notes](#19-known-gaps-and-production-notes)
20. [Command cheat sheet](#20-command-cheat-sheet)
21. [Change log](#21-change-log)

---

## 1. What is deployed

### 1.1 Verified local deployment

The current machine runs the full single-host test deployment:

| Layer | What runs | Where |
| :--- | :--- | :--- |
| Database | PostgreSQL 18.6 (`postgresql-local.service`), four databases: Live, Sandbox, Audit, Log | `127.0.0.1:5432` |
| Cache | Valkey/Redis 7.x (`valkey.service`), password protected, AOF everysec | `127.0.0.1:6379` |
| Core (Live) | `core-rs` with workers, mTLS API | `127.0.0.1:4000` |
| Core (Sandbox) | second `core-rs`, separate database plane | `127.0.0.1:4005` |
| Admin edge | `admin-edge` BFF | `127.0.0.1:4101` |
| Merchant edge | `merchant-edge` BFF | `127.0.0.1:4102` |
| Checkout edge | `checkout-edge` BFF | `127.0.0.1:4103` |
| Fake Rails | `fake-rails-rs` emulator + tester API | `127.0.0.1:4104` |
| Backup daemon | `backup-daemon-rs`, pg-native engine | `127.0.0.1:4090` (mTLS) |
| Object vault | `object-storage-daemon-rs`, pgos1-encrypted FS vault | `127.0.0.1:4095` (mTLS) |
| Admin portal | `admin-front` (Vite preview, `/api` proxied to `:4101`) | `http://127.0.0.1:5101` |
| Merchant portal | `merchant-front` (proxied to `:4102`) | `http://127.0.0.1:5102` |
| Checkout portal | `checkout-front` (proxied to `:4103`) | `http://127.0.0.1:5103` |
| Fake Rails portal | `fake-rails-front` (proxied to `:4104`) | `http://127.0.0.1:5104` |
| Mail sink | `scripts/local-mail-sink.py` (SMTP + inbox) | SMTP `:1025`, web `http://127.0.0.1:1080` |
| UAT Studio | `uat-studio` Bun SPA + backend | `http://127.0.0.1:5299` |

All application services are supervised by systemd:

```bash
systemctl status pg-local-stack pg-local-mail-sink \
  pg-local-admin-front pg-local-merchant-front pg-local-checkout-front \
  pg-local-fake-rails-front pg-local-uat-studio
```

`pg-local-stack.service` runs `pgctl local up --profile full`; it supervises the eight Rust
services in dependency order and stops them on shutdown.

### 1.2 Verified data

| Item | Count/result |
| :--- | :--- |
| Merchants | 66 |
| Users | 170 (plus the 3 test users below) |
| Wallets | 96 |
| Payment links | 8,500 |
| Payment attempts | 14,831 |
| Journal entries | 15,048 |
| Journal lines | 62,047 |
| Ledger net (debit − credit) | `0.0000` |
| GL accounts / shards | 129 / 1,587 |
| Disputes / cash-outs | 161 / 160 |
| AML cases | 146 |
| Operator cases | 707 |
| Platform settings | 23 |
| Gateways | 13 |
| Object vault | 617 files (616 ACTIVE + 1 quarantined rejected) |
| Audit DB | 1,538 audit records, 1 chain-head row |
| Full backup | 42,714,953 bytes, targets `local-repo`, `redis`, `object-storage` |
| Restore drill | PASSED: double-entry `0.0000`, 0 shard mismatches, 1,492 audit rows, 616/616 restored ACTIVE objects, 10/10 decrypted samples |

### 1.3 Test credentials

| Portal | Email | Password | Role |
| :--- | :--- | :--- | :--- |
| Admin | `admin@pg.dev` | `1234@Dev` | `COMPLIANCE`, maker + checker, all authorities |
| Admin (checker) | `checker@pg.dev` | `1234@Dev` | `MLRO`, maker + checker, all authorities |
| Merchant | `mr@pg.dev` | `1234@Dev` | `MERCHANT_ADMIN`, merchant “Mr Test Merchant” |
| Fake Rails tester | `tester_admin` | generated, in `.local/pgctl-local/secrets.env` (`FAKE_RAILS_ADMIN_PASSWORD`) | Fake Rails portal |

> **Password policy warning.** The supported CLIs (`core-rs admin create`, `core-rs admin dev-users`)
> enforce a 12–128 character password with lower/upper/digit. `1234@Dev` is 8 characters and was
> set directly as a bcrypt hash **only for this local test environment**. For any shared or
> production environment use a compliant password and rotate it after first login.

---

## 2. Architecture and topology planning

This is the part an implementation agent should read before touching a provided set of servers.
The goal is to place roles where they are safe, stable and fast — not merely where they fit.

### 2.1 Design principles

1. **Separate the money path from the public edge.** Only the three edge BFFs and nginx may face
   users; `core-rs` is an internal mTLS API and must never be published to the Internet.
2. **Separate the database from compute in production.** A single test box may co-locate
   everything; production must not put the only PostgreSQL primary on a public or edge host.
3. **Separate backups and the object vault from the database host.** A backup that lives on the
   same disk as the primary is not a backup.
4. **Separate planes.** Live and Sandbox are different databases and different core processes.
   A Sandbox row must never enter the Live database (the database fence enforces this).
5. **Separate roles.** The schema owner (`gw_core_user`) runs migrations and seeds only. The
   application (`pgw_app_login`) has the minimum DML privileges. Workers need their own runtime
   role in production (see §8.3 and §19).
6. **Separate trust domains.** Admin is LAN-only. Public portals are merchant/checkout. Fake
   Rails is development/test only.
7. **One private IP per host.** Certificate SANs, firewall sources, peer URLs and replication
   all derive from `hosts[].private_ip`; do not give a host two identities.
8. **One role set per host row.** Co-located services must use distinct ports. The planner uses
   the per-service configured ports on a multi-role host; `hosts[].service_port` is only for
   legacy single-service nodes.
9. **Everything is declarative.** The desired state lives in `pgctl.toml`; secrets live in the
   encrypted store; nothing is hand-edited on a running host.
10. **Measure, do not guess.** Use the benchmark suite (`scripts/run-benchmarks.sh`,
    `core-back`-era data replaced by `pgctl stress`/`pgctl lab`) before sizing a production fleet.

### 2.2 Deployment patterns

#### Pattern A — single host (development, test, demo, UAT)

This is the verified pattern in this guide. Everything is on loopback. It is fast to build and
easy to reset, but it has no HA and no isolation.

```text
┌──────────────────────────────────────────────────────────────┐
│ one machine (127.0.0.1)                                      │
│  PostgreSQL 18  + Redis  + core Live/Sandbox  + 3 edges      │
│  Fake Rails  + backup daemon  + object vault                 │
│  four Vite previews  + UAT Studio  + mail sink               │
└──────────────────────────────────────────────────────────────┘
```

Use it for: feature testing, UAT, demos, seeder validation, learning the system.
Do not use it for: customer traffic, real money, production data.

#### Pattern B — two hosts (small production, recommended minimum)

```text
┌─────────────────────────────┐      ┌──────────────────────────────┐
│ compute host (private)      │      │ data host (private)          │
│  core Live + core Sandbox   │─────▶│  PostgreSQL 18 primary       │
│  3 edges (mTLS to core)     │      │  PgBouncer                    │
│  nginx public/LAN vhosts    │      │  Redis/Valkey                 │
│  Fake Rails only if test    │      │  audit + log databases        │
└─────────────────────────────┘      │  object vault (optional)      │
                                     │  backup daemon (optional)     │
                                     └──────────────────────────────┘
```

For real production, prefer three hosts: compute, database, backup/vault. The two-host pattern
is a compromise for small installations; the backup and vault must still be copied off-host.

#### Pattern C — three hosts (safe small production)

```text
Internet/LAN
   │ 443
┌──▼──────────────┐      ┌────────────────────┐      ┌────────────────────┐
│ edge host       │─────▶│ core host          │─────▶│ database host      │
│ nginx + 3 edges │ mTLS │ core Live/Sandbox  │      │ PostgreSQL 18      │
│ admin LAN only  │      │ workers            │      │ PgBouncer          │
└─────────────────┘      └─────────┬──────────┘      │ audit/log DBs      │
                                   │                 │ Redis/Valkey       │
                                   │                 └────────────────────┘
                                   │
                     ┌─────────────▼─────────────┐
                     │ backup + vault host        │
                     │ pg-native backups          │
                     │ object-storage daemon      │
                     │ off-site mirror            │
                     └───────────────────────────┘
```

This is the smallest topology that satisfies “database, backup and vault are not on the same
machine as the public edge”. Add a monitoring host if the platform team requires it.

#### Pattern D — HA production (multi-host)

```text
                    DNS / L4 load balancer
                 ┌──────────┴──────────┐
           edge-1 (public)        edge-2 (public)
           nginx + 3 BFFs         nginx + 3 BFFs
                 │                     │
       ┌─────────┴─────────┐   ┌───────┴─────────┐
       core-1 (Live)       core-2 (Live)         (core-3 optional)
       workers             workers
       core-sandbox-1      core-sandbox-2
                 │                     │
                 └─────────┬───────────┘
                     PgBouncer pair (transaction + session alias)
                           │
              PostgreSQL primary + 1-2 synchronous/async replicas
              (Patroni/etcd for failover; pgctl db switchover/failover)
                           │
                 Redis Sentinel (3 nodes, quorum 2)
                 audit DB cluster (separate, append-only)
                 log DB cluster (separate, retention)
                 object vault (2 nodes or replicated storage)
                 backup host(s) + off-site S3/secondary SSH
                 monitoring host (Prometheus/Grafana/Alertmanager)
```

Rules for this pattern:

- Every core node is identical; edges list every core in `network.core_back_urls` and
  `network.sandbox_core_back_urls` (`https://` only).
- PgBouncer is mandatory in front of a multi-node PostgreSQL; use the transaction alias for the
  app and the `pgw_session` session alias for leader election.
- Patroni (or the operator’s HA layer) owns failover; `pgctl db switchover/failover` is the
  operator-facing command.
- Redis Sentinel protects session revocation/velocity state; do not use a single `allkeys-lru`
  cache for revocations.
- Object storage and backups must be reachable from every core/backup node over the private
  network and must not be exposed publicly.
- The admin edge stays LAN-only even in HA.

### 2.3 Role placement matrix

| Role | May co-locate with | Must not co-locate with | Notes |
| :--- | :--- | :--- | :--- |
| `core` (Live/Sandbox) | edges in dev only | public Internet, database-only host without capacity | CPU/network heavy; mTLS only |
| `admin` | merchant/checkout edges | public Internet | LAN-only, private IP |
| `merchant` | admin/checkout edges | — | public TLS via nginx |
| `checkout` | admin/merchant edges | — | public TLS via nginx; payer traffic |
| `fake-rails` | dev/test core | production | refused in production unless explicitly opted in |
| `pg-primary` | pgbouncer | public edge, backup, vault | private network only |
| `pg-replica` | pgbouncer | public edge | streaming replica |
| `pgbouncer` | pg-primary/replica | — | transaction + session aliases |
| `redis` | core host only in dev | public edge, database host without memory | private, AOF, password/TLS |
| `audit-db` | log-db on a dedicated cluster | core/edge | append-only, tamper evidence |
| `log-db` | audit-db | core/edge | retention/BRIN, can share a cluster |
| `backup` | object-storage in small setups | primary database host | separate disk/off-site |
| `object-storage` | backup in small setups | public edge | encrypted vault, mTLS |

**Anti-patterns to reject in review**

- One host row with `service_port = 5432` carrying every role, expecting every service to use
  5432. The planner now ignores the host port on multi-role hosts; verify the plan.
- Admin portal on a public vhost “because it is behind a login”.
- Fake Rails enabled in production without `FAKE_RAILS_ALLOW_IN_PRODUCTION=true` and a documented
  exception.
- Backup repository on the same filesystem as PGDATA.
- One database role for migrations, app, workers and backups.
- Sandbox and Live in the same database.
- Secrets in `pgctl.toml`, shell history, systemd `ExecStart`, or a Git-tracked file.

### 2.4 Network flows (production)

| Source | Destination | Port | Protocol | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| Internet | edge host | 443 | HTTPS | merchant/checkout portals and APIs |
| Admin LAN | edge host | 8443 | HTTPS | admin portal (never public) |
| Edge BFF | core node | 4000/4005 | HTTPS + mTLS | internal API (Live/Sandbox) |
| Core node | PgBouncer | 6432 | TLS | transaction pool + session alias |
| PgBouncer | PostgreSQL | 5432 | TLS | database |
| Core | Redis | 6379 | TLS (prod) | cache, velocity, revocations |
| Core | object vault | 4095 | HTTPS + mTLS | blobs |
| Core | backup daemon | 4090 | HTTPS + mTLS | backup control |
| Backup daemon | PostgreSQL | 5432 | TLS | base backup/replication |
| Backup daemon | object vault | 4095 | mTLS | object parity backup |
| Backup daemon | S3/off-site | 443 | HTTPS/SSH | mirror |
| Prometheus | all services | metrics bind | HTTP loopback/private | metrics |
| Core (dev/test) | Fake Rails | 4104 | HTTP | emulator only |

Firewall rules must be default-deny. `pgctl firewall plan|apply|verify` renders nftables from the
same document; review the plan before applying.

### 2.5 Planning checklist (answer these before choosing a topology)

1. How many hosts, and what are their private/public IPs and DNS names?
2. Is the database managed by the platform team or by this deployment (`database.mode`)?
3. What are the RPO and RTO? (They determine backup frequency, WAL archiving and off-site copies.)
4. What is the expected peak TPS and the number of concurrent payers?
5. Is HA required? If yes, what is the failover target (Patroni? cloud managed? DNS?).
6. Where may the admin portal be reached from (VPN, jump host, office LAN)?
7. Is there a public certificate (ACME or corporate CA) for merchant/checkout?
8. Where does the object vault live, and how is its KEK backed up?
9. Is there an existing PostgreSQL 18 cluster or must `pgctl` install one?
10. Which ports are free/mandated by the network team? (Defaults: 4000/4005/4090/4095/4101-4104/6432/5432/6379.)
11. Is Redis allowed, or must it be an external managed service?
12. Who receives alerts, and which monitoring stack is mandatory?
13. What is the patching window and the release cadence?
14. Are there data-residency or AML requirements that restrict backup/object locations?

Document the answers in the deployment ticket. The configuration choices below follow directly
from them.

---

## 3. Component catalog and ports

### 3.1 Services

| Service | Binary | Default port | TLS | Purpose |
| :--- | :--- | ---: | :--- | :--- |
| Live core | `core-rs` | 4000 | mTLS | API + workers, Live plane |
| Sandbox core | `core-rs` | 4005 | mTLS | API + workers, Sandbox plane |
| Admin edge | `admin-edge` | 4101 | HTTP in local, TLS at nginx in prod | admin BFF/SPA API |
| Merchant edge | `merchant-edge` | 4102 | same | merchant BFF |
| Checkout edge | `checkout-edge` | 4103 | same | payer BFF |
| Fake Rails | `fake-rails-rs` | 4104 | HTTP (dev/test) | emulator/tester portal API |
| Backup daemon | `backup-daemon-rs` | 4090 | mTLS | pg-native backups/drills |
| Object vault | `object-storage-daemon-rs` | 4095 | mTLS | encrypted shared blob store |
| PostgreSQL | `postgres` | 5432 | TLS (prod) | primary database |
| PgBouncer | `pgbouncer` | 6432 | TLS (prod) | connection pooler |
| Redis/Valkey | `valkey-server` | 6379 | TLS (prod) | cache/velocity/revocations |
| Audit DB | `postgres` | 5433/5434 | TLS | append-only audit |
| Log DB | `postgres` | 5435 | TLS | operational logs |
| nginx | `nginx` | 80/443/8443/8080/8081/8082/8444 | TLS where configured | public/LAN vhosts |
| Prometheus | `prometheus` | 9090 | private | metrics |
| Alertmanager | `alertmanager` | 9093 | private | alerts |
| Grafana | `grafana` | 3000 | private | dashboards |
| node_exporter | `node_exporter` | 9100 | private | host metrics |
| postgres_exporter | `postgres_exporter` | 9187 | private | DB metrics |
| redis_exporter | `redis_exporter` | 9121 | private | cache metrics |
| ClamAV `clamd` | `clamd` | 3310 loopback | local socket/TCP | KYB scan |

### 3.2 Ports used by the verified local deployment

| Port | Service |
| ---: | :--- |
| 5432 | PostgreSQL (Live + Sandbox + Audit + Log databases) |
| 6379 | Valkey/Redis |
| 4000 | Live core (mTLS) |
| 4005 | Sandbox core (mTLS) |
| 4090 | Backup daemon (mTLS) |
| 4095 | Object vault (mTLS) |
| 4101 | Admin edge |
| 4102 | Merchant edge |
| 4103 | Checkout edge |
| 4104 | Fake Rails |
| 5101 | Admin portal preview |
| 5102 | Merchant portal preview |
| 5103 | Checkout portal preview |
| 5104 | Fake Rails portal preview |
| 5299 | UAT Studio |
| 1025 | Mail sink SMTP |
| 1080 | Mail sink web inbox |

### 3.3 Runtime files and directories

| Path | Purpose |
| :--- | :--- |
| `deploy/deploy.env.local-test` | operator input (mode 600, git-ignored) |
| `.local/pgctl-local/pgctl.toml` | generated desired state (mode 600) |
| `.local/pgctl-local/secrets.env` | generated secret store (mode 600) |
| `.local/pgctl-local/uat.env` | UAT DB URLs/ports (mode 600) |
| `.local/pgctl-local/env/*.env` | rendered per-service environment (mode 600) |
| `.local/pgctl-local/logs/*.log` | service logs |
| `.local/pgctl-local/run.json` | `pgctl local` supervision manifest |
| `.local/pgctl-local/backup/repo` | encrypted pg-native repository |
| `.local/pgctl-local/backup/catalog.json` | backup catalog |
| `.local/pgctl-local/backup/wal_spool` | received WAL |
| `.local/pgctl-local/backup/staging` | catalog mirror staging |
| `.local/pgctl-local/backup/scratch` | restore-drill scratch clusters |
| `.local/pgctl-local/object-storage/{hot,cold,quarantine,tmp}` | vault |
| `.local/pgctl-local/uat-studio.sqlite` | UAT progress store |
| `.local/certs` | local mTLS PKI |
| `backend-rs/target/release` | compiled Rust binaries |

---

## 4. Host requirements and baseline

### 4.1 Supported platform

- Linux with systemd (verified: Garuda/Arch, kernel 6.x; Debian/Ubuntu is also supported by the
  provisioning plans).
- PostgreSQL **18** (18.6 verified). PostgreSQL is the only runtime database; MySQL/MariaDB is
  not supported.
- Rust toolchain 1.94+ (workspace `rust-toolchain.toml`), Bun 1.4+ for the portals/UAT.
- OpenSSL, `tar`, `zstd`, `psql`/`pg_dump`/`pg_basebackup`/`pg_verifybackup`/`pg_receivewal`.
- NTP/chrony (certificates, audit chain, deadlines and ledger checkpoints depend on a correct clock).
- A non-root service account (the local deployment uses `salem`; production should use a dedicated
  `pgapp`/`pgcore` account).

### 4.2 Minimum sizing (test)

| Resource | Minimum | Recommended |
| :--- | :--- | :--- |
| CPU | 4 vCPU | 8 vCPU |
| RAM | 8 GiB | 16-32 GiB |
| Disk | 40 GiB free | 100+ GiB NVMe |
| Swap | 2-4 GiB | 4-8 GiB |
| Network | 1 Gbps loopback/private | 10 Gbps private |

The verified box: 31 GiB RAM, PostgreSQL `shared_buffers` 1 GiB, `effective_cache_size` 3 GiB,
Redis `maxmemory` 2 GiB, 14.8k attempts / 62k journal lines, ~3 GB of deployment artifacts.

### 4.3 Production sizing rules of thumb

- **PostgreSQL**: `shared_buffers` ≈ 25% of host RAM (cap at 8-16 GiB unless measured), `effective_cache_size`
  ≈ 50-75%, `maintenance_work_mem` 1-2 GiB, `work_mem` 4-16 MiB, `max_connections` 200-500.
  Use NVMe; WAL and data on fast local disks; no network filesystem for PGDATA.
- **PgBouncer**: `sum(default_pool_size) <= max_connections - 20`; transaction pool for the app,
  a `session` alias for leader election. Do not use the transaction pool for session advisory
  locks.
- **Redis**: `maxmemory` 50-75% of host RAM; `volatile-ttl`; AOF `everysec`; TLS and ACLs in
  production; a dedicated instance (or Sentinel) for revocations/velocity.
- **Core**: CPU-bound. Benchmark the ledger path on the target hardware; the historical single-VM
  measurement was ~900 postings/s at 16-32 concurrent posters. Scale horizontally before
  vertically; shard hot accounts.
- **Backup**: repository ≈ 2-3× the compressed database size, plus WAL; keep one off-site copy.
- **Object vault**: capacity for KYB/recon/report blobs plus 7-day trash + GC grace; replicate or
  back up (the backup daemon performs object parity).
- **Audit/log DB**: audit growth is append-only; size for the retention period; separate disk is
  recommended.

### 4.4 OS baseline

```bash
# time
timedatectl set-ntp true

# limits for the service account (example)
# /etc/security/limits.d/pg.conf
# pgapp soft nofile 65536
# pgapp hard nofile 65536

# kernel/network (consult the platform team; examples)
sysctl -w vm.swappiness=10
sysctl -w net.core.somaxconn=4096
```

Do not disable `fsync` or `synchronous_commit` in production. The test suite intentionally
runs a throwaway cluster with relaxed durability; that is not a production setting.

---

## 5. Configuration model

### 5.1 Three files, three jobs

| File | Job | Contains secrets? |
| :--- | :--- | :--- |
| `deploy/deploy.env.local-test` (operator input) | human-readable deployment inputs, legacy import format | yes (mode 600) |
| `.local/pgctl-local/pgctl.toml` (generated) | declarative desired state; no literal secrets | no (only `secret:<name>` refs) |
| `.local/pgctl-local/secrets.env` (generated/encrypted) | secret values resolved by `pgctl` | yes (mode 600) |

The operator edits the env file. `pgctl config import` produces the TOML and extracts secrets.
Never hand-edit the generated TOML unless you are documenting a deliberate override; re-import
will overwrite it. Never commit either generated file or the secret store.

### 5.2 Generate/refresh the document

```bash
cd /home/salem/payment-gateway

backend-rs/target/release/pgctl config import \
  --env-file deploy/deploy.env.local-test \
  --out .local/pgctl-local/pgctl.toml \
  --secrets-out .local/pgctl-local/secrets.env

chmod 600 .local/pgctl-local/pgctl.toml .local/pgctl-local/secrets.env
backend-rs/target/release/pgctl config validate --file .local/pgctl-local/pgctl.toml
backend-rs/target/release/pgctl plan --file .local/pgctl-local/pgctl.toml
```

Expected: `config validate` → `"ok": true`; `plan` → 1 host, 16 services, the ports in §3.2,
0 errors. The import reports warnings for plain HTTP in development (merchant/checkout). That is
expected locally; production requires TLS.

If the secret-bearing `deploy/deploy.env.local-test` is absent (it is git-ignored), start from the
sanitized template and replace every `CHANGE_ME`:

```bash
cp scripts/local-deploy/deploy.env.example deploy/deploy.env.local-test
chmod 600 deploy/deploy.env.local-test
$EDITOR deploy/deploy.env.local-test
```

### 5.3 Environment reference (the keys used by the local deployment)

The file is grouped; every key below is consumed by the importer or passed through `[extra]`.

#### Global

| Key | Local value | Meaning |
| :--- | :--- | :--- |
| `DEPLOY_ENV` | `development` | enables test tooling; production refuses Fake Rails |
| `DEPLOY_MODE` | `fresh` | import hint; local `pgctl local up` ignores it |
| `DEPLOY_NAME` | `payment-gateway-local-test` | identity in logs/releases |
| `KEEP_RELEASES` | `3` | release retention |
| `ROLLING_BATCH_SIZE` | `1` | single-node batches |
| `ROTATE_MTLS_CERTS` | `false` | do not rotate on every run |
| `MTLS_VALIDITY_DAYS` | `825` | leaf lifetime |
| `MTLS_RENEW_WITHIN_DAYS` | `30` | renewal window |
| `LAN_ALLOWED_CIDRS` | loopback + RFC1918 | admin/LAN allowlist |
| `TRUSTED_PROXY_CIDRS` | loopback | trust `x-forwarded-*` only from the proxy |
| `CORS_ORIGINS` | portal origins | exact browser origins |

#### Hosts and tiers

| Key | Local value | Meaning |
| :--- | :--- | :--- |
| `CORE_NODES` | `core-1@127.0.0.1:22:127.0.0.1:4000` | node grammar `id@sshHost:sshPort:privateIp:servicePort` |
| `CORE_PORT` | `4000` | live core listener |
| `SANDBOX_ENABLED` | `true` | deploy the second core/database |
| `SANDBOX_DB_NAME` | `payment_gateway_monolith_sandbox` | must differ from live |
| `SANDBOX_CORE_PORT` | `4005` | sandbox listener |
| `SANDBOX_NODE` | `sandbox-1@...:4005` | sandbox host |
| `ADMIN_NODES` / `ADMIN_BACK_PORT` | `admin-1...:4101` | admin edge |
| `ADMIN_NGINX_LAN_PORT` | `8080` | LAN vhost (not used by Vite preview) |
| `ADMIN_SSL` / `ADMIN_DOMAIN` | `false` / `admin.pg.lan` | LAN posture |
| `ADMIN_SHOW_CHECKLISTS` / `ADMIN_SHOW_HELP_PANELS` | `true` | UI feature visibility |
| `MERCHANT_NODES` / `MERCHANT_BACK_PORT` | `merch-1...:4102` | merchant edge |
| `MERCHANT_HTTP_PORT` / `MERCHANT_HTTPS_PORT` / `MERCHANT_LAN_PORT` | `8082` / `8443` / `8085` | nginx vhosts |
| `MERCHANT_SSL` / `MERCHANT_SSL_MODE` / `MERCHANT_DOMAIN` | `false` / `self_signed` / `merchant.pg.lan` | local no-TLS |
| `CHECKOUT_NODES` / `CHECKOUT_BACK_PORT` | `chk-1...:4103` | checkout edge |
| `CHECKOUT_HTTP_PORT` / `CHECKOUT_HTTPS_PORT` / `CHECKOUT_LAN_PORT` | `8083` / `8444` / `8086` | nginx vhosts |
| `CHECKOUT_SSL` / `CHECKOUT_SSL_MODE` / `CHECKOUT_DOMAIN` | `false` / `self_signed` / `checkout.pg.lan` | local no-TLS |
| `FAKE_RAILS_NODE` / `FAKE_RAILS_BACK_PORT` | `fake-rails-1...:4104` | emulator |
| `FAKE_RAILS_NGINX_PORT` | `8447` | nginx vhost (optional) |
| `FAKE_RAILS_PUBLIC_BASE_URL` | `http://127.0.0.1:4104` | core → Fake Rails |
| `FAKE_RAILS_ALLOW_IN_PRODUCTION` | `true` | required even locally (production guard) |
| `IS_TEST_SERVER` | `true` | enables test tooling/markers |

#### Secrets and crypto

| Key | Meaning |
| :--- | :--- |
| `KMS_MASTER_KEY` | 64-hex Vault master key |
| `KMS_MASTER_KEY_ID` | key identifier (`v1`) |
| `STORAGE_SHARD_COUNT` | initial GL routing width (16; 1..256) |
| `KYB_SCANNER_MODE` | `eicar` local; `clamd` production |
| `KYB_RESCAN_DAYS` | re-scan window |
| `BASE_CURRENCY` / `GATEWAY_TIMEZONE` | `LYD` / `Africa/Tripoli` |

#### Database

| Key | Local value |
| :--- | :--- |
| `DB_MANAGE_VIA_SSH` | `false` |
| `PG_MANAGE_VIA_SSH` | `false` (external/local cluster, no TLS) |
| `PG_VERSION` | `18` |
| `PG_PRIMARY_NODE` | `pg-pri@127.0.0.1:22:127.0.0.1:5432` |
| `PG_DB_NAME` | `payment_gateway_monolith` |
| `PG_DB_USER` | `gw_core_user` (owner, migrations/seeds) |
| `PG_DB_PASSWORD` | generated |
| `PG_APP_USER` | `pgw_app_login` (runtime) |
| `PG_APP_PASSWORD` | generated |
| `PG_REPLICATION_USER` | `gw_replicator` |
| `PG_REPLICATION_PASSWORD` | generated |
| `PGBOUNCER_ENABLED` | `false` local; `true` production |
| `PGBOUNCER_PORT` | `6432` |
| `PG_RAM_GB` / `PG_IO_METHOD` | `8` / `worker` |

#### Redis

| Key | Local value |
| :--- | :--- |
| `REDIS_MANAGE_VIA_SSH` | `false` |
| `REDIS_NODES` | `redis-1@127.0.0.1:22:127.0.0.1:6379` |
| `REDIS_PASSWORD` | generated |
| `REDIS_MAXMEMORY` | `2gb` |

#### Audit and log databases

| Key | Local value |
| :--- | :--- |
| `AUDIT_DB_MANAGE_VIA_SSH` | `false` |
| `AUDIT_DB_NODE` | `audit-db@127.0.0.1:22:127.0.0.1:5432` |
| `AUDIT_DB_NAME` / `AUDIT_DB_USER` | `pg_audit_db` / `gw_audit_user` |
| `AUDIT_DB_PASSWORD` | generated |
| `LOG_DB_*` | `pg_logs_db` / `gw_logs_user` / generated |
| `LOG_RETENTION_MONTHS` | `6` |

#### Backup

| Key | Local value |
| :--- | :--- |
| `BACKUP_ENABLED` | `true` |
| `BACKUP_NODE` | `backup-1@...:4090` |
| `BACKUP_ENGINE_MODE` | `pg-native` |
| `BACKUP_COMPRESSION` | `zstd` |
| `BACKUP_ENCRYPTION_KEY_HEX` | generated 64-hex |
| `BACKUP_ALLOW_INSECURE_HTTP` | `false` (mTLS) |
| `BACKUP_FULL_CRON` / `BACKUP_DELTA_CRON` / `BACKUP_DRILL_CRON` | `0 2 * * 0` / `0 2 * * 1-6` / `0 4 * * 0` |
| `BACKUP_RETENTION_FULL_COUNT` / `BACKUP_RETENTION_WAL_DAYS` | `3` / `7` |
| `BACKUP_SCRATCH_PORT` / `BACKUP_SCRATCH_AUDIT_PORT` | `56432` / `56433` |
| `BACKUP_SCHEDULER_ENABLED` | `true` |

#### Object vault

| Key | Local value |
| :--- | :--- |
| `OBJECT_STORAGE_ENABLED` | `true` |
| `OBJECT_STORAGE_MANAGE_VIA_SSH` | `true` |
| `OBJECT_STORAGE_NODE` | `obj-1@...:4095` |
| `OBJECT_STORAGE_ALLOW_INSECURE_HTTP` | `false` (mTLS) |
| `OBJECT_STORAGE_KEK_KEYRING` | generated `v1:<64-hex>` |
| `OBJECT_STORAGE_ACTIVE_KEK_VERSION` | `1` |

#### Communication

| Key | Local value |
| :--- | :--- |
| `COMMUNICATION_BOOTSTRAP_ENABLED` | `true` |
| `COMMUNICATION_EMAIL_ENABLED` | `true` |
| `SMTP_HOST` / `SMTP_PORT` / `SMTP_SECURITY` | `127.0.0.1` / `1025` / `NONE` |
| `SMTP_FROM_EMAIL` / `SMTP_FROM_NAME` | `no-reply@pg.local` / `Payment Gateway Test` |
| `SMTP_ALLOW_INSECURE` | `true` (local only) |
| `COMMUNICATION_SMS_ENABLED` / `GOOGLE_AUTH_ENABLED` | `false` |
| `PLATFORM_ALERT_EMAIL` | `ops@pg.local` |

#### Seed

| Key | Local value |
| :--- | :--- |
| `RUN_PRISMA_SEED` | `true` (base seed) |
| `RUN_SYNTHETIC_HISTORY_SEED` | `true` |
| `SEED_FAKE_RAILS_BLUEPRINTS` | `true` |
| `SYNTHETIC_SEED_PROFILE` | `COMPACT` |
| `SYNTHETIC_SEED_KEY` | `pg-local-compact-2026` |
| `SYNTHETIC_YEARS_SPAN` | `3.5` |

### 5.4 Production `pgctl.toml` concept

The generated document has these tables (see `backend-rs/pgctl.dev.toml.example` and
`project-design/parts/07-deploy/00-topology-and-config.md`):

```toml
version = 1

[deployment]
name = "payment-gateway"
environment = "production"
mode = "auto"
keep_releases = 5
rolling_batch_size = 1

[[hosts]]
name = "core-1"
address = "10.0.0.11"
private_ip = "10.0.0.11"
ssh_user = "pgdeploy"
roles = ["core"]

[[hosts]]
name = "db-1"
address = "10.0.0.21"
private_ip = "10.0.0.21"
ssh_user = "pgdeploy"
roles = ["pg-primary", "pgbouncer", "redis"]

[services.core]
enabled = true
port = 4000
sandbox_port = 4005
kms_master_key = "secret:kms_master_key"

[services.edges]
enabled = true
[services.edges.admin]
port = 4101
nginx_port = 8443
ssl = true
[services.edges.merchant]
port = 4102
public_host = "merchant.example.com"
[services.edges.checkout]
port = 4103
public_host = "checkout.example.com"

[services.fake_rails]
enabled = false   # production

[services.backup]
enabled = true
port = 4090

[services.object_storage]
enabled = true
port = 4095

[database]
mode = "managed"          # or external
host = "10.0.0.21"
port = 5432
name = "payment_gateway_monolith"
owner_role = "gw_core_user"
app_role = "pgw_app_login"
replication_role = "gw_replicator"
owner_password = "secret:pg_db_password"
app_password = "secret:pg_app_password"
replication_password = "secret:pg_replication_password"
pgbouncer = true
pgbouncer_port = 6432
tls = true

[audit_database]
manage_via_ssh = true
name = "pg_audit_db"
user = "gw_audit_user"
password = "secret:audit_db_password"

[log_database]
manage_via_ssh = true
name = "pg_logs_db"
user = "gw_logs_user"
password = "secret:log_db_password"

[redis]
enabled = true
host = "10.0.0.21"
port = 6379
tls = true
password = "secret:redis_password"

[object_storage]
kek = "secret:object_storage_kek_keyring"
active_kek_version = 1
allow_insecure_http = false

[backup]
engine = "pg-native"
allow_insecure_http = false
encryption_key = "secret:backup_encryption_key_hex"

[sandbox]
enabled = true
db_name = "payment_gateway_monolith_sandbox"

[seed]
profile = "compact"
run_base = true
run_synthetic = false
```

Do not copy this verbatim; run `pgctl config import` and `pgctl config validate` on the real
document. The model is strict: unknown keys, literal secrets, bad node grammar and port
collisions fail before any SSH connection.

---

## 6. PKI and mTLS

### 6.1 Certificate catalogue (local `pgctl pki dev`)

| File | CN | Use |
| :--- | :--- | :--- |
| `internal-ca.crt` | `Payment Gateway Internal CA` | trust anchor |
| `ca-chain.crt` | root + intermediate | production clients |
| `core-back.crt/.key` | `core-back` (local) / `core-back.internal` (prod) | core server + client |
| `admin-back-client.crt/.key` | `admin-back` | admin edge → core |
| `merchant-back-client.crt/.key` | `merchant-back` | merchant edge → core |
| `checkout-back-client.crt/.key` | `checkout-back` | checkout edge → core |
| `backup-daemon.crt/.key` | `backup-daemon` | backup server |
| `backup-client.crt/.key` | `backup-client` | core/CLI → backup |
| `wal-archive-client.crt/.key` | `wal-archive-client` | PostgreSQL archive_command |
| `object-storage-daemon.crt/.key` | `object-storage-daemon` | vault server |
| `object-storage-client.crt/.key` | `object-storage-client` | core/backup → vault |
| `redis-local.crt/.key` | `redis-local` | Redis TLS (production) |
| `postgres-local.crt/.key` | `postgres-local` | PostgreSQL TLS (production) |
| `pgbouncer-local.crt/.key` | `pgbouncer-local` | PgBouncer TLS |
| `pg-client.crt/.key` | `pg-client` | DB clients |
| `audit-db-client`, `log-db-client` | … | audit/log clients |
| `fake-rails.crt/.key`, `fake-rails-client` | … | Fake Rails (dev/test) |

### 6.2 Local

```bash
backend-rs/target/release/pgctl pki dev --dir .local/certs
backend-rs/target/release/pgctl pki inventory --dir .local/certs
```

`pki dev` is repo-checkout only and re-running does not rotate the CA.

### 6.3 Production

```bash
pgctl pki init --file pgctl.toml
pgctl pki issue --file pgctl.toml
pgctl pki verify --file pgctl.toml
pgctl pki renew --file pgctl.toml --within-days 30
pgctl pki revoke --file pgctl.toml --serial <serial>
pgctl pki inventory --file pgctl.toml
```

- Issue per-host leaves; never copy one host’s key to another.
- PostgreSQL `pg_hba.conf` uses `hostssl` and `clientcert=verify-ca`/`verify-full`; the client URL
  must carry `sslrootcert`/`sslcert`/`sslkey`.
- The object vault and backup daemon reject unknown client CN/SANs.
- Renew inside the window; a deploy can re-issue leaves with the same CA.
- Keep the CA private key offline or in an HSM/vault; the local `pki dev` CA is not production.

### 6.4 Public TLS

- `tls.mode = "certbot"`: one SAN certificate covering merchant/checkout public hosts; a systemd
  timer renews it and `nginx -t` runs before reload.
- `tls.mode = "custom"`: operator-supplied certificate/key paths.
- `tls.mode = "self-signed"`: development/LAN only; refused for production public vhosts.
- Admin is LAN-only and may use the internal CA or a self-signed certificate; never expose it
  publicly.

---

## 7. Storage provisioning

The verified local deployment uses an operator-managed PostgreSQL/Redis on loopback. Production
should use `pgctl provision apply` so the storage tiers match the plan. Below are both paths.

### 7.1 Local (verified)

PostgreSQL cluster (created manually once; systemd unit `postgresql-local.service`):

```bash
sudo -u postgres initdb -D /var/lib/postgresql/18/main \
  --auth-local=trust --auth-host=scram-sha-256 --encoding=UTF8 --locale=C.utf8
# postgresql.conf: listen_addresses='127.0.0.1', port=5432, shared_buffers=1GB,
# effective_cache_size=3GB, timezone='UTC', password_encryption=scram-sha-256, ssl=off
# pg_hba.conf: local trust, host 127.0.0.1/32 scram-sha-256, replication gw_replicator
```

Roles/databases:

```sql
CREATE ROLE gw_core_user LOGIN SUPERUSER PASSWORD '…';   -- owner/migrations/seeds
CREATE ROLE pgw_app_login LOGIN PASSWORD '…';            -- runtime
CREATE ROLE gw_replicator LOGIN REPLICATION PASSWORD '…';
CREATE ROLE gw_audit_user LOGIN PASSWORD '…';
CREATE ROLE gw_logs_user LOGIN PASSWORD '…';

CREATE DATABASE payment_gateway_monolith OWNER gw_core_user;
CREATE DATABASE payment_gateway_monolith_sandbox OWNER gw_core_user;
CREATE DATABASE pg_audit_db OWNER gw_audit_user;
CREATE DATABASE pg_logs_db OWNER gw_logs_user;

ALTER DATABASE payment_gateway_monolith SET app.execution_plane='LIVE';
ALTER DATABASE payment_gateway_monolith SET app.allow_fake_rails='true';
ALTER DATABASE payment_gateway_monolith_sandbox SET app.execution_plane='SANDBOX';
ALTER DATABASE payment_gateway_monolith_sandbox SET app.allow_fake_rails='true';
ALTER DATABASE payment_gateway_monolith SET timezone='UTC';
ALTER DATABASE payment_gateway_monolith_sandbox SET timezone='UTC';
GRANT CONNECT ON DATABASE payment_gateway_monolith TO pgw_app_login;
GRANT CONNECT ON DATABASE payment_gateway_monolith_sandbox TO pgw_app_login;
```

After migrations, grant the app membership with inheritance:

```sql
GRANT pgw_app TO pgw_app_login WITH INHERIT TRUE;
```

> The local test also grants `pgw_worker_rt` to the app login and sets `BYPASSRLS` on
> `pgw_app_login` because the in-process workers share the HTTP pool. Production must use a
> separate worker role/pool (see §8.3), not this shortcut.

Redis/Valkey (local):

```conf
bind 127.0.0.1
protected-mode yes
port 6379
requirepass <generated>
appendonly yes
appendfsync everysec
maxmemory 2gb
maxmemory-policy volatile-ttl
dir /var/lib/valkey
```

### 7.2 Production with `pgctl provision`

`pgctl provision plan` is pure; `apply` executes with `--execute` semantics, resolving
`secret:<name>` from the store and sudo from `PGCTL_SUDO_PASSWORD`.

```bash
pgctl provision plan  --file pgctl.toml --target postgres --mode fresh
pgctl provision apply --file pgctl.toml --target postgres --mode fresh \
  --secrets .local/secrets.env --sudo-password-env PGCTL_SUDO_PASSWORD
```

Targets:

| Target | What it provisions |
| :--- | :--- |
| `postgres` | PGDG PostgreSQL 18, data checksums, tuning, internal-CA TLS, hostssl-only HBA, owner/runtime/replication roles, main + sandbox databases, replication slots, base backup, partition cron, checks |
| `pgbouncer` | transaction alias, `pgw_session` session alias (and sandbox aliases), SCRAM userlist, client/server TLS, pool budget, systemd unit, login probes |
| `redis` | TLS-only listener, ACL users `core`/`worker`/`backup`, AOF, `volatile-ttl`, unit, firewall, PING/ACL checks (optional Sentinel) |
| `audit-log` | audit DDL (hash chain, immutability trigger), partitioned log DDL, owner/writer roles, grants, shared-cluster guard, writer-cannot-UPDATE assertions |
| `clamav` | loopback-only `clamd`, signature update, `StreamMaxLength` > 25 MB, `zPING` check |
| `object-storage` | vault daemon, TLS/mTLS, allowed client CNs, systemd unit, health |
| `minio` | managed S3 for backup replication |
| `backup-daemon` | pg-native/Barman/WAL-G daemon, mTLS, catalog, schedules, scratch ports, repository |
| `nginx` | public/LAN vhosts, TLS, upstreams, rate/real-IP snippets |
| `observability` | Prometheus/Alertmanager/Grafana/exporters (if the stack is chosen) |

Caveats (see §19): remote host `config.env` rendering is not yet part of the service installer;
`pgctl provision plan --target all` is plan-only; `pgctl deploy --execute` is a local systemd
handoff, not a remote uploader. Use the plan/apply output and the release pipeline in §11 for a
real multi-host rollout, and verify every service’s environment file on the host.

### 7.3 Storage safety rules

- PGDATA and the backup repository must not share a filesystem.
- The object vault is not a backup; it is production data. Back it up with the daemon’s
  object-storage parity target and keep the KEK escrow.
- WAL archiving and `pg_basebackup` must run as a low-privilege replication user.
- Audit/log databases are append-only; grant only INSERT/SELECT to writers and keep UPDATE/DELETE
  revoked.
- Use `zstd` for backups; validate repository checksums.
- Test a restore drill before trusting the backup.

---

## 8. Database, roles and migrations

### 8.1 Databases

| Database | Owner | Runtime role | Purpose |
| :--- | :--- | :--- | :--- |
| `payment_gateway_monolith` | `gw_core_user` | `pgw_app_login` | Live plane |
| `payment_gateway_monolith_sandbox` | `gw_core_user` | `pgw_app_login` | Sandbox plane |
| `pg_audit_db` | `gw_audit_user` | `gw_audit_user` | tamper-evident audit |
| `pg_logs_db` | `gw_logs_user` | `gw_logs_user` | operational logs |

The execution plane is stored per database (`system_execution_plane`) and enforced by triggers
on `payment_links`, `payment_attempts` and `access_tokens`. A SANDBOX row can never enter LIVE;
a LIVE row can never enter SANDBOX. Do not disable `app.plane_fence_strict` outside a throwaway
test cluster.

### 8.2 Roles

| Role | Attributes | Use |
| :--- | :--- | :--- |
| `gw_core_user` | LOGIN, SUPERUSER (local only) | migrations, seeds, owner |
| `pgw_app_login` | LOGIN, member `pgw_app` (and `pgw_worker_rt` locally) | core HTTP/workers |
| `pgw_app` | NOLOGIN | DML grants (created by migrations) |
| `pgw_core_rt`, `pgw_merchant_rt`, `pgw_worker_rt`, `pgw_report_ro` | NOLOGIN runtime roles; worker/core BYPASSRLS | least privilege/RLS |
| `gw_replicator` | LOGIN REPLICATION | streaming/base backups |
| `gw_audit_user` / `gw_logs_user` | LOGIN | audit/log DBs |

Production: `gw_core_user` must not be a superuser; create it with CREATEROLE only if the
migration requires it, or pre-create the runtime roles as a DBA and run migrations as the owner.
The app login must be a member of `pgw_app` with `INHERIT TRUE`; the worker pool should use a
separate login that is a member of `pgw_worker_rt` (or a dedicated worker database URL) so RLS is
not bypassed for HTTP requests.

### 8.3 Migrations (order matters)

```bash
CORE=backend-rs/target/release/core-rs
URL="postgresql://gw_core_user:…@127.0.0.1:5432/payment_gateway_monolith"
SANDBOX_URL="postgresql://gw_core_user:…@127.0.0.1:5432/payment_gateway_monolith_sandbox"
AUDIT_URL="postgresql://gw_audit_user:…@127.0.0.1:5432/pg_audit_db"
LOG_URL="postgresql://gw_logs_user:…@127.0.0.1:5432/pg_logs_db"

DATABASE_URL="$URL"         $CORE migrate deploy
DATABASE_URL="$SANDBOX_URL" $CORE migrate deploy
AUDIT_DATABASE_URL="$AUDIT_URL" $CORE migrate audit deploy
LOG_DATABASE_URL="$LOG_URL"     $CORE migrate log deploy
DATABASE_URL="$URL" $CORE migrate status
```

Expected: schema version **48**, 59 core migrations, 3 audit migrations, 2 log migrations.

- Migrations are forward-only. There is no automatic down migration.
- The deploy engine never rolls back a migration automatically (N-1 rule). Take a backup before a
  schema change and keep the previous release binary.
- `migrate lint` rejects unsafe DDL; run it before adding a migration.
- `migrate audit`/`migrate log` need the `deploy` subcommand.
- A sandbox database must be stamped `SANDBOX` before its migration inserts the plane row.
- The Live database may be stamped `app.allow_fake_rails='true'` only in development/test.

### 8.4 Schema/version checks

```bash
DATABASE_URL="$URL" $CORE migrate status
$CORE schema check-sql-objects --strict
$CORE schema version
$CORE routes check
```

---

## 9. Seeding and test data

### 9.1 Seeders

| Command | What it writes | Notes |
| :--- | :--- | :--- |
| `core-rs seed base` | 20 platform settings, GL accounts, admin baselines, chrome specs, notification templates, commission profile, 13 gateways/rails/routes, 26 credential sets, reporting rules, rail help | idempotent |
| `core-rs seed fake-rails` | Fake Rails environment, widgets, webhook channels, credential sets; points gateways at Fake Rails | requires `FAKE_RAILS_SEEDER_TOKEN`, allowed hosts |
| `core-rs seed synthetic` | multi-year operational history (merchants, users, links, attempts, ledger, reconciliation, disputes, cashouts, AML, cases, audit, notifications) | requires Fake Rails for the sync layer |

Profiles: `COMPACT` (fast, ~15k attempts), `STANDARD`, `STRESS`. The local deployment uses
`COMPACT`.

### 9.2 Required environment for the seeders

The seeders load the full core configuration, so set the same TLS/DB/plane variables as the core:

```bash
export DATABASE_URL="postgresql://gw_core_user:…@127.0.0.1:5432/payment_gateway_monolith"
export KMS_MASTER_KEY="…" EXECUTION_PLANE=LIVE
export MTLS_CA_CERT_PATH=$PWD/.local/certs/internal-ca.crt
export MTLS_SERVER_CERT_PATH=$PWD/.local/certs/core-back.crt
export MTLS_SERVER_KEY_PATH=$PWD/.local/certs/core-back.key
export STORAGE_SHARD_COUNT=16 BASE_CURRENCY=LYD GATEWAY_TIMEZONE=Africa/Tripoli
export KYB_SCANNER_MODE=eicar IS_TEST_SERVER=true
export FAKE_RAILS_ENABLED=true FAKE_RAILS_ALLOW_IN_PRODUCTION=true
export FAKE_RAILS_SEEDER_TOKEN="…"
export FAKE_RAILS_PUBLIC_BASE_URL=http://127.0.0.1:4104
export FAKE_RAILS_BROWSER_BASE_URL=http://127.0.0.1:4104
export FAKE_RAILS_ALLOWED_HOSTS=127.0.0.1,localhost
export PLANE_FENCE_ALLOW_FAKE_RAILS_ON_LIVE=true
# object storage (required if the seed stages blobs through the vault)
export OBJECT_STORAGE_DAEMON_URL=https://127.0.0.1:4095
export OBJECT_STORAGE_ALLOW_INSECURE_HTTP=false
export OBJECT_STORAGE_TLS_CA_PATH=$PWD/.local/certs/internal-ca.crt
export OBJECT_STORAGE_TLS_CLIENT_CERT_PATH=$PWD/.local/certs/object-storage-client.crt
export OBJECT_STORAGE_TLS_CLIENT_KEY_PATH=$PWD/.local/certs/object-storage-client.key
export OBJECT_STORAGE_KEK_KEYRING="v1:…" OBJECT_STORAGE_ACTIVE_KEK_VERSION=1
```

Run order:

```bash
$CORE seed base
$CORE seed fake-rails
# ensure Fake Rails is listening on 4104 and the object vault on 4095
$CORE seed synthetic --profile COMPACT --seed-key pg-local-compact-2026 --years-span 3.5
```

If the object-storage variables are omitted, the seeder falls back to a local dev vault
(`/tmp/pg-object-storage-dev`) and the backup’s object parity/drill will fail because the blobs
are sealed with a different KEK. Always pass the daemon URL/certs/KEK so blobs land in the real
vault.

### 9.3 Idempotency and reset

- The synthetic seeder records a completion marker for its `--seed-key`. Re-running the same key
  is a no-op. A different key against a populated database collides on unique keys; use a reset.
- `--reset-marker` deletes the marker and runs again.
- `--dry-run` builds and validates the graph without writing.
- `--skip-fake-rails-sync` skips layer 5 (Fake Rails handshake/sync).
- The writer now inserts `journal_lines` in one transaction so the deferred balance trigger sees
  every line of each entry; do not reintroduce per-chunk commits.

### 9.4 Reset (local test only)

```bash
# stop the stack first
sudo systemctl stop pg-local-stack
sudo -u postgres psql -d postgres -c "DROP DATABASE IF EXISTS payment_gateway_monolith WITH (FORCE);"
sudo -u postgres psql -d postgres -c "CREATE DATABASE payment_gateway_monolith OWNER gw_core_user;"
sudo -u postgres psql -d postgres -c "ALTER DATABASE payment_gateway_monolith SET app.execution_plane='LIVE';"
sudo -u postgres psql -d postgres -c "ALTER DATABASE payment_gateway_monolith SET app.allow_fake_rails='true';"
sudo -u postgres psql -d postgres -c "GRANT CONNECT ON DATABASE payment_gateway_monolith TO pgw_app_login;"
# migrate + base + fake-rails + dev users + synthetic (see §8.3, §9.2, §10)
sudo systemctl start pg-local-stack
```

Never reset a production database this way. Production schema changes go through the release
pipeline and a reviewed migration; data corrections go through approved adjustments.

---

## 10. Users and access

### 10.1 Test users in this deployment

| Email | Role | Authorities | MFA |
| :--- | :--- | :--- | :--- |
| `admin@pg.dev` | `COMPLIANCE` | all admin authorities (maker + checker) | off |
| `checker@pg.dev` | `MLRO` | all admin authorities (maker + checker) | off |
| `mr@pg.dev` | `MERCHANT_ADMIN` | merchant authorities, merchant “Mr Test Merchant” | off |

Password for all three: `1234@Dev` (see the warning in §1.3).

The merchant user is unscoped (`app_scope_ids = []`) so the Sandbox Studio/merchant portal can
see every application of that merchant. In production, scope merchant users to their applications.

### 10.2 Supported commands

```bash
# staff administrator (password policy: 12–128 chars, lower/upper/digit)
ADMIN_EMAIL=ops@example.com ADMIN_PHONE=+218... ADMIN_PASSWORD='…' \
  core-rs admin create

# local maker/checker/merchant trio (defaults dev-admin@…, dev-checker@…, dev-merchant@…)
DEV_PASSWORD='…' DEV_ADMIN_EMAIL=… DEV_CHECKER_EMAIL=… DEV_MERCHANT_EMAIL=… \
  core-rs admin dev-users
```

`admin create` and `admin dev-users` refuse production unless `--allow-production` /
`DEV_USERS_ALLOW_PRODUCTION=true` is set. Rotate the password after first login.

### 10.3 The `1234@Dev` exception

The local test users were created with a compliant temporary password through the CLI, then their
`password_hash` was replaced with a bcrypt (cost 12) hash of `1234@Dev` directly:

```bash
HASH=$(mkpasswd -m bcrypt -R 12 '1234@Dev')
psql "$DATABASE_URL" -v hash="$HASH" <<'SQL'
UPDATE users SET password_hash = :'hash', status='ACTIVE'::"UserStatus",
  mfa_required=false, mfa_secret_ciphertext=NULL, updated_at=now()
 WHERE email IN ('admin@pg.dev','checker@pg.dev','mr@pg.dev');
SQL
```

This bypasses the application password policy and is **not** a supported production procedure.
Use it only on an isolated test box.

---

## 11. Running the stack

### 11.1 Systemd units (verified local)

| Unit | What it runs |
| :--- | :--- |
| `postgresql-local.service` | PostgreSQL 18 cluster |
| `valkey.service` | Redis/Valkey |
| `pg-local-mail-sink.service` | SMTP/inbox sink |
| `pg-local-stack.service` | `pgctl local up --profile full` (8 Rust services) |
| `pg-local-admin-front.service` | admin Vite preview :5101 |
| `pg-local-merchant-front.service` | merchant Vite preview :5102 |
| `pg-local-checkout-front.service` | checkout Vite preview :5103 |
| `pg-local-fake-rails-front.service` | Fake Rails Vite preview :5104 |
| `pg-local-uat-studio.service` | UAT Studio :5299 |

The unit templates are committed under `scripts/local-deploy/systemd/`; the repository-relative paths,
service user, Bun and Python are substituted by:

```bash
sudo ./scripts/local-deploy/install-units.sh --start
```

It also writes `.local/pgctl-local/uat.env` from `scripts/local-deploy/uat.env.example` if it is missing
(edit the database passwords in that file before starting UAT). For a different checkout path,
the installer uses the directory it is run from; no unit file should be hand-edited.

Start/stop/restart:

```bash
sudo systemctl start  postgresql-local valkey
sudo systemctl start  pg-local-mail-sink pg-local-stack
sudo systemctl start  pg-local-admin-front pg-local-merchant-front \
                      pg-local-checkout-front pg-local-fake-rails-front pg-local-uat-studio

sudo systemctl stop   pg-local-uat-studio pg-local-admin-front pg-local-merchant-front \
                      pg-local-checkout-front pg-local-fake-rails-front pg-local-stack \
                      pg-local-mail-sink

sudo systemctl restart pg-local-stack          # backend only
sudo systemctl restart pg-local-admin-front    # one portal
```

Status/logs:

```bash
systemctl status pg-local-stack --no-pager
journalctl -u pg-local-stack -f
journalctl -u pg-local-uat-studio -f
tail -f .local/pgctl-local/logs/pg-core-back.log
tail -f .local/pgctl-local/logs/pg-backup-daemon.log
```

### 11.2 Direct `pgctl local` use (without systemd)

```bash
cd /home/salem/payment-gateway
PGCTL_SECRETS_FILE=$PWD/.local/pgctl-local/secrets.env \
PGCTL_LOCAL_STATE_DIR=$PWD/.local/pgctl-local \
  backend-rs/target/release/pgctl --config .local/pgctl-local/pgctl.toml local up --profile full

# in another terminal
PGCTL_LOCAL_STATE_DIR=$PWD/.local/pgctl-local \
  backend-rs/target/release/pgctl --config .local/pgctl-local/pgctl.toml local status
PGCTL_LOCAL_STATE_DIR=$PWD/.local/pgctl-local \
  backend-rs/target/release/pgctl --config .local/pgctl-local/pgctl.toml local smoke

PGCTL_LOCAL_STATE_DIR=$PWD/.local/pgctl-local \
  backend-rs/target/release/pgctl --config .local/pgctl-local/pgctl.toml local down
```

`local up` never kills an unknown listener; it refuses a busy port. `local down` stops only the
processes it started (recorded in `run.json`, verified by command line).

### 11.3 Production release flow (summary)

1. `pgctl config validate` + `pgctl plan`.
2. `pgctl pki init/issue/verify`.
3. `pgctl provision apply` for storage/vault/backup/nginx/observability.
4. `core-rs migrate deploy`, `migrate audit deploy`, `migrate log deploy`.
5. `core-rs seed base` (+ `seed fake-rails` only in test).
6. Build and distribute. The default strategy builds on the operator machine and copies the
   artifacts, so the deployment host needs no Rust toolchain:

   ```bash
   PGCTL_SUDO_PASSWORD='…' pgctl deploy --file pgctl.toml \
     --strategy local-build --with-portals --with-uat --execute
   ```

   `--strategy remote-build` uploads `backend-rs/` and compiles on the target instead. Both
   strategies install into `<remote-dir>/backend-rs/target/release` and `share/db` and restart
   the `--stack-unit` (default `pg-local-stack`). Without `--execute` they print the plan.
   For the per-service systemd release layout use `pgctl release build`, distribute/unpack under
   `/opt/pg/releases/<release-id>`, `pgctl service install <service> --execute`, then
   `pgctl deploy --archive … --execute` for the local handoff.
7. `pgctl release sign` / `verify` when using the archive path.
8. `pgctl firewall apply --execute` + `verify`.
9. Health checks, `pgctl watch`, then gradually shift traffic.
10. Keep the previous release; `pgctl rollback` switches back. Migrations are not rolled back.

### 11.4 Rebuilding after a code change

```bash
cd /home/salem/payment-gateway/backend-rs
cargo build --release --workspace

# backend
sudo systemctl restart pg-local-stack

# portals (rebuild the affected one, then restart its unit)
cd ../admin-front && bun run build && sudo systemctl restart pg-local-admin-front
# merchant-front, checkout-front, fake-rails-front: same pattern

# UAT
cd ../uat-studio && bun run build && sudo systemctl restart pg-local-uat-studio
```

`pg-local-stack` starts the binaries from `backend-rs/target/release`; rebuilding without
restarting leaves the old process running.

---

## 12. Portals, Mail sink and UAT Studio

### 12.1 Portal builds

Each portal is a Vue 3.6 Vapor SPA consumed through the `@pg/ui` alias. Build and preview:

```bash
cd admin-front && bun install --frozen-lockfile && bun run build
# repeat for merchant-front, checkout-front, fake-rails-front
```

The preview server proxies `/api` to its edge:

| Portal | Preview | API target |
| :--- | :--- | :--- |
| Admin | 5101 | 4101 |
| Merchant | 5102 | 4102 |
| Checkout | 5103 | 4103 |
| Fake Rails | 5104 | 4104 (`/portal-api`, `/rails`, `/sdk`) |

In production, nginx serves `dist/` and proxies `/api` to the edge; do not expose the Vite preview
server publicly.

### 12.2 Admin + merchant sign-in

```bash
# admin (identifier, not email)
curl -sS -X POST http://127.0.0.1:4101/api/v1/admin/auth/login \
  -H 'content-type: application/json' \
  -d '{"identifier":"admin@pg.dev","password":"1234@Dev"}'

# merchant
curl -sS -X POST http://127.0.0.1:4102/api/v1/merchant/auth/login \
  -H 'content-type: application/json' \
  -d '{"identifier":"mr@pg.dev","password":"1234@Dev"}'
```

Merchant sign-in stays disabled until the email channel is configured
(`AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED`). The local deployment enables the mail sink and
`communication.email`, so the login above returns 200. In production, configure real SMTP in
Platform Settings → Communication.

### 12.3 Mail sink

```bash
sudo systemctl status pg-local-mail-sink
curl http://127.0.0.1:1080/            # HTML inbox
curl http://127.0.0.1:1080/email       # JSON messages
curl http://127.0.0.1:1080/health
```

It accepts SMTP on `127.0.0.1:1025` and stores messages in memory. It is a Maildev-compatible
development tool, not a production MTA.

### 12.4 UAT Studio

Build/start:

```bash
cd uat-studio
bun run build
sudo systemctl restart pg-local-uat-studio
```

URL: `http://127.0.0.1:5299`.
Environment (`/home/salem/payment-gateway/.local/pgctl-local/uat.env`):

```env
DATABASE_URL=postgresql://gw_core_user:…@127.0.0.1:5432/payment_gateway_monolith
UAT_SANDBOX_DATABASE_URL=postgresql://gw_core_user:…@127.0.0.1:5432/payment_gateway_monolith_sandbox
UAT_PORT=5299
UAT_HOST=127.0.0.1
UAT_DB_PATH=/home/salem/payment-gateway/.local/pgctl-local/uat-studio.sqlite
```

What it provides: 17 acts / 70 steps / 485 sub-checks, 33 workers, 138 portal routes, 26
transcripts, 25 safeguard cards, 10 known bugs, 10 Rust deviations, 27 Data Lab actions and 9
Evolution v2 features. It stores progress in SQLite and probes 15 stack endpoints. Run the probe:

```bash
curl -sS -X POST http://127.0.0.1:5299/api/runs/run-local-default/probe \
  -H 'content-type: application/json' -d '{}'
```

Expected on this deployment: 15/15 reachable. The Data Lab’s PostgreSQL resets are destructive
and guarded by a confirmation phrase and the `system_execution_plane` LIVE guard; do not run
them against a database you care about.

---

## 13. Verification and acceptance

### 13.1 Health matrix

| Check | Command | Expected |
| :--- | :--- | :--- |
| PostgreSQL | `pg_isready -h 127.0.0.1 -p 5432` | accepting |
| Redis | `REDISCLI_AUTH=… valkey-cli ping` | `PONG` |
| Core Live (mTLS) | `curl --cacert …/internal-ca.crt --cert …/pg-client.crt --key … https://127.0.0.1:4000/health` | 200, `"status":"ok"` |
| Core Sandbox | same on `:4005` | 200 |
| Admin edge | `curl http://127.0.0.1:4101/health` | 200 |
| Merchant edge | `curl http://127.0.0.1:4102/health` | 200 |
| Checkout edge | `curl http://127.0.0.1:4103/health` | 200 |
| Fake Rails | `curl http://127.0.0.1:4104/health` | 200 |
| Backup daemon | mTLS `curl … https://127.0.0.1:4090/health` | 200, engine `pg-native` |
| Object vault | mTLS `curl … https://127.0.0.1:4095/v1/health` | 200, `mode: FS_LOCAL` |
| Admin UI | `curl http://127.0.0.1:5101/` | 200 |
| Merchant UI | `curl http://127.0.0.1:5102/` | 200 |
| Checkout UI | `curl http://127.0.0.1:5103/` | 200 |
| Fake Rails UI | `curl http://127.0.0.1:5104/` | 200 |
| UAT UI | `curl http://127.0.0.1:5299/` | 200 |
| Mail sink | `curl http://127.0.0.1:1080/` | 200 |

`pgctl local smoke` probes every planned loopback service. It reports the four nginx listeners as
down on this local deployment because nginx is not installed; the Vite previews replace them.
Use `local smoke` as a backend check, not as the full portal check.

### 13.2 Database acceptance

```sql
-- no unbalanced ledger
SELECT COALESCE(SUM(CASE WHEN direction='DEBIT' THEN amount ELSE -amount END),0)
FROM journal_lines;                                   -- 0.0000

-- shard totals equal the journal
SELECT count(*) FROM gl_account_shards s
WHERE s.current_balance <> (
  SELECT COALESCE(SUM(CASE WHEN l.direction='DEBIT' THEN l.amount ELSE -l.amount END),0)
  FROM journal_lines l WHERE l.gl_account_id=s.gl_account_id AND l.shard_id=s.shard_id
);                                                    -- 0

-- seed counts
SELECT count(*) FROM payment_attempts;                 -- 14,831
SELECT count(*) FROM journal_lines;                    -- 62,047
SELECT count(*) FROM storage_objects WHERE status='ACTIVE'; -- 616
```

### 13.3 Sign-in acceptance

- Admin login returns 200 and a token; `/api/v1/admin/auth/me` works with it.
- Merchant login returns 200; the merchant dashboard loads.
- MFA is off for the test users; production staff should have MFA.

### 13.4 UAT acceptance

- `/api/health` returns 200.
- `/api/runs` lists `run-local-default` and `run-staging-default`.
- `POST /api/runs/run-local-default/probe` returns 15/15 reachable.

### 13.5 Backup acceptance

```bash
C=.local/certs
curl -sS --cacert $C/internal-ca.crt --cert $C/backup-client.crt --key $C/backup-client.key \
  https://127.0.0.1:4090/v1/overview
```

Trigger a full backup and a drill (see §14); both must be `PASSED` and the drill checks must show
`doubleEntry`, `balanceParity`, `auditChain` and `objectStorage` all `ok: true`.

---

## 14. Backup, restore and disaster recovery

### 14.1 Engine

The verified engine is `pg-native`:

- `pg_basebackup` for full/incremental base backups;
- `pg_receivewal` / `pg_verifybackup` for WAL and verification;
- `zstd` compression then AES-256-GCM encryption (PGBKv2 envelope);
- a signed catalog with an encrypted mirror;
- three targets: PostgreSQL core, Redis, object-storage parity;
- a restore drill that starts a scratch PostgreSQL, replays WAL, verifies ledger/audit/objects.

The local repository is `.local/pgctl-local/backup/repo`. The daemon listens on `:4090` with
mTLS; the client CN must be `backup-client` (control) or `wal-archive-client` (WAL only).

### 14.2 Schedule and retention (local defaults)

| Job | Cron | Retention |
| :--- | :--- | :--- |
| Full | `0 2 * * 0` (Sunday 02:00) | 3 fulls |
| Delta | `0 2 * * 1-6` | — |
| Drill | `0 4 * * 0` (Sunday 04:00) | — |
| WAL | continuous | 7 days |

The scheduler lives in the daemon (`BACKUP_SCHEDULER_ENABLED`). The local deployment has it
enabled; the unit override for the daemon’s schedule is not needed.

### 14.3 Trigger and inspect

```bash
C=.local/certs
AUTH=(--cacert $C/internal-ca.crt --cert $C/backup-client.crt --key $C/backup-client.key)

# full backup
curl -sS "${AUTH[@]}" -X POST https://127.0.0.1:4090/v1/backups/trigger \
  -H 'content-type: application/json' -d '{"target":"all","kind":"full"}'

# list runs / drills / overview
curl -sS "${AUTH[@]}" "https://127.0.0.1:4090/v1/runs?limit=10"
curl -sS "${AUTH[@]}" "https://127.0.0.1:4090/v1/drills?limit=10"
curl -sS "${AUTH[@]}" "https://127.0.0.1:4090/v1/overview"
```

Use an `Idempotency-Key` header for retries; the daemon deduplicates.

### 14.4 Restore drill

```bash
curl -sS "${AUTH[@]}" -X POST https://127.0.0.1:4090/v1/drills/run \
  -H 'content-type: application/json' -d '{"latest":true}'
```

Expected `PASSED` with:

- `doubleEntry`: `SUM(DEBIT) - SUM(CREDIT) = 0.0000`
- `balanceParity`: 0 shard mismatches
- `auditChain`: verified audit rows
- `objectStorage`: decrypted sampled objects and the manifest matches the restored ACTIVE set

The local drill uses scratch ports 56432/56433. Do not collide with a running test cluster.

### 14.5 Production backup policy

- Full weekly, delta daily (or more often for high RPO), WAL continuous.
- Repository encrypted; encryption key stored outside the backup repository.
- One off-site copy (`BACKUP_SECONDARY_SSH_TARGET` or S3) and a documented restore owner.
- Object vault parity included; KEK escrow stored separately.
- Audit/log databases backed up according to their retention and compliance requirements.
- Drill at least monthly; a drill that does not verify balances/audit/objects is not a drill.
- Test a host-loss restore on a real second machine before calling the deployment production-ready.

### 14.6 Restore procedure (outline)

1. Provision an empty PostgreSQL 18 target (same major version).
2. Choose the backup/precise recovery target (`latest` or `targetTime`).
3. Run the daemon’s restore/drill path on the target; keep the original primary untouched.
4. Verify the ledger, audit chain and object manifest.
5. Switch the application `DATABASE_URL`/PgBouncer alias to the restored cluster.
6. Rotate credentials if the failure was a compromise; re-issue certificates if needed.
7. Record the incident, RPO/RTO outcome and follow-up actions.

---

## 15. Operations runbook

### 15.1 Daily

- Check `systemctl is-active` for all units.
- Check core/edge/vault/backup health.
- Check `pg_isready`, Redis `PING`, disk space, memory, load.
- Check the backup overview: latest full/delta status, WAL lag, last drill.
- Check operator cases/monitor conditions (backup, object storage, communication, worker stale).
- Check the audit chain head and log database growth.

### 15.2 Weekly

- Review failed/queued approvals and SLA deadlines.
- Review the backup drill result and retention usage.
- Review certificate expiry (renew inside 30 days).
- Review worker health and queue depths.
- Patch OS/packages in the agreed window; reboot one node at a time.

### 15.3 Monthly

- Restore drill on a separate host (production data size).
- Capacity review (DB growth, WAL rate, object vault, Redis memory, backup repo).
- Secret rotation review (DB passwords, KEK versions, API tokens).
- Access review (staff users, merchant users, authorities, MFA).
- Dependency/security advisory review.

### 15.4 Upgrade sequence

1. Read the release notes/deviations.
2. Back up (full + WAL) and verify the backup.
3. Build/sign the release.
4. Apply migrations (owner/session URL) with the previous binary still available.
5. Deploy the new binaries; restart core then edges, or rolling batches.
6. Watch errors/p95/worker errors for the configured window; roll back the binary if needed.
7. Do not roll back migrations; restore from backup if a migration is wrong.

### 15.5 Secret rotation

- DB passwords: update the role, the secret store, then restart the service; keep the old
  password until all pools have reconnected.
- KEK: add a new keyring version, set the active version, rewrap objects, verify, then retire the
  old version. The local KEK is `v1:<64-hex>`; losing it makes the vault unreadable.
- JWT/session signing: rotate the Ed25519 seed/key id and publish the new JWKS; dual-accept
  during the overlap.
- API tokens: create v2 tokens, roll clients, revoke v1.

### 15.6 Log rotation

- Core/edges/daemons log to `.local/pgctl-local/logs/*.log` under `pgctl local`; use logrotate
  or journald in production.
- Audit/log databases use their own partition/retention functions; do not delete rows manually.

### 15.7 Metrics

Point Prometheus at the per-service `METRICS_BIND` (loopback/private). Track:

- HTTP requests/errors/latency, edge→core failures, circuit breaker state.
- Ledger postings, shard hot spots, checkpoint lag, invariant cases.
- Worker ticks/failures/backlog, outbox depth, inbound queue.
- DB connections, replication lag, WAL generation/archive lag, disk.
- Redis memory/evictions, object vault size/GC, backup status/lag/drill.
- Certificate expiry, auth failures, MFA/email delivery.

---

## 16. Security checklist

- [ ] `core-rs` and daemons are private/mTLS only; no public listener.
- [ ] Admin portal is LAN/VPN only; never in public DNS.
- [ ] Public TLS is valid; HSTS/security headers are set at nginx.
- [ ] Internal CA keys are offline/HSM-backed; leaves are per host/service.
- [ ] PostgreSQL/PgBouncer/Redis use TLS and least-privilege roles.
- [ ] `pgw_app` has no UPDATE/DELETE on journal/audit tables; append-only triggers exist.
- [ ] The app login is not a superuser and does not bypass RLS in production; workers use a
      separate role/pool.
- [ ] Live and Sandbox databases are physically separate and plane-stamped.
- [ ] Fake Rails is disabled in production (or has a documented, time-bounded exception).
- [ ] Secrets are only in the encrypted store; none in Git, shell history, unit `ExecStart` or logs.
- [ ] Backups are encrypted; the key is not stored with the repository; an off-site copy exists.
- [ ] Object vault KEK is escrowed; legal holds/retention are configured.
- [ ] Maker ≠ checker is enforced; approval subjects and authorities are reviewed.
- [ ] MFA is on for staff; test users are removed/rotated before production.
- [ ] Rate limits, IP allowlists, CORS and trusted proxies are configured.
- [ ] Audit chain verification and alerting are enabled.
- [ ] Firewall default-deny; only the documented flows are open.
- [ ] OS patched; NTP healthy; disks monitored; log retention defined.
- [ ] Incident response, backup restore and key-loss procedures are documented and tested.

---

## 17. Performance and capacity planning

### 17.1 Where time goes

- **Ledger postings**: CPU-bound in the application, with a few SQL round trips. The historical
  single-VM benchmark was ~900 postings/s at 16-32 concurrent posters; 15k TPS needs horizontal
  scale and hot-row work. Measure on the target hardware before promising a number.
- **Payments**: confirmation does more work than a raw posting (guards, flow steps, ledger,
  outbox). Use the gateway latency (p95) and error rate as the SLO, not only TPS.
- **Database**: partition pruning, covering indexes, batched ledger posting, shard scaling and
  read replicas are the levers. Avoid unbounded scans and N+1 queries.
- **Redis**: sub-millisecond; keep it close; do not put large blobs in Redis.
- **Object vault**: network/disk-bound; keep it on the private network; stream large uploads.

### 17.2 Tuning checklist

- PostgreSQL: `shared_buffers`, `effective_cache_size`, `work_mem`, `maintenance_work_mem`,
  `max_wal_size`, `checkpoint_timeout`, `random_page_cost=1.1` on SSD, `io_method` (worker/io_uring),
  `pg_stat_statements`, autovacuum per partition, `lock_timeout`/`statement_timeout`.
- PgBouncer: pool size, `max_client_conn`, prepared statements, session alias for leader election.
- Core: `STORAGE_SHARD_COUNT` (start 16, scale hot accounts), `LEDGER_SHARD_UP_LINES_PER_SEC`,
  worker concurrency, outbox batch sizes, connection pool size.
- Redis: `maxmemory`, policy, AOF, TLS session reuse.
- OS: file limits, TCP backlog, swap, THP (consult the platform team), NVMe scheduler.
- Monitoring: p95/p99, error rate, queue depth, DB waits, WAL lag, backup age.

### 17.3 Load/lab testing

Use `pgctl stress` and `pgctl lab` against a representative environment. The lab harness is
manual (credentials + real hosts). Do not certify production performance from a single-box test.

---

## 18. Troubleshooting

### 18.1 `pgctl local up` refuses a port

It never kills an unknown listener. Inspect:

```bash
ss -ltnp | grep :<port>
```

Stop the owner or change the port in the env/TOML, then re-import.

### 18.2 Backup daemon exits with a permission error

The local state must own the WAL spool/staging paths. `pgctl local up` maps:

- `BACKUP_WAL_SPOOL_DIR` → `<state>/backup/wal_spool`
- `BACKUP_STAGING_DIR` → `<state>/backup/staging`

If you run the daemon manually, set these explicitly. The production default
`/var/lib/pg-backup/...` is owned by the service user.

### 18.3 Backup daemon panics with `System is not running`

The daemon must use `#[ntex::main(...)]`, not `#[tokio::main]`. This was fixed in
`backend-rs/bins/backup-daemon-rs/src/main.rs`.

### 18.4 Backup API answers 404 for `/v1/...`

The ntex wildcard route must be `/{tail}*`, not `/{tail:.*}`. This was fixed in
`backend-rs/bins/backup-daemon-rs/src/server.rs`; `/health` works either way because it is a
single segment, which can hide the bug.

### 18.5 Restore drill fails with `backup-daemon-rs: command not found`

The scratch PostgreSQL’s `restore_command` resolves `WAL_FETCH_BIN` from PATH. `pgctl local up`
now sets it to the absolute `target/release/backup-daemon-rs`. For a manual run set:

```bash
export WAL_FETCH_BIN=/home/salem/payment-gateway/backend-rs/target/release/backup-daemon-rs
```

### 18.6 Restore drill fails object storage decryption (`pgos1 wrapped DEK authentication failed`)

The blobs were sealed with a different KEK than the daemon/backup uses. Re-seed through the real
vault (`OBJECT_STORAGE_DAEMON_URL`, certs, `OBJECT_STORAGE_KEK_KEYRING`,
`OBJECT_STORAGE_ACTIVE_KEK_VERSION`) or restore the original KEK. Do not copy blobs from a
different vault/KEK.

### 18.7 Seeder fails `SANDBOX_FENCE_VIOLATION`

The seeder selects credentials for the current database plane. It now filters
`credential_sets.env` by `system_execution_plane`. If you see this, the binary is older or the
database plane is wrong; check `SELECT * FROM system_execution_plane` and rebuild `core-rs`.

### 18.8 Seeder fails `JOURNAL_ENTRY_UNBALANCED`

`journal_lines` is inserted in one transaction so the deferred balance trigger sees every line.
If you see this, a partial entry was committed (a custom writer change or a chunked transaction).
Fix the writer; do not disable the trigger.

### 18.9 Worker errors `row-level security policy for table "notifications"`

The app login is subject to RLS. In local test the in-process workers need a bypass/worker role.
The verified local shortcut is `ALTER ROLE pgw_app_login BYPASSRLS` (test only). Production must
use a separate worker login/pool; see §8.3 and §19.

### 18.10 Merchant login returns `AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED`

Configure `communication.email` (SMTP host/from) in Platform Settings, or set the
`COMMUNICATION_EMAIL_ENABLED`/`SMTP_*` env for the core. The local deployment uses the mail sink
on 1025. `pgctl local up` now renders these variables from the `[communication]` table.

### 18.11 Planner shows port 5432 for every service

The host row carries multiple roles and a legacy `service_port`. The planner now ignores the host
port on multi-role hosts and uses each service’s configured port. Verify with:

```bash
pgctl plan --file .local/pgctl-local/pgctl.toml
```

### 18.12 Redis port is wrong after import

Co-located hosts merge by address; the importer keeps the first Redis node’s port and does not
override an explicit `REDIS_URL`. If you use a non-default port, set it in the node grammar and
re-import; verify the `[redis]` section.

### 18.13 `pgctl local` keeps old processes

`pgctl local down` stops only what it started. If a process was started manually, stop it
explicitly. The `run.json` pid is trusted only when the command line matches the recorded binary.

### 18.14 Disk full

Common causes: backup repository, WAL spool, object vault trash, logs, old releases. Check:

```bash
du -sh .local/pgctl-local/* /var/lib/postgresql/18/main
journalctl --disk-usage
```

Do not delete PGDATA or WAL manually. Use the daemon retention and object GC.

### 18.15 Poll inquiries fail with `operator does not exist: "GatewayEnvironmentType" = text`

The PostgreSQL egress adapter must bind the environment as
`$2::text::"GatewayEnvironmentType"` in the `gateway_auth` and `gateway_environments` lateral
joins (and the fallback auth lookup). A plain text bind has no implicit enum comparison in
PostgreSQL, so every live inquiry fails with a 500 `DATABASE_ERROR`. This was fixed in
`backend-rs/crates/pg-flow-engine/src/adapters/egress.rs`; rebuild `core-rs` and restart the
stack after changing it.

---

## 19. Resolved v3 capabilities and operational notes

The Smart `.env`-Driven Deployment Engine v3 upgrade resolved the earlier v2 gaps (`1`-`5`):

1. **Single-command `.env` orchestration.** `./deploy/deploy.sh [file.env]` compiles `pgctl` if needed and runs `pgctl up --env <PATH>` across 16 deterministic stages (deep preflight, live host probing, automatic `fresh`/`update`/`scale-out`/`repair` detection, hardware-sized PG18/PgBouncer/Redis/SQLx/cgroup resources, internal PKI, nftables, storage & auxiliary provisioners, streaming chunked uploads with no 64 MiB limit, `/etc/pg/<svc>/config.env` + systemd + `LoadCredential`, remote `SO_REUSEPORT` handoff, cross-host `pgctl verify`, and live `pgctl watch --live` with automatic remote `rollback`).
2. **Provisioner `--target all` + TLS.** `pgctl provision apply --target all` applies PostgreSQL, PgBouncer, Redis/Valkey, and Audit DB in dependency order with storage TLS certificates/keys uploaded automatically.
3. **Worker RLS role isolation.** PostgreSQL bootstrap renders `pgw_worker_login` (`BYPASSRLS` + `GRANT pgw_worker_rt`) alongside `pgw_app_login` (`NOBYPASSRLS`) and `core-rs` opens `WORKER_DATABASE_URL` when configured.
4. **Redis TLS (`rediss://`).** `pg-redis` and `core-rs` enable `tokio-rustls-comp` with `REDIS_CA_CERT_PATH` (defaulting to internal CA) and optional client certificates.
5. **Object storage on a single host.** The local vault is a filesystem; production deployments should pair it with off-site replication and KEK escrow.
6. **Fake Rails is a test tool.** It must be disabled in production; the deploy config refuses it unless explicitly allowed, and the plane fence prevents a Fake Rails gateway on LIVE.
7. **Historical TypeScript parity.** The old stack is retired; the golden vectors and seed snapshots are preserved for parity, not for deployment.
8. **UAT Data Lab resets.** They are destructive and guarded, but they are not a production backup/restore mechanism. Use the backup daemon's drill for data verification.

---

## 20. Command cheat sheet

```bash
# ── configuration ────────────────────────────────────────────────────────────
pgctl config import --env-file deploy/deploy.env.local-test \
  --out .local/pgctl-local/pgctl.toml --secrets-out .local/pgctl-local/secrets.env
pgctl config validate --file .local/pgctl-local/pgctl.toml
pgctl plan --file .local/pgctl-local/pgctl.toml

# ── PKI ─────────────────────────────────────────────────────────────────────
pgctl pki dev --dir .local/certs
pgctl pki inventory --dir .local/certs
pgctl pki init/issue/verify/renew/revoke --file pgctl.toml

# ── migrations ──────────────────────────────────────────────────────────────
CORE=backend-rs/target/release/core-rs
DATABASE_URL=… $CORE migrate deploy
DATABASE_URL=… $CORE migrate deploy        # sandbox URL
AUDIT_DATABASE_URL=… $CORE migrate audit deploy
LOG_DATABASE_URL=…   $CORE migrate log deploy
$CORE migrate status

# ── seeds ───────────────────────────────────────────────────────────────────
$CORE seed base
$CORE seed fake-rails
$CORE seed synthetic --profile COMPACT --seed-key pg-local-compact-2026 --years-span 3.5

# ── users ───────────────────────────────────────────────────────────────────
ADMIN_PASSWORD=… core-rs admin create
DEV_PASSWORD=… core-rs admin dev-users

# ── runtime ─────────────────────────────────────────────────────────────────
sudo systemctl start|stop|restart|status pg-local-stack
sudo systemctl start|stop|restart|status pg-local-uat-studio
journalctl -u pg-local-stack -f
tail -f .local/pgctl-local/logs/pg-core-back.log

pgctl local up --profile full --config .local/pgctl-local/pgctl.toml
pgctl local status|smoke|down

# ── backup ──────────────────────────────────────────────────────────────────
C=.local/certs; AUTH=(--cacert $C/internal-ca.crt --cert $C/backup-client.crt --key $C/backup-client.key)
curl -sS "${AUTH[@]}" https://127.0.0.1:4090/v1/overview
curl -sS "${AUTH[@]}" -X POST https://127.0.0.1:4090/v1/backups/trigger \
  -H 'content-type: application/json' -d '{"target":"all","kind":"full"}'
curl -sS "${AUTH[@]}" -X POST https://127.0.0.1:4090/v1/drills/run \
  -H 'content-type: application/json' -d '{"latest":true}'

# ── health ──────────────────────────────────────────────────────────────────
pg_isready -h 127.0.0.1 -p 5432
REDISCLI_AUTH=… valkey-cli -h 127.0.0.1 ping
curl http://127.0.0.1:4101/health
curl http://127.0.0.1:4102/health
curl http://127.0.0.1:4103/health
curl http://127.0.0.1:4104/health
curl http://127.0.0.1:5299/api/health

# ── portals / UAT ───────────────────────────────────────────────────────────
cd admin-front && bun run build && sudo systemctl restart pg-local-admin-front
cd uat-studio && bun run build && sudo systemctl restart pg-local-uat-studio
```

---

## 21. Change log

| Date | Change |
| :--- | :--- |
| 2026-12-03 | Initial guide from the verified local test deployment. Added `deploy/deploy.env.local-test`, `scripts/local-mail-sink.py`, systemd units, UAT Studio deployment, backup/drill verification, and the production topology/security/performance guidance. Code fixes captured: planner multi-role ports, importer Rust impl + Redis node port, backup daemon ntex main/wildcard route, local backup spool/staging/WAL_FETCH_BIN, communication env rendering, synthetic seeder plane filter and journal-lines transaction, egress `GatewayEnvironmentType` cast. |
