import { dc } from "@/utils/dc";
import { computed, ref } from "vue";
import { PgAlert, PgCard, PgStatusBadge, TableRowActions, useLocale } from "@pg/ui";
import { postHostedAction } from "@/utils/api";
import { describeError } from "@/utils/errors";
import { readRuntimeCheckoutConfig, resolveCheckoutOrigin } from "@/utils/security";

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
  const error = ref("");
  const busy = ref(false);

  const post = (type: string, payload: Record<string, unknown>): boolean => {
    // Never "*" and never a build-time env value: use the runtime embedding parent, an
    // explicitly runtime-configured allowlisted origin, or the validated referrer.
    const targetOrigin = resolveCheckoutOrigin({
      ancestorOrigin: window.location.ancestorOrigins?.[0],
      referrer: document.referrer,
      runtimeConfig: readRuntimeCheckoutConfig(),
    });
    if (!targetOrigin) {
      error.value = t("Unable to determine the checkout origin for the widget callback.");
      return false;
    }
    window.parent?.postMessage({ type, payload }, targetOrigin);
    return true;
  };

  const complete = async (serverPayment: boolean) => {
    if (busy.value) return;
    error.value = "";
    if (serverPayment && reference) {
      busy.value = true;
      try {
        const result = await postHostedAction<{ ok?: boolean }>(reference, "APPROVE");
        if (result && result.ok === false) {
          throw new Error(t("The hosted payment action was rejected."));
        }
      } catch (caught) {
        error.value = describeError(caught, t);
        return;
      } finally {
        busy.value = false;
      }
    }
    // The checkout edge rejects monetary fields anywhere in a client-event payload
    // (`400 AMOUNT_NOT_ACCEPTED`); money comes from the payment link, not the widget.
    post("fake-rails:complete", { reference, status: "PAID" });
  };

  const decline = async () => {
    if (busy.value) return;
    error.value = "";
    if (reference) {
      busy.value = true;
      try {
        await postHostedAction(reference, "DECLINE");
      } catch (caught) {
        error.value = describeError(caught, t);
        return;
      } finally {
        busy.value = false;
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
          {error.value ? (
            <PgAlert tone="danger" density="compact" class="mb-3">
              {error.value}
            </PgAlert>
          ) : null}
          <div class="d-flex justify-end">
            <TableRowActions
              primaryAction={{
                label: t("Complete card payment"),
                icon: "mdi-credit-card-check-outline",
                disabled: busy.value,
                loading: busy.value,
                onClick: () => void complete(true),
              }}
              items={[
                { key: "spoof", label: t("Spoof browser callback without server payment"), icon: "mdi-call-split", disabled: busy.value, onClick: () => void complete(false) },
                { key: "decline", label: t("Trigger card decline"), icon: "mdi-credit-card-off-outline", danger: true, dividerBefore: true, disabled: busy.value, onClick: () => void decline() },
                { key: "cancel", label: t("Cancel"), icon: "mdi-close", disabled: busy.value, onClick: cancel },
              ]}
            />
          </div>
        </PgCard>
      </div>
    </div>
  );
});

export default WidgetFramePage;
