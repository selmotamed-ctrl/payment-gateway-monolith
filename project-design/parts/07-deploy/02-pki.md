---
id: deploy.pki
title: Internal PKI and mTLS Certificates
status: implemented
confidence: high
last_verified: 2026-12-17
verified_against: fake-rails-sandbox-audit-closure-2026-12-17
code:
  - backend-rs/bins/pgctl/src/pki/mod.rs
  - backend-rs/bins/pgctl/src/pki/catalog.rs
  - backend-rs/bins/pgctl/src/pki/issue.rs
  - backend-rs/bins/pgctl/src/pki/verify.rs
  - backend-rs/bins/pgctl/src/pki/revocation.rs
  - backend-rs/bins/pgctl/src/pki/inventory.rs
  - backend-rs/bins/pgctl/src/pki/storage.rs
  - backend-rs/bins/pgctl/src/credential_upload.rs
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/bins/pgctl/src/commands_local.rs
  - backend-rs/crates/pg-deploy-config/src/policy.rs
  - backend-rs/crates/pg-deploy-plan/src/systemd.rs
  - backend-rs/crates/pg-deploy-plan/src/service_env.rs
  - backend-rs/crates/pg-deploy-plan/src/object_storage.rs
  - backend-rs/crates/pg-mtls/src/lib.rs
  - backend-rs/crates/pg-deploy-plan/src/nginx.rs
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#22-mutual-tls-mtls-inter-service-transport-architecture
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#4-automated-mtls-13-pki-generation-san-binding--least-privilege-distribution
  - design/14-rust-port/05_security_v2.md
  - design/14-rust-port/07_deploy_engine_v2.md
tests:
  - backend-rs/bins/pgctl/src/pki/**
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/bins/pgctl/src/commands_local.rs
  - backend-rs/crates/pg-mtls/src/lib.rs
  - backend-rs/crates/pg-deploy-config/src/policy.rs
  - backend-rs/crates/pg-deploy-plan/src/**
gaps:
  - `pgctl` owns the testing-server Ed25519 attestation key (0600 under state, included in the state backup bundle) and delivers the signed attestation/public key, rotation-overlap public keys and key ids + config fingerprint via `LoadCredential`; core verifies the signature/binding/key id at config load and rechecks expiry at runtime. No live attested testing-server deploy/forged-attestation run is recorded (`BLOCKED_EXTERNAL`).
  - Fake Rails and Sandbox are mandatory; the `fake-rails` server leaf and `fake-rails-client` client leaf are delivered only for the remote Fake Rails `/control` vhost, never to a Live core as Fake Rails credentials.
  - Deploy issues distinct `object-storage-live-client` and `object-storage-sandbox-client` leaves mapped one-to-one per vault plane and delivers only the matching certificate/keyring to each core (operator/backup `object-storage-client` remains cross-plane privileged material); pre-schema-52 vault layout requires the documented rebuild/copy procedure.
  - `pgctl` attestation/remote Fake Rails/Nginx/PKI/object-storage wiring tests and the workspace suite pass on fresh PostgreSQL 18; live multi-host PKI/attestation rotation, external official-provider sandbox and attested testing-server certification remain `BLOCKED_EXTERNAL`/unrecorded.
  - "Nothing renews on a schedule inside the engine: `pgctl pki renew` (or `pgctl provision apply` with a fresh PKI) must be run by a timer or an operator; `pgctl pki verify` is the alert hook."
  - "A CA rotation re-issues every leaf and invalidates sessions and pinned trust until every service has reloaded; there is no staged rollover."
  - "`pgctl provision apply` uploads the leaves it needs, but a dedicated storage leaf placed by hand outside `pki issue` is not verified by the provisioner."
  - "OCSP is not implemented; revocation is published as a signed CRL and checked at handshake by `pg-mtls`."
  - "The Nginx public certificate is operator-issued (certbot/custom); `pgctl` writes the renewal units but never requests an ACME certificate."
  - "Sentinel listeners receive their own `redis-sentinel-<host>` server leaf with the Sentinel host SANs; the `redis-client` leaf is delivered to every Sentinel host. A live multi-host handshake is not exercised in CI."
---

# Internal PKI and mTLS Certificates

## 1. Purpose and scope

This part owns the internal certificate authority, the leaf catalogue, SAN binding, issuance, renewal, revocation, inventory, verification, least-privilege distribution and the storage TLS plan.

It does not own the TLS servers themselves. It records how `core-rs`, the three Rust edges, the backup daemon, the object-storage daemon and the storage provisioners consume the material.

The implementation is `backend-rs/bins/pgctl/src/pki/**` (`rcgen`, ECDSA P-256) and `pg-deploy-plan::systemd::credentials_for`. The default vault is `[tls].pki_dir` (`/etc/pg/pki`), mode 0700; `pgctl pki dev` defaults to `<repo>/.local/certs`. The root CA key never leaves the control host.

## 2. Design intent (extracted and synthesized from ./design)

The design requires:

- one internal root CA and a per-environment intermediate;
- a core server certificate whose SANs cover every core private IP, loopback and `core-back.internal`;
- client certificates with exact CNs `admin-back`, `merchant-back`, `checkout-back`;
- server certificates for Fake Rails, the backup daemon, the object-storage daemon and every storage server;
- optional `pg-client`, `redis-client`, `audit-db-client`, `log-db-client`, `backup-client` and `wal-archive-client` leaves;
- TLS 1.3 between edges and core, `requestCert` and `rejectUnauthorized` on the core;
- least-privilege distribution: an edge host receives only its own client leaf; a storage host only its own server/client material; no host receives the CA private key.

## 3. As-built architecture

### 3.1 Root and intermediate CA

`pgctl pki init` creates:

- the root CA (ECDSA P-256, 3650 days by default, `CA:TRUE`, `keyCertSign`,`cRLSign`), key mode 0600;
- the intermediate CA (1095 days, signed by the root) used to sign every leaf;
- directory mode 0700.

`--rotate` replaces the CA and re-issues every non-revoked leaf (it invalidates the old chain). `pgctl pki dev --dir <dir>` creates the complete local development bundle (leaf lifetime 825 days, matching the old development generator) and replaces `core-back/scripts/generate-mtls-certs.ts` for local runs.

### 3.2 Leaf catalogue

`pgctl pki issue --file pgctl.toml` builds the catalogue from the topology (`topology_specs`) plus the fixed client set; `--name`/`--force` re-issue one entry or replace an unexpired one. Leaves default to `[tls].leaf_days` (90).

| Certificate | CN | SANs | Usage | Issued when |
| :--- | :--- | :--- | :--- | :--- |
| `core-back` | `core-back.internal` | every core private IP/VIP, Sandbox host, `127.0.0.1`, `::1`, `core-back.internal`, `core-back` | server + client | always |
| `fake-rails` | `public_host` or `fakerails.internal` | host, private IP, loopback | server | always in the bundle |
| `backup-daemon` | `backup-daemon.internal` | backup private IP, loopback | server + client | always in the bundle |
| `object-storage-daemon` | `object-storage-daemon.internal` | vault private IP, loopback | server + client | object storage configured |
| `postgres-<host>` | `postgres-<host>` | host private IP/name | server | per PostgreSQL node |
| `pgbouncer-<host>` | `pgbouncer-<host>` | host private IP/name | server | PgBouncer enabled |
| `redis-<host>` | `redis-<host>` | host private IP/name | server | Redis enabled |
| `admin-back-client` | `admin-back` | none | client | always |
| `merchant-back-client` | `merchant-back` | none | client | always |
| `checkout-back-client` | `checkout-back` | none | client | always |
| `fake-rails-client` | `fake-rails-client` | none | client | always in the bundle |
| `pg-client` | `pg-client` | none | client | PostgreSQL configured |
| `audit-db-client` / `log-db-client` | same | none | client | audit/log configured |
| `redis-client` | `redis-client` | none | client | Redis configured |
| `backup-client` | `backup-client` | none | client | backup configured (control plane) |
| `backup-admin` | `backup-admin` | none | client | backup configured (issued for a future policy-only role; the daemon currently classifies only control and WAL) |
| `wal-archive-client` | `wal-archive-client` | none | client | backup configured (WAL upload only) |
| `object-storage-client` | `object-storage-client` | none | client | object storage configured |

Server leaves require at least one DNS or IP SAN (`CertificateSpec::normalize`); clients need none. The CN/ENV table reproduces the allow-lists enforced by `pg-mtls` and the two daemons, so a renamed certificate does not become a silent authorization bypass. Sentinel listeners use a dedicated `redis-sentinel-<host>` server leaf (its SANs include the Sentinel host); every Sentinel host also receives `redis-client`.

### 3.3 Renewal, revocation and inventory

- `pgctl pki renew --dir <pki> [--within-days N] [--now T]` re-issues leaves inside the renewal window with the same CA; files outside the window are byte-identical. `--within-days` defaults to `[tls].renew_within_days` (30; 0 disables).
- `pgctl pki revoke --name <stem>|--serial <hex> --reason <code>` appends the serial to the revocation list and regenerates the signed CRL (`crl.pem`).
- `pgctl pki inventory --dir <pki> [--write]` prints and optionally rewrites a deterministic `inventory.json` (serial, fingerprint, expiry, roles).
- `pgctl pki verify --file pgctl.toml [--within-days N]` checks the chain, expiry, renewal window, revocation, key file modes and the SANs the topology requires. It exits 1 with stable problem codes (`MISSING`, `EXPIRED`, `RENEW`, `CHAIN`, `REVOKED`, `KEY_MODE`, `SAN`) and one status row per certificate (`ok`, `renew`, `expired`, `rotate-ca`, `revoked`, `missing`). This replaces `deploy.ts --check-certs`.
- `pgctl pki storage --file pgctl.toml` prints the storage TLS plan (section 3.5). `pgctl plan --json` embeds the same data under `pki`.

### 3.4 Least-privilege distribution

`pgctl provision apply` / `pgctl service install` resolve each credential on the control host and upload it with mode 0400, root-owned, to `/etc/pg/credentials/<service>/`; systemd exposes it through `LoadCredential=` and the service reads `$CREDENTIALS_DIRECTORY/<id>`. `pg-deploy-plan::systemd::credentials_for` is the base set and `credentials_for_config` adds the optional core credentials:

| Service | Credentials |
| :--- | :--- |
| core (`pg-core*`) | `tls-ca`, `tls-server-cert` (`core-back.crt`), `tls-server-key`, `tls-crl`, `KMS_MASTER_KEY`, plus `KMS_KEYS_JSON`/session seed when configured |
| admin/merchant/checkout edge | `tls-ca`, its own `*-client` cert/key, `tls-crl` |
| Fake Rails | `tls-ca`, `FAKE_RAILS_JWT_SECRET`, `FAKE_RAILS_SEEDER_TOKEN`, required server credentials (tester admin password/JWT/seeder/control secrets); production requires strong values |
| core (`pg-core-sandbox`, remote Fake Rails only) | `fake-rails-client-cert`, `fake-rails-client-key`, `FAKE_RAILS_CONTROL_TOKEN`, `FAKE_RAILS_SEEDER_TOKEN` |
| core (attested non-production testing server) | `TESTING_SERVER_ATTESTATION`, `TESTING_SERVER_ATTESTATION_PUBKEY`, `TESTING_SERVER_ATTESTATION_PUBKEYS`, `TESTING_SERVER_ATTESTATION_KEY_IDS` through `LoadCredential` |
| backup daemon | `tls-ca`, server cert/key, `tls-crl`, `backup-key`, S3 access/secret when configured, per-plane object-storage backup config |
| object-storage daemon | `tls-ca`, server cert/key, `tls-crl`, `kek` (and per-plane KEK keyrings/ACLs when configured) |

The CA private key is never uploaded. A credential is re-uploaded when its digest changes, and the digest is folded into the step's convergence marker, so a rotated leaf re-runs the unit instead of being skipped as unchanged. An edge host never receives `DATABASE_URL`, `KMS_MASTER_KEY` or another host's key.

Storage material is described by the storage TLS plan rather than by a hand-written copy table: PostgreSQL leaves install under `/etc/postgresql/18/<cluster>/tls/{server.crt,server.key,ca.crt,ca-chain.crt,crl.pem}`, PgBouncer under `/etc/pgbouncer/tls/`, Redis under `/etc/pg-redis/tls/`. Client DSNs use `sslmode=verify-full&sslrootcert=<pki>/ca-chain.crt&sslcert=<pki>/<client>.crt&sslkey=<pki>/<client>.key`.

When `storage.redis.ha = "sentinel"`, the storage plan lists one Sentinel endpoint per `storage.redis.sentinel_hosts` entry (`host`, `host:port` or `[v6]:port`, matched to a `[[hosts]]` node by name/address; three instances beside the data host by default). `pgctl provision apply --target redis` resolves the plan and uploads, to the data host and every Sentinel host, `ca.crt`, `crl.pem`, the per-Sentinel server leaf and `redis-client`'s `client.crt` (0644) / `client.key` (0600), root-owned before the daemon step. The Sentinel apply/monitor probes present `--cert client.crt --key client.key` because the Sentinel listener runs `tls-auth-clients yes`; the Sentinel listener uses its own `redis-sentinel-<host>` leaf and `sentinel-<n>.conf` uses `tls-client-cert-file`/`tls-client-key-file` with `client.crt`/`client.key` for its Redis connections. A missing local client leaf is a precondition failure before the first SSH connection, and the remote `verify-tls-material` step fails closed if any of the files is absent.

The file layout in the PKI directory is flat and stable:

```text
<pki>/
├── internal-ca.crt, internal-ca.key
├── intermediate-ca.crt, intermediate-ca.key
├── ca-chain.crt
├── crl.pem
├── inventory.json
├── revoked.json
└── <leaf>.crt, <leaf>.key
```

A leaf `.crt` is followed by the intermediate, so a client that trusts only the root can still build the chain; `ca-chain.crt` is root + intermediate for `ssl_ca_file`/`sslrootcert`.

### 3.5 Storage TLS

The Rust engine finishes what the TypeScript engine left partial: storage servers are signed by the internal intermediate and clients can run `verify-full`.

- PostgreSQL: `ssl = on`, `ssl_cert_file`/`ssl_key_file` from the install paths, `ssl_ca_file = ca-chain.crt`, `ssl_crl_file = crl.pem`, `ssl_min_protocol_version = 'TLSv1.2'`. Every remote `pg_hba` line is `hostssl` with `clientcert=verify-full` (default; `verify-ca`/`off` are explicit overrides) and SCRAM.
- PgBouncer: `server_tls_sslmode = verify-full` and `client_tls_sslmode = verify-full` by default, with the same leaves.
- Redis/Valkey: TLS listener with the server leaf, CA chain and CRL; `redis-client` is the client identity. Every Sentinel host receives the same CA and its own per-Sentinel server leaf plus `redis-client`, so the Sentinel listener (`tls-auth-clients yes`) and the provisioner's apply/monitor probes can complete mTLS from separate machines.
- The provisioners require the leaf/key/chain/CRL to exist before they write a configuration that references them; a missing file is a blocking finding (`PROVISION_PKI_LEAF_REQUIRED`), not a silent downgrade.

### 3.6 Consumption map

| Consumer | Material | Status |
| :--- | :--- | :--- |
| `core-rs` TLS server | `core-back.crt/.key`, CA, CRL | Consumed from `LoadCredential` (`tls-ca`, `tls-server-*`, `tls-crl`); CN guard binds `/internal/{admin,merchant,checkout}` to `admin-back`, `merchant-back`, `checkout-back`. |
| Edges → core | own client leaf, CA, CRL | Consumed by the edge upstream client; TLS 1.3, server SAN pinned to the core IP. |
| Core → backup daemon | `backup-client`, CA | Consumed by the backup control client. |
| Core/backup → object storage | `object-storage-client`, CA | Consumed by the vault client. |
| Database hosts → backup (WAL) | `wal-archive-client`, CA | The leaf is issued for `postgres archive_command` (the storage TLS plan lists it). It is not uploaded by a Rust unit install, so an operator-configured archive command must place it where the `postgres` user can read it; the daemon maps it to the WAL-only role. |
| Backup daemon server | `backup-daemon` leaf, CA | Consumed by the daemon's mTLS listener; the configured control CNs (`backup-client` by default) and WAL CN (`wal-archive-client` by default) are the only accepted clients. |
| Object-storage daemon server | `object-storage-daemon` leaf, CA | Consumed by the mTLS front. |
| PostgreSQL / PgBouncer / Redis | server leaf + client leaf | Consumed by the provisioned TLS configuration. |
| Redis Sentinel | CA chain, per-Sentinel server leaf, `redis-client` | Uploaded to every Sentinel host; the listener uses its own leaf and the apply/monitor probes present `redis-client`. |
| Nginx public vhosts | operator-issued certbot/custom certificate | Consumed by the rendered vhost; `pgcertbot-renew` units reload Nginx on renewal. |

### 3.7 Public portal certificates

The internal PKI covers service-to-service mTLS. Public merchant, checkout, admin and Fake Rails URLs use a separate public certificate:

- `[tls].mode` is `certbot` (default; ACME lineage under `/etc/letsencrypt/live/<domain>/`), `custom` (operator paths) or `self-signed` (development only). `mtls` serves no public vhost.
- In `certbot` mode the evidence must already exist: `pgctl provision --target nginx` renders the vhost, verifies the referenced certificate and writes `pg-certbot-renew.service`/`.timer` with a `systemctl reload nginx` deploy hook on hosts that serve at least one ACME vhost. It never requests a certificate.
- `[tls].certbot_domains` must contain every `public_host` and every admin `public_host` in certbot mode (`CERT_SAN_MISMATCH` otherwise). One SAN certificate may cover merchant, checkout and admin.
- Renewal is `systemctl start pg-certbot-renew` or the timer; `pgctl pki verify` does not check public certificates, and `pgctl pki storage` does not either.

## 4. Contracts and invariants

- The CA private key is never copied to a target host, never printed and never uploaded as a credential.
- Every edge client CN is exactly the service name the core channel guard expects.
- The core server SAN covers every configured core private address, including the Sandbox host; adding a node re-issues the leaf from the same intermediate.
- A server leaf has at least one SAN; a client leaf has none.
- Storage links verify the server chain and present a client certificate by default (`verify-full`).
- Every Redis Sentinel host receives the CA chain, the listener leaf and the `redis-client` leaf; the Sentinel apply/monitor probes present it and a missing leaf blocks apply.
- A missing or expired credential stops `provision apply`/`service install` before the first SSH connection; it never installs a unit that points at a file systemd cannot read.
- Rotation is explicit (`--rotate`); a normal `pki issue`/`renew` keeps the same CA.
- A revoked serial is published in the signed CRL and rejected at handshake.

## 5. Data / API / config / deployment surface

### pki commands

| Command | Effect |
| :--- | :--- |
| `pgctl pki init [--dir] [--root-days] [--intermediate-days] [--rotate] [--now]` | Create or rotate the CA. |
| `pgctl pki issue [--file] [--name] [--cn --dns --ip --kind --days] [--force]` | Issue the topology catalogue or one custom leaf. |
| `pgctl pki renew [--dir] [--within-days] [--now]` | Re-issue leaves inside the renewal window. |
| `pgctl pki revoke [--name\|--serial] [--reason]` | Revoke and regenerate the CRL. |
| `pgctl pki inventory [--dir] [--write] [--json]` | Print/rewrite the inventory. |
| `pgctl pki verify [--file] [--within-days] [--now]` | Exit 1 on any chain/expiry/SAN/mode/revocation problem. |
| `pgctl pki dev [--dir] [--days] [--rotate] [--force]` | Local development bundle. |
| `pgctl pki storage [--file] [--dir]` | Storage TLS plan section. |

### Configuration

| Key | Default | Meaning |
| :--- | :--- | :--- |
| `[tls].pki_dir` | `/etc/pg/pki` | CA, leaves, CRL, inventory. |
| `[tls].leaf_days` | `90` | Leaf lifetime. |
| `[tls].renew_within_days` | `30` (0 = off) | Renewal window for `pki renew`/`pki verify`. |
| `[tls].rotate` | `false` | Rotate the CA and every leaf on the next issue. |
| `[tls].mode` / `certbot_domains` | `certbot` / empty | Public vhost posture and SAN list. |
| `[[hosts]].private_ip` / `public_ip` | — | SAN sources. |

## 6. Operational usage

```bash
# First install
pgctl pki init --dir /etc/pg/pki
pgctl pki issue --file pgctl.toml

# Routine: renew inside the window, then prove the chain
pgctl pki renew --dir /etc/pg/pki
pgctl pki verify --file pgctl.toml

# Full rotation (every service must reload afterwards)
pgctl pki init --dir /etc/pg/pki --rotate
pgctl pki issue --file pgctl.toml --force
pgctl provision apply --file pgctl.toml --target all   # per target, re-uploads the leaves

# Inspect one leaf
openssl x509 -in /etc/pg/pki/core-back.crt -noout -subject -dates -ext subjectAltName
```

Changing a private IP: update `[[hosts]].private_ip`, run `pgctl pki issue --file pgctl.toml` (SAN drift re-issues the affected server leaves from the same CA), then `pgctl provision apply` / `pgctl service install` for the services that cache the material, and reload them. Nginx reloads automatically when the public certificate moves.

## 7. Status and deviations

### Implemented

- ECDSA P-256 root + intermediate CA, deterministic leaf catalogue and SAN binding.
- Issue, renew, revoke + signed CRL, inventory and a fail-closed `verify`.
- Least-privilege `LoadCredential` distribution with digest-bound convergence.
- `verify-full` storage TLS plan for PostgreSQL, PgBouncer and Redis.
- Sentinel host distribution: the CA, each Sentinel host's own server leaf and the `redis-client` leaf reach every Sentinel host; the missing-leaf path fails closed.
- Object-storage and Fake Rails leaves; public vhost certificate and certbot renewal units; distinct `object-storage-live-client`/`object-storage-sandbox-client` leaves mapped one-to-one per vault plane (operator/backup `object-storage-client` remains cross-plane privileged material), plus Fake Rails server/client leaves for the internal control vhost.
- Local development PKI.

### Partial

- Renewal is a command, not a timer inside the engine; an external cron/timer must run `pgctl pki renew` and raise `pgctl pki verify` failures.
- A CA rotation is all-or-nothing; there is no staged trust rollover.
- External (operator-managed) storage hosts are described by the plan but their leaves are the operator's responsibility.

### Missing / deferred

- OCSP.
- Per-service certificate isolation on a co-located edge host (host-level least privilege).
- Automatic re-issue on a host rename without an explicit `pki issue`.

### Known risks

- A host that skips `pgctl provision apply` after a leaf rotation keeps the old certificate until restarted; the old chain remains valid until the CA rotates.
- `[tls].rotate = true` left in the document re-rotates on every issue run; it is intended as a one-shot.
- A `self-signed` public mode is refused in production, but a staging deployment can still serve an untrusted vhost.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p pgctl --lib pki
cargo test -p pg-mtls
cargo run -p pgctl -- pki dev --dir /tmp/pki
cargo run -p pgctl -- pki verify --dir /tmp/pki --within-days 0
```

Covered: CA/leaf shape, SAN sets per topology, idempotent issue, renewal window, revocation and CRL, inventory determinism, verification problem codes, dev bundle, storage TLS plan paths and client settings (including every Sentinel host's `redis-client` leaf), the missing-leaf precondition, the `pg-mtls` CN allow-list/CRL handling, and testing-server Ed25519 attestation signing/verification/fingerprint/key-id/rotation-overlap delivery (`pgctl` 544 tests, `pg-deploy-config` 118, `pg-deploy-plan` 284, `pg-provider-policy` 7, `pg-mtls` tests; integrated workspace green on fresh PostgreSQL 18 + Redis).

## 9. Source references

### Design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` section 2.2.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` section 4.
- `design/14-rust-port/05_security_v2.md`, `07_deploy_engine_v2.md`.

### Code paths

- `backend-rs/bins/pgctl/src/pki/**`: CA, catalogue, issue, renew, revoke, inventory, verify, storage plan, dev bundle.
- `backend-rs/bins/pgctl/src/credential_upload.rs`: resolution and upload.
- `backend-rs/crates/pg-deploy-plan/src/systemd.rs`: `credentials_for`.
- `backend-rs/crates/pg-mtls/src/lib.rs`: channel CN allow-list, CRL and client/server configuration.
- `backend-rs/crates/pg-deploy-plan/src/nginx.rs`: public vhost TLS and certbot units.

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/stale-claims-register.md`

## 10. Change history

- 2026-11-03: initial canonical part.
- 2026-12-02: rewritten for `pgctl pki` (ECDSA, intermediate CA, CRL, inventory, storage TLS plan, `LoadCredential` distribution); the OpenSSL `pkiManager` path is retired.
- 2026-12-03 (remote single-server hardening): the topology catalogue issues per-role PostgreSQL client leaves `db-role-<role>` (CN = owner/app/worker/audit/log role) for managed databases; PgBouncer leaves are server+client (it presents `server_tls_cert_file` to PostgreSQL); `crl.pem` is a bundle of the intermediate CRL and a root-issued CRL (`root-crl.pem`, reused while the root key is offline) because PostgreSQL checks CRLs for every chain level, and `pki issue` repairs an incomplete bundle on every deploy.
- 2026-12-06 (DC-13, Patroni/etcd TLS): `topology_specs` adds `patroni-<host>` and `etcd-<host>` server-client leaves per database node when `[storage.postgres] ha = "patroni"`; the storage TLS plan exposes both directories and `--target postgres` uploads each leaf as `server.crt/key` plus `ca.crt/crl.pem` under `/etc/patroni/tls` and `/etc/etcd/tls`. etcd peer/client authentication uses the same leaf, so no separate client identity is needed.
- 2026-12-06 (DC-07, remote Fake Rails control): the `fake-rails` server leaf and `fake-rails-client` client leaf (both already in the topology catalogue) are uploaded by `pgctl provision --target nginx` to `/etc/pg/fake-rails-control/{server.crt,server.key,ca.crt,client.crt,client.key}` only when a core runs on another host. Nginx requires a client certificate on the `/control` vhost (source-restricted to the core IPs); the core verifies the server against `internal-ca.crt` and presents `fake-rails-client`. A missing leaf fails before SSH. The leaf `.crt` files carry the intermediate, so root-only trust stores verify them.
- 2026-12-06 (DC-06, Redis Sentinel TLS): the storage TLS plan gains a `sentinels` section (`storage.redis.ha = "sentinel"`) with one endpoint per selected Sentinel host; `redis_install()` lists `client_cert`/`client_key` under `/etc/pg-redis/tls`; `pgctl provision apply --target redis` uploads the CA, CRL, server leaf and `redis-client` leaf to every Sentinel host (0600 key) and fails closed on a missing leaf before SSH; Sentinel apply/monitor probes and the `tls-client-cert-file`/`tls-client-key-file` directives present the client certificate. The Sentinel listener now uses its own per-Sentinel server leaf; a live multi-host handshake is not exercised in CI.

- 2026-12-17 — Mandatory Sandbox/Fake Rails hosts in SAN/catalogue; Sandbox-only Fake Rails client/control credentials; testing-server Ed25519 attestation key in state backup and token/public key delivered to cores through LoadCredential.
- 2026-12-17 (audit closure) — Attestation delivery extended with config fingerprint/key-id/rotation-overlap public keys and runtime expiry recheck; Fake Rails remote `/control` leaf/allowlists verified; object-storage per-plane KEK keyrings and distinct `object-storage-live-client`/`object-storage-sandbox-client` leaves mapped one-to-one are issued and delivered only to matching cores (operator/backup leaf privileged cross-plane); pre-schema-52 vault layout rebuild/copy documented; no live attested/multi-host run (BLOCKED_EXTERNAL/unrecorded).
