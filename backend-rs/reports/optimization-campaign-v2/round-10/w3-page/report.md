# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-page`
- **Run:** `w3p-v2r1-1796689990`
- **Started:** 2026-12-08T00:36:22.369786769+00:00
- **Finished:** 2026-12-08T00:36:55.318978916+00:00
- **Env fingerprint:** `e918c98093a0671c9ec94ac1bccf05354c8dc5188fcc11c34cc88272e87d9e1d`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25314-7fb8-77ba-9c29-f5f5851b23ca`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 29833.20 | 298332 | 0 | 0 | 0.3 | 0.4 | 0.5 | 0.7 | 2.9 |
| 16 | 33767.10 | 337671 | 0 | 0 | 0.4 | 0.8 | 0.9 | 1.4 | 5.2 |
| 32 | 98112.50 | 276419 | 704706 | 3 | 0.1 | 1.1 | 1.4 | 1.9 | 13.0 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 98112.50 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** reached at concurrency 32 (98112.50/s achieved).
- **Limiting resource:** `ERRORS` — 704706 failed requests in this stage.
- **Throughput plateau:** not detected in the tested stages.
- **Per-tier CPU at the reference stage:** `other-pg` 2%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 0 ms → **~0 ms server-side estimate** (network ≈ 20% of raw p50).
- **Headroom at the reference stage:** CPU 31% free, memory 29% free, PostgreSQL connections 82% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 704706 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 29833.20 | 40% / 43% | 1.34 | 70% | 18% | 0.0 / 0 | 277.6 | 0.18 | other-pg 2% |
| 16 | 33767.10 | 59% / 63% | 1.19 | 70% | 18% | 0.0 / 0 | 349.3 | 0.18 | other-pg 2% |
| 32 | 98112.50 | 69% / 74% | 1.11 | 71% | 18% | 0.0 / 0 | 232.3 | 136.57 | other-pg 2% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 16 at 33767.10 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** concurrency 32 at 98112.50 journeys/s (concurrency 32: 704706 failures, first error Some("RATE_LIMITED"))

## Server during the run

- Samples: 31
- CPU cores: 16
- Max 1-minute load: 23.49
- Max CPU busy: 74%
- Max iowait: 0%
- Min available memory: 9088 MiB
- Max memory used: 71%
- Max DB backends: 44 (18% of the connection limit)
- Max waiting locks: 0
- Commits: 9363
- Rollbacks: 0
- WAL bytes: 1435998047
- Deadlocks: 0

## Error codes

`RATE_LIMITED` ×704706

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-page --closed-loop --stages ...
```

