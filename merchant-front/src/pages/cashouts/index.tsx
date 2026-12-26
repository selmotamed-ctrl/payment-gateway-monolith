import { dc } from "@/utils/dc";
import { computed, ref } from "vue";
import { hasOneOfAuthorities, merchantRole } from "@/state/user";
import { useLocale } from "@/utils/vael-compat";
import {PgAutocomplete, PgButton, PgTextField, PgStack} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {StateView} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import type { TableHeader } from "@pg/ui";
import {SectionFields} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { showConfirm } from "@/utils/confirm";
import { isValidPositiveAmount } from "@/utils/security/amount";

import {FormModal} from "@pg/ui";
import {FormField} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import {MonoRef} from "@pg/ui";
/** The merchant cash-out DTO (`cashout_requests`): amount/currency/state plus the lifecycle timestamps. */
type Cashout = {
    id?: string | null;
    state?: string | null;
    status?: string | null;
    amount?: string | null;
    currency?: string | null;
    walletId?: string | null;
    createdAt?: string | null;
    requestedAt?: string | null;
    updatedAt?: string | null;
    processedAt?: string | null;
    completedAt?: string | null;
    subtractedAt?: string | null;
};

const textOrDash = (value: unknown): string =>
    typeof value === "string" && value.trim().length > 0 ? value : "—";

const firstText = (...values: unknown[]): string | null => {
    for (const value of values) {
        if (typeof value === "string" && value.trim().length > 0) {
            return value;
        }
    }
    return null;
};

const cashoutState = (row: Cashout): string => row.state ?? row.status ?? "";
const cashoutCurrency = (row: Cashout): string =>
    typeof row.currency === "string" && row.currency.trim().length > 0 ? row.currency : "LYD";

const fallbackRandomId = (): string => {
    const webCrypto = globalThis.crypto;
    if (webCrypto && typeof webCrypto.randomUUID === "function") {
        return webCrypto.randomUUID();
    }
    const bytes = new Uint8Array(16);
    if (webCrypto && typeof webCrypto.getRandomValues === "function") {
        webCrypto.getRandomValues(bytes);
    } else {
        for (let index = 0; index < bytes.length; index += 1) {
            bytes[index] = Math.floor(Math.random() * 256);
        }
    }
    bytes[6] = (bytes[6]! & 0x0f) | 0x40;
    bytes[8] = (bytes[8]! & 0x3f) | 0x80;
    const hex = [...bytes].map((value) => value.toString(16).padStart(2, "0")).join("");
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
};

const randomIntentKey = (): string => fallbackRandomId();

const CashoutsPage = dc(() => {
    const { t } = useLocale();
    // `cashout:request` is privileged: core implies it from `merchant:write` only for MERCHANT_ADMIN.
    const canRequest = computed(
        () =>
            hasOneOfAuthorities(["cashout:request"]) ||
            (merchantRole() === "MERCHANT_ADMIN" && hasOneOfAuthorities(["merchant:write"])),
    );
    const rows = ref<Cashout[]>([]);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const search = ref<string | null>(null);

    const dialogOpen = ref(false);
    const amount = ref("");
    const currency = ref("LYD");
    const walletId = ref("");
    const bankName = ref("");
    const accountNumber = ref("");
    const iban = ref("");
    const walletOptions = ref<{ title: string; value: string }[]>([]);
    const walletOptionsError = ref("");
    const formError = ref("");
    // One idempotency key per cash-out intent: reused when the same request is retried, renewed after success or when the dialog is reopened.
    let intentKey = randomIntentKey();

    const loadWallets = async () => {
        const previousError = walletOptionsError.value;
        walletOptionsError.value = "";
        try {
            const response = await api.get(urlsMap.options("wallets"), { params: { limit: 100 } });
            const payload = response.data?.data ?? response.data ?? {};
            walletOptions.value = (payload.items ?? []).map((item: { title: string; value: string }) => ({
                title: item.title,
                value: item.value,
            }));
            if (previousError && formError.value === previousError) {
                formError.value = "";
            }
        } catch (e) {
            const message = extractApiErrorMessage(e);
            walletOptions.value = [];
            walletOptionsError.value = message;
            formError.value = message;
            showSnackBar({ type: "error", message });
        }
    };
    const actionLoading = ref(false);

    const load = async () => {
        loading.value = true;
        error.value = null;
        try {
            const response = await api.get(urlsMap.cashoutsList, {
                params: { search: search.value || undefined },
            });
            const payload = response.data?.data ?? response.data ?? {};
            rows.value = payload.cashouts ?? payload.rows ?? payload.items ?? [];
        } catch (e) {
            error.value = extractApiErrorMessage(e);
            rows.value = [];
        } finally {
            loading.value = false;
        }
    };

    void load();

    const request = async () => {
        if (actionLoading.value) {
            return;
        }
        formError.value = "";
        if (!isValidPositiveAmount(amount.value)) {
            formError.value = t("Enter a valid amount greater than zero (up to 4 decimals).");
            return;
        }
        const confirmed = await showConfirm({
            title: t("Confirm Cash-Out"),
            message: `${t("Amount")}: ${amount.value.trim()} ${currency.value.toUpperCase()}
${t("Bank name")}: ${bankName.value}
${t("Account number")}: ${accountNumber.value}${iban.value ? `
${t("IBAN (optional)")}: ${iban.value}` : ""}`,
            submitButtonLabel: t("Confirm"),
            type: "warning",
            onConfirm: async () => undefined,
        });
        if (!confirmed) {
            return;
        }
        actionLoading.value = true;
        try {
            await api.post(urlsMap.cashoutsList, {
                idempotencyKey: `cashout-${intentKey}`,
                walletId: walletId.value,
                amount: amount.value.trim(),
                currency: currency.value.toUpperCase(),
                destinationBank: {
                    bankName: bankName.value,
                    accountNumber: accountNumber.value,
                    ...(iban.value ? { iban: iban.value } : {}),
                },
            });
            intentKey = randomIntentKey();
            dialogOpen.value = false;
            showSnackBar({ type: "success", message: t("Request Cash-Out") });
            await load();
        } catch (e) {
            const message = extractApiErrorMessage(e);
            formError.value = message;
            showSnackBar({ type: "error", message });
        } finally {
            actionLoading.value = false;
        }
    };

    const stateTone = (state: string) => {
        switch (state) {
            case "SUBTRACTED":
            case "COMPLETE":
                return "success" as const;
            case "REJECTED":
                return "danger" as const;
            case "PROCESSING":
                return "info" as const;
            default:
                return "warning" as const;
        }
    };

    const headers: TableHeader<Cashout>[] = [
        {
            key: "state",
            label: "Cash-Out State",
            Value: ({ row }: { row: Cashout }) => (
                <StatusBadge status={textOrDash(cashoutState(row))} toneOverride={stateTone(cashoutState(row))} />
            ),
        },
        {
            key: "amount",
            label: "Amount",
            Value: ({ row }: { row: Cashout }) => (
                <MoneyDisplay amount={row.amount} currency={cashoutCurrency(row)} size="sm" />
            ),
        },
        {
            key: "walletId",
            label: "Wallet",
            Value: ({ row }: { row: Cashout }) =>
                row.walletId ? <MonoRef value={row.walletId} truncate={14} /> : <>—</>,
        },
        { key: "requestedAt", label: "Submitted At", value: (row) => textOrDash(firstText(row.requestedAt, row.createdAt)) },
        { key: "processedAt", label: "Processing", value: (row) => textOrDash(row.processedAt) },
        { key: "completedAt", label: "Complete", value: (row) => textOrDash(firstText(row.completedAt, row.subtractedAt)) },
        { key: "subtractedAt", label: "Subtracted", value: (row) => textOrDash(row.subtractedAt) },
    ];

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Cash-Outs")} subtitle={t("Settlement withdrawals and payout status.")}>
                    {canRequest.value && (
                        <PgButton
                            variant="tonal"
                            onClick={() => {
                                amount.value = "";
                                currency.value = "LYD";
                                walletId.value = "";
                                bankName.value = "";
                                accountNumber.value = "";
                                iban.value = "";
                                formError.value = "";
                                walletOptionsError.value = "";
                                intentKey = randomIntentKey();
                                void loadWallets();
                                dialogOpen.value = true;
                            }}
                        >
                            {t("Request Cash-Out")}
                        </PgButton>
                    )}
                </PageHeader>

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : (
                    <DataTable
                        title={t("Cash-Outs")}
                        data={rows.value}
                        headers={headers}
                        loading={loading.value}
                        showNumber={true}
                        xlsx={false}
                        noElevation={true}
                        searchValue={search.value}
                        setSearchValue={(value) => (search.value = value)}
                    />
                )}
            </PgStack>

            <FormModal
                modelValue={dialogOpen.value}
                onUpdate:modelValue={(v: any) => (dialogOpen.value = v)}
                title={t("Request Cash-Out")}
                size="sm"
                loading={actionLoading.value}
                errorMessage={formError.value}
                onSubmit={() => void request()}
                v-slots={{
                    footer: () => (
                        <>
                            <PgButton variant="outlined" disabled={actionLoading.value} onClick={() => (dialogOpen.value = false)}>
                                {t("Cancel")}
                            </PgButton>
                            <PgButton
                                color="primary"
                                variant="flat"
                                {...{ type: "submit" }}
                                disabled={!walletId.value || !amount.value || !bankName.value || !accountNumber.value}
                                loading={actionLoading.value}
                            >
                                {t("Request Cash-Out")}
                            </PgButton>
                        </>
                    ),
                }}
            >
                <SectionFields title={t("Cash-Outs")}>
                    <FormField label={t("Wallet")} required>
                        <PgAutocomplete
                            items={walletOptions.value}
                            itemTitle="title"
                            itemValue="value"
                            modelValue={walletId.value}
                            onUpdate:modelValue={(v: string) => (walletId.value = v ?? "")}
                            hideDetails
                        />
                    </FormField>
                    {walletOptionsError.value ? (
                        <PgButton size="sm" variant="outlined" onClick={() => void loadWallets()}>
                            {t("Retry")}
                        </PgButton>
                    ) : null}
                    <FormField label={t("Amount")} required>
                        <PgTextField
                            modelValue={amount.value}
                            onUpdate:modelValue={(v: string) => (amount.value = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Currency")} required>
                        <PgTextField
                            modelValue={currency.value}
                            onUpdate:modelValue={(v: string) => (currency.value = v.toUpperCase())}
                            hideDetails
                        />
                    </FormField>
                </SectionFields>
                <SectionFields title={t("Bank Details")}>
                    <FormField label={t("Bank name")} required>
                        <PgTextField
                            modelValue={bankName.value}
                            onUpdate:modelValue={(v: string) => (bankName.value = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Account number")} required>
                        <PgTextField
                            modelValue={accountNumber.value}
                            onUpdate:modelValue={(v: string) => (accountNumber.value = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("IBAN (optional)")}>
                        <PgTextField
                            modelValue={iban.value}
                            onUpdate:modelValue={(v: string) => (iban.value = v)}
                            hideDetails
                        />
                    </FormField>
                </SectionFields>
            </FormModal>
        </ScreenContainer>
    );
});

export default CashoutsPage;
