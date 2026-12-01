# Parity harness (P0-T10 / P0-T11)

Bun/TypeScript tooling that proves HTTP and database parity between the TypeScript
services and the Rust/ntex port. No new dependencies: Bun, `openssl`, and the PostgreSQL
client binaries are all it needs.

| File | Purpose |
| :--- | :--- |
| `normalize.ts` | configurable response normaliser + structural differ |
| `edge-launcher.ts` | start/poll/stop a TS or Rust edge on a free port |
| `replay.ts` | edge-vs-edge read replay with an in-process fake core (`--ts-vs-ts` self-check) |
| `read-replay.ts` | read replay against two **running** edges or cores, including mTLS cores |
| `write-replay.ts` | ordered dual-database write scenario, captured values, then `db-diff` |
| `dual-db-replay.ts` | **P5-T09** end-to-end TS-core vs Rust-core replay on two real PostgreSQL databases |
| `journeys.ts` | Fake Rails journey matrix (OTP, embedded, redirect, QR/push, refund, chargeback) |
| `webhook-bridge.ts` | loopback mTLS bridge from the Fake Rails webhook to the core inbound route |
| `core-launcher.ts` | start/poll/stop a real TypeScript or Rust core on loopback over mTLS |
| `core-pki.ts` | invoke the repository's mTLS generator for the core pair |
| `fake-rails-launcher.ts` | start `fake-rails-rs` and drive its scenario/transaction control plane |
| `database-prep.ts` | Prisma/Rust migrations, base seed, Fake Rails bridge and dev users per side |
| `scratch-db.ts` | create/stamp/drop the two Sandbox scratch databases |
| `db-snapshot.ts` | business-level attempt/journal/outbox/audit snapshot for a journey |
| `db-identity.ts` | resolve the per-side development identities |
| `core-auth.ts` | mint real HS256 sessions with the TypeScript core's own signer |
| `command.ts` / `binaries.ts` | redacted, time-limited child commands; release-binary resolution |
| `redact.ts` | report/log redaction (tokens, passwords, e-mails, phones) |
| `report.ts` | one parity verdict from read/write/db/migrate evidence + cutover gate |
| `fixtures.ts` | fixture loader/placeholder expansion + inventory seeding |
| `http-client.ts` | node:http(s) client (client certs, read-only guard, DB identity guard) |
| `db-diff.ts` | semantic PostgreSQL differ, checksum or business-key mode |
| `db-fixture.ts` | COMPACT dump/checksum/restore helper (P0-T11) |
| `db-fixture.sh` | the same fixture commands with no Bun dependency (CI) |
| `parity-md.ts` | generates the per-route `PARITY.md` table from inventory + `status.json` and gates it with `--check` |
| `status.json` | per-route ledger: `live-rs`, `ported`, `scaffold`, `deferred`, or `todo` |
| `PARITY.md` | generated table (1,152 unique routes: 1,152 `ported`, 0 `deferred`; no route claims `live-rs` before a real Rust deployment) |

Fixtures live in `backend-rs/tests/parity-fixtures/`; see its README for the format and the
10-case smoke set.

**Runbook:** exact local commands, the journey matrix, exit codes and the diff-classification
procedure are in [`RUNBOOK.md`](RUNBOOK.md).

---

## Quick start

```bash
# Harness self-check: TS against TS, must be zero diffs.
bun backend-rs/tools/parity/replay.ts --ts-vs-ts

# TS against Rust. The Rust edge is the release binary when present, else `cargo run`.
EDGE_UNDER_TEST=rs bun backend-rs/tools/parity/replay.ts

# Normalisation rules and unit tests.
bun backend-rs/tools/parity/replay.ts --print-rules
bun test backend-rs/tools/parity/normalize.test.ts backend-rs/tools/parity/fixtures.test.ts \
  backend-rs/tools/parity/journeys.test.ts backend-rs/tools/parity/webhook-bridge.test.ts \
  backend-rs/tools/parity/db-fixture.test.ts backend-rs/tools/parity/live-contract.test.ts

# Read replay against running services (edge or core, optional mTLS).
PARITY_TS_BASE_URL=http://127.0.0.1:5101 PARITY_RS_BASE_URL=http://127.0.0.1:7101 \
  bun backend-rs/tools/parity/read-replay.ts --surface edge --json /tmp/read.json
bun backend-rs/tools/parity/read-replay.ts --surface core \
  --a https://ts-core:4000 --b https://rs-core:4010 \
  --ca ca.crt --cert client.crt --key client.key

# Generate PARITY.md + the status ledger after an inventory change.
bun backend-rs/tools/parity/parity-md.ts --seed-status --write
bun backend-rs/tools/parity/parity-md.ts --check --strict   # also `bun run rs:parity`

# Dual-database semantic diff (checksum or business-key mode).
DATABASE_URL=postgres://.../parity_ts DATABASE_URL_B=postgres://.../parity_rs \
  bun backend-rs/tools/parity/db-diff.ts --keys payment_attempts=link_id,idempotency_key

# Dual-database write replay (restore the fixture into A and B first).
bun backend-rs/tools/parity/write-replay.ts \
  --scenario backend-rs/tests/parity-fixtures/writes/checkout-otp.json \
  --a http://127.0.0.1:5101 --b http://127.0.0.1:7101 \
  --a-db postgres://.../parity_ts --b-db postgres://.../parity_rs --confirm-writes

# One verdict for CI and the cutover gate.
bun backend-rs/tools/parity/report.ts --read /tmp/read.json --write /tmp/write.json \
  --db /tmp/db.json --check --cutover --prefix checkout

# P0-T11 database fixture (destructive restore requires --yes).
DATABASE_URL=postgres://.../seeded bun backend-rs/tools/parity/db-fixture.ts dump
bun backend-rs/tools/parity/db-fixture.ts verify --strict
bun backend-rs/tools/parity/db-fixture.ts smoke --json       # committed image, no DB
bun backend-rs/tools/parity/db-fixture.ts smoke-restore --verify   # non-destructive
DATABASE_URL_A=postgres://.../parity_ts DATABASE_URL_B=postgres://.../parity_rs \
  bun backend-rs/tools/parity/db-fixture.ts prepare --yes
# One command: create a scratch DB, restore, assert, drop (Bun and shell).
PARITY_SMOKE_ADMIN_URL=postgres://.../postgres bun backend-rs/tools/parity/db-fixture.ts smoke-ci
# No Bun in CI:
DATABASE_URL_A=... DATABASE_URL_B=... backend-rs/tools/parity/db-fixture.sh prepare --yes
backend-rs/tools/parity/db-fixture.sh smoke-ci
```

`replay.ts` options: `--ts-vs-ts`, `--rs-vs-rs`, `--edge-pair=ts-rs`, `--fixtures`,
`--channel`, `--json[=<path>]`, `--verbose`, `--seed-from-inventory[=<dir>]`,
`--per-channel`, `--print-rules`.

Environment: `EDGE_UNDER_TEST` (`ts|rs`, right-hand side when no pair is given),
`PARITY_PKI_DIR` (reuse mTLS material), `PARITY_TMP_DIR` (default `/tmp/opencode`),
`PARITY_MERCHANT_TOKEN`, `PARITY_ADMIN_TOKEN`, `PARITY_KEEP_PKI`.

---

## P5-T09 dual-database replay

`dual-db-replay.ts` is the executable proof that the Rust core behaves like the TypeScript core on
the same data, including the money path. It is deliberately heavier than `replay.ts`: it uses two
real PostgreSQL databases, the real Prisma and Rust migrators, the real seeders, real mTLS
certificates, a real `fake-rails-rs` and both real cores.

### Prerequisites

| Requirement | Notes |
| :--- | :--- |
| Bun >= 1.2 | The tool uses Bun's built-in SQL client (`Bun.SQL`). |
| PostgreSQL 18 reachable | `--template` needs a role that may `CREATE DATABASE`; the two targets must be on distinct databases. |
| `core-back` dependencies | `cd core-back && bun install --frozen-lockfile`; the replay dynamically imports `core-back/lib/auth` to mint sessions. |
| Rust release binaries | `cargo build --release -p core-rs -p fake-rails-rs` (the harness never builds; it falls back to `cargo run` only for a warm cache). |
| `openssl` | Used by the repository's `core-back/scripts/generate-mtls-certs.ts`. |
| Loopback ports | Two core ports, two Fake Rails ports, two webhook-bridge ports and the two databases' ports are bound on `127.0.0.1`. |
| No Redis, audit DB or object-storage daemon | The harness uses the documented local filesystem vault and in-process fallbacks. |

The two databases are **Sandbox** planes. The harness stamps `app.execution_plane=SANDBOX` on a
scratch database before migrations (the v38 migration reads it) and refuses a caller-supplied pair
whose `system_execution_plane` is not `SANDBOX`. Sandbox is where Fake Rails is mandatory and where
both implementations expose the refund endpoint (`POST
/internal/sandbox/merchant/payments/:attemptId/refund`).

### Commands

```bash
# Build once.
cargo build --release -p core-rs -p fake-rails-rs

# Create, migrate, seed, run and drop two scratch databases (all runnable journeys).
bun backend-rs/tools/parity/dual-db-replay.ts \
  --template 'postgresql://pgw_test:pgw_test@127.0.0.1:5432/postgres' \
  --journeys all

# Harness self-check: TS on both sides (a diff is a harness/emulator bug).
bun backend-rs/tools/parity/dual-db-replay.ts \
  --template 'postgresql://pgw_test:pgw_test@127.0.0.1:5432/postgres' \
  --ts-vs-ts --journeys all

# Two prepared databases (the harness never drops them).
bun backend-rs/tools/parity/dual-db-replay.ts \
  --a-db 'postgresql://pgw_test:pgw_test@127.0.0.1:5432/parity_a' \
  --b-db 'postgresql://pgw_test:pgw_test@127.0.0.1:5432/parity_b' \
  --skip-migrate --skip-seed --journeys edfali-success,moamalat-embedded

# Plan only: prints the matrix and journeys, touches nothing.
bun backend-rs/tools/parity/dual-db-replay.ts --template 'postgresql://.../postgres' --dry-run

# Pure unit tests (no database, no Rust, no network).
bun test backend-rs/tools/parity/dual-db-replay.test.ts backend-rs/tools/parity/journeys.test.ts
```

Reports are written to `backend-rs/tools/parity/report/dual-db-<timestamp>.json` and `.md`; the
console prints the same verdict. Override with `--report-dir`, `--json=<path>` or
`--markdown=<path>`. Exit codes: `0` PASS, `1` any diff, `2` prerequisite/harness error.

### What it covers

1. **Migration parity.** A and B are migrated by the implementation selected with `--a-impl`/
   `--b-impl` (default Prisma for A, `core-rs migrate deploy` for B); the same history must produce
   the same `schema_versions` and plane. `--ts-vs-ts` and `--rs-vs-rs` make the self-checks explicit.
2. **Seed parity.** Base seed, Fake Rails bridge and `create-dev-users` are applied to both, with
   each side's own emulator token, the same KMS key and the same dev password.
3. **Read matrix.** The committed `backend-rs/tests/parity-fixtures/core-reads` catalogue plus
   `/health`, an unauthenticated merchant 401, admin merchants/list/detail/dashboard, merchant
   wallet/payments/link reads and the Sandbox Studio overview. Every path is checked against
   `backend-rs/tests/golden-vectors/route-inventory/routes.json`; a path that is not in the
   inventory is a harness error.
4. **Sandbox seed-demo.** The real `POST /internal/sandbox/merchant/seed-demo` endpoint creates the
   workspace and links on each side; the response (minus generated ids/keys/tokens) is compared.
5. **Fake Rails journeys.** `journeys.ts` covers the seeded rail shapes that the emulator can
   complete end to end: Edfali/Sadad/MobiCash/Yussor/Sahara OTP (success, wrong OTP, decline,
   timeout, refund, chargeback), MyPay/T-LYNC redirect, and LYPay/Evo Pay QR. Each side has its
   own emulator instance and a loopback mTLS webhook bridge; async rails are approved through the
   emulator's checkout helper and settled by the signed webhook (no payer confirm exists for
   them). The OTP is read from the control plane, never derived from a fixture or written to a
   report. Before the journeys, every `WEBHOOK` channel is aligned to correlate on `reference`
   and dedupe on `transaction_id` on both databases, because the production blueprints use
   rail-specific selectors the emulator's shared payload does not carry (a Fake Rails integration
   gap; the count is in `databases.webhookFixture`). Four rails are documented as skipped with the
   exact emulator/seed limitation:
   OnePay/NeomPay (`MUTUAL_TLS` credentials are deliberately not invented by the seeder) and
   Moamalat/MPGS (the generic emulator inquiry does not satisfy the blueprint's VERIFY assert:
   no `Approved`, and `PAID` instead of `CAPTURED`).
6. **Business-level database comparison.** For each journey attempt the snapshot compares status,
   substatus, canonical error, all money columns, OTP retries, adjustments, disputes, journal
   control totals per account type/direction/currency, outbox events per topic/type and audit rows
   per action/entity/role. Generated UUIDs and clocks are not part of the projection.
7. **Rail matrix.** The report carries a pass/fail row per journey (`tsStatus`, `rsStatus`,
   `passed`, `skipped`) and a coverage row per rail/shape, in JSON and Markdown.

Volatile HTTP fields go through `normalize.ts` (UUIDs, RFC 3339 timestamps, request ids, release
stamps, set order, rate-limit counters). Reports are passed through `redact.ts`: tokens,
authorization headers, passwords, e-mails and phone numbers never appear in JSON, Markdown or
console output.

### What it does not cover

- **Live-plane money journeys.** The refund endpoint used by the matrix exists only in the Sandbox
  control plane. Live plane reads are covered by `read-replay.ts --surface core` against a restored
  COMPACT fixture.
- **A whole-database diff.** Base seeds generate different UUIDs on each side, so the tool compares
  the journey projection, not every table. Use `db-diff.ts` after a `write-replay.ts` scenario when
  a checksum diff is meaningful.
- **Redis, audit-shipper, workers, object storage daemon.** Workers are disabled and the audit rows
  stay in the primary database; this is a core HTTP + money-path replay, not a full deployment lab.
- **Multi-host, TLS PostgreSQL, PgBouncer, two-machine labs.** Use the deploy/stress harnesses.
- **Playwright/browser flows.** The payer UI is outside this tool.

### Environment overrides

| Variable | Meaning |
| :--- | :--- |
| `PARITY_TMP_DIR` | Temporary root (default `/tmp/opencode`). |
| `PARITY_CORE_PKI_DIR` | Reuse prepared `internal-ca.crt`, `core-back.crt/key`, `*-client.crt/key`. |
| `PARITY_RS_CORE_BIN` / `PARITY_FAKE_RAILS_BIN` | Use a specific release binary. |
| `PARITY_MASTER_KEY` | Override the generated 32-byte KMS master key (at least 16 chars). |
| `PARITY_DEV_PASSWORD` | Override the generated development-user password. |
| `PARITY_KEEP_PKI` | Keep the generated certificate directory. |
| `PARITY_KEEP_FAKE_RAILS_DATA` | Keep the Fake Rails SQLite directory. |
| `PARITY_WEBHOOK_CLIENT_IP` | Address the webhook bridge reports to the core (default `192.0.2.10`, inside the seeded channel allowlists). |

---

## Edge launcher

`startEdge({ channel, env, implementation })`:

- `ts`: `bun <channel>-back/index.ts` (the real service, not a test double).
- `rs`: `backend-rs/target/release/<channel>-edge serve` when present; otherwise
  `cargo run -q -p <channel>-edge -- serve` from `backend-rs/`. **The harness never invokes
  `cargo build`.** The fallback exists for a warm developer cache; CI should build the release
  binaries first so the run is fast and deterministic.
- Binds `127.0.0.1:<free port>` (`PORT`; `ADMIN_BIND_HOST` too), waits up to 30 s for
  `GET /health` to return 200, records stdout/stderr (last 300 lines) and stops the process
  group with SIGTERM, then SIGKILL after 5 s.

The TS edges validate their environment at boot and **require TLS for the core URL**:
`CORE_BACK_URL` must be `https://`, and `MTLS_CLIENT_CERT_PATH` / `MTLS_CLIENT_KEY_PATH` /
`MTLS_CA_CERT_PATH` must exist. `edgeEnvironment()` supplies exactly those plus loopback
bind/proxy settings. The fake core terminates TLS 1.3 and requires a client certificate, so the
mTLS path is exercised rather than bypassed. PKI is generated with `openssl` per run into
`PARITY_TMP_DIR`; `PARITY_PKI_DIR` reuses a fixed set (`ca.crt`, `ca.key`, `server.crt`,
`server.key`, `client.crt`, `client.key`).

If `openssl` is unavailable the harness fails with `PARITY_PKI_UNAVAILABLE`. If no Rust release
binary exists and `cargo` is unavailable, the Rust side fails with the captured process log.
There is no plain-HTTP mode: the TS schema rejects it.

## Fake core contract

`replay.ts` starts one in-process `Bun.serve` HTTPS server per run and records every upstream
request (`method`, `path` including query, lower-cased headers, body). It answers:

| Upstream path | Response |
| :--- | :--- |
| `GET /health` | `{ status, service, uptime, serverTime }` |
| `.../internal/checkout/pay/:linkKey` | synthetic link: amount `100.0000`, `LYD`, `visible_rails`, `scopes`, generated id/requestId/timestamps |
| `.../pay/:linkKey/logs/:attemptId[/status]` | attempt timeline/status |
| `.../pay/:linkKey/initiate` | 201 attempt with `clientAction: SHOW_OTP_FORM` |
| `.../pay/:linkKey/confirm|resend|cancel` | 200 settled attempt |
| `.../internal/checkout/return/:token` | reference + SUCCEEDED |
| `.../internal/checkout/academy/certificates/:id` | certificate verification payload |
| `.../internal/merchant/<resource>` | list envelope for payments/links/wallets and a generic fallback |
| `.../internal/admin/stats/overview` | dashboard metrics with `byCurrency` |
| `.../internal/admin/rails`, `.../merchants` | list envelopes |
| anything else under `/internal/` | deterministic `{ ok, path, requestId, ... }` |
| anything else | 404 `CORE_NOT_FOUND` |

Two properties matter:

1. **Deterministic content**: the same request always gets the same business values.
2. **Volatile fields are deliberate**: every relevant response carries a fresh UUID, an ISO
   timestamp and request ids, so the self-check fails immediately if the normaliser stops
   removing them.

Every parity case must make exactly one upstream call. The report compares the upstream request
by `x-request-id` (when the fixture pins one) or by position: method, path+query, body, and the
edge-owned headers (`accept`, `authorization`, `content-type`, `x-client-user-agent`,
`x-edge-service`, `x-pg-min-lsn`, `x-real-client-ip`, `x-request-id`).

## Normalisation rules

`normalize.ts` exports `normalizeResponse`, `diffResponses`, `pathMatches`, `formatDifferences`
and `ruleTableLines`. The default table:

| id | scope | match | action |
| :--- | :--- | :--- | :--- |
| `status` | status | HTTP status line | exact |
| `headers.allowlist` | headers | `content-type`, `content-disposition`, `cache-control`, `x-content-sha256`, `x-pg-*`, `ratelimit`, `ratelimit-*`, `retry-after`, `location`, `set-cookie` | keep |
| `headers.volatile` | headers | `date`, `etag`, `age`, `server`, `connection`, `keep-alive`, `transfer-encoding`, `content-length`, `x-request-id`, `x-trace-id`, `x-pg-request-id`, `x-pg-trace-id` | drop |
| `headers.ratelimit-number` | headers | `remaining=N`, `reset=N` | `<n>` |
| `body.volatile-key` | body | `requestId`, `request_id`, `traceId`, `trace_id`, `spanId`, `span_id`, `release`, `commit`, `build`, `uptime`, `generatedAt`, `createdAt`, `updatedAt`, `deletedAt`, `issuedAt`, `expiresAt`, `serverTime`, `webhook-id`, `nonce` | drop |
| `body.detail-message` | body | `details/*/message` (design ch.8 §3.1) | drop |
| `body.uuid` | body | canonical UUID string | `<uuid>` |
| `body.iso-timestamp` | body | RFC 3339 string | `<timestamp>` |
| `body.jwt` | body | three-segment JWT | `<jwt>` |
| `body.lsn` | body | `^[0-9A-Fa-f]{1,16}/[0-9A-Fa-f]{1,16}$` | `<lsn>` |
| `body.set-key` | body | arrays under `authorities`, `scopes`, `permissions`, `roles`, `tags` | sort |
| `body.key-order` | body | every object | sort keys |

- Paths use `/` segments; `*` matches one segment, `**` matches zero or more; a leading `body/`
  is accepted.
- Arrays keep order unless a path/key marks them as sets.
- JSON object key order is normalised by default (a byte-order difference with equal values is
  noise). Set `keyOrder: "preserve"` when a route genuinely depends on insertion order; true
  canonical-JSON formats belong in golden vectors instead.
- Rate-limit counters are normalised because two sequential runs can cross a one-second tick.
  `pinRateLimit: true` compares them exactly.
- Header values are placeholder-normalised too (e.g. an LSN echoed in `x-pg-min-lsn`).

Per-case overrides in a fixture: `normalize.dropKeys`, `keepKeys`, `dropPaths`,
`unorderedPaths`, `unorderedKeys`, `orderedKeys`, `placeholders`
(`{ name, pattern, flags?, placeholder?, substring? }`), `headerAllowlist`,
`headerAllowPrefixes`, `dropHeaders`, `keepHeaders`, `keyOrder`, `pinRateLimit`,
`ignoreDetailMessages`, `ignoreStatus`. `--print-rules` prints the table.

## Dual-database differ

`db-diff.ts` connects to A (`DATABASE_URL`) and B (`DATABASE_URL_B`) with Bun's built-in
`Bun.SQL` (no `pg` dependency). If the runtime lacks `Bun.SQL` it prints
`PG_DRIVER_MISSING` and exits 2; run it with Bun >= 1.2. `pg` is deliberately not
required and is not silently substituted.

- Discovers every base table in `public` (`pg_class.relkind = 'r'`, so partitioned parents are
  not double-counted through their children).
- Compares `count(*)` and a row-set checksum: each row is `md5(jsonb_build_array(<columns>))`,
  rows are sorted by hash before `string_agg`, so physical order is irrelevant.
- Ignores `id` and `*_at`/`*At`/`timestamp` columns by default, plus configurable volatile
  columns. `--strict-ids` keeps `id`. A FK to a generated id must be ignored through `--rules`
  when the scenario creates new parents; compare the relationship by business key instead.
- **Business-key mode**: `--keys payment_attempts=link_id,idempotency_key` (repeatable) or
  `tables.<name>.keys` in `--rules` compares rows ordered by the key instead of a whole-table
  checksum. Key columns are kept even when they are in the ignore list, duplicate keys get a
  deterministic tie-breaker, and the first differing row is reported with its key. Key mode is
  the right choice when a scenario creates rows: a checksum can only say "the table differs".
- Exact checks: `ledger.balances` (`gl_account_shards.current_balance`, `line_seq` per business
  account), `ledger.journal_totals` (debit/credit sums and line counts per currency),
  `outbox.by_topic` (processed/parked buckets) and `outbox.total`.
- `--rules` JSON: `{ "ignoreColumns": [...], "tables": { "<table>": { "ignoreColumns": [...],
  "keys": [...], "skip": true, "note": "..." } } }`. `--json` writes the full report.
- **Safety**: A and B must be different databases. `--source` (or
  `PARITY_SOURCE_DATABASE_URL`) refuses a target equal to the source, so a diff can never read
  the production database by accident.
- Exit codes: 0 equal, 1 differences, 2 harness/driver/connection error.

The check was exercised against two throwaway PostgreSQL 18 databases: identical data → PASS,
then a changed business value and a changed `gl_account_shards.current_balance` → two table diffs
plus a failed ledger exact check.

## Read, write and report runners

- `read-replay.ts` sends the fixtures to two **already running** services. Use it for a deployed
  TS edge vs Rust edge, or a TS core vs Rust core. It accepts client TLS (`--ca`, `--cert`,
  `--key`, `PARITY_CORE_*`) for the mTLS core, refuses anything but GET/HEAD, and writes JSON and
  Markdown reports. `--ts-vs-ts` is a same-service self-check.
- `write-replay.ts` runs one ordered scenario against A and B, captures values from earlier
  responses (`capture: { attempt_id: "attempt.id" }`), interpolates `{{attempt_id}}` into later
  steps, compares responses, then calls `db-diff`. `--confirm-writes` is mandatory; A/B must be
  different services and databases; `PARITY_SOURCE_DATABASE_URL` is refused as a target.
  `--restore-fixture <dir>` additionally needs `--yes-delete-data`.
- `report.ts` merges the read/write/db/migrate evidence and the route ledger into one verdict.
  `--check` fails unless the verdict is PASS; `--cutover --prefix checkout` additionally requires
  all four evidence sources and every matching route to be `live-rs`. A report with no evidence is
  INCOMPLETE, never PASS.

## Route parity ledger

`parity-md.ts` reads the committed inventory
(`backend-rs/tests/golden-vectors/route-inventory/{routes,edge-routes}.json`) and
`status.json`, and writes `PARITY.md` (default next to the tool; `--out backend-rs/PARITY.md`
publishes it to the coordinator-owned root file).

- Three duplicate inventory rows (two `admin-back` auth aliases, one duplicated core sandbox
  route) collapse into one row with an `N inventory aliases` note → **1,152 unique routes**
  (610 core, 417 admin, 106 merchant, 19 checkout). Each row carries the method, route, Rust
  target, TS origin (`file:line`) and notes.
- Status values are exactly `live-rs`, `ported`, `scaffold`, `deferred`, `todo`. Today all 1,152
  routes are `ported`; none is `live-rs` until a Rust deployment proves it.
- `--check` fails on a route with no status entry, an unknown status, a note for an unknown
  route, or a `PARITY.md` that no longer matches `status.json`. `--strict` also fails on stale
  entries. `--seed-status` adds new routes as `todo` and preserves existing entries. `--write`
  refuses to update the table when an existing ledger is missing routes; run `--seed-status
  --write` so the new routes are visible in the diff.

## P0-T11 database fixture

`db-fixture.ts` produces `tests/parity-fixtures/db/compact.dump` with
`compact.json` (format version, bytes, SHA-256, creation time, schema version, seed profile,
seed marker, `pg_dump` version, migration count and history hash). The dump is a CI artefact and
is not committed. `verify` recomputes the checksum; `--strict` also runs `pg_restore --list`.
`restore --yes` restores into `DATABASE_URL_B`; `prepare --yes` restores into `DATABASE_URL_A`
and `DATABASE_URL_B`; both use
`pg_restore --clean --if-exists --no-owner --no-privileges --exit-on-error` and refuse without
`--yes`. `--verify` on `restore`/`prepare`/`smoke-restore` is the non-destructive check.
`smoke --json` emits the committed image manifest; `smoke-restore --yes --assert` checks the
deterministic slice after the restore; `smoke-ci` creates a throwaway `pgw_parity_smoke_*`
database from `PARITY_SMOKE_ADMIN_URL`, restores, asserts and drops it. `PG_BIN_DIR` locates
PostgreSQL 18 binaries when they are not on `PATH`.

`db-fixture.sh` implements the same `dump/adopt/verify/status/smoke-check/smoke-restore/smoke-ci/
restore/prepare` commands and manifest with `pg_dump`, `pg_restore`, `psql`, `sha256sum` and
`stat`, so a CI image without Bun can publish, verify and restore the fixture. Both
implementations verify each other's manifest and the same deterministic slice assertions.

## Limitations

- The Rust edges are ported; `EDGE_UNDER_TEST=rs` exercises the ported routes, so a diff is a
  real parity finding rather than an expected scaffold answer.
- The fake core covers the smoke read paths, not every route. A new parity case for an uncovered
  path needs a branch in `fakeCoreResponse` (or a recorded proxy) before it can pass.
- SSE/streaming, multipart and redirect chains with external hosts are outside the read replayer.
  `fetch` follows no redirects (`redirect: "manual"`), shown by the checkout return case.
- Admin fixtures run from loopback: `enforceLanAccess` trusts `x-real-ip` on loopback, so a
  public client address in an admin fixture would produce `403 ADMIN_LAN_ONLY`.
- The normaliser intentionally hides clocks, generated ids and set order. It does **not** hide
  money, statuses, error codes or business references; those must match exactly.
- The DB differ compares rows by checksum, not by business-key join. It cannot tell you *which*
  row differs inside a table (only count/checksum), and it does not reconcile generated FKs
  automatically. Use the JSON report and a targeted SQL query for the pair that differs.
- `db-fixture` needs `pg_dump`/`pg_restore` 18 and a database seeded with the COMPACT profile for the
  full dump; the committed `db-smoke/compact.sql` needs only `psql` and an empty database.
- `parity-md.ts` writes next to the tool by default because `backend-rs/PARITY.md` is owned by
  the coordinator; pass `--out backend-rs/PARITY.md` when publishing. The table covers the two
  requested inventories only: the object-storage daemon, fake-rails, backup daemon and worker
  runtimes are tracked in the root `PARITY.md` instead.

## Adding a parity case

1. Pick a GET route that already exists in the inventory and whose response the fake core can
   produce. Add a branch to `fakeCoreResponse` if needed.
2. Add a case to `backend-rs/tests/parity-fixtures/reads/<channel>.json` with a unique
   `x-request-id`, deterministic path/query and any auth placeholder.
3. Run `replay.ts --ts-vs-ts --verbose`. Zero diffs is the harness self-check. If the case legitimately
   contains an unordered set or a generated reference, add a `normalize` override rather than
   dropping the field.
4. Once the Rust route is live, run `EDGE_UNDER_TEST=rs bun backend-rs/tools/parity/replay.ts
   --channel <channel>` and record the evidence in `PARITY.md`/the tracker.
5. Keep the status ledger honest: a route is `live-rs` only when the Rust implementation serves
   it in a deployed release, not when a stub answers 404/501.

## Verified in this environment

- `bun backend-rs/tools/parity/replay.ts --ts-vs-ts` → **PASS, 10/10 cases, 0 response diffs,
  0 upstream diffs**, with the real `checkout-back`, `merchant-back` and `admin-back` services
  started against the mTLS fake core.
- `bun test backend-rs/tools/parity/normalize.test.ts` → 13/13.
- `bun test backend-rs/tools/parity/fixtures.test.ts` → 3/3 (ten-case shape, placeholder
  expansion, inventory seeding).
- `bun backend-rs/tools/parity/parity-md.ts --check` → 1,152 routes up to date; missing/invalid
  status and stale markdown were negative-tested.
- `db-diff.ts` equal/diff scenarios and `db-fixture.ts` dump/verify/restore were exercised
  against throwaway PostgreSQL 18 databases.
