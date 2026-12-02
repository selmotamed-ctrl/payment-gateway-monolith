import type { StoryAct } from "./types";

export const ACTS_05_08: StoryAct[] = [
  // ===========================================================================
  // ACT 5 — ONBOARDING AL-NOOR TECH: LANDING, SIGNUP, KYB, SCREENING & ACTIVATION
  // ===========================================================================
  {
    id: "act-05",
    number: 5,
    title: "Onboarding Al-Noor Tech — Landing, Signup, KYB, Screening & Four-Eyes Activation",
    subtitle: "From public Aurora Ledger simulator through 5-step KYB, AV quarantine, screening, and maker-checker activation",
    chapterTag: "ACT 05 · ONBOARDING & KYB",
    storyPrologue:
      "Tariq Al-Mansouri and Salma Ben-Ali are launching Al-Noor Tech LLC in Tripoli—an electronics and software storefront that needs Sadad, Edfali, Moamalat, LYPay, and POS payments without integrating twenty banks individually. Before a single Libyan Dinar can flow, they explore the public merchant landing page, verify their account, complete the 5-step KYB dossier, survive antivirus and sanctions screening, and earn four-eyes activation from the platform's operations and compliance teams.",
    storyEpilogue:
      "Al-Noor Tech LLC is now an ACTIVE merchant with verified beneficial owners, clean pgos1-encrypted KYB artifacts, cleared screening dispositions, and an immutable four-eyes approval record. The onboarding gate held firm against EICAR malware and missing payout persistence (BUG-06) without leaking internal security verdicts.",
    personas: [
      "Merchant Founder (Al-Noor Tech)",
      "Admin Operations Maker (OPERATOR)",
      "Admin Operations Checker (SUPER_ADMIN)",
      "KYB / Compliance Reviewer (COMPLIANCE)",
    ],
    estimatedMinutes: 75,
    steps: [
      {
        id: "act05-s01",
        actId: "act-05",
        sceneTitle: "Scene 5.1 · The Front Door",
        title: "Merchant Public Landing, Registration, Email Verification, Login & Google OAuth",
        narrative:
          "Tariq visits the public Merchant Portal landing page to test fee math across Libya's payment rails before registering Al-Noor Tech LLC. Along the way, we verify every public auth lifecycle route, the retired identity-verification endpoint, Google OAuth state exchange, and hardened cookie + CSRF transport.",
        portal: "merchant-front",
        routePath: "/",
        persona: "Merchant Founder (Al-Noor Tech)",
        requiredAuthorities: [],
        estimatedMinutes: 18,
        learning: {
          whyItExists:
            "Public onboarding and authentication are the outermost attack surface of the merchant edge. They must convert legitimate Libyan businesses smoothly while enforcing CSRF protection, strict Decimal fee previews, MFA readiness, and zero legacy identity-bypass endpoints.",
          underTheHood:
            "`merchant-edge` terminates public HTTPS, enforces `SESSION_COOKIE_MODE` HttpOnly cookies alongside `x-pg-csrf: 1`, and forwards auth payloads over mTLS 1.3 to `core-rs`, which owns bcrypt hashing, email verification tokens, MFA challenge issuance, and Google OAuth nonce/exchange validation.",
          keyInvariants: [
            "Landing fee calculations use `decimal.js` (4 dp internal, 2/3 dp display)—never IEEE-754 floats.",
            "`POST /auth/verify-identity` permanently returns `410 IDENTITY_VERIFICATION_RETIRED` so legacy bypass flows cannot be revived.",
            "Under `SESSION_COOKIE_MODE`, every state-changing merchant request without `x-pg-csrf: 1` is rejected before reaching `core-rs`.",
            "Maintenance mode banner renders dynamically from public runtime status without requiring authentication.",
          ],
          guideRefs: ["book-1-chapter-1.1", "book-1-chapter-1.2", "book-9-chapter-9.1"],
          academyRefs: ["m1", "m2", "m4"],
          watchOutFor: [
            "Ensure `SESSION_COOKIE_MODE` is tested with both browser cookies and missing `x-pg-csrf` header to confirm CSRF enforcement.",
            "Verify Google OAuth finish route rejects replayed or expired exchange codes cleanly.",
          ],
        },
        checks: [
          {
            id: "act05-s01-c01",
            kind: "UI_BUTTON",
            label: "Aurora Ledger HeroDemo 5-rail interactive simulator",
            detail:
              "On `/`, switch across all 5 simulated rails inside `HeroDemo` (Sadad, Edfali, Moamalat, LYPay, MobiCash) and inspect the live status timeline and Arabic/English labels.",
            expectedOutcome:
              "Each rail updates the simulated flow preview cleanly with zero console errors and synchronized EN/AR copy.",
          },
          {
            id: "act05-s01-c02",
            kind: "UI_BUTTON",
            label: "FeePreview decimal.js calculator across all 3 fee bearers",
            detail:
              "In `FeePreview` on `/`, enter `125.750` LYD and toggle `MERCHANT_ABSORBS`, `PAYER_SURCHARGE`, and `SPLIT` fee bearer modes.",
            expectedOutcome:
              "Payer total, gateway fee, platform fee, and merchant net reconcile to exact Decimal values (zero floating-point drift like `.0000000001`).",
          },
          {
            id: "act05-s01-c03",
            kind: "ROUTE",
            label: "Maintenance banner check on public landing & login",
            detail:
              "Verify the public maintenance status banner renders when platform maintenance mode is enabled and stays absent under normal operation on `/` and `/login`.",
            expectedOutcome:
              "Maintenance notice displays bilingual advisory text without crashing public routes or exposing admin diagnostics.",
          },
          {
            id: "act05-s01-c04",
            kind: "API",
            label: "Registration & email verification lifecycle (`/register`, `/verify-email`)",
            detail:
              "Submit registration on `/register` (`POST /auth/register`), request a resend (`POST /auth/email/resend`), then complete `/verify-email` (`POST /auth/email/verify`).",
            expectedOutcome:
              "Account is created in unverified state, resend respects rate limits, and valid token flips email verification to true.",
          },
          {
            id: "act05-s01-c05",
            kind: "API",
            label: "Password login, MFA challenge & forgot/reset password",
            detail:
              "Exercise `/login` (`POST /auth/login`), complete 2FA (`POST /auth/mfa/verify`), and test `/forgot-password` + `/reset-password` end-to-end.",
            expectedOutcome:
              "Invalid passwords fail without user enumeration; valid MFA issues session; password reset rotates hash and invalidates old sessions.",
          },
          {
            id: "act05-s01-c06",
            kind: "ROUTE",
            label: "Google OAuth start, callback & finish (`/auth/google/finish`)",
            detail:
              "Initiate `GET /auth/google/start`, follow callback to `/auth/google/finish`, and submit `POST /auth/google/exchange`.",
            expectedOutcome:
              "OAuth state/PKCE checks succeed for valid exchanges and reject tampered/replayed codes with 400/401.",
          },
          {
            id: "act05-s01-c07",
            kind: "INVARIANT",
            label: "Retired identity verification endpoint returns 410",
            detail:
              "Send a request to `/auth/verify-identity` on the merchant edge/core API.",
            expectedOutcome:
              "Returns HTTP `410` with error code `IDENTITY_VERIFICATION_RETIRED` on the Rust stack.",
          },
          {
            id: "act05-s01-c08",
            kind: "INVARIANT",
            label: "`SESSION_COOKIE_MODE` + `x-pg-csrf: 1` enforcement",
            detail:
              "Issue an authenticated `POST` mutation using only the HttpOnly session cookie first without `x-pg-csrf: 1`, then with `x-pg-csrf: 1`.",
            expectedOutcome:
              "Request without `x-pg-csrf: 1` is blocked with 403 CSRF error; request with header succeeds.",
          },
          {
            id: "act05-s01-c09",
            kind: "PARITY",
            label: "Rust auth cookie, MFA entropy & bcrypt cost-12 contract conformance",
            detail:
              "Verify `core-rs` responses for `/auth/login`, `/auth/mfa/verify`, and bearer passthrough when `Authorization` header is present (`DEV-014`, `DEV-015`, `DEV-016`, `DEV-082`).",
            expectedOutcome:
              "Wire payloads, status codes, cookie flags, and session expiry behavior conform to the documented contract.",
          },
        ],
        apis: [
          "POST /api/v1/merchant/auth/register",
          "POST /api/v1/merchant/auth/email/verify",
          "POST /api/v1/merchant/auth/email/resend",
          "POST /api/v1/merchant/auth/login",
          "POST /api/v1/merchant/auth/mfa/verify",
          "POST /api/v1/merchant/auth/forgot-password",
          "POST /api/v1/merchant/auth/reset-password",
          "GET /api/v1/merchant/auth/google/start",
          "POST /api/v1/merchant/auth/google/exchange",
          "POST /api/v1/merchant/auth/verify-identity (410)",
        ],
        workers: ["OutboxNotificationWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["pg-reset-onboarding", "cli-dev-users"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Auth wire contract conforms to project-design. Rust forwards caller Authorization verbatim (DEV-014), sources MFA/token bytes from CSPRNG UUIDv4 (DEV-015), checks session `exp` against explicit clock (DEV-016), and hashes passwords with bcrypt cost 12 (DEV-082).",
          deviationIds: ["DEV-014", "DEV-015", "DEV-016", "DEV-082"],
        },
      },
      {
        id: "act05-s02",
        actId: "act-05",
        sceneTitle: "Scene 5.2 · The Five-Step KYB Dossier",
        title: "Merchant Self-Service 5-Step KYB Onboarding Wizard",
        narrative:
          "After verifying email and enrolling MFA, Tariq enters `/portal/onboarding` to file Al-Noor Tech's business profile, beneficial ownership structure, commercial registry documents, and Libyan settlement bank details—exposing BUG-06 on Step 4 before submitting, withdrawing, and re-submitting a clean application.",
        portal: "merchant-front",
        routePath: "/portal/onboarding",
        persona: "Merchant Founder (Al-Noor Tech)",
        requiredAuthorities: ["MERCHANT_ONBOARDING_SELF"],
        estimatedMinutes: 18,
        learning: {
          whyItExists:
            "Libyan PSP regulations require complete KYB dossiers—legal identity, 25%+ UBO disclosure, magic-byte verified documents, and payout IBAN—before activating live settlement.",
          underTheHood:
            "`core-rs` stores the draft `join_requests` row, validates UBO ownership totals (`<= 100%`), sniffs raw file magic bytes (rejecting renamed executables or >10 MiB payloads), stages encrypted blobs in the shared pgos1 object store (`storage_objects`), and triggers `KybScanWorker` asynchronously.",
          keyInvariants: [
            "MFA enrollment is enforced before KYB submission can proceed.",
            "Sum of beneficial owner percentages can never exceed 100%.",
            "KYB uploads enforce magic-byte verification (PDF/PNG/JPEG only) and a hard 10 MiB cap regardless of file extension or MIME header.",
            "Draft withdrawal cleanly transitions status and preserves an immutable audit record.",
          ],
          guideRefs: ["book-9-chapter-9.1", "book-9-chapter-9.2"],
          academyRefs: ["m4", "lab-kyb-desk"],
          watchOutFor: [
            "BUG-06: On Step 4 (Bank Details), verify whether the Save button is missing and whether `saveProfile` omits payout bank fields when saving.",
            "Do not test with real personal IDs; use synthetic PDF/PNG fixtures.",
          ],
        },
        checks: [
          {
            id: "act05-s02-c01",
            kind: "INVARIANT",
            label: "MFA gate blocks onboarding submission until 2FA is active",
            detail:
              "Open `/portal/onboarding` with a newly registered user who has not enabled MFA yet, then enroll TOTP MFA and reload.",
            expectedOutcome:
              "Wizard presents the MFA requirement banner/gate until MFA is verified, then unlocks all 5 steps.",
          },
          {
            id: "act05-s02-c02",
            kind: "API",
            label: "Step 1 — Business Profile persistence (`GET/PUT /onboarding/join-request`)",
            detail:
              "Fill Al-Noor Tech LLC legal name, trade name, commercial registration number, MCC/industry, Tripoli address, and contact details; click Save and reload page.",
            expectedOutcome:
              "`PUT /onboarding/join-request` persists fields and `GET /onboarding/join-request` hydrates them identically after reload.",
          },
          {
            id: "act05-s02-c03",
            kind: "API",
            label: "Step 2 — Beneficial Owners CRUD & 100% cap (`POST/DELETE /onboarding/beneficial-owners`)",
            detail:
              "Add Tariq (60%) and Salma (40%), attempt to add a third owner (10%) to trigger >100% rejection, then test deleting and re-adding Salma.",
            expectedOutcome:
              "Total ownership indicator accurately sums to 100%; >100% addition is rejected server-side; delete removes row cleanly.",
          },
          {
            id: "act05-s02-c04",
            kind: "API",
            label: "Step 3 — KYB Document upload across 9 doc types, magic-byte & 10 MiB guards",
            detail:
              "Upload valid PDF/PNG/JPEG files across required types (`COMMERCIAL_REGISTRY`, `TAX_CERTIFICATE`, `ID_CARD`, etc.), then test uploading a `.pdf`-renamed text file and an >10 MiB file (`POST /onboarding/kyb-documents`).",
            expectedOutcome:
              "Valid files upload with `PENDING_SCAN` status; spoofed magic bytes and >10 MiB payloads are rejected with 400/413.",
          },
          {
            id: "act05-s02-c05",
            kind: "UI_BUTTON",
            label: "Step 4 — Bank Details & BUG-06 reproduction check",
            detail:
              "Fill Bank Name, Account Holder, and Libyan IBAN on Step 4. Inspect whether a dedicated Save button exists and inspect the `PUT /onboarding/join-request` payload from `saveProfile`.",
            expectedOutcome:
              "Explicitly records BUG-06 status: reproduces missing Step 4 Save button and omitted payout fields in `saveProfile` (or verifies fix if patched).",
          },
          {
            id: "act05-s02-c06",
            kind: "UI_BUTTON",
            label: "Step 5 — Submit Application (`POST /onboarding/submit`) & Withdraw (`POST /onboarding/join-request/withdraw`)",
            detail:
              "Complete checklist summary on Step 5, click Submit Application, verify status moves to `SUBMITTED`, then test Withdraw and re-submit.",
            expectedOutcome:
              "Submit locks editable draft fields and puts request in admin queue; Withdraw returns request to withdrawn/re-editable flow with audit trail.",
          },
          {
            id: "act05-s02-c07",
            kind: "UI_BUTTON",
            label: "KYB re-verification replacement upload flow",
            detail:
              "When an admin requests a replacement document (or revalidation), return to `/portal/onboarding` and upload the replacement artifact.",
            expectedOutcome:
              "Replacement links to the prior document chain, resets scan status to `PENDING_SCAN`, and notifies reviewers without deleting historical blobs.",
          },
          {
            id: "act05-s02-c08",
            kind: "PARITY",
            label: "Rust onboarding routes & pgos1 object-storage staging contract conformance",
            detail:
              "Verify `GET/PUT /onboarding/join-request`, beneficial owners, and KYB uploads behave identically on Rust `core-rs` (`DEV-090`).",
            expectedOutcome:
              "Both stacks stage encrypted blobs via the object store, enforce magic bytes/size caps, and return matching JSON shapes.",
          },
        ],
        apis: [
          "GET /api/v1/merchant/onboarding/join-request",
          "PUT /api/v1/merchant/onboarding/join-request",
          "POST /api/v1/merchant/onboarding/beneficial-owners",
          "DELETE /api/v1/merchant/onboarding/beneficial-owners/:id",
          "POST /api/v1/merchant/onboarding/kyb-documents",
          "POST /api/v1/merchant/onboarding/submit",
          "POST /api/v1/merchant/onboarding/join-request/withdraw",
        ],
        workers: ["KybScanWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["pg-reset-onboarding"],
        rustParity: {
          status: "EXACT",
          note: "Onboarding endpoints and pgos1 object-storage staging conform to the documented contract; Rust reads bytes strictly via `storage_object_id` / `storage_key` (DEV-090).",
          deviationIds: ["DEV-090"],
        },
        knownBugIds: ["BUG-06"],
      },
      {
        id: "act05-s03",
        actId: "act-05",
        sceneTitle: "Scene 5.3 · Screening & Four-Eyes Activation",
        title: "Admin-Assisted Onboarding & Join Request Four-Eyes Review",
        narrative:
          "On the Admin Back Office LAN, Operations also tests white-glove admin-assisted onboarding for a partner branch, then reviews Al-Noor Tech's submitted join request: running sanctions screening, editing profile/UBOs/KYB docs, pausing the SLA with Request Information, and executing four-eyes Approve/Reject via safeguard cards.",
        portal: "admin-front",
        routePath: "/join-requests",
        persona: "Admin Operations Maker (OPERATOR) + Admin Checker (SUPER_ADMIN)",
        requiredAuthorities: [
          "JOIN_REQUEST_READ",
          "JOIN_REQUEST_REVIEW",
          "JOIN_REQUEST_APPROVE",
          "APPROVAL_DECIDE",
        ],
        estimatedMinutes: 20,
        learning: {
          whyItExists:
            "Activating a merchant grants access to Libya's payment rails and ledger wallets. No single operator may onboard and activate a merchant alone; screening, KYB review, and four-eyes governance prevent collusion and synthetic-merchant fraud.",
          underTheHood:
            "Admin-assisted creation returns a one-time hashed invitation token (never retrievable again). Approving or rejecting a join request creates a `202` `ApprovalRequest` (`subjectType=JOIN_REQUEST`) whose execution atomically provisions the `Merchant`, default `Wallet`, `Application`, and primary merchant user.",
          keyInvariants: [
            "Maker ≠ Checker is enforced server-side in `core-rs` for both Approve and Reject proposals.",
            "Admin-assisted invitation token is shown exactly once in the creation modal and stored only as a cryptographic hash.",
            "`Request information` pauses the review SLA timer until the merchant responds.",
            "`JoinRequestExpiryWorker` automatically expires abandoned drafts (30 days) and overdue SLA windows.",
          ],
          guideRefs: ["book-2-chapter-2.2", "book-9-chapter-9.1", "book-9-chapter-9.2"],
          academyRefs: ["m3", "m4", "lab-approval-desk"],
          watchOutFor: [
            "Confirm inline checker Approve/Reject banner hides or rejects self-approval when logged in as the Maker.",
            "Verify `sg-approve-join-request` and `sg-reject-join-request` require a substantive reason before enabling submission.",
          ],
        },
        checks: [
          {
            id: "act05-s03-c01",
            kind: "DIALOG",
            label: "Admin-assisted onboarding (`/join-requests/new`) & one-time invitation token modal",
            detail:
              "Create a new merchant invite via `/join-requests/new` (`POST /join-requests/admin-assisted`) and inspect the one-time invitation token modal; reload and confirm token cannot be re-viewed.",
            expectedOutcome:
              "Join request is created, one-time token displays with copy button, and subsequent GET responses never expose plaintext token.",
          },
          {
            id: "act05-s03-c02",
            kind: "ROUTE",
            label: "Join Requests queue filters & detail workspace (`/join-requests`, `/join-requests/:id`)",
            detail:
              "Filter `/join-requests` by status/assignee/search, open Al-Noor Tech's detail view, and click `Assign to me`.",
            expectedOutcome:
              "Queue updates accurately and `Assign to me` binds current operator as reviewer with audit log entry.",
          },
          {
            id: "act05-s03-c03",
            kind: "UI_BUTTON",
            label: "Edit Profile, Screening card & `Retry screening` action",
            detail:
              "Edit a business profile field inside `/join-requests/:id`, inspect the Screening card (entity + UBO hits), and click `Retry screening`.",
            expectedOutcome:
              "Profile edit saves with before/after audit diff; `Retry screening` re-executes sanctions/PEP screening and refreshes match summary.",
          },
          {
            id: "act05-s03-c04",
            kind: "UI_BUTTON",
            label: "Admin-side UBO CRUD & KYB upload/preview/review/delete",
            detail:
              "Add/edit/remove a UBO on the join request, upload an admin-supplied KYB doc, preview it inline, accept/reject a doc, and test deleting an unapproved draft doc.",
            expectedOutcome:
              "All UBO and KYB operations update checklist completion live and preserve ownership/magic-byte invariants.",
          },
          {
            id: "act05-s03-c05",
            kind: "UI_BUTTON",
            label: "Onboarding Checklist & `Request information` (SLA pause)",
            detail:
              "Inspect the 7-point Onboarding Checklist, then trigger `Request information` with a message to Tariq.",
            expectedOutcome:
              "Status transitions to `INFO_REQUESTED`, SLA clock pauses, and merchant receives an email/in-app notice.",
          },
          {
            id: "act05-s03-c06",
            kind: "DIALOG",
            label: "Maker `Reject` proposal (`sg-reject-join-request`) → 202 `JOIN_REQUEST`",
            detail:
              "On a test draft request, click Reject, review safeguard card `sg-reject-join-request`, supply reason, and submit.",
            expectedOutcome:
              "Core returns `202` creating a pending `JOIN_REQUEST` approval proposal; status does not finalize until checker acts.",
          },
          {
            id: "act05-s03-c07",
            kind: "DIALOG",
            label: "Maker `Approve` proposal (`sg-approve-join-request`) & inline Checker banner",
            detail:
              "Propose approval of Al-Noor Tech via `sg-approve-join-request` (Maker), confirm Maker cannot self-approve, then switch to Checker and approve via the inline Checker Approve/Reject banner.",
            expectedOutcome:
              "Self-approval is blocked with 403; Checker approval executes provisioning atomically, creating active Al-Noor Tech merchant, default LYD wallet, and primary application.",
          },
          {
            id: "act05-s03-c08",
            kind: "WORKER",
            label: "`JoinRequestExpiryWorker` 30-day draft & SLA expiry enforcement",
            detail:
              "Verify `JoinRequestExpiryWorker` configuration/tick expires stale drafts (>30d) and breaches overdue SLA requests without touching approved/active merchants.",
            expectedOutcome:
              "Expired requests transition cleanly to `EXPIRED` with audit and notice emission; active merchants remain untouched.",
          },
          {
            id: "act05-s03-c09",
            kind: "PARITY",
            label: "Rust `pg-gov-exec` join-request execution & expiry-worker contract conformance",
            detail:
              "Verify `JoinRequestExpiryWorker` (IANA timezone-aware) and the `pg-gov-exec::commerce` join-request approval handler.",
            expectedOutcome:
              "`core-rs` provisions exactly the documented merchant/wallet/application rows on checker approval.",
          },
        ],
        apis: [
          "POST /api/v1/admin/join-requests/admin-assisted",
          "GET /api/v1/admin/join-requests",
          "GET /api/v1/admin/join-requests/:id",
          "PUT /api/v1/admin/join-requests/:id",
          "POST /api/v1/admin/join-requests/:id/assign",
          "POST /api/v1/admin/join-requests/:id/request-info",
          "POST /api/v1/admin/join-requests/:id/retry-screening",
          "POST /api/v1/admin/join-requests/:id/approve",
          "POST /api/v1/admin/join-requests/:id/reject",
          "POST /api/v1/admin/approvals/:id/approve",
          "POST /api/v1/admin/approvals/:id/reject",
        ],
        workers: ["JoinRequestExpiryWorker", "OutboxNotificationWorker"],
        transcripts: [],
        safeguardCards: ["sg-approve-join-request", "sg-reject-join-request"],
        dataActionIds: ["pg-reset-onboarding", "cli-dev-users"],
        rustParity: {
          status: "EXACT",
          note: "Join-request review, four-eyes provisioning, `JoinRequestExpiryWorker` and `JOIN_REQUEST` execution are native in `core-rs`.",
        },
      },
      {
        id: "act05-s04",
        actId: "act-05",
        sceneTitle: "Scene 5.4 · The Malware Gate & KYB Forensics",
        title: "Global KYB Document Queue, EICAR AV Quarantine & Expiry Automation",
        narrative:
          "Before leaving onboarding, Compliance audits the global `/kyb` forensics queue—testing all 12 filters, duplicate SHA-256 document detection across merchants, inline blob previews, an EICAR antivirus quarantine drill, and automated 30-day/7-day expiry and grace-period suspension.",
        portal: "admin-front",
        routePath: "/kyb",
        persona: "KYB / Compliance Reviewer (COMPLIANCE)",
        requiredAuthorities: ["KYB_READ", "KYB_REVIEW", "OPERATOR_CASE_READ"],
        estimatedMinutes: 19,
        learning: {
          whyItExists:
            "Fraud rings reuse forged commercial registries across shell merchants and attempt to smuggle malware inside PDF uploads. Global KYB forensics catches duplicate hashes, quarantines infected artifacts fail-closed, and enforces ongoing document freshness.",
          underTheHood:
            "`KybScanWorker` pulls staged bytes from `storage_objects` (pgos1 encrypted), scans via ClamAV (or fail-closed scanner), and on EICAR detection quarantines the blob, marks the KYB document `REJECTED`, opens a P1 operator case `kyb-infected:<id>`, and sends a neutral merchant notice. `KybExpiryWorker` tracks `expiresAt` to send 30d/7d warnings and suspend merchants (`KYB_EXPIRED`) after grace expiry.",
          keyInvariants: [
            "Antivirus scanning is strictly fail-closed: un-scanned or infected documents can never be previewed as clean or accepted.",
            "Infected upload triggers P1 operator case `kyb-infected:<id>` and sends a neutral merchant notice (never revealing AV signature names or internal scanner details).",
            "Duplicate SHA-256 hash matches surface cross-merchant document reuse immediately in `/kyb/:id`.",
            "Expired mandatory KYB documents past grace period automatically suspend merchant intake with reason `KYB_EXPIRED`.",
          ],
          guideRefs: ["book-9-chapter-9.3", "book-12-chapter-12.2"],
          academyRefs: ["m4", "lab-kyb-desk"],
          watchOutFor: [
            "Confirm `KybDocumentPreview` fetches authenticated blob streams and does not render quarantined/infected files.",
            "Check that periodic revalidation creates a fresh replacement workflow without deleting the previously verified historical document.",
          ],
        },
        checks: [
          {
            id: "act05-s04-c01",
            kind: "ROUTE",
            label: "Global KYB queue (`/kyb`) with all 12 filters",
            detail:
              "Exercise all 12 filter controls on `/kyb` (status, scan verdict, doc type, owner vs entity, merchant, join request, expiry window, duplicate hash flag, revalidation status, uploaded date range, reviewer, search query).",
            expectedOutcome:
              "Every filter narrows results cleanly with server-side pagination and accurate badge counts.",
          },
          {
            id: "act05-s04-c02",
            kind: "DIALOG",
            label: "`KybDocumentPreview` secure blob viewer on `/kyb/:id`",
            detail:
              "Open a clean PDF and image document in `/kyb/:id` and inspect `KybDocumentPreview` zoom/page/download controls.",
            expectedOutcome:
              "Decrypted blob streams via authenticated endpoint with strict `Content-Disposition`/`X-Content-Type-Options: nosniff` headers.",
          },
          {
            id: "act05-s04-c03",
            kind: "DIALOG",
            label: "`KybReviewDialog` Accept and Reject decisions",
            detail:
              "Open `KybReviewDialog`, enter expiry date and reviewer notes, and test both Accept and Reject (with mandatory rejection reason).",
            expectedOutcome:
              "Decision updates document status, timestamps `reviewedAt`, writes `audit_log`, and updates merchant/join-request readiness.",
          },
          {
            id: "act05-s04-c04",
            kind: "INVARIANT",
            label: "Duplicate SHA-256 hash matches panel",
            detail:
              "Upload the exact same PDF fixture to a second join request/merchant and inspect the Duplicate SHA-256 hash matches panel on `/kyb/:id`.",
            expectedOutcome:
              "Both documents link to each other by identical SHA-256 digest so reviewers immediately spot reused paperwork.",
          },
          {
            id: "act05-s04-c05",
            kind: "DIALOG",
            label: "`KybActionDialog` — Request Replacement & Request Revalidation",
            detail:
              "Trigger both `Request Replacement` and `Request Revalidation` from `KybActionDialog` with a due date and merchant instructions.",
            expectedOutcome:
              "Creates revalidation/replacement obligation visible in `/portal/onboarding` and emits bilingual merchant notice.",
          },
          {
            id: "act05-s04-c06",
            kind: "WORKER",
            label: "`KybScanWorker` fail-closed EICAR quarantine drill",
            detail:
              "Upload a file containing the standard EICAR antivirus test string and allow `KybScanWorker` to scan it.",
            expectedOutcome:
              "Blob is quarantined in `storage_objects`, KYB document becomes `REJECTED`, P1 operator case `kyb-infected:<id>` opens automatically, and merchant receives only a neutral upload-rejected notice.",
          },
          {
            id: "act05-s04-c07",
            kind: "WORKER",
            label: "`KybExpiryWorker` 30d/7d notices, `KYB_EXPIRED` grace suspension & periodic revalidations",
            detail:
              "Verify `KybExpiryWorker` emits 30-day and 7-day warning notices, suspends merchants with reason `KYB_EXPIRED` once grace elapses, and schedules periodic revalidations.",
            expectedOutcome:
              "Notices deduplicate per milestone, overdue merchants suspend cleanly (blocking live checkout intake), and periodic revalidation tasks appear in queue.",
          },
          {
            id: "act05-s04-c08",
            kind: "PARITY",
            label: "Rust `ObjectStorageKybContentSource` & AV quarantine contract conformance (`DEV-090`)",
            detail:
              "Verify Rust `KybScanWorker` reads pgos1 blobs via `pg_objstore`, enforces fail-closed quarantine on EICAR, and rejects rows missing `storage_object_id`/`storage_key`.",
            expectedOutcome:
              "Identical scan verdict, quarantine state, P1 case key `kyb-infected:<id>`, and neutral merchant notice.",
          },
        ],
        apis: [
          "GET /api/v1/admin/kyb",
          "GET /api/v1/admin/kyb/:id",
          "GET /api/v1/admin/kyb/:id/content",
          "POST /api/v1/admin/kyb/:id/review",
          "POST /api/v1/admin/kyb/:id/request-replacement",
          "POST /api/v1/admin/kyb/:id/request-revalidation",
        ],
        workers: ["KybScanWorker", "KybExpiryWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["pg-reset-onboarding", "cli-seed-case-showcase"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Rust `KybScanWorker` decrypts via `pg_objstore` (`DEV-090`) rather than the dropped legacy `content_ciphertext` column; observable quarantine, P1 case `kyb-infected:<id>`, and neutral notice conform to the documented contract.",
          deviationIds: ["DEV-090"],
        },
      },
    ],
  },

  // ===========================================================================
  // ACT 6 — WIRING MERCHANT COMMERCE: WALLETS, APPS, TOKENS, WEBHOOKS, SANDBOX & ADMIN 360
  // ===========================================================================
  {
    id: "act-06",
    number: 6,
    title: "Wiring Merchant Commerce — Wallets, Apps, Tokens, Webhooks, POS & Admin 360",
    subtitle: "Configuring Al-Noor Tech across Live Portal, External API, 11-page Sandbox Studio, 14-route Mirror, and Admin 360 oversight",
    chapterTag: "ACT 06 · COMMERCE & SANDBOX",
    storyPrologue:
      "With Al-Noor Tech LLC activated, Tariq and his lead engineer Rami wire up the storefront: configuring wallets and applications, vaulting direct gateway credentials, inviting cashiers with scoped permissions, minting `pg_live_` and `pg_test_` API tokens, subscribing to Standard Webhooks, rehearsing everything inside Sandbox Studio, and verifying that Admin Operations can see—and freeze—every moving piece from Merchant 360.",
    storyEpilogue:
      "Al-Noor Tech's commerce plumbing is wired across both LIVE and SANDBOX planes with strict token-prefix routing, HMAC-signed outbound webhooks, closed authority sets, and verified admin kill switches. Known merchant-front regressions (BUG-01, BUG-02, BUG-03, BUG-05) are explicitly catalogued during execution.",
    personas: [
      "Merchant Admin (Al-Noor Tech)",
      "Merchant Developer (Rami)",
      "Admin Operations Maker (OPERATOR)",
      "Admin Operations Checker (SUPER_ADMIN)",
    ],
    estimatedMinutes: 85,
    steps: [
      {
        id: "act06-s01",
        actId: "act-06",
        sceneTitle: "Scene 6.1 · Live Merchant Control Room",
        title: "Merchant Live Portal — Dashboard, Wallets, Applications, Credentials & Team",
        narrative:
          "Tariq logs into the activated Merchant Portal to inspect KPIs, check wallet balances and statements, configure Al-Noor Tech's webstore application, vault a `MERCHANT_DIRECT` credential set, and invite a cashier scoped strictly to one application—while verifying BUG-01 and BUG-03.",
        portal: "merchant-front",
        routePath: "/portal/dashboard",
        persona: "Merchant Admin (Al-Noor Tech)",
        requiredAuthorities: [
          "MERCHANT_WALLET_READ",
          "MERCHANT_APP_MANAGE",
          "MERCHANT_CREDENTIAL_MANAGE",
          "MERCHANT_TEAM_MANAGE",
        ],
        estimatedMinutes: 20,
        learning: {
          whyItExists:
            "Merchants need daily operational self-service—balances, statements, apps, credentials, and cashier access—while high-risk changes (like payout/commission-affecting app edits) still route through platform governance.",
          underTheHood:
            "Dashboard KPIs aggregate read models by period; wallets expose live shard sums and immutable statements; application edits split into immediate descriptive fields vs `202` sensitive `APPLICATION` proposals; `MERCHANT_DIRECT` credentials encrypt via `core-rs`'s KMS/Vault envelope; team roles enforce a closed authority catalogue (no wildcards `*`).",
          keyInvariants: [
            "Sensitive application changes return `202` and require admin maker-checker approval before taking effect.",
            "`MERCHANT_DIRECT` Vault secrets are write-only—read endpoints return masked metadata only, never plaintext ciphertext or keys.",
            "Team invites enforce closed authority sets (`MERCHANT_ADMIN`, `STAFF`, `CASHIER`) and explicitly reject wildcard `*`.",
            "Application-scoped team users (`appScopeIds`) cannot access links, POS, or payments outside their assigned applications.",
          ],
          guideRefs: ["book-2-chapter-2.1", "book-3-chapter-3.1", "book-9-chapter-9.4"],
          academyRefs: ["m2", "m4"],
          watchOutFor: [
            "BUG-03: On `/portal/dashboard`, test `period=today` vs `last_7d|30d|90d` to observe/verify the period query bug.",
            "BUG-01: On `/portal/wallets`, watch network requests for unmounted `/options/applications` returning 404.",
          ],
        },
        checks: [
          {
            id: "act06-s01-c01",
            kind: "API",
            label: "Dashboard period selector & BUG-03 check (`/portal/dashboard`)",
            detail:
              "Switch dashboard timeframe across `today`, `last_7d`, `last_30d`, and `last_90d` and inspect the backend KPI request/response.",
            expectedOutcome:
              "Documents BUG-03 behavior on `period=today` vs `last_7d|30d|90d` (whether `today` errors/mismatches or returns valid day totals).",
          },
          {
            id: "act06-s01-c02",
            kind: "API",
            label: "Wallets list, `/options/applications` BUG-01 check, Statements & Refresh live balance",
            detail:
              "Open `/portal/wallets`, inspect browser network panel for `/options/applications` (BUG-01 404 check), open Statements tab, and click `Refresh live balance`.",
            expectedOutcome:
              "Records BUG-01 404 status if present; Statements list renders accurately and `Refresh live balance` queries live shard totals.",
          },
          {
            id: "act06-s01-c03",
            kind: "UI_BUTTON",
            label: "Applications — Descriptive Edit (immediate) vs Sensitive Edit (`202` `APPLICATION` proposal)",
            detail:
              "On `/portal/applications`, first update a descriptive field (display name/support email), then propose a sensitive change (callback domain/allowed rails/fee mode).",
            expectedOutcome:
              "Descriptive edit commits immediately with 200; sensitive edit returns `202` and surfaces a Pending Approval badge.",
          },
          {
            id: "act06-s01-c04",
            kind: "DIALOG",
            label: "`MERCHANT_DIRECT` Vault credentials creation & write-only redaction (`/portal/credentials`)",
            detail:
              "Create a `MERCHANT_DIRECT` gateway credential set with API key/secret, save, and reload `/portal/credentials`.",
            expectedOutcome:
              "Secret fields encrypt into Vault, UI shows masked key version/fingerprint only, and neither DOM nor network response leaks plaintext.",
          },
          {
            id: "act06-s01-c05",
            kind: "UI_BUTTON",
            label: "Team roles (`MERCHANT_ADMIN`, `STAFF`, `CASHIER`) & `appScopeIds` scoping (`/portal/team`)",
            detail:
              "Invite a `STAFF` user and a `CASHIER` user restricted via `appScopeIds` to a single application; sign in as the cashier and confirm scope isolation.",
            expectedOutcome:
              "Cashier sees only their scoped application's POS/links and receives 403 when requesting another app's resources.",
          },
          {
            id: "act06-s01-c06",
            kind: "INVARIANT",
            label: "Closed authority catalogue rejects wildcard `*`",
            detail:
              "Attempt via API to create/update a team member with `authorities: [\"*\"]` or an unknown authority code.",
            expectedOutcome:
              "Server rejects with `400` validation error; no wildcard or unregistered authority can ever be persisted.",
          },
          {
            id: "act06-s01-c07",
            kind: "PARITY",
            label: "Rust malformed-ID typed 404/400 & commerce read contract conformance (`DEV-076`)",
            detail:
              "Request `/wallets/not-a-uuid` and `/applications/not-a-uuid` against `core-rs`.",
            expectedOutcome:
              "Rust returns typed 404/400 instead of an untyped 500 (`DEV-076`); valid IDs conform to the documented response shape exactly.",
          },
        ],
        apis: [
          "GET /api/v1/merchant/dashboard?period=today|last_7d|last_30d|last_90d",
          "GET /api/v1/merchant/wallets",
          "GET /api/v1/merchant/wallets/:id/statements",
          "POST /api/v1/merchant/wallets/:id/refresh-balance",
          "GET/PUT /api/v1/merchant/applications/:id",
          "GET/POST /api/v1/merchant/credentials",
          "GET/POST/PUT /api/v1/merchant/team",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-db-seed", "cli-dev-users"],
        rustParity: {
          status: "EXACT",
          note: "Live portal commerce endpoints conform to the documented contract. Rust rejects malformed UUID path params with typed 404/400 instead of an untyped 500 (DEV-076).",
          deviationIds: ["DEV-076"],
        },
        knownBugIds: ["BUG-01", "BUG-03"],
      },
      {
        id: "act06-s02",
        actId: "act-06",
        sceneTitle: "Scene 6.2 · API Tokens, Webhooks & External S2S",
        title: "Merchant Developer API Tokens, Outbound Webhooks & External Server-to-Server API",
        narrative:
          "Rami integrates Al-Noor Tech's backend server: minting one-time `pg_live_` and `pg_test_` API tokens with IP CIDR allowlists, configuring Standard Webhooks endpoints with `whsec_` secrets, verifying HMAC `v1,<hmac>` signatures on test deliveries, and calling the External S2S API to prove token-prefix plane routing and scope enforcement.",
        portal: "merchant-front",
        routePath: "/portal/developers/tokens",
        persona: "Merchant Developer (Rami)",
        requiredAuthorities: ["MERCHANT_API_TOKEN_MANAGE", "MERCHANT_WEBHOOK_MANAGE"],
        estimatedMinutes: 22,
        learning: {
          whyItExists:
            "Server-to-server commerce relies on revocable, least-privilege API keys, IP allowlists, and cryptographically signed outbound webhooks so merchants never rely on insecure browser callbacks.",
          underTheHood:
            "`pg_live_` tokens route strictly to the LIVE plane and `pg_test_` tokens route strictly to the SANDBOX plane—preventing accidental production charges from staging servers. Outbound webhooks follow the Standard Webhooks specification (`webhook-id`, `webhook-timestamp`, `webhook-signature: v1,<base64-hmac>`).",
          keyInvariants: [
            "API token plaintext (`pg_live_` / `pg_test_`) and webhook signing secret (`whsec_`) are shown exactly once at creation/rotation.",
            "Token prefix deterministically enforces execution plane (`pg_live_` → LIVE, `pg_test_` → SANDBOX).",
            "Calling an external endpoint without the required scope returns `403 API_TOKEN_SCOPE_VIOLATION`.",
            "IP CIDR allowlists (`PUT /:id/ips`) reject requests originating outside permitted CIDRs when enabled.",
          ],
          guideRefs: ["book-4-chapter-4.2", "book-5-chapter-5.3"],
          academyRefs: ["m2", "m5"],
          watchOutFor: [
            "BUG-05: On `/portal/developers/tokens`, inspect whether the `ipWhitelistEnabled` toggle is missing from the UI and whether scope hints display dot-vs-colon mismatch.",
            "Verify secret rotation gracefully supports or transitions `whsec_` signing without breaking active redelivery diagnostics.",
          ],
        },
        checks: [
          {
            id: "act06-s02-c01",
            kind: "DIALOG",
            label: "Create `pg_live_` & `pg_test_` API tokens + BUG-05 toggle/scope-hint check",
            detail:
              "On `/portal/developers/tokens`, create both a `pg_live_` and `pg_test_` token. Inspect the modal for one-time secret display, check for missing `ipWhitelistEnabled` toggle, and inspect dot-vs-colon scope hints (BUG-05).",
            expectedOutcome:
              "Plaintext token displays once with copy button and never reappears after reload; BUG-05 UI gaps are explicitly recorded.",
          },
          {
            id: "act06-s02-c02",
            kind: "API",
            label: "IP CIDR allowlist (`PUT /:id/ips`) & Token Revoke",
            detail:
              "Configure an IPv4 CIDR allowlist via `PUT /developers/tokens/:id/ips`, test blocked vs allowed caller IP, then click `Revoke` and confirm subsequent API calls return 401.",
            expectedOutcome:
              "Disallowed IPs are rejected; revoked token immediately fails authentication on both edges and core.",
          },
          {
            id: "act06-s02-c03",
            kind: "DIALOG",
            label: "Outbound Webhook endpoint creation & one-time `whsec_` secret (`/portal/developers/webhooks`)",
            detail:
              "Click `Add Endpoint`, supply HTTPS URL and subscribed event topics, save, and capture the one-time `whsec_` signing secret.",
            expectedOutcome:
              "Endpoint registers cleanly, `whsec_` displays once, and SSRF-unsafe private/loopback URLs are rejected in live mode.",
          },
          {
            id: "act06-s02-c04",
            kind: "UI_BUTTON",
            label: "Rotate Secret, `Send Test Event`, Deliveries filter & Redeliver",
            detail:
              "Click `Rotate Secret`, trigger `Send Test Event`, filter the Deliveries log by status/event type, and click `Redeliver` on a failed/test delivery.",
            expectedOutcome:
              "Rotation issues a new `whsec_`, test delivery appears in Deliveries table with HTTP status and latency, and Redeliver queues a fresh attempt.",
          },
          {
            id: "act06-s02-c05",
            kind: "INVARIANT",
            label: "Standard Webhooks `v1,<hmac>` cryptographic signature verification",
            detail:
              "Compute `HMAC-SHA256(base64Decode(whsec_), \"${webhook-id}.${webhook-timestamp}.${rawBody}\")` on the received test webhook and compare against `webhook-signature`.",
            expectedOutcome:
              "Computed `v1,<base64>` matches the delivered header byte-for-byte.",
          },
          {
            id: "act06-s02-c06",
            kind: "API",
            label: "External S2S API links & payment lookup (`POST/GET /api/v1/external/links`, `cancel`, `payments/:ref`)",
            detail:
              "Call `POST /api/v1/external/links`, `GET /api/v1/external/links`, `POST /api/v1/external/links/:id/cancel`, and `GET /api/v1/external/payments/:reference` using both `pg_test_` and `pg_live_` tokens.",
            expectedOutcome:
              "Each token strictly creates/reads data in its own plane (`pg_test_` → `sbx_*` sandbox, `pg_live_` → `pl_*` live); cross-plane lookups return 404.",
          },
          {
            id: "act06-s02-c07",
            kind: "INVARIANT",
            label: "Scope enforcement returns `403 API_TOKEN_SCOPE_VIOLATION`",
            detail:
              "Mint a read-only token lacking write scope and attempt `POST /api/v1/external/links` or `cancel`.",
            expectedOutcome:
              "Request fails closed with HTTP `403` and error code `API_TOKEN_SCOPE_VIOLATION`.",
          },
          {
            id: "act06-s02-c08",
            kind: "PARITY",
            label: "Rust API-token prefix/hash & Standard Webhooks contract conformance (`DEV-015`)",
            detail:
              "Verify previously minted tokens still authenticate on `core-rs`, and webhook signatures verify against the documented Standard Webhooks scheme.",
            expectedOutcome:
              "Prefix, base64url encoding, SHA-256 hash verification, plane routing, and `v1,<hmac>` signatures are 100% interoperable.",
          },
        ],
        apis: [
          "GET/POST /api/v1/merchant/developers/tokens",
          "PUT /api/v1/merchant/developers/tokens/:id/ips",
          "POST /api/v1/merchant/developers/tokens/:id/revoke",
          "GET/POST /api/v1/merchant/developers/webhooks",
          "POST /api/v1/merchant/developers/webhooks/:id/rotate-secret",
          "POST /api/v1/merchant/developers/webhooks/:id/test",
          "GET /api/v1/merchant/developers/webhooks/:id/deliveries",
          "POST /api/v1/merchant/developers/webhooks/deliveries/:deliveryId/redeliver",
          "POST /api/v1/external/links",
          "GET /api/v1/external/links",
          "POST /api/v1/external/links/:id/cancel",
          "GET /api/v1/external/payments/:reference",
        ],
        workers: ["MerchantWebhookWorker", "OutboxRelayWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["pg-reset-webhooks-notifs", "pg-reset-links-pos"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Token prefix routing, CIDR checks, scopes, and Standard Webhooks `v1,<hmac>` conform exactly to the documented contract; Rust sources token randomness via CSPRNG UUIDv4 (DEV-015).",
          deviationIds: ["DEV-015"],
        },
        knownBugIds: ["BUG-05"],
      },
      {
        id: "act06-s03",
        actId: "act-06",
        sceneTitle: "Scene 6.3 · Sandbox Studio & Live Mirror",
        title: "Merchant Sandbox Studio (11 Pages) & Sandbox Live Mirror (14 Routes)",
        narrative:
          "Before touching real money, Rami spends an afternoon inside Sandbox Studio: seeding demo data and 20-payment history, manipulating sandbox wallet balances and cash-outs, simulating refunds and chargeback disputes won, inspecting test customer accounts, pinging sandbox tokens, and walking all 14 Sandbox Live Mirror routes—catching BUG-02 navigation prefix mismatches along the way.",
        portal: "merchant-front",
        routePath: "/portal/sandbox/overview",
        persona: "Merchant Developer (Rami)",
        requiredAuthorities: ["MERCHANT_SANDBOX_ACCESS"],
        estimatedMinutes: 23,
        learning: {
          whyItExists:
            "Merchants must be able to test happy paths, refunds, disputes, cash-outs, insufficient funds, and webhook consumers safely with zero risk of contaminating the LIVE ledger or touching real banks.",
          underTheHood:
            "Sandbox runs on an isolated `SANDBOX` execution plane (`core-rs` `:4005`) with its own database/schema boundary. Sandbox Studio exposes 11 developer workbench pages plus 14 Live Mirror routes (`/portal/sandbox/mirror/*`) so merchants preview live portal screens over sandbox data.",
          keyInvariants: [
            "Destructive sandbox reset requires typing the exact confirmation phrase `\"RESET\"`.",
            "Sandbox wallet mutations (Credit, Debit, Set Exact, Freeze, Simulate Cash-out) never touch LIVE ledger tables.",
            "Sandbox Live Mirror routes strictly route through sandbox headers/plane and never show LIVE merchant data.",
          ],
          guideRefs: ["book-1-chapter-1.2", "book-11-chapter-11.1"],
          academyRefs: ["m2", "m6"],
          watchOutFor: [
            "BUG-02: Click internal cross-links across Sandbox Studio and Mirror pages to catch missing `/portal` prefix links that lead to 404.",
            "Confirm `sbx-reset-merchant` clears only the active merchant's sandbox rows while `sbx-reset-global` resets the whole sandbox fixture.",
          ],
        },
        checks: [
          {
            id: "act06-s03-c01",
            kind: "UI_BUTTON",
            label: "Sandbox Overview — Seed Demo, Seed 20 History & Reset `\"RESET\"` guard",
            detail:
              "On `/portal/sandbox/overview`, trigger `Seed Demo`, then `Seed 20 History`, then open Reset modal—confirm mismatched phrase disables button and exact `\"RESET\"` clears sandbox state.",
            expectedOutcome:
              "Seed populates wallets/apps/links/payments immediately; Reset requires exact `\"RESET\"` confirmation and re-initializes clean sandbox.",
          },
          {
            id: "act06-s03-c02",
            kind: "DIALOG",
            label: "Sandbox Wallets (`/portal/sandbox/wallets` & `/:id`) mutations",
            detail:
              "Open a sandbox wallet detail page and run `Credit`, `Debit`, `Set Exact`, `Simulate Cash-out`, and `Freeze` / `Unfreeze`.",
            expectedOutcome:
              "Each operation updates sandbox balance and ledger journal history cleanly without affecting LIVE wallet balances.",
          },
          {
            id: "act06-s03-c03",
            kind: "ROUTE",
            label: "Sandbox Applications & Sandbox Links (`/portal/sandbox/applications`, `/portal/sandbox/links`)",
            detail:
              "Create/edit a sandbox application and create a sandbox payment link (`sbx_*`), verifying link preview and fee breakdown.",
            expectedOutcome:
              "Sandbox apps and `sbx_*` links persist strictly on the sandbox plane.",
          },
          {
            id: "act06-s03-c04",
            kind: "DIALOG",
            label: "Sandbox Payments (`/portal/sandbox/payments` & `/:id`) 6 tabs + Refund + Dispute + Resolve Won",
            detail:
              "Open a succeeded sandbox payment, inspect all 6 tabs (Summary, Timeline/Steps, Ledger, Webhooks, Refunds, Disputes), then execute `Refund`, `Simulate Dispute`, and `Resolve Won`.",
            expectedOutcome:
              "Refund and dispute lifecycle transitions post balanced sandbox ledger entries and emit outbound webhooks.",
          },
          {
            id: "act06-s03-c05",
            kind: "DIALOG",
            label: "Sandbox Test Accounts (`/portal/sandbox/accounts`) Inspect Drawer",
            detail:
              "Open `/portal/sandbox/accounts`, select seeded Fake Rails test payer accounts, and open the Inspect Drawer to view balance, daily limit, and movements.",
            expectedOutcome:
              "Inspect Drawer accurately displays account state (normal, low balance, daily limit, frozen) and recent movements.",
          },
          {
            id: "act06-s03-c06",
            kind: "UI_BUTTON",
            label: "Sandbox Tokens (`/portal/sandbox/tokens`) & `Test Ping` button",
            detail:
              "Create/select a `pg_test_` token on `/portal/sandbox/tokens` and click `Test Ping`.",
            expectedOutcome:
              "`Test Ping` returns HTTP 200 with confirmed `SANDBOX` plane echo and latency readout.",
          },
          {
            id: "act06-s03-c07",
            kind: "ROUTE",
            label: "All 11 Sandbox Studio pages & all 14 Sandbox Live Mirror routes (`/portal/sandbox/mirror/*`)",
            detail:
              "Walk every Sandbox Studio route (overview, wallets, wallet detail, applications, links, payments, payment detail, accounts, tokens, webhooks, settings/docs) and all 14 `/portal/sandbox/mirror/*` routes.",
            expectedOutcome:
              "Every route mounts with sandbox-scoped data and displays the clear Sandbox Mode banner.",
          },
          {
            id: "act06-s03-c08",
            kind: "LINK",
            label: "BUG-02 verification — missing `/portal` prefix navigation links",
            detail:
              "Click every inter-page CTA/breadcrumb/table link inside Sandbox Studio and Mirror views to check whether any link drops the `/portal` prefix.",
            expectedOutcome:
              "Explicitly records every broken relative/unprefixed link matching BUG-02 (or verifies all links resolve inside `/portal/sandbox/...`).",
          },
        ],
        apis: [
          "POST /api/v1/merchant/sandbox/seed-demo",
          "POST /api/v1/merchant/sandbox/seed-history",
          "POST /api/v1/merchant/sandbox/reset",
          "POST /api/v1/merchant/sandbox/wallets/:id/credit",
          "POST /api/v1/merchant/sandbox/wallets/:id/debit",
          "POST /api/v1/merchant/sandbox/wallets/:id/set-balance",
          "POST /api/v1/merchant/sandbox/wallets/:id/simulate-cashout",
          "POST /api/v1/merchant/sandbox/wallets/:id/freeze",
          "POST /api/v1/merchant/sandbox/payments/:id/refund",
          "POST /api/v1/merchant/sandbox/payments/:id/simulate-dispute",
          "POST /api/v1/merchant/sandbox/payments/:id/disputes/:disputeId/resolve-won",
          "POST /api/v1/merchant/sandbox/tokens/:id/ping",
        ],
        workers: ["OutboxRelayWorker", "MerchantWebhookWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: [
          "sbx-seed-demo",
          "sbx-seed-history",
          "sbx-reset-merchant",
          "sbx-reset-global",
        ],
        rustParity: {
          status: "EXACT",
          note: "Sandbox `core-rs` listens on `:4005` (DEV-025; the DEV-033 `:4015` coexistence port is retired) with the documented route and simulation contract.",
          deviationIds: ["DEV-025", "DEV-033"],
        },
        knownBugIds: ["BUG-02"],
      },
      {
        id: "act06-s04",
        actId: "act-06",
        sceneTitle: "Scene 6.4 · Admin 360 Oversight & Kill Switches",
        title: "Admin Commerce Oversight — Merchant 360, Wallets & Applications/Channels",
        narrative:
          "Switching to the Admin Back Office, Operations opens Al-Noor Tech in Merchant 360 to inspect all 8 tabs, test immediate descriptive edits vs four-eyes sensitive proposals, rehearse emergency wallet freeze vs 202 unfreeze, inspect ledger shards and `GlAccountDrawer`, and verify that blocking an application/link/POS terminal immediately halts payment intake.",
        portal: "admin-front",
        routePath: "/merchants",
        persona: "Admin Operations Maker (OPERATOR) + Admin Checker (SUPER_ADMIN)",
        requiredAuthorities: [
          "MERCHANT_READ",
          "MERCHANT_UPDATE",
          "MERCHANT_SUSPEND",
          "WALLET_READ",
          "WALLET_FREEZE",
          "APPLICATION_MANAGE",
          "APPROVAL_DECIDE",
        ],
        estimatedMinutes: 20,
        learning: {
          whyItExists:
            "Operations needs a single 360-degree view of every merchant's risk, wallets, channels, and pending governance changes—plus asymmetric emergency brakes that stop hemorrhage immediately while requiring four-eyes approval to re-open.",
          underTheHood:
            "The Asymmetry Rule (`EMERGENCY_RATIFICATION`) lets an authorized operator freeze a wallet or suspend a merchant immediately while routing unfreeze/reinstate and sensitive edits through `202` four-eyes approvals (`sg-edit-merchant-sensitive`, `sg-suspend-merchant`, `sg-reinstate-merchant`).",
          keyInvariants: [
            "Wallet Freeze executes immediately (`EMERGENCY_RATIFICATION`); Wallet Unfreeze returns `202` and requires a second human Checker.",
            "Blocking an Application, cancelling a Payment Link, or deactivating a POS Terminal immediately rejects new checkout attempts (`payment-intake blocking invariant`).",
            "Pending merchant change proposals can be withdrawn by the Maker before checker decision without mutating live merchant rows.",
            "Shard distribution sum on `/wallets/:id` equals the wallet's displayed total balance to 4 decimal places.",
          ],
          guideRefs: ["book-2-chapter-2.3", "book-8-chapter-8.1", "book-9-chapter-9.4"],
          academyRefs: ["m3", "m4", "m6"],
          watchOutFor: [
            "Verify the `Detail Changes` drawer shows exact before/after field diffs for sensitive proposals.",
            "Confirm `GlAccountDrawer` opens cleanly from `/wallets/:id` without clipping inside card containers.",
          ],
        },
        checks: [
          {
            id: "act06-s04-c01",
            kind: "ROUTE",
            label: "Merchant 360 (`/merchants`, `/merchants/:id`) — all 8 tabs",
            detail:
              "Search Al-Noor Tech on `/merchants`, open `/merchants/:id`, and inspect all 8 tabs (Overview, Wallets, Applications, Transactions, KYB & Owners, Risk/Velocity, Pending Changes, Audit).",
            expectedOutcome:
              "All 8 tabs load real data for Al-Noor Tech with consistent counts, currency formatting, and zero errors.",
          },
          {
            id: "act06-s04-c02",
            kind: "DIALOG",
            label: "Descriptive Edit vs Sensitive Propose (`sg-edit-merchant-sensitive`), Withdraw & Detail Changes drawer",
            detail:
              "Apply a descriptive edit (contact phone), then propose a sensitive edit (commission override or settlement IBAN) via `sg-edit-merchant-sensitive`, open the `Detail Changes` drawer to inspect diff, and test `Withdraw` from Pending Changes.",
            expectedOutcome:
              "Descriptive edit saves immediately; sensitive edit creates `202` proposal with accurate diff drawer; Withdraw cancels proposal cleanly.",
          },
          {
            id: "act06-s04-c03",
            kind: "DIALOG",
            label: "Suspend / Reinstate / Close merchant (`sg-suspend-merchant`, `sg-reinstate-merchant`)",
            detail:
              "Suspend a test merchant via `sg-suspend-merchant`, verify live checkout is blocked, then propose and four-eyes approve Reinstate via `sg-reinstate-merchant` (and test Close guard on non-zero wallet balance).",
            expectedOutcome:
              "Suspension halts intake immediately; Reinstate requires maker-checker approval; Close refuses merchants with non-zero balance or open disputes.",
          },
          {
            id: "act06-s04-c04",
            kind: "ROUTE",
            label: "Wallets & Wallet Detail (`/wallets`, `/wallets/:id`) — 4 tabs, Shard distribution & `GlAccountDrawer`",
            detail:
              "Open `/wallets/:id`, inspect all 4 tabs (Overview/Shards, Ledger Movements, Cash-outs, Holds/Adjustments), verify shard sum equals total balance, and open `GlAccountDrawer`.",
            expectedOutcome:
              "Shard balances sum identically to wallet total; `GlAccountDrawer` displays backing GL account metadata and recent journal lines.",
          },
          {
            id: "act06-s04-c05",
            kind: "UI_BUTTON",
            label: "Asymmetric Freeze (immediate) vs Unfreeze (`202` four-eyes)",
            detail:
              "Click `Freeze` on Al-Noor Tech's test wallet, confirm immediate frozen badge and `EMERGENCY_RATIFICATION` audit, then click `Unfreeze` and complete approval as Checker.",
            expectedOutcome:
              "Freeze takes effect immediately; Unfreeze returns `202` and lifts freeze only after Checker approval.",
          },
          {
            id: "act06-s04-c06",
            kind: "DIALOG",
            label: "Applications & Channels (`/applications`) — all 4 tabs",
            detail:
              "Inspect all 4 tabs on `/applications`: (1) Applications + Policy Modal, (2) API Tokens + Revoke, (3) Payment Links + Cancel, (4) POS Terminals + Block/Deactivate.",
            expectedOutcome:
              "Policy Modal updates application policies; Revoke, Cancel, and Block/Deactivate act cleanly with audit entries.",
          },
          {
            id: "act06-s04-c07",
            kind: "INVARIANT",
            label: "Payment-intake blocking invariant on blocked app / cancelled link / blocked POS",
            detail:
              "Attempt to initiate checkout against a cancelled payment link, a blocked application, and a deactivated POS terminal.",
            expectedOutcome:
              "Core refuses every attempt before reaching any external bank gateway with deterministic 403/409/410 codes.",
          },
          {
            id: "act06-s04-c08",
            kind: "PARITY",
            label: "Rust `pg-gov-exec::commerce` execution contract conformance",
            detail:
              "Confirm merchant sensitive edits, wallet unfreeze, and application/POS governance approvals execute natively on Rust `core-rs`.",
            expectedOutcome:
              "Same approval state machine, maker≠checker enforcement, and post-execution database mutations.",
          },
        ],
        apis: [
          "GET /api/v1/admin/merchants",
          "GET/PUT /api/v1/admin/merchants/:id",
          "POST /api/v1/admin/merchants/:id/suspend",
          "POST /api/v1/admin/merchants/:id/reinstate",
          "POST /api/v1/admin/merchants/:id/close",
          "POST /api/v1/admin/approvals/:id/withdraw",
          "GET /api/v1/admin/wallets",
          "GET /api/v1/admin/wallets/:id",
          "POST /api/v1/admin/wallets/:id/freeze",
          "POST /api/v1/admin/wallets/:id/unfreeze",
          "GET /api/v1/admin/applications",
          "PUT /api/v1/admin/applications/:id/policy",
          "POST /api/v1/admin/api-tokens/:id/revoke",
          "POST /api/v1/admin/payment-links/:id/cancel",
          "POST /api/v1/admin/pos-terminals/:id/block",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [
          "sg-edit-merchant-sensitive",
          "sg-suspend-merchant",
          "sg-reinstate-merchant",
        ],
        dataActionIds: ["cli-seed-synthetic-compact", "pg-reset-links-pos"],
        rustParity: {
          status: "EXACT",
          note: "All commerce governance subjects execute natively via `pg-gov-exec::commerce` per the documented governance subject registry.",
        },
      },
    ],
  },

  // ===========================================================================
  // ACT 7 — MONEY IN MOTION: ALL 9 COLLECTION MODES, CHECKOUT RENDERERS, POS SSE & INSPECTOR
  // ===========================================================================
  {
    id: "act-07",
    number: 7,
    title: "Money in Motion — All 9 Collection Modes, Checkout Renderers, POS SSE & Sandbox Inspector",
    subtitle: "Payment links, live POS SSE screens, zero-trust checkout guards, all 5 renderers across 9 Libyan payment modes, and the Sandbox Inspector",
    chapterTag: "ACT 07 · CHECKOUT & 9 MODES",
    storyPrologue:
      "Opening day arrives at Al-Noor Tech. At the Tripoli showroom, a cashier pairs a customer-facing POS display over live SSE while online shoppers click payment links across Libya. Every customer prefers a different payment method—Sadad, Edfali, Tlync, MyPay, Moamalat, MPGS, OnePay, MobiCash, LyPay, NeomPay, Yussor, and Sahara—exercising all 5 client-action renderers, zero-trust checkout guards, Arabic input normalization, and the Sandbox Checkout Inspector.",
    storyEpilogue:
      "Dinars are flowing safely across all 9 collection modes without a single card PAN or client-supplied amount ever being trusted by the gateway. The Sandbox Checkout Inspector verified edge conditions (insufficient funds, daily limits, frozen accounts, amount mismatch, tampered webhooks) while the live plane fence rejected inspector access on `pl_*` links with `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`.",
    personas: [
      "Merchant Cashier (CASHIER)",
      "Retail Payer (Checkout)",
      "Sandbox Integration Engineer (Rami)",
    ],
    estimatedMinutes: 95,
    steps: [
      {
        id: "act07-s01",
        actId: "act-07",
        sceneTitle: "Scene 7.1 · Links, QR & Live POS Screens",
        title: "Payment Links, QR Generation & Real-Time POS SSE Screens",
        narrative:
          "Al-Noor Tech creates both Live and Sandbox payment links—explicitly testing the BUG-04 live link schema mismatch—generates QR codes, inspects attempts, creates an in-store POS terminal, pairs `CASHIER` and `CUSTOMER` screens, and watches real-time payment updates stream over authenticated SSE with reconnect backoff.",
        portal: "merchant-front",
        routePath: "/portal/links",
        persona: "Merchant Cashier (CASHIER) & Merchant Admin",
        requiredAuthorities: ["MERCHANT_LINK_MANAGE", "MERCHANT_POS_MANAGE"],
        estimatedMinutes: 20,
        learning: {
          whyItExists:
            "Payment links and paired POS displays let Libyan merchants accept digital payments in store and over WhatsApp/Instagram without building custom checkout software.",
          underTheHood:
            "Each payment link enforces slot capacity (`maxUses`/`useCount`) in PostgreSQL so a single-use link cannot be double-paid concurrently. POS screens connect over an authenticated Server-Sent Events (SSE) stream via `merchant-edge` / `checkout-edge` with per-IP caps, 10-minute deadlines, and automatic client reconnect backoff.",
          keyInvariants: [
            "QR codes encode only the opaque public `/pay/:linkKey` URL—never internal UUIDs or amounts.",
            "POS screen pairing binds strictly to `CASHIER` or `CUSTOMER` role; customer screens never expose merchant admin controls.",
            "SSE streams authenticate before upgrading and recover cleanly after transient network drops.",
          ],
          guideRefs: ["book-1-chapter-1.1", "book-4-chapter-4.1"],
          academyRefs: ["m2", "m5"],
          watchOutFor: [
            "BUG-04: On live `/portal/links`, inspect the create/edit request payload for `title`/`maxUses`/`allowedRails` vs backend `useCount`/`redirectUrl`/`railWhitelist` mismatch.",
            "Test SSE reconnect backoff by briefly toggling browser offline/online on `/portal/pos/screen/:code`.",
          ],
        },
        checks: [
          {
            id: "act07-s01-c01",
            kind: "API",
            label: "Live Payment Links (`/portal/links`) & BUG-04 schema mismatch check",
            detail:
              "Create and inspect a live payment link (`pl_*`) on `/portal/links`, comparing UI form fields (`title`, `maxUses`, `allowedRails`) against the live API contract (`useCount`, `redirectUrl`, `railWhitelist`).",
            expectedOutcome:
              "Explicitly captures BUG-04 mismatch details (fields dropped/rejected or mismatched column display) or confirms fix if remediated.",
          },
          {
            id: "act07-s01-c02",
            kind: "DIALOG",
            label: "Sandbox Links (`/portal/sandbox/links`) — Create, Copy, QR Modal, Attempts Inspector & Cancel",
            detail:
              "Create a `sbx_*` payment link, copy URL, open the QR Modal and verify scan payload, open the Attempts Inspector drawer, and cancel a second link.",
            expectedOutcome:
              "QR modal renders crisp downloadable QR; Attempts Inspector lists live attempt statuses; cancelled link immediately refuses new checkout visits.",
          },
          {
            id: "act07-s01-c03",
            kind: "UI_BUTTON",
            label: "Create POS Terminal & pair `CASHIER` / `CUSTOMER` screens (`/portal/pos`)",
            detail:
              "On `/portal/pos`, create 'Tripoli Showroom Counter 1', generate pairing codes, and pair both a `CASHIER` screen and a `CUSTOMER` screen.",
            expectedOutcome:
              "Pairing codes bind each screen to its role; pairing code cannot be reused after expiry/consumption.",
          },
          {
            id: "act07-s01-c04",
            kind: "ROUTE",
            label: "Live authenticated SSE stream on `/portal/pos/screen/:code`",
            detail:
              "Keep `/portal/pos/screen/:code` open while initiating and completing a POS payment from the paired cashier view.",
            expectedOutcome:
              "Customer screen receives real-time QR/amount push and transitions immediately to Paid confirmation over SSE without page refresh.",
          },
          {
            id: "act07-s01-c05",
            kind: "INVARIANT",
            label: "POS SSE reconnect backoff & unauthenticated refusal",
            detail:
              "Verify unauthenticated/invalid-code SSE requests are rejected with 401/403, then disconnect network briefly on an active screen and observe reconnect backoff.",
            expectedOutcome:
              "Stream reconnects with bounded exponential backoff and resynchronizes current terminal state.",
          },
          {
            id: "act07-s01-c06",
            kind: "PARITY",
            label: "Rust edge SSE stream cap & 10-minute deadline contract conformance (`DEV-051`)",
            detail:
              "Verify SSE framing, heartbeat, per-IP stream cap, and 10-minute deadline on Rust edge (`DEV-051`).",
            expectedOutcome:
              "POS SSE updates arrive with identical event names and JSON payloads from `core-rs`, matching the documented SSE contract.",
          },
        ],
        apis: [
          "GET/POST /api/v1/merchant/links",
          "POST /api/v1/merchant/links/:id/cancel",
          "GET/POST /api/v1/merchant/sandbox/links",
          "GET/POST /api/v1/merchant/pos/terminals",
          "POST /api/v1/merchant/pos/terminals/:id/pair",
          "GET /api/v1/merchant/pos/screen/:code/events (SSE)",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["pg-reset-links-pos", "sbx-seed-demo"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Rust edge uses one shared reqwest pool (64 idle/host) instead of separate 64/128 SSE agents while preserving per-IP stream caps and the 10-minute SSE deadline (DEV-051).",
          deviationIds: ["DEV-051"],
        },
        knownBugIds: ["BUG-04"],
      },
      {
        id: "act07-s02",
        actId: "act-07",
        sceneTitle: "Scene 7.2 · Zero-Trust Checkout Guards & Visible Rails",
        title: "Hosted Checkout Zero-Trust Guards, Visible Rails & Fee Bearers",
        narrative:
          "A shopper opens Al-Noor Tech's hosted checkout page `/pay/:linkKey`. Before entering a single payment detail, we verify the ironclad checkout perimeter: rejecting client-supplied amounts (`400 AMOUNT_NOT_ACCEPTED`), rejecting raw card PANs (`400 PAN_NOT_ACCEPTED`), calculating exact fee-bearer breakdowns, evaluating the 9-predicate Visible Rails formula, normalizing Arabic-Indic digits and `09` Libyan mobile numbers, surviving page reload via `sessionStorage`, and checking BUG-08's 404 redirect loop.",
        portal: "checkout-front",
        routePath: "/pay/:linkKey",
        persona: "Retail Payer (Checkout)",
        requiredAuthorities: [],
        estimatedMinutes: 22,
        learning: {
          whyItExists:
            "The browser is untrusted territory. Zero-trust checkout guarantees that a tampered client cannot alter the price, smuggle raw PCI card numbers onto our servers, or invoke unhealthy/disabled payment rails.",
          underTheHood:
            "`checkout-edge` runs `assertNoMonetaryFields` and `panGuardMiddleware` (Luhn + PAN pattern detector) before proxying to `core-rs`. `VisibleRailsResolver` filters candidate routes through 9 deterministic predicates (merchant/app allowlist, rail/route status, health, currency, min/max amount, daily limits, credentials, canary/weight, and capability match).",
          keyInvariants: [
            "Any checkout payload containing monetary fields (`amount`, `fee`, `total`, `currency`) is rejected with `400 AMOUNT_NOT_ACCEPTED`.",
            "Any payload containing a raw card PAN (Luhn-valid 13–19 digits) is rejected with `400 PAN_NOT_ACCEPTED` and never logged.",
            "All 3 fee-bearer breakdowns (`MERCHANT_ABSORBS`, `PAYER_SURCHARGE`, `SPLIT`) are computed server-side using `Decimal`.",
            "Arabic-Indic digits (`٠١٢٣٤٥٦٧٨٩`) normalize to ASCII digits and Libyan mobile inputs normalize cleanly to `09XXXXXXXX`.",
          ],
          guideRefs: ["book-3-chapter-3.2", "book-4-chapter-4.1", "book-8-chapter-8.1"],
          academyRefs: ["m5", "m8", "lab-rails-visibility"],
          watchOutFor: [
            "DEV-019: On Rust, Visible-Rails status/health/canary filtering is exact, while ordering currently uses weight + route ID only (no `EFFECTIVE_COST` / `STRICT_PRIORITY` yet).",
            "BUG-08: Navigating to an unknown/404 checkout path may redirect into a `Dashboard` loop—explicitly test and record.",
          ],
        },
        checks: [
          {
            id: "act07-s02-c01",
            kind: "API",
            label: "Public checkout bootstrap (`GET /api/v1/pay/:linkKey`) & bilingual chrome",
            detail:
              "Open `/pay/:linkKey` in both English (LTR) and Arabic (RTL) and inspect `GET /api/v1/pay/:linkKey`.",
            expectedOutcome:
              "Returns merchant branding, server-authoritative amount, fee breakdown, and filtered visible rails; never exposes internal wallet/credential IDs.",
          },
          {
            id: "act07-s02-c02",
            kind: "INVARIANT",
            label: "`assertNoMonetaryFields` rejects client amount tampering (`400 AMOUNT_NOT_ACCEPTED`)",
            detail:
              "Send an initiate/confirm request to `checkout-edge` injecting `\"amount\": 0.01` or `\"fee\": 0` in the JSON body.",
            expectedOutcome:
              "Middleware rejects immediately with HTTP `400` and code `AMOUNT_NOT_ACCEPTED` before touching `core-rs`.",
          },
          {
            id: "act07-s02-c03",
            kind: "INVARIANT",
            label: "`panGuardMiddleware` rejects raw card numbers (`400 PAN_NOT_ACCEPTED`)",
            detail:
              "Submit a Luhn-valid 16-digit card PAN inside a checkout form field or JSON payload.",
            expectedOutcome:
              "Middleware rejects immediately with HTTP `400` and code `PAN_NOT_ACCEPTED`, and zero digits of the PAN appear in server logs.",
          },
          {
            id: "act07-s02-c04",
            kind: "UI_BUTTON",
            label: "Amount Breakdown across `MERCHANT_ABSORBS`, `PAYER_SURCHARGE`, and `SPLIT`",
            detail:
              "Open three links configured with each fee bearer mode and compare Subtotal, Service Fee, and Total Payable in Checkout.",
            expectedOutcome:
              "Under `MERCHANT_ABSORBS` payer sees zero surcharge; `PAYER_SURCHARGE` adds full fee; `SPLIT` reflects exact configured ratio to 2/3 dp.",
          },
          {
            id: "act07-s02-c05",
            kind: "INVARIANT",
            label: "Visible-Rails 9-predicate formula & Rust `DEV-019` ordering check",
            detail:
              "Verify rails disappear when route health is `CIRCUIT_OPEN`, amount is below min / above max, or rail is excluded from link whitelist; check ordering against the documented policy (`DEV-019`).",
            expectedOutcome:
              "All 9 filtering predicates match against the documented contract; note `DEV-019` if `EFFECTIVE_COST`/`STRICT_PRIORITY` ordering differs on Rust.",
          },
          {
            id: "act07-s02-c06",
            kind: "UI_BUTTON",
            label: "`PerRailInstructionsBanner` (14 bilingual rail guides)",
            detail:
              "Select each available rail in Checkout and toggle EN/AR to inspect `PerRailInstructionsBanner`.",
            expectedOutcome:
              "All 14 Libyan rail guides render clear bilingual step-by-step instructions tailored to the selected rail.",
          },
          {
            id: "act07-s02-c07",
            kind: "UI_BUTTON",
            label: "`RailFieldForm` Arabic-Indic digits & `09` Libyan phone normalization",
            detail:
              "Type Arabic-Indic digits `٠٩١٢٣٤٥٦٧٨` (and `+218912345678`) into phone/birth-year fields in `RailFieldForm`.",
            expectedOutcome:
              "Input normalizes cleanly to ASCII `0912345678` without rejecting Arabic keyboard users.",
          },
          {
            id: "act07-s02-c08",
            kind: "INVARIANT",
            label: "`sessionStorage` reload resume preserves in-flight attempt",
            detail:
              "Initiate an OTP/QR attempt, refresh the browser tab (F5), and verify Checkout resumes the existing `attemptToken` instead of creating a duplicate attempt.",
            expectedOutcome:
              "Checkout restores the active attempt phase seamlessly from `sessionStorage` and polls live state.",
          },
          {
            id: "act07-s02-c09",
            kind: "ROUTE",
            label: "BUG-08 check — invalid/404 checkout path `Dashboard` loop",
            detail:
              "Navigate to `/pay/nonexistent-link-404` and `/unknown-checkout-route` on `checkout-front`.",
            expectedOutcome:
              "Records BUG-08 behavior if router loops or redirects to a missing `Dashboard` route instead of a clean bilingual 404 screen.",
          },
        ],
        apis: [
          "GET /api/v1/pay/:linkKey",
          "POST /api/v1/pay/:linkKey/initiate",
          "POST /api/v1/pay/:linkKey/attempts/:attemptToken/confirm",
          "GET /api/v1/pay/:linkKey/attempts/:attemptToken/status",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["sbx-seed-demo", "cli-seed-fake-rails"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Zero-trust guards (`AMOUNT_NOT_ACCEPTED`, `PAN_NOT_ACCEPTED`) and 9-predicate filtering are exact; the mounted Rust resolver supports EFFECTIVE_COST, STRICT_PRIORITY and WEIGHTED ordering (DEV-019). Guard transaction ownership is in `pg-guard` (DEV-080).",
          deviationIds: ["DEV-019", "DEV-051", "DEV-080"],
        },
        knownBugIds: ["BUG-08"],
      },
      {
        id: "act07-s03",
        actId: "act-07",
        sceneTitle: "Scene 7.3 · All 5 Renderers & 9 Collection Modes",
        title: "Exercising All 5 Client-Action Renderers Across the 9 Collection Modes",
        narrative:
          "Nine customers pay Al-Noor Tech using Libya's full rail spectrum—proving that `checkout-front`'s 5 declarative client-action renderers drive all 9 collection modes cleanly, enforce `pointOfNoReturn=true` atomic confirmation, treat browser return URLs as untrusted hints, isolate embedded card iframes with SRI, and expose BUG-08's missing cancel button on push/transfer screens.",
        portal: "checkout-front",
        routePath: "/pay/:linkKey",
        persona: "Retail Payer (Checkout)",
        requiredAuthorities: [],
        estimatedMinutes: 30,
        learning: {
          whyItExists:
            "Instead of writing bespoke frontend code for each bank, the gateway decouples Axis A (9 Collection Modes) into 5 reusable client-action renderers and Axis B (7 Confirmation Channels) into server-verified settlement truth.",
          underTheHood:
            "`DynamicRailEngine` executes declarative flow steps and returns a typed `clientAction` (`SHOW_OTP_FORM`, `HTTP_REDIRECT`, `RENDER_EMBEDDED`, `SHOW_QR_OR_CODE`, `SHOW_PUSH_OR_TRANSFER`). Browser return callbacks (`GET/POST /return/:attemptToken`) are treated strictly as untrusted wake-up hints that trigger server-side `engine.inquire()`.",
          keyInvariants: [
            "Confirming an OTP sets `pointOfNoReturn=true` before hitting the bank's debit endpoint—making money-step ambiguity explicit.",
            "`HTTP_REDIRECT` validates destination host against the gateway's allowlist to prevent open-redirect phishing.",
            "Browser `/return/:attemptToken` NEVER marks an attempt `SUCCEEDED` on its own; only server-verified inquiry/webhook truth commits the ledger.",
            "`RENDER_EMBEDDED` verifies Subresource Integrity (SRI) and strict `postMessage` origin matching so PANs never touch our backend.",
            "A single-use link can commit at most one `SUCCEEDED` attempt (`attempt_groups_single_success`).",
          ],
          guideRefs: ["book-4-chapter-4.1", "book-4-chapter-4.2", "book-5-chapter-5.1"],
          academyRefs: ["m5", "m8", "lab-payment-reading"],
          watchOutFor: [
            "BUG-08: During `SHOW_PUSH_OR_TRANSFER`, inspect whether a Cancel/Back button is missing while awaiting manual proof or push approval.",
            "DEV-084: Return-inquiry cooldown (10s) is per-process in Rust.",
          ],
        },
        checks: [
          {
            id: "act07-s03-c01",
            kind: "UI_BUTTON",
            label: "Renderer 1 (`SHOW_OTP_FORM`) — Edfali (4-digit OTP) & Sadad (6-digit OTP) happy path",
            detail:
              "Complete one Edfali payment (4-digit OTP) and one Sadad payment (6-digit OTP), inspecting OTP box length, auto-advance, and atomic confirm (`pointOfNoReturn=true`).",
            expectedOutcome:
              "Both transitions reach `SUCCEEDED`, credit Al-Noor Tech's wallet atomically, and display localized receipt.",
          },
          {
            id: "act07-s03-c02",
            kind: "INVARIANT",
            label: "OTP edge cases — wrong OTP, resend cooldown & max-attempts lockout",
            detail:
              "Enter an invalid OTP on Sadad, verify clear retry counter, click Resend (verifying cooldown timer), then exceed max OTP attempts.",
            expectedOutcome:
              "Wrong OTP decrements remaining attempts without locking slot prematurely; exceeding max attempts fails attempt cleanly so payer can retry on a new attempt.",
          },
          {
            id: "act07-s03-c03",
            kind: "ROUTE",
            label: "Renderer 2 (`HTTP_REDIRECT`) — Tlync / MyPay allowlisted host & untrusted `/return/:attemptToken`",
            detail:
              "Pay via Tlync or MyPay hosted page, confirm redirect host matches gateway allowlist, complete bank page, and inspect `GET/POST /return/:attemptToken` triggering `engine.inquire()`.",
            expectedOutcome:
              "Tampering query params like `?status=success` on `/return/:attemptToken` has zero effect; final status comes strictly from server-side `engine.inquire()`.",
          },
          {
            id: "act07-s03-c04",
            kind: "DIALOG",
            label: "Renderer 3 (`RENDER_EMBEDDED`) — Moamalat / MPGS SRI script + iframe `postMessage` bridge",
            detail:
              "Pay via Moamalat Lightbox or MPGS Hosted Session; inspect `<script integrity=\"sha384-...\">` SRI tag and iframe `postMessage` origin verification.",
            expectedOutcome:
              "Card fields render strictly inside provider iframe; completion message triggers server verification and ledger posting with zero PAN traffic to `checkout-edge`.",
          },
          {
            id: "act07-s03-c05",
            kind: "UI_BUTTON",
            label: "Renderer 4 (`SHOW_QR_OR_CODE`) — OnePay / MobiCash / LyPay QR PNG + Pay Code + Deep Link",
            detail:
              "Initiate OnePay, MobiCash, or LyPay; verify crisp QR PNG rendering, one-click Copy Pay Code button, mobile Deep Link anchor, and live polling completion once approved in Fake Rails.",
            expectedOutcome:
              "QR/code/deep-link render cleanly in LTR & RTL; approving in Fake Rails transitions Checkout automatically to `SUCCEEDED`.",
          },
          {
            id: "act07-s03-c06",
            kind: "UI_BUTTON",
            label: "Renderer 5 (`SHOW_PUSH_OR_TRANSFER`) — NeomPay / Yussor / Sahara transfer ref & proof upload",
            detail:
              "Initiate a push/transfer rail (NeomPay, Yussor, or Sahara), enter bank transfer reference, upload proof-of-transfer image/PDF, and inspect waiting state.",
            expectedOutcome:
              "Transfer reference and magic-byte validated proof attach cleanly to the attempt for server/operator confirmation.",
          },
          {
            id: "act07-s03-c07",
            kind: "UI_BUTTON",
            label: "BUG-08 check — missing cancel button on `SHOW_PUSH_OR_TRANSFER`",
            detail:
              "While waiting on `SHOW_PUSH_OR_TRANSFER`, check whether the payer has a working Cancel / Switch Payment Method button.",
            expectedOutcome:
              "Explicitly records BUG-08 if cancel button is absent in the push/transfer renderer (or confirms fix if present).",
          },
          {
            id: "act07-s03-c08",
            kind: "PARITY",
            label: "Rust flow engine per-step persistence, `DEV-075`/`DEV-077`/`DEV-079`/`DEV-083`/`DEV-084`",
            detail:
              "Run representative OTP, Redirect, and QR attempts against Rust `core-rs` and verify idempotent replay (`23505` winner, `DEV-083`), slot lock (`DEV-077`), and 10s return-inquiry cooldown (`DEV-084`).",
            expectedOutcome:
              "Attempt status lifecycle, ledger journal postings, and checkout action payloads conform to the documented contract.",
          },
        ],
        apis: [
          "POST /api/v1/pay/:linkKey/initiate",
          "POST /api/v1/pay/:linkKey/attempts/:attemptToken/confirm",
          "POST /api/v1/pay/:linkKey/attempts/:attemptToken/resend-otp",
          "POST /api/v1/pay/:linkKey/attempts/:attemptToken/proof",
          "GET /api/v1/pay/:linkKey/return/:attemptToken",
          "POST /api/v1/pay/:linkKey/return/:attemptToken",
          "GET /api/v1/pay/:linkKey/attempts/:attemptToken/status",
        ],
        workers: ["PollWorker", "OutboxRelayWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-seed-fake-rails", "fr-reset-accounts", "sbx-seed-demo"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "All 5 renderers and 9 collection modes execute on `pg-flow` + `core-rs` with per-step cursor persistence (DEV-075/DEV-077), per-attempt engine binding (DEV-079), SQLSTATE 23505 replay winner (DEV-083), and per-process 10s return-inquiry cooldown (DEV-084).",
          deviationIds: ["DEV-075", "DEV-077", "DEV-079", "DEV-083", "DEV-084"],
        },
        knownBugIds: ["BUG-08"],
      },
      {
        id: "act07-s04",
        actId: "act-07",
        sceneTitle: "Scene 7.4 · Sandbox Inspector, Live Fence & Help Center",
        title: "Sandbox Checkout Inspector, Live Plane Fence & Checkout Help Center",
        narrative:
          "Rami opens a `sbx_*` checkout link to stress-test every failure mode using the built-in `SandboxCheckoutInspector` drawer—insufficient funds, daily limits, frozen accounts, auto-filled OTPs, `+0.0500` LYD amount mismatch, duplicate and tampered webhooks—then proves the Live Plane Fence blocks the inspector on every `pl_*` link, and verifies `CheckoutHelpDrawer` and opt-in Return to Merchant.",
        portal: "checkout-front",
        routePath: "/pay/:linkKey",
        persona: "Sandbox Integration Engineer (Rami) & Retail Payer",
        requiredAuthorities: [],
        estimatedMinutes: 23,
        learning: {
          whyItExists:
            "Developers need instant, repeatable control over bank failure modes directly inside sandbox checkout—while production shoppers must be cryptographically isolated from any simulator endpoint.",
          underTheHood:
            "`SandboxCheckoutInspector` calls sandbox-only proxy endpoints tagged with `x-execution-plane: SANDBOX` / `x-sandbox-proxy`. Any inspector call targeting a LIVE `pl_*` link is unconditionally rejected with `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`.",
          keyInvariants: [
            "Sandbox inspector endpoints ALWAYS return `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK` when invoked for a Live `pl_*` link.",
            "Approving a payment with `+0.0500` LYD mismatch never credits the merchant wallet.",
            "Duplicate webhooks are deduplicated idempotently; tampered HMAC webhooks are rejected fail-closed.",
            "Return-to-Merchant redirect is opt-in and validates safe `https://` scheme (no `javascript:` open redirect).",
          ],
          guideRefs: ["book-4-chapter-4.2", "book-7-chapter-7.1"],
          academyRefs: ["m5", "lab-customer-calls"],
          watchOutFor: [
            "Reset Fake Rails accounts (`fr-reset-accounts`) if prior tests exhausted the 45/50 LYD daily-limit fixture.",
            "Verify `CheckoutHelpDrawer` shows distinct contextual guidance for `VERIFYING`, `UNKNOWN`, `FAILED`, `EXPIRED`, and `CANCELLED` states.",
          ],
        },
        checks: [
          {
            id: "act07-s04-c01",
            kind: "DIALOG",
            label: "Inspector Test Accounts tab — 5 LYD insufficient funds, 45/50 LYD daily limit & Frozen account",
            detail:
              "On a `sbx_*` checkout link, open `SandboxCheckoutInspector` → Test Accounts tab and attempt payments using the 5 LYD low-balance account, the 45/50 LYD daily-limit account, and the Frozen account.",
            expectedOutcome:
              "Each bank rule fails cleanly with clear localized payer reason without posting a ledger entry.",
          },
          {
            id: "act07-s04-c02",
            kind: "UI_BUTTON",
            label: "Inspector Test Accounts mutations — `Set Exact`, `+5,000 LYD` & Movements",
            detail:
              "Use `Set Exact` and `+5,000 LYD` on a test account, open its Movements view, and re-run the previously failing checkout.",
            expectedOutcome:
              "Balance updates immediately, Movements lists the credit, and subsequent checkout succeeds.",
          },
          {
            id: "act07-s04-c03",
            kind: "UI_BUTTON",
            label: "Inspector Live OTP & Simulator tab — Auto-fill OTP, Wrong OTP `000000`, Approve/Reject Push/QR",
            detail:
              "Exercise `Auto-fill OTP`, `Wrong OTP (000000)`, `Approve Push/QR`, and `Reject` from the Live OTP & Simulator tab.",
            expectedOutcome:
              "Auto-fill populates real Fake Rails OTP and succeeds; `000000` triggers invalid-OTP rejection; Approve/Reject drive QR/Push status live.",
          },
          {
            id: "act07-s04-c04",
            kind: "INVARIANT",
            label: "Simulator attacks — Approve `+0.0500` mismatch, Replay Duplicate Webhook & Fire Tampered Webhook",
            detail:
              "Trigger (1) `Approve +0.0500` amount mismatch, (2) `Replay Duplicate Webhook` on a succeeded attempt, and (3) `Fire Tampered Webhook`.",
            expectedOutcome:
              "Amount mismatch is rejected and opens discrepancy/case without crediting wallet; duplicate webhook deduplicates safely (single ledger journal); tampered HMAC fails verification.",
          },
          {
            id: "act07-s04-c05",
            kind: "INVARIANT",
            label: "Live Plane Fence — `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK` on `pl_*`",
            detail:
              "Open a LIVE `pl_*` link (confirm Inspector button is hidden in UI), then send a direct HTTP request to the sandbox inspector API using that live `pl_*` key.",
            expectedOutcome:
              "Backend returns HTTP `403` with exact code `SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`.",
          },
          {
            id: "act07-s04-c06",
            kind: "DIALOG",
            label: "`CheckoutHelpDrawer` — state alerts (`VERIFYING`/`UNKNOWN`/`FAILED`/`EXPIRED`/`CANCELLED`), FAQ & WhatsApp/Tel/Email",
            detail:
              "Open `CheckoutHelpDrawer` across terminal/ambiguous states, expand bilingual FAQs, and verify WhatsApp, `tel:`, and `mailto:` support links populate the safe public attempt reference.",
            expectedOutcome:
              "Each state displays accurate non-alarming guidance (especially warning payers NOT to pay twice during `VERIFYING`/`UNKNOWN`), and support links format properly.",
          },
          {
            id: "act07-s04-c07",
            kind: "UI_BUTTON",
            label: "Receipt screen & opt-in `Return to Merchant` button",
            detail:
              "Upon `SUCCEEDED`, inspect the printable/copyable receipt details (reference, rail, timestamp, fees, total) and click opt-in `Return to Merchant`.",
            expectedOutcome:
              "Receipt displays authoritative server totals; Return button navigates cleanly to the merchant's validated redirect URL only when clicked (or opt-in countdown).",
          },
          {
            id: "act07-s04-c08",
            kind: "PARITY",
            label: "Rust sandbox proxy header & `railCode` query-param contract conformance (`DEV-051`)",
            detail:
              "Run Sandbox Inspector actions through Rust `checkout-rs` (`DEV-051` adds `x-execution-plane`/`x-sandbox-proxy` and passes `railCode` as a real query parameter).",
            expectedOutcome:
              "All inspector tabs and the `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK` fence behave exactly as documented on `core-rs`.",
          },
        ],
        apis: [
          "GET /api/v1/pay/:linkKey/sandbox/accounts",
          "POST /api/v1/pay/:linkKey/sandbox/accounts/:id/balance",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/otp",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/push-approve",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/push-reject",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/amount-mismatch",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/replay-webhook",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/tampered-webhook",
        ],
        workers: ["InboundInboxWorker", "OutboxRelayWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["sbx-seed-demo", "fr-reset-accounts", "pg-reset-links-pos"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Rust `checkout-rs` normalizes `railCode` as a real query parameter and stamps `x-execution-plane`/`x-sandbox-proxy` headers (DEV-051); inspector controls and Live Plane 403 fence conform exactly to the documented contract.",
          deviationIds: ["DEV-051"],
        },
      },
    ],
  },

  // ===========================================================================
  // ACT 8 — SURVIVING CHAOS: UNKNOWN PAYMENTS, WEBHOOKS, OPERATOR CASES & WORKERS
  // ===========================================================================
  {
    id: "act-08",
    number: 8,
    title: "Surviving Chaos — `UNKNOWN` Payments, Webhooks, Operator Cases & Background Workers",
    subtitle: "Money-step retry boundaries, Fake Rails chaos injection, 17-type Operator Cases workbench, Late Success, Outbox Relay & Housekeeping workers",
    chapterTag: "ACT 08 · CHAOS & RECOVERY",
    storyPrologue:
      "At peak afternoon traffic, a Libyan bank switch drops connections mid-confirmation. A payment hangs after `pointOfNoReturn=true`, webhooks arrive twice or return 503, a late confirmation lands after expiry, and a rogue payload claims `+0.0500` LYD extra. Now we prove the platform's most important promise: never double-charge a customer, never fabricate a settlement, and resolve every anomaly through audited workers and four-eyes operator cases.",
    storyEpilogue:
      "Every chaos vector was absorbed without a single double-posted dinar or orphaned slot. `UNKNOWN` attempts stayed locked and un-retried until verified truth arrived; all 17 operator case types were triaged and resolved under four-eyes governance; Late Success, Amount Mismatch, Outbox Relay projections, Webhook parking, Consistency Audit, and 6-pass Housekeeping completed cleanly.",
    personas: [
      "Operations Analyst (OPERATOR)",
      "Operations Checker (SUPER_ADMIN)",
      "Support Agent (SUPPORT)",
      "Fake Rails Chaos Engineer",
    ],
    estimatedMinutes: 90,
    steps: [
      {
        id: "act08-s01",
        actId: "act-08",
        sceneTitle: "Scene 8.1 · Transaction Forensics & Inbound Webhooks",
        title: "Cross-Merchant Transactions, Step Logs & Inbound Webhooks",
        narrative:
          "Before injecting chaos, Operations and Support inspect `/transactions` to verify cross-merchant visibility: exercising all 8 attempt filters and 4 inbound webhook filters, opening the 4-tab `MerchantTransactionDialog`, inspecting `InboundEventDrawer`, confirming raw-body SHA-256 deduplication and `404 INBOUND_NOT_FOUND` error collapse, and proving `SUPPORT` role amount redaction.",
        portal: "admin-front",
        routePath: "/transactions",
        persona: "Operations Analyst (OPERATOR) & Support Agent (SUPPORT)",
        requiredAuthorities: ["TRANSACTION_READ", "INBOUND_WEBHOOK_READ"],
        estimatedMinutes: 18,
        learning: {
          whyItExists:
            "When a shopper calls asking where their dinars went, Operations must trace every bank HTTP step and inbound webhook in seconds—without ever exposing secrets, OTPs, card PANs, or leaking existence oracles to external callers.",
          underTheHood:
            "`core-rs` re-redacts step request/response payloads before returning them to `/transactions`, hashes raw inbound webhook bytes (`SHA-256`) for idempotent deduplication, collapses unknown attempt/route/signature misses into `404 INBOUND_NOT_FOUND`, and masks monetary amounts for `SUPPORT` callers lacking finance view authority.",
          keyInvariants: [
            "Step Logs in `MerchantTransactionDialog` are re-redacted on read—no OTPs, API keys, passwords, or PANs ever render.",
            "Identical raw webhook bodies deduplicate deterministically by SHA-256 digest.",
            "External inbound webhook endpoints collapse missing/unmatched targets to `404 INBOUND_NOT_FOUND` (zero oracle leakage).",
            "Users with `SUPPORT` role see redacted amounts while still able to verify status, timestamps, and public references.",
          ],
          guideRefs: ["book-7-chapter-7.1", "book-5-chapter-5.1"],
          academyRefs: ["m5", "lab-payment-reading", "lab-customer-calls"],
          watchOutFor: [
            "Sign in with a `SUPPORT` account separately to confirm server-side amount redaction in the API response, not just CSS hiding.",
          ],
        },
        checks: [
          {
            id: "act08-s01-c01",
            kind: "ROUTE",
            label: "Payment Attempts tab — all 8 filters (`/transactions`)",
            detail:
              "Exercise all 8 filters on `/transactions` Payment Attempts tab (merchant, status, rail, route, currency, date range, amount range, reference/id search).",
            expectedOutcome:
              "Server-side filtering and pagination return accurate matching attempts with deterministic sort order.",
          },
          {
            id: "act08-s01-c02",
            kind: "ROUTE",
            label: "Inbound Webhooks tab — all 4 filters & `InboundEventDrawer`",
            detail:
              "Switch to Inbound Webhooks tab, test all 4 filters (gateway, status/verdict, date range, reference/hash search), and open `InboundEventDrawer`.",
            expectedOutcome:
              "`InboundEventDrawer` displays signature verdict, raw-body SHA-256 hash, headers (redacted), processing timeline, and linked attempt.",
          },
          {
            id: "act08-s01-c03",
            kind: "DIALOG",
            label: "`MerchantTransactionDialog` — all 4 tabs & Step Logs re-redaction",
            detail:
              "Open an attempt in `MerchantTransactionDialog` and inspect all 4 tabs: (1) Summary, (2) Step Logs, (3) Inbound Webhooks, (4) Retry Group.",
            expectedOutcome:
              "All 4 tabs populate cleanly; Step Logs show HTTP status/latency/sanitized payloads with all secrets, tokens, and OTPs replaced by `[REDACTED]`.",
          },
          {
            id: "act08-s01-c04",
            kind: "INVARIANT",
            label: "Inbound raw-body SHA-256 deduplication",
            detail:
              "Deliver the exact same signed webhook payload twice to the inbound endpoint and inspect Inbound Webhooks tab.",
            expectedOutcome:
              "Second delivery is recognized via identical raw-body SHA-256 hash as duplicate/idempotent and never double-processes the attempt.",
          },
          {
            id: "act08-s01-c05",
            kind: "INVARIANT",
            label: "`404 INBOUND_NOT_FOUND` error collapse on unknown route/attempt",
            detail:
              "POST an inbound webhook to an unknown gateway slug or non-existent reference.",
            expectedOutcome:
              "Responds with collapsed `404 INBOUND_NOT_FOUND` without disclosing whether the gateway, route, or attempt ID exists.",
          },
          {
            id: "act08-s01-c06",
            kind: "INVARIANT",
            label: "`SUPPORT` role server-side amount redaction",
            detail:
              "Log in as a `SUPPORT` persona and open `/transactions` + `MerchantTransactionDialog` while inspecting the raw JSON response.",
            expectedOutcome:
              "Monetary amount fields are redacted server-side (`core-rs`) for `SUPPORT`, while status and public references remain visible.",
          },
          {
            id: "act08-s01-c07",
            kind: "PARITY",
            label: "Rust transaction & inbound webhook read contract conformance (`DEV-076`)",
            detail:
              "Verify malformed UUID lookups return typed 404/400 on Rust (`DEV-076`) and valid attempt/webhook payloads conform to the documented contract.",
            expectedOutcome:
              "Identical tab counts, redaction masks, and deduplication behavior against the documented contract.",
          },
        ],
        apis: [
          "GET /api/v1/admin/transactions",
          "GET /api/v1/admin/transactions/:id",
          "GET /api/v1/admin/transactions/:id/step-logs",
          "GET /api/v1/admin/transactions/:id/retry-group",
          "GET /api/v1/admin/inbound-webhooks",
          "GET /api/v1/admin/inbound-webhooks/:id",
          "POST /api/v1/webhooks/inbound/:gatewaySlug",
        ],
        workers: ["InboundInboxWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-seed-synthetic-compact", "cli-seed-fake-rails"],
        rustParity: {
          status: "EXACT",
          note: "Cross-merchant transaction queries, step log re-redaction, SHA-256 webhook dedupe, `404 INBOUND_NOT_FOUND` collapse, and `SUPPORT` amount redaction conform to the documented contract; Rust returns typed 404/400 on invalid UUIDs (DEV-076).",
          deviationIds: ["DEV-076"],
        },
      },
      {
        id: "act08-s02",
        actId: "act-08",
        sceneTitle: "Scene 8.2 · The Money-Step Retry Boundary",
        title: "Triggering `UNKNOWN` & Proving the Money-Step Retry Boundary",
        narrative:
          "We flip Fake Rails into chaos mode (`timeout_confirm`, `http_500`, and malformed HTTP 200) right after `pointOfNoReturn=true`. This proves the cardinal rule of payment engineering: once a money-moving request crosses the wire and returns ambiguity, the engine moves the attempt to `UNKNOWN`, locks the link slot, NEVER auto-retries the debit, holds expiry (`ATTEMPT_EXPIRY_HELD_UNKNOWN`), polls with `[5,15,30,60,120,300]`s backoff, and escalates to P1 case `attempt.unknown:<id>`—while `InboundInboxWorker` cleanly retries transient `503 Retry-After: 30` states.",
        portal: "fake-rails-front",
        routePath: "/chaos",
        persona: "Fake Rails Chaos Engineer & Operations Analyst",
        requiredAuthorities: ["FAKE_RAILS_ADMIN", "TRANSACTION_READ", "OPERATOR_CASE_READ"],
        estimatedMinutes: 24,
        learning: {
          whyItExists:
            "Retrying an ambiguous debit call is the #1 cause of double-charging customers in payment gateways. Moving to `UNKNOWN`, locking the slot, and switching to read-only inquiry guarantees zero double debits.",
          underTheHood:
            "Before transmitting any debit/confirm step marked `pointOfNoReturn=true`, the engine persists the transition boundary. On timeout, 500, or unparseable 200, `ApiConsumer` flags `moneyUncertain=true`, transitions the attempt to `UNKNOWN`, keeps the payment-link slot reserved, and hands off to `PollWorker` (`[5, 15, 30, 60, 120, 300]`s). `ExpirySweeperWorker` explicitly skips expiring `UNKNOWN` attempts (`ATTEMPT_EXPIRY_HELD_UNKNOWN`).",
          keyInvariants: [
            "A step with `pointOfNoReturn=true` is NEVER automatically retried after timeout, 500, or malformed 200.",
            "While an attempt is `UNKNOWN`, its payment-link slot remains locked so the payer cannot accidentally double-pay.",
            "`ExpirySweeperWorker` never marks an `UNKNOWN` attempt `EXPIRED`; it logs `ATTEMPT_EXPIRY_HELD_UNKNOWN`.",
            "`PollWorker` follows `[5, 15, 30, 60, 120, 300]`s inquiry backoff and opens P1 operator case `attempt.unknown:<id>` once the window exhausts.",
            "`InboundInboxWorker` responds/retries transient conflicts with `503 Retry-After: 30` and `RETRY_PENDING` without losing events.",
          ],
          guideRefs: ["book-7-chapter-7.1", "book-7-chapter-7.2"],
          academyRefs: ["m5", "m9", "lab-incident-unknown"],
          watchOutFor: [
            "Reset Fake Rails chaos preset back to `NONE` after verifying `UNKNOWN` escalation so subsequent steps run cleanly (or keep chaos targeted to one rail).",
            "DEV-046: On Rust Fake Rails, `SOCKET_RESET` closes with 499/`Connection: close` instead of a raw TCP RST.",
          ],
        },
        checks: [
          {
            id: "act08-s02-c01",
            kind: "UI_BUTTON",
            label: "Inject `timeout_confirm` chaos preset in Fake Rails (`/chaos`)",
            detail:
              "Enable `timeout_confirm` on Fake Rails for Sadad/Edfali, run a checkout attempt through OTP confirmation (`pointOfNoReturn=true`), and inspect Step Logs.",
            expectedOutcome:
              "Attempt transitions to `UNKNOWN`, Step Logs show exactly ONE confirm outbound call (zero automatic retry), and no ledger journal is posted.",
          },
          {
            id: "act08-s02-c02",
            kind: "INVARIANT",
            label: "Inject `http_500` & malformed HTTP 200 after `pointOfNoReturn=true`",
            detail:
              "Repeat with `http_500` and malformed/truncated HTTP 200 JSON responses on the confirm step.",
            expectedOutcome:
              "Both faults flag `moneyUncertain=true`, transition attempt to `UNKNOWN`, and never auto-retry the debit.",
          },
          {
            id: "act08-s02-c03",
            kind: "INVARIANT",
            label: "Payment-link slot remains locked while attempt is `UNKNOWN`",
            detail:
              "Attempt to start a second checkout session on the same single-use payment link while the first attempt is in `UNKNOWN`.",
            expectedOutcome:
              "Core refuses with `409` slot-held error so customer cannot double-pay while bank outcome is uncertain.",
          },
          {
            id: "act08-s02-c04",
            kind: "WORKER",
            label: "`ExpirySweeperWorker` emits `ATTEMPT_EXPIRY_HELD_UNKNOWN`",
            detail:
              "Let an `UNKNOWN` attempt pass its normal checkout expiry timestamp and observe `ExpirySweeperWorker`'s tick.",
            expectedOutcome:
              "Attempt stays `UNKNOWN` (NOT `EXPIRED`), slot remains held, and audit/event records `ATTEMPT_EXPIRY_HELD_UNKNOWN`.",
          },
          {
            id: "act08-s02-c05",
            kind: "WORKER",
            label: "`PollWorker` `[5, 15, 30, 60, 120, 300]`s backoff → P1 case `attempt.unknown:<id>`",
            detail:
              "Inspect the `GatewayInquirySchedule` created for the `UNKNOWN` attempt, verify backoff intervals `[5, 15, 30, 60, 120, 300]`s while chaos persists, and confirm exhaustion opens P1 case `attempt.unknown:<id>`.",
            expectedOutcome:
              "Schedule executes read-only `INQUIRE` calls on the exact backoff ladder and creates deduplicated P1 case `attempt.unknown:<id>` once exhausted.",
          },
          {
            id: "act08-s02-c06",
            kind: "WORKER",
            label: "`InboundInboxWorker` `503 Retry-After: 30` & `RETRY_PENDING` recovery",
            detail:
              "Trigger a transient lock/processing retry on inbound webhook ingestion and inspect inbox row state and worker retry.",
            expectedOutcome:
              "Edge/inbox emits `503` with `Retry-After: 30` or marks row `RETRY_PENDING`, and `InboundInboxWorker` processes it cleanly on retry without dropping the webhook.",
          },
          {
            id: "act08-s02-c07",
            kind: "PARITY",
            label: "Rust `pg-flow` & `fake-rails-rs` chaos/slot contract conformance (`DEV-017`, `DEV-018`, `DEV-046`, `DEV-075`, `DEV-077`)",
            detail:
              "Verify `UNKNOWN` boundary, `409 SLOT_RESERVATION_FAILED` / `ATTEMPT_GROUP_ALREADY_SUCCEEDED` (`DEV-018`, `DEV-077`), and Fake Rails chaos presets (`DEV-046`) on Rust.",
            expectedOutcome:
              "Zero auto-retries after `pointOfNoReturn=true`, identical slot lock, and identical P1 case escalation against the documented contract.",
          },
        ],
        apis: [
          "POST /api/v1/fake-rails/chaos/preset",
          "POST /api/v1/pay/:linkKey/attempts/:attemptToken/confirm",
          "GET /api/v1/admin/transactions/:id",
          "GET /api/v1/admin/operator-cases/inquiries",
        ],
        workers: ["ExpirySweeperWorker", "PollWorker", "InboundInboxWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["fr-chaos-preset", "fr-reset-accounts", "pg-reset-jobs-inquiries"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Money-step boundary and backoff ladder conform exactly to the documented contract. Rust notes: `DEV-017` transition codes, `DEV-018` pre-checked group conflict, real TCP reset for `SOCKET_RESET` (DEV-046), `DEV-075` per-step cursor, `DEV-077` slot wrapper.",
          deviationIds: ["DEV-017", "DEV-018", "DEV-046", "DEV-075", "DEV-077"],
        },
      },
      {
        id: "act08-s03",
        actId: "act-08",
        sceneTitle: "Scene 8.3 · The 17-Type Operator Cases Workbench",
        title: "Type-Aware Operator Cases Workbench & Gateway Inquiry Schedules",
        narrative:
          "We seed all 17 operator case types via `cli-seed-case-showcase` and work the live operations desk: running bulk Assign, Change State, and Inquire Gateway (`sg-bulk-inquiry`), performing single-actor `acknowledge`, resolving an `UNKNOWN` attempt through four-eyes maker-checker (`sg-resolve-unknown` → `202 OPERATOR_CASE`), steering Gateway Inquiry Schedules (`Run Now`, `Retry`, `Cancel`, and ad-hoc `POST /attempts/:id/inquire`), and verifying `DeadlineWorker` SLA escalation (`P3 → P2 → P1`).",
        portal: "admin-front",
        routePath: "/operator-cases",
        persona: "Operations Analyst (OPERATOR) & Operations Checker (SUPER_ADMIN)",
        requiredAuthorities: [
          "OPERATOR_CASE_READ",
          "OPERATOR_CASE_ASSIGN",
          "OPERATOR_CASE_RESOLVE",
          "ATTEMPT_INQUIRE",
          "APPROVAL_DECIDE",
        ],
        estimatedMinutes: 24,
        learning: {
          whyItExists:
            "Automated workers catch anomalies, but humans with bank-portal proof must adjudicate ambiguous money outcomes. The type-aware workbench renders tailored evidence and runbooks (`RB-01`–`RB-05`) for every one of the 17 case types.",
          underTheHood:
            "Single-actor actions (`acknowledge`, `assign`, `inquire`) speed up triage, while money-affecting case resolutions (`resolve` on `UNKNOWN`/discrepancy) emit a `202` `OPERATOR_CASE` approval request enforced by maker ≠ checker before updating attempt status or posting ledger entries.",
          keyInvariants: [
            "All 17 case types render type-specific context panels and SOP runbooks without crashing or falling back to raw JSON dumps.",
            "`acknowledge` is single-actor; money-impacting `resolve` (`sg-resolve-unknown`) ALWAYS requires four-eyes approval (`202 OPERATOR_CASE`).",
            "`DeadlineWorker` automatically escalates breached SLA cases `P3 → P2 → P1` and emits escalation notices.",
            "Manual `Run Now` / `POST /attempts/:id/inquire` performs a read-only bank status check and settles immediately if the bank returns a conclusive verdict.",
          ],
          guideRefs: ["book-2-chapter-2.2", "book-7-chapter-7.2"],
          academyRefs: ["m5", "m9", "lab-incident-unknown", "lab-runbook-drill"],
          watchOutFor: [
            "Run `cli-seed-case-showcase` first so every one of the 17 case types is visibly populated in `/operator-cases`.",
            "Verify `sg-bulk-inquiry` safeguard card warns about rate-limiting when firing bulk gateway inquiries.",
          ],
        },
        checks: [
          {
            id: "act08-s03-c01",
            kind: "ROUTE",
            label: "Seed & inspect all 17 showcase case types on `/operator-cases` & `/operator-cases/:id`",
            detail:
              "Run `cli-seed-case-showcase`, filter `/operator-cases` across priorities/states/types, and open representative cases from all 17 types.",
            expectedOutcome:
              "All 17 case types render their dedicated type-aware context cards, deduplication keys, SLA countdowns, and linked entity deep links.",
          },
          {
            id: "act08-s03-c02",
            kind: "DIALOG",
            label: "Bulk toolbar — Bulk Assign, Bulk Change State & Bulk Inquire Gateway (`sg-bulk-inquiry`)",
            detail:
              "Select multiple open cases on `/operator-cases`, execute Bulk Assign, Bulk Change State, and Bulk Inquire Gateway (confirming `sg-bulk-inquiry` safeguard card).",
            expectedOutcome:
              "Bulk actions apply atomically per eligible case, report skipped/succeeded counts, and write audit entries.",
          },
          {
            id: "act08-s03-c03",
            kind: "UI_BUTTON",
            label: "Single-actor `acknowledge` on `/operator-cases/:id`",
            detail:
              "Click `Acknowledge` on an open case as Operations Maker.",
            expectedOutcome:
              "Case immediately moves to `ACKNOWLEDGED` without requiring a second checker, recording operator timestamp and audit log.",
          },
          {
            id: "act08-s03-c04",
            kind: "DIALOG",
            label: "Four-eyes `resolve` (`sg-resolve-unknown`) → `202 OPERATOR_CASE` approval",
            detail:
              "Open the `attempt.unknown:<id>` case, select resolution verdict with bank evidence notes, confirm `sg-resolve-unknown`, verify `202 OPERATOR_CASE` pending state, then approve as Checker.",
            expectedOutcome:
              "Maker self-approval is blocked; Checker approval executes the attempt resolution (and ledger posting if `SUCCEEDED`) and closes the case.",
          },
          {
            id: "act08-s03-c05",
            kind: "UI_BUTTON",
            label: "Gateway Inquiry Schedules (`/operator-cases/inquiries`) — Run Now, Retry & Cancel",
            detail:
              "Open `/operator-cases/inquiries`, trigger `Run Now` on a scheduled inquiry, `Retry` on an exhausted schedule, and `Cancel` on a superseded schedule.",
            expectedOutcome:
              "`Run Now` fires immediate inquiry; `Retry` re-arms backoff schedule; `Cancel` halts further polling cleanly.",
          },
          {
            id: "act08-s03-c06",
            kind: "API",
            label: "Ad-hoc gateway inquiry (`POST /attempts/:id/inquire`)",
            detail:
              "Clear Fake Rails chaos, then invoke `POST /api/v1/admin/attempts/:id/inquire` on an `UNKNOWN` attempt.",
            expectedOutcome:
              "Core queries Fake Rails synchronously, receives authoritative bank verdict, transitions attempt out of `UNKNOWN`, and unlocks/commits the link slot.",
          },
          {
            id: "act08-s03-c07",
            kind: "WORKER",
            label: "`DeadlineWorker` SLA escalation (`P3 → P2 → P1`)",
            detail:
              "Verify overdue P3 and P2 cases escalate via `DeadlineWorker` (`P3 → P2`, `P2 → P1`) while recording escalation audit events and notices.",
            expectedOutcome:
              "Breached cases climb priority tiers deterministically without creating duplicate cases.",
          },
          {
            id: "act08-s03-c08",
            kind: "PARITY",
            label: "Rust `pg-gov-exec::finance` `OPERATOR_CASE` resolution contract conformance",
            detail:
              "Execute maker-checker resolution of an `OPERATOR_CASE` on Rust `core-rs` and verify post-approval attempt, ledger, and case states match the documented outcome.",
            expectedOutcome:
              "State transitions, ledger postings, and audit trail match the documented outcome exactly.",
          },
        ],
        apis: [
          "GET /api/v1/admin/operator-cases",
          "GET /api/v1/admin/operator-cases/:id",
          "POST /api/v1/admin/operator-cases/bulk-assign",
          "POST /api/v1/admin/operator-cases/bulk-state",
          "POST /api/v1/admin/operator-cases/bulk-inquire",
          "POST /api/v1/admin/operator-cases/:id/acknowledge",
          "POST /api/v1/admin/operator-cases/:id/resolve",
          "GET /api/v1/admin/operator-cases/inquiries",
          "POST /api/v1/admin/operator-cases/inquiries/:id/run-now",
          "POST /api/v1/admin/operator-cases/inquiries/:id/retry",
          "POST /api/v1/admin/operator-cases/inquiries/:id/cancel",
          "POST /api/v1/admin/attempts/:id/inquire",
        ],
        workers: ["DeadlineWorker", "PollWorker", "OutboxNotificationWorker"],
        transcripts: [],
        safeguardCards: ["sg-bulk-inquiry", "sg-resolve-unknown"],
        dataActionIds: ["cli-seed-case-showcase", "pg-reset-jobs-inquiries"],
        rustParity: {
          status: "EXACT",
          note: "All 17 case types, inquiry schedules, and `DeadlineWorker` escalations are native; `OPERATOR_CASE` maker-checker execution runs in `pg-gov-exec::finance`.",
        },
      },
      {
        id: "act08-s04",
        actId: "act-08",
        sceneTitle: "Scene 8.4 · Late Success, Mismatch & The Worker Fleet",
        title: "Late Success, Amount Mismatch, Outbox Relay & Housekeeping Workers",
        narrative:
          "Finally, we verify the deep resilience machinery: a Late Success confirmation arriving after `FAILED`/`EXPIRED` (opening a P2 `LATE_SUCCESS` case), a `+0.0500` LYD amount mismatch refusal, `OutboxRelayWorker` read-model projections (`rm_merchant_daily_stats` / `rm_route_daily_volumes`) + webhook fan-out + parked outbox case `outbox.parked:<topic>`, `MerchantWebhookWorker`'s 8-retry parking and 5-day auto-disable, `ConsistencyAuditWorker`'s `link.slot_drift` detection, and `ExpiryHousekeepingWorker`'s 6 cleanup passes.",
        portal: "admin-front",
        routePath: "/operator-cases",
        persona: "Operations Analyst (OPERATOR) & Platform Engineer",
        requiredAuthorities: ["OPERATOR_CASE_READ", "SYSTEM_WORKER_READ", "TRANSACTION_READ"],
        estimatedMinutes: 24,
        learning: {
          whyItExists:
            "Real banks settle asynchronously—sometimes minutes after a checkout expires or with penny discrepancies. Transactional outbox, webhook backoff, consistency audits, and housekeeping workers keep the database, dashboards, and merchant webhooks self-healing.",
          underTheHood:
            "Every critical state change writes an `outbox_events` row in the same SQL transaction as the ledger/attempt write. `OutboxRelayWorker` fans out read-model updates and merchant webhook deliveries; unprocessable topics park cleanly into `outbox.parked:<topic>`. `ConsistencyAuditWorker` verifies invariants like `link.slot_drift`, and `ExpiryHousekeepingWorker` runs 6 bounded cleanup passes.",
          keyInvariants: [
            "Late Success (`FAILED`/`EXPIRED` → `SUCCEEDED`) commits the ledger accurately AND opens a P2 `LATE_SUCCESS` operator case for merchant/customer awareness.",
            "Trusted Facts rule: a bank confirmation claiming `+0.0500` LYD more (or less) than the authoritative attempt amount is NEVER auto-posted as a clean settlement.",
            "Failed merchant webhooks retry 8 times with exponential backoff before moving to `PARKED`; endpoints failing continuously for 5 days auto-disable.",
            "`ConsistencyAuditWorker` catches and reports `link.slot_drift` whenever reserved/used slot counts diverge from actual attempts.",
            "`ExpiryHousekeepingWorker` completes all 6 bounded passes without deleting financial ledger or immutable audit rows.",
          ],
          guideRefs: ["book-4-chapter-4.2", "book-7-chapter-7.1", "book-7-chapter-7.2"],
          academyRefs: ["m5", "m6", "m9"],
          watchOutFor: [
            "DEV-037: On Rust, `OutboxRelayWorker` acknowledges `attempt.transitioned` and projects `rm_merchant_daily_stats` / `rm_route_daily_volumes` in the same relay transaction.",
            "DEV-036: Rust workers use an adaptive `next_delay` hook to drain busy outbox queues faster.",
          ],
        },
        checks: [
          {
            id: "act08-s04-c01",
            kind: "INVARIANT",
            label: "Late Success (`FAILED`/`EXPIRED` → `SUCCEEDED`) opens P2 `LATE_SUCCESS` case",
            detail:
              "Expire or fail a test attempt, then deliver an authoritative signed bank confirmation webhook (or Fake Rails inquiry verdict) proving the customer's funds actually settled.",
            expectedOutcome:
              "Attempt transitions safely via Late Success path, balanced ledger entry posts once, and P2 operator case (`LATE_SUCCESS`) opens automatically.",
          },
          {
            id: "act08-s04-c02",
            kind: "INVARIANT",
            label: "`+0.0500` LYD amount mismatch rejection (Trusted Facts rule)",
            detail:
              "Deliver a bank webhook/confirmation reporting `expectedAmount + 0.0500` LYD on an active attempt.",
            expectedOutcome:
              "Engine rejects auto-settlement, refuses to post a mismatched ledger entry, and raises an operator discrepancy case with exact expected vs reported Decimal values.",
          },
          {
            id: "act08-s04-c03",
            kind: "WORKER",
            label: "`OutboxRelayWorker` read-model projection (`rm_merchant_daily_stats`, `rm_route_daily_volumes`) & webhook fan-out",
            detail:
              "Complete a payment and verify `OutboxRelayWorker` updates `rm_merchant_daily_stats` and `rm_route_daily_volumes` while enqueuing merchant webhook delivery rows.",
            expectedOutcome:
              "Both read-model tables increment atomically and webhook delivery queues within seconds.",
          },
          {
            id: "act08-s04-c04",
            kind: "PARITY",
            label: "Rust `DEV-037` check — `attempt.transitioned` projection & `DEV-036` adaptive delay",
            detail:
              "Run the same payment against Rust `core-rs` and inspect `rm_merchant_daily_stats` / `rm_route_daily_volumes` plus outbox drain cadence (`DEV-036`, `DEV-037`).",
            expectedOutcome:
              "Rust `OutboxRelayWorker` acknowledges `attempt.transitioned`, updates the `rm_*` projections in the relay transaction, and keeps webhook fan-out plus adaptive drain (`DEV-036`) working.",
          },
          {
            id: "act08-s04-c05",
            kind: "WORKER",
            label: "Parked outbox event opens `outbox.parked:<topic>` case",
            detail:
              "Verify that an outbox event exceeding max relay retries is parked (never blocking healthy topics) and creates operator case `outbox.parked:<topic>`.",
            expectedOutcome:
              "Poison event parks cleanly, healthy events continue relaying, and `outbox.parked:<topic>` surfaces in `/operator-cases`.",
          },
          {
            id: "act08-s04-c06",
            kind: "WORKER",
            label: "`MerchantWebhookWorker` 8 exponential retries → `PARKED` & 5-day auto-disable",
            detail:
              "Point a test webhook endpoint to a failing 500 receiver, verify retry progression through 8 attempts into `PARKED`, and verify endpoints failing continuously for 5 days auto-disable with merchant notice.",
            expectedOutcome:
              "Delivery stops at 8 retries as `PARKED` (eligible for manual Redeliver); 5-day broken endpoint disables automatically with notification.",
          },
          {
            id: "act08-s04-c07",
            kind: "WORKER",
            label: "`ConsistencyAuditWorker` detects `link.slot_drift`",
            detail:
              "Verify `ConsistencyAuditWorker` checks payment-link reserved/completed slot counters against actual attempt rows and opens/repairs `link.slot_drift`.",
            expectedOutcome:
              "Drift is detected and surfaced as `link.slot_drift` operator case (or safely repaired when `CONSISTENCY_AUDIT_REPAIR` is enabled).",
          },
          {
            id: "act08-s04-c08",
            kind: "WORKER",
            label: "`ExpiryHousekeepingWorker` 6 bounded cleanup passes (`DEV-078`)",
            detail:
              "Run/inspect `ExpiryHousekeepingWorker` across all 6 passes (expired OTP/MFA challenges, stale invitations, expired links, expired POS pairings, expired idempotency/session tokens, expired approval proposals).",
            expectedOutcome:
              "All 6 passes complete with bounded batches, zero lock contention, and zero mutations to ledger or immutable audit tables.",
          },
        ],
        apis: [
          "POST /api/v1/webhooks/inbound/:gatewaySlug",
          "GET /api/v1/admin/operator-cases",
          "GET /api/v1/admin/system/workers",
          "GET /api/v1/merchant/developers/webhooks/:id/deliveries",
        ],
        workers: [
          "OutboxRelayWorker",
          "MerchantWebhookWorker",
          "ConsistencyAuditWorker",
          "ExpiryHousekeepingWorker",
        ],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: [
          "fr-chaos-preset",
          "pg-reset-webhooks-notifs",
          "pg-reset-jobs-inquiries",
          "cli-live-shadow-smoke",
        ],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Rust `OutboxRelayWorker` acknowledges `attempt.transitioned` and writes the `rm_merchant_daily_stats`/`rm_route_daily_volumes` projections in the relay transaction (DEV-037); it also uses adaptive `next_delay` (DEV-036) and IANA timezones in housekeeping/consistency workers (DEV-078).",
          deviationIds: ["DEV-036", "DEV-037", "DEV-078"],
        },
      },
    ],
  },
];
