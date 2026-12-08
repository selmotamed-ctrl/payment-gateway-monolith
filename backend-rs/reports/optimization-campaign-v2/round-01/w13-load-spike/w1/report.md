# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `w1-v2r1-1796673225`
- **Started:** 2026-12-07T19:53:46.590759042+00:00
- **Finished:** 2026-12-07T19:55:52.244637430+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25211-c57a-7630-9b76-6b8813e38482`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 921.05 | 18421 | 0 | 8 | 8.1 | 10.2 | 13.6 | 139.9 | 232.6 |
| 16 | 1020.20 | 20404 | 0 | 16 | 13.0 | 36.7 | 57.6 | 157.5 | 615.2 |
| 32 | 824.15 | 16483 | 0 | 30 | 30.2 | 78.7 | 132.3 | 289.2 | 528.7 |
| 64 | 1121.25 | 22425 | 0 | 64 | 54.7 | 65.6 | 134.0 | 247.6 | 357.0 |
| 96 | 1135.60 | 22712 | 0 | 96 | 80.6 | 98.5 | 217.1 | 316.0 | 485.2 |
| 128 | 1147.15 | 22943 | 0 | 127 | 106.4 | 130.7 | 259.1 | 315.1 | 468.8 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1147.15 journeys/s at concurrency 128 (tested up to concurrency 128).
- **Resource saturation:** reached at concurrency 32 (824.15/s achieved).
- **Limiting resource:** `CPU` — CPU busy 92% average, 99% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 4%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 30 ms → **~30 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 8% free, memory 34% free, PostgreSQL connections 82% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 1648.3/s | CPU is the limiting resource at 92% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 3296.6/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 921.05 | 47% / 51% | 0.14 | 57% | 16% | 0.0 / 0 | 10379.5 | 65.12 | other-pg 3% |
| 16 | 1020.20 | 76% / 100% | 0.32 | 64% | 17% | 0.3 / 2 | 12114.1 | 94.52 | other-pg 3% |
| 32 | 824.15 | 92% / 99% | 0.79 | 66% | 18% | 0.4 / 2 | 8793.7 | 48.76 | other-pg 4% |
| 64 | 1121.25 | 89% / 92% | 1.17 | 68% | 17% | 0.3 / 2 | 12716.7 | 68.79 | other-pg 4% |
| 96 | 1135.60 | 89% / 92% | 1.41 | 73% | 18% | 1.9 / 13 | 12816.5 | 73.92 | other-pg 4% |
| 128 | 1147.15 | 88% / 93% | 1.61 | 75% | 18% | 0.7 / 2 | 13226.5 | 83.71 | other-pg 4% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 128 at 1147.15 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 114
- CPU cores: 16
- Max 1-minute load: 27.47
- Max CPU busy: 100%
- Max iowait: 0%
- Min available memory: 7818 MiB
- Max memory used: 75%
- Max DB backends: 45 (18% of the connection limit)
- Max waiting locks: 13
- Commits: 1440182
- Rollbacks: 0
- WAL bytes: 9395282676
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-e2e --closed-loop --stages ...
```

