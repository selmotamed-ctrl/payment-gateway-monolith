# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261207155749`
- **Started:** 2026-12-07T15:57:50.042006967+00:00
- **Finished:** 2026-12-07T15:59:55.061030615+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25139-c345-721d-a2af-8e98cbd8470b`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 930.85 | 18617 | 0 | 8 | 8.3 | 9.9 | 12.3 | 46.4 | 162.7 |
| 16 | 1210.60 | 24212 | 0 | 15 | 12.9 | 15.4 | 17.3 | 59.7 | 219.7 |
| 32 | 1284.55 | 25691 | 0 | 32 | 24.3 | 30.1 | 36.8 | 94.0 | 290.7 |
| 64 | 1229.80 | 24596 | 0 | 63 | 50.9 | 59.4 | 80.5 | 252.9 | 364.8 |
| 96 | 1179.35 | 23587 | 0 | 96 | 79.1 | 96.9 | 133.2 | 293.1 | 422.4 |
| 128 | 1166.30 | 23326 | 0 | 127 | 106.6 | 126.6 | 175.3 | 256.1 | 505.8 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1284.55 journeys/s at concurrency 32 (tested up to concurrency 128).
- **Resource saturation:** reached at concurrency 32 (1284.55/s achieved).
- **Limiting resource:** `CPU` — CPU busy 88% average, 89% peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 349%, `edges` 85%, `fake-rails` 79%, `postgresql` 780%, `redis` 18% (percent of one core; the host has 16 cores).
- **Hottest tier:** `postgresql`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 24 ms → **~24 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 12% free, memory 47% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| 2× CPU (same single-node shape) | 2569.1/s | CPU is the limiting resource at 88% average; the workload has roughly linear CPU cost per journey. The DB and lock path must stay below saturation. | medium |
| 4× CPU (same single-node shape) | 5138.2/s | Same linear CPU assumption, but this is where PostgreSQL WAL, lock waits and the single-primary write path usually stop scaling. Treat it as an upper bound, not a promise. | low |
| Move PostgreSQL to its own host | 1669.9/s | PostgreSQL is the hottest tier on the co-located box. Separating it removes CPU/disk contention with core and Fake Rails; the ledger remains single-primary, so this raises the ceiling only until DB CPU or WAL becomes limiting. | low |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 930.85 | 48% / 50% | 0.13 | 43% | 17% | 0.1 / 1 | 11174.7 | 47.13 | postgresql 402% |
| 16 | 1210.60 | 74% / 75% | 0.33 | 48% | 17% | 0.1 / 1 | 13634.2 | 61.33 | postgresql 585% |
| 32 | 1284.55 | 88% / 89% | 0.69 | 53% | 17% | 0.0 / 0 | 15217.7 | 74.67 | postgresql 780% |
| 64 | 1229.80 | 90% / 91% | 0.97 | 57% | 17% | 0.3 / 2 | 13131.9 | 63.61 | postgresql 715% |
| 96 | 1179.35 | 90% / 91% | 1.16 | 60% | 17% | 2.0 / 6 | 13201.5 | 70.84 | postgresql 745% |
| 128 | 1166.30 | 88% / 89% | 1.33 | 62% | 17% | 1.0 / 2 | 12414.2 | 73.01 | postgresql 718% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 128 at 1166.30 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 47
- CPU cores: 16
- Max 1-minute load: 22.03
- Max CPU busy: 91%
- Max iowait: 0%
- Min available memory: 12100 MiB
- Max memory used: 62%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 6
- Commits: 1581375
- Rollbacks: 0
- WAL bytes: 8125650452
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

