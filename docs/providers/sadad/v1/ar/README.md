<!-- GENERATED FILE. Source: provider-contracts/sadad/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# سداد — نظرة عامة على عقد المزوّد (`sadad` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **سداد** (Sadad). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/sadad/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `sadad` |
| العائلة | `sadad` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | Almadar Aljadeed |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `sadad` / `sadad` |
| الأسماء البديلة | `almadar`, `sadad` |
| مسار المحاكي | `/rails/sadad` |
| مسار العقد المُصدَّر | `/providers/sadad/v1` |

## أنماط التحصيل

| النمط | المعنى | إجراء العميل |
| :--- | :--- | :--- |
| `OTP_PULL` | يرسل المزوّد رمز تحقق نصياً ويكتبه العميل في صفحة الدفع. | Read the OTP on the registered phone and submit it. |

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
- العربية: [نظرة عامة](sadad/v1/ar/README.md) · [البدء السريع](sadad/v1/ar/getting-started.md) · [المصادقة](sadad/v1/ar/authentication.md) · [الأخطاء](sadad/v1/ar/errors.md)
