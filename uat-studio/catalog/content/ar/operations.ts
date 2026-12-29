import act06_s02 from "./act06-s02.md" with { type: "text" };
import act16_s05 from "./act16-s05.md" with { type: "text" };
import act09_s01 from "./act09-s01.md" with { type: "text" };
import act09_s02 from "./act09-s02.md" with { type: "text" };
import act09_s03 from "./act09-s03.md" with { type: "text" };
import act09_s04 from "./act09-s04.md" with { type: "text" };
import act07_s09 from "./act07-s09.md" with { type: "text" };
import act02_s04 from "./act02-s04.md" with { type: "text" };
import act16_s03 from "./act16-s03.md" with { type: "text" };
import act10_s01 from "./act10-s01.md" with { type: "text" };
import act10_s02 from "./act10-s02.md" with { type: "text" };
import act10_s03 from "./act10-s03.md" with { type: "text" };
import act10_s04 from "./act10-s04.md" with { type: "text" };
import act10_s05 from "./act10-s05.md" with { type: "text" };
import act16_s06 from "./act16-s06.md" with { type: "text" };
import act07_s10 from "./act07-s10.md" with { type: "text" };
import act16_s02 from "./act16-s02.md" with { type: "text" };
import act11_s01 from "./act11-s01.md" with { type: "text" };
import act11_s02 from "./act11-s02.md" with { type: "text" };
import act11_s03 from "./act11-s03.md" with { type: "text" };
import act11_s04 from "./act11-s04.md" with { type: "text" };
import act02_s01 from "./act02-s01.md" with { type: "text" };
import act02_s03 from "./act02-s03.md" with { type: "text" };
import act16_s01 from "./act16-s01.md" with { type: "text" };
import act12_s02 from "./act12-s02.md" with { type: "text" };
import act12_s03 from "./act12-s03.md" with { type: "text" };
import act12_s04 from "./act12-s04.md" with { type: "text" };
import act13_s01 from "./act13-s01.md" with { type: "text" };
import act13_s02 from "./act13-s02.md" with { type: "text" };
import act13_s03 from "./act13-s03.md" with { type: "text" };
import act13_s04 from "./act13-s04.md" with { type: "text" };
import act14_s01 from "./act14-s01.md" with { type: "text" };
import act14_s02 from "./act14-s02.md" with { type: "text" };
import act14_s03 from "./act14-s03.md" with { type: "text" };
import act14_s04 from "./act14-s04.md" with { type: "text" };
import act15_s01 from "./act15-s01.md" with { type: "text" };
import act15_s02 from "./act15-s02.md" with { type: "text" };
import act15_s03 from "./act15-s03.md" with { type: "text" };
import act15_s04 from "./act15-s04.md" with { type: "text" };
import act15_s05 from "./act15-s05.md" with { type: "text" };
import act16_s07 from "./act16-s07.md" with { type: "text" };
import act18_s04 from "./act18-s04.md" with { type: "text" };
import act17_s01 from "./act17-s01.md" with { type: "text" };
import act17_s02 from "./act17-s02.md" with { type: "text" };
import act17_s03 from "./act17-s03.md" with { type: "text" };
import act17_s04 from "./act17-s04.md" with { type: "text" };
import act17_s05 from "./act17-s05.md" with { type: "text" };
import act18_s01 from "./act18-s01.md" with { type: "text" };
import act18_s02 from "./act18-s02.md" with { type: "text" };
import act18_s03 from "./act18-s03.md" with { type: "text" };
import act18_s05 from "./act18-s05.md" with { type: "text" };

export const operations = {
  "act06-s02": {
    markdown: act06_s02,
    "checks": {
      "area-a17-portals": {
        "label": "استجابة البوابات الأربع",
        "description": "يفحص الوصول إلى البوابات بعد تعطيل الوجهة المؤقتة.",
        "expected": "تستجيب البوابات الأربع برمز HTTP 200."
      }
    },
    "confirmations": {
      "token-tested": "أنشأت رمز v2 واختفت قيمته بعد التحديث وعدّلت قائمة IP ثم أبطلته.",
      "webhook-tested": "أضفت وجهة وأرسلت حدث اختبار وفحصت محاولات تسليمه.",
      "cleanup-done": "عطّلت وجهة الاختبار المؤقتة لإيقاف محاولات الإعادة."
    },
    "behindTheScenes": [
      "يرسل MerchantWebhookWorker إشعارات موقّعة عبر HTTPS فقط. يثبّت pg-egress عنوان IP عاماً بعد حلّ اسم المضيف ولا يتّبع إعادة التوجيه."
    ],
    "failureHints": [
      {
        "symptom": "زر إنشاء الرمز مخفي.",
        "fix": "راجع دور مدير التاجر وصلاحية token:manage والتطبيق المحدّد."
      },
      {
        "symptom": "انتقل الإرسال فوراً إلى PARKED.",
        "fix": "راجع عنوان HTTPS وفئة الرد وغياب إعادة التوجيه وعناوين الشبكات الخاصة."
      }
    ],
    "engineeringReference": {
      "title": "ترويسات الإشعار",
      "lines": [
        "تستخدم الخدمة `webhook-id` و`webhook-timestamp` و`webhook-signature` وفق معيار Standard Webhooks. راجع سجلّ المحاولات للتحقّق من التسليم نفسه."
      ]
    },
  },
  "act16-s05": {
    markdown: act16_s05,
    "checks": {
      "area-a17-portals": {
        "label": "جاهزية البوابات أثناء اختبار الأحداث",
        "description": "يتحقّق من استجابات الخدمات العامة. افحص صلاحية قراءة الأحداث بالطلب المنفصل.",
        "expected": "تعيد كل بوابة من الأربع HTTP 200."
      }
    },
    "confirmations": {
      "tabs-checked": "راجعت إعادة عرض الأحداث ومخطّطاتها وعقد OpenAPI.",
      "v2-and-scope": "راجعت شارة v2 وتحقّقت من رفض قراءة الأحداث بالرمز المحدود برمز 403 INSUFFICIENT_SCOPE."
    },
    "behindTheScenes": [
      "تُقيّد الأحداث بتطبيق الرمز وتُستكمل القراءة من آخر معرّف مسترجع حتى عند وصول دفعات جديدة."
    ],
    "failureHints": [
      {
        "symptom": "لا يظهر زر تحميل الأحداث الأقدم.",
        "fix": "راجع المرشّح وعدد الأحداث وقيمة hasMore. قد تكفي صفحة واحدة."
      },
      {
        "symptom": "يعيد طلب الأحداث 403.",
        "fix": "راجع وجود event:read أو payment:read. الرفض متوقّع عند الاقتصار على link:read."
      }
    ],
    "engineeringReference": {
      "title": "عقد الأحداث",
      "lines": [
        "تستخدم واجهة `/api/v1/merchant/external/events` ترويسة Authorization مع رمز Bearer ومؤشّر الصفحة التالية."
      ]
    },
  },
  "act09-s01": {
    markdown: act09_s01,
    "checks": {
      "area-a05-transactions": {
        "label": "قراءة قائمة المعاملات وملخّصها",
        "description": "يتحقّق من استجابة واجهة المعاملات في الإدارة.",
        "expected": "تعيد القائمة والملخّص HTTP 200."
      }
    },
    "confirmations": {
      "attempts-and-steps": "رشّحت محاولات الدفع وراجعت الملخّص وسجلات الخطوات.",
      "inbound-drawer": "فحصت صفحة الإشعارات الواردة وتتبّعت إشعاراً مرتبطاً بمحاولة الدفع.",
      "inquiry-checklist": "تأكّدت من اشتراط بنود الاستعلام الثلاثة قبل الإرسال."
    },
    "behindTheScenes": [
      "يصل الإشعار إلى صندوق الوارد أولاً ثم تربطه المعالجة بالمحاولة. تختلف سلامة التوقيع عن نجاح الربط."
    ],
    "failureHints": [
      {
        "symptom": "تعذّرت جدولة الاستعلام.",
        "fix": "راجع حالة المحاولة وأهليتها وصلاحيات المشغّل. لا ترسل استعلاماً مكرّراً."
      },
      {
        "symptom": "خلت صفحة الإشعارات الفعلية.",
        "fix": "امسح المرشّحات وراجع فترة الاستلام والبيئة. استخدم الواجهة التجريبية لأحداث التدريب."
      }
    ],
    "engineeringReference": {
      "title": "سجل الاتصالات",
      "lines": [
        "تُظهر بطاقات `Gateway step logs` حقول `phase` و`stepId` و`durationMs`. يجب حجب الأسرار عن معاينات الطلبات والردود."
      ]
    },
  },
  "act09-s02": {
    markdown: act09_s02,
    "checks": {
      "case-a-timeout": {
        "label": "المحاولة غير محسومة بعد انتهاء المهلة",
        "description": "افحص سجل الدفع والمحاولة مباشرة قبل الاستعادة.",
        "expected": "كلاهما UNKNOWN ويبدأ الخطأ بـ MISSING_REQUIRED_OUTPUT ويسجّل SUBMIT ردّ 504 ونتيجة UNKNOWN."
      },
      "case-a-no-charge": {
        "label": "لا خصم أثناء حجز المصرف",
        "description": "يقارن القيد وسجل المصرف قبل الموافقة.",
        "expected": "لا قيد ولا رابط دفتر. معاملة AWAITING_ACTION واحدة تحجز 125.0000 دينار دون تسوية."
      },
      "case-a-healthy-scenario": {
        "label": "عودة «ادفعلي» إلى الإعداد السليم",
        "description": "يفحص السيناريو بعد استعادة Healthy baseline.",
        "expected": "الفشل 0% والتأخير 20–120 مللي ثانية ووزن SUBMIT يساوي 40 ووزن تعليق المهلة 14."
      },
      "case-a-bank-approve": {
        "label": "موافقة المصرف على الحجز",
        "description": "يطابق المرجع بالمحاولة بعد الاعتماد اليدوي.",
        "expected": "المحاولة موجودة والمصرف يعرض PAID وتسوية 125.0000 وقد تبقى قيمة الحجز."
      },
      "case-a-resolved": {
        "label": "حسم المحاولة بقيد واحد متزن",
        "description": "يفحص نتيجة الاستعلام ومعرّف القيد والمبلغ المطلوب.",
        "expected": "الحالة SUCCEEDED ومعرّف القيد موجود والمبلغ 125.0000 وقيد واحد بخمسة أسطر مجموع كل طرف 126.5000."
      },
      "case-a-replay": {
        "label": "إعادة التأكيد دون خصم ثانٍ",
        "description": "يعدّ المحاولات والنجاحات والقيود والمعاملات المصرفية بعد إعادة الطلب.",
        "expected": "محاولة واحدة وقيد متزن واحد ونجاح واحد وصف واحد للرابط ومعاملة مصرفية واحدة."
      }
    },
    "confirmations": {
      "conf-unknown-pending": "رأيت UNKNOWN أو VERIFYING دون قيد وحجز 125.0000 بلا تسوية قبل الاستعادة.",
      "conf-healthy-approved": "أعدت الإعداد السليم واعتمدت المعاملة المعلّقة فأصبحت Paid.",
      "conf-inquiry-succeeded": "حسمت النتيجة باستعلام العودة ورأيت نجاحاً وقيداً واحداً متزناً.",
      "conf-replay-same-result": "أعدت التأكيد بالمفتاح نفسه واستلمت المعرّف نفسه وSUCCEEDED دون خصم أو قيد ثانٍ."
    },
    "shortcuts": {
      "dl-prep-edfali-timeout": {
        "label": "تجهيز رابط مهلة «ادفعلي»",
        "note": "يمسح مساحة تاجر المختبر ويطبّق عطل التأكيد وينشئ رابطاً دون دفعه. العبارة PREPARE CASE A."
      },
      "dl-fr-chaos-preset": {
        "label": "تطبيق سيناريو محاكاة الأعطال",
        "note": "حدّد شبكة edfali والنطاق rail والإعداد المطلوب. العبارة APPLY FAKE RAILS PRESET."
      },
      "dl-reset-edfali-timeout": {
        "label": "إعادة ضبط تجهيز المهلة",
        "note": "يمسح مساحة المختبر ويستعيد الحالة السليمة. العبارة RESET CASE A."
      }
    },
    "behindTheScenes": [
      "تحدث مهلة SUBMIT قبل معرفة النتيجة المصرفية. تبقى المحاولة مفتوحة للاستعلام دون إعادة تلقائية لطلب يحرّك المال.",
      "تربط المنصة النتيجة بمفتاح التأكيد وتمنع إنشاء قيد ثانٍ للنجاح نفسه."
    ],
    "failureHints": [
      {
        "symptom": "فشل فحص المهلة أو ظهر VERIFYING.",
        "fix": "راجع توقيت الاستعلام ومرحلة العطل ورمز 504. لا تُعد التأكيد لافتعال المهلة."
      },
      {
        "symptom": "تظهر UNKNOWN في الإدارة ولا يظهر صف المصرف.",
        "fix": "اختر بيئة الاختبار في Fake Rails وابحث بالمرجع الكامل من استجابة البدء."
      },
      {
        "symptom": "تعذّرت الموافقة في المصرف.",
        "fix": "تتاح الموافقة اليدوية فقط في Awaiting action. راجع اختيار سيناريو المهلة قبل بدء المحاولة."
      },
      {
        "symptom": "فشل الفحص المسبق للمختبر.",
        "fix": "راجع رمز كل إخفاق. اطلب من المشغّل التحقّق من بيانات اعتماد المختبر أو دخول الإدارة عند ظهور CREDENTIALS_PRESENT أو ADMIN_LOGIN."
      },
      {
        "symptom": "فشل تشغيل الإجراء بعد نجاح الفحص.",
        "fix": "راجع الرمز والخطوة والرسالة. أعد الفحص المسبق عند ظهور PREFLIGHT_REQUIRED أو PREFLIGHT_FAILED."
      },
      {
        "symptom": "أعاد استعلام الإدارة 404.",
        "fix": "استخدم مسار عودة الدافع بالمرجع التجريبي."
      },
      {
        "symptom": "بقي مبلغ الحجز بعد الاعتماد.",
        "fix": "راجع PAID والمبلغ المسوّى. بقاء قيمة الحجز المعروضة وحدها لا يثبت خصماً ثانياً."
      },
      {
        "symptom": "أعادت الإعادة 409 ATTEMPT_NOT_CONFIRMABLE.",
        "fix": "تحقّق من المفتاح الأصلي والطلب نفسه. يُرفض مفتاح جديد بعد انتهاء المحاولة."
      },
      {
        "symptom": "تغيّرت مساحة المختبر بعد التجهيز.",
        "fix": "يعيد التجهيز ضبط التاجر الثابت. استخدم مساراً يدوياً منفصلاً عند الحاجة إلى الحفاظ على البيانات."
      },
      {
        "symptom": "فشل فحص عدم الخصم.",
        "fix": "راجع القيود. قد يكون الاستعلام أو العامل الدوري قد حسم المحاولة بالفعل. سجّل التوقيت والحالة."
      },
      {
        "symptom": "فشل فحص السيناريو السليم.",
        "fix": "راجع إعداد ادفعلي في /scenarios وتحقّق من احتمال فشل 0% وزمن الاستجابة والأوزان."
      },
      {
        "symptom": "فشل فحص موافقة المصرف.",
        "fix": "ابحث بمرجع PA-… نفسه وتحقّق من Paid ومبلغ مسوّى 125.0000."
      },
      {
        "symptom": "فشل فحص الحسم بعد ظهور النجاح.",
        "fix": "راجع حالة المحاولة وارتباط القيد واتزانه وأسطره الخمسة وسجّل الاختلاف."
      },
      {
        "symptom": "فشل فحص الإعادة رغم استجابة 200.",
        "fix": "طابق attemptId وreference وCONFIRM_KEY مع الطلب الأصلي وتحقّق من عدم تكرار القيد."
      },
      {
        "symptom": "تعطّل أمر الطرفية أو ظهرت مشكلة اقتباس.",
        "fix": "راجع المتغيّرات والاقتباس وعنوان الدفع. اقرأ الحالة قبل أي إعادة وتجنّب بدء محاولة مكرّرة."
      }
    ],
    "engineeringReference": {
      "title": "التحقّق بعد الاستعادة",
      "lines": [
        "يجب أن تكون `attemptGroup.successCount` مساوية لواحد. تُقرأ الحالة من سجل المحاولة ويُقارن `ledgerEntryId` بقيد اليومية الوحيد."
      ]
    },
  },
  "act09-s03": {
    markdown: act09_s03,
    "checks": {
      "area-a11-operator-cases": {
        "label": "سلامة قائمة حالات المشغّل",
        "description": "يقرأ ملخّص الحالات وقائمتها من الإدارة.",
        "expected": "تستجيب واجهتا الملخّص والقائمة دون أخطاء."
      }
    },
    "confirmations": {
      "queue-and-bulk": "راجعت مؤشرات القائمة ومرشّحاتها والنوافذ الجماعية دون تعديل الحالات الفعلية.",
      "detail-and-timeline": "راجعت مسار حالة ومقترح حلّها وسجلّها الزمني.",
      "inquiries-page": "راجعت سلامة جدول الاستعلامات وقوائم الإجراءات."
    },
    "shortcuts": {
      "dl-cli-seed-case-showcase": {
        "label": "استكمال تصنيف الحالات وبيانات العرض",
        "note": "استخدم بيانات العرض المصرّح بها عند الحاجة إلى أمثلة للمراجعة."
      }
    },
    "behindTheScenes": [
      "تميّز الخدمة نوع الحالة عن حالتها التشغيلية وتحتفظ بكل قرار في التسلسل الزمني."
    ],
    "failureHints": [
      {
        "symptom": "القائمة التجريبية فارغة.",
        "fix": "اطلب أمثلة تدريب معتمدة أو تجهيز بيانات العرض ثم أعد القراءة."
      },
      {
        "symptom": "ستُتخطّى بعض الصفوف عند الاستعلام الجماعي.",
        "fix": "راجع أهلية كل محاولة. تفصل نتيجة الإجراء بين المجدول والمتخطّى."
      }
    ],
    "engineeringReference": {
      "title": "سجلّ الحالة",
      "lines": [
        "تعرض `/operator-cases/inquiries` سجلّ الاستعلامات المستقل عن مراحل قرار الحلّ."
      ]
    },
  },
  "act09-s04": {
    markdown: act09_s04,
    "checks": {
      "area-a01-jobs-outbox": {
        "label": "سلامة مراقبة المهام وصندوق الصادر",
        "description": "يقرأ ملخّص المتابعة من الإدارة.",
        "expected": "يستجيب الملخّص برمز HTTP 200."
      }
    },
    "confirmations": {
      "workers-enabled": "راجعت تفعيل مهام الانتهاء الثلاث وDeadlineWorker.",
      "edge-cases-traced": "تتبّعت حالتي النجاح المتأخّر واختلاف المبلغ وراجعت إعداد الموافقة المؤجّلة."
    },
    "behindTheScenes": [
      "يفصل النظام انتهاء نافذة العميل عن حسم النتيجة المصرفية. يحمي الحساب المعلّق الرصيد من الترحيل المزدوج."
    ],
    "failureHints": [
      {
        "symptom": "تظهر المهمة بحالة Paused.",
        "fix": "راجع موعد العودة المسجّل مع المشغّل ولا تغيّر إعدادات مهمة مالية في هذا التمرين."
      }
    ],
    "engineeringReference": {
      "title": "حدود انتهاء المهلة",
      "lines": [
        "يتولّى `PollWorker` الاستعلام الآمن عن المحاولات غير المحسومة. يعلن انتهاء الرابط حدث `link.expired`."
      ]
    },
  },
  "act07-s09": {
    markdown: act07_s09,
    "checks": {
      "area-a12-fake-rails": {
        "label": "جاهزية المصرف التجريبي بعد التعافي",
        "description": "يفحص بيئة Fake Rails واستعداده للطلبات.",
        "expected": "يُبلغ المصرف عن SANDBOX وready=true."
      }
    },
    "confirmations": {
      "fault-restored": "جرّبت عطل HTTP 500 على «ادفعلي» ورأيت الرفض ثم أعدت الإعداد السليم.",
      "webhook-replayed": "أعدت إشعاراً صحيحاً دون تكرار القيد وتحقّقت من رفض التوقيع غير الصالح.",
      "lypay-async": "نفّذت دفعة LYPay غير متزامنة وتحقّقت من التسوية عبر موافقة المصرف وإشعاره."
    },
    "shortcuts": {
      "dl-pg-reset-webhooks-notifs": {
        "label": "مسح تسليمات الويب وصندوق الإشعارات ضمن النطاق",
        "note": "للتنظيف التجريبي بعد توثيق النتائج فقط."
      }
    },
    "behindTheScenes": [
      "يختلف توقيع الإشعار عن مفتاح منع تكراره. يُفحص مصدر الإشعار وتُمنع مضاعفة القيد عند تكرار الحدث."
    ],
    "failureHints": [
      {
        "symptom": "استمر الخطأ 500.",
        "fix": "راجع الإعداد السليم للشبكة وأوزان الأعطال المحفوظة قبل بدء دفعة أخرى."
      },
      {
        "symptom": "غاب الإشعار المعاد عن الإدارة.",
        "fix": "راجع حالة التسليم والوجهة والمرشّحات والبيئة التجريبية وسجل المحاولة."
      }
    ],
    "engineeringReference": {
      "title": "تسليم المحاكي",
      "lines": [
        "تمنع `Policy::none()` التحويلات ويُثبّت `SocketAddr` لاتصال الإرسال."
      ]
    },
  },
  "act02-s04": {
    markdown: act02_s04,
    "checks": {
      "area-a01-jobs-outbox": {
        "label": "سلامة ملخّص المهام وصندوق الصادر",
        "description": "يقرأ مؤشرات التشغيل من الإدارة.",
        "expected": "يعيد الملخّص HTTP 200."
      }
    },
    "confirmations": {
      "kpis-and-outboxes": "راجعت المؤشرات وتحقّقت من المعالجة التلقائية لصندوقَي المعاملات والتدقيق المخصّصين للقراءة.",
      "retry-guards": "راجعت المهام والإشعارات واشتراط السبب وبنود الإعادة الأربعة."
    },
    "shortcuts": {
      "dl-pg-reset-jobs-inquiries": {
        "label": "تنظيف المهام وجداول الاستعلام ضمن النطاق",
        "note": "يمسح مهام الخلفية وجداول الاستعلام التجريبية المحدّدة."
      }
    },
    "behindTheScenes": [
      "تُفصل أحداث المجال عن شحن التدقيق وتسليم البريد والرسائل النصية. لكل مجرى سياسة إعادة مستقلة."
    ],
    "failureHints": [
      {
        "symptom": "غاب زر إعادة الجدولة أو المحاولة.",
        "fix": "راجع الصلاحية وحالة FAILED. لا تُعرض الإعادة للإشعارات المسلّمة أو الممنوعة."
      }
    ],
    "engineeringReference": {
      "title": "ترحيل الأحداث",
      "lines": [
        "يحدّث `AttemptReadModelProjector` نموذج قراءة المحاولات ضمن معالجة صندوق المعاملات."
      ]
    },
  },
  "act16-s03": {
    markdown: act16_s03,
    "checks": {
      "area-a01-jobs-outbox": {
        "label": "قراءة سلامة العمليات والعمال",
        "description": "يفحص واجهتَي المهام وصندوق الصادر ومتابعة العمال.",
        "expected": "تستجيب واجهات المتابعة برمز HTTP 200."
      }
    },
    "confirmations": {
      "ops-health-read": "راجعت مؤشرات العمليات والعمال التسعة والعشرين.",
      "money-critical-guard": "فتحت إعدادات مهمة مالية وتحقّقت من خيار الاعتماد المستقل وموعد الإيقاف بالتوقيت العالمي."
    },
    "behindTheScenes": [
      "يقرأ كل عامل إعداداته أثناء التشغيل ويحدّد موعد الإيقاف المؤقت الحدّ الزمني لتوقّفه."
    ],
    "failureHints": [
      {
        "symptom": "غاب Configure.",
        "fix": "راجع صلاحيات إدارة التشغيل في الجلسة الحالية مع المسؤول."
      },
      {
        "symptom": "أعاد إيقاف مهمة مالية 409.",
        "fix": "يتطلّب التعديل طلب اعتماد مستقل. ألغِ التجربة الفعلية واستخدم عاملاً تجريبياً غير مالي."
      }
    ],
    "engineeringReference": {
      "title": "حوكمة التشغيل",
      "lines": [
        "تعني `202` إنشاء طلب للمراجعة. تحقّق من تنفيذ القرار وحالة العامل قبل اعتبار الإعداد نافذاً."
      ]
    },
  },
  "act10-s01": {
    markdown: act10_s01,
    "checks": {
      "area-a17-portals": {
        "label": "جاهزية البوابات عند مراجعة التسعير",
        "description": "يفحص الوصول إلى البوابات دون إصدار قاعدة.",
        "expected": "تستجيب البوابات الأربع برمز HTTP 200."
      }
    },
    "confirmations": {
      "commission-cards": "راجعت ملفات العمولة والفروق ونوافذ الإنشاء والإنهاء دون تعديل فعلي.",
      "velocity-cards": "راجعت قواعد التواتر وتحقّقت من مرور التعطيل باعتماد مستقل."
    },
    "behindTheScenes": [
      "يُختار الملف الأكثر تحديداً ضمن الملفات النشطة. تُحفظ التصحيحات في إصدارات جديدة."
    ],
    "failureHints": [
      {
        "symptom": "غابت أزرار الإنشاء أو الإنهاء.",
        "fix": "راجع صلاحيات إدارة التسعير وحالة الملف مع المسؤول."
      },
      {
        "symptom": "أعاد طلب الإنهاء 409.",
        "fix": "تحقّق من الحالة الراهنة ووجود طلب معلّق قبل أي إعادة."
      }
    ],
    "engineeringReference": {
      "title": "طلبات دورة الحياة",
      "lines": [
        "يُسجّل إنهاء ملف العمولة ضمن `COMMISSION_PROFILE` وتعطيل قاعدة التواتر ضمن `VELOCITY_RULE`."
      ]
    },
  },
  "act10-s02": {
    markdown: act10_s02,
    "checks": {
      "v3-admin-dashboard": {
        "label": "اتزان الدفتر الفعلي",
        "description": "يقارن جانبي القيد المزدوج على مستوى الدفتر.",
        "expected": "تظهر ok=true وفرق 0.0000."
      },
      "area-a06-journal-entry": {
        "label": "قراءة قيود اليومية",
        "description": "يتحقّق من استجابة واجهة القيود واتزانها.",
        "expected": "HTTP 200 وقيود متزنة."
      }
    },
    "confirmations": {
      "journal-health": "رأيت صفراً للقيود غير المتزنة وحالة Passed.",
      "t-account-drawer": "فتحت حساباً بطرفيه وطابقت المدين والدائن وانتقلت إلى حساب الأستاذ."
    },
    "behindTheScenes": [
      "تحفظ اليومية تاريخ العمليات بالإضافة فقط. تسجّل التصحيحات بقيود مستقلة قابلة للتتبّع."
    ],
    "failureHints": [
      {
        "symptom": "غابت دفعة التدريب عن اليومية العادية.",
        "fix": "افتح يومية الواجهة التجريبية وابحث بالمرجع الكامل في البيئة الصحيحة."
      }
    ],
    "engineeringReference": {
      "title": "التحقّق من الثبات",
      "lines": [
        "تمنع ضوابط قاعدة البيانات تعديل القيود وأسطرها حتى إذا أُرسل الطلب من خارج الشاشة."
      ]
    },
  },
  "act10-s03": {
    markdown: act10_s03,
    "checks": {
      "v3-admin-dashboard": {
        "label": "اتزان دفتر الأستاذ الفعلي",
        "description": "يفحص تساوي الطرفين بعد مراجعة الأجزاء.",
        "expected": "تظهر ok=true والفرق 0.0000."
      }
    },
    "confirmations": {
      "invariant-balanced": "راجعت الفرق الصفري وتفاصيل الخزينة والدفتر.",
      "shards-inspected": "فحصت الأجزاء والأسطر وألغيت تغيير العدد وتجميع نقاط التحقّق.",
      "workers-and-runner": "راجعت العمال الخمسة وأمر المعاينة وحالة اختبار إصلاح الأجزاء."
    },
    "behindTheScenes": [
      "تسمح نقاط التحقّق المتزايدة بمقارنة الأجزاء بالترحيلات دون تعديل أسطر اليومية."
    ],
    "failureHints": [
      {
        "symptom": "غاب زر الإصلاح.",
        "fix": "يظهر عند وجود جزء غير سليم فقط. لا تغيّر رصيداً سليماً لإظهاره."
      },
      {
        "symptom": "فشل الفحص المسبق للاختبار.",
        "fix": "تحقّق من توفّر حزمة الاختبار والمتطلّبات مع المشغّل وسجّل السبب."
      }
    ],
    "engineeringReference": {
      "title": "أدلة الصيانة",
      "lines": [
        "يسجّل التوسّع التجريبي `GL_ACCOUNT_SHARDS_SCALE_PROPOSED`. تتطلّب حالات `LEDGER_SHARD` ذات الأولوية P1 متابعة خلال أربع ساعات."
      ]
    },
  },
  "act10-s04": {
    markdown: act10_s04,
    "checks": {
      "v3-admin-dashboard": {
        "label": "مؤشرات الإدارة واتزان الدفتر",
        "description": "يفحص ملخّص البيئة الفعلية وفرق القيد المزدوج.",
        "expected": "تستجيب المؤشرات دون أخطاء ويبلغ الفرق 0.0000."
      }
    },
    "confirmations": {
      "liquidity-checked": "فحصت تغطية الخزينة والسحوبات والحجوزات والمقاصّة وأعمار التسويات وسقوف المسارات.",
      "profitability-checked": "بدّلت الفترات الأربع وقارنت ربحية كل فترة بالمركز الحالي."
    },
    "behindTheScenes": [
      "يزداد رصيد الخزينة والمقاصّة في الجانب المدين، بينما تمثّل أرصدة محافظ التجار التزامات دائنة."
    ],
    "failureHints": [
      {
        "symptom": "أرباح اليوم صفر.",
        "fix": "راجع وجود محاولات ناجحة وتعديلات منفّذة اليوم وقارن بفترة أطول."
      },
      {
        "symptom": "ظهر تحذير أحمر بأن التغطية أقل من 1.",
        "fix": "طابق الخزينة والمقاصّة وأبلغ المالية قبل اتخاذ أي قرار صرف."
      }
    ],
    "engineeringReference": {
      "title": "أساس الحساب",
      "lines": [
        "تأتي الأرصدة من `TREASURY` و`GATEWAY_CLEARING` و`MERCHANT_WALLET`. استخدم الفترة نفسها عند مقارنة مخططات الربحية."
      ]
    },
  },
  "act10-s05": {
    markdown: act10_s05,
    "checks": {
      "area-a17-portals": {
        "label": "إتاحة البوابات أثناء مراجعة المطابقة",
        "description": "يفحص الوصول إلى البوابات الأربع.",
        "expected": "تعيد جميع البوابات HTTP 200."
      }
    },
    "confirmations": {
      "recon-tabs": "راجعت الجولات والمصادر والرفع والمعاينة.",
      "recon-workers": "تحقّقت من تفعيل عامل الجدولة بمهلة 120 دقيقة وعامل تدقيق الاتساق."
    },
    "behindTheScenes": [
      "تربط المطابقة كل فرق بحالة مشغّل قابلة للتدقيق وتفصل مراقبة المواعيد عن فحص اتساق استخدام الرابط."
    ],
    "failureHints": [
      {
        "symptom": "جدول الجولات فارغ على خادم جديد.",
        "fix": "اطلب كشف تدريب معتمداً وجولة مكتملة أو استخدم بيانات البيئة التجريبية."
      },
      {
        "symptom": "غاب زر الحلّ عن تفاصيل الجولة.",
        "fix": "افتح حالة المشغّل المرتبطة بالسطر لمراجعة الفرق."
      }
    ],
    "engineeringReference": {
      "title": "جدولة الكشوف",
      "lines": [
        "يقرأ العامل `statement_sources.schedule_cron` محلياً. يعمل التدقيق الافتراضي مع `repair = false`."
      ]
    },
  },
  "act16-s06": {
    markdown: act16_s06,
    "checks": {
      "area-a17-portals": {
        "label": "استجابة البوابات أثناء فحص الصيغ",
        "description": "يفحص الوصول إلى البوابات بعد المعاينة.",
        "expected": "HTTP 200 للبوابات الأربع."
      }
    },
    "confirmations": {
      "formats-dropdown": "وجدت CSV وJSON وMT940 وCAMT053 فقط في قائمة الصيغ.",
      "preview-and-xlsx": "عاينت المثالين وسجّلت حدود استيراد XLSX_PARSER_UNAVAILABLE."
    },
    "behindTheScenes": [
      "تفصل شاشة المعاينة بين اكتشاف الصيغة محلياً ورفع الكشف للمطابقة على الخادم."
    ],
    "failureHints": [
      {
        "symptom": "أعاد رفع ملف Excel الخطأ 400.",
        "fix": "استخدم صيغة استيراد مدعومة. يحتاج استيراد XLSX إلى محلّل مسجّل."
      }
    ],
    "engineeringReference": {
      "title": "محلّلات الكشوف",
      "lines": [
        "تطبّق حزمة `pg-domain-recon` قواعد استخراج المبالغ والمراجع والتحقّق منها."
      ]
    },
  },
  "act07-s10": {
    markdown: act07_s10,
    "checks": {
      "area-a12-fake-rails": {
        "label": "جاهزية المصرف بعد التسوية",
        "description": "يفحص بيئة المصرف المحاكى وحالته.",
        "expected": "يعرض Fake Rails القيمتين SANDBOX وready=true."
      }
    },
    "confirmations": {
      "refund-5": "رددت 5.000 من 25.000 وبقي 20.000 دينار متاحاً.",
      "over-refund-refused": "تحقّقت من رفض ردّ 25.000 الإضافية دون قيد جديد.",
      "clearing-done": "ولّدت كشف المقاصّة وسوّيت المجمّع التجريبي."
    },
    "shortcuts": {
      "dl-fr-generate-statement": {
        "label": "توليد كشف مقاصّة Fake Rails",
        "note": "يُنشئ كشفاً للبوابة والفترة المحدّدتين في التدريب."
      },
      "dl-fr-settle-clearing": {
        "label": "تسوية دفعة مقاصّة Fake Rails",
        "note": "ينقل المعلّق إلى المسوّى في مجمّع الاختبار المحدّد."
      }
    },
    "behindTheScenes": [
      "يُفحص المتبقّي قبل الترحيل في المعاملة نفسها، لذلك لا ينشئ طلب الردّ الزائد قيداً جزئياً."
    ],
    "failureHints": [
      {
        "symptom": "زر الاسترداد معطّل.",
        "fix": "راجع نجاح التسوية وحالة الحجز والمبلغ القابل للردّ."
      },
      {
        "symptom": "رصيد المقاصّة المعلّق صفر.",
        "fix": "طابق البوابة والفترة وحالة التسوية السابقة قبل محاولة تسوية المجمّع."
      }
    ],
    "engineeringReference": {
      "title": "ضوابط الردّ",
      "lines": [
        "قارن `Refundable` بالقيود والتعديلات بعد كل طلب. لا يثبت فحص جاهزية المصرف وحده عدم تكرار القيد."
      ]
    },
  },
  "act16-s02": {
    markdown: act16_s02,
    "checks": {
      "area-a14-platform-settings": {
        "label": "إتاحة إعدادات المنصة",
        "description": "يتحقّق من استجابة واجهة الإعدادات بعد المعاينة.",
        "expected": "تعيد الواجهة HTTP 200."
      }
    },
    "confirmations": {
      "flags-evaluated": "قيّمت الميزات وراجعت النسبة والبيئات وقوائم السماح والمنع ونوافذ التوقيت العالمي.",
      "retry-and-calendar": "راجعت سياسات الإعادة ونافذة استثناءات تقويم العمل الليبي."
    },
    "behindTheScenes": [
      "تزيد تعديلات الميزات رقم الإصدار وتُسجّل في التدقيق. تُطبّق سياسة الإعادة أثناء التشغيل دون إعادة تشغيل النواة."
    ],
    "failureHints": [
      {
        "symptom": "غابت أزرار التهيئة أو التحرير أو إضافة العطلة.",
        "fix": "تحقّق من صلاحيات إدارة الإعدادات لدى المسؤول واكتفِ بالقراءة عند غيابها."
      }
    ],
    "engineeringReference": {
      "title": "تدقيق السياسات",
      "lines": [
        "تدعم الواجهة البرمجية طلب اعتماد FEATURE_FLAG اختيارياً ويُسجّل تحديث سياسة الإعادة في RETRY_POLICY_UPDATED."
      ]
    },
  },
  "act11-s01": {
    markdown: act11_s01,
    "checks": {
      "area-a07-cashouts": {
        "label": "جاهزية واجهات السحب",
        "description": "يفحص استجابة واجهات طلبات السحب.",
        "expected": "تعيد الواجهات HTTP 200."
      }
    },
    "confirmations": {
      "statements-exported": "راجعت رصيدي الافتتاح والإقفال وطابقت تصدير Excel.",
      "cashout-validated": "اختبرت رفض المبلغ غير الصالح وراجعت توثيق الوجهة ومنع تكرار الخصم."
    },
    "behindTheScenes": [
      "يبقى مفتاح منع التكرار مرتبطاً بطلب النافذة نفسه ويُفحص الحساب المصرفي عند التقديم."
    ],
    "failureHints": [
      {
        "symptom": "غاب زر طلب السحب.",
        "fix": "تحقّق من صلاحية السحب ونشاط المحفظة ونطاق الحساب."
      },
      {
        "symptom": "رُفضت الوجهة برمز 403.",
        "fix": "راجع وجود حساب صرف موثّق ومطابقة بياناته مع المراجع المخوّل. لا تستبدله بحساب غير معتمد."
      }
    ],
    "engineeringReference": {
      "title": "طلب السحب",
      "lines": [
        "ينفّذ `POST /internal/merchant/cashouts` مطابقة الوجهة ويفحص مبلغ الطلب ومفتاح `idempotencyKey`."
      ]
    },
  },
  "act11-s02": {
    markdown: act11_s02,
    "checks": {
      "area-a07-cashouts": {
        "label": "قراءة قائمة السحوبات الإدارية",
        "description": "يقرأ قائمة طلبات السحب من الإدارة.",
        "expected": "تستجيب القائمة برمز HTTP 200."
      }
    },
    "confirmations": {
      "cashout-queue-read": "راجعت سلامة القائمة وتبويبات المفتوح والسجل والجميع وتفاصيل طلب.",
      "finance-decision-read": "راجعت البنود الأربعة وخيارَي القبول والرفض واحتساب ساعات العمل الليبية."
    },
    "behindTheScenes": [
      "يختلف عمر أقدم طلب في القائمة عن عدّاد مهلة الخدمة الذي يستبعد ساعات العطلات."
    ],
    "failureHints": [
      {
        "symptom": "غاب زر المعالجة أو تعطّل.",
        "fix": "تأكّد من حالة PENDING وصلاحية cashout:review."
      },
      {
        "symptom": "ظهر 409 CASHOUT_AML_HOLD.",
        "fix": "توقّف وأحِل الحالة إلى الجهة المخوّلة دون كشف تفاصيل الامتثال أو محاولة تجاوز الحجز."
      }
    ],
    "engineeringReference": {
      "title": "تنفيذ القرار",
      "lines": [
        "يستقبل `POST /internal/admin/cashouts/:id/process` قرار المالية ويرفض أيضاً WALLET_NOT_ACTIVE وMERCHANT_NOT_ACTIVE."
      ]
    },
  },
  "act11-s03": {
    markdown: act11_s03,
    "checks": {
      "area-a07-cashouts": {
        "label": "قراءة قوائم المالية",
        "description": "يفحص استجابة واجهات قوائم المالية والسحوبات.",
        "expected": "تعيد الواجهات HTTP 200."
      }
    },
    "confirmations": {
      "adjustments-modal": "راجعت الأنواع الستة وعكس العمولة وقائمة الاقتراح ونافذة عكس تعديل منفّذ.",
      "refund-inquiry-safe": "تحقّقت من استقلال اعتماد التعديلات وسجّلت سلوك معاينة REFUND_INQUIRY."
    },
    "behindTheScenes": [
      "يضيف العكس مسودة تعويضية منفصلة ويحافظ على أثر القرار والقيد الأصليين."
    ],
    "failureHints": [
      {
        "symptom": "لا أستطيع اعتماد مسودتي.",
        "fix": "يتطلّب الطلب مراجعاً مالياً مستقلاً عن منشئ المسودة."
      }
    ],
    "engineeringReference": {
      "title": "أثر الاستعلام",
      "lines": [
        "يبين سجل `REFUND_INQUIRY_DRY_RUN` ما كان سيفعله العامل. راجع قرار المالية قبل اعتبار المبلغ مرحّلاً."
      ]
    },
  },
  "act11-s04": {
    markdown: act11_s04,
    "checks": {
      "area-a17-portals": {
        "label": "إتاحة البوابات لمراجعة النزاع",
        "description": "يفحص استجابة البوابات بعد معاينة الأدلّة.",
        "expected": "تعيد البوابات الأربع HTTP 200."
      }
    },
    "confirmations": {
      "merchant-disputes": "راجعت نزاعات التاجر ونافذة الرد ورفع الأدلة المشفّرة.",
      "admin-disputes": "راجعت مؤشرات الإدارة ومرفقات الخزنة وقائمة تقديم الأدلة والفرق بين الحكم الفعلي والمحاكاة."
    },
    "behindTheScenes": [
      "تختلف سلامة المرفق عن قبول حزمة الأدلة وعن نتيجة الحكم النهائية."
    ],
    "failureHints": [
      {
        "symptom": "تعطّل تقديم الأدلة.",
        "fix": "راجع صلاحية المراجع وحالة النزاع وموعد الرد ووجود تقديم سابق."
      },
      {
        "symptom": "رُفض رفع الدليل.",
        "fix": "راجع حجم الملف ونوعه وحالة الفحص دون تجاوز ضوابط الخزنة."
      }
    ],
    "engineeringReference": {
      "title": "النتيجة المحاسبية",
      "lines": [
        "اربط النزاع بالمحاولة والتعديل وقيد `DISPUTE_OUTCOME` للتحقّق من أثر الحكم."
      ]
    },
  },
  "act02-s01": {
    markdown: act02_s01,
    "checks": {
      "area-a14-platform-settings": {
        "label": "قراءة إعدادات المنصة ذات الإصدارات",
        "description": "يتحقّق من استجابة واجهة الإعدادات وصلاحية مفاتيحها.",
        "expected": "HTTP 200 مع مفاتيح صالحة مرتبطة بإصدارات."
      }
    },
    "confirmations": {
      "catalog-and-masking": "راجعت المحرّر وفروق الإصدارات وتحقّقت من حجب الأسرار.",
      "backup-and-preview": "صدّرت الملخّص والنسخة وعاينت الاستعادة ثم ألغيتها دون تطبيق فعلي.",
      "cleanup-exports": "حذفت ملفّي JSON وExcel المؤقتين من جهازي."
    },
    "behindTheScenes": [
      "تفرّق المعاينة بين المفتاح الغائب عن النسخة والقيمة غير الصالحة. لا تغيّر المرحلة الأولى الإعدادات."
    ],
    "failureHints": [
      {
        "symptom": "غاب زر الإنشاء أو الحفظ.",
        "fix": "راجع صلاحيات إدارة الإعدادات وحالة المفتاح."
      },
      {
        "symptom": "بقي تطبيق الاستعادة معطّلاً.",
        "fix": "راجع المدخلات غير الصالحة والسبب والقائمة والإقرار دون تطبيق على البيئة الفعلية."
      },
      {
        "symptom": "ظهر سرّ بنص واضح.",
        "fix": "توقّف ولا تنسخه أو تلتقط صورة له. أبلغ مسؤول الأمن باسم المفتاح والموضع فقط."
      }
    ],
    "engineeringReference": {
      "title": "استعادة الإعدادات",
      "lines": [
        "تقابل شارات المعاينة الحالات ADDED وCHANGED وUNCHANGED وINVALID وMISSING_IN_BACKUP. يُحفظ تاريخ النسخ دون استبدال الصفوف السابقة."
      ]
    },
  },
  "act02-s03": {
    markdown: act02_s03,
    "checks": {
      "area-a14-platform-settings": {
        "label": "قراءة إعدادات مساعدة الدفع",
        "description": "يفحص استجابة واجهة الإعدادات بعد المقارنة.",
        "expected": "تعيد الواجهة HTTP 200."
      }
    },
    "confirmations": {
      "preview-matched": "طابقت جهات الدعم والأسئلة العربية والإنجليزية بالمعاينة.",
      "validation-discard": "راجعت التحقّق من الهاتف وبنود الحفظ وألغيت التعديلات المؤقتة.",
      "checkout-drawer": "فتحت مساعدة الدفع التجريبية وطابقت وسائل الاتصال والأسئلة."
    },
    "behindTheScenes": [
      "تعرض المعاينة القيم الجاري تحريرها بينما تقرأ شاشة العميل آخر إصدار محفوظ ونافذ."
    ],
    "failureHints": [
      {
        "symptom": "بقي الحفظ معطّلاً.",
        "fix": "راجع الحقول الأربعة لكل سؤال وصيغة الهاتف والقائمة الظاهرة."
      },
      {
        "symptom": "اختفى «اتصل بنا».",
        "fix": "راجع تفعيل الدعم وإظهار قنوات المنصة والتاجر في الإصدار الحالي دون تغيير الخادم المشترك."
      }
    ],
    "engineeringReference": {
      "title": "محتوى المساعدة",
      "lines": [
        "يربط الإعداد `checkout.support_config` قنوات الدعم وساعات العمل والأسئلة المترجمة بصفحة الدفع."
      ]
    },
  },
  "act16-s01": {
    markdown: act16_s01,
    "checks": {
      "area-a14-platform-settings": {
        "label": "قراءة سجل الإعدادات",
        "description": "يتحقّق من إتاحة واجهة الإعدادات.",
        "expected": "تستجيب الواجهة برمز HTTP 200."
      }
    },
    "confirmations": {
      "precedence-checked": "قارنت معاينة المنصة بنطاق أضيق وتحقّقت من ثبات أولوية التوريث.",
      "governance-checked": "تأكّدت من إلزامية الاعتماد ونوافذ UTC وخيار الرجوع في السجل."
    },
    "behindTheScenes": [
      "تُحسم أولوية النطاق قبل المقارنة بين إصدارات النطاق نفسه."
    ],
    "failureHints": [
      {
        "symptom": "غاب تبويب الإعدادات الديناميكية.",
        "fix": "راجع صفحة إعدادات المنصة والصلاحيات المتاحة في الجلسة."
      },
      {
        "symptom": "رُفض JSON مخصّص.",
        "fix": "طابق أنواع الحقول والأسماء والقيم المسموح بها مع مخطّط المفتاح."
      }
    ],
    "engineeringReference": {
      "title": "حوكمة التخصيص",
      "lines": [
        "يرتبط طلب `CONFIG_DEFINITION_OVERRIDE` بالمفتاح والنطاق ونافذة النفاذ المحدّدة."
      ]
    },
  },
  "act12-s02": {
    markdown: act12_s02,
    "checks": {
      "area-a08-approvals": {
        "label": "سلامة قائمة الاعتمادات",
        "description": "يتحقّق من الملخّص وقائمة الطلبات.",
        "expected": "يعيد الملخّص والقائمة HTTP 200."
      }
    },
    "confirmations": {
      "queue-and-filters": "راجعت المؤشرات والتبويبات الثلاثة ومرشّحَي المجال والموضوع.",
      "diff-and-guards": "طابقت الفروق المقروءة بالبيانات التقنية وتحقّقت من غياب اعتماد جماعي."
    },
    "behindTheScenes": [
      "يفصل محرك الحوكمة أهلية مراجعة المجال عن صلاحية قراءة الطلب. لا يصبح القرار منفّذاً قبل نجاح تغيير السجل المستهدف."
    ],
    "failureHints": [
      {
        "symptom": "غابت طلبات AML_CASE.",
        "fix": "تقتصر هذه الطلبات على المخوّلين بالاطّلاع السرّي. لا تستنتج عدم وجود حالات من غيابها."
      },
      {
        "symptom": "تعطّل اعتماد طلبي.",
        "fix": "يجب أن يراجع الطلب شخص آخر مخوّل بالمجال."
      }
    ],
    "engineeringReference": {
      "title": "الأثر المالي",
      "lines": [
        "تجري كتابة القيد عند الحاجة مع التعديل والتدقيق وحالة التنفيذ في المعاملة نفسها."
      ]
    },
  },
  "act12-s03": {
    markdown: act12_s03,
    "checks": {
      "area-a08-approvals": {
        "label": "إتاحة الاعتمادات بعد تمرين الطوارئ",
        "description": "يقرأ ملخّص الاعتمادات وقائمتها بعد العودة.",
        "expected": "تعيد الواجهتان HTTP 200."
      }
    },
    "confirmations": {
      "emergency-created": "علّقت متجر التدريب طارئاً ورأيت SUSPENDED فوراً.",
      "approval-verified": "وجدت طلب EMERGENCY_RATIFICATION معلّقاً في الاعتمادات التجريبية.",
      "autolift-verified": "راجعت ضابط الرفع بعد 48 ساعة ووثّقت طريقة التحقّق واستعدت المتجر ثم عدت للبيئة الفعلية."
    },
    "shortcuts": {
      "dl-pg-backdate-emergency-ratification": {
        "label": "تقديم موعد التصديق الطارئ التجريبي",
        "note": "يغيّر الموعد في التدريب فقط لاختبار تجاوز مهلة الرفع."
      }
    },
    "behindTheScenes": [
      "يقيس العامل مهلة الرفع من موعد التصديق نفسه. التأخّر دون قرار يختلف عن قرار الرفض الصريح."
    ],
    "failureHints": [
      {
        "symptom": "لم يُرفع التعليق مباشرة بعد تعديل الموعد.",
        "fix": "انتظر حتى خمس دقائق لدورة العامل ثم حدّث حالة الطلب والمتجر."
      },
      {
        "symptom": "لم يجد الفحص المسبق اعتماداً مطابقاً.",
        "fix": "تحقّق من البيئة ومعرّف الطلب وبقائه معلّقاً ومن نوع التصديق الطارئ."
      }
    ],
    "engineeringReference": {
      "title": "توقيت الطوارئ",
      "lines": [
        "يعيد `DeadlineWorker` تقييم `approval_requests.ratify_due_at` بعد تمديد الموعد أو تغييره في التدريب."
      ]
    },
  },
  "act12-s04": {
    markdown: act12_s04,
    "checks": {
      "area-a01-jobs-outbox": {
        "label": "جاهزية متابعة المهام وصندوق الصادر",
        "description": "يقرأ ملخّص صحة التشغيل المرتبط بمتابعة التدقيق.",
        "expected": "يستجيب الملخّص برمز HTTP 200."
      }
    },
    "confirmations": {
      "audit-readonly": "راجعت سجل التدقيق وفروق JSON دون أدوات تعديل أو حذف.",
      "retention-off": "تحقّقت من تعطيل RetentionWorker افتراضياً وتعذّر تفعيله من الإدارة.",
      "no-tamper-cases": "تحقّقت من غياب حالات العبث بسلسلة التدقيق أو مخالفة نطاق التقارير المفتوحة."
    },
    "behindTheScenes": [
      "يرحّل AuditShipperWorker أحداث audit_outbox كل 500 مللي ثانية إلى قاعدة التدقيق المنفصلة. يربط مشغّل الإدخال prev_hash وrow_hash تحت قفل استشاري. يفحص AuditChainAnchorWorker نقاط تثبيت يومية موقّعة بـ HMAC.",
      "تُجمّع سجلات HTTP في الذاكرة وتُرسل كل 250 مللي ثانية إلى قاعدة السجلات، ويُتجنّب تعطيل المدفوعات عند فشل الإرسال."
    ],
    "failureHints": [
      {
        "symptom": "لم يظهر RetentionWorker.",
        "fix": "غيابه متوقّع عند تعطيله في إعداد النشر. لا تغيّر الإعداد لهذا الاختبار."
      },
      {
        "symptom": "بقي التصدير معطّلاً.",
        "fix": "راجع البنود الثلاثة وصلاحية التصدير ونطاق الفترة."
      }
    ],
    "engineeringReference": {
      "title": "مسارات التخزين",
      "lines": [
        "يستخدم التدقيق `AUDIT_DATABASE_URL` ويستخدم `DedicatedPostgresLogSink` وجهة `LOG_DATABASE_URL`. لا تعرض قيم الاتصال ضمن الأدلة."
      ]
    },
  },
  "act13-s01": {
    markdown: act13_s01,
    dataLabGuidance: "البحث في مختبر البيانات اختياري. يحدّد موضع بيانات الاختبار السرية فقط، وعليك جمع أدلة التحقّق بنفسك.",
    "checks": {
      "v3-aml-screenings": {
        "label": "قراءة فحوص الامتثال دون عرض التفاصيل",
        "description": "يفحص الملخّص والصفحة الأولى عبر حساب مخوّل دون نقل معلومات الأشخاص.",
        "expected": "HTTP 200 للطلبين وأرقام للإجمالي وحجم اليوم والمطابقات المعلّقة وصف واحد على الأقل بنتيجة معروفة ومزوّد ووقت فحص."
      }
    },
    "confirmations": {
      "boundary": "قرأت تنبيه السرّية وأبقيت المعلومات الشخصية خارج الأدلة.",
      "queue": "قارنت كل نتيجة بأثرها الموثّق.",
      "refusal": "تأكّدت من رفض الموظف غير المخوّل برمز 403.",
      "tipping": "رأى التاجر حالة دفع محايدة بلا سبب الامتثال.",
      "mirror": "تأكّدت من غياب صفحات AML عن الواجهة التجريبية وعمل الصفحة الفعلية للمخوّلين."
    },
    "shortcuts": {
      "dl-find-kyb-aml-merchant": {
        "label": "تحديد أمثلة سرّية لحالات الامتثال والتجار",
        "note": "البحث اختياري لتحديد سجلات التدريب المخوّلة فحسب. لا يُستخدم محتواها دليلاً خارج شاشة الامتثال."
      }
    },
    "behindTheScenes": [
      "تفصل الخدمة بين حق رؤية النتيجة السرّية والحالة المسموح بعرضها للتاجر. قد يحتوي فحص واحد على عدة مطابقات."
    ],
    "failureHints": [
      {
        "symptom": "غاب المسار أو ظهر 403.",
        "fix": "تحقّق من البيئة والدور. الرفض متوقّع في جلسة اختبار المنع، وفي جلسة المراجعة اطلب التحقّق من الصلاحية."
      },
      {
        "symptom": "القائمة فارغة.",
        "fix": "أعد المرشّحات وتحقّق من وجود أمثلة مخوّلة دون نقل بياناتها خارج الإدارة."
      },
      {
        "symptom": "قائمة الفحص فارغة بعد البحث.",
        "fix": "امسح مرشّحات الإدارة واطلب من المشغّل بيانات اختبار معتمدة. لا تنسخ أي حالة إلى الاستوديو."
      },
      {
        "symptom": "تعذّر التصدير.",
        "fix": "راجع صلاحية التصدير والقائمة والمرشّحات دون تجاوز ضوابط السرّية."
      }
    ],
    "engineeringReference": {
      "title": "حدود الفحص",
      "lines": [
        "يتحقّق `v3-aml-screenings` من بنية الاستجابة والأعداد. لا تسجّل إلا النتيجة ولا تدرج تفاصيل المطابقات."
      ]
    },
  },
  "act13-s02": {
    markdown: act13_s02,
    "checks": {
      "area-a09-aml-queue": {
        "label": "قراءة قائمة الحالات السرّية",
        "description": "يتحقّق من استجابة القائمة مع فرض ضوابط السرّية.",
        "expected": "HTTP 200 للحساب المخوّل مع سريان قيود الوصول."
      }
    },
    "confirmations": {
      "cases-and-evidence": "راجعت الحالات والأدلة المشفّرة وخيارات القرار الأربعة دون إفشاء المعلومات.",
      "rules-governance": "تأكّدت من بقاء مسودة القاعدة غير نشطة حتى اعتماد مسؤول إبلاغ مستقل."
    },
    "behindTheScenes": [
      "يجمع التحقيق الفحص والقيد والأدلة والقرار في ملف سرّي. لا يكفي اقتراح الإفراج لنقل الأموال."
    ],
    "failureHints": [
      {
        "symptom": "رُفض الوصول برمز 403.",
        "fix": "راجع صلاحيات الامتثال المخوّلة والبيئة مع المسؤول دون استعارة جلسة."
      },
      {
        "symptom": "غاب اقتراح الحلّ.",
        "fix": "تحقّق من أهلية الدور وحالة الملف ووجود قرار معلّق."
      }
    ],
    "engineeringReference": {
      "title": "اعتماد القرار",
      "lines": [
        "يربط `AML_HOLD` الحجز بقيد مستقل وتحدّد نتيجة الاعتماد مسار الإفراج أو الإلغاء أو استمرار الحجز أو التصعيد."
      ]
    },
  },
  "act13-s03": {
    markdown: act13_s03,
    "checks": {
      "area-a10-aml-reports": {
        "label": "قراءة واجهة التقارير الرقابية",
        "description": "يفحص الوصول إلى خدمة تقارير الامتثال.",
        "expected": "تستجيب الواجهة برمز HTTP 200."
      }
    },
    "confirmations": {
      "schemas-7": "وجدت النماذج الأساسية السبعة بحالة PROVISIONAL.",
      "studio-simulate": "أجريت محاكاة وراجعت اشتراط اعتماد مستقل للترقية.",
      "provisional-gate": "وثّقت رفض REPORT_SCHEMA_NOT_CONFIRMED دون ترقية النماذج الأساسية."
    },
    "behindTheScenes": [
      "تتيح الحالة المؤقتة اختبار المخرجات. يشترط التقديم الرسمي تأكيد النموذج واعتماده."
    ],
    "failureHints": [
      {
        "symptom": "غاب Set default.",
        "fix": "لا يظهر الخيار إلا بعد انتقال النموذج إلى CONFIRMED."
      },
      {
        "symptom": "رُفض التقديم برمز 409.",
        "fix": "راجع حالة المخطّط والربط المعتمد مع الامتثال. لا تغيّر حالة النموذج الأساسي لتجاوز الفحص."
      }
    ],
    "engineeringReference": {
      "title": "حدود المحاكاة",
      "lines": [
        "لا تعدّل المحاكاة ربط التقرير الافتراضي ولا تُرسل بيانات إلى الجهة الرقابية."
      ]
    },
  },
  "act13-s04": {
    markdown: act13_s04,
    "checks": {
      "area-a10-aml-reports": {
        "label": "جاهزية واجهة تقارير الامتثال",
        "description": "يقرأ واجهة التقارير الرقابية.",
        "expected": "تستجيب الخدمة برمز HTTP 200."
      }
    },
    "confirmations": {
      "reports-lifecycle": "راجعت دورة التقرير ومخرجاته وبصمته وضوابط التقديم.",
      "adapters-masked": "راجعت حجب أسرار الموصّلات واعتماد التعديلات من مسؤول الإبلاغ.",
      "incidents-linked": "راجعت خطورة الحوادث وانتقالاتها وربطها بالتقرير الرقابي."
    },
    "behindTheScenes": [
      "يفصل النظام بين إنشاء المسودة واعتمادها وتقديمها وتسجيل قرار الجهة الخارجية."
    ],
    "failureHints": [
      {
        "symptom": "الموصّل معطّل أو مضبوط على التقديم اليدوي.",
        "fix": "راجع قناة الجهة المعتمدة وحالة التهيئة مع مسؤول الامتثال دون تشغيل الإرسال الخارجي."
      },
      {
        "symptom": "تعذّر إغلاق الحادث.",
        "fix": "راجع الانتقالات المتاحة واكتمال إجراءات الاستجابة ومراجعة ما بعد الحادث."
      }
    ],
    "engineeringReference": {
      "title": "التقديم الخارجي",
      "lines": [
        "تخضع قناة HTTPS للتسجيل والاعتماد المستقل. يبقى سجل الإرسالات منفصلاً عن بصمة محتوى التقرير."
      ]
    },
  },
  "act14-s01": {
    markdown: act14_s01,
    "checks": {
      "v3-report-catalog": {
        "label": "ظهور التقرير المنشور للقارئ",
        "description": "يطابق الرمز المنسوخ بالتقارير التي يُسمح للقارئ برؤيتها.",
        "expected": "يظهر الرمز المنشور نفسه بإصدار موجب ولغة افتراضية مدعومة."
      }
    },
    "confirmations": {
      "catalog-scope": "راجعت الإصدار والجمهور واللغة والمدخلات قبل التوليد.",
      "preview-row": "طابقت سجل المعاينة والمبلغ بالنتيجة المتوقّعة.",
      "xlsx-row": "قارنت الأوراق غير الفارغة بالمعاينة وحذفت المصنّف المحلي.",
      "print-layout": "راجعت فواصل الصفحات واتجاه النص في معاينة الطباعة."
    },
    "behindTheScenes": [
      "يستخدم التصدير والطباعة نتيجة التشغيل المولّدة. يتطلّب تغيير اللغة أو المدخلات توليد نتيجة جديدة."
    ],
    "failureHints": [
      {
        "symptom": "التقرير غير ظاهر.",
        "fix": "راجع الرمز والجمهور وصلاحيات القارئ وحالة النشر والترحيل."
      },
      {
        "symptom": "تعطّل زر التوليد.",
        "fix": "أكمل المدخلات المطلوبة والاختيارات التابعة وقائمة المراجعة."
      },
      {
        "symptom": "تعطّلت الطباعة وExcel.",
        "fix": "راجع وجود نتيجة مولّدة تتضمّن مجموعة بيانات غير فارغة."
      }
    ],
    "engineeringReference": {
      "title": "دليل المقارنة",
      "lines": [
        "يثبت `v3-report-catalog` ظهور الرمز في النطاق المسموح. راجع المبلغ والعملة بالمصدر المستقل قبل اعتماد المخرجات."
      ]
    },
  },
  "act14-s02": {
    markdown: act14_s02,
    "checks": {
      "area-a17-portals": {
        "label": "استجابة البوابات بعد مراجعة الاستوديو",
        "description": "يفحص الوصول إلى البوابات الأربع.",
        "expected": "تعيد جميعها HTTP 200."
      }
    },
    "confirmations": {
      "five-layers": "نفّذت التحقّق بخمس طبقات وتحقّقت من منع SQL المحظور في الثانية.",
      "override-and-aml": "راجعت ضوابط تعديل الصلاحيات والاستثناء السرّي والاعتماد المستقل وقائمة النشر.",
      "mock-preview": "ولّدت معاينة اصطناعية دون قاعدة بيانات بالإنجليزية والعربية."
    },
    "behindTheScenes": [
      "تعمل القراءة في معاملة REPEATABLE READ READ ONLY. تُفحص سلامة الاستعلام قبل السماح بحفظ المواصفة كنسخة موثّقة."
    ],
    "failureHints": [
      {
        "symptom": "رفضت الطبقة الثانية نموذجاً غير متاح للتقارير.",
        "fix": "ارجع إلى النماذج المصرّح بها في دليل التأليف الحالي واستعد المواصفة الصالحة."
      },
      {
        "symptom": "غاب زر تعديل الصلاحيات.",
        "fix": "يتطلّب صلاحية مسؤول الأمن. اطلب معاينة مخوّلة دون تغيير صلاحياتك."
      }
    ],
    "engineeringReference": {
      "title": "تتبّع التحقّق",
      "lines": [
        "تخصّ كل شارة طبقة مستقلة. لا تقوم المعاينة الاصطناعية مقام اعتماد الوصول إلى البيانات السرّية."
      ]
    },
  },
  "act14-s03": {
    markdown: act14_s03,
    "checks": {
      "area-a17-portals": {
        "label": "إتاحة البوابات أثناء مراجعة الترحيل",
        "description": "يتحقّق من استجابة البوابات بعد المعاينة.",
        "expected": "تعيد البوابات الأربع HTTP 200."
      }
    },
    "confirmations": {
      "chrome-preview": "عاينت رأساً أو تذييلاً موجوداً باللغتين.",
      "migration-queues": "راجعت مرشّحات تقارير الموظفين والتجار وقائمة ترحيل الرؤوس والتذييلات.",
      "merchant-oversight": "راجعت الإشراف على تقارير التجار وألغيت التعليق دون تغيير فعلي."
    },
    "behindTheScenes": [
      "قد يؤثّر تنسيق عام يحتاج إلى الترحيل في تقارير متعددة، لذلك يُراجع تنسيق الصفحة ومواصفة التقرير كلٌّ على حدة."
    ],
    "failureHints": [
      {
        "symptom": "القائمتان فارغتان.",
        "fix": "قد تكون جميع النسخ متوافقة. راجع المرشّحات والإصدار الحالي وسجّل النتيجة دون إنشاء عدم توافق."
      }
    ],
    "engineeringReference": {
      "title": "إصدارات التأليف",
      "lines": [
        "تُحفظ اللقطات المُصدرة كما هي ويُنشأ إصدار مستقل للمواصفة المرحّلة."
      ]
    },
  },
  "act14-s04": {
    markdown: act14_s04,
    "checks": {
      "area-a17-portals": {
        "label": "سلامة البوابات عند تشغيل تقارير التاجر",
        "description": "يفحص الوصول إلى البوابات بعد اختبار العزل.",
        "expected": "تعيد البوابات الأربع HTTP 200."
      }
    },
    "confirmations": {
      "merchant-run-lang": "شغّلت تقريراً وراجعت اختيار اللغة واقتصار النتيجة على تاجر واحد.",
      "merchant-studio-chrome": "راجعت الاستوديو والهوية وصفحتي الترحيل للتاجر.",
      "transcripts-verified": "شغّلت فاحص السجلات المرجعية أو راجعت حالته في صفحة الاعتماد."
    },
    "behindTheScenes": [
      "تقيّد هوية الجلسة نماذج التاجر وبياناته. تُقارن العقود المرجعية المحفوظة بصورة مستقلة عن معاينة الصفحات."
    ],
    "failureHints": [
      {
        "symptom": "لم تظهر نافذة اختيار اللغة.",
        "fix": "تأكّد من دعم التقرير أكثر من لغة ومن خيارات اللغة المحدّدة مسبقاً."
      },
      {
        "symptom": "غابت بيانات التجار الآخرين.",
        "fix": "هذا هو العزل المطلوب. ظهور بيانات تاجر آخر يستوجب التوقّف والإبلاغ دون نسخها."
      }
    ],
    "engineeringReference": {
      "title": "سجلات التقارير",
      "lines": [
        "تضمّ المجموعات الخمس تقرير الإدارة وتنسيقاته ومواصفتي التاجر مع الأصول وبدونها وتنسيقات التاجر."
      ]
    },
  },
  "act15-s01": {
    markdown: act15_s01,
    "checks": {
      "a13-backup-overview": {
        "label": "حالة النسخ",
        "description": "راجع الإعداد والاتصال والأرشفة.",
        "expected": "الخدمة مهيأة ومتاحة والأرشفة سليمة."
      },
      "a13-delta-status": {
        "label": "النسخ التفاضلي",
        "description": "طابق حالة التلخيص مع النتيجة.",
        "expected": "يظهر أي متطلّب مفقود صراحة."
      },
      "a13-restore-drill": {
        "label": "تجربة الاستعادة",
        "description": "قارن آخر تقرير بنتائج الاستعادة.",
        "expected": "يعكس التقرير نتيجة كل فحص بدقة."
      }
    },
    "confirmations": {
      "backups-kpis": "راجعت التأخر والخدمة والوجهات والجدول ونتائج الاستعادة.",
      "dialogs-and-wal": "فحصت النوافذ الثلاث وموافقة المراجع وسجّلت شرط التلخيص."
    },
    "behindTheScenes": [
      "تعطّل التجربة الأرشفة والاتصال بالخادم الأساسي وSSL في النسخة المعزولة وتوقّع التقرير باستخدام HMAC."
    ],
    "failureHints": [
      {
        "symptom": "فشل النسخ التفاضلي.",
        "fix": "راجع summarize_wal ووجود نسخة كاملة سابقة."
      },
      {
        "symptom": "تعطّل زرا النسخ والتجربة.",
        "fix": "تحقّق من اتصال خدمة النسخ."
      }
    ],
    "engineeringReference": {
      "title": "استعادة PostgreSQL",
      "lines": [
        "تتحقق خدمة backup-daemon-rs من توازن journal_lines وتطابق gl_account_shards وgl_shard_checkpoints."
      ]
    },
  },
  "act15-s02": {
    markdown: act15_s02,
    "checks": {
      "v3-stack-health": {
        "label": "سلامة الخدمات",
        "description": "افحص الخدمات وأرشفة WAL.",
        "expected": "تنجح فحوص الخدمات والأرشفة."
      }
    },
    "confirmations": {
      "walfetch-contract": "تحقّقت من الجلب الذري ورفض الأسماء والوجهات غير الآمنة وميّزت السجل المشفّر.",
      "state-and-db": "راجعت الحزم والفحوص الثمانية والمعاينة الافتراضية للتبديل والتحويل."
    },
    "behindTheScenes": [
      "تجري التجربة داخل مجلد مستقل لحماية حالة مضيف التحكم."
    ],
    "failureHints": [
      {
        "symptom": "تطلب التجربة عبارة مرور.",
        "fix": "وفّر DEPLOY_STATE_BACKUP_PASSPHRASE عبر إعداد آمن دون عرض قيمتها."
      }
    ],
    "engineeringReference": {
      "title": "التعافي من الكوارث",
      "lines": [
        "يفصل pgctl state استعادة حالة التحكم عن تبديل قاعدة البيانات عبر pgctl db."
      ]
    },
  },
  "act15-s03": {
    markdown: act15_s03,
    "checks": {
      "a13-vault-summary": {
        "label": "ملخّص الخزنة",
        "description": "اقرأ حالة الخدمة.",
        "expected": "تعود الاستجابة 200 مع health.ok=true."
      },
      "a13-vault-controls": {
        "label": "ضوابط الفحص",
        "description": "راجع استجابات التفتيش.",
        "expected": "تعود 200 دون مفاتيح أو محتوى مشفّر."
      },
      "a13-limits": {
        "label": "حدود الخزنة",
        "description": "افحص إعدادات التخزين.",
        "expected": "تظهر الحدود وإصدار KEK النشط."
      }
    },
    "confirmations": {
      "vault-tabs": "راجعت تبويبات الصحة والاستكشاف والعزل والتدقيق.",
      "hold-and-mtls": "تحقّقت من غياب الأسرار ومن موافقة مراجع مستقل لرفع الحجز."
    },
    "behindTheScenes": [
      "يمنع الحجز الحذف حتى بعد انقضاء مدة الاحتفاظ. يمكن تغيير التغليف دون إعادة كتابة الملفات."
    ],
    "failureHints": [
      {
        "symptom": "فشلت مصافحة TLS.",
        "fix": "راجع شهادة العميل وسلسلة الثقة وصلاحية البيئة المطلوبة."
      }
    ],
    "engineeringReference": {
      "title": "خدمة التخزين",
      "lines": [
        "تدير object-storage-daemon-rs تشفير الكائنات وسجل الوصول."
      ]
    },
  },
  "act15-s04": {
    markdown: act15_s04,
    "checks": {
      "area-a11-operator-cases": {
        "label": "حالات المشغّل",
        "description": "افحص الملخّص والقائمة.",
        "expected": "تعود الاستجابتان بالرمز 200."
      }
    },
    "confirmations": {
      "monitor-running": "تحقّقت من تفعيل عامل المراقبة.",
      "monitor-14-and-boundary": "راجعت الفحوص الأربعة عشر وفئات الحالات وسجّلت الفحوص الستة المشروطة."
    },
    "behindTheScenes": [
      "يقيّم العامل الفحوص المسجّلة كل دقيقة ويتتبّع عودة المشكلة في الحالة المفتوحة."
    ],
    "failureHints": [
      {
        "symptom": "غاب فحص مشروط.",
        "fix": "راجع توفر متطلّبه وسجّل غيابه دون اعتباره فحصاً ناجحاً."
      }
    ],
    "engineeringReference": {
      "title": "مراقبة المنصة",
      "lines": [
        "يربط مفتاح الموضوع الثابت كل إنذار بسجلّه في operator_cases."
      ]
    },
  },
  "act15-s05": {
    markdown: act15_s05,
    "checks": {
      "v3-stack-health": {
        "label": "جاهزية الاختبار",
        "description": "افحص البيئة قبل إنشاء البيانات.",
        "expected": "تظهر SANDBOX مع ready=true."
      }
    },
    "confirmations": {
      "seeders-previewed": "عاينت البطاقتين وتحقّقت من عزلهما.",
      "five-layer-gate": "راجعت الأوامر الخمسة وطبقات الحماية الخمس."
    },
    "shortcuts": {
      "dl-cli-db-seed": {
        "label": "إعداد البيانات الأساسية",
        "note": "عاين خطة إدراج البيانات المرجعية."
      },
      "dl-cli-seed-synthetic-compact": {
        "label": "بيانات اصطناعية متعددة السنوات بحجم مدمج",
        "note": "عاين خطة COMPACT بالمفتاح الافتراضي."
      }
    },
    "behindTheScenes": [
      "تسبق فحوص البيئة والمزوّدين والمصافحة أي كتابة."
    ],
    "failureHints": [
      {
        "symptom": "لم تُضف صفوف جديدة.",
        "fix": "راجع علامة الاكتمال للمفتاح نفسه."
      },
      {
        "symptom": "ظهر SEEDER_BLOCKED_PRODUCTION.",
        "fix": "توقّف وتحقّق من اختيار خادم الاختبار المعتمد."
      }
    ],
    "engineeringReference": {
      "title": "إعداد البيانات",
      "lines": [
        "يتحقق core-rs seed من تطابق system_execution_plane مع EXECUTION_PLANE."
      ]
    },
  },
  "act16-s07": {
    markdown: act16_s07,
    "checks": {
      "v3-stack-health": {
        "label": "صحة الاتصال بالنواة",
        "description": "راجع فحوص البوابات الثلاث.",
        "expected": "تعود كل نقطة صحة بنتيجة سليمة."
      }
    },
    "confirmations": {
      "mtls-probes": "تحقّقت من اتصال البوابات والخزنة عبر mTLS.",
      "jwks-public-only": "راجعت أسماء الشهادات واشتراط المصادقة المتبادلة واقتصار المفاتيح على الجزء العام."
    },
    "behindTheScenes": [
      "عند تفعيل SESSION_SIGNING_V2_ENABLED تستخدم النواة بذرة من 32 بايت عبر LoadCredential وتشتق بذرة منفصلة للاختبار إن لم تُحدّد.",
      "يتصدّر المفتاح النشط القائمة وتبقى المفاتيح العامة السابقة صالحة للجلسات الممتدة 12 ساعة أثناء التدوير."
    ],
    "failureHints": [
      {
        "symptom": "فشلت المصافحة دون شهادة.",
        "fix": "هذا متوقّع. استخدم شهادة العميل المعتمدة وسلطة التصديق الداخلية للتحقّق الإيجابي."
      }
    ],
    "engineeringReference": {
      "title": "توقيع الجلسات",
      "lines": [
        "يدعم SessionVerifier::dual_accept الانتقال من HS256 إلى EdDSA."
      ]
    },
  },
  "act18-s04": {
    markdown: act18_s04,
    "checks": {
      "v3-stack-health": {
        "label": "صحة الخدمات",
        "description": "راجع نتائج الفحص العام.",
        "expected": "تنجح جميع الفحوص."
      }
    },
    "confirmations": {
      "replica-and-handover": "راجعت الرجوع إلى الأساسي وتقييد المسارات وتسليم العمّال.",
      "live-shadow-32": "شغّلت اختبار الإصدار أو راجعت مصفوفة الفحوص الـ32."
    },
    "behindTheScenes": [
      "يختار ReplicaRouter نسخة ملائمة لمستوى الاتساق المطلوب."
    ],
    "failureHints": [
      {
        "symptom": "فشل الفحص المسبق.",
        "fix": "راجع عنواني الإدارة وRedis ووجود ملفات الإصدار وسجّل المتطلّب الناقص."
      }
    ],
    "engineeringReference": {
      "title": "توجيه الطلبات",
      "lines": [
        "يجمع PostgresReplicaReadStore بين سياسة pg-db وضوابط pg-upstream."
      ]
    },
  },
  "act17-s01": {
    markdown: act17_s01,
    "checks": {
      "area-a18-guide": {
        "label": "خدمات الدليل",
        "description": "افحص نقاط وصول الدليل.",
        "expected": "تستجيب دون أخطاء."
      }
    },
    "confirmations": {
      "guide-routes": "تصفّحت كتاباً ومقالة والمسرد وأدلة الاستجابة والبطاقات والحالات.",
      "search-and-ar": "جرّبت اختصارات البحث والمساعدة والبحث العربي مع توحيد أشكال الحروف."
    },
    "behindTheScenes": [
      "يساعد ربط الشاشة بالمحتوى على فتح التعليمات المناسبة من موضع العمل."
    ],
    "failureHints": [
      {
        "symptom": "لم يفتح زر الاستفهام المساعدة.",
        "fix": "انقل التركيز خارج حقل الكتابة ثم أعد المحاولة."
      }
    ],
    "engineeringReference": {
      "title": "مسارات الدليل",
      "lines": [
        "تربط معرّفات الكتب b00 إلى b14 المقالات بفهرس كل كتاب."
      ]
    },
  },
  "act17-s02": {
    markdown: act17_s02,
    "checks": {
      "area-a18-guide": {
        "label": "خدمات المحاكاة",
        "description": "افحص اتصال الدليل.",
        "expected": "تستجيب نقاط الدليل دون أخطاء."
      }
    },
    "confirmations": {
      "five-admin-sims": "اختبرت محاكيات الإدارة الخمسة دون أخطاء في وحدة التحكم.",
      "sixth-companion-sim": "راجعت قواعد التفعيل وإعادة المحاولة والمهل الليبية في التطبيق المرافق."
    },
    "behindTheScenes": [
      "تُظهر المحاكاة أثر تغيير المدخلات محلياً دون تنفيذ دفعات."
    ],
    "failureHints": [
      {
        "symptom": "غاب محاكي السياسات من الإدارة.",
        "fix": "افتحه في التطبيق المرافق."
      }
    ],
    "engineeringReference": {
      "title": "محاكي السياسات",
      "lines": [
        "يجمع EvolutionPolicyLab بين تقييم الميزات وجدولة المحاولات والتقويم."
      ]
    },
  },
  "act17-s03": {
    markdown: act17_s03,
    "checks": {
      "area-a18-guide": {
        "label": "خدمات الأكاديمية",
        "description": "افحص نقاط وصول التعلّم.",
        "expected": "تستجيب دون أخطاء."
      }
    },
    "confirmations": {
      "academy-tour": "تصفّحت الأكاديمية والمسارات والوحدة وسؤال الدرس والمختبر والمساعدة.",
      "exam-rules": "راجعت شرط النجاح والأسئلة الحرجة وصلاحية الشهادة لسنة."
    },
    "shortcuts": {
      "dl-pg-reset-academy-progress": {
        "label": "إعادة ضبط التقدّم والامتحانات والشهادات",
        "note": "راجع النطاق المحدّد قبل استخدام هذا الإجراء الاختياري."
      }
    },
    "behindTheScenes": [
      "تُصدر الشهادة الجديدة ويُنهى سريان السابقة في معاملة واحدة."
    ],
    "failureHints": [
      {
        "symptom": "الامتحان مقفل أو في فترة انتظار.",
        "fix": "راجع المتطلبات ووقت المحاولة السابقة وشرط المراجعة بعد ثلاثة إخفاقات."
      }
    ],
    "engineeringReference": {
      "title": "قواعد الاعتماد",
      "lines": [
        "يفرض pg-domain-academy شرطَي الدرجة وعدد الأخطاء الحرجة."
      ]
    },
  },
  "act17-s04": {
    markdown: act17_s04,
    "checks": {
      "area-a18-guide": {
        "label": "الأكاديمية والدفع",
        "description": "افحص الخدمتين.",
        "expected": "تستجيبان دون أخطاء."
      }
    },
    "confirmations": {
      "team-security-only": "راجعت المرشّحات والتصدير ونافذة الإلغاء وتحقّقت من رفض المشغّل العادي.",
      "public-verify": "اختبرت الرابط العام بمعرّف غير صالح وبشهادة صالحة إن توفرت دون كشف بيانات خاصة."
    },
    "behindTheScenes": [
      "يفصل المعرّف العام التحقّق من الشهادة عن الوصول إلى حساب صاحبها."
    ],
    "failureHints": [
      {
        "symptom": "رُفض الوصول إلى تقدّم الفريق.",
        "fix": "تأكّد من أن حساب الإدارة يحمل دور SECURITY_ADMIN."
      }
    ],
    "engineeringReference": {
      "title": "خصوصية الشهادة",
      "lines": [
        "يستخدم مسار التحقّق publicId لعرض بيانات الشارة العامة."
      ]
    },
  },
  "act17-s05": {
    markdown: act17_s05,
    "checks": {
      "area-a18-guide": {
        "label": "واجهات الدليل",
        "description": "افحص خدمة الدليل.",
        "expected": "تستجيب دون أخطاء."
      }
    },
    "confirmations": {
      "merchant-guide": "جرّبت الأدوار والحاسبة والبحث والمساعدة ولغات الأمثلة الأربع.",
      "companion-zero-leak": "راجعت فحص التطبيق المرافق وتحقّقت من غياب أسئلة الاعتماد."
    },
    "behindTheScenes": [
      "تبقى خطوات البدء في localStorage دون كتابة في البيئة الفعلية."
    ],
    "failureHints": [
      {
        "symptom": "فشل فحص المحتوى أو ظهر معرّف سؤال.",
        "fix": "راجع فروق النسخة واستبعد بيانات الامتحان الخاصة ثم أعد الفحص."
      }
    ],
    "engineeringReference": {
      "title": "مطابقة المحتوى",
      "lines": [
        "يفحص bun run content:check نسخة التطبيق المرافق."
      ]
    },
  },
  "act18-s01": {
    markdown: act18_s01,
    "checks": {
      "v3-stack-health": {
        "label": "سلامة المنظومة",
        "description": "افحص الخدمات بعد مراجعة العقود.",
        "expected": "تنجح جميع الفحوص."
      }
    },
    "confirmations": {
      "three-packaged-runners": "راجعت الملفات الـ55 والمسارات الـ675 وتطابق الأنواع المولّدة.",
      "evolution-and-lint": "راجعت حالة اختبارات التطوير وفحص الترحيلات."
    },
    "behindTheScenes": [
      "تكشف مقارنة ملفات الإصدار بالمرجع أي تغيّر غير متوقّع قبل الاعتماد."
    ],
    "failureHints": [
      {
        "symptom": "تعذّر بدء اختبارات التكامل.",
        "fix": "راجع توفّر الملف التنفيذي وعنوان قاعدة الاختبار المؤقتة."
      },
      {
        "symptom": "فشل عقد المسارات بعد إضافة مسار.",
        "fix": "طابق تسجيل المسار مع سياسة الوصول وأعد فحص العقد."
      }
    ],
    "engineeringReference": {
      "title": "عقود الإصدار",
      "lines": [
        "يتحقق core-rs routes check من المسارات ويفحص schema codegen --check الأنواع."
      ]
    },
  },
  "act18-s02": {
    markdown: act18_s02,
    "checks": {
      "v3-stack-health": {
        "label": "سلامة الخدمات",
        "description": "راجع حالة المنظومة المدارة.",
        "expected": "تنجح فحوص الصحة."
      }
    },
    "confirmations": {
      "pgctl-readonly-checks": "راجعت المجموعات الثلاثين وفحوص القراءة فقط.",
      "fast-and-admin-guards": "تأكّدت من حظر النشر السريع في الإنتاج والمعاينة الافتراضية وقراءة كلمة المرور من البيئة."
    },
    "behindTheScenes": [
      "يوقف فشل التحقّق من الحزمة أو نقص بيانات الاعتماد العملية قبل تغيير الخدمات."
    ],
    "failureHints": [
      {
        "symptom": "توقف الفحص المسبق أو أمر up.",
        "fix": "توقّف واطلب تهيئة المتطلّب المفقود دون تجاوز الفحص."
      }
    ],
    "engineeringReference": {
      "title": "ضوابط الإدارة",
      "lines": [
        "يفصل pgctl بين معاينة الخطة وتنفيذ تغييرات البيئة."
      ]
    },
  },
  "act18-s03": {
    markdown: act18_s03,
    "checks": {
      "v3-stack-health": {
        "label": "سلامة الخدمات",
        "description": "تحقّق من الحالة بعد المراجعة.",
        "expected": "تنجح الفحوص جميعاً."
      }
    },
    "confirmations": {
      "bench-preflight": "راجعت الفحص المسبق وقصرت أي تشغيل على هدف اختبار معزول ومهيأ.",
      "stress-15": "راجعت أداتي الحمل وسيناريوهات الضغط الخمسة عشر وقيود السلامة."
    },
    "behindTheScenes": [
      "تساعد مقارنة زمن الشبكة بقياسات الخادم على تحديد مصدر البطء."
    ],
    "failureHints": [
      {
        "symptom": "فشل الفحص المسبق للأداء.",
        "fix": "راجع توفر الهدف المعزول وملف pg-bench وسجّل أي نقص."
      }
    ],
    "engineeringReference": {
      "title": "مقاييس الأداء",
      "lines": [
        "يقارن اختبار الدفع المئين التاسع والتسعين بهدف مستوى الخدمة."
      ]
    },
  },
  "act18-s05": {
    markdown: act18_s05,
    "checks": {
      "v3-stack-health": {
        "label": "الفحص الختامي",
        "description": "راجع صحة المنظومة قبل الاعتماد.",
        "expected": "تنجح جميع فحوص الصحة."
      }
    },
    "confirmations": {
      "coverage-713": "طابقت العناصر الـ713 عبر التبويبات الاثني عشر دون نقص.",
      "gate-and-defects": "راجعت العدادات والمشغّلات التسعة والمقارنة والعيوب.",
      "signoff-exported": "صدّرت حزمة الأدلة المحجوبة الأسرار بالصيغ الثلاث."
    },
    "behindTheScenes": [
      "يعكس قرار الإطلاق نتائج التشغيل الفعلية والتأكيدات والعيوب المفتوحة."
    ],
    "failureHints": [
      {
        "symptom": "لا تزال بوابة الإطلاق مغلقة.",
        "fix": "راجع الفحوص الناقصة والتأكيدات والعيوب المانعة واستكمل التحقّق."
      }
    ],
    "engineeringReference": {
      "title": "تصدير الأدلة",
      "lines": [
        "يحدّد معامل format صيغة الملف في مسار /api/v3/signoff/export."
      ]
    },
  },
};
