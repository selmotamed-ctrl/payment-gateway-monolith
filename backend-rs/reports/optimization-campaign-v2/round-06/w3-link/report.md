# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `link-create`
- **Run:** `w3l-v2r1-1796684491`
- **Started:** 2026-12-07T23:05:16.379348444+00:00
- **Finished:** 2026-12-07T23:05:49.108760491+00:00
- **Env fingerprint:** `e918c98093a0671c9ec94ac1bccf05354c8dc5188fcc11c34cc88272e87d9e1d`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a252c1-1866-7526-8695-13623342d159`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 7798.50 | 77985 | 0 | 0 | 1.0 | 1.3 | 1.5 | 2.0 | 3.2 |
| 16 | 164565.60 | 6228 | 1639428 | 0 | 0.1 | 0.1 | 0.2 | 1.7 | 3.1 |
| 32 | 175154.10 | 0 | 1751541 | 0 | 0.2 | 0.3 | 0.4 | 0.7 | 2.5 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 175154.10 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** reached at concurrency 16 (164565.60/s achieved).
- **Limiting resource:** `ERRORS` — 1639428 failed requests in this stage.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 2%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 0 ms → **~0 ms server-side estimate** (network ≈ 40% of raw p50).
- **Headroom at the reference stage:** CPU 40% free, memory 30% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Fix the failure before scaling | not a hardware change | The run failed before the hardware maxed out: 1639428 failed requests in this stage. More capacity would only produce more failures. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 7798.50 | 44% / 45% | 0.99 | 68% | 17% | 0.0 / 0 | 21320.2 | 17.61 | other-pg 2% |
| 16 | 164565.60 | 60% / 62% | 0.94 | 70% | 17% | 0.0 / 0 | 4628.8 | 4.19 | other-pg 2% |
| 32 | 175154.10 | 62% / 66% | 0.88 | 72% | 17% | 0.0 / 0 | 46.9 | 9.94 | other-pg 1% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 8 at 7798.50 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** concurrency 16 at 164565.60 journeys/s (concurrency 16: 1639428 failures, first error Some("RATE_LIMITED"))

## Server during the run

- Samples: 31
- CPU cores: 16
- Max 1-minute load: 16.98
- Max CPU busy: 66%
- Max iowait: 0%
- Min available memory: 8933 MiB
- Max memory used: 72%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 302327
- Rollbacks: 0
- WAL bytes: 373177469
- Deadlocks: 0

## Error codes

`RATE_LIMITED` ×1639428, `RATE_LIMITED` ×1751541

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario link-create --closed-loop --stages ...
```

