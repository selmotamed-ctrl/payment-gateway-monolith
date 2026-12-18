<!-- GENERATED FILE. Source: provider-contracts/gpay_libya/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# جي باي ليبيا — نظرة عامة على عقد المزوّد (`gpay_libya` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **جي باي ليبيا** (GPay Libya). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/gpay_libya/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `gpay_libya` |
| العائلة | `gpay_libya` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | GPay Libya |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `gpay_libya` / `gpay_libya` |
| الأسماء البديلة | `gpay`, `gpay_libya` |
| مسار المحاكي | `/rails/gpay_libya` |
| مسار العقد المُصدَّر | `/providers/gpay_libya/v1` |

## أنماط التحصيل

| النمط | المعنى | إجراء العميل |
| :--- | :--- | :--- |
| `PUSH_APPROVAL` | يرسل المزوّد طلب موافقة إلى تطبيق المحفظة. | Tap approve/decline in the wallet app (simulated in the tester portal). |
| `QR_DISPLAY` | تعرض صفحة الدفع رمز QR ليمسحه تطبيق المحفظة أو البنك. | Scan the QR code with a wallet/bank app. |
| `OTP_PULL` | يرسل المزوّد رمز تحقق نصياً ويكتبه العميل في صفحة الدفع. | Read the OTP on the registered phone and submit it. |
| `DEEP_LINK` | رابط عميق يفتح تطبيق المزوّد بالمبلغ جاهزاً. | Tap the deep link to open the wallet app. |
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
- العربية: [نظرة عامة](gpay_libya/v1/ar/README.md) · [البدء السريع](gpay_libya/v1/ar/getting-started.md) · [المصادقة](gpay_libya/v1/ar/authentication.md) · [الأخطاء](gpay_libya/v1/ar/errors.md)
