# Remaining Gaps Closure Plan

**Date:** 2026-12-06
**Scope:** the deployment-engine, security and tenant-isolation gaps recorded in
`project-design/parts/07-deploy/09-engine-audit-and-optimization.md`, the fake-rails CPU
investigation and the live verification notes. Historical, UI, Android, Windows and
not-yet-product features (voucher system, journal archive) are out of scope for this pass.

## 1. Inventory and priority

### P0/P1 — deploy engine and runtime

| ID | Gap | Acceptance |
| :--- | :--- | :--- |
| DC-01 | Checkpoints have no config/selection/release fingerprint; `--resume` is never used by default, so a no-op update reissues PKI, re-uploads the release and reinstalls every unit. | A checkpoint records a fingerprint of the effective config, selection, release and schema. `--update` reuses only matching, explicitly safe stages; a changed config/release resets them. A no-op update is measurably faster and still runs storage/firewall/verify. |
| DC-02 | `--only`/`--nodes` do not scope every mutation stage: PKI, storage, firewall, auxiliary, Nginx, migrations and verification can affect unselected tiers/hosts. | Every stage consults the same selection; `--only=admin` does not mint storage/Fake Rails certificates, migrate the database or restart core. A dry-run plan lists the scoped mutations. |
| DC-03 | `LAN_ALLOWED_CIDRS` is shared by SSH and admin/portal vhosts; a hosted runner needs a dedicated SSH source list. | `SSH_ALLOWED_CIDRS` is a first-class config key. Firewall SSH rules use it; admin/merchant/checkout vhosts and `ADMIN_LAN_CIDRS` keep using `LAN_ALLOWED_CIDRS`. Backward compatible when unset. |
| DC-04 | Hosted runners start with an empty known-hosts store and use TOFU. | The workflow restores a `DEPLOY_KNOWN_HOSTS` secret (or a persistent self-hosted store); `--accept-new-host-keys` is only used when no store is supplied. Changed keys always fail. |
| DC-05 | External TLS databases inherit the internal CA and `verify-full`, so an operator-managed TLS database cannot be backed up or migrated. | `database.tls_mode = managed/external/off`, optional `database.ca_cert`, client cert/key and `sslmode`. Managed clusters keep the internal CA; external databases use the configured CA/leaf or the operator's root store. |
| DC-06 | Redis Sentinel hosts on separate machines do not receive the Redis client leaf. | Sentinel hosts receive `redis-client.crt/key` (or the configured client identity), probes use it, and verification fails closed when it is missing. |
| DC-07 | A remote Fake Rails host is refused because the control API binds loopback. | The control API is reachable over an internal-TLS Nginx `/control/` proxy; the core control client trusts the internal CA; the co-located path stays loopback. Config validation accepts the remote topology again. |
| DC-08 | The pre-migration backup failure path has no explicit override. | `--allow-migration-without-backup` (or `MIGRATE_WITHOUT_BACKUP=true`) is refused in production without `--i-know-what-i-am-doing`; the audit row records the override. |
| DC-09 | A dedicated audit cluster drill with a distinct `PG_AUDIT_PASSWORD` is unverified. | A test/lab starts a dedicated audit scratch cluster with its own role/password and the drill passes; the shared-cluster drill keeps passing. |
| DC-10 | PgBouncer pooled `verify-ca` removes the owner/app CN binding. | At minimum, the pooled path is documented as a network-isolation trade-off, and a per-role listener design is specified. If implemented, owner/app/worker each use a listener/cert with `verify-full`. |

### P2 — tenant and topology

| ID | Gap | Acceptance |
| :--- | :--- | :--- |
| DC-11 | `pgw_app_login` is `BYPASSRLS`; merchant isolation is explicit filters. | A merchant-route guard test proves every merchant list declares `__merchant`/`__applications`; the request-scoped `pgw_merchant_rt` design (GAP-092) is documented with a migration path. If implemented, merchant handlers run under a tenant transaction. |
| DC-12 | Sandbox on a separate host can miss Live-to-sandbox reference/blueprint sync. | A control action exports non-secret gateway/fee/guard/commission reference data from Live, rewrites endpoints to Fake Rails, imports it into Sandbox and audits the revision. |
| DC-13 | Patroni/etcd TLS material is never issued/uploaded. | Patroni/etcd leaves are issued, installed under their TLS dirs, and verification checks SAN/EKU and file presence. |
| DC-14 | The deployment topology matrix is not exercised in one gate. | A lab matrix runs single-host, co-located storage, dedicated PgBouncer/audit, IPv6, TLS modes and second-run convergence on disposable hosts. |

## 2. Phases

### Phase 0 — guardrails already landed

- PKI preflight and `--skip-preflight` gate; `DEPLOY_PKI_TAR`/`rotate_certs`.
- Runner key normalization, allowlist validation/no widening, job-local known hosts.
- Shared audit/log writer HBA, backup trigger host/port/scheme, mail sink, communication
  credentials, replica port/IPv6, drill audit password, `--only` guard ordering.
- Fake Rails CPU fix (scenario map/partial index/seeded exclusion).
- Least-privilege HBA: audit/log writer roles only, owner loopback-only.

### Phase 1 — deploy engine (DC-01..DC-08)

1. Add `fingerprint` + `selection` + `release` + `schema` to `UpCheckpoints`; compute a
   stable hash of the effective config/selection/release. Reset on mismatch.
2. Mark stages as `skip-safe` (PKI/build/release/aux/nginx) or `always-run` (storage, firewall,
   migrations, verify, handoff). `--update` uses resume by default; `--no-resume` forces a full
   pass. `--fresh`/`--force-fresh` never resumes.
3. Thread one `Selection` through every stage: `only`, `nodes`, selected hosts/services.
   PKI only issues leaves for selected services; storage/firewall/nginx only act on selected
   tiers/hosts; migrations only run when core/storage is selected.
4. Add `SSH_ALLOWED_CIDRS` with import/validate/firewall/workflow tests. The runner check uses
   it first, then the old LAN list.
5. Add `DEPLOY_KNOWN_HOSTS` restore to the workflow. `--accept-new-host-keys` is added only when
   the store is empty. The store is 0600 and cleaned up.
6. Add external TLS database settings and use them in migrations/backup/drill. Managed mode
   keeps the current internal CA behavior.
7. Add `--allow-migration-without-backup` with the production guard and audit.

### Phase 2 — remote Fake Rails, Redis Sentinel (DC-06, DC-07)

1. Issue a Fake Rails server leaf with the host SANs; configure the Nginx vhost with
   `location /control/ { proxy_pass ...; }` over internal TLS; the co-located URL remains loopback.
2. Add a TLS client to the core control client using the internal CA; verify the Nginx SAN.
3. Deliver the Redis client leaf to Sentinel hosts and extend the Sentinel/PING/ACL tests.
4. Re-enable the remote Fake Rails topology in validation only after the TLS path is tested.

### Phase 3 — tenant and topology (DC-09..DC-14)

1. Add the merchant `ListSpec` guard test and document the RLS request-scope plan. Implement the
   request-scoped tenant path if it can be done without changing every read; otherwise the guard
   and the design are the deliverable.
2. Sandbox blueprint sync: a control action with a dry-run plan, encrypted secret stripping,
   endpoint rewrite, idempotent import and audit revision.
3. Patroni/etcd TLS issuance and verification.
4. Dedicated-audit drill lab.
5. Topology matrix lab.

## 3. Test and rollout gates

- Unit: `pg-deploy-config`, `pg-deploy-plan`, `pgctl`, `backup-daemon-rs`, `fake-rails-rs`.
- Root: `tests/unit` (workflow, launcher, guard, i18n).
- Rust: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  targeted `cargo test`, then the full workspace on a disposable PostgreSQL/Redis.
- Live: one no-op update (timing), one `--only` scoped update, one full update, restore drill,
  sandbox UI/API checks.
- Docs: `project-design` build/check, `git diff --check`, tracker rows with dated evidence.

## 5. Progress

| ID | Status | Evidence |
| :--- | :--- | :--- |
| DC-01 | Implemented | `UpCheckpoints.fingerprint` covers config, source, `--only`, `--nodes`, `--rotate-certs`, portals/UAT; a mismatch or a pre-fingerprint file resets completed stages. `--fresh`/`--force-fresh` always reset. Resume stays opt-in. |
| DC-02 | Partial | A partial edge/portal deploy no longer switches the shared `/opt/pg/current` link; PKI issuance, release upload and nginx convergence are still not per-service scoped. |
| DC-03 | Implemented | `SSH_ALLOWED_CIDRS` model/import/validation; firewall SSH uses it and falls back to `LAN_ALLOWED_CIDRS`; LAN vhosts keep the LAN list; workflow input/runner check. |
| DC-04 | Implemented | `DEPLOY_KNOWN_HOSTS` restore into a 0600 job-local store; `--accept-new-host-keys` only when the store is absent. |
| DC-05 | Implemented | `database.tls_mode` (`managed`/`external`/`off`), `ca_cert`/`client_cert`/`client_key`/`sslmode`; managed keeps the internal CA, external uses operator paths; URL/runtime/backup/migration and validation tests added. |
| DC-06 | Implemented | Sentinel hosts get the `redis-client` leaf and their own `redis-sentinel-<host>` server leaf (no Redis private key copy); apply/monitor probes and `tls-client-cert-file` use it; missing material fails closed. Live multi-host handshake remains a test-matrix item. |
| DC-07 | Implemented | A remote Fake Rails host gets a dedicated internal-TLS `fake-rails-control` Nginx vhost (`nginx_port + 1`, `ssl_verify_client on`, core-source allowlist) that proxies only `/control/`; `pgctl provision --target nginx` uploads the server leaf, CA and `fake-rails-client` leaf, and the firewall plan opens the control port only to core hosts. The core control transport (reads and writes) supports `https:` with internal-CA verification and the client certificate; missing material fails closed before connecting. `seed.run_synthetic` is refused for a remote host. Co-located-only plans are unchanged. |
| DC-08 | Implemented | `--allow-migration-without-backup`, production guarded by `--i-know-what-i-am-doing`. |
| DC-09 | Partial | The drill uses `audit_endpoint`'s user/password and a unit test covers dedicated/shared endpoints; a live dedicated-audit cluster drill remains a lab item. The shared drill passes. |
| DC-10 | Design accepted | PgBouncer pooled `verify-ca` is a documented network-isolation trade-off; a per-role listener design is required to close it. |
| DC-11 | Guard implemented | The merchant `ListSpec` guard test scans every route module and requires `__merchant`/`__owner`/`__applications`; request-scoped RLS remains the long-term design. |
| DC-12 | Planned | Sandbox blueprint sync. |
| DC-13 | Implemented | `pgctl pki` issues `patroni-<host>`/`etcd-<host>` server-client leaves per database node; the storage TLS plan lists both TLS directories; `pgctl provision --target postgres` uploads each leaf as `server.crt/key` plus `ca.crt/crl.pem` under `/etc/patroni/tls` and `/etc/etcd/tls`, skipping the plain PostgreSQL cluster-directory rewrite. Unit tests cover the leaves, directories and fail-closed local material. A live three-node cluster remains a lab item. |
| DC-14 | Planned | Topology matrix lab (needs disposable hosts). |

## 4. Explicit non-goals

- Rewriting the retired TypeScript backends.
- Voucher Provider Management (product feature).
- Android device/OTA testing, Windows Bun quirks, UI shim/composite extraction.
- Historical migrations/backups already lost (GAP-074).
- Automatic archive-based shard repair (future feature).
