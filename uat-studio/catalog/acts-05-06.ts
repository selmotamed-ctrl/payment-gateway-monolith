import type { StoryAct } from "./types.ts";

// Acts 5-6: Al-Noor Tech Onboarding & KYB, and Merchant Commerce & Sandbox Studio.
export const ACTS_05_06: StoryAct[] = [
  {
    "id": "act-05",
    "number": 5,
    "title": "Onboarding Al-Noor Tech — Public Signup, 5-Step KYB Dossier, Malware Quarantine & Four-Eyes Activation",
    "subtitle": "Walk a brand-new Libyan business from the public Merchant Portal landing page through account signup, 5-step KYB document upload, malware quarantine, sanctions screening, and two-person activation",
    "chapterTag": "Act 5 · Merchant Onboarding & KYB",
    "storyPrologue": "With the gateway cluster secured, Sandbox and Fake Rails running, and the four-layer payment catalog proven, our flagship merchant arrives. Founder Tariq Al-Mansouri and his co-founder and lead engineer Rami Al-Mahdi are launching Al-Noor Tech LLC in Tripoli — an electronics and software store that wants to accept Sadad, Edfali, Moamalat, LYPay, and in-store POS payments through one gateway instead of negotiating with twenty banks. Before Al-Noor Tech can collect a single Libyan Dinar (LYD), Tariq explores the public fee calculator, creates and verifies an account, and submits a 5-step Know-Your-Business (KYB) dossier, while Operations Lead Nadia Al-Werfalli, Compliance Analyst Noura Al-Ghariani, and Security Admin Salma Ben-Ali run antivirus quarantine, sanctions screening, and two-person (four-eyes) activation.",
    "storyEpilogue": "Al-Noor Tech LLC is now an ACTIVE merchant with verified beneficial owners (Tariq at 60%, Rami at 40%), encrypted KYB documents, cleared sanctions screening, and an auditable two-person activation record — while fake file uploads and EICAR test malware were quarantined safely without leaking internal details. Next, Tariq and Rami wire up Al-Noor's Live and Sandbox commerce workspace in Act 6.",
    "personas": [
      "Tariq Al-Mansouri (Founder & Merchant Admin — Al-Noor Tech LLC)",
      "Nadia Al-Werfalli (Operations Lead — Maker)",
      "Salma Ben-Ali (Security Admin — Independent Checker)",
      "Noura Al-Ghariani (Compliance Analyst — KYB Forensics)"
    ],
    "estimatedMinutes": 75,
    "steps": [
      {
        "id": "act05-s01",
        "actId": "act-05",
        "sceneTitle": "Scene 5.1 · The Front Door",
        "title": "Merchant Public Landing, Registration, Email Verification, Login & Google OAuth",
        "narrative": "Tariq visits the public Merchant Portal landing page to preview how Libya's payment rails work and test exact LYD fee calculations before registering Al-Noor Tech LLC. Here you verify the public simulator, decimal fee math, maintenance banner, full registration and email verification flow, login with 2FA, password reset, Google sign-in, and session cookie + CSRF protection.",
        "portal": "merchant-front",
        "routePath": "/",
        "persona": "Merchant Founder (Al-Noor Tech)",
        "requiredAuthorities": [],
        "estimatedMinutes": 18,
        "beforeYouStart": [
          "Confirm your target deployed environment (`{{serverHost}}`) is configured in UAT Studio Run Settings and have your provisioned Merchant, Admin (Maker), and Admin (Checker) credentials ready.",
          "Open your configured email inbox (`{{maildev}}` or your environment's SMTP inbox) in a separate browser tab so you can read verification emails, password-reset links, and OTP codes immediately.",
          "Open an incognito/private browser window at `{{merchantFront}}` (Merchant Portal) so no existing session cookie interferes with public landing and signup flows.",
          "Keep a terminal open ready to run `curl` checks against the Merchant Edge BFF at `{{merchantApi}}`."
        ],
        "glossary": [
          {
            "term": "Edge BFF (Backend-for-Frontend)",
            "meaning": "The public-facing HTTP gateway (`merchant-edge` at `{{merchantApi}}`) that browsers and curl talk to. It enforces cookies, CSRF headers, and rate limits before forwarding requests over encrypted mTLS to the core engine (`{{coreLive}}`)."
          },
          {
            "term": "Fee Bearer Mode",
            "meaning": "Who pays the payment processing fee: `MERCHANT_ABSORBS` (customer pays the sticker price, fee deducted from merchant), `PAYER_SURCHARGE` (fee added on top for the customer), or `SPLIT` (shared between both)."
          },
          {
            "term": "LYD & Dirhams",
            "meaning": "Libyan Dinars use 3 decimal places (1 LYD = 1,000 dirhams, e.g., `125.750 LYD`). All money math uses exact decimal arithmetic, never floating-point numbers."
          },
          {
            "term": "Session-bound CSRF token (`x-pg-csrf` header + `pg_csrf` cookie)",
            "meaning": "When cookie session mode is enabled (`SESSION_COOKIE_MODE=true`), every state-changing request (`POST`/`PUT`/`PATCH`/`DELETE`) must send the readable `pg_csrf` cookie value in the `x-pg-csrf` header. Missing or mismatched tokens are rejected with HTTP 403; a bearer token does not use this cookie check."
          },
          {
            "term": "HttpOnly Session Cookie",
            "meaning": "A browser cookie that JavaScript cannot read (`document.cookie` cannot see it), protecting login sessions from cross-site scripting (XSS) theft."
          }
        ],
        "learning": {
          "whyItExists": "Public signup and sign-in pages are the outermost security perimeter of the Merchant Portal. They must explain fees clearly to Libyan businesses while stopping CSRF attacks, password enumeration, and legacy identity-bypass endpoints.",
          "underTheHood": "Browser traffic enters through `merchant-edge` (`{{merchantApi}}`), which validates the HttpOnly session cookie and requires the matching session-bound `x-pg-csrf` token on mutations before proxying over mTLS 1.3 to `core-rs`. The core engine handles bcrypt cost-12 password hashing, cryptographically random verification/MFA tokens, explicit session-expiry clock checks, and Google OAuth exchange verification.",
          "keyInvariants": [
            "Landing-page fee previews compute exact decimal totals (never IEEE-754 floating-point drift like `.0000000001`).",
            "The retired endpoint `POST /api/v1/merchant/auth/verify-identity` permanently returns HTTP `410` with code `IDENTITY_VERIFICATION_RETIRED`.",
            "When authenticating with an HttpOnly session cookie, every `POST`/`PUT`/`DELETE` request missing the session-bound `x-pg-csrf` token is blocked with HTTP `403` before reaching the core engine.",
            "The maintenance mode banner reads public runtime status safely without requiring login or exposing internal admin details."
          ],
          "guideRefs": [
            "book-1-chapter-1.1",
            "book-1-chapter-1.2",
            "book-9-chapter-9.1"
          ],
          "academyRefs": [
            "m1",
            "m2",
            "m4"
          ],
          "watchOutFor": [
            "Always send API checks to `{{merchantApi}}` (the Merchant Edge BFF), not directly to `{{coreLive}}` (which requires internal server-side mTLS client certificates).",
            "If you toggle platform maintenance mode during check 3, remember to turn it back off before continuing to signup."
          ]
        },
        "checks": [
          {
            "id": "act05-s01-c1",
            "kind": "UI_BUTTON",
            "label": "Interactive 5-rail payment simulator on the public landing page",
            "detail": "Verify the interactive payment flow preview on the Merchant Portal home page switches cleanly across all 5 Libyan payment rails in both English and Arabic.",
            "howTo": [
              "Open `{{merchantFront}}/` in an incognito browser window and open DevTools (`F12` → Console tab).",
              "Locate the interactive payment rail simulator in the hero section near the top of the page.",
              "Click each of the 5 payment rails one by one: Sadad, Edfali, Moamalat, LYPay, and MobiCash.",
              "Click the language switcher (`EN` / `AR`) in the top navigation bar and repeat clicking through the rails in Arabic (RTL layout)."
            ],
            "expectedOutcome": "Each rail updates the simulated payment steps and status timeline cleanly in both English (LTR) and Arabic (RTL) with zero console errors or untranslated keys."
          },
          {
            "id": "act05-s01-c2",
            "kind": "UI_BUTTON",
            "label": "Exact LYD decimal fee calculator across all 3 fee-bearer modes",
            "detail": "Verify the public fee calculator computes exact Libyan Dinar amounts (3 decimal places, 1 LYD = 1,000 dirhams) with zero floating-point rounding drift.",
            "howTo": [
              "Scroll down on `{{merchantFront}}/` to the interactive Fee Calculator section.",
              "Type `125.750` into the transaction amount field.",
              "Select `MERCHANT_ABSORBS` (Merchant Pays Fee) and note the Payer Total, Gateway Fee, Platform Fee, and Merchant Net amounts.",
              "Switch to `PAYER_SURCHARGE` (Customer Pays Fee), then to `SPLIT` (Shared Fee), verifying the numbers add up cleanly in every mode."
            ],
            "expectedOutcome": "Payer total, gateway fee, platform fee, and merchant net reconcile to exact decimal LYD figures in all 3 modes with no floating-point artifacts (like `125.7500000001`)."
          },
          {
            "id": "act05-s01-c3",
            "kind": "ROUTE",
            "label": "Public maintenance banner on landing and login pages",
            "detail": "Verify the maintenance notice stays hidden during normal operation and displays bilingual advisory text on `/` and `/login` whenever maintenance mode is enabled.",
            "howTo": [
              "On `{{merchantFront}}/` and `{{merchantFront}}/login`, confirm no maintenance warning banner appears while the platform is operating normally.",
              "In a second browser window signed into Admin Portal (`{{adminFront}}`) using your provisioned Admin (Maker) account, open System Settings and check (or temporarily toggle) platform maintenance mode if permitted, then reload `{{merchantFront}}/` and `/login`.",
              "Toggle the language switcher (`EN` / `AR`) to inspect both English and Arabic banner copy, then turn maintenance mode back off."
            ],
            "expectedOutcome": "No banner appears during normal operation; when maintenance mode is active, a clean bilingual notice displays on `/` and `/login` without crashing public routes or leaking internal diagnostics."
          },
          {
            "id": "act05-s01-c4",
            "kind": "API",
            "label": "New merchant registration, resend verification, and email verification",
            "detail": "Register a brand-new founder account for Al-Noor Tech LLC, test resending the verification email, and confirm the verification link activates the email address.",
            "howTo": [
              "Navigate to `{{merchantFront}}/register` and fill in name `Tariq Al-Mansouri`, email `tariq.alnoor@example.ly`, and a strong password (e.g., `AlNoor#2026!Pass`), then click Register.",
              "Open the configured email inbox (`{{maildev}}` or your environment's SMTP inbox) and confirm a verification email arrived for `tariq.alnoor@example.ly`.",
              "Back on the verification notice screen, click Resend Verification Email (and click it repeatedly to verify rate-limiting protection triggers cleanly).",
              "Click the newest verification link in the email inbox (opens `/verify-email?token=...`) and wait for confirmation."
            ],
            "expectedOutcome": "Registration creates an unverified account, resend delivers a fresh email while honoring rate limits, and visiting the valid verification link marks the email verified."
          },
          {
            "id": "act05-s01-c5",
            "kind": "API",
            "label": "Password login, 2FA verification, and forgot/reset password flow",
            "detail": "Verify wrong passwords do not reveal whether an email exists, valid sign-in completes 2FA cleanly, and password reset replaces the old password.",
            "howTo": [
              "Go to `{{merchantFront}}/login` and try signing in as `tariq.alnoor@example.ly` with an intentionally wrong password (`WrongPass!123`), then try an unregistered email (`nobody@example.ly`). Compare both error messages.",
              "Sign in with the valid password (or with your provisioned Merchant account for this environment) and complete the 2FA challenge if prompted.",
              "Sign out, click Forgot Password (`/forgot-password`), submit `tariq.alnoor@example.ly`, and open the reset email in the configured email inbox (`{{maildev}}` or your SMTP inbox).",
              "Follow the `/reset-password` link, set a new password (`AlNoor#2026!New`), confirm the old password is now rejected, and sign in with the new password."
            ],
            "expectedOutcome": "Wrong-password and unknown-email errors return the same generic failure (no user enumeration); valid login + 2FA issues a session; password reset rotates the hash and invalidates the old password."
          },
          {
            "id": "act05-s01-c6",
            "kind": "ROUTE",
            "label": "Google OAuth start, callback, and invalid exchange rejection",
            "detail": "Verify the Google OAuth flow initiates cleanly when configured and rejects tampered or replayed exchange codes on `/auth/google/finish`.",
            "howTo": [
              "On `{{merchantFront}}/login`, inspect the Continue with Google button (if Google OAuth is configured in the target environment, click it to observe the redirect to `/api/v1/merchant/auth/google/start`).",
              "Open `{{merchantFront}}/auth/google/finish?code=tampered-invalid-code&state=bad-state` directly in the browser.",
              "Also run the curl command below to test submitting a tampered exchange code directly to the Merchant Edge BFF."
            ],
            "command": "curl -k -i -X POST \"{{merchantApi}}/api/v1/merchant/auth/google/exchange\" -H 'Content-Type: application/json' -d '{\"code\":\"tampered-invalid-code\",\"state\":\"bad-state\"}'",
            "expectedOutcome": "Tampered, expired, or replayed OAuth exchange codes are rejected cleanly with HTTP `400` or `401` and a friendly error screen (never a 500 crash or accidental session)."
          },
          {
            "id": "act05-s01-c7",
            "kind": "INVARIANT",
            "label": "Retired identity-verification endpoint permanently returns HTTP 410",
            "detail": "Confirm the retired legacy identity-verification endpoint can never be abused as an authentication bypass.",
            "howTo": [
              "Run the exact `curl` command below in your terminal against the Merchant Edge BFF (`{{merchantApi}}`).",
              "Inspect the HTTP status line and JSON error code returned in the response body."
            ],
            "command": "curl -k -i -X POST \"{{merchantApi}}/api/v1/merchant/auth/verify-identity\" -H 'Content-Type: application/json' -d '{}'",
            "expectedOutcome": "Returns HTTP `410 Gone` with error code `IDENTITY_VERIFICATION_RETIRED`."
          },
          {
            "id": "act05-s01-c8",
            "kind": "INVARIANT",
            "label": "Session cookie mode enforces the session-bound `x-pg-csrf` token on mutations",
            "detail": "When the environment enables `SESSION_COOKIE_MODE=true`, prove that an HttpOnly session cookie alone cannot perform a state-changing request unless the `pg_csrf` value is echoed in `x-pg-csrf`.",
            "howTo": [
              "Have your provisioned Merchant email (`<MERCHANT_EMAIL>`) and password (`<MERCHANT_PASSWORD>`) ready. First confirm the login response sets cookies and a readable `pg_csrf` cookie; if it returns a bearer token instead, cookie mode is off: record BLOCKED/N/A for this environment.",
              "Run the command below (replacing `<MERCHANT_EMAIL>` and `<MERCHANT_PASSWORD>`) to sign in and save the cookie jar to `/tmp/merchant-cookies.txt`. It reads the `pg_csrf` cookie value, sends a POST without `x-pg-csrf`, then sends it with the matching value.",
              "Compare the HTTP status codes of both requests. Never use a static value such as `1` or `true`: the server compares the header against the session-bound token."
            ],
            "command": "curl -k -s -c /tmp/merchant-cookies.txt -X POST \"{{merchantApi}}/api/v1/merchant/auth/login\" -H 'Content-Type: application/json' -d '{\"identifier\":\"<MERCHANT_EMAIL>\",\"password\":\"<MERCHANT_PASSWORD>\"}' >/dev/null && CSRF=$(awk '$6==\"pg_csrf\"{print $7}' /tmp/merchant-cookies.txt) && echo '--- WITHOUT CSRF (expect 403) ---' && curl -k -s -o /dev/null -w '%{http_code}\\n' -b /tmp/merchant-cookies.txt -X POST \"{{merchantApi}}/api/v1/merchant/auth/logout\" && echo '--- WITH SESSION-BOUND CSRF (expect 200/204) ---' && curl -k -s -o /dev/null -w '%{http_code}\\n' -b /tmp/merchant-cookies.txt -H \"x-pg-csrf: $CSRF\" -X POST \"{{merchantApi}}/api/v1/merchant/auth/logout\"",
            "expectedOutcome": "The cookie-authenticated `POST` without `x-pg-csrf` (or with a mismatched value) is blocked with HTTP `403` before reaching the core engine; echoing the `pg_csrf` cookie value in `x-pg-csrf` succeeds (`200` or `204`)."
          },
          {
            "id": "act05-s01-c9",
            "kind": "PARITY",
            "label": "Auth response contract, HttpOnly cookie flags, and Authorization forwarding",
            "detail": "Verify login responses set hardened cookie flags (`HttpOnly`, `SameSite`), check session expiry strictly against the server clock, hash passwords with bcrypt cost 12, and forward explicit `Authorization` headers verbatim.",
            "howTo": [
              "Run the `curl -k -i` login command below (replacing `<MERCHANT_EMAIL>` and `<MERCHANT_PASSWORD>`) and inspect the `Set-Cookie` headers and JSON response fields.",
              "Verify the session cookie includes `HttpOnly` and `SameSite` flags and never echoes the password or raw bcrypt hash.",
              "Check that sending an invalid `Authorization: Bearer invalid-token` header to `/api/v1/merchant/auth/me` is forwarded and rejected cleanly with `401`."
            ],
            "command": "curl -k -i -X POST \"{{merchantApi}}/api/v1/merchant/auth/login\" -H 'Content-Type: application/json' -d '{\"identifier\":\"<MERCHANT_EMAIL>\",\"password\":\"<MERCHANT_PASSWORD>\"}' && echo '--- BAD BEARER (expect 401) ---' && curl -k -s -o /dev/null -w '%{http_code}\\n' -H 'Authorization: Bearer invalid-token' \"{{merchantApi}}/api/v1/merchant/auth/me\"",
            "expectedOutcome": "Login sets hardened `HttpOnly` cookies and returns documented user/session JSON; invalid bearer tokens are rejected with HTTP `401`."
          }
        ],
        "apis": [
          "POST /api/v1/merchant/auth/register",
          "POST /api/v1/merchant/auth/email/verify",
          "POST /api/v1/merchant/auth/email/resend",
          "POST /api/v1/merchant/auth/login",
          "POST /api/v1/merchant/auth/mfa/verify",
          "POST /api/v1/merchant/auth/forgot-password",
          "POST /api/v1/merchant/auth/reset-password",
          "GET /api/v1/merchant/auth/google/start",
          "POST /api/v1/merchant/auth/google/exchange",
          "POST /api/v1/merchant/auth/verify-identity (410)"
        ],
        "workers": [
          "OutboxNotificationWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "pg-reset-onboarding",
          "cli-dev-users"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Authentication follows the documented wire contract: the edge forwards any caller `Authorization` header verbatim, MFA and verification tokens use cryptographically random UUIDv4 bytes, session expiry is checked explicitly against the server clock, and passwords are hashed with bcrypt cost 12.",
          "deviationIds": [
            "DEV-014",
            "DEV-015",
            "DEV-016",
            "DEV-082"
          ]
        }
      },
      {
        "id": "act05-s02",
        "actId": "act-05",
        "sceneTitle": "Scene 5.2 · The Five-Step KYB Dossier",
        "title": "Merchant Self-Service 5-Step KYB Onboarding Wizard",
        "narrative": "After verifying email and enrolling 2FA, Tariq opens `/portal/onboarding` to submit Al-Noor Tech LLC's legal profile, beneficial owners (capped at 100% total ownership), commercial registry documents (guarded by magic-byte inspection and a 10 MiB limit), and Libyan settlement bank details—verifying that Step 4 bank saving works reliably (regression check for BUG-06), then submitting, withdrawing, and re-submitting a clean application.",
        "portal": "merchant-front",
        "routePath": "/portal/onboarding",
        "persona": "Merchant Founder (Al-Noor Tech)",
        "requiredAuthorities": [
          "MERCHANT_ONBOARDING_SELF"
        ],
        "estimatedMinutes": 18,
        "beforeYouStart": [
          "Keep the newly registered `tariq.alnoor@example.ly` account from Scene 5.1 signed in at `{{merchantFront}}` (or register a fresh account if needed; you can clear old onboarding drafts via Data Lab action `Scoped Reset: Onboarding Drafts & KYB Revalidations`).",
          "Have a TOTP authenticator app (or `oathtool` / browser extension) handy so you can enroll 2FA in check 1.",
          "Prepare three synthetic test files in `/tmp` using the command in check 4: a valid PDF, a plain text file disguised as `.pdf`, and an 11 MiB oversized file. Never upload real personal IDs."
        ],
        "glossary": [
          {
            "term": "KYB (Know Your Business)",
            "meaning": "Regulatory verification of a company's legal existence, commercial registration, tax status, and real human owners before allowing it to accept customer money."
          },
          {
            "term": "Beneficial Owner (UBO)",
            "meaning": "Ultimate Beneficial Owner—any real person who owns or controls 25% or more of the business. Combined ownership across listed owners can never exceed 100%."
          },
          {
            "term": "Magic-Byte Sniffing",
            "meaning": "Checking the actual first bytes of an uploaded file (e.g., `%PDF-` for PDFs) rather than trusting the `.pdf` filename extension or browser MIME header, blocking disguised scripts or executables."
          },
          {
            "term": "Plane-Scoped Encrypted Object Store (`pgos2`)",
            "meaning": "The platform's shared encrypted file storage service where uploaded KYB scans are stored as encrypted blobs (never plaintext on disk) and referenced by `storage_object_id`."
          }
        ],
        "learning": {
          "whyItExists": "Central Bank of Libya PSP rules require complete business identity, beneficial ownership disclosure, authentic document scans, and a verified payout IBAN before a merchant can collect live funds.",
          "underTheHood": "The wizard persists a draft join request in PostgreSQL, validates UBO ownership totals (`<= 100%`), inspects raw file magic bytes and enforces a 10 MiB cap, encrypts uploaded files into the plane-scoped `pgos2` object vault (legacy `pgos1` is LIVE-only), and queues `KybScanWorker` to run antivirus scanning asynchronously.",
          "keyInvariants": [
            "Enrolling 2FA (MFA) is mandatory before an onboarding application can be submitted.",
            "The sum of beneficial owner ownership percentages can never exceed 100%.",
            "KYB document uploads enforce magic-byte verification (PDF/PNG/JPEG only) and a hard 10 MiB size cap regardless of file extension.",
            "Withdrawing a submitted application transitions status cleanly while keeping an immutable audit trail."
          ],
          "guideRefs": [
            "book-9-chapter-9.1",
            "book-9-chapter-9.2"
          ],
          "academyRefs": [
            "m4",
            "lab-kyb-desk"
          ],
          "watchOutFor": [
            "BUG-06 regression check: Step 4 (Bank Details) previously lacked a dedicated Save action and omitted bank fields in profile saves. Confirm payout bank fields now save and survive a full page reload.",
            "Use synthetic test PDFs/PNGs only—never upload real passports, national IDs, or bank statements."
          ]
        },
        "checks": [
          {
            "id": "act05-s02-c1",
            "kind": "INVARIANT",
            "label": "2FA (MFA) gate blocks onboarding submission until 2FA is active",
            "detail": "Confirm a brand-new merchant user cannot submit a KYB application until they enroll TOTP two-factor authentication.",
            "howTo": [
              "Sign in at `{{merchantFront}}` as the newly registered `tariq.alnoor@example.ly` user (before enabling 2FA) and open `{{merchantFront}}/portal/onboarding`.",
              "Observe the 2FA requirement gate/banner blocking onboarding submission.",
              "Follow the prompt to enroll TOTP 2FA (scan the QR code or copy the base32 secret into an authenticator app, then enter the 6-digit code).",
              "Reload `{{merchantFront}}/portal/onboarding`."
            ],
            "expectedOutcome": "Before 2FA enrollment, submission is blocked with a clear MFA prompt; once 2FA is verified and the page reloads, all 5 onboarding steps unlock."
          },
          {
            "id": "act05-s02-c2",
            "kind": "API",
            "label": "Step 1 — Business Profile saves and survives full page reload",
            "detail": "Fill in Al-Noor Tech LLC's legal profile on Step 1, save the draft, and reload the browser to confirm persistence.",
            "howTo": [
              "On Step 1 (Business Profile) of `/portal/onboarding`, enter Legal Name `Al-Noor Tech LLC`, Trade Name `Al-Noor Tech`, Commercial Registry `CR-TRI-2026-0041`, Industry/MCC `Electronics & Software`, City `Tripoli`, and contact details.",
              "Click Save / Continue to Step 2 and open DevTools (`F12` → Network tab) to confirm `PUT /api/v1/merchant/onboarding/join-request` returns HTTP `200`.",
              "Press `F5` to reload the browser page and verify Step 1 re-hydrates every saved field from `GET /api/v1/merchant/onboarding/join-request`."
            ],
            "expectedOutcome": "All business profile fields save cleanly with HTTP `200` and appear identically after reloading the page."
          },
          {
            "id": "act05-s02-c3",
            "kind": "API",
            "label": "Step 2 — Beneficial Owners add/delete and 100% ownership cap",
            "detail": "Add two owners totaling 100%, confirm the server blocks adding a third owner that exceeds 100%, and verify deleting and re-adding an owner works cleanly.",
            "howTo": [
              "Move to Step 2 (Beneficial Owners) of `/portal/onboarding`.",
              "Add owner #1: `Tariq Al-Mansouri` with `60%` ownership.",
              "Add owner #2: `Rami Al-Mahdi` with `40%` ownership and check that the ownership total displays `100%`.",
              "Try adding owner #3 (`Karim Test`, `10%`) to push the total to `110%` and observe the rejection.",
              "Delete `Rami Al-Mahdi`, verify the total drops to `60%`, then re-add `Rami Al-Mahdi` at `40%`."
            ],
            "expectedOutcome": "Ownership total sums to `100%`, adding a 10% third owner is rejected server-side with HTTP `400`, and deleting/re-adding an owner updates the list cleanly."
          },
          {
            "id": "act05-s02-c4",
            "kind": "API",
            "label": "Step 3 — KYB document uploads, magic-byte sniffing, and 10 MiB size cap",
            "detail": "Upload valid PDFs across required document types, then prove disguised text files and files larger than 10 MiB are rejected regardless of filename extension.",
            "howTo": [
              "Run the shell command below to create three test files: `/tmp/valid-kyb.pdf` (real PDF header), `/tmp/spoofed.pdf` (plain text disguised as `.pdf`), and `/tmp/too-large.pdf` (11 MiB PDF).",
              "On Step 3 (KYB Documents) of `/portal/onboarding`, upload `/tmp/valid-kyb.pdf` for required document types (such as Commercial Registry, Tax Certificate, and Owner ID Card).",
              "Try uploading `/tmp/spoofed.pdf` and inspect the error response in the UI and Network tab.",
              "Try uploading `/tmp/too-large.pdf` and inspect the size-limit rejection."
            ],
            "command": "printf '%%PDF-1.4\\n1 0 obj<<>>endobj\\ntrailer<<>>\\n%%%%EOF\\n' > /tmp/valid-kyb.pdf && echo 'this is plain text not a pdf' > /tmp/spoofed.pdf && { printf '%%PDF-1.4\\n'; dd if=/dev/zero bs=1M count=11 2>/dev/null; } > /tmp/too-large.pdf && ls -lh /tmp/valid-kyb.pdf /tmp/spoofed.pdf /tmp/too-large.pdf",
            "expectedOutcome": "Valid PDFs upload cleanly and enter `PENDING_SCAN` status; the disguised text `.pdf` fails magic-byte validation (`400`) and the 11 MiB file fails the 10 MiB cap (`400` or `413`)."
          },
          {
            "id": "act05-s02-c5",
            "kind": "UI_BUTTON",
            "label": "Step 4 — Settlement Bank Details persistence (BUG-06 regression check)",
            "detail": "Fill in Al-Noor Tech's Libyan bank payout details on Step 4 and verify they save reliably and reload without data loss (verifying the fix for BUG-06).",
            "howTo": [
              "Navigate to Step 4 (Bank Details) of `/portal/onboarding`.",
              "Enter Bank Name `Jumhouria Bank`, Account Holder `Al-Noor Tech LLC`, and a synthetic Libyan IBAN (e.g., `LY38021000021000012345678`).",
              "Open DevTools (`F12` → Network tab), click Save / Continue, and inspect the `PUT /api/v1/merchant/onboarding/join-request` request payload.",
              "Reload the page (`F5`) and return to Step 4 to confirm all three bank fields remained saved."
            ],
            "expectedOutcome": "Step 4 saves cleanly, the `PUT` payload includes all payout bank fields, and reloading preserves them (if a Save button is missing or fields drop on reload, mark FAILED and cite BUG-06)."
          },
          {
            "id": "act05-s02-c6",
            "kind": "UI_BUTTON",
            "label": "Step 5 — Submit application, withdraw draft, and re-submit",
            "detail": "Submit the completed 5-step application, verify draft fields lock, withdraw it back to editable state, and re-submit so Admin Operations can review it in Scene 5.3.",
            "howTo": [
              "On Step 5 (Review & Submit), confirm all checklist sections show green/complete and click Submit Application.",
              "Verify the application status badge changes to `SUBMITTED` and form fields become read-only.",
              "Click Withdraw Application and confirm the withdrawal dialog.",
              "Verify the status updates cleanly, then re-submit the application so Al-Noor Tech LLC is waiting in the Admin Join Requests queue for Scene 5.3."
            ],
            "expectedOutcome": "Submitting locks edits and places Al-Noor Tech in the admin review queue; withdrawing transitions cleanly with an audit entry; re-submitting returns it to `SUBMITTED`."
          },
          {
            "id": "act05-s02-c7",
            "kind": "UI_BUTTON",
            "label": "KYB document replacement upload after admin request",
            "detail": "Verify that when a compliance reviewer asks for a replacement document, the merchant can upload a new version without erasing the original historical file.",
            "howTo": [
              "In Scene 5.4 (or right now using a second tab logged into Admin Portal at `{{adminFront}}/kyb`), open one of Al-Noor Tech's uploaded KYB documents and trigger Request Replacement with a short note.",
              "Return to `{{merchantFront}}/portal/onboarding` (or the KYB notice banner) as Tariq and observe the replacement request prompt.",
              "Upload `/tmp/valid-kyb.pdf` as the replacement document."
            ],
            "expectedOutcome": "The replacement links to the prior document record, starts in `PENDING_SCAN`, notifies compliance reviewers, and keeps the previous document intact in history."
          },
          {
            "id": "act05-s02-c8",
            "kind": "PARITY",
            "label": "Encrypted object-store staging for uploaded KYB files",
            "detail": "Verify uploaded KYB files are stored as encrypted blobs in the shared object store (referenced by `storage_object_id` / `storage_key`) rather than unencrypted database byte columns.",
            "howTo": [
              "Open DevTools (`F12` → Network tab) on `/portal/onboarding` and inspect the JSON response from `GET /api/v1/merchant/onboarding/join-request`.",
              "Confirm each uploaded KYB document entry reports metadata (filename, MIME type, byte size, SHA-256 hash, scan status) and never dumps raw file bytes or encryption keys in the API payload.",
              "Verify in Scene 5.4 that Admin preview decrypts and streams the uploaded PDF cleanly from the encrypted object store."
            ],
            "expectedOutcome": "KYB upload responses match the documented JSON schema, blobs stage strictly via the encrypted object store, and no raw ciphertext or keys leak into API responses."
          }
        ],
        "apis": [
          "GET /api/v1/merchant/onboarding/join-request",
          "PUT /api/v1/merchant/onboarding/join-request",
          "POST /api/v1/merchant/onboarding/beneficial-owners",
          "DELETE /api/v1/merchant/onboarding/beneficial-owners/:id",
          "POST /api/v1/merchant/onboarding/kyb-documents",
          "POST /api/v1/merchant/onboarding/submit",
          "POST /api/v1/merchant/onboarding/join-request/withdraw"
        ],
        "workers": [
          "KybScanWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "pg-reset-onboarding"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "All onboarding routes and plane-scoped encrypted `pgos2` object-storage staging conform to the documented contract; uploaded document bytes are read exclusively through the object store via `storage_object_id` / `storage_key`.",
          "deviationIds": [
            "DEV-090"
          ]
        },
        "knownBugIds": [
          "BUG-06"
        ]
      },
      {
        "id": "act05-s03",
        "actId": "act-05",
        "sceneTitle": "Scene 5.3 · Screening & Four-Eyes Activation",
        "title": "Admin-Assisted Onboarding & Join Request Four-Eyes Review",
        "narrative": "Switching to the Admin Portal, Operations tests creating a white-glove admin-assisted merchant invite (with a one-time invitation token), then reviews Al-Noor Tech's submitted join request: assigning it, editing profile/UBOs/KYB files, running sanctions screening, pausing the SLA clock with Request Information, testing a four-eyes rejection on a test draft, and completing four-eyes approval so Al-Noor Tech becomes an active merchant.",
        "portal": "admin-front",
        "routePath": "/join-requests",
        "persona": "Admin Operations Maker (OPERATOR) + Admin Checker (SUPER_ADMIN)",
        "requiredAuthorities": [
          "JOIN_REQUEST_READ",
          "JOIN_REQUEST_REVIEW",
          "JOIN_REQUEST_APPROVE",
          "APPROVAL_DECIDE"
        ],
        "estimatedMinutes": 20,
        "beforeYouStart": [
          "Open two separate browser profiles or windows at `{{adminFront}}` (Admin Portal): sign in to Window A using your provisioned Admin (Maker) account and Window B using a separate provisioned Admin (Checker) account.",
          "Ensure Al-Noor Tech LLC's application from Scene 5.2 is in `SUBMITTED` status (or create a fresh invite in check 1).",
          "Keep your configured email inbox (`{{maildev}}` or SMTP inbox) open to verify merchant notification emails."
        ],
        "glossary": [
          {
            "term": "Maker-Checker (Four-Eyes Governance)",
            "meaning": "A security rule where the person who proposes a sensitive action (the Maker) can NEVER approve it themselves; a second authorized admin (the Checker) must review and approve it."
          },
          {
            "term": "Safeguard Card",
            "meaning": "A high-impact confirmation modal that summarizes the blast radius of a dangerous or irreversible action and requires a written reason before submitting."
          },
          {
            "term": "HTTP 202 Accepted (Pending Proposal)",
            "meaning": "Instead of executing a sensitive action immediately, the server returns `202` to confirm a pending approval proposal was created and is now waiting for a Checker."
          },
          {
            "term": "SLA Pause (`INFO_REQUESTED`)",
            "meaning": "When Operations asks a merchant for missing details, the internal review countdown pauses so Operations is not penalized while waiting on the merchant."
          }
        ],
        "learning": {
          "whyItExists": "Activating a merchant grants live access to Libyan payment rails and ledger wallets. Requiring sanctions screening, KYB verification, and two-person approval stops insider collusion and synthetic-merchant fraud.",
          "underTheHood": "Admin-assisted onboarding generates a one-time invitation token stored only as a cryptographic hash. Approving or rejecting a join request creates a `202` approval proposal (`JOIN_REQUEST`). When the Checker approves, the core engine atomically provisions the Merchant record, default LYD Wallet, primary Application, and Merchant Admin user in one database transaction.",
          "keyInvariants": [
            "Maker ≠ Checker is enforced server-side for both Approve and Reject proposals—self-approval always fails with HTTP `403`.",
            "An admin-assisted invitation token is shown exactly once in the creation modal and can never be retrieved again.",
            "Clicking Request Information transitions status to `INFO_REQUESTED` and pauses the review SLA clock.",
            "`JoinRequestExpiryWorker` expires abandoned drafts (30 days) and overdue SLA requests without touching approved merchants."
          ],
          "guideRefs": [
            "book-2-chapter-2.2",
            "book-9-chapter-9.1",
            "book-9-chapter-9.2"
          ],
          "academyRefs": [
            "m3",
            "m4",
            "lab-approval-desk"
          ],
          "watchOutFor": [
            "Never sign in with the same admin email in both windows—use two distinct provisioned Admin accounts: one as Maker and a separate account as Checker.",
            "Create a throwaway test draft for the Reject check (check 6) so Al-Noor Tech LLC stays available for the Approve check (check 7)."
          ]
        },
        "checks": [
          {
            "id": "act05-s03-c1",
            "kind": "DIALOG",
            "label": "Admin-assisted onboarding invite and one-time invitation token modal",
            "detail": "Create a new merchant join request from the Admin Portal and verify the one-time invitation token appears only once and never reappears after reload.",
            "howTo": [
              "In Window A (Admin Maker), open `{{adminFront}}/join-requests` and click New / Admin-Assisted Onboarding (`/join-requests/new`).",
              "Fill in a test partner business (e.g., `Benghazi Test Branch LLC`, founder email `branch.test@example.ly`) and submit the form.",
              "In the One-Time Invitation Token modal that appears, verify the copy button works and copy the token.",
              "Close the modal, reload the page (`F5`), and open the newly created join request detail view (checking the Network response too)."
            ],
            "expectedOutcome": "The join request is created, the plaintext invitation token appears once in the creation modal, and after reload neither the UI nor the API ever exposes the plaintext token again."
          },
          {
            "id": "act05-s03-c2",
            "kind": "ROUTE",
            "label": "Join Requests queue filters and reviewer self-assignment",
            "detail": "Filter the Join Requests queue by status, assignee, and search text, then open Al-Noor Tech's detail view and assign it to yourself.",
            "howTo": [
              "In Window A, go to `{{adminFront}}/join-requests`.",
              "Test filtering by Status (`SUBMITTED`), Assignee (`Unassigned`), and Search (`Al-Noor`).",
              "Click Al-Noor Tech LLC to open `/join-requests/:id`.",
              "Click Assign to me and observe the assignee chip and activity/audit feed."
            ],
            "expectedOutcome": "Queue filters narrow rows accurately; clicking Assign to me assigns the request to your Admin Maker account and records an audit entry."
          },
          {
            "id": "act05-s03-c3",
            "kind": "UI_BUTTON",
            "label": "Edit business profile, inspect Screening card, and Retry screening",
            "detail": "Update a profile detail on the join request, review the sanctions/PEP screening card, and trigger a fresh screening run.",
            "howTo": [
              "Inside Al-Noor Tech's `/join-requests/:id` detail page, click Edit Profile, adjust a minor field (such as street address or support phone), and click Save.",
              "Locate the Sanctions & PEP Screening card showing entity and beneficial-owner screening results.",
              "Click Retry screening and wait for the screening summary to refresh."
            ],
            "expectedOutcome": "Profile changes persist with a before/after audit diff; Retry screening re-runs sanctions/PEP checks and updates the screening timestamp and verdict."
          },
          {
            "id": "act05-s03-c4",
            "kind": "UI_BUTTON",
            "label": "Admin-side beneficial owner edits and KYB document upload/preview/review",
            "detail": "Verify Operations can manage UBOs and upload, preview, accept, reject, or delete unapproved draft KYB files directly inside the join request view.",
            "howTo": [
              "In the Beneficial Owners section of `/join-requests/:id`, inspect Tariq (60%) and Rami (40%); test editing a note or adding/removing a 0% test entry if allowed without exceeding 100%.",
              "In the KYB Documents section, upload `/tmp/valid-kyb.pdf` as an admin-supplied document, click Preview to view it inline, and test Accept on Al-Noor Tech's valid documents.",
              "Upload one extra draft document, test Reject (supplying a rejection reason), and test deleting an unapproved draft document."
            ],
            "expectedOutcome": "All UBO and KYB actions update the onboarding readiness checklist live while still enforcing the 100% ownership cap and file magic-byte rules."
          },
          {
            "id": "act05-s03-c5",
            "kind": "UI_BUTTON",
            "label": "7-point Onboarding Checklist and Request Information (SLA pause)",
            "detail": "Inspect the onboarding checklist and send a Request Information message to the merchant to verify the SLA timer pauses.",
            "howTo": [
              "Review the 7-point Onboarding Checklist card on `/join-requests/:id` and verify each completed requirement turns green.",
              "Click Request information, enter a clear message (e.g., `Please confirm your Tripoli branch phone number`), and submit.",
              "Check the status badge, SLA timer indicator, and your configured email inbox (`{{maildev}}` or SMTP inbox) for the merchant notification email.",
              "Have Tariq reply or re-submit from `{{merchantFront}}/portal/onboarding` (or move back to review) so the request is ready for approval in check 7."
            ],
            "expectedOutcome": "Status transitions to `INFO_REQUESTED`, the review SLA clock pauses, and the configured email inbox receives a bilingual notice addressed to the merchant."
          },
          {
            "id": "act05-s03-c6",
            "kind": "DIALOG",
            "label": "Maker Reject proposal via safeguard card returns HTTP 202 pending approval",
            "detail": "Propose rejecting the throwaway test branch invite from check 1 and confirm the safeguard card creates a pending four-eyes approval rather than rejecting immediately.",
            "howTo": [
              "Open the throwaway `Benghazi Test Branch LLC` join request created in check 1 (do NOT reject Al-Noor Tech).",
              "Click Reject to open the Reject Join Request safeguard card.",
              "Confirm the Submit button stays disabled until you type a substantive rejection reason, then enter `Test draft rejection for UAT` and submit.",
              "Open DevTools (`F12` → Network tab) to verify the response status is `202` and check the Pending Approval banner."
            ],
            "expectedOutcome": "API returns HTTP `202` creating a pending `JOIN_REQUEST` approval proposal; the join request stays un-rejected until a separate Checker decides."
          },
          {
            "id": "act05-s03-c7",
            "kind": "DIALOG",
            "label": "Maker Approve proposal, self-approval block, and Checker inline approval",
            "detail": "Propose activating Al-Noor Tech as Maker, verify Maker cannot approve their own proposal, then approve as Checker to provision the live merchant.",
            "howTo": [
              "In Window A (Admin Maker), open Al-Noor Tech LLC's `/join-requests/:id` page, click Approve, review the Approve Join Request safeguard card, enter reason `All KYB documents verified and screening clear`, and submit.",
              "Confirm the response is HTTP `202` and check that Window A does NOT let you approve your own proposal (any direct self-approve API call returns `403`).",
              "Switch to Window B (Admin Checker), open the same `/join-requests/:id` URL, and locate the inline Checker Approve / Reject banner.",
              "Click Approve as Checker, enter a review note, and confirm. Then open `/merchants` in Window B to find the newly provisioned Al-Noor Tech LLC."
            ],
            "expectedOutcome": "Maker self-approval is blocked (`403`); Checker approval atomically creates the ACTIVE Al-Noor Tech merchant, default LYD wallet, and primary application."
          },
          {
            "id": "act05-s03-c8",
            "kind": "WORKER",
            "label": "Automatic expiry of abandoned 30-day drafts and overdue SLAs",
            "detail": "Verify `JoinRequestExpiryWorker` is active and healthy, configured to expire abandoned drafts older than 30 days and overdue SLA windows without touching active merchants.",
            "howTo": [
              "In Window A (Admin Portal), open System → Workers (or query `/api/v1/admin/system/workers` via DevTools) and locate `JoinRequestExpiryWorker`.",
              "Confirm its status is healthy/running with recent heartbeat timestamps and zero unhandled errors.",
              "Verify Al-Noor Tech LLC's newly approved merchant remains ACTIVE and untouched across worker ticks."
            ],
            "expectedOutcome": "`JoinRequestExpiryWorker` reports healthy ticks; stale drafts/SLAs transition to `EXPIRED` with audit notices while approved merchants remain completely untouched."
          },
          {
            "id": "act05-s03-c9",
            "kind": "PARITY",
            "label": "Atomic merchant provisioning and timezone-aware expiry verification",
            "detail": "Verify that Checker approval provisioned the complete Merchant + default LYD Wallet + primary Application bundle atomically and that the expiry worker honors configured IANA timezones.",
            "howTo": [
              "In Admin Portal (`{{adminFront}}/merchants`), open Al-Noor Tech LLC's Merchant 360 page.",
              "Check the Wallets tab and confirm a default `LYD` wallet was created automatically with `0.000 LYD` balance.",
              "Check the Applications tab and confirm a primary application was provisioned automatically alongside the merchant record."
            ],
            "expectedOutcome": "Al-Noor Tech LLC has an ACTIVE merchant record, default LYD wallet, and primary application provisioned atomically by the Checker approval with matching audit records."
          }
        ],
        "apis": [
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
          "POST /api/v1/admin/approvals/:id/reject"
        ],
        "workers": [
          "JoinRequestExpiryWorker",
          "OutboxNotificationWorker"
        ],
        "transcripts": [],
        "safeguardCards": [
          "sg-approve-join-request",
          "sg-reject-join-request"
        ],
        "dataActionIds": [
          "pg-reset-onboarding",
          "cli-dev-users"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Join-request review, four-eyes merchant/wallet/application provisioning, and timezone-aware `JoinRequestExpiryWorker` execution all run natively in `core-rs`."
        }
      },
      {
        "id": "act05-s04",
        "actId": "act-05",
        "sceneTitle": "Scene 5.4 · The Malware Gate & KYB Forensics",
        "title": "Global KYB Document Queue, EICAR AV Quarantine & Expiry Automation",
        "narrative": "Before leaving onboarding, Compliance audits the global `/kyb` forensics queue—testing all 12 search/filter controls, secure inline document preview, accept/reject review decisions, duplicate SHA-256 detection across merchants, a live EICAR antivirus quarantine drill, and automated 30-day/7-day expiry warnings and grace-period suspension.",
        "portal": "admin-front",
        "routePath": "/kyb",
        "persona": "KYB / Compliance Reviewer (COMPLIANCE)",
        "requiredAuthorities": [
          "KYB_READ",
          "KYB_REVIEW",
          "OPERATOR_CASE_READ"
        ],
        "estimatedMinutes": 19,
        "beforeYouStart": [
          "Sign in to Admin Portal (`{{adminFront}}`) using your provisioned Admin (Maker) / Compliance account and open the KYB Documents section (`/kyb`).",
          "Keep Merchant Portal (`{{merchantFront}}/portal/onboarding`) open in another browser window so you can upload duplicate and EICAR test documents.",
          "Open your configured email inbox (`{{maildev}}` or SMTP inbox) to verify that infected-file notices stay neutral and never leak antivirus engine details."
        ],
        "glossary": [
          {
            "term": "EICAR Test String",
            "meaning": "A completely harmless 68-byte standard test string recognized by every antivirus scanner as simulated malware—safe for verifying quarantine without real viruses."
          },
          {
            "term": "Fail-Closed Antivirus Gate",
            "meaning": "Documents are never treated as safe until the scanner explicitly returns CLEAN. Unscanned, errored, or infected files cannot be previewed as clean or approved."
          },
          {
            "term": "Duplicate SHA-256 Detection",
            "meaning": "Comparing the cryptographic fingerprint (SHA-256 hash) of every uploaded file across all merchants to catch fraud rings reusing forged commercial registries."
          },
          {
            "term": "P1 Operator Case",
            "meaning": "A highest-priority operations alert created automatically by the system (for example `kyb-infected:<document-id>`) requiring immediate human investigation."
          }
        ],
        "learning": {
          "whyItExists": "Fraud rings often recycle the same forged commercial registry across shell companies or hide malware inside PDF uploads. Global KYB forensics catches duplicate files by hash, quarantines infected uploads fail-closed, and suspends merchants whose mandatory licenses expire.",
          "underTheHood": "`KybScanWorker` decrypts staged uploads from the plane-scoped `pgos2` object vault (legacy `pgos1` is LIVE-only), scans them via ClamAV (failing closed if the scanner flags malware or errors), quarantines infected blobs, marks the KYB document `REJECTED`, opens P1 operator case `kyb-infected:<id>`, and sends a neutral merchant notice. `KybExpiryWorker` sends 30-day and 7-day expiry reminders and suspends overdue merchants with reason `KYB_EXPIRED`.",
          "keyInvariants": [
            "Antivirus scanning is strictly fail-closed: unscanned or infected documents can never be previewed as clean or accepted.",
            "An infected upload opens P1 operator case `kyb-infected:<id>` and sends only a neutral notice to the merchant (never naming the AV engine or signature).",
            "Uploading the exact same file to two different merchants surfaces an immediate Duplicate SHA-256 match panel on `/kyb/:id`.",
            "Expired mandatory KYB documents past their grace period suspend merchant payment intake with reason `KYB_EXPIRED`."
          ],
          "guideRefs": [
            "book-9-chapter-9.3",
            "book-12-chapter-12.2"
          ],
          "academyRefs": [
            "m4",
            "lab-kyb-desk"
          ],
          "watchOutFor": [
            "Never put the EICAR test string inside a tracked git repository file—write it only to `/tmp/eicar-test.pdf` and delete it afterward.",
            "Confirm quarantined documents return a blocked/forbidden preview state rather than downloading raw bytes."
          ]
        },
        "checks": [
          {
            "id": "act05-s04-c1",
            "kind": "ROUTE",
            "label": "Global KYB queue with all 12 filter controls",
            "detail": "Verify every filter on `/kyb` narrows the server-paginated table accurately with matching badge counts.",
            "howTo": [
              "Open `{{adminFront}}/kyb` in Admin Portal.",
              "Exercise each of the 12 filter controls one by one: Status, Scan Verdict, Document Type, Owner vs Entity scope, Merchant, Join Request, Expiry Window, Duplicate Hash Flag, Revalidation Status, Uploaded Date Range, Reviewer, and Free-text Search.",
              "Reset filters between combinations and confirm table rows and total counts update smoothly without console errors."
            ],
            "expectedOutcome": "Every one of the 12 filters queries the server cleanly, updates row counts and status badges accurately, and resets cleanly."
          },
          {
            "id": "act05-s04-c2",
            "kind": "DIALOG",
            "label": "Secure inline document viewer on `/kyb/:id`",
            "detail": "Open a clean PDF and image document in `/kyb/:id` and verify decrypted streaming headers and viewer controls.",
            "howTo": [
              "Click a CLEAN PDF document from `/kyb` to open `/kyb/:id`.",
              "Open DevTools (`F12` → Network tab) and inspect the `GET /api/v1/admin/kyb/:id/content` response headers.",
              "Test the inline viewer's zoom, page navigation, and download controls, then repeat with an uploaded PNG/JPEG image if present."
            ],
            "expectedOutcome": "The decrypted file renders inside the secure viewer, and the response includes `X-Content-Type-Options: nosniff` and safe `Content-Disposition` headers."
          },
          {
            "id": "act05-s04-c3",
            "kind": "DIALOG",
            "label": "KYB Review dialog — Accept and Reject decisions",
            "detail": "Verify a compliance reviewer can accept a clean document with an expiry date or reject a document with a mandatory rejection reason.",
            "howTo": [
              "On `/kyb/:id` for a clean pending document, click Review to open the review dialog.",
              "Select Accept, enter a future expiry date (e.g., 1 year from today) and reviewer note `Verified against Tripoli CR registry`, and save.",
              "Open a second test document, click Review, select Reject, verify you cannot submit without a reason, enter `Blurry scan — please re-upload`, and save."
            ],
            "expectedOutcome": "Accept and Reject update the document status, record `reviewedAt`, write an audit log entry, and refresh merchant onboarding readiness immediately."
          },
          {
            "id": "act05-s04-c4",
            "kind": "INVARIANT",
            "label": "Duplicate SHA-256 hash matches across merchants",
            "detail": "Upload the exact same byte-for-byte PDF to two different join requests or merchants and confirm the duplicate hash alert links them together.",
            "howTo": [
              "Ensure `/tmp/valid-kyb.pdf` (from Scene 5.2) is uploaded to Al-Noor Tech's application.",
              "Upload the exact same `/tmp/valid-kyb.pdf` file to a second join request (such as the `Benghazi Test Branch LLC` draft from Scene 5.3).",
              "Open either document in `{{adminFront}}/kyb/:id` and scroll to the Duplicate SHA-256 Hash Matches panel."
            ],
            "expectedOutcome": "Both documents display the identical SHA-256 digest and cross-link to each other in the Duplicate Hash Matches panel so reviewers spot reused paperwork immediately."
          },
          {
            "id": "act05-s04-c5",
            "kind": "DIALOG",
            "label": "KYB Action dialog — Request Replacement and Request Revalidation",
            "detail": "Trigger both a replacement request and a periodic revalidation request with a due date and confirm the merchant receives bilingual notice.",
            "howTo": [
              "On `/kyb/:id` for an accepted or reviewed document, open the Actions menu and select Request Replacement.",
              "Enter a due date (7 days out) and clear instructions (`Please upload updated 2026 registry`), then submit.",
              "On another accepted document, trigger Request Revalidation with a due date and instructions.",
              "Check the configured email inbox (`{{maildev}}` or SMTP inbox) and the Merchant Portal (`/portal/onboarding`) to confirm both obligations appear without deleting the original historical document."
            ],
            "expectedOutcome": "Both replacement and revalidation obligations appear in the merchant portal, bilingual emails arrive in the email inbox, and prior verified documents remain intact."
          },
          {
            "id": "act05-s04-c6",
            "kind": "WORKER",
            "label": "Fail-closed EICAR antivirus quarantine drill",
            "detail": "Upload a file containing the harmless EICAR antivirus test string and prove the scanner quarantines it, opens a P1 operator case, and sends a neutral merchant notice.",
            "howTo": [
              "Run the command below to generate `/tmp/eicar-test.pdf` containing the standard EICAR antivirus test payload.",
              "Upload `/tmp/eicar-test.pdf` as a KYB document on a test join request (via Merchant Portal `/portal/onboarding` or Admin join-request upload).",
              "Wait a few seconds for `KybScanWorker` to scan the blob, then refresh `/kyb` and `/operator-cases` in Admin Portal.",
              "Check the configured email inbox (`{{maildev}}` or SMTP inbox) for the notice sent to the merchant, then delete `/tmp/eicar-test.pdf`."
            ],
            "command": "printf '%%PDF-1.4\\n%s\\n' 'X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*' > /tmp/eicar-test.pdf && ls -l /tmp/eicar-test.pdf",
            "expectedOutcome": "The blob is quarantined (preview blocked), the KYB document becomes `REJECTED`, P1 operator case `kyb-infected:<id>` opens in `/operator-cases`, and the merchant email states only a neutral upload rejection with zero AV signature names."
          },
          {
            "id": "act05-s04-c7",
            "kind": "WORKER",
            "label": "KYB expiry automation — 30-day/7-day warnings, `KYB_EXPIRED` suspension, and periodic revalidations",
            "detail": "Verify `KybExpiryWorker` tracks document expiry milestones, deduplicates notices, suspends merchants past grace with reason `KYB_EXPIRED`, and schedules periodic revalidations.",
            "howTo": [
              "In Admin Portal, check System → Workers to verify `KybExpiryWorker` is running with healthy recent ticks.",
              "Run Data Lab action `Backfill Operator Cases` (or inspect seeded expiring KYB fixtures in `/kyb` using the Expiry Window filter) to observe 30-day/7-day warning badges and revalidation tasks.",
              "Verify that any merchant suspended for `KYB_EXPIRED` displays the suspension reason on `/merchants/:id` and cannot accept new live checkouts."
            ],
            "expectedOutcome": "30-day and 7-day notices deduplicate cleanly per milestone, merchants past grace suspend with reason `KYB_EXPIRED`, and periodic revalidation items appear in `/kyb`."
          },
          {
            "id": "act05-s04-c8",
            "kind": "PARITY",
            "label": "Encrypted object-store KYB scanning and quarantine verification",
            "detail": "Confirm the antivirus scanner reads document bytes strictly from the plane-scoped encrypted `pgos2` object vault, enforces fail-closed quarantine on EICAR, and rejects records missing object-storage references.",
            "howTo": [
              "Open the quarantined EICAR document in `{{adminFront}}/kyb/:id` and confirm its scan verdict is `INFECTED` / `QUARANTINED`.",
              "Try calling `GET /api/v1/admin/kyb/:id/content` for the quarantined document (from DevTools or UI) and verify preview/download is refused.",
              "Verify the linked P1 case key in `/operator-cases` follows the exact format `kyb-infected:<document-id>`."
            ],
            "expectedOutcome": "Quarantined blobs cannot be downloaded or previewed as clean, the P1 case key matches `kyb-infected:<id>`, and all clean previews decrypt smoothly via the object store."
          }
        ],
        "apis": [
          "GET /api/v1/admin/kyb",
          "GET /api/v1/admin/kyb/:id",
          "GET /api/v1/admin/kyb/:id/content",
          "POST /api/v1/admin/kyb/:id/review",
          "POST /api/v1/admin/kyb/:id/request-replacement",
          "POST /api/v1/admin/kyb/:id/request-revalidation"
        ],
        "workers": [
          "KybScanWorker",
          "KybExpiryWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "pg-reset-onboarding",
          "cli-seed-case-showcase"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "`KybScanWorker` reads and decrypts uploaded documents exclusively from the plane-scoped `pgos2` object vault (legacy `pgos1` is LIVE-only) (legacy inline database ciphertext columns were removed); quarantine state, P1 case `kyb-infected:<id>`, and neutral merchant notices match the documented contract.",
          "deviationIds": [
            "DEV-090"
          ]
        }
      }
    ]
  },
  {
    "id": "act-06",
    "number": 6,
    "title": "Wiring Al-Noor's Workspace — Wallets, Apps, API Tokens, Webhooks, Sandbox Studio & Admin 360",
    "subtitle": "Configure Al-Noor Tech across the Live Merchant Portal, server-to-server External API, Sandbox Studio & Live Mirror, and Admin Merchant 360 emergency controls",
    "chapterTag": "Act 6 · Merchant Commerce & Sandbox Studio",
    "storyPrologue": "Now that Al-Noor Tech LLC is an active merchant, founder Tariq Al-Mansouri and lead engineer Rami Al-Mahdi wire up their storefront: inspecting wallet balances and statements, configuring applications, storing direct gateway credentials safely in the vault, inviting cashiers scoped to one store, minting `pg_live_` and `pg_test_` API tokens, subscribing to signed outbound webhooks, and rehearsing everything inside Sandbox Studio — while Operations Lead Nadia Al-Werfalli verifies that Admin Merchant 360 can oversee and freeze any wallet or channel in an emergency.",
    "storyEpilogue": "Al-Noor Tech's commerce workspace is wired across both LIVE and SANDBOX environments with strict token-prefix routing, HMAC-signed webhooks, least-privilege team roles, and verified Admin 360 kill switches. Everything from Acts 1–6 is now in place for the centerpiece hands-on test in Act 7: connecting a brand-new payment provider end-to-end against Fake Rails and tracing a 25 LYD charger sale from blank gateway to reconciled refund.",
    "personas": [
      "Tariq Al-Mansouri (Merchant Admin — Al-Noor Tech LLC)",
      "Rami Al-Mahdi (Lead Integration Engineer — Al-Noor Tech LLC)",
      "Nadia Al-Werfalli (Operations Lead — Maker)",
      "Salma Ben-Ali (Security Admin — Checker)"
    ],
    "estimatedMinutes": 85,
    "steps": [
      {
        "id": "act06-s01",
        "actId": "act-06",
        "sceneTitle": "Scene 6.1 · Live Merchant Control Room",
        "title": "Merchant Live Portal — Dashboard, Wallets, Applications, Credentials & Team",
        "narrative": "Tariq logs into the activated Merchant Portal to inspect dashboard metrics across timeframes, review wallet balances and statements, configure Al-Noor Tech's webstore application (splitting immediate edits from two-person governed edits), store write-only direct bank credentials, and invite an application-scoped cashier while verifying BUG-01 and BUG-03.",
        "portal": "merchant-front",
        "routePath": "/portal/dashboard",
        "persona": "Merchant Admin (Al-Noor Tech)",
        "requiredAuthorities": [
          "MERCHANT_WALLET_READ",
          "MERCHANT_APP_MANAGE",
          "MERCHANT_CREDENTIAL_MANAGE",
          "MERCHANT_TEAM_MANAGE"
        ],
        "estimatedMinutes": 20,
        "beforeYouStart": [
          "Confirm your target deployed environment (`{{serverHost}}`) is configured in UAT Studio Run Settings and have your provisioned Merchant credentials ready.",
          "Sign in to Merchant Portal (`{{merchantFront}}/login`) using your provisioned active Merchant account (or the activated Al-Noor Tech account from Act 5).",
          "Open your configured email inbox (`{{maildev}}` or SMTP inbox) in another tab so you can accept the cashier team invite in check 5.",
          "Open browser DevTools (`F12` → Network tab) before starting check 1 so you can inspect API query parameters and HTTP status codes."
        ],
        "glossary": [
          {
            "term": "Write-Only Vault Credentials (`MERCHANT_DIRECT`)",
            "meaning": "When a merchant enters their own bank API keys, the gateway encrypts them immediately. Future reads return only masked fingerprints—plaintext secrets can never be read back."
          },
          {
            "term": "Descriptive vs Sensitive Application Edit",
            "meaning": "Safe changes like a support email apply immediately (`200 OK`); money- or security-sensitive changes like allowed payment rails or callback domains return `202` and wait for admin approval."
          },
          {
            "term": "Closed Authority Catalogue",
            "meaning": "Every staff/team permission must come from a fixed list of known codes. Wildcard permissions like `*` or invented strings are always rejected with `400`."
          },
          {
            "term": "Application Scoping (`appScopeIds`)",
            "meaning": "Restricting a cashier or staff login to specific applications (for example, 'Tripoli Counter 1' only) so they get `403 Forbidden` on any other store's links or transactions."
          }
        ],
        "learning": {
          "whyItExists": "Merchants need daily self-service for balances, statements, credentials, and cashiers—while high-risk changes that affect fees, rails, or payout routing still require platform governance.",
          "underTheHood": "Dashboard cards query daily summary read models by period; wallets aggregate sharded ledger balances and immutable monthly statements; direct gateway secrets encrypt via the core KMS envelope; team permissions validate against a strict server-side enum.",
          "keyInvariants": [
            "Sensitive application edits return HTTP `202` and do not take effect until an admin Maker-Checker approval completes.",
            "Direct bank credentials are strictly write-only—no UI or API response ever returns the saved secret in plaintext.",
            "Team invites enforce closed role/authority sets (`MERCHANT_ADMIN`, `STAFF`, `CASHIER`) and reject wildcard `*`.",
            "Application-scoped cashiers receive HTTP `403` when requesting links, POS terminals, or payments outside their assigned `appScopeIds`."
          ],
          "guideRefs": [
            "book-2-chapter-2.1",
            "book-3-chapter-3.1",
            "book-9-chapter-9.4"
          ],
          "academyRefs": [
            "m2",
            "m4"
          ],
          "watchOutFor": [
            "BUG-03 (active known bug): Switching `/portal/dashboard` to `today` vs `last_7d|last_30d|last_90d` may send a period value that disagrees with the backend summary filter—record exactly what you observe.",
            "BUG-01 (resolved regression check): `/portal/wallets` previously sent a 404 request to `/options/applications`. Confirm no 404 appears in the Network tab."
          ]
        },
        "checks": [
          {
            "id": "act06-s01-c1",
            "kind": "API",
            "label": "Dashboard timeframe selector check (`today` vs 7/30/90 days — BUG-03)",
            "detail": "Toggle every timeframe option on the Merchant Dashboard and inspect the backend KPI request to verify or document BUG-03.",
            "howTo": [
              "Open `{{merchantFront}}/portal/dashboard` with DevTools (`F12` → Network tab) open.",
              "Click the timeframe selector and switch across `Today`, `Last 7 Days`, `Last 30 Days`, and `Last 90 Days`.",
              "Inspect the `GET /api/v1/merchant/dashboard?period=...` request URL, status code, and returned KPI totals for each option."
            ],
            "expectedOutcome": "Every timeframe returns HTTP `200` with matching period totals (if `period=today` returns an error or mismatches the backend summary filter, record the exact response under BUG-03)."
          },
          {
            "id": "act06-s01-c2",
            "kind": "API",
            "label": "Wallets list, BUG-01 regression check, monthly statements, and live balance refresh",
            "detail": "Verify the Wallets page loads with zero 404 dropdown calls (BUG-01), displays monthly statements, and refreshes live balances on demand.",
            "howTo": [
              "Open `{{merchantFront}}/portal/wallets` while watching the DevTools Network tab.",
              "Confirm there are no `404` requests (specifically checking that `/options/applications` no longer 404s per BUG-01).",
              "Open a wallet, switch to the Statements tab to verify statement rows load cleanly.",
              "Click Refresh live balance and confirm the balance request returns HTTP `200` with exact 3-decimal LYD figures."
            ],
            "expectedOutcome": "Zero 404 network errors occur on page load, monthly statements list cleanly, and Refresh live balance updates the exact sharded wallet balance."
          },
          {
            "id": "act06-s01-c3",
            "kind": "UI_BUTTON",
            "label": "Application edits — immediate descriptive edit vs HTTP 202 governed sensitive edit",
            "detail": "Verify safe descriptive edits apply immediately while sensitive policy/rail/callback edits queue for admin approval with HTTP 202.",
            "howTo": [
              "Navigate to `{{merchantFront}}/portal/applications` and open your primary application.",
              "Edit a descriptive field (such as display name or support email) and click Save; confirm HTTP `200` and immediate update.",
              "Next, propose a sensitive edit (such as adding a callback domain, changing allowed rails, or changing fee-bearer mode) and click Save.",
              "Check the Network tab for HTTP `202` and verify the UI displays a Pending Approval badge."
            ],
            "expectedOutcome": "The descriptive edit saves immediately (`200 OK`); the sensitive edit returns HTTP `202` and displays a Pending Approval indicator without mutating live settings yet."
          },
          {
            "id": "act06-s01-c4",
            "kind": "DIALOG",
            "label": "Direct gateway credentials creation and write-only secret redaction",
            "detail": "Save a `MERCHANT_DIRECT` bank credential set and prove the secret can never be read back in the UI or network payload.",
            "howTo": [
              "Open `{{merchantFront}}/portal/credentials` and click Add Credential (or Configure Direct Credentials).",
              "Choose a rail/gateway, enter a fake API key (`demo_key_123`) and fake secret (`super_secret_never_show_999`), and click Save.",
              "Reload the page (`F5`) with DevTools Network tab open.",
              "Inspect both the rendered screen and the `GET /api/v1/merchant/credentials` JSON response body for the string `super_secret_never_show_999`."
            ],
            "expectedOutcome": "The credential saves cleanly, the UI displays only a masked fingerprint/key version, and `super_secret_never_show_999` never appears in the DOM or network JSON."
          },
          {
            "id": "act06-s01-c5",
            "kind": "UI_BUTTON",
            "label": "Team roles (`MERCHANT_ADMIN`, `STAFF`, `CASHIER`) and single-app scoping",
            "detail": "Invite a Staff user and a Cashier restricted to a single application, then sign in as the cashier to confirm strict app isolation.",
            "howTo": [
              "Open `{{merchantFront}}/portal/team` and invite a `STAFF` user (`staff.alnoor@example.ly`).",
              "Invite a `CASHIER` user (`cashier.alnoor@example.ly`) and assign `appScopeIds` to only ONE application (create a second app first if only one exists).",
              "Open your configured email inbox (`{{maildev}}` or SMTP inbox), accept the cashier invitation in an incognito browser window, and sign in as the cashier.",
              "Confirm the cashier sees only their scoped app's POS/links and receives `403 Forbidden` if attempting to view another application's resources."
            ],
            "expectedOutcome": "Both roles invite cleanly; the scoped cashier can work inside their assigned application and is blocked (`403`) from accessing any other application."
          },
          {
            "id": "act06-s01-c6",
            "kind": "INVARIANT",
            "label": "Closed authority catalogue rejects wildcard `*` and unknown permissions",
            "detail": "Prove the backend rejects any API request attempting to grant wildcard `*` or unregistered permission codes to a team member.",
            "howTo": [
              "Sign in with your provisioned Merchant account (`<MERCHANT_EMAIL>`) and save the session cookie jar (or copy the cookie/header from DevTools).",
              "Run the `curl` command below (replacing `<MERCHANT_EMAIL>` and `<MERCHANT_PASSWORD>`) to attempt creating a team invite with `\"authorities\":[\"*\"]`.",
              "Inspect the HTTP status code and validation error response."
            ],
            "command": "curl -k -s -c /tmp/m-auth.txt -X POST \"{{merchantApi}}/api/v1/merchant/auth/login\" -H 'Content-Type: application/json' -d '{\"identifier\":\"<MERCHANT_EMAIL>\",\"password\":\"<MERCHANT_PASSWORD>\"}' >/dev/null && CSRF=$(awk '$6==\"pg_csrf\"{print $7}' /tmp/m-auth.txt) && curl -k -i -b /tmp/m-auth.txt -X POST \"{{merchantApi}}/api/v1/merchant/team\" -H 'Content-Type: application/json' ${CSRF:+-H \"x-pg-csrf: $CSRF\"} -d '{\"email\":\"wildcard.test@example.ly\",\"name\":\"Wildcard Test\",\"role\":\"STAFF\",\"authorities\":[\"*\"]}'",
            "expectedOutcome": "Server rejects the request with HTTP `400 Bad Request` validation error; wildcard `*` or unknown authority strings can never be stored."
          },
          {
            "id": "act06-s01-c7",
            "kind": "PARITY",
            "label": "Malformed UUID path parameters return clean HTTP 400/404 instead of 500",
            "detail": "Confirm requesting a non-UUID wallet or application ID returns a structured 400/404 error rather than an unhandled 500 server crash.",
            "howTo": [
              "Using the `/tmp/m-auth.txt` session cookie from check 6, run the `curl` command below against `/wallets/not-a-uuid` and `/applications/not-a-uuid`.",
              "Verify both return clean JSON errors with status `400` or `404` (never `500`)."
            ],
            "command": "curl -k -i -b /tmp/m-auth.txt \"{{merchantApi}}/api/v1/merchant/wallets/not-a-uuid\" && echo '' && curl -k -i -b /tmp/m-auth.txt \"{{merchantApi}}/api/v1/merchant/applications/not-a-uuid\"",
            "expectedOutcome": "Both endpoints return typed HTTP `400` or `404` JSON errors (never HTTP `500`), while valid IDs return the documented wallet/application payloads."
          }
        ],
        "apis": [
          "GET /api/v1/merchant/dashboard?period=today|last_7d|last_30d|last_90d",
          "GET /api/v1/merchant/wallets",
          "GET /api/v1/merchant/wallets/:id/statements",
          "POST /api/v1/merchant/wallets/:id/refresh-balance",
          "GET/PUT /api/v1/merchant/applications/:id",
          "GET/POST /api/v1/merchant/credentials",
          "GET/POST/PUT /api/v1/merchant/team"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-db-seed",
          "cli-dev-users"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Live portal commerce routes conform to the documented API contract. Invalid UUID path parameters are validated up front and return typed HTTP `400`/`404` responses rather than generic `500` errors.",
          "deviationIds": [
            "DEV-076"
          ]
        },
        "knownBugIds": [
          "BUG-01",
          "BUG-03"
        ]
      },
      {
        "id": "act06-s02",
        "actId": "act-06",
        "sceneTitle": "Scene 6.2 · API Tokens, Webhooks & External S2S",
        "title": "Merchant Developer API Tokens, Outbound Webhooks & External Server-to-Server API",
        "narrative": "Rami wires Al-Noor Tech's backend server to the gateway: minting one-time `pg_live_` and `pg_test_` API tokens with IP CIDR allowlists, creating Standard Webhooks endpoints with `whsec_` signing secrets, verifying HMAC `v1,<hmac>` signatures on delivered test events, and calling the External Server-to-Server API to prove plane isolation (`pg_test_` vs `pg_live_`) and strict scope enforcement.",
        "portal": "merchant-front",
        "routePath": "/portal/developers/tokens",
        "persona": "Merchant Developer (Rami)",
        "requiredAuthorities": [
          "MERCHANT_API_TOKEN_MANAGE",
          "MERCHANT_WEBHOOK_MANAGE"
        ],
        "estimatedMinutes": 22,
        "beforeYouStart": [
          "Sign in to Merchant Portal (`{{merchantFront}}`) using your provisioned Merchant account and open Developers → API Tokens (`/portal/developers/tokens`).",
          "Keep a scratchpad ready to paste your one-time `pg_live_...`, `pg_test_...`, and `whsec_...` secrets—they are shown only once at creation time.",
          "For check 3–5 (webhook signature verification), have a reachable test webhook receiver endpoint ready (or inspect a sandbox test delivery)."
        ],
        "glossary": [
          {
            "term": "Token Prefix Routing (`pg_live_` vs `pg_test_`)",
            "meaning": "Every API key starts with `pg_live_` (routes strictly to LIVE production data) or `pg_test_` (routes strictly to SANDBOX test data), making it impossible for a staging server to charge real customers."
          },
          {
            "term": "Standard Webhooks (`v1,<hmac>`)",
            "meaning": "An open webhook signing standard using three headers (`webhook-id`, `webhook-timestamp`, `webhook-signature`) signed with HMAC-SHA256 using your `whsec_` secret so your server can prove an event truly came from the gateway."
          },
          {
            "term": "IP CIDR Allowlist",
            "meaning": "A list of allowed server IP ranges (e.g., `198.51.100.0/24`) attached to an API token so stolen keys cannot be used from unauthorized IP addresses."
          },
          {
            "term": "SSRF Protection",
            "meaning": "Server-Side Request Forgery protection: live outbound webhooks refuse private/loopback URLs like `http://127.0.0.1` or `http://169.254.169.254` so nobody can trick the gateway into probing internal servers."
          }
        ],
        "learning": {
          "whyItExists": "Server-to-server integrations must never rely on browser redirects or permanent master keys. Scoped revocable tokens, IP allowlists, and cryptographically signed webhooks keep automated commerce secure.",
          "underTheHood": "`merchant-edge` inspects the `pg_live_` / `pg_test_` prefix to route External API requests to Core Live (`{{coreLive}}`) or Core Sandbox (`{{coreSandbox}}`). Tokens are stored only as SHA-256 hashes. `MerchantWebhookWorker` signs each outbound delivery using `HMAC-SHA256(base64Decode(whsec_), \"<id>.<timestamp>.<rawBody>\")`.",
          "keyInvariants": [
            "Plaintext API tokens (`pg_live_` / `pg_test_`) and webhook secrets (`whsec_`) appear exactly once at creation or rotation.",
            "`pg_test_` tokens can only create/read `sbx_*` sandbox links and `pg_live_` tokens can only create/read `pl_*` live links.",
            "Calling an endpoint without the required token scope fails closed with HTTP `403` and code `API_TOKEN_SCOPE_VIOLATION`.",
            "Revoking an API token invalidates it immediately with HTTP `401`."
          ],
          "guideRefs": [
            "book-4-chapter-4.2",
            "book-5-chapter-5.3"
          ],
          "academyRefs": [
            "m2",
            "m5"
          ],
          "watchOutFor": [
            "BUG-05 (active known bug): On `/portal/developers/tokens`, inspect whether the IP allowlist enable toggle is missing from the UI and whether scope hints display dots (e.g., `links.write`) instead of colons (`links:write`). Record what you see.",
            "Do not lose the `pg_test_` and `pg_live_` tokens you mint in check 1—you will reuse them in checks 2, 6, and 7."
          ]
        },
        "checks": [
          {
            "id": "act06-s02-c1",
            "kind": "DIALOG",
            "label": "Create `pg_live_` and `pg_test_` API tokens + BUG-05 UI inspection",
            "detail": "Mint one Live token and one Sandbox token, verify one-time secret display, and check the form for BUG-05 (missing IP allowlist toggle and dot-vs-colon scope hints).",
            "howTo": [
              "Open `{{merchantFront}}/portal/developers/tokens` and click Create Token.",
              "Inspect the form for BUG-05: check whether an IP Allowlist Enable toggle exists and whether scope hints show dot notation vs colon notation.",
              "Create a LIVE token with link create/read/cancel scopes, copy the `pg_live_...` secret from the one-time modal, and close the modal.",
              "Create a SANDBOX token with the same scopes, copy the `pg_test_...` secret, then reload the page (`F5`) and confirm neither plaintext secret can ever be viewed again."
            ],
            "expectedOutcome": "Both tokens display plaintext once with a copy button and show only masked prefixes after reload; any BUG-05 UI discrepancy is explicitly recorded in your check notes."
          },
          {
            "id": "act06-s02-c2",
            "kind": "API",
            "label": "IP CIDR allowlist restriction and immediate token revocation",
            "detail": "Attach an IPv4 CIDR allowlist to a test token, verify disallowed caller IPs fail, then revoke the token and verify immediate HTTP 401 rejection.",
            "howTo": [
              "Mint a throwaway `pg_test_` token (`$REVOKE_TOKEN`) and copy its token ID (`$TOKEN_ID`).",
              "Call `PUT /api/v1/merchant/developers/tokens/$TOKEN_ID/ips` (via UI or API) with an allowlist that excludes your current caller IP (e.g., `[\"203.0.113.0/24\"]`) and test calling `/api/v1/external/links` with `$REVOKE_TOKEN`.",
              "Update the allowlist to include your caller IP (`<YOUR_IP>/32`, or disable restriction) and confirm the call succeeds.",
              "Click Revoke on that token in `/portal/developers/tokens`, then re-run the `GET /api/v1/external/links` curl call."
            ],
            "command": "curl -k -i -H 'Authorization: Bearer <REVOKE_TOKEN>' \"{{merchantApi}}/api/v1/external/links\"",
            "expectedOutcome": "Requests from disallowed IPs are blocked; revoking the token immediately causes subsequent External API calls to fail with HTTP `401`."
          },
          {
            "id": "act06-s02-c3",
            "kind": "DIALOG",
            "label": "Create outbound webhook endpoint, capture `whsec_`, and verify SSRF guard",
            "detail": "Register a webhook endpoint on `/portal/developers/webhooks`, save the one-time `whsec_` signing secret, and verify private/loopback URLs are rejected in live mode.",
            "howTo": [
              "Open `{{merchantFront}}/portal/developers/webhooks` and click Add Endpoint.",
              "First try entering a private/loopback URL like `http://127.0.0.1:9999/hook` or `http://169.254.169.254/latest/meta-data` in LIVE mode and verify SSRF protection rejects it.",
              "Next enter a valid HTTPS webhook URL (e.g., `https://example.com/webhooks/alnoor` or a test webhook collector URL), select payment event topics (`payment.succeeded`, `payment.failed`), and click Save.",
              "Copy the one-time `whsec_...` signing secret from the confirmation modal, reload the page, and confirm the secret is no longer visible."
            ],
            "expectedOutcome": "SSRF-unsafe private/loopback URLs are rejected in live mode; the valid HTTPS endpoint registers cleanly and displays its `whsec_` signing secret exactly once."
          },
          {
            "id": "act06-s02-c4",
            "kind": "UI_BUTTON",
            "label": "Rotate webhook secret, send test event, filter deliveries, and redeliver",
            "detail": "Exercise full webhook lifecycle controls: secret rotation, test-event dispatch, delivery log filtering, and manual redelivery.",
            "howTo": [
              "Open the webhook endpoint created in check 3 on `/portal/developers/webhooks`.",
              "Click Rotate Secret, confirm the dialog, and save the new one-time `whsec_...` signing secret.",
              "Click Send Test Event and wait 2–3 seconds for the delivery row to appear in the Deliveries log table.",
              "Filter Deliveries by status and event type, then click Redeliver on a delivery row and observe a fresh attempt entry."
            ],
            "expectedOutcome": "Secret rotation issues a fresh `whsec_`, Send Test Event creates a delivery record showing HTTP status and latency, filters narrow logs accurately, and Redeliver queues a new attempt."
          },
          {
            "id": "act06-s02-c5",
            "kind": "INVARIANT",
            "label": "Verify Standard Webhooks `v1,<hmac>` signature byte-for-byte",
            "detail": "Independently compute the Standard Webhooks HMAC-SHA256 signature on a delivered test event and prove it matches the `webhook-signature` header.",
            "howTo": [
              "Capture the `webhook-id`, `webhook-timestamp`, `webhook-signature`, and exact raw JSON body from a test delivery (either via your test webhook receiver or by inspecting a sandbox test delivery).",
              "Run the Bun verification one-liner below, substituting your `whsec_...` secret, headers, and raw body.",
              "Compare the computed `v1,<base64>` string against the received `webhook-signature` header."
            ],
            "command": "bun -e 'const crypto=require(\"node:crypto\"); const secret=\"<WHSEC_SECRET>\".replace(/^whsec_/,\"\"); const id=\"<WEBHOOK_ID>\"; const ts=\"<WEBHOOK_TS>\"; const body=`<RAW_JSON_BODY>`; const sig=\"v1,\"+crypto.createHmac(\"sha256\",Buffer.from(secret,\"base64\")).update(`${id}.${ts}.${body}`).digest(\"base64\"); console.log(\"computed:\", sig);'",
            "expectedOutcome": "The computed `v1,<base64>` HMAC signature matches the delivered `webhook-signature` header byte-for-byte."
          },
          {
            "id": "act06-s02-c6",
            "kind": "API",
            "label": "External S2S API link create/list/cancel & strict Live vs Sandbox plane routing",
            "detail": "Call the External Server-to-Server API with both `pg_test_` and `pg_live_` tokens to prove each prefix creates and reads strictly inside its own plane.",
            "howTo": [
              "Run the command below with your `pg_test_` token to create a sandbox link (`sbx_*`), list links, and cancel it.",
              "Repeat with your `pg_live_` token to confirm it creates a live link (`pl_*`) and lists only live links.",
              "Attempt to fetch or cancel the `sbx_*` link key using the `pg_live_` token (and vice versa) and confirm cross-plane lookups return `404`."
            ],
            "command": "curl -k -s -X POST \"{{merchantApi}}/api/v1/external/links\" -H 'Authorization: Bearer <PG_TEST_TOKEN>' -H 'Content-Type: application/json' -d '{\"amount\":\"25.000\",\"currency\":\"LYD\",\"description\":\"UAT S2S Test Link\",\"feeBearer\":\"MERCHANT_ABSORBS\"}' && echo '' && curl -k -s -H 'Authorization: Bearer <PG_TEST_TOKEN>' \"{{merchantApi}}/api/v1/external/links\"",
            "expectedOutcome": "`pg_test_` creates `sbx_*` links and `pg_live_` creates `pl_*` links; listing and cancelling stay strictly isolated per plane, and cross-plane lookups return HTTP `404`."
          },
          {
            "id": "act06-s02-c7",
            "kind": "INVARIANT",
            "label": "Missing token scope fails closed with `403 API_TOKEN_SCOPE_VIOLATION`",
            "detail": "Mint a read-only API token and confirm any write call (`POST /api/v1/external/links` or cancel) is refused with HTTP 403.",
            "howTo": [
              "On `/portal/developers/tokens`, create a `pg_test_` token granted ONLY read scope (no link write/create scope) and copy it as `<READ_ONLY_TOKEN>`.",
              "Run the `curl` command below attempting to create a payment link with the read-only token.",
              "Inspect the HTTP status code and JSON error code."
            ],
            "command": "curl -k -i -X POST \"{{merchantApi}}/api/v1/external/links\" -H 'Authorization: Bearer <READ_ONLY_TOKEN>' -H 'Content-Type: application/json' -d '{\"amount\":\"10.000\",\"currency\":\"LYD\",\"description\":\"Should Fail Scope\"}'",
            "expectedOutcome": "The request is rejected immediately with HTTP `403 Forbidden` and error code `API_TOKEN_SCOPE_VIOLATION`."
          },
          {
            "id": "act06-s02-c8",
            "kind": "PARITY",
            "label": "API token prefix/hash format and Standard Webhooks wire verification",
            "detail": "Confirm newly minted tokens follow the `pg_live_`/`pg_test_` prefix + cryptographically random token format, authenticate cleanly, and produce valid Standard Webhooks signatures.",
            "howTo": [
              "Inspect the prefixes of your minted tokens (`pg_live_` for Live, `pg_test_` for Sandbox) and verify each authenticates cleanly on `GET {{merchantApi}}/api/v1/external/links`.",
              "Confirm the verified `v1,<hmac>` signature from check 5 uses base64url/base64 Standard Webhooks formatting (`webhook-id`, `webhook-timestamp`, `webhook-signature`)."
            ],
            "expectedOutcome": "Token prefixes, SHA-256 verification, plane routing, and Standard Webhooks headers conform 100% to the documented External API contract."
          }
        ],
        "apis": [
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
          "GET /api/v1/external/payments/:reference"
        ],
        "workers": [
          "MerchantWebhookWorker",
          "OutboxRelayWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "pg-reset-webhooks-notifs",
          "pg-reset-links-pos"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Token prefix routing, IP CIDR checks, scope enforcement, and Standard Webhooks `v1,<hmac>` signing match the documented contract; token entropy is generated using cryptographically random UUIDv4 bytes.",
          "deviationIds": [
            "DEV-015"
          ]
        },
        "knownBugIds": [
          "BUG-05"
        ]
      },
      {
        "id": "act06-s03",
        "actId": "act-06",
        "sceneTitle": "Scene 6.3 · Sandbox Studio & Live Mirror",
        "title": "Merchant Sandbox Studio (11 Pages) & Sandbox Live Mirror (14 Routes)",
        "narrative": "Before touching real dinars, Rami spends an afternoon inside Sandbox Studio: seeding demo fixtures and 20-payment history, manipulating sandbox wallet balances and cash-outs without affecting Live wallets, simulating refunds and won disputes, inspecting test payer accounts, pinging sandbox tokens, and walking all 11 Studio pages plus all 14 Sandbox Live Mirror screens while checking for BUG-02 navigation prefix links.",
        "portal": "merchant-front",
        "routePath": "/portal/sandbox/overview",
        "persona": "Merchant Developer (Rami)",
        "requiredAuthorities": [
          "MERCHANT_SANDBOX_ACCESS"
        ],
        "estimatedMinutes": 23,
        "beforeYouStart": [
          "Sign in to Merchant Portal (`{{merchantFront}}`) using your provisioned Merchant account.",
          "Note your current LIVE wallet balance on `{{merchantFront}}/portal/wallets` before entering Sandbox Studio so you can prove zero cross-plane contamination.",
          "Open Sandbox Studio from the sidebar or visit `{{merchantFront}}/portal/sandbox/overview`."
        ],
        "glossary": [
          {
            "term": "Execution Plane (`LIVE` vs `SANDBOX`)",
            "meaning": "Two physically isolated core instances and databases: Core Live (`{{coreLive}}`) holds real merchant money, while Core Sandbox (`{{coreSandbox}}`) is a safe playground for testing."
          },
          {
            "term": "Sandbox Studio",
            "meaning": "An 11-page developer workbench inside Merchant Portal where merchants seed demo data, edit test balances, simulate disputes/refunds, and inspect test payer accounts."
          },
          {
            "term": "Sandbox Live Mirror (`/portal/sandbox/mirror/*`)",
            "meaning": "A 14-route mirror of the regular Merchant Portal UI pointed strictly at the Sandbox database, displaying a prominent Sandbox Mode banner so developers preview live workflows safely."
          }
        ],
        "learning": {
          "whyItExists": "Merchants must be able to rehearse payments, refunds, chargeback disputes, cash-outs, and webhook handlers freely without ever risking a single dirham in the LIVE ledger.",
          "underTheHood": "All `/portal/sandbox/*` traffic routes through `merchant-edge` to Core Sandbox (`{{coreSandbox}}`), backed by a separate PostgreSQL sandbox database. Destructive resets require typing the exact phrase `RESET` to prevent accidental fixture wipes.",
          "keyInvariants": [
            "Resetting sandbox data requires typing the exact uppercase confirmation word `RESET`.",
            "Every sandbox wallet mutation (Credit, Debit, Set Exact, Freeze, Simulate Cash-out) is strictly confined to the Sandbox database and never alters LIVE balances.",
            "Every Sandbox Live Mirror route displays a clear Sandbox Mode banner and reads strictly from Sandbox data."
          ],
          "guideRefs": [
            "book-1-chapter-1.2",
            "book-11-chapter-11.1"
          ],
          "academyRefs": [
            "m2",
            "m6"
          ],
          "watchOutFor": [
            "BUG-02 (active known bug): Some internal links/breadcrumbs inside Sandbox Studio or Sandbox Mirror omit the `/portal` URL prefix and land on a 404 page—record every broken link URL you find in check 8.",
            "Remember to run Seed Demo again after testing the `RESET` modal in check 1 so checks 2–7 have rich data to inspect."
          ]
        },
        "checks": [
          {
            "id": "act06-s03-c1",
            "kind": "UI_BUTTON",
            "label": "Sandbox Overview — Seed Demo, Seed 20 History, and `RESET` phrase guard",
            "detail": "Seed demo data and 20-payment history on `/portal/sandbox/overview`, then prove the Reset dialog blocks mismatched text and succeeds only when typing `RESET`.",
            "howTo": [
              "Open `{{merchantFront}}/portal/sandbox/overview`.",
              "Click Seed Demo and wait for wallets, apps, and sample links to populate.",
              "Click Seed 20 History and verify 20 historical sandbox payments appear.",
              "Click Reset Sandbox: first type `reset` (lowercase) or `CLEAR` and confirm the confirm button remains disabled; then type exact uppercase `RESET` and confirm.",
              "After reset completes, click Seed Demo and Seed 20 History again so data is ready for checks 2–7."
            ],
            "expectedOutcome": "Seed Demo and Seed 20 History populate immediately; Reset rejects any text other than exact `RESET` and cleanly re-initializes the sandbox."
          },
          {
            "id": "act06-s03-c2",
            "kind": "DIALOG",
            "label": "Sandbox Wallets mutations (Credit, Debit, Set Exact, Cash-out, Freeze/Unfreeze)",
            "detail": "Exercise all five sandbox wallet controls and confirm your LIVE wallet balance remains completely unchanged.",
            "howTo": [
              "Open `{{merchantFront}}/portal/sandbox/wallets` and click a sandbox LYD wallet to open `/portal/sandbox/wallets/:id`.",
              "Run Credit (`+500.000 LYD`), Debit (`-100.000 LYD`), Set Exact (`1250.500 LYD`), Simulate Cash-out (`250.000 LYD`), and toggle Freeze then Unfreeze.",
              "Verify each action updates the sandbox balance and adds a balanced ledger entry in wallet history.",
              "Briefly check `{{merchantFront}}/portal/wallets` (LIVE) and confirm the LIVE balance did not change."
            ],
            "expectedOutcome": "All 5 sandbox wallet mutations update sandbox balances and journal entries cleanly while leaving LIVE wallets 100% untouched."
          },
          {
            "id": "act06-s03-c3",
            "kind": "ROUTE",
            "label": "Sandbox Applications and `sbx_*` Sandbox Links",
            "detail": "Create and edit a sandbox application and a sandbox payment link, confirming `sbx_*` prefix and exact fee preview.",
            "howTo": [
              "Open `{{merchantFront}}/portal/sandbox/applications`, create or edit a sandbox app (e.g., `Al-Noor Sandbox Web`), and save.",
              "Open `{{merchantFront}}/portal/sandbox/links`, create a payment link for `75.500 LYD`, and inspect the generated URL prefix and fee breakdown.",
              "Verify the new link does NOT appear on LIVE `{{merchantFront}}/portal/links`."
            ],
            "expectedOutcome": "Sandbox applications save cleanly, links receive the `sbx_*` prefix with accurate decimal fee math, and nothing leaks into the LIVE portal."
          },
          {
            "id": "act06-s03-c4",
            "kind": "DIALOG",
            "label": "Sandbox Payment detail (all 6 tabs) + Refund + Simulate Dispute + Resolve Won",
            "detail": "Inspect all 6 detail tabs on a succeeded sandbox payment, then run a refund and a full dispute-to-won simulation.",
            "howTo": [
              "Open `{{merchantFront}}/portal/sandbox/payments` and click a `SUCCEEDED` payment to open `/portal/sandbox/payments/:id`.",
              "Click through all 6 tabs: Summary, Timeline/Steps, Ledger, Webhooks, Refunds, and Disputes.",
              "Trigger a partial Refund (e.g., `10.000 LYD`) on one succeeded payment and verify the Ledger and Refunds tabs update.",
              "On another succeeded payment, click Simulate Dispute, then click Resolve Won and verify the dispute status and balanced ledger entries."
            ],
            "expectedOutcome": "All 6 tabs load real sandbox data; Refund, Simulate Dispute, and Resolve Won post balanced sandbox ledger entries and queue outbound webhooks."
          },
          {
            "id": "act06-s03-c5",
            "kind": "DIALOG",
            "label": "Sandbox Test Payer Accounts and Inspect Drawer",
            "detail": "Inspect the simulated Libyan customer accounts (normal, low balance, daily limit, frozen) and view their movement history.",
            "howTo": [
              "Open `{{merchantFront}}/portal/sandbox/accounts`.",
              "Locate seeded test payer accounts (including funded phone `0910000001`, low-balance, daily-limit, and frozen test accounts).",
              "Click Inspect on an account to open the slide-over Inspect Drawer and review its balance, daily limit, status, and recent movements."
            ],
            "expectedOutcome": "The Inspect Drawer opens cleanly without clipping and shows accurate balance, daily spending cap, status badges, and recent movements."
          },
          {
            "id": "act06-s03-c6",
            "kind": "UI_BUTTON",
            "label": "Sandbox API Tokens and `Test Ping` button",
            "detail": "Verify a `pg_test_` token on `/portal/sandbox/tokens` can ping the Sandbox plane directly from the UI.",
            "howTo": [
              "Open `{{merchantFront}}/portal/sandbox/tokens`.",
              "Select an existing `pg_test_` token (or create one if none exists).",
              "Click the Test Ping button and inspect the confirmation response."
            ],
            "expectedOutcome": "Test Ping returns HTTP `200`, echoes `SANDBOX` as the confirmed execution plane, and displays round-trip latency."
          },
          {
            "id": "act06-s03-c7",
            "kind": "ROUTE",
            "label": "Walk all 11 Sandbox Studio pages and all 14 Sandbox Live Mirror routes",
            "detail": "Visit every Sandbox Studio workbench page and every `/portal/sandbox/mirror/*` screen to verify sandbox data isolation and Sandbox Mode banners.",
            "howTo": [
              "Click through all 11 Sandbox Studio pages in the sidebar: Overview, Wallets, Wallet Detail, Applications, Links, Payments, Payment Detail, Test Accounts, Tokens, Webhooks, and Settings/Docs.",
              "Switch into Sandbox Live Mirror (`/portal/sandbox/mirror/...`) and walk through all 14 mirrored portal routes (Dashboard, Wallets, Statements, Cashouts, Applications, Links, POS, Payments/Transactions, Team, Credentials, Tokens, Webhooks, Settings, Onboarding).",
              "Confirm every screen displays the prominent Sandbox Mode banner and zero LIVE production records."
            ],
            "expectedOutcome": "All 11 Studio pages and all 14 Mirror routes mount cleanly with sandbox-only data and an unmistakable Sandbox Mode banner."
          },
          {
            "id": "act06-s03-c8",
            "kind": "LINK",
            "label": "BUG-02 check — detect internal Sandbox/Mirror links missing `/portal` prefix",
            "detail": "Click inter-page links, breadcrumbs, and table row links inside Sandbox Studio and Live Mirror to verify or catalogue BUG-02.",
            "howTo": [
              "While walking the Sandbox Studio and Sandbox Live Mirror screens from check 7, click every breadcrumb, CTA button, and 'View details' table link.",
              "Watch the browser address bar for any link that drops the `/portal` prefix (for example navigating to `/sandbox/...` instead of `/portal/sandbox/...`) and lands on a 404 screen.",
              "List any broken source page + target URL in your test notes under BUG-02."
            ],
            "expectedOutcome": "Every broken relative/unprefixed link matching BUG-02 is documented with exact source route and broken href (or all links resolve cleanly inside `/portal/sandbox/...` if already patched)."
          }
        ],
        "apis": [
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
          "POST /api/v1/merchant/sandbox/tokens/:id/ping"
        ],
        "workers": [
          "OutboxRelayWorker",
          "MerchantWebhookWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "sbx-seed-demo",
          "sbx-seed-history",
          "sbx-reset-merchant",
          "sbx-reset-global"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Core Sandbox runs natively at `{{coreSandbox}}` behind `merchant-edge` (`{{merchantApi}}`) with complete database isolation and the full Sandbox Studio simulation API.",
          "deviationIds": [
            "DEV-025",
            "DEV-033"
          ]
        },
        "knownBugIds": [
          "BUG-02"
        ]
      },
      {
        "id": "act06-s04",
        "actId": "act-06",
        "sceneTitle": "Scene 6.4 · Admin 360 Oversight & Kill Switches",
        "title": "Admin Commerce Oversight — Merchant 360, Wallets & Applications/Channels",
        "narrative": "Back in the Admin Portal, Operations opens Al-Noor Tech in Merchant 360 to walk all 8 oversight tabs, test immediate descriptive edits vs four-eyes sensitive proposals (plus Maker withdrawal), rehearse emergency wallet freeze vs two-person unfreeze, inspect wallet ledger shards and backing GL accounts, and prove that blocking an app, cancelling a link, or deactivating a POS terminal halts payment intake immediately.",
        "portal": "admin-front",
        "routePath": "/merchants",
        "persona": "Admin Operations Maker (OPERATOR) + Admin Checker (SUPER_ADMIN)",
        "requiredAuthorities": [
          "MERCHANT_READ",
          "MERCHANT_UPDATE",
          "MERCHANT_SUSPEND",
          "WALLET_READ",
          "WALLET_FREEZE",
          "APPLICATION_MANAGE",
          "APPROVAL_DECIDE"
        ],
        "estimatedMinutes": 20,
        "beforeYouStart": [
          "Keep two Admin Portal (`{{adminFront}}`) windows open: Window A signed in using your provisioned Admin (Maker) account and Window B signed in using a separate Admin (Checker) account.",
          "Ensure at least one active merchant with wallets, links, and an application exists (Al-Noor Tech from Act 5 or a provisioned active merchant).",
          "Keep Checkout Portal (`{{checkoutFront}}`) handy to verify blocked-intake checks in check 7."
        ],
        "glossary": [
          {
            "term": "Asymmetry Rule (`EMERGENCY_RATIFICATION`)",
            "meaning": "Stopping harm is fast (one authorized operator can freeze a wallet or suspend a merchant immediately), while re-opening money flow (Unfreeze / Reinstate) ALWAYS requires two-person approval (`202`)."
          },
          {
            "term": "Ledger Wallet Shards",
            "meaning": "To prevent database row-lock bottlenecks on busy merchants, a wallet's balance is split across multiple internal ledger shards whose exact decimal sum always equals the displayed total."
          },
          {
            "term": "General Ledger (GL) Account Drawer",
            "meaning": "A slide-over panel on `/wallets/:id` showing the underlying double-entry accounting GL account and recent balanced debit/credit journal lines backing that wallet."
          }
        ],
        "learning": {
          "whyItExists": "Operations needs complete 360-degree visibility into every merchant's risk, wallets, channels, and pending proposals—plus instant emergency kill switches that cannot be unilaterally undone.",
          "underTheHood": "Emergency freezes and suspensions apply immediately while recording an `EMERGENCY_RATIFICATION` audit trail; unfreezing, reinstating, or editing sensitive merchant fields emits a `202` proposal guarded by safeguard cards (`sg-edit-merchant-sensitive`, `sg-suspend-merchant`, `sg-reinstate-merchant`).",
          "keyInvariants": [
            "Wallet Freeze applies immediately; Wallet Unfreeze returns HTTP `202` and requires a second human Checker.",
            "Blocking an Application, cancelling a Payment Link, or blocking a POS Terminal immediately rejects new checkout attempts before reaching any bank.",
            "A Maker can withdraw their own pending proposal before a Checker decides without touching live merchant fields.",
            "The sum of all wallet shard balances on `/wallets/:id` equals the displayed wallet total to exact decimal precision."
          ],
          "guideRefs": [
            "book-2-chapter-2.3",
            "book-8-chapter-8.1",
            "book-9-chapter-9.4"
          ],
          "academyRefs": [
            "m3",
            "m4",
            "m6"
          ],
          "watchOutFor": [
            "Use a secondary test merchant (or reinstate Al-Noor Tech right after check 3) so Al-Noor Tech stays ACTIVE for Act 7's Provider Integration Lab and Act 8's opening-day checkout.",
            "Verify the GL Account slide-over drawer opens cleanly without being clipped inside a card."
          ]
        },
        "checks": [
          {
            "id": "act06-s04-c1",
            "kind": "ROUTE",
            "label": "Merchant 360 workspace — walk all 8 oversight tabs",
            "detail": "Search for Al-Noor Tech on `/merchants`, open `/merchants/:id`, and confirm all 8 tabs load consistent real data.",
            "howTo": [
              "In Window A (`{{adminFront}}/merchants`), search for `Al-Noor` (or a provisioned active merchant) and click the row to open `/merchants/:id`.",
              "Click through all 8 tabs in order: Overview, Wallets, Applications, Transactions, KYB & Owners, Risk/Velocity, Pending Changes, and Audit.",
              "Verify currency totals format cleanly in LYD and zero console or network errors appear."
            ],
            "expectedOutcome": "All 8 Merchant 360 tabs load accurate data with matching counts, exact LYD formatting, and zero errors."
          },
          {
            "id": "act06-s04-c2",
            "kind": "DIALOG",
            "label": "Descriptive edit vs sensitive proposal safeguard card, Diff drawer & Maker Withdraw",
            "detail": "Verify descriptive merchant edits apply immediately, sensitive edits create a `202` proposal with an accurate before/after diff drawer, and the Maker can withdraw the proposal.",
            "howTo": [
              "On `/merchants/:id`, edit a descriptive field (e.g., support phone) and save; confirm immediate HTTP `200` update.",
              "Next, propose a sensitive edit (such as a commission override or settlement IBAN) via the Edit Sensitive Merchant Details safeguard card, supply a reason, and submit.",
              "Confirm HTTP `202`, open the Pending Changes tab, and click Detail Changes to inspect the before/after field diff drawer.",
              "Click Withdraw as the Admin Maker and confirm the proposal cancels cleanly without changing the live merchant record."
            ],
            "expectedOutcome": "Descriptive edit commits immediately; sensitive edit creates a `202` proposal with an exact before/after diff; Withdraw cancels the proposal cleanly."
          },
          {
            "id": "act06-s04-c3",
            "kind": "DIALOG",
            "label": "Suspend, four-eyes Reinstate, and Close guard on non-zero wallet balance",
            "detail": "Test suspending a merchant, proving live checkout blocks immediately, reinstating via four-eyes approval, and confirming Close refuses merchants with remaining balances or open disputes.",
            "howTo": [
              "On a test merchant's `/merchants/:id` page in Window A (Maker), click Suspend, complete the Suspend Merchant safeguard card with a reason, and submit.",
              "Try opening one of that merchant's live payment links on `{{checkoutFront}}/pay/<linkKey>` and confirm checkout is blocked.",
              "In Window A, click Reinstate, complete the Reinstate Merchant safeguard card (`202` pending proposal), then switch to Window B (Admin Checker) and approve the reinstatement.",
              "If the merchant has a non-zero wallet balance (or open dispute), attempt Close Merchant and confirm the backend refuses it."
            ],
            "expectedOutcome": "Suspend halts checkout immediately; Reinstate requires Checker approval; Close refuses merchants with non-zero balances or open disputes."
          },
          {
            "id": "act06-s04-c4",
            "kind": "ROUTE",
            "label": "Wallet Detail (`/wallets/:id`) — 4 tabs, shard sum equality & GL Account drawer",
            "detail": "Inspect all 4 tabs of an admin wallet view, verify shard balances sum exactly to the wallet total, and open the backing GL Account drawer.",
            "howTo": [
              "Open `{{adminFront}}/wallets` and click a wallet to open `/wallets/:id`.",
              "Click through all 4 tabs: Overview/Shards, Ledger Movements, Cash-outs, and Holds/Adjustments.",
              "Add up the individual shard balances shown on the Overview/Shards tab and verify their sum matches the headline wallet total to exact decimal places.",
              "Click the linked GL Account button to open the GL Account slide-over drawer and inspect its metadata and recent journal lines."
            ],
            "expectedOutcome": "Shard balances sum identically to the total wallet balance, and the GL Account drawer renders full accounting metadata and journal lines without visual clipping."
          },
          {
            "id": "act06-s04-c5",
            "kind": "UI_BUTTON",
            "label": "Asymmetric wallet Freeze (immediate) vs Unfreeze (HTTP 202 four-eyes)",
            "detail": "Prove a single operator can freeze a wallet immediately in an emergency, while unfreezing requires a second Checker.",
            "howTo": [
              "In Window A (Maker), open a test wallet at `{{adminFront}}/wallets/:id` and click Freeze with reason `UAT emergency freeze drill`.",
              "Confirm the wallet badge immediately switches to `FROZEN` and an `EMERGENCY_RATIFICATION` audit record appears.",
              "Click Unfreeze as Maker and observe HTTP `202` (wallet stays `FROZEN` while pending approval).",
              "Switch to Window B (Admin Checker), approve the pending Unfreeze proposal, and verify the wallet returns to `ACTIVE`."
            ],
            "expectedOutcome": "Freeze takes effect immediately; Unfreeze returns HTTP `202` and lifts the freeze only after Checker approval."
          },
          {
            "id": "act06-s04-c6",
            "kind": "DIALOG",
            "label": "Applications & Channels (`/applications`) — all 4 tabs and channel kill switches",
            "detail": "Exercise all 4 tabs on `/applications`: application policy modal, token revocation, link cancellation, and POS terminal blocking.",
            "howTo": [
              "Open `{{adminFront}}/applications` in Window A.",
              "Tab 1 (Applications): open the Policy Modal on a test application, inspect/update policy fields, and save.",
              "Tab 2 (API Tokens): locate a throwaway API token and click Revoke.",
              "Tab 3 (Payment Links): locate a test payment link and click Cancel.",
              "Tab 4 (POS Terminals): locate a test POS terminal and click Block / Deactivate."
            ],
            "expectedOutcome": "All 4 tabs function cleanly, policy updates persist, and Revoke / Cancel / Block actions take effect immediately with audit entries."
          },
          {
            "id": "act06-s04-c7",
            "kind": "INVARIANT",
            "label": "Payment-intake blocking invariant for cancelled link, blocked app, or blocked POS",
            "detail": "Prove that initiating checkout against a cancelled payment link, blocked application, or deactivated POS terminal fails immediately before contacting any bank gateway.",
            "howTo": [
              "Take the `<CANCELLED_LINK_KEY>` you cancelled in check 6 (and optionally a link belonging to a blocked application).",
              "Open `{{checkoutFront}}/pay/<CANCELLED_LINK_KEY>` in the browser AND run the `curl` command below against Checkout Edge (`{{checkoutApi}}`).",
              "Verify Fake Rails (`{{fakeRailsFront}}`) received zero outbound bank calls for the rejected attempt."
            ],
            "command": "curl -k -i \"{{checkoutApi}}/api/v1/pay/<CANCELLED_LINK_KEY>\"",
            "expectedOutcome": "Checkout refuses the cancelled link / blocked app / deactivated POS deterministically (`403`, `409`, or `410`) without ever calling an external bank gateway."
          },
          {
            "id": "act06-s04-c8",
            "kind": "PARITY",
            "label": "Commerce maker-checker governance execution verification",
            "detail": "Confirm merchant sensitive edits, wallet unfreeze, and application/POS governance approvals execute cleanly end-to-end with strict Maker ≠ Checker enforcement.",
            "howTo": [
              "Open `{{adminFront}}/approvals` (Approvals Desk) in Window B (Checker) and filter for your recently completed commerce proposals (merchant reinstate, wallet unfreeze).",
              "Open one completed proposal and verify it records distinct Maker ID, Checker ID, decision timestamps, and final `EXECUTED` status."
            ],
            "expectedOutcome": "Every commerce governance proposal transitions cleanly through `PENDING → EXECUTED` only when Maker ≠ Checker, mutating the target merchant/wallet/channel atomically."
          }
        ],
        "apis": [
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
          "POST /api/v1/admin/pos-terminals/:id/block"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [
          "sg-edit-merchant-sensitive",
          "sg-suspend-merchant",
          "sg-reinstate-merchant"
        ],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "pg-reset-links-pos"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "All commerce governance subjects (merchant sensitive edits, reinstate, wallet unfreeze, and channel controls) execute natively inside `core-rs` per the documented governance registry."
        }
      }
    ]
  }
];
