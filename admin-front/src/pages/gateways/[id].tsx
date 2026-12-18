import { dc } from "@/utils/dc";
import { computed, reactive, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import { areChecklistsVisible } from "@/constants/env";
import {
    PgAlert,
    PgAutocomplete,
    PgButton,
    PgStack,
    PgTextarea,
    PgProviderBadge,
    PgProviderSummaryCard,
} from "@pg/ui";
import {
    gatewayProviderIdentity,
    providerIdentityInputFrom,
} from "@/utils/providerIdentity";
import { PgPage as ScreenContainer } from "@pg/ui";
import { PageHeader } from "@pg/ui";
import { ThemedView } from "@pg/ui";
import { ThemedText } from "@pg/ui";
import { StatusBadge } from "@pg/ui";
import { MonoRef } from "@pg/ui";
import { SurfaceCard } from "@pg/ui";
import { DescriptionList } from "@pg/ui";
import { SegmentedTabs } from "@pg/ui";
import { StateView } from "@pg/ui";
import { EmptyState } from "@pg/ui";
import { PgMetricStrip as MetricStrip } from "@pg/ui";
import type { MetricItem } from "@pg/ui";
import { FormModal } from "@pg/ui";
import { FormField } from "@pg/ui";
import { FormChecklist } from "@pg/ui";
import { SlideOverDrawer } from "@pg/ui";
import { api } from "@/state/api";
import { sandboxMode } from "@/state/sandbox";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { showConfirm } from "@/utils/confirm";
import GatewayHealthDrawer from "./components/GatewayHealthDrawer";
import { RouteHealthDrawer } from "@/pages/routes/components/RouteHealthDrawer";

type HealthState = "HEALTHY" | "DEGRADED" | "OPEN_BREAKER";

type GatewayHealth = {
    effectiveState: HealthState;
    computedState: HealthState;
    computedReason?: string | null;
    computedAt?: string | null;
    overrideState?: HealthState | null;
    overrideReason?: string | null;
    overrideSetAt?: string | null;
    overrideSetBy?: string | null;
    overrideExpiresAt?: string | null;
    overrideApprovalId?: string | null;
    reason?: string | null;
    changedAt?: string | null;
};

type StatusEvent = {
    id: string;
    createdAt: string;
    fromStatus?: string | null;
    toStatus: string;
    action: string;
    reasonCode?: string | null;
    reason?: string | null;
    actorEmail?: string | null;
    approvalRequestId?: string | null;
};

type HealthEvent = {
    id: string;
    createdAt: string;
    fromState?: string | null;
    toState: string;
    source: string;
    reason?: string | null;
    actorUserId?: string | null;
    approvalRequestId?: string | null;
};

type GatewayVersion = {
    id: string;
    versionNumber: number;
    state: string;
    contentHash: string;
    createdAt: string;
    updatedAt: string;
    createdById?: string;
    approvalRequestId?: string | null;
    changeNote?: string | null;
    rollbackVersionId?: string | null;
};

type CredentialSet = {
    id: string;
    env: string;
    ownerType: string;
    ownerMerchantId?: string | null;
    externalMerchantId?: string | null;
    settlementTarget: string;
    status: string;
    lastVerifiedAt?: string | null;
    expiresAt?: string | null;
    providerSource?: string | null;
    providerEnvironment?: string | null;
    executionPlane?: string | null;
    provenance?: string | null;
    providerIdentity?: Record<string, unknown> | null;
};

type GatewayDetail = {
    id: string;
    code: string;
    name: string;
    operator: string;
    country: string;
    aliases: string[];
    kind: string;
    status: string;
    activeVersionId?: string | null;
    verificationState: string;
    riskClass: string;
    metadata?: unknown;
    providerSource?: string | null;
    providerEnvironment?: string | null;
    executionPlane?: string | null;
    provenance?: string | null;
    provenanceDetail?: string | null;
    credentialState?: string | null;
    readiness?: string | null;
    providerIdentity?: Record<string, unknown> | null;
    createdAt: string;
    updatedAt: string;
    health?: GatewayHealth | null;
    versions: GatewayVersion[];
    credentialSets: CredentialSet[];
    statusEvents?: StatusEvent[];
    healthEvents?: HealthEvent[];
    counts?: {
        routes: number;
        rails: number;
        credentialSets: number;
        statementSources: number;
        inquiries: number;
    };
};

type RouteRow = {
    id: string;
    railId: string;
    railCode: string;
    railName?: string;
    priority: number;
    status: string;
    healthState: string;
    effectiveHealthState?: string;
    gatewayStatus?: string;
    gatewayHealthState?: string;
    blockedByGateway?: boolean;
    blockedReason?: string | null;
    credentialPolicy: string;
    minAmount: string;
    maxAmount?: string | null;
    dailyCapAmount?: string | null;
    routingStrategy: string;
    weight: number;
};

type GatewayHealthResponse = {
    routes: Array<{ routeId: string; railCode: string; samples: unknown[]; dailyVolume: unknown[] }>;
    summary: { successRate24h: number | null; p95Ms24h: number | null };
    gateway?: GatewayHealth;
};

type StatementSource = {
    id: string;
    name: string;
    gatewayId: string;
    gatewayCode: string;
    type: string;
    format: string;
    currency?: string | null;
    env?: string | null;
    scheduleCron?: string | null;
    settlementLagDays?: number | null;
    active?: boolean;
};

type InquiryRow = {
    id: string;
    status: string;
    source: string;
    attemptId?: string;
    attemptReference?: string;
    operatorCaseId?: string;
    scheduledByUserId?: string;
    nextRunAt: string;
    lastRunAt?: string | null;
    attempts: number;
    lastResult?: string | null;
    lastError?: string | null;
    reason?: string | null;
};

type WireLog = {
    id: string;
    createdAt: string;
    attemptId?: string | null;
    phase: string;
    method: string;
    url: string;
    responseStatus?: number | null;
    latencyMs?: number | null;
    errorCode?: string | null;
    requestHeadersJson?: unknown;
    requestBodyRedacted?: string | null;
    responseHeadersJson?: unknown;
    responseBodyRedacted?: string | null;
    providerSource?: string | null;
    providerEnvironment?: string | null;
};

type RelatedApproval = {
    id: string;
    subjectType: string;
    subjectId?: string;
    kind?: string | null;
    state: string;
    mode?: string;
    makerName?: string;
    checkerName?: string;
    createdAt: string;
    expiresAt?: string | null;
    makerReason?: string | null;
};

type GateReportGate = {
    id?: string;
    number?: number;
    passed?: boolean;
    reasons?: string[];
};

type GateReport = {
    passed?: boolean;
    gates?: GateReportGate[];
    failedGateIds?: string[];
};

type AuditRow = {
    id: string;
    createdAt: string;
    actorEmail?: string;
    role?: string;
    action: string;
    entityType: string;
    entityId: string;
    approvalRequestId?: string | null;
};

type VersionDetail = {
    id?: string;
    versionNumber?: number;
    state?: string;
    environments?: Array<Record<string, unknown>>;
    auth?: Record<string, unknown>;
    credentialSets?: Array<Record<string, unknown>>;
    rails?: Array<Record<string, unknown>>;
    routes?: Array<Record<string, unknown>>;
    cryptoProfiles?: Array<Record<string, unknown>>;
    flows?: Array<Record<string, unknown>>;
    clientActions?: Array<Record<string, unknown>>;
    confirmationChannels?: Array<Record<string, unknown>>;
    pollPolicies?: Array<Record<string, unknown>>;
    statusRules?: Array<Record<string, unknown>>;
    errorMaps?: Array<Record<string, unknown>>;
    amountPipeline?: Record<string, unknown>;
    costModel?: Record<string, unknown>;
    statementMapping?: Record<string, unknown>;
    evidence?: unknown;
    evidenceRanAt?: string | null;
    gateReport?: GateReport | null;
};

const TABS = ["overview", "versions", "routes", "credentials", "operations", "logs"] as const;
type Tab = (typeof TABS)[number];
const readTab = (value: unknown): Tab => {
    const text = typeof value === "string" ? value : "";
    return (TABS as readonly string[]).includes(text) ? (text as Tab) : "overview";
};

const LIFECYCLE_CHECKS = [
    { key: "IMPACT_REVIEWED", label: "Impact and affected routes reviewed" },
    { key: "REASON_DOCUMENTED", label: "Reason documented" },
    { key: "ROUTE_FAILOVER_READY", label: "Fallback routes and rails verified" },
    { key: "SUSPENSION_AUTHORITY_CONFIRMED", label: "Authority to change gateway availability confirmed" },
] as const;

const ROLLBACK_CHECKS = [
    { key: "TARGET_VERSION_VERIFIED", label: "Target version verified" },
    { key: "GATES_VERIFIED", label: "Rollback target gates verified" },
    { key: "IMPACT_REVIEWED", label: "Merchant and route impact reviewed" },
    { key: "ROLLBACK_AUTHORITY_CONFIRMED", label: "Rollback authority confirmed" },
] as const;

const CREDENTIAL_CHECKS = [
    { key: "CREDENTIAL_SET_SCOPE_VERIFIED", label: "Credential-set scope verified" },
    { key: "SECRET_HANDLING_CONFIRMED", label: "Secret handling confirmed" },
    { key: "ENVIRONMENT_AND_OWNER_REVIEWED", label: "Environment and owner reviewed" },
    { key: "AUTHORITY_CONFIRMED", label: "Authority to change credentials confirmed" },
] as const;

type ModalKind = "suspend" | "resume" | "retire" | "override" | "clear" | "rollback" | "revoke" | null;

const formatWhen = (value?: string | null): string => {
    if (!value) return "—";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return "—";
    return new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" }).format(date);
};

const healthTone = (state?: string | null): "success" | "warning" | "danger" | "neutral" =>
    state === "HEALTHY" ? "success" : state === "DEGRADED" ? "warning" : state === "OPEN_BREAKER" ? "danger" : "neutral";

const statusTone = (status?: string | null): "success" | "warning" | "danger" | "info" | "neutral" => {
    switch (status) {
        case "LIVE":
            return "success";
        case "SUSPENDED":
            return "warning";
        case "RETIRED":
            return "danger";
        case "PENDING_APPROVAL":
            return "warning";
        case "DRAFT":
        case "SANDBOX_VERIFIED":
            return "info";
        default:
            return "neutral";
    }
};

const rowTone = (state?: string | null): "success" | "warning" | "danger" | "neutral" =>
    state === "HEALTHY" ? "success" : state === "DEGRADED" ? "warning" : state === "OPEN_BREAKER" ? "danger" : "neutral";

const GatewayDetailPage = dc(() => {
    const { t } = useLocale();
    const route = useRoute();
    const router = useRouter();
    const showChecklists = areChecklistsVisible();

    const gatewayId = computed(() => String(route.params.id ?? ""));
    const tab = computed<Tab>(() => readTab(route.query.tab));

    const gateway = ref<GatewayDetail | null>(null);
    const current = reactive<Partial<GatewayDetail>>({});
    watch(
        gateway,
        (value) => {
            if (value) Object.assign(current, value);
            else for (const key of Object.keys(current)) delete (current as Record<string, unknown>)[key];
        },
        { immediate: true, deep: true },
    );

    const health = ref<GatewayHealthResponse | null>(null);
    const routes = ref<RouteRow[]>([]);
    const sources = ref<StatementSource[]>([]);
    const inquiries = ref<InquiryRow[]>([]);
    const wireLogs = ref<WireLog[]>([]);
    const relatedApprovals = ref<RelatedApproval[]>([]);
    const selectedWireLog = ref<WireLog | null>(null);
    const auditEvents = ref<AuditRow[]>([]);
    const versionDetail = ref<VersionDetail | null>(null);
    const selectedVersionId = ref<string>("");
    const loading = ref(true);
    const error = ref<string | null>(null);
    const notice = ref<string | null>(null);
    const busy = ref(false);
    const verifyingCredentialId = ref<string | null>(null);
    const healthDrawerOpen = ref(false);
    const routeHealthId = ref<string | null>(null);
    const routeHealthLabel = ref("");

    // Action modal (one reusable guarded form for lifecycle, breaker, rollback and credential revoke).
    const modal = ref<ModalKind>(null);
    const modalReason = ref("");
    const modalReasonCode = ref("");
    const modalState = ref<"HEALTHY" | "DEGRADED" | "OPEN_BREAKER">("OPEN_BREAKER");
    const modalRollbackId = ref("");
    const modalCredential = ref<CredentialSet | null>(null);
    const modalChecklist = ref<Record<string, boolean>>({});
    const modalError = ref<string | null>(null);
    const modalSaving = ref(false);

    const gatewayHealth = computed<GatewayHealth | null>(
        () => health.value?.gateway ?? (current.health as GatewayHealth | null | undefined) ?? null,
    );

    const modalChecks = computed(() => {
        if (modal.value === "suspend" || modal.value === "resume" || modal.value === "retire") return [...LIFECYCLE_CHECKS];
        if (modal.value === "rollback") return [...ROLLBACK_CHECKS];
        if (modal.value === "revoke") return [...CREDENTIAL_CHECKS];
        return [];
    });
    const modalChecklistComplete = computed(
        () => !showChecklists || modalChecks.value.length === 0 || modalChecks.value.every((check) => modalChecklist.value[check.key] === true),
    );
    const modalTitle = computed(() => {
        switch (modal.value) {
            case "suspend":
                return t("Suspend gateway");
            case "resume":
                return t("Resume gateway");
            case "retire":
                return t("Retire gateway");
            case "override":
                return t("Set gateway breaker override");
            case "clear":
                return t("Clear gateway breaker override");
            case "rollback":
                return t("Rollback gateway");
            case "revoke":
                return t("Revoke credential set");
            default:
                return "";
        }
    });
    const modalSubmitLabel = computed(() => {
        switch (modal.value) {
            case "suspend":
                return t("Suspend");
            case "resume":
                return t("Request resume");
            case "retire":
                return t("Retire");
            case "override":
                return t("Apply override");
            case "clear":
                return t("Request clear");
            case "rollback":
                return t("Rollback");
            case "revoke":
                return t("Revoke");
            default:
                return "";
        }
    });

    const eligibleRollbackVersions = computed(() => {
        const list = (current.versions ?? []) as GatewayVersion[];
        const activeId = current.activeVersionId;
        return list
            .filter((version) => version.id !== activeId && ["LIVE", "SUPERSEDED", "ROLLED_BACK"].includes(version.state))
            .sort((left, right) => right.versionNumber - left.versionNumber);
    });

    const payloadOf = (response: { data?: { data?: unknown; } & unknown }) => (response.data?.data ?? response.data ?? {}) as Record<string, any>;

    const loadVersion = async (versionId: string) => {
        if (!versionId) {
            versionDetail.value = null;
            return;
        }
        selectedVersionId.value = versionId;
        try {
            const response = await api.get(urlsMap.gatewayVersionDetail(versionId));
            versionDetail.value = payloadOf(response) as VersionDetail;
        } catch (cause) {
            versionDetail.value = null;
            showSnackBar({ type: "error", message: extractApiErrorMessage(cause) });
        }
    };

    const load = async () => {
        const id = gatewayId.value;
        if (!id) return;
        loading.value = true;
        error.value = null;
        try {
            const [detailResult, healthResult, routesResult, sourcesResult, inquiriesResult, wireResult, approvalsResult, auditResult] =
                await Promise.allSettled([
                    api.get(urlsMap.gatewayDetail(id)),
                    api.get(urlsMap.gatewayHealth(id)),
                    api.get(urlsMap.routesList, { params: { gatewayId: id, pageSize: 100 } }),
                    api.get(urlsMap.reconciliationSources, { params: { gatewayId: id, pageSize: 100 } }),
                    api.get(urlsMap.gatewayInquiries, { params: { gatewayId: id, pageSize: 100 } }),
                    api.get(urlsMap.gatewayWireLogs(id), { params: { limit: 50 } }),
                    api.get(urlsMap.approvalsList, { params: { subjectType: "GATEWAY", subjectId: id, pageSize: 20 } }),
                    api.get(urlsMap.auditLogs, { params: { entityType: "GATEWAY", entityId: id, pageSize: 50 } }),
                ]);
            if (detailResult.status !== "fulfilled") throw detailResult.reason;
            const detailPayload = payloadOf(detailResult.value);
            const entry = (detailPayload.gateway ?? detailPayload) as GatewayDetail;
            gateway.value = entry;
            if (healthResult.status === "fulfilled") health.value = payloadOf(healthResult.value) as GatewayHealthResponse;
            else health.value = null;
            if (routesResult.status === "fulfilled") {
                const p = payloadOf(routesResult.value);
                routes.value = ((p.routes ?? p.rows ?? []) as RouteRow[]);
            } else routes.value = [];
            if (sourcesResult.status === "fulfilled") {
                const p = payloadOf(sourcesResult.value);
                sources.value = ((p.sources ?? p.rows ?? []) as StatementSource[]);
            } else sources.value = [];
            if (inquiriesResult.status === "fulfilled") {
                const p = payloadOf(inquiriesResult.value);
                inquiries.value = ((p.schedules ?? p.rows ?? []) as InquiryRow[]);
            } else inquiries.value = [];
            if (wireResult.status === "fulfilled") {
                const p = payloadOf(wireResult.value);
                wireLogs.value = ((p.items ?? p.logs ?? []) as WireLog[]);
            } else wireLogs.value = [];
            if (approvalsResult.status === "fulfilled") {
                const p = payloadOf(approvalsResult.value);
                relatedApprovals.value = ((p.approvals ?? p.rows ?? []) as RelatedApproval[]);
            } else relatedApprovals.value = [];
            if (auditResult.status === "fulfilled") {
                const p = payloadOf(auditResult.value);
                auditEvents.value = ((p.auditLogs ?? p.rows ?? []) as AuditRow[]);
            } else auditEvents.value = [];
            const versions = entry.versions ?? [];
            const initialVersion =
                versions.find((version) => version.id === entry.activeVersionId)?.id ??
                versions[versions.length - 1]?.id ??
                "";
            if (initialVersion) void loadVersion(initialVersion);
            else {
                selectedVersionId.value = "";
                versionDetail.value = null;
            }
        } catch (cause) {
            error.value = extractApiErrorMessage(cause);
            gateway.value = null;
        } finally {
            loading.value = false;
        }
    };

    watch(
        gatewayId,
        (id) => {
            if (id) void load();
        },
        { immediate: true },
    );

    const setTab = (value: string) => {
        const next: Record<string, string> = { ...(route.query as Record<string, string>) };
        if (value === "overview") delete next.tab;
        else next.tab = value;
        void router.replace({ query: next });
    };

    const openModal = (kind: Exclude<ModalKind, null>, options: { reasonCode?: string; state?: "HEALTHY" | "DEGRADED" | "OPEN_BREAKER"; rollbackId?: string; credential?: CredentialSet } = {}) => {
        modal.value = kind;
        modalReason.value = "";
        modalReasonCode.value = options.reasonCode ?? "";
        modalState.value = options.state ?? "OPEN_BREAKER";
        modalRollbackId.value = options.rollbackId ?? eligibleRollbackVersions.value[0]?.id ?? "";
        modalCredential.value = options.credential ?? null;
        modalChecklist.value = {};
        modalError.value = null;
    };

    const closeModal = () => {
        if (modalSaving.value) return;
        modal.value = null;
        modalError.value = null;
    };

    const submitModal = async () => {
        if (modalSaving.value || !modal.value) return;
        const reason = modalReason.value.trim();
        const minReason = modal.value === "rollback" ? 3 : modal.value === "revoke" ? 2 : 10;
        if (reason.length < minReason) {
            modalError.value = t("A reason is required");
            return;
        }
        if (modal.value === "rollback" && !modalRollbackId.value) {
            modalError.value = t("Select a rollback target and enter a reason");
            return;
        }
        if (modalChecks.value.length > 0 && showChecklists && !modalChecklistComplete.value) {
            modalError.value = t("Complete all checklist items before continuing");
            return;
        }
        const checklist = modalChecks.value.filter((check) => modalChecklist.value[check.key]).map((check) => check.key);
        modalSaving.value = true;
        modalError.value = null;
        try {
            switch (modal.value) {
                case "suspend":
                    await api.post(urlsMap.gatewaySuspend(gatewayId.value), {
                        reason,
                        ...(modalReasonCode.value.trim() ? { reasonCode: modalReasonCode.value.trim() } : {}),
                        checklist,
                    });
                    showSnackBar({ type: "success", message: t("Gateway suspended") });
                    break;
                case "resume": {
                    const response = await api.post(urlsMap.gatewayResume(gatewayId.value), { reason, checklist });
                    const p = payloadOf(response);
                    notice.value = p.approvalRequestId ? `${t("Resume request submitted for approval")} · ${p.approvalRequestId}` : t("Resume request submitted for approval");
                    showSnackBar({ type: "success", message: t("Resume request submitted for approval") });
                    break;
                }
                case "retire":
                    await api.post(urlsMap.gatewayRetire(gatewayId.value), { reason, checklist });
                    showSnackBar({ type: "success", message: t("Gateway retired") });
                    break;
                case "override": {
                    const response = await api.post(urlsMap.gatewayHealthOverride(gatewayId.value), { state: modalState.value, reason });
                    const p = payloadOf(response);
                    if (p.approvalRequestId) {
                        notice.value = `${t("Breaker override request submitted for approval")} · ${p.approvalRequestId}`;
                    }
                    showSnackBar({ type: "success", message: p.approvalRequestId ? t("Breaker override request submitted for approval") : t("Gateway breaker override applied") });
                    break;
                }
                case "clear": {
                    const response = await api.post(urlsMap.gatewayHealthOverrideClear(gatewayId.value), { reason });
                    const p = payloadOf(response);
                    if (p.approvalRequestId) {
                        notice.value = `${t("Breaker override clear submitted for approval")} · ${p.approvalRequestId}`;
                    }
                    showSnackBar({ type: "success", message: p.approvalRequestId ? t("Breaker override clear submitted for approval") : t("Gateway breaker override cleared") });
                    break;
                }
                case "rollback":
                    await api.post(urlsMap.gatewayRollback(gatewayId.value), {
                        targetVersionId: modalRollbackId.value,
                        reason,
                        checklist,
                    });
                    showSnackBar({ type: "success", message: t("Gateway rolled back") });
                    break;
                case "revoke":
                    if (!modalCredential.value) break;
                    await api.post(urlsMap.credentialSetRevoke(modalCredential.value.id), { reason, checklist });
                    showSnackBar({ type: "success", message: t("Credential set revoked") });
                    break;
            }
            modalSaving.value = false;
            modal.value = null;
            await load();
        } catch (cause) {
            modalError.value = extractApiErrorMessage(cause);
        } finally {
            modalSaving.value = false;
        }
    };

    const confirmClone = async (version: GatewayVersion) => {
        const confirmed = await showConfirm({
            title: t("Clone gateway version"),
            message: `${t("Create a new draft cloned from")} v${version.versionNumber} (${version.state})? ${t("The live version is not changed.")}`,
            submitButtonLabel: t("Clone to draft"),
            type: "primary",
        });
        if (!confirmed) return;
        busy.value = true;
        try {
            const response = await api.post(urlsMap.gatewayVersionClone(version.id), {
                changelog: `Draft cloned from v${version.versionNumber}`,
            });
            const p = payloadOf(response);
            showSnackBar({ type: "success", message: t("Draft version created") });
            await load();
            if (p.id) await loadVersion(String(p.id));
            await router.push({ name: "GatewayWizard", params: { id: gatewayId.value } });
        } catch (cause) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(cause) });
        } finally {
            busy.value = false;
        }
    };

    const verifyCredential = async (credential: CredentialSet) => {
        verifyingCredentialId.value = credential.id;
        try {
            await api.post(urlsMap.credentialSetVerify(credential.id), {});
            showSnackBar({ type: "success", message: t("Credential set verified") });
            await load();
        } catch (cause) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(cause) });
        } finally {
            verifyingCredentialId.value = null;
        }
    };

    const activeVersionBrief = computed(() => {
        const versions = (current.versions ?? []) as GatewayVersion[];
        return versions.find((version) => version.id === current.activeVersionId) ?? null;
    });

    const pendingVersion = computed(() => {
        const versions = (current.versions ?? []) as GatewayVersion[];
        return versions.find((version) => version.state === "PENDING_APPROVAL") ?? null;
    });

    const latestStatusEvent = computed(() => (current.statusEvents ?? [])[0] ?? null);
    const metrics = computed<MetricItem[]>(() => {
        const g = current as GatewayDetail;
        const h = gatewayHealth.value;
        const summary = health.value?.summary;
        const routesList = routes.value;
        const blockedRoutes = routesList.filter((row) => row.blockedByGateway || row.effectiveHealthState === "OPEN_BREAKER").length;
        const success = summary?.successRate24h;
        return [
            {
                key: "status",
                label: t("Gateway status"),
                value: String(g.status ?? "—"),
                badge: t("Availability"),
                badgeTone: statusTone(g.status),
            },
            {
                key: "active",
                label: t("Active version"),
                value: activeVersionBrief.value ? `v${activeVersionBrief.value.versionNumber}` : "—",
                badge: activeVersionBrief.value?.state ?? t("None"),
                badgeTone: activeVersionBrief.value?.state === "LIVE" ? "success" : "warning",
            },
            {
                key: "versions",
                label: t("Versions"),
                value: String((g.versions ?? []).length),
            },
            {
                key: "routes",
                label: t("Routes"),
                value: String(routesList.length),
                subLabel: `${blockedRoutes} ${t("blocked or open")}`,
            },
            {
                key: "breaker",
                label: t("Circuit breaker"),
                value: h?.effectiveState ?? "—",
                badge: h?.overrideState ? t("Override") : h?.computedState ?? t("Automatic"),
                badgeTone: healthTone(h?.effectiveState),
            },
            {
                key: "success",
                label: t("Success rate (24h)"),
                value: success === null || success === undefined ? "—" : `${(success * 100).toFixed(2)}%`,
            },
            {
                key: "p95",
                label: t("p95 latency (24h)"),
                value: summary?.p95Ms24h === null || summary?.p95Ms24h === undefined ? "—" : `${summary.p95Ms24h} ms`,
            },
        ];
    });

    const metricSubtitle = computed(() => {
        if (!gateway.value) return "";
        return [gateway.value.code, gateway.value.operator].filter(Boolean).join(" · ");
    });

    const th = (label: string, align: "start" | "end" = "start") => (
        <th style={{ textAlign: align }}>{label}</th>
    );

    const renderStatusBanner = (g: GatewayDetail) => {
        if (g.status === "SUSPENDED") {
            const event = latestStatusEvent.value;
            return (
                <PgAlert tone="warning" icon="mdi-pause-circle-outline">
                    {t("This gateway is suspended. Its routes are not used and rails with no other valid route are hidden from payers.")}{" "}
                    {event?.reason ? `${t("Reason")}: ${event.reason}.` : ""}{" "}
                    {event?.actorEmail ? `${t("By")} ${event.actorEmail}.` : ""}{" "}
                    {t("Resume needs a second checker.")}
                </PgAlert>
            );
        }
        if (g.status === "RETIRED") {
            return (
                <PgAlert tone="danger" icon="mdi-archive-outline">
                    {t("This gateway is retired. Its routes are permanently excluded from new payments.")}
                </PgAlert>
            );
        }
        if (g.status !== "LIVE") {
            return (
                <PgAlert tone="info">
                    {t("This gateway is not LIVE yet. Only an approved live version can route payments.")}
                </PgAlert>
            );
        }
        if (gatewayHealth.value?.effectiveState === "OPEN_BREAKER") {
            return (
                <PgAlert tone="danger" icon="mdi-shield-alert-outline">
                    {t("The gateway circuit breaker is open. Its routes are not used until the breaker recovers or is overridden.")}
                </PgAlert>
            );
        }
        return null;
    };

    const renderHealthCard = (g: GatewayDetail) => {
        const h = gatewayHealth.value;
        if (!h) return null;
        return (
            <SurfaceCard
                title={t("Circuit breaker")}
                subtitle={t("The gateway breaker blocks every route for this partner when it is open. Forcing HEALTHY or clearing an override that loosens the breaker needs a second checker.")}
            >
                <DescriptionList
                    items={[
                        {
                            label: t("Effective"),
                            value: <StatusBadge status={h.effectiveState} toneOverride={rowTone(h.effectiveState)} />,
                        },
                        {
                            label: t("Computed"),
                            value: <StatusBadge status={h.computedState} toneOverride={rowTone(h.computedState)} />,
                        },
                        { label: t("Computed reason"), value: h.computedReason || "—" },
                        { label: t("Last computed"), value: formatWhen(h.computedAt) },
                        {
                            label: t("Override"),
                            value: h.overrideState ? (
                                <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                    <StatusBadge status={h.overrideState} toneOverride={rowTone(h.overrideState)} />
                                    <span>{h.overrideReason || ""}</span>
                                </span>
                            ) : "—",
                        },
                        { label: t("Override expires"), value: formatWhen(h.overrideExpiresAt) },
                        { label: t("Last change"), value: formatWhen(h.changedAt) },
                    ]}
                />
                <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap", marginTop: "12px" }}>
                    {(g.status === "LIVE" || g.status === "SUSPENDED") && h.effectiveState !== "OPEN_BREAKER" && (
                        <PgButton variant="tonal" color="error" prependIcon="mdi-shield-alert-outline" onClick={() => openModal("override", { state: "OPEN_BREAKER" })}>
                            {t("Open breaker")}
                        </PgButton>
                    )}
                    {(g.status === "LIVE" || g.status === "SUSPENDED") && h.effectiveState !== "OPEN_BREAKER" && (
                        <PgButton variant="tonal" color="warning" prependIcon="mdi-alert-outline" onClick={() => openModal("override", { state: "DEGRADED" })}>
                            {t("Degrade")}
                        </PgButton>
                    )}
                    {(g.status === "LIVE" || g.status === "SUSPENDED") && h.effectiveState !== "HEALTHY" && (
                        <PgButton variant="tonal" color="success" prependIcon="mdi-check-circle-outline" onClick={() => openModal("override", { state: "HEALTHY" })}>
                            {t("Force healthy (approval)")}
                        </PgButton>
                    )}
                    {(g.status === "LIVE" || g.status === "SUSPENDED") && h.overrideState && (
                        <PgButton variant="tonal" prependIcon="mdi-refresh" onClick={() => openModal("clear")}>
                            {t("Clear override")}
                        </PgButton>
                    )}
                </ThemedView>
            </SurfaceCard>
        );
    };

    const renderOverview = (g: GatewayDetail) => (
        <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))", gap: "18px", alignItems: "start" }}>
            <PgProviderSummaryCard
                title={t("Provider identity")}
                subtitle={t("Provider source, environment, execution plane and provenance for this gateway.")}
                provider={gatewayProviderIdentity({ ...(g as unknown as Record<string, unknown>), name: g.name } as Record<string, unknown>)}
            />
            <SurfaceCard title={t("Gateway profile")} subtitle={t("Identity, verification and risk posture of this payment partner.")}>
                <DescriptionList
                    items={[
                        { label: t("Gateway ID"), value: <MonoRef value={g.id} truncate={18} /> },
                        { label: t("Code"), value: <MonoRef value={g.code} /> },
                        { label: t("Name"), value: g.name },
                        { label: t("Operator"), value: g.operator || "—" },
                        { label: t("Country"), value: g.country || "—" },
                        { label: t("Kind"), value: g.kind },
                        { label: t("Status"), value: <StatusBadge status={g.status} toneOverride={statusTone(g.status)} /> },
                        { label: t("Verification"), value: g.verificationState },
                        { label: t("Risk class"), value: g.riskClass },
                        { label: t("Provider source"), value: g.providerSource ?? "—" },
                        { label: t("Provider environment"), value: g.providerEnvironment ?? "—" },
                        { label: t("Execution plane"), value: g.executionPlane ?? "—" },
                        { label: t("Provenance"), value: g.provenance ?? "—" },
                        { label: t("Credential state"), value: g.credentialState ?? "—" },
                        { label: t("Readiness"), value: g.readiness ?? "—" },
                        { label: t("Aliases"), value: (g.aliases ?? []).join(", ") || "—" },
                        { label: t("Created"), value: formatWhen(g.createdAt) },
                        { label: t("Updated"), value: formatWhen(g.updatedAt) },
                    ]}
                />
                <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap", marginTop: "12px" }}>
                    <PgButton variant="tonal" prependIcon="mdi-tune-variant" onClick={() => void router.push({ name: "GatewayWizard", params: { id: g.id } })}>
                        {t("Open wizard")}
                    </PgButton>
                    <PgButton variant="tonal" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>
                        {t("Refresh")}
                    </PgButton>
                </ThemedView>
            </SurfaceCard>
            {renderHealthCard(g)}
            <SurfaceCard title={t("Related records")} subtitle={t("Routes, credentials and reconciliation connected to this gateway.")}>
                <DescriptionList
                    columns={2}
                    items={[
                        { label: t("Routes"), value: String(g.counts?.routes ?? routes.value.length) },
                        { label: t("Rails"), value: String(g.counts?.rails ?? "—") },
                        { label: t("Credential sets"), value: String(g.counts?.credentialSets ?? g.credentialSets?.length ?? 0) },
                        { label: t("Statement sources"), value: String(g.counts?.statementSources ?? sources.value.length) },
                        { label: t("Inquiry schedules"), value: String(g.counts?.inquiries ?? inquiries.value.length) },
                        { label: t("Versions"), value: String(g.versions?.length ?? 0) },
                    ]}
                />
                <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap", marginTop: "12px" }}>
                    <PgButton variant="text" onClick={() => setTab("versions")}>{t("Versions")}</PgButton>
                    <PgButton variant="text" onClick={() => setTab("routes")}>{t("Routes")}</PgButton>
                    <PgButton variant="text" onClick={() => setTab("credentials")}>{t("Credentials")}</PgButton>
                    <PgButton variant="text" onClick={() => void router.push({ name: "GatewayRoutes", query: { gatewayId: g.id } })}>{t("Open routes page")}</PgButton>
                </ThemedView>
            </SurfaceCard>
            <SurfaceCard title={t("Status and breaker history")} subtitle={t("Recent suspension, resumption and circuit-breaker transitions.")}>
                {(g.statusEvents ?? []).length === 0 && (g.healthEvents ?? []).length === 0 ? (
                    <EmptyState title={t("No changes recorded")} description={t("Status and breaker changes will appear here.")} />
                ) : (
                    <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                        {(g.statusEvents ?? []).slice(0, 6).map((event) => (
                            <ThemedView key={event.id} style={{ flexDirection: "row", justifyContent: "space-between", gap: "8px", flexWrap: "wrap" }}>
                                <span>
                                    <StatusBadge status={event.toStatus} toneOverride={statusTone(event.toStatus)} label={`${event.fromStatus ?? "—"} → ${event.toStatus}`} />
                                    <ThemedText style={{ fontSize: "12px", marginLeft: "8px" }}>{event.reason || event.action}</ThemedText>
                                </span>
                                <ThemedText style={{ fontSize: "11px", opacity: 0.65 }}>{formatWhen(event.createdAt)}</ThemedText>
                            </ThemedView>
                        ))}
                        {(g.healthEvents ?? []).slice(0, 6).map((event) => (
                            <ThemedView key={event.id} style={{ flexDirection: "row", justifyContent: "space-between", gap: "8px", flexWrap: "wrap" }}>
                                <span>
                                    <StatusBadge status={event.toState} toneOverride={rowTone(event.toState)} label={`${event.fromState ?? "—"} → ${event.toState}`} />
                                    <ThemedText style={{ fontSize: "12px", marginLeft: "8px" }}>{event.reason || event.source}</ThemedText>
                                </span>
                                <ThemedText style={{ fontSize: "11px", opacity: 0.65 }}>{formatWhen(event.createdAt)}</ThemedText>
                            </ThemedView>
                        ))}
                    </div>
                )}
            </SurfaceCard>
            <SurfaceCard title={t("Related approvals")} subtitle={t("Maker-checker requests recorded for this gateway.")} noPadding>
                {relatedApprovals.value.length === 0 ? (
                    <EmptyState title={t("No approvals recorded")} description={t("Requests that need a checker will appear here.")} />
                ) : (
                    <div class="pg-unified-table" style={{ overflowX: "auto" }}>
                        <table style={{ width: "100%", borderCollapse: "collapse" }} aria-label={t("Related approvals")}>
                            <thead>
                                <tr>
                                    {th(t("State"))}
                                    {th(t("Kind"))}
                                    {th(t("By"))}
                                    {th(t("Created"))}
                                    {th(t("Actions"), "end")}
                                </tr>
                            </thead>
                            <tbody>
                                {relatedApprovals.value.map((approval) => (
                                    <tr key={approval.id}>
                                        <td><StatusBadge status={approval.state} /></td>
                                        <td>{approval.kind ? approval.kind.replaceAll("_", " ") : approval.subjectType.replaceAll("_", " ")}</td>
                                        <td>{approval.makerName || "—"}</td>
                                        <td>{formatWhen(approval.createdAt)}</td>
                                        <td style={{ textAlign: "end" }}>
                                            <PgButton size="small" variant="text" onClick={() => void router.push({ name: "Approvals", query: { open: approval.id } })}>
                                                {t("Open approval")}
                                            </PgButton>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
            </SurfaceCard>
        </div>
    );

    const versionStateTone = (state: string) => (state === "LIVE" ? "success" : state === "DRAFT" ? "info" : state === "PENDING_APPROVAL" ? "warning" : "neutral");

    const renderVersionInspector = () => {
        const detail = versionDetail.value;
        if (!detail) {
            return <EmptyState title={t("Select a version")} description={t("Choose a version above to inspect its configuration.")} />;
        }
        const environments = detail.environments ?? [];
        const auth = detail.auth ?? {};
        const rails = detail.rails ?? [];
        const flows = detail.flows ?? [];
        const channels = detail.confirmationChannels ?? [];
        const statusRules = detail.statusRules ?? [];
        const errorMaps = detail.errorMaps ?? [];
        const cryptoProfiles = detail.cryptoProfiles ?? [];
        const gateReport = detail.gateReport ?? null;
        const evidence = (detail.evidence ?? null) as { scenarioResults?: Array<{ passed?: boolean }> } | null;
        const scenarios = Array.isArray(evidence?.scenarioResults) ? evidence.scenarioResults : [];
        const scenariosPassed = scenarios.filter((item) => item?.passed === true).length;
        return (
            <SurfaceCard
                title={`${t("Version")} v${detail.versionNumber ?? "—"}`}
                subtitle={t("Read-only configuration of this sealed version. Use the wizard for edits; nothing here is live until approved.")}
            >
                <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap", marginBottom: "12px" }}>
                    <StatusBadge status={detail.state ?? "DRAFT"} />
                    <PgButton size="small" variant="tonal" prependIcon="mdi-tune-variant" onClick={() => void router.push({ name: "GatewayWizard", params: { id: gatewayId.value } })}>
                        {t("Open wizard")}
                    </PgButton>
                </ThemedView>
                <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(300px, 100%), 1fr))", gap: "12px" }}>
                    <div>
                        <h4 style={{ margin: "0 0 6px", fontSize: "13px" }}>{t("Environments and auth")}</h4>
                        <DescriptionList
                            items={[
                                { label: t("Environments"), value: environments.map((env) => String(env.env ?? "")).filter(Boolean).join(", ") || "—" },
                                { label: t("Base URL"), value: environments.map((env) => String(env.baseUrl ?? "")).filter(Boolean).join(" · ") || "—" },
                                { label: t("Auth method"), value: String(auth.method ?? "—") },
                                { label: t("Allowed hosts"), value: environments.flatMap((env) => Array.isArray(env.allowedHosts) ? (env.allowedHosts as string[]) : []).join(", ") || "—" },
                                { label: t("Amount pipeline"), value: detail.amountPipeline ? `${String(detail.amountPipeline.scale ?? "—")} / ${String(detail.amountPipeline.precision ?? "—")} ${String(detail.amountPipeline.currency ?? "")}` : "—" },
                            ]}
                        />
                    </div>
                    <div>
                        <h4 style={{ margin: "0 0 6px", fontSize: "13px" }}>{t("Configuration summary")}</h4>
                        <DescriptionList
                            items={[
                                { label: t("Rails"), value: rails.map((rail) => String(rail.code ?? "")).filter(Boolean).join(", ") || "—" },
                                { label: t("Crypto profiles"), value: String(cryptoProfiles.length) },
                                { label: t("Flows / steps"), value: `${flows.length} / ${flows.reduce((total, flow) => total + (Array.isArray(flow.steps) ? flow.steps.length : 0), 0)}` },
                                { label: t("Confirmation channels"), value: String(channels.length) },
                                { label: t("Status rules"), value: String(statusRules.length) },
                                { label: t("Error maps"), value: String(errorMaps.length) },
                                { label: t("Cost model"), value: detail.costModel ? Object.entries(detail.costModel).map(([key, value]) => `${key}: ${String(value)}`).join(" · ") : "—" },
                            ]}
                        />
                    </div>
                </div>
                <div style={{ marginTop: "14px", display: "flex", flexDirection: "column", gap: "8px" }}>
                    <h4 style={{ margin: 0, fontSize: "13px" }}>{t("Go-live evidence")}</h4>
                    {gateReport ? (
                        <>
                            <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap", alignItems: "center" }}>
                                <StatusBadge
                                    status={gateReport.passed ? "PASSED" : "FAILED"}
                                    toneOverride={gateReport.passed ? "success" : "danger"}
                                    label={t("Gate report")}
                                />
                                {detail.evidenceRanAt && (
                                    <ThemedText style={{ fontSize: "12px", opacity: 0.75 }}>
                                        {`${t("Evidence recorded at")} ${formatWhen(detail.evidenceRanAt)}`}
                                    </ThemedText>
                                )}
                                {scenarios.length > 0 && (
                                    <ThemedText style={{ fontSize: "12px", opacity: 0.75 }}>
                                        {`${t("Scenarios passed")}: ${scenariosPassed}/${scenarios.length}`}
                                    </ThemedText>
                                )}
                            </ThemedView>
                            <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                                {(gateReport.gates ?? []).map((gate) => (
                                    <ThemedView key={gate.id ?? gate.number} style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap", alignItems: "flex-start" }}>
                                        <StatusBadge
                                            status={gate.passed ? "PASSED" : "FAILED"}
                                            toneOverride={gate.passed ? "success" : "danger"}
                                            label={(gate.id ?? `GATE_${gate.number ?? ""}`).replaceAll("_", " ")}
                                            showDot={false}
                                        />
                                        {(gate.reasons ?? []).length > 0 && (
                                            <ThemedText style={{ fontSize: "12px", opacity: 0.8 }}>
                                                {(gate.reasons ?? []).join(" · ")}
                                            </ThemedText>
                                        )}
                                    </ThemedView>
                                ))}
                            </div>
                        </>
                    ) : (
                        <ThemedText style={{ fontSize: "12px", opacity: 0.75 }}>{t("No go-live evidence recorded yet.")}</ThemedText>
                    )}
                </div>
            </SurfaceCard>
        );
    };

    const renderVersions = (g: GatewayDetail) => (
        <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
            <SurfaceCard title={t("Versions")} subtitle={t("Drafts, approved versions and rollback history. The live version is never edited in place.")} noPadding>
                <div class="pg-unified-table" style={{ overflowX: "auto" }}>
                    <table style={{ width: "100%", borderCollapse: "collapse" }} aria-label={t("Gateway versions")}>
                        <thead>
                            <tr>
                                {th(t("Version"))}
                                {th(t("State"))}
                                {th(t("Created"))}
                                {th(t("Change note"))}
                                {th(t("Actions"), "end")}
                            </tr>
                        </thead>
                        <tbody>
                            {(g.versions ?? []).map((version) => (
                                <tr key={version.id} style={selectedVersionId.value === version.id ? { background: "var(--pg-bg-surface-subtle)" } : undefined}>
                                    <td>
                                        <PgButton size="small" variant="text" onClick={() => void loadVersion(version.id)}>
                                            {`v${version.versionNumber}`}
                                        </PgButton>
                                    </td>
                                    <td><StatusBadge status={version.state} toneOverride={versionStateTone(version.state)} /></td>
                                    <td>{formatWhen(version.createdAt)}</td>
                                    <td>{version.changeNote || "—"}</td>
                                    <td style={{ textAlign: "end" }}>
                                        <ThemedView style={{ flexDirection: "row", gap: "6px", justifyContent: "flex-end", flexWrap: "wrap" }}>
                                            <PgButton size="small" variant="text" onClick={() => void loadVersion(version.id)}>{t("Inspect")}</PgButton>
                                            <PgButton size="small" variant="text" prependIcon="mdi-tune-variant" disabled={busy.value} onClick={() => void router.push({ name: "GatewayWizard", params: { id: g.id } })}>
                                                {version.state === "DRAFT" ? t("Continue draft") : t("Wizard")}
                                            </PgButton>
                                            <PgButton size="small" variant="text" prependIcon="mdi-refresh" disabled={busy.value} onClick={() => void confirmClone(version)}>
                                                {t("Clone to draft")}
                                            </PgButton>
                                            {version.id === g.activeVersionId && (
                                                <StatusBadge status="LIVE" label={t("Active")} toneOverride="success" showDot={false} />
                                            )}
                                            {["LIVE", "SUPERSEDED", "ROLLED_BACK"].includes(version.state) && version.id !== g.activeVersionId && (
                                                <PgButton size="small" variant="text" color="error" prependIcon="mdi-history" onClick={() => openModal("rollback", { rollbackId: version.id })}>
                                                    {t("Rollback")}
                                                </PgButton>
                                            )}
                                        </ThemedView>
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            </SurfaceCard>
            {renderVersionInspector()}
        </div>
    );

    const renderRoutes = (g: GatewayDetail) => (
        <SurfaceCard
            title={t("Routes and health")}
            subtitle={t("A route under a suspended gateway or open breaker is not used. Rails with no valid route are hidden from payers.")}
            noPadding
        >
            {routes.value.length === 0 ? (
                <EmptyState title={t("No routes")} description={t("This gateway has no rail routes yet.")} />
            ) : (
                <div class="pg-unified-table" style={{ overflowX: "auto" }}>
                    <table style={{ width: "100%", borderCollapse: "collapse" }} aria-label={t("Gateway routes")}>
                        <thead>
                            <tr>
                                {th(t("Rail"))}
                                {th(t("Priority"), "end")}
                                {th(t("Route status"))}
                                {th(t("Route health"))}
                                {th(t("Gateway availability"))}
                                {th(t("Credential policy"))}
                                {th(t("Limits"))}
                                {th(t("Actions"), "end")}
                            </tr>
                        </thead>
                        <tbody>
                            {routes.value.map((entry) => {
                                const effective = entry.effectiveHealthState ?? entry.healthState;
                                return (
                                    <tr key={entry.id}>
                                        <td>
                                            <ThemedView style={{ gap: "2px" }}>
                                                <ThemedText style={{ fontSize: "12px", fontWeight: 600 }}>{entry.railName || entry.railCode}</ThemedText>
                                                <MonoRef value={entry.railCode} />
                                            </ThemedView>
                                        </td>
                                        <td class="pg-tabular" style={{ textAlign: "end" }}>{entry.priority}</td>
                                        <td><StatusBadge status={entry.status} /></td>
                                        <td><StatusBadge status={entry.healthState} toneOverride={rowTone(entry.healthState)} /></td>
                                        <td>
                                            {entry.blockedByGateway ? (
                                                <StatusBadge
                                                    status={entry.blockedReason ?? "BLOCKED"}
                                                    label={entry.blockedReason ? entry.blockedReason.replaceAll("_", " ") : t("Blocked by gateway")}
                                                    toneOverride="danger"
                                                />
                                            ) : (
                                                <StatusBadge status={effective} toneOverride={rowTone(effective)} label={`${t("Usable")} · ${effective}`} />
                                            )}
                                        </td>
                                        <td>{entry.credentialPolicy}</td>
                                        <td class="pg-tabular">
                                            {entry.minAmount} – {entry.maxAmount ?? "∞"}
                                        </td>
                                        <td style={{ textAlign: "end" }}>
                                            <ThemedView style={{ flexDirection: "row", gap: "6px", justifyContent: "flex-end", flexWrap: "wrap" }}>
                                                <PgButton
                                                    size="small"
                                                    variant="text"
                                                    prependIcon="mdi-heart-pulse"
                                                    onClick={() => {
                                                        routeHealthId.value = entry.id;
                                                        routeHealthLabel.value = `${entry.railCode} · ${g.name}`;
                                                    }}
                                                >
                                                    {t("Health")}
                                                </PgButton>
                                            </ThemedView>
                                        </td>
                                    </tr>
                                );
                            })}
                        </tbody>
                    </table>
                </div>
            )}
            <ThemedView style={{ padding: "12px 16px", flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                <PgButton variant="text" prependIcon="mdi-open-in-new" onClick={() => void router.push({ name: "GatewayRoutes", query: { gatewayId: g.id } })}>
                    {t("Open Routes page")}
                </PgButton>
            </ThemedView>
        </SurfaceCard>
    );

    const renderCredentials = (g: GatewayDetail) => (
        <SurfaceCard
            title={t("Credential sets")}
            subtitle={t("Write-only secrets for this gateway. Verify a set before routing trusts it; revoking removes it from new payments.")}
            noPadding
        >
            {(g.credentialSets ?? []).length === 0 ? (
                <EmptyState title={t("No credential sets")} description={t("Create a credential set for this gateway before it can route payments.")} />
            ) : (
                <div class="pg-unified-table" style={{ overflowX: "auto" }}>
                    <table style={{ width: "100%", borderCollapse: "collapse" }} aria-label={t("Gateway credential sets")}>
                        <thead>
                            <tr>
                                {th(t("Environment"))}
                                {th(t("Provider identity"))}
                                {th(t("Owner"))}
                                {th(t("Credential state"))}
                                {th(t("Readiness"))}
                                {th(t("Settlement target"))}
                                {th(t("Status"))}
                                {th(t("Last verified"))}
                                {th(t("Expires"))}
                                {th(t("Actions"), "end")}
                            </tr>
                        </thead>
                        <tbody>
                            {(g.credentialSets ?? []).map((credential) => (
                                <tr key={credential.id}>
                                    <td><StatusBadge status={credential.env} /></td>
                                    <td>
                                        <PgProviderBadge
                                            provider={providerIdentityInputFrom(credential as unknown as Record<string, unknown>)}
                                            showEnvironment={true}
                                            showPlane={true}
                                            size="sm"
                                        />
                                    </td>
                                    <td>{credential.ownerType}{credential.ownerMerchantId ? ` · ${credential.ownerMerchantId}` : credential.externalMerchantId ? ` · ${credential.externalMerchantId}` : ""}</td>
                                    <td><StatusBadge status={String((credential as unknown as Record<string, unknown>).credentialState ?? credential.status)} /></td>
                                    <td><StatusBadge status={String((credential as unknown as Record<string, unknown>).readiness ?? "UNTESTED")} /></td>
                                    <td>{credential.settlementTarget}</td>
                                    <td><StatusBadge status={credential.status} /></td>
                                    <td>{formatWhen(credential.lastVerifiedAt)}</td>
                                    <td>{formatWhen(credential.expiresAt)}</td>
                                    <td style={{ textAlign: "end" }}>
                                        <ThemedView style={{ flexDirection: "row", gap: "6px", justifyContent: "flex-end", flexWrap: "wrap" }}>
                                            <PgButton
                                                size="small"
                                                variant="text"
                                                prependIcon="mdi-check-circle-outline"
                                                loading={verifyingCredentialId.value === credential.id}
                                                disabled={credential.status === "REVOKED"}
                                                onClick={() => void verifyCredential(credential)}
                                            >
                                                {t("Verify")}
                                            </PgButton>
                                            <PgButton
                                                size="small"
                                                variant="text"
                                                color="error"
                                                prependIcon="mdi-cancel"
                                                disabled={credential.status === "REVOKED"}
                                                onClick={() => openModal("revoke", { credential })}
                                            >
                                                {t("Revoke")}
                                            </PgButton>
                                        </ThemedView>
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}
            <ThemedView style={{ padding: "12px 16px", flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                <PgButton variant="text" prependIcon="mdi-open-in-new" onClick={() => void router.push({ name: "CredentialSets", query: { gatewayCode: current.code } })}>
                    {t("Manage credential sets")}
                </PgButton>
            </ThemedView>
        </SurfaceCard>
    );

    const renderOperations = (g: GatewayDetail) => (
        <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
            <SurfaceCard
                title={t("Statement sources")}
                subtitle={t("Reconciliation files linked to this gateway.")}
                noPadding
            >
                {sources.value.length === 0 ? (
                    <EmptyState title={t("No statement sources")} description={t("Add a statement source from Reconciliation.")} />
                ) : (
                    <div class="pg-unified-table" style={{ overflowX: "auto" }}>
                        <table style={{ width: "100%", borderCollapse: "collapse" }} aria-label={t("Gateway statement sources")}>
                            <thead>
                                <tr>
                                    {th(t("Source"))}
                                    {th(t("Type"))}
                                    {th(t("Currency"))}
                                    {th(t("Environment"))}
                                    {th(t("Schedule"))}
                                    {th(t("Lag (days)"), "end")}
                                    {th(t("Active"))}
                                </tr>
                            </thead>
                            <tbody>
                                {sources.value.map((source) => (
                                    <tr key={source.id}>
                                        <td>{source.name || source.gatewayCode}</td>
                                        <td>{source.format || source.type}</td>
                                        <td>{source.currency || "—"}</td>
                                        <td>{source.env || "—"}</td>
                                        <td>{source.scheduleCron || "—"}</td>
                                        <td class="pg-tabular" style={{ textAlign: "end" }}>{source.settlementLagDays ?? 0}</td>
                                        <td><StatusBadge status={source.active === false ? "INACTIVE" : "ACTIVE"} /></td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
                <ThemedView style={{ padding: "12px 16px", flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                    <PgButton variant="text" prependIcon="mdi-open-in-new" onClick={() => void router.push({ name: "Reconciliation", query: { tab: "sources", gatewayId: g.id } })}>
                        {t("Open Reconciliation")}
                    </PgButton>
                </ThemedView>
            </SurfaceCard>
            <SurfaceCard
                title={t("Gateway inquiry schedules")}
                subtitle={t("Scheduled status inquiries for payment attempts on this gateway.")}
                noPadding
            >
                {inquiries.value.length === 0 ? (
                    <EmptyState title={t("No inquiry schedules")} description={t("Inquiries are scheduled from operator cases.")} />
                ) : (
                    <div class="pg-unified-table" style={{ overflowX: "auto" }}>
                        <table style={{ width: "100%", borderCollapse: "collapse" }} aria-label={t("Gateway inquiry schedules")}>
                            <thead>
                                <tr>
                                    {th(t("Status"))}
                                    {th(t("Source"))}
                                    {th(t("Attempt"))}
                                    {th(t("Next run"))}
                                    {th(t("Attempts"), "end")}
                                    {th(t("Last error"))}
                                </tr>
                            </thead>
                            <tbody>
                                {inquiries.value.map((schedule) => (
                                    <tr key={schedule.id}>
                                        <td><StatusBadge status={schedule.status} /></td>
                                        <td>{schedule.source}</td>
                                        <td><MonoRef value={schedule.attemptReference || schedule.attemptId || schedule.id} truncate={18} /></td>
                                        <td>{formatWhen(schedule.nextRunAt)}</td>
                                        <td class="pg-tabular" style={{ textAlign: "end" }}>{schedule.attempts}</td>
                                        <td>{schedule.lastError || schedule.lastResult || "—"}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
                <ThemedView style={{ padding: "12px 16px", flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                    <PgButton variant="text" prependIcon="mdi-open-in-new" onClick={() => void router.push({ name: "GatewayInquirySchedules", query: { gatewayId: g.id } })}>
                        {t("Open inquiry monitor")}
                    </PgButton>
                </ThemedView>
            </SurfaceCard>
        </div>
    );

    const renderLogs = (g: GatewayDetail) => (
        <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
            <SurfaceCard
                title={t("Wire logs")}
                subtitle={t("Recent redacted gateway exchanges (latest 50). Secrets and PANs are never stored in plaintext.")}
                noPadding
            >
                {wireLogs.value.length === 0 ? (
                    <EmptyState title={t("No wire logs")} description={t("No outbound gateway exchanges have been recorded for this gateway yet.")} />
                ) : (
                    <div class="pg-unified-table" style={{ overflowX: "auto" }}>
                        <table style={{ width: "100%", borderCollapse: "collapse" }} aria-label={t("Gateway wire logs")}>
                            <thead>
                                <tr>
                                    {th(t("When"))}
                                    {th(t("Phase"))}
                                    {th(t("Method"))}
                                    {th(t("URL"))}
                                    {th(t("Status"), "end")}
                                    {th(t("Latency"), "end")}
                                    {th(t("Error"))}
                                    {th(t("Actions"), "end")}
                                </tr>
                            </thead>
                            <tbody>
                                {wireLogs.value.map((log) => (
                                    <tr key={log.id}>
                                        <td>{formatWhen(log.createdAt)}</td>
                                        <td>{log.phase}</td>
                                        <td>{log.method}</td>
                                        <td style={{ maxWidth: "360px", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }} title={log.url}>{log.url}</td>
                                        <td class="pg-tabular" style={{ textAlign: "end" }}>{log.responseStatus ?? "—"}</td>
                                        <td class="pg-tabular" style={{ textAlign: "end" }}>{log.latencyMs === null || log.latencyMs === undefined ? "—" : `${log.latencyMs} ms`}</td>
                                        <td>{log.errorCode || "—"}</td>
                                        <td style={{ textAlign: "end" }}>
                                            <PgButton size="small" variant="text" onClick={() => (selectedWireLog.value = log)}>
                                                {t("Details")}
                                            </PgButton>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
            </SurfaceCard>
            <SurfaceCard
                title={t("Audit events")}
                subtitle={t("Recent audit rows recorded against this gateway.")}
                noPadding
            >
                {auditEvents.value.length === 0 ? (
                    <EmptyState title={t("No audit events")} description={t("Changes to this gateway will be audited here.")} />
                ) : (
                    <div class="pg-unified-table" style={{ overflowX: "auto" }}>
                        <table style={{ width: "100%", borderCollapse: "collapse" }} aria-label={t("Gateway audit events")}>
                            <thead>
                                <tr>
                                    {th(t("When"))}
                                    {th(t("Action"))}
                                    {th(t("Actor"))}
                                    {th(t("Approval"))}
                                </tr>
                            </thead>
                            <tbody>
                                {auditEvents.value.map((event) => (
                                    <tr key={event.id}>
                                        <td>{formatWhen(event.createdAt)}</td>
                                        <td><StatusBadge status={event.action} label={event.action.replaceAll("_", " ")} showDot={false} /></td>
                                        <td>{event.actorEmail || "—"}</td>
                                        <td>
                                            {event.approvalRequestId ? (
                                                <PgButton size="x-small" variant="text" onClick={() => void router.push({ name: "Approvals", query: { open: event.approvalRequestId } })}>
                                                    {t("Open in Approvals")}
                                                </PgButton>
                                            ) : "—"}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
            </SurfaceCard>
        </div>
    );

    const renderChecks = () => (
        <FormChecklist
            checks={modalChecks.value.map((check) => ({ key: check.key, label: t(check.label) }))}
            modelValue={modalChecklist.value}
            onUpdate:modelValue={(value: Record<string, boolean>) => (modalChecklist.value = value)}
            show={showChecklists && modalChecks.value.length > 0}
            title={t("Action checklist")}
            complete={modalChecklistComplete.value}
            incompleteMessage={t("Complete all checklist items before continuing")}
        />
    );

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader
                    title={current.name ? String(current.name) : t("Gateway")}
                    subtitle={String(current.code ?? "") ? `${current.code} · ${metricSubtitle.value}` : t("Gateway details, versions, routes and circuit breaker.")}
                >
                    <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                        <PgButton variant="text" prependIcon="mdi-arrow-left" onClick={() => void router.push({ name: "Gateways" })}>
                            {t("Back to gateways")}
                        </PgButton>
                        <PgButton variant="tonal" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>
                            {t("Refresh")}
                        </PgButton>
                        <PgButton variant="tonal" prependIcon="mdi-heart-pulse" disabled={!gateway.value} onClick={() => (healthDrawerOpen.value = true)}>
                            {t("Health & telemetry")}
                        </PgButton>
                        {current.status === "LIVE" && (
                            <PgButton variant="tonal" color="warning" prependIcon="mdi-pause-circle-outline" onClick={() => openModal("suspend", { reasonCode: "PARTNER_OUTAGE" })}>
                                {t("Suspend")}
                            </PgButton>
                        )}
                        {current.status === "SUSPENDED" && (
                            <PgButton variant="tonal" color="success" prependIcon="mdi-play-circle-outline" onClick={() => openModal("resume")}>
                                {t("Resume")}
                            </PgButton>
                        )}
                        {(current.status === "LIVE" || current.status === "SUSPENDED") && (
                            <PgButton variant="tonal" color="error" prependIcon="mdi-archive-outline" onClick={() => openModal("retire")}>
                                {t("Retire")}
                            </PgButton>
                        )}
                        {eligibleRollbackVersions.value.length > 0 && (
                            <PgButton variant="tonal" color="warning" prependIcon="mdi-history" onClick={() => openModal("rollback")}>
                                {t("Rollback")}
                            </PgButton>
                        )}
                        <PgButton variant="tonal" color="primary" prependIcon="mdi-tune-variant" disabled={!gateway.value} onClick={() => void router.push({ name: "GatewayWizard", params: { id: gatewayId.value } })}>
                            {t("Wizard")}
                        </PgButton>
                    </ThemedView>
                </PageHeader>

                {notice.value && <PgAlert tone="info" dismissible onClose={() => (notice.value = null)}>{notice.value}</PgAlert>}

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : loading.value && !gateway.value ? (
                    <StateView loading />
                ) : gateway.value ? (
                    <>
                        {renderStatusBanner(gateway.value)}
                        {pendingVersion.value && (
                            <PgAlert tone="warning">
                                {`${t("Version")} v${pendingVersion.value.versionNumber} ${t("is waiting for checker approval.")}`}{" "}
                                <PgButton size="small" variant="text" onClick={() => void router.push({ name: "Approvals", query: { open: pendingVersion.value?.approvalRequestId ?? "" } })}>
                                    {t("Open approval")}
                                </PgButton>
                            </PgAlert>
                        )}
                        <SurfaceCard>
                            <MetricStrip items={metrics.value} />
                        </SurfaceCard>
                        <SegmentedTabs
                            modelValue={tab.value}
                            ariaLabel={t("Gateway sections")}
                            tabs={[
                                { value: "overview", label: t("Overview") },
                                { value: "versions", label: t("Versions"), count: (current.versions ?? []).length },
                                { value: "routes", label: t("Routes"), count: routes.value.length },
                                { value: "credentials", label: t("Credentials"), count: (current.credentialSets ?? []).length },
                                { value: "operations", label: t("Reconciliation & inquiries") },
                                { value: "logs", label: t("Wire logs & audit") },
                            ]}
                            onUpdate:modelValue={setTab}
                        />
                        {tab.value === "overview" && renderOverview(gateway.value)}
                        {tab.value === "versions" && renderVersions(gateway.value)}
                        {tab.value === "routes" && renderRoutes(gateway.value)}
                        {tab.value === "credentials" && renderCredentials(gateway.value)}
                        {tab.value === "operations" && renderOperations(gateway.value)}
                        {tab.value === "logs" && renderLogs(gateway.value)}
                    </>
                ) : null}
            </PgStack>

            <GatewayHealthDrawer
                gatewayId={healthDrawerOpen.value ? gatewayId.value : null}
                gatewayName={gateway.value ? `${gateway.value.name} (${gateway.value.code})` : ""}
                onClose={() => (healthDrawerOpen.value = false)}
            />

            <RouteHealthDrawer
                modelValue={routeHealthId.value !== null}
                routeId={routeHealthId.value}
                routeLabel={routeHealthLabel.value}
                onUpdate:modelValue={(open: boolean) => {
                    if (!open) routeHealthId.value = null;
                }}
                onChanged={() => void load()}
            />

            <SlideOverDrawer
                modelValue={selectedWireLog.value !== null}
                onUpdate:modelValue={(value: boolean) => {
                    if (!value) selectedWireLog.value = null;
                }}
                title={t("Wire log detail")}
                subtitle={selectedWireLog.value ? `${selectedWireLog.value.method} ${selectedWireLog.value.url}` : ""}
            >
                {selectedWireLog.value && (
                    <div style={{ display: "flex", flexDirection: "column", gap: "14px" }}>
                        <DescriptionList
                            items={[
                                { label: t("When"), value: formatWhen(selectedWireLog.value.createdAt) },
                                { label: t("Phase"), value: selectedWireLog.value.phase },
                                { label: t("Method"), value: selectedWireLog.value.method },
                                { label: t("URL"), value: selectedWireLog.value.url },
                                {
                                    label: t("Provider"),
                                    value:
                                        selectedWireLog.value.providerSource || selectedWireLog.value.providerEnvironment ? (
                                            <PgProviderBadge
                                                providerSource={selectedWireLog.value.providerSource ?? undefined}
                                                providerEnvironment={selectedWireLog.value.providerEnvironment ?? undefined}
                                                executionPlane={sandboxMode.value ? "SANDBOX" : "LIVE"}
                                                showEnvironment={true}
                                                showPlane={true}
                                                size="sm"
                                            />
                                        ) : (
                                            "—"
                                        ),
                                },
                                { label: t("Status"), value: selectedWireLog.value.responseStatus === null || selectedWireLog.value.responseStatus === undefined ? "—" : String(selectedWireLog.value.responseStatus) },
                                { label: t("Latency"), value: selectedWireLog.value.latencyMs === null || selectedWireLog.value.latencyMs === undefined ? "—" : `${selectedWireLog.value.latencyMs} ms` },
                                { label: t("Error"), value: selectedWireLog.value.errorCode || "—" },
                            ]}
                        />
                        {selectedWireLog.value.requestHeadersJson !== undefined && selectedWireLog.value.requestHeadersJson !== null && (
                            <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                                <ThemedText type="defaultSemiBold" style={{ fontSize: "12px" }}>{t("Request headers")}</ThemedText>
                                <pre class="pg-code-block" style={{ margin: 0, whiteSpace: "pre-wrap", wordBreak: "break-word", maxHeight: "240px", overflow: "auto" }}>
                                    {JSON.stringify(selectedWireLog.value.requestHeadersJson, null, 2)}
                                </pre>
                            </div>
                        )}
                        {selectedWireLog.value.requestBodyRedacted && (
                            <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                                <ThemedText type="defaultSemiBold" style={{ fontSize: "12px" }}>{t("Request body")}</ThemedText>
                                <pre class="pg-code-block" style={{ margin: 0, whiteSpace: "pre-wrap", wordBreak: "break-word", maxHeight: "240px", overflow: "auto" }}>
                                    {selectedWireLog.value.requestBodyRedacted}
                                </pre>
                            </div>
                        )}
                        {selectedWireLog.value.responseHeadersJson !== undefined && selectedWireLog.value.responseHeadersJson !== null && (
                            <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                                <ThemedText type="defaultSemiBold" style={{ fontSize: "12px" }}>{t("Response headers")}</ThemedText>
                                <pre class="pg-code-block" style={{ margin: 0, whiteSpace: "pre-wrap", wordBreak: "break-word", maxHeight: "240px", overflow: "auto" }}>
                                    {JSON.stringify(selectedWireLog.value.responseHeadersJson, null, 2)}
                                </pre>
                            </div>
                        )}
                        {selectedWireLog.value.responseBodyRedacted && (
                            <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                                <ThemedText type="defaultSemiBold" style={{ fontSize: "12px" }}>{t("Response body")}</ThemedText>
                                <pre class="pg-code-block" style={{ margin: 0, whiteSpace: "pre-wrap", wordBreak: "break-word", maxHeight: "240px", overflow: "auto" }}>
                                    {selectedWireLog.value.responseBodyRedacted}
                                </pre>
                            </div>
                        )}
                    </div>
                )}
            </SlideOverDrawer>

            <FormModal
                modelValue={modal.value !== null}
                onUpdate:modelValue={(value: boolean) => {
                    if (!value) closeModal();
                }}
                title={modalTitle.value}
                size="md"
                onSubmit={() => void submitModal()}
                submitLabel={modalSubmitLabel.value}
                loading={modalSaving.value}
                errorMessage={modalError.value ?? ""}
                v-slots={{
                    footer: () => (
                        <>
                            <PgButton variant="outlined" disabled={modalSaving.value} onClick={closeModal}>
                                {t("Cancel")}
                            </PgButton>
                            <PgButton
                                color={modal.value === "retire" || modal.value === "suspend" || modal.value === "revoke" || modal.value === "override" && modalState.value !== "HEALTHY" ? "error" : "primary"}
                                variant="flat"
                                {...{ type: "submit" }}
                                loading={modalSaving.value}
                                disabled={!modalChecklistComplete.value}
                            >
                                {modalSubmitLabel.value}
                            </PgButton>
                        </>
                    ),
                }}
            >
                {(modal.value === "suspend" || modal.value === "resume" || modal.value === "retire") && (
                    <PgAlert tone={modal.value === "retire" ? "danger" : "warning"}>
                        {modal.value === "suspend" && t("Suspending blocks every route for this gateway. Rails with no other valid route stop showing to payers. In-flight payments keep their pinned route.")}
                        {modal.value === "resume" && t("Resuming restores the gateway to LIVE after a different checker approves this request.")}
                        {modal.value === "retire" && t("Retiring is permanent. Routes under this gateway stay blocked forever.")}
                    </PgAlert>
                )}
                {modal.value === "rollback" && (
                    <PgAlert tone="warning">
                        {t("Rollback changes the live version immediately after the target version passes the go-live gates.")}
                    </PgAlert>
                )}
                {modal.value === "suspend" && (
                    <FormField label={t("Reason code")}>
                        <PgAutocomplete
                            items={["PARTNER_OUTAGE", "SECURITY", "MAINTENANCE", "OTHER"]}
                            modelValue={modalReasonCode.value}
                            onUpdate:modelValue={(value: string | null) => (modalReasonCode.value = value ?? "")}
                        />
                    </FormField>
                )}
                {modal.value === "override" && (
                    <FormField label={t("Breaker state")} required>
                        <PgAutocomplete
                            items={[
                                { title: t("Open breaker (block all routes)"), value: "OPEN_BREAKER" },
                                { title: t("Degraded (canary only)"), value: "DEGRADED" },
                                { title: t("Healthy (needs approval)"), value: "HEALTHY" },
                            ]}
                            itemTitle="title"
                            itemValue="value"
                            modelValue={modalState.value}
                            onUpdate:modelValue={(value: string | null) => (modalState.value = (value ?? "OPEN_BREAKER") as "HEALTHY" | "DEGRADED" | "OPEN_BREAKER")}
                        />
                    </FormField>
                )}
                {modal.value === "rollback" && (
                    <FormField label={t("Target version")} required>
                        <PgAutocomplete
                            items={eligibleRollbackVersions.value.map((version) => ({
                                title: `v${version.versionNumber} · ${version.state}`,
                                value: version.id,
                            }))}
                            itemTitle="title"
                            itemValue="value"
                            modelValue={modalRollbackId.value}
                            onUpdate:modelValue={(value: string | null) => (modalRollbackId.value = value ?? "")}
                        />
                    </FormField>
                )}
                {modal.value === "revoke" && modalCredential.value && (
                    <PgAlert tone="warning">
                        {`${t("Revoking credential set for")} ${modalCredential.value.env} (${modalCredential.value.ownerType}) ${t("removes it from new payment routing.")}`}
                    </PgAlert>
                )}
                {modal.value === "override" && modalState.value === "HEALTHY" && (
                    <PgAlert tone="info">{t("Forcing HEALTHY requires a second checker and an expiry.")}</PgAlert>
                )}
                <FormField label={t("Reason")} required>
                    <PgTextarea
                        rows={3}
                        modelValue={modalReason.value}
                        onUpdate:modelValue={(value: string) => (modalReason.value = value)}
                    />
                </FormField>
                {renderChecks()}
            </FormModal>
        </ScreenContainer>
    );
});

export default GatewayDetailPage;
