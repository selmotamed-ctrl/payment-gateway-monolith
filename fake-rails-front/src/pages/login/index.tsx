import { dc } from "@/utils/dc";
import { ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import {
  PgAlert,
  PgButton,
  PgCard,
  PgIcon,
  PgStatusBadge,
  PgTextField,
  PgThemeLanguageControls,
  useLocale,
} from "@pg/ui";
import { api, setCsrfToken, setUser, type TesterUser } from "@/utils/api";
import { describeError } from "@/utils/errors";
import { isSafeInternalRedirect } from "@/utils/security";

const LoginPage = dc(() => {
  const router = useRouter();
  const route = useRoute();
  const { t } = useLocale();
  const username = ref("tester_admin");
  const password = ref("");
  const error = ref("");
  const loading = ref(false);

  const submit = async () => {
    if (loading.value) return;
    error.value = "";
    if (!username.value.trim() || !password.value) {
      error.value = t("Enter your tester username and password");
      return;
    }
    loading.value = true;
    try {
      const result = await api<{
        csrfToken?: string;
        csrf_token?: string;
        user: TesterUser;
      }>("/portal-api/auth/login", {
        method: "POST",
        body: { username: username.value.trim(), password: password.value },
        skipAuthRedirect: true,
      });
      // The server sets the revocable HttpOnly session cookie; the browser only stores the
      // non-secret display user and the CSRF double-submit token.
      setCsrfToken(result.csrfToken ?? result.csrf_token ?? "");
      setUser(result.user);
      const redirect = isSafeInternalRedirect(route.query.redirect) ?? "/dashboard";
      await router.push(redirect);
    } catch (caught) {
      error.value = describeError(caught, t);
    } finally {
      loading.value = false;
    }
  };

  return () => (
    <div class="pg-hosted">
      <div class="pg-hosted__card fr-login-wrap">
        <div class="d-flex align-center justify-space-between ga-2 mb-4">
          <div class="d-flex align-center ga-2">
            <div class="fr-brand-mark" aria-hidden="true">
              <PgIcon icon="mdi-flask-outline" size={18} />
            </div>
            <div>
              <div class="fr-brand-title">{t("Fake Payment Rails")}</div>
              <div class="fr-brand-meta">{t("Tester console")}</div>
            </div>
          </div>
          <PgThemeLanguageControls compact />
        </div>
        <PgCard
          title={t("Sign in to the tester portal")}
          subtitle={t("Emulated rails, accounts, webhooks, statements and diagnostics.")}
        >
          <div class="fr-page-section" style={{ gap: "14px" }}>
            {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}
            <div class="pg-field-wrapper">
              <label>{t("Username")}</label>
              <PgTextField aria-label={t("Username")}
                density="compact"
                variant="outlined"
                hideDetails
                autocomplete="username"
                modelValue={username.value}
                onUpdate:modelValue={(value: string) => {
                  username.value = value;
                }}
              />
            </div>
            <div class="pg-field-wrapper">
              <label>{t("Password")}</label>
              <PgTextField aria-label={t("Password")}
                type="password"
                density="compact"
                variant="outlined"
                hideDetails
                autocomplete="current-password"
                modelValue={password.value}
                onUpdate:modelValue={(value: string) => {
                  password.value = value;
                }}
                onKeydown={(event: KeyboardEvent) => {
                  if (event.key === "Enter") void submit();
                }}
              />
            </div>
            <PgButton block variant="primary" loading={loading.value} disabled={loading.value} onClick={submit}>
              {t("Sign in")}
            </PgButton>
            <div class="d-flex align-center flex-wrap ga-2">
              <PgStatusBadge status="EMULATOR" label={t("Emulated provider tester")} toneOverride="info" showDot={false} size="sm" />
              <PgStatusBadge status="SANDBOX" label={t("No real money moves")} toneOverride="warning" showDot={false} size="sm" />
            </div>
            <p class="fr-muted" style={{ margin: 0, fontSize: "12px", lineHeight: 1.5 }}>
              {t("Use the tester credentials configured for this Fake Rails service. The portal and control plane are never used by Live production providers.")}
            </p>
          </div>
        </PgCard>
      </div>
    </div>
  );
});

export default LoginPage;
