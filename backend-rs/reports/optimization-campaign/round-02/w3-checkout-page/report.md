# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-page`
- **Run:** `pg-bench-20261207095924`
- **Started:** 2026-12-07T09:59:25.297989862+00:00
- **Finished:** 2026-12-07T09:59:57.339761472+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a24ff1-9f1e-76bb-8e3e-75d8d8196c04`
- Link pool: 40 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: false

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 | 150819.00 | 61345 | 1446845 | 0 | 0.1 | 0.2 | 1.0 | 1.5 | 28.3 |
| 32 | 222173.90 | 0 | 2221739 | 0 | 0.1 | 0.3 | 0.4 | 0.6 | 2.5 |
| 64 | 241258.50 | 0 | 2412585 | 0 | 0.2 | 0.5 | 0.6 | 0.9 | 8.0 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 241258.50 journeys/s at concurrency 64 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 16 (150819.00/s achieved).
- **Limiting resource:** `ERRORS` — 1446845 failed requests in this stage.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 91%, `other` 76%, `other-pg` 265%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 0 ms → **~0 ms server-side estimate** (network ≈ 63% of raw p50).
- **Headroom at the reference stage:** CPU 38% free, memory 29% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 1446845 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 16 | 150819.00 | 62% / 63% | 0.52 | 71% | 17% | 0.0 / 0 | 6163.2 | 0.10 | other-pg 265% |
| 32 | 222173.90 | 63% / 66% | 0.55 | 74% | 17% | 0.0 / 0 | 37.1 | 0.16 | other-pg 311% |
| 64 | 241258.50 | 71% / 71% | 0.56 | 76% | 17% | 0.0 / 0 | 30.4 | 2.55 | other-pg 296% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **First latency breach:** concurrency 16 at 150819.00 journeys/s (concurrency 16: 1446845 failures, first error Some("NO_VISIBLE_RAILS"))

## Server during the run

- Samples: 18
- CPU cores: 16
- Max 1-minute load: 9.09
- Max CPU busy: 71%
- Max iowait: 0%
- Min available memory: 7683 MiB
- Max memory used: 76%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 97761
- Rollbacks: 0
- WAL bytes: 24137148
- Deadlocks: 0

## Error codes

`NO_VISIBLE_RAILS` ×1446845, `NO_VISIBLE_RAILS` ×2221739, `NO_VISIBLE_RAILS` ×2412585

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-page --closed-loop --stages ...
```

