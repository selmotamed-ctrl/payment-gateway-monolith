# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261207144856`
- **Started:** 2026-12-07T14:48:57.237911360+00:00
- **Finished:** 2026-12-07T14:49:50.248858319+00:00
- **Env fingerprint:** `f553ef39f340d284b6a61221b1ae723d52a6b968e57be0780a182e070d453808`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a250fa-b2c6-7473-806f-513f167249cd`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 836.00 | 8360 | 0 | 5 | 9.1 | 11.2 | 15.0 | 65.1 | 179.5 |
| 16 | 1140.10 | 11401 | 0 | 16 | 13.5 | 16.6 | 23.9 | 143.3 | 248.2 |
| 32 | 1259.30 | 12593 | 0 | 32 | 24.5 | 30.2 | 50.2 | 126.4 | 293.4 |
| 64 | 1246.90 | 12469 | 0 | 62 | 50.0 | 58.5 | 103.3 | 274.7 | 342.2 |
| 96 | 1186.90 | 11869 | 0 | 94 | 78.6 | 90.9 | 141.5 | 169.2 | 393.9 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1259.30 journeys/s at concurrency 32 (tested up to concurrency 96).
- **Resource saturation:** reached at concurrency 32 (1259.30/s achieved).
- **Limiting resource:** `CPU` — CPU busy 88% average, 89% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 352%, `edges` 89%, `fake-rails` 72%, `postgresql` 796%, `redis` 18% (percent of one core; the host has 16 cores).
- **Hottest tier:** `postgresql`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 25 ms → **~24 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 12% free, memory 56% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 2518.6/s | CPU is the limiting resource at 88% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 5037.2/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |
| Move PostgreSQL to its own host | 1637.1/s | PostgreSQL is the hottest tier on the co-located box. Separating it removes CPU/disk contention with core and Fake Rails; the ledger remains single-primary, so this raises the ceiling only until DB CPU or WAL becomes limiting. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 836.00 | 41% / 42% | 0.41 | 41% | 16% | 0.4 / 2 | 10587.4 | 54.67 | postgresql 380% |
| 16 | 1140.10 | 72% / 74% | 0.48 | 42% | 17% | 0.2 / 1 | 14129.1 | 69.29 | postgresql 582% |
| 32 | 1259.30 | 88% / 89% | 0.60 | 44% | 17% | 0.5 / 2 | 15929.4 | 77.51 | postgresql 796% |
| 64 | 1246.90 | 87% / 88% | 0.76 | 46% | 17% | 0.2 / 1 | 14043.1 | 75.47 | postgresql 723% |
| 96 | 1186.90 | 89% / 89% | 0.92 | 47% | 17% | 2.5 / 5 | 14362.3 | 68.42 | postgresql 806% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 96 at 1186.90 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 24
- CPU cores: 16
- Max 1-minute load: 14.73
- Max CPU busy: 90%
- Max iowait: 1%
- Min available memory: 16902 MiB
- Max memory used: 47%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 5
- Commits: 629046
- Rollbacks: 0
- WAL bytes: 3303520518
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

