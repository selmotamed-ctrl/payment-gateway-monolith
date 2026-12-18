import { dc } from "@/utils/dc";
import { computed, onMounted, ref } from "vue";
import {
  PgAlert,
  PgButton,
  PgCard,
  PgDivider,
  PgDrawer,
  PgMetaPill,
  PgMetricStrip,
  PgPageHeader,
  PgSegmentedTabs,
  PgSlider,
  PgStatusBadge,
  PgSwitch,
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
import { api } from "@/utils/api";
import { askConfirm } from "@/utils/confirm";
import { describeError } from "@/utils/errors";
import { formatDateTime } from "@/utils/format";
import {
  FAILURE_MODES,
  FAILURE_MODE_KEYS,
  FAILURE_PHASES,
  FAILURE_PHASE_KEYS,
  SCENARIO_PRESETS,
  SCENARIO_PRESET_KEYS,
  collectionModeKey,
} from "@/utils/labels";
import type { ProviderDescriptor, Scenario } from "@/types/api";

const cloneScenario = (scenario: Scenario): Scenario => JSON.parse(JSON.stringify(scenario)) as Scenario;

const PHASE_FIELDS = [
  { key: "initiateFailWeight", phase: "INITIATE" },
  { key: "submitFailWeight", phase: "SUBMIT" },
  { key: "verifyFailWeight", phase: "VERIFY" },
  { key: "webhookFailWeight", phase: "WEBHOOK" },
  { key: "refundFailWeight", phase: "REFUND" },
] as const;

const ScenariosPage = dc(() => {
  const { t, current } = useLocale();
  const rails = ref<ProviderDescriptor[]>([]);
  const scenarios = ref<Record<string, Scenario>>({});
  const loading = ref(false);
  const error = ref("");
  const busyPreset = ref("");

  const editorOpen = ref(false);
  const editorRail = ref<string | null>(null);
  const draft = ref<Scenario | null>(null);
  const editorTab = ref("editor");
  const saveBusy = ref(false);
  const saveError = ref("");
  const audit = ref<Array<Record<string, any>>>([]);
  const auditLoading = ref(false);
  const auditError = ref("");

  const load = async () => {
    loading.value = true;
    error.value = "";
    try {
      const response = await api<{ rails: ProviderDescriptor[]; scenarios: Scenario[] }>("/portal-api/scenarios");
      rails.value = response.rails ?? [];
      const map: Record<string, Scenario> = {};
      for (const scenario of response.scenarios ?? []) map[scenario.railCode] = scenario;
      scenarios.value = map;
      if (editorRail.value && map[editorRail.value]) draft.value = cloneScenario(map[editorRail.value]!);
    } catch (caught) {
      error.value = describeError(caught, t);
    } finally {
      loading.value = false;
    }
  };

  onMounted(() => {
    void load();
  });

  const apiError = (caught: unknown) => describeError(caught, t);

  const globalPreset = async (preset: string) => {
    busyPreset.value = `global:${preset}`;
    try {
      const response = await api<{ scenarios: Scenario[] }>(`/portal-api/scenarios/global/${encodeURIComponent(preset)}`, {
        method: "POST",
        body: {},
      });
      const map: Record<string, Scenario> = {};
      for (const scenario of response.scenarios ?? []) map[scenario.railCode] = scenario;
      scenarios.value = map;
      if (editorRail.value && map[editorRail.value]) draft.value = cloneScenario(map[editorRail.value]!);
      showToast({ tone: "success", message: `${t("Global preset applied")}: ${t(SCENARIO_PRESET_KEYS[preset] ?? preset)}` });
    } catch (caught) {
      showToast({ tone: "danger", message: apiError(caught) });
    } finally {
      busyPreset.value = "";
    }
  };

  const resetAll = async () => {
    const ok = await askConfirm({
      title: t("Reset all scenarios"),
      message: t("Reset every rail scenario to the healthy baseline?"),
      confirmLabel: t("Reset all"),
      tone: "danger",
    });
    if (!ok) return;
    busyPreset.value = "reset";
    try {
      const response = await api<{ scenarios: Scenario[] }>("/portal-api/scenarios/reset", { method: "POST", body: {} });
      const map: Record<string, Scenario> = {};
      for (const scenario of response.scenarios ?? []) map[scenario.railCode] = scenario;
      scenarios.value = map;
      if (editorRail.value && map[editorRail.value]) draft.value = cloneScenario(map[editorRail.value]!);
      showToast({ tone: "success", message: t("All scenarios reset") });
    } catch (caught) {
      showToast({ tone: "danger", message: apiError(caught) });
    } finally {
      busyPreset.value = "";
    }
  };

  const loadAudit = async (rail: string) => {
    auditLoading.value = true;
    auditError.value = "";
    try {
      const response = await api<{ audit: Array<Record<string, any>> }>(`/portal-api/scenarios/${encodeURIComponent(rail)}/audit`);
      audit.value = response.audit ?? [];
    } catch (caught) {
      audit.value = [];
      auditError.value = apiError(caught);
    } finally {
      auditLoading.value = false;
    }
  };

  const openEditor = (railCode: string, tab = "editor") => {
    const scenario = scenarios.value[railCode];
    if (!scenario) return;
    editorRail.value = railCode;
    draft.value = cloneScenario(scenario);
    editorTab.value = tab;
    saveError.value = "";
    editorOpen.value = true;
    void loadAudit(railCode);
  };

  const railName = (railCode: string): string => rails.value.find((rail) => rail.railCode === railCode)?.name ?? railCode;

  const applyRailPreset = async (preset: string) => {
    if (!editorRail.value) return;
    saveBusy.value = true;
    saveError.value = "";
    try {
      const response = await api<{ scenario: Scenario }>(
        `/portal-api/scenarios/preset/${encodeURIComponent(editorRail.value)}/${encodeURIComponent(preset)}`,
        { method: "POST", body: {} },
      );
      draft.value = cloneScenario(response.scenario);
      scenarios.value = { ...scenarios.value, [response.scenario.railCode]: response.scenario };
      showToast({ tone: "success", message: `${t("Preset applied")}: ${t(SCENARIO_PRESET_KEYS[preset] ?? preset)}` });
      await loadAudit(editorRail.value);
    } catch (caught) {
      saveError.value = apiError(caught);
    } finally {
      saveBusy.value = false;
    }
  };

  const save = async () => {
    if (!editorRail.value || !draft.value || saveBusy.value) return;
    saveBusy.value = true;
    saveError.value = "";
    try {
      const response = await api<{ scenario: Scenario }>(`/portal-api/scenarios/${encodeURIComponent(editorRail.value)}`, {
        method: "PUT",
        body: {
          enabled: draft.value.enabled,
          overallFailureChancePercent: Number(draft.value.overallFailureChancePercent) || 0,
          phaseBreakdown: draft.value.phaseBreakdown,
          failureModeWeights: draft.value.failureModeWeights,
          latencyMs: { min: Number(draft.value.latencyMs.min) || 0, max: Number(draft.value.latencyMs.max) || 0 },
          autoApproveAsyncAfterSec:
            draft.value.autoApproveAsyncAfterSec === null || draft.value.autoApproveAsyncAfterSec === undefined
              ? null
              : Number(draft.value.autoApproveAsyncAfterSec),
          webhookBehavior: {
            delaySeconds: Number(draft.value.webhookBehavior.delaySeconds) || 0,
            duplicateCount: Number(draft.value.webhookBehavior.duplicateCount) || 1,
            outOfOrderPendingAfterPaid: Boolean(draft.value.webhookBehavior.outOfOrderPendingAfterPaid),
            corruptSignatureChancePercent: Number(draft.value.webhookBehavior.corruptSignatureChancePercent) || 0,
          },
          bypassMagicTriggers: Boolean(draft.value.bypassMagicTriggers),
        },
      });
      draft.value = cloneScenario(response.scenario);
      scenarios.value = { ...scenarios.value, [response.scenario.railCode]: response.scenario };
      showToast({ tone: "success", message: t("Scenario saved") });
      await loadAudit(editorRail.value);
    } catch (caught) {
      saveError.value = apiError(caught);
    } finally {
      saveBusy.value = false;
    }
  };

  const updateDraft = (mutator: (value: Scenario) => void) => {
    if (!draft.value) return;
    mutator(draft.value);
  };

  const setWeight = (mode: string, value: string) => {
    if (!draft.value) return;
    draft.value.failureModeWeights = {
      ...draft.value.failureModeWeights,
      [mode]: Number(value) || 0,
    };
  };

  const setPhaseWeight = (key: string, value: string) => {
    if (!draft.value) return;
    draft.value.phaseBreakdown = {
      ...draft.value.phaseBreakdown,
      [key]: Number(value) || 0,
    } as Scenario["phaseBreakdown"];
  };

  const rows = computed(() =>
    rails.value
      .filter((rail) => scenarios.value[rail.railCode])
      .map((rail) => ({ ...rail, scenario: scenarios.value[rail.railCode]! })),
  );

  const metrics = () => {
    const values = Object.values(scenarios.value);
    return [
      { key: "rails", label: t("Rails"), value: rails.value.length, icon: "mdi-connection" },
      { key: "enabled", label: t("Enabled rails"), value: values.filter((scenario) => scenario.enabled).length, icon: "mdi-check-circle-outline" },
      { key: "failing", label: t("Rails with scripted failures"), value: values.filter((scenario) => Number(scenario.overallFailureChancePercent) > 0).length, icon: "mdi-alert-outline", tone: "warning" as const },
      { key: "auto", label: t("Auto-approve async rails"), value: values.filter((scenario) => scenario.autoApproveAsyncAfterSec !== null && scenario.autoApproveAsyncAfterSec !== undefined).length, icon: "mdi-timer-outline" },
    ];
  };

  const headers: TableHeader<any>[] = [
    {
      key: "name",
      label: "Provider",
      Value: ({ row }) => (
        <div>
          <div style={{ fontWeight: 600 }}>{row.name}</div>
          <div class="fr-mono fr-muted">{row.railCode} / {row.gatewayCode}</div>
        </div>
      ),
    },
    {
      key: "collectionModes",
      label: "Collection modes",
      sortable: false,
      Value: ({ row }) => (
        <div class="fr-pill-row">
          {(row.collectionModes ?? []).map((mode: string) => (
            <PgMetaPill key={mode} label={t(collectionModeKey(mode))} tone="info" />
          ))}
        </div>
      ),
    },
    {
      key: "status",
      label: "State",
      Value: ({ row }) => (
        <PgStatusBadge
          status={row.scenario.enabled ? "ENABLED" : "DISABLED"}
          label={row.scenario.enabled ? t("Enabled") : t("Outage")}
          toneOverride={row.scenario.enabled ? "success" : "danger"}
          showDot={false}
          size="sm"
        />
      ),
    },
    {
      key: "failure",
      label: "Failure chance",
      Value: ({ row }) => (
        <div class="d-flex align-center ga-2">
          <span class="pg-tabular">{`${row.scenario.overallFailureChancePercent ?? 0}%`}</span>
          {Number(row.scenario.overallFailureChancePercent) > 0 ? (
            <PgStatusBadge status="RISK" label={t("Faults possible")} toneOverride="warning" showDot={false} size="sm" />
          ) : null}
        </div>
      ),
    },
    {
      key: "latency",
      label: "Latency",
      Value: ({ row }) => <span class="fr-mono">{`${row.scenario.latencyMs?.min ?? 0}–${row.scenario.latencyMs?.max ?? 0} ms`}</span>,
    },
    {
      key: "auto",
      label: "Auto-approve",
      Value: ({ row }) =>
        row.scenario.autoApproveAsyncAfterSec !== null && row.scenario.autoApproveAsyncAfterSec !== undefined ? (
          <PgMetaPill label={`${row.scenario.autoApproveAsyncAfterSec}s`} tone="warning" mono />
        ) : (
          <PgText muted>—</PgText>
        ),
    },
    {
      key: "webhooks",
      label: "Webhook anomalies",
      sortable: false,
      Value: ({ row }) => (
        <div class="fr-pill-row">
          {Number(row.scenario.webhookBehavior?.delaySeconds) > 0 ? (
            <PgMetaPill label={t("Delay")} value={`${row.scenario.webhookBehavior.delaySeconds}s`} tone="warning" />
          ) : null}
          {Number(row.scenario.webhookBehavior?.duplicateCount) > 1 ? (
            <PgMetaPill label={t("Duplicates")} value={row.scenario.webhookBehavior.duplicateCount} tone="warning" />
          ) : null}
          {row.scenario.webhookBehavior?.outOfOrderPendingAfterPaid ? (
            <PgMetaPill label={t("Out of order")} tone="warning" />
          ) : null}
          {Number(row.scenario.webhookBehavior?.corruptSignatureChancePercent) > 0 ? (
            <PgMetaPill label={t("Bad signature")} value={`${row.scenario.webhookBehavior.corruptSignatureChancePercent}%`} tone="danger" />
          ) : null}
          {Number(row.scenario.webhookBehavior?.delaySeconds) === 0 &&
          Number(row.scenario.webhookBehavior?.duplicateCount) <= 1 &&
          !row.scenario.webhookBehavior?.outOfOrderPendingAfterPaid &&
          Number(row.scenario.webhookBehavior?.corruptSignatureChancePercent) === 0 ? (
            <PgText muted>—</PgText>
          ) : null}
        </div>
      ),
    },
    {
      key: "actions",
      label: "Actions",
      sortable: false,
      Value: ({ row }) => (
        <TableRowActions
          primaryAction={{
            label: t("Edit scenario"),
            icon: "mdi-pencil-outline",
            onClick: () => openEditor(row.railCode),
          }}
          items={[
            {
              key: "audit",
              label: t("View audit"),
              icon: "mdi-history",
              onClick: () => openEditor(row.railCode, "audit"),
            },
          ]}
        />
      ),
    },
  ];

  const auditHeaders: TableHeader<any>[] = [
    { key: "created_at", label: "Time", Value: ({ row }) => <span class="fr-mono">{formatDateTime(row.created_at, String(current?.value ?? "en"))}</span> },
    { key: "actor", label: "Actor", Value: ({ row }) => <span class="fr-mono">{String(row.actor ?? "")}</span> },
    { key: "action", label: "Action", Value: ({ row }) => <PgStatusBadge status={String(row.action ?? "")} label={String(row.action ?? "")} toneOverride="neutral" showDot={false} size="sm" /> },
    { key: "target", label: "Target", Value: ({ row }) => <span class="fr-mono">{String(row.target ?? "")}</span> },
    {
      key: "payload_json",
      label: "Payload",
      sortable: false,
      Value: ({ row }) => (
        <span class="fr-mono fr-break" style={{ fontSize: "11.5px" }}>
          {String(row.payload_json ?? "").slice(0, 140)}
        </span>
      ),
    },
  ];

  const phases = PHASE_FIELDS;
  const modeList = [...FAILURE_MODES];
  const presetList = [...SCENARIO_PRESETS];

  return () => (
    <PortalLayout>
      <PgPageHeader
        title={t("Scenarios & chaos")}
        subtitle={t("Per-rail failure weights, phase distribution, latency, auto-approval, webhook anomalies and audit history.")}
        v-slots={{
          actions: () => (<>
              <PgButton variant="outlined" size="sm" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>
                {t("Refresh")}
              </PgButton>
              <PgButton variant="outlined-danger" size="sm" prependIcon="mdi-restore" loading={busyPreset.value === "reset"} onClick={() => void resetAll()}>
                {t("Reset all")}
              </PgButton>
            </>
          ),
        }}
      />
      <div class="fr-page-section">
        {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}
        <PgMetricStrip items={metrics()} loading={loading.value} />
        <PgCard title={t("Global presets")} subtitle={t("Apply a deterministic baseline to every rail in this execution plane.")}>
          <div class="fr-pill-row">
            {presetList.map((preset) => (
              <PgButton
                key={preset}
                size="sm"
                variant={preset === "outage" ? "outlined-danger" : "outlined"}
                loading={busyPreset.value === `global:${preset}`}
                onClick={() => void globalPreset(preset)}
              >
                {t(SCENARIO_PRESET_KEYS[preset] ?? preset)}
              </PgButton>
            ))}
          </div>
        </PgCard>
        <AppTable
          title={t("Rail scenarios")}
          headers={headers}
          rows={rows.value}
          loading={loading.value}
          pageSize={20}
          searchable
          searchPlaceholder={t("Search provider, rail or gateway")}
          emptyTitle={t("No rail scenarios")}
          emptyDescription={t("Scenarios are returned by the Fake Rails service.")}
          onRowClick={(row) => openEditor(row.railCode)}
        />
      </div>

      <PgDrawer
        modelValue={editorOpen.value}
        onUpdate:modelValue={(value: boolean) => {
          editorOpen.value = value;
        }}
        title={editorRail.value ? railName(editorRail.value) : t("Scenario editor")}
        subtitle={editorRail.value ? `${editorRail.value} · ${draft.value?.gatewayCode ?? ""}` : ""}
        width={940}
        v-slots={{
          footer: () => (
            <>
              <PgButton variant="outlined" disabled={saveBusy.value} onClick={() => (editorOpen.value = false)}>
                {t("Close")}
              </PgButton>
              <PgButton variant="primary" prependIcon="mdi-content-save-outline" loading={saveBusy.value} disabled={!draft.value} onClick={() => void save()}>
                {t("Save scenario")}
              </PgButton>
            </>
          ),
        }}
      >
        {draft.value ? (
          <div class="fr-page-section">
            <div class="fr-tabs-scroll">
              <PgSegmentedTabs
                modelValue={editorTab.value}
                tabs={[
                  { value: "editor", label: t("Scenario editor"), icon: "mdi-tune-variant" },
                  { value: "audit", label: t("Audit log"), count: audit.value.length, icon: "mdi-history" },
                ]}
                ariaLabel={t("Scenario sections")}
                size="sm"
                onUpdate:modelValue={(value: string) => {
                  editorTab.value = value;
                }}
              />
            </div>
            {saveError.value ? <PgAlert tone="danger">{saveError.value}</PgAlert> : null}
            {editorTab.value === "editor" ? (
              <div class="fr-page-section">
                <PgCard title={t("Core scenario")} subtitle={t("Failure probability, latency and deterministic magic-input behaviour.")}>
                  <div class="fr-page-section">
                    <div class="d-flex flex-wrap align-center ga-4">
                      <PgSwitch
                        label={t("Rail enabled")}
                        modelValue={draft.value.enabled}
                        onUpdate:modelValue={(value: boolean) => updateDraft((item) => { item.enabled = value === true; })}
                      />
                      <PgSwitch
                        label={t("Bypass magic triggers")}
                        modelValue={draft.value.bypassMagicTriggers}
                        onUpdate:modelValue={(value: boolean) => updateDraft((item) => { item.bypassMagicTriggers = value === true; })}
                      />
                    </div>
                    <div class="pg-field-wrapper">
                      <label>{`${t("Overall failure chance")}: ${draft.value.overallFailureChancePercent}%`}</label>
                      <div class="d-flex align-center ga-3">
                        <PgSlider
                          class="flex-grow-1"
                          ariaLabel={t("Overall failure chance")}
                          modelValue={draft.value.overallFailureChancePercent}
                          min={0}
                          max={100}
                          step={1}
                          hideDetails
                          onUpdate:modelValue={(value: number) => updateDraft((item) => { item.overallFailureChancePercent = value; })}
                        />
                        <div style={{ width: "96px" }}>
                          <PgTextField
                            aria-label={t("Overall failure chance")}
                            type="number"
                            density="compact"
                            variant="outlined"
                            hideDetails
                            modelValue={String(draft.value.overallFailureChancePercent)}
                            onUpdate:modelValue={(value: string) => updateDraft((item) => { item.overallFailureChancePercent = Math.min(100, Math.max(0, Number(value) || 0)); })}
                          />
                        </div>
                      </div>
                    </div>
                    <div class="fr-field-grid">
                      <div class="pg-field-wrapper">
                        <label>{t("Latency min (ms)")}</label>
                        <PgTextField aria-label={t("Latency min (ms)")}
                          type="number"
                          density="compact"
                          variant="outlined"
                          hideDetails
                          modelValue={String(draft.value.latencyMs.min)}
                          onUpdate:modelValue={(value: string) => updateDraft((item) => { item.latencyMs = { ...item.latencyMs, min: Number(value) || 0 }; })}
                        />
                      </div>
                      <div class="pg-field-wrapper">
                        <label>{t("Latency max (ms)")}</label>
                        <PgTextField aria-label={t("Latency max (ms)")}
                          type="number"
                          density="compact"
                          variant="outlined"
                          hideDetails
                          modelValue={String(draft.value.latencyMs.max)}
                          onUpdate:modelValue={(value: string) => updateDraft((item) => { item.latencyMs = { ...item.latencyMs, max: Number(value) || 0 }; })}
                        />
                      </div>
                    </div>
                    <div class="fr-page-section" style={{ gap: "8px" }}>
                      <PgSwitch
                        label={t("Auto-approve async (QR / push / redirect) after a delay")}
                        modelValue={draft.value.autoApproveAsyncAfterSec !== null && draft.value.autoApproveAsyncAfterSec !== undefined}
                        onUpdate:modelValue={(value: boolean) =>
                          updateDraft((item) => {
                            item.autoApproveAsyncAfterSec = value === true ? Math.max(1, Number(item.autoApproveAsyncAfterSec ?? 5)) : null;
                          })
                        }
                      />
                      {draft.value.autoApproveAsyncAfterSec !== null && draft.value.autoApproveAsyncAfterSec !== undefined ? (
                        <div class="fr-field-grid fr-field-grid--tight">
                          <div class="pg-field-wrapper">
                            <label>{t("Auto-approve delay (seconds)")}</label>
                            <PgTextField aria-label={t("Auto-approve delay (seconds)")}
                              type="number"
                              density="compact"
                              variant="outlined"
                              hideDetails
                              modelValue={String(draft.value.autoApproveAsyncAfterSec)}
                              onUpdate:modelValue={(value: string) => updateDraft((item) => { item.autoApproveAsyncAfterSec = Math.max(0, Number(value) || 0); })}
                            />
                          </div>
                        </div>
                      ) : null}
                    </div>
                  </div>
                </PgCard>

                <PgCard title={t("Phase failure weights")} subtitle={t("Relative share of failures assigned to each payment phase.")}>
                  <div class="fr-field-grid">
                    {phases.map((phase) => (
                      <div key={phase.key} class="pg-field-wrapper">
                        <label>{`${t(FAILURE_PHASE_KEYS[phase.phase] ?? phase.phase)} · ${phase.phase}`}</label>
                        <PgTextField
                          type="number"
                          density="compact"
                          variant="outlined"
                          hideDetails
                          modelValue={String((draft.value!.phaseBreakdown as any)[phase.key] ?? 0)}
                          onUpdate:modelValue={(value: string) => setPhaseWeight(phase.key, value)}
                        />
                      </div>
                    ))}
                  </div>
                </PgCard>

                <PgCard title={t("Failure mode weights")} subtitle={t("Relative likelihood of each injected failure mode.")}>
                  <div class="fr-field-grid fr-field-grid--tight">
                    {modeList.map((mode) => (
                      <div key={mode} class="pg-field-wrapper">
                        <label>{t(FAILURE_MODE_KEYS[mode] ?? mode)}</label>
                        <div class="fr-weight-row">
                          <PgTextField
                            type="number"
                            density="compact"
                            variant="outlined"
                            hideDetails
                            modelValue={String(draft.value!.failureModeWeights?.[mode] ?? 0)}
                            onUpdate:modelValue={(value: string) => setWeight(mode, value)}
                          />
                          <span class="fr-mono fr-muted" style={{ fontSize: "11px" }}>{mode}</span>
                        </div>
                      </div>
                    ))}
                  </div>
                </PgCard>

                <PgCard title={t("Webhook behaviour")} subtitle={t("Delivery delay, duplicates, ordering, signature corruption and webhook failures.")}>
                  <div class="fr-page-section">
                    <div class="fr-field-grid">
                      <div class="pg-field-wrapper">
                        <label>{t("Webhook delay (seconds)")}</label>
                        <PgTextField aria-label={t("Webhook delay (seconds)")}
                          type="number"
                          density="compact"
                          variant="outlined"
                          hideDetails
                          modelValue={String(draft.value.webhookBehavior.delaySeconds)}
                          onUpdate:modelValue={(value: string) => updateDraft((item) => { item.webhookBehavior = { ...item.webhookBehavior, delaySeconds: Number(value) || 0 }; })}
                        />
                      </div>
                      <div class="pg-field-wrapper">
                        <label>{t("Duplicate count")}</label>
                        <PgTextField aria-label={t("Duplicate count")}
                          type="number"
                          density="compact"
                          variant="outlined"
                          hideDetails
                          modelValue={String(draft.value.webhookBehavior.duplicateCount)}
                          onUpdate:modelValue={(value: string) => updateDraft((item) => { item.webhookBehavior = { ...item.webhookBehavior, duplicateCount: Math.max(1, Number(value) || 1) }; })}
                        />
                      </div>
                    </div>
                    <div class="d-flex flex-wrap ga-4">
                      <PgSwitch
                        label={t("Out-of-order PENDING after PAID")}
                        modelValue={draft.value.webhookBehavior.outOfOrderPendingAfterPaid}
                        onUpdate:modelValue={(value: boolean) => updateDraft((item) => { item.webhookBehavior = { ...item.webhookBehavior, outOfOrderPendingAfterPaid: value === true }; })}
                      />
                    </div>
                    <div class="pg-field-wrapper">
                      <label>{`${t("Corrupt signature chance")}: ${draft.value.webhookBehavior.corruptSignatureChancePercent}%`}</label>
                      <div class="d-flex align-center ga-3">
                        <PgSlider
                          class="flex-grow-1"
                          ariaLabel={t("Corrupt signature chance")}
                          modelValue={draft.value.webhookBehavior.corruptSignatureChancePercent}
                          min={0}
                          max={100}
                          step={5}
                          hideDetails
                          onUpdate:modelValue={(value: number) => updateDraft((item) => { item.webhookBehavior = { ...item.webhookBehavior, corruptSignatureChancePercent: value }; })}
                        />
                        <strong class="pg-tabular">{`${draft.value.webhookBehavior.corruptSignatureChancePercent}%`}</strong>
                      </div>
                    </div>
                    <PgDivider />
                    <div>
                      <div class="fr-meta-label" style={{ marginBottom: "8px" }}>{t("Rail presets")}</div>
                      <div class="fr-pill-row">
                        {presetList.map((preset) => (
                          <PgButton
                            key={preset}
                            size="sm"
                            variant={preset === "outage" ? "outlined-danger" : "outlined"}
                            disabled={saveBusy.value}
                            loading={busyPreset.value === `rail:${preset}`}
                            onClick={() => {
                              busyPreset.value = `rail:${preset}`;
                              void applyRailPreset(preset).finally(() => { busyPreset.value = ""; });
                            }}
                          >
                            {t(SCENARIO_PRESET_KEYS[preset] ?? preset)}
                          </PgButton>
                        ))}
                      </div>
                    </div>
                  </div>
                </PgCard>
              </div>
            ) : null}
            {editorTab.value === "audit" ? (
              <PgCard title={t("Scenario audit log")} subtitle={t("Recent portal and control changes for this rail.")}>
                {auditError.value ? <PgAlert tone="danger">{auditError.value}</PgAlert> : null}
                {auditLoading.value ? (
                  <PgText muted>{t("Loading audit log…")}</PgText>
                ) : audit.value.length === 0 ? (
                  <PgText muted>{t("No audit entries for this rail yet.")}</PgText>
                ) : (
                  <div class="table-wrapper" style={{ overflowX: "auto" }}>
                    <PgTable items={audit.value} headers={auditHeaders} searchable={false} density="compact" />
                  </div>
                )}
              </PgCard>
            ) : null}
          </div>
        ) : null}
      </PgDrawer>
    </PortalLayout>
  );
});

export default ScenariosPage;
