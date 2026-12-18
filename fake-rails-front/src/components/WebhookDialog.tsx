import { dc } from "@/utils/dc";
import { ref, watch } from "vue";
import {
  PgAlert,
  PgAutocomplete,
  PgButton,
  PgFormModal,
  PgSwitch,
  PgTextField,
  showToast,
  useLocale,
} from "@pg/ui";
import { api } from "@/utils/api";
import { describeError } from "@/utils/errors";
import { WEBHOOK_EVENTS } from "@/utils/labels";

export const WebhookDialog = dc(
  (
    props: {
      modelValue: boolean;
      transactionId: string | null;
      transactionLabel?: string;
      onClose?: () => void;
      onQueued?: () => void;
    },
    _expose,
    _ctx,
  ) => {
    const { t } = useLocale();
    const event = ref("payment.paid");
    const status = ref("PAID");
    const delaySeconds = ref("0");
    const duplicateCount = ref("1");
    const corruptSignature = ref(false);
    const outOfOrder = ref(false);
    const busy = ref(false);
    const error = ref("");

    const reset = () => {
      error.value = "";
      event.value = "payment.paid";
      status.value = "PAID";
      delaySeconds.value = "0";
      duplicateCount.value = "1";
      corruptSignature.value = false;
      outOfOrder.value = false;
    };

    watch(
      () => props.modelValue,
      (open) => {
        if (open) reset();
      },
    );

    const close = () => {
      if (busy.value) return;
      props.onClose?.();
    };

    const fire = async () => {
      if (!props.transactionId || busy.value) return;
      error.value = "";
      busy.value = true;
      try {
        await api(`/portal-api/webhooks/${encodeURIComponent(props.transactionId)}/fire`, {
          method: "POST",
          body: {
            event: event.value,
            status: status.value,
            delaySeconds: Number(delaySeconds.value) || 0,
            duplicateCount: Number(duplicateCount.value) || 1,
            corruptSignatureChancePercent: corruptSignature.value ? 100 : 0,
            outOfOrderPendingAfterPaid: outOfOrder.value,
          },
        });
        showToast({ tone: "success", message: t("Webhook queued") });
        props.onQueued?.();
        props.onClose?.();
      } catch (caught) {
        error.value = describeError(caught, t);
      } finally {
        busy.value = false;
      }
    };

    const dispute = async () => {
      if (!props.transactionId || busy.value) return;
      error.value = "";
      busy.value = true;
      try {
        await api(`/portal-api/webhooks/${encodeURIComponent(props.transactionId)}/dispute`, {
          method: "POST",
          body: {},
        });
        showToast({ tone: "success", message: t("Dispute webhook queued") });
        props.onQueued?.();
        props.onClose?.();
      } catch (caught) {
        error.value = describeError(caught, t);
      } finally {
        busy.value = false;
      }
    };

    return () => (
      <PgFormModal
        modelValue={props.modelValue}
        onUpdate:modelValue={(value: boolean) => {
          if (!value) close();
        }}
        title={t("Compose webhook")}
        subtitle={props.transactionLabel ? `${t("Transaction")}: ${props.transactionLabel}` : (props.transactionId ?? "")}
        size="md"
        loading={busy.value}
        error={error.value}
        v-slots={{
          footer: () => (
            <>
              <PgButton variant="outlined" disabled={busy.value} onClick={close}>
                {t("Cancel")}
              </PgButton>
              <PgButton
                variant="outlined-warning"
                disabled={!props.transactionId || busy.value}
                loading={busy.value}
                onClick={() => void dispute()}
              >
                {t("Open dispute webhook")}
              </PgButton>
              <PgButton
                variant="primary"
                disabled={!props.transactionId || busy.value}
                loading={busy.value}
                onClick={() => void fire()}
              >
                {t("Fire webhook")}
              </PgButton>
            </>
          ),
        }}
      >
        <div class="fr-field-grid">
          {!props.transactionId ? (
            <div class="fr-page-section" style={{ gridColumn: "1 / -1" }}>
              <PgAlert tone="warning" density="compact">
                {t("Select a transaction before composing a webhook.")}
              </PgAlert>
            </div>
          ) : null}
          <div class="pg-field-wrapper">
            <label>{t("Event")}</label>
            <PgAutocomplete aria-label={t("Event")}
              density="compact"
              variant="outlined"
              hideDetails
              items={[...WEBHOOK_EVENTS]}
              modelValue={event.value}
              onUpdate:modelValue={(value: string) => {
                event.value = value ?? "payment.paid";
              }}
            />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Payload status")}</label>
            <PgAutocomplete aria-label={t("Payload status")}
              density="compact"
              variant="outlined"
              hideDetails
              items={["PAID", "FAILED", "CANCELLED", "REFUNDED", "DISPUTED"]}
              modelValue={status.value}
              onUpdate:modelValue={(value: string) => {
                status.value = value ?? "PAID";
              }}
            />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Delay (seconds)")}</label>
            <PgTextField aria-label={t("Delay (seconds)")}
              type="number"
              density="compact"
              variant="outlined"
              hideDetails
              modelValue={delaySeconds.value}
              onUpdate:modelValue={(value: string) => {
                delaySeconds.value = value ?? "0";
              }}
            />
          </div>
          <div class="pg-field-wrapper">
            <label>{t("Duplicate count")}</label>
            <PgTextField aria-label={t("Duplicate count")}
              type="number"
              density="compact"
              variant="outlined"
              hideDetails
              modelValue={duplicateCount.value}
              onUpdate:modelValue={(value: string) => {
                duplicateCount.value = value ?? "1";
              }}
            />
          </div>
        </div>
        <div class="fr-page-section" style={{ gap: "10px" }}>
          <PgSwitch
            label={t("Forge / corrupt signature (100%)")}
            modelValue={corruptSignature.value}
            onUpdate:modelValue={(value: boolean) => {
              corruptSignature.value = value === true;
            }}
          />
          <PgSwitch
            label={t("Send PENDING after PAID (out of order)")}
            modelValue={outOfOrder.value}
            onUpdate:modelValue={(value: boolean) => {
              outOfOrder.value = value === true;
            }}
          />
          <PgAlert tone="info" density="compact">
            {t("Tester-only controls: deliveries are queued to the transaction webhook target and can be replayed or tampered from the Webhooks page.")}
          </PgAlert>
        </div>
      </PgFormModal>
    );
  },
  { props: ["modelValue", "transactionId", "transactionLabel", "onClose", "onQueued"] },
);

export default WebhookDialog;
