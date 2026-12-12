import { dc } from "@/utils/dc";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { RouterLink, RouterView } from "vue-router/experimental/vapor";
import { SandboxBanner } from "@/features/sandbox/SandboxBanner";
import {PgAlert, PgAppBar, PgAvatar, PgButton, PgDivider, PgIcon, PgList, PgListItem, PgListSubheader, PgMain, PgMenu, PgNavigationDrawer, PgProgressBar, FormModal, FormField, PgTextField} from "@pg/ui";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { useLocale } from "@/utils/vael-compat";
import { useDisplay } from "@/utils/vuetify-compat";
import LogoSvg from "@/assets/images/logo.svg";
import { hasOneOfAuthorities, logout, user } from "@/state/user";
import { routeLoading } from "@/state/route";
import { setLocale } from "@/plugins/localization";
import { showSnackBar } from "@/utils/snackBar";
import { GlobalSearchPalette } from "@/components/search/GlobalSearchPalette";
import {PgThemeMenu as ThemeMenu} from "@pg/ui";
import { clearGlobalSearchCache } from "@/components/search/api";
import type { NavigationSectionItem } from "@/components/search/localCommands";
import { searchGuide } from "@/content/guide/search";
import { ContextHelpDrawer } from "@/components/guide/ContextHelpDrawer";
import { GuideSearchPalette } from "@/components/guide/GuideSearchPalette";
import { SafeguardDialog } from "@/components/guide/SafeguardDialog";
import { useContextHelp } from "@/components/guide/useContextHelp";
import { useGuideSearchPalette } from "@/components/guide/useGuideSearchPalette";
import { routesAuthorities, routesRoles, useSections } from "./sections";
import {StatusBadge} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { appInfo, loadAppStatus } from "@/state/app";

const DefaultLayout = dc(() => {
    const { t, current: locale } = useLocale();
    const display = useDisplay();
    const route = useRoute();
    const sections = useSections();
    const { searchOpen: guideSearchOpen, openGuideSearch } = useGuideSearchPalette();
    const { open: contextHelpOpen, openContextHelp, closeContextHelp } = useContextHelp();
    const guideSearchTrigger = ref<HTMLButtonElement | null>(null);
    const globalSearchOpen = ref(false);
    const globalSearchFocusSignal = ref(0);
    const globalSearchTrigger = ref<HTMLButtonElement | null>(null);
    const isMacPlatform = /Mac|iPhone|iPad/i.test(navigator.platform || "");
    const searchShortcutLabel = isMacPlatform ? "⌘ K" : "Ctrl K";
    const searchShortcutAria = isMacPlatform ? "⌘K" : "Ctrl+K";
    const guideSearchShortcutLabel = isMacPlatform ? "⌘ ⇧ K" : "Ctrl Shift K";
    const passwordModalOpen = ref(false);
    const passwordForm = ref({ currentPassword: "", newPassword: "", confirmPassword: "" });
    const passwordSaving = ref(false);
    const passwordError = ref("");

    const openPasswordModal = () => {
        passwordForm.value = { currentPassword: "", newPassword: "", confirmPassword: "" };
        passwordError.value = "";
        passwordModalOpen.value = true;
    };

    const submitPasswordChange = async () => {
        passwordError.value = "";
        if (!passwordForm.value.currentPassword) {
            passwordError.value = t("Current password is required");
            return;
        }
        if (passwordForm.value.newPassword.length < 12) {
            passwordError.value = t("New password must be at least 12 characters");
            return;
        }
        if (passwordForm.value.newPassword !== passwordForm.value.confirmPassword) {
            passwordError.value = t("Passwords do not match");
            return;
        }
        passwordSaving.value = true;
        try {
            const resp = await api.post(urlsMap.authChangePassword, {
                currentPassword: passwordForm.value.currentPassword,
                newPassword: passwordForm.value.newPassword,
            });
            const payload = (resp.data?.data ?? resp.data ?? {}) as { loginRequired?: boolean };
            passwordModalOpen.value = false;
            showSnackBar({ type: "success", message: t("Password updated") });
            if (payload.loginRequired) {
                await logout();
            }
        } catch (err) {
            passwordError.value = extractApiErrorMessage(err);
        } finally {
            passwordSaving.value = false;
        }
    };
    const guideSearchShortcutAria = isMacPlatform ? "Meta+Shift+K" : "Control+Shift+K";
    const collapsedSections = ref<number[]>([]);

    const isSectionCollapsed = (index: number) => collapsedSections.value.includes(index);

    const toggleSection = (index: number) => {
        collapsedSections.value = isSectionCollapsed(index)
            ? collapsedSections.value.filter((entry) => entry !== index)
            : [...collapsedSections.value, index];
    };

    // A 280px permanent drawer needs room; below 960px it becomes temporary.
    const isCompact = computed(() => display.smAndDown.value);
    const drawerOpen = ref(!display.smAndDown.value);

    watch(
        () => isCompact.value,
        (compact) => {
            drawerOpen.value = !compact;
        },
    );

    // A temporary drawer must never survive a navigation.
    watch(
        () => route.fullPath,
        () => {
            if (isCompact.value) {
                drawerOpen.value = false;
            }
        },
    );

    const activeLabel = computed(() => {
        const targetName = route.meta.parentName ?? route.name;
        for (const section of sections.value) {
            for (const item of section.routes) {
                if (item.name === targetName) {
                    return item.label;
                }
            }
        }
        return "";
    });

    const displayName = computed(
        () => user.value?.userInfo?.name || user.value?.userInfo?.username || "User",
    );
    const role = computed(() => user.value?.userInfo?.role || "");
    const initial = computed(() => displayName.value.charAt(0).toUpperCase());
    const isMaker = computed(() => Boolean(user.value?.userInfo?.isMaker));
    const isChecker = computed(() => Boolean(user.value?.userInfo?.isChecker));
    const canViewLedger = computed(() => hasOneOfAuthorities(["profit.read", "liquidity.read"]));
    const navigationItems = computed<NavigationSectionItem[]>(() =>
        sections.value.map((section) => ({
            title: section.title,
            routes: section.routes.map((item) => ({
                title: item.label,
                routeName: item.name,
                icon: item.icon,
                sectionTitle: section.title,
            })),
        })),
    );
    const searchAccessContext = computed(() => ({
        role: String(user.value?.userInfo?.role ?? ""),
        authorities: new Set(
            Object.entries(user.value?.userInfo?.authoritiesMap ?? {})
                .filter(([, enabled]) => enabled === true)
                .map(([authority]) => authority),
        ),
        visibleRouteNames: new Set(
            sections.value.flatMap((section) => section.routes.map((item) => item.name)),
        ),
        routesAuthorities: routesAuthorities as unknown as Record<string, readonly string[] | null | undefined>,
        routesRoles: routesRoles as unknown as Record<string, readonly string[] | null | undefined>,
    }));
    const openGlobalSearch = () => {
        if (globalSearchOpen.value) {
            globalSearchFocusSignal.value += 1;
            return;
        }
        globalSearchOpen.value = true;
    };
    const ledgerInvariant = ref<{ drift: string; currency: string; ok: boolean } | null>(null);
    let invariantTimer: ReturnType<typeof setInterval> | undefined;
    const communicationMaintenance = computed(() => appInfo.value?.communication?.maintenance ?? null);
    const canConfigureCommunication = computed(() => hasOneOfAuthorities(["settings:read"]));

    const loadLedgerInvariant = async () => {
        if (!canViewLedger.value) return;
        try {
            const response = await api.get(urlsMap.financeInvariantCheck);
            const data = response.data?.data ?? response.data ?? {};
            ledgerInvariant.value = {
                drift: String(data.drift ?? "0"),
                currency: String(data.currency ?? "LYD"),
                ok: data.ok !== false,
            };
        } catch {
            ledgerInvariant.value = null;
        }
    };

    const breadcrumbs = computed(() => {
        const list: { label: string; to?: string }[] = [{ label: t("Payment Gateway"), to: "/" }];
        const parentName = route.meta.parentName ? String(route.meta.parentName) : "";
        if (parentName) {
            for (const section of sections.value) {
                const parent = section.routes.find((item) => item.name === parentName);
                if (parent) {
                    list.push({ label: parent.label, to: `/` });
                    break;
                }
            }
        }
        if (activeLabel.value && list[list.length - 1]?.label !== activeLabel.value) {
            list.push({ label: activeLabel.value });
        }
        return list;
    });

    const onGlobalKeydown = (event: KeyboardEvent) => {
        if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
            event.preventDefault();
            if (event.shiftKey) {
                openGuideSearch();
            } else {
                openGlobalSearch();
            }
        }
        if (event.key === "Escape") {
            if (globalSearchOpen.value) {
                globalSearchOpen.value = false;
            } else if (guideSearchOpen.value) {
                guideSearchOpen.value = false;
            } else if (contextHelpOpen.value) {
                closeContextHelp();
            }
        }
        const target = event.target as HTMLElement | null;
        const typing =
            target?.tagName === "INPUT" ||
            target?.tagName === "TEXTAREA" ||
            target?.tagName === "SELECT" ||
            target?.isContentEditable === true;
        if (!typing && !event.ctrlKey && !event.metaKey && !event.altKey && event.key === "?") {
            event.preventDefault();
            openContextHelp(String(route.meta.parentName ?? route.name ?? ""));
        }
    };

    onMounted(() => {
        clearGlobalSearchCache();
        window.addEventListener("keydown", onGlobalKeydown);
        void loadLedgerInvariant();
        void loadAppStatus();
        invariantTimer = setInterval(() => void loadLedgerInvariant(), 60_000);
    });
    onBeforeUnmount(() => {
        window.removeEventListener("keydown", onGlobalKeydown);
        if (invariantTimer) clearInterval(invariantTimer);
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
                    <span class="pg-app-bar__title">{activeLabel.value || t("Payment Gateway")}</span>
                </div>

                <nav class="pg-breadcrumb" aria-label={t("Breadcrumb")}>
                    {breadcrumbs.value.map((crumb, idx) => (
                        <span key={`${crumb.label}-${idx}`} class="pg-breadcrumb__item">
                            {idx > 0 && <span class="pg-breadcrumb__sep">/</span>}
                            {crumb.to ? <RouterLink to={crumb.to}>{crumb.label}</RouterLink> : <span>{crumb.label}</span>}
                        </span>
                    ))}
                </nav>

                <div class="pg-spacer" />

                {ledgerInvariant.value && (
                    <RouterLink
                        to="/finance/liquidity"
                        class="pg-invariant-pill"
                        title={t("Live ledger invariant drift")}
                    >
                        <span
                            class="pg-invariant-pill__dot"
                            style={{ background: ledgerInvariant.value.ok ? "var(--pg-status-success-dot)" : "var(--pg-status-danger-dot)" }}
                        />
                        <MoneyDisplay
                            amount={ledgerInvariant.value.drift}
                            currency={ledgerInvariant.value.currency}
                            size="sm"
                        />
                        <span>{t("Drift")}</span>
                    </RouterLink>
                )}

                <button
                    ref={globalSearchTrigger}
                    type="button"
                    class="pg-global-search-trigger"
                    aria-label={`${t("Search everything")} (${searchShortcutAria})`}
                    onClick={openGlobalSearch}
                >
                    <PgIcon icon="mdi-magnify" size={18} />
                    <span class="pg-global-search-trigger__label">{t("Search everything…")}</span>
                    <kbd class="pg-command-kbd">{searchShortcutLabel}</kbd>
                </button>

                <PgButton
                    variant="text"
                    prependIcon="mdi-help-circle-outline"
                    class="pg-help-btn"
                    aria-label={t("Help & SOP")}
                    onClick={() => openContextHelp(String(route.meta.parentName ?? route.name ?? ""))}
                >
                    <span class="pg-help-btn__label">{t("Help & SOP (?)")}</span>
                </PgButton>

                <ThemeMenu />

                <PgMenu location="bottom end">
                    {{
                        activator: ({ props }: any) => (
                            <PgButton
                                {...props}
                                icon
                                variant="text"
                                {...{
                                    "aria-label": `${t("Language")}: ${locale.value === "ar" ? "العربية" : "English"}`,
                                    "aria-haspopup": "menu",
                                }}
                            >
                                <PgIcon icon="mdi-translate" />
                            </PgButton>
                        ),
                        default: () => (
                            <PgList density="compact" class="pg-menu" {...{ role: "menu" }}>
                                <PgListItem
                                    title="العربية"
                                    prependIcon={locale.value === "ar" ? "mdi-check" : "mdi-web"}
                                    active={locale.value === "ar"}
                                    {...{ role: "menuitemradio", "aria-checked": locale.value === "ar" ? "true" : "false" }}
                                    onClick={() => setLocale("ar")}
                                />
                                <PgListItem
                                    title="English"
                                    prependIcon={locale.value === "en" ? "mdi-check" : "mdi-web"}
                                    active={locale.value === "en"}
                                    {...{ role: "menuitemradio", "aria-checked": locale.value === "en" ? "true" : "false" }}
                                    onClick={() => setLocale("en")}
                                />
                            </PgList>
                        ),
                    }}
                </PgMenu>

                <PgMenu location="bottom end">
                    {{
                        activator: ({ props }: any) => (
                            <PgButton {...props} variant="text" rounded="pill" class="pg-user-btn" aria-label={t("Account")} aria-haspopup="menu">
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
                                    title={t("Change password")}
                                    prependIcon="mdi-key-variant"
                                    {...{ role: "menuitem" }}
                                    onClick={openPasswordModal}
                                />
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
                            <span class="pg-drawer__subtitle">{t("Admin Back Office")}</span>
                            <StatusBadge
                                status="LAN"
                                label="LAN"
                                toneOverride="neutral"
                                showDot={false}
                                size="sm"
                            />
                        </span>
                    </div>
                </div>
                <div class="pg-drawer__search">
                    <button
                        ref={guideSearchTrigger}
                        type="button"
                        class="pg-search-pill"
                        aria-keyshortcuts={guideSearchShortcutAria}
                        onClick={openGuideSearch}
                    >
                        <PgIcon icon="mdi-book-search-outline" size={16} />
                        <span class="pg-search-pill__label">{t("Search guide…")}</span>
                        <span class="pg-search-pill__kbd">{guideSearchShortcutLabel}</span>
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
                                                route.name === item.name || route.meta.parentName === item.name
                                                    ? "pg-keycap-active"
                                                    : "",
                                            ]}
                                            active={route.name === item.name || route.meta.parentName === item.name}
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
                                {user.value?.userInfo?.email || user.value?.userInfo?.phone || role.value || t("Operator")}
                            </span>
                            <div class="pg-operator-card__meta">
                                <StatusBadge status={role.value || "OPERATOR"} label={role.value || t("Operator")} />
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
                <div class="pg-route-progress" role="status" aria-live="polite" aria-label={t("Loading page")}>
                    <PgProgressBar indeterminate color="primary" height={3} aria-hidden="true" />
                </div>
            )}
            <PgMain
                class="pg-main"
                {...{ id: "pg-main-content", "aria-busy": routeLoading.value ? "true" : "false" }}
            >
                {communicationMaintenance.value && canConfigureCommunication.value ? (
                    <div style={{ padding: "12px 24px 0" }}>
                        <PgAlert tone="warning" density="compact">
                            <div style={{ display: "flex", alignItems: "center", gap: "10px", flexWrap: "wrap" }}>
                                <span style={{ flex: 1 }}>
                                    {t("Email delivery is not configured. Merchant registration and sign-in are in maintenance.")}
                                </span>
                                <RouterLink to={{ name: "AdminPlatformSettings" }} style={{ fontWeight: 600 }}>
                                    {t("Configure communication")}
                                </RouterLink>
                            </div>
                        </PgAlert>
                    </div>
                ) : null}
                {route.meta.sandboxMirror ? (
                    <div style={{ padding: "16px 24px 0" }}>
                        <SandboxBanner subtitle="You are editing Sandbox data only. Live pages, money and reports are untouched." />
                    </div>
                ) : null}
                <RouterView />
            </PgMain>

            <GlobalSearchPalette
                modelValue={globalSearchOpen.value}
                onUpdate:modelValue={(value: boolean) => (globalSearchOpen.value = value)}
                locale={locale.value === "ar" ? "ar" : "en"}
                accessContext={searchAccessContext.value}
                navigationItems={navigationItems.value}
                searchGuideFn={(query: string) => searchGuide(query, 5)}
                triggerElement={globalSearchTrigger.value}
                focusSignal={globalSearchFocusSignal.value}
            />

            <GuideSearchPalette
                modelValue={guideSearchOpen.value}
                onUpdate:modelValue={(value: boolean) => (guideSearchOpen.value = value)}
                locale={locale.value === "ar" ? "ar" : "en"}
                triggerElement={guideSearchTrigger.value}
            />

            <ContextHelpDrawer />
            <SafeguardDialog />

            <FormModal
                modelValue={passwordModalOpen.value}
                onUpdate:modelValue={(value: boolean) => (passwordModalOpen.value = value)}
                title={t("Change password")}
                size="sm"
                loading={passwordSaving.value}
                errorMessage={passwordError.value}
                submitLabel={t("Update password")}
                onSubmit={() => void submitPasswordChange()}
            >
                <FormField label={t("Current password")} required>
                    <PgTextField
                        type="password"
                        modelValue={passwordForm.value.currentPassword}
                        onUpdate:modelValue={(v: string) => (passwordForm.value.currentPassword = v)}
                        hideDetails
                    />
                </FormField>
                <FormField label={t("New password")} hint={t("Minimum 12 characters")} required>
                    <PgTextField
                        type="password"
                        modelValue={passwordForm.value.newPassword}
                        onUpdate:modelValue={(v: string) => (passwordForm.value.newPassword = v)}
                        hideDetails
                    />
                </FormField>
                <FormField label={t("Confirm new password")} required>
                    <PgTextField
                        type="password"
                        modelValue={passwordForm.value.confirmPassword}
                        onUpdate:modelValue={(v: string) => (passwordForm.value.confirmPassword = v)}
                        hideDetails
                    />
                </FormField>
            </FormModal>
        </>
    );
});

export default DefaultLayout;
