import { dc } from "@/utils/dc";
import { computed, onMounted, ref, watch } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { useTheme } from "@/utils/vuetify-compat";
import { useRoute, useRouter } from "vue-router";
import { areChecklistsVisible } from "@/constants/env";
import {PgAlert, PgButton, PgAutocomplete, PgTextField, PgStack, PgProviderBadge} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {ThemedText} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import { sandboxMode } from "@/state/sandbox";
import { effectiveProviderClassOptions, loadProviderPolicy, providerPolicyOptions } from "@/state/providerPolicy";
import {
    buildRouteCreatePayload,
    buildRoutePatchPayload,
    defaultProviderClassForPlane,
    formatProviderClassValue,
    parseProviderClassValue,
    portalPlane,
    providerValidationMessageKey,
    routeEnvironmentFromRecord,
    routeEnvironmentForPlane,
    routeEnvironmentPlane,
    routeProviderIdentity,
    validateRouteProviderSelection,
} from "@/utils/providerIdentity";
import {MonoRef} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import type { MetricItem } from "@pg/ui";
import {ApiTable} from "@pg/ui";
import {TableRowActions} from "@pg/ui";
import {TableFilters} from "@pg/ui";
import {buildFilterQuery, type FilterValues} from "@pg/ui";
import { tableRegistry } from "@/tables/tableRegistry";
import type { TableHeader } from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { useOpenQuery } from "@/composables/useOpenQuery";
import { xlsxUIPipeline } from "@/utils/xlsx";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { useSafeguard } from "@/components/guide/useSafeguard";

import {FormModal} from "@pg/ui";
import {FormField} from "@pg/ui";
import {FormChecklist} from "@pg/ui";
import {SummaryExportCard} from "@pg/ui";
import {MetaPill} from "@pg/ui";
import {SectionFields} from "@pg/ui";
import { CostModelBuilder } from "@/components/builders/CostModelBuilder";
import { MismatchPolicyBuilder, RouteScopeBuilder } from "@/components/builders/RouteScopeBuilder";
import { MaintenanceWindowsBuilder } from "@/components/builders/MaintenanceWindowsBuilder";
import { KeyValueSummary } from "@/components/builders/KeyValueSummary";
import {
    formatCostModel,
    isScopeEmpty,
    parseCostModel,
    parseMaintenanceWindows,
    parseMismatchPolicy,
    parseRouteScope,
    serializeCostModel,
    serializeMaintenanceWindows,
    serializeMismatchPolicy,
    serializeRouteScope,
    validateCostModel,
    validateMaintenanceWindows,
    validateMismatchPolicy,
    validateRouteScope,
    type CostModelState,
    type MaintenanceWindowRow,
    type MismatchPolicyState,
    type RouteScopeState,
} from "@/components/builders/model";
import { toCapView, type RouteCapRow, type RouteCapView } from "@/pages/finance/liquidity/routeCaps";
import RouteHealthDrawer from "./components/RouteHealthDrawer";
const EXPORT_CHECKS = [
    { key: "ROUTE_SCOPE_VERIFIED", label: "Route scope verified" },
    { key: "ROUTE_HEALTH_REVIEWED", label: "Route health and circuit-breaker posture reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

const SUMMARY_EXPORT_CHECKS = [
    { key: "ROUTE_SCOPE_VERIFIED", label: "Route portfolio scope verified" },
    { key: "STATUS_HEALTH_REVIEWED", label: "Status and health reviewed" },
    { key: "PAIR_SCOPE_REVIEWED", label: "Rail/gateway pair scope reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

const ROUTE_EDIT_CHECKS = [
    { key: "PRIORITY_WEIGHT_REVIEWED", label: "Priority and weight reviewed" },
    { key: "LIMITS_CAP_VERIFIED", label: "Amount limits and daily cap verified" },
    { key: "SCOPE_COST_REVIEWED", label: "Scope and cost model reviewed" },
    { key: "ROUTING_IMPACT_REVIEWED", label: "Routing impact reviewed" },
] as const;

type GatewayRoute = {
    id: string;
    railCode: string;
    railName?: string;
    gatewayCode: string;
    gatewayName?: string;
    credentialPolicy: string;
    priority: number;
    weight: number;
    costModel: unknown;
    minAmount: string;
    maxAmount: string;
    dailyCapAmount: string;
    limitCurrency?: string | null;
    status: string;
    healthState: string;
    effectiveHealthState?: string | null;
    gatewayStatus?: string | null;
    blockedByGateway?: boolean;
    blockedReason?: string | null;
    healthComputedState?: string | null;
    healthOverrideState?: string | null;
    healthOverrideReason?: string | null;
    healthOverrideExpiresAt?: string | null;
    scope: unknown;
    mismatchPolicy?: unknown;
    maintenanceWindows?: unknown;
    environment?: string | null;
    providerSource?: string | null;
    providerEnvironment?: string | null;
    executionPlane?: string | null;
    providerIdentity?: Record<string, unknown> | null;
    gatewayProviderSource?: string | null;
    gatewayProviderEnvironment?: string | null;
    gateway?: Record<string, unknown> | null;
};

type RouteSummary = {
    total: number;
    byStatus: Record<string, number>;
    byHealth: Record<string, number>;
    railGatewayPairs: number;
    active: number;
    paused: number;
    draining: number;
    openBreaker: number;
};

const RoutesPage = dc(() => {
    const { t } = useLocale();
    const theme = useTheme();
    const currentRoute = useRoute();
    const router = useRouter();
    const showChecklists = areChecklistsVisible();
    const toneColor = (tone: "error" | "warning"): string =>
        (theme.current.value.colors as Record<string, string>)[tone] ?? "";
    const summary = ref<RouteSummary | null>(null);
    const routes = ref<GatewayRoute[]>([]);
    const search = ref<string | null>(null);
    const initialGatewayId = typeof currentRoute.query.gatewayId === "string" ? currentRoute.query.gatewayId : "";
    const filters = ref<FilterValues>(initialGatewayId ? { gatewayId: initialGatewayId } : {});
    const pageSize = ref(20);
    const exportLoading = ref(false);
    const exportOpen = ref(false);
    const exportChecklist = ref<Record<string, boolean>>({});
    const exportChecklistComplete = computed(() => !showChecklists || EXPORT_CHECKS.every((check) => exportChecklist.value[check.key] === true));
    const summaryExportLoading = ref(false);
    const summaryExportChecklist = ref<Record<string, boolean>>({});
    const refreshHook = ref<{
        reset: () => void;
        refresh: (props: { queryParams?: Record<string, unknown>; nextSkip?: number }) => Promise<void>;
        refreshAsIs: () => void;
    } | null>(null);
    let filterTimer: ReturnType<typeof setTimeout> | undefined;

    const dialogOpen = ref(false);
    const healthOpen = ref(false);
    const healthRoute = ref<GatewayRoute | null>(null);
    const routeEditChecklist = ref<Record<string, boolean>>({});
    const editingRoute = ref<GatewayRoute | null>(null);
    const actionLoading = ref(false);
    const routeEditForm = ref({
        priority: 0,
        weight: 100,
        minAmount: "",
        maxAmount: "",
        dailyCapAmount: "",
        status: "ACTIVE",
        environment: "",
        providerSource: "",
        providerEnvironment: "",
    });
    const costState = ref<CostModelState>(parseCostModel({}));
    const scopeState = ref<RouteScopeState>(parseRouteScope({}));
    const mismatchState = ref<MismatchPolicyState>(parseMismatchPolicy({}));
    const windowRows = ref<MaintenanceWindowRow[]>([]);
    const routeCaps = ref<Record<string, RouteCapView>>({});
    const createOpen = ref(false);
    const creating = ref(false);
    const createError = ref<string | null>(null);
    const portalPlaneValue = computed(() => portalPlane(sandboxMode.value) as "SANDBOX" | "LIVE");
    const portalRouteEnvironment = computed(() => routeEnvironmentForPlane(portalPlaneValue.value));
    const routeForm = ref({
        railId: "",
        gatewayId: "",
        priority: 100,
        limitAmount: "",
        environment: portalRouteEnvironment.value,
        providerSource: "",
        providerEnvironment: "",
    });
    const railOptions = ref<{ title: string; value: string }[]>([]);
    const gatewayOptions = ref<Array<{ title: string; value: string; providerSource?: string | null; providerEnvironment?: string | null }>>([]);
    onMounted(() => {
        void loadProviderPolicy();
    });
    const providerClassItems = computed(() =>
        effectiveProviderClassOptions(portalPlaneValue.value).map((entry) => ({
            title: `${t(entry.sourceLabelKey)} · ${t(entry.environmentLabelKey)}`,
            value: `${entry.source}|${entry.environment}`,
        })),
    );
    const editProviderClassItems = computed(() => {
        const source = routeEditForm.value.providerSource || "";
        const environment = routeEditForm.value.providerEnvironment || "";
        if (source && environment) {
            return [{ title: `${t("Provider class")}: ${source} · ${environment}`, value: `${source}|${environment}` }];
        }
        return effectiveProviderClassOptions(portalPlaneValue.value).map((entry) => ({
            title: `${t(entry.sourceLabelKey)} · ${t(entry.environmentLabelKey)}`,
            value: `${entry.source}|${entry.environment}`,
        }));
    });
    const selectedGatewayOption = computed(() => gatewayOptions.value.find((entry) => entry.value === routeForm.value.gatewayId) ?? null);
    const createProviderErrors = computed(() =>
        validateRouteProviderSelection(
            {
                environment: routeForm.value.environment,
                providerSource: routeForm.value.providerSource,
                providerEnvironment: routeForm.value.providerEnvironment,
                gatewayProviderSource: selectedGatewayOption.value?.providerSource ?? "",
                gatewayProviderEnvironment: selectedGatewayOption.value?.providerEnvironment ?? "",
            },
            portalPlaneValue.value,
            providerPolicyOptions.value,
        ),
    );

    const filterDefinitions = computed(() => tableRegistry.GatewayRoutes?.filters ?? []);

    const openHealthFromQuery = () => {
        const requested = typeof currentRoute.query.health === "string" ? currentRoute.query.health : "";
        if (!requested) return;
        const row = routes.value.find((entry) => entry.id === requested);
        if (!row) return;
        healthRoute.value = row;
        healthOpen.value = true;
        const query = { ...currentRoute.query };
        delete query.health;
        void router.replace({ query });
    };
    watch(() => currentRoute.query.health, openHealthFromQuery, { immediate: true });
    watch(routes, openHealthFromQuery);

    const loadSummary = async () => {
        try {
            const response = await api.get(urlsMap.routesSummary);
            const payload = response.data?.data ?? response.data ?? {};
            summary.value = (payload.summary ?? payload) as RouteSummary;
        } catch {
            summary.value = null;
        }
    };

    const copyRouteSummary = async (row: GatewayRoute) => {
        const summary = {
            id: row.id,
            railCode: row.railCode,
            gatewayCode: row.gatewayCode,
            credentialPolicy: row.credentialPolicy,
            environment: routeEnvironmentFromRecord(row as unknown as Record<string, unknown>) || null,
            providerSource: row.providerSource ?? null,
            providerEnvironment: row.providerEnvironment ?? null,
            executionPlane: row.executionPlane ?? null,
            priority: row.priority,
            weight: row.weight,
            minAmount: row.minAmount,
            maxAmount: row.maxAmount,
            dailyCapAmount: row.dailyCapAmount,
            status: row.status,
            healthState: row.healthState,
            computedHealth: row.healthComputedState ?? null,
            overrideHealth: row.healthOverrideState ?? null,
            overrideExpiresAt: row.healthOverrideExpiresAt ?? null,
            maintenanceWindows: row.maintenanceWindows ?? null,
        };
        try {
            await navigator.clipboard.writeText(JSON.stringify(summary, null, 2));
            showSnackBar({ type: "success", message: t("Route summary copied") });
        } catch {
            showSnackBar({ type: "error", message: t("Could not copy to the clipboard") });
        }
    };

    const exportExcel = async () => {
        if (exportLoading.value) return;
        if (!exportChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all export checklist items before exporting") });
            return;
        }
        exportLoading.value = true;
        try {
            const response = await api.get(urlsMap.routesExport, {
                params: {
                    ...(search.value ? { search: search.value } : {}),
                    ...buildFilterQuery(filterDefinitions.value, filters.value),
                    checklist: EXPORT_CHECKS.filter((check) => exportChecklist.value[check.key]).map((check) => check.key).join(","),
                },
            });
            const payload = response.data?.data ?? response.data ?? {};
            const rowsData = (payload.routes ?? []) as GatewayRoute[];
            if (rowsData.length === 0) {
                showSnackBar({ type: "warning", message: t("No routes match the current filters.") });
                return;
            }
            const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
            const columns = ["id", "railCode", "railName", "gatewayCode", "gatewayName", "credentialPolicy", "environment", "providerSource", "providerEnvironment", "priority", "weight", "minAmount", "maxAmount", "dailyCapAmount", "status", "healthState"];
            const lines = [
                columns.map(escape).join(","),
                ...rowsData.map((row) =>
                    [
                        row.id,
                        row.railCode,
                        row.railName ?? "",
                        row.gatewayCode,
                        row.gatewayName ?? "",
                        row.credentialPolicy,
                        routeEnvironmentFromRecord(row as unknown as Record<string, unknown>),
                        row.providerSource ?? "",
                        row.providerEnvironment ?? "",
                        row.priority,
                        row.weight,
                        row.minAmount,
                        row.maxAmount,
                        row.dailyCapAmount,
                        row.status,
                        row.healthState,
                    ]
                        .map(escape)
                        .join(","),
                ),
            ];
            await xlsxUIPipeline.downloadXlsxFromCsvLines({
                title: `routes-${new Date().toISOString().slice(0, 10)}.xlsx`,
                lines,
            });
            exportOpen.value = false;
            exportChecklist.value = {};
            showSnackBar({
                type: payload.truncated ? "warning" : "success",
                message: payload.truncated
                    ? `${t("Exported")} ${rowsData.length} / ${payload.total}`
                    : `${t("Exported")} ${rowsData.length}`,
            });
        } catch (error) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(error) });
        } finally {
            exportLoading.value = false;
        }
    };

    const refreshAll = () => {
        refreshHook.value?.reset();
        void loadSummary();
        void loadRouteCaps();
    };

    const onFiltersChanged = (key: string, value: unknown) => {
        filters.value = { ...filters.value, [key]: value };
        if (filterTimer) clearTimeout(filterTimer);
        filterTimer = setTimeout(() => refreshHook.value?.reset(), 300);
    };

    const onFiltersCleared = () => {
        filters.value = {};
        refreshHook.value?.reset();
    };

    /** Live daily-cap utilisation per route (needs `finance:read`; the badges are simply absent without it). */
    const loadRouteCaps = async () => {
        try {
            const response = await api.get(urlsMap.financeRouteCaps);
            const payload = response.data?.data ?? response.data ?? {};
            const rows = (payload.routes ?? []) as RouteCapRow[];
            routeCaps.value = Object.fromEntries(rows.map((row) => [row.routeId, toCapView(row)]));
        } catch {
            routeCaps.value = {};
        }
    };

    void loadSummary();
    void loadRouteCaps();

    const openCreateRoute = async () => {
        createOpen.value = true;
        try {
            const [railsResponse, gatewaysResponse] = await Promise.all([
                api.get(urlsMap.railsList),
                api.get(urlsMap.gatewaysList),
            ]);
            const railsPayload = railsResponse.data?.data ?? railsResponse.data ?? {};
            const gatewaysPayload = gatewaysResponse.data?.data ?? gatewaysResponse.data ?? {};
            const rails = railsPayload.rails ?? railsPayload.rows ?? railsPayload.items ?? [];
            const gateways = gatewaysPayload.gateways ?? gatewaysPayload.rows ?? gatewaysPayload.items ?? [];
            railOptions.value = rails.map((rail: { id: string; code: string; nameEn?: string }) => ({
                title: `${rail.nameEn ?? rail.code} (${rail.code})`,
                value: rail.id,
            }));
            gatewayOptions.value = gateways.map((gateway: { id: string; code: string; name: string; providerSource?: string | null; providerEnvironment?: string | null }) => ({
                title: `${gateway.name} (${gateway.code})`,
                value: gateway.id,
                providerSource: gateway.providerSource ?? null,
                providerEnvironment: gateway.providerEnvironment ?? null,
            }));
            const defaultEnvironment = portalRouteEnvironment.value;
            const firstGateway = gatewayOptions.value[0];
            const plane = routeEnvironmentPlane(defaultEnvironment);
            const defaultClass =
                firstGateway?.providerSource && firstGateway?.providerEnvironment
                    ? { providerSource: firstGateway.providerSource, providerEnvironment: firstGateway.providerEnvironment }
                    : defaultProviderClassForPlane(plane);
            createError.value = null;
            routeForm.value = {
                railId: railOptions.value[0]?.value ?? "",
                gatewayId: gatewayOptions.value[0]?.value ?? "",
                priority: 100,
                limitAmount: "",
                environment: defaultEnvironment,
                providerSource: defaultClass.providerSource,
                providerEnvironment: defaultClass.providerEnvironment,
            };
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        }
    };

    const createRoute = async () => {
        if (creating.value || !routeForm.value.railId || !routeForm.value.gatewayId) {
            return;
        }
        createError.value = null;
        try {
            const payload = buildRouteCreatePayload(
                {
                    ...routeForm.value,
                    gatewayProviderSource: selectedGatewayOption.value?.providerSource ?? "",
                    gatewayProviderEnvironment: selectedGatewayOption.value?.providerEnvironment ?? "",
                },
                portalPlaneValue.value,
                providerPolicyOptions.value,
            );
            if (!(await routeSafeguard.confirm())) return;
            creating.value = true;
            await api.post(urlsMap.routesList, payload);
            createOpen.value = false;
            showSnackBar({ type: "success", message: t("Saved") });
            refreshAll();
        } catch (e) {
            const localError = e instanceof Error && !(e as any).isAxiosError;
            createError.value = localError ? t(e.message) : extractApiErrorMessage(e);
            showSnackBar({ type: "error", message: createError.value });
        } finally {
            creating.value = false;
        }
    };

    const openEditRoute = (route: GatewayRoute) => {
        editingRoute.value = route;
        const environment = routeEnvironmentFromRecord(route as unknown as Record<string, unknown>) || (sandboxMode.value ? "sandbox" : "live");
        routeEditForm.value = {
            priority: Number(route.priority ?? 0),
            weight: Number(route.weight ?? 100),
            minAmount: route.minAmount ?? "",
            maxAmount: route.maxAmount ?? "",
            dailyCapAmount: route.dailyCapAmount ?? "",
            status: route.status,
            environment,
            providerSource: route.providerSource ?? "",
            providerEnvironment: route.providerEnvironment ?? "",
        };
        costState.value = parseCostModel(route.costModel);
        scopeState.value = parseRouteScope(route.scope);
        mismatchState.value = parseMismatchPolicy(route.mismatchPolicy);
        windowRows.value = parseMaintenanceWindows(route.maintenanceWindows);
        routeEditChecklist.value = {};
        dialogOpen.value = true;
    };

    const fetchRouteById = async (id: string): Promise<GatewayRoute | null> => {
        const response = await api.get(urlsMap.routeDetail(id));
        const payload = response.data?.data ?? response.data ?? {};
        const detail = payload.route ?? payload;
        if (!detail?.id) return null;
        return {
            ...detail,
            railCode: detail.railCode ?? detail.rail?.code ?? "",
            railName: detail.railName ?? detail.rail?.nameEn ?? "",
            gatewayCode: detail.gatewayCode ?? detail.gateway?.code ?? "",
            gatewayName: detail.gatewayName ?? detail.gateway?.name ?? "",
            environment: routeEnvironmentFromRecord(detail as Record<string, unknown>) || null,
        } as GatewayRoute;
    };

    const { clearOpenQueryParam } = useOpenQuery<GatewayRoute>({
        loadedRows: routes,
        fetchById: fetchRouteById,
        onOpenRecord: openEditRoute,
    });

    const closeRouteEditDialog = () => {
        dialogOpen.value = false;
        void clearOpenQueryParam();
    };

    const routeEditChecklistComplete = computed(() => !showChecklists || ROUTE_EDIT_CHECKS.every((check) => routeEditChecklist.value[check.key] === true));
    const routeSafeguard = useSafeguard("sg-edit-route");

    const saveRoute = async () => {
        if (!editingRoute.value || actionLoading.value) {
            return;
        }
        if (validateCostModel(costState.value.form).length > 0) {
            showSnackBar({ type: "error", message: t("Fix the cost model errors before saving") });
            return;
        }
        if (validateRouteScope(scopeState.value.form).length > 0) {
            showSnackBar({ type: "error", message: t("Fix the scope errors before saving") });
            return;
        }
        if (validateMismatchPolicy(mismatchState.value) !== null) {
            showSnackBar({ type: "error", message: t("The mismatch tolerance must be a non-negative amount with up to 4 decimals") });
            return;
        }
        if (validateMaintenanceWindows(windowRows.value).length > 0) {
            showSnackBar({ type: "error", message: t("Fix the maintenance window errors before saving") });
            return;
        }
        const costModel = serializeCostModel(costState.value);
        const scope = serializeRouteScope(scopeState.value);
        // The API merges `scope` / `costModel` only when they are not empty, so an emptied scope cannot be saved as "no scope".
        const hadScope = Object.keys(parseRouteScope(editingRoute.value.scope).extras).length > 0 || !isScopeEmpty(parseRouteScope(editingRoute.value.scope).form);
        if (hadScope && Object.keys(scope).length === 0) {
            showSnackBar({ type: "warning", message: t("The route scope cannot be cleared through the API. Keep at least one restriction.") });
            return;
        }
        if (!routeEditChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all route checklist items before saving") });
            return;
        }
        const hasRouteClassification = Boolean(
            routeEditForm.value.providerSource || routeEditForm.value.providerEnvironment ||
            routeEditForm.value.environment,
        );
        const routeValidationErrors =
            routeEditForm.value.providerSource || routeEditForm.value.providerEnvironment
                ? validateRouteProviderSelection(
                      {
                          environment: routeEditForm.value.environment,
                          providerSource: routeEditForm.value.providerSource,
                          providerEnvironment: routeEditForm.value.providerEnvironment,
                          gatewayProviderSource: editingRoute.value.gatewayProviderSource ?? "",
                          gatewayProviderEnvironment: editingRoute.value.gatewayProviderEnvironment ?? "",
                      },
                      portalPlaneValue.value,
                      providerPolicyOptions.value,
                  )
                : [];
        if (hasRouteClassification && routeValidationErrors.length > 0) {
            showSnackBar({ type: "error", message: t(providerValidationMessageKey(routeValidationErrors[0]!)) });
            return;
        }
        if (!(await routeSafeguard.confirm())) return;
        actionLoading.value = true;
        try {
            const form = routeEditForm.value;
            const payload = buildRoutePatchPayload(
                {
                    priority: Number(form.priority) || 0,
                    weight: Number(form.weight) || 1,
                    minAmount: form.minAmount,
                    maxAmount: form.maxAmount,
                    dailyCapAmount: form.dailyCapAmount,
                    status: form.status,
                    environment: form.environment,
                    providerSource: form.providerSource,
                    providerEnvironment: form.providerEnvironment,
                },
                {
                    ...(Object.keys(costModel).length ? { costModel } : {}),
                    ...(Object.keys(scope).length ? { scope } : {}),
                    // Both are sent even when empty: an empty list / policy is how an operator clears them.
                    mismatchPolicy: serializeMismatchPolicy(mismatchState.value),
                    maintenanceWindows: serializeMaintenanceWindows(windowRows.value),
                    checklist: ROUTE_EDIT_CHECKS.filter((check) => routeEditChecklist.value[check.key]).map((check) => check.key),
                },
            );
            await api.patch(urlsMap.routeDetail(editingRoute.value.id), payload);
            if (form.status !== editingRoute.value.status) {
                await api.post(urlsMap.routeState(editingRoute.value.id), {
                    status: form.status,
                    checklist: ROUTE_EDIT_CHECKS.filter((check) => routeEditChecklist.value[check.key]).map((check) => check.key),
                });
            }
            closeRouteEditDialog();
            showSnackBar({ type: "success", message: t("Update") });
            refreshAll();
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            actionLoading.value = false;
        }
    };

    const statusTone = (status: string) => {
        switch (status) {
            case "ACTIVE":
                return "success" as const;
            case "PAUSED":
                return "warning" as const;
            case "DRAINING":
                return "info" as const;
            default:
                return "neutral" as const;
        }
    };

    const healthTone = (health: string) => {
        switch (health) {
            case "HEALTHY":
                return "success" as const;
            case "DEGRADED":
                return "warning" as const;
            default:
                return "error" as const;
        }
    };

    const summaryExportChecklistComplete = computed(() => !showChecklists || SUMMARY_EXPORT_CHECKS.every((check) => summaryExportChecklist.value[check.key] === true));

    const exportSummary = async () => {
        if (summaryExportLoading.value) return;
        if (!summaryExportChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all summary export checklist items before exporting") });
            return;
        }
        summaryExportLoading.value = true;
        try {
            const response = await api.get(urlsMap.routesSummaryExport, {
                params: { checklist: SUMMARY_EXPORT_CHECKS.filter((check) => summaryExportChecklist.value[check.key]).map((check) => check.key).join(",") },
            });
            const snapshot = (response.data?.data ?? response.data ?? {}) as RouteSummary;
            const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
            const rows: Array<[string, unknown]> = [
                ["total", snapshot.total],
                ["active", snapshot.active],
                ["paused", snapshot.paused],
                ["draining", snapshot.draining],
                ["open_breaker", snapshot.openBreaker],
                ["rail_gateway_pairs", snapshot.railGatewayPairs],
            ];
            for (const [status, count] of Object.entries(snapshot.byStatus ?? {})) rows.push([`status.${status}.count`, count]);
            for (const [state, count] of Object.entries(snapshot.byHealth ?? {})) rows.push([`health.${state}.count`, count]);
            const lines = ["metric,value", ...rows.map(([key, value]) => `${escape(key)},${escape(value)}`)];
            await xlsxUIPipeline.downloadXlsxFromCsvLines({
                title: `route-summary-${new Date().toISOString().slice(0, 10)}.xlsx`,
                lines,
            });
            showSnackBar({ type: "success", message: t("Route summary exported") });
        } catch (error) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(error) });
        } finally {
            summaryExportLoading.value = false;
        }
    };

    const metricItems = computed<MetricItem[]>(() => {
        const data = summary.value;
        if (!data) return [];
        return [
            { key: "routes", label: t("Routes"), value: String(data.total) },
            { key: "active", label: t("Active"), value: String(data.active), badge: t("Active"), badgeTone: "success" },
            { key: "paused", label: t("Paused"), value: String(data.paused), badge: (data.paused ?? 0) > 0 ? t("Watch") : t("Clear"), badgeTone: (data.paused ?? 0) > 0 ? "warning" : "success" },
            { key: "draining", label: t("Draining"), value: String(data.draining) },
            { key: "breakers", label: t("Open breakers"), value: String(data.openBreaker), badge: (data.openBreaker ?? 0) > 0 ? t("Critical") : t("Clear"), badgeTone: (data.openBreaker ?? 0) > 0 ? "danger" : "success" },
        ];
    });

    const headers: TableHeader<GatewayRoute>[] = [
        { key: "railCode", label: "Rail Code", value: (row) => row.railCode, Value: ({ row }) => <MonoRef value={row.railCode} /> },
        { key: "gatewayCode", label: "Gateway Code", value: (row) => row.gatewayCode, Value: ({ row }) => <MonoRef value={row.gatewayCode} /> },
        {
            key: "environment",
            label: t("Environment"),
            value: (row) => routeEnvironmentFromRecord(row as unknown as Record<string, unknown>),
            Value: ({ row }: { row: GatewayRoute }) => {
                const env = routeEnvironmentFromRecord(row as unknown as Record<string, unknown>);
                return env ? (
                    <StatusBadge
                        status={env.toUpperCase()}
                        label={env}
                        toneOverride={env === "live" ? "success" : "warning"}
                        showDot={false}
                    />
                ) : (
                    <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                );
            },
        },
        {
            key: "provider",
            label: t("Provider identity"),
            value: (row) => {
                const identity = routeProviderIdentity(row as unknown as Record<string, unknown>);
                return identity
                    ? [identity.providerSource, identity.providerEnvironment, identity.executionPlane].filter(Boolean).join(" · ")
                    : "";
            },
            Value: ({ row }: { row: GatewayRoute }) => {
                const identity = routeProviderIdentity(row as unknown as Record<string, unknown>);
                if (!identity) {
                    return <span style={{ color: "var(--pg-ink-faint)" }}>—</span>;
                }
                return (
                    <span style={{ display: "inline-flex", flexWrap: "nowrap", maxWidth: "100%", overflow: "hidden" }}>
                        <PgProviderBadge
                            provider={identity}
                            showEnvironment={true}
                            showPlane={true}
                            size="sm"
                            style={{ flexWrap: "nowrap", overflow: "hidden" }}
                        />
                    </span>
                );
            },
        },
        { key: "credentialPolicy", label: "Credential Policy", value: (row) => row.credentialPolicy },
        { key: "priority", label: "Priority", value: (row) => String(row.priority ?? "") },
        {
            key: "costModel",
            label: "Cost Model",
            value: (row) => formatCostModel(row.costModel),
            Value: ({ row }: { row: GatewayRoute }) => {
                const text = formatCostModel(row.costModel, { labels: { min: t("min"), max: t("max"), tiers: t("tiers"), tiered: t("Tiered") } });
                return text ? (
                    <MetaPill size="x-small" variant="tonal" color="primary"><span dir="ltr">{text}</span></MetaPill>
                ) : (
                    <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                );
            },
        },
        {
            key: "minAmount",
            label: "Amount",
            value: (row) => `${row.minAmount ?? ""} - ${row.maxAmount ?? ""}`,
            Value: ({ row }: { row: GatewayRoute }) => (
                <div style={{ display: "flex", gap: "4px", alignItems: "center", flexWrap: "nowrap" }}>
                    <MoneyDisplay amount={row.minAmount ?? "0"} currency={row.limitCurrency ?? "LYD"} size="sm" />
                    <span style={{ color: "var(--pg-ink-faint)" }}>–</span>
                    <MoneyDisplay amount={row.maxAmount ?? "0"} currency={row.limitCurrency ?? "LYD"} size="sm" />
                </div>
            ),
        },
        {
            key: "dailyCapAmount",
            label: "Daily cap",
            value: (row) => row.dailyCapAmount,
            Value: ({ row }: { row: GatewayRoute }) => {
                const cap = routeCaps.value[row.id];
                return (
                    <div style={{ display: "flex", gap: "6px", alignItems: "center", flexWrap: "wrap" }}>
                        <MoneyDisplay amount={row.dailyCapAmount ?? "0"} currency={row.limitCurrency ?? "LYD"} size="sm" />
                        {cap?.capped && (
                            <StatusBadge
                                status={cap.exhausted ? "DAILY_CAP_EXCEEDED" : "CAP_USED"}
                                label={cap.exhausted ? t("Daily cap reached") : `${cap.utilisationLabel} ${t("of daily cap")}`}
                                toneOverride={cap.tone}
                                showDot={false}
                            />
                        )}
                    </div>
                );
            },
        },
        {
            key: "status",
            label: "Status",
            Value: ({ row }: { row: GatewayRoute }) => <StatusBadge status={row.status} toneOverride={statusTone(row.status) as any} />,
        },
        {
            key: "healthState",
            label: t("Health"),
            Value: ({ row }: { row: GatewayRoute }) => (
                <div style={{ display: "flex", gap: "6px", alignItems: "center", flexWrap: "wrap" }}>
                    <StatusBadge status={row.healthState} toneOverride={healthTone(row.healthState) === "error" ? "danger" : (healthTone(row.healthState) as any)} />
                    {row.blockedByGateway && (
                        <StatusBadge
                            status={row.blockedReason ?? "GATEWAY_BLOCKED"}
                            label={t("Blocked by gateway")}
                            toneOverride="danger"
                            showDot={false}
                        />
                    )}
                    {row.healthOverrideState && (!row.healthOverrideExpiresAt || new Date(row.healthOverrideExpiresAt).getTime() > Date.now()) && (
                        <StatusBadge status="FORCED" label={t("Forced")} toneOverride="warning" showDot={false} />
                    )}
                </div>
            ),
        },
        {
            key: "actions",
            label: "Actions Column",
            Value: ({ row }: { row: GatewayRoute }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("Health"),
                        icon: "mdi-heart-pulse",
                        onClick: () => {
                            healthRoute.value = row;
                            healthOpen.value = true;
                        },
                    }}
                    items={[
                        {
                            key: "edit",
                            label: t("Edit"),
                            icon: "mdi-pencil-outline",
                            onClick: () => openEditRoute(row),
                        },
                        {
                            key: "copy",
                            label: t("Copy summary"),
                            icon: "mdi-content-copy",
                            onClick: () => void copyRouteSummary(row),
                        },
                    ]}
                />
            ),
        },
    ];

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Routes")} subtitle={t("Routing priority, limits, and circuit-breaker health.")}>
                        <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                            <PgButton variant="tonal" prependIcon="mdi-download" loading={exportLoading.value} onClick={() => { exportChecklist.value = {}; exportOpen.value = true; }}>{t("Export Excel")}</PgButton>
                            <PgButton color="primary" variant="flat" prependIcon={"mdi-plus"} onClick={() => void openCreateRoute()}>
                                {t("Add Route")}
                            </PgButton>
                        </ThemedView>
                </PageHeader>

                <PgAlert tone="info">
                    {t("A route binds a rail to a gateway. Health and circuit-breaker state are operational facts, not editable fields.")}
                </PgAlert>

                {summary.value && (
                    <SummaryExportCard
                        title={t("Route health")}
                        metrics={metricItems.value}
                        exportLoading={summaryExportLoading.value}
                        exportDisabled={!summaryExportChecklistComplete.value}
                        onExport={() => void exportSummary()}
                    >
                        <FormChecklist
                            checks={[...SUMMARY_EXPORT_CHECKS]}
                            modelValue={summaryExportChecklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (summaryExportChecklist.value = value)}
                            show={showChecklists}
                            title={t("Summary export checklist")}
                            complete={summaryExportChecklistComplete.value}
                            incompleteMessage={t("Complete all summary export checklist items before exporting")}
                        />
                    </SummaryExportCard>
                )}

                <ApiTable<GatewayRoute>
                    title={t("Route catalog")}
                    url={urlsMap.routesList}
                    localSearch={false}
                    xlsx={false}
                    showNumber={true}
                    numberOfItemsPerPage={pageSize.value}
                    numberOfItemsPerPageChoices={[
                        { label: "10", value: 10 },
                        { label: "20", value: 20 },
                        { label: "50", value: 50 },
                    ]}
                    setNumberOfItemsPerPage={(value) => (pageSize.value = value)}
                    searchValue={search.value}
                    setSearchValue={(value) => (search.value = value)}
                    headers={headers}
                    rowColor={(row) => (row.healthState === "OPEN_BREAKER" ? toneColor("error") : row.healthState === "DEGRADED" ? toneColor("warning") : undefined)}
                    apiDataExtractor={(data) => {
                        const payload = data as { routes?: GatewayRoute[]; rows?: GatewayRoute[] };
                        return payload.routes ?? payload.rows ?? [];
                    }}
                    apiTotalExtractor={(data) => Number((data as { total?: number }).total ?? 0)}
                    onData={(rows) => (routes.value = rows)}
                    setRefreshHook={(hook) => {
                        refreshHook.value = hook as typeof refreshHook.value;
                    }}
                    clearRefreshHook={() => {
                        refreshHook.value = null;
                    }}
                    onRefresh={(table, refresh) => {
                        void refresh({
                            queryParams: {
                                page: table.page,
                                pageSize: pageSize.value,
                                ...(search.value ? { search: search.value } : {}),
                                ...buildFilterQuery(filterDefinitions.value, filters.value),
                                ...(table.sortKey ? { sortKey: table.sortKey, sortDirection: table.sortDirection } : {}),
                            },
                        });
                    }}
                    TopSlot={() => (
                        <TableFilters
                            filters={filterDefinitions.value}
                            values={filters.value}
                            onChange={onFiltersChanged}
                            onClear={onFiltersCleared}
                        />
                    )}
                />
            </PgStack>

            <RouteHealthDrawer
                modelValue={healthOpen.value}
                onUpdate:modelValue={(open: boolean) => {
                    healthOpen.value = open;
                    if (!open) healthRoute.value = null;
                }}
                routeId={healthRoute.value?.id ?? null}
                routeLabel={[healthRoute.value?.railCode, "→", healthRoute.value?.gatewayCode].filter(Boolean).join(" · ")}
                onChanged={() => {
                    refreshAll();
                    refreshHook.value?.refreshAsIs();
                }}
            />

            <FormModal
                modelValue={exportOpen.value}
                onUpdate:modelValue={(value: boolean) => (exportOpen.value = value)}
                title={t("Export routes")}
                size="md"
                loading={exportLoading.value}
                submitLabel={t("Export")}
                onSubmit={() => void exportExcel()}
            >
                <PgAlert tone="warning">{t("The export contains route priorities, limits and health states. Handle it as confidential operational evidence.")}</PgAlert>
                <FormChecklist
                    checks={[...EXPORT_CHECKS]}
                    modelValue={exportChecklist.value}
                    onUpdate:modelValue={(value: Record<string, boolean>) => (exportChecklist.value = value)}
                    show={showChecklists}
                    title={t("Route export checklist")}
                    complete={exportChecklistComplete.value}
                    incompleteMessage={t("Complete all export checklist items before exporting")}
                />
            </FormModal>

            <FormModal
                modelValue={dialogOpen.value}
                onUpdate:modelValue={(v: any) => {
                    dialogOpen.value = v;
                    if (!v) void clearOpenQueryParam();
                }}
                title={[t("Edit route"), editingRoute.value?.railCode, "→", editingRoute.value?.gatewayCode].filter(Boolean).join(" · ")}
                size="md"
                onSubmit={() => void saveRoute()}
                submitLabel={t("Save")}
                loading={actionLoading.value}
                v-slots={{
                    footer: () => (
                        <>
                            <PgButton variant="outlined" disabled={actionLoading.value} onClick={closeRouteEditDialog}>
                                {t("Cancel")}
                            </PgButton>
                            <PgButton
                                color="primary"
                                variant="flat"
                                {...{ type: "submit" }}
                                loading={actionLoading.value}
                                disabled={!routeEditChecklistComplete.value}
                            >
                                {t("Save")}
                            </PgButton>
                        </>
                    ),
                }}
            >
                <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                    <MetaPill size="small" variant="tonal" color="primary">{editingRoute.value?.credentialPolicy ?? "-"}</MetaPill>
                    <StatusBadge status={editingRoute.value?.healthState ?? "-"} toneOverride={healthTone(editingRoute.value?.healthState ?? "") === "error" ? "danger" : (healthTone(editingRoute.value?.healthState ?? "") as any)} />
                </ThemedView>
                <SectionFields title={t("Routing controls")}>
                    <FormField label={t("Environment")} hint={t("Route environment is the execution plane and cannot be changed.")}>
                        <PgAutocomplete
                            items={[routeEnvironmentForPlane(portalPlaneValue.value)]}
                            modelValue={routeEnvironmentForPlane(portalPlaneValue.value)}
                            onUpdate:modelValue={() => undefined}
                        />
                    </FormField>
                    <FormField label={t("Provider class")} hint={t("Provider classification is immutable after creation.")}>
                        <PgAutocomplete
                            items={editProviderClassItems.value}
                            modelValue={
                                routeEditForm.value.providerSource && routeEditForm.value.providerEnvironment
                                    ? `${routeEditForm.value.providerSource}|${routeEditForm.value.providerEnvironment}`
                                    : ""
                            }
                            onUpdate:modelValue={() => undefined}
                        />
                    </FormField>
                    <FormField label={t("Provider identity preview")}>
                        <PgProviderBadge
                            providerSource={routeEditForm.value.providerSource}
                            providerEnvironment={routeEditForm.value.providerEnvironment}
                            executionPlane={routeEnvironmentPlane(routeEditForm.value.environment)}
                            showEnvironment={true}
                            showPlane={true}
                            size="sm"
                        />
                    </FormField>
                    <FormField label={t("Priority")} sensitiveMakerChecker>
                        <PgTextField
                            type="number"
                            modelValue={String(routeEditForm.value.priority)}
                            onUpdate:modelValue={(v: string) => (routeEditForm.value.priority = Number(v) || 0)}
                        />
                    </FormField>
                    <FormField label={t("Weight")} sensitiveMakerChecker>
                        <PgTextField
                            type="number"
                            modelValue={String(routeEditForm.value.weight)}
                            onUpdate:modelValue={(v: string) => (routeEditForm.value.weight = Number(v) || 1)}
                        />
                    </FormField>
                    <FormField label={t("Minimum amount")} sensitiveMakerChecker>
                        <PgTextField
                            modelValue={routeEditForm.value.minAmount}
                            onUpdate:modelValue={(v: string) => (routeEditForm.value.minAmount = v)}
                        />
                    </FormField>
                    <FormField label={t("Maximum amount")} sensitiveMakerChecker>
                        <PgTextField
                            modelValue={routeEditForm.value.maxAmount}
                            onUpdate:modelValue={(v: string) => (routeEditForm.value.maxAmount = v)}
                        />
                    </FormField>
                    <FormField label={t("Daily cap")} sensitiveMakerChecker>
                        <PgTextField
                            modelValue={routeEditForm.value.dailyCapAmount}
                            onUpdate:modelValue={(v: string) => (routeEditForm.value.dailyCapAmount = v)}
                        />
                    </FormField>
                    <FormField label={t("Status")} sensitiveMakerChecker>
                        <PgAutocomplete
                            items={["ACTIVE", "PAUSED", "DRAINING"]}
                            modelValue={routeEditForm.value.status}
                            onUpdate:modelValue={(v: string) => (routeEditForm.value.status = v)}
                        />
                    </FormField>
                </SectionFields>
                <SectionFields title={t("Cost model")} subtitle={t("How the platform estimates the cost of routing a payment through this route.")}>
                    <div style={{ gridColumn: "1 / -1" }}>
                        <CostModelBuilder key={editingRoute.value?.id ?? "new"} modelValue={costState.value} onUpdate:modelValue={(value: CostModelState) => (costState.value = value)} />
                    </div>
                </SectionFields>
                <SectionFields title={t("Scope and constraints")} subtitle={t("Restrict which traffic may use this route.")}>
                    <div style={{ gridColumn: "1 / -1" }}>
                        <RouteScopeBuilder key={editingRoute.value?.id ?? "new"} modelValue={scopeState.value} onUpdate:modelValue={(value: RouteScopeState) => (scopeState.value = value)} />
                    </div>
                </SectionFields>
                <SectionFields title={t("Mismatch policy and maintenance")} subtitle={t("The tolerance applies to settlement reconciliation; a route is hidden from checkout during a maintenance window (UTC).")}>
                    <div style={{ gridColumn: "1 / -1", display: "flex", flexDirection: "column", gap: "12px" }}>
                        <MismatchPolicyBuilder key={editingRoute.value?.id ?? "new"} modelValue={mismatchState.value} onUpdate:modelValue={(value: MismatchPolicyState) => (mismatchState.value = value)} />
                        {Object.keys(mismatchState.value.extras).length > 0 && (
                            <KeyValueSummary value={mismatchState.value.extras} />
                        )}
                        <MaintenanceWindowsBuilder key={editingRoute.value?.id ?? "new"} modelValue={windowRows.value} onUpdate:modelValue={(value: MaintenanceWindowRow[]) => (windowRows.value = value)} />
                    </div>
                </SectionFields>
                <FormChecklist
                    checks={[...ROUTE_EDIT_CHECKS]}
                    modelValue={routeEditChecklist.value}
                    onUpdate:modelValue={(value: Record<string, boolean>) => (routeEditChecklist.value = value)}
                    show={showChecklists}
                    title={t("Route edit checklist")}
                    complete={routeEditChecklistComplete.value}
                    incompleteMessage={t("Complete all route checklist items before saving")}
                />
            </FormModal>

            <FormModal
                modelValue={createOpen.value}
                onUpdate:modelValue={(v: any) => (createOpen.value = v)}
                title={t("Add Route")}
                size="md"
                onSubmit={() => void createRoute()}
                submitLabel={t("Create")}
                loading={creating.value}
                v-slots={{
                    footer: () => (
                        <>
                            <PgButton variant="outlined" disabled={creating.value} onClick={() => (createOpen.value = false)}>
                                {t("Cancel")}
                            </PgButton>
                            <PgButton
                                color="primary"
                                variant="flat"
                                {...{ type: "submit" }}
                                loading={creating.value}
                                disabled={!routeForm.value.railId || !routeForm.value.gatewayId}
                            >
                                {t("Create")}
                            </PgButton>
                        </>
                    ),
                }}
            >
                <SectionFields title={t("Route pairing")}>
                    <FormField label={t("Rails")} required>
                        <PgAutocomplete
                            items={railOptions.value}
                            modelValue={routeForm.value.railId}
                            onUpdate:modelValue={(v: string) => (routeForm.value.railId = v)}
                        />
                    </FormField>
                    <FormField label={t("Gateways")} required>
                        <PgAutocomplete
                            items={gatewayOptions.value}
                            modelValue={routeForm.value.gatewayId}
                            onUpdate:modelValue={(v: string) => {
                                routeForm.value.gatewayId = v;
                                const gateway = gatewayOptions.value.find((entry) => entry.value === v);
                                if (gateway?.providerSource && gateway?.providerEnvironment) {
                                    routeForm.value.providerSource = gateway.providerSource;
                                    routeForm.value.providerEnvironment = gateway.providerEnvironment;
                                }
                            }}
                        />
                    </FormField>
                    <FormField label={t("Environment")} hint={t("Route environment is the execution plane.")} required>
                        <PgAutocomplete
                            items={[routeEnvironmentForPlane(portalPlaneValue.value)]}
                            modelValue={routeEnvironmentForPlane(portalPlaneValue.value)}
                            onUpdate:modelValue={() => undefined}
                        />
                    </FormField>
                    <FormField label={t("Provider class")} required sensitiveMakerChecker>
                        <PgAutocomplete
                            items={providerClassItems.value}
                            modelValue={formatProviderClassValue({
                                providerSource: routeForm.value.providerSource,
                                providerEnvironment: routeForm.value.providerEnvironment,
                            })}
                            onUpdate:modelValue={(v: string) => {
                                const parsed = parseProviderClassValue(v);
                                routeForm.value.providerSource = parsed.providerSource;
                                routeForm.value.providerEnvironment = parsed.providerEnvironment;
                            }}
                        />
                    </FormField>
                    <FormField label={t("Provider identity preview")}>
                        <PgProviderBadge
                            providerSource={routeForm.value.providerSource}
                            providerEnvironment={routeForm.value.providerEnvironment}
                            executionPlane={routeEnvironmentPlane(routeForm.value.environment)}
                            showEnvironment={true}
                            showPlane={true}
                            size="sm"
                        />
                    </FormField>
                    <FormField label={t("Priority")} sensitiveMakerChecker>
                        <PgTextField
                            type="number"
                            modelValue={String(routeForm.value.priority)}
                            onUpdate:modelValue={(v: string) => (routeForm.value.priority = Number(v) || 0)}
                        />
                    </FormField>
                    <FormField label={t("Max Amount")} hint="optional, e.g. 5000.0000" sensitiveMakerChecker>
                        <PgTextField
                            modelValue={routeForm.value.limitAmount}
                            onUpdate:modelValue={(v: string) => (routeForm.value.limitAmount = v)}
                        />
                    </FormField>
                </SectionFields>
                {createProviderErrors.value.length > 0 && (
                    <PgAlert tone="danger" density="compact" messages={createProviderErrors.value.map((error) => t(providerValidationMessageKey(error)))} />
                )}
                {createError.value && (
                    <PgAlert tone="danger" density="compact">{createError.value}</PgAlert>
                )}
            </FormModal>
        </ScreenContainer>
    );
});

export default RoutesPage;
