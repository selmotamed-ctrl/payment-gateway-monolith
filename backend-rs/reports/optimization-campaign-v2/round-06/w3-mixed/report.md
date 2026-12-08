# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `w3m-v2r1-1796684491`
- **Started:** 2026-12-07T23:03:38.268886654+00:00
- **Finished:** 2026-12-07T23:04:41.292498989+00:00
- **Env fingerprint:** `e918c98093a0671c9ec94ac1bccf05354c8dc5188fcc11c34cc88272e87d9e1d`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a252bf-987a-7631-b1b2-8bb988d855b4`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 1577.53 | 23663 | 0 | 4 | 3.4 | 9.4 | 10.4 | 86.0 | 207.7 |
| 16 | 1939.67 | 29095 | 0 | 15 | 5.6 | 15.4 | 17.2 | 129.5 | 215.2 |
| 32 | 2030.80 | 30462 | 0 | 32 | 9.5 | 30.6 | 35.4 | 109.0 | 323.0 |
| 64 | 2055.40 | 30831 | 0 | 63 | 36.5 | 55.5 | 64.2 | 229.6 | 385.1 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 2055.40 journeys/s at concurrency 64 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 32 (2030.80/s achieved).
- **Limiting resource:** `CPU` — CPU busy 89% average, 90% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 3%, `postgresql` 1%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 10 ms → **~9 ms server-side estimate** (network ≈ 1% of raw p50).
- **Headroom at the reference stage:** CPU 11% free, memory 35% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 4061.6/s | CPU is the limiting resource at 89% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 8123.2/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 1577.53 | 49% / 51% | 1.35 | 61% | 18% | 0.0 / 0 | 11295.7 | 149.20 | other-pg 2% |
| 16 | 1939.67 | 72% / 74% | 1.20 | 63% | 17% | 0.9 / 5 | 13831.0 | 61.37 | other-pg 3% |
| 32 | 2030.80 | 89% / 90% | 1.21 | 65% | 17% | 1.0 / 10 | 14749.2 | 76.33 | other-pg 3% |
| 64 | 2055.40 | 89% / 90% | 1.29 | 66% | 18% | 0.3 / 1 | 14482.6 | 75.84 | other-pg 3% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 64 at 2055.40 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 58
- CPU cores: 16
- Max 1-minute load: 23.59
- Max CPU busy: 90%
- Max iowait: 0%
- Min available memory: 10735 MiB
- Max memory used: 66%
- Max DB backends: 45 (18% of the connection limit)
- Max waiting locks: 10
- Commits: 829795
- Rollbacks: 0
- WAL bytes: 5743598687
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

