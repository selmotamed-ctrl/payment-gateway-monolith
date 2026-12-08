# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `w3m-v2r1-1796674589`
- **Started:** 2026-12-07T20:18:36.784807304+00:00
- **Finished:** 2026-12-07T20:19:39.829622953+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25228-82ed-729e-908d-f3abfd339101`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 1443.33 | 21650 | 0 | 7 | 3.7 | 10.9 | 12.5 | 80.1 | 218.1 |
| 16 | 1817.07 | 27256 | 0 | 14 | 5.2 | 16.6 | 18.5 | 131.6 | 323.6 |
| 32 | 1984.93 | 29774 | 0 | 32 | 9.9 | 31.2 | 36.2 | 115.8 | 335.3 |
| 64 | 1930.60 | 28959 | 0 | 64 | 39.2 | 60.5 | 70.3 | 187.2 | 419.4 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1984.93 journeys/s at concurrency 32 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 32 (1984.93/s achieved).
- **Limiting resource:** `CPU` — CPU busy 88% average, 90% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 3%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 10 ms → **~10 ms server-side estimate** (network ≈ 1% of raw p50).
- **Headroom at the reference stage:** CPU 12% free, memory 36% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 3969.9/s | CPU is the limiting resource at 88% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 7939.7/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 1443.33 | 46% / 48% | 1.34 | 60% | 18% | 0.3 / 3 | 10353.9 | 51.14 | other-pg 3% |
| 16 | 1817.07 | 70% / 73% | 1.20 | 62% | 18% | 0.3 / 2 | 12961.9 | 158.50 | other-pg 3% |
| 32 | 1984.93 | 88% / 90% | 1.26 | 64% | 17% | 1.3 / 15 | 13463.1 | 61.49 | other-pg 3% |
| 64 | 1930.60 | 89% / 90% | 1.43 | 65% | 18% | 2.1 / 15 | 14696.1 | 82.42 | other-pg 4% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 64 at 1930.60 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 58
- CPU cores: 16
- Max 1-minute load: 23.40
- Max CPU busy: 90%
- Max iowait: 0%
- Min available memory: 11146 MiB
- Max memory used: 65%
- Max DB backends: 45 (18% of the connection limit)
- Max waiting locks: 15
- Commits: 784789
- Rollbacks: 0
- WAL bytes: 5597339805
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

