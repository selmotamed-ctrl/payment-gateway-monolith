import { dc } from "@/utils/dc";
import { computed, ref, watch } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { useRoute, useRouter } from "vue-router";
import {PgAlert, PgButton, PgStack, PgAuthorityMatrix} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {ThemedText} from "@pg/ui";
import {StateView} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {MetricStrip, type MetricItem} from "@pg/ui";
import {DescriptionList, type DescriptionItem} from "@pg/ui";
import {MonoRef} from "@pg/ui";
import {statusTone} from "@pg/ui";
import { api } from "@/state/api";
import { user as currentUser } from "@/state/user";
import { areChecklistsVisible } from "@/constants/env";
import { showSnackBar } from "@/utils/snackBar";
import { maskEmail } from "@/utils/privacy";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { auditClientExport } from "@/utils/audit/clientExport";
import { UserAccessFields } from "@/components/users/UserAccessFields";
import {
    USER_EDIT_CHECKS,
    authorityKeys,
    buildUserAccessDraft,
    userAccessCapabilities,
    userAccessPayload,
    type UserAccessCapabilities,
    type UserAccessDraft,
} from "@/components/users/userAccess";

import {SurfaceCard, SurfaceCardText} from "@pg/ui";
import {MetaPill} from "@pg/ui";
import { describeAuditChange } from "@/utils/auditSummary";
import {FormChecklist} from "@pg/ui";
import {FormModal} from "@pg/ui";
import { xlsxUIPipeline } from "@/utils/xlsx";
import { authorityCatalog } from "@/api/roles";
import { localizeAuthorityCatalog } from "@/constants/i18n/roles";
const ACCESS_EXPORT_CHECKS = [
    { key: "USER_SCOPE_VERIFIED", label: "User and role scope verified" },
    { key: "ACCESS_HISTORY_REVIEWED", label: "Access and approval history reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

const RESEND_INVITATION_CHECKS = [
    { key: "IDENTITY_VERIFIED", label: "User identity verified" },
    { key: "INVITATION_EXPIRY_REVIEWED", label: "Invitation expiry and status reviewed" },
    { key: "DELIVERY_CHANNEL_CONFIRMED", label: "Delivery channel confirmed" },
] as const;

type UserDetail = {
    id: string;
    /** Optimistic-concurrency fingerprint (`baseVersion` on PATCH). */
    version: number;
    createdAt: string;
    updatedAt: string;
    merchantId: string | null;
    email: string;
    phone: string | null;
    role: string;
    authoritiesMap: unknown;
    assignedRoles?: { id: string; name: string; slug: string; isSystem?: boolean; status?: string; authorityCount?: number }[];
    directAuthorities?: string[];
    deniedAuthorities?: string[];
    effectiveAuthorities?: string[];
    authorityProvenance?: Record<string, { state: string; roles: string[] }>;
    sodWarnings?: { code: string; title: string; description: string; severity: string }[];
    appScopeIds: unknown;
    isMaker: boolean;
    isChecker: boolean;
    mfaRequired: boolean;
    passwordSet: boolean;
    invitationAccepted: boolean;
    status: string;
    invitedById: string | null;
    invitedByEmail: string | null;
    invitationExpiresAt: string | null;
    lastActivityAt: string | null;
    sessionsInvalidBefore?: string | null;
    academyProgressJson: unknown;
    capabilities?: UserAccessCapabilities;
};

type AuthenticationEvent = {
    id: string;
    createdAt: string;
    channel: string;
    purpose: string;
    status: string;
    consumedAt: string | null;
    lockedAt: string | null;
    expiresAt: string;
    ipMasked: string | null;
};

type ApprovalHistoryRow = {
    id: string;
    subjectType: string;
    subjectId: string;
    state: string;
    mode: string;
    makerUserId: string;
    checkerUserId: string | null;
    makerReason: string | null;
    rejectionReason: string | null;
    createdAt: string;
    updatedAt: string;
    expiresAt: string;
    maker: { id: string; email: string } | null;
    checker: { id: string; email: string } | null;
};

type PendingApproval = {
    id: string;
    subjectType: string;
    subjectId: string;
    state: string;
    mode: string;
    makerUserId: string;
    makerEmail: string;
    makerReason: string | null;
    createdAt: string;
    expiresAt: string | null;
};

type AuditRow = {
    id: string;
    createdAt: string;
    action: string;
    role: string;
    entityType: string;
    entityId: string;
    beforeJson: Record<string, unknown> | null;
    afterJson: Record<string, unknown> | null;
    approvalRequestId: string | null;
};

type AcademySummary = {
    lessons: number;
    labs: number;
    exams: number;
    badges: { id: string; track: string; expiresAt: string; expired: boolean }[];
    updatedAt?: string;
};

const isRec = (value: unknown): value is Record<string, unknown> => Boolean(value) && typeof value === "object" && !Array.isArray(value);

/** Reads the new `AcademyProgress` (schema 1); null / legacy rows show zeros. */
const summariseAcademy = (value: unknown): AcademySummary => {
    if (!isRec(value) || value.schema !== 1) return { lessons: 0, labs: 0, exams: 0, badges: [] };
    const labs = isRec(value.labs) ? Object.values(value.labs) : [];
    const exams = isRec(value.exams) ? Object.values(value.exams) : [];
    const badges = Array.isArray(value.badges) ? value.badges : [];
    const now = Date.now();
    return {
        lessons: isRec(value.lessons) ? Object.keys(value.lessons).length : 0,
        labs: labs.filter((lab) => isRec(lab) && Boolean(lab.passedAt)).length,
        exams: exams.filter((exam) => isRec(exam) && Boolean(exam.passedAt)).length,
        badges: badges.filter(isRec).map((badge) => ({
            id: String(badge.id ?? ""),
            track: String(badge.track ?? ""),
            expiresAt: String(badge.expiresAt ?? ""),
            expired: Date.parse(String(badge.expiresAt ?? "")) <= now,
        })),
        updatedAt: typeof value.updatedAt === "string" ? value.updatedAt : undefined,
    };
};

const formatDateTime = (value: string | null | undefined): string => {
    if (!value) return "—";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return "—";
    return new Intl.DateTimeFormat(undefined, {
        year: "numeric",
        month: "short",
        day: "2-digit",
        hour: "2-digit",
        minute: "2-digit",
    }).format(date);
};

const auditChangeSummary = (entry: { beforeJson?: unknown; afterJson?: unknown }): string =>
    describeAuditChange(entry.beforeJson, entry.afterJson);

const UserDetailPage = dc(() => {
    const { t, current } = useLocale();
    const route = useRoute();
    const router = useRouter();
    const user = ref<UserDetail | null>(null);
    const approvals = ref<ApprovalHistoryRow[]>([]);
    const pendingApproval = ref<PendingApproval | null>(null);
    const auditTrail = ref<AuditRow[]>([]);
    const auditSubjectTrail = ref<AuditRow[]>([]);
    const authenticationEvents = ref<AuthenticationEvent[]>([]);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const resendingInvitation = ref(false);
    const resendChecklist = ref<Record<string, boolean>>({});
    const showChecklists = areChecklistsVisible();
    const exportOpen = ref(false);
    const exportLoading = ref(false);
    const exportChecklist = ref<Record<string, boolean>>({});
    const matrixCatalogSource = ref<{ groups: any[]; authorities: any[] } | null>(null);
    const matrixCatalog = computed(() =>
        matrixCatalogSource.value
            ? localizeAuthorityCatalog(
                  matrixCatalogSource.value.groups,
                  current.value,
                  t,
                  matrixCatalogSource.value.authorities,
              )
            : [],
    );
    const accessDraft = ref<UserAccessDraft>({
        role: "OPERATOR",
        status: "ACTIVE",
        authorities: "",
        roleIds: [],
        directAuthorities: [],
        deniedAuthorities: [],
        isMaker: false,
        isChecker: false,
        mfaRequired: true,
    });
    const accessChecklist = ref<Record<string, boolean>>({});
    const savingAccess = ref(false);
    const accessError = ref<string | null>(null);
    const accessNotice = ref<string | null>(null);
    const exportChecklistComplete = computed(() => !showChecklists || ACCESS_EXPORT_CHECKS.every((check) => exportChecklist.value[check.key] === true));
    const resendChecklistComplete = computed(() => !showChecklists || RESEND_INVITATION_CHECKS.every((check) => resendChecklist.value[check.key] === true));
    const accessChecklistComplete = computed(
        () => !showChecklists || USER_EDIT_CHECKS.every((check) => accessChecklist.value[check.key] === true),
    );
    const pendingActivation = computed(() =>
        pendingApproval.value?.state === "PENDING_REVIEW" ? pendingApproval.value : null,
    );
    const capabilities = computed<UserAccessCapabilities>(
        () => user.value?.capabilities ?? userAccessCapabilities(currentUser.value?.userInfo?.authoritiesMap),
    );
    const canManage = computed(() => capabilities.value.manageAccess);
    const canAssignAccess = computed(() => Boolean(capabilities.value.manageAccess || capabilities.value.assignRoles));
    const canViewSecurity = computed(() => capabilities.value.viewSecurity);

    const userId = computed(() => String(route.params.id ?? ""));

    const exportAccessRecord = async () => {
        const entry = user.value;
        if (!entry || exportLoading.value) return;
        if (!exportChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all export checklist items before exporting") });
            return;
        }
        exportLoading.value = true;
        try {
            const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
            const rows: Array<[string, unknown]> = [
                ["user_id", entry.id],
                ["version", entry.version],
                ["email", entry.email],
                ["phone", entry.phone ?? ""],
                ["role", entry.role],
                ["status", entry.status],
                ["maker", entry.isMaker],
                ["checker", entry.isChecker],
                ["mfa_required", entry.mfaRequired],
                ["password_set", entry.passwordSet],
                ["invitation_accepted", entry.invitationAccepted],
                ["merchant_id", entry.merchantId ?? ""],
                ["invited_by", entry.invitedById ?? ""],
                ["invitation_expires", entry.invitationExpiresAt ?? ""],
                ["created_at", entry.createdAt],
                ["updated_at", entry.updatedAt],
                ["authorities", authorityList.value.join("; ")],
                ["approvals", approvals.value.length],
                ["audit_events", auditTrail.value.length],
                ["audit_subject_events", auditSubjectTrail.value.length],
                ["authentication_events", authenticationEvents.value.length],
            ];
            const lines = ["field,value", ...rows.map(([key, value]) => `${escape(key)},${escape(value)}`)];
            await xlsxUIPipeline.downloadXlsxFromCsvLines({ title: `admin-user-${entry.id}-${new Date().toISOString().slice(0, 10)}.xlsx`, lines });
            exportOpen.value = false;
            exportChecklist.value = {};
            void auditClientExport({
                surface: "USER_ACCESS_RECORD",
                entityType: "USER",
                entityId: entry.id,
                format: "XLSX",
                recordCount: 1,
                checklist: ACCESS_EXPORT_CHECKS.map((check) => check.key),
            });
            showSnackBar({ type: "success", message: t("Access record exported") });
        } catch (cause) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(cause) });
        } finally {
            exportLoading.value = false;
        }
    };

    const copyAccessSummary = async () => {
        const entry = user.value;
        if (!entry) return;
        const summary = {
            userId: entry.id,
            version: entry.version,
            email: maskEmail(entry.email),
            role: entry.role,
            status: entry.status,
            mfaRequired: entry.mfaRequired,
            passwordSet: entry.passwordSet,
            invitationAccepted: entry.invitationAccepted,
            maker: entry.isMaker,
            checker: entry.isChecker,
            authorities: authorityList.value,
            appScopeIds: Array.isArray(entry.appScopeIds) ? entry.appScopeIds : [],
            invitedById: entry.invitedById,
            createdAt: entry.createdAt,
            updatedAt: entry.updatedAt,
        };
        try {
            await navigator.clipboard.writeText(JSON.stringify(summary, null, 2));
            void auditClientExport({
                surface: "SUMMARY_COPY",
                entityType: "USER",
                entityId: entry.id,
                format: "COPY",
                recordCount: 1,
            });
            showSnackBar({ type: "success", message: t("Access summary copied") });
        } catch {
            showSnackBar({ type: "error", message: t("Could not copy to the clipboard") });
        }
    };

    const resendInvitation = async () => {
        if (!user.value || resendingInvitation.value || !canManage.value) return;
        if (!resendChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all invitation checklist items before resending") });
            return;
        }
        resendingInvitation.value = true;
        try {
            await api.post(urlsMap.userInvite(user.value.id), {
                checklist: RESEND_INVITATION_CHECKS.filter((check) => resendChecklist.value[check.key]).map((check) => check.key),
            });
            resendChecklist.value = {};
            showSnackBar({ type: "success", message: t("Invitation sent") });
            await load();
        } catch (resendError) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(resendError) });
        } finally {
            resendingInvitation.value = false;
        }
    };

    const load = async () => {
        loading.value = true;
        error.value = null;
        accessError.value = null;
        try {
            const response = await api.get(urlsMap.userDetail(userId.value));
            const payload = response.data?.data ?? response.data ?? {};
            const entry = (payload.user ?? payload) as UserDetail;
            entry.capabilities = (payload.capabilities ?? entry.capabilities) as UserAccessCapabilities | undefined;
            user.value = entry;
            approvals.value = (payload.approvalHistory ?? []) as ApprovalHistoryRow[];
            pendingApproval.value = (payload.pendingApproval ?? null) as PendingApproval | null;
            auditTrail.value = (payload.auditTrail ?? []) as AuditRow[];
            auditSubjectTrail.value = (payload.auditSubjectTrail ?? []) as AuditRow[];
            authenticationEvents.value = (payload.authenticationEvents ?? []) as AuthenticationEvent[];
            accessDraft.value = buildUserAccessDraft(entry);
            accessChecklist.value = {};
            try {
                const catalog = await authorityCatalog();
                matrixCatalogSource.value = { groups: catalog.groups, authorities: catalog.authorities };
            } catch {
                matrixCatalogSource.value = null;
            }
        } catch (e) {
            error.value = extractApiErrorMessage(e);
            user.value = null;
        } finally {
            loading.value = false;
        }
    };

    watch(userId, () => void load());
    void load();

    const authorityList = computed(() => (user.value ? authorityKeys(user.value.authoritiesMap) : []));
    const academy = computed<AcademySummary>(() => summariseAcademy(user.value?.academyProgressJson));
    const lastActivityAt = computed<string | null>(() => {
        const values = [
            user.value?.lastActivityAt,
            auditTrail.value[0]?.createdAt,
            auditSubjectTrail.value[0]?.createdAt,
            authenticationEvents.value[0]?.createdAt,
        ].filter((value): value is string => Boolean(value));
        return values.length > 0 ? values.sort()[values.length - 1]! : null;
    });

    const requestActivation = async () => {
        const entry = user.value;
        if (!entry || savingAccess.value || !canManage.value || !entry.invitationAccepted) return;
        if (!accessChecklistComplete.value) {
            accessError.value = t("Complete all edit checklist items before saving");
            return;
        }
        savingAccess.value = true;
        accessError.value = null;
        accessNotice.value = null;
        try {
            const response = await api.patch(urlsMap.userDetail(entry.id), {
                status: "ACTIVE",
                reason: "activate an accepted staff invitation",
                checklist: USER_EDIT_CHECKS.filter((check) => accessChecklist.value[check.key]).map((check) => check.key),
                ...(Number.isSafeInteger(entry.version) && entry.version > 0 ? { baseVersion: entry.version } : {}),
            });
            accessNotice.value = response.status === 202
                ? t("Activation submitted for checker approval.")
                : t("User updated");
            showSnackBar({ type: response.status === 202 ? "primary" : "success", message: accessNotice.value });
            await load();
        } catch (cause) {
            accessError.value = extractApiErrorMessage(cause);
            showSnackBar({ type: "error", message: accessError.value });
        } finally {
            savingAccess.value = false;
        }
    };

    const saveAccess = async () => {
        const entry = user.value;
        if (!entry || savingAccess.value || !canAssignAccess.value) return;
        const checklist = USER_EDIT_CHECKS.filter((check) => accessChecklist.value[check.key]).map((check) => check.key);
        const reason = accessDraft.value.status !== entry.status
            ? "admin user status update from user profile"
            : accessDraft.value.mfaRequired !== entry.mfaRequired
              ? "admin user MFA requirement change from user profile"
              : "admin user access update from user profile";
        const { changes, payload } = userAccessPayload(entry, accessDraft.value, checklist, reason);
        if (!changes.changed) {
            accessNotice.value = t("No access changes to save.");
            return;
        }
        if (!accessChecklistComplete.value) {
            accessError.value = t("Complete all edit checklist items before saving");
            return;
        }
        savingAccess.value = true;
        accessError.value = null;
        accessNotice.value = null;
        try {
            const response = await api.patch(urlsMap.userDetail(entry.id), payload);
            accessNotice.value = response.status === 202
                ? t("Change submitted for checker approval.")
                : t("User updated");
            showSnackBar({ type: response.status === 202 ? "primary" : "success", message: accessNotice.value });
            await load();
        } catch (cause) {
            const conflict = (cause as { response?: { status?: number } })?.response?.status === 409;
            accessError.value = conflict
                ? t("This user changed while you were editing. Reload and review the latest data before saving.")
                : extractApiErrorMessage(cause);
            showSnackBar({ type: conflict ? "warning" : "error", message: accessError.value });
        } finally {
            savingAccess.value = false;
        }
    };

    const accountItems = computed<DescriptionItem[]>(() => {
        const entry = user.value;
        if (!entry) return [];
        return [
            { label: t("User ID"), value: <MonoRef value={entry.id} /> },
            { label: t("Version"), value: entry.version === undefined ? "—" : `v${entry.version}` },
            { label: t("Email"), value: entry.email },
            { label: t("Phone"), value: entry.phone ?? "—" },
            { label: t("Role"), value: entry.role },
            { label: t("Status"), value: entry.status },
            { label: t("Maker"), value: entry.isMaker ? t("Yes") : t("No") },
            { label: t("Checker"), value: entry.isChecker ? t("Yes") : t("No") },
            { label: t("MFA required"), value: entry.mfaRequired ? t("Yes") : t("No") },
            { label: t("Invitation"), value: entry.invitationAccepted ? t("Accepted") : t("Invitation sent") },
            { label: t("Password"), value: entry.passwordSet ? t("Password set") : t("Password not set") },
        ];
    });

    const lifecycleItems = computed<DescriptionItem[]>(() => {
        const entry = user.value;
        if (!entry) return [];
        const items: DescriptionItem[] = [
            { label: t("Created"), value: formatDateTime(entry.createdAt) },
            { label: t("Updated"), value: formatDateTime(entry.updatedAt) },
            {
                label: t("Invited by"),
                value: entry.invitedByEmail ?? (entry.invitedById ? <MonoRef value={entry.invitedById} /> : "—"),
            },
            { label: t("Invitation expires"), value: formatDateTime(entry.invitationExpiresAt) },
            { label: t("Last activity"), value: formatDateTime(entry.lastActivityAt) },
            { label: t("Merchant scope"), value: entry.merchantId ? <MonoRef value={entry.merchantId} /> : "—" },
            { label: t("Application scopes"), value: Array.isArray(entry.appScopeIds) ? entry.appScopeIds.join(", ") : "—" },
        ];
        if (canViewSecurity.value) {
            items.push({ label: t("Sessions invalidated before"), value: formatDateTime(entry.sessionsInvalidBefore) });
        }
        return items;
    });

    const metricItems = computed<MetricItem[]>(() => {
        const items: MetricItem[] = [
            { key: "authorities", label: t("Authorities"), value: String(authorityList.value.length) },
            { key: "audit", label: t("Audit events"), value: String(auditTrail.value.length + auditSubjectTrail.value.length) },
            { key: "academy", label: t("Academy lessons"), value: String(academy.value.lessons) },
        ];
        if (capabilities.value.viewApprovals) {
            items.splice(1, 0, { key: "approvals", label: t("Approvals"), value: String(approvals.value.length) });
        }
        if (canViewSecurity.value) {
            items.splice(2, 0, {
                key: "authentication",
                label: t("Authentication events"),
                value: String(authenticationEvents.value.length),
            });
        }
        return items;
    });

    const auditList = (rows: AuditRow[], emptyMessage: string) => (
        <>
            {rows.length === 0 && <ThemedText style={{ fontSize: "12px", opacity: 0.6 }}>{emptyMessage}</ThemedText>}
            {rows.map((event) => {
                const change = auditChangeSummary(event);
                return (
                    <ThemedView key={event.id} style={{ display: "flex", flexDirection: "column", gap: "3px", padding: "8px 10px", borderRadius: "var(--pg-radius-sm)", border: "1px solid var(--pg-border-subtle)" }}>
                        <ThemedView style={{ flexDirection: "row", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
                            <ThemedText style={{ fontSize: "12px", fontWeight: 600, direction: "ltr" }}>{event.action.replaceAll("_", " ")}</ThemedText>
                            <StatusBadge status={event.role} toneOverride="info" showDot={false} />
                            <div style={{ flex: 1 }} />
                            <ThemedText style={{ fontSize: "10px", opacity: 0.55 }}>{formatDateTime(event.createdAt)}</ThemedText>
                        </ThemedView>
                        <ThemedView style={{ flexDirection: "row", gap: "6px", alignItems: "center", flexWrap: "wrap" }}>
                            <ThemedText style={{ fontSize: "11px", opacity: 0.65 }}>{event.entityType}</ThemedText>
                            <MonoRef value={event.entityId} truncate={18} />
                        </ThemedView>
                        {change && <ThemedText style={{ fontSize: "11px", opacity: 0.75, direction: "ltr" }}>{change}</ThemedText>}
                    </ThemedView>
                );
            })}
        </>
    );

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Admin User")} subtitle={t("Operator identity, authorities, and audited access history.")}>
                        <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                            <PgButton variant="text" prependIcon="mdi-arrow-left" onClick={() => void router.push({ name: "AdminUsers" })}>{t("Back to users")}</PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-content-copy" onClick={() => void copyAccessSummary()}>{t("Copy access summary")}</PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-download" loading={exportLoading.value} onClick={() => { exportChecklist.value = {}; exportOpen.value = true; }}>{t("Export access record")}</PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>{t("Refresh")}</PgButton>
                        </ThemedView>
                </PageHeader>

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : loading.value ? (
                    <StateView loading={true} />
                ) : user.value ? (
                    <>
                        <ThemedView style={{ flexDirection: "row", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                            <ThemedText type="defaultSemiBold" style={{ fontSize: "17px" }}>{user.value.email}</ThemedText>
                            <StatusBadge status={user.value.status} toneOverride={statusTone(user.value.status) === "error" ? "danger" : (statusTone(user.value.status) as any)} />
                            <StatusBadge status={user.value.role} label={user.value.role.replaceAll("_", " ")} toneOverride="info" showDot={false} />
                            {user.value.isMaker && <StatusBadge status="MAKER" label={t("Maker")} toneOverride="info" showDot={false} />}
                            {user.value.isChecker && <StatusBadge status="CHECKER" label={t("Checker")} toneOverride="neutral" showDot={false} />}
                        </ThemedView>

                        <MetricStrip items={metricItems.value} />

                        <SurfaceCard>
                            <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                <ThemedText type="defaultSemiBold" style={{ fontSize: "15px" }}>{t("Account")}</ThemedText>
                                <DescriptionList columns={2} items={accountItems.value} />
                                <ThemedText type="defaultSemiBold" style={{ fontSize: "15px", marginTop: "8px" }}>{t("Lifecycle")}</ThemedText>
                                <DescriptionList columns={2} items={lifecycleItems.value} />
                            </SurfaceCardText>
                        </SurfaceCard>

                        {canAssignAccess.value ? (
                            <SurfaceCard>
                                <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                    <ThemedText type="defaultSemiBold" style={{ fontSize: "16px" }}>{t("Access management")}</ThemedText>
                                    <PgAlert tone="info" density="compact">
                                        {t("Role, authority, maker/checker and MFA-disable changes are submitted for checker approval. Restrictive status changes and enabling MFA apply immediately.")}
                                    </PgAlert>
                                    <UserAccessFields
                                        modelValue={accessDraft.value}
                                        source={user.value}
                                        onUpdate:modelValue={(value: UserAccessDraft) => (accessDraft.value = value)}
                                        capabilities={capabilities.value}
                                        checklist={accessChecklist.value}
                                        onUpdate:checklist={(value: Record<string, boolean>) => (accessChecklist.value = value)}
                                        showChecklists={showChecklists}
                                        checklistComplete={accessChecklistComplete.value}
                                        incompleteMessage={t("Complete all edit checklist items before saving")}
                                    />
                                    {accessError.value && <PgAlert tone="danger" density="compact">{accessError.value}</PgAlert>}
                                    {accessNotice.value && <PgAlert tone="success" density="compact">{accessNotice.value}</PgAlert>}
                                    <ThemedView style={{ flexDirection: "row", justifyContent: "flex-end" }}>
                                        <PgButton
                                            color="primary"
                                            variant="flat"
                                            prependIcon="mdi-content-save-outline"
                                            loading={savingAccess.value}
                                            disabled={!accessChecklistComplete.value}
                                            onClick={() => void saveAccess()}
                                        >
                                            {t("Save access changes")}
                                        </PgButton>
                                    </ThemedView>
                                </SurfaceCardText>
                            </SurfaceCard>
                        ) : (
                            <PgAlert tone="info" density="compact">
                                {t("Your role can view this user but cannot change access.")}
                            </PgAlert>
                        )}

                        {user.value.status === "INVITED" && user.value.invitationAccepted && (
                            <SurfaceCard>
                                <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                    <ThemedText type="defaultSemiBold" style={{ fontSize: "15px" }}>
                                        {pendingActivation.value ? t("Activation already requested") : t("Invitation accepted")}
                                    </ThemedText>
                                    {pendingActivation.value ? (
                                        <>
                                            <PgAlert tone="info" density="compact">
                                                {t("An activation request is already waiting for a different security administrator.")}
                                                {" "}
                                                {pendingActivation.value.makerEmail} · {formatDateTime(pendingActivation.value.createdAt)}
                                            </PgAlert>
                                            <PgButton
                                                size="small"
                                                variant="tonal"
                                                prependIcon="mdi-file-compare"
                                                onClick={() => void router.push({ name: "Approvals", query: { open: pendingActivation.value?.id ?? "" } })}
                                            >
                                                {t("Open approval")}
                                            </PgButton>
                                        </>
                                    ) : (
                                        <>
                                            <PgAlert tone="info" density="compact">
                                                {t("The invitee set a password. A different security administrator must approve activation.")}
                                            </PgAlert>
                                            {canManage.value && (
                                                <>
                                                    <FormChecklist
                                                        checks={[...USER_EDIT_CHECKS]}
                                                        modelValue={accessChecklist.value}
                                                        onUpdate:modelValue={(value: Record<string, boolean>) => (accessChecklist.value = value)}
                                                        show={showChecklists}
                                                        title={t("Activation checklist")}
                                                        complete={accessChecklistComplete.value}
                                                        incompleteMessage={t("Complete all edit checklist items before saving")}
                                                    />
                                                    <PgButton size="small" color="primary" variant="flat" loading={savingAccess.value} disabled={!accessChecklistComplete.value} onClick={() => void requestActivation()}>
                                                        {t("Request activation")}
                                                    </PgButton>
                                                </>
                                            )}
                                        </>
                                    )}
                                </SurfaceCardText>
                            </SurfaceCard>
                        )}

                        {user.value.status === "INVITED" && !user.value.invitationAccepted && canManage.value && (
                            <SurfaceCard>
                                <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                    <ThemedText type="defaultSemiBold" style={{ fontSize: "15px" }}>{t("Pending invitation")}</ThemedText>
                                    <PgAlert tone="warning" density="compact">{t("The invitee has not set a password yet. Re-issuing the invitation discards any earlier credential and sends a new single-use code.")}</PgAlert>
                                    <FormChecklist
                                        checks={[...RESEND_INVITATION_CHECKS]}
                                        modelValue={resendChecklist.value}
                                        onUpdate:modelValue={(value: Record<string, boolean>) => (resendChecklist.value = value)}
                                        show={showChecklists}
                                        title={t("Resend invitation checklist")}
                                        complete={resendChecklistComplete.value}
                                        incompleteMessage={t("Complete all invitation checklist items before resending")}
                                    />
                                    <PgButton size="small" variant="outlined" loading={resendingInvitation.value} disabled={!resendChecklistComplete.value} onClick={() => void resendInvitation()}>
                                        {t("Resend invitation")}
                                    </PgButton>
                                </SurfaceCardText>
                            </SurfaceCard>
                        )}

                        <SurfaceCard>
                            <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                <ThemedText type="defaultSemiBold" style={{ fontSize: "16px" }}>{t("Authorities")}</ThemedText>
                                {user.value && matrixCatalog.value.length > 0 ? (
                                    <PgAuthorityMatrix
                                        catalog={matrixCatalog.value}
                                        mode="user"
                                        modelValue={user.value.directAuthorities || []}
                                        denied={user.value.deniedAuthorities || []}
                                        inherited={Object.fromEntries(
                                            Object.entries(user.value.authorityProvenance || {})
                                                .filter(([, entry]) => (entry.roles || []).length > 0)
                                                .map(([key, entry]) => [key, (entry.roles || []).map((name, index) => ({ roleId: `${key}-${index}`, roleName: name }))]),
                                        )}
                                        baseline={user.value.effectiveAuthorities || authorityList.value}
                                        baselineDenied={user.value.deniedAuthorities || []}
                                        readonly
                                        density="compact"
                                        showTechnicalKeys
                                    />
                                ) : (
                                    <>
                                        {authorityList.value.length === 0 && <ThemedText style={{ fontSize: "12px", opacity: 0.6 }}>{t("No authorities assigned.")}</ThemedText>}
                                        <ThemedView style={{ flexDirection: "row", gap: "6px", flexWrap: "wrap" }}>
                                            {authorityList.value.map((key) => (
                                                <MetaPill key={key} size="x-small" variant="tonal" style={{ direction: "ltr" }}>{key}</MetaPill>
                                            ))}
                                        </ThemedView>
                                    </>
                                )}
                            </SurfaceCardText>
                        </SurfaceCard>

                        {capabilities.value.viewApprovals && (
                        <SurfaceCard>
                            <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                <ThemedView style={{ flexDirection: "row", alignItems: "center", gap: "8px" }}>
                                    <ThemedText type="defaultSemiBold" style={{ fontSize: "16px", flex: 1 }}>{t("Recent approvals")}</ThemedText>
                                    <MetaPill size="x-small" variant="tonal">{approvals.value.length}</MetaPill>
                                </ThemedView>
                                {approvals.value.length === 0 && <ThemedText style={{ fontSize: "12px", opacity: 0.6 }}>{t("No approval activity.")}</ThemedText>}
                                {approvals.value.map((approval) => (
                                    <ThemedView key={approval.id} style={{ display: "flex", flexDirection: "column", gap: "3px", padding: "8px 10px", borderRadius: "var(--pg-radius-sm)", border: "1px solid var(--pg-border-subtle)" }}>
                                        <ThemedView style={{ flexDirection: "row", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
                                            <ThemedText style={{ fontSize: "12px", fontWeight: 600, direction: "ltr" }}>{approval.subjectType}</ThemedText>
                                            <StatusBadge status={approval.state} toneOverride={statusTone(approval.state) === "error" ? "danger" : (statusTone(approval.state) as any)} showDot={false} />
                                            <MetaPill size="x-small" variant="tonal">{approval.mode}</MetaPill>
                                            <PgButton size="x-small" variant="text" onClick={() => void router.push({ name: "Approvals", query: { open: approval.id } })}>{t("Open")}</PgButton>
                                            <div style={{ flex: 1 }} />
                                            <ThemedText style={{ fontSize: "10px", opacity: 0.55 }}>{formatDateTime(approval.createdAt)}</ThemedText>
                                        </ThemedView>
                                        <ThemedText style={{ fontSize: "11px", opacity: 0.65 }}>
                                            {approval.maker?.email ?? approval.makerUserId} → {approval.checker?.email ?? approval.checkerUserId ?? "—"}
                                        </ThemedText>
                                    </ThemedView>
                                ))}
                            </SurfaceCardText>
                        </SurfaceCard>
                        )}

                        <SurfaceCard>
                            <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                <ThemedText type="defaultSemiBold" style={{ fontSize: "16px" }}>{t("Academy progress")}</ThemedText>
                                <ThemedView style={{ flexDirection: "row", gap: "6px", flexWrap: "wrap" }}>
                                    <MetaPill size="x-small" variant="tonal" color="info">{academy.value.lessons} {t("lessons")}</MetaPill>
                                    <MetaPill size="x-small" variant="tonal" color="success">{academy.value.labs} {t("labs passed")}</MetaPill>
                                    <MetaPill size="x-small" variant="tonal" color="warning">{academy.value.exams} {t("exams passed")}</MetaPill>
                                    <MetaPill size="x-small" variant="tonal" color="primary">{academy.value.badges.length} {t("badges")}</MetaPill>
                                </ThemedView>
                                {academy.value.badges.length > 0 && (
                                    <ThemedView style={{ flexDirection: "row", gap: "6px", flexWrap: "wrap" }}>
                                        {academy.value.badges.map((badge) => (
                                            <MetaPill key={badge.id} size="x-small" variant="tonal" color={badge.expired ? "error" : "primary"}>
                                                {badge.track} · {badge.expired ? `✕ ${t("expired")}` : t("valid until")} {formatDateTime(badge.expiresAt)}
                                            </MetaPill>
                                        ))}
                                    </ThemedView>
                                )}
                                <ThemedText style={{ fontSize: "11px", opacity: 0.55 }}>{t("Last academy update")}: {formatDateTime(academy.value.updatedAt)}</ThemedText>
                            </SurfaceCardText>
                        </SurfaceCard>

                        {canViewSecurity.value ? (
                            <>
                                <SurfaceCard>
                                    <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                        <ThemedText type="defaultSemiBold" style={{ fontSize: "16px" }}>{t("Actions by this user")}</ThemedText>
                                        <ThemedText style={{ fontSize: "12px", opacity: 0.6 }}>{t("Last 50 audit events performed by this user.")}</ThemedText>
                                        {auditList(auditTrail.value, t("No audit events recorded yet."))}
                                    </SurfaceCardText>
                                </SurfaceCard>

                                <SurfaceCard>
                                    <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                        <ThemedText type="defaultSemiBold" style={{ fontSize: "16px" }}>{t("Changes to this user")}</ThemedText>
                                        <ThemedText style={{ fontSize: "12px", opacity: 0.6 }}>{t("Last 50 audit events where this user is the subject.")}</ThemedText>
                                        {auditList(auditSubjectTrail.value, t("No changes recorded for this user yet."))}
                                    </SurfaceCardText>
                                </SurfaceCard>

                                <SurfaceCard>
                                    <SurfaceCardText style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                        <ThemedText type="defaultSemiBold" style={{ fontSize: "16px" }}>{t("Authentication events")}</ThemedText>
                                        <ThemedText style={{ fontSize: "12px", opacity: 0.6 }}>{t("Recent sign-in MFA challenges issued for this user.")}</ThemedText>
                                        {authenticationEvents.value.length === 0 && (
                                            <ThemedText style={{ fontSize: "12px", opacity: 0.6 }}>{t("No authentication events recorded yet.")}</ThemedText>
                                        )}
                                        {authenticationEvents.value.map((event) => (
                                            <ThemedView key={event.id} style={{ display: "flex", flexDirection: "column", gap: "3px", padding: "8px 10px", borderRadius: "var(--pg-radius-sm)", border: "1px solid var(--pg-border-subtle)" }}>
                                                <ThemedView style={{ flexDirection: "row", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
                                                    <ThemedText style={{ fontSize: "12px", fontWeight: 600 }}>{event.channel} · {event.purpose.replaceAll("_", " ")}</ThemedText>
                                                    <StatusBadge status={event.status} showDot={false} />
                                                    <div style={{ flex: 1 }} />
                                                    <ThemedText style={{ fontSize: "10px", opacity: 0.55 }}>{formatDateTime(event.createdAt)}</ThemedText>
                                                </ThemedView>
                                                <ThemedText style={{ fontSize: "11px", opacity: 0.65, direction: "ltr" }}>
                                                    {event.ipMasked ?? "—"} · {t("expires")} {formatDateTime(event.expiresAt)}
                                                </ThemedText>
                                            </ThemedView>
                                        ))}
                                    </SurfaceCardText>
                                </SurfaceCard>
                            </>
                        ) : (
                            <PgAlert tone="info" density="compact">
                                {t("Security history is hidden for your role.")}
                            </PgAlert>
                        )}
                    </>
                ) : null}
            </PgStack>
            <FormModal
                modelValue={exportOpen.value}
                onUpdate:modelValue={(value: boolean) => (exportOpen.value = value)}
                title={t("Export admin user access record")}
                size="md"
                loading={exportLoading.value}
                submitLabel={t("Export")}
                onSubmit={() => void exportAccessRecord()}
            >
                <FormChecklist
                    checks={[...ACCESS_EXPORT_CHECKS]}
                    modelValue={exportChecklist.value}
                    onUpdate:modelValue={(value: Record<string, boolean>) => (exportChecklist.value = value)}
                    show={showChecklists}
                    title={t("Access export checklist")}
                    complete={exportChecklistComplete.value}
                    incompleteMessage={t("Complete all export checklist items before exporting")}
                />
            </FormModal>
        </ScreenContainer>
    );
});

export default UserDetailPage;
