# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261207102517`
- **Started:** 2026-12-07T10:25:17.600850605+00:00
- **Finished:** 2026-12-07T10:26:10.440478620+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a25009-5053-751a-84f9-7c8214370aab`
- Link pool: 40 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 138.50 | 1385 | 0 | 8 | 56.5 | 72.3 | 85.3 | 117.0 | 121.1 |
| 16 | 130.50 | 1305 | 0 | 16 | 119.5 | 166.0 | 190.6 | 213.3 | 216.6 |
| 32 | 119.40 | 1194 | 0 | 32 | 258.8 | 370.5 | 395.7 | 496.7 | 513.0 |
| 64 | 104.90 | 1049 | 0 | 64 | 581.3 | 827.8 | 892.1 | 1111.9 | 1126.3 |
| 96 | 91.90 | 919 | 0 | 96 | 968.7 | 1379.4 | 1513.7 | 1774.0 | 1827.4 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 138.50 journeys/s at concurrency 8 (tested up to concurrency 96).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 34%, `other` 187%, `other-pg` 9%, `redis` 2% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 969 ms → **~969 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 80% free, memory 58% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 20% CPU at 91.90/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 138.50 | 20% / 20% | 0.58 | 38% | 15% | 0.0 / 0 | 3702.8 | 13.86 | other 213% |
| 16 | 130.50 | 21% / 24% | 0.53 | 40% | 17% | 0.1 / 1 | 3285.1 | 10.74 | other 214% |
| 32 | 119.40 | 20% / 21% | 0.51 | 40% | 17% | 0.0 / 0 | 3024.2 | 8.92 | other 202% |
| 64 | 104.90 | 19% / 20% | 0.47 | 41% | 17% | 0.0 / 0 | 2937.8 | 8.18 | other 203% |
| 96 | 91.90 | 20% / 23% | 0.43 | 42% | 17% | 0.0 / 0 | 2419.3 | 24.63 | other 187% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 96 at 91.90 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 36
- CPU cores: 16
- Max 1-minute load: 10.15
- Max CPU busy: 25%
- Max iowait: 1%
- Min available memory: 18414 MiB
- Max memory used: 42%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 1
- Commits: 154234
- Rollbacks: 0
- WAL bytes: 705172390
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

