import type { PortalId, RustParityStatus, StepVerdict } from "./api.ts";

export type Locale = "en" | "ar";

const EN: Record<string, string> = {
  appTitle: "UAT Studio",
  appSubtitle: "Payment Gateway Monolith",
  navDashboard: "Dashboard",
  navStory: "Story Mode",
  navDataLab: "Data Lab",
  navCoverage: "Coverage",
  navExport: "Compare & Export",
  searchTrigger: "Search Acts, Steps, Workers, Bugs…",
  themeDark: "Dark",
  themeLight: "Light",
  langToggle: "العربية",

  // Dashboard
  continueStory: "Continue Story",
  newRun: "+ New UAT Run",
  runSettings: "Run Settings",
  stepProgress: "Story Step Progress",
  checkProgress: "Sub-Check Mastery",
  liveStackHealth: "Live Stack Health & Portals",
  probeLiveStack: "Probe Live Stack",
  probing: "Probing…",
  notProbedYet: "Click “Probe Live Stack” to test real-time latency across Core, BFFs, Fake Rails, Object Storage, Backup Daemon, Maildev, Postgres 18 & Redis.",
  integrationLab: "Start provider integration lab",
  storyRoadmap: "Story Roadmap",
  activeDefects: "Active Run Defects",
  knownBugsWatchlist: "Known Codebase Bugs Watchlist",
  noDefectsYet: "No defects logged in this run yet. Use “+ Log Defect” inside any Story step to capture findings.",
  openPortal: "Open Portal ↗",
  openRoute: "Open Route ↗",

  // Story View
  filterByAct: "All Acts",
  searchSteps: "Filter steps, routes, APIs…",
  actPrologue: "Act Prologue",
  actEpilogue: "Act Epilogue — Chapter Complete",
  storyContext: "What Is Happening in This Scene",
  beforeYouStartTitle: "Before You Start",
  learningBrief: "Plain-English Guide & Background",
  tabWhy: "What It Is & How It Works",
  tabGlossary: "Terms Explained",
  tabInvariants: "Rules That Must Never Break",
  tabWatchOut: "Common Gotchas & Tips",
  tabRefs: "Docs & Academy Links",
  checklistTitle: "Step-by-Step Verification Checklist",
  checkAll: "Check All",
  uncheckAll: "Uncheck All",
  howToTitle: "How to do it",
  copyCommand: "Copy command",
  techRefStrip: "Engineering Reference (APIs, Workers & Contracts)",
  inlineDataSetup: "Quick Test Data & Reset Tools",
  verdictAndEvidence: "Verdict & Evidence Control",
  observedResult: "Observed Result (HTTP Status / UI Outcome)",
  notesEvidence: "Notes, Evidence & Trace IDs",
  saveNotes: "Save Notes",
  logDefect: "+ Log Defect",
  prevStep: "← Previous Scene",
  nextStep: "Next Scene →",
  expectedOutcome: "What you should see",
  checkHelpButton: "Explain",
  checkHelpAria: "Explain this check",
  checkHelpTitle: "This check, explained",
  checkHelpWhy: "Why it matters",
  checkHelpTerms: "Terms you need",
  checkHelpReading: "How to read the output",
  checkHelpIfFails: "If it fails, check first",

  // Data Lab
  dataLabTitle: "Data Setup & Scoped Reset Lab",
  appendOnlyBannerTitle: "PostgreSQL 18 Append-Only Trigger Guardrails",
  dryRunPreview: "Dry-Run Preview",
  runAction: "Run Action",
  liveConsole: "Live Command / Preview Console",
  executionHistory: "Persistent Execution History",

  // Coverage
  coverageTitle: "No-Stone-Unturned Coverage Explorer",
  coverageSearch: "Search across current coverage table…",
  tabWorkers: "Workers & Loops",
  tabRoutes: "Portal Routes",
  tabTranscripts: "Transcripts & Schemas",
  tabSafeguards: "Safeguard Cards",
  tabBugs: "Known Bugs",
  tabEvolution: "Evolution v2 Features",
  tabRustParity: "Deviations & 501 Boundaries",

  // Export & run comparison
  parityComparator: "Baseline vs Candidate Run Comparator",
  compareRuns: "Compare Runs",
  exportsAndBackup: "Reports, Exports & Snapshot Backup/Restore",
  downloadMarkdown: "Download Markdown Sign-Off Report",
  downloadJson: "Download JSON Run Backup",
  downloadCsv: "Download Defects CSV",
  importSnapshot: "Import JSON Run Snapshot",
};

const AR: Record<string, string> = {
  appTitle: "استوديو اختبارات القبول",
  appSubtitle: "بوابة الدفع الموحدة",
  navDashboard: "لوحة القيادة",
  navStory: "وضع القصة",
  navDataLab: "مختبر البيانات",
  navCoverage: "التغطية الشاملة",
  navExport: "المقارنة والتصدير",
  searchTrigger: "ابحث في الفصول والخطوات والعمليات والأخطاء…",
  themeDark: "داكن",
  themeLight: "فاتح",
  langToggle: "EN",

  continueStory: "متابعة القصة",
  newRun: "+ تشغيل اختبار جديد",
  runSettings: "إعدادات التشغيل",
  stepProgress: "تقدم خطوات القصة",
  checkProgress: "إتقان الفحوصات الفرعية",
  liveStackHealth: "صحة البنية الحية والبوابات",
  probeLiveStack: "فحص الخدمات الحية",
  probing: "جارٍ الفحص…",
  notProbedYet: "اضغط «فحص الخدمات الحية» لقياس زمن الاستجابة عبر النواة وواجهات BFF والسكك الوهمية والتخزين وقاعدة البيانات.",
  integrationLab: "ابدأ مختبر ربط مزوّد الدفع",
  storyRoadmap: "خارطة طريق القصة",
  activeDefects: "عيوب التشغيل النشط",
  knownBugsWatchlist: "قائمة الأخطاء البرمجية المعروفة",
  noDefectsYet: "لم تُسجَّل أي عيوب في هذا التشغيل بعد. استخدم «+ تسجيل عيب» داخل أي خطوة.",
  openPortal: "فتح البوابة ↗",
  openRoute: "فتح المسار ↗",

  filterByAct: "جميع الفصول",
  searchSteps: "تصفية الخطوات والمسارات والواجهات…",
  actPrologue: "مقدمة الفصل",
  actEpilogue: "خاتمة الفصل — اكتمل المشهد",
  storyContext: "ماذا يحدث في هذا المشهد",
  beforeYouStartTitle: "قبل أن تبدأ",
  learningBrief: "الشرح المبسط والخلفية العملية",
  tabWhy: "ما هو وكيف يعمل",
  tabGlossary: "شرح المصطلحات",
  tabInvariants: "القواعد التي لا يجوز كسرها",
  tabWatchOut: "تنبيهات ومزالق شائعة",
  tabRefs: "مراجع الدليل والأكاديمية",
  checklistTitle: "خطوات التحقق التفصيلية",
  checkAll: "تحديد الكل",
  uncheckAll: "إلغاء الكل",
  howToTitle: "كيفية التنفيذ خطوة بخطوة",
  copyCommand: "نسخ الأمر",
  techRefStrip: "المرجع الهندسي (الواجهات والعمليات الخلفية)",
  inlineDataSetup: "أدوات تجهيز البيانات وإعادة التعيين",
  verdictAndEvidence: "الحكم والأدلة الميدانية",
  observedResult: "النتيجة المرصودة (HTTP / UI)",
  notesEvidence: "الملاحظات والأدلة ومعرّفات التتبع",
  saveNotes: "حفظ الملاحظات",
  logDefect: "+ تسجيل عيب",
  prevStep: "← المشهد السابق",
  nextStep: "المشهد التالي →",
  expectedOutcome: "ما يجب أن تراه",
  checkHelpButton: "اشرح",
  checkHelpAria: "اشرح هذا الفحص",
  checkHelpTitle: "شرح هذا الفحص",
  checkHelpWhy: "لماذا يهم",
  checkHelpTerms: "المصطلحات التي تحتاجها",
  checkHelpReading: "كيف تقرأ الناتج",
  checkHelpIfFails: "إذا فشل، تحقق أولًا من",

  dataLabTitle: "مختبر إعداد البيانات وإعادة التعيين",
  appendOnlyBannerTitle: "حماية جداول الإضافة فقط في PostgreSQL 18",
  dryRunPreview: "معاينة تجريبية",
  runAction: "تنفيذ الإجراء",
  liveConsole: "وحدة المخرجات والمعاينة الحية",
  executionHistory: "سجل التنفيذ المحفوظ",

  coverageTitle: "مستكشف التغطية الشاملة",
  coverageSearch: "ابحث في جدول التغطية الحالي…",
  tabWorkers: "العمليات الخلفية",
  tabRoutes: "مسارات البوابات",
  tabTranscripts: "النصوص والمخططات",
  tabSafeguards: "بطاقات الحماية",
  tabBugs: "الأخطاء المعروفة",
  tabEvolution: "ميزات التطور v2",
  tabRustParity: "الانحرافات وحدود 501",

  parityComparator: "مقارنة التشغيل المرجعي بالتشغيل المرشح",
  compareRuns: "مقارنة التشغيلين",
  exportsAndBackup: "التقارير والتصدير والنسخ الاحتياطي",
  downloadMarkdown: "تنزيل تقرير الاعتماد (Markdown)",
  downloadJson: "تنزيل نسخة التشغيل (JSON)",
  downloadCsv: "تنزيل العيوب (CSV)",
  importSnapshot: "استيراد لقطة تشغيل (JSON)",
};

export function t(locale: Locale, key: string): string {
  const dict = locale === "ar" ? AR : EN;
  return dict[key] ?? EN[key] ?? key;
}

export function verdictLabel(v: StepVerdict): string {
  switch (v) {
    case "PASSED":
      return "Passed";
    case "IN_PROGRESS":
      return "In Progress";
    case "FAILED":
      return "Failed";
    case "BLOCKED":
      return "Blocked";
    case "RUST_501_EXPECTED":
      return "501 Expected";
    case "SKIPPED":
      return "Skipped";
    default:
      return "Not Started";
  }
}

export function verdictPillClass(v: StepVerdict): string {
  switch (v) {
    case "PASSED":
      return "pill-pass";
    case "IN_PROGRESS":
      return "pill-accent";
    case "FAILED":
      return "pill-fail";
    case "BLOCKED":
      return "pill-warn";
    case "RUST_501_EXPECTED":
      return "pill-rust";
    default:
      return "pill-muted";
  }
}

export function verdictDotClass(v: StepVerdict): string {
  switch (v) {
    case "PASSED":
      return "dot-pass";
    case "IN_PROGRESS":
      return "dot-info";
    case "FAILED":
      return "dot-fail";
    case "BLOCKED":
      return "dot-warn";
    case "RUST_501_EXPECTED":
      return "dot-rust";
    default:
      return "dot-muted";
  }
}

export function rustParityBadge(status: RustParityStatus): { label: string; cls: string } {
  switch (status) {
    case "EXACT":
      return { label: "EXACT", cls: "pill-pass" };
    case "KNOWN_DEVIATION":
      return { label: "ACCEPTED NOTE", cls: "pill-warn" };
    case "RUST_501_DEFERRED":
      return { label: "501 BOUNDARY", cls: "pill-rust" };
    case "CLI_GATE":
      return { label: "CLI / GATE", cls: "pill-info" };
  }
}

export function portalLabel(portal: PortalId): string {
  switch (portal) {
    case "admin-front":
      return "Admin Portal";
    case "merchant-front":
      return "Merchant Portal";
    case "checkout-front":
      return "Hosted Checkout";
    case "fake-rails-front":
      return "Fake Rails Tester";
    case "companion-app":
      return "Companion App";
    case "cli-backend":
      return "CLI / Backend";
  }
}

export function formatTimeAgo(iso?: string): string {
  if (!iso) return "—";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}
