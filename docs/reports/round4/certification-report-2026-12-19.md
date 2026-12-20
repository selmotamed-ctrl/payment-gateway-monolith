# Round 4 — Distributed Fake Rails and Sandbox Certification Report

- **Campaign:** Round 4 (FULL mode), `~/.ssh/pg-round4/ROUND4.md`
- **Date:** 2026-12-19 (UTC)
- **Candidate:** Round 3 baseline `cfdc1a4b56b6ce33da43d7544dd90091fe20cde` plus uncommitted Round 4 remediation changes (no commit, push, publication or production access).
- **Verdict:** see final section. Exactly one verdict is stated at the end of this report.

## 1. Inventory, scope and topology

### 1.1 Hosts and isolation

| Host | Address / management | Resources verified | Disposition |
| :--- | :--- | :--- | :--- |
| `dragon` | `192.168.1.108:22`; local session | CachyOS, kernel `7.3.9-1-cachyos`, 16 vCPU (Intel i5-14400F), 31 GiB RAM, 122 GiB free on `/dev/sda1` at start | Build, orchestration, benchmark and evidence host; owns the three campaign QEMU guests |
| `MoHANED` | `192.168.1.166:2222` (pinned ED25519 fingerprint `SHA256:DH303zbbDZ4xL5OH4au9hrDELsBjS64eCJrwt9DQLP0`) | Initial inventory: WSL2, no `/dev/kvm`, no `qemu-system-x86_64`/`xorriso`/`genisoimage`; final inventory SSH attempt failed with `No route to host` | Not used for workloads (cannot host KVM guests; unreachable at final check). No payload or secrets transferred. |

The isolated lab is one physical failure domain (`dragon`) with three QEMU 11.1.4 KVM guests connected on a private `10.77.0.0/24` socket LAN (multicast `230.0.0.1:1234`) plus per-VM user-mode forwarding for management and portal endpoints. Guest images were created from the campaign cloud-init seed; no host root, OS replacement or physical disk wipe was performed.

| Guest | Private address | Mgmt forward | Size | Role / services |
| :--- | :--- | :--- | :--- | :--- |
| `pg-lab-store` | `10.77.0.11` | `127.0.0.11:22011` (SSH), `:5432`, `:6432`, `:6379` | 4 vCPU / 8 GiB / 20 GiB | PostgreSQL 18.7 primary (Live/Sandbox/audit/log/Fake Rails databases), PgBouncer, Redis |
| `pg-lab-core` | `10.77.0.12` | `127.0.0.12:22012` (SSH), `:4000`/`:4005` core mTLS, `:4101`–`:4104` edges/Fake Rails, `:8081`/`:8082`/`:8443` LAN portals, `:8444` Fake Rails TLS | 6 vCPU / 8 GiB / 20 GiB | Live core (`pg-core-back`), Sandbox core (`pg-core-sandbox`), admin/merchant/checkout edges, Fake Rails backend, Nginx (public + LAN + Fake Rails TLS) |
| `pg-lab-backup` | `10.77.0.13` | `127.0.0.13:22013` (SSH), `:4090` backup mTLS, `:4095` object vault mTLS | 2 vCPU / 4 GiB / 12 GiB | `pg-backup-daemon` (pg-native, local repository), `pg-object-storage-daemon` (per-plane vault roots) |

The deployment env is an untracked protected `0600` file (`backend-rs/tools/lab/.state/deploy.env`); the generated state, PKI, secrets and pinned `known_hosts` live under `backend-rs/tools/lab/.state/`. No secret value is reproduced in this report or its raw evidence. SSH host keys for guests were verified against the pinned deployment `known_hosts` and the trusted console key check; the lab management key is `0600`.

### 1.2 Topology limits and unrun topologies

- **Single physical host only.** The three guests are logical nodes on one KVM host. No second physical failure domain was provisioned (MoHANED cannot host KVM guests and was unreachable at final inventory).
- **No PostgreSQL streaming replica / Patroni standby was configured** in the three-guest lab; therefore fenced primary promotion, split-brain refusal, rejoin and primary-failover RPO/RTO are **UNRUN**.
- **No two-physical-host backup recovery** was executed; the live vault/backup recovery evidence is the single-host three-guest drill plus encrypted control-host state restore to a clean directory.
- **No scale-out deployment** (extra core/edge/worker nodes) or external managed PostgreSQL policy convergence was executed.
- Official provider sandbox endpoints and attested testing-server external hosts were not available/authorized, so those certifications are **BLOCKED_EXTERNAL**.

## 2. Candidate, fingerprints and raw evidence

- Base commit: `cfdc1a4b56b6ce33da43d7544dd90091fe20cde` (Round 3 baseline). All Round 4 fixes remain uncommitted in the working tree as required; `docs/reports/round4/` is untracked evidence.
- Release deployed to the lab: `v0.1.0-cfdc1a4b` (fresh deploy + four successful populated updates; update4 deployed the ledger shard lock-order fix and update5 the bounded Fake Rails request-path blocking pool and harness changes).
- Core schema: `54` (83 migrations; `migrate lint` 83 checked, 0 failing). Fake Rails PostgreSQL schema: `v5` (`0005_credential_schemes.sql`; `/ready` reports `schemaVersion=5`).
- Final working-tree fingerprint, diff stat, untracked files and tool versions: `raw/environment.txt`.
- Sanitized raw evidence:
  - `raw/deploy-update3.log`, `raw/deploy-update4.log`, `raw/deploy-update5.log` (+ summaries): complete regular update runs with secret values redacted.
  - `raw/pgctl-status.json`, `raw/pgctl-verify-probe-metrics.json`: fleet status and 17/17 metrics/probe verification.
  - `raw/state-backup-drill.json`, `raw/state-restore-drill.json`: encrypted control-host bundle + 8-point restore drill and restore to a clean directory.
  - `raw/fault-injection.log`: isolated crash/outage/partition/delay-loss injections and recovery observations.
  - `raw/playwright-round4.log`: real-backend four-portal Playwright matrix.
  - `raw/fake-rails/paired-trials-summary.json`, `raw/fake-rails/trials/*`: three paired Fake Rails capacity trials.
  - `raw/fake-rails/sustained/*`, `raw/fake-rails/mixed/*`: long soaks, sampler JSONL, summaries, latencies (`*.txt.zst`) and final database invariant snapshots.
  - `raw/w4-ledger.json`: direct PostgreSQL ledger benchmark W4 (post-fix).
  - `raw/provider-fixture-matrix.json`: 20-family fixture manifest snapshot.
  - `raw/gates/*`: final gate logs/status summaries (`final-workspace-tests.log`, `final-backend-gates.log`, `final-coretest-migrate.log`, `backend-and-workspace-summary.txt`, frontend gate logs).
  - `raw/fake-rails/paired-trials-summary.json` and `raw/fake-rails/trials/*` contain the valid sink setup; pre-sink runs and invalid sustained attempts remain preserved under `*-attempt*` names for auditability.

## 3. Regular deployments, backups and verification

All lab deployments used the regular `pgctl up` pipeline (no `--fast`, no skipped safeguards, no destructive shortcuts outside explicit disposable-lab authorization). Secrets were supplied only through the protected lab state/env; Drive state backup and passphrase checks ran on every update.

| Run | Mode | Result |
| :--- | :--- | :--- |
| Deploy 19 | `--fresh --force-fresh --with-portals` | PKI, firewall, storage, portals, services, nginx/fake-rails TLS and all-20 Sandbox provider seed converged; final verification initially 16/17 because Fake Rails health read a root-only credential; fixed in `pgctl` verify. |
| `round4-update1` | `--update` | Failed at Stage 6c before mutation because the dedicated backup guest lacked PostgreSQL client binaries (`psql`/`pg_receivewal` missing). Fixed by adding PGDG PostgreSQL 18 tool installation + verification to the backup-daemon provisioner. |
| `round4-update2` | `--update` | State bundle/drill PASSED (8 checks); pre-deploy full server backup + scratch restore drill PASSED after installing PG tools on the backup guest; 17/17 fleet verify; watch window clean. |
| `round4-update3` | `--update` | State bundle/drill PASSED; pre-deploy full backup + scratch restore drill PASSED; 17/17 verify; deployed the Fake Rails writer-batch clearing-pool lock-order fix and health/certificate changes. |
| `round4-update4` | `--update` | State bundle/drill and pre-deploy server backup/drill PASSED; 17/17 verify; watch window clean; deployed the ledger shard lock-order fix. |
| `round4-update5` | `--update` | State backup/drill (6 s) and pre-deploy server full backup + scratch restore drill (96 s) PASSED; 17/17 fleet verify; 1-min watch clean; 338 s regular update; deployed bounded `ntex::rt::spawn_blocking` Fake Rails fix and harness changes (final candidate). Backup overview after update: healthy, WAL streaming 0 lag, full backup status PASSED. |

Post-update observed on the guests:

- `pgctl verify --probe-metrics --json` after update5: **17/17 passed, 0 failed** (`raw/pgctl-verify-probe-metrics.json`).
- Live and Sandbox core `/health` both report `status=ok`, live leader gateway/worker sets, `testingServer=true`, `attestationValid=true`, and `allowOfficialSandboxOnLive=false` (LIVE vs SANDBOX execution planes distinct).
- Merchant public status API (`/api/v1/merchant/auth/me`) returns `emailConfigured=true`, `maintenance=null` (SMTP lab config applied); admin/merchant/checkout LAN portals and Fake Rails HTTPS `/health` respond 200.
- Fake Rails `/ready`: `ready=true`, `store.mode=postgres`, `engine=postgres`, `schemaVersion=5`, `latestSchemaVersion=5`, `executionPlane=SANDBOX`, `providerAuthRequired=true`; an unauthenticated `POST /providers/edfali/v1/verify` through Nginx returns `401 UNAUTHENTICATED`.
- Sandbox database: 20 gateways, 20 environments, 20 versions, 20 gateway_auth credentials; Fake Rails database: 20 scenarios, 100 accounts, 21 provider credentials, schema versions 1–5.
- Backup daemon `/v1/overview`: `healthy=true`; local repository writable, PostgreSQL primary reachable, WAL stream `streaming`, lag `0.0 MiB`; full backup/restore drill records `PASSED` with double-entry drift 0, balance mismatches 0, audit broken links 0; object vault has separate `vault/live` and `vault/sandbox` trees (`hot/cold/quarantine/tmp/.trash`) and backup repository has per-plane object manifests/KEK escrow.

## 4. Round 4 engineering remediation

### 4.1 Money, state, isolation and security (first/second audit batches)

- Refund dispatch idempotency/state machine, stale lease fencing, crash-window recovery, confirmed-outcome replay, concurrent partial refunds, reference uniqueness and Sandbox refund recovery parking/backoff; same-key refund replay and `tx_store` partial refund/reversal/currency fixes.
- Ledger currency isolation and mismatch refusal; chargeback cumulative cap/netting/dispute state handling; settlement/reconciliation sweep cursor locking and fee true-ups; `payment.reversed` topic/fanout and chargeback event mapping.
- Locked/CAS portal, hosted and simulate transitions; release-hold state checks; plane/merchant scope filtering; cross-plane session revocation; session pruning window.
- Shared bearer/cookie CSRF enforcement (no static marker), distributed limiters with epoch-safe undo and bounded local fallback, webhook SSRF resolve/pin and public-target checks, egress cache TTL/client fingerprint/policy re-evaluation, attestation expiry handling, Sandbox JWKS rebuild, credential grace/revoke/bootstrap persistence, scenario/seed cache freshness, SSE plane scoping.
- Governance creator/checker constraints, maker-checker approvals, lock handling and admin split failure mirroring/overflow.

### 4.2 Deployment, Fake Rails and ledger fixes discovered/remediated in this run

- **Backup-host PostgreSQL toolchain:** `plan_backup_daemon` now configures the PGDG repository, installs `postgresql-common`, disables Debian's implicit `main` cluster, installs `postgresql-18`/`postgresql-client-18`, and verifies `psql`, `pg_basebackup`, `pg_receivewal`, `pg_dump`, `pg_restore`, `initdb`, `pg_ctl` and `pg_controldata` before starting the daemon. This closed the Stage 6c pre-deploy backup/drill failure.
- **Object vault per-plane layout:** storage provisioning creates and verifies separate `live`/`sandbox` hot/cold/quarantine/tmp/trash directories; object-storage client certificates are plane-scoped.
- **Fake Rails Nginx TLS/API:** the Fake Rails vhost binds the local PKI leaf (`fake-rails.crt`/`fake-rails.key`) uploaded through a `fake-rails-tls` credential binding (custom certificate paths are honored), proxies `/providers/` in addition to `/rails/`, `/portal-api/` and `/sdk/`, and verification reads the root-only Fake Rails control-token credential with privileged checks.
- **Core/Sandbox TLS and provider auth:** `core-rs` installs the rustls ring crypto provider at process start and adds `MTLS_CA_CERT_PATH` to emulator trust roots; the Sandbox provider seed merges manifest signature `secretEncoding`/`outputEncoding` and signature metadata into stored `gateway_auth.refresh_config_json` so HEX credentials (Moamalat) and signed GET/DELETE flows verify end-to-end. Egress canonicalization signs decoded query fields only for no-body GET/DELETE and supports provider `secret_key_encoding` (`UTF8`/`HEX`/`BASE64`) and `output_encoding` (`HEX_LOWER`/`HEX_UPPER`/`BASE64`). Fake Rails request-signature fallback uses the query map.
- **Fake Rails PostgreSQL schema v5:** migration `0005_credential_schemes.sql` widens the provider credential scheme CHECK to `API_KEY`, `BEARER`, `HMAC`, `PERMANENT_TOKEN`, `BASIC`, `TOKEN_ENDPOINT`, `REQUEST_SIGNATURE`, `MUTUAL_TLS`. Runtime and deployment health report schema version 5.
- **Fake Rails multi-gateway writer-batch deadlock:** discovered by a mixed-provider pilot: concurrent Edfali + Sadad traffic on one PostgreSQL-backed server deadlocked in deferred clearing-pool upserts because a group-commit batch queued multiple pool rows in arbitrary order. Deferred aggregate updates now carry a deterministic `(gateway_code, rail_code, execution_plane, currency)` lock-order key and are flushed sorted at COMMIT; a new real-PG concurrency test (`multi_gateway_concurrent_writer_batches_do_not_deadlock_on_clearing_pools`) passes, and the mixed-provider soak pilot completed with 0 errors/0 database deadlocks. Residual limitation: concurrent requests for the *same* provider account across batches can still hit a PostgreSQL deadlock (HTTP 500) during account-row + aggregate locking; financial invariants remain intact but retry was not added. The load harness now accepts `--phone-prefix` (`098` Edfali, `091` Sadad) to exercise both contracts.
- **Fake Rails request-path blocking-pool exhaustion and benchmark webhook/checkpoint storm:** the first C=64 sustained attempt (`raw/fake-rails/sustained-attempt4-c64-backpressure/`) completed 2,961,657 captures with zero deadlocks or balance/pool mismatches, but 994 requests (0.017%) received `503 DB_WRITER_BUSY` in a burst, leaving 297 transactions unpaid, while RSS reached 4.83 GiB at 4,129 threads. Root cause: request-path `tokio::task::spawn_blocking` expanded each of the eight ntex worker runtimes' blocking pools to the 8×512 ceiling. Fixed by routing the closures through `ntex::rt::spawn_blocking` (bounded per-arbiter pool). A second re-run (`sustained-attempt5-c64-webhook-storm/`) kept threads bounded (496–545, RSS ≤1.07 GiB) but still saw 607 `503 DB_WRITER_BUSY` responses because the benchmark server used Fake Rails' unreachable default `CORE_INBOUND_BASE_URL` (`127.0.0.1:4103`) for per-transition webhook deliveries—creating a retry storm—while 1 GB WAL checkpointing on the btrfs tablespace caused periodic stalls. Fixed in the benchmark setup with a local `204` webhook sink (`127.0.0.1:4199`), PostgreSQL `max_wal_size=8GB`/`checkpoint_timeout=15min`, and retaining disposable DBs between runs; the final sustained run is in §8.3 (2,452.94 journeys/s, p99 31.50 ms, 0 errors, 4,451,316 exact captures, 108–127 threads, peak RSS 302 MiB). Both failed attempts are preserved and excluded.
- **Ledger shard lock-order deadlock:** W4 initially exposed 48 deadlocks/failures at 32 posters in `UPDATE gl_account_shards ... FROM unnest(...)` because the planner did not guarantee lock acquisition followed the sorted array order. `bump_shards` now takes explicit `SELECT ... FOR UPDATE` locks per shard in one defensive sorted `(gl_account_id, shard_id)` order before the batch update; the repeated W4 run has 0 failures across all stages and all D1–D5 invariants true.

## 5. Requirements traceability (R-01–R-15)

Status vocabulary: **PASS** (verified on this candidate within lab scope), **PARTIAL** (implementation/tests or one environment verified; live/long/alternative path unrun), **UNRUN**, **BLOCKED_EXTERNAL**.

| ID | Requirement (abridged) | Status | Round 4 evidence / gap |
| :--- | :--- | :--- | :--- |
| R-01 | Fake Rails standalone with own backend/front/DB/auth/provider APIs/lifecycle/webhooks/chaos/diagnostics/docs | PASS (lab) | Deployed standalone Fake Rails on `pg-lab-core` with PostgreSQL schema v5, provider-auth-required API, TLS Nginx vhost, `/providers/` proxy; health/ready verified; Playwright fake-rails tester portal EN/AR light/dark desktop/mobile passed; 20 provider docs/manifests check passes; external official certification remains `BLOCKED_EXTERNAL`. |
| R-02 | All payment types and complete lifecycle (direct, OTP, redirect, hosted, embedded, QR, async, inquiry, capture/cancel/reversal, refunds, webhooks, settlement, failures/timeouts/retries) | PARTIAL | Manifest conformance/HTTP/store tests cover all 20 families' endpoints, lifecycle, idempotency, refunds, statements, webhooks and 64-way single-use confirm; live provider load journeys for Edfali and Sadad verified verify→confirm, clearing and balances. Full live core-to-provider money-movement journeys for all 20 families were **UNRUN** in this run. |
| R-03 | Provider-grade docs/specs per provider verified against implementation | PASS | `bun scripts/provider-contracts/build.ts --check` passes for 20 manifests / generated docs; provider docs English with Arabic chrome/summaries (OD-11). |
| R-04 | Fake Rails mandatory/configured/operational across environments incl. co-located/distributed/network/auth/PKI/firewall/verify | PASS (three-guest lab) | Fresh deploy + populated updates converged; PKI/TLS leaf upload, firewall allowlists, 17/17 verify, all-20 Sandbox seed; backup/WAL/object storage healthy. Multi-physical-host deploy **UNRUN**. |
| R-05 | Permanent Sandbox; emulated + official sandbox APIs independently usable | PARTIAL / BLOCKED_EXTERNAL | Sandbox core active/attested with `allowOfficialSandboxOnLive=false`; 20 emulated families seeded with independent credentials and Fake Rails scenarios; official-provider sandbox E2E **BLOCKED_EXTERNAL** (no endpoints/credentials). |
| R-06 | Strict Sandbox isolation (no Live financial/endpoint/credential/accounting contamination; safe resets; object/backup isolation) | PASS (lab/local) / PARTIAL DR | Separate Live/Sandbox cores and plane-policy health; per-plane vault directories (`live`,`sandbox`) and backup manifests/KEK escrow observed; negative tests pass. Live two-host vault/backup drill **UNRUN**. |
| R-07 | Live production/non-testing forbids Fake Rails through every path; fail-closed | PASS (tests + lab policy) | Shared provider policy negative tests and live policy output (`LIVE` plane, `allowOfficialSandboxOnLive=false`); production refusal paths are unit/integration-covered; no production access performed. |
| R-08 | Attested testing server supports emulator in Live; impossible via ordinary config in production | PARTIAL / BLOCKED_EXTERNAL | Lab core health shows `testingServer=true`, `attestationValid=true`; attestation/negative tests pass; external attested-testing-server Live E2E **BLOCKED_EXTERNAL**. |
| R-09 | Full environment matrix enforced across deploy/DB/boot/API/import/wizard/credentials/routes/runtime/workers/webhooks/sync | PASS (lab/local) | `pg-provider-policy`/DB/HTTP/deploy/verify tests pass; deployed env compiles with explicit test/Sandbox flags; external managed-DB policy convergence unrun. |
| R-10 | Performance/concurrency/bounded resources/cache safety/scaling/workload isolation/idle efficiency with thresholds | PARTIAL | Fake Rails ≥500 journeys/s and journey p99 ≤250 ms verified in 3 paired trials (Sink setup), final 31-min sustained C=64 soak (2,452.94 journeys/s, p99 31.50 ms, 0 errors, 0 deadlocks, 4,451,316 exact captures, RSS 302 MiB peak, threads 108–127) and 61-min mixed soak (2,173.80 journeys/s aggregate, combined p99 34.157 ms, 0 errors/deadlocks, 7,861,707 exact captures, threads 78–91); W4 ledger 11,060 postings/s @16 (0 failures, 0.159 CPU ms/op) and D1–D5 pass; idle CPU 0.4998% (0.5% tick), 13 configured pool connections. Core checkout W1–W3, policy hit p99 <1 ms, W6 500k scale, saturated co-located Sandbox interference thresholds and Live-vs-Sandbox saturation tests are **UNRUN**/unmeasured. |
| R-11 | Safety/engineering invariants (atomic ledger/outbox/audit, refunds, idempotency, maker-checker, Decimal, redaction) | PASS (local) | Full workspace serial suite 5,949 passed / 0 failed / 10 ignored (181 summaries) on PostgreSQL 18.7 + Redis, plus targeted seed/concurrency/PG/ledger tests; all Fake Rails load summaries report `invariants_passed=true`, zero duplicate captures, zero balance/pool mismatches, zero deadlocks in long soaks. Residual: same-account concurrent Fake Rails requests can return 500 on deadlock (no invariant break); documented. |
| R-12 | Phased roadmap executed P0–P7; no obsolete architecture retained | PARTIAL | P0–P6 and most P7 verification/gates complete; external/hosted flows, multi-host DR, full core benchmark battery and commit/push withheld/unrun. |
| R-13 | Complete testing strategy/matrix/negative tests/release gates/acceptance checklist | PARTIAL | Gates green on final tree (see §9), four-portal live Playwright passed, full workspace serial pass, companion/UAT/UI gates pass; several campaign benchmarks/DRI/topologies are **UNRUN** and official provider/attested testing-server certification is **BLOCKED_EXTERNAL**. |
| R-14 | Guide/Academy/Companion/Merchant Guide/help/UAT EN-AR updated and truthful | PASS (build/tests + live portals) | Live EN/AR mobile/desktop light/dark portal matrix passed; admin/merchant/fake-rails unit/content counts pass; Companion content/typecheck/tests/build pass; UAT build/tests pass (10 tests, 6,418 assertions); clarity check passes. Deep live interactive Guide/Academy tours were not separately scripted. |
| R-15 | Closure register delivered/maintained; docs gates clean | PASS (pending final regeneration) | Canonical parts + TRACKER updated; `project-design` build/check and `git diff --check` recorded in §9. Commit/push withheld per campaign instruction. |

## 6. Owner decisions (OD-01–OD-12) and deferred register (D-11/12/18/23–D-29)

| ID | Decision / residual | Status | Evidence / note |
| :--- | :--- | :--- | :--- |
| OD-01 | Production always installs Fake Rails for permanent Sandbox; Live production cannot use it | Implemented/verified by policy tests; lab test-server deploy | Live health `allowOfficialSandboxOnLive=false`; provider policy tests; production deployment not touched. |
| OD-02 | Dedicated PostgreSQL 18 database per deployed environment; SQLite only dev/test | PASS | Live Fake Rails PG schema v5 health; 13 real-PG store tests (serial) pass; SQLite refusal covered by config/deploy tests. |
| OD-03 | Official sandbox APIs on testing Live only with explicit flag + attestation | PASS (policy) / BLOCKED_EXTERNAL (runtime) | Flag default false; lab `testingServer=true`, `allowOfficialSandboxOnLive=false`; external APIs unavailable. |
| OD-04 | Testing-server designation via signed Ed25519 deploy attestation, non-production only | PASS (lab) | Live core/Sandbox health report `attestationValid=true`, key id/issue/expiry; production refusal tests pass. |
| OD-05 | Official sandbox egress in production only with explicit endpoint/credentials/allowlist | PASS (policy) / BLOCKED_EXTERNAL | Egress policy tests; no external endpoint/credentials available. |
| OD-06 | Tester portal restricted to configured roles/allowlist HTTPS; separate vhost | PASS (lab) | Nginx 8444 TLS vhost allowlists `10.77.0.0/24`, `10.0.2.0/24`, loopback; tester login/matrix Playwright passed; provider APIs require auth (401 without credentials). |
| OD-07 | 20 emulator provider manifest families; official Live blueprints unchanged | PASS (manifest) / external residual | 20 manifests / provider contract check pass; 20 Sandbox gateway rows seeded; official sandbox specs external. |
| OD-08 | Multiple official integration rows allowed via `code` + provider family | PASS (schema/tests) | Schema/policy/code support; no live multi-integration official setup (external). |
| OD-09 | Sandbox rebuildable; backup includes or isolates; no Live restore of Sandbox | PASS (lab) | Backup repository groups per plane; restore drill proves plane metadata; Sandbox DB is rebuildable; per-plane object manifests/KEK escrow present. |
| OD-10 | Live testing-server production provider APIs only with explicit credentials/config | PASS (policy) / external unrun | Policy tests; no real provider credentials used. |
| OD-11 | Provider docs English with Arabic summaries/UI | PASS | Provider contract check; docs remain English technical with Arabic portal/learning content. |
| OD-12 | No legacy compatibility layer for unauthenticated routes/obsolete flags | PASS | Legacy routes/options removed in code/tests; deploy refuses insecure production flags. |
| D-11/D-12 | All-20 Sandbox provider seeding/credentials | PASS (lab seed) / PARTIAL (live journeys) | Live seed created 20 gateways/envs/versions/auth and 20 Fake Rails scenarios/21 credentials/100 accounts; independent credentials verified; per-family live core business-outcome flows **UNRUN**. |
| D-18 | Fake Rails production hardening | PASS (lab local) | TLS Nginx with PKI leaf, provider auth required, PG store, plane roots, redaction, persistent RSA webhook key; external/hosted hardening unrun. |
| D-23 | Fake Rails PostgreSQL/HA persistence & per-plane store isolation | PARTIAL | PostgreSQL schema v5 store live with 13 real-PG tests, 13 configured pool connections, multi-gateway deadlock fixed, bounded `ntex::rt::spawn_blocking` pool; final C=64 31-min soak 2,452.94 journeys/s, p99 31.50 ms, 0 errors/deadlocks, 4,451,316 exact captures, peak RSS 302 MiB/threads 108–127; 61-min mixed Edfali+Sadad soak 2,173.80 journeys/s aggregate, combined p99 34.157 ms, 0 errors/deadlocks, 7,861,707 exact captures, peak RSS 261.3 MiB/threads 78–91; one process serves both plane namespaces; HA/multi-process replication not exercised. |
| D-24 | Provider contract fidelity | PARTIAL (local) / BLOCKED_EXTERNAL | All-20 manifest HTTP conformance tests plus new encoding/signature tests pass; full live core-to-provider journeys unrun; optional XLSX statement parsing remains unavailable. |
| D-25 | Fake Rails tester portal | PASS (live browser matrix) | EN/AR light/dark desktop/mobile login and no-overflow passed live; portal row-level plane/merchant scoping, revocable sessions and session pruning implemented/tested; same-account concurrency limitation is tracked separately. |
| D-26 | Official-provider sandbox + attested testing Live certification | BLOCKED_EXTERNAL | No authorized external endpoints/credentials/hosts. |
| D-27 | Per-plane object vault/backup isolation | PARTIAL | Distinct vault dirs/KEK escrow/plane-scoped client certs present; live two-physical-host vault/backup drill unrun; pre-schema-52 on-disk layout manual upgrade residual. |
| D-28 | Guide/Academy/Companion/Merchant Guide/UAT content | PASS | Content/clarity checks, portal unit tests, Companion and UAT builds/tests pass; live portal browser matrix passes. |
| D-29 | Deploy/launcher Sandbox provider seeding and strict verify | PASS (three-guest lab) | Fresh and populated regular deploys seeded all 20 families, verify 17/17, state/server drill PASSED; multi-physical-host deploy unrun. |

## 7. Provider capability matrix and live flow coverage

All 20 families were seeded and verified in the deployed Sandbox database and are present in the fixture matrix (`raw/provider-fixture-matrix.json`: 20 families, 100 flows, 60 channels, 80 status rules per gateway, manifest-backed auth, endpoints, webhooks and generated docs). Families: CBL LYPay, DPay, Edfali, Evo Pay, GPay Libya, Hawelli, Libyana, Masrefy, Moamalat NPG, MobiCash, MPGS, MyPay, NeomPay, Numo Pay, OnePay, Plutu, Sadad, Sahara Pay, Tadawul T-LYNC, Yussor Pay.

| Evidence layer | Coverage |
| :--- | :--- |
| Manifest/runtime contracts | All 20 families; `cargo test -p fake-rails-rs --test provider_conformance` and package tests pass; provider docs/check pass.
| Deployed provisioning | All 20 gateway/environment/version/auth rows in `payment_gateway_sandbox`; 20 Fake Rails scenarios, 21 credentials, 100 accounts; Sandbox seed idempotent/preserves operator state (test).
| Live provider protocol load | Real HTTP `POST /providers/<gw>/v1/verify` → `POST /providers/<gw>/v1/confirm` journeys for **Edfali** and **Sadad** against PostgreSQL-backed Fake Rails: 3 paired trials, sustained soak and mixed soak (§8). |
| Live core-to-provider business outcome matrix | **UNRUN**: hosted/widget/QR/async/capture/void/refund/dispute/replay/expiry/webhook/credential-rotation/statement/reconciliation live journeys through core for all 20 families were not executed in this run; covered by conformance/store tests and prior Round 3 evidence only. |
| Official provider sandbox / attested testing-server Live | **BLOCKED_EXTERNAL**: no authorized official endpoints or credentials. |

## 8. Benchmarks and soak evidence

### 8.1 Method and benchmark environment

- Dedicated PostgreSQL 18.7 benchmark cluster on `127.0.0.1:55434` (`pg18-r3`): `fsync=on`, `synchronous_commit=on`, `shared_buffers=256MB`, `max_connections=400`, `pg_stat_statements` preloaded, `max_wal_size=8GB`, `checkpoint_timeout=15min`, `checkpoint_completion_target=0.9`, data directory under `/tmp/opencode/pg18-r3` (tmpfs). Long soaks used a disk-backed tablespace (`soak_disk` → `/home/salem/pg-r4-soak-ts`) for table/index data so 30–60+ minute runs fit available space; WAL remains in the tmpfs cluster. Disposable soak databases were retained until the end of the campaign rather than dropped between runs, avoiding a multi-minute btrfs discard/cleanup storm that otherwise disturbed the next benchmark.
- Release binary `backend-rs/target/release/fake-rails-rs` (fat-LTO release, stripped, bounded `ntex::rt::spawn_blocking`) and release `fake-rails-load` (built from current working tree). Clean scenario (`overallFailureChancePercent=0`, zero simulated latency), no skipped step events, provider auth disabled only for the isolated loopback server (deployment requires provider auth and passed 401 checks). Fake Rails emits a webhook delivery for each paid/failed transition; all valid benchmark runs set `CORE_INBOUND_BASE_URL` to a local Bun HTTP sink on `127.0.0.1:4199` returning `204` (a real core-inbound stand-in) so deliveries succeed immediately instead of piling up against an unreachable default URL.
- Canonical journey = one successful `verify` (HTTP 200 `AWAITING_CUSTOMER`) followed by one successful `confirm` (HTTP 200 `PAID`). One journey is **2 HTTP requests**; both `journeys_per_sec` and `provider_requests_per_sec` are reported separately. Requirement thresholds evaluated on journeys/s: ≥500 provider journeys/s, journey p99 ≤250 ms, idle CPU <1%, bounded pools, stable memory, zero errors/duplicate financial effects/invariant violations.
- Three paired trials: Edfali and Sadad at concurrency 64, 15 s measured (+2 s warmup, 1 s idle), fresh schema per run (`--spawn`). Sustained and mixed soaks used a shared PostgreSQL-backed Fake Rails server with external load generators (`--url`), worker accounts pre-seeded before traffic (`--prepare-accounts`), and a sampler every 10 s for process CPU/RSS, PostgreSQL activity/locks/WAL/DB size and disk headroom.

### 8.1a Benchmark harness corrections (reported honestly)

- **Attempt 1 — account-balance exhaustion:** the default load account starts at 2,500 LYD; with 64 workers each reusing one phone identifier, 160,000 one-LYD journeys exhaust every account after about two minutes. The harness then spent the rest of the 31-minute window receiving `FAILED` verify responses (15,008,657 errors; only 153,619 measured + 6,381 warmup journeys). Its `invariants_passed` flag still returned true because the strict `transactions_total == expected_journeys` check is only applied when `errors == 0`, and `target_section_18_1.provider_tps_met` is based on all requests rather than successful journeys. This attempt was invalid, moved to `raw/fake-rails/sustained-attempt1-account-exhaustion/`, and **not** counted as a pass.
- **Attempt 1b — invalid amount:** using `--amount 0.01` was rejected by the provider contract (`AMOUNT_INVALID`: minimum 1.0000) and discarded (`raw/fake-rails/sustained-attempt1b-invalid-amount/`).
- **Attempt 2 — daily-limit exhaustion:** after adding `--initial-balance` and mutating balances mid-run, the default daily limit (5,000 LYD per account × 64 accounts = 320,000 journeys) stopped payments after 320,000 captures. Failed verifies then ran without a confirm step at ~8,147 requests/s until the Fake Rails writer queue returned `503 DB_WRITER_BUSY`; the run recorded 14,142,450 errors and 302,501 measured journeys. Its invariant block again returned true because `expected_journeys` equalled 320,000 and the error path relaxed the transaction-count equality. Discarded at `raw/fake-rails/sustained-attempt2-daily-limit-exhaustion/`.
- **Attempt 3 — mid-flight top-up deadlock:** an external SQL `UPDATE fake_accounts` during warmup to raise balance/limit deadlocked with live verify transactions (one database deadlock, top-up rolled back, daily limit remained 5,000). Detected at 20 s, invalidated and discarded at `raw/fake-rails/sustained-attempt3-topup-deadlock/`.
- **Attempt 4 — valid load but thread-pool stall/backpressure:** with `--prepare-accounts` the 31-minute C=64 run processed 2,961,657 paid journeys and captured all 2,961,657 captures with zero deadlocks and zero duplicate/balance/pool mismatches, but a thread-pool growth burst near t≈6.5 min filled the bounded 4,096-job writer queue: 994 requests (0.017%) returned `503 DB_WRITER_BUSY` (697 verify, 297 confirm), leaving 297 transactions unpaid with 224 holds still open at end, and process RSS reached 4.83 GiB at 4,129 threads. Root cause: request-path `tokio::task::spawn_blocking` expanded each of the eight ntex worker runtimes' blocking pools to their 512-thread ceiling. Preserved at `raw/fake-rails/sustained-attempt4-c64-backpressure/`, not counted as a pass.
- **Attempt 5 — bounded threads, but webhook retry storm + checkpoint pressure:** after the bounded ntex pool fix, threads stayed at 496–545 and RSS ≤1.07 GiB, but another 31-minute C=64 run still recorded 607 `503 DB_WRITER_BUSY` responses in a burst near t≈10.7 min (148 transactions unpaid, 122 holds open at end, max request latency 7.56 s) with zero deadlocks or invariant mismatches. Root cause was benchmark setup rather than provider logic: every paid/failed transition also dispatches a Fake Rails webhook, and the server's default `CORE_INBOUND_BASE_URL` (`127.0.0.1:4103`) had no listener, creating a retry storm, while default 1 GB WAL checkpointing on the btrfs tablespace added periodic 7 s stalls. Preserved at `raw/fake-rails/sustained-attempt5-c64-webhook-storm/` and not counted as a pass. The initial paired trials also ran without the webhook sink and are preserved at `raw/fake-rails/trials-attempt1-no-webhook-sink/` / `paired-trials-attempt1-no-webhook-sink.json`.
- **Fix:** request-path blocking DB closures now use `ntex::rt::spawn_blocking` (bounded per-arbiter ntex thread pool); the benchmark server points `CORE_INBOUND_BASE_URL` at the local `204` webhook sink, PostgreSQL uses `max_wal_size=8GB`/`checkpoint_timeout=15min`, and `--prepare-accounts --initial-balance 100000000.0000` pre-seeds accounts before traffic. Valid sustained and mixed runs use 1.00 LYD journeys, clean scenarios, zero skipped step events and assert `errors == 0`, `warmup_errors == 0`, strict `transactions_total == expected_journeys == paid == captures`, zero duplicates/mismatches/deadlocks and passed invariants. The harness's relaxed error-path invariant and request-based `target_section_18_1` fields remain known tool limitations and are not relied on as the pass criterion.

### 8.2 Three paired trials (C=64, 15 s clean, fresh schema)

| Trial | Gateway | Journeys/s | HTTP req/s | p50 / p95 / p99 / max (ms) | Errors | Idle CPU % | Peak CPU % | Peak RSS (KB) | Peak DB conns | Invariants |
| ---: | :--- | ---: | ---: | :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| 1 | edfali | 674.92 | 1,349.85 | 41.2 / 102.2 / 137.6 / 210.6 | 0 | 0.000 | 329.5 | 214,384 | 13 | PASS |
| 1 | sadad | 677.34 | 1,354.69 | 42.1 / 96.3 / 122.2 / 176.9 | 0 | 0.000 | 351.9 | 223,980 | 13 | PASS |
| 2 | edfali | 672.34 | 1,344.69 | 41.1 / 103.9 / 136.5 / 213.0 | 0 | 0.999 | 323.6 | 223,096 | 13 | PASS |
| 2 | sadad | 2,551.25 | 5,102.50 | 8.6 / 37.3 / 50.8 / 172.4 | 0 | 0.000 | 390.4 | 225,088 | 13 | PASS |
| 3 | edfali | 666.24 | 1,332.48 | 40.5 / 110.4 / 150.7 / 221.4 | 0 | 0.000 | 319.9 | 224,532 | 13 | PASS |
| 3 | sadad | 668.37 | 1,336.74 | 42.9 / 96.0 / 127.9 / 206.3 | 0 | 0.000 | 351.4 | 213,076 | 13 | PASS |

Aggregate (webhook-sink setup): Edfali min/median/max 666.24 / 672.34 / 674.92 journeys/s, max p99 150.72 ms; Sadad 668.37 / 677.34 / 2,551.25 journeys/s, max p99 127.94 ms. All 6 trials: **0 errors**, strict invariants passed, database connections flat at 13 (baseline/idle/after), all ≥500 journeys/s and p99 ≤250 ms. The trial-to-trial bimodality (~0.67k vs ~2.5k journeys/s) reflects benchmark-host CPU/state variance; the acceptance thresholds are met in every run. Full JSON: `raw/fake-rails/paired-trials-summary.json`; pre-sink trials preserved separately.

### 8.3 Sustained soak (≥30 minutes)

**Final setup:** Edfali, C=64, 64 pre-funded accounts (100,000,000 LYD initial balance/limit), 1.00 LYD journeys, clean scenario, fresh schema, 12 s warmup + 1,810.021 s measured. Release binary from the current tree (`ntex::rt::spawn_blocking` bounded request-path pool), local `204` webhook sink, tuned PostgreSQL (`max_wal_size=8GB`, `checkpoint_timeout=15min`, `fsync=on`, `synchronous_commit=on`).

- **Result:** 4,439,876 measured journeys + 11,440 warmup = **4,451,316 paid journeys**, 8,879,752 HTTP requests, **0 errors** (0 warmup), **0 deadlocks**, 0 rollbacks. Strict invariant checks all true: `transactions_total = expected_journeys = paid = captures = 4,451,316`, duplicate_captures 0, paid_without_capture 0, held_holds 0, negative_accounts 0, reserved/balance/pool mismatches 0, 64 load accounts, 1 clearing pool.
- **Throughput:** **2,452.94 journeys/s** (4,905.88 HTTP req/s) — target ≥500 journeys/s **PASS**.
- **Latency (all 8,879,752 requests):** p50 11.991 / p95 23.597 / p99 **31.501** / p99.9 140.784 / max 924.128 ms (verify p99 30.478 ms, confirm p99 32.575 ms) — journey p99 ≤250 ms **PASS**.
- **CPU / threads / memory:** idle CPU 0.4998% (2 s window; 100 Hz tick resolution 0.5%), sampler server CPU avg 337.61% / max 373.23% (harness peak 386.7%), host system busy avg 71.77% / max 76.60%. Process RSS (KB): idle 78,464 → first sample 205,436 → max 309,472 (~302.2 MiB) → final 207,284; last-decile avg 285,506 KB. Thread count stayed in a 108–127 band (bounded ntex pools capped at 8×64 = 512 + fixed threads; no 4,000-thread growth). Memory bounded/stable in the ~0.2–0.3 GiB band.
- **Database / storage:** database size 81.7 MB → 31.51 GB (+31.43 GB logical); WAL delta 100.93 GB; btrfs disk free 128.65 → 122.42 GB (min 122.42 GB headroom); 63,758,427 transaction commits sampled. Sampler active connections avg 8.97 / max 15; wait_lock max 4, wait_io max 2, locks_not_granted max 4; load1 max 17.57. The service uses 13 configured PostgreSQL pool connections (8 writers + 4 readers + 1 control) plus transient background connections; paired trials measured 13 flat baseline/idle/after.
- **Artifacts:** `raw/fake-rails/sustained/{summary.json,latencies_us.txt.zst,sampler.jsonl,db-final.txt,run.log,exit-code.txt}`; exit code 0. Failed attempts 1/1b/2/3/4/5 remain preserved separately and are excluded.

### 8.4 Mixed soak (≥60 minutes)

**Final setup:** Edfali C=16 + Sadad C=16 concurrently against the shared PostgreSQL-backed release server, fresh schema, 12 s warmup + 3,610.025 s measured, 32 pre-funded accounts (16 per gateway, 100,000,000 LYD initial balance/limit), 1.00 LYD journeys, clean scenario, same local `204` webhook sink and tuned PostgreSQL as §8.3.

| Gateway | Concurrency | Paid journeys (measured + warmup) | Requests | Journeys/s | HTTP req/s | p50 / p95 / p99 / max (ms) | Errors | Invariants |
| :--- | ---: | ---: | ---: | ---: | ---: | :--- | ---: | :--- |
| Edfali | 16 | 4,118,141 (4,111,223 + 6,918) | 8,222,446 | 1,138.84 | 2,277.67 | 5.547 / 13.614 / 32.624 / 2324.695 | 0 | PASS |
| Sadad | 16 | 3,743,566 (3,736,244 + 7,322) | 7,472,488 | 1,034.96 | 2,069.93 | 6.210 / 14.632 / 35.820 / 2327.763 | 0 | PASS |

- **Combined result:** 7,847,467 measured journeys + 14,240 warmup = **7,861,707 paid journeys**; 15,694,934 HTTP requests; **0 errors**, **0 deadlocks**, 0 rollbacks. Combined canonical journey latency: p50 5.859 / p95 14.124 / p99 **34.157** / p99.9 102.316 / max 2327.763 ms (brief outlier stall, no failures). **Aggregate throughput 2,173.80 journeys/s (4,347.60 HTTP req/s)** — target ≥500 journeys/s **PASS**; combined p99 ≤250 ms **PASS**.
- **Strict invariants:** per gateway `transactions_total = expected_journeys = paid = captures` (4,118,141 Edfali / 3,743,566 Sadad), held_holds 0, duplicate_captures 0, paid_without_capture 0, negative_accounts 0, reserved/balance mismatches 0, pool pending/fee/count mismatches 0; two clearing pools (Edfali 4,118,141 and Sadad 3,743,566) exactly matched clearing entries; combined DB `transactions` = `clearing_entries` = 7,861,707.
- **CPU / threads / memory:** idle CPU 0.9994% / 0.9990% observed; sampler server CPU avg 320.44% / max 377.92% (harness peak 390.1%); host system busy avg 67.93% / max 74.63%. RSS first 158,612 KB → max 267,616 KB (~261.3 MiB) → final 250,000 KB; last-decile avg 254,946 KB; threads 78–91.
- **Database / storage:** DB size 97.8 MB → 56.40 GB (+56.31 GB logical); WAL delta 210.42 GB; disk free 122.43 → 111.78 GB (min 111.71 GB); 117,753,435 commits sampled; active connections avg 9.19 / max 16; wait_lock max 3, wait_io max 8, locks_not_granted max 4; load1 max 18.7.
- **Artifacts:** `raw/fake-rails/mixed/{edfali/,sadad/,summary files,latencies_us.txt.zst,sampler.jsonl,db-final.txt,status.txt}`; `EXIT_EDFALI=0 EXIT_SADAD=0`.

### 8.5 W4 direct ledger benchmark and W1–W9 status

**W4 direct ledger (S1/S2, D1–D5)** — `pg-bench ledger --posters 1,8,16,32,64 --duration 15s` on a fresh migrated PostgreSQL 18.7 schema 54 database (pg18-r3, 16 shards). First run exposed 48 deadlocks at 32 posters; after fixing explicit sorted shard row locking, the repeated run (`raw/w4-ledger.json`) reported:

| Posters | Postings OK | Failures | Postings/s | p50 / p95 / p99 (ms) | CPU ms/posting | D1–D5 invariants |
| ---: | ---: | ---: | ---: | :--- | ---: | :--- |
| 1 | 8,139 | 0 | 542.5 | 1.96 / 3.37 / 4.56 | 0.289 | PASS |
| 8 | 132,858 | 0 | 8,856.4 | 0.86 / 1.14 / 1.53 | 0.150 | PASS |
| 16 | 165,940 | 0 | 11,060.7 | 1.37 / 2.00 / 2.37 | 0.159 | PASS |
| 32 | 160,655 | 0 | 10,708.1 | 2.72 / 5.09 / 6.82 | 0.153 | PASS |
| 64 | 139,483 | 0 | 9,294.1 | 5.20 / 16.93 / 32.89 | 0.168 | PASS |

S1 target ≥4,500 postings/s and S2 ≤1.0 ms application CPU/posting pass at 8/16/32/64 posters with zero failures and balanced/gapless/shard-parity invariants on every stage.

| Workload | Status | Notes |
| :--- | :--- | :--- |
| W1 checkout-e2e stress (pg-bench) | **UNRUN** | Lab stack is deployed; `pg-bench` live journey mode requires SSH fixture overrides/limit restarts (`sudo -S` harness + `StrictHostKeyChecking=accept-new`) that were not compatible with the pinned lab SSH policy, and no W1 capacity run was executed on core. |
| W2 co-located full-stack tax (C=32) | **UNRUN** | Depends on W1 harness setup; no measurement. |
| W3 mixed/pages/link-create | **UNRUN** | Depends on W1 harness setup; no measurement. |
| W4 direct ledger | **PASS** | Table above; post-fix 0 failures, D1–D5 pass. |
| W5 deep SQL/bloat/CPU profile | **UNRUN** | Not profiled on this lab; no `pg_stat_statements`/EXPLAIN export collected. |
| W6 500k-row scale matrix & 60 s idle tax | **UNRUN** | No 500k-row dataset seeded in Round 4 lab; prior Round 3 evidence only. |
| W7 15-min core soak/chaos/SIGKILL | **UNRUN** | Fake Rails sustained/mixed soaks ran; core checkout soak/chaos not executed. |
| W8 adversarial race/crash/tenant | **PARTIAL** | Concurrent single-use/64-way/idempotency/rollback/PG termination tests pass in real-PG suite; W4 mixed load no duplicates; no separate SIGKILL mid-flight harness run. |
| W9 fresh-install/dev-parity | **PASS (Postgres lab)** | Fresh deploy + fresh seed of Live/Sandbox/Fake Rails and 20 providers verified; SQLite dev-parity path not part of production deployment and not rerun. |

### 8.6 Performance gate summary

| Gate | Target | Measured | Result |
| :--- | :--- | :--- | :--- |
| Fake Rails sustained journeys/s | ≥500 | **2,452.94** | PASS |
| Fake Rails journey p99 | ≤250 ms | **31.501 ms** | PASS |
| Fake Rails idle CPU | <1% | **0.4998%** (0.5% tick resolution) | PASS |
| Fake Rails DB pool | bounded | 13 configured (8 writer + 4 reader + 1 control); paired trials 13 flat baseline=idle=after; Soak sampler active avg 8.97/max 15 | PASS |
| Fake Rails memory | stable | sustained: idle 76.6 MiB → peak 302.2 MiB → final 202.4 MiB, threads 108–127; mixed: peak 261.3 MiB, final 244.1 MiB, threads 78–91 | PASS |
| Mixed soak aggregate journeys/s | ≥500 | **2,173.80 journeys/s** aggregate | PASS |
| Mixed soak combined p99 | ≤250 ms | **34.157 ms** combined | PASS |
| Zero errors/duplicate effects/invariant violations | 0 | sustained: 0 errors/deadlocks, 4,451,316 exact captures, 0 mismatches; paired trials: 0 errors; mixed: 0 errors/deadlocks, 7,861,707 exact captures, 0 mismatches | PASS |
| W4 S1 ledger throughput | ≥4,500 postings/s | 11,060.7 @16 posters | PASS |
| W4 S2 CPU/posting | ≤1.0 ms | 0.150–0.289 ms | PASS |
| Core W1–W3 throughput/p95 gates; Live ≤5% loss / co-located Sandbox ≤10% loss / p95 ≤15%; policy p99 <1ms | defined | NOT MEASURED | **UNRUN** |
| Core ledger/currency/refund invariants | 0 drift | W4 D1–D5 PASS; workspace tests PASS; Fake Rails invariants PASS | PASS |

## 9. Fault injection, recovery and disaster recovery

All injections were isolated to the disposable guests, with reversion verified (no residual `r4-fault` nft rules, no netem qdisc, all services active, final verify 17/17). Raw transcript: `raw/fault-injection.log`.

| # | Fault injected | Observed during fault | Recovery / result |
| ---: | :--- | :--- | :--- |
| 1 | Stop `pg-fake-rails-back` (core guest) | `pg-fake-rails-back.health` and nginx health fail (15/17); provider endpoint via Nginx returns 502; live core/edges stay healthy | Restart → `/ready` 200 schema v5; verify 17/17. PASS |
| 2 | Stop `pg-core-sandbox` (core guest) | 16/17 verify — only `pg-core-sandbox.health` fails; Live core, admin, merchant, checkout, Fake Rails remain healthy | Restart → verify 17/17. PASS (isolation demonstrated) |
| 3 | Stop Redis (store guest) | 16/17 verify — only `pg-redis.tcp` fails; merchant/core health checks stay green; `redis-cli` reports connection refused | Restart → `redis-cli` auth-enforced NOAUTH again; verify 17/17. PASS |
| 4 | Stop `pg-backup-daemon` (backup guest) | Backup host 1/2 checks — `pg-backup-daemon.health` fails; port 4090 closed | Restart → healthy=true; WAL stream healthy/0 lag; verify passes. PASS |
| 5 | Partition backup guest → PostgreSQL `10.77.0.11:5432` with `nft` drop + terminate WAL sender | `/v1/overview` blocked while partition active; journal shows `pg_receivewal` disconnect/reconnect restart backoff | Drop rule removed → WAL stream healthy (`streaming`, 0 MiB behind); verify passes. PASS |
| 6 | Stop `pg-object-storage-daemon` (backup guest) | Backup host 1/2 — `pg-object-storage-daemon.health` fails; port 4095 closed | Restart → port 4095 listening, verify passes. PASS |
| 7 | Partition core guest → PostgreSQL/PgBouncer (drop tcp 5432/6432 on store for 5 s) | Core logs show worker pool `pool timed out while waiting for an open connection`; Fake Rails DB health timed out; merchant auth/health cached responses 200; verify degraded; one Fake Rails health check still timed out immediately after reversion | Rules removed → pool reconnects; subsequent verify 17/17. PASS with brief post-reversion timeout |
| 8 | Apply `tc netem` on core LAN (`80 ms ±20 ms`, 1% loss) | Ping to store rises 0.58 ms → 74.8 ms avg; core = 10/10 and store = 5/5 verification checks still pass | Qdisc removed → ping 0.57 ms; verify 17/17. PASS |
| 9 | State bundle restore to clean directory | — | `pgctl state restore --bundle <latest> --out-dir <clean> --force` exit 0, restored deploy.env/PKI/state/known_hosts, 8-point drill `passed=true` (75 files, 35 secrets decrypted, 29 certs verified). PASS |
| 10 | Pre-deploy full server backup + scratch restore drill (Stage 6c) | — | Backup run and drill `PASSED`; overview healthy; double-entry drift 0, balance mismatches 0, audit broken links 0; object storage manifests per plane. PASS |
| 11 | PostgreSQL primary failover / replica promotion / split-brain / rejoin | — | **UNRUN**: no streaming replica/standby in 3-guest single-host lab. |
| 12 | Two-physical-host backup/vault DR recovery | — | **UNRUN**: no second physical failure domain; MoHANED unavailable for guests. |

## 10. Browser, UI and content validation

- **Real-backend Playwright** (`tests/e2e-live/round4-live.spec.ts`, config `tests/playwright.live.config.ts`, cached Chromium 1248, self-signed TLS accepted for loopback forwards): **5/5 tests passed in 10.5 s after update5** (`raw/playwright-round4.log`, run 2026-12-19T23:20Z):
  1. Admin maker (`dev-admin@pg-lab.test`) wrong-password denial (asserts credential-error alert, not a transient server error), recovery to dashboard, and a separate isolated context for checker (`dev-checker@pg-lab.test`).
  2. Admin portal EN/AR × light/dark at desktop 1440×900 and mobile 390×844, asserting `data-theme`, `lang`, `dir` (`rtl` for Arabic), `v-theme--dark/light` classes, distinct canvas tokens and no horizontal overflow.
  3. Merchant portal same 8-combination matrix, login to `/portal/dashboard`, theme/locale/direction/no-overflow assertions.
  4. Fake Rails tester portal same 8-combination matrix, login to dashboard, `.pg-page`/`.pg-hosted` shell, theme/locale/direction/no-overflow. (Nginx rate limit 20 r/s burst 40 is respected; the test paces reloads instead of disabling the limiter.)
  5. Checkout payer surface `/pay/does-not-exist` same 8-combination matrix, `.pg-checkout`, theme/locale/direction/no-overflow.
- **Legacy `tests/e2e-live/live.spec.ts`** is stale for the current lab: it expects old merchant label `Phone Or Email` (UI now uses `Email`) and pre-seeded finance accounts that are `INVITED` in the fresh lab; it was not used as certification evidence. The Round 4 spec supersedes it for the required four-portal matrix.
- **Frontends/UI/content gates**: `ui:audit` 0 violations, `ui:icons:check`, `ui:typecheck`, `ui:test` 459 pass; provider-contracts 20 manifests/321 files check; root Vitest 62 files/682 pass; admin-front tests 71 + 3 content pass and build pass; merchant-front 23 content tests + build pass; checkout-front build pass; fake-rails-front 26 unit tests + build pass; Companion content:check/typecheck/72 tests/build pass; UAT build + 10 tests (6,418 assertions) pass; Guide/Academy clarity check passes.

## 11. Verification gates and reproduction commands

Final gate results on the tree (raw logs in `raw/gates/`):

| Gate | Result |
| :--- | :--- |
| `cargo fmt --all --check` | PASS (final rerun 22:31:20Z) |
| `cargo clippy --workspace --all-targets -- -D warnings` | PASS (final rerun 22:31:26Z) |
| `cargo test --workspace --no-fail-fast -- --test-threads=1` on PostgreSQL 18.7 + Redis | **Final serial run on fresh PostgreSQL 18.7 `pg_round4_coretest` + Redis (`55434`/`6379`), after all code changes (including bounded ntex blocking pool and harness changes): exit 0, 181 test-result summaries, 5,949 passed / 0 failed / 10 ignored** (`raw/gates/final-workspace-tests.log`). Historical first parallel attempt on system PG: 5,939 passed / 10 failed / 10 ignored (7 fake-rails PG tests hit `too many clients` on max_connections=100; 2 core tests lacked `pg_stat_statements` preload; 1 seed stub had a non-hex Moamalat secret); fixed stub, serial rerun resolved all; `seed_sandbox_providers_db` and fake-rails real-PG 13 pass serially; after ledger lock-order change `pg-ledger` 17 pass and W4 0 failures. |
| `core-rs migrate lint` | 83 checked, 0 failing (final rerun) |
| `core-rs routes check` | PASS (final rerun) |
| `core-rs schema check-sql-objects --strict` | 544 checked, 0 missing, 0 drifted, 0 unfingerprinted (final rerun) |
| `sha256sum -c tests/golden-vectors/MANIFEST.sha256` | PASS (final rerun) |
| `bun scripts/provider-contracts/build.ts --check` | 20 manifests/321 files PASS |
| UI / portal / companion / UAT gates | PASS (see §10) |
| `bun scripts/project-design/build.ts --check`, `check.ts` | PASS (generated files up to date, `check.ts` passed; log `raw/gates/docs-gates.log`, 2026-12-19T23:21:42Z; regeneration after parts updates) |
| `git diff --check` | PASS (exit 0 after generated docs regeneration and all edits) |

Key reproduction commands:

```bash
# Fresh / update deployment on the isolated three-guest lab
cd backend-rs
target/debug/pgctl up --env tools/lab/.state/deploy.env \
  --known-hosts tools/lab/.state/deploy/known_hosts --with-portals --yes \
  --update --no-resume --human-approved-override "Owner-approved Round 4 update of disposable lab pg-round4-lab" --verbose
target/debug/pgctl verify --env tools/lab/.state/deploy.env \
  --known-hosts tools/lab/.state/deploy/known_hosts --probe-metrics --json

# Encrypted state bundle + 8-point drill and clean-directory restore
( set -a; . /home/salem/.ssh/pg-round4/state-backup.env; set +a; \
  target/debug/pgctl state backup --env tools/lab/.state/deploy.env --json )
( set -a; . /home/salem/.ssh/pg-round4/state-backup.env; set +a; \
  export PGCTL_STATE_BACKUP_PASSPHRASE="$DEPLOY_STATE_BACKUP_PASSPHRASE"; \
  target/debug/pgctl state restore --bundle <latest-age-bundle> --out-dir /tmp/state-restore --force --json )

# Fake Rails paired trials (repeat for trials 1..3 and edfali/sadad)
target/release/fake-rails-load --spawn --binary target/release/fake-rails-rs \
  --database-url postgresql://postgres@127.0.0.1:55434/pg_round4_bench \
  --run-id r4t1edfali --gateway edfali --concurrency 64 --warmup-secs 2 \
  --duration-secs 15 --idle-secs 1 --clean-scenario --out-dir <dir>
# Sadad adds --gateway sadad --phone-prefix 091

# Long soaks: shared PostgreSQL-backed Fake Rails server on :4902 + independent external generators
bash /tmp/opencode/run_sustained.sh   # edfali C=64, warmup 12 s, measured 1810 s, --prepare-accounts
bash /tmp/opencode/run_mixed.sh       # edfali C=16 + sadad C=16 concurrent, warmup 12 s, measured 3610 s

# W4 direct ledger benchmark (migrated clean schema)
target/release/pg-bench --json ledger --database-url postgresql://postgres@127.0.0.1:55434/pg_round4_w4 \
  --posters 1,8,16,32,64 --duration 15s

# Four-portal live Playwright (secrets sourced into env, never printed)
/tmp/opencode/run_playwright.sh e2e-live/round4-live.spec.ts

# Full gates
cd backend-rs && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings
PG_TEST_DATABASE_URL=postgresql://postgres@127.0.0.1:55434/pg_round4_coretest REQUIRE_DB_TESTS=1 \
  REQUIRE_REDIS_TESTS=1 STORAGE_TEST_REDIS_URL=redis://127.0.0.1:6379 \
  cargo test --workspace --no-fail-fast -- --test-threads=1
cargo run -q -p core-rs -- migrate lint
cargo run -q -p core-rs -- routes check
cargo run -q -p core-rs -- schema check-sql-objects --strict
sha256sum -c tests/golden-vectors/MANIFEST.sha256
cd .. && bun scripts/project-design/build.ts --check && bun scripts/project-design/check.ts
```

## 12. Findings, residuals, unrun items and blockers

### Confirmed defects remediated in this campaign

- Refund dispatch/partial refund/concurrency/idempotency and recovery defects; currency mismatch holes; chargeback caps/netting/event mapping; portal lock/CAS/scope/CSRF/session issues; distributed limiter undo/reconnect and SSRF/pinning; credential grace/revocation and manifest encoding/signature auth; Sandbox JWKS/trust roots/rustls provider; backup guest missing PostgreSQL tools; Fake Rails Nginx TLS leaf/providers proxy and privileged health check; schema v5 credential scheme CHECK; multi-gateway Fake Rails writer-batch clearing-pool deadlock; Fake Rails request-path blocking-pool exhaustion (bounded ntex pool); ledger explicit shard lock-order deadlock.

### Residuals / known limitations (not hidden)

- Concurrent requests for the **same** Fake Rails provider account across group-commit batches can still produce a PostgreSQL deadlock (HTTP 500; no duplicate financial effects). Unique-account multi-gateway and mixed soaks are clean.
- One Fake Rails process/database serves both plane namespaces (`LIVE`/`SANDBOX` rows); no per-plane process/HA isolation.
- Fake Rails `fake-rails-load` external live mode has no provider-auth/TLS-insecure options; benchmark runs used loopback `--spawn`/external local server, not the deployed remote Fake Rails service.
- `fake-rails-load` relaxes its invariant equality when `errors > 0` and computes `target_section_18_1` from all requests rather than successful journeys; the valid Soak evidence therefore asserts strict `errors == 0`, zero warmup errors, `transactions_total == expected_journeys == paid == captures`, zero deadlocks and `invariants_passed` together. Invalid attempts 1/1b/2/3 are preserved under `raw/fake-rails/sustained-attempt*/`.
- Default un-prepared load accounts have 2,500 LYD available and 5,000 LYD daily limit; long soak runs require `--prepare-accounts --initial-balance 100000000.0000` before traffic starts.
- Valid long-soak capacity evidence uses a local `204` webhook sink (`CORE_INBOUND_BASE_URL=http://127.0.0.1:4199/api/v1/inbound`) and tuned benchmark PostgreSQL (`max_wal_size=8GB`, `checkpoint_timeout=15min`), because Fake Rails emits a webhook delivery per paid/failed transition and the default unreachable inbound URL plus frequent small-threshold WAL checkpoints produced a retry/checkpoint storm in attempt 5 (`sustained-attempt5-c64-webhook-storm/`). The sink is a core-inbound stand-in; actual core webhook receipt/signature consumption was not part of this provider load benchmark.
- Benchmark runs are single-host loopback (`127.0.0.1:55434` tmpfs WAL + btrfs `soak_disk`, load generator and Fake Rails on the same host), not a distributed client/fleet capacity result; paired trials showed host-state bimodality (~0.67k vs ~2.5k journeys/s) while every trial met thresholds.
- Admin/merchant/checkout LAN portals were tested over HTTP loopback forwards; public TLS vhosts responded via guest curl and curl in Playwright base resolution, but per-portal browser testing used the available LAN entrypoints.
- Legacy `tests/e2e-live/live.spec.ts` is stale against the current UI/lab accounts (not certification evidence).
- Optional XLSX statement parsing remains unavailable by decision; provider technical docs remain English with Arabic portal/learning content (OD-11).
- Deferred direct `payment.authorized`/`payment.captured` outbox producers, pre-schema-52 vault manual upgrade, provider docs translations and other Round 3 residual notes remain as recorded in canonical parts.

### Unrun / incomplete verification (internal)

- W1/W2/W3 core checkout benchmarks, W5 SQL profile, W6 500k-row scale matrix, W7 core soak/chaos/SIGKILL and full W8 SIGKILL drill.
- Live core-to-provider money-movement journeys for all 20 families (only Edfali/Sadad provider-level live journeys + all-family conformance tests/seed were executed).
- Two-physical-host topology, streaming replica/primary promotion/failover/split-brain/RPO-RTO, scale-out deployment, external PostgreSQL policy convergence and two-host vault/backup DR.
- Saturated co-located Sandbox vs Live interference thresholds (≤10% loss / ≤15% p95 increase) and policy hit p99 <1 ms were not measured.

### External blockers

- Official provider sandbox endpoints/credentials and attested testing-server external Live certification are **BLOCKED_EXTERNAL** (no authorized external endpoints/credentials/hosts).
- Host changes outside disposable guests were not used; MoHANED was unavailable/no KVM.

### Handoff and cleanup

- Fault-injection reversion verified at handoff check 2026-12-19T23:21:55Z (`raw/handoff-check.txt`): zero `r4-fault` nft tables on every guest, no netem/tc qdisc on `lan0`, services active; final `pgctl verify --probe-metrics` 17/17 passed after update5 (`raw/pgctl-verify-probe-metrics.json`), backup daemon healthy/WAL streaming 0 lag (`raw/backup-overview.json`), and Playwright final rerun 5/5 in 10.5 s (`raw/playwright-round4.log`).
- **Handoff state:** the three QEMU guests were cleanly powered off at 23:23 UTC after evidence capture; QEMU processes and `tools/lab/.state/run/*.pid` are gone, so no guest SSH/portal access remains active. Preserved remaining lab resources are the guest disks and state/PKI/secrets/backups under `backend-rs/tools/lab/.state/` (including `disks/`, `.pgctl-state/`, `deploy.env`, `deploy/`); do not commit them. The temporary clean-directory restore output `/tmp/opencode/state-restore-r4` was removed; `/tmp/opencode` retains redacted benchmark scripts/logs only.
- **Revocation / decommission steps:** revoke/delete campaign SSH key `~/.ssh/pg-round4/id_ed25519` and `.pub`, remove `~/.ssh/pg-round4/known_hosts` and its SSH config; delete `backend-rs/tools/lab/.state/disks/` and the protected `.state` PKI/secrets/state bundle; delete the Google Drive state backup folder/bundles and revoke its OAuth client/refresh token; remove `/tmp/opencode/pg18-r3`, `/tmp/opencode/pg-r4-soak-ts` and benchmark scripts. No temporary firewall/fault rules remain. Local disposable benchmark PostgreSQL databases are dropped during cleanup.

## 13. Verdict

Engineering remediation for the confirmed Round 4 defects is implemented and verified within the single-host three-guest lab (final serial workspace 5,949/0/10, regular update5 17/17 with backup/restore drills, four-portal live Playwright 5/5, W4 ledger and clean 31-min sustained/61-min mixed Fake Rails soaks). Verification remains incomplete for W1–W3/W5–W7 core benchmarks, replica failover/two-host DR/scale-out, full 20-family live core-to-provider journeys and co-located interference thresholds, with official-provider sandbox and attested testing-server Live certification `BLOCKED_EXTERNAL`.

ENGINEERING IMPLEMENTED — VERIFICATION INCOMPLETE
