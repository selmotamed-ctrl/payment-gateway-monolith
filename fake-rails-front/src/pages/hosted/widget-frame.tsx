import { dc } from "@/utils/dc";
import { computed } from "vue";
import { PgAlert, PgCard, PgStatusBadge, TableRowActions, useLocale } from "@pg/ui";
import { postHostedAction } from "@/utils/api";
import { resolveCheckoutOrigin } from "@/utils/security";

const WidgetFramePage = dc(() => {
  const { t } = useLocale();
  const params = new URLSearchParams(window.location.search);
  const reference =
    params.get("MerchantReference") ??
    params.get("merchantReference") ??
    params.get("merchant_reference") ??
    params.get("reference") ??
    params.get("our_reference") ??
    params.get("merchantTransInfo") ??
    "";
  const amount = params.get("AmountTrxn") ?? params.get("amount") ?? "0.00";
  const rail = params.get("rail") ?? "moamalat";

  const post = (type: string, payload: Record<string, unknown>) => {
    // Never "*": post only to the known checkout origin (VITE_CHECKOUT_ORIGIN, else the embedding parent).
    const targetOrigin = resolveCheckoutOrigin(
      import.meta.env.VITE_CHECKOUT_ORIGIN,
      window.location.ancestorOrigins?.[0],
      document.referrer,
    );
    if (!targetOrigin) {
      return;
    }
    window.parent?.postMessage({ type, payload }, targetOrigin);
  };

  const complete = async (serverPayment: boolean) => {
    if (serverPayment && reference) {
      try {
        await postHostedAction(reference, "APPROVE");
      } catch {
        // The widget still reports completion so the spoof test is possible.
      }
    }
    // The checkout edge rejects monetary fields anywhere in a client-event payload
    // (`400 AMOUNT_NOT_ACCEPTED`); money comes from the payment link, not the widget.
    post("fake-rails:complete", { reference, status: "PAID" });
  };

  const decline = async () => {
    if (reference) {
      try {
        await postHostedAction(reference, "DECLINE");
      } catch {
        // ignore
      }
    }
    post("fake-rails:error", { reference, status: "FAILED", error: "INSUFFICIENT_FUNDS" });
  };

  const cancel = () => post("fake-rails:cancel", { reference, status: "CANCELLED" });

  const badge = computed(() => (rail === "mpgs" ? t("MPGS 3-D Secure") : t("Moamalat Lightbox")));

  return () => (
    <div class="pg-hosted">
      <div class="pg-hosted__card">
        <PgCard>
          <div class="d-flex align-center mb-3 ga-2 flex-wrap">
            <strong>{badge.value}</strong>
            <PgStatusBadge status={rail} label={rail} toneOverride="neutral" showDot={false} />
          </div>
          <div class="d-flex justify-space-between mb-1">
            <span>{t("Reference")}</span>
            <span class="pg-mono">{reference || "-"}</span>
          </div>
          <div class="d-flex justify-space-between mb-4">
            <span>{t("Amount")}</span>
            <strong class="pg-money pg-tabular">{amount}</strong>
          </div>
          <PgAlert tone="info" density="compact" class="mb-3">
            {t("Sandbox card: 4111 1111 1111 1111 · any future expiry · CVV 123")}
          </PgAlert>
          <div class="d-flex justify-end">
            <TableRowActions
              primaryAction={{
                label: t("Complete card payment"),
                icon: "mdi-credit-card-check-outline",
                onClick: () => complete(true),
              }}
              items={[
                { key: "spoof", label: t("Spoof browser callback without server payment"), icon: "mdi-call-split", onClick: () => complete(false) },
                { key: "decline", label: t("Trigger card decline"), icon: "mdi-credit-card-off-outline", danger: true, dividerBefore: true, onClick: decline },
                { key: "cancel", label: t("Cancel"), icon: "mdi-close", onClick: cancel },
              ]}
            />
          </div>
        </PgCard>
      </div>
    </div>
  );
});

export default WidgetFramePage;
