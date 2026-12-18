<!-- GENERATED FILE. Source: provider-contracts/moamalat/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# البدء السريع — معاملات NPG (`moamalat`)

يشرح هذا الدليل كيف تتصل بمحاكي **معاملات NPG** وتنفّذ أول عملية دفع تجريبية. يعمل المحاكي ضمن مسارين: مسار المحاكي التاريخي `/rails/moamalat` ومسار العقد المُصدَّر `/providers/moamalat/v1`.

## 1. تجهيز بيانات الاعتماد

أنشئ بيانات اعتماد للمزوّد في المستوى المطلوب (SANDBOX أو LIVE) عبر واجهة التحكم:

- الإصدار: `POST /control/credentials`
- التدوير: `POST /control/credentials/{credentialId}/rotate`
- الإلغاء: `POST /control/credentials/{credentialId}/revoke`

ملفات الاعتماد المطلوبة لهذا المزوّد: `merchant_id`, `secret_key`, `secret_encoding`.
نمط المصادقة الأساسي: `REQUEST_SIGNATURE` (Request-signature authentication: merchant identifier, timestamp and HMAC-SHA256 signature over the canonical request fields.).

## 2. بدء الدفعة

- المسار: `POST /rails/moamalat/sessions`
- العملة الافتراضية: `LYD`
- نمط التحصيل الافتراضي: `EMBEDDED`

مثال جسم طلب:

```json
{
  "reference": "REF-DEMO-001",
  "amount": "10500",
  "currency": "LYD",
  "subMode": "REDIRECT",
  "return_url": "https://merchant.example/return",
  "cancel_url": "https://merchant.example/cancel",
  "webhook_url": "https://merchant.example/webhooks/payments"
}
```

## 3. المتابعة والتأكيد

- أنشئ/تحقق من الدفعة عبر نقطة النهاية المقابلة (انظر [نقاط النهاية](../endpoints.md) و[دورة الحياة](../lifecycle.md)).
- لا يُقبل تغيير المبلغ أو العملة بعد البدء؛ المبلغ يأتي من طلب البدء.
- استخدم رمز التحقق أو الموافقة حسب نمط التحصيل: `EMBEDDED`, `REDIRECT`.
- تحقق من الحالة عبر نقطة `GET /status/{reference}` أو ما يعادلها لدى المزوّد.

## 4. الاختبارات والبيانات التجريبية

- الحسابات التجريبية وأنماط الفشل في [الاختبار](../testing.md).
- قيم OTP السحرية: `000000`, `0000`, `999999`, `500500`.
- الأخطاء الشائعة ومعانيها في [الأخطاء](errors.md).

## روابط عربية وإنجليزية

- العربية: [نظرة عامة](moamalat/v1/ar/README.md) · [البدء السريع](moamalat/v1/ar/getting-started.md) · [المصادقة](moamalat/v1/ar/authentication.md) · [الأخطاء](moamalat/v1/ar/errors.md)
- الإنجليزية: [README](../README.md) · [Endpoints](../endpoints.md) · [Authentication](authentication.md)
