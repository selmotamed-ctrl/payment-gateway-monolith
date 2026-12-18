<!-- GENERATED FILE. Source: provider-contracts/libyana/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# ليبيانا — نظرة عامة على عقد المزوّد (`libyana` · v1)

هذه الوثيقة العربية هي المدخل المختصر لعقد المزوّد **ليبيانا** (Libyana). المصدر الرسمي الكامل هو ملف البيان `provider-contracts/libyana/v1/manifest.json` والوثائق الإنجليزية المرافقة.

## لمحة سريعة

| الخاصية | القيمة |
| :--- | :--- |
| رمز المزوّد | `libyana` |
| العائلة | `libyana` |
| الإصدار | `v1` (المخطط `1.0`) |
| المشغّل | Libyana |
| النوع / البلد | DIRECT / LY |
| الحالة | supported |
| رمز السكة / البوابة | `libyana` / `libyana` |
| الأسماء البديلة | `libyana` |
| مسار المحاكي | `/rails/libyana` |
| مسار العقد المُصدَّر | `/providers/libyana/v1` |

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
- العربية: [نظرة عامة](libyana/v1/ar/README.md) · [البدء السريع](libyana/v1/ar/getting-started.md) · [المصادقة](libyana/v1/ar/authentication.md) · [الأخطاء](libyana/v1/ar/errors.md)
