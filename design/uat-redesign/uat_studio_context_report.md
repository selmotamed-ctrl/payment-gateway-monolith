# UAT Studio v3.2: context report

**Date:** 2026-12-24
**Repository:** `payment-gateway-monolith`
**Commit:** `bb981927c725eb9b601ee3988b548d13a6275177` (includes WP-04R `15f8c975` and the WP-03 mTLS fix)
**For:** any new agent or engineer picking up this work

## 1. The short version

| Question | Answer |
|---|---|
| What is this? | A web app that guides a human tester through the whole payment gateway before go-live. |
| Where are we? | Chapter 1 (7 steps) is written. 79 of 86 steps remain. |
| What is wrong? | Chapter 1 is accurate but cluttered and hard to read. |
| What is next? | Fix one page (`act03-s01`), get the owner's approval, then fix the rest of Chapter 1. |
| What is blocked? | WP-05 and later, until the owner approves. |

## 2. What we are building

UAT Studio (`uat-studio/`) is the production and pre-production readiness gate for the Payment Gateway Monolith. It is a standalone Bun + TypeScript web app, served locally on `:5299` / `:8448`.

It takes a tester, including one who does not know the system, through every part of the platform in a logical order: system health and sign-in, Sandbox isolation, a first 25.000 LYD end-to-end payment, timeout, recovery and idempotency, and then the rest of the 15 chapters.

**Why it was redesigned:** the original UAT covered everything. Later redesigns cut it into disconnected "Case A / Case B / A0–A18" scenes that dropped large parts of the platform and felt like starting mid-story. v3.2 must deliver:

1. **Full coverage** of every page, form, dialog, table, metric, worker, watcher, engine, CLI command and failure boundary.
2. **A readable story** that builds step by step.
3. **Proof** through read-only server checks, tester confirmations and Verification Runners.

## 3. The platform

| Portal | Port |
|---|---|
| Admin Back Office | `:8080` |
| Merchant Portal | `:8085` |
| Hosted Checkout | `:8083` |
| Fake Rails Tester Portal | `:8447` |

| Plane | Contains |
|---|---|
| Live | `payment_gateway_monolith` database, Live core |
| Sandbox | `payment_gateway_sandbox` database, Sandbox core, Fake Rails |

The two planes are strictly separate.

The backend includes the Rust services (`core-rs`, `object-storage-daemon-rs`, workers, watchers, engines), the `pgctl` CLI, a double-entry ledger, webhooks, settlement and clearing, disputes, compliance with maker-checker, and backup/DR drills.

## 4. The owner's rules

1. **Clear for humans.** It should read like a good engineering handbook, not instructions for an AI agent.
2. **Clarity over length.** No word limits.
3. **Never act for the tester.** Steps guide the person through the real product screens.
4. **By-Hand is the main path.** Every `Check Now` must pass by hand alone, with no Data Lab clicks.
5. **Data Lab is optional.** It is only for setup, cleanup and reset shortcuts, never for the test itself. It needs preflight and a typed confirmation phrase, and never touches Live.
6. **Both kinds of proof.** Tester checkboxes and read-only `Check Now` verifiers. Neither alone is enough for go-live sign-off.
7. **Layout fits the step.** Tables, stages, code blocks or callouts, as the content needs.
8. **Keep earlier hardening.** Never revert the `edb5bbaf` product fixes, the R8 parity removals, or the `LoadCredential`, CSRF, CSP and redaction hardening.

## 5. Progress so far

| Package | What it delivered | Status |
|---|---|---|
| WP-00 | Coverage manifest, route/tool/dialog inventory, v3.2 architecture | Done |
| WP-01 | App shell, routing, state store, security hardening | Done |
| WP-02 | Data Lab actions, SQL fenced to the Sandbox database | Done |
| WP-03 + mTLS fix | Live diagnostics, including the storage daemon mTLS probe through `pg-uat-studio.service`; Verification Runners framework | Done |
| WP-04 | Chapter 1, v3 verifiers, glossary and recipes | Done |
| WP-04R | Fixes for incident `INC-2026-12-24-UAT-ACT03-S01-01` (below) | Done |
| WP-05 to WP-11 | Chapters 2–15, remaining verifiers and runners, final readiness gate | Not started |

Chapter 1 steps: `act01-s01`, `act01-s02`, `act03-s01`, `act07-s02`, `act07-s08`, `act01-s03`, `act09-s02`.

**WP-04R fixed:**

- The explanation that a fresh Sandbox merchant is created lazily.
- `v3-sandbox-demo-workspace` resolving automatically on both paths.
- The `v3-dev-merchant-scope` preflight.
- Exact Admin container labels and `recipes.ts` routes and headings.
- Go-Live gate honesty (`catalog/gate.ts`).
- Saved parameters, clickable URLs, code blocks with copy buttons, `.v3-paren` styling.
- A stricter `content-gate.test.ts`.

**Last verified results at `bb981927`:**

| Check | Result |
|---|---|
| `npm test` | 120 pass, 0 fail (15 files) |
| `bunx --bun tsc --noEmit` | Exit 0 |
| `bun run build` | Clean |
| `bun web/headless-check.ts` | 20 pass, 0 fail |
| Fresh-state Chromium run (`/tmp/opencode/wp04r-verify.ts`) | 92 pass, 0 fail |

## 6. The problem right now

### What the owner sees

On `act03-s01`, under *Setup by hand* (`chapter1.ts`, line 287), this is one bullet:

> Dialog rules: Admin **Seed sandbox demo workspace** and **Seed sandbox payment history** require three checklist items (**Sandbox merchant scope verified**, **Demo data behavior understood**, **No Live-data impact confirmed**) and no typed phrase; press **Seed demo** or **Seed history**. Admin **Reset merchant sandbox** requires `RESET` in **Type RESET to confirm** plus **Merchant reset checklist** and **Reset sandbox**; **Reset all sandbox data** requires `RESET SANDBOX` in **Type RESET SANDBOX to confirm** plus **Reset sandbox checklist** and **Reset sandbox**. The Merchant portal **Seed demo workspace** button seeds immediately with no checklist, and **Reset my sandbox data** opens **Reset my sandbox data?** with a **Reset** button.

It is followed by:

- A 105-word bullet (line 288) on using Data Lab, which repeats the panel beside it.
- A flat list of 12 steps (lines 320–335) with no headings, tables or grouping.

### What the owner said

Lightly tidied from his messages:

> The content should not be cluttered on each other with confusing content. It should be clear.

> Why is it cluttered and described as if I'm reading for an AI agent?

> I don't want word limits, or at least we can loosen them. What I care about is clarity.

His rough idea, **not exact wording**: start with a sentence such as "In the Sandbox, we can seed and reset from these places", give a table with **Action, Page, Place, Description**, then explain each in simple words. Markdown is welcome.

### Why it happened

1. **Layout tools went unused.** `walkthrough.ts` (lines 142–246) already renders `paragraph`, `bullets`, `numbered`, `callout`, `facts`, `code`, `table` and `terms`. Chapter 1 uses `table` once and `facts` never.
2. **Some tools are missing.** `StepBlock` (`types.ts`, lines 57–65) has no headings, no collapsible sections and no Markdown.
3. **The gate measured the wrong thing.** WP-04R capped only `numbered` items at 90 words. Dense material moved into `bullets` of 105–115 words.
4. **Review added clutter.** 11 rounds of text-only "clarity review" (`BUILD_TRACKER.md`, lines 268–279) each added disclaimers, brackets and edge cases into the sentences.

### What we will do

- Write prose in Markdown, with raw HTML turned off.
- Use tables and named stages.
- Remove word limits altogether.
- Save the writing rules in the repo for later chapters.
- Approve one page before rewriting the others.
- Judge clarity from the rendered page, and the owner decides.

The details are in `uat_studio_update_prompt.md`.

## 7. Known product findings

These were verified earlier. Do not hide them or rediscover them.

1. **Sandbox merchants are created lazily.** A fresh deploy has 0 rows. `ensure_merchant_envelope()` creates one on first use (`dev-merchant@payment-gateway.local` → `Sandbox Merchant <first 8 characters>`). Data Lab creates `Sandbox Merchant 0192f6a0` (ID `0192f6a0-1111-7111-8111-111111111111`).
2. **`RESET SANDBOX` does not remove merchant rows.** It clears wallets, apps, links, payments, disputes, object storage and Fake Rails accounts. It keeps the append-only journal/GL history and the merchant rows, with zero counts. A true zero-merchant test needs a clean Sandbox database.
3. **`dev-merchant` must be unscoped** to create custom links in `act07-s02` and `act09-s02`: `app_scope_ids = []` (`DEV_MERCHANT_UNSCOPED=true`). `v3-dev-merchant-scope` checks this.
4. **`Copy checkout URL` can give the wrong port.** Without `VITE_CHECKOUT_BASE_URL`, it copies `:8085/pay/<key>` instead of `:8083/pay/<key>`. Tell the tester in a short note.
5. **Reused Sandbox wallets can look odd.** A new payment may post to the oldest `MERCHANT_WALLET` GL account while the newest wallet row shows the `500.000` top-up. Trust **Net to merchant** and the **Journal entry**.
6. **Admin login is rate limited** to 10 attempts per 15 minutes per IP. Pace automated browser logins.
7. **Three Verification Runners fail preflight locally:** `vr-evolution-e2e`, `vr-ledger-shard-repair` and `vr-bench-smoke`. Keep reporting this honestly until they are wired (WP-09/WP-11).

## 8. Check these before relying on them

- **Practice shop name.** Earlier notes call it `Development Test Merchant`. Finding 1 says `Sandbox Merchant <first 8 characters>`.
- **Reset checklists.** The boxes inside *Merchant reset checklist* and *Reset sandbox checklist* are not listed anywhere yet.
- **Line numbers** are for `bb981927` and will move.
- **The `/tmp` verification script** may be gone in a fresh session.

## 9. Key files

All paths are under `uat-studio/`.

| Area | Files |
|---|---|
| Schema and content | `catalog/types.ts`, `catalog/path.ts`, `catalog/content/chapter1.ts`, `catalog/content/act09-s02.ts`, `catalog/recipes.ts`, `catalog/terms.ts`, `catalog/gate.ts` |
| Rendering | `web/src/v3/views/walkthrough.ts`, `home.ts`, `datalab.ts`, `glossary.ts`, `signoff.ts` (same folder), `web/src/v3/styles.css` |
| Verifiers and Data Lab | `server/verifiers/v3.ts`, `server/verifiers/v3-registry.ts`, `server/datalab/v3-actions.ts`, `server/datalab/sql-actions.ts` |
| Tests and tracking | `test/content-gate.test.ts`, `test/v3-verifiers.test.ts`, `web/headless-check.ts`, `BUILD_TRACKER.md` |
