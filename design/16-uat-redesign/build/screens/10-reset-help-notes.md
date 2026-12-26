# Screen 10 — Reset progress, Help, Notes and limits

## `/reset` — Reset progress

H1: `Reset progress`
Purpose: clears only the UAT Studio visit marks for this browser; it does not touch any product
data, journal, Sandbox workspace or Fake Rails scenario.

Exact body:

> Resetting progress clears only which screens this browser has visited and the last screen it opened. It does not change any product data, Sandbox workspace, fake bank scenario, journal or account. To reset the Sandbox practice workspace, use Recipe R1 (Merchant portal → Sandbox Overview & Seeder → Reset my sandbox data) or the Data Lab action **Reset Case A preparation**. To restore Edfali, use Recipe R4.

- Button: `Reset my progress` (danger outline)
- On success: `Progress reset. Only visit marks were cleared.`
- Secondary links: `Open Reset Case A preparation (Data Lab)` → `/data-lab/actions/reset-case-a`; `Open Recipe R1 on Case A` → `/case-a#prep`; `Back to Home` → `/`.
- No control on this page resets product data.
- API: `POST /api/progress/reset` (requires session + CSRF) deletes the `uat_progress` rows for the current `uat_sid`; returns `{ok:true}`.

## `/help` — How to read this wall

H1: `How to read this wall`
Sections (exact text):

**The wall** — `Every screen carries the same wall strip: shop → payment gateway → bank with 18 area outlines. A solid plaque is a part that exists; a dashed outline with a red tag is a missing part and the pain it prevents. The brass pin and the line "You are here" show your place. Nothing is locked.`

**Terms** — `The first time a word from the term list appears on a screen, its short meaning is shown beside it in parentheses. Every occurrence is clickable; the panel shows the full meaning and, under For developers, the Rust reference. The panel closes with Close or Escape and returns focus to the word.`

**Action blocks** — `Every action has six labelled facts: Where, Do, Enter, See, Meaning, If not. Where names the app, who is signed in, the menu path and a direct link. Enter gives exact values or says where to read them. If not gives the real cause and fix.`

**Folds** — `How it works and Proof are closed by default. They explain the mechanism and show the records, endpoint, response, database change or source line. A fold never contains a step you must do; everything needed to act is on the surface.`

**By hand and Data Lab** — `A preparation opens on the By hand tab first. Data Lab (quick) is one click away and performs preparation only: resetting/creating the Sandbox practice workspace or setting the bank fault. It never performs the behaviour under test and never signs you in. Both ways end at the same You are ready when read-only check.`

**Read-only verification** — `Check now asks the UAT server to read real product state and compare it with the expected facts. The server returns Passed, Failed, Blocked or NOT VERIFIED with what it observed. Nothing is self-ticked; there is no mark-as-done box.`

**Secrets** — `Passwords are handed to you privately. Never write passwords, tokens, one-time test tokens, OTP codes or database URLs into a note, file or screenshot. The UAT never asks you to paste a secret into a page.`

**Language** — `The tutorial text is English. The navigation, buttons and state labels also work in Arabic (right-to-left) using the language button in the top bar.`

**Direct links** — `Every screen has its own address. Opening a bookmarked step directly shows where it sits on the wall, explains its terms and includes any prerequisite reminder with a link to the full explanation; it does not assume you followed the earlier pages.`

**Where the records live** — `Admin portal (:8080), Merchant portal (:8085 public :8082), Checkout portal (:8083 public :8086), Fake Rails portal (https://127.0.0.1:8447), Maildev (:1080), UAT Studio (:5299 direct, :8448 with basic auth). Port numbers are addresses, not names: the UAT always names the app too.`

Controls: links only, folds, term panel. No actions.

## `/notes` — Notes and limits

H1: `Notes and limits`
Purpose: Records what the UAT cannot prove or that product seeds cannot be assumed. It is a
read-only list; the tester records observations in their own notes outside the app (no “mark
done” boxes).

Sections:

**Honest product limits**
- `Excel (XLSX) statement upload is unavailable and returns XLSX_PARSER_UNAVAILABLE; CSV, MT940 and CAMT.053 are supported.`
- `Server-side PDF rendering is not configured; renderMode SERVER_PDF returns 501 SERVER_PDF_NOT_CONFIGURED. Report PDFs print from the browser via Paged.js.`
- `Regulatory baseline schemas are provisional and cannot be filed (409 REPORT_SCHEMA_NOT_CONFIRMED) until a person confirms the schema.`
- `The Sandbox dispute simulator resolves WON/LOST with notes only; it does not upload evidence; some partial-refund paths return PARTIAL_REFUND_NOT_SUPPORTED.`
- `SMS delivery and Google sign-in exist in code but are switched off on this test server.`
- `Official-provider sandbox on Live is off by default; external official-provider certification is NOT VERIFIED.`
- `The merchant payments UI shows only Created and does not render the API substatus AML_HOLD.`
- `Admin attempt inquiry (POST /api/v1/admin/attempts/:id/inquire) sees Live attempts only; Sandbox attempts use the payer status/return path.`
- `Admin Fake Rails Chaos exposes only Healthy/Flaky/Outage; use the Fake Rails portal per-rail drawer or the control API for clean/timeout_on_confirm/outage/all presets.`
- `The Sandbox seeded 125 LYD link is infinite-use (uses shown n/1000000); a fresh link per run comes from reset+seed or Data Lab prepare-case-a.`

**Single-host limits (A13)**
- `Direct mTLS health of the object vault (:4095) and backup daemon (:4090) from an unprivileged seat is NOT VERIFIED; use the Admin summaries.`
- `Deploy control-host state backup (including its configured Google Drive mirror) is not exposed by any product API receipt; a two-host restore drill, cross-host recovery and a separate Sandbox-plane backup/restore drill are NOT VERIFIED on this single host.`
- `The running object-storage and backup daemon binary hashes are NOT VERIFIED because their start time precedes the installed release binary timestamp.`
- `A scheduled delta reads FAILED with "delta backup needs summarize_wal = on ... (it is \"off\")" until the operator enables summarize_wal on PostgreSQL; full copies, drills and WAL streaming still pass. Counts and timestamps are point-in-time.`

**Seed notes**
- `Seed snapshot (2026-12-22): 66 merchants, 14,915 attempts, 8,500 links, 13,546 journal entries, 57,796 journal lines, 608 ACTIVE vault objects, 160 cash-outs, 203 disputes, 1,176 operator cases, 1,000 approvals, 6 regulatory reports, 133 AML cases, 173 users. Live schema 54, 83 migrations. All counts and ids move as sessions run; read the live screen and record drift in your notes.`
- `Case B seed identifiers: case AML-00021565 / 10be6c18-d37b-747e-8889-000000021565; attempt PA-MXVMDH1X-9D1A69552A; merchant trade name زينب الغرياني للمواد الغذائية - مصراتة (English legal name Zainab Al-Ghariani Foodstuffs - Misrata, secondary).`
- `Operator account uat.operator@pg.dev is created by core-rs admin seed-uat (deploy). If missing, Case B cannot prove the wrong-role refusal; report it.`

**What the tester does with findings**
`Record your own notes in your working document. If a product or UAT screen contradicts this UAT, record the exact screen, URL, timestamp and text and report it; do not edit the UAT or product data to make a step pass.`

Controls: links (`Back to Home`, `Open Help`, `Open If something goes wrong`) and term chips only.
