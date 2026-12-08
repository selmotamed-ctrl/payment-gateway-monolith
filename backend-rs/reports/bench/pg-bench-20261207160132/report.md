# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `link-create`
- **Run:** `pg-bench-20261207160132`
- **Started:** 2026-12-07T16:01:33.295260967+00:00
- **Finished:** 2026-12-07T16:02:06.057396441+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2513d-2b71-70d4-b1e5-736ce1a5827b`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 7445.60 | 74456 | 0 | 0 | 1.0 | 1.4 | 1.6 | 2.2 | 115.2 |
| 16 | 142909.80 | 10982 | 1418116 | 0 | 0.1 | 0.2 | 0.3 | 2.0 | 3.9 |
| 32 | 162929.70 | 0 | 1629297 | 0 | 0.2 | 0.3 | 0.5 | 0.8 | 2.4 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 162929.70 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** reached at concurrency 16 (142909.80/s achieved).
- **Limiting resource:** `ERRORS` — 1418116 failed requests in this stage.
- **Throughput plateau:** not detected in the tested stages.
- **Per-tier CPU at the reference stage:** `core` 1%, `edges` 341%, `fake-rails` 0%, `postgresql` 4%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `edges`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 0 ms → **~0 ms server-side estimate** (network ≈ 38% of raw p50).
- **Headroom at the reference stage:** CPU 39% free, memory 27% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 1418116 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 7445.60 | 48% / 48% | 0.97 | 71% | 17% | 0.0 / 0 | 22445.6 | 18.58 | postgresql 373% |
| 16 | 142909.80 | 61% / 63% | 0.92 | 73% | 17% | 0.0 / 0 | 1141.6 | 1.30 | edges 341% |
| 32 | 162929.70 | 63% / 65% | 0.88 | 75% | 17% | 0.0 / 0 | 30.2 | 6.90 | edges 355% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 8 at 7445.60 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** concurrency 16 at 142909.80 journeys/s (concurrency 16: 1418116 failures, first error Some("RATE_LIMITED"))

## Server during the run

- Samples: 12
- CPU cores: 16
- Max 1-minute load: 16.26
- Max CPU busy: 65%
- Max iowait: 0%
- Min available memory: 7867 MiB
- Max memory used: 75%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 285093
- Rollbacks: 0
- WAL bytes: 327504612
- Deadlocks: 0

## Error codes

`RATE_LIMITED` ×1418116, `RATE_LIMITED` ×1629297

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario link-create --closed-loop --stages ...
```

