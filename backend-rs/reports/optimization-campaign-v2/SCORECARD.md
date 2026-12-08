# Campaign 2 Scorecard (`ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V2.md`)

> **Durability Invariant:** PostgreSQL 18.6 `synchronous_commit = on`, `fsync = on` at all rounds.  
> **Host:** Intel Core i5-14400F (10C/16T), 31 GiB RAM, Garuda Linux, Valkey 9.1.2.

| Round | Build | W1 E2E Peak (j/s @ C) | W1 p50 / p99 ms | W2 Co-Located C=32 (j/s) | W3 Mixed / Page / Link | W4 Ledger @16 (post/s) | W5 `payment_attempts` HOT% | W6 Idle SQL/s & CPU% | W6 500k `admin.tx.p1` / `search` / `merch.pay` | W8 Adv. (5xx / Panics) | W9 Fresh + SQLite |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| **R0 Baseline** | `fat`-LTO | 1,284.55 @ C=32 (0 err) | 24.3 / 36.8 | 1,234.20 (-3.9%) | 1,991.3 / 32,881.7 / 7,445.6 | 11,174.1 (0.159 ms) | 0.00% (3 / 437,696) | 182.25 SQL/s (0.70%) | 1,863ms / 473ms / 104ms | P1–P4 OK except **36×500 on SU** / 0 panics | PASS (295.4/s) |
| **R1** | `thin`-LTO | 1,247.85 @ C=32 (0 err) | 24.9 / 37.2 | 1,233.40 (-0.06%) | 1,984.9 / 36,398.3 / 7,762.4 | 11,318.9 (0.157 ms) | 0.00% (7/799,613) | 168.00 first / 96.63 steady | 10.96ms / 87.35ms / 2.48ms | 23×500 + 40×409 / 0 panics | not run |
| **R2** | `thin`-LTO | — (worker-only) | — | — | — | 0.00% (unchanged) | 138.93 first / **55.25 steady** (0.40%) | 12.65 / 92.56 / 2.57 ms | 23×500 + 40×409 (fixed in R4) / 0 panics | not run |
| **R3** | `thin`-LTO | — (auth-only) | — | — | — | 0.00% | 55.25 steady / 0.40% | 12.65 / 92.56 / 2.57 ms | MFA guard: 91 vs 180 `users` reads / 90 gated reqs | not run |
| **R4** | `thin`-LTO | — (attempt/guard only) | — | — | — | 0.00% (31→30 indexes, tz dropped) | — | search rare **436→175 ms**, uuid 420→178 ms | **{409:63, 201:1} 0×500** / 0 panics | not run |
| **R5 Midpoint** | `fat`-LTO | **1,344.20 @ C=32** (0 err) | 23.3 / 37.3 | **1,316.95** (+6.8% vs R1) | **2,095.9 / 33,613.7 / 9,006** | **11,670.1** (D1–D5 OK) | 0.00% (30 idx, tz dropped) | **49.00 first / 51.52 steady** (0.70%) | **12.41 / 91.34 / 2.47 ms** | **{409:63, 201:1} 0×500** / 0 panics | **PASS** (283.8/s, 73 migrations) |
| **R6** | `thin`-LTO | **1,303.25 @ C=32** (0 err) | 24.6 / 39.1 | not rerun (link-path code unchanged) | **2,055.4 / 33,419.6 / 7,798.5** | not rerun (ledger unchanged) | 0.00% (30 idx) | **49.00 / 51.58** (0.47%) | **12.29 / 90.94 / 2.62 ms** | **{409:63, 201:1} 0×500** / 0 panics | not run |
| **R7** | `thin`-LTO | — (storage/edge round) | — | **1,296.05** (0 err) | — | — | 0.00% | — | — | WAL zstd `-3 -T1`, mirror temp fixed, multipart 400 / 0 panics | not run |
| **R8** | `thin`-LTO | — (hardening) | — | — | — | — | 0.00% | — | drill cap / stat fail-closed / retry cap / CSV try_get | not run |
| **R9 15m Soak** | `thin`-LTO | — (gauntlet) | — | — | — | — | 0.00% | **15 min: 378.3/s, 340,486/0, p99 6.66 ms**, core 72→128 MB | — | **W8 + SIGKILL in-gauntlet**: 0×500, unbalanced=0/empty=0, 0 panics | not run |
| **R10 Final** | `fat`-LTO | **1,352.70 @ C=32** (0 err) | **23.0 / 33.2** | **1,388.65** | **2,136.9 / 33,767.1 / 11,902.9** | **11,404.3** (D1–D5; 11,842 @32) | 0.00% (30 idx) | **48.45 / 51.52** (0.50%) | **12.61 / 90.45 / 2.60 ms** | **{ok:1, 409:63} 0×500** / 0 panics | **PASS** (393.1/s, 73 migrations) |
