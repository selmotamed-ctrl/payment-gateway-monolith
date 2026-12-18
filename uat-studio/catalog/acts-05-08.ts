import type { StoryAct } from "./types";

export const ACTS_05_08: StoryAct[] = [
  // ===========================================================================
  // ACT 5 — ONBOARDING AL-NOOR TECH: LANDING, SIGNUP, KYB, SCREENING & ACTIVATION
  // ===========================================================================
  {
    id: "act-05",
    number: 5,
    title: "Onboarding Al-Noor Tech — Landing, Signup, KYB, Screening & Four-Eyes Activation",
    subtitle:
      "Walk a brand-new Libyan business from the public Merchant Portal landing page through account signup, 5-step KYB document upload, malware quarantine, sanctions screening, and two-person activation.",
    chapterTag: "ACT 05 · ONBOARDING & KYB",
    storyPrologue:
      "Tariq Al-Mansouri and Salma Ben-Ali are launching Al-Noor Tech LLC in Tripoli—an electronics and software store that wants to accept Sadad, Edfali, Moamalat, LYPay, and in-store POS payments through one gateway instead of negotiating with twenty banks. Before they can collect a single Libyan Dinar (LYD), they explore the public fee calculator, create and verify an account, submit a 5-step Know-Your-Business (KYB) dossier, pass antivirus and sanctions screening, and earn two-person (four-eyes) approval from platform operations.",
    storyEpilogue:
      "Al-Noor Tech LLC is now an ACTIVE merchant with verified beneficial owners, encrypted KYB documents, cleared sanctions screening, and an auditable two-person activation record. Along the way, we confirmed that fake file uploads and EICAR test malware are quarantined safely without leaking internal security details.",
    personas: [
      "Merchant Founder (Al-Noor Tech)",
      "Admin Operations Maker",
      "Admin Operations Checker",
      "KYB / Compliance Reviewer",
    ],
    estimatedMinutes: 75,
    steps: [
      {
        id: "act05-s01",
        actId: "act-05",
        sceneTitle: "Scene 5.1 · The Front Door",
        title: "Merchant Public Landing, Registration, Email Verification, Login & Google OAuth",
        narrative:
          "Tariq visits the public Merchant Portal landing page to preview how Libya's payment rails work and test exact LYD fee calculations before registering Al-Noor Tech LLC. Here you verify the public simulator, decimal fee math, maintenance banner, full registration and email verification flow, login with 2FA, password reset, Google sign-in, and session cookie + CSRF protection.",
        portal: "merchant-front",
        routePath: "/",
        persona: "Merchant Founder (Al-Noor Tech)",
        requiredAuthorities: [],
        estimatedMinutes: 18,
        beforeYouStart: [
          "Confirm your target deployed environment (`{{serverHost}}`) is configured in UAT Studio Run Settings and have your provisioned Merchant, Admin (Maker), and Admin (Checker) credentials ready.",
          "Open your configured email inbox (`{{maildev}}` or your environment's SMTP inbox) in a separate browser tab so you can read verification emails, password-reset links, and OTP codes immediately.",
          "Open an incognito/private browser window at `{{merchantFront}}` (Merchant Portal) so no existing session cookie interferes with public landing and signup flows.",
          "Keep a terminal open ready to run `curl` checks against the Merchant Edge BFF at `{{merchantApi}}`.",
        ],
        glossary: [
          {
            term: "Edge BFF (Backend-for-Frontend)",
            meaning:
              "The public-facing HTTP gateway (`merchant-edge` at `{{merchantApi}}`) that browsers and curl talk to. It enforces cookies, CSRF headers, and rate limits before forwarding requests over encrypted mTLS to the core engine (`{{coreLive}}`).",
          },
          {
            term: "Fee Bearer Mode",
            meaning:
              "Who pays the payment processing fee: `MERCHANT_ABSORBS` (customer pays the sticker price, fee deducted from merchant), `PAYER_SURCHARGE` (fee added on top for the customer), or `SPLIT` (shared between both).",
          },
          {
            term: "LYD & Dirhams",
            meaning:
              "Libyan Dinars use 3 decimal places (1 LYD = 1,000 dirhams, e.g., `125.750 LYD`). All money math uses exact decimal arithmetic, never floating-point numbers.",
          },
          {
            term: "CSRF Header (`x-pg-csrf: 1`)",
            meaning:
              "A custom HTTP header required on every state-changing request (`POST`/`PUT`/`DELETE`) when using browser session cookies, blocking cross-site request forgery attacks.",
          },
          {
            term: "HttpOnly Session Cookie",
            meaning:
              "A browser cookie that JavaScript cannot read (`document.cookie` cannot see it), protecting login sessions from cross-site scripting (XSS) theft.",
          },
        ],
        learning: {
          whyItExists:
            "Public signup and sign-in pages are the outermost security perimeter of the Merchant Portal. They must explain fees clearly to Libyan businesses while stopping CSRF attacks, password enumeration, and legacy identity-bypass endpoints.",
          underTheHood:
            "Browser traffic enters through `merchant-edge` (`{{merchantApi}}`), which validates the HttpOnly session cookie and requires `x-pg-csrf: 1` on mutations before proxying over mTLS 1.3 to `core-rs`. The core engine handles bcrypt cost-12 password hashing, cryptographically random verification/MFA tokens, explicit session-expiry clock checks, and Google OAuth exchange verification.",
          keyInvariants: [
            "Landing-page fee previews compute exact decimal totals (never IEEE-754 floating-point drift like `.0000000001`).",
            "The retired endpoint `POST /api/v1/merchant/auth/verify-identity` permanently returns HTTP `410` with code `IDENTITY_VERIFICATION_RETIRED`.",
            "When authenticating with an HttpOnly session cookie, every `POST`/`PUT`/`DELETE` request missing `x-pg-csrf: 1` is blocked with HTTP `403` before reaching the core engine.",
            "The maintenance mode banner reads public runtime status safely without requiring login or exposing internal admin details.",
          ],
          guideRefs: ["book-1-chapter-1.1", "book-1-chapter-1.2", "book-9-chapter-9.1"],
          academyRefs: ["m1", "m2", "m4"],
          watchOutFor: [
            "Always send API checks to `{{merchantApi}}` (the Merchant Edge BFF), not directly to `{{coreLive}}` (which requires internal server-side mTLS client certificates).",
            "If you toggle platform maintenance mode during check 3, remember to turn it back off before continuing to signup.",
          ],
        },
        checks: [
          {
            id: "act05-s01-c01",
            kind: "UI_BUTTON",
            label: "Interactive 5-rail payment simulator on the public landing page",
            detail:
              "Verify the interactive payment flow preview on the Merchant Portal home page switches cleanly across all 5 Libyan payment rails in both English and Arabic.",
            howTo: [
              "Open `{{merchantFront}}/` in an incognito browser window and open DevTools (`F12` → Console tab).",
              "Locate the interactive payment rail simulator in the hero section near the top of the page.",
              "Click each of the 5 payment rails one by one: Sadad, Edfali, Moamalat, LYPay, and MobiCash.",
              "Click the language switcher (`EN` / `AR`) in the top navigation bar and repeat clicking through the rails in Arabic (RTL layout).",
            ],
            expectedOutcome:
              "Each rail updates the simulated payment steps and status timeline cleanly in both English (LTR) and Arabic (RTL) with zero console errors or untranslated keys.",
          },
          {
            id: "act05-s01-c02",
            kind: "UI_BUTTON",
            label: "Exact LYD decimal fee calculator across all 3 fee-bearer modes",
            detail:
              "Verify the public fee calculator computes exact Libyan Dinar amounts (3 decimal places, 1 LYD = 1,000 dirhams) with zero floating-point rounding drift.",
            howTo: [
              "Scroll down on `{{merchantFront}}/` to the interactive Fee Calculator section.",
              "Type `125.750` into the transaction amount field.",
              "Select `MERCHANT_ABSORBS` (Merchant Pays Fee) and note the Payer Total, Gateway Fee, Platform Fee, and Merchant Net amounts.",
              "Switch to `PAYER_SURCHARGE` (Customer Pays Fee), then to `SPLIT` (Shared Fee), verifying the numbers add up cleanly in every mode.",
            ],
            expectedOutcome:
              "Payer total, gateway fee, platform fee, and merchant net reconcile to exact decimal LYD figures in all 3 modes with no floating-point artifacts (like `125.7500000001`).",
          },
          {
            id: "act05-s01-c03",
            kind: "ROUTE",
            label: "Public maintenance banner on landing and login pages",
            detail:
              "Verify the maintenance notice stays hidden during normal operation and displays bilingual advisory text on `/` and `/login` whenever maintenance mode is enabled.",
            howTo: [
              "On `{{merchantFront}}/` and `{{merchantFront}}/login`, confirm no maintenance warning banner appears while the platform is operating normally.",
              "In a second browser window signed into Admin Portal (`{{adminFront}}`) using your provisioned Admin (Maker) account, open System Settings and check (or temporarily toggle) platform maintenance mode if permitted, then reload `{{merchantFront}}/` and `/login`.",
              "Toggle the language switcher (`EN` / `AR`) to inspect both English and Arabic banner copy, then turn maintenance mode back off.",
            ],
            expectedOutcome:
              "No banner appears during normal operation; when maintenance mode is active, a clean bilingual notice displays on `/` and `/login` without crashing public routes or leaking internal diagnostics.",
          },
          {
            id: "act05-s01-c04",
            kind: "API",
            label: "New merchant registration, resend verification, and email verification",
            detail:
              "Register a brand-new founder account for Al-Noor Tech LLC, test resending the verification email, and confirm the verification link activates the email address.",
            howTo: [
              "Navigate to `{{merchantFront}}/register` and fill in name `Tariq Al-Mansouri`, email `tariq.alnoor@example.ly`, and a strong password (e.g., `AlNoor#2026!Pass`), then click Register.",
              "Open the configured email inbox (`{{maildev}}` or your environment's SMTP inbox) and confirm a verification email arrived for `tariq.alnoor@example.ly`.",
              "Back on the verification notice screen, click Resend Verification Email (and click it repeatedly to verify rate-limiting protection triggers cleanly).",
              "Click the newest verification link in the email inbox (opens `/verify-email?token=...`) and wait for confirmation.",
            ],
            expectedOutcome:
              "Registration creates an unverified account, resend delivers a fresh email while honoring rate limits, and visiting the valid verification link marks the email verified.",
          },
          {
            id: "act05-s01-c05",
            kind: "API",
            label: "Password login, 2FA verification, and forgot/reset password flow",
            detail:
              "Verify wrong passwords do not reveal whether an email exists, valid sign-in completes 2FA cleanly, and password reset replaces the old password.",
            howTo: [
              "Go to `{{merchantFront}}/login` and try signing in as `tariq.alnoor@example.ly` with an intentionally wrong password (`WrongPass!123`), then try an unregistered email (`nobody@example.ly`). Compare both error messages.",
              "Sign in with the valid password (or with your provisioned Merchant account for this environment) and complete the 2FA challenge if prompted.",
              "Sign out, click Forgot Password (`/forgot-password`), submit `tariq.alnoor@example.ly`, and open the reset email in the configured email inbox (`{{maildev}}` or your SMTP inbox).",
              "Follow the `/reset-password` link, set a new password (`AlNoor#2026!New`), confirm the old password is now rejected, and sign in with the new password.",
            ],
            expectedOutcome:
              "Wrong-password and unknown-email errors return the same generic failure (no user enumeration); valid login + 2FA issues a session; password reset rotates the hash and invalidates the old password.",
          },
          {
            id: "act05-s01-c06",
            kind: "ROUTE",
            label: "Google OAuth start, callback, and invalid exchange rejection",
            detail:
              "Verify the Google OAuth flow initiates cleanly when configured and rejects tampered or replayed exchange codes on `/auth/google/finish`.",
            howTo: [
              "On `{{merchantFront}}/login`, inspect the Continue with Google button (if Google OAuth is configured in the target environment, click it to observe the redirect to `/api/v1/merchant/auth/google/start`).",
              "Open `{{merchantFront}}/auth/google/finish?code=tampered-invalid-code&state=bad-state` directly in the browser.",
              "Also run the curl command below to test submitting a tampered exchange code directly to the Merchant Edge BFF.",
            ],
            command:
              "curl -k -i -X POST \"{{merchantApi}}/api/v1/merchant/auth/google/exchange\" -H 'Content-Type: application/json' -d '{\"code\":\"tampered-invalid-code\",\"state\":\"bad-state\"}'",
            expectedOutcome:
              "Tampered, expired, or replayed OAuth exchange codes are rejected cleanly with HTTP `400` or `401` and a friendly error screen (never a 500 crash or accidental session).",
          },
          {
            id: "act05-s01-c07",
            kind: "INVARIANT",
            label: "Retired identity-verification endpoint permanently returns HTTP 410",
            detail:
              "Confirm the retired legacy identity-verification endpoint can never be abused as an authentication bypass.",
            howTo: [
              "Run the exact `curl` command below in your terminal against the Merchant Edge BFF (`{{merchantApi}}`).",
              "Inspect the HTTP status line and JSON error code returned in the response body.",
            ],
            command:
              "curl -k -i -X POST \"{{merchantApi}}/api/v1/merchant/auth/verify-identity\" -H 'Content-Type: application/json' -H 'x-pg-csrf: 1' -d '{}'",
            expectedOutcome:
              "Returns HTTP `410 Gone` with error code `IDENTITY_VERIFICATION_RETIRED`.",
          },
          {
            id: "act05-s01-c08",
            kind: "INVARIANT",
            label: "Session cookie mode enforces the `x-pg-csrf: 1` header on mutations",
            detail:
              "Prove that authenticating with an HttpOnly session cookie alone cannot perform a state-changing request unless the `x-pg-csrf: 1` header is also present.",
            howTo: [
              "Have your provisioned Merchant email (`<MERCHANT_EMAIL>`) and password (`<MERCHANT_PASSWORD>`) for the target environment ready.",
              "Run the command below (replacing `<MERCHANT_EMAIL>` and `<MERCHANT_PASSWORD>`) to sign in and save the HttpOnly cookie jar to `/tmp/merchant-cookies.txt`, then send a `POST` request first WITHOUT `x-pg-csrf: 1` and second WITH `x-pg-csrf: 1`.",
              "Compare the HTTP status codes of both requests.",
            ],
            command:
              "curl -k -s -c /tmp/merchant-cookies.txt -X POST \"{{merchantApi}}/api/v1/merchant/auth/login\" -H 'Content-Type: application/json' -d '{\"identifier\":\"<MERCHANT_EMAIL>\",\"password\":\"<MERCHANT_PASSWORD>\"}' >/dev/null && echo '--- WITHOUT CSRF (expect 403) ---' && curl -k -s -o /dev/null -w '%{http_code}\\n' -b /tmp/merchant-cookies.txt -X POST \"{{merchantApi}}/api/v1/merchant/auth/logout\" && echo '--- WITH CSRF (expect 200/204) ---' && curl -k -s -o /dev/null -w '%{http_code}\\n' -b /tmp/merchant-cookies.txt -H 'x-pg-csrf: 1' -X POST \"{{merchantApi}}/api/v1/merchant/auth/logout\"",
            expectedOutcome:
              "The `POST` request without `x-pg-csrf: 1` is blocked with HTTP `403` before reaching the core engine; adding `-H 'x-pg-csrf: 1'` succeeds (`200` or `204`).",
          },
          {
            id: "act05-s01-c09",
            kind: "PARITY",
            label: "Auth response contract, HttpOnly cookie flags, and Authorization forwarding",
            detail:
              "Verify login responses set hardened cookie flags (`HttpOnly`, `SameSite`), check session expiry strictly against the server clock, hash passwords with bcrypt cost 12, and forward explicit `Authorization` headers verbatim.",
            howTo: [
              "Run the `curl -k -i` login command below (replacing `<MERCHANT_EMAIL>` and `<MERCHANT_PASSWORD>`) and inspect the `Set-Cookie` headers and JSON response fields.",
              "Verify the session cookie includes `HttpOnly` and `SameSite` flags and never echoes the password or raw bcrypt hash.",
              "Check that sending an invalid `Authorization: Bearer invalid-token` header to `/api/v1/merchant/auth/me` is forwarded and rejected cleanly with `401`.",
            ],
            command:
              "curl -k -i -X POST \"{{merchantApi}}/api/v1/merchant/auth/login\" -H 'Content-Type: application/json' -d '{\"identifier\":\"<MERCHANT_EMAIL>\",\"password\":\"<MERCHANT_PASSWORD>\"}' && echo '--- BAD BEARER (expect 401) ---' && curl -k -s -o /dev/null -w '%{http_code}\\n' -H 'Authorization: Bearer invalid-token' \"{{merchantApi}}/api/v1/merchant/auth/me\"",
            expectedOutcome:
              "Login sets hardened `HttpOnly` cookies and returns documented user/session JSON; invalid bearer tokens are rejected with HTTP `401`.",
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
          note: "Authentication follows the documented wire contract: the edge forwards any caller `Authorization` header verbatim, MFA and verification tokens use cryptographically random UUIDv4 bytes, session expiry is checked explicitly against the server clock, and passwords are hashed with bcrypt cost 12.",
          deviationIds: ["DEV-014", "DEV-015", "DEV-016", "DEV-082"],
        },
      },
      {
        id: "act05-s02",
        actId: "act-05",
        sceneTitle: "Scene 5.2 · The Five-Step KYB Dossier",
        title: "Merchant Self-Service 5-Step KYB Onboarding Wizard",
        narrative:
          "After verifying email and enrolling 2FA, Tariq opens `/portal/onboarding` to submit Al-Noor Tech LLC's legal profile, beneficial owners (capped at 100% total ownership), commercial registry documents (guarded by magic-byte inspection and a 10 MiB limit), and Libyan settlement bank details—verifying that Step 4 bank saving works reliably (regression check for BUG-06), then submitting, withdrawing, and re-submitting a clean application.",
        portal: "merchant-front",
        routePath: "/portal/onboarding",
        persona: "Merchant Founder (Al-Noor Tech)",
        requiredAuthorities: ["MERCHANT_ONBOARDING_SELF"],
        estimatedMinutes: 18,
        beforeYouStart: [
          "Keep the newly registered `tariq.alnoor@example.ly` account from Scene 5.1 signed in at `{{merchantFront}}` (or register a fresh account if needed; you can clear old onboarding drafts via Data Lab action `Scoped Reset: Onboarding Drafts & KYB Revalidations`).",
          "Have a TOTP authenticator app (or `oathtool` / browser extension) handy so you can enroll 2FA in check 1.",
          "Prepare three synthetic test files in `/tmp` using the command in check 4: a valid PDF, a plain text file disguised as `.pdf`, and an 11 MiB oversized file. Never upload real personal IDs.",
        ],
        glossary: [
          {
            term: "KYB (Know Your Business)",
            meaning:
              "Regulatory verification of a company's legal existence, commercial registration, tax status, and real human owners before allowing it to accept customer money.",
          },
          {
            term: "Beneficial Owner (UBO)",
            meaning:
              "Ultimate Beneficial Owner—any real person who owns or controls 25% or more of the business. Combined ownership across listed owners can never exceed 100%.",
          },
          {
            term: "Magic-Byte Sniffing",
            meaning:
              "Checking the actual first bytes of an uploaded file (e.g., `%PDF-` for PDFs) rather than trusting the `.pdf` filename extension or browser MIME header, blocking disguised scripts or executables.",
          },
          {
            term: "Plane-Scoped Encrypted Object Store (`pgos2`)",
            meaning:
              "The platform's shared encrypted file storage service where uploaded KYB scans are stored as encrypted blobs (never plaintext on disk) and referenced by `storage_object_id`.",
          },
        ],
        learning: {
          whyItExists:
            "Central Bank of Libya PSP rules require complete business identity, beneficial ownership disclosure, authentic document scans, and a verified payout IBAN before a merchant can collect live funds.",
          underTheHood:
            "The wizard persists a draft join request in PostgreSQL, validates UBO ownership totals (`<= 100%`), inspects raw file magic bytes and enforces a 10 MiB cap, encrypts uploaded files into the plane-scoped `pgos2` object vault (legacy `pgos1` is LIVE-only), and queues `KybScanWorker` to run antivirus scanning asynchronously.",
          keyInvariants: [
            "Enrolling 2FA (MFA) is mandatory before an onboarding application can be submitted.",
            "The sum of beneficial owner ownership percentages can never exceed 100%.",
            "KYB document uploads enforce magic-byte verification (PDF/PNG/JPEG only) and a hard 10 MiB size cap regardless of file extension.",
            "Withdrawing a submitted application transitions status cleanly while keeping an immutable audit trail.",
          ],
          guideRefs: ["book-9-chapter-9.1", "book-9-chapter-9.2"],
          academyRefs: ["m4", "lab-kyb-desk"],
          watchOutFor: [
            "BUG-06 regression check: Step 4 (Bank Details) previously lacked a dedicated Save action and omitted bank fields in profile saves. Confirm payout bank fields now save and survive a full page reload.",
            "Use synthetic test PDFs/PNGs only—never upload real passports, national IDs, or bank statements.",
          ],
        },
        checks: [
          {
            id: "act05-s02-c01",
            kind: "INVARIANT",
            label: "2FA (MFA) gate blocks onboarding submission until 2FA is active",
            detail:
              "Confirm a brand-new merchant user cannot submit a KYB application until they enroll TOTP two-factor authentication.",
            howTo: [
              "Sign in at `{{merchantFront}}` as the newly registered `tariq.alnoor@example.ly` user (before enabling 2FA) and open `{{merchantFront}}/portal/onboarding`.",
              "Observe the 2FA requirement gate/banner blocking onboarding submission.",
              "Follow the prompt to enroll TOTP 2FA (scan the QR code or copy the base32 secret into an authenticator app, then enter the 6-digit code).",
              "Reload `{{merchantFront}}/portal/onboarding`.",
            ],
            expectedOutcome:
              "Before 2FA enrollment, submission is blocked with a clear MFA prompt; once 2FA is verified and the page reloads, all 5 onboarding steps unlock.",
          },
          {
            id: "act05-s02-c02",
            kind: "API",
            label: "Step 1 — Business Profile saves and survives full page reload",
            detail:
              "Fill in Al-Noor Tech LLC's legal profile on Step 1, save the draft, and reload the browser to confirm persistence.",
            howTo: [
              "On Step 1 (Business Profile) of `/portal/onboarding`, enter Legal Name `Al-Noor Tech LLC`, Trade Name `Al-Noor Tech`, Commercial Registry `CR-TRI-2026-0041`, Industry/MCC `Electronics & Software`, City `Tripoli`, and contact details.",
              "Click Save / Continue to Step 2 and open DevTools (`F12` → Network tab) to confirm `PUT /api/v1/merchant/onboarding/join-request` returns HTTP `200`.",
              "Press `F5` to reload the browser page and verify Step 1 re-hydrates every saved field from `GET /api/v1/merchant/onboarding/join-request`.",
            ],
            expectedOutcome:
              "All business profile fields save cleanly with HTTP `200` and appear identically after reloading the page.",
          },
          {
            id: "act05-s02-c03",
            kind: "API",
            label: "Step 2 — Beneficial Owners add/delete and 100% ownership cap",
            detail:
              "Add two owners totaling 100%, confirm the server blocks adding a third owner that exceeds 100%, and verify deleting and re-adding an owner works cleanly.",
            howTo: [
              "Move to Step 2 (Beneficial Owners) of `/portal/onboarding`.",
              "Add owner #1: `Tariq Al-Mansouri` with `60%` ownership.",
              "Add owner #2: `Salma Ben-Ali` with `40%` ownership and check that the ownership total displays `100%`.",
              "Try adding owner #3 (`Karim Test`, `10%`) to push the total to `110%` and observe the rejection.",
              "Delete `Salma Ben-Ali`, verify the total drops to `60%`, then re-add `Salma Ben-Ali` at `40%`.",
            ],
            expectedOutcome:
              "Ownership total sums to `100%`, adding a 10% third owner is rejected server-side with HTTP `400`, and deleting/re-adding an owner updates the list cleanly.",
          },
          {
            id: "act05-s02-c04",
            kind: "API",
            label: "Step 3 — KYB document uploads, magic-byte sniffing, and 10 MiB size cap",
            detail:
              "Upload valid PDFs across required document types, then prove disguised text files and files larger than 10 MiB are rejected regardless of filename extension.",
            howTo: [
              "Run the shell command below to create three test files: `/tmp/valid-kyb.pdf` (real PDF header), `/tmp/spoofed.pdf` (plain text disguised as `.pdf`), and `/tmp/too-large.pdf` (11 MiB PDF).",
              "On Step 3 (KYB Documents) of `/portal/onboarding`, upload `/tmp/valid-kyb.pdf` for required document types (such as Commercial Registry, Tax Certificate, and Owner ID Card).",
              "Try uploading `/tmp/spoofed.pdf` and inspect the error response in the UI and Network tab.",
              "Try uploading `/tmp/too-large.pdf` and inspect the size-limit rejection.",
            ],
            command:
              "printf '%%PDF-1.4\\n1 0 obj<<>>endobj\\ntrailer<<>>\\n%%%%EOF\\n' > /tmp/valid-kyb.pdf && echo 'this is plain text not a pdf' > /tmp/spoofed.pdf && { printf '%%PDF-1.4\\n'; dd if=/dev/zero bs=1M count=11 2>/dev/null; } > /tmp/too-large.pdf && ls -lh /tmp/valid-kyb.pdf /tmp/spoofed.pdf /tmp/too-large.pdf",
            expectedOutcome:
              "Valid PDFs upload cleanly and enter `PENDING_SCAN` status; the disguised text `.pdf` fails magic-byte validation (`400`) and the 11 MiB file fails the 10 MiB cap (`400` or `413`).",
          },
          {
            id: "act05-s02-c05",
            kind: "UI_BUTTON",
            label: "Step 4 — Settlement Bank Details persistence (BUG-06 regression check)",
            detail:
              "Fill in Al-Noor Tech's Libyan bank payout details on Step 4 and verify they save reliably and reload without data loss (verifying the fix for BUG-06).",
            howTo: [
              "Navigate to Step 4 (Bank Details) of `/portal/onboarding`.",
              "Enter Bank Name `Jumhouria Bank`, Account Holder `Al-Noor Tech LLC`, and a synthetic Libyan IBAN (e.g., `LY38021000021000012345678`).",
              "Open DevTools (`F12` → Network tab), click Save / Continue, and inspect the `PUT /api/v1/merchant/onboarding/join-request` request payload.",
              "Reload the page (`F5`) and return to Step 4 to confirm all three bank fields remained saved.",
            ],
            expectedOutcome:
              "Step 4 saves cleanly, the `PUT` payload includes all payout bank fields, and reloading preserves them (if a Save button is missing or fields drop on reload, mark FAILED and cite BUG-06).",
          },
          {
            id: "act05-s02-c06",
            kind: "UI_BUTTON",
            label: "Step 5 — Submit application, withdraw draft, and re-submit",
            detail:
              "Submit the completed 5-step application, verify draft fields lock, withdraw it back to editable state, and re-submit so Admin Operations can review it in Scene 5.3.",
            howTo: [
              "On Step 5 (Review & Submit), confirm all checklist sections show green/complete and click Submit Application.",
              "Verify the application status badge changes to `SUBMITTED` and form fields become read-only.",
              "Click Withdraw Application and confirm the withdrawal dialog.",
              "Verify the status updates cleanly, then re-submit the application so Al-Noor Tech LLC is waiting in the Admin Join Requests queue for Scene 5.3.",
            ],
            expectedOutcome:
              "Submitting locks edits and places Al-Noor Tech in the admin review queue; withdrawing transitions cleanly with an audit entry; re-submitting returns it to `SUBMITTED`.",
          },
          {
            id: "act05-s02-c07",
            kind: "UI_BUTTON",
            label: "KYB document replacement upload after admin request",
            detail:
              "Verify that when a compliance reviewer asks for a replacement document, the merchant can upload a new version without erasing the original historical file.",
            howTo: [
              "In Scene 5.4 (or right now using a second tab logged into Admin Portal at `{{adminFront}}/kyb`), open one of Al-Noor Tech's uploaded KYB documents and trigger Request Replacement with a short note.",
              "Return to `{{merchantFront}}/portal/onboarding` (or the KYB notice banner) as Tariq and observe the replacement request prompt.",
              "Upload `/tmp/valid-kyb.pdf` as the replacement document.",
            ],
            expectedOutcome:
              "The replacement links to the prior document record, starts in `PENDING_SCAN`, notifies compliance reviewers, and keeps the previous document intact in history.",
          },
          {
            id: "act05-s02-c08",
            kind: "PARITY",
            label: "Encrypted object-store staging for uploaded KYB files",
            detail:
              "Verify uploaded KYB files are stored as encrypted blobs in the shared object store (referenced by `storage_object_id` / `storage_key`) rather than unencrypted database byte columns.",
            howTo: [
              "Open DevTools (`F12` → Network tab) on `/portal/onboarding` and inspect the JSON response from `GET /api/v1/merchant/onboarding/join-request`.",
              "Confirm each uploaded KYB document entry reports metadata (filename, MIME type, byte size, SHA-256 hash, scan status) and never dumps raw file bytes or encryption keys in the API payload.",
              "Verify in Scene 5.4 that Admin preview decrypts and streams the uploaded PDF cleanly from the encrypted object store.",
            ],
            expectedOutcome:
              "KYB upload responses match the documented JSON schema, blobs stage strictly via the encrypted object store, and no raw ciphertext or keys leak into API responses.",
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
          note: "All onboarding routes and plane-scoped encrypted `pgos2` object-storage staging conform to the documented contract; uploaded document bytes are read exclusively through the object store via `storage_object_id` / `storage_key`.",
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
          "Switching to the Admin Portal, Operations tests creating a white-glove admin-assisted merchant invite (with a one-time invitation token), then reviews Al-Noor Tech's submitted join request: assigning it, editing profile/UBOs/KYB files, running sanctions screening, pausing the SLA clock with Request Information, testing a four-eyes rejection on a test draft, and completing four-eyes approval so Al-Noor Tech becomes an active merchant.",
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
        beforeYouStart: [
          "Open two separate browser profiles or windows at `{{adminFront}}` (Admin Portal): sign in to Window A using your provisioned Admin (Maker) account and Window B using a separate provisioned Admin (Checker) account.",
          "Ensure Al-Noor Tech LLC's application from Scene 5.2 is in `SUBMITTED` status (or create a fresh invite in check 1).",
          "Keep your configured email inbox (`{{maildev}}` or SMTP inbox) open to verify merchant notification emails.",
        ],
        glossary: [
          {
            term: "Maker-Checker (Four-Eyes Governance)",
            meaning:
              "A security rule where the person who proposes a sensitive action (the Maker) can NEVER approve it themselves; a second authorized admin (the Checker) must review and approve it.",
          },
          {
            term: "Safeguard Card",
            meaning:
              "A high-impact confirmation modal that summarizes the blast radius of a dangerous or irreversible action and requires a written reason before submitting.",
          },
          {
            term: "HTTP 202 Accepted (Pending Proposal)",
            meaning:
              "Instead of executing a sensitive action immediately, the server returns `202` to confirm a pending approval proposal was created and is now waiting for a Checker.",
          },
          {
            term: "SLA Pause (`INFO_REQUESTED`)",
            meaning:
              "When Operations asks a merchant for missing details, the internal review countdown pauses so Operations is not penalized while waiting on the merchant.",
          },
        ],
        learning: {
          whyItExists:
            "Activating a merchant grants live access to Libyan payment rails and ledger wallets. Requiring sanctions screening, KYB verification, and two-person approval stops insider collusion and synthetic-merchant fraud.",
          underTheHood:
            "Admin-assisted onboarding generates a one-time invitation token stored only as a cryptographic hash. Approving or rejecting a join request creates a `202` approval proposal (`JOIN_REQUEST`). When the Checker approves, the core engine atomically provisions the Merchant record, default LYD Wallet, primary Application, and Merchant Admin user in one database transaction.",
          keyInvariants: [
            "Maker ≠ Checker is enforced server-side for both Approve and Reject proposals—self-approval always fails with HTTP `403`.",
            "An admin-assisted invitation token is shown exactly once in the creation modal and can never be retrieved again.",
            "Clicking Request Information transitions status to `INFO_REQUESTED` and pauses the review SLA clock.",
            "`JoinRequestExpiryWorker` expires abandoned drafts (30 days) and overdue SLA requests without touching approved merchants.",
          ],
          guideRefs: ["book-2-chapter-2.2", "book-9-chapter-9.1", "book-9-chapter-9.2"],
          academyRefs: ["m3", "m4", "lab-approval-desk"],
          watchOutFor: [
            "Never sign in with the same admin email in both windows—use two distinct provisioned Admin accounts: one as Maker and a separate account as Checker.",
            "Create a throwaway test draft for the Reject check (check 6) so Al-Noor Tech LLC stays available for the Approve check (check 7).",
          ],
        },
        checks: [
          {
            id: "act05-s03-c01",
            kind: "DIALOG",
            label: "Admin-assisted onboarding invite and one-time invitation token modal",
            detail:
              "Create a new merchant join request from the Admin Portal and verify the one-time invitation token appears only once and never reappears after reload.",
            howTo: [
              "In Window A (Admin Maker), open `{{adminFront}}/join-requests` and click New / Admin-Assisted Onboarding (`/join-requests/new`).",
              "Fill in a test partner business (e.g., `Benghazi Test Branch LLC`, founder email `branch.test@example.ly`) and submit the form.",
              "In the One-Time Invitation Token modal that appears, verify the copy button works and copy the token.",
              "Close the modal, reload the page (`F5`), and open the newly created join request detail view (checking the Network response too).",
            ],
            expectedOutcome:
              "The join request is created, the plaintext invitation token appears once in the creation modal, and after reload neither the UI nor the API ever exposes the plaintext token again.",
          },
          {
            id: "act05-s03-c02",
            kind: "ROUTE",
            label: "Join Requests queue filters and reviewer self-assignment",
            detail:
              "Filter the Join Requests queue by status, assignee, and search text, then open Al-Noor Tech's detail view and assign it to yourself.",
            howTo: [
              "In Window A, go to `{{adminFront}}/join-requests`.",
              "Test filtering by Status (`SUBMITTED`), Assignee (`Unassigned`), and Search (`Al-Noor`).",
              "Click Al-Noor Tech LLC to open `/join-requests/:id`.",
              "Click Assign to me and observe the assignee chip and activity/audit feed.",
            ],
            expectedOutcome:
              "Queue filters narrow rows accurately; clicking Assign to me assigns the request to your Admin Maker account and records an audit entry.",
          },
          {
            id: "act05-s03-c03",
            kind: "UI_BUTTON",
            label: "Edit business profile, inspect Screening card, and Retry screening",
            detail:
              "Update a profile detail on the join request, review the sanctions/PEP screening card, and trigger a fresh screening run.",
            howTo: [
              "Inside Al-Noor Tech's `/join-requests/:id` detail page, click Edit Profile, adjust a minor field (such as street address or support phone), and click Save.",
              "Locate the Sanctions & PEP Screening card showing entity and beneficial-owner screening results.",
              "Click Retry screening and wait for the screening summary to refresh.",
            ],
            expectedOutcome:
              "Profile changes persist with a before/after audit diff; Retry screening re-runs sanctions/PEP checks and updates the screening timestamp and verdict.",
          },
          {
            id: "act05-s03-c04",
            kind: "UI_BUTTON",
            label: "Admin-side beneficial owner edits and KYB document upload/preview/review",
            detail:
              "Verify Operations can manage UBOs and upload, preview, accept, reject, or delete unapproved draft KYB files directly inside the join request view.",
            howTo: [
              "In the Beneficial Owners section of `/join-requests/:id`, inspect Tariq (60%) and Salma (40%); test editing a note or adding/removing a 0% test entry if allowed without exceeding 100%.",
              "In the KYB Documents section, upload `/tmp/valid-kyb.pdf` as an admin-supplied document, click Preview to view it inline, and test Accept on Al-Noor Tech's valid documents.",
              "Upload one extra draft document, test Reject (supplying a rejection reason), and test deleting an unapproved draft document.",
            ],
            expectedOutcome:
              "All UBO and KYB actions update the onboarding readiness checklist live while still enforcing the 100% ownership cap and file magic-byte rules.",
          },
          {
            id: "act05-s03-c05",
            kind: "UI_BUTTON",
            label: "7-point Onboarding Checklist and Request Information (SLA pause)",
            detail:
              "Inspect the onboarding checklist and send a Request Information message to the merchant to verify the SLA timer pauses.",
            howTo: [
              "Review the 7-point Onboarding Checklist card on `/join-requests/:id` and verify each completed requirement turns green.",
              "Click Request information, enter a clear message (e.g., `Please confirm your Tripoli branch phone number`), and submit.",
              "Check the status badge, SLA timer indicator, and your configured email inbox (`{{maildev}}` or SMTP inbox) for the merchant notification email.",
              "Have Tariq reply or re-submit from `{{merchantFront}}/portal/onboarding` (or move back to review) so the request is ready for approval in check 7.",
            ],
            expectedOutcome:
              "Status transitions to `INFO_REQUESTED`, the review SLA clock pauses, and the configured email inbox receives a bilingual notice addressed to the merchant.",
          },
          {
            id: "act05-s03-c06",
            kind: "DIALOG",
            label: "Maker Reject proposal via safeguard card returns HTTP 202 pending approval",
            detail:
              "Propose rejecting the throwaway test branch invite from check 1 and confirm the safeguard card creates a pending four-eyes approval rather than rejecting immediately.",
            howTo: [
              "Open the throwaway `Benghazi Test Branch LLC` join request created in check 1 (do NOT reject Al-Noor Tech).",
              "Click Reject to open the Reject Join Request safeguard card.",
              "Confirm the Submit button stays disabled until you type a substantive rejection reason, then enter `Test draft rejection for UAT` and submit.",
              "Open DevTools (`F12` → Network tab) to verify the response status is `202` and check the Pending Approval banner.",
            ],
            expectedOutcome:
              "API returns HTTP `202` creating a pending `JOIN_REQUEST` approval proposal; the join request stays un-rejected until a separate Checker decides.",
          },
          {
            id: "act05-s03-c07",
            kind: "DIALOG",
            label: "Maker Approve proposal, self-approval block, and Checker inline approval",
            detail:
              "Propose activating Al-Noor Tech as Maker, verify Maker cannot approve their own proposal, then approve as Checker to provision the live merchant.",
            howTo: [
              "In Window A (Admin Maker), open Al-Noor Tech LLC's `/join-requests/:id` page, click Approve, review the Approve Join Request safeguard card, enter reason `All KYB documents verified and screening clear`, and submit.",
              "Confirm the response is HTTP `202` and check that Window A does NOT let you approve your own proposal (any direct self-approve API call returns `403`).",
              "Switch to Window B (Admin Checker), open the same `/join-requests/:id` URL, and locate the inline Checker Approve / Reject banner.",
              "Click Approve as Checker, enter a review note, and confirm. Then open `/merchants` in Window B to find the newly provisioned Al-Noor Tech LLC.",
            ],
            expectedOutcome:
              "Maker self-approval is blocked (`403`); Checker approval atomically creates the ACTIVE Al-Noor Tech merchant, default LYD wallet, and primary application.",
          },
          {
            id: "act05-s03-c08",
            kind: "WORKER",
            label: "Automatic expiry of abandoned 30-day drafts and overdue SLAs",
            detail:
              "Verify `JoinRequestExpiryWorker` is active and healthy, configured to expire abandoned drafts older than 30 days and overdue SLA windows without touching active merchants.",
            howTo: [
              "In Window A (Admin Portal), open System → Workers (or query `/api/v1/admin/system/workers` via DevTools) and locate `JoinRequestExpiryWorker`.",
              "Confirm its status is healthy/running with recent heartbeat timestamps and zero unhandled errors.",
              "Verify Al-Noor Tech LLC's newly approved merchant remains ACTIVE and untouched across worker ticks.",
            ],
            expectedOutcome:
              "`JoinRequestExpiryWorker` reports healthy ticks; stale drafts/SLAs transition to `EXPIRED` with audit notices while approved merchants remain completely untouched.",
          },
          {
            id: "act05-s03-c09",
            kind: "PARITY",
            label: "Atomic merchant provisioning and timezone-aware expiry verification",
            detail:
              "Verify that Checker approval provisioned the complete Merchant + default LYD Wallet + primary Application bundle atomically and that the expiry worker honors configured IANA timezones.",
            howTo: [
              "In Admin Portal (`{{adminFront}}/merchants`), open Al-Noor Tech LLC's Merchant 360 page.",
              "Check the Wallets tab and confirm a default `LYD` wallet was created automatically with `0.000 LYD` balance.",
              "Check the Applications tab and confirm a primary application was provisioned automatically alongside the merchant record.",
            ],
            expectedOutcome:
              "Al-Noor Tech LLC has an ACTIVE merchant record, default LYD wallet, and primary application provisioned atomically by the Checker approval with matching audit records.",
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
          note: "Join-request review, four-eyes merchant/wallet/application provisioning, and timezone-aware `JoinRequestExpiryWorker` execution all run natively in `core-rs`.",
        },
      },
      {
        id: "act05-s04",
        actId: "act-05",
        sceneTitle: "Scene 5.4 · The Malware Gate & KYB Forensics",
        title: "Global KYB Document Queue, EICAR AV Quarantine & Expiry Automation",
        narrative:
          "Before leaving onboarding, Compliance audits the global `/kyb` forensics queue—testing all 12 search/filter controls, secure inline document preview, accept/reject review decisions, duplicate SHA-256 detection across merchants, a live EICAR antivirus quarantine drill, and automated 30-day/7-day expiry warnings and grace-period suspension.",
        portal: "admin-front",
        routePath: "/kyb",
        persona: "KYB / Compliance Reviewer (COMPLIANCE)",
        requiredAuthorities: ["KYB_READ", "KYB_REVIEW", "OPERATOR_CASE_READ"],
        estimatedMinutes: 19,
        beforeYouStart: [
          "Sign in to Admin Portal (`{{adminFront}}`) using your provisioned Admin (Maker) / Compliance account and open the KYB Documents section (`/kyb`).",
          "Keep Merchant Portal (`{{merchantFront}}/portal/onboarding`) open in another browser window so you can upload duplicate and EICAR test documents.",
          "Open your configured email inbox (`{{maildev}}` or SMTP inbox) to verify that infected-file notices stay neutral and never leak antivirus engine details.",
        ],
        glossary: [
          {
            term: "EICAR Test String",
            meaning:
              "A completely harmless 68-byte standard test string recognized by every antivirus scanner as simulated malware—safe for verifying quarantine without real viruses.",
          },
          {
            term: "Fail-Closed Antivirus Gate",
            meaning:
              "Documents are never treated as safe until the scanner explicitly returns CLEAN. Unscanned, errored, or infected files cannot be previewed as clean or approved.",
          },
          {
            term: "Duplicate SHA-256 Detection",
            meaning:
              "Comparing the cryptographic fingerprint (SHA-256 hash) of every uploaded file across all merchants to catch fraud rings reusing forged commercial registries.",
          },
          {
            term: "P1 Operator Case",
            meaning:
              "A highest-priority operations alert created automatically by the system (for example `kyb-infected:<document-id>`) requiring immediate human investigation.",
          },
        ],
        learning: {
          whyItExists:
            "Fraud rings often recycle the same forged commercial registry across shell companies or hide malware inside PDF uploads. Global KYB forensics catches duplicate files by hash, quarantines infected uploads fail-closed, and suspends merchants whose mandatory licenses expire.",
          underTheHood:
            "`KybScanWorker` decrypts staged uploads from the plane-scoped `pgos2` object vault (legacy `pgos1` is LIVE-only), scans them via ClamAV (failing closed if the scanner flags malware or errors), quarantines infected blobs, marks the KYB document `REJECTED`, opens P1 operator case `kyb-infected:<id>`, and sends a neutral merchant notice. `KybExpiryWorker` sends 30-day and 7-day expiry reminders and suspends overdue merchants with reason `KYB_EXPIRED`.",
          keyInvariants: [
            "Antivirus scanning is strictly fail-closed: unscanned or infected documents can never be previewed as clean or accepted.",
            "An infected upload opens P1 operator case `kyb-infected:<id>` and sends only a neutral notice to the merchant (never naming the AV engine or signature).",
            "Uploading the exact same file to two different merchants surfaces an immediate Duplicate SHA-256 match panel on `/kyb/:id`.",
            "Expired mandatory KYB documents past their grace period suspend merchant payment intake with reason `KYB_EXPIRED`.",
          ],
          guideRefs: ["book-9-chapter-9.3", "book-12-chapter-12.2"],
          academyRefs: ["m4", "lab-kyb-desk"],
          watchOutFor: [
            "Never put the EICAR test string inside a tracked git repository file—write it only to `/tmp/eicar-test.pdf` and delete it afterward.",
            "Confirm quarantined documents return a blocked/forbidden preview state rather than downloading raw bytes.",
          ],
        },
        checks: [
          {
            id: "act05-s04-c01",
            kind: "ROUTE",
            label: "Global KYB queue with all 12 filter controls",
            detail:
              "Verify every filter on `/kyb` narrows the server-paginated table accurately with matching badge counts.",
            howTo: [
              "Open `{{adminFront}}/kyb` in Admin Portal.",
              "Exercise each of the 12 filter controls one by one: Status, Scan Verdict, Document Type, Owner vs Entity scope, Merchant, Join Request, Expiry Window, Duplicate Hash Flag, Revalidation Status, Uploaded Date Range, Reviewer, and Free-text Search.",
              "Reset filters between combinations and confirm table rows and total counts update smoothly without console errors.",
            ],
            expectedOutcome:
              "Every one of the 12 filters queries the server cleanly, updates row counts and status badges accurately, and resets cleanly.",
          },
          {
            id: "act05-s04-c02",
            kind: "DIALOG",
            label: "Secure inline document viewer on `/kyb/:id`",
            detail:
              "Open a clean PDF and image document in `/kyb/:id` and verify decrypted streaming headers and viewer controls.",
            howTo: [
              "Click a CLEAN PDF document from `/kyb` to open `/kyb/:id`.",
              "Open DevTools (`F12` → Network tab) and inspect the `GET /api/v1/admin/kyb/:id/content` response headers.",
              "Test the inline viewer's zoom, page navigation, and download controls, then repeat with an uploaded PNG/JPEG image if present.",
            ],
            expectedOutcome:
              "The decrypted file renders inside the secure viewer, and the response includes `X-Content-Type-Options: nosniff` and safe `Content-Disposition` headers.",
          },
          {
            id: "act05-s04-c03",
            kind: "DIALOG",
            label: "KYB Review dialog — Accept and Reject decisions",
            detail:
              "Verify a compliance reviewer can accept a clean document with an expiry date or reject a document with a mandatory rejection reason.",
            howTo: [
              "On `/kyb/:id` for a clean pending document, click Review to open the review dialog.",
              "Select Accept, enter a future expiry date (e.g., 1 year from today) and reviewer note `Verified against Tripoli CR registry`, and save.",
              "Open a second test document, click Review, select Reject, verify you cannot submit without a reason, enter `Blurry scan — please re-upload`, and save.",
            ],
            expectedOutcome:
              "Accept and Reject update the document status, record `reviewedAt`, write an audit log entry, and refresh merchant onboarding readiness immediately.",
          },
          {
            id: "act05-s04-c04",
            kind: "INVARIANT",
            label: "Duplicate SHA-256 hash matches across merchants",
            detail:
              "Upload the exact same byte-for-byte PDF to two different join requests or merchants and confirm the duplicate hash alert links them together.",
            howTo: [
              "Ensure `/tmp/valid-kyb.pdf` (from Scene 5.2) is uploaded to Al-Noor Tech's application.",
              "Upload the exact same `/tmp/valid-kyb.pdf` file to a second join request (such as the `Benghazi Test Branch LLC` draft from Scene 5.3).",
              "Open either document in `{{adminFront}}/kyb/:id` and scroll to the Duplicate SHA-256 Hash Matches panel.",
            ],
            expectedOutcome:
              "Both documents display the identical SHA-256 digest and cross-link to each other in the Duplicate Hash Matches panel so reviewers spot reused paperwork immediately.",
          },
          {
            id: "act05-s04-c05",
            kind: "DIALOG",
            label: "KYB Action dialog — Request Replacement and Request Revalidation",
            detail:
              "Trigger both a replacement request and a periodic revalidation request with a due date and confirm the merchant receives bilingual notice.",
            howTo: [
              "On `/kyb/:id` for an accepted or reviewed document, open the Actions menu and select Request Replacement.",
              "Enter a due date (7 days out) and clear instructions (`Please upload updated 2026 registry`), then submit.",
              "On another accepted document, trigger Request Revalidation with a due date and instructions.",
              "Check the configured email inbox (`{{maildev}}` or SMTP inbox) and the Merchant Portal (`/portal/onboarding`) to confirm both obligations appear without deleting the original historical document.",
            ],
            expectedOutcome:
              "Both replacement and revalidation obligations appear in the merchant portal, bilingual emails arrive in the email inbox, and prior verified documents remain intact.",
          },
          {
            id: "act05-s04-c06",
            kind: "WORKER",
            label: "Fail-closed EICAR antivirus quarantine drill",
            detail:
              "Upload a file containing the harmless EICAR antivirus test string and prove the scanner quarantines it, opens a P1 operator case, and sends a neutral merchant notice.",
            howTo: [
              "Run the command below to generate `/tmp/eicar-test.pdf` containing the standard EICAR antivirus test payload.",
              "Upload `/tmp/eicar-test.pdf` as a KYB document on a test join request (via Merchant Portal `/portal/onboarding` or Admin join-request upload).",
              "Wait a few seconds for `KybScanWorker` to scan the blob, then refresh `/kyb` and `/operator-cases` in Admin Portal.",
              "Check the configured email inbox (`{{maildev}}` or SMTP inbox) for the notice sent to the merchant, then delete `/tmp/eicar-test.pdf`.",
            ],
            command:
              "printf '%%PDF-1.4\\n%s\\n' 'X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*' > /tmp/eicar-test.pdf && ls -l /tmp/eicar-test.pdf",
            expectedOutcome:
              "The blob is quarantined (preview blocked), the KYB document becomes `REJECTED`, P1 operator case `kyb-infected:<id>` opens in `/operator-cases`, and the merchant email states only a neutral upload rejection with zero AV signature names.",
          },
          {
            id: "act05-s04-c07",
            kind: "WORKER",
            label: "KYB expiry automation — 30-day/7-day warnings, `KYB_EXPIRED` suspension, and periodic revalidations",
            detail:
              "Verify `KybExpiryWorker` tracks document expiry milestones, deduplicates notices, suspends merchants past grace with reason `KYB_EXPIRED`, and schedules periodic revalidations.",
            howTo: [
              "In Admin Portal, check System → Workers to verify `KybExpiryWorker` is running with healthy recent ticks.",
              "Run Data Lab action `Backfill Operator Cases` (or inspect seeded expiring KYB fixtures in `/kyb` using the Expiry Window filter) to observe 30-day/7-day warning badges and revalidation tasks.",
              "Verify that any merchant suspended for `KYB_EXPIRED` displays the suspension reason on `/merchants/:id` and cannot accept new live checkouts.",
            ],
            expectedOutcome:
              "30-day and 7-day notices deduplicate cleanly per milestone, merchants past grace suspend with reason `KYB_EXPIRED`, and periodic revalidation items appear in `/kyb`.",
          },
          {
            id: "act05-s04-c08",
            kind: "PARITY",
            label: "Encrypted object-store KYB scanning and quarantine verification",
            detail:
              "Confirm the antivirus scanner reads document bytes strictly from the plane-scoped encrypted `pgos2` object vault, enforces fail-closed quarantine on EICAR, and rejects records missing object-storage references.",
            howTo: [
              "Open the quarantined EICAR document in `{{adminFront}}/kyb/:id` and confirm its scan verdict is `INFECTED` / `QUARANTINED`.",
              "Try calling `GET /api/v1/admin/kyb/:id/content` for the quarantined document (from DevTools or UI) and verify preview/download is refused.",
              "Verify the linked P1 case key in `/operator-cases` follows the exact format `kyb-infected:<document-id>`.",
            ],
            expectedOutcome:
              "Quarantined blobs cannot be downloaded or previewed as clean, the P1 case key matches `kyb-infected:<id>`, and all clean previews decrypt smoothly via the object store.",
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
          note: "`KybScanWorker` reads and decrypts uploaded documents exclusively from the plane-scoped `pgos2` object vault (legacy `pgos1` is LIVE-only) (legacy inline database ciphertext columns were removed); quarantine state, P1 case `kyb-infected:<id>`, and neutral merchant notices match the documented contract.",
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
    subtitle:
      "Configure Al-Noor Tech across the Live Merchant Portal, server-to-server External API, Sandbox Studio & Live Mirror, and Admin Merchant 360 emergency controls.",
    chapterTag: "ACT 06 · COMMERCE & SANDBOX",
    storyPrologue:
      "Now that Al-Noor Tech LLC is an active merchant, Tariq and his lead engineer Rami wire up their storefront: inspecting wallet balances and statements, configuring applications, storing direct gateway credentials safely in the vault, inviting cashiers scoped to one store, minting `pg_live_` and `pg_test_` API tokens, subscribing to signed outbound webhooks, rehearsing everything inside Sandbox Studio, and verifying that Admin Operations can oversee and freeze any wallet or channel from Merchant 360.",
    storyEpilogue:
      "Al-Noor Tech's commerce setup is wired across both LIVE and SANDBOX environments with strict token-prefix routing, HMAC-signed webhooks, closed team permissions, and verified admin kill switches. Active frontend bugs (BUG-02, BUG-03, BUG-05) and resolved regression checks (BUG-01) have been clearly verified.",
    personas: [
      "Merchant Admin (Al-Noor Tech)",
      "Merchant Developer (Rami)",
      "Admin Operations Maker",
      "Admin Operations Checker",
    ],
    estimatedMinutes: 85,
    steps: [
      {
        id: "act06-s01",
        actId: "act-06",
        sceneTitle: "Scene 6.1 · Live Merchant Control Room",
        title: "Merchant Live Portal — Dashboard, Wallets, Applications, Credentials & Team",
        narrative:
          "Tariq logs into the activated Merchant Portal to inspect dashboard metrics across timeframes, review wallet balances and statements, configure Al-Noor Tech's webstore application (splitting immediate edits from two-person governed edits), store write-only direct bank credentials, and invite an application-scoped cashier while verifying BUG-01 and BUG-03.",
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
        beforeYouStart: [
          "Confirm your target deployed environment (`{{serverHost}}`) is configured in UAT Studio Run Settings and have your provisioned Merchant credentials ready.",
          "Sign in to Merchant Portal (`{{merchantFront}}/login`) using your provisioned active Merchant account (or the activated Al-Noor Tech account from Act 5).",
          "Open your configured email inbox (`{{maildev}}` or SMTP inbox) in another tab so you can accept the cashier team invite in check 5.",
          "Open browser DevTools (`F12` → Network tab) before starting check 1 so you can inspect API query parameters and HTTP status codes.",
        ],
        glossary: [
          {
            term: "Write-Only Vault Credentials (`MERCHANT_DIRECT`)",
            meaning:
              "When a merchant enters their own bank API keys, the gateway encrypts them immediately. Future reads return only masked fingerprints—plaintext secrets can never be read back.",
          },
          {
            term: "Descriptive vs Sensitive Application Edit",
            meaning:
              "Safe changes like a support email apply immediately (`200 OK`); money- or security-sensitive changes like allowed payment rails or callback domains return `202` and wait for admin approval.",
          },
          {
            term: "Closed Authority Catalogue",
            meaning:
              "Every staff/team permission must come from a fixed list of known codes. Wildcard permissions like `*` or invented strings are always rejected with `400`.",
          },
          {
            term: "Application Scoping (`appScopeIds`)",
            meaning:
              "Restricting a cashier or staff login to specific applications (for example, 'Tripoli Counter 1' only) so they get `403 Forbidden` on any other store's links or transactions.",
          },
        ],
        learning: {
          whyItExists:
            "Merchants need daily self-service for balances, statements, credentials, and cashiers—while high-risk changes that affect fees, rails, or payout routing still require platform governance.",
          underTheHood:
            "Dashboard cards query daily summary read models by period; wallets aggregate sharded ledger balances and immutable monthly statements; direct gateway secrets encrypt via the core KMS envelope; team permissions validate against a strict server-side enum.",
          keyInvariants: [
            "Sensitive application edits return HTTP `202` and do not take effect until an admin Maker-Checker approval completes.",
            "Direct bank credentials are strictly write-only—no UI or API response ever returns the saved secret in plaintext.",
            "Team invites enforce closed role/authority sets (`MERCHANT_ADMIN`, `STAFF`, `CASHIER`) and reject wildcard `*`.",
            "Application-scoped cashiers receive HTTP `403` when requesting links, POS terminals, or payments outside their assigned `appScopeIds`.",
          ],
          guideRefs: ["book-2-chapter-2.1", "book-3-chapter-3.1", "book-9-chapter-9.4"],
          academyRefs: ["m2", "m4"],
          watchOutFor: [
            "BUG-03 (active known bug): Switching `/portal/dashboard` to `today` vs `last_7d|last_30d|last_90d` may send a period value that disagrees with the backend summary filter—record exactly what you observe.",
            "BUG-01 (resolved regression check): `/portal/wallets` previously sent a 404 request to `/options/applications`. Confirm no 404 appears in the Network tab.",
          ],
        },
        checks: [
          {
            id: "act06-s01-c01",
            kind: "API",
            label: "Dashboard timeframe selector check (`today` vs 7/30/90 days — BUG-03)",
            detail:
              "Toggle every timeframe option on the Merchant Dashboard and inspect the backend KPI request to verify or document BUG-03.",
            howTo: [
              "Open `{{merchantFront}}/portal/dashboard` with DevTools (`F12` → Network tab) open.",
              "Click the timeframe selector and switch across `Today`, `Last 7 Days`, `Last 30 Days`, and `Last 90 Days`.",
              "Inspect the `GET /api/v1/merchant/dashboard?period=...` request URL, status code, and returned KPI totals for each option.",
            ],
            expectedOutcome:
              "Every timeframe returns HTTP `200` with matching period totals (if `period=today` returns an error or mismatches the backend summary filter, record the exact response under BUG-03).",
          },
          {
            id: "act06-s01-c02",
            kind: "API",
            label: "Wallets list, BUG-01 regression check, monthly statements, and live balance refresh",
            detail:
              "Verify the Wallets page loads with zero 404 dropdown calls (BUG-01), displays monthly statements, and refreshes live balances on demand.",
            howTo: [
              "Open `{{merchantFront}}/portal/wallets` while watching the DevTools Network tab.",
              "Confirm there are no `404` requests (specifically checking that `/options/applications` no longer 404s per BUG-01).",
              "Open a wallet, switch to the Statements tab to verify statement rows load cleanly.",
              "Click Refresh live balance and confirm the balance request returns HTTP `200` with exact 3-decimal LYD figures.",
            ],
            expectedOutcome:
              "Zero 404 network errors occur on page load, monthly statements list cleanly, and Refresh live balance updates the exact sharded wallet balance.",
          },
          {
            id: "act06-s01-c03",
            kind: "UI_BUTTON",
            label: "Application edits — immediate descriptive edit vs HTTP 202 governed sensitive edit",
            detail:
              "Verify safe descriptive edits apply immediately while sensitive policy/rail/callback edits queue for admin approval with HTTP 202.",
            howTo: [
              "Navigate to `{{merchantFront}}/portal/applications` and open your primary application.",
              "Edit a descriptive field (such as display name or support email) and click Save; confirm HTTP `200` and immediate update.",
              "Next, propose a sensitive edit (such as adding a callback domain, changing allowed rails, or changing fee-bearer mode) and click Save.",
              "Check the Network tab for HTTP `202` and verify the UI displays a Pending Approval badge.",
            ],
            expectedOutcome:
              "The descriptive edit saves immediately (`200 OK`); the sensitive edit returns HTTP `202` and displays a Pending Approval indicator without mutating live settings yet.",
          },
          {
            id: "act06-s01-c04",
            kind: "DIALOG",
            label: "Direct gateway credentials creation and write-only secret redaction",
            detail:
              "Save a `MERCHANT_DIRECT` bank credential set and prove the secret can never be read back in the UI or network payload.",
            howTo: [
              "Open `{{merchantFront}}/portal/credentials` and click Add Credential (or Configure Direct Credentials).",
              "Choose a rail/gateway, enter a fake API key (`demo_key_123`) and fake secret (`super_secret_never_show_999`), and click Save.",
              "Reload the page (`F5`) with DevTools Network tab open.",
              "Inspect both the rendered screen and the `GET /api/v1/merchant/credentials` JSON response body for the string `super_secret_never_show_999`.",
            ],
            expectedOutcome:
              "The credential saves cleanly, the UI displays only a masked fingerprint/key version, and `super_secret_never_show_999` never appears in the DOM or network JSON.",
          },
          {
            id: "act06-s01-c05",
            kind: "UI_BUTTON",
            label: "Team roles (`MERCHANT_ADMIN`, `STAFF`, `CASHIER`) and single-app scoping",
            detail:
              "Invite a Staff user and a Cashier restricted to a single application, then sign in as the cashier to confirm strict app isolation.",
            howTo: [
              "Open `{{merchantFront}}/portal/team` and invite a `STAFF` user (`staff.alnoor@example.ly`).",
              "Invite a `CASHIER` user (`cashier.alnoor@example.ly`) and assign `appScopeIds` to only ONE application (create a second app first if only one exists).",
              "Open your configured email inbox (`{{maildev}}` or SMTP inbox), accept the cashier invitation in an incognito browser window, and sign in as the cashier.",
              "Confirm the cashier sees only their scoped app's POS/links and receives `403 Forbidden` if attempting to view another application's resources.",
            ],
            expectedOutcome:
              "Both roles invite cleanly; the scoped cashier can work inside their assigned application and is blocked (`403`) from accessing any other application.",
          },
          {
            id: "act06-s01-c06",
            kind: "INVARIANT",
            label: "Closed authority catalogue rejects wildcard `*` and unknown permissions",
            detail:
              "Prove the backend rejects any API request attempting to grant wildcard `*` or unregistered permission codes to a team member.",
            howTo: [
              "Sign in with your provisioned Merchant account (`<MERCHANT_EMAIL>`) and save the session cookie jar (or copy the cookie/header from DevTools).",
              "Run the `curl` command below (replacing `<MERCHANT_EMAIL>` and `<MERCHANT_PASSWORD>`) to attempt creating a team invite with `\"authorities\":[\"*\"]`.",
              "Inspect the HTTP status code and validation error response.",
            ],
            command:
              "curl -k -s -c /tmp/m-auth.txt -X POST \"{{merchantApi}}/api/v1/merchant/auth/login\" -H 'Content-Type: application/json' -d '{\"identifier\":\"<MERCHANT_EMAIL>\",\"password\":\"<MERCHANT_PASSWORD>\"}' >/dev/null && curl -k -i -b /tmp/m-auth.txt -X POST \"{{merchantApi}}/api/v1/merchant/team\" -H 'Content-Type: application/json' -H 'x-pg-csrf: 1' -d '{\"email\":\"wildcard.test@example.ly\",\"name\":\"Wildcard Test\",\"role\":\"STAFF\",\"authorities\":[\"*\"]}'",
            expectedOutcome:
              "Server rejects the request with HTTP `400 Bad Request` validation error; wildcard `*` or unknown authority strings can never be stored.",
          },
          {
            id: "act06-s01-c07",
            kind: "PARITY",
            label: "Malformed UUID path parameters return clean HTTP 400/404 instead of 500",
            detail:
              "Confirm requesting a non-UUID wallet or application ID returns a structured 400/404 error rather than an unhandled 500 server crash.",
            howTo: [
              "Using the `/tmp/m-auth.txt` session cookie from check 6, run the `curl` command below against `/wallets/not-a-uuid` and `/applications/not-a-uuid`.",
              "Verify both return clean JSON errors with status `400` or `404` (never `500`).",
            ],
            command:
              "curl -k -i -b /tmp/m-auth.txt \"{{merchantApi}}/api/v1/merchant/wallets/not-a-uuid\" && echo '' && curl -k -i -b /tmp/m-auth.txt \"{{merchantApi}}/api/v1/merchant/applications/not-a-uuid\"",
            expectedOutcome:
              "Both endpoints return typed HTTP `400` or `404` JSON errors (never HTTP `500`), while valid IDs return the documented wallet/application payloads.",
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
          note: "Live portal commerce routes conform to the documented API contract. Invalid UUID path parameters are validated up front and return typed HTTP `400`/`404` responses rather than generic `500` errors.",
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
          "Rami wires Al-Noor Tech's backend server to the gateway: minting one-time `pg_live_` and `pg_test_` API tokens with IP CIDR allowlists, creating Standard Webhooks endpoints with `whsec_` signing secrets, verifying HMAC `v1,<hmac>` signatures on delivered test events, and calling the External Server-to-Server API to prove plane isolation (`pg_test_` vs `pg_live_`) and strict scope enforcement.",
        portal: "merchant-front",
        routePath: "/portal/developers/tokens",
        persona: "Merchant Developer (Rami)",
        requiredAuthorities: ["MERCHANT_API_TOKEN_MANAGE", "MERCHANT_WEBHOOK_MANAGE"],
        estimatedMinutes: 22,
        beforeYouStart: [
          "Sign in to Merchant Portal (`{{merchantFront}}`) using your provisioned Merchant account and open Developers → API Tokens (`/portal/developers/tokens`).",
          "Keep a scratchpad ready to paste your one-time `pg_live_...`, `pg_test_...`, and `whsec_...` secrets—they are shown only once at creation time.",
          "For check 3–5 (webhook signature verification), have a reachable test webhook receiver endpoint ready (or inspect a sandbox test delivery).",
        ],
        glossary: [
          {
            term: "Token Prefix Routing (`pg_live_` vs `pg_test_`)",
            meaning:
              "Every API key starts with `pg_live_` (routes strictly to LIVE production data) or `pg_test_` (routes strictly to SANDBOX test data), making it impossible for a staging server to charge real customers.",
          },
          {
            term: "Standard Webhooks (`v1,<hmac>`)",
            meaning:
              "An open webhook signing standard using three headers (`webhook-id`, `webhook-timestamp`, `webhook-signature`) signed with HMAC-SHA256 using your `whsec_` secret so your server can prove an event truly came from the gateway.",
          },
          {
            term: "IP CIDR Allowlist",
            meaning:
              "A list of allowed server IP ranges (e.g., `198.51.100.0/24`) attached to an API token so stolen keys cannot be used from unauthorized IP addresses.",
          },
          {
            term: "SSRF Protection",
            meaning:
              "Server-Side Request Forgery protection: live outbound webhooks refuse private/loopback URLs like `http://127.0.0.1` or `http://169.254.169.254` so nobody can trick the gateway into probing internal servers.",
          },
        ],
        learning: {
          whyItExists:
            "Server-to-server integrations must never rely on browser redirects or permanent master keys. Scoped revocable tokens, IP allowlists, and cryptographically signed webhooks keep automated commerce secure.",
          underTheHood:
            "`merchant-edge` inspects the `pg_live_` / `pg_test_` prefix to route External API requests to Core Live (`{{coreLive}}`) or Core Sandbox (`{{coreSandbox}}`). Tokens are stored only as SHA-256 hashes. `MerchantWebhookWorker` signs each outbound delivery using `HMAC-SHA256(base64Decode(whsec_), \"<id>.<timestamp>.<rawBody>\")`.",
          keyInvariants: [
            "Plaintext API tokens (`pg_live_` / `pg_test_`) and webhook secrets (`whsec_`) appear exactly once at creation or rotation.",
            "`pg_test_` tokens can only create/read `sbx_*` sandbox links and `pg_live_` tokens can only create/read `pl_*` live links.",
            "Calling an endpoint without the required token scope fails closed with HTTP `403` and code `API_TOKEN_SCOPE_VIOLATION`.",
            "Revoking an API token invalidates it immediately with HTTP `401`.",
          ],
          guideRefs: ["book-4-chapter-4.2", "book-5-chapter-5.3"],
          academyRefs: ["m2", "m5"],
          watchOutFor: [
            "BUG-05 (active known bug): On `/portal/developers/tokens`, inspect whether the IP allowlist enable toggle is missing from the UI and whether scope hints display dots (e.g., `links.write`) instead of colons (`links:write`). Record what you see.",
            "Do not lose the `pg_test_` and `pg_live_` tokens you mint in check 1—you will reuse them in checks 2, 6, and 7.",
          ],
        },
        checks: [
          {
            id: "act06-s02-c01",
            kind: "DIALOG",
            label: "Create `pg_live_` and `pg_test_` API tokens + BUG-05 UI inspection",
            detail:
              "Mint one Live token and one Sandbox token, verify one-time secret display, and check the form for BUG-05 (missing IP allowlist toggle and dot-vs-colon scope hints).",
            howTo: [
              "Open `{{merchantFront}}/portal/developers/tokens` and click Create Token.",
              "Inspect the form for BUG-05: check whether an IP Allowlist Enable toggle exists and whether scope hints show dot notation vs colon notation.",
              "Create a LIVE token with link create/read/cancel scopes, copy the `pg_live_...` secret from the one-time modal, and close the modal.",
              "Create a SANDBOX token with the same scopes, copy the `pg_test_...` secret, then reload the page (`F5`) and confirm neither plaintext secret can ever be viewed again.",
            ],
            expectedOutcome:
              "Both tokens display plaintext once with a copy button and show only masked prefixes after reload; any BUG-05 UI discrepancy is explicitly recorded in your check notes.",
          },
          {
            id: "act06-s02-c02",
            kind: "API",
            label: "IP CIDR allowlist restriction and immediate token revocation",
            detail:
              "Attach an IPv4 CIDR allowlist to a test token, verify disallowed caller IPs fail, then revoke the token and verify immediate HTTP 401 rejection.",
            howTo: [
              "Mint a throwaway `pg_test_` token (`$REVOKE_TOKEN`) and copy its token ID (`$TOKEN_ID`).",
              "Call `PUT /api/v1/merchant/developers/tokens/$TOKEN_ID/ips` (via UI or API) with an allowlist that excludes your current caller IP (e.g., `[\"203.0.113.0/24\"]`) and test calling `/api/v1/external/links` with `$REVOKE_TOKEN`.",
              "Update the allowlist to include your caller IP (`<YOUR_IP>/32`, or disable restriction) and confirm the call succeeds.",
              "Click Revoke on that token in `/portal/developers/tokens`, then re-run the `GET /api/v1/external/links` curl call.",
            ],
            command:
              "curl -k -i -H 'Authorization: Bearer <REVOKE_TOKEN>' \"{{merchantApi}}/api/v1/external/links\"",
            expectedOutcome:
              "Requests from disallowed IPs are blocked; revoking the token immediately causes subsequent External API calls to fail with HTTP `401`.",
          },
          {
            id: "act06-s02-c03",
            kind: "DIALOG",
            label: "Create outbound webhook endpoint, capture `whsec_`, and verify SSRF guard",
            detail:
              "Register a webhook endpoint on `/portal/developers/webhooks`, save the one-time `whsec_` signing secret, and verify private/loopback URLs are rejected in live mode.",
            howTo: [
              "Open `{{merchantFront}}/portal/developers/webhooks` and click Add Endpoint.",
              "First try entering a private/loopback URL like `http://127.0.0.1:9999/hook` or `http://169.254.169.254/latest/meta-data` in LIVE mode and verify SSRF protection rejects it.",
              "Next enter a valid HTTPS webhook URL (e.g., `https://example.com/webhooks/alnoor` or a test webhook collector URL), select payment event topics (`payment.succeeded`, `payment.failed`), and click Save.",
              "Copy the one-time `whsec_...` signing secret from the confirmation modal, reload the page, and confirm the secret is no longer visible.",
            ],
            expectedOutcome:
              "SSRF-unsafe private/loopback URLs are rejected in live mode; the valid HTTPS endpoint registers cleanly and displays its `whsec_` signing secret exactly once.",
          },
          {
            id: "act06-s02-c04",
            kind: "UI_BUTTON",
            label: "Rotate webhook secret, send test event, filter deliveries, and redeliver",
            detail:
              "Exercise full webhook lifecycle controls: secret rotation, test-event dispatch, delivery log filtering, and manual redelivery.",
            howTo: [
              "Open the webhook endpoint created in check 3 on `/portal/developers/webhooks`.",
              "Click Rotate Secret, confirm the dialog, and save the new one-time `whsec_...` signing secret.",
              "Click Send Test Event and wait 2–3 seconds for the delivery row to appear in the Deliveries log table.",
              "Filter Deliveries by status and event type, then click Redeliver on a delivery row and observe a fresh attempt entry.",
            ],
            expectedOutcome:
              "Secret rotation issues a fresh `whsec_`, Send Test Event creates a delivery record showing HTTP status and latency, filters narrow logs accurately, and Redeliver queues a new attempt.",
          },
          {
            id: "act06-s02-c05",
            kind: "INVARIANT",
            label: "Verify Standard Webhooks `v1,<hmac>` signature byte-for-byte",
            detail:
              "Independently compute the Standard Webhooks HMAC-SHA256 signature on a delivered test event and prove it matches the `webhook-signature` header.",
            howTo: [
              "Capture the `webhook-id`, `webhook-timestamp`, `webhook-signature`, and exact raw JSON body from a test delivery (either via your test webhook receiver or by inspecting a sandbox test delivery).",
              "Run the Bun verification one-liner below, substituting your `whsec_...` secret, headers, and raw body.",
              "Compare the computed `v1,<base64>` string against the received `webhook-signature` header.",
            ],
            command:
              "bun -e 'const crypto=require(\"node:crypto\"); const secret=\"<WHSEC_SECRET>\".replace(/^whsec_/,\"\"); const id=\"<WEBHOOK_ID>\"; const ts=\"<WEBHOOK_TS>\"; const body=`<RAW_JSON_BODY>`; const sig=\"v1,\"+crypto.createHmac(\"sha256\",Buffer.from(secret,\"base64\")).update(`${id}.${ts}.${body}`).digest(\"base64\"); console.log(\"computed:\", sig);'",
            expectedOutcome:
              "The computed `v1,<base64>` HMAC signature matches the delivered `webhook-signature` header byte-for-byte.",
          },
          {
            id: "act06-s02-c06",
            kind: "API",
            label: "External S2S API link create/list/cancel & strict Live vs Sandbox plane routing",
            detail:
              "Call the External Server-to-Server API with both `pg_test_` and `pg_live_` tokens to prove each prefix creates and reads strictly inside its own plane.",
            howTo: [
              "Run the command below with your `pg_test_` token to create a sandbox link (`sbx_*`), list links, and cancel it.",
              "Repeat with your `pg_live_` token to confirm it creates a live link (`pl_*`) and lists only live links.",
              "Attempt to fetch or cancel the `sbx_*` link key using the `pg_live_` token (and vice versa) and confirm cross-plane lookups return `404`.",
            ],
            command:
              "curl -k -s -X POST \"{{merchantApi}}/api/v1/external/links\" -H 'Authorization: Bearer <PG_TEST_TOKEN>' -H 'Content-Type: application/json' -d '{\"amount\":\"25.000\",\"currency\":\"LYD\",\"description\":\"UAT S2S Test Link\",\"feeBearer\":\"MERCHANT_ABSORBS\"}' && echo '' && curl -k -s -H 'Authorization: Bearer <PG_TEST_TOKEN>' \"{{merchantApi}}/api/v1/external/links\"",
            expectedOutcome:
              "`pg_test_` creates `sbx_*` links and `pg_live_` creates `pl_*` links; listing and cancelling stay strictly isolated per plane, and cross-plane lookups return HTTP `404`.",
          },
          {
            id: "act06-s02-c07",
            kind: "INVARIANT",
            label: "Missing token scope fails closed with `403 API_TOKEN_SCOPE_VIOLATION`",
            detail:
              "Mint a read-only API token and confirm any write call (`POST /api/v1/external/links` or cancel) is refused with HTTP 403.",
            howTo: [
              "On `/portal/developers/tokens`, create a `pg_test_` token granted ONLY read scope (no link write/create scope) and copy it as `<READ_ONLY_TOKEN>`.",
              "Run the `curl` command below attempting to create a payment link with the read-only token.",
              "Inspect the HTTP status code and JSON error code.",
            ],
            command:
              "curl -k -i -X POST \"{{merchantApi}}/api/v1/external/links\" -H 'Authorization: Bearer <READ_ONLY_TOKEN>' -H 'Content-Type: application/json' -d '{\"amount\":\"10.000\",\"currency\":\"LYD\",\"description\":\"Should Fail Scope\"}'",
            expectedOutcome:
              "The request is rejected immediately with HTTP `403 Forbidden` and error code `API_TOKEN_SCOPE_VIOLATION`.",
          },
          {
            id: "act06-s02-c08",
            kind: "PARITY",
            label: "API token prefix/hash format and Standard Webhooks wire verification",
            detail:
              "Confirm newly minted tokens follow the `pg_live_`/`pg_test_` prefix + cryptographically random token format, authenticate cleanly, and produce valid Standard Webhooks signatures.",
            howTo: [
              "Inspect the prefixes of your minted tokens (`pg_live_` for Live, `pg_test_` for Sandbox) and verify each authenticates cleanly on `GET {{merchantApi}}/api/v1/external/links`.",
              "Confirm the verified `v1,<hmac>` signature from check 5 uses base64url/base64 Standard Webhooks formatting (`webhook-id`, `webhook-timestamp`, `webhook-signature`).",
            ],
            expectedOutcome:
              "Token prefixes, SHA-256 verification, plane routing, and Standard Webhooks headers conform 100% to the documented External API contract.",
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
          note: "Token prefix routing, IP CIDR checks, scope enforcement, and Standard Webhooks `v1,<hmac>` signing match the documented contract; token entropy is generated using cryptographically random UUIDv4 bytes.",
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
          "Before touching real dinars, Rami spends an afternoon inside Sandbox Studio: seeding demo fixtures and 20-payment history, manipulating sandbox wallet balances and cash-outs without affecting Live wallets, simulating refunds and won disputes, inspecting test payer accounts, pinging sandbox tokens, and walking all 11 Studio pages plus all 14 Sandbox Live Mirror screens while checking for BUG-02 navigation prefix links.",
        portal: "merchant-front",
        routePath: "/portal/sandbox/overview",
        persona: "Merchant Developer (Rami)",
        requiredAuthorities: ["MERCHANT_SANDBOX_ACCESS"],
        estimatedMinutes: 23,
        beforeYouStart: [
          "Sign in to Merchant Portal (`{{merchantFront}}`) using your provisioned Merchant account.",
          "Note your current LIVE wallet balance on `{{merchantFront}}/portal/wallets` before entering Sandbox Studio so you can prove zero cross-plane contamination.",
          "Open Sandbox Studio from the sidebar or visit `{{merchantFront}}/portal/sandbox/overview`.",
        ],
        glossary: [
          {
            term: "Execution Plane (`LIVE` vs `SANDBOX`)",
            meaning:
              "Two physically isolated core instances and databases: Core Live (`{{coreLive}}`) holds real merchant money, while Core Sandbox (`{{coreSandbox}}`) is a safe playground for testing.",
          },
          {
            term: "Sandbox Studio",
            meaning:
              "An 11-page developer workbench inside Merchant Portal where merchants seed demo data, edit test balances, simulate disputes/refunds, and inspect test payer accounts.",
          },
          {
            term: "Sandbox Live Mirror (`/portal/sandbox/mirror/*`)",
            meaning:
              "A 14-route mirror of the regular Merchant Portal UI pointed strictly at the Sandbox database, displaying a prominent Sandbox Mode banner so developers preview live workflows safely.",
          },
        ],
        learning: {
          whyItExists:
            "Merchants must be able to rehearse payments, refunds, chargeback disputes, cash-outs, and webhook handlers freely without ever risking a single dirham in the LIVE ledger.",
          underTheHood:
            "All `/portal/sandbox/*` traffic routes through `merchant-edge` to Core Sandbox (`{{coreSandbox}}`), backed by a separate PostgreSQL sandbox database. Destructive resets require typing the exact phrase `RESET` to prevent accidental fixture wipes.",
          keyInvariants: [
            "Resetting sandbox data requires typing the exact uppercase confirmation word `RESET`.",
            "Every sandbox wallet mutation (Credit, Debit, Set Exact, Freeze, Simulate Cash-out) is strictly confined to the Sandbox database and never alters LIVE balances.",
            "Every Sandbox Live Mirror route displays a clear Sandbox Mode banner and reads strictly from Sandbox data.",
          ],
          guideRefs: ["book-1-chapter-1.2", "book-11-chapter-11.1"],
          academyRefs: ["m2", "m6"],
          watchOutFor: [
            "BUG-02 (active known bug): Some internal links/breadcrumbs inside Sandbox Studio or Sandbox Mirror omit the `/portal` URL prefix and land on a 404 page—record every broken link URL you find in check 8.",
            "Remember to run Seed Demo again after testing the `RESET` modal in check 1 so checks 2–7 have rich data to inspect.",
          ],
        },
        checks: [
          {
            id: "act06-s03-c01",
            kind: "UI_BUTTON",
            label: "Sandbox Overview — Seed Demo, Seed 20 History, and `RESET` phrase guard",
            detail:
              "Seed demo data and 20-payment history on `/portal/sandbox/overview`, then prove the Reset dialog blocks mismatched text and succeeds only when typing `RESET`.",
            howTo: [
              "Open `{{merchantFront}}/portal/sandbox/overview`.",
              "Click Seed Demo and wait for wallets, apps, and sample links to populate.",
              "Click Seed 20 History and verify 20 historical sandbox payments appear.",
              "Click Reset Sandbox: first type `reset` (lowercase) or `CLEAR` and confirm the confirm button remains disabled; then type exact uppercase `RESET` and confirm.",
              "After reset completes, click Seed Demo and Seed 20 History again so data is ready for checks 2–7.",
            ],
            expectedOutcome:
              "Seed Demo and Seed 20 History populate immediately; Reset rejects any text other than exact `RESET` and cleanly re-initializes the sandbox.",
          },
          {
            id: "act06-s03-c02",
            kind: "DIALOG",
            label: "Sandbox Wallets mutations (Credit, Debit, Set Exact, Cash-out, Freeze/Unfreeze)",
            detail:
              "Exercise all five sandbox wallet controls and confirm your LIVE wallet balance remains completely unchanged.",
            howTo: [
              "Open `{{merchantFront}}/portal/sandbox/wallets` and click a sandbox LYD wallet to open `/portal/sandbox/wallets/:id`.",
              "Run Credit (`+500.000 LYD`), Debit (`-100.000 LYD`), Set Exact (`1250.500 LYD`), Simulate Cash-out (`250.000 LYD`), and toggle Freeze then Unfreeze.",
              "Verify each action updates the sandbox balance and adds a balanced ledger entry in wallet history.",
              "Briefly check `{{merchantFront}}/portal/wallets` (LIVE) and confirm the LIVE balance did not change.",
            ],
            expectedOutcome:
              "All 5 sandbox wallet mutations update sandbox balances and journal entries cleanly while leaving LIVE wallets 100% untouched.",
          },
          {
            id: "act06-s03-c03",
            kind: "ROUTE",
            label: "Sandbox Applications and `sbx_*` Sandbox Links",
            detail:
              "Create and edit a sandbox application and a sandbox payment link, confirming `sbx_*` prefix and exact fee preview.",
            howTo: [
              "Open `{{merchantFront}}/portal/sandbox/applications`, create or edit a sandbox app (e.g., `Al-Noor Sandbox Web`), and save.",
              "Open `{{merchantFront}}/portal/sandbox/links`, create a payment link for `75.500 LYD`, and inspect the generated URL prefix and fee breakdown.",
              "Verify the new link does NOT appear on LIVE `{{merchantFront}}/portal/links`.",
            ],
            expectedOutcome:
              "Sandbox applications save cleanly, links receive the `sbx_*` prefix with accurate decimal fee math, and nothing leaks into the LIVE portal.",
          },
          {
            id: "act06-s03-c04",
            kind: "DIALOG",
            label: "Sandbox Payment detail (all 6 tabs) + Refund + Simulate Dispute + Resolve Won",
            detail:
              "Inspect all 6 detail tabs on a succeeded sandbox payment, then run a refund and a full dispute-to-won simulation.",
            howTo: [
              "Open `{{merchantFront}}/portal/sandbox/payments` and click a `SUCCEEDED` payment to open `/portal/sandbox/payments/:id`.",
              "Click through all 6 tabs: Summary, Timeline/Steps, Ledger, Webhooks, Refunds, and Disputes.",
              "Trigger a partial Refund (e.g., `10.000 LYD`) on one succeeded payment and verify the Ledger and Refunds tabs update.",
              "On another succeeded payment, click Simulate Dispute, then click Resolve Won and verify the dispute status and balanced ledger entries.",
            ],
            expectedOutcome:
              "All 6 tabs load real sandbox data; Refund, Simulate Dispute, and Resolve Won post balanced sandbox ledger entries and queue outbound webhooks.",
          },
          {
            id: "act06-s03-c05",
            kind: "DIALOG",
            label: "Sandbox Test Payer Accounts and Inspect Drawer",
            detail:
              "Inspect the simulated Libyan customer accounts (normal, low balance, daily limit, frozen) and view their movement history.",
            howTo: [
              "Open `{{merchantFront}}/portal/sandbox/accounts`.",
              "Locate seeded test payer accounts (including funded phone `0910000001`, low-balance, daily-limit, and frozen test accounts).",
              "Click Inspect on an account to open the slide-over Inspect Drawer and review its balance, daily limit, status, and recent movements.",
            ],
            expectedOutcome:
              "The Inspect Drawer opens cleanly without clipping and shows accurate balance, daily spending cap, status badges, and recent movements.",
          },
          {
            id: "act06-s03-c06",
            kind: "UI_BUTTON",
            label: "Sandbox API Tokens and `Test Ping` button",
            detail:
              "Verify a `pg_test_` token on `/portal/sandbox/tokens` can ping the Sandbox plane directly from the UI.",
            howTo: [
              "Open `{{merchantFront}}/portal/sandbox/tokens`.",
              "Select an existing `pg_test_` token (or create one if none exists).",
              "Click the Test Ping button and inspect the confirmation response.",
            ],
            expectedOutcome:
              "Test Ping returns HTTP `200`, echoes `SANDBOX` as the confirmed execution plane, and displays round-trip latency.",
          },
          {
            id: "act06-s03-c07",
            kind: "ROUTE",
            label: "Walk all 11 Sandbox Studio pages and all 14 Sandbox Live Mirror routes",
            detail:
              "Visit every Sandbox Studio workbench page and every `/portal/sandbox/mirror/*` screen to verify sandbox data isolation and Sandbox Mode banners.",
            howTo: [
              "Click through all 11 Sandbox Studio pages in the sidebar: Overview, Wallets, Wallet Detail, Applications, Links, Payments, Payment Detail, Test Accounts, Tokens, Webhooks, and Settings/Docs.",
              "Switch into Sandbox Live Mirror (`/portal/sandbox/mirror/...`) and walk through all 14 mirrored portal routes (Dashboard, Wallets, Statements, Cashouts, Applications, Links, POS, Payments/Transactions, Team, Credentials, Tokens, Webhooks, Settings, Onboarding).",
              "Confirm every screen displays the prominent Sandbox Mode banner and zero LIVE production records.",
            ],
            expectedOutcome:
              "All 11 Studio pages and all 14 Mirror routes mount cleanly with sandbox-only data and an unmistakable Sandbox Mode banner.",
          },
          {
            id: "act06-s03-c08",
            kind: "LINK",
            label: "BUG-02 check — detect internal Sandbox/Mirror links missing `/portal` prefix",
            detail:
              "Click inter-page links, breadcrumbs, and table row links inside Sandbox Studio and Live Mirror to verify or catalogue BUG-02.",
            howTo: [
              "While walking the Sandbox Studio and Sandbox Live Mirror screens from check 7, click every breadcrumb, CTA button, and 'View details' table link.",
              "Watch the browser address bar for any link that drops the `/portal` prefix (for example navigating to `/sandbox/...` instead of `/portal/sandbox/...`) and lands on a 404 screen.",
              "List any broken source page + target URL in your test notes under BUG-02.",
            ],
            expectedOutcome:
              "Every broken relative/unprefixed link matching BUG-02 is documented with exact source route and broken href (or all links resolve cleanly inside `/portal/sandbox/...` if already patched).",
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
          note: "Core Sandbox runs natively at `{{coreSandbox}}` behind `merchant-edge` (`{{merchantApi}}`) with complete database isolation and the full Sandbox Studio simulation API.",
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
          "Back in the Admin Portal, Operations opens Al-Noor Tech in Merchant 360 to walk all 8 oversight tabs, test immediate descriptive edits vs four-eyes sensitive proposals (plus Maker withdrawal), rehearse emergency wallet freeze vs two-person unfreeze, inspect wallet ledger shards and backing GL accounts, and prove that blocking an app, cancelling a link, or deactivating a POS terminal halts payment intake immediately.",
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
        beforeYouStart: [
          "Keep two Admin Portal (`{{adminFront}}`) windows open: Window A signed in using your provisioned Admin (Maker) account and Window B signed in using a separate Admin (Checker) account.",
          "Ensure at least one active merchant with wallets, links, and an application exists (Al-Noor Tech from Act 5 or a provisioned active merchant).",
          "Keep Checkout Portal (`{{checkoutFront}}`) handy to verify blocked-intake checks in check 7.",
        ],
        glossary: [
          {
            term: "Asymmetry Rule (`EMERGENCY_RATIFICATION`)",
            meaning:
              "Stopping harm is fast (one authorized operator can freeze a wallet or suspend a merchant immediately), while re-opening money flow (Unfreeze / Reinstate) ALWAYS requires two-person approval (`202`).",
          },
          {
            term: "Ledger Wallet Shards",
            meaning:
              "To prevent database row-lock bottlenecks on busy merchants, a wallet's balance is split across multiple internal ledger shards whose exact decimal sum always equals the displayed total.",
          },
          {
            term: "General Ledger (GL) Account Drawer",
            meaning:
              "A slide-over panel on `/wallets/:id` showing the underlying double-entry accounting GL account and recent balanced debit/credit journal lines backing that wallet.",
          },
        ],
        learning: {
          whyItExists:
            "Operations needs complete 360-degree visibility into every merchant's risk, wallets, channels, and pending proposals—plus instant emergency kill switches that cannot be unilaterally undone.",
          underTheHood:
            "Emergency freezes and suspensions apply immediately while recording an `EMERGENCY_RATIFICATION` audit trail; unfreezing, reinstating, or editing sensitive merchant fields emits a `202` proposal guarded by safeguard cards (`sg-edit-merchant-sensitive`, `sg-suspend-merchant`, `sg-reinstate-merchant`).",
          keyInvariants: [
            "Wallet Freeze applies immediately; Wallet Unfreeze returns HTTP `202` and requires a second human Checker.",
            "Blocking an Application, cancelling a Payment Link, or blocking a POS Terminal immediately rejects new checkout attempts before reaching any bank.",
            "A Maker can withdraw their own pending proposal before a Checker decides without touching live merchant fields.",
            "The sum of all wallet shard balances on `/wallets/:id` equals the displayed wallet total to exact decimal precision.",
          ],
          guideRefs: ["book-2-chapter-2.3", "book-8-chapter-8.1", "book-9-chapter-9.4"],
          academyRefs: ["m3", "m4", "m6"],
          watchOutFor: [
            "Use a secondary test merchant (or reinstate Al-Noor Tech right after check 3) so Al-Noor Tech stays ACTIVE for Act 7 live payments.",
            "Verify the GL Account slide-over drawer opens cleanly without being clipped inside a card.",
          ],
        },
        checks: [
          {
            id: "act06-s04-c01",
            kind: "ROUTE",
            label: "Merchant 360 workspace — walk all 8 oversight tabs",
            detail:
              "Search for Al-Noor Tech on `/merchants`, open `/merchants/:id`, and confirm all 8 tabs load consistent real data.",
            howTo: [
              "In Window A (`{{adminFront}}/merchants`), search for `Al-Noor` (or a provisioned active merchant) and click the row to open `/merchants/:id`.",
              "Click through all 8 tabs in order: Overview, Wallets, Applications, Transactions, KYB & Owners, Risk/Velocity, Pending Changes, and Audit.",
              "Verify currency totals format cleanly in LYD and zero console or network errors appear.",
            ],
            expectedOutcome:
              "All 8 Merchant 360 tabs load accurate data with matching counts, exact LYD formatting, and zero errors.",
          },
          {
            id: "act06-s04-c02",
            kind: "DIALOG",
            label: "Descriptive edit vs sensitive proposal safeguard card, Diff drawer & Maker Withdraw",
            detail:
              "Verify descriptive merchant edits apply immediately, sensitive edits create a `202` proposal with an accurate before/after diff drawer, and the Maker can withdraw the proposal.",
            howTo: [
              "On `/merchants/:id`, edit a descriptive field (e.g., support phone) and save; confirm immediate HTTP `200` update.",
              "Next, propose a sensitive edit (such as a commission override or settlement IBAN) via the Edit Sensitive Merchant Details safeguard card, supply a reason, and submit.",
              "Confirm HTTP `202`, open the Pending Changes tab, and click Detail Changes to inspect the before/after field diff drawer.",
              "Click Withdraw as the Admin Maker and confirm the proposal cancels cleanly without changing the live merchant record.",
            ],
            expectedOutcome:
              "Descriptive edit commits immediately; sensitive edit creates a `202` proposal with an exact before/after diff; Withdraw cancels the proposal cleanly.",
          },
          {
            id: "act06-s04-c03",
            kind: "DIALOG",
            label: "Suspend, four-eyes Reinstate, and Close guard on non-zero wallet balance",
            detail:
              "Test suspending a merchant, proving live checkout blocks immediately, reinstating via four-eyes approval, and confirming Close refuses merchants with remaining balances or open disputes.",
            howTo: [
              "On a test merchant's `/merchants/:id` page in Window A (Maker), click Suspend, complete the Suspend Merchant safeguard card with a reason, and submit.",
              "Try opening one of that merchant's live payment links on `{{checkoutFront}}/pay/<linkKey>` and confirm checkout is blocked.",
              "In Window A, click Reinstate, complete the Reinstate Merchant safeguard card (`202` pending proposal), then switch to Window B (Admin Checker) and approve the reinstatement.",
              "If the merchant has a non-zero wallet balance (or open dispute), attempt Close Merchant and confirm the backend refuses it.",
            ],
            expectedOutcome:
              "Suspend halts checkout immediately; Reinstate requires Checker approval; Close refuses merchants with non-zero balances or open disputes.",
          },
          {
            id: "act06-s04-c04",
            kind: "ROUTE",
            label: "Wallet Detail (`/wallets/:id`) — 4 tabs, shard sum equality & GL Account drawer",
            detail:
              "Inspect all 4 tabs of an admin wallet view, verify shard balances sum exactly to the wallet total, and open the backing GL Account drawer.",
            howTo: [
              "Open `{{adminFront}}/wallets` and click a wallet to open `/wallets/:id`.",
              "Click through all 4 tabs: Overview/Shards, Ledger Movements, Cash-outs, and Holds/Adjustments.",
              "Add up the individual shard balances shown on the Overview/Shards tab and verify their sum matches the headline wallet total to exact decimal places.",
              "Click the linked GL Account button to open the GL Account slide-over drawer and inspect its metadata and recent journal lines.",
            ],
            expectedOutcome:
              "Shard balances sum identically to the total wallet balance, and the GL Account drawer renders full accounting metadata and journal lines without visual clipping.",
          },
          {
            id: "act06-s04-c05",
            kind: "UI_BUTTON",
            label: "Asymmetric wallet Freeze (immediate) vs Unfreeze (HTTP 202 four-eyes)",
            detail:
              "Prove a single operator can freeze a wallet immediately in an emergency, while unfreezing requires a second Checker.",
            howTo: [
              "In Window A (Maker), open a test wallet at `{{adminFront}}/wallets/:id` and click Freeze with reason `UAT emergency freeze drill`.",
              "Confirm the wallet badge immediately switches to `FROZEN` and an `EMERGENCY_RATIFICATION` audit record appears.",
              "Click Unfreeze as Maker and observe HTTP `202` (wallet stays `FROZEN` while pending approval).",
              "Switch to Window B (Admin Checker), approve the pending Unfreeze proposal, and verify the wallet returns to `ACTIVE`.",
            ],
            expectedOutcome:
              "Freeze takes effect immediately; Unfreeze returns HTTP `202` and lifts the freeze only after Checker approval.",
          },
          {
            id: "act06-s04-c06",
            kind: "DIALOG",
            label: "Applications & Channels (`/applications`) — all 4 tabs and channel kill switches",
            detail:
              "Exercise all 4 tabs on `/applications`: application policy modal, token revocation, link cancellation, and POS terminal blocking.",
            howTo: [
              "Open `{{adminFront}}/applications` in Window A.",
              "Tab 1 (Applications): open the Policy Modal on a test application, inspect/update policy fields, and save.",
              "Tab 2 (API Tokens): locate a throwaway API token and click Revoke.",
              "Tab 3 (Payment Links): locate a test payment link and click Cancel.",
              "Tab 4 (POS Terminals): locate a test POS terminal and click Block / Deactivate.",
            ],
            expectedOutcome:
              "All 4 tabs function cleanly, policy updates persist, and Revoke / Cancel / Block actions take effect immediately with audit entries.",
          },
          {
            id: "act06-s04-c07",
            kind: "INVARIANT",
            label: "Payment-intake blocking invariant for cancelled link, blocked app, or blocked POS",
            detail:
              "Prove that initiating checkout against a cancelled payment link, blocked application, or deactivated POS terminal fails immediately before contacting any bank gateway.",
            howTo: [
              "Take the `<CANCELLED_LINK_KEY>` you cancelled in check 6 (and optionally a link belonging to a blocked application).",
              "Open `{{checkoutFront}}/pay/<CANCELLED_LINK_KEY>` in the browser AND run the `curl` command below against Checkout Edge (`{{checkoutApi}}`).",
              "Verify Fake Rails (`{{fakeRailsFront}}`) received zero outbound bank calls for the rejected attempt.",
            ],
            command:
              "curl -k -i \"{{checkoutApi}}/api/v1/pay/<CANCELLED_LINK_KEY>\"",
            expectedOutcome:
              "Checkout refuses the cancelled link / blocked app / deactivated POS deterministically (`403`, `409`, or `410`) without ever calling an external bank gateway.",
          },
          {
            id: "act06-s04-c08",
            kind: "PARITY",
            label: "Commerce maker-checker governance execution verification",
            detail:
              "Confirm merchant sensitive edits, wallet unfreeze, and application/POS governance approvals execute cleanly end-to-end with strict Maker ≠ Checker enforcement.",
            howTo: [
              "Open `{{adminFront}}/approvals` (Approvals Desk) in Window B (Checker) and filter for your recently completed commerce proposals (merchant reinstate, wallet unfreeze).",
              "Open one completed proposal and verify it records distinct Maker ID, Checker ID, decision timestamps, and final `EXECUTED` status.",
            ],
            expectedOutcome:
              "Every commerce governance proposal transitions cleanly through `PENDING → EXECUTED` only when Maker ≠ Checker, mutating the target merchant/wallet/channel atomically.",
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
          note: "All commerce governance subjects (merchant sensitive edits, reinstate, wallet unfreeze, and channel controls) execute natively inside `core-rs` per the documented governance registry.",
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
    subtitle:
      "Create payment links and real-time POS displays, prove zero-trust checkout guards reject tampered amounts and card numbers, pay across all 9 Libyan collection modes, and stress-test the Sandbox Checkout Inspector.",
    chapterTag: "ACT 07 · CHECKOUT & 9 MODES",
    storyPrologue:
      "Opening day arrives at Al-Noor Tech. At the Tripoli showroom, a cashier pairs a customer-facing POS display over a live Server-Sent Events (SSE) stream while online shoppers open hosted payment links across Libya. Every customer prefers a different payment method—Sadad, Edfali, Tlync, MyPay, Moamalat, MPGS, OnePay, MobiCash, LyPay, NeomPay, Yussor, and Sahara—testing all 5 checkout screen renderers, zero-trust security guards, Arabic digit normalization, and the Sandbox Checkout Inspector.",
    storyEpilogue:
      "Dinars are flowing cleanly across all 9 collection modes without a single client-supplied price or raw card number ever being trusted by the gateway. The Sandbox Checkout Inspector verified insufficient funds, daily limits, frozen accounts, `+0.0500 LYD` amount mismatches, and duplicate/tampered webhooks while the Live Plane Fence rejected every inspector call against live `pl_*` links with `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`.",
    personas: [
      "Merchant Cashier / Admin",
      "Retail Payer (Checkout Portal {{checkoutFront}})",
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
          "Al-Noor Tech creates both Live (`pl_*`) and Sandbox (`sbx_*`) payment links—checking BUG-04's live form field mismatch—generates downloadable QR codes, opens the attempts drawer, sets up an in-store POS terminal, pairs separate Cashier and Customer displays, and verifies real-time payment status streaming over authenticated Server-Sent Events (SSE) with automatic reconnect backoff.",
        portal: "merchant-front",
        routePath: "/portal/links",
        persona: "Merchant Cashier (CASHIER) & Merchant Admin",
        requiredAuthorities: ["MERCHANT_LINK_MANAGE", "MERCHANT_POS_MANAGE"],
        estimatedMinutes: 20,
        beforeYouStart: [
          "Sign in to Merchant Portal (`{{merchantFront}}`) using your provisioned Merchant account.",
          "Make sure Fake Rails is seeded and running (`{{fakeRailsFront}}`, signed in with your provisioned Fake Rails admin account) so you can pay a POS QR code in check 4.",
          "Open browser DevTools (`F12` → Network tab) to inspect the live payment-link request payload (BUG-04) and the live SSE event stream.",
        ],
        glossary: [
          {
            term: "Payment Link (`pl_*` vs `sbx_*`)",
            meaning:
              "A shareable checkout URL (`/pay/<linkKey>`) with a fixed server-side LYD amount and usage limit (`maxUses`). Live links start with `pl_`; sandbox links start with `sbx_`.",
          },
          {
            term: "Server-Sent Events (SSE)",
            meaning:
              "A one-way real-time HTTP stream (`text/event-stream`) from server to browser so a customer-facing POS tablet updates from QR code to Paid immediately without page refreshes.",
          },
          {
            term: "POS Pairing Code",
            meaning:
              "A short-lived, single-use code that binds a physical tablet or counter display to either the `CASHIER` role (can enter amounts) or `CUSTOMER` role (view-only QR + receipt).",
          },
        ],
        learning: {
          whyItExists:
            "Payment links and paired counter displays let Libyan shops accept digital payments over WhatsApp, Instagram, and in-store counters with zero custom software.",
          underTheHood:
            "PostgreSQL enforces payment-link slot limits (`maxUses`/`useCount`) so a single-use link cannot be double-paid concurrently. POS displays connect over an authenticated SSE stream managed by the edge with per-IP stream caps, a 10-minute stream deadline, and bounded reconnect backoff.",
          keyInvariants: [
            "Generated QR codes encode only the public `/pay/:linkKey` URL—never internal database UUIDs or client-editable prices.",
            "POS pairing codes are single-use and strictly separate `CASHIER` controls from `CUSTOMER` display screens.",
            "Unauthenticated or invalid-code SSE connections fail closed with HTTP `401`/`403`; active streams recover cleanly after brief network drops.",
          ],
          guideRefs: ["book-1-chapter-1.1", "book-4-chapter-4.1"],
          academyRefs: ["m2", "m5"],
          watchOutFor: [
            "BUG-04 (active known bug): On LIVE `/portal/links`, the create/edit dialog may send `title`, `maxUses`, and `allowedRails` while the backend expects `useCount`, `redirectUrl`, and `railWhitelist`. Inspect the exact JSON payload in DevTools and record what happens.",
            "Keep one browser window open on the paired Customer screen and a second window on the Cashier screen during check 4.",
          ],
        },
        checks: [
          {
            id: "act07-s01-c01",
            kind: "API",
            label: "Live Payment Links create/edit and BUG-04 field-schema check",
            detail:
              "Create a live payment link (`pl_*`) on `/portal/links` while inspecting the Network request payload to check for BUG-04 field mismatches.",
            howTo: [
              "Open `{{merchantFront}}/portal/links` with DevTools (`F12` → Network tab) open.",
              "Click Create Payment Link, enter Title `Laptop Charger`, Amount `45.000`, Max Uses `1`, select allowed rails, and click Create.",
              "Inspect the `POST /api/v1/merchant/links` request body and response in DevTools: check whether `title`, `maxUses`, or `allowedRails` are rejected or dropped compared to `useCount`, `redirectUrl`, and `railWhitelist`.",
              "Record the exact behavior (created `pl_*` link or BUG-04 schema mismatch details).",
            ],
            expectedOutcome:
              "Either the live `pl_*` link creates and displays accurately, or the exact BUG-04 field mismatch (dropped/rejected fields or mismatched columns) is captured clearly in your notes.",
          },
          {
            id: "act07-s01-c02",
            kind: "DIALOG",
            label: "Sandbox Links — Create, Copy URL, QR Modal, Attempts Drawer & Cancel",
            detail:
              "Exercise the full payment link lifecycle inside `/portal/sandbox/links`, including QR download, attempt inspection, and link cancellation.",
            howTo: [
              "Open `{{merchantFront}}/portal/sandbox/links` and click Create Link for `60.000 LYD` (single-use).",
              "Click Copy URL and confirm it points to `{{checkoutFront}}/pay/sbx_...`.",
              "Click the QR Code button to open the QR modal, verify the QR renders crisply and encodes only `/pay/sbx_...`, and test the Download button.",
              "Open the Attempts Inspector drawer to verify attempt history renders cleanly, then create a second throwaway link and click Cancel—confirming opening that cancelled link in Checkout refuses payment.",
            ],
            expectedOutcome:
              "QR modal renders cleanly and downloads; Attempts Inspector shows live attempt statuses; cancelled link immediately refuses new checkouts.",
          },
          {
            id: "act07-s01-c03",
            kind: "UI_BUTTON",
            label: "Create POS terminal and pair `CASHIER` and `CUSTOMER` screens",
            detail:
              "Create an in-store POS terminal and bind both a Cashier screen and a Customer screen using single-use pairing codes.",
            howTo: [
              "Open `{{merchantFront}}/portal/pos` and click Create Terminal named `Tripoli Showroom Counter 1`.",
              "Generate a `CASHIER` pairing code, open it in Browser Tab A, and confirm Cashier controls appear.",
              "Generate a `CUSTOMER` pairing code, open it in Browser Tab B (`/portal/pos/screen/:code`), and confirm only customer-safe display chrome appears (no merchant admin menus).",
              "Try reusing the consumed pairing code in a third tab and confirm reuse is rejected.",
            ],
            expectedOutcome:
              "Both screens pair cleanly to their respective roles, Customer screen exposes zero admin actions, and consumed/expired pairing codes cannot be reused.",
          },
          {
            id: "act07-s01-c04",
            kind: "ROUTE",
            label: "Live real-time POS payment updates over SSE on `/portal/pos/screen/:code`",
            detail:
              "Start a payment from the paired Cashier screen and watch the Customer display update in real time without refreshing the page.",
            howTo: [
              "Place Browser Tab A (Cashier) and Browser Tab B (Customer `/portal/pos/screen/:code`) side by side.",
              "In Tab A (Cashier), initiate a new POS charge for `35.000 LYD`.",
              "Watch Tab B (Customer) update automatically to display the `35.000 LYD` amount and scannable QR code.",
              "Complete the payment in a third tab using the QR checkout URL (with funded test payer `0910000001`), and watch Tab B transition immediately to Paid confirmation.",
            ],
            expectedOutcome:
              "Customer screen updates immediately from idle → QR/amount → Paid confirmation over SSE with zero manual page refresh.",
          },
          {
            id: "act07-s01-c05",
            kind: "INVARIANT",
            label: "POS SSE unauthenticated refusal and automatic reconnect backoff",
            detail:
              "Confirm invalid/unauthenticated SSE requests fail with 401/403 and an active paired screen reconnects automatically after a network drop.",
            howTo: [
              "Run the `curl` command below to request an SSE stream with an invalid screen code and no session cookie.",
              "Next, on your active paired `/portal/pos/screen/:code` tab, open DevTools (`F12` → Network tab), set throttling to `Offline` for 5 seconds, then switch back to `No throttling`.",
              "Watch the Network tab show bounded exponential reconnect attempts followed by a fresh connected `events` stream.",
            ],
            command:
              "curl -k -i -N \"{{merchantApi}}/api/v1/merchant/pos/screen/INVALID-CODE-999/events\"",
            expectedOutcome:
              "Unauthenticated/invalid SSE requests return HTTP `401` or `403`; the active screen reconnects cleanly with exponential backoff and resyncs terminal state once online.",
          },
          {
            id: "act07-s01-c06",
            kind: "PARITY",
            label: "POS SSE event framing, per-IP stream limits, and 10-minute deadline verification",
            detail:
              "Verify the Merchant Edge SSE proxy delivers standard `text/event-stream` framing with heartbeats while enforcing per-IP connection caps and the 10-minute stream deadline.",
            howTo: [
              "On your active `/portal/pos/screen/:code` tab, open DevTools → Network → click the `events` request → EventStream sub-tab.",
              "Verify response header `Content-Type: text/event-stream` and observe periodic heartbeat/keepalive events alongside structured JSON status events.",
              "Confirm edge connection pooling handles concurrent cashier + customer streams cleanly without dropping frames.",
            ],
            expectedOutcome:
              "SSE events arrive with valid `text/event-stream` framing, JSON payloads matching the documented event schema, and zero dropped updates.",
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
          note: "The edge uses a single shared HTTP client pool (64 idle connections per host) for both regular and SSE traffic while preserving per-IP stream limits and the 10-minute SSE stream deadline.",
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
          "A shopper opens Al-Noor Tech's hosted checkout page (`{{checkoutFront}}/pay/:linkKey`). Before entering payment details, you prove the browser is never trusted: tampering with amounts returns `400 AMOUNT_NOT_ACCEPTED`, submitting a raw card number returns `400 PAN_NOT_ACCEPTED`, all 3 fee-bearer breakdowns compute exact server-side LYD totals, all 9 Visible Rails rules filter routes deterministically, Arabic digits normalize cleanly, reloading resumes in-flight attempts, and BUG-08's 404 routing behavior is verified.",
        portal: "checkout-front",
        routePath: "/pay/:linkKey",
        persona: "Retail Payer (Checkout)",
        requiredAuthorities: [],
        estimatedMinutes: 22,
        beforeYouStart: [
          "Have at least one active sandbox link key (`sbx_...`) ready from Scene 7.1 (or create three `sbx_*` links in `/portal/sandbox/links`—one each for `MERCHANT_ABSORBS`, `PAYER_SURCHARGE`, and `SPLIT` fee bearers).",
          "Make sure Fake Payment Rails gateways & routes are seeded (Data Lab action `Seed Fake Payment Rails Gateways & Routes` if rails don't appear).",
          "Keep a terminal open ready to send security-guard `curl` tests to Checkout Edge at `{{checkoutApi}}`.",
        ],
        glossary: [
          {
            term: "Zero-Trust Checkout",
            meaning:
              "The server NEVER trusts prices, fees, or card numbers sent by a browser. The payment link's server-side record is the single source of truth for how much to charge.",
          },
          {
            term: "PAN Guard (`400 PAN_NOT_ACCEPTED`)",
            meaning:
              "An edge middleware that scans incoming checkout JSON for raw 13–19 digit Luhn-valid credit/debit card numbers and rejects them immediately (without logging them) so the gateway stays out of raw-PAN PCI scope.",
          },
          {
            term: "Visible Rails Formula (9 Predicates)",
            meaning:
              "The 9 deterministic checks deciding which payment rails a shopper sees: merchant/app allowlist, rail/route status, circuit-breaker health, currency, min/max amount, daily caps, credentials present, canary/weight, and capability match.",
          },
          {
            term: "Arabic-Indic Digits",
            meaning:
              "Eastern Arabic numerals (`٠١٢٣٤٥٦٧٨٩`) typed on Arabic mobile keyboards. Checkout automatically converts them to ASCII `0123456789` before validation.",
          },
        ],
        learning: {
          whyItExists:
            "Anyone can edit HTML or replay fetch requests in DevTools. Zero-trust edge guards guarantee a malicious shopper can never change a `125.000 LYD` order into `0.010 LYD`, leak a raw card PAN into server logs, or pay over a broken/disabled rail.",
          underTheHood:
            "`checkout-edge` (`{{checkoutApi}}`) inspects every initiate/confirm JSON payload for forbidden monetary keys (`amount`, `fee`, `total`, `currency`) and Luhn-valid PAN sequences before forwarding to `core-rs`. The checkout rail resolver filters active routes through 9 predicates and sorts them using the configured routing policy (`EFFECTIVE_COST`, `STRICT_PRIORITY`, or `WEIGHTED`).",
          keyInvariants: [
            "Any checkout payload containing monetary fields (`amount`, `fee`, `total`, `currency`) fails immediately with HTTP `400` and code `AMOUNT_NOT_ACCEPTED`.",
            "Any payload containing a raw Luhn-valid card number fails immediately with HTTP `400` and code `PAN_NOT_ACCEPTED` with zero PAN digits logged.",
            "All 3 fee-bearer breakdowns (`MERCHANT_ABSORBS`, `PAYER_SURCHARGE`, `SPLIT`) are calculated strictly server-side using exact decimals.",
            "Arabic-Indic digits (`٠٩١٢٣٤٥٦٧٨`) and `+21891...` phone formats normalize cleanly to `09XXXXXXXX`.",
          ],
          guideRefs: ["book-3-chapter-3.2", "book-4-chapter-4.1", "book-8-chapter-8.1"],
          academyRefs: ["m5", "m8", "lab-rails-visibility"],
          watchOutFor: [
            "Always test the `AMOUNT_NOT_ACCEPTED` and `PAN_NOT_ACCEPTED` curl commands with a synthetically valid Luhn test card like `4111111111111111`—never use a real card number.",
            "BUG-08 (active known bug): Visiting an unknown Checkout URL like `/unknown-checkout-route` may trigger a redirect loop toward a missing Dashboard route—record exactly what happens in check 9.",
          ],
        },
        checks: [
          {
            id: "act07-s02-c01",
            kind: "API",
            label: "Hosted Checkout bootstrap (`GET /api/v1/pay/:linkKey`) & EN/AR bilingual chrome",
            detail:
              "Open a hosted checkout link in both English (LTR) and Arabic (RTL) and inspect the bootstrap JSON response.",
            howTo: [
              "Open `{{checkoutFront}}/pay/<SBX_LINK_KEY>` in your browser with DevTools (`F12` → Network tab) open.",
              "Inspect the `GET /api/v1/pay/<SBX_LINK_KEY>` JSON payload: confirm it returns merchant name, authoritative LYD amount, fee breakdown, and visible rails, while omitting internal wallet/credential/secret IDs.",
              "Toggle the language button between English (`EN` / LTR) and Arabic (`AR` / RTL) and verify layout mirroring and translations.",
            ],
            expectedOutcome:
              "Checkout renders cleanly in both LTR and RTL with server-authoritative totals and zero leaked internal IDs or secrets.",
          },
          {
            id: "act07-s02-c02",
            kind: "INVARIANT",
            label: "Reject client-tampered price (`400 AMOUNT_NOT_ACCEPTED`)",
            detail:
              "Prove Checkout Edge immediately rejects any initiate payload that tries to inject a client-supplied `amount` or `fee`.",
            howTo: [
              "Replace `<SBX_LINK_KEY>` in the command below with your active sandbox link key and run it in your terminal.",
              "Inspect the HTTP status code and error code in the response.",
            ],
            command:
              "curl -k -i -X POST \"{{checkoutApi}}/api/v1/pay/<SBX_LINK_KEY>/initiate\" -H 'Content-Type: application/json' -d '{\"railCode\":\"sadad\",\"amount\":\"0.010\",\"fee\":\"0.000\",\"fields\":{\"phone\":\"0910000001\"}}'",
            expectedOutcome:
              "Checkout Edge rejects the request immediately with HTTP `400 Bad Request` and error code `AMOUNT_NOT_ACCEPTED` before contacting `core-rs`.",
          },
          {
            id: "act07-s02-c03",
            kind: "INVARIANT",
            label: "Reject raw card numbers (`400 PAN_NOT_ACCEPTED`) with zero log leakage",
            detail:
              "Prove Checkout Edge blocks any payload containing a Luhn-valid 16-digit card number and never prints the digits to logs.",
            howTo: [
              "Run the command below submitting the standard fake test Visa number `4111111111111111` inside a checkout field and then inspecting the running `pg-core-back*` systemd logs on `{{serverHost}}` via `sudo journalctl` (repeat for the checkout-edge unit as well).",
              "Inspect the HTTP status code and error code.",
              "Confirm zero digits of `4111111111111111` appear in either the checkout-edge or core-back journal logs.",
            ],
            command:
              "# 1. Send the test PAN to Checkout Edge (expect HTTP 400 PAN_NOT_ACCEPTED):\ncurl -k -i -X POST \"{{checkoutApi}}/api/v1/pay/<SBX_LINK_KEY>/initiate\" -H 'Content-Type: application/json' -d '{\"railCode\":\"sadad\",\"fields\":{\"phone\":\"4111111111111111\"}}'\n\n# 2. Then SSH into {{serverHost}} and confirm zero digits were logged:\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep 4111111111111111 || echo \"Clean: zero PAN matches\"",
            expectedOutcome:
              "Checkout Edge returns HTTP `400 Bad Request` with error code `PAN_NOT_ACCEPTED`, and zero digits of `4111111111111111` appear in server logs.",
          },
          {
            id: "act07-s02-c04",
            kind: "UI_BUTTON",
            label: "Exact LYD fee breakdown across `MERCHANT_ABSORBS`, `PAYER_SURCHARGE`, and `SPLIT`",
            detail:
              "Open three checkout links configured with each fee-bearer mode and confirm exact Subtotal, Service Fee, and Total Payable display.",
            howTo: [
              "In `/portal/sandbox/links`, create three `100.000 LYD` links: Link A (`MERCHANT_ABSORBS`), Link B (`PAYER_SURCHARGE`), and Link C (`SPLIT`).",
              "Open each link in `{{checkoutFront}}/pay/<linkKey>` and inspect the price summary card.",
              "Compare Subtotal, Service Fee, and Total Payable across all three links.",
            ],
            expectedOutcome:
              "Link A shows `100.000 LYD` total with zero surcharge; Link B adds the full fee cleanly; Link C adds the exact configured split share with exact 3-decimal LYD math.",
          },
          {
            id: "act07-s02-c05",
            kind: "INVARIANT",
            label: "Visible Rails 9-predicate filtering and routing policy ordering",
            detail:
              "Confirm rails vanish immediately from Checkout when excluded by whitelist, outside min/max limits, or marked unhealthy (`CIRCUIT_OPEN`), and appear in the configured route order.",
            howTo: [
              "Create a link restricted to only 2 rails (e.g., Sadad + Edfali) and open it in Checkout: confirm only those 2 rails appear.",
              "Create a link with an amount below a rail's minimum (or above its maximum) and confirm that rail is automatically hidden.",
              "If a route's health is flipped to `CIRCUIT_OPEN` in Admin Portal (`/routes`), reload Checkout and confirm that unhealthy route is excluded cleanly while healthy rails follow the configured ordering (`EFFECTIVE_COST`, `STRICT_PRIORITY`, or `WEIGHTED`).",
            ],
            expectedOutcome:
              "All 9 filtering predicates accurately show/hide rails, unhealthy or disallowed rails never render, and remaining rails follow the configured routing priority.",
          },
          {
            id: "act07-s02-c06",
            kind: "UI_BUTTON",
            label: "Bilingual step-by-step instructions banner across all Libyan rails",
            detail:
              "Select each visible payment rail in Checkout and switch between English and Arabic to verify rail-specific customer instructions.",
            howTo: [
              "Open an unrestricted `sbx_*` checkout link in `{{checkoutFront}}/pay/<SBX_LINK_KEY>`.",
              "Click through each available Libyan payment rail (Sadad, Edfali, Moamalat, LYPay, OnePay, MobiCash, Tlync, MyPay, etc.).",
              "Inspect the instructions banner shown above the input form in both English (`EN`) and Arabic (`AR`).",
            ],
            expectedOutcome:
              "Every rail displays tailored, easy-to-follow bilingual payer instructions with zero missing translations or broken placeholders.",
          },
          {
            id: "act07-s02-c07",
            kind: "UI_BUTTON",
            label: "Arabic-Indic numeral (`٠٩١...`) & `+218` Libyan mobile number normalization",
            detail:
              "Confirm shoppers typing with an Arabic keyboard or international `+218` prefix are accepted seamlessly.",
            howTo: [
              "On `{{checkoutFront}}/pay/<SBX_LINK_KEY>`, select Sadad or Edfali.",
              "Paste or type Arabic-Indic digits `٠٩١٠٠٠٠٠٠١` into the mobile number field (and Arabic-Indic birth year like `١٩٩٠` if prompted).",
              "Also test entering `+218910000001` into the mobile field and inspect the normalized field value / submitted JSON payload in DevTools.",
            ],
            expectedOutcome:
              "Both `٠٩١٠٠٠٠٠٠١` and `+218910000001` normalize cleanly to ASCII `0910000001` without rejecting the shopper.",
          },
          {
            id: "act07-s02-c08",
            kind: "INVARIANT",
            label: "Browser reload (`F5`) resumes in-flight attempt via `sessionStorage`",
            detail:
              "Prove refreshing the page mid-payment restores the active OTP/QR step instead of creating a duplicate payment attempt.",
            howTo: [
              "On `{{checkoutFront}}/pay/<SBX_LINK_KEY>`, select Sadad, enter funded test phone `0910000001` (and birth year `1990` if required), and click Pay / Continue to reach the OTP entry screen.",
              "Open DevTools → Application → Session Storage and note the saved attempt token.",
              "Press `F5` to refresh the browser tab and check the Network tab.",
            ],
            expectedOutcome:
              "Checkout resumes directly on the OTP screen for the SAME attempt token by polling status, without calling `/initiate` a second time.",
          },
          {
            id: "act07-s02-c09",
            kind: "ROUTE",
            label: "BUG-08 check — invalid link / unknown 404 checkout path behavior",
            detail:
              "Visit a nonexistent payment link and an unknown Checkout URL to test or document BUG-08's redirect-loop behavior.",
            howTo: [
              "Navigate to `{{checkoutFront}}/pay/nonexistent-link-404` and note what screen displays.",
              "Navigate to `{{checkoutFront}}/unknown-checkout-route` and watch the browser address bar and DevTools Console.",
              "Record whether Checkout shows a clean bilingual 404 screen or enters a redirect loop toward a missing `Dashboard` route (BUG-08).",
            ],
            expectedOutcome:
              "Explicitly records BUG-08 if `/unknown-checkout-route` loops or redirects to a missing Dashboard route, or confirms a clean bilingual 404 page if fixed.",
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
        dataActionIds: ["sbx-seed-demo", "cli-seed-sandbox-providers"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Zero-trust checkout guards (`AMOUNT_NOT_ACCEPTED`, `PAN_NOT_ACCEPTED`) and all 9 Visible Rails predicates match the documented contract; the mounted checkout resolver supports `EFFECTIVE_COST`, `STRICT_PRIORITY`, and `WEIGHTED` ordering, and guard transaction ownership runs natively inside `core-rs`.",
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
          "Nine customers pay Al-Noor Tech across Libya's full payment rail spectrum—proving that 5 reusable checkout screen types (OTP form, Hosted Redirect, Embedded Card Iframe, QR/Pay Code, and Push/Bank Transfer) cleanly power all 9 collection modes, enforce `pointOfNoReturn=true` before hitting bank debits, treat browser return URLs as untrusted hints, protect card iframes with Subresource Integrity (SRI), and document BUG-08's missing Cancel button on push/transfer screens.",
        portal: "checkout-front",
        routePath: "/pay/:linkKey",
        persona: "Retail Payer (Checkout)",
        requiredAuthorities: [],
        estimatedMinutes: 30,
        beforeYouStart: [
          "Ensure Fake Rails is running (`{{fakeRailsFront}}`, signed in with your provisioned Fake Rails admin account) and reset Fake Rails accounts via Data Lab (`Reset Fake Rails Simulated Customer Accounts`) so funded payer `0910000001` has plenty of balance.",
          "Create a multi-use sandbox link (e.g., `maxUses = 20`, `25.000 LYD`, all rails allowed) or several single-use `sbx_*` links on `{{merchantFront}}/portal/sandbox/links` so you can pay across all 5 screen renderers cleanly.",
          "Keep the Fake Rails Tester Portal (`{{fakeRailsFront}}`) open in a second tab to read live OTP codes and approve QR/Push requests.",
        ],
        glossary: [
          {
            term: "Client-Action Renderer (5 Screen Types)",
            meaning:
              "Instead of hardcoding a separate UI for every Libyan bank, Checkout renders one of 5 generic screens based on the bank's declarative flow: OTP form, Redirect, Embedded Iframe, QR/Code, or Push/Transfer.",
          },
          {
            term: "`pointOfNoReturn=true`",
            meaning:
              "A database flag persisted right BEFORE the gateway sends a money-moving debit request to a bank. After this point, timeouts can never be blindly retried (preventing double charges).",
          },
          {
            term: "Untrusted Browser Return Hint",
            meaning:
              "When a bank redirects a shopper's browser back to `/return/:attemptToken?status=success`, the gateway NEVER trusts the URL query string—it always asks the bank server-to-server (`inquire`) before marking a payment paid.",
          },
          {
            term: "Subresource Integrity (SRI)",
            meaning:
              "A cryptographic `integrity=\"sha384-...\"` hash on embedded card scripts ensuring the browser refuses to run the script if a third-party CDN is tampered with.",
          },
        ],
        learning: {
          whyItExists:
            "Libyan payment rails span OTP wallets, bank redirects, card lightboxes, QR apps, and manual transfers. Separating payment collection into 5 declarative renderers lets new banks launch via configuration without rewriting Checkout.",
          underTheHood:
            "The declarative flow engine persists each step cursor in PostgreSQL, returns a typed screen action to Checkout, enforces a single winning `SUCCEEDED` attempt per single-use link (resolving races deterministically via unique constraint `23505`), and applies a 10-second per-process return-inquiry cooldown.",
          keyInvariants: [
            "Confirming an OTP sets `pointOfNoReturn=true` before calling the bank debit endpoint.",
            "Redirect destinations are checked against the gateway's host allowlist to block open-redirect phishing.",
            "Browser `/return/:attemptToken` query parameters NEVER mark a payment `SUCCEEDED`—only server-verified bank inquiry or signed webhooks commit the ledger.",
            "Embedded card lightboxes load inside provider iframes with SRI verification and strict `postMessage` origin checks so raw PANs never touch `checkout-edge`.",
            "A single-use link can commit at most one `SUCCEEDED` payment.",
          ],
          guideRefs: ["book-4-chapter-4.1", "book-4-chapter-4.2", "book-5-chapter-5.1"],
          academyRefs: ["m5", "m8", "lab-payment-reading"],
          watchOutFor: [
            "Use funded Fake Rails test phone `0910000001` for happy-path OTP/wallet payments, and `0919999999` if you want to trigger an unknown/declined payer error.",
            "BUG-08 (active known bug): While waiting on the Push/Transfer screen (check 7), check whether a Cancel or Switch Payment Method button is missing and record it explicitly.",
          ],
        },
        checks: [
          {
            id: "act07-s03-c01",
            kind: "UI_BUTTON",
            label: "Renderer 1 (OTP Form) — Edfali (4-digit OTP) & Sadad (6-digit OTP) happy path",
            detail:
              "Complete one Edfali payment and one Sadad payment using funded payer `0910000001`, verifying OTP input length, auto-advance, and wallet credit.",
            howTo: [
              "Open a `sbx_*` checkout link (`{{checkoutFront}}/pay/<SBX_LINK_KEY>`), choose Edfali, enter phone `0910000001`, and initiate.",
              "Verify the OTP screen displays 4 digit boxes; read the live OTP from the Sandbox Checkout Inspector drawer (or Fake Rails `{{fakeRailsFront}}`), enter it, and confirm.",
              "Repeat on a new link choosing Sadad with phone `0910000001`: verify 6 digit boxes with auto-advance, enter the live 6-digit OTP, and confirm.",
              "Check `/portal/sandbox/wallets` to confirm the merchant wallet balance increased accurately.",
            ],
            expectedOutcome:
              "Both Edfali (4-digit) and Sadad (6-digit) complete to `SUCCEEDED`, credit the merchant wallet atomically, and render a localized receipt.",
          },
          {
            id: "act07-s03-c02",
            kind: "INVARIANT",
            label: "OTP edge cases — wrong OTP counter, resend cooldown timer & max-attempts lockout",
            detail:
              "Test entering wrong OTP codes, clicking Resend OTP to verify the cooldown countdown, and exceeding the max OTP retry cap.",
            howTo: [
              "Start a Sadad attempt on a `sbx_*` link with phone `0910000001`.",
              "Enter wrong OTP `000000` and verify a clear localized error with remaining-attempt feedback displays.",
              "Click Resend OTP and verify the cooldown countdown timer disables repeated immediate resends.",
              "Enter `000000` repeatedly until max OTP attempts are exhausted, then verify you can cleanly start a fresh attempt on the same link.",
            ],
            expectedOutcome:
              "Wrong OTPs decrement remaining attempts without stranding the payment link; resend honors cooldown; exceeding max attempts fails cleanly and frees the link for a new attempt.",
          },
          {
            id: "act07-s03-c03",
            kind: "ROUTE",
            label: "Renderer 2 (Hosted Redirect) — Tlync / MyPay allowlisted redirect & untrusted return URL",
            detail:
              "Complete a redirect-based payment and prove tampering with `?status=success` on the return URL has zero effect without server verification.",
            howTo: [
              "Start a Tlync or MyPay payment on a `sbx_*` link and confirm the browser redirects only to the gateway's allowlisted Fake Rails hosted page (`{{fakeRailsFront}}/...`).",
              "On the first attempt, do NOT approve on the bank page—instead manually edit the browser URL back to `/pay/<SBX_LINK_KEY>/return/<attemptToken>?status=success&paid=true` and confirm Checkout still queries the server and does NOT mark it paid.",
              "On a second attempt, click Approve on the Fake Rails hosted page and let it redirect back naturally.",
            ],
            expectedOutcome:
              "Forging `?status=success` on `/return/:attemptToken` never tricks the gateway; only a server-side inquiry confirming bank approval marks the payment `SUCCEEDED`.",
          },
          {
            id: "act07-s03-c04",
            kind: "DIALOG",
            label: "Renderer 3 (Embedded Card Iframe) — Moamalat / MPGS SRI script & `postMessage` bridge",
            detail:
              "Complete an embedded card payment and verify SRI script integrity, iframe isolation, and zero card PAN traffic hitting `checkout-edge`.",
            howTo: [
              "Start a Moamalat Lightbox or MPGS Hosted Session payment on a `sbx_*` link with DevTools (`F12` → Elements and Network tabs) open.",
              "Inspect the injected `<script>` tag in Elements for its `integrity=\"sha384-...\"` Subresource Integrity attribute (where configured) and confirm card inputs live strictly inside the provider iframe.",
              "Complete the test card flow inside the Fake Rails lightbox/iframe and verify the Network tab shows zero card digits sent to `{{checkoutApi}}`.",
            ],
            expectedOutcome:
              "Card fields stay strictly inside the provider iframe, completion `postMessage` verifies origin and triggers server-side settlement, and zero PANs ever hit `checkout-edge`.",
          },
          {
            id: "act07-s03-c05",
            kind: "UI_BUTTON",
            label: "Renderer 4 (QR / Pay Code) — OnePay / MobiCash / LyPay QR PNG, Copy Code & live polling",
            detail:
              "Initiate a QR/Code payment, inspect the QR image, Copy Pay Code button, and mobile deep link, then approve in Fake Rails to watch live completion.",
            howTo: [
              "On a `sbx_*` link, select OnePay, MobiCash, or LyPay and initiate the attempt.",
              "Verify the screen renders a crisp QR PNG image, a one-click Copy Pay Code button, and a mobile deep-link anchor in both EN and AR.",
              "Switch to Fake Rails (`{{fakeRailsFront}}`) or the Sandbox Inspector drawer and click Approve on the pending QR attempt.",
              "Return to Checkout and watch live polling transition automatically to `SUCCEEDED`.",
            ],
            expectedOutcome:
              "QR image, copyable code, and deep link render cleanly in LTR and RTL; approving in Fake Rails transitions Checkout to `SUCCEEDED` automatically.",
          },
          {
            id: "act07-s03-c06",
            kind: "UI_BUTTON",
            label: "Renderer 5 (Push / Bank Transfer) — NeomPay / Yussor / Sahara reference & proof upload",
            detail:
              "Initiate a push or bank-transfer payment, submit a transfer reference number and proof-of-transfer PDF/image, and verify attachment.",
            howTo: [
              "On a `sbx_*` link, select NeomPay, Yussor, or Sahara Bank transfer.",
              "Enter a sample bank transfer reference (e.g., `TRF-2026-88412`) and upload `/tmp/valid-kyb.pdf` (from Act 5) as proof of transfer.",
              "Submit and verify the screen enters the waiting-for-confirmation state cleanly.",
            ],
            expectedOutcome:
              "The transfer reference and magic-byte-verified proof attach cleanly to the attempt record and await server/operator confirmation.",
          },
          {
            id: "act07-s03-c07",
            kind: "UI_BUTTON",
            label: "BUG-08 check — missing Cancel / Switch Method button on Push/Transfer screen",
            detail:
              "While waiting on the Push/Transfer confirmation screen from check 6, verify whether the shopper has a Cancel or Switch Payment Method button.",
            howTo: [
              "Stay on the active waiting screen from check 6 (`SHOW_PUSH_OR_TRANSFER`).",
              "Look across the card header, body, and footer for any Cancel or Switch Payment Method button.",
              "Record whether the button is missing (reproducing BUG-08) or present and functional.",
            ],
            expectedOutcome:
              "Explicitly records BUG-08 if no Cancel/Back control exists on the Push/Transfer waiting screen (or marks pass if fixed and cancels cleanly).",
          },
          {
            id: "act07-s03-c08",
            kind: "PARITY",
            label: "Single-use link race protection, step persistence & 10-second return-inquiry cooldown",
            detail:
              "Confirm a single-use link allows at most one `SUCCEEDED` payment, step cursors persist cleanly per attempt, and rapid return-URL refreshes honor the 10-second inquiry cooldown.",
            howTo: [
              "Try reopening a single-use `sbx_*` link that already reached `SUCCEEDED` in check 1 and confirm it displays Paid / Already Completed and blocks new attempts.",
              "On a redirect attempt returning to `/return/:attemptToken`, refresh twice within 2 seconds and inspect the Fake Rails request log (`{{fakeRailsFront}}`) to confirm the 10-second cooldown prevents hammering the bank with duplicate inquiry calls.",
            ],
            expectedOutcome:
              "Completed single-use links refuse duplicate payments deterministically, attempt step history is complete, and rapid return refreshes are throttled by the 10-second inquiry cooldown.",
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
        dataActionIds: ["cli-seed-sandbox-providers", "fr-reset-accounts", "sbx-seed-demo"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "All 5 client-action renderers and 9 collection modes run on `core-rs` with per-step cursor persistence, per-attempt engine binding, deterministic single-winner replay protection on PostgreSQL unique constraint `23505`, and a per-process 10-second return-inquiry cooldown.",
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
          "Rami opens a `sbx_*` checkout link to stress-test every failure mode from the built-in Sandbox Checkout Inspector drawer—5 LYD insufficient funds, 45/50 LYD daily spending limits, frozen accounts, auto-filled OTPs, wrong OTP `000000`, `+0.0500 LYD` amount mismatch, duplicate webhooks, and tampered HMAC webhooks—then proves the Live Plane Fence blocks every inspector endpoint on live `pl_*` links with `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`, and verifies the contextual Help Drawer and opt-in Return to Merchant receipt.",
        portal: "checkout-front",
        routePath: "/pay/:linkKey",
        persona: "Sandbox Integration Engineer (Rami) & Retail Payer",
        requiredAuthorities: [],
        estimatedMinutes: 23,
        beforeYouStart: [
          "Run Data Lab action `Reset Fake Rails Simulated Customer Accounts` (or `POST {{fakeRailsApi}}/portal-api/accounts/reset`) so the 5 LYD low-balance, 45/50 LYD daily-limit, and Frozen test accounts start in their clean default states.",
          "Have ONE active Sandbox link (`sbx_*`, e.g., `20.000 LYD`) AND ONE active Live link (`pl_*`) ready so you can test the Live Plane Fence in check 5.",
          "Open your `sbx_*` link at `{{checkoutFront}}/pay/<SBX_LINK_KEY>` and locate the floating Sandbox Inspector button.",
        ],
        glossary: [
          {
            term: "Sandbox Checkout Inspector",
            meaning:
              "A developer-only slide-over drawer visible exclusively on `sbx_*` links that lets engineers inspect test payer balances, auto-fill OTPs, and simulate bank bugs right inside Checkout.",
          },
          {
            term: "Live Plane Fence (`403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`)",
            meaning:
              "A hard server-side security wall ensuring simulator/inspector endpoints can NEVER be called against any real `pl_*` live payment link.",
          },
          {
            term: "Amount Mismatch (`+0.0500 LYD`)",
            meaning:
              "A simulated bank bug where the bank webhook claims it settled 50 dirhams more than requested. The gateway refuses to credit the wallet and opens a discrepancy case instead.",
          },
        ],
        learning: {
          whyItExists:
            "Engineers integrating a merchant storefront need one-click control over real-world bank errors in Sandbox—while production shoppers must be cryptographically fenced off from every simulator tool.",
          underTheHood:
            "`checkout-edge` tags sandbox inspector requests with `x-execution-plane: SANDBOX` and `x-sandbox-proxy` headers and passes `railCode` as a real query parameter. Any inspector call targeting a `pl_*` link is blocked unconditionally with `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`.",
          keyInvariants: [
            "Every sandbox inspector endpoint returns HTTP `403` (`SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`) when invoked for a Live `pl_*` link.",
            "A bank approval reporting `+0.0500 LYD` more than expected NEVER auto-credits the merchant wallet.",
            "Replaying an identical signed webhook deduplicates safely (only one ledger journal entry); a tampered HMAC webhook fails verification closed.",
            "Return-to-Merchant redirects are opt-in and validate safe `https://` URLs (blocking `javascript:` injection).",
          ],
          guideRefs: ["book-4-chapter-4.2", "book-7-chapter-7.1"],
          academyRefs: ["m5", "lab-customer-calls"],
          watchOutFor: [
            "Make sure your `sbx_*` link amount is at least `10.000 LYD` (e.g., `20.000 LYD`) so it cleanly exceeds both the `5.000 LYD` low-balance account and the remaining `5.000 LYD` on the `45/50 LYD` daily-limit account.",
            "Keep the Help Drawer open across different failure states to verify the reassurance warning telling customers NOT to pay twice during `VERIFYING` or `UNKNOWN`.",
          ],
        },
        checks: [
          {
            id: "act07-s04-c01",
            kind: "DIALOG",
            label: "Inspector Test Accounts — 5 LYD low balance, 45/50 LYD daily limit & Frozen account",
            detail:
              "Trigger all three bank-side decline scenarios on a `20.000 LYD` sandbox checkout link using the Inspector's Test Accounts tab.",
            howTo: [
              "Open a `20.000 LYD` `sbx_*` link at `{{checkoutFront}}/pay/<SBX_LINK_KEY>` and click the Sandbox Inspector button.",
              "Open the Test Accounts tab and copy the phone number of the 5 LYD low-balance account; attempt a Sadad/Edfali payment and observe the insufficient-funds decline.",
              "Repeat with the 45/50 LYD daily-limit account (only 5 LYD remaining today) and observe the daily-limit decline.",
              "Repeat with the Frozen test account and observe the account-frozen decline.",
            ],
            expectedOutcome:
              "All three declines fail cleanly with clear localized payer messages and zero ledger entries posted to the merchant wallet.",
          },
          {
            id: "act07-s04-c02",
            kind: "UI_BUTTON",
            label: "Inspector Test Account balance tools — `Set Exact`, `+5,000 LYD` & Movements",
            detail:
              "Top up the low-balance test account directly inside the Inspector drawer, inspect its Movements history, and re-run the checkout to succeed.",
            howTo: [
              "In the Sandbox Inspector → Test Accounts tab, select the 5 LYD low-balance test account from check 1.",
              "Click `Set Exact` (e.g., set to `100.000 LYD`), then click `+5,000 LYD`.",
              "Open the account's Movements tab inside the drawer to confirm the credit adjustments appear.",
              "Re-run the `20.000 LYD` checkout using that same test account phone number.",
            ],
            expectedOutcome:
              "Account balance updates immediately, Movements logs each credit, and the previously failing checkout now succeeds.",
          },
          {
            id: "act07-s04-c03",
            kind: "UI_BUTTON",
            label: "Inspector Live OTP & Simulator — Auto-fill OTP, Wrong OTP `000000` & Approve/Reject Push/QR",
            detail:
              "Use the Inspector's Live OTP & Simulator controls to drive OTP and Push/QR attempts directly from Checkout.",
            howTo: [
              "Start a Sadad OTP attempt with `0910000001` and open Inspector → Live OTP & Simulator tab.",
              "Click `Wrong OTP (000000)` to confirm invalid-OTP rejection triggers cleanly.",
              "Click `Auto-fill OTP` to populate the live Fake Rails OTP automatically and submit to reach `SUCCEEDED`.",
              "Start a QR/Push attempt (e.g., OnePay/LyPay) and test both `Reject` (on one attempt) and `Approve Push/QR` (on the next attempt).",
            ],
            expectedOutcome:
              "Wrong OTP `000000` rejects cleanly, Auto-fill OTP succeeds immediately, and Approve/Reject Push/QR drive live checkout status transitions.",
          },
          {
            id: "act07-s04-c04",
            kind: "INVARIANT",
            label: "Simulator attacks — `+0.0500 LYD` mismatch, Replay Duplicate Webhook & Tampered Webhook",
            detail:
              "Run all three simulated bank-webhook attacks from the Inspector drawer and verify money safety invariants hold.",
            howTo: [
              "On an active `sbx_*` attempt, open Inspector → Live OTP & Simulator and click `Approve +0.0500` (amount mismatch) and observe the rejection/discrepancy behavior (confirm wallet is NOT credited).",
              "On a `SUCCEEDED` attempt, note the merchant sandbox wallet balance, then click `Replay Duplicate Webhook` and verify the balance does NOT double-credit.",
              "Click `Fire Tampered Webhook` (bad HMAC signature) and verify the gateway rejects it fail-closed.",
            ],
            expectedOutcome:
              "Amount mismatch refuses auto-settlement without crediting the wallet; duplicate webhook deduplicates to a single ledger posting; tampered HMAC webhook fails verification.",
          },
          {
            id: "act07-s04-c05",
            kind: "INVARIANT",
            label: "Live Plane Fence blocks Sandbox Inspector on `pl_*` links (`403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`)",
            detail:
              "Prove the Inspector UI is hidden on live `pl_*` links AND direct API requests to sandbox inspector endpoints using a live `pl_*` key return HTTP 403.",
            howTo: [
              "Open a LIVE `pl_*` link at `{{checkoutFront}}/pay/<LIVE_PL_LINK_KEY>` and verify the Sandbox Inspector button does NOT appear anywhere on the page.",
              "Run the `curl` command below against Checkout Edge (`{{checkoutApi}}`) substituting your live `<LIVE_PL_LINK_KEY>`.",
              "Inspect the HTTP status code and exact JSON error code.",
            ],
            command:
              "curl -k -i \"{{checkoutApi}}/api/v1/pay/<LIVE_PL_LINK_KEY>/sandbox-accounts\"",
            expectedOutcome:
              "UI hides the Inspector completely on `pl_*` links, and the API unconditionally returns HTTP `403 Forbidden` with error code `SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`.",
          },
          {
            id: "act07-s04-c06",
            kind: "DIALOG",
            label: "Checkout Help Drawer — state-aware guidance, bilingual FAQs & support links",
            detail:
              "Verify the Help Drawer adapts its guidance for each payment state (`VERIFYING`, `UNKNOWN`, `FAILED`, `EXPIRED`, `CANCELLED`) and formats WhatsApp, phone, and email support links safely.",
            howTo: [
              "Open the Help / Need Help? button in Checkout during a `FAILED` or `CANCELLED` attempt and (if reachable in Act 8) during `VERIFYING`/`UNKNOWN`.",
              "Verify the contextual alert banner adapts to the state—specifically warning shoppers NOT to pay a second time when a payment is `VERIFYING` or `UNKNOWN`.",
              "Expand several FAQ items in both EN and AR, and inspect the `href` of the WhatsApp, `tel:`, and `mailto:` links to verify they include only the safe public attempt reference.",
            ],
            expectedOutcome:
              "Contextual alerts, bilingual FAQs, and WhatsApp/`tel:`/`mailto:` links render cleanly with the safe public reference and clear anti-double-pay guidance.",
          },
          {
            id: "act07-s04-c07",
            kind: "UI_BUTTON",
            label: "Payment Receipt screen and opt-in `Return to Merchant` button",
            detail:
              "Inspect the completed payment receipt details and verify the Return to Merchant redirect triggers safely.",
            howTo: [
              "Complete a `sbx_*` payment link configured with a valid `https://` return URL.",
              "On the `SUCCEEDED` receipt screen, verify reference number, payment rail, timestamp, fee breakdown, and total payable LYD amount, and test copying/printing the receipt.",
              "Click the opt-in Return to Merchant button and confirm clean navigation to the merchant's validated HTTPS return URL.",
            ],
            expectedOutcome:
              "Receipt displays exact authoritative server totals and reference details; Return to Merchant navigates safely only to a validated HTTPS URL.",
          },
          {
            id: "act07-s04-c08",
            kind: "PARITY",
            label: "Sandbox proxy headers (`x-execution-plane` / `x-sandbox-proxy`) & `railCode` query forwarding",
            detail:
              "Verify Checkout Edge passes `railCode` as a real query parameter and stamps sandbox proxy headers cleanly across inspector actions.",
            howTo: [
              "With DevTools (`F12` → Network tab) open on a `sbx_*` checkout link, open the Sandbox Inspector → Test Accounts tab and switch rails.",
              "Verify `GET /api/v1/pay/<SBX_LINK_KEY>/sandbox-accounts?railCode=...` returns HTTP `200` with rail-filtered test accounts.",
              "Re-confirm check 5's `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK` response on a `pl_*` key.",
            ],
            expectedOutcome:
              "All inspector tabs filter cleanly by `railCode` query parameter on `sbx_*` links and fail closed with `403` on every `pl_*` link.",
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
          note: "`checkout-edge` normalizes `railCode` as a real query parameter and stamps `x-execution-plane: SANDBOX` / `x-sandbox-proxy` headers on sandbox inspector calls; all inspector tools and the `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK` live fence match the documented contract.",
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
    subtitle:
      "Prove the gateway never double-charges during bank outages: inspect redacted transaction step logs, trigger `UNKNOWN` money-step chaos in Fake Rails, resolve all 17 Operator Case types under four-eyes governance, and verify the self-healing worker fleet.",
    chapterTag: "ACT 08 · CHAOS & RECOVERY",
    storyPrologue:
      "At peak afternoon traffic, a Libyan bank switch drops connections mid-confirmation. A payment hangs right after `pointOfNoReturn=true`, webhooks arrive twice or hit a temporary 503 lock, a late bank settlement arrives after checkout expired, and a buggy webhook reports `+0.0500 LYD` extra. Now you verify the platform's most important promise: never double-charge a customer, never fabricate a ledger entry, and resolve every anomaly through audited background workers and four-eyes operator cases.",
    storyEpilogue:
      "Every chaos scenario was absorbed without a single double-posted dirham or stranded payment link. `UNKNOWN` attempts stayed locked and un-retried until authoritative bank truth arrived; all 17 operator case types were triaged and resolved under maker-checker governance; and Late Success, Amount Mismatch, Outbox Relay read-model projections, Webhook parking, Consistency Audit, and 6-pass Housekeeping workers all ran cleanly.",
    personas: [
      "Operations Analyst (Admin Maker)",
      "Operations Checker (Admin Checker)",
      "Support Agent (SUPPORT role)",
      "Fake Rails Chaos Engineer ({{fakeRailsFront}})",
    ],
    estimatedMinutes: 90,
    steps: [
      {
        id: "act08-s01",
        actId: "act-08",
        sceneTitle: "Scene 8.1 · Transaction Forensics & Inbound Webhooks",
        title: "Cross-Merchant Transactions, Step Logs & Inbound Webhooks",
        narrative:
          "Before injecting chaos, Operations and Support inspect `/transactions` to verify cross-merchant forensics: testing all 8 attempt filters and all 4 inbound webhook filters, opening the 4-tab Transaction Detail dialog (proving step logs re-redact every OTP, API key, and secret), inspecting the Inbound Event drawer, confirming SHA-256 raw-body deduplication and `404 INBOUND_NOT_FOUND` anti-oracle collapse, and proving server-side amount redaction for the `SUPPORT` role.",
        portal: "admin-front",
        routePath: "/transactions",
        persona: "Operations Analyst (OPERATOR) & Support Agent (SUPPORT)",
        requiredAuthorities: ["TRANSACTION_READ", "INBOUND_WEBHOOK_READ"],
        estimatedMinutes: 18,
        beforeYouStart: [
          "Sign in to Admin Portal (`{{adminFront}}`) using your provisioned Admin (Maker) account and open Transactions (`/transactions`).",
          "Ensure there are completed transactions and inbound webhooks to inspect (from Act 7 payments, or run Data Lab action `Run Multi-Year Synthetic Seeder (COMPACT)`).",
          "Keep a terminal ready to send inbound webhook `curl` tests to Checkout Edge (`{{checkoutApi}}/api/v1/inbound/...`) and Admin Edge (`{{adminApi}}/api/v1/admin/...`).",
          "For check 6, have a `SUPPORT`-role admin user account available (or create one in Admin → Staff with `SUPPORT` role).",
        ],
        glossary: [
          {
            term: "Step Logs Re-Redaction",
            meaning:
              "Every HTTP request and response exchanged with a bank is sanitized before storage AND scrubbed a second time on read so OTPs, passwords, API keys, and card numbers always display as `[REDACTED]`.",
          },
          {
            term: "Raw-Body SHA-256 Deduplication",
            meaning:
              "Hashing the exact raw bytes of every incoming bank webhook so duplicate deliveries from a retrying bank switch are recognized immediately and never double-processed.",
          },
          {
            term: "Error Collapse (`404 INBOUND_NOT_FOUND`)",
            meaning:
              "Returning the exact same generic `404 INBOUND_NOT_FOUND` response whether the gateway slug, environment, path token, or signature target is unknown—so attackers cannot probe what exists.",
          },
          {
            term: "Server-Side Amount Redaction (`SUPPORT` role)",
            meaning:
              "Customer support staff can check whether a payment succeeded or failed using its public reference, while `core-rs` strips monetary LYD amounts from the JSON before sending it to the browser.",
          },
        ],
        learning: {
          whyItExists:
            "When a customer calls asking what happened to their payment, Operations needs second-by-second bank HTTP forensics without ever exposing secrets, OTPs, or existence oracles to attackers.",
          underTheHood:
            "`core-rs` re-redacts bank step logs on read, computes a raw-body SHA-256 digest on every inbound webhook entering `checkout-edge` (`/api/v1/inbound/:gateway/:env/:pathToken`), collapses unknown inbound targets into `404 INBOUND_NOT_FOUND`, and masks monetary amounts server-side for `SUPPORT` callers.",
          keyInvariants: [
            "Transaction Step Logs never render OTPs, API keys, bearer tokens, passwords, or raw card numbers—all sensitive fields show `[REDACTED]`.",
            "Delivering the exact same raw inbound webhook bytes twice deduplicates deterministically by SHA-256 hash.",
            "External inbound webhook requests to unknown gateways or path tokens always return `404 INBOUND_NOT_FOUND`.",
            "`SUPPORT` users receive redacted amounts directly from the server API, not just hidden via CSS.",
          ],
          guideRefs: ["book-7-chapter-7.1", "book-5-chapter-5.1"],
          academyRefs: ["m5", "lab-payment-reading", "lab-customer-calls"],
          watchOutFor: [
            "In check 6, open DevTools (`F12` → Network tab) while signed in as `SUPPORT` to verify the raw JSON response itself hides monetary amounts (not just visual masking).",
          ],
        },
        checks: [
          {
            id: "act08-s01-c01",
            kind: "ROUTE",
            label: "Payment Attempts tab — verify all 8 server-side filters",
            detail:
              "Exercise every filter control on `/transactions` Payment Attempts tab and confirm accurate server pagination and sorting.",
            howTo: [
              "Open `{{adminFront}}/transactions` on the Payment Attempts tab.",
              "Exercise all 8 filters individually and in combination: Merchant, Status, Rail, Route, Currency (`LYD`), Date Range, Amount Range, and Reference/ID Search.",
              "Verify row counts, pagination controls, and clear/reset behavior work cleanly without console errors.",
            ],
            expectedOutcome:
              "All 8 filters narrow the server-paginated list accurately with deterministic ordering and clean reset.",
          },
          {
            id: "act08-s01-c02",
            kind: "ROUTE",
            label: "Inbound Webhooks tab — all 4 filters & Inbound Event detail drawer",
            detail:
              "Switch to the Inbound Webhooks tab, test all 4 filters, and inspect a received webhook inside the detail drawer.",
            howTo: [
              "On `{{adminFront}}/transactions`, click the Inbound Webhooks tab.",
              "Test all 4 filters: Gateway, Status/Verdict, Date Range, and Reference/Hash Search.",
              "Click any inbound webhook row to open the Inbound Event slide-over drawer and inspect its signature verdict, raw-body SHA-256 hash, redacted headers, processing timeline, and linked attempt link.",
            ],
            expectedOutcome:
              "All 4 filters work accurately, and the Inbound Event drawer renders the signature verdict, SHA-256 hash, redacted headers, timeline, and linked attempt cleanly.",
          },
          {
            id: "act08-s01-c03",
            kind: "DIALOG",
            label: "Transaction Detail dialog — all 4 tabs & `[REDACTED]` step logs",
            detail:
              "Open a completed payment attempt in the Transaction Detail dialog and confirm all 4 tabs populate with zero unredacted secrets or OTPs.",
            howTo: [
              "On `/transactions` → Payment Attempts, click a Sadad or Edfali OTP attempt from Act 7 to open the Transaction Detail dialog.",
              "Inspect all 4 tabs: (1) Summary, (2) Step Logs, (3) Inbound Webhooks, and (4) Retry Group.",
              "In Step Logs, expand the request/response JSON of both the initiate and confirm steps and search visually for any OTP digits, API keys, or Authorization headers.",
            ],
            expectedOutcome:
              "All 4 tabs render accurate details; Step Logs display HTTP status codes and latencies while replacing every OTP, token, and credential with `[REDACTED]`.",
          },
          {
            id: "act08-s01-c04",
            kind: "INVARIANT",
            label: "Inbound webhook raw-body SHA-256 deduplication",
            detail:
              "Send the exact same signed inbound webhook body twice and prove the second delivery deduplicates safely without double-processing.",
            howTo: [
              "Either click `Replay Duplicate Webhook` from the Sandbox Inspector (Act 7 Scene 7.4) or resend an exact signed Fake Rails webhook payload twice to Checkout Edge (`{{checkoutApi}}/api/v1/inbound/<gateway>/sandbox/<pathToken>`).",
              "Refresh `{{adminFront}}/transactions` → Inbound Webhooks tab and locate the duplicate event.",
              "Verify both deliveries share the identical raw-body SHA-256 digest and the merchant wallet was credited only ONCE.",
            ],
            expectedOutcome:
              "The second identical raw payload is detected by its SHA-256 hash as an idempotent duplicate and never double-credits or re-transitions the attempt.",
          },
          {
            id: "act08-s01-c05",
            kind: "INVARIANT",
            label: "`404 INBOUND_NOT_FOUND` anti-oracle error collapse on unknown targets",
            detail:
              "POST inbound webhooks to an unknown gateway slug and to an unknown path token and confirm both return the exact same collapsed 404 response.",
            howTo: [
              "Run the `curl` command below against Checkout Edge (`{{checkoutApi}}`) hitting both a nonexistent gateway slug and a real gateway slug with a nonexistent path token.",
              "Compare the HTTP status code and JSON body of both responses.",
            ],
            command:
              "curl -k -i -X POST \"{{checkoutApi}}/api/v1/inbound/nonexistent-gw/live/faketoken12345\" -H 'Content-Type: application/json' -d '{\"event\":\"test\"}' && echo '' && curl -k -i -X POST \"{{checkoutApi}}/api/v1/inbound/sadad/live/wrongtoken99999\" -H 'Content-Type: application/json' -d '{\"event\":\"test\"}'",
            expectedOutcome:
              "Both calls return the exact same collapsed HTTP `404` with error code `INBOUND_NOT_FOUND`, revealing zero information about whether the gateway or token exists.",
          },
          {
            id: "act08-s01-c06",
            kind: "INVARIANT",
            label: "`SUPPORT` role server-side monetary amount redaction",
            detail:
              "Sign in with a `SUPPORT`-role staff account and prove monetary LYD amounts are redacted in the raw API JSON response itself.",
            howTo: [
              "Sign into Admin Portal (`{{adminFront}}`) in an incognito window as a `SUPPORT`-role user (create one via Admin → Staff if not already seeded).",
              "Open DevTools (`F12` → Network tab) and navigate to `{{adminFront}}/transactions`.",
              "Inspect the raw JSON response of `GET /api/v1/admin/transactions` and open one Transaction Detail dialog.",
            ],
            expectedOutcome:
              "The server API itself redacts monetary amounts for the `SUPPORT` role while keeping payment status, timestamps, and public attempt references visible.",
          },
          {
            id: "act08-s01-c07",
            kind: "PARITY",
            label: "Malformed UUID lookups return typed HTTP 400/404 instead of 500",
            detail:
              "Verify requesting a malformed transaction or inbound-webhook UUID from Admin Edge returns a clean typed 400/404 response.",
            howTo: [
              "Using your provisioned Admin account (`<ADMIN_EMAIL>` / `<ADMIN_PASSWORD>`), run the `curl` command below (or paste the URL in an authenticated browser tab) requesting `/transactions/not-a-uuid` and `/inbound-webhooks/not-a-uuid`.",
              "Verify both return structured HTTP `400` or `404` JSON errors rather than HTTP `500`.",
            ],
            command:
              "curl -k -s -c /tmp/admin-auth.txt -X POST \"{{adminApi}}/api/v1/admin/auth/login\" -H 'Content-Type: application/json' -d '{\"identifier\":\"<ADMIN_EMAIL>\",\"password\":\"<ADMIN_PASSWORD>\"}' >/dev/null && curl -k -i -b /tmp/admin-auth.txt \"{{adminApi}}/api/v1/admin/transactions/not-a-uuid\"",
            expectedOutcome:
              "Malformed UUIDs return typed HTTP `400`/`404` JSON responses (never HTTP `500`), while valid transaction lookups match the documented 4-tab contract.",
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
        dataActionIds: ["cli-seed-synthetic-compact", "cli-seed-sandbox-providers"],
        rustParity: {
          status: "EXACT",
          note: "Cross-merchant transaction reads, step-log re-redaction, SHA-256 inbound deduplication, `404 INBOUND_NOT_FOUND` collapse, and `SUPPORT` amount redaction match the documented contract; invalid UUID path parameters return typed HTTP `400`/`404` errors.",
          deviationIds: ["DEV-076"],
        },
      },
      {
        id: "act08-s02",
        actId: "act-08",
        sceneTitle: "Scene 8.2 · The Money-Step Retry Boundary",
        title: "Triggering `UNKNOWN` & Proving the Money-Step Retry Boundary",
        narrative:
          "You turn on Fake Rails chaos presets (`timeout_confirm`, `http_500`, and malformed HTTP 200) right after `pointOfNoReturn=true`. This proves the golden rule of payment engineering: once a money-moving bank debit crosses the wire and returns ambiguity, the attempt moves to `UNKNOWN`, locks the payment-link slot, NEVER auto-retries the debit, blocks checkout expiry (`ATTEMPT_EXPIRY_HELD_UNKNOWN`), runs read-only inquiry polling on `[5, 15, 30, 60, 120, 300]`s backoff, and escalates to P1 case `attempt.unknown:<id>`—while `InboundInboxWorker` cleanly retries transient `503 Retry-After: 30` events.",
        portal: "fake-rails-front",
        routePath: "/chaos",
        persona: "Fake Rails Chaos Engineer & Operations Analyst",
        requiredAuthorities: ["FAKE_RAILS_ADMIN", "TRANSACTION_READ", "OPERATOR_CASE_READ"],
        estimatedMinutes: 24,
        beforeYouStart: [
          "Open Fake Rails Tester Portal at `{{fakeRailsFront}}` and sign in using your provisioned Fake Rails admin account.",
          "Navigate to the Chaos page (`{{fakeRailsFront}}/chaos`) in Tab A, keep Admin Portal (`{{adminFront}}/transactions` and `/operator-cases`) open in Tab B, and have 2–3 fresh single-use `sbx_*` payment links ready in Tab C.",
          "Remember: reset Fake Rails chaos back to `NONE` (healthy) when you finish Scene 8.2 or before running ad-hoc bank inquiry in Scene 8.3.",
        ],
        glossary: [
          {
            term: "`UNKNOWN` Status (Money Uncertain)",
            meaning:
              "A protective holding state entered when a bank times out or returns a 500/garbled response AFTER a debit was already sent. We do not know if the customer was charged, so we freeze retries and ask the bank read-only (`INQUIRE`) instead.",
          },
          {
            term: "Payment-Link Slot Lock",
            meaning:
              "While an attempt is `UNKNOWN`, its payment link's usage slot stays reserved (`409` if someone tries paying again) so the shopper cannot accidentally pay twice.",
          },
          {
            term: "Inquiry Backoff Ladder (`[5, 15, 30, 60, 120, 300]`s)",
            meaning:
              "Automatic read-only bank status checks scheduled at 5s, 15s, 30s, 60s, 120s, and 300s after an `UNKNOWN` outcome. If all 6 fail to get a clear answer, a P1 human case opens.",
          },
          {
            term: "`ATTEMPT_EXPIRY_HELD_UNKNOWN`",
            meaning:
              "An audit event emitted when the expiry sweeper skips an `UNKNOWN` attempt whose checkout timer elapsed—proving we NEVER silently expire an uncertain debit.",
          },
        ],
        learning: {
          whyItExists:
            "Blindly retrying a timed-out bank debit is the #1 cause of double-charging customers in payment systems. Moving to `UNKNOWN`, locking the link slot, and switching strictly to read-only status inquiries eliminates duplicate debits.",
          underTheHood:
            "Right before sending a debit step marked `pointOfNoReturn=true`, the engine persists the boundary in PostgreSQL. On timeout, HTTP 500, or unparseable HTTP 200, it marks `moneyUncertain=true`, sets status `UNKNOWN`, keeps the slot locked, and schedules `PollWorker` (`[5, 15, 30, 60, 120, 300]`s). `ExpirySweeperWorker` refuses to expire `UNKNOWN` rows (`ATTEMPT_EXPIRY_HELD_UNKNOWN`).",
          keyInvariants: [
            "A step marked `pointOfNoReturn=true` is NEVER automatically retried after a timeout, HTTP 500, or malformed HTTP 200.",
            "While an attempt is `UNKNOWN`, its single-use payment-link slot remains locked (`409`) so the shopper cannot pay twice.",
            "`ExpirySweeperWorker` never marks an `UNKNOWN` attempt `EXPIRED`; it keeps it `UNKNOWN` and logs `ATTEMPT_EXPIRY_HELD_UNKNOWN`.",
            "`PollWorker` runs read-only `INQUIRE` calls on `[5, 15, 30, 60, 120, 300]`s intervals and opens deduplicated P1 case `attempt.unknown:<id>` once exhausted.",
            "`InboundInboxWorker` handles transient lock/retry conflicts with `503 Retry-After: 30` / `RETRY_PENDING` without ever dropping an inbound webhook.",
          ],
          guideRefs: ["book-7-chapter-7.1", "book-7-chapter-7.2"],
          academyRefs: ["m5", "m9", "lab-incident-unknown"],
          watchOutFor: [
            "Note on `SOCKET_RESET` in Fake Rails: Fake Rails performs a genuine TCP socket reset (terminating the connection without sending an HTTP response), simulating a real bank switch crash.",
            "Do NOT clear Fake Rails chaos until check 5 has confirmed the inquiry schedule and `attempt.unknown:<id>` escalation—then reset chaos back to `NONE`.",
          ],
        },
        checks: [
          {
            id: "act08-s02-c01",
            kind: "UI_BUTTON",
            label: "Inject `timeout_confirm` chaos in Fake Rails and verify zero auto-retry",
            detail:
              "Enable confirm-timeout chaos in Fake Rails for Sadad/Edfali, submit an OTP confirm (`pointOfNoReturn=true`), and verify the attempt moves to `UNKNOWN` with exactly ONE outbound confirm call.",
            howTo: [
              "In Fake Rails (`{{fakeRailsFront}}/chaos`), enable the `timeout_confirm` preset for `sadad` (or `edfali`) and save.",
              "Open a fresh single-use `sbx_*` checkout link (`{{checkoutFront}}/pay/<SBX_LINK_KEY>`), start a Sadad attempt with funded phone `0910000001`, enter the live OTP, and click Confirm.",
              "Wait for the timeout to trigger, then open `{{adminFront}}/transactions` and open the attempt's Step Logs tab.",
              "Count the number of outbound `confirm` calls and verify the merchant sandbox wallet balance did NOT change.",
            ],
            expectedOutcome:
              "Attempt enters `UNKNOWN`, Step Logs show strictly ONE outbound confirm call (zero automatic debit retry), and zero ledger entries post.",
          },
          {
            id: "act08-s02-c02",
            kind: "INVARIANT",
            label: "Inject `http_500` and malformed HTTP 200 after `pointOfNoReturn=true`",
            detail:
              "Repeat the post-`pointOfNoReturn` fault test with both HTTP 500 and truncated/garbled HTTP 200 responses from Fake Rails.",
            howTo: [
              "On `{{fakeRailsFront}}/chaos`, switch the confirm fault preset to `http_500` and run a fresh `sbx_*` Sadad OTP confirm with phone `0910000001`.",
              "Inspect the attempt in `/transactions`: confirm status is `UNKNOWN`, `moneyUncertain=true`, and only ONE confirm request was sent.",
              "Switch the confirm fault preset to malformed/truncated HTTP 200 JSON (or `SOCKET_RESET`), run another `sbx_*` confirm, and verify the exact same `UNKNOWN` + zero-retry behavior.",
            ],
            expectedOutcome:
              "Both `http_500` and malformed HTTP 200 mark `moneyUncertain=true`, transition the attempt to `UNKNOWN`, and never auto-retry the debit.",
          },
          {
            id: "act08-s02-c03",
            kind: "INVARIANT",
            label: "Single-use payment link stays locked (`409`) while attempt is `UNKNOWN`",
            detail:
              "Try starting a second checkout payment on the exact same single-use link while its first attempt is in `UNKNOWN` status.",
            howTo: [
              "Take the `<SBX_LINK_KEY>` from check 1 whose attempt is currently `UNKNOWN`.",
              "Open `{{checkoutFront}}/pay/<SBX_LINK_KEY>` in a fresh incognito tab AND run the `curl` command below attempting to initiate a new payment on that link.",
              "Verify the response refuses creating a second payment while the slot is reserved.",
            ],
            command:
              "curl -k -i -X POST \"{{checkoutApi}}/api/v1/pay/<SBX_LINK_KEY>/initiate\" -H 'Content-Type: application/json' -d '{\"railCode\":\"sadad\",\"fields\":{\"phone\":\"0910000001\"}}'",
            expectedOutcome:
              "Core refuses the second attempt with HTTP `409` (slot reservation held) so the customer cannot double-pay while the bank outcome is uncertain.",
          },
          {
            id: "act08-s02-c04",
            kind: "WORKER",
            label: "`ExpirySweeperWorker` holds `UNKNOWN` attempts (`ATTEMPT_EXPIRY_HELD_UNKNOWN`)",
            detail:
              "Confirm that once an `UNKNOWN` attempt passes its normal checkout expiry time, `ExpirySweeperWorker` leaves it `UNKNOWN` instead of expiring it.",
            howTo: [
              "Wait for an `UNKNOWN` attempt's checkout expiry window to pass (or inspect `ExpirySweeperWorker` in Admin → System → Workers and the attempt's audit/timeline events on `/transactions`).",
              "Verify the attempt status remains `UNKNOWN` (NOT `EXPIRED`) and the link slot remains reserved.",
              "Check the attempt's audit/timeline log for the `ATTEMPT_EXPIRY_HELD_UNKNOWN` event.",
            ],
            expectedOutcome:
              "The attempt stays `UNKNOWN`, the link slot stays held, and `ATTEMPT_EXPIRY_HELD_UNKNOWN` is recorded cleanly in the audit trail.",
          },
          {
            id: "act08-s02-c05",
            kind: "WORKER",
            label: "`PollWorker` `[5, 15, 30, 60, 120, 300]`s backoff → P1 case `attempt.unknown:<id>`",
            detail:
              "Verify the automatic inquiry schedule executes read-only status checks along the `[5, 15, 30, 60, 120, 300]`s ladder and opens P1 case `attempt.unknown:<id>` if chaos persists.",
            howTo: [
              "Keep Fake Rails inquiry chaos active temporarily, then open `{{adminFront}}/operator-cases/inquiries`.",
              "Locate the inquiry schedule created for your `UNKNOWN` attempt and inspect its attempt count and backoff schedule (`5s, 15s, 30s, 60s, 120s, 300s`).",
              "Verify each scheduled tick fires read-only `INQUIRE` requests (never a second `confirm` debit) and that exhausting the ladder creates a single deduplicated P1 case `attempt.unknown:<attempt-id>` in `/operator-cases`.",
            ],
            expectedOutcome:
              "Read-only inquiries follow the `[5, 15, 30, 60, 120, 300]`s backoff schedule and escalate once exhausted into deduplicated P1 case `attempt.unknown:<id>`.",
          },
          {
            id: "act08-s02-c06",
            kind: "WORKER",
            label: "`InboundInboxWorker` transient `503 Retry-After: 30` and `RETRY_PENDING` recovery",
            detail:
              "Verify that transient inbound webhook lock/processing errors return `503 Retry-After: 30` or queue as `RETRY_PENDING` and recover cleanly on worker retry.",
            howTo: [
              "Open Admin → System → Workers and confirm `InboundInboxWorker` is active and healthy.",
              "Inspect `/transactions` → Inbound Webhooks tab for any `RETRY_PENDING` / retried webhook rows (or trigger an inbound webhook while an attempt row is transiently locked).",
              "Verify the worker retries queued events cleanly until `PROCESSED` without losing the webhook payload.",
            ],
            expectedOutcome:
              "Transient processing conflicts signal `503` with `Retry-After: 30` or mark the inbox row `RETRY_PENDING`, and `InboundInboxWorker` completes processing cleanly on retry.",
          },
          {
            id: "act08-s02-c07",
            kind: "PARITY",
            label: "Verify chaos presets, `409` slot-reservation conflicts & real TCP `SOCKET_RESET`",
            detail:
              "Confirm Fake Rails chaos modes (including real TCP reset on `SOCKET_RESET`), pre-checked group slot locks (`409`), and per-step cursor persistence all behave cleanly end-to-end.",
            howTo: [
              "Confirm your check 1–5 results: zero debit auto-retries after `pointOfNoReturn=true`, deterministic `409` conflict on locked link slots, and deduplicated P1 `attempt.unknown:<id>` escalation.",
              "Now return to `{{fakeRailsFront}}/chaos` and reset all chaos presets back to `NONE` (healthy) so Scene 8.3 ad-hoc bank inquiries succeed.",
            ],
            expectedOutcome:
              "All chaos modes, slot reservation locks (`409`), and `UNKNOWN` P1 escalations behave deterministically with zero double debits, and Fake Rails is reset to healthy for Scene 8.3.",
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
          note: "The money-step retry boundary and `[5, 15, 30, 60, 120, 300]`s backoff ladder match the documented contract: transition errors use typed codes, group slot locks pre-check conflicts cleanly, per-step flow cursors persist atomically, and Fake Rails `SOCKET_RESET` performs a genuine TCP reset without an HTTP response.",
          deviationIds: ["DEV-017", "DEV-018", "DEV-046", "DEV-075", "DEV-077"],
        },
      },
      {
        id: "act08-s03",
        actId: "act-08",
        sceneTitle: "Scene 8.3 · The 17-Type Operator Cases Workbench",
        title: "Type-Aware Operator Cases Workbench & Gateway Inquiry Schedules",
        narrative:
          "You populate all 17 operator case types using the showcase seeder and run the live Operations Desk: testing bulk Assign, bulk Change State, and bulk Inquire Gateway (behind safeguard card `sg-bulk-inquiry`), performing a fast single-actor `acknowledge`, resolving an `UNKNOWN` payment through two-person Maker-Checker approval (`sg-resolve-unknown` → `202 OPERATOR_CASE`), steering Gateway Inquiry Schedules (`Run Now`, `Retry`, `Cancel`) plus ad-hoc bank inquiry (`POST /attempts/:id/inquire`), and verifying automatic SLA priority escalation (`P3 → P2 → P1`).",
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
        beforeYouStart: [
          "Make sure Fake Rails chaos (`{{fakeRailsFront}}/chaos`) has been reset back to `NONE` (healthy) so bank inquiries succeed in checks 5–6.",
          "Open two Admin Portal (`{{adminFront}}`) windows: Window A signed in using your provisioned Admin (Maker) account and Window B signed in using a separate Admin (Checker) account.",
          "Seed all 17 operator case types using the deployed binary command in check 1 (or Data Lab action `Backfill Operator Cases`).",
        ],
        glossary: [
          {
            term: "Type-Aware Operator Case (17 Types)",
            meaning:
              "Every anomaly—from `attempt.unknown` and `kyb-infected` to `outbox.parked` and `link.slot_drift`—renders a tailored evidence panel and standard operating procedure (SOP) runbook (`RB-01`–`RB-05`) instead of raw JSON.",
          },
          {
            term: "Single-Actor Triage vs Four-Eyes Resolution",
            meaning:
              "Acknowledging, assigning, or inquiring on a case is fast (single operator), whereas resolving an `UNKNOWN` money case ALWAYS requires two people (`202 OPERATOR_CASE` Maker-Checker) because it can move ledger funds.",
          },
          {
            term: "Ad-Hoc Gateway Inquiry (`POST /attempts/:id/inquire`)",
            meaning:
              "An on-demand read-only status check sent straight to the bank to settle an `UNKNOWN` payment immediately once a bank outage clears.",
          },
          {
            term: "SLA Priority Escalation (`P3 → P2 → P1`)",
            meaning:
              "`DeadlineWorker` watches case age and automatically bumps unaddressed overdue cases up from P3 to P2, and from P2 to P1, firing escalation alerts.",
          },
        ],
        learning: {
          whyItExists:
            "Automated workers catch every anomaly, but real humans verifying bank-portal statements must decide uncertain money outcomes. Dedicated evidence panels, runbooks, and four-eyes controls turn chaotic incidents into repeatable operations.",
          underTheHood:
            "Single-actor actions (`acknowledge`, `assign`, `inquire`) commit immediately with audit logs. Money-impacting resolutions (`resolve`) emit a `202` `OPERATOR_CASE` approval proposal; only after a separate Checker approves does the core engine transition the attempt, post balanced ledger entries (if `SUCCEEDED`), and close the case.",
          keyInvariants: [
            "All 17 operator case types render structured type-aware evidence cards and runbooks without crashing.",
            "`acknowledge` completes immediately as one operator; resolving an `UNKNOWN` case (`sg-resolve-unknown`) ALWAYS returns HTTP `202` and enforces Maker ≠ Checker.",
            "`DeadlineWorker` escalates breached SLA cases deterministically (`P3 → P2 → P1`) without duplicating cases.",
            "Manual `Run Now` and `POST /api/v1/admin/attempts/:id/inquire` run read-only bank status checks and settle/unlock the link immediately when the bank gives a conclusive verdict.",
          ],
          guideRefs: ["book-2-chapter-2.2", "book-7-chapter-7.2"],
          academyRefs: ["m5", "m9", "lab-incident-unknown", "lab-runbook-drill"],
          watchOutFor: [
            "Keep at least one `UNKNOWN` attempt from Scene 8.2 untouched for check 4 (four-eyes resolution) and one for check 6 (ad-hoc bank inquiry).",
            "Confirm the Bulk Inquire safeguard card (`sg-bulk-inquiry`) warns about bank rate-limiting before executing.",
          ],
        },
        checks: [
          {
            id: "act08-s03-c01",
            kind: "ROUTE",
            label: "Seed and inspect all 17 type-aware Operator Case types",
            detail:
              "Run the showcase backfill command, filter `/operator-cases` by priority/state/type, and open representative cases across all 17 types.",
            howTo: [
              "SSH into `{{serverHost}}` (`ssh <user>@{{serverHost}}`) and run the command below (which discovers the deployed `core-rs` binary and `DATABASE_URL` from `systemd`) — or trigger **Backfill Operator Cases** from UAT Studio Data Lab.",
              "Open `{{adminFront}}/operator-cases` in Window A (Admin Maker).",
              "Test filtering by Priority (`P1`, `P2`, `P3`), State (`OPEN`, `ACKNOWLEDGED`, `RESOLVED`), and Case Type.",
              "Click through representative cases across the seeded types to open `/operator-cases/:id` and verify each renders its type-specific evidence card, deduplication key, SLA timer, runbook (`RB-01`–`RB-05`), and entity deep link.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nDB_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=DATABASE_URL://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nDB_URL=$([ -n \"$DB_CRED\" ] && sudo cat \"$DB_CRED\" || sudo grep -h '^DATABASE_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nDB_CA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-ca://p' | tail -n1)\nDB_CERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-cert://p' | tail -n1)\nDB_KEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-key://p' | tail -n1)\nsudo env DATABASE_URL=\"$DB_URL\" ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} \"$CORE_BIN\" cases backfill",
            expectedOutcome:
              "Every populated case type opens cleanly with tailored context panels, deduplication keys, SLA countdowns, and working deep links (no raw JSON dumps or crashes).",
          },
          {
            id: "act08-s03-c02",
            kind: "DIALOG",
            label: "Bulk toolbar — Bulk Assign, Bulk Change State & Bulk Inquire Gateway safeguard card",
            detail:
              "Select multiple open cases on `/operator-cases` and run all three bulk toolbar actions, confirming the Bulk Inquire safeguard warning.",
            howTo: [
              "On `{{adminFront}}/operator-cases`, check the selection boxes next to 2–3 open cases.",
              "Click Bulk Assign in the floating bulk toolbar, assign them to your Admin Maker account, and verify the succeeded/skipped summary toast.",
              "Click Bulk Change State to transition eligible cases cleanly.",
              "Select 2 payment-related cases and click Bulk Inquire Gateway: inspect the Bulk Inquire safeguard card warning about bank rate-limiting, confirm, and check the result summary.",
            ],
            expectedOutcome:
              "All three bulk actions report exact succeeded/skipped counts, update rows cleanly, and write audit records.",
          },
          {
            id: "act08-s03-c03",
            kind: "UI_BUTTON",
            label: "Single-actor `Acknowledge` on `/operator-cases/:id`",
            detail:
              "Confirm an operator can acknowledge an open case immediately in one step without needing a second Checker.",
            howTo: [
              "In Window A (Admin Maker), open an `OPEN` case at `{{adminFront}}/operator-cases/:id`.",
              "Click Acknowledge and watch the status badge and audit timeline.",
            ],
            expectedOutcome:
              "Case immediately moves to `ACKNOWLEDGED` (`200 OK`) with the operator's name and timestamp recorded—no Checker approval required.",
          },
          {
            id: "act08-s03-c04",
            kind: "DIALOG",
            label: "Four-eyes `Resolve` (`sg-resolve-unknown`) → HTTP 202 `OPERATOR_CASE` approval",
            detail:
              "Propose resolving an `attempt.unknown:<id>` case as Maker, verify Maker self-approval is blocked, then approve as Checker to execute resolution.",
            howTo: [
              "In Window A (Admin Maker), open your `attempt.unknown:<id>` case from Scene 8.2.",
              "Click Resolve, pick the verified bank verdict (`SUCCEEDED` or `FAILED`), enter bank evidence notes (`Verified in bank settlement portal ref #8821`), confirm the Resolve Unknown safeguard card, and submit.",
              "Verify DevTools Network shows HTTP `202` creating a pending `OPERATOR_CASE` approval, and confirm Window A cannot self-approve it.",
              "Switch to Window B (Admin Checker), open the same `/operator-cases/:id` (or `/approvals`), approve the proposal, and verify the attempt status, ledger posting (if `SUCCEEDED`), and case `RESOLVED` state.",
            ],
            expectedOutcome:
              "Maker gets HTTP `202` and cannot self-approve (`403`); Checker approval executes the attempt resolution, posts balanced ledger entries if `SUCCEEDED`, and closes the case.",
          },
          {
            id: "act08-s03-c05",
            kind: "UI_BUTTON",
            label: "Gateway Inquiry Schedules (`/operator-cases/inquiries`) — Run Now, Retry & Cancel",
            detail:
              "Steer active, exhausted, and superseded gateway inquiry schedules directly from `/operator-cases/inquiries`.",
            howTo: [
              "Open `{{adminFront}}/operator-cases/inquiries` in Window A.",
              "On a pending inquiry schedule, click Run Now and confirm an immediate read-only inquiry executes.",
              "On an exhausted schedule, click Retry and confirm the backoff schedule re-arms cleanly.",
              "On a superseded/unneeded test schedule, click Cancel and confirm polling stops cleanly.",
            ],
            expectedOutcome:
              "`Run Now` triggers an immediate inquiry, `Retry` re-arms backoff, and `Cancel` cleanly halts further polling with audit entries.",
          },
          {
            id: "act08-s03-c06",
            kind: "API",
            label: "Ad-hoc gateway inquiry (`POST /api/v1/admin/attempts/:id/inquire`)",
            detail:
              "With Fake Rails healthy again, trigger a synchronous read-only bank inquiry on a remaining `UNKNOWN` attempt to resolve it automatically.",
            howTo: [
              "Ensure Fake Rails chaos (`{{fakeRailsFront}}/chaos`) is set to `NONE`.",
              "Grab the UUID (`<UNKNOWN_ATTEMPT_ID>`) of a remaining `UNKNOWN` attempt from Scene 8.2.",
              "Either click Inquire Gateway on its `/transactions` or `/operator-cases` page, OR run the `curl` command below against Admin Edge (`{{adminApi}}`).",
              "Refresh the attempt and its payment link to confirm the attempt transitioned out of `UNKNOWN` and unlocked/committed the link slot.",
            ],
            command:
              "curl -k -i -b /tmp/admin-auth.txt -H 'x-pg-csrf: 1' -X POST \"{{adminApi}}/api/v1/admin/attempts/<UNKNOWN_ATTEMPT_ID>/inquire\" -H 'Content-Type: application/json' -d '{}'",
            expectedOutcome:
              "Core synchronously queries Fake Rails, receives the authoritative verdict, transitions the attempt out of `UNKNOWN`, and unlocks or commits the payment-link slot cleanly.",
          },
          {
            id: "act08-s03-c07",
            kind: "WORKER",
            label: "`DeadlineWorker` automatic SLA priority escalation (`P3 → P2 → P1`)",
            detail:
              "Verify `DeadlineWorker` monitors case SLA deadlines and escalates overdue cases deterministically from P3 to P2 and from P2 to P1.",
            howTo: [
              "Open Admin Portal → System → Workers and verify `DeadlineWorker` is running with healthy recent ticks.",
              "Open `/operator-cases` and inspect cases that have SLA escalation history (or filter by `P1`/`P2` and open their Activity/Audit timeline).",
              "Verify escalations bump priority cleanly without creating duplicate case records and emit operator notices.",
            ],
            expectedOutcome:
              "Overdue cases escalate deterministically (`P3 → P2 → P1`) with audit trails and escalation notices and zero duplicate cases.",
          },
          {
            id: "act08-s03-c08",
            kind: "PARITY",
            label: "Four-eyes `OPERATOR_CASE` financial resolution & audit trail verification",
            detail:
              "Confirm the Checker-approved `OPERATOR_CASE` resolution from check 4 updated attempt state, double-entry ledger journals, and audit logs atomically.",
            howTo: [
              "Open the resolved attempt from check 4 in `{{adminFront}}/transactions`.",
              "Verify the attempt status matches the Checker-approved verdict (`SUCCEEDED` or `FAILED`).",
              "If resolved as `SUCCEEDED`, check the merchant's wallet movements on `/wallets` to confirm exactly one balanced ledger journal posted; if `FAILED`, confirm zero ledger posting and link slot release.",
            ],
            expectedOutcome:
              "Attempt status, balanced ledger postings, case closure, and Maker/Checker audit records match the approved resolution atomically.",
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
          note: "All 17 operator case types, gateway inquiry schedules, `DeadlineWorker` SLA escalations, and four-eyes `OPERATOR_CASE` financial resolutions run natively in `core-rs`.",
        },
      },
      {
        id: "act08-s04",
        actId: "act-08",
        sceneTitle: "Scene 8.4 · Late Success, Mismatch & The Worker Fleet",
        title: "Late Success, Amount Mismatch, Outbox Relay & Housekeeping Workers",
        narrative:
          "Finally, you verify the gateway's deep self-healing machinery: a Late Success bank confirmation arriving after `FAILED`/`EXPIRED` (posting the ledger once AND opening a P2 `LATE_SUCCESS` case), a `+0.0500 LYD` amount-mismatch refusal under the Trusted Facts rule, `OutboxRelayWorker` updating daily stats read models + fanning out merchant webhooks + parking poison topics into `outbox.parked:<topic>`, `MerchantWebhookWorker`'s 8-retry parking and 5-day auto-disable, `ConsistencyAuditWorker`'s `link.slot_drift` detection, and `ExpiryHousekeepingWorker`'s 6 bounded cleanup passes.",
        portal: "admin-front",
        routePath: "/operator-cases",
        persona: "Operations Analyst (OPERATOR) & Platform Engineer",
        requiredAuthorities: ["OPERATOR_CASE_READ", "SYSTEM_WORKER_READ", "TRANSACTION_READ"],
        estimatedMinutes: 24,
        beforeYouStart: [
          "Sign in to Admin Portal (`{{adminFront}}`) using your provisioned Admin (Maker) account and open `/operator-cases` in Tab A and System → Workers (`/system/workers`) in Tab B.",
          "Sign in to Merchant Portal (`{{merchantFront}}/portal/developers/webhooks`) in Tab C so you can watch webhook delivery retries and parking in check 6.",
          "Keep Fake Rails (`{{fakeRailsFront}}`) open in Tab D for Late Success and `+0.0500 LYD` amount-mismatch simulation.",
        ],
        glossary: [
          {
            term: "Late Success (`LATE_SUCCESS`)",
            meaning:
              "When a bank confirms a customer's money actually settled AFTER Checkout already marked the attempt `FAILED` or `EXPIRED`. The gateway posts the ledger accurately once AND opens a P2 case so Operations can alert the merchant/customer.",
          },
          {
            term: "Trusted Facts Rule",
            meaning:
              "Before crediting any wallet, the gateway cross-checks the bank's reported currency and amount against the original authoritative attempt. Even a `+0.0500 LYD` discrepancy blocks auto-settlement.",
          },
          {
            term: "Transactional Outbox (`OutboxRelayWorker`)",
            meaning:
              "Writing outbound events into `outbox_events` inside the exact same SQL transaction as the payment/ledger write so dashboard stats and merchant webhooks are guaranteed never to be lost on a crash.",
          },
          {
            term: "Parked Event / Parked Webhook",
            meaning:
              "A repeatedly failing outbox message or merchant webhook (after 8 exponential retries) moved aside into `PARKED` status so it never clogs healthy traffic and can be redelivered later.",
          },
          {
            term: "Slot Drift (`link.slot_drift`)",
            meaning:
              "A mismatch between a payment link's reserved/used slot counter and its actual attempts in the database, detected automatically by `ConsistencyAuditWorker`.",
          },
        ],
        learning: {
          whyItExists:
            "Real-world banks settle asynchronously, sometimes minutes after a checkout expires or with penny discrepancies. Transactional outbox relay, bounded webhook retries, consistency audits, and safe housekeeping keep money, dashboards, and merchant integrations accurate without human babysitting.",
          underTheHood:
            "`OutboxRelayWorker` processes `attempt.transitioned` events with adaptive polling delay, updating `rm_merchant_daily_stats` and `rm_route_daily_volumes` inside the same relay transaction while fanning out merchant webhooks. `ConsistencyAuditWorker` checks invariants like `link.slot_drift`, and `ExpiryHousekeepingWorker` runs 6 bounded cleanup passes using IANA timezone rules without ever deleting financial ledger or audit records.",
          keyInvariants: [
            "Late Success (`FAILED`/`EXPIRED` → `SUCCEEDED`) commits one balanced ledger entry AND automatically opens P2 case `LATE_SUCCESS`.",
            "Trusted Facts rule: a bank confirmation claiming `+0.0500 LYD` extra (or less) is NEVER auto-posted as a clean settlement.",
            "Failing merchant webhooks retry 8 times with exponential backoff before moving to `PARKED`; endpoints broken continuously for 5 days auto-disable with a merchant notice.",
            "`ConsistencyAuditWorker` detects and surfaces `link.slot_drift` whenever reserved/used link counters disagree with actual attempt rows.",
            "`ExpiryHousekeepingWorker` executes all 6 bounded cleanup passes without deleting financial ledger or immutable audit rows.",
          ],
          guideRefs: ["book-4-chapter-4.2", "book-7-chapter-7.1", "book-7-chapter-7.2"],
          academyRefs: ["m5", "m6", "m9"],
          watchOutFor: [
            "Make sure you verify the live worker heartbeats in Admin → System → Workers (`GET /api/v1/admin/system/workers`) across all 4 workers named in this scene.",
          ],
        },
        checks: [
          {
            id: "act08-s04-c01",
            kind: "INVARIANT",
            label: "Late Success (`FAILED`/`EXPIRED` → `SUCCEEDED`) credits once & opens P2 `LATE_SUCCESS` case",
            detail:
              "Confirm that when a bank reports a late settlement on an already failed/expired attempt, the ledger posts cleanly once and a P2 `LATE_SUCCESS` case opens.",
            howTo: [
              "Start a sandbox attempt on a `sbx_*` link and let it reach `FAILED` (e.g., via Reject or wrong OTP lockout) or `EXPIRED`.",
              "From Fake Rails (`{{fakeRailsFront}}`) or the Sandbox Inspector, deliver an authoritative signed bank confirmation webhook proving the funds actually settled for that attempt.",
              "Check `/transactions` (confirm status is now `SUCCEEDED` with one balanced ledger entry) and `/operator-cases` (filter for `LATE_SUCCESS`).",
            ],
            expectedOutcome:
              "Attempt transitions cleanly via the Late Success path, exactly one balanced ledger entry posts, and a P2 `LATE_SUCCESS` operator case opens automatically.",
          },
          {
            id: "act08-s04-c02",
            kind: "INVARIANT",
            label: "`+0.0500 LYD` amount-mismatch refusal under the Trusted Facts rule",
            detail:
              "Deliver a bank confirmation reporting `expectedAmount + 0.0500 LYD` and prove the gateway refuses to auto-credit the merchant wallet.",
            howTo: [
              "Start a fresh `sbx_*` checkout attempt (e.g., `20.000 LYD`) and note the merchant sandbox wallet balance.",
              "Trigger `Approve +0.0500` in the Sandbox Checkout Inspector (or send a signed Fake Rails webhook reporting `20.0500 LYD`).",
              "Verify the wallet balance did NOT increase, then open `{{adminFront}}/operator-cases` to inspect the discrepancy case showing exact expected (`20.0000`) vs reported (`20.0500`) decimal figures.",
            ],
            expectedOutcome:
              "Engine rejects auto-settlement, posts zero mismatched ledger entries, and opens an operator discrepancy case showing exact expected vs reported decimal LYD amounts.",
          },
          {
            id: "act08-s04-c03",
            kind: "WORKER",
            label: "`OutboxRelayWorker` updates daily stats read models and fans out merchant webhooks",
            detail:
              "Complete a payment and verify `OutboxRelayWorker` updates both merchant/route daily stats and queues the outbound merchant webhook delivery within seconds.",
            howTo: [
              "Note the current totals on Merchant Portal Dashboard (`{{merchantFront}}/portal/dashboard`) and Admin Portal route volumes.",
              "Complete one `25.000 LYD` payment via Checkout (`{{checkoutFront}}/pay/<SBX_LINK_KEY>`).",
              "Within 5 seconds, refresh the Merchant Dashboard, Admin route stats, and `/portal/developers/webhooks` → Deliveries log.",
            ],
            expectedOutcome:
              "Merchant daily stats (`rm_merchant_daily_stats`) and route daily volumes (`rm_route_daily_volumes`) increment atomically and the outbound merchant webhook delivery queues within seconds.",
          },
          {
            id: "act08-s04-c04",
            kind: "PARITY",
            label: "Transactional read-model projection & adaptive outbox drain cadence verification",
            detail:
              "Confirm `OutboxRelayWorker` acknowledges `attempt.transitioned` and writes daily read-model projections inside the same relay transaction while draining bursts adaptively.",
            howTo: [
              "Open Admin Portal → System → Workers (`GET /api/v1/admin/system/workers`) and locate `OutboxRelayWorker`.",
              "Run two payments back-to-back and verify outbox backlog drops promptly back to `0` (adaptive drain delay speeds up when events are queued) and dashboard daily totals match transaction sums exactly.",
            ],
            expectedOutcome:
              "`OutboxRelayWorker` drains queued `attempt.transitioned` events quickly with adaptive delay, updating daily stats projections atomically inside the relay transaction.",
          },
          {
            id: "act08-s04-c05",
            kind: "WORKER",
            label: "Poison outbox event parks cleanly and opens `outbox.parked:<topic>` case",
            detail:
              "Confirm an unprocessable outbox event exceeding max relay retries moves to `PARKED` without blocking healthy events and creates `outbox.parked:<topic>`.",
            howTo: [
              "Open `{{adminFront}}/operator-cases` and search/filter for `outbox.parked` (populated via `cases backfill` or a simulated poison outbox event).",
              "Verify the case key follows `outbox.parked:<topic>` and displays the failed topic, retry count, and diagnostic context.",
              "Complete a normal payment afterward to confirm healthy outbox topics continue relaying unaffected.",
            ],
            expectedOutcome:
              "Poison events park cleanly without head-of-line blocking healthy topics, and `outbox.parked:<topic>` surfaces clearly in `/operator-cases`.",
          },
          {
            id: "act08-s04-c06",
            kind: "WORKER",
            label: "`MerchantWebhookWorker` 8 exponential retries → `PARKED` & 5-day auto-disable",
            detail:
              "Point a sandbox webhook endpoint at an HTTP 500 receiver and verify exponential retry tracking, parking after 8 attempts, manual Redeliver eligibility, and 5-day auto-disable behavior.",
            howTo: [
              "In Merchant Portal (`{{merchantFront}}/portal/developers/webhooks`), add a sandbox webhook endpoint pointing to an unreachable or HTTP 500 test URL and click Send Test Event.",
              "Open the Deliveries tab and observe `MerchantWebhookWorker` recording failure status, HTTP error details, and increasing exponential backoff retry timestamps.",
              "Verify the worker configuration/status in Admin → System → Workers confirms parking after 8 retries (`PARKED`, still eligible for manual Redeliver) and automatic endpoint disable after 5 continuous days of failure with merchant notice.",
            ],
            expectedOutcome:
              "Failing deliveries retry with exponential backoff up to 8 attempts before moving to `PARKED` (eligible for manual Redeliver), and endpoints failing for 5 days auto-disable with a notification.",
          },
          {
            id: "act08-s04-c07",
            kind: "WORKER",
            label: "`ConsistencyAuditWorker` detects and surfaces `link.slot_drift`",
            detail:
              "Verify `ConsistencyAuditWorker` runs healthy periodic sweeps checking payment-link reserved/completed slot counts against actual attempts and surfaces `link.slot_drift` discrepancies.",
            howTo: [
              "Open Admin Portal → System → Workers and verify `ConsistencyAuditWorker` shows healthy recent ticks and zero crashes.",
              "In `/operator-cases`, filter for `link.slot_drift` (seeded via `cases backfill`) and open the case to confirm it displays expected vs actual slot counts and the linked payment link.",
            ],
            expectedOutcome:
              "`ConsistencyAuditWorker` sweeps cleanly and surfaces any reserved/completed counter divergence as a `link.slot_drift` operator case (or safely repairs it when repair mode is enabled).",
          },
          {
            id: "act08-s04-c08",
            kind: "WORKER",
            label: "`ExpiryHousekeepingWorker` 6 bounded cleanup passes without touching ledger/audit",
            detail:
              "Verify `ExpiryHousekeepingWorker` runs all 6 bounded cleanup passes (OTP/MFA challenges, stale invites, expired links, expired POS pairings, expired sessions/idempotency keys, expired approval proposals) while never deleting financial or audit rows.",
            howTo: [
              "Open Admin Portal → System → Workers (`{{adminFront}}/system/workers`) and locate `ExpiryHousekeepingWorker`.",
              "Confirm it reports healthy ticks with bounded batch metrics and zero lock-timeout errors.",
              "Optionally SSH into `{{serverHost}}` (`ssh <user>@{{serverHost}}`) and run the `journalctl` command below to confirm clean worker execution.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager -n 100",
            expectedOutcome:
              "All 6 bounded cleanup passes run cleanly with IANA timezone awareness, zero lock contention, and zero mutations to financial ledger or immutable audit tables.",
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
          note: "`OutboxRelayWorker` acknowledges `attempt.transitioned` and updates `rm_merchant_daily_stats` and `rm_route_daily_volumes` inside the same relay transaction, uses adaptive polling delay to drain busy queues faster, and runs housekeeping/consistency sweeps with full IANA timezone support.",
          deviationIds: ["DEV-036", "DEV-037", "DEV-078"],
        },
      },
    ],
  },
];
