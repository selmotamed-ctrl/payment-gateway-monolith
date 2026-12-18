<!-- GENERATED FILE. Source: provider-contracts/numo_pay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# نومو باي — نظرة عامة على عقد المزوّد (`numo_pay` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **نومو باي** (Numo Pay). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/numo_pay/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `numo_pay` |
| العائلة | `numo_pay` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | Numo Pay |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `numo_pay` / `numo_pay` |
| الأسماء البديلة | `numo`, `numo_pay` |
| مسار المحاكي | `/rails/numo_pay` |
| مسار العقد المُصدَّر | `/providers/numo_pay/v1` |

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
- العربية: [نظرة عامة](numo_pay/v1/ar/README.md) · [البدء السريع](numo_pay/v1/ar/getting-started.md) · [المصادقة](numo_pay/v1/ar/authentication.md) · [الأخطاء](numo_pay/v1/ar/errors.md)
