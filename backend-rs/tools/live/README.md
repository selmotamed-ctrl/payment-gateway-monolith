# `tools/live` — live-shadow smoke runner

Starts the **release binaries** against a scratch PostgreSQL 18 + Redis on loopback and drives a
real request matrix through the internal mTLS channels and the edge listeners. A green run is
evidence that `core-rs`, the three edge binaries and `object-storage-daemon-rs` served those routes
themselves; it is the evidence source for moving route rows from `ported` to `live-rs`. It is not a
unit test and not a dual-database replay.

## Prerequisites

- Release binaries in `backend-rs/target/release` (`cargo build --release --workspace`):
  `core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `object-storage-daemon-rs`.
- A PostgreSQL 18 superuser reachable with the `--admin-url` maintenance URL.
- `bun`, `openssl`, `psql`, `createdb`/`dropdb` on `PATH`.
- The ports in `--ports` free (object 4095, core 4100, admin 4101, merchant 4102, checkout 4103),
  or override them.

## Run

```bash
# Everything (recommended)
bun backend-rs/tools/live/run.ts

# A subset, with explicit binaries and a scratch Redis
bun backend-rs/tools/live/run.ts \
  --bin-dir backend-rs/target/release \
  --admin-url postgresql://postgres@127.0.0.1:55432/postgres \
  --redis-url redis://127.0.0.1:56379 \
  --only health,guards,admin,merchant,checkout,object-storage
```

The runner creates `pgw_shadow*` databases, applies the Rust migrators (`migrate deploy`,
`migrate audit deploy`, `migrate log deploy`), seeds the minimal fixture, generates an internal CA
and the service/client certificates with `openssl`, starts the five binaries, waits for `/health`,
runs `collection.ts`, and writes `report.json` / `report.md` next to the tool. It always stops the
children; add `--keep` to keep the temp directory with logs, `--keep-db` to keep the databases.

## Options

| Flag | Default | Meaning |
| :--- | :--- | :--- |
| `--admin-url` | `$PG_LIVE_SHADOW_ADMIN_URL` or `postgresql://postgres@127.0.0.1:55432/postgres` | Maintenance database URL |
| `--bin-dir` | `backend-rs/target/release` | Directory with the five binaries |
| `--db-prefix` | `pgw_shadow` | Scratch database prefix (lowercase) |
| `--report-dir` | `backend-rs/tools/live` | Report location |
| `--redis-url` | — | Reuse Redis instead of starting one |
| `--redis-port` | `56379` | Managed Redis port |
| `--object-port` / `--core-port` / `--admin-port` / `--merchant-port` / `--checkout-port` | 4095 / 4100 / 4101 / 4102 / 4103 | Listeners |
| `--only` | all | Comma list: `health,guards,admin,merchant,checkout,object-storage` |
| `--startup-timeout-ms` / `--request-timeout-ms` / `--stream-timeout-ms` | 120000 / 15000 / 5000 | Budgets |
| `--list` | — | Print the request matrix and exit |
| `--print-collection` | — | Print a Postman v2.1 collection and exit |
| `--keep` / `--keep-db` | — | Keep secrets/logs / databases for inspection |

## What the matrix covers

- `/health` for core and the three edges; implementation marker and release/commit identity.
- Unauthenticated refusals, internal mTLS refusal without a client certificate, and edge guards.
- Admin login, `auth/me`, a representative read list/detail, audit and dashboard counters.
- Merchant login, wallets, payments, links, cash-outs, disputes, applications and the report
  catalog.
- Checkout pay summary for a seeded link, plane guards and the sandbox inspector.
- Object storage `PUT`/`GET`/`HEAD`/trash/list over mTLS.
- SSE status stream (first frame) and negative controls (wrong method, wrong token, wrong plane).

Bodies are recorded as a hash plus a key-shaped "shape", never as text; tokens/emails/phones/DB
URLs are masked. The report is suitable for attaching to a cutover preflight.

## Notes

- The fixture is minimal by design: it creates the staff admin, one merchant + wallet +
  application + API token, a gateway/rail/route/credential set, a payment link and the platform
  settings the matrix reads. It does not run the synthetic seeder.
- A green run does not prove every route: it proves the listed families. Extend `collection.ts`
  when a new family needs live evidence.
- `guards.api-token-cannot-use-portal-route` deliberately expects `403 API_TOKEN_SCOPE_VIOLATION`
  (the TypeScript contract), not `AUTHORITY_REQUIRED`. The Rust dispatcher enforces the scope code
  centrally before the authority rule; a release binary that predates that guard fails the row.
  `tools/parity/live-contract.test.ts` pins both orderings.
