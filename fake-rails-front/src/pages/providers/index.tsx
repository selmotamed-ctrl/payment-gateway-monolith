import { dc } from "@/utils/dc";
import { computed, onMounted, ref } from "vue";
import {
  PgAlert,
  PgButton,
  PgCard,
  PgMetaPill,
  PgPageHeader,
  PgStatusBadge,
  PgTextField,
  PgAutocomplete,
  PgText,
  PgMetricStrip,
  showToast,
  useLocale,
} from "@pg/ui";
import PortalLayout from "@/layouts/portal";
import { api } from "@/utils/api";
import { describeError } from "@/utils/errors";
import { collectionModeKey, AUTH_PROFILE_KEYS, PROVIDER_STATUS_KEYS } from "@/utils/labels";
import { PROVIDER_DOCS, providerDisplayName, downloadProviderDocFile } from "@/utils/providerDocs";
import type { ProviderDescriptor } from "@/types/api";
import type { ProviderDocSummary } from "@/types/providerDocs";

const ProvidersPage = dc(() => {
  const { t, current } = useLocale();
  const search = ref("");
  const modeFilter = ref("");
  const authFilter = ref("");
  const liveProviders = ref<ProviderDescriptor[]>([]);
  const liveError = ref("");
  const loading = ref(false);

  const load = async () => {
    loading.value = true;
    liveError.value = "";
    try {
      const response = await api<{ providers: ProviderDescriptor[] }>("/portal-api/providers");
      liveProviders.value = response.providers ?? [];
    } catch (caught) {
      liveError.value = describeError(caught, t);
    } finally {
      loading.value = false;
    }
  };

  onMounted(() => {
    void load();
  });

  const liveByCode = computed<Record<string, ProviderDescriptor>>(() => {
    const map: Record<string, ProviderDescriptor> = {};
    for (const descriptor of liveProviders.value) {
      map[descriptor.gatewayCode] = descriptor;
      map[descriptor.railCode] = descriptor;
    }
    return map;
  });

  const allModes = computed(() => {
    const modes = new Set<string>();
    for (const provider of PROVIDER_DOCS) for (const mode of provider.collectionModes) modes.add(mode);
    return [...modes].sort();
  });
  const allAuth = computed(() => {
    const types = new Set<string>();
    for (const provider of PROVIDER_DOCS) for (const type of provider.authProfileTypes) types.add(type);
    return [...types].sort();
  });

  const modeOptions = computed(() => [
    { label: t("All collection modes"), value: "" },
    ...allModes.value.map((mode) => ({ label: t(collectionModeKey(mode)), value: mode })),
  ]);
  const authOptions = computed(() => [
    { label: t("All authentication profiles"), value: "" },
    ...allAuth.value.map((type) => ({ label: t(AUTH_PROFILE_KEYS[type] ?? type), value: type })),
  ]);

  const filtered = computed<ProviderDocSummary[]>(() => {
    const term = search.value.trim().toLowerCase();
    return PROVIDER_DOCS.filter((provider) => {
      if (modeFilter.value && !provider.collectionModes.includes(modeFilter.value)) return false;
      if (authFilter.value && !provider.authProfileTypes.includes(authFilter.value)) return false;
      if (!term) return true;
      return [provider.code, provider.railCode, provider.gatewayCode, provider.displayName.en, provider.displayName.ar, provider.description, provider.operator]
        .join(" ")
        .toLowerCase()
        .includes(term);
    });
  });

  const liveEndpointTotal = computed(() =>
    liveProviders.value.reduce((total, provider) => total + (provider.endpoints?.length ?? 0), 0),
  );

  const metrics = () => [
    { key: "providers", label: t("Provider contracts"), value: PROVIDER_DOCS.length, icon: "mdi-web" },
    { key: "modes", label: t("Collection modes"), value: allModes.value.length, icon: "mdi-form-select" },
    { key: "auth", label: t("Authentication profiles"), value: allAuth.value.length, icon: "mdi-key-outline" },
    { key: "live", label: t("Registered live endpoints"), value: liveEndpointTotal.value, icon: "mdi-connection" },
  ];

  const liveDescriptor = (provider: ProviderDocSummary): ProviderDescriptor | undefined =>
    liveByCode.value[provider.gatewayCode] ?? liveByCode.value[provider.railCode];

  const downloadOpenApi = async (provider: ProviderDocSummary) => {
    try {
      await downloadProviderDocFile(provider.code, "openapi.json", `${provider.code}-openapi.json`);
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    }
  };

  return () => (
    <PortalLayout>
      <PgPageHeader
        title={t("Providers & docs")}
        subtitle={t("Generated provider contracts, authentication, endpoints, lifecycle, webhook signing and machine-readable API documents.")}
        v-slots={{
          actions: () => (<PgButton variant="outlined" size="sm" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>
              {t("Refresh live catalogue")}
            </PgButton>
          ),
        }}
      />
      <div class="fr-page-section">
        {liveError.value ? (
          <PgAlert tone="warning" title={t("Live provider catalogue unavailable")}>
            {`${liveError.value} ${t("Provider contract documentation is still available below.")}`}
          </PgAlert>
        ) : null}
        <PgAlert tone="info" density="compact">
          {t("These provider contracts describe emulated Fake Rails providers. Emulator credentials and control endpoints are isolated from Live production providers and official provider sandboxes.")}
        </PgAlert>
        <PgMetricStrip items={metrics()} loading={loading.value && PROVIDER_DOCS.length === 0} />
        <PgCard>
          <div class="fr-field-grid">
            <div class="pg-field-wrapper">
              <label>{t("Search providers")}</label>
              <PgTextField aria-label={t("Search providers")}
                density="compact"
                variant="outlined"
                hideDetails
                clearable
                prependInnerIcon="mdi-magnify"
                placeholder={t("Name, code, rail or operator")}
                modelValue={search.value}
                onUpdate:modelValue={(value: string) => {
                  search.value = value ?? "";
                }}
              />
            </div>
            <div class="pg-field-wrapper">
              <label>{t("Collection mode")}</label>
              <PgAutocomplete aria-label={t("Collection mode")}
                density="compact"
                variant="outlined"
                hideDetails
                items={modeOptions.value}
                modelValue={modeFilter.value}
                onUpdate:modelValue={(value: string) => {
                  modeFilter.value = value ?? "";
                }}
              />
            </div>
            <div class="pg-field-wrapper">
              <label>{t("Authentication profile")}</label>
              <PgAutocomplete aria-label={t("Authentication profile")}
                density="compact"
                variant="outlined"
                hideDetails
                items={authOptions.value}
                modelValue={authFilter.value}
                onUpdate:modelValue={(value: string) => {
                  authFilter.value = value ?? "";
                }}
              />
            </div>
          </div>
        </PgCard>
        {filtered.value.length === 0 ? (
          <PgCard>
            <PgText muted>{t("No providers match the current filters.")}</PgText>
          </PgCard>
        ) : (
          <div class="fr-grid">
            {filtered.value.map((provider) => {
              const descriptor = liveDescriptor(provider);
              return (
                <PgCard
                  key={provider.code}
                  title={providerDisplayName(provider, String(current?.value ?? "en"))}
                  subtitle={`${provider.code} · ${provider.railCode} / ${provider.gatewayCode}`}
                  v-slots={{
                    headerActions: () => (
                      <PgStatusBadge
                        status={provider.status || "supported"}
                        label={t(PROVIDER_STATUS_KEYS[provider.status] ?? provider.status ?? "Supported")}
                        toneOverride={provider.status === "supported" ? "success" : "warning"}
                        showDot={false}
                        size="sm"
                      />
                    ),
                    footer: () => (
                      <div class="d-flex align-center justify-space-between flex-wrap ga-2" style={{ width: "100%" }}>
                        <PgButton size="sm" variant="outlined" to={`/providers/${provider.code}`} prependIcon="mdi-book-open-page-variant-outline">
                          {t("Open docs")}
                        </PgButton>
                        {provider.hasOpenApi ? (
                          <PgButton size="sm" variant="text" prependIcon="mdi-download" onClick={() => void downloadOpenApi(provider)}>
                            {t("OpenAPI")}
                          </PgButton>
                        ) : null}
                      </div>
                    ),
                  }}
                >
                  <div class="fr-page-section" style={{ gap: "10px" }}>
                    <PgText type="body" class="fr-secondary">{provider.description}</PgText>
                    <div class="fr-pill-row">
                      {provider.collectionModes.map((mode) => (
                        <PgMetaPill key={mode} label={t(collectionModeKey(mode))} tone="info" mono={false} />
                      ))}
                    </div>
                    <div class="fr-pill-row">
                      {provider.authProfileTypes.map((type) => (
                        <PgMetaPill key={type} label={t(AUTH_PROFILE_KEYS[type] ?? type)} tone="neutral" />
                      ))}
                      {provider.webhookSigning.algorithm ? (
                        <PgMetaPill label={t("Webhook signing")} value={provider.webhookSigning.algorithm} tone="brand" mono />
                      ) : null}
                    </div>
                    <div class="fr-card-meta-grid">
                      <div>
                        <div class="fr-meta-label">{t("Operator")}</div>
                        <div class="fr-meta-value">{provider.operator || "—"}</div>
                      </div>
                      <div>
                        <div class="fr-meta-label">{t("Country")}</div>
                        <div class="fr-meta-value">{provider.country || "—"}</div>
                      </div>
                      <div>
                        <div class="fr-meta-label">{t("Endpoints")}</div>
                        <div class="fr-meta-value pg-tabular">{provider.endpointCount}</div>
                      </div>
                      <div>
                        <div class="fr-meta-label">{t("Live endpoints")}</div>
                        <div class="fr-meta-value pg-tabular">{descriptor?.endpoints?.length ?? "—"}</div>
                      </div>
                    </div>
                    {descriptor ? (
                      <div class="d-flex align-center ga-2 flex-wrap">
                        <PgStatusBadge status="LIVE" label={t("Catalogue registered")} toneOverride="success" showDot={false} size="sm" />
                        {descriptor.providerAuthRequired ? (
                          <PgStatusBadge status="AUTH" label={t("Provider auth required")} toneOverride="warning" showDot={false} size="sm" />
                        ) : (
                          <PgStatusBadge status="OPEN" label={t("Provider auth optional")} toneOverride="neutral" showDot={false} size="sm" />
                        )}
                      </div>
                    ) : null}
                  </div>
                </PgCard>
              );
            })}
          </div>
        )}
        <PgCard title={t("Generated documentation index")} subtitle={t("Source of truth: provider-contracts/*/v1/manifest.json")}>
          <div class="d-flex flex-wrap ga-2 align-center">
            <PgButton
              size="sm"
              variant="outlined"
              href="/provider-docs/INDEX.md"
              target="_blank"
              prependIcon="mdi-file-document-outline"
            >
              {t("Open provider contracts index")}
            </PgButton>
            <PgText type="caption" muted>
              {t("Every provider bundle includes README, authentication, endpoints, lifecycle, webhooks, errors, testing, reconciliation, examples, changelog, OpenAPI 3.1 and AsyncAPI 3.0.")}
            </PgText>
          </div>
        </PgCard>
      </div>
    </PortalLayout>
  );
});

export default ProvidersPage;
