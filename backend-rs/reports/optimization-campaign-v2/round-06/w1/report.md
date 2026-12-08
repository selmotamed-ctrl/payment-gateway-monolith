# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `w1-v2r1-1796684491`
- **Started:** 2026-12-07T23:01:31.656378472+00:00
- **Finished:** 2026-12-07T23:03:37.238069375+00:00
- **Env fingerprint:** `e918c98093a0671c9ec94ac1bccf05354c8dc5188fcc11c34cc88272e87d9e1d`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a252bd-aaa1-7766-a1c1-baa4117aae3a`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 922.60 | 18452 | 0 | 8 | 8.5 | 9.9 | 10.8 | 41.3 | 151.2 |
| 16 | 1241.50 | 24830 | 0 | 16 | 12.6 | 15.0 | 16.7 | 80.0 | 201.8 |
| 32 | 1303.25 | 26065 | 0 | 32 | 23.9 | 30.0 | 36.5 | 174.9 | 272.7 |
| 64 | 1252.20 | 25044 | 0 | 64 | 50.2 | 58.8 | 67.5 | 178.9 | 337.0 |
| 96 | 1197.15 | 23943 | 0 | 94 | 78.4 | 92.8 | 115.7 | 169.5 | 425.9 |
| 128 | 1194.85 | 23897 | 0 | 128 | 104.3 | 121.8 | 165.4 | 300.0 | 524.0 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1303.25 journeys/s at concurrency 32 (tested up to concurrency 128).
- **Resource saturation:** reached at concurrency 32 (1303.25/s achieved).
- **Limiting resource:** `CPU` — CPU busy 88% average, 89% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 3%, `postgresql` 1%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 24 ms → **~24 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 12% free, memory 51% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 2606.5/s | CPU is the limiting resource at 88% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 5213.0/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 922.60 | 42% / 44% | 0.23 | 39% | 17% | 0.0 / 0 | 10426.7 | 44.49 | other-pg 2% |
| 16 | 1241.50 | 69% / 71% | 0.37 | 43% | 17% | 0.1 / 1 | 13763.0 | 63.15 | other-pg 3% |
| 32 | 1303.25 | 88% / 89% | 0.66 | 49% | 17% | 0.2 / 1 | 14637.8 | 75.74 | other-pg 3% |
| 64 | 1252.20 | 89% / 90% | 1.07 | 53% | 17% | 0.6 / 4 | 14135.1 | 71.62 | other-pg 3% |
| 96 | 1197.15 | 88% / 90% | 1.34 | 56% | 17% | 0.7 / 2 | 13599.1 | 74.54 | other-pg 3% |
| 128 | 1194.85 | 87% / 89% | 1.52 | 59% | 18% | 1.4 / 4 | 13631.1 | 80.28 | other-pg 3% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 128 at 1194.85 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 115
- CPU cores: 16
- Max 1-minute load: 25.47
- Max CPU busy: 90%
- Max iowait: 1%
- Min available memory: 13079 MiB
- Max memory used: 59%
- Max DB backends: 44 (18% of the connection limit)
- Max waiting locks: 4
- Commits: 1643328
- Rollbacks: 0
- WAL bytes: 8752002083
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

