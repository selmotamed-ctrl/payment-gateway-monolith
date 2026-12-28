import { computed, ref, watch, type VNodeChild } from "vue";
import { useRoute, useRouter } from "vue-router";
import { defineComponent } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import {
    DescriptionList,
    FormModal,
    FormField,
    MoneyDisplay,
    MonoRef,
    PgAlert,
    PgApiTable,
    PgButton,
    PgStack,
    PgTextarea,
    PgTextField,
    StateView,
    StatusBadge,
    SurfaceCard,
    TableRowActions,
    type TableHeader,
    type MetricItem,
    MetricStrip,
} from "@pg/ui";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { relatedRouteName } from "@/utils/navigation";
import { AccountLinesTable } from "./AccountLinesTable";
import { ShardRepairModal } from "./ShardRepairModal";
import { checkpointLag } from "./journalModel";
import { errorCodeOf, errorDetailsOf, formatDateTime } from "./format";
import { isValidReason, normalizeReason } from "./mutationReason";

export interface GlShardSnapshot {
    shardId: number;
    currentBalance: string;
    lineSeq: string;
    checkpointBalance: string;
    checkpointSeq: string;
    checkpointAt: string | null;
    pendingLines: string;
    status: "OK" | "GAP" | "PARITY" | string;
    failureKind: string | null;
    consecutiveFailures: number;
    updatedAt: string;
}

export interface GlShardSummary {
    shardCount: number;
    totalStoredBalance: string;
    totalNaturalBalance: string;
    checkpointStoredBalance: string;
    checkpointNaturalBalance: string;
    drift: string;
    matchesLiveBalance: boolean;
    totalLines: string;
    pendingLines: string;
    okShards: number;
    unhealthyShards: number;
    gapShards: number;
    parityShards: number;
    allShardsOk: boolean;
    integrityStatus: "OK" | "ATTENTION" | "NO_SHARDS" | string;
}

export interface GlAccountSnapshot {
    account: {
        id: string;
        accountType: string;
        ownerId: string | null;
        currency: string;
        gatewayId: string | null;
        checkpointBalance: string;
        checkpointAt: string | null;
        shardCount: number;
        shardScaledAt: string | null;
    };
    wallet?: { id: string; status: string | null } | null;
    merchant?: { id: string; tradeName: string | null; legalName: string | null } | null;
    checkpoint?: { status: "OK" | "GAP" | "PARITY" | string; pendingLines: string; shardsBehind: number };
    liveBalance: string;
    naturalBalance: string;
    balanceSource: "shards" | "journal" | string;
    shards: GlShardSnapshot[];
    shardsTotal?: number;
    shardsPage?: number;
    shardsPageSize?: number;
    shardSummary?: GlShardSummary;
}

const ACCOUNT_TYPE_LABELS: Record<string, string> = {
    TREASURY: "Treasury",
    GATEWAY_CLEARING: "Gateway clearing",
    MERCHANT_WALLET: "Merchant wallet",
    PLATFORM_INCOME: "Platform income",
    COMMISSION_RECEIVABLE: "Commission receivable",
    PROVIDER_FEE_EXPENSE: "Provider fee expense",
    GATEWAY_FEE_EXPENSE: "Gateway fee expense",
    CHARGEBACK_RESERVE: "Chargeback reserve",
    SUSPENSE: "Suspense",
    INTERNAL: "Internal",
};

/**
 * Native GL account section used by the Wallet Details GL tab and the standalone
 * GL Account Details page. Shards are fetched page-by-page through the standard
 * API table; every total and integrity verdict comes from the server-side
 * account-wide summary so it never depends on the visible shard page.
 */
export const GlAccountPanel = defineComponent({
    name: "GlAccountPanel",
    props: {
        accountId: { type: String, required: true },
        showLines: { type: Boolean, default: false },
        showBackToWallet: { type: Boolean, default: true },
    },
    emits: ["changed"],
    setup(props, { emit }) {
        const { t } = useLocale();
        const router = useRouter();
        const route = useRoute();
        const snapshot = ref<GlAccountSnapshot | null>(null);
        const loading = ref(true);
        const error = ref("");
        const linesTable = ref<{ refresh: () => void } | null>(null);
        const tableHook = ref<{ refreshAsIs: () => void; reset: () => void } | null>(null);
        const repairShard = ref<number | null>(null);
        const scaleOpen = ref(false);
        const scaleWidth = ref(1);
        const scaleReason = ref("");
        const scaleLoading = ref(false);
        const scaleError = ref("");
        const rollupOpen = ref(false);
        const rollupReason = ref("");
        const rollupLoading = ref(false);
        const rollupError = ref("");
        let sequence = 0;

        const canWrite = computed(() => hasOneOfAuthorities(["finance:write"]));

        const load = async (silent = false) => {
            const mine = ++sequence;
            if (!silent) loading.value = true;
            error.value = "";
            try {
                const response = await api.get(urlsMap.financeGlAccountDetail(props.accountId));
                if (mine !== sequence) return;
                snapshot.value = (response.data?.data ?? response.data) as GlAccountSnapshot;
            } catch (cause) {
                if (mine !== sequence) return;
                error.value = extractApiErrorMessage(cause);
                if (!silent) snapshot.value = null;
            } finally {
                if (mine === sequence) loading.value = false;
            }
        };

        const refresh = () => {
            void load(true);
            tableHook.value?.refreshAsIs();
            linesTable.value?.refresh();
        };

        const slotReset = () => {
            repairShard.value = null;
            scaleOpen.value = false;
            rollupOpen.value = false;
            snapshot.value = null;
            error.value = "";
            loading.value = true;
        };

        watch(
            () => props.accountId,
            (id) => {
                slotReset();
                if (id) void load();
            },
            { immediate: true },
        );

        const fetchShards = async (params: Record<string, unknown>, signal: AbortSignal) => {
            const response = await api.get(urlsMap.financeGlAccountDetail(props.accountId), {
                params: { page: params.page, pageSize: params.pageSize },
                signal,
            });
            const payload = (response.data?.data ?? response.data) as GlAccountSnapshot;
            return payload;
        };

        const openScale = () => {
            scaleWidth.value = routedShardCount.value;
            scaleReason.value = "";
            scaleError.value = "";
            scaleOpen.value = true;
        };

        const runScale = async () => {
            if (!isValidReason(scaleReason.value)) {
                scaleError.value = t("Reason is required (at least 10 characters)");
                return;
            }
            const width = Math.trunc(Number(scaleWidth.value));
            if (!Number.isFinite(width) || width < 1 || width > 256) {
                scaleError.value = t("The shard count must be between 1 and 256");
                return;
            }
            scaleLoading.value = true;
            scaleError.value = "";
            try {
                await api.post(urlsMap.financeGlAccountShardsScale(props.accountId), {
                    width,
                    reason: normalizeReason(scaleReason.value),
                });
                scaleOpen.value = false;
                showSnackBar({ type: "success", message: t("Shard count updated") });
                refresh();
                emit("changed");
            } catch (cause) {
                scaleError.value =
                    errorCodeOf(cause) === "SHARD_WIDTH_UNCHANGED"
                        ? t("The account already routes over that many shards")
                        : extractApiErrorMessage(cause);
            } finally {
                scaleLoading.value = false;
            }
        };

        const openRollup = () => {
            rollupReason.value = "";
            rollupError.value = "";
            rollupOpen.value = true;
        };

        const runRollup = async () => {
            if (!isValidReason(rollupReason.value)) {
                rollupError.value = t("Reason is required (at least 10 characters)");
                return;
            }
            rollupLoading.value = true;
            rollupError.value = "";
            try {
                await api.post(urlsMap.financeGlAccountCheckpoint(props.accountId), {
                    reason: normalizeReason(rollupReason.value),
                });
                rollupOpen.value = false;
                showSnackBar({ type: "success", message: t("Checkpoint rollup completed") });
                refresh();
                emit("changed");
            } catch (cause) {
                if (errorCodeOf(cause) === "LEDGER_SHARD_PARITY_MISMATCH") {
                    const details = errorDetailsOf(cause);
                    const shard = details.shardId === undefined ? "" : ` ${t("Shard")} #${String(details.shardId)}.`;
                    rollupError.value =
                        details.kind === "GAP"
                            ? `${t("A shard's journal lines are not gapless; its checkpoint was refused.")}${shard} ${t("Lines found")}: ${String(details.linesFound ?? "—")} / ${String(details.linesExpected ?? "—")}`
                            : `${t("The shard total differs from the journal total; the checkpoint was refused.")}${shard} ${t("Shard total")}: ${String(details.shardTotal ?? "—")} · ${t("Journal total")}: ${String(details.journalTotal ?? "—")} · ${t("Drift")}: ${String(details.drift ?? "—")}`;
                } else {
                    rollupError.value = extractApiErrorMessage(cause);
                }
            } finally {
                rollupLoading.value = false;
            }
        };

        const summary = computed<GlShardSummary | null>(() => snapshot.value?.shardSummary ?? null);
        const routedShardCount = computed(
            () => summary.value?.shardCount ?? snapshot.value?.account.shardCount ?? 1,
        );

        const metrics = computed<MetricItem[]>(() => {
            const data = snapshot.value;
            const totals = summary.value;
            if (!data) return [];
            const currency = data.account.currency;
            const integrity = totals?.integrityStatus ?? (data.checkpoint?.status === "OK" ? "OK" : "ATTENTION");
            const integrityLabel =
                integrity === "OK"
                    ? t("Healthy")
                    : integrity === "NO_SHARDS"
                      ? t("No shards")
                      : t("Needs review");
            return [
                {
                    key: "natural",
                    label: t("Natural balance"),
                    moneyAmount: data.naturalBalance,
                    currency,
                    subLabel: t("Merchant-facing sign"),
                },
                {
                    key: "pending",
                    label: t("Pending postings"),
                    value: totals ? totals.pendingLines : data.checkpoint?.pendingLines ?? "0",
                    subLabel: t("Lines after the last checkpoint"),
                    badge: totals && Number(totals.pendingLines) > 0 ? t("Pending") : t("Clear"),
                    badgeTone: totals && Number(totals.pendingLines) > 0 ? "warning" : "success",
                },
                {
                    key: "shards",
                    label: t("Shards"),
                    value: totals ? `${totals.okShards} / ${totals.shardCount}` : String(routedShardCount.value),
                    subLabel: totals && totals.unhealthyShards > 0 ? `${totals.unhealthyShards} ${t("need attention")}` : t("All shards agree with the journal"),
                    badge: totals && totals.unhealthyShards > 0 ? t("Attention") : t("OK"),
                    badgeTone: totals && totals.unhealthyShards > 0 ? "danger" : "success",
                },
                {
                    key: "integrity",
                    label: t("Integrity"),
                    value: integrityLabel,
                    subLabel: totals?.matchesLiveBalance === false ? t("Drift") : t("Account-wide check"),
                    badge: integrity === "OK" ? t("Verified") : t("Review"),
                    badgeTone: integrity === "OK" ? "success" : integrity === "NO_SHARDS" ? "warning" : "danger",
                },
            ];
        });

        const shardHeaders = computed<TableHeader<GlShardSnapshot>[]>(() => [
            {
                key: "shardId",
                label: "#",
                value: (row) => String(row.shardId),
                Value: ({ row }: { row: GlShardSnapshot }) => (
                    <span class="pg-tabular">
                        #{row.shardId}
                        {row.shardId >= routedShardCount.value ? (
                            <span style={{ marginInlineStart: "4px", opacity: 0.6 }}>({t("not routed")})</span>
                        ) : null}
                    </span>
                ),
            },
            {
                key: "currentBalance",
                label: t("Balance"),
                money: true,
                format: "money",
                value: (row) => row.currentBalance,
                Value: ({ row }: { row: GlShardSnapshot }) => (
                    <MoneyDisplay amount={row.currentBalance} currency={snapshot.value?.account.currency ?? "LYD"} size="sm" showCurrency={false} />
                ),
            },
            { key: "lineSeq", label: t("Lines"), value: (row) => row.lineSeq, Value: ({ row }: { row: GlShardSnapshot }) => <span class="pg-tabular">{row.lineSeq}</span> },
            {
                key: "pendingLines",
                label: t("Pending"),
                value: (row) => row.pendingLines,
                Value: ({ row }: { row: GlShardSnapshot }) => (
                    <span class="pg-tabular" style={row.pendingLines !== "0" ? { color: "var(--pg-status-warning-text)", fontWeight: 600 } : undefined}>
                        {row.pendingLines}
                    </span>
                ),
            },
            {
                key: "checkpointBalance",
                label: t("Checkpoint"),
                money: true,
                format: "money",
                value: (row) => row.checkpointBalance,
                Value: ({ row }: { row: GlShardSnapshot }) => (
                    <MoneyDisplay amount={row.checkpointBalance} currency={snapshot.value?.account.currency ?? "LYD"} size="sm" showCurrency={false} />
                ),
            },
            {
                key: "checkpointAt",
                label: t("Checkpoint age"),
                format: "date",
                value: (row) => row.checkpointAt ?? "",
                Value: ({ row }: { row: GlShardSnapshot }) =>
                    row.checkpointAt ? formatDateTime(row.checkpointAt) : <span style={{ color: "var(--pg-ink-faint)" }}>—</span>,
            },
            {
                key: "status",
                label: t("Status"),
                value: (row) => row.status,
                Value: ({ row }: { row: GlShardSnapshot }) => (
                    <StatusBadge
                        status={row.status}
                        label={row.status === "OK" ? t("OK") : `${row.status} · ${row.consecutiveFailures}`}
                        toneOverride={row.status === "OK" ? "success" : "danger"}
                    />
                ),
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }: { row: GlShardSnapshot }) =>
                    canWrite.value && row.status !== "OK" ? (
                        <TableRowActions
                            items={[
                                {
                                    key: "repair",
                                    label: t("Repair"),
                                    icon: "mdi-wrench-outline",
                                    danger: true,
                                    onClick: () => {
                                        repairShard.value = row.shardId;
                                    },
                                },
                            ]}
                        />
                    ) : (
                        <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                    ),
            },
        ]);

        const ownerLabel = computed(() => {
            const merchant = snapshot.value?.merchant;
            if (!merchant) return "";
            return merchant.tradeName || merchant.legalName || merchant.id;
        });

        const body = (): VNodeChild => {
            if (loading.value && !snapshot.value) return <SurfaceCard><StateView loading minHeight="200px" /></SurfaceCard>;
            if (error.value && !snapshot.value) {
                return (
                    <SurfaceCard>
                        <StateView error={error.value} minHeight="200px" onRetry={() => void load()} />
                    </SurfaceCard>
                );
            }
            const data = snapshot.value;
            if (!data) return null;
            const totals = summary.value;
            const currency = data.account.currency;
            const lag = checkpointLag(data.liveBalance, data.account.checkpointBalance);
            return (
                <PgStack gap="lg">
                    <MetricStrip items={metrics.value} />
                    <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))", gap: "var(--pg-space-section)", alignItems: "start" }}>
                        <SurfaceCard title={t("Account identity")}>
                            <DescriptionList
                                items={[
                                    { label: t("Account ID"), value: <MonoRef value={data.account.id} truncate={22} /> },
                                    {
                                        label: t("Account type"),
                                        value: ACCOUNT_TYPE_LABELS[data.account.accountType]
                                            ? t(ACCOUNT_TYPE_LABELS[data.account.accountType]!)
                                            : data.account.accountType,
                                    },
                                    { label: t("Currency"), value: currency },
                                    {
                                        label: t("Owner"),
                                        value: data.merchant ? (
                                            <PgButton
                                                size="small"
                                                variant="text"
                                                onClick={() => void router.push({ name: relatedRouteName(route, "MerchantDetail"), params: { id: data.merchant!.id } })}
                                            >
                                                {ownerLabel.value}
                                            </PgButton>
                                        ) : (
                                            data.account.ownerId || "—"
                                        ),
                                    },
                                    {
                                        label: t("Wallet"),
                                        value: data.wallet ? (
                                            <PgButton
                                                size="small"
                                                variant="text"
                                                onClick={() => void router.push({ name: relatedRouteName(route, "WalletDetail"), params: { id: data.wallet!.id } })}
                                            >
                                                {t("Open wallet")}
                                            </PgButton>
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    { label: t("Gateway ID"), value: data.account.gatewayId ? <MonoRef value={data.account.gatewayId} truncate={22} /> : "—" },
                                    { label: t("Shard width"), value: `${routedShardCount.value}` },
                                    { label: t("Last scaled"), value: data.account.shardScaledAt ? formatDateTime(data.account.shardScaledAt) : "—" },
                                    { label: t("Last checkpoint"), value: data.account.checkpointAt ? formatDateTime(data.account.checkpointAt) : "—" },
                                ]}
                            />
                        </SurfaceCard>
                        <SurfaceCard title={t("Balance and integrity")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Natural balance"),
                                        value: <MoneyDisplay amount={data.naturalBalance} currency={currency} size="lg" colorSign />,
                                    },
                                    {
                                        label: t("Stored balance (debit-positive)"),
                                        value: <MoneyDisplay amount={data.liveBalance} currency={currency} size="sm" />,
                                    },
                                    {
                                        label: t("Checkpoint balance (stored)"),
                                        value: <MoneyDisplay amount={data.account.checkpointBalance} currency={currency} size="sm" />,
                                    },
                                    {
                                        label: t("Posted since last checkpoint"),
                                        value: lag?.lag ? <MoneyDisplay amount={lag.lag} currency={currency} size="sm" /> : "0.0000",
                                    },
                                    {
                                        label: t("Stored balance of all shards"),
                                        value: totals ? <MoneyDisplay amount={totals.totalStoredBalance} currency={currency} size="sm" /> : "—",
                                    },
                                    {
                                        label: t("Checkpoint sum of all shards"),
                                        value: totals ? <MoneyDisplay amount={totals.checkpointStoredBalance} currency={currency} size="sm" /> : "—",
                                    },
                                    {
                                        label: t("Integrity"),
                                        value: totals ? (
                                            <StatusBadge
                                                status={totals.integrityStatus}
                                                label={
                                                    totals.integrityStatus === "OK"
                                                        ? t("Shards and checkpoint agree")
                                                        : totals.matchesLiveBalance === false
                                                          ? `${t("Drift")}: ${totals.drift}`
                                                          : `${totals.unhealthyShards} / ${totals.shardCount} ${t("shards need attention")}`
                                                }
                                                toneOverride={totals.integrityStatus === "OK" ? "success" : "danger"}
                                            />
                                        ) : (
                                            <StatusBadge
                                                status={data.checkpoint?.status ?? "OK"}
                                                label={data.checkpoint?.status === "OK" ? t("Checkpoints up to date") : t("Checkpoint proof failed")}
                                                toneOverride={data.checkpoint?.status === "OK" ? "success" : "danger"}
                                            />
                                        ),
                                    },
                                    {
                                        label: t("Pending postings"),
                                        value: totals ? totals.pendingLines : data.checkpoint?.pendingLines ?? "0",
                                    },
                                ]}
                            />
                            <PgAlert tone="info" density="compact" style={{ marginBlockStart: "12px" }}>
                                {t("Shards and checkpoints are stored debit-positive. The natural balance shows liabilities, income and reserves with their business sign, so a positive merchant wallet balance appears as a negative stored shard balance.")}
                            </PgAlert>
                        </SurfaceCard>
                    </div>

                    <SurfaceCard
                        title={t("Shard distribution")}
                        subtitle={t("Each shard keeps its own balance, sequence and checkpoint. Account totals cover every shard, not only this page.")}
                        noPadding
                        v-slots={{
                            headerActions: () => (
                                <PgStack direction="row" gap="sm" wrap>
                                    <PgButton size="small" variant="tonal" prependIcon="mdi-refresh" loading={loading.value} onClick={refresh}>
                                        {t("Refresh")}
                                    </PgButton>
                                    {canWrite.value && (
                                        <PgButton size="small" variant="tonal" prependIcon="mdi-table-split-cell" onClick={openScale}>
                                            {t("Set shard count")}
                                        </PgButton>
                                    )}
                                    {canWrite.value && (
                                        <PgButton size="small" variant="outlined" color="primary" prependIcon="mdi-database-sync-outline" onClick={openRollup}>
                                            {t("Run checkpoint rollup")}
                                        </PgButton>
                                    )}
                                </PgStack>
                            ),
                        }}
                    >
                        <PgApiTable<GlShardSnapshot>
                            key={data.account.id}
                            title={t("Shards")}
                            headers={shardHeaders.value}
                            fetcher={fetchShards}
                            apiDataExtractor={(payload: any) => (payload?.shards ?? []) as GlShardSnapshot[]}
                            apiTotalExtractor={(payload: any) => Number(payload?.shardsTotal ?? payload?.shards?.length ?? 0)}
                            defaultPageSize={10}
                            pageSizeOptions={[10, 25, 50]}
                            numberOfItemsPerPageChoices={[
                                { label: "10", value: 10 },
                                { label: "25", value: 25 },
                                { label: "50", value: 50 },
                            ]}
                            searchable={false}
                            xlsx={false}
                            noElevation
                            rowKey={(row) => String(row.shardId)}
                            rowTone={(row) => (row.status === "OK" ? "neutral" : "error")}
                            emptyTitle={t("No shard rows")}
                            emptyDescription={t("This account has no shard rows yet; they are created with the account.")}
                            setRefreshHook={(hook) => {
                                tableHook.value = hook;
                            }}
                            clearRefreshHook={() => {
                                tableHook.value = null;
                            }}
                        />
                        {error.value && snapshot.value ? (
                            <div style={{ padding: "12px 20px" }}>
                                <PgAlert tone="danger" density="compact">
                                    {error.value}
                                </PgAlert>
                            </div>
                        ) : null}
                    </SurfaceCard>

                    {props.showLines && (
                        <SurfaceCard title={t("Posting lines")} subtitle={t("Every posting to this account, newest first")} noPadding>
                            <AccountLinesTable
                                ref={linesTable}
                                key={data.account.id}
                                url={urlsMap.financeGlAccountLines(data.account.id)}
                                currency={currency}
                                accountType={data.account.accountType}
                                noElevation
                                onOpenEntry={(id: string) => void router.push({ name: relatedRouteName(route, "JournalEntryDetail"), params: { id } })}
                            />
                        </SurfaceCard>
                    )}

                    <ShardRepairModal
                        accountId={repairShard.value === null ? null : props.accountId}
                        shardId={repairShard.value}
                        currency={currency}
                        onClose={() => (repairShard.value = null)}
                        onChanged={() => {
                            refresh();
                            emit("changed");
                        }}
                    />
                </PgStack>
            );
        };

        return (): VNodeChild => (
            <>
                {body()}
                <FormModal
                    modelValue={rollupOpen.value}
                    onUpdate:modelValue={(value: boolean) => (rollupOpen.value = value)}
                    title={t("Run checkpoint rollup")}
                    subtitle={t("Verifies every shard against the journal and moves its checkpoint forward")}
                    submitLabel={t("Run rollup")}
                    loading={rollupLoading.value}
                    errorMessage={rollupError.value}
                    onSubmit={() => void runRollup()}
                >
                    <PgAlert tone="info" density="compact">
                        {t("A shard whose lines do not add up to its balance is not advanced and the action names that shard. Payments are not blocked. The action is audited.")}
                    </PgAlert>
                    <FormField label={t("Reason")} required hint={t("At least 10 characters; written to the audit log")}>
                        <PgTextarea
                            modelValue={rollupReason.value}
                            onUpdate:modelValue={(value: string) => void (rollupReason.value = value)}
                            rows={3}
                            autoGrow
                            {...{ maxlength: 500 }}
                        />
                    </FormField>
                </FormModal>
                <FormModal
                    modelValue={scaleOpen.value}
                    onUpdate:modelValue={(value: boolean) => (scaleOpen.value = value)}
                    title={t("Set shard count")}
                    subtitle={t("How many shards new postings are spread over")}
                    submitLabel={t("Apply")}
                    loading={scaleLoading.value}
                    errorMessage={scaleError.value}
                    onSubmit={() => void runScale()}
                >
                    <PgAlert tone="info" density="compact">
                        {t("Widening adds shards for new postings. Narrowing only changes where new postings go; existing shards keep their balances and checkpoints. Nothing is moved. The action is audited.")}
                    </PgAlert>
                    <FormField label={t("Shard count")} required hint={t("1 to 256")}>
                        <PgTextField
                            modelValue={scaleWidth.value}
                            onUpdate:modelValue={(value: string) => void (scaleWidth.value = Number(value))}
                            type="number"
                            {...{ min: 1, max: 256 }}
                        />
                    </FormField>
                    <FormField label={t("Reason")} required hint={t("At least 10 characters; written to the audit log")}>
                        <PgTextarea
                            modelValue={scaleReason.value}
                            onUpdate:modelValue={(value: string) => void (scaleReason.value = value)}
                            rows={3}
                            autoGrow
                            {...{ maxlength: 500 }}
                        />
                    </FormField>
                </FormModal>
            </>
        );
    },
});

export default GlAccountPanel;
