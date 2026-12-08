# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-page`
- **Run:** `pg-bench-20261207160100`
- **Started:** 2026-12-07T16:01:00.775232159+00:00
- **Finished:** 2026-12-07T16:01:32.787735412+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2513c-ac3b-706e-9aa6-30e34b1517ad`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 25617.20 | 256172 | 0 | 0 | 0.3 | 0.5 | 0.6 | 1.0 | 108.7 |
| 16 | 29970.20 | 299702 | 0 | 4 | 0.5 | 0.9 | 1.1 | 2.0 | 115.4 |
| 32 | 32881.70 | 328817 | 0 | 12 | 1.0 | 1.7 | 2.1 | 3.1 | 113.7 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 32881.70 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 373%, `edges` 207%, `fake-rails` 0%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `core`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 1 ms → **~1 ms server-side estimate** (network ≈ 3% of raw p50).
- **Headroom at the reference stage:** CPU 37% free, memory 29% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 65763.4/s | CPU is the limiting resource at 63% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 131526.8/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |
| Add a second core node | 59187.1/s | Core is the hottest tier. Two core nodes behind the edges should roughly double HTTP/guard capacity if the DB and Fake Rails stay below saturation; the single-primary ledger write path remains the long-term vertical limit. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 25617.20 | 43% / 44% | 1.34 | 70% | 17% | 0.0 / 0 | 263.6 | 0.04 | core 249% |
| 16 | 29970.20 | 63% / 64% | 1.23 | 70% | 17% | 0.0 / 0 | 308.8 | 0.06 | core 418% |
| 32 | 32881.70 | 63% / 63% | 1.12 | 71% | 17% | 0.0 / 0 | 362.2 | 110.46 | core 373% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 32 at 32881.70 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 11
- CPU cores: 16
- Max 1-minute load: 23.38
- Max CPU busy: 64%
- Max iowait: 0%
- Min available memory: 9343 MiB
- Max memory used: 71%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 9340
- Rollbacks: 0
- WAL bytes: 696533672
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-page --closed-loop --stages ...
```

