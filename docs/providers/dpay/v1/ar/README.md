<!-- GENERATED FILE. Source: provider-contracts/dpay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# دي باي — نظرة عامة على عقد المزوّد (`dpay` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **دي باي** (DPay). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/dpay/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `dpay` |
| العائلة | `dpay` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | DPay |
| النوع / البلد | AGGREGATOR / LY |
| الحالة | supported |
| رمز السكة / البوابة | `dpay` / `dpay` |
| الأسماء البديلة | `dpay` |
| مسار المحاكي | `/rails/dpay` |
| مسار العقد المُصدَّر | `/providers/dpay/v1` |

## أنماط التحصيل

| النمط | المعنى | إجراء العميل |
| :--- | :--- | :--- |
| `OTP_PULL` | يرسل المزوّد رمز تحقق نصياً ويكتبه العميل في صفحة الدفع. | Read the OTP on the registered phone and submit it. |
| `REDIRECT` | إعادة توجيه المتصفح إلى صفحة المزوّد. | Complete payment on the provider's hosted page. |
| `EMBEDDED` | إطار أو ودجت مضمّن داخل صفحة الدفع. | Enter card details in the embedded provider frame. |
| `HYBRID` | عدة طرق دفع فرعية يديرها المزوّد نفسه. | Choose OTP, QR, pay-code, push or deep-link method and complete it. |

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
- العربية: [نظرة عامة](dpay/v1/ar/README.md) · [البدء السريع](dpay/v1/ar/getting-started.md) · [المصادقة](dpay/v1/ar/authentication.md) · [الأخطاء](dpay/v1/ar/errors.md)
