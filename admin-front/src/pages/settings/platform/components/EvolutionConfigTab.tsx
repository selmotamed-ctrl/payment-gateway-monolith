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
    PgTextarea,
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
    timeOptionsWith,
    type DateTimeParts,
} from "./evolutionDateTime";

type ConfigDefinition = {
    key: string;
    schemaJson: Record<string, unknown>;
    scopes: string[];
    defaultJson: Record<string, unknown>;
    sensitivity: string;
    requiresApproval: string | null;
    reloadMode: string;
    ownerTeam: string;
    labelsJson: { en?: string; ar?: string };
    definitionVersion: number;
};

type ConfigValueRow = {
    id: string;
    key: string;
    scopeType: string;
    scopeId: string;
    version: number;
    valueJson: Record<string, unknown>;
    effectiveFrom: string;
    effectiveTo: string | null;
    updatedAt: string;
};

type ResolvedEntry = {
    value: Record<string, unknown>;
    sourceScope: string | null;
    sourceScopeId: string | null;
    version: number;
};

type SlaPolicyRow = {
    domain: string;
    severityOrPriority: string;
    hours: number;
    businessHours: boolean;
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

/** Schema-driven Configuration Registry v1 & Scoped Resolution viewer/editor (`E-F01`). */
export const EvolutionConfigTab = defineComponent({
    name: "EvolutionConfigTab",
    setup() {
        const { t, current: locale } = useLocale();
        const route = useRoute();
        const canWrite = computed(() => hasOneOfAuthorities(["settings:write", "settings.write"]));

        const definitions = ref<ConfigDefinition[]>([]);
        const values = ref<ConfigValueRow[]>([]);
        const resolved = ref<Record<string, ResolvedEntry>>({});
        const slaPolicies = ref<SlaPolicyRow[]>([]);
        const jurisdictions = ref<JurisdictionRow[]>([]);
        const regulatorProfiles = ref<RegulatorProfileRow[]>([]);
        const policyError = ref<string | null>(null);
        const loading = ref(true);
        const error = ref<string | null>(null);

        const filterScopeType = ref<string>("PLATFORM");
        const filterScopeId = ref<string>("");

        const editOpen = ref(false);
        const editingDef = ref<ConfigDefinition | null>(null);
        const editScopeType = ref("PLATFORM");
        const editScopeId = ref("");
        const editValueFields = ref<Record<string, unknown>>({});
        const editRawJson = ref("");
        const useRawJson = ref(false);
        const editEffectiveFrom = ref<DateTimeParts>({ date: "", time: "" });
        const editEffectiveTo = ref<DateTimeParts>({ date: "", time: "" });
        const proposeApproval = ref(false);
        const saving = ref(false);
        const formError = ref("");
        const scopeIdError = ref("");
        const rawJsonError = ref("");

        const historyOpen = ref(false);
        const historyKey = ref("");
        const historyRows = ref<ConfigValueRow[]>([]);
        const historyLoading = ref(false);
        const historyError = ref("");
        const rollbackLoading = ref(false);
        let deepLinkOpened = false;

        const loadPolicies = async () => {
            policyError.value = null;
            try {
                const resp = await api.get(urlsMap.policiesV1);
                const payload = resp.data?.data ?? resp.data ?? {};
                slaPolicies.value = payload.slaPolicies ?? [];
                jurisdictions.value = payload.jurisdictions ?? [];
                regulatorProfiles.value = payload.regulatorProfiles ?? [];
            } catch (e) {
                policyError.value = extractApiErrorMessage(e);
            }
        };

        const load = async () => {
            loading.value = true;
            error.value = null;
            try {
                const [defsResp, valsResp] = await Promise.all([
                    api.get(urlsMap.configDefinitions),
                    api.get(urlsMap.configValues, {
                        params: {
                            scopeType: filterScopeType.value,
                            scopeId: filterScopeType.value === "PLATFORM" ? "" : filterScopeId.value.trim(),
                        },
                    }),
                ]);
                const defsPayload = defsResp.data?.data ?? defsResp.data ?? {};
                const valsPayload = valsResp.data?.data ?? valsResp.data ?? {};
                definitions.value = defsPayload.definitions ?? [];
                values.value = valsPayload.values ?? [];
                resolved.value = valsPayload.resolved ?? {};
                await loadPolicies();
                const deepLink = typeof route.query.key === "string" ? route.query.key : "";
                if (!deepLinkOpened && deepLink && definitions.value.some((definition) => definition.key === deepLink)) {
                    deepLinkOpened = true;
                    void openHistory(deepLink);
                }
            } catch (e) {
                error.value = extractApiErrorMessage(e);
            } finally {
                loading.value = false;
            }
        };

        void load();

        const openEdit = (def: ConfigDefinition) => {
            editingDef.value = def;
            const current = resolved.value[def.key]?.value ?? def.defaultJson ?? {};
            editScopeType.value = def.scopes.includes(filterScopeType.value)
                ? filterScopeType.value
                : (def.scopes[0] ?? "PLATFORM");
            editScopeId.value = editScopeType.value === "PLATFORM" ? "" : filterScopeId.value;
            editValueFields.value = { ...current };
            editRawJson.value = JSON.stringify(current, null, 2);
            useRawJson.value = false;
            editEffectiveFrom.value = { date: "", time: "" };
            editEffectiveTo.value = { date: "", time: "" };
            proposeApproval.value = Boolean(def.requiresApproval);
            scopeIdError.value = "";
            rawJsonError.value = "";
            formError.value = "";
            editOpen.value = true;
        };

        const openHistory = async (key: string) => {
            historyKey.value = key;
            historyOpen.value = true;
            historyLoading.value = true;
            historyError.value = "";
            try {
                const resp = await api.get(urlsMap.configHistory, { params: { key } });
                const payload = resp.data?.data ?? resp.data ?? {};
                historyRows.value = payload.history ?? [];
            } catch (e) {
                const message = extractApiErrorMessage(e);
                historyError.value = message;
                showSnackBar({ type: "error", message });
                historyRows.value = [];
            } finally {
                historyLoading.value = false;
            }
        };

        const effectiveFromIso = computed(() => fromDateTimeParts(editEffectiveFrom.value));
        const effectiveToIso = computed(() => fromDateTimeParts(editEffectiveTo.value, "23:59"));
        const effectiveWindowError = computed(() =>
            isDateTimeWindowInvalid(effectiveFromIso.value, effectiveToIso.value)
                ? t("Effective range must end after it starts")
                : "",
        );

        const saveConfig = async () => {
            if (!editingDef.value || saving.value) return;
            scopeIdError.value = "";
            rawJsonError.value = "";
            formError.value = "";
            if (editScopeType.value !== "PLATFORM" && !editScopeId.value.trim()) {
                scopeIdError.value = t("Scope ID is required");
                return;
            }
            if (effectiveWindowError.value) {
                formError.value = effectiveWindowError.value;
                return;
            }
            let parsedValue: unknown;
            if (useRawJson.value) {
                try {
                    parsedValue = JSON.parse(editRawJson.value);
                } catch {
                    rawJsonError.value = t("Invalid JSON value");
                    return;
                }
            } else {
                parsedValue = editValueFields.value;
            }
            if (parsedValue === null || parsedValue === undefined) {
                formError.value = t("Value is required");
                return;
            }
            saving.value = true;
            try {
                const response = await api.put(urlsMap.configValues, {
                    key: editingDef.value.key,
                    scopeType: editScopeType.value,
                    scopeId: editScopeType.value === "PLATFORM" ? "" : editScopeId.value.trim(),
                    value: parsedValue,
                    ...(effectiveFromIso.value ? { effectiveFrom: effectiveFromIso.value } : {}),
                    ...(effectiveToIso.value ? { effectiveTo: effectiveToIso.value } : {}),
                    ...(proposeApproval.value ? { proposeApproval: true } : {}),
                });
                const payload = response.data?.data ?? response.data ?? {};
                if (payload.pendingApproval || response.status === 202) {
                    showSnackBar({
                        type: "primary",
                        message: `${t("Configuration override submitted for checker approval")}${payload.approvalRequestId ? ` · ${payload.approvalRequestId}` : ""}`,
                    });
                } else {
                    showSnackBar({ type: "success", message: t("Configuration updated") });
                }
                editOpen.value = false;
                await load();
            } catch (e) {
                formError.value = extractApiErrorMessage(e);
            } finally {
                saving.value = false;
            }
        };

        const rollbackTo = async (row: ConfigValueRow) => {
            rollbackLoading.value = true;
            try {
                await api.post(urlsMap.configRollback, {
                    key: row.key,
                    scopeType: row.scopeType,
                    scopeId: row.scopeId,
                    targetVersion: row.version,
                });
                showSnackBar({ type: "success", message: t("Rolled back configuration version") });
                await Promise.all([load(), openHistory(row.key)]);
            } catch (e) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
            } finally {
                rollbackLoading.value = false;
            }
        };

        const schemaProperties = computed<Array<[string, Record<string, unknown>]>>(() => {
            const props = (editingDef.value?.schemaJson as { properties?: Record<string, Record<string, unknown>> })?.properties;
            return props ? Object.entries(props) : [];
        });

        const headers = computed<TableHeader<ConfigDefinition>[]>(() => [
            {
                key: "key",
                label: "Key",
                value: (row) => row.key,
                Value: ({ row }) => (
                    <ThemedView style={{ gap: "4px" }}>
                        <ThemedText type="defaultSemiBold">
                            {locale.value === "ar" ? (row.labelsJson?.ar ?? row.labelsJson?.en ?? row.key) : (row.labelsJson?.en ?? row.key)}
                        </ThemedText>
                        <MonoRef value={row.key} />
                    </ThemedView>
                ),
            },
            {
                key: "resolved",
                label: "Effective value",
                value: (row) => JSON.stringify(resolved.value[row.key]?.value ?? row.defaultJson),
                Value: ({ row }) => {
                    const entry = resolved.value[row.key];
                    return (
                        <ThemedView style={{ gap: "4px" }}>
                            <ThemedText style={{ fontSize: "12px", fontFamily: "monospace", direction: "ltr" }}>
                                {JSON.stringify(entry?.value ?? row.defaultJson)}
                            </ThemedText>
                            <ThemedView style={{ flexDirection: "row", gap: "4px", flexWrap: "wrap" }}>
                                <MetaPill size="x-small" color={entry?.sourceScope ? "info" : "neutral"}>
                                    {entry?.sourceScope ? `${entry.sourceScope}${entry.sourceScopeId ? `:${entry.sourceScopeId}` : ""}` : t("Default")}
                                </MetaPill>
                                <MetaPill size="x-small" color="neutral">{`v${entry?.version ?? 0}`}</MetaPill>
                            </ThemedView>
                        </ThemedView>
                    );
                },
            },
            {
                key: "scopes",
                label: "Allowed scopes",
                value: (row) => row.scopes.join(", "),
                Value: ({ row }) => (
                    <ThemedView style={{ flexDirection: "row", gap: "4px", flexWrap: "wrap" }}>
                        {row.scopes.map((scope) => (
                            <MetaPill key={scope} size="x-small" color="neutral">{scope}</MetaPill>
                        ))}
                    </ThemedView>
                ),
            },
            {
                key: "reloadMode",
                label: "Reload mode",
                value: (row) => row.reloadMode,
                Value: ({ row }) => (
                    <StatusBadge
                        status={row.reloadMode.toUpperCase()}
                        label={row.reloadMode === "live" ? t("Live") : t("Restart")}
                        toneOverride={row.reloadMode === "live" ? "success" : "warning"}
                    />
                ),
            },
            {
                key: "approval",
                label: "Approval",
                value: (row) => row.requiresApproval ?? "",
                Value: ({ row }) =>
                    row.requiresApproval ? (
                        <MetaPill size="x-small" color="warning">{row.requiresApproval}</MetaPill>
                    ) : (
                        <ThemedText style={{ fontSize: "11px", opacity: 0.55 }}>—</ThemedText>
                    ),
            },
            {
                key: "actions",
                label: "Actions",
                Value: ({ row }) => (
                    <ThemedView style={{ flexDirection: "row", gap: "6px" }}>
                        <PgButton size="small" variant="text" prependIcon="mdi-history" onClick={() => void openHistory(row.key)}>
                            {t("History")}
                        </PgButton>
                        {canWrite.value && (
                            <PgButton size="small" variant="tonal" prependIcon="mdi-pencil-outline" onClick={() => openEdit(row)}>
                                {t("Edit")}
                            </PgButton>
                        )}
                    </ThemedView>
                ),
            },
        ]);

        const historyHeaders = computed<TableHeader<ConfigValueRow>[]>(() => [
            { key: "version", label: "Version", value: (row) => `v${row.version}` },
            { key: "scopeType", label: "Scope", value: (row) => `${row.scopeType}${row.scopeId ? `:${row.scopeId}` : ""}` },
            {
                key: "valueJson",
                label: "Value",
                value: (row) => JSON.stringify(row.valueJson),
                Value: ({ row }) => (
                    <ThemedText style={{ fontSize: "12px", fontFamily: "monospace", direction: "ltr" }}>
                        {JSON.stringify(row.valueJson)}
                    </ThemedText>
                ),
            },
            { key: "effectiveFrom", label: "Effective from", value: (row) => row.effectiveFrom },
            { key: "effectiveTo", label: "Effective to", value: (row) => row.effectiveTo ?? "—" },
            {
                key: "actions",
                label: "Actions",
                Value: ({ row }) =>
                    canWrite.value ? (
                        <PgButton
                            size="small"
                            variant="tonal"
                            prependIcon="mdi-restore"
                            loading={rollbackLoading.value}
                            onClick={() => void rollbackTo(row)}
                        >
                            {t("Rollback")}
                        </PgButton>
                    ) : null,
            },
        ]);

        const slaHeaders = computed<TableHeader<SlaPolicyRow>[]>(() => [
            { key: "domain", label: "Domain", value: (row) => row.domain },
            { key: "severityOrPriority", label: "Severity / Priority", value: (row) => row.severityOrPriority },
            { key: "hours", label: "Target (hours)", value: (row) => `${row.hours}h` },
            { key: "businessHours", label: "Business hours", value: (row) => (row.businessHours ? t("Yes") : t("No")) },
        ]);

        const jurisdictionHeaders = computed<TableHeader<JurisdictionRow>[]>(() => [
            { key: "code", label: "Code", Value: ({ row }) => <MonoRef value={row.code} /> },
            {
                key: "name",
                label: "Name",
                value: (row) => (locale.value === "ar" ? (row.nameJson?.ar ?? row.nameJson?.en ?? row.code) : (row.nameJson?.en ?? row.code)),
            },
            { key: "timezone", label: "Timezone", value: (row) => row.timezone },
            { key: "baseCurrency", label: "Currency", value: (row) => row.baseCurrency },
            { key: "regulatorCode", label: "Regulator", value: (row) => row.regulatorCode },
            {
                key: "active",
                label: "Active",
                Value: ({ row }) => (
                    <StatusBadge
                        status={row.active ? "ACTIVE" : "OFF"}
                        label={row.active ? t("Active") : t("Inactive")}
                        toneOverride={row.active ? "success" : "neutral"}
                    />
                ),
            },
        ]);

        const regulatorHeaders = computed<TableHeader<RegulatorProfileRow>[]>(() => [
            { key: "code", label: "Code", Value: ({ row }) => <MonoRef value={row.code} /> },
            {
                key: "name",
                label: "Name",
                value: (row) => (locale.value === "ar" ? (row.nameJson?.ar ?? row.nameJson?.en ?? row.code) : (row.nameJson?.en ?? row.code)),
            },
            { key: "status", label: "Status", Value: ({ row }) => <StatusBadge status={row.status} /> },
            {
                key: "reportTypes",
                label: "Report types",
                value: (row) => (Array.isArray(row.reportTypesJson) ? row.reportTypesJson.join(", ") : JSON.stringify(row.reportTypesJson ?? [])),
            },
        ]);

        return () => (
            <PgStack gap="lg">
                <PgAlert tone="info">
                    {t("Dynamic configuration definitions resolve across APPLICATION -> MERCHANT -> RAIL -> GATEWAY -> JURISDICTION -> PLATFORM.")}
                </PgAlert>

                <SurfaceCard title={t("Scope preview")}>
                    <ThemedView style={{ flexDirection: "row", gap: "12px", flexWrap: "wrap", alignItems: "flex-end" }}>
                        <FormField label={t("Scope")}>
                            <PgAutocomplete
                                modelValue={filterScopeType.value}
                                onUpdate:modelValue={(v: string | null) => (filterScopeType.value = v || "PLATFORM")}
                                items={["PLATFORM", "JURISDICTION", "GATEWAY", "RAIL", "MERCHANT", "APPLICATION"]}
                                density="compact"
                                hideDetails
                            />
                        </FormField>
                        {filterScopeType.value !== "PLATFORM" && (
                            <FormField label={t("Scope ID")} hint={filterScopeType.value === "JURISDICTION" ? jurisdictions.value.map((row) => row.code).join(", ") : ""}>
                                <PgTextField
                                    modelValue={filterScopeId.value}
                                    onUpdate:modelValue={(v: string) => (filterScopeId.value = v)}
                                    density="compact"
                                    hideDetails
                                />
                            </FormField>
                        )}
                        <PgButton variant="tonal" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>
                            {t("Resolve")}
                        </PgButton>
                    </ThemedView>
                </SurfaceCard>

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : (
                    <DataTable
                        title={t("Configuration registry")}
                        data={definitions.value}
                        headers={headers.value}
                        loading={loading.value}
                        showNumber={true}
                        xlsx={false}
                        noElevation={true}
                    />
                )}

                {policyError.value ? (
                    <PgAlert tone="warning">{policyError.value}</PgAlert>
                ) : (
                    <>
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
                    modelValue={editOpen.value}
                    onUpdate:modelValue={(v: boolean) => (editOpen.value = v)}
                    title={editingDef.value ? `${t("Edit")} · ${editingDef.value.key}` : t("Edit")}
                    size="md"
                    loading={saving.value}
                    errorMessage={formError.value}
                    submitLabel={t("Save")}
                    onSubmit={() => void saveConfig()}
                >
                    <SectionFields title={t("Target scope")}>
                        <FormField label={t("Scope")} required>
                            <PgAutocomplete
                                modelValue={editScopeType.value}
                                onUpdate:modelValue={(v: string | null) => (editScopeType.value = v || "PLATFORM")}
                                items={editingDef.value?.scopes ?? ["PLATFORM"]}
                                hideDetails
                            />
                        </FormField>
                        {editScopeType.value !== "PLATFORM" && (
                            <FormField label={t("Scope ID")} required error={scopeIdError.value}>
                                <PgTextField
                                    modelValue={editScopeId.value}
                                    onUpdate:modelValue={(v: string) => {
                                        editScopeId.value = v;
                                        if (v.trim()) scopeIdError.value = "";
                                    }}
                                    hideDetails
                                />
                            </FormField>
                        )}
                        <FormField
                            label={t("Effective from (optional)")}
                            hint={t("Defaults to immediately")}
                            error={effectiveWindowError.value}
                        >
                            <ThemedView style={{ flexDirection: "row", gap: "8px", alignItems: "flex-start" }}>
                                <PgDateInput
                                    modelValue={editEffectiveFrom.value.date}
                                    onUpdate:modelValue={(v: string | null) =>
                                        (editEffectiveFrom.value = { ...editEffectiveFrom.value, date: v ?? "" })
                                    }
                                    clearable
                                    density="compact"
                                    hideDetails
                                />
                                <PgAutocomplete
                                    modelValue={editEffectiveFrom.value.time}
                                    onUpdate:modelValue={(v: string | null) =>
                                        (editEffectiveFrom.value = { ...editEffectiveFrom.value, time: v ?? "" })
                                    }
                                    items={timeOptionsWith(editEffectiveFrom.value.time)}
                                    placeholder={t("Time (UTC)")}
                                    aria-label={t("Time (UTC)")}
                                    density="compact"
                                    hideDetails
                                    clearable
                                />
                            </ThemedView>
                        </FormField>
                        <FormField label={t("Effective to (optional)")} error={effectiveWindowError.value}>
                            <ThemedView style={{ flexDirection: "row", gap: "8px", alignItems: "flex-start" }}>
                                <PgDateInput
                                    modelValue={editEffectiveTo.value.date}
                                    onUpdate:modelValue={(v: string | null) =>
                                        (editEffectiveTo.value = { ...editEffectiveTo.value, date: v ?? "" })
                                    }
                                    clearable
                                    density="compact"
                                    hideDetails
                                />
                                <PgAutocomplete
                                    modelValue={editEffectiveTo.value.time}
                                    onUpdate:modelValue={(v: string | null) =>
                                        (editEffectiveTo.value = { ...editEffectiveTo.value, time: v ?? "" })
                                    }
                                    items={timeOptionsWith(editEffectiveTo.value.time)}
                                    placeholder={t("Time (UTC)")}
                                    aria-label={t("Time (UTC)")}
                                    density="compact"
                                    hideDetails
                                    clearable
                                />
                            </ThemedView>
                        </FormField>
                        <PgSwitch
                            label={t("Propose for checker approval")}
                            description={
                                editingDef.value?.requiresApproval
                                    ? t("This definition requires approval. The change is queued for a second person.")
                                    : t("Optional: queue the change for an independent checker instead of applying it now.")
                            }
                            modelValue={proposeApproval.value}
                            disabled={Boolean(editingDef.value?.requiresApproval)}
                            onUpdate:modelValue={(v: boolean | null) => (proposeApproval.value = !!v)}
                        />
                    </SectionFields>

                    <SectionFields title={t("Values")}>
                        {schemaProperties.value.length > 0 && !useRawJson.value ? (
                            schemaProperties.value.map(([propName, propSchema]) => {
                                const propType = String(propSchema.type ?? "string");
                                if (propType === "boolean") {
                                    return (
                                        <FormField key={propName} label={propName}>
                                            <PgSwitch
                                                modelValue={Boolean(editValueFields.value[propName])}
                                                onUpdate:modelValue={(v: boolean | null) =>
                                                    (editValueFields.value = { ...editValueFields.value, [propName]: !!v })
                                                }
                                                hideDetails
                                            />
                                        </FormField>
                                    );
                                }
                                if (propType === "integer" || propType === "number") {
                                    return (
                                        <FormField key={propName} label={propName}>
                                            <PgTextField
                                                type="number"
                                                modelValue={editValueFields.value[propName] === undefined || editValueFields.value[propName] === null ? "" : String(editValueFields.value[propName])}
                                                onUpdate:modelValue={(v: string) => {
                                                    const next = { ...editValueFields.value };
                                                    if (v.trim() === "") {
                                                        // An optional numeric field left empty stays absent — never 0.
                                                        delete next[propName];
                                                    } else {
                                                        const num = Number(v);
                                                        if (Number.isFinite(num)) next[propName] = num;
                                                    }
                                                    editValueFields.value = next;
                                                }}
                                                hideDetails
                                            />
                                        </FormField>
                                    );
                                }
                                return (
                                    <FormField key={propName} label={propName}>
                                        <PgTextField
                                            modelValue={String(editValueFields.value[propName] ?? "")}
                                            onUpdate:modelValue={(v: string) =>
                                                (editValueFields.value = { ...editValueFields.value, [propName]: v })
                                            }
                                            hideDetails
                                        />
                                    </FormField>
                                );
                            })
                        ) : (
                            <FormField label={t("JSON value")} required error={rawJsonError.value}>
                                <PgTextarea
                                    modelValue={editRawJson.value}
                                    onUpdate:modelValue={(v: string) => {
                                        editRawJson.value = v;
                                        rawJsonError.value = "";
                                    }}
                                    rows={6}
                                    hideDetails
                                />
                            </FormField>
                        )}
                        {schemaProperties.value.length > 0 && (
                            <PgSwitch
                                label={t("Edit raw JSON")}
                                modelValue={useRawJson.value}
                                onUpdate:modelValue={(v: boolean | null) => {
                                    useRawJson.value = !!v;
                                    rawJsonError.value = "";
                                    if (useRawJson.value) {
                                        editRawJson.value = JSON.stringify(editValueFields.value, null, 2);
                                    }
                                }}
                                hideDetails
                            />
                        )}
                    </SectionFields>
                </FormModal>

                <FormModal
                    modelValue={historyOpen.value}
                    onUpdate:modelValue={(v: boolean) => (historyOpen.value = v)}
                    title={`${t("History")} · ${historyKey.value}`}
                    size="lg"
                    errorMessage={historyError.value}
                    submitLabel={t("Close")}
                    onSubmit={() => (historyOpen.value = false)}
                >
                    <DataTable
                        title={historyKey.value}
                        data={historyRows.value}
                        headers={historyHeaders.value}
                        loading={historyLoading.value}
                        showNumber={true}
                        xlsx={false}
                        noElevation={true}
                    />
                </FormModal>
            </PgStack>
        );
    },
});
