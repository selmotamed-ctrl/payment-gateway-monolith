# UAT Studio v3.2 — Authoring Guide

**Read this before writing any step.** The approved quality benchmark is the rendered page `/chapters/1/act03-s01` (`uat-studio/catalog/content/act03-s01.md`), including the Execution plane correction in commit `2805950d`. Every new page must match its clarity, accuracy, teaching quality and visual organisation.

## How to write

Write for someone doing this for the first time, as if you were sitting next to them.

- Use short, plain sentences.
- Give one physical action per numbered item.
- Say where to go, what to click or type, and what they should see.
- When you compare two or more actions, pages, roles, states or figures, use a table suited to the task, such as Action / Page / Place / Description or Screen / Field / Expected value / Why.
- Say each thing once, in the place where it is needed.
- If something is confusing, **restructure or move it**. Do not add another clause, bracket or disclaimer.
- There are **no word limits**, item quotas or fixed counts of tables or stages. A longer page is fine if it is easy to scan. Never drop a needed fact to make it shorter.
- Write everyday words first and follow the money, the record or the decision from one stage to the next. Explain a term when it first matters. Give a direct-link reader a way to obtain any missing prerequisite through a linked step or a reusable by-hand recipe.
- Explain what a counter or status measures, what changes it, what must stay unchanged and whether to compare or just record it. Verify the meaning as carefully as the spelling.

## Page order

1. **What you'll do**: two or three sentences giving the purpose, why it matters and the result the reader will prove.
2. **Before you start**: only the real prerequisites. Name the app, account or role, plane, needed state and where to get any reference. Distinguish fresh, reused and reset environments where they differ.
3. **Reference tables**: only where the reader compares things. Use columns suited to the task. Distinguish the navigation label from the page heading, header from row menu, and immediate actions from confirmation dialogs.
4. **Walkthrough**: split into named stages (`### Stage 1: ...`). Each numbered item is one physical action: give the exact control, what to enter or where to get it, and the observable result. List required dialog fields, checkboxes, phrases and final buttons. Warn before a risky action. Place checks before their evidence disappears. End with cleanup and the state or reference the next step needs.
5. **More detail**: rare cases in `::: details Title` sections. Keep essential instructions visible. Put symptoms and recovery in the typed `failureHints`, explain hidden effects in the visible **Behind the scenes** block, and put technical proof in the collapsed **Engineering Reference**.

Use the shape the task needs: a trace can use a comparison table, a failure drill a timeline, a command a working directory, inputs, copyable fenced block, expected output and recovery. Avoid adding stages, tables or sections that repeat each other.

## The corrected model page

`act03-s01` is the approved model for every later page. It shows the required balance: readable tables for where actions live and what each dialog asks, named stages built from the real product controls, and rare detail folded away. Note the corrections that made it accurate:

- **Allow Fake Rails** reads **No** on the Sandbox overview. It is a Live testing-server policy flag; Fake Rails readiness is shown separately under **Provider readiness**.
- **Live sync revision** starts at `0` and increments by 1 only when `pgctl sandbox sync` copies reference data from Live. Seeding and resetting do not change it. There is no second counter to match on that page; just record the number and compare it with **Last synced from Live** (`Never` before the first sync).
- **Sandbox Merchants** displays `Sandbox Merchant <first 8 characters>` for the practice shop; `Development Test Merchant` is its Live name. The fixed Data Lab lab merchant is **Sandbox Merchant 0192f6a0**.

## Source verification rule

Check every route, label, precondition and container (page header, row button, row menu or dialog) against the `.tsx` / `.rs` source **and** the running product before publishing. Reconcile discrepancies with source and the running product, and record every factual correction and its source in `uat-studio/BUILD_TRACKER.md`. Never put planning bullets, reviewer notes or a list of coverage strings into the tutorial.

## Review and continuation

The owner approved the WP-05 reference page on 2026-12-25 and authorised automatic continuation across work packages. Follow the path in order and review each page against the benchmark without waiting for another editorial approval. Record missing evidence explicitly. Editorial approval does not authorise a deployment, a shared reset or a Live-plane mutation.

## Technical contract

- Put prose in `uat-studio/catalog/content/<stepId>.md`. Import and register it in `uat-studio/catalog/content/index.ts` (`STEP_MARKDOWN` + `STEP_CONTENT`). Keep checks, tester confirmations, optional Data Lab references, behind-the-scenes notes, failure hints, engineering references and glossary terms typed in TypeScript.
- Markdown runs through `web/src/v3/markdown.ts`: `html: false`, tables scroll sideways (`v3-table-scroll`), fenced code blocks have Copy buttons, `::: details Title` renders a collapsed `<details>`, and `::: info|warning|success|danger` renders a callout. Keep the CSP unchanged; never add inline scripts or styles.
- Raw `curl` commands belong only in fenced code blocks, never in prose. Every code block receives a language and label when it contains commands.
- Keep existing facts, inputs, labels, routes, check IDs, confirmations, failure paths and proof when migrating a page. Remove migrated legacy prose fields from TypeScript so each page has one source.
- **By Hand is the main path.** Every `Check Now` must pass with zero Data Lab clicks. Data Lab is optional setup or cleanup only, kept in its side panel; it never supplies the test result being proved.
- Do not use a glossary term in visible text before the step that explains it. Update `catalog/terms.ts` `introducedIn` when a term is genuinely first explained in an earlier page.
- Every covered surface item from `coverageForStep(stepId)` must still be named in the step's visible text.

## Verification before every stop

Run, from `uat-studio/`:

```bash
bun test
bunx --bun tsc --noEmit
bun run build
bun web/headless-check.ts
```

`test/content-gate.test.ts` pins completed package IDs independently of the registry, checks Markdown registration/rendering, visible labels, real portal routes, term order, verifier wiring, Data Lab independence, fenced commands and the honest Go-Live gate. Extend its completed-package lists when a package is authorised and finished; never weaken a gate to make a page pass.

Then deploy locally, open every changed page in a real browser on desktop and at 390 px, check direct links, mobile overflow, readable tables, folds, Copy, saved inputs, RTL, next-step navigation and console/page/HTTP errors, and save screenshots with their paths. Exercise the real test stack by hand (and optionally with the offered shortcut) and record observed results, negative cases and cleanup. If the stack is unavailable, distinguish local rendering from unverified product behaviour. Update `BUILD_TRACKER.md`, the affected `project-design` parts and the dated `project-design/TRACKER.md`.

## Arabic walkthroughs in v3.2

Keep the canonical English lesson and all execution metadata in place. Add Arabic Markdown at `catalog/content/ar/<stepId>.md` and register its translated copy in `catalog/content/ar/index.ts`. Key check and confirmation text by the original IDs. Preserve URLs, commands, exact values and identifiers. Add chapter and step names in `catalog/content/ar/path.ts`. All 86 steps have Arabic lessons. Register new steps in both languages together. Translate each troubleshooting case, Data Lab shortcut and custom guidance message. Keep link destinations, callout types and command bodies in source order. Run `bun test test/v3-arabic.test.ts` and inspect both languages with the header switch.
