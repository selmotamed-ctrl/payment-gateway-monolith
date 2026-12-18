<!-- GENERATED FILE. Source: provider-contracts/evo_pay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# إيفو باي — نظرة عامة على عقد المزوّد (`evo_pay` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **إيفو باي** (Evo Pay). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/evo_pay/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `evo_pay` |
| العائلة | `evo_pay` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | Evo Wallet |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `evopay` / `evo_pay` |
| الأسماء البديلة | `evo wallet`, `evo_pay`, `evopay` |
| مسار المحاكي | `/rails/evo_pay` |
| مسار العقد المُصدَّر | `/providers/evo_pay/v1` |

## أنماط التحصيل

| النمط | المعنى | إجراء العميل |
| :--- | :--- | :--- |
| `QR_DISPLAY` | تعرض صفحة الدفع رمز QR ليمسحه تطبيق المحفظة أو البنك. | Scan the QR code with a wallet/bank app. |
| `PUSH_APPROVAL` | يرسل المزوّد طلب موافقة إلى تطبيق المحفظة. | Tap approve/decline in the wallet app (simulated in the tester portal). |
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
- العربية: [نظرة عامة](evo_pay/v1/ar/README.md) · [البدء السريع](evo_pay/v1/ar/getting-started.md) · [المصادقة](evo_pay/v1/ar/authentication.md) · [الأخطاء](evo_pay/v1/ar/errors.md)
