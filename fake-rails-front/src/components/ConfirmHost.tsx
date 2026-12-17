import { dc, PgButton, PgDialog, useLocale } from "@pg/ui";
import { confirmRequest, resolveConfirm } from "@/utils/confirm";

export const ConfirmHost = dc(() => {
  const { t } = useLocale();
  return () => (
    <PgDialog
      modelValue={Boolean(confirmRequest.value)}
      onUpdate:modelValue={(value: boolean) => {
        if (!value) resolveConfirm(false);
      }}
      title={confirmRequest.value?.title ?? ""}
      size="sm"
      v-slots={{
        footer: () => (
          <>
            <PgButton variant="outlined" onClick={() => resolveConfirm(false)}>
              {confirmRequest.value?.cancelLabel || t("Cancel")}
            </PgButton>
            <PgButton
              variant={confirmRequest.value?.tone === "danger" ? "danger" : "primary"}
              onClick={() => resolveConfirm(true)}
            >
              {confirmRequest.value?.confirmLabel || t("Confirm")}
            </PgButton>
          </>
        ),
      }}
    >
      <p style={{ margin: 0 }}>{confirmRequest.value?.message ?? ""}</p>
    </PgDialog>
  );
});

export default ConfirmHost;
