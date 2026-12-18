<!-- GENERATED FILE. Source: provider-contracts/plutu/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# بلوتو — نظرة عامة على عقد المزوّد (`plutu` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **بلوتو** (Plutu). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/plutu/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `plutu` |
| العائلة | `plutu` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | Plutu |
| النوع / البلد | AGGREGATOR / LY |
| الحالة | supported |
| رمز السكة / البوابة | `plutu` / `plutu` |
| الأسماء البديلة | `plutu` |
| مسار المحاكي | `/rails/plutu` |
| مسار العقد المُصدَّر | `/providers/plutu/v1` |

## أنماط التحصيل

| النمط | المعنى | إجراء العميل |
| :--- | :--- | :--- |
| `OTP_PULL` | يرسل المزوّد رمز تحقق نصياً ويكتبه العميل في صفحة الدفع. | Read the OTP on the registered phone and submit it. |
| `REDIRECT` | إعادة توجيه المتصفح إلى صفحة المزوّد. | Complete payment on the provider's hosted page. |

## إمكانات المزوّد

- `credential_check` (CREDENTIAL_CHECK): مدعوم
- `pre_initiate` (PRE_INITIATE): مدعوم
- `initiate` (INITIATE): مدعوم
- `submit` (SUBMIT): مدعوم
- `verify` (VERIFY): مدعوم
- `cancel` (CANCEL): مدعوم
- `void` (VOID): مدعوم
- `capture` (CAPTURE): مدعوم
- `refund_full` (REFUND): مدعوم
- `refund_partial` (REFUND): مدعوم
- `reversal` (REFUND): مدعوم
- `settlement` (SETTLEMENT_FETCH): مدعوم

## الوثائق المرتبطة

- الإنجليزية: [نظرة عامة](README.md) · [المصادقة](authentication.md) · [نقاط النهاية](endpoints.md) · [الأخطاء](errors.md) · [دورة الحياة](lifecycle.md)
- العربية: [نظرة عامة](plutu/v1/ar/README.md) · [البدء السريع](plutu/v1/ar/getting-started.md) · [المصادقة](plutu/v1/ar/authentication.md) · [الأخطاء](plutu/v1/ar/errors.md)
