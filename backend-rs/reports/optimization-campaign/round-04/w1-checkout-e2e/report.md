# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261207110557`
- **Started:** 2026-12-07T11:05:58.478892916+00:00
- **Finished:** 2026-12-07T11:06:50.486588129+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2502e-8eca-7733-858c-b6050acb3089`
- Link pool: 40 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 369.10 | 3691 | 0 | 8 | 20.6 | 31.9 | 46.6 | 79.4 | 128.1 |
| 16 | 324.50 | 3245 | 0 | 16 | 48.5 | 75.5 | 87.9 | 103.7 | 131.7 |
| 32 | 223.90 | 2239 | 0 | 32 | 148.8 | 171.6 | 189.7 | 229.1 | 324.2 |
| 64 | 193.60 | 1936 | 0 | 64 | 321.8 | 366.2 | 383.7 | 398.7 | 406.8 |
| 96 | 163.60 | 1636 | 0 | 96 | 564.1 | 636.6 | 682.4 | 694.4 | 784.1 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 369.10 journeys/s at concurrency 8 (tested up to concurrency 96).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 59%, `other` 298%, `other-pg` 11%, `redis` 3% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 564 ms → **~564 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 71% free, memory 55% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 29% CPU at 163.60/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 369.10 | 40% / 44% | 0.35 | 43% | 17% | 0.3 / 2 | 8375.4 | 31.42 | other 404% |
| 16 | 324.50 | 39% / 46% | 0.35 | 44% | 17% | 0.0 / 0 | 6852.8 | 22.42 | other 387% |
| 32 | 223.90 | 29% / 35% | 0.32 | 45% | 17% | 0.0 / 0 | 4798.5 | 15.94 | other 290% |
| 64 | 193.60 | 27% / 29% | 0.30 | 45% | 17% | 0.0 / 0 | 4020.4 | 13.58 | other 262% |
| 96 | 163.60 | 29% / 31% | 0.29 | 45% | 17% | 0.0 / 0 | 3604.1 | 12.73 | other 298% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 96 at 163.60 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 31
- CPU cores: 16
- Max 1-minute load: 5.89
- Max CPU busy: 46%
- Max iowait: 1%
- Min available memory: 17408 MiB
- Max memory used: 45%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 2
- Commits: 284092
- Rollbacks: 0
- WAL bytes: 1081145069
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-e2e --closed-loop --stages ...
```

