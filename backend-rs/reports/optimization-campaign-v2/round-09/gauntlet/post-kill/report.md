# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261208013916`
- **Started:** 2026-12-08T01:39:28.156809864+00:00
- **Finished:** 2026-12-08T01:39:47.032725281+00:00
- **Env fingerprint:** `e918c98093a0671c9ec94ac1bccf05354c8dc5188fcc11c34cc88272e87d9e1d`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2534e-191e-753e-91c3-ddec65cb0342`
- Link pool: 20 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: false

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2 | 373.67 | 5605 | 0 | 2 | 5.0 | 6.1 | 8.3 | 48.4 | 209.9 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 373.67 journeys/s at concurrency 2 (tested up to concurrency 2).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** not detected in the tested stages.
- **Per-tier CPU at the reference stage:** `other-pg` 2%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 5 ms → **~5 ms server-side estimate** (network ≈ 2% of raw p50).
- **Headroom at the reference stage:** CPU 84% free, memory 21% free, PostgreSQL connections 90% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 16% CPU at 373.67/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 2 | 373.67 | 16% / 18% | 0.16 | 79% | 10% | 0.1 / 1 | 4224.5 | 58.81 | other-pg 2% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 2 at 373.67 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 18
- CPU cores: 16
- Max 1-minute load: 2.65
- Max CPU busy: 18%
- Max iowait: 0%
- Min available memory: 6679 MiB
- Max memory used: 79%
- Max DB backends: 25 (10% of the connection limit)
- Max waiting locks: 1
- Commits: 71975
- Rollbacks: 0
- WAL bytes: 913156477
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-e2e --closed-loop --stages ...
```

