<!-- GENERATED FILE. Source: provider-contracts/mpgs/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# MPGS (فيزا وماستركارد) — نظرة عامة على عقد المزوّد (`mpgs` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **MPGS (فيزا وماستركارد)** (MPGS (Visa/Mastercard)). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/mpgs/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `mpgs` |
| العائلة | `mpgs` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | MPGS |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `mpgs` / `mpgs` |
| الأسماء البديلة | `3ds2`, `mastercard`, `mpgs`, `visa` |
| مسار المحاكي | `/rails/mpgs` |
| مسار العقد المُصدَّر | `/providers/mpgs/v1` |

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
- العربية: [نظرة عامة](mpgs/v1/ar/README.md) · [البدء السريع](mpgs/v1/ar/getting-started.md) · [المصادقة](mpgs/v1/ar/authentication.md) · [الأخطاء](mpgs/v1/ar/errors.md)
