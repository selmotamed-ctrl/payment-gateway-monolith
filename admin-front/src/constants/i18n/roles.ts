/**
 * English/Arabic catalogue for the Roles & Authority workspace.
 *
 * `rolesCatalogue` is merged by `plugins/i18n.ts`; `localizeAuthorityCatalog`
 * applies the per-authority overrides to the server-provided (closed) catalogue,
 * keeping the backend keys as the identity and the English text as a fallback.
 */
export const rolesCatalogue: Record<string, [string, string]> = {
    "Roles": ["Roles", "الأدوار"],
    "Role": ["Role", "الدور"],
    "Type": ["Type", "النوع"],
    "Status": ["Status", "الحالة"],
    "Active": ["Active", "نشط"],
    "Archived": ["Archived", "مؤرشف"],
    "Loading...": ["Loading...", "جارٍ التحميل..."],
    "Roles and access": ["Roles & access", "الأدوار والصلاحيات"],
    "Access roles": ["Access roles", "أدوار الوصول"],
    "Role workspace": ["Role workspace", "مساحة عمل الدور"],
    "Authorities & details": ["Authorities & details", "الصلاحيات والتفاصيل"],
    "Audit & approvals": ["Audit & approvals", "التدقيق والاعتمادات"],
    "Inspect": ["Inspect", "فحص"],
    "Delete": ["Delete", "حذف"],
    "Reset direct overrides": ["Reset direct overrides", "إعادة تعيين الاستثناءات المباشرة"],
    "Filtered by role": ["Filtered by role", "مصفّى حسب الدور"],
    "Clear filter": ["Clear filter", "إزالة التصفية"],
    "View in Users": ["View in Users", "عرض في المستخدمين"],
    "Staff accounts currently assigned to this role": ["Staff accounts currently assigned to this role", "حسابات الموظفين المعيَّنة حالياً لهذا الدور"],
    "No users are currently assigned to this role.": ["No users are currently assigned to this role.", "لا يوجد مستخدمون معيَّنون لهذا الدور حالياً."],
    "Recorded governance changes for this role": ["Recorded governance changes for this role", "تغييرات الحوكمة المسجلة لهذا الدور"],
    "No approval history yet": ["No approval history yet", "لا يوجد سجل اعتمادات بعد"],
    "This role has a pending approval request": ["This role has a pending approval request", "يوجد طلب اعتماد معلق لهذا الدور"],
    "This role already has a pending approval request.": ["This role already has a pending approval request.", "يوجد بالفعل طلب اعتماد معلق لهذا الدور."],
    "Delete unused access role": ["Delete unused access role", "حذف دور وصول غير مستخدم"],
    "Reason for archival": ["Reason for archival", "سبب الأرشفة"],
    "Reason for unarchival": ["Reason for unarchival", "سبب إلغاء الأرشفة"],
    "Complete the checklist": ["Complete the checklist", "أكمل قائمة التحقق"],
    "Role scope and use case verified": ["Role scope and use case verified", "تم التحقق من نطاق الدور وحالة الاستخدام"],
    "Least privilege reviewed": ["Least privilege reviewed", "تمت مراجعة مبدأ أقل صلاحية"],
    "Segregation-of-duties warnings reviewed": ["Segregation-of-duties warnings reviewed", "تمت مراجعة تحذيرات فصل المهام"],
    "Authority to grant these permissions confirmed": ["Authority to grant these permissions confirmed", "تم تأكيد صلاحية منح هذه الأذونات"],
    "No records yet": ["No records yet", "لا توجد سجلات بعد"],
    "Create role": ["Create role", "إنشاء دور"],
    "Edit role": ["Edit role", "تعديل الدور"],
    "Role profile": ["Role profile", "ملف الدور"],
    "Role name": ["Role name", "اسم الدور"],
    "Slug": ["Slug", "المعرّف"],
    "Description": ["Description", "الوصف"],
    "Default governance track": ["Default governance track", "المسار الحوكمي الافتراضي"],
    "Default maker": ["Default maker", "صانع افتراضي"],
    "Default checker": ["Default checker", "مدقق افتراضي"],
    "Custom": ["Custom", "مخصص"],
    "Flexible": ["Flexible", "مرن"],
    "Governance track": ["Governance track", "المسار الحوكمي"],
    "Authorities": ["Authorities", "الصلاحيات"],
    "Assigned users": ["Assigned users", "المستخدمون المعيَّنون"],
    "Assigned roles": ["Assigned roles", "الأدوار المعيَّنة"],
    "Direct grants": ["Direct grants", "منح مباشرة"],
    "Denied overrides": ["Denied overrides", "استثناءات"],
    "Direct authority overrides": ["Direct authority overrides", "استثناءات الصلاحيات المباشرة"],
    "Composable access roles. A user may hold several; direct overrides refine the result.": [
        "Composable access roles. A user may hold several; direct overrides refine the result.",
        "أدوار وصول قابلة للتركيب. يمكن للمستخدم حمل عدة أدوار وتُنقِّح الاستثناءات المباشرة النتيجة.",
    ],
    "Determines domain checker eligibility (FINANCE, MLRO, COMPLIANCE, SECURITY_ADMIN, …) and AML confidentiality.": [
        "Determines domain checker eligibility (FINANCE, MLRO, COMPLIANCE, SECURITY_ADMIN, …) and AML confidentiality.",
        "يحدّد أهلية المدقق للمجال (FINANCE وMLRO وCOMPLIANCE وSECURITY_ADMIN…) وسرية مكافحة غسل الأموال.",
    ],
    "Inherited permissions come from the assigned roles. Direct grants add; deny overrides subtract without cloning a whole role.": [
        "Inherited permissions come from the assigned roles. Direct grants add; deny overrides subtract without cloning a whole role.",
        "الصلاحيات الموروثة تأتي من الأدوار المعيَّنة. المنح المباشر يضيف والاستثناء يطرح دون استنساخ دور كامل.",
    ],
    "Optional. Composable access roles grant the baseline authorities; direct overrides are set after the user accepts the invitation.": [
        "Optional. Composable access roles grant the baseline authorities; direct overrides are set after the user accepts the invitation.",
        "اختياري. تمنح أدوار الوصول القابلة للتركيب الصلاحيات الأساسية، وتُضبط الاستثناءات المباشرة بعد قبول الدعوة.",
    ],
    "Optional. Composable access roles grant the baseline authorities. Direct grants and deny overrides refine the result before the invitation is sent.": [
        "Optional. Composable access roles grant the baseline authorities. Direct grants and deny overrides refine the result before the invitation is sent.",
        "اختياري. تمنح أدوار الوصول القابلة للتركيب الصلاحيات الأساسية، وتُنقِّح المنح المباشرة واستثناءات الرفض النتيجة قبل إرسال الدعوة.",
    ],
    "Optional. Direct grants add to the role baseline; deny overrides subtract from it.": [
        "Optional. Direct grants add to the role baseline; deny overrides subtract from it.",
        "اختياري. المنح المباشر يضيف إلى خط أساس الدور، واستثناءات الرفض تطرح منه.",
    ],
    "Archive": ["Archive", "أرشفة"],
    "Unarchive": ["Unarchive", "إلغاء الأرشفة"],
    "Access": ["Access", "الوصول"],
    "No assigned roles": ["No assigned roles", "لا توجد أدوار معيَّنة"],
    "direct": ["direct", "مباشر"],
    "denied": ["denied", "مستثنى"],
    "Duplicate as template": ["Duplicate as template", "نسخ كقالب"],
    "Compare roles": ["Compare roles", "مقارنة الأدوار"],
    "Who holds this authority?": ["Who holds this authority?", "من يملك هذه الصلاحية؟"],
    "Export matrix (XLSX)": ["Export matrix (XLSX)", "تصدير المصفوفة (XLSX)"],
    "Show differences only": ["Show differences only", "الفروقات فقط"],
    "Start from existing role": ["Start from existing role", "البدء من دور موجود"],
    "Blast radius": ["Blast radius", "نطاق التأثير"],
    "Affected users": ["Affected users", "المستخدمون المتأثرون"],
    "Reason": ["Reason", "السبب"],
    "Change review": ["Change review", "مراجعة التغيير"],
    "Submit for approval": ["Submit for approval", "إرسال للاعتماد"],
    "Read-only": ["Read-only", "قراءة فقط"],
    "All levels": ["All levels", "كل المستويات"],
    "Write & sensitive": ["Write & sensitive", "تعديل وحساس"],
    "Search permissions": ["Search permissions", "بحث الصلاحيات"],
    "Expand all": ["Expand all", "توسيع الكل"],
    "From": ["From", "من"],
    "From roles": ["From roles", "من الأدوار"],
    "Direct": ["Direct", "مباشر"],
    "Direct Grant": ["Direct Grant", "منح مباشر"],
    "Direct grant": ["Direct grant", "منح مباشر"],
    "Direct deny override": ["Direct deny override", "استثناء مباشر"],
    "Restore": ["Restore", "استعادة"],
    "Four-eyes": ["Four-eyes", "رقابة رباعية"],
    "Sensitive": ["Sensitive", "حساسة"],
    "Write": ["Write", "تعديل"],
    "Admin": ["Admin", "إدارة"],
    "Onboarding & Merchants": ["Onboarding & Merchants", "التأسيس والتجار"],
    "Payments & Operations": ["Payments & Operations", "المدفوعات والعمليات"],
    "Finance & Settlement": ["Finance & Settlement", "المالية والتسوية"],
    "Compliance & AML": ["Compliance & AML", "الالتزام ومكافحة غسل الأموال"],
    "Reporting & Studio": ["Reporting & Studio", "التقارير والاستوديو"],
    "Gateways & Credentials": ["Gateways & Credentials", "البوابات وبيانات الاعتماد"],
    "Approvals & Governance": ["Approvals & Governance", "الاعتمادات والحوكمة"],
    "Users & Role Management": ["Users & Role Management", "المستخدمون وإدارة الأدوار"],
    "Security & Storage Vault": ["Security & Storage Vault", "الأمن وخزنة التخزين"],
    "Platform Settings & Wildcard": ["Platform Settings & Wildcard", "إعدادات المنصة والصلاحية الشاملة"],
    "Merchant directory, onboarding applications, KYB evidence and lifecycle decisions.": [
        "Merchant directory, onboarding applications, KYB evidence and lifecycle decisions.",
        "دليل التجار وطلبات التأسيس وأدلة KYB وقرارات دورة الحياة.",
    ],
    "Transaction monitoring, rail inquiries, operator cases and dispute intake.": [
        "Transaction monitoring, rail inquiries, operator cases and dispute intake.",
        "مراقبة العمليات واستعلامات القنوات وحالات المشغلين واستقبال النزاعات.",
    ],
    "Adjustments, cash-outs, pricing/velocity proposals and ledger reconciliation.": [
        "Adjustments, cash-outs, pricing/velocity proposals and ledger reconciliation.",
        "التسويات والصرف واقتراحات التسعير والسرعة ومطابقة الدفتر.",
    ],
    "AML investigations, confidential decisions and compliance returns.": [
        "AML investigations, confidential decisions and compliance returns.",
        "تحقيقات مكافحة غسل الأموال والقرارات السرية وإقرارات الالتزام.",
    ],
    "Report review, regulatory filing and the report authoring studio.": [
        "Report review, regulatory filing and the report authoring studio.",
        "مراجعة التقارير والإيداع التنظيمي واستوديو تأليف التقارير.",
    ],
    "Gateway configuration, rail testing and encrypted credential sets.": [
        "Gateway configuration, rail testing and encrypted credential sets.",
        "إعداد البوابات واختبار القنوات ومجموعات الاعتماد المشفرة.",
    ],
    "The four-eyes queue and acting as a maker or checker.": [
        "The four-eyes queue and acting as a maker or checker.",
        "قائمة الرقابة الرباعية والعمل كصانع أو مدقق.",
    ],
    "Staff accounts, reusable access roles and direct authority overrides.": [
        "Staff accounts, reusable access roles and direct authority overrides.",
        "حسابات الموظفين وأدوار الوصول القابلة لإعادة الاستخدام والاستثناءات المباشرة.",
    ],
    "Backups, audit log, object storage, Sandbox control and legal evidence holds.": [
        "Backups, audit log, object storage, Sandbox control and legal evidence holds.",
        "النسخ الاحتياطي وسجل التدقيق وتخزين الكائنات والتحكم ببيئة الاختبار والحجز القانوني على الأدلة.",
    ],
    "Platform configuration, checkout help and the super-admin wildcard.": [
        "Platform configuration, checkout help and the super-admin wildcard.",
        "إعداد المنصة ومساعدة الدفع والصلاحية الشاملة للمشرف الأعلى.",
    ],
} as Record<string, [string, string]>;

/** Short Arabic descriptions for the canonical keys (English falls back to the server). */
export const authorityArabic: Record<string, { title?: string; description?: string }> = {
    "merchant:read": { title: "قراءة التجار", description: "عرض دليل التجار وطلبات التأسيس وتقدم KYB." },
    "merchant:write": { title: "إدارة التجار", description: "اقتراح تغييرات ملف التاجر والمخاطر ودورة الحياة لاعتماد المدقق." },
    "kyb:read": { title: "قراءة KYB", description: "فحص مستندات KYB والملاك المستفيدين وسجل المراجعة." },
    "kyb:write": { title: "مراجعة KYB", description: "اعتماد أو رفض أدلة KYB وطلب بدائل أو إعادة تحقق." },
    "attempt:read": { title: "قراءة المحاولات", description: "عرض محاولات الدفع ودورة حياتها ومراجع البوابة." },
    "attempt:inquire": { title: "الاستعلام من البوابة", description: "إجراء استعلام حالة مباشر ضد بوابة الدفع لمحاولة." },
    "case:read": { title: "قراءة حالات المشغل", description: "فتح قائمة حالات المشغل وخطها الزمني." },
    "case:write": { title: "إدارة حالات المشغل", description: "الإقرار والتعليق والحل وإعادة فتح حالات المشغل." },
    "operator:read": { title: "قراءة مساحات الدعم", description: "استخدام أسطح القراءة الموجهة للدعم عبر عمليات التاجر." },
    "operator:write": { title: "العمل على مساحات الدعم", description: "اتخاذ إجراءات دعم لا تُعد قرارات مالية أو التزامية." },
    "dispute:read": { title: "قراءة النزاعات", description: "عرض استقبال النزاعات والأدلة وحالة الاسترداد." },
    "dispute:write": { title: "إدارة النزاعات", description: "تقديم الأدلة وقبول أو الطعن في النزاعات وتسجيل النتائج." },
    "finance:read": { title: "قراءة المالية", description: "عرض الربحية والسيولة والتسوية وأرقام الدفتر." },
    "finance:write": { title: "اقتراح تسويات مالية", description: "اقتراح تسويات الدفتر والمبالغ المستردة وتصحيحات الاسترداد لاعتماد المدقق." },
    "cashout:read": { title: "قراءة عمليات الصرف", description: "عرض طلبات دفع التجار ودفعات التسوية." },
    "cashout:review": { title: "معالجة عمليات الصرف", description: "مراجعة وتنفيذ طلبات دفع التجار بعد فحوص الاعتماد." },
    "commission:read": { title: "قراءة التسعير", description: "عرض ملفات العمولة والشرائح والتسعير الفعلي." },
    "commission:write": { title: "اقتراح التسعير", description: "اقتراح ملفات العمولة وتغييرات الشرائح لاعتماد المدقق." },
    "velocity:read": { title: "قراءة قواعد السرعة", description: "عرض حدود السرعة واستخدام الحدود." },
    "velocity:write": { title: "اقتراح قواعد السرعة", description: "اقتراح حدود السرعة وقواعد الحدود لاعتماد المدقق." },
    "reconciliation:read": { title: "قراءة المطابقة", description: "عرض استيراد الكشوف ونتائج المطابقة والفروقات المفتوحة." },
    "reconciliation:write": { title: "مطابقة الكشوف", description: "رفع الكشوف وتشغيل المطابقة وحل فروقات المطابقة." },
    "compliance:read": { title: "قراءة الالتزام", description: "عرض قوائم الالتزام وسياق AML غير السري." },
    "compliance:write": { title: "إدارة الالتزام", description: "فتح ومتابعة مراجعات الالتزام وإعداد الإقرارات التنظيمية." },
    "aml:read": { title: "قراءة حالات AML", description: "عرض حالات AML ونتائج الفحص." },
    "aml:write": { title: "التحقيق في AML", description: "تسجيل ملاحظات التحقيق واقتراح قرارات الحالة." },
    "aml:review": { title: "مراجعة AML", description: "مراجعة ومتابعة سير عمل حالات AML." },
    "aml:release": { title: "رفع حجز AML", description: "رفع حجوزات AML والقرارات السرية؛ مقصور على مسار MLRO." },
    "aml.read_confidential": { title: "قراءة AML السرية", description: "قراءة البيانات الوصفية السرية والسرد الخاص بحالات AML." },
    "report:review": { title: "مراجعة التقارير", description: "مراجعة مسودات التقارير وإعدادها للإيداع." },
    "report:approve": { title: "اعتماد التقارير", description: "اعتماد وإيداع التقارير التنظيمية؛ مقصور على مسار MLRO." },
    "report_engine:run": { title: "تشغيل التقارير", description: "تشغيل تقارير محرك التقارير المنشورة وتنزيل الناتج." },
    "report_engine:author": { title: "تأليف التقارير", description: "فتح استوديو التقارير وصياغة المواصفات وإدارة الترويسات." },
    "gateway:read": { title: "قراءة البوابات", description: "عرض البوابات والقنوات والمسارات وبيانات مجموعات الاعتماد." },
    "gateway:write": { title: "إعداد البوابات", description: "إنشاء وتغيير إعدادات البوابات والقنوات والمسارات." },
    "gateway:test": { title: "اختبار البوابات", description: "تشغيل فحوص الاتصال وصحة الاعتماد ضد بوابة." },
    "credential:read": { title: "قراءة الاعتمادات", description: "عرض بيانات مجموعات الاعتماد (تبقى الأسرار مشفرة ومقنّعة)." },
    "credential:write": { title: "إدارة الاعتمادات", description: "إنشاء وتدوير وإلغاء مجموعات اعتماد البوابات." },
    "approval:read": { title: "قراءة الاعتمادات", description: "عرض قائمة الرقابة الرباعية وسجلها." },
    "approval:check": { title: "اعتماد التغييرات", description: "العمل كمدقق واعتماد أو رفض التغييرات المحوكمة." },
    "approval:write": { title: "اقتراح تغييرات محوكمة", description: "إنشاء طلبات تغيير محوكمة كصانع." },
    "user:read": { title: "قراءة المستخدمين", description: "عرض حسابات الموظفين والدعوات وصلاحياتهم." },
    "user:write": { title: "إدارة المستخدمين", description: "دعوة الموظفين واقتراح تغييرات الأدوار والحالة والصلاحيات." },
    "role:read": { title: "قراءة الأدوار", description: "عرض أدوار الوصول وصلاحياتها والمستخدمين المعيَّنين." },
    "role:write": { title: "إدارة الأدوار", description: "إنشاء وتعديل وأرشفة وحذف أدوار الوصول لاعتماد المدقق." },
    "role:assign": { title: "تعيين الأدوار", description: "تعيين أدوار الوصول والاستثناءات المباشرة لمستخدمي الموظفين." },
    "security:read": { title: "قراءة الأمن", description: "عرض النسخ الاحتياطي وتمارين الاستعادة وسجل التدقيق وصحة التخزين." },
    "security:write": { title: "إدارة الأمن", description: "تشغيل النسخ والتمارين وإدارة إعدادات المنصة والأمن." },
    "system:storage:read": { title: "قراءة تخزين الكائنات", description: "عرض كائنات التخزين والحجر الصحي وسجلات الوصول." },
    "system:storage:admin": { title: "إدارة تخزين الكائنات", description: "تشغيل صيانة التخزين والاستبقاء وإجراءات الحجر الصحي." },
    "system:storage:legal-hold": { title: "الحجز القانوني", description: "فرض ورفع الحجز القانوني على كائنات الأدلة (رقابة مزدوجة)." },
    "sandbox:read": { title: "قراءة بيئة الاختبار", description: "عرض بيئة الاختبار المعزولة وتجارها ومركز تحكم Fake Rails والتشخيصات." },
    "sandbox:write": { title: "إدارة بيئة الاختبار", description: "تهيئة بيانات بيئة الاختبار وتعديل المحافظ والروابط والمدفوعات والسيناريوهات وحالة اختبار Fake Rails." },
    "sandbox:secrets": { title: "قراءة أسرار حسابات Fake Rails", description: "عرض وإدارة حسابات الاختبار وبيانات الاعتماد وتفاصيل المقاصة في المحاكي." },
    "sandbox:global_reset": { title: "تشغيل إعادة تعيين بيئة الاختبار", description: "تشغيل عمليات إعادة التعيين المدمّرة للتاجر والحسابات والبيئة بأكملها." },
    "settings:read": { title: "قراءة الإعدادات", description: "عرض إعدادات المنصة والقوالب وإعداد دعم الدفع." },
    "settings:write": { title: "إدارة الإعدادات", description: "تغيير إعدادات المنصة وقوالب الإشعارات (مُدقّق)." },
    "*": { title: "الصلاحية الشاملة", description: "كل صلاحيات المنصة. تُمنح فقط بأعلى درجات الفحص ولا يمنحها إلا حاملها." },
};

const text = (key: string): string => key;

/** Applies English group names and Arabic/English authority overrides to the server catalogue. */
export const localizeAuthorityCatalog = (
    groups: any[],
    locale: string,
    t: (key: string, ...params: unknown[]) => string,
    authorities: any[],
): any[] => {
    const arabic = locale === "ar";
    const authorityByKey = new Map<string, any>((authorities || []).map((entry: any) => [entry.key, entry]));
    return (groups || []).map((group: any) => ({
        ...group,
        title: translated(t, group.title, group.title),
        description: translated(t, group.description || "", group.description || ""),
        authorities: (group.authorityKeys || group.authorities || [])
            .map((entry: any) => {
                const key = typeof entry === "string" ? entry : entry.key;
                const source = typeof entry === "string" ? authorityByKey.get(key) || {} : entry;
                const override = arabic ? authorityArabic[key] || {} : {};
                return {
                    key,
                    title: override.title || source.title || key,
                    description: override.description || source.description || "",
                    level: source.level || "READ",
                    sensitive: Boolean(source.sensitive),
                    makerChecker: Boolean(source.makerChecker),
                    uiScreens: source.uiScreens || [],
                };
            }),
    }));
};

const translated = (t: (key: string) => string, key: string, fallback: string): string => {
    if (!key) return fallback;
    const value = t(key);
    return value && value !== key ? value : fallback;
};

export { text };
