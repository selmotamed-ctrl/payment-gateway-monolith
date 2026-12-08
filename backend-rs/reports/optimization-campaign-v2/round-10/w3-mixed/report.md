# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `w3m-v2r1-1796689990`
- **Started:** 2026-12-08T00:35:17.665320983+00:00
- **Finished:** 2026-12-08T00:36:20.675221589+00:00
- **Env fingerprint:** `e918c98093a0671c9ec94ac1bccf05354c8dc5188fcc11c34cc88272e87d9e1d`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25313-828f-75e3-a092-59038b147e42`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 1588.13 | 23822 | 0 | 5 | 3.3 | 9.3 | 10.2 | 88.5 | 276.1 |
| 16 | 1970.40 | 29556 | 0 | 16 | 4.9 | 15.0 | 16.6 | 120.9 | 329.5 |
| 32 | 2136.93 | 32054 | 0 | 32 | 10.8 | 28.7 | 33.5 | 112.9 | 318.1 |
| 64 | 2072.20 | 31083 | 0 | 60 | 38.1 | 56.0 | 68.4 | 159.4 | 432.5 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 2136.93 journeys/s at concurrency 32 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 32 (2136.93/s achieved).
- **Limiting resource:** `CPU` — CPU busy 89% average, 91% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 3%, `postgresql` 1%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 11 ms → **~11 ms server-side estimate** (network ≈ 1% of raw p50).
- **Headroom at the reference stage:** CPU 11% free, memory 31% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 4273.9/s | CPU is the limiting resource at 89% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 8547.7/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 1588.13 | 48% / 50% | 1.28 | 64% | 18% | 0.1 / 1 | 11363.6 | 55.48 | other-pg 2% |
| 16 | 1970.40 | 71% / 74% | 1.19 | 67% | 18% | 0.1 / 1 | 14065.9 | 169.44 | other-pg 2% |
| 32 | 2136.93 | 89% / 91% | 1.24 | 69% | 17% | 0.9 / 11 | 14422.5 | 68.11 | other-pg 3% |
| 64 | 2072.20 | 89% / 91% | 1.34 | 69% | 18% | 0.4 / 2 | 15465.5 | 82.29 | other-pg 3% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 64 at 2072.20 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 58
- CPU cores: 16
- Max 1-minute load: 23.49
- Max CPU busy: 91%
- Max iowait: 0%
- Min available memory: 9742 MiB
- Max memory used: 69%
- Max DB backends: 44 (18% of the connection limit)
- Max waiting locks: 11
- Commits: 844491
- Rollbacks: 0
- WAL bytes: 5946413791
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

