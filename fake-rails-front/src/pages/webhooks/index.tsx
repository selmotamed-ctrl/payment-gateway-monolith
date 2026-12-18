import { dc } from "@/utils/dc";
import { computed, onMounted, ref } from "vue";
import { useRoute } from "vue-router";
import {
  PgAlert,
  PgAutocomplete,
  PgButton,
  PgCard,
  PgDescriptionList,
  PgDrawer,
  PgMetaPill,
  PgMetricStrip,
  PgPageHeader,
  PgStatusBadge,
  PgTable,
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
import WebhookDialog from "@/components/WebhookDialog";
import { api, withQuery } from "@/utils/api";
import { describeDeliveryState } from "@/utils/deliveries";
import { describeError } from "@/utils/errors";
import { formatDateTime, safeJsonParse } from "@/utils/format";
import { DELIVERY_STATE_KEYS } from "@/utils/labels";
import { PROVIDER_DOCS } from "@/utils/providerDocs";
import type { TransactionRow, WebhookDelivery } from "@/types/api";

const WebhooksPage = dc(() => {
  const route = useRoute();
  const { t, current } = useLocale();
  const deliveries = ref<WebhookDelivery[]>([]);
  const transactions = ref<TransactionRow[]>([]);
  const loading = ref(false);
  const error = ref("");
  const transactionFilter = ref(typeof route.query.transactionId === "string" ? route.query.transactionId : "");
  const stateFilter = ref("");
  const signatureFilter = ref("");

  const drawerOpen = ref(false);
  const selected = ref<WebhookDelivery | null>(null);
  const actionBusy = ref("");

  const composerOpen = ref(false);
  const composerTransactionId = ref("");

  const loadTransactions = async () => {
    try {
      const response = await api<{ rows: TransactionRow[] }>("/portal-api/transactions?limit=100");
      transactions.value = response.rows ?? [];
    } catch {
      /* composer still accepts a manually entered transaction through the filter */
    }
  };

  const loadDeliveries = async () => {
    loading.value = true;
    error.value = "";
    try {
      const path = withQuery("/portal-api/webhooks", {
        transactionId: transactionFilter.value.trim() || undefined,
      });
      const response = await api<{ deliveries: WebhookDelivery[] }>(path);
      deliveries.value = response.deliveries ?? [];
      if (selected.value) {
        const refreshed = deliveries.value.find((item) => item.id === selected.value?.id);
        if (refreshed) selected.value = refreshed;
      }
    } catch (caught) {
      error.value = describeError(caught, t);
    } finally {
      loading.value = false;
    }
  };

  onMounted(() => {
    void loadTransactions();
    void loadDeliveries();
  });

  const transactionOptions = computed(() =>
    transactions.value.map((transaction) => ({
      label: `${transaction.our_reference} · ${transaction.gateway_code} · ${transaction.status}`,
      value: transaction.id,
    })),
  );

  const stateOptions = computed(() => [
    { label: t("All delivery states"), value: "" },
    { label: t("Queued"), value: "QUEUED" },
    { label: t("Sent"), value: "SENT" },
    { label: t("Failed"), value: "FAILED" },
  ]);
  const signatureOptions = computed(() => [
    { label: t("All signatures"), value: "" },
    { label: t("Signature valid"), value: "valid" },
    { label: t("Signature tampered"), value: "invalid" },
  ]);

  const filteredDeliveries = computed(() =>
    deliveries.value.filter((delivery) => {
      if (stateFilter.value && String(delivery.state).toUpperCase() !== stateFilter.value) return false;
      const valid = Boolean(delivery.signature_valid);
      if (signatureFilter.value === "valid" && !valid) return false;
      if (signatureFilter.value === "invalid" && valid) return false;
      return true;
    }),
  );

  const metrics = () => [
    { key: "total", label: t("Deliveries"), value: deliveries.value.length, icon: "mdi-webhook" },
    { key: "queued", label: t("Queued"), value: deliveries.value.filter((item) => String(item.state).toUpperCase() === "QUEUED").length, icon: "mdi-clock-outline", tone: "warning" as const },
    { key: "sent", label: t("Sent"), value: deliveries.value.filter((item) => String(item.state).toUpperCase() === "SENT").length, icon: "mdi-send-check-outline", tone: "success" as const },
    { key: "failed", label: t("Failed"), value: deliveries.value.filter((item) => String(item.state).toUpperCase() === "FAILED").length, icon: "mdi-send-outline", tone: "danger" as const },
  ];

  const replay = async (delivery: WebhookDelivery, tamper: boolean) => {
    actionBusy.value = `${delivery.id}:${tamper ? "tamper" : "replay"}`;
    try {
      await api(`/portal-api/webhooks/${encodeURIComponent(delivery.id)}/replay${tamper ? "?tamper=true" : ""}`, {
        method: "POST",
        body: {},
      });
      showToast({ tone: "success", message: tamper ? t("Tampered replay queued") : t("Replay queued") });
      await loadDeliveries();
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    } finally {
      actionBusy.value = "";
    }
  };

  const sendNow = async (delivery: WebhookDelivery) => {
    actionBusy.value = `${delivery.id}:send`;
    try {
      const response = await api<{ delivery?: WebhookDelivery }>(
        `/portal-api/webhooks/${encodeURIComponent(delivery.id)}/send-now`,
        { method: "POST", body: {} },
      );
      const outcome = describeDeliveryState(response?.delivery ?? delivery);
      showToast({
        tone: outcome.tone,
        message: outcome.detail ? `${t(outcome.key)}: ${outcome.detail}` : t(outcome.key),
      });
      await loadDeliveries();
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    } finally {
      actionBusy.value = "";
    }
  };

  const inspect = (delivery: WebhookDelivery) => {
    selected.value = delivery;
    drawerOpen.value = true;
  };

  const composeFor = (transactionId?: string) => {
    composerTransactionId.value = transactionId || transactionFilter.value.trim() || transactions.value[0]?.id || "";
    composerOpen.value = true;
  };

  const applyTransactionFilter = () => {
    void loadDeliveries();
  };

  const parseHeaderObject = (raw: string): unknown => safeJsonParse(raw, raw);

  const subscriptions = computed(() => {
    const urls = new Map<string, number>();
    for (const transaction of transactions.value) {
      if (!transaction.webhook_url) continue;
      urls.set(transaction.webhook_url, (urls.get(transaction.webhook_url) ?? 0) + 1);
    }
    return [...urls.entries()].map(([url, count]) => ({ url, count }));
  });

  const deliveryHeaders: TableHeader<WebhookDelivery>[] = [
    {
      key: "id",
      label: "Delivery ID",
      Value: ({ row }) => <span class="fr-mono" title={row.id}>{row.id.slice(0, 12)}…</span>,
    },
    {
      key: "transaction_id",
      label: "Transaction",
      Value: ({ row }) => (
        <PgButton
          size="sm"
          variant="text"
          ariaLabel={t("Filter by this transaction")}
          title={row.transaction_id}
          onClick={() => {
            transactionFilter.value = row.transaction_id;
            void loadDeliveries();
          }}
        >
          <span class="fr-mono">{row.transaction_id.slice(0, 12)}…</span>
        </PgButton>
      ),
    },
    {
      key: "gateway_code",
      label: "Provider",
      Value: ({ row }) => <PgMetaPill label={row.gateway_code} tone="info" mono />,
    },
    {
      key: "state",
      label: "State",
      Value: ({ row }) => (
        <PgStatusBadge
          status={row.state}
          label={t(DELIVERY_STATE_KEYS[String(row.state).toUpperCase()] ?? row.state)}
          showDot={false}
          size="sm"
        />
      ),
    },
    {
      key: "signature_valid",
      label: "Signature",
      Value: ({ row }) => (
        <PgStatusBadge
          status={row.signature_valid ? "VALID" : "TAMPERED"}
          label={row.signature_valid ? t("Valid") : t("Tampered")}
          toneOverride={row.signature_valid ? "success" : "danger"}
          showDot={false}
          size="sm"
        />
      ),
    },
    {
      key: "attempt",
      label: "Attempt",
      Value: ({ row }) => <span class="pg-tabular">{`${row.attempt}/${row.max_attempts}`}</span>,
    },
    {
      key: "response_status",
      label: "Response",
      Value: ({ row }) => <span class="fr-mono">{row.response_status ?? "—"}</span>,
    },
    {
      key: "scheduled_for",
      label: "Scheduled",
      Value: ({ row }) => <span class="fr-mono">{formatDateTime(row.scheduled_for, String(current?.value ?? "en"))}</span>,
    },
    {
      key: "actions",
      label: "Actions",
      sortable: false,
      Value: ({ row }) => (
        <TableRowActions
          primaryAction={{
            label: t("Inspect"),
            icon: "mdi-eye-outline",
            onClick: () => inspect(row),
          }}
          items={[
            {
              key: "replay",
              label: t("Replay"),
              icon: "mdi-send-outline",
              disabled: actionBusy.value.startsWith(row.id),
              onClick: () => void replay(row, false),
            },
            {
              key: "tamper",
              label: t("Replay tampered"),
              icon: "mdi-call-split",
              disabled: actionBusy.value.startsWith(row.id),
              onClick: () => void replay(row, true),
            },
            {
              key: "send",
              label: t("Send now"),
              icon: "mdi-send-check-outline",
              dividerBefore: true,
              disabled: actionBusy.value.startsWith(row.id),
              onClick: () => void sendNow(row),
            },
          ]}
        />
      ),
    },
  ];

  const providerSignatureRows = computed(() =>
    PROVIDER_DOCS.map((provider) => ({
      code: provider.code,
      name: provider.displayName.en,
      algorithm: provider.webhookSigning.algorithm,
      header: provider.webhookSigning.signatureHeader,
      canonicalization: provider.webhookSigning.canonicalizationMode,
    })),
  );
  const signatureHeaders: TableHeader<any>[] = [
    { key: "code", label: "Provider", Value: ({ row }) => <PgMetaPill label={row.code} tone="info" mono /> },
    { key: "algorithm", label: "Algorithm", Value: ({ row }) => <span class="fr-mono">{row.algorithm || "—"}</span> },
    { key: "header", label: "Signature header", Value: ({ row }) => <span class="fr-mono">{row.header || "—"}</span> },
    { key: "canonicalization", label: "Canonicalization", Value: ({ row }) => <span class="fr-mono">{row.canonicalization || "—"}</span> },
  ];

  return () => (
    <PortalLayout>
      <PgPageHeader
        title={t("Webhooks")}
        subtitle={t("Inspect deliveries, replay or tamper signatures, send now, fire composed webhooks and review provider signing profiles.")}
        v-slots={{
          actions: () => (<>
              <PgButton variant="outlined" size="sm" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void loadDeliveries()}>
                {t("Refresh")}
              </PgButton>
              <PgButton variant="primary" size="sm" prependIcon="mdi-webhook" onClick={() => composeFor()}>
                {t("Compose webhook")}
              </PgButton>
            </>
          ),
        }}
      />
      <div class="fr-page-section">
        {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}
        <PgMetricStrip items={metrics()} loading={loading.value} />
        {deliveries.value.length >= 500 ? (
          <PgAlert tone="info" density="compact">
            {t("Showing the most recent 500 deliveries; older deliveries are not listed.")}
          </PgAlert>
        ) : null}
        <PgCard title={t("Webhook composer")} subtitle={t("Fire a synthetic provider webhook for a transaction, or open a dispute webhook.")}>
          <div class="fr-field-grid" style={{ alignItems: "end" }}>
            <div class="pg-field-wrapper">
              <label>{t("Transaction")}</label>
              <PgAutocomplete aria-label={t("Transaction")}
                density="compact"
                variant="outlined"
                hideDetails
                items={transactionOptions.value}
                modelValue={composerTransactionId.value}
                onUpdate:modelValue={(value: string) => {
                  composerTransactionId.value = value ?? "";
                }}
              />
            </div>
            <div class="pg-field-wrapper">
              <label>{t("Filter deliveries by transaction ID")}</label>
              <PgTextField aria-label={t("Filter deliveries by transaction ID")}
                density="compact"
                variant="outlined"
                hideDetails
                clearable
                placeholder={t("Transaction UUID")}
                modelValue={transactionFilter.value}
                onUpdate:modelValue={(value: string) => {
                  transactionFilter.value = value ?? "";
                }}
                onKeydown={(event: KeyboardEvent) => {
                  if (event.key === "Enter") applyTransactionFilter();
                }}
              />
            </div>
            <div class="d-flex flex-wrap ga-2">
              <PgButton variant="outlined" size="sm" prependIcon="mdi-filter-variant" onClick={applyTransactionFilter}>
                {t("Filter deliveries")}
              </PgButton>
              <PgButton
                variant="primary"
                size="sm"
                prependIcon="mdi-webhook"
                disabled={!composerTransactionId.value}
                onClick={() => composeFor(composerTransactionId.value)}
              >
                {t("Open composer")}
              </PgButton>
            </div>
          </div>
        </PgCard>
        <AppTable
          title={t("Webhook deliveries")}
          headers={deliveryHeaders}
          rows={filteredDeliveries.value}
          loading={loading.value}
          pageSize={15}
          searchable={false}
          onRefresh={() => void loadDeliveries()}
          emptyTitle={t("No webhook deliveries")}
          emptyDescription={t("Compose a webhook or trigger a payment action to queue deliveries.")}
          v-slots={{
            actions: () => (
              <>
                <PgAutocomplete
                  density="compact"
                  variant="outlined"
                  hideDetails
                  aria-label={t("Delivery status")}
                  items={stateOptions.value}
                  modelValue={stateFilter.value}
                  onUpdate:modelValue={(value: string) => {
                    stateFilter.value = value ?? "";
                  }}
                />
                <PgAutocomplete
                  density="compact"
                  variant="outlined"
                  hideDetails
                  aria-label={t("Signature")}
                  items={signatureOptions.value}
                  modelValue={signatureFilter.value}
                  onUpdate:modelValue={(value: string) => {
                    signatureFilter.value = value ?? "";
                  }}
                />
                {transactionFilter.value ? (
                  <PgButton size="sm" variant="text" onClick={() => { transactionFilter.value = ""; void loadDeliveries(); }}>
                    {t("Clear transaction filter")}
                  </PgButton>
                ) : null}
              </>
            ),
          }}
        />
        <PgCard title={t("Subscriptions & webhook targets")} subtitle={t("Webhook URLs configured on recent transactions and the server-side allowlist.")}>
          {subscriptions.value.length === 0 ? (
            <PgText muted>{t("No transaction webhook URLs in the recent sample. Deliveries fall back to the configured core inbound URL.")}</PgText>
          ) : (
            <div class="fr-page-section" style={{ gap: "8px" }}>
              {subscriptions.value.map((entry) => (
                <div key={entry.url} class="d-flex align-center justify-space-between ga-3 flex-wrap">
                  <span class="fr-mono fr-break">{entry.url}</span>
                  <PgMetaPill label={t("Transactions")} value={entry.count} tone="neutral" />
                </div>
              ))}
            </div>
          )}
          <PgAlert tone="info" density="compact">
            {t("The service accepts and sends webhook deliveries only to hosts on its allowlist (CORE_INBOUND_BASE_URL and FAKE_RAILS_WEBHOOK_ALLOWED_HOSTS). Redirects are not followed; tamper replay rewrites signature headers with a forged value for negative tests.")}
          </PgAlert>
        </PgCard>
        <PgCard title={t("Provider signature profiles")} subtitle={t("Signing algorithm and header declared by each provider contract.")} noPadding>
          <PgTable items={providerSignatureRows.value} headers={signatureHeaders} searchable={false} density="compact" />
        </PgCard>
      </div>

      <PgDrawer
        modelValue={drawerOpen.value}
        onUpdate:modelValue={(value: boolean) => (drawerOpen.value = value)}
        title={t("Webhook delivery detail")}
        subtitle={selected.value ? selected.value.id : ""}
        width={820}
        v-slots={{
          footer: () => (
            <>
              <PgButton variant="outlined" onClick={() => (drawerOpen.value = false)}>
                {t("Close")}
              </PgButton>
              {selected.value ? (
                <>
                  <PgButton
                    variant="outlined"
                    loading={actionBusy.value === `${selected.value.id}:replay`}
                    onClick={() => void replay(selected.value!, false)}
                  >
                    {t("Replay")}
                  </PgButton>
                  <PgButton
                    variant="outlined-warning"
                    loading={actionBusy.value === `${selected.value.id}:tamper`}
                    onClick={() => void replay(selected.value!, true)}
                  >
                    {t("Replay tampered")}
                  </PgButton>
                  <PgButton
                    variant="primary"
                    loading={actionBusy.value === `${selected.value.id}:send`}
                    onClick={() => void sendNow(selected.value!)}
                  >
                    {t("Send now")}
                  </PgButton>
                </>
              ) : null}
            </>
          ),
        }}
      >
        {selected.value ? (
          <div class="fr-page-section">
            <div class="fr-pill-row">
              <PgStatusBadge
                status={selected.value.state}
                label={t(DELIVERY_STATE_KEYS[String(selected.value.state).toUpperCase()] ?? selected.value.state)}
                showDot={false}
              />
              <PgStatusBadge
                status={selected.value.signature_valid ? "VALID" : "TAMPERED"}
                label={selected.value.signature_valid ? t("Signature valid") : t("Signature tampered")}
                toneOverride={selected.value.signature_valid ? "success" : "danger"}
                showDot={false}
              />
              <PgMetaPill label={t("Attempt")} value={`${selected.value.attempt}/${selected.value.max_attempts}`} />
              <PgMetaPill label={t("Response")} value={selected.value.response_status ?? "—"} />
            </div>
            <PgCard title={t("Delivery fields")}>
              <PgDescriptionList
                columns={2}
                items={[
                  { label: t("Delivery ID"), value: selected.value.id, mono: true },
                  { label: t("Transaction ID"), value: selected.value.transaction_id, mono: true },
                  { label: t("Provider"), value: selected.value.gateway_code, mono: true },
                  { label: t("Execution plane"), value: selected.value.execution_plane ?? "—", mono: true },
                  { label: t("URL"), value: selected.value.url, mono: true },
                  { label: t("Scheduled"), value: formatDateTime(selected.value.scheduled_for, String(current?.value ?? "en")) },
                  { label: t("Sent"), value: selected.value.sent_at ? formatDateTime(selected.value.sent_at, String(current?.value ?? "en")) : "—" },
                  { label: t("Created"), value: formatDateTime(selected.value.created_at, String(current?.value ?? "en")) },
                  { label: t("Error"), value: selected.value.error ?? "—" },
                ] as any}
              />
            </PgCard>
            {selected.value.error ? <PgAlert tone="danger">{selected.value.error}</PgAlert> : null}
            <PgCard title={t("Request headers")}>
              <JsonBlock value={parseHeaderObject(selected.value.request_headers_json)} maxHeight={220} />
            </PgCard>
            <PgCard title={t("Request body")}>
              <JsonBlock value={selected.value.request_body_raw} maxHeight={260} />
            </PgCard>
            <PgCard title={t("Response body")}>
              <JsonBlock value={selected.value.response_body_raw ?? ""} maxHeight={260} />
            </PgCard>
          </div>
        ) : null}
      </PgDrawer>

      <WebhookDialog
        modelValue={composerOpen.value}
        transactionId={composerTransactionId.value || null}
        transactionLabel={
          transactions.value.find((transaction) => transaction.id === composerTransactionId.value)?.our_reference ??
          composerTransactionId.value
        }
        onClose={() => (composerOpen.value = false)}
        onQueued={() => void loadDeliveries()}
      />
    </PortalLayout>
  );
});

export default WebhooksPage;
