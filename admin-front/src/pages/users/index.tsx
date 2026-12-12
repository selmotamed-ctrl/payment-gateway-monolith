import { dc } from "@/utils/dc";
import { computed, onMounted, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { useTheme } from "@/utils/vuetify-compat";
import { areChecklistsVisible } from "@/constants/env";
import { useRoute, useRouter } from "vue-router";
import {PgAlert, PgButton, PgCheckbox, PgAutocomplete, PgTextField, PgStack, PgAuthorityMatrix, PgIcon, PgMetricStrip, PgMenu} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {ThemedText} from "@pg/ui";
import {StateView} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import type { MetricItem } from "@pg/ui";
import {MonoRef} from "@pg/ui";
import {DescriptionList} from "@pg/ui";
import {statusTone} from "@pg/ui";
import {ApiTable} from "@pg/ui";
import {TableRowActions} from "@pg/ui";
import {TableFilters} from "@pg/ui";
import {buildFilterQuery, type FilterValues} from "@pg/ui";
import { tableRegistry } from "@/tables/tableRegistry";
import type { TableHeader } from "@pg/ui";
import { api } from "@/state/api";
import { user as currentUser } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { xlsxUIPipeline } from "@/utils/xlsx";
import { ADMIN_ROLES } from "@/utils/authorities";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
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
import { userPrimaryMetricItems, userSecondaryMetricItems, type UserSummary } from "@/pages/users/metrics";
import { loadRoles, authorityCatalog, type Role, type AuthorityCatalog } from "@/api/roles";
import { localizeAuthorityCatalog } from "@/constants/i18n/roles";

import {FormModal} from "@pg/ui";
import {FormField} from "@pg/ui";
import {FormChecklist} from "@pg/ui";
import {MetaPill} from "@pg/ui";
import {SectionFields} from "@pg/ui";
type UserRow = {
    id: string;
    /** Optimistic-concurrency fingerprint (`baseVersion` on PATCH). */
    version: number;
    email: string;
    phone: string | null;
    role: string;
    merchantId: string | null;
    authoritiesMap: unknown;
    assignedRoles?: { id: string; name: string; slug?: string; isSystem?: boolean; status?: string; authorityCount?: number }[];
    directAuthorities?: string[];
    deniedAuthorities?: string[];
    effectiveAuthorities?: string[];
    status: string;
    isMaker: boolean;
    isChecker: boolean;
    mfaRequired: boolean;
    passwordSet: boolean;
    invitationAccepted: boolean;
    invitationExpiresAt: string | null;
    createdAt: string;
    updatedAt: string;
};

type UserDetail = UserRow & {
    invitedById: string | null;
    invitedByEmail: string | null;
    lastActivityAt: string | null;
    academyProgressJson: unknown;
    capabilities?: UserAccessCapabilities;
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

const SUMMARY_EXPORT_CHECKS = [
    { key: "ACCESS_SCOPE_VERIFIED", label: "Access scope verified" },
    { key: "ROLE_STATUS_REVIEWED", label: "Role and status breakdown reviewed" },
    { key: "MAKER_CHECKER_REVIEWED", label: "Maker/checker coverage reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

const BULK_STATUS_CHECKS = [
    { key: "SELECTION_REVIEWED", label: "Selected users reviewed" },
    { key: "STATUS_IMPACT_REVIEWED", label: "Status impact reviewed" },
    { key: "NOTIFICATION_PLANNED", label: "User notification planned" },
    { key: "AUTHORITY_CONFIRMED", label: "Authority to change status confirmed" },
] as const;

const INVITE_RESEND_CHECKS = [
    { key: "IDENTITY_VERIFIED", label: "User identity verified" },
    { key: "INVITATION_EXPIRY_REVIEWED", label: "Invitation expiry and status reviewed" },
    { key: "DELIVERY_CHANNEL_CONFIRMED", label: "Delivery channel confirmed" },
] as const;

const USER_EXPORT_CHECKS = [
    { key: "USER_SCOPE_REVIEWED", label: "Exported user scope reviewed" },
    { key: "ACCESS_DATA_REVIEWED", label: "Phone, role and authority data reviewed" },
    { key: "EXPORT_AUTHORITY_CONFIRMED", label: "Export authority confirmed" },
] as const;

const INVITE_CHECKS = [
    { key: "EMAIL_VERIFIED", label: "Email identity verified" },
    { key: "ROLE_SCOPE_CONFIRMED", label: "Role scope confirmed" },
    { key: "AUTHORITIES_REVIEWED", label: "Authorities reviewed" },
    { key: "MFA_REQUIREMENT_CONFIRMED", label: "MFA requirement confirmed" },
] as const;

const UsersPage = dc(() => {
    const { t, current } = useLocale();
    const theme = useTheme();
    const showChecklists = areChecklistsVisible();
    const toneColor = (tone: "error" | "warning"): string =>
        (theme.current.value.colors as Record<string, string>)[tone] ?? "";
    const route = useRoute();
    const router = useRouter();
    const roleFilterId = computed(() => (typeof route.query.roleId === "string" ? route.query.roleId.trim() : ""));
    const roleFilterLabel = computed(() => {
        if (!roleFilterId.value) return "";
        const found = roleOptions.value.find((entry) => entry.id === roleFilterId.value);
        return found ? `${found.name} (${found.slug})` : roleFilterId.value;
    });
    const clearRoleFilter = () => {
        const nextQuery = { ...route.query };
        delete nextQuery.roleId;
        void router.replace({ query: nextQuery }).then(() => refreshHook.value?.reset());
    };
    onMounted(() => {
        if (roleFilterId.value && roleOptions.value.length === 0) {
            void loadRoles().then((items) => (roleOptions.value = items)).catch(() => {});
        }
    });
    const rows = ref<UserRow[]>([]);
    const total = ref(0);
    const summary = ref<UserSummary | null>(null);
    const search = ref<string | null>(null);
    const filters = ref<FilterValues>({});
    const pageSize = ref(20);
    const exportLoading = ref(false);
    const userExportOpen = ref(false);
    const userExportChecklist = ref<Record<string, boolean>>({});
    const userExportChecklistComplete = computed(() => !showChecklists || USER_EXPORT_CHECKS.every((check) => userExportChecklist.value[check.key] === true));
    const summaryExportLoading = ref(false);
    const summaryExportOpen = ref(false);
    const summaryExportChecklist = ref<Record<string, boolean>>({});
    const selectedUsers = ref<Record<string, UserRow>>({});
    const bulkOpen = ref(false);
    const bulkStatus = ref("SUSPENDED");
    const bulkReason = ref("");
    const bulkLoading = ref(false);
    const bulkError = ref<string | null>(null);
    const bulkStatusChecklist = ref<Record<string, boolean>>({});
    const refreshHook = ref<{
        reset: () => void;
        refresh: (props: { queryParams?: Record<string, unknown>; nextSkip?: number }) => Promise<void>;
        refreshAsIs: () => void;
    } | null>(null);
    let filterTimer: ReturnType<typeof setTimeout> | undefined;

    const detailOpen = ref(false);
    const pendingApproval = ref<PendingApproval | null>(null);
    const detailLoading = ref(false);
    const detailError = ref<string | null>(null);
    const detail = ref<UserDetail | null>(null);
    const editForm = ref<UserAccessDraft>({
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
    const detailChecklist = ref<Record<string, boolean>>({});
    const saving = ref(false);
    const currentCapabilities = computed(() => userAccessCapabilities(currentUser.value?.userInfo?.authoritiesMap));
    const detailCapabilities = computed<UserAccessCapabilities>(
        () => detail.value?.capabilities ?? currentCapabilities.value,
    );
    const detailCanAssign = computed(() => Boolean(detailCapabilities.value.manageAccess || detailCapabilities.value.assignRoles));
    const canManageList = computed(() => currentCapabilities.value.manageAccess);

    const createOpen = ref(false);
    const inviteChecklist = ref<Record<string, boolean>>({});
    const creating = ref(false);
    const createError = ref<string | null>(null);
    const createForm = ref({
        email: "",
        fullName: "",
        role: "OPERATOR",
        authorities: "",
        roleIds: [] as string[],
        directAuthorities: [] as string[],
        deniedAuthorities: [] as string[],
    });
    const roleOptions = ref<Role[]>([]);
    const inviteCatalog = ref<AuthorityCatalog | null>(null);
    const inviteCatalogGroups = computed(() =>
        inviteCatalog.value
            ? localizeAuthorityCatalog(inviteCatalog.value.groups, current.value, t, inviteCatalog.value.authorities)
            : [],
    );
    const inviteInherited = computed(() => {
        const inherited: Record<string, { roleId: string; roleName: string }[]> = {};
        for (const role of roleOptions.value.filter((entry) => createForm.value.roleIds.includes(entry.id))) {
            for (const key of role.authorityKeys || []) {
                inherited[key] = [...(inherited[key] || []), { roleId: role.id, roleName: role.name }];
            }
        }
        return inherited;
    });

    const filterDefinitions = computed(() => tableRegistry.Users?.filters ?? []);
    const currentUserId = computed(() => String(currentUser.value?.userInfo?.id ?? ""));
    const selectedList = computed(() => Object.values(selectedUsers.value));
    const selectedCount = computed(() => selectedList.value.length);
    const selectableRows = computed(() => rows.value.filter((row) => row.id !== currentUserId.value));
    const allVisibleSelected = computed(
        () => selectableRows.value.length > 0 && selectableRows.value.every((row) => Boolean(selectedUsers.value[row.id])),
    );
    const someVisibleSelected = computed(
        () => selectableRows.value.some((row) => Boolean(selectedUsers.value[row.id])) && !allVisibleSelected.value,
    );
    const clearSelection = () => {
        selectedUsers.value = {};
    };
    const toggleRow = (row: UserRow, value: boolean | null) => {
        if (row.id === currentUserId.value) return;
        if (value) selectedUsers.value = { ...selectedUsers.value, [row.id]: row };
        else {
            const next = { ...selectedUsers.value };
            delete next[row.id];
            selectedUsers.value = next;
        }
    };
    const toggleVisible = (value: boolean | null) => {
        if (!value) {
            const next = { ...selectedUsers.value };
            for (const row of rows.value) delete next[row.id];
            selectedUsers.value = next;
            return;
        }
        const next = { ...selectedUsers.value };
        for (const row of selectableRows.value) next[row.id] = row;
        selectedUsers.value = next;
    };
    const openBulk = () => {
        if (selectedCount.value === 0) return;
        bulkStatus.value = "SUSPENDED";
        bulkReason.value = "";
        bulkError.value = null;
        bulkStatusChecklist.value = {};
        bulkOpen.value = true;
    };
    const bulkStatusChecklistComplete = computed(() => !showChecklists || BULK_STATUS_CHECKS.every((check) => bulkStatusChecklist.value[check.key] === true));

    const applyBulkStatus = async () => {
        if (selectedCount.value === 0 || bulkLoading.value) return;
        if (!bulkStatusChecklistComplete.value) {
            bulkError.value = t("Complete all status checklist items before applying");
            return;
        }
        bulkLoading.value = true;
        bulkError.value = null;
        const users = Object.values(selectedUsers.value);
        const checklist = BULK_STATUS_CHECKS.filter((check) => bulkStatusChecklist.value[check.key]).map((check) => check.key);
        const reason = bulkReason.value.trim() || "admin user status update from users console";
        try {
            // Send one PATCH per user with that row's own version. A bulk request cannot carry
            // per-user optimistic versions, and the direct route now resolves the user id.
            const results = await Promise.allSettled(
                users.map((row) =>
                    api.patch(urlsMap.userDetail(row.id), {
                        status: bulkStatus.value,
                        reason,
                        checklist,
                        ...(Number.isSafeInteger(row.version) && row.version > 0 ? { baseVersion: row.version } : {}),
                    }),
                ),
            );
            const applied = results.filter((entry) => entry.status === "fulfilled" && entry.value.status !== 202).length;
            const submitted = results.filter((entry) => entry.status === "fulfilled" && entry.value.status === 202).length;
            const failures = results
                .map((entry, index) => ({ entry, user: users[index]! }))
                .filter(({ entry }) => entry.status === "rejected");
            if (failures.length > 0) {
                const conflict = failures.some(
                    ({ entry }) =>
                        entry.status === "rejected" &&
                        (entry.reason as { response?: { status?: number } })?.response?.status === 409,
                );
                bulkError.value = conflict
                    ? t("One or more users changed while you were editing. Reload and review the latest data before saving.")
                    : extractApiErrorMessage((failures[0]!.entry as PromiseRejectedResult).reason);
                if (applied + submitted > 0) {
                    showSnackBar({
                        type: "warning",
                        message: `${t("Users updated")}: ${applied + submitted} · ${t("Failed")}: ${failures.length}`,
                    });
                }
                refreshAll();
                return;
            }
            showSnackBar({
                type: submitted > 0 ? "primary" : "success",
                message: submitted > 0
                    ? `${t("Status change submitted for checker approval.")} ${submitted}`
                    : `${t("Users updated")}: ${applied}`,
            });
            bulkOpen.value = false;
            clearSelection();
            refreshAll();
        } catch (e) {
            const conflict = (e as { response?: { status?: number } })?.response?.status === 409;
            bulkError.value = conflict
                ? t("This user changed while you were editing. Reload and review the latest data before saving.")
                : extractApiErrorMessage(e);
        } finally {
            bulkLoading.value = false;
        }
    };

    const loadSummary = async () => {
        try {
            const response = await api.get(urlsMap.usersSummary);
            const payload = response.data?.data ?? response.data ?? {};
            summary.value = (payload.summary ?? payload) as UserSummary;
        } catch {
            summary.value = null;
        }
    };

    void loadSummary();

    const summaryExportChecklistComplete = computed(() => !showChecklists || SUMMARY_EXPORT_CHECKS.every((check) => summaryExportChecklist.value[check.key] === true));

    const exportSummary = async () => {
        if (summaryExportLoading.value) return;
        if (!summaryExportChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all summary export checklist items before exporting") });
            return;
        }
        summaryExportLoading.value = true;
        try {
            const response = await api.get(urlsMap.usersSummaryExport, {
                params: { checklist: SUMMARY_EXPORT_CHECKS.filter((check) => summaryExportChecklist.value[check.key]).map((check) => check.key).join(",") },
            });
            const payload = response.data?.data ?? response.data ?? {};
            const snapshot = (payload.summary ?? payload) as UserSummary;
            const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
            const rows: Array<[string, unknown]> = [
                ["total", snapshot.total],
                ["active", snapshot.active],
                ["invited", snapshot.invited],
                ["activation_pending", snapshot.activationPending],
                ["suspended", snapshot.suspended],
                ["disabled", snapshot.disabled],
                ["makers", snapshot.makers],
                ["checkers", snapshot.checkers],
                ["four_eyes", snapshot.fourEyes],
            ];
            for (const [role, count] of Object.entries(snapshot.byRole ?? {})) rows.push([`role.${role}.count`, count]);
            for (const [status, count] of Object.entries(snapshot.byStatus ?? {})) rows.push([`status.${status}.count`, count]);
            const lines = ["metric,value", ...rows.map(([key, value]) => `${escape(key)},${escape(value)}`)];
            await xlsxUIPipeline.downloadXlsxFromCsvLines({
                title: `admin-user-summary-${new Date().toISOString().slice(0, 10)}.xlsx`,
                lines,
            });
            showSnackBar({ type: "success", message: t("Admin user summary exported") });
            summaryExportOpen.value = false;
            summaryExportChecklist.value = {};
        } catch (error) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(error) });
        } finally {
            summaryExportLoading.value = false;
        }
    };

    const primaryMetricItems = computed<MetricItem[]>(() =>
        summary.value ? userPrimaryMetricItems(summary.value, t) : [],
    );
    const secondaryMetricItems = computed<MetricItem[]>(() =>
        summary.value ? userSecondaryMetricItems(summary.value, t) : [],
    );

    const onFiltersChanged = (key: string, value: unknown) => {
        filters.value = { ...filters.value, [key]: value };
        if (filterTimer) clearTimeout(filterTimer);
        filterTimer = setTimeout(() => refreshHook.value?.reset(), 300);
    };

    const onFiltersCleared = () => {
        filters.value = {};
        refreshHook.value?.reset();
    };

    const exportExcel = async () => {
        if (exportLoading.value) return;
        if (!userExportChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all export checklist items before exporting") });
            return;
        }
        exportLoading.value = true;
        try {
            const response = await api.get(urlsMap.usersExport, {
                params: {
                    scope: "admin",
                    ...(search.value ? { search: search.value } : {}),
                    ...buildFilterQuery(filterDefinitions.value, filters.value),
                    checklist: USER_EXPORT_CHECKS.filter((check) => userExportChecklist.value[check.key]).map((check) => check.key).join(","),
                },
            });
            const payload = response.data?.data ?? response.data ?? {};
            const rowsData = (payload.users ?? []) as UserRow[];
            if (rowsData.length === 0) {
                showSnackBar({ type: "warning", message: t("No users match the current filters.") });
                return;
            }
            const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
            const columns = ["id", "email", "phone", "role", "status", "isMaker", "isChecker", "mfaRequired", "passwordSet", "invitationAccepted", "authorities", "version", "invitationExpiresAt", "createdAt", "updatedAt"];
            const lines = [
                columns.map(escape).join(","),
                ...rowsData.map((row) =>
                    [
                        row.id,
                        row.email,
                        row.phone ?? "",
                        row.role,
                        row.status,
                        row.isMaker,
                        row.isChecker,
                        row.mfaRequired,
                        row.passwordSet,
                        row.invitationAccepted,
                        authorityKeys(row.authoritiesMap).join(";"),
                        row.version,
                        row.invitationExpiresAt ?? "",
                        row.createdAt,
                        row.updatedAt,
                    ]
                        .map(escape)
                        .join(","),
                ),
            ];
            await xlsxUIPipeline.downloadXlsxFromCsvLines({
                title: `admin-users-${new Date().toISOString().slice(0, 10)}.xlsx`,
                lines,
            });
            userExportOpen.value = false;
            userExportChecklist.value = {};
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
        refreshHook.value?.refreshAsIs();
        void loadSummary();
    };

    const detailUserId = ref("");
    const loadDetail = async (id: string) => {
        detailUserId.value = id;
        resendChecklist.value = {};
        detailLoading.value = true;
        detailError.value = null;
        detail.value = null;
        try {
            const response = await api.get(urlsMap.userDetail(id));
            const payload = response.data?.data ?? response.data ?? {};
            const user = (payload.user ?? payload) as UserDetail;
            user.capabilities = (payload.capabilities ?? user.capabilities) as UserAccessCapabilities | undefined;
            detail.value = user;
            pendingApproval.value = (payload.pendingApproval ?? null) as PendingApproval | null;
            editForm.value = buildUserAccessDraft(user);
            detailChecklist.value = {};
        } catch (e) {
            detailError.value = extractApiErrorMessage(e);
        } finally {
            detailLoading.value = false;
        }
    };
    const openDetail = async (row: UserRow) => {
        detailOpen.value = true;
        await loadDetail(row.id);
    };

    const detailChecklistComplete = computed(() => !showChecklists || USER_EDIT_CHECKS.every((check) => detailChecklist.value[check.key] === true));
    const pendingActivation = computed(() =>
        pendingApproval.value?.state === "PENDING_REVIEW" ? pendingApproval.value : null,
    );

    const resendingInvitation = ref(false);
    const resendChecklist = ref<Record<string, boolean>>({});
    const resendChecklistComplete = computed(() => !showChecklists || INVITE_RESEND_CHECKS.every((check) => resendChecklist.value[check.key] === true));
    const resendInvitation = async () => {
        if (!detail.value || resendingInvitation.value) return;
        if (!resendChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all invitation checklist items before resending") });
            return;
        }
        resendingInvitation.value = true;
        try {
            await api.post(urlsMap.userInvite(detail.value.id), {
                checklist: INVITE_RESEND_CHECKS.filter((check) => resendChecklist.value[check.key]).map((check) => check.key),
            });
            showSnackBar({ type: "success", message: t("Invitation sent") });
            refreshAll();
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            resendingInvitation.value = false;
        }
    };

    const changesReason = (draft: UserAccessDraft, user: UserDetail): string => {
        if (draft.status !== user.status) return "admin user status update from users console";
        if (draft.mfaRequired !== user.mfaRequired) return "admin user MFA requirement change from users console";
        if (draft.isMaker !== user.isMaker || draft.isChecker !== user.isChecker) {
            return "admin user maker/checker change from users console";
        }
        return "admin user access update from users console";
    };

    const submitDetail = () => {
        if (detail.value && detailCanAssign.value) {
            void saveDetail();
            return;
        }
        detailOpen.value = false;
    };

    const requestActivation = async () => {
        const user = detail.value;
        if (!user || saving.value || !detailCapabilities.value.manageAccess) return;
        if (!detailChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all edit checklist items before saving") });
            return;
        }
        saving.value = true;
        detailError.value = null;
        try {
            const response = await api.patch(urlsMap.userDetail(user.id), {
                status: "ACTIVE",
                reason: "activate an accepted staff invitation",
                checklist: USER_EDIT_CHECKS.filter((check) => detailChecklist.value[check.key]).map((check) => check.key),
                ...(Number.isSafeInteger(user.version) && user.version > 0 ? { baseVersion: user.version } : {}),
            });
            showSnackBar({
                type: "primary",
                message: response.status === 202 ? t("Activation submitted for checker approval.") : t("User updated"),
            });
            detailOpen.value = false;
            refreshAll();
        } catch (e) {
            const message = extractApiErrorMessage(e);
            detailError.value = message;
            showSnackBar({ type: "error", message });
        } finally {
            saving.value = false;
        }
    };

    const saveDetail = async () => {
        const user = detail.value;
        if (!user || saving.value) return;
        if (!detailCanAssign.value) {
            detailOpen.value = false;
            return;
        }
        const checklist = USER_EDIT_CHECKS.filter((check) => detailChecklist.value[check.key]).map((check) => check.key);
        const { changes, payload } = userAccessPayload(
            user,
            editForm.value,
            checklist,
            changesReason(editForm.value, user),
        );
        if (!changes.changed) {
            detailOpen.value = false;
            return;
        }
        if (!detailChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all edit checklist items before saving") });
            return;
        }
        saving.value = true;
        detailError.value = null;
        try {
            // One PATCH carries every changed field plus the version this form was opened on.
            // The core computes the authoritative fingerprint and returns 409 when another
            // operator changed the user in the meantime (never silently overwriting).
            const response = await api.patch(urlsMap.userDetail(user.id), payload);
            const submitted = response.status === 202;
            showSnackBar({
                type: submitted ? "primary" : "success",
                message: submitted
                    ? t("Change submitted for checker approval.")
                    : t("User updated"),
            });
            detailOpen.value = false;
            refreshAll();
        } catch (e) {
            const conflict = (e as { response?: { status?: number } })?.response?.status === 409;
            const message = conflict
                ? t("This user changed while you were editing. Reload and review the latest data before saving.")
                : extractApiErrorMessage(e);
            detailError.value = message;
            showSnackBar({ type: conflict ? "warning" : "error", message });
        } finally {
            saving.value = false;
        }
    };

    const openCreate = async () => {
        createError.value = null;
        createForm.value = {
            email: "",
            fullName: "",
            role: "OPERATOR",
            authorities: "",
            roleIds: [],
            directAuthorities: [],
            deniedAuthorities: [],
        };
        inviteChecklist.value = {};
        createOpen.value = true;
        try {
            const [roles, catalog] = await Promise.all([loadRoles(), authorityCatalog()]);
            roleOptions.value = roles;
            inviteCatalog.value = catalog;
        } catch {
            roleOptions.value = [];
        }
    };

    const inviteChecklistComplete = computed(() => !showChecklists || INVITE_CHECKS.every((check) => inviteChecklist.value[check.key] === true));

    const createUser = async () => {
        if (creating.value) return;
        if (!inviteChecklistComplete.value) {
            createError.value = t("Complete all invite checklist items before inviting");
            return;
        }
        creating.value = true;
        createError.value = null;
        try {
            await api.post(urlsMap.usersList, {
                email: createForm.value.email.trim().toLowerCase(),
                fullName: createForm.value.fullName.trim() || createForm.value.email.split("@")[0],
                role: createForm.value.role,
                ...(createForm.value.roleIds.length > 0 ? { roleIds: createForm.value.roleIds } : {}),
                ...(createForm.value.directAuthorities.length > 0 ? { directAuthorities: createForm.value.directAuthorities } : {}),
                ...(createForm.value.deniedAuthorities.length > 0 ? { deniedAuthorities: createForm.value.deniedAuthorities } : {}),
                checklist: INVITE_CHECKS.filter((check) => inviteChecklist.value[check.key]).map((check) => check.key),
            });
            createOpen.value = false;
            showSnackBar({ type: "success", message: t("User invited") });
            refreshAll();
        } catch (e) {
            createError.value = extractApiErrorMessage(e);
        } finally {
            creating.value = false;
        }
    };

    const headers = computed<TableHeader<UserRow>[]>(() => {
        const selectColumn: TableHeader<UserRow> = {
            key: "select",
            label: "",
            sortable: false,
            headerCellStyle: { justifyContent: "center" },
            Header: () => (
                <span style={{ width: "28px", height: "40px", display: "inline-flex", alignItems: "center", justifyContent: "center" }}>
                    <PgCheckbox
                        modelValue={allVisibleSelected.value}
                        indeterminate={someVisibleSelected.value}
                        onUpdate:modelValue={(value: boolean | null) => toggleVisible(value)}
                        density="compact"
                        hideDetails
                        aria-label="Select all users on this page"
                    />
                </span>
            ),
            Value: ({ row }: { row: UserRow }) => (
                <ThemedView style={{ width: "28px", height: "40px", alignItems: "center", justifyContent: "center" }}>
                    <PgCheckbox
                        modelValue={Boolean(selectedUsers.value[row.id])}
                        onUpdate:modelValue={(value: boolean | null) => toggleRow(row, value)}
                        disabled={row.id === currentUserId.value}
                        density="compact"
                        hideDetails
                        aria-label={`Select user ${row.email}`}
                    />
                </ThemedView>
            ),
        };
        return [
        ...(canManageList.value ? [selectColumn] : []),
        {
            key: "user",
            label: "User",
            sortKey: "email",
            value: (row) => `${row.email} ${row.phone ?? ""}`,
            Value: ({ row }: { row: UserRow }) => (
                <ThemedView style={{ gap: "2px" }}>
                    <ThemedText style={{ fontSize: "12px", fontWeight: 600 }}>{row.email}</ThemedText>
                    <ThemedText style={{ fontSize: "10px", opacity: 0.55 }}>
                        {row.phone ?? t("No phone")}
                        {row.isMaker ? ` · ${t("maker")}` : ""}
                        {row.isChecker ? ` · ${t("checker")}` : ""}
                    </ThemedText>
                </ThemedView>
            ),
        },
        {
            key: "role",
            label: "Role",
            sortKey: "role",
            value: (row) => row.role,
            Value: ({ row }: { row: UserRow }) => <StatusBadge status={row.role} label={row.role.replaceAll("_", " ")} toneOverride="info" showDot={false} />,
        },
        {
            key: "status",
            label: "Status",
            sortKey: "status",
            value: (row) => row.status,
            Value: ({ row }: { row: UserRow }) => <StatusBadge status={row.status} toneOverride={statusTone(row.status) === "error" ? "danger" : (statusTone(row.status) as any)} />,
        },
        {
            key: "invitation",
            label: "Invitation",
            value: (row) => (row.status === "INVITED" ? (row.invitationAccepted ? "Accepted" : "Sent") : ""),
            Value: ({ row }: { row: UserRow }) =>
                row.status === "INVITED" ? (
                    <ThemedView style={{ gap: "2px" }}>
                        <StatusBadge
                            status={row.invitationAccepted ? "ACCEPTED" : "SENT"}
                            label={row.invitationAccepted ? t("Accepted") : t("Invitation sent")}
                            toneOverride={row.invitationAccepted ? "success" : "warning"}
                            showDot={false}
                        />
                        {row.invitationAccepted && (
                            <ThemedText style={{ fontSize: "10px", opacity: 0.6 }}>{t("Awaiting activation")}</ThemedText>
                        )}
                    </ThemedView>
                ) : (
                    <ThemedText style={{ fontSize: "11px", opacity: 0.55 }}>—</ThemedText>
                ),
        },
        {
            key: "access",
            label: "Access",
            value: (row) =>
                `${(row.assignedRoles ?? []).map((role) => role.name).join(", ")} +${row.directAuthorities?.length ?? 0}/-${row.deniedAuthorities?.length ?? 0}`,
            Value: ({ row }: { row: UserRow }) => {
                const assigned = row.assignedRoles ?? [];
                const direct = row.directAuthorities?.length ?? 0;
                const denied = row.deniedAuthorities?.length ?? 0;
                return (
                    <ThemedView style={{ gap: "3px", maxWidth: "280px" }}>
                        {assigned.length === 0 ? (
                            <ThemedText style={{ fontSize: "11px", opacity: 0.55 }}>{t("No assigned roles")}</ThemedText>
                        ) : (
                            <ThemedView style={{ flexDirection: "row", gap: "3px", flexWrap: "wrap" }}>
                                {assigned.slice(0, 3).map((role) => (
                                    <MetaPill key={role.id} size="x-small" variant="tonal">
                                        {role.name}
                                    </MetaPill>
                                ))}
                                {assigned.length > 3 ? <MetaPill size="x-small">{`+${assigned.length - 3}`}</MetaPill> : null}
                            </ThemedView>
                        )}
                        {direct > 0 || denied > 0 ? (
                            <ThemedText style={{ fontSize: "10px", opacity: 0.65 }}>
                                {`+${direct} ${t("direct")} · −${denied} ${t("denied")}`}
                            </ThemedText>
                        ) : null}
                    </ThemedView>
                );
            },
        },
        {
            key: "authorities",
            label: "Authorities",
            value: (row) => String(authorityKeys(row.authoritiesMap).length),
            Value: ({ row }: { row: UserRow }) => {
                const keys = row.effectiveAuthorities ?? authorityKeys(row.authoritiesMap);
                const roleCount = row.assignedRoles?.length ?? 0;
                const directCount = row.directAuthorities?.length ?? 0;
                const deniedCount = row.deniedAuthorities?.length ?? 0;
                return (
                    <ThemedView style={{ gap: "3px" }}>
                        <ThemedText style={{ fontSize: "12px", fontWeight: 600 }}>
                            {keys.length}
                            {roleCount > 0 ? ` · ${roleCount} ${t("Roles")}` : ""}
                            {directCount > 0 ? ` · +${directCount}` : ""}
                            {deniedCount > 0 ? ` · -${deniedCount}` : ""}
                        </ThemedText>
                        {row.assignedRoles && row.assignedRoles.length > 0 ? (
                            <ThemedView style={{ flexDirection: "row", gap: "4px", flexWrap: "wrap", maxWidth: "280px" }}>
                                {row.assignedRoles.slice(0, 2).map((role) => (
                                    <MetaPill key={role.id} size="x-small" variant="tonal">{role.name}</MetaPill>
                                ))}
                                {row.assignedRoles.length > 2 ? (
                                    <MetaPill size="x-small" variant="tonal">{`+${row.assignedRoles.length - 2}`}</MetaPill>
                                ) : null}
                            </ThemedView>
                        ) : (
                            <ThemedText style={{ fontSize: "10px", opacity: 0.55, maxWidth: "260px" }}>
                                {keys.slice(0, 3).join(", ")}
                                {keys.length > 3 ? ` +${keys.length - 3}` : ""}
                            </ThemedText>
                        )}
                    </ThemedView>
                );
            },
        },
        {
            key: "mfa",
            label: "MFA",
            value: (row) => (row.mfaRequired ? "Required" : "Optional"),
            Value: ({ row }: { row: UserRow }) => (
                <StatusBadge status={row.mfaRequired ? "REQUIRED" : "OPTIONAL"} label={row.mfaRequired ? t("Required") : t("Optional")} toneOverride={row.mfaRequired ? "success" : "warning"} showDot={false} />
            ),
        },
        {
            key: "version",
            label: "Version",
            value: (row) => String(row.version),
            Value: ({ row }: { row: UserRow }) => <MetaPill size="x-small" color="neutral">{row.version === undefined ? "—" : `v${row.version}`}</MetaPill>,
        },
        {
            key: "createdAt",
            label: "Created",
            sortKey: "createdAt",
            value: (row) => row.createdAt,
            Value: ({ row }: { row: UserRow }) => <ThemedText style={{ fontSize: "10px" }}>{formatDateTime(row.createdAt)}</ThemedText>,
        },
        {
            key: "actions",
            label: "Actions",
            sortable: false,
            Value: ({ row }: { row: UserRow }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("Open"),
                        icon: "mdi-account-details-outline",
                        onClick: () => void openDetail(row),
                    }}
                    items={[
                        {
                            key: "profile",
                            label: t("Full profile"),
                            icon: "mdi-account-details",
                            onClick: () => void router.push({ name: "AdminUserDetail", params: { id: row.id } }),
                        },
                    ]}
                />
            ),
        },
        ];
    });

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Admin users")} subtitle={t("Who can sign in and what needs review.")}>
                        <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap", alignItems: "center" }}>
                            <PgButton variant="text" icon="mdi-refresh" ariaLabel={t("Refresh")} onClick={refreshAll} />
                            <PgMenu>
                                {{
                                    activator: () => (
                                        <PgButton variant="tonal" prependIcon="mdi-download">{t("Export")}</PgButton>
                                    ),
                                    default: () => (
                                        <div class="pg-menu-list" role="group" aria-label={t("Export")}>
                                            <button
                                                type="button"
                                                role="menuitem"
                                                class="pg-menu-item"
                                                onClick={() => { summaryExportChecklist.value = {}; summaryExportOpen.value = true; }}
                                            >
                                                {t("Export summary")}
                                            </button>
                                            <button
                                                type="button"
                                                role="menuitem"
                                                class="pg-menu-item"
                                                onClick={() => { userExportChecklist.value = {}; userExportOpen.value = true; }}
                                            >
                                                {t("Export records")}
                                            </button>
                                        </div>
                                    ),
                                }}
                            </PgMenu>
                            {canManageList.value && (
                                <PgButton color="primary" variant="flat" prependIcon="mdi-account-plus-outline" onClick={() => void openCreate()}>{t("Invite user")}</PgButton>
                            )}
                        </ThemedView>
                </PageHeader>

                {summary.value && (
                    <ThemedView style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                        <PgMetricStrip items={primaryMetricItems.value} ariaLabel={t("User counts")} />
                        <PgMetricStrip variant="supporting" items={secondaryMetricItems.value} ariaLabel={t("Supporting user totals")} />
                    </ThemedView>
                )}

                <ThemedView class="users-policy users-policy--wide" style={{ display: "flex", alignItems: "flex-start", gap: "8px", maxWidth: "92ch" }}>
                    <PgIcon icon="mdi-shield-check-outline" size={18} style={{ flex: "0 0 auto", marginTop: "2px", color: "var(--pg-ink-muted)" }} />
                    <ThemedText style={{ fontSize: "13px", lineHeight: 1.55, color: "var(--pg-ink-secondary)" }}>
                        {t("Role, authority, maker/checker and MFA-disable changes require a different checker. Restrictive status changes and enabling MFA apply immediately.")}
                    </ThemedText>
                </ThemedView>
                <details class="users-policy users-policy--narrow">
                    <summary>
                        <PgIcon icon="mdi-shield-check-outline" size={16} />
                        <span>{t("Access rules")}</span>
                    </summary>
                    <ThemedText style={{ fontSize: "13px", lineHeight: 1.55, color: "var(--pg-ink-secondary)" }}>
                        {t("Role, authority, maker/checker and MFA-disable changes require a different checker. Restrictive status changes and enabling MFA apply immediately.")}
                    </ThemedText>
                </details>

                {roleFilterId.value ? (
                    <ThemedView style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap", fontSize: "13px" }}>
                        <span>{t("Filtered by role")}: <strong>{roleFilterLabel.value}</strong></span>
                        <PgButton size="sm" variant="text" onClick={clearRoleFilter}>{t("Clear filter")}</PgButton>
                    </ThemedView>
                ) : null}

                {selectedCount.value > 0 && (
                    <ThemedView
                        style={{
                            flexDirection: "row",
                            gap: "10px",
                            alignItems: "center",
                            flexWrap: "wrap",
                            padding: "10px 14px",
                            borderRadius: "var(--pg-radius-md)",
                            border: "1px solid var(--pg-border-subtle)",
                            background: "var(--pg-bg-surface-subtle)",
                        }}
                    >
                        <ThemedText style={{ fontSize: "13px", fontWeight: 600 }}>{selectedCount.value} {t("selected")}</ThemedText>
                        <ThemedText style={{ fontSize: "12px", opacity: 0.6 }}>{t("Status-only changes apply immediately. Your own account cannot be selected.")}</ThemedText>
                        <div style={{ flex: 1 }} />
                        <PgButton size="small" variant="text" onClick={clearSelection}>{t("Clear selection")}</PgButton>
                        <PgButton size="small" color="warning" variant="flat" prependIcon="mdi-account-cog-outline" onClick={openBulk}>{t("Change status")}</PgButton>
                    </ThemedView>
                )}

                <ApiTable<UserRow>
                    url={urlsMap.adminUsers}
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
                    headers={headers.value}
                    rowColor={(row) => (row.status === "SUSPENDED" || row.status === "DISABLED" ? toneColor("error") : row.status === "INVITED" ? toneColor("warning") : undefined)}
                    apiDataExtractor={(data) => {
                        const payload = data as { users?: UserRow[]; rows?: UserRow[] };
                        return payload.users ?? payload.rows ?? [];
                    }}
                    apiTotalExtractor={(data) => Number((data as { total?: number }).total ?? 0)}
                    onData={(nextRows, nextTotal) => {
                        rows.value = nextRows;
                        total.value = nextTotal;
                    }}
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
                                ...(roleFilterId.value ? { roleId: roleFilterId.value } : {}),
                                ...buildFilterQuery(filterDefinitions.value, filters.value),
                                ...(table.sortKey ? { sortKey: table.sortKey, sortDirection: table.sortDirection } : {}),
                            },
                        });
                    }}
                    TopSlot={() => (
                        <TableFilters
                            filters={filterDefinitions.value}
                            values={filters.value}
                            total={total.value}
                            onChange={onFiltersChanged}
                            onClear={onFiltersCleared}
                        />
                    )}
                />
            </PgStack>

            <FormModal
                modelValue={summaryExportOpen.value}
                onUpdate:modelValue={(value: boolean) => {
                    summaryExportOpen.value = value;
                    if (!value) summaryExportChecklist.value = {};
                }}
                title={t("Export summary")}
                size="md"
                onSubmit={() => void exportSummary()}
                submitLabel={t("Download summary XLSX")}
                loading={summaryExportLoading.value}
            >
                <PgAlert tone="info">
                    {t("A role and status summary for the current filter. This is a summary, not the user records export.")}
                </PgAlert>
                <FormChecklist
                    checks={[...SUMMARY_EXPORT_CHECKS]}
                    modelValue={summaryExportChecklist.value}
                    onUpdate:modelValue={(value: Record<string, boolean>) => (summaryExportChecklist.value = value)}
                    show={showChecklists}
                    title={t("Summary export checklist")}
                    complete={summaryExportChecklistComplete.value}
                    incompleteMessage={t("Complete all summary export checklist items before exporting")}
                />
            </FormModal>
            <FormModal
                modelValue={userExportOpen.value}
                onUpdate:modelValue={(value: boolean) => {
                    userExportOpen.value = value;
                    if (!value) userExportChecklist.value = {};
                }}
                title={t("Export records")}
                size="md"
                onSubmit={() => void exportExcel()}
                submitLabel={t("Download records XLSX")}
                loading={exportLoading.value}
            >
                <PgAlert tone="warning">
                    {t("The export includes user identities, phone numbers, roles and authority keys. It covers the current search and filters across all pages, not only the visible page.")}
                </PgAlert>
                <FormChecklist
                    checks={[...USER_EXPORT_CHECKS]}
                    modelValue={userExportChecklist.value}
                    onUpdate:modelValue={(value: Record<string, boolean>) => (userExportChecklist.value = value)}
                    show={showChecklists}
                    title={t("User export checklist")}
                    complete={userExportChecklistComplete.value}
                    incompleteMessage={t("Complete all export checklist items before exporting")}
                />
            </FormModal>
            <FormModal
                modelValue={bulkOpen.value}
                onUpdate:modelValue={(value: boolean) => (bulkOpen.value = value)}
                title={t("Change status for selected users")}
                size="md"
                onSubmit={() => void applyBulkStatus()}
                submitLabel={`${t("Apply")} (${selectedCount.value})`}
                loading={bulkLoading.value}
                errorMessage={bulkError.value ?? ""}
                v-slots={{
                    footer: () => (
                        <>
                            <PgButton variant="outlined" disabled={bulkLoading.value} onClick={() => (bulkOpen.value = false)}>
                                {t("Cancel")}
                            </PgButton>
                            <PgButton
                                color="warning"
                                variant="flat"
                                {...{ type: "submit" }}
                                loading={bulkLoading.value}
                                disabled={!bulkStatusChecklistComplete.value}
                            >
                                {t("Apply")} ({selectedCount.value})
                            </PgButton>
                        </>
                    ),
                }}
            >
                <PgAlert tone="info">
                    {t("This changes account status only. Role and authority changes still require checker approval.")}
                </PgAlert>
                <SectionFields title={t("Status change")}>
                    <FormField label={t("Status")} sensitiveMakerChecker>
                        <PgAutocomplete
                            items={["ACTIVE", "SUSPENDED", "DISABLED"]}
                            modelValue={bulkStatus.value}
                            onUpdate:modelValue={(value: string | null) => (bulkStatus.value = value ?? "SUSPENDED")}
                        />
                    </FormField>
                    <FormField label={t("Reason (optional)")} sensitiveMakerChecker>
                        <PgTextField
                            modelValue={bulkReason.value}
                            onUpdate:modelValue={(value: string) => (bulkReason.value = value)}
                        />
                    </FormField>
                </SectionFields>
                <FormChecklist
                    checks={[...BULK_STATUS_CHECKS]}
                    modelValue={bulkStatusChecklist.value}
                    onUpdate:modelValue={(value: Record<string, boolean>) => (bulkStatusChecklist.value = value)}
                    show={showChecklists}
                    title={t("Status change checklist")}
                    complete={bulkStatusChecklistComplete.value}
                    incompleteMessage={t("Complete all status checklist items before applying")}
                />
            </FormModal>

            <FormModal
                modelValue={detailOpen.value}
                onUpdate:modelValue={(value: boolean) => (detailOpen.value = value)}
                title={detail.value?.email ?? t("User detail")}
                size="xl"
                onSubmit={submitDetail}
                submitLabel={canManageList.value ? t("Save changes") : t("Close")}
                loading={saving.value}
                errorMessage={detail.value ? (detailError.value ?? "") : ""}
            >
                {detailLoading.value ? (
                    <StateView loading={true} />
                ) : detailError.value && !detail.value ? (
                    <StateView error={detailError.value} onRetry={() => void loadDetail(detailUserId.value)} />
                ) : detail.value ? (
                    <>
                        <ThemedView style={{ flexDirection: "row", alignItems: "center", gap: "10px", flexWrap: "wrap" }}>
                            <ThemedView style={{ gap: "2px", flex: 1 }}>
                                <ThemedText style={{ fontSize: "11px", opacity: 0.6, direction: "ltr" }}><MonoRef value={detail.value.id} /></ThemedText>
                            </ThemedView>
                            <StatusBadge status={detail.value.status} toneOverride={statusTone(detail.value.status) === "error" ? "danger" : (statusTone(detail.value.status) as any)} />
                            {detail.value.isMaker && <StatusBadge status="MAKER" label={t("Maker")} toneOverride="info" showDot={false} />}
                            {detail.value.isChecker && <StatusBadge status="CHECKER" label={t("Checker")} toneOverride="neutral" showDot={false} />}
                        </ThemedView>

                        <DescriptionList
                            columns={2}
                            items={[
                                { label: t("Phone"), value: detail.value.phone ?? "—" },
                                { label: t("MFA required"), value: detail.value.mfaRequired ? t("Yes") : t("No") },
                                { label: t("Maker"), value: detail.value.isMaker ? t("Yes") : t("No") },
                                { label: t("Checker"), value: detail.value.isChecker ? t("Yes") : t("No") },
                                {
                                    label: t("Invitation"),
                                    value: detail.value.invitationAccepted ? t("Accepted") : t("Invitation sent"),
                                },
                                { label: t("Password"), value: detail.value.passwordSet ? t("Password set") : t("Password not set") },
                                { label: t("Created"), value: formatDateTime(detail.value.createdAt) },
                                { label: t("Invitation expires"), value: formatDateTime(detail.value.invitationExpiresAt) },
                            ]}
                        />

                        <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                            <PgButton
                                size="small"
                                variant="text"
                                prependIcon="mdi-account-details"
                                onClick={() => {
                                    detailOpen.value = false;
                                    void router.push({ name: "AdminUserDetail", params: { id: detail.value?.id ?? "" } });
                                }}
                            >
                                {t("View full profile")}
                            </PgButton>
                        </ThemedView>

                        {detail.value.status === "INVITED" && detail.value.invitationAccepted && (
                            <PgAlert tone="info" density="compact">
                                <ThemedText style={{ fontSize: "12px", fontWeight: 600 }}>
                                    {pendingActivation.value ? t("Activation already requested") : t("Invitation accepted")}
                                </ThemedText>
                                {pendingActivation.value ? (
                                    <div style={{ marginTop: "8px", display: "flex", flexDirection: "column", gap: "8px" }}>
                                        <ThemedText style={{ fontSize: "11px", opacity: 0.75 }}>
                                            {t("An activation request is already waiting for a different security administrator.")}
                                            {" "}
                                            {pendingActivation.value.makerEmail} · {formatDateTime(pendingActivation.value.createdAt)}
                                        </ThemedText>
                                        <PgButton
                                            size="small"
                                            variant="tonal"
                                            prependIcon="mdi-file-compare"
                                            onClick={() => {
                                                detailOpen.value = false;
                                                void router.push({ name: "Approvals", query: { open: pendingActivation.value?.id ?? "" } });
                                            }}
                                        >
                                            {t("Open approval")}
                                        </PgButton>
                                    </div>
                                ) : (
                                    <>
                                        <ThemedText style={{ fontSize: "11px", opacity: 0.75 }}>
                                            {t("The invitee set a password. A different security administrator must approve activation.")}
                                        </ThemedText>
                                        {detailCapabilities.value.manageAccess && (
                                            <div style={{ marginTop: "8px", display: "flex", flexDirection: "column", gap: "8px" }}>
                                                <FormChecklist
                                                    checks={[...USER_EDIT_CHECKS]}
                                                    modelValue={detailChecklist.value}
                                                    onUpdate:modelValue={(value: Record<string, boolean>) => (detailChecklist.value = value)}
                                                    show={showChecklists}
                                                    title={t("Activation checklist")}
                                                    complete={detailChecklistComplete.value}
                                                    incompleteMessage={t("Complete all edit checklist items before saving")}
                                                />
                                                <PgButton
                                                    size="small"
                                                    color="primary"
                                                    variant="flat"
                                                    loading={saving.value}
                                                    disabled={!detailChecklistComplete.value}
                                                    onClick={() => void requestActivation()}
                                                >
                                                    {t("Request activation")}
                                                </PgButton>
                                            </div>
                                        )}
                                    </>
                                )}
                            </PgAlert>
                        )}

                        {detail.value.status === "INVITED" && !detail.value.invitationAccepted && detailCapabilities.value.manageAccess && (
                            <PgAlert tone="warning" density="compact">
                                {t("Invitation pending: the invitee has not set a password yet")}
                                <div style={{ marginTop: "8px", display: "flex", flexDirection: "column", gap: "8px" }}>
                                    <FormChecklist
                                        checks={[...INVITE_RESEND_CHECKS]}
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
                                </div>
                            </PgAlert>
                        )}

                        {detailCanAssign.value ? (
                            <>
                                <UserAccessFields
                                    modelValue={editForm.value}
                                    source={detail.value}
                                    onUpdate:modelValue={(value: UserAccessDraft) => (editForm.value = value)}
                                    capabilities={detailCapabilities.value}
                                    checklist={detailChecklist.value}
                                    onUpdate:checklist={(value: Record<string, boolean>) => (detailChecklist.value = value)}
                                    showChecklists={showChecklists}
                                    checklistComplete={detailChecklistComplete.value}
                                    incompleteMessage={t("Complete all edit checklist items before saving")}
                                />
                                <PgAlert tone="warning" density="compact">
                                    {t("You cannot approve your own change. A different checker must review role, authority, MFA and maker/checker updates.")}
                                </PgAlert>
                            </>
                        ) : (
                            <PgAlert tone="info" density="compact">
                                {t("Your role can view this user but cannot change access.")}
                            </PgAlert>
                        )}
                    </>
                ) : null}
            </FormModal>

            <FormModal
                modelValue={createOpen.value}
                onUpdate:modelValue={(value: boolean) => (createOpen.value = value)}
                title={t("Invite internal user")}
                size="xl"
                onSubmit={() => void createUser()}
                submitLabel={t("Invite")}
                loading={creating.value}
                errorMessage={createError.value ?? ""}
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
                                disabled={!createForm.value.email.trim() || !createForm.value.email.includes("@") || !inviteChecklistComplete.value}
                            >
                                {t("Invite")}
                            </PgButton>
                        </>
                    ),
                }}
            >
                <PgAlert tone="info" density="compact">
                    {t("The user starts in INVITED state.")} {t("The invitee receives an email with a single-use invitation code and chooses their own password. A phone number is optional and adds SMS as a second sign-in channel.")}
                </PgAlert>
                <SectionFields title={t("User details")}>
                    <FormField label={t("Email")} required>
                        <PgTextField type="email" modelValue={createForm.value.email} onUpdate:modelValue={(value: string) => (createForm.value.email = value)} />
                    </FormField>
                    <FormField label={t("Display name")}>
                        <PgTextField modelValue={createForm.value.fullName} onUpdate:modelValue={(value: string) => (createForm.value.fullName = value)} />
                    </FormField>
                </SectionFields>
                <SectionFields title={t("Access")}>
                    <FormField label={t("Role")} sensitiveMakerChecker>
                        <PgAutocomplete items={[...ADMIN_ROLES] as string[]} modelValue={createForm.value.role} onUpdate:modelValue={(value: string | null) => (createForm.value.role = value ?? "OPERATOR")} />
                    </FormField>
                    <FormField
                        label={t("Assigned roles")}
                        hint={t("Optional. Composable access roles grant the baseline authorities. Direct grants and deny overrides refine the result before the invitation is sent.")}
                        sensitiveMakerChecker
                    >
                        <PgAutocomplete
                            multiple
                            items={roleOptions.value.filter((role) => role.status !== "ARCHIVED").map((role) => ({ title: `${role.name} · ${role.authorityCount ?? 0}`, value: role.id, subtitle: role.slug }))}
                            modelValue={createForm.value.roleIds}
                            onUpdate:modelValue={(value: string[]) => (createForm.value.roleIds = value || [])}
                        />
                    </FormField>
                    {inviteCatalog.value ? (
                        <FormField
                            label={t("Direct authority overrides")}
                            hint={t("Optional. Direct grants add to the role baseline; deny overrides subtract from it.")}
                            sensitiveMakerChecker
                            fullWidth
                        >
                            <PgAuthorityMatrix
                                catalog={inviteCatalogGroups.value}
                                mode="user"
                                modelValue={createForm.value.directAuthorities}
                                denied={createForm.value.deniedAuthorities}
                                inherited={inviteInherited.value}
                                grantableKeys={inviteCatalog.value.grantableKeys}
                                onUpdate:modelValue={(value: string[]) => (createForm.value.directAuthorities = value || [])}
                                onUpdate:denied={(value: string[]) => (createForm.value.deniedAuthorities = value || [])}
                                density="compact"
                            />
                        </FormField>
                    ) : null}
                </SectionFields>
                <FormChecklist
                    checks={[...INVITE_CHECKS]}
                    modelValue={inviteChecklist.value}
                    onUpdate:modelValue={(value: Record<string, boolean>) => (inviteChecklist.value = value)}
                    show={showChecklists}
                    title={t("Invite checklist")}
                    complete={inviteChecklistComplete.value}
                    incompleteMessage={t("Complete all invite checklist items before inviting")}
                />
            </FormModal>
        </ScreenContainer>
    );
});

export default UsersPage;
