import { computed, ref } from "vue";
import { useRoute } from "vue-router";
import { defineComponent } from "@/utils/dc";
import {
    FormField,
    FormModal,
    MetaPill,
    MonoRef,
    PgAlert,
    PgAutocomplete,
    PgButton,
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
    fromDateTimeParts,
    isDateTimeWindowInvalid,
    parseOptionalInteger,
    toDateTimeParts,
    timeOptionsWith,
    type DateTimeParts,
} from "./evolutionDateTime";

type FeatureFlagRow = {
    key: string;
    description: string;
    enabled: boolean;
    rules: {
        planes?: string[];
        allow_merchants?: string[];
        deny_merchants?: string[];
        rollout_percent?: number | null;
        /** The backend `FlagRules` struct uses snake_case and plural `starts_at` / `ends_at`. */
        starts_at?: string | null;
        ends_at?: string | null;
    };
    version: number;
    evaluation?: { enabled: boolean; reason: string };
};

type JurisdictionRow = {
    code: string;
    nameJson: { en?: string; ar?: string };
    timezone: string;
    businessWeekdays: number[];
    baseCurrency: string;
    regulatorCode: string;
    active: boolean;
};

type RegulatorProfileRow = {
    code: string;
    nameJson: { en?: string; ar?: string };
    status: string;
    reportTypesJson: unknown;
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
        const route = useRoute();
        const canWrite = computed(() => hasOneOfAuthorities(["settings:write", "settings.write"]));

        const loading = ref(true);
        const error = ref<string | null>(null);
        const flags = ref<FeatureFlagRow[]>([]);
        const retryPolicies = ref<RetryPolicyRow[]>([]);
        const slaPolicies = ref<Array<{ domain: string; severityOrPriority: string; hours: number; businessHours: boolean }>>([]);
        const jurisdictions = ref<JurisdictionRow[]>([]);
        const regulatorProfiles = ref<RegulatorProfileRow[]>([]);
        const calendar = ref<CalendarRow[]>([]);
        const previewMerchantId = ref("");

        const flagOpen = ref(false);
        const editingFlag = ref<FeatureFlagRow | null>(null);
        const flagForm = ref({
            description: "",
            enabled: false,
            rolloutPercent: "",
            allowMerchants: "",
            denyMerchants: "",
            planes: "",
            startsAt: { date: "", time: "" } as DateTimeParts,
            endsAt: { date: "", time: "" } as DateTimeParts,
        });
        const flagSaving = ref(false);
        const flagError = ref("");
        const flagFieldErrors = ref<{ rollout: string; window: string }>({ rollout: "", window: "" });

        const retryOpen = ref(false);
        const editingRetry = ref<RetryPolicyRow | null>(null);
        const retryForm = ref({ delaysCsv: "", jitterPct: "10", maxAttempts: "4" });
        const retrySaving = ref(false);
        const retryError = ref("");
        const retryFieldErrors = ref<{ delays: string; jitter: string; maxAttempts: string }>({
            delays: "",
            jitter: "",
            maxAttempts: "",
        });

        const calOpen = ref(false);
        const calForm = ref({ jurisdiction: "LY", calendarDate: new Date().toISOString().slice(0, 10), kind: "HOLIDAY", label: "" });
        const calSaving = ref(false);
        const calError = ref("");
        const calFieldErrors = ref<{ jurisdiction: string; date: string }>({ jurisdiction: "", date: "" });

        let deepLinkOpened = false;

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
                jurisdictions.value = pPayload.jurisdictions ?? [];
                regulatorProfiles.value = pPayload.regulatorProfiles ?? [];
                calendar.value = pPayload.businessCalendar ?? [];
                const deepLink = typeof route.query.flag === "string" ? route.query.flag : "";
                if (!deepLinkOpened && deepLink) {
                    const match = flags.value.find((flag) => flag.key === deepLink);
                    if (match) {
                        deepLinkOpened = true;
                        openFlagEdit(match);
                    }
                }
            } catch (e) {
                error.value = extractApiErrorMessage(e);
            } finally {
                loading.value = false;
            }
        };

        void load();

        const openFlagEdit = (row: FeatureFlagRow) => {
            editingFlag.value = row;
            flagError.value = "";
            flagFieldErrors.value = { rollout: "", window: "" };
            flagForm.value = {
                description: row.description,
                enabled: row.enabled,
                rolloutPercent: row.rules?.rollout_percent != null ? String(row.rules.rollout_percent) : "",
                allowMerchants: (row.rules?.allow_merchants ?? []).join(", "),
                denyMerchants: (row.rules?.deny_merchants ?? []).join(", "),
                planes: (row.rules?.planes ?? []).join(", "),
                startsAt: toDateTimeParts(row.rules?.starts_at ?? null),
                endsAt: toDateTimeParts(row.rules?.ends_at ?? null),
            };
            flagOpen.value = true;
        };

        const saveFlag = async () => {
            if (!editingFlag.value || flagSaving.value) return;
            flagError.value = "";
            flagFieldErrors.value = { rollout: "", window: "" };
            const rollout = parseOptionalInteger(flagForm.value.rolloutPercent, 0, 100);
            if (rollout.error === "NOT_AN_INTEGER") {
                flagFieldErrors.value = { ...flagFieldErrors.value, rollout: t("Rollout % must be a whole number between 0 and 100") };
                return;
            }
            if (rollout.error === "OUT_OF_RANGE") {
                flagFieldErrors.value = { ...flagFieldErrors.value, rollout: t("Rollout % must be between 0 and 100") };
                return;
            }
            const startsAt = fromDateTimeParts(flagForm.value.startsAt);
            const endsAt = fromDateTimeParts(flagForm.value.endsAt, "23:59");
            if (isDateTimeWindowInvalid(startsAt, endsAt)) {
                flagFieldErrors.value = { ...flagFieldErrors.value, window: t("End time must be after the start time") };
                return;
            }
            flagSaving.value = true;
            try {
                const splitList = (s: string) => s.split(",").map((x) => x.trim()).filter(Boolean);
                await api.put(urlsMap.featureFlagDetail(editingFlag.value.key), {
                    description: flagForm.value.description,
                    enabled: flagForm.value.enabled,
                    // `FlagRules` is snake_case on the backend (`rollout_percent`,
                    // `allow_merchants`, `deny_merchants`, `starts_at`, `ends_at`, `planes`).
                    rules: {
                        planes: splitList(flagForm.value.planes),
                        allow_merchants: splitList(flagForm.value.allowMerchants),
                        deny_merchants: splitList(flagForm.value.denyMerchants),
                        ...(rollout.value !== null ? { rollout_percent: rollout.value } : {}),
                        starts_at: startsAt,
                        ends_at: endsAt,
                    },
                });
                showSnackBar({ type: "success", message: t("Feature flag updated") });
                flagOpen.value = false;
                await load();
            } catch (e) {
                flagError.value = extractApiErrorMessage(e);
            } finally {
                flagSaving.value = false;
            }
        };

        const openRetryEdit = (row: RetryPolicyRow) => {
            editingRetry.value = row;
            retryError.value = "";
            retryFieldErrors.value = { delays: "", jitter: "", maxAttempts: "" };
            retryForm.value = {
                delaysCsv: row.delaysMs.join(", "),
                jitterPct: String(row.jitterPct),
                maxAttempts: String(row.maxAttempts),
            };
            retryOpen.value = true;
        };

        const saveRetry = async () => {
            if (!editingRetry.value || retrySaving.value) return;
            retryError.value = "";
            retryFieldErrors.value = { delays: "", jitter: "", maxAttempts: "" };
            const delaysMs = retryForm.value.delaysCsv
                .split(",")
                .map((s) => s.trim())
                .filter(Boolean)
                .map((s) => Number(s));
            if (delaysMs.length === 0 || delaysMs.some((n) => !Number.isFinite(n) || n <= 0)) {
                retryFieldErrors.value = { ...retryFieldErrors.value, delays: t("Enter positive backoff delays in milliseconds") };
                return;
            }
            const jitter = parseOptionalInteger(retryForm.value.jitterPct, 0, 100);
            if (jitter.error || jitter.value === null) {
                retryFieldErrors.value = { ...retryFieldErrors.value, jitter: t("Jitter % must be between 0 and 100") };
                return;
            }
            const maxAttempts = parseOptionalInteger(retryForm.value.maxAttempts, 1, 20);
            if (maxAttempts.error || maxAttempts.value === null) {
                retryFieldErrors.value = { ...retryFieldErrors.value, maxAttempts: t("Max attempts must be between 1 and 20") };
                return;
            }
            retrySaving.value = true;
            try {
                await api.put(urlsMap.policiesRetry(editingRetry.value.name), {
                    delaysMs,
                    jitterPct: jitter.value,
                    maxAttempts: maxAttempts.value,
                });
                showSnackBar({ type: "success", message: t("Retry policy updated") });
                retryOpen.value = false;
                await load();
            } catch (e) {
                retryError.value = extractApiErrorMessage(e);
            } finally {
                retrySaving.value = false;
            }
        };

        const saveCalendar = async () => {
            if (calSaving.value) return;
            calError.value = "";
            calFieldErrors.value = { jurisdiction: "", date: "" };
            const jurisdiction = calForm.value.jurisdiction.trim().toUpperCase();
            if (!/^[A-Z]{2}$/.test(jurisdiction)) {
                calFieldErrors.value = { ...calFieldErrors.value, jurisdiction: t("Enter a two-letter jurisdiction code") };
                return;
            }
            if (!/^\d{4}-\d{2}-\d{2}$/.test(calForm.value.calendarDate.trim())) {
                calFieldErrors.value = { ...calFieldErrors.value, date: t("Date is required.") };
                return;
            }
            calSaving.value = true;
            try {
                await api.post(urlsMap.policiesCalendar, {
                    jurisdiction,
                    calendarDate: calForm.value.calendarDate.trim(),
                    kind: calForm.value.kind,
                    label: calForm.value.label || calForm.value.kind,
                });
                showSnackBar({ type: "success", message: t("Calendar entry saved") });
                calOpen.value = false;
                await load();
            } catch (e) {
                calError.value = extractApiErrorMessage(e);
            } finally {
                calSaving.value = false;
            }
        };

        const ruleSummary = (row: FeatureFlagRow): string => {
            const parts: string[] = [];
            const allow = row.rules?.allow_merchants ?? [];
            const deny = row.rules?.deny_merchants ?? [];
            const planes = row.rules?.planes ?? [];
            if (row.rules?.rollout_percent != null) parts.push(`${row.rules.rollout_percent}%`);
            if (allow.length) parts.push(`${t("Allow")}: ${allow.length}`);
            if (deny.length) parts.push(`${t("Deny")}: ${deny.length}`);
            if (row.rules?.starts_at) {
                const start = toDateTimeParts(row.rules.starts_at);
                if (start.date) parts.push(`${t("Start")}: ${start.date} ${start.time}Z`);
            }
            if (row.rules?.ends_at) {
                const end = toDateTimeParts(row.rules.ends_at);
                if (end.date) parts.push(`${t("End")}: ${end.date} ${end.time}Z`);
            }
            if (planes.length) parts.push(planes.join(", "));
            return parts.join(" · ");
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
                    <ThemedView style={{ gap: "3px" }}>
                        <MetaPill size="x-small" color={row.evaluation?.enabled ? "info" : "neutral"}>
                            {`${row.evaluation?.enabled ? "ON" : "OFF"} (${row.evaluation?.reason ?? "default"})`}
                        </MetaPill>
                        <ThemedText style={{ fontSize: "10px", opacity: 0.6 }}>{ruleSummary(row) || t("Default")}</ThemedText>
                    </ThemedView>
                ),
            },
            { key: "version", label: "Version", value: (row) => `v${row.version}` },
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

        const slaHeaders = computed<TableHeader<{ domain: string; severityOrPriority: string; hours: number; businessHours: boolean }>[]>(() => [
            { key: "domain", label: "Domain", value: (row) => row.domain },
            { key: "severityOrPriority", label: "Severity / Priority", value: (row) => row.severityOrPriority },
            { key: "hours", label: "Target (hours)", value: (row) => `${row.hours}h` },
            { key: "businessHours", label: "Business hours", value: (row) => (row.businessHours ? t("Yes") : t("No")) },
        ]);

        const jurisdictionHeaders = computed<TableHeader<JurisdictionRow>[]>(() => [
            { key: "code", label: "Code", Value: ({ row }) => <MonoRef value={row.code} /> },
            { key: "name", label: "Name", value: (row) => (locale.value === "ar" ? (row.nameJson?.ar ?? row.nameJson?.en ?? row.code) : (row.nameJson?.en ?? row.code)) },
            { key: "timezone", label: "Timezone", value: (row) => row.timezone },
            { key: "baseCurrency", label: "Currency", value: (row) => row.baseCurrency },
            { key: "regulatorCode", label: "Regulator", value: (row) => row.regulatorCode },
            {
                key: "active",
                label: "Active",
                Value: ({ row }) => <StatusBadge status={row.active ? "ACTIVE" : "OFF"} label={row.active ? t("Active") : t("Inactive")} toneOverride={row.active ? "success" : "neutral"} />,
            },
        ]);

        const regulatorHeaders = computed<TableHeader<RegulatorProfileRow>[]>(() => [
            { key: "code", label: "Code", Value: ({ row }) => <MonoRef value={row.code} /> },
            { key: "name", label: "Name", value: (row) => (locale.value === "ar" ? (row.nameJson?.ar ?? row.nameJson?.en ?? row.code) : (row.nameJson?.en ?? row.code)) },
            { key: "status", label: "Status", Value: ({ row }) => <StatusBadge status={row.status} /> },
            { key: "reportTypes", label: "Report types", value: (row) => Array.isArray(row.reportTypesJson) ? row.reportTypesJson.join(", ") : JSON.stringify(row.reportTypesJson ?? []) },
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
                                        <PgButton size="small" color="primary" prependIcon="mdi-plus" onClick={() => { calError.value = ""; calFieldErrors.value = { jurisdiction: "", date: "" }; calOpen.value = true; }}>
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
                        <DataTable
                            title={t("SLA policies")}
                            data={slaPolicies.value}
                            headers={slaHeaders.value}
                            loading={loading.value}
                            showNumber={true}
                            xlsx={false}
                            noElevation={true}
                        />
                        <DataTable
                            title={t("Jurisdictions")}
                            data={jurisdictions.value}
                            headers={jurisdictionHeaders.value}
                            loading={loading.value}
                            showNumber={true}
                            xlsx={false}
                            noElevation={true}
                        />
                        <DataTable
                            title={t("Regulator profiles")}
                            data={regulatorProfiles.value}
                            headers={regulatorHeaders.value}
                            loading={loading.value}
                            showNumber={true}
                            xlsx={false}
                            noElevation={true}
                        />
                    </>
                )}

                <FormModal
                    modelValue={flagOpen.value}
                    onUpdate:modelValue={(v: boolean) => (flagOpen.value = v)}
                    title={editingFlag.value ? editingFlag.value.key : t("Feature flag")}
                    size="md"
                    loading={flagSaving.value}
                    errorMessage={flagError.value}
                    submitLabel={t("Save")}
                    onSubmit={() => void saveFlag()}
                >
                    {editingFlag.value && (
                        <PgAlert tone={editingFlag.value.evaluation?.enabled ? "info" : "warning"}>
                            {`${t("Current evaluation")}: ${editingFlag.value.evaluation?.enabled ? t("On") : t("Off")} · ${t("Evaluation reason")}: ${editingFlag.value.evaluation?.reason ?? "default"} · v${editingFlag.value.version}`}
                        </PgAlert>
                    )}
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
                        <FormField label={t("Rollout % (0-100)")} error={flagFieldErrors.value.rollout}>
                            <PgTextField
                                type="number"
                                modelValue={flagForm.value.rolloutPercent}
                                onUpdate:modelValue={(v: string) => {
                                    flagForm.value.rolloutPercent = v;
                                    if (flagFieldErrors.value.rollout) flagFieldErrors.value = { ...flagFieldErrors.value, rollout: "" };
                                }}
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
                        <FormField label={t("Starts at (UTC, optional)")} error={flagFieldErrors.value.window}>
                            <ThemedView style={{ flexDirection: "row", gap: "8px", alignItems: "flex-start" }}>
                                <PgDateInput
                                    modelValue={flagForm.value.startsAt.date}
                                    onUpdate:modelValue={(v: string | null) =>
                                        (flagForm.value.startsAt = { ...flagForm.value.startsAt, date: v ?? "" })
                                    }
                                    clearable
                                    density="compact"
                                    hideDetails
                                />
                                <PgAutocomplete
                                    modelValue={flagForm.value.startsAt.time}
                                    onUpdate:modelValue={(v: string | null) =>
                                        (flagForm.value.startsAt = { ...flagForm.value.startsAt, time: v ?? "" })
                                    }
                                    items={timeOptionsWith(flagForm.value.startsAt.time)}
                                    placeholder={t("Time (UTC)")}
                                    aria-label={t("Time (UTC)")}
                                    density="compact"
                                    hideDetails
                                    clearable
                                />
                            </ThemedView>
                        </FormField>
                        <FormField label={t("Ends at (UTC, optional)")} error={flagFieldErrors.value.window}>
                            <ThemedView style={{ flexDirection: "row", gap: "8px", alignItems: "flex-start" }}>
                                <PgDateInput
                                    modelValue={flagForm.value.endsAt.date}
                                    onUpdate:modelValue={(v: string | null) =>
                                        (flagForm.value.endsAt = { ...flagForm.value.endsAt, date: v ?? "" })
                                    }
                                    clearable
                                    density="compact"
                                    hideDetails
                                />
                                <PgAutocomplete
                                    modelValue={flagForm.value.endsAt.time}
                                    onUpdate:modelValue={(v: string | null) =>
                                        (flagForm.value.endsAt = { ...flagForm.value.endsAt, time: v ?? "" })
                                    }
                                    items={timeOptionsWith(flagForm.value.endsAt.time)}
                                    placeholder={t("Time (UTC)")}
                                    aria-label={t("Time (UTC)")}
                                    density="compact"
                                    hideDetails
                                    clearable
                                />
                            </ThemedView>
                        </FormField>
                    </SectionFields>
                </FormModal>

                <FormModal
                    modelValue={retryOpen.value}
                    onUpdate:modelValue={(v: boolean) => (retryOpen.value = v)}
                    title={editingRetry.value ? `${t("Retry policy")} · ${editingRetry.value.name}` : t("Retry policy")}
                    size="sm"
                    loading={retrySaving.value}
                    errorMessage={retryError.value}
                    submitLabel={t("Save")}
                    onSubmit={() => void saveRetry()}
                >
                    <FormField label={t("Delays in ms (comma separated)")} required error={retryFieldErrors.value.delays}>
                        <PgTextField
                            modelValue={retryForm.value.delaysCsv}
                            onUpdate:modelValue={(v: string) => {
                                retryForm.value.delaysCsv = v;
                                if (retryFieldErrors.value.delays) retryFieldErrors.value = { ...retryFieldErrors.value, delays: "" };
                            }}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Jitter %")} error={retryFieldErrors.value.jitter}>
                        <PgTextField
                            type="number"
                            modelValue={retryForm.value.jitterPct}
                            onUpdate:modelValue={(v: string) => {
                                retryForm.value.jitterPct = v;
                                if (retryFieldErrors.value.jitter) retryFieldErrors.value = { ...retryFieldErrors.value, jitter: "" };
                            }}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Max attempts")} error={retryFieldErrors.value.maxAttempts}>
                        <PgTextField
                            type="number"
                            modelValue={retryForm.value.maxAttempts}
                            onUpdate:modelValue={(v: string) => {
                                retryForm.value.maxAttempts = v;
                                if (retryFieldErrors.value.maxAttempts) retryFieldErrors.value = { ...retryFieldErrors.value, maxAttempts: "" };
                            }}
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
                    errorMessage={calError.value}
                    submitLabel={t("Save")}
                    onSubmit={() => void saveCalendar()}
                >
                    <FormField label={t("Jurisdiction")} required error={calFieldErrors.value.jurisdiction}>
                        <PgTextField
                            modelValue={calForm.value.jurisdiction}
                            onUpdate:modelValue={(v: string) => {
                                calForm.value.jurisdiction = v.toUpperCase();
                                if (calFieldErrors.value.jurisdiction) calFieldErrors.value = { ...calFieldErrors.value, jurisdiction: "" };
                            }}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Date")} required error={calFieldErrors.value.date}>
                        <PgDateInput
                            modelValue={calForm.value.calendarDate}
                            onUpdate:modelValue={(v: string | null) => {
                                calForm.value.calendarDate = v ?? "";
                                if (calFieldErrors.value.date) calFieldErrors.value = { ...calFieldErrors.value, date: "" };
                            }}
                            clearable={false}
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
