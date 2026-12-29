import {
    DescriptionList,
    EmptyState,
    FormChecklist,
    FormModal,
    MetricStrip,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgApiTable,
    PgButton,
    PgExpansionPanel,
    PgExpansionPanels,
    PgMenu,
    PgPage,
    PgProviderBadge,
    PgStack,
    PgTable,
    PgTimeline,
    PgTimelineItem,
    SegmentedTabs,
    StateView,
    StatusBadge,
    SurfaceCard,
    TableRowActions,
    formatHumanStatus,
    type MetricItem,
    type TableHeader,
} from "@pg/ui";
import { computed, ref, watch, type VNodeChild } from "vue";
import { defineComponent } from "@/utils/dc";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import { areChecklistsVisible } from "@/constants/env";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { goBack, relatedRouteName } from "@/utils/navigation";
import { LedgerRefLink } from "@/components/ledger/LedgerRefLink";
import { formatDateTime, toBadgeTone } from "@/pages/merchants/components/commerceBits";
import { RestrictedValue } from "@/pages/merchants/components/commerceBits";
import { PayloadRows, payloadPropsOfText, sectionTitleKey } from "@/pages/transactions/components/PayloadRows";
import { flattenPayload, formatDuration, httpStatusTone, sectionsOfRequest } from "@/pages/transactions/payloadRows";
import { buildRetryGroupView, footerActionsFor, outcomeGroupOf } from "@/pages/transactions/lifecycle";
import { platformEarnings } from "./earnings";
import type { AttemptDetail, InboundEventRow, StepLogRow } from "@/pages/transactions/types";
import { tableRegistry } from "@/tables/tableRegistry";
import { inboundEventFilters } from "@/tables/registry/ledgerOps";
import type { TableFilter } from "@pg/ui";

type TabKey = "overview" | "lifecycle" | "financials" | "related" | "diagnostics";

type TimelineEvent = {
    at: string;
    title: string;
    detail?: string;
    tone: "success" | "warning" | "danger" | "info" | "neutral";
};

type AttemptAdjustmentRow = {
    id: string;
    type: string;
    state: string;
    amount: string;
    currency: string;
    reason: string;
    createdAt: string;
    journalEntryId: string | null;
    approvalRequestId: string | null;
    approvalState: string | null;
};

type AttemptDisputeRow = {
    id: string;
    externalDisputeRef: string;
    disputeRef: string;
    status: string;
    state: string;
    reasonCode: string | null;
    amount: string;
    currency: string;
    openedAt: string;
    evidenceDueAt: string | null;
    evidenceOverdue: boolean;
    attemptId: string;
    attemptReference: string | null;
};

type AttemptCaseRow = {
    id: string;
    caseRef: string;
    caseType: string;
    titleText: string;
    state: string;
    priority: string;
    slaDueAt: string;
    openedAt: string;
};

const parseTab = (value: unknown): TabKey => {
    const raw = Array.isArray(value) ? value[0] : value;
    return ["overview", "lifecycle", "financials", "related", "diagnostics"].includes(String(raw))
        ? (String(raw) as TabKey)
        : "overview";
};

const scoped = (filters: TableFilter[], exclude: string[]): TableFilter[] =>
    filters.filter((filter) => !exclude.includes(filter.key));

/**
 * Payment attempt investigation workspace: answers what happened, who was paid, how much
 * the customer/merchant/provider moved, what settled, and what can safely be done next.
 */
export default defineComponent({
    name: "PaymentAttemptDetailPage",
    rerender: true,
    setup() {
        const route = useRoute();
        const router = useRouter();
        const { t } = useLocale();
        const activeId = computed(() => String(route.params.id ?? ""));
        const isSandboxMirror = computed(() => route.meta.sandboxMirror === true);
        const detail = ref<AttemptDetail | null>(null);
        const loading = ref(false);
        const refreshing = ref(false);
        const error = ref<string | null>(null);
        const inquiryOpen = ref(false);
        const inquiryChecklist = ref<Record<string, boolean>>({});
        const inquiring = ref(false);
        const showChecklists = areChecklistsVisible();
        const inquiryChecks = [
            { key: "INQUIRY_ELIGIBILITY_VERIFIED", label: "Attempt status and inquiry eligibility verified" },
            { key: "PAYMENT_STATE_REVIEWED", label: "Current payment state reviewed" },
            { key: "GATEWAY_CONTACT_CONFIRMED", label: "Gateway status inquiry confirmed" },
        ] as const;
        const inquiryChecklistComplete = computed(
            () => !showChecklists || inquiryChecks.every((check) => inquiryChecklist.value[check.key] === true),
        );
        let requestSeq = 0;

        const requestedTab = computed<TabKey>(() => parseTab(route.query.tab));
        const setTab = (value: string) => {
            const next = parseTab(value);
            void router.replace({ query: next === "overview" ? {} : { tab: next } });
        };

        const load = async (id: string, silent = false) => {
            const seq = ++requestSeq;
            error.value = null;
            if (!silent) loading.value = true;
            else refreshing.value = true;
            if (!silent) detail.value = null;
            try {
                const response = await api.get(urlsMap.attemptDetail(id));
                if (seq !== requestSeq) return;
                detail.value = (response.data?.data ?? response.data) as AttemptDetail;
            } catch (cause) {
                if (seq !== requestSeq) return;
                error.value = extractApiErrorMessage(cause);
                if (!silent) detail.value = null;
            } finally {
                if (seq === requestSeq) {
                    loading.value = false;
                    refreshing.value = false;
                }
            }
        };

        watch(
            activeId,
            (id, previous) => {
                inquiryOpen.value = false;
                inquiryChecklist.value = {};
                if (!id) {
                    requestSeq += 1;
                    detail.value = null;
                    error.value = null;
                    loading.value = false;
                    return;
                }
                if (previous && previous !== id) {
                    const query = requestedTab.value === "overview" ? {} : { tab: requestedTab.value };
                    void router.replace({ query });
                }
                void load(id);
            },
            { immediate: true },
        );

        const refreshAll = () => {
            if (activeId.value) void load(activeId.value, true);
        };

        const go = (name: string, params?: Record<string, string>, query?: Record<string, string>) =>
            void router.push({ name: relatedRouteName(route, name), params, query });

        const redacted = (field: string): boolean => detail.value?.redactedFields.includes(field) === true;

        const restricted = () => (
            <span style={{ color: "var(--pg-ink-faint)", fontSize: "12.5px" }}>{t("Restricted")}</span>
        );
        const money = (value: string | null | undefined, currency: string, hiddenField = "amounts") =>
            redacted(hiddenField) ? restricted() : <MoneyDisplay amount={value ?? null} currency={currency} />;
        const moneyLg = (value: string | null | undefined, currency: string, hiddenField = "amounts") =>
            redacted(hiddenField) ? restricted() : <MoneyDisplay amount={value ?? null} currency={currency} size="lg" />;
        const reference = (value: string | null | undefined, hiddenField: string) =>
            redacted(hiddenField) ? restricted() : value ? <MonoRef value={value} /> : "—";

        const canInquirePermission = computed(() => hasOneOfAuthorities(["attempt:inquire"]));
        const canAdjustPermission = computed(() => hasOneOfAuthorities(["finance:write"]));
        const canDisputePermission = computed(() => hasOneOfAuthorities(["dispute:write"]));
        const canReadCases = computed(() => hasOneOfAuthorities(["case:read", "operator:read"]));
        const canReadDisputes = computed(() => hasOneOfAuthorities(["dispute:read", "finance:read"]));
        const canReadAdjustments = computed(() => hasOneOfAuthorities(["finance:read", "adjustments.propose"]));

        const footerActions = computed(() =>
            footerActionsFor({
                status: detail.value?.attempt.status,
                canInquire: canInquirePermission.value,
                canAdjust: canAdjustPermission.value,
                canDispute: canDisputePermission.value,
                inquiryEligible: detail.value?.inquiryEligibility?.eligible,
            }),
        );
        const canInquireNow = computed(() => footerActions.value.includes("inquire"));
        const canAdjustNow = computed(() => footerActions.value.includes("adjustment"));
        const canDisputeNow = computed(() => footerActions.value.includes("dispute"));

        const openInquiry = () => {
            if (inquiring.value) return;
            inquiryChecklist.value = {};
            inquiryOpen.value = true;
        };

        const inquire = async () => {
            const id = activeId.value;
            if (!id || inquiring.value) return;
            if (!inquiryChecklistComplete.value) {
                showSnackBar({ type: "warning", message: t("Complete all inquiry checklist items before continuing") });
                return;
            }
            const checklist = inquiryChecks.filter((check) => inquiryChecklist.value[check.key]).map((check) => check.key);
            inquiring.value = true;
            try {
                await api.post(urlsMap.attemptInquire(id), { checklist });
                showSnackBar({ type: "success", message: t("Attempt inquiry scheduled") });
                inquiryOpen.value = false;
                if (activeId.value === id) await load(id, true);
            } catch (cause) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(cause) });
            } finally {
                inquiring.value = false;
            }
        };

        const plane = computed(() => (detail.value?.attempt.env === "SANDBOX" || isSandboxMirror.value ? "SANDBOX" : "LIVE"));

        const metrics = computed<MetricItem[]>(() => {
            const data = detail.value;
            if (!data) return [];
            const attempt = data.attempt;
            const currency = attempt.currency;
            const hidden = redacted("amounts");
            const m = (key: string, label: string, amount: string | null | undefined, subLabel?: string): MetricItem =>
                hidden
                    ? { key, label, value: t("Restricted"), subLabel: t("Hidden for your role") }
                    : amount === null || amount === undefined
                      ? { key, label, value: "—", subLabel }
                      : { key, label, moneyAmount: amount, currency, subLabel };
            return [
                m("charged", t("Total charged"), attempt.totalChargedAmount, `${t("Requested")}: ${attempt.requestedAmount ?? "—"}`),
                m("settled", t("Settled"), attempt.settledAmount, t("Amount settled by the provider")),
                m("gatewayFee", t("Gateway fee"), attempt.gatewayFeeAmount, t("Charged by the gateway")),
                m("commission", t("Platform commission"), attempt.platformCommissionAmount, t("Before processing costs")),
                m("earnings", t("Platform net revenue"), attempt.currentNetRevenue, t("After posted adjustments")),
                m("net", t("Net to merchant"), attempt.netMerchantAmount, t("After fees and commission")),
            ];
        });

        // ------------------------------------------------------------------ header derivation
        const outcomeTone = computed<"success" | "warning" | "danger" | "neutral">(() => {
            const status = detail.value?.attempt.status ?? "";
            if (["SUCCEEDED", "PARTIALLY_REFUNDED"].includes(status)) return "success";
            if (["FAILED", "CANCELLED", "BLOCKED", "EXPIRED", "REFUNDED", "DISPUTED"].includes(status)) return "danger";
            if (["UNKNOWN", "VERIFYING"].includes(status)) return "warning";
            return "neutral";
        });

        const statusMessage = computed(() => {
            const attempt = detail.value?.attempt;
            if (!attempt) return "";
            if (attempt.substatus) return formatHumanStatus(attempt.substatus);
            if (attempt.canonicalError) return formatHumanStatus(attempt.canonicalError);
            return "";
        });

        // ------------------------------------------------------------------ overview
        const renderOverview = (data: AttemptDetail): VNodeChild => {
            const attempt = data.attempt;
            const currency = attempt.currency;
            const customer = flattenPayload(attempt.customerFieldsMasked ?? {});
            const inquiryEligible = data.inquiryEligibility?.eligible === true;
            const eligibilityReason = data.inquiryEligibility?.reason
                ? formatHumanStatus(data.inquiryEligibility.reason)
                : "";
            return (
                <PgStack gap="lg">
                    {statusMessage.value && (
                        <PgAlert tone={outcomeTone.value === "danger" ? "danger" : outcomeTone.value === "warning" ? "warning" : "info"} density="compact">
                            {statusMessage.value}
                        </PgAlert>
                    )}
                    <div
                        style={{
                            display: "grid",
                            gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                            gap: "var(--pg-space-section)",
                            alignItems: "start",
                        }}
                    >
                        <SurfaceCard title={t("Payment outcome")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Status"),
                                        value: (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <StatusBadge
                                                    status={attempt.status}
                                                    label={formatHumanStatus(attempt.status)}
                                                    toneOverride={toBadgeTone(attempt.status)}
                                                />
                                                <StatusBadge
                                                    status={attempt.env}
                                                    label={attempt.env}
                                                    toneOverride={attempt.env === "LIVE" ? "warning" : "info"}
                                                    showDot={false}
                                                />
                                            </span>
                                        ),
                                    },
                                    { label: t("Substatus"), value: attempt.substatus ? formatHumanStatus(attempt.substatus) : "—" },
                                    {
                                        label: t("Failure explanation"),
                                        value: attempt.canonicalError ? formatHumanStatus(attempt.canonicalError) : t("None"),
                                    },
                                    {
                                        label: t("Payment mode"),
                                        value: attempt.subMode
                                            ? `${formatHumanStatus(attempt.mode)} · ${formatHumanStatus(attempt.subMode)}`
                                            : formatHumanStatus(attempt.mode),
                                    },
                                    {
                                        label: t("Provider"),
                                        value:
                                            attempt.providerSource || attempt.providerEnvironment ? (
                                                <PgProviderBadge
                                                    providerSource={attempt.providerSource ?? undefined}
                                                    providerEnvironment={attempt.providerEnvironment ?? undefined}
                                                    executionPlane={plane.value}
                                                    showEnvironment={true}
                                                    showPlane={true}
                                                    size="sm"
                                                />
                                            ) : (
                                                "—"
                                            ),
                                    },
                                    {
                                        label: t("OTP attempts"),
                                        value: attempt.otpAttempts === null || attempt.otpAttempts === undefined ? "—" : String(attempt.otpAttempts),
                                    },
                                    {
                                        label: t("Point of no return"),
                                        value: attempt.pointOfNoReturn ? t("Reached") : t("Not reached"),
                                    },
                                    { label: t("Created"), value: formatDateTime(attempt.createdAt) },
                                    { label: t("Last updated"), value: formatDateTime(attempt.updatedAt) },
                                    {
                                        label: t("Completed at"),
                                        value: attempt.terminalAt ? formatDateTime(attempt.terminalAt) : "—",
                                    },
                                    { label: t("Expires"), value: formatDateTime(attempt.expiresAt) },
                                    ...(attempt.graceExpiresAt
                                        ? [{ label: t("Grace expires"), value: formatDateTime(attempt.graceExpiresAt) }]
                                        : []),
                                    ...(attempt.nextCheckAt
                                        ? [{ label: t("Next check"), value: formatDateTime(attempt.nextCheckAt) }]
                                        : []),
                                    { label: t("Attempt ID"), value: <MonoRef value={attempt.id} truncate={26} /> },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Parties and routing")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Merchant"),
                                        value: (
                                            <PgButton size="small" variant="text" onClick={() => go("MerchantDetail", { id: data.merchant.id })}>
                                                {data.merchant.tradeName || data.merchant.legalName}
                                            </PgButton>
                                        ),
                                    },
                                    {
                                        label: t("Merchant application"),
                                        value: (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton
                                                    size="small"
                                                    variant="text"
                                                    onClick={() => go("ApplicationDetail", { id: data.application.id })}
                                                >
                                                    {data.application.name}
                                                </PgButton>
                                                <StatusBadge
                                                    status={data.application.status}
                                                    label={formatHumanStatus(data.application.status)}
                                                    toneOverride={toBadgeTone(data.application.status)}
                                                    showDot={false}
                                                />
                                            </span>
                                        ),
                                    },
                                    {
                                        label: t("Payment link"),
                                        value: attempt.link ? (
                                            <PgButton
                                                size="small"
                                                variant="text"
                                                onClick={() => go("PaymentLinkDetail", { id: attempt.link!.id })}
                                            >
                                                {attempt.link.key}
                                            </PgButton>
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    {
                                        label: t("Settlement wallet"),
                                        value: attempt.walletId ? (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton
                                                    size="small"
                                                    variant="text"
                                                    onClick={() => go("WalletDetail", { id: attempt.walletId! })}
                                                >
                                                    {t("Open wallet")}
                                                </PgButton>
                                                <MonoRef value={attempt.walletId} truncate={14} />
                                            </span>
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    {
                                        label: t("Wallet GL account"),
                                        value: attempt.walletGlAccountId ? (
                                            <PgButton
                                                size="small"
                                                variant="text"
                                                onClick={() => go("GlAccountDetail", { id: attempt.walletGlAccountId! })}
                                            >
                                                {t("Open GL account")}
                                            </PgButton>
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    { label: t("Rail"), value: `${data.rail.nameEn} · ${data.rail.code}` },
                                    { label: t("Gateway"), value: `${data.gateway.name} · ${data.gateway.code}` },
                                    { label: t("Fee bearer"), value: attempt.feeBearer ? formatHumanStatus(attempt.feeBearer) : "—" },
                                    {
                                        label: t("Settlement target"),
                                        value: attempt.settlementTarget ? formatHumanStatus(attempt.settlementTarget) : "—",
                                    },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Customer information (masked)")}>
                            {customer.rows.length > 0 ? (
                                <PayloadRows
                                    rows={customer.rows}
                                    truncated={customer.truncated}
                                    emptyLabel={t("No customer fields recorded")}
                                />
                            ) : (
                                <EmptyState
                                    title={t("No customer fields recorded")}
                                    description={t("Customer-supplied fields are masked and stored only when collected.")}
                                />
                            )}
                        </SurfaceCard>

                        <SurfaceCard title={t("Next steps")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Gateway status inquiry"),
                                        value:
                                            data.gatewaySupportsStatusCheck === false ? (
                                                <span>{t("Gateway does not support status inquiry")}</span>
                                            ) : inquiryEligible ? (
                                                <StatusBadge status="ELIGIBLE" label={t("Eligible for inquiry")} toneOverride="success" />
                                            ) : (
                                                <span>
                                                    {t("Not eligible")}
                                                    {eligibilityReason ? ` · ${eligibilityReason}` : ""}
                                                </span>
                                            ),
                                    },
                                    {
                                        label: t("Operator cases"),
                                        value: (
                                            <PgButton size="small" variant="text" onClick={() => setTab("related")}>
                                                {data.operatorCases.length} {t("related cases")}
                                            </PgButton>
                                        ),
                                    },
                                    {
                                        label: t("Disputes"),
                                        value: (
                                            <PgButton size="small" variant="text" onClick={() => setTab("related")}>
                                                {data.disputes.length} {t("disputes")}
                                            </PgButton>
                                        ),
                                    },
                                    {
                                        label: t("Adjustments and refunds"),
                                        value: (
                                            <PgButton size="small" variant="text" onClick={() => setTab("related")}>
                                                {data.adjustments.length} {t("adjustments")}
                                            </PgButton>
                                        ),
                                    },
                                    {
                                        label: t("Masked data"),
                                        value:
                                            data.redactedFields.length > 0
                                                ? t("Some fields are restricted for your role")
                                                : t("Visible according to your role"),
                                    },
                                ]}
                            />
                        </SurfaceCard>
                    </div>
                </PgStack>
            );
        };

        // ------------------------------------------------------------------ lifecycle
        const timeline = computed<TimelineEvent[]>(() => {
            const data = detail.value;
            if (!data) return [];
            const attempt = data.attempt;
            const events: TimelineEvent[] = [];
            events.push({
                at: attempt.createdAt,
                title: t("Attempt created"),
                detail: `${formatHumanStatus(attempt.mode)} · ${attempt.reference}`,
                tone: "info",
            });
            if (attempt.lastOtpSentAt) {
                events.push({
                    at: attempt.lastOtpSentAt,
                    title: t("OTP sent"),
                    detail: `${t("OTP attempts")}: ${attempt.otpAttempts ?? 0}`,
                    tone: "info",
                });
            }
            for (const log of data.stepLogs) {
                const outcome = String(log.outcome ?? "").toUpperCase();
                const failed = ["FAILED", "ERROR", "TIMEOUT", "DECLINED", "REJECTED", "CANCELLED"].some((word) =>
                    outcome.includes(word),
                );
                const succeeded = ["SUCCEEDED", "ACCEPTED", "OK", "CONFIRMED", "COMPLETED", "PAID"].some((word) =>
                    outcome.includes(word),
                );
                events.push({
                    at: log.createdAt,
                    title: `${formatHumanStatus(log.phase)} · ${log.stepId ?? t("Gateway step")}`,
                    detail: [
                        formatHumanStatus(log.outcome),
                        log.httpStatus !== null ? `HTTP ${log.httpStatus}` : null,
                        log.durationMs !== null ? formatDuration(log.durationMs) : null,
                    ]
                        .filter(Boolean)
                        .join(" · "),
                    tone: failed ? "danger" : succeeded ? "success" : "info",
                });
            }
            if (attempt.firstUnknownAt) {
                events.push({
                    at: attempt.firstUnknownAt,
                    title: t("Marked UNKNOWN"),
                    detail: t("Provider state could not be confirmed"),
                    tone: "warning",
                });
            }
            for (const event of data.inboundEvents) {
                events.push({
                    at: event.receivedAt,
                    title: t("Inbound webhook received"),
                    detail: [
                        event.gateway.name,
                        event.verified ? t("Signature verified") : t("Signature not verified"),
                        event.processingResult ? formatHumanStatus(event.processingResult) : t("Not processed"),
                    ].join(" · "),
                    tone: event.verified ? "success" : "danger",
                });
            }
            for (const adjustment of data.adjustments) {
                const amount = redacted("amounts") ? "" : ` · ${adjustment.amount} ${attempt.currency}`;
                events.push({
                    at: adjustment.createdAt,
                    title: `${t("Adjustment recorded")} · ${formatHumanStatus(adjustment.type)}`,
                    detail: `${formatHumanStatus(adjustment.state)}${amount}`,
                    tone: adjustment.state === "EXECUTED" ? "success" : "info",
                });
            }
            for (const dispute of data.disputes) {
                const amount = redacted("amounts") ? "" : ` · ${dispute.disputedAmount} ${attempt.currency}`;
                events.push({
                    at: dispute.createdAt,
                    title: t("Dispute opened"),
                    detail: `${formatHumanStatus(dispute.status)}${dispute.reasonCode ? ` · ${formatHumanStatus(dispute.reasonCode)}` : ""}${amount}`,
                    tone: "warning",
                });
            }
            const terminalAt = attempt.terminalAt ?? attempt.firstTerminalAt;
            if (terminalAt) {
                events.push({
                    at: terminalAt,
                    title: `${t("Terminal outcome")}: ${formatHumanStatus(attempt.status)}`,
                    detail: attempt.canonicalError ? formatHumanStatus(attempt.canonicalError) : attempt.substatus ? formatHumanStatus(attempt.substatus) : undefined,
                    tone: outcomeTone.value === "danger" ? "danger" : outcomeTone.value === "success" ? "success" : "warning",
                });
            }
            return events.sort((left, right) => {
                const a = Date.parse(left.at);
                const b = Date.parse(right.at);
                if (Number.isNaN(a) && Number.isNaN(b)) return 0;
                if (Number.isNaN(a)) return 1;
                if (Number.isNaN(b)) return -1;
                return a - b;
            });
        });

        const retryGroupTable = (data: AttemptDetail): VNodeChild => {
            const group = data.attemptGroup;
            if (!group) {
                return (
                    <EmptyState
                        title={t("No retry group")}
                        description={t("This attempt is not part of a checkout retry group.")}
                    />
                );
            }
            const view = buildRetryGroupView(group.attempts, data.attempt.id);
            const headers: TableHeader<(typeof group.attempts)[number]>[] = [
                {
                    key: "status",
                    label: "Status",
                    value: (row) => row.status,
                    Value: ({ row }) => (
                        <StatusBadge status={row.status} label={formatHumanStatus(row.status)} toneOverride={toBadgeTone(row.status)} />
                    ),
                },
                {
                    key: "amount",
                    label: "Amount",
                    value: (row) => row.requestedAmount ?? "",
                    Value: ({ row }) =>
                        row.requestedAmount && !redacted("amounts") ? (
                            <MoneyDisplay amount={row.requestedAmount} currency={data.attempt.currency} size="sm" />
                        ) : row.requestedAmount === null ? (
                            <RestrictedValue />
                        ) : (
                            "—"
                        ),
                },
                {
                    key: "createdAt",
                    label: "Created",
                    value: (row) => row.createdAt,
                    Value: ({ row }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
                },
                {
                    key: "actions",
                    label: "",
                    sortable: false,
                    Value: ({ row }) =>
                        row.id === data.attempt.id ? (
                            <StatusBadge status="CURRENT" label={t("This attempt")} toneOverride="info" showDot={false} />
                        ) : (
                            <PgButton
                                size="small"
                                variant="text"
                                onClick={() => go("PaymentAttemptDetail", { id: row.id })}
                            >
                                {t("Open attempt")}
                            </PgButton>
                        ),
                },
            ];
            return (
                <PgStack gap="md">
                    <span style={{ fontSize: "12.5px", color: "var(--pg-ink-secondary)" }}>
                        {t("Attempts of the same payer on this payment link")}: {view.attempts.length} ·{" "}
                        {t("Successful")}: {group.successCount}
                    </span>
                    {view.recoveredAfterFailure && (
                        <PgAlert tone="info" density="compact">
                            {t("The customer failed on an earlier attempt and then paid successfully on another rail or retry.")}
                        </PgAlert>
                    )}
                    <PgTable
                        headers={headers}
                        data={view.attempts}
                        rowKey={(row) => row.id}
                        searchable={false}
                    />
                    {outcomeGroupOf(data.attempt.status) === "failed" && !view.anySucceeded && (
                        <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                            {t("No attempt of this payer has succeeded yet.")}
                        </span>
                    )}
                </PgStack>
            );
        };

        const renderLifecycle = (data: AttemptDetail): VNodeChild => (
            <PgStack gap="lg">
                <SurfaceCard
                    title={t("Payment lifecycle")}
                    subtitle={t("Recorded events in chronological order, from creation through gateway steps and webhooks to the terminal outcome.")}
                >
                    {timeline.value.length === 0 ? (
                        <EmptyState title={t("No lifecycle events recorded")} />
                    ) : (
                        <PgTimeline density="compact" side="end">
                            {timeline.value.map((event, index) => (
                                <PgTimelineItem
                                    key={`${event.at}-${index}`}
                                    dotColor={
                                        event.tone === "danger"
                                            ? "error"
                                            : event.tone === "success"
                                              ? "success"
                                              : event.tone === "warning"
                                                ? "warning"
                                                : "primary"
                                    }
                                    size="x-small"
                                >
                                    <PgStack gap="xs">
                                        <span style={{ fontSize: "13px", fontWeight: 600 }}>{event.title}</span>
                                        <span style={{ fontSize: "11.5px", color: "var(--pg-ink-muted)" }}>
                                            {formatDateTime(event.at)}
                                            {event.detail ? ` · ${event.detail}` : ""}
                                        </span>
                                    </PgStack>
                                </PgTimelineItem>
                            ))}
                        </PgTimeline>
                    )}
                </SurfaceCard>
                <SurfaceCard
                    title={t("Checkout retry group")}
                    subtitle={t("Attempts of the same payer on this payment link.")}
                >
                    {retryGroupTable(data)}
                </SurfaceCard>
            </PgStack>
        );

        // ------------------------------------------------------------------ financials
        const renderFinancials = (data: AttemptDetail): VNodeChild => {
            const attempt = data.attempt;
            const currency = attempt.currency;
            const restrictedAmounts = redacted("amounts");
            const earnings = platformEarnings(attempt, restrictedAmounts);
            const exact = (value: string, highlight = false) => (
                <MoneyDisplay amount={value} currency={currency} decimals={4} size={highlight ? "lg" : "md"} colorSign={highlight} />
            );
            return (
                <PgStack gap="lg">
                    <div
                        style={{
                            display: "grid",
                            gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                            gap: "var(--pg-space-section)",
                            alignItems: "start",
                        }}
                    >
                        <SurfaceCard title={t("Amount breakdown")}>
                            <DescriptionList
                                items={[
                                    { label: t("Requested"), value: money(attempt.requestedAmount, currency) },
                                    { label: t("Surcharge"), value: money(attempt.surchargeAmount, currency) },
                                    { label: t("Total charged"), value: moneyLg(attempt.totalChargedAmount, currency) },
                                    { label: t("Gateway fee"), value: money(attempt.gatewayFeeAmount, currency) },
                                    { label: t("Platform commission"), value: money(attempt.platformCommissionAmount, currency) },
                                    { label: t("Net to merchant"), value: money(attempt.netMerchantAmount, currency) },
                                    { label: t("Settled amount"), value: money(attempt.settledAmount, currency) },
                                    { label: t("Currency"), value: currency },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Platform earnings")}>
                            {restrictedAmounts ? restricted() : !earnings ? (
                                <PgAlert tone="neutral" density="compact">{t("No confirmation journal is available for this payment.")}</PgAlert>
                            ) : (
                                <PgStack gap="sm">
                                    <DescriptionList items={[
                                        { label: t("Platform net revenue"), value: exact(earnings.current, true) },
                                        { label: t("Gross commission"), value: exact(earnings.income) },
                                        { label: t("Processing cost"), value: exact(earnings.cost) },
                                        { label: t("Net revenue at confirmation"), value: exact(earnings.net) },
                                        { label: t("Posted revenue adjustments"), value: exact(earnings.adjustment) },
                                        { label: t("Commission rate"), value: <bdi dir="ltr">{earnings.commissionRate}</bdi> },
                                        { label: t("Gateway cost rate"), value: <bdi dir="ltr">{earnings.costRate}</bdi> },
                                        { label: t("Effective earning rate"), value: <bdi dir="ltr">{earnings.effectiveRate}</bdi> },
                                        { label: t("Commission margin"), value: <bdi dir="ltr">{earnings.margin}</bdi> },
                                    ]} />
                                    <PgAlert tone="info" density="compact">
                                        {t("Rates use the amount charged at confirmation. Margin uses gross commission. Net revenue includes posted commission and fee adjustments.")}
                                    </PgAlert>
                                </PgStack>
                            )}
                        </SurfaceCard>

                        <SurfaceCard title={t("Settlement and ledger")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Settlement wallet"),
                                        value: attempt.walletId ? (
                                            <PgButton size="small" variant="text" onClick={() => go("WalletDetail", { id: attempt.walletId! })}>
                                                {t("Open wallet")}
                                            </PgButton>
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    {
                                        label: t("Wallet GL account"),
                                        value: attempt.walletGlAccountId ? (
                                            <PgButton
                                                size="small"
                                                variant="text"
                                                onClick={() => go("GlAccountDetail", { id: attempt.walletGlAccountId! })}
                                            >
                                                {t("Open GL account")}
                                            </PgButton>
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    {
                                        label: t("Journal entry"),
                                        value: redacted("ledgerEntryId") ? (
                                            restricted()
                                        ) : attempt.ledgerEntryId ? (
                                            <LedgerRefLink
                                                value={attempt.ledgerEntryId}
                                                truncate={16}
                                                label={t("Open journal entry")}
                                                onOpen={(id: string) => go("JournalEntryDetail", { id })}
                                            />
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    {
                                        label: t("Settlement target"),
                                        value: attempt.settlementTarget ? formatHumanStatus(attempt.settlementTarget) : "—",
                                    },
                                    {
                                        label: t("Fee bearer"),
                                        value: attempt.feeBearer ? formatHumanStatus(attempt.feeBearer) : "—",
                                    },
                                    {
                                        label: t("Gateway amount sent"),
                                        value: restrictedAmounts ? restricted() : money(attempt.gatewayAmountWire ?? null, currency),
                                    },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Provider and network references")}>
                            <DescriptionList
                                items={[
                                    { label: t("Payment reference"), value: <MonoRef value={attempt.reference} /> },
                                    { label: t("Provider reference"), value: reference(attempt.providerReference, "providerReference") },
                                    { label: t("Network reference"), value: reference(attempt.networkReference, "networkReference") },
                                    { label: t("Gateway reference"), value: reference(attempt.gatewayReference, "gatewayReference") },
                                    { label: t("Idempotency key"), value: attempt.idempotencyKey ? <MonoRef value={attempt.idempotencyKey} truncate={26} /> : "—" },
                                ]}
                            />
                        </SurfaceCard>
                    </div>

                    {(() => {
                        const wpv = data.walletPostingVerification;
                        if (!wpv) return null;
                        if (wpv.status === "RESTRICTED") {
                            return (
                                <SurfaceCard title={t("Wallet posting verification")}>
                                    {restricted()}
                                </SurfaceCard>
                            );
                        }
                        const badStatuses = ["ACCOUNT_MISMATCH", "MISSING_POSTING", "AMOUNT_MISMATCH", "MULTIPLE_POSTINGS"];
                        const isMismatch = badStatuses.includes(wpv.status);
                        const wpvTone = isMismatch
                            ? "danger"
                            : wpv.status === "VERIFIED"
                                ? "success"
                                : wpv.status === "PENDING"
                                    ? "neutral"
                                    : "warning";
                        const wpvCurrency = wpv.currency || currency;
                        return (
                            <SurfaceCard
                                title={t("Wallet posting verification")}
                                subtitle={t("Compares the payment's intended settlement wallet against the actual posted journal credit.")}
                            >
                                <PgStack gap="md">
                                    <span style={{ display: "inline-flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                                        <StatusBadge
                                            status={wpv.status}
                                            label={formatHumanStatus(wpv.status)}
                                            toneOverride={wpvTone}
                                        />
                                        {wpv.findingId && (
                                            <PgButton
                                                size="small"
                                                variant="tonal"
                                                prependIcon="mdi-shield-alert-outline"
                                                onClick={() => go("FinancialIntegrity")}
                                            >
                                                {t("Open Financial Integrity")}
                                            </PgButton>
                                        )}
                                    </span>
                                    {isMismatch && (
                                        <PgAlert tone="danger">
                                            {t("This payment's confirmation journal does not match its intended wallet posting. Do not rely on the wallet balance until reviewed and reclassified through maker-checker.")}
                                        </PgAlert>
                                    )}
                                    <DescriptionList
                                        columns={2}
                                        items={[
                                            {
                                                label: t("Intended wallet"),
                                                value: wpv.intendedWalletId ? (
                                                    <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                        <PgButton size="small" variant="text" onClick={() => go("WalletDetail", { id: wpv.intendedWalletId! })}>
                                                            {wpv.intendedWalletName || t("Open wallet")}
                                                        </PgButton>
                                                        <MonoRef value={wpv.intendedWalletId} truncate={14} />
                                                    </span>
                                                ) : "—",
                                            },
                                            {
                                                label: t("Intended wallet GL"),
                                                value: wpv.intendedWalletGlAccountId ? (
                                                    <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                        <PgButton size="small" variant="text" onClick={() => go("GlAccountDetail", { id: wpv.intendedWalletGlAccountId! })}>
                                                            {t("Open GL account")}
                                                        </PgButton>
                                                        <MonoRef value={wpv.intendedWalletGlAccountId} truncate={14} />
                                                    </span>
                                                ) : "—",
                                            },
                                            {
                                                label: t("Actual credited wallet"),
                                                value: wpv.actualCreditedWalletId ? (
                                                    <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                        <PgButton size="small" variant="text" onClick={() => go("WalletDetail", { id: wpv.actualCreditedWalletId! })}>
                                                            {wpv.actualCreditedWalletName || t("Open wallet")}
                                                        </PgButton>
                                                        <MonoRef value={wpv.actualCreditedWalletId} truncate={14} />
                                                    </span>
                                                ) : t("No active wallet bound"),
                                            },
                                            {
                                                label: t("Actual credited GL"),
                                                value: wpv.actualCreditedGlAccountId ? (
                                                    <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                        <PgButton size="small" variant="text" onClick={() => go("GlAccountDetail", { id: wpv.actualCreditedGlAccountId! })}>
                                                            {t("Open GL account")}
                                                        </PgButton>
                                                        <MonoRef value={wpv.actualCreditedGlAccountId} truncate={14} />
                                                    </span>
                                                ) : "—",
                                            },
                                            {
                                                label: t("Expected merchant credit"),
                                                value: <MoneyDisplay amount={wpv.expectedMerchantCredit ?? "0.0000"} currency={wpvCurrency} decimals={4} size="sm" />,
                                            },
                                            {
                                                label: t("Posted credit to intended wallet"),
                                                value: <MoneyDisplay amount={wpv.postedCreditToIntendedWallet ?? "0.0000"} currency={wpvCurrency} decimals={4} size="sm" />,
                                            },
                                            {
                                                label: t("Credit to other GL account"),
                                                value: <MoneyDisplay amount={wpv.creditToOtherGlAccount ?? "0.0000"} currency={wpvCurrency} decimals={4} size="sm" />,
                                            },
                                            {
                                                label: t("Difference"),
                                                value: <MoneyDisplay amount={wpv.difference ?? "0.0000"} currency={wpvCurrency} decimals={4} size="sm" colorSign />,
                                            },
                                            {
                                                label: t("Confirmation journal"),
                                                value: wpv.confirmationJournalEntryId ? (
                                                    <LedgerRefLink
                                                        value={wpv.confirmationJournalEntryId}
                                                        truncate={16}
                                                        label={t("Open journal entry")}
                                                        onOpen={(id: string) => go("JournalEntryDetail", { id })}
                                                    />
                                                ) : "—",
                                            },
                                            {
                                                label: t("Correction journals"),
                                                value: (wpv.correctionJournalEntryIds?.length ?? 0) > 0 ? (
                                                    <span style={{ display: "inline-flex", flexWrap: "wrap", gap: "6px" }}>
                                                        {wpv.correctionJournalEntryIds!.map((cid) => (
                                                            <LedgerRefLink
                                                                key={cid}
                                                                value={cid}
                                                                truncate={12}
                                                                label={t("Open journal entry")}
                                                                onOpen={(id: string) => go("JournalEntryDetail", { id })}
                                                            />
                                                        ))}
                                                    </span>
                                                ) : wpv.pendingCorrectionAdjustmentId ? (
                                                    <PgButton size="small" variant="text" onClick={() => go("AdjustmentDetail", { id: wpv.pendingCorrectionAdjustmentId! })}>
                                                        {t("Pending correction")}
                                                    </PgButton>
                                                ) : "—",
                                            },
                                        ]}
                                    />
                                </PgStack>
                            </SurfaceCard>
                        );
                    })()}
                </PgStack>
            );
        };

        // ------------------------------------------------------------------ related
        const adjustmentHeaders = computed<TableHeader<AttemptAdjustmentRow>[]>(() => [
            {
                key: "type",
                label: "Type",
                value: (row) => row.type,
                Value: ({ row }) => <StatusBadge status={row.type} label={formatHumanStatus(row.type)} showDot={false} />,
            },
            {
                key: "state",
                label: "State",
                value: (row) => row.state,
                Value: ({ row }) => (
                    <StatusBadge status={row.state} label={formatHumanStatus(row.state)} toneOverride={toBadgeTone(row.state)} />
                ),
            },
            {
                key: "amount",
                label: "Amount",
                money: true,
                value: (row) => row.amount,
                Value: ({ row }) =>
                    redacted("amounts") ? <RestrictedValue /> : <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" colorSign />,
            },
            {
                key: "reason",
                label: "Reason",
                value: (row) => row.reason,
                Value: ({ row }) => (
                    <span title={row.reason} style={{ display: "inline-block", maxWidth: "260px", overflow: "hidden", textOverflow: "ellipsis", verticalAlign: "bottom" }}>
                        {row.reason || "—"}
                    </span>
                ),
            },
            {
                key: "createdAt",
                label: "Created",
                value: (row) => row.createdAt,
                Value: ({ row }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
            },
            {
                key: "journal",
                label: "Journal entry",
                sortable: false,
                value: (row) => row.journalEntryId ?? "",
                Value: ({ row }) =>
                    row.journalEntryId ? (
                        <PgButton size="small" variant="text" onClick={() => go("JournalEntryDetail", { id: row.journalEntryId! })}>
                            {t("Open journal entry")}
                        </PgButton>
                    ) : (
                        <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                    ),
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }) => (
                    <TableRowActions
                        primaryAction={{
                            label: t("Inspect"),
                            icon: "mdi-tune-variant",
                            onClick: () => go("AdjustmentDetail", { id: row.id }),
                        }}
                        items={[]}
                    />
                ),
            },
        ]);

        const disputeHeaders = computed<TableHeader<AttemptDisputeRow>[]>(() => [
            {
                key: "disputeRef",
                label: "Dispute",
                value: (row) => row.externalDisputeRef || row.disputeRef,
                Value: ({ row }) => (
                    <PgButton size="small" variant="text" onClick={() => go("DisputeDetail", { id: row.id })}>
                        {row.externalDisputeRef || row.disputeRef}
                    </PgButton>
                ),
            },
            {
                key: "status",
                label: "Status",
                value: (row) => row.status,
                Value: ({ row }) => (
                    <StatusBadge status={row.status} label={formatHumanStatus(row.status)} toneOverride={toBadgeTone(row.status)} />
                ),
            },
            {
                key: "amount",
                label: "Amount",
                money: true,
                value: (row) => row.amount,
                Value: ({ row }) =>
                    redacted("amounts") ? <RestrictedValue /> : <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" colorSign />,
            },
            { key: "reasonCode", label: "Reason", value: (row) => row.reasonCode ?? "—" },
            {
                key: "openedAt",
                label: "Opened",
                value: (row) => row.openedAt,
                Value: ({ row }) => <span class="pg-tabular">{formatDateTime(row.openedAt)}</span>,
            },
            {
                key: "evidenceDueAt",
                label: "Evidence due",
                value: (row) => row.evidenceDueAt ?? "",
                Value: ({ row }) =>
                    row.evidenceDueAt ? (
                        <span style={{ color: row.evidenceOverdue ? "var(--pg-status-danger-text)" : undefined }}>
                            {formatDateTime(row.evidenceDueAt)}
                        </span>
                    ) : (
                        "—"
                    ),
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }) => (
                    <TableRowActions
                        primaryAction={{
                            label: t("Inspect"),
                            icon: "mdi-scale-balance",
                            onClick: () => go("DisputeDetail", { id: row.id }),
                        }}
                        items={[]}
                    />
                ),
            },
        ]);

        const caseHeaders = computed<TableHeader<AttemptCaseRow>[]>(() => [
            {
                key: "caseRef",
                label: "Case",
                value: (row) => row.caseRef,
                Value: ({ row }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <PgButton size="small" variant="text" onClick={() => go("OperatorCaseDetail", { id: row.id })}>
                            {row.caseRef}
                        </PgButton>
                        <span style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>{row.titleText || formatHumanStatus(row.caseType)}</span>
                    </span>
                ),
            },
            {
                key: "state",
                label: "State",
                value: (row) => row.state,
                Value: ({ row }) => (
                    <StatusBadge status={row.state} label={formatHumanStatus(row.state)} toneOverride={toBadgeTone(row.state)} />
                ),
            },
            {
                key: "priority",
                label: "Priority",
                value: (row) => row.priority,
                Value: ({ row }) => <StatusBadge status={row.priority} label={row.priority} toneOverride={toBadgeTone(row.priority)} showDot={false} />,
            },
            {
                key: "slaDueAt",
                label: "SLA due",
                value: (row) => row.slaDueAt,
                Value: ({ row }) => <span class="pg-tabular">{formatDateTime(row.slaDueAt)}</span>,
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }) => (
                    <TableRowActions
                        primaryAction={{
                            label: t("Open case"),
                            icon: "mdi-briefcase-search-outline",
                            onClick: () => go("OperatorCaseDetail", { id: row.id }),
                        }}
                        items={[]}
                    />
                ),
            },
        ]);

        const inboundHeaders = computed<TableHeader<InboundEventRow>[]>(() => [
            {
                key: "receivedAt",
                label: "Received",
                value: (row) => row.receivedAt,
                Value: ({ row }) => <span class="pg-tabular">{formatDateTime(row.receivedAt)}</span>,
            },
            { key: "gateway", label: "Provider", value: (row) => row.gateway.name },
            {
                key: "verified",
                label: "Signature",
                value: (row) => (row.verified ? "VERIFIED" : "UNVERIFIED"),
                Value: ({ row }) => (
                    <StatusBadge
                        status={row.verified ? "VERIFIED" : "UNVERIFIED"}
                        label={row.verified ? t("Signature verified") : t("Signature not verified")}
                        toneOverride={row.verified ? "success" : "danger"}
                    />
                ),
            },
            {
                key: "processingResult",
                label: "Result",
                value: (row) => row.processingResult ?? "",
                Value: ({ row }) =>
                    row.processingResult ? (
                        <StatusBadge status={row.processingResult} label={formatHumanStatus(row.processingResult)} showDot={false} />
                    ) : (
                        <span style={{ color: "var(--pg-ink-muted)" }}>{t("Not processed")}</span>
                    ),
            },
            { key: "sourceIp", label: "Source IP", value: (row) => row.sourceIp },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }) => (
                    <TableRowActions
                        primaryAction={{
                            label: t("Inspect"),
                            icon: "mdi-webhook",
                            onClick: () => go("InboundWebhookDetail", { id: row.id }),
                        }}
                        items={[]}
                    />
                ),
            },
        ]);

        const renderRelated = (data: AttemptDetail): VNodeChild => (
            <PgStack gap="lg">
                {canReadAdjustments.value ? (
                    <PgApiTable<AttemptAdjustmentRow>
                        key={`related-adjustments-${data.attempt.id}`}
                        title={t("Adjustments and refunds")}
                        endpoint={urlsMap.adjustmentsList}
                        params={{ sourceAttemptId: data.attempt.id }}
                        headers={adjustmentHeaders.value}
                        filters={scoped(tableRegistry.Adjustments?.filters ?? [], ["merchantId", "sourceAttemptId"])}
                        defaultSort={{ key: "createdAt", direction: "desc" }}
                        defaultPageSize={10}
                        apiDataExtractor={(payload: any) => (payload?.adjustments ?? []) as AttemptAdjustmentRow[]}
                        apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                        rowKey={(row) => row.id}
                        emptyTitle={t("No adjustments for this attempt")}
                        emptyDescription={t("Refunds, reversals and manual adjustments linked to this attempt will appear here.")}
                    />
                ) : (
                    <PgAlert tone="neutral" density="compact">
                        {t("Adjustment records are restricted for your role.")}
                    </PgAlert>
                )}

                {canReadDisputes.value ? (
                    <PgApiTable<AttemptDisputeRow>
                        key={`related-disputes-${data.attempt.id}`}
                        title={t("Disputes")}
                        endpoint={urlsMap.disputesList}
                        params={{ attemptId: data.attempt.id }}
                        headers={disputeHeaders.value}
                        filters={scoped(tableRegistry.Disputes?.filters ?? [], ["attemptId", "merchantId"])}
                        defaultSort={{ key: "openedAt", direction: "desc" }}
                        defaultPageSize={10}
                        apiDataExtractor={(payload: any) => (payload?.disputes ?? []) as AttemptDisputeRow[]}
                        apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                        rowKey={(row) => row.id}
                        emptyTitle={t("No disputes for this attempt")}
                        emptyDescription={t("Chargebacks or disputes raised on this payment will appear here.")}
                    />
                ) : (
                    <PgAlert tone="neutral" density="compact">
                        {t("Dispute records are restricted for your role.")}
                    </PgAlert>
                )}

                {canReadCases.value ? (
                    <PgApiTable<AttemptCaseRow>
                        key={`related-cases-${data.attempt.id}`}
                        title={t("Operator cases")}
                        endpoint={urlsMap.operatorCases}
                        params={{ caseRef: data.attempt.reference }}
                        headers={caseHeaders.value}
                        filters={scoped(tableRegistry.OperatorCases?.filters ?? [], ["caseRef", "merchantName", "providerReference", "assigneeUserId"])}
                        defaultSort={{ key: "priority", direction: "asc" }}
                        defaultPageSize={10}
                        apiDataExtractor={(payload: any) => (payload?.cases ?? []) as AttemptCaseRow[]}
                        apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                        rowKey={(row) => row.id}
                        emptyTitle={t("No operator cases for this attempt")}
                        emptyDescription={t("Cases raised for this payment will appear here.")}
                    />
                ) : (
                    <PgAlert tone="neutral" density="compact">
                        {t("Operator case records are restricted for your role.")}
                    </PgAlert>
                )}

                <PgApiTable<InboundEventRow>
                    key={`related-inbound-${data.attempt.id}`}
                    title={t("Inbound webhooks")}
                    endpoint={urlsMap.inboundEventsList}
                    params={{ search: data.attempt.id }}
                    headers={inboundHeaders.value}
                    filters={inboundEventFilters.filter((filter) => filter.key !== "unmatchedOnly")}
                    defaultSort={{ key: "receivedAt", direction: "desc" }}
                    defaultPageSize={10}
                    searchable={false}
                    xlsx={false}
                    apiDataExtractor={(payload: any) => (payload?.inboundEvents ?? []) as InboundEventRow[]}
                    apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                    rowKey={(row) => row.id}
                    emptyTitle={t("No inbound webhooks")}
                    emptyDescription={t("Provider callbacks for this payment will appear here.")}
                />
            </PgStack>
        );

        // ------------------------------------------------------------------ diagnostics
        const stepTitle = (log: StepLogRow): string =>
            [
                `#${log.stepOrder}`,
                formatHumanStatus(log.phase),
                log.stepId ?? null,
                formatHumanStatus(log.outcome),
                log.httpStatus !== null ? `HTTP ${log.httpStatus}` : null,
                log.durationMs !== null ? formatDuration(log.durationMs) : null,
            ]
                .filter(Boolean)
                .join(" · ");

        const renderDiagnostics = (data: AttemptDetail): VNodeChild => {
            const attempt = data.attempt;
            return (
                <PgStack gap="lg">
                    <PgAlert tone="info" density="compact">
                        {t("Payloads and headers are redacted before they leave the server. Protocol-level diagnostics are kept separate from the operational summary.")}
                    </PgAlert>
                    <SurfaceCard title={t("Technical metadata")}>
                        <DescriptionList
                            items={[
                                { label: t("Attempt ID"), value: <MonoRef value={attempt.id} truncate={26} /> },
                                { label: t("Idempotency key"), value: attempt.idempotencyKey ? <MonoRef value={attempt.idempotencyKey} truncate={26} /> : "—" },
                                { label: t("Client IP"), value: attempt.clientIp ? <span class="pg-mono" dir="ltr">{attempt.clientIp}</span> : "—" },
                                { label: t("User agent"), value: attempt.userAgent || "—" },
                                { label: t("Gateway supports status check"), value: data.gatewaySupportsStatusCheck ? t("Yes") : t("No") },
                                {
                                    label: t("Inquiry eligibility"),
                                    value: data.inquiryEligibility?.eligible
                                        ? t("Eligible")
                                        : `${t("Not eligible")}${data.inquiryEligibility?.reason ? ` · ${formatHumanStatus(data.inquiryEligibility.reason)}` : ""}`,
                                },
                            ]}
                        />
                    </SurfaceCard>
                    <SurfaceCard
                        title={t("Gateway step logs")}
                        subtitle={`${data.stepLogs.length} ${t("steps")} · ${t("Expand a step to read its redacted request and response fields")}`}
                    >
                        {data.stepLogs.length === 0 ? (
                            <EmptyState
                                title={t("No step logs")}
                                description={t("No gateway steps were recorded for this attempt.")}
                            />
                        ) : (
                            <PgExpansionPanels multiple>
                                {data.stepLogs.map((log) => {
                                    const sections = sectionsOfRequest(log.redactedRequestJson);
                                    const response = payloadPropsOfText(log.redactedResponseText);
                                    return (
                                        <PgExpansionPanel key={log.id} value={log.id} title={stepTitle(log)}>
                                            <PgStack gap="md">
                                                <span style={{ fontSize: "11.5px", color: "var(--pg-ink-muted)" }}>
                                                    {formatDateTime(log.createdAt)}
                                                </span>
                                                {sections.length === 0 && <PayloadRows emptyLabel={t("No request payload recorded")} />}
                                                {sections.map((section) => (
                                                    <div key={section.id} style={{ display: "flex", flexDirection: "column", gap: "4px" }}>
                                                        <strong style={{ fontSize: "12.5px" }}>{t(sectionTitleKey(section.id))}</strong>
                                                        <PayloadRows rows={section.rows} truncated={section.truncated} />
                                                    </div>
                                                ))}
                                                <div style={{ display: "flex", flexDirection: "column", gap: "4px" }}>
                                                    <strong style={{ fontSize: "12.5px" }}>{t("Response")}</strong>
                                                    <PayloadRows
                                                        rows={response.rows}
                                                        truncated={response.truncated}
                                                        text={response.text}
                                                        emptyLabel={t("Empty response")}
                                                    />
                                                </div>
                                            </PgStack>
                                        </PgExpansionPanel>
                                    );
                                })}
                            </PgExpansionPanels>
                        )}
                    </SurfaceCard>
                </PgStack>
            );
        };

        const tabs = computed(() => [
            { value: "overview", label: t("Overview") },
            { value: "lifecycle", label: t("Lifecycle") },
            { value: "financials", label: t("Financials") },
            { value: "related", label: t("Related records") },
            { value: "diagnostics", label: t("Diagnostics") },
        ]);

        return (): VNodeChild => {
            const data = detail.value;
            const attempt = data?.attempt;
            return (
                <>
                    <PgPage>
                        <PgStack gap="lg">
                            <PageHeader
                                title={attempt?.reference || t("Payment attempt")}
                                subtitle={data ? data.merchant.tradeName || data.merchant.legalName : ""}
                                badge={attempt ? attempt.status : undefined}
                                badgeLabel={attempt ? formatHumanStatus(attempt.status) : undefined}
                                badgeTone={attempt ? toBadgeTone(attempt.status) : "neutral"}
                                breadcrumbs={[
                                    { label: t("Payment attempts"), to: { name: relatedRouteName(route, "Transactions") } },
                                    { label: attempt?.reference || t("Payment attempt") },
                                ]}
                                v-slots={{
                                    meta: () =>
                                        attempt ? (
                                            <>
                                                <MonoRef value={attempt.reference} truncate={26} />
                                                <StatusBadge
                                                    status={attempt.env}
                                                    label={attempt.env}
                                                    toneOverride={attempt.env === "LIVE" ? "warning" : "info"}
                                                    showDot={false}
                                                />
                                                {attempt.providerSource || attempt.providerEnvironment ? (
                                                    <PgProviderBadge
                                                        providerSource={attempt.providerSource ?? undefined}
                                                        providerEnvironment={attempt.providerEnvironment ?? undefined}
                                                        executionPlane={plane.value}
                                                        showEnvironment={true}
                                                        showPlane={false}
                                                        size="sm"
                                                    />
                                                ) : null}
                                            </>
                                        ) : null,
                                }}
                            >
                                <PgButton
                                    variant="tonal"
                                    prependIcon="mdi-arrow-left"
                                    onClick={() => goBack(router, { name: relatedRouteName(route, "Transactions") })}
                                >
                                    {t("Payment attempts")}
                                </PgButton>
                                <PgButton variant="tonal" prependIcon="mdi-refresh" loading={refreshing.value} disabled={!attempt} onClick={refreshAll}>
                                    {t("Refresh")}
                                </PgButton>
                                {(canAdjustNow.value || canDisputeNow.value) && (
                                    <PgMenu
                                        v-slots={{
                                            activator: () => (
                                                <PgButton variant="tonal" prependIcon="mdi-dots-horizontal" ariaLabel={t("More actions")}>
                                                    {t("More actions")}
                                                </PgButton>
                                            ),
                                            default: () => (
                                                <div class="pg-menu-list" role="menu" aria-label={t("Actions")}>
                                                    {canAdjustNow.value && (
                                                        <button
                                                            type="button"
                                                            role="menuitem"
                                                            class="pg-menu-item"
                                                            onClick={() =>
                                                                go("Adjustments", undefined, {
                                                                    attemptId: attempt!.id,
                                                                    merchantId: data!.merchant.id,
                                                                })
                                                            }
                                                        >
                                                            {t("Create refund / adjustment")}
                                                        </button>
                                                    )}
                                                    {canDisputeNow.value && (
                                                        <button
                                                            type="button"
                                                            role="menuitem"
                                                            class="pg-menu-item"
                                                            onClick={() =>
                                                                go("Disputes", undefined, {
                                                                    attemptId: attempt!.id,
                                                                    merchantId: data!.merchant.id,
                                                                })
                                                            }
                                                        >
                                                            {t("Record dispute")}
                                                        </button>
                                                    )}
                                                </div>
                                            ),
                                        }}
                                    />
                                )}
                                {canInquireNow.value && (
                                    <PgButton variant="primary" prependIcon="mdi-radar" loading={inquiring.value} onClick={openInquiry}>
                                        {t("Schedule inquiry")}
                                    </PgButton>
                                )}
                            </PageHeader>

                            {loading.value && !data ? (
                                <StateView loading />
                            ) : error.value ? (
                                <StateView error={error.value} onRetry={() => activeId.value && void load(activeId.value)} />
                            ) : data && attempt ? (
                                <PgStack gap="lg">
                                    {data.redactedFields.length > 0 && (
                                        <PgAlert tone="info" density="compact">
                                            {t("Some transaction fields are restricted for your role.")}
                                        </PgAlert>
                                    )}
                                    {metrics.value.length > 0 && (
                                        <MetricStrip items={metrics.value} ariaLabel={t("Attempt financial summary")} />
                                    )}
                                    <SegmentedTabs
                                        modelValue={requestedTab.value}
                                        ariaLabel={t("Transaction sections")}
                                        tabs={tabs.value}
                                        onUpdate:modelValue={setTab}
                                    />
                                    {requestedTab.value === "overview" && renderOverview(data)}
                                    {requestedTab.value === "lifecycle" && renderLifecycle(data)}
                                    {requestedTab.value === "financials" && renderFinancials(data)}
                                    {requestedTab.value === "related" && renderRelated(data)}
                                    {requestedTab.value === "diagnostics" && renderDiagnostics(data)}
                                </PgStack>
                            ) : null}
                        </PgStack>
                    </PgPage>

                    <FormModal
                        modelValue={inquiryOpen.value}
                        onUpdate:modelValue={(value: boolean) => (inquiryOpen.value = value)}
                        title={t("Schedule gateway inquiry")}
                        size="md"
                        loading={inquiring.value}
                        submitLabel={t("Schedule inquiry")}
                        onSubmit={() => void inquire()}
                    >
                        <FormChecklist
                            checks={[...inquiryChecks]}
                            modelValue={inquiryChecklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (inquiryChecklist.value = value)}
                            show={showChecklists}
                            title={t("Inquiry checklist")}
                            complete={inquiryChecklistComplete.value}
                            incompleteMessage={t("Complete all inquiry checklist items before continuing")}
                        />
                    </FormModal>
                </>
            );
        };
    },
});
