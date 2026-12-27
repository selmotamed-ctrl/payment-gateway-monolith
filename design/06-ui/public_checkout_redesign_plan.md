# Public checkout redesign · Live and Sandbox

**D-30 · Proposed · 27 December 2026**
[Research report](../../docs/deep-research-reports/checkout-page-redesign-report.md) · [Current payer flow](../../project-design/parts/05-checkout-front/00-payer-flow.md) · [Help](../../project-design/parts/05-checkout-front/01-help-center.md) · [Checkout edge](../../project-design/parts/02-edge-services/03-checkout-back.md)

## 1. The experience to build

A customer opens a payment link on a small phone. They recognize the shop, read the total including fees, and tap their wallet. The phone number field appears immediately under the wallet name. The page moves only enough to reveal that field. They type the entire number without a second tap. They request a code, leave for Messages, return to the same challenge, paste and confirm. A slow bank gets a calm status message. A completed payment gets a clear receipt they can keep on screen.

**One page, one active task, one clear next action.** Keep the merchant and total in a stable summary. Expand details at the point of selection. Once an attempt exists, replace the choice area with the required action or its outcome. Use this structure for both environments, both languages and every provider.

**First delivery** is a narrow regression fix for typing and focus. Ship it independently of visual work. **First design review** is a working 360px Arabic wallet payment from link to receipt, plus its interrupted version. A static landing screen cannot prove this design.

### How the report changes the product

| Research input | Decision and reason |
|---|---|
| §§1–2, trust and local use | Give the merchant, amount and next action the strongest hierarchy. Use real merchant data and text fallbacks. Keep gateway branding restrained. Test comprehension locally before treating regional assumptions as facts. |
| §3, adaptive layout | Choose inline expansion over a grid followed by a separate form, which separates cause and effect. A wizard adds navigation for short flows. A persistent desktop summary keeps long forms legible without forcing two columns onto a phone. |
| §3, preselection | Preserve the explicit-choice rule even for one method. Show a single full-width “Use [method]” row with instructions. Do not infer consent from ordering, past payments or device width. Revisit only after product review and a comprehension test. |
| §§3–5, accessible controls | Adopt large targets, permanent labels, one OTP control and an inline action. Keep radio choices and editable controls as siblings. Test arrow navigation before adopting any new shared primitive. |
| §6, platform and payment safety | Preserve existing Decimal, attempt, stream, renderer and authorization contracts. The report's proposed statuses, storage policies, provider requirements, fee rules and numeric representation are hypotheses until matched to the repository and provider contracts. |
| §7, evidence | Combine deterministic browser checks with actual keyboards, screen readers and moderated sessions. Treat numerical targets below as proposed acceptance goals. No measured conversion improvement is claimed. |

Out of scope are merchant portal redesign, provider onboarding, fee policy changes, a new payment protocol and changes to public certificate verification. Protect the certificate route from style leakage. Reassess the report's external legal and provider claims separately if a future change depends on them.

## 2. Design specification

### A payment sheet with a receipt-like summary

Use an uninterrupted pale canvas. Align a small gateway mark, language switch and Help along the top. A square merchant mark sits beside the merchant name, followed by the purpose and a large total. A thin rule separates the total from optional details. In the active area use a white surface, crisp labels, generous spacing and a single deep blue primary action. The selected method gains a tinted header and a checked circle. Keep the receipt in the same visual position as the form. Replace the button with a check and a plain outcome heading once success is confirmed.

No sidebar, decorative dashboard metrics, rotating banners, stock photography, generic padlocks, promotional content or unverified “verified” badges. A missing logo leaves a typographic merchant name. Never let a merchant image recolor controls or displace the amount.

**360 × 800 · selected wallet** — illustrative content, illustrative fee from the summary. The first view uses compact rows in place of the expanded content. The action stays in document flow.

~~~text
  Gateway                العربية   Help

  [logo]  Olive Books
          Order 482
  Total payable            LYD 125.500
  Includes fee LYD 0.500       Details ▾

  How would you like to pay?
  ┌──────────────────────────────────┐
  │ ◉  Mobile wallet       [logo]    │
  │    Confirm by SMS                │
  │                                  │
  │ Registered phone number          │
  │ [ 091 234 5678                 ] │
  │ Your wallet sends a code here.   │
  │                                  │
  │ [       Send code              ] │
  └──────────────────────────────────┘
  ○  Bank card                 [logo]
  ○  Approve in banking app    [logo]
~~~

**1280 × 800 · challenge** — mirror the two regions in Arabic using logical CSS. DOM and reading order stay summary then task.

~~~text
  Gateway                                             العربية   Help
  ┌─────────────────────────┐  ┌─────────────────────────────────────┐
  │ Olive Books             │  │ Enter the verification code         │
  │ Order 482               │  │ Sent to the number ending in 78     │
  │                         │  │                                     │
  │ Order       LYD 125.000 │  │ Verification code                   │
  │ Fee         LYD   0.500 │  │ [                                 ] │
  │ ─────────────────────── │  │ Resend in 00:24                     │
  │ Total       LYD 125.500 │  │ [ Confirm and pay LYD 125.500     ] │
  │                         │  │ Cancel payment (when supported)     │
  └─────────────────────────┘  └─────────────────────────────────────┘
~~~

**Arabic · uncertain outcome** — align start at the right. Isolate the amount and reference as separate directional runs.

> **جارٍ التحقق من حالة الدفع**
> مكتبة الزيتون · 125.500 د.ل
> لم تصلنا النتيجة بعد. لا تدفع مرة أخرى.
> رقم المرجع ⁦AB-482⁩
> **تحقق من الحالة** · مساعدة

Use a status action only if the server can refresh the same attempt. Otherwise show the existing reconnect state, reference and help.

### Layout rules

| Available width | Geometry and behavior |
|---|---|
| 320–359 | 12px outer inset, 16px surface inset. Stack fee and total labels above long amounts. Allow header actions to wrap. No nested cards consuming another inset. |
| 360–599 | 16px outer and 20px inner inset. Compact summary with expandable breakdown. Keep customer-paid fees visible when collapsed. |
| 600–959 | Center a single column up to 600px. Use 24px surface inset. Keep fields single column. |
| ≥960 | Center a 1040px maximum composition with 24px outer clearance and 32px gap. Allocate roughly 38% of remaining space to summary and 62% to task. Summary may stick 24px from top only if it fits. Disable stickiness on short viewports and zoom reflow. |

Start with an 8px spacing rhythm plus 4px details. Use 24px between sections, 16px between fields, 8px label to control, 4px control to feedback. Minimum heights are 56px for method rows, 52px for primary actions, 48px for fields and 44px for auxiliary targets. Allow all to grow with text. Reserve 40px for the merchant mark and 32px for a provider mark, with contained aspect ratio. Avoid duplicate accessible names when adjacent text names the logo.

### Checkout theme contract

Implement checkout-scoped aliases in the shared token system. Scope them to the payer layout and its owned overlays, including help. Respect existing user theme preferences. For dark mode map to shared dark surfaces and retest each contrast pair. Use the light study below as the initial visual reference.

| Proposed alias under --pg-checkout- | Starting value | Application |
|---|---|---|
| canvas / surface / selected | #F6F8FA / #FFFFFF / #EFF6FF | Background, form, chosen header |
| ink / secondary | #0F172A / #475569 | Amount, labels, hints |
| rule / input-border | #E2E8F0 / #64748B | Decorative divider versus essential field boundary |
| action / pressed | #0B57D0 / #0842A0 | White CTA text, selected stroke, active feedback |
| success / danger / warning | #137333 / #C5221F / #8A4B08 | Pair icon and words with color |
| radius-surface / radius-field | 16px / 10px | One outer surface, softer internal corners |
| focus | 3px outline, 2px offset | Visible against both control and surrounding surface, system colors in forced colors |

Verify text contrast ≥4.5:1 and essential boundaries and focus ≥3:1 against actual rendered neighbors. The report's #94A3B8 border is too light on white for the proposed boundary target. Use an inset selection stroke or reserve its width to prevent movement.

Start with existing local fonts. Compare IBM Plex Sans Arabic and IBM Plex Sans against the installed pair using real receipts, long names and 200% text. Adopt only with verified licensing, local WOFF2 assets and no material loading regression. Amount 32/40px mobile, 40/48px desktop, weight 600 and tabular digits. Task heading 22px/600, labels 16px/600, body and inputs 16px minimum, helper 15px. Use rem equivalents. Body line height 1.7 Arabic and 1.5 English. No Arabic tracking. Use logical alignment, isolated references and LTR digit runs. Mirror directional arrows only. Keep QR, provider marks and numbers intact.

Motion is short and interruptible. Give immediate pressed feedback, 120ms color changes, 160ms task fade and a single 220ms success check. No animated form height, automatic carousel, confetti or delay before interaction. Reduced motion removes transitions and smooth scrolling. Reserve space for logos, summaries and loading placeholders. Avoid a ticking announcement every second.

## 3. Interaction contract

### Choosing and changing methods

Use only server-provided visibleRails, preserving eligibility and order. Translate technical collection modes into a short instruction such as “Confirm by SMS” only when the action is known. Always show the localized name. For two through six methods show one list. For seven or more, test headings only when authoritative categories exist and preserve ordering. Keep every choice reachable. Never place methods behind a horizontal swipe. Zero choices gets a clear explanation and a safe way back or help.

Keep the existing single-choice semantics for multiple methods. Each row owns a radio, and its adjacent panel has a heading labelled by the choice. Inputs are never descendants of a radio. One tab stop enters the group. Arrows move the selected choice, Space selects, Tab reaches the active fields then the action. Render exactly one panel. Test traversal in both directions. If moving the selection would discard a populated form, require an explicit **Change method** action before returning to the list, with an explanation of what will be cleared. Cancel preserves the draft and focus. Never silently clear a draft on an arrow key. No draft crosses methods.

Once submission starts, freeze method changes until the server establishes a safe outcome. An available cancel command is a request. Wait for its outcome. Never use a local reset as confirmation that the provider stopped.

### Viewport and keyboard choreography

One coordinator handles intentional transitions. Give each transition a sequence number. Await the Vue DOM update and next frame, discard stale work, then measure the target against the visual viewport, safe areas and visible overlays. Prefer native scrolling inside the page. If the selected row and first label/control already fit with 16px clearance, do nothing. Otherwise move the minimum distance to reveal them. On very short screens prioritize the control and label. Cancel pending movement on user scroll, typing, a different selection or navigation. Never scroll from a general render effect.

| Event | View and focus | Feedback and next action |
|---|---|---|
| Arrive or refresh | Reserve the summary and method area. Resolve resumable attempts before enabling a new payment. No keyboard. | Busy state then one heading. Fresh link offers methods. Resumed link shows the actual challenge or outcome. |
| Tap method | Open inline, keep focus on the chosen control. Reveal first field or fieldless action. No programmatic keyboard. | Checked state and localized instruction. No submission. |
| Keyboard select | Retain the radio while navigating. Reveal selected row. Tab enters the active panel. | Announce choice and panel relationship once. |
| Change method before submission | Restore list focus to previous method. Confirm draft disposal when necessary. | Dispose of sensitive values and errors only on confirmed switch. Repeat selection is a no-op. |
| Type, paste, compose, receive stream update | No focus, scroll, remount or caret change caused by application code. | Remove corrected errors promptly. No per-character live announcements. |
| Keyboard opens or rotates | Let browser reveal input. Correct actual occlusion after viewport settles only if still focused. | Keep inline CTA reachable by normal scroll. No fixed bottom obstruction. |
| Blur or submit invalid | Validate completed input on blur. On submit focus first invalid field with preventScroll and reveal its label, field and error once. | Associate error by ID. For multiple errors give a linked count summary without a second focus move. |
| Submit valid | Lock duplicate entry synchronously. Keep button dimensions and focus stable. | Show progress verb. Announce once, then offer only actions valid for the returned state. |
| New challenge | Move focus once to task heading on user-initiated transition. Reveal instructions. | Next Tab or tap enters code. Preserve SMS suggestions. No forced keyboard after async response. |
| Incorrect code or resend | Keep the same input mounted. Select rejected code for correction when already editing. Preserve resend focus on success. | Announce failure or resend result and actual remaining allowance. No reset of the attempt. |
| Help, language, inspector | On close restore trigger and reading position. Language changes relabel in place. | Preserve entered data and selection. Never remount provider widgets for a locale change. |
| Stream disrupted or app resumed | Retain challenge and focus if still applicable. Reconcile same attempt. | Non-blocking connection notice. No automatic repeat charge. |
| Outcome replaces active task | Focus result heading once if prior task disappears. Avoid interrupting an open help dialog. | Speak outcome once. Repeated snapshots never steal focus or scroll. |

### Dynamic form and OTP rules

Use the provider descriptor as the field contract. Map options to PgAutocomplete, text and digit identifiers to PgTextField, dates to the shared date control if supported. Use permanent labels, localized hints, explicit optional markers, autocomplete and inputmode matched to the field. Only request data the provider requires. A reason for asking belongs beside an unfamiliar field.

- Preserve leading zeros and mixed-direction editing. Support Arabic-Indic, Persian and Latin digits where appropriate. Normalize after composition and at a well-defined validation boundary. Pass supported phone forms including 00218 through the existing normalizer. Do not invent provider prefixes, code lengths or card rules.
- Preserve masking and hosted entry boundaries. Never move provider-hosted secrets into checkout state. No new raw credential persistence, replay capture or field-value logs.
- Keep one semantic OTP input with numeric keyboard for numeric codes, one-time-code autocomplete, paste, descriptor length, explicit confirmation and Enter parity. No automatic financial submission on the final digit. Honor server resend budgets and cooldowns.
- Keep amounts and fees from PayLinkSummary. Reuse utils/money.ts and Decimal, including three-place LYD display. Validate presence before formatting. Missing totals block submission rather than displaying a fabricated zero. Show the payer's fee and total before commitment. If the server changes the payable total, pause for fresh review. Never calculate or override a fee in the UI.
- Use a truthful verb. “Send code” requires a known code request. Use “Continue” for a known non-charging handoff and “Pay [total]” for a charge. If action semantics are unclear, resolve the contract before releasing copy.

### English and Arabic review samples

| English | Arabic |
|---|---|
| Total payable | إجمالي المبلغ المستحق |
| Includes a fee of {fee} | يشمل رسومًا قدرها {fee} |
| Choose how to pay | اختر طريقة الدفع |
| Change payment method | تغيير طريقة الدفع |
| Enter the phone number registered with your wallet. | أدخل رقم الهاتف المسجّل في محفظتك. |
| Send code | إرسال الرمز |
| Enter the {length}-digit code | أدخل الرمز المكوّن من {length} أرقام |
| Confirm and pay {total} | تأكيد ودفع {total} |
| We’re checking your payment. Please don’t pay again. | نتحقق من حالة الدفع. لا تدفع مرة أخرى. |
| Payment complete | تم الدفع بنجاح |
| Return to {merchant} | العودة إلى {merchant} |
| Test payment · Sandbox | دفعة تجريبية · بيئة الاختبار |

Review number agreement with a native Arabic speaker. Prefer length-independent wording where pluralization is unavailable. Keep both catalogues in checkout-front/src/constants/i18nCatalogue.ts synchronized.

## 4. Payment lifecycle and recovery

Use the existing phases as the source for presentation. The diagram describes views and guards, without adding competing payment state.

~~~mermaid
flowchart TD
  Load[Load summary and resume] -->|fresh and eligible| Form[FORM]
  Load -->|saved attempt| Sync[Read current attempt]
  Load -->|unavailable| Stop[Unavailable or expired]
  Form -->|valid explicit action| Send[Submitting]
  Send -->|provider action| Action[ACTION]
  Send -->|response lost| Hold[Outcome uncertain]
  Send -->|snapshot| Sync
  Action -->|confirm, return or cancel response| Sync
  Action -->|response lost| Hold
  Hold -->|same intent only| Sync
  Sync -->|action required| Action
  Sync -->|authorizing, verifying or unknown| Wait[CONFIRMING]
  Wait -->|status event or reconnect| Sync
  Sync -->|succeeded| Receipt[RECEIPT]
  Sync -->|terminal non-success| Result[ERROR with reason]
  Result -->|server permits new attempt| Form
~~~

| Surface | Preserve and improve | Forbidden shortcut |
|---|---|---|
| Load failure, expired, unavailable, exhausted uses | Distinguish temporary loading errors from definitive link states. Offer retry of the read when safe. A completed single-use link shows only permitted information. | Inferring last payer identity or treating all errors as expired |
| OTP | Code field, instructions, cooldown, verify, supported cancellation | Reinitiating payment to resend |
| HTTP redirect | Explain destination, preserve allowlist and GET/POST handoff, give explicit recovery if blocked | Redirecting again on an unrelated rerender |
| Embedded provider | Stable mount, reserved space, accessible title, origin checks, integrity checks and teardown | Treating a client message as settlement |
| QR or payment code | High contrast unmirrored QR, numbered steps, textual alternative and supported deep link on same device | Assuming the customer owns a second phone |
| Push or transfer | Name the authorizing app, show supported details and proof upload, explain return | Treating app switching or timer expiry as failure |
| Pending or uncertain | Stable reference if available, plain instruction, same-attempt status and help. Keep last event cursor and degraded-stream handling. | Retry payment, “no money taken” or success before server evidence |
| Declined, cancelled, blocked, expired | Use safe reason-specific copy. Offer another method only after terminal confirmation and eligibility check. | Displaying internal risk reasons or always offering retry |
| Receipt and hosted return | Match merchant, amount, time and reference where available. Copy reference with feedback. Use validated merchant return action and preserve existing redirect contract. | Inventing receipt downloads, showing a token or trusting query-string success |

**Critical unknown to resolve before the new shell ships.** Simulate a lost initiation response before the browser obtains an attempt ID. Inspect what recovery the existing idempotency key actually supports across reloads and tabs. If no safe lookup exists, retain the uncertain state and route to support. Record a separate core/edge requirement for recovery. A redesigned client alone cannot guarantee cross-tab deduplication, especially for reusable links.

**Sandbox** uses the same tree and theme. Keep a compact persistent test label and an accessible test assistant trigger outside the payer form. Open the existing inspector on demand, preserve the actual viewport when closed, and test focus return. Server capability controls all test tools, including direct sbx_ URLs with denied capabilities. No live simulation commands or test secrets in customer UI.

## 5. Engineering plan

Paths below are relative to checkout-front/src unless otherwise noted. Inspect the installed toolchain before changing it. The checkout currently pins Vue and runtime-vapor 3.6.0-rc.16. Keep framework upgrades separate from the redesign.

| Existing seam | Change | Keep stable |
|---|---|---|
| layouts/checkout.tsx and pages/pay/[linkKey]/index.tsx | Separate merchant summary, method task, attempt task and result presentation. Keep the page as orchestration owner initially. | Link identity, route epochs, resume priority, stream cleanup, action commands |
| components/rail-cards/index.tsx | Replace the detached list-to-form handoff with one active inline panel. | Localized labels, rail code identity, explicit selection |
| components/rail-fields/index.tsx and utils/zReady.ts | Isolate field subscriptions and validation. Keep field descriptors stable for the selected schema. | Normalization contract, sensitivity, required and allowed values |
| components/renderers/* | Apply common headings, instruction, progress and recovery treatment around each renderer. | Provider lifecycle, event allowlists, OTP counters and proof upload |
| pages/pay/status/index.tsx | Share outcome presentation with the payer page. | Hosted return token resolution and disclosure rules |
| components/help/* and features/sandbox/SandboxCheckoutInspector.tsx | Contextual assistance and focus restoration | Provider instructions, capability checks and localization |
| packages/ui | Audit PgTextField, PgAutocomplete, FormField, focus and choice primitives first. Implement missing reusable primitives here with exports, tests and CATALOG.md. | Shared Vapor conventions, tokens, RTL, other portals |

### First-character focus regression protocol

**Observed in source.** The FORM branch places RailFieldForm after RailCards. Selection resets attempt state and clears the draft. Each field update spreads formValues into a new object, conditionally clears an error and invalidates the initiation key on changes. RailFieldForm maps descriptors and already supplies field.key on FormField. Neither the object replacement nor the key alone proves the focus failure. No browser reproduction has been performed during planning.

1. Build a deterministic fixture with a text field, numeric phone, select, conditional error and OTP. Reproduce separately on a real sandbox link and a mocked live summary. Capture the first failing build and browser.
2. In the test runner hold the actual input ElementHandle before typing. Record focusin/out, beforeinput, input, composition, selection offsets, node removal, component mount counts and scroll offsets without recording input values. Compare the node before and after each character, Vue flush and animation frame. A locator alone may silently resolve a replacement.
3. Mount PgTextField alone, then FormField, then RailFieldForm and finally PayPage. If the node changes, inspect ancestor content functions, Vapor list mapping, conditional branches, keys and dynamic component definitions. If the node survives, inspect explicit blur/focus, disabled toggles, normalization writes, overlays and native validity handling.
4. Fix the smallest failing boundary. Prefer stable module-level components, an identity based on rail code and field key, and per-field reactive writes if the trace implicates object replacement. Never key by value, error, locale, ticker or list position. Preserve normalization, changed-intent invalidation and draft cleanup. Never refocus after each character to hide a remount.
5. Replay typing during validation, summary refresh, countdown, language change and simulated slow updates. Confirm no stale field subscriptions or sensitive values remain after a real switch. Run the shared-control suite and other portal smoke tests for any shared fix.

### Delivery sequence and review gates

| Order | Work product | Exit evidence |
|---|---|---|
| 0 · Baseline | Inventory the real rail descriptors, fee modes, provider entry paths, tests, font assets and build output. Capture both locales at 360 and 1280. Trace resume, cancel, timeout and stream transitions. | Versioned before screenshots with synthetic data, reproducible focus trace, state/contract gap list and baseline asset sizes |
| 1 · Repair | Land the isolated focus regression test and minimal correction. Review resetAttemptState with cancelActive and the generic error retry. Prove an unsettled attempt cannot be discarded by a method change. | Red then green focus test and delayed-cancel, lost-response and stale-event tests. Keep any backend change separately reviewed. |
| 2 · Prototype | Build summary, method selection, first field, OTP, uncertainty and receipt with synthetic data. Test short and long names in Arabic first, then English. Compare inline reveal against current placement. | Review recordings of taps, keyboard and back navigation. Revise before porting remaining providers. |
| 3 · Shared foundation | Establish scoped tokens, localization, accessible controls, geometry and motion. Integrate with the real FORM branch and transition coordinator. | One, two, six and ten methods pass typing, keyboard, disclosure and responsive requirements. |
| 4 · All outcomes | Apply task shell to all five action renderers, status return, help, inspector, errors and receipt. Keep stream logic isolated from form rendering. | One sandbox completion and one interrupted journey per supported action family. Mock unavailable provider conditions and report coverage gaps. |
| 5 · Release candidate | Review visual diffs, device tests, security boundaries, performance and user sessions. Update canonical parts, tracker, help and affected UAT steps. | Evidence pack, unresolved risks, rollback rehearsal and explicit release decision |

Use separate reviewable changes. Fast-deploy completed verified fixes to local development under the existing workflow. No production rollout follows from this plan. Keep the previous frontend artifact available. Rehearse rollback with a pending attempt, then verify the same reference, action and receipt survive. Never clear payment state to roll back a layout.

## 6. Acceptance and evidence

Extend tests/e2e/checkout/pay.spec.ts, payer-resilience.spec.ts and a11y.spec.ts. Add focused interaction and screenshot suites. Use synthetic fixtures and isolated fake providers. Keep browser integration, actual sandbox transactions and physical-device results separate in the evidence log.

| ID | Reproducible pass condition |
|---|---|
| FOCUS-01 | With one initial tap, type ten characters individually. After each, the same connected input remains active with expected caret. Select and replace middle digits, paste and delete. Zero unexpected blur events. Repeat in Arabic and English. |
| FOCUS-02 | Repeat under validation changes, timer updates and option refresh. Composition completes once. A corrected field keeps editing position. OTP paste and Enter issue at most one confirmation. |
| NAV-01 | At 320×568 and 360×800 select first, middle and last choices. First control and label become visible without manual scroll. Already-visible selection does not move the page. No keyboard opens without field activation. |
| NAV-02 | Tab, Shift+Tab, arrows and Space traverse choices and panel. Errors reveal the right control. Open help, close and return. No traps or scroll races on rapid changes. |
| MONEY-01 | Merchant absorbs, payer surcharge and split fixtures agree exactly with server totals. Test LYD 0.001, 125.500 and large valid amounts. Missing data never appears as a payable zero. |
| PAY-01 | Double-tap, Enter plus tap, delayed responses, reload, two tabs and return from provider never create an unintended second payment in the same tested journey. Verify server attempt records. |
| PAY-02 | Lose response before ID, disconnect SSE, replay old events, close provider and race cancellation against success. No retry while uncertain, no terminal regression, one receipt for one confirmed outcome. |
| PAY-03 | Expired, already paid, unavailable, blocked and exhausted links each show safe next steps. Multi-use links respect server eligibility. |
| RTL-01 | Long Arabic merchant plus Latin reference, Arabic digits, unbroken description, missing logo and language switch cause no clipping or lost draft. QR remains unmirrored. |
| A11Y-01 | Target WCAG 2.2 AA. Scan every interactive state in both languages. Resolve violations and manually verify reading order, focus, contrast, 200% text, 400% zoom, reduced motion and forced colors. |
| SBX-01 | Same fixture in live and sandbox layouts differs only in authorized test affordances. Denied capability hides tools. Closing inspector preserves task, focus and draft. |
| PERF-01 | Measure cold entry and all initial dependencies separately. Evaluate the report's 80 KB gzip entry target after baseline. Reject unexplained regressions. Target mobile LCP ≤2.5s, CLS ≤0.1, INP ≤200ms at field p75 where measurable. Lab TBT ≤200ms is a separate diagnostic. |

### Visual review protocol

Capture 360×800 and 1280×800 × Arabic and English × initial, expanded, validation, OTP, QR, interrupted, receipt and sandbox assistant states. This yields **32 reference images**. Pin browser, fonts, time and fixtures. Wait for fonts and stable state. Mask only nondeterministic values. Inspect at native scale and compare side by side. Review every changed baseline deliberately.

Additionally sweep 320, 375, 390, 412, 430, 768, 959, 960, 1024, 1440 and 1920px widths, short landscape and dark surfaces. Assert no horizontal overflow, clipped focus rings, covered actions, orphaned labels or broken amount grouping. Run interaction tests with motion enabled as well as reduced. Preserve the existing checkout and certificate suites. Run repository UI gates, checkout build, relevant backend checks and documentation checks for implementation changes.

### Human review and launch criteria

- Test TalkBack with Chrome on a budget Android phone, VoiceOver with Safari on iPhone, and NVDA with a desktop browser. Include a messaging app browser, app switching for authorization, slow connections and keyboard resizing. Automated emulation cannot establish actual SMS suggestions, screen reader pronunciation or webview behavior.
- Start with two rounds of six moderated sessions, recruiting across age, language, digital payment familiarity and accessibility needs. These are discovery rounds, not a statistically representative sample. Use simulated payments. Ask “Who receives the money?”, “How much comes out?”, “What would you do now?” and “How do you know it worked?” without pointing at controls.
- Observe independent completion, first-field discovery, correction, method switching, OTP recovery, handling of uncertainty and finding the reference. Compare time to first valid field, manual scroll count, unplanned retaps and perceived ease against baseline. Separate provider waiting from active time.
- Treat a mistaken second payment, misunderstood total, lost focus, inaccessible primary action, exposed test tool or false success as a release blocker. Correct and retest. Report raw counts and unresolved uncertainty. Never infer success from faster completion alone.
- If approved analytics already exist, collect only coarse transitions, duration bands and error categories. No raw field content, credential, link key, token, reference, screenshot, session replay or new third-party script. Compare failure categories separately. Roll back on evidence of duplicate attempts, wrong totals, inaccessible flows or broken recovery.

**Done means** a first-time payer can answer who, how much and what happens next at each decision, finish without fighting the keyboard, and understand the difference between waiting and paid. The release record should link each acceptance ID to a test, recording or explicit unresolved limitation.
