# Parity CI entrypoint (P0-T10 / P0-T11)

`run-ci.sh` chains the fixture, the read replay, the dual-database write replay, the semantic DB
diff and the report/cutover gate. It is deliberately a plain shell script: CI needs PostgreSQL 18
client tools, Bun and the two running services, nothing else.

Required environment:

| Variable | Meaning |
| :--- | :--- |
| `PARITY_TS_BASE_URL` | TS edge or core base URL. |
| `PARITY_RS_BASE_URL` | Rust edge or core base URL. |
| `PARITY_TS_DATABASE_URL` | Database written by the TS side. |
| `PARITY_RS_DATABASE_URL` | Database written by the Rust side. |
| `PARITY_SOURCE_DATABASE_URL` | Source database; refused as a target. |
| `PARITY_SCENARIO` | Write scenario JSON (default `tests/parity-fixtures/writes/checkout-otp.json`). |
| `PARITY_WORK_DIR` | Evidence directory (default `/tmp/opencode/parity`). |
| `PARITY_SURFACE` | `edge` or `core` (default `core`). |
| `PARITY_CORE_CA/CERT/KEY` | Client TLS for a `core` run over HTTPS. |
| `PARITY_MIGRATE_STATUS` | Optional `core-rs migrate status --json` evidence. |
| `PARITY_CUTOVER` | `1` enables the strict cutover gate (requires all four evidence sources). |
| `PARITY_PREFIX` | Cutover route prefix (default `checkout`). |

The fixture must already exist (`tools/parity/db-fixture.sh dump`). `run-ci.sh` verifies it, then
restores it into **both** scratch databases. `PARITY_SOURCE_DATABASE_URL` is passed to every
destructive step and must differ from both targets.

The write scenario creates data, so a second run should recreate both databases from the fixture
(a fresh CI job does this automatically). The read replay runs first so a read regression is
reported before any write.
