<!-- GENERATED FILE. Source: provider-contracts/mobicash/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# البدء السريع — موبي كاش (`mobicash`)

يشرح هذا الدليل كيف تتصل بمحاكي **موبي كاش** وتنفّذ أول عملية دفع تجريبية. يعمل المحاكي ضمن مسارين: مسار المحاكي التاريخي `/rails/mobicash` ومسار العقد المُصدَّر `/providers/mobicash/v1`.

## 1. تجهيز بيانات الاعتماد

أنشئ بيانات اعتماد للمزوّد في المستوى المطلوب (SANDBOX أو LIVE) عبر واجهة التحكم:

- الإصدار: `POST /control/credentials`
- التدوير: `POST /control/credentials/{credentialId}/rotate`
- الإلغاء: `POST /control/credentials/{credentialId}/revoke`

ملفات الاعتماد المطلوبة لهذا المزوّد: `access_token`.
نمط المصادقة الأساسي: `PERMANENT_TOKEN` (Permanent bearer token presented in the Authorization header (with optional secondary API key header).).

## 2. بدء الدفعة

- المسار: `POST /rails/mobicash/payment`
- العملة الافتراضية: `LYD`
- نمط التحصيل الافتراضي: `OTP_PULL`

مثال جسم طلب:

```json
{
  "reference": "REF-DEMO-001",
  "amount": "10.50",
  "currency": "LYD",
  "card_number": "0912000001",
  "customer_mobile": "0910000001",
  "subMode": "OTP_PULL",
  "return_url": "https://merchant.example/return",
  "cancel_url": "https://merchant.example/cancel",
  "webhook_url": "https://merchant.example/webhooks/payments"
}
```

## 3. المتابعة والتأكيد

- أنشئ/تحقق من الدفعة عبر نقطة النهاية المقابلة (انظر [نقاط النهاية](../endpoints.md) و[دورة الحياة](../lifecycle.md)).
- لا يُقبل تغيير المبلغ أو العملة بعد البدء؛ المبلغ يأتي من طلب البدء.
- استخدم رمز التحقق أو الموافقة حسب نمط التحصيل: `OTP_PULL`, `QR_DISPLAY`, `PAY_CODE`, `HYBRID`.
- تحقق من الحالة عبر نقطة `GET /status/{reference}` أو ما يعادلها لدى المزوّد.

## 4. الاختبارات والبيانات التجريبية

- الحسابات التجريبية وأنماط الفشل في [الاختبار](../testing.md).
- قيم OTP السحرية: `000000`, `0000`, `999999`, `500500`.
- الأخطاء الشائعة ومعانيها في [الأخطاء](errors.md).

## روابط عربية وإنجليزية

- العربية: [نظرة عامة](mobicash/v1/ar/README.md) · [البدء السريع](mobicash/v1/ar/getting-started.md) · [المصادقة](mobicash/v1/ar/authentication.md) · [الأخطاء](mobicash/v1/ar/errors.md)
- الإنجليزية: [README](../README.md) · [Endpoints](../endpoints.md) · [Authentication](authentication.md)
