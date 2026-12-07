# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `pg-bench-20261207115117`
- **Started:** 2026-12-07T11:51:18.354971583+00:00
- **Finished:** 2026-12-07T11:51:50.360908411+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25058-0f2f-7685-8368-16f7c1a317af`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 564.00 | 5640 | 0 | 8 | 10.3 | 41.9 | 57.0 | 78.8 | 103.8 |
| 16 | 457.60 | 4576 | 0 | 16 | 4.3 | 106.6 | 125.5 | 138.5 | 160.4 |
| 32 | 322.40 | 3224 | 0 | 32 | 6.9 | 252.3 | 265.9 | 295.5 | 306.9 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 564.00 journeys/s at concurrency 8 (tested up to concurrency 32).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 59%, `other` 282%, `other-pg` 15%, `redis` 3% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 7 ms → **~7 ms server-side estimate** (network ≈ 1% of raw p50).
- **Headroom at the reference stage:** CPU 75% free, memory 48% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 25% CPU at 322.40/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 564.00 | 33% / 35% | 0.16 | 52% | 17% | 0.0 / 0 | 6978.6 | 21.39 | other 328% |
| 16 | 457.60 | 31% / 37% | 0.19 | 52% | 17% | 0.0 / 0 | 5348.4 | 16.04 | other 292% |
| 32 | 322.40 | 25% / 28% | 0.18 | 52% | 17% | 0.0 / 0 | 4166.3 | 12.65 | other 282% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 32 at 322.40 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 18
- CPU cores: 16
- Max 1-minute load: 3.16
- Max CPU busy: 37%
- Max iowait: 0%
- Min available memory: 15159 MiB
- Max memory used: 52%
- Max DB backends: 42 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 164093
- Rollbacks: 0
- WAL bytes: 520777784
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.
- Edge-direct profile: Nginx and public TLS are bypassed; the edge limiter still applies.
- A temporary HEALTHY route override was used; the cleanup command restores the previous state.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario mixed --closed-loop --stages ...
```

