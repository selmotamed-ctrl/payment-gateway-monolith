# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261207150506`
- **Started:** 2026-12-07T15:05:07.035663389+00:00
- **Finished:** 2026-12-07T15:06:26.047660758+00:00
- **Env fingerprint:** `f553ef39f340d284b6a61221b1ae723d52a6b968e57be0780a182e070d453808`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25109-7fd1-7601-a667-f87a9d53c476`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 937.53 | 14063 | 0 | 8 | 8.3 | 10.1 | 12.2 | 41.2 | 157.7 |
| 16 | 1224.87 | 18373 | 0 | 16 | 12.7 | 15.8 | 17.9 | 112.1 | 200.8 |
| 32 | 1334.20 | 20013 | 0 | 31 | 23.5 | 28.7 | 33.1 | 115.6 | 255.4 |
| 64 | 1241.00 | 18615 | 0 | 64 | 50.4 | 59.3 | 79.1 | 221.3 | 342.3 |
| 96 | 1225.20 | 18378 | 0 | 96 | 76.9 | 87.6 | 107.3 | 328.1 | 386.2 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1334.20 journeys/s at concurrency 32 (tested up to concurrency 96).
- **Resource saturation:** reached at concurrency 32 (1334.20/s achieved).
- **Limiting resource:** `CPU` — CPU busy 88% average, 89% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 318%, `edges` 79%, `fake-rails` 72%, `postgresql` 738%, `redis` 18% (percent of one core; the host has 16 cores).
- **Hottest tier:** `postgresql`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 23 ms → **~23 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 12% free, memory 60% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 2668.4/s | CPU is the limiting resource at 88% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 5336.8/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |
| Move PostgreSQL to its own host | 1734.5/s | PostgreSQL is the hottest tier on the co-located box. Separating it removes CPU/disk contention with core and Fake Rails; the ledger remains single-primary, so this raises the ceiling only until DB CPU or WAL becomes limiting. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 937.53 | 48% / 52% | 0.25 | 36% | 17% | 0.1 / 1 | 11450.3 | 45.76 | postgresql 408% |
| 16 | 1224.87 | 73% / 76% | 0.39 | 38% | 17% | 0.3 / 3 | 14704.0 | 61.78 | postgresql 615% |
| 32 | 1334.20 | 88% / 89% | 0.62 | 40% | 17% | 0.0 / 0 | 14901.3 | 69.08 | postgresql 738% |
| 64 | 1241.00 | 90% / 91% | 0.85 | 43% | 18% | 0.0 / 0 | 14166.9 | 68.29 | postgresql 771% |
| 96 | 1225.20 | 91% / 91% | 1.04 | 46% | 17% | 0.2 / 1 | 13868.3 | 67.76 | postgresql 753% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 96 at 1225.20 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 37
- CPU cores: 16
- Max 1-minute load: 18.41
- Max CPU busy: 91%
- Max iowait: 0%
- Min available memory: 17289 MiB
- Max memory used: 46%
- Max DB backends: 44 (18% of the connection limit)
- Max waiting locks: 3
- Commits: 1021225
- Rollbacks: 0
- WAL bytes: 4779829630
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

