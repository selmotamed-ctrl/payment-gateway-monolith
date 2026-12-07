# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261207115024`
- **Started:** 2026-12-07T11:50:25.481204055+00:00
- **Finished:** 2026-12-07T11:51:17.491256339+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25057-3fc8-7272-a67f-3a91c0d22a45`
- Link pool: 200 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 317.30 | 3173 | 0 | 8 | 23.7 | 42.9 | 51.2 | 87.9 | 103.6 |
| 16 | 287.10 | 2871 | 0 | 16 | 52.6 | 94.4 | 118.3 | 130.1 | 147.3 |
| 32 | 197.00 | 1970 | 0 | 32 | 165.5 | 207.4 | 228.9 | 246.8 | 265.8 |
| 64 | 148.20 | 1482 | 0 | 64 | 439.6 | 484.8 | 497.1 | 516.7 | 552.3 |
| 96 | 152.10 | 1521 | 0 | 96 | 613.1 | 725.5 | 758.6 | 766.8 | 796.6 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 317.30 journeys/s at concurrency 8 (tested up to concurrency 96).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 52%, `other` 277%, `other-pg` 9%, `redis` 3% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 613 ms → **~613 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 73% free, memory 48% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 27% CPU at 152.10/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 317.30 | 32% / 34% | 0.07 | 52% | 17% | 0.0 / 0 | 7005.7 | 30.62 | other 330% |
| 16 | 287.10 | 33% / 38% | 0.10 | 52% | 17% | 0.0 / 0 | 5642.2 | 20.80 | other 329% |
| 32 | 197.00 | 26% / 28% | 0.10 | 51% | 17% | 0.0 / 0 | 4133.3 | 14.39 | other 268% |
| 64 | 148.20 | 23% / 26% | 0.11 | 52% | 17% | 0.0 / 0 | 3444.2 | 11.69 | other 250% |
| 96 | 152.10 | 27% / 29% | 0.12 | 52% | 17% | 0.0 / 0 | 3136.1 | 20.30 | other 277% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 96 at 152.10 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 32
- CPU cores: 16
- Max 1-minute load: 2.02
- Max CPU busy: 38%
- Max iowait: 0%
- Min available memory: 15359 MiB
- Max memory used: 52%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 1
- Commits: 236762
- Rollbacks: 0
- WAL bytes: 1056775629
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

