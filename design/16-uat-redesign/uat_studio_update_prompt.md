# UAT Studio v3.2: make Chapter 1 easy to read (WP-04P)

Use this in a fresh agent session on commit `bb981927`, with `uat_studio_context_report.md` attached.

## Your task

Chapter 1 of UAT Studio is accurate but hard to read. A tester cannot quickly see **where to go, what to click, and what should happen**.

Fix that. Read the context report and `uat-studio/BUILD_TRACKER.md` first.

## How this runs

There are two phases. Each one ends with a stop.

| Phase | What you do | Then |
|---|---|---|
| 1 | Add Markdown rendering. Rewrite **only** `act03-s01`. | **Stop.** Show me screenshots and wait. |
| 2 | After I approve: rewrite the other 6 steps and update the tests. | **Stop.** Wait for approval before WP-05. |

## How to write

Write for someone doing this for the first time, as if you were sitting next to them.

- Use short, plain sentences.
- Give one action per numbered item.
- Say where to go, what to click or type, and what they should see.
- When you compare two or more actions, pages, roles or states, use a table.
- Say each thing once, in the place where it is needed.
- If something is confusing, **restructure or move it**. Do not add another clause, bracket or disclaimer.
- There are **no word limits**. A longer page is fine if it is easy to scan. Never drop a needed fact to make it shorter.

## Page order

1. **What you'll do**: two or three sentences.
2. **Before you start**: only the things that must already be true.
3. **Reference tables**: only if the step involves several actions or pages.
4. **Walkthrough**: split into named stages.
5. **More detail**: rare cases, in collapsible sections.

Checks, confirmations, Data Lab and failure hints stay in their existing components.

## Example: how `act03-s01` should read

This shows the style and layout. Check every label and route against the source before using it.

> ### What you'll do
>
> Live and Sandbox are two separate worlds. In this step you add practice data to Sandbox, look at it in Admin, and confirm that Live did not change.
>
> **Seed** means "add demo data". **Reset** means "clear it".
>
> On a fresh install, Sandbox has no merchants. Yours is created the first time you seed.
>
> ### Where you can seed and reset
>
> You can do this from the Merchant Portal (`:8085`) and the Admin dashboard (`:8080`).
>
> | Action | Page | Place | Description |
> |---|---|---|---|
> | **Seed demo workspace** | Merchant `/portal/sandbox/overview` | Button on the page | Adds demo data for your own shop. |
> | **Reset my sandbox data** | Merchant `/portal/sandbox/overview` | Button on the page | Clears your own Sandbox data. |
> | **Seed demo workspace** | Admin `/sandbox/merchants` | **Actions** on a merchant's row | Adds demo data for that merchant. |
> | **Seed demo** | Admin `/sandbox/merchants/:id` | Top of the page | Same, for the merchant you have open. |
> | **Seed 20 payments** | Admin `/sandbox/merchants` | **Actions** on a merchant's row | Adds sample payment history. |
> | **Seed history** | Admin `/sandbox/merchants/:id` | Top of the page | Same, for the merchant you have open. |
> | **Reset sandbox** | Admin `/sandbox/merchants` | **Actions** on a merchant's row (not on the detail page) | Clears one merchant's Sandbox data. |
> | **Reset all sandbox data** | Admin `/sandbox/overview` | Top of the page | Clears the Sandbox data of **every** merchant. |
>
> ### What you are asked before it runs
>
> **Merchant Portal**
>
> - **Seed demo workspace** runs as soon as you click it.
> - **Reset my sandbox data** asks *Reset my sandbox data?* Press **Reset**.
>
> **Admin**
>
> | Action | Dialog title | Type | Tick | Then press |
> |---|---|---|---|---|
> | Seed demo workspace / Seed demo | Seed sandbox demo workspace | Nothing | The 3 boxes below | **Seed demo** |
> | Seed 20 payments / Seed history | Seed sandbox payment history | Nothing | The 3 boxes below | **Seed history** |
> | Reset sandbox | Reset merchant sandbox | `RESET` | Merchant reset checklist | **Reset sandbox** |
> | Reset all sandbox data | Reset all sandbox data | `RESET SANDBOX` | Reset sandbox checklist | **Reset sandbox** |
>
> The 3 boxes for both seed dialogs:
>
> - Sandbox merchant scope verified
> - Demo data behavior understood
> - No Live-data impact confirmed
>
> ### Stage 2: Seed your practice shop
>
> 1. In the Merchant Portal, open `/portal/sandbox/overview`.
> 2. Click **Seed demo workspace**. It starts right away.
> 3. In Admin, open `/sandbox/merchants`. Your practice shop should now be in the list.

Notes on the example:

- **Remove the "Dialog rules" bullet** from *Setup by hand*. The two tables replace it.
- **Remove the Data Lab bullet** too. The Data Lab panel beside it already covers this. If the bullet has a fact the panel lacks, move that fact into the panel first.
- Build the other stages (check Sandbox health, inspect and test reset, prove Live did not move) from the existing 12 walkthrough items. Do not invent steps.
- The example says "3 boxes" for the seed dialogs. For the two reset checklists, read the `.tsx` source and **list their boxes** the same way.
- My notes give two names for the practice shop: `Development Test Merchant` and `Sandbox Merchant <first 8 characters>`. Check what Admin's list really shows, and put that name in step 3.

## Rendering: use Markdown

Write each step's prose in its own `.md` file, imported at build time. Keep checks, confirmations, Data Lab, failure hints, engineering reference and terms as typed TypeScript.

The renderer must:

- Support headings, lists, tables, links, inline code and fenced code blocks.
- Have **raw HTML turned off** (for example, `markdown-it` with `html: false`).
- Support collapsible sections and callouts through Markdown containers such as `::: details Title` and `::: warning` (for example, `markdown-it-container`). A literal `<details>` tag will not work with raw HTML off.
- Add a Copy button to every code block.
- Give tables clear headers, comfortable padding, light row striping and sideways scroll on narrow screens.
- Work under the current CSP. Do not loosen it.

Keep what already works: clickable URLs, Copy buttons and saved parameters (`sessionStorage`).

## Phase 2: the other six steps

| Step | What to untangle |
|---|---|
| `act01-s01` | Portals and services → table |
| `act01-s02` | Accounts and which portal each one signs in to → table |
| `act07-s02` | Apply the page order and stages |
| `act07-s08` | The 4-way match (Merchant, Admin, Ledger, Fake Rails) → table |
| `act01-s03` | Dashboard areas → table |
| `act09-s02` | Timeout drill → stages, with code blocks |

Keep every verified fact, label, route and `Check Now` verifier. You may move and reword facts, but not lose them.

## Tests and gates

The current gates read prose from the TypeScript catalog. **Once prose moves to `.md`, they must read the `.md` files.** Otherwise they will pass while checking nothing. Do this for `act03-s01` already in phase 1. Prove it works by adding a bad route on purpose, seeing the test fail, then removing it.

**Remove all word and item-count limits**, including the existing 90-word cap on numbered steps. Do not replace them with warnings or new limits. Clarity is judged on the rendered page.

These must still **fail** the build:

- A route that does not exist in the real portal routers.
- Raw `curl` in prose (fenced code blocks are fine).
- A verifier that depends on Data Lab.
- A dishonest Go-Live gate.
- Any parity regression.

## Keep it this way for WP-05 to WP-11

Later sessions will not see this prompt, so save the rules in the repo. In phase 2:

1. Create `uat-studio/AUTHORING.md`. Copy in *How to write* and *Page order*, and name the approved `act03-s01` as the model page.
2. Add two rules to it:
   - Check every route, label, precondition and container (page header, row button, row menu or dialog) against the `.tsx` / `.rs` source.
   - In each new work package, show the owner one finished page before writing the rest.
3. Link it near the top of `BUILD_TRACKER.md`, with a note to read it before writing any step.

## Before each stop

1. Run `npm test`, `bunx --bun tsc --noEmit`, `bun run build` and `bun web/headless-check.ts` in `uat-studio/`.
2. Deploy locally (`--update --only=uat-studio`).
3. Open the page in real Chromium. Check for clipping, overflow and console errors.
4. Confirm the By-Hand `Check Now` checks pass with zero Data Lab clicks.
5. Save screenshots of every page you rewrote and give me the paths.
6. Re-read each page as a first-time tester. For every action, can you answer: *Where do I go? What do I click? What do I type? What should I see?*

Do not run repeated text-only "clarity review" rounds. Look at the rendered page. I decide whether it is clear.

## Do not break

- The product fixes in `edb5bbaf` and the R8 removals.
- `LoadCredential`, CSRF, CSP and secret-redaction hardening.
- Go-Live gate honesty and honest Verification Runner preflight reporting.
- No buttons that perform the test for the tester.

## Report back

At each stop, keep it short:

- What changed, with screenshot paths.
- Test results.
- For `act03-s01`: confirm that no fact was lost, and list any fact you found to be wrong in the source.

Before each stop, commit and record the commit hash and results in `uat-studio/BUILD_TRACKER.md`.
