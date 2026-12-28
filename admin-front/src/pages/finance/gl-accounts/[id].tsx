import { computed, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { dc } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import { PageHeader, PgAlert, PgButton, PgPage, PgStack } from "@pg/ui";
import { GlAccountPanel } from "@/components/ledger/GlAccountPanel";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { goBack, relatedRouteName } from "@/utils/navigation";

const GL_ACCOUNT_LABELS: Record<string, string> = {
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

/** Standalone GL account investigation page (journal line -> GL account -> wallet / merchant). */
const GlAccountDetailPage = dc(
    () => {
        const { t } = useLocale();
        const route = useRoute();
        const router = useRouter();
        const accountId = computed(() => String(route.params.id ?? ""));
        const account = ref<{ accountType: string; currency: string; wallet?: { id: string } | null } | null>(null);
        const error = ref("");
        let sequence = 0;

        const load = async () => {
            const mine = ++sequence;
            error.value = "";
            try {
                const response = await api.get(urlsMap.financeGlAccountDetail(accountId.value), { params: { page: 1, pageSize: 1 } });
                if (mine !== sequence) return;
                const payload = response.data?.data ?? response.data ?? {};
                account.value = payload.account ?? null;
            } catch (cause) {
                if (mine !== sequence) return;
                error.value = extractApiErrorMessage(cause);
                account.value = null;
            }
        };
        if (accountId.value) void load();

        const typeLabel = computed(() => {
            const type = account.value?.accountType ?? "";
            return GL_ACCOUNT_LABELS[type] ? t(GL_ACCOUNT_LABELS[type]!) : type || t("GL account");
        });

        return () => (
            <PgPage>
                <PgStack gap="lg">
                    <PageHeader
                        title={typeLabel.value}
                        subtitle={account.value ? `${t("GL account")} · ${account.value.currency} · ${accountId.value}` : t("GL account")}
                        breadcrumbs={[
                            { label: t("Ledger Audit & Invariant"), to: "/finance/invariant" },
                            { label: t("GL account") },
                        ]}
                    >
                        <PgButton variant="tonal" prependIcon="mdi-arrow-left" onClick={() => goBack(router, { name: relatedRouteName(route, "Invariant") })}>
                            {t("Back")}
                        </PgButton>
                        {account.value?.wallet ? (
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-wallet-outline"
                                onClick={() => void router.push({ name: relatedRouteName(route, "WalletDetail"), params: { id: account.value!.wallet!.id } })}
                            >
                                {t("Open wallet")}
                            </PgButton>
                        ) : null}
                    </PageHeader>
                    {error.value && !account.value ? (
                        <PgAlert
                            tone="danger"
                            v-slots={{
                                default: () => error.value,
                                actions: () => (
                                    <PgButton size="sm" variant="outlined" onClick={() => void load()}>
                                        {t("Retry")}
                                    </PgButton>
                                ),
                            }}
                        />
                    ) : null}
                    <GlAccountPanel accountId={accountId.value} showLines showBackToWallet={false} onChanged={() => void load()} />
                </PgStack>
            </PgPage>
        );
    },
    { rerender: true },
);

export default GlAccountDetailPage;
