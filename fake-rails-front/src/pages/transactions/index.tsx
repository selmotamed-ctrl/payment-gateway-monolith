import { dc } from "@/utils/dc";
import { computed, onMounted, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import {
  PgAlert,
  PgAutocomplete,
  PgButton,
  PgCard,
  PgDateInput,
  PgDescriptionList,
  PgDivider,
  PgDrawer,
  PgMetaPill,
  PgMonoRef,
  PgPageHeader,
  PgSegmentedTabs,
  PgStatusBadge,
  PgTextField,
  PgText,
  TableRowActions,
  copyToClipboard,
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
import {
  daysAgoIso,
  endOfDayIso,
  formatDateTime,
  isOpenStatus,
  prettyJson,
  safeJsonParse,
  startOfDayIso,
  todayIso,
} from "@/utils/format";
import {
  FAILURE_MODES,
  FAILURE_MODE_KEYS,
  FAILURE_PHASES,
  FAILURE_PHASE_KEYS,
  statusLabelKey,
} from "@/utils/labels";
import type { ProviderDescriptor, StepEvent, TransactionRow, WebhookDelivery } from "@/types/api";

interface TransactionDetail {
  transaction: TransactionRow;
  events: StepEvent[];
  deliveries: WebhookDelivery[];
}

interface HostedSession {
  transaction: TransactionRow;
  rail: Record<string, unknown> | null;
  action_token?: string;
}

interface CheckoutHelper {
  activeAttemptSecrets: {
    ourReference?: string;
    providerReference?: string;
    expectedOtp?: string | null;
    collectionMode?: string;
    boundAccountIdentifier?: string | null;
    boundAccountBalanceAfterHoldLyd?: string | null;
    heldAmountLyd?: string | null;
    canSimulateMobilePushOrQrApproval?: boolean;
    qrPayload?: string | null;
    deepLinkUrl?: string | null;
    redirectUrl?: string | null;
    expiresAt?: string | null;
    recentWireEvents?: Array<Record<string, unknown>>;
  } | null;
}

const DETAIL_TABS = [
  { value: "overview", labelKey: "Overview", icon: "mdi-information-outline" },
  { value: "wire", labelKey: "Wire logs", icon: "mdi-code-json" },
  { value: "webhooks", labelKey: "Webhooks", icon: "mdi-webhook" },
  { value: "hosted", labelKey: "Hosted & helper", icon: "mdi-open-in-new" },
];

const TransactionsPage = dc(() => {
  const route = useRoute();
  const router = useRouter();
  const { t, current } = useLocale();

  const providers = ref<ProviderDescriptor[]>([]);
  const plane = ref("");
  const rows = ref<TransactionRow[]>([]);
  const total = ref(0);
  const loading = ref(false);
  const error = ref("");
  const page = ref(1);
  const pageSize = 25;

  const reference = ref("");
  const gatewayCode = ref("");
  const railCode = ref("");
  const status = ref("");
  const from = ref(daysAgoIso(30));
  const to = ref(todayIso());

  const drawerOpen = ref(false);
  const detailTab = ref("overview");
  const detailLoading = ref(false);
  const detailError = ref("");
  const detail = ref<TransactionDetail | null>(null);
  const hostedLoading = ref(false);
  const hostedError = ref("");
  const hostedSession = ref<HostedSession | null>(null);
  const helper = ref<CheckoutHelper | null>(null);
  const actionBusy = ref("");
  const forcePhase = ref("SUBMIT");
  const forceMode = ref("TERMINAL_DECLINE_INSUFFICIENT_FUNDS");
  const refundAmount = ref("");
  let detailSeq = 0;

  const webhookOpen = ref(false);
  const webhookTransaction = ref<TransactionRow | null>(null);

  const loadProviders = async () => {
    try {
      const response = await api<{ providers: ProviderDescriptor[]; plane?: string }>("/portal-api/providers");
      providers.value = response.providers ?? [];
      plane.value = response.plane ?? "";
    } catch {
      /* filter options stay empty; table still works */
    }
  };

  const load = async (nextPage = page.value) => {
    loading.value = true;
    error.value = "";
    page.value = nextPage;
    try {
      const query = withQuery("/portal-api/transactions", {
        gatewayCode: gatewayCode.value || undefined,
        railCode: railCode.value || undefined,
        status: status.value || undefined,
        reference: reference.value.trim() || undefined,
        from: startOfDayIso(from.value),
        to: endOfDayIso(to.value),
        limit: pageSize,
        offset: Math.max(0, (nextPage - 1) * pageSize),
      });
      const response = await api<{ total: number; rows: TransactionRow[] }>(query);
      rows.value = response.rows ?? [];
      total.value = Number(response.total ?? rows.value.length);
    } catch (caught) {
      error.value = describeError(caught, t);
    } finally {
      loading.value = false;
    }
  };

  const applyFilters = () => {
    void load(1);
  };

  const resetFilters = () => {
    reference.value = "";
    gatewayCode.value = "";
    railCode.value = "";
    status.value = "";
    from.value = daysAgoIso(30);
    to.value = todayIso();
    void load(1);
  };

  const loadDetail = async (id: string) => {
    const seq = ++detailSeq;
    detailLoading.value = true;
    detailError.value = "";
    try {
      const response = await api<TransactionDetail>(`/portal-api/transactions/${encodeURIComponent(id)}`);
      if (seq !== detailSeq) return;
      detail.value = response;
    } catch (caught) {
      if (seq !== detailSeq) return;
      detailError.value = describeError(caught, t);
    } finally {
      if (seq === detailSeq) detailLoading.value = false;
    }
  };

  const loadHosted = async () => {
    const transaction = detail.value?.transaction;
    if (!transaction) return;
    hostedLoading.value = true;
    hostedError.value = "";
    try {
      const [session, helperData] = await Promise.all([
        api<HostedSession>(`/portal-api/hosted/session/${encodeURIComponent(transaction.id)}`),
        api<CheckoutHelper>(`/portal-api/checkout-helper/${encodeURIComponent(transaction.our_reference)}`),
      ]);
      hostedSession.value = session;
      helper.value = helperData;
    } catch (caught) {
      hostedError.value = describeError(caught, t);
    } finally {
      hostedLoading.value = false;
    }
  };

  const openDetail = (row: TransactionRow, tab = "overview") => {
    detailTab.value = tab;
    drawerOpen.value = true;
    detail.value = null;
    hostedSession.value = null;
    helper.value = null;
    hostedError.value = "";
    detailError.value = "";
    refundAmount.value = "";
    void loadDetail(row.id);
    if (tab === "hosted") {
      detail.value = { transaction: row, events: [], deliveries: [] };
      void loadHosted();
    }
  };

  watch(detailTab, (tab) => {
    if (drawerOpen.value && tab === "hosted" && !hostedSession.value && !hostedLoading.value) {
      void loadHosted();
    }
  });

  watch(detail, (value) => {
    if (value && drawerOpen.value && detailTab.value === "hosted" && !hostedSession.value && !hostedLoading.value) {
      void loadHosted();
    }
  });

  const runAction = async (action: string, extra: Record<string, unknown> = {}) => {
    const transaction = detail.value?.transaction;
    if (!transaction) return;
    if (action === "REFUND" && refundAmount.value.trim()) {
      const entered = refundAmount.value.trim();
      if (!/^\d+(\.\d{1,4})?$/.test(entered) || Number(entered) <= 0) {
        showToast({ tone: "danger", message: t("Enter a positive refund amount with at most 4 decimals") });
        return;
      }
    }
    actionBusy.value = action;
    try {
      await api(`/portal-api/transactions/${encodeURIComponent(transaction.id)}/action`, {
        method: "POST",
        body: { action, ...extra },
      });
      showToast({ tone: "success", message: t("Transaction action applied") });
      if (action === "REFUND") refundAmount.value = "";
      await loadDetail(transaction.id);
      await load();
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    } finally {
      actionBusy.value = "";
    }
  };

  const simulate = async (action: string) => {
    const transaction = detail.value?.transaction;
    if (!transaction) return;
    actionBusy.value = action;
    try {
      await api(`/portal-api/checkout-helper/${encodeURIComponent(transaction.our_reference)}/simulate-action`, {
        method: "POST",
        body: { action },
      });
      showToast({ tone: "success", message: t("Helper action applied") });
      await loadDetail(transaction.id);
      await loadHosted();
      await load();
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    } finally {
      actionBusy.value = "";
    }
  };

  const replayDelivery = async (delivery: WebhookDelivery, tamper: boolean) => {
    actionBusy.value = delivery.id;
    try {
      await api(`/portal-api/webhooks/${encodeURIComponent(delivery.id)}/replay${tamper ? "?tamper=true" : ""}`, {
        method: "POST",
        body: {},
      });
      showToast({ tone: "success", message: tamper ? t("Tampered replay queued") : t("Replay queued") });
      if (detail.value) await loadDetail(detail.value.transaction.id);
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    } finally {
      actionBusy.value = "";
    }
  };

  const sendNow = async (delivery: WebhookDelivery) => {
    actionBusy.value = delivery.id;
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
      if (detail.value) await loadDetail(detail.value.transaction.id);
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    } finally {
      actionBusy.value = "";
    }
  };

  const providerOptions = computed(() => [
    { label: t("All providers"), value: "" },
    ...providers.value.map((provider) => ({ label: `${provider.name} · ${provider.gatewayCode}`, value: provider.gatewayCode })),
  ]);
  const railOptions = computed(() => [
    { label: t("All rails"), value: "" },
    ...providers.value.map((provider) => ({ label: `${provider.name} · ${provider.railCode}`, value: provider.railCode })),
  ]);
  const statusOptions = computed(() => [
    { label: t("All statuses"), value: "" },
    ...["INITIATED", "AWAITING_ACTION", "AUTHORIZED", "PAID", "SUCCEEDED", "CAPTURED", "PARTIALLY_REFUNDED", "REFUNDED", "FAILED", "CANCELLED", "VOIDED", "EXPIRED"].map((code) => ({
      label: t(statusLabelKey(code) ?? code),
      value: code,
    })),
  ]);
  const phaseOptions = computed(() =>
    FAILURE_PHASES.map((phase) => ({ label: `${t(FAILURE_PHASE_KEYS[phase] ?? phase)} · ${phase}`, value: phase })),
  );
  const failureModeOptions = computed(() =>
    FAILURE_MODES.map((mode) => ({ label: `${t(FAILURE_MODE_KEYS[mode] ?? mode)} · ${mode}`, value: mode })),
  );
  const detailTabs = computed(() =>
    DETAIL_TABS.map((tab) => ({ value: tab.value, label: t(tab.labelKey), icon: tab.icon })),
  );

  const providerName = (gateway: string, rail?: string): string => {
    const found = providers.value.find((item) => item.gatewayCode === gateway || item.railCode === (rail ?? gateway));
    return found?.name ?? gateway;
  };

  const statusText = (value: string | null | undefined): string => {
    const key = statusLabelKey(value);
    return key ? t(key) : String(value ?? "");
  };

  const parseHeaders = (raw: string): unknown => safeJsonParse(raw, raw);

  const headers: TableHeader<TransactionRow>[] = [
    {
      key: "gateway_code",
      label: "Provider",
      Value: ({ row }) => (
        <PgMetaPill label={providerName(row.gateway_code, row.rail_code)} value={row.gateway_code} tone="info" mono />
      ),
    },
    {
      key: "our_reference",
      label: "Reference",
      Value: ({ row }) => <PgMonoRef value={row.our_reference} truncate={18} />,
    },
    {
      key: "provider_reference",
      label: "Provider reference",
      Value: ({ row }) => <PgMonoRef value={row.provider_reference} truncate={18} />,
    },
    {
      key: "normalized_amount_lyd",
      label: "Amount",
      Value: ({ row }) => (
        <span class="pg-money pg-tabular">
          {row.normalized_amount_lyd} {row.currency}
        </span>
      ),
    },
    {
      key: "collection_mode",
      label: "Collection mode",
      Value: ({ row }) => <PgText type="caption">{row.collection_mode}</PgText>,
    },
    {
      key: "status",
      label: "Status",
      Value: ({ row }) => <PgStatusBadge status={row.status} label={statusText(row.status)} size="sm" />,
    },
    {
      key: "created_at",
      label: "Created",
      Value: ({ row }) => <span class="fr-mono">{formatDateTime(row.created_at, String(current?.value ?? "en"))}</span>,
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
            onClick: () => openDetail(row),
          }}
          items={[
            {
              key: "webhook",
              label: t("Compose webhook"),
              icon: "mdi-webhook",
              onClick: () => {
                webhookTransaction.value = row;
                webhookOpen.value = true;
              },
            },
            {
              key: "hosted",
              label: t("Hosted session"),
              icon: "mdi-open-in-new",
              onClick: () => openDetail(row, "hosted"),
            },
            {
              key: "open-hosted",
              label: t("Open hosted checkout page"),
              icon: "mdi-link-variant",
              onClick: () => {
                void router.push(`/hosted/redirect/${encodeURIComponent(row.id)}`);
              },
            },
          ]}
        />
      ),
    },
  ];

  const selected = (): TransactionRow | null => detail.value?.transaction ?? null;
  const openTransaction = (): boolean => isOpenStatus(detail.value?.transaction?.status);
  const refundableTransaction = (): boolean => {
    const status = String(detail.value?.transaction?.status ?? "").toUpperCase();
    return ["PAID", "SUCCEEDED", "CAPTURED", "PARTIALLY_REFUNDED"].includes(status);
  };
  const fullyRefunded = (): boolean => String(detail.value?.transaction?.status ?? "").toUpperCase() === "REFUNDED";
  const canSimulateAsync = (): boolean => Boolean(helper.value?.activeAttemptSecrets?.canSimulateMobilePushOrQrApproval);
  const copyHostedLink = async (transaction: TransactionRow) => {
    const link = `${window.location.origin}/hosted/redirect/${encodeURIComponent(transaction.id)}`;
    const ok = await copyToClipboard(link);
    showToast({
      tone: ok ? "success" : "danger",
      message: ok ? t("Hosted link copied") : t("Copy failed"),
    });
  };

  onMounted(() => {
    if (typeof route.query.gateway === "string") gatewayCode.value = route.query.gateway;
    if (typeof route.query.rail === "string") railCode.value = route.query.rail;
    if (typeof route.query.status === "string") status.value = route.query.status;
    if (typeof route.query.reference === "string") reference.value = route.query.reference;
    void loadProviders();
    void load(1);
  });

  return () => (
    <PortalLayout>
      <PgPageHeader
        title={t("Transactions")}
        subtitle={t("Inspect emulated payment transactions, redacted wire logs, manual FSM-safe actions and webhook deliveries.")}
        v-slots={{
          actions: () => (<>
              <PgStatusBadge
                status={plane.value || "PLANE"}
                label={`${t("Execution plane")}: ${plane.value || "—"}`}
                toneOverride="info"
                showDot={false}
                size="sm"
              />
              <PgButton
                variant="outlined"
                size="sm"
                prependIcon="mdi-refresh"
                loading={loading.value}
                onClick={() => void load()}
              >
                {t("Refresh")}
              </PgButton>
            </>
          ),
        }}
      />
      <div class="fr-page-section">
        {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}
        <PgCard title={t("Filter transactions")} subtitle={`${total.value} ${t("matching records")}`}>
          <div class="fr-field-grid">
            <div class="pg-field-wrapper">
              <label>{t("Reference")}</label>
              <PgTextField aria-label={t("Reference")}
                density="compact"
                variant="outlined"
                hideDetails
                clearable
                prependInnerIcon="mdi-magnify"
                placeholder={t("Our, provider or network reference")}
                modelValue={reference.value}
                onUpdate:modelValue={(value: string) => {
                  reference.value = value ?? "";
                }}
                onKeydown={(event: KeyboardEvent) => {
                  if (event.key === "Enter") applyFilters();
                }}
              />
            </div>
            <div class="pg-field-wrapper">
              <label>{t("Provider")}</label>
              <PgAutocomplete aria-label={t("Provider")}
                density="compact"
                variant="outlined"
                hideDetails
                items={providerOptions.value}
                modelValue={gatewayCode.value}
                onUpdate:modelValue={(value: string) => {
                  gatewayCode.value = value ?? "";
                }}
              />
            </div>
            <div class="pg-field-wrapper">
              <label>{t("Rail")}</label>
              <PgAutocomplete aria-label={t("Rail")}
                density="compact"
                variant="outlined"
                hideDetails
                items={railOptions.value}
                modelValue={railCode.value}
                onUpdate:modelValue={(value: string) => {
                  railCode.value = value ?? "";
                }}
              />
            </div>
            <div class="pg-field-wrapper">
              <label>{t("Status")}</label>
              <PgAutocomplete aria-label={t("Status")}
                density="compact"
                variant="outlined"
                hideDetails
                items={statusOptions.value}
                modelValue={status.value}
                onUpdate:modelValue={(value: string) => {
                  status.value = value ?? "";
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
          </div>
          <div class="d-flex justify-end flex-wrap ga-2" style={{ marginTop: "14px" }}>
            <PgButton variant="outlined" size="sm" onClick={resetFilters}>
              {t("Reset filters")}
            </PgButton>
            <PgButton variant="primary" size="sm" prependIcon="mdi-magnify" loading={loading.value} onClick={applyFilters}>
              {t("Search")}
            </PgButton>
          </div>
        </PgCard>

        <AppTable
          title={t("Transaction log")}
          headers={headers}
          rows={rows.value}
          loading={loading.value}
          total={total.value}
          page={page.value}
          pageSize={pageSize}
          onPageChange={(next) => void load(next)}
          onRefresh={() => void load()}
          searchable={false}
          emptyTitle={t("No transactions found")}
          emptyDescription={t("Adjust the filters or generate provider traffic to see transactions here.")}
          onRowClick={(row) => openDetail(row)}
        />
      </div>

      <PgDrawer
        modelValue={drawerOpen.value}
        onUpdate:modelValue={(value: boolean) => {
          drawerOpen.value = value;
        }}
        title={selected() ? selected()!.our_reference : t("Transaction detail")}
        subtitle={selected() ? `${selected()!.gateway_code} · ${selected()!.collection_mode} · ${statusText(selected()!.status)}` : ""}
        width={960}
        v-slots={{
          footer: () => (
            <>
              <PgButton variant="outlined" onClick={() => (drawerOpen.value = false)}>
                {t("Close")}
              </PgButton>
              {selected() ? (
                <PgButton
                  variant="primary"
                  prependIcon="mdi-webhook"
                  onClick={() => {
                    webhookTransaction.value = selected();
                    webhookOpen.value = true;
                  }}
                >
                  {t("Compose webhook")}
                </PgButton>
              ) : null}
            </>
          ),
        }}
      >
        {detailError.value ? <PgAlert tone="danger">{detailError.value}</PgAlert> : null}
        {detailLoading.value && !detail.value ? <PgText muted>{t("Loading transaction…")}</PgText> : null}
        {detail.value ? (
          <div class="fr-page-section">
            <div class="fr-tabs-scroll">
              <PgSegmentedTabs
                modelValue={detailTab.value}
                tabs={detailTabs.value}
                ariaLabel={t("Transaction detail sections")}
                size="sm"
                onUpdate:modelValue={(value: string) => {
                  detailTab.value = value;
                }}
              />
            </div>

            {detailTab.value === "overview" && detail.value.transaction ? (
              <div class="fr-page-section">
                <div class="fr-pill-row">
                  <PgStatusBadge status={detail.value.transaction.status} label={statusText(detail.value.transaction.status)} />
                  <PgMetaPill label={providerName(detail.value.transaction.gateway_code, detail.value.transaction.rail_code)} value={detail.value.transaction.gateway_code} tone="info" mono />
                  <PgMetaPill label={t("Mode")} value={detail.value.transaction.collection_mode} />
                  <PgMetaPill label={t("Seeded historical")} value={detail.value.transaction.is_seeded_historical ? t("Yes") : t("No")} />
                </div>
                <PgCard title={t("Pinned transaction fields")}>
                  <PgDescriptionList
                    columns={2}
                    items={[
                      { label: t("Transaction ID"), value: detail.value.transaction.id, mono: true },
                      { label: t("Execution plane"), value: detail.value.transaction.execution_plane ?? "—", mono: true },
                      { label: t("Environment"), value: detail.value.transaction.env ?? "—", mono: true },
                      { label: t("Our reference"), value: detail.value.transaction.our_reference, mono: true },
                      { label: t("Provider reference"), value: detail.value.transaction.provider_reference, mono: true },
                      { label: t("Network reference"), value: detail.value.transaction.network_reference ?? "—", mono: true },
                      { label: t("Idempotency key"), value: detail.value.transaction.idempotency_key ?? "—", mono: true },
                      { label: t("Amount"), value: `${detail.value.transaction.normalized_amount_lyd} ${detail.value.transaction.currency}`, mono: true },
                      { label: t("Settled amount"), value: detail.value.transaction.settled_amount_lyd ? `${detail.value.transaction.settled_amount_lyd} ${detail.value.transaction.currency}` : "—", mono: true },
                      { label: t("Gateway fee"), value: `${detail.value.transaction.gateway_fee_lyd ?? "0.0000"} ${detail.value.transaction.currency}`, mono: true },
                      { label: t("Held amount"), value: detail.value.transaction.held_amount_lyd ?? "—", mono: true },
                      { label: t("Customer identifier"), value: detail.value.transaction.customer_identifier_masked ?? "—", mono: true },
                      { label: t("Expected OTP"), value: detail.value.transaction.expected_otp ?? "—", mono: true },
                      { label: t("Merchant ID"), value: detail.value.transaction.merchant_id ?? "—", mono: true },
                      { label: t("Account ID"), value: detail.value.transaction.account_id ?? "—", mono: true },
                      { label: t("Assigned fail phase"), value: detail.value.transaction.assigned_fail_phase ?? "—", mono: true },
                      { label: t("Assigned failure mode"), value: detail.value.transaction.assigned_failure_mode ?? "—", mono: true },
                      { label: t("Inquiry override"), value: detail.value.transaction.inquiry_override_status ?? "—", mono: true },
                      { label: t("Webhook URL"), value: detail.value.transaction.webhook_url ?? "—", mono: true },
                      { label: t("Return URL"), value: detail.value.transaction.return_url ?? "—", mono: true },
                      { label: t("Cancel URL"), value: detail.value.transaction.cancel_url ?? "—", mono: true },
                      { label: t("Created"), value: formatDateTime(detail.value.transaction.created_at, String(current?.value ?? "en")) },
                      { label: t("Updated"), value: formatDateTime(detail.value.transaction.updated_at, String(current?.value ?? "en")) },
                    ] as any}
                  />
                </PgCard>
                {detail.value.transaction.qr_payload || detail.value.transaction.deep_link_url || detail.value.transaction.redirect_url ? (
                  <PgCard title={t("Collection instructions")}>
                    <div class="fr-page-section">
                      {detail.value.transaction.qr_payload ? (
                        <div>
                          <div class="fr-meta-label">{t("QR payload")}</div>
                          <JsonBlock value={detail.value.transaction.qr_payload} maxHeight={120} />
                        </div>
                      ) : null}
                      {detail.value.transaction.deep_link_url ? (
                        <div>
                          <div class="fr-meta-label">{t("Deep link")}</div>
                          <JsonBlock value={detail.value.transaction.deep_link_url} maxHeight={80} />
                        </div>
                      ) : null}
                      {detail.value.transaction.redirect_url ? (
                        <div>
                          <div class="fr-meta-label">{t("Redirect URL")}</div>
                          <JsonBlock value={detail.value.transaction.redirect_url} maxHeight={80} />
                        </div>
                      ) : null}
                    </div>
                  </PgCard>
                ) : null}
                <PgCard title={t("Manual FSM-safe actions")} subtitle={t("Actions are validated by the Fake Rails lifecycle state machine.")}>
                  {openTransaction() ? (
                    <div class="fr-page-section">
                      <div class="fr-pill-row">
                        <PgButton variant="primary" size="sm" prependIcon="mdi-check" loading={actionBusy.value === "APPROVE"} onClick={() => void runAction("APPROVE")}>
                          {t("Approve")}
                        </PgButton>
                        <PgButton variant="outlined" size="sm" loading={actionBusy.value === "APPROVE_MISMATCH"} onClick={() => void runAction("APPROVE_MISMATCH")}>
                          {t("Approve amount mismatch")}
                        </PgButton>
                        <PgButton variant="outlined" size="sm" loading={actionBusy.value === "APPROVE_LATE"} onClick={() => void runAction("APPROVE_LATE")}>
                          {t("Approve late")}
                        </PgButton>
                        <PgButton variant="outlined" size="sm" prependIcon="mdi-check-circle-outline" loading={actionBusy.value === "CAPTURE"} onClick={() => void runAction("CAPTURE")}>
                          {t("Capture")}
                        </PgButton>
                        <PgButton variant="outlined" size="sm" prependIcon="mdi-cancel" loading={actionBusy.value === "VOID"} onClick={() => void runAction("VOID")}>
                          {t("Void")}
                        </PgButton>
                        <PgButton variant="outlined-danger" size="sm" prependIcon="mdi-close-circle-outline" loading={actionBusy.value === "REJECT"} onClick={() => void runAction("REJECT")}>
                          {t("Reject")}
                        </PgButton>
                        <PgButton variant="outlined" size="sm" prependIcon="mdi-cancel" loading={actionBusy.value === "CANCEL"} onClick={() => void runAction("CANCEL")}>
                          {t("Cancel transaction")}
                        </PgButton>
                      </div>
                      <PgAlert tone="info" density="compact">
                        {t("Capture settles the held amount, Void releases the hold and marks the payment VOIDED, and Reject declines the payment.")}
                      </PgAlert>
                      <PgDivider />
                      <div class="fr-field-grid fr-field-grid--tight">
                        <div class="pg-field-wrapper">
                          <label>{t("Forced outcome phase")}</label>
                          <PgAutocomplete aria-label={t("Forced outcome phase")}
                            density="compact"
                            variant="outlined"
                            hideDetails
                            items={phaseOptions.value}
                            modelValue={forcePhase.value}
                            onUpdate:modelValue={(value: string) => {
                              forcePhase.value = value ?? "SUBMIT";
                            }}
                          />
                        </div>
                        <div class="pg-field-wrapper">
                          <label>{t("Forced failure mode")}</label>
                          <PgAutocomplete aria-label={t("Forced failure mode")}
                            density="compact"
                            variant="outlined"
                            hideDetails
                            items={failureModeOptions.value}
                            modelValue={forceMode.value}
                            onUpdate:modelValue={(value: string) => {
                              forceMode.value = value ?? "TERMINAL_DECLINE_INSUFFICIENT_FUNDS";
                            }}
                          />
                        </div>
                        <div class="pg-field-wrapper">
                          <label>{t("Forced outcome")}</label>
                          <PgButton
                            variant="outlined"
                            size="sm"
                            loading={actionBusy.value === "FORCE_OUTCOME"}
                            onClick={() => void runAction("FORCE_OUTCOME", { phase: forcePhase.value, failureMode: forceMode.value })}
                          >
                            {t("Apply forced fate")}
                          </PgButton>
                        </div>
                      </div>
                    </div>
                  ) : refundableTransaction() ? (
                    <div class="fr-page-section">
                      <PgAlert tone="info" density="compact">
                        {t("This payment is captured or partially refunded. Refund the full remaining amount or enter a partial amount.")}
                      </PgAlert>
                      <div class="fr-field-grid fr-field-grid--tight">
                        <div class="pg-field-wrapper">
                          <label>{t("Refund amount")}</label>
                          <PgTextField
                            aria-label={t("Refund amount")}
                            density="compact"
                            variant="outlined"
                            hideDetails
                            clearable
                            inputmode="decimal"
                            placeholder={t("Leave empty for full remaining amount")}
                            modelValue={refundAmount.value}
                            onUpdate:modelValue={(value: string) => {
                              refundAmount.value = value ?? "";
                            }}
                          />
                        </div>
                        <div class="pg-field-wrapper">
                          <label>{t("Refund")}</label>
                          <PgButton
                            variant="outlined-warning"
                            size="sm"
                            prependIcon="mdi-restore"
                            loading={actionBusy.value === "REFUND"}
                            onClick={() => void runAction("REFUND", refundAmount.value.trim() ? { amount: refundAmount.value.trim() } : {})}
                          >
                            {t("Refund")}
                          </PgButton>
                        </div>
                      </div>
                      <PgText type="caption" muted>
                        {`${t("Settled amount")}: ${detail.value.transaction.settled_amount_lyd ?? detail.value.transaction.normalized_amount_lyd} ${detail.value.transaction.currency}`}
                      </PgText>
                    </div>
                  ) : (
                    <PgAlert tone="info" density="compact">
                      {fullyRefunded()
                        ? t("This transaction has been fully refunded; no further state actions are available.")
                        : `${t("Terminal state")}: ${statusText(detail.value.transaction.status)}. ${t("Only inquiry and webhook tests are available.")}`}
                    </PgAlert>
                  )}
                </PgCard>
              </div>
            ) : null}

            {detailTab.value === "wire" ? (
              <div class="fr-page-section">
                <PgAlert tone="info" density="compact">
                  {t("Wire logs are redacted by the service before being returned to the portal.")}
                </PgAlert>
                {(detail.value.events ?? []).length === 0 ? (
                  <PgText muted>{t("No wire events recorded for this transaction.")}</PgText>
                ) : (
                  detail.value.events.map((event) => (
                    <PgCard
                      key={event.id}
                      title={`${event.phase} · ${event.method} ${event.path}`}
                      subtitle={`${formatDateTime(event.created_at, String(current?.value ?? "en"))} · ${event.duration_ms ?? 0} ms`}
                      v-slots={{
                        headerActions: () => (
                          <div class="fr-pill-row">
                            <PgStatusBadge
                              status={event.response_status && event.response_status >= 400 ? "FAILED" : "OK"}
                              label={String(event.response_status ?? "—")}
                              toneOverride={event.response_status && event.response_status >= 400 ? "danger" : "success"}
                              showDot={false}
                              size="sm"
                            />
                            {event.injected_fault ? (
                              <PgStatusBadge status="FAULT" label={event.injected_fault} toneOverride="warning" showDot={false} size="sm" />
                            ) : null}
                          </div>
                        ),
                      }}
                    >
                      <div class="fr-page-section">
                        <div>
                          <div class="fr-meta-label">{t("Request headers (redacted)")}</div>
                          <JsonBlock value={parseHeaders(event.request_headers_json)} maxHeight={160} />
                        </div>
                        <div>
                          <div class="fr-meta-label">{t("Request body (redacted)")}</div>
                          <pre class="pg-code-block" dir="ltr" style={{ margin: 0, maxHeight: "180px", overflow: "auto", whiteSpace: "pre-wrap", wordBreak: "break-word" }}>
                            {prettyJson(event.request_body_raw)}
                          </pre>
                        </div>
                        <div>
                          <div class="fr-meta-label">{t("Response body")}</div>
                          <pre class="pg-code-block" dir="ltr" style={{ margin: 0, maxHeight: "180px", overflow: "auto", whiteSpace: "pre-wrap", wordBreak: "break-word" }}>
                            {prettyJson(event.response_body_raw ?? "")}
                          </pre>
                        </div>
                      </div>
                    </PgCard>
                  ))
                )}
              </div>
            ) : null}

            {detailTab.value === "webhooks" ? (
              <div class="fr-page-section">
                <PgCard
                  title={t("Transaction webhook deliveries")}
                  v-slots={{
                    headerActions: () => (
                      <PgButton
                        size="sm"
                        variant="primary"
                        prependIcon="mdi-webhook"
                        onClick={() => {
                          webhookTransaction.value = selected();
                          webhookOpen.value = true;
                        }}
                      >
                        {t("Compose webhook")}
                      </PgButton>
                    ),
                  }}
                >
                  {(detail.value.deliveries ?? []).length === 0 ? (
                    <PgText muted>{t("No webhook deliveries for this transaction.")}</PgText>
                  ) : (
                    <div class="fr-page-section" style={{ gap: "10px" }}>
                      {(detail.value.deliveries ?? []).map((delivery) => (
                        <div key={delivery.id} class="fr-scenario-block">
                          <div class="d-flex align-center flex-wrap ga-2 justify-space-between">
                            <div class="fr-pill-row">
                              <PgStatusBadge status={delivery.state} label={t(DELIVERY_LABEL[delivery.state] ?? delivery.state)} size="sm" />
                              <PgStatusBadge
                                status={delivery.signature_valid ? "VALID" : "FORGED"}
                                label={delivery.signature_valid ? t("Signature valid") : t("Signature tampered")}
                                toneOverride={delivery.signature_valid ? "success" : "danger"}
                                showDot={false}
                                size="sm"
                              />
                              <PgMetaPill label={t("Attempt")} value={`${delivery.attempt}/${delivery.max_attempts}`} />
                              <PgMetaPill label={t("Response")} value={delivery.response_status ?? "—"} />
                            </div>
                            <div class="fr-pill-row">
                              <PgButton size="sm" variant="outlined" disabled={actionBusy.value === delivery.id} onClick={() => void replayDelivery(delivery, false)}>
                                {t("Replay")}
                              </PgButton>
                              <PgButton size="sm" variant="outlined-warning" disabled={actionBusy.value === delivery.id} onClick={() => void replayDelivery(delivery, true)}>
                                {t("Replay tampered")}
                              </PgButton>
                              <PgButton size="sm" variant="primary" disabled={actionBusy.value === delivery.id} onClick={() => void sendNow(delivery)}>
                                {t("Send now")}
                              </PgButton>
                            </div>
                          </div>
                          <div class="fr-card-meta-grid">
                            <div>
                              <div class="fr-meta-label">{t("URL")}</div>
                              <div class="fr-meta-value fr-mono fr-break">{delivery.url}</div>
                            </div>
                            <div>
                              <div class="fr-meta-label">{t("Scheduled")}</div>
                              <div class="fr-meta-value">{formatDateTime(delivery.scheduled_for, String(current?.value ?? "en"))}</div>
                            </div>
                            <div>
                              <div class="fr-meta-label">{t("Sent")}</div>
                              <div class="fr-meta-value">{delivery.sent_at ? formatDateTime(delivery.sent_at, String(current?.value ?? "en")) : "—"}</div>
                            </div>
                          </div>
                          {delivery.error ? <PgAlert tone="danger" density="compact">{delivery.error}</PgAlert> : null}
                        </div>
                      ))}
                    </div>
                  )}
                </PgCard>
              </div>
            ) : null}

            {detailTab.value === "hosted" ? (
              <div class="fr-page-section">
                {hostedError.value ? <PgAlert tone="danger">{hostedError.value}</PgAlert> : null}
                {hostedLoading.value ? <PgText muted>{t("Loading hosted session and checkout helper…")}</PgText> : null}
                {hostedSession.value ? (
                  <PgCard title={t("Hosted checkout session")} subtitle={t("Public hosted checkout payload and tester helper state.")}>
                    <div class="fr-page-section">
                      <div class="fr-pill-row">
                        <PgStatusBadge status={hostedSession.value.transaction.status} label={statusText(hostedSession.value.transaction.status)} />
                        <PgMetaPill label={t("Hosted reference")} value={hostedSession.value.transaction.our_reference} mono />
                        <PgMetaPill label={t("Rail")} value={String((hostedSession.value.rail as any)?.name ?? hostedSession.value.transaction.rail_code)} />
                      </div>
                      <PgDescriptionList
                        items={[
                          { label: t("Amount"), value: `${hostedSession.value.transaction.normalized_amount_lyd} ${hostedSession.value.transaction.currency}`, mono: true },
                          { label: t("Hosted page"), value: `/hosted/redirect/${hostedSession.value.transaction.id}`, mono: true },
                        ] as any}
                      />
                      <div class="d-flex flex-wrap ga-2">
                        <PgButton
                          size="sm"
                          variant="outlined"
                          prependIcon="mdi-open-in-new"
                          href={`/hosted/redirect/${encodeURIComponent(hostedSession.value.transaction.id)}`}
                          target="_blank"
                        >
                          {t("Open hosted checkout page")}
                        </PgButton>
                        <PgButton
                          size="sm"
                          variant="text"
                          prependIcon="mdi-content-copy"
                          onClick={() => void copyHostedLink(hostedSession.value!.transaction)}
                        >
                          {t("Copy hosted link")}
                        </PgButton>
                      </div>
                    </div>
                  </PgCard>
                ) : null}
                <PgCard title={t("Checkout helper")} subtitle={t("Tester-only active attempt secrets and one-click simulate actions.")}>
                  {helper.value?.activeAttemptSecrets ? (
                    <div class="fr-page-section">
                      <PgDescriptionList
                        columns={2}
                        items={[
                          { label: t("Our reference"), value: helper.value.activeAttemptSecrets.ourReference ?? "—", mono: true },
                          { label: t("Provider reference"), value: helper.value.activeAttemptSecrets.providerReference ?? "—", mono: true },
                          { label: t("Expected OTP"), value: helper.value.activeAttemptSecrets.expectedOtp ?? "—", mono: true },
                          { label: t("Collection mode"), value: helper.value.activeAttemptSecrets.collectionMode ?? "—", mono: true },
                          { label: t("Bound account"), value: helper.value.activeAttemptSecrets.boundAccountIdentifier ?? "—", mono: true },
                          { label: t("Balance after hold"), value: helper.value.activeAttemptSecrets.boundAccountBalanceAfterHoldLyd ?? "—", mono: true },
                          { label: t("Held amount"), value: helper.value.activeAttemptSecrets.heldAmountLyd ?? "—", mono: true },
                          { label: t("Can approve push or QR"), value: helper.value.activeAttemptSecrets.canSimulateMobilePushOrQrApproval ? t("Yes") : t("No") },
                          { label: t("Expires at"), value: helper.value.activeAttemptSecrets.expiresAt ? formatDateTime(helper.value.activeAttemptSecrets.expiresAt, String(current?.value ?? "en")) : "—" },
                        ] as any}
                      />
                      {helper.value.activeAttemptSecrets.qrPayload ? (
                        <div>
                          <div class="fr-meta-label">{t("QR payload")}</div>
                          <JsonBlock value={helper.value.activeAttemptSecrets.qrPayload} maxHeight={120} />
                        </div>
                      ) : null}
                      {helper.value.activeAttemptSecrets.deepLinkUrl ? (
                        <div>
                          <div class="fr-meta-label">{t("Deep link")}</div>
                          <JsonBlock value={helper.value.activeAttemptSecrets.deepLinkUrl} maxHeight={80} />
                        </div>
                      ) : null}
                      {helper.value.activeAttemptSecrets.recentWireEvents?.length ? (
                        <div>
                          <div class="fr-meta-label">{t("Recent wire events")}</div>
                          <JsonBlock value={helper.value.activeAttemptSecrets.recentWireEvents} maxHeight={180} />
                        </div>
                      ) : null}
                      <div class="fr-pill-row">
                        <PgButton
                          size="sm"
                          variant="primary"
                          disabled={!canSimulateAsync() || Boolean(actionBusy.value)}
                          loading={actionBusy.value === "APPROVE_PUSH_OR_QR"}
                          onClick={() => void simulate("APPROVE_PUSH_OR_QR")}
                        >
                          {t("Approve push or QR")}
                        </PgButton>
                        <PgButton
                          size="sm"
                          variant="outlined-danger"
                          disabled={!canSimulateAsync() || Boolean(actionBusy.value)}
                          loading={actionBusy.value === "DECLINE_PUSH_OR_QR"}
                          onClick={() => void simulate("DECLINE_PUSH_OR_QR")}
                        >
                          {t("Decline push or QR")}
                        </PgButton>
                        <PgButton
                          size="sm"
                          variant="outlined"
                          disabled={!canSimulateAsync() || Boolean(actionBusy.value)}
                          loading={actionBusy.value === "APPROVE_WITH_VARIANCE"}
                          onClick={() => void simulate("APPROVE_WITH_VARIANCE")}
                        >
                          {t("Approve with variance")}
                        </PgButton>
                        <PgButton size="sm" variant="outlined" disabled={Boolean(actionBusy.value)} loading={actionBusy.value === "FIRE_WEBHOOK_NOW"} onClick={() => void simulate("FIRE_WEBHOOK_NOW")}>
                          {t("Fire webhook now")}
                        </PgButton>
                        <PgButton size="sm" variant="outlined" disabled={Boolean(actionBusy.value)} loading={actionBusy.value === "REPLAY_DUPLICATE_WEBHOOK"} onClick={() => void simulate("REPLAY_DUPLICATE_WEBHOOK")}>
                          {t("Replay duplicate webhook")}
                        </PgButton>
                        <PgButton size="sm" variant="outlined-warning" disabled={Boolean(actionBusy.value)} loading={actionBusy.value === "FIRE_TAMPERED_WEBHOOK"} onClick={() => void simulate("FIRE_TAMPERED_WEBHOOK")}>
                          {t("Fire tampered webhook")}
                        </PgButton>
                      </div>
                      {!canSimulateAsync() ? (
                        <PgAlert tone="info" density="compact">
                          {t("QR and push approval simulation is available only for open async collection modes; webhook-only actions remain available.")}
                        </PgAlert>
                      ) : null}
                      <PgText type="caption" muted>
                        {t("Fire webhook now only dispatches a webhook and does not change the transaction status or capture funds.")}
                      </PgText>
                    </div>
                  ) : (
                    <PgText muted>{t("No active attempt secrets for this reference.")}</PgText>
                  )}
                </PgCard>
              </div>
            ) : null}
          </div>
        ) : null}
      </PgDrawer>

      <WebhookDialog
        modelValue={webhookOpen.value}
        transactionId={webhookTransaction.value?.id ?? null}
        transactionLabel={webhookTransaction.value?.our_reference ?? undefined}
        onClose={() => (webhookOpen.value = false)}
        onQueued={() => {
          if (detail.value?.transaction?.id === webhookTransaction.value?.id) void loadDetail(webhookTransaction.value!.id);
          void load();
        }}
      />
    </PortalLayout>
  );
});

const DELIVERY_LABEL: Record<string, string> = {
  QUEUED: "Queued",
  SENT: "Sent",
  FAILED: "Failed",
};

export default TransactionsPage;
