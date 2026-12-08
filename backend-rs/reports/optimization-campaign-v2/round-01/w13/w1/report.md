# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `w1-v2r1-1796673853`
- **Started:** 2026-12-07T20:04:14.466129361+00:00
- **Finished:** 2026-12-07T20:06:20.378262698+00:00
- **Env fingerprint:** `791eed816c9978e58610e872e525fa856054de939326729c6a5ba4d04867b95b`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2521b-5a62-7125-9fc2-bb41639854ea`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 846.25 | 16925 | 0 | 8 | 9.2 | 11.1 | 12.4 | 93.7 | 251.7 |
| 16 | 1174.75 | 23495 | 0 | 13 | 13.0 | 16.1 | 20.2 | 173.7 | 329.7 |
| 32 | 1183.65 | 23673 | 0 | 32 | 25.9 | 32.9 | 43.8 | 219.8 | 351.9 |
| 64 | 1160.30 | 23206 | 0 | 61 | 53.1 | 63.8 | 133.9 | 263.7 | 455.5 |
| 96 | 1131.15 | 22623 | 0 | 96 | 82.1 | 96.6 | 184.1 | 297.1 | 436.4 |
| 128 | 1176.50 | 23530 | 0 | 127 | 104.5 | 125.9 | 198.0 | 341.7 | 616.8 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 1183.65 journeys/s at concurrency 32 (tested up to concurrency 128).
- **Resource saturation:** reached at concurrency 16 (1174.75/s achieved).
- **Limiting resource:** `LOCK_CONTENTION` — 0.7 waiting locks average, 13 peak.
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `other-pg` 3%, `postgresql` 0%, `redis` 0% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other-pg`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 13 ms → **~13 ms server-side estimate** (network ≈ 1% of raw p50).
- **Headroom at the reference stage:** CPU 30% free, memory 31% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| Reduce lock hold / split hot rows | not a hardware change | Waiting locks are the cap (0.7 average, 13 peak). More CPU or connections will mostly queue. Split hot wallets/system accounts across shards, shorten transaction hold time, or batch postings before scaling hardware. | medium |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 846.25 | 44% / 53% | 0.14 | 68% | 16% | 0.1 / 1 | 9511.3 | 49.01 | other-pg 2% |
| 16 | 1174.75 | 70% / 73% | 0.29 | 69% | 17% | 0.7 / 13 | 12823.5 | 67.13 | other-pg 3% |
| 32 | 1183.65 | 88% / 91% | 0.63 | 76% | 18% | 0.4 / 5 | 13151.8 | 74.86 | other-pg 4% |
| 64 | 1160.30 | 90% / 92% | 1.03 | 79% | 18% | 0.2 / 1 | 13181.6 | 70.53 | other-pg 4% |
| 96 | 1131.15 | 90% / 93% | 1.33 | 83% | 18% | 0.8 / 3 | 12872.4 | 137.71 | other-pg 4% |
| 128 | 1176.50 | 89% / 92% | 1.55 | 84% | 18% | 2.2 / 16 | 13461.3 | 75.71 | other-pg 4% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 128 at 1176.50 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 115
- CPU cores: 16
- Max 1-minute load: 25.78
- Max CPU busy: 93%
- Max iowait: 2%
- Min available memory: 5256 MiB
- Max memory used: 84%
- Max DB backends: 46 (18% of the connection limit)
- Max waiting locks: 16
- Commits: 1547768
- Rollbacks: 0
- WAL bytes: 10283465263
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

