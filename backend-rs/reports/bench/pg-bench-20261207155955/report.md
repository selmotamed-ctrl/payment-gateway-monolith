# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `pg-bench-20261207155955`
- **Started:** 2026-12-07T15:59:55.833255520+00:00
- **Finished:** 2026-12-07T16:00:59.127052823+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2513b-ae0c-73ca-8e0d-ee79463bb02d`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 1484.93 | 22274 | 0 | 8 | 6.0 | 9.8 | 10.8 | 90.5 | 202.2 |
| 16 | 1856.53 | 27848 | 0 | 15 | 9.3 | 16.4 | 18.7 | 92.0 | 257.6 |
| 32 | 1958.60 | 29379 | 0 | 30 | 18.2 | 31.3 | 36.6 | 123.8 | 404.7 |
| 64 | 1991.27 | 29869 | 0 | 62 | 39.5 | 57.5 | 68.3 | 215.4 | 423.7 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1991.27 journeys/s at concurrency 64 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 32 (1958.60/s achieved).
- **Limiting resource:** `CPU` — CPU busy 88% average, 91% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 337%, `edges` 103%, `fake-rails` 62%, `postgresql` 730%, `redis` 15% (percent of one core; the host has 16 cores).
- **Hottest tier:** `postgresql`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 18 ms → **~18 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 12% free, memory 32% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 3917.2/s | CPU is the limiting resource at 88% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 7834.4/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |
| Move PostgreSQL to its own host | 2546.2/s | PostgreSQL is the hottest tier on the co-located box. Separating it removes CPU/disk contention with core and Fake Rails; the ledger remains single-primary, so this raises the ceiling only until DB CPU or WAL becomes limiting. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 1484.93 | 51% / 52% | 1.26 | 64% | 18% | 0.0 / 0 | 10835.4 | 158.39 | postgresql 348% |
| 16 | 1856.53 | 73% / 74% | 1.13 | 66% | 17% | 0.2 / 1 | 13417.4 | 58.54 | postgresql 569% |
| 32 | 1958.60 | 88% / 91% | 1.16 | 68% | 17% | 0.8 / 1 | 14157.6 | 70.13 | postgresql 730% |
| 64 | 1991.27 | 88% / 90% | 1.33 | 69% | 17% | 0.0 / 0 | 13907.2 | 201.87 | postgresql 634% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 64 at 1991.27 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 18
- CPU cores: 16
- Max 1-minute load: 22.28
- Max CPU busy: 91%
- Max iowait: 0%
- Min available memory: 9895 MiB
- Max memory used: 69%
- Max DB backends: 46 (18% of the connection limit)
- Max waiting locks: 1
- Commits: 784284
- Rollbacks: 0
- WAL bytes: 6613204830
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

