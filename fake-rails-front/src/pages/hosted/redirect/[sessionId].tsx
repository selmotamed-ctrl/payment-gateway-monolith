import { dc } from "@/utils/dc";
import { onMounted, ref } from "vue";
import { useRoute } from "vue-router";
import {
  PgAlert,
  PgDivider,
  PgMonoRef,
  PgStatusBadge,
  TableRowActions,
  useLocale,
} from "@pg/ui";
import HostedLayout from "@/layouts/hosted";
import { api, HOSTED_ACTION_HEADER, withQuery } from "@/utils/api";
import { describeError } from "@/utils/errors";
import { isSafeRedirectUrl } from "@/utils/security";

interface HostedSession {
  action_token?: string;
  transaction: {
    id: string;
    rail_code: string;
    gateway_code: string;
    our_reference: string;
    provider_reference: string;
    normalized_amount_lyd: string;
    currency: string;
    status: string;
    return_url: string | null;
    cancel_url: string | null;
  };
  rail: { name: string; collectionModes: string[] } | null;
}

const HostedRedirectPage = dc(() => {
  const route = useRoute();
  const { t } = useLocale();
  const session = ref<HostedSession | null>(null);
  const error = ref("");
  const busy = ref(false);

  const hostedPlaneQuery = (): Record<string, string | undefined> => {
    const plane = route.query.plane ?? route.query.executionPlane ?? route.query.execution_plane;
    return { plane: typeof plane === "string" && plane.trim() ? plane.trim() : undefined };
  };

  const load = async () => {
    try {
      session.value = await api<HostedSession>(
        withQuery(
          `/portal-api/hosted/session/${encodeURIComponent(String(route.params.sessionId))}`,
          hostedPlaneQuery(),
        ),
      );
    } catch (caught) {
      error.value = describeError(caught, t) || t("Session not found");
    }
  };

  const act = async (action: string) => {
    busy.value = true;
    error.value = "";
    try {
      const result = await api<{ redirect_url: string }>(
        withQuery(
          `/portal-api/hosted/session/${encodeURIComponent(String(route.params.sessionId))}/action`,
          hostedPlaneQuery(),
        ),
        {
          method: "POST",
          body: { action },
          headers: session.value?.action_token ? { [HOSTED_ACTION_HEADER]: session.value.action_token } : {},
        },
      );
      if (result.redirect_url && isSafeRedirectUrl(result.redirect_url)) {
        window.location.assign(result.redirect_url);
      } else if (result.redirect_url) {
        error.value = t("Refusing to follow an unsafe redirect URL");
      } else {
        await load();
      }
    } catch (caught) {
      error.value = describeError(caught, t);
    } finally {
      busy.value = false;
    }
  };

  onMounted(load);

  return () => (
    <HostedLayout title={session.value?.rail?.name ?? t("Secure checkout")}>
      {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}
      {session.value ? (
        <div>
          <div class="d-flex justify-space-between align-center mb-1">
            <span>{t("Merchant reference")}</span>
            <PgMonoRef value={session.value.transaction.our_reference} />
          </div>
          <div class="d-flex justify-space-between mb-1">
            <span>{t("Amount")}</span>
            <strong class="pg-money pg-tabular">
              {session.value.transaction.normalized_amount_lyd} {session.value.transaction.currency}
            </strong>
          </div>
          <div class="d-flex justify-space-between align-center mb-3">
            <span>{t("Status")}</span>
            <PgStatusBadge status={session.value.transaction.status} />
          </div>
          <PgDivider class="mb-3" />
          <div class="text-caption text-medium-emphasis mb-2">
            {t("Tester controls (this page emulates the upstream gateway checkout)")}
          </div>
          <div class="d-flex justify-end">
            <TableRowActions
              primaryAction={{
                label: t("Approve and redirect"),
                icon: "mdi-check",
                loading: busy.value,
                onClick: () => act("APPROVE"),
              }}
              items={[
                { key: "tampered", label: t("Approve with tampered return URL"), icon: "mdi-link-variant", disabled: busy.value, onClick: () => act("APPROVE_TAMPERED") },
                { key: "drop", label: t("Browser return only — drop webhook"), icon: "mdi-web-off", disabled: busy.value, onClick: () => act("DROP_WEBHOOK") },
                { key: "abandon", label: t("Close tab or abandon — webhook in 30s"), icon: "mdi-timer-sand", disabled: busy.value, onClick: () => act("ABANDON") },
                { key: "decline", label: t("Decline (insufficient funds)"), icon: "mdi-credit-card-off-outline", danger: true, disabled: busy.value, dividerBefore: true, onClick: () => act("DECLINE") },
                { key: "cancel", label: t("Customer cancel"), icon: "mdi-close", disabled: busy.value, onClick: () => act("CANCEL") },
              ]}
            />
          </div>
        </div>
      ) : null}
    </HostedLayout>
  );
});

export default HostedRedirectPage;
