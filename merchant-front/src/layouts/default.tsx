import { dc } from "@/utils/dc";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { RouterLink, RouterView } from "vue-router/experimental/vapor";
import { SandboxBanner } from "@/features/sandbox/SandboxBanner";
import {PgAppBar, PgAvatar, PgButton, PgConfirmDialog, PgDetailsDialog, PgDivider, PgIcon, PgList, PgListItem, PgListSubheader, PgMain, PgMenu, PgNavigationDrawer, PgProgressBar} from "@pg/ui";
import { confirmDialogInstance } from "@/utils/confirm";
import { detailsDialogRef } from "@/utils/showDetails/idnex";
import { printProvider, PrintProvider } from "@/utils/printJsx";
import { useLocale } from "@/utils/vael-compat";
import { useDisplay } from "@/utils/vuetify-compat";
import LogoSvg from "@/assets/images/logo.svg";
import { logout, user } from "@/state/user";
import { sandboxMode } from "@/state/sandbox";
import { setLocale } from "@/plugins/localization";
import { showSnackBar } from "@/utils/snackBar";
import { useSections } from "./sections";
import {StatusBadge} from "@pg/ui";
import {PgThemeMenu as ThemeMenu} from "@pg/ui";
import {
    GlobalGuideSearchModal,
    type MerchantGuideSearchEntry,
} from "@/components/guide/GlobalGuideSearchModal";
import { ContextualHelpDrawer } from "@/components/guide/ContextualHelpDrawer";

const DefaultLayout = dc(() => {
    const { t, current: locale } = useLocale();
    const display = useDisplay();
    const route = useRoute();
    const router = useRouter();
    const sections = useSections();
    const guideSearchOpen = ref(false);
    const helpDrawerOpen = ref(false);
    const routeLoading = ref(false);
    const collapsedSections = ref<number[]>([]);

    let removeBeforeEach: (() => void) | undefined;
    let removeAfterEach: (() => void) | undefined;
    let removeErrorHandler: (() => void) | undefined;

    const isSectionCollapsed = (index: number) => collapsedSections.value.includes(index);

    const toggleSection = (index: number) => {
        collapsedSections.value = isSectionCollapsed(index)
            ? collapsedSections.value.filter((entry) => entry !== index)
            : [...collapsedSections.value, index];
    };

    const isCompact = computed(() => display.smAndDown.value);
    const drawerOpen = ref(!display.smAndDown.value);

    watch(
        () => isCompact.value,
        (compact) => {
            drawerOpen.value = !compact;
        },
    );

    watch(
        () => route.fullPath,
        () => {
            if (isCompact.value) {
                drawerOpen.value = false;
            }
        },
    );

    const navItems = computed(() => sections.value.flatMap((section) => section.routes));
    const findNavItem = (name: unknown) => navItems.value.find((item) => item.name === String(name ?? ""));

    const activeNavItem = computed(() => {
        const parentName = route.meta.parentName ? String(route.meta.parentName) : "";
        if (parentName) {
            const parent = findNavItem(parentName);
            if (parent) {
                return parent;
            }
        }
        const exact = findNavItem(route.name);
        if (exact) {
            return exact;
        }
        let best: (typeof navItems.value)[number] | undefined;
        let bestLength = -1;
        for (const item of navItems.value) {
            const path = router.resolve({ name: item.name }).path.replace(/\/+$/, "");
            if (route.path === path || route.path.startsWith(`${path}/`)) {
                if (path.length > bestLength) {
                    best = item;
                    bestLength = path.length;
                }
            }
        }
        return best;
    });

    const routeTitle = computed(() => {
        const exact = findNavItem(route.name);
        if (exact) {
            return exact.label;
        }
        if (route.name === "PosScreen") {
            return t("POS Screen");
        }
        return "";
    });

    const activeLabel = computed(() => activeNavItem.value?.label ?? "");

    const displayName = computed(
        () => user.value?.userInfo?.name || user.value?.userInfo?.username || "User",
    );
    const role = computed(() => user.value?.userInfo?.role || "");
    const initial = computed(() => displayName.value.charAt(0).toUpperCase());
    const isMaker = computed(() => Boolean(user.value?.userInfo?.isMaker));
    const isChecker = computed(() => Boolean(user.value?.userInfo?.isChecker));

    const breadcrumbs = computed(() => {
        const list: { label: string; to?: string }[] = [{ label: t("Payment Gateway"), to: "/portal" }];
        const parentName = route.meta.parentName ? String(route.meta.parentName) : "";
        if (parentName) {
            const parent = findNavItem(parentName);
            if (parent) {
                list.push({ label: parent.label, to: router.resolve({ name: parent.name }).path });
            }
        } else if (activeNavItem.value && activeNavItem.value.name !== route.name) {
            list.push({
                label: activeNavItem.value.label,
                to: router.resolve({ name: activeNavItem.value.name }).path,
            });
        }
        const current = routeTitle.value || activeLabel.value;
        if (current && list[list.length - 1]?.label !== current) {
            list.push({ label: current });
        }
        return list;
    });

    const openGuideSearchEntry = (entry: MerchantGuideSearchEntry) => {
        guideSearchOpen.value = false;
        void router.push({ name: entry.routeName, query: { chapter: entry.id } });
    };

    const openFullGuide = () => {
        helpDrawerOpen.value = false;
        const developerRoute = route.name === "DeveloperTokens" || route.name === "Webhooks" || route.name === "MerchantDeveloperGuide";
        void router.push({ name: developerRoute ? "MerchantDeveloperGuide" : "MerchantGuide" });
    };

    const onGlobalKeydown = (event: KeyboardEvent) => {
        if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
            event.preventDefault();
            guideSearchOpen.value = true;
        }
        if (event.key === "Escape") {
            guideSearchOpen.value = false;
            helpDrawerOpen.value = false;
        }
        const target = event.target as HTMLElement | null;
        const typing =
            target?.tagName === "INPUT" ||
            target?.tagName === "TEXTAREA" ||
            target?.tagName === "SELECT" ||
            target?.isContentEditable === true;
        if (!typing && !event.ctrlKey && !event.metaKey && !event.altKey && event.key === "?") {
            event.preventDefault();
            helpDrawerOpen.value = true;
        }
    };

    onMounted(() => {
        window.addEventListener("keydown", onGlobalKeydown);
        removeBeforeEach = router.beforeEach(() => {
            routeLoading.value = true;
            return true;
        });
        removeAfterEach = router.afterEach(() => {
            routeLoading.value = false;
        });
        removeErrorHandler = router.onError(() => {
            routeLoading.value = false;
        });
    });

    onBeforeUnmount(() => {
        window.removeEventListener("keydown", onGlobalKeydown);
        removeBeforeEach?.();
        removeAfterEach?.();
        removeErrorHandler?.();
    });

    return () => (
        <>
            <a
                href="#pg-main-content"
                class="pg-skip-link"
                onClick={(event: MouseEvent) => {
                    event.preventDefault();
                    const main = document.getElementById("pg-main-content");
                    const heading = main?.querySelector<HTMLElement>("h1");
                    if (heading) {
                        heading.tabIndex = -1;
                        heading.focus({ preventScroll: true });
                    }
                    main?.scrollIntoView({ block: "start" });
                }}
            >
                {t("Skip to content")}
            </a>
            <PgAppBar>
                <PgButton
                    icon
                    variant="text"
                    aria-label={t("Toggle navigation")}
                    aria-expanded={drawerOpen.value ? "true" : "false"}
                    aria-controls="pg-navigation-drawer"
                    onClick={() => (drawerOpen.value = !drawerOpen.value)}
                >
                    <PgIcon icon={drawerOpen.value ? "mdi-menu-open" : "mdi-menu"} />
                </PgButton>

                <div class="pg-app-bar__brand">
                    <img src={LogoSvg} alt="" width={24} height={24} />
                    <span class="pg-app-bar__title">
                        {routeTitle.value || activeLabel.value || t("Payment Gateway")}
                    </span>
                </div>

                <nav class="pg-breadcrumb" aria-label={t("Breadcrumb")}>
                    {breadcrumbs.value.map((crumb, idx) => (
                        <span key={`${crumb.label}-${idx}`} class="pg-breadcrumb__item">
                            {idx > 0 && <span class="pg-breadcrumb__sep">/</span>}
                            {crumb.to ? (
                                <RouterLink to={crumb.to}>{crumb.label}</RouterLink>
                            ) : (
                                <span aria-current={idx === breadcrumbs.value.length - 1 ? "page" : undefined}>
                                    {crumb.label}
                                </span>
                            )}
                        </span>
                    ))}
                </nav>

                <div class="pg-spacer" />

                <PgButton
                    icon
                    variant="text"
                    size="small"
                    style={{ width: "32px", height: "32px" }}
                    aria-label={t("Search guide, rails, cases…")}
                    onClick={() => (guideSearchOpen.value = true)}
                >
                    <PgIcon icon="mdi-magnify" />
                </PgButton>

                <PgButton
                    variant="text"
                    size="small"
                    prependIcon="mdi-help-circle-outline"
                    class="pg-help-btn"
                    style={{ height: "32px" }}
                    aria-label={t("SOP & Help")}
                    onClick={() => (helpDrawerOpen.value = true)}
                >
                    <span class="pg-help-btn__label">{t("SOP & Help")}</span>
                </PgButton>

                <ThemeMenu />

                <div
                    role="group"
                    aria-label={t("Language")}
                    style={{ display: "inline-flex", alignItems: "center", gap: "2px" }}
                >
                    <PgButton
                        size="small"
                        variant="text"
                        style={{
                            width: "32px",
                            minWidth: "32px",
                            height: "32px",
                            padding: 0,
                            backgroundColor:
                                locale.value === "ar" ? "var(--pg-bg-surface-subtle)" : "transparent",
                        }}
                        aria-label="العربية"
                        aria-pressed={locale.value === "ar" ? "true" : "false"}
                        onClick={() => setLocale("ar")}
                    >
                        AR
                    </PgButton>
                    <PgButton
                        size="small"
                        variant="text"
                        style={{
                            width: "32px",
                            minWidth: "32px",
                            height: "32px",
                            padding: 0,
                            backgroundColor:
                                locale.value === "en" ? "var(--pg-bg-surface-subtle)" : "transparent",
                        }}
                        aria-label="English"
                        aria-pressed={locale.value === "en" ? "true" : "false"}
                        onClick={() => setLocale("en")}
                    >
                        EN
                    </PgButton>
                </div>

                <PgMenu location="bottom end">
                    {{
                        activator: ({ props }: any) => (
                            <PgButton
                                {...props}
                                variant="text"
                                rounded="pill"
                                class="pg-user-btn"
                                aria-label={t("Account")}
                                aria-haspopup="menu"
                            >
                                <PgAvatar size={30} class="pg-avatar">
                                    {initial.value}
                                </PgAvatar>
                                <span class="pg-user-btn__name">{displayName.value}</span>
                            </PgButton>
                        ),
                        default: () => (
                            <PgList density="compact" class="pg-menu" {...{ role: "menu" }}>
                                <PgListItem
                                    title={displayName.value}
                                    subtitle={role.value}
                                    prependIcon="mdi-account-circle-outline"
                                />
                                <PgDivider />
                                <PgListItem
                                    title={t("Logout")}
                                    prependIcon="mdi-logout"
                                    {...{ role: "menuitem" }}
                                    onClick={() => {
                                        showSnackBar({ type: "primary", message: t("Logout") });
                                        void logout();
                                    }}
                                />
                            </PgList>
                        ),
                    }}
                </PgMenu>
            </PgAppBar>

            <PgNavigationDrawer
                {...{ id: "pg-navigation-drawer" }}
                modelValue={drawerOpen.value}
                onUpdate:modelValue={(value: boolean) => (drawerOpen.value = value)}
                permanent={!isCompact.value}
                temporary={isCompact.value}
                width={248}
                color="surface"
                class="pg-drawer"
            >
                <div class="pg-drawer__brand">
                    <div class="pg-drawer__brand-mark">
                        <img src={LogoSvg} alt="" width={18} height={18} />
                    </div>
                    <div class="pg-drawer__brand-text">
                        <span class="pg-drawer__title">{t("Payment Gateway")}</span>
                        <span class="pg-drawer__meta">
                            <span class="pg-drawer__subtitle">{t("Merchant Portal")}</span>
                            {sandboxMode.value ? (
                                <StatusBadge
                                    status="SANDBOX"
                                    label="SANDBOX"
                                    toneOverride="warning"
                                    showDot={false}
                                    size="sm"
                                />
                            ) : (
                                <StatusBadge
                                    status="LIVE"
                                    label="LIVE"
                                    toneOverride="success"
                                    showDot={false}
                                    size="sm"
                                />
                            )}
                        </span>
                    </div>
                </div>
                <div class="pg-drawer__search">
                    <button type="button" class="pg-search-pill" onClick={() => (guideSearchOpen.value = true)}>
                        <PgIcon icon="mdi-magnify" size={16} />
                        <span class="pg-search-pill__label">{t("Search guide, rails, cases…")}</span>
                        <span class="pg-search-pill__kbd">Ctrl K</span>
                    </button>
                </div>
                <PgDivider />

                <ul class="pg-list pg-nav">
                    {sections.value.map((section, index) => {
                        const collapsed = isSectionCollapsed(index);
                        return (
                            <div key={`${section.title}-${index}`} class="pg-nav__group">
                                <div
                                    class="pg-nav__section-wrap"
                                    role="button"
                                    tabindex={0}
                                    aria-expanded={!collapsed}
                                    onClick={() => toggleSection(index)}
                                    onKeydown={(event: KeyboardEvent) => {
                                        if (event.key === "Enter" || event.key === " ") {
                                            event.preventDefault();
                                            toggleSection(index);
                                        }
                                    }}
                                >
                                    <PgListSubheader
                                        class={["pg-nav__section", { "pg-nav__section--collapsed": collapsed }]}
                                    >
                                        <span class="pg-nav__section-title">{section.title}</span>
                                        <PgIcon
                                            icon={collapsed ? "mdi-chevron-down" : "mdi-chevron-up"}
                                            size={18}
                                        />
                                    </PgListSubheader>
                                </div>
                                {!collapsed &&
                                    section.routes.map((item) => (
                                        <PgListItem
                                            key={item.name}
                                            to={{ name: item.name }}
                                            prependIcon={item.icon}
                                            title={item.label}
                                            rounded="md"
                                            class={[
                                                "pg-nav-item",
                                                activeNavItem.value?.name === item.name ? "pg-keycap-active" : "",
                                            ]}
                                            active={activeNavItem.value?.name === item.name}
                                        />
                                    ))}
                            </div>
                        );
                    })}
                </ul>

                <div class="pg-drawer__footer">
                    <div class="pg-operator-card">
                        <div class="pg-operator-card__avatar">{initial.value}</div>
                        <div class="pg-operator-card__identity">
                            <span class="pg-operator-card__name">{displayName.value}</span>
                            <span class="pg-operator-card__email">
                                {user.value?.userInfo?.email || user.value?.userInfo?.phone || role.value || t("Merchant")}
                            </span>
                            <div class="pg-operator-card__meta">
                                <StatusBadge status={role.value || "MERCHANT"} label={role.value || t("Merchant")} />
                                <span class="pg-operator-card__dot" title={t("Maker")} style={{ opacity: isMaker.value ? 1 : 0.25 }} />
                                <span class="pg-operator-card__dot pg-operator-card__dot--checker" title={t("Checker")} style={{ opacity: isChecker.value ? 1 : 0.25 }} />
                            </div>
                        </div>
                        <PgButton
                            icon="mdi-logout"
                            variant="text"
                            size="x-small"
                            aria-label={t("Logout")}
                            onClick={() => {
                                showSnackBar({ type: "primary", message: t("Logout") });
                                void logout();
                            }}
                        />
                    </div>
                </div>
            </PgNavigationDrawer>

            {routeLoading.value && (
                <div class="pg-route-progress" role="status" aria-live="polite" aria-label={t("Loading")}>
                    <PgProgressBar indeterminate color="primary" height={3} aria-hidden="true" />
                </div>
            )}
            <PgMain
                class="pg-main"
                {...{ id: "pg-main-content", "aria-busy": routeLoading.value ? "true" : "false" }}
            >
                {route.meta.sandboxMirror ? (
                    <div style={{ padding: "16px 24px 0" }}>
                        <SandboxBanner subtitle="You are editing Sandbox data only. Live pages, money and reports are untouched." />
                    </div>
                ) : null}
                <RouterView />
            </PgMain>

            <GlobalGuideSearchModal
                modelValue={guideSearchOpen.value}
                onUpdate:modelValue={(value: boolean) => (guideSearchOpen.value = value)}
                onSelect={openGuideSearchEntry}
            />

            <ContextualHelpDrawer
                modelValue={helpDrawerOpen.value}
                routeName={String(route.meta.parentName ?? route.name ?? "")}
                onUpdate:modelValue={(value: boolean) => (helpDrawerOpen.value = value)}
                onOpenFullGuide={openFullGuide}
            />

            {/* Portal-only global overlays: keeping them out of App.tsx means the public
                landing/auth chunks never download the dialog/field/date dependencies. */}
            <PrintProvider ref={(instance) => { printProvider.value = instance as any; }} />
            <PgConfirmDialog ref={(instance) => { confirmDialogInstance.value = instance as any; }} />
            <PgDetailsDialog
                ref={(instance) => {
                    if (instance) detailsDialogRef.value = instance as any;
                }}
            />
        </>
    );
});

export default DefaultLayout;