# Gate A — owner decision

Date: 2026-12-23 (round 3). Decided by the owner after Review 1, the A13 surprise test, Phase 2 prototypes, all seven reader transcripts, and Review 2.

## Decision

**Choose L5 — "Grow the Machine — The Part Wall" as the single base concept.**

Keep one coherent concept (the growing shadow wall, pain tags, dashed missing-part outlines, solid plaques, brass pin, all 18 outlines open). Graft only these teaching disciplines from the other prototypes where they strengthen L5 without turning it into a layout merge:
- from **L4**: definitions on demand (term click/popover, no giant front-loaded glossary wall) and the habit of predicting before checking opened records;
- from **L1**: keep one carried 125.0000 LYD payment thread through Case A so the tester sees the same money's history grow.

Do not mix L4/L1 headers, layouts or page structures into L5. Phase 3 authors every L5 screen and all text from scratch under this concept.

## Why L5 against the intents

| Intent | How L5 wins |
|---|---|
| I1 knows nothing | The wall starts at shop → gateway → bank and every part appears only when a named pain requires it; home-only readers all answered what the system does, who takes part and the six promises. The first desktop screen already shows the wall, where you are, and one primary start action. |
| I2 complete first | It covers all 18 areas, A13 in full, Case A and Case B with all truth facts; the remaining text errors (journal split, menu labels, status wording) are copy/data corrections, not missing content. |
| I3 UAT never acts | Review 2 verified zero 4.5 violations in L5: only navigation, folds, term definitions, prediction radios, copy buttons and hash routing. No pass state is stored locally; Phase 4 reads real server state. |
| I4 both ways | Every preparation has a by-hand path first and a Data Lab tab one click away; where no Data Lab action exists (A13) it says so and why. |
| I5 real difference | Unit of learning is a missing part and the pain it causes; the tester predicts the missing part, then finds it in the running machine. Wall grows and always shows where you are. This is a different order, object and mental work from L1's carried week and L4's backward diagnosis. |
| I6 whole system | The wall is one picture that grows; all 18 outlines stay visible and open in any order, nothing locked; A13 adds the vault and time machine on the same wall. |
| I7 pool beyond | Chosen from 10 rated forms as the unlikely mechanic's shadow board (Part Wall); not a numbered list or card grid of features. |
| I8 gates followed | Lanes stopped at each gate; surprise test and do-it readers were independent; this choice is the owner's. |
| R9 new and teaches better | Highest teach-back consistency (L5 reader 11 pass / 1 partial) and the strongest spatial "where am I / what is missing / what does this pain mean" model. |

Review 2's independent recommendation agrees: L5 as base, L4 runner-up (its Home Reading Key is ~3.8k words and pushes the main explanation 4–23 screens down), L1 runner-up (needs the most Home trimming and has the most stale live step text).

## Mandatory corrections to carry into the Phase 3 build plan

### Concept/prototype defects found in Review 2
- Fix L5's literal `[object Object]` rendering (the 6th `act()` argument object passed as a string at `agent5/L5/index.html:420-423,803-808`).
- Correct the Case A ledger story: the real 5 lines are **debit** `GATEWAY_CLEARING` 125.000 and `GATEWAY_FEE_EXPENSE` 1.500; **credit** `MERCHANT_WALLET` 121.250, `PLATFORM_INCOME` 3.750, `GATEWAY_FEE_ACCRUAL` 1.500; total debit = credit = 126.500. Never say the shop receives 125.0000; the shop receives 121.250 after the 3.750 commission.
- Home: keep all 18 outlines open, but reduce unexplained acronyms in wall cards (KYB, POS, AML, MFA, CSRF, mTLS, KMS, SLA, shards, outbox, etc. — gloss them or write plainer words), make the mobile rail chips usable, add a back-to-top/jump affordance, and fix the card-nested term click bug (four dotted terms inside wall cards currently navigate away while opening the definition). Keep the plain explanation and one start action in the first screenful at both widths.
- Use definitions on demand; do not add a giant glossary wall.

### Live-app mismatches and truth corrections the new UAT must state honestly
(from Review 2 and transcripts; Phase 3 must re-check live before printing labels)
- Admin menu labels: **Governance → AML Cases** (not "AML & Compliance"), **Operations → Backups**, **Operations → Object & Asset Storage**, **Transactions & Webhooks** (not "Transactions"). Verify every quoted label against the running built app; where not verified, instruct by direct route and mark NOT VERIFIED.
- `Seed demo workspace` is idempotent and does not create fresh links on a used workspace; re-runs need merchant `Reset my sandbox data` then `Seed demo workspace`, or the Admin `Seed demo` path; `Create link` in merchant Sandbox Links currently fails `403 APP_SCOPE_VIOLATION`. UAT must give an exact repeatable fresh-link procedure (or a working Data Lab action).
- Checkout Edfali initial form currently shows **Verification code \*** as required on the same screen as Mobile number; pressing Pay Now without it sends no request. Either fix the UI/flow in a product work package or write the exact real step (enter OTP in both fields). Attempt ID/reference are not visible on the OTP screen; UAT must say where to get them (network response or fix the screen).
- Confirm timeout can show attempt `UNKNOWN` or `VERIFYING` (poller race during the 20 s call); step logs always show `SUBMIT HTTP 504 UNKNOWN`. New UAT and Phase 4 read-only checks must accept both unresolved states as "no charge yet" while proving Fake Rails transaction `AWAITING_ACTION`/held and 0 journal entries; never teach only UNKNOWN if live can show VERIFYING. If Phase 4 fixes the poll race, document it; otherwise teach both honestly.
- `/api/v1/return/<ref>` 302s to dead `http://localhost:5103/pay/status`; opening `:8083/pay/status` manually also fails "Network error" because the status page calls the same redirect endpoint and is blocked by CSP. The old workaround does not work. Fix this in Phase 4 product work packages (return redirect base URL rendering and a JSON inquiry path for the status page) and test; until fixed, UAT must not claim a Payment Complete screen.
- Fake Rails: `/ready` returns portal HTML through Nginx (dashboard shows `Degraded`, `Service readiness unavailable`) until the Nginx proxy fix; rail presets are inside per-rail **Edit scenario** drawer plus **Save scenario**; top presets are **Global presets** affecting all rails. Fix the `/ready` proxy and teach exact labels.
- AML case detail returns 500 (`ref_type` missing `::text`); case-ref search returns 0 for `AML-00021565`; operator-cases detail 404 is expected. Fix detail 500 and search mapping in Phase 4.
- Merchant portal payments UI shows `Created` only (does not display `AML_HOLD`); the merchant API row has `substatus:"AML_HOLD"` and no confidential keys. Teach this truthfully (do not invent a UI badge); if a read-only witness is used, it must state the API row, not a non-existent UI label.
- Merchant owner Maildev sign-in codes and MFA can rate-limit after repeated retries; describe the fresh-email check and cooldown honestly.
- Sandbox merchant display names are `Sandbox Merchant 01a292ae` etc.; `Sandbox Store & Employee Training` is the application name. Fake Rails Approve from the portal is one click, from Admin modal has a 3-item checklist.

### Required product/deploy work packages in the Phase 3 plan
Plan must include exact work packages (with Rust tests) for every product/deploy defect needed for honest UAT:
1. AML case detail `ref_type::text` cast (and case-ref search mapping if included in UAT instructions).
2. `CHECKOUT_FRONT_BASE_URL` rendered by deploy plan/service env (matching real checkout URL for this local test server) and the checkout status page / `/return` JSON-vs-redirect contract so `Payment Complete` works.
3. Fake Rails Nginx `/ready` proxy (and any health/readiness link used by UAT).
4. Any checkout initial OTP field UI fix chosen by Phase 3 (or explicit UAT wording if left as-is).
5. UAT deployment provisioning: new UAT service env/LoadCredentials/operator test account (`uat.operator@pg.dev` or equivalent non-confidential OPERATOR), server-side admin/merchant/Fake-Rails sessions for Data Lab and read-only checks, no secrets in browser/logs, redaction of stored output.
6. Data Lab rebuild: every capability defined in the new UAT must work end to end on the deployed test server (no cargo/repo/CLI-paste/tokens in browser). Root causes from `_datalab.md` must be fixed: server-side preparation actions (Case A prepare/reset/fault; Case B confidential case lookup/read-only; any area preparation/read-only checks), real dry-run preflight that fails honestly, planed SANDBOX-only PG access if scoped resets remain, and deletion or honest removal of any old action that cannot work. Every action tested end to end.
7. Server-side pass/fail read-only verifiers for steps where possible (from real DB/API state), with explicit "NOT VERIFIED" when a server-side check cannot be run.
8. R8 cleanup (boundary below).

### R8 boundary (owner decision)
- Remove all TypeScript-to-Rust migration-parity **UI, scripts, docs and tests**: UAT parity artifacts, `backend-rs/PARITY.md`, `backend-rs/DEVIATIONS.md`, `backend-rs/tests/parity/`, `backend-rs/tests/parity-fixtures/` (after moving/replacing the planner fixture), `pgctl cutover` command/module, `scripts/dev-cutover-to-rust.sh`, `docs/runbooks/dev-cutover-to-rust.md`, dormant `crates/pg-upstream/src/shadow.rs` and its exports, `backend-rs/IMPLEMENTATION_TRACKER.md` (frozen port tracker), `design/14-rust-port/**` historical port docs (update design README/source map), and unreferenced port-era B/C compatibility fields where safe (phase plan lists exact lines).
- Rewrite/rename the six `*_parity.rs` tests and planner fixture into Rust-owned contract tests under Rust-owned names; do not lose assertions. Add the missing Rust replacements before deleting: admin/merchant `SERVER_PDF` 501 tests, live-PG outbox read-model projection test, Rust-owned route catalog/policy test replacing `inventory_parity`, planner expected-plan fixture.
- Frozen product golden fixtures (`tests/golden-vectors/MANIFEST.sha256`) stay byte-identical unless a specific cleanup genuinely requires touching them; if `ts_origin`/route-inventory metadata removal would require changing pinned hashes, document the exact reason and update the manifest with owner approval. Active docs/READMEs/comments/tests citing removed parity docs or DEV-xxx migration framing are updated to standalone Rust rationale. Keep real money/backup/storage parity (ledger shard parity, backup manifest/balance parity, object-storage parity, Companion simulator parity, product `SERVER_PDF` 501 contract) and historical append-only `TRACKER.md` entries.
- Add positive guards in UAT/tests that no migration-parity UI, labels (`PARITY`, `RUST_501`, `DEV-###`, `RustParityStatus`), or scripts remain.

### Arabic scope (owner decision before Gate B)
- New UAT authored tutorial body is **English only**, matching the concept-stage decision and the existing product pattern; the UAT application chrome/navigation/control labels stay bilingual **English + Arabic** in sync (including RTL layout for chrome/nav and key labels such as Next/Back/Copy/Close/Home/Search/Reset). This is the owner-approved scope for this build; full Arabic translation of the new tutorial prose is a documented follow-up decision, not silently dropped. Record it in `build/plan.md` and `project-design/TRACKER.md`.

## Gate A status

**Closed.** L5 selected. Next: Phase 3 build plan.
