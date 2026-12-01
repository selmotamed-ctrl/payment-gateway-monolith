import { computed, ref } from "vue";
import { defineComponent } from "@/utils/dc";
import {
    FormField,
    FormModal,
    MetaPill,
    MonoRef,
    PgAutocomplete,
    PgButton,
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

type FeatureFlagRow = {
    key: string;
    description: string;
    enabled: boolean;
    rules: {
        planes?: string[];
        allow_merchants?: string[];
        deny_merchants?: string[];
        rollout_percent?: number | null;
    };
    version: number;
    evaluation?: { enabled: boolean; reason: string };
};

type RetryPolicyRow = {
    name: string;
    delaysMs: number[];
    jitterPct: number;
    maxAttempts: number;
    version: number;
};

type CalendarRow = {
    jurisdiction: string;
    calendarDate: string;
    kind: string;
    labelJson: { en?: string; ar?: string };
};

/** Feature Flags evaluator & editor + Retry Policies & Business Calendar manager (`E-F03..05`). */
export const EvolutionFlagsPoliciesTab = defineComponent({
    name: "EvolutionFlagsPoliciesTab",
    setup() {
        const { t, current: locale } = useLocale();
        const canWrite = computed(() => hasOneOfAuthorities(["settings:write", "settings.write"]));

        const loading = ref(true);
        const error = ref<string | null>(null);
        const flags = ref<FeatureFlagRow[]>([]);
        const retryPolicies = ref<RetryPolicyRow[]>([]);
        const slaPolicies = ref<Array<{ domain: string; severityOrPriority: string; hours: number; businessHours: boolean }>>([]);
        const calendar = ref<CalendarRow[]>([]);
        const previewMerchantId = ref("");

        const flagOpen = ref(false);
        const editingFlag = ref<FeatureFlagRow | null>(null);
        const flagForm = ref({ description: "", enabled: false, rolloutPercent: "", allowMerchants: "", denyMerchants: "", planes: "" });
        const flagSaving = ref(false);

        const retryOpen = ref(false);
        const editingRetry = ref<RetryPolicyRow | null>(null);
        const retryForm = ref({ delaysCsv: "", jitterPct: "10", maxAttempts: "4" });
        const retrySaving = ref(false);

        const calOpen = ref(false);
        const calForm = ref({ jurisdiction: "LY", calendarDate: new Date().toISOString().slice(0, 10), kind: "HOLIDAY", label: "" });
        const calSaving = ref(false);

        const load = async () => {
            loading.value = true;
            error.value = null;
            try {
                const [flagsResp, policiesResp] = await Promise.all([
                    api.get(urlsMap.featureFlags, {
                        params: previewMerchantId.value.trim() ? { merchantId: previewMerchantId.value.trim() } : {},
                    }),
                    api.get(urlsMap.policiesV1),
                ]);
                const fPayload = flagsResp.data?.data ?? flagsResp.data ?? {};
                const pPayload = policiesResp.data?.data ?? policiesResp.data ?? {};
                flags.value = fPayload.flags ?? [];
                retryPolicies.value = pPayload.retryPolicies ?? [];
                slaPolicies.value = pPayload.slaPolicies ?? [];
                calendar.value = pPayload.businessCalendar ?? [];
            } catch (e) {
                error.value = extractApiErrorMessage(e);
            } finally {
                loading.value = false;
            }
        };

        void load();

        const openFlagEdit = (row: FeatureFlagRow) => {
            editingFlag.value = row;
            flagForm.value = {
                description: row.description,
                enabled: row.enabled,
                rolloutPercent: row.rules?.rollout_percent != null ? String(row.rules.rollout_percent) : "",
                allowMerchants: (row.rules?.allow_merchants ?? []).join(", "),
                denyMerchants: (row.rules?.deny_merchants ?? []).join(", "),
                planes: (row.rules?.planes ?? []).join(", "),
            };
            flagOpen.value = true;
        };

        const saveFlag = async () => {
            if (!editingFlag.value) return;
            flagSaving.value = true;
            try {
                const splitList = (s: string) => s.split(",").map((x) => x.trim()).filter(Boolean);
                const pctRaw = flagForm.value.rolloutPercent.trim();
                await api.put(urlsMap.featureFlagDetail(editingFlag.value.key), {
                    description: flagForm.value.description,
                    enabled: flagForm.value.enabled,
                    rules: {
                        planes: splitList(flagForm.value.planes),
                        allow_merchants: splitList(flagForm.value.allowMerchants),
                        deny_merchants: splitList(flagForm.value.denyMerchants),
                        ...(pctRaw ? { rollout_percent: Number(pctRaw) } : {}),
                    },
                });
                showSnackBar({ type: "success", message: t("Feature flag updated") });
                flagOpen.value = false;
                await load();
            } catch (e) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
            } finally {
                flagSaving.value = false;
            }
        };

        const openRetryEdit = (row: RetryPolicyRow) => {
            editingRetry.value = row;
            retryForm.value = {
                delaysCsv: row.delaysMs.join(", "),
                jitterPct: String(row.jitterPct),
                maxAttempts: String(row.maxAttempts),
            };
            retryOpen.value = true;
        };

        const saveRetry = async () => {
            if (!editingRetry.value) return;
            retrySaving.value = true;
            try {
                const delaysMs = retryForm.value.delaysCsv
                    .split(",")
                    .map((s) => Number(s.trim()))
                    .filter((n) => Number.isFinite(n) && n > 0);
                await api.put(urlsMap.policiesRetry(editingRetry.value.name), {
                    delaysMs,
                    jitterPct: Number(retryForm.value.jitterPct),
                    maxAttempts: Number(retryForm.value.maxAttempts),
                });
                showSnackBar({ type: "success", message: t("Retry policy updated") });
                retryOpen.value = false;
                await load();
            } catch (e) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
            } finally {
                retrySaving.value = false;
            }
        };

        const saveCalendar = async () => {
            calSaving.value = true;
            try {
                await api.post(urlsMap.policiesCalendar, {
                    jurisdiction: calForm.value.jurisdiction,
                    calendarDate: calForm.value.calendarDate,
                    kind: calForm.value.kind,
                    label: calForm.value.label || calForm.value.kind,
                });
                showSnackBar({ type: "success", message: t("Calendar entry saved") });
                calOpen.value = false;
                await load();
            } catch (e) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
            } finally {
                calSaving.value = false;
            }
        };

        const flagHeaders = computed<TableHeader<FeatureFlagRow>[]>(() => [
            { key: "key", label: "Flag", Value: ({ row }) => <MonoRef value={row.key} /> },
            { key: "description", label: "Description", value: (row) => row.description },
            {
                key: "enabled",
                label: "Enabled",
                Value: ({ row }) => (
                    <StatusBadge
                        status={row.enabled ? "ACTIVE" : "OFF"}
                        label={row.enabled ? t("On") : t("Off")}
                        toneOverride={row.enabled ? "success" : "neutral"}
                    />
                ),
            },
            {
                key: "evaluation",
                label: "Evaluation",
                Value: ({ row }) => (
                    <MetaPill size="x-small" color={row.evaluation?.enabled ? "info" : "neutral"}>
                        {`${row.evaluation?.enabled ? "ON" : "OFF"} (${row.evaluation?.reason ?? "default"})`}
                    </MetaPill>
                ),
            },
            {
                key: "actions",
                label: "Actions",
                Value: ({ row }) =>
                    canWrite.value ? (
                        <PgButton size="small" variant="tonal" prependIcon="mdi-tune-variant" onClick={() => openFlagEdit(row)}>
                            {t("Configure")}
                        </PgButton>
                    ) : null,
            },
        ]);

        const retryHeaders = computed<TableHeader<RetryPolicyRow>[]>(() => [
            { key: "name", label: "Policy", Value: ({ row }) => <MonoRef value={row.name} /> },
            { key: "delaysMs", label: "Backoff (ms)", value: (row) => row.delaysMs.join(", ") },
            { key: "jitterPct", label: "Jitter %", value: (row) => `${row.jitterPct}%` },
            { key: "maxAttempts", label: "Max attempts", value: (row) => String(row.maxAttempts) },
            { key: "version", label: "Version", value: (row) => `v${row.version}` },
            {
                key: "actions",
                label: "Actions",
                Value: ({ row }) =>
                    canWrite.value ? (
                        <PgButton size="small" variant="tonal" prependIcon="mdi-pencil-outline" onClick={() => openRetryEdit(row)}>
                            {t("Edit")}
                        </PgButton>
                    ) : null,
            },
        ]);

        const calHeaders = computed<TableHeader<CalendarRow>[]>(() => [
            { key: "jurisdiction", label: "Jurisdiction", value: (row) => row.jurisdiction },
            { key: "calendarDate", label: "Date", value: (row) => row.calendarDate },
            {
                key: "kind",
                label: "Kind",
                Value: ({ row }) => <StatusBadge status={row.kind} label={row.kind} toneOverride={row.kind === "HOLIDAY" ? "warning" : "info"} />,
            },
            {
                key: "label",
                label: "Label",
                value: (row) => (locale.value === "ar" ? (row.labelJson?.ar ?? row.labelJson?.en ?? "") : (row.labelJson?.en ?? "")),
            },
        ]);

        return () => (
            <PgStack gap="lg">
                <SurfaceCard title={t("Feature flag preview")}>
                    <ThemedView style={{ flexDirection: "row", gap: "12px", flexWrap: "wrap", alignItems: "flex-end" }}>
                        <FormField label={t("Merchant ID (optional rollout test)")}>
                            <PgTextField
                                modelValue={previewMerchantId.value}
                                onUpdate:modelValue={(v: string) => (previewMerchantId.value = v)}
                                placeholder="merchant UUID"
                                density="compact"
                                hideDetails
                            />
                        </FormField>
                        <PgButton variant="tonal" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>
                            {t("Evaluate")}
                        </PgButton>
                    </ThemedView>
                </SurfaceCard>

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : (
                    <>
                        <DataTable
                            title={t("Feature flags")}
                            data={flags.value}
                            headers={flagHeaders.value}
                            loading={loading.value}
                            showNumber={true}
                            xlsx={false}
                            noElevation={true}
                        />
                        <DataTable
                            title={t("Retry policies")}
                            data={retryPolicies.value}
                            headers={retryHeaders.value}
                            loading={loading.value}
                            showNumber={true}
                            xlsx={false}
                            noElevation={true}
                        />
                        <SurfaceCard
                            title={t("Regional calendar overrides")}
                            v-slots={{
                                headerActions: () =>
                                    canWrite.value ? (
                                        <PgButton size="small" color="primary" prependIcon="mdi-plus" onClick={() => (calOpen.value = true)}>
                                            {t("Add holiday / override")}
                                        </PgButton>
                                    ) : null,
                            }}
                        >
                            <DataTable
                                title={t("Regional calendar overrides")}
                                data={calendar.value}
                                headers={calHeaders.value}
                                loading={loading.value}
                                showNumber={true}
                                xlsx={false}
                                noElevation={true}
                            />
                        </SurfaceCard>
                    </>
                )}

                <FormModal
                    modelValue={flagOpen.value}
                    onUpdate:modelValue={(v: boolean) => (flagOpen.value = v)}
                    title={editingFlag.value ? editingFlag.value.key : t("Feature flag")}
                    size="md"
                    loading={flagSaving.value}
                    submitLabel={t("Save")}
                    onSubmit={() => void saveFlag()}
                >
                    <SectionFields title={t("Flag rules")}>
                        <FormField label={t("Enabled")}>
                            <PgSwitch
                                modelValue={flagForm.value.enabled}
                                onUpdate:modelValue={(v: boolean | null) => (flagForm.value.enabled = !!v)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Description")}>
                            <PgTextField
                                modelValue={flagForm.value.description}
                                onUpdate:modelValue={(v: string) => (flagForm.value.description = v)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Rollout % (0-100)")}>
                            <PgTextField
                                type="number"
                                modelValue={flagForm.value.rolloutPercent}
                                onUpdate:modelValue={(v: string) => (flagForm.value.rolloutPercent = v)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Planes (LIVE, SANDBOX)")}>
                            <PgTextField
                                modelValue={flagForm.value.planes}
                                onUpdate:modelValue={(v: string) => (flagForm.value.planes = v)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Allowed merchant IDs (comma separated)")}>
                            <PgTextField
                                modelValue={flagForm.value.allowMerchants}
                                onUpdate:modelValue={(v: string) => (flagForm.value.allowMerchants = v)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Denied merchant IDs (comma separated)")}>
                            <PgTextField
                                modelValue={flagForm.value.denyMerchants}
                                onUpdate:modelValue={(v: string) => (flagForm.value.denyMerchants = v)}
                                hideDetails
                            />
                        </FormField>
                    </SectionFields>
                </FormModal>

                <FormModal
                    modelValue={retryOpen.value}
                    onUpdate:modelValue={(v: boolean) => (retryOpen.value = v)}
                    title={editingRetry.value ? `${t("Retry policy")} · ${editingRetry.value.name}` : t("Retry policy")}
                    size="sm"
                    loading={retrySaving.value}
                    submitLabel={t("Save")}
                    onSubmit={() => void saveRetry()}
                >
                    <FormField label={t("Delays in ms (comma separated)")} required>
                        <PgTextField
                            modelValue={retryForm.value.delaysCsv}
                            onUpdate:modelValue={(v: string) => (retryForm.value.delaysCsv = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Jitter %")}>
                        <PgTextField
                            type="number"
                            modelValue={retryForm.value.jitterPct}
                            onUpdate:modelValue={(v: string) => (retryForm.value.jitterPct = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Max attempts")}>
                        <PgTextField
                            type="number"
                            modelValue={retryForm.value.maxAttempts}
                            onUpdate:modelValue={(v: string) => (retryForm.value.maxAttempts = v)}
                            hideDetails
                        />
                    </FormField>
                </FormModal>

                <FormModal
                    modelValue={calOpen.value}
                    onUpdate:modelValue={(v: boolean) => (calOpen.value = v)}
                    title={t("Add holiday / override")}
                    size="sm"
                    loading={calSaving.value}
                    submitLabel={t("Save")}
                    onSubmit={() => void saveCalendar()}
                >
                    <FormField label={t("Jurisdiction")} required>
                        <PgTextField
                            modelValue={calForm.value.jurisdiction}
                            onUpdate:modelValue={(v: string) => (calForm.value.jurisdiction = v.toUpperCase())}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Date")} required>
                        <PgTextField
                            type="date"
                            modelValue={calForm.value.calendarDate}
                            onUpdate:modelValue={(v: string) => (calForm.value.calendarDate = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Kind")} required>
                        <PgAutocomplete
                            modelValue={calForm.value.kind}
                            onUpdate:modelValue={(v: string | null) => (calForm.value.kind = v || "HOLIDAY")}
                            items={["HOLIDAY", "HALF_DAY", "WORKDAY_OVERRIDE"]}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Label")}>
                        <PgTextField
                            modelValue={calForm.value.label}
                            onUpdate:modelValue={(v: string) => (calForm.value.label = v)}
                            hideDetails
                        />
                    </FormField>
                </FormModal>
            </PgStack>
        );
    },
});
