<!-- GENERATED FILE. Source: provider-contracts/gpay_libya/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# البدء السريع — جي باي ليبيا (`gpay_libya`)

يشرح هذا الدليل كيف تتصل بمحاكي **جي باي ليبيا** وتنفّذ أول عملية دفع تجريبية. يعمل المحاكي ضمن مسارين: مسار المحاكي التاريخي `/rails/gpay_libya` ومسار العقد المُصدَّر `/providers/gpay_libya/v1`.

## 1. تجهيز بيانات الاعتماد

أنشئ بيانات اعتماد للمزوّد في المستوى المطلوب (SANDBOX أو LIVE) عبر واجهة التحكم:

- الإصدار: `POST /control/credentials`
- التدوير: `POST /control/credentials/{credentialId}/rotate`
- الإلغاء: `POST /control/credentials/{credentialId}/revoke`

ملفات الاعتماد المطلوبة لهذا المزوّد: `api_key`, `secret_key`.
نمط المصادقة الأساسي: `REQUEST_SIGNATURE` (Signed provider request: API key header, Unix timestamp and HMAC-SHA256 signature over canonicalized request fields.).

## 2. بدء الدفعة

- المسار: `POST /rails/gpay_libya/request`
- العملة الافتراضية: `LYD`
- نمط التحصيل الافتراضي: `PUSH_APPROVAL`

مثال جسم طلب:

```json
{
  "reference": "REF-DEMO-001",
  "amount": "10.50",
  "currency": "LYD",
  "customer_mobile": "0910000001",
  "wallet_id": "WALLET-DEMO-001",
  "subMode": "OTP_PULL",
  "return_url": "https://merchant.example/return",
  "cancel_url": "https://merchant.example/cancel",
  "webhook_url": "https://merchant.example/webhooks/payments"
}
```

## 3. المتابعة والتأكيد

- أنشئ/تحقق من الدفعة عبر نقطة النهاية المقابلة (انظر [نقاط النهاية](../endpoints.md) و[دورة الحياة](../lifecycle.md)).
- لا يُقبل تغيير المبلغ أو العملة بعد البدء؛ المبلغ يأتي من طلب البدء.
- استخدم رمز التحقق أو الموافقة حسب نمط التحصيل: `PUSH_APPROVAL`, `QR_DISPLAY`, `OTP_PULL`, `DEEP_LINK`, `HYBRID`.
- تحقق من الحالة عبر نقطة `GET /status/{reference}` أو ما يعادلها لدى المزوّد.

## 4. الاختبارات والبيانات التجريبية

- الحسابات التجريبية وأنماط الفشل في [الاختبار](../testing.md).
- قيم OTP السحرية: `000000`, `0000`, `999999`, `500500`.
- الأخطاء الشائعة ومعانيها في [الأخطاء](errors.md).

## روابط عربية وإنجليزية

- العربية: [نظرة عامة](gpay_libya/v1/ar/README.md) · [البدء السريع](gpay_libya/v1/ar/getting-started.md) · [المصادقة](gpay_libya/v1/ar/authentication.md) · [الأخطاء](gpay_libya/v1/ar/errors.md)
- الإنجليزية: [README](../README.md) · [Endpoints](../endpoints.md) · [Authentication](authentication.md)
