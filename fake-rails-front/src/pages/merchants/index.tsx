import { dc } from "@/utils/dc";
import { computed, onMounted, ref, watch } from "vue";
import { useRouter } from "vue-router";
import {
  PgAlert,
  PgButton,
  PgCard,
  PgDescriptionList,
  PgDialog,
  PgDivider,
  PgFormModal,
  PgIcon,
  PgMetaPill,
  PgPageHeader,
  PgStatusBadge,
  PgTable,
  PgText,
  PgTextField,
  PgAutocomplete,
  PgMetricStrip,
  TableRowActions,
  showToast,
  useLocale,
  type TableHeader,
} from "@pg/ui";
import PortalLayout from "@/layouts/portal";
import AppTable from "@/components/AppTable";
import JsonBlock from "@/components/JsonBlock";
import { api, type TesterUser } from "@/utils/api";
import { askConfirm } from "@/utils/confirm";
import { describeError } from "@/utils/errors";
import { formatDateTime } from "@/utils/format";
import {
  AUTH_PROFILE_KEYS,
  CREDENTIAL_EXPIRY_MAX_SECONDS,
  CREDENTIAL_SCHEMES,
  CREDENTIAL_SCHEME_KEYS,
  CREDENTIAL_STATUS_KEYS,
  FAILURE_MODE_KEYS,
  ACCOUNT_STATUS_KEYS,
  collectionModeKey,
  phaseLabelKey,
} from "@/utils/labels";
import { fetchProviderManifest, type ProviderManifest } from "@/utils/providerDocs";
import type { AccountRow, CredentialRow, ProviderDescriptor, TransactionRow } from "@/types/api";

interface IssuedCredentialResponse {
  credential: CredentialRow;
  apiKey: string;
  apiSecret: string;
  token: string;
}

interface MerchantGroup {
  id: string | null;
  label: string;
  credentials: number;
  accounts: number;
  transactions: number;
}

const MerchantsPage = dc(() => {
  const { t, current } = useLocale();
  const router = useRouter();
  const loading = ref(true);
  const error = ref("");
  const providers = ref<ProviderDescriptor[]>([]);
  const credentials = ref<CredentialRow[]>([]);
  const accounts = ref<AccountRow[]>([]);
  const transactions = ref<TransactionRow[]>([]);
  const statusFilter = ref("");
  const providerFilter = ref("");
  const selectedMerchant = ref<string | null | undefined>(undefined);

  const issueOpen = ref(false);
  const issueBusy = ref(false);
  const issueError = ref("");
  const issueProvider = ref("");
  const issueMerchant = ref("");
  const issueLabel = ref("");
  const issueScheme = ref("API_KEY");
  const issueExpiry = ref("");
  const issued = ref<IssuedCredentialResponse | null>(null);
  const issuedOpen = ref(false);

  const personaProvider = ref("");
  const personaManifest = ref<ProviderManifest | null>(null);
  const personaLoom = ref(false);
  const personaError = ref("");

  const loadAllAccounts = async (): Promise<AccountRow[]> => {
    const collected: AccountRow[] = [];
    let nextPage = 1;
    for (let guard = 0; guard < 25; guard += 1) {
      const response = await api<{ accounts: AccountRow[]; total?: number }>(
        `/portal-api/accounts?page=${nextPage}&pageSize=200`,
      );
      const batch = response.accounts ?? [];
      collected.push(...batch);
      const total = Number(response.total ?? collected.length);
      if (batch.length === 0 || collected.length >= total || nextPage >= 100) break;
      nextPage += 1;
    }
    return collected;
  };

  const load = async () => {
    loading.value = true;
    error.value = "";
    try {
      const [providersResponse, credentialsResponse, loadedAccounts, transactionsResponse] = await Promise.all([
        api<{ providers: ProviderDescriptor[] }>("/portal-api/providers"),
        api<{ credentials: CredentialRow[] }>("/portal-api/credentials"),
        loadAllAccounts(),
        api<{ rows: TransactionRow[] }>("/portal-api/transactions?limit=200").catch(() => ({ rows: [] as TransactionRow[] })),
      ]);
      providers.value = providersResponse.providers ?? [];
      credentials.value = credentialsResponse.credentials ?? [];
      accounts.value = loadedAccounts;
      transactions.value = transactionsResponse.rows ?? [];
      if (!issueProvider.value && providers.value.length > 0) issueProvider.value = providers.value[0]!.gatewayCode;
      if (!personaProvider.value && providers.value.length > 0) {
        personaProvider.value = providers.value[0]!.gatewayCode;
        void loadPersona(personaProvider.value);
      }
    } catch (caught) {
      error.value = describeError(caught, t);
    } finally {
      loading.value = false;
    }
  };

  const loadPersona = async (providerCode: string) => {
    if (!providerCode) return;
    personaLoom.value = true;
    personaError.value = "";
    try {
      personaManifest.value = await fetchProviderManifest(providerCode);
    } catch (caught) {
      personaManifest.value = null;
      personaError.value = describeError(caught, t);
    } finally {
      personaLoom.value = false;
    }
  };

  watch(personaProvider, (value, previous) => {
    if (value && value !== previous && !loading.value) void loadPersona(value);
  });

  const providerOptions = computed(() => [
    { label: t("All providers"), value: "" },
    ...providers.value.map((provider) => ({
      label: `${provider.name} · ${provider.gatewayCode}`,
      value: provider.gatewayCode,
    })),
  ]);
  const issueProviderOptions = computed(() => [
    { label: t("Wildcard (all providers)"), value: "*" },
    ...providers.value.map((provider) => ({
      label: `${provider.name} · ${provider.gatewayCode}`,
      value: provider.gatewayCode,
    })),
  ]);
  const statusOptions = computed(() => [
    { label: t("All statuses"), value: "" },
    { label: t("Active"), value: "ACTIVE" },
    { label: t("Revoked"), value: "REVOKED" },
    { label: t("Expired"), value: "EXPIRED" },
  ]);

  const filteredCredentials = computed(() =>
    credentials.value.filter((credential) => {
      if (providerFilter.value && credential.provider !== providerFilter.value && credential.provider !== "*") return false;
      if (statusFilter.value && credential.status !== statusFilter.value) return false;
      if (selectedMerchant.value !== undefined) {
        if (selectedMerchant.value === null) {
          if (credential.merchantId) return false;
        } else if (credential.merchantId !== selectedMerchant.value) return false;
      }
      return true;
    }),
  );

  const merchants = computed<MerchantGroup[]>(() => {
    const groups = new Map<string, MerchantGroup>();
    const ensure = (id: string | null): MerchantGroup => {
      const key = id ?? "__global__";
      if (!groups.has(key)) {
        groups.set(key, {
          id,
          label: id ?? t("Global / shared fixtures"),
          credentials: 0,
          accounts: 0,
          transactions: 0,
        });
      }
      return groups.get(key)!;
    };
    for (const credential of credentials.value) {
      ensure(credential.merchantId ?? null).credentials += 1;
    }
    for (const account of accounts.value) {
      ensure(account.merchant_id ?? null).accounts += 1;
    }
    for (const transaction of transactions.value) {
      if (transaction.merchant_id) ensure(transaction.merchant_id).transactions += 1;
    }
    return [...groups.values()].sort((a, b) => Number(a.id === null) - Number(b.id === null) || String(a.label).localeCompare(String(b.label)));
  });

  const metrics = () => [
    { key: "merchants", label: t("Simulated merchants"), value: merchants.value.filter((group) => group.id !== null).length, icon: "mdi-storefront-outline" },
    { key: "credentials", label: t("Provider credentials"), value: credentials.value.length, icon: "mdi-key-outline" },
    { key: "active", label: t("Active credentials"), value: credentials.value.filter((row) => row.status === "ACTIVE").length, icon: "mdi-shield-check-outline" },
    { key: "accounts", label: t("Test accounts loaded"), value: accounts.value.length, icon: "mdi-wallet-outline" },
  ];

  const openIssue = () => {
    issueError.value = "";
    issueProvider.value = providers.value[0]?.gatewayCode ?? "";
    issueMerchant.value = "";
    issueLabel.value = "";
    issueScheme.value = "API_KEY";
    issueExpiry.value = "";
    issueOpen.value = true;
  };

  const issue = async () => {
    if (issueBusy.value) return;
    issueError.value = "";
    if (!issueProvider.value) {
      issueError.value = t("Choose a provider");
      return;
    }
    if (issueMerchant.value.trim() && !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(issueMerchant.value.trim())) {
      issueError.value = t("Merchant ID must be a UUID");
      return;
    }
    const expires = issueExpiry.value.trim() ? Number(issueExpiry.value.trim()) : undefined;
    if (
      expires !== undefined &&
      (!Number.isInteger(expires) || expires < 1 || expires > CREDENTIAL_EXPIRY_MAX_SECONDS)
    ) {
      issueError.value = t("Expiry must be between 1 second and 1 year");
      return;
    }
    issueBusy.value = true;
    try {
      const response = await api<IssuedCredentialResponse>("/portal-api/credentials", {
        method: "POST",
        body: {
          provider: issueProvider.value,
          merchantId: issueMerchant.value.trim() || undefined,
          label: issueLabel.value.trim() || undefined,
          scheme: issueScheme.value,
          expiresInSeconds: expires,
        },
      });
      issued.value = response;
      issuedOpen.value = true;
      issueOpen.value = false;
      showToast({ tone: "success", message: t("Credential issued") });
      await load();
    } catch (caught) {
      issueError.value = describeError(caught, t);
    } finally {
      issueBusy.value = false;
    }
  };

  const rotate = async (credential: CredentialRow) => {
    const ok = await askConfirm({
      title: t("Rotate credential"),
      message: `${t("Rotate credential confirmation")} ${credential.keyId}? ${t("The old key is revoked immediately and the new secret is shown once.")}`,
      confirmLabel: t("Rotate"),
    });
    if (!ok) return;
    try {
      const response = await api<IssuedCredentialResponse>(`/portal-api/credentials/${encodeURIComponent(credential.id)}/rotate`, {
        method: "POST",
        body: {},
      });
      issued.value = response;
      issuedOpen.value = true;
      showToast({ tone: "success", message: t("Credential rotated") });
      await load();
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    }
  };

  const revoke = async (credential: CredentialRow) => {
    const ok = await askConfirm({
      title: t("Revoke credential"),
      message: `${t("Revoke credential confirmation")} ${credential.keyId}?`,
      confirmLabel: t("Revoke"),
      tone: "danger",
    });
    if (!ok) return;
    try {
      await api(`/portal-api/credentials/${encodeURIComponent(credential.id)}/revoke`, { method: "POST", body: {} });
      showToast({ tone: "success", message: t("Credential revoked") });
      await load();
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    }
  };

  const closeIssued = () => {
    issuedOpen.value = false;
    issued.value = null;
  };

  const openAccountsFor = (merchantId: string | null) => {
    void router.push({ path: "/accounts", query: merchantId ? { merchant: merchantId } : { scope: "GLOBAL" } });
  };

  const credentialHeaders: TableHeader<CredentialRow>[] = [
    {
      key: "keyId",
      label: "Key ID",
      Value: ({ row }) => <span class="fr-mono">{row.keyId}</span>,
    },
    { key: "provider", label: "Provider", Value: ({ row }) => <PgMetaPill label={row.provider === "*" ? t("All providers") : row.provider} tone="info" mono /> },
    {
      key: "merchantId",
      label: "Merchant",
      Value: ({ row }) => (row.merchantId ? <span class="fr-mono">{row.merchantId}</span> : <PgText muted>{t("Global / shared")}</PgText>),
    },
    {
      key: "scheme",
      label: "Scheme",
      Value: ({ row }) => <span>{t(CREDENTIAL_SCHEME_KEYS[row.scheme] ?? row.scheme)}</span>,
    },
    { key: "label", label: "Label", Value: ({ row }) => <span>{row.label || "—"}</span> },
    {
      key: "status",
      label: "Status",
      Value: ({ row }) => (
        <PgStatusBadge
          status={row.status}
          label={t(CREDENTIAL_STATUS_KEYS[row.status] ?? row.status)}
          showDot={false}
          size="sm"
        />
      ),
    },
    {
      key: "expiresAt",
      label: "Expires",
      Value: ({ row }) => <span class="fr-muted">{row.expiresAt ? formatDateTime(row.expiresAt, String(current?.value ?? "en")) : t("Never")}</span>,
    },
    {
      key: "createdAt",
      label: "Created",
      Value: ({ row }) => <span class="fr-mono">{formatDateTime(row.createdAt, String(current?.value ?? "en"))}</span>,
    },
    {
      key: "actions",
      label: "Actions",
      sortable: false,
      Value: ({ row }) => (
        <TableRowActions
          primaryAction={{
            label: t("Rotate"),
            icon: "mdi-key-change",
            disabled: row.status !== "ACTIVE",
            onClick: () => void rotate(row),
          }}
          items={[
            {
              key: "revoke",
              label: t("Revoke"),
              icon: "mdi-key-remove",
              danger: true,
              dividerBefore: true,
              disabled: row.status === "REVOKED",
              onClick: () => void revoke(row),
            },
          ]}
        />
      ),
    },
  ];

  const personaHeaders: TableHeader<any>[] = [
    { key: "identifier", label: "Identifier", Value: ({ row }) => <span class="fr-mono">{String(row.identifier ?? "")}</span> },
    { key: "holderName", label: "Holder", Value: ({ row }) => <span>{String(row.holderName ?? "")}</span> },
    {
      key: "status",
      label: "Status",
      Value: ({ row }) => (
        <PgStatusBadge status={String(row.status ?? "")} label={t(ACCOUNT_STATUS_KEYS[String(row.status ?? "")] ?? String(row.status ?? ""))} showDot={false} size="sm" />
      ),
    },
    { key: "availableBalanceLyd", label: "Available", Value: ({ row }) => <span class="pg-money pg-tabular">{String(row.availableBalanceLyd ?? "")}</span> },
    { key: "dailyLimitLyd", label: "Daily limit", Value: ({ row }) => <span class="pg-money pg-tabular">{String(row.dailyLimitLyd ?? "")}</span> },
    { key: "secretPin", label: "PIN", Value: ({ row }) => <span class="fr-code-inline">{String(row.secretPin ?? "")}</span> },
    { key: "staticOtp", label: "Static OTP", Value: ({ row }) => <span class="fr-code-inline">{String(row.staticOtp ?? "—")}</span> },
    { key: "presetFault", label: "Preset fault", Value: ({ row }) => <span class="fr-mono">{String(row.presetFault ?? "—")}</span> },
  ];

  const magicHeaders: TableHeader<any>[] = [
    { key: "input", label: "Input", Value: ({ row }) => <span class="fr-code-inline">{String(row.input ?? "")}</span> },
    { key: "inputType", label: "Input type", Value: ({ row }) => <PgMetaPill label={String(row.inputType ?? "")} tone="neutral" /> },
    {
      key: "effect",
      label: "Effect",
      Value: ({ row }) => <span>{t(FAILURE_MODE_KEYS[String(row.effect ?? "")] ?? String(row.effect ?? ""))}</span>,
    },
    { key: "phase", label: "Phase", Value: ({ row }) => <span>{t(phaseLabelKey(String(row.phase ?? ""))) || String(row.phase ?? "")}</span> },
    { key: "description", label: "Description", sortable: false, Value: ({ row }) => <PgText type="caption" muted>{String(row.description ?? "")}</PgText> },
  ];

  onMounted(() => {
    void load();
  });

  return () => (
    <PortalLayout>
      <PgPageHeader
        title={t("Merchants & credentials")}
        subtitle={t("Simulated merchants, provider API-key lifecycle, test personas and magic inputs.")}
        v-slots={{
          actions: () => (<>
              <PgButton variant="outlined" size="sm" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>
                {t("Refresh")}
              </PgButton>
              <PgButton variant="primary" size="sm" prependIcon="mdi-plus" onClick={openIssue}>
                {t("Issue credential")}
              </PgButton>
            </>
          ),
        }}
      />
      <div class="fr-page-section">
        {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}
        <PgMetricStrip items={metrics()} loading={loading.value} />
        <PgCard
          title={t("Simulated merchants")}
          subtitle={t("Merchant IDs are drawn from credentials, accounts and transactions; select one to filter credentials.")}
        >
          {merchants.value.length === 0 ? (
            <PgText muted>{t("No simulated merchants or credentials yet.")}</PgText>
          ) : (
            <div class="fr-grid">
              {merchants.value.map((group) => (
                <div
                  key={group.id ?? "global"}
                  class="fr-scenario-block"
                  style={{
                    borderColor: selectedMerchant.value === group.id ? "var(--pg-accent-brand)" : undefined,
                  }}
                >
                  <div class="d-flex align-center justify-space-between ga-2 flex-wrap">
                    <div class="d-flex align-center ga-2">
                      <PgIcon icon={group.id ? "mdi-storefront-outline" : "mdi-database-outline"} size={16} />
                      <strong class="fr-break">{group.id ?? t("Global / shared fixtures")}</strong>
                    </div>
                    {selectedMerchant.value === group.id ? (
                      <PgStatusBadge status="FILTERED" label={t("Filtered")} toneOverride="info" showDot={false} size="sm" />
                    ) : null}
                  </div>
                  <div class="fr-pill-row">
                    <PgMetaPill label={t("Credentials")} value={group.credentials} tone="neutral" />
                    <PgMetaPill label={t("Accounts")} value={group.accounts} tone="neutral" />
                    <PgMetaPill label={t("Transactions")} value={group.transactions} tone="neutral" />
                  </div>
                  <div class="d-flex flex-wrap ga-2">
                    <PgButton size="sm" variant="outlined" prependIcon="mdi-filter-variant" onClick={() => (selectedMerchant.value = selectedMerchant.value === group.id ? undefined : group.id)}>
                      {selectedMerchant.value === group.id ? t("Clear filter") : t("Filter")}
                    </PgButton>
                    <PgButton size="sm" variant="text" prependIcon="mdi-wallet-outline" onClick={() => openAccountsFor(group.id)}>
                      {t("View accounts")}
                    </PgButton>
                  </div>
                </div>
              ))}
            </div>
          )}
        </PgCard>

        <AppTable
          title={t("Provider credentials")}
          subtitle={t("Secrets are shown once at issue or rotation and never returned by read APIs.")}
          headers={credentialHeaders}
          rows={filteredCredentials.value}
          loading={loading.value}
          pageSize={10}
          searchable={false}
          emptyTitle={t("No credentials")}
          emptyDescription={t("Issue a provider credential to authenticate emulator provider API calls.")}
          v-slots={{
            actions: () => (
              <>
                <PgAutocomplete
                  density="compact"
                  variant="outlined"
                  hideDetails
                  aria-label={t("Provider")}
                  items={providerOptions.value}
                  modelValue={providerFilter.value}
                  onUpdate:modelValue={(value: string) => {
                    providerFilter.value = value ?? "";
                  }}
                />
                <PgAutocomplete
                  density="compact"
                  variant="outlined"
                  hideDetails
                  aria-label={t("Status")}
                  items={statusOptions.value}
                  modelValue={statusFilter.value}
                  onUpdate:modelValue={(value: string) => {
                    statusFilter.value = value ?? "";
                  }}
                />
                <PgButton size="sm" variant="primary" prependIcon="mdi-plus" onClick={openIssue}>
                  {t("Issue")}
                </PgButton>
              </>
            ),
          }}
        />

        <PgCard
          title={t("Test personas & magic inputs")}
          subtitle={t("Seeded provider personas, deterministic magic triggers and expected failure effects.")}
          v-slots={{
            headerActions: () => (
              <div style={{ minWidth: "220px" }}>
                <PgAutocomplete
                  density="compact"
                  variant="outlined"
                  hideDetails
                  aria-label={t("Provider")}
                  items={providers.value.map((provider) => ({
                    label: `${provider.name} · ${provider.gatewayCode}`,
                    value: provider.gatewayCode,
                  }))}
                  modelValue={personaProvider.value}
                  onUpdate:modelValue={(value: string) => {
                    personaProvider.value = value ?? "";
                  }}
                />
              </div>
            ),
          }}
        >
          {personaError.value ? <PgAlert tone="warning">{personaError.value}</PgAlert> : null}
          {personaLoom.value ? (
            <PgText muted>{t("Loading provider personas…")}</PgText>
          ) : personaManifest.value ? (
            <div class="fr-page-section">
              <div class="fr-pill-row">
                <PgMetaPill label={t("Provider")} value={personaProvider.value} mono />
                <PgMetaPill label={t("Personas")} value={personaManifest.value.testing?.accounts?.length ?? 0} />
                <PgMetaPill label={t("Magic inputs")} value={personaManifest.value.testing?.magicInputs?.length ?? 0} />
                <PgMetaPill label={t("Modes")} value={(personaManifest.value.capabilities?.collectionModes ?? []).map((mode) => t(collectionModeKey(mode))).join(", ")} />
              </div>
              {(personaManifest.value.testing?.accounts ?? []).length ? (
                <div>
                  <h3 class="pg-section-title" style={{ margin: "0 0 8px", fontSize: "14px" }}>{t("Seeded personas")}</h3>
                  <div class="table-wrapper" style={{ overflowX: "auto" }}>
                    <PgTable
                      items={personaManifest.value.testing?.accounts ?? []}
                      headers={personaHeaders}
                      searchable={false}
                      density="compact"
                      emptyTitle={t("No personas")}
                    />
                  </div>
                  <div class="d-flex justify-end" style={{ marginTop: "8px" }}>
                    <PgButton size="sm" variant="outlined" to={`/accounts?gateway=${encodeURIComponent(personaProvider.value)}`} prependIcon="mdi-wallet-outline">
                      {t("Open test accounts")}
                    </PgButton>
                  </div>
                </div>
              ) : null}
              {(personaManifest.value.testing?.magicInputs ?? []).length ? (
                <div>
                  <h3 class="pg-section-title" style={{ margin: "0 0 8px", fontSize: "14px" }}>{t("Magic inputs")}</h3>
                  <PgTable
                    items={personaManifest.value.testing?.magicInputs ?? []}
                    headers={magicHeaders}
                    searchable={false}
                    density="compact"
                    emptyTitle={t("No magic inputs")}
                  />
                </div>
              ) : null}
              {personaManifest.value.testing?.scenarios?.length ? (
                <div>
                  <h3 class="pg-section-title" style={{ margin: "0 0 8px", fontSize: "14px" }}>{t("Scenario presets")}</h3>
                  <div class="fr-grid">
                    {(personaManifest.value.testing.scenarios ?? []).map((scenario: any) => (
                      <div key={String(scenario.id)} class="fr-scenario-block">
                        <strong>{String(scenario.name ?? scenario.id)}</strong>
                        <PgText type="caption" muted>{String(scenario.description ?? "")}</PgText>
                        <div class="fr-pill-row">
                          <PgMetaPill label={t("Failure chance")} value={`${scenario.overallFailureChancePercent ?? 0}%`} />
                          <PgMetaPill label={t("Latency")} value={`${scenario.latencyMs?.min ?? 0}–${scenario.latencyMs?.max ?? 0} ms`} />
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              ) : null}
            </div>
          ) : (
            <PgText muted>{t("Choose a provider to load its test personas and magic inputs.")}</PgText>
          )}
        </PgCard>
      </div>

      <PgFormModal
        modelValue={issueOpen.value}
        onUpdate:modelValue={(value: boolean) => (issueOpen.value = value)}
        title={t("Issue provider credential")}
        subtitle={t("Secrets are returned once and stored only as a keyed hash.")}
        size="md"
        loading={issueBusy.value}
        error={issueError.value}
        v-slots={{
          footer: () => (
            <>
              <PgButton variant="outlined" disabled={issueBusy.value} onClick={() => (issueOpen.value = false)}>
                {t("Cancel")}
              </PgButton>
              <PgButton variant="primary" loading={issueBusy.value} onClick={() => void issue()}>
                {t("Issue credential")}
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
              items={issueProviderOptions.value}
              modelValue={issueProvider.value}
              onUpdate:modelValue={(value: string) => {
                issueProvider.value = value ?? "";
              }}
            />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Scheme")}</label>
            <PgAutocomplete aria-label={t("Scheme")}
              density="compact"
              variant="outlined"
              hideDetails
              items={CREDENTIAL_SCHEMES.map((scheme) => ({ label: t(CREDENTIAL_SCHEME_KEYS[scheme] ?? scheme), value: scheme }))}
              modelValue={issueScheme.value}
              onUpdate:modelValue={(value: string) => {
                issueScheme.value = value ?? "API_KEY";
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
              placeholder={t("UUID of the simulated merchant")}
              modelValue={issueMerchant.value}
              onUpdate:modelValue={(value: string) => {
                issueMerchant.value = value ?? "";
              }}
            />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Label (optional)")}</label>
            <PgTextField aria-label={t("Label (optional)")}
              density="compact"
              variant="outlined"
              hideDetails
              clearable
              placeholder={t("For example: checkout test key")}
              modelValue={issueLabel.value}
              onUpdate:modelValue={(value: string) => {
                issueLabel.value = value ?? "";
              }}
            />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Expiry in seconds (optional)")}</label>
            <PgTextField aria-label={t("Expiry in seconds (optional)")}
              type="number"
              density="compact"
              variant="outlined"
              hideDetails
              clearable
              placeholder={t("Never expires")}
              modelValue={issueExpiry.value}
              onUpdate:modelValue={(value: string) => {
                issueExpiry.value = value ?? "";
              }}
            />
            <PgText type="caption" muted>{t("Optional lifetime between 1 second and 1 year (31,536,000 seconds).")}</PgText>
          </div>
        </div>
      </PgFormModal>

      <PgDialog
        modelValue={issuedOpen.value}
        onUpdate:modelValue={(value: boolean) => {
          if (!value) closeIssued();
        }}
        title={t("Credential secret issued")}
        subtitle={t("Copy the secret now — it will not be shown again.")}
        size="md"
        v-slots={{
          footer: () => (
            <PgButton variant="primary" onClick={closeIssued}>
              {t("Done")}
            </PgButton>
          ),
        }}
      >
        {issued.value ? (
          <div class="fr-page-section">
            <PgAlert tone="warning">
              {t("This secret is displayed once. Store it securely; the Fake Rails read APIs never return the plaintext secret.")}
            </PgAlert>
            <PgDescriptionList
              items={[
                { label: t("Key ID"), value: issued.value.credential?.keyId ?? issued.value.apiKey, mono: true },
                { label: t("Provider"), value: issued.value.credential?.provider ?? "—", mono: true },
                { label: t("Merchant"), value: issued.value.credential?.merchantId ?? t("Global / shared"), mono: Boolean(issued.value.credential?.merchantId) },
                { label: t("Scheme"), value: issued.value.credential?.scheme ?? "—", mono: true },
              ] as any}
            />
            <div class="fr-page-section" style={{ gap: "8px" }}>
              <JsonBlock title={t("API key")} value={issued.value.apiKey} maxHeight={80} />
              <JsonBlock title={t("API secret")} value={issued.value.apiSecret} maxHeight={80} />
              <JsonBlock title={t("Bearer token")} value={issued.value.token} maxHeight={80} />
            </div>
          </div>
        ) : null}
      </PgDialog>
    </PortalLayout>
  );
});

export default MerchantsPage;
