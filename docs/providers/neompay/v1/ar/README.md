<!-- GENERATED FILE. Source: provider-contracts/neompay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# نيوم باي — نظرة عامة على عقد المزوّد (`neompay` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **نيوم باي** (NeomPay). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/neompay/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `neompay` |
| العائلة | `neompay` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | Neom |
| النوع / البلد | INTERNAL / LY |
| الحالة | supported |
| رمز السكة / البوابة | `neompay` / `neompay` |
| الأسماء البديلة | `neom wallet`, `neompay`, `neompay_wallet` |
| مسار المحاكي | `/rails/neompay` |
| مسار العقد المُصدَّر | `/providers/neompay/v1` |

## أنماط التحصيل

| النمط | المعنى | إجراء العميل |
| :--- | :--- | :--- |
| `OTP_PULL` | يرسل المزوّد رمز تحقق نصياً ويكتبه العميل في صفحة الدفع. | Read the OTP on the registered phone and submit it. |
| `PUSH_APPROVAL` | يرسل المزوّد طلب موافقة إلى تطبيق المحفظة. | Tap approve/decline in the wallet app (simulated in the tester portal). |
| `QR_DISPLAY` | تعرض صفحة الدفع رمز QR ليمسحه تطبيق المحفظة أو البنك. | Scan the QR code with a wallet/bank app. |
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
- العربية: [نظرة عامة](neompay/v1/ar/README.md) · [البدء السريع](neompay/v1/ar/getting-started.md) · [المصادقة](neompay/v1/ar/authentication.md) · [الأخطاء](neompay/v1/ar/errors.md)
