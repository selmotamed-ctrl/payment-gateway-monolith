import { dc } from "@/utils/dc";
import { computed, onMounted, ref } from "vue";
import {
  PgAlert,
  PgAutocomplete,
  PgButton,
  PgCard,
  PgDateInput,
  PgDescriptionList,
  PgDialog,
  PgDrawer,
  PgMetaPill,
  PgMetricStrip,
  PgPageHeader,
  PgSlider,
  PgStatusBadge,
  PgSwitch,
  PgText,
  PgTextField,
  TableRowActions,
  showToast,
  useLocale,
  type TableHeader,
} from "@pg/ui";
import PortalLayout from "@/layouts/portal";
import AppTable from "@/components/AppTable";
import JsonBlock from "@/components/JsonBlock";
import { api, generateStatement, triggerBlobDownload } from "@/utils/api";
import { describeError } from "@/utils/errors";
import {
  daysAgoIso,
  endOfDayIso,
  formatDate,
  formatDateTime,
  parseAnomalies,
  startOfDayIso,
  todayIso,
} from "@/utils/format";
import type { ProviderDescriptor, StatementRow } from "@/types/api";

const StatementsPage = dc(() => {
  const { t, current } = useLocale();
  const providers = ref<ProviderDescriptor[]>([]);
  const statements = ref<StatementRow[]>([]);
  const loading = ref(false);
  const error = ref("");
  const generating = ref(false);
  const generateError = ref("");
  const lastFetchedAt = ref("");
  const fetchError = ref("");

  const gatewayCode = ref("");
  const from = ref(daysAgoIso(30));
  const to = ref(todayIso());
  const format = ref("csv");
  const merchantId = ref("");
  const currency = ref("LYD");
  const feeVariancePercent = ref(0);
  const feeVarianceAmount = ref("0.15");
  const omitOne = ref(false);
  const addUnrecorded = ref(false);

  const previewOpen = ref(false);
  const preview = ref<{ id: string; gatewayCode: string; from: string; to: string; lines: Array<Record<string, unknown>> } | null>(null);
  const detail = ref<StatementRow | null>(null);
  const detailOpen = ref(false);

  const listProviderFilter = ref("");
  const listCurrencyFilter = ref("");

  const load = async () => {
    loading.value = true;
    error.value = "";
    fetchError.value = "";
    try {
      const response = await api<{ statements: StatementRow[] }>("/portal-api/statements");
      statements.value = response.statements ?? [];
      lastFetchedAt.value = new Date().toISOString();
    } catch (caught) {
      fetchError.value = describeError(caught, t);
      error.value = fetchError.value;
    } finally {
      loading.value = false;
    }
  };

  const loadProviders = async () => {
    try {
      const response = await api<{ providers: ProviderDescriptor[] }>("/portal-api/providers");
      providers.value = response.providers ?? [];
      if (!gatewayCode.value && providers.value.length > 0) gatewayCode.value = providers.value[0]!.gatewayCode;
    } catch {
      /* the gateway list is optional for listing statements */
    }
  };

  onMounted(() => {
    void loadProviders();
    void load();
  });

  const gatewayOptions = computed(() =>
    providers.value.map((provider) => ({
      label: `${provider.name} · ${provider.gatewayCode}`,
      value: provider.gatewayCode,
    })),
  );
  const gatewayFilterOptions = computed(() => [
    { label: t("All gateways"), value: "" },
    ...providers.value.map((provider) => ({
      label: `${provider.name} · ${provider.gatewayCode}`,
      value: provider.gatewayCode,
    })),
  ]);
  const formatOptions = ["csv", "json", "xlsx"];
  const currencyOptions = ["LYD", "USD", "EUR", "GBP"];
  const currencyFilterOptions = computed(() => [
    { label: t("All currencies"), value: "" },
    ...currencyOptions.map((code) => ({ label: code, value: code })),
  ]);

  const filteredStatements = computed(() =>
    statements.value.filter((row) => {
      if (listProviderFilter.value && row.gateway_code !== listProviderFilter.value) return false;
      if (listCurrencyFilter.value && (row.currency || "LYD") !== listCurrencyFilter.value) return false;
      return true;
    }),
  );

  const metrics = () => [
    { key: "statements", label: t("Stored statements"), value: statements.value.length, icon: "mdi-file-chart-outline" },
    { key: "gateways", label: t("Providers available"), value: providers.value.length, icon: "mdi-connection" },
    { key: "currencies", label: t("Currencies"), value: new Set(statements.value.map((row) => row.currency || "LYD")).size, icon: "mdi-cash-multiple" },
    { key: "last", label: t("Last fetched"), value: lastFetchedAt.value ? formatDateTime(lastFetchedAt.value, String(current?.value ?? "en")) : "—", icon: "mdi-clock-outline" },
  ];

  const buildRequest = (overrides: Record<string, unknown> = {}) => ({
    gatewayCode: gatewayCode.value,
    from: startOfDayIso(from.value),
    to: endOfDayIso(to.value),
    format: format.value,
    ...(merchantId.value.trim() ? { merchantId: merchantId.value.trim() } : {}),
    ...(currency.value ? { currency: currency.value } : {}),
    anomalies: {
      feeVariancePercent: feeVariancePercent.value,
      feeVarianceAmount: Number(feeVarianceAmount.value) || 0.15,
      omitOne: omitOne.value,
      addUnrecorded: addUnrecorded.value,
    },
    ...overrides,
  });

  const filterJsonLines = (lines: Array<Record<string, unknown>>): Array<Record<string, unknown>> => {
    if (!currency.value) return lines;
    return lines.filter((line) => !line.currency || line.currency === currency.value);
  };

  const generate = async () => {
    if (generating.value) return;
    generateError.value = "";
    if (!gatewayCode.value) {
      generateError.value = t("Choose a gateway provider first");
      return;
    }
    if (from.value && to.value && from.value > to.value) {
      generateError.value = t("From date must be before To date");
      return;
    }
    generating.value = true;
    try {
      const result = await generateStatement(buildRequest() as any);
      if (result.kind === "json" && result.json) {
        const filtered = filterJsonLines(result.json.lines ?? []);
        const payload = { ...result.json, lines: filtered };
        preview.value = payload;
        previewOpen.value = true;
        triggerBlobDownload(
          new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" }),
          `${gatewayCode.value}-statement.json`,
        );
        showToast({ tone: "success", message: `${t("Statement generated")}: ${filtered.length}` });
      } else if (result.blob) {
        triggerBlobDownload(result.blob, result.filename ?? `${gatewayCode.value}-statement.${format.value}`);
        showToast({ tone: "success", message: t("Statement downloaded") });
      }
      await load();
    } catch (caught) {
      generateError.value = describeError(caught, t);
    } finally {
      generating.value = false;
    }
  };

  const downloadAgain = async (row: StatementRow) => {
    try {
      const anomalies = parseAnomalies(row.anomaly_json);
      const result = await generateStatement({
        gatewayCode: row.gateway_code,
        from: row.window_start,
        to: row.window_end,
        format: row.format,
        currency: row.currency || "LYD",
        anomalies: {
          feeVariancePercent: Number(anomalies.feeVariancePercent) || 0,
          feeVarianceAmount: Number(anomalies.feeVarianceAmount) || 0.15,
          omitOne: Boolean(anomalies.omitOne),
          addUnrecorded: Boolean(anomalies.addUnrecorded),
        },
      });
      if (result.kind === "json") {
        const payload = result.json!;
        triggerBlobDownload(new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" }), `${row.gateway_code}-statement.json`);
      } else if (result.blob) {
        triggerBlobDownload(result.blob, result.filename ?? `${row.gateway_code}-statement.${row.format}`);
      }
      showToast({ tone: "success", message: t("Statement downloaded") });
      await load();
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    }
  };

  const inspect = (row: StatementRow) => {
    detail.value = row;
    detailOpen.value = true;
  };

  const anomalySummary = (row: StatementRow): string => {
    const anomalies = parseAnomalies(row.anomaly_json);
    const parts: string[] = [];
    if (Number(anomalies.feeVariancePercent) > 0) parts.push(`${t("Fee variance")}: ${anomalies.feeVariancePercent}%`);
    if (anomalies.omitOne) parts.push(t("Omit one"));
    if (anomalies.addUnrecorded) parts.push(t("Add unrecorded"));
    return parts.join(" · ") || t("None");
  };

  const headers: TableHeader<StatementRow>[] = [
    {
      key: "gateway_code",
      label: "Gateway",
      Value: ({ row }) => <PgMetaPill label={row.gateway_code} tone="info" mono />,
    },
    {
      key: "format",
      label: "Format",
      Value: ({ row }) => <PgStatusBadge status={String(row.format).toUpperCase()} label={String(row.format).toUpperCase()} toneOverride="neutral" showDot={false} size="sm" />,
    },
    { key: "currency", label: "Currency", Value: ({ row }) => <span class="fr-mono">{row.currency || "LYD"}</span> },
    { key: "row_count", label: "Rows", Value: ({ row }) => <span class="pg-tabular">{row.row_count}</span> },
    {
      key: "window",
      label: "Window",
      Value: ({ row }) => <span class="fr-mono">{`${formatDate(row.window_start)} → ${formatDate(row.window_end)}`}</span>,
    },
    {
      key: "anomaly_json",
      label: "Anomalies",
      sortable: false,
      Value: ({ row }) => <PgText type="caption" muted>{anomalySummary(row)}</PgText>,
    },
    {
      key: "created_at",
      label: "Created",
      Value: ({ row }) => <span class="fr-mono">{formatDateTime(row.created_at, String(current?.value ?? "en"))}</span>,
    },
    {
      key: "status",
      label: "Delivery status",
      Value: ({ row }) => <PgStatusBadge status="AVAILABLE" label={row.created_at ? t("Available") : t("Missing")} toneOverride={row.created_at ? "success" : "danger"} showDot={false} size="sm" />,
    },
    {
      key: "actions",
      label: "Actions",
      sortable: false,
      Value: ({ row }) => (
        <TableRowActions
          primaryAction={{
            label: t("Download again"),
            icon: "mdi-download",
            onClick: () => void downloadAgain(row),
          }}
          items={[
            {
              key: "inspect",
              label: t("Inspect"),
              icon: "mdi-eye-outline",
              onClick: () => inspect(row),
            },
          ]}
        />
      ),
    },
  ];

  return () => (
    <PortalLayout>
      <PgPageHeader
        title={t("Statements")}
        subtitle={t("Generate provider settlement statements with controlled anomalies, download CSV, JSON or XLSX and track stored statements.")}
        v-slots={{
          actions: () => (<PgButton variant="outlined" size="sm" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>
              {t("Fetch statements")}
            </PgButton>
          ),
        }}
      />
      <div class="fr-page-section">
        {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}
        <PgMetricStrip items={metrics()} loading={loading.value} />
        <PgCard
          title={t("Settlement statement generator")}
          subtitle={t("Build a gateway statement for a provider and date window using canonical gateway codes.")}
        >
          <div class="fr-page-section">
            {generateError.value ? <PgAlert tone="danger">{generateError.value}</PgAlert> : null}
            <div class="fr-field-grid">
              <div class="pg-field-wrapper">
                <label>{t("Provider / gateway code")}</label>
                <PgAutocomplete aria-label={t("Provider / gateway code")}
                  density="compact"
                  variant="outlined"
                  hideDetails
                  items={gatewayOptions.value}
                  modelValue={gatewayCode.value}
                  onUpdate:modelValue={(value: string) => {
                    gatewayCode.value = value ?? "";
                  }}
                />
              </div>
              <div class="pg-field-wrapper">
                <label>{t("From")}</label>
                <PgDateInput aria-label={t("From")}
                  density="compact"
                  hideDetails
                  modelValue={from.value}
                  onUpdate:modelValue={(value: string) => {
                    from.value = value ?? "";
                  }}
                />
              </div>
              <div class="pg-field-wrapper">
                <label>{t("To")}</label>
                <PgDateInput aria-label={t("To")}
                  density="compact"
                  hideDetails
                  modelValue={to.value}
                  onUpdate:modelValue={(value: string) => {
                    to.value = value ?? "";
                  }}
                />
              </div>
              <div class="pg-field-wrapper">
                <label>{t("Format")}</label>
                <PgAutocomplete aria-label={t("Format")}
                  density="compact"
                  variant="outlined"
                  hideDetails
                  items={formatOptions.map((value) => ({ label: value.toUpperCase(), value }))}
                  modelValue={format.value}
                  onUpdate:modelValue={(value: string) => {
                    format.value = value ?? "csv";
                  }}
                />
              </div>
              <div class="pg-field-wrapper">
                <label>{t("Merchant ID (optional)")}</label>
                <PgTextField aria-label={t("Merchant ID (optional)")}
                  density="compact"
                  variant="outlined"
                  hideDetails
                  clearable
                  placeholder={t("Simulated merchant UUID")}
                  modelValue={merchantId.value}
                  onUpdate:modelValue={(value: string) => {
                    merchantId.value = value ?? "";
                  }}
                />
              </div>
              <div class="pg-field-wrapper">
                <label>{t("Currency")}</label>
                <PgAutocomplete aria-label={t("Currency")}
                  density="compact"
                  variant="outlined"
                  hideDetails
                  items={currencyOptions.map((code) => ({ label: code, value: code }))}
                  modelValue={currency.value}
                  onUpdate:modelValue={(value: string) => {
                    currency.value = value ?? "LYD";
                  }}
                />
              </div>
            </div>
            <div class="pg-field-wrapper">
              <label>{`${t("Fee variance percent")}: ${feeVariancePercent.value}%`}</label>
              <div class="d-flex align-center ga-3 flex-wrap">
                <PgSlider
                  class="flex-grow-1"
                  modelValue={feeVariancePercent.value}
                  min={0}
                  max={100}
                  step={5}
                  hideDetails
                  onUpdate:modelValue={(value: number) => {
                    feeVariancePercent.value = value;
                  }}
                />
                <div style={{ width: "150px" }}>
                  <PgTextField
                    type="number"
                    density="compact"
                    variant="outlined"
                    hideDetails
                    placeholder={t("Variance amount")}
                    modelValue={feeVarianceAmount.value}
                    onUpdate:modelValue={(value: string) => {
                      feeVarianceAmount.value = value ?? "";
                    }}
                  />
                </div>
              </div>
            </div>
            <div class="d-flex flex-wrap align-center ga-4">
              <PgSwitch
                label={t("Omit one transaction (MISSING_AT_GATEWAY)")}
                modelValue={omitOne.value}
                onUpdate:modelValue={(value: boolean) => {
                  omitOne.value = value === true;
                }}
              />
              <PgSwitch
                label={t("Add one unrecorded transaction (MISSING_LOCALLY)")}
                modelValue={addUnrecorded.value}
                onUpdate:modelValue={(value: boolean) => {
                  addUnrecorded.value = value === true;
                }}
              />
            </div>
            <div class="d-flex justify-end">
              <PgButton variant="primary" prependIcon="mdi-download" loading={generating.value} onClick={() => void generate()}>
                {format.value === "json" ? t("Generate & preview JSON") : t("Generate & download")}
              </PgButton>
            </div>
          </div>
        </PgCard>

        <PgCard title={t("Statement delivery & fetch status")} subtitle={t("Stored statements are generated on demand; the latest list fetch is shown here.")}>
          <div class="fr-pill-row">
            <PgStatusBadge
              status={fetchError.value ? "FAILED" : "OK"}
              label={fetchError.value ? t("Fetch failed") : t("Fetch succeeded")}
              toneOverride={fetchError.value ? "danger" : "success"}
              showDot={false}
              size="sm"
            />
            <PgMetaPill label={t("Stored statements")} value={statements.value.length} />
            <PgMetaPill label={t("Last fetched")} value={lastFetchedAt.value ? formatDateTime(lastFetchedAt.value, String(current?.value ?? "en")) : "—"} />
            {fetchError.value ? <PgText type="caption" class="fr-muted">{fetchError.value}</PgText> : null}
          </div>
        </PgCard>

        <AppTable
          title={t("Recent statements")}
          headers={headers}
          rows={filteredStatements.value}
          loading={loading.value}
          pageSize={10}
          searchable={false}
          onRefresh={() => void load()}
          emptyTitle={t("No statements yet")}
          emptyDescription={t("Generate a provider settlement statement to populate this list.")}
          v-slots={{
            actions: () => (
              <>
                <PgAutocomplete
                  density="compact"
                  variant="outlined"
                  hideDetails
                  aria-label={t("Gateway")}
                  items={gatewayFilterOptions.value}
                  modelValue={listProviderFilter.value}
                  onUpdate:modelValue={(value: string) => {
                    listProviderFilter.value = value ?? "";
                  }}
                />
                <PgAutocomplete
                  density="compact"
                  variant="outlined"
                  hideDetails
                  aria-label={t("Currency")}
                  items={currencyFilterOptions.value}
                  modelValue={listCurrencyFilter.value}
                  onUpdate:modelValue={(value: string) => {
                    listCurrencyFilter.value = value ?? "";
                  }}
                />
              </>
            ),
          }}
        />
      </div>

      <PgDialog
        modelValue={previewOpen.value}
        onUpdate:modelValue={(value: boolean) => (previewOpen.value = value)}
        title={t("Statement JSON preview")}
        subtitle={preview.value ? `${preview.value.gatewayCode} · ${preview.value.lines.length} ${t("lines")}` : ""}
        size="lg"
        v-slots={{
          footer: () => (
            <>
              <PgButton
                variant="outlined"
                prependIcon="mdi-download"
                disabled={!preview.value}
                onClick={() => {
                  if (!preview.value) return;
                  triggerBlobDownload(
                    new Blob([JSON.stringify(preview.value, null, 2)], { type: "application/json" }),
                    `${preview.value.gatewayCode}-statement.json`,
                  );
                }}
              >
                {t("Download JSON")}
              </PgButton>
              <PgButton variant="primary" onClick={() => (previewOpen.value = false)}>
                {t("Close")}
              </PgButton>
            </>
          ),
        }}
      >
        {preview.value ? (
          <div class="fr-page-section">
            <PgDescriptionList
              columns={2}
              items={[
                { label: t("Statement ID"), value: preview.value.id, mono: true },
                { label: t("Gateway"), value: preview.value.gatewayCode, mono: true },
                { label: t("From"), value: formatDateTime(preview.value.from, String(current?.value ?? "en")) },
                { label: t("To"), value: formatDateTime(preview.value.to, String(current?.value ?? "en")) },
              ] as any}
            />
            {preview.value.lines.length === 0 ? (
              <PgText muted>{t("No settled lines matched this provider, window and currency.")}</PgText>
            ) : (
              <div class="table-wrapper" style={{ overflowX: "auto" }}>
                <table class="pg-unified-table">
                  <thead>
                    <tr>
                      <th>{t("Provider reference")}</th>
                      <th>{t("Reference")}</th>
                      <th>{t("Amount")}</th>
                      <th>{t("Fee")}</th>
                      <th>{t("Currency")}</th>
                      <th>{t("Status")}</th>
                      <th>{t("Settled at")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {preview.value.lines.map((line, index) => (
                      <tr key={`${String(line.provider_reference ?? index)}`} class="table-data-row">
                        <td><span class="fr-mono">{String(line.provider_reference ?? "")}</span></td>
                        <td><span class="fr-mono">{String(line.our_reference ?? "")}</span></td>
                        <td><span class="pg-money pg-tabular">{String(line.amount ?? "")}</span></td>
                        <td><span class="pg-money pg-tabular">{String(line.fee ?? "")}</span></td>
                        <td><span class="fr-mono">{String(line.currency ?? "")}</span></td>
                        <td><PgStatusBadge status={String(line.status ?? "")} label={String(line.status ?? "")} showDot={false} size="sm" /></td>
                        <td><span class="fr-mono">{String(line.settled_at ?? "")}</span></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        ) : null}
      </PgDialog>

      <PgDrawer
        modelValue={detailOpen.value}
        onUpdate:modelValue={(value: boolean) => (detailOpen.value = value)}
        title={t("Statement detail")}
        subtitle={detail.value?.id ?? ""}
        width={700}
        v-slots={{
          footer: () => (
            <>
              <PgButton variant="outlined" onClick={() => (detailOpen.value = false)}>
                {t("Close")}
              </PgButton>
              {detail.value ? (
                <PgButton variant="primary" prependIcon="mdi-download" onClick={() => void downloadAgain(detail.value!)}>
                  {t("Download again")}
                </PgButton>
              ) : null}
            </>
          ),
        }}
      >
        {detail.value ? (
          <div class="fr-page-section">
            <PgDescriptionList
              items={[
                { label: t("Statement ID"), value: detail.value.id, mono: true },
                { label: t("Gateway"), value: detail.value.gateway_code, mono: true },
                { label: t("Format"), value: detail.value.format, mono: true },
                { label: t("Currency"), value: detail.value.currency || "LYD", mono: true },
                { label: t("Rows"), value: String(detail.value.row_count) },
                { label: t("Window start"), value: formatDateTime(detail.value.window_start, String(current?.value ?? "en")) },
                { label: t("Window end"), value: formatDateTime(detail.value.window_end, String(current?.value ?? "en")) },
                { label: t("Created"), value: formatDateTime(detail.value.created_at, String(current?.value ?? "en")) },
                { label: t("Delivery status"), value: t("Available") },
              ] as any}
            />
            <PgCard title={t("Anomalies")}>
              <JsonBlock value={detail.value.anomaly_json} maxHeight={220} />
            </PgCard>
          </div>
        ) : null}
      </PgDrawer>
    </PortalLayout>
  );
});

export default StatementsPage;
