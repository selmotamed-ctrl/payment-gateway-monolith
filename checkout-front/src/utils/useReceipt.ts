import { ref } from "vue";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { formatAmount } from "@/utils/money";
import { useLocale } from "@/utils/vael-compat";
import { showSnackBar } from "@/utils/snackBar";
import { resolveTestMode } from "@/utils/sandboxCapability";
import type { AttemptSnapshot, PayLinkSummary } from "@/components/renderers/types";

export function useReceipt() {
    const { current, t } = useLocale();
    const downloading = ref(false);
    const download = async (linkKey: string, attemptId: string, summary?: PayLinkSummary | null) => {
        if (!linkKey || !attemptId || downloading.value) return;
        downloading.value = true;
        try {
            // A link may have several prices. Read the settled attempt, never the first rail's quote.
            const [logs, link, pdf] = await Promise.all([
                api.get(urlsMap.payLogs(linkKey, attemptId)),
                summary ? null : api.get(urlsMap.payLink(linkKey)),
                import("./receiptPdf"),
            ]);
            const payment: AttemptSnapshot = logs.data?.data ?? logs.data;
            const payload = link?.data?.data ?? link?.data;
            const shop: PayLinkSummary = summary ?? payload?.summary ?? payload;
            if (
                payment?.status !== "SUCCEEDED" ||
                payment.attemptId !== attemptId ||
                !payment.reference ||
                !payment.amount ||
                !/^\d+(?:\.\d+)?$/.test(payment.amount) ||
                !payment.currency ||
                !shop?.merchantTradeName
            ) {
                throw new Error("Incomplete receipt");
            }
            await pdf.downloadReceipt(
                {
                    merchant: shop.merchantTradeName,
                    amount: formatAmount(payment.amount, payment.currency),
                    reference: payment.reference,
                    sandbox: resolveTestMode(shop, linkKey),
                },
                current.value === "ar",
                t,
            );
        } catch {
            showSnackBar({ type: "error", message: t("Could not download the receipt. Please try again.") });
        } finally {
            downloading.value = false;
        }
    };
    return { downloading, download };
}
