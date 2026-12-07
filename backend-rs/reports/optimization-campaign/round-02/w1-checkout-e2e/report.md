# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261207095757`
- **Started:** 2026-12-07T09:57:58.068809066+00:00
- **Finished:** 2026-12-07T09:58:50.507538050+00:00
- **Env fingerprint:** `55b7f036c7187ab16601d38066663001576de7b9b4d5a9f1e0db866d972b3941`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a24ff0-4ab6-76e3-bd1d-a24db982e67a`
- Link pool: 40 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 121.80 | 1218 | 0 | 8 | 65.3 | 84.9 | 101.5 | 130.7 | 130.9 |
| 16 | 117.00 | 1170 | 0 | 16 | 133.6 | 174.2 | 201.3 | 242.8 | 284.7 |
| 32 | 105.60 | 1056 | 0 | 32 | 292.0 | 373.4 | 438.0 | 488.6 | 489.8 |
| 64 | 99.80 | 998 | 0 | 64 | 604.2 | 774.0 | 926.1 | 1184.4 | 1190.3 |
| 96 | 90.20 | 902 | 0 | 96 | 966.8 | 1244.6 | 1461.3 | 1633.9 | 1697.7 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 121.80 journeys/s at concurrency 8 (tested up to concurrency 96).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** yes — concurrency rose while completed throughput stayed flat, which is the practical max for this host.
- **Per-tier CPU at the reference stage:** `core` 39%, `other` 236%, `other-pg` 10%, `redis` 2% (percent of one core; the host has 16 cores).
- **Hottest tier:** `other`.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 967 ms → **~967 ms server-side estimate** (network ≈ 0% of raw p50).
- **Headroom at the reference stage:** CPU 80% free, memory 33% free, PostgreSQL connections 83% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 20% CPU at 90.20/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 121.80 | 21% / 24% | 0.10 | 65% | 17% | 0.0 / 0 | 3887.9 | 11.92 | other 220% |
| 16 | 117.00 | 20% / 21% | 0.12 | 65% | 17% | 0.0 / 0 | 3096.4 | 9.37 | other 209% |
| 32 | 105.60 | 19% / 20% | 0.12 | 66% | 17% | 0.0 / 0 | 3092.9 | 8.93 | other 202% |
| 64 | 99.80 | 19% / 20% | 0.18 | 66% | 17% | 0.0 / 0 | 3044.7 | 8.82 | other 200% |
| 96 | 90.20 | 20% / 22% | 0.28 | 67% | 17% | 0.0 / 0 | 3018.6 | 8.52 | other 236% |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 96 at 90.20 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 35
- CPU cores: 16
- Max 1-minute load: 4.50
- Max CPU busy: 26%
- Max iowait: 1%
- Min available memory: 10435 MiB
- Max memory used: 67%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 162301
- Rollbacks: 0
- WAL bytes: 524050929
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

