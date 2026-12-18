<!-- GENERATED FILE. Source: provider-contracts/evo_pay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# البدء السريع — إيفو باي (`evo_pay`)

يشرح هذا الدليل كيف تتصل بمحاكي **إيفو باي** وتنفّذ أول عملية دفع تجريبية. يعمل المحاكي ضمن مسارين: مسار المحاكي التاريخي `/rails/evo_pay` ومسار العقد المُصدَّر `/providers/evo_pay/v1`.

## 1. تجهيز بيانات الاعتماد

أنشئ بيانات اعتماد للمزوّد في المستوى المطلوب (SANDBOX أو LIVE) عبر واجهة التحكم:

- الإصدار: `POST /control/credentials`
- التدوير: `POST /control/credentials/{credentialId}/rotate`
- الإلغاء: `POST /control/credentials/{credentialId}/revoke`

ملفات الاعتماد المطلوبة لهذا المزوّد: `api_key`.
نمط المصادقة الأساسي: `API_KEY` (API key authentication (X-API-KEY). Applied on every request before any state mutation.).

## 2. بدء الدفعة

- المسار: `POST /rails/evo_pay/Payment`
- العملة الافتراضية: `LYD`
- نمط التحصيل الافتراضي: `QR_DISPLAY`

مثال جسم طلب:

```json
{
  "reference": "REF-DEMO-001",
  "amount": "10.50",
  "currency": "LYD",
  "wallet_account_id": "WALLET-DEMO-001",
  "subMode": "REDIRECT",
  "return_url": "https://merchant.example/return",
  "cancel_url": "https://merchant.example/cancel",
  "webhook_url": "https://merchant.example/webhooks/payments"
}
```

## 3. المتابعة والتأكيد

- أنشئ/تحقق من الدفعة عبر نقطة النهاية المقابلة (انظر [نقاط النهاية](../endpoints.md) و[دورة الحياة](../lifecycle.md)).
- لا يُقبل تغيير المبلغ أو العملة بعد البدء؛ المبلغ يأتي من طلب البدء.
- استخدم رمز التحقق أو الموافقة حسب نمط التحصيل: `QR_DISPLAY`, `PUSH_APPROVAL`, `REDIRECT`.
- تحقق من الحالة عبر نقطة `GET /status/{reference}` أو ما يعادلها لدى المزوّد.

## 4. الاختبارات والبيانات التجريبية

- الحسابات التجريبية وأنماط الفشل في [الاختبار](../testing.md).
- قيم OTP السحرية: `000000`, `0000`, `999999`, `500500`.
- الأخطاء الشائعة ومعانيها في [الأخطاء](errors.md).

## روابط عربية وإنجليزية

- العربية: [نظرة عامة](evo_pay/v1/ar/README.md) · [البدء السريع](evo_pay/v1/ar/getting-started.md) · [المصادقة](evo_pay/v1/ar/authentication.md) · [الأخطاء](evo_pay/v1/ar/errors.md)
- الإنجليزية: [README](../README.md) · [Endpoints](../endpoints.md) · [Authentication](authentication.md)
