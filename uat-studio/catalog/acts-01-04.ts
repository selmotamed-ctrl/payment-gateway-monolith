import type { StoryAct } from "./types.ts";

// Acts 1-4: Zero-Trust Foundation, Platform Rules, Parallel Sandbox & Fake Rails, and Four-Layer Payment Catalog.
export const ACTS_01_04: StoryAct[] = [
  {
    "id": "act-01",
    "number": 1,
    "title": "Awakening the Cluster — Boot Gates, Mutual TLS, Admin MFA & Four-Eyes Staff Governance",
    "subtitle": "Verifying startup safety gates, mutual TLS isolation, admin MFA sign-in, daily command shell controls, and four-eyes staff governance",
    "chapterTag": "Act 1 · Zero-Trust Foundation",
    "storyPrologue": "Dawn breaks over Tripoli as Libya's National Payment Gateway prepares to onboard its first flagship institutional merchant, Al-Noor Tech LLC. Before a single dirham moves or a merchant application is opened, Platform Lead & Gateway Architect Youssef El-Kikly and Security Admin Salma Ben-Ali verify that the cluster booted safely, confirm that internal services refuse unauthenticated traffic, sign into the Admin Portal with two-factor authentication, master the daily Admin workspace shortcuts, and prove that staff access changes require a second pair of eyes.",
    "storyEpilogue": "The cluster is awake and proven secure: Live and Sandbox databases are strictly fenced apart, internal service calls require valid mutual TLS certificates with the right service identity, staff sign in with passwords plus 6-digit MFA codes and revocable sessions, daily dashboard and global search tools work in both English and Arabic, and staff permissions obey four-eyes approval. Youssef and Operations Lead Nadia Al-Werfalli are ready to configure the platform's house rules in Act 2.",
    "personas": [
      "Youssef El-Kikly (Gateway Admin — Maker)",
      "Salma Ben-Ali (Security Admin — Checker)",
      "Nadia Al-Werfalli (Operations Lead)"
    ],
    "estimatedMinutes": 55,
    "steps": [
      {
        "id": "act01-s01",
        "actId": "act-01",
        "sceneTitle": "Scene 1.1 · Zero-Trust Topology & Boot Gates",
        "title": "Verify Startup Safety Gates, Mutual TLS & Service Health",
        "narrative": "Before opening a browser, Youssef checks the deployed backend services from the terminal. This payment gateway separates its core engines (Core Live at `{{coreLive}}` and Core Sandbox at `{{coreSandbox}}`) behind three public-facing edge gateways (Admin Edge at `{{adminApi}}`, Merchant Edge at `{{merchantApi}}`, and Checkout Edge at `{{checkoutApi}}`). Youssef proves that every service is healthy, that the database migrations and Live/Sandbox safety fences passed at startup, and that Core refuses any caller without a trusted client certificate.",
        "portal": "cli-backend",
        "routePath": "/health",
        "persona": "Youssef El-Kikly (Gateway Admin / Platform Engineer)",
        "requiredAuthorities": [],
        "estimatedMinutes": 12,
        "beforeYouStart": [
          "Open UAT Studio **Run Settings** and verify that your target deployed environment's portal, Edge API, Core Live (`{{coreLive}}`), and Core Sandbox (`{{coreSandbox}}`) URLs are configured.",
          "Have SSH access to the deployed host (`ssh <user>@{{serverHost}}`) with `sudo` ready for server-side checks — every server command below auto-discovers live certificate paths, `config.env`, and binaries directly from `systemd`.",
          "Have your environment's Admin (Maker) and Admin (Checker) credentials ready from your deployment administrator or secret store.",
          "Optionally open the UAT Studio Dashboard in a browser tab so you can also use the one-click **Probe Live Stack** button against your configured URLs."
        ],
        "glossary": [
          {
            "term": "Core vs. Edge BFF",
            "meaning": "Core (`core-rs`) holds the database connection, encryption keys, and business rules. Each Edge service (`admin-edge`, `merchant-edge`, `checkout-edge`) sits in front of one web portal and proxies browser traffic to Core without ever holding database passwords or master keys."
          },
          {
            "term": "Mutual TLS (mTLS)",
            "meaning": "Two-way encrypted HTTPS where both the server and the caller prove their identity with certificates. Core Live (`{{coreLive}}`) and Core Sandbox (`{{coreSandbox}}`) reject plain browser requests and plain `curl` calls that do not present a trusted client certificate."
          },
          {
            "term": "Client Certificate Common Name (CN)",
            "meaning": "The service identity embedded inside a client certificate (for example `admin-back`, `merchant-back`, or `checkout-back`). Core checks this identity so the Checkout Edge can never call Admin-only endpoints."
          },
          {
            "term": "Execution Plane (Live vs. Sandbox)",
            "meaning": "Live (`{{coreLive}}`) and Sandbox (`{{coreSandbox}}`) are completely separate running servers connected to separate PostgreSQL 18 databases. A startup fence prevents Live code from accidentally connecting to the Sandbox database or vice versa."
          }
        ],
        "learning": {
          "whyItExists": "A payment gateway must never silently start on an outdated database schema, a mixed-up Live/Sandbox database URL, or an unprotected internal port. Fail-closed startup checks stop configuration mistakes before any payment request can arrive.",
          "underTheHood": "When `core-rs` starts under `systemd`, it checks that PostgreSQL 18 has all required migrations applied, verifies that the `EXECUTION_PLANE` setting (`LIVE` or `SANDBOX`) matches the database's own plane guard, ensures every queued background job type has a registered worker handler, and binds HTTPS with mutual TLS enabled. The three Edge BFF services (`pg-admin-back*`, `pg-merchant-back*`, `pg-checkout-back*`) connect to Core using per-portal client certificates provisioned via `systemd` `LoadCredential`.",
          "keyInvariants": [
            "PostgreSQL 18 is the only runtime database; starting against an out-of-date schema or mismatched plane stops startup immediately.",
            "Edge servers (`admin-edge`, `merchant-edge`, `checkout-edge`) never receive `DATABASE_URL`, `KMS_MASTER_KEY`, or another edge's private key.",
            "Core rejects unauthenticated connections and rejects certificates whose service identity does not match the route family (for example, `checkout-back` calling an admin route).",
            "Startup fails closed if the background job queue contains a job type that no worker knows how to process.",
            "Live (`{{coreLive}}`) and Sandbox (`{{coreSandbox}}`) run as isolated processes against isolated databases."
          ],
          "guideRefs": [
            "book-1-chapter-1.1",
            "book-1-chapter-1.2"
          ],
          "academyRefs": [
            "FOUNDATION",
            "SECURITY_ADMIN"
          ],
          "watchOutFor": [
            "Do not open `{{coreLive}}/health` in a normal web browser or with plain `curl` — it is supposed to fail because mutual TLS requires a trusted Edge client certificate.",
            "You can also click **Probe Live Stack** on the UAT Studio Dashboard at any time to check all configured services at once (Edge BFFs over HTTP `/health`, and Core/daemons over TCP reachability).",
            "On the deployed host (`{{serverHost}}`), inspect service logs with `sudo journalctl -u 'pg-*' -b --no-pager` if any service fails to start."
          ]
        },
        "checks": [
          {
            "id": "act01-s01-c1",
            "kind": "API",
            "label": "Core Live & Core Sandbox health checks over mutual TLS",
            "detail": "Query `/health` on Core Live (`{{coreLive}}`) and Core Sandbox (`{{coreSandbox}}`) from the deployed server (`{{serverHost}}`) by auto-discovering the Admin Edge client certificate from `systemd`.",
            "howTo": [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the mutual TLS health command below. It reads the live CA, client certificate, client key, and Core URLs directly from the running `pg-admin-back*` systemd unit (falling back to `{{coreLive}}` and `{{coreSandbox}}`).",
              "Inspect the JSON output from both calls and confirm each returns `\"msg\": \"OK\"`, `\"status\": \"ok\"`, `\"service\": \"core-back\"`, `\"implementation\": \"rust\"`, and a healthy `\"queue\"` object (`\"degraded\": false`).",
              "Optionally switch to the UAT Studio Dashboard and click **Probe Live Stack** to see the same Live and Sandbox checks turn green in the UI."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-admin-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-client-cert://p' | tail -n1)\nKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nLIVE_URL=$(sudo grep -h '^CORE_BACK_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nSBX_URL=$(sudo grep -h '^SANDBOX_CORE_BACK_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\necho \"=== Core Live ===\" && sudo curl -sf --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${LIVE_URL:-{{coreLive}}}/health\" && echo \"\"\necho \"=== Core Sandbox ===\" && sudo curl -sf --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${SBX_URL:-{{coreSandbox}}}/health\" && echo \"\"",
            "expectedOutcome": "Both calls succeed with HTTP 200 JSON containing `\"msg\": \"OK\"`, `\"status\": \"ok\"`, `\"service\": \"core-back\"`, `\"implementation\": \"rust\"`, `\"queue\": { \"degraded\": false }`, and the active `workers` list (plus `leader.endpoint.database` pointing to the Live vs. Sandbox database when leader election is enabled)."
          },
          {
            "id": "act01-s01-c2",
            "kind": "API",
            "label": "All three Edge gateway health checks (Admin, Merchant, Checkout)",
            "detail": "Verify that the three public-facing Edge BFF endpoints (`{{adminApi}}`, `{{merchantApi}}`, `{{checkoutApi}}`) are up and connected to Core without holding database or encryption secrets.",
            "howTo": [
              "Run the command below from your workstation (or the server) to call `/health` on Admin Edge (`{{adminApi}}`), Merchant Edge (`{{merchantApi}}`), and Checkout Edge (`{{checkoutApi}}`).",
              "Inspect each JSON response to confirm it reports healthy upstream status and contains no database URLs, secrets, or encryption keys.",
              "Alternatively check the Edge cards after clicking **Probe Live Stack** on the UAT Studio Dashboard."
            ],
            "command": "curl -ksf \"{{adminApi}}/health\" && echo \"\"\ncurl -ksf \"{{merchantApi}}/health\" && echo \"\"\ncurl -ksf \"{{checkoutApi}}/health\" && echo \"\"",
            "expectedOutcome": "All three Edge servers return HTTP 200 JSON indicating they are healthy and connected to Core, with zero database credentials or master keys exposed."
          },
          {
            "id": "act01-s01-c3",
            "kind": "INVARIANT",
            "label": "Database migration status & schema boot check",
            "detail": "Confirm PostgreSQL 18 has all current migrations applied and that the deployed `core-rs` binary verified the database schema cleanly before opening its HTTPS port.",
            "howTo": [
              "Via SSH on the Core host (`ssh <user>@{{serverHost}}`), run the command below to auto-discover the deployed `core-rs` binary, `DATABASE_URL`, and DB TLS credentials from `pg-core-back*` and check migration status.",
              "Optionally check `sudo journalctl -u 'pg-core-back*' -b --no-pager | head -n 50` to confirm there were no pending migration errors or schema mismatch warnings at boot."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nDB_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=DATABASE_URL://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nDB_URL=$([ -n \"$DB_CRED\" ] && sudo cat \"$DB_CRED\" || sudo grep -h '^DATABASE_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\nDB_CA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-ca://p' | tail -n1)\nDB_CERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-cert://p' | tail -n1)\nDB_KEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-key://p' | tail -n1)\nsudo env DATABASE_URL=\"$DB_URL\" ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} \"$CORE_BIN\" migrate status",
            "expectedOutcome": "The deployed `core-rs` migration status command exits cleanly showing all migrations applied up to the latest version with zero pending or failed migrations."
          },
          {
            "id": "act01-s01-c4",
            "kind": "INVARIANT",
            "label": "Live vs. Sandbox database plane fence verification",
            "detail": "Confirm that Core Live (`{{coreLive}}`) is locked strictly to the Live database and Core Sandbox (`{{coreSandbox}}`) is locked strictly to the Sandbox database.",
            "howTo": [
              "Via SSH on `{{serverHost}}`, run the command below to inspect `EXECUTION_PLANE` in each running systemd unit's `config.env` (`pg-core-back*` and `pg-core-sandbox*`).",
              "Confirm `pg-core-back*` reports `EXECUTION_PLANE=LIVE` and `pg-core-sandbox*` reports `EXECUTION_PLANE=SANDBOX` (and in Check 1's `/health` output, `leader.endpoint.database` shows distinct databases when leader election is enabled).",
              "Confirm the plane-isolation invariant: if `EXECUTION_PLANE=LIVE` were ever pointed at the Sandbox database, the database plane guard would cause startup to abort immediately."
            ],
            "command": "for prefix in pg-core-back pg-core-sandbox; do\n  UNIT=$(systemctl list-units --type=service --state=running \"${prefix}*\" --no-legend | awk '{print $1; exit}')\n  ENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\n  echo \"=== $UNIT ===\" && sudo grep -E '^EXECUTION_PLANE=' \"$ENV_FILE\"\ndone",
            "expectedOutcome": "Live (`{{coreLive}}`) and Sandbox (`{{coreSandbox}}`) clearly identify separate execution planes (`LIVE` vs. `SANDBOX`) and separate databases with zero cross-plane bleed."
          },
          {
            "id": "act01-s01-c5",
            "kind": "WORKER",
            "label": "Background job queue startup safety check",
            "detail": "Confirm that Core's background worker bootstrap verified every queued job type has a registered handler before accepting traffic.",
            "howTo": [
              "Via SSH on `{{serverHost}}`, run the `journalctl` command below to inspect the `pg-core-back*` boot journal for background worker initialization lines.",
              "Confirm there are no unhandled-job startup failures and that background workers started cleanly."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep -Ei 'worker|background|job|ready|listening' | tail -n 30",
            "expectedOutcome": "Boot journal logs show the background job subsystem initialized cleanly without reporting any orphaned or unhandled job types."
          },
          {
            "id": "act01-s01-c6",
            "kind": "INVARIANT",
            "label": "Mutual TLS rejection of unauthenticated and wrong-service callers",
            "detail": "Prove that Core rejects both (1) a caller with no client certificate and (2) a caller presenting the Checkout Edge certificate on an Admin-only route.",
            "howTo": [
              "Via SSH on `{{serverHost}}`, run the command below. Step 1 calls Core Live (`/health`) with no client certificate — it must fail at the TLS handshake.",
              "Step 2 auto-discovers the Checkout Edge client certificate from `pg-checkout-back*` and calls an Admin-only Core route (`/internal/admin/health`).",
              "Observe the HTTP 403 status and `FORBIDDEN_SERVICE_IDENTITY` error code proving Core checks the certificate's service identity, not just whether it was signed by the internal CA."
            ],
            "command": "UNIT_ADMIN=$(systemctl list-units --type=service --state=running 'pg-admin-back*' --no-legend | awk '{print $1; exit}')\nENV_FILE=$(systemctl cat \"$UNIT_ADMIN\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nLIVE_URL=$(sudo grep -h '^CORE_BACK_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\necho \"=== 1. No client cert (must fail TLS handshake) ===\"\ncurl -k --max-time 5 \"${LIVE_URL:-{{coreLive}}}/health\"\necho \"=== 2. Checkout cert calling Admin route (must return 403 FORBIDDEN_SERVICE_IDENTITY) ===\"\nUNIT_CHK=$(systemctl list-units --type=service --state=running 'pg-checkout-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT_CHK\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nCERT=$(systemctl cat \"$UNIT_CHK\" | sed -n 's/^LoadCredential=tls-client-cert://p' | tail -n1)\nKEY=$(systemctl cat \"$UNIT_CHK\" | sed -n 's/^LoadCredential=tls-client-key://p' | tail -n1)\nsudo curl -i --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${LIVE_URL:-{{coreLive}}}/internal/admin/health\"",
            "expectedOutcome": "The no-certificate call fails during the TLS handshake, and the Checkout-cert-on-Admin-route call returns HTTP 403 with `FORBIDDEN_SERVICE_IDENTITY`."
          },
          {
            "id": "act01-s01-c7",
            "kind": "PARITY",
            "label": "Deployed route inventory check & live stack probe",
            "detail": "Run the deployed `core-rs` binary's built-in route-inventory verification gate via SSH and confirm UAT Studio's live stack probe passes cleanly.",
            "howTo": [
              "Via SSH on `{{serverHost}}`, run the command below to invoke `routes check` directly on the deployed `core-rs` binary discovered from `pg-core-back*`.",
              "Open the UAT Studio Dashboard and click **Probe Live Stack** to confirm all configured portals, Edge APIs, and Core endpoints respond cleanly."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nsudo \"$CORE_BIN\" routes check",
            "expectedOutcome": "The deployed binary's `routes check` exits with code 0 and zero route-inventory drift, and **Probe Live Stack** reports all configured services reachable."
          }
        ],
        "apis": [
          "GET /health (Core Live)",
          "GET /health (Core Sandbox)",
          "GET /health (Admin Edge)",
          "GET /health (Merchant Edge)",
          "GET /health (Checkout Edge)"
        ],
        "workers": [
          "BackgroundJobWorker",
          "PlatformMonitorWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-db-seed",
          "cli-dev-users",
          "cli-verify-route-inventory",
          "cli-verify-codegen"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Core Live (`{{coreLive}}`) and Core Sandbox (`{{coreSandbox}}`) run with mutual TLS enabled by default (a dev-only `MTLS_REQUIRED=false` toggle exists for isolated unit tests, and service-identity checks execute after TLS peer certificate extraction).",
          "deviationIds": [
            "DEV-003",
            "DEV-033",
            "DEV-041"
          ]
        }
      },
      {
        "id": "act01-s02",
        "actId": "act-01",
        "sceneTitle": "Scene 1.2 · Admin Public Auth & Session Lifecycle",
        "title": "Admin Sign-In, 6-Digit MFA, Invitations, Password Reset & Logout Revocation",
        "narrative": "Now that the backend cluster is verified, Youssef opens the Admin Portal (`{{adminFront}}`) and walks through every public authentication screen before starting daily work: wrong-password diagnostics, email+password sign-in with 6-digit MFA and resend throttling, accepting a new staff invitation from the configured mail viewer (`{{maildev}}`), recovering a forgotten password, checking cookie CSRF protection, confirming logout truly invalidates the old session, and checking the 404 page.",
        "portal": "admin-front",
        "routePath": "/login",
        "persona": "Youssef El-Kikly (Gateway Admin — Maker)",
        "requiredAuthorities": [],
        "estimatedMinutes": 15,
        "beforeYouStart": [
          "Have your environment's Admin (Maker) email and password ready.",
          "Open the Admin Portal at `{{adminFront}}/login` in a browser.",
          "Open your environment's configured mail / SMTP viewer at `{{maildev}}` (or your staging test inbox) in a second browser tab to capture invitation links, password resets, and MFA emails."
        ],
        "glossary": [
          {
            "term": "6-Digit SMS MFA (Multi-Factor Authentication)",
            "meaning": "A one-time 6-digit verification code required after entering your password. Depending on your deployed environment's SMS/email configuration, the code arrives on the configured SMS channel, appears in the mail viewer (`{{maildev}}`), or is logged in the `pg-core-back*` journal on `{{serverHost}}` when mock SMS logging is enabled."
          },
          {
            "term": "Mail / SMTP Viewer",
            "meaning": "Your environment's configured mail viewer (`{{maildev}}`) or staging test inbox that captures outbound emails sent by the gateway so you can click invite and password-reset links safely."
          },
          {
            "term": "Session-bound CSRF token (`x-pg-csrf` header + `pg_csrf` cookie)",
            "meaning": "When cookie session mode is enabled (`SESSION_COOKIE_MODE=true`), every state-changing browser request must echo the readable `pg_csrf` cookie value in the `x-pg-csrf` header. A static placeholder or missing/mismatched token is rejected, blocking cross-site request forgery. Bearer-token requests do not use this cookie check."
          },
          {
            "term": "Server-Side Session Revocation (`jti`)",
            "meaning": "Every signed session token carries a unique token ID (`jti`). When you click Sign Out, the server records that ID as revoked so even if someone copied your old cookie or token, it stops working immediately."
          }
        ],
        "learning": {
          "whyItExists": "Admin staff control bank routing, merchant KYB approvals, and financial ledger operations. Requiring MFA on every login, preventing attackers from guessing valid emails during password reset, protecting browser cookies with CSRF checks, and revoking sessions immediately on sign-out keeps administrative access safe.",
          "underTheHood": "Submitting `/login` checks the password and returns a short-lived MFA challenge rather than a logged-in session. Completing the 6-digit MFA code mints a signed session token with a unique ID (`jti`). When cookie session mode is enabled, Admin Edge stores the session in an `HttpOnly` browser cookie plus a readable `pg_csrf` cookie and requires the matching token in `x-pg-csrf` on mutating calls. Clicking Sign Out adds the token ID to the server's revocation list so replaying the old cookie returns HTTP 401.",
          "keyInvariants": [
            "A valid password alone never unlocks the Admin Portal — the 6-digit MFA code is always required.",
            "Mutating browser requests in cookie mode are rejected if the `x-pg-csrf` header is missing or does not match the session-bound token.",
            "Signing out revokes the session on the server immediately; replaying the old cookie or token returns HTTP 401.",
            "Invitation links and password-reset links work only once and expire automatically.",
            "The **Copy sign-in diagnostics** button never copies passwords, MFA codes, cookies, or bearer tokens."
          ],
          "guideRefs": [
            "book-1-chapter-1.2",
            "book-2-chapter-2.1"
          ],
          "academyRefs": [
            "FOUNDATION",
            "SECURITY_ADMIN"
          ],
          "watchOutFor": [
            "If you do not see the 6-digit MFA code in your mail viewer (`{{maildev}}`) or SMS inbox, check the `pg-core-back*` service journal on `{{serverHost}}` (when mock SMS logging is enabled in staging).",
            "Do not reset the password of your primary Admin (Maker) account during check 5 — use the freshly invited disposable test staff user from check 4 so your primary credentials stay unchanged."
          ]
        },
        "checks": [
          {
            "id": "act01-s02-c1",
            "kind": "UI_BUTTON",
            "label": "Wrong-password error & Copy sign-in diagnostics button",
            "detail": "Trigger a failed sign-in on `/login` and confirm the diagnostics helper copies troubleshooting metadata without leaking secrets.",
            "howTo": [
              "Open `{{adminFront}}/login`.",
              "Enter your environment's Admin (Maker) email and an intentionally wrong password like `WrongPass123!`, then click **Sign in**.",
              "When the error banner appears, click **Copy sign-in diagnostics**.",
              "Paste the clipboard contents into a scratch editor or terminal and inspect every field."
            ],
            "expectedOutcome": "A generic invalid-credentials alert appears (without revealing whether the email exists), and the copied diagnostics contain request/correlation metadata and portal info with zero password or token text."
          },
          {
            "id": "act01-s02-c2",
            "kind": "API",
            "label": "Email/password sign-in followed by 6-digit MFA challenge",
            "detail": "Complete the full two-step Admin Portal login flow using your environment's Admin (Maker) credentials and the 6-digit verification code.",
            "howTo": [
              "On `{{adminFront}}/login`, enter your environment's Admin (Maker) email and password, then click **Sign in**.",
              "Verify the page advances to the 6-digit MFA verification step rather than opening the dashboard directly.",
              "Retrieve the 6-digit code from your configured SMS/mail channel (`{{maildev}}`) — or, if mock SMS logging is enabled on `{{serverHost}}`, run the `journalctl` command below via SSH.",
              "Type the 6-digit code and submit to finish signing in."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep -Ei 'otp|mfa|verification code|code=' | tail -n 15",
            "expectedOutcome": "Step 1 displays the MFA challenge without granting dashboard access; step 2 accepts the 6-digit code and lands you on `{{adminFront}}/dashboard`."
          },
          {
            "id": "act01-s02-c3",
            "kind": "UI_BUTTON",
            "label": "MFA resend button 30-second cooldown",
            "detail": "Confirm that clicking Resend code starts a 30-second cooldown timer so SMS/email codes cannot be spammed.",
            "howTo": [
              "Sign out (or open a private browser window) and sign in with your environment's Admin (Maker) account until you reach the 6-digit MFA screen.",
              "Click **Resend code** once and watch the button label and disabled state.",
              "Try clicking **Resend code** again before 30 seconds pass (and optionally inspect the Network tab in browser DevTools to see `POST /v1/admin/auth/mfa/resend`)."
            ],
            "expectedOutcome": "The first click sends a new code and disables the button with a 30-second countdown; rapid repeat attempts within 30 seconds are blocked by both the UI and the backend."
          },
          {
            "id": "act01-s02-c4",
            "kind": "ROUTE",
            "label": "Staff invitation acceptance via email link",
            "detail": "Accept a newly invited staff member's email link from your mail viewer (`{{maildev}}`) and verify the invitation link can only be used once.",
            "howTo": [
              "While signed in as your environment's Admin (Maker) account, open **Users** (`{{adminFront}}/users`), click **Invite User** (or **New User**), enter a disposable test email like `uat-invite-test@example.com` with role `OPERATOR`, and submit.",
              "Open your environment's mail viewer (`{{maildev}}`) or test inbox, open the newest invitation email, and open the `/accept-invitation?token=...` link in a private/incognito browser window.",
              "Set a strong password on `/accept-invitation` and submit the form.",
              "Re-open the exact same `/accept-invitation?token=...` URL a second time to verify single-use enforcement."
            ],
            "expectedOutcome": "The invited user becomes active and can sign in on `/login`, and revisiting the same invitation link fails cleanly because the token was consumed."
          },
          {
            "id": "act01-s02-c5",
            "kind": "ROUTE",
            "label": "Forgot password & reset password flow via email",
            "detail": "Exercise `/forgot-password` and `/reset-password` end-to-end using your disposable test staff account so primary admin credentials stay intact.",
            "howTo": [
              "Open `{{adminFront}}/forgot-password` in a private browser window.",
              "Enter the disposable test staff email you activated in the previous check (`uat-invite-test@example.com`) and click submit.",
              "Open your environment's mail viewer (`{{maildev}}`) or test inbox, click the password-reset link to open `/reset-password`, enter a new strong password, and submit.",
              "Return to `/login` and sign in with the new password (and verify revisiting the old reset link fails)."
            ],
            "expectedOutcome": "`/forgot-password` displays a non-enumerating confirmation message, the reset link is delivered, `/reset-password` updates the password, and the reset token cannot be reused."
          },
          {
            "id": "act01-s02-c6",
            "kind": "INVARIANT",
            "label": "Browser cookie session & session-bound CSRF enforcement",
            "detail": "When the environment enables `SESSION_COOKIE_MODE=true`, verify that Admin Portal echoes the `pg_csrf` cookie value in `x-pg-csrf` on state-changing requests and that Admin Edge (`{{adminApi}}`) rejects cookie-authenticated writes missing or mismatching that header.",
            "howTo": [
              "While signed into `{{adminFront}}`, open browser DevTools -> **Network** tab. If the login response uses a bearer token instead of `Set-Cookie`, cookie mode is off: record this check BLOCKED/N/A for the environment rather than sending a static header.",
              "Trigger a harmless POST action (such as opening Global Search `Ctrl+K` and typing a query, which calls `POST /v1/admin/search`) and inspect its **Request Headers** to confirm `x-pg-csrf` and the session cookie are present. In Application -> Cookies, compare `x-pg-csrf` with the readable `pg_csrf` value (they must match).",
              "Right-click that request in DevTools -> **Copy as cURL**, paste it into your terminal, add `-k` if your staging host uses a private/self-signed TLS certificate, delete the `-H 'x-pg-csrf: ...'` flag (or change its value to `wrong`), and run it."
            ],
            "expectedOutcome": "The browser request with the matching session-bound `x-pg-csrf` token succeeds with HTTP 200; replaying the same cookie-authenticated POST without the header (or with a mismatched value) is rejected with HTTP 403."
          },
          {
            "id": "act01-s02-c7",
            "kind": "API",
            "label": "Sign-out & immediate server-side session revocation",
            "detail": "Prove that clicking Sign Out revokes the session token on the server so a copied cookie cannot be replayed afterward.",
            "howTo": [
              "While signed into `{{adminFront}}`, open DevTools -> **Network**, find a `GET /v1/admin/auth/me` (or `/v1/admin/stats/overview`) request, and choose **Copy as cURL**.",
              "Run that copied `curl` command once in your terminal (adding `-k` if needed for staging HTTPS) to confirm it currently returns HTTP 200.",
              "Click your user profile menu in the top-right of the Admin Portal and click **Sign out**.",
              "Re-run the exact same `curl` command in your terminal with the old cookie/token."
            ],
            "expectedOutcome": "Before sign-out the `curl` call returns HTTP 200; immediately after clicking Sign Out, replaying the captured cookie/token returns HTTP 401 Unauthorized."
          },
          {
            "id": "act01-s02-c8",
            "kind": "ROUTE",
            "label": "Branded 404 Not Found screen for unknown URLs",
            "detail": "Verify that visiting a non-existent Admin Portal route renders a clean 404 screen with navigation back to the app.",
            "howTo": [
              "Sign back into `{{adminFront}}` as your environment's Admin (Maker) account.",
              "In the browser address bar, navigate to `{{adminFront}}/this-route-does-not-exist`.",
              "Check browser DevTools -> **Console** for any uncaught errors, then click the button/link to return to the Dashboard."
            ],
            "expectedOutcome": "The branded 404 page renders cleanly with a working link back to `/dashboard` (or `/login`) and zero uncaught console errors."
          }
        ],
        "apis": [
          "POST /v1/admin/auth/login",
          "POST /v1/admin/auth/mfa",
          "POST /v1/admin/auth/mfa/resend",
          "POST /v1/admin/auth/accept-invitation",
          "POST /v1/admin/auth/password/forgot",
          "POST /v1/admin/auth/password/reset",
          "POST /v1/admin/auth/logout",
          "GET /v1/admin/auth/me"
        ],
        "workers": [
          "OutboxNotificationWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-dev-users"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Admin login, 6-digit MFA, cookie CSRF protection, and logout revocation follow the documented contract; cookie forwarding preserves explicit Authorization headers when present, and MFA/token generation uses cryptographically random UUID v4 tokens.",
          "deviationIds": [
            "DEV-014",
            "DEV-015",
            "DEV-040"
          ]
        }
      },
      {
        "id": "act01-s03",
        "actId": "act-01",
        "sceneTitle": "Scene 1.3 · Admin Command Shell & Telemetry",
        "title": "Admin Dashboard, Ledger Solvency Pill, Global Search, Help & Arabic RTL",
        "narrative": "Signed into `/dashboard`, Youssef exercises the shared Admin Portal shell that operators rely on every shift: switching dashboard date periods and currencies, exporting audited KPI and Excel reports, watching the live ledger solvency indicator refresh every 60 seconds, using `Ctrl+K` Global Search and `Ctrl+Shift+K` Handbook Search, opening contextual screen help (`?`), and toggling Dark Mode and Arabic right-to-left layout.",
        "portal": "admin-front",
        "routePath": "/dashboard",
        "persona": "Youssef El-Kikly (Gateway Admin — Maker)",
        "requiredAuthorities": [
          "stats:read",
          "search:read"
        ],
        "estimatedMinutes": 14,
        "beforeYouStart": [
          "Sign into the Admin Portal (`{{adminFront}}/dashboard`) with your environment's Admin (Maker) account.",
          "If the dashboard looks empty, seed sample merchants/transactions (or run the compact synthetic seeder from UAT Studio Data Lab) so search and KPIs return real records.",
          "Keep browser DevTools -> **Network** open on a side panel so you can verify API calls and the 60-second ledger health poll."
        ],
        "glossary": [
          {
            "term": "Double-Entry Ledger Invariant",
            "meaning": "The core accounting law of the gateway: across every posted ledger entry, total debits must always equal total credits (`SUM(debits) == SUM(credits)`). The top-bar Live Invariant Pill continuously shows whether this holds."
          },
          {
            "term": "Global Search (`Ctrl+K`) vs. Handbook Search (`Ctrl+Shift+K`)",
            "meaning": "`Ctrl+K` searches live database records (merchants, users, gateways, payment attempts, reports) filtered by your permissions. `Ctrl+Shift+K` searches the built-in operational handbook documentation."
          },
          {
            "term": "RTL (Right-to-Left) Layout",
            "meaning": "When switched to Arabic (`AR`), the entire interface mirrors horizontally (`dir=\"rtl\"`) — sidebar, tables, drawers, and buttons flip cleanly for Arabic-speaking operators."
          },
          {
            "term": "Audited Export Checklist",
            "meaning": "A mandatory 4-item confirmation checklist shown before exporting financial or operational snapshots so every download creates an immutable audit record."
          }
        ],
        "learning": {
          "whyItExists": "Operations teams live inside the Admin Portal all day. Fast keyboard search, continuous proof that the double-entry ledger balances, audited spreadsheet exports, built-in screen help, and full English/Arabic RTL support keep daily operations fast and safe.",
          "underTheHood": "The Dashboard fetches summary KPIs from `GET /v1/admin/stats/overview` parameterized by time window and currency. Snapshot exports enforce a 4-item checklist and log an audit event (`POST /v1/admin/stats/export-audit`), while activity tables export valid `.xlsx` workbooks through the shared Excel pipeline. The top-bar solvency pill polls `GET /v1/admin/finance/invariant/status` every 60 seconds. `Ctrl+K` calls `POST /v1/admin/search`, which fans out across 21 backend entity providers while enforcing the caller's permissions.",
          "keyInvariants": [
            "Global Search strictly filters hits by backend authorities — non-compliance staff never see confidential AML records.",
            "Every snapshot export requires all 4 checklist boxes and records an immutable audit event.",
            "Every spreadsheet download produces a valid `.xlsx` workbook via the shared Excel export pipeline.",
            "Switching to Arabic sets `dir=\"rtl\"` across the entire shell without clipping menus, modals, or drawers."
          ],
          "guideRefs": [
            "book-1-chapter-1.1",
            "book-8-chapter-8.1"
          ],
          "academyRefs": [
            "FOUNDATION",
            "OPERATOR"
          ],
          "watchOutFor": [
            "Known UI defect (`BUG-10`): clicking a payment-attempt search result inside `Ctrl+K` Global Search routes to the merchant's Transactions tab instead of `/transactions` directly — and if that payment attempt has no `merchantId` attached, clicking it does nothing. Observe and note this behavior during check 5."
          ]
        },
        "checks": [
          {
            "id": "act01-s03-c1",
            "kind": "UI_BUTTON",
            "label": "Dashboard time-period tabs & currency selector",
            "detail": "Switch across the Dashboard timeframe buttons and currency dropdown to confirm KPIs and charts reload accurately.",
            "howTo": [
              "On `{{adminFront}}/dashboard`, locate the timeframe toggle bar (e.g., Today, 7d, 30d) and click each period.",
              "Open the currency selector (for example switching between `LYD` and `USD`) and watch the KPI cards and charts update.",
              "Confirm in browser DevTools -> **Network** that each click fires `GET /v1/admin/stats/overview` with the updated query parameters."
            ],
            "expectedOutcome": "Every switch triggers a fresh `GET /v1/admin/stats/overview` call and updates KPI cards, charts, and activity tables with clean decimal-formatted amounts."
          },
          {
            "id": "act01-s03-c2",
            "kind": "DIALOG",
            "label": "Copy summary & Export snapshot 4-item audit checklist",
            "detail": "Test the Copy summary clipboard action and confirm Export snapshot stays blocked until all 4 governance checkboxes are ticked.",
            "howTo": [
              "On `{{adminFront}}/dashboard`, click **Copy summary** and paste into a scratch editor to confirm a readable KPI brief was copied.",
              "Click **Export snapshot** to open the export confirmation dialog.",
              "Verify the confirm/download button is disabled while fewer than 4 checkboxes are checked.",
              "Tick all 4 checklist items and click confirm while watching DevTools -> **Network** for `POST /v1/admin/stats/export-audit`."
            ],
            "expectedOutcome": "Copy summary copies a structured KPI text summary; Export snapshot unlocks only after all 4 checkboxes are ticked, logs an audit entry via `POST /v1/admin/stats/export-audit`, and downloads the snapshot."
          },
          {
            "id": "act01-s03-c3",
            "kind": "API",
            "label": "Recent activity Excel (.xlsx) export",
            "detail": "Download the Recent Activity spreadsheet from the Dashboard and verify it is a valid `.xlsx` file.",
            "howTo": [
              "Scroll to the Recent Activity section on `{{adminFront}}/dashboard`.",
              "Click the **Export** (Excel/XLSX) button on the Recent Activity table.",
              "Inspect the network call (`GET /v1/admin/stats/recent-activity/export`) and open the downloaded `.xlsx` file (or inspect its file type with `file` in a terminal)."
            ],
            "expectedOutcome": "The endpoint returns HTTP 200 with an Excel spreadsheet content type, and the downloaded `.xlsx` file opens cleanly with readable column headers and formatted timestamps."
          },
          {
            "id": "act01-s03-c4",
            "kind": "INVARIANT",
            "label": "Top-bar Live Invariant Pill & 60-second auto-refresh",
            "detail": "Verify the top-bar ledger solvency pill stays green, polls every 60 seconds, and links straight to the Ledger Invariant page.",
            "howTo": [
              "Locate the Live Invariant status pill in the top header bar of `{{adminFront}}/dashboard`.",
              "Keep browser DevTools -> **Network** filtered by `invariant` for slightly over 60 seconds to watch the automatic poll to `GET /v1/admin/finance/invariant/status`.",
              "Click the pill to navigate to `{{adminFront}}/finance/invariant`, then navigate back to `/dashboard`."
            ],
            "expectedOutcome": "The pill shows healthy balanced status (`SUM(debits) == SUM(credits)`), refreshes automatically every 60 seconds, and opens `/finance/invariant` when clicked."
          },
          {
            "id": "act01-s03-c5",
            "kind": "DIALOG",
            "label": "Global Search (`Ctrl+K`) across 21 entity types & payment-attempt click check",
            "detail": "Search live gateway records with `Ctrl+K` and verify both multi-entity grouping and the known payment-attempt routing quirk (`BUG-10`).",
            "howTo": [
              "Press `Ctrl+K` (or click the Search bar in the top header) to open Global Search.",
              "Type a broad query (such as `dev` or a seeded merchant name, then a gateway name, then a payment reference) and observe the grouped result categories returned by `POST /v1/admin/search`.",
              "Click a merchant or user hit to confirm navigation works.",
              "Re-open `Ctrl+K`, search for a payment attempt reference, click the payment attempt hit, and note whether it navigates to the merchant's Transactions tab or ignores the click if `merchantId` is absent (`BUG-10`)."
            ],
            "expectedOutcome": "Search groups results cleanly across authorized providers out of all 21 backend search providers, merchant/user hits navigate cleanly, and the known `BUG-10` payment-attempt click behavior is observed and documented."
          },
          {
            "id": "act01-s03-c6",
            "kind": "DIALOG",
            "label": "Handbook Search (`Ctrl+Shift+K`) & Context Help drawer (`?`)",
            "detail": "Verify that operators can jump straight to operational handbook articles with `Ctrl+Shift+K` and open screen-specific help with `?`.",
            "howTo": [
              "Press `Ctrl+Shift+K` on `/dashboard` to open the Admin Handbook search modal.",
              "Type `maker-checker`, verify matching handbook sections appear, click one to confirm it opens, then return to `/dashboard`.",
              "Click the `?` help icon in the top bar (or press `?` when not typing in an input) to slide open the contextual help drawer."
            ],
            "expectedOutcome": "Handbook Search opens matching chapters directly, and the Context Help drawer displays guidance tailored specifically to the `/dashboard` screen."
          },
          {
            "id": "act01-s03-c7",
            "kind": "UI_BUTTON",
            "label": "Light/Dark theme toggle & English/Arabic RTL switch",
            "detail": "Switch between Light and Dark themes and between English and Arabic layouts to verify contrast, translations, and right-to-left mirroring.",
            "howTo": [
              "Open the theme switcher in the top bar and toggle between **Light** and **Dark** mode, checking readability of cards, charts, and pills in both.",
              "Open the language toggle and switch from **EN** (English) to **AR** (Arabic).",
              "Verify the sidebar moves to the right, text aligns right-to-left, and no raw translation keys (like `dashboard.kpi.title`) appear.",
              "Switch back to **EN** (or keep your preferred locale) once verified."
            ],
            "expectedOutcome": "Both themes render with crisp contrast, Arabic flips the document to `dir=\"rtl\"` with mirrored sidebar/tables/drawers, and zero untranslated key strings appear."
          },
          {
            "id": "act01-s03-c8",
            "kind": "PARITY",
            "label": "Global Search 21-provider API response verification",
            "detail": "Confirm directly in the network response that `POST /v1/admin/search` returns the full typed 21-provider registry structure.",
            "howTo": [
              "Open browser DevTools -> **Network**, press `Ctrl+K`, and run a search query (for example `a` or `LYD`).",
              "Click the `POST /v1/admin/search` request and open its **Response** JSON tab.",
              "Inspect the returned result groups and verify typed hit objects (ID, type, title, subtitle/metadata) are returned cleanly across authorized providers (including report definitions)."
            ],
            "expectedOutcome": "`POST /v1/admin/search` returns HTTP 200 with structured, permission-filtered hit groups backed by all 21 search providers in `core-rs`."
          }
        ],
        "apis": [
          "GET /v1/admin/stats/overview",
          "POST /v1/admin/stats/export-audit",
          "GET /v1/admin/stats/recent-activity/export",
          "POST /v1/admin/search",
          "GET /v1/admin/finance/invariant/status"
        ],
        "workers": [
          "LedgerInvariantWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "cli-live-shadow-smoke"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Dashboard statistics, export audit logging, Excel export, and all 21 search providers (including report definitions) are served natively by `core-rs`. Known defect `BUG-10` is a frontend routing bug in `admin-front` when clicking a payment-attempt search result.",
          "deviationIds": [
            "DEV-021"
          ]
        },
        "knownBugIds": [
          "BUG-10"
        ]
      },
      {
        "id": "act01-s04",
        "actId": "act-01",
        "sceneTitle": "Scene 1.4 · Staff Access Governance & Four-Eyes Invitations",
        "title": "Staff Directory, Invite-Only Onboarding, Escalation Guard & Maker-Checker Approval",
        "narrative": "Before configuring payment rails, Salma (Security Admin) and Youssef (Gateway Admin) test the staff governance rules on `/users` and `/users/:id`. They verify all 7 staff roles, confirm invited staff never have a password chosen for them by an admin, prove the backend blocks privilege self-escalation, test immediate emergency suspension, and walk through four-eyes maker-checker approval using two separate admin accounts.",
        "portal": "admin-front",
        "routePath": "/users",
        "persona": "Youssef El-Kikly (Maker) & Salma Ben-Ali (Checker)",
        "requiredAuthorities": [
          "user:write",
          "security:write",
          "approval:check"
        ],
        "estimatedMinutes": 14,
        "beforeYouStart": [
          "Have credentials ready for BOTH admin accounts in your environment: Admin (Maker) and Admin (Checker).",
          "Sign into `{{adminFront}}/users` as your environment's Admin (Maker) account in your primary browser window.",
          "Open a separate private/incognito window (or second browser profile) ready to sign in as your environment's Admin (Checker) account for four-eyes approval.",
          "Keep your configured mail viewer (`{{maildev}}`) or staging test inbox open to verify invitation emails."
        ],
        "glossary": [
          {
            "term": "Maker-Checker (Four-Eyes Approval)",
            "meaning": "A security control where one staff member (the Maker) proposes a sensitive change and a different authorized staff member (the Checker) must review and approve it. The backend strictly enforces `maker != checker`."
          },
          {
            "term": "Asymmetric Governance Rule",
            "meaning": "Expanding privileges (activating a user, upgrading a role, or adding permissions) waits in a pending `HTTP 202` approval queue for a Checker, while revoking access (suspending or disabling a compromised account) executes immediately."
          },
          {
            "term": "Invite-Without-Password",
            "meaning": "Admins never type or email passwords for new staff. Creating a user sends a single-use invite link so only the staff member ever knows their password."
          },
          {
            "term": "Self-Escalation Guard",
            "meaning": "A backend rule returning HTTP 403 (`AUTHORITY_ESCALATION_FORBIDDEN`) whenever a user tries to grant a permission they do not hold themselves."
          }
        ],
        "learning": {
          "whyItExists": "Inside a payment processor, a single compromised or rogue staff account must never be able to silently promote itself or grant high-risk permissions. Requiring a second admin for privilege upgrades while allowing instant emergency lockouts protects both security and incident response speed.",
          "underTheHood": "Staff accounts hold one of 7 institutional roles (`GATEWAY_ADMIN`, `SECURITY_ADMIN`, `FINANCE`, `OPERATOR`, `COMPLIANCE`, `MLRO`, `SUPPORT`) plus granular `resource:action` authorities. Although the UI hides buttons you lack permissions for, `core-rs` enforces every authority check server-side. Updating a user's role, authorities, or active status returns `HTTP 202 Accepted` and creates a `USER` approval ticket; suspending or disabling executes immediately with HTTP 200 and logs an audit event.",
          "keyInvariants": [
            "Creating or re-inviting a staff member never accepts or displays a plaintext password.",
            "`core-rs` rejects any attempt to grant an authority the caller does not hold with HTTP 403 `AUTHORITY_ESCALATION_FORBIDDEN`.",
            "The Maker who proposes a role, authority, or activation change can never approve their own ticket.",
            "Privilege expansion queues a `202 USER` approval ticket, whereas emergency suspend/disable takes effect immediately."
          ],
          "guideRefs": [
            "book-2-chapter-2.1",
            "book-2-chapter-2.2",
            "book-2-chapter-2.3"
          ],
          "academyRefs": [
            "SECURITY_ADMIN",
            "FOUNDATION"
          ],
          "watchOutFor": [
            "UI menu hiding is convenience only — always test least-privilege rules at the API or with a lower-privileged account so you know `core-rs` enforces them server-side.",
            "Never suspend your primary Admin (Maker) or Admin (Checker) accounts — always create a disposable test staff user for suspend/disable tests!"
          ]
        },
        "checks": [
          {
            "id": "act01-s04-c1",
            "kind": "ROUTE",
            "label": "Staff directory & all 7 institutional roles",
            "detail": "Confirm `/users` lists internal staff only and offers all 7 institutional roles in both the filter and creation dialog.",
            "howTo": [
              "Navigate to **Users** (`{{adminFront}}/users`) while signed in as your environment's Admin (Maker) account.",
              "Open the Role filter dropdown and then click **New User** (or **Invite User**) to inspect the Role selector.",
              "Verify all 7 staff roles appear: `GATEWAY_ADMIN`, `SECURITY_ADMIN`, `FINANCE`, `OPERATOR`, `COMPLIANCE`, `MLRO`, and `SUPPORT`, with no merchant-portal roles mixed in."
            ],
            "expectedOutcome": "All 7 institutional staff roles appear cleanly in both filters and the creation form, and filtering narrows the directory accurately."
          },
          {
            "id": "act01-s04-c2",
            "kind": "API",
            "label": "Invite-without-password creation & Resend invite email",
            "detail": "Create a new `OPERATOR` staff member without any password field and confirm **Resend invite** delivers a fresh email to your mail viewer (`{{maildev}}`).",
            "howTo": [
              "On `{{adminFront}}/users`, click **New User** / **Invite User**.",
              "Verify there is no password input field anywhere in the form. Enter name `UAT Test Operator`, email `uat-op-test@example.com`, role `OPERATOR`, and submit.",
              "Click the newly created user row to open `/users/:id`, then click **Resend invite**.",
              "Switch to your configured mail viewer (`{{maildev}}`) or test inbox and confirm the invitation emails arrived containing single-use `/accept-invitation` links."
            ],
            "expectedOutcome": "The user is created in `INVITED` status without a password, and **Resend invite** sends a fresh invitation email visible in your mail viewer or test inbox."
          },
          {
            "id": "act01-s04-c3",
            "kind": "INVARIANT",
            "label": "Server-side self-escalation block (`403 AUTHORITY_ESCALATION_FORBIDDEN`)",
            "detail": "Prove that a lower-privileged user cannot call the API directly to grant themselves or someone else an authority they do not possess.",
            "howTo": [
              "Activate the `OPERATOR` test user you invited (via the invitation email in `{{maildev}}`) and sign in as that user in a private browser window.",
              "Open browser DevTools -> **Console** or copy a session cookie from DevTools -> **Network** for that `OPERATOR` session.",
              "Send a `PATCH {{adminApi}}/api/v1/admin/users/:id` request attempting to grant `security:write` or role `GATEWAY_ADMIN` (using that session as the portal does: with a bearer token in `Authorization`, or in cookie mode with the session cookie plus the session-bound `pg_csrf` value echoed in `x-pg-csrf`; add `-k` for a self-signed staging certificate).",
              "Inspect the HTTP status code and JSON error body returned by `core-rs`."
            ],
            "expectedOutcome": "`core-rs` refuses the request with HTTP 403 (`AUTHORITY_ESCALATION_FORBIDDEN` or forbidden authority check) and leaves the target account unchanged."
          },
          {
            "id": "act01-s04-c4",
            "kind": "API",
            "label": "Maker-checker `HTTP 202` pending approval for role or authority edits",
            "detail": "Edit a test user's role or permissions as Maker and verify the backend queues an approval ticket instead of applying it immediately.",
            "howTo": [
              "In your Maker window (signed in with your environment's Admin (Maker) account), open `/users/:id` for your disposable test user (`uat-op-test@example.com`).",
              "Change the user's role (for example from `OPERATOR` to `SUPPORT`) or add an extra authority, then click **Save**.",
              "Watch DevTools -> **Network** for `PATCH /v1/admin/users/:id` returning HTTP `202 Accepted`.",
              "Open **Approvals** (`{{adminFront}}/approvals`) as the same Admin (Maker) account and verify you cannot approve your own pending `USER` ticket."
            ],
            "expectedOutcome": "The backend returns HTTP 202 and creates a pending `USER` approval request; the user's role does not change yet, and the Maker is blocked from self-approving."
          },
          {
            "id": "act01-s04-c5",
            "kind": "UI_BUTTON",
            "label": "Immediate emergency suspend/disable & bulk status update",
            "detail": "Confirm that suspending or disabling a test staff user executes immediately (without waiting for a Checker) and revokes active sessions.",
            "howTo": [
              "On `{{adminFront}}/users` as your Admin (Maker) account, locate your disposable test user (`uat-op-test@example.com`).",
              "Use the row action (or select the checkbox and use the bulk status bar) to **Suspend** or **Disable** that test user (never suspend your primary Maker or Checker accounts).",
              "Watch DevTools -> **Network** to confirm the call completes with HTTP 200 immediately rather than HTTP 202."
            ],
            "expectedOutcome": "The test staff user transitions to Suspended/Disabled immediately with HTTP 200, any active session for that user stops working, and an audit entry is recorded."
          },
          {
            "id": "act01-s04-c6",
            "kind": "UI_BUTTON",
            "label": "Copy access summary & Excel access/directory exports",
            "detail": "Verify both single-user access exports and full staff-directory Excel downloads.",
            "howTo": [
              "Open `/users/:id` for any staff member and click **Copy access summary**, pasting into a scratch note to confirm clean role and authority metadata.",
              "Click **Export access record** on `/users/:id` and confirm the downloaded `.xlsx` file (`GET /v1/admin/users/summary/export`).",
              "Return to `/users` and click **Export** to download the full staff directory spreadsheet (`GET /v1/admin/users/export`)."
            ],
            "expectedOutcome": "Copy access summary puts structured role/permission details on the clipboard, and both spreadsheet exports return valid `.xlsx` files via the shared Excel pipeline."
          },
          {
            "id": "act01-s04-c7",
            "kind": "PARITY",
            "label": "Four-eyes Checker approval execution for `USER` ticket",
            "detail": "Sign in as your environment's Admin (Checker) account, approve the pending `USER` ticket, and confirm the change commits cleanly.",
            "howTo": [
              "In your private/incognito browser window, sign into `{{adminFront}}/login` with your environment's Admin (Checker) account and complete the 6-digit MFA code.",
              "Open **Approvals** (`{{adminFront}}/approvals`), locate the pending `USER` ticket created by Maker in check 4, and click **Approve** (entering an approval note if prompted).",
              "Open `/users/:id` for that test user and confirm the approved role or authority change is now active."
            ],
            "expectedOutcome": "Checker approves the `USER` ticket cleanly, the role/authority change commits atomically in PostgreSQL, and an audit log entry records both the Maker and Checker."
          }
        ],
        "apis": [
          "GET /v1/admin/users",
          "POST /v1/admin/users",
          "GET /v1/admin/users/:id",
          "PATCH /v1/admin/users/:id",
          "POST /v1/admin/users/:id/invite",
          "GET /v1/admin/users/export",
          "GET /v1/admin/users/summary/export"
        ],
        "workers": [
          "OutboxNotificationWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-dev-users",
          "cli-live-shadow-smoke"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Staff directory CRUD, self-escalation blocking, invite-only onboarding, immediate emergency suspend, and `USER` four-eyes approval execution are all natively enforced in `core-rs`."
        }
      }
    ]
  },
  {
    "id": "act-02",
    "number": 2,
    "title": "Setting the House Rules — Platform Settings, Communications, Templates & Outbox",
    "subtitle": "Typed runtime settings with backup/restore previews, email/SMS/OAuth channels, bilingual notification templates, payer Checkout Help Center, and outbox/job observability",
    "chapterTag": "Act 2 · Platform Rules & Messaging",
    "storyPrologue": "With cluster security and staff governance verified, Youssef El-Kikly and Operations Lead Nadia Al-Werfalli set the gateway's operating rules before touching any bank integrations. They tune typed platform settings with safe JSON backup and dry-run restore previews, verify SMTP email, SMS webhook, and Google OAuth channels, edit paired Arabic/English notification templates, build the payer-facing Checkout Help Center, and confirm that the transactional outbox, audit shipper, and background job queues drain cleanly.",
    "storyEpilogue": "Every operational setting is calibrated and backed up: runtime settings have verified restore previews, test emails and SMS probes have fired cleanly, bilingual templates reject broken placeholders before saving, Checkout Help FAQs are published with revision history, and the outbox, audit shipper, and job queues are draining smoothly. Before wiring a single bank connector, Youssef and Nadia open the physically isolated Sandbox Plane and 20-protocol Fake Payment Rails emulator in Act 3.",
    "personas": [
      "Youssef El-Kikly (Gateway Admin — Maker)",
      "Nadia Al-Werfalli (Operations Lead)",
      "Salma Ben-Ali (Security Admin — Checker)"
    ],
    "estimatedMinutes": 50,
    "steps": [
      {
        "id": "act02-s01",
        "actId": "act-02",
        "sceneTitle": "Scene 2.1 · Typed Platform Settings & Backup/Restore",
        "title": "Platform Settings Workbench, Secret Masking & Two-Phase Backup/Restore",
        "narrative": "Youssef opens `/settings/platform` to explore all 9 runtime configuration sections, filter with English and Arabic search terms, create a custom setting, verify that secret values stay masked everywhere, save an edited setting with a mandatory change note and checklist, export both a JSON backup and an Excel summary, and safely dry-run a restore preview before applying.",
        "portal": "admin-front",
        "routePath": "/settings/platform",
        "persona": "Youssef El-Kikly (Gateway Admin)",
        "requiredAuthorities": [
          "settings:read",
          "settings:write"
        ],
        "estimatedMinutes": 14,
        "beforeYouStart": [
          "Sign into the Admin Portal (`{{adminFront}}`) with your environment's Admin (Maker) account.",
          "Open **Settings -> Platform Settings** (`{{adminFront}}/settings/platform`) from the left navigation sidebar.",
          "Keep browser DevTools -> **Network** handy so you can verify secret settings never return plaintext in API responses."
        ],
        "glossary": [
          {
            "term": "Typed Runtime Setting",
            "meaning": "A live configuration value stored in PostgreSQL with an enforced type (boolean, number, string, JSON, or secret) so operators can adjust gateway behavior without redeploying code."
          },
          {
            "term": "Write-Only Secret Masking",
            "meaning": "Settings flagged as secrets are encrypted at rest and displayed only as masked dots (`••••`). Re-saving other fields never overwrites or reveals the stored secret."
          },
          {
            "term": "Two-Phase Restore (Preview then Apply)",
            "meaning": "Uploading a JSON backup first runs a read-only **Restore preview** showing exactly which keys would change. Nothing is modified in PostgreSQL until you explicitly confirm **Restore apply**."
          }
        ],
        "learning": {
          "whyItExists": "Hardcoding operational limits, maintenance toggles, or notification rules inside source code forces risky deployments for routine business changes. A typed, version-audited settings workbench lets admins change settings live while protecting secrets and providing rollback safety.",
          "underTheHood": "Settings are grouped into 9 sections. Secret keys are encrypted at rest and masked in every GET response, history record, and export. Every save requires a change note plus checklist confirmation and appends a revision to the setting's history log. Restore runs `POST /v1/admin/settings/restore-preview` to compute a safe diff before `POST /v1/admin/settings/restore-apply` commits changes.",
          "keyInvariants": [
            "Secret settings never return plaintext in API responses, history views, JSON backups, Excel summaries, or server logs.",
            "Every setting edit records an actor, timestamp, and mandatory change note in its History tab.",
            "Restore preview is strictly read-only; restore apply validates types before committing.",
            "Summary exports use the shared `.xlsx` spreadsheet pipeline and exclude secret plaintext."
          ],
          "guideRefs": [
            "book-1-chapter-1.2",
            "book-2-chapter-2.2"
          ],
          "academyRefs": [
            "GATEWAY_ADMIN",
            "SECURITY_ADMIN"
          ],
          "watchOutFor": [
            "Always restore any test change back to its original value (using the Restore check in step 6!) so later acts run against clean defaults.",
            "Never put sensitive keys or tokens into a plain string setting — always choose the Secret type when creating a sensitive key."
          ]
        },
        "checks": [
          {
            "id": "act02-s01-c1",
            "kind": "ROUTE",
            "label": "9 settings sections, health summary strip, bilingual search & status filters",
            "detail": "Verify all 9 configuration sections, top health counters, English/Arabic search, and status filter pills on `/settings/platform`.",
            "howTo": [
              "Open `{{adminFront}}/settings/platform` and check the top summary bar showing total, customized, default, and secret setting counts.",
              "Click through each of the 9 section tabs/groups to confirm they render cleanly.",
              "Type an English search term (such as `timeout` or `smtp`) and then an Arabic term into the search bar, and toggle status filter pills (e.g., Customized, Default, Secret)."
            ],
            "expectedOutcome": "All 9 sections render without layout clipping, summary strip counts match the table, and bilingual search and status filter pills filter results instantaneously."
          },
          {
            "id": "act02-s01-c2",
            "kind": "DIALOG",
            "label": "Create a new custom runtime setting",
            "detail": "Open the New Setting drawer, define a safe test key with bilingual labels and default value, and save it.",
            "howTo": [
              "On `{{adminFront}}/settings/platform`, click **New setting** to open the creation drawer.",
              "Fill in a test key such as `uat.demo.banner_text`, select a section and type (`string`), enter English and Arabic labels plus a default value like `Hello UAT`, and click **Save**.",
              "Search for `uat.demo.banner_text` in the list to confirm it persisted."
            ],
            "expectedOutcome": "The drawer validates key format and value type, saves cleanly, and the new setting immediately appears in its section."
          },
          {
            "id": "act02-s01-c3",
            "kind": "DIALOG",
            "label": "Setting detail drawer (Overview, Value, History) & secret masking",
            "detail": "Inspect both a secret setting and a normal typed setting to confirm all three tabs work and secrets remain masked.",
            "howTo": [
              "Filter by **Secret** (or locate an existing secret setting like an SMTP password or webhook secret) and click it to open the detail drawer.",
              "Switch through its **Overview**, **Value**, and **History** tabs while checking browser DevTools -> **Network** for `GET /v1/admin/settings`.",
              "Close it and open your non-secret test setting (`uat.demo.banner_text`) to compare its editable Value tab and History tab."
            ],
            "expectedOutcome": "Secret settings display masked placeholders only with zero plaintext in the page DOM or network JSON; the History tab lists version entries with actor, timestamp, and change notes."
          },
          {
            "id": "act02-s01-c4",
            "kind": "UI_BUTTON",
            "label": "Reset form to default, change note & checklist save guard",
            "detail": "Verify the reset button restores default editor values and that saving stays locked until a change note and checklist are completed.",
            "howTo": [
              "Open the detail drawer for `uat.demo.banner_text` (or another safe non-secret setting) and go to the **Value** tab.",
              "Type a temporary value, then click **Reset form to default** and confirm the field reverts to its default value.",
              "Now enter a new test value (`Updated UAT Value`) and verify the Save button stays disabled until you type a change note and tick the confirmation checklist.",
              "Complete the change note and checklist, click **Save**, then open the **History** tab."
            ],
            "expectedOutcome": "Reset form to default reverts the input cleanly; saving unlocks only after change note + checklist are complete, commits immediately, and adds a new row in the History tab."
          },
          {
            "id": "act02-s01-c5",
            "kind": "UI_BUTTON",
            "label": "Export JSON backup & Export Excel summary",
            "detail": "Download both the JSON backup snapshot (used for restore in the next check) and the `.xlsx` summary report.",
            "howTo": [
              "On `{{adminFront}}/settings/platform`, click **Export backup** to download the JSON configuration snapshot and save it locally.",
              "Open the downloaded JSON file briefly to confirm it contains setting keys and metadata with secret values redacted/excluded.",
              "Click **Export summary** to download the Excel `.xlsx` summary spreadsheet."
            ],
            "expectedOutcome": "The JSON backup downloads cleanly with zero plaintext secrets, and the Excel summary downloads as a valid `.xlsx` workbook."
          },
          {
            "id": "act02-s01-c6",
            "kind": "DIALOG",
            "label": "Two-phase Restore preview & Restore apply",
            "detail": "Modify a test setting, upload the JSON backup you just exported, preview the exact diff without mutating anything, and then apply the restore.",
            "howTo": [
              "Edit `uat.demo.banner_text` to a different value (`Before Restore`) and save it.",
              "Click **Restore** on `/settings/platform`, upload the JSON backup file downloaded in check 5, and click **Restore preview**.",
              "Inspect the preview diff table — confirm it highlights only `uat.demo.banner_text` and that refreshing in another tab shows the DB has NOT changed yet.",
              "Click **Restore apply**, confirm, and verify `uat.demo.banner_text` returns to `Updated UAT Value` with a new restore row in History."
            ],
            "expectedOutcome": "Restore preview computes an accurate read-only diff (`POST /v1/admin/settings/restore-preview`), and Restore apply (`POST /v1/admin/settings/restore-apply`) restores the prior value and writes a history audit entry."
          },
          {
            "id": "act02-s01-c7",
            "kind": "PARITY",
            "label": "Verify settings API responses in DevTools",
            "detail": "Inspect the network JSON for settings listing and restore preview to confirm clean section grouping, secret flags, and diff payload shapes.",
            "howTo": [
              "In browser DevTools -> **Network**, click the most recent `GET /v1/admin/settings` and `POST /v1/admin/settings/restore-preview` responses.",
              "Confirm each setting item carries its section, data type, masked flag for secrets, and value metadata, and that restore-preview returns structured `changes` diff entries."
            ],
            "expectedOutcome": "All settings and restore-preview endpoints return HTTP 200 with clean typed JSON and zero exposed secret plaintext."
          }
        ],
        "apis": [
          "GET /v1/admin/settings",
          "POST /v1/admin/settings",
          "PUT /v1/admin/settings/:key",
          "GET /v1/admin/settings/:key/history",
          "GET /v1/admin/settings/backup",
          "GET /v1/admin/settings/summary/export",
          "POST /v1/admin/settings/restore-preview",
          "POST /v1/admin/settings/restore-apply"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-db-seed",
          "cli-live-shadow-smoke"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Platform settings CRUD, revision history, secret masking, JSON backup, Excel summary export, and two-phase restore preview/apply are implemented natively in `core-rs`."
        }
      },
      {
        "id": "act02-s02",
        "actId": "act-02",
        "sceneTitle": "Scene 2.2 · Communication Channels & Bilingual Templates",
        "title": "Email, SMS & OAuth Channels + Bilingual Notification Templates",
        "narrative": "Staying inside `/settings/platform`, Youssef switches to the Communication and Notification Templates tabs. He checks the live status of SMTP Email, SMS Webhook, and Google OAuth, fires test email and SMS probes (verifying delivery in the configured mail viewer at `{{maildev}}`), checks maintenance warning banners, and edits a paired Arabic/English template while proving that mistyped double-brace template placeholders are rejected before saving.",
        "portal": "admin-front",
        "routePath": "/settings/platform",
        "persona": "Youssef El-Kikly (Gateway Admin) & Nadia Al-Werfalli (Operations Lead)",
        "requiredAuthorities": [
          "settings:read",
          "settings:write"
        ],
        "estimatedMinutes": 12,
        "beforeYouStart": [
          "Keep `{{adminFront}}/settings/platform` open while signed in with your environment's Admin (Maker) account.",
          "Open your environment's configured mail viewer (`{{maildev}}`) or staging test inbox in a side tab so you can watch test emails and rendered template messages arrive in real time."
        ],
        "glossary": [
          {
            "term": "Notification Template Placeholder",
            "meaning": "A named double-brace variable inside an email or SMS template (such as `recipientName` or `otpCode` enclosed in double curly braces) that gets replaced with live data when the message is sent. Unknown variables are blocked at save time so customers never see broken raw braces."
          },
          {
            "term": "Transactional Outbox Notification Worker",
            "meaning": "A background worker (`OutboxNotificationWorker`) that picks up queued notification rows written inside database transactions, renders the English or Arabic template, and dispatches the email or SMS safely."
          }
        ],
        "learning": {
          "whyItExists": "OTP codes, merchant invitations, KYB approvals, and settlement notices all travel through these channels and templates. Validating SMTP/SMS transport live and rejecting bad template variables at edit time prevents silent customer communication outages.",
          "underTheHood": "`GET /v1/admin/settings/communication/status` reports configured status for SMTP Email, SMS Webhook, and Google OAuth without revealing credentials. Notification templates store paired English and Arabic subjects/bodies in PostgreSQL along with an allow-list of valid placeholders; `PUT /v1/admin/settings/notification-templates/:id` validates both languages synchronously before saving.",
          "keyInvariants": [
            "English and Arabic template versions stay synchronized with the same allowed placeholder contract.",
            "Saving a template containing an unknown or unclosed double-brace placeholder fails immediately with HTTP 400 and never overwrites the live template.",
            "Test email and test SMS responses never expose SMTP passwords or webhook signing secrets.",
            "Real domain notifications render and deliver asynchronously via `OutboxNotificationWorker`."
          ],
          "guideRefs": [
            "book-1-chapter-1.2"
          ],
          "academyRefs": [
            "GATEWAY_ADMIN",
            "OPERATOR"
          ],
          "watchOutFor": [
            "In test/staging deployments, outbound SMTP emails are typically captured by your configured mail viewer (`{{maildev}}`) or test inbox rather than real customer addresses.",
            "If you toggle maintenance mode to inspect the warning banner in check 4, make sure to turn maintenance mode back OFF immediately afterward."
          ]
        },
        "checks": [
          {
            "id": "act02-s02-c1",
            "kind": "API",
            "label": "SMTP Email, SMS Webhook & Google OAuth channel status cards",
            "detail": "Inspect the live health and configuration badges for all three communication channels on the Communication tab.",
            "howTo": [
              "On `{{adminFront}}/settings/platform`, click the **Communication** tab.",
              "Inspect the three status cards: **SMTP Email**, **SMS Webhook**, and **Google OAuth**.",
              "Confirm in DevTools -> **Network** that `GET /v1/admin/settings/communication/status` returns HTTP 200 with masked/redacted credentials."
            ],
            "expectedOutcome": "All three channel cards display clear enabled/configured status badges with zero plaintext passwords or OAuth client secrets in the UI or API payload."
          },
          {
            "id": "act02-s02-c2",
            "kind": "UI_BUTTON",
            "label": "Send test email & verify delivery",
            "detail": "Dispatch a live test email from the Communication tab and confirm it lands in your configured mail viewer (`{{maildev}}`) or test inbox.",
            "howTo": [
              "On the **Communication** tab, click **Send test email**.",
              "Enter a test recipient address like `uat-check@example.com` (or a test inbox configured for your environment) and submit.",
              "Switch to your mail viewer (`{{maildev}}`) or test inbox and refresh if needed."
            ],
            "expectedOutcome": "The Admin Portal shows a success toast, and a formatted test email arrives in your mail viewer or test inbox within a few seconds."
          },
          {
            "id": "act02-s02-c3",
            "kind": "UI_BUTTON",
            "label": "Send test SMS probe",
            "detail": "Fire a test SMS message to a Libyan test mobile number and observe the transport response.",
            "howTo": [
              "On the **Communication** tab, click **Send test SMS**.",
              "Enter a test Libyan phone number (`+218910000001`) and submit.",
              "Observe the toast/status result and optionally inspect the `pg-core-back*` service journal via SSH on `{{serverHost}}` (`sudo journalctl -u 'pg-core-back*' -b --no-pager | tail -n 30`) to verify the outbound SMS log entry."
            ],
            "expectedOutcome": "The test SMS endpoint executes cleanly and returns either a confirmed delivery receipt or a clear transport diagnostic if pointing at a staging mock endpoint, with no leaked secrets."
          },
          {
            "id": "act02-s02-c4",
            "kind": "INVARIANT",
            "label": "Maintenance / degraded channel warning banner",
            "detail": "Confirm that degraded channel status or maintenance mode displays a clear warning alert in both English and Arabic.",
            "howTo": [
              "Inspect the **Communication** tab for any degraded/unconfigured channel warning alert (or temporarily toggle a maintenance setting in the Platform Settings tab and return to Communication).",
              "Switch the UI language briefly between **EN** and **AR** to confirm the warning banner reads cleanly in both directions.",
              "If you enabled maintenance mode for this test, turn it back **OFF** right away."
            ],
            "expectedOutcome": "A prominent alert banner warns operators clearly about degraded or maintenance state in both English and Arabic without breaking page layout."
          },
          {
            "id": "act02-s02-c5",
            "kind": "API",
            "label": "Edit & save a paired English/Arabic notification template",
            "detail": "Open an existing notification template, make a harmless wording tweak in both English and Arabic, and confirm it saves.",
            "howTo": [
              "Click the **Notification Templates** tab inside `{{adminFront}}/settings/platform`.",
              "Select a template you can trigger easily (such as Staff Invitation) to view its English and Arabic subject/body editors and allowed placeholder chips.",
              "Add a harmless note like `[UAT]` to a non-placeholder part of both the English and Arabic bodies and click **Save**."
            ],
            "expectedOutcome": "`PUT /v1/admin/settings/notification-templates/:id` returns HTTP 200, persists both English and Arabic text, and records the edit in template history."
          },
          {
            "id": "act02-s02-c6",
            "kind": "INVARIANT",
            "label": "Reject invalid template placeholders before saving",
            "detail": "Insert a nonexistent double-brace template placeholder into the Arabic body while keeping English valid, and verify the backend rejects the save.",
            "howTo": [
              "Inside the same notification template editor, leave the English body valid.",
              "Type an unknown double-brace placeholder (two opening curly braces, `nonExistentField`, two closing curly braces) inside the Arabic body and click **Save**.",
              "Observe the error alert and check DevTools -> **Network** for the HTTP 400 response, then remove that invalid placeholder."
            ],
            "expectedOutcome": "The server rejects the request with HTTP 400 naming the invalid placeholder (`nonExistentField`), and the previously saved live template remains untouched."
          },
          {
            "id": "act02-s02-c7",
            "kind": "WORKER",
            "label": "Confirm background notification worker renders the updated template",
            "detail": "Trigger a real notification event and confirm the delivered email in your mail viewer (`{{maildev}}`) includes your updated template wording and substituted variables.",
            "howTo": [
              "Open **Users** (`{{adminFront}}/users`), open your disposable invited user from Act 1, and click **Resend invite** (matching the template you edited in check 5).",
              "Wait 3–5 seconds, then switch to your mail viewer (`{{maildev}}`) or test inbox and open the newly delivered email.",
              "Verify your `[UAT]` copy edit appears and every template placeholder was replaced with real values (zero raw curly-brace tokens left unrendered). Afterward, feel free to revert `[UAT]` in the template."
            ],
            "expectedOutcome": "`OutboxNotificationWorker` picks up the queued outbox row, renders the updated template with real substituted values, and delivers it once to the configured mail channel."
          }
        ],
        "apis": [
          "GET /v1/admin/settings/communication/status",
          "POST /v1/admin/settings/communication/test-email",
          "POST /v1/admin/settings/communication/test-sms",
          "GET /v1/admin/settings/notification-templates",
          "GET /v1/admin/settings/notification-templates/:id",
          "PUT /v1/admin/settings/notification-templates/:id"
        ],
        "workers": [
          "OutboxNotificationWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "pg-reset-webhooks-notifs"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Communication channel health checks, SMTP test dispatch, and bilingual notification template CRUD with placeholder validation are implemented natively in `core-rs`.",
          "deviationIds": [
            "DEV-082"
          ]
        }
      },
      {
        "id": "act02-s03",
        "actId": "act-02",
        "sceneTitle": "Scene 2.3 · Payer-Facing Checkout Help Center",
        "title": "Configure Checkout Help Contacts, Bilingual FAQs & Version Rollback",
        "narrative": "Before any consumer opens a hosted checkout page, Nadia configures the Checkout Help Center on `/settings/checkout-help`. She sets platform vs. merchant contact visibility, WhatsApp/phone/email support details, Tripoli working hours in English and Arabic, and an ordered FAQ list — watching the Live Preview Card update on every keystroke, testing the unsaved-changes guard, and rolling back an older revision with side-by-side diffing.",
        "portal": "admin-front",
        "routePath": "/settings/checkout-help",
        "persona": "Nadia Al-Werfalli (Operations Lead)",
        "requiredAuthorities": [
          "settings:read",
          "settings:write"
        ],
        "estimatedMinutes": 12,
        "beforeYouStart": [
          "Sign into the Admin Portal (`{{adminFront}}`) with your environment's Admin (Maker) account.",
          "Open **Settings -> Checkout Help** (`{{adminFront}}/settings/checkout-help`) from the sidebar."
        ],
        "glossary": [
          {
            "term": "Checkout Help Center",
            "meaning": "The support drawer/panel shown to everyday payers on hosted checkout pages (`{{checkoutFront}}`) if their bank OTP is delayed or they need assistance."
          },
          {
            "term": "Live Preview Card",
            "meaning": "An on-page preview beside the editor that renders exactly what payers will see at checkout as you type or toggle switches, before you hit Save."
          },
          {
            "term": "Unsaved Changes Guard",
            "meaning": "A browser and router safety prompt that stops you from accidentally closing the tab or navigating away while you have unsaved edits."
          }
        ],
        "learning": {
          "whyItExists": "When a consumer's bank OTP lags during checkout, visible bilingual help (WhatsApp, hotline, working hours, and clear FAQs) prevents panic retries and unnecessary disputes. Centralizing this configuration lets Operations update checkout guidance across all merchants instantly.",
          "underTheHood": "`GET/PUT /v1/admin/settings/checkout-support` stores the support configuration (`enabled`, `show_platform_contact`, `show_merchant_contact`, contact channels, bilingual working hours, and ordered FAQs). Every save writes an immutable revision queryable via `/history`, enabling side-by-side comparison (`Compare with current`), one-click rollback into the editor (`Load into editor`), and Excel summary export.",
          "keyInvariants": [
            "Unsaved form edits trigger a warning before leaving the page or closing the tab.",
            "Every save writes an immutable history revision that can be compared side-by-side and loaded back into the editor.",
            "The Live Preview Card accurately reflects contact visibility toggles and FAQ edits in real time before saving.",
            "English and Arabic FAQ question/answer pairs stay aligned when adding or deleting rows."
          ],
          "guideRefs": [
            "book-4-chapter-4.1"
          ],
          "academyRefs": [
            "SUPPORT",
            "OPERATOR"
          ],
          "watchOutFor": [
            "Make sure the main **Enabled** toggle is switched back ON before finishing this scene so Checkout pages in later acts display the Help Center."
          ]
        },
        "checks": [
          {
            "id": "act02-s03-c1",
            "kind": "API",
            "label": "Edit visibility toggles, contact details & working hours with Live Preview",
            "detail": "Update Checkout Help visibility switches and bilingual contact info while verifying the Live Preview Card reacts immediately.",
            "howTo": [
              "Open `{{adminFront}}/settings/checkout-help`.",
              "Toggle **Enabled**, **Show platform contact**, and **Show merchant contact** on and off while watching the Live Preview Card.",
              "Update WhatsApp (`+218910000100`), Phone (`+218210000100`), Email (`support@payment-gateway.local`), and both English and Arabic Tripoli working hours.",
              "Leave **Enabled** turned ON so payers can see the Help Center."
            ],
            "expectedOutcome": "Every toggle and keystroke updates the Live Preview Card immediately with clean formatting and no clipped inputs."
          },
          {
            "id": "act02-s03-c2",
            "kind": "UI_BUTTON",
            "label": "Add & remove bilingual FAQ items",
            "detail": "Verify the FAQ repeater lets operators add paired English/Arabic Q&A rows, preview them live, and delete a draft row cleanly.",
            "howTo": [
              "In the FAQ section on `/settings/checkout-help`, click **Add FAQ**.",
              "Fill in an English question/answer (for example `Why didn't my OTP arrive?`) and its Arabic translation, and confirm it appears in the Live Preview Card.",
              "Click **Add FAQ** a second time to add a temporary draft row, then click its **Remove/Delete** button to verify removal."
            ],
            "expectedOutcome": "Adding and removing FAQ rows updates the list and Live Preview Card instantaneously without scrambling row order."
          },
          {
            "id": "act02-s03-c3",
            "kind": "INVARIANT",
            "label": "Unsaved changes warning when navigating away",
            "detail": "Prove the page warns the operator before discarding unsaved Checkout Help edits.",
            "howTo": [
              "Make a small edit to working hours without clicking Save yet.",
              "Click another sidebar link (such as **Dashboard**) or attempt to reload the browser tab.",
              "Cancel/stay on the page when the unsaved-changes confirmation appears so your edits are preserved."
            ],
            "expectedOutcome": "The app intercepts navigation and warns you about unsaved changes instead of silently losing your edits."
          },
          {
            "id": "act02-s03-c4",
            "kind": "API",
            "label": "Save two revisions & verify History list",
            "detail": "Save two distinct versions with change notes and inspect the immutable revision history.",
            "howTo": [
              "Enter a change note such as `UAT revision 1 — initial Tripoli hours` and click **Save**.",
              "Adjust the working hours slightly, enter a second change note (`UAT revision 2 — extended hours`), and click **Save** again.",
              "Open the **History** panel on `/settings/checkout-help`."
            ],
            "expectedOutcome": "`GET /v1/admin/settings/checkout-support/history` displays both revisions newest-first with actor name, timestamp, and change note."
          },
          {
            "id": "act02-s03-c5",
            "kind": "DIALOG",
            "label": "Compare with current diff & Load into editor rollback",
            "detail": "Inspect the field-by-field diff against an earlier revision, load that older revision into the editor, and re-save it.",
            "howTo": [
              "In the **History** panel on `/settings/checkout-help`, find `UAT revision 1` and click **Compare with current**.",
              "Confirm the comparison view highlights the exact difference in working hours (and any FAQ changes).",
              "Click **Load into editor**, observe the form populate with Revision 1's values and mark itself dirty, then enter a rollback note and click **Save**."
            ],
            "expectedOutcome": "The diff highlights changed fields clearly, **Load into editor** restores Revision 1 into the form without silently committing, and clicking Save creates Revision 3."
          },
          {
            "id": "act02-s03-c6",
            "kind": "UI_BUTTON",
            "label": "Export Checkout Help summary spreadsheet (.xlsx)",
            "detail": "Download the Checkout Help summary report and confirm it opens cleanly as an Excel workbook.",
            "howTo": [
              "Click **Export summary** on `{{adminFront}}/settings/checkout-help`.",
              "Confirm DevTools -> **Network** shows `GET /v1/admin/settings/checkout-support/summary/export` returning HTTP 200.",
              "Open the downloaded `.xlsx` file to check that active contact channels, working hours, and bilingual FAQs are listed."
            ],
            "expectedOutcome": "A valid `.xlsx` workbook downloads via the shared Excel pipeline containing the current support contacts, working hours, and bilingual FAQ entries."
          },
          {
            "id": "act02-s03-c7",
            "kind": "PARITY",
            "label": "Verify Checkout Support JSON schema for Checkout Portal",
            "detail": "Inspect the `GET /v1/admin/settings/checkout-support` and `/history` JSON responses to confirm they match what Checkout Portal expects.",
            "howTo": [
              "In browser DevTools -> **Network**, open the `GET /v1/admin/settings/checkout-support` response.",
              "Verify `enabled`, `show_platform_contact`, `show_merchant_contact`, contact fields, bilingual working hours, and the `faqs` array are all populated cleanly."
            ],
            "expectedOutcome": "Both endpoints return clean HTTP 200 JSON matching the Checkout Help schema with `enabled: true`."
          }
        ],
        "apis": [
          "GET /v1/admin/settings/checkout-support",
          "PUT /v1/admin/settings/checkout-support",
          "GET /v1/admin/settings/checkout-support/history",
          "GET /v1/admin/settings/checkout-support/summary/export"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-db-seed"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Checkout Help configuration, immutable revision history, diff rollback, and Excel summary export are served natively by `core-rs`."
        }
      },
      {
        "id": "act02-s04",
        "actId": "act-02",
        "sceneTitle": "Scene 2.4 · Transactional Outbox, Audit Shipper & Job Ops",
        "title": "Monitor Outbox, Audit Stream & Recover Failed Jobs or Notifications",
        "narrative": "To prove asynchronous side-effects are observable and recoverable, Youssef opens `/system/jobs-outbox`. He reads the top health metrics (including ledger shard checkpoint lag), checks that the Outbox and Audit-Outbox tabs are strictly read-only so immutable records cannot be altered, watches live events drain through the workers, and verifies the operator recovery buttons for requeuing jobs and retrying notifications.",
        "portal": "admin-front",
        "routePath": "/system/jobs-outbox",
        "persona": "Youssef El-Kikly (Gateway Admin / Platform Engineer)",
        "requiredAuthorities": [
          "system:read",
          "system:write"
        ],
        "estimatedMinutes": 12,
        "beforeYouStart": [
          "Sign into the Admin Portal (`{{adminFront}}`) with your environment's Admin (Maker) account.",
          "Open **System -> Jobs & Outbox** (`{{adminFront}}/system/jobs-outbox`) from the sidebar.",
          "Have a second Admin Portal tab open on `/settings/platform` so you can make a small setting edit and watch fresh outbox/audit rows appear and drain.",
          "For the final infrastructure check, have SSH access to `{{serverHost}}` with permission to run `systemctl`, `journalctl` and `curl` through `sudo`."
        ],
        "glossary": [
          {
            "term": "Transactional Outbox",
            "meaning": "A database table where domain events and notifications are saved inside the exact same PostgreSQL transaction as the business change. A background worker then delivers them reliably so nothing is lost even if a server crashes."
          },
          {
            "term": "Audit Outbox & Audit Shipper",
            "meaning": "An append-only queue of tamper-evident audit records shipped by a single cluster-wide worker (`AuditShipperWorker`) so every administrative action has an unbroken audit trail."
          },
          {
            "term": "Ledger Shard Checkpoint Lag",
            "meaning": "How far behind the background checkpoint worker is in summarizing high-throughput ledger shards. Zero or near-zero lag means accounting rollups are keeping up cleanly."
          },
          {
            "term": "Singleton worker",
            "meaning": "A background job that is allowed to run in only one `core-rs` process at a time, even when several core nodes are running. It is enforced with a PostgreSQL advisory lock, so a second node waits instead of doing the same work twice."
          },
          {
            "term": "Core /health worker snapshot",
            "meaning": "The `workers` array returned by `core-rs` at `/health`. It lists every background worker registered in that process with `running`, `leader`, `singleton`, `ticks`, `failures` and the last error — the most direct way to see the worker fleet without reading logs."
          }
        ],
        "learning": {
          "whyItExists": "Financial systems can never send emails or webhooks directly inside an open database transaction without risking half-saved data if the network fails. The transactional outbox commits data, events, and audit records atomically, and this screen gives operators clear visibility and safe retry buttons when a downstream transport fails.",
          "underTheHood": "`GET /v1/admin/system/jobs-outbox/summary` collects queue counts, dead-letter totals, ledger shard checkpoint lag, and shard scaling metrics. Four tabs query `/outbox`, `/audit-outbox`, `/jobs`, and `/notifications`. Outbox and Audit-Outbox are intentionally monitor-only so nobody can tamper with immutable logs, while Jobs and Notifications provide audited Requeue and Retry actions.",
          "keyInvariants": [
            "Ledger, outbox, and audit writes on critical paths commit inside one PostgreSQL transaction.",
            "Outbox and Audit-Outbox tabs are read-only — operators cannot edit or delete immutable event or audit rows.",
            "`AuditShipperWorker` holds a cluster singleton lease so audit batches ship in order without duplicates.",
            "Requeuing a failed job or retrying a failed notification is idempotent and writes an operator audit entry."
          ],
          "guideRefs": [
            "book-1-chapter-1.2",
            "book-8-chapter-8.1"
          ],
          "academyRefs": [
            "GATEWAY_ADMIN",
            "OPERATOR"
          ],
          "watchOutFor": [
            "If there are currently zero failed jobs or failed notifications (which is normal on a healthy stack!), inspect the Jobs and Notifications tables, check filters for `COMPLETED`/`SENT`, and note that Requeue/Retry buttons appear specifically on `FAILED` or dead-lettered rows."
          ]
        },
        "checks": [
          {
            "id": "act02-s04-c1",
            "kind": "API",
            "label": "Summary strip, queue depths & ledger shard checkpoint lag",
            "detail": "Verify the top health cards on `/system/jobs-outbox` report queue depths, checkpoint lag, and shard scaling telemetry.",
            "howTo": [
              "Open `{{adminFront}}/system/jobs-outbox`.",
              "Read the top metric strip populated by `GET /v1/admin/system/jobs-outbox/summary`: pending/failed counts for Outbox, Audit-Outbox, Jobs, and Notifications, plus Ledger Shard Checkpoint Lag and last scaling metrics."
            ],
            "expectedOutcome": "All summary metrics load with HTTP 200 and show healthy low/zero backlog and checkpoint lag."
          },
          {
            "id": "act02-s04-c2",
            "kind": "INVARIANT",
            "label": "Monitor-only Outbox & Audit-Outbox tabs (no edit or delete)",
            "detail": "Confirm operators can inspect and filter Outbox and Audit-Outbox rows, but cannot modify or delete immutable records.",
            "howTo": [
              "Click the **Outbox** tab, filter by status or event type, and click a row to inspect its detail panel.",
              "Switch to the **Audit-Outbox** tab and inspect a recent row.",
              "Verify neither tab shows any Edit, Delete, or Purge buttons."
            ],
            "expectedOutcome": "Both tabs display event type, aggregate ID, status, and timestamps clearly, and strictly enforce monitor-only access with zero destructive buttons."
          },
          {
            "id": "act02-s04-c3",
            "kind": "UI_BUTTON",
            "label": "Background Jobs tab & Requeue failed job control",
            "detail": "Inspect the Background Jobs table and verify that failed/dead-lettered jobs can be requeued safely.",
            "howTo": [
              "Click the **Jobs** tab on `{{adminFront}}/system/jobs-outbox`.",
              "Filter by status (`FAILED` or `DEAD_LETTER`). If a failed job exists, click **Requeue** and confirm it calls `POST /v1/admin/system/jobs/:id/requeue` and returns to a runnable state.",
              "If no failed jobs exist on your clean stack, filter by **All** / **Completed** to verify recent background jobs ran cleanly and confirm the queue shows zero stuck jobs."
            ],
            "expectedOutcome": "The Jobs table loads via `GET /v1/admin/system/jobs`; any failed job requeues cleanly via HTTP 200 and gets picked up by `BackgroundJobWorker` on its next poll."
          },
          {
            "id": "act02-s04-c4",
            "kind": "UI_BUTTON",
            "label": "Notifications tab & Retry failed delivery control",
            "detail": "Inspect outbound notification deliveries and confirm failed rows expose a Retry action.",
            "howTo": [
              "Click the **Notifications** tab on `{{adminFront}}/system/jobs-outbox`.",
              "Inspect recent delivered notifications (such as the invite and test emails you sent earlier).",
              "Filter by `FAILED` — if a failed notification exists, click **Retry** (`POST /v1/admin/system/notifications/:id/retry`) and refresh to verify redelivery scheduling."
            ],
            "expectedOutcome": "The Notifications tab lists delivery status and timestamps accurately, and **Retry** schedules immediate redelivery through `OutboxNotificationWorker`."
          },
          {
            "id": "act02-s04-c5",
            "kind": "WORKER",
            "label": "Live end-to-end draining of Outbox, Audit Shipper & Notification workers",
            "detail": "Trigger a real write in another tab and watch fresh outbox and audit rows advance from pending to processed/shipped automatically.",
            "howTo": [
              "In your second browser tab on `/settings/platform`, save a harmless edit to your test setting (`uat.demo.banner_text`) or resend a test staff invite.",
              "Return to `{{adminFront}}/system/jobs-outbox`, refresh the **Outbox**, **Audit-Outbox**, and **Notifications** tabs over the next 5–10 seconds.",
              "Watch the freshly created rows transition cleanly from `PENDING` to `PROCESSED` / `SHIPPED` / `SENT`."
            ],
            "expectedOutcome": "All three workers drain fresh records automatically within seconds with zero stuck pending rows."
          },
          {
            "id": "act02-s04-c6",
            "kind": "WORKER",
            "label": "Confirm the Audit Shipper runs once per cluster and the worker fleet is healthy",
            "detail": "This is a server-side infrastructure check, not a browser screen. It proves that the running `core-rs` service answered every Jobs & Outbox tab, that the worker which copies audit records into the tamper-evident audit database is alive with no failed ticks, and that only one core process owns that job across the cluster.",
            "howTo": [
              "Two words in this check need context. A **worker** is a background loop inside `core-rs` that does work the browser never waits for. A **singleton** worker may run in only one core process at a time, enforced by a PostgreSQL advisory lock, so a second node waits instead of doing the same job twice.",
              "SSH into the deployed server: `ssh <user>@{{serverHost}}`.",
              "Run the copy-paste command below. It discovers the Admin Edge mTLS client certificate and the Core Live URL from `systemd`, prints the four relevant workers from Core `/health`, then prints recent worker activity and errors from the Core service journal.",
              "In block 1, find `AuditShipperWorker` and confirm `running=true`, `leader=true`, `singleton=true`, `failures=0` and `last_error=null`.",
              "Read blocks 2 and 3. `AuditShipperWorker: shipped audit rows` only appears when there was something to ship, so an empty activity block on an idle stack is normal. Block 3 must be empty of failures.",
              "Back in the browser, open DevTools -> **Network**, reload `{{adminFront}}/system/jobs-outbox` and confirm `/summary`, `/outbox`, `/audit-outbox`, `/jobs` and `/notifications` returned HTTP 200."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nADMIN_UNIT=$(systemctl list-units --type=service --state=running 'pg-admin-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$ADMIN_UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nCERT=$(systemctl cat \"$ADMIN_UNIT\" | sed -n 's/^LoadCredential=tls-client-cert://p' | tail -n1)\nKEY=$(systemctl cat \"$ADMIN_UNIT\" | sed -n 's/^LoadCredential=tls-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$ADMIN_UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nLIVE_URL=$(sudo grep -h '^CORE_BACK_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nCORE_UNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\necho \"=== 1. Live worker snapshot from Core /health ===\"\nsudo curl -sf --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${LIVE_URL:-{{coreLive}}}/health\" | sed 's/},{/}\\n{/g' | grep -E '\"name\":\"(AuditShipperWorker|OutboxRelayWorker|OutboxNotificationWorker|LedgerCheckpointWorker)\"' || true\necho \"=== 2. Recent worker activity in the Core journal (empty is normal when idle) ===\"\nsudo journalctl -u \"$CORE_UNIT\" -b --no-pager | grep -Ei 'AuditShipper|OutboxRelay|OutboxNotification|LedgerCheckpoint' | tail -n 20 || true\necho \"=== 3. Recent worker failures (this block must be empty) ===\"\nsudo journalctl -u \"$CORE_UNIT\" -b --no-pager | grep -Ei 'worker tick failed|leader election failed' | tail -n 10 || true",
            "expectedOutcome": "`AuditShipperWorker` reports `running=true`, `leader=true`, `singleton=true`, `failures=0` and no last error; the other three workers report `running=true` with zero failures; the journal contains no `worker tick failed` or `leader election failed` lines; and all five Jobs & Outbox read requests return HTTP 200.",
            "help": {
              "overview": "Background workers are small loops inside `core-rs` that do work the browser never waits for: draining the outbox, sending notifications, writing ledger checkpoints and shipping audit rows to the separate audit database. Some of them are **singletons**: only one process in the whole cluster may run that job. `core-rs` enforces this with a PostgreSQL advisory lock, so a second core node waits instead of shipping the same audit rows twice. Core exposes a live snapshot of every registered worker at `/health`, and that snapshot — not a lucky log line — is what this check reads.",
              "whyItMatters": "If the Audit Shipper stops, audit evidence stops reaching the immutable audit database. If it runs twice, rows can be written twice or out of order. Both weaken the audit chain that regulators and incident reviews depend on. A worker whose `failures` counter grows is an early warning that its database or transport is unhealthy, even while the UI still looks fine.",
              "keyTerms": [
                {
                  "term": "Worker",
                  "meaning": "A loop inside `core-rs` that wakes on an interval, claims work from PostgreSQL or an in-memory queue, and records the result. It is not a cron job and it is not a separate service."
                },
                {
                  "term": "Singleton worker",
                  "meaning": "A worker that may tick in only one core process at a time across the cluster. The winner holds a PostgreSQL advisory lock; every other node skips the tick and retries later."
                },
                {
                  "term": "Audit Shipper",
                  "meaning": "`AuditShipperWorker`: it claims rows from `audit_outbox`, appends them in order to the dedicated audit database (where the hash chain is computed), then marks them shipped. It is registered only when a dedicated audit database is configured."
                },
                {
                  "term": "`/health.workers`",
                  "meaning": "The array returned by `core-rs` at `GET /health` describing every worker in that process: `running`, `leader` (owns the singleton lock), `singleton`, `ticks`, `failures`, `last_error`, `last_success_at` and more. It is refreshed about once per second."
                }
              ],
              "readingTheOutput": [
                "`AuditShipperWorker: running=true` — the worker loop is registered and ticking.",
                "`leader=true` on `AuditShipperWorker` — this core process owns the cluster-wide advisory lock and is the node shipping audit rows.",
                "`singleton=true` on `AuditShipperWorker` — one-per-cluster is the intended design, not an error. For non-singleton workers such as `OutboxRelayWorker`, the `leader` field is informational and does not mean they hold an advisory lock.",
                "`failures=0` and `last_error=null` — no tick has failed since this process started.",
                "A journal line `AuditShipperWorker: shipped audit rows` means a batch was just delivered. No such line on an idle stack is normal: the worker polls and finds nothing to ship.",
                "Any line matching `worker tick failed` or `leader election failed` is a real problem, even if the process is still running."
              ],
              "ifItFails": [
                "`AuditShipperWorker` missing while `AUDIT_DATABASE_URL` is configured — read the boot log; the worker is registered only when a dedicated audit database is present and `WORKER_DISABLED` does not exclude it.",
                "`AuditShipperWorker` missing and no dedicated audit database is intended in this environment — that is by design; record the finding and skip the worker assertion rather than logging a defect.",
                "`running=false` — the worker was disabled (`WORKER_DISABLED`), paused through worker controls, or crashed at startup; check the core unit and its boot log.",
                "`leader=false` on every core node — no node holds the advisory lock: check PostgreSQL connectivity and the leader-election endpoint.",
                "`failures` increasing or `last_error` set — read the error, then check the audit database pool, TLS material and disk space.",
                "Copy the exact worker line and the failure log lines into the step notes before logging a defect."
              ]
            }
          }
        ],
        "apis": [
          "GET /v1/admin/system/jobs-outbox/summary",
          "GET /v1/admin/system/outbox",
          "GET /v1/admin/system/audit-outbox",
          "GET /v1/admin/system/jobs",
          "POST /v1/admin/system/jobs/:id/requeue",
          "GET /v1/admin/system/notifications",
          "POST /v1/admin/system/notifications/:id/retry"
        ],
        "workers": [
          "OutboxNotificationWorker",
          "OutboxRelayWorker",
          "AuditShipperWorker",
          "BackgroundJobWorker",
          "LedgerCheckpointWorker",
          "LedgerShardScalerWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "pg-reset-jobs-inquiries",
          "pg-reset-webhooks-notifs"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "All jobs, outbox, audit-outbox, and notification operational endpoints are served by `core-rs`; `AuditShipperWorker` runs as a cluster singleton via advisory lease, and workers use adaptive backoff delays when queues are idle.",
          "deviationIds": [
            "DEV-036",
            "DEV-092"
          ]
        }
      }
    ]
  },
  {
    "id": "act-03",
    "number": 3,
    "title": "Entering the Parallel Sandbox Plane & 20-Protocol Fake Payment Rails Lab",
    "subtitle": "Physically isolated Sandbox plane with two explicit provider sources (Emulated Fake Rails and Official sandbox), Admin Sandbox Control, embedded Fake Rails Control Center, standalone 20-protocol Tester Portal, and the 35-route Admin Sandbox Mirror",
    "chapterTag": "Act 3 · Parallel Sandbox & Fake Rails",
    "storyPrologue": "Before configuring a single payment rail or letting Al-Noor Tech touch Libyan Dinars, Youssef and Nadia explore the gateway's safest engineering superpower: the physically isolated Sandbox Execution Plane (`{{coreSandbox}}`) and its built-in 20-protocol Fake Payment Rails bank emulator (`{{fakeRailsFront}}` / API `{{fakeRailsApi}}`). Instead of waiting on real bank test servers, Fake Rails emulates 20 Libyan and international payment protocols with 5 deterministic test payer personas, clearing pools, webhooks, and chaos controls — while strict provider-policy rules keep production Live on official production providers only. In this act they prove Sandbox resets never touch Live Postgres, take command of Fake Rails from both the Admin Control Center and the standalone Tester Portal, and step inside the amber-bannered 35-route Admin Sandbox Mirror.",
    "storyEpilogue": "The parallel Sandbox universe is proven airtight: Sandbox resets never touch Live PostgreSQL, Admin Edge fails closed with `503 SANDBOX_NODE_UNAVAILABLE` if Sandbox goes offline, Emulated Fake Rails and Official sandbox provider classes are cleanly separated, all 20 emulated provider contracts behave realistically across 5 payer personas and chaos presets, and all 35 mirrored admin routes reuse full route validation inside Sandbox with a one-click return to Live. Now that the practice universe is open and understood, Youssef is ready to master the four-layer payment catalog in Act 4.",
    "personas": [
      "Youssef El-Kikly (Gateway Admin — Sandbox & Rails Architect)",
      "Nadia Al-Werfalli (Operations Lead — Fake Rails Operator)",
      "Salma Ben-Ali (Security Admin — Policy Auditor)"
    ],
    "estimatedMinutes": 65,
    "steps": [
      {
        "id": "act03-s01",
        "actId": "act-03",
        "sceneTitle": "Scene 3.1 · Parallel Sandbox Execution Plane & Control Center",
        "title": "Admin Sandbox Control, Demo Seeding, Reset Guards & Fail-Closed Isolation",
        "narrative": "Youssef opens `/sandbox/overview` and `/sandbox/merchants` to prove Sandbox is not a simple `is_test` flag — it is a completely separate Core process (`{{coreSandbox}}`) connected to a separate PostgreSQL 18 database, supporting both Emulated Fake Rails and Official sandbox provider integrations. He checks provider readiness badges, seeds demo fixtures and transaction history (labelled synthetic), verifies strict typed confirmation phrases on single-merchant reset (`RESET`) and global reset (`RESET SANDBOX`), checks the testing-server attestation policy, and confirms that Live data remains 100% untouched.",
        "portal": "admin-front",
        "routePath": "/sandbox/overview",
        "persona": "Youssef El-Kikly (Gateway Admin)",
        "requiredAuthorities": [
          "sandbox:read",
          "sandbox:write"
        ],
        "estimatedMinutes": 15,
        "beforeYouStart": [
          "Sign into the Admin Portal (`{{adminFront}}`) with your environment's Admin (Maker) account.",
          "Open **Sandbox -> Overview** (`{{adminFront}}/sandbox/overview`).",
          "Open Live Dashboard (`{{adminFront}}/dashboard`) in a second tab and note its current KPI totals so you can prove Sandbox seeding/resetting never changes Live numbers."
        ],
        "glossary": [
          {
            "term": "Physical Sandbox Plane",
            "meaning": "A dedicated Sandbox Core server (`{{coreSandbox}}`) running against its own PostgreSQL 18 database with `EXECUTION_PLANE=SANDBOX`. Live and Sandbox share zero database tables."
          },
          {
            "term": "Fail-Closed Sandbox Routing (`503 SANDBOX_NODE_UNAVAILABLE`)",
            "meaning": "If the Sandbox server goes offline, Admin Edge returns HTTP 503 `SANDBOX_NODE_UNAVAILABLE` — it NEVER silently falls back to the Live server."
          },
          {
            "term": "Two Sandbox Provider Sources",
            "meaning": "The Sandbox plane supports Emulated · Fake Rails (`EMULATED_FAKE_RAILS`/`EMULATOR`) and Official sandbox (`OFFICIAL_PROVIDER`/`SANDBOX`). Production Live allows only `OFFICIAL_PROVIDER`/`PRODUCTION`; an attested non-production testing server (`TESTING_SERVER=true` plus a signed Ed25519 attestation) is the only exception that can integrate the emulator on Live."
          },
          {
            "term": "Confirmation Phrase Guard",
            "meaning": "Destructive resets require typing an exact uppercase phrase (`RESET` for one merchant, `RESET SANDBOX` for the whole sandbox) to prevent accidental clicks."
          }
        ],
        "learning": {
          "whyItExists": "Storing test payments inside the same database as live customer money risks corrupted accounting ledgers, polluted AML screening logs, and accidental test payouts. A physically isolated Sandbox database lets engineers seed and wipe test data freely while Live stays mathematically untouched.",
          "underTheHood": "Admin Edge (`{{adminApi}}`) proxies `/v1/admin/sandbox/*` exclusively to Core Sandbox (`{{coreSandbox}}`) over mutual TLS. PostgreSQL plane-guard and provider-policy triggers (schema version 52) ensure every table rejects mismatched execution-plane writes and illegal provider classes; routes, attempts and wire logs snapshot the provider source/environment. Single-merchant reset requires exact phrase `RESET`, and global reset requires exact phrase `RESET SANDBOX`. Logical backups exclude Sandbox/Fake Rails targets; a shared physical cluster backup may include Sandbox, so treat Sandbox and Fake Rails as rebuildable data.",
          "keyInvariants": [
            "Seeding or wiping Sandbox never alters a single row in Live PostgreSQL.",
            "If Core Sandbox (`{{coreSandbox}}`) is unreachable, Admin Edge fails closed with HTTP `503 SANDBOX_NODE_UNAVAILABLE` and never falls back to Live (`{{coreLive}}`).",
            "Merchant reset strictly requires `RESET`; global reset strictly requires `RESET SANDBOX`.",
            "Database plane triggers enforce `EXECUTION_PLANE=SANDBOX` at the SQL layer and reject provider classes forbidden in the Sandbox plane.",
            "Seeded history is synthetic and labelled; it is not proof of a provider test payment. Resets delete Sandbox rows only; logical backup targets do not include Sandbox or Fake Rails."
          ],
          "guideRefs": [
            "book-1-chapter-1.2",
            "book-3-chapter-3.1"
          ],
          "academyRefs": [
            "GATEWAY_ADMIN",
            "OPERATOR"
          ],
          "watchOutFor": [
            "After testing **Global Sandbox Reset** in check 5, remember to click **Seed demo** again (or run `sbx-seed-demo` in Data Lab) so Scene 3.4's Sandbox Mirror has rich data to display!"
          ]
        },
        "checks": [
          {
            "id": "act03-s01-c1",
            "kind": "API",
            "label": "Sandbox Overview node health & plane telemetry",
            "detail": "Verify `/sandbox/overview` loads Sandbox node health, merchant counts, wallet balances, and navigation shortcuts.",
            "howTo": [
              "Open `{{adminFront}}/sandbox/overview`.",
              "Inspect the Sandbox status cards and **Provider readiness** badges (Emulated · Fake Rails and Official sandbox) and confirm in DevTools -> **Network** that `GET /v1/admin/sandbox/overview` returns HTTP 200 with `SANDBOX` plane telemetry."
            ],
            "expectedOutcome": "Sandbox Overview renders healthy `SANDBOX` plane metrics, both provider-source badges, synthetic-history labelling, and working shortcuts to Sandbox Merchants, Fake Rails, and Sandbox Mirror."
          },
          {
            "id": "act03-s01-c2",
            "kind": "ROUTE",
            "label": "Sandbox Merchants list & merchant detail page",
            "detail": "Browse Sandbox-only merchants on `/sandbox/merchants` and drill into one merchant's detail screen.",
            "howTo": [
              "Click **Sandbox Merchants** (or navigate to `{{adminFront}}/sandbox/merchants`).",
              "Click any seeded sandbox merchant row to open `/sandbox/merchants/:id`.",
              "Verify its sandbox API keys, applications, wallets, and Seed/Reset action buttons display cleanly."
            ],
            "expectedOutcome": "`GET /v1/admin/sandbox/merchants` and `/merchants/:id` load Sandbox-scoped merchant records with dedicated seeding and reset controls."
          },
          {
            "id": "act03-s01-c3",
            "kind": "UI_BUTTON",
            "label": "Seed demo & Seed history without changing Live Dashboard",
            "detail": "Generate synthetic demo records and historical transactions in Sandbox and prove Live Dashboard totals stay identical.",
            "howTo": [
              "On `/sandbox/merchants/:id`, click **Seed demo** and wait for confirmation.",
              "Next, click **Seed history** and watch Sandbox transactions, links, and wallet balances populate.",
              "Switch to your Live Dashboard tab (`{{adminFront}}/dashboard`), refresh it, and compare its totals against the numbers you noted before starting."
            ],
            "expectedOutcome": "Sandbox populates realistic demo transactions and wallet activity while Live Dashboard counters remain 100% unchanged."
          },
          {
            "id": "act03-s01-c4",
            "kind": "DIALOG",
            "label": "Single-merchant reset confirmation phrase (`RESET`)",
            "detail": "Verify the merchant reset dialog blocks wrong text and resets only that single merchant once exact `RESET` is typed.",
            "howTo": [
              "On `/sandbox/merchants/:id`, click **Reset merchant**.",
              "Type lowercase `reset` or `CLEAR` first — verify the confirm button stays disabled.",
              "Now type exact uppercase `RESET`, click confirm, and verify that merchant's sandbox transactions reset cleanly."
            ],
            "expectedOutcome": "Wrong phrases are blocked; typing exact `RESET` runs `POST /v1/admin/sandbox/reset` and wipes only that merchant's sandbox activity."
          },
          {
            "id": "act03-s01-c5",
            "kind": "DIALOG",
            "label": "Global Sandbox Reset confirmation phrase (`RESET SANDBOX`) & re-seed",
            "detail": "Verify Global Reset requires exact `RESET SANDBOX`, wipes Sandbox cleanly without touching Live, and then re-seed demo data.",
            "howTo": [
              "Return to `{{adminFront}}/sandbox/overview` and click **Global Reset**.",
              "Verify typing `RESET` alone leaves confirmation blocked; then type exact `RESET SANDBOX` and confirm.",
              "Refresh your Live Dashboard tab to confirm Live data is untouched.",
              "Open `/sandbox/merchants` and click **Seed demo** (or run `sbx-seed-demo` in Data Lab) so Sandbox is populated again for upcoming scenes."
            ],
            "expectedOutcome": "Global Reset clears and re-initializes the Sandbox database only after exact `RESET SANDBOX`, Live remains untouched, and re-seeding restores fresh demo fixtures."
          },
          {
            "id": "act03-s01-c6",
            "kind": "INVARIANT",
            "label": "Core Sandbox mutual TLS health & fail-closed isolation check",
            "detail": "Confirm Core Sandbox (`{{coreSandbox}}`) reports `SANDBOX` independently from Core Live (`{{coreLive}}`), and verify the fail-closed `503 SANDBOX_NODE_UNAVAILABLE` contract.",
            "howTo": [
              "Via SSH on `{{serverHost}}`, run the mutual TLS command below — it auto-discovers the Admin Edge certificate and `SANDBOX_CORE_BACK_URL` directly from `systemd` and confirms Core Sandbox explicitly identifies itself as `SANDBOX`.",
              "Verify that `SANDBOX_CORE_BACK_URL` points exclusively to the Sandbox Core upstream (`{{coreSandbox}}`), never to `{{coreLive}}` (optional advanced drill in a non-shared test window: stopping the `pg-core-sandbox*` systemd unit causes Admin Edge to return HTTP 503 `SANDBOX_NODE_UNAVAILABLE` rather than falling back to Live — restart it immediately with `sudo systemctl start <unit>`)."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-admin-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-client-cert://p' | tail -n1)\nKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nSBX_URL=$(sudo grep -h '^SANDBOX_CORE_BACK_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\necho \"=== SANDBOX_CORE_BACK_URL: ${SBX_URL:-{{coreSandbox}}} ===\"\nsudo curl -sf --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${SBX_URL:-{{coreSandbox}}}/health\" && echo \"\"",
            "expectedOutcome": "Core Sandbox reports `SANDBOX` at `{{coreSandbox}}`, and Admin Edge never routes Sandbox requests to Live (`{{coreLive}}`), failing closed with `503 SANDBOX_NODE_UNAVAILABLE` if Sandbox is offline."
          },
          {
            "id": "act03-s01-c7",
            "kind": "PARITY",
            "label": "Verify Sandbox Control API contracts against Core Sandbox (`{{coreSandbox}}`)",
            "detail": "Inspect network responses for Sandbox overview, merchant listing, seeding, and reset to confirm clean JSON contracts.",
            "howTo": [
              "In browser DevTools -> **Network**, review your recent `/v1/admin/sandbox/overview`, `/v1/admin/sandbox/merchants`, `/seed`, and `/reset` responses.",
              "Confirm every response returned clean JSON from Core Sandbox (`{{coreSandbox}}`) with zero unexpected 500s."
            ],
            "expectedOutcome": "All Sandbox Control endpoints return documented HTTP 200 JSON responses served by Core Sandbox (`{{coreSandbox}}`)."
          },
          {
            "id": "act03-s01-c8",
            "kind": "INVARIANT",
            "label": "Verify provider policy matrix, two provider sources & testing-server attestation boundary",
            "detail": "Prove Sandbox offers both Emulated Fake Rails and Official sandbox classes while production Live refuses forbidden classes and production refuses the testing-server designation.",
            "howTo": [
              "In browser DevTools -> **Network** call `GET /v1/admin/gateways?providerSource=EMULATED_FAKE_RAILS&providerEnvironment=EMULATOR` and `GET /v1/admin/gateways?providerSource=OFFICIAL_PROVIDER&providerEnvironment=SANDBOX`; confirm provider badges and filters work and classification is explicit (never inferred from a URL or code).",
              "As Maker on Live, try creating a gateway with `providerSource: EMULATED_FAKE_RAILS` and `providerEnvironment: EMULATOR` (or an illegal pair such as OFFICIAL_PROVIDER/EMULATOR): the API must reject it with `PROVIDER_POLICY_VIOLATION` (or the matching validation error) and write no row.",
              "Via SSH on `{{serverHost}}`, inspect the core and Fake Rails systemd environments: Sandbox core receives scoped Fake Rails settings while production Live core does not; confirm `DEPLOYMENT_ENV`/`TESTING_SERVER` and, on a testing server in development/test only, that `TESTING_SERVER_ATTESTATION` and `TESTING_SERVER_ATTESTATION_PUBKEY` are present. Production must have `TESTING_SERVER=false` (`TESTING_SERVER_PRODUCTION_FORBIDDEN` otherwise)."
            ],
            "command": "for prefix in pg-core-back pg-core-sandbox; do\n  UNIT=$(systemctl list-units --type=service --state=running \"${prefix}*\" --no-legend | awk '{print $1; exit}')\n  ENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\n  echo \"=== $UNIT ===\" && sudo grep -E '^(DEPLOYMENT_ENV|TESTING_SERVER|EXECUTION_PLANE|FAKE_RAILS_ENABLED)=' \"$ENV_FILE\" || true\ndone",
            "expectedOutcome": "Both provider sources are visible in Sandbox, illegal or plane-forbidden classes are refused server-side with `PROVIDER_POLICY_VIOLATION`, and the testing-server designation/attestation is confined to non-production deployments; production Live never receives Fake Rails credentials."
          }
        ],
        "apis": [
          "GET /v1/admin/sandbox/overview",
          "POST /v1/admin/sandbox/global-reset",
          "GET /v1/admin/sandbox/merchants",
          "GET /v1/admin/sandbox/merchants/:id",
          "POST /v1/admin/sandbox/merchants/:id/seed",
          "POST /v1/admin/sandbox/merchants/:id/seed-history",
          "POST /v1/admin/sandbox/reset"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "sbx-seed-demo",
          "sbx-seed-history",
          "sbx-reset-merchant",
          "sbx-reset-global",
          "pg-reset-full-sandbox-db"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Sandbox overview, merchant seeding, confirmation-phrase reset guards, and physical execution-plane isolation are served natively by Core Sandbox (`core-rs` at `{{coreSandbox}}`)."
        }
      },
      {
        "id": "act03-s02",
        "actId": "act-03",
        "sceneTitle": "Scene 3.2 · Admin Fake Rails Control Center (5 Tabs)",
        "title": "Control Fake Bank Wallets, Clearing Pools, Chaos Faults, Txns & Webhooks",
        "narrative": "Still inside the Admin Portal, Youssef opens `/sandbox/fake-rails` — the embedded control deck for the Emulated · Fake Rails provider source (20 simulated bank and mobile-wallet rails; an Official sandbox integration is configured as a normal provider and is not controlled here). Across all 5 tabs, he tops up and drains test payer accounts, generates synthetic bank statements and settles clearing pools, injects latency and failure chaos rules (then resets them cleanly), manually approves/rejects pending bank transactions, and fires or replays signed webhooks.",
        "portal": "admin-front",
        "routePath": "/sandbox/fake-rails",
        "persona": "Youssef El-Kikly (Gateway Admin)",
        "requiredAuthorities": [
          "sandbox:read",
          "sandbox:write"
        ],
        "estimatedMinutes": 18,
        "beforeYouStart": [
          "Sign into the Admin Portal (`{{adminFront}}`) with your environment's Admin (Maker) account.",
          "Open **Sandbox -> Fake Rails** (`{{adminFront}}/sandbox/fake-rails`).",
          "Confirm Fake Rails API (`{{fakeRailsApi}}`) is reachable (you can verify with **Probe Live Stack** on the UAT Studio Dashboard)."
        ],
        "glossary": [
          {
            "term": "Fake Payment Rails (`fake-rails-rs`)",
            "meaning": "A realistic bank simulator emulating 20 Libyan and card payment rails (Moamalat, Sadad, Edfali, MobiCash, Tadawul, LyPay, etc.) with virtual payer wallets, statements, chaos toggles, and webhooks."
          },
          {
            "term": "Clearing Pool & Settlement Statement",
            "meaning": "Money collected by a simulated bank on behalf of the gateway before the bank generates a periodic statement (CSV/JSON/XLSX) and settles the funds."
          },
          {
            "term": "Chaos Injection",
            "meaning": "Deliberately configuring a simulated bank rail to add latency, fail a percentage of calls, or reset TCP sockets so engineers can test circuit breakers and retry handling on demand."
          }
        ],
        "learning": {
          "whyItExists": "Waiting for real Libyan banks to trigger edge cases like insufficient funds, 8-second timeouts, or duplicate webhooks would make reliable QA impossible. Embedding the Fake Rails Control Center directly inside the Admin Portal lets engineers reproduce any bank behavior on demand.",
          "underTheHood": "Admin Edge proxies `/v1/admin/sandbox/fake-rails/*` to `fake-rails-rs` (`{{fakeRailsApi}}`). Each emulated rail maintains decimal payer balances, per-rail clearing pools, programmable chaos rules, transaction state machines, and a webhook delivery log, namespaced by execution plane and merchant. Provider contracts and generated manuals live under `provider-contracts/<provider>/v1/` and `docs/providers/<provider>/v1/`; the standalone service enforces provider-auth and control credentials in production while full legacy-route provider auth/idempotency hardening continues.",
          "keyInvariants": [
            "All simulated payer balances and clearing totals use exact Decimal math.",
            "Chaos settings apply per rail so faulting `sadad` never breaks unrelated `moamalat` tests unless a global preset is selected.",
            "Resetting accounts restores the exact 5 standard test personas per rail cleanly.",
            "Firing, replaying, or disputing a webhook records full HTTP status, latency, and signature headers in the Webhooks tab."
          ],
          "guideRefs": [
            "book-5-chapter-5.1",
            "book-7-chapter-7.1"
          ],
          "academyRefs": [
            "GATEWAY_ADMIN",
            "OPERATOR"
          ],
          "watchOutFor": [
            "IMPORTANT: Reset Chaos presets back to **Healthy / Normal** at the end of check 3! Leaving fault injection turned on will cause random failures in later Checkout and Reconciliation acts."
          ]
        },
        "checks": [
          {
            "id": "act03-s02-c1",
            "kind": "UI_BUTTON",
            "label": "Accounts tab — Top up, Drain, Restore, Create, Inspect & Reset",
            "detail": "Exercise every account management button on the Fake Rails Accounts tab using seeded test payer `0910000001`.",
            "howTo": [
              "On `{{adminFront}}/sandbox/fake-rails`, open the **Accounts** tab and locate a seeded payer account (such as funded wallet `0910000001`).",
              "Click **+1,000 LYD** and verify the balance increases cleanly; click **Drain** to zero it out; click **Restore** to bring the balance back.",
              "Click **Inspect** on that account to view its drawer (status, daily limit usage, and recent hits).",
              "Click **Create** to add a custom test payer (for example `0910099999`), then click **Reset** to verify default seeded accounts restore cleanly."
            ],
            "expectedOutcome": "Every balance mutation updates accurately in Decimal LYD, Inspect opens cleanly, custom creation works, and Reset restores the seeded test accounts."
          },
          {
            "id": "act03-s02-c2",
            "kind": "UI_BUTTON",
            "label": "Clearing tab — Pools, Generate Statement & Settle",
            "detail": "Inspect per-rail clearing pools, generate a bank settlement statement, and settle unsettled funds.",
            "howTo": [
              "Switch to the **Clearing** tab on `{{adminFront}}/sandbox/fake-rails`.",
              "Inspect the per-rail clearing pool balances.",
              "Click **Generate Statement** on a rail and confirm downloadable CSV/XLSX/JSON statement output.",
              "Click **Settle** on a rail with unsettled funds (or test the Settle control) and verify the pool status/balance updates."
            ],
            "expectedOutcome": "Statements generate cleanly with downloadable artifacts, and **Settle** updates clearing pool balances accurately."
          },
          {
            "id": "act03-s02-c3",
            "kind": "DIALOG",
            "label": "Chaos tab — Failure %, latency, auto-approve & presets (then reset Healthy)",
            "detail": "Configure per-rail chaos rules and apply a chaos preset, then cleanly reset back to Healthy.",
            "howTo": [
              "Switch to the **Chaos** tab on `{{adminFront}}/sandbox/fake-rails`.",
              "Open the scenario editor for one rail (such as `sadad`), adjust failure % (e.g. `25`), latency ms (e.g. `500`), and toggle auto-approve, then save.",
              "Apply a named Chaos preset (such as Partial Degradation or Timeout Storm) and verify the matrix updates.",
              "Click the **Healthy / Reset** preset right afterward so zero leftover faults remain active."
            ],
            "expectedOutcome": "Per-rail chaos settings and presets persist immediately in the Chaos matrix and reset cleanly back to Healthy."
          },
          {
            "id": "act03-s02-c4",
            "kind": "UI_BUTTON",
            "label": "Transactions tab — Inspect, Approve & Reject",
            "detail": "Inspect simulated bank transactions and test manual Approve and Reject controls on pending transactions.",
            "howTo": [
              "Switch to the **Transactions** tab on `{{adminFront}}/sandbox/fake-rails`.",
              "Click **Inspect** on a transaction to view its full protocol payload and state timeline.",
              "If a pending transaction is listed (or after initiating a push/pending test payment), test **Approve** on one pending transaction and **Reject** on another."
            ],
            "expectedOutcome": "Inspect displays full protocol details, and Approve/Reject transitions the simulated transaction state and enqueues its outbound webhook."
          },
          {
            "id": "act03-s02-c5",
            "kind": "UI_BUTTON",
            "label": "Webhooks tab — Fire, Replay & Dispute callbacks",
            "detail": "Trigger manual webhook delivery, replay an existing callback, and fire a simulated dispute webhook.",
            "howTo": [
              "Switch to the **Webhooks** tab on `{{adminFront}}/sandbox/fake-rails`.",
              "Click **Fire** to send a callback for a transaction, then click **Replay** on an existing delivery row.",
              "Trigger a simulated **Dispute** webhook and inspect the newly appended rows in the delivery log."
            ],
            "expectedOutcome": "Each action appends a delivery attempt showing destination URL, HTTP status code, latency, and signature headers."
          },
          {
            "id": "act03-s02-c6",
            "kind": "PARITY",
            "label": "Verify Fake Rails API health (`{{fakeRailsApi}}`)",
            "detail": "Confirm `fake-rails-rs` responds directly at `{{fakeRailsApi}}` and powers all 5 Admin Fake Rails tabs cleanly.",
            "howTo": [
              "Run the command below to check the direct health endpoint at `{{fakeRailsApi}}/health`.",
              "Confirm in browser DevTools -> **Network** that all 5 tabs on `/sandbox/fake-rails` loaded with HTTP 200."
            ],
            "command": "curl -ksf \"{{fakeRailsApi}}/health\" && echo \"\"",
            "expectedOutcome": "`fake-rails-rs` responds with HTTP 200 at `{{fakeRailsApi}}/health`, and all 5 Admin Fake Rails tabs work cleanly without errors."
          },
          {
            "id": "act03-s02-c7",
            "kind": "PARITY",
            "label": "Verify generated provider contracts, manuals and plane-isolated Fake Rails state",
            "detail": "Confirm the manifest-first provider documentation exists for every emulated provider and that Fake Rails state is namespaced by execution plane and merchant.",
            "howTo": [
              "From a repository checkout (operator workstation), run the check command below: it validates all 20 provider manifests, coverage against Fake Rails descriptors/core blueprints, and drift of `docs/providers/**` (README, authentication, endpoints, lifecycle, webhooks, errors, testing, reconciliation, examples, changelog, `openapi.json`, `asyncapi.json`).",
              "Open `docs/providers/INDEX.md` and one provider such as `docs/providers/edfali/v1/testing.md` and `openapi.json`; confirm they are generated files (never edit them by hand).",
              "Inspect Fake Rails state for a test payment: confirm the transaction/account rows carry the `SANDBOX` plane namespace and resetting one merchant's sandbox accounts cannot touch another plane's namespace. Deployed and local-launcher stacks use the dedicated Fake Rails PostgreSQL 18 database (`FAKE_RAILS_STORE=postgres`); embedded SQLite remains only for explicit single-process development/tests."
            ],
            "command": "bun scripts/provider-contracts/build.ts --check",
            "expectedOutcome": "Provider contract validation passes for all 20 families with no generated doc drift; Fake Rails state is plane- and merchant-scoped, and provider docs/OpenAPI/AsyncAPI are available under `docs/providers/`."
          }
        ],
        "apis": [
          "GET /v1/admin/sandbox/fake-rails/accounts",
          "POST /v1/admin/sandbox/fake-rails/accounts",
          "POST /v1/admin/sandbox/fake-rails/accounts/:id/topup",
          "POST /v1/admin/sandbox/fake-rails/accounts/:id/drain",
          "POST /v1/admin/sandbox/fake-rails/accounts/:id/restore",
          "POST /v1/admin/sandbox/fake-rails/accounts/reset",
          "GET /v1/admin/sandbox/fake-rails/clearing",
          "POST /v1/admin/sandbox/fake-rails/clearing/statement",
          "POST /v1/admin/sandbox/fake-rails/clearing/settle",
          "GET /v1/admin/sandbox/fake-rails/chaos",
          "PUT /v1/admin/sandbox/fake-rails/chaos/:rail",
          "GET /v1/admin/sandbox/fake-rails/transactions",
          "POST /v1/admin/sandbox/fake-rails/transactions/:id/approve",
          "POST /v1/admin/sandbox/fake-rails/transactions/:id/reject",
          "GET /v1/admin/sandbox/fake-rails/webhooks",
          "POST /v1/admin/sandbox/fake-rails/webhooks/fire",
          "POST /v1/admin/sandbox/fake-rails/webhooks/:id/replay",
          "POST /v1/admin/sandbox/fake-rails/webhooks/dispute"
        ],
        "workers": [
          "AutoApprovalScheduler",
          "holdSweeper",
          "WebhookDispatcher"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-sandbox-providers",
          "fr-reset-accounts",
          "fr-chaos-preset",
          "fr-generate-statement",
          "fr-settle-clearing"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "`fake-rails-rs` at `{{fakeRailsApi}}` serves all 5 Admin Control tabs with provider-specific webhook signing (HMAC-SHA256 for 19 families, RSA-SHA256 for evo_pay), real TCP socket resets, optional TLS/mTLS, and numeric Excel statement cells."
        }
      },
      {
        "id": "act03-s03",
        "actId": "act-03",
        "sceneTitle": "Scene 3.3 · Standalone Fake Rails Tester Portal, 20 Protocols & Personas",
        "title": "Tour the Standalone Fake Rails Tester Portal, 20 Rails & 5 Payer Personas",
        "narrative": "Youssef now opens the standalone Fake Rails Tester Portal at `{{fakeRailsFront}}` — a completely separate bank-side simulator web app that calls the `/portal-api/*` surface. He signs in with his environment's Fake Rails admin login, tours the Dashboard, Transactions, Scenarios & Chaos, Statements, and hosted bank redirect/widget screens, audits all 20 emulated provider families and their 5 built-in payer personas, checks the 3 background loops (stdout/logs keep historical names), and verifies the generated provider contracts and portal API surface. The emulator is provider source `EMULATED_FAKE_RAILS` only; an official sandbox integration uses the provider's own API.",
        "portal": "fake-rails-front",
        "routePath": "/dashboard",
        "persona": "Youssef El-Kikly (Gateway Admin / Rails Engineer)",
        "requiredAuthorities": [],
        "estimatedMinutes": 18,
        "beforeYouStart": [
          "Have your environment's Fake Rails admin login (username and password) ready.",
          "Open `{{fakeRailsFront}}/login` in your browser.",
          "Remember the quick test payer phones: `0910000001` (funded wallet) and `0919999999` (unknown payer)."
        ],
        "glossary": [
          {
            "term": "5 Seeded Payer Personas",
            "meaning": "Every simulated rail automatically includes 5 test customers so you can reproduce every outcome on demand: High-Balance (50,000 LYD), Standard (1,500 LYD), Low Balance (5 LYD), Near Daily Limit (45/50 LYD), and Frozen."
          },
          {
            "term": "Hosted Redirect & Widget Frame Emulators",
            "meaning": "Fake bank web pages (`/hosted/redirect/:sessionId` and `/hosted/widget-frame`) that mimic a bank's 3DS/OTP redirect screen or embedded card iframe during checkout."
          },
          {
            "term": "Fake Rails Background Loops",
            "meaning": "Three automatic timers inside `fake-rails-rs`: `AutoApprovalScheduler` (auto-approves push/QR payments after a delay), `holdSweeper` (expires stale holds), and `WebhookDispatcher` (delivers signed webhooks with retries)."
          }
        ],
        "learning": {
          "whyItExists": "When debugging low-level bank handshakes — redirect callbacks, embedded iframes, auto-approval delays, or CSV/XLSX bank statement formats — engineers need a bank-side cockpit separate from the payment gateway's own Admin Portal.",
          "underTheHood": "`fake-rails-front` (`{{fakeRailsFront}}`) communicates directly with `fake-rails-rs` (`{{fakeRailsApi}}`). It emulates 20 realistic protocols (including `moamalat`, `sadad`, `edfali`, `mobicash`, `tadawul`, `ly_pay`/`cbl_lypay`, `onepay`, `tlync`, `mypay`, `dpay`, `mpgs`, `evopay`/`evo_pay`, `neompay`, and more) with 5 customer personas per rail and 3 internal background timers.",
          "keyInvariants": [
            "Every rail exposes all 5 canonical payer personas so success, insufficient funds, daily-limit exceeded, and frozen-account declines are repeatable anytime.",
            "Hosted bank redirect and embedded widget routes simulate realistic Approve/Decline/Cancel payer interactions.",
            "All three internal loops (`AutoApprovalScheduler`, `holdSweeper`, `WebhookDispatcher`) run on schedule and record delivery outcomes."
          ],
          "guideRefs": [
            "book-4-chapter-4.1",
            "book-5-chapter-5.1"
          ],
          "academyRefs": [
            "GATEWAY_ADMIN"
          ],
          "watchOutFor": [
            "Framework freeze: the Fake Rails portal talks to `/portal-api/*` (login, transactions summary/stream-ticket, scenarios, statements, hosted session/action) while the privileged service-to-service control plane lives under `/control/*`. Always use these current `/portal-api/*` prefixes for portal calls.",
            "Provider contracts are manifest-first: `provider-contracts/<provider>/v1/manifest.json` generates `docs/providers/<provider>/v1/` (`openapi.json` + `asyncapi.json` + manuals). Fake Rails runs in every deployment but is isolated to the Sandbox plane; provider-auth/credential/idempotency work continues on legacy `/rails/*` routes.",
            "Make sure `openssl` is installed if testing RSA-SHA256 webhook signing for `evo_pay` in check 7; the other 19 provider families sign webhooks with HMAC-SHA256."
          ]
        },
        "checks": [
          {
            "id": "act03-s03-c1",
            "kind": "ROUTE",
            "label": "Sign into Standalone Fake Rails Tester Portal (`{{fakeRailsFront}}`)",
            "detail": "Authenticate on `{{fakeRailsFront}}/login` with your environment's Fake Rails admin login and inspect the simulator Dashboard.",
            "howTo": [
              "Open `{{fakeRailsFront}}/login`.",
              "Sign in with your environment's Fake Rails admin login credentials.",
              "Inspect `/dashboard` to verify protocol summary cards and background loop indicators load cleanly."
            ],
            "expectedOutcome": "Login succeeds cleanly and `/dashboard` displays KPI cards across all 20 emulated rails with zero browser console errors."
          },
          {
            "id": "act03-s03-c2",
            "kind": "INVARIANT",
            "label": "Verify all 20 emulated protocols & 5 seeded payer personas per rail",
            "detail": "Confirm all 20 protocol descriptors are listed and that each rail ships with the 5 deterministic payer personas.",
            "howTo": [
              "On `{{fakeRailsFront}}/dashboard`, count or browse the 20 emulated rails (including Moamalat, Sadad, Edfali, MobiCash, Tadawul, LyPay, OnePay, etc.).",
              "Inspect a rail's accounts (such as `sadad` or `edfali`) and verify all 5 personas exist: High-Balance (50,000 LYD), Standard (1,500 LYD), Low Balance (5 LYD), Near Daily Limit (45/50 LYD), and Frozen."
            ],
            "expectedOutcome": "All 20 rails appear with the exact 5 payer personas (including funded test phone `0910000001`), ready for deterministic approval and decline testing."
          },
          {
            "id": "act03-s03-c3",
            "kind": "ROUTE",
            "label": "Transactions, Scenarios & Chaos & Statements screens on `{{fakeRailsFront}}`",
            "detail": "Walk through `/transactions`, `/scenarios`, and `/statements`, and download statements in CSV, JSON, and Excel formats.",
            "howTo": [
              "Click **Transactions** (`{{fakeRailsFront}}/transactions`) and filter by rail or status.",
              "Click **Scenarios & Chaos** (`{{fakeRailsFront}}/scenarios`), toggle a rule briefly, and turn it back off.",
              "Click **Statements** (`{{fakeRailsFront}}/statements`), generate/download a statement in CSV, JSON, and XLSX formats, and confirm their totals match."
            ],
            "expectedOutcome": "All three screens load cleanly with zero console errors, and CSV, JSON, and XLSX statement downloads contain matching totals."
          },
          {
            "id": "act03-s03-c4",
            "kind": "ROUTE",
            "label": "Hosted bank redirect & embedded widget emulator screens",
            "detail": "Verify the bank-hosted redirect page (`/hosted/redirect/:sessionId`) and embedded widget iframe (`/hosted/widget-frame`) render interactive payer controls.",
            "howTo": [
              "From the Fake Rails Tester Portal (or by starting a sandbox redirect/widget test session), open a simulated redirect URL `{{fakeRailsFront}}/hosted/redirect/:sessionId`.",
              "Verify the simulated bank screen offers **Approve**, **Decline**, and **Cancel** buttons.",
              "Open `{{fakeRailsFront}}/hosted/widget-frame` (or trigger a widget session) and verify the card/OTP prompt renders cleanly."
            ],
            "expectedOutcome": "Both hosted payer emulator screens render cleanly and simulate Approve/Decline/Cancel flows accurately."
          },
          {
            "id": "act03-s03-c5",
            "kind": "WORKER",
            "label": "Verify 3 background loops (AutoApproval, Hold Sweeper, Webhook Dispatcher)",
            "detail": "Confirm the three automatic background timers inside `fake-rails-rs` run on schedule and update transaction and webhook states.",
            "howTo": [
              "On `/scenarios`, enable auto-approve (with a short delay) on a push/QR rail, initiate a pending test transaction, and watch `AutoApprovalScheduler` approve it automatically.",
              "Inspect the Webhooks log to confirm `WebhookDispatcher` recorded delivery and retry attempts.",
              "Via SSH on `{{serverHost}}`, inspect the `pg-fake-rails-back*` service journal using the command below to verify background loop activity (and turn auto-approve back to its default afterward if needed)."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-fake-rails-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep -Ei 'AutoApproval|holdSweeper|WebhookDispatcher|fake-rails' | tail -n 20",
            "expectedOutcome": "All three background loops fire cleanly on schedule, transitioning pending/hold states and logging webhook deliveries."
          },
          {
            "id": "act03-s03-c6",
            "kind": "ROUTE",
            "label": "Verify Fake Rails portal API paths (`/portal-api/*`) and provider contract docs",
            "detail": "Confirm the Fake Rails portal uses the current `/portal-api/*` routes, the aliases are covered by manifests instead of a known-bug entry, and generated provider manuals/OpenAPI/AsyncAPI exist.",
            "howTo": [
              "Open browser DevTools -> **Network** while signing in and browsing the Fake Rails portal: confirm the requests are `POST /portal-api/auth/login`, `GET /portal-api/transactions/summary`, `GET /portal-api/transactions`, `GET /portal-api/scenarios`, `GET /portal-api/statements` and `GET /portal-api/hosted/session/:reference` — and never an unprefixed `/portal/*` API route.",
              "Confirm the provider aliases (for example `ly_pay`/`cbl_lypay`, `evopay`/`evo_pay`) are recorded in `provider-contracts/<provider>/v1/manifest.json` (`provider.gatewayCodes`, `aliases`, `legacyPaths`) and documented under `docs/providers/INDEX.md`; the retired alias/webhook variance entry is no longer part of UAT's Known Bugs register.",
              "For the provider contract docs, run `bun scripts/provider-contracts/build.ts --check` from a repo checkout (or open `docs/providers/<provider>/v1/openapi.json` and `asyncapi.json`)."
            ],
            "expectedOutcome": "The Fake Rails portal calls only current `/portal-api/*` paths; aliases are documented in versioned manifests and generated provider docs; the retired alias/webhook variance claim is gone."
          },
          {
            "id": "act03-s03-c7",
            "kind": "PARITY",
            "label": "Verify real TCP reset, provider-specific webhook signing & numeric XLSX cells",
            "detail": "Confirm `fake-rails-rs` performs genuine TCP socket resets under `SOCKET_RESET` chaos, signs webhooks per provider manifest (RSA-SHA256 for `evo_pay`, HMAC-SHA256 for the other 19 families), and writes numeric Excel amount/fee cells.",
            "howTo": [
              "Inspect the downloaded `.xlsx` statement from check 3 in a spreadsheet viewer (or quick script) to verify amount and fee cells are stored as numbers rather than text strings.",
              "Via SSH on `{{serverHost}}` (or your workstation), verify `openssl version` is available (used for RSA-SHA256 signing) and optionally test a rail set briefly to `SOCKET_RESET` chaos mode with `curl -k` against `{{fakeRailsApi}}` to see the TCP connection reset without an HTTP response (then clear `SOCKET_RESET` immediately)."
            ],
            "command": "openssl version",
            "expectedOutcome": "`SOCKET_RESET` drops the TCP connection cleanly, `evo_pay` RSA-SHA256 signing succeeds with `openssl` and the other 19 families verify HMAC-SHA256, XLSX amount/fee cells are numeric, and CSV/JSON totals match."
          }
        ],
        "apis": [
          "POST /portal-api/auth/login (Fake Rails)",
          "GET /portal-api/transactions/summary (Fake Rails)",
          "GET /portal-api/transactions (Fake Rails)",
          "GET /portal-api/scenarios (Fake Rails)",
          "GET /portal-api/statements (Fake Rails)",
          "GET /portal-api/hosted/session/:reference (Fake Rails)",
          "GET /hosted/redirect/:sessionId (Fake Rails)",
          "GET /hosted/widget-frame (Fake Rails)"
        ],
        "workers": [
          "AutoApprovalScheduler",
          "holdSweeper",
          "WebhookDispatcher"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-sandbox-providers",
          "fr-reset-accounts",
          "fr-chaos-preset",
          "fr-generate-statement"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "`fake-rails-rs` implements all 20 emulated protocols, 5 customer personas per rail, real TCP socket reset chaos, provider-specific webhook signing (RSA-SHA256 for `evo_pay`, HMAC-SHA256 for the rest), and numeric Excel statement cells."
        }
      },
      {
        "id": "act03-s04",
        "actId": "act-03",
        "sceneTitle": "Scene 3.4 · Admin Sandbox Live Mirror (35 Mirrored Routes)",
        "title": "Navigate the Amber-Bannered Admin Sandbox Mirror & Return Cleanly to Live",
        "narrative": "To wrap up Act 3, Nadia steps inside the Admin Sandbox Live Mirror (`/sandbox/mirror/dashboard` and its 34 sibling screens: 35 mirrored routes including dashboard, detail and wizard screens). Instead of maintaining a second admin app, every operational screen is mirrored safely against Sandbox Core (`{{coreSandbox}}`) beneath an unmistakable amber warning banner at the top of the viewport. She confirms that every API call automatically routes through `/v1/admin/sandbox/mirror/*`, proves writes stay isolated to Sandbox, and clicks **Exit sandbox** to return cleanly to Live.",
        "portal": "admin-front",
        "routePath": "/sandbox/mirror/dashboard",
        "persona": "Nadia Al-Werfalli (Operations Lead) & Youssef El-Kikly (Gateway Admin)",
        "requiredAuthorities": [
          "sandbox:read",
          "stats:read"
        ],
        "estimatedMinutes": 14,
        "beforeYouStart": [
          "Sign into the Admin Portal (`{{adminFront}}`) with your environment's Admin (Maker) account.",
          "Make sure Sandbox has seeded demo data (if you ran Global Reset in Scene 3.1, verify you re-seeded via **Seed demo**).",
          "Open browser DevTools -> **Network** so you can watch API URLs automatically switch between `/v1/admin/sandbox/mirror/...` and `/v1/admin/...`."
        ],
        "glossary": [
          {
            "term": "Admin Sandbox Mirror (35 Routes)",
            "meaning": "A full mirrored version of 35 Admin Portal screens under `/sandbox/mirror/*` that lets operators inspect sandbox merchants, wallets, transactions, approvals, ledgers, gateways, and reports using the exact same UI."
          },
          {
            "term": "Amber Sandbox Banner",
            "meaning": "A persistent amber bar pinned across the top of the screen whenever you are inside `/sandbox/mirror/*` so you can never confuse test Sandbox data with Live production data."
          },
          {
            "term": "Automatic Mirror API Prefixing",
            "meaning": "While in Mirror mode, the Admin Portal's HTTP client automatically rewrites every `/v1/admin/...` API call into `/v1/admin/sandbox/mirror/...`, which Admin Edge forwards exclusively to Core Sandbox (`{{coreSandbox}}`)."
          }
        ],
        "learning": {
          "whyItExists": "Operators should never have to learn a separate second admin tool just to debug sandbox wallets, sandbox ledger entries, or sandbox operator cases. Mirroring the same 35 Admin screens beneath an unmistakable amber banner with automatic API prefixing makes Sandbox inspection effortless and safe.",
          "underTheHood": "The Admin Portal mounts 35 `/sandbox/mirror/*` routes spanning core ops (dashboard, merchants and merchant detail, wallets and wallet detail, applications, transactions, approvals, audit logs, operator cases and detail, disputes, adjustments, cashouts, reconciliation), finance (pricing, profitability, liquidity, journal entries, invariant), catalog (credential sets, gateways and detail, wizard, rails, routes), reports (catalog, studio, chrome, migration, merchant reports), and system ops (platform settings, jobs-outbox, object storage). An HTTP interceptor rewrites `v1/admin/*` requests to `v1/admin/sandbox/mirror/*`; admin-edge resolves each mirrored request through the normal admin route table (schemas, mappers, authorities) and sends the validated call to the Sandbox pool — there is no raw `/internal/*` passthrough. Clicking **Exit sandbox** clears mirror mode and routes to `/dashboard?live=1`.",
          "keyInvariants": [
            "Every `/sandbox/mirror/*` screen displays the persistent amber Sandbox banner so operators never confuse Sandbox with Live.",
            "Every domain API call inside Mirror mode carries the `/v1/admin/sandbox/mirror/` prefix — zero unprefixed Live domain calls leak out.",
            "Clicking **Exit sandbox** navigates to `/dashboard?live=1` and immediately restores plain `/v1/admin/*` Live routing without needing a hard browser refresh.",
            "All 35 mirrored routes mount cleanly without broken links or cross-plane cache bleed.",
            "Mirrored writes use the same edge schema/mapper/authority validation as Live requests and execute only against Core Sandbox.",
            "Sandbox resets/recomputations touch only Sandbox; logical backup targets exclude Sandbox and Fake Rails, while a shared physical cluster backup may include Sandbox — Sandbox and Fake Rails are rebuildable and never restored over Live."
          ],
          "guideRefs": [
            "book-1-chapter-1.2"
          ],
          "academyRefs": [
            "OPERATOR",
            "GATEWAY_ADMIN"
          ],
          "watchOutFor": [
            "Always click **Exit sandbox** at the end of check 6 so you return cleanly to Live mode before starting Act 4!"
          ]
        },
        "checks": [
          {
            "id": "act03-s04-c1",
            "kind": "ROUTE",
            "label": "Enter Sandbox Mirror & verify persistent amber banner",
            "detail": "Open `/sandbox/mirror/dashboard` and confirm the unmistakable amber Sandbox warning bar and Sandbox-scoped KPIs appear.",
            "howTo": [
              "From `{{adminFront}}/sandbox/overview`, click the button to enter **Sandbox Mirror** (or navigate directly to `{{adminFront}}/sandbox/mirror/dashboard`).",
              "Verify the bright amber Sandbox banner sits persistently at the top of the screen with an **Exit sandbox** button.",
              "Check that dashboard metrics reflect your Sandbox data rather than Live production totals."
            ],
            "expectedOutcome": "The amber Sandbox banner renders clearly across the top of the shell with an **Exit sandbox** button, and Dashboard KPIs show Sandbox-only figures."
          },
          {
            "id": "act03-s04-c2",
            "kind": "API",
            "label": "Verify automatic `/v1/admin/sandbox/mirror/*` API URL rewriting",
            "detail": "Confirm in browser DevTools that every API call inside Mirror mode automatically includes the `/v1/admin/sandbox/mirror/` prefix.",
            "howTo": [
              "Keep browser DevTools -> **Network** open and clear the request log.",
              "Navigate across `/sandbox/mirror/dashboard`, `/sandbox/mirror/merchants`, and `/sandbox/mirror/transactions`.",
              "Inspect the URL of every domain API call — verify you see `/v1/admin/sandbox/mirror/stats/overview`, `/v1/admin/sandbox/mirror/merchants`, and `/v1/admin/sandbox/mirror/transactions`."
            ],
            "expectedOutcome": "Every domain API request automatically carries the `/v1/admin/sandbox/mirror/` prefix; zero unprefixed `/v1/admin/*` domain calls fire while in Mirror mode."
          },
          {
            "id": "act03-s04-c3",
            "kind": "ROUTE",
            "label": "Core operations mirror routes (merchants, wallets, transactions, cases, approvals, audit)",
            "detail": "Spot-check the 6 primary operational screens inside Mirror mode and confirm sidebar links stay scoped inside `/sandbox/mirror/*`.",
            "howTo": [
              "Using the sidebar (or URL bar), visit `/sandbox/mirror/merchants`, `/sandbox/mirror/wallets`, `/sandbox/mirror/transactions`, `/sandbox/mirror/operator-cases`, `/sandbox/mirror/approvals`, and `/sandbox/mirror/audit-logs`.",
              "Verify the amber Sandbox banner remains visible on every screen and clicking sidebar links never accidentally drops you back onto a Live URL."
            ],
            "expectedOutcome": "All 6 operational screens load Sandbox records cleanly with persistent amber banner and Sandbox-scoped navigation."
          },
          {
            "id": "act03-s04-c4",
            "kind": "ROUTE",
            "label": "Finance, Catalog, Reports & System mirror routes (35-route coverage)",
            "detail": "Spot-check representative routes across Finance, Catalog, Reports, and System inside Mirror mode.",
            "howTo": [
              "Visit Finance mirror routes: `/sandbox/mirror/finance/invariant` and `/sandbox/mirror/finance/journal-entries`.",
              "Visit Catalog mirror routes: `/sandbox/mirror/gateways` and `/sandbox/mirror/routes`.",
              "Visit Reports and System mirror routes: `/sandbox/mirror/reports/catalog`, `/sandbox/mirror/settings/platform`, `/sandbox/mirror/system/jobs-outbox`, and `/sandbox/mirror/system/object-storage`."
            ],
            "expectedOutcome": "Every sampled route group out of the 35 registered mirror routes renders Sandbox-scoped state cleanly with zero 404 errors."
          },
          {
            "id": "act03-s04-c5",
            "kind": "INVARIANT",
            "label": "Prove writes inside Sandbox Mirror never affect Live",
            "detail": "Save a harmless setting edit inside `/sandbox/mirror/settings/platform` and prove Live `/settings/platform` stays completely unchanged.",
            "howTo": [
              "Inside Mirror mode, open `{{adminFront}}/sandbox/mirror/settings/platform` and create or edit a harmless test setting (for example `uat.mirror.only = sandbox-value`).",
              "Open Live `{{adminFront}}/settings/platform` in a separate tab (or after exiting Mirror mode) and search for `uat.mirror.only`."
            ],
            "expectedOutcome": "The edit commits cleanly inside the Sandbox database and does NOT exist on Live."
          },
          {
            "id": "act03-s04-c6",
            "kind": "UI_BUTTON",
            "label": "Click Exit sandbox -> return to `/dashboard?live=1` with Live API routing",
            "detail": "Confirm that clicking Exit sandbox immediately drops the amber banner and restores plain Live `/v1/admin/*` API requests.",
            "howTo": [
              "Clear browser DevTools -> **Network**, then click **Exit sandbox** on the amber Sandbox banner.",
              "Check the browser address bar to confirm it navigates to `{{adminFront}}/dashboard?live=1` and the amber banner disappears immediately.",
              "Inspect DevTools -> **Network** to confirm the freshly fired overview request goes to `/v1/admin/stats/overview` (no `/sandbox/mirror/` prefix)."
            ],
            "expectedOutcome": "The app returns cleanly to `/dashboard?live=1`, the amber banner disappears immediately, and subsequent API calls target Live `/v1/admin/*` endpoints with fresh Live data."
          },
          {
            "id": "act03-s04-c7",
            "kind": "PARITY",
            "label": "Verify Admin Edge mirror proxy against Core Sandbox (`{{coreSandbox}}`)",
            "detail": "Confirm mirrored dashboard, merchants, and transactions responses match their Live API schemas while serving Sandbox data from `{{coreSandbox}}`.",
            "howTo": [
              "Compare the JSON shape of `GET /v1/admin/sandbox/mirror/stats/overview` (captured during check 2) with `GET /v1/admin/stats/overview` (captured after exiting in check 6).",
              "Confirm both return identical response structures backed by their respective Core engines (`{{coreSandbox}}` vs `{{coreLive}}`)."
            ],
            "expectedOutcome": "Mirrored routes return the exact same schema as their Live counterparts while staying strictly backed by Core Sandbox (`{{coreSandbox}}`)."
          },
          {
            "id": "act03-s04-c8",
            "kind": "INVARIANT",
            "label": "Verify 35 mirror routes, normal route validation reuse, and reset/backup truth",
            "detail": "Confirm the mirror route count, that mirror requests are validated by the normal edge route table rather than a raw passthrough, and that reset/backup statements reflect real scope.",
            "howTo": [
              "Use the Admin sidebar or the router: confirm 35 `/sandbox/mirror/*` routes exist including Dashboard, Merchant detail, Wallet detail, Operator case detail, Gateway detail, Gateway wizard, Credential sets, Rails, Routes, Report Studio/Chrome/Migration/Merchant reports, Platform settings, Jobs & Outbox and Object Storage.",
              "Inside Mirror mode, submit one invalid or missing-field payload to a mirrored write (for example an invalid platform setting or malformed merchant patch): confirm the edge returns a normal `400 VALIDATION_FAILED` envelope from the same route schema/mapper used on Live (proving no raw `/internal/*` proxy bypass).",
              "Open `/v1/admin/system/backups/overview` and confirm logical backup targets cover the Live core/audit/optional Redis, not Sandbox or Fake Rails; remember that a physical base backup of a shared PostgreSQL cluster can still include the Sandbox database. Confirm the Sandbox reset in 4.1 changed only Sandbox rows and that seeded history is synthetic."
            ],
            "expectedOutcome": "All 35 mirror routes respond through normal route validation and Core Sandbox; invalid payloads are rejected at the edge; backup/reset scope is understood as Live-authoritative with Sandbox/Fake Rails rebuildable."
          }
        ],
        "apis": [
          "GET /v1/admin/sandbox/mirror/stats/overview",
          "GET /v1/admin/sandbox/mirror/merchants",
          "GET /v1/admin/sandbox/mirror/wallets",
          "GET /v1/admin/sandbox/mirror/transactions",
          "GET /v1/admin/sandbox/mirror/operator-cases",
          "GET /v1/admin/sandbox/mirror/finance/invariant/status",
          "GET /v1/admin/sandbox/mirror/gateways",
          "GET /v1/admin/sandbox/mirror/settings"
        ],
        "workers": [
          "LedgerInvariantWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "sbx-seed-demo",
          "sbx-seed-history"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "All 35 mirrored Admin routes proxy cleanly through `admin-edge` to Core Sandbox (`core-rs` at `{{coreSandbox}}`)."
        }
      }
    ]
  },
  {
    "id": "act-04",
    "number": 4,
    "title": "Building the Payment Catalog — Gateways, AI Spec Importer, Wizard, Credentials, Rails & Circuit Breakers",
    "subtitle": "Mastering all four layers of the payment catalog (Gateway -> Credential Set -> Rail -> Route): AI Spec Importer, 8-step Gateway Wizard, write-only encrypted credentials, payer collection modes, brand logos, and circuit breakers",
    "chapterTag": "Act 4 · Four-Layer Payment Catalog",
    "storyPrologue": "Now that you have seen the Sandbox Plane and the 20-protocol Fake Payment Rails emulator in Act 3, Gateway Architect Youssef El-Kikly shows how Libya's National Payment Gateway connects diverse banks and mobile wallets — Moamalat, Sadad, Edfali, MobiCash, Tadawul, LyPay, OnePay, and more — through declarative configuration instead of fragile one-off code. Together with Security Admin Salma Ben-Ali as four-eyes checker, Youssef walks through all four layers of the payment catalog (Gateway -> Credential Set -> Rail -> Route): importing a draft spec with the AI Spec Importer, walking the 8-step Gateway Wizard and 12 Go-Live Gates, locking secrets inside the write-only AES-256-GCM vault, mapping customer checkout fields and logos, and arming outcome-based circuit breakers.",
    "storyEpilogue": "All four catalog layers are verified end-to-end: gateway specs pass 4-layer static verification, the 15-scenario compliance test suite, and 12 Go-Live Gates; vault credentials stay strictly write-only with automated expiry notices; payment rails map customer fields and brand logos cleanly; and routing rules protect checkout with outcome-based circuit breakers and asymmetric maker-checker overrides. The platform is ready to welcome its first merchant — Al-Noor Tech LLC walks through the front door in Act 5.",
    "personas": [
      "Youssef El-Kikly (Gateway Admin — Maker)",
      "Salma Ben-Ali (Security Admin — Checker)",
      "Nadia Al-Werfalli (Operations Lead)"
    ],
    "estimatedMinutes": 75,
    "steps": [
      {
        "id": "act04-s01",
        "actId": "act-04",
        "sceneTitle": "Scene 4.1 · Gateway Registry, Health Telemetry & Smart AI Spec Importer",
        "title": "Gateway Registry, Health Telemetry, Rollback & AI Spec Importer",
        "narrative": "Youssef opens `/gateways` to inspect installed bank integrations with their explicit provider badges and filters (Emulated · Fake Rails, Official sandbox, Official provider live), open live health telemetry, and verify safe version rollback. He creates a test gateway with an explicit provider class allowed on the current execution plane. Then he opens `/gateways/ai-import` — the Smart AI Integration Importer — pulling the official AI prompt templates across all 8 rail kinds, testing the 4-layer spec verifier (including automatic repair prompts when a spec has mistakes), and importing a verified spec as a `DRAFT` version guarded by a confirmation card.",
        "portal": "admin-front",
        "routePath": "/gateways/ai-import",
        "persona": "Youssef El-Kikly (Gateway Admin)",
        "requiredAuthorities": [
          "gateway:read",
          "gateway:write"
        ],
        "estimatedMinutes": 18,
        "beforeYouStart": [
          "Sign into the Admin Portal (`{{adminFront}}`) with your environment's Admin (Maker) account.",
          "Confirm seeded gateways and Fake Rails fixtures are present in your deployed environment.",
          "Start at **Catalog -> Gateways** (`{{adminFront}}/gateways`), then navigate to **AI Spec Import** (`{{adminFront}}/gateways/ai-import`)."
        ],
        "glossary": [
          {
            "term": "Four-Layer Payment Catalog",
            "meaning": "The gateway separates (1) **Gateway** (how to talk to a bank's API), (2) **Credential Set** (encrypted API keys/certificates), (3) **Rail** (what payers see at checkout, logo + input fields), and (4) **Route** (rules deciding which Gateway + Credentials serve a Rail)."
          },
          {
            "term": "Provider Identity (Source + Environment)",
            "meaning": "Every gateway integration has an explicit, immutable provider class: provider source (`EMULATED_FAKE_RAILS` or `OFFICIAL_PROVIDER`) and provider environment (`EMULATOR`, `SANDBOX` or `PRODUCTION`). Only three pairs are legal: Emulated · Fake Rails, Official sandbox, and Official provider live. The deployment and execution plane decide which are allowed; invalid or forbidden combinations fail with `PROVIDER_POLICY_VIOLATION`."
          },
          {
            "term": "Gateway Version & Rollback",
            "meaning": "Every payment attempt pins the exact gateway version that started it. Rolling back switches new traffic to the previous known-good version without breaking in-flight payments."
          },
          {
            "term": "AI Spec Importer & 4-Layer Verifier",
            "meaning": "A guided workflow that gives an LLM a strict integration handbook (for 8 rail kinds), validates the returned JSON spec across 4 deterministic checks (structure, safe transform pipes, flow/crypto completeness, security rules), and creates a `DRAFT` version only."
          },
          {
            "term": "Safeguard Confirmation Card",
            "meaning": "A high-friction confirmation prompt explaining the exact impact of a sensitive action before the UI enables the submit button."
          }
        ],
        "learning": {
          "whyItExists": "Writing complex bank HTTP flows, signature formulas, and error tables by hand takes days and invites subtle bugs. The AI Spec Importer lets engineers draft specs in minutes using version-pinned prompts while enforcing strict deterministic verification and never letting a draft skip straight to Live.",
          "underTheHood": "`GET /v1/admin/gateways/ai-transcript?kind=...` serves canonical prompt transcripts for 8 rail kinds (`embedded`, `generic`, `hybrid`, `otp`, `otp_pull`, `push_approval`, `qr_display`, `redirect`). `POST /v1/admin/gateways/spec-verify` checks JSON schema, safe built-in transform pipes (no arbitrary JavaScript/eval), flow/crypto/status completeness, and secret hygiene — returning a copyable repair prompt if anything fails. `POST /v1/admin/gateways/spec-import` creates a `DRAFT` version that must still complete the Wizard and four-eyes approval.",
          "keyInvariants": [
            "Every payment attempt pins its `gateway_version_id` and snapshots its provider source/environment at start; rolling back never disrupts in-flight payments.",
            "Provider identity is explicit in the wizard and immutable once created; agents never infer the class from a gateway code, name or URL.",
            "The AI Spec Importer only creates `DRAFT` versions — drafts cannot accept traffic until they pass the simulator suite and four-eyes approval.",
            "Specs may only use the closed allow-list of built-in data transforms; arbitrary scripts or `eval` are strictly rejected.",
            "The entire AI Spec Importer runs natively inside `core-rs`."
          ],
          "guideRefs": [
            "book-3-chapter-3.1",
            "book-5-chapter-5.1",
            "book-6-chapter-6.2"
          ],
          "academyRefs": [
            "GATEWAY_ADMIN"
          ],
          "watchOutFor": [
            "Save or keep the newly imported `DRAFT` gateway version open — you will walk it through the 8-step Wizard in Scene 4.2!",
            "If you test rollback on a seeded gateway, roll it forward/back cleanly or use a test gateway with two versions so you don't disable a rail you need later."
          ]
        },
        "checks": [
          {
            "id": "act04-s01-c1",
            "kind": "ROUTE",
            "label": "Gateway Registry list & create new draft gateway",
            "detail": "Open `/gateways`, inspect active seeded gateways, and create a new test gateway shell.",
            "howTo": [
              "Navigate to **Catalog -> Gateways** (`{{adminFront}}/gateways`).",
              "Review the list of seeded gateways, checking each row's active version badge, rail kind, and health status.",
              "Click **New Gateway** (or **Create Gateway**), enter a test code like `uat_demo_bank`, bilingual names, rail kind, and choose the **Provider class** offered for the current plane (Sandbox: Emulated Fake Rails or Official sandbox; ordinary Live: Official provider live). Save."
            ],
            "expectedOutcome": "The registry lists seeded gateways with provider badges and **Provider source / Provider environment** filters; the create form requires a legal provider class for the current plane and creates your test gateway in draft state."
          },
          {
            "id": "act04-s01-c2",
            "kind": "DIALOG",
            "label": "Gateway Health telemetry drawer",
            "detail": "Open the Health telemetry drawer on an active gateway to inspect success rates, latency percentiles, and failure breakdowns.",
            "howTo": [
              "On `{{adminFront}}/gateways`, find an active seeded gateway (such as Sadad or Moamalat).",
              "Click its **Health** icon/action to slide open the Gateway Health drawer.",
              "Inspect the displayed success/error rate, latency metrics, open-breaker routes, and recent failures populated by `GET /v1/admin/gateways/:id/health`."
            ],
            "expectedOutcome": "The drawer opens cleanly and displays live telemetry from `GET /v1/admin/gateways/:id/health` without errors."
          },
          {
            "id": "act04-s01-c3",
            "kind": "API",
            "label": "Gateway version rollback to prior known-good version",
            "detail": "Verify that a gateway with multiple published versions can roll back cleanly to its previous version without mutating historical versions.",
            "howTo": [
              "On `{{adminFront}}/gateways`, open a gateway that has at least two published versions (or create and publish a second version on a test gateway).",
              "Click **Rollback** to trigger `POST /v1/admin/gateways/:id/rollback` and confirm.",
              "Inspect the active version badge and version history list to confirm the active pointer moved to the previous version while both versions remain preserved."
            ],
            "expectedOutcome": "Rollback switches the active version pointer cleanly, preserves immutable version history, and writes an audit log entry."
          },
          {
            "id": "act04-s01-c4",
            "kind": "TRANSCRIPT",
            "label": "Fetch AI integration transcripts for all 8 rail kinds",
            "detail": "Verify `/gateways/ai-import` generates complete canonical markdown transcripts for every one of the 8 supported rail kinds.",
            "howTo": [
              "Navigate to `{{adminFront}}/gateways/ai-import`.",
              "Select each of the 8 rail kinds one by one (`embedded`, `generic`, `hybrid`, `otp`, `otp_pull`, `push_approval`, `qr_display`, `redirect`) and fetch/preview its AI transcript.",
              "Confirm in browser DevTools -> **Network** that `GET /v1/admin/gateways/ai-transcript?kind=...` returns HTTP 200 with a complete markdown handbook for all 8 rail kinds."
            ],
            "expectedOutcome": "All 8 rail kinds return complete, non-empty markdown handbooks describing schema rules and allowed transform pipes."
          },
          {
            "id": "act04-s01-c5",
            "kind": "API",
            "label": "4-layer spec verification & automatic repair prompt on errors",
            "detail": "Submit a deliberately broken spec to see the verifier catch mistakes and generate a repair prompt, then fix it and re-verify green.",
            "howTo": [
              "On `{{adminFront}}/gateways/ai-import`, paste a broken JSON spec (for example an empty object `{}` or a spec using a nonexistent transform like `eval_js` and missing status/inquiry rules) and click **Verify spec**.",
              "Observe the exact verification layer failures and confirm a copyable **Repair prompt** is generated.",
              "Now paste a valid draft spec (you can export or copy a seeded gateway's spec structure with a fresh code) and click **Verify spec** again."
            ],
            "expectedOutcome": "The flawed spec fails with clear per-layer error messages and a generated repair prompt; the corrected spec passes all 4 verification layers green."
          },
          {
            "id": "act04-s01-c6",
            "kind": "DIALOG",
            "label": "Import verified spec as Draft through Safeguard confirmation card",
            "detail": "Confirm that importing a verified spec requires acknowledging the Safeguard confirmation card and creates a `DRAFT` version only.",
            "howTo": [
              "With your green verified spec on `{{adminFront}}/gateways/ai-import`, click **Import as Draft**.",
              "Read the Safeguard confirmation card (`sg-ai-import-draft`), confirm the required acknowledgements, and submit.",
              "Verify the new version is created with status `DRAFT` (never directly Active) and note its link to `/gateways/wizard/:id`."
            ],
            "expectedOutcome": "The safeguard card blocks submission until acknowledged; `POST /v1/admin/gateways/spec-import` creates a `DRAFT` version and links directly into the 8-step Wizard."
          },
          {
            "id": "act04-s01-c7",
            "kind": "PARITY",
            "label": "Verify native Core AI Spec Importer API envelopes",
            "detail": "Check browser DevTools responses for the transcript, verify, and import calls to confirm `core-rs` handles all three natively.",
            "howTo": [
              "Open browser DevTools -> **Network** on `/gateways/ai-import`.",
              "Inspect the HTTP status codes and JSON envelopes of `GET /v1/admin/gateways/ai-transcript`, `POST /v1/admin/gateways/spec-verify`, and `POST /v1/admin/gateways/spec-import`."
            ],
            "expectedOutcome": "All three endpoints respond natively from `core-rs` with HTTP 200 (or HTTP 4xx validation envelopes on bad specs) and zero 501 Not Implemented errors."
          }
        ],
        "apis": [
          "GET /v1/admin/gateways",
          "POST /v1/admin/gateways",
          "GET /v1/admin/gateways/:id/health",
          "POST /v1/admin/gateways/:id/rollback",
          "GET /v1/admin/gateways/ai-transcript",
          "POST /v1/admin/gateways/spec-verify",
          "POST /v1/admin/gateways/spec-import"
        ],
        "workers": [
          "GatewayHealthWorker"
        ],
        "transcripts": [
          "gateway-ai-embedded",
          "gateway-ai-generic",
          "gateway-ai-hybrid",
          "gateway-ai-otp",
          "gateway-ai-otp_pull",
          "gateway-ai-push_approval",
          "gateway-ai-qr_display",
          "gateway-ai-redirect"
        ],
        "safeguardCards": [
          "sg-ai-import-draft"
        ],
        "dataActionIds": [
          "cli-seed-sandbox-providers",
          "cli-verify-transcripts"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Gateway registry, health drawer, version rollback, and the entire AI Spec Importer (`ai-transcript`, `spec-verify`, `spec-import`) run natively inside `core-rs`."
        }
      },
      {
        "id": "act04-s02",
        "actId": "act-04",
        "sceneTitle": "Scene 4.2 · The 8-Step Gateway Version Wizard & 12 Go-Live Gates",
        "title": "Walk the 8-Step Gateway Wizard, Run the 15-Scenario Suite & Pass 12 Go-Live Gates",
        "narrative": "Opening `/gateways/wizard/:id` on the draft gateway version, Youssef walks through the 8 wizard tabs: Identity, Environments & Auth (with credential verification on saved sets), Customer Catalog, Crypto Profiles (local signature test), Flow Builder (step-shell validation), Client Action & Channels, Status Rules & Costs, and the Simulator — running an offline Dry Run and the built-in 15-scenario mock suite, reviewing the 12 Go-Live Gates, and submitting for Checker approval. The UI's editing limits are covered in Act 7's integration lab.",
        "portal": "admin-front",
        "routePath": "/gateways/wizard/:id",
        "persona": "Youssef El-Kikly (Maker) & Salma Ben-Ali (Checker)",
        "requiredAuthorities": [
          "gateway:write",
          "gateway:test",
          "approval:check"
        ],
        "estimatedMinutes": 22,
        "beforeYouStart": [
          "Sign into `{{adminFront}}` with your environment's Admin (Maker) account and keep your Admin (Checker) account ready in a private window for check 8.",
          "Open your draft version from Scene 4.1 (or open **Catalog -> Gateways**, pick a gateway, and click **Edit / Wizard** to open `/gateways/wizard/:id`).",
          "The Step 8 simulator and 15-scenario suite use a built-in deterministic mock gateway; they do not call Fake Rails or verify credentials. Keep Fake Rails (`{{fakeRailsApi}}`) reachable for real credential verification and checkout checks later."
        ],
        "glossary": [
          {
            "term": "Must Inquire Rule",
            "meaning": "A non-negotiable payment security rule: a customer's browser returning to a success URL is NEVER trusted as proof of payment. The backend must verify the final status directly with the bank via server-to-server inquiry or a cryptographically signed webhook."
          },
          {
            "term": "Crypto Profile & Canonicalization",
            "meaning": "The exact recipe for signing outbound bank requests and verifying inbound bank webhooks (key encoding such as UTF-8 vs. Hex, field sorting/canonical string layout, and HMAC/RSA digest algorithm)."
          },
          {
            "term": "15-Scenario Compliance Suite & 12 Go-Live Gates",
            "meaning": "An automated simulator test suite that runs 15 realistic scenarios (success, decline, timeout/unknown, bad signature, replay, duplicate, etc.) and checks 12 readiness gates before allowing a draft to be submitted for approval."
          }
        ],
        "learning": {
          "whyItExists": "Pushing a broken bank integration to live checkout can debit a payer's wallet without crediting the merchant, or accept forged webhooks. The 8-step wizard forces every integration through signature tests, browser-distrust verification, and a 15-scenario automated suite before a Checker can activate it.",
          "underTheHood": "Each wizard tab saves its section to `PUT /v1/admin/gateway-versions/:vid/*`. Step 1 saves the explicit provider class (validated against the plane, API and database triggers); Step 2 keeps separate auth forms per environment, refuses a secret reused across environments and requires an owning merchant for merchant credentials. The Simulator runs `POST .../dry-run` and `POST .../run-suite` against the built-in deterministic mock gateway (never Fake Rails) to trace the flow and score the 15 scenarios; it does not verify provider credentials. `POST .../submit-approval` (guarded by `sg-submit-gateway-version`) creates a `GATEWAY_VERSION` approval ticket without checking the gates; approval execution enforces all 12 Go-Live Gates from stored evidence before activating the version.",
          "keyInvariants": [
            "Browser return URLs are untrusted hints — final status always requires server-to-server inquiry or a verified signed webhook (`Must Inquire`).",
            "Ambiguous HTTP 5xx or timeout responses map conservatively to `UNKNOWN` (for inquiry/reconciliation), never prematurely to `FAILED`.",
            "The wizard Submit button only checks its checklist; approval execution enforces all 12 Go-Live Gates from stored evidence and returns 409 GO_LIVE_GATES_FAILED when a gate is red.",
            "Approving a `GATEWAY_VERSION` ticket enforces `maker != checker` server-side, requires a distinct SECURITY_ADMIN checker, and activates the version atomically.",
            "Real provider credential verification is separate from the offline simulator; use Credential Check on a saved credential set only after a gateway version can be resolved."
          ],
          "guideRefs": [
            "book-4-chapter-4.2",
            "book-5-chapter-5.2",
            "book-5-chapter-5.3",
            "book-6-chapter-6.1",
            "book-12-chapter-12.1"
          ],
          "academyRefs": [
            "GATEWAY_ADMIN"
          ],
          "watchOutFor": [
            "For Moamalat-style gateways that issue hex-encoded HMAC keys, remember to set key encoding to `HEX` in Step 4 so **Test Signature** matches the bank's reference vector."
          ]
        },
        "checks": [
          {
            "id": "act04-s02-c1",
            "kind": "ROUTE",
            "label": "Wizard Steps 1 & 2 — Identity, Environments & Credential check",
            "detail": "Configure gateway identity and Sandbox/Live endpoints, then run the built-in Credential check.",
            "howTo": [
              "Open `/gateways/wizard/:id` on your draft gateway version.",
              "On **Step 1 (Identity)**, verify code, names, kind, verification state, risk class, and the explicit **Provider class** (source + environment) with its badge preview, then save.",
              "On **Step 2 (Environments & Auth)**, verify the environment base URLs, allowed hosts/sender IPs and the separate per-environment auth forms; check credential sets carry their environment/owner and that no secret is reused across environments. The credential check button saves the draft then calls `POST /v1/admin/credential-sets/:id/verify` for each persisted set; it fails until the gateway has a resolvable version (pinned draft, active version, or newest LIVE) and the provider check succeeds."
            ],
            "expectedOutcome": "Step 1 saves the legal provider class and verification state; Step 2 keeps environments/auth/credentials separate, rejects cross-environment secret reuse and never displays secret values in read responses."
          },
          {
            "id": "act04-s02-c2",
            "kind": "UI_BUTTON",
            "label": "Wizard Steps 3 & 4 — Customer Catalog, Crypto Profile & Test Signature",
            "detail": "Configure payer input fields and cryptographic signing rules, then verify a live signature vector with Test Signature.",
            "howTo": [
              "On **Step 3 (Customer Catalog)**, review or add required payer fields (such as phone number or wallet ID) with validation rules and save.",
              "On **Step 4 (Crypto Profile)**, review the canonicalization mode, key encoding (`UTF8` or `HEX`), and digest algorithm.",
              "Enter a sample payload in the **Test Signature** panel and click **Test Signature**."
            ],
            "expectedOutcome": "**Test Signature** prints the exact canonical string and computed HMAC/RSA signature matching the configured signing profile."
          },
          {
            "id": "act04-s02-c3",
            "kind": "UI_BUTTON",
            "label": "Wizard Steps 5 & 6 — Flow Builder Preview & Must Inquire rule",
            "detail": "Preview fully rendered outbound bank requests (with masked secrets) and verify the mandatory Must Inquire trust setting.",
            "howTo": [
              "On **Step 5 (Flow Builder)**, inspect the phase tabs and step shell fields (type, method, URL, side effect, retry policy, point of no return) and click **Preview**.",
              "Note that **Preview** validates the editable step-shell fields only; the wizard does not expose request body parameter or response output editors, so full mapping usually comes from a blueprint or the Admin API. Secret values must still be kept out of URLs and notes.",
              "Advance to **Step 6 (Client Action & Channels)** and verify any weak/browser-return channel has **Must Inquire** on and at least one valid confirmation channel exists; browser-only return parameters must never mark a payment as succeeded."
            ],
            "expectedOutcome": "Preview reports validation of the step shell without showing undeclared request mappings; Step 6 saves only structured channels/poll policies supported by the API, and browser-only hints stay untrusted."
          },
          {
            "id": "act04-s02-c4",
            "kind": "API",
            "label": "Wizard Step 7 — Status Rules & bilingual Error Maps",
            "detail": "Verify provider status mapping rules map timeouts/5xx conservatively to `UNKNOWN` and provide both English and Arabic payer messages.",
            "howTo": [
              "Open **Step 7 (Status Rules & Error Maps)** in `/gateways/wizard/:id`.",
              "Check how provider codes map to `SUCCEEDED`, `FAILED`, `PENDING`, and `UNKNOWN` — specifically confirming ambiguous HTTP 5xx and timeout responses map to `UNKNOWN`.",
              "Verify payer-facing error maps include both English and Arabic text, then click **Save**."
            ],
            "expectedOutcome": "Status rules save cleanly via `PUT /v1/admin/gateway-versions/:vid/status-rules` with conservative `UNKNOWN` handling and complete EN/AR error copy."
          },
          {
            "id": "act04-s02-c5",
            "kind": "API",
            "label": "Wizard Step 8 Simulator — Execute a single Dry Run",
            "detail": "Run an interactive Dry Run from Step 8 and inspect the sanitized step-by-step HTTP trace.",
            "howTo": [
              "Open **Step 8 (Simulator)** in `/gateways/wizard/:id`.",
              "Enter sample checkout inputs (for example amount `50.000`, currency `LYD`, payer phone `0910000001`) and click **Dry Run**.",
              "Inspect the returned trace showing each executed flow step, sanitized headers/body, and final mapped status."
            ],
            "expectedOutcome": "`POST /v1/admin/gateway-versions/:vid/dry-run` returns HTTP 200 with a full sanitized request/response trace and mapped payment status."
          },
          {
            "id": "act04-s02-c6",
            "kind": "API",
            "label": "Wizard Step 8 Simulator — 15-Scenario Run Suite & 12 Go-Live Gates",
            "detail": "Run the automated 15-scenario compliance test suite and verify all 12 Go-Live Gates turn green.",
            "howTo": [
              "On **Step 8 (Simulator)**, complete the suite checklist and click **Run** under Test Suite (`POST /v1/admin/gateway-versions/:vid/run-suite`). It runs against the built-in deterministic mock gateway and persists evidence.",
              "Review the 15 scenario statuses. They pass deterministically for every configuration; the suite does not call Fake Rails or verify provider credentials.",
              "Inspect the **12 Go-Live Gates**. The maker/checker gate is evaluated at approval; gates 7-12 need a named older rollback version, a real route, commission profile, non-empty statement parser, verification state VERIFIED, canary/alerts/runbooks settings and a valid confirmation channel. Fix failedGateIds before approval."
            ],
            "expectedOutcome": "The 15 deterministic mock scenarios are reported, and the Go-Live Gates list shows which persisted requirements remain (the maker/checker gate is evaluated at approval execution; a first v1 needs an older same-gateway rollback version)."
          },
          {
            "id": "act04-s02-c7",
            "kind": "DIALOG",
            "label": "Submit For Approval with Safeguard confirmation card",
            "detail": "Submit the verified draft version for four-eyes approval after acknowledging the Safeguard confirmation card.",
            "howTo": [
              "On **Step 8 (Simulator)**, read the Go-Live Gates and fix dependencies first; the Submit button only checks its checklist. Then click **Submit For Approval**.",
              "Complete the Safeguard confirmation card (`sg-submit-gateway-version`) and submit `POST /v1/admin/gateway-versions/:vid/submit-approval`. Submission creates the ticket without re-running the gates; the checker activation enforces them.",
              "Confirm the version status changes to `PENDING_APPROVAL` and a new `GATEWAY_VERSION` ticket appears in `/approvals`."
            ],
            "expectedOutcome": "The draft moves to `PENDING_APPROVAL` and creates a `GATEWAY_VERSION` approval ticket awaiting a second admin."
          },
          {
            "id": "act04-s02-c8",
            "kind": "PARITY",
            "label": "Approve `GATEWAY_VERSION` ticket as Checker & verify activation",
            "detail": "Sign in as your environment's SECURITY_ADMIN Checker account, approve the submitted gateway version, handle any 409 GO_LIVE_GATES_FAILED by fixing failedGateIds, and verify atomic activation.",
            "howTo": [
              "In your private browser window signed in as your environment's Admin (Checker) account, open **Approvals** (`{{adminFront}}/approvals`).",
              "Locate the pending `GATEWAY_VERSION` ticket submitted in check 7, inspect its diff/summary, and click **Approve**.",
              "Navigate to `/gateways` and verify the newly approved version is now active with an audit entry recording both Maker and Checker."
            ],
            "expectedOutcome": "Checker approval succeeds natively in `core-rs`, activating the gateway version atomically with complete audit logs and zero partial state."
          }
        ],
        "apis": [
          "GET /v1/admin/gateway-versions/:vid",
          "PUT /v1/admin/gateway-versions/:vid/identity",
          "PUT /v1/admin/gateway-versions/:vid/environments",
          "PUT /v1/admin/gateway-versions/:vid/catalog",
          "PUT /v1/admin/gateway-versions/:vid/crypto",
          "PUT /v1/admin/gateway-versions/:vid/flows",
          "PUT /v1/admin/gateway-versions/:vid/client-action",
          "PUT /v1/admin/gateway-versions/:vid/status-rules",
          "POST /v1/admin/gateway-versions/:vid/dry-run",
          "POST /v1/admin/gateway-versions/:vid/run-suite",
          "POST /v1/admin/gateway-versions/:vid/submit-approval"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [
          "sg-submit-gateway-version"
        ],
        "dataActionIds": [
          "cli-seed-sandbox-providers"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "All 8 wizard tabs, the offline built-in mock 15-scenario suite, the 12 Go-Live Gates, and four-eyes `GATEWAY_VERSION` approval execution are natively implemented in `core-rs`. The wizard UI does not expose all flow/status/settings editors (see Act 7)."
        }
      },
      {
        "id": "act04-s03",
        "actId": "act-04",
        "sceneTitle": "Scene 4.3 · Vault Credentials, Payment Rails & Brand Assets",
        "title": "Write-Only Encrypted Credentials, Payment Rails & Brand Logo Assets",
        "narrative": "With a gateway blueprint verified, Youssef builds layers 2 and 3 of the payment catalog: creating AES-256-GCM write-only credential sets on `/credential-sets` with their provider source/environment, owner and settlement target (testing partial secret rotation, real provider-policy verification, revocation, and expiry alerts), configuring Payment Rails on `/rails` across all 9 payer collection modes and custom checkout fields, and uploading bank logos on `/assets`.",
        "portal": "admin-front",
        "routePath": "/credential-sets",
        "persona": "Youssef El-Kikly (Gateway Admin)",
        "requiredAuthorities": [
          "credential:write",
          "gateway:write"
        ],
        "estimatedMinutes": 17,
        "beforeYouStart": [
          "Sign into `{{adminFront}}` with your environment's Admin (Maker) account.",
          "Open **Catalog -> Credential Sets** (`{{adminFront}}/credential-sets`).",
          "Have a small test PNG or SVG image file ready on your machine (or create a tiny valid SVG file in `/tmp/uat-bank-logo.svg`) to test brand logo upload in check 6."
        ],
        "glossary": [
          {
            "term": "Write-Only Credential Vault (AES-256-GCM)",
            "meaning": "Encrypted storage for bank API keys, HMAC secrets, and client certificates. Once saved, secrets are encrypted with `KMS_MASTER_KEY` and can only be overwritten or revoked — never read back in plaintext."
          },
          {
            "term": "Partial Secret Rotation",
            "meaning": "Updating one secret inside a credential set (for example rotating `api_key`) while leaving sibling secrets (like `hmac_secret`) untouched — the masked placeholder never overwrites the existing ciphertext."
          },
          {
            "term": "9 Payer Collection Modes",
            "meaning": "The different checkout experiences payers use across Libyan and international rails: bank redirect, SMS OTP, OTP pull, mobile push approval, QR code display, embedded widget, hosted card, USSD code, and bank transfer."
          },
          {
            "term": "Credential Expiry Notice Worker",
            "meaning": "A background worker (`ExpiryNoticeWorker`) that watches credential and certificate expiration dates and raises deduplicated alerts at 30 days, 7 days, and 1 day before expiry."
          }
        ],
        "learning": {
          "whyItExists": "Keeping credentials separate from gateway code lets one protocol integration serve multiple bank merchant IDs, lets operators rotate expiring keys without downtime, and guarantees no admin or API bug can ever dump plaintext bank secrets.",
          "underTheHood": "Secret key/value entries are encrypted with AES-256-GCM in `core-rs` using `KMS_MASTER_KEY`. Listing or opening a credential set returns entry names and masks only. `POST /v1/admin/credential-sets/:id/verify` validates decryptability and connectivity (respecting `CREDENTIAL_REVERIFY_DRY_RUN` in test/staging environments). On `/rails`, each rail binds its collection mode, localized checkout input fields (`PUT /v1/admin/rails/:id/fields`), and uploaded logo asset (`POST /v1/admin/assets/upload`).",
          "keyInvariants": [
            "Write-only vault law: once saved, secret values can never be retrieved in plaintext through the UI, API, or logs.",
            "A credential secret cannot be reused across environments; a merchant-owned credential must name the owning merchant; the credential list shows provider identity badges and filters.",
            "Revoking a credential set immediately blocks future verification calls and outbound payment routing.",
            "Brand logo uploads validate allowed image MIME types and size limits before serving via `/assets/:id/content`.",
            "All 9 payer collection modes enforce matching localized customer input schemas on checkout."
          ],
          "guideRefs": [
            "book-3-chapter-3.1",
            "book-4-chapter-4.1",
            "book-12-chapter-12.2"
          ],
          "academyRefs": [
            "GATEWAY_ADMIN",
            "SECURITY_ADMIN"
          ],
          "watchOutFor": [
            "In test/staging environments, `CREDENTIAL_REVERIFY_DRY_RUN` may be enabled so clicking **Verify** proves decryption and schema validity without trying to contact real external bank servers.",
            "Always revoke only a disposable test credential set you created — never revoke a seeded Fake Rails credential set needed by Act 7's integration lab and Act 8's checkout tests!"
          ]
        },
        "checks": [
          {
            "id": "act04-s03-c1",
            "kind": "DIALOG",
            "label": "Create write-only encrypted Credential Set & prove zero plaintext readback",
            "detail": "Create a disposable credential set with secret entries, save it, reopen it, and confirm plaintext never comes back over the wire.",
            "howTo": [
              "On `{{adminFront}}/credential-sets`, click **New Credential Set**. Pick a gateway, its environment, and the matching **Provider source** / **Provider environment** pair (for example Emulated · Fake Rails in the Sandbox plane; choose the owning merchant if the owner is `MERCHANT`).",
              "Give it a disposable name like `UAT Disposable Bank Creds`, add two secret entries (`api_key = uat-secret-1`, `hmac_secret = uat-secret-2`) plus an expiry date 20 days from today, and click **Save**.",
              "Close and reopen the credential set while watching browser DevTools -> **Network** for `GET /v1/admin/credential-sets`."
            ],
            "expectedOutcome": "The credential set saves cleanly; reopening displays only entry names with masked write-only inputs, and neither `uat-secret-1` nor `uat-secret-2` appears anywhere in the network JSON."
          },
          {
            "id": "act04-s03-c2",
            "kind": "UI_BUTTON",
            "label": "Rotate one secret without wiping siblings & click Verify",
            "detail": "Update only `api_key`, confirm `hmac_secret` stays intact, and run the Verify action.",
            "howTo": [
              "Edit `UAT Disposable Bank Creds`, enter a new value for `api_key` (`uat-secret-1-rotated`), leave `hmac_secret` untouched (masked), and click **Save**.",
              "Click **Verify** on that credential set and inspect the response from `POST /v1/admin/credential-sets/:id/verify`."
            ],
            "expectedOutcome": "Sibling entry `hmac_secret` remains preserved (not overwritten with blank or mask characters), and **Verify** runs the version's CREDENTIAL_CHECK flow or authenticated probe through the real provider policy and egress for that credential's class/environment, returning healthy verification telemetry."
          },
          {
            "id": "act04-s03-c3",
            "kind": "UI_BUTTON",
            "label": "Revoke disposable Credential Set & confirm block",
            "detail": "Revoke your disposable test credential set and prove it can no longer be verified or bound to routes.",
            "howTo": [
              "On `UAT Disposable Bank Creds` (never on a seeded credential set!), click **Revoke** and confirm the dialog.",
              "Confirm its status badge changes to `REVOKED`.",
              "Try clicking **Verify** again (or opening `/routes` to bind it) to confirm revoked credentials are blocked."
            ],
            "expectedOutcome": "Status transitions to `REVOKED` with an audit entry, and subsequent verification or route binding is rejected."
          },
          {
            "id": "act04-s03-c4",
            "kind": "WORKER",
            "label": "Credential expiry alerts (30-day / 7-day / 1-day thresholds)",
            "detail": "Confirm that credentials approaching expiration show upcoming expiry indicators and trigger threshold-deduplicated notices from `ExpiryNoticeWorker`.",
            "howTo": [
              "Create a second disposable test credential set with an expiry date 5 days from now (inside the 7-day threshold).",
              "Observe the upcoming-expiry warning badge on `/credential-sets`.",
              "Via SSH on `{{serverHost}}`, check the `pg-core-back*` service journal using the command below (or check your mail viewer at `{{maildev}}`) for `ExpiryNoticeWorker` activity."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep -Ei 'ExpiryNotice|expiry_notice|credential.*expir' | tail -n 15",
            "expectedOutcome": "Expiring credentials surface clear expiry warning badges and `ExpiryNoticeWorker` emits deduplicated notices at 30d/7d/1d thresholds."
          },
          {
            "id": "act04-s03-c5",
            "kind": "ROUTE",
            "label": "Payment Rails directory, 9 collection modes & custom payer fields",
            "detail": "Inspect seeded Libyan rails on `/rails` and update a rail's customer input fields.",
            "howTo": [
              "Navigate to **Catalog -> Rails** (`{{adminFront}}/rails`).",
              "Review the seeded rails and confirm their collection modes and bilingual English/Arabic names display clearly.",
              "Open a rail's **Customer Catalog / Payer Fields** tab, inspect its validation regex, mask, and EN/AR labels, make a harmless label adjustment, and save (`PUT /v1/admin/rails/:id/fields`)."
            ],
            "expectedOutcome": "Rails and collection modes render cleanly with bilingual labels, and saving payer fields returns HTTP 200 and updates the schema used by Checkout Portal."
          },
          {
            "id": "act04-s03-c6",
            "kind": "UI_BUTTON",
            "label": "Upload a brand logo asset & attach it to a Rail",
            "detail": "Upload a valid PNG/SVG logo via `/assets` (or the Rail logo picker), confirm disallowed file types are rejected, and verify the logo renders.",
            "howTo": [
              "Generate a tiny test SVG file with the command below (if you don't already have an image file).",
              "Open **Catalog -> Assets** (`{{adminFront}}/assets`) — or open the logo picker inside `/rails` — and upload `/tmp/uat-bank-logo.svg`.",
              "Optionally try uploading a `.sh` or `.txt` file to confirm disallowed MIME types are rejected.",
              "Attach the uploaded logo to a test rail and verify it renders cleanly via `GET /v1/admin/assets/:id/content`."
            ],
            "command": "printf '<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"64\" height=\"64\"><rect width=\"64\" height=\"64\" rx=\"12\" fill=\"#0f766e\"/><text x=\"32\" y=\"38\" font-size=\"20\" fill=\"white\" text-anchor=\"middle\">LY</text></svg>' > /tmp/uat-bank-logo.svg && ls -lh /tmp/uat-bank-logo.svg",
            "expectedOutcome": "The SVG/PNG uploads cleanly, executable/disallowed files are rejected, and the crisp logo thumbnail renders in both `/assets` and `/rails`."
          },
          {
            "id": "act04-s03-c7",
            "kind": "PARITY",
            "label": "Verify vault decryption & binary asset serving headers",
            "detail": "Confirm existing seeded credential sets decrypt and verify cleanly in `core-rs` and uploaded assets stream with the right `Content-Type` header.",
            "howTo": [
              "Click **Verify** on a seeded Fake Rails credential set on `{{adminFront}}/credential-sets` to confirm decryption succeeds.",
              "In browser DevTools -> **Network**, inspect the `GET /v1/admin/assets/:id/content` request for your uploaded logo and check its `Content-Type` response header."
            ],
            "expectedOutcome": "Seeded credential sets decrypt and verify cleanly under `core-rs` AES-256-GCM, and `/assets/:id/content` streams the exact image bytes with a valid image `Content-Type`."
          }
        ],
        "apis": [
          "GET /v1/admin/credential-sets",
          "POST /v1/admin/credential-sets",
          "PUT /v1/admin/credential-sets/:id",
          "POST /v1/admin/credential-sets/:id/verify",
          "POST /v1/admin/credential-sets/:id/revoke",
          "GET /v1/admin/rails",
          "PUT /v1/admin/rails/:id/fields",
          "POST /v1/admin/assets/upload",
          "GET /v1/admin/assets/:id/content"
        ],
        "workers": [
          "ExpiryNoticeWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-sandbox-providers",
          "cli-db-seed"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Write-only AES-256-GCM vault credentials, rails, customer fields, and brand assets are served by `core-rs`; per-credential custom CA certificates augment the default trust store, and `ExpiryNoticeWorker` evaluates expiry thresholds using IANA timezones.",
          "deviationIds": [
            "DEV-055",
            "DEV-078"
          ]
        }
      },
      {
        "id": "act04-s04",
        "actId": "act-04",
        "sceneTitle": "Scene 4.4 · Routing Rules & Outcome-Based Circuit Breaker",
        "title": "Payment Routes, Live Probes & Asymmetric Circuit-Breaker Overrides",
        "narrative": "Completing layer 4 of the catalog on `/routes`, Youssef creates a route with an explicit environment and provider class matching its gateway and credential set, configures its provider cost model, scope filters, and scheduled maintenance windows behind a safeguard confirmation card, and verifies provider badges/filters. Then he opens the Route Health drawer to inspect 5-minute outcome buckets and canary percentages, triggers an on-demand health probe, and proves the asymmetric circuit-breaker rule: pulling the emergency brake (`DEGRADED` / `OPEN_BREAKER`) acts immediately, while reopening a tripped route (`HEALTHY`) requires four-eyes Checker approval.",
        "portal": "admin-front",
        "routePath": "/routes",
        "persona": "Youssef El-Kikly (Maker) & Salma Ben-Ali (Checker)",
        "requiredAuthorities": [
          "gateway:write",
          "approval:check"
        ],
        "estimatedMinutes": 18,
        "beforeYouStart": [
          "Sign into `{{adminFront}}/routes` with your environment's Admin (Maker) account.",
          "Keep your environment's Admin (Checker) account signed in inside a separate private browser window for approving the circuit-breaker recovery in check 6.",
          "Pick one seeded Fake Rails route to test carefully — and make sure you restore it to `ENABLED` and `HEALTHY` at the end of this scene!"
        ],
        "glossary": [
          {
            "term": "Payment Route",
            "meaning": "A rule connecting a Gateway Version, a Credential Set, and a Rail together with routing weight, currency/amount scope, provider fee costs, and scheduled maintenance windows."
          },
          {
            "term": "Outcome-Based Circuit Breaker",
            "meaning": "An automatic safety switch driven by real payment outcomes in rolling 5-minute windows. If a bank starts timing out, the route degrades or opens its breaker (`OPEN_BREAKER`) to protect payers from failed checkouts."
          },
          {
            "term": "Canary Percentage",
            "meaning": "A small fraction of checkout traffic cautiously sent to a recovering route so the gateway can verify the bank is healthy again before sending 100% of traffic back."
          },
          {
            "term": "Circuit-Breaker Asymmetry Rule",
            "meaning": "Tightening protection (forcing a route `DEGRADED` or `OPEN_BREAKER`) takes effect immediately with HTTP 200. Relaxing protection (forcing `HEALTHY` or clearing an override) queues a `202 ROUTE_HEALTH_OVERRIDE` ticket for a Checker."
          }
        ],
        "learning": {
          "whyItExists": "When an upstream bank switch starts failing, blindly sending 100% of shoppers into timeouts destroys checkout conversion and floods Operations with stuck payments. Outcome-based circuit breakers shift traffic away automatically, and four-eyes ratification stops anyone from prematurely reopening a broken bank rail.",
          "underTheHood": "`GatewayHealthWorker` aggregates payment outcomes into 5-minute rolling buckets to compute route health (`HEALTHY`, `DEGRADED`, `OPEN_BREAKER`) and canary traffic percentages. Inside the Route Health drawer, `POST /v1/admin/routes/:id/health/probe` runs an active check, tightening overrides commit immediately, and relaxing overrides return `HTTP 202` with a `ROUTE_HEALTH_OVERRIDE` approval ticket.",
          "keyInvariants": [
            "Visible Rails Formula: a rail only appears on Checkout if its Gateway Version is active, Credential Set is active, Route is enabled and in scope, and its circuit breaker is not open (outside canary probes).",
            "Asymmetry rule: forcing `DEGRADED` or `OPEN_BREAKER` applies immediately; forcing `HEALTHY` or clearing an override requires four-eyes `ROUTE_HEALTH_OVERRIDE` approval.",
            "Provider cost rates use exact Decimal math — never floating point.",
            "A route's provider source/environment must match its gateway and credential set and the execution plane; mismatch is rejected server-side and the route rows show provider badges and filters.",
            "Editing a route requires completing the `sg-edit-route` safeguard confirmation card."
          ],
          "guideRefs": [
            "book-3-chapter-3.2",
            "book-2-chapter-2.3"
          ],
          "academyRefs": [
            "GATEWAY_ADMIN",
            "OPERATOR"
          ],
          "watchOutFor": [
            "Always finish check 6 (approving the return to `HEALTHY`) and re-enable your route if you toggled it off in check 2, otherwise Checkout tests in later acts won't see that payment rail!"
          ]
        },
        "checks": [
          {
            "id": "act04-s04-c1",
            "kind": "DIALOG",
            "label": "Edit route cost model, scope & maintenance windows with Safeguard card",
            "detail": "Configure fixed + percentage provider costs, amount/currency scope, and a maintenance window on a route and confirm via the Safeguard card.",
            "howTo": [
              "On `{{adminFront}}/routes`, click **Edit** on a test route (or **Add Route**). When creating, choose the Rail, Gateway, **Environment** and the matching **Provider source / Provider environment** offered for the plane; confirm the table shows provider badges and filters.",
              "In the **Cost Model** section, set a clean decimal fixed fee (e.g. `0.2500`) and percentage rate (e.g. `1.25`).",
              "In the **Scope** section, verify currency (`LYD`) and min/max amount bounds; in **Maintenance Windows**, add a future maintenance window.",
              "Click **Save**, complete the `sg-edit-route` safeguard confirmation card, and verify the changes persist."
            ],
            "expectedOutcome": "The safeguard confirmation card gates submission until acknowledged, and the decimal cost rates, scope rules, and maintenance window save cleanly."
          },
          {
            "id": "act04-s04-c2",
            "kind": "UI_BUTTON",
            "label": "Toggle route ENABLED / DISABLED state",
            "detail": "Disable a route and then re-enable it to confirm immediate state switching and audit logging.",
            "howTo": [
              "On `{{adminFront}}/routes`, click the state toggle button on your test route to set it to `DISABLED` (`POST /v1/admin/routes/:id/state`).",
              "Verify the status badge updates immediately to `DISABLED`.",
              "Toggle the route back to `ENABLED` so it stays active for subsequent checks."
            ],
            "expectedOutcome": "Both toggles return HTTP 200 immediately, update the status chip cleanly, and record audit entries."
          },
          {
            "id": "act04-s04-c3",
            "kind": "DIALOG",
            "label": "Inspect Route Health drawer (Health & Evidence tabs)",
            "detail": "Open the side health drawer on a route to verify live health state, canary percentage, 5-minute buckets, and evidence history.",
            "howTo": [
              "On `{{adminFront}}/routes`, click the health status badge on a route row to slide open the Route Health drawer.",
              "On the **Health** tab, inspect the current health badge (`HEALTHY`/`DEGRADED`/`OPEN_BREAKER`), canary percentage, and 5-minute rolling bucket stats.",
              "Switch to the **Evidence** tab to inspect recent probe results and failure samples."
            ],
            "expectedOutcome": "The drawer opens cleanly without layout clipping and populates both **Health** and **Evidence** tabs from `GET /v1/admin/routes/:id/health`."
          },
          {
            "id": "act04-s04-c4",
            "kind": "UI_BUTTON",
            "label": "Run on-demand health probe (`Run probe now`)",
            "detail": "Fire a live active health probe from inside the Route Health drawer and verify the evidence log appends a fresh entry.",
            "howTo": [
              "Inside the open Route Health drawer, click **Run probe now**.",
              "Wait for `POST /v1/admin/routes/:id/health/probe` to finish, then check the **Evidence** tab."
            ],
            "expectedOutcome": "The probe completes with HTTP 200 showing measured latency and verdict, and a new timestamped probe entry appears in the Evidence tab."
          },
          {
            "id": "act04-s04-c5",
            "kind": "INVARIANT",
            "label": "Immediate emergency override to DEGRADED and OPEN_BREAKER",
            "detail": "Prove that tightening a route's circuit breaker takes effect immediately without waiting for a second admin.",
            "howTo": [
              "Inside the Route Health drawer, select **Force DEGRADED**, type a reason (`UAT breaker drill`), and submit.",
              "Confirm it applies immediately with HTTP 200 and updates the badge to `DEGRADED`.",
              "Now select **Force OPEN_BREAKER**, enter a reason, and submit."
            ],
            "expectedOutcome": "Both tightening actions execute immediately (HTTP 200, no 202 approval delay), and the route badge immediately switches to `OPEN_BREAKER`."
          },
          {
            "id": "act04-s04-c6",
            "kind": "API",
            "label": "Maker-checker `HTTP 202` approval to force HEALTHY or clear override",
            "detail": "Request a return to `HEALTHY` as Maker and approve the queued `ROUTE_HEALTH_OVERRIDE` ticket as Checker.",
            "howTo": [
              "Inside the Route Health drawer as your Admin (Maker) account, click **Force HEALTHY** (or **Clear override**), type a reason, and submit.",
              "Confirm in DevTools -> **Network** that `POST /v1/admin/routes/:id/health/override` returns HTTP `202` and the route remains `OPEN_BREAKER` while pending approval.",
              "Switch to your Admin (Checker) window, open **Approvals** (`{{adminFront}}/approvals`), and click **Approve** on the pending `ROUTE_HEALTH_OVERRIDE` ticket.",
              "Return to `/routes` and confirm the route is back to `HEALTHY`."
            ],
            "expectedOutcome": "Maker's relaxing request queues a `202 ROUTE_HEALTH_OVERRIDE` ticket without reopening the route early; Checker's approval commits cleanly and restores `HEALTHY` state."
          },
          {
            "id": "act04-s04-c7",
            "kind": "WORKER",
            "label": "Verify GatewayHealthWorker 5-minute outcome buckets & canary display",
            "detail": "Confirm `GatewayHealthWorker` updates rolling 5-minute buckets and displays canary recovery percentage accurately.",
            "howTo": [
              "Via SSH on `{{serverHost}}`, check the `pg-core-back*` service journal with the command below to verify `GatewayHealthWorker` is running cleanly on schedule.",
              "Inspect the 5-minute bucket metrics and canary percentage indicator inside the Route Health drawer on `/routes`."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep -Ei 'GatewayHealth|route_health|circuit_breaker' | tail -n 15",
            "expectedOutcome": "`GatewayHealthWorker` runs without errors, rolling 5-minute buckets populate cleanly, and canary recovery percentages display accurately in the drawer."
          },
          {
            "id": "act04-s04-c8",
            "kind": "PARITY",
            "label": "Verify deterministic route ordering & health API contract",
            "detail": "Confirm `/v1/admin/routes` and `/v1/admin/routes/:id/health` return consistent deterministic ordering and health metadata.",
            "howTo": [
              "In browser DevTools -> **Network** on `{{adminFront}}/routes`, inspect the JSON response of `GET /v1/admin/routes` and `GET /v1/admin/routes/:id/health`.",
              "Verify each route includes its environment, providerSource/providerEnvironment, weight/priority strategy, health state, override status, and deterministic ordering."
            ],
            "expectedOutcome": "Route listing, health metrics, probe responses, and four-eyes override tickets all match the documented API contract in `core-rs`."
          }
        ],
        "apis": [
          "GET /v1/admin/routes",
          "POST /v1/admin/routes",
          "PATCH /v1/admin/routes/:id",
          "POST /v1/admin/routes/:id/state",
          "GET /v1/admin/routes/:id/health",
          "POST /v1/admin/routes/:id/health/probe",
          "POST /v1/admin/routes/:id/health/override"
        ],
        "workers": [
          "GatewayHealthWorker"
        ],
        "transcripts": [],
        "safeguardCards": [
          "sg-edit-route"
        ],
        "dataActionIds": [
          "cli-seed-sandbox-providers",
          "cli-live-shadow-smoke"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Routes, the Route Health drawer, active probes, and four-eyes `ROUTE_HEALTH_OVERRIDE` execution are served natively by `core-rs`; visible-rails resolution supports `EFFECTIVE_COST`, `STRICT_PRIORITY`, and `WEIGHTED` ordering deterministically.",
          "deviationIds": [
            "DEV-019"
          ]
        }
      }
    ]
  }
];
