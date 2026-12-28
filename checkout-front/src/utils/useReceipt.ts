import { ref } from "vue";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { formatAmount } from "@/utils/money";
import { useLocale } from "@/utils/vael-compat";
import { showSnackBar } from "@/utils/snackBar";
import { resolveTestMode } from "@/utils/sandboxCapability";
import { downloadReceipt } from "./receiptPdf";
import type { AttemptSnapshot, PayLinkSummary } from "@/components/renderers/types";

export function useReceipt() {
    const { current, t } = useLocale();
    const downloading = ref(false);
    const download = async (linkKey: string, attemptId: string, summary?: PayLinkSummary | null) => {
        if (!linkKey || !attemptId || downloading.value) return;
        downloading.value = true;
        try {
            // A link may have several prices. Read the settled attempt, never the first rail's quote.
            const [logs, link] = await Promise.all([
                api.get(urlsMap.payLogs(linkKey, attemptId)),
                summary ? null : api.get(urlsMap.payLink(linkKey)),
            ]);
            const payment: AttemptSnapshot = logs.data?.data ?? logs.data;
            const payload = link?.data?.data ?? link?.data;
            const shop: PayLinkSummary = summary ?? payload?.summary ?? payload;
            const amountText = String(payment?.amount ?? "").trim();
            const currencyText = String(payment?.currency ?? "").trim();
            const merchantName = String(shop?.merchantTradeName ?? "").trim();
            if (
                payment?.status !== "SUCCEEDED" ||
                payment.attemptId !== attemptId ||
                !payment.reference ||
                !amountText ||
                !/^\d+(?:\.\d+)?$/.test(amountText) ||
                !currencyText ||
                !merchantName
            ) {
                throw new Error("Incomplete receipt data");
            }
            await downloadReceipt(
                {
                    merchant: merchantName,
                    amount: formatAmount(amountText, currencyText),
                    reference: payment.reference,
                    sandbox: resolveTestMode(shop, linkKey),
                },
                current.value === "ar",
                t,
            );
        } catch (error) {
            // Log diagnostic failure without payer form data or secrets so issues are never silent.
            console.error("Receipt download failed:", error instanceof Error ? error.message : String(error));
            showSnackBar({ type: "error", message: t("Could not download the receipt. Please try again.") });
        } finally {
            downloading.value = false;
        }
    };
    return { downloading, download };
}
