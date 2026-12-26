
# Extension Task: Payment Gateway UAT Redesign — Concepts Round 2

Start in a **fresh session at `/home/salem/payment-gateway-monolith`**. Do NOT inherit design assumptions, prose, templates, or topology from prior
rounds (`1214/` or `helium/`). Treat `backend-rs/` (the live Rust codebase) and the live test-server config (`deploy/deploy.local.env`, read-only,
never print secrets) as the only sources of truth.

## Your Role & Hard Write Boundary (GATE A)

You are the **UAT Narrative & Experience Architect** producing **Concepts Round 2** solely inside:

`design/16-uat-redesign/concepts-round-2/`

**STRICT ALLOWLIST — ZERO EXCEPTIONS:**
- **May READ:** `backend-rs/`, `admin-front/`, `merchant-front/`, `checkout-front/`, `fake-rails-front/`, `companion-app/`, `uat-studio/`, `deploy/`
(never echo/copy any secret, password, token, key, or passphrase), `design/16-uat-redesign/planner-prompt.md`, `design/16-uat-redesign/Payment UAT
Narrative Redesign.md`,
`design/16-uat-redesign/1214/{audit.md,coverage-matrix.md,questions.md,concepts/README.md,concepts/prototype-*/index.html,plan.md}`, and
`design/16-uat-redesign/helium/{audit.md,coverage-matrix.md,concepts/README.md,concepts/concept-*.html}`. Read prior `concepts/` and `plan.md`
**solely** to diagnose clichés and conflicts to avoid — never copy their markup, fixtures, or wording.
- **Do NOT read** `human-thoughts-ignore-not-for-ai-agent/`.
- **May CREATE / EDIT / DELETE files ONLY inside:** `design/16-uat-redesign/concepts-round-2/`.
- **FORBIDDEN:** Never touch `design/16-uat-redesign/1214/`, `design/16-uat-redesign/helium/`, `design/16-uat-redesign/planner-prompt.md`, `project-design/`,
`docs/`, or any product/test/config file. Do NOT run `git commit`, do NOT run mutating commands against live databases or services, and do NOT write
`plan.md`, `screens/`, `work-packages/`, `gates/`, `action-registry.md`, `IMPLEMENT.md`, `REVIEW.md`, or `tracker.md`.
- **HARD STOP AT GATE A:** Do NOT start Step 3 planning, do NOT auto-pick a winner, and do NOT treat silence as approval. Your sole deliverable is
the Gate A concept packet in `concepts-round-2/`.

---

## Mandatory Round 2 Intents (EARS Acceptance Floor)

All requirements `R1–R9` from `design/16-uat-redesign/planner-prompt.md` remain binding. Every Round 2 concept and prototype MUST satisfy all 7
constraints:

1. **Fulfilling yet concise — zero clutter, zero repetition (`R2`, `R3`, `R4`, `R5`).**
    - WHEN any view is opened (including by direct hash URL), THE SYSTEM SHALL explain in everyday words without assuming unstated prior knowledge:
    (a) what this is, (b) why it exists, (c) where it sits in the whole system, (d) what the human must do, (e) what should happen, (f) how pass vs.
    fail is proven from real state, and (g) what to do if it fails.
    - WHEN a domain term appears in any view (including `LYD` 3-decimal display vs. `NUMERIC(18,4)` storage, `UNKNOWN`, idempotency, maker-checker,
    Fake Rails, Sandbox vs. Live, etc.), THE SYSTEM SHALL link it to **ONE** canonical entry in `concepts-round-2/glossary.json` (working
    chip/popover) — NEVER copy-pasting multi-sentence definitions across views.
    - Split content strictly by **Diátaxis role** across Two Depths:
        - **Surface (default, Action / Orientation):** everyday language, zero Rust paths, zero raw JSON, zero SQL, zero HTTP headers, zero card walls.
        Heuristic word budgets (tune only if a cold read proves it necessary; justify any overrun in 1 line in `README.md`): context anchor ≤20 words;
        *What + Why* ≤55 words; ≤6 imperative steps × ≤18 words; ≤4 Challenge-and-Response check rows; **~180–220 static words total**.
        - **Fold 1 (How It Works / Explanation):** mechanism, invariant, failure mode prevented, one concrete numeric example or data-driven schematic
        (**≤140 words**).
        - **Fold 2 (Engineering Proof / Reference):** exact Rust endpoint + HTTP method, request/response contract, DB/ledger/audit delta, real
        `file:line`, emitted log signature, correlation fields — factual and zero filler.

2. **Zero auto-actions — human executes, UI guides (`R3`, `R7`).**
    - WHEN a flow requires creating merchants/users, seeding data, calling a mutating API, flipping a Fake Rails preset/account/chaos rule, triggering
    a timeout/payment, replaying a webhook, resetting state, or signing into a portal, THE SYSTEM SHALL **NOT** provide any button, shortcut, `Prepare
    this step` trigger, one-click auto-login handoff, wizard action, or script runner inside the UAT walkthrough that performs the action on the
    human's behalf.
    - Do **NOT** confuse this with deleting **Data Lab (`R7`)**: Data Lab remains a real test-server tool that *must* work end-to-end. Guiding the
    human with a **non-mutating deep link** (e.g., `"Open Data Lab → Sandbox seed"` or `"Open Fake Rails → Chaos Rules"`) plus concise manual
    instructions *is* required; embedding that mutation behind a UAT button *is* forbidden.
    - **Forbidden:** state-mutating buttons (`"Make bank go silent"`, `"Send 25.000 LYD"`, `"Seed fixture"`, `"Replay webhook"`, `"Prepare this
    step"`), fake `"Run & Pass!"` triggers, and manual self-attestation checkboxes (`"I saw it pass"` / `"Mark complete"`).
    - **Allowed & encouraged:** non-mutating deep links to real apps/Data Lab, an optional 1-line **prediction prompt** before the human acts (e.g.,
    `"Before acting: if the bank times out, was money deducted?"` — never grading the prediction as pass/fail), and passive read-only `GET`
    **Challenge-and-Response** verification rows (`Expected` vs. `Observed` read from real Rust state; mark borderline helpers like copy-to-clipboard
    for opaque IDs/commands or session handoff explicitly in Gate A's decision list rather than assuming approval).
    - Inside offline HTML prototypes, label all sample data visibly on every view as **`PREVIEW FIXTURE — NOT LIVE`**, and let users switch preview
    states purely to inspect the UI states (e.g., `Before acting` / `After observing pass` / `After observing fail` as a clearly labeled **UI-state
    viewer** — never disguised as a live button that "runs" the payment or awards a fake Pass).

3. **Genuinely divergent artistic & philosophical concepts (`R1`, `R9`).**
    - Produce **3 mandatory radically distinct concepts + 1 optional benchmark/wildcard (3–4 total, max 5)**.
    - Concepts MUST differ in **epistemic metaphor, spatial topology, primary learner verb, temporal framing, whole-system home entry, and two-depth
    reveal mechanism** — NOT just colors, fonts, synonyms, or reskins of one shared narrative.
    - Author **every prototype's HTML, CSS, and JS independently from scratch** — zero copied starter shell, zero shared stylesheet, zero shared
    step-copy contract across prototypes (only the factual domain data in `system-index.json` and `glossary.json` is shared).
    - Do **NOT** simply copy the five example archetypes in `Payment UAT Narrative Redesign.md` Table 7 verbatim; run your own Zwicky box + Verbalized
    Sampling first and justify any overlap.

4. **Panoramic whole-system prototype scope — NO single-case drop-ins (`R2`, `R6`).**
    - Every prototype MUST support working hash routing and clickable traversal across **all 3 stops** (each directly linkable standalone without
    prior visits):
        1. **`#home` — Whole-System World:** visualizes **100% of verified capability categories** from `system-index.json` (with obsolete TS/Rust
        migration parity explicitly absent, while preserving real Rust domain parity & contract checks). Must support **both** a Day-1 entry point
        (guided stem) **and** random-access jumping to any category (Martini Glass pattern).
        2. **`#case-a` — Hard Case A:** the hardest real Act 3+ async/money/failure/recovery flow verified from Rust source (show exact `file:line`
        proof in `reconciliation.md` and Fold 2).
        3. **`#case-b` — "Next Case" → Unrelated Case B:** reachable in **one obvious click** from `#case-a` (explicit `"Next Case"` link/action). MUST
        come from a **genuinely unrelated subsystem category** (e.g., RBAC/AML `403 AML_CONFIDENTIAL_ROLE_REQUIRED` isolation & anti-tipping-off, CBL
        provisional-schema refusal, object-storage legal hold blocking GC, or backup/Data Lab precondition failure — **NOT** another
        checkout/payment/refund variant). Proves the concept generalizes cleanly across the entire gateway without awkwardness or repeated prose.

5. **Whole-system, data-driven architecture (`R6`, `R5`).**
    - Design around the **entire** verified capability matrix — never around Case A alone.
    - Document concisely in `README.md` how each concept renders from structured JSON/Rust metadata using **one template per Diátaxis depth layer**
    (never bespoke hand-drawn animations per endpoint), plus estimated build/maintenance cost and which capability classes feel natural vs. strained
    under that metaphor.

6. **Visual craft, layout discipline & accessibility (`R5`).**
    - Zero card walls, zero decorative clutter, zero horizontal overflow at `1440×900`, zero Unicode emoji tofu boxes (use crisp inline SVG or plain
    text).
    - Keep **orientation + primary next instruction + live check status (or failure path link)** cleanly visible above the fold at `1440×900` on every
    stop.
    - Meet WCAG 2 AA basics: ≥4.5:1 body contrast, visible keyboard `:focus-visible` outlines, semantic landmarks, and CSS logical properties
    (`margin-inline`, `padding-inline`, `text-align: start`) so future Arabic/RTL chrome works cleanly.
    - Use **one unified precision convention** for `LYD` (explain 3-decimal display vs. `NUMERIC(18,4)` storage once in `glossary.json`; never
    randomly alternate `25.000` and `25.0000` on the surface without labeling why).

7. **Strict truthfulness & conciseness.**
    - Cite `file:line` or command output for every repository claim; mark anything unconfirmed **`NOT VERIFIED`**.
    - Never print secrets, passwords, tokens, keys, or passphrases (avoid unnecessary credential emails in Surface copy too).
    - Surface every contradiction between `1214/`, `helium/`, and live Rust source plainly — never smooth them over.
    - Keep `concepts-round-2/README.md` **≤1,200 words** (tables first, razor-sharp prose, zero filler).

---

## Execution Protocol

### Step 0 — Baseline Snapshot & Read-Only Grounding Check

1. **Record the untracked-safe phase-boundary baseline FIRST** (because `design/16-uat-redesign/` is untracked in git, `git diff --name-only` alone
cannot catch edits to `1214/` or `helium/`!):
    - Save SHA-256 checksums of every existing file under `design/16-uat-redesign/` (excluding `concepts-round-2/`) to
    `concepts-round-2/.baseline-sha256.txt` before creating any other files.
2. **Verify conflicts directly against `backend-rs/` (read-only)** — resolve at least these known discrepancies between `1214/` and `helium/` plus
any others you uncover:
    - Total capability categories and counts (`1214` lists 47 rows `CAP-001..CAP-047`; `helium` lists 61 rows `CAP-01..CAP-61`, separating `pgctl`,
    `pg-bench`, `wal-fetch`).
    - Exact mounted `core-rs` route count (`routes-policy.json` = 672?), migration count (`83` vs `84` entries in `backend-rs/db/migrations/`),
    background worker count (default enabled vs. `RetentionWorker` off vs. old UAT's 33), **operator case type count (`1214` says 66 vs. `helium` says
    17!)**, roles/authorities/maker-checker subject types (33?), payment states (14?), provider families (20?).
    - Real product gaps/limits that UAT must teach honestly rather than fake-pass: verify `XLSX_PARSER_UNAVAILABLE`, manual object-storage
    `rewrap`/`av-scan` behavior, CBL regulatory `PROVISIONAL` schemas / `REPORT_SCHEMA_NOT_CONFIRMED`, `SERVER_PDF` `501 SERVER_PDF_NOT_CONFIGURED`,
    `gateway-versions/:vid/run-suite` offline mock behavior, `payment.authorized`/`payment.captured` producer status, Sandbox dispute resolver (`WON`
    vs `LOST`), velocity rule UI fields, Admin AML Sandbox mirror absence, and the 6 Rust `*_parity.rs` tests + 63 UAT `PARITY` checks (`R8`).
    - Test-server reality from `deploy/deploy.local.env` (read key names / topology only — **zero secret values**): confirm live ports (`8080`,
    `8082/8085`, `8083/8086`, `8447`, `5299`, `8448`, `4000`, `4005`, `4090`, `4095`, `1025`, `1080`) vs stale `5101–5104`, Data Lab failure root
    causes (`0/27` working), Fake Rails `/ready` SPA bug, backup `summarize_wal`, and `v0.1.0-e16019f1` vs `HEAD` drift.
3. **Prior Cliché Post-Mortem:** Inspect `1214/concepts/` and `helium/concepts/` briefly solely to record **≤8 lines** naming the exact traps banned
in Round 2 (e.g., identical 5-step flow & 6-block contract across `1214` A/B/C; simulated auto-action buttons in all 6 prior HTML files; `0` hash
routes / single-case drop-ins; `helium` Q4 below-the-fold failures & wrong-choice visual bias; `1214` blowing past Gate A; `LYD` precision drift;
noun drift `money/notebook/ledger/journal_entries`).
4. Write **`concepts-round-2/reconciliation.md` (≤450 words)**: verified system counts & capability categories (with `file:line`), resolved conflicts
table (`1214` vs `helium` vs `Rust`), chosen **Hard Case A** and **Unrelated Case B** (with `file:line` proof), and every `NOT VERIFIED` item. **Stop
and ask the human immediately** only if a contradiction blocks choosing a real Case A or Case B.

### Step 1 — Verbalized Sampling & Zwicky Morphological Box

Write **`concepts-round-2/morphology.md` (≤650 words)**:
1. **Quarantine the Default Mode (Verbalized Sampling):** Name the highest-probability cliché an LLM defaults to for this gateway (e.g., sidebar/act
checklist or 5-box horizontal pipe + card grid + JSON pane + `"Simulate"` button) with an estimated typicality label, and **explicitly BAN it** —
plus ban `1214`'s `System Atlas / Field Manual / Follow the Money` and `helium`'s `Observatory / Runbook / Case File` clones.
2. Build a **6-dimension × 5-value Zwicky Box**:
    - **D1 Epistemic Metaphor** *(what the payment gateway fundamentally IS)*
    - **D2 Spatial Topology** *(layout grammar with zero card walls)*
    - **D3 Primary Learner Verb** *(what cognitive action the human takes)*
    - **D4 Temporal Framing** *(how causality/time appears)*
    - **D5 Whole-System Home Entry** *(Stop 1 architecture across 100% of capability categories)*
    - **D6 Two-Depth Reveal Mechanism** *(Surface → Fold 1 → Fold 2)*
3. Run pairwise **Cross-Consistency Assessment (CCA)**, explicitly pruning pairs that violate zero auto-actions, R5 (no card walls/junk),
split-attention clarity, or data-driven template scalability.
4. Select **3 mandatory concepts (+ 1 optional benchmark/wildcard; max 5)** such that **every pair differs on ≥4 of 6 Zwicky dimensions**. State each
concept's **philosophical difference** in exactly 1 sentence (zero styling words like "minimalist", "dark mode", or "cards").

### Step 2 — Shared Factual Data + Independent Panoramic HTML Prototypes

1. Write **`concepts-round-2/glossary.json`**: array/map of `{ id, term, plain_def (≤25 words), tech_note (≤45 words), rust_ref }` covering every
domain term rendered in Home, Case A, and Case B (including unified `LYD` 3-display / 4-storage precision).
2. Write **`concepts-round-2/system-index.json`**: complete verified list of capability categories from Step 0 (with category ID, plain name, Rust
crate/module anchor, count of underlying capabilities, parity explicitly absent — 100% aligned with Rust truth and reconciled against both `1214` and
`helium`).
3. Build **one standalone HTML file per concept** under `concepts-round-2/concept-<N>-<slug>/index.html`. Every prototype MUST:
    - Be written from scratch with its own DOM structure, CSS layout paradigm (e.g., split mirror, horizontal track, broadsheet ledger, exhibit
    plaque, etc. — no shared skeleton), and JS.
    - Implement working hash routing: **`#home`**, **`#case-a`**, and **`#case-b`**, each rendering standalone on direct open/reload, plus **one
    obvious `"Next Case"` click** from `#case-a` to `#case-b`, plus return link to `#home` and direct category jump controls on `#home`.
    - Include working glossary chips (pulling definitions from the canonical `glossary.json` data — embedded verbatim inside `<script>` only if
    `file://` fetch is blocked, keeping identical single-source content and verifying equality in Step 3!) and working **Fold 1** + **Fold 2**
    toggles.
    - Show **`PREVIEW FIXTURE — NOT LIVE`** visibly on every view. Provide a clearly labeled **UI-state preview toggle** (`Before acting` / `Observed:
    PASS` / `Observed: FAIL` / `Blocked` — clearly marked as static state preview, NOT executing anything!) so reviewers can inspect empty,
    loading/checking, passed, failed, and blocked states without fake auto-actions.
    - Contain **zero** mutating auto-actions, **zero** fake-rail triggers, **zero** `Prepare` / auto-seed / auto-handoff buttons, **zero**
    self-attested Pass checkboxes, **zero** external network/CDN requests (self-contained offline!), **zero** emoji tofu boxes (inline SVG or text
    only).
    - Keep zero horizontal overflow at `1440×900`, WCAG 2 AA ≥4.5:1 body contrast, visible `:focus-visible` outlines, and CSS logical properties for
    RTL readiness.

### Step 3 — Deterministic Automated Self-Checks

Write `concepts-round-2/verify_prototypes.mjs` (or `.py`), run it (using installed Playwright + Chromium 156 to verify real rendering too!), and save
verbatim stdout to **`concepts-round-2/checks.txt`**:
1. **Static Word-Count Audit:** per zone (context anchor, *What+Why*, steps, checks, total static surface words) for `#home`, `#case-a`, and
`#case-b` of every prototype, flagging overruns against the heuristic budgets.
2. **Duplicate-Sentence Scan:** flag any ≥10-word explanatory sentence repeated verbatim or near-verbatim across two views of the same prototype
(excluding structural nav chrome). Must hit **0**.
3. **Zero-Auto-Action Control Audit:** enumerate every `<button>`, `<a>`, `<form>`, `<input>`, `fetch()`, and event handler in every prototype;
confirm each does strictly hash navigation, fold toggle, glossary popover, prediction reveal, or labeled static UI-state preview — **0**
mutating/seed/fake-rail/handoff/auto-pass actions.
4. **Glossary Single-Source Check:** confirm every embedded glossary entry matches `concepts-round-2/glossary.json` byte-for-byte/semantically and
zero multi-sentence definitions are duplicated outside it.
5. **Structural Divergence Matrix:** byte size, max DOM depth, semantic landmarks, bordered-box count, and primary CSS layout mode (`display: grid` /
`flex` / `table` / flow / etc.) across every pair of prototypes — plus pairwise Zwicky vector Hamming distance (**must be ≥4/6**). Redesign any pair
that shares a skeleton or feels >80% structurally similar.
6. **Rendered Layout & A11y Probe (Headless Chromium at `1440×900`):** for `#home`, `#case-a`, and `#case-b` of every prototype — confirm `0`
console/page errors, `0` horizontal overflow (`scrollWidth <= clientWidth`), `0` dead hash links, working Fold 1/2 + glossary popover + `"Next Case"`
click + state preview switch, and save screenshots to `concepts-round-2/screenshots/<concept>/<stop>.png` (add one RTL sanity check screenshot per
concept with `dir="rtl"` if easy, or flag RTL test status honestly).
7. **Untracked-Safe Phase-Boundary Proof:** re-hash `design/16-uat-redesign/` (excluding `concepts-round-2/`), `diff` against
`concepts-round-2/.baseline-sha256.txt` (must be **empty**), AND append `git status --short` + `git diff --name-only` confirming **zero** tracked or
sibling files were modified/created/deleted.

### Step 4 — Debiased Blind Cold-Reader Evaluation (Rendered Pixels + `innerText`)

Launch a **fresh zero-context subagent per prototype** (use a **different model family** if your harness supports it; otherwise launch a fresh
isolated subagent with zero repo/plan/history and record `same-family reader — human spot-check recommended` alongside exact model names for author
and reader in `README.md`).

- Show each reader **ONLY** the **rendered `1440×900` screenshot + visible `innerText`** of ONE stop at a time — **never** raw HTML, Markdown, repo
files, `README.md`, `glossary.json`, or hints.
- Test order (forces true standalone check): **`#case-a` cold FIRST**, then **`#case-b` cold**, then **`#home`**.
- **Inject 1 deliberately bad canary screen** (e.g., mid-story jargon, missing context, hidden Q4 failure path, or padded repetitive filler —
generate inside `concepts-round-2/cold-reads/canary.png` + `canary.txt`) to verify the cold reader actually **fails** weak UI.
- Ask every reader in plain everyday words:
    1. What is this whole payment gateway trying to do or prevent?
    2. Where does this exact screen sit inside the whole system?
    3. What actions must *you* perform yourself — and what will this screen refuse to do for you?
    4. Looking only above the `900px` fold (and then scrolling), what should happen, how do you prove pass vs. fail from real state, and what do you do
    if it fails?
    5. List every undefined/guessed term, every noun inconsistency, and every sentence that felt repetitive, cluttered, or unnecessary.
- **Strict grading rule:** Any wrong answer, guess, or `"I don't know"` on Q1–Q4 (or missing failure path on Q4!) **fails that stop**. Never grade
your own screen. Fix failed screens, re-run Step 3, and re-test with a **new** fresh cold reader. Save verbatim transcripts (plus exact author/reader
model names and canary verdict) under `concepts-round-2/cold-reads/`.

### Step 5 — Concise Gate A Packet & HARD STOP

Write **`concepts-round-2/README.md` (HARD CEILING: 1,200 words)** in this exact section order:
1. **Unverified Items, Audit Conflicts & Open Risks** *(always first — include `1214` vs `helium` vs `Rust` summary, `same-family` reader caveat if
applicable, and note that `scripts/project-design/check.ts` will flag unmapped `design/16-uat-redesign/**` docs once planning starts, which was
intentionally not edited here).*
2. **Prior Cliché Post-Mortem** *(≤8 lines referencing `1214/` and `helium/` traps banned in Round 2).*
3. **Concept Comparison Matrix** *(single table: concept, Zwicky vector & 1-line philosophy, Stop 1/2/3 summary, surface word counts, auto-action
audit, structural divergence, data-driven template scale cost + strained capability classes, cold-reader pass/fail per stop + canary verdict, main
risk, screenshot/prototype links).*
4. **R2–R6 & R9 Fit + Non-Binding Recommendation** *(honest trade-offs — never mark a concept "approved").*
5. **Decisions Needed From Human at Gate A:**
    - Which concept to advance to planning (or hybrid request).
    - Whether post-Gate-A screens may include **copy-to-clipboard** helpers for opaque strings/CLI commands (no hidden mutation).
    - Whether post-Gate-A screens may use **read-only live `GET` polling** to verify Challenge-and-Response automatically (no mutating calls).
    - Whether **one-click session handoff** (like `1214` proposed) is **banned** (strict zero-auto-action) or explicitly permitted as a convenience
    outside payment flows.
    - Confirmation that `PREVIEW FIXTURE — NOT LIVE` labeled static state viewers are acceptable inside design prototypes.
    - **EN/AR scope** (`AGENTS.md` sync invariant: chrome-only Arabic like `1214` Q-003 vs. full EN/AR body copy).
    - Confirmation on **R1 reuse** (e.g., whether legacy Data Lab action IDs, factual provider identifiers, or `Barka Mobile` fixtures may be reused,
    or replaced entirely) and any verified **product-limit / audit conflict** surfaced in `reconciliation.md`.

Verify `wc -w design/16-uat-redesign/concepts-round-2/README.md` is ≤1,200 words and re-confirm `.baseline-sha256.txt` diff is empty.

**END YOUR FINAL MESSAGE WITH EXACTLY:**
`GATE A REACHED — STOPPED. No plan, screen specs, work packages, gates, or product code have been written. Waiting for your concept selection and
Gate A decisions before starting Round 2 planning.`