# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `pg-bench-20261207143859`
- **Started:** 2026-12-07T14:39:00.505442442+00:00
- **Finished:** 2026-12-07T14:39:43.513859257+00:00
- **Env fingerprint:** `f553ef39f340d284b6a61221b1ae723d52a6b968e57be0780a182e070d453808`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a250f1-981a-7792-a91b-6e94202d4af3`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 1435.10 | 14351 | 0 | 7 | 6.2 | 10.8 | 12.4 | 83.7 | 203.7 |
| 16 | 1787.30 | 17873 | 0 | 14 | 10.3 | 17.0 | 19.2 | 61.5 | 248.9 |
| 32 | 1903.10 | 19031 | 0 | 31 | 15.5 | 32.3 | 37.3 | 178.7 | 310.2 |
| 64 | 1920.10 | 19201 | 0 | 63 | 42.7 | 59.5 | 69.2 | 138.9 | 306.4 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1920.10 journeys/s at concurrency 64 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 32 (1903.10/s achieved).
- **Limiting resource:** `CPU` — CPU busy 89% average, 90% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 338%, `edges` 108%, `fake-rails` 60%, `postgresql` 744%, `redis` 16% (percent of one core; the host has 16 cores).
- **Hottest tier:** `postgresql`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 16 ms → **~15 ms server-side estimate** (network ≈ 1% of raw p50).
- **Headroom at the reference stage:** CPU 11% free, memory 54% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 3806.2/s | CPU is the limiting resource at 89% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 7612.4/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |
| Move PostgreSQL to its own host | 2474.0/s | PostgreSQL is the hottest tier on the co-located box. Separating it removes CPU/disk contention with core and Fake Rails; the ledger remains single-primary, so this raises the ceiling only until DB CPU or WAL becomes limiting. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 1435.10 | 51% / 51% | 0.97 | 43% | 17% | 0.2 / 1 | 10883.2 | 40.62 | postgresql 386% |
| 16 | 1787.30 | 73% / 74% | 0.96 | 44% | 17% | 0.2 / 1 | 12814.2 | 48.75 | postgresql 564% |
| 32 | 1903.10 | 89% / 90% | 1.05 | 46% | 17% | 0.7 / 1 | 14660.7 | 60.87 | postgresql 744% |
| 64 | 1920.10 | 90% / 90% | 1.18 | 47% | 17% | 0.0 / 0 | 13714.8 | 47.54 | postgresql 687% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 64 at 1920.10 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 15
- CPU cores: 16
- Max 1-minute load: 19.28
- Max CPU busy: 90%
- Max iowait: 0%
- Min available memory: 16782 MiB
- Max memory used: 47%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 1
- Commits: 496519
- Rollbacks: 0
- WAL bytes: 2022271032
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

