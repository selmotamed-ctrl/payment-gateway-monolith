---
id: checkout-ui.help
title: Checkout Help Center
status: partial
confidence: high
last_verified: 2026-12-18
verified_against: round3-remediation-2026-12-18
code:
  - checkout-front/src/components/help/CheckoutHelpDrawer.tsx
  - checkout-front/src/components/help/PerRailInstructionsBanner.tsx
  - checkout-front/src/components/renderers/types.ts
  - checkout-front/src/pages/pay/[linkKey]/index.tsx
  - checkout-front/src/constants/i18nCatalogue.ts
  - checkout-front/src/utils/security/embedPolicy.ts
  - backend-rs/bins/core-rs/src/routes/checkout/pay.rs
  - backend-rs/bins/core-rs/src/seed/base.rs
  - backend-rs/bins/core-rs/src/seed/data/guides.json
  - admin-front/src/pages/settings/checkout-help/index.tsx
design_sources:
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md
  - design/07-guides-and-academy/complete_zero_to_hero_guides_and_academy_specification.md
  - design/07-guides-and-academy/guide_system_design_and_content.md
tests:
  - backend-rs/bins/core-rs/src/routes/checkout/pay.rs
  - tests/e2e/checkout/pay.spec.ts
  - tests/unit/sandbox-provider-ui.test.ts
  - tests/unit/ci-content-playwright-gates.test.ts
  - tests/e2e/checkout/a11y.spec.ts
  - tests/e2e/exhaustive/exhaustive-checkout-surface.spec.ts
gaps:
  - The help drawer renders the provider classification badge and localized test-mode notice (from `providerIdentity`/`providerSource`/`executionPlane`/`testMode` on the summary or selected rail, with EN/AR fallback notice); the per-rail instructions banner remains provider-agnostic and live browser certification against a real official-provider sandbox is `BLOCKED_EXTERNAL` (controlled fixtures and mocked Playwright pass).
  - The admin Checkout Help page edits the platform support configuration only; there is no admin UI for per-rail `help_guide_json`.
  - Disabling support hides contact and FAQ, but the help drawer, state guidance, payment reference and per-rail banner remain.
  - There is no dedicated checkout help route/deep link; help is a drawer on the payer page.
  - "`supportConfig.channels` is a redundant flat list derived from the platform contact fields."
  - No help-content analytics, feedback capture or read tracking exists.
---

# Checkout Help Center

## 1. Purpose and scope

This part owns the payer-facing help center in `checkout-front`:

- The per-rail instructions banner on the payment form.
- The "Help & Support" slide-over drawer on the payer page.
- The `supportConfig` projection from the admin-managed platform setting.
- The per-rail `helpGuide` projection from the rail record.
- State-aware guidance for in-flight, unknown, failed, expired and cancelled attempts.
- The actual hide behavior when support is disabled.

It does not own the admin support settings page, merchant guide, admin guide or the checkout phase machine. It records the separation between platform support configuration and per-rail guides.

## 2. Design intent

1. **The payer never needs a second request for help.** Support details and per-rail walkthroughs travel with the payment-link summary.
2. **Help is contextual to the selected rail.** The banner and guide explain the exact steps, prerequisites and troubleshooting for the rail in use.
3. **Help is state-aware.** `VERIFYING`/`UNKNOWN`/`FAILED`/`EXPIRED`/`CANCELLED` gets a clear "do not pay again" or "safe to retry" message.
4. **Support is centrally controlled.** The admin edits one platform setting for channels, working hours and FAQ; the change applies to all links.
5. **Merchant contact is optional and separate.** The platform can show its own channels, the merchant's, both or neither.
6. **Per-rail guides are content, not code.** The rail record carries bilingual steps, prerequisites and troubleshooting.
7. **The payer can always copy the reference.**
8. **Disabling support does not break the payment flow.**

## 3. As-built architecture

### 3.1 The two data sources

| Data | Source | Projection |
| :--- | :--- | :--- |
| Platform support config | `platform_settings` key `checkout.support_config` | `build_checkout_support_config` in `backend-rs/bins/core-rs/src/routes/checkout/pay.rs` |
| Per-rail guide | `rails.help_guide_json` (seeded from `backend-rs/bins/core-rs/src/seed/data/guides.json`; rails inserted by `seed sandbox-providers` receive a generated bilingual guide from their manifest rail instructions/required fields unless one exists) | `visibleRails[].helpGuide` in `GET v1/pay/:linkKey` |

The checkout page receives both in `PayLinkSummary.supportConfig` and `RailDescriptor.helpGuide`.

### 3.2 Support config shape

```text
SupportConfig {
  enabled: boolean
  working_hours_ar: string | null
  working_hours_en: string | null
  platform: { phone, whatsapp, email } | null
  merchant: { phone, email, tradeName } | null
  faq_items: Array<{ q_ar, a_ar, q_en, a_en }>
  channels: string[]
}
```

Projection rules:

- If the setting is absent, not an object, or `enabled !== true`, return `null`.
- If `show_platform_contact` is not false, include the platform phone/WhatsApp/email.
- If `show_merchant_contact` is not false, include the merchant phone/email/trade name from the loaded link.
- Pass through working hours, FAQ items (null-coalesced) and a flat `channels` list derived from non-empty platform channels.
- The projection excludes the setting's other fields; only the support-facing shape leaves the server.

The admin form defaults both `show_*` values to true and saves `checkout.support_config` as a new immutable platform-setting version. Core writes `CHECKOUT_SUPPORT_UPDATED` and `CHECKOUT_SUPPORT_EDIT_CHECKLIST`. The admin preview is not the actual drawer.

### 3.3 Per-rail help guide shape

```text
RailHelpGuide {
  steps_ar: string[]; steps_en: string[]
  prerequisites_ar: string[]; prerequisites_en: string[]
  troubleshooting_ar: Array<{ q_ar, a_ar }>
  troubleshooting_en: Array<{ q_en, a_en }>
}
```

`seed/data/guides.json` defines `railHelpGuides` for 14 rails: `edfali`, `sadad`, `moamalat_card`, `cbl_lypay`, `lypay`, `mypay`, `tlync`, `mobicash`, `onepay`, `yussor`, `sahara`, `mpgs`, `evo_pay`, `neompay_wallet`. A rail without a guide returns `helpGuide: null`; the banner hides and the drawer omits the rail section. The admin portal has no rail-guide editor; rails are seeded and the admin Rails page manages catalog fields, labels and metadata, not `helpGuideJson` content.

### 3.4 Per-rail banner

`PerRailInstructionsBanner.tsx` renders when `selectedRail.helpGuide` exists: a region titled "How to pay with <rail>", an expand/collapse button (default expanded), a help button, prerequisite pills, numbered steps and localized fallback (Arabic first, then English; English first, then Arabic). It is independent of `supportConfig.enabled`; disabling support does not hide it.

### 3.5 State-aware drawer

`CheckoutHelpDrawer.tsx` is a `SlideOverDrawer` (width 440) titled "Help & Support". It composes:

1. **State guidance** for the current attempt status.
2. **Provider and test mode** — a `PgProviderBadge` from the summary/selected-rail provider fields and, when `resolveTestMode` is true, the localized test-mode notice (`testModeNotice` from the server or the default EN/AR string).
3. **Payment reference** with a copy action when a reference exists.
4. **Per-rail guide** from the selected rail.
5. **FAQ** from `supportConfig.faq_items`.
6. **Contact support** from the platform and merchant blocks.

| Status | Tone | Message summary |
| :--- | :--- | :--- |
| `VERIFYING` | info | The platform is verifying; do not pay again; status updates automatically. |
| `UNKNOWN` | warning | Could not confirm yet; do not pay again; wait/refresh; contact support with the reference. |
| `FAILED` | error | Attempt did not complete; try another method; if charged, contact support with the reference. |
| `EXPIRED` | warning | Payment window expired; do not use the old reference; start a new payment. |
| `CANCELLED` | warning | Payment was cancelled; if charged, contact support with the reference; otherwise start again. |
| Other | none | No state block. |

The drawer always shows the reference when one exists. Contact behavior: platform WhatsApp builds `https://wa.me/<digits>?text=<encoded help message>`; phone uses `tel:`; email uses `mailto:` with a localized subject and a body containing the link key and reference; merchant name/phone/email render when present; if support is enabled but no channel and no working hours exist, it shows "No contact details are available right now." The message includes the link key and reference (or `N/A`). The drawer does not close or reset the payment form.

### 3.6 Actual hide behavior

When `checkout.support_config.enabled` is false, the projection returns `null`, so **contact support**, **FAQ** and **working hours** hide. The header help button, drawer, state guidance, reference copy, per-rail guide and banner remain. The setting is a support-channel switch, not a global help kill switch; the admin warning describes the contact block.

### 3.7 Localization and fallback

- `currentLocale` comes from the checkout locale adapter (`ar`/`en`).
- Rail display names fall back between Arabic and English.
- Steps/prerequisites/troubleshooting use the selected language first, then the other.
- FAQ items are filtered to complete localized pairs.
- Working hours fall back between languages; section titles are bilingual inline.

### 3.8 Separation from admin/merchant help

- Admin contextual help uses the 33-screen context map and the 15-book guide; it does not read `supportConfig`.
- Merchant contextual help uses M/D chapters; it does not read `supportConfig`.
- Checkout help reads `supportConfig` and `helpGuide`; it does not read admin/merchant guide content.
- The admin `/settings/checkout-help` page is the only authoring surface for the platform support config.
- Per-rail content is seeded and has no admin authoring surface.

## 4. Contracts and invariants

1. **Help data travels with the payment-link summary.** No second help request.
2. **`enabled: false` returns `null` supportConfig.** The drawer tolerates null and still renders state/reference/rail help.
3. **Only enabled support exposes platform/merchant contacts and FAQ.**
4. **Merchant contact is link-derived**, not a merchant-supplied free-form block.
5. **Per-rail guides are bilingual arrays** with cross-language fallback.
6. **The drawer never changes payment state.**
7. **The banner is independent of support enabled.**
8. **The reference copy is a convenience and does not prove payment.**
9. **No secrets are shown.** Support details are business contact data; OTP/PAN are never placed in the drawer.
10. **The admin setting is versioned.**

## 5. Surface

| Surface | Location |
| :--- | :--- |
| Public summary + support/help projection | `backend-rs/bins/core-rs/src/routes/checkout/pay.rs` |
| Support setting | `platform_settings` key `checkout.support_config` |
| Support/rail-guide seed | `backend-rs/bins/core-rs/src/seed/{base.rs,data/guides.json}` |
| Admin config page | `admin-front/src/pages/settings/checkout-help/index.tsx` |
| Admin endpoints | `v1/admin/settings/checkout-support`, `/history`, `/summary`, `/summary/export` |
| Payer banner | `checkout-front/src/components/help/PerRailInstructionsBanner.tsx` |
| Payer drawer | `checkout-front/src/components/help/CheckoutHelpDrawer.tsx` |
| Payer page mount | `checkout-front/src/pages/pay/[linkKey]/index.tsx` |

## 6. Operational usage

- **Enable support:** set `enabled`, configure at least one platform or merchant channel, set working hours, review FAQ, save. The change creates a version and affects new link fetches.
- **Disable support:** expect contact and FAQ to disappear; the drawer, state guidance, reference and rail guide remain. Update support scripts accordingly.
- **Add a per-rail guide:** edit `seed/data/guides.json`, reseed and confirm the rail is visible with `helpGuide` in the summary; there is no admin UI.
- **Debug missing contact:** check `enabled`, `show_platform_contact`/`show_merchant_contact` and whether the link has merchant contact data.
- **Debug missing FAQ:** check `enabled` and whether the localized question/answer pair is complete.
- **Debug missing banner:** check `selectedRail.helpGuide`.
- **Debug a support message:** use the reference shown in the drawer; never ask for an OTP or PIN.

## 7. Status and deviations

Implemented: data-driven support projection, 14 per-rail guides, per-rail banner, state-aware drawer, reference copy, bilingual fallback, WhatsApp/phone/email deep links with reference-aware messages, versioned admin config with preview/history/diff/summary export, and the actual hide matrix.

Partial: support disabling hides contact/FAQ but not the whole help center (the warning can be read too broadly); per-rail authoring is seed-only; the admin subtitle mentions per-rail instructions the page cannot edit; no analytics/feedback; no dedicated help route.

Known risks: "per-rail instructions" wording implies an authoring capability that does not exist; disabling support does not remove state guidance/reference/rail guide/banner; stale or missing seeded guides reduce help; merchant contact may be missing/stale; support flows must never ask for OTP/PIN.

## 8. Verification and tests

- `backend-rs/bins/core-rs/src/routes/checkout/pay.rs` includes unit tests for the support projection (platform hidden, merchant shown, channels, FAQ, disabled → null).
- `tests/e2e/checkout/pay.spec.ts` renders the payer surface, verifies the Sandbox pay summary provider badge/test-mode notice and opens the help drawer to assert the provider badge and localized test-mode notice; `tests/unit/sandbox-provider-ui.test.ts` guards the drawer wiring and shared `dc` factory; `tests/unit/ci-content-playwright-gates.test.ts` pins the CI Playwright/content gates.
- `tests/e2e/checkout/a11y.spec.ts` covers accessibility basics.
- `tests/e2e/exhaustive/exhaustive-checkout-surface.spec.ts` covers the surface across viewports/locales/themes.
- Audit-closure verification (2026-12-17): `pay.spec.ts` 6/6, checkout-front type-check/build pass, mocked Playwright admin+merchant+checkout 176 passed / 11 live skips.

The backend test needs PostgreSQL only when run with the DB suites; the Playwright suites need the preview stack. There is no dedicated unit test for the full support-disable hide matrix.

## 9. Source references

### Design

- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` — checkout/help deployment context.
- `design/07-guides-and-academy/complete_zero_to_hero_guides_and_academy_specification.md` — collection modes and trusted-confirmation terminology.
- `design/07-guides-and-academy/guide_system_design_and_content.md` — admin guide content (not checkout behavior).

### Code

- `checkout-front/src/components/help/**`, `pages/pay/[linkKey]/index.tsx`
- `backend-rs/bins/core-rs/src/routes/checkout/pay.rs`
- `backend-rs/bins/core-rs/src/seed/{base.rs,data/guides.json}`
- `admin-front/src/pages/settings/checkout-help/index.tsx`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-12-02 — Historical: Rust projection/seed paths, 14 rail guides, versioned admin config, hide matrix.
- 2026-12-17 — Provider identity/testing-mode badges and server-gated Sandbox inspector live on the payer page; the help drawer also renders provider identity and test-mode copy (EN/AR) with Playwright/unit coverage; banner configuration and guide shape unchanged.
- 2026-12-17 (audit closure) — Help drawer provider/test-mode projection verified against per-rail server fields, checkout i18n/error/embed-policy fixes, Sandbox inspector per-rail/provider capability gating; external official-provider live certification remains BLOCKED_EXTERNAL.
- 2026-11-03 — Initial canonical checkout help part.
