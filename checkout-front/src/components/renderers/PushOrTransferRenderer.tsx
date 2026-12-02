import { dc } from "@/utils/dc";
import { computed, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgAlert, PgButton, PgFileUpload} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {ThemedText} from "@pg/ui";
import {DescriptionList, FormField, MonoRef, type DescriptionItem} from "@pg/ui";
import type { PushOrTransferClientAction } from "./types";

export type PushOrTransferRendererProps = {
    action: PushOrTransferClientAction;
    error?: string | null;
    proofUploading?: boolean;
    onProof?: (file: File | null) => void;
    onCancel?: () => void;
};

export const PushOrTransferRenderer = dc(
    (props: PushOrTransferRendererProps) => {
        const { t, current } = useLocale();
        const proofName = ref<string | null>(null);

        const instructions = computed(() =>
            current.value === "ar" ? props.action.instructions_ar : props.action.instructions_en,
        );
        // Never show a control that has nowhere to go: the backend must both
        // allow uploads and the payer page must supply the upload handler.
        const canUploadProof = computed(() => Boolean(props.action.proof_upload_allowed && props.onProof));
        const canCancel = computed(() => props.action.cancel_supported !== false && Boolean(props.onCancel));

        return () => {
            const referenceItems: DescriptionItem[] = [
                {
                    label: t("Transfer To"),
                    value: <MonoRef value={props.action.destination_account} />,
                },
                {
                    label: t("Payment Reference"),
                    value: <MonoRef value={props.action.payment_reference} />,
                },
            ];
            if (props.action.wallet_hint) {
                referenceItems.push({
                    label: t("Wallet Balance"),
                    value: props.action.wallet_hint,
                });
            }

            return (
                <ThemedView style={{ gap: "16px", width: "100%" }}>
                    <ThemedText
                        type="defaultSemiBold"
                        style={{ fontSize: "17px", color: "var(--pg-ink-primary)" }}
                    >
                        {t("Instructions")}
                    </ThemedText>

                    {props.error && (
                        <PgAlert tone="danger" density="compact">
                            {props.error}
                        </PgAlert>
                    )}

                    <DescriptionList ariaLabel={t("Instructions")} items={referenceItems} />

                    {instructions.value && (
                        <ThemedText
                            style={{ fontSize: "13px", color: "var(--pg-ink-secondary)", lineHeight: 1.8 }}
                        >
                            {instructions.value}
                        </ThemedText>
                    )}

                    {canUploadProof.value && (
                        <FormField label={t("Submit Proof")}>
                            <PgFileUpload
                                aria-label={t("Submit Proof")}
                                modelValue={null}
                                loading={props.proofUploading === true}
                                disabled={props.proofUploading === true}
                                onUpdate:modelValue={(v: File | File[] | null) => {
                                    const picked = Array.isArray(v) ? (v[0] ?? null) : v;
                                    proofName.value = picked ? picked.name : null;
                                    props.onProof?.(picked);
                                }}
                            />
                            {proofName.value && (
                                <PgAlert tone="success" density="compact">
                                    {t("Proof attached")}: {proofName.value}
                                </PgAlert>
                            )}
                        </FormField>
                    )}

                    {props.action.expires_at && (
                        <ThemedText style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                            {t("Expires At")}: {props.action.expires_at}
                        </ThemedText>
                    )}

                    {canCancel.value && (
                        <PgButton variant="tonal" onClick={() => props.onCancel?.()}>
                            {t("Cancel")}
                        </PgButton>
                    )}
                </ThemedView>
            );
        };
    },
    {
        props: ["action", "error", "proofUploading", "onProof", "onCancel"],
    },
);

export default PushOrTransferRenderer;
