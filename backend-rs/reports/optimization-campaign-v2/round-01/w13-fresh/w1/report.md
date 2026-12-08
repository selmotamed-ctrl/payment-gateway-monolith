# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `w1-v2r1-1796674352`
- **Started:** 2026-12-07T20:12:32.963099873+00:00
- **Finished:** 2026-12-07T20:14:38.362119029+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25222-f68e-7179-bbad-88e12137f4a9`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 17.20 | 0 | 344 | 8 | 460.5 | 464.2 | 466.3 | 466.5 | 466.5 |
| 16 | 34.40 | 0 | 688 | 16 | 460.5 | 463.0 | 466.0 | 467.0 | 467.0 |
| 32 | 68.80 | 0 | 1376 | 32 | 459.0 | 467.1 | 482.5 | 487.2 | 563.9 |
| 64 | 137.60 | 0 | 2752 | 64 | 458.8 | 472.0 | 481.8 | 485.4 | 485.8 |
| 96 | 206.35 | 0 | 4127 | 96 | 458.0 | 479.3 | 508.4 | 512.7 | 581.5 |
| 128 | 274.75 | 0 | 5495 | 128 | 458.0 | 485.0 | 509.9 | 515.8 | 575.5 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 274.75 journeys/s at concurrency 128 (tested up to concurrency 128).
- **Resource saturation:** reached at concurrency 8 (17.20/s achieved).
- **Limiting resource:** `ERRORS` — 344 failed requests in this stage.
- **Throughput plateau:** not detected in the tested stages.
- **Per-tier CPU at the reference stage:** `other-pg` 2%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 460 ms → **~460 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 98% free, memory 67% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 344 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 17.20 | 2% / 4% | 0.09 | 33% | 17% | 0.0 / 0 | 218.1 | 0.75 | other-pg 2% |
| 16 | 34.40 | 3% / 4% | 0.07 | 33% | 17% | 0.0 / 0 | 396.4 | 0.80 | other-pg 2% |
| 32 | 68.80 | 6% / 10% | 0.06 | 38% | 17% | 0.0 / 0 | 710.8 | 1.57 | other-pg 2% |
| 64 | 137.60 | 6% / 8% | 0.05 | 33% | 17% | 0.0 / 0 | 1345.9 | 3.45 | other-pg 2% |
| 96 | 206.35 | 7% / 10% | 0.04 | 34% | 17% | 0.0 / 0 | 2000.5 | 5.02 | other-pg 2% |
| 128 | 274.75 | 9% / 11% | 0.07 | 34% | 17% | 0.0 / 0 | 2628.6 | 6.67 | other-pg 2% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **First latency breach:** concurrency 8 at 17.20 journeys/s (concurrency 8: 344 failures, first error Some("ATTEMPT_NOT_CONFIRMABLE"))

## Server during the run

- Samples: 120
- CPU cores: 16
- Max 1-minute load: 1.73
- Max CPU busy: 11%
- Max iowait: 5%
- Min available memory: 19815 MiB
- Max memory used: 38%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 147938
- Rollbacks: 0
- WAL bytes: 385221100
- Deadlocks: 0

## Error codes

`ATTEMPT_NOT_CONFIRMABLE` ×344, `ATTEMPT_NOT_CONFIRMABLE` ×688, `ATTEMPT_NOT_CONFIRMABLE` ×1376, `ATTEMPT_NOT_CONFIRMABLE` ×2752, `ATTEMPT_NOT_CONFIRMABLE` ×4127, `ATTEMPT_NOT_CONFIRMABLE` ×5495

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-e2e --closed-loop --stages ...
```

