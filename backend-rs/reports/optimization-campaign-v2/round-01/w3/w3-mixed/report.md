# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `w3m-v2r1w3-1796674116`
- **Started:** 2026-12-07T20:08:39.571999900+00:00
- **Finished:** 2026-12-07T20:09:42.667676768+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2521f-5d64-7749-aca5-0037e2c2c167`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 393.40 | 5901 | 0 | 8 | 19.5 | 53.1 | 120.4 | 319.4 | 1962.4 |
| 16 | 656.40 | 9846 | 0 | 16 | 23.3 | 61.5 | 125.0 | 502.7 | 542.7 |
| 32 | 795.60 | 11934 | 0 | 30 | 43.1 | 97.5 | 179.6 | 244.8 | 404.6 |
| 64 | 756.40 | 11346 | 0 | 64 | 78.9 | 209.6 | 339.3 | 1189.6 | 1288.6 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 795.60 journeys/s at concurrency 32 (tested up to concurrency 64).
- **Resource saturation:** reached at concurrency 64 (756.40/s achieved).
- **Limiting resource:** `LOCK_CONTENTION` — 2.6 waiting locks average, 9 peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 4%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 79 ms → **~79 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 69% free, memory 70% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Reduce lock hold / split hot rows | not a hardware change | Waiting locks are the cap (2.6 average, 9 peak). More CPU or connections will mostly queue. Split hot wallets/system accounts across shards, shorten transaction hold time, or batch postings before scaling hardware. | medium |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 393.40 | 14% / 17% | 0.40 | 27% | 11% | 0.2 / 2 | 2869.7 | 16.40 | other-pg 2% |
| 16 | 656.40 | 24% / 32% | 0.37 | 29% | 17% | 0.7 / 3 | 4751.7 | 18.84 | other-pg 2% |
| 32 | 795.60 | 29% / 34% | 0.35 | 29% | 18% | 0.8 / 2 | 5878.3 | 28.40 | other-pg 2% |
| 64 | 756.40 | 31% / 41% | 0.31 | 30% | 17% | 2.6 / 9 | 5523.2 | 22.32 | other-pg 4% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 64 at 756.40 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 60
- CPU cores: 16
- Max 1-minute load: 6.61
- Max CPU busy: 41%
- Max iowait: 17%
- Min available memory: 22270 MiB
- Max memory used: 30%
- Max DB backends: 44 (18% of the connection limit)
- Max waiting locks: 9
- Commits: 288280
- Rollbacks: 0
- WAL bytes: 1372974461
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

