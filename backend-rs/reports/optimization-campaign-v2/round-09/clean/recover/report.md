# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261208001512`
- **Started:** 2026-12-08T00:15:23.931635298+00:00
- **Finished:** 2026-12-08T00:15:36.492874393+00:00
- **Env fingerprint:** `e918c98093a0671c9ec94ac1bccf05354c8dc5188fcc11c34cc88272e87d9e1d`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25301-2165-7074-9e17-982a79f8b607`
- Link pool: 20 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: false

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2 | 1.40 | 6 | 8 | 2 | 5.4 | 7.3 | 7.3 | 7.3 | 7.3 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1.40 journeys/s at concurrency 2 (tested up to concurrency 2).
- **Resource saturation:** reached at concurrency 2 (1.40/s achieved).
- **Limiting resource:** `ERRORS` — 8 failed requests in this stage.
- **Throughput plateau:** not detected in the tested stages.
- **Per-tier CPU at the reference stage:** `other-pg` 2%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 5 ms → **~5 ms server-side estimate** (network ≈ 2% of raw p50).
- **Headroom at the reference stage:** CPU 99% free, memory 30% free, PostgreSQL connections 90% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 8 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 2 | 1.40 | 1% / 2% | 0.08 | 70% | 10% | 0.0 / 0 | 97.8 | 0.26 | other-pg 2% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **First latency breach:** concurrency 2 at 1.40 journeys/s (concurrency 2: 8 failures, first error Some("PAYMENT_UNKNOWN"))

## Server during the run

- Samples: 12
- CPU cores: 16
- Max 1-minute load: 1.24
- Max CPU busy: 3%
- Max iowait: 0%
- Min available memory: 9527 MiB
- Max memory used: 70%
- Max DB backends: 25 (10% of the connection limit)
- Max waiting locks: 0
- Commits: 1146
- Rollbacks: 0
- WAL bytes: 3285471
- Deadlocks: 0

## Error codes

`PAYMENT_UNKNOWN` ×8

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-e2e --closed-loop --stages ...
```

