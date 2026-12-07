# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-page`
- **Run:** `pg-bench-20261207115150`
- **Started:** 2026-12-07T11:51:51.031827378+00:00
- **Finished:** 2026-12-07T11:51:58.381874284+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25058-8f5d-77b2-bea7-7f8e53791979`
- Link pool: 40 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: false

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 | 33241.67 | 99725 | 0 | 0 | 0.5 | 0.7 | 0.9 | 1.4 | 6.0 |
| 32 | 38368.33 | 115105 | 0 | 16 | 0.8 | 1.4 | 1.6 | 2.3 | 42.8 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 38368.33 journeys/s at concurrency 32 (tested up to concurrency 32).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** not detected in the tested stages.
- **Network floor:** ~0 ms RTT × 1 requests = 0 ms per journey. Raw p50 1 ms → **~1 ms server-side estimate** (network ≈ 4% of raw p50).
- **Headroom at the reference stage:** CPU 100% free, memory 100% free, PostgreSQL connections 100% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 0% CPU at 38368.33/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 16 | 33241.67 | 51% / 51% | 0.19 | 53% | 17% | 0.0 / 0 | 173.5 | 0.01 | core 303% |
| 32 | 38368.33 | 0% / 0% | 0.00 | 0% | 0% | 0.0 / 0 | 0.0 | 0.00 | - |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 32 at 38368.33 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 4
- CPU cores: 16
- Max 1-minute load: 3.03
- Max CPU busy: 59%
- Max iowait: 0%
- Min available memory: 14962 MiB
- Max memory used: 53%
- Max DB backends: 42 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 1313
- Rollbacks: 0
- WAL bytes: 1216991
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

