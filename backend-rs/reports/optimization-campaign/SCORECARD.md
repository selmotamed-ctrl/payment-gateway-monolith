# Optimization Campaign Scorecard

| Round | Build Profile | W1 Peak Checkout (j/s @ C) | W1 p50 / p95 / p99 (ms) | W3 Checkout Page (req/s @ C) | W4 Ledger S1 (post/s) | W4 App CPU S2 (ms) | Hottest Tier (% CPU) | Top SQL Total (ms) | Invariants | Verdict |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | :--- | ---: | :--- | :--- |
| **R0** | baseline | 173.58 @ C=64 (default FR) | 356.7 / 508.5 / 566.1 | 5,189.00 @ C=32 (1–10 errs) | unmeasured | unmeasured | `core-rs` (163%) | 17,347.1 (`gl_account_shards`) | PASS | BASELINE |
| **R1** | thin-LTO + native | 167.33 @ C=8 (0 errs, FR-bound) | 48.0 / 68.0 / 81.7 | ~28,000+ @ C=16 (0 transport errs) | 4,826.4 @ 32 | unfixed (0.000) | `other/FR` (218%) | 2,410.2 (`route SUM`) | PASS | KEEP |
| **R2** | thin-LTO + native | 121.80 @ C=8 (0 errs, FR+SQL) | 65.3 / 84.9 / 101.5 | 150,819 @ C=16 (61k ok, then cap) | timeout @ 64 | — | `other/FR` (236%) | 246,284.4 (`route SUM`) | PASS | KEEP (fix R3) |
| **R3** | thin-LTO + native | 138.50 @ C=8 (0 errs, FR-bound) | 56.5 / 72.3 / 85.3 | 37,797 @ C=32 (0 errs, 113k ok) | 4,733.2 @ 16 | 0.139–0.186 | `other` (213%) / `core` (480%) | 7,659.4 (`payment_links` ins) | PASS | KEEP |
| **R4** | thin-LTO + native | 369.10 @ C=8 (0 errs) | 20.6 / 31.9 / 46.6 | 37,837 @ C=32 (0 errs, 214k ok) | 4,812.4 @ 16 | 0.140–0.184 | `other` (404%) / `core` (440%) | 11,372.6 (`payment_links` ins) | PASS | KEEP |
| **R5** | **fat-LTO + native (Midpoint)** | 317.30 @ C=8 (0 errs, FR-bound) | 23.7 / 42.9 / 51.2 | 38,368 @ C=32 (0 errs, 115k ok) | 4,783.9 @ 16 | 0.159–0.205 | `other` (330%) / `core` (303%) | 12,209.4 (`gl_account_shards`) | PASS | MIDPOINT |
| **R6** | thin-LTO + native | **880.30 @ C=32** (0 errs, CPU-sat) | 35.1 / 44.8 / 80.8 | 33,247 @ C=32 (0 errs, 185k ok) | 4,481.4 @ 32 | 0.141–0.188 | `PG` (789%) / `core` (299%) | 41,199.7 (`payment_attempts` ins) | PASS | KEEP |
| **R7** | thin-LTO + native | 861.50 @ C=64 (0 errs, partial pre-reboot) | 11.3 / 15.1 / 19.2 (C=8) | — | — | — | `PG` / `core` (88% host) | — | PASS | KEEP |
| **R8** | thin-LTO + native | **1,244.50 @ C=32** (0 errs, 56k ok, CPU-sat) | **25.1 / 30.7 / 37.4** | **34,205 @ C=32** (0 errs, 205k ok) | **11,876.4 @ 16** | **0.051–0.140** | `PG` (776%) / `core` (326%) | 60,735.3 (`payment_attempts` ins, 96k calls) | PASS | **KEEP (+41% W1, 2.65× W4)** |
| **R9** | thin-LTO + native | **1,259.30 @ C=32** (0 errs, 102.6k soak ok) | **24.5 / 30.2 / 50.2** (`p99.9` 126ms) | — (soak + chaos round) | — | — | `PG` (796%) / `core` (352%) | 35,705.9 (`payment_attempts` ins, 59k calls) | PASS | **KEEP (soak/chaos PASS, outbox -39×)** |
| **R10** | **fat-LTO + native (Final)** | **1,334.20 @ C=32** (0 errs, 89.4k ok, CPU-sat) | **23.5 / 28.7 / 33.1** (`8.3 / 10.1 / 12.2` @ C=8) | **37,736 @ C=32** (0 errs, 762.6k ok) | **11,272.2 @ 16** | **0.088–0.170** | `PG` (738%) / `core` (318%) | 92,935.1 (`payment_attempts` ins, 152k calls) | **PASS** | **FINAL (`7.69×` W1, `2.36×` W4 vs R5, 0 errs)** |
