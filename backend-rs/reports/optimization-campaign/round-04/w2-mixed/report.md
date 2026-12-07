# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `pg-bench-20261207110650`
- **Started:** 2026-12-07T11:06:51.245554757+00:00
- **Finished:** 2026-12-07T11:07:23.700548249+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2502f-5d1f-762b-b080-26ffb2d65c0a`
- Link pool: 40 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 5351.80 | 53518 | 0 | 7 | 1.1 | 1.4 | 2.0 | 56.6 | 110.0 |
| 16 | 861.20 | 8612 | 0 | 15 | 1.2 | 104.1 | 110.3 | 142.7 | 164.3 |
| 32 | 760.10 | 7601 | 0 | 32 | 1.5 | 213.0 | 224.9 | 250.9 | 261.4 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 5351.80 journeys/s at concurrency 8 (tested up to concurrency 32).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 66%, `other` 274%, `other-pg` 21%, `redis` 3% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 2 ms → **~1 ms server-side estimate** (network ≈ 5% of raw p50).
- **Headroom at the reference stage:** CPU 72% free, memory 54% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 28% CPU at 760.10/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 5351.80 | 45% / 50% | 0.32 | 46% | 17% | 0.0 / 0 | 18063.6 | 17.54 | other 348% |
| 16 | 861.20 | 27% / 29% | 0.32 | 46% | 17% | 0.0 / 0 | 5691.6 | 13.47 | other 285% |
| 32 | 760.10 | 28% / 28% | 0.33 | 46% | 17% | 0.0 / 0 | 5224.7 | 12.04 | other 274% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 32 at 760.10 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 18
- CPU cores: 16
- Max 1-minute load: 5.47
- Max CPU busy: 50%
- Max iowait: 0%
- Min available memory: 17093 MiB
- Max memory used: 46%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 298106
- Rollbacks: 0
- WAL bytes: 533084060
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario mixed --closed-loop --stages ...
```

