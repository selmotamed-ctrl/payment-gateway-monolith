# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `w1-v2r1-1796689990`
- **Started:** 2026-12-08T00:33:11.265425245+00:00
- **Finished:** 2026-12-08T00:35:16.665470939+00:00
- **Env fingerprint:** `e918c98093a0671c9ec94ac1bccf05354c8dc5188fcc11c34cc88272e87d9e1d`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25311-957e-72ef-be91-31bf8f2c3a93`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 1002.30 | 20046 | 0 | 7 | 7.7 | 9.2 | 11.1 | 64.7 | 152.1 |
| 16 | 1283.50 | 25670 | 0 | 13 | 12.1 | 14.7 | 16.5 | 106.4 | 203.0 |
| 32 | 1352.70 | 27054 | 0 | 32 | 23.0 | 28.2 | 33.2 | 151.7 | 275.5 |
| 64 | 1303.35 | 26067 | 0 | 62 | 48.3 | 56.7 | 64.3 | 200.3 | 350.5 |
| 96 | 1261.70 | 25234 | 0 | 94 | 74.3 | 87.1 | 116.1 | 233.5 | 368.9 |
| 128 | 1236.95 | 24739 | 0 | 125 | 100.6 | 117.4 | 161.3 | 283.6 | 447.7 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1352.70 journeys/s at concurrency 32 (tested up to concurrency 128).
- **Resource saturation:** reached at concurrency 32 (1352.70/s achieved).
- **Limiting resource:** `CPU` — CPU busy 88% average, 89% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 3%, `postgresql` 1%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 23 ms → **~23 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 12% free, memory 49% free, PostgreSQL connections 82% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 2705.4/s | CPU is the limiting resource at 88% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 5410.8/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 1002.30 | 47% / 55% | 0.12 | 41% | 16% | 0.2 / 4 | 11312.0 | 48.75 | other-pg 2% |
| 16 | 1283.50 | 73% / 74% | 0.33 | 46% | 17% | 0.0 / 0 | 14406.8 | 67.88 | other-pg 2% |
| 32 | 1352.70 | 88% / 89% | 0.67 | 51% | 18% | 0.7 / 7 | 15920.1 | 83.09 | other-pg 3% |
| 64 | 1303.35 | 89% / 89% | 0.93 | 56% | 18% | 0.3 / 2 | 14705.1 | 75.37 | other-pg 2% |
| 96 | 1261.70 | 88% / 89% | 1.16 | 60% | 17% | 1.5 / 7 | 14265.6 | 72.79 | other-pg 2% |
| 128 | 1236.95 | 88% / 90% | 1.33 | 62% | 17% | 1.3 / 5 | 13999.2 | 80.59 | other-pg 3% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 128 at 1236.95 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 115
- CPU cores: 16
- Max 1-minute load: 22.96
- Max CPU busy: 90%
- Max iowait: 1%
- Min available memory: 12004 MiB
- Max memory used: 62%
- Max DB backends: 44 (18% of the connection limit)
- Max waiting locks: 7
- Commits: 1716975
- Rollbacks: 0
- WAL bytes: 9024065785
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

