import {
    DescriptionList,
    FormChecklist,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgButton,
    PgPage,
    PgStack,
    SegmentedTabs,
    StateView,
    StatusBadge,
    TableRowActions,
} from "@pg/ui";
import { computed, ref, watch, type VNodeChild } from "vue";
import { defineComponent } from "@/utils/dc";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { areChecklistsVisible } from "@/constants/env";
import {
    applicationActionsFor,
    paymentLinkActionsFor,
    posActionsFor,
    railWhitelistModeOf,
    tokenActionsFor,
    tokenAllowlistState,
    type EntityAction,
} from "@/pages/applications/applicationActions";
import { isRestricted, type GovernanceMode } from "@/pages/merchants/commerceGovernance";
import { notifyOutcome, reportCommerceError, runGoverned } from "@/pages/merchants/governedRequest";
import ApplicationPolicyModal, { type PolicyApplication } from "@/pages/merchants/components/ApplicationPolicyModal";
import ReasonModal from "@/pages/merchants/components/ReasonModal";
import {
    ApprovalSubmittedNotice,
    MiniTable,
    MoneyOrRestricted,
    PendingApprovalsList,
    PillList,
    RestrictedValue,
    formatDateTime,
    toBadgeTone,
    type PendingApprovalRow,
} from "@/pages/merchants/components/commerceBits";

export type ApplicationToken = {
    id: string;
    name: string;
    lastFour: string;
    scopes: string[];
    env: "LIVE" | "SANDBOX";
    ipWhitelistEnabled: boolean;
    cidrs: string[];
    ipCount: number;
    lastUsedAt: string | null;
    expiresAt: string | null;
    revokedAt: string | null;
    status: "ACTIVE" | "REVOKED" | "EXPIRED";
    createdAt: string;
};

export type ApplicationLinkRow = {
    id: string;
    key: string;
    amount: string;
    currency: string;
    feeBearer: string;
    infiniteUse: boolean;
    useCount: number;
    confirmedCount: number;
    activeLockedCount: number;
    state: string;
    expiresAt: string | null;
    createdAt: string;
};

export type ApplicationPosRow = {
    id: string;
    name: string;
    location: string | null;
    status: string;
    screenCount: number;
    lastActiveAt: string | null;
    createdAt: string;
};

export type ApplicationDetail = {
    id: string;
    name: string;
    merchantId: string;
    merchant: { id: string; legalName: string; tradeName: string };
    status: string;
    assignedWalletId: string;
    assignedWallet: { id: string; currency: string; status: string };
    expectedMonthlyVolume: string | null;
    railWhitelist: string[] | null;
    railWhitelistMode: "ALL" | "NONE" | "LIST";
    railWhitelistCount: number;
    redirectDomains: string[];
    accessTokenCount: number;
    tokenActiveCount: number;
    tokenRevokedCount: number;
    tokenExpiredCount: number;
    tokenIpRestrictedCount: number;
    tokenCidrCount: number;
    paymentLinkCount: number;
    posTerminalCount: number;
    createdAt: string;
    updatedAt: string;
    redactedFields: string[];
    accessTokens: ApplicationToken[];
    paymentLinks: ApplicationLinkRow[];
    posTerminals: ApplicationPosRow[];
    pendingApprovals: PendingApprovalRow[];
};

export type ApplicationTab = "config" | "tokens" | "links" | "pos";

type PendingTarget =
    | { kind: "application"; action: EntityAction }
    | { kind: "token"; action: EntityAction; id: string; name: string }
    | { kind: "link"; action: EntityAction; id: string; name: string }
    | { kind: "pos"; action: EntityAction; id: string; name: string };

const APPLIED_MESSAGE: Record<PendingTarget["kind"], string> = {
    application: "Application suspended",
    token: "Access token revoked",
    link: "Payment link cancelled",
    pos: "POS terminal updated",
};

/**
 * Application inspector. Open when `applicationId` is set; emits `close` and
 * `changed`. Restrictive actions (suspend, revoke a token, cancel a link,
 * deactivate/block a terminal) are immediate and need a reason; loosening
 * actions (reactivate, policy edit, POS reactivation) become approval requests.
 */
const ACCESS_ACTION_CHECKS = [
    { key: "ENTITY_SCOPE_VERIFIED", label: "Application, link or terminal scope verified" },
    { key: "ACCESS_IMPACT_REVIEWED", label: "Payment and token impact reviewed" },
    { key: "REASON_CONFIRMED", label: "Reason confirmed" },
    { key: "AUTHORITY_CONFIRMED", label: "Authority to change access confirmed" },
] as const;

export default defineComponent({
    name: "ApplicationDetailPage",
    rerender: true,
    setup() {
        const route = useRoute();
        const applicationId = computed(() => String(route.params.id));
        const { t } = useLocale();
        const router = useRouter();
        const application = ref<ApplicationDetail | null>(null);
        const loading = ref(false);
        const error = ref<string | null>(null);
        const tab = computed<ApplicationTab>(() => {
            const value = route.query.tab;
            return value === "tokens" || value === "links" || value === "pos" ? value : "config";
        });
        const notice = ref<{ approvalRequestId: string | null } | null>(null);
        const pendingTarget = ref<PendingTarget | null>(null);
        const policyOpen = ref(false);
        const showChecklists = areChecklistsVisible();
        const actionChecklist = ref<Record<string, boolean>>({});
        const actionChecklistComplete = computed(
            () => !showChecklists || ACCESS_ACTION_CHECKS.every((check) => actionChecklist.value[check.key] === true),
        );
        const submitting = ref(false);
        const modalError = ref("");
        let sequence = 0;

        const canWrite = computed(() => hasOneOfAuthorities(["merchant:write"]));

        const load = async (id: string) => {
            const current = ++sequence;
            loading.value = true;
            error.value = null;
            try {
                const response = await api.get(urlsMap.applicationDetail(id));
                if (current !== sequence) return;
                const payload = response.data?.data ?? response.data ?? {};
                application.value = (payload.application ?? payload) as ApplicationDetail;
            } catch (cause) {
                if (current !== sequence) return;
                error.value = extractApiErrorMessage(cause);
                application.value = null;
            } finally {
                if (current === sequence) loading.value = false;
            }
        };

        watch(
            applicationId,
            (id) => {
                notice.value = null;
                pendingTarget.value = null;
                policyOpen.value = false;
                if (id) {
                    application.value = null;
                    void load(id);
                } else {
                    sequence += 1;
                    application.value = null;
                    error.value = null;
                }
            },
            { immediate: true },
        );

        const hasPending = computed(() => (application.value?.pendingApprovals.length ?? 0) > 0);
        const actions = computed(() =>
            application.value
                ? applicationActionsFor(application.value.status, { canWrite: canWrite.value, hasPendingApproval: hasPending.value })
                : [],
        );

        const policyApplication = computed<PolicyApplication | null>(() => {
            const current = application.value;
            if (!current) return null;
            return {
                id: current.id,
                merchantId: current.merchantId,
                assignedWalletId: current.assignedWalletId,
                assignedWallet: current.assignedWallet,
                railWhitelist: current.railWhitelist,
                redirectDomains: current.redirectDomains,
                redactedFields: current.redactedFields,
            };
        });

        const runAction = (action: EntityAction) => {
            if (action.key === "editPolicy") {
                policyOpen.value = true;
                return;
            }
            modalError.value = "";
            actionChecklist.value = {};
            pendingTarget.value = { kind: "application", action };
        };

        const afterMutation = async (outcome: Awaited<ReturnType<typeof runGoverned>>) => {
            notice.value = outcome.kind === "approval" ? { approvalRequestId: outcome.approvalRequestId } : null;
            if (applicationId.value) await load(applicationId.value);
        };

        const submit = async (reason: string) => {
            const target = pendingTarget.value;
            const current = application.value;
            if (!target || !current) return;
            if (!actionChecklistComplete.value) {
                modalError.value = t("Complete all access action checklist items before submitting");
                return;
            }
            const checklist = ACCESS_ACTION_CHECKS.filter((check) => actionChecklist.value[check.key]).map((check) => check.key);
            submitting.value = true;
            modalError.value = "";
            try {
                const outcome = await runGoverned(() => {
                    if (target.kind === "application") {
                        return api.patch(urlsMap.applicationDetail(current.id), { status: target.action.target, reason, checklist });
                    }
                    if (target.kind === "token") return api.post(urlsMap.applicationRevokeToken(current.id, target.id), { reason, checklist });
                    if (target.kind === "link") return api.post(urlsMap.paymentLinkState(target.id), { state: "CANCELLED", reason, checklist });
                    return api.post(urlsMap.posTerminalStatus(target.id), { status: target.action.target, reason, checklist });
                });
                notifyOutcome(outcome, APPLIED_MESSAGE[target.kind]);
                pendingTarget.value = null;
                await afterMutation(outcome);
            } catch (cause) {
                modalError.value = reportCommerceError(cause);
            } finally {
                submitting.value = false;
            }
        };

        const rowActions = (items: EntityAction[], toTarget: (action: EntityAction) => PendingTarget) =>
            items.length === 0 ? (
                <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
            ) : (
                <TableRowActions
                    items={items.map((action) => ({
                        key: action.key,
                        label: t(action.label),
                        icon: action.icon,
                        danger: action.danger,
                        disabled: action.disabled,
                        onClick: () => {
                            modalError.value = "";
                            actionChecklist.value = {};
                            pendingTarget.value = toTarget(action);
                        },
                    }))}
                />
            );

        const renderConfig = (current: ApplicationDetail): VNodeChild => {
            const mode = railWhitelistModeOf(current.railWhitelist);
            return (
                <div style={{ display: "flex", flexDirection: "column", gap: "18px" }}>
                    {notice.value && (
                        <ApprovalSubmittedNotice approvalRequestId={notice.value.approvalRequestId} onDismiss={() => (notice.value = null)} />
                    )}
                    {current.pendingApprovals.length > 0 && (
                        <section style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                            <h3 style={{ margin: 0, fontSize: "13px", fontWeight: 600 }}>{t("Pending approvals")}</h3>
                            <PendingApprovalsList approvals={current.pendingApprovals} />
                        </section>
                    )}
                    <DescriptionList
                        items={[
                            { label: t("Application ID"), value: <MonoRef value={current.id} /> },
                            { label: t("Name"), value: current.name },
                            { label: t("Status"), value: <StatusBadge status={current.status} toneOverride={toBadgeTone(current.status)} /> },
                            {
                                label: t("Merchant"),
                                value: (
                                    <PgButton
                                        size="small"
                                        variant="text"
                                        style={{ paddingInline: "4px", textTransform: "none" }}
                                        onClick={() => void router.push({ name: "MerchantDetail", params: { id: current.merchantId } })}
                                    >
                                        {current.merchant.tradeName || current.merchant.legalName}
                                    </PgButton>
                                ),
                            },
                            {
                                label: t("Settlement wallet"),
                                value: (
                                    <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                        <MonoRef value={current.assignedWallet.id} truncate={14} />
                                        <span>{current.assignedWallet.currency}</span>
                                        <StatusBadge
                                            status={current.assignedWallet.status}
                                            toneOverride={toBadgeTone(current.assignedWallet.status)}
                                        />
                                        <PgButton
                                            size="x-small"
                                            variant="text"
                                            icon="mdi-open-in-new"
                                            aria-label={t("Open wallet")}
                                            onClick={() => void router.push({ name: "WalletDetail", params: { id: current.assignedWallet.id } })}
                                        />
                                    </span>
                                ),
                            },
                            {
                                label: t("Expected monthly volume"),
                                value: (
                                    <MoneyOrRestricted
                                        amount={current.expectedMonthlyVolume}
                                        currency={current.assignedWallet.currency}
                                        restricted={isRestricted(current.redactedFields, "expectedMonthlyVolume", current.expectedMonthlyVolume)}
                                    />
                                ),
                            },
                            { label: t("Created"), value: formatDateTime(current.createdAt) },
                            { label: t("Last updated"), value: formatDateTime(current.updatedAt) },
                        ]}
                    />
                    <section style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                        <h3 style={{ margin: 0, fontSize: "13px", fontWeight: 600 }}>{t("Rail whitelist")}</h3>
                        {mode === "ALL" && <StatusBadge status="ACTIVE" label={t("All active rails allowed")} toneOverride="success" />}
                        {mode === "NONE" && <StatusBadge status="BLOCKED" label={t("No rails allowed")} toneOverride="warning" />}
                        {mode === "LIST" && <PillList items={current.railWhitelist ?? []} />}
                    </section>
                    <section style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                        <h3 style={{ margin: 0, fontSize: "13px", fontWeight: 600 }}>{t("Redirect domains")}</h3>
                        {isRestricted(current.redactedFields, "redirectDomains") ? (
                            <RestrictedValue />
                        ) : (
                            <PillList items={current.redirectDomains} emptyLabel={t("No redirect domains")} />
                        )}
                    </section>
                </div>
            );
        };

        const renderTokens = (current: ApplicationDetail): VNodeChild => (
            <MiniTable
                ariaLabel={t("API tokens")}
                emptyLabel={t("This application has no access tokens")}
                rows={current.accessTokens}
                rowKey={(row: ApplicationToken) => row.id}
                columns={[
                    {
                        key: "name",
                        label: t("Token"),
                        render: (row: ApplicationToken) => (
                            <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                                <strong style={{ fontSize: "12.5px" }}>{row.name}</strong>
                                <span
                                    dir="ltr"
                                    style={{ fontFamily: "var(--pg-font-mono)", fontSize: "11.5px", color: "var(--pg-ink-muted)" }}
                                >{`****${row.lastFour}`}</span>
                            </span>
                        ),
                    },
                    {
                        key: "env",
                        label: t("Environment"),
                        render: (row: ApplicationToken) => (
                            <StatusBadge status={row.env} label={row.env} toneOverride={row.env === "SANDBOX" ? "info" : "neutral"} />
                        ),
                    },
                    { key: "scopes", label: t("Scopes"), render: (row: ApplicationToken) => <PillList items={row.scopes} max={3} emptyLabel="—" /> },
                    {
                        key: "ip",
                        label: t("IP allowlist"),
                        render: (row: ApplicationToken) => {
                            const state = tokenAllowlistState(row);
                            if (state === "ACTIVE") return <PillList items={row.cidrs} max={2} />;
                            if (state === "ACTIVE_EMPTY") return <StatusBadge status="ACTIVE" label={t("Enabled, no CIDR")} toneOverride="warning" />;
                            if (state === "STORED_OFF") {
                                return (
                                    <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                        <StatusBadge status="INACTIVE" label={t("Off")} toneOverride="neutral" />
                                        <PillList items={row.cidrs} max={2} />
                                    </span>
                                );
                            }
                            return <span style={{ color: "var(--pg-ink-muted)" }}>{t("Not restricted")}</span>;
                        },
                    },
                    { key: "lastUsed", label: t("Last used"), render: (row: ApplicationToken) => formatDateTime(row.lastUsedAt) },
                    { key: "expires", label: t("Expires"), render: (row: ApplicationToken) => formatDateTime(row.expiresAt) },
                    {
                        key: "status",
                        label: t("Status"),
                        render: (row: ApplicationToken) => <StatusBadge status={row.status} toneOverride={toBadgeTone(row.status)} />,
                    },
                    {
                        key: "actions",
                        label: "",
                        align: "end",
                        render: (row: ApplicationToken) =>
                            rowActions(tokenActionsFor(row.status, canWrite.value), (action) => ({
                                kind: "token",
                                action,
                                id: row.id,
                                name: `${row.name} ****${row.lastFour}`,
                            })),
                    },
                ]}
            />
        );

        const renderLinks = (current: ApplicationDetail): VNodeChild => (
            <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                <MiniTable
                    ariaLabel={t("Payment links")}
                    emptyLabel={t("This application has no payment links")}
                    rows={current.paymentLinks}
                    rowKey={(row: ApplicationLinkRow) => row.id}
                    columns={[
                        {
                            key: "key",
                            label: t("Link"),
                            render: (row: ApplicationLinkRow) => (
                                <PgButton
                                    variant="text"
                                    size="small"
                                    onClick={() => void router.push({ name: "PaymentLinkDetail", params: { id: row.id } })}
                                >
                                    {row.key}
                                </PgButton>
                            ),
                        },
                        {
                            key: "amount",
                            label: t("Amount"),
                            align: "end",
                            render: (row: ApplicationLinkRow) => <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" />,
                        },
                        {
                            key: "uses",
                            label: t("Uses"),
                            render: (row: ApplicationLinkRow) => (
                                <span title={`${t("Confirmed")} ${row.confirmedCount} · ${t("In flight")} ${row.activeLockedCount}`}>
                                    {row.infiniteUse ? `${row.useCount} / ∞` : String(row.useCount)}
                                </span>
                            ),
                        },
                        {
                            key: "state",
                            label: t("State"),
                            render: (row: ApplicationLinkRow) => <StatusBadge status={row.state} toneOverride={toBadgeTone(row.state)} />,
                        },
                        { key: "expires", label: t("Expires"), render: (row: ApplicationLinkRow) => formatDateTime(row.expiresAt) },
                        {
                            key: "actions",
                            label: "",
                            align: "end",
                            render: (row: ApplicationLinkRow) =>
                                rowActions(paymentLinkActionsFor(row.state, canWrite.value), (action) => ({
                                    kind: "link",
                                    action,
                                    id: row.id,
                                    name: row.key,
                                })),
                        },
                    ]}
                />
                {current.paymentLinkCount > current.paymentLinks.length && (
                    <span
                        style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}
                    >{`${t("Showing the latest")} ${current.paymentLinks.length} / ${current.paymentLinkCount}`}</span>
                )}
            </div>
        );

        const renderPos = (current: ApplicationDetail): VNodeChild => (
            <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                <MiniTable
                    ariaLabel={t("POS terminals")}
                    emptyLabel={t("This application has no POS terminals")}
                    rows={current.posTerminals}
                    rowKey={(row: ApplicationPosRow) => row.id}
                    columns={[
                        {
                            key: "name",
                            label: t("Terminal"),
                            render: (row: ApplicationPosRow) => (
                                <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                                    <strong style={{ fontSize: "12.5px" }}>{row.name}</strong>
                                    <span style={{ fontSize: "11.5px", color: "var(--pg-ink-muted)" }}>{row.location || "—"}</span>
                                </span>
                            ),
                        },
                        {
                            key: "status",
                            label: t("Status"),
                            render: (row: ApplicationPosRow) => <StatusBadge status={row.status} toneOverride={toBadgeTone(row.status)} />,
                        },
                        { key: "screens", label: t("Screens"), align: "end", render: (row: ApplicationPosRow) => String(row.screenCount) },
                        { key: "lastActive", label: t("Last active"), render: (row: ApplicationPosRow) => formatDateTime(row.lastActiveAt) },
                        {
                            key: "actions",
                            label: "",
                            align: "end",
                            render: (row: ApplicationPosRow) =>
                                rowActions(posActionsFor(row.status, canWrite.value), (action) => ({
                                    kind: "pos",
                                    action,
                                    id: row.id,
                                    name: row.name,
                                })),
                        },
                    ]}
                />
                {current.posTerminalCount > current.posTerminals.length && (
                    <span
                        style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}
                    >{`${t("Showing the latest")} ${current.posTerminals.length} / ${current.posTerminalCount}`}</span>
                )}
            </div>
        );

        const targetMode = (): GovernanceMode => pendingTarget.value?.action.mode ?? "immediate";
        const targetTitle = (): string => {
            const target = pendingTarget.value;
            if (!target) return "";
            return target.kind === "application" ? t(target.action.label) : `${t(target.action.label)} · ${target.name}`;
        };
        const targetDescription = (): string => {
            const target = pendingTarget.value;
            if (!target) return "";
            if (target.kind === "token")
                return t("A revoked token stops working at once and cannot be restored. The merchant must create a new one.");
            if (target.kind === "link") return t("A cancelled payment link can no longer be paid and cannot be reactivated.");
            if (target.action.mode === "approval") return t("Restoring access needs an independent checker.");
            return t("Restricting access takes effect immediately.");
        };

        return (): VNodeChild => {
            const current = application.value;
            return (
                <>
                    <PgPage>
                        <PgStack gap="lg">
                            <PageHeader
                                title={current?.name || t("Application")}
                                subtitle={current?.merchant.tradeName || current?.merchant.legalName || ""}
                            >
                                <PgButton variant="text" onClick={() => void router.push({ name: "Applications" })}>
                                    {t("Applications")}
                                </PgButton>
                                {actions.value.map((action) => (
                                    <PgButton
                                        key={action.key}
                                        variant="tonal"
                                        color={action.danger ? "error" : "primary"}
                                        prependIcon={action.icon}
                                        disabled={action.disabled}
                                        {...{ title: action.disabledReason ? t(action.disabledReason) : undefined }}
                                        onClick={() => runAction(action)}
                                    >
                                        {t(action.label)}
                                    </PgButton>
                                ))}
                            </PageHeader>
                            {loading.value && !current ? (
                                <StateView loading />
                            ) : error.value ? (
                                <StateView error={error.value} onRetry={() => applicationId.value && void load(applicationId.value)} />
                            ) : current ? (
                                <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
                                    <SegmentedTabs
                                        modelValue={tab.value}
                                        ariaLabel={t("Application sections")}
                                        tabs={[
                                            { value: "config", label: t("Configuration and allowlists") },
                                            { value: "tokens", label: t("API tokens"), count: current.accessTokenCount },
                                            { value: "links", label: t("Payment links"), count: current.paymentLinkCount },
                                            { value: "pos", label: t("POS terminals"), count: current.posTerminalCount },
                                        ]}
                                        onUpdate:modelValue={(value: string) => void router.replace({ query: { tab: value } })}
                                    />
                                    {tab.value === "config" && renderConfig(current)}
                                    {tab.value === "tokens" && renderTokens(current)}
                                    {tab.value === "links" && renderLinks(current)}
                                    {tab.value === "pos" && renderPos(current)}
                                </div>
                            ) : null}
                        </PgStack>
                    </PgPage>

                    <ReasonModal
                        modelValue={pendingTarget.value !== null}
                        onUpdate:modelValue={(value: boolean) => {
                            if (!value) pendingTarget.value = null;
                        }}
                        title={targetTitle()}
                        description={targetDescription()}
                        mode={targetMode()}
                        danger={pendingTarget.value?.action.danger ?? false}
                        submitLabel={pendingTarget.value ? t(pendingTarget.value.action.label) : ""}
                        loading={submitting.value}
                        errorMessage={modalError.value}
                        onSubmit={(reason: string) => void submit(reason)}
                    >
                        <FormChecklist
                            checks={[...ACCESS_ACTION_CHECKS]}
                            modelValue={actionChecklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (actionChecklist.value = value)}
                            show={showChecklists}
                            title={t("Access action checklist")}
                            complete={actionChecklistComplete.value}
                            incompleteMessage={t("Complete all access action checklist items before submitting")}
                        />
                    </ReasonModal>

                    <ApplicationPolicyModal
                        modelValue={policyOpen.value}
                        application={policyApplication.value}
                        onUpdate:modelValue={(value: boolean) => (policyOpen.value = value)}
                        onSubmitted={(outcome: Awaited<ReturnType<typeof runGoverned>>) => void afterMutation(outcome)}
                    />
                </>
            );
        };
    },
});
