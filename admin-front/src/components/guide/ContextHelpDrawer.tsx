import { computed, onMounted, ref, watch, type PropType } from "vue";
import { defineComponent } from "@/utils/dc";
import { useRoute, useRouter } from "vue-router";
import {PgAlert, PgButton, PgNavigationDrawer, PgStatusBadge} from "@pg/ui";
import {
    loadCards,
    loadContextMap,
    loadGuideArticleSet,
    loadPlaybook,
    type Article,
    type Card,
    type ContextMap,
    type ContextScreen,
    type Situation,
} from "@/content/guide";
import { MarkdownView } from "./MarkdownView";
import { useContextHelp } from "./useContextHelp";
import { resolveGuideScreenForPath } from "./resolveGuideScreen";
import { useGuideLocale } from "./widgets/useGuideLocale";

export const ContextHelpDrawer = defineComponent({
    name: "ContextHelpDrawer",
    props: {
        /**
         * Optional controlled visibility. When omitted the drawer follows the
         * shared `useContextHelp()` store (the layout instance). `default: null`
         * keeps an absent Boolean prop `null` instead of Vue's `false` cast, so
         * the uncontrolled mode stays distinguishable.
         */
        modelValue: { type: Boolean, default: null as unknown as boolean },
        /** Optional explicit screen lookup name (defaults to the current route). */
        routeName: { type: String, default: "" },
        onOpenFullGuide: {
            type: Function as PropType<() => void>,
            default: undefined,
        },
    },
    emits: ["update:modelValue"],
    setup(props, { emit }) {
        const route = useRoute();
        const router = useRouter();
        const { L, isArabic } = useGuideLocale();
        const { open, routeName, closeContextHelp } = useContextHelp();
        const contextMap = ref<ContextMap | null>(null);
        const cards = ref<Card[]>([]);
        const situations = ref<Situation[]>([]);
        const articles = ref<Article[]>([]);
        const loading = ref(true);

        const isControlled = computed(
            () => props.modelValue !== null && props.modelValue !== undefined,
        );
        const visible = computed(() =>
            isControlled.value ? Boolean(props.modelValue) : open.value,
        );
        const currentRouteName = computed(
            () =>
                props.routeName ||
                routeName.value ||
                (route.name ? String(route.name) : ""),
        );

        const close = () => {
            if (!isControlled.value) closeContextHelp();
            emit("update:modelValue", false);
        };

        const screen = computed<ContextScreen | null>(() => {
            const map = contextMap.value;
            if (!map) return null;
            return resolveGuideScreenForPath(map, {
                path: route.path,
                routeName: currentRouteName.value,
                routes: router.getRoutes().map((record) => ({
                    path: record.path,
                    name: record.name,
                })),
            });
        });

        const cardsById = computed(() => new Map(cards.value.map((card) => [card.id, card])));
        const situationsById = computed(
            () => new Map(situations.value.map((situation) => [situation.id, situation])),
        );
        const articlesById = computed(() => new Map(articles.value.map((article) => [article.id, article])));
        const screenCards = computed(() =>
            (screen.value?.cards ?? [])
                .map((id) => cardsById.value.get(id))
                .filter((card): card is Card => Boolean(card)),
        );
        const screenSituations = computed(() =>
            (screen.value?.situations ?? [])
                .map((id) => situationsById.value.get(id))
                .filter((situation): situation is Situation => Boolean(situation)),
        );
        const screenArticles = computed(() =>
            (screen.value?.articles ?? [])
                .map((id) => articlesById.value.get(id))
                .filter((article): article is Article => Boolean(article)),
        );

        const riskStatus = (risk: Card["risk"]): string =>
            risk === "HIGH" ? "HIGH_RISK" : risk;

        const load = async () => {
            try {
                const [map, loadedCards, loadedSituations, articleSet] = await Promise.all([
                    loadContextMap(),
                    loadCards(),
                    loadPlaybook(),
                    loadGuideArticleSet(isArabic.value),
                ]);
                contextMap.value = map;
                cards.value = loadedCards;
                situations.value = loadedSituations;
                articles.value = articleSet.articles;
            } finally {
                loading.value = false;
            }
        };

        onMounted(() => {
            void load();
        });
        watch(isArabic, () => {
            void load();
        });

        const go = (name: string, params?: Record<string, string>) => {
            close();
            void router.push({ name, params });
        };

        const openFullGuide = () => {
            close();
            if (props.onOpenFullGuide) {
                props.onOpenFullGuide();
                return;
            }
            void router.push({ name: "AdminGuide" });
        };

        return () => (
            <PgNavigationDrawer
                modelValue={visible.value}
                onUpdate:modelValue={(value: boolean) => {
                    if (!value) close();
                }}
                onKeydown={(event: KeyboardEvent) => {
                    if (event.key !== "Escape" || event.defaultPrevented) return;
                    event.preventDefault();
                    close();
                }}
                location="end"
                temporary
                width={420}
                scrim={false}
                class="guide-context-drawer"
                aria-label={L("How this page works", "كيف تعمل هذه الصفحة")}
            >
                <div class="guide-context-drawer__header">
                    <div class="guide-context-drawer__heading">
                        <p class="guide-context-drawer__eyebrow">{L("Help for this screen", "مساعدة هذه الشاشة")}</p>
                        <h2>{screen.value?.screenId ?? L("General", "عام")}</h2>
                    </div>
                    <PgButton
                        class="guide-context-drawer__close"
                        icon="mdi-close"
                        variant="text"
                        size="sm"
                        ariaLabel={L("Close help", "إغلاق المساعدة")}
                        onClick={close}
                    />
                </div>
                <div class="guide-context-drawer__body">
                    {loading.value ? (
                        <p>{L("Loading help…", "جارٍ تحميل المساعدة…")}</p>
                    ) : !screen.value ? (
                        <p>{L("No help is mapped to this screen yet. Open the full guide to search.", "لا توجد مساعدة مرتبطة بهذه الشاشة بعد. افتح الدليل الكامل للبحث.")}</p>
                    ) : (
                        <>
                            <section>
                                <h3>{L("What this screen is for", "الغرض من هذه الشاشة")}</h3>
                                <p>{screen.value.summary}</p>
                            </section>
                            {screenCards.value.length > 0 ? (
                                <section>
                                    <h3>{L("Before you act", "قبل أن تتصرف")}</h3>
                                    <div class="guide-context-cards">
                                        {screenCards.value.map((card) => (
                                            <details key={card.id} class="guide-context-card">
                                                <summary>
                                                    <span>{card.title}</span>
                                                    <PgStatusBadge
                                                        status={riskStatus(card.risk)}
                                                        label={card.risk}
                                                        showDot={false}
                                                    />
                                                </summary>
                                                <div class="guide-context-card__body">
                                                    <MarkdownView source={card.body} compact disableGlossaryLinks />
                                                    {card.irreversible ? (
                                                        <PgAlert tone="danger" density="compact">
                                                            {L("This action cannot be undone.", "لا يمكن التراجع عن هذا الإجراء.")}
                                                        </PgAlert>
                                                    ) : null}
                                                </div>
                                            </details>
                                        ))}
                                    </div>
                                </section>
                            ) : null}
                            {screenSituations.value.length > 0 ? (
                                <section>
                                    <h3>{L("Common problems", "مشكلات شائعة")}</h3>
                                    <ul class="guide-context-list">
                                        {screenSituations.value.map((situation) => (
                                            <li key={situation.id}>
                                                <button
                                                    type="button"
                                                    class="guide-link-button"
                                                    onClick={() => go("AdminGuidePlaybook", { id: situation.id })}
                                                >
                                                    {situation.title}
                                                </button>
                                            </li>
                                        ))}
                                    </ul>
                                </section>
                            ) : null}
                            {screenArticles.value.length > 0 ? (
                                <section>
                                    <h3>{L("Learn more", "اعرف المزيد")}</h3>
                                    <ul class="guide-context-list">
                                        {screenArticles.value.map((article) => (
                                            <li key={article.id}>
                                                <button
                                                    type="button"
                                                    class="guide-link-button"
                                                    onClick={() => go("AdminGuideArticle", { articleId: article.id })}
                                                >
                                                    {article.title}
                                                </button>
                                            </li>
                                        ))}
                                    </ul>
                                </section>
                            ) : null}
                        </>
                    )}
                </div>
                <div class="guide-context-drawer__footer">
                    <button type="button" class="guide-primary-button" onClick={openFullGuide}>
                        {L("Open the whole guide", "افتح الدليل كاملاً")}
                    </button>
                    <small>{L("Opening help never closes or resets this form.", "فتح المساعدة لا يغلق هذا النموذج ولا يعيد ضبطه أبداً.")}</small>
                </div>
            </PgNavigationDrawer>
        );
    },
});

export default ContextHelpDrawer;
