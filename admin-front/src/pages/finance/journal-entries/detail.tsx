import {
    DescriptionList,
    MetricStrip,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgButton,
    PgPage,
    PgStack,
    PgTable,
    StateView,
    StatusBadge,
    SurfaceCard,
    formatHumanStatus,
    type MetricItem,
    type TableHeader,
} from "@pg/ui";
import { computed, ref, watch, type VNodeChild } from "vue";
import { defineComponent } from "@/utils/dc";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import Decimal from "decimal.js";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { goBack, relatedRouteName } from "@/utils/navigation";
import { entryTotalsOf, journalReferenceTarget, tAccountSides } from "@/components/ledger/journalModel";
import { formatDateTime } from "@/components/ledger/format";

export interface JournalEntryLine {
    lineId: string;
    direction: "DEBIT" | "CREDIT";
    amount: string;
    createdAt: string;
    verificationStatus?: string;
    glAccount: {
        id: string;
        accountType: string;
        currency: string;
        ownerId: string | null;
        gatewayId?: string | null;
        credentialSetId?: string | null;
        env?: string | null;
        lifecycleStatus?: string;
        walletId?: string | null;
        walletName?: string | null;
    };
}

export interface JournalEntryDetail {
    id: string;
    refType: string;
    refId: string;
    description: string;
    createdAt: string;
    balanced: boolean;
    mathematicallyBalanced?: boolean;
    semanticallyValid?: boolean;
    integrityFindings?: Array<{
        id: string;
        code: string;
        severity: string;
        status: string;
        expectedAccountId?: string | null;
        actualAccountId?: string | null;
        correctionJournalEntryId?: string | null;
    }>;
    relatedCorrections?: Array<{
        id: string;
        type: string;
        state: string;
        sourceGlAccountId?: string | null;
        targetGlAccountId: string;
        journalEntryId?: string | null;
        amount: string;
    }>;
    totalDebit: string;
    totalCredit: string;
    currency: string | null;
    lines: JournalEntryLine[];
    reference: { type: string; id: string; route: string };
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

type CurrencyTotal = { debit: Decimal; credit: Decimal; lines: number };

type AccountGroup = {
    id: string;
    accountType: string;
    currency: string;
    ownerId: string | null;
    walletId: string | null;
    debit: Decimal;
    credit: Decimal;
    lines: number;
};

const SOURCE_LABEL: Record<string, string> = {
    PAYMENT_ATTEMPT: "Payment attempt",
    ADJUSTMENT: "Adjustment",
    AML_RELEASE: "AML release",
    AML_VOID: "AML void",
    SETTLEMENT_SWEEP: "Settlement sweep",
    FEE_VARIANCE: "Fee variance",
    COMMISSION_NETTING: "Commission netting",
    DISPUTE_OUTCOME: "Dispute outcome",
};

/** Accounting investigation page: balanced double-entry lines, per-currency verification and links. */
export default defineComponent({
    name: "JournalEntryPage",
    rerender: true,
    setup() {
        const route = useRoute();
        const router = useRouter();
        const entryId = computed(() => String(route.params.id));
        const { t } = useLocale();
        const entry = ref<JournalEntryDetail | null>(null);
        const loading = ref(false);
        const refreshing = ref(false);
        const error = ref<string | null>(null);
        let requestSeq = 0;

        const load = async (id: string, silent = false) => {
            const seq = ++requestSeq;
            if (!silent) loading.value = true;
            else refreshing.value = true;
            error.value = null;
            if (!silent) entry.value = null;
            try {
                const response = await api.get(urlsMap.financeJournalEntryDetail(id));
                if (seq !== requestSeq) return;
                entry.value = (response.data?.data ?? response.data) as JournalEntryDetail;
            } catch (cause) {
                if (seq !== requestSeq) return;
                error.value = extractApiErrorMessage(cause);
                if (!silent) entry.value = null;
            } finally {
                if (seq === requestSeq) {
                    loading.value = false;
                    refreshing.value = false;
                }
            }
        };

        watch(
            () => entryId.value,
            (id) => {
                if (id) {
                    void load(id);
                } else {
                    requestSeq += 1;
                    entry.value = null;
                    error.value = null;
                    loading.value = false;
                }
            },
            { immediate: true },
        );

        const totals = computed(() => (entry.value ? entryTotalsOf(entry.value) : null));
        const reference = computed(() =>
            journalReferenceTarget(entry.value?.reference, { sandboxMirror: route.meta?.sandboxMirror === true }),
        );

        const currencyTotals = computed<Map<string, CurrencyTotal>>(() => {
            const map = new Map<string, CurrencyTotal>();
            for (const line of entry.value?.lines ?? []) {
                const currency = line.glAccount.currency || "LYD";
                const current = map.get(currency) ?? { debit: new Decimal(0), credit: new Decimal(0), lines: 0 };
                try {
                    const amount = new Decimal(line.amount);
                    if (line.direction === "DEBIT") current.debit = current.debit.plus(amount);
                    else current.credit = current.credit.plus(amount);
                } catch {
                    // unreadable amounts stay visible in the line table; balance check marks it unbalanced
                }
                current.lines += 1;
                map.set(currency, current);
            }
            return map;
        });

        const isMixedCurrency = computed(() => currencyTotals.value.size > 1);
        const singleCurrency = computed(() => {
            if (currencyTotals.value.size === 1) return [...currencyTotals.value.keys()][0]!;
            return entry.value?.currency && entry.value.currency !== "MIXED" ? entry.value.currency : "LYD";
        });

        const balanced = computed(() => {
            if (!entry.value) return false;
            if (isMixedCurrency.value) {
                if (currencyTotals.value.size === 0) return false;
                for (const total of currencyTotals.value.values()) {
                    if (!total.debit.equals(total.credit)) return false;
                }
                return true;
            }
            return totals.value?.balanced ?? entry.value.balanced;
        });

        const accountGroups = computed<AccountGroup[]>(() => {
            const map = new Map<string, AccountGroup>();
            for (const line of entry.value?.lines ?? []) {
                const account = line.glAccount;
                const current =
                    map.get(account.id) ??
                    ({
                        id: account.id,
                        accountType: account.accountType,
                        currency: account.currency,
                        ownerId: account.ownerId,
                        walletId: account.walletId ?? null,
                        debit: new Decimal(0),
                        credit: new Decimal(0),
                        lines: 0,
                    } as AccountGroup);
                try {
                    const amount = new Decimal(line.amount);
                    if (line.direction === "DEBIT") current.debit = current.debit.plus(amount);
                    else current.credit = current.credit.plus(amount);
                } catch {
                    // amount visible in the line table
                }
                current.lines += 1;
                map.set(account.id, current);
            }
            return [...map.values()].sort((left, right) => left.accountType.localeCompare(right.accountType));
        });

        const metrics = computed<MetricItem[]>(() => {
            const detail = entry.value;
            if (!detail || !totals.value) return [];
            if (isMixedCurrency.value) {
                const currencies = [...currencyTotals.value.keys()];
                return [
                    {
                        key: "debit",
                        label: t("Total debits"),
                        value: t("Mixed currencies"),
                        subLabel: currencies.join(" · "),
                    },
                    {
                        key: "credit",
                        label: t("Total credits"),
                        value: t("Mixed currencies"),
                        subLabel: currencies.join(" · "),
                    },
                    {
                        key: "balance",
                        label: t("Balance verification"),
                        value: balanced.value ? t("Balanced") : t("Unbalanced"),
                        badge: balanced.value ? t("Balanced") : t("Unbalanced"),
                        badgeTone: balanced.value ? "success" : "danger",
                        subLabel: t("Checked per currency"),
                    },
                    {
                        key: "lines",
                        label: t("Journal lines"),
                        value: String(detail.lines.length),
                        subLabel: `${currencies.length} ${t("currencies")}`,
                    },
                ];
            }
            const sum = totals.value;
            const currency = singleCurrency.value;
            const diff = new Decimal(sum.totalDebit).minus(new Decimal(sum.totalCredit)).abs().toFixed(4);
            return [
                {
                    key: "debit",
                    label: t("Total debits"),
                    moneyAmount: sum.totalDebit,
                    currency,
                },
                {
                    key: "credit",
                    label: t("Total credits"),
                    moneyAmount: sum.totalCredit,
                    currency,
                },
                {
                    key: "balance",
                    label: t("Balance verification"),
                    value: balanced.value ? t("Balanced") : t("Unbalanced"),
                    badge: balanced.value ? t("Balanced") : t("Unbalanced"),
                    badgeTone: balanced.value ? "success" : "danger",
                    subLabel: balanced.value ? t("Debits equal credits") : `${t("Difference")}: ${diff} ${currency}`,
                },
                {
                    key: "lines",
                    label: t("Journal lines"),
                    value: String(detail.lines.length),
                    subLabel: `${t("Currency")}: ${currency}`,
                },
            ];
        });

        const accountLabel = (type: string): string =>
            ACCOUNT_TYPE_LABELS[type] ? t(ACCOUNT_TYPE_LABELS[type]!) : formatHumanStatus(type);

        const lineHeaders = computed<TableHeader<JournalEntryLine>[]>(() => [
            {
                key: "line",
                label: "#",
                value: (_row, index) => String(index + 1),
                Value: ({ row }: { row: JournalEntryLine }) => {
                    const index = entry.value?.lines.findIndex((candidate) => candidate.lineId === row.lineId) ?? 0;
                    return (
                        <span
                            class="pg-tabular"
                            style={{ color: "var(--pg-ink-muted)" }}
                        >
                            {index + 1}
                        </span>
                    );
                },
                sortable: false,
            },
            {
                key: "account",
                label: "GL account",
                sortable: false,
                value: (row) => row.glAccount.id,
                Value: ({ row }: { row: JournalEntryLine }) => (
                    <div
                        style={{
                            display: "flex",
                            flexDirection: "column",
                            gap: "3px",
                            // Credit lines are indented the way a journal is written.
                            paddingInlineStart: row.direction === "CREDIT" ? "18px" : 0,
                        }}
                    >
                        <PgButton
                            size="small"
                            variant="text"
                            onClick={() =>
                                void router.push({
                                    name: relatedRouteName(route, "GlAccountDetail"),
                                    params: { id: row.glAccount.id },
                                })
                            }
                        >
                            {accountLabel(row.glAccount.accountType)}
                        </PgButton>
                        <MonoRef value={row.glAccount.id} truncate={18} />
                        {(row.glAccount.walletName || row.glAccount.env || row.glAccount.lifecycleStatus === "ARCHIVED" || row.verificationStatus === "ACCOUNT_MISMATCH") && (
                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap", fontSize: "11px", color: "var(--pg-ink-muted)" }}>
                                {row.glAccount.walletName && <span>{row.glAccount.walletName}</span>}
                                {row.glAccount.env && <StatusBadge status={row.glAccount.env} label={row.glAccount.env} toneOverride="neutral" showDot={false} />}
                                {row.glAccount.lifecycleStatus === "ARCHIVED" && (
                                    <StatusBadge status="ARCHIVED" label={t("Archived")} toneOverride="warning" showDot={false} />
                                )}
                                {row.verificationStatus && row.verificationStatus !== "VERIFIED" && (
                                    <StatusBadge
                                        status={row.verificationStatus}
                                        label={formatHumanStatus(row.verificationStatus)}
                                        toneOverride={row.verificationStatus === "ACCOUNT_MISMATCH" ? "danger" : "warning"}
                                    />
                                )}
                            </span>
                        )}
                    </div>
                ),
            },
            {
                key: "currency",
                label: "Currency",
                sortable: false,
                value: (row) => row.glAccount.currency,
            },
            {
                key: "debit",
                label: "Debit",
                money: true,
                sortable: false,
                value: (row) => (row.direction === "DEBIT" ? row.amount : ""),
                Value: ({ row }: { row: JournalEntryLine }) => {
                    const sides = tAccountSides(row);
                    return sides.debit ? (
                        <MoneyDisplay amount={sides.debit} currency={row.glAccount.currency} size="sm" showCurrency={false} />
                    ) : (
                        <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                    );
                },
            },
            {
                key: "credit",
                label: "Credit",
                money: true,
                sortable: false,
                value: (row) => (row.direction === "CREDIT" ? row.amount : ""),
                Value: ({ row }: { row: JournalEntryLine }) => {
                    const sides = tAccountSides(row);
                    return sides.credit ? (
                        <MoneyDisplay amount={sides.credit} currency={row.glAccount.currency} size="sm" showCurrency={false} />
                    ) : (
                        <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                    );
                },
            },
        ]);

        const referenceButtonLabel = computed(() => {
            const detail = entry.value;
            if (!detail) return t("Open source record");
            switch (detail.refType) {
                case "PAYMENT_ATTEMPT":
                    return t("Open payment attempt");
                case "ADJUSTMENT":
                    return t("Open adjustment");
                case "DISPUTE_OUTCOME":
                    return t("Open dispute");
                case "AML_RELEASE":
                case "AML_VOID":
                    return t("Open AML case");
                default:
                    return t("Open source record");
            }
        });

        const openReference = () => {
            const target = reference.value;
            if (target.kind === "link") void router.push(target.location);
        };

        const body = (): VNodeChild => {
            if (loading.value && !entry.value) return <StateView loading minHeight="200px" />;
            if (error.value && !entry.value) {
                return <StateView error={error.value} minHeight="200px" onRetry={() => entryId.value && void load(entryId.value)} />;
            }
            const detail = entry.value;
            if (!detail) return null;
            const sums = totals.value!;
            const target = reference.value;
            const accountItems = accountGroups.value.map((account) => ({
                label: `${accountLabel(account.accountType)} · ${account.currency}`,
                value: (
                    <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                        <PgButton
                            size="x-small"
                            variant="text"
                            onClick={() =>
                                void router.push({
                                    name: relatedRouteName(route, "GlAccountDetail"),
                                    params: { id: account.id },
                                })
                            }
                        >
                            {t("Open GL account")}
                        </PgButton>
                        <MonoRef value={account.id} truncate={14} />
                        {account.walletId && (
                            <PgButton
                                size="x-small"
                                variant="text"
                                prependIcon="mdi-wallet-outline"
                                onClick={() =>
                                    void router.push({
                                        name: relatedRouteName(route, "WalletDetail"),
                                        params: { id: account.walletId! },
                                    })
                                }
                            >
                                {t("Wallet")}
                            </PgButton>
                        )}
                        {account.ownerId && account.accountType === "MERCHANT_WALLET" && (
                            <PgButton
                                size="x-small"
                                variant="text"
                                prependIcon="mdi-storefront-outline"
                                onClick={() =>
                                    void router.push({
                                        name: relatedRouteName(route, "MerchantDetail"),
                                        params: { id: account.ownerId! },
                                    })
                                }
                            >
                                {t("Merchant")}
                            </PgButton>
                        )}
                        <span class="pg-tabular" style={{ fontSize: "12px", color: "var(--pg-ink-secondary)" }}>
                            {t("Debit")}:{" "}
                            <MoneyDisplay amount={account.debit.toFixed(4)} currency={account.currency} size="sm" showCurrency={false} />
                            {" · "}
                            {t("Credit")}:{" "}
                            <MoneyDisplay amount={account.credit.toFixed(4)} currency={account.currency} size="sm" showCurrency={false} />
                        </span>
                    </span>
                ),
            }));

            const currencyBalanceItems = [...currencyTotals.value.entries()].map(([currency, sum]) => {
                const diff = sum.debit.minus(sum.credit).abs();
                const ok = diff.isZero();
                return {
                    label: currency,
                    value: (
                        <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                            <span>{t("Debit")}:</span>
                            <MoneyDisplay amount={sum.debit.toFixed(4)} currency={currency} size="sm" />
                            <span>{t("Credit")}:</span>
                            <MoneyDisplay amount={sum.credit.toFixed(4)} currency={currency} size="sm" />
                            <StatusBadge
                                status={ok ? "BALANCED" : "UNBALANCED"}
                                label={ok ? t("Balanced") : `${t("Difference")}: ${diff.toFixed(4)}`}
                                toneOverride={ok ? "success" : "danger"}
                            />
                        </span>
                    ),
                };
            });

            const footer = () => (
                <div style={{ display: "flex", flexWrap: "wrap", alignItems: "center", justifyContent: "space-between", gap: "10px" }}>
                    <span style={{ fontWeight: 600 }}>{t("Totals")}</span>
                    {isMixedCurrency.value ? (
                        <span style={{ color: "var(--pg-ink-muted)" }}>
                            {t("Mixed currencies - verified per currency above")}
                        </span>
                    ) : (
                        <span style={{ display: "inline-flex", alignItems: "center", gap: "16px", flexWrap: "wrap" }}>
                            <span>
                                {t("Debit")}:{" "}
                                <MoneyDisplay amount={sums.totalDebit} currency={singleCurrency.value} size="sm" showCurrency={false} />
                            </span>
                            <span>
                                {t("Credit")}:{" "}
                                <MoneyDisplay amount={sums.totalCredit} currency={singleCurrency.value} size="sm" showCurrency={false} />
                            </span>
                        </span>
                    )}
                </div>
            );

            return (
                <PgStack gap="lg">
                    {metrics.value.length > 0 && <MetricStrip items={metrics.value} ariaLabel={t("Journal entry summary")} />}

                    <div
                        style={{
                            display: "grid",
                            gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                            gap: "var(--pg-space-section)",
                            alignItems: "start",
                        }}
                    >
                        <SurfaceCard title={t("Entry details")}>
                            <DescriptionList
                                items={[
                                    { label: t("Entry ID"), value: <MonoRef value={detail.id} truncate={26} /> },
                                    {
                                        label: t("Business reference"),
                                        value: (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <StatusBadge
                                                    status={detail.refType}
                                                    label={t(SOURCE_LABEL[detail.refType] ?? formatHumanStatus(detail.refType))}
                                                    showDot={false}
                                                />
                                                {target.kind === "link" ? (
                                                    <PgButton size="small" variant="text" onClick={openReference}>
                                                        <span class="pg-mono">{detail.refId}</span>
                                                    </PgButton>
                                                ) : (
                                                    <MonoRef value={detail.refId} truncate={24} />
                                                )}
                                            </span>
                                        ),
                                    },
                                    {
                                        label: t("Related record"),
                                        value:
                                            target.kind === "link" ? (
                                                <PgButton
                                                    size="small"
                                                    variant="tonal"
                                                    prependIcon="mdi-open-in-new"
                                                    onClick={openReference}
                                                >
                                                    {referenceButtonLabel.value}
                                                </PgButton>
                                            ) : (
                                                <span style={{ color: "var(--pg-ink-muted)" }}>{t("No linked record page")}</span>
                                            ),
                                    },
                                    { label: t("Posted at"), value: formatDateTime(detail.createdAt) },
                                    { label: t("Memo"), value: detail.description || "—" },
                                    {
                                        label: t("Currency"),
                                        value: isMixedCurrency.value ? (
                                            <StatusBadge status="MIXED" label={t("Mixed currencies")} toneOverride="warning" showDot={false} />
                                        ) : (
                                            singleCurrency.value
                                        ),
                                    },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Balance and semantic verification")}>
                            <PgStack gap="md">
                                <span style={{ display: "inline-flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                                    <StatusBadge
                                        status={balanced.value ? "BALANCED" : "UNBALANCED"}
                                        label={balanced.value ? t("Mathematically balanced") : t("Unbalanced")}
                                        toneOverride={balanced.value ? "success" : "danger"}
                                    />
                                    <StatusBadge
                                        status={detail.semanticallyValid === false ? "SEMANTIC_ISSUE" : "SEMANTIC_OK"}
                                        label={detail.semanticallyValid === false ? t("Integrity issue found") : t("No open integrity issues")}
                                        toneOverride={detail.semanticallyValid === false ? "danger" : "success"}
                                    />
                                    <span class="pg-tabular" dir="ltr" style={{ fontSize: "12.5px", color: "var(--pg-ink-secondary)" }}>
                                        {t("Σ Debits")} {balanced.value ? "=" : "≠"} {t("Σ Credits")}
                                    </span>
                                    {!balanced.value && !isMixedCurrency.value && (
                                        <span class="pg-tabular" dir="ltr" style={{ fontSize: "12.5px", color: "var(--pg-status-danger-text)" }}>
                                            {t("Difference")}: {sums.difference}
                                        </span>
                                    )}
                                </span>
                                {balanced.value && detail.semanticallyValid === false && (
                                    <PgAlert tone="warning" density="compact">
                                        {t("This journal entry is mathematically balanced, yet one or more lines fail semantic integrity checks (for example, crediting the wrong wallet GL account).")}
                                    </PgAlert>
                                )}
                                {detail.lines.length === 0 ? (
                                    <PgAlert tone="danger" density="compact">
                                        {t("This entry has no lines; it cannot be balanced.")}
                                    </PgAlert>
                                ) : currencyBalanceItems.length > 0 ? (
                                    <DescriptionList items={currencyBalanceItems} ariaLabel={t("Per-currency totals")} />
                                ) : null}
                            </PgStack>
                        </SurfaceCard>
                    </div>

                    {((detail.integrityFindings?.length ?? 0) > 0 || (detail.relatedCorrections?.length ?? 0) > 0) && (
                        <div
                            style={{
                                display: "grid",
                                gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                                gap: "var(--pg-space-section)",
                                alignItems: "start",
                            }}
                        >
                            {(detail.integrityFindings?.length ?? 0) > 0 && (
                                <SurfaceCard title={t("Integrity findings")}>
                                    <PgStack gap="sm">
                                        <DescriptionList
                                            items={detail.integrityFindings!.map((f) => ({
                                                label: `${f.severity} · ${f.code}`,
                                                value: (
                                                    <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                        <StatusBadge
                                                            status={f.status}
                                                            label={formatHumanStatus(f.status)}
                                                            toneOverride={f.status === "CORRECTED" ? "success" : f.status === "OPEN" ? "danger" : "warning"}
                                                        />
                                                        {f.correctionJournalEntryId && (
                                                            <PgButton
                                                                size="x-small"
                                                                variant="text"
                                                                onClick={() =>
                                                                    void router.push({
                                                                        name: relatedRouteName(route, "JournalEntryDetail"),
                                                                        params: { id: f.correctionJournalEntryId! },
                                                                    })
                                                                }
                                                            >
                                                                {t("Correction journal")}
                                                            </PgButton>
                                                        )}
                                                    </span>
                                                ),
                                            }))}
                                        />
                                        <div>
                                            <PgButton
                                                size="small"
                                                variant="tonal"
                                                prependIcon="mdi-shield-check-outline"
                                                onClick={() =>
                                                    void router.push({ name: relatedRouteName(route, "FinancialIntegrity") })
                                                }
                                            >
                                                {t("Open Financial Integrity")}
                                            </PgButton>
                                        </div>
                                    </PgStack>
                                </SurfaceCard>
                            )}
                            {(detail.relatedCorrections?.length ?? 0) > 0 && (
                                <SurfaceCard title={t("Related corrections")}>
                                    <DescriptionList
                                        items={detail.relatedCorrections!.map((c) => ({
                                            label: `${formatHumanStatus(c.type)} · ${formatHumanStatus(c.state)}`,
                                            value: (
                                                <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                    <MoneyDisplay amount={c.amount} currency={singleCurrency.value} decimals={4} size="sm" />
                                                    <PgButton
                                                        size="x-small"
                                                        variant="text"
                                                        onClick={() =>
                                                            void router.push({
                                                                name: relatedRouteName(route, "AdjustmentDetail"),
                                                                params: { id: c.id },
                                                            })
                                                        }
                                                    >
                                                        {t("Open adjustment")}
                                                    </PgButton>
                                                </span>
                                            ),
                                        }))}
                                    />
                                </SurfaceCard>
                            )}
                        </div>
                    )}

                    <SurfaceCard
                        title={t("Double-entry lines")}
                        subtitle={`${sums.lineCount} ${t("lines")}`}
                        noPadding
                    >
                        {detail.lines.length === 0 ? (
                            <div style={{ padding: "20px" }}>
                                <PgAlert tone="error" density="compact">
                                    {t("This entry has no lines; it cannot be balanced.")}
                                </PgAlert>
                            </div>
                        ) : (
                            <PgTable<JournalEntryLine>
                                headers={lineHeaders.value}
                                data={detail.lines}
                                rowKey={(row) => row.lineId}
                                searchable={false}
                                v-slots={{ footer }}
                            />
                        )}
                    </SurfaceCard>

                    <SurfaceCard
                        title={t("Associated accounts and wallets")}
                        subtitle={t("Accounts touched by this posting, with the wallet and merchant behind each one.")}
                    >
                        {accountItems.length === 0 ? (
                            <PgAlert tone="neutral" density="compact">
                                {t("No accounts are associated with this entry.")}
                            </PgAlert>
                        ) : (
                            <DescriptionList items={accountItems} ariaLabel={t("Associated accounts")} />
                        )}
                    </SurfaceCard>
                </PgStack>
            );
        };

        return (): VNodeChild => {
            const detail = entry.value;
            return (
                <PgPage>
                    <PgStack gap="lg">
                        <PageHeader
                            title={detail?.description || t("Journal entry")}
                            subtitle={detail ? t(SOURCE_LABEL[detail.refType] ?? formatHumanStatus(detail.refType)) : ""}
                            badge={detail ? (balanced.value ? "BALANCED" : "UNBALANCED") : undefined}
                            badgeLabel={detail ? (balanced.value ? t("Balanced") : t("Unbalanced")) : undefined}
                            badgeTone={detail ? (balanced.value ? "success" : "danger") : "neutral"}
                            breadcrumbs={[
                                { label: t("Journal entries"), to: { name: relatedRouteName(route, "JournalEntries") } },
                                { label: detail ? detail.id.slice(0, 8) + "…" : t("Journal entry") },
                            ]}
                            v-slots={{
                                meta: () =>
                                    detail ? (
                                        <>
                                            <MonoRef value={detail.id} truncate={26} />
                                            <span>{formatDateTime(detail.createdAt)}</span>
                                            {isMixedCurrency.value ? (
                                                <StatusBadge status="MIXED" label={t("Mixed currencies")} toneOverride="warning" showDot={false} />
                                            ) : (
                                                <StatusBadge status={singleCurrency.value} label={singleCurrency.value} showDot={false} />
                                            )}
                                        </>
                                    ) : null,
                            }}
                        >
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-arrow-left"
                                onClick={() => goBack(router, { name: relatedRouteName(route, "JournalEntries") })}
                            >
                                {t("Journal entries")}
                            </PgButton>
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-refresh"
                                loading={refreshing.value}
                                onClick={() => entryId.value && void load(entryId.value, true)}
                            >
                                {t("Refresh")}
                            </PgButton>
                            {detail && reference.value.kind === "link" && (
                                <PgButton
                                    variant="primary"
                                    prependIcon="mdi-open-in-new"
                                    onClick={openReference}
                                >
                                    {referenceButtonLabel.value}
                                </PgButton>
                            )}
                        </PageHeader>
                        {body()}
                    </PgStack>
                </PgPage>
            );
        };
    },
});
