# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `pg-bench-20261207150626`
- **Started:** 2026-12-07T15:06:26.707043989+00:00
- **Finished:** 2026-12-07T15:07:30.716772122+00:00
- **Env fingerprint:** `f553ef39f340d284b6a61221b1ae723d52a6b968e57be0780a182e070d453808`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2510a-b695-7319-841c-7da7e1f83790`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 1465.80 | 21987 | 0 | 7 | 6.3 | 10.9 | 12.6 | 62.2 | 210.0 |
| 16 | 1878.33 | 28175 | 0 | 16 | 9.1 | 16.4 | 18.3 | 72.7 | 257.3 |
| 32 | 2047.67 | 30715 | 0 | 32 | 17.3 | 29.6 | 33.6 | 124.9 | 351.6 |
| 64 | 2022.60 | 30339 | 0 | 63 | 39.2 | 56.7 | 83.5 | 151.6 | 356.4 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 2047.67 journeys/s at concurrency 32 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 32 (2047.67/s achieved).
- **Limiting resource:** `CPU` — CPU busy 89% average, 91% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 329%, `edges` 104%, `fake-rails` 67%, `postgresql` 730%, `redis` 16% (percent of one core; the host has 16 cores).
- **Hottest tier:** `postgresql`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 17 ms → **~17 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 11% free, memory 48% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 4095.3/s | CPU is the limiting resource at 89% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 8190.7/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |
| Move PostgreSQL to its own host | 2662.0/s | PostgreSQL is the hottest tier on the co-located box. Separating it removes CPU/disk contention with core and Fake Rails; the ledger remains single-primary, so this raises the ceiling only until DB CPU or WAL becomes limiting. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 1465.80 | 51% / 52% | 1.04 | 48% | 17% | 0.0 / 0 | 10371.5 | 38.66 | postgresql 374% |
| 16 | 1878.33 | 72% / 75% | 1.00 | 50% | 17% | 0.0 / 0 | 14772.5 | 136.77 | postgresql 587% |
| 32 | 2047.67 | 89% / 91% | 1.06 | 52% | 17% | 0.0 / 0 | 14600.5 | 57.81 | postgresql 730% |
| 64 | 2022.60 | 90% / 91% | 1.13 | 53% | 17% | 0.2 / 1 | 13997.2 | 60.18 | postgresql 705% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 64 at 2022.60 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 24
- CPU cores: 16
- Max 1-minute load: 18.49
- Max CPU busy: 91%
- Max iowait: 0%
- Min available memory: 14916 MiB
- Max memory used: 53%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 1
- Commits: 799836
- Rollbacks: 0
- WAL bytes: 4484187287
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario mixed --closed-loop --stages ...
```

