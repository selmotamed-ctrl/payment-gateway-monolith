<!-- GENERATED FILE. Source: provider-contracts/yussor/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# يوسور — نظرة عامة على عقد المزوّد (`yussor` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **يوسور** (Yussor Pay). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/yussor/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `yussor` |
| العائلة | `yussor` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | National Commercial Bank |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `yussor_pay` / `yussor` |
| الأسماء البديلة | `yussor`, `yussor pay`, `yussor_pay` |
| مسار المحاكي | `/rails/yussor` |
| مسار العقد المُصدَّر | `/providers/yussor/v1` |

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
- العربية: [نظرة عامة](yussor/v1/ar/README.md) · [البدء السريع](yussor/v1/ar/getting-started.md) · [المصادقة](yussor/v1/ar/authentication.md) · [الأخطاء](yussor/v1/ar/errors.md)
