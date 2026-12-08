# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `link-create`
- **Run:** `pg-bench-20261208005129`
- **Started:** 2026-12-08T00:51:30.142395031+00:00
- **Finished:** 2026-12-08T00:52:02.797980695+00:00
- **Env fingerprint:** `e918c98093a0671c9ec94ac1bccf05354c8dc5188fcc11c34cc88272e87d9e1d`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25322-59c3-7096-9902-1f953bf36c9b`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 11902.90 | 82869 | 36160 | 0 | 0.9 | 1.1 | 1.3 | 1.9 | 5.7 |
| 16 | 182212.30 | 0 | 1822123 | 0 | 0.1 | 0.1 | 0.2 | 0.3 | 2.5 |
| 32 | 203121.40 | 0 | 2031214 | 0 | 0.1 | 0.3 | 0.4 | 0.6 | 11.9 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 203121.40 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** reached at concurrency 8 (11902.90/s achieved).
- **Limiting resource:** `ERRORS` — 36160 failed requests in this stage.
- **Throughput plateau:** not detected in the tested stages.
- **Per-tier CPU at the reference stage:** `other-pg` 2%, `postgresql` 1%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 1 ms → **~1 ms server-side estimate** (network ≈ 4% of raw p50).
- **Headroom at the reference stage:** CPU 53% free, memory 57% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 36160 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 11902.90 | 47% / 48% | 0.05 | 43% | 17% | 0.0 / 0 | 24360.8 | 21.33 | other-pg 2% |
| 16 | 182212.30 | 59% / 62% | 0.11 | 46% | 17% | 0.0 / 0 | 1300.1 | 1.40 | other-pg 1% |
| 32 | 203121.40 | 63% / 65% | 0.17 | 49% | 17% | 0.0 / 0 | 20.1 | 0.03 | other-pg 2% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **First latency breach:** concurrency 8 at 11902.90 journeys/s (concurrency 8: 36160 failures, first error Some("RATE_LIMITED"))

## Server during the run

- Samples: 31
- CPU cores: 16
- Max 1-minute load: 3.01
- Max CPU busy: 65%
- Max iowait: 1%
- Min available memory: 16324 MiB
- Max memory used: 49%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 301972
- Rollbacks: 0
- WAL bytes: 291796278
- Deadlocks: 0

## Error codes

`RATE_LIMITED` ×36160, `RATE_LIMITED` ×1822123, `RATE_LIMITED` ×2031214

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario link-create --closed-loop --stages ...
```

