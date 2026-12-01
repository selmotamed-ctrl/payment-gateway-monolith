# Parity harness runbook

Exact commands for the TS-vs-Rust parity evidence. The harness never builds Rust: build the
release binaries first (`cargo build --release --workspace`) or point the `PARITY_*_BIN`
variables at a build. `bun` and Bun >= 1.2 are required for the DB fixture (`Bun.SQL`). Test
commands do nothing but run the harness; they never touch the production stack.

All examples use a local PostgreSQL 18 and Redis:

```bash
export PG_ADMIN='postgresql://pgw_test:pgw_test@127.0.0.1:5432/postgres'
export DATABASE_URL_A='postgresql://pgw_test:pgw_test@127.0.0.1:5432/parity_ts'
export DATABASE_URL_B='postgresql://pgw_test:pgw_test@127.0.0.1:5432/parity_rs'
export REDIS_URL='redis://127.0.0.1:6379'
export PARITY_TMP_DIR='/tmp/opencode/parity'
```

Create the two empty databases once (the harness creates its own when you pass `--template`, but
prepared databases are faster for repeated runs):

```bash
psql "$PG_ADMIN" -c 'CREATE DATABASE parity_ts TEMPLATE template0 ENCODING '\''UTF8'\'';'
psql "$PG_ADMIN" -c 'CREATE DATABASE parity_rs TEMPLATE template0 ENCODING '\''UTF8'\'';'
```

The dual-database replay requires the **Sandbox** execution plane in both databases. With
`--template` it stamps that itself before migrating, which is the recommended path. For prepared
databases, run the migrator with the plane GUC set (the v38 migration reads it):

```bash
DATABASE_URL='postgresql://pgw_test:pgw_test@127.0.0.1:5432/parity_ts?options=-c%20app.execution_plane%3DSANDBOX' \
  bash -c 'cd core-back && bun run migrate-deploy'
DATABASE_URL='postgresql://pgw_test:pgw_test@127.0.0.1:5432/parity_rs?options=-c%20app.execution_plane%3DSANDBOX' \
  backend-rs/target/release/core-rs migrate deploy
```

The harness refuses a pair whose `system_execution_plane` is not `SANDBOX`.

---

## 1. Harness self-check: TypeScript against TypeScript

No database, no Rust, no Fake Rails. This proves the normaliser, fixture loader and edge launcher;
a failure here is a **harness bug**, never a port finding.

```bash
bun backend-rs/tools/parity/replay.ts --ts-vs-ts --verbose \
  --json=/tmp/opencode/parity/self-check.json
```

Expected runtime: **20-40 s** (starts the three real TS edges against the in-process mTLS fake
core). Exit `0` = zero response/upstream diffs; `1` = a case diff; `2` = harness error.

Also run the unit tests that need no database or network:

```bash
bun test \
  backend-rs/tools/parity/normalize.test.ts \
  backend-rs/tools/parity/fixtures.test.ts \
  backend-rs/tools/parity/journeys.test.ts \
  backend-rs/tools/parity/webhook-bridge.test.ts \
  backend-rs/tools/parity/db-fixture.test.ts \
  backend-rs/tools/parity/live-contract.test.ts
```

Expected runtime: **2-5 s**.

---

## 2. TS-vs-Rust read replay

### 2a. Edge surface (plain HTTP)

The self-contained edge pair replay starts the TypeScript edge and the Rust edge itself against the
in-process fake core (no real core or database):

```bash
bun backend-rs/tools/parity/replay.ts --edge-pair=ts-rs \
  --json=/tmp/opencode/parity/edge-pair.json
```

To replay against **already running** edges:

```bash
(cd admin-back && PORT=5101 bun index.ts) &        # TS admin edge
backend-rs/target/release/admin-edge serve &        # Rust admin edge, PORT from its env

PARITY_TS_BASE_URL=http://127.0.0.1:5101 \
PARITY_RS_BASE_URL=http://127.0.0.1:6101 \
  bun backend-rs/tools/parity/read-replay.ts --surface edge --json=/tmp/opencode/parity/edge.json
```

### 2b. Core surface (mTLS)

The simplest real-core read replay starts both cores itself (two scratch databases, both
migrators, both seeds, the read matrix, no journeys):

```bash
bun backend-rs/tools/parity/dual-db-replay.ts \
  --template "$PG_ADMIN" --skip-journeys \
  --json=/tmp/opencode/parity/core-reads.json
```

Expected runtime: **3-6 min** (two migrations + two seeds).

For two **already running** cores, reuse the certificates the core generator produces:

```bash
bun backend-rs/tools/parity/read-replay.ts --surface core \
  --a https://127.0.0.1:4000 --b https://127.0.0.1:4010 \
  --ca  "$PARITY_CORE_PKI_DIR/internal-ca.crt" \
  --cert "$PARITY_CORE_PKI_DIR/checkout-back-client.crt" \
  --key  "$PARITY_CORE_PKI_DIR/checkout-back-client.key" \
  --json=/tmp/opencode/parity/core-reads.json
```

The runner only sends GET/HEAD; a write method is refused with `PARITY_READ_ONLY_VIOLATION`.
Expected runtime: **5-20 s** per 20-40 cases.

### 2c. Edge replay through the release path

`replay.ts` can also start the Rust edge itself (release binary when present) and compare the same
fixtures to the TS edge:

```bash
EDGE_UNDER_TEST=rs bun backend-rs/tools/parity/replay.ts --channel checkout \
  --json=/tmp/opencode/parity/edge-checkout.json
```

---

## 3. Dual-database write replay

The write replayer is the ordered scenario runner. Restore the same fixture into both databases,
then run one scenario against both services and diff the responses and the database:

```bash
# 3a. Committed smoke fixture (schema + deterministic slice)
bun backend-rs/tools/parity/db-fixture.ts smoke --json          # checksum/listing, no DB
DATABASE_URL_B="$DATABASE_URL_B" \
  bun backend-rs/tools/parity/db-fixture.ts smoke-restore --verify   # non-destructive
DATABASE_URL_B="$DATABASE_URL_B" \
  bun backend-rs/tools/parity/db-fixture.ts smoke-restore --yes --assert
# Run the same smoke-restore once with DATABASE_URL_B="$DATABASE_URL_A" so both sides start equal.

# 3b. Full COMPACT fixture if you have one
DATABASE_URL_A="$DATABASE_URL_A" DATABASE_URL_B="$DATABASE_URL_B" \
  bun backend-rs/tools/parity/db-fixture.ts prepare --verify     # checks first, touches nothing
DATABASE_URL_A="$DATABASE_URL_A" DATABASE_URL_B="$DATABASE_URL_B" \
  bun backend-rs/tools/parity/db-fixture.ts prepare --yes

# 3c. One ordered scenario, captured ids interpolated into later steps.
#     The committed scenario is a TEMPLATE (it names LNKPARITY01 and a simplified body):
#     adapt the path/body to the seeded link (LNKPARITY001 in the smoke image) first.
bun backend-rs/tools/parity/write-replay.ts \
  --scenario backend-rs/tests/parity-fixtures/writes/checkout-otp.json \
  --a https://127.0.0.1:4000 --b https://127.0.0.1:4010 \
  --ca  "$PARITY_CORE_PKI_DIR/internal-ca.crt" \
  --cert "$PARITY_CORE_PKI_DIR/checkout-back-client.crt" \
  --key  "$PARITY_CORE_PKI_DIR/checkout-back-client.key" \
  --a-db "$DATABASE_URL_A" --b-db "$DATABASE_URL_B" \
  --confirm-writes --json=/tmp/opencode/parity/write.json
```

Expected runtime: **10-30 s** for the fixture restore; **20-60 s** for a write scenario,
including the database diff. `--confirm-writes` is mandatory; `PARITY_SOURCE_DATABASE_URL` is
refused as a target.

A standalone database diff (after any scenario) is:

```bash
DATABASE_URL="$DATABASE_URL_A" DATABASE_URL_B="$DATABASE_URL_B" \
  bun backend-rs/tools/parity/db-diff.ts --keys payment_attempts=link_id,idempotency_key \
  --json=/tmp/opencode/parity/db.json
```

---

## 4. Fake Rails journey matrix (TS vs Rust)

`dual-db-replay.ts` is the end-to-end evidence: two real databases, both migrators, both seeders,
both cores, one Fake Rails emulator per side and a loopback mTLS webhook bridge. It covers the
runnable Fake Rails rail shapes (and records documented skips):

| Shape | Journeys |
| :--- | :--- |
| OTP_PULL | `edfali-success`, `edfali-wrong-otp`, `sadad-success`, `edfali-decline`, `edfali-timeout`, `edfali-refund`, `edfali-chargeback`, `mobicash-otp`, `yussor-otp`, `sahara-otp` |
| REDIRECT | `mypay-redirect`, `tlync-redirect` |
| QR_DISPLAY | `lypay-qr`, `evo-pay-qr` |
| EMBEDDED | `moamalat-embedded`, `mpgs-embedded` (documented skips) |
| PUSH_APPROVAL | `neompay-push` (documented skip) |
| documented skip | `onepay-otp` (MUTUAL_TLS credentials), `neompay-push`; `moamalat-embedded`/`mpgs-embedded` because the seeded emulator's generic inquiry does not satisfy the blueprint's VERIFY assert (no `Approved` field; `PAID` instead of `CAPTURED`) |

### 4a. Full matrix against the Rust core (recommended)

```bash
bun backend-rs/tools/parity/dual-db-replay.ts \
  --template "$PG_ADMIN" \
  --journeys all \
  --json=/tmp/opencode/parity/journeys.json \
  --markdown=/tmp/opencode/parity/journeys.md
```

Expected runtime: **6-12 min** on a laptop (two migrations + two seeds dominate; each journey is a
few seconds, async rails wait for the webhook/inquiry). Exit `0` = PASS, `1` = any diff, `2` =
prerequisite/harness error.

### 4b. Harness self-check: TS vs TS journeys

Runs the identical matrix with a TypeScript core on both sides. A diff here is a harness/Fake Rails
bug, not a port finding:

```bash
bun backend-rs/tools/parity/dual-db-replay.ts \
  --template "$PG_ADMIN" --ts-vs-ts --journeys all \
  --json=/tmp/opencode/parity/journeys-ts.json
```

### 4c. Rust vs Rust regression

```bash
bun backend-rs/tools/parity/dual-db-replay.ts \
  --a-db "$DATABASE_URL_A" --b-db "$DATABASE_URL_B" \
  --rs-vs-rs --journeys all --skip-migrate --skip-seed \
  --json=/tmp/opencode/parity/journeys-rs.json
```

### 4d. One journey, already prepared databases

```bash
bun backend-rs/tools/parity/dual-db-replay.ts \
  --a-db "$DATABASE_URL_A" --b-db "$DATABASE_URL_B" \
  --skip-migrate --skip-seed \
  --journeys moamalat-embedded,mypay-redirect \
  --verbose
```

The JSON report contains a `railMatrix` array with one row per journey
(`tsStatus`, `rsStatus`, `passed`, `skipped`, `skipReason`) and a `coverage` array that documents
every rail/shape pair. The Markdown report contains the same table.

### 4e. How the async approval works

For `embedded`, `redirect`, `qr` and `push` journeys the harness:

1. initiates the payment;
2. finds the emulator transaction and calls `POST
   /control/checkout-helper/:reference/simulate-action` with `APPROVE_PUSH_OR_QR`;
3. polls the attempt log until a terminal status while the emulator's signed webhook reaches the
   core through the mTLS bridge.

Both sides run the same HTTP step list. The webhook bridge forwards the raw body and signature
headers to `/internal/checkout/inbound/...` with the `checkout-back` client certificate; it never
re-signs or rewrites the payload. These rails deliberately do **not** call the payer `confirm`
endpoint: they have no remote inquiry for local settlement reconciliation, so a premature confirm
would move the attempt to `UNKNOWN` before the callback arrives.

Before the journeys, the harness aligns every `WEBHOOK` channel on both databases to
`correlation_selector = reference`, `dedupe_key_selector = transaction_id`. The production
blueprints use rail-specific selectors (`custom_ref`, `merchantRef`, `MerchantReference`,
`order.id`) that the emulator's shared webhook payload does not carry. This is a Fake Rails
integration gap, not a port difference; the count is recorded under `databases.webhookFixture` in
the JSON report. The bridge also reports `x-real-client-ip: 192.0.2.10` (inside the seeded channel
allowlists) as the trusted checkout edge.

---

## 5. Live-shadow matrix (release binaries)

`tools/live/run.ts` starts the release binaries itself on scratch databases and drives the
20-request matrix:

```bash
bun backend-rs/tools/live/run.ts \
  --admin-url "$PG_ADMIN" \
  --redis-url "$REDIS_URL" \
  --report-dir /tmp/opencode/parity/live
```

Expected runtime: **1-3 min**. It always writes `report.json`/`report.md`; there is no separate
`--json` flag because the report is the artifact.

### The API-token row

`guards.api-token-cannot-use-portal-route` expects **403 `API_TOKEN_SCOPE_VIOLATION`**. This is the
TypeScript contract:

- `core-back/api/internal/merchant.ts` mounts `requireAuthentication`, then
  `requireMerchantPrincipal`, then the API-token scope guard, before any handler authority check;
- `core-back/test/security-regressions/h1h2-authz.test.ts` pins the code;
- the Rust dispatcher enforces the same guard centrally in
  `backend-rs/bins/core-rs/src/routes/mod.rs` (`rejects_api_token_on_merchant_session`) **before**
  `require_authorities`, so a fresh release binary answers the scope code.

If the row reports `AUTHORITY_REQUIRED`, the running `core-rs` binary predates that central guard
(or the guard was moved after the authority rule). Rebuild/redeploy the binary; do **not** relax the
fixture. `backend-rs/tools/parity/live-contract.test.ts` fails if either side's ordering regresses.

---

## 6. Classifying a diff

Work in this order; do not change the normaliser to make a real difference disappear.

1. **Is it a harness artefact?**
   - Run `replay.ts --ts-vs-ts` (edge) and `dual-db-replay --ts-vs-ts` (journeys). A diff there is
     a harness/emulator/normaliser bug.
   - Check the JSON `differences` path. Generated UUIDs, timestamps, release stamps and set order
     are normalised; money, status, codes, references and counts are not.
   - For a journey, check `steps` first, then `dbDifferences`, then `db` (attempt/journal/outbox/
     audit/dispute projection).
2. **Which side matches the TypeScript specification?**
   Run the same case against TS-vs-TS or read the TS source/test. The TS implementation is the
   spec, not the design prose.
3. **Classify:**
   - **TS bug**: TS and Rust differ, and the TS answer contradicts its own documented contract/test
     (for example a wrong amount, missing idempotency, wrong status). Record it against TS and do
     not "fix" Rust to match the bug.
   - **Rust bug**: TS behaviour is consistent with its tests/spec and Rust differs. Record the exact
     path/value in `DEVIATIONS.md` (coordinator owns that file) and the tracker.
   - **Expected deviation**: a documented, intentional difference (for example `SERVER_PDF` answers
     `501 SERVER_PDF_NOT_CONFIGURED` in both; a health payload carries a different queue projection).
     It must already be recorded in `backend-rs/DEVIATIONS.md`; otherwise treat it as a bug.
   - **Environment**: missing credentials/`MUTUAL_TLS` seed, port collision, wrong plane, a stale
     binary, or a database left from another run. Re-run on fresh scratch databases; never classify
     an environment failure as parity.
4. **Evidence to keep:** the JSON report, the Markdown summary, the exact command, the binary
   SHA-256 (`tools/live` records it) and the two status values. Do not paste tokens, OTPs, e-mails,
   phone numbers or DB URLs — the report is already redacted, keep it that way.

---

## 7. CI recipe

```bash
# design/docs gate (repo root)
bun scripts/project-design/build.ts --check

# harness unit tests (no DB/network)
bun test backend-rs/tools/parity/{normalize,fixtures,journeys,webhook-bridge,db-fixture,live-contract}.test.ts

# committed fixture: checksum + listing only (no Bun needed)
backend-rs/tools/parity/db-fixture.sh smoke

# committed fixture: create scratch DB, restore, assert, drop
PARITY_SMOKE_ADMIN_URL="$PG_ADMIN" backend-rs/tools/parity/db-fixture.sh smoke-ci

# TS-vs-TS self-check
bun backend-rs/tools/parity/replay.ts --ts-vs-ts --json=/tmp/opencode/parity/self.json

# dual-DB journeys (needs release binaries and two databases; nightly/manual)
bun backend-rs/tools/parity/dual-db-replay.ts --template "$PG_ADMIN" --journeys all \
  --json=/tmp/opencode/parity/journeys.json
```

`bun scripts/run-exhaustive-suite.sh` and the root CI do not run the dual-DB replay; it is a
manual/nightly evidence run because it needs two databases, the release binaries and a free
loopback port range.

---

## 8. Exit codes and common failures

| Code | Meaning |
| :--- | :--- |
| `0` | PASS / verified |
| `1` | A real diff (response, database or journey) |
| `2` | Harness/prerequisite error (bad URL, missing binary, plane mismatch, assertion failure) |

| Symptom | Fix |
| :--- | :--- |
| `PARITY_DATABASE_SOURCE_MISSING` | Pass `--template <maintenance URL>` or both `--a-db`/`--b-db`. |
| `PARITY_PLANE_MISMATCH` | Stamp both databases `SANDBOX` before migrating (see the top of this file). |
| `BINARY_MISSING` / `PARITY_CORE_START_FAILED` | `cargo build --release --workspace`, or set `PARITY_RS_CORE_BIN`/`PARITY_FAKE_RAILS_BIN`. |
| `PARITY_OTP_NOT_FOUND` | Fake Rails did not create a transaction: check the gateway credential seed and that the link is Sandbox. |
| `PARITY_JOURNEY_NOT_SETTLED` | The webhook bridge target was not set, the emulator scenario was not reset, or the rail's callback signature is wrong. Check `bridge.received()` and the core log. |
| `PARITY_SMOKE_ASSERTION_FAILED` | The restored image is not the committed slice (wrong manifest, partial restore, wrong search_path). |
| `DB_FIXTURE_CHECKSUM_MISMATCH` | The file changed without regenerating `compact.json`; re-run `dump`/`dump-plain` and commit both. |
| Port already in use | The launchers use ephemeral ports except the live matrix; pass `--*-port` there. |
