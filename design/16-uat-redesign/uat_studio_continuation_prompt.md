# Continue UAT Studio v3.2 from WP-04P through WP-11

Work in `/home/salem/payment-gateway-monolith` on the current branch. Implement, render, exercise and verify the next approved work. Start with the first unfinished step and continue to the next review point. A plan, a catalogue entry or a green build alone does not finish a page.

**The standard is the current rendered `/chapters/1/act03-s01`, including the Execution plane correction in `2805950d`.** Keep that page intact as the reference. A competent engineer on their first day must be able to open any step directly, understand why it matters, do it in the real product, recognize a wrong result and recover without asking anyone. The same engineer should be able to explain what happened to the money or system state.

## Resume from evidence

1. Follow `AGENTS.md` in FULL mode. Read `project-design/INDEX.md`, then `project-design/parts/08-testing/06-story-uat-studio.md` (especially §8), the relevant product parts and the referenced code and tests. Check HEAD and local changes. Preserve the owner's edits.
2. Read `uat-studio/BUILD_TRACKER.md` through its latest correction, `uat-studio/AUTHORING.md` if present, and the relevant findings and owner decisions in `uat-studio/AUDIT.md`. Check the actual files, saved evidence and latest owner message for the next review point.
3. Use the following references under `design/16-uat-redesign/`. Start with the writing and review rules in `uat_studio_update_prompt.md`. Read `uat_studio_context_report.md` for the problems at an older commit. Use §§3–9 of `UAT_STUDIO_V3_2_PLAN.md` for scope, story and packages, and §§2 and 4 of `final-plan.md` for the original reader's needs. Ignore obsolete restart instructions, old counts, stopping points already cleared by the owner and the old §10 launch prompt. Keep the working v3.2 shell and the WP-04R fixes.
4. Open the reference page in Chromium. Read `uat-studio/catalog/content/act03-s01.md`, its typed entry in `chapter1.ts`, the registry in `index.ts` beside it, and `web/src/v3/views/walkthrough.ts` under `uat-studio/`. Inspect how the prose, side panel, checks and recovery guidance work together. Compare your result on screen.

Run this read-only inventory from the repository root whenever you resume. Use `catalog/path.ts` order, including steps whose act number differs from their chapter.

```bash
(
  cd uat-studio && bun -e '
    import { CHAPTERS } from "./catalog/path.ts"
    import { getStepContent } from "./catalog/content/index.ts"
    import { coverageForStep, coverageSummary } from "./catalog/coverage.ts"
    for (const {number, stepIds} of CHAPTERS) {
      const pending = stepIds.filter(id => !getStepContent(id))
      const migrate = stepIds.filter(id => getStepContent(id) && !getStepContent(id).markdown)
      const noMapping = stepIds.filter(id => !coverageForStep(id).length)
      console.log({chapter: number, total: stepIds.length, migrate, pending, noMapping})
    }
    console.log(coverageSummary())
  '
)
```

At `8882fe06` the path has 15 chapters and 86 steps. Six Chapter 1 steps and the Chapter 7 timeout drill have content. Only `act03-s01` uses Markdown. Six migrations and 79 new steps remain. All 713 matrix items already map to steps. That number says nothing about whether a person can perform those steps.

## Work and review order

**WP-04P Phase 2.** Once the owner approves the corrected reference, finish the six migrations below. Preserve every verified fact, input, label, route, check ID, confirmation, failure path and proof. Compare each old step with its rendered replacement and record any factual correction and its source. Create `uat-studio/AUTHORING.md` with the owner's writing rules and page order, the corrected model page, source verification and the one-page review rule. Link it near the top of `BUILD_TRACKER.md`. **Stop for owner review of the six rendered pages before WP-05.**

| Step | What the reader needs |
|---|---|
| `act01-s01` | A table of portals and services, which to open, what healthy looks like and what to do if one is down. |
| `act01-s02` | An account-to-portal table, separate sessions, where the test credentials and verification code come from, and proof of the signed-in role. |
| `act07-s02` | Named stages for creating and paying the 25.000 LYD Edfali link. Verify merchant scope, checkout URL, OTP source and where to save the payment reference. |
| `act07-s08` | A four-way comparison of the same payment across Merchant, Admin, Fake Rails and the journal. Explain different status words, fees, net and balanced totals. |
| `act01-s03` | A dashboard table explaining each figure, its scope and how to interpret it. Use the actual drift indicator, search, help and RTL controls. |
| `act09-s02` | Stages for the timeout, UNKNOWN, no premature charge, recovery, inquiry and identical replay. Keep the copyable commands, all 14 attempt states and the six checks at the stages where their evidence exists. |

**WP-05 through WP-09.** For each package, finish the first page end to end, show it to the owner and **stop before writing the other pages**. Apply feedback to the page, authoring guide and relevant tests. After approval, complete the package in path order. Carry the previous chapter's result into the next one. Continue to the next review point within the authorized scope. Record the precise next step when a session ends. Never infer approval from a file, a commit or passing tests.

| Package | Chapters | First page for review | Scope and evidence |
|---|---|---|---|
| WP-05 | 2–4 | `act03-s02` | 18 new steps. Control the pretend bank, inspect the Sandbox mirror and sync, establish who can approve changes, then build and prove a connector with a payment. |
| WP-06 | 5–6 | `act05-s01` | 13 new steps. Onboard a shop, follow KYB decisions, exercise payment channels, checkout renderers, tokens, webhooks and event feeds. |
| WP-07 | 7–8 | `act09-s01` | 12 new steps plus the existing `act09-s02`. Recheck its glossary order and continuity. Trace failures, recovery, workers, pricing, ledger invariants and reconciliation. |
| WP-08 | 9–11 | `act07-s10` | 16 new steps. Follow refunds, cash-outs, disputes, policy changes, approvals, audit and confidential compliance cases. Prove which roles can see each result. |
| WP-09 | 12–15 | `act14-s01` | 20 new steps. Prove reporting, recovery, monitoring, learning tools, companion, release checks and sign-off exports. Revisit all blocked runners. |

Use the full path and §5 for every workflow. The table is a navigation aid. Keep stable IDs, URLs, saved progress and evidence. Keep `act09-s02` in Chapter 7. Never skip a step just because no matrix item points to it. At the baseline these include `act07-s01`, `act07-s03`, `act07-s05`, `act07-s06`, `act07-s07` and `act18-s05`. Reconcile their objectives with the inventory and test them explicitly.

Before each package, list its steps in path order in the working notes. For each, identify the starting state, the question it answers, the record the tester follows, the expected change, a failure case, the proof and the handoff. Check both directions. Every promised workflow needs a place in the journey, and every page needs an observable outcome. For example, in Chapter 2 check all 20 providers individually and reconcile the mirror routes with the router. The audit found 35 mirror routes where the plan said 14.

## Write each page to the standard of act03-s01

Before writing, trace the real task from the UI through its router, page, shared controls, translations and runtime flags to the API, Rust handler and state change. Use `catalog/ui-surface-manifest.json`, `coverageForStep(id)`, `terms.ts`, `recipes.ts` and the plan as checklists. Reconcile discrepancies with source and the running product. Record evidence in the tracker. Never put planning bullets, reviewer notes or a list of coverage strings into the tutorial.

Write as if sitting beside the tester. Use short, ordinary English. Explain a term when it first matters. Follow the money, the record or the decision from one stage to the next. Give a direct-link reader a way to obtain any missing prerequisite through a linked step or a reusable by-hand recipe.

1. **What you'll do** gives the purpose, why it matters and the result the reader will prove in a few sentences.
2. **Before you start** gives only real prerequisites. Name the app, account or role, plane, needed state and where to get any reference. Distinguish fresh, reused and reset environments where they differ.
3. **Reference tables** belong where the reader compares things. Use columns suited to the task, such as Action / Page / Place / Effect, or Screen / Field / Expected value / Why. Distinguish the navigation label from the page heading, header from row menu, and immediate actions from confirmation dialogs.
4. **Walkthrough** uses named stages with one physical action per numbered item. Give the exact control, what to enter or where to get it, and the observable result. List required dialog fields, checkboxes, phrases and final buttons. Warn before a risky action. Explain what a counter measures, what changes it, what must stay unchanged and whether to compare or just record it. Place checks before their evidence disappears. End with cleanup and the state or reference the next step needs.
5. **More detail** uses `::: details` for rare cases. Keep essential instructions visible. Put symptoms and recovery in typed failure hints. Explain hidden effects in the visible behind-the-scenes section. Put technical proof in Engineering Reference.

Use the shape the task needs. A trace can use a comparison table. A failure drill needs a timeline. A command needs a working directory, inputs, copyable fenced block, expected output and recovery. Avoid word limits, item quotas and fixed counts of tables or stages. When something feels dense, move it or restructure it. Say each fact once where it helps.

**Apply the lesson of the last correction.** The Sandbox field **Allow Fake Rails** reads **No**. Reachability is under **Provider readiness**. **Live sync revision** starts at zero and increments only when `pgctl sandbox sync` copies reference data. There is no second counter to match. Give every similarly confusing field this level of explanation. Verify the meaning as carefully as the spelling.

## The first WP-05 page

Build `/chapters/2/act03-s02` around the reader's question, “My payment worked. What did the pretend bank see, and how can I control what it does next?”

Start with the same Edfali payment from Chapter 1. Link back to the by-hand payment if the reader lacks its reference. Verify `admin-front/src/pages/sandbox/fake-rails/index.tsx` against **Fake Rails Accounts & Clearing** at Admin `/sandbox/fake-rails`. Give each tab a purpose and a concrete observation. Cover **Accounts**, **Clearing**, **Chaos**, **Transactions** and **Webhooks**, all mapped dialogs, permissions, empty results, reset scope and safe restoration. Distinguish Admin's three presets from the standalone portal's options. Explain what a test account balance, a clearing pool and a webhook delivery each prove.

Use this example for tone. Verify each detail in the browser before publishing it.

> ### Find your payment at the bank
>
> Two customers can pay the same amount. Your receipt's **Payment Reference** tells you which payment is yours.
>
> 1. In Admin, open **Fake Rails Accounts & Clearing** (`/sandbox/fake-rails`). Check that the badge says **SANDBOX**.
> 2. Select **Transactions**. Look for an Edfali payment of **25.000 LYD**. The **Reference** column may show only part of the reference.
> 3. On that row, click **Inspect**. The full reference appears under **Fake Rails transaction**.
> 4. Compare it with the `PA-…` reference on your receipt. If any character differs, close the drawer and inspect another matching row.

Check what a reader should do if the row is missing. Never invent a reference filter. Carry the same care into every later page.

## Implement proof alongside the prose

- Put prose in `uat-studio/catalog/content/<stepId>.md` and import it at build time through `catalog/content/index.ts`. Keep terms, checks, confirmations, Data Lab references, behind-the-scenes notes, failure hints and engineering references typed in TypeScript. Remove migrated legacy prose. Preserve safe Markdown, CSP, clickable links, code Copy, stored parameters, responsive tables, English tutorial text and English/Arabic RTL chrome.
- **By Hand** must work with zero Data Lab clicks. The tester performs the actual behavior in the product. Data Lab is optional Sandbox setup or cleanup only. Keep its instructions in its panel. Verify preflight, preview, exact confirmation for mutations, execution, resulting state and cleanup separately. Identify the merchant and plane used by each path. A shortcut cannot supply the result being tested.
- For every observable system claim, implement a read-only check with a real spec, registered server handler, usable parameters and meaningful observed/expected evidence. Use the tester's actual record. Prove it passes with the right state and fails with a wrong or absent case. A reachable endpoint alone cannot prove a transaction. Use specific human confirmations for visual facts and real runner or command output for automated evidence. Label unavailable evidence `BLOCKED` or `NOT_VERIFIED`. Follow the audited hard-state decisions, including automated-only join/KYB expiry and safe shard repair tests.

## Make the tests catch omissions

- In Phase 2 extend `test/content-gate.test.ts` beyond `WP04_STEPS` and its fixed glossary order. Assert expected IDs for completed packages independently of the registry. Check each Markdown file is registered and rendered. Test visible labels, actual portal routes, term order, verifier wiring, Data Lab independence and fenced commands. Update the timeout command counter and `web/headless-check.ts` selectors for Markdown.
- Test `catalog/gate.ts` with an unauthored step marked passed. At the baseline it counts as verified because the required lists are empty. Fix this before relying on progress. Home, Sign-Off and exports must agree. Require authored content, manual pass, latest required system results PASSED in the active run, all required confirmations and zero open defects for readiness. A newer failure must override a previous pass. Keep blocked runner evidence visible.
- In WP-05 replace the fixed `act01-s04` placeholder probe as pages land. Prove the gates reject a bad route and a missing required page in a new chapter, then remove the temporary faults. Preserve regression coverage. By WP-10 the tests must require the entire path and reject every placeholder.

## Verify and hand over

Run targeted tests first, then the repository gates in `AGENTS.md`. Build before the server tests. From the repository root run the Studio checks below.

```bash
(
  cd uat-studio &&
  bunx --bun tsc --noEmit &&
  bun run build &&
  npm test &&
  bun web/headless-check.ts
)
```

Review every changed page in Chromium on desktop and at 390 px. Check direct links, mobile overflow, readable tables, folds, Copy, saved inputs, RTL, next-step navigation and console, page and HTTP errors. Save redacted screenshots with real paths. The headless smoke uses isolated probes. Separately exercise the real authorized test stack by hand, then repeat with any offered shortcut. Record observed results, negative cases and cleanup. If the stack is unavailable, distinguish local rendering from unverified product behavior.

For a fresh-reader check, give an independent reader just the rendered starting URL, authorized test access and the following instruction. Keep credentials out of the prompt.

> Follow this page using only what the walkthrough and product show. Start by hand. Tell me where you had to guess, search for a control, supply a missing value or interpret a result without guidance. Show which record you proved, why the outcome is correct, what would count as failure and what you left ready for the next step.

Fix each dead end and repeat the affected journey. Record missing independent review honestly. The owner judges clarity on the rendered result. Avoid repeated text-only reviews.

## Finish the release

**WP-10** comes after the authored path is complete. Migrate still-used L5 verifier types, IDs and handlers, including `area-a12-fake-rails` and the timeout checks, before removing obsolete L5 code and tests. Preserve equivalent coverage and update the root Guide/Academy contracts. Verify every inventory item is mapped and meaningfully named in its rendered step, every step has proof, and no placeholders, obsolete ports or migration-parity features remain.

**WP-11** verifies the authorized non-production release. Check package metadata and `/api/health` report `3.2.0`. Exercise every chapter, all 23 Data Lab actions with cleanup and all nine runners. Recheck `vr-evolution-e2e`, `vr-ledger-shard-repair` and `vr-bench-smoke` against current prerequisites. Test run comparison, defects and Markdown, JSON and CSV exports. Report unresolved external certification or execution gaps explicitly. Never turn a preflight or skipped check into a pass.

## Safety and records for every package

Keep the product fixes from `edb5bbaf`, R8 removals, exact decimal money, server-side authorities, maker-checker separation, plane fences, mTLS, LoadCredential, CSRF, CSP and redaction. Never expose secrets or confidential data in evidence. Ask before a required product change, Live-plane write or destructive shared reset. Commit or deploy only with explicit authorization. Historical commands confer no permission, including for `--only=uat-studio`. Follow every deployment prerequisite in `AGENTS.md` and stop immediately on a missing input or failed preflight. Never deploy UAT to production.

At each checkpoint update `uat-studio/BUILD_TRACKER.md`, the affected project-design parts and dated `project-design/TRACKER.md`. Regenerate with `bun scripts/project-design/build.ts`, then run `bun scripts/project-design/build.ts --check`, `bun scripts/project-design/check.ts` and `git diff --check`. Record real commands, results, corrections, owner decisions, blockers, next ID and commit or release if made.

Keep the owner report short. Give the page URLs and screenshot paths first, then what changed, what the tester proved, what remains unverified and exactly which approval or next step is pending. Report mapped, authored, browser-tested and independently completed work separately.
