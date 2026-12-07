# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-page`
- **Run:** `r1-checkout-page`
- **Started:** 2026-12-07T09:21:02.750706277+00:00
- **Finished:** 2026-12-07T09:21:29.743955499+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a24fce-7b87-71c5-8981-9d33cc5485a9`
- Link pool: 64 links
- Route-health override: false
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: false

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 | 118822.12 | 56237 | 894340 | 0 | 0.1 | 0.6 | 1.1 | 1.5 | 20.8 |
| 32 | 221498.00 | 0 | 1771984 | 0 | 0.1 | 0.3 | 0.4 | 0.8 | 4.5 |
| 64 | 261878.25 | 0 | 2095026 | 0 | 0.2 | 0.5 | 0.8 | 1.2 | 8.8 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 261878.25 journeys/s at concurrency 64 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 16 (118822.12/s achieved).
- **Limiting resource:** `ERRORS` — 894340 failed requests in this stage.
- **Throughput plateau:** not detected in the tested stages.
- **Per-tier CPU at the reference stage:** `core` 194%, `other` 94%, `other-pg` 314%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 0 ms → **~0 ms server-side estimate** (network ≈ 40% of raw p50).
- **Headroom at the reference stage:** CPU 35% free, memory 42% free, PostgreSQL connections 91% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 894340 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 16 | 118822.12 | 65% / 69% | 0.20 | 58% | 9% | 0.0 / 0 | 7964.4 | 0.07 | other-pg 314% |
| 32 | 221498.00 | 75% / 75% | 0.33 | 61% | 9% | 0.0 / 0 | 26.6 | 0.11 | other-pg 477% |
| 64 | 261878.25 | 85% / 86% | 0.47 | 64% | 9% | 0.0 / 0 | 28.8 | 0.14 | other-pg 511% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **First latency breach:** concurrency 16 at 118822.12 journeys/s (concurrency 16: 894340 failures, first error Some("NO_VISIBLE_RAILS"))

## Server during the run

- Samples: 18
- CPU cores: 16
- Max 1-minute load: 8.86
- Max CPU busy: 86%
- Max iowait: 0%
- Min available memory: 11392 MiB
- Max memory used: 64%
- Max DB backends: 23 (9% of the connection limit)
- Max waiting locks: 0
- Commits: 92674
- Rollbacks: 0
- WAL bytes: 2945611
- Deadlocks: 0

## Error codes

`NO_VISIBLE_RAILS` ×894340, `NO_VISIBLE_RAILS` ×1771984, `NO_VISIBLE_RAILS` ×2095026

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-page --closed-loop --stages ...
```

