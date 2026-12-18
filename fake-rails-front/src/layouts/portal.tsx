import { createSlot, ref, watch } from "vue";
import { dc } from "@/utils/dc";
import { useRoute, useRouter } from "vue-router";
import {
  PgAppBar,
  PgAppBarTitle,
  PgButton,
  PgDivider,
  PgIcon,
  PgList,
  PgListItem,
  PgListSubheader,
  PgMain,
  PgNavigationDrawer,
  PgPage as ScreenContainer,
  PgStatusBadge,
  PgThemeLanguageControls,
  useDisplay,
  useLocale,
} from "@pg/ui";
import { api, getUser, logoutSession, setUser, type TesterUser } from "@/utils/api";
import { onMounted } from "vue";

interface NavItem {
  to: string;
  labelKey: string;
  icon: string;
}

interface NavGroup {
  titleKey: string;
  items: NavItem[];
}

const NAV_GROUPS: NavGroup[] = [
  {
    titleKey: "Overview",
    items: [{ to: "/dashboard", labelKey: "Dashboard & readiness", icon: "mdi-view-dashboard-outline" }],
  },
  {
    titleKey: "Emulator",
    items: [
      { to: "/providers", labelKey: "Providers & docs", icon: "mdi-connection" },
      { to: "/merchants", labelKey: "Merchants & credentials", icon: "mdi-account-key-outline" },
      { to: "/transactions", labelKey: "Transactions", icon: "mdi-credit-card-sync-outline" },
      { to: "/accounts", labelKey: "Accounts & clearing", icon: "mdi-wallet-outline" },
    ],
  },
  {
    titleKey: "Behaviour",
    items: [
      { to: "/scenarios", labelKey: "Scenarios & chaos", icon: "mdi-tune-variant" },
      { to: "/webhooks", labelKey: "Webhooks", icon: "mdi-webhook" },
      { to: "/statements", labelKey: "Statements", icon: "mdi-file-chart-outline" },
    ],
  },
  {
    titleKey: "System",
    items: [
      { to: "/diagnostics", labelKey: "Diagnostics & health", icon: "mdi-heart-pulse" },
      { to: "/help", labelKey: "Help & glossary", icon: "mdi-help-circle-outline" },
    ],
  },
];

export const PortalLayout = dc(
  (_props, _expose, { slots }) => {
    const route = useRoute();
    const router = useRouter();
    const { t } = useLocale();
    const { mobile } = useDisplay();
    const drawerOpen = ref(false);
    const user = ref<TesterUser | null>(getUser());

    const logout = async () => {
      await logoutSession();
      void router.push("/login");
    };

    onMounted(async () => {
      try {
        const response = await api<{ user: TesterUser }>("/portal-api/auth/me");
        if (response?.user) {
          user.value = { ...(user.value ?? {}), ...response.user };
          setUser(user.value);
        }
      } catch {
        /* 401 redirects to login; transient failures keep the stored display user */
      }
    });

    watch(
      () => route.fullPath,
      () => {
        if (mobile.value) drawerOpen.value = false;
      },
    );

    const isActive = (to: string): boolean =>
      route.path === to || route.path.startsWith(`${to}/`) || (to === "/providers" && route.path.startsWith("/providers"));

    const environment = (): string => user.value?.environment || "SANDBOX";
    const initial = (): string => (user.value?.username || "T").slice(0, 1).toUpperCase();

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
          {mobile.value ? (
            <PgButton
              icon
              variant="text"
              ariaLabel={t("Toggle navigation")}
              aria-expanded={drawerOpen.value ? "true" : "false"}
              aria-controls="pg-navigation-drawer"
              onClick={() => (drawerOpen.value = !drawerOpen.value)}
            >
              <PgIcon icon={drawerOpen.value ? "mdi-menu-open" : "mdi-menu"} />
            </PgButton>
          ) : null}
          <PgAppBarTitle>{t("Fake Payment Rails")}</PgAppBarTitle>
          <div class="pg-spacer" />
          {!mobile.value ? (
            <PgStatusBadge
              status={environment()}
              label={environment()}
              toneOverride={environment().includes("PRODUCTION") ? "warning" : "info"}
              showDot={false}
              size="sm"
            />
          ) : null}
          <PgThemeLanguageControls compact />
          {!mobile.value && user.value?.username ? (
            <span class="fr-muted" style={{ fontSize: "12.5px", whiteSpace: "nowrap" }}>
              {user.value.username}
            </span>
          ) : null}
          <PgButton
            icon
            variant="text"
            ariaLabel={t("Logout")}
            title={t("Logout")}
            onClick={() => void logout()}
          >
            <PgIcon icon="mdi-logout" />
          </PgButton>
        </PgAppBar>

        <PgNavigationDrawer
          {...{ id: "pg-navigation-drawer" }}
          modelValue={mobile.value ? drawerOpen.value : true}
          onUpdate:modelValue={(value: boolean) => (drawerOpen.value = value)}
          permanent={!mobile.value}
          temporary={mobile.value}
          width={254}
          ariaLabel={t("Primary navigation")}
        >
          <div class="fr-shell-brand">
            <div class="fr-brand-mark" aria-hidden="true">
              <PgIcon icon="mdi-flask-outline" size={18} />
            </div>
            <div class="fr-brand-text">
              <span class="fr-brand-title">{t("Fake Payment Rails")}</span>
              <span class="fr-brand-meta">
                <span>{t("Tester console")}</span>
                <PgStatusBadge
                  status={environment()}
                  label={environment()}
                  toneOverride={environment().includes("PRODUCTION") ? "warning" : "info"}
                  showDot={false}
                  size="sm"
                />
              </span>
            </div>
          </div>
          <PgList density="compact" class="pg-nav">
            {NAV_GROUPS.map((group) => (
              <div key={`group-${group.titleKey}`}>
                <PgListSubheader class="fr-nav-group-title">
                  {t(group.titleKey)}
                </PgListSubheader>
                {group.items.map((item) => (
                  <PgListItem
                    key={item.to}
                    to={item.to}
                    prependIcon={item.icon}
                    title={t(item.labelKey)}
                    active={isActive(item.to)}
                    onClick={() => {
                      if (mobile.value) drawerOpen.value = false;
                    }}
                  />
                ))}
              </div>
            ))}
          </PgList>
          <div class="fr-shell-footer pg-drawer__footer">
            <div class="fr-user-row">
              <span class="fr-user-avatar" aria-hidden="true">
                {initial()}
              </span>
              <div class="fr-user-meta">
                <span class="fr-user-name">{user.value?.username || t("Tester")}</span>
                <span class="fr-user-sub">{environment()}</span>
              </div>
              <PgButton
                icon="mdi-logout"
                variant="text"
                size="sm"
                ariaLabel={t("Logout")}
                title={t("Logout")}
                onClick={() => void logout()}
              />
            </div>
            <PgDivider />
            <PgButton variant="outlined" size="sm" block prependIcon="mdi-book-open-page-variant-outline" to="/help">
              {t("Help & glossary")}
            </PgButton>
          </div>
        </PgNavigationDrawer>

        <PgMain id="pg-main-content">
          <ScreenContainer>{createSlot("default")}</ScreenContainer>
        </PgMain>
      </>
    );
  },
  { slots: ["default"] },
);

export default PortalLayout;
