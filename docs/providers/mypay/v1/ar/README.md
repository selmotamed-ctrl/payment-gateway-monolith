<!-- GENERATED FILE. Source: provider-contracts/mypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# ماي باي — نظرة عامة على عقد المزوّد (`mypay` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **ماي باي** (MyPay). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/mypay/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `mypay` |
| العائلة | `mypay` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | MyPay |
| النوع / البلد | AGGREGATOR / LY |
| الحالة | supported |
| رمز السكة / البوابة | `mypay` / `mypay` |
| الأسماء البديلة | `mypay`, `mypay aggregator` |
| مسار المحاكي | `/rails/mypay` |
| مسار العقد المُصدَّر | `/providers/mypay/v1` |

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
- العربية: [نظرة عامة](mypay/v1/ar/README.md) · [البدء السريع](mypay/v1/ar/getting-started.md) · [المصادقة](mypay/v1/ar/authentication.md) · [الأخطاء](mypay/v1/ar/errors.md)
