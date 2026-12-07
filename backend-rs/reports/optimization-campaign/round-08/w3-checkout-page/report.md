# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-page`
- **Run:** `pg-bench-20261207143944`
- **Started:** 2026-12-07T14:39:44.804707601+00:00
- **Finished:** 2026-12-07T14:40:04.815603594+00:00
- **Env fingerprint:** `f553ef39f340d284b6a61221b1ae723d52a6b968e57be0780a182e070d453808`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a250f2-45a9-720b-9129-3e1582f0de51`
- Link pool: 200 links
- Route-health override: false
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: false

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 24722.33 | 148334 | 0 | 0 | 0.3 | 0.5 | 0.6 | 1.1 | 49.1 |
| 16 | 27351.00 | 164106 | 0 | 0 | 0.5 | 1.0 | 1.2 | 1.7 | 49.6 |
| 32 | 34205.00 | 205230 | 0 | 0 | 0.9 | 1.6 | 2.0 | 2.9 | 9.3 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 34205.00 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** not detected in the tested stages.
- **Per-tier CPU at the reference stage:** `core` 608%, `edges` 331%, `fake-rails` 0%, `postgresql` 32%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `core`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 1 ms → **~1 ms server-side estimate** (network ≈ 3% of raw p50).
- **Headroom at the reference stage:** CPU 30% free, memory 51% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 68410.0/s | CPU is the limiting resource at 70% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 136820.0/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |
| Add a second core node | 61569.0/s | Core is the hottest tier. Two core nodes behind the edges should roughly double HTTP/guard capacity if the DB and Fake Rails stay below saturation; the single-primary ledger write path remains the long-term vertical limit. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 24722.33 | 42% / 42% | 1.19 | 48% | 17% | 0.0 / 0 | 282.0 | 0.20 | core 289% |
| 16 | 27351.00 | 52% / 53% | 1.10 | 49% | 17% | 0.0 / 0 | 288.2 | 0.02 | core 310% |
| 32 | 34205.00 | 70% / 70% | 1.05 | 49% | 17% | 0.0 / 0 | 368.5 | 0.00 | core 608% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 32 at 34205.00 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 8
- CPU cores: 16
- Max 1-minute load: 20.30
- Max CPU busy: 70%
- Max iowait: 0%
- Min available memory: 16387 MiB
- Max memory used: 49%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 4767
- Rollbacks: 0
- WAL bytes: 2044044
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 1000000 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-page --closed-loop --stages ...
```

