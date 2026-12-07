# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261207143806`
- **Started:** 2026-12-07T14:38:06.814967365+00:00
- **Finished:** 2026-12-07T14:38:59.826634564+00:00
- **Env fingerprint:** `f553ef39f340d284b6a61221b1ae723d52a6b968e57be0780a182e070d453808`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a250f0-c6ca-706e-a678-88a559db1601`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 917.10 | 9171 | 0 | 8 | 8.3 | 10.5 | 16.5 | 45.1 | 156.9 |
| 16 | 1132.00 | 11320 | 0 | 14 | 13.9 | 17.3 | 19.7 | 57.5 | 198.3 |
| 32 | 1244.50 | 12445 | 0 | 29 | 25.1 | 30.7 | 37.4 | 206.6 | 259.1 |
| 64 | 1194.00 | 11940 | 0 | 64 | 52.7 | 61.9 | 72.1 | 161.5 | 339.5 |
| 96 | 1137.20 | 11372 | 0 | 96 | 83.0 | 94.9 | 113.2 | 290.2 | 363.5 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1244.50 journeys/s at concurrency 32 (tested up to concurrency 96).
- **Resource saturation:** reached at concurrency 32 (1244.50/s achieved).
- **Limiting resource:** `CPU` — CPU busy 89% average, 89% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 326%, `edges` 82%, `fake-rails` 64%, `postgresql` 776%, `redis` 18% (percent of one core; the host has 16 cores).
- **Hottest tier:** `postgresql`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 25 ms → **~25 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 11% free, memory 64% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 2489.0/s | CPU is the limiting resource at 89% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 4978.0/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |
| Move PostgreSQL to its own host | 1617.9/s | PostgreSQL is the hottest tier on the co-located box. Separating it removes CPU/disk contention with core and Fake Rails; the ledger remains single-primary, so this raises the ceiling only until DB CPU or WAL becomes limiting. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 917.10 | 49% / 49% | 0.46 | 32% | 17% | 0.2 / 2 | 10790.1 | 42.56 | postgresql 398% |
| 16 | 1132.00 | 69% / 70% | 0.51 | 34% | 17% | 0.5 / 2 | 13903.0 | 56.53 | postgresql 598% |
| 32 | 1244.50 | 89% / 89% | 0.64 | 36% | 17% | 0.2 / 1 | 15244.1 | 65.17 | postgresql 776% |
| 64 | 1194.00 | 90% / 90% | 0.74 | 38% | 17% | 1.0 / 3 | 14068.7 | 68.52 | postgresql 796% |
| 96 | 1137.20 | 90% / 90% | 0.91 | 40% | 17% | 0.5 / 1 | 13252.3 | 59.96 | postgresql 842% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 96 at 1137.20 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 24
- CPU cores: 16
- Max 1-minute load: 15.42
- Max CPU busy: 91%
- Max iowait: 1%
- Min available memory: 19233 MiB
- Max memory used: 40%
- Max DB backends: 42 (17% of the connection limit)
- Max waiting locks: 3
- Commits: 616290
- Rollbacks: 0
- WAL bytes: 2751347998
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

