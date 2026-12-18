# Checkout path stress optimization — 2026-12-06

Single-host test deployment `102.203.203.96` (2 vCPU, 3.9 GiB), Live + Sandbox, Fake Rails,
object vault and backup daemon co-located. Every run used the real `checkout-e2e` journey
(link page → initiate → confirm with the Edfali OTP), a closed-loop set of workers, reversible
velocity/limit/route-health fixtures and the 1 Hz host/DB sampler. No production data was involved.

## Result

| Run | Layout | Concurrency | Journeys/s | Failures | CPU avg/max | Hottest tier |
| :--- | :--- | ---: | ---: | ---: | ---: | :--- |
| Baseline `pg-bench-stress-006` | 6 links, PgBouncer, sandbox + backup + object storage running, original code | 16 | 4.80 | 0 | 98% / 99% | postgresql 74% |
| Baseline | same | 32 | 4.53 | 0 | 97% / 98% | postgresql 71% |
| Final `pg-bench-links256` | 256 links, direct core→PostgreSQL, Live only, optimized code | 16 | 6.40 | 0 | 93% / 98% | postgresql 79% |
| Final | same | 32 | **6.87** | 0 | 96% / 100% | postgresql 84% |
| Final | same | 48 | 7.07 | 11 | 94% / 99% | postgresql 84% |
| Final all-services | 256 links, sandbox + backup + object storage restarted | 16 | 5.60 | 0 | 96% / 98% | postgresql 79% |
| Final all-services | same | 32 | 6.53 | 0 | 97% / 99% | postgresql 82% |

- **Clean peak without failures: 6.87 journeys/s at concurrency 32**, up from 4.80/s (+43%).
- At concurrency 48 the box reaches 7.07/s but starts returning errors (11/110 journeys), so it is
  past the safe operating point.
- With the full co-located service set restored (sandbox core, backup daemon, object vault), the
  clean peak is 6.53/s; the extra services cost about 5–8% on this 2-core box.
- The box is CPU-bound in every final run: 96–100% host CPU, PostgreSQL 129–84% of one core, core
  ~30–35%, Fake Rails ~30%, edges ~5%.

## What was changed

| # | Change | Evidence | Safety / trade-off |
| :--- | :--- | :--- | :--- |
| 1 | **Direct core→PostgreSQL on a co-located host** (`PGBOUNCER_ENABLED=false`) | PgBouncer was 27% of one core; direct removed it (1%) and lifted the C=16/C=32 peak from 5.5 to 6.2–6.9/s | Single-host / single-core deployment only; multi-node still needs the pooler. Connection count stayed at 15% of `max_connections`. |
| 2 | **Sharded `rm_ledger_daily_balances`** keyed by `(date, account, currency, shard_id)` plus a summing summary view | The old one-row-per-account projection was ~63 ms per posting (17 s of DB time in a 30 s run) and serialised every checkout | Additive column/key and a view; report readers can keep the old grain via `rm_ledger_daily_balances_summary`. Migration is in `20261206150000_ledger_projection_shards_and_hot_indexes`. |
| 3 | **TTL cache for route daily totals** | The day-wide `SUM(total_charged_amount)` ran 640 times (36.5 s of DB time); with a 1 s cache it ran 61 times (5.9 s) | Feeds rail visibility and the daily-cap eligibility check, never a ledger balance; the cap boundary can lag by up to the TTL. `ROUTE_DAILY_TOTAL_CACHE_MS` controls it; 0 disables. |
| 4 | **AML window covering indexes + enum-typed status predicate + 1 s cache** | The AML count/amount scans were 323 calls / 43 s; after the covering indexes, inline enum status list and cache they are 78 calls / 8.3 s | Indexes are additive. The 1 s cache is per merchant/application/currency; the next attempt sees the prior second. `AML_WINDOW_CACHE_MS=0` disables it. |
| 5 | **`merchant_events` dedupe index** | The `NOT EXISTS` insert was ~20 ms per event (4.1 s in a 30 s run); the index turns it into a ~1 ms index scan | Index on the default partition (`merchant_events_default_dedupe_idx`). Future partitions must create the same index. |
| 6 | **PostgreSQL sizing corrected on the test box** | The 4 GiB host had `shared_buffers=8GB`, `effective_cache_size=24GB`, `work_mem=32MB`, `max_connections=300` | Now 1 GiB / 3 GiB / 8 MB / 150. Same or better throughput and no risk of touching an 8 GiB shared buffer set on a 4 GiB host. Set `PG_RAM_GB=4` in the deploy env to make this reproducible. |
| 7 | **Live-only footprint measured** | Stopping the unused sandbox core, backup daemon and object vault raised the peak from 6.53 to ~7.0/s | Environment choice, not a product change. On a production host the sandbox plane should be sized separately or disabled. |
| 8 | **Benchmark safety** | Stacking two `--raise-limits` fixtures could overwrite the original env backup with the raised file | The fixture now refuses to start when a `.pgbench.bak` exists; cleanup must run first. |

## SQL profile before/after (same journey, representative runs)

| Query | Before | After | Change |
| :--- | ---: | ---: | :--- |
| Link `FOR UPDATE` lookup | ~122 ms/call | ~72 ms/call (6 links); near-zero waits with 64+ links | Link-row serialisation is a fixture/popular-link property, not the CPU limit |
| Ledger shard upsert | ~123 ms/call | ~12–19 ms/call | Wallet shard width + less transaction contention |
| Daily route totals | 640 calls / 36.5 s | 61 calls / 5.9 s | 1 s visibility cache |
| AML count | 323 calls / 26 s | 78 calls / 5.1 s | Covering index + inline enum statuses + 1 s cache |
| AML amount bands | 323 calls / 17 s | 78 calls / 3.2 s | Same |
| `rm_ledger_daily_balances` | 274 calls / 17 s (~63 ms) | 259 calls / 2.9 s (~11 ms) | Sharded projection |
| `merchant_events` dedupe | 207 calls / 4.1 s (~20 ms) | not in the top 10 (~1 ms) | Expression index |
| Journal balance trigger | 2.8 ms/line | ~3.5–4.3 ms/line | Still a per-line trigger; candidate for a statement-level check |

The link lookup/update still dominates with a small link pool, but a 64-link or 256-link pool
reduces waiting locks to near zero and does not change the CPU-bound plateau. This matches real
traffic better: a single popular link is a legitimate serialisation point, not the system limit.

## Reproduce

```bash
cd backend-rs
cargo build --release -p pg-bench

# 256 links, route-health override, velocity relaxed, edge limits raised
./target/release/pg-bench --env ../deploy/pg-dev/deploy.env fixtures \
  --run-id bench-final --out /tmp/pg-bench-final --links 256 --link-sleep-ms 20 \
  --velocity relaxed --raise-limits --route-health override

./target/release/pg-bench --env ../deploy/pg-dev/deploy.env run \
  --fixtures-dir /tmp/pg-bench-final --scenario checkout-e2e \
  --stages 16,32,48 --duration 15s --warmup 3s --closed-loop

./target/release/pg-bench --env ../deploy/pg-dev/deploy.env cleanup --run /tmp/pg-bench-final
```

Run `preflight` first and use `--profile stress` only on a test deployment. The capacity result
assumes: Live plane only, direct local PostgreSQL, 2 vCPU / 4 GiB, 256 links, no external network
between core and DB, and Fake Rails co-located. The network RTT from the generator is ~110 ms and is
reported separately as a payer latency floor.

## Remaining opportunities (safe next steps)

1. **Fake Rails CPU (~30% of one core)** is the largest non-product cost on this box. It is a test
   double; moving it to its own host or using an in-memory/stub rail would reveal more core/DB
   headroom.
2. **Journal balance trigger** is per line; a single deferred statement-level check per entry would
   remove ~3–4 ms per line (5 lines/entry).
3. **AML window** still scans the last 24 h approximately once per second per merchant. A rolling
   5-minute bucket summary updated transactionally would remove the remaining 8 s of DB time, at
   the cost of a trigger and a boundary approximation.
4. **Link row lock** is legitimate for a popular link. If a high-throughput single link is a real
   requirement, reserve the slot in a short transaction and re-read/revalidate before finalize;
   this is a correctness-sensitive change and should be designed separately.
5. **Multi-node / split-tier measurements** (PostgreSQL on its own host, distributed generators,
   30–60 min soak) are still needed before quoting fleet capacity. The current numbers are a
   single-host lower bound.
