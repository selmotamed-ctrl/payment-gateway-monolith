import { dc } from "@/utils/dc";
import { onMounted, ref } from "vue";
import {
  PgAlert,
  PgButton,
  PgCard,
  PgDescriptionList,
  PgDivider,
  PgMonoRef,
  PgPageHeader,
  PgRow,
  PgCol,
  PgStatusBadge,
  PgText,
  useLocale,
  showToast,
  PgMetricStrip,
} from "@pg/ui";
import PortalLayout from "@/layouts/portal";
import LiveTransactionFeed from "@/components/LiveTransactionFeed";
import { api, probeReadiness, type ReadinessProbe } from "@/utils/api";
import { describeError } from "@/utils/errors";
import { formatDateTime } from "@/utils/format";
import { statusLabelKey } from "@/utils/labels";
import {
  formatLoopTick,
  readinessDetail,
  readinessLoopRows,
  readinessStatus,
} from "@/utils/readiness";
import type { ProviderDescriptor, ReadyResponse, StatementRow, SummaryResponse, TransactionRow, WebhookDelivery } from "@/types/api";

interface ReadinessCheck {
  key: string;
  label: string;
  ok: boolean;
  ms: number;
  detail: string;
}

const DashboardPage = dc(() => {
  const { t, current } = useLocale();
  const summary = ref<SummaryResponse | null>(null);
  const providers = ref<ProviderDescriptor[]>([]);
  const deliveries = ref<WebhookDelivery[]>([]);
  const statements = ref<StatementRow[]>([]);
  const ready = ref<ReadyResponse | null>(null);
  const readyProbe = ref<ReadinessProbe | null>(null);
  const accountsTotal = ref<number | null>(null);
  const plane = ref("");
  const storeMode = ref("");
  const schemaVersion = ref<string | number>("");
  const checks = ref<ReadinessCheck[]>([]);
  const loading = ref(true);
  const error = ref("");
  const acting = ref<string | null>(null);

  const timed = async <T,>(label: string, fn: () => Promise<T>): Promise<{ label: string; ok: boolean; ms: number; value?: T; detail: string }> => {
    const started = performance.now();
    try {
      const value = await fn();
      return { label, ok: true, ms: Math.round(performance.now() - started), value, detail: "" };
    } catch (caught) {
      return { label, ok: false, ms: Math.round(performance.now() - started), detail: describeError(caught, t) };
    }
  };

  const load = async () => {
    loading.value = true;
    error.value = "";
    const readiness = await probeReadiness();
    readyProbe.value = readiness;
    ready.value = readiness.data;
    const results = await Promise.all([
      timed(t("Provider catalogue"), () => api<{ providers: ProviderDescriptor[]; plane: string; storeMode: string }>("/portal-api/providers")),
      timed(t("Transactions API"), () => api<SummaryResponse>("/portal-api/transactions/summary")),
      timed(t("Webhook queue"), () => api<{ deliveries: WebhookDelivery[] }>("/portal-api/webhooks")),
      timed(t("Accounts API"), () => api<{ accounts: unknown[]; total?: number }>("/portal-api/accounts?page=1&pageSize=1")),
      timed(t("Statements API"), () => api<{ statements: StatementRow[] }>("/portal-api/statements")),
    ]);
    const [providerResult, summaryResult, webhookResult, accountResult, statementResult] = results;
    if (providerResult.ok && providerResult.value) {
      providers.value = providerResult.value.providers ?? [];
      plane.value = providerResult.value.plane ?? "";
      storeMode.value = providerResult.value.storeMode ?? "";
    }
    if (summaryResult.ok && summaryResult.value) summary.value = summaryResult.value;
    if (webhookResult.ok && webhookResult.value) deliveries.value = webhookResult.value.deliveries ?? [];
    if (accountResult.ok && accountResult.value) accountsTotal.value = Number(accountResult.value.total ?? accountResult.value.accounts?.length ?? 0);
    if (statementResult.ok && statementResult.value) statements.value = statementResult.value.statements ?? [];
    if (providers.value.length > 0) {
      try {
        const detail = await api<{ provider: ProviderDescriptor }>(`/portal-api/providers/${encodeURIComponent(providers.value[0]!.gatewayCode)}`);
        schemaVersion.value = detail.provider?.latestSupportedSchema ?? "";
      } catch {
        schemaVersion.value = "";
      }
    }
    const readinessCheck: ReadinessCheck = {
      key: "readiness",
      label: t("Service readiness"),
      ok: readiness.ok,
      ms: readiness.ms,
      detail: readinessDetail(readiness),
    };
    checks.value = [
      readinessCheck,
      ...results.map((result, index) => ({
        key: `check-${index + 1}`,
        label: result.label,
        ok: result.ok,
        ms: result.ms,
        detail: result.ok
          ? index === 0
            ? `${providerResult.value?.providers?.length ?? 0} ${t("providers")}`
            : index === 1
              ? `${summaryTotals().reduce((sum, row) => sum + Number(row.count), 0)} ${t("transactions")}`
              : index === 2
                ? `${webhookResult.value?.deliveries?.length ?? 0} ${t("deliveries")}`
                : index === 3
                  ? `${accountResult.value?.total ?? 0} ${t("accounts")}`
                  : `${statementResult.value?.statements?.length ?? 0} ${t("statements")}`
          : result.detail,
      })),
    ];
    if (!summaryResult.ok && !providerResult.ok) error.value = summaryResult.detail || t("Could not load dashboard data");
    loading.value = false;
  };

  const summaryTotals = (): Array<{ status: string; count: number; amount: string }> => summary.value?.totals ?? [];

  const countFor = (statuses: string[]): number =>
    summaryTotals()
      .filter((row) => statuses.includes(String(row.status).toUpperCase()))
      .reduce((sum, row) => sum + Number(row.count), 0);

  const totalTransactions = (): number => summaryTotals().reduce((sum, row) => sum + Number(row.count), 0);
  const queuedDeliveries = (): number => deliveries.value.filter((row) => String(row.state).toUpperCase() === "QUEUED").length;
  const failedDeliveries = (): number => deliveries.value.filter((row) => String(row.state).toUpperCase() === "FAILED").length;

  const metrics = () => [
    { key: "transactions", label: t("Total transactions"), value: totalTransactions(), icon: "mdi-credit-card-sync-outline" },
    { key: "paid", label: t("Paid or succeeded"), value: countFor(["PAID", "SUCCEEDED", "CAPTURED"]), icon: "mdi-check-circle-outline", tone: "success" as const },
    { key: "pending", label: t("Awaiting action"), value: countFor(["INITIATED", "AWAITING_ACTION", "AWAITING_CUSTOMER"]), icon: "mdi-clock-outline", tone: "warning" as const },
    { key: "failed", label: t("Failed or cancelled"), value: countFor(["FAILED", "CANCELLED", "EXPIRED"]), icon: "mdi-close-circle-outline", tone: "danger" as const },
    { key: "providers", label: t("Providers"), value: providers.value.length, icon: "mdi-connection" },
  ];

  const okChecks = (): number => checks.value.filter((check) => check.ok).length;
  const overallOk = (): boolean => checks.value.length > 0 && checks.value.every((check) => check.ok);
  const readinessText = (): string =>
    readyProbe.value ? readinessDetail(readyProbe.value) : ready.value ? readinessDetail({ data: ready.value, status: 503 }) : "";

  const act = async (row: TransactionRow, action: string) => {
    acting.value = `${row.id}:${action}`;
    try {
      await api(`/portal-api/transactions/${encodeURIComponent(row.id)}/action`, { method: "POST", body: { action } });
      showToast({ tone: "success", message: t("Transaction action applied") });
      await load();
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    } finally {
      acting.value = null;
    }
  };

  const providerName = (railCode: string, gatewayCode?: string): string => {
    const found = providers.value.find((item) => item.railCode === railCode || item.gatewayCode === gatewayCode || item.gatewayCode === railCode);
    return found?.name ?? railCode;
  };

  const statusText = (status: string): string => {
    const key = statusLabelKey(status);
    return key ? t(key) : status;
  };

  onMounted(() => {
    void load();
  });

  return () => (
    <PortalLayout>
      <PgPageHeader
        title={t("Dashboard & readiness")}
        subtitle={t("Live readiness checks, pending payer actions, webhook backlog and the emulator wire feed.")}
        badge={overallOk() ? "READY" : checks.value.length > 0 ? "DEGRADED" : "CHECKING"}
        badgeLabel={overallOk() ? t("Ready") : checks.value.length > 0 ? t("Degraded") : t("Checking")}
        badgeTone={overallOk() ? "success" : checks.value.length > 0 ? "warning" : "info"}
        v-slots={{
          actions: () => (
            <PgButton variant="outlined" size="sm" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>
              {t("Refresh")}
            </PgButton>
          ),
        }}
      />
      <div class="fr-page-section">
        {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}
        {ready.value && !ready.value.ready ? (
          <PgAlert tone="warning" title={t("Service not ready")} density="compact">
            {readinessText()}
          </PgAlert>
        ) : null}
        <PgMetricStrip items={metrics()} loading={loading.value} ariaLabel={t("Tester console metrics")} />
        <PgRow>
          <PgCol cols={12} lg={7}>
            <LiveTransactionFeed max={60} />
          </PgCol>
          <PgCol cols={12} lg={5}>
            <PgCard
              title={t("Readiness checks")}
              subtitle={`${okChecks()} / ${checks.value.length} ${t("checks passing")}`}
              v-slots={{
                headerActions: () => (
                  <PgStatusBadge
                    status={overallOk() ? "PASS" : "WARN"}
                    label={overallOk() ? t("All checks pass") : t("Attention needed")}
                    toneOverride={overallOk() ? "success" : "warning"}
                    showDot={false}
                    size="sm"
                  />
                ),
              }}
            >
              <div class="fr-page-section" style={{ gap: "10px" }}>
                {checks.value.map((check) => (
                  <div key={check.key} class="d-flex align-center justify-space-between ga-3 flex-wrap">
                    <div class="d-flex align-center ga-2">
                      <PgStatusBadge
                        status={check.ok ? "OK" : "FAIL"}
                        label={check.ok ? t("Pass") : t("Fail")}
                        toneOverride={check.ok ? "success" : "danger"}
                        showDot={false}
                        size="sm"
                      />
                      <span style={{ fontWeight: 600 }}>{check.label}</span>
                    </div>
                    <div class="d-flex align-center ga-2">
                      <PgText type="caption" muted class="pg-tabular">{`${check.ms} ms`}</PgText>
                      <PgText type="caption" muted>{check.detail}</PgText>
                    </div>
                  </div>
                ))}
                {loading.value && checks.value.length === 0 ? (
                  <PgText muted>{t("Running readiness checks…")}</PgText>
                ) : null}
              </div>
            </PgCard>
          </PgCol>
        </PgRow>

        <PgRow>
          <PgCol cols={12} lg={7}>
            <PgCard
              title={t("Pending customer actions")}
              subtitle={t("Approve, amend or reject transactions waiting on a customer challenge.")}
              v-slots={{
                headerActions: () => (
                  <PgStatusBadge
                    status="PENDING"
                    label={String(summary.value?.pendingActions?.length ?? 0)}
                    toneOverride="warning"
                    showDot={false}
                    size="sm"
                  />
                ),
              }}
            >
              {(summary.value?.pendingActions ?? []).length === 0 ? (
                <PgText muted>{t("No pending OTP, QR, push or redirect actions.")}</PgText>
              ) : (
                <div class="fr-page-section" style={{ gap: "0" }}>
                  {(summary.value?.pendingActions ?? []).map((action, index) => (
                    <div key={action.id}>
                      {index > 0 ? <PgDivider /> : null}
                      <div class="fr-page-section" style={{ gap: "8px" }}>
                        <div class="d-flex align-center flex-wrap ga-2">
                          <PgStatusBadge status={action.rail_code} label={action.gateway_code || action.rail_code} toneOverride="neutral" showDot={false} size="sm" />
                          <PgMonoRef value={action.our_reference} />
                          <div style={{ flex: 1 }} />
                          <strong class="pg-money pg-tabular">
                            {action.normalized_amount_lyd} {action.currency || "LYD"}
                          </strong>
                        </div>
                        <div class="d-flex align-center flex-wrap ga-2">
                          <PgStatusBadge status={action.status} label={statusText(action.status)} size="sm" />
                          <PgText type="caption" muted>{`${t("Collection mode")}: ${action.collection_mode}`}</PgText>
                          {action.expected_otp ? (
                            <PgText type="caption" muted>
                              {t("Expected OTP")}: <span class="fr-code-inline">{action.expected_otp}</span>
                            </PgText>
                          ) : null}
                          <PgText type="caption" muted>
                            {formatDateTime(action.created_at, String(current?.value ?? "en"))}
                          </PgText>
                        </div>
                        <div class="d-flex align-center flex-wrap ga-2">
                          <PgButton
                            size="sm"
                            variant="primary"
                            prependIcon="mdi-check"
                            loading={acting.value === `${action.id}:APPROVE`}
                            onClick={() => void act(action, "APPROVE")}
                          >
                            {t("Approve")}
                          </PgButton>
                          <PgButton
                            size="sm"
                            variant="outlined"
                            loading={acting.value === `${action.id}:APPROVE_MISMATCH`}
                            onClick={() => void act(action, "APPROVE_MISMATCH")}
                          >
                            {t("Approve amount mismatch")}
                          </PgButton>
                          <PgButton
                            size="sm"
                            variant="outlined"
                            loading={acting.value === `${action.id}:APPROVE_LATE`}
                            onClick={() => void act(action, "APPROVE_LATE")}
                          >
                            {t("Approve late")}
                          </PgButton>
                          <PgButton
                            size="sm"
                            variant="outlined-danger"
                            prependIcon="mdi-close-circle-outline"
                            loading={acting.value === `${action.id}:REJECT`}
                            onClick={() => void act(action, "REJECT")}
                          >
                            {t("Reject")}
                          </PgButton>
                        </div>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </PgCard>
          </PgCol>
          <PgCol cols={12} lg={5}>
            <div class="fr-page-section">
              <PgCard title={t("Runtime & storage")}>
                <PgDescriptionList
                  columns={2}
                  items={[
                    { label: t("Status"), value: readinessStatus(ready.value, readyProbe.value?.status), mono: true },
                    { label: t("Ready"), value: ready.value ? (ready.value.ready ? t("Yes") : t("No")) : "—" },
                    { label: t("Execution plane"), value: ready.value?.executionPlane || plane.value || "—", mono: true },
                    { label: t("Store mode"), value: ready.value?.store?.mode || ready.value?.storeMode || storeMode.value || "—", mono: true },
                    { label: t("Schema version"), value: String(ready.value?.store?.schemaVersion ?? ready.value?.schemaVersion ?? schemaVersion.value ?? "—"), mono: true },
                    { label: t("Latest schema version"), value: String(ready.value?.store?.latestSchemaVersion ?? ready.value?.latestSchemaVersion ?? "—"), mono: true },
                    { label: t("Provider auth required"), value: ready.value?.providerAuthRequired === true ? t("Yes") : ready.value?.providerAuthRequired === false ? t("No") : "—" },
                    { label: t("Catalog"), value: [ready.value?.catalog?.engine, ready.value?.catalog?.migrationModel].filter(Boolean).join(" · ") || "—", mono: true },
                    { label: t("Accounts"), value: accountsTotal.value !== null ? String(accountsTotal.value) : "—" },
                    { label: t("Statements"), value: String(statements.value.length) },
                    { label: t("Queued webhooks"), value: String(ready.value?.queues?.webhooksQueued ?? queuedDeliveries()) },
                    { label: t("Failed webhooks"), value: String(ready.value?.queues?.webhooksFailed ?? failedDeliveries()) },
                    { label: t("Pending transactions"), value: String(ready.value?.queues?.pendingTransactions ?? "—") },
                    ...readinessLoopRows(ready.value).map((row) => ({
                      label: t(row.key),
                      value: formatLoopTick(row),
                    })),
                  ] as any}
                />
              </PgCard>
              <PgCard title={t("Provider traffic")} subtitle={t("Transactions by rail in this execution plane")}>
                {(summary.value?.rails ?? []).length === 0 ? (
                  <PgText muted>{t("No transactions recorded yet.")}</PgText>
                ) : (
                  <div class="fr-page-section" style={{ gap: "8px" }}>
                    {(summary.value?.rails ?? []).map((row) => (
                      <div key={row.rail_code} class="d-flex align-center justify-space-between ga-2">
                        <span>{providerName(row.rail_code)}</span>
                        <PgText type="caption" muted class="fr-mono">{row.rail_code}</PgText>
                        <PgStatusBadge status="COUNT" label={String(row.count)} toneOverride="neutral" showDot={false} size="sm" />
                      </div>
                    ))}
                  </div>
                )}
              </PgCard>
              <PgCard title={t("Quick links")}>
                <div class="d-flex flex-wrap ga-2">
                  <PgButton size="sm" variant="outlined" to="/providers" prependIcon="mdi-connection">{t("Providers & docs")}</PgButton>
                  <PgButton size="sm" variant="outlined" to="/merchants" prependIcon="mdi-account-key-outline">{t("Merchants & credentials")}</PgButton>
                  <PgButton size="sm" variant="outlined" to="/scenarios" prependIcon="mdi-tune-variant">{t("Scenarios & chaos")}</PgButton>
                  <PgButton size="sm" variant="outlined" to="/webhooks" prependIcon="mdi-webhook">{t("Webhooks")}</PgButton>
                  <PgButton size="sm" variant="outlined" to="/statements" prependIcon="mdi-file-chart-outline">{t("Statements")}</PgButton>
                  <PgButton size="sm" variant="outlined" to="/help" prependIcon="mdi-help-circle-outline">{t("Help & glossary")}</PgButton>
                </div>
              </PgCard>
            </div>
          </PgCol>
        </PgRow>
      </div>
    </PortalLayout>
  );
});

export default DashboardPage;
