# backend-rs

Rust/ntex port of the payment-gateway backend. The plan is `design/14-rust-port/porting_to_ntex_rust.md`.

**Status: 2026-12-17 documentation update (provider redesign).** The object-storage, Fake Rails (now
mandatory with provider auth/credentials, lifecycle guard, plane namespace and versioned SQLite
migrations) and backup daemons and all three edges are complete. `core-rs` mounts every unique inventory route (611/611: all GETs and all write
verbs), including the checkout money path, governance approvals, merchant/admin/sandbox writes,
Report Studio writes, AML XML/XLSX authoring and global search. The generated per-route ledger
reports 1,150 `ported`, 2 `deferred` (the derived AML `sample-context` source; the stored-schema
source is implemented) and 0 `live-rs` until a Rust deployment proves the routes. The guard, ledger,
flow, egress, governance, report-executor and seeder/migrator libraries are in place; 24 of the 28
workers are registered. See `IMPLEMENTATION_TRACKER.md`, `PARITY.md` and `DEVIATIONS.md`.

The TypeScript → Rust handover is complete. The historical
`scripts/dev-cutover-to-rust.sh` is kept as an inspect-only helper; use
`docs/runbooks/dev-cutover-to-rust.md` and `pgctl local up|down` for the development stack.
The production R2 programme is unchanged.

## Layout

```
crates/
  pg-config pg-types pg-crypto pg-http pg-mtls pg-db pg-redis pg-objstore pg-upstream pg-edge
  pg-domain-auth pg-domain-flow pg-domain-ledger pg-domain-gov pg-domain-comms pg-domain-recon
  pg-domain-academy pg-egress pg-guard pg-gov-exec pg-ledger pg-flow-engine pg-workers
  pg-report-engine pg-compliance pg-office pg-search
  pg-provider-policy pg-deploy-config pg-deploy-plan
bins/
  core-rs admin-edge merchant-edge checkout-edge fake-rails-rs backup-daemon-rs
  wal-fetch object-storage-daemon-rs pgctl pg-bench
tests/  golden-vectors/ (25 TS-generated files / 1,311 cases; route/error/env inventories)
tools/  codegen, golden vectors, route inventory, parity harness
db/     Prisma-compatible migration history (`core-rs migrate`)
```

## Build and test

```bash
cd backend-rs
cargo check --workspace
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release --workspace
cargo deny check
```

The CI-equivalent database run uses a throwaway PostgreSQL 18 + Redis (the suite fails rather than
silently skipping when `REQUIRE_DB_TESTS=1` is set):

```bash
DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test \
AUDIT_DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_audit_test \
LOG_DATABASE_URL=postgresql://postgres@127.0.0.1:55432/payment_gateway_log_test \
STORAGE_TEST_REDIS_URL=redis://127.0.0.1:56379 \
SCHEMA_GATE_DB_TESTS=1 REQUIRE_DB_TESTS=1 EXECUTION_PLANE=LIVE \
cargo nextest run --workspace --no-fail-fast
cargo test --workspace --doc
```

Business CLIs: `core-rs migrate deploy|status|rehearse|lint`, `schema check-sql-objects|version`,
`seed base` (reference data; no provider blueprints), `seed sandbox-providers` (alias
`seed fake-rails`; SANDBOX database only), `seed testing-live-providers` (alias
`testing-live-emulators`; attested non-production testing-server LIVE database only with
`allow_fake_rails=true`), `seed synthetic` (verified attestation + emulated baseline),
`admin create|dev-users`, `cases backfill`, `audit legacy-evidence|currency-mismatch|spec-hashes`.

Provider contracts live in `../provider-contracts/<provider>/v1/manifest.json` with generated
manuals/OpenAPI 3.1/AsyncAPI 3.0 under `../docs/providers/**`; validate with
`bun scripts/provider-contracts/build.ts --check`. Core configuration adds provider policy/
testing-server env (`DEPLOYMENT_ENV`, `DEPLOYMENT_NAME`, `TESTING_SERVER`,
`TESTING_SERVER_ATTESTATION(_PUBKEY)`, `ALLOW_OFFICIAL_SANDBOX_ON_LIVE`); schema 51 adds explicit
provider classification/triggers and schema 53 is the current contract (82 migrations). Fake Rails
and the Sandbox plane are mandatory in deploys. Fake Rails runs on a dedicated PostgreSQL 18 store
in deployments (bounded writer/read pools, row locks, `migrations/postgres/0001_init.sql` +
`0002_portal_sessions.sql`; production refuses SQLite at deploy validation and service config;
SQLite v7 is dev/unit only), enforces generated manifest runtime contracts for all 20 providers,
resolves `CREDENTIAL.*` inbound signing material to per-credential HMAC secrets or runtime RSA
public keys, and keeps a persistent per-deployment webhook RSA key. `/providers/{provider}/v1/*`
aliases, descriptor-derived `/control/providers` docs endpoints, lifecycle guards, plane namespace,
revocable cookie/CSRF portal sessions with multi-user roles and the rebuilt `fake-rails-front`
(26 unit tests, 28 mocked Playwright pass, local live-backend smoke) are in place. Sandbox provider
seeding (`seed sandbox-providers`, all 20 families) is wired into `pgctl up` Stage 13a and the local
launchers; explicit `SEED_TESTING_LIVE_EMULATORS=true` runs `seed testing-live-providers` in Stage
13b for attested non-production testing servers, followed by `seed synthetic` in Stage 13c. See `../project-design/parts/00-platform/05-sandbox-execution-plane.md` and
`../project-design/parts/06-fake-rails/**`. Known residuals: external official-provider sandbox/
attested-testing-server live certification is `BLOCKED_EXTERNAL`; no live multi-host deploy,
two-host vault/backup drill or automated live-stack browser journey is recorded; Fake Rails portal
session pruning/full row-level merchant filtering, the committed onepay/neompay emulator mTLS test
fixtures and optional XLSX statement parsing remain documented.

Root shortcuts: `bun run rs:check`, `bun run rs:test`, `bun run rs:nextest`, `bun run rs:deny`,
`bun run rs:build`.

Contract gates (the TypeScript parity generators were retired with the TS backend):

```bash
cd backend-rs && cargo run -p core-rs -- routes check     # route policy inventory
cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256   # frozen golden vectors
```

The vector files live in `tests/golden-vectors/` and are frozen: `MANIFEST.sha256` pins their
content now that the TypeScript generator is gone. The Rust consumers are listed in `PARITY.md`
(historical).

## Run the object-storage daemon

Local development (no TLS):

```bash
cd backend-rs
OBJECT_STORAGE_REQUIRE_MTLS=false \
OBJECT_STORAGE_ROOT_DIR=/tmp/pg-objects \
OBJECT_STORAGE_DAEMON_PORT=4095 \
cargo run -p object-storage-daemon-rs -- serve
```

Production requires all three of `OBJECT_STORAGE_DAEMON_TLS_CA_PATH`,
`OBJECT_STORAGE_DAEMON_TLS_CERT_PATH`, `OBJECT_STORAGE_DAEMON_TLS_KEY_PATH`, and the client CNs in
`OBJECT_STORAGE_ALLOWED_CLIENT_CNS` (default `object-storage-client,backup-daemon,backup-client`).

`fsck`:

```bash
OBJECT_STORAGE_ROOT_DIR=/srv/objects cargo run -p object-storage-daemon-rs -- fsck --json
```

## Deploy engine (`pgctl`)

`pgctl` is the Rust replacement for `deploy/` (chapter 7). Status: **D0-D5 complete as libraries and
deterministic plans.** Config import/validate/schema, planning, signed releases, the SSH runner with
host pinning, service install, mixed TS/Rust plans, route table and worker hand-off, rollback/watch,
the ECDSA PKI (issue/renew/revoke/verify) and the PostgreSQL/PgBouncer/Redis/audit/log/ClamAV
provision plans are implemented. Provisioner execution (`provision apply`, package installation/SSH
convergence), D3-T02 (SO_REUSEPORT hand-off), D5-T06 HA, D5-T07 observability and D6 lab/stress are
not implemented yet; the plans are `--execute`-refused.

```bash
# Desired state
pgctl config import --env-file ../deploy.env --out pgctl.toml
pgctl config validate --file pgctl.toml
pgctl config schema > pgctl.schema.json
pgctl plan --file pgctl.toml --json

# Release artefacts (needs the system tar and zstd binaries)
pgctl release build --file pgctl.toml --out dist --bin-dir target/release --epoch 0
pgctl release sign --file dist/pg-release-<version>-<commit>.tar.zst   # MINISIGN_PASSWORD for an encrypted key
pgctl release verify --file dist/pg-release-<version>-<commit>.tar.zst

# Hosts and one Rust service (D1-T02/T03; prints the steps unless --execute)
pgctl hosts enrol --file pgctl.toml --host core-1 --fingerprint SHA256:...
pgctl service install --file pgctl.toml pg-object-storage-daemon [--execute]

# Coexistence (D2): route table + worker handover + push (dry-run unless --execute)
pgctl route-table --file pgctl.toml --out dist
pgctl workers handover --file pgctl.toml --to rs --out dist
pgctl push --file pgctl.toml --artifact route-table --source-dir dist [--execute]

# Releases and the watch window (D3-T03)
pgctl deploy --archive dist/pg-release-<version>-<commit>.tar.zst --state state.json
pgctl rollback [--to <version>] --state state.json
pgctl watch --file pgctl.toml --samples samples.json   # exit 3 = rollback recommended

# Storage provision plans (D5; prints JSON, never touches a host)
pgctl provision plan --file pgctl.toml --target postgres --mode fresh
pgctl provision plan --file pgctl.toml --target pgbouncer|redis|audit-log|clamav [--out plan.json]
```

Details:

- **Release**: deterministic ordering, `SOURCE_DATE_EPOCH` aware, `bin/` + `rendered/` (plan,
  route table, workers, Rust units) + `manifest.json` + SPDX-lite `sbom.json`; the archive is built
  with `tar --sort=name --mtime=@<epoch> --owner=0 --group=0` piped to `zstd -19`.
  Signatures are standard `.minisig` (minisign crate, prehashed).
- **SSH runner**: russh with pinned SHA-256 host keys (`~/.config/pgctl/known_hosts`), per-node keys
  from `hosts[].ssh_key`, sudo password from `PGCTL_SUDO_PASSWORD` (stdin, never argv), uploads
  verified by remote SHA-256, per-host `flock` lock. `local://` or `ssh_user = "local"` uses the
  local transport. Tests use a scripted transport; they never open a connection.
- **Coexistence**: `impl = "ts" | "rs" | "rust" | "both"`; `both` plans the TypeScript core on
  4000/4005 and the Rust core on 4010/4015, and every edge receives both pool URLs.
- **Units**: `/opt/pg/current` (never an absolute release path), `LoadCredential=` for TLS/keys,
  `Type=notify`, `Restart=always`, `TimeoutStopSec=15`, `ReadWritePaths`, `SystemCallFilter`.
  SO_REUSEPORT itself is set by the service listener (chapter 7 §10), not by systemd.
- **Rollback/watch**: `pgctl.state.json` (0600) tracks releases; the watch policy is
  `[deployment.watch]` (window, error bps, p95 ms, worker errors, auto-rollback). Migrations are
  never rolled back automatically (N-1 rule).

### Storage provisioners (D5)

`pg_deploy_plan::storage` renders the exact desired state of the five storage components as an
idempotent step list: package/repository work, cluster creation, managed configuration files,
`pg_hba.conf`, SQL (roles, databases, DDL), systemd units, cron entries, firewall rules and
verification commands. Every step carries a content `sha256` idempotency check, so a converged host
is a no-op. The planner is pure: it never reads a secret, opens SSH or changes a host, and
`pgctl provision plan` prints the redacted JSON plan plus its findings.

```toml
# pgctl.toml (the [storage] overlay is parsed by pg-deploy-plan until pg-deploy-config models it)
[storage.postgres]
ram_gb = 16                 # shared_buffers 4GB, effective_cache_size 12GB, maintenance_work_mem 1GB
io_method = "auto"          # auto | worker | io_uring | sync (auto renders worker; apply re-probes)
source = "pgdg"             # pgdg (default) | distro
max_connections = 300
sync_standbys = false       # opt in only after the replica is streaming

[storage.pgbouncer]
default_pool_size = 50      # validated: sum of pools <= max_connections - 20
max_client_conn = 2000

[storage.redis]
engine = "valkey"           # redis | valkey
acl = true                  # core/worker/backup ACL users instead of requirepass
maxmemory = "4gb"
ha = "none"                 # none | sentinel

[storage.audit]
owner_password = "secret:pgw_owner_password"
writer_role = "gw_audit_writer"

[storage.clamav]
mode = "managed"            # managed | external | disabled
```

`pgctl provision plan` accepts these sections (top-level `[postgres]`, `[pgbouncer]`,
`[clamav]`, `[audit]` and `[log]` are aliases). `pgctl config validate` and `pgctl plan` still use
the strict D0 document and reject `[storage]` until the overlay moves into `pg-deploy-config`
(DEV-054); run them on the document without the overlay in the meantime.

What each target plans:

- **postgres** — PGDG repository (pinned major 18), `pg_createcluster`/`initdb` with data checksums,
  the chapter 4 tuning block (`PG_RAM_GB` sizing, `io_method`, WAL/slot limits, `statement_timeout`,
  `pg_stat_statements`), internal-CA TLS files, hostssl-only HBA with `clientcert=verify-ca`
  (default; `verify-full` is available), owner/runtime/replication roles (`pg_*` names rejected), main and
  sandbox databases, replication slots, `pg_basebackup -R` with `application_name` matching
  `synchronous_standby_names`, journal-partition cron, and `pg_isready`/SSL/checksum/role checks.
- **pgbouncer** — transaction alias, `pgw_session` session alias (and sandbox aliases), SCRAM
  verifier auth file, `verify-full` client TLS and `verify-full` server TLS with a client
  certificate, computed pool budget, `KillSignal=SIGINT`
  unit with a 15 s stop, ownership convergence, and login probes through both aliases.
- **redis** — TLS-only listener (`port 0` + `tls-port`), ACL users `core`/`worker`/`backup`, AOF
  `everysec`, `volatile-ttl`, a single pgctl-owned config path, a unit drop-in, firewall allowlist,
  PING/plaintext-port/ACL assertions, and optional three-instance Sentinel with markers.
- **audit-log** — the append-only audit DDL (hash chain + immutability trigger) and the partitioned
  log DDL (BRIN indexes, monthly partitions, retention function), owner/writer roles, least
  privilege grants, a shared-cluster guard (primary, or audit+log on one listener), and assertions
  that the writer cannot UPDATE.
- **clamav** — one loopback-only `clamd` per core host (`127.0.0.1:3310`), `StreamMaxLength` above
  the 25 MB KYB upload, `freshclam`, the socket-activation unit disabled, and a `zPING` check.

Secrets never appear in a plan: files use `{{secret:<name>}}` (PgBouncer also `{{scram:<name>}}`)
and SQL uses psql variables (`:'name'`), resolved by the executor from the encrypted store. A
defence-in-depth pass redacts any inline credential before printing.

**Not implemented yet:** actual package installation and SSH convergence (`--execute` and
`provision apply` print the plan and exit 3), Patroni/etcd HA (D5-T06), the observability stack
(D5-T07), and the MinIO/backup/object-storage provisioners (D5-T04). `io_uring` is selected only
after the apply-phase probe; synchronous replication should be enabled after the replica is
streaming (the plan warns).

## Gateway egress (`pg-egress`)

Port of `core-back/engine/apiConsumer/ApiConsumer.ts`, `compileUrl.ts` and
`lib/webhooks/egress.ts` (chapter 2 §28): the outbound HTTP executor used by the rail engine.

```rust
use pg_egress::{
    ApiConsumerAuth, CallContext, EgressClient, EgressConfig, EgressPolicy, EgressRequest,
    GatewayAuthConfig, GatewayCredentials, HostAllowlist, RequestBody, RetryPolicy, SideEffect,
    StaticResolver, TokenKey,
};

let policy = EgressPolicy::new(HostAllowlist::new(&["api.gateway.example"]));
let resolver = std::sync::Arc::new(StaticResolver::new().with("api.gateway.example", &["93.184.216.34"]));
let client = EgressClient::new(EgressConfig::new(policy, resolver))?;

let auth = GatewayAuthConfig::new(ApiConsumerAuth::parse("API_KEY").expect("method"));
let credentials = GatewayCredentials::from_pairs([("apiKey", "<secret>")]);
let context = CallContext::new(&auth, &credentials, TokenKey::new("gw-1", "cs-1", "LIVE"));

let response = client.request(
    &context,
    EgressRequest::new(reqwest::Method::POST, "https://api.gateway.example/pay")
        .with_body(RequestBody::Json(serde_json::json!({ "amount": "1.00" })))
        .with_side_effect(SideEffect::MovesMoney)
        .with_retry_policy(RetryPolicy::Never),
).await?;
```

What one call guarantees:

- **SSRF**: `validate_target_with` parses the URL (HTTPS only, no credentials/fragments, port 443
  or configured, exact host allowlist, no private/loopback/link-local literal), resolves the name
  **once** and pins exactly one address. The reqwest client is built per
  `(host, pinned address, TLS identity)` with `ClientBuilder::resolve`, so `Host` and SNI keep the
  real name while the socket can only go to the validated address. No proxy, no redirects.
- **Limits**: `connect_timeout`, `read_timeout`, total `timeout` and the `max_response_bytes` cap
  (`MAX_RESPONSE_BYTES`, 2 MiB) checked against the declared length and then while streaming.
- **Authentication**: all ten methods (`NONE`, `API_KEY` header/query/body, `PERMANENT_TOKEN`,
  `TOKEN_ENDPOINT`, `REFRESH_TOKEN`, `USERNAME_PASSWORD`, `BASIC`, `REQUEST_SIGNATURE`
  HMAC-SHA256/512 over `{timestamp}.{body}`, `OAUTH2_CLIENT_CREDENTIALS`, `MUTUAL_TLS`).
  `GatewayAuthConfig::from_json` reads a stored `auth_config_json`.
- **Token cache**: `TokenCache` (bounded, 30 s TS margin, deterministic ±10% jitter), one refresh
  per key, a single refresh after `401/403`, and an optional `RefreshTokenSink` for a rotated
  refresh token. Tokens never appear in `Debug` output or an error message.
- **Mutual TLS**: a client certificate from the `certificate`/`privateKey`/`ca` credentials or from
  `pg_mtls::ClientTlsPaths`; one cached client per credential identity.
- **Responses**: status, headers, exact `raw_text` and parsed `data` (JSON only when the content
  type says so), JSON depth 64, XML `DOCTYPE`/`ENTITY` rejection. Failures carry a stable code:
  the `compileUrl`/SSRF codes for a refused destination and the `API_*` family for transport,
  authentication-config and response failures (`API_TIMEOUT`, `API_NETWORK_ERROR`,
  `API_RESPONSE_TOO_LARGE`, `API_JSON_DEPTH_EXCEEDED`, …).

Tests: `cargo test -p pg-egress` (80 unit + 20 integration). The integration suite runs a local
`tokio::net::TcpListener` HTTP/HTTPS server (rcgen certificates) and asserts the applied
headers/query/body, the HMAC golden value, token reuse/refresh/rotation, a refused redirect and
private host, the response cap, a timeout and mutual TLS.

## Conventions

- `#![forbid(unsafe_code)]` in every crate.
- Money is `rust_decimal`; no floats in money/ledger modules.
- No `unwrap`/`expect`/`panic!` in request, worker or CLI paths.
- Every route gets a `pg_http::policy::Policy`; deny by default.
- Ports carry `/// Port of <ts path>:<symbol>`.
- Adding a dependency requires a `DEVIATIONS.md` entry.
