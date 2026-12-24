// Authored Chapter 1 walkthrough content for UAT Studio v3.2 (WP-04).
// Product labels, routes, money values and behaviours are verified against WP-00 audit and source.
import type { StepContent } from "../types.ts";

export const CHAPTER1_CONTENT: Record<string, StepContent> = {
  "act01-s01": {
    shape: "Dashboard Audit",
    estimatedMinutes: 10,
    whatThisIs:
      "You are about to test a payment gateway: the system that takes a shop's payment request, asks a payment provider such as a bank or mobile wallet to move the money, and records the result. This test server runs the whole platform on one machine. Admin and Merchant pages talk to small front-door services, which talk to the main engine, a pretend bank called Fake Rails, an encrypted file store and a backup service. Before you change or pay anything, this step checks only one question: is every part switched on and answering? The deeper checks of the schema gate, the execution-plane fence and mTLS client-certificate isolation are explained later in Chapter 13; here you only confirm that the services are reachable.",
    whyItMatters:
      "A service that is stopped or misconfigured gives confusing errors later. A short health pass now separates a broken test server from a mistake in the walkthrough. It also shows which parts run on the test server, which parts are practice-only and which pages belong to the separate Sandbox practice area.",
    setupByHand: [
      {
        kind: "paragraph",
        text: "Ask the test-server operator for the UAT Studio address and its HTTP basic-auth username and password (`[uat_studio].basic_auth_user` / `UAT_STUDIO_BASIC_AUTH_PASSWORD`). On this test server the vhost listens on plain HTTP port `8448` (for example `http://uat.pg.lan:8448`, or `http://127.0.0.1:8448` when working on the test host itself); use the exact URL and credentials the operator gives you. Open UAT Studio in one browser tab; you do not need a product login for this step. Never paste the basic-auth credentials into notes, screenshots or UAT Studio fields. Keep a second tab ready for the Admin portal later.",
      },
      {
        kind: "bullets",
        items: [
          "On UAT Studio **Journey Home** (`/`), find the **Live service probes** strip. It lists the binary targets and shows a green dot when a direct browser probe answers and `indirect` when the server checks that service through another probe.",
          "Open **Glossary & Environment** (`/glossary`) and scroll to **Live environment diagnostics**.",
          "Do not run destructive commands or restart services in this step; every probe and check is read-only.",
        ],
      },
    ],
    optionalDataLab: [],
    walkthrough: [
      {
        kind: "terms",
        termIds: [
          "payment-gateway",
          "merchant",
          "provider",
          "fake-rails",
          "rail",
          "sandbox-plane",
          "live-plane",
          "test-server",
          "execution-plane",
          "mtls",
          "certificate-cn",
          "schema-gate",
          "checknow",
          "checkout",
          "admin-portal",
          "merchant-portal",
          "fake-rails-portal",
          "backup",
          "wal",
          "object-storage",
        ],
      },
      {
        kind: "numbered",
        items: [
          "On **Journey Home**, read the **Live service probes** strip. The platform has 10 Rust binary packages and 11 targets because `fake-rails-rs` also builds `fake-rails-load`: `core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `fake-rails-load`, `backup-daemon-rs`, `object-storage-daemon-rs`, `wal-fetch`, `pgctl` and `pg-bench`. Five have direct browser probes; the rest are checked by server-side probes and **Check Now**.",
          "Open **Glossary & Environment** and in **Live environment diagnostics** press **Refresh**. In the probe table, **Admin edge API**, **Merchant edge API**, **Checkout edge API**, **Admin portal**, **Merchant portal**, **Checkout portal**, **Fake Rails portal** and **Object storage daemon** must read **Reachable** with HTTP status 200. **Environment flags** shows the deployment name and that this is a testing server.",
          "Read the binary list in step 1. `core-rs` owns the database and keys and runs the background workers (`core-rs serve (serve)`, `core-rs config (validate)`); `admin-edge`, `merchant-edge` and `checkout-edge` are the HTTP front doors; `fake-rails-rs` is the pretend bank and `fake-rails-load` its load generator. The rest provide backup, encrypted file storage, WAL fetching, deployment control and load testing; shared helpers live in `pg-edge` and `pg-http`.",
          "Return to this step and press **Check Now** beside **All deployed services answer health probes** (`v3-stack-health`). It calls the Admin, Merchant and Checkout edge `/health` endpoints, Fake Rails `/health`, the Sandbox overview, the object-storage summary and the backup overview. Every expected line must report ok, `status=ok` and the service name.",
          "In the same **Check Now** section, press **Check Now** beside **All four portals answer HTTP 200** (`area-a17-portals`). It fetches the Admin, Merchant, Checkout and Fake Rails portal HTML pages and confirms each answers HTTP 200.",
          "Tick the tester confirmation when you have seen the probes and both checks pass. If a check fails, stop and tell the test-server operator which named service is not answering before continuing.",
        ],
      },
      {
        kind: "callout",
        tone: "info",
        title: "What this step does not test yet",
        text: "The schema gate (the startup check that refuses to serve when database migrations do not match the code), the execution-plane fence that separates Live and Sandbox data, and mTLS client-certificate identity between services are real protections. They are verified deliberately in Chapter 13, so you only confirm here that the services are switched on.",
      },
    ],
    behindTheScenes: [
      "Admin, Merchant and Checkout edges expose a public `/health` endpoint that returns `status: ok` and their service name without needing a login.",
      "The Admin edge reaches the Sandbox core through its own connection; the Sandbox overview returns `plane: SANDBOX`, a ready reference catalog and Fake Rails reachability. The Live and Sandbox cores are separate processes with separate databases.",
      "The object-storage summary comes from the encrypted vault over mTLS, and the backup overview reports the backup daemon, WAL archive health and the local catalog.",
      "The UAT Studio server probes these URLs itself; the browser never receives product credentials or secrets, and the probe output only contains redacted URLs and HTTP status codes.",
    ],
    checks: [
      {
        id: "v3-stack-health",
        kind: "system",
        verifierId: "v3-stack-health",
        label: "All deployed services answer health probes",
        description:
          "Checks Admin, Merchant and Checkout edge health, Fake Rails health (SANDBOX, ready), Sandbox overview, object-storage health and backup overview.",
        expected:
          "Every health endpoint answers HTTP 200 with status ok; Fake Rails reports executionPlane SANDBOX and ready true; Sandbox reference is ready; object-storage health.ok and backup configured/healthy/WAL flags are true.",
      },
      {
        id: "area-a17-portals",
        kind: "system",
        verifierId: "area-a17-portals",
        label: "All four portals answer HTTP 200",
        description: "Fetches the Admin, Merchant, Checkout and Fake Rails portal roots.",
        expected: "Each portal answers HTTP 200 with HTML.",
      },
    ],
    confirmations: [
      {
        id: "conf-all-services-listed",
        label: "I saw the 10 binary packages (11 targets) listed and every service probe reached its service.",
      },
      {
        id: "conf-schema-plane-mtls-later",
        label: "I understand the schema gate, execution-plane fence and mTLS isolation are tested in Chapter 13, not here.",
      },
    ],
    failureHints: [
      {
        symptom: "A probe in **Live environment diagnostics** reads **Unreachable** or HTTP 503.",
        fix: "Tell the test-server operator which named service failed; do not continue until its `/health` answers. For a wrong URL, compare the addresses in **Glossary & Environment** with the links on Journey Home.",
      },
      {
        symptom: "Fake Rails health says ready=false or executionPlane is missing.",
        fix: "The pretend bank is not ready on the Sandbox plane. Ask the operator to check the Fake Rails service; do not start a payment.",
      },
      {
        symptom: "**v3-stack-health** fails on backup or object storage while the edges are healthy.",
        fix: "Use the observed line in the result to name the failed daemon (backup daemon, WAL archive or object-storage vault) and stop; those services affect later chapters.",
      },
    ],
    engineeringReference: {
      title: "Startup and health reference",
      lines: [
        "Covered surface labels: binaries `core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`; CLI groups `core-rs serve (serve)` and `core-rs config (validate)`; crates `pg-edge`, `pg-http`.",
        "Server-side checks: `v3-stack-health` calls `GET /health` on `UAT_ADMIN_API`, `UAT_MERCHANT_API`, `UAT_CHECKOUT_API`, `GET /health` on the Fake Rails portal origin, `GET /api/v1/admin/sandbox/overview`, `GET /api/v1/admin/object-storage/summary` and `GET /api/v1/admin/system/backups/overview`; `area-a17-portals` fetches the four portal roots.",
        "CLI equivalents (read-only): `core-rs config validate` and `core-rs routes check`; deployment state is inspected with `pgctl status` or `pgctl verify` by the operator.",
        "Ports and binaries: `core-rs` serves Live and Sandbox loops on separate databases; edges bind loopback API ports 4101/4102/4103; Fake Rails answers on its portal origin; object storage and backup daemons use mTLS.",
      ],
    },
  },

  "act01-s02": {
    shape: "Form Walkthrough",
    estimatedMinutes: 12,
    whatThisIs:
      "Three different people sign in to three different web apps on this test server. A staff member uses the Admin portal to operate the platform. A shop owner uses the Merchant portal to manage payment links and wallets. A tester uses the Fake Rails portal to inspect and control the pretend bank. You will sign in once to each portal and learn where a first-day tester gets each account. This step's title also names invitations, password reset and logout revocation; those flows belong to Chapter 3, while here you only learn the sign-in accounts and the six-digit email/SMS code mechanism for accounts that require MFA.",
    whyItMatters:
      "Admin and Merchant sign-in failures are the most common source of confusion: the wrong portal rejects the right password, dev accounts have MFA off while seeded accounts require a code, and the Fake Rails tester account is not a staff account at all. Knowing which account goes with which portal keeps every later chapter reproducible and keeps passwords out of the browser and notes.",
    setupByHand: [
      {
        kind: "paragraph",
        text: "Ask the test-server owner or operator privately for the shared development password (`DEV_PASSWORD` in the deployment environment) and the Fake Rails tester password (`FAKE_RAILS_ADMIN_PASSWORD`). Never paste a password or code into UAT Studio, this page's notes, a screenshot or a saved file.",
      },
      {
        kind: "bullets",
        items: [
          "Use three isolated browser sessions, for example three separate browser profiles/containers (or three different browsers), so the three portals each keep their own login session and cookies.",
          "Find the portal URLs in UAT Studio **Glossary & Environment → Portal links**: on this test server Admin is `http://127.0.0.1:8080`, Merchant is `http://127.0.0.1:8085`, Checkout is `http://127.0.0.1:8083` and Fake Rails is `https://127.0.0.1:8447`.",
          "For Fake Rails, accept the internal self-signed certificate warning on the test host.",
        ],
      },
      {
        kind: "table",
        caption: "First-day portal accounts",
        headers: ["Portal", "Account", "Where the password comes from", "MFA"],
        rows: [
          ["Admin", "`dev-admin@payment-gateway.local` (COMPLIANCE, maker+checker)", "`DEV_PASSWORD`", "Off for dev accounts"],
          ["Admin (second person)", "`dev-checker@payment-gateway.local` (MLRO, maker+checker)", "`DEV_PASSWORD`", "Off"],
          ["Merchant practice shop", "`dev-merchant@payment-gateway.local` (MERCHANT_ADMIN on Development Test Merchant)", "`DEV_PASSWORD`", "Off"],
          ["Fake Rails tester", "`tester_admin` (username prefilled)", "`FAKE_RAILS_ADMIN_PASSWORD`", "None (portal is config-defined)"],
        ],
      },
    ],
    optionalDataLab: [],
    walkthrough: [
      {
        kind: "terms",
        termIds: ["admin-portal", "merchant-portal", "fake-rails-portal", "six-digit-code"],
      },
      {
        kind: "numbered",
        items: [
          "**Admin portal:** open `http://127.0.0.1:8080/login` (or the Admin URL in **Glossary & Environment**). The page is **Admin Back Office** with fields **Email or phone**, **Password** and button **Login**. Sign in as `dev-admin@payment-gateway.local` with the shared development password. No code is requested for this dev account; you land on **Dashboard** at `/dashboard`.",
          "If a staff account has MFA on, the same login shows **MFA code** (six digits), **Verify**, **Resend code** and **Back** instead of signing you in. There is no authenticator-app flow: it is a six-digit email/SMS code valid five minutes, with resend cooldown and a try limit. All first-day dev and UAT fixture accounts have MFA off; Chapter 3 covers MFA-on accounts, invitations, password reset and logout revocation.",
          "To preview the email code screen, ask the operator to enable MFA for a test account. The six-digit email code arrives in the local mail sink inbox: open `http://uat.pg.lan:8448/mail/` with the same UAT basic-auth credentials, or `http://127.0.0.1:1080/` on the test host. SMS requires an operator-configured provider.",
          "**Merchant portal:** in a second isolated browser session open `http://127.0.0.1:8085/login`. The card is **Merchant Portal** with subtitle **Sign in to continue**, fields **Email** and **Password**, and button **Login** (also **Login With Google**, **Create Account** and **Forgot password?**). Sign in as `dev-merchant@payment-gateway.local` with the same password; you land on `/portal/dashboard`. If MFA is on, the page shows **Verification Code**, **Verify**, **Resend Code** and **Back**.",
          "**Fake Rails portal:** in a third isolated browser session open `https://127.0.0.1:8447/login`. The card is **Sign in to the tester portal** with **Username** (prefilled `tester_admin`), **Password** and button **Sign in**. Enter the Fake Rails tester password from the operator. There is no MFA; the portal account is configured by the deployment, not in the staff `users` table. The portal shows the **SANDBOX** execution plane and its emulated provider dashboard.",
          "**Where the accounts come from:** non-production deploy stages create them. `core-rs admin dev-users` makes `dev-admin@payment-gateway.local`, `dev-checker@payment-gateway.local` and `dev-merchant@payment-gateway.local` with `DEV_PASSWORD`; the practice shop is **Development Test Merchant** with the **Development Store** app. `core-rs admin seed-uat` upserts `uat.datalab@pg.dev`, `uat.operator@pg.dev`, `uat.verifier@pg.dev` and `uat.caseb.owner@uat.local` using root-owned `LoadCredential` secrets; baseline staff accounts stay INVITED with MFA required for Chapter 3.",
          "Confirm each portal showed its landing page and no screen asked for a TOTP/authenticator code. Return to this UAT Studio step, scroll to **Check Now**, and press **Check Now** for **Admin edge session returns an authenticated staff principal** (`v3-admin-session`) and **Staff directory lists the seeded operator fixture with expected authorities** (`area-a15-users`); both should report PASSED. Keep the browser sessions open.",
        ],
      },
      {
        kind: "callout",
        tone: "warning",
        title: "MFA is a six-digit email/SMS code, not TOTP",
        text: "There is no authenticator-app flow. Accounts with MFA on receive a six-digit code by email and/or SMS with a five-minute lifetime, five attempts and a 15-minute lock; resending invalidates the previous challenge. If neither email nor SMS is configured, login or MFA refuses with 503 NO_DELIVERY_CHANNEL rather than pretending to send a code.",
      },
    ],
    behindTheScenes: [
      "Admin login calls `POST /api/v1/admin/auth/login` with `{identifier, password}`. If MFA is required it returns `{mfaRequired: true, challengeId, deliveryChannels, destinationMasked}` with no session token; `POST /api/v1/admin/auth/mfa` with `{challengeId, code}` completes sign-in.",
      "Merchant login uses `POST /api/v1/merchant/auth/login` and `POST /api/v1/merchant/auth/mfa/verify`. Merchant login fails closed with 503 AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED when communication email is not configured.",
      "The sign-in, session-token and MFA challenge logic lives in the `pg-domain-auth` crate; shared rate-limit and edge state uses the `pg-redis` crate.",
      "Fake Rails login calls `POST /portal-api/auth/login` with `{username, password}`, sets the revocable HttpOnly `fake_rails_session` cookie and returns a CSRF token; portal roles separate read-only testers from admins who can mutate or approve transactions.",
      "The auth rules cover the pages `/login` on `admin-front` (`Admin Back Office`), `/login` on `merchant-front` (`Merchant Portal`) and `/login` on `fake-rails-front` (`Sign in to the tester portal`). Exact page labels: `admin-front /login — Admin Back Office`; `merchant-front /login — Merchant Portal`; `fake-rails-front /login — Sign in to the tester portal`.",
    ],
    checks: [
      {
        id: "v3-admin-session",
        kind: "system",
        verifierId: "v3-admin-session",
        label: "Admin edge session returns an authenticated staff principal",
        description: "Calls `/api/v1/admin/auth/me` with the server-held verifier account.",
        expected: "HTTP 200 with an authenticated staff principal.",
      },
      {
        id: "area-a15-users",
        kind: "system",
        verifierId: "area-a15-users",
        label: "Staff directory lists the seeded operator fixture with expected authorities",
        description: "Checks the users list and `uat.operator@pg.dev` staff record and authorities.",
        expected: "Users list answers HTTP 200 and uat.operator@pg.dev is OPERATOR with 8 authorities, no compliance-scope access and no wildcard.",
      },
    ],
    confirmations: [
      {
        id: "conf-signed-in-three-portals",
        label: "I signed in to Admin (/login), Merchant (/login) and Fake Rails (/login) with the correct account for each.",
      },
      {
        id: "conf-no-totp",
        label: "I read that MFA is a six-digit email/SMS code with a five-minute lifetime, not an authenticator-app TOTP code; all first-day accounts have MFA off and the MFA-on screen is exercised in Chapter 3.",
      },
      {
        id: "conf-no-secrets-stored",
        label: "I did not paste any password or code into UAT Studio, notes, chat or screenshots.",
      },
    ],
    failureHints: [
      {
        symptom: "Admin login says the credentials are invalid although the shared password works elsewhere.",
        fix: "Check you used the Admin portal (`:8080/login`) and the exact account email. Repeated failures are rate-limited (default 10 attempts per 15 minutes).",
      },
      {
        symptom: "Merchant login returns 503 AUTH_MAINTENANCE_EMAIL_NOT_CONFIGURED.",
        fix: "The deployment has no communication email configured; ask the operator to configure email for the non-production server.",
      },
      {
        symptom: "A seeded Live baseline account refuses login or demands MFA with no code.",
        fix: "Those accounts are INVITED with no password for Chapter 3's invitation flow. For first-day sign-in use `dev-admin@payment-gateway.local` and `dev-merchant@payment-gateway.local` with `DEV_PASSWORD`.",
      },
      {
        symptom: "Fake Rails login rejects `tester_admin`.",
        fix: "Use the deployment's `FAKE_RAILS_ADMIN_PASSWORD` for `tester_admin`. If the operator configured named `FAKE_RAILS_PORTAL_USERS` entries instead, ask the operator which username and password to use; the portal does not list those accounts. The account is not in the admin staff directory.",
      },
      {
        symptom: "MFA code says expired or too many attempts.",
        fix: "Codes last five minutes and allow five attempts; press **Resend code** to supersede the old challenge, or ask the operator to check the mail sink.",
      },
      {
        symptom: "Check Now `v3-admin-session` or `area-a15-users` does not report PASSED.",
        fix: "Read the observed lines in the result. `v3-admin-session` calls Admin `/api/v1/admin/auth/me` with the server-held verifier account and expects an authenticated staff principal; `area-a15-users` expects `uat.operator@pg.dev` to be OPERATOR with 8 authorities and no compliance wildcard. Confirm you are on the test server's UAT Studio (not a local copy) and tell the operator the failed check id, HTTP status and observed line; do not create or edit staff accounts by hand.",
      },
    ],
    engineeringReference: {
      title: "Authentication surfaces and account provisioning",
      lines: [
        "Exact page labels covered: `admin-front /login — Admin Back Office`; `merchant-front /login — Merchant Portal`; `fake-rails-front /login — Sign in to the tester portal`.",
        "Covered crates: `pg-domain-auth` (login/MFA/session rules) and `pg-redis` (shared edge limiter/cache primitives). Failure boundary: `MFA is a six-digit email/SMS code, not TOTP` — email/SMS 6 digits, 5-minute TTL, 5 attempts, 15-minute lock, max 5 issues per 15 minutes; resend supersedes the previous challenge.",
        "Provisioning: `core-rs admin dev-users` (non-production only; `DEV_PASSWORD`, optional `DEV_ADMIN_EMAIL`, `DEV_CHECKER_EMAIL`, `DEV_MERCHANT_EMAIL`, `DEV_EXTRA_ADMIN_EMAILS`) and `core-rs admin seed-uat` (non-production only; `UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_VERIFIER_PASSWORD`, `UAT_CASE_B_OWNER_PASSWORD`).",
        "Endpoints: `POST /api/v1/admin/auth/login`, `POST /api/v1/admin/auth/mfa`, `GET /api/v1/admin/auth/me`; `POST /api/v1/merchant/auth/login`, `POST /api/v1/merchant/auth/mfa/verify`; `POST /portal-api/auth/login`.",
        "Codes in this step were never printed or stored by UAT Studio; the server-held verifier account signs in only from systemd credentials on the test server.",
      ],
    },
  },

  "act03-s01": {
    shape: "Form Walkthrough",
    estimatedMinutes: 14,
    whatThisIs:
      "The payment gateway platform has two separate worlds: the Live plane and the Sandbox plane. The Admin Sandbox pages control only the Sandbox plane: a practice database, practice merchants and a pretend bank. Here you inspect the Sandbox control center, seed a demo workspace by hand, seed synthetic payment history, and reset a Sandbox merchant and the whole Sandbox environment while proving the Live plane does not move. Data Lab offers optional setup and reset shortcuts for the same work; the real work of testing the controls stays with you.",
    whyItMatters:
      "Practice payments need a known starting workspace, and resets are destructive inside Sandbox. Seeing the isolation banner, the plane badge and the confirmation checklists makes it clear that deleting Sandbox links and test accounts cannot touch Live data, while append-only accounting history stays intact for investigation.",
    setupByHand: [
      {
        kind: "paragraph",
        text: "On a fresh deployment, `payment_gateway_sandbox.merchants` starts with **0 rows** (`payment_gateway_monolith.merchants` is separate). Sandbox merchants are created lazily the first time a merchant uses the Merchant Portal Sandbox (**Development Test Merchant** via `dev-merchant@payment-gateway.local`; its Sandbox row keeps the same merchant ID and usually displays as `Sandbox Merchant <first 8 characters>`) or when Data Lab seeds the lab merchant (**Sandbox Merchant 0192f6a0**, ID `0192f6a0-1111-7111-8111-111111111111`). Admin `/sandbox/merchants` has no \"Create merchant\" button — it only lists merchants that have already entered the Sandbox plane.",
      },
      {
        kind: "paragraph",
        text: "Use the Admin portal session from step 2 (`http://127.0.0.1:8080`) and the Merchant portal session (`http://127.0.0.1:8085`, signed in as `dev-merchant@payment-gateway.local`). In Admin, open **Sandbox & Fake Rails → Sandbox Overview** (`/sandbox/overview`); in Merchant, open **Sandbox Studio (Testing & Training) → Sandbox Overview & Seeder** (page heading **Sandbox Overview**, `/portal/sandbox/overview`).",
      },
      {
        kind: "bullets",
        items: [
          "Before seeding or resetting anything, open the main Admin **Dashboard** (`/dashboard`) in another tab and note its Live totals (for example **Gross Volume** and **Recent attempts**); later you compare them after seeding and resetting to prove Live did not move.",
          "Dialog rules: Admin **Seed sandbox demo workspace** and **Seed sandbox payment history** require three checklist items (**Sandbox merchant scope verified**, **Demo data behavior understood**, **No Live-data impact confirmed**) and no typed phrase; press **Seed demo** or **Seed history**. Admin **Reset merchant sandbox** requires `RESET` in **Type RESET to confirm** plus **Merchant reset checklist** and **Reset sandbox**; **Reset all sandbox data** requires `RESET SANDBOX` in **Type RESET SANDBOX to confirm** plus **Reset sandbox checklist** and **Reset sandbox**. The Merchant portal **Seed demo workspace** button seeds immediately with no checklist, and **Reset my sandbox data** opens **Reset my sandbox data?** with a **Reset** button.",
          "Optional Data Lab shortcuts (each opens `/data-lab?action=<id>`): press **Preflight** until **Preflight · PASSED**, type the exact phrase under **Type exactly:** into **Type the exact confirmation phrase**, press **Run action**, and read the **Result** box. `dl-sbx-seed-demo` / `dl-sbx-seed-history` / `dl-sbx-reset-merchant` target the fixed lab merchant **Sandbox Merchant 0192f6a0** (`0192f6a0-1111-7111-8111-111111111111`), not Development Test Merchant; a shortcut replaces the matching by-hand dialog step. If **Result · Run failed**, follow the act03-s01 failure hint; do not assume the shortcut ran.",
        ],
      },
    ],
    optionalDataLab: [
      {
        actionId: "dl-sbx-seed-demo",
        label: "Seed Sandbox demo workspace (funded wallet, application, links, POS, token)",
        note: "Optional setup shortcut targeting Sandbox Merchant 0192f6a0 (id 0192f6a0-1111-7111-8111-111111111111). It creates or refreshes that lab merchant's wallet, application, three fixed links, POS terminal and token; it never starts or pays a link.",
      },
      {
        actionId: "dl-sbx-seed-history",
        label: "Seed Sandbox multi-day payment history",
        note: "Optional setup shortcut targeting Sandbox Merchant 0192f6a0; adds synthetic Sandbox payment rows for that lab merchant and requires its demo workspace first.",
      },
      {
        actionId: "dl-sbx-reset-merchant",
        label: "Reset one Sandbox merchant workspace",
        note: "Optional cleanup shortcut targeting Sandbox Merchant 0192f6a0. Deletes that lab merchant's Sandbox wallets, applications, links, payments and test accounts and keeps Sandbox journal history.",
      },
      {
        actionId: "dl-sbx-reset-global",
        label: "Reset global Sandbox environment",
        note: "Optional cleanup shortcut for every Sandbox merchant plus object storage and Fake Rails defaults; never touches Live.",
      },
    ],
    walkthrough: [
      {
        kind: "terms",
        termIds: ["data-lab", "sandbox-studio", "merchant-application", "api-token", "live-mirror", "authority", "lyd", "clearing"],
      },
      {
        kind: "numbered",
        items: [
          "On **Sandbox & Fake Rails Health** (`/sandbox/overview`), confirm the page badge reads **SANDBOX**. In **Execution plane**, **Plane** is **SANDBOX**, **Allow Fake Rails** is **Yes**, and **Live sync revision** shows the current counter. In **Provider readiness**, **Fake Rails** is **Reachable** and **Reference catalog** is **Ready**.",
          "Read the **Sandbox plane health** tiles: **Sandbox merchants**, **Wallets**, **Applications**, **Payment links**, **Attempts**, **Active test tokens**, **Reference catalog** and **Rails / gateways / routes**. **Control center** links to **Fake Rails accounts & clearing**, **Sandbox merchants** and **Audit logs**.",
          "**Seed the practice workspace by hand:** in the Merchant portal open **Sandbox Studio (Testing & Training) → Sandbox Overview & Seeder** (page heading **Sandbox Overview**, `/portal/sandbox/overview`) and press **Seed demo workspace**; it seeds immediately with no dialog and the toast is **Sandbox demo workspace is ready**. This lazily creates the practice merchant's Sandbox row (same merchant ID; usually `Sandbox Merchant <first 8 characters>`) with a funded wallet, an application and three fixed links.",
          "The seed creates or refreshes a wallet named **Sandbox Primary LYD Wallet** (topped up to `500.0000` LYD if below), three fixed links for `125.0000`, `1500.0000` and `25000.0000` LYD, a **POS terminal** and a one-time API token. Never paste that token into notes or UAT Studio. Admin can also seed from **Sandbox Merchants** row **Actions** → **Seed demo workspace** (dialog **Seed sandbox demo workspace**, three checklist items, submit **Seed demo**, toast **Sandbox demo workspace ready**).",
          "**Inspect it in Admin:** open **Sandbox & Fake Rails Health** (`/sandbox/overview`) and find the new row in **Recent sandbox merchants**; that table has only an **Open** button and no row Actions menu. Press **Merchants** (or open **Sandbox Merchants** at `/sandbox/merchants`), search for the row and press **Open** to reach `/sandbox/merchants/:id`.",
          "**Know the containers:** the **Sandbox Merchants** list row **Actions** menu has **Open**, **Seed demo workspace**, **Seed 20 payments**, **Reset sandbox**, **Copy merchant ID** and **Copy summary**. The `/sandbox/merchants/:id` page header has **Refresh**, **Copy summary**, **Seed demo**, **Seed history** and **Back** — no Reset button. Single-merchant Reset is only on the list row **Actions** → **Reset sandbox**; full-plane Reset is only on `/sandbox/overview` header (**Reset all sandbox data**).",
          "**Seed payment history by hand:** open the **Sandbox Merchants** row **Actions** → **Seed 20 payments**, or on `/sandbox/merchants/:id` press **Seed history**. In dialog **Seed sandbox payment history** tick the three checklist items, submit **Seed history**, and confirm toast **Sandbox history created**. The rows are synthetic Sandbox payments and attempts, not proof of a provider payment.",
          "**Reset one merchant by hand:** on **Sandbox Merchants** open the row **Actions** → **Reset sandbox** to open dialog **Reset merchant sandbox**. Type `RESET` in **Type RESET to confirm**, tick **Merchant reset checklist**, and press **Reset sandbox** (toast **Merchant sandbox reset**). This deletes that merchant's Sandbox wallets, applications, links, payments, disputes, storage objects and Fake Rails test accounts; Sandbox journal entries and **GL history** are kept.",
          "**Reset the whole Sandbox plane by hand:** on **Sandbox & Fake Rails Health** (`/sandbox/overview`) press **Reset all sandbox data**. In dialog **Reset all sandbox data**, type `RESET SANDBOX` in **Type RESET SANDBOX to confirm**, tick **Reset sandbox checklist**, and press **Reset sandbox** (toast **All sandbox workspaces reset**). It resets every Sandbox merchant, clears Sandbox object storage and resets Fake Rails accounts; Live is never touched.",
          "**Prove isolation:** switch to the Live **Dashboard** (`/dashboard`) tab, reload it, and compare with your earlier notes; Live totals must not move. Sandbox figures live on **Sandbox & Fake Rails Health**, **Sandbox Merchants** and Admin **Sandbox Live Mirror → Sandbox Dashboard**; the amber banner **Sandbox execution plane** explains that only `payment_gateway_sandbox` is read or written.",
          "**Prove the check fails then passes:** after a reset press **Check Now** beside **Sandbox demo workspace is seeded** (`v3-sandbox-demo-workspace`); it fails. Re-seed the demo workspace and press **Check Now**; it passes. Then run **Sandbox Fake Rails control is on the Sandbox plane** (`area-a12-fake-rails`) and confirm the 20 rails/scenarios.",
          "**Leave a ready workspace:** if you tested either reset, finish by re-seeding the same merchant — the practice merchant (`dev-merchant@payment-gateway.local`) on By-Hand, or **Sandbox Merchant 0192f6a0** if you used Data Lab shortcuts — so `act07-s02` starts with a ready Sandbox workspace.",
        ],
      },
    ],
    behindTheScenes: [
      "The Admin edge sends `/api/v1/admin/sandbox/*` requests to the Sandbox core, which uses the separate `payment_gateway_sandbox` database. The `system_execution_plane` row records `SANDBOX` and a sync revision; Live requests use the Live core and database.",
      "Seeding calls the Sandbox seed endpoint for the chosen merchant. It creates the wallet, application with three fixed links, POS terminal and one-time Sandbox token in one flow, and is idempotent for the fixed links so repeated seeding refreshes rather than duplicating them.",
      "Resetting runs inside a transaction that deletes Sandbox wallets, applications, links, attempts, disputes and test accounts, then cleans object-storage objects and resets the matching Fake Rails test accounts. Append-only Sandbox journal entries and GL history are intentionally retained so accounting evidence is not erased.",
      "The **Live sync revision** counter on the Sandbox overview only increases when reference data is copied from Live by the later sync chapter; seeding and resetting do not write to Live.",
    ],
    checks: [
      {
        id: "v3-sandbox-demo-workspace",
        kind: "system",
        verifierId: "v3-sandbox-demo-workspace",
        label: "Sandbox demo workspace is seeded",
        description:
          "Checks Sandbox overview plane/reference/Fake Rails readiness and resolves the seeded demo merchant: optional merchantId, else dev-merchant's Sandbox merchant (same merchant ID, usually named Sandbox Merchant <first 8 chars>) when present, else lab merchant Sandbox Merchant 0192f6a0. Reports the verified merchant ID and name.",
        expected:
          "Plane SANDBOX with reference.ready and fakeRails.ok true; the verified merchant has at least 1 LYD wallet, 1 application and 3 payment links, and evidence names its merchant ID and name.",
      },
      {
        id: "area-a12-fake-rails",
        kind: "system",
        verifierId: "area-a12-fake-rails",
        label: "Sandbox Fake Rails control is on the Sandbox plane",
        description: "Checks Sandbox overview plane SANDBOX and the 20 seeded provider rails/scenarios.",
        expected: "Overview plane SANDBOX with reference ready and 20 rails; scenarios list contains 20 rail entries.",
      },
    ],
    confirmations: [
      {
        id: "conf-saw-plane-badge",
        label: "I saw the SANDBOX plane badge, Reference catalog Ready and Fake Rails Reachable on Sandbox & Fake Rails Health.",
      },
      {
        id: "conf-seeded-and-reset",
        label: "I seeded the demo workspace and history, tested reset (by hand through the dialogs/checklists or through the optional Data Lab shortcuts with their exact phrases), verified the resulting Sandbox state, and re-seeded the same merchant (the practice merchant on By-Hand or Sandbox Merchant 0192f6a0 on Data Lab) so act07-s02 starts ready.",
      },
      {
        id: "conf-live-unchanged",
        label: "I compared the Live Dashboard before and after and its figures did not move.",
      },
      {
        id: "conf-token-not-stored",
        label: "I did not paste the one-time Sandbox API token into notes, chat or UAT Studio.",
      },
    ],
    failureHints: [
      {
        symptom: "`v3-sandbox-demo-workspace` fails with `links=0` or `wallets=0` for every merchant it reports.",
        fix: "Seed the demo workspace by hand: Merchant portal **Sandbox Studio (Testing & Training) → Sandbox Overview & Seeder** (page **Sandbox Overview**, `/portal/sandbox/overview`) → **Seed demo workspace** for the practice merchant (its Sandbox row usually shows `Sandbox Merchant <first 8 characters>`), or Admin **Sandbox Merchants** row **Actions** → **Seed demo workspace** (dialog checklist) for an existing row. Data Lab `dl-sbx-seed-demo` targets the separate lab merchant **Sandbox Merchant 0192f6a0**. Either path satisfies the check because it auto-resolves the seeded merchant and reports the verified ID and name; leave the optional `merchantId` field blank unless you want to check one specific merchant. Then press **Check Now** again.",
      },
      {
        symptom: "**Sandbox Merchants** (`/sandbox/merchants`) is empty on a fresh server and there is no Create merchant button.",
        fix: "Expected on a fresh deployment: `payment_gateway_sandbox.merchants` starts with 0 rows and Admin only lists merchants that already entered the Sandbox plane. Sign in to the Merchant portal as `dev-merchant@payment-gateway.local`, open **Sandbox Studio (Testing & Training) → Sandbox Overview & Seeder** (page heading **Sandbox Overview**, `/portal/sandbox/overview`) and press **Seed demo workspace**; this lazily creates the practice merchant's Sandbox row (same merchant ID, usually displayed as `Sandbox Merchant <first 8 characters>`). Alternatively use Data Lab `dl-sbx-seed-demo` to create the fixed lab merchant **Sandbox Merchant 0192f6a0**. Never edit database rows to add a merchant.",
      },
      {
        symptom: "**Sandbox Merchants** still lists a merchant with 0 wallets after Reset sandbox or Reset all sandbox data.",
        fix: "Expected: reset clears the workspace (wallets, applications, links, payments, disputes, storage objects and Fake Rails test accounts) and retains the Sandbox merchant envelope plus append-only journal and GL history, so the row remains with zero counts and you can re-seed it. Only a fresh deployment or clean Sandbox DB starts with 0 merchant rows; do not delete rows by hand.",
      },
      {
        symptom: "The `/sandbox/merchants/:id` detail page has no Reset button.",
        fix: "By design: the detail page header has **Refresh**, **Copy summary**, **Seed demo**, **Seed history** and **Back**. Single-merchant Reset (`RESET`) is on `/sandbox/merchants` row **Actions** → **Reset sandbox** (dialog **Reset merchant sandbox**); full-plane Reset (`RESET SANDBOX`) is on the `/sandbox/overview` header (**Reset all sandbox data**).",
      },
      {
        symptom: "The Admin Sandbox Overview reports plane not SANDBOX or Fake Rails Unavailable.",
        fix: "Stop before any reset or seed. Tell the operator the Sandbox core or Fake Rails health is down; check the Sandbox overview page for the exact status.",
      },
      {
        symptom: "Reset button does nothing or the server rejects the reset.",
        fix: "Type the phrase exactly (`RESET` for a merchant, `RESET SANDBOX` for global) and tick every checklist item that is shown; the server validates both.",
      },
      {
        symptom: "The Sandbox API token disappeared after closing the dialog.",
        fix: "The seed endpoint shows the token once for safety. Seed again only if you need a fresh token; never store it in notes.",
      },
      {
        symptom: "Live Dashboard totals changed after seeding or resetting Sandbox.",
        fix: "Stop and report a plane-isolation defect to the operator immediately: Sandbox seeding and resets must never move Live figures. Reload the Live Dashboard once to be sure, then note the exact field names, before/after values and time. Do not reset anything else or edit database rows by hand.",
      },
      {
        symptom: "A Data Lab action in act03-s01 shows **Result · Run failed** after **Preflight · PASSED**.",
        fix: "Read the error code, step and message in the failed Result box and note the log id. If it says `PREFLIGHT_REQUIRED` or `PREFLIGHT_FAILED`, press **Preflight** again, fix any failed check, then retry Run once. For any other error, or if **Run succeeded** is missing the expected data (for example a token or seeded workspace count), stop and tell the operator the action id, confirmation phrase used, error code/step/message and log id; do not repeat a destructive seed/reset blindly or edit database rows. If the action reports success, verify the Sandbox state with Check Now before continuing.",
      },
      {
        symptom: "Preflight fails for a Data Lab action in act03-s01.",
        fix: "Read the failed check code and detail: `CREDENTIALS_PRESENT` or `ADMIN_LOGIN` means the server's Data Lab credential or Admin sign-in is missing or broken; `SANDBOX_PLANE` means the target database did not report SANDBOX; `FAKE_RAILS_REACHABLE` means the Sandbox Fake Rails control is down; `API_CONTRACT` means the Sandbox endpoint contract did not match. Retry **Preflight** once; if it still fails, stop and give the operator the action id, check code and detail. Never press **Run action** before **Preflight · PASSED**.",
      },
      {
        symptom: "Check Now `area-a12-fake-rails` fails.",
        fix: "Read the observed lines in the result: it expects Sandbox overview plane SANDBOX, reference ready, Fake Rails reachable and the scenarios list to contain 20 rail entries. If Fake Rails is unavailable or the count is wrong, do not seed or reset to force a pass; tell the operator the failed check id and observed line.",
      },
    ],
    engineeringReference: {
      title: "Sandbox control plane and reset semantics",
      lines: [
        "Exact page and dialog labels covered: `admin-front /sandbox/overview — Sandbox & Fake Rails Health`; `admin-front /sandbox/merchants — Sandbox Merchants`; `admin-front /sandbox/merchants/:id — tradeName ?? \"Sandbox Merchant\"`; `admin-front inline dialog Reset all sandbox data`; `admin-front inline dialog Seed sandbox demo workspace`; `admin-front inline dialog Seed sandbox payment history`; `admin-front inline dialog Reset merchant sandbox`.",
        "Data Lab actions covered: `dl-sbx-seed-demo`, `dl-sbx-seed-history`, `dl-sbx-reset-merchant`, `dl-sbx-reset-global`. Each mutation requires the exact confirmation phrase and a passing live preflight: SEED SANDBOX DEMO, SEED SANDBOX HISTORY, RESET SANDBOX MERCHANT, RESET SANDBOX GLOBAL.",
        "Admin API paths used by the dialogs and Data Lab: `GET /api/v1/admin/sandbox/overview`, `GET /api/v1/admin/sandbox/merchants/:id/overview`, `POST /api/v1/admin/sandbox/merchants/:id/seed`, `POST /api/v1/admin/sandbox/merchants/:id/seed-history`, `POST /api/v1/admin/sandbox/reset`, `POST /api/v1/admin/sandbox/global-reset`.",
        "What survives a reset: Sandbox journal entries and GL history are append-only and survive resets; Live tables are not addressed by these routes. The lab merchant id is configured with `UAT_LAB_MERCHANT_ID` (default `0192f6a0-1111-7111-8111-111111111111`); `v3-sandbox-demo-workspace` also auto-resolves dev-merchant's mirrored Sandbox merchant when present and accepts an optional `merchantId`, reporting the verified merchant ID and name.",
      ],
    },
  },

  "act07-s02": {
    shape: "Money Trace",
    estimatedMinutes: 15,
    whatThisIs:
      "Now you are the payer (the person buying from the shop). A shop asks you for **25.000 LYD** and you pay with **Edfali**, a Libyan mobile payment service that confirms a payment with a one-time password. No real money moves: **Fake Rails** is a stand-in bank we run ourselves, playing the part of Edfali. You create the payment link in the practice shop, open the Checkout page, pay with the live Sandbox code, and finish when Checkout shows Payment Complete and a Payment Reference starting `PA-`.",
    whyItMatters:
      "Everything else in this system exists to protect, record or settle what you are about to do. One successful Sandbox sale gives you a real reference number that you can trace through the merchant portal, the pretend bank and the accounting records in the next step.",
    setupByHand: [
      {
        kind: "paragraph",
        text: "Use the Merchant portal session from step 2 (`http://127.0.0.1:8085`) signed in as the practice shop `dev-merchant@payment-gateway.local`. Keep a separate payer tab ready for the Checkout page; the payer does not sign in.",
      },
      {
        kind: "paragraph",
        text: "**Preflight the practice merchant scope:** in this step's **Check Now** section, press **Check Now** beside **Practice merchant Sandbox link preflight** (`v3-dev-merchant-scope`). It must report PASSED with `appScopeIds=[]`. If it fails, the non-production deploy setting `DEV_MERCHANT_UNSCOPED=true` is not applied yet; ask the operator to enable it and run the dev-users bootstrap, then sign in to the Merchant portal again before pressing **Create link**.",
      },
      {
        kind: "numbered",
        items: [
          "Open **Sandbox Studio (Testing & Training) → Sandbox Checkout Links** (`/portal/sandbox/links`). The page title is **Sandbox Checkout Links** with badge **SANDBOX**; the amber banner explains that the page reads and writes `payment_gateway_sandbox` only and has an **Exit sandbox** button. Press **Create link**.",
          "In modal **Create sandbox payment link** → **Link details**, choose **Application** `Sandbox Store & Employee Training`. If the list is empty or lacks that name, close the modal, open Merchant **Sandbox Studio → Sandbox Overview & Seeder** (page heading **Sandbox Overview**, `/portal/sandbox/overview`), press **Seed demo workspace**, then reopen **Create link**. Enter **Title** `First UAT Test`, **Description** `First UAT Test`, **Amount** `25.000`.",
          "Leave **Currency** `LYD`, **Fee bearer** `MERCHANT ABSORBS`, **Infinite use** unchecked, **Max uses** `1` and **Allowed rails** blank (empty means all rails). Press **Create**. The modal closes with toast **Payment link created**; in the new row's action menu press **Copy checkout URL** (toast **Copied**). The link key starts `sbx_` and the URL ends `/pay/<sbx_…>`.",
        ],
      },
      {
        kind: "bullets",
        items: [
          "Local checkout-URL prerequisite: the Merchant portal's **Copy checkout URL** uses its build-time `VITE_CHECKOUT_BASE_URL`. On this test server open the copied path `/pay/<sbx_…>` under the Checkout portal URL from **Glossary & Environment → Portal links** (`http://127.0.0.1:8083`); if the copied address shows the Merchant portal origin (`:8085`), replace that origin with the Checkout base and never open `/pay/...` on the Merchant portal.",
        ],
      },
      {
        kind: "callout",
        tone: "info",
        title: "If Create link refuses with APP_SCOPE_VIOLATION",
        text: "The practice shop's login token is normally scoped to its Live application, while a Sandbox workspace has its own application id. On the test server the deploy setting `DEV_MERCHANT_UNSCOPED=true` clears that scope restriction so the practice shop can create custom Sandbox links. If Create link returns 403 `APP_SCOPE_VIOLATION` for the Sandbox application, stop and ask the operator to enable that approved non-production setting and run the deploy bootstrap; do not change scope rules by hand. The fixed seeded links are `125.0000`, `1500.0000` and `25000.0000` LYD, so they cannot replace this `25.000` LYD exercise.",
      },
    ],
    optionalDataLab: [],
    walkthrough: [
      {
        kind: "terms",
        termIds: [
          "payer",
          "checkout",
          "payment-link",
          "sbx-link",
          "payment-attempt",
          "attempt-reference",
          "otp",
          "sandbox-test-assistant",
          "edfali",
          "lyd",
          "sandbox-studio",
        ],
      },
      {
        kind: "numbered",
        items: [
          "Open the copied checkout URL in the payer tab. The page is the Checkout portal page `/pay/:linkKey` (no page heading). At the top is **Payment Summary**; under **Choose Payment Method**, choose **Edfali** (subtitle **One-time code**). Enter `0912345678` in **Mobile number**, check **Amount Charged** shows `25.000 LYD`, and press **Pay Now**.",
          "A screen titled **Enter Verification Code** appears with **One Time Password**, **Resend Code** (after 60 seconds) and **Verify & Pay**. Open the **Sandbox Test Assistant** helper, section **Live OTP & Simulator** (**Live generated OTP / confirmation secret for this attempt**). Either press **Auto-fill & confirm OTP (<otp>)** or type the displayed code into **One Time Password** and press **Verify & Pay**.",
          "**Important:** normal Edfali OTPs are generated per transaction and shown in the **Sandbox Test Assistant**; do not type `1234` on this healthy payment because the bank normally rejects it. (`1234` is used only in the later slow-bank drill's confirm command.) You may press **Test wrong OTP (000000)** to see the **Invalid Code** path first.",
          "When the payment succeeds, the page shows the **Payment Receipt** with badge **Payment Complete**, the **Payment Reference** (`PA-` followed by characters) and **Return To Merchant**. Copy that `PA-…` reference and keep it for the next steps.",
          "Return to this UAT Studio step, paste the `PA-…` reference into the **reference** field of **Check Now** beside **Payment succeeded and journal balanced** (`v3-payment-settled-balanced`) and press **Check Now**. It confirms the Sandbox attempt is SUCCEEDED for `25.0000` LYD, one balanced accounting entry exists for it, and Fake Rails has one captured bank transaction for the same reference.",
          "You do not need to call the API for this by-hand payment. For reference, the public initiate response reports `status: SUCCEEDED` as the INITIATE step outcome while the attempt is still `AWAITING_CUSTOMER`; Checkout reads `/api/v1/pay/<linkKey>/logs/<attemptId>` for the true state.",
        ],
      },
    ],
    behindTheScenes: [
      "On **Pay Now** the platform checks the link (PENDING, not expired, amount and limits, allowed rails), creates a payment attempt in `AWAITING_CUSTOMER`, and asks Fake Rails to send the OTP. Fake Rails creates a held transaction and returns the reference; no money is booked yet and no accounting entry is written.",
      "The Checkout page keeps hidden request identifiers for initiate and confirm so a double-click or retry reuses the same request instead of creating a second attempt. The public API requires callers to send their own idempotency value; the browser generates one per action and keeps it in session storage/memory.",
      "On **Verify & Pay** the platform confirms the OTP with Fake Rails. The pretend bank captures the payment; the platform finalizes the attempt to `SUCCEEDED`, posts one balanced five-line accounting entry and marks the attempt's slot as used in the same transaction. The accounting entry credits the shop's wallet net amount `24.250` LYD (not `25.000`); the next step opens the five lines and shows where to read this on screen.",
      "The platform also writes a payment event in the same transaction. A background delivery only sends a merchant notification if the shop registered an active endpoint and subscribed to the event; otherwise the internal event remains without an outbound delivery.",
      "Money-moving confirm requests are not automatically retried when the bank is slow or returns an error; that safety rule is tested in the slow-bank drill later in the course.",
      "A scoped practice shop can receive 403 APP_SCOPE_VIOLATION on Create link because the Live app id in its scope does not match the Sandbox-created application; the approved non-production deploy setting DEV_MERCHANT_UNSCOPED=true makes the practice shop unscoped for this test server.",
    ],
    checks: [
      {
        id: "v3-dev-merchant-scope",
        kind: "system",
        verifierId: "v3-dev-merchant-scope",
        label: "Practice merchant Sandbox link preflight",
        description:
          "Checks that dev-merchant@payment-gateway.local exists and has empty appScopeIds (DEV_MERCHANT_UNSCOPED=true applied), so Create link can use the Sandbox application.",
        expected:
          "dev-merchant@payment-gateway.local exists with appScopeIds=[] (unscoped); if non-empty, Create link returns 403 APP_SCOPE_VIOLATION until the operator enables DEV_MERCHANT_UNSCOPED=true and re-runs the dev-users bootstrap.",
      },
      {
        id: "v3-payment-settled-balanced",
        kind: "system",
        verifierId: "v3-payment-settled-balanced",
        label: "Payment succeeded and journal balanced",
        description:
          "Looks up the Sandbox attempt by the PA- reference and verifies the attempt, its single balanced accounting entry and the single captured Fake Rails bank transaction.",
        expected:
          "Attempt SUCCEEDED for 25.0000 LYD with an accounting entry; one balanced five-line entry totaling 25.3000 with the platform-held fee accrual memo; one Fake Rails captured transaction with settled amount 25.0000.",
      },
    ],
    confirmations: [
      {
        id: "conf-saw-payment-complete",
        label: "I saw Payment Complete and kept the Payment Reference starting PA-.",
      },
      {
        id: "conf-saw-live-otp",
        label: "I read the live OTP from Sandbox Test Assistant → Live OTP & Simulator (not a guessed 1234).",
      },
      {
        id: "conf-check-passed",
        label: "Check Now confirmed the attempt succeeded and its accounting entry is balanced.",
      },
    ],
    failureHints: [
      {
        symptom: "**Copy checkout URL** copies the Merchant portal address (`:8085/pay/...`) instead of the Checkout portal (`:8083/pay/...`).",
        fix: "The Merchant portal was built without `VITE_CHECKOUT_BASE_URL` and fell back to its own origin. Use the Checkout portal URL from **Glossary & Environment → Portal links** and open `<checkout base>/pay/<sbx_…>`; ask the operator to rebuild the Merchant portal with `VITE_CHECKOUT_BASE_URL` set to the Checkout base so the button copies the right origin.",
      },
      {
        symptom: "Check Now `v3-dev-merchant-scope` fails (`scoped=true` or non-empty appScopeIds).",
        fix: "The practice shop is still scoped to its Live application, so the non-production deploy setting `DEV_MERCHANT_UNSCOPED=true` has not been applied by the dev-users bootstrap. Ask the operator to enable it and run the bootstrap, then sign in to the Merchant portal again and press **Check Now**. Do not change user scope rows by hand.",
      },
      {
        symptom: "Create link returns 403 APP_SCOPE_VIOLATION.",
        fix: "The practice shop is scoped to a Live application. Stop and ask the operator to enable `DEV_MERCHANT_UNSCOPED=true` for this non-production deploy and apply the dev-users bootstrap, then sign in to the Merchant portal again; the fixed seeded links are not `25.000` LYD and cannot substitute, and you must not change scope rules by hand.",
      },
      {
        symptom: "Verify & Pay says Invalid Code.",
        fix: "Use the OTP shown in the Checkout **Sandbox Test Assistant → Live OTP & Simulator**; `1234` is not the general Edfali code. Each attempt has three tries and resend supersedes the previous code.",
      },
      {
        symptom: "Edfali is not listed under **Choose Payment Method**.",
        fix: "In Admin open **Gateways → Routes** (`/routes`) and confirm the Edfali row is **ACTIVE** and **HEALTHY**. Also check the pretend bank's preset: in the Fake Rails portal open **Behaviour → Scenarios & chaos** (`https://127.0.0.1:8447/scenarios`) → **Edit scenario** on **Edfali** → **Rail presets → Healthy baseline** (or run Data Lab **Apply Fake Rails scenarios & chaos preset** with rail `edfali` and preset `healthy`). If the Edfali row in **Gateways → Routes** is not **ACTIVE** and **HEALTHY**, stop and tell the operator; do not edit database rows by hand. If the Edfali row IS **ACTIVE** and **HEALTHY** and Fake Rails IS on Healthy baseline but Edfali is still missing from **Choose Payment Method**, stop and tell the operator too: include your `sbx_…` link key, the Admin **Gateways → Routes** row values and the Fake Rails scenario name; do not change scope or provider routing rules by hand.",
      },
      {
        symptom: "After the correct live OTP and **Verify & Pay**, the Checkout page hangs, shows an error, or stays on **Enter Verification Code**.",
        fix: "Wait up to 30 seconds and read any on-screen error; do not press **Verify & Pay** repeatedly or start a second attempt. Reload the Checkout page (`/pay/<linkKey>`) once: it reads the attempt log and shows the true state. If it still does not show **Payment Complete** and no `PA-…` reference has appeared yet, open the Merchant portal at `http://127.0.0.1:8085/portal/sandbox/payments` (in **Sandbox Studio (Testing & Training)**, the Sandbox payments page): in the **Sandbox payments** table find the newest row whose **Application / link** column shows your `sbx_…` link key; its **Reference** column shows the `PA-…` (use the row actions **Copy reference**). Then open Admin **Sandbox Live Mirror → Sandbox Transactions** (`/sandbox/mirror/transactions`), type that `PA-…` reference into the search box above the **Payment attempts** table (search matches a reference or attempt id, not the `sbx_…` link key) to find the row and read its raw **Status**, then press **Inspect** to see the attempt id in **Transaction detail**. Check Fake Rails **Transactions** (`https://127.0.0.1:8447/transactions`) for the same `PA-…` reference. If the attempt is still waiting and Fake Rails shows the transaction still waiting for approval (the bank has not approved it yet), open Fake Rails **Behaviour → Scenarios & chaos** (`https://127.0.0.1:8447/scenarios`) → **Edit scenario** on **Edfali** → **Rail presets → Healthy baseline**, then **Transactions** → **Inspect** your `PA-…` row → **Manual FSM-safe actions** → **Approve** (toast **Transaction action applied**), then open the payer status page `http://127.0.0.1:8083/pay/status?attempt_token=<paste-PA-…>&reference=<paste-PA-…>` (both placeholders carry the same `PA-…` reference) and press **Check status now** after the 10-second cooldown; this safe question only asks what happened and resolves the attempt. If the page still errors, shows no reference, or Admin/Fake Rails show any other state, stop and tell the operator your `sbx_…` link key, the exact on-screen message and what Admin/Fake Rails show; do not resend confirm, create duplicate attempts or edit database rows.",
      },
      {
        symptom: "The link is expired or cancelled.",
        fix: "Create a fresh link in **Sandbox Checkout Links**; expired links cannot take payment.",
      },
      {
        symptom: "The initiate API reply says SUCCEEDED but the payment is not finished.",
        fix: "That status is the INITIATE step outcome. Read the attempt log (`/api/v1/pay/<linkKey>/logs/<attemptId>`) or the Checkout page to see `AWAITING_CUSTOMER` until Verify & Pay.",
      },
      {
        symptom: "Check Now `v3-payment-settled-balanced` fails with `Sandbox attempt rows for reference=0`.",
        fix: "Paste the exact `PA-…` reference from the Payment Complete receipt (no extra spaces) and confirm you are checking the Sandbox plane on this test server. If the Checkout page did not reach **Payment Complete**, finish the payment or go back to the setup steps above to create a fresh 25.000 LYD link, then repeat walkthrough steps 1–2 to open and pay it and use the new `PA-…` reference. If the receipt did show Payment Complete with this exact reference and Check Now still reports zero attempt rows, stop and tell the operator the check id, reference, link key and time; do not edit rows or post adjustments by hand.",
      },
      {
        symptom: "Check Now `v3-payment-settled-balanced` reports an observed mismatch other than zero attempt rows (attempt status/amount, journal lines, or the Fake Rails row).",
        fix: "Read the observed lines in the result: `attempt status=… amount=…`, `journal entries for the attempt=…`, `journal balanced=… totalDebit=… lines=… fiveLinesMatched=…`, and `Fake Rails row status=… settled=…`. If only the Fake Rails row is missing, confirm the Fake Rails portal is on the Sandbox plane and you used the exact reference, then press **Check Now** once more. If the attempt is not SUCCEEDED for 25.0000 LYD, or the journal/bank lines differ in any way, stop and tell the operator the check id, your `PA-…` reference and the exact observed lines; do not post adjustments or edit database rows by hand.",
      },
    ],
    engineeringReference: {
      title: "Payment initiation, confirmation and money amounts",
      lines: [
        "Exact labels covered: `checkout-front /pay/:linkKey — Payment Summary / Payment Receipt`; failure paths `Initiate response status SUCCEEDED while attempt is AWAITING_CUSTOMER` and `Sandbox Create link returns 403 APP_SCOPE_VIOLATION for scoped dev-merchant`.",
        "Checkout API: `POST /api/v1/pay/<linkKey>/initiate` body `{railCode:\"edfali\", formData:{customer_mobile:\"0912345678\"}, idempotencyKey:\"<8-128 chars>\"}` (returns attemptId, reference PA-…, clientAction SHOW_OTP_FORM); `POST /api/v1/pay/<linkKey>/logs/<attemptId>/confirm` body `{otp, idempotencyKey}`; `GET /api/v1/pay/<linkKey>/logs/<attemptId>` for attempt status.",
        "Money for this 25.000 LYD payment: the attempt captures 25.0000 LYD and the platform posts one balanced five-line entry totaling 25.3000 (the next step opens each line and explains the merchant net of 24.2500). UI shows LYD with 3 decimals; API/DB store 4 decimals.",
        "Devices/behaviour: `MERCHANT_ABSORBS` default; `Fee bearer` options in the dialog are MERCHANT ABSORBS, PAYER SURCHARGE, SPLIT; Edfali rail is `OTP_PULL`; Sandbox Test Assistant reads the live OTP from the Sandbox inspector endpoint; no real money moves on the Sandbox plane.",
      ],
    },
  },

  "act07-s08": {
    shape: "Investigation",
    estimatedMinutes: 15,
    whatThisIs:
      "You are going to follow the same 25.000 LYD Sandbox payment to four places and check that they agree: the shop's own payments list in the Merchant portal, the Admin **Sandbox Live Mirror**, the pretend bank Fake Rails, and the platform's double-entry accounting records (the books). Along the way you will learn why every payment has equal debit and credit sides, why the shop receives the amount minus a commission while the platform's provider cost is recorded separately, and why three decimals appear on screen while the database stores four.",
    whyItMatters:
      "A payment is only trustworthy when the front-end view, the bank's record and the accounting entry all describe the same event with the same amount and the same reference. This four-way check is the pattern you will repeat whenever money moves later in the course.",
    setupByHand: [
      {
        kind: "paragraph",
        text: "Keep the `PA-…` Payment Reference from the previous step, the Merchant portal session, the Admin portal session and the Fake Rails portal session open.",
      },
      {
        kind: "bullets",
        items: [
          "The main Live pages (Admin `/dashboard`, Merchant `/portal/payments`) are Live-only and must not show this Sandbox payment; the Sandbox views are in Admin **Sandbox Live Mirror** and Merchant **Sandbox Studio (Testing & Training)**.",
          "Use the exact `PA-…` reference to search each list; do not rely on the newest row when other test traffic exists.",
        ],
      },
    ],
    optionalDataLab: [],
    walkthrough: [
      {
        kind: "terms",
        termIds: [
          "live-mirror",
          "paid-status",
          "awaiting-action",
          "held-amount",
          "merchant-wallet",
          "commission",
          "gateway-fee",
          "double-entry-ledger",
          "journal-entry",
          "debit-credit",
          "clearing",
          "settlement",
          "invariant-drift",
        ],
      },
      {
        kind: "numbered",
        items: [
          "**The shop:** in the Merchant portal open **Sandbox Studio (Testing & Training) → Sandbox Payments & Ledger** (`/portal/sandbox/payments`). Search your `PA-…` reference and press **Open**; the **Sandbox Payment** detail page shows **Reference**, **Status** (`SUCCEEDED`), **Rail** (`edfali`), **Fee bearer** (`MERCHANT_ABSORBS`), and tiles **Charged** `25.000`, **Settled** `25.000`, **Gateway fee** `0.300`, **Platform commission** `0.750`, **Net to merchant** `24.250`. Open the **Ledger** tab to see the five Sandbox journal lines.",
          "Open **Sandbox Studio → Sandbox Wallets** (`/portal/sandbox/wallets`). On a fresh Sandbox workspace, **Available · LYD** rises by **24.250** (for example `500.000` to `524.250`); press **Open** on the wallet and open its **Ledger** tab to see the wallet's credit line. On a reused test server older historical `MERCHANT_WALLET` accounts may absorb the credit and keep the newest wallet at `500.000`; then **Net to merchant** `24.250` and the Journal entry line `MERCHANT_WALLET` CREDIT `24.250` are authoritative.",
          "**The Live contrast:** open Merchant **Payments** (`/portal/payments`); it lists the Live plane and never this Sandbox payment. Main Merchant `/portal/dashboard` and Admin `/dashboard` are also Live and must not move. For Sandbox figures use Merchant **Sandbox Studio → Sandbox Overview & Seeder** (page heading **Sandbox Overview**, `/portal/sandbox/overview`, tiles **Available balance**, **Settled**, **Gateway fees**, **Net to merchant**) or Admin **Sandbox Live Mirror → Sandbox Dashboard** (`/sandbox/mirror/dashboard`).",
          "**The Admin mirror:** open **Sandbox Live Mirror → Sandbox Transactions** (`/sandbox/mirror/transactions`). The heading is **Transactions**; the amber banner reads **Sandbox execution plane**, **You are editing Sandbox data only. Live pages, money and reports are untouched.**, with **Exit sandbox**. Search your `PA-…` reference; the row shows **`SUCCEEDED`**, `25.000`, and a **Ledger entry** link. Press **Inspect** to open **Transaction detail**, then press **Ledger entry** to open the **Journal entry** drawer.",
          "The **Journal entry** drawer shows **Balanced**, **Σ Debits = Σ Credits**, **Entry ID**, **Reference type**, **Reference**, **Posted at**, **Memo**, **Currency**, and the **Double-entry lines** table with columns **#**, **GL account**, **Currency**, **Debit**, **Credit**, **Totals**. The five lines for this `25.000` LYD payment are `GATEWAY_CLEARING` DEBIT `25.000`; `GATEWAY_FEE_EXPENSE` DEBIT `0.300`; `MERCHANT_WALLET` CREDIT `24.250`; `PLATFORM_INCOME` CREDIT `0.750`; `GATEWAY_FEE_ACCRUAL` CREDIT `0.300`. Debits equal credits at `25.300`; memo **Platform-held confirmation with gateway fee accrual**.",
          "API and PostgreSQL store the same money with four decimals (`25.0000`, `0.3000`, `24.2500`, `0.7500`, `0.3000`, `25.3000`); the UI rounds LYD to three decimals. The Admin header pill **Live ledger invariant drift** (no Solvency label) shows Live drift and links to `/finance/liquidity`.",
          "**The bank:** open Fake Rails at `https://127.0.0.1:8447/transactions` (**Transactions**, table **Transaction log**). Search your `PA-…` reference and press **Inspect**. Status is **Paid** (Fake Rails has no Settled transaction status); **Our reference** equals your `PA-…`, **Amount** `25.0000 LYD`, **Settled amount** `25.0000 LYD`, and **Held amount** may still be populated or empty depending on capture.",
          "Return to UAT Studio and press **Check Now** beside **Same sale agrees across Admin, bank and books** (`v3-four-way-match`) with the `PA-…` reference. It verifies the attempt is SUCCEEDED for `25.0000` LYD with one successful slot, one attempt row on the link, the balanced five-line entry totaling `25.3000` with the fee memo, and exactly one PAID Fake Rails transaction settled `25.0000`.",
        ],
      },
    ],
    behindTheScenes: [
      "Finalization is single-winner: the first confirm to reach the final step claims the attempt, posts the double-entry journal entry and marks the attempt's payment-link slot as used in one database transaction. A second confirm with the same request returns the stored result without posting another entry.",
      "The clearing account `GATEWAY_CLEARING` holds the payer's money while the platform confirms the payment; the merchant's wallet is credited the amount minus the platform commission (`24.2500`), while the platform records its commission income (`0.7500`) and separately accrues the provider's gateway fee expense and accrual (`0.3000`).",
      "The `v3-four-way-match` check is strictly GET-only and compares the same `PA-…` reference across the Admin Sandbox transactions/attempt, the Sandbox journal entries and Fake Rails transactions. The Merchant portal view is your eyes-only confirmation because the UAT server-held identity is a staff verifier identity, not the practice shop.",
      "Main Live dashboards read the Live database through Live endpoints; Sandbox pages and Sandbox Live Mirror read the separate Sandbox database. If the two planes were mixed, a Sandbox test would change Live totals, which is exactly what this step checks against.",
    ],
    checks: [
      {
        id: "v3-four-way-match",
        kind: "system",
        verifierId: "v3-four-way-match",
        label: "Same sale agrees across Admin, bank and books",
        description:
          "Checks the attempt and its link's single attempt row in the Sandbox mirror, the balanced five-line accounting entry, and the single PAID Fake Rails bank transaction for the reference.",
        expected:
          "Attempt SUCCEEDED 25.0000 LYD with attemptGroup.successCount 1; one attempt row on the link; one balanced 5-line entry totaling 25.3000 with the fee memo; one Fake Rails PAID transaction settled 25.0000.",
      },
    ],
    confirmations: [
      {
        id: "conf-merchant-row",
        label: "I found the PA- reference in Merchant Sandbox Payments & Ledger and saw Charged 25.000, Settled 25.000, Gateway fee 0.300, Platform commission 0.750 and Net to merchant 24.250.",
      },
      {
        id: "conf-admin-ledger",
        label: "I opened Admin Sandbox Live Mirror → Sandbox Transactions → Inspect → Ledger entry → Journal entry and saw Balanced with five lines totaling 25.3000.",
      },
      {
        id: "conf-fake-rails-paid",
        label: "I found the PA- transaction in Fake Rails Transactions with status Paid and Settled amount 25.0000 LYD.",
      },
      {
        id: "conf-live-dashboard-isolated",
        label: "I confirmed the main Live dashboards (Admin /dashboard and Merchant /portal/payments) did not show this Sandbox payment.",
      },
    ],
    failureHints: [
      {
        symptom: "The Sandbox payment is missing from Merchant /portal/payments.",
        fix: "That page is the Live plane by design. Use Sandbox Studio (Testing & Training) → Sandbox Payments & Ledger or Sandbox Wallets for the Sandbox payment.",
      },
      {
        symptom: "The `PA-…` reference is not found in Merchant **Sandbox Payments & Ledger**.",
        fix: "Confirm you are in **Sandbox Studio (Testing & Training) → Sandbox Payments & Ledger** (`/portal/sandbox/payments`, not the Live **Payments** page `/portal/payments`), clear any search filters and paste the exact `PA-…` reference from the Payment Complete receipt (no spaces). If the exact reference still has no row, stop and tell the operator your `PA-…` reference, the Sandbox link key (`sbx_…`) and the time you paid; do not create a replacement row or edit data by hand.",
      },
      {
        symptom: "Fake Rails row shows Awaiting action instead of Paid.",
        fix: "The bank has not captured the payment yet. If you already saw Payment Complete on Checkout and Fake Rails still shows Awaiting action (or the payment timed out), do **not** press Verify & Pay again; in the Fake Rails portal open **Behaviour → Scenarios & chaos** (`https://127.0.0.1:8447/scenarios`) → **Edit scenario** on **Edfali** → **Rail presets → Healthy baseline**, then open **Transactions** (`/transactions`) → **Inspect** your `PA-…` row → **Manual FSM-safe actions** → **Approve** (toast **Transaction action applied**). Then open the payer status page `http://127.0.0.1:8083/pay/status?attempt_token=<paste-PA-…>&reference=<paste-PA-…>` (replace both placeholders with the same `PA-…` reference; `attempt_token` is required and `reference` is an optional duplicate for display) and press **Check status now** if needed so the platform asks Fake Rails and resolves the attempt. The full drill is in act09-s02.",
      },
      {
        symptom: "The Journal entry shows `—` on the Admin transactions row.",
        fix: "No accounting entry is linked yet; the attempt is not settled. Press Check Now `v3-four-way-match` and read its observed line. If the attempt is still waiting for the bank, recover it as in the Awaiting action hint above. If the Admin Sandbox Transactions row already shows raw status `SUCCEEDED` (not a waiting status) while **Ledger entry** is `—`, stop and tell the operator: a terminal SUCCEEDED Sandbox attempt is missing its ledger link. Include your `PA-…` reference, attempt id and the exact observed lines from `v3-four-way-match`; do not edit rows, post adjustments or re-pay that same link. If the attempt never settled and you need a fresh payment, go back to act07-s02 and create a NEW 25.000 LYD link (the old link had **Max uses** `1` and may already be used), pay it with the live OTP from the Sandbox Test Assistant, then return here with the new `PA-…` reference.",
      },
      {
        symptom: "You expected to find a status called Settled in Fake Rails.",
        fix: "Fake Rails has no Settled transaction status; captured Edfali transactions show **Paid** and the detail field **Settled amount** shows 25.0000 LYD. **Settled** appears on Merchant Sandbox tiles as a money total, not as the bank status.",
      },
      {
        symptom: "Sandbox Wallets **Available · LYD** stayed at `500.000` after the payment.",
        fix: "Confirm the payment detail shows **Net to merchant** `24.250` and the Journal entry has `MERCHANT_WALLET` CREDIT `24.250`. On a reused test-server Sandbox merchant, old historical wallet GL accounts from earlier resets can absorb the credit while the newest wallet row keeps its seeded `500.000`; a fresh Sandbox merchant shows `524.250`. This is a Sandbox-history artifact, not a missing ledger entry.",
      },
      {
        symptom: "The displayed amount shows three decimals (`24.250`) while the API shows `24.2500`.",
        fix: "This is the unified LYD precision boundary: the UI formats LYD to three decimals, PostgreSQL stores NUMERIC(18,4) and API money fields return four decimals. Treat both as the same amount; never round in the database.",
      },
      {
        symptom: "An error refers to a Ledger Solvency pill.",
        fix: "The Admin header has no Ledger Solvency pill. Its pill is **Live ledger invariant drift**, showing the Live drift amount and linking to `/finance/liquidity`; check that drill instead.",
      },
      {
        symptom: "Check Now `v3-four-way-match` fails with a mismatch line (attempt, attemptGroup, link attempt rows, journal entry or Fake Rails row).",
        fix: "Read the observed lines in the result: `attempt status=…`, `attemptGroup.successCount=…`, `link attempt rows=… oneAttempt=…`, `journal entries for the attempt=…`, `journal balanced=… fiveLinesMatched=…` and `Fake Rails row status=…`. If the journal entry is empty, use the Awaiting action/Journal entry hints above. For any other mismatch (more than one attempt row, successCount not 1, unbalanced or wrong lines, multiple or missing Fake Rails rows, or wrong amounts), stop and tell the operator the check id, your `PA-…` reference and the exact observed lines; do not delete, post or edit rows by hand.",
      },
      {
        symptom: "The Sandbox payment appears on Merchant `/portal/payments` or the main Admin `/dashboard` totals moved.",
        fix: "Stop immediately and report a plane-isolation defect to the operator: the main Live pages must not show Sandbox payments or move because of Sandbox activity. Note the page URL, your `PA-…` reference, the field names and values you saw, and the time; reload the Live page once to confirm, then do not delete rows or edit data by hand.",
      },
    ],
    engineeringReference: {
      title: "Four-way cross-check and precision boundaries",
      lines: [
        "Exact labels covered: `merchant-front /portal/payments — Payments`; failure boundaries `Unified LYD precision (3 decimals on UI vs NUMERIC(18,4) in PostgreSQL)`, `Fake Rails has no Settled transaction status` and `LYD shows three decimals in the UI but stores four decimals`.",
        "Admin mirror routes read the Sandbox pool through the admin edge: `/api/v1/admin/sandbox/mirror/transactions`, `/api/v1/admin/sandbox/mirror/attempts/:id`, `/api/v1/admin/sandbox/mirror/finance/journal-entries`, `/api/v1/admin/sandbox/fake-rails/transactions`. Fake Rails portal page: `/transactions`.",
        "Journal entry for 25.000 LYD (MERCHANT_ABSORBS): Dr GATEWAY_CLEARING 25.0000, Dr GATEWAY_FEE_EXPENSE 0.3000, Cr MERCHANT_WALLET 24.2500, Cr PLATFORM_INCOME 0.7500, Cr GATEWAY_FEE_ACCRUAL 0.3000; totals 25.3000; memo `Platform-held confirmation with gateway fee accrual`.",
        "Sidebar labels: Admin **Sandbox Live Mirror → Sandbox Transactions** and **Sandbox Journal Entries**; Merchant **Sandbox Studio (Testing & Training) → Sandbox Payments & Ledger**, **Sandbox Wallets**, **Sandbox Overview**; Admin header pill title **Live ledger invariant drift** (no Solvency label).",
      ],
    },
  },

  "act01-s03": {
    shape: "Dashboard Audit",
    estimatedMinutes: 12,
    whatThisIs:
      "The Admin **Dashboard** is the Live platform's morning glance: how much money moved, how many attempts succeeded, which queues need attention and whether the Live ledger is balanced. You will inspect each card and chart, open the header's ledger drift pill (the pill that is sometimes mis-remembered as a 'Ledger Solvency pill'), use the global search palette, open the two context-help drawers and switch the Admin chrome to Arabic right-to-left. Remember: the main Dashboard shows the Live plane, not your Sandbox practice payment.",
    whyItMatters:
      "A dashboard is only useful if you know the time period, the Live-versus-Sandbox plane and what each card counts. The header drift pill is a fast safety signal: when the Live left and right sides of the ledger disagree it shows a non-zero amount and links to liquidity. Global search and context help are how staff find records and understand pages without leaving the screen.",
    setupByHand: [
      {
        kind: "paragraph",
        text: "Use the Admin portal session from step 2 at `http://127.0.0.1:8080`. The Admin root `/` opens the dashboard layout (route `/dashboard`, page title **Dashboard**).",
      },
      {
        kind: "bullets",
        items: [
          "Find the search trigger **Search everything…** (or press the search shortcut) in the Admin top bar; find **Help & SOP (?)** next to it.",
          "To try Arabic RTL, use the language control in the top bar (it switches between **English** and **العربية**).",
        ],
      },
    ],
    optionalDataLab: [],
    walkthrough: [
      {
        kind: "terms",
        termIds: ["unknown-status", "webhook", "route", "aml", "reconciliation", "role", "audit-log"],
      },
      {
        kind: "numbered",
        items: [
          "Open **Dashboard** (`/dashboard`). The header says **Operational** and subtitle **Live platform health, volume, and operational queues.** Use the period and currency selectors (default LYD); every figure is for the selected period on the Live plane. Press **Refresh** if needed.",
          "Read the five KPI cards: **Gross Volume** (gross amount and succeeded count), **Success Rate** (Healthy/Watch/Critical), **Open Action Queues** (pending work), **Unknown Backlog** (bank outcome unknown, Needs review/Clear) and **Webhook Inbox Lag** (oldest unprocessed inbound event, target under 30 seconds). **UNKNOWN** means the platform does not yet know whether the bank took the money; **webhooks** are automatic HTTP callbacks.",
          "Inspect the charts and tables: **Attempts By State** (attempts in the period, empty state when none), **Volume**, **Recent attempts** with **State**, **Attempts**, **Volume**, **Share**, **Route health** (**Healthy**, **Degraded**, **Open breaker**, **forced**, **conflicts**, **Open routes**), **Approval queue by domain** (**Open approvals**) and **Recent privileged activity** (**Action**, **Actor**, **Role**, **Entity**, **Time**, **Export activity**, **Open audit log**).",
          "Scroll to **Queues needing attention**: **Approvals** (change requests), **Operator cases** (staff investigation items, Chapter 7), **Join requests** (shops joining, Chapter 5), **AML cases** (anti-money-laundering compliance), **Reconciliation** (matching provider statements) and **Merchants** show counts waiting for staff.",
          "The Admin header pill is titled **Live ledger invariant drift** and shows an amount followed by **Drift**; click it to open `/finance/liquidity`. There is no **Ledger Solvency** pill. Zero drift means the Live double-entry sides agree; the pill polls `GET /api/v1/admin/finance/invariant-check`.",
          "Open global search by clicking **Search everything…** or using its shortcut. Its dialog component is `GlobalSearchPalette`; it searches via the `pg-search` crate and shows grouped results after at least two characters (try `Development` or a reference). Close it with Escape.",
          "Open context help with **Help & SOP (?)**. Admin uses `ContextHelpDrawer` (title **How this page works**) and its compatibility wrapper `ContextualHelpDrawer`; both share one implementation. Read a card, close it, and confirm help opens without leaving the page.",
          "Switch the Admin language control from English to **العربية**; top bar, sidebar and labels flip to right-to-left Arabic. Switch back to English. Return to this UAT Studio step, scroll to **Check Now**, and press **Check Now** beside **Admin dashboard KPIs and Live ledger drift** (`v3-admin-dashboard`).",
        ],
      },
    ],
    behindTheScenes: [
      "The Dashboard calls the Admin edge `GET /api/v1/admin/stats/overview?period=7d&currency=LYD` (other periods are selectable) and `/stats/recent-activity`. Those endpoints read the Live database only; Sandbox figures are on Sandbox Live Mirror pages.",
      "The header drift pill polls `GET /api/v1/admin/finance/invariant-check`; the backend computes natural balances for treasury, clearing and receivable against merchant wallets, platform income, fee accruals/expenses, compliance-reserved balances and suspense, and reports `ok` plus `drift`. A non-zero drift links staff to `/finance/liquidity` for investigation.",
      "Global search is a POST to `/api/v1/admin/search` handled by the `pg-search` crate; it enforces staff read authorities per result type and never logs the search term. The palette shows grouped results and a partial indicator if a provider times out.",
      "Context help loads page-scoped help content in the `ContextHelpDrawer`; `ContextualHelpDrawer` delegates to the same drawer so there is one behaviour. Locale switching updates the document language/direction and persists the selection in the browser.",
    ],
    checks: [
      {
        id: "v3-admin-dashboard",
        kind: "system",
        verifierId: "v3-admin-dashboard",
        label: "Admin dashboard KPIs and Live ledger drift",
        description:
          "Checks the Live stats overview response fields and the Live ledger invariant check (ok true, drift 0.0000, leftSide equals rightSide).",
        expected:
          "HTTP 200 overview with attemptsTotal, grossVolume, unknownBacklog, merchantsActive, approvalPending, operatorOpen and routeHealth; invariant-check ok true, drift 0.0000, left and right sides equal.",
      },
    ],
    confirmations: [
      {
        id: "conf-inspected-dashboard",
        label: "I inspected every KPI card, chart, recent-activity table and attention queue on the Live Dashboard.",
      },
      {
        id: "conf-drift-pill",
        label: "I saw the Admin header pill titled Live ledger invariant drift (there is no Ledger Solvency pill) and it showed zero drift.",
      },
      {
        id: "conf-search-help-rtl",
        label: "I opened GlobalSearchPalette, opened context help (ContextHelpDrawer / ContextualHelpDrawer), and switched the Admin chrome to Arabic RTL and back.",
      },
    ],
    failureHints: [
      {
        symptom: "A dashboard card is empty or shows No Data Found.",
        fix: "Change the period selector or clear filters; an empty period legitimately shows No Data Found. If the whole page fails, check the Admin edge health from step 1.",
      },
      {
        symptom: "You cannot find a Ledger Solvency pill.",
        fix: "The Admin header has no Ledger Solvency pill. Look for the pill titled **Live ledger invariant drift** showing an amount followed by **Drift** and clicking through to `/finance/liquidity`.",
      },
      {
        symptom: "Global search returns no results.",
        fix: "Type at least two characters and try a broader word such as part of a merchant name or reference; some result types are filtered by your staff authorities.",
      },
      {
        symptom: "The Admin becomes right-to-left after switching to Arabic and stays that way.",
        fix: "Use the same language control in the top bar to switch back to **English**; the choice is stored per browser.",
      },
      {
        symptom: "`v3-admin-dashboard` fails with non-zero drift, `ok=false`, or leftSide not equal to rightSide.",
        fix: "Stop and report the observed `ok`, drift, leftSide and rightSide lines to the operator; a Live ledger mismatch is a real P1 finding, not a UAT setup issue.",
      },
      {
        symptom: "`v3-admin-dashboard` fails because an endpoint is unreachable, returns a non-200 HTTP status, or reports missing KPI/invariant fields.",
        fix: "Read the observed lines: the check calls `GET /api/v1/admin/stats/overview?period=7d&currency=LYD` and `GET /api/v1/admin/finance/invariant-check` through the Admin edge. Confirm you are on the test server's UAT Studio and that the stack health check from step 1 passes, then press **Check Now** once more. If an endpoint is still unreachable or a KPI/invariant field is missing, stop and tell the operator the check id, HTTP status/code and exact observed lines; do not query or edit database rows by hand.",
      },
    ],
    engineeringReference: {
      title: "Dashboard, search and help surfaces",
      lines: [
        "Exact labels covered: `admin-front /` (layout dashboard route), `admin-front /dashboard — Dashboard`, dialogs `admin-front ContextHelpDrawer`, `admin-front ContextualHelpDrawer`, `admin-front GlobalSearchPalette`, crate `pg-search`, and failure note `Admin header has no Ledger Solvency pill`.",
        "Dashboard endpoint: `GET /api/v1/admin/stats/overview?period=7d&currency=LYD` returns keys `attemptsTotal`, `attemptsSucceeded`, `attemptsCounted`, `successRate`, `grossVolume`, `grossVolumeAttempts`, `unknownBacklog`, `unknownOldestAgeSeconds`, `openCircuitBreakers`, `routeHealth`, `webhookInboxLagSeconds`, `approvalPending`, `joinRequestOpen`, `amlOpen`, `operatorOpen`, `operatorP1`, `merchantsActive`, `merchantsPending`, `reconciliationItems`.",
        "Invariant endpoint: `GET /api/v1/admin/finance/invariant-check` returns `ok`, `drift`, `leftSide`, `rightSide`, `sides` and `accounts`; header pill title **Live ledger invariant drift** links to `/finance/liquidity`.",
        "Search palette posts `{query, limit}` to `/api/v1/admin/search`; the response is `{query, groups:[{type, items, truncated}], total, tookMs, partial}`. Context help drawers read page help content; Admin locale toggle switches English/العربية with RTL layout.",
      ],
    },
  },
};
