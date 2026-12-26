import { dc } from "@/utils/dc";
import { computed, onMounted, ref, watch } from "vue";
import { useRoute } from "vue-router";
import {
  PgAlert,
  PgAutocomplete,
  PgButton,
  PgCard,
  PgDateInput,
  PgDescriptionList,
  PgDialog,
  PgDrawer,
  PgEmptyState,
  PgFormModal,
  PgMetaPill,
  PgMetricStrip,
  PgPageHeader,
  PgSegmentedTabs,
  PgStatusBadge,
  PgSwitch,
  PgTable,
  PgText,
  PgTextarea,
  PgTextField,
  TableRowActions,
  showToast,
  useLocale,
  type TableHeader,
} from "@pg/ui";
import PortalLayout from "@/layouts/portal";
import AppTable from "@/components/AppTable";
import { api, triggerBlobDownload, withQuery } from "@/utils/api";
import { askConfirm } from "@/utils/confirm";
import { describeError } from "@/utils/errors";
import {
  daysAgoIso,
  endOfDayIso,
  formatDateTime,
  startOfDayIso,
  todayIso,
} from "@/utils/format";
import {
  ACCOUNT_STATUSES,
  ACCOUNT_STATUS_KEYS,
  INSTRUMENT_TYPES,
  INSTRUMENT_TYPE_KEYS,
  QUICK_PRESETS,
  QUICK_PRESET_KEYS,
} from "@/utils/labels";
import { formatMoney, isZeroMoney, sumMoney } from "@/utils/money";
import type { AccountRow, ClearingPool, ProviderDescriptor } from "@/types/api";

interface MovementsResponse {
  movements: Array<Record<string, any>>;
}

interface HoldsResponse {
  holds: Array<Record<string, any>>;
}

interface ClearingResult {
  rows: Array<Record<string, any>>;
  totals: { grossLyd: string; refundsLyd: string; netLyd: string; feesLyd: string };
  byCurrency?: Record<string, { grossLyd: string; refundsLyd: string; netLyd: string; feesLyd: string }>;
  currency?: string | null;
  csv: string;
}

const CURRENCY_CODES = ["LYD", "USD", "EUR", "GBP"];

const AccountsPage = dc(() => {
  const route = useRoute();
  const { t, current } = useLocale();

  const tab = ref(route.query.tab === "clearing" ? "clearing" : "accounts");
  const providers = ref<ProviderDescriptor[]>([]);
  const accounts = ref<AccountRow[]>([]);
  const total = ref(0);
  const page = ref(1);
  const pageSize = 25;
  const loading = ref(false);
  const error = ref("");

  const search = ref("");
  const gatewayCode = ref(typeof route.query.gateway === "string" ? route.query.gateway : "");
  const railCode = ref("");
  const merchantId = ref(typeof route.query.merchant === "string" ? route.query.merchant : "");
  const status = ref("");
  const instrumentType = ref("");
  const scope = ref(typeof route.query.scope === "string" ? route.query.scope : "");

  const createOpen = ref(false);
  const createBusy = ref(false);
  const createError = ref("");
  const createProvider = ref("");
  const createRail = ref("");
  const createGateway = ref("");
  const createMerchant = ref("");
  const createInstrument = ref("MOBILE_WALLET");
  const createIdentifier = ref("");
  const createHolder = ref("");
  const createPin = ref("1234");
  const createExpiry = ref("12/28");
  const createAvailable = ref("5000.0000");
  const createLimit = ref("10000.0000");
  const createStatus = ref("ACTIVE");
  const createCurrency = ref("LYD");
  const createOtp = ref("");
  const createNotes = ref("");

  const editOpen = ref(false);
  const editBusy = ref(false);
  const editError = ref("");
  const editing = ref<AccountRow | null>(null);
  const editAvailable = ref("");
  const editQuick = ref("");
  const editLinkAmount = ref("");
  const editLimit = ref("");
  const editStatus = ref("ACTIVE");
  const editOtp = ref("");
  const editClearOtp = ref(false);
  const editFault = ref("");
  const editClearFault = ref(false);
  const editReason = ref("");

  const detailOpen = ref(false);
  const detail = ref<AccountRow | null>(null);
  const detailTab = ref("overview");
  const detailLoading = ref(false);
  const detailError = ref("");
  const movements = ref<Array<Record<string, any>>>([]);
  const holds = ref<Array<Record<string, any>>>([]);

  const resetOpen = ref(false);
  const resetMerchant = ref("");
  const resetBusy = ref(false);
  const resetError = ref("");

  const pools = ref<ClearingPool[]>([]);
  const poolsLoading = ref(false);
  const poolsError = ref("");
  const clearingFrom = ref(daysAgoIso(30));
  const clearingTo = ref(todayIso());
  const clearingGateway = ref("");
  const clearingMerchant = ref("");
  const clearingCurrency = ref("");
  const clearingIncludeSettled = ref(false);
  const clearingIncludeIncluded = ref(false);
  const clearingBusy = ref(false);
  const clearingError = ref("");
  const clearingResult = ref<ClearingResult | null>(null);
  const clearingRunId = ref("");
  const includeBusy = ref(false);
  let detailSeq = 0;

  const providerOptions = computed(() => [
    { label: t("All providers"), value: "" },
    ...providers.value.map((provider) => ({ label: `${provider.name} · ${provider.gatewayCode}`, value: provider.gatewayCode })),
  ]);
  const railOptions = computed(() => [
    { label: t("All rails"), value: "" },
    ...providers.value.map((provider) => ({ label: `${provider.name} · ${provider.railCode}`, value: provider.railCode })),
  ]);
  const createProviderOptions = computed(() =>
    providers.value.map((provider) => ({
      label: `${provider.name} · ${provider.gatewayCode}`,
      value: provider.gatewayCode,
    })),
  );
  const statusOptions = computed(() => [
    { label: t("All statuses"), value: "" },
    ...ACCOUNT_STATUSES.map((code) => ({ label: t(ACCOUNT_STATUS_KEYS[code] ?? code), value: code })),
  ]);
  const accountStatusOptions = computed(() =>
    ACCOUNT_STATUSES.map((code) => ({ label: t(ACCOUNT_STATUS_KEYS[code] ?? code), value: code })),
  );
  const instrumentOptions = computed(() => [
    { label: t("All instrument types"), value: "" },
    ...INSTRUMENT_TYPES.map((code) => ({ label: t(INSTRUMENT_TYPE_KEYS[code] ?? code), value: code })),
  ]);
  const createInstrumentOptions = computed(() =>
    INSTRUMENT_TYPES.map((code) => ({ label: t(INSTRUMENT_TYPE_KEYS[code] ?? code), value: code })),
  );
  const currencyOptions = computed(() => [
    { label: t("All currencies"), value: "" },
    ...CURRENCY_CODES.map((code) => ({ label: code, value: code })),
  ]);
  const scopeOptions = computed(() => [
    { label: t("All scopes"), value: "" },
    { label: t("Global / shared"), value: "GLOBAL" },
    { label: t("Merchant-owned"), value: "MERCHANT" },
  ]);
  const quickOptions = computed(() => [
    { label: t("No quick preset"), value: "" },
    ...QUICK_PRESETS.map((code) => ({ label: t(QUICK_PRESET_KEYS[code] ?? code), value: code })),
  ]);
  const tabs = computed(() => [
    { value: "accounts", label: t("Accounts"), count: total.value, icon: "mdi-wallet-outline" },
    { value: "clearing", label: t("Clearing pools"), count: pools.value.length, icon: "mdi-bank-transfer" },
  ]);
  const detailTabs = computed(() => [
    { value: "overview", label: t("Overview"), icon: "mdi-information-outline" },
    { value: "movements", label: t("Movements"), count: movements.value.length, icon: "mdi-swap-horizontal-circle-outline" },
    { value: "holds", label: t("Holds"), count: holds.value.length, icon: "mdi-lock-outline" },
  ]);

  const loadProviders = async () => {
    try {
      const response = await api<{ providers: ProviderDescriptor[] }>("/portal-api/providers");
      providers.value = response.providers ?? [];
    } catch {
      /* filters remain usable without provider labels */
    }
  };

  const loadAccounts = async (nextPage = page.value) => {
    loading.value = true;
    error.value = "";
    page.value = nextPage;
    try {
      const query = withQuery("/portal-api/accounts", {
        page: nextPage,
        pageSize,
        search: search.value.trim() || undefined,
        gatewayCode: gatewayCode.value || undefined,
        railCode: railCode.value || undefined,
        merchantId: merchantId.value.trim() || undefined,
        status: status.value || undefined,
        instrumentType: instrumentType.value || undefined,
        scope: scope.value || undefined,
      });
      const response = await api<{ accounts: AccountRow[]; total: number }>(query);
      accounts.value = response.accounts ?? [];
      total.value = Number(response.total ?? accounts.value.length);
    } catch (caught) {
      error.value = describeError(caught, t);
    } finally {
      loading.value = false;
    }
  };

  const loadPools = async () => {
    poolsLoading.value = true;
    poolsError.value = "";
    try {
      const response = await api<{ pools: ClearingPool[] }>("/portal-api/clearing/pools");
      pools.value = response.pools ?? [];
    } catch (caught) {
      poolsError.value = describeError(caught, t);
    } finally {
      poolsLoading.value = false;
    }
  };

  const applyFilters = () => void loadAccounts(1);
  const resetFilters = () => {
    search.value = "";
    gatewayCode.value = "";
    railCode.value = "";
    merchantId.value = "";
    status.value = "";
    instrumentType.value = "";
    scope.value = "";
    void loadAccounts(1);
  };

  const openCreate = () => {
    createError.value = "";
    const first = providers.value[0];
    createProvider.value = first?.gatewayCode ?? "";
    createRail.value = first?.railCode ?? "";
    createGateway.value = first?.gatewayCode ?? "";
    createMerchant.value = "";
    createInstrument.value = "MOBILE_WALLET";
    createIdentifier.value = "";
    createHolder.value = "";
    createPin.value = "1234";
    createExpiry.value = "12/28";
    createAvailable.value = "5000.0000";
    createLimit.value = "10000.0000";
    createStatus.value = "ACTIVE";
    createCurrency.value = "LYD";
    createOtp.value = "";
    createNotes.value = "";
    createOpen.value = true;
  };

  const selectCreateProvider = (value: string) => {
    createProvider.value = value;
    const found = providers.value.find((provider) => provider.gatewayCode === value);
    if (found) {
      createRail.value = found.railCode;
      createGateway.value = found.gatewayCode;
    }
  };

  const createAccount = async () => {
    if (createBusy.value) return;
    createError.value = "";
    if (!createRail.value.trim() || !createGateway.value.trim()) {
      createError.value = t("Rail code and gateway code are required");
      return;
    }
    if (!createIdentifier.value.trim() || !createHolder.value.trim()) {
      createError.value = t("Identifier and holder name are required");
      return;
    }
    if (createMerchant.value.trim() && !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(createMerchant.value.trim())) {
      createError.value = t("Merchant ID must be a UUID");
      return;
    }
    createBusy.value = true;
    try {
      await api("/portal-api/accounts", {
        method: "POST",
        body: {
          railCode: createRail.value.trim(),
          gatewayCode: createGateway.value.trim(),
          merchantId: createMerchant.value.trim() || undefined,
          instrumentType: createInstrument.value,
          identifier: createIdentifier.value.trim(),
          holderName: createHolder.value.trim(),
          secretPin: createPin.value.trim() || "1234",
          expiry: createExpiry.value.trim() || undefined,
          availableBalanceLyd: createAvailable.value.trim() || "5000.0000",
          dailyLimitLyd: createLimit.value.trim() || "10000.0000",
          status: createStatus.value,
          currency: createCurrency.value || "LYD",
          staticOtp: createOtp.value.trim() || undefined,
          notes: createNotes.value.trim() || undefined,
        },
      });
      showToast({ tone: "success", message: t("Account created") });
      createOpen.value = false;
      await loadAccounts(1);
      if (tab.value === "clearing") await loadPools();
    } catch (caught) {
      createError.value = describeError(caught, t);
    } finally {
      createBusy.value = false;
    }
  };

  const openEdit = (account: AccountRow) => {
    editing.value = account;
    editError.value = "";
    editAvailable.value = account.available_balance_lyd;
    editQuick.value = "";
    editLinkAmount.value = "";
    editLimit.value = account.daily_limit_lyd;
    editStatus.value = account.status;
    editOtp.value = account.static_otp ?? "";
    editClearOtp.value = false;
    editFault.value = account.preset_fault ?? "";
    editClearFault.value = false;
    editReason.value = "";
    editOpen.value = true;
  };

  const saveEdit = async () => {
    const account = editing.value;
    if (!account || editBusy.value) return;
    editError.value = "";
    const body: Record<string, unknown> = {};
    if (editQuick.value) body.quickPreset = editQuick.value;
    if (editQuick.value === "SET_LINK_AMOUNT") {
      if (!editLinkAmount.value.trim()) {
        editError.value = t("Link amount is required for this quick preset");
        return;
      }
      body.linkAmountLyd = editLinkAmount.value.trim();
    }
    if (editAvailable.value.trim() && editAvailable.value.trim() !== account.available_balance_lyd) {
      body.availableBalanceLyd = editAvailable.value.trim();
    }
    if (editLimit.value.trim() && editLimit.value.trim() !== account.daily_limit_lyd) {
      body.dailyLimitLyd = editLimit.value.trim();
    }
    if (editStatus.value !== account.status) body.status = editStatus.value;
    if (editClearOtp.value) body.staticOtp = null;
    else if (editOtp.value.trim() && editOtp.value.trim() !== (account.static_otp ?? "")) body.staticOtp = editOtp.value.trim();
    if (editClearFault.value) body.presetFault = null;
    else if (editFault.value.trim() !== (account.preset_fault ?? "")) body.presetFault = editFault.value.trim() || null;
    if (editReason.value.trim()) body.reason = editReason.value.trim();
    if (Object.keys(body).length === 0) {
      editError.value = t("No changes to save");
      return;
    }
    if (Object.keys(body).every((key) => key === "reason")) {
      editError.value = t("No changes to save");
      return;
    }
    editBusy.value = true;
    try {
      await api(`/portal-api/accounts/${encodeURIComponent(account.id)}`, { method: "PATCH", body });
      showToast({ tone: "success", message: t("Account updated") });
      editOpen.value = false;
      await loadAccounts();
      if (detail.value?.id === account.id) await loadDetail(account.id);
    } catch (caught) {
      editError.value = describeError(caught, t);
    } finally {
      editBusy.value = false;
    }
  };

  const restorePreset = async (account: AccountRow) => {
    const ok = await askConfirm({
      title: t("Restore shared preset"),
      message: `${t("Restore account preset confirmation")} ${account.identifier}?`,
      confirmLabel: t("Restore preset"),
    });
    if (!ok) return;
    try {
      await api(`/portal-api/accounts/${encodeURIComponent(account.id)}/restore`, { method: "POST", body: {} });
      showToast({ tone: "success", message: t("Account restored") });
      await loadAccounts();
      if (detail.value?.id === account.id) await loadDetail(account.id);
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    }
  };

  const loadDetail = async (id: string) => {
    const seq = ++detailSeq;
    detailLoading.value = true;
    detailError.value = "";
    try {
      const [accountResponse, movementsResponse, holdsResponse] = await Promise.all([
        api<{ account: AccountRow }>(`/portal-api/accounts/${encodeURIComponent(id)}`),
        api<MovementsResponse>(`/portal-api/accounts/${encodeURIComponent(id)}/movements?limit=200`),
        api<HoldsResponse>(`/portal-api/accounts/${encodeURIComponent(id)}/holds?limit=200`),
      ]);
      if (seq !== detailSeq || detail.value?.id !== id) return;
      detail.value = accountResponse.account;
      movements.value = movementsResponse.movements ?? [];
      holds.value = holdsResponse.holds ?? [];
    } catch (caught) {
      if (seq !== detailSeq) return;
      detailError.value = describeError(caught, t);
    } finally {
      if (seq === detailSeq) detailLoading.value = false;
    }
  };

  const openDetail = (account: AccountRow, tabName = "overview") => {
    detail.value = account;
    detailTab.value = tabName;
    movements.value = [];
    holds.value = [];
    detailOpen.value = true;
    void loadDetail(account.id);
  };

  const resetAccounts = async () => {
    if (resetBusy.value) return;
    if (resetMerchant.value.trim() && !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(resetMerchant.value.trim())) {
      resetError.value = t("Merchant ID must be a UUID");
      return;
    }
    resetBusy.value = true;
    resetError.value = "";
    try {
      const response = await api<{ removed: number }>("/portal-api/accounts/reset", {
        method: "POST",
        body: { merchantId: resetMerchant.value.trim() || undefined },
      });
      showToast({ tone: "success", message: `${t("Accounts reset")}: ${response.removed ?? 0}` });
      resetOpen.value = false;
      resetMerchant.value = "";
      await loadAccounts(1);
      if (tab.value === "clearing") await loadPools();
    } catch (caught) {
      resetError.value = describeError(caught, t);
    } finally {
      resetBusy.value = false;
    }
  };

  const clearStatement = async () => {
    if (clearingBusy.value) return;
    clearingError.value = "";
    clearingBusy.value = true;
    try {
      clearingResult.value = await api<ClearingResult>("/portal-api/clearing/generate-statement", {
        method: "POST",
        body: {
          from: startOfDayIso(clearingFrom.value),
          to: endOfDayIso(clearingTo.value),
          gatewayCode: clearingGateway.value || undefined,
          merchantId: clearingMerchant.value.trim() || undefined,
          currency: clearingCurrency.value || undefined,
          includeSettled: clearingIncludeSettled.value,
          includeIncluded: clearingIncludeIncluded.value,
        },
      });
    } catch (caught) {
      clearingError.value = describeError(caught, t);
    } finally {
      clearingBusy.value = false;
    }
  };

  const markIncluded = async () => {
    const result = clearingResult.value;
    if (!result || includeBusy.value) return;
    if (!clearingRunId.value.trim()) {
      showToast({ tone: "warning", message: t("Enter the reconciliation run ID first") });
      return;
    }
    const entryIds = result.rows.map((row) => String(row.id)).filter(Boolean);
    if (entryIds.length === 0) {
      showToast({ tone: "warning", message: t("No clearing rows to include") });
      return;
    }
    includeBusy.value = true;
    try {
      const response = await api<{ updated: number }>("/portal-api/clearing/mark-included", {
        method: "POST",
        body: { entryIds, runId: clearingRunId.value.trim() },
      });
      showToast({ tone: "success", message: `${t("Statement entries marked included")}: ${response.updated ?? 0}` });
      await loadPools();
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    } finally {
      includeBusy.value = false;
    }
  };

  const downloadClearingCsv = () => {
    const csv = clearingResult.value?.csv ?? "";
    if (!csv) return;
    triggerBlobDownload(new Blob([csv], { type: "text/csv;charset=utf-8" }), `clearing-statement-${todayIso()}.csv`);
  };

  const settlePool = async (pool: ClearingPool) => {
    const ok = await askConfirm({
      title: t("Settle clearing pool"),
      message: `${t("Settle clearing pool confirmation")} ${pool.gateway_code} (${pool.currency ?? "LYD"})?`,
      confirmLabel: t("Settle"),
      tone: "danger",
    });
    if (!ok) return;
    try {
      const response = await api<{ settled: number }>("/portal-api/clearing/settle", {
        method: "POST",
        body: {
          gatewayCode: pool.gateway_code,
          railCode: pool.rail_code,
          currency: pool.currency || "LYD",
        },
      });
      showToast({ tone: "success", message: `${t("Clearing pool settled")}: ${response.settled ?? 0}` });
      await loadPools();
      clearingResult.value = null;
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    }
  };

  const statusLabel = (value: string): string => t(ACCOUNT_STATUS_KEYS[value] ?? value);
  const instrumentLabel = (value: string): string => t(INSTRUMENT_TYPE_KEYS[value] ?? value);

  const accountHeaders: TableHeader<AccountRow>[] = [
    {
      key: "identifier",
      label: "Identifier",
      Value: ({ row }) => <span class="fr-mono">{row.identifier}</span>,
    },
    {
      key: "holder_name",
      label: "Holder",
      Value: ({ row }) => <span>{row.holder_name}</span>,
    },
    {
      key: "provider",
      label: "Provider",
      Value: ({ row }) => <PgMetaPill label={row.gateway_code} value={row.rail_code} tone="info" mono />,
    },
    {
      key: "instrument_type",
      label: "Instrument",
      Value: ({ row }) => <PgText type="caption">{instrumentLabel(row.instrument_type)}</PgText>,
    },
    {
      key: "currency",
      label: "Currency",
      Value: ({ row }) => <span class="fr-mono">{row.currency || "LYD"}</span>,
    },
    {
      key: "status",
      label: "Status",
      Value: ({ row }) => <PgStatusBadge status={row.status} label={statusLabel(row.status)} size="sm" />,
    },
    {
      key: "available_balance_lyd",
      label: "Available",
      Value: ({ row }) => <span class="pg-money pg-tabular">{row.available_balance_lyd}</span>,
    },
    {
      key: "reserved_balance_lyd",
      label: "Reserved",
      Value: ({ row }) => <span class="pg-money pg-tabular">{row.reserved_balance_lyd}</span>,
    },
    {
      key: "daily_limit_lyd",
      label: "Daily limit",
      Value: ({ row }) => (
        <span class="pg-tabular">{`${row.daily_spent_lyd} / ${row.daily_limit_lyd}`}</span>
      ),
    },
    {
      key: "otp_fault",
      label: "OTP / fault",
      Value: ({ row }) => (
        <div class="fr-pill-row">
          {row.static_otp ? <span class="fr-code-inline">{row.static_otp}</span> : null}
          {row.preset_fault ? <PgMetaPill label={row.preset_fault} tone="warning" mono /> : null}
          {!row.static_otp && !row.preset_fault ? <PgText muted>—</PgText> : null}
        </div>
      ),
    },
    {
      key: "merchant_id",
      label: "Merchant",
      Value: ({ row }) =>
        row.merchant_id ? <span class="fr-mono">{row.merchant_id}</span> : <PgMetaPill label={t("Global / shared")} tone="neutral" />,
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
              key: "edit",
              label: t("Edit account"),
              icon: "mdi-pencil-outline",
              onClick: () => openEdit(row),
            },
            {
              key: "restore",
              label: t("Restore preset"),
              icon: "mdi-restore",
              disabled: !row.merchant_id,
              dividerBefore: true,
              onClick: () => void restorePreset(row),
            },
          ]}
        />
      ),
    },
  ];

  const movementHeaders: TableHeader<any>[] = [
    { key: "created_at", label: "Time", Value: ({ row }) => <span class="fr-mono">{formatDateTime(row.created_at, String(current?.value ?? "en"))}</span> },
    { key: "direction", label: "Direction", Value: ({ row }) => <PgStatusBadge status={row.direction} label={String(row.direction ?? "")} toneOverride={row.direction === "CREDIT" ? "success" : "warning"} showDot={false} size="sm" /> },
    { key: "amount_lyd", label: "Amount", Value: ({ row }) => <span class="pg-money pg-tabular">{String(row.amount_lyd ?? "")}</span> },
    { key: "available_before_lyd", label: "Before", Value: ({ row }) => <span class="pg-tabular">{String(row.available_before_lyd ?? "")}</span> },
    { key: "available_after_lyd", label: "After", Value: ({ row }) => <span class="pg-tabular">{String(row.available_after_lyd ?? "")}</span> },
    { key: "reason", label: "Reason", Value: ({ row }) => <span>{String(row.reason ?? "")}</span> },
    { key: "actor", label: "Actor", Value: ({ row }) => <span class="fr-mono">{String(row.actor ?? "")}</span> },
  ];

  const holdHeaders: TableHeader<any>[] = [
    { key: "transaction_id", label: "Transaction", Value: ({ row }) => <span class="fr-mono">{String(row.transaction_id ?? "")}</span> },
    { key: "amount_lyd", label: "Amount", Value: ({ row }) => <span class="pg-money pg-tabular">{String(row.amount_lyd ?? "")}</span> },
    { key: "state", label: "State", Value: ({ row }) => <PgStatusBadge status={String(row.state ?? "")} label={String(row.state ?? "")} showDot={false} size="sm" /> },
    { key: "expires_at", label: "Expires", Value: ({ row }) => <span class="fr-mono">{row.expires_at ? formatDateTime(row.expires_at, String(current?.value ?? "en")) : "—"}</span> },
    { key: "created_at", label: "Created", Value: ({ row }) => <span class="fr-mono">{formatDateTime(row.created_at, String(current?.value ?? "en"))}</span> },
  ];

  const poolHeaders: TableHeader<ClearingPool>[] = [
    { key: "gateway_code", label: "Gateway", Value: ({ row }) => <PgMetaPill label={row.gateway_code} value={row.rail_code} tone="info" mono /> },
    { key: "currency", label: "Currency", Value: ({ row }) => <span class="fr-mono">{row.currency ?? "LYD"}</span> },
    { key: "pending_settlement_lyd", label: "Pending settlement", Value: ({ row }) => <span class="pg-money pg-tabular">{row.pending_settlement_lyd}</span> },
    { key: "settled_lyd", label: "Settled", Value: ({ row }) => <span class="pg-money pg-tabular">{row.settled_lyd}</span> },
    { key: "accumulated_gateway_fee_lyd", label: "Accumulated fees", Value: ({ row }) => <span class="pg-money pg-tabular">{row.accumulated_gateway_fee_lyd}</span> },
    { key: "tx_count", label: "Transactions", Value: ({ row }) => <span class="pg-tabular">{row.tx_count}</span> },
    { key: "updated_at", label: "Updated", Value: ({ row }) => <span class="fr-mono">{formatDateTime(row.updated_at, String(current?.value ?? "en"))}</span> },
    {
      key: "actions",
      label: "Actions",
      sortable: false,
      Value: ({ row }) => (
        <PgButton size="sm" variant="outlined" loading={poolsLoading.value} onClick={() => void settlePool(row)}>
          {t("Settle")}
        </PgButton>
      ),
    },
  ];

  const clearingHeaders: TableHeader<any>[] = [
    { key: "ourReference", label: "Reference", Value: ({ row }) => <span class="fr-mono">{String(row.ourReference ?? "")}</span> },
    { key: "providerReference", label: "Provider reference", Value: ({ row }) => <span class="fr-mono">{String(row.providerReference ?? "")}</span> },
    { key: "gatewayCode", label: "Gateway", Value: ({ row }) => <PgMetaPill label={String(row.gatewayCode ?? "")} value={String(row.railCode ?? "")} tone="info" mono /> },
    { key: "currency", label: "Currency", Value: ({ row }) => <span class="fr-mono">{String(row.currency ?? "LYD")}</span> },
    { key: "entryType", label: "Entry type", Value: ({ row }) => <PgStatusBadge status={row.entryType} label={String(row.entryType ?? "")} toneOverride={row.entryType === "REFUND" ? "warning" : "success"} showDot={false} size="sm" /> },
    { key: "amountLyd", label: "Amount", Value: ({ row }) => <span class="pg-money pg-tabular">{String(row.amountLyd ?? "")}</span> },
    { key: "gatewayFeeLyd", label: "Fee", Value: ({ row }) => <span class="pg-money pg-tabular">{String(row.gatewayFeeLyd ?? "")}</span> },
    { key: "createdAt", label: "Created", Value: ({ row }) => <span class="fr-mono">{formatDateTime(row.createdAt, String(current?.value ?? "en"))}</span> },
  ];

  const detailValue = (): AccountRow | null => detail.value;
  const clearedPools = (): number => pools.value.filter((pool) => isZeroMoney(pool.pending_settlement_lyd)).length;
  const pendingSettlementSummary = (): string => {
    if (pools.value.length === 0) return formatMoney("0", { currency: "LYD", precision: 4 });
    const grouped = new Map<string, string[]>();
    for (const pool of pools.value) {
      const code = String(pool.currency || "LYD").toUpperCase();
      const bucket = grouped.get(code);
      if (bucket) bucket.push(pool.pending_settlement_lyd);
      else grouped.set(code, [pool.pending_settlement_lyd]);
    }
    return Array.from(grouped.entries())
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([code, values]) => formatMoney(sumMoney(values), { currency: code, precision: 4 }))
      .join(" · ");
  };

  watch(tab, (value) => {
    if (value === "clearing") void loadPools();
  });

  watch(
    [clearingFrom, clearingTo, clearingGateway, clearingMerchant, clearingCurrency, clearingIncludeSettled, clearingIncludeIncluded],
    () => {
      clearingResult.value = null;
      clearingError.value = "";
    },
  );

  onMounted(() => {
    if (typeof route.query.tab === "string" && route.query.tab === "clearing") tab.value = "clearing";
    void loadProviders();
    void loadAccounts(1);
    void loadPools();
  });

  return () => (
    <PortalLayout>
      <PgPageHeader
        title={t("Accounts & clearing")}
        subtitle={t("Test customer accounts, balances, limits, OTPs, holds, movements, merchant clearing pools and statement inclusion.")}
        v-slots={{
          actions: () => (<>
              <PgButton variant="outlined" size="sm" prependIcon="mdi-refresh" loading={loading.value || poolsLoading.value} onClick={() => { if (tab.value === "clearing") void loadPools(); else void loadAccounts(); }}>
                {t("Refresh")}
              </PgButton>
              <PgButton variant="outlined-danger" size="sm" prependIcon="mdi-restore" onClick={() => { resetError.value = ""; resetOpen.value = true; }}>
                {t("Reset accounts")}
              </PgButton>
              <PgButton variant="primary" size="sm" prependIcon="mdi-plus" onClick={openCreate}>
                {t("Create account")}
              </PgButton>
            </>
          ),
        }}
      />
      <div class="fr-page-section">
        <div class="fr-tabs-scroll">
          <PgSegmentedTabs
            modelValue={tab.value}
            tabs={tabs.value}
            ariaLabel={t("Accounts and clearing sections")}
            onUpdate:modelValue={(value: string) => {
              tab.value = value;
            }}
          />
        </div>

        {tab.value === "accounts" ? (
          <>
            {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}
            <PgCard title={t("Account filters")} subtitle={`${total.value} ${t("matching accounts")}`}>
              <div class="fr-field-grid">
                <div class="pg-field-wrapper">
                  <label>{t("Search")}</label>
                  <PgTextField aria-label={t("Search")}
                    density="compact"
                    variant="outlined"
                    hideDetails
                    clearable
                    prependInnerIcon="mdi-magnify"
                    placeholder={t("Identifier, holder or notes")}
                    modelValue={search.value}
                    onUpdate:modelValue={(value: string) => {
                      search.value = value ?? "";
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
                  <label>{t("Merchant ID")}</label>
                  <PgTextField aria-label={t("Merchant ID")}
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
                  <label>{t("Instrument type")}</label>
                  <PgAutocomplete aria-label={t("Instrument type")}
                    density="compact"
                    variant="outlined"
                    hideDetails
                    items={instrumentOptions.value}
                    modelValue={instrumentType.value}
                    onUpdate:modelValue={(value: string) => {
                      instrumentType.value = value ?? "";
                    }}
                  />
                </div>
                <div class="pg-field-wrapper">
                  <label>{t("Scope")}</label>
                  <PgAutocomplete aria-label={t("Scope")}
                    density="compact"
                    variant="outlined"
                    hideDetails
                    items={scopeOptions.value}
                    modelValue={scope.value}
                    onUpdate:modelValue={(value: string) => {
                      scope.value = value ?? "";
                    }}
                  />
                </div>
              </div>
              <div class="d-flex justify-end flex-wrap ga-2" style={{ marginTop: "14px" }}>
                <PgButton size="sm" variant="outlined" onClick={resetFilters}>
                  {t("Reset filters")}
                </PgButton>
                <PgButton size="sm" variant="primary" prependIcon="mdi-magnify" loading={loading.value} onClick={applyFilters}>
                  {t("Apply filters")}
                </PgButton>
              </div>
            </PgCard>
            <AppTable
              title={t("Test accounts")}
              headers={accountHeaders}
              rows={accounts.value}
              loading={loading.value}
              total={total.value}
              page={page.value}
              pageSize={pageSize}
              onPageChange={(next) => void loadAccounts(next)}
              onRefresh={() => void loadAccounts()}
              searchable={false}
              emptyTitle={t("No accounts found")}
              emptyDescription={t("Create a test account or reset shared presets.")}
              onRowClick={(row) => openDetail(row)}
            />
          </>
        ) : null}

        {tab.value === "clearing" ? (
          <>
            {poolsError.value ? <PgAlert tone="danger">{poolsError.value}</PgAlert> : null}
            <PgMetricStrip
              items={[
                { key: "pools", label: t("Clearing pools"), value: pools.value.length, icon: "mdi-bank-transfer" },
                { key: "settled", label: t("Pools with nothing pending"), value: clearedPools(), icon: "mdi-check-circle-outline" },
                {
                  key: "pending",
                  label: t("Pending settlement total"),
                  value: pendingSettlementSummary(),
                  icon: "mdi-cash-sync",
                },
              ]}
              loading={poolsLoading.value}
            />
            <PgCard
              title={t("Merchant clearing pools")}
              subtitle={t("Aggregated settlement position per gateway and currency.")}
              v-slots={{
                headerActions: () => (
                  <PgButton size="sm" variant="outlined" prependIcon="mdi-refresh" loading={poolsLoading.value} onClick={() => void loadPools()}>
                    {t("Refresh")}
                  </PgButton>
                ),
              }}
            >
              {pools.value.length === 0 ? (
                <PgText muted>{poolsLoading.value ? t("Loading clearing pools…") : t("No clearing pools yet.")}</PgText>
              ) : (
                <PgTable items={pools.value} headers={poolHeaders} searchable={false} density="compact" />
              )}
            </PgCard>
            <PgCard title={t("Clearing statement generator")} subtitle={t("Preview entries, download CSV and mark entries included in a reconciliation run.")}>
              <div class="fr-page-section">
                <div class="fr-field-grid">
                  <div class="pg-field-wrapper">
                    <label>{t("From")}</label>
                    <PgDateInput aria-label={t("From")}
                      density="compact"
                      hideDetails
                      modelValue={clearingFrom.value}
                      onUpdate:modelValue={(value: string) => {
                        clearingFrom.value = value ?? "";
                      }}
                    />
                  </div>
                  <div class="pg-field-wrapper">
                    <label>{t("To")}</label>
                    <PgDateInput aria-label={t("To")}
                      density="compact"
                      hideDetails
                      modelValue={clearingTo.value}
                      onUpdate:modelValue={(value: string) => {
                        clearingTo.value = value ?? "";
                      }}
                    />
                  </div>
                  <div class="pg-field-wrapper">
                    <label>{t("Gateway")}</label>
                    <PgAutocomplete aria-label={t("Gateway")}
                      density="compact"
                      variant="outlined"
                      hideDetails
                      items={providerOptions.value}
                      modelValue={clearingGateway.value}
                      onUpdate:modelValue={(value: string) => {
                        clearingGateway.value = value ?? "";
                      }}
                    />
                  </div>
                  <div class="pg-field-wrapper">
                    <label>{t("Merchant ID")}</label>
                    <PgTextField aria-label={t("Merchant ID")}
                      density="compact"
                      variant="outlined"
                      hideDetails
                      clearable
                      placeholder={t("Simulated merchant UUID")}
                      modelValue={clearingMerchant.value}
                      onUpdate:modelValue={(value: string) => {
                        clearingMerchant.value = value ?? "";
                      }}
                    />
                  </div>
                  <div class="pg-field-wrapper">
                    <label>{t("Currency")}</label>
                    <PgAutocomplete aria-label={t("Currency")}
                      density="compact"
                      variant="outlined"
                      hideDetails
                      items={currencyOptions.value}
                      modelValue={clearingCurrency.value}
                      onUpdate:modelValue={(value: string) => {
                        clearingCurrency.value = value ?? "";
                      }}
                    />
                  </div>
                </div>
                <div class="d-flex flex-wrap align-center ga-4">
                  <PgSwitch
                    label={t("Include already settled entries")}
                    modelValue={clearingIncludeSettled.value}
                    onUpdate:modelValue={(value: boolean) => {
                      clearingIncludeSettled.value = value === true;
                    }}
                  />
                  <PgSwitch
                    label={t("Include entries already in a statement")}
                    modelValue={clearingIncludeIncluded.value}
                    onUpdate:modelValue={(value: boolean) => {
                      clearingIncludeIncluded.value = value === true;
                    }}
                  />
                </div>
                <div class="d-flex justify-end flex-wrap ga-2">
                  <PgButton size="sm" variant="primary" prependIcon="mdi-file-chart-outline" loading={clearingBusy.value} onClick={() => void clearStatement()}>
                    {t("Preview clearing statement")}
                  </PgButton>
                </div>
                {clearingError.value ? <PgAlert tone="danger">{clearingError.value}</PgAlert> : null}
                {clearingResult.value ? (
                  <div class="fr-page-section">
                    <PgMetricStrip
                      items={[
                        { key: "gross", label: `${t("Gross")}${clearingResult.value.currency ? ` (${clearingResult.value.currency})` : ""}`, value: clearingResult.value.totals.grossLyd, icon: "mdi-trending-up" },
                        { key: "refunds", label: t("Refunds"), value: clearingResult.value.totals.refundsLyd, icon: "mdi-trending-down" },
                        { key: "net", label: t("Net settlement"), value: clearingResult.value.totals.netLyd, icon: "mdi-cash-multiple" },
                        { key: "fees", label: t("Fees"), value: clearingResult.value.totals.feesLyd, icon: "mdi-percent-outline" },
                      ]}
                    />
                    {clearingResult.value.byCurrency && Object.keys(clearingResult.value.byCurrency).length > 0 ? (
                      <div class="fr-pill-row">
                        <PgText type="caption" muted>{`${t("Totals grouped by currency")}:`}</PgText>
                        {Object.entries(clearingResult.value.byCurrency).map(([code, totals]) => (
                          <PgMetaPill
                            key={code}
                            label={code}
                            value={`${t("Net settlement")} ${totals.netLyd} · ${t("Fees")} ${totals.feesLyd}`}
                            tone="info"
                          />
                        ))}
                      </div>
                    ) : null}
                    <div class="d-flex flex-wrap align-center ga-2 justify-space-between">
                      <PgButton size="sm" variant="outlined" prependIcon="mdi-download" disabled={!clearingResult.value.csv} onClick={downloadClearingCsv}>
                        {t("Download clearing CSV")}
                      </PgButton>
                      <div class="d-flex flex-wrap align-center ga-2">
                        <div style={{ minWidth: "220px" }}>
                          <PgTextField
                            density="compact"
                            variant="outlined"
                            hideDetails
                            placeholder={t("Reconciliation run ID")}
                            modelValue={clearingRunId.value}
                            onUpdate:modelValue={(value: string) => {
                              clearingRunId.value = value ?? "";
                            }}
                          />
                        </div>
                        <PgButton size="sm" variant="primary" loading={includeBusy.value} onClick={() => void markIncluded()}>
                          {t("Mark statement included")}
                        </PgButton>
                      </div>
                    </div>
                    {clearingResult.value.rows.length === 0 ? (
                      <PgText muted>{t("No clearing entries match this window and filters.")}</PgText>
                    ) : (
                      <PgTable items={clearingResult.value.rows} headers={clearingHeaders} searchable={false} density="compact" />
                    )}
                  </div>
                ) : null}
              </div>
            </PgCard>
          </>
        ) : null}
      </div>

      <PgFormModal
        modelValue={createOpen.value}
        onUpdate:modelValue={(value: boolean) => (createOpen.value = value)}
        title={t("Create test account")}
        subtitle={t("Simulated payer account for provider testing.")}
        size="lg"
        loading={createBusy.value}
        error={createError.value}
        v-slots={{
          footer: () => (
            <>
              <PgButton variant="outlined" disabled={createBusy.value} onClick={() => (createOpen.value = false)}>
                {t("Cancel")}
              </PgButton>
              <PgButton variant="primary" loading={createBusy.value} onClick={() => void createAccount()}>
                {t("Create account")}
              </PgButton>
            </>
          ),
        }}
      >
        <div class="fr-field-grid">
          <div class="pg-field-wrapper">
            <label>{t("Provider")}</label>
            <PgAutocomplete aria-label={t("Provider")}
              density="compact"
              variant="outlined"
              hideDetails
              items={createProviderOptions.value}
              modelValue={createProvider.value}
              onUpdate:modelValue={(value: string) => selectCreateProvider(value ?? "")}
            />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Rail code")}</label>
            <PgTextField aria-label={t("Rail code")} density="compact" variant="outlined" hideDetails modelValue={createRail.value} onUpdate:modelValue={(value: string) => { createRail.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Gateway code")}</label>
            <PgTextField aria-label={t("Gateway code")} density="compact" variant="outlined" hideDetails modelValue={createGateway.value} onUpdate:modelValue={(value: string) => { createGateway.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Merchant ID (optional)")}</label>
            <PgTextField aria-label={t("Merchant ID (optional)")} density="compact" variant="outlined" hideDetails clearable placeholder={t("UUID of the simulated merchant")} modelValue={createMerchant.value} onUpdate:modelValue={(value: string) => { createMerchant.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Instrument type")}</label>
            <PgAutocomplete aria-label={t("Instrument type")} density="compact" variant="outlined" hideDetails items={createInstrumentOptions.value} modelValue={createInstrument.value} onUpdate:modelValue={(value: string) => { createInstrument.value = value ?? "MOBILE_WALLET"; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Status")}</label>
            <PgAutocomplete aria-label={t("Status")} density="compact" variant="outlined" hideDetails items={accountStatusOptions.value} modelValue={createStatus.value} onUpdate:modelValue={(value: string) => { createStatus.value = value ?? "ACTIVE"; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Currency")}</label>
            <PgAutocomplete aria-label={t("Currency")} density="compact" variant="outlined" hideDetails items={CURRENCY_CODES.map((code) => ({ label: code, value: code }))} modelValue={createCurrency.value} onUpdate:modelValue={(value: string) => { createCurrency.value = value || "LYD"; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Identifier")}</label>
            <PgTextField aria-label={t("Identifier")} density="compact" variant="outlined" hideDetails modelValue={createIdentifier.value} onUpdate:modelValue={(value: string) => { createIdentifier.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Holder name")}</label>
            <PgTextField aria-label={t("Holder name")} density="compact" variant="outlined" hideDetails modelValue={createHolder.value} onUpdate:modelValue={(value: string) => { createHolder.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Secret PIN")}</label>
            <PgTextField aria-label={t("Secret PIN")} density="compact" variant="outlined" hideDetails modelValue={createPin.value} onUpdate:modelValue={(value: string) => { createPin.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Expiry")}</label>
            <PgTextField aria-label={t("Expiry")} density="compact" variant="outlined" hideDetails modelValue={createExpiry.value} onUpdate:modelValue={(value: string) => { createExpiry.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Available balance (LYD)")}</label>
            <PgTextField aria-label={t("Available balance (LYD)")} density="compact" variant="outlined" hideDetails modelValue={createAvailable.value} onUpdate:modelValue={(value: string) => { createAvailable.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Daily limit (LYD)")}</label>
            <PgTextField aria-label={t("Daily limit (LYD)")} density="compact" variant="outlined" hideDetails modelValue={createLimit.value} onUpdate:modelValue={(value: string) => { createLimit.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Static OTP (4–8 digits, optional)")}</label>
            <PgTextField aria-label={t("Static OTP (4–8 digits, optional)")} density="compact" variant="outlined" hideDetails clearable modelValue={createOtp.value} onUpdate:modelValue={(value: string) => { createOtp.value = value ?? ""; }} />
          </div>
        </div>
        <div class="pg-field-wrapper" style={{ marginTop: "14px" }}>
          <label>{t("Notes")}</label>
          <PgTextarea density="compact" variant="outlined" hideDetails rows={2} modelValue={createNotes.value} onUpdate:modelValue={(value: string) => { createNotes.value = value ?? ""; }} />
        </div>
      </PgFormModal>

      <PgFormModal
        modelValue={editOpen.value}
        onUpdate:modelValue={(value: boolean) => (editOpen.value = value)}
        title={t("Edit test account")}
        subtitle={editing.value ? `${editing.value.identifier} · ${editing.value.holder_name}` : ""}
        size="lg"
        loading={editBusy.value}
        error={editError.value}
        v-slots={{
          footer: () => (
            <>
              <PgButton variant="outlined" disabled={editBusy.value} onClick={() => (editOpen.value = false)}>
                {t("Cancel")}
              </PgButton>
              <PgButton variant="primary" loading={editBusy.value} onClick={() => void saveEdit()}>
                {t("Save changes")}
              </PgButton>
            </>
          ),
        }}
      >
        <div class="fr-field-grid">
          <div class="pg-field-wrapper">
            <label>{t("Available balance (LYD)")}</label>
            <PgTextField aria-label={t("Available balance (LYD)")} density="compact" variant="outlined" hideDetails modelValue={editAvailable.value} onUpdate:modelValue={(value: string) => { editAvailable.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Quick preset")}</label>
            <PgAutocomplete aria-label={t("Quick preset")} density="compact" variant="outlined" hideDetails items={quickOptions.value} modelValue={editQuick.value} onUpdate:modelValue={(value: string) => { editQuick.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Link amount (LYD, for link preset)")}</label>
            <PgTextField aria-label={t("Link amount (LYD, for link preset)")} density="compact" variant="outlined" hideDetails disabled={editQuick.value !== "SET_LINK_AMOUNT"} modelValue={editLinkAmount.value} onUpdate:modelValue={(value: string) => { editLinkAmount.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Daily limit (LYD)")}</label>
            <PgTextField aria-label={t("Daily limit (LYD)")} density="compact" variant="outlined" hideDetails modelValue={editLimit.value} onUpdate:modelValue={(value: string) => { editLimit.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Status")}</label>
            <PgAutocomplete aria-label={t("Status")} density="compact" variant="outlined" hideDetails items={accountStatusOptions.value} modelValue={editStatus.value} onUpdate:modelValue={(value: string) => { editStatus.value = value ?? "ACTIVE"; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Static OTP (4–8 digits)")}</label>
            <PgTextField aria-label={t("Static OTP (4–8 digits)")} density="compact" variant="outlined" hideDetails modelValue={editOtp.value} onUpdate:modelValue={(value: string) => { editOtp.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Preset fault")}</label>
            <PgTextField aria-label={t("Preset fault")} density="compact" variant="outlined" hideDetails modelValue={editFault.value} onUpdate:modelValue={(value: string) => { editFault.value = value ?? ""; }} />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Reason (audit note)")}</label>
            <PgTextField aria-label={t("Reason (audit note)")} density="compact" variant="outlined" hideDetails modelValue={editReason.value} onUpdate:modelValue={(value: string) => { editReason.value = value ?? ""; }} />
          </div>
        </div>
        <div class="d-flex flex-wrap ga-4" style={{ marginTop: "12px" }}>
          <PgSwitch label={t("Clear static OTP")} modelValue={editClearOtp.value} onUpdate:modelValue={(value: boolean) => { editClearOtp.value = value === true; }} />
          <PgSwitch label={t("Clear preset fault")} modelValue={editClearFault.value} onUpdate:modelValue={(value: boolean) => { editClearFault.value = value === true; }} />
        </div>
      </PgFormModal>

      <PgDrawer
        modelValue={detailOpen.value}
        onUpdate:modelValue={(value: boolean) => (detailOpen.value = value)}
        title={detailValue()?.holder_name || t("Account detail")}
        subtitle={detailValue() ? `${detailValue()!.identifier} · ${detailValue()!.gateway_code}` : ""}
        width={860}
        v-slots={{
          footer: () => (
            <>
              <PgButton variant="outlined" onClick={() => (detailOpen.value = false)}>
                {t("Close")}
              </PgButton>
              {detailValue() ? (
                <PgButton variant="primary" prependIcon="mdi-pencil-outline" onClick={() => openEdit(detailValue()!)}>
                  {t("Edit account")}
                </PgButton>
              ) : null}
            </>
          ),
        }}
      >
        {detailError.value ? <PgAlert tone="danger">{detailError.value}</PgAlert> : null}
        {detailLoading.value && !detail.value ? <PgText muted>{t("Loading account…")}</PgText> : null}
        {detail.value ? (
          <div class="fr-page-section">
            <div class="fr-tabs-scroll">
              <PgSegmentedTabs
                modelValue={detailTab.value}
                tabs={detailTabs.value}
                ariaLabel={t("Account detail sections")}
                size="sm"
                onUpdate:modelValue={(value: string) => {
                  detailTab.value = value;
                }}
              />
            </div>
            {detailTab.value === "overview" ? (
              <div class="fr-page-section">
                <div class="fr-pill-row">
                  <PgStatusBadge status={detail.value.status} label={statusLabel(detail.value.status)} />
                  <PgMetaPill label={t("Instrument")} value={instrumentLabel(detail.value.instrument_type)} />
                  <PgMetaPill label={t("Currency")} value={detail.value.currency} mono />
                  <PgMetaPill label={t("Execution plane")} value={detail.value.execution_plane ?? "—"} mono />
                </div>
                <PgCard title={t("Account fields")}>
                  <PgDescriptionList
                    columns={2}
                    items={[
                      { label: t("Account ID"), value: detail.value.id, mono: true },
                      { label: t("Identifier"), value: detail.value.identifier, mono: true },
                      { label: t("Holder name"), value: detail.value.holder_name },
                      { label: t("Provider / rail"), value: `${detail.value.gateway_code} / ${detail.value.rail_code}`, mono: true },
                      { label: t("Merchant ID"), value: detail.value.merchant_id ?? "—", mono: true },
                      { label: t("Available balance"), value: detail.value.available_balance_lyd, mono: true },
                      { label: t("Reserved balance"), value: detail.value.reserved_balance_lyd, mono: true },
                      { label: t("Daily limit"), value: detail.value.daily_limit_lyd, mono: true },
                      { label: t("Daily spent"), value: detail.value.daily_spent_lyd, mono: true },
                      { label: t("Daily spent date"), value: detail.value.daily_spent_date ?? "—" },
                      { label: t("Secret PIN"), value: detail.value.secret_pin, mono: true },
                      { label: t("Expiry"), value: detail.value.expiry ?? "—", mono: true },
                      { label: t("Static OTP"), value: detail.value.static_otp ?? "—", mono: true },
                      { label: t("Preset fault"), value: detail.value.preset_fault ?? "—", mono: true },
                      { label: t("Notes"), value: detail.value.notes ?? "—" },
                      { label: t("Created"), value: formatDateTime(detail.value.created_at, String(current?.value ?? "en")) },
                      { label: t("Updated"), value: formatDateTime(detail.value.updated_at, String(current?.value ?? "en")) },
                    ] as any}
                  />
                </PgCard>
                <div class="d-flex flex-wrap ga-2">
                  <PgButton variant="outlined" size="sm" prependIcon="mdi-restore" disabled={!detail.value.merchant_id} onClick={() => void restorePreset(detail.value!)}>
                    {t("Restore preset")}
                  </PgButton>
                  <PgButton variant="outlined" size="sm" prependIcon="mdi-pencil-outline" onClick={() => openEdit(detail.value!)}>
                    {t("Edit account")}
                  </PgButton>
                </div>
              </div>
            ) : null}
            {detailTab.value === "movements" ? (
              <PgCard title={t("Movements")} noPadding>
                {movements.value.length === 0 ? (
                  <PgEmptyState compact title={t("No movements recorded for this account.")} icon="mdi-swap-horizontal-circle-outline" />
                ) : (
                  <PgTable items={movements.value} headers={movementHeaders} searchable={false} density="compact" />
                )}
              </PgCard>
            ) : null}
            {detailTab.value === "holds" ? (
              <PgCard title={t("Holds")} noPadding>
                {holds.value.length === 0 ? (
                  <PgEmptyState compact title={t("No holds recorded for this account.")} icon="mdi-lock-outline" />
                ) : (
                  <PgTable items={holds.value} headers={holdHeaders} searchable={false} density="compact" />
                )}
              </PgCard>
            ) : null}
          </div>
        ) : null}
      </PgDrawer>

      <PgDialog
        modelValue={resetOpen.value}
        onUpdate:modelValue={(value: boolean) => (resetOpen.value = value)}
        title={t("Reset test accounts")}
        subtitle={t("Deletes merchant-owned copies (or all accounts when no merchant is given) and restores shared presets.")}
        size="sm"
        v-slots={{
          footer: () => (
            <>
              <PgButton variant="outlined" disabled={resetBusy.value} onClick={() => (resetOpen.value = false)}>
                {t("Cancel")}
              </PgButton>
              <PgButton variant="danger" loading={resetBusy.value} onClick={() => void resetAccounts()}>
                {t("Reset accounts")}
              </PgButton>
            </>
          ),
        }}
      >
        <div class="fr-page-section">
          {resetError.value ? <PgAlert tone="danger">{resetError.value}</PgAlert> : null}
          <PgAlert tone="warning" density="compact">
            {t("Resetting accounts removes merchant-scoped test accounts and restores the shared presets. This cannot be undone.")}
          </PgAlert>
          <div class="pg-field-wrapper">
            <label>{t("Merchant ID (optional)")}</label>
            <PgTextField aria-label={t("Merchant ID (optional)")}
              density="compact"
              variant="outlined"
              hideDetails
              clearable
              placeholder={t("Leave empty to reset all merchant accounts and presets")}
              modelValue={resetMerchant.value}
              onUpdate:modelValue={(value: string) => {
                resetMerchant.value = value ?? "";
              }}
            />
          </div>
        </div>
      </PgDialog>
    </PortalLayout>
  );
});

export default AccountsPage;
