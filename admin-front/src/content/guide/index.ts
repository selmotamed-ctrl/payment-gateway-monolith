export type Role =
    | "GATEWAY_ADMIN"
    | "SECURITY_ADMIN"
    | "FINANCE"
    | "OPERATOR"
    | "COMPLIANCE"
    | "MLRO"
    | "SUPPORT";

export type UiStatus = "AVAILABLE" | "PARTIAL" | "NOT_YET";

export interface Book {
    id: string;
    title: string;
    audience: string;
    summary: string;
}

export interface ArticleHeading {
    id: string;
    text: string;
    level: number;
}

export interface Article {
    id: string;
    book: number;
    order: number;
    title: string;
    roles: "ALL" | Role[];
    minutes: number;
    ui: UiStatus;
    related: string[];
    body: string;
    headings: ArticleHeading[];
    plainText: string;
}

export interface Term {
    slug: string;
    term: string;
    aliases: string[];
    ar?: string;
    related: string[];
    short: string;
}

export interface Card {
    id: string;
    title: string;
    screen: string;
    risk: "LOW" | "MEDIUM" | "HIGH" | "CRITICAL";
    irreversible: boolean;
    body: string;
    checklist: string[];
}

export interface Situation {
    id: string;
    title: string;
    screens: string[];
    cases: number[];
    articles: string[];
    body: string;
}

export interface ContextScreen {
    screenId: string;
    routeNames: string[];
    pageDir: string;
    summary: string;
    articles: string[];
    cards: string[];
    situations: string[];
}

export interface ContextMap {
    fallbackScreenId: string;
    screens: ContextScreen[];
}

export interface EdgeCase {
    n: number;
    group: string;
    groupName: string;
    scenario: string;
    resolution: string;
    severity: "Low" | "Med" | "High";
}

export interface ErrorCode {
    code: string;
    where: string;
    meaning: string;
    action: string;
}

export interface ReadingPath {
    role: "ALL" | Role;
    title: string;
    articles: string[];
}

export interface QuickAnswer {
    id: string;
    article: string;
    question: string;
    answer: string;
}

export interface GuideMeta {
    contentVersion: string;
    generatedAt: string;
    counts: {
        books: number;
        articles: number;
        glossaryTerms: number;
        safeguardCards: number;
        safeguardChecklistItems: number;
        situations: number;
        readingPaths: number;
        quickAnswers: number;
        dataBlocks: number;
        contextMapScreens: number;
        errorCodes: number;
        edgeCases: number;
    };
    sourceSha256: string;
    /** Arabic overlay coverage (`src/content/guide/ar/<articleId>.md`); absent in older builds. */
    translations?: {
        ar: {
            articles: number;
            overlaySha256: string;
        };
    };
}

export interface LedgerEventLine {
    account: string;
    side: "DR" | "CR";
    amount: string;
    why: string;
}

export interface LedgerEventEntry {
    label: string;
    lines: LedgerEventLine[];
}

export interface LedgerEvent {
    id: string;
    title: string;
    entries: LedgerEventEntry[];
    showBalance?: { label: string; expr: string };
}

export interface LedgerData {
    defaults: Record<string, string>;
    derived: Record<string, string>;
    accounts: { id: string; class: string; normal: string }[];
    equation: string;
    events: LedgerEvent[];
}

export interface VisibleRailsRoute {
    id: string;
    status: string;
    health: string;
    min: string;
    max: string;
    dailyCap: string;
    dailyProcessed: string;
    maintenance: { from: string; to: string }[];
    scopeOk: boolean;
    credential: string;
}

export interface VisibleRailsRail {
    code: string;
    name: string;
    currency: string;
    blocked: boolean;
    commissionProfile: boolean;
    routes: VisibleRailsRoute[];
}

export interface VisibleRailsData {
    evaluationOrder: string[];
    predicates: { n: number; id: string; fails: string }[];
    rule: string;
    defaults: {
        amount: string;
        currency: string;
        applicationWhitelist: string[] | null;
        linkWhitelist: string[] | null;
        timeOfDay: string;
    };
    rails: VisibleRailsRail[];
    vectors: {
        id: string;
        input: Record<string, unknown>;
        expected: Record<string, string>;
    }[];
}

export interface AttemptStateRow {
    id: string;
    slot: string;
    money: string;
    human: string;
}

export interface AttemptTransition {
    id: string;
    label: string;
    from: string[];
    to: string;
    note?: string;
}

export interface AttemptTransitionsData {
    initial: string;
    states: AttemptStateRow[];
    events: AttemptTransition[];
}

export interface GuideData {
    "ledger-events": LedgerData;
    "visible-rails": VisibleRailsData;
    "attempt-transitions": AttemptTransitionsData;
}

const articleLoaders = import.meta.glob("./generated/articles.*.json") as Record<
    string,
    () => Promise<{ default: Article[] }>
>;

const loadJson = async <T>(path: string, loader?: () => Promise<{ default: T }>): Promise<T> => {
    if (!loader) {
        throw new Error(`Missing generated guide content: ${path}`);
    }
    const module = await loader();
    return module.default;
};

export const loadBooks = (): Promise<Book[]> =>
    import("./generated/books.json").then((module) => module.default as Book[]);

/**
 * Arabic book titles, audiences and summaries. `books.json` is generated from the English design
 * source and carries no Arabic fields, so the reader overlays them here. An unknown book keeps the
 * English text instead of disappearing.
 */
const ARABIC_BOOKS: Record<string, Pick<Book, "title" | "audience" | "summary">> = {
    "0": {
        title: "ابدأ هنا",
        audience: "للجميع، في اليوم الأول",
        summary: "ما هذا النظام، وكيف تستخدم هذا الدليل، والقواعد العشر التي تحمي المال والناس.",
    },
    "1": {
        title: "الأساسيات من الصفر",
        audience: "كل من ليس لديه خلفية في المدفوعات أو المحاسبة أو الامتثال أو البرمجيات",
        summary: "المعنى بلغة بسيطة لكل فكرة أساسية يبني عليها بقية الدليل.",
    },
    "2": {
        title: "خريطة المنصة",
        audience: "الجميع",
        summary: "النظام كله في صفحة واحدة: من يستخدمه، وأي أجزاء توجد، ولماذا هي منفصلة، وحياة دفعة وحياة تاجر.",
    },
    "3": {
        title: "العمل في المكتب الخلفي",
        audience: "كل موظف",
        summary: "تسجيل الدخول، وفهم دورك، وقراءة الشاشات بأمان، والعمل بطريقة تمنع الأخطاء.",
    },
    "4": {
        title: "الحوكمة: أربع عيون",
        audience: "كل موظف؛ وضروري لصانعي الطلبات والمدققين",
        summary: "لماذا يجب أن يوافق شخصان، وأي تغييرات تحتاج موافقة، وكيف تكتب قراراً يصمد أمام التدقيق.",
    },
    "5": {
        title: "التجار",
        audience: "المشغّلون والامتثال والدعم",
        summary: "كيف ينضم النشاط التجاري ويُفحص ويُضبط ويُدعم ويُوقف.",
    },
    "6": {
        title: "البوابات والسكك والمحرك",
        audience: "مسؤولو البوابات والأمن والمشغّلون الذين يحتاجون فهم الأعطال",
        summary: "كيف يُوصل شريك الدفع دون كتابة كود، وكيف يبقى آمناً.",
    },
    "7": {
        title: "المدفوعات أثناء التشغيل",
        audience: "المشغّلون والدعم والمالية",
        summary: "ما يحدث للدفعة من البداية إلى النهاية، وكيف تتعامل مع التي لا تنتهي.",
    },
    "8": {
        title: "المال ودفتر الأستاذ",
        audience: "المالية؛ وكل من يتعامل مع شاشات المال",
        summary: "محاسبة القيد المزدوج من الصفر، وكل حساب، وكل قيد محلول، والتسوية والاستردادات والنزاعات.",
    },
    "9": {
        title: "المخاطر ومكافحة غسل الأموال والامتثال",
        audience: "الامتثال وMLRO؛ ووعي أساسي للجميع",
        summary: "مكافحة غسل الأموال بلغة بسيطة، والحالات التي نعالجها، وما يجب ألا نقوله أبداً.",
    },
    "10": {
        title: "حين تسوء الأمور",
        audience: "المشغّلون والمالية ومسؤولو البوابات والأمن",
        summary: "إجراءات هادئة خطوة بخطوة للانقطاعات والمدفوعات العالقة والانحراف والهجمات.",
    },
    "11": {
        title: "الأمان للجميع",
        audience: "كل موظف",
        summary: "كيف يفكر المهاجمون، وما الذي يحمينا، وما يجب ألا تفعله أبداً.",
    },
    "12": {
        title: "النشر والاستضافة",
        audience: "مسؤولو الأمن والبوابات والمهندسون",
        summary: "أين يعمل كل جزء، وكيف تُحمى الخوادم، وكيف تُصنع الإصدارات وتُتراجع.",
    },
    "13": {
        title: "المرجع",
        audience: "الجميع عند البحث عن شيء",
        summary: "الحالات والرموز والأدوار والبوابات والمواقف والإجابات السريعة.",
    },
    "14": {
        title: "تطور المنصة: الإعداد والرايات والعمليات",
        audience: "مسؤولو الأمن والبوابات والمشغّلون",
        summary: "الإعداد الديناميكي والرايات والسياسات والعمال ومزامنة بيئة الاختبار والرموز والأحداث والكشوف وحماية الهوية.",
    },
};

export const localizeBooks = (books: Book[], arabic: boolean): Book[] => {
    if (!arabic) return books;
    return books.map((book) => {
        const overlay = ARABIC_BOOKS[String(book.id)];
        return overlay ? { ...book, ...overlay } : book;
    });
};

export const loadArticles = async (lang: "en" | "ar" = "en"): Promise<Article[]> => {
    const requested = articleLoaders[`./generated/articles.${lang}.json`];
    const fallback = articleLoaders["./generated/articles.en.json"];
    // A missing locale file (an older build) falls back to English instead of throwing.
    const articles = await loadJson(`articles.${lang}.json`, requested ?? fallback);
    if (lang !== "en" && (!Array.isArray(articles) || articles.length === 0)) {
        return loadJson("articles.en.json", fallback);
    }
    return articles;
};

export const hasArabicArticles = (): boolean =>
    Boolean(articleLoaders["./generated/articles.ar.json"]);

/**
 * `articles.ar.json` always lists every article; an entry without an Arabic overlay carries the
 * English title/body. A reader compares against the English entry to decide whether to render the
 * article RTL (`lang="ar"`) or as an English fallback (`lang="en" dir="ltr"`).
 */
export const isArticleTranslated = (localized: Article, english: Article | undefined): boolean =>
    !english || localized.body !== english.body || localized.title !== english.title;

/** The language file the reader should request for the current UI language. */
export const preferredArticleLanguage = (arabic: boolean): "en" | "ar" =>
    arabic && hasArabicArticles() ? "ar" : "en";

export interface GuideArticleSet {
    /** Articles in the language the reader should display (Arabic entries fall back to English). */
    articles: Article[];
    /** The English set, used to decide whether a specific article is translated. */
    english: Article[];
    /** True when `articles.ar.json` exists and the Arabic set was loaded. */
    arabicActive: boolean;
    /** Ids whose Arabic title or body differs from English. */
    translatedIds: Set<string>;
}

/**
 * Load the article set for the reader. `articles.ar.json` lists every article: translated entries
 * carry the Arabic title/body, and untranslated ones carry the English text. We merge by id so a
 * locale file generated before a new article still yields every English article, and compute the
 * translated ids with `isArticleTranslated` for the per-article "Arabic version pending" chip.
 */
export const loadGuideArticleSet = async (arabic: boolean): Promise<GuideArticleSet> => {
    const english = await loadArticles("en");
    if (!arabic || !hasArabicArticles()) {
        return { articles: english, english, arabicActive: false, translatedIds: new Set() };
    }
    const localized = await loadArticles("ar");
    const localizedById = new Map(localized.map((entry) => [entry.id, entry]));
    const englishById = new Map(english.map((entry) => [entry.id, entry]));
    const articles = english.map((entry) => localizedById.get(entry.id) ?? entry);
    const translatedIds = new Set(
        localized
            .filter((entry) => isArticleTranslated(entry, englishById.get(entry.id)))
            .map((entry) => entry.id),
    );
    return { articles, english, arabicActive: true, translatedIds };
};

export interface GuideTranslationCoverage {
    translated: number;
    total: number;
}

/** Arabic overlay coverage from `meta.translations`; `null` on builds that predate it. */
export const loadTranslationCoverage = async (): Promise<GuideTranslationCoverage | null> => {
    try {
        const meta = await loadMeta();
        const arabic = meta.translations?.ar;
        if (!arabic) return null;
        return { translated: arabic.articles, total: meta.counts.articles };
    } catch {
        return null;
    }
};

export const loadGlossary = (): Promise<Term[]> =>
    import("./generated/glossary.en.json").then((module) => module.default as Term[]);

export const loadCards = (): Promise<Card[]> =>
    import("./generated/cards.en.json").then((module) => module.default as Card[]);

export const loadPlaybook = (): Promise<Situation[]> =>
    import("./generated/playbook.en.json").then((module) => module.default as Situation[]);

export const loadPaths = (): Promise<ReadingPath[]> =>
    import("./generated/paths.json").then((module) => module.default as ReadingPath[]);

export const loadFaq = (): Promise<QuickAnswer[]> =>
    import("./generated/faq.en.json").then((module) => module.default as QuickAnswer[]);

export const loadData = (): Promise<GuideData> =>
    import("./generated/data.json").then((module) => module.default as unknown as GuideData);

export const loadContextMap = (): Promise<ContextMap> =>
    import("./generated/context-map.json").then((module) => module.default as ContextMap);

export const loadMeta = (): Promise<GuideMeta> =>
    import("./generated/meta.json").then((module) => module.default as GuideMeta);

export const loadErrorCodes = (): Promise<ErrorCode[]> =>
    import("./generated/error-codes.en.json").then((module) => module.default as ErrorCode[]);

export const loadEdgeCases = (): Promise<EdgeCase[]> =>
    import("./generated/edge-cases.en.json").then((module) => module.default as EdgeCase[]);

export const articleAllowsRole = (article: Article, role: string | undefined): boolean =>
    article.roles === "ALL" || (Boolean(role) && article.roles.includes(role as Role));

export const articlePath = (articleId: string): string => `/guide/a/${articleId}`;

export const bookPath = (bookId: string | number): string => `/guide/book/${bookId}`;

export const termPath = (slug: string): string => `/guide/glossary/${slug}`;

export const cardPath = (cardId: string): string => `/guide/cards/${cardId}`;

export const situationPath = (situationId: string): string => `/guide/playbook/${situationId}`;

export const toolPath = (toolId: string): string => `/guide/tools/${toolId}`;
