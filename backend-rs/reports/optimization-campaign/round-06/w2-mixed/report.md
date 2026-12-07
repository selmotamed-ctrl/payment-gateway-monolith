# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `pg-bench-20261207123648`
- **Started:** 2026-12-07T12:36:49.281600916+00:00
- **Finished:** 2026-12-07T12:37:21.288230785+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25081-bab1-70c9-88a3-50bd64fa720d`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 1074.90 | 10749 | 0 | 4 | 9.0 | 14.8 | 17.5 | 78.4 | 136.1 |
| 16 | 1347.10 | 13471 | 0 | 16 | 13.4 | 23.2 | 26.5 | 100.8 | 115.6 |
| 32 | 1467.00 | 14670 | 0 | 32 | 24.4 | 43.5 | 55.9 | 138.0 | 170.1 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1467.00 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** reached at concurrency 32 (1467.00/s achieved).
- **Limiting resource:** `CPU` — CPU busy 88% average, 88% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 292%, `other` 636%, `other-pg` 87%, `redis` 12% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 24 ms → **~24 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 12% free, memory 33% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 2934.0/s | CPU is the limiting resource at 88% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 5868.0/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 1074.90 | 54% / 55% | 1.06 | 66% | 17% | 0.2 / 1 | 10809.4 | 39.81 | other 480% |
| 16 | 1347.10 | 75% / 76% | 1.07 | 66% | 18% | 0.0 / 0 | 15259.8 | 65.86 | other 708% |
| 32 | 1467.00 | 88% / 88% | 1.17 | 67% | 17% | 0.0 / 0 | 14847.5 | 242.50 | other 636% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 32 at 1467.00 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 11
- CPU cores: 16
- Max 1-minute load: 18.69
- Max CPU busy: 88%
- Max iowait: 0%
- Min available memory: 10553 MiB
- Max memory used: 67%
- Max DB backends: 45 (18% of the connection limit)
- Max waiting locks: 1
- Commits: 392887
- Rollbacks: 0
- WAL bytes: 2407817632
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario mixed --closed-loop --stages ...
```

