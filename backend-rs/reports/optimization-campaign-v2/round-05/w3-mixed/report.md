# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `w3m-v2r1-1796682636`
- **Started:** 2026-12-07T22:32:43.449484265+00:00
- **Finished:** 2026-12-07T22:33:47.416177718+00:00
- **Env fingerprint:** `e918c98093a0671c9ec94ac1bccf05354c8dc5188fcc11c34cc88272e87d9e1d`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a252a3-4b1d-7523-9bd3-10bb7a27de7a`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 1578.80 | 23682 | 0 | 8 | 4.0 | 9.6 | 10.7 | 87.0 | 199.3 |
| 16 | 1979.87 | 29698 | 0 | 14 | 4.6 | 15.2 | 16.7 | 104.0 | 216.9 |
| 32 | 2095.93 | 31439 | 0 | 32 | 9.6 | 29.4 | 33.6 | 100.7 | 305.1 |
| 64 | 2080.80 | 31212 | 0 | 59 | 37.3 | 55.0 | 67.1 | 186.5 | 399.5 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 2095.93 journeys/s at concurrency 32 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 32 (2095.93/s achieved).
- **Limiting resource:** `CPU` — CPU busy 89% average, 91% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 3%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 10 ms → **~9 ms server-side estimate** (network ≈ 1% of raw p50).
- **Headroom at the reference stage:** CPU 11% free, memory 35% free, PostgreSQL connections 82% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 4191.9/s | CPU is the limiting resource at 89% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 8383.7/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 1578.80 | 48% / 50% | 1.22 | 61% | 18% | 0.0 / 0 | 11318.7 | 45.98 | other-pg 2% |
| 16 | 1979.87 | 71% / 73% | 1.12 | 63% | 18% | 0.0 / 0 | 14087.6 | 167.88 | other-pg 2% |
| 32 | 2095.93 | 89% / 91% | 1.15 | 65% | 18% | 0.3 / 2 | 15069.7 | 74.43 | other-pg 3% |
| 64 | 2080.80 | 89% / 91% | 1.27 | 66% | 18% | 1.1 / 13 | 14594.8 | 78.04 | other-pg 3% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 64 at 2080.80 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 59
- CPU cores: 16
- Max 1-minute load: 20.92
- Max CPU busy: 91%
- Max iowait: 0%
- Min available memory: 10712 MiB
- Max memory used: 66%
- Max DB backends: 45 (18% of the connection limit)
- Max waiting locks: 13
- Commits: 855380
- Rollbacks: 0
- WAL bytes: 5933264739
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario mixed --closed-loop --stages ...
```

