import type { StoryAct } from "./types.ts";

// Acts 17-18: Institutional Mastery & Certification, and The Rust/ntex Release Crucible & Formal Go-Live Sign-Off.
export const ACTS_17_18: StoryAct[] = [
  {
    "id": "act-17",
    "number": 17,
    "title": "Institutional Mastery & Certification — Interactive Guide v2, Employee Academy, Merchant Guide & Offline Companion",
    "subtitle": "148 interactive articles, 5 exact-decimal browser simulators, 16 browser-graded labs, server-graded certification exams, public certificate verification, and offline Android companion parity",
    "chapterTag": "Act 17 · Knowledge & Certification",
    "storyPrologue": "Institutional payment operations break down when staff rely on tribal folklore instead of exact state machines, accounting equations, and compliance rules. Before final go-live sign-off, Act 17 equips both platform staff and Al-Noor Tech's developers: you explore the 15-book Admin Interactive Guide v2 and all 5 client-side decimal simulators, complete lessons, interactive labs, and a server-graded certification exam in the Employee Academy, verify and revoke certificates across the public verifier and Security Admin Salma Ben-Ali's team console, and validate both Rami Al-Mahdi's Merchant Developer Guide and the offline Android Companion bundle.",
    "storyEpilogue": "The entire training and certification ecosystem is validated across the Admin, Merchant, and Checkout portals plus the offline Android Companion — including optimistic-concurrency progress syncing, zero official exam-bank leakage into offline bundles, and instant public certificate revocation. Everything in the platform has now been lived end-to-end; all that remains is the final Release Crucible and Go-Live Sign-Off in Act 18.",
    "personas": [
      "Nadia Al-Werfalli (Operations Staff Learner — Guide & Academy)",
      "Salma Ben-Ali (Security Admin — Academy Team Governance & Revocation)",
      "Public Verifier (Unauthenticated Certificate Verifier)",
      "Rami Al-Mahdi (Merchant Developer — Guide, API Studio & Companion)"
    ],
    "estimatedMinutes": 50,
    "steps": [
      {
        "id": "act17-s01",
        "actId": "act-17",
        "sceneTitle": "Scene 17.1 · Admin Interactive Guide v2 & All 5 Exact-Decimal Simulators",
        "title": "Admin Interactive Guide v2 & All 5 Exact-Decimal Browser Simulators",
        "narrative": "Tour Admin Interactive Guide v2 across its 15 books, 148 articles with inline glossary popovers and read-state syncing, 173 searchable glossary terms, 36 operational playbooks, 27 safeguard cards (123 checklist items), 140 edge cases (categories A–I), and run hands-on scenarios inside all 5 browser-side `decimal.js` simulators.",
        "portal": "admin-front",
        "routePath": "/guide",
        "persona": "STAFF_LEARNER (Any Authenticated Admin Staff)",
        "requiredAuthorities": [],
        "estimatedMinutes": 12,
        "beforeYouStart": [
          "Confirm the deployed Admin Portal (`{{adminFront}}`) is configured in UAT Studio's **Run Settings** and sign in using an Admin staff account provisioned for your target environment.",
          "In the left sidebar under **Learning**, click **Interactive Guide** (`/guide`)."
        ],
        "glossary": [
          {
            "term": "Interactive Guide v2",
            "meaning": "The versioned, searchable operational handbook embedded directly inside the Admin Portal (15 books, 148 articles, 173 glossary terms, 36 playbooks, 27 safeguard cards, and 140 edge cases)."
          },
          {
            "term": "Safeguard Card",
            "meaning": "A pre-action operational checklist (e.g., `sg-trigger-backup`, `sg-place-legal-hold`) embedded in high-risk admin dialogs to prevent irreversible mistakes."
          },
          {
            "term": "Operational Playbook",
            "meaning": "A step-by-step incident response or decision-tree guide telling operators which screens, authorities, and recovery actions to use in real operational scenarios."
          },
          {
            "term": "Arbitrary-Precision Decimal Math (`decimal.js`)",
            "meaning": "Exact base-10 arithmetic used in all browser simulators so LYD calculations match the backend's 4-decimal `NUMERIC(18,4)` ledger with zero floating-point rounding drift."
          },
          {
            "term": "Point-of-No-Return State",
            "meaning": "The moment a payment attempt leaves local processing and hits an external payment rail, after which the gateway cannot safely cancel it locally without confirming the rail's final outcome."
          }
        ],
        "learning": {
          "whyItExists": "Embeds canonical, versioned domain documentation, pre-action safeguard checklists, and interactive math/crypto/state-machine sandboxes right where operators work.",
          "underTheHood": "Compiled content JSON drives the entire 15-book corpus inside the Admin Portal. All 5 interactive tools on `/guide/tools` execute locally in the browser using `decimal.js` to mirror the exact transform, cryptographic signing, double-entry ledger, route-visibility, and payment-attempt state rules of `core-rs`.",
          "keyInvariants": [
            "Compiled corpus counts match exactly: 15 books, 148 articles, 173 glossary terms, 36 playbooks, 27 safeguard cards (123 checks), and 140 edge cases.",
            "Every money calculation in the Ledger and Transform simulators uses exact decimal math (`decimal.js`), never JavaScript floating-point numbers.",
            "Marking an article read syncs cleanly to backend user progress without blocking navigation."
          ],
          "guideRefs": [
            "/guide",
            "/guide/tools",
            "/guide/cards",
            "/guide/edge-cases"
          ],
          "academyRefs": [
            "track-foundations"
          ]
        },
        "checks": [
          {
            "id": "act17-s01-c1",
            "kind": "ROUTE",
            "label": "Browse the 15 books and 148 articles with inline glossary popovers and read-sync",
            "detail": "Verify that the Interactive Guide home, book views, and article pages render cleanly, show inline glossary popovers, and persist read completion.",
            "howTo": [
              "Open `{{adminFront}}/guide` (sidebar: **Learning → Interactive Guide**) and count the 14 listed books.",
              "Click into any book (`/guide/book/:bookId`) and open an article (`/guide/a/:articleId`).",
              "Hover or click an underlined glossary term inside the article body to confirm the inline definition popover opens.",
              "Mark the article as read (or scroll to completion), refresh the page, and confirm the read checkmark persists."
            ],
            "expectedOutcome": "All 15 books and sampled articles render cleanly with working inline glossary popovers and persisted read-state checkmarks."
          },
          {
            "id": "act17-s01-c2",
            "kind": "ROUTE",
            "label": "Search and deep-link across all 173 glossary terms on /guide/glossary",
            "detail": "Verify instant filtering across the 173-term glossary and direct deep-linking to individual definitions.",
            "howTo": [
              "Navigate to `{{adminFront}}/guide/glossary` from the Guide navigation bar.",
              "Confirm 173 glossary terms are indexed, then type a search keyword (such as `idempotency` or `maker`) and filter by category.",
              "Click a term's permalink (`/guide/glossary/:slug`) and reload that URL directly."
            ],
            "expectedOutcome": "All 173 glossary terms filter instantaneously and direct `/guide/glossary/:slug` links scroll to and highlight the exact definition."
          },
          {
            "id": "act17-s01-c3",
            "kind": "ROUTE",
            "label": "Inspect the 36 operational playbooks on /guide/playbook",
            "detail": "Verify that all 32 situation playbooks display decision steps, required staff permissions, and deep links to portal screens.",
            "howTo": [
              "Navigate to `{{adminFront}}/guide/playbook`.",
              "Confirm 36 operational playbooks are listed and open at least two (e.g., an incident or reconciliation playbook).",
              "Verify each playbook shows clear step-by-step actions, required authorities, and clickable portal route links."
            ],
            "expectedOutcome": "All 36 operational playbooks render cleanly with actionable decision trees, required authority badges, and working links to portal pages."
          },
          {
            "id": "act17-s01-c4",
            "kind": "ROUTE",
            "label": "Audit all 27 Safeguard Cards (123 checklist items) on /guide/cards",
            "detail": "Verify that all 25 pre-action safeguard cards render with their severity badges and individual checklist items.",
            "howTo": [
              "Navigate to `{{adminFront}}/guide/cards`.",
              "Confirm 27 safeguard cards are displayed (spanning from `sg-approve-request` through `sg-place-legal-hold`, totaling 123 checks).",
              "Open two cards (such as `sg-trigger-backup` and `sg-place-legal-hold`) and inspect their severity badges and checklist copy."
            ],
            "expectedOutcome": "All 27 safeguard cards and their 123 checklist items render cleanly with severity indicators and clear operational context."
          },
          {
            "id": "act17-s01-c5",
            "kind": "ROUTE",
            "label": "Filter all 140 documented edge cases (categories A–I) on /guide/edge-cases",
            "detail": "Verify that the edge-case encyclopedia filters cleanly across all 9 categories (concurrency, ledger, AML, webhooks, expiry, and more).",
            "howTo": [
              "Navigate to `{{adminFront}}/guide/edge-cases`.",
              "Confirm 140 edge cases are cataloged.",
              "Click through category filters A through I and open an entry to inspect its invariant explanation and expected failure handling."
            ],
            "expectedOutcome": "All 140 edge cases filter cleanly by category A–I and show exact system invariants and failure behaviors."
          },
          {
            "id": "act17-s01-c6",
            "kind": "UI_BUTTON",
            "label": "Test the Transform Sandbox and Crypto Lab simulators on /guide/tools",
            "detail": "Verify that the Transform Sandbox evaluates exact decimal/string/date chains and the Crypto Lab produces deterministic HMAC and SHA-256 signatures.",
            "howTo": [
              "Navigate to `{{adminFront}}/guide/tools`.",
              "Open the **Transform Sandbox** tool, enter a decimal amount (such as `125.755`) and apply a transform chain (e.g., decimal scaling/rounding or string/date formatting), then inspect the exact output.",
              "Open the **Crypto Lab** tool, enter a sample payload and signing secret, and compute the canonical HMAC-SHA256 / SHA-256 digest."
            ],
            "expectedOutcome": "The Transform Sandbox computes exact base-10 decimal outputs with zero floating-point drift, and the Crypto Lab emits deterministic signatures matching backend rules."
          },
          {
            "id": "act17-s01-c7",
            "kind": "UI_BUTTON",
            "label": "Test the Ledger Explorer, Visible Rails Explainer, and Attempt State Explorer",
            "detail": "Verify the remaining three browser simulators: double-entry balancing, checkout route filtering explanations, and payment-attempt state transitions.",
            "howTo": [
              "On `{{adminFront}}/guide/tools`, open the **Ledger Explorer** and simulate a payment posting—confirm Debits equal Credits to 4 decimal places (`0.0000` drift).",
              "Open the **Visible Rails Explainer**, toggle route health, limits, or canary weights, and confirm it explains exactly why each rail is shown or hidden at checkout.",
              "Open the **Attempt State Explorer** and test both legal and illegal state transitions, including the point-of-no-return boundary."
            ],
            "expectedOutcome": "Ledger Explorer enforces exact 4-decimal DR == CR balance, Visible Rails Explainer clearly states exclusion reasons, and Attempt State Explorer accurately distinguishes valid vs illegal state transitions."
          }
        ],
        "apis": [
          "GET /api/v1/academy/progress",
          "PUT /api/v1/academy/progress"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [],
        "rustParity": {
          "status": "EXACT",
          "note": "Guide content is compiled client-side JSON and user read-progress sync routes are natively implemented in `core-rs`."
        }
      },
      {
        "id": "act17-s02",
        "actId": "act-17",
        "sceneTitle": "Scene 17.2 · Employee Academy: Lessons, 16 Labs & Server-Graded Exams",
        "title": "Employee Academy — Tracks, Lessons, 16 Browser-Graded Labs & Server-Graded Exams",
        "narrative": "Work through the Employee Academy's 8 tracks, 12 modules, 58 lessons (116 knowledge checks), and 18 interactive browser-graded labs (104 tasks across 6 task kinds), verify optimistic concurrency (`baseRev`) on progress saves, complete a server-graded certification exam (checking eligibility, 3 integrity acknowledgements, countdown timer, 80% pass threshold, 0 critical questions missed, and 30-minute fail cooldown), and inspect the 13 guided live staging drills on `/academy/help`.",
        "portal": "admin-front",
        "routePath": "/academy",
        "persona": "STAFF_LEARNER (Any Authenticated Admin Staff)",
        "requiredAuthorities": [],
        "estimatedMinutes": 16,
        "beforeYouStart": [
          "Confirm the deployed Admin Portal (`{{adminFront}}`) is configured in UAT Studio's **Run Settings** and sign in using an Admin staff account provisioned for your target environment.",
          "If you want to start from a clean 0% learner state (or clear a 30-minute exam cooldown during testing on a non-production environment), run the Data Lab action **Scoped Reset: Academy Progress, Exams & Certificates**.",
          "In the left sidebar under **Learning**, click **Employee Academy** (`/academy`)."
        ],
        "glossary": [
          {
            "term": "Optimistic Concurrency (`baseRev`)",
            "meaning": "A revision number sent when saving Academy progress (`PUT /api/v1/academy/progress`). If another browser tab already incremented the revision, the server rejects the stale write with HTTP 409 so progress is never overwritten."
          },
          {
            "term": "Browser-Graded Interactive Lab",
            "meaning": "Hands-on exercises (18 labs, 104 tasks across 6 interactive formats) graded instantaneously in the browser against deterministic vectors (`lab-vectors.json`)."
          },
          {
            "term": "Server-Graded Certification Exam",
            "meaning": "A timed assessment drawn from a server-only 242-question bank (49 marked critical). Answer keys never leave `core-rs`."
          },
          {
            "term": "Critical Question Zero-Miss Rule",
            "meaning": "Passing a certification exam requires BOTH an overall score of at least 80% AND zero missed critical safety questions (such as maker-checker, tipping-off prohibition, or ledger immutability)."
          },
          {
            "term": "Exam Cooldown",
            "meaning": "A mandatory 30-minute waiting period enforced server-side after a failed exam attempt before the candidate can start a retry."
          }
        ],
        "learning": {
          "whyItExists": "Certifies operations, finance, compliance, and security staff before granting sensitive production permissions, guaranteeing critical safety rules are never misunderstood.",
          "underTheHood": "Learner progress syncs via `GET/PUT /api/v1/academy/progress` with optimistic locking (`baseRev` mismatch returns HTTP 409). Labs grade 104 tasks deterministically on the client against `lab-vectors.json`. Certification exams pull randomized questions from a server-only 242-question pool (`core-rs`), enforce a live server timer, grade strictly on the server (requiring >= 80% and 0 critical missed), impose a 30-minute cooldown on failure, and issue a signed certificate badge on pass.",
          "keyInvariants": [
            "Catalog totals match exactly: 8 tracks, 12 modules, 58 lessons (116 checks), 18 labs (104 tasks across 6 kinds), 8 exams, and 13 live staging drills.",
            "`PUT /api/v1/academy/progress` rejects stale `baseRev` values with HTTP 409 so concurrent tabs cannot clobber each other.",
            "The 242-question official exam bank and its answer keys never leave `core-rs`.",
            "Passing requires score >= 80% AND `criticalMissed === 0`; any failure enforces a 30-minute retry cooldown."
          ],
          "guideRefs": [
            "/academy",
            "/academy/help"
          ],
          "academyRefs": [
            "track-foundations",
            "track-finance-ops",
            "track-aml-compliance",
            "track-security-admin"
          ]
        },
        "checks": [
          {
            "id": "act17-s02-c1",
            "kind": "ROUTE",
            "label": "Navigate the 8 tracks, 12 modules, and 58 lessons with embedded checks",
            "detail": "Verify that the full Academy curriculum hierarchy loads cleanly and updates completion percentages as you answer lesson checks.",
            "howTo": [
              "Open `{{adminFront}}/academy` (sidebar: **Learning → Employee Academy**) and click **Tracks** (`/academy/tracks`).",
              "Verify all 8 tracks are listed, open a track (`/academy/track/:trackId`), open a module (`/academy/module/:moduleId`), and open a lesson (`/academy/lesson/:lessonId`).",
              "Answer the embedded knowledge checks at the bottom of the lesson and confirm the track completion percentage updates."
            ],
            "expectedOutcome": "All 8 tracks, 12 modules, 58 lessons, and 116 embedded checks load cleanly with accurate live completion progress."
          },
          {
            "id": "act17-s02-c2",
            "kind": "UI_BUTTON",
            "label": "Complete interactive browser-graded labs across the 6 task kinds",
            "detail": "Verify that opening labs under `/academy/lab/:labId` grades tasks deterministically in the browser and records completion.",
            "howTo": [
              "From a track or module page, open representative interactive labs (`/academy/lab/:labId`) from the 16-lab / 92-task catalog.",
              "Submit both an intentionally wrong answer (to verify helpful feedback) and the correct answer across representative task kinds.",
              "Confirm the lab marks itself completed and updates your progress bar."
            ],
            "expectedOutcome": "Each lab grades instantaneously against deterministic vectors, shows clear per-task feedback, and persists completion to your Academy profile."
          },
          {
            "id": "act17-s02-c3",
            "kind": "API",
            "label": "Verify optimistic concurrency (baseRev) on Academy progress saves",
            "detail": "Verify that saving progress with the latest `baseRev` increments the revision while submitting a stale `baseRev` fails closed with HTTP 409.",
            "howTo": [
              "Complete a lesson check with DevTools → **Network** open and inspect `PUT /api/v1/academy/progress`—note the `baseRev` sent and the incremented `rev` returned.",
              "Open a second tab to `/academy`, complete a check in Tab 1 (advancing `rev`), or replay the earlier `PUT /api/v1/academy/progress` payload with the old `baseRev` via DevTools / `curl`.",
              "Inspect the HTTP status returned for the stale `baseRev` write."
            ],
            "expectedOutcome": "A matching `baseRev` updates cleanly and returns `rev + 1`; a stale `baseRev` is rejected with HTTP 409 Conflict so two tabs never silently overwrite each other."
          },
          {
            "id": "act17-s02-c4",
            "kind": "DIALOG",
            "label": "Check exam eligibility and require all 3 integrity acknowledgements",
            "detail": "Verify that the Start Exam button stays disabled until prerequisites are satisfied AND all three academic integrity checkboxes are ticked.",
            "howTo": [
              "Open a certification exam page (`/academy/exam/:examId`) for a track whose prerequisite lessons/labs you completed (or check an ineligible track first to verify the prerequisite lock message).",
              "Confirm `GET /api/v1/academy/exams/:examId/eligibility` reports your prerequisite status.",
              "Check only 2 of the 3 integrity acknowledgement boxes and confirm **Start Exam** remains disabled; then check the 3rd box."
            ],
            "expectedOutcome": "The **Start Exam** button unlocks only when eligibility is true AND all 3 integrity acknowledgements are checked."
          },
          {
            "id": "act17-s02-c5",
            "kind": "API",
            "label": "Complete a timed server-graded exam (80% pass, 0 critical missed, 30m cooldown)",
            "detail": "Verify server-side exam delivery, countdown timer, strict critical-question zero-miss grading, 30-minute fail cooldown, and certificate issuance on pass.",
            "howTo": [
              "Click **Start Exam** (`POST /api/v1/academy/exams/:examId/start`) and verify the server delivers a randomized question set with a live countdown timer (and zero answer keys in the Network response).",
              "To test the failure rule and 30-minute cooldown, submit an intentionally failing attempt on a practice/secondary track and confirm `POST .../submit` records failure and locks retries for 30 minutes (use Data Lab **Scoped Reset: Academy Progress, Exams & Certificates** if you want to clear cooldown immediately).",
              "Complete an exam with >= 80% score and 0 critical questions missed and submit."
            ],
            "expectedOutcome": "Missing even one critical question fails the attempt regardless of overall score and starts a 30-minute cooldown; scoring >= 80% with 0 critical missed issues a formal certificate badge."
          },
          {
            "id": "act17-s02-c6",
            "kind": "ROUTE",
            "label": "Inspect all 13 guided live staging drills on /academy/help",
            "detail": "Verify that the Academy Help & Drills page renders all 11 hands-on staging practice drills.",
            "howTo": [
              "Navigate to `{{adminFront}}/academy/help`.",
              "Scroll through the catalog of 13 live staging drills and expand at least two drills."
            ],
            "expectedOutcome": "All 13 live staging drills load cleanly with clear staging prerequisites, step-by-step instructions, and verification checklists."
          }
        ],
        "apis": [
          "GET /api/v1/academy/progress",
          "PUT /api/v1/academy/progress",
          "GET /api/v1/academy/exams/:examId/eligibility",
          "POST /api/v1/academy/exams/:examId/start",
          "POST /api/v1/academy/exams/:examId/submit"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "pg-reset-academy-progress"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "`pg-domain-academy` and `core-rs` implement exact `baseRev` optimistic concurrency, exam eligibility, server-only question delivery, 80% / 0-critical grading, and 30-minute cooldown enforcement."
        }
      },
      {
        "id": "act17-s03",
        "actId": "act-17",
        "sceneTitle": "Scene 17.3 · Public Certificate Verification & Team Governance",
        "title": "Public Certificate Verification & Security Admin Team Governance",
        "narrative": "Inspect an earned printable certificate on `/academy/certificate/:badgeId`, verify its opaque `publicId` anonymously on the Checkout Portal (`{{checkoutFront}}/verify/certificate/:publicId`) with zero authentication or staff PII exposure, then open the Security Admin Team Governance console (`/academy/team`) to export the team compliance roster and revoke a certificate—confirming an instant flip from `valid` to `revoked` on the public verifier.",
        "portal": "admin-front",
        "routePath": "/academy/team",
        "persona": "SECURITY_ADMIN + Unauthenticated Public Verifier",
        "requiredAuthorities": [
          "security:read",
          "security:write"
        ],
        "estimatedMinutes": 10,
        "beforeYouStart": [
          "Confirm both the Admin Portal (`{{adminFront}}`) and Checkout Portal (`{{checkoutFront}}`) are configured in UAT Studio's **Run Settings** and reachable.",
          "Have at least one earned certification badge from Scene 17.2 (note its `badgeId` and opaque `publicId`).",
          "Sign in to the Admin Portal (`{{adminFront}}`) using a Security Admin account provisioned for your target environment, and keep a separate logged-out Incognito window ready for anonymous public verification."
        ],
        "glossary": [
          {
            "term": "Opaque Public Certificate ID (`publicId`)",
            "meaning": "A random, non-guessable token printed on a staff certificate so external auditors or banks can verify validity without ever learning internal database IDs."
          },
          {
            "term": "Public Certificate Verifier",
            "meaning": "An unauthenticated page hosted on the Checkout Portal (`{{checkoutFront}}/verify/certificate/:publicId`) that returns only certificate status (`valid`, `expired`, or `revoked`), holder name, track title, and issue/expiry dates."
          },
          {
            "term": "Team Governance Console (`/academy/team`)",
            "meaning": "A Security Admin-only dashboard showing every staff member's training progress, exam pass status, certificate expiry dates, roster export, and instant revocation controls."
          },
          {
            "term": "Immediate Certificate Revocation",
            "meaning": "A Security Admin action that invalidates a certificate on the spot with a mandatory reason, immediately flipping the public verifier to `revoked` and writing an immutable audit log entry."
          },
          {
            "term": "Zero-PII Public Response",
            "meaning": "The privacy guarantee that the public verification API never exposes internal staff emails, user IDs, phone numbers, or role assignments."
          }
        ],
        "learning": {
          "whyItExists": "Allows regulators, auditors, and partner banks to confirm staff certifications through a public verification link with zero internal PII exposure, while giving Security Admins instant revocation power when roles change or credentials expire.",
          "underTheHood": "Passing an exam mints a certificate carrying an opaque `publicId`. Checkout Portal's `/verify/certificate/:publicId` calls the unauthenticated verification endpoint returning only `{ status, holderName, trackTitle, issuedAt, expiresAt }`. `/academy/team` is restricted strictly to `SECURITY_ADMIN` and exposes CSV/XLSX roster export and `POST /api/v1/academy/certificates/:identifier/revoke`.",
          "keyInvariants": [
            "Public verification requires zero authentication and never returns staff email, `userId`, or internal role lists.",
            "`/academy/team` rejects non-Security-Admin staff with HTTP 403.",
            "Revoking a certificate takes effect immediately on the public verifier (`valid → revoked`) and records an immutable audit log row."
          ],
          "guideRefs": [
            "/academy/team"
          ],
          "academyRefs": [
            "track-security-admin"
          ]
        },
        "checks": [
          {
            "id": "act17-s03-c1",
            "kind": "ROUTE",
            "label": "Inspect the printable formal certificate on /academy/certificate/:badgeId",
            "detail": "Verify that an earned badge renders a formal printable A4 certificate displaying holder name, track title, badge ID, opaque `publicId`, and issue/expiry dates.",
            "howTo": [
              "From `{{adminFront}}/academy`, click one of your earned certification badges to open `/academy/certificate/:badgeId`.",
              "Verify that holder name, track title, badge ID, opaque `publicId`, and issued/expiry timestamps all display accurately.",
              "Copy the `publicId` (or click the verification link) and open browser Print Preview briefly to verify clean A4 certificate layout."
            ],
            "expectedOutcome": "The formal certificate displays complete metadata, an opaque `publicId`, and clean printable A4 styling."
          },
          {
            "id": "act17-s03-c2",
            "kind": "ROUTE",
            "label": "Verify the opaque publicId anonymously on Checkout Portal",
            "detail": "Verify that an unauthenticated browser can confirm certificate validity on `{{checkoutFront}}/verify/certificate/:publicId` without logging in.",
            "howTo": [
              "Open a logged-out Incognito/Private browser window.",
              "Navigate to `{{checkoutFront}}/verify/certificate/<YOUR_PUBLIC_ID>` (replacing `<YOUR_PUBLIC_ID>` with the `publicId` copied in Check 1).",
              "Also test a bogus ID such as `{{checkoutFront}}/verify/certificate/nonexistent-test-id` to confirm safe not-found handling."
            ],
            "expectedOutcome": "The valid `publicId` displays status `valid` with holder name, track title, and dates (zero login prompts); an unknown ID displays a clean not-found state."
          },
          {
            "id": "act17-s03-c3",
            "kind": "INVARIANT",
            "label": "Confirm /academy/team is strictly gated to Security Admins",
            "detail": "Verify that non-Security-Admin staff are denied access (HTTP 403) while Security Admins load the full team compliance roster.",
            "howTo": [
              "In your Security Admin browser, open `{{adminFront}}/academy/team` and confirm the staff certification matrix loads cleanly.",
              "If you have a non-Security-Admin staff account provisioned in your target environment (or test via API with a non-Security-Admin token), attempt to open `/academy/team` or `GET /api/v1/academy/team`."
            ],
            "expectedOutcome": "Non-Security-Admin accounts receive HTTP 403 / access denied; Security Admins see the complete staff certification matrix."
          },
          {
            "id": "act17-s03-c4",
            "kind": "UI_BUTTON",
            "label": "Export the Team Governance certification roster to CSV/XLSX",
            "detail": "Verify that clicking Export on `/academy/team` downloads a valid compliance spreadsheet with staff progress and certificate expiry dates.",
            "howTo": [
              "On `{{adminFront}}/academy/team`, click **Export** (choose CSV or Excel `.xlsx`).",
              "Wait for the file to download and open it to inspect the columns."
            ],
            "expectedOutcome": "A valid CSV/XLSX roster downloads containing staff names, completed tracks, exam statuses, and certificate expiry dates."
          },
          {
            "id": "act17-s03-c5",
            "kind": "DIALOG",
            "label": "Revoke a certificate and confirm instant 'revoked' status on the public verifier",
            "detail": "Verify that revoking an active certificate flips the anonymous public verifier immediately from `valid` to `revoked`.",
            "howTo": [
              "On `{{adminFront}}/academy/team`, locate your test certificate and click **Revoke**.",
              "Enter a revocation reason in the confirmation dialog and submit (`POST /api/v1/academy/certificates/:identifier/revoke`).",
              "Switch to your Incognito window at `{{checkoutFront}}/verify/certificate/<YOUR_PUBLIC_ID>` and reload the page."
            ],
            "expectedOutcome": "Revocation succeeds immediately, and reloading the public verifier flips the status badge from `valid` to `revoked` with zero cache delay."
          },
          {
            "id": "act17-s03-c6",
            "kind": "INVARIANT",
            "label": "Verify the revocation audit log entry and zero PII leakage on the public API",
            "detail": "Verify that revocation is recorded immutably in `/audit-logs` and that the raw public verification JSON omits all internal staff PII.",
            "howTo": [
              "Open **Governance → Audit Log** (`{{adminFront}}/audit-logs`) and verify an audit entry shows the revoking Security Admin, certificate identifier, and revocation reason.",
              "Run the `curl` command below (replacing `<YOUR_PUBLIC_ID>`) and inspect every JSON field returned by the public verifier endpoint."
            ],
            "command": "curl -k -sS \"{{checkoutApi}}/api/v1/verify/certificate/<YOUR_PUBLIC_ID>\"",
            "expectedOutcome": "An immutable audit row records the revocation details, and the public API JSON contains ONLY public certificate summary fields (zero `email`, `userId`, or `roles` fields)."
          }
        ],
        "apis": [
          "GET /api/v1/academy/certificates/:badgeId",
          "GET /api/v1/academy/verify/:publicId",
          "GET /api/v1/academy/team",
          "GET /api/v1/academy/team/export",
          "POST /api/v1/academy/certificates/:identifier/revoke"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "pg-reset-academy-progress"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Public certificate verification, Security Admin team governance, CSV/XLSX roster export, and immediate audited revocation are all natively implemented in `core-rs`."
        }
      },
      {
        "id": "act17-s04",
        "actId": "act-17",
        "sceneTitle": "Scene 17.4 · Merchant Guide, Developer API Studio & Offline Android Companion",
        "title": "Merchant Guide, Developer API Studio & Offline Android Companion Parity",
        "narrative": "Tour the Merchant Portal Guide (First-5 onboarding checklist, 10 operations chapters M-01 through M-10, 5 developer chapters D-01 through D-05, exact-decimal Fee Calculator, 4-language API Code Generator for TypeScript/PHP/Python/cURL, and Standard Webhooks 6-check verification workbench), then run the Offline Android Companion content check and build suite proving snapshot SHA-256 parity and zero leakage of the 242-question official exam bank.",
        "portal": "merchant-front",
        "routePath": "/portal/guide",
        "persona": "MERCHANT_DEVELOPER + Companion App Release Engineer",
        "requiredAuthorities": [],
        "estimatedMinutes": 12,
        "beforeYouStart": [
          "Confirm the deployed Merchant Portal (`{{merchantFront}}`) is configured in UAT Studio's **Run Settings** and sign in using a Merchant account provisioned for your target environment.",
          "In the Merchant Portal sidebar under **Overview**, notice **Merchant Guide** (`/portal/guide`) and **Developer API Guide** (`/portal/guide/developers`).",
          "Keep a terminal open on your operator workstation / repo checkout to run the `companion-app` snapshot integrity, typecheck, test, and build release gate."
        ],
        "glossary": [
          {
            "term": "First-5 Onboarding Checklist",
            "meaning": "A quick-start checklist at the top of the Merchant Guide walking new merchants through their first 5 live integration milestones."
          },
          {
            "term": "Fee Bearer (Merchant vs Customer)",
            "meaning": "A pricing setting deciding whether the gateway commission is deducted from the merchant's payout (`MERCHANT`) or added on top of the customer's checkout total (`CUSTOMER`)."
          },
          {
            "term": "Standard Webhooks Verification",
            "meaning": "The 6-step cryptographic verification check (`webhook-id`, `webhook-timestamp`, `webhook-signature`, base64 `whsec_` secret decoding, timestamp replay window, and constant-time HMAC-SHA256 comparison with multi-signature rotation)."
          },
          {
            "term": "Offline Companion Snapshot",
            "meaning": "A signed static content bundle compiled from the canonical Admin Guide and Academy into `companion-app/` so field staff can study offline on Android with Ed25519-verified over-the-air updates."
          },
          {
            "term": "Official Exam-Bank Isolation",
            "meaning": "A strict build-time security invariant ensuring the 242 official server-graded exam questions and answer keys are NEVER copied into the offline Android Companion bundle (only practice questions ship offline)."
          }
        ],
        "learning": {
          "whyItExists": "Cuts merchant integration time with copy-pasteable 4-language SDK snippets, exact fee previews, and an interactive webhook signature debugger, while giving field staff an offline Android study companion that cannot leak official certification exam answers.",
          "underTheHood": "The Merchant Portal embeds chapters M-01..M-10 and D-01..D-05 alongside browser-side `decimal.js` fee calculation and Standard Webhooks verification tools. The `companion-app` workspace compiles a canonical offline snapshot checked by `bun run content:check`, stripping the 242-question official exam pool and signing updates with Ed25519.",
          "keyInvariants": [
            "The Merchant Fee Calculator computes exact LYD commission, VAT/split, and net settlement using `decimal.js` (zero floating-point drift).",
            "The 4-language Code Generator emits valid TypeScript, PHP, Python, and cURL requests matching live Merchant Edge contracts.",
            "The Standard Webhooks workbench validates all 6 security checks including timestamp skew, tampered payload rejection, and multi-key rotation.",
            "`companion-app` `bun run content:check` proves canonical SHA-256 snapshot parity and ZERO presence of the 242-question official exam bank."
          ],
          "guideRefs": [
            "/portal/guide",
            "/portal/guide/developers",
            "project-design/parts/10-companion/00-companion-app.md"
          ],
          "academyRefs": [
            "track-merchant-ops"
          ]
        },
        "checks": [
          {
            "id": "act17-s04-c1",
            "kind": "ROUTE",
            "label": "Verify the First-5 onboarding checklist and 10 Ops chapters (M-01..M-10)",
            "detail": "Verify that the Merchant Guide displays the First-5 checklist and all 10 merchant operations chapters cleanly in English and Arabic.",
            "howTo": [
              "Open `{{merchantFront}}/portal/guide` (sidebar: **Overview → Merchant Guide**).",
              "Inspect the **First-5** onboarding checklist at the top of the page.",
              "Click through the 10 operations chapters (**M-01** through **M-10**) and toggle the portal language between English and Arabic to verify bilingual layout and deep links."
            ],
            "expectedOutcome": "The First-5 checklist and all 10 Ops chapters (M-01..M-10) render cleanly in both English (LTR) and Arabic (RTL) with working links into Merchant Portal screens."
          },
          {
            "id": "act17-s04-c2",
            "kind": "ROUTE",
            "label": "Verify the 5 Developer integration chapters (D-01..D-05)",
            "detail": "Verify that `/portal/guide/developers` documents API authentication, payment link creation, webhooks, idempotency, and sandbox testing.",
            "howTo": [
              "Click **Overview → Developer API Guide** (`{{merchantFront}}/portal/guide/developers`).",
              "Inspect all 5 developer chapters (**D-01** through **D-05**).",
              "Verify endpoint paths, required headers (`Authorization: Bearer ...`, `Idempotency-Key`), and JSON error envelopes match the Merchant Edge API."
            ],
            "expectedOutcome": "All 5 Developer chapters (D-01..D-05) render cleanly with accurate paths, headers, and error formats."
          },
          {
            "id": "act17-s04-c3",
            "kind": "UI_BUTTON",
            "label": "Test exact LYD arithmetic in the Merchant Fee Calculator",
            "detail": "Verify that the interactive fee calculator reconciles gross amount, fee, caps, and net wallet credit to 4 decimal places with zero floating-point drift.",
            "howTo": [
              "Open the **Fee Calculator** tool inside the Merchant Guide (`/portal/guide` or `/portal/guide/developers`).",
              "Enter a fractional Libyan Dinar amount such as `125.750` LYD.",
              "Switch between **Merchant pays fee** (`MERCHANT`) and **Customer pays fee** (`CUSTOMER`) modes, and test values hitting minimum and maximum fee caps."
            ],
            "expectedOutcome": "Gross amount, gateway fee, commission/VAT breakdown, and net wallet settlement reconcile to exact 4-decimal precision (`0.0000` drift)."
          },
          {
            "id": "act17-s04-c4",
            "kind": "UI_BUTTON",
            "label": "Switch all 4 languages in the API Code Generator (TS / PHP / Python / cURL)",
            "detail": "Verify that the Developer API Studio generates copy-pasteable request snippets across TypeScript, PHP, Python, and cURL.",
            "howTo": [
              "On `{{merchantFront}}/portal/guide/developers`, open the **Code Generator** workbench.",
              "Select an endpoint (such as Create Payment Link) and click through the **TypeScript**, **PHP**, **Python**, and **cURL** tabs.",
              "Click **Copy** on one snippet and inspect that it includes proper `Authorization: Bearer` and `Idempotency-Key` headers."
            ],
            "expectedOutcome": "All 4 language tabs produce syntactically valid, copy-pasteable code matching the Merchant Edge API contract."
          },
          {
            "id": "act17-s04-c5",
            "kind": "INVARIANT",
            "label": "Validate all 6 checks in the Standard Webhooks verification workbench",
            "detail": "Verify that the interactive webhook verifier passes valid signed payloads and pinpoints the exact failed check on tampered bodies or expired timestamps.",
            "howTo": [
              "On `{{merchantFront}}/portal/guide/developers`, open the **Standard Webhooks Workbench**.",
              "Load the sample valid payload (or paste a real `whsec_` secret, `webhook-id`, `webhook-timestamp`, and `webhook-signature`) and click **Verify**—confirm all 6 checks turn green.",
              "Modify a single character in the JSON body and re-verify (confirm the HMAC signature check fails).",
              "Change `webhook-timestamp` to an old timestamp (> 5 minutes old) and re-verify (confirm the timestamp skew check fails)."
            ],
            "expectedOutcome": "All 6 checks (required headers, base64 secret, timestamp window, HMAC-SHA256 signature, constant-time compare, multi-signature rotation) pass on valid inputs and clearly flag tampered or expired payloads."
          },
          {
            "id": "act17-s04-c6",
            "kind": "PARITY",
            "label": "Run the Offline Android Companion snapshot check, tests, and build",
            "detail": "Execute the `companion-app` verification gate to confirm canonical snapshot parity, zero leakage of the 242-question official exam bank, and a clean production build.",
            "howTo": [
              "From your operator workstation / repo checkout, open a terminal at the repository root (or run **Verify Companion App Snapshot & Zero Exam Leak** in Data Lab).",
              "Run the complete `companion-app` verification command below.",
              "Confirm `content:check`, `typecheck`, `bun test`, and `bun run build` all pass with exit code 0."
            ],
            "command": "cd companion-app && bun run content:check && bun run typecheck && bun test && bun run build",
            "expectedOutcome": "All four commands exit 0, confirming SHA-256 canonical snapshot parity, ZERO official 242-question exam-bank files in the offline bundle, valid Ed25519 OTA verification, and a clean web/Android bundle build."
          }
        ],
        "apis": [],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-verify-companion"
        ],
        "rustParity": {
          "status": "CLI_GATE",
          "note": "Static Merchant Guide content and the Offline Android Companion bundle are verified automatically by `companion-app`'s `content:check`, typecheck, unit test, and build suite."
        }
      }
    ]
  },
  {
    "id": "act-18",
    "number": 18,
    "title": "The Rust/ntex Release Crucible — Automated Verification Gates, `pgctl` Live-Shadow Smoke & Formal Go-Live Sign-Off",
    "subtitle": "Automated schema codegen and route-policy checks, 55 frozen cryptographic/money golden vectors, pgctl-managed release validation with live-shadow smoke, and formal 18-act go-live sign-off",
    "chapterTag": "Act 18 · Release Crucible & Sign-Off",
    "storyPrologue": "We have reached the final chapter of Libya's National Payment Gateway UAT journey. Go-live demands mathematical proof — never guesswork — that the Rust/ntex backend (`core-rs`, the 3 edge services, `backup-daemon-rs`, `object-storage-daemon-rs`, and `fake-rails-rs`) honors every frozen contract on money math, cryptography, routing, and persistence. In this final act, Principal Engineer Youssef El-Kikly and Release Manager Salma Ben-Ali run every automated codegen, route-policy, migration-lint, golden-vector, and transcript gate; validate the `pgctl`-managed deployment, worker pause controls, and live-shadow smoke suite; and complete the formal go-live audit across all 9 accepted behavioral notes, the single intentional `SERVER_PDF` 501 boundary, and the known codebase bug register.",
    "storyEpilogue": "Congratulations — you have completed the entire 18-act Payment Gateway UAT story from Day 0 cluster boot to institutional release sign-off! Every portal route, story step, sub-check, Fake Rails provider integration, background worker, AI/regulatory transcript, safeguard card, Data Lab action, Evolution v2 feature, golden vector, and documented issue has been systematically verified and captured in your final UAT Sign-Off Report.",
    "personas": [
      "Youssef El-Kikly (Principal Engineer — Backend Verification Auditor)",
      "Salma Ben-Ali (Release Manager — Go-Live Sign-Off Authority)"
    ],
    "estimatedMinutes": 45,
    "steps": [
      {
        "id": "act18-s01",
        "actId": "act-18",
        "sceneTitle": "Scene 18.1 · Automated Codegen, Route Policy & Golden Vector Gates",
        "title": "Automated Codegen, Route Policy, Migration Lint & 55 Frozen Golden Vector Manifest Entries",
        "narrative": "Run the full suite of deterministic release verification gates from your operator workstation / repo checkout (and verify route-policy and migration lint directly against the deployed binary on `{{serverHost}}`): live PostgreSQL 18 schema codegen check, route-policy coverage check, SQL migration linter, SHA-256 golden-vector manifest verification, byte-exact frozen report transcript tests, Rust workspace formatting/clippy/tests, and canonical `project-design` documentation checks.",
        "portal": "cli-backend",
        "routePath": "backend-rs/tools",
        "persona": "PRINCIPAL_ENGINEER (Workstation CI / Deployed Server Audit)",
        "requiredAuthorities": [
          "CLI_LOCAL_OPERATOR"
        ],
        "estimatedMinutes": 15,
        "beforeYouStart": [
          "These release-gate checks run from your operator workstation / repo checkout (with `cargo`, `sha256sum`, and `bun` installed on your PATH) and against the deployed binary on `{{serverHost}}`.",
          "Ensure your workstation's `DATABASE_URL` and `REDIS_URL` can reach PostgreSQL 18 (`{{postgresHost}}:{{postgresPort}}`) and Redis (`{{redisHost}}:{{redisPort}}`) with migrations applied for DB-backed checks (`schema codegen --check` and DB-gated tests).",
          "Open a terminal at the repository root on your operator workstation."
        ],
        "glossary": [
          {
            "term": "Schema Codegen Check",
            "meaning": "A read-only check (`core-rs schema codegen --check`) proving that generated Rust database models, enums, metadata, and report catalogs exactly match the live migrated PostgreSQL 18 schema."
          },
          {
            "term": "Route Policy Check (`routes-policy.json`)",
            "meaning": "A gate (`core-rs routes check`) proving every single mounted HTTP route in `core-rs` has an explicit security policy declaring its required authority, guard, and audit classification."
          },
          {
            "term": "Golden Vectors (`MANIFEST.sha256`)",
            "meaning": "Frozen cryptographic, money-rounding, webhook-signing, `pgos1` vault-framing, cursor, and audit-hash test files pinned by SHA-256 hashes so silent contract drift is impossible."
          },
          {
            "term": "Migration Linter (`migrate lint`)",
            "meaning": "A static analyzer checking PostgreSQL migrations for unsafe DDL patterns, missing locks/indexes, or broken numbering before release."
          },
          {
            "term": "Canonical Design Generator",
            "meaning": "The `scripts/project-design/build.ts` tool that verifies generated architecture summaries and appendices match the source files in `project-design/parts/**`."
          }
        ],
        "learning": {
          "whyItExists": "Catches silent drift from frozen contracts at build time—covering ledger shard routing, exact 4-decimal `HALF_UP` money rounding, `pgos1` AES-GCM framing (plus Rust unit tests for plane-bound `pgos2` envelopes), canonical JSON key ordering, and route-level authorization coverage.",
          "underTheHood": "CLI gates inside `core-rs` introspect live PostgreSQL 18 to validate generated types and verify every mounted ntex route against `bins/core-rs/routes-policy.json`. `backend-rs/tests/golden-vectors/MANIFEST.sha256` pins every frozen JSON/Markdown vector replayed by the Rust unit and integration test suites.",
          "keyInvariants": [
            "Generated Rust models, quoted `sqlx` enums, metadata, and report catalogs match live PostgreSQL 18 introspection with zero diff.",
            "100% of mounted `core-rs` routes carry an explicit entry in `bins/core-rs/routes-policy.json`.",
            "Every file in `backend-rs/tests/golden-vectors/MANIFEST.sha256` verifies `OK`.",
            "All frozen report/chrome transcript and migration-prompt artefacts match byte-for-byte."
          ],
          "guideRefs": [
            "backend-rs/README.md",
            "backend-rs/IMPLEMENTATION_TRACKER.md"
          ],
          "academyRefs": [
            "track-platform-ops"
          ]
        },
        "checks": [
          {
            "id": "act18-s01-c1",
            "kind": "PARITY",
            "label": "Run Schema Codegen check against live PostgreSQL 18",
            "detail": "Verify that generated Rust database models, enums, metadata, and report catalogs are 100% in sync with the live migrated schema.",
            "howTo": [
              "From your operator workstation / repo checkout (with `DATABASE_URL` pointing to PostgreSQL 18 at `{{postgresHost}}:{{postgresPort}}`, or via Data Lab **Verify Rust Codegen Against Live PostgreSQL**), run the command below.",
              "Confirm it exits 0 with zero drift reported."
            ],
            "command": "cd backend-rs && cargo run -p core-rs -- schema codegen --check",
            "expectedOutcome": "Exits 0 confirming generated `pg-types` models, `sqlx` enums, metadata, and the report catalog match live PostgreSQL 18 introspection."
          },
          {
            "id": "act18-s01-c2",
            "kind": "PARITY",
            "label": "Run Route Policy coverage check and SQL Migration Linter",
            "detail": "Verify that every mounted `core-rs` route has an explicit security policy in `routes-policy.json` and that all PostgreSQL migrations pass linting.",
            "howTo": [
              "To verify the exact `core-rs` binary deployed on `{{serverHost}}`, SSH into `{{serverHost}}` (`ssh <user>@{{serverHost}}`) and run the command below (which discovers the deployed binary path dynamically via `systemd`), or from your operator workstation / repo checkout run `cd backend-rs && cargo run -p core-rs -- routes check && cargo run -p core-rs -- migrate lint` (or Data Lab **Verify Core & Edge Route Policy**).",
              "Confirm both `routes check` and `migrate lint` exit 0 with zero uncovered routes or migration lint violations."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nsudo \"$CORE_BIN\" routes check && sudo \"$CORE_BIN\" migrate lint",
            "expectedOutcome": "Both commands exit 0, proving 100% route-policy coverage (authority, guard, audit class) and clean PostgreSQL migrations."
          },
          {
            "id": "act18-s01-c3",
            "kind": "PARITY",
            "label": "Verify SHA-256 integrity of all frozen Golden Vectors",
            "detail": "Verify that none of the frozen cryptographic, money-rounding, webhook, vault, `pgos1`, cursor, or audit-hash golden vector files were tampered with.",
            "howTo": [
              "From your operator workstation / repo checkout (or via Data Lab **Verify All Frozen Golden Vectors & Snapshots**), run the `sha256sum` manifest check below.",
              "Confirm every line prints `: OK` and the command exits 0."
            ],
            "command": "cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256",
            "expectedOutcome": "Every single entry in `MANIFEST.sha256` reports `OK` with zero checksum mismatches."
          },
          {
            "id": "act18-s01-c4",
            "kind": "PARITY",
            "label": "Run the 24-artefact byte-exact Report Transcript test gate",
            "detail": "Verify that all frozen report transcripts, chrome transcripts, schema catalogs, and migration prompt fixtures reproduce byte-for-byte.",
            "howTo": [
              "From your operator workstation / repo checkout (or via Data Lab **Verify 31 Report & Chrome Transcript Artefacts**), run the command below.",
              "Confirm every test passes with exit code 0."
            ],
            "command": "cd backend-rs && cargo test -p core-rs --test report_transcripts",
            "expectedOutcome": "All 24 report/chrome transcript, catalog JSON, and migration-prompt tests pass byte-for-byte."
          },
          {
            "id": "act18-s01-c5",
            "kind": "PARITY",
            "label": "Run full Rust workspace formatting, Clippy (-D warnings), and cargo test",
            "detail": "Verify zero formatting diffs, zero Clippy warnings across all targets, and 100% passing unit and integration tests across the entire workspace.",
            "howTo": [
              "From your operator workstation / repo checkout, run the full Rust quality gate command below.",
              "Note any DB-gated suites that require PostgreSQL 18 (`{{postgresHost}}:{{postgresPort}}`) and Redis (`{{redisHost}}:{{redisPort}}`), which execute automatically when `DATABASE_URL` and `REDIS_URL` are reachable."
            ],
            "command": "cd backend-rs && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace",
            "expectedOutcome": "`cargo fmt --check`, `cargo clippy -- -D warnings`, and `cargo test --workspace` all exit 0 with zero warnings or failures."
          },
          {
            "id": "act18-s01-c6",
            "kind": "INVARIANT",
            "label": "Verify canonical project-design documentation checks pass",
            "detail": "Confirm generated canonical design docs and appendices are completely up to date and pass link/schema validation.",
            "howTo": [
              "From your operator workstation / repo checkout, run the `project-design` build and check scripts below.",
              "Confirm both exit 0 with zero stale generated files."
            ],
            "command": "bun scripts/project-design/build.ts --check && bun scripts/project-design/check.ts",
            "expectedOutcome": "Both commands exit 0 with zero stale generated files or broken documentation checks."
          }
        ],
        "apis": [],
        "workers": [],
        "transcripts": [
          "transcript-admin-report",
          "transcript-admin-chrome",
          "transcript-merchant-assets",
          "transcript-merchant-no-assets",
          "transcript-merchant-chrome"
        ],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-verify-codegen",
          "cli-verify-route-inventory",
          "cli-verify-golden",
          "cli-verify-transcripts"
        ],
        "rustParity": {
          "status": "CLI_GATE",
          "note": "Primary automated CI verification gate suite for the Rust/ntex backend workspace and canonical documentation."
        }
      },
      {
        "id": "act18-s02",
        "actId": "act-18",
        "sceneTitle": "Scene 18.2 · pgctl Deployment, Worker Controls & Live-Shadow Smoke",
        "title": "pgctl Deployment, Worker Pause Controls & Release Live-Shadow Smoke",
        "narrative": "Verify the deployed fleet on `{{serverHost}}` and the `pgctl` release-management CLI (`pgctl status`, `config validate`, and signed release bundle workflow), test runtime worker controls (`WORKER_DISABLED` at boot plus pause/resume in the Admin Portal), run the live-shadow smoke runner (`bun backend-rs/tools/live/run.ts`) from your operator workstation / repo checkout against release binaries on isolated scratch PostgreSQL 18 + Redis databases, inspect post-smoke ledger invariants, and confirm mTLS and secret-redaction boundaries.",
        "portal": "cli-backend",
        "routePath": "backend-rs/tools/live/run.ts",
        "persona": "PRINCIPAL_ENGINEER (Deployed Server + Workstation CI)",
        "requiredAuthorities": [
          "CLI_LOCAL_OPERATOR"
        ],
        "estimatedMinutes": 15,
        "beforeYouStart": [
          "Confirm your deployed target environment endpoints (`{{adminFront}}`, `{{adminApi}}`, `{{merchantApi}}`, `{{checkoutApi}}`, `{{fakeRailsApi}}`, `{{coreLive}}`, `{{coreSandbox}}`, `{{backupDaemon}}`, `{{objectStorage}}`, and `{{serverHost}}`) are configured in UAT Studio's **Run Settings**.",
          "Have SSH access to `{{serverHost}}` and the path to your environment's `pgctl.toml` for deployed service and config checks.",
          "For Checks 4–6 (live-shadow smoke against compiled release binaries), use your operator workstation / repo checkout with release binaries built (`cd backend-rs && cargo build --release`) if not already built.",
          "Have the Admin Portal (`{{adminFront}}/system/jobs-outbox`) open using an Admin account provisioned for your target environment for testing Runtime Workers pause/resume."
        ],
        "glossary": [
          {
            "term": "`pgctl`",
            "meaning": "The single Rust operations CLI that validates `pgctl.toml`, builds and verifies signed release bundles, and manages local/production gateway services."
          },
          {
            "term": "Signed Release Bundle",
            "meaning": "A `.tar.zst` archive containing compiled Rust binaries, a manifest, an SBOM (Software Bill of Materials), and a `minisign` cryptographic signature verified before deployment."
          },
          {
            "term": "`WORKER_DISABLED`",
            "meaning": "A boot-time environment variable allowing operators to disable specific background workers on a given `core-rs` node without affecting other nodes."
          },
          {
            "term": "Live-Shadow Smoke Runner (`tools/live/run.ts`)",
            "meaning": "An end-to-end verification script that creates scratch `pgw_shadow*` databases, generates an internal OpenSSL mTLS CA, boots the compiled release binaries, drives real HTTP/mTLS traffic across all three edges, and writes `report.json` / `report.md`."
          },
          {
            "term": "mTLS Common Name (CN) Verification",
            "meaning": "Strict client-certificate identity checking inside `core-rs` ensuring only the authorized edge service certificate (for example `admin-edge` for admin internal routes) can call each internal route family."
          }
        ],
        "learning": {
          "whyItExists": "Proves that the exact release binaries—not just dev builds—boot cleanly from validated config, honor runtime worker controls, enforce mTLS boundaries, and preserve 0.0000 ledger balance under real end-to-end traffic.",
          "underTheHood": "`pgctl` renders runtime configuration from `pgctl.toml`, packages/signs/verifies `.tar.zst` releases, and supervises `core-rs` (Live `{{coreLive}}` / Sandbox `{{coreSandbox}}`), the 3 edge services (`{{adminApi}}`, `{{merchantApi}}`, `{{checkoutApi}}`), `fake-rails-rs` (`{{fakeRailsApi}}`), `backup-daemon-rs` (`{{backupDaemon}}`), and `object-storage-daemon-rs` (`{{objectStorage}}`). `backend-rs/tools/live/run.ts` spins up isolated `pgw_shadow*` databases and tests the release binaries end-to-end over real mTLS channels.",
          "keyInvariants": [
            "Dedicated `core-rs` planes serve Live (`{{coreLive}}`) and Sandbox (`{{coreSandbox}}`), with edge BFFs at `{{adminApi}}` (Admin), `{{merchantApi}}` (Merchant), and `{{checkoutApi}}` (Checkout).",
            "`WORKER_DISABLED` removes listed workers from `/health` at boot, while singleton advisory leases ensure background jobs drain exactly once across nodes.",
            "Live-shadow smoke requests match every documented status code, error envelope, and exact 4-decimal money string.",
            "Post-smoke scratch databases maintain 0.0000 drift across ledger shards and balanced journal totals.",
            "Control-host state (`deploy.hydrated.env`, `pki/`, `known_hosts`, `.pgctl-state/`) is sealed into a `.tar.zst.age` bundle, mirrored to Google Drive, and restore-drilled in Stage 6b; `update` runs also execute a live Stage 6c `backup-daemon-rs` scratch restore drill.",
            "`AUTO_GENERATE_MISSING_SECRETS=true`, `DEPLOY_STATE_BACKUP_ENABLED=false`, `--skip-state-backup`, and `--skip-pre-deploy-drill` are hard-forbidden in production."
          ],
          "guideRefs": [
            "backend-rs/IMPLEMENTATION_TRACKER.md",
            "project-design/parts/01-core-back/05-workers.md"
          ],
          "academyRefs": [
            "track-platform-ops"
          ]
        },
        "checks": [
          {
            "id": "act18-s02-c1",
            "kind": "PARITY",
            "label": "Verify deployed fleet health across systemd units, edges, daemons, and pgctl status",
            "detail": "Verify that every deployed `systemd` unit on `{{serverHost}}` and every core, edge, Fake Rails, backup, and object-storage endpoint reports healthy, and that `pgctl` status succeeds.",
            "howTo": [
              "Run the SSH health check below against `{{serverHost}}` to list all running `pg-*` `systemd` services and probe the deployed edge endpoints (`{{adminApi}}`, `{{merchantApi}}`, `{{checkoutApi}}`, `{{fakeRailsApi}}`) plus the mTLS Backup (`{{backupDaemon}}`) and Object Storage (`{{objectStorage}}`) daemons using credentials discovered dynamically from `systemd`.",
              "From your operator workstation / repo checkout (with your environment's `pgctl.toml`), also run `pgctl status --config <path/to/pgctl.toml>` (or `cd backend-rs && cargo run -p pgctl -- status --config <path/to/pgctl.toml>`) to verify fleet status."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nsystemctl list-units --type=service 'pg-*' --no-pager\nfor url in \"{{adminApi}}/health\" \"{{merchantApi}}/health\" \"{{checkoutApi}}/health\" \"{{fakeRailsApi}}/health\"; do\n  echo \"=== $url ===\"\n  curl -k -sf \"$url\" && echo \"\"\ndone\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nBCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=backup-client-cert://p' | tail -n1)\nBKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=backup-client-key://p' | tail -n1)\nOCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=obj-client-cert://p' | tail -n1)\nOKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=obj-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nBACKUP_URL=$(sudo grep -h '^BACKUP_DAEMON_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nOBJ_URL=$(sudo grep -h '^OBJECT_STORAGE_DAEMON_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nsudo curl -sf --cacert \"$CA\" --cert \"$BCERT\" --key \"$BKEY\" \"${BACKUP_URL:-{{backupDaemon}}}/health\" && echo \"\"\nsudo curl -sf --cacert \"$CA\" --cert \"$OCERT\" --key \"$OKEY\" \"${OBJ_URL:-{{objectStorage}}}/v1/health\" && echo \"\"",
            "expectedOutcome": "Every deployed `pg-*` `systemd` unit is active/running, all edge and mTLS daemon health probes return HTTP 200 healthy, and `pgctl status` reports the fleet online."
          },
          {
            "id": "act18-s02-c2",
            "kind": "PARITY",
            "label": "Validate pgctl configuration and signed release workflow",
            "detail": "Verify that `pgctl config validate` passes with zero errors and confirm the release build, sign, and verify commands.",
            "howTo": [
              "From your operator workstation / repo checkout, validate your environment's `pgctl.toml` with `pgctl config validate --file <path/to/pgctl.toml>` and inspect `pgctl release --help` using the command below.",
              "When cutting a release artefact from your operator workstation / CI pipeline, run `cargo run -p pgctl -- release build --out /tmp/pg-release`, followed by `release sign` and `release verify` against the generated `.tar.zst` archive."
            ],
            "command": "cd backend-rs && cargo run -p pgctl -- config validate --file \"${PGCTL_CONFIG:-pgctl.toml}\" && cargo run -p pgctl -- release --help",
            "expectedOutcome": "`config validate` reports zero configuration errors, and the release pipeline builds, signs, and verifies the archive, manifest, SBOM, and minisign signature cleanly."
          },
          {
            "id": "act18-s02-c3",
            "kind": "PARITY",
            "label": "Verify control-host state backup, Google Drive mirror, and pre-deploy restore drill",
            "detail": "Confirm `pgctl state backup` and `pgctl state drill` succeed against the configured local + Google Drive state backup store and verify production guards.",
            "howTo": [
              "Ensure `DEPLOY_STATE_BACKUP_PASSPHRASE`, `DEPLOY_STATE_GDRIVE_FOLDER_ID`, and Google Drive credentials (Service Account JSON or `pgctl state gdrive-auth` OAuth 2.0 refresh token) are configured in `deploy.env`.",
              "Run `pgctl state backup --env deploy/deploy.env` followed by `pgctl state drill --env deploy/deploy.env --latest` (and `pgctl state list --env deploy/deploy.env`) to prove control-host disaster recovery works end-to-end."
            ],
            "command": "cd backend-rs && cargo run -p pgctl -- state list --env \"${PGCTL_ENV:-../deploy/deploy.env}\"",
            "expectedOutcome": "`pgctl state` lists verified `.tar.zst.age` bundles, `pgctl state drill` passes all 8 checks including `pgctl pki verify`, and production configs refuse `AUTO_GENERATE_MISSING_SECRETS=true`."
          },
          {
            "id": "act18-s02-c4",
            "kind": "WORKER",
            "label": "Verify WORKER_DISABLED boot control and Runtime Workers pause/resume UI",
            "detail": "Verify that operators can disable a worker at boot via `WORKER_DISABLED` and temporarily pause/resume a running worker from the Admin Portal.",
            "howTo": [
              "Open **Operations → Jobs & Outbox** (`{{adminFront}}/system/jobs-outbox`) and click the **Runtime Workers** tab.",
              "Pick a non-critical worker (or `BackgroundJobWorker`), click **Pause** for a short duration (`pausedUntil`), confirm its status badge shows Paused, and then click **Resume** to restore normal ticking.",
              "Optional deployed-unit check: SSH into `{{serverHost}}` and inspect `systemctl cat` on your running `pg-core-back*` unit to verify environment configuration; when starting a secondary `core-rs` node with `WORKER_DISABLED=BackgroundJobWorker`, confirm `/health` omits `BackgroundJobWorker` on that node while the remaining node drains jobs exactly once."
            ],
            "expectedOutcome": "Paused workers halt ticking until `pausedUntil` or manual Resume, and `WORKER_DISABLED` omits the named worker cleanly from `/health` without double-processing jobs across nodes."
          },
          {
            "id": "act18-s02-c5",
            "kind": "PARITY",
            "label": "Run the release Live-Shadow Smoke matrix (tools/live/run.ts)",
            "detail": "Execute the end-to-end live-shadow smoke runner against compiled release binaries on isolated scratch databases.",
            "howTo": [
              "From your operator workstation / repo checkout, ensure release binaries exist under `backend-rs/target/release` (build first with `cd backend-rs && cargo build --release` if needed).",
              "Run the live-shadow smoke command below from the repository root (or via Data Lab **Run Rust Live-Shadow Smoke (Release Binaries)**).",
              "Wait for the runner to bootstrap scratch `pgw_shadow*` databases, mint internal mTLS certs, drive the full request matrix, and print the summary."
            ],
            "command": "bun backend-rs/tools/live/run.ts",
            "expectedOutcome": "The runner exits 0 and `report.md` shows every request in the health, guards, admin, merchant, checkout, and object-storage matrix green with zero unexpected status, header, or JSON payload failures."
          },
          {
            "id": "act18-s02-c6",
            "kind": "PARITY",
            "label": "Verify post-smoke ledger shard balances and outbox invariants (--keep-db)",
            "detail": "Confirm that after the live-shadow smoke completes, the scratch databases maintain exact 0.0000 ledger balance and valid outbox event envelopes.",
            "howTo": [
              "From your operator workstation / repo checkout, run the live-shadow smoke with `--keep-db` using the command below so the scratch `pgw_shadow*` databases stay available for inspection.",
              "Inspect `gl_account_shards`, `journal_entries` / `journal_lines`, and `outbox_events` in the printed scratch database (or review the post-run invariant checks in `report.md`).",
              "Drop the temporary `pgw_shadow*` databases when finished."
            ],
            "command": "bun backend-rs/tools/live/run.ts --keep-db",
            "expectedOutcome": "Zero balance drift across `gl_account_shards`, balanced double-entry journal totals, and properly structured outbox event payloads."
          },
          {
            "id": "act18-s02-c7",
            "kind": "INVARIANT",
            "label": "Confirm mTLS certificate enforcement and secret/PAN redaction on errors",
            "detail": "Verify that `core-rs` rejects unauthenticated or wrong-CN mTLS callers with HTTP 403 and never leaks card PANs, CVVs, or secrets in error bodies or logs.",
            "howTo": [
              "From your operator workstation / repo checkout, inspect the `guards` section of the live-shadow smoke report from Check 4 (or run `bun backend-rs/tools/live/run.ts --only guards`).",
              "Verify that calling an internal `core-rs` route without a valid client certificate—or using the wrong service certificate CN—returns HTTP 403.",
              "Verify against the deployed services on `{{serverHost}}` (using `journalctl -u` on running `pg-*` units) and error responses from `{{adminApi}}`, `{{merchantApi}}`, and `{{checkoutApi}}` that malformed or failed payment requests never echo card PAN, CVV, KMS keys, or raw database URLs."
            ],
            "command": "bun backend-rs/tools/live/run.ts --only guards",
            "expectedOutcome": "Every security boundary fails closed with HTTP 403 on invalid/wrong-CN mTLS callers and strips all sensitive secret/card material from error responses and logs."
          }
        ],
        "apis": [
          "GET /health",
          "GET /internal/admin/auth/me"
        ],
        "workers": [
          "BackgroundJobWorker",
          "OutboxRelayWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-live-shadow-smoke"
        ],
        "rustParity": {
          "status": "CLI_GATE",
          "note": "Verified by deployed `systemd`/`pgctl status` fleet health checks on `{{serverHost}}`, `pgctl config validate`, and the live-shadow smoke runner `bun backend-rs/tools/live/run.ts` against compiled release binaries."
        }
      },
      {
        "id": "act18-s03",
        "actId": "act-18",
        "sceneTitle": "Scene 18.3 · Final Behavioral-Notes Audit, Known Bugs & Go-Live Sign-Off",
        "title": "Complete Behavioral-Notes Audit, Known Codebase Bugs Review & UAT Sign-Off Export",
        "narrative": "Conduct the formal go-live sign-off audit: review every one of the 9 accepted Rust behavioral notes in `backend-rs/DEVIATIONS.md` in plain English, confirm native approval execution across all subject families and the single intentional HTTP 501 `SERVER_PDF_NOT_CONFIGURED` boundary, cross-check all 9 remaining entries in UAT Studio's Known Bugs register (after the retired Fake Rails alias/webhook item was removed), and export the final UAT Studio Sign-Off Report.",
        "portal": "cli-backend",
        "routePath": "backend-rs/DEVIATIONS.md",
        "persona": "PRINCIPAL_ENGINEER + RELEASE_MANAGER",
        "requiredAuthorities": [
          "CLI_LOCAL_OPERATOR"
        ],
        "estimatedMinutes": 15,
        "beforeYouStart": [
          "Finish (or review recorded verdicts for) Acts 1–15 and Scenes 16.1–16.2 inside UAT Studio.",
          "Open `backend-rs/DEVIATIONS.md` in your editor so you can cross-check each documented behavioral note.",
          "Open UAT Studio's **Coverage Matrix** tab to inspect the **Deviations** and **Known Bugs** tables before exporting your final report."
        ],
        "glossary": [
          {
            "term": "Accepted Behavioral Note (`DEV-xxx`)",
            "meaning": "A documented, intentionally accepted implementation detail in `backend-rs/DEVIATIONS.md` that has been reviewed for safety and approved for production."
          },
          {
            "term": "Intentional 501 Boundary (`SERVER_PDF_NOT_CONFIGURED`)",
            "meaning": "The single deliberately unimplemented endpoint option: server-side PDF rendering returns HTTP 501 because client-side A4 Paged.js vector PDF is the official renderer."
          },
          {
            "term": "Native Governance Executor (`pg-gov-exec`)",
            "meaning": "The Rust approval execution module that atomically applies approved maker-checker requests across commerce, finance, compliance, storage, gateway, and Evolution subjects, failing closed with HTTP 409 on unknown subjects."
          },
          {
            "term": "Known Codebase Bug Register (9 active/resolved entries)",
            "meaning": "Nine UI/service quirks tracked in UAT Studio's Coverage Matrix (three already resolved—`BUG-01`, `BUG-06`, `BUG-07`—and six remaining UI quirks). The former Fake Rails gateway alias/extra `/webhook/` entry was removed because provider manifests now document aliases and paths."
          },
          {
            "term": "UAT Sign-Off Dossier",
            "meaning": "The JSON/Markdown report exported from UAT Studio capturing every act/step verdict, operator notes, timestamps, coverage percentages, and formal deviation sign-off."
          }
        ],
        "learning": {
          "whyItExists": "Eliminates go-live surprises by ensuring engineering and release leadership explicitly review and sign off on every accepted architectural behavior, the single intentional 501 boundary, and all documented codebase quirks.",
          "underTheHood": "`backend-rs/DEVIATIONS.md` is the canonical ledger of all 9 accepted behavioral notes. Every governance approval subject, the AI Gateway Spec Importer, Regulatory Studio authoring, and the Dynamic Report Engine run natively in `core-rs`; only server-side PDF rendering intentionally returns HTTP 501.",
          "keyInvariants": [
            "All 9 accepted behavioral notes (`DEV-019`, `DEV-037`, `DEV-046`, `DEV-047`, `DEV-049`, `DEV-050`, `DEV-053`, `DEV-063`, `DEV-076`) are reviewed with plain-English risk confirmation.",
            "Every governance approval subject executes atomically inside `pg-gov-exec` with maker ≠ checker; unknown subjects fail closed with HTTP 409 `NO_EXECUTABLE_SUBJECT`.",
            "AI Spec Importer and Regulatory Studio authoring are fully native; only `SERVER_PDF` returns HTTP 501 `SERVER_PDF_NOT_CONFIGURED`.",
            "The exported UAT Studio Sign-Off Report captures verdicts across all 18 Acts, 80 steps, 550 sub-checks, 33 workers/timers, 26 transcripts, 27 safeguard cards, 27 Data Lab actions, 9 Evolution features, and 9 known bugs."
          ],
          "guideRefs": [
            "backend-rs/DEVIATIONS.md",
            "backend-rs/IMPLEMENTATION_TRACKER.md"
          ],
          "academyRefs": [
            "track-platform-ops",
            "track-security-admin"
          ]
        },
        "checks": [
          {
            "id": "act18-s03-c1",
            "kind": "PARITY",
            "label": "Audit checkout routing, outbox projection, and raw-SQL ledger notes (DEV-019, DEV-037, DEV-063)",
            "detail": "Review three core money-path implementation notes and confirm zero impact on financial correctness.",
            "howTo": [
              "Open `backend-rs/DEVIATIONS.md` (or UAT Studio → **Coverage Matrix → Deviations**) and review these three notes:",
              "**DEV-019 (Checkout rail ordering):** The live checkout route resolver supports `EFFECTIVE_COST`, `STRICT_PRIORITY`, and `WEIGHTED` ordering, while the standalone pure domain crate keeps weight + route-ID ordering for unit tests.",
              "**DEV-037 (Transactional read-model projection):** `OutboxRelayWorker` updates the daily merchant and route summary read models (`rm_merchant_daily_stats` / `rm_route_daily_volumes`) inside the same transaction that acknowledges `attempt.transitioned` outbox events.",
              "**DEV-063 (Raw-SQL ledger & CAS shard repair):** The ledger refuses disabling raw SQL (`LEDGER_RAW_SQL=false`), always scopes GL account lookups by currency, generates UUIDv7 in Rust, reads shard widths per posting, and repairs drifted shards via compare-and-set (CAS)."
            ],
            "expectedOutcome": "All three notes are reviewed and confirmed safe: double-entry money integrity and checkout ordering behave as documented."
          },
          {
            "id": "act18-s03-c2",
            "kind": "PARITY",
            "label": "Audit Fake Rails and Backup Daemon operational notes (DEV-046, DEV-047, DEV-049, DEV-050)",
            "detail": "Review four infrastructure and simulator operational notes and confirm they are acceptable for staged rollout.",
            "howTo": [
              "In `backend-rs/DEVIATIONS.md` (or UAT Studio's **Deviations** tab), review these four notes:",
              "**DEV-046 (Fake Rails chaos & transport):** Fake Rails supports real TCP socket resets (`SOCKET_RESET` closes the socket with no HTTP response), any IANA timezone, optional TLS/mTLS, HMAC control auth, and per-provider webhook signing from the manifests (`RSA_SHA256` for `evo_pay` using the `openssl` CLI; `HMAC_SHA256` for the other 19 families).",
              "**DEV-047 (Fake Rails Excel numeric cells):** Fake Rails statement `.xlsx` exports write amount and fee columns as real numeric Excel cells (with inline strings elsewhere), while CSV and JSON exports remain byte-exact.",
              "**DEV-049 (Backup engines & remote tiers):** Native PostgreSQL, WAL-G, and Barman engines plus S3 (SigV4) and SSH/rclone tiers are implemented; running live WAL-G/Barman against an external host remains a lab verification step.",
              "**DEV-050 (Continuous WAL & Vault copy):** WAL archive push, `wal-fetch`, partial WAL PITR restore, continuous `pg_receivewal` supervision, object-storage blob copy, KEK escrow, and drill decryption are implemented natively."
            ],
            "expectedOutcome": "All four operational notes are confirmed accurate and acceptable for production rollout."
          },
          {
            "id": "act18-s03-c3",
            "kind": "PARITY",
            "label": "Audit Admin Edge relay and UUID validation notes (DEV-053, DEV-076)",
            "detail": "Review the two HTTP edge and input-validation notes covered by the edge contract test suite.",
            "howTo": [
              "In `backend-rs/DEVIATIONS.md` (or UAT Studio's **Deviations** tab), review these two notes:",
              "**DEV-053 (Admin Edge HTTP relay):** `admin-edge` streams upstream response bodies byte-for-byte, parses multipart uploads only after LAN and auth rate limiters pass, uses flat query parsing (no nested bracket syntax), and omits `RateLimit-*` response headers.",
              "**DEV-076 (Up-front UUID validation & read pool):** Read routes validate UUID path parameters up front—returning typed HTTP 400/404 instead of generic HTTP 500 errors—and route replica-safe reads through the replica-aware read pool."
            ],
            "expectedOutcome": "Both edge and validation notes are confirmed safe, intentional, and covered by automated contract tests."
          },
          {
            "id": "act18-s03-c4",
            "kind": "PARITY",
            "label": "Verify native approval execution across all subject families and 409 fail-closed guard",
            "detail": "Confirm that every governance approval subject executes atomically with maker ≠ checker and that unknown subject types fail closed with HTTP 409.",
            "howTo": [
              "Review your approved maker-checker items across prior acts (commerce, finance, compliance, backup policy, storage legal-hold lift, gateway, and Evolution v2 controls).",
              "From your operator workstation / repo checkout, run the governance executor tests below to verify atomic execution across every subject family and confirm unknown subjects return HTTP 409 `NO_EXECUTABLE_SUBJECT` with zero state mutation."
            ],
            "command": "cd backend-rs && cargo test -p pg-gov-exec",
            "expectedOutcome": "All `pg-gov-exec` tests pass: every supported approval subject executes atomically with maker ≠ checker, and unknown subjects fail closed with HTTP 409 `NO_EXECUTABLE_SUBJECT`."
          },
          {
            "id": "act18-s03-c5",
            "kind": "PARITY",
            "label": "Confirm AI Spec Importer, Regulatory Studio, and intentional 501 SERVER_PDF boundary",
            "detail": "Verify that Gateway AI Spec Importer and Regulatory Studio authoring are fully native, leaving `SERVER_PDF` as the single intentional HTTP 501 boundary.",
            "howTo": [
              "Confirm from Acts 3, 12, and 13 that Gateway AI Spec Importer (transcript/verify/import) and Regulatory Studio (XSD/XLSX/DOCX authoring and exports) executed natively with zero 501 errors.",
              "Confirm from Scene 14.1 Check 8 (`RUST-501-SERVER-PDF`) that only `renderMode: 'SERVER_PDF'` on `POST /api/v1/report-engine/execute` intentionally returns HTTP 501 `SERVER_PDF_NOT_CONFIGURED` while client Paged.js vector PDF works cleanly."
            ],
            "expectedOutcome": "AI Spec Importer and Regulatory Studio are confirmed 100% native; `SERVER_PDF` is formally acknowledged as the single intentional HTTP 501 boundary with zero state corruption."
          },
          {
            "id": "act18-s03-c6",
            "kind": "INVARIANT",
            "label": "Cross-check all 9 remaining entries in the Known Bugs register",
            "detail": "Review UAT Studio's Known Bugs tab so every known UI or service quirk is accounted for rather than misreported as an unexplained failure.",
            "howTo": [
              "In UAT Studio, open the **Coverage Matrix** tab and click **Known Bugs**.",
              "Confirm the three already-resolved entries (**BUG-01** merchant wallet options routing, **BUG-06** onboarding Step 4 bank details save, **BUG-07** `/portal/statements` route guard).",
              "Review the six remaining documented quirks (**BUG-02** sandbox cross-link missing `/portal` prefix, **BUG-03** merchant dashboard period query mismatch, **BUG-04** live payment link dialog field mismatch, **BUG-05** developer token IP-whitelist toggle & scope hint, **BUG-08** checkout 404 redirect & push cancel UX, **BUG-10** Admin Ctrl+K search dead click when `merchantId` is absent). The retired Fake Rails alias/`/webhook/` item is no longer current; aliases are documented in provider manifests."
            ],
            "expectedOutcome": "All 9 remaining entries are reviewed, accurately classified, and accounted for in the UAT session notes; no retired Fake Rails alias item is listed as current."
          },
          {
            "id": "act18-s03-c7",
            "kind": "UI_BUTTON",
            "label": "Export the Final UAT Studio Sign-Off Report",
            "detail": "Generate and archive the complete JSON/Markdown UAT Sign-Off Dossier for this verification run.",
            "howTo": [
              "In the top toolbar of UAT Studio, click **Export Sign-Off Report** (or **Export Dossier**).",
              "Choose Markdown and/or JSON export and save the downloaded sign-off report file.",
              "Open the downloaded report and verify it contains per-act and per-step verdicts, notes, timestamps, active environment profile, coverage percentages, and your behavioral-notes sign-off summary."
            ],
            "expectedOutcome": "A complete UAT Sign-Off Report downloads cleanly with all 18 Acts, step verdicts, coverage metrics, and formal sign-off audit records intact."
          }
        ],
        "apis": [],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-verify-route-inventory",
          "cli-verify-golden",
          "cli-live-shadow-smoke"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Final governance sign-off step explicitly auditing all 9 accepted Rust behavioral notes (DEV-019, DEV-037, DEV-046, DEV-047, DEV-049, DEV-050, DEV-053, DEV-063, DEV-076) and the single intentional `SERVER_PDF_NOT_CONFIGURED` HTTP 501 boundary.",
          "deviationIds": [
            "DEV-019",
            "DEV-037",
            "DEV-046",
            "DEV-047",
            "DEV-049",
            "DEV-050",
            "DEV-053",
            "DEV-063",
            "DEV-076",
            "RUST-501-SERVER-PDF"
          ]
        },
        "knownBugIds": [
          "BUG-01",
          "BUG-02",
          "BUG-03",
          "BUG-04",
          "BUG-05",
          "BUG-06",
          "BUG-07",
          "BUG-08",
          "BUG-10"
        ]
      }
    ]
  }
];
