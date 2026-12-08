# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-page`
- **Run:** `w3p-v2r1w3-1796674116`
- **Started:** 2026-12-07T20:09:46.391636135+00:00
- **Finished:** 2026-12-07T20:10:19.248561400+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25220-61c3-7611-8e77-68a5a0020e9e`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 25135.80 | 251358 | 0 | 0 | 0.3 | 0.5 | 0.6 | 1.0 | 3.6 |
| 16 | 33295.10 | 332951 | 0 | 0 | 0.4 | 0.8 | 1.0 | 2.0 | 6.4 |
| 32 | 48032.10 | 362001 | 118320 | 0 | 0.5 | 1.8 | 2.2 | 3.0 | 19.1 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 48032.10 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** reached at concurrency 32 (48032.10/s achieved).
- **Limiting resource:** `ERRORS` — 118320 failed requests in this stage.
- **Throughput plateau:** not detected in the tested stages.
- **Per-tier CPU at the reference stage:** `other-pg` 2%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 1 ms → **~0 ms server-side estimate** (network ≈ 6% of raw p50).
- **Headroom at the reference stage:** CPU 32% free, memory 69% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 118320 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 25135.80 | 42% / 50% | 0.37 | 31% | 17% | 0.0 / 0 | 260.8 | 0.18 | other-pg 2% |
| 16 | 33295.10 | 62% / 68% | 0.43 | 31% | 17% | 0.0 / 0 | 323.8 | 0.01 | other-pg 3% |
| 32 | 48032.10 | 68% / 69% | 0.48 | 31% | 17% | 0.0 / 0 | 324.8 | 0.10 | other-pg 2% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 16 at 33295.10 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** concurrency 32 at 48032.10 journeys/s (concurrency 32: 118320 failures, first error Some("RATE_LIMITED"))

## Server during the run

- Samples: 31
- CPU cores: 16
- Max 1-minute load: 7.86
- Max CPU busy: 69%
- Max iowait: 35%
- Min available memory: 21999 MiB
- Max memory used: 31%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 9557
- Rollbacks: 0
- WAL bytes: 3899536
- Deadlocks: 0

## Error codes

`RATE_LIMITED` ×118320

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-page --closed-loop --stages ...
```

