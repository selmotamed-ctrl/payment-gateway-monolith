# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `w1-v2r1-1796682636`
- **Started:** 2026-12-07T22:30:37.279404538+00:00
- **Finished:** 2026-12-07T22:32:42.419828102+00:00
- **Env fingerprint:** `e918c98093a0671c9ec94ac1bccf05354c8dc5188fcc11c34cc88272e87d9e1d`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a252a1-5ef8-70c4-a79a-43e51e2d73f0`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 956.80 | 19136 | 0 | 7 | 8.2 | 9.5 | 10.6 | 46.1 | 159.6 |
| 16 | 1272.00 | 25440 | 0 | 16 | 12.2 | 14.6 | 16.3 | 136.9 | 202.4 |
| 32 | 1344.20 | 26884 | 0 | 31 | 23.3 | 31.5 | 37.3 | 153.4 | 288.6 |
| 64 | 1289.80 | 25796 | 0 | 64 | 48.8 | 56.5 | 66.9 | 197.7 | 331.1 |
| 96 | 1249.35 | 24987 | 0 | 96 | 75.0 | 88.4 | 113.4 | 267.6 | 388.7 |
| 128 | 1224.50 | 24490 | 0 | 128 | 101.8 | 116.8 | 164.4 | 305.3 | 528.7 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1344.20 journeys/s at concurrency 32 (tested up to concurrency 128).
- **Resource saturation:** reached at concurrency 64 (1289.80/s achieved).
- **Limiting resource:** `CPU` — CPU busy 89% average, 90% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 3%, `postgresql` 1%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 49 ms → **~49 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 11% free, memory 47% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 2579.6/s | CPU is the limiting resource at 89% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 5159.2/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 956.80 | 44% / 53% | 0.23 | 39% | 17% | 0.1 / 1 | 10829.8 | 46.23 | other-pg 2% |
| 16 | 1272.00 | 71% / 72% | 0.44 | 43% | 17% | 0.3 / 3 | 14314.4 | 67.32 | other-pg 2% |
| 32 | 1344.20 | 84% / 89% | 0.70 | 48% | 17% | 0.1 / 1 | 15831.6 | 82.47 | other-pg 3% |
| 64 | 1289.80 | 89% / 90% | 0.99 | 53% | 17% | 0.5 / 3 | 14508.4 | 73.14 | other-pg 3% |
| 96 | 1249.35 | 89% / 90% | 1.21 | 56% | 17% | 1.5 / 12 | 14161.0 | 75.54 | other-pg 3% |
| 128 | 1224.50 | 86% / 89% | 1.39 | 59% | 18% | 0.8 / 3 | 13404.9 | 79.53 | other-pg 3% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 128 at 1224.50 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 115
- CPU cores: 16
- Max 1-minute load: 22.53
- Max CPU busy: 90%
- Max iowait: 0%
- Min available memory: 13120 MiB
- Max memory used: 59%
- Max DB backends: 44 (18% of the connection limit)
- Max waiting locks: 12
- Commits: 1684213
- Rollbacks: 0
- WAL bytes: 8954216371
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

