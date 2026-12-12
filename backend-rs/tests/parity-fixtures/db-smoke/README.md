# Small committed parity database fixture (P0-T11)

`compact.sql` is a deterministic `pg_dump --format=plain` image of the PostgreSQL 18 schema 46
(`backend-rs/db/migrations`, 51 migrations) plus a COMPACT-shaped reference slice. It exists so a
CI job can restore a known database and replay the read/write smoke set without shipping the full
COMPACT seed (which is hundreds of MB and stays a CI artefact in `../db/compact.dump`).

- Size: 658,182 bytes (~0.7 MB plain SQL, well under the 5 MB CI budget).
- SHA-256: `40bca2667b2f9b497817338bdc7fb7b92798bb857eef48f0f90e2c1916f0511b`.
- Manifest: `compact.json` (`format: pg_dump-plain`, table count, data-table listing, schema and
  migration-history pin).
- Schema: 199 tables, 0 views (the `pg_stat_statements` extension views are not in this image);
  432 journal-line partitions attached.
- Data (one row each): `schema_versions` (46), `system_execution_plane` (`LIVE`), one ACTIVE
  merchant and its `MERCHANT_ADMIN` user, one LYD wallet with its GL account + shard 0 + checkpoint,
  one ACTIVE application, one link (`LNKPARITY001`, 25.0000 LYD), one LIVE gateway + OTP_PULL rail
  + ACTIVE route, and one typed platform setting (`parity.fixture`).

The fixture contains no PII, no secrets, no audit history and no ledger postings: it is a shape and
reference-data fixture, not a COMPACT volume test.

## Verify (no Bun, no database)

```bash
backend-rs/tools/parity/db-fixture.sh smoke
backend-rs/tools/parity/db-fixture.sh smoke --json
backend-rs/tools/parity/db-fixture.sh smoke-check       # non-destructive alias
backend-rs/tools/parity/db-fixture.ts smoke --json      # Bun implementation, same manifest
```

This recomputes the SHA-256/size, then derives the schema listing from the SQL and compares the
table count, view count and data-table list with the manifest. `tools/parity/db-fixture.test.ts`
runs the same check in the TypeScript test suite, and `tools/parity/db-fixture.ts verify` accepts
the plain format too.

## Restore (destructive: use a fresh database)

```bash
DATABASE_URL_B=postgresql://pgw_test:pgw_test@127.0.0.1:5432/pgw_parity_restore \
  backend-rs/tools/parity/db-fixture.sh smoke-restore --yes --assert
```

`--assert` runs the deterministic slice checks (`schema_versions` 46, plane `LIVE`, link
`LNKPARITY001`, gateway `parity_edfali`, rail `edfali`, at least 150 base tables). `--verify`
stops after the checksum/listing check and never touches a database.

The plain dump creates the schema itself, so the target must be an empty database and the restoring
role must be a superuser or the database owner (the dump creates the `btree_gin`, `pg_trgm` and
`pg_stat_statements` extensions, exactly as the migrations do). `restore` and `prepare` in the same
script also understand `pg_dump-plain`.

## One-command CI check (creates and drops a scratch database)

```bash
PARITY_SMOKE_ADMIN_URL=postgresql://pgw_test:pgw_test@127.0.0.1:5432/postgres \
  backend-rs/tools/parity/db-fixture.sh smoke-ci
PARITY_SMOKE_ADMIN_URL=... backend-rs/tools/parity/db-fixture.ts smoke-ci --json
```

`smoke-ci` creates `pgw_parity_smoke_<pid>_<time>`, restores the committed image, runs the
assertions and drops the database on every exit path. It refuses any other database name.

## Regenerate

1. Create an empty scratch database on a PostgreSQL 18 cluster whose migrations are current.
2. Load the schema (`pg_dump --schema-only` of a migrated database, or run the migrator).
3. Load the deterministic slice (`compact`-shaped rows; see the table list above) with fixed ids and
   timestamps (`2026-01-01 00:00:00`).
4. Run the helper; it strips the random `\restrict`/`\unrestrict` lines and the `pg_dump` version
   banner so repeated dumps of the same database are byte-identical:

```bash
DATABASE_URL=postgres://postgres@127.0.0.1:55432/pgw_parity_smoke \
SYNTHETIC_SEED_PROFILE=COMPACT-SLICE \
  backend-rs/tools/parity/db-fixture.sh dump-plain
```

Re-running the dump against the same populated database produced byte-identical SQL while this
fixture was committed (verified with `cmp`). Review the new manifest and commit both files.

## Stable ids used by replay fixtures

`backend-rs/tools/parity/fixtures.ts` exports `SMOKE_FIXTURE` with the same ids, and the inventory
sample values point at them, so `--seed-from-inventory` cases address real rows in this image.
