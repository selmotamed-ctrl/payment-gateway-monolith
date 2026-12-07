# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `mixed`
- **Run:** `pg-bench-20261207102610`
- **Started:** 2026-12-07T10:26:10.867379916+00:00
- **Finished:** 2026-12-07T10:26:42.871939221+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a2500a-208f-71d0-8d5b-0fd6cfaa647d`
- Link pool: 40 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 2062.40 | 20624 | 0 | 8 | 1.2 | 1.9 | 87.5 | 106.4 | 163.0 |
| 16 | 1255.30 | 12553 | 0 | 15 | 1.4 | 161.4 | 189.7 | 257.8 | 354.5 |
| 32 | 1346.30 | 13463 | 0 | 32 | 1.6 | 8.3 | 467.1 | 621.6 | 838.9 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 2062.40 journeys/s at concurrency 8 (tested up to concurrency 32).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 51%, `other` 229%, `other-pg` 26%, `redis` 1% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 2 requests = 0 ms per journey. Raw p50 2 ms → **~2 ms server-side estimate** (network ≈ 4% of raw p50).
- **Headroom at the reference stage:** CPU 73% free, memory 57% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 27% CPU at 1346.30/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 2062.40 | 30% / 43% | 0.42 | 43% | 17% | 0.0 / 0 | 12129.7 | 10.58 | other 249% |
| 16 | 1255.30 | 25% / 37% | 0.41 | 43% | 17% | 0.1 / 1 | 8283.2 | 9.35 | other 240% |
| 32 | 1346.30 | 27% / 44% | 0.41 | 43% | 17% | 0.2 / 1 | 7224.3 | 7.50 | other 229% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 32 at 1346.30 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 19
- CPU cores: 16
- Max 1-minute load: 6.79
- Max CPU busy: 50%
- Max iowait: 0%
- Min available memory: 18131 MiB
- Max memory used: 43%
- Max DB backends: 42 (17% of the connection limit)
- Max waiting locks: 1
- Commits: 327044
- Rollbacks: 0
- WAL bytes: 311868870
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

