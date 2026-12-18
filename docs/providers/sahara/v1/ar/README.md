<!-- GENERATED FILE. Source: provider-contracts/sahara/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# صحراء باي — نظرة عامة على عقد المزوّد (`sahara` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **صحراء باي** (Sahara Pay). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/sahara/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `sahara` |
| العائلة | `sahara` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | Sahara Bank |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `sahara_pay` / `sahara` |
| الأسماء البديلة | `sahara`, `sahara pay`, `sahara_pay` |
| مسار المحاكي | `/rails/sahara` |
| مسار العقد المُصدَّر | `/providers/sahara/v1` |

## أنماط التحصيل

| النمط | المعنى | إجراء العميل |
| :--- | :--- | :--- |
| `OTP_PULL` | يرسل المزوّد رمز تحقق نصياً ويكتبه العميل في صفحة الدفع. | Read the OTP on the registered phone and submit it. |
| `QR_DISPLAY` | تعرض صفحة الدفع رمز QR ليمسحه تطبيق المحفظة أو البنك. | Scan the QR code with a wallet/bank app. |
| `PAY_CODE` | رمز دفع قصير يُدخله العميل في تطبيق المزوّد. | Enter/send the pay code in the wallet app. |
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
- العربية: [نظرة عامة](sahara/v1/ar/README.md) · [البدء السريع](sahara/v1/ar/getting-started.md) · [المصادقة](sahara/v1/ar/authentication.md) · [الأخطاء](sahara/v1/ar/errors.md)
