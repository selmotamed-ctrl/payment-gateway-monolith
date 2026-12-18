<!-- GENERATED FILE. Source: provider-contracts/tlync/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# تي لينك — نظرة عامة على عقد المزوّد (`tlync` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **تي لينك** (Tadawul T-LYNC). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/tlync/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `tlync` |
| العائلة | `tlync` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | Tadawul |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `tlync` / `tlync` |
| الأسماء البديلة | `t-lync`, `tadawul`, `tdsp`, `tlync` |
| مسار المحاكي | `/rails/tlync` |
| مسار العقد المُصدَّر | `/providers/tlync/v1` |

## أنماط التحصيل

| النمط | المعنى | إجراء العميل |
| :--- | :--- | :--- |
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
- العربية: [نظرة عامة](tlync/v1/ar/README.md) · [البدء السريع](tlync/v1/ar/getting-started.md) · [المصادقة](tlync/v1/ar/authentication.md) · [الأخطاء](tlync/v1/ar/errors.md)
