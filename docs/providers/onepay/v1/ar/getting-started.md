<!-- GENERATED FILE. Source: provider-contracts/onepay/v1/manifest.json. Run: bun scripts/provider-contracts/build.ts -->
# البدء السريع — ون باي (`onepay`)

يشرح هذا الدليل كيف تتصل بمحاكي **ون باي** وتنفّذ أول عملية دفع تجريبية. يعمل المحاكي ضمن مسارين: مسار المحاكي التاريخي `/rails/onepay` ومسار العقد المُصدَّر `/providers/onepay/v1`.

## 1. تجهيز بيانات الاعتماد

أنشئ بيانات اعتماد للمزوّد في المستوى المطلوب (SANDBOX أو LIVE) عبر واجهة التحكم:

- الإصدار: `POST /control/credentials`
- التدوير: `POST /control/credentials/{credentialId}/rotate`
- الإلغاء: `POST /control/credentials/{credentialId}/revoke`

ملفات الاعتماد المطلوبة لهذا المزوّد: `client_certificate`, `private_key`.
نمط المصادقة الأساسي: `MUTUAL_TLS` (Mutual TLS client-certificate authentication. The emulator pins the SHA-256 fingerprint of the presented client certificate to the issued credential (a per-issuance self-signed certificate); it does not validate an external CA chain. Authentication runs before any state mutation.).

## 2. بدء الدفعة

- المسار: `POST /rails/onepay/payment`
- العملة الافتراضية: `LYD`
- نمط التحصيل الافتراضي: `QR_DISPLAY`

مثال جسم طلب:

```json
{
  "reference": "REF-DEMO-001",
  "amount": "10.50",
  "currency": "LYD",
  "card_number": "0915000001",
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
- استخدم رمز التحقق أو الموافقة حسب نمط التحصيل: `QR_DISPLAY`, `PAY_CODE`, `OTP_PULL`, `HYBRID`.
- تحقق من الحالة عبر نقطة `GET /status/{reference}` أو ما يعادلها لدى المزوّد.

## 4. الاختبارات والبيانات التجريبية

- الحسابات التجريبية وأنماط الفشل في [الاختبار](../testing.md).
- قيم OTP السحرية: `000000`, `0000`, `999999`, `500500`.
- الأخطاء الشائعة ومعانيها في [الأخطاء](errors.md).

## روابط عربية وإنجليزية

- العربية: [نظرة عامة](onepay/v1/ar/README.md) · [البدء السريع](onepay/v1/ar/getting-started.md) · [المصادقة](onepay/v1/ar/authentication.md) · [الأخطاء](onepay/v1/ar/errors.md)
- الإنجليزية: [README](../README.md) · [Endpoints](../endpoints.md) · [Authentication](authentication.md)
