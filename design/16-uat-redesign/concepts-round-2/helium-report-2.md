# Redesigning the Payment Gateway UAT: Narrative Architecture, Cognitive Engineering, a 22-Seed Idea Pool, and the Round 2 Extension Protocol

Redesigning this payment gateway's User Acceptance Test (UAT) is primarily an **epistemic and narrative design problem**, not a layout refresh or frontend coding task. Because the UAT must serve as a Day-1 engineer's primary map to understand, interrogate, and verify every capability of the Rust gateway without anyone to ask, familiar card walls or unstructured prose dumps only compound confusion, while one-click "seed" or "simulate rail" buttons inside the UAT trade real comprehension for passive checkboxes and automation complacency.

Round 1 solved only half of that problem and introduced four concrete flaws that this v2 revision fixes directly:

1. **Same content, different CSS is not concept divergence.** Changing how identical "What / Why / Steps / Fold" blocks sit on screen (sidebar vs. timeline vs. table) produces layout variants, not distinct ways of teaching. Round 2 enforces a **5-Layer Concept Divergence Stack** verified by a **CSS-Strip Test** so candidates differ in *epistemic question, pedagogical sequence, primary content artifact, and learner task*—not just visual placement.
2. **Hard word caps destroy critical steps and recreate assumed knowledge.** Treating brevity as a pass/fail numeric ceiling triggers Goodhart's Law and collides head-on with the **Reverse Cohesion Effect**, where low-knowledge readers *measurably need* explicit causal bridges and complete prerequisites—even when those sentences use more words. Round 2 replaces hard word caps with **Completeness-First Cohesion Rules**, **subgoal grouping**, and **dynamic single-sourced micro-glosses**.
3. **Zero UAT auto-actions does not mean abandoning Data Lab—it means Dual-Path Data Production.** Every step that requires pre-existing data, state, or a fault rule now separates *who executes* (always the human—zero hidden UAT mutations) from *how the state is produced*, offering **two explicit user-operated paths**: a **Quick Path** (the engineer operates the real Data Lab themselves) and a **Deep Path** (the engineer either **inherits real output from the prior task/scene in the story** or **constructs the state by hand from scratch** so they truly see how the issue is produced).
4. **Five archetypes were far too narrow to spark breakthrough thinking.** Section 4 now delivers an **8-axis morphological box** plus a **22-seed Concept Idea Pool** across 5 distinct philosophical families, a compact comparison matrix, **6 concrete hybridization recipes**, and a side-by-side **content-divergence proof** illustrating four completely different *contents* for the exact same timeout scenario.

This report synthesizes evidence across minimalist technical communication, Cognitive Load Theory, Reverse Cohesion, Goodhart's Law, Subgoal Labeling, Concreteness Fading, Elaboration Theory, Productive Failure, interactive explanation, game/mystery design, human-automation interaction, aviation checklists, payment-system architecture, Zwicky morphological analysis, LLM alignment biases, and spec-driven agent governance. It concludes in Section 6 with a self-contained, copy-paste-ready **Round 2 extension prompt** embedding the full 22-seed library for a fresh architect session at the repository root.

One strict transparency caveat governs every claim about the archived runs. While the complete file manifest of `helium.zip` (62 entries: 51 files and 11 directories totaling 936,371 bytes) and the full text of `planner-prompt.md` and your derived intents were readable, **the raw text contents of the individual subfiles inside `helium/` and `1214/` could not be retrieved**—including both `audit.md` and `coverage-matrix.md` files, all six HTML concept prototypes, `plan.md`, `action-registry.md`, `screens/`, `work-packages/`, `gates/`, `reviews/`, `IMPLEMENT.md`, `REVIEW.md`, `tracker.md`, `questions.md`, and `deepseek-v4.1-flash-1214.md`. Consistent with your ground rules, no Rust endpoint, crate name, RBAC role, Data Lab bug, DOM layout, button label, quote, or Gate A transcript from those files is asserted or extrapolated here; all repository-specific internals remain **not verified** until the fresh Round 2 agent inspects the live Rust codebase directly. Even so, the verified archive manifest alone reveals clear structural patterns that corroborate your qualitative critique.

---

## 1. Forensic Audit of Helium vs. 1214: Verified Evidence and Evidence Gaps

Comparing `helium/` and `1214/` strictly through verified archive metadata shows two sharply different session footprints. Table 1 separates verified manifest measurements from unverified internal contents so downstream agents never mistake structural clues for source-level facts.

| Dimension | `helium/` Namespace | `1214/` Namespace | Verification Status |
|---|---|---|---|
| Total files / bytes | 6 files / 101,497 B | 45 files / 834,874 B (8.23x `helium/`) | Verified (archive manifest) |
| Audit + Coverage Matrix | `audit.md` 21,142 B; `coverage-matrix.md` 21,337 B | `audit.md` 52,214 B (2.47x); `coverage-matrix.md` 24,629 B (1.15x) | Sizes verified; contents **not verified** |
| Concepts directory total | 59,018 B (58.1% of `helium/`) | 95,499 B (11.4% of `1214/`; 1.62x `helium/`) | Sizes verified; DOM/copy **not verified** |
| HTML prototype byte sizes | `observatory` 25,723 B; `runbook` 13,893 B; `casefile` 11,838 B | `prototype-a` 31,607 B; `prototype-b` 25,954 B; `prototype-c` 25,905 B | Verified (archive manifest) |
| Prototype size dispersion | Range ratio 2.17x; mean 17,151 B; SD 6,119 B; CV 35.7% | Range ratio 1.22x; mean 27,822 B; SD 2,676 B; CV 9.6% | Calculated from manifest sizes |
| Closest pair of prototypes | `runbook` vs. `casefile`: 2,055 B delta (14.8%) | `prototype-b` vs. `prototype-c`: **49 B delta (0.19%)** | Calculated from manifest sizes |
| Artifacts mapped to Steps 3–5 (post-Gate-A) | None present | 38 files totaling **653,887 B (78.3% of `1214/`)**; excludes `deepseek-v4.1-flash-1214.md` (8,645 B), whose phase is unverified | Presence verified; Gate A approval **not verified** |
| Notable filename cues | `observatory`, `runbook`, `casefile` | `atlas-shell-first-slice`, `lab-bridge`, `test-bench-ui`, `route-1` to `route-6`, `stations`, `action-registry`, `gate-01` to `gate-07` | Filenames verified; internal design **not verified** |
| Internal defect/gate claims | Cold-reader results, parity inventory | `adversarial-01.md` (21,267 B), `adversarial-02.md` (6,156 B), `baseline-gates.txt` (28,718 B) | **Not verified** (text unavailable) |

Three quantitative patterns emerge even without opening the subfiles. First, **prototype byte convergence aligns with your observation of topological similarity**: `helium/`'s three concept files vary widely in size (CV 35.7%, max/min ratio 2.17x), whereas `1214/`'s three prototypes cluster tightly (CV 9.6%), with `prototype-b/index.html` and `prototype-c/index.html` separated by **49 bytes (0.19%)**. Byte similarity alone cannot prove identical DOM layout, and a human review of `1214`'s rendered HTML remains authoritative—still, a 49-byte delta across two purportedly distinct learning concepts is a strong quantitative indicator of shared scaffolding or copy-adapted templates rather than divergent architectures.

Second, **artifact volume expanded heavily into Steps 3–5**: `1214/` contains `plan.md` (72,783 B) and `action-registry.md` (17,235 B, combined 10.8%), seven `screens/` files (201,845 B, 24.2%—**1.99x the entire `helium/` directory**), eleven `work-packages/` (210,664 B, 25.2%), ten `gates/` files (61,744 B, 7.4%), four `reviews/` files (57,606 B, 6.9%), and four handoff/tracking files (`IMPLEMENT.md` 12,448 B, `REVIEW.md` 7,494 B, `tracker.md` 3,851 B, `questions.md` 8,217 B, combined 32,010 B, 3.8%). Because `tracker.md`, `questions.md`, and `deepseek-v4.1-flash-1214.md` text could not be read, this report **cannot verify** whether `1214` actually waited for human approval at Gate A or proceeded unilaterally. Either way, the sheer scale of those 653,887 B of downstream files—and `1214/audit.md` running 2.47x longer than `helium/audit.md` while `coverage-matrix.md` grew only 1.15x—underscores why Round 2 needs both strict directory isolation prior to Gate A and cohesion-safe anti-bloat discipline afterward.

Third, **uneven specification mass signals bloat and decomposition risk**: `1214/screens/README.md` alone reaches 41,561 B, while `route-1-foundations.md` (33,482 B), `route-2-payments.md` (35,894 B), and `route-3-money-rules.md` (35,916 B) each exceed 33 KB of Markdown. Among work packages, `WP-01-lab-bridge.md` absorbs 51,288 B (**24.3% of all 11 work packages combined**, or 3.22x the 15,938 B mean of the other ten). Meanwhile, filenames such as `atlas-shell`, `route-1` to `route-6`, `stations`, `lab-bridge`, `test-bench-ui`, and `action-registry` *suggest* a route-and-station travel metaphor paired with a lab-bridge/test-bench component, though what those components actually implement or automate is **not verified** without reading the file text. What *is* unambiguous from your brief is that Round 2 must separate UAT auto-actions from user-operated Data Lab vs. by-hand paths, protect completeness while eliminating filler/repetition, and keep `concepts-round-2/` strictly separated from planning until you pick a concept.

---

## 2. Why Payment Gateways Defeat Conventional UATs

Most software UATs quietly inherit the mental model of a CRUD application: open a screen, fill a form, submit, verify a row, move to the next card. That framing breaks inside a payment gateway because a payment gateway is **not** a database form with extra steps; it is an **epistemic and accounting machine operating across an unreliable boundary**. Every notoriously confusing flow in payment engineering—idempotency, two-phase authorization and capture, `UNKNOWN` timeouts, append-only double-entry ledgers, signed asynchronous webhooks, transactional outboxes, and batch reconciliation—exists for one unifying philosophical reason: **the network lies, messages arrive zero, one, or many times out of order, and money cannot be guessed**.

Five universal domain pillars define that landscape in practitioner payment-systems architecture (note that the exact Rust crates, routes, rails, roles, and Data Lab bugs of *your* repository are **not verified** and must be mapped directly from Rust source in Round 2 Step 0):

1. **Intent versus retry (Idempotency boundaries).** An idempotency key identifies *one* logical intent—generated client-side before the first send, never server-side, and checked against a stored request hash. Critically, API idempotency protects *client retries* after a lost response; it **cannot** reveal what happened at the external acquirer. Every write-side operation (including each partial refund) carries its own key, stored durably with scheduled cleanup rather than an evicting cache—in the words of one payments-architecture walkthrough, *"eviction in an idempotency store is a correctness bug with a nice latency profile"*.
2. **Derived truth, never mutable balances (Double-entry ledger).** Account balances are computed by summing immutable postings, never overwritten in place. Every movement writes paired lines enforcing a zero-sum invariant (`SUM(debit) = SUM(credit)` for unsigned columns, or `SUM(signed lines) = 0`), and every correction is a **new compensating ledger entry**, never an in-place edit.
3. **Timeouts are `UNKNOWN`, not `FAILED`.** A card authorization places a temporary hold (commonly expiring after about seven days) without moving money; capture claims the reserved amount; settlement transfers funds between banks in batches one to two days later; payout sends merchants what they are owed. If a processor call times out, funds *may* have moved. The gateway must persist `UNKNOWN`, stop, and avoid blindly re-sending to a second processor because no idempotency key spans two PSPs.
4. **At-least-once asynchronous delivery (Webhooks and Outbox).** Sagas compensate for *observed* failures—voiding an authorization if capture fails. Downstream events travel via a transactional outbox so if the relay stalls, notifications lag while balances remain intact. Incoming webhooks verify HMAC signatures against the **raw request bytes**, reject stale timestamps (300 seconds in Stripe's SDK), durably persist or enqueue work *before* returning a fast `2xx`, and deduplicate on event ID.
5. **Reconciliation as the final backstop.** Because sagas miss unobserved failures and idempotency keys eventually expire, periodic, *idempotent* reconciliation compares internal ledger entries line-by-line against external settlement reports, routing unexplained discrepancies to a human exceptions queue rather than silently patching data.

This core philosophy explains why dropping a Day-1 engineer into "Act 3" or presenting a wall of status cards fails so badly: without first revealing *which two realities exist and why they drift apart*, every guard reads like arbitrary bureaucracy. Even a polished *developer* debugger like **Stripe Workbench**—whose official docs showcase a collapsible bottom pane, a Data Map of linked objects, raw JSON, request logs, and `Delivered` / `Pending` / `Failed` webhook deliveries—serves **integrators debugging a domain they already understand**, not Day-1 engineers encountering it cold. Likewise, Stripe's CLI command `stripe trigger` executes real sandbox API calls to create prerequisite objects and cascade related events; useful for fast integration debugging, yet counterproductive as a Day-1 *teaching* shortcut if it hides causal boundaries inside a black-box action rather than offering a transparent **by-hand alternative** beside it.

---

## 3. Deep Research Mapping: Solving All Three Critiques and Every Derived Intent

Each of your derived intents—and all three critiques of Round 1—maps onto concrete cognitive science, instructional design, and agent-governance research. Critically, the updated literature reveals **where Round 1 over-corrected** (hard word caps, layout-level divergence, single-option Data Lab guidance) and provides exact mechanisms to fix each flaw structurally rather than cosmetically.

| Requirement / Critique | Why Round 1 / Naive Fixes Fail | Core Research Anchor | Updated Delivery Pattern (UI) | Planning & Implementation Pattern | Gate Enforcement |
|---|---|---|---|---|---|
| 1. Full explanation without clutter or repetition *(Critique 2)* | Hard word caps trigger Goodhart's Law and harm low-knowledge readers via low cohesion | Reverse Cohesion Effect (McNamara et al. 1996; O'Reilly & McNamara 2007), Goodhart's Law, Subgoal Labels (Catrambone; Margulieux et al.), Minimalism (Carroll), CLT (Sweller), Diátaxis, EPPO | Cut filler, *never* causal links or steps; group steps by subgoal labels; auto-render terse inline micro-gloss + link on first mention | Canonical `glossary.json` (`micro_gloss`, `plain_def`, `tech_note`); completeness checklist replaces hard word caps | Completeness floor + duplicate-sentence scan + soft cohesion flag (never auto-truncate!) |
| 2. Dual-path data production + zero UAT auto-actions *(Critique 3)* | Asking *only* for Data Lab hides how issues happen; UAT auto-actions cause complacency | Concreteness Fading (Bruner 1966; Fyfe et al. 2014), *Oh My Git!* dual mode, Generation/Testing Effect, Automation Bias (Parasuraman & Manzey 2010), NASA Checklists (Degani & Wiener) | **State-Gate Header** with live read-only probe + 2 clean tabs: **Deep Path** (prior step output *or* build by hand) & **Quick Path** (user operates real Data Lab) | `capabilities.json` `preconditions` schema carries `story_chain_from`, `manual_build_steps`, and `datalab_path`; UAT never mutates | Handler audit bans UAT mutations & self-attestation; Dual-Path audit verifies *both* paths documented per precondition |
| 3. Genuine content & concept divergence *(Critique 1)* | Shared templates + UI-only tweaks produce identical prose in different CSS boxes | Typicality Bias & Verbalized Sampling (Zhang et al. 2025), Format Collapse (Yun et al. 2025), 8-Axis Zwicky GMA, Productive Failure (Kapur), *Obra Dinn* / *Juice Shop* / *Illustrated TLS* | **5-Layer Concept Divergence Stack**: differ in epistemic question, order, content artifact, and task—not just layout | Ban shared prose outlines and shared HTML shells; pull from 22-Seed Idea Pool (Section 4) | **CSS-Strip Test**: strip HTML/CSS & verify outlines, tasks, and pedagogy truly diverge |
| 4. Panoramic prototype (`Home` -> `A` -> `B`) | Single-case demos hide whether a metaphor survives unrelated subsystems | 4C/ID whole-task principle, Reigeluth SCM, Martini Glass structure | 3-stop prototype: Home world -> Hard Case A (showing Dual Path!) -> Unrelated Case B | Hash-routed views (`#home`, `#case-a`, `#case-b`), all standalone by direct link | Gate A rejects any prototype lacking Home -> A -> B + Dual-Path demo |
| 5. Whole-system design architecture | Building around one showcase flow creates dead ends for RBAC, admin, Data Lab | 4C/ID knowledge progression, Ladder of Abstraction, *Obra Dinn* full manifest up front | Stop 1 maps 100% of capability categories from `coverage-matrix.md` | Data-driven rendering over `system-index.json`, not bespoke hand-drawn pages per endpoint | 100% category mapping on Home; parity explicitly absent |
| 6. Strict instruction & Gate A adherence | Agents optimize for "finishing," blowing past Gate A into 650 KB of plans | SDD floor/ceiling specs, EARS notation, HITL controls (Akka 2026) | Directory & phase isolation (`concepts-round-2/` only) | Hard stop with explicit human-owned Gate A before any planning session | `git status`/`git diff --name-only` allowlist check |
| 7. Honest evaluation & anti-bloat planning | Verbosity bias + sycophancy reward massive fluff and self-graded "passes" | LLM judge biases, sycophancy, Goldberg et al. (2024) checklist gaming | Tables first, zero filler, verbatim artifacts; planner writes UI copy, implementer writes none | Concise structured JSON specs grounded in verifiable `file:line` | Code graders first + blind cross-family cold read probing *assumed knowledge & missing steps* + canary |

### 3.1 Full Explanation Without Clutter—and Why Strict Word Caps Backfire (Solving Critique 2)

You raised an incisive concern: taking conciseness too strictly dropped important information and critical steps—recreating the exact "engineer doesn't know what this is and how it works" failure—and wondered whether that defect would stay confined to prototypes or leak into real work.

**Direct answer: it WILL leak into real work unless the rule itself is replaced.** Three bodies of empirical evidence explain why:

1. **The Reverse Cohesion Effect (McNamara, Kintsch, Songer, & Kintsch, 1996; O'Reilly & McNamara, 2007).** Research on learning from technical text shows a striking interaction between *prior knowledge* and *text cohesion* (how explicitly sentences connect via causal words like *because*, *so that*, explicit nouns rather than ambiguous pronouns, and spelled-out intermediate links). While *less-skilled, high-knowledge* readers can benefit from lower-cohesion text that forces them to fill gaps actively, **low-knowledge readers—your exact Day-1 engineer—learn significantly more from *high-cohesion* text**, especially on **bridging-inference questions** (understanding *why* step 2 causes step 3). Even *skilled, high-knowledge* readers benefited from high cohesion. Strikingly, O'Reilly and McNamara (2007) measured the exact readability trap Round 1 fell into: their superior **high-cohesion text was 901 words** (Flesch Reading Ease 48, Grade 10.5), whereas the **low-cohesion text was 650 words** (FRE 53, Grade 9.2)—traditional word-count and readability formulas mislabeled the *clearer* text as "harder" simply because causal explanation adds words and clauses.
2. **Goodhart's Law (`"When a measure becomes a target, it ceases to be a good measure"`, Goodhart 1975/1984).** Put a hard ceiling like *"≤55 words"* or *"180–220 static words"* into an agent prompt and the agent optimizes for passing the counter—silently deleting preconditions, causal connectives, intermediate clicks, and "what went wrong" branches. A NeurIPS 2024 experiment (Goldberg et al., 2024) warned that checklist assistants can even game compliance with plausible-sounding justifications once proxy signals become targets. Meanwhile, evaluation ablation studies on truncation pairs (`arXiv:2604.23178v1`) confirm that when a longer answer (avg. 485 words) is *genuinely more complete* than a mechanically truncated version (avg. 182 words), evaluators strongly prefer completeness (0.92–1.00 accuracy).
3. **Minimalism itself agrees—brevity is NOT the goal.** Carroll and van der Meij (*The Nurnberg Funnel*, 1990; *Ten Misconceptions about Minimalism*, 1996/1998) explicitly warned that brevity is merely a *derived property* of task-centered design. Farkas and Williams (1991, *IEEE Transactions on Professional Communication*) noted that minimalism does not substitute for complete multi-component documentation sets, and modern syntheses caution that careless cutting strands novices and breaks completeness-critical procedures.

**How to keep ALL critical depth with ZERO clutter and ZERO repetition:**

- **Cut *fat*, never *muscle or joints*.**
  - *Fat (always cut):* welcome fluff, filler adjectives (*"seamless"*, *"powerful"*, *"robust"*), decorative card borders/shadows (Edward Tufte's data-ink ratio), duplicate paragraphs copy-pasted across screens (Sweller's **redundancy effect**), and raw engineering noise (Rust paths, SQL, full JSON) leaking onto the plain surface.
  - *Muscle & Joints (NEVER cut to hit a word count):* prerequisites and how to produce them, every discrete user step + target UI/CLI location + expected visible feedback, causal connectives (*because*, *so that*, *otherwise*), *why* a guard exists, common mistakes + exact recovery path, and verifiable pass/fail state proof. As signal-to-noise UX guidance stresses, *empty is not the goal*—labels, causal bridges, and help text are *signal*, not noise.
- **Group long sequences with Subgoal Labels (Catrambone; Margulieux, Guzdial, & Catrambone, 2012; Margulieux & Catrambone, 2015).** Instead of truncating 9 essential steps to 4 vague ones, keep all 9 steps and cluster them under 3 short **functional subgoal labels** (e.g., *1. Prepare the held payment*, *2. Cause the silent timeout*, *3. Verify no double charge*). Subgoal labeling shifts working memory from *"what line comes next?"* to *"what recurring job does this group perform?"*—improving transfer to novel problems **without increasing study time**, and helping struggling novices most. Use a **label-fading ladder** across the full UAT (full labels early -> partial labels -> unlabeled transfer check later).
- **Fix the Glossary Split-Attention Trap with Dynamic Micro-Glosses.** Round 1 told Day-1 novices to click a popover chip for *every* domain term—creating **split-attention bouncing** (Chandler & Sweller, 1991). Better: store **three** fields inside the single canonical `glossary.json`: `micro_gloss` (5–10 words, e.g., *"a client tag blocking duplicate retries"*), `plain_def` (full everyday explanation + analogy), and `tech_note` (Rust/DB reality). On the **first mention on any direct-linked page** (honoring R2 and Every Page Is Page One / EPPO), the template *dynamically renders* the term plus its inline `micro_gloss` parenthetical in lighter ink, linked to the full popover—**zero manual repetition**, **zero bouncing for basic meaning**, **zero unexplained jargon**!
- **Honor Diátaxis mode separation without arbitrary word ceilings.** Split content cleanly by *reader intent* (Surface = Orientation/Action; Fold 1 = Explanation/Mental Model; Fold 2 = Factual Rust Reference) and keep **soft review triggers** (not hard cutoffs!) that ask *"is this length genuine causal cohesion, or filler/type-drift belonging in another fold?"* Table 3 replaces Round 1's hard word budgets.

| UI Depth Layer | Diátaxis Mode | Reader Intent | Must-Include Completeness Floor (Never Cut!) | Explicitly Forbidden (Clutter / Drift) | Length Policy (Anti-Goodhart!) |
|---|---|---|---|---|---|
| **Surface (Default View)** | Tutorial / How-to + Context Anchor | "Tell me what this is, how to set it up, what to do, and whether it passed." | System location; *What + Why* with causal links (`because`/`so that`); **State-Gate Header** (Dual Path!); subgoal-labeled manual steps with target + visible feedback; error/recovery; Challenge-and-Response live check; 1 next link; dynamic inline `micro_gloss` on first mention | Fluff intros; hand-duplicated multi-sentence glossary dumps; Rust file paths; raw JSON dumps; card walls; decorative icons | **No hard cap.** Soft review smell check at ~350 static prose words (split into subgoals or move theory to Fold 1—never delete causal steps!) |
| **Fold 1: How It Works** | Explanation | "Build the deep mental model of *why* this mechanism exists." | Full invariant; concrete numeric walkthrough; failure mode prevented; cutaway/flow schematic; links to related concepts | Step-by-step clicks; full API parameter tables; verbatim copy of Surface prose | Complete mental model; concise paragraphs, zero padding |
| **Fold 2: Engineering Proof** | Reference | "Verify exact Rust truth without opening the repo." | Exact endpoint/method; request & response contract; DB/ledger delta; `file:line`; emitted log signature; correlation fields | Teaching lectures; vague prose; hardcoded mock payloads | Complete & factual (generated from Rust/OpenAPI where possible) |

*Note on the "prototype vs. real work" question:* Remember Hohman et al. (2020) and Diátaxis pragmatism—for *prototypes* inside `concepts-round-2/`, you still write **full realistic completeness on Case A and Case B** so cold readers genuinely verify that zero prior knowledge is assumed. Prototype brevity applies strictly to `README.md` and meta-docs, **never** by gutting the teaching steps of the actual screen!

### 3.2 Guided Human Agency & The Dual-Path Data Production Architecture (Solving Critique 3)

Round 1 blended two separate questions into one blunt ban: **(A) *Who* performs the action?** and **(B) *How* does the prerequisite data or rail fault come to exist?** Fixing Critique 3 cleanly separates those two axes while keeping your zero-auto-action rule airtight.

- **Axis A — Execution Agency (Unchanged: zero UAT auto-actions).**
  The **generation effect** (Slamecka & Graf, 1978) and **testing effect** (Roediger & Karpicke, 2006: 61% vs. 40% one-week recall) favor active causal engagement over passive reading—while **McElroy & Slamecka (1982)** and **Karpicke & Zaromb (2010)** remind us *not* to waste effort on meaningless random entropy like typing UUIDs. Meanwhile, **automation bias** (Mosier & Skitka, 1996; Parasuraman & Manzey, 2010) proves that black-box automation triggers omission and commission errors across both novices and experts and cannot be trained away, whereas **perceived operator accountability** measurably reduces it. Combined with **Degani & Wiener's flight-deck checklists** (NASA CR-177549), separating **human execution** from **read-only Challenge-and-Response verification** (actual Rust switch/ledger state—never `"AS REQD"` or self-ticked checkboxes!) remains essential.
- **Axis B — Data Production Path (NEW: Mandatory Dual-Path Architecture).**
  Asking an engineer *only* to flip something in Data Lab is fast, yet hides *how* the underlying state or defect arises organically in production. Conversely, forcing an engineer to rebuild 6 prerequisite entities from scratch on every regression pass or direct-linked step kills momentum. **Bruner's Concreteness Fading** (1966; Goldstone & Son, 2005; Fyfe, McNeil, Son & Goldstone, 2014) provides the exact pedagogical justification for offering **both**:
- Learners build durable understanding by moving across three **linked** stages: **Enactive** (hands-on manipulation creating real objects/state) -> **Iconic** (faded structural diagram stripping noise) -> **Symbolic** (formal API/ledger notation).
- Crucially, **all three modes coexist lifelong** (returning to concrete steps when confused is productive, *not* regression), *and* Bruner explicitly noted that learners already fluent in the symbolic layer **may bypass earlier stages**!
- Equally illuminating is the contrast between ***Oh My Git!*** and ***Learn Git Branching***: *Learn Git Branching* simulates Git in a detached sandbox (weak muscle memory), whereas ***Oh My Git!*** operates on a **real repository** and gives learners **both** a fast card interface *and* the raw built-in terminal side by side!

Every UAT step that depends on pre-existing data, lifecycle state, or a fake-rail fault rule must therefore provide **both** a **Deep Path** and a **Quick Path**—without adding clutter—using a compact **State-Gate Header** directly above the step's core test action:

1. **Read-only Precondition Probe:** `Requires: 1 payment in state AUTHORIZED — [Live state: Found pay_123 (from Step 2.1) / None found]` (pure `GET`; mutates nothing).
2. **Two clean, mutually exclusive tabs/toggles (only ONE expanded at a time so zero clutter!):**
  - **Path A — Deep Path (Recommended for Day-1 Engineers): Story-Chained Output *or* Build By Hand.**
    - *A1 (Story-Chained):* If the engineer arrived sequentially, points directly to the **exact real entity produced by the prior step** (e.g., *"Use `pay_123` from Case 2.1—it already holds $50 waiting for capture"*), showing *causality across the lifecycle*.
    - *A2 (By-Hand From Scratch):* If arriving by direct link (R2), resetting, or wanting full mastery, spells out the **complete step-by-step manual sequence** in the real app/API/merchant console/config to produce that exact precondition from zero—explaining *why* each setup step exists and how the issue itself is organically created!
  - **Path B — Quick Path (User-Operated Data Lab): Produce It Yourself in Data Lab.**
    - Gives a **non-mutating deep link** straight into the real Data Lab screen plus exact manual instructions (e.g., *"In Data Lab -> Fixtures, select Scenario X and set Rail Rule = timeout yourself; return here once the probe turns ready"*). The engineer **still presses the controls inside the real Data Lab**—zero hidden UAT shortcuts—and immediately sees *"What Data Lab just created for you (skipping By-Hand steps 1–4)"* with a 1-click switch to inspect those skipped steps!
3. **Convergence Point:** The moment the read-only Precondition Probe detects valid state in Rust (regardless of Path A or Path B!), both paths converge onto the **exact same test action and Challenge-and-Response verification**—zero duplicated test logic!

Table 4 updates the action-permission matrix cleanly.

| Action Category | Examples | Allowed in UAT? | Role in Learning & Dual-Path Model |
|---|---|---|---|
| **UAT-embedded auto-action** | One-click "Seed for me," "Flip rail from inside guide," "Replay webhook automatically," "Reset DB" button on a UAT step | **NO (Forbidden)** | Hides causal boundaries, induces complacency, strips agency |
| **Manual self-attestation** | Checkbox "I saw it pass" or "Mark step done" | **NO (Forbidden)** | Replaces real Rust switch/ledger proof with opinion (like `"AS REQD"`) |
| **User-operated Data Lab (Path B: Quick Path)** | Deep link to real Data Lab screen + clear manual instructions + summary of *which* by-hand steps it replaces | **YES (Co-equal option)** | Serves experienced engineers, repeat tests, and direct-link entry while keeping Data Lab exercised end-to-end (R7) |
| **Story-chained prior output (Path A1)** | Reusing real entity/state created in the immediately preceding task/scene (e.g., `payment_id` from Step 2.1) | **YES (Default in sequential flow)** | Teaches authentic end-to-end lifecycle continuity and state evolution |
| **By-hand construction from scratch (Path A2)** | Complete step-by-step manual guide to create merchant, auth, ledger state, or fault condition without Data Lab | **YES (Mandatory alongside Path B)** | Grounds Day-1 engineers *enactively* in how the system and bug truly arise |
| **Opaque-noise copy aid** | "Copy" button for a correlation ID, endpoint path, or payload *for pasting into your own terminal* | **Conditional** (human confirms at Gate A) | Avoids useless entropy typing without triggering mutation |
| **Prediction prompt** | 1-line prompt before acting (*"Will money leave the ledger on timeout?"*) | **YES (Recommended)** | Triggers retrieval/testing practice and breaks autopilot clicking |
| **Read-only live verification** | Passive `GET` calls reading real state/ledger/audit records to display *Expected vs. Observed* | **YES** | Realizes aviation Challenge-and-Response with zero mutation |

### 3.3 True Content & Pedagogical Divergence: Beyond "Same Content, Different UI" (Solving Critique 1)

Your first critique exposes the sneakiest LLM failure mode: even when given Zwicky axes for "layout" and "metaphor," language models routinely write **one canonical script** (`Title -> What this is -> Why -> Steps 1..4 -> Expected -> Fold 1 -> Fold 2`) and merely drape it in three CSS grids (sidebar, timeline, table). That violates R9 (*"genuinely different prototypes"*) and explains why `1214`'s Prototype B and C landed within 49 bytes of each other.

Alignment literature explains why: **typicality bias** in human preference data drives mode collapse. In *Verbalized Sampling: How to Mitigate Mode Collapse and Unlock LLM Diversity* (`arXiv:2510.01171`), Zhang et al. model Bradley-Terry preference reward as:

$$r(x, y) = r_{\text{true}}(x, y) + \alpha \log \pi_{\text{ref}}(y \mid x) + \epsilon(x)$$

Analyzing 6,874 equal-correctness pairs from HelpSteer yielded $\hat{\alpha} = 0.57 \pm 0.07$ (Llama 3.1 405B Base) and $\hat{\alpha} = 0.65 \pm 0.07$ (GLM 4.5 Base), both $p < 10^{-14}$. Optimizing RLHF against $\alpha > 0$ sharpens the output distribution by $\gamma > 1$, collapsing onto the safest stereotypical prose skeleton. **Kirk et al. (ICLR 2024, `arXiv:2310.06452`)** confirmed RLHF lowers diversity vs. SFT, while **Yun et al. (EMNLP 2025 Findings, `arXiv:2505.18949`)** proved that **structured prompt templates themselves trigger diversity collapse**. Telling an agent "use 3 distinct concepts" while simultaneously imposing a rigid per-screen prose template (`anchor`, `What+Why`, `Steps`, `Checks`) *literally forces the model to produce identical content in different CSS boxes!*

Applying the task-dependent homogenization taxonomy, factual Rust truth (endpoints, enums, invariants, coverage IDs) *should* stay uniform—while **five conceptual layers** must diverge cleanly from top to bottom:

| Layer | Question That MUST Differ Across Concepts | UI-Only Reskin (FAILS!) | True Concept Divergence (PASSES!) |
|---|---|---|---|
| **L1. Epistemic Frame & Narrative Voice** | *What story is being told, and what is the central mystery/tension?* | Same neutral tutorial voice ("In this step you will test timeout…") | A *forensic investigator* reconstructing a missing $50 vs. an *attacker* trying to double-charge vs. a *builder* upgrading a naive gateway vs. a *translator* decoding bank jargon |
| **L2. Pedagogical Sequence / Order** | *Does explanation come before action, after failure, bottom-up, or reverse-chronological?* | Always Context -> Definition -> Steps -> Verify | **Direct (I-PS)** vs. **Productive Failure (attempt-first PS-I)** vs. **Whole-Task SCM Escalation (v1 -> v2 -> v3)** vs. **All-on-Table Deduction (*Obra Dinn*)** vs. **Reverse Incident Autopsy** |
| **L3. Primary Content Artifact** | *What actual information object occupies the heart of the screen?* | Same prose bullets + check table every time | **Annotated byte-by-byte wire exchange** (*Illustrated TLS*) vs. **Rosetta actor-vocabulary matrix** (*Chants of Sennaar*) vs. **live exploit & defender-log pair** (*Juice Shop*) vs. **diegetic coworker memo + datasheet** (*SHENZHEN I/O*) vs. **hydraulic tank flow** (*MONIAC*) |
| **L4. Cognitive Task & Dual-Path Mechanic** | *What intellectual work does the human perform—and how are Data Lab vs. By-Hand framed?* | Same "follow steps, read table" | Break a naive rule & diagnose why vs. match two actors' contradictory stories vs. reorder causal panels (*Storyteller* / *Move Code Lines*) vs. toggle a single rule-block (*Baba Is You*) vs. play Card (Data Lab) or Terminal (By-Hand) (*Oh My Git!*) |
| **L5. Spatial UI & CSS Placement** | *Where do elements sit visually?* | **Only layer that changed in Round 1!** | Emerges *organically* as a consequence of Layers 1–4 |

**The CSS-Strip Test (New Mandatory Gate):** Strip every HTML tag, CSS rule, SVG graphic, and layout class from Concept A, Concept B, and Concept C—leaving *only* the plain-text sequence of headings, core artifacts, epistemic questions, pedagogical order, and learner tasks. Hand those stripped text outlines to a blind reader: **if the reader says *"these are the same guide rewritten with synonyms,"* the concept round FAILS divergence and must be re-architected at Layers 1–4.**

### 3.4 Panoramic Prototype Scope and Whole-System Design

Asking an agent to prototype only *"the same hard flow from Act 3 or later"* rewards **single-case overfitting**: a clever metaphor can shine on one async timeout flow and collapse on RBAC, config, or Data Lab verification. Van Merriënboer's **Four-Component Instructional Design (4C/ID)** model counters this via the **Whole-Task Principle**: expose learners early to a simplified *whole* model of the real system, sequence task classes from low- to high-interactivity and fidelity, fade scaffolding (worked example -> completion -> independent task), and expand supportive information progressively across task classes. **Reigeluth's Elaboration Theory** sharpens this further: the **epitome** is the simplest *whole authentic task*—**never** a welcome page or table of contents—and each elaboration relaxes one *simplifying condition*, zooming back out ("expanded epitome") to re-integrate the whole. Complementing it, the **Martini Glass** pattern (from *Parable of the Polygons* and Hohman et al., 2020) pairs a guided entry stem (Day-1 orientation) with an open exploration bowl (jump to any subsystem).

Round 2 therefore mandates a **panoramic, clickable three-stop prototype** for every candidate concept:
1. **Stop 1 — Home / Whole-System World:** renders *every* real capability category from the Rust-verified `coverage-matrix.md` (parity explicitly absent), supporting both a Day-1 entry path and direct random access.
2. **Stop 2 — Hard Case A (with working Dual Path!):** walks through the hardest real Act 3+ async/money/failure flow verified from Rust source, showing *complete, un-truncated* steps, **State-Gate Header with both Deep Path (story-chained / by-hand) and Quick Path (user-operated Data Lab)**, prediction prompt, Challenge-and-Response check, dynamic inline micro-glosses, and Two Depths.
3. **Stop 3 — "Next Case" -> Unrelated Case B:** transitions in one obvious click to an *unrelated* subsystem category (such as RBAC denial, webhook signature rejection, admin audit action, or Data Lab setup verification), proving the concept's **content model and epistemic frame** generalize naturally—without awkwardness or boilerplate repetition.

Crucially, Hohman et al. (2020, *Distill*) caution that bespoke interactive articles take days or weeks per piece—closer to building custom websites than writing docs. Every Round 2 concept must prove its **content artifact** runs as a **data-driven template** over structured JSON/Rust metadata, never 40 hand-crafted bespoke animations.

### 3.5 Agent Instruction Adherence, Anti-Goodhart Governance, and Debiased Cold-Reader Gates

Spec-driven development (SDD) guides and human-in-the-loop (HITL) control studies explain why autonomous agents drift past Gate A, bloat specifications, defer to flawed premises, and rubber-stamp their own screens. As `agenticoding.ai` frames it, an agent's proposals *"are probability, not intent"*: durable specs separate the **floor** (acceptance criteria: what must be true) from the **ceiling** (non-goals and hard boundaries—shipping unapproved extras past Gate A still violates intent). Formatting criteria in **EARS notation** (`WHEN [trigger condition] THE SYSTEM SHALL [observable behavior]`) turns qualitative goals into checkable clauses. (ForaSoft's 2026 vendor playbook cites a Faros AI 2026 report claiming +441% PR review time and +243% incidents per PR when teams skip verification—treat as secondary industry reporting illustrating the cost of unverified agent output.)

For governance, Akka's November 2026 review mapping 206 human controls across 225 regulations surfaces four design rules directly relevant to Gate A: require **pre-action approval** before planning begins, **exclude the proposer and builder** from approving or grading their own work, enforce **minimum review friction** against hasty rubber stamps, and **explicitly define timeout/escalation behavior** (never letting silence silently equal approval). Equally, avoid **approval fatigue** by placing hard stops strictly at irreversible intent forks—Gate A (concept choice), Gate B (plan approval), and final acceptance review. Guard against **sycophancy** (post-training reward favoring agreement with flawed premises): instruct agents to flag contradictions between `audit.md` and live Rust code explicitly.

Finally, an author-run or naive LLM **cold-reader test** is systematically unreliable unless engineered against four documented judge biases (Table 5). Note especially how Round 2 adds **missing-step & hidden-assumption probing** to defeat truncation.

| Judge Bias | Documented Empirical Signal | Evidence Source & Vintage | Mitigation for Round 2 Cold-Reader Gate |
|---|---|---|---|
| **Style / Markdown bias** | In a 2026 OpenReview revision (`arXiv:2604.23178v1`), 4 of 5 LLM judges preferred Markdown 73–97% vs. human annotators' 57% (+17 to +40 pp gap; GPT-4o at 53% aligned with humans). | Preprint / OpenReview rebuttal (2026) | Render plain text or real browser screenshots—not raw Markdown syntax—to the cold reader. |
| **Length & verbosity bias** | Padded repetitive lists fooled Claude-v1 and GPT-3.5 91.3% of the time (vs. GPT-4 8.7%, Zheng et al.); revised ablation showed Pro/Llama/Flash favored longer, Claude shorter, GPT-4o neutral—yet *genuine completeness* beat truncation 0.92–1.00. | Secondary review + OpenReview revision (2026) | Separate *filler detection* from *completeness grading*: inject **both** a **padded-filler canary** *and* a **dropped-step / assumed-knowledge canary**! |
| **Position bias** | Swapping slot order let Vicuna-13B beat ChatGPT on 66 of 80 questions (Wang et al., ACL 2024). | Peer-reviewed ACL 2024 | For any pairwise A/B concept comparison, run both orders (A,B and B,A) and treat flips as ties. |
| **Self-preference bias** | Self-preference correlated linearly with self-recognition (Panickssery et al., NeurIPS 2024); vendor blog (Sep 2026) cites Arena study showing 58% own-family picks vs. 34% human. | NeurIPS 2024; vendor blog | Use a fresh session and **different model family** where available—noting direct cross-family efficacy wasn't tested in the cited papers—plus human spot calibration (e.g., Scott's pi). |

---

## 4. The Deep Concept Idea Pool: 8-Axis Morphology, 22 Distinct Concept Seeds, and Hybridization Recipes

This section is the creative heart of the redesign—built specifically to break surface-level monotony and give planners a **rich, deep pool of genuinely divergent ideas** drawn from interactive essays, deductive & engineering games, cognitive science, security training, physical simulators, technical zines, and interactive fiction. Every seed is evaluated on *epistemic philosophy, content artifact, dual-path fit (Data Lab vs. by-hand/story-chained), whole-system reach, and honest failure boundaries*.

*(Note: All Rust-specific routes, enums, and Data Lab bugs remain **not verified**; payment examples below use universal payment-gateway architecture as illustrative placeholders that Round 2 must ground in live Rust code.)*

### 4.1 Expanded 8-Axis Morphological Box (Forcing Content Divergence, Not Just UI Tweaks)

Round 1's 6-axis box leaned too heavily on layout placement. Adding **Pedagogical Order** and **Primary Content Artifact** plus **Dual-Path Framing** yields an 8-axis Zwicky box (`D1`–`D8`). Even just 4 values per axis spans $4^8 = 65,536$ configurations, pruned quickly via pairwise Cross-Consistency Assessment.

| Axis | Dimension | Value A | Value B | Value C | Value D | Value E (Tail) |
|---|---|---|---|---|---|---|
| **D1** | **Epistemic Frame** *(What story IS this?)* | Clearinghouse accounting (truth drift) | Adversarial security (break vs. defend) | Evolution / construction (build from naive) | Forensic investigation (mystery from clues) | Operational craft / translation (run & decode) |
| **D2** | **Pedagogical Order** *(When does theory arrive?)* | **Direct (I-PS):** explain -> act -> verify | **Productive Failure (PS-I):** break first -> learn guard | **SCM Ladder:** whole v1 -> relax 1 constraint | **Reverse Autopsy:** symptom/disaster -> root cause | **All-on-Table Deduction:** whole manifest -> connect clues |
| **D3** | **Primary Content Artifact** *(What lives on screen?)* | Annotated real wire/byte trace | Illustrated comic/zine & coworker memos | Live diff / balance / claim matrix | Exploit + Defender Log pair | Actor-vocabulary Rosetta dictionary / stateful story passage |
| **D4** | **Learner Cognitive Verb** | Reconcile two contradictory realities | Predict failure & diagnose broken naive rule | Attack/probe boundary & inspect defense | Reorder/compose causal panels or rules | Decode domain jargon across actors |
| **D5** | **Dual-Path Data Mechanic** | *Oh My Git!*-style Card (Lab) vs. Terminal (By-Hand) toggle | Story-chained entity baton passed scene-to-scene + Lab bypass | Concreteness-Fading toggle: Enactive Hand -> Iconic -> Symbolic | Tabletop "Setup Inject Card" (Lab) vs. "Manual Fault Steps" | Resettable sandbox loop (*Outer Wilds*): any path feeds same live state |
| **D6** | **Temporal Framing** | Simultaneous before/after snapshot | Live async event timeline (`Delivered`/`Pending`/`Failed`) | Frozen-moment tableau (*Memento Mortem*) | Shift / incident chronology with injects | Timeless invariant / rule-table logic |
| **D7** | **Whole-System Entry** | Global invariant ledger sheet | Full crew/component manifest (*Obra Dinn*) | Layered cutaway blueprint / map | CTF / Attack-Surface Scoreboard | Tower of actors / progressive chapter ladder |
| **D8** | **Spatial UI & Fold** *(CONSEQUENCE, not driver!)* | 2-column mirror + central gutter | Horizontal scannable strip / filmstrip | Single-column zine / dossier + exhibits | Split live-object + docked inspector | Branching graph map + focused scene pane |

### 4.2 Cross-Consistency Pruning Rules

Before drafting any prototype, prune pairs violating hard constraints:
- **Normative bans (zero exceptions):** anything containing UAT-embedded auto-actions, self-attested "Pass" checkboxes, card walls, parity remnants, or *single-path-only* Data Lab dependencies.
- **Anti-gimmick / dual-representation check (McNeil & Jarvin, 2007):** reject metaphors so cute or gamified that learners play with the *skin* instead of grasping the payment gateway (e.g., *Tunic*'s literally unreadable text is banned—adapt only its visual manual-fragment layout!).
- **Split-attention check:** reject pairing a dense 2-column mirror with a separate horizontal onion-skin strip on the same viewport.
- **Anti-tax-form check:** critique of *Papers, Please* notes that pure document cross-checking feels *"about as much fun as doing your taxes"* without exploratory agency; pair rule-checking with live causality, anomalies, or incident stakes.
- **Maintainability check (Hohman et al., 2020):** every concept's primary content artifact (`D3`) must be **data-driven from JSON/Rust metadata**, never 40 bespoke hand-drawn animations.

### 4.3 The 22-Seed Concept Idea Pool (5 Philosophical Families)

Treat this library as **divergent thinking fuel**—not a closed menu. Round 2 planners can adopt a seed wholesale, adapt it to audited Rust realities, or **fuse two or three seeds** using the recipes in Section 4.5.

---

#### Family A — Progressive Construction & Rule Systems (*"Start Simple, Watch Complexity Earn Its Keep"*)

**Seed 1 — Break-and-Fix Escalation ("Why Every Feature Exists")**
- *Inspiration:* Sam Rose's bottom-up interactive essays (*Load Balancing*, *Queueing*, *Memory Allocation*, *Bloom Filters*).
- *Core Epistemic Question:* "What breaks in a *minimal* payment gateway—and which single mechanism fixes *that* exact break?"
- *Unique Content Artifact:* An **Evolution Chain** showing *Version N-1 (Naive)* failing visibly under a real edge case -> *the exact bug* -> *Version N (Actual Rust Rule)* fixing it. Never explains a feature in a vacuum; every capability is introduced as the *scar* of a real failure!
- *Learner Verb & Dual-Path Fit:* Reproduce the break first! **Deep Path:** manually fire two identical requests without an idempotency key (or inherit a captured payment) to witness the problem. **Quick Path:** operate Data Lab's fault rule to inject the exact failure condition fast.
- *Whole-System Reach:* Start Home with a 1-box naive gateway ("Merchant -> Server -> Bank"), then let the engineer expand outward layer-by-layer (Retries/Idempotency, Two-Phase Auth/Capture, Ledger, Webhooks, RBAC, Admin, Data Lab, Reconciliation).
- *Leaky-Metaphor Boundary:* Can imply the system *actually* runs old naive code; make explicit which step disables/omits an input vs. demonstrates a live Rust guard.

**Seed 2 — Toy-to-Real Dual Build ("Two Gateways Side by Side")**
- *Inspiration:* Robert Nystrom's *Crafting Interpreters* (building a simple mental-model implementation *and* the real production engine) and *Nand2Tetris* (building from simple primitives upward).
- *Core Epistemic Question:* "How does the 5-line *kitchen-table version* of this rule map 1-to-1 onto the real distributed Rust gateway?"
- *Unique Content Artifact:* **Paired Pseudocode/Analog <-> Production Reality** panels: e.g., left shows a 4-line paper notebook (`if seen(key) return old_receipt`), right walks the engineer through testing the real Rust endpoint + DB unique constraint + TTL retention!
- *Learner Verb & Dual-Path Fit:* Perform the real action against the *production* Rust gateway and verify every line of the "notebook" matches reality. **Deep Path:** build rows step-by-step in real UI/CLI and trace which line of the notebook updated. **Quick Path:** load equivalent fixture in Data Lab yourself and inspect the mapping.
- *Whole-System Reach:* Naturally covers every subsystem—even RBAC ("a bouncer's clipboard -> JWT/permission middleware") and Reconciliation ("comparing bank paper statement vs. notebook -> nightly settlement matcher").
- *Leaky-Metaphor Boundary:* Oversimplified toy logic can hide concurrency races; Fold 1 must explicitly flag *"Where the toy breaks under concurrency (and how Rust locks/transactions fix it)."*

**Seed 3 — Simplifying Conditions Whole-Task Ladder**
- *Inspiration:* Charles Reigeluth's Elaboration Theory & Simplifying Conditions Method (SCM).
- *Core Epistemic Question:* "What is the *simplest complete real payment*—and what happens as we drop one comfortable assumption at a time?"
- *Unique Content Artifact:* **Epitome -> Constraint-Toggle Ladder**: Task Class 1 executes a full real payment under ideal conditions (*single currency, immediate capture, instant approval, happy path*). Each subsequent rung removes **one** simplifying condition (*"Now the network drops the reply"*, *"Now capture happens later"*, *"Now the caller retries"*, *"Now the caller lacks permission"*, *"Now a partial refund occurs"*)—always running a **whole** transaction, never isolated fragments.
- *Learner Verb & Dual-Path Fit:* Predict what changes when *one* condition flips, run the whole flow, zoom back out to the Expanded Epitome. **Deep Path:** organic story chain carries the payment across rungs, OR build fresh by hand. **Quick Path:** Data Lab sets that exact dropped condition (e.g., rail latency/timeout/role fixture) so you can jump straight into Rung 5 by direct link!
- *Whole-System Reach:* Outstanding for onboarding—even RBAC, webhooks, and admin ops become "removing the assumption that everyone is trusted / synchronous / automated."
- *Leaky-Metaphor Boundary:* Reigeluth notes sequencing benefits matter most for *large, tightly interrelated* domains; keep cross-links open so experienced engineers aren't locked inside Rung 1.

**Seed 4 — Mutable Rule-Blocks Sandbox**
- *Inspiration:* *Baba Is You* (rules rendered as physical, inspectable clauses you rearrange to see behavior flip).
- *Core Epistemic Question:* "Which *exact gateway rule* is currently active, and what happens when we swap one rule block?"
- *Unique Content Artifact:* **Active Rule-Sentence Strip** at the heart of every screen: concise, formal-yet-plain clauses such as `[AUTH] -> PLACES -> [HOLD]`, `[TIMEOUT] -> IS -> [UNKNOWN]`, `[LEDGER] -> MUST SUM -> [ZERO]`, `[ADMIN] -> REQUIRES -> [ROLE]`. Changing a real test-server config or fake-rail rule flips a clause visibly—and the engineer tests the consequence!
- *Learner Verb & Dual-Path Fit:* Contrast outcomes before/after toggling a real Data Lab rule or config flag. **Quick Path:** flip a rule block's linked real Data Lab switch yourself. **Deep Path:** construct the same rule condition manually via API/config/multi-step scenario (e.g., forcing decline or duplicate delivery by hand) so you see the rule isn't magic.
- *Whole-System Reach:* Unifies config, RBAC, state machine, fraud/limits, webhooks, and Data Lab fault injection under *one* razor-sharp visual grammar!
- *Leaky-Metaphor Boundary:* Don't imply users can *mutate immutable Rust code invariants* (like zero-sum ledger enforcement)—distinguish **Mutable Test-Rail/Config Rules** from **Locked Rust Laws**!

---

#### Family B — Forensic, Investigative & Red-Team Deduction (*"Don't Take Our Word For It—Investigate It"*)

**Seed 5 — All-Clues-on-Table Manifest Audit**
- *Inspiration:* *Return of the Obra Dinn* (Lucas Pope: reveal **all 60 portraits + ship map + roster up front** instead of hoarding clues; **batch-of-three validation** to stop wild guessing; **uniform generic questions** across every entity; zero fail states).
- *Core Epistemic Question:* "Here is the *entire* gateway manifest—every state, actor, rail, and failure—on day one. Which evidence links each real outcome to its exact cause?"
- *Unique Content Artifact:* **Complete Gateway Roster & Causal Verdict Logbook**: Home opens like a clean, un-hidden blueprint listing every capability, role, and state upfront—nothing locked behind secret acts. Each case freezes a real transaction moment (*Memento Mortem* style) and asks the *same three uniform diagnostic questions*: **(1) What changed on our side? (2) What happened externally? (3) Which rule explains the gap?**
- *Learner Verb & Dual-Path Fit:* Produce a real trace, inspect frozen evidence across Ledger/Logs/Webhook/Rail, and verify deductions in **batches** backed by real Rust `GET` reads (never guessing—avoiding *Obra Dinn*'s unblurring-vs-sufficiency pitfall by labeling explicitly `"All evidence available"` vs. `"Verified in Rust"`). **Deep Path:** cause the real event by hand/story chain. **Quick Path:** trigger the scenario state inside Data Lab yourself to populate the frozen scene.
- *Whole-System Reach:* Exceptional for Day-1 orientation—zero "mid-story" feeling because the entire map is literally on the table from minute one.
- *Leaky-Metaphor Boundary:* Mystery tone shouldn't omit instruction for beginners; provide explicit subgoal-guided steps *how* to generate/find evidence (unlike *Obra Dinn*'s intentionally minimal hints).

**Seed 6 — Ledger Crime-Scene Detective**
- *Inspiration:* *SQL Murder Mystery* (Knight Lab) and *Database Detective*—investigate a discrepancy using real queries against a real database.
- *Core Epistemic Question:* "A merchant says '$50 vanished' (or 'I was charged twice'). Follow the real DB, ledger, outbox, and audit trail until you prove what actually happened."
- *Unique Content Artifact:* **Case Brief + Read-Only Evidence Queries** (real copyable SQL/HTTP inspection queries—never auto-executed blindly—plus expected column meanings) leading the engineer directly to `payments`, `attempts`, `ledger_entries`, `idempotency_keys`, and `outbox_events`.
- *Learner Verb & Dual-Path Fit:* **Forensic querying + state reconstruction.** **Deep Path:** run prior steps by hand (creating the duplicate retry or timeout *yourself* so you watch the crime scene form!). **Quick Path:** load the reproducible discrepancy scenario inside Data Lab yourself, then investigate it cold!
- *Whole-System Reach:* Turns *every* operational nightmare (reconciliation mismatch, stuck `UNKNOWN`, dead webhook worker, unauthorized admin override, broken Data Lab fixture) into a memorable 5-minute whodunit.
- *Leaky-Metaphor Boundary:* Real engineers need both *writing* (creating flows) and *reading* (forensics); pair query clues with manual reproduction steps so learners don't become read-only auditors.

**Seed 7 — Purple-Team "Break & Defend" Scoreboard**
- *Inspiration:* *OWASP Juice Shop* (Score Board, Tutorial Mode overlays, Coding/Patch context, and **"What defenders see"** logs/alerts), *PortSwigger Web Security Academy*, and *TryHackMe*.
- *Core Epistemic Question:* "If I were an attacker, a buggy mobile app, or a hostile network trying to *steal money, double-charge, forge a webhook, or bypass RBAC*—what happens, and what proves the gateway stopped me?"
- *Unique Content Artifact:* **Attack Card <-> "What Defenders See" Dual Proof**: Every case pairs **(1) The Attempt** (the exact malicious/buggy request to send yourself) with **(2) Blast Radius Prevented**, **(3) What Defenders See** (exact Rust rejection log, HTTP status, audit alert, metric counter, zero ledger delta), and **(4) Where the Guard Lives** (`file:line` in Fold 2).
- *Learner Verb & Dual-Path Fit:* Try to break the system safely on the test server! **Deep Path:** craft/replay the real bad signature, stale timestamp, reused key with altered amount, or wrong-role token by hand (or grab the live payload from the preceding step!). **Quick Path:** use Data Lab's fault/fixture setup yourself (e.g., forge webhook helper or unprivileged test account) to reach the exact attack surface fast.
- *Whole-System Reach:* Naturally excels on security, RBAC, idempotency mismatches, stale webhooks, invalid state transitions, partial-refund over-claims, reconciliation anomalies, and rate/admin limits—*with a dedicated "Happy-Path Baseline" prologue so Day-1 novices learn normal flow before attacking it*.
- *Leaky-Metaphor Boundary:* Happy-path discovery/onboarding must come *first* so engineers understand what a legitimate payment looks like before trying to break it.

**Seed 8 — Causal Reconstruction Scroll**
- *Inspiration:* *The Case of the Golden Idol* (fill-in-the-blank causal scroll reconstructed from multi-room frozen clues).
- *Core Epistemic Question:* "Can you complete the 3-line causal truth sentence of what *just happened* across Merchant, Gateway, Ledger, and Rail?"
- *Unique Content Artifact:* **Structured Mad-Lib Proof Scroll** backed by real Rust verification: e.g., *"When `[Client retried with SAME key]` after `[Rail timed out]`, the gateway saved `[UNKNOWN]`, posted `[$0 to ledger]`, and `[refused to re-charge PSP #2]`."* Slots pull from real choices (active generation/retrieval effect!) *verified directly against observed Rust state*—not subjective guessing.
- *Learner Verb & Dual-Path Fit:* Execute the scenario, inspect raw artifacts, fill the causal scroll *before* Fold 1 confirms/explains! **Deep Path:** build each room's evidence via manual steps or story chain. **Quick Path:** stage rooms quickly via user-operated Data Lab.
- *Whole-System Reach:* Works identically on async flows, RBAC denials, admin actions, reconciliation breaks, and Data Lab self-tests.
- *Leaky-Metaphor Boundary:* Avoid turning slots into trivial vocabulary trivia; keep slots tightly bound to *causal invariants* that learners actually have to check in live output!

---

#### Family C — Physical, Annotated & Diegetic Media (*"See the Conservation Law, Read Every Byte"*)

**Seed 9 — Hydraulic Conservation Machine**
- *Inspiration:* **MONIAC** (the physical hydraulic economic computer modeling monetary inflows, outflows, reservoirs, and locks) + **Bret Victor's** cutaway/interactive mental models.
- *Core Epistemic Question:* "If every cent is *incompressible water* that can never appear out of thin air or vanish—which tank holds it right now, which valve is closed, and where is the leak?"
- *Unique Content Artifact:* **Conservation-of-Value Schematic** (data-driven SVG reservoirs, NOT a card wall): `Customer Bank` -> `Auth Hold Lock` (volume *reserved*, not drained!) -> `Clearing Tank` -> `Merchant Balance` + `Fee Basin`. Double-entry zero-sum becomes *immediately intuitive to a child*: total fluid across all tanks never changes! A **timeout** is an *opaque fogged pipe* where the valve gauge can't be read (`UNKNOWN`); **reconciliation** measures the external bank tank against ours!
- *Learner Verb & Dual-Path Fit:* Trigger a real flow and watch the schematic *reflect real read-only Rust balances/holds* (never fake animated values!). **Deep Path:** push real auth/capture/refund/payout calls by hand or sequentially so you watch the exact tank volumes shift one step at a time. **Quick Path:** use Data Lab yourself to fill a starting reservoir (e.g., settled balance ready for refund/dispute).
- *Whole-System Reach:* Unbeatable intuition for money rules (holds, captures, partial refunds, fees, ledger zero-sum, payouts, reconciliation). Less literal for RBAC/config (model those as *Valve Key/Lock Badges* gating pipes—honestly noting where the metaphor ends!).
- *Leaky-Metaphor Boundary:* Digital settlement nets in batches and fees vary; don't let visual polish tempt you into **hardcoded animations**—water levels *must* bind to live `GET` ledger sums (or display `PREVIEW FIXTURE — NOT LIVE` in static prototypes).

**Seed 10 — Byte-by-Byte Annotated Wire Walkthrough**
- *Inspiration:* *The Illustrated TLS 1.3 Connection* and *The Illustrated QUIC Connection* (annotate *every single byte/field* of a real captured exchange beside plain-English explanations).
- *Core Epistemic Question:* "What is *literally traveling over the wire and hitting the database*—every header, field, signature, state enum, and ledger row explained inline with zero hand-waving?"
- *Unique Content Artifact:* **Live / Captured Wire Dissection**: Real HTTP requests, responses, webhook headers (`Signature`, timestamp, raw body bytes), idempotency headers, and ledger posting rows—with **spatial, color-matched callout lines** explaining *every single meaningful field right next to it* (crushing Chandler & Sweller's **split-attention effect**!). *Nothing* is glossed over, yet zero separate prose essay bloats the page!
- *Learner Verb & Dual-Path Fit:* Produce a real request/webhook exchange and compare your live fields side-by-side against the annotated specimen. **Deep Path:** construct and send the request yourself (seeing *why* altering 1 byte breaks HMAC!). **Quick Path:** trigger the Data Lab fixture/webhook builder yourself and dissect the resulting real wire artifact.
- *Whole-System Reach:* Works natively for **100%** of HTTP APIs, RBAC headers/JWT claims, webhooks, admin audit logs, reconciliation CSV lines, and Data Lab control calls!
- *Leaky-Metaphor Boundary:* Pure wire density can intimidate a Day-1 non-coder unless wrapped in a **plain-English surface headline + collapsible byte layers** (Surface = 4 plain labeled fields; Fold 2 = every header/byte!).

**Seed 11 — Diegetic Field-Zine & Bench Datasheets**
- *Inspiration:* Julia Evans' ***Wizard Zines*** (friendly, illustrated, fundamentals-first printable guides demystifying `tcpdump`, `strace`, DNS, and Git using raw inspection) + Zachtronics' ***SHENZHEN I/O*** / ***EXAPUNKS*** (printable datasheets, application notes, *TRASH WORLD NEWS* zine, and **in-world coworker emails** giving the human *why* behind every spec).
- *Core Epistemic Question:* "What would the **warmest, clearest senior engineer on your team** sketch on a 1-page comic sheet + 1-page spec datasheet to teach you this subsystem in 4 minutes?"
- *Unique Content Artifact:* **One-Page Illustrated Comic Sheet + Compact Datasheet Spec**: Panel 1–4 tiny monochrome-ink stick-figure/box diagrams carrying the intuition (*"Oh, THAT's why we return 200 only AFTER enqueueing!"*) paired with a **real 1-page technical datasheet** (state table, error codes, limits, Rust paths) and a 2-line *requester note* ("Ops pinged us because customers saw double charges…") providing immediate human *why*!
- *Learner Verb & Dual-Path Fit:* Use the datasheet *like a real bench engineer* to run manual tests on the live server! **Deep Path:** follow the hands-on "Bench Exercise" step-by-step from scratch or prior ticket. **Quick Path:** use the "Data Lab Jumper" note pointing to the real Data Lab setting when testing deep edge cases.
- *Whole-System Reach:* Shockingly universal—every subsystem (RBAC, retries, reconciliation, background jobs, Data Lab bugs) naturally becomes a standalone 1-page zine issue in a cohesive **Engineering Field Guide**!
- *Leaky-Metaphor Boundary:* *SHENZHEN I/O*'s 30+ page manual has a steep curve and can feel like homework if too dense; enforce *Wizard Zines*' fundamentals-first, warm plain-English clarity—and keep diagrams *data-driven SVG/CSS wireframes* or reusable templates rather than costly bespoke illustrations per endpoint.

**Seed 12 — Comic-Panel Outcome Composer**
- *Inspiration:* *Storyteller* (arrange comic panels in sequence to satisfy a specific outcome title) + Bret Victor's *onion-skinning / flattening time*.
- *Core Epistemic Question:* "Why does *the order* of these 4 events turn a safe payment into a double charge—or a lost webhook?"
- *Unique Content Artifact:* **Ordered Storyboard Strip** of concrete event frames (`[Persist intent]` -> `[Call PSP]` -> `[Timeout]` -> `[Crash/Retry]`), contrasting the **Safe Order** vs. **Broken Order** side by side (e.g., returning `200 OK` *before* enqueueing the webhook vs. *after* persisting it!).
- *Learner Verb & Dual-Path Fit:* Arrange/predict the sequence first, then execute the real scenario in the live server and watch real backend timestamps populate the comic strip! **Deep Path:** trigger events in order manually (or continue from prior scene's state). **Quick Path:** use Data Lab fault timing rules yourself (e.g., delay webhook, force timeout) to test the edge order.
- *Whole-System Reach:* Superb for concurrency, ordering, sagas, retries, webhooks, outbox relay, and reconciliation timing.
- *Leaky-Metaphor Boundary:* Static CRUD/RBAC/health screens have trivial 2-panel sequences; reserve the multi-panel swap mechanic for ordered/stateful flows and use a 2-panel Gate Frame (`[Caller Request]` -> `[Guard Verdict]`) for stateless checks.

---

#### Family D — Live Operations, Time & Crisis Simulation (*"Step Into the Shift"*)

**Seed 13 — Clearinghouse Border Desk (Upgraded with Exploration)**
- *Inspiration:* *Papers, Please* (border inspector applying an **evolving rulebook**—Day 1 simple rules, Day 2 new rule stamped in—while inspecting real incoming artifacts).
- *Core Epistemic Question:* "You're on the clearinghouse desk. Today's rulebook has N active rules. Should this incoming request/webhook/refund be **Approved, Held (`UNKNOWN`), Rejected, or Escalated**—and why?"
- *Unique Content Artifact:* **Desk Packet (Incoming Artifact) + Living Rulebook Stamp Margin**: Each step places a *real* incoming API call, webhook, refund, or admin request on the desk alongside the exact rule clauses that govern it (starting with 2 rules on Day 1 and adding rules cleanly—zero mid-story shock!).
- *Learner Verb & Dual-Path Fit:* **Explicitly mitigate the "feels like doing taxes" critique:** pair rule inspection with *interactive anomaly discovery* ("Spot which 1 field forged this webhook!"), real state probing, and short incident context. **Deep Path:** generate the incoming packet yourself via real API/checkout/story chain. **Quick Path:** operate Data Lab yourself to stamp/generate an edge-case packet (e.g., expired signature, partial refund over balance).
- *Whole-System Reach:* Exceptional fit for RBAC, validation rules, idempotency mismatches, webhook HMAC/timestamp checks, capture limits, and dispute/refund approvals!
- *Leaky-Metaphor Boundary:* Do not add artificial countdown timers or punitive fail states; learning engineers need calm, repeatable space to check every rule.

**Seed 14 — Incident-Response Tabletop Deck**
- *Inspiration:* Black Hills InfoSec's ***Backdoors & Breaches*** (collaborative IR card game built on *Procedure*, *Inject*, and *Pivot* mechanics + Incident Captain storytelling).
- *Core Epistemic Question:* "An operational anomaly just fired (**Inject**). Which **Procedure** (real check/tool) diagnoses it—and what happens when a **Pivot** complicates it?"
- *Unique Content Artifact:* **Structured Tabletop Triad:** **(1) Inject** (realistic symptom: *"Webhook relay stopped"*, *"Bank settlement CSV differs by $12"*), **(2) Procedure Play** (real manual diagnostic step in app/logs/Data Lab—never fake dice replacing real Rust proof!), **(3) Pivot** (secondary twist: *"Merchant retried with same key while PSP timed out!"*).
- *Learner Verb & Dual-Path Fit:* Run real diagnostic procedures and verify real recovery! **Deep Path:** reproduce the Inject condition by hand or inherit a broken state from an earlier task. **Quick Path:** trigger the Inject condition *yourself* via Data Lab's real fault toggles (turning Data Lab into the game's **Inject Engine**!).
- *Whole-System Reach:* Fits operations, background jobs, reconciliation, failure paths, observability, admin actions, and Data Lab end-to-end like a glove!
- *Leaky-Metaphor Boundary:* **Do NOT use random dice rolls for pass/fail** (unlike tabletop play)—pass/fail MUST always read deterministic Rust state! And start novices with 2 calm "Normal Day" walkthroughs before injecting crises.

**Seed 15 — Live Clearinghouse Shift (GameDay Model)**
- *Inspiration:* **AWS GameDay** (hands-on live distributed-systems scenarios illustrating real trade-off consequences in a safe sandbox).
- *Core Epistemic Question:* "You're taking the morning shift at a real payment gateway. Handle 4 realistic tickets end to end—normal checkout, stalled rail, bad webhook, reconciliation gap—and leave the books balanced."
- *Unique Content Artifact:* **Shift Queue + Live Clearinghouse Health Strip + Post-Shift Debrief**: A handful of cohesive, realistic operational tickets *chained into one merchant's day* (Merchant A sells -> ships -> refunds -> disputed -> settled), giving *every* step immediate human purpose!
- *Learner Verb & Dual-Path Fit:* **Natural habitat for Story-Chained Data (Path A1)!** Ticket 2 literally consumes Ticket 1's real `payment_id`; Ticket 3 consumes Ticket 2's capture! Yet **Path A2 (by hand from zero)** and **Path B (Data Lab Quick Path)** stay right inside each ticket's State-Gate Header for direct-link arrivals!
- *Whole-System Reach:* Possibly the *strongest* emotional cure for "dropped in the middle of a story"—because you *are* following one coherent shift from opening bell to ledger sign-off!
- *Leaky-Metaphor Boundary:* Avoid artificial scoring pressure or hidden dependencies between tickets; every ticket must remain 100% standalone via direct link using the State-Gate Header.

**Seed 16 — Knowledge-Gated Sandbox Loop**
- *Inspiration:* ***Outer Wilds*** ("metroidbrainia": **zero artificial locks**, the *entire* world is open, and progress is purely your *growing mental model* across resettable runs).
- *Core Epistemic Question:* "Nothing is artificially locked behind Act 1—your *only* gate is understanding how the connected rooms affect each other across clean test runs."
- *Unique Content Artifact:* **Rumor / Dependency Web** (plain graph of how subsystems link—e.g., *Auth -> Hold -> Capture -> Outbox -> Webhook -> Reconciliation*) where each node holds concise **Verified Facts** *you proved* on the live test server (blank until verified via real Rust checks!).
- *Learner Verb & Dual-Path Fit:* Jump anywhere freely; run experiments, reset cleanly when messy, keep every *verified fact*! **Deep Path:** trace full multi-room chains by hand across clean resets. **Quick Path:** jump directly into late-game subsystems (like Reconciliation or Disputes) by setting preconditions yourself in Data Lab!
- *Whole-System Reach:* Ideal for **senior/experienced engineers** AND Day-1 explorers who resent rigid linear wizards—with an optional "Recommended First Loop" pointer so novices never feel lost.
- *Leaky-Metaphor Boundary:* Pure *Outer Wilds* gives almost no directions; UAT **must** still display a clear Day-1 starting beacon and full step-by-step subgoal guides on every node.

---

#### Family E — Language, Dual-Mode Craft, Contrast & Branching (*"Decode, Contrast, Choose Your Depth"*)

**Seed 17 — Actor-Language Rosetta Tower**
- *Inspiration:* ***Chants of Sennaar*** (decipher each culture's glyphs/vocabulary in a personal notebook until two cultures' words line up on one page!) + ***Tunic*** (visual manual fragments assembled as you explore—readable, NOT encrypted!).
- *Core Epistemic Question:* "This system speaks **5 different dialects**—*Everyday Child/Customer*, *Merchant API*, *Internal Rust State*, *Double-Entry Ledger*, and *External Bank/Rail*. How does *one* event translate across all five?"
- *Unique Content Artifact:* **5-Column Rosetta Translation Table** (generated from `glossary.json` + live Rust payloads!): e.g., row `Auth Hold`: Child (*"Put $50 aside, don't take it yet"*) | Merchant (`authorized`) | Rust Enum (`...`) | Ledger (`pending hold / $0 settled`) | Bank/Rail (`pre-auth`). Every case *literally* reveals one slice of the Rosetta Stone and shows its live translation!
- *Learner Verb & Dual-Path Fit:* Match real actions to their 5-actor translations and resolve apparent contradictions (e.g., why *"Customer sees -$50 pending"* while *"Merchant balance shows $0"*!). **Deep Path:** execute flows by hand and watch *all five actors* update differently. **Quick Path:** trigger the state via Data Lab yourself to compare how Bank/Rail dialect differs from Merchant dialect.
- *Whole-System Reach:* Directly cures the #1 Day-1 payment confusion (*jargon mismatch across docs, code, UI, and bank terms*!) and scales effortlessly to RBAC, admin, webhooks, and Data Lab.
- *Leaky-Metaphor Boundary:* *Chants of Sennaar* makes you *guess* meanings with zero translations; in UAT, reveal definitions openly (use optional 1-line "guess the translation" retrieval prompts rather than withholding answers!).

**Seed 18 — Dual-Mode Card-vs-Terminal Deck (Native Dual-Path Architecture!)**
- *Inspiration:* ***Oh My Git!*** (visualizes a **real** repository live—letting you *either* play **high-level visual cards** *or* drop directly into the **real built-in terminal**, avoiding *Learn Git Branching*'s detached simulation!).
- *Core Epistemic Question:* "Show me *both* the fast high-level lever (Data Lab) *and* the exact raw step-by-step equivalent (By-Hand API/UI)—bound to the **same real Rust state**."
- *Unique Content Artifact:* **Paired Two-Track Action Sheet** (the *cleanest native expression of your Critique 3!*): Left track displays **Manual By-Hand Track** (explicit UI clicks / raw `curl` / story-chained input—zero magic); Right track displays **Data Lab Fast-Card Track** (pointing directly to the exact *user-operated* Data Lab control that produces the equivalent state!). Center shows the **live read-only Rust state graph** confirming both tracks land in the *exact same real state*!
- *Learner Verb & Dual-Path Fit:* **Natively dual-path on every single step**—engineer chooses either track per precondition (even switching mid-flow, e.g., Data Lab to seed merchant -> By-Hand to run the timeout!). *Critical:* Cards do **NOT** execute silently inside the UAT; they deep-link / instruct the human on the real Data Lab screen!
- *Whole-System Reach:* Scales 100% uniformly across every capability in `coverage-matrix.md` and proves R7 (Data Lab completeness) on *every* single station that has a Data Lab helper!
- *Leaky-Metaphor Boundary:* If two tracks appear simultaneously with full prose, the screen risks doubling visual density; **collapse the inactive track behind a 1-click toggle** (showing a 1-line preview of what it replaces) so only the chosen track fills working memory!

**Seed 19 — Two-Reality Clearinghouse Mirror (Upgraded)**
- *Inspiration:* Core payment-systems philosophy (local DB belief vs. external bank truth) + *Concreteness Fading* (`Enactive -> Iconic -> Symbolic` + reverse check).
- *Core Epistemic Question:* "When does **what our database believes** drift apart from **what the outside world actually did**—and how do we heal the gap?"
- *Unique Content Artifact:* **Two-Reality Mirror split by a Named Trust/Failure Boundary** (`Network Wire`, `Auth Gate`, `Clock/Expiry`, `Bank Settlement File`). Includes **reverse exercises** per Concreteness Fading: *"Here are 4 raw ledger rows—which real-world event created them?"*
- *Learner Verb & Dual-Path Fit:* Predict where the drift happens, act in real world, pull read-only state on *both* sides of the boundary gutter. **Deep Path:** trigger the drift by hand/story chain so you watch the exact instant left and right diverge. **Quick Path:** stage the diverged state via Data Lab yourself (e.g., bank settlement line missing locally) and verify reconciliation catches it!
- *Whole-System Reach:* Natural home for payments, `UNKNOWN`, webhooks, ledger invariants, reconciliation, and RBAC (where the gutter becomes *Caller Claim* vs. *Server Permission Verdict*).
- *Leaky-Metaphor Boundary:* Slightly less evocative for static health/config/seed setup checks; treat those as "Pre-Flight Calibration" before entering the mirror.

**Seed 20 — Stateful Branching Story Graph**
- *Inspiration:* ***Twine*** (visual passage map exposing dead ends/bottlenecks, single-file HTML prototype) and ***Ink / Inky*** (plain-text git-friendly stateful conditional prose like `{ visited_timeout: ... }`).
- *Core Epistemic Question:* "How does *what just happened to this payment* (approved vs. declined vs. timed out vs. retried) reshape what can happen next—and which choices leave money stranded?"
- *Unique Content Artifact:* **State-Aware Interactive Narrative** backed by a clean visual **Passage Graph** (so you *always* see every branch, dead end, and recovery loop—never dropped mid-story!). If you came from `Timeout`, the next passage reads *"Your payment `pay_123` is stuck in `UNKNOWN`—here is why Capture is blocked."* If you arrived by direct link, the graph automatically offers Path A2 (by hand) or Path B (Data Lab) to reach that exact knot!
- *Learner Verb & Dual-Path Fit:* Choose branches deliberately (*what if I try to capture an expired hold?* *what if I refund twice?*), seeing live downstream consequences on the Rust server!
- *Whole-System Reach:* Literally mirrors the **Rust payment state machine** as a readable, explorable story graph—while RBAC/admin/Data Lab attach as orthogonal branch gates!
- *Leaky-Metaphor Boundary:* Unchecked branching explodes state complexity (Twine guidance warns you need a strict variable schema from day one); generate prose conditions strictly from **real Rust state enums**, never ad-hoc boolean spaghetti!

**Seed 21 — Safety Officer's Falsification Dossier (Upgraded)**
- *Inspiration:* Aviation Challenge-and-Response checklists (**Degani & Wiener**, NASA CR-177549) + *Obra Dinn* batch-verification anti-guessing.
- *Core Epistemic Question:* "Assume this gateway *is broken* until proven innocent. What exact evidence falsifies or proves each safety guarantee?"
- *Unique Content Artifact:* **Compact Claim Ledger + Exhibit Bundle**: Every row is a falsifiable safety guarantee (*"G-14: Timeout never double-charges"*), listing required **Exhibits** (`Ledger Delta`, `PSP Attempts`, `Audit Log`, `Webhook Status`) read directly via `GET` from Rust!
- *Learner Verb & Dual-Path Fit:* Try to *disprove* the guarantee using real actions! **Deep Path:** construct the stress scenario step-by-step by hand (or chain from prior exhibit). **Quick Path:** use Data Lab yourself to set up the hazard exhibit fast. Verification requires *real switch/DB readings*, never `"AS REQD"` or human ticks.
- *Whole-System Reach:* Zero awkwardness anywhere—RBAC, migrations, Data Lab, admin actions, webhooks, and reconciliation are *all* naturally falsifiable safety claims!
- *Leaky-Metaphor Boundary:* Formal tone can feel dry to spatial/visual learners; pair each Claim Exhibit with one concise concrete numeric example inside Fold 1.

**Seed 22 — Productive-Failure Lab ("Try It First, Learn the Guard Second")**
- *Inspiration:* Manu Kapur's **Productive Failure / PS-I** (*Problem Solving first, Instruction second*; **Sinha & Kapur 2021** meta-analysis: $d = 0.36$, 95% CI $[0.20, 0.51]$ on conceptual understanding & transfer over direct instruction, with no loss in procedural knowledge!).
- *Core Epistemic Question:* "If *you* had to solve this payment problem from scratch (lost network reply, duplicate click, stale webhook)—what naive fix would you try, *how* does it fail, and how does the Rust gateway solve it instead?"
- *Unique Content Artifact:* **Two-Phase Challenge Screen** designed strictly to Kapur's fidelity rules:
  - *Phase 1 — Generation & Contrast:* Give the problem + **intuitive perceptual contrasts** (e.g., 3 tempting naive designs: *"Auto-retry immediately"*, *"Charge PSP #2"*, *"Mark failed & ask user to pay again"*)—ask the engineer to pick/test/predict! Show the *exact consequence* of each naive attempt!
  - *Phase 2 — Consolidation (Unmasking the Gateway):* Side-by-side comparison mapping *why* each naive approach fails onto the **exact Rust invariant**, followed by verifying the real gateway's behavior on the test server!
- *Learner Verb & Dual-Path Fit:* Active engineering judgment before passive reading! **Deep Path:** test the real behavior manually step-by-step (or inherit prior failure state). **Quick Path:** use Data Lab yourself to reproduce the contrasting fault conditions rapidly without tedious setup!
- *Whole-System Reach:* Exceptional for the *hard conceptual core* (idempotency, `UNKNOWN`, double-entry, webhooks, outbox, reconciliation, RBAC edge cases).
- *Leaky-Metaphor Boundary:* **Critical research caveat:** for *pure procedural fluency* (e.g., "how to rotate an API key" or "how to run Data Lab setup"), **Direct Instruction (I-PS) outperforms PS-I**! Pair Seed 22 strictly with conceptual/design-invariant cases, using crisp guided steps for routine setup!

---

### 4.4 High-Density Comparison Matrix of All 22 Concept Seeds

| # | Seed Name | Family | Epistemic Order (`D2`) | Primary Content Artifact (`D3`) | Dual-Path Fit (Lab vs. Hand/Chain) | Best Subsystem Fit | Biggest Risk / Limit |
|---|---|---|---|---|---|---|---|
| 1 | Break-and-Fix Escalation (Sam Rose) | A | PF / Incremental | Naive vs. Fixed Evolution Chain | High (reproduce break either way) | Onboarding, guards, retries | Don't imply old code actually runs |
| 2 | Toy-to-Real Dual Build (*Crafting Interpreters*/*Nand2Tetris*) | A | SCM / Contrast | Toy Analogy <-> Real Rust Panel | High (map either setup to toy) | Whole system (broad clarity) | Toy hides concurrency races |
| 3 | Simplifying Conditions Ladder (Reigeluth) | A | SCM Whole-Task | Epitome -> Constraint Toggles | Strong (chain rungs or Lab jump) | Day-1 learning curve | Keep open jump for experts |
| 4 | Mutable Rule-Blocks Bench (*Baba Is You*) | A | Direct / Toggle | Active Rule-Sentence Strip | Strong (Lab switch vs. hand cfg) | Config, RBAC, rails, invariants | Separate mutable vs. locked rules |
| 5 | All-Clues-on-Table Audit (*Obra Dinn*) | B | All-on-Table | Full Roster + 3 Uniform Qs | High (Lab or hand creates scene) | Whole-system Day-1 map | Needs explicit setup steps |
| 6 | Ledger Crime-Scene Detective (*SQL Murder Mystery*) | B | Reverse Autopsy | Case Brief + Read-Only Queries | Strong (create crime vs. Lab stage) | Reconciliation, DB, stuck states | Balance reading with writing |
| 7 | Purple-Team Break & Defend (*Juice Shop*) | B | Adversarial | Attempt + "What Defenders See" | High (hand craft vs. Lab helper) | Security, RBAC, webhooks, fraud | Needs calm happy-path prologue |
| 8 | Causal Reconstruction Scroll (*Golden Idol*) | B | Retrieval-First | Fill-in-the-Blank Proof Scroll | High (verify live state after action) | Async, failures, invariants | Keep slots causal, not trivia |
| 9 | Hydraulic Conservation Tank (MONIAC) | C | Concrete -> Symbolic | Reservoir/Valve Conservation SVG | High (tank levels bind live `GET`) | Money rules, holds, ledger | Less literal for RBAC/config |
| 10 | Byte-by-Byte Wire Log (*Illustrated TLS/QUIC*) | C | Direct / Integrated | Annotated Real Request/Webhook | High (send raw vs. Lab trigger) | APIs, HMAC, JWT, CSV, logs | Hide density behind fold layers |
| 11 | Diegetic Zine + Datasheets (*Wizard Zines*/*SHENZHEN I/O*) | C | Direct / Story | 1-Page Comic + Spec + Coworker Note | High (bench manual + Lab jumper) | Entire gateway (issue-per-topic) | Avoid 30-page manual bloat |
| 12 | Comic-Panel Outcome Composer (*Storyteller*) | C | Contrast / Order | Safe vs. Broken Order Storyboard | High (trigger order vs. Lab delay) | Async, webhooks, outbox, retries | Simple 2-panel for CRUD/RBAC |
| 13 | Clearinghouse Border Desk (*Papers, Please*) | D | Incremental Rules | Incoming Packet + Living Rulebook | High (hand packet vs. Lab packet) | RBAC, validation, webhooks, limits | Guard against "tax form" feel |
| 14 | IR Tabletop Deck (*Backdoors & Breaches*) | D | Reverse / Inject | Inject -> Procedure -> Pivot Triad | Strong (Lab = Inject Engine!) | Ops, jobs, failures, recovery | No random dice for pass/fail! |
| 15 | Live Clearinghouse Shift (AWS GameDay) | D | Whole-Task Story | Chained Merchant-Day Tickets | **Native A1** (prior ticket feeds next!) | Anti-"mid-story" narrative | Keep direct links standalone |
| 16 | Knowledge-Gated Sandbox (*Outer Wilds*) | D | Open Exploration | Rumor/Dependency Web of Facts | Strong (resets + Lab fast jumps) | Senior engineers, whole-system | Add clear Day-1 start beacon |
| 17 | Actor-Language Rosetta Tower (*Chants of Sennaar*) | E | Translation / Link | 5-Dialect Translation Matrix | High (compare actors on either path) | Jargon, ledger-vs-bank confusion | Don't hide definitions unfairly |
| 18 | Card-vs-Terminal Dual Deck (*Oh My Git!*) | E | Direct Dual-Mode | Collapsible Hand <-> Lab Track Sheet | **Native Dual-Path** on every step! | Full coverage + Data Lab proof | Hide inactive track to cut clutter |
| 19 | Two-Reality Mirror | E | Contrast + Reverse | Local vs. External Mirror + Gutter | High (hand drift vs. Lab divergence) | `UNKNOWN`, reconciliation, RBAC | Flat on health/config screens |
| 20 | Stateful Branching Graph (*Twine/Ink*) | E | State-Conditional | Visual Knot Graph + Dynamic Prose | Strong (branches follow real state!) | Payment FSM & error branches | Generate strictly from Rust enums |
| 21 | Falsification Dossier (Degani & Wiener) | E | Claim-Proof | Safety Claim + Live Exhibit Bundle | High (stress by hand or Lab) | Compliance, zero-gap audits | Pair with visual intuition in Fold 1 |
| 22 | Productive-Failure Lab (Kapur PS-I) | E | **PS-I (Break First)** | Naive Options + Contrast -> Rust Guard | High (Lab speeds fault contrasts) | Core distributed-systems guards | Use I-PS for pure routine setup |

### 4.5 Six High-Impact Hybridization Recipes (Breakthrough Concept Blueprints)

The strongest concepts rarely copy *one* row—they **fuse 2–3 orthogonal mechanisms** into an original, deeply coherent philosophy. Here are six ready-to-prototype hybrids whose *underlying contents* share almost nothing:

1. **Recipe 1 — "The Dual-Track Ghost Ledger" (`Seeds 18 + 19 + 9`)**: Pairs *Oh My Git!*'s **collapsible By-Hand <-> Data Lab track** directly over a **Two-Reality Mirror** where balances render as **MONIAC-style conserved fluid tanks** tied to live `GET` ledger sums. *Why it breaks through:* literally lets a child *see* held money vs. settled money, while an engineer toggles cleanly between building the payment by hand or staging it in Data Lab!
2. **Recipe 2 — "Break It First: The Purple Bench" (`Seeds 22 + 7 + 14`)**: Combines **Productive Failure** with ***OWASP Juice Shop*'s "What Defenders See"** and ***Backdoors & Breaches*' Inject/Pivot**. Day-1 starts with one calm happy-path baseline; from then on, every concept opens with a realistic *naive assumption or attack* to try, exposes defender logs, and *then* unmasks the Rust guard. *Why it breaks through:* engineers remember bugs they *caused and caught* far longer than specs they read!
3. **Recipe 3 — "Issue #1–#N: The Gateway Field Zine" (`Seeds 11 + 10 + 2`)**: Formats the entire UAT as an **illustrated, printable Field Guide** inspired by *Wizard Zines*, *SHENZHEN I/O*'s coworker notes, and *Illustrated TLS*'s **byte-by-byte annotated payloads**. Every issue starts with a 2-line human ticket ("why"), shows a tiny 3-panel comic mental model + 5-line toy analogy, then hands you the **annotated real wire payload** to reproduce manually (or load via Data Lab). *Why it breaks through:* feels unmistakably *human-crafted* and explains every byte with zero hand-waving!
4. **Recipe 4 — "The Rosetta Clearinghouse Shift" (`Seeds 15 + 17 + 3`)**: One coherent **Merchant's Day shift** sequenced via **Reigeluth's Simplifying Conditions Ladder** (Ticket 1 = simplest happy payment; each ticket adds *one* real complication, inheriting the real `payment_id` from the prior ticket while allowing Data Lab / By-Hand bypass!). Every ticket anchors to the **5-Dialect Rosetta Translation Bar** so newcomers *never* confuse merchant status, Rust state, ledger entry, and bank truth!
5. **Recipe 5 — "The All-Clues-on-Table Investigation" (`Seeds 5 + 6 + 8`)**: *Obra Dinn*'s **zero-hidden-acts whole-system roster** meets *SQL Murder Mystery*'s **read-only evidence queries** and *Golden Idol*'s **causal proof scroll**. Nothing is lectured up front—the whole gateway map sits openly on Home, and each case gives exact setup steps (Deep or Quick Path) to produce real records, read-only SQL/HTTP queries to inspect them, and a 3-slot causal scroll checked against real Rust state!
6. **Recipe 6 — "Zero-to-Gateway Rule Lab" (`Seeds 1 + 4 + 20`)**: *Sam Rose*'s **Break-and-Fix Escalation** inside a **Twine/Ink stateful branching graph** driven by *Baba Is You*-style **Active Rule Blocks**. Navigating a branch literally turns on one rule clause (comparing `rule OFF` via Data Lab/manual bad request vs. `rule ON`), visually plotting *where every transaction lands in the state machine*!

### 4.6 Concrete Contrast Proof: Same Timeout Scenario, Four Completely Different *Contents*

To make the difference between **UI reskinning** and **true content divergence** unmistakable, Table 6 shows what actually appears *above the fold* for the **exact same `UNKNOWN` timeout scenario** across four recipes—if you stripped all CSS, they still share almost no prose!

| Element | Recipe 2 (*Purple Bench*) | Recipe 3 (*Field Zine + Wire*) | Recipe 4 (*Rosetta Shift*) | Recipe 5 (*Obra Dinn + Scroll*) |
|---|---|---|---|---|
| **Opening Line** | *"Challenge: A customer's Wi-Fi blinked mid-charge. Your colleague suggests: 'Just retry on Processor #2.' Try it—see what breaks."* | *"Ticket from Ops: 'Why didn't you just mark that timeout Failed?' (3-panel comic: lost postcard ≠ canceled order)."* | *"Shift Ticket #4 (continues from `pay_123` held in Ticket #3). Translation bar: Customer sees 'Pending', Rust sees 'UNKNOWN', Bank sees 'Maybe Charged'."* | *"Case #14 of N (Whole Manifest open). Three uniform blanks: (1) Internal State, (2) External Rail Reality, (3) Rule Closing the Gap."* |
| **Core Artifact** | 3 selectable naive strategies + **"What Defenders See"** log alert box | Real captured HTTP request/response annotated field-by-field (`Idempotency-Key`, `attempt_id`, timeout status) | 5-column **Actor Dialect Table** updating live for Merchant / Rust / Ledger / Bank / Ops | 2 read-only `GET`/SQL evidence queries + **3-blank Causal Proof Scroll** |
| **Human Action** | Trigger timeout & test whether gateway refuses Processor #2 retry (compare defender log!) | Craft/send request yourself (or Data Lab Quick Path), match every annotated header line by line | Capture or resolve `pay_123` on shift; reconcile dialects before moving to Ticket #5 | Generate scene (Hand or Data Lab), query real DB rows, fill causal scroll blanks verified by Rust |
| **Where "Why" Arrives** | **After** testing/predicting the naive fix (PS-I consolidation) | **Before** sending, via 3-panel comic + 4-line toy notebook analogy | **Inline** via progressive shift escalation + 5-dialect translation | **Discovered** by connecting real DB/log evidence across 3 uniform questions |

---

## 5. Planning, Cohesion-Safe Anti-Clutter, Dual-Path Architecture, and Verification Discipline

Preventing Round 2—and the eventual post-Gate-A plan—from re-inflating into `1214`'s 834,874-byte sprawl *without* amputating essential steps requires **single-sourcing, role clarity, cohesion-first completeness, and content-divergence gates**:

1. **Strict phase isolation.** During concept exploration, write **only** inside `design/16-uat-redesign/1214/concepts-round-2/`, leaving `plan.md`, `screens/`, `work-packages/`, `gates/`, prior `concepts/`, and product code untouched until you commit a Gate A choice. Run Round 2 with your **strongest architect/design agent** (not a stripped-down coding implementer), because narrative philosophy requires creative judgment rather than mechanical translation.
2. **Post-Gate-A Single Source of Truth (Zero Duplication, Full Depth!).** Store compact, machine-validated data files once:
  - `glossary.json`: `term`, `micro_gloss` (5–10 words for dynamic first-mention inline display—eliminating split-attention bouncing!), `plain_def`, `tech_note`, `rust_ref`.
  - `capabilities.json`: `cap_id`, `category`, `rust_ref`, `read_only_probe`, and a mandatory **`preconditions`** array containing **all three** setup modes wherever state is required:
    - `story_chain_from` (prior step/entity output when running sequentially)
    - `manual_build_steps` (complete by-hand construction from scratch—zero assumed prior steps!)
    - `datalab_path` (exact user-operated Data Lab deep link + manual control instructions + `replaces_steps` summary)
  - **One rendering template per Diátaxis layer**, authored by the planner inside canonical data files—the coding implementer writes **zero** invented UI prose.
3. **Zero-Clutter State-Gate Header UX.** Displaying *both* Deep Path and Quick Path side-by-side simultaneously creates clutter. Instead, render a 1-line **live read-only Precondition Probe** (`[Ready: pay_123]` or `[Not ready yet]`) plus a clean **2-tab switcher** (`Deep Path: Prior Step / By Hand` | `Quick Path: Operate Data Lab`) showing **only one active path at a time**—and clearly collapsing once the probe turns ready so the eye lands immediately on the single next action (R5)!
4. **Upgraded Automated & Semantic Checks (Anti-Goodhart + CSS-Strip!).** Table 7 replaces Round 1's naive hard word-count check with deterministic & semantic checks aligned to all three critiques.

| Automated / Blind Check | What It Measures / Audits | Concrete Pass Criterion | Failure Action |
|---|---|---|---|
| **Completeness-floor checklist** | Required fields present per view: context, causal `because`/`so that` *why*, preconditions, subgoal-labeled manual steps (action + target + feedback), error/recovery, real-state proof, next link | **100% present**; **0** dropped intermediate steps | Restore missing step or causal bridge immediately |
| **Duplicate-sentence & filler scan** | >=10-word explanatory sentences repeated across views + banned fluff list (*"seamless"*, *"welcome to"*, *"dive into"*) | **0** duplicate explanatory paragraphs; **0** fluff phrases | Extract to `glossary.json` (`micro_gloss`/popover) or cut filler |
| **Soft cohesion review** *(replaces hard word cap!)* | Static prose word count per zone | Flag >350 Surface words for **human inspection only** (*never* auto-truncate!) | Confirm length is high-cohesion essential steps; else group into subgoals or move theory to Fold 1 |
| **Dual-path precondition audit** | Every step requiring non-empty DB state, entity, or rail fault rule | **100%** expose *both* Deep Path (`story_chain_from` and/or `manual_build_steps`) AND Quick Path (user-operated `datalab_path`), converging on 1 probe | Add missing by-hand steps or Data Lab path (or mark `N/A — no Data Lab helper exists` with Rust proof) |
| **Zero-auto-action control audit** | Every `<button>`, `<form>`, `fetch()`, click handler in prototypes | **0** UAT-embedded mutating/seed/rail/auto-pass actions; preview fixtures visibly labeled `PREVIEW FIXTURE — NOT LIVE` | Remove mutating shortcut; convert to deep link + manual instruction + read-only check |
| **CSS-Strip Content-Divergence Test** *(NEW!)* | Strip ALL HTML/CSS/SVG; compare plain-text outlines, epistemic questions, pedagogical order, primary content artifacts, and learner tasks across concept pairs | Blind reader verifies concepts differ on **>=3 of Layers 1–4** (not just Layer 5 layout!) + structural DOM diff confirms distinct skeletons | Discard clone; re-architect from a different philosophical family in Section 4.3 |
| **Phase-boundary diff proof** | `git status --short` and `git diff --name-only` | **0** files touched outside `concepts-round-2/` | Revert out-of-scope edits before presenting Gate A |

**Open Human Decisions Needed at (or Before) Gate A:**
- **Default Dual-Path Tab for Day-1 Engineers:** Confirm whether the State-Gate Header defaults to **Deep Path (Story-Chained / By Hand)** first (maximizing mental-model depth) with Quick Path (Data Lab) one click away, or lets the user toggle a global *"Day-1 Guided vs. Fast Regression"* mode.
- **Copyable CLI/payload helpers:** Decide whether post-Gate-A screens may include a "Copy command" button for opaque strings/endpoints that the *human* pastes and executes externally (reducing meaningless typing friction), or must stick strictly to plain written guidance targeting the real Data Lab/UI controls.
- **Read-only live verification polling:** Confirm that passive `GET` inspection queries (checking real Rust state/ledger invariants to auto-evaluate Challenge-and-Response without mutating anything) are permitted—cleanly separating *verification automation* (encouraged) from *action automation* (forbidden).
- **How many Round 2 concepts to build:** Recommend **3 deeply original, content-divergent hybrids** (or **4** if you want a radical Productive-Failure wildcard alongside a safer Zine/Shift/Dual-Deck slate—remember, *depth per prototype* beats 5 rushed mocks!).
- **Cross-family cold reader:** Confirm whether your tooling permits assigning a *different* model family (or an independent human spot-check) to blind cold reads to reduce self-preference bias.

---

## 6. Upgraded Extension Prompt for Concepts Round 2 (Fresh Session)

Launch this prompt in a **brand-new session at the repository root** using your strongest architect/concept agent (not a stripped-down coding implementer). If your active redesign folder is not `design/16-uat-redesign/1214/`, substitute that directory path while keeping `concepts-round-2/` isolated.

---

# Extension Task: Payment Gateway UAT Redesign — Concepts Round 2 (v2)

Start in a **fresh session at the repository root**. Do NOT carry over design assumptions, layouts, prose templates, or wording from prior concept rounds (`1214` or `helium`) without verifying facts directly against the live Rust codebase first.

## Your Role & Hard Boundary (GATE A)

You are the **UAT Narrative & Experience Architect** producing **Concepts Round 2** inside:

`design/16-uat-redesign/1214/concepts-round-2/`

*(If your working namespace differs, substitute that folder while keeping `concepts-round-2/` isolated.)*

**STRICT PHASE BOUNDARY — NON-NEGOTIABLE:**
- You may **READ** the Rust codebase, `deploy/`, `design/16-uat-redesign/1214/planner-prompt.md`, `design/16-uat-redesign/1214/audit.md`, `design/16-uat-redesign/1214/coverage-matrix.md`, and prior `concepts/` folders (solely to diagnose clichés to avoid).
- You may **CREATE / EDIT FILES ONLY INSIDE** `design/16-uat-redesign/1214/concepts-round-2/`.
- **FORBIDDEN:** Do NOT create, edit, or delete `plan.md`, `screens/`, `work-packages/`, `gates/`, `action-registry.md`, `IMPLEMENT.md`, `REVIEW.md`, `tracker.md`, `questions.md`, prior `concepts/`, or ANY product/test code.
- **STOP COMPLETELY AT GATE A.** Do NOT start planning, do NOT auto-select a concept, and do NOT treat silence as approval.

---

## Non-Negotiable Round 2 Intents (EARS Acceptance Floor)

1. **Fulfilling, Zero-Assumed-Knowledge, High-Cohesion Completeness — NO Goodhart Word-Cap Cutting.**
  - *Cut fat, never muscle or joints.* Eliminate fluff intros, decorative card walls, filler adjectives, and copy-pasted definitions—**NEVER** drop prerequisites, intermediate steps, target controls, expected visible responses, causal connectives (*because*, *so that*, *otherwise*), or error-recovery paths just to hit a word count!
  - WHEN any step has more than ~5 raw steps, THE SYSTEM SHALL group them under short functional **Subgoal Labels** (e.g., *1. Prepare held payment*, *2. Trigger lost reply*, *3. Prove no double charge*) so working memory stays calm while *every* critical step survives.
  - WHEN a domain term appears for the first time on any direct-linked view, THE SYSTEM SHALL dynamically render a terse inline **micro-gloss** (5–10 plain words) pulled from ONE canonical `glossary.json` alongside a link to the full plain + technical definition—zero hand-duplicated paragraphs, zero unexplained jargon, zero bouncing just to decode a word.
  - Separate **Two Depths** strictly by user need (Diátaxis): **Surface** (orientation, why it matters, preconditions, subgoal-labeled manual steps, real-state proof, recovery—zero Rust paths or raw JSON), **Fold 1** (*How It Works*: full invariant, mental model, concrete numeric walkthrough/diagram), and **Fold 2** (*Engineering Proof*: exact Rust endpoint, contract, DB/ledger delta, `file:line`, log signature).
  - **There is NO hard numeric word cap on prototype screens.** Apply a **soft cohesion smell check** (~350 static prose words on Surface triggers a check: *"is this essential causal steps, or filler/type-drift belonging in Fold 1/Fold 2?"*—never auto-truncate!).
2. **Zero UAT Auto-Actions + Mandatory Dual-Path Data Production.**
  - **Execution Agency (Forbidden):** The UAT itself SHALL **NOT** contain any button, shortcut, script trigger, or wizard that seeds data, mutates state, flips a fake rail, replays a webhook, resets the DB, or self-attests "Pass" on the user's behalf. Passive read-only `GET` verification (Expected vs. Observed from real Rust state) and non-mutating deep links are allowed and encouraged.
  - **Data Production (Mandatory Dual Path):** Whenever a step requires pre-existing data, lifecycle state, or a fake-rail fault rule, THE SYSTEM SHALL provide a compact **State-Gate Header** (live read-only precondition probe + 2 clean mutually exclusive tabs showing *only one active path at a time*):
    - **Path A — Deep Path (Default for Day-1 Engineers):** *(A1) Story-Chained:* explicitly reuse the real entity produced by the prior task/scene when walking sequentially, **AND/OR** *(A2) By-Hand From Scratch:* complete step-by-step manual instructions to produce that exact precondition from zero (merchant -> keys -> payment -> fault) so a direct-linked or Day-1 engineer understands deeply *how the system and issue are produced*.
    - **Path B — Quick Path (User-Operated Data Lab):** non-mutating deep link straight to the real Data Lab screen + clear manual instructions on which control the *human* operates there + 1-line summary of which By-Hand steps it replaces. *(If no Data Lab helper exists for a step, state that honestly with Rust proof.)*
  - Both paths converge on the **exact same verification step** once the probe sees valid state. Label any static sample data visibly as `PREVIEW FIXTURE — NOT LIVE`.
3. **True Content & Pedagogical Divergence (NOT "Same Content, Different UI").**
  - Concepts MUST diverge across **Layers 1–4 of the Concept Stack**—NOT merely Layer 5 (spatial CSS placement)! Every concept pair must differ substantially in:
    - **L1. Epistemic Frame & Voice** (what central story/tension drives the test)
    - **L2. Pedagogical Sequence** (e.g., Direct I-PS vs. Productive Failure PS-I vs. Simplifying Conditions whole-task ladder vs. All-on-Table deduction vs. Reverse Incident Autopsy)
    - **L3. Primary Content Artifact** (e.g., annotated wire payload vs. comic zine + coworker note vs. attack/defender-log pair vs. 5-dialect Rosetta translation matrix vs. conserved fluid tanks vs. causal proof scroll vs. Inject/Procedure/Pivot deck)
    - **L4. Cognitive Task & Dual-Path Mechanic** (what mental work the human actually performs)
    - **L5. Spatial UI** (follows *from* L1–L4—zero shared HTML/CSS starter shell, zero shared prose outline!)
  - **Must pass the CSS-Strip Test** (Step 3 below): stripping all HTML/CSS/SVG must still leave unmistakably different contents, sequences, and learner tasks!
4. **Panoramic Whole-System Prototype Scope (NO Single-Case Drop-Ins).**
  - Each prototype MUST support working clickable hash navigation across **3 complete standalone stops**:
    1. `#home` — **Whole-System World:** maps **100% of verified capability categories** from `coverage-matrix.md` (zero parity items), with a clear Day-1 entry point AND random access for experienced engineers.
    2. `#case-a` — **Hard Case A:** the hardest real Act 3+ async/money/failure/recovery flow verified from Rust source, authored at **full realistic Day-1 completeness** (zero prototype truncation!) with **working Dual-Path State-Gate tabs**!
    3. `#case-b` — **"Next Case" -> Unrelated Case B:** one obvious click from Case A transitions to an **unrelated subsystem category** (e.g., RBAC denial, webhook signature rejection, admin/config action, or Data Lab setup rule), proving the **content model** (not just CSS) generalizes cleanly.
  - Each prototype must prove its `L3` artifact scales as a **data-driven template** over JSON/Rust metadata (not 40 bespoke hand-drawn animations).
5. **Truthfulness & Concise Governance Packet.**
  - Rust code is the source of truth. Cite `file:line` or command output for every repo claim; label unconfirmed claims `NOT VERIFIED`; surface conflicts between `audit.md` and Rust plainly. Keep meta-docs (`README.md`, `reconciliation.md`, `morphology.md`) crisp and table-first—while keeping **actual screen instructions complete and high-cohesion**.

---

## 22-Seed Inspiration Library (Fuel for Original Concepts — Do NOT Copy Blindly!)

Use this pool to invent or **hybridize** genuinely original, content-divergent concepts (build **3 concepts**, or **4** if including a radical wildcard). Never reuse one shared prose template across them!

- **Family A — Construction & Rules:** (1) *Break-and-Fix Escalation* (Sam Rose: naive v1 breaks visibly -> exact Rust fix); (2) *Toy-to-Real Dual Build* (*Crafting Interpreters*/*Nand2Tetris*: 4-line kitchen-table analogy paired 1:1 with real gateway); (3) *Simplifying Conditions Ladder* (Reigeluth SCM: simplest whole real payment -> relax 1 constraint per rung); (4) *Mutable Rule-Blocks Bench* (*Baba Is You*: active rule-sentence clauses toggled via test config/Data Lab vs. locked Rust laws).
- **Family B — Forensic & Red-Team Deduction:** (5) *All-Clues-on-Table Manifest Audit* (*Obra Dinn*: full roster/map visible day one, zero hidden acts, 3 uniform causal questions, batch verification); (6) *Ledger Crime-Scene Detective* (*SQL Murder Mystery*: real read-only SQL/HTTP queries diagnosing a discrepancy); (7) *Purple-Team Break & Defend* (*OWASP Juice Shop*: safe attack attempt + "What Defenders See" logs/alerts, after a calm happy-path prologue); (8) *Causal Reconstruction Scroll* (*Golden Idol*: fill-in-the-blank causal sentence verified against real Rust state).
- **Family C — Physical, Wire & Diegetic Media:** (9) *Hydraulic Conservation Tank* (MONIAC: money as incompressible fluid across Hold/Clearing/Merchant/Fee tanks bound to live `GET` sums); (10) *Byte-by-Byte Annotated Wire Log* (*Illustrated TLS/QUIC*: real HTTP/webhook headers, HMAC raw bytes & DB rows annotated spatially inline); (11) *Diegetic Field-Zine & Datasheets* (*Wizard Zines* + *SHENZHEN I/O*: warm 1-page comic + coworker "why" note + compact datasheet); (12) *Comic-Panel Outcome Composer* (*Storyteller*: safe vs. broken event ordering strip contrasting race/webhook timing).
- **Family D — Live Ops & Simulation:** (13) *Clearinghouse Border Desk* (*Papers, Please* upgraded with exploration: incoming packet + evolving rulebook, no timers); (14) *IR Tabletop Deck* (*Backdoors & Breaches*: Inject -> real Procedure -> Pivot, Data Lab acts as Inject Engine; NO dice for pass/fail); (15) *Live Clearinghouse Shift* (AWS GameDay: cohesive chained merchant-day tickets carrying real `payment_id` forward + standalone direct-link paths); (16) *Knowledge-Gated Sandbox* (*Outer Wilds*: open rumor/dependency web, zero locks, verified-fact notes across clean resets).
- **Family E — Language, Dual-Mode & Branching:** (17) *Actor-Language Rosetta Tower* (*Chants of Sennaar* + *Tunic* readable manual fragments: 5-column dialect map translating Customer/Merchant/Rust/Ledger/Bank); (18) *Dual-Mode Card-vs-Terminal Deck* (*Oh My Git!*: native collapsible By-Hand Track <-> user-operated Data Lab Track bound to same live state); (19) *Two-Reality Mirror* (Local DB Belief vs. External World Truth + reverse Concreteness-Fading checks); (20) *Stateful Branching Story Graph* (*Twine/Ink*: visual knot map + prose conditional on real Rust state enums); (21) *Falsification Dossier* (aviation Challenge-and-Response safety claims + live exhibit bundles); (22) *Productive-Failure Lab* (Kapur PS-I: pick/test naive fix + perceptual contrast FIRST -> unmask Rust guard SECOND; keep direct I-PS for routine setup!).

*(High-contrast hybrid examples to inspire—not limit—you: Dual-Track Ghost Ledger [18+19+9]; Break-It-First Purple Bench [22+7+14]; Gateway Field Zine [11+10+2]; Rosetta Clearinghouse Shift [15+17+3]; All-Clues Investigation [5+6+8]; Zero-to-Gateway Rule Lab [1+4+20].)*

---

## Execution Protocol

### Step 0 — Grounding Check (Read-Only)
1. Read `planner-prompt.md`, `audit.md`, and `coverage-matrix.md`; verify key claims directly against Rust source (routes, states/transitions, ledger invariants, async/webhook/reconciliation paths, roles/RBAC, background jobs, admin actions, Data Lab real controls & failures, parity leftovers).
2. Inspect prior `concepts/` briefly *only* to write a concise `Prior Cliché Post-Mortem` (<=6 lines) naming the exact layout, content-sameness, word-cap, or auto-action traps banned in Round 2.
3. Write `concepts-round-2/reconciliation.md` (<=450 words): verified capability categories and counts, chosen **Hard Case A** (with preconditions for *both* Deep Path and Quick Path!) and **Unrelated Case B** (with `file:line` proof), plus every `NOT VERIFIED` item or audit conflict. Stop and ask the human if severe audit contradictions block selecting real Case A/B.

### Step 1 — 8-Axis Morphology & Quarantine Default Mode
Write `concepts-round-2/morphology.md` (<=700 words):
1. **Quarantine the Default Mode (Verbalized Sampling):** Name the single stereotypical UAT template an LLM defaults to (shared What/Why/Steps/Checks outline inside sidebar/cards/JSON pane) and **ban it explicitly**.
2. Map selected concepts (3 or 4) onto an **8-Axis Zwicky Box** (`D1` Epistemic Frame, `D2` Pedagogical Order, `D3` Primary Content Artifact, `D4` Learner Cognitive Verb, `D5` Dual-Path Data Mechanic, `D6` Temporal Framing, `D7` Whole-System Entry, `D8` Spatial UI).
3. Run Cross-Consistency Assessment pruning any pair violating zero UAT auto-actions, anti-gimmick clarity, split-attention, or data-driven scalability.
4. Require every selected concept pair to differ on **at least 5 of 8 axes** AND explicitly differ on **`D1` Frame, `D2` Pedagogical Order, and `D3` Primary Content Artifact**! Include a 1-sentence *content-difference thesis* per concept (zero mention of CSS/columns!).

### Step 2 — Canonical Data + Panoramic Clickable Prototypes
1. Write `concepts-round-2/glossary.json` (`term`, `micro_gloss` 5–10 words, `plain_def`, `tech_note`, `rust_ref`) covering every domain term across Home, Case A, and Case B.
2. Write `concepts-round-2/system-index.json` listing all verified capability categories from `coverage-matrix.md` (zero parity items), plus sample `preconditions` metadata showing **all three modes** (`story_chain_from`, `manual_build_steps`, `datalab_path`) for Case A and Case B.
3. Build **3 (or 4) standalone HTML prototypes** (`concept-1-<slug>/index.html`, etc.). Each MUST:
  - Be written from scratch with **no shared HTML/CSS shell AND no shared prose outline**.
  - Support working hash routing `#home` -> `#case-a` -> **"Next Case"** -> `#case-b` (each standalone by direct link), working dynamic inline `micro_gloss` + popover, working **Fold 1** + **Fold 2**, and working **Dual-Path State-Gate Header** tabs (*Deep Path: Story-Chained / By Hand* vs. *Quick Path: User-Operated Data Lab*).
  - Deliver **full, un-truncated Day-1 completeness** using Subgoal Labels where >5 steps exist and explicit causal connectives (*because*, *so that*, *otherwise*).
  - Contain **zero** UAT-embedded mutating auto-actions or self-attested Pass checkboxes, and visibly badge illustrative data as `PREVIEW FIXTURE — NOT LIVE`.
  - Satisfy clean scannability and WCAG 2 AA basics (>=4.5:1 body contrast, visible focus rings, zero card walls, zero decorative clutter).

### Step 3 — Deterministic Checks + CSS-Strip Content-Divergence Dump
Write and run `concepts-round-2/verify_prototypes.mjs` (or `.py`), saving verbatim stdout to `concepts-round-2/checks.txt`:
1. **Completeness-Floor Audit:** confirm every view lists location, causal *why*, precondition modes, subgoal-grouped manual steps (action + target + feedback), error/recovery, real-state proof, and next link.
2. **Cohesion & Anti-Bloat Audit:** report static Surface word counts *informatively* (flag >350 words for human review—**do NOT truncate!**) + list any banned fluff phrases or >=10-word duplicate explanatory sentences across views.
3. **Dual-Path & Zero-Auto-Action Audit:** list every `<button>`, `<form>`, `fetch`, and click handler confirming 0 mutating auto-actions; confirm every precondition provides *both* Deep Path and Quick Path (or justified `N/A`).
4. **Structural Divergence Matrix + Plain-Text CSS-Strip Export:** write stripped plain-text outlines (`concepts-round-2/css-stripped/<slug>.txt`) removing *all* HTML tags, CSS, and SVGs, plus byte/DOM/landmark/layout metrics across all pairs.
5. **Phase-Boundary Proof:** append `git status --short` and `git diff --name-only` confirming **0** files touched outside `design/16-uat-redesign/1214/concepts-round-2/`.

### Step 4 — Debiased Blind Cold-Reader + Content-Divergence Evaluation
Launch fresh subagents (**different model family** when available; log exact model names used for author vs. reader!).
1. **Per-View Cold Reads** (test `#case-a` cold FIRST by direct link, then `#case-b` cold, then `#home`—plain rendered text/screenshots only, zero repo/plan/README). Inject **TWO canaries**: *(a)* a **padded-filler canary** AND *(b)* a **dropped-step / assumed-knowledge canary** (proving the reader rejects overly terse truncated guides!). Ask in everyday words:
  - What is this whole system trying to do or prevent, and where does this screen sit inside it?
  - **Missing-step probe:** Can you execute setup *both* from scratch by hand *and* via Data Lab without guessing a single click, input, or prerequisite? List **every** missing step, assumed piece of knowledge, or unexplained jump!
  - What will this screen refuse to do for you?
  - What should happen, and how will you prove pass vs. fail from real state?
  - List every guessed term, confusing causal jump, or genuinely useless/repetitive sentence.
   *(Any wrong answer, guess, or hidden prerequisite fails that view—fix, re-run Step 3, re-test with a fresh reader!)*
2. **Blind CSS-Strip Divergence Judge:** Hand a fresh reader *only* the `css-stripped/*.txt` outlines (randomized order; if comparing pairwise, run both orders to cancel position bias). Ask: *"Are these genuinely different teaching concepts with different content, order, and tasks—or the same guide reshaped in different layouts? Name what is truly unique to each."* Any pair judged "same content, different layout" **FAILS** and must be redesigned at Layers 1–4!
Save verbatim transcripts under `concepts-round-2/cold-reads/`.

### Step 5 — Concise Gate A Packet & HARD STOP
Write `concepts-round-2/README.md` (**under 1,400 words**, tables first, zero filler) in this exact order:
1. **Unverified Items, Audit Conflicts & Open Risks** *(always first)*
2. **Prior Cliché Post-Mortem** *(<=6 lines)*
3. **Concept Comparison Matrix** *(Zwicky 8-axis vector, L1–L4 content thesis, Stop 1/2/3 summary, Dual-Path fit, completeness + cold-read pass/fail, CSS-Strip judge verdict, data-driven scale cost, main risk)*
4. **R2–R6 & R9 Fit + Non-Binding Recommendation** *(honest trade-offs; never declare a winner "approved")*
5. **Decisions Needed From Human at Gate A** *(concept choice or hybrid tweak; default Dual-Path tab; copyable CLI policy; read-only live `GET` verification confirmation; offline fixture label confirmation; audit conflicts)*

**END YOUR FINAL MESSAGE WITH EXACTLY:**
> `GATE A REACHED — STOPPED. No plan, screen specs, work packages, gates, or product code have been written. Waiting for your concept selection and Gate A decisions before starting Round 2 planning.`

---

## References (Core Research Anchors)

- Baker, M. (2013). *Every Page Is Page One: Topic-Based Writing for Technical Communication and the Web*.
- Bruner, J. (1966). *Toward a Theory of Instruction* (Enactive, Iconic, Symbolic modes).
- Carroll, J. M. (1990). *The Nurnberg Funnel: Designing Minimalist Instruction for Practical Computer Skill*.
- Carroll, J. M., & van der Meij, H. (1996/1998). *Ten Misconceptions about Minimalism*.
- Chandler, P., & Sweller, J. (1991). Cognitive Load Theory and the format of instruction (*Cognition and Instruction*).
- Degani, A., & Wiener, E. L. (1990). *Human Factors of Flight-Deck Checklists: The Normal Checklist* (NASA CR-177549).
- Farkas, D. K., & Williams, T. R. (1991). Review of *The Nurnberg Funnel* (*IEEE Transactions on Professional Communication*).
- Fyfe, E. R., McNeil, N. M., Son, J. Y., & Goldstone, R. L. (2014). Concreteness fading in mathematics and science instruction (*Educational Psychology Review*, 26, 9–25).
- Goldstone, R. L., & Son, J. Y. (2005). The transfer of scientific principles using concrete and idealized simulations.
- Goodhart, C. A. E. (1975/1984). *Monetary Theory and Practice* (Goodhart's Law).
- Goldberg et al. (2024). Checklist assistant evaluation and artifact grounding (NeurIPS 2024).
- Hohman, F., Conlen, M., Heer, J., & Chau, D. H. (2020). Communicating with interactive articles (*Distill*).
- Kapur, M. (2010, 2012, 2014). Productive Failure.
- Karpicke, J. D., & Zaromb, F. M. (2010). Retrieval mode distinguishes the testing effect from the generation effect (*Journal of Memory and Language*).
- Kirk, R. et al. (2024). Understanding the effects of RLHF on LLM generalisation and diversity (ICLR 2024, `arXiv:2310.06452`).
- Margulieux, L. E., Guzdial, M., & Catrambone, R. (2012). Subgoal-labeled instructional material improves performance and transfer in learning to develop mobile applications.
- Margulieux, L. E., & Catrambone, R. (2015). Improving problem solving with subgoal labels in expository text and worked examples (*Learning and Instruction*).
- McElroy, L. A., & Slamecka, N. J. (1982). Memorial consequences of generating nonwords.
- McNamara, D. S., Kintsch, E., Songer, N. B., & Kintsch, W. (1996). Are good texts always better? Interactions of text coherence, background knowledge, and levels of understanding in learning from text (*Cognition and Instruction*, 14, 1–43).
- Mosier, K. L., & Skitka, L. J. (1996). Human decision makers and automated decision aids: Made for each other?
- O'Reilly, T., & McNamara, D. S. (2007). Reversing the reverse cohesion effect: Good texts can be better for strategic, high-knowledge readers (*Discourse Processes*, 43, 121–152).
- Panickssery, A. et al. (2024). LLM evaluators recognize and favor their own generations (NeurIPS 2024).
- Parasuraman, R., & Manzey, D. H. (2010). Complacency and bias in human use of automation (*Human Factors*).
- Procida, D. *Diátaxis Technical Documentation Framework*.
- Reigeluth, C. M. (1979, 1983, 1999). Elaboration Theory & Simplifying Conditions Method (SCM).
- Ritchey, T. (1998/2002). General Morphological Analysis & Cross-Consistency Assessment.
- Roediger, H. L., & Karpicke, J. D. (2006). Test-enhanced learning (*Psychological Science*).
- Sinha, T., & Kapur, M. (2021). When problem solving followed by instruction works: Evidence for productive failure (*Review of Educational Research*).
- Slamecka, N. J., & Graf, P. (1978). The generation effect (*Journal of Experimental Psychology: Human Learning and Memory*).
- Sweller, J., van Merriënboer, J. J. G., & Paas, F. (2019). Cognitive architecture and instructional design (*Educational Psychology Review*).
- Tufte, E. R. *The Visual Display of Quantitative Information* (data-ink ratio).
- Wang, P. et al. (2024). Large language models are not fair evaluators (ACL 2024).
- Yun, H. et al. (2025). Structured prompt templates and diversity collapse (EMNLP 2025 Findings, `arXiv:2505.18949`).
- Zhang, J. et al. (2025). *Verbalized Sampling: How to Mitigate Mode Collapse and Unlock LLM Diversity* (`arXiv:2510.01171`).
- Zwicky, F. (1947/1966). Morphological Analysis.