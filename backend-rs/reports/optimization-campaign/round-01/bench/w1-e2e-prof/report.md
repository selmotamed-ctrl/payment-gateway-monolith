# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `r1-checkout-e2e-prof`
- **Started:** 2026-12-07T09:20:38.834708414+00:00
- **Finished:** 2026-12-07T09:21:01.578858719+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a24fce-1db0-76ed-b6ac-4aef036b55dc`
- Link pool: 64 links
- Route-health override: false
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 16 | 108.60 | 1086 | 0 | 16 | 141.1 | 256.1 | 314.0 | 378.6 | 430.9 |
| 32 | 102.40 | 1024 | 0 | 32 | 286.7 | 587.5 | 745.0 | 786.6 | 791.4 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 108.60 journeys/s at concurrency 16 (tested up to concurrency 32).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 49%, `other` 218%, `other-pg` 10%, `redis` 2% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 287 ms → **~287 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 78% free, memory 43% free, PostgreSQL connections 91% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 22% CPU at 102.40/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 16 | 108.60 | 22% / 23% | 0.13 | 57% | 9% | 0.0 / 0 | 5191.5 | 11.96 | other 246% |
| 32 | 102.40 | 22% / 23% | 0.14 | 57% | 9% | 0.0 / 0 | 4884.8 | 10.34 | other 218% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 32 at 102.40 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 17
- CPU cores: 16
- Max 1-minute load: 2.30
- Max CPU busy: 27%
- Max iowait: 0%
- Min available memory: 13633 MiB
- Max memory used: 57%
- Max DB backends: 22 (9% of the connection limit)
- Max waiting locks: 0
- Commits: 108327
- Rollbacks: 0
- WAL bytes: 250129978
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-e2e --closed-loop --stages ...
```

