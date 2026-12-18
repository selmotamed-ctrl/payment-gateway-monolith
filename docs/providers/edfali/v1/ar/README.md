<!-- GENERATED FILE. Source: provider-contracts/edfali/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# إدفالي — نظرة عامة على عقد المزوّد (`edfali` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **إدفالي** (Edfali). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/edfali/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `edfali` |
| العائلة | `edfali` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | Banque de Commerce |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `edfali` / `edfali` |
| الأسماء البديلة | `adfali`, `edfaa li`, `edfali` |
| مسار المحاكي | `/rails/edfali` |
| مسار العقد المُصدَّر | `/providers/edfali/v1` |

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
- العربية: [نظرة عامة](edfali/v1/ar/README.md) · [البدء السريع](edfali/v1/ar/getting-started.md) · [المصادقة](edfali/v1/ar/authentication.md) · [الأخطاء](edfali/v1/ar/errors.md)
