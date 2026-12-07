# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261207130418`
- **Started:** 2026-12-07T13:04:19.346781350+00:00
- **Finished:** 2026-12-07T13:05:11.360157293+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2509a-e7a4-7148-ab2e-e6e2a6a65289`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 667.20 | 6672 | 0 | 8 | 11.3 | 14.3 | 25.4 | 78.8 | 83.2 |
| 16 | 824.50 | 8245 | 0 | 15 | 18.4 | 22.9 | 49.9 | 106.2 | 135.2 |
| 32 | 854.20 | 8542 | 0 | 32 | 35.5 | 47.1 | 116.4 | 146.8 | 165.3 |
| 64 | 861.50 | 8615 | 0 | 61 | 71.9 | 87.5 | 144.9 | 199.5 | 273.4 |
| 96 | 823.50 | 8235 | 0 | 93 | 112.7 | 144.8 | 189.4 | 247.6 | 285.0 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 861.50 journeys/s at concurrency 64 (tested up to concurrency 96).
- **Resource saturation:** reached at concurrency 32 (854.20/s achieved).
- **Limiting resource:** `CPU` — CPU busy 88% average, 89% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 297%, `other` 855%, `other-pg` 66%, `redis` 14% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 36 ms → **~35 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 12% free, memory 36% free, PostgreSQL connections 82% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 1708.4/s | CPU is the limiting resource at 88% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 3416.8/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 667.20 | 48% / 50% | 0.08 | 61% | 14% | 0.0 / 0 | 11461.0 | 59.02 | other 495% |
| 16 | 824.50 | 75% / 76% | 0.15 | 63% | 17% | 0.4 / 2 | 12636.7 | 63.14 | other 686% |
| 32 | 854.20 | 88% / 89% | 0.38 | 64% | 18% | 0.2 / 1 | 14103.9 | 77.00 | other 855% |
| 64 | 861.50 | 88% / 88% | 0.59 | 66% | 17% | 0.0 / 0 | 13073.7 | 73.36 | other 832% |
| 96 | 823.50 | 87% / 87% | 0.80 | 67% | 17% | 1.0 / 2 | 16517.7 | 89.86 | other 1014% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 96 at 823.50 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 21
- CPU cores: 16
- Max 1-minute load: 13.96
- Max CPU busy: 89%
- Max iowait: 0%
- Min available memory: 10634 MiB
- Max memory used: 67%
- Max DB backends: 44 (18% of the connection limit)
- Max waiting locks: 2
- Commits: 599348
- Rollbacks: 0
- WAL bytes: 3389686178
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

