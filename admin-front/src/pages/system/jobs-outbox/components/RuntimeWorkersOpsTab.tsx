import { computed, ref } from "vue";
import { useRoute } from "vue-router";
import { defineComponent } from "@/utils/dc";
import {
    FormField,
    FormModal,
    MetaPill,
    MetricStrip,
    type MetricItem,
    MonoRef,
    PgAlert,
    PgAutocomplete,
    PgButton,
    PgCheckbox,
    PgDateInput,
    PgStack,
    PgSwitch,
    PgTextField,
    SectionFields,
    StateView,
    StatusBadge,
    SurfaceCard,
    ThemedText,
    ThemedView,
} from "@pg/ui";
import type { TableHeader } from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { hasOneOfAuthorities } from "@/state/user";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { useLocale } from "@/utils/vael-compat";
import {
    parseOptionalInteger,
    fromDateTimeParts,
    toDateTimeParts,
    timeOptionsWith,
    type DateTimeParts,
} from "@/pages/settings/platform/components/evolutionDateTime";

type WorkerControlRow = {
    name: string;
    enabled: boolean;
    paused: boolean;
    isMoneyCritical: boolean;
    intervalMs: number;
    batchSize: number;
    concurrency: number;
    dryRun: boolean;
    pausedUntil: string | null;
    version: number;
    updatedAt: string;
    runtime?: { running?: boolean; ticks?: number; failures?: number; backlog?: number | null } | null;
};

type OpsMetrics = {
    summary: {
        totalWorkers?: number;
        total_workers?: number;
        runningWorkers?: number;
        running_workers?: number;
        failingWorkers?: number;
        failing_workers?: number;
        totalBacklog?: number;
        total_backlog?: number;
        degraded?: boolean;
        replicaLags?: Array<{ replica_name?: string; lag_ms?: number; healthy?: boolean }>;
        expiringCerts?: Array<{ cert_name?: string; expires_in_days?: number; critical?: boolean }>;
    };
    queues: {
        outboxPending: number;
        jobsQueued: number;
        jobsFailed: number;
        inboundPending: number;
        failedNotifications: number;
    };
};

type SandboxAudit = {
    id: string;
    syncType: string;
    actorRole: string | null;
    summary: Record<string, unknown>;
    createdAt: string;
};

/** Runtime Worker Control, Live Operations Metrics, and Sandbox Reference Sync (`E-F02`, `E-F18`, `E-F19`). */
export const RuntimeWorkersOpsTab = defineComponent({
    name: "RuntimeWorkersOpsTab",
    setup() {
        const { t } = useLocale();
        const route = useRoute();
        const canWrite = computed(() => hasOneOfAuthorities(["settings:write", "system:write"]));

        const loading = ref(true);
        const error = ref<string | null>(null);
        const workers = ref<WorkerControlRow[]>([]);
        const metrics = ref<OpsMetrics | null>(null);
        const syncAudits = ref<SandboxAudit[]>([]);
        const safeTables = ref<string[]>([]);
        const syncing = ref(false);

        const editOpen = ref(false);
        const editing = ref<WorkerControlRow | null>(null);
        const form = ref({
            enabled: true,
            intervalMs: "5000",
            batchSize: "100",
            concurrency: "1",
            dryRun: false,
            pausedUntil: { date: "", time: "" } as DateTimeParts,
            proposeApproval: false,
        });
        const saving = ref(false);
        const formError = ref("");
        const fieldErrors = ref({ intervalMs: "", batchSize: "", concurrency: "", pausedUntil: "" });
        let deepLinkOpened = false;

        const load = async () => {
            loading.value = true;
            error.value = null;
            try {
                const [wResp, mResp, sResp] = await Promise.all([
                    api.get(urlsMap.workersV1),
                    api.get(urlsMap.operationsMetrics),
                    api.get(urlsMap.sandboxSync),
                ]);
                const wPayload = wResp.data?.data ?? wResp.data ?? {};
                const mPayload = mResp.data?.data ?? mResp.data ?? {};
                const sPayload = sResp.data?.data ?? sResp.data ?? {};
                workers.value = wPayload.workers ?? [];
                metrics.value = mPayload as OpsMetrics;
                syncAudits.value = sPayload.audits ?? [];
                safeTables.value = sPayload.safeTables ?? [];
                const deepLink = typeof route.query.worker === "string" ? route.query.worker : "";
                if (!deepLinkOpened && deepLink) {
                    const match = workers.value.find((worker) => worker.name === deepLink);
                    if (match) {
                        deepLinkOpened = true;
                        openEdit(match);
                    }
                }
            } catch (e) {
                error.value = extractApiErrorMessage(e);
            } finally {
                loading.value = false;
            }
        };

        void load();

        const openEdit = (row: WorkerControlRow) => {
            editing.value = row;
            form.value = {
                enabled: row.enabled,
                intervalMs: String(row.intervalMs),
                batchSize: String(row.batchSize),
                concurrency: String(row.concurrency),
                dryRun: row.dryRun,
                pausedUntil: toDateTimeParts(row.pausedUntil),
                proposeApproval: false,
            };
            fieldErrors.value = { intervalMs: "", batchSize: "", concurrency: "", pausedUntil: "" };
            formError.value = "";
            editOpen.value = true;
        };

        const saveWorker = async () => {
            if (!editing.value || saving.value) return;
            formError.value = "";
            fieldErrors.value = { intervalMs: "", batchSize: "", concurrency: "", pausedUntil: "" };
            const interval = parseOptionalInteger(form.value.intervalMs, 100, 86_400_000);
            if (interval.error || interval.value === null) {
                fieldErrors.value = { ...fieldErrors.value, intervalMs: t("Interval must be between 100 and 86400000 ms") };
                return;
            }
            const batch = parseOptionalInteger(form.value.batchSize, 1, 5000);
            if (batch.error || batch.value === null) {
                fieldErrors.value = { ...fieldErrors.value, batchSize: t("Batch size must be between 1 and 5000") };
                return;
            }
            const concurrency = parseOptionalInteger(form.value.concurrency, 1, 64);
            if (concurrency.error || concurrency.value === null) {
                fieldErrors.value = { ...fieldErrors.value, concurrency: t("Concurrency must be between 1 and 64") };
                return;
            }
            const pausedUntil = fromDateTimeParts(form.value.pausedUntil);
            if (form.value.pausedUntil.date && !pausedUntil) {
                fieldErrors.value = { ...fieldErrors.value, pausedUntil: t("Enter a valid pause date") };
                return;
            }
            saving.value = true;
            try {
                const resp = await api.put(urlsMap.workerV1Detail(editing.value.name), {
                    enabled: form.value.enabled,
                    intervalMs: interval.value,
                    batchSize: batch.value,
                    concurrency: concurrency.value,
                    dryRun: form.value.dryRun,
                    pausedUntil,
                    proposeApproval: form.value.proposeApproval,
                });
                const payload = resp.data?.data ?? resp.data ?? {};
                const pendingApproval = resp.status === 202 || payload.pendingApproval === true;
                showSnackBar({
                    type: pendingApproval ? "primary" : "success",
                    message: pendingApproval
                        ? `${t("Approval request created for money-critical worker change")}${payload.approvalRequestId ? ` · ${payload.approvalRequestId}` : ""}`
                        : t("Worker control updated"),
                });
                editOpen.value = false;
                await load();
            } catch (e) {
                formError.value = extractApiErrorMessage(e);
            } finally {
                saving.value = false;
            }
        };

        const runSandboxSync = async (dryRun: boolean) => {
            syncing.value = true;
            try {
                const resp = await api.post(urlsMap.sandboxSync, { dryRun, tables: [] });
                const payload = resp.data?.data ?? resp.data ?? {};
                const count = payload.plan?.allowed_tables?.length ?? safeTables.value.length;
                showSnackBar({
                    type: "success",
                    message: dryRun
                        ? `${t("Dry-run plan verified")} (${count})`
                        : `${t("Sandbox reference sync completed")} (${count})`,
                });
                await load();
            } catch (e) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
            } finally {
                syncing.value = false;
            }
        };

        const opsMetricItems = computed<MetricItem[]>(() => {
            const q = metrics.value?.queues;
            const s = metrics.value?.summary;
            if (!q || !s) return [];
            const totalW = s.totalWorkers ?? s.total_workers ?? workers.value.length;
            const runningW = s.runningWorkers ?? s.running_workers ?? 0;
            const failingW = s.failingWorkers ?? s.failing_workers ?? 0;
            return [
                {
                    key: "workers",
                    label: t("Active workers"),
                    value: `${runningW} / ${totalW}`,
                    badge: failingW > 0 ? t("Failing") : t("Healthy"),
                    badgeTone: failingW > 0 ? "danger" : "success",
                },
                { key: "outbox", label: t("Outbox pending"), value: String(q.outboxPending) },
                { key: "jobs", label: t("Jobs queued"), value: String(q.jobsQueued) },
                {
                    key: "jobsFailed",
                    label: t("Jobs failed"),
                    value: String(q.jobsFailed),
                    badge: q.jobsFailed > 0 ? t("Attention") : t("Clear"),
                    badgeTone: q.jobsFailed > 0 ? "warning" : "success",
                },
                { key: "inbound", label: t("Inbound pending"), value: String(q.inboundPending) },
            ];
        });

        const workerHeaders = computed<TableHeader<WorkerControlRow>[]>(() => [
            {
                key: "name",
                label: "Worker",
                Value: ({ row }) => (
                    <ThemedView style={{ flexDirection: "row", gap: "6px", alignItems: "center" }}>
                        <MonoRef value={row.name} />
                        {row.isMoneyCritical && <MetaPill size="x-small" color="warning">{t("Money critical")}</MetaPill>}
                    </ThemedView>
                ),
            },
            {
                key: "enabled",
                label: "State",
                Value: ({ row }) => (
                    <StatusBadge
                        status={row.enabled && !row.paused ? "RUNNING" : "PAUSED"}
                        label={row.enabled && !row.paused ? t("Enabled") : t("Paused")}
                        toneOverride={row.enabled && !row.paused ? "success" : "warning"}
                    />
                ),
            },
            { key: "intervalMs", label: "Interval (ms)", value: (row) => String(row.intervalMs) },
            { key: "batchSize", label: "Batch size", value: (row) => String(row.batchSize) },
            { key: "concurrency", label: "Concurrency", value: (row) => String(row.concurrency) },
            {
                key: "dryRun",
                label: "Dry run",
                Value: ({ row }) => (row.dryRun ? <MetaPill size="x-small" color="info">DRY_RUN</MetaPill> : <span>—</span>),
            },
            {
                key: "pausedUntil",
                label: "Paused until",
                value: (row) => row.pausedUntil ?? "",
                Value: ({ row }) => {
                    const parts = toDateTimeParts(row.pausedUntil);
                    return parts.date ? (
                        <StatusBadge
                            status="PAUSED"
                            label={`${parts.date} ${parts.time}Z`}
                            toneOverride="warning"
                        />
                    ) : (
                        <ThemedText style={{ fontSize: "11px", opacity: 0.55 }}>—</ThemedText>
                    );
                },
            },
            {
                key: "actions",
                label: "Actions",
                Value: ({ row }) =>
                    canWrite.value ? (
                        <PgButton size="small" variant="tonal" prependIcon="mdi-tune-variant" onClick={() => openEdit(row)}>
                            {t("Configure")}
                        </PgButton>
                    ) : null,
            },
        ]);

        const auditHeaders = computed<TableHeader<SandboxAudit>[]>(() => [
            { key: "id", label: "Audit", Value: ({ row }) => <MonoRef value={row.id} truncate={12} /> },
            { key: "syncType", label: "Type", value: (row) => row.syncType },
            { key: "actorRole", label: "Actor role", value: (row) => row.actorRole ?? "—" },
            { key: "createdAt", label: "Created", value: (row) => row.createdAt },
        ]);

        return () => (
            <PgStack gap="lg">
                {metrics.value && <MetricStrip items={opsMetricItems.value} />}

                {metrics.value?.summary?.degraded && (
                    <PgAlert tone="warning">{t("Operations health reports degraded state on workers, replica lag, or certificate expiry.")}</PgAlert>
                )}

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : (
                    <>
                        <DataTable
                            title={t("Runtime worker controls")}
                            serverMode={false}
                            data={workers.value}
                            headers={workerHeaders.value}
                            loading={loading.value}
                            showNumber={true}
                            xlsx={false}
                            noElevation={true}
                        />

                        <SurfaceCard
                            title={t("Sandbox reference sync")}
                            subtitle={t("Align catalog, policies, and definitions without copying transactional or PII tables.")}
                            v-slots={{
                                headerActions: () =>
                                    canWrite.value ? (
                                        <ThemedView style={{ flexDirection: "row", gap: "8px" }}>
                                            <PgButton size="small" variant="tonal" loading={syncing.value} onClick={() => void runSandboxSync(true)}>
                                                {t("Dry run")}
                                            </PgButton>
                                            <PgButton size="small" color="primary" prependIcon="mdi-refresh" loading={syncing.value} onClick={() => void runSandboxSync(false)}>
                                                {t("Run sandbox sync")}
                                            </PgButton>
                                        </ThemedView>
                                    ) : null,
                            }}
                        >
                            <PgStack gap="sm">
                                <ThemedText style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                                    {`${t("Allowed reference tables")}: ${safeTables.value.join(", ")}`}
                                </ThemedText>
                                <DataTable
                                    title={t("Sync audits")}
                                    serverMode={false}
                                    data={syncAudits.value}
                                    headers={auditHeaders.value}
                                    loading={loading.value}
                                    showNumber={true}
                                    xlsx={false}
                                    noElevation={true}
                                />
                            </PgStack>
                        </SurfaceCard>
                    </>
                )}

                <FormModal
                    modelValue={editOpen.value}
                    onUpdate:modelValue={(v: boolean) => (editOpen.value = v)}
                    title={editing.value ? `${t("Worker")} · ${editing.value.name}` : t("Worker")}
                    size="sm"
                    loading={saving.value}
                    errorMessage={formError.value}
                    submitLabel={t("Save")}
                    onSubmit={() => void saveWorker()}
                >
                    <SectionFields title={t("Runtime settings")}>
                        <FormField label={t("Enabled")}>
                            <PgSwitch
                                modelValue={form.value.enabled}
                                onUpdate:modelValue={(v: boolean | null) => (form.value.enabled = !!v)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Interval (ms)")} error={fieldErrors.value.intervalMs}>
                            <PgTextField
                                type="number"
                                modelValue={form.value.intervalMs}
                                onUpdate:modelValue={(v: string) => {
                                    form.value.intervalMs = v;
                                    if (fieldErrors.value.intervalMs) fieldErrors.value = { ...fieldErrors.value, intervalMs: "" };
                                }}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Batch size")} error={fieldErrors.value.batchSize}>
                            <PgTextField
                                type="number"
                                modelValue={form.value.batchSize}
                                onUpdate:modelValue={(v: string) => {
                                    form.value.batchSize = v;
                                    if (fieldErrors.value.batchSize) fieldErrors.value = { ...fieldErrors.value, batchSize: "" };
                                }}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Concurrency")} error={fieldErrors.value.concurrency}>
                            <PgTextField
                                type="number"
                                modelValue={form.value.concurrency}
                                onUpdate:modelValue={(v: string) => {
                                    form.value.concurrency = v;
                                    if (fieldErrors.value.concurrency) fieldErrors.value = { ...fieldErrors.value, concurrency: "" };
                                }}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Dry run")}>
                            <PgSwitch
                                modelValue={form.value.dryRun}
                                onUpdate:modelValue={(v: boolean | null) => (form.value.dryRun = !!v)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Pause until (UTC, optional)")} hint={t("Leave empty to resume immediately")} error={fieldErrors.value.pausedUntil}>
                            <ThemedView style={{ flexDirection: "row", gap: "8px", alignItems: "flex-start" }}>
                                <PgDateInput
                                    modelValue={form.value.pausedUntil.date}
                                    onUpdate:modelValue={(v: string | null) => {
                                        form.value.pausedUntil = { ...form.value.pausedUntil, date: v ?? "" };
                                        if (fieldErrors.value.pausedUntil) fieldErrors.value = { ...fieldErrors.value, pausedUntil: "" };
                                    }}
                                    clearable
                                    density="compact"
                                    hideDetails
                                />
                                <PgAutocomplete
                                    modelValue={form.value.pausedUntil.time}
                                    onUpdate:modelValue={(v: string | null) =>
                                        (form.value.pausedUntil = { ...form.value.pausedUntil, time: v ?? "" })
                                    }
                                    items={timeOptionsWith(form.value.pausedUntil.time)}
                                    placeholder={t("Time (UTC)")}
                                    aria-label={t("Time (UTC)")}
                                    density="compact"
                                    hideDetails
                                    clearable
                                />
                            </ThemedView>
                        </FormField>
                        {editing.value?.isMoneyCritical && (
                            <PgCheckbox
                                label={t("Submit as maker-checker approval when disabling or pausing")}
                                modelValue={form.value.proposeApproval}
                                onUpdate:modelValue={(v: boolean | null) => (form.value.proposeApproval = !!v)}
                                hideDetails
                            />
                        )}
                    </SectionFields>
                </FormModal>
            </PgStack>
        );
    },
});
