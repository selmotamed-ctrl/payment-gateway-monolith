import { dc } from "@/utils/dc";
import { onMounted, ref } from "vue";
import {
  PgAlert,
  PgButton,
  PgCard,
  PgDescriptionList,
  PgMetricStrip,
  PgPageHeader,
  PgStatusBadge,
  PgText,
  useLocale,
} from "@pg/ui";
import PortalLayout from "@/layouts/portal";
import LiveTransactionFeed from "@/components/LiveTransactionFeed";
import { api, probeReadiness, type ReadinessProbe } from "@/utils/api";
import { describeError } from "@/utils/errors";
import { formatDateTime } from "@/utils/format";
import {
  formatLoopTick,
  readinessDetail,
  readinessLoopRows,
  readinessQueueRows,
  readinessStatus,
} from "@/utils/readiness";
import type { ProviderDescriptor, ReadyResponse, StatementRow, SummaryResponse, WebhookDelivery } from "@/types/api";

interface CheckRow {
  key: string;
  label: string;
  ok: boolean;
  ms: number;
  detail: string;
}

const DiagnosticsPage = dc(() => {
  const { t, current } = useLocale();
  const loading = ref(true);
  const checks = ref<CheckRow[]>([]);
  const ready = ref<ReadyResponse | null>(null);
  const readyProbe = ref<ReadinessProbe | null>(null);
  const providers = ref<ProviderDescriptor[]>([]);
  const plane = ref("");
  const storeMode = ref("");
  const schemaVersion = ref("");
  const latestEndpointCount = ref<number | null>(null);
  const transactionsTotal = ref(0);
  const accountsTotal = ref(0);
  const statementsCount = ref(0);
  const scenariosCount = ref(0);
  const deliveries = ref<WebhookDelivery[]>([]);
  const lastRefreshed = ref("");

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
    const readiness = await probeReadiness();
    readyProbe.value = readiness;
    ready.value = readiness.data;
    const results = await Promise.all([
      timed(t("Tester session"), () => api<{ user: { username: string; role?: string; environment?: string } }>("/portal-api/auth/me")),
      timed(t("Provider catalogue"), () => api<{ providers: ProviderDescriptor[]; plane: string; storeMode: string }>("/portal-api/providers")),
      timed(t("Transactions API"), () => api<SummaryResponse>("/portal-api/transactions/summary")),
      timed(t("Webhook deliveries"), () => api<{ deliveries: WebhookDelivery[] }>("/portal-api/webhooks")),
      timed(t("Accounts API"), () => api<{ accounts: unknown[]; total?: number }>("/portal-api/accounts?page=1&pageSize=1")),
      timed(t("Statements API"), () => api<{ statements: StatementRow[] }>("/portal-api/statements")),
      timed(t("Rail scenarios"), () => api<{ rails: unknown[]; scenarios: unknown[] }>("/portal-api/scenarios")),
    ]);
    const [sessionR, providerR, summaryR, webhookR, accountR, statementR, scenarioR] = results;
    if (providerR.ok && providerR.value) {
      providers.value = providerR.value.providers ?? [];
      plane.value = providerR.value.plane ?? "";
      storeMode.value = providerR.value.storeMode ?? "";
    }
    if (summaryR.ok && summaryR.value) {
      transactionsTotal.value = (summaryR.value.totals ?? []).reduce((sum, row) => sum + Number(row.count), 0);
    }
    if (webhookR.ok && webhookR.value) deliveries.value = webhookR.value.deliveries ?? [];
    if (accountR.ok && accountR.value) accountsTotal.value = Number(accountR.value.total ?? accountR.value.accounts?.length ?? 0);
    if (statementR.ok && statementR.value) statementsCount.value = statementR.value.statements?.length ?? 0;
    if (scenarioR.ok && scenarioR.value) scenariosCount.value = scenarioR.value.scenarios?.length ?? 0;
    if (providers.value.length > 0) {
      try {
        const detail = await api<{ provider: ProviderDescriptor }>(`/portal-api/providers/${encodeURIComponent(providers.value[0]!.gatewayCode)}`);
        schemaVersion.value = String(detail.provider?.latestSupportedSchema ?? "");
        latestEndpointCount.value = detail.provider?.endpoints?.length ?? null;
      } catch {
        schemaVersion.value = "";
      }
    }
    const session = sessionR.ok && sessionR.value ? sessionR.value.user : null;
    const readinessCheck: CheckRow = {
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
            ? `${session?.username ?? ""}${session?.role ? ` · ${session.role}` : ""}${session?.environment ? ` · ${session.environment}` : ""}`
            : index === 1
              ? `${providerR.value?.providers?.length ?? 0} ${t("providers")} · ${providerR.value?.storeMode ?? ""}`
              : index === 2
                ? `${transactionsTotal.value} ${t("transactions")}`
                : index === 3
                  ? `${webhookR.value?.deliveries?.length ?? 0} ${t("deliveries")}`
                  : index === 4
                    ? `${accountsTotal.value} ${t("accounts")}`
                    : index === 5
                      ? `${statementR.value?.statements?.length ?? 0} ${t("statements")}`
                      : `${scenarioR.value?.scenarios?.length ?? 0} ${t("scenarios")}`
          : result.detail,
      })),
    ];
    lastRefreshed.value = new Date().toISOString();
    loading.value = false;
  };

  onMounted(() => {
    void load();
  });

  const okCount = (): number => checks.value.filter((check) => check.ok).length;
  const allOk = (): boolean => checks.value.length > 0 && checks.value.every((check) => check.ok);
  const readinessText = (): string => {
    const probe = readyProbe.value;
    if (probe) return readinessDetail(probe);
    return ready.value ? readinessDetail({ data: ready.value, status: 503 }) : "";
  };
  const readinessHttpSuffix = (): string => {
    const status = readyProbe.value?.status;
    return status ? ` · HTTP ${status}` : "";
  };
  const countDeliveries = (state: string): number => deliveries.value.filter((item) => String(item.state).toUpperCase() === state).length;
  const metrics = () => [
    { key: "providers", label: t("Providers"), value: providers.value.length, icon: "mdi-connection" },
    { key: "transactions", label: t("Transactions"), value: transactionsTotal.value, icon: "mdi-credit-card-sync-outline" },
    { key: "accounts", label: t("Accounts"), value: accountsTotal.value, icon: "mdi-wallet-outline" },
    { key: "deliveries", label: t("Webhook deliveries"), value: deliveries.value.length, icon: "mdi-webhook" },
    { key: "statements", label: t("Statements"), value: statementsCount.value, icon: "mdi-file-chart-outline" },
    { key: "scenarios", label: t("Rail scenarios"), value: scenariosCount.value, icon: "mdi-tune-variant" },
  ];

  return () => (
    <PortalLayout>
      <PgPageHeader
        title={t("Diagnostics & health")}
        subtitle={t("Readiness checks, session diagnostics, schema/store metadata, queue totals and live wire telemetry.")}
        badge={allOk() ? "HEALTHY" : checks.value.length > 0 ? "DEGRADED" : "CHECKING"}
        badgeLabel={allOk() ? t("Healthy") : checks.value.length > 0 ? t("Degraded") : t("Checking")}
        badgeTone={allOk() ? "success" : checks.value.length > 0 ? "warning" : "info"}
        v-slots={{
          actions: () => (
            <PgButton variant="outlined" size="sm" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>
              {t("Run diagnostics")}
            </PgButton>
          ),
        }}
      />
      <div class="fr-page-section">
        <PgAlert tone="info" density="compact">
          {t("Prometheus metrics are exposed on the service's loopback metrics endpoint; this page reports live /ready state, schema, provider and queue diagnostics.")}
        </PgAlert>
        {ready.value && !ready.value.ready ? (
          <PgAlert tone="warning" title={t("Service not ready")} density="compact">
            {`${readinessText()}${readinessHttpSuffix()}`}
          </PgAlert>
        ) : null}
        <PgMetricStrip items={metrics()} loading={loading.value} />
        <PgCard
          title={t("Readiness checks")}
          subtitle={`${okCount()} / ${checks.value.length} ${t("checks passing")} · ${t("last refreshed")}: ${
            lastRefreshed.value ? formatDateTime(lastRefreshed.value, String(current?.value ?? "en")) : "—"
          }`}
          v-slots={{
            headerActions: () => (
              <PgStatusBadge
                status={allOk() ? "PASS" : "WARN"}
                label={allOk() ? t("All checks pass") : t("Attention needed")}
                toneOverride={allOk() ? "success" : "warning"}
                showDot={false}
                size="sm"
              />
            ),
          }}
        >
          {loading.value && checks.value.length === 0 ? (
            <PgText muted>{t("Running diagnostics…")}</PgText>
          ) : (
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
            </div>
          )}
        </PgCard>
        <div class="fr-grid fr-grid--wide">
          <PgCard title={t("Service & schema")}>
            <PgDescriptionList
              columns={2}
              items={[
                { label: t("Service"), value: ready.value?.service ?? "—", mono: true },
                { label: t("Readiness status"), value: readinessStatus(ready.value, readyProbe.value?.status), mono: true },
                { label: t("HTTP status"), value: readyProbe.value ? String(readyProbe.value.status) : "—", mono: true },
                { label: t("Ready"), value: ready.value ? (ready.value.ready ? t("Yes") : t("No")) : "—" },
                { label: t("Execution plane"), value: ready.value?.executionPlane || plane.value || "—", mono: true },
                { label: t("Store mode"), value: ready.value?.store?.mode || ready.value?.storeMode || storeMode.value || "—", mono: true },
                { label: t("Store engine"), value: ready.value?.store?.engine ?? "—", mono: true },
                { label: t("Store supported"), value: ready.value?.store?.supported === undefined ? "—" : ready.value.store.supported ? t("Yes") : t("No") },
                { label: t("Schema version"), value: String(ready.value?.store?.schemaVersion ?? ready.value?.schemaVersion ?? schemaVersion.value ?? "—"), mono: true },
                { label: t("Latest schema version"), value: String(ready.value?.store?.latestSchemaVersion ?? ready.value?.latestSchemaVersion ?? "—"), mono: true },
                { label: t("Provider auth required"), value: ready.value?.providerAuthRequired === true ? t("Yes") : ready.value?.providerAuthRequired === false ? t("No") : "—" },
                { label: t("Catalog"), value: [ready.value?.catalog?.engine, ready.value?.catalog?.migrationModel].filter(Boolean).join(" · ") || "—", mono: true },
                { label: t("Provider endpoints (first provider)"), value: latestEndpointCount.value !== null ? String(latestEndpointCount.value) : "—" },
              ] as any}
            />
          </PgCard>
          <PgCard title={t("Worker loops & queues")}>
            <PgDescriptionList
              columns={2}
              items={[
                ...readinessQueueRows(ready.value).map((row) => ({ label: t(row.key), value: String(row.value) })),
                ...readinessLoopRows(ready.value).map((row) => ({
                  label: t(row.key),
                  value: `${row.enabled ? t("Enabled") : t("Disabled")} · ${formatLoopTick(row)}`,
                })),
                { label: t("Metric rail requests"), value: String(ready.value?.metrics?.railRequests ?? "—") },
                { label: t("Metric socket resets"), value: String(ready.value?.metrics?.socketResets ?? "—") },
                { label: t("SSE clients"), value: String(ready.value?.metrics?.sseClients ?? "—") },
              ] as any}
            />
          </PgCard>
          <PgCard title={t("Queue & webhooks")}>
            <PgDescriptionList
              columns={2}
              items={[
                { label: t("Queued"), value: String(countDeliveries("QUEUED")) },
                { label: t("Sent"), value: String(countDeliveries("SENT")) },
                { label: t("Failed"), value: String(countDeliveries("FAILED")) },
                { label: t("Total deliveries"), value: String(deliveries.value.length) },
                { label: t("Rail scenarios"), value: String(scenariosCount.value) },
                { label: t("Statements"), value: String(statementsCount.value) },
              ] as any}
            />
            <PgAlert tone="info" density="compact">
              {t("Queue counts are read from /ready and the portal deliveries endpoint (most recent 500). Worker scheduling is owned by the Fake Rails service.")}
            </PgAlert>
          </PgCard>
          <PgCard title={t("SDK scripts")} subtitle={t("Drop-in hosted checkout scripts served by the Fake Rails service.")}>
            <div class="fr-page-section" style={{ gap: "10px" }}>
              <div class="fr-pill-row">
                <PgButton size="sm" variant="outlined" href="/sdk/moamalat-lightbox.js" target="_blank" prependIcon="mdi-code-json">
                  {t("Moamalat Lightbox SDK")}
                </PgButton>
                <PgButton size="sm" variant="outlined" href="/sdk/mpgs-session.js" target="_blank" prependIcon="mdi-code-json">
                  {t("MPGS Hosted Session SDK")}
                </PgButton>
              </div>
              <PgText type="caption" muted>
                {t("The scripts load hosted pages from the Fake Rails public origin; the checkout renderer allowlist governs embedding in the payer portal.")}
              </PgText>
            </div>
          </PgCard>
          <LiveTransactionFeed max={20} compact />
        </div>
      </div>
    </PortalLayout>
  );
});

export default DiagnosticsPage;
