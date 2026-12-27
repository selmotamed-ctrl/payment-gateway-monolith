import { linkForSavedAttempt } from "@/utils/security/idempotency";
import { useReceipt } from "@/utils/useReceipt";
import { dc } from "@/utils/dc";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { useRoute } from "vue-router";
import { PgAlert, PgButton, PgSpinner } from "@pg/ui";
import CheckoutLayout from "@/layouts/checkout";
import { MonoRef, StatusBadge } from "@pg/ui";
import { api } from "@/state/api";
import { extractApiError } from "@/utils/errors/extractor";
import { errorKeyForCode } from "@/utils/security/errorMessages";

type ReturnedStatus = {
    attemptId: string;
    reference: string;
    status: string;
    redirect?: string;
};

/** Refunded/disputed attempts are settled for the hosted-return leg too. */
const SETTLED_STATUSES = new Set(["SUCCEEDED", "FAILED", "EXPIRED", "CANCELLED", "BLOCKED", "REFUNDED", "PARTIALLY_REFUNDED", "DISPUTED"]);

const POLL_INTERVAL_MS = 6_000;
const MAX_POLLS = 15;

/**
 * The hosted-return landing page (`CHECKOUT_FRONT_STATUS_PATH`, default
 * `/pay/status`). The checkout edge redirects the payer here with
 * `?attempt_token=<reference>[&reference=<reference>]`; the public return
 * endpoint performs the cooldown-guarded provider inquiry.
 */
const PayStatusPage = dc(() => {
    const { t } = useLocale();
    const route = useRoute();
    const receipt = useReceipt();

    const loading = ref(true);
    const error = ref<string | null>(null);
    const snapshot = ref<ReturnedStatus | null>(null);
    let timer: number | null = null;
    let polls = 0;
    let disposed = false;
    let requestEpoch = 0;
    let requestController: AbortController | null = null;

    const attemptToken = computed(() => String(route.query.attempt_token ?? route.query.attemptToken ?? route.query.reference ?? ""));
    const reference = computed(() => snapshot.value?.reference ?? String(route.query.reference ?? ""));
    const receiptLink = computed(() => (snapshot.value?.status === "SUCCEEDED" ? linkForSavedAttempt(snapshot.value.attemptId) : null));
    const settled = computed(() => Boolean(snapshot.value && SETTLED_STATUSES.has(snapshot.value.status)));

    const cancelTimer = () => {
        if (timer !== null) {
            window.clearTimeout(timer);
            timer = null;
        }
    };

    const scheduleNext = () => {
        cancelTimer();
        if (disposed || !snapshot.value || settled.value || polls >= MAX_POLLS) {
            return;
        }
        polls += 1;
        timer = window.setTimeout(() => void load(true), POLL_INTERVAL_MS);
    };

    const load = async (silent = false) => {
        if (disposed) {
            return;
        }
        cancelTimer();
        requestController?.abort();
        const epoch = ++requestEpoch;
        const controller = new AbortController();
        requestController = controller;
        if (!silent) {
            loading.value = true;
            error.value = null;
            polls = 0;
        }
        if (!attemptToken.value) {
            requestController = null;
            loading.value = false;
            error.value = t("The return link is incomplete");
            return;
        }
        try {
            const response = await api.get(`v1/return/${encodeURIComponent(attemptToken.value)}?format=json`, {
                signal: controller.signal,
            });
            if (disposed || epoch !== requestEpoch) {
                return;
            }
            snapshot.value = (response.data?.data ?? response.data) as ReturnedStatus;
            error.value = null;
        } catch (e) {
            if (disposed || epoch !== requestEpoch || controller.signal.aborted) {
                return;
            }
            const extracted = extractApiError(e);
            error.value =
                extracted?.status === 404 ? t("This Payment Link Is No Longer Available") : t(errorKeyForCode(extracted?.code, extracted?.status));
        } finally {
            if (requestController === controller) {
                requestController = null;
            }
            if (!disposed && epoch === requestEpoch) {
                loading.value = false;
                scheduleNext();
            }
        }
    };

    onMounted(() => {
        void load();
    });

    onBeforeUnmount(() => {
        disposed = true;
        requestEpoch += 1;
        requestController?.abort();
        requestController = null;
        cancelTimer();
    });

    const outcomeTitle = computed(() => {
        const status = snapshot.value?.status;
        if (status === "SUCCEEDED") return t("Payment Complete");
        if (status === "EXPIRED") return t("Payment Expired");
        if (status === "CANCELLED") return t("Payment Cancelled");
        if (status === "REFUNDED") return t("Payment Refunded");
        if (status === "PARTIALLY_REFUNDED") return t("Payment Partially Refunded");
        if (status === "DISPUTED") return t("Payment Disputed");
        if (status === "FAILED" || status === "BLOCKED") return t("Payment Failed");
        return t("Your payment is still being processed");
    });

    return () => (
        <CheckoutLayout title={t("Returning from the payment provider")}>
            <section class="payer-task payer-return" aria-live="polite">
                <div style={{ display: "flex", flexDirection: "column", gap: "16px", alignItems: "center", minWidth: 0 }}>
                    {loading.value ? (
                        <PgSpinner indeterminate size={42} color="primary" />
                    ) : error.value ? (
                        <>
                            <PgAlert tone="danger" density="compact">
                                {error.value}
                            </PgAlert>
                            <PgButton variant="tonal" onClick={() => void load()}>
                                {t("Try again")}
                            </PgButton>
                        </>
                    ) : snapshot.value ? (
                        <>
                            <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: "8px" }}>
                                <span style={{ fontSize: "18px", fontWeight: 600, textAlign: "center" }}>{outcomeTitle.value}</span>
                                {snapshot.value.status === "SUCCEEDED" && (
                                    <span class="payer-success" aria-hidden="true">
                                        ✓
                                    </span>
                                )}
                                <StatusBadge status={snapshot.value.status} />
                                {!settled.value && <p>{t("Please do not pay again while we check the result.")}</p>}
                            </div>
                            {reference.value && (
                                <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: "6px" }}>
                                    <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>{t("Payment Reference")}</span>
                                    <div style={{ maxWidth: "100%", overflowX: "auto" }}>
                                        <MonoRef value={reference.value} />
                                    </div>
                                </div>
                            )}
                            {receiptLink.value && (
                                <PgButton
                                    color="primary"
                                    block
                                    loading={receipt.downloading.value}
                                    onClick={() => void receipt.download(receiptLink.value!, snapshot.value!.attemptId)}
                                >
                                    {t("Download receipt (PDF)")}
                                </PgButton>
                            )}
                            {settled.value && (
                                <span
                                    style={{
                                        fontSize: "13px",
                                        color: "var(--pg-ink-muted)",
                                        textAlign: "center",
                                        maxWidth: "42ch",
                                    }}
                                >
                                    {t("You can close this page and return to the merchant.")}
                                </span>
                            )}
                            <PgButton variant="tonal" onClick={() => void load()}>
                                {t("Check status now")}
                            </PgButton>
                        </>
                    ) : null}
                </div>
            </section>
        </CheckoutLayout>
    );
});

export default PayStatusPage;
