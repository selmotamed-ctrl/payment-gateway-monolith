# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `link-create`
- **Run:** `w3l-v2r1-1796674589`
- **Started:** 2026-12-07T20:20:14.911030335+00:00
- **Finished:** 2026-12-07T20:20:47.632143549+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2522a-02d9-7251-873c-12dc263d2a86`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 7762.40 | 77624 | 0 | 0 | 1.0 | 1.3 | 1.5 | 2.2 | 6.6 |
| 16 | 161371.30 | 6706 | 1607007 | 0 | 0.1 | 0.1 | 0.2 | 1.9 | 4.2 |
| 32 | 174968.50 | 0 | 1749685 | 0 | 0.2 | 0.3 | 0.4 | 0.7 | 2.1 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 174968.50 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** reached at concurrency 16 (161371.30/s achieved).
- **Limiting resource:** `ERRORS` — 1607007 failed requests in this stage.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 2%, `postgresql` 1%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 0 ms → **~0 ms server-side estimate** (network ≈ 35% of raw p50).
- **Headroom at the reference stage:** CPU 40% free, memory 31% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 1607007 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 7762.40 | 46% / 47% | 0.99 | 67% | 17% | 0.0 / 0 | 23681.9 | 21.58 | other-pg 3% |
| 16 | 161371.30 | 60% / 64% | 0.92 | 69% | 17% | 0.0 / 0 | 4683.3 | 4.11 | other-pg 2% |
| 32 | 174968.50 | 62% / 66% | 0.87 | 72% | 17% | 0.0 / 0 | 32.7 | 0.14 | other-pg 2% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 8 at 7762.40 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** concurrency 16 at 161371.30 journeys/s (concurrency 16: 1607007 failures, first error Some("RATE_LIMITED"))

## Server during the run

- Samples: 31
- CPU cores: 16
- Max 1-minute load: 17.06
- Max CPU busy: 66%
- Max iowait: 0%
- Min available memory: 9032 MiB
- Max memory used: 72%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 302280
- Rollbacks: 0
- WAL bytes: 297652067
- Deadlocks: 0

## Error codes

`RATE_LIMITED` ×1607007, `RATE_LIMITED` ×1749685

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario link-create --closed-loop --stages ...
```

