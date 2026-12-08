# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `w1-v2r1-1796674589`
- **Started:** 2026-12-07T20:16:30.315981661+00:00
- **Finished:** 2026-12-07T20:18:35.781120689+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25226-9576-75e2-bb0b-68aa4dd1d053`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 859.50 | 17190 | 0 | 8 | 9.1 | 11.1 | 13.2 | 46.4 | 167.4 |
| 16 | 1178.05 | 23561 | 0 | 15 | 13.2 | 16.0 | 18.2 | 133.2 | 211.3 |
| 32 | 1247.85 | 24957 | 0 | 31 | 24.9 | 31.0 | 37.2 | 186.4 | 289.7 |
| 64 | 1215.25 | 24305 | 0 | 60 | 51.4 | 60.0 | 84.5 | 295.4 | 371.8 |
| 96 | 1169.70 | 23394 | 0 | 95 | 80.4 | 94.1 | 125.2 | 192.8 | 369.2 |
| 128 | 1144.45 | 22889 | 0 | 128 | 109.2 | 127.2 | 162.5 | 338.2 | 446.3 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1247.85 journeys/s at concurrency 32 (tested up to concurrency 128).
- **Resource saturation:** reached at concurrency 32 (1247.85/s achieved).
- **Limiting resource:** `CPU` — CPU busy 88% average, 90% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 4%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 25 ms → **~25 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 12% free, memory 53% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 2495.7/s | CPU is the limiting resource at 88% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 4991.4/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 859.50 | 44% / 53% | 0.19 | 38% | 17% | 0.0 / 0 | 9734.0 | 50.63 | other-pg 3% |
| 16 | 1178.05 | 69% / 70% | 0.33 | 42% | 17% | 0.0 / 0 | 13254.3 | 63.56 | other-pg 3% |
| 32 | 1247.85 | 88% / 90% | 0.67 | 47% | 17% | 1.2 / 8 | 14807.8 | 74.32 | other-pg 4% |
| 64 | 1215.25 | 89% / 90% | 1.05 | 51% | 17% | 1.1 / 6 | 13715.0 | 70.76 | other-pg 4% |
| 96 | 1169.70 | 88% / 89% | 1.21 | 55% | 17% | 0.9 / 2 | 13240.5 | 67.67 | other-pg 4% |
| 128 | 1144.45 | 87% / 89% | 1.49 | 58% | 17% | 1.4 / 19 | 13028.2 | 75.29 | other-pg 4% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 128 at 1144.45 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 115
- CPU cores: 16
- Max 1-minute load: 25.10
- Max CPU busy: 90%
- Max iowait: 0%
- Min available memory: 13366 MiB
- Max memory used: 58%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 19
- Commits: 1577116
- Rollbacks: 0
- WAL bytes: 8489247350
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

