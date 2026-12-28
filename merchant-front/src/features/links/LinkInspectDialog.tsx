import { dc } from "@/utils/dc";
import { ref, watch } from "vue";
import { useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import {
    DescriptionList,
    MetaPill,
    MoneyDisplay,
    MonoRef,
    PgAlert,
    PgButton,
    PgDialog,
    PgMetricStrip,
    PgStack,
    StateView,
    StatusBadge,
    type MetricItem,
} from "@pg/ui";
import { api } from "@/state/api";
import { sandboxGet } from "@/api/sandbox";
import { urlsMap } from "@/constants/urlsMap";
import { buildCheckoutUrl } from "@/utils/security/checkoutUrl";
import { copyToClipboard } from "@/utils/common";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { exportPaymentLinkPdf } from "./linkPdfExport";
import {
    attemptAmountOf,
    computeAvailableSlots,
    formatTimestamp,
    formatUses,
    normalizeLinkDetailPayload,
    railDisplayName,
    type LinkAttemptRecord,
    type LinkDetailPayload,
} from "./linkTypes";

export type LinkInspectDialogProps = {
    modelValue: boolean;
    linkId: string | null;
    sandbox?: boolean;
    onClose?: () => void;
};

export const LinkInspectDialog = dc(
    (props: LinkInspectDialogProps, _, { emit }) => {
        const { t, current } = useLocale();
        const router = useRouter();
        const loading = ref(false);
        const exporting = ref(false);
        const error = ref<string | null>(null);
        const detail = ref<LinkDetailPayload | null>(null);

        const locale = () => (current.value === "ar" ? "ar" : "en");

        const load = async () => {
            if (!props.modelValue || !props.linkId) return;
            loading.value = true;
            error.value = null;
            detail.value = null;
            try {
                if (props.sandbox) {
                    const data = await sandboxGet<Record<string, any>>(`/studio/links/${encodeURIComponent(props.linkId)}`);
                    detail.value = normalizeLinkDetailPayload(data);
                } else {
                    const [linkRes, attemptsRes] = await Promise.all([
                        api.get(urlsMap.linkDetail(props.linkId)),
                        api.get(urlsMap.linkAttempts(props.linkId)),
                    ]);
                    const linkData = linkRes.data?.data ?? linkRes.data ?? {};
                    const attemptsData = attemptsRes.data?.data ?? attemptsRes.data ?? {};
                    const attempts = (attemptsData.attempts ?? attemptsData.rows ?? attemptsData.items ?? []) as LinkAttemptRecord[];
                    detail.value = normalizeLinkDetailPayload(linkData, attempts);
                }
            } catch (e) {
                error.value = extractApiErrorMessage(e);
            } finally {
                loading.value = false;
            }
        };

        watch(
            () => [props.modelValue, props.linkId] as const,
            ([open]) => {
                if (open) void load();
            },
            { immediate: true },
        );

        const close = () => {
            emit("update:modelValue", false);
            props.onClose?.();
        };

        const checkoutUrl = () => (detail.value?.link.key ? buildCheckoutUrl(detail.value.link.key) : "");

        const exportPdf = async () => {
            if (!detail.value || exporting.value) return;
            exporting.value = true;
            try {
                await exportPaymentLinkPdf(detail.value, {
                    sandbox: Boolean(props.sandbox),
                    checkoutUrl: checkoutUrl(),
                    locale: locale(),
                    t,
                });
                showSnackBar({ type: "success", message: t("PDF exported") });
            } catch (e) {
                console.error("Payment link PDF export failed:", e);
                showSnackBar({ type: "error", message: t("Could not export PDF. Please try again.") });
            } finally {
                exporting.value = false;
            }
        };

        const openFullPage = () => {
            if (!props.linkId) return;
            const target = props.sandbox
                ? `/portal/sandbox/links/${encodeURIComponent(props.linkId)}`
                : `/portal/links/${encodeURIComponent(props.linkId)}`;
            close();
            void router.push(target);
        };

        const metrics = (): MetricItem[] => {
            const d = detail.value;
            if (!d) return [];
            const available = d.availableSlots ?? computeAvailableSlots(d.link);
            return [
                { key: "uses", label: t("Uses"), value: formatUses(d.link) },
                { key: "locks", label: t("Active locks"), value: String(d.link.activeLockedCount ?? 0) },
                { key: "slots", label: t("Available slots"), value: available === null ? "∞" : String(available) },
                { key: "succeeded", label: t("Succeeded"), value: String(d.attemptsSummary.succeeded), badgeTone: "success" },
                { key: "inProgress", label: t("In Progress"), value: String(d.attemptsSummary.inProgress), badgeTone: "info" },
                { key: "failed", label: t("Failed"), value: String(d.attemptsSummary.failed), badgeTone: "danger" },
            ];
        };

        return () => (
            <PgDialog
                modelValue={props.modelValue}
                onUpdate:modelValue={(value: boolean) => {
                    if (!value) close();
                }}
                title={detail.value?.link.title || t("Inspect payment link")}
                subtitle={detail.value?.link.key ?? props.linkId ?? ""}
                size="lg"
                v-slots={{
                    footer: () => (
                        <div class="d-flex flex-wrap justify-space-between align-center ga-2 w-100">
                            <div class="d-flex flex-wrap ga-2">
                                <PgButton
                                    variant="outlined"
                                    size="small"
                                    prependIcon="mdi-content-copy"
                                    disabled={!checkoutUrl()}
                                    onClick={() => {
                                        copyToClipboard(checkoutUrl());
                                        showSnackBar({ type: "success", message: t("Copied") });
                                    }}
                                >
                                    {t("Copy checkout URL")}
                                </PgButton>
                                <PgButton
                                    variant="tonal"
                                    size="small"
                                    prependIcon="mdi-file-download-outline"
                                    loading={exporting.value}
                                    disabled={!detail.value}
                                    onClick={() => void exportPdf()}
                                >
                                    {t("Export PDF")}
                                </PgButton>
                            </div>
                            <div class="d-flex flex-wrap ga-2">
                                <PgButton variant="text" size="small" onClick={close}>
                                    {t("Close")}
                                </PgButton>
                                <PgButton color="primary" size="small" prependIcon="mdi-open-in-new" disabled={!detail.value} onClick={openFullPage}>
                                    {t("Open full details")}
                                </PgButton>
                            </div>
                        </div>
                    ),
                }}
            >
                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : loading.value || !detail.value ? (
                    <StateView loading={true} minHeight="220px" />
                ) : (
                    <PgStack gap="md">
                        <div class="d-flex flex-wrap align-center ga-2">
                            <StatusBadge status={detail.value.link.state} />
                            <MetaPill label={props.sandbox ? "SANDBOX" : "LIVE"} tone={props.sandbox ? "warning" : "info"} />
                            <MoneyDisplay amount={detail.value.link.amount} currency={detail.value.link.currency} size="md" />
                        </div>

                        {detail.value.wallet && detail.value.wallet.status !== "ACTIVE" && (
                            <PgAlert tone="warning" density="compact">
                                {`${t("Settlement wallet status")}: ${detail.value.wallet.status}`}
                            </PgAlert>
                        )}
                        {detail.value.application && detail.value.application.status !== "ACTIVE" && (
                            <PgAlert tone="warning" density="compact">
                                {`${t("Application status")}: ${detail.value.application.status}`}
                            </PgAlert>
                        )}
                        {detail.value.merchantStatus &&
                            detail.value.merchantStatus !== "ACTIVE" &&
                            !(props.sandbox && detail.value.merchantStatus === "PENDING") && (
                                <PgAlert tone="warning" density="compact">
                                    {`${t("Merchant status")}: ${detail.value.merchantStatus}`}
                                </PgAlert>
                            )}

                        <PgMetricStrip items={metrics()} />

                        <DescriptionList
                            columns={2}
                            items={[
                                { label: t("Link Key"), value: <MonoRef value={detail.value.link.key} truncate={24} /> },
                                { label: t("Fee Bearer"), value: detail.value.link.feeBearer.replaceAll("_", " ") },
                                { label: t("Infinite Use"), value: detail.value.link.infiniteUse ? t("Yes") : t("No") },
                                { label: t("Expiry"), value: formatTimestamp(detail.value.link.expiresAt, locale()) },
                                {
                                    label: t("Application"),
                                    value: detail.value.application
                                        ? `${detail.value.application.name ?? "—"} (${detail.value.application.status})`
                                        : "—",
                                },
                                {
                                    label: t("Wallet"),
                                    value: detail.value.wallet
                                        ? `${detail.value.wallet.name || detail.value.wallet.id.slice(0, 8)} (${detail.value.wallet.status})`
                                        : "—",
                                },
                                {
                                    label: t("Allowed Rails"),
                                    value: detail.value.link.railWhitelist?.length ? detail.value.link.railWhitelist.join(", ") : t("All"),
                                },
                                { label: t("Created At"), value: formatTimestamp(detail.value.link.createdAt, locale()) },
                            ]}
                        />

                        <PgStack gap="xs">
                            <span class="text-subtitle-2">{`${t("Recent payment attempts")} (${detail.value.attempts.length})`}</span>
                            {detail.value.attempts.length === 0 ? (
                                <span class="text-body-2 text-medium-emphasis">{t("No payment attempts yet")}</span>
                            ) : (
                                <div class="d-flex flex-column ga-2">
                                    {detail.value.attempts.slice(0, 6).map((attempt) => (
                                        <div
                                            key={attempt.id}
                                            class="d-flex flex-wrap align-center justify-space-between ga-2 pa-2"
                                            style={{
                                                border: "1px solid var(--pg-border-subtle)",
                                                borderRadius: "var(--pg-radius-sm)",
                                            }}
                                        >
                                            <div class="d-flex align-center ga-2 flex-wrap">
                                                <MonoRef value={attempt.reference} truncate={18} />
                                                <StatusBadge status={attempt.status} size="sm" />
                                                {attempt.canonicalError && <MetaPill label={attempt.canonicalError} tone="danger" />}
                                            </div>
                                            <div class="d-flex align-center ga-3 text-caption">
                                                <span>{railDisplayName(attempt, locale() === "ar")}</span>
                                                <MoneyDisplay amount={attemptAmountOf(attempt)} currency={attempt.currency} size="sm" />
                                            </div>
                                        </div>
                                    ))}
                                </div>
                            )}
                        </PgStack>
                    </PgStack>
                )}
            </PgDialog>
        );
    },
    {
        props: ["modelValue", "linkId", "sandbox", "onClose"],
        emits: ["update:modelValue"],
    },
);

export default LinkInspectDialog;
