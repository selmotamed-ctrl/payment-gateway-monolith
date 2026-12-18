import { dc } from "@/utils/dc";
import { computed, ref, watch } from "vue";
import { useRoute } from "vue-router";
import {
  PgAlert,
  PgButton,
  PgCard,
  PgDescriptionList,
  PgDivider,
  PgList,
  PgListItem,
  PgLoadingScreen,
  PgMetaPill,
  PgPageHeader,
  PgSegmentedTabs,
  PgStatusBadge,
  PgTable,
  PgText,
  useLocale,
  showToast,
  type TableHeader,
} from "@pg/ui";
import PortalLayout from "@/layouts/portal";
import MarkdownDoc from "@/components/MarkdownDoc";
import JsonBlock from "@/components/JsonBlock";
import { api } from "@/utils/api";
import { describeError } from "@/utils/errors";
import {
  AUTH_PROFILE_KEYS,
  FEATURE_KEYS,
  PROVIDER_STATUS_KEYS,
  collectionModeKey,
} from "@/utils/labels";
import {
  DOC_LABELS,
  downloadProviderDocFile,
  fetchProviderDocJson,
  fetchProviderDocText,
  fetchProviderManifest,
  findProviderDoc,
  providerDisplayName,
  type ProviderDocSummary,
  type ProviderManifest,
} from "@/utils/providerDocs";
import type { ProviderDescriptor } from "@/types/api";

const DOC_TABS = [
  "README",
  "authentication",
  "endpoints",
  "lifecycle",
  "webhooks",
  "errors",
  "testing",
  "reconciliation",
  "examples",
  "changelog",
  "openapi",
  "asyncapi",
] as const;

const docFileFor = (tab: string): string => {
  if (tab === "README") return "README.md";
  if (tab === "openapi") return "openapi.json";
  if (tab === "asyncapi") return "asyncapi.json";
  return `${tab}.md`;
};

const ProviderDetailPage = dc(() => {
  const route = useRoute();
  const { t, current } = useLocale();
  const code = computed(() => String(Array.isArray(route.params.code) ? route.params.code[0] : route.params.code ?? ""));
  const doc = computed<ProviderDocSummary | undefined>(() => findProviderDoc(code.value));
  const manifest = ref<ProviderManifest | null>(null);
  const live = ref<ProviderDescriptor | null>(null);
  const loading = ref(true);
  const manifestError = ref("");
  const liveError = ref("");
  const runtimeDocs = ref("");
  const runtimeDocsError = ref("");
  const runtimeDocsLoading = ref(false);
  const activeTab = ref<string>("README");
  const docText = ref("");
  const docJson = ref<unknown>(null);
  const docLoading = ref(false);
  const docError = ref("");
  const cache: Record<string, { text?: string; json?: unknown }> = {};
  let requestSeq = 0;

  const tabs = computed(() =>
    DOC_TABS.map((key) => ({
      value: key,
      label: t(key === "openapi" ? "OpenAPI" : key === "asyncapi" ? "AsyncAPI" : DOC_LABELS[key] ?? key),
    })),
  );

  const isJsonTab = (tab: string): boolean => tab === "openapi" || tab === "asyncapi";
  const docAvailable = (tab: string): boolean => {
    const summary = doc.value;
    if (!summary) return false;
    if (tab === "openapi") return summary.hasOpenApi;
    if (tab === "asyncapi") return summary.hasAsyncApi;
    if (tab === "README") return summary.docs.some((entry) => entry.key === "README");
    return summary.docs.some((entry) => entry.key === tab);
  };

  const loadTab = async (tab: string) => {
    const summary = doc.value;
    if (!summary || !docAvailable(tab)) {
      docText.value = "";
      docJson.value = null;
      docError.value = "";
      return;
    }
    const cacheKey = `${summary.code}:${tab}`;
    const cached = cache[cacheKey];
    if (cached) {
      docText.value = cached.text ?? "";
      docJson.value = cached.json ?? null;
      docError.value = "";
      return;
    }
    const seq = ++requestSeq;
    docLoading.value = true;
    docError.value = "";
    docText.value = "";
    docJson.value = null;
    try {
      if (isJsonTab(tab)) {
        const file = tab === "openapi" ? "openapi.json" : "asyncapi.json";
        let json: unknown;
        try {
          const runtime = await api<Record<string, unknown>>(
            `/portal-api/providers/${encodeURIComponent(summary.code)}/${file}`,
          );
          const marker = tab === "openapi" ? "openapi" : "asyncapi";
          if (!runtime || typeof runtime !== "object" || !(marker in runtime)) {
            throw new Error("Runtime contract document unavailable");
          }
          json = runtime;
        } catch {
          json = await fetchProviderDocJson(summary.code, file);
        }
        cache[cacheKey] = { json };
        if (seq === requestSeq) docJson.value = json;
      } else {
        const text = await fetchProviderDocText(summary.code, tab);
        cache[cacheKey] = { text };
        if (seq === requestSeq) docText.value = text;
      }
    } catch (caught) {
      if (seq === requestSeq) docError.value = describeError(caught, t);
    } finally {
      if (seq === requestSeq) docLoading.value = false;
    }
  };

  const load = async () => {
    loading.value = true;
    manifestError.value = "";
    liveError.value = "";
    manifest.value = null;
    live.value = null;
    docText.value = "";
    docJson.value = null;
    docError.value = "";
    runtimeDocs.value = "";
    runtimeDocsError.value = "";
    const summary = doc.value;
    if (!summary) {
      loading.value = false;
      return;
    }
    try {
      const loaded = await fetchProviderManifest(summary.code);
      if (doc.value?.code === summary.code) manifest.value = loaded;
    } catch (caught) {
      if (doc.value?.code === summary.code) manifestError.value = describeError(caught, t);
    }
    runtimeDocsLoading.value = true;
    try {
      const loadedDocs = await api<unknown>(`/portal-api/providers/${encodeURIComponent(summary.code)}/docs`);
      if (doc.value?.code === summary.code && typeof loadedDocs === "string" && loadedDocs.trim()) {
        runtimeDocs.value = loadedDocs;
      }
    } catch (caught) {
      if (doc.value?.code === summary.code) runtimeDocsError.value = describeError(caught, t);
    } finally {
      runtimeDocsLoading.value = false;
    }
    try {
      const response = await api<{ provider: ProviderDescriptor }>(`/portal-api/providers/${encodeURIComponent(summary.code)}`);
      if (doc.value?.code === summary.code) live.value = response.provider ?? null;
    } catch (caught) {
      if (doc.value?.code === summary.code) liveError.value = describeError(caught, t);
    }
    loading.value = false;
    await loadTab(activeTab.value);
  };

  watch(
    code,
    () => {
      activeTab.value = "README";
      void load();
    },
    { immediate: true },
  );

  watch(activeTab, (tab) => {
    if (!loading.value) void loadTab(tab);
  });

  const selectTab = (tab: string) => {
    activeTab.value = tab;
  };

  const downloadCurrent = async () => {
    const summary = doc.value;
    if (!summary) return;
    const file = docFileFor(activeTab.value);
    try {
      await downloadProviderDocFile(summary.code, file, `${summary.code}-${file}`);
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    }
  };

  const downloadAsset = async (file: "openapi.json" | "asyncapi.json") => {
    const summary = doc.value;
    if (!summary) return;
    try {
      await downloadProviderDocFile(summary.code, file, `${summary.code}-${file}`);
    } catch (caught) {
      showToast({ tone: "danger", message: describeError(caught, t) });
    }
  };

  const endpointHeaders: TableHeader<any>[] = [
    {
      key: "method",
      label: "Method",
      Value: ({ row }) => <PgStatusBadge status={row.method} label={String(row.method ?? "")} toneOverride="neutral" showDot={false} size="sm" />,
    },
    { key: "path", label: "Path", Value: ({ row }) => <span class="fr-code-inline">{String(row.path ?? "")}</span> },
    {
      key: "phase",
      label: "Phase",
      Value: ({ row }) => <PgText type="caption">{t(phaseKey(row.phase))}</PgText>,
    },
    { key: "operation", label: "Operation", Value: ({ row }) => <span class="fr-mono">{String(row.operation ?? row.id ?? "")}</span> },
    { key: "auth", label: "Auth", Value: ({ row }) => <span>{String(row.auth ?? "—")}</span> },
    {
      key: "contentTypes",
      label: "Content types",
      sortable: false,
      Value: ({ row }) => (
        <PgText type="caption" muted>
          {Array.isArray(row.contentTypes) ? row.contentTypes.join(", ") : "—"}
        </PgText>
      ),
    },
  ];

  const LIVE_END = (): ProviderDescriptor | null => live.value;

  return () => {
    const summary = doc.value;
    if (!summary) {
      return (
        <PortalLayout>
          <PgPageHeader title={t("Provider not found")} />
          <PgAlert tone="danger">{`${t("No provider contract matches")} “${code.value}”.`}</PgAlert>
          <div style={{ marginTop: "12px" }}>
            <PgButton variant="outlined" prependIcon="mdi-arrow-left" to="/providers">
              {t("Back to providers")}
            </PgButton>
          </div>
        </PortalLayout>
      );
    }
    const name = providerDisplayName(summary, String(current?.value ?? "en"));
    const liveDescriptor = LIVE_END();
    return (
      <PortalLayout>
        <PgPageHeader
          title={name}
          subtitle={`${summary.code} · ${summary.contractVersion} · ${summary.railCode} / ${summary.gatewayCode}`}
          badge={summary.status || "supported"}
          badgeLabel={t(PROVIDER_STATUS_KEYS[summary.status] ?? summary.status ?? "Supported")}
          badgeTone={summary.status === "supported" ? "success" : "warning"}
          breadcrumbs={[
            { label: t("Providers & docs"), to: "/providers" },
            { label: name },
          ]}
          v-slots={{
            actions: () => (<>
                <PgButton size="sm" variant="outlined" prependIcon="mdi-arrow-left" to="/providers">
                  {t("Back to providers")}
                </PgButton>
                {summary.hasOpenApi ? (
                  <PgButton size="sm" variant="outlined" prependIcon="mdi-download" onClick={() => void downloadAsset("openapi.json")}>
                    {t("Download OpenAPI")}
                  </PgButton>
                ) : null}
                {summary.hasAsyncApi ? (
                  <PgButton size="sm" variant="outlined" prependIcon="mdi-download" onClick={() => void downloadAsset("asyncapi.json")}>
                    {t("Download AsyncAPI")}
                  </PgButton>
                ) : null}
              </>
            ),
          }}
        />
        <div class="fr-page-section">
          {manifestError.value ? (
            <PgAlert tone="warning" title={t("Provider manifest unavailable")}>
              {`${manifestError.value} ${t("Generated markdown manuals can still be viewed below.")}`}
            </PgAlert>
          ) : null}
          {liveError.value ? (
            <PgAlert tone="warning" density="compact">
              {`${t("Live catalogue detail unavailable")}: ${liveError.value}`}
            </PgAlert>
          ) : null}
          <PgCard title={t("Contract summary")}>
            <div class="fr-page-section" style={{ gap: "14px" }}>
              <PgText class="fr-secondary">{summary.description}</PgText>
              <div class="fr-card-meta-grid">
                <div>
                  <div class="fr-meta-label">{t("Operator")}</div>
                  <div class="fr-meta-value">{summary.operator || "—"}</div>
                </div>
                <div>
                  <div class="fr-meta-label">{t("Country")}</div>
                  <div class="fr-meta-value">{summary.country || "—"}</div>
                </div>
                <div>
                  <div class="fr-meta-label">{t("Kind")}</div>
                  <div class="fr-meta-value">{summary.kind || "—"}</div>
                </div>
                <div>
                  <div class="fr-meta-label">{t("Contract version")}</div>
                  <div class="fr-meta-value fr-mono">{`${summary.contractVersion} / schema ${summary.schemaVersion}`}</div>
                </div>
                <div>
                  <div class="fr-meta-label">{t("Legacy base path")}</div>
                  <div class="fr-meta-value fr-mono">{summary.basePath}</div>
                </div>
                <div>
                  <div class="fr-meta-label">{t("Versioned base path")}</div>
                  <div class="fr-meta-value fr-mono">{summary.providerBasePath}</div>
                </div>
                <div>
                  <div class="fr-meta-label">{t("Aliases")}</div>
                  <div class="fr-meta-value fr-mono">{summary.aliases.join(", ") || "—"}</div>
                </div>
                <div>
                  <div class="fr-meta-label">{t("Live endpoints")}</div>
                  <div class="fr-meta-value pg-tabular">{liveDescriptor?.endpoints?.length ?? summary.endpointCount}</div>
                </div>
                <div>
                  <div class="fr-meta-label">{t("Latest supported schema")}</div>
                  <div class="fr-meta-value pg-tabular">
                    {liveDescriptor?.latestSupportedSchema !== undefined ? String(liveDescriptor.latestSupportedSchema) : "—"}
                  </div>
                </div>
                <div>
                  <div class="fr-meta-label">{t("Execution plane")}</div>
                  <div class="fr-meta-value">{liveDescriptor?.executionPlane || "—"}</div>
                </div>
              </div>
              <div class="fr-pill-row">
                {summary.collectionModes.map((mode) => (
                  <PgMetaPill key={mode} label={t(collectionModeKey(mode))} value={mode} tone="info" mono />
                ))}
                {summary.authProfileTypes.map((type) => (
                  <PgMetaPill key={type} label={t(AUTH_PROFILE_KEYS[type] ?? type)} tone="neutral" />
                ))}
                {summary.webhookSigning.algorithm ? (
                  <PgMetaPill label={t("Webhook signing")} value={`${summary.webhookSigning.algorithm} · ${summary.webhookSigning.signatureHeader}`} tone="brand" mono />
                ) : null}
                <PgMetaPill label={t("Endpoints")} value={summary.endpointCount} tone="neutral" />
              </div>
              {manifest.value?.capabilities?.features ? (
                <div class="fr-pill-row">
                  {Object.entries(manifest.value.capabilities.features)
                    .filter(([, enabled]) => enabled === true)
                    .map(([feature]) => (
                      <PgMetaPill key={feature} label={t(FEATURE_KEYS[feature] ?? feature)} tone="success" />
                    ))}
                </div>
              ) : null}
            </div>
          </PgCard>

          <div class="fr-tabs-scroll">
            <PgSegmentedTabs
              modelValue={activeTab.value}
              tabs={tabs.value}
              ariaLabel={t("Provider documentation sections")}
              size="sm"
              onUpdate:modelValue={(value: string) => selectTab(value)}
            />
          </div>

          <div class="fr-doc-layout">
            <div class="fr-page-section">
              {activeTab.value === "endpoints" ? (
                liveDescriptor?.endpoints?.length ? (
                  <PgCard
                    title={t("Runtime endpoint catalogue")}
                    subtitle={`${liveDescriptor.endpoints.length} ${t("endpoints registered by the running service")}`}
                    noPadding
                  >
                    <PgTable
                      items={liveDescriptor.endpoints}
                      headers={endpointHeaders}
                      title={t("Live endpoints")}
                      density="compact"
                      searchable={false}
                      emptyTitle={t("No live endpoints reported")}
                    />
                  </PgCard>
                ) : null
              ) : null}
              {activeTab.value === "endpoints" && manifest.value?.endpoints?.length ? (
                <PgCard title={t("Endpoint catalogue")} subtitle={`${summary.basePath} · ${summary.providerBasePath}`} noPadding>
                  <PgTable
                    items={manifest.value.endpoints.map((endpoint) => ({
                      ...endpoint,
                      contentTypes: endpoint.contentTypes,
                    }))}
                    headers={endpointHeaders}
                    title={t("Endpoints")}
                    density="compact"
                    searchable={false}
                    emptyTitle={t("No endpoints declared")}
                  />
                </PgCard>
              ) : null}

              {activeTab.value === "authentication" && manifest.value?.auth ? (
                <PgCard title={t("Authentication profiles")}>
                  <div class="fr-page-section">
                    {(manifest.value.auth.profiles ?? []).map((profile) => (
                      <div key={profile.id} class="fr-scenario-block">
                        <div class="fr-pill-row">
                          <PgStatusBadge status={profile.type} label={profile.type} toneOverride="info" showDot={false} size="sm" />
                          <strong>{profile.id}</strong>
                          {profile.apply ? <PgMetaPill label={t("Applied in")} value={profile.apply} mono /> : null}
                          {profile.required ? <PgMetaPill label={t("Required")} tone="warning" /> : null}
                        </div>
                        {profile.description ? <PgText class="fr-secondary">{profile.description}</PgText> : null}
                        {(profile.headers ?? []).length ? (
                          <div class="fr-pill-row">
                            {(profile.headers ?? []).map((header) => (
                              <PgMetaPill key={header.name} label={header.name} value={header.format} mono />
                            ))}
                          </div>
                        ) : null}
                        {profile.rotation ? (
                          <div>
                            <div class="fr-meta-label">{t("Credential rotation")}</div>
                            <JsonBlock value={profile.rotation} maxHeight={160} />
                          </div>
                        ) : null}
                      </div>
                    ))}
                    {manifest.value.auth.inboundVerification ? (
                      <div>
                        <div class="fr-meta-label">{t("Inbound verification")}</div>
                        <JsonBlock value={manifest.value.auth.inboundVerification} maxHeight={240} />
                      </div>
                    ) : null}
                    {manifest.value.auth.rotation ? (
                      <div>
                        <div class="fr-meta-label">{t("Rotation policy")}</div>
                        <JsonBlock value={manifest.value.auth.rotation} maxHeight={200} />
                      </div>
                    ) : null}
                  </div>
                </PgCard>
              ) : null}

              {activeTab.value === "lifecycle" && manifest.value?.lifecycle ? (
                <PgCard title={t("Lifecycle state machine")}>
                  <div class="fr-page-section">
                    <PgDescriptionList
                      columns={2}
                      items={[
                        { label: t("Initial state"), value: manifest.value.lifecycle.initialState || "—", mono: true },
                        { label: t("States"), value: (manifest.value.lifecycle.states ?? []).join(", ") || "—", mono: true },
                        { label: t("Terminal states"), value: (manifest.value.lifecycle.terminalStates ?? []).join(", ") || "—", mono: true },
                        { label: t("Wire statuses"), value: String(Object.keys(manifest.value.lifecycle.wireStatuses ?? {}).length) },
                      ] as any}
                    />
                    {manifest.value.lifecycle.transitions?.length ? (
                      <div>
                        <div class="fr-meta-label">{t("Transitions")}</div>
                        <JsonBlock value={manifest.value.lifecycle.transitions} maxHeight={240} />
                      </div>
                    ) : null}
                    {manifest.value.lifecycle.holds || manifest.value.lifecycle.refunds ? (
                      <div class="fr-scenario-grid">
                        {manifest.value.lifecycle.holds ? (
                          <div>
                            <div class="fr-meta-label">{t("Holds")}</div>
                            <JsonBlock value={manifest.value.lifecycle.holds} maxHeight={180} />
                          </div>
                        ) : null}
                        {manifest.value.lifecycle.refunds ? (
                          <div>
                            <div class="fr-meta-label">{t("Refunds")}</div>
                            <JsonBlock value={manifest.value.lifecycle.refunds} maxHeight={180} />
                          </div>
                        ) : null}
                      </div>
                    ) : null}
                  </div>
                </PgCard>
              ) : null}

              {activeTab.value === "webhooks" && manifest.value?.webhooks ? (
                <PgCard title={t("Webhook contract")}>
                  <div class="fr-page-section">
                    <div class="fr-pill-row">
                      {(manifest.value.webhooks.events ?? []).map((event, index) => {
                        const eventName = typeof event === "string" ? event : event.name ?? event.type ?? `event-${index}`;
                        return <PgMetaPill key={`${eventName}-${index}`} label={eventName} tone="brand" mono />;
                      })}
                    </div>
                    {manifest.value.webhooks.signing ? (
                      <PgDescriptionList
                        columns={2}
                        items={[
                          { label: t("Algorithm"), value: manifest.value.webhooks.signing.algorithm || "—", mono: true },
                          { label: t("Signature header"), value: manifest.value.webhooks.signing.signatureHeader || "—", mono: true },
                          { label: t("Canonicalization"), value: manifest.value.webhooks.signing.canonicalizationMode || "—", mono: true },
                          { label: t("Output encoding"), value: manifest.value.webhooks.signing.outputEncoding || "—", mono: true },
                          { label: t("Timestamp header"), value: manifest.value.webhooks.signing.timestampHeader || "—", mono: true },
                          { label: t("Tolerance (seconds)"), value: String(manifest.value.webhooks.signing.timestampToleranceSeconds ?? 0) },
                        ] as any}
                      />
                    ) : null}
                    {manifest.value.webhooks.correlation ? (
                      <div>
                        <div class="fr-meta-label">{t("Correlation")}</div>
                        <JsonBlock value={manifest.value.webhooks.correlation} maxHeight={200} />
                      </div>
                    ) : null}
                    {manifest.value.webhooks.retry ? (
                      <div>
                        <div class="fr-meta-label">{t("Retry & delivery")}</div>
                        <JsonBlock value={manifest.value.webhooks.retry} maxHeight={200} />
                      </div>
                    ) : null}
                  </div>
                </PgCard>
              ) : null}

              <PgCard
                title={t("Provider manual")}
                subtitle={`${DOC_LABELS[activeTab.value] ?? activeTab.value} · ${docFileFor(activeTab.value)}`}
                v-slots={{
                  headerActions: () => (
                    <PgButton size="sm" variant="text" prependIcon="mdi-download" disabled={!docAvailable(activeTab.value)} onClick={() => void downloadCurrent()}>
                      {t("Download")}
                    </PgButton>
                  ),
                }}
              >
                {!docAvailable(activeTab.value) ? (
                  <PgText muted>{t("This document is not published for this provider.")}</PgText>
                ) : docLoading.value ? (
                  <PgLoadingScreen label={t("Loading document…")} minHeight="180px" />
                ) : docError.value ? (
                  <PgAlert tone="danger">{docError.value}</PgAlert>
                ) : isJsonTab(activeTab.value) ? (
                  <JsonBlock value={docJson.value ?? ""} maxHeight={560} />
                ) : (
                  <MarkdownDoc source={docText.value} />
                )}
              </PgCard>
              {runtimeDocsLoading.value || runtimeDocs.value || runtimeDocsError.value ? (
                <PgCard
                  title={t("Runtime contract manual")}
                  subtitle={t("Generated by the running Fake Rails service; compare with the bundled manuals.")}
                >
                  {runtimeDocsError.value ? (
                    <PgAlert tone="warning" density="compact">{runtimeDocsError.value}</PgAlert>
                  ) : runtimeDocsLoading.value && !runtimeDocs.value ? (
                    <PgLoadingScreen label={t("Loading runtime manual…")} minHeight="120px" />
                  ) : (
                    <MarkdownDoc source={runtimeDocs.value} />
                  )}
                </PgCard>
              ) : null}
            </div>

            <div class="fr-page-section">
              <PgCard title={t("Documentation map")} noPadding>
                <PgList density="compact">
                  {DOC_TABS.filter((tab) => docAvailable(tab)).map((tab) => (
                    <PgListItem
                      key={tab}
                      title={t(tab === "openapi" ? "OpenAPI" : tab === "asyncapi" ? "AsyncAPI" : DOC_LABELS[tab] ?? tab)}
                      prependIcon={isJsonTab(tab) ? "mdi-code-json" : "mdi-file-document-outline"}
                      active={activeTab.value === tab}
                      onClick={() => selectTab(tab)}
                    />
                  ))}
                </PgList>
              </PgCard>
              <PgCard title={t("Quick facts")}>
                <PgDescriptionList
                  items={[
                    { label: t("Provider code"), value: summary.code, mono: true },
                    { label: t("Rail code"), value: summary.railCode, mono: true },
                    { label: t("Gateway code"), value: summary.gatewayCode, mono: true },
                    { label: t("Webhook header"), value: summary.webhookSigning.signatureHeader || "—", mono: true },
                    { label: t("Machine-readable docs"), value: `${summary.hasOpenApi ? "OpenAPI" : ""}${summary.hasOpenApi && summary.hasAsyncApi ? " · " : ""}${summary.hasAsyncApi ? "AsyncAPI" : ""}` },
                  ] as any}
                />
                <PgDivider />
                <div class="d-flex flex-wrap ga-2">
                  {summary.hasOpenApi ? (
                    <PgButton size="sm" variant="outlined" href={providerRawUrl(summary.code, "openapi.json")} target="_blank" prependIcon="mdi-open-in-new">
                      {t("View OpenAPI")}
                    </PgButton>
                  ) : null}
                  {summary.hasAsyncApi ? (
                    <PgButton size="sm" variant="outlined" href={providerRawUrl(summary.code, "asyncapi.json")} target="_blank" prependIcon="mdi-open-in-new">
                      {t("View AsyncAPI")}
                    </PgButton>
                  ) : null}
                </div>
              </PgCard>
              {loading.value ? <PgText type="caption" muted>{t("Refreshing live metadata…")}</PgText> : null}
            </div>
          </div>
        </div>
      </PortalLayout>
    );
  };
}, { rerender: true });

const phaseKey = (phase: unknown): string => {
  switch (String(phase ?? "").toUpperCase()) {
    case "INITIATE":
      return "Initiating phase";
    case "SUBMIT":
      return "Submission phase";
    case "VERIFY":
      return "Verification phase";
    case "WEBHOOK":
      return "Webhook phase";
    case "REFUND":
      return "Refund phase";
    case "CREDENTIAL_CHECK":
      return "Credential check";
    case "PRE_INITIATE":
      return "Pre-initiate";
    case "CANCEL":
      return "Cancel";
    case "VOID":
      return "Void";
    case "CAPTURE":
      return "Capture";
    case "SETTLEMENT_FETCH":
      return "Settlement fetch";
    default:
      return String(phase ?? "");
  }
};

const providerRawUrl = (code: string, file: string): string => `/provider-docs/${encodeURIComponent(code)}/v1/${encodeURIComponent(file)}`;

export default ProviderDetailPage;
