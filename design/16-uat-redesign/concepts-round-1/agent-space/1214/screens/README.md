# Screens and steps — shared contract

All station pages use the same single-column surface and the same six plain-language blocks (order fixed). No cards, no badge walls, no tables on the station surface (tables appear inside folds or the optional portal pages), no story narration, no parity labels, no manual pass/fail button.

## 1. URLs and direct-link contract

| Screen | URL | Direct link works without prior state |
| :--- | :--- | :--- |
| Home / system map | `/` | yes |
| Route list (filtered map) | `/route/:routeId` | yes |
| Station (step) | `/s/:stationId` | yes; prepares its own fixture and shows prerequisites + links |
| Search | `/search` | yes |
| Glossary | `/glossary/:slug?` | yes |
| Test Bench (Data Lab) | `/test-bench`, `/test-bench/:actionId` | yes |
| Coverage matrix | `/coverage` | yes |
| Run settings / test accounts | `/settings` | yes |
| Run summary / sign-off export | `/runs/:runId` | yes |

The browser URL must always reflect the current screen (`history.pushState`/`popstate`). Reload, opening in a new tab, or pasting a station URL shows that station with its prerequisites and fixture state. The old UAT had no URL routing; this is a hard requirement (R2) and a gate.

## 2. Shared chrome — exact EN/AR strings

Every string below is stored once in `uat-studio/web/src/i18n.ts` (or the new Atlas i18n catalogue). `EN` is exact on-screen text; `AR` is exact Arabic copy for the toggle. No other chrome strings may be invented by the coding agent.

| Key | EN | AR |
| :--- | :--- | :--- |
| `app.name` | System Atlas | أطلس النظام |
| `app.subtitle` | Test server guide | دليل خادم الاختبار |
| `nav.map` | Map | الخريطة |
| `nav.search` | Find a task | ابحث عن مهمة |
| `nav.testBench` | Test Bench | طاولة الاختبار |
| `nav.coverage` | Coverage | التغطية |
| `nav.settings` | Run settings | إعدادات التشغيل |
| `nav.summary` | Run summary | ملخص التشغيل |
| `progress.count` | {{proved}} of {{total}} stations proved | تم إثبات {{proved}} من {{total}} محطة |
| `home.lead` | Understand the whole payment system, one real action at a time. Every station is proved by the test server, not by a tick box. | افهم نظام الدفع بالكامل، خطوة حقيقية واحدة في كل مرة. كل محطة يثبتها خادم الاختبار، لا مربع تأشير. |
| `home.next` | Continue: {{stationTitle}} | تابع: {{stationTitle}} |
| `home.startRoute` | Start this route | ابدأ هذا المسار |
| `home.mapLegend` | The map shows the places a payment passes through: Checkout page → web gate → core safety checks → bank or Fake Rails → money record (ledger) → background queue and admin screens. Pick any station; you do not need to finish another station first. | توضح الخريطة الأماكن التي تمر بها الدفعة: صفحة الدفع ← بوابة الويب ← فحوصات الأمان في النواة ← البنك أو Fake Rails ← سجل الأموال (الدفتر) ← قائمة الانتظار الخلفية وشاشات الإدارة. اختر أي محطة؛ لا تحتاج لإكمال محطة أخرى أولاً. |
| `home.empty` | No stations match that search. Try a payment term like “refund”, “UNKNOWN”, “ledger” or “backup”, or clear the search. | لا توجد محطات تطابق البحث. جرّب كلمة مثل «استرداد» أو «UNKNOWN» أو «الدفتر» أو «نسخ احتياطي»، أو امسح البحث. |
| `station.where` | Where this sits | مكان هذه الخطوة |
| `station.thisIs` | What this is | ما هذا |
| `station.why` | Why it matters | لماذا يهم |
| `station.do` | Do this | افعل هذا |
| `station.expect` | What should happen | ما الذي يجب أن يحدث |
| `station.pass` | How you know it passed | كيف تعرف أنه نجح |
| `station.fail` | If it did not pass | إذا لم ينجح |
| `station.engineers` | For engineers · endpoint, request and response, state change, code path, logs | للمهندسين · نقطة النهاية، الطلب والاستجابة، تغير الحالة، مسار الكود، السجلات |
| `station.glossary` | Words used here | كلمات مستخدمة هنا |
| `station.foldEndpoint` | Endpoint | نقطة النهاية |
| `station.foldExchange` | Request and response | الطلب والاستجابة |
| `station.foldState` | State change | تغير الحالة |
| `station.foldCode` | Code path | مسار الكود |
| `station.foldLogs` | Logs | السجلات |
| `station.prepare` | Prepare this step | جهّز هذه الخطوة |
| `station.openPortal` | Open {{portal}} | افتح {{portal}} |
| `station.runAction` | Run this action | نفّذ هذا الإجراء |
| `station.checkAgain` | Check again | تحقق مرة أخرى |
| `station.next` | Next station: {{stationTitle}} | المحطة التالية: {{stationTitle}} |
| `station.back` | Back to map | العودة إلى الخريطة |
| `station.notes` | Notes (optional) | ملاحظات (اختياري) |
| `station.logDefect` | Log a defect | سجّل عيباً |
| `station.notChecked` | Not checked yet. Do the action above, then this box checks the test server automatically. | لم يتم التحقق بعد. نفّذ الإجراء أعلاه، ثم يتحقق هذا الصندوق من خادم الاختبار تلقائياً. |
| `station.checking` | Checking the test server for the expected result… | جارٍ التحقق من خادم الاختبار للنتيجة المتوقعة… |
| `station.passed` | PASSED · verified by the test server at {{time}} | نجح · تم التحقق بواسطة خادم الاختبار في {{time}} |
| `station.notPassed` | NOT PASSED · the test server saw something different | لم ينجح · رأى خادم الاختبار شيئاً مختلفاً |
| `station.blocked` | BLOCKED · the test server cannot run this yet | متوقف · لا يستطيع خادم الاختبار تشغيل هذا بعد |
| `station.prepareFirst` | This station needs test data. Press Prepare this step; it changes only the Sandbox or test fixtures named on this page. | تحتاج هذه المحطة إلى بيانات اختبار. اضغط جهّز هذه الخطوة؛ سيغيّر فقط بيانات Sandbox أو تجهيزات الاختبار المذكورة في هذه الصفحة. |
| `station.preparing` | Preparing test data… | جارٍ تجهيز بيانات الاختبار… |
| `station.ready` | Test data is ready. | بيانات الاختبار جاهزة. |
| `station.unlockHint` | The Next station button unlocks only after the test server proves this station. | يفتح زر المحطة التالية فقط بعد أن يثبت خادم الاختبار هذه المحطة. |
| `settings.lead` | These connections were written by the test-server deployment. You do not need to paste URLs, tokens or passwords. | كُتبت هذه الاتصالات بواسطة نشر خادم الاختبار. لا تحتاج إلى لصق الروابط أو الرموز أو كلمات المرور. |
| `settings.verify` | Test connections | اختبر الاتصالات |
| `settings.handoff` | Open {{portal}} (test session) | افتح {{portal}} (جلسة اختبار) |
| `settings.handoffNote` | Opens a short test session for the configured test account in a new tab. Your password is never shown in Atlas. | يفتح جلسة اختبار قصيرة للحساب المجهّز في علامة تبويب جديدة. لا تظهر كلمة المرور أبداً في أطلس. |
| `settings.resetProgress` | Reset my progress | إعادة تعيين تقدمي |
| `settings.resetConfirm` | This clears only your station results in Atlas. It changes no test-server data and no other tester’s run. | يمسح هذا نتائج محطاتك في أطلس فقط. لا يغيّر بيانات خادم الاختبار ولا تشغيل أي مختبِر آخر. |
| `settings.cancel` | Cancel | إلغاء |
| `settings.reset` | Reset my progress | إعادة تعيين تقدمي |
| `testBench.lead` | Prepare and reset test data on the test server. Every action names its scope, prepares a preview, and reports real server output. | جهّز وأعد تعيين بيانات الاختبار على خادم الاختبار. كل إجراء يوضح نطاقه، ويعرض معاينة، ويبلّغ عن نتيجة الخادم الحقيقية. |
| `testBench.run` | Run action | نفّذ الإجراء |
| `testBench.preview` | Preview | معاينة |
| `testBench.scopeSandbox` | Sandbox only | Sandbox فقط |
| `testBench.scopeFixtures` | Test fixtures | تجهيزات الاختبار |
| `testBench.scopeReadOnly` | Read-only proof | دليل للقراءة فقط |
| `testBench.confirmTitle` | Type the phrase to run this action | اكتب العبارة لتنفيذ هذا الإجراء |
| `testBench.confirmBody` | This action changes test-server data. Type the exact phrase below to continue. | سيغيّر هذا الإجراء بيانات خادم الاختبار. اكتب العبارة أدناه تماماً للمتابعة. |
| `testBench.confirmWrong` | The phrase does not match. Type it exactly as shown. | العبارة غير مطابقة. اكتبها تماماً كما تظهر. |
| `testBench.running` | Running… | جارٍ التنفيذ… |
| `testBench.resultOk` | Done · {{summary}} | تم · {{summary}} |
| `testBench.resultFail` | Not done · {{summary}} | لم يتم · {{summary}} |
| `testBench.empty` | No actions match that search. | لا توجد إجراءات تطابق هذا البحث. |
| `testBench.loading` | Loading actions from the test server… | جارٍ تحميل الإجراءات من خادم الاختبار… |
| `testBench.connectionError` | Cannot reach the test server: {{reason}}. Open Run settings. | تعذر الوصول إلى خادم الاختبار: {{reason}}. افتح إعدادات التشغيل. |
| `testBench.openStep` | Open step | افتح المحطة |
| `testBench.scopeFakeRails` | Fake Rails | Fake Rails |
| `testBench.colAction` | Action | الإجراء |
| `testBench.colScope` | Scope | النطاق |
| `testBench.colChanges` | What it changes | ما الذي يغيّره |
| `testBench.colRisk` | Risk | الخطورة |
| `testBench.colResult` | Result | النتيجة |
| `testBench.riskSafe` | Safe | آمن |
| `testBench.riskModerate` | Moderate | متوسط |
| `testBench.riskDestructive` | Destructive | مدمّر |
| `testBench.detailLead` | Read the scope and preview before running. Nothing runs until you press Run action. | اقرأ النطاق والمعاينة قبل التنفيذ. لا يُنفَّذ شيء حتى تضغط نفّذ الإجراء. |
| `testBench.inputs` | Inputs | المدخلات |
| `testBench.previewTitle` | Preview | معاينة |
| `testBench.resultTitle` | Result | النتيجة |
| `testBench.close` | Close | إغلاق |
| `testBench.cancel` | Cancel | إلغاء |
| `testBench.copyResult` | Copy result | انسخ النتيجة |
| `station.testData` | Test data | بيانات الاختبار |
| `station.downloadCleanPdf` | Download clean PDF | تنزيل ملف PDF النظيف |
| `station.downloadTestFile` | Download test EICAR PDF | تنزيل ملف EICAR الاختباري |
| `station.downloadEdfaliCsv` | Download Edfali CSV | تنزيل CSV الخاص بـ Edfali |
| `station.downloadMt940` | Download MT940 sample | تنزيل نموذج MT940 |
| `station.downloadCamt053` | Download camt.053 sample | تنزيل نموذج camt.053 |
| `station.downloadXlsx` | Download XLSX refusal file | تنزيل ملف رفض XLSX |
| `station.downloadEvidence` | Download evidence PDF | تنزيل ملف الإثبات PDF |
| `testBench.scopeAll` | All | الكل |
| `testBench.typePhrase` | Type the phrase | اكتب العبارة |
| `testBench.oneTimeSecretLabel` | One-time fixture secret (shown once; not saved) | سر تجهيز لمرة واحدة (يُعرض مرة واحدة؛ لا يُحفظ) |
| `summary.exportMarkdown` | Export sign-off (Markdown) | تصدير التوقيع (Markdown) |
| `summary.exportJson` | Export sign-off (JSON) | تصدير التوقيع (JSON) |
| `search.placeholder` | Search stations, terms and actions | ابحث في المحطات والمصطلحات والإجراءات |
| `search.title` | Find a task | ابحث عن مهمة |
| `search.empty` | No stations or terms match that search. | لا توجد محطات أو مصطلحات تطابق هذا البحث. |
| `home.listView` | List view | عرض القائمة |
| `home.mapView` | Map view | عرض الخريطة |
| `home.routeLabel` | Route {{number}} · {{title}} | المسار {{number}} · {{title}} |
| `station.loading` | Loading your run… | جارٍ تحميل تشغيلك… |
| `station.loadError` | Cannot reach the test server: {{reason}}. Open Run settings. | تعذر الوصول إلى خادم الاختبار: {{reason}}. افتح إعدادات التشغيل. |
| `station.notBuilt` | This station is not built yet. The coverage row is tracked in coverage-matrix.md. | هذه المحطة لم تُبنَ بعد. صف التغطية مُتابَع في coverage-matrix.md. |
| `station.foldWarning` | For testers: you do not need this fold to pass the station. | للمختبِرين: لا تحتاج هذا القسم للنجاح. |
| `station.runAgain` | Run again | شغّل مرة أخرى |
| `station.saveNotes` | Save notes | احفظ الملاحظات |
| `station.saved` | Saved. | تم الحفظ. |
| `defect.title` | Log a defect | سجّل عيباً |
| `defect.lead` | Describe what you saw. The proof evidence and station reference are attached automatically. | صف ما رأيته. سيُرفق دليل الإثبات ومرجع المحطة تلقائياً. |
| `defect.description` | What happened | ماذا حدث |
| `defect.severity` | Severity | الخطورة |
| `defect.severityCritical` | Critical | حرج |
| `defect.severityHigh` | High | عالٍ |
| `defect.severityMedium` | Medium | متوسط |
| `defect.severityLow` | Low | منخفض |
| `defect.submit` | Save defect | احفظ العيب |
| `defect.cancel` | Cancel | إلغاء |
| `defect.saved` | Defect saved. | تم حفظ العيب. |
| `settings.connectionsTitle` | Test server connections | اتصالات خادم الاختبار |
| `settings.colService` | Service | الخدمة |
| `settings.colStatus` | Status | الحالة |
| `settings.colVersion` | Version | الإصدار |
| `settings.colUptime` | Uptime | مدة التشغيل |
| `settings.openAdminMaker` | Open Admin as Maker | افتح الإدارة كمنشئ |
| `settings.openAdminChecker` | Open Admin as Checker | افتح الإدارة كمدقق |
| `settings.openAdminSecurity` | Open Admin as Security | افتح الإدارة كمسؤول أمان |
| `settings.openMerchant` | Open Merchant | افتح التاجر |
| `settings.openFakeRails` | Open Fake Rails | افتح Fake Rails |
| `coverage.colCapability` | Capability | القدرة |
| `coverage.colCode` | Code location | موقع الكود |
| `coverage.colStation` | Station | المحطة |
| `coverage.colProof` | Proof | الإثبات |
| `coverage.colWork` | Work package | حزمة العمل |
| `coverage.colStatus` | Status | الحالة |
| `home.startHere` | Start here | ابدأ هنا |
| `coverage.title` | Coverage | التغطية |
| `coverage.lead` | Every capability, its station and its proof. Blank cells are not allowed. | كل قدرة، محطتها ودليلها. لا تُقبل الخلايا الفارغة. |
| `coverage.statusCovered` | Proved | مُثبت |
| `coverage.statusMissing` | Not proved yet | لم يُثبت بعد |
| `coverage.statusBlockedExternal` | Needs external access | يحتاج وصولاً خارجياً |
| `notFound.title` | That page does not exist | هذه الصفحة غير موجودة |
| `notFound.body` | Check the address or go back to the map. | تحقق من العنوان أو ارجع إلى الخريطة. |

**Arabic body-copy scope.** All chrome, buttons, errors and system messages above are bilingual. Station body copy in `screens/route-*.md` is authored in English because the technical test instructions and code terms are English; the AR toggle switches chrome and keeps station body English. This scope is recorded in `questions.md` for explicit confirmation; if the user requires Arabic body copy, it must be authored before handoff (not written by the coding agent).

## 3. Shared station block rules (exact)

Every station has:
1. **Breadcrumb** (`Route N · Route name` / `Station X of Y in this route`) and **Where this sits** strip with the station's system places and a one-sentence position statement.
2. **Title** and **outcome line** (the station's "done when" sentence).
3. **What this is** — plain definition; every technical term is defined in the sentence where it first appears, or a plain parenthetical sits immediately after it. Also shown in `Words used here` fold, but the surface must not depend on opening it.
4. **Why it matters** — consequence of failure in everyday terms.
5. **Do this** — numbered action steps, exact URLs via tokens, one primary button. If test data is missing, only `Prepare this step` is enabled; after it returns, the action becomes enabled. After a real action, `Check again` appears until pass or fail.
6. **What should happen** — exact observable expected state, one short bullet or sentence per fact.
7. **Result box** — one of the five status texts above, always visible below Do this. It includes the proof evidence (`observed` and `expected` values) and timestamp. No manual pass/fail control exists anywhere.
8. **If it did not pass** — exact recovery steps, ending with "copy the reference into Notes and log a defect from this page" when a defect is indicated. Do not tell the user to ask a person.
9. **For engineers** — collapsed `<details>` containing five labelled fields: Endpoint, Request and response, State change, Code path, Logs. Collapsed by default; keyboard accessible; first line warns "For testers: you do not need this fold to pass the station." (AR: "للمختبِرين: لا تحتاج هذا القسم للنجاح.").
10. **Footer** — primary `Next station` (disabled with `unlockHint` until PASSED, hidden if last in route, shows next route/station), secondary `Back to map`. One obvious next action.

**State behaviour (all stations):**
- `Loading/initial`: while proof/settings load, result box shows `station.checking`; action disabled.
- `Needs data`: result box shows `station.prepareFirst` + `prepare` button; action disabled.
- `Ready`: result box shows `station.notChecked`; action enabled.
- `Running`: after action button, result shows `station.checking`; polling every 1.5 s up to 20 s, then one manual `Check again`; never auto-pass.
- `PASSED`: green result box with evidence; `Next station` unlocks; proof evidence saved in `station_results`.
- `FAILED`: red result box with observed vs expected; `Check again` visible; previous pass remains revoked (re-proving required).
- `BLOCKED`: amber box with machine code + plain reason and a `Prepare this step`/`Refresh connections` button; never counted as pass.
- **No stored manual verdict.** `station_results` can only be written by the server proof runner. API rejects client attempts to set `verdict`/`passed` directly with `409 PROOF_REQUIRED`. Snapshot import cannot import a `PASSED` state without a proof record; imported results are `NOT_STARTED`.

**Run settings / test sign-in (shared behaviour):**
- Deployment writes the test-server URLs, run id and account identifiers into the UAT service; the UI never asks the tester to paste a URL, JWT, control token or database connection string.
- `Open <portal> (test session)` mints a single-use, 60-second ticket server-side and opens the portal in a new tab. The portal exchanges the ticket for the existing session mechanism; no password or token appears in Atlas UI, logs, files or screenshots. This is enabled only when `TESTING_SERVER=true` and environment is not production; production refuses to issue tickets.
- `Test connections` runs real authenticated checks (mTLS handshake for core/vault/backup, HTTP health/version for edges/Fake Rails, SMTP/HTTP for mail sink, read-only DB query for PostgreSQL/Redis) and shows one row per service: name, status (`Reachable`, `TLS failed`, `Auth failed`, `Unreachable`), version and uptime. TCP-only reachability is never labelled healthy.

**Automation hooks (exact DOM contract, required by `gates/gate-04-live-stations.sh`):**
- Station root: `<main data-station-id="S-09-UNKNOWN" data-route-id="route-2-payments">`.
- Result box: `<div data-proof-state="not_checked|ready|checking|passed|failed|blocked" data-proof-id="P-09-1">`; evidence in `<pre data-proof-evidence>`.
- Controls: buttons carry `data-atlas-action="prepare"`, `data-atlas-action="open-portal"`, `data-atlas-action="run-action"`, `data-atlas-action="check-again"`, `data-atlas-action="next-station"`; disabled attribute reflects server state.
- Fold: `<details data-engineers-fold>` with `open` absent by default; inside fields carry `data-fold-field="endpoint|exchange|state|code|logs"`.
- No element with `data-manual-verdict` may exist.
- Test Bench table: `<table data-test-bench>`; rows `data-action-id="<action id>"` (all 52 action ids, including `fx-*`); buttons `data-test-bench-action="preview|run"`; detail `data-action-id` on panel.
- Coverage rows: `data-capability-id="CAP-001"` with `data-coverage-status="covered|missing|blocked-external"`.
- These hooks are invisible to the tester and may never carry secrets or user copy.

## 4. Fixtures prepared by the test-server lab bridge

The lab bridge has 25 idempotent fixture actions (also visible in Test Bench; exact labels/descriptions/scopes/risks/params/station links are in `action-registry.md`). Each returns the token values listed for its station and cleans/creates only records marked `created_by=uat_fixture` on the test server. The test-server UAT is single-tester (one active run `run-test-server`); concurrent testers are not supported.

**Fixture merchant ownership (applies to every station):** unless a fixture explicitly creates a new merchant (only `fx-onboarding`, `fx-governance` and `fx-pricing` do; `fx-pricing` creates a disposable `Atlas S-13 merchant` with zero prior attempts), every fixture uses the **Live test merchant bound to `dev-merchant@payment-gateway.local`** (`merchantEmail`) and its Live LYD wallet/application IDs; Sandbox fixtures materialise the same merchant/application/wallet IDs in the Sandbox database (from the shared lab identity in Redis, WP-01) so the `Open Merchant` handoff session (whose signed Live claims carry those IDs, mirrored into Sandbox) sees every fixture link, payment, dispute, report, POS screen and statement. A fixture may update the bound Sandbox merchant's `trade_name`/`legal_name` to `Barka Mobile` or `Barka Mobile <runSuffix>` and ensure/activate its wallet/application/route scoping, but must never change the Live identity IDs or the user's `merchant_id`. Fixture writes stay scoped to records for that bound merchant (or a named fixture merchant/user) and never touch other merchants.

| Fixture action ID | Plane | What it prepares |
| :--- | :--- | :--- |
| `fx-auth-user` | Live test fixture | Disposable staff user `uat-auth@pg.local` (`COMPLIANCE`, MFA required, random unusable initial password), clean auth state. |
| `fx-staff-access` | Live test fixture | Disposable `uat-staff-maker@pg.local` invitation (+ fresh invitation e-mail delivered to the local mail inbox; token never returned/logged); cancels/rejects any prior open `USER` approval for that user and does not create one; returns `{userId,invitationEmail}`. The checker is `uat-security@pg.local` (`SECURITY_ADMIN`). |
| `fx-settings` | Live test fixture | Ensures `calendar.holidays` exists with its seeded value (`holidays: []`) and records the starting version. |
| `fx-onboarding` | Live test fixture | Fresh onboarding context with unique `runSuffix`, sample files, prior test records for `merchant-<runSuffix>@pg.local`, and returns `{runSuffix,merchantEmail,merchantName,tradeName}`. |
| `fx-workspace` | Live test fixture | Merchant workspace fixture: LYD wallet, active application, test merchant account and clean token/webhook/POS context (existing active POS screen may be reused; returns `{merchantId,merchantEmail,walletId,applicationId}`). |
| `fx-provider-sandbox` | Sandbox fixture | Edfali Sandbox gateway/version/rail/route draft fixture (seeded gateway name `Edfali`; route scoped to the bound Sandbox fixture merchant; trade name set to `Barka Mobile <runSuffix>`); configures the Sandbox Fake Rails Edfali provider credential to accept the returned one-time `testApiKey`; returns `{gatewayId,versionId,railId,routeId,railCode,merchantEmail,merchantName}` plus `oneTimeSecrets:{testApiKey}` (shown once; never stored/logged). It does **not** create the core credential set — the tester creates and verifies a credential set in the Credential sets page using the key. Route/rail have no name field; the route is identified by `routeId`/railCode/gatewayCode. |
| `fx-checkout-link` | Sandbox fixture | Fresh single-use `Atlas S-08 charger` link, `25.000 LYD`, Edfali Sandbox enabled, and a POS terminal/screen for the bound Sandbox fixture merchant's application; returns `{merchantId,applicationId,walletId,linkKey,railCode,posScreenCode}`. |
| `fx-silent-bank` | Sandbox fixture | Barka Mobile Sandbox fixture on the bound Sandbox fixture merchant (trade name `Barka Mobile`): wallet `50000.0000` LYD, application `Barka Checkout`, single-use link `USB-C charger` `25.000 LYD`, Edfali Sandbox route, phone `0910000001`, flat fee `1.000 LYD`, and funded Fake Rails account. Returns `{merchantId,walletId,applicationId,linkKey,commissionProfileId,fakeAccountId}`; attempt/provider/case references are derived by the proof from real DB rows after the tester pays, not Prepare tokens. |
| `fx-refund-payment` | Sandbox fixture | Fresh `SUCCEEDED` payment `25.000 LYD` on the bound Sandbox fixture merchant with a settled flat `1.000 LYD` fee, ready for partial refund (`5.000 LYD`). Returns `{attemptId,attemptReference,providerReference,merchantId,walletId,applicationId}`. |
| `fx-dispute-payment` | Sandbox fixture | Separate `SUCCEEDED` `25.000 LYD` payment on the bound Sandbox fixture merchant with clean evidence PDF (`atlas-evidence.pdf`); no open dispute yet (the tester presses **Simulate dispute**). Returns `{attemptId,attemptReference,applicationId,merchantId}` plus the clean evidence PDF. |
| `fx-dispute-resolve-lost` | Sandbox fixture | Resolves the fixture's open Sandbox dispute as `LOST` through the same real resolver used by the Sandbox merchant dispute endpoint (the portal exposes only **Resolve dispute as won**); optional params `{disputeId?}`; when omitted resolves the latest non-terminal dispute on the bound fixture merchant's `fx-dispute-payment` attempt; returns `{disputeId,adjustmentId,journalEntryId,chargebackAmount,status}`; the resolver picks the active Sandbox `FINANCE` user (`uat-finance@pg.local`) as checker. |
| `fx-reconcile` | Sandbox fixture | One known Edfali Sandbox settlement payment on the bound Sandbox fixture merchant, a CSV statement source for Edfali, an XLSX-format statement source for Edfali (parser_config format `XLSX`; statement sources have no name column), generated `atlas-edfali-statement.csv` from Fake Rails, sample files, and a settlement context (`auto_post` on the uploaded run). |
| `fx-ledger-entry` | Sandbox fixture | A known balanced Sandbox payment entry and one shard with a safe checkpoint/repair-plan context. Returns entry/account/shard ids. |
| `fx-pricing` | Sandbox fixture | Fresh disposable Sandbox merchant `Atlas S-13 merchant` with its own LYD wallet/application (0 prior attempts) and two fresh links; deactivates any prior active fixture velocity rule matching the fixture velocity rule signature (and expires prior fixture S-13 commission profiles); returns `{merchantId,merchantName:"Atlas S-13 merchant",applicationId,walletId,railCode:"edfali",linkKey:firstLinkKey,firstLinkKey,secondLinkKey}`; the tester creates the profile/rule in the UI (Code/Name are required by the form but not stored; identify rows by attributes/created-after-station-start). |
| `fx-cashout` | Live test fixture | Ensures the Live test merchant `dev-merchant@payment-gateway.local` has a LYD wallet with at least `10000.0000 LYD` and a verified payout account hash, posts a balanced fixture top-up journal entry through the ledger when needed (no real money), cancels only prior unpaid fixture cash-outs, and returns `{merchantId,walletId,walletBalance,merchantEmail}`. |
| `fx-governance` | Sandbox fixture | Creates/resets two disposable ACTIVE Sandbox merchants `Atlas S-15 merchant` and `Atlas S-15 emergency merchant`; cancels any open `MERCHANT` approval for either; returns `{merchantId,merchantName,emergencyMerchantId,emergencyMerchantName}`. |
| `fx-aml` | Live test fixture | Creates a Live fixture payment, AML rule/screening, and `Atlas S-16 structuring` case with a verified hold escrow through the core's real AML evaluation and ledger posting, plus a provisional `PSP-M` report draft, one incident, and a restricted SUPPORT fixture user `uat-support@pg.local` for the confidential-read probe; the payment is held as `substatus='AML_HOLD'` with status `SUCCEEDED`; returns `{caseId,attemptId,escrowEntryId,screeningId,supportUserId,reportId,incidentId,ruleId,schemaCode:"PSP-M"}`. |
| `fx-report` | Sandbox fixture | Safe report datasets on the bound Sandbox fixture merchant, chrome, merchant context, and a cross-merchant denial probe context for `Atlas S-17 merchant payments`. |
| `fx-sandbox` | Sandbox fixture | 20 Sandbox emulated providers, the bound Sandbox fixture merchant's demo link/application, Edfali funded account phone `0910000001` (`50000.0000 LYD`), prepared transaction `Atlas S-18 txn`, webhook delivery and clearing pool. |
| `fx-evolution` | Live test fixture | Live test merchant `dev-merchant@payment-gateway.local` with at least one real merchant event for the event feed, config key `checkout.support_config`, clean flag `async_inbound_v2`/policy `gateway-inquiry`/worker control state, MT940/camt.053 sample context and a disposable v2 token context; returns `{merchantId,merchantEmail,applicationId,configKey,flagKey,retryPolicy,workerName,moneyWorkerName,sampleMt940,sampleCamt053,merchantEventId}`. |
| `fx-backup-status` | Live read-only | Checks backup daemon/overview readiness and current full backup/drill state; it does not create a backup. |
| `fx-vault` | Live test fixture | Creates a new Live test evidence object with filename `atlas-s22-evidence.pdf` (new object id each run) through the real object-storage upload/bind path, marked `uat_fixture`; returns `{objectId,filename,sha256,sizeBytes,plane:"LIVE"}`; never touches Sandbox. |
| `fx-monitor` | Live test fixture | A disposable `statement_sources` row (identified by fixture source id; no name column) with one missed slot; one seeded `FAILED` `background_jobs` row with a real handler type; one `FAILED` fixture notification; returns IDs; does not insert an operator case: the next `StatementScheduleWorker` tick opens case `STATEMENT_MISSING`. |
| `fx-monitor-resolve` | Live test fixture | Inserts a fixture-owned `reconciliation_runs` arrival for the missed slot so the next `StatementScheduleWorker` tick auto-resolves the keyed `STATEMENT_MISSING` case with `SOURCE_CLEARED`. |
| `fx-academy` | Live test fixture | Resets `dev-admin@payment-gateway.local` Academy progress (`academy_progress_json = '{}'`) and deletes only that user's `academy_certificates` rows; does not change password, role or MFA; returns `{learnerId,learnerEmail,trackId,examId,firstLabId,firstLessonId}`. |

**Fixture velocity rule signature and S-13 identities:** `velocity_rules` and `commission_profiles` have no `name` or `code` column; the admin-edge mapper requires but drops the UI Code/Name fields. The **fixture velocity rule signature** is `scope_type='MERCHANT'`, `scope_value IS NULL`, `window_seconds=86400`, `max_count=1`, `max_amount=25.0000`, `action='REJECT'`, `active=true`. Every fixture that creates a Sandbox payment deactivates active fixture rules matching that signature first (never by a name). The **fixture S-13 commission signature** is `rail_code='edfali'`, `calc_type='FLAT'`, `flat_fee=2.0000`, `effective_to IS NULL`, scoped to the disposable `Atlas S-13 merchant`/application; `fx-pricing` expires prior fixture profiles matching it for previous `Atlas S-13 merchant` fixture merchants. `P-13-PRICING` identifies the tester-created profile by this signature and the rule by the fixture velocity signature created after station start, plus their creation audit rows.

There are **25 fixture actions** (`fx-*`). A station whose fixture is Sandbox and whose steps open an Admin page names the exact `/sandbox/mirror/...` URL in `Do this`; those routes set sandbox mode so every `/v1/admin/...` call is sent to the Sandbox core. A station whose fixture is Live uses the normal Admin URLs. Merchant Sandbox steps use the native `/portal/sandbox/...` pages or the mirror page URL named in the station.

**Sample files served by fixtures (exact contents).**

- `atlas-kyb-clean.pdf`: exact bytes `%PDF-1.7\n1 0 obj\n<<>>\nendobj\n%%EOF\n`.
- `atlas-kyb-infected.pdf`: exact bytes `%PDF-1.7\n1 0 obj\n<<>>\nendobj\nEICAR-STANDARD-ANTIVIRUS-TEST-FILE\n%%EOF\n` (the standard antivirus test token, not malware).
- `atlas-evidence.pdf`: same exact bytes as `atlas-kyb-clean.pdf`.
- `atlas-sample.mt940`: exact content `:20:STMT20261201\n:60F:C261201LYD0,000\n:61:2612011201C125,500NTRFNONREF//PAY-1001\n:86:SETTLEMENT REF PAY-1001\n:61:261201D10,000NCOMCHG\n:86:/ORDP/FEE REF-2002\n:62F:C261201LYD115,500\n` (two parsed lines).
- `atlas-sample-camt053.xml`: exact content `<Document><BkToCstmrStmt><Stmt><Ntry><NtryRef>PAY-9001</NtryRef><Amt Ccy="LYD">250.750</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-01</Dt></BookgDt><NtryDtls><TxDtls><Refs><EndToEndId>E2E-9001</EndToEndId></Refs></TxDtls></NtryDtls></Ntry><Ntry><NtryRef>REV-9002</NtryRef><Amt Ccy="LYD">50.000</Amt><CdtDbtInd>DBIT</CdtDbtInd><BookgDt><Dt>2026-12-01</Dt></BookgDt></Ntry></Stmt></BkToCstmrStmt></Document>` (two parsed entries).
- `atlas-edfali-statement.csv`: generated at fixture Prepare by Fake Rails clearing statement endpoint (or ensured from the fixture payment) and returned as a download; its exact rows are the fixture payment/refund/clearing lines, not a static string.
- `atlas-statement.xlsx`: a valid minimal XLSX (ZIP with `[Content_Types].xml`, `xl/workbook.xml`, `xl/worksheets/sheet1.xml`, one worksheet row) used only to confirm `XLSX_PARSER_UNAVAILABLE`; served base64 from `fx-reconcile`.

**Tokens** used in station text: `{{fixture.merchantName}}` (Barka Mobile or Barka Mobile with the fixture suffix; `Atlas S-13 merchant` where S-13 says so), `{{fixture.merchantEmail}}`, `{{fixture.merchantId}}`, `{{fixture.applicationId}}`, `{{fixture.linkKey}}`, `{{fixture.railCode}}`, `{{fixture.posScreenCode}}`, `{{fixture.walletId}}`, `{{fixture.entryReference}}`, `{{fixture.gatewayId}}`, `{{fixture.versionId}}`, `{{fixture.railId}}`, `{{fixture.routeId}}`, `{{fixture.schema}}`, `{{fixture.reportCode}}`, `{{run.adminPortal}}`, `{{run.merchantPortal}}`, `{{run.checkoutPortal}}`, `{{run.fakeRailsPortal}}`, `{{run.adminApi}}`, `{{run.merchantApi}}`, `{{run.checkoutApi}}`, `{{run.fakeRailsApi}}`, `{{run.liveCore}}`, `{{run.sandboxCore}}`, `{{run.mailInbox}}`, `{{run.recordId}}`, `{{fixture.schema}}`, `{{fixture.reportCode}}` — **only the tokens actually listed in the station**. Every token is replaced before display; a raw `{{` or unresolved token or a literal secret in a station screen fails the UI gate.

**Token source mapping (from `/etc/pg/uat-studio/config.env` written by `pgctl`, WP-01):** `run.adminPortal` ← `ADMIN_FRONT_URL`; `run.merchantPortal` ← `MERCHANT_FRONT_URL`; `run.checkoutPortal` ← `CHECKOUT_FRONT_URL`; `run.fakeRailsPortal` ← `FAKE_RAILS_FRONT_URL`; `run.adminApi` ← `ADMIN_API_URL`; `run.merchantApi` ← `MERCHANT_API_URL`; `run.checkoutApi` ← `CHECKOUT_API_URL`; `run.fakeRailsApi` ← `FAKE_RAILS_API_URL`; `run.liveCore` ← `CORE_LIVE_URL`; `run.sandboxCore` ← `CORE_SANDBOX_URL`; `run.mailInbox` ← `MAIL_INBOX_URL`; `run.recordId` ← the current run id/fixture record id (for stations that need a case/attempt/record id, resolved from fixture values, never a secret); `fixture.*` values come from `fixture_state`/the prepare response (except one-time secrets below); `fixture.merchantName` defaults to `Barka Mobile` with `<runSuffix>` only where the station says it. No token value may be empty; an empty or unresolved token fails the station render with `TOKEN_UNRESOLVED` and is never displayed raw. One-time secret fixture value `testApiKey` (from `fx-provider-sandbox`) is returned in the Prepare response once, shown only in that response's protected field, never stored in `fixture_state`, Notes, logs, evidence, exports or screenshots; reloading loses it and Prepare rotates the fixture credential and returns a new key once.

**Route IDs (exact, used as `data-route-id` and `/route/:routeId`):** `route-1-foundations` (Route 1 — Foundations), `route-2-payments` (Route 2 — Payments), `route-3-money-rules` (Route 3 — Money and rules), `route-4-sandbox-evolution` (Route 4 — Sandbox, Test Bench and Evolution), `route-5-operations` (Route 5 — Operations), `route-6-learn-signoff` (Route 6 — Learn and sign off). Route titles are the exact text after `Route N — ` from each `screens/route-*.md` heading; route purposes are the exact quoted sentences in the `Route purpose (exact):` line of each file.

## 5. Station index (25 stations, 6 routes)

| Route | Station ID | Title | Capability IDs (matrix) |
| :--- | :--- | :--- | :--- |
| 1 Foundations | S-01-TRUST | Prove the test server is healthy and separated into Live and Sandbox | CAP-001, CAP-002, CAP-041, CAP-047 |
| 1 Foundations | S-02-SIGN-IN | Sign in safely and prove your session stops working when you sign out | CAP-003, CAP-004, CAP-037 |
| 1 Foundations | S-03-ACCESS | Give a staff member only the access they need, with a second person approving | CAP-006 |
| 1 Foundations | S-04-SETTINGS | Change a platform rule and send a real test e-mail | CAP-009, CAP-010 |
| 1 Foundations | S-05-ONBOARD | Onboard a merchant, upload KYB evidence, quarantine a bad file, and approve with a second person | CAP-005, CAP-011 |
| 1 Foundations | S-06-WORKSPACE | Set up a merchant’s wallet, application, API token, webhook, POS screen and external API call | CAP-012 |
| 2 Payments | S-07-PROVIDER | Build and approve a payment provider connection | CAP-013, CAP-014, CAP-015, CAP-016, CAP-017 |
| 2 Payments | S-08-LINK-CHECKOUT | Link a payment and complete a hosted checkout safely | CAP-003, CAP-018, CAP-019, CAP-020 |
| 2 Payments | S-09-UNKNOWN | Recover a payment when the bank goes silent | CAP-020, CAP-021, CAP-022 |
| 2 Payments | S-10-REFUND-DISPUTE | Refund part of a payment, refuse an over-refund, and resolve a chargeback | CAP-023, CAP-024 |
| 2 Payments | S-11-RECONCILE | Import a bank statement, match every line and settle clearing | CAP-025 |
| 3 Money & rules | S-12-LEDGER | Prove double-entry books, shards, checkpoints, invariant and repair | CAP-026, CAP-047 |
| 3 Money & rules | S-13-PRICING | Set a fee and a velocity limit, then see them enforced | CAP-028 |
| 3 Money & rules | S-14-CASHOUT | Request and approve a cash-out with statements and business-hours SLA | CAP-027, CAP-042 |
| 3 Money & rules | S-15-GOVERNANCE | Prove maker-checker, emergency auto-lift and a tamper-evident audit trail | CAP-007, CAP-008, CAP-047 |
| 3 Money & rules | S-16-AML | Screen a customer, hold and release money, and draft a regulatory report | CAP-029, CAP-030 |
| 3 Money & rules | S-17-REPORTS | Build, preview, print and export a report; run the merchant report | CAP-031, CAP-042 |
| 4 Sandbox & Evolution | S-18-SANDBOX | Use the Sandbox plane and Fake Rails: 20 providers, accounts, chaos, clearing, webhook | CAP-032, CAP-033, CAP-046 |
| 4 Sandbox & Evolution | S-19-TESTBENCH | Prepare and reset test data with the Test Bench | CAP-034 |
| 4 Sandbox & Evolution | S-20-EVOLUTION | Change settings safely at runtime and use v2 tokens, events and JWKS | CAP-005, CAP-035, CAP-036, CAP-037 |
| 5 Operations | S-21-BACKUP | Run a backup, read the catalog, and prove a restore drill | CAP-038 |
| 5 Operations | S-22-VAULT | Store evidence safely, place a legal hold, and run vault maintenance | CAP-039 |
| 5 Operations | S-23-MONITOR | Watch workers, outbox, jobs and platform monitor cases | CAP-040, CAP-041 |
| 6 Learn & sign-off | S-24-GUIDE-ACADEMY | Use the Guide, Academy, certificate check and offline Companion | CAP-043 |
| 6 Learn & sign-off | S-25-SIGNOFF | Run the final checks, review coverage and export the evidence sign-off | CAP-044, CAP-045 |
