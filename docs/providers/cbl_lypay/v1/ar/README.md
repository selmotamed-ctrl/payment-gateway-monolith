<!-- GENERATED FILE. Source: provider-contracts/cbl_lypay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# لاي باي — نظرة عامة على عقد المزوّد (`cbl_lypay` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **لاي باي** (CBL LYPay). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/cbl_lypay/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `cbl_lypay` |
| العائلة | `cbl_lypay` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | Central Bank of Libya |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `ly_pay` / `cbl_lypay` |
| الأسماء البديلة | `cbl instant payment`, `cbl_lypay`, `ly_pay`, `lypay` |
| مسار المحاكي | `/rails/cbl_lypay` |
| مسار العقد المُصدَّر | `/providers/cbl_lypay/v1` |

## أنماط التحصيل

| النمط | المعنى | إجراء العميل |
| :--- | :--- | :--- |
| `QR_DISPLAY` | تعرض صفحة الدفع رمز QR ليمسحه تطبيق المحفظة أو البنك. | Scan the QR code with a wallet/bank app. |
| `PUSH_APPROVAL` | يرسل المزوّد طلب موافقة إلى تطبيق المحفظة. | Tap approve/decline in the wallet app (simulated in the tester portal). |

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
- العربية: [نظرة عامة](cbl_lypay/v1/ar/README.md) · [البدء السريع](cbl_lypay/v1/ar/getting-started.md) · [المصادقة](cbl_lypay/v1/ar/authentication.md) · [الأخطاء](cbl_lypay/v1/ar/errors.md)
