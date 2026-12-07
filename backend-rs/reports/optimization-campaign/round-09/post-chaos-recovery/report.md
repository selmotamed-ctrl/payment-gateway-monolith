# Payment Gateway stress benchmark — pg-local-bench

- **Target:** `127.0.0.1` (development)
- **Profile:** `as-deployed`
- **Scenario:** `checkout-e2e`
- **Run:** `pg-bench-20261207145144`
- **Started:** 2026-12-07T14:51:44.587339814+00:00
- **Finished:** 2026-12-07T14:51:50.589369114+00:00
- **Env fingerprint:** `f553ef39f340d284b6a61221b1ae723d52a6b968e57be0780a182e070d453808`

## Readiness

- Merchant: `dev-merchant@payment-gateway.local`
- API token id: `01a250fd-4197-7054-9732-f39cd9519b48`
- Link pool: 50 links
- Route-health override: true
- Velocity rules relaxed: false
- Edge limits raised: false
- Fake Rails clean profile: true

Preflight passed.

## Results

| concurrency | achieved/s | success | failure | cutoff | p50 ms | p95 ms | p99 ms | p99.9 ms | max ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 8 | 864.40 | 4322 | 0 | 8 | 8.5 | 10.5 | 12.7 | 149.0 | 209.2 |

`cutoff` is the one request per worker that was still in flight at the window deadline; it is not an error or an admission drop.

## Stress result

- **Max measured throughput:** 864.40 journeys/s at concurrency 8 (tested up to concurrency 8).
- **Resource saturation:** not reached in the tested stages.
- **Limiting resource:** `NONE` — no CPU, memory, connection, lock, I/O, error or throughput threshold was crossed in the tested stages; raise --stages until throughput plateaus or a resource crosses 85%
- **Throughput plateau:** not detected in the tested stages.
- **Network floor:** ~0 ms RTT × 3 requests = 0 ms per journey. Raw p50 8 ms → **~8 ms server-side estimate** (network ≈ 1% of raw p50).
- **Headroom at the reference stage:** CPU 100% free, memory 100% free, PostgreSQL connections 100% free.

## Scaling projection

| Scenario | Projected rate | Basis | Confidence |
| :--- | ---: | :--- | :--- |
| More stages | not a hardware change | Only 0% CPU at 864.40/s and no other resource is above 85%; the host is not close to saturation. Raise --stages until throughput plateaus or CPU, memory, connections or locks cross the threshold. | high |

These are model-based projections from the measured resource point and per-tier CPU shares, not measurements on larger hardware. The ledger remains single-primary; PostgreSQL WAL and lock contention are the usual first limits after CPU.

## Resource use per stage

| concurrency | achieved/s | CPU avg/max | load/core | mem max | DB conn max | locks avg/max | commits/s | WAL MB/s | hottest tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 864.40 | 0% / 0% | 0.00 | 0% | 0% | 0.0 / 0 | 0.0 | 0.00 | - |

CPU/load/DB are sample averages (CPU max is the peak 1 Hz interval); locks are waiting `pg_locks` rows. Per-service CPU is in `resources.csv` and `summary.json`.

## Latency (secondary)

Raw journey latency is payer-perspective and includes ~0 ms of network RTT per request. Use the stress result above for capacity decisions; use this section only for a payer-experience SLO.

- **Latency-stable point:** concurrency 8 at 864.40 journeys/s (p99 ≤ 2500 ms).
- **First latency breach:** not reached in the tested stages.

## Server during the run

- Samples: 2
- CPU cores: 16
- Max 1-minute load: 15.65
- Max CPU busy: 51%
- Max iowait: 0%
- Min available memory: 11650 MiB
- Max memory used: 63%
- Max DB backends: 43 (17% of the connection limit)
- Max waiting locks: 0
- Commits: 28902
- Rollbacks: 0
- WAL bytes: 145435962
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

