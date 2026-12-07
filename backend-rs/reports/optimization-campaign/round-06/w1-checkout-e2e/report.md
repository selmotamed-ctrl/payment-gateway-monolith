# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261207123555`
- **Started:** 2026-12-07T12:35:56.641477936+00:00
- **Finished:** 2026-12-07T12:36:48.654043798+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25080-ec07-734e-b632-912b189b7644`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 581.50 | 5815 | 0 | 8 | 13.3 | 15.6 | 18.7 | 74.9 | 79.8 |
| 16 | 839.70 | 8397 | 0 | 16 | 18.4 | 22.2 | 39.3 | 101.0 | 109.7 |
| 32 | 880.30 | 8803 | 0 | 31 | 35.1 | 44.8 | 80.8 | 131.2 | 153.7 |
| 64 | 872.90 | 8729 | 0 | 64 | 71.5 | 86.4 | 116.3 | 189.9 | 219.6 |
| 96 | 840.10 | 8401 | 0 | 96 | 111.9 | 132.6 | 163.1 | 219.1 | 280.9 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 880.30 journeys/s at concurrency 32 (tested up to concurrency 96).
- **Resource saturation:** reached at concurrency 32 (880.30/s achieved).
- **Limiting resource:** `CPU` — CPU busy 87% average, 89% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 299%, `other` 838%, `other-pg` 64%, `redis` 13% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 35 ms → **~35 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 13% free, memory 44% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 1760.6/s | CPU is the limiting resource at 87% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 3521.2/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 581.50 | 40% / 43% | 0.41 | 53% | 17% | 0.0 / 0 | 11023.3 | 50.83 | other 422% |
| 16 | 839.70 | 75% / 75% | 0.45 | 54% | 17% | 0.0 / 0 | 15974.9 | 66.75 | other 740% |
| 32 | 880.30 | 87% / 89% | 0.59 | 56% | 17% | 0.8 / 3 | 15313.4 | 65.19 | other 838% |
| 64 | 872.90 | 87% / 88% | 0.80 | 58% | 17% | 0.3 / 1 | 17544.3 | 88.51 | other 920% |
| 96 | 840.10 | 87% / 87% | 0.95 | 61% | 17% | 1.0 / 2 | 19171.7 | 83.47 | other 1000% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 96 at 840.10 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 21
- CPU cores: 16
- Max 1-minute load: 16.12
- Max CPU busy: 89%
- Max iowait: 0%
- Min available memory: 12504 MiB
- Max memory used: 61%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 3
- Commits: 677809
- Rollbacks: 0
- WAL bytes: 3203391741
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-e2e --closed-loop --stages ...
```

