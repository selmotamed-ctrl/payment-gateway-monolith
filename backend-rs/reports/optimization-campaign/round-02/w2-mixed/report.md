# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `pg-bench-20261207095850`
- **Started:** 2026-12-07T09:58:51.447614854+00:00
- **Finished:** 2026-12-07T09:59:24.171924382+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a24ff1-1a95-77c2-b9e2-27934076fe37`
- Link pool: 40 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 457.20 | 4572 | 0 | 8 | 16.2 | 17.7 | 85.8 | 109.1 | 165.8 |
| 16 | 710.20 | 7102 | 0 | 13 | 20.0 | 26.8 | 129.6 | 196.2 | 296.8 |
| 32 | 419.50 | 4195 | 0 | 32 | 22.2 | 390.8 | 460.3 | 551.2 | 664.6 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 710.20 journeys/s at concurrency 16 (tested up to concurrency 32).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 48%, `other` 702%, `other-pg` 15%, `redis` 1% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 22 ms → **~22 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 45% free, memory 32% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 839.0/s | CPU is the limiting resource at 55% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 1678.0/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 457.20 | 49% / 52% | 0.27 | 67% | 17% | 0.0 / 0 | 5793.7 | 10.95 | other 702% |
| 16 | 710.20 | 79% / 86% | 0.36 | 68% | 17% | 0.0 / 0 | 8286.7 | 3.20 | other 1174% |
| 32 | 419.50 | 55% / 79% | 0.45 | 68% | 17% | 0.0 / 0 | 5629.2 | 5.90 | other 702% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 32 at 419.50 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 19
- CPU cores: 16
- Max 1-minute load: 7.51
- Max CPU busy: 86%
- Max iowait: 0%
- Min available memory: 10162 MiB
- Max memory used: 68%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 198158
- Rollbacks: 0
- WAL bytes: 196134582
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

