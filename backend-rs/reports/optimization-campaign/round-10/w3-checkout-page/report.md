# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-page`
- **Run:** `pg-bench-20261207150731`
- **Started:** 2026-12-07T15:07:32.365224850+00:00
- **Finished:** 2026-12-07T15:07:58.398073531+00:00
- **Env fingerprint:** `f553ef39f340d284b6a61221b1ae723d52a6b968e57be0780a182e070d453808`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2510b-b77d-72f0-b097-948c25414343`
- Link pool: 200 links
- Route-health override: false
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: false

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 25707.25 | 205658 | 0 | 0 | 0.3 | 0.5 | 0.6 | 1.3 | 84.8 |
| 16 | 31891.50 | 255132 | 0 | 0 | 0.5 | 0.8 | 1.0 | 1.5 | 81.8 |
| 32 | 37736.12 | 301889 | 0 | 30 | 0.8 | 1.4 | 1.7 | 2.4 | 82.1 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 37736.12 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** not detected in the tested stages.
- **Per-tier CPU at the reference stage:** `core` 482%, `edges` 246%, `fake-rails` 0%, `postgresql` 4%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `core`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 1 ms → **~1 ms server-side estimate** (network ≈ 4% of raw p50).
- **Headroom at the reference stage:** CPU 27% free, memory 45% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 75472.2/s | CPU is the limiting resource at 73% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 150944.5/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |
| Add a second core node | 67925.0/s | Core is the hottest tier. Two core nodes behind the edges should roughly double HTTP/guard capacity if the DB and Fake Rails stay below saturation; the single-primary ledger write path remains the long-term vertical limit. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 25707.25 | 43% / 44% | 1.16 | 54% | 17% | 0.0 / 0 | 243.7 | 0.11 | core 233% |
| 16 | 31891.50 | 60% / 60% | 1.06 | 54% | 17% | 0.0 / 0 | 282.7 | 106.77 | core 398% |
| 32 | 37736.12 | 73% / 73% | 1.03 | 55% | 17% | 0.0 / 0 | 367.0 | 0.00 | core 482% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 32 at 37736.12 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 11
- CPU cores: 16
- Max 1-minute load: 18.92
- Max CPU busy: 73%
- Max iowait: 0%
- Min available memory: 14503 MiB
- Max memory used: 55%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 7004
- Rollbacks: 0
- WAL bytes: 784594786
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-page --closed-loop --stages ...
```

