# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `r1-checkout-e2e`
- **Started:** 2026-12-07T09:18:57.412843693+00:00
- **Finished:** 2026-12-07T09:20:01.365709379+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a24fcc-9397-75bd-9058-b8e5c62cc5c9`
- Link pool: 64 links
- Route-health override: false
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 167.33 | 2008 | 0 | 8 | 46.5 | 68.0 | 81.7 | 101.7 | 113.7 |
| 16 | 146.33 | 1756 | 0 | 16 | 105.4 | 196.1 | 241.0 | 312.5 | 349.8 |
| 32 | 130.50 | 1566 | 0 | 32 | 240.2 | 432.6 | 505.6 | 559.7 | 636.2 |
| 64 | 115.67 | 1388 | 0 | 64 | 504.0 | 906.4 | 1170.9 | 1255.3 | 1265.2 |
| 96 | 103.75 | 1245 | 0 | 96 | 858.2 | 1538.0 | 1709.6 | 1748.1 | 1862.5 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 167.33 journeys/s at concurrency 8 (tested up to concurrency 96).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 61%, `other` 259%, `other-pg` 11%, `redis` 2% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 858 ms → **~858 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 76% free, memory 42% free, PostgreSQL connections 100% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 24% CPU at 103.75/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 167.33 | 28% / 29% | 0.09 | 56% | 0% | 0.0 / 0 | 0.0 | 0.00 | other 284% |
| 16 | 146.33 | 26% / 27% | 0.13 | 57% | 0% | 0.0 / 0 | 0.0 | 0.00 | other 274% |
| 32 | 130.50 | 26% / 27% | 0.14 | 57% | 0% | 0.0 / 0 | 0.0 | 0.00 | other 270% |
| 64 | 115.67 | 26% / 29% | 0.15 | 58% | 0% | 0.0 / 0 | 0.0 | 0.00 | other 273% |
| 96 | 103.75 | 24% / 28% | 0.14 | 58% | 0% | 0.0 / 0 | 0.0 | 0.00 | other 259% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 96 at 103.75 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 47
- CPU cores: 16
- Max 1-minute load: 2.38
- Max CPU busy: 35%
- Max iowait: 0%
- Min available memory: 13422 MiB
- Max memory used: 58%
- Max DB backends: 0 (0% of the connection limit)
- Max waiting locks: 0
- Commits: 0
- Rollbacks: 0
- WAL bytes: 0
- Deadlocks: 0

## Notes

- As-deployed profile: the checkout edge accepts 120 pay requests per 60000 ms per source IP; a full journey is multiple requests.
- Nginx is generated at 50 r/s per source IP; Fake Rails is generated at 20 r/s.

## Reproduce

```bash
pg-bench run --env <deploy.env> --profile as-deployed --scenario checkout-e2e --closed-loop --stages ...
```

