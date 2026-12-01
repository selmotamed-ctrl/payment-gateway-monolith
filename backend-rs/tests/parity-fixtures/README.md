# Parity fixtures

Inputs for `backend-rs/tools/parity/replay.ts` and the P0-T11 database fixture helper.

```
reads/              edge read replay (10 curated cases, fake core)
core-reads/         core read replay against a running TS/Rust core (mTLS)
writes/             dual-database write scenarios (captured variables + db rules)
generated/          optional output of `replay.ts --seed-from-inventory` (not committed)
db/                 optional full COMPACT pg_dump + manifest (CI artefact, not committed)
db-smoke/           committed small schema-46 image + MANIFEST (P0-T11, ~0.7 MB)
```

`reads/` is the deterministic edge smoke set for `replay.ts` (fake core).
`core-reads/` is consumed by `read-replay.ts --surface core`: both cores must point at the same
restored fixture, and the runner only sends GET/HEAD.
`writes/` is consumed by `write-replay.ts`: one ordered scenario, run once against A and once
against B, then compared response-by-response and database-by-database. Adapt the template paths
to the seeded link before a real run.
`db-smoke/` is restored into an empty database in CI; its checksum, table count and data-table
listing are verified without a database. `db/` stays the full COMPACT volume artefact.

## Fixture format

A file is either a bare JSON array of cases or:

```json
{
  "channel": "checkout",
  "cases": [
    {
      "name": "payer link view",
      "method": "GET",
      "path": "/api/v1/pay/LNKPARITY01",
      "headers": {
        "accept": "application/json",
        "x-request-id": "parity-checkout-0001",
        "x-forwarded-for": "203.0.113.10"
      },
      "body": null,
      "normalize": {
        "unorderedPaths": ["visible_rails"],
        "placeholders": [
          { "name": "generated-ref", "pattern": "^PARITY-REF-\\d+$", "placeholder": "<ref>" }
        ]
      },
      "notes": "why this case exists"
    }
  ]
}
```

- `channel` is `checkout`, `merchant` or `admin`; it may also come from the filename
  (`merchant.json`, `merchant-lists.json`).
- `method`/`path` are the public edge route. `headers` are sent unchanged to both edges.
- `body` is serialised as JSON and gets `content-type: application/json` when present.
- `normalize` is per-case; it overrides the defaults documented in
  `backend-rs/tools/parity/README.md` (drop/keep keys and paths, unordered/ordered paths and
  keys, extra placeholders, header allowlist/prefixes, key order, rate-limit pinning, detail
  messages, status).
- Every case must reach the fake core exactly once. Pin `x-request-id` so the upstream request
  can be paired and compared. Use a distinct id per case.

Placeholders expanded in headers, path and string bodies:

| Placeholder | Value |
| :--- | :--- |
| `{{PARITY_MERCHANT_TOKEN}}` | synthetic HS256-shaped session, `aud=payment-gateway-merchant` |
| `{{PARITY_ADMIN_TOKEN}}` | synthetic session, `aud=payment-gateway-admin`, `authorities:["*"]`, `typ/iss/exp` valid for the admin edge guard |

Override them with `PARITY_MERCHANT_TOKEN` / `PARITY_ADMIN_TOKEN`. They are **not** production
credentials: the edge only reads the claims; the fake core does not verify signatures.

Admin cases stay on loopback. `admin-back`'s `enforceLanAccess` prefers `x-real-ip` when the
immediate peer is loopback, so do not add a public `x-real-ip` to an admin fixture unless
`ADMIN_LAN_CIDRS` is widened for the run.

## Fake-core routes used by the smoke set

| Fixture | Public route | Fake-core route |
| :--- | :--- | :--- |
| checkout 1 | `GET /api/v1/pay/LNKPARITY01` | `GET /internal/checkout/pay/LNKPARITY01` |
| checkout 2 | `GET /api/v1/pay/LNKPARITY01/logs/ATT-PARITY-0001` | `GET /internal/checkout/pay/.../logs/...` |
| checkout 3 | `GET /api/v1/return/RETPARITYTOKEN01` | `GET /internal/checkout/return/RETPARITYTOKEN01` |
| checkout 4 | `GET /api/v1/verify/certificate/ABCDEF0123456789` | `GET /internal/checkout/academy/certificates/...` |
| merchant 1–3 | `/api/v1/merchant/{payments,links,wallets}` | `/internal/merchant/...` |
| admin 1–3 | `/api/v1/admin/{stats/overview,merchants,rails}` | `/internal/admin/...` |

The fake core's shapes are synthetic but carry the volatility a real service has (UUIDs, ISO
timestamps, request ids, release/commit), so the normaliser is exercised on every run.

## Seeding from the real inventory

```bash
bun backend-rs/tools/parity/replay.ts --seed-from-inventory [<dir>] --per-channel 4
```

Writes `generated/<channel>.json` from the GET routes in
`backend-rs/tests/golden-vectors/route-inventory/edge-routes.json` (parameterless routes first,
then parameterised routes with `INVENTORY_PARAM_VALUES` samples). Generated cases are a starting
point: check the query contract, add a fake-core branch when the response shape matters, and move
the curated case into `reads/` once it is meaningful. The default replay input is `reads/`, so
generated files never replace the smoke set silently.

## Database fixtures (P0-T11)

`backend-rs/tools/parity/db-fixture.ts` and `db-fixture.sh` share one manifest shape
(`compact.json`) and two dump formats:

- `db-smoke/compact.sql` — committed, deterministic, 658,182 bytes (~0.7 MB), schema 46 plus a
  COMPACT-shaped reference slice (1 merchant/user/wallet/application/link and one gateway/rail/
  route). Restore it into an empty database and run the smoke replay. Details and the stable ids:
  `db-smoke/README.md`.
- `db/compact.dump` — the full COMPACT seed; a CI artefact, never committed.

```bash
# no Bun and no database: checksum + schema/table restore listing
backend-rs/tools/parity/db-fixture.sh smoke
backend-rs/tools/parity/db-fixture.sh smoke --json
backend-rs/tools/parity/db-fixture.sh smoke-restore --verify   # non-destructive

# CI restore into an empty database, with post-restore assertions
DATABASE_URL_B=postgresql://pgw_test:pgw_test@127.0.0.1:5432/parity_rs \
  backend-rs/tools/parity/db-fixture.sh smoke-restore --yes --assert

# one command: create scratch DB, restore, assert, drop
PARITY_SMOKE_ADMIN_URL=postgresql://pgw_test:pgw_test@127.0.0.1:5432/postgres \
  backend-rs/tools/parity/db-fixture.sh smoke-ci

# full COMPACT artefact (needs a COMPACT-seeded database)
DATABASE_URL=postgresql://pgw_test:pgw_test@127.0.0.1:5432/seeded \
  backend-rs/tools/parity/db-fixture.sh dump
backend-rs/tools/parity/db-fixture.sh verify --strict
DATABASE_URL_B=postgresql://pgw_test:pgw_test@127.0.0.1:5432/parity_rs \
  backend-rs/tools/parity/db-fixture.sh restore --yes
```

`restore` is destructive for a custom dump (`--clean --if-exists`) and needs an empty database for
a plain dump; both refuse without `--yes`. After a write scenario, compare the two databases with
`tools/parity/db-diff.ts`.

## Adding a case

1. Confirm the route is in the inventory and the fake core can produce a deterministic response.
2. Add the case with a unique `x-request-id` and the right auth placeholder.
3. Run `bun backend-rs/tools/parity/replay.ts --ts-vs-ts --verbose`; zero diffs is the self-check.
4. If a field is genuinely volatile, express it as a `normalize` rule; do not remove assertions.
5. When the Rust route is live, run with `EDGE_UNDER_TEST=rs` and record the result in
   `backend-rs/tools/parity/status.json` / the tracker.
