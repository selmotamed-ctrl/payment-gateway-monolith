<!-- GENERATED FILE. Source: provider-contracts/moamalat/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# معاملات NPG — نظرة عامة على عقد المزوّد (`moamalat` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **معاملات NPG** (Moamalat NPG). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/moamalat/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `moamalat` |
| العائلة | `moamalat` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | National Payment Gateway |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `moamalat` / `moamalat` |
| الأسماء البديلة | `moamalat`, `moamalat_card`, `npg` |
| مسار المحاكي | `/rails/moamalat` |
| مسار العقد المُصدَّر | `/providers/moamalat/v1` |

## أنماط التحصيل

| النمط | المعنى | إجراء العميل |
| :--- | :--- | :--- |
| `EMBEDDED` | إطار أو ودجت مضمّن داخل صفحة الدفع. | Enter card details in the embedded provider frame. |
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
- العربية: [نظرة عامة](moamalat/v1/ar/README.md) · [البدء السريع](moamalat/v1/ar/getting-started.md) · [المصادقة](moamalat/v1/ar/authentication.md) · [الأخطاء](moamalat/v1/ar/errors.md)
