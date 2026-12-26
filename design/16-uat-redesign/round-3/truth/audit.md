# Phase 0 audit — findings with evidence

Truth source: Rust source in repo HEAD `135f1570` + running local test server `payment-gateway-local-test` (deployed release `v0.1.0-e16019f1`, schema 54, 83 migrations), 2026-12-22 19:53–20:12 UTC. Detailed evidence lives in `_system-map.md`, `_areas-draft.md`/`areas.md`, `_testenv.md`, `_datalab.md`, `_inventory.md`, `_newcomer.md`, `case-a.md`, `case-b.md`, `terms.md`. No secret values are recorded in any truth file.

## 1. Verification of the Phase 0 leads (from the plan appendix)

| Lead | Verdict | Evidence |
|---|---|---|
| Current UAT has ~18 acts / 80 steps / ~550 checks; manual ticks; no direct links | **Confirmed** | `/api/health` catalog `totalActs:18, totalSteps:80, totalChecks:550`; newcomer D4 showed all URL forms land on Dashboard and `window.location` never changes. |
| Data Lab 27 actions, 0 working as deployed | **Confirmed, stronger** | `_datalab.md`: all 27 dry-runs green; 0/27 live work with catalog defaults; one action (`sbx-seed-demo`) works only with pasted valid UUID + dev-admin JWT. Exact failure categories below. |
| Released service ships without repo or cargo (`pgctl/src/service_uat.rs`) | **Confirmed** | `service_uat.rs:58-90` packages only `uat-studio/{package.json,server,catalog,dist}` + `scripts/local-mail-sink.py`; UAT unit (`service_uat.rs:103-120`) has no environment/credentials, `ProtectHome=true` hides cargo; deployed `/opt/pg-uat/current` verified. |
| No server-side credentials; request shapes drifted; reset SQL invalid; dry run always success; one seed action not allowlisted | **Confirmed** | `_datalab.md` §2–§3: `dataControl.ts:464-475,628-634,1131-1133` read browser-supplied tokens/DB URL; `service_uat.rs` has no env; `sbx-seed-history` sends `days` while core accepts `count`; `sbx-reset-merchant` calls nonexistent path; `sbx-reset-global` sends `confirm:true` while core requires `"RESET SANDBOX"`; PG reset SQL uses invalid enum literals (`APPROVED`,`PENDING`) and hits FK restrict; dry-run returns hard-coded `ok:true` (`dataControl.ts:1367-1391`); `cli-seed-sandbox-providers` has no allowlist recipe (`ACTION_NOT_ALLOWLISTED`). |
| Stale `localhost:5101-5104` in `uat-studio/server/db.ts`; real ones in `deploy/deploy.local.env` | **Confirmed** | `db.ts:30-48` defaults and seeded runs both `localhost:5101..5104`; actual nginx portals: admin `8080`, merchant `8082/8085`, checkout `8083/8086`, Fake Rails `8447`; UAT probe returns 11/15 (4 frontends unreachable). |
| Fake Rails nginx returns web page instead of `/ready` | **Confirmed** | `https://127.0.0.1:8447/ready` → 200 HTML SPA; backend `:4104/ready` → JSON; nginx proxies `/health` but not `/ready` (`backend-rs/crates/pg-deploy-plan/src/nginx.rs:2190-2196`). `/control` also not proxied on 8447. |
| Delta backups need PostgreSQL `summarize_wal=on` | **Confirmed live** | Latest scheduled delta failed `2026-12-22T07:33:19Z` with `delta backup needs summarize_wal = on ... (it is "off")`; `postgresql.auto.conf` persisted from an earlier manual fix but lost/not active? See `_testenv.md` §Blockers #5. |
| Reported sizes: 672 core routes, 14 payment states, 20 bank families, 10 roles, 16 areas, 60 capabilities | **Confirmed with counting notes** | 672 routes (`routes-policy.json`), 14 attempt states, 20 provider families, 7 admin roles + 3 merchant roles, 18 draft areas (including support tooling) / ~60 capabilities in `coverage-matrix.md`. |
| Product limits to teach honestly | **Confirmed** | Excel statement parsing unavailable (`XLSX_PARSER_UNAVAILABLE`), server PDF 501 (`SERVER_PDF_NOT_CONFIGURED`), regulatory baselines provisional (filing refused until confirmed), sandbox dispute simulator WON/LOST notes only; Google OAuth and SMS disabled locally; official provider sandbox flag false; external DR/labs unverified. |
| Deployed release older than repo head | **Confirmed** | Deployed release `v0.1.0-e16019f1` (commit `e16019f1`, 2026-12-20) is an ancestor of repo HEAD `135f1570` (2026-12-22) by 1 commit/69 files; UAT and portal bundles match HEAD. |
| Earlier agents could not reach test server; live claims unchecked | **Resolved** | This host *is* the test server (`deploy/deploy.local.env` all `127.0.0.1`); everything in this truth pack was checked live unless marked NOT VERIFIED. |

## 2. Product / test-server findings (evidence-backed)

### Blocking or high severity

1. **AML case detail route 500s (blocks Case B drawer).** `GET /api/v1/admin/aml/cases/:id` → 500. Core log: `AML row could not be decoded column="ref_type" error=... Rust type String ... incompatible with SQL type "JournalRefType"`. Source: `backend-rs/bins/core-rs/src/routes/admin_aml.rs:1204` selects `ref_type` without `::text`; `:1214` decodes `String`. List endpoint works. Evidence: `case-b.md`, `journalctl -u pg-core-back`.
2. **Old UAT Data Lab is non-functional on deployed server (0/27 live).** Root causes and per-action fixes in `_datalab.md` §2–§3:
   - no repo/cargo/bun workspace in bundle + no credentials/env in unit → all 13 CLI/verification actions fail;
   - Sandbox API actions need pasted JWT, invalid default ID, wrong route/body (`days` vs `count`, `/reset` vs `/merchants/:id/reset`, `confirm` boolean vs string);
   - Fake Rails actions 401 (no control token in UAT) and wrong presets/rails (`MDF`, `timeout`, etc. vs `edfali` + `healthy/clean/flaky/timeout_on_confirm/outage`);
   - PG scoped resets need pasted DB URL and contain invalid enums/FK-restrict defects;
   - dry-run is hard-coded success and action logs leak a one-time `pg_test_` token.
3. **Checkout return redirect uses dead `http://localhost:5103`.** `GET /api/v1/return/<ref>` → 302 `http://localhost:5103/pay/status?...`; no listener on 5103. `checkout-edge` config default `DEFAULT_CHECKOUT_FRONT_BASE_URL` (`backend-rs/bins/checkout-edge/src/config.rs:44`) used because `pg-deploy-plan::service_env` does not render `CHECKOUT_FRONT_BASE_URL`. Real checkout portal: `:8083` public / `:8086` LAN. Evidence: `case-a.md`, `_testenv.md`.
4. **Old UAT links use dead `localhost:5101-5104` and never tell the tester the real portal URLs/accounts.** All Home/step links are dead; Run Settings has stale URLs; Probe 11/15. Newcomer D1–D3, D6, D7, D18, §6 #1–#2.
5. **`initiate` response reports `status:"SUCCEEDED"` while the attempt is `AWAITING_CUSTOMER`.** Raw response `/tmp/opencode/initiate_resp.json` vs DB/`GET /logs/<id>`. Misleading status label in checkout initiate contract (source `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs`); must fix or explain clearly.
6. **Admin attempt inquiry doesn't support Sandbox attempts.** `POST /api/v1/admin/attempts/:id/inquire` → 404 `PAYMENT_ATTEMPT_NOT_FOUND` for a Sandbox attempt; public `/return` inquiry works. UAT Case A needs the payer status page or a Sandbox-aware inquiry.
7. **Fake Rails `/ready` broken through nginx.** See lead table; fix nginx proxy or use `/health` consistently.
8. **Admin Fake Rails Chaos screen exposes only Healthy/Flaky/Outage presets.** `admin-front/src/pages/sandbox/fake-rails/index.tsx:229-233` vs full 5 presets in Fake Rails portal/API (`fake-rails-front/src/utils/labels.ts:27`, `chaos.rs:1232`). UAT Case A directs testers to Fake Rails portal Scenarios & chaos.

### Medium/low / UAT content gaps (from newcomer + inventory)

9. **Old UAT has 18 acts / 80 steps / 550 checks but most are manual tick-boxes; no product flow/UI/Data Lab execution is tested** (`_inventory.md` §1.7, tests = 11 pass / 7,168 expectations structural).
10. **Old UAT opens polluted/mid-story**: default run has 8/80 PASSED with empty evidence; CTA jumps to Act 3; `run-staging-default` points at same URLs; Compare reports false mismatches and export says `CONDITIONAL GO` at 10% (`_newcomer.md` §6 #3, D14–D16).
11. **Old UAT assumes/teaches internal migration terms**: `DEV-xxx`, `RUST_501`, `EXACT`, `PARITY`, `HIDDEN WORKERS`, `Rust/ntex`, frozen golden vectors, `live-shadow`; Terms are collapsed in folds and omit critical words (`UNKNOWN`, `sbx_*`, OTP source, Sandbox, AML, CBI/CBL, PITR, etc.). Newcomer §4, §6 #4/#7/#9.
12. **Old UAT wording contradicts real portal labels/routes**: `Sandbox -> Overview` vs real `Sandbox & Fake Rails → Sandbox Overview`; rows not clickable; no `Reset merchant`; `System → Workers` vs `Jobs & Outbox`; `Open Route` goes to localhost; Docs & Academy links are plain non-clickable IDs; Long `systemctl`/`sudo`/`cargo` commands in a browser UAT. Newcomer D5, D7–D10, D19, §6 #8–#10.
13. **No URL state/deep links in old UAT**; reload loses step; no shareable links (newcomer D4). Redesign R2 requires each step openable by direct link and standing alone.
14. **Data Lab logs leak one-time sandbox test token** (`_datalab.md` §1). Redaction must strip secrets (`testToken`, tokens, headers, passwords) from stored output.
15. **UAT API has no loopback auth on 5299** (only nginx basic auth on 8448). If UAT server exposes mutating actions, require auth/origin allowlist + fail closed when binding non-loopback; do not rely only on nginx.
16. **No UAT fixture for Case B operator/merchant accounts after reset**: `uat.operator@pg.dev` did not exist before this session; synthetic merchant owner password unknown until forgot-password/Maildev reset. Need deploy/UAT preparation to ensure these accounts deterministically or document recipe.
17. **Admin AML case-ref search returned 0** for `AML-00021565` while unfiltered list included it (mapping defect or wrong search field); test before instructing search.
18. **Scheduled backup delta fails** (`summarize_wal=off`); dashboards may show failure. UAT backup step should teach diagnostic/fix honestly, not hide.
19. **Redis authenticated check from deploy env returns WRONGPASS** (loaded credential URL likely differs or stale), while Redis is running and core works. Do not make UAT depend on raw Redis auth from deploy env.
20. **Old UAT tests/docs stale counts**: project-design/runbook say 17 acts/70 steps/489 checks/10 tests/6,418 assertions; live is 18/80/550/11 tests/7,168 expectations; stale release references; `tools/live/README.md` references deleted parity test. (`_inventory.md` §1.7/§3/§4.5.)

## 3. R8 inventory headline (full detail in `_inventory.md` §2–§4)

- UAT parity artifacts: `RustParityStatus`, `UatStep.rustParity` (80 blocks), 63 `kind:"PARITY"` checks, `RUST_DEVIATIONS` (9 notes + SERVER_PDF), 26 transcript parity fields, 33 worker `rustStatus`, parity tab/badges/i18n/CSS, `compareRunsParity` fields/classification, Act 18 Scene 18.3 checks c1–c3 (pure DEV reviews), tests asserting deviations/501, README/package descriptions. **Remove/reclassify; keep real product comparison and money/backup/storage parity.**
- Repo-wide migration parity artifacts: `backend-rs/PARITY.md` (113 lines), `DEVIATIONS.md` (1,228 lines), `tests/parity/` + `tests/parity-fixtures/` (20,451 lines), 6 `*_parity.rs` test targets, `pgctl cutover` parity-ledger gate/CLI, dormant `pg-upstream/src/shadow.rs`, `ImplKind::{Ts,Both}`/route-table handover, `ts_origin`/`tsOrigin` provenance (1,945 refs incl. 672 policy + fixtures), route-inventory TS fixtures pinned in `MANIFEST.sha256`, 450 test-attributed Rust fn names across 313 files, docs/project-design/design references. **Phase 3 must choose and document the boundary; do not leave half.**
- Missing Rust replacements before deleting parity docs/tests: admin+merchant report execute `SERVER_PDF` 501 test; outbox read-model live-PG test (DEV-037); Rust-owned route-catalog test replacing `inventory_parity`; planner expected-plan fixture relocation; live WAL-G/Barman lab remains a documented operational gap.

## 4. What is verified vs NOT VERIFIED

**Verified live:** UAT health/catalog/runs/probe, 27 dry runs + live failure/success probes, sandbox seed + Fake Rails scenario/preset + transaction approve + payment timeout/unknown/resolve/replay Case A, AML list/403/merchant row Case B, portal pages HTTP 200/Playwright loads, admin/merchant/dev account logins, DB counts/ledger balance, backup/object-storage admin summaries, mail sink delivery codes/invitations/reset.

**NOT VERIFIED:** direct mTLS health for core/object/backup (no client cert accessible); object/backup running binary hash since start times precede release mtime; Redis authenticated PING; external Google OAuth/SMS; official provider sandbox/attested testing server; external two-host DR/PITR lab; full browser click-through of every portal route; authenticated UAT SQLite file contents (0750 pguat, only API observed).
