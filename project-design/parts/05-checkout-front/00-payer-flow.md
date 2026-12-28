---
id: checkout-ui.flow
title: Checkout Payer Flow
status: partial
confidence: high
last_verified: 2026-12-28
verified_against: checkout-otp-lifecycle-2026-12-28
code:
  - checkout-front/src/App.tsx
  - checkout-front/src/styles/globals/app.scss
  - packages/ui/src/provider/PgProvider.tsx
  - checkout-front/src/router/index.ts
  - checkout-front/src/layouts/checkout.tsx
  - checkout-front/src/pages/pay/[linkKey]/index.tsx
  - checkout-front/src/pages/pay/status/index.tsx
  - checkout-front/src/pages/public/verify-certificate/**
  - checkout-front/src/pages/public/not-found/index.tsx
  - checkout-front/src/components/rail-cards/index.tsx
  - checkout-front/src/components/rail-fields/index.tsx
  - checkout-front/src/components/renderers/**
  - checkout-front/src/components/help/**
  - checkout-front/src/features/sandbox/SandboxCheckoutInspector.tsx
  - checkout-front/src/utils/sandboxCapability.ts
  - checkout-front/index.html
  - checkout-front/src/components/rail-cards/index.tsx
  - checkout-front/src/components/renderers/types.ts
  - checkout-front/src/utils/**
  - checkout-front/src/utils/sandboxCapability.ts
  - checkout-front/src/utils/security/embedPolicy.ts
  - checkout-front/src/constants/i18nCatalogue.ts
  - checkout-front/src/constants/urlsMap/index.ts
  - backend-rs/bins/checkout-edge/src/**
  - backend-rs/bins/checkout-edge/src/service.rs
  - checkout-front/src/utils/security/errorMessages.ts
  - checkout-front/src/utils/receiptPdf.ts
  - checkout-front/src/utils/useReceipt.ts
  - packages/ui/src/data/PgProviderIdentity.tsx
  - packages/ui/src/tokens/parts/provider-identity.css
  - backend-rs/bins/core-rs/src/routes/checkout.rs
  - backend-rs/bins/core-rs/src/routes/checkout/pay.rs
  - backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs
  - backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs
  - backend-rs/crates/pg-flow-engine/src/step.rs
  - backend-rs/bins/core-rs/src/routes/checkout/**
design_sources:
  - design/06-ui/public_checkout_redesign_plan.md
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md
  - design/07-guides-and-academy/complete_zero_to_hero_guides_and_academy_specification.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - tests/e2e/checkout/pay.spec.ts
  - tests/e2e/checkout/a11y.spec.ts
  - tests/e2e/checkout/certificate-verify.spec.ts
  - tests/e2e/checkout/payer-resilience.spec.ts
  - tests/e2e/exhaustive/exhaustive-checkout-surface.spec.ts
  - tests/unit/checkout-redirect.test.ts
  - tests/unit/frontend-security-checkout.test.ts
  - tests/unit/sandbox-provider-ui.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
  - backend-rs/bins/core-rs/tests/**
  - checkout-front/src/utils/security/errorMessages.ts
  - checkout-front/src/utils/receiptPdf.ts
  - checkout-front/src/utils/useReceipt.ts
  - packages/ui/src/data/PgProviderIdentity.tsx
  - packages/ui/src/tokens/parts/provider-identity.css
  - backend-rs/bins/core-rs/src/routes/checkout.rs
  - backend-rs/bins/core-rs/src/routes/checkout/pay.rs
  - backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs
  - backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs
  - backend-rs/crates/pg-flow-engine/src/step.rs
  - backend-rs/bins/core-rs/src/routes/checkout/**
  - backend-rs/bins/checkout-edge/src/service.rs
gaps:
  - The checkout payer flow consumes server-projected `executionPlane`/per-rail provider/test-mode/sandbox-capability fields and renders provider badges/test notices; per-rail provider identity and capability come from the pay summary/selected rail (never inferred from names/URLs). Live browser certification against a real official-provider sandbox integration remains `BLOCKED_EXTERNAL` (no external credentials/hosts); controlled fixtures, Playwright and config/HTTP policy tests pass.
  - The help drawer renders the provider classification badge and localized test-mode notice from the same summary/rail fields; the per-rail instructions banner remains provider-agnostic.
  - Checkout-edge return handling falls back from the Live pool to the Sandbox pool only on `404 PAYMENT_ATTEMPT_NOT_FOUND` when a Sandbox pool exists; inbound webhook acknowledgements use async v2 only while the evaluated `async_inbound_v2` feature flag is enabled (the caller `x-pg-ack-mode: async` header cannot override a disabled flag).
  - The `SUMMARY` phase is declared but never rendered as a distinct state; a successful load goes directly to `FORM`.
  - Embedded scripts require SRI for external https providers; the loopback Fake Rails emulator is exempt because its script is dynamic.
  - The page has no dedicated home route; `/` redirects to the 404 page.
---

# Checkout Payer Flow

## Checkout window lifecycle

A waiting OTP form registers a random document key. On non-persisted pagehide it sends a keepalive close unless submitting, cancelling or uncertain. Switching tabs and back-forward cache entry send no close. Leaving the page and closing the tab are indistinguishable. Reload or another registered tab protects the attempt if registered before the 30-second grace period ends. Missing delivery falls back to the provider session deadline. Covered by `tests/unit/checkout-window.test.ts`.

## 1. Purpose and scope

This part owns the public payer experience in `checkout-front`:

- The `/pay/:linkKey` page and its phase machine.
- Rail selection, field rendering, validation and client-action renderers.
- Attempt initiation, confirmation, resend, cancellation, client-event forwarding and resume.
- SSE status consumption with Last-Event-ID resume and polling fallback, amount breakdown, receipt and return.
- The hosted-return `/pay/status` page, the public certificate verification page and the 404 surface.

It does not own `checkout-edge`, the core attempt engine, gateway protocols or the checkout help content. Browser return/callback signals are never trusted; the core only trusts server-verified channels.

## 2. Design intent

1. **The server owns the amount.** The SPA never sends `amount` or `currency` on initiate/confirm.
2. **The payer sees one active task.** Summary and task sit side by side at 960px and above. Narrow screens stack them.
3. **Rail selection is catalog-driven.** Visible rails, names, collection modes and fields come from the link summary.
4. **The rail's client action determines the next screen.** OTP form, redirect, embedded widget, QR/code, or push/transfer.
5. **The payer does not judge success.** Redirects and widget callbacks are hints; the authoritative status arrives through SSE and core verification.
6. **Money is displayed as decimal strings.** The page never sums floats.
7. **Return is opt-in and allowlisted.** The return button appears only after success and only for an allowlisted host.
8. **Failures are clear dead ends.** A load failure or terminal attempt shows a friendly state, not raw server text.

## 3. As-built architecture

### 3.1 Routes and layout

- `/pay/:linkKey` (`Pay`) renders `pages/pay/[linkKey]/index.tsx`.
- `/pay/status` (`PayStatus`) is the hosted-return landing, declared **before** the dynamic segment. It reads `attempt_token`/`reference`, calls `GET v1/return/:token` (cooldown-guarded) and polls up to 15 times at 6 s until a settled status.
- `/verify/certificate/:publicId` (`VerifyCertificate`) is public Academy certificate verification.
- `/` (`Home`) redirects to `NotFound`; `/:pathMatch(.*)*` renders the token-styled 404 with **Go Back**.
- `layouts/checkout.tsx` provides the main landmark. The payer view spans up to 1040px desktop or 600px stacked. The header keeps help, theme, environment and language controls. Checkout opts into `PgProvider.preserveOnLocaleChange` so switching English and Arabic updates the document direction and keeps drafts and embedded controls mounted.

### 3.2 Phase machine

`type Phase = "SUMMARY" | "FORM" | "ACTION" | "CONFIRMING" | "RECEIPT" | "ERROR"`.

| Phase | Entered when | What renders |
| :--- | :--- | :--- |
| `SUMMARY` | Initial ref value | Declared but not a visible state; loading/load errors are rendered outside the switch. |
| `FORM` | `GET v1/pay/:linkKey` succeeds and no resumable attempt exists | Rail cards, per-rail banner, rail fields, "Pay Now". |
| `ACTION` | Initiate returns a client action, or a saved attempt is resumed | Countdown, renderer for the action kind. |
| `CONFIRMING` | Snapshot is `VERIFYING`, `UNKNOWN` or `AUTHORIZING` | Spinner, status badge, reference, guidance, cancel where supported. |
| `RECEIPT` | Snapshot is `SUCCEEDED` (including after an AML hold release) | Payment complete, amount, reference, optional return. |
| `ERROR` | Load failure, cancelled attempt, or terminal failure (`FAILED`, `EXPIRED`, `CANCELLED`, `BLOCKED`) | Failure message, status, "Try Another Method". |

A load error shows "This Payment Link Is No Longer Available" and "Cannot process this payment" in a card; it is not the router 404 page.

### 3.3 Summary and amount breakdown

`GET v1/pay/:linkKey` returns `PayLinkSummary`: link key, merchant trade name, optional logo/description, amount/currency, `feeBearerMode`, `baseAmount`, `feeAmount`, `totalAmount`, `merchantAmount`, optional `splitPercent`, `visibleRails`, optional `expiresAt`, `status`, `redirectUrl`, `allowlistedRedirectHosts` and optional `supportConfig`.

Use the selected rail’s fee.totalCharged and fee.payerSurcharge. The summary default quotes only the first rail. If quotes vary, show the base amount until selection and print method prices in the list. Resumed logs supply the attempt amount and currency. Missing totals disable new payments. Merchant-absorbed fees need no duplicate breakdown.

### 3.4 Rail selection and fields

The payer summary uses a branded blue and teal surface, theme-aware background and method icons. Before selection, PgSearchInput filters the visible list locally by English or Arabic name, code and localized collection mode. Matching ignores case, punctuation, Arabic marks and numeral variants. Escape clears the filter. Arrow navigation follows the filtered order. Choosing a method clears the query and shows the existing task.

`RailCards` requires explicit selection. The list collapses to the active method with its form immediately below. Switching a populated draft requires confirmation. `RailFieldForm` maps descriptors to stable per-field components. `payerGuidance.ts` reveals the first field without opening a keyboard and focuses invalid controls or new task regions. Browser coverage includes caret, focus, selection, language changes and interrupted attempts.

`RailFieldForm` renders every field from `rail.fields` using `PgAutocomplete` for selects and `PgTextField` otherwise; PAN-sensitive fields are password inputs; labels/placeholders fall back between Arabic and English; inputs use `autocomplete="off"`.

`zReady.ts` normalizes and validates:

- Arabic digits → ASCII.
- `phone` uses local `09` normalization and `+218`/`00218`/`218` handling.
- `numeric`/`otp` strip non-digit characters (numeric allows one decimal point, then validates digits with optional decimals).
- `wallet_id` uses the server `regex` when supplied; the seeded `NP-` pattern applies only to the `neompay_wallet` rail.
- `otp` expects 4–8 digits; required/min/max and server regex are applied.
- Validation messages are translated at form-build time, never at import time.

The page validates with `schema.safeParse(normalized)` and maps the first issue per field into `formErrors`.

### 3.5 Initiate and resume

Both Live and Sandbox keep an OTP attempt resumable on a reserved link. A legacy initiation response that pairs `SUCCEEDED` with a customer action is ambiguous. The page keeps its attempt ID and idempotency key and waits for the status stream or logs before displaying a receipt. An explicit wrong-code response updates the remaining attempts from the confirmation response, guides focus back to OTP input and clears the rejected confirmation intent. Browser tests cover reload, retry and PDF availability after confirmation.

`POST v1/pay/:linkKey/initiate` sends `{ railCode, formData, idempotencyKey }`. The client keeps one idempotency key per initiate intent and reuses it on retry; cancel and a rail change clear it (and the saved attempt), so the next click is a new intent. The response has `attemptId`, `reference`, `status`, optional `hold: true` and `clientAction`. The page stores the attempt in `sessionStorage`, opens the stream, starts the countdown from `expires_at` and sets `ACTION`.

On load, `resumeAttempt()` reads the saved attempt id, calls the logs endpoint, restores the action/reference/status and reopens the stream for a non-terminal attempt. Only a 404 clears the saved id; a network blip or 5xx keeps it and shows an error. A persisted redirect action is not re-executed on reload (`resumedAction`).

`resetAttemptState()` clears local task state on link changes or safe retries. Switching methods is unavailable with an active attempt. A lost initiation response with a saved intent but no attempt ID blocks resubmission in that session and directs the customer to help. Cross-tab protection depends on core. A network failure during resume retains the ID and offers a status read.

A client-supplied `amount` or `currency` is outside the contract and is rejected by the edge/core.

### 3.6 Client-action renderers

| Action kind | Renderer | Behavior |
| :--- | :--- | :--- |
| `SHOW_OTP_FORM` | `OtpFormRenderer` | OTP input, attempt counter, resend with server counters, verify/pay; Enter submits. |
| `HTTP_REDIRECT` | `RedirectRenderer` | Auto-redirects on mount; GET query or POST form; blocks non-allowlisted hosts; manual retry. |
| `RENDER_EMBEDDED` | `EmbeddedWidgetRenderer` | Loads allowlisted HTTPS scripts with SRI/crossOrigin, listens for postMessage callbacks, optional iframe sandbox, calls the provider SDK `configure`/`open` driver once ready, removes scripts on unmount. |
| `SHOW_QR_OR_CODE` | `QrOrCodeRenderer` | QR data URL, optional pay code, bilingual instructions, deep link, expiry. |
| `SHOW_PUSH_OR_TRANSFER` | `PushOrTransferRenderer` | Destination/reference/wallet hint, instructions, optional proof upload, expiry, **Cancel** where `cancel_supported`. |

`OtpFormRenderer` limits the OTP to the action length, normalizes Arabic digits, keeps the cooldown/server budget from the latest resend response (`resendAttemptsRemaining`, `resendAvailableInSeconds`, `resendNonce`), and never spends a verification attempt on resend.

`RedirectRenderer` requires a non-empty allowlist with no `*`, https only (http only for localhost in DEV), exact host match (`*.host` for subdomains) and no credentials.

`EmbeddedWidgetRenderer` uses an allow-list of exact origins (https plus loopback http for the local Fake Rails emulator), extends it with the server-configured `allowed_origins`, requires SRI for external https scripts (loopback exempt), and uses a fail-closed postMessage bridge that also accepts script/SDK widgets without a local iframe when the origin is allowed. The embed SDK `configure` path is hydrated from the server client action.

### 3.7 Confirm, resend, cancel, client events

- `confirmOtp` posts `{ otp, idempotencyKey }` to `POST .../confirm`, applies the snapshot and moves to `CONFIRMING` for `VERIFYING`/`UNKNOWN`. It uses one confirm key per distinct OTP intent, reused on retry.
- `resendOtp` posts to `POST .../resend`, applies the server's remaining attempts/cooldown and shows a notice; it does not reset the attempt.
- `cancelAttempt` posts to the existing cancel endpoint and applies the returned status. A concurrent success renders the receipt. An incomplete response triggers a status refresh.
- `sendClientEvent` posts `{ event, payload }` to `POST .../client-event`. Events are canonicalized through an alias map (`ready`/`widget_ready` → `widgetEvent`, `closed` → `widgetEvent`, `complete` → `completeCallback`, `error`/`cancel` → `errorCallback`, `return` → `returnHint`, and the `fake-rails:cancel` aliases) and are hints only.

### 3.8 SSE status stream

The page consumes `/v1/pay/:linkKey/logs/:attemptId/status` with `EventSource`, handling both the named `status` event and default `message` frames and recording the last event id. If the browser closes the stream permanently, it makes one manual `fetch` resume with `Last-Event-ID`; if that fails it falls back to capped-backoff polling of the logs endpoint and shows a "status updates are degraded" note. A captured payment under an AML hold (`substatus: AML_HOLD`) moves to `CONFIRMING` and only shows the receipt after the compliance release settles it. A one-second countdown starts from the action's `expires_at`; it never expires or cancels the server attempt by itself.

### 3.9 Receipt and return

The successful payer view offers a PDF download. Hosted return offers the same action when session storage still associates the returned attempt ID with a payment link. No new payment metadata is stored. The download rechecks the link-scoped logs for the same successful attempt and formats the charged amount and currency. Failure or refund prevents generation. The local PDF uses a high-resolution rendered page to preserve Arabic shaping. Its text is rasterized. Merchant, amount, public reference and receipt generation time appear on the document. Sandbox downloads include a test notice. No payment form fields or provider secrets are exported.

On `SUCCEEDED` the phase becomes `RECEIPT`, the stream closes and the page shows "Payment Receipt", a success badge, the total amount and the reference. A "Return To Merchant" button appears only when `summary.redirectUrl` exists **and** `isAllowedRedirect(redirectUrl, allowlistedRedirectHosts)` passes; matching is exact host or subdomain and the allowlist must be non-empty. There is no automatic redirect; the payer may remain on the receipt.

### 3.10 Error and unavailable states

- Load error: "This Payment Link Is No Longer Available" / "Cannot process this payment".
- Non-success terminal attempts move to `ERROR`. Only cancelled and failed attempts offer a new payment from that screen.
- `UNKNOWN`/`VERIFYING`/`AUTHORIZING` moves to `CONFIRMING` with "do not pay again" guidance.
- `PAYMENT_LINK_SLOT_UNAVAILABLE` maps to the bilingual **Payment in progress** message.
- Raw server text is never shown; errors use the shared code → translated message map.

### 3.11 Hosted return and certificate pages

`/pay/status` is reached from the provider redirect (`CHECKOUT_FRONT_STATUS_PATH`, default `/pay/status`, query `attempt_token`/`reference`). It shows the settled outcome (succeeded, expired, cancelled, failed, processing), the reference, a retry and a bounded poll. It is outside the attempt phase machine and does not create a payment.

`/verify/certificate/:publicId` is public and separate from the payer session; it shows a valid/expired/revoked certificate with holder, track, badge, certificate id, dates and content version, and a generic "could not be verified" state for unknown ids. It never exposes email, role or employment data.

### 3.12 Sandbox inspector

On an `sbx_` link the payer page renders `SandboxCheckoutInspector` only when the server grants the capability (`sandboxInspectorEnabled`/enabled inspector payload) and the provider is not `OFFICIAL_PROVIDER`; explicit server denials hide it even on `sbx_` links, and official-sandbox providers never receive emulator-specific tools. The summary now carries explicit `executionPlane`, `provider` (`providerSource`/`providerEnvironment`), `testMode` and `sandboxInspectorEnabled` (per-rail provider fields on `visibleRails`); the page shows a `PgProviderBadge` and a localized test-mode notice from those fields (never inferred from names/URLs; legacy `env`/`sbx_` fallback only when capability fields are absent). `checkout-front/index.html` loads `/runtime-config.js` before the app. The inspector still provides Fake Rails test-account picker/auto-fill, balances/holds/limits, PIN/CVV/expiry, freeze/drain/set-exact controls, live OTP/auto-confirm and push/QR approve/decline/variance/duplicate/tampered-webhook simulation; an account creation must carry a real `gatewayCode`/plane-validated rail (not a fallback rail) and all new copy has EN/AR entries.

The 2026-12-17 audit closure hardened edge pairing: `checkout-edge` relays inbound webhooks and status/return only on the appropriate plane, retries a `404 PAYMENT_ATTEMPT_NOT_FOUND` return against the Sandbox pool when the link is `sbx_`, and preserves provider/test-mode metadata in pay-summary DTOs. Core channel inbound binding validates the channel gateway/version/route/provider snapshot, credential-set ownership and IPv4/IPv6 allowlists; only server-verified channel evidence can move an attempt.

## 4. Contracts and invariants

1. **No client amount/currency.** Initiate/confirm must not include them.
2. **Idempotency keys are required for initiate/confirm.** One per intent.
3. **The event/action contract is canonical.** Five client-action kinds; widget events are translated before posting.
4. **Browser hints are not trust.** Return URLs, redirects and callbacks never mark success in the SPA.
5. **Redirect hosts must be allowlisted.** Empty allowlists deny all; `javascript:`/`data:` are rejected.
6. **The status stream is display-only.** Server state remains authoritative.
7. **Money is displayed, not calculated, as decimal strings; the receipt uses the server total.**
8. **Return is opt-in and allowlisted.**
9. **Checkout is unauthenticated.** No payer account or session authority.
10. **The help drawer never changes payment state.**

## 5. Surface

| Operation | Endpoint |
| :--- | :--- |
| Load link summary | `GET v1/pay/:linkKey` |
| Initiate attempt | `POST v1/pay/:linkKey/initiate` |
| Attempt logs | `GET v1/pay/:linkKey/logs/:attemptId` |
| Status stream | `GET v1/pay/:linkKey/logs/:attemptId/status` (SSE) |
| Confirm OTP | `POST v1/pay/:linkKey/logs/:attemptId/confirm` |
| Resend OTP | `POST v1/pay/:linkKey/logs/:attemptId/resend` |
| Cancel | `POST v1/pay/:linkKey/logs/:attemptId/cancel` |
| Client event | `POST v1/pay/:linkKey/logs/:attemptId/client-event` |
| Hosted return | `GET v1/return/:attemptToken` |
| Certificate verify | `GET v1/verify/certificate/:publicId` |

Environment: `VITE_API_URL` (edge base), `VITE_SEND_NOT_FOUND_TRANSLATIONS`, `VITE_MY_TAILSCALE`. The SPA talks only to `checkout-edge` under `/api`.

## 6. Operational usage

- **Debug a stuck payer:** check the status badge and reference; `VERIFYING`/`UNKNOWN` means "do not pay again", not "failed".
- **Debug a missing return button:** confirm the link has a redirect URL and the host is on the application allowlist.
- **Debug a redirect:** inspect the `HTTP_REDIRECT` URL/method/form fields and the allowlist.
- **Debug an OTP:** confirm length, attempt count and the server resend counters; the SPA does not reveal whether a subscriber exists.
- **Debug the stream:** confirm `text/event-stream`, the attempt id and `Last-Event-ID` handling; the page falls back to polling, then reload.
- **Debug a 404:** use the Go Back action; there is no checkout home page.

## 7. Status and deviations

Implemented (2026-12-17 additions): explicit provider badge and server-gated umbrella — `runtime-config.js` loading, `sandboxCapability.ts` normalisation, provider/test-mode fields, server-gated inspector hiding for official providers/denials, EN/AR keys. Earlier: summary/breakdown, rail cards/fields, initiate/confirm/resend/cancel/client events, five renderers with redirect/script allowlists and SDK configure, SSE with Last-Event-ID and polling fallback, resume after reload, receipt with allowlisted return, terminal/load error states, hosted-return status page, certificate verification, sandbox inspector, RTL/Arabic normalization and responsive single-column layout.

Partial: `SUMMARY` is unused as a visible state; embedded providers not on the allow-list need server `allowed_origins` data; no payer receipt email; a late success after `ERROR` needs a reload; `/` is still a redirect to 404.

## 8. Verification and tests

Set CHECKOUT_CAPTURES to a private local directory when running the checkout Playwright suite to capture the 32 synthetic review images in English and Arabic, at 360 and 1280px. These are review outputs, not approved visual baselines. Physical keyboards, assistive technologies and moderated usability remain manual verification items.

- `tests/e2e/checkout/pay.spec.ts` renders the payer surface, checks no horizontal overflow and asserts `#app` has no transform; it also verifies Sandbox pay-summary provider badges/test-mode notice and the help drawer provider identity.
- `tests/e2e/checkout/a11y.spec.ts` covers accessibility basics.
- `tests/e2e/checkout/certificate-verify.spec.ts` covers the valid/expired/revoked/unknown certificate states.
- `tests/e2e/checkout/payer-resilience.spec.ts` covers load/retry/resume and terminal-state handling.
- `tests/e2e/exhaustive/exhaustive-checkout-surface.spec.ts` checks `/pay/test-key` across viewports/locales/themes.
- `tests/unit/checkout-redirect.test.ts` covers allowlist/scheme/host matching; `frontend-security-checkout.test.ts` pins security/embed rules; `sandbox-provider-ui.test.ts` and `ci-content-playwright-gates.test.ts` pin provider-identity wiring and CI Playwright gates.
- `backend-rs/bins/checkout-edge/src/service.rs`, `tests/core_internal_client.rs` and core checkout tests (`checkout/{service,inbound_writes}`) cover routing, plane-aware return/SSE, inbound correlation/credential/IP binding, policy/identity and status proxying.

The Playwright suites need the preview stack; the unit/static tests do not. Audit-closure verification (2026-12-17): checkout-front type-check/build pass; mocked Playwright admin+merchant+checkout 176 passed / 11 live skips; root Vitest 62 files / 680 tests.

## 9. Source references

### Design

- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` — checkout deployment/help context.
- `design/07-guides-and-academy/complete_zero_to_hero_guides_and_academy_specification.md` — collection modes and trusted-success facts.
- `design/15-system-finalization/00_full_system_finalization_plan.md` — F1 checkout capture/settlement, hydration, SSE resume and Arabic fixes.

### Code

- `checkout-front/src/{router,layouts,pages,components,utils,constants}/**`
- `backend-rs/bins/checkout-edge/src/**`, `backend-rs/bins/core-rs/src/routes/checkout/**`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-12-02 — Current: `/pay/status`, state reset/resume, SSE Last-Event-ID + polling, OTP resend counters, SDK configure, push/transfer cancel, Arabic phone/locale fixes, 404 fixed.
- 2026-11-16 — Degraded-route canary note.
- 2026-11-13 — Sandbox checkout inspector.
- 2026-11-03 — Initial canonical payer-flow part.

- 2026-12-17: Runtime-config script, pay-summary provider/executionPlane/testMode/sandboxInspector capability fields, provider badge, localized test-mode notice and server-gated inspector (hidden for official providers/denials); EN/AR copy added; the help drawer also shows provider identity and test-mode notice (Playwright `pay.spec.ts`), while the per-rail banner stays provider-agnostic.
- 2026-12-17 (audit closure): Per-rail provider identity/capability metadata projected from server; checkout-edge plane-aware return (`sbx_` 404 fallback to Sandbox) and inbound relay; provider badge/test-mode notice retained in drawer/banner; checkout inspector/hosted security and error surfaces fixed; external official-provider live certification remains BLOCKED_EXTERNAL.
- 2026-12-27 (checkout state, errors, receipts, and provider capsules): `GET /pay/:linkKey` now evaluates link state, expiry, merchant/application/wallet status and finite-slot availability (`canPay`, `unavailabilityReason`, `entityStatus`, `useCount`, `confirmedCount`, `activeLockedCount`, `unknownCount`, `availableSlots`) and suppresses payable rails when `!canPay`; checkout resumes a payer's own saved attempt first and otherwise shows a calm `UNAVAILABLE` phase. `POST /initiate` returns specific 409 codes/messages/details (`PAYMENT_LINK_COMPLETED`, `PAYMENT_IN_PROGRESS` with `ACTIVE_IN_PROGRESS`/`UNKNOWN_IN_PROGRESS`/`LINK_SLOTS_IN_PROGRESS`), and `checkout-front` routes definitive pre-provider 409 rejections to `UNAVAILABLE` instead of mislabelling them as uncertain lost payments. `pg-flow-engine` preserves specific provider decline codes (`INSUFFICIENT_FUNDS`, `LIMIT_EXCEEDED`, `ACCOUNT_FROZEN`, `CARD_EXPIRED`, `INVALID_PIN`, etc.), and core emits payer-safe allowlisted `canonicalError` values across initiate/confirm/capture/logs. `receiptPdf.ts` replaces `file-saver` with a zero-dependency blob downloader, font-wait timeout and static import in `useReceipt.ts`. `PgProviderBadge` is redesigned as a unified hairline-divided segmented capsule (default) plus a subtle customer-facing checkout variant, and Live rail cards no longer repeat provider/plane chips.
- 2026-12-28 (OTP abandonment window tracking): `checkout-front` now keeps one `trackCheckoutWindow` view identity per `(document, attemptId)` across transient non-terminal statuses (such as SSE `AUTHORIZING` during a rejected OTP retry) instead of replacing the key and orphaning the original open view, while gating `CLOSE` on `attemptStatus === "AWAITING_CUSTOMER"`.
