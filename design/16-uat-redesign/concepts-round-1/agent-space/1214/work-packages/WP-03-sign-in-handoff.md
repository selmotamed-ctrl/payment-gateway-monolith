# WP-03 — Test-server sign-in handoff (Admin, Merchant, Fake Rails)

- **Goal:** Let a newcomer open Admin, Merchant or Fake Rails as the configured test account from Atlas Run settings without typing or seeing a password, using a one-time 60-second ticket exchanged by each portal; never enabled in production.
- **Requirement IDs:** R2, R3, R7. **Coverage IDs:** CAP-044 (handoff part). **Dependencies:** WP-01 (core handoff endpoints, Fake Rails control handoff-ticket endpoint), WP-02 (Run settings UI base).

## Read first
- `backend-rs/bins/core-rs/src/routes/uat_lab/handoff.rs` (from WP-01); `backend-rs/bins/admin-edge/src/{routes,dispatch,http_tests,main}.rs`; `backend-rs/bins/merchant-edge/src/{app,routes,forward,handlers}.rs`; `backend-rs/bins/fake-rails-rs/src/{portal,db}.rs`; `backend-rs/crates/pg-domain-auth/src/**`; `backend-rs/crates/pg-http/src/security*`
- `admin-front/src/{pages/public/auth/login/index.tsx,router/index.ts,state/user/index.ts}`
- `merchant-front/src/{pages/public/auth/login/index.tsx,router/index.ts,state/user/index.ts}`
- `fake-rails-front/src/{pages/login/index.tsx,api.ts,router/index.ts,state/**}`
- `uat-studio/server/{index.ts,uat_client.ts}`; `design/16-uat-redesign/1214/screens/README.md` §2; `design/16-uat-redesign/1214/plan.md` §2.4

## Files to create, change and delete
- **Create** `backend-rs/bins/admin-edge/src/uat_handoff.rs`, `backend-rs/bins/merchant-edge/src/uat_handoff.rs`; **change** each edge's route table and tests to mount `POST /api/v1/{admin|merchant}/auth/uat-exchange`; update the exact route counts to 456 (admin: 450 table + 5 multipart uploads + this exchange route; WP-05/gate-07 assert 456) and 127 (merchant) and keep `/health` plus the merchant wildcard; add route policy rows only if the edge route-table test requires them (the edges use their in-crate tables, not core `routes-policy.json`).
- **Create** or change in Fake Rails (WP-01 already added `POST /control/v1/portal/handoff-ticket` and `/portal-api/auth/uat-exchange`; this WP adds only the portal UI route and confirms tests). Do not duplicate the WP-01 handlers.
- **Create** `uat-studio/server/handoff.ts`; **change** `uat-studio/server/index.ts` to add `POST /api/handoff/:portal` and pass the run settings data to UI.
- **Change** the three portal routers to add a `/uat-handoff` route (hidden, no nav link) that reads `?ticket=`, calls the exchange endpoint, stores the normal session, removes the ticket from the URL with `history.replaceState`, and navigates to the dashboard. For Admin and Merchant the route is `/uat-handoff` at the portal root; for Fake Rails `/uat-handoff`.
- **Update** `project-design/parts/00-platform/02-security-and-mtls.md`, `parts/02-edge-services/{01-admin-back,02-merchant-back}.md`, `parts/06-fake-rails/02-chaos-and-tester-portal.md`, `project-design/TRACKER.md`; regenerate project-design after code changes.

## Exact contract
1. **Atlas server `POST /api/handoff/:portal`**
   - `:portal` must be `admin`, `merchant` or `fake_rails`; otherwise 404.
   - Admin body: `{role:"maker"|"checker"|"security"}`; default `maker` if omitted. Merchant/Fake Rails body `{}`. Reject other keys `400 INVALID_BODY`.
   - Refuse with `403 {code:"UAT_HANDOFF_DISABLED",message}` when `NODE_ENV=production` or `TESTING_SERVER` is not `true` (Atlas reads `TESTING_SERVER` from deploy config; the test server has it true).
   - For `admin`/`merchant`: Atlas calls core lab `POST /internal/uat/handoff-ticket` over mTLS with `{portal, role}`. Core resolves fixed account: admin maker `dev-admin@payment-gateway.local`; admin checker `dev-checker@payment-gateway.local`; admin security `uat-security@pg.local`; merchant `dev-merchant@payment-gateway.local`. Core checks the account is ACTIVE and MFA disabled (`users.mfa_required = false`); otherwise returns `409 UAT_HANDOFF_MFA_ENABLED` or `409 UAT_HANDOFF_ACCOUNT_INACTIVE`. Core stores SHA-256 of a random 32-byte base64url ticket in Redis `uat:handoff:<sha256>` value JSON `{portal,role,accountId,accountIdentifier,oneTime:true}` with `PX 60000`, and returns `{ticket, expiresAt, accountIdentifier, role}` (no URL). Atlas builds the portal URL from its own `/etc/pg/uat-studio/config.env` (`ADMIN_FRONT_URL` for admin, `MERCHANT_FRONT_URL` for merchant), never from the core response or request headers.
   - For `fake_rails`: Atlas calls Fake Rails control `POST /control/v1/portal/handoff-ticket` over the internal TLS control connection with server token `FAKE_RAILS_CONTROL_TOKEN` and body `{accountIdentifier:"tester_admin", role:"tester"}`. Fake Rails creates a random 32-byte base64url ticket, stores SHA-256 in `fake_portal_handoff_tickets` with expiry now+60 s for `tester_admin`, returns `{ticket,expiresAt,accountIdentifier:"tester_admin",role:"tester"}`. Atlas builds the URL from its own config.env `FAKE_RAILS_FRONT_URL` and returns `{ok:true,url:"<FAKE_RAILS_FRONT_URL>/uat-handoff?ticket=<ticket>",expiresAt,portal:"fake_rails",role:"tester"}`; it never shows/returns password/token/cookie.
   - Atlas returns `{ok:true,url:"<portalBaseUrl>/uat-handoff?ticket=<ticket>",expiresAt,portal:...,role:...}` using `ADMIN_FRONT_URL`/`MERCHANT_FRONT_URL`/`FAKE_RAILS_FRONT_URL` from its own config.env; never returns a password, session token, cookie or account secret.
   - Atlas writes no password into logs; optionally records an operational log entry with portal/role/accountIdentifier/expiresAt only.
2. **Admin edge `POST /api/v1/admin/auth/uat-exchange`**
   - Body `{ticket: string}` strict (1..128 chars base64url); reject other keys. Disabled (404 `UAT_HANDOFF_DISABLED` or 403) unless edge config `TESTING_SERVER=true` and env not production.
   - Edge forwards over its existing mTLS `admin-edge` client certificate to core lab `POST /internal/uat/handoff/exchange` with `{portal:"admin",ticket}` (core allows `admin-edge` CN only for portal `admin`); returns core response (`200` login-shaped `{token,user,authorities,...}` or cookie headers as configured) unchanged except normal edge framing/security headers; sets `Cache-Control: no-store`, `Referrer-Policy: no-referrer`.
   - Add tests: disabled in production/without TESTING_SERVER, valid ticket returns normal session, second use `401 UAT_HANDOFF_INVALID`, expired `401 UAT_HANDOFF_EXPIRED`, malformed body 400, wrong portal ticket `401 UAT_HANDOFF_INVALID`.
3. **Merchant edge `POST /api/v1/merchant/auth/uat-exchange`**
   - Same as admin over the existing mTLS `merchant-edge` client certificate with `{portal:"merchant",ticket}` and core `/internal/uat/handoff/exchange` (core allows `merchant-edge` CN only for portal `merchant`); returns merchant login-shaped response. Add identical tests.
4. **Core lab `POST /internal/uat/handoff/exchange`**
   - Reads and atomically deletes the Redis key using `GETDEL` or Lua get-and-del; missing key -> `401 UAT_HANDOFF_INVALID`; expired -> `401 UAT_HANDOFF_EXPIRED`; portal mismatch -> `401 UAT_HANDOFF_INVALID`; payload account active and MFA still disabled else `409 UAT_HANDOFF_MFA_ENABLED`/`UAT_HANDOFF_ACCOUNT_INACTIVE`. Issue a normal core session through the same session service as password login (same Ed25519 HS/EdDSA path, same `jti` record and revocation store) for that account and return the normal login response shape. Add audit row `UAT_HANDOFF_EXCHANGED` with actor/service, account id, portal, timestamp; never ticket text.
5. **Fake Rails portal exchange (WP-01 handlers; confirm and test here)**
   - `POST /portal-api/auth/uat-exchange` consumes ticket atomically from `fake_portal_handoff_tickets` (`UPDATE ... SET consumed_at=now() WHERE ticket_hash=$1 AND consumed_at IS NULL AND expires_at>now() RETURNING account_identifier`), creates the same portal session cookie + CSRF token as `/portal-api/auth/login`, returns the normal login JSON shape. Replay/expiry errors match above. Add tests for single use/expiry/disabled.
6. **Portals `/uat-handoff` pages**
   - Route path `/uat-handoff` added to Admin, Merchant, Fake Rails routers as a public route. On mount, read `ticket` query param; if missing show the generic not-found/login redirect (never a blank page). Call the portal's exchange endpoint via `fetch` or Axios with `credentials:"include"` and JSON `{ticket}`. On success store token/user exactly like the normal login action (admin/merchant: existing user store + localStorage/cookie handling; fake Rails: existing portal state), `history.replaceState(null,"",dashboardPath)`, navigate to dashboard. On error show plain message from the portal's existing error extractor; do not store anything; a second load with same ticket shows the error and a link to normal login.
   - The one-time ticket is a short-lived URL query value only for this test-server flow; no password or session token is ever put in a URL/title/analytics/console log/error message. Set `Referrer-Policy: no-referrer` on `/uat-handoff` and exchange responses, disable/redact query logging for `/uat-handoff` in the portals' Nginx access log (or omit the vhost access log for that location), and never log the raw request URL in Atlas/edge/portal handlers. The portal removes the ticket with `history.replaceState` immediately after exchange. Gate evidence and screenshots must redact the `ticket` query value.
7. **Atlas `/settings` UI (inside shell built by WP-04; this WP owns the handoff buttons and client call)**
   - Show the five exact buttons using chrome keys from `screens/README.md` §2: `settings.openAdminMaker` ("Open Admin as Maker"), `settings.openAdminChecker` ("Open Admin as Checker"), `settings.openAdminSecurity` ("Open Admin as Security"), `settings.openMerchant` ("Open Merchant"), `settings.openFakeRails` ("Open Fake Rails"), plus the existing `settings.handoffNote` under the group. Each button calls `POST /api/handoff/:portal` with the role and opens the returned `url` in a new tab via `window.open(url, "_blank", "noopener")`. Disable the button while the request is pending; show a plain error alert using `extractApiErrorMessage` if the request fails; never show or ask for a password/token.
   - Five buttons have `data-handoff-portal="admin-maker|admin-checker|admin-security|merchant|fake_rails"` for the Playwright gate.
8. **Security tests / probes**
   - `GET /api/handoff/admin` or wrong method returns 404/405; production guard test; no secret in logs; `nosniff`/`no-store`; `Referrer-Policy: no-referrer` on `/uat-handoff` and exchange endpoints.
   - Verify normal `/auth/login` flow is unchanged by existing admin/merchant/fake-rails tests.

## What must not be touched
- Normal login/password/MFA logic and token formats; checkout portal (no login); core proof/action logic beyond adding exchange handler; user passwords or seeded secrets; no new migration outside Fake Rails handoff table if WP-01 migration not already added (WP-01 owns it).

## Gate (save real output and screenshots in `reviews/RC-1/handoff/`)
1. `cd backend-rs && cargo fmt --all --check && cargo clippy -p admin-edge -p merchant-edge -p fake-rails-rs -p core-rs --all-targets -- -D warnings && cargo test -p admin-edge -p merchant-edge -p fake-rails-rs` → PASS; record new handoff test names and counts.
2. `cd uat-studio && bun run typecheck && bun run test` → PASS; handoff server tests verify disabled/env guard, body validation, and no secrets in response/log.
3. **Live browser steps on the test server:**
   - Start at `http://127.0.0.1:5299/settings`; click **Open Admin as Maker**; assert a new tab opens on the admin portal dashboard (or Admin landing with dashboard visible), no password field is filled and no URL contains a password/token; reload the tab and confirm still signed in; open a new tab with a captured old ticket URL and confirm it shows the invalid message and does not sign in.
   - Click **Open Admin as Checker**: confirm admin session shows checker account (`dev-checker@payment-gateway.local` identity visible in account menu or `auth/me`), not maker.
   - Click **Open Admin as Security**: confirm admin session shows `uat-security@pg.local` (`SECURITY_ADMIN`), then sign out; confirm a replayed ticket URL shows the invalid message.
   - Click **Open Merchant**: merchant dashboard loads; confirm account is `dev-merchant@payment-gateway.local`.
   - Click **Open Fake Rails**: Fake Rails dashboard loads with `tester_admin`; confirm cookie session works and replay/expired ticket fails.
   - Disable test (`TESTING_SERVER=false` or unit test sufficient if cannot toggle live) refuses handoff with `UAT_HANDOFF_DISABLED`; do not fake.
4. Save screenshots of each portal landing and the settings buttons; record HTTP exchange status/text (ticket redacted); save test logs. Update `project-design/TRACKER.md` after pass.

## Stop and ask (write in `questions.md`, stop this package)
- If the existing edge/core session service cannot issue a normal session from a server-side ticket without adding a production route.
- If Fake Rails portal session cookie/CSRF cannot be set by an exchange handler without exposing the cookie/CSRF in the URL or response body beyond the normal login response shape.
- If the production/test guard cannot be proven by unit tests or a configured test account has MFA on.
- If the portal `/uat-handoff` route conflicts with an existing route or auth guard.
