# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-page`
- **Run:** `pg-bench-20261207102644`
- **Started:** 2026-12-07T10:26:44.477647561+00:00
- **Finished:** 2026-12-07T10:26:52.057763146+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2500a-a3e3-7041-9986-31aa06373d45`
- Link pool: 40 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: false

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 | 32926.33 | 98779 | 0 | 0 | 0.5 | 0.8 | 1.0 | 1.5 | 31.1 |
| 32 | 37797.33 | 113392 | 0 | 25 | 0.8 | 1.4 | 1.7 | 2.6 | 56.4 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 37797.33 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** not detected in the tested stages.
- **Per-tier CPU at the reference stage:** `core` 480%, `other` 28%, `other-pg` 240%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `core`.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 1 ms → **~1 ms server-side estimate** (network ≈ 4% of raw p50).
- **Headroom at the reference stage:** CPU 29% free, memory 56% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 75594.7/s | CPU is the limiting resource at 71% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 151189.3/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |
| Add a second core node | 68035.2/s | Core is the hottest tier. Two core nodes behind the edges should roughly double HTTP/guard capacity if the DB and Fake Rails stay below saturation; the single-primary ledger write path remains the long-term vertical limit. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 16 | 32926.33 | 60% / 60% | 0.42 | 43% | 17% | 0.0 / 0 | 126.5 | 0.00 | core 404% |
| 32 | 37797.33 | 71% / 71% | 0.42 | 44% | 17% | 0.0 / 0 | 283.5 | 0.28 | core 480% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 32 at 37797.33 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 4
- CPU cores: 16
- Max 1-minute load: 6.66
- Max CPU busy: 71%
- Max iowait: 0%
- Min available memory: 17967 MiB
- Max memory used: 44%
- Max DB backends: 42 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 1340
- Rollbacks: 0
- WAL bytes: 895573
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-page --closed-loop --stages ...
```

