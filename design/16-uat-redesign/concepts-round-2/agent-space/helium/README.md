# Payment Gateway UAT Redesign — Concepts Round 2 (Gate A Packet)

**Status:** Gate A decision packet — **STOPPED**. No concept selected, no `plan.md`, no product edits.
**Author model:** Gemini Helium (XHigh) · **Sources:** `backend-rs/` @ `135f1570`, `deploy/deploy.local.env` (keys & non-secret ports only).

## 1. Unverified Items, Audit Conflicts & Open Risks

- **Cold-reader caveat:** Same-family reader (`research` subagents inheriting Gemini Helium (XHigh)) — **human spot-check recommended**. Canary screen failed cleanly (see [SUMMARY.md](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/cold-reads/SUMMARY.md)).
- **`NOT VERIFIED` live runtime items (sandbox lacks host loopback access):** live listening ports, PostgreSQL `summarize_wal` current value, DB row counts, Fake Rails nginx `/ready` SPA HTML bug, and live `0/27` Data Lab execution failures on `:5299`. Code-level root causes are verified in [reconciliation.md](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/reconciliation.md).
- **Key conflicts resolved (`1214/` vs `helium/` vs live `backend-rs/`):**
  - **Operator case types:** `1214` = 66, `helium` = 17 → **Rust = 67 API `def!` / 62 worker-emitted** (`operator_cases.rs`; `pg-workers/src/cases.rs`).
  - **DB migrations:** `1214` = 83, `helium` = 84 → **83 dirs + `migration_lock.toml` = 84 entries**.
  - **Workers:** **29** in `WORKER_DISABLE_ALIASES` (`RetentionWorker` off) **+ `SandboxRefundRecoveryWorker`** (`worker_runtime.rs:1610`).
  - **`payment.authorized` / `payment.captured`:** `1214` (`U-009`) & `helium` claim no direct producer → **Rust HEAD `135f1570` DOES emit both** in `pg-flow-engine/src/adapters/store.rs:1305` (deployed checkpoint `v0.1.0-e16019f1` lags HEAD).
  - **Confirmed limits UAT must teach honestly:** `XLSX_PARSER_UNAVAILABLE`, manual storage `rewrap`/`av-scan` implemented, CBL `PROVISIONAL` (`REPORT_SCHEMA_NOT_CONFIRMED`), `SERVER_PDF` `501`, mock `run-suite`, Sandbox dispute UI `WON`-only, `velocity_rules` lacks `name`/`code`, no Admin AML Sandbox mirror, Data Lab bundle/env/alias bugs (`service_uat.rs:58-126`, `dataControl.ts:142`), stale `localhost:5101-5104` URLs (`db.ts:31-34`).
- **Remaining post-Gate-A micro-polish noted by cold readers:** remove insider `#home` notes (`Migration parity removed`, `29+1`, `63 checks retained`, `Gate A`), expand `MLRO`/`KYB`/`CBL`/`PAN`/`AML`, cite DevTools header name for idempotency key, note Live AML case-ID sourcing, tighten C2 `#home` so `SYS-16` sits above `900px`, add green-node legend in C3 `#home`, add `Merchant` column in C4 `#home`, and fix C1–C4 minor noun nits.
- **Project-design check:** `scripts/project-design/check.ts` will flag unmapped `design/16-uat-redesign/**` docs once planning begins; intentionally untouched here.

## 2. Prior Cliché Post-Mortem (`1214/` & `helium/` Traps Banned)

- `1214` A/B/C shared one 5-decision sequence & 6-block copy contract (B vs C differed by just 49 bytes).
- All 6 prior HTML prototypes included simulated auto-action buttons (`"Make Fake Bank go silent"`, etc.).
- All 6 prior prototypes had `0` hash routes (single-case drop-ins, no `#home` → `#case-a` → `#case-b`).
- `helium` hid Q4 failure paths below `900px` and gave the wrong choice a brighter border.
- `1214` blew past Gate A into ~654 KB of post-Gate-A plans/WPs/gates.
- Prior copy drifted across nouns (`money/notebook/ledger/journal_entries`) and `LYD` precision (`25.000` vs `25.0000`).

## 3. Concept Comparison Matrix

*Shared data: `glossary.json` (16 canonical entries) + `system-index.json` (16 domains / 60 caps, migration parity excluded; 6 Rust contract tests & 63 checks retained). All pairwise Zwicky Hamming distances: **6/6**. All static/Chromium checks: **PASS** ([checks.txt](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/checks.txt), `0` overflow incl. RTL, `0` duplicates, `0` auto-actions, `0` console errors).*

| Concept | Zwicky & 1-Line Philosophy | Stops 1 / 2 / 3 | Surface Words (`A` / `B` / `H` main) | Auto-Act / Divergence | Template Scale & Strained Domains | Cold Read (`A` / `B` / `H` · Canary) | Main Risk | Prototype & Shots |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **1. Dual-Book Clearinghouse** | `(1,1,1,1,1,1)` Reconciles internal book vs external truth across a boundary. | Register (16) → Bilateral Wire → Access Boundary | `312` / `282` / `401` (zones pass) | `0` · `51.4KB`, `bilateral:grid`, depth `8`, `1` box | Low-Med (1 two-col schema); strains static config/academy docs | **PASS / PASS / PASS** · Canary FAIL | Left/right split feels forced on pure config checks | [index.html](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/concept-1-clearinghouse/index.html) · [A](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-1-clearinghouse/case-a.png) · [B](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-1-clearinghouse/case-b.png) · [H](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-1-clearinghouse/home.png) |
| **2. Falsification Docket** | `(3,3,3,3,3,3)` Trust no guarantee until read-only state corroborates it. | Claim Table (16) → Claim A → Claim B | `281` / `239` / `308` (zones pass) | `0` · `41.4KB`, `docket-body:block`, depth `6`, `0` boxes | **Lowest** (1 table/claim schema); fits **all 16 domains** evenly | **PASS / PASS / PASS** · Canary FAIL | Less visual intuition for async ordering | [index.html](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/concept-2-docket/index.html) · [A](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-2-docket/case-a.png) · [B](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-2-docket/case-b.png) · [H](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-2-docket/home.png) |
| **3. Safety Interlock Bench** *(wildcard)* | `(2,2,2,2,2,2)` Safety circuit whose relays refuse to close until preconditions match. | 5-Bus SVG (16) → 4-Relay A → 4-Cutoff B | `272` / `248` / `253` (zones pass) | `0` · `46.6KB`, `console-split:grid` + SVG, depth `8`, `0` boxes | Med (SVG node/relay array); strains prose-heavy guide/academy | **PASS / PASS*** / **PASS** · Canary FAIL | Electrical metaphor may obscure plain payment nouns | [index.html](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/concept-3-interlock/index.html) · [A](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-3-interlock/case-a.png) · [B](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-3-interlock/case-b.png) · [H](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-3-interlock/home.png) |
| **4. Telegraph Event Tape** *(wildcard)* | `(5,5,5,5,5,5)` Ordered actor event tape where silence pauses without guessing. | Actor Matrix (16) → Tape A → Tape B | `302` / `287` / `205` (zones pass) | `0` · `44.5KB`, `shell:grid` + lanes, depth `9`, `0` boxes | Med-High (matrix + lane schema); strains non-temporal config/backups | **PASS / PASS*** / **PASS** · Canary FAIL | Extra chrome (`50` controls on Tape A); dark mode polarizing | [index.html](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/concept-4-tape/index.html) · [A](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-4-tape/case-a.png) · [B](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-4-tape/case-b.png) · [H](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/concepts-round-2/screenshots/concept-4-tape/home.png) |

*\*Passed on fresh blind re-test after cold-read fixes. All 4 share 0 copied HTML/CSS/JS; each runs one data-driven template per Diátaxis depth layer.*

## 4. R2–R6 & R9 Fit + Non-Binding Recommendation

- **R2–R5 (clarity, folds, zero clutter):** **Concept 2** is calmest and scales across all 16 domains with lowest maintenance; **Concept 1** teaches internal-vs-external payment reality fastest; **Concept 3** gives the cleanest SVG system map (`#home`) and unmistakable pass/fail states; **Concept 4** excels on async timing gaps (`UNKNOWN`).
- **R9 (fresh teaching device):** **Concepts 3 & 4** are furthest from conventional docs; **Concept 1** hits the strongest balance of novelty and domain truth.
- **Non-binding recommendation:** Consider **Concept 1 (Dual-Book Clearinghouse)** with **Concept 2's** hairline index style for pure config/academy domains — or **Concept 2** alone if maintenance simplicity dominates. **Not approved — human chooses.**

## 5. Decisions Needed From Human at Gate A

1. **Concept choice:** Select Concept **1**, **2**, **3**, **4**, or a specific hybrid to advance to Round 2 planning.
2. **Copy-to-clipboard helpers:** Permit copying opaque IDs/CLI commands (no hidden mutation) post-Gate-A?
3. **Read-only live `GET` polling:** Permit passive `GET` checks to auto-populate Challenge-and-Response rows post-Gate-A?
4. **One-click session handoff:** Ban strictly (zero-auto-action) or allow outside payment flows?
5. **Prototype fixture toggle:** Confirm `PREVIEW FIXTURE — NOT LIVE` labeled static state viewers are acceptable in design prototypes.
6. **EN/AR scope:** Chrome-only Arabic (`1214` Q-003) or full EN/AR body copy (`AGENTS.md` sync invariant)?
7. **R1 reuse & product limits:** Confirm whether legacy Data Lab IDs, factual provider identifiers, and new fixtures may be reused (or replaced), and whether documented limits (`XLSX`, `PROVISIONAL` CBL, `SERVER_PDF`, `WON`-only dispute UI, no AML Sandbox mirror) stay taught honestly vs. queued as product changes.
