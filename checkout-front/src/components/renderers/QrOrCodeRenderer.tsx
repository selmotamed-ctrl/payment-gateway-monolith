import { dc } from "@/utils/dc";
import { computed, ref, watch } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgAlert, PgSpinner} from "@pg/ui";
import QRCode from "qrcode";
import {ThemedView} from "@pg/ui";
import {ThemedText} from "@pg/ui";
import type { QrOrCodeClientAction } from "./types";
import { safeDeepLink } from "@/utils/security/deepLink";

export type QrOrCodeRendererProps = {
    action: QrOrCodeClientAction;
    error?: string | null;
};

export const QrOrCodeRenderer = dc(
    (props: QrOrCodeRendererProps) => {
        const { t, current } = useLocale();
        const qrDataUrl = ref<string | null>(null);
        const qrError = ref<string | null>(null);

        // The core sends `qr_payload` when the gateway produced one; a deep link
        // or the pay code is a safe scannable fallback for providers that only
        // return a reference.
        const qrValue = computed(
            () => props.action.qr_payload || props.action.deep_link_url || props.action.pay_code || "",
        );

        const build = async () => {
            qrError.value = null;
            if (!qrValue.value) {
                qrDataUrl.value = null;
                qrError.value = t("QR code is not available");
                return;
            }
            try {
                qrDataUrl.value = await QRCode.toDataURL(qrValue.value, {
                    width: 260,
                    margin: 4,
                    errorCorrectionLevel: "M",
                });
            } catch (e) {
                void e;
                qrError.value = t("Something went wrong");
            }
        };

        watch(
            () => qrValue.value,
            () => {
                void build();
            },
            { immediate: true },
        );

        const instructions = () =>
            current.value === "ar" ? props.action.instructions_ar : props.action.instructions_en;

        return () => (
            <ThemedView style={{ gap: "16px", width: "100%", alignItems: "center" }}>
                <ThemedText
                    type="defaultSemiBold"
                    style={{ fontSize: "17px", color: "var(--pg-ink-primary)" }}
                >
                    {t("Scan The QR Code")}
                </ThemedText>

                {(props.error || qrError.value) && (
                    <PgAlert tone="danger" density="compact">
                        {props.error || qrError.value}
                    </PgAlert>
                )}

                {qrDataUrl.value ? (
                    <div
                        style={{
                            maxWidth: "100%",
                            padding: "12px",
                            backgroundColor: "var(--pg-bg-surface)",
                            borderRadius: "var(--pg-radius-md)",
                            border: "1px solid var(--pg-border-subtle)",
                        }}
                    >
                        <img src={qrDataUrl.value} alt={t("QR Code")} width={240} height={240} style={{ maxWidth: "100%", height: "auto" }} />
                    </div>
                ) : (
                    !qrError.value && <PgSpinner indeterminate size={40} color="primary" />
                )}

                {props.action.pay_code && (
                    <ThemedView style={{ alignItems: "center", gap: "4px" }}>
                        <ThemedText style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                            {t("Pay Code")}
                        </ThemedText>
                        <ThemedText
                            type="defaultSemiBold"
                            style={{
                                fontSize: "22px",
                                letterSpacing: "0.08em",
                                direction: "ltr",
                                color: "var(--pg-ink-primary)",
                            }}
                        >
                            {props.action.pay_code}
                        </ThemedText>
                    </ThemedView>
                )}

                {instructions() && (
                    <ThemedText
                        style={{
                            fontSize: "13px",
                            color: "var(--pg-ink-secondary)",
                            textAlign: "center",
                        }}
                    >
                        {instructions()}
                    </ThemedText>
                )}

                {safeDeepLink(props.action.deep_link_url) && (
                    <a
                        href={safeDeepLink(props.action.deep_link_url) as string}
                        rel="noopener noreferrer"
                        style={{
                            fontSize: "13px",
                            color: "var(--pg-accent-interactive)",
                            textDecoration: "none",
                        }}
                    >
                        {t("Deep Link")}
                    </a>
                )}

                {props.action.expires_at && (
                    <ThemedText style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                        {t("Expires At")}: {props.action.expires_at}
                    </ThemedText>
                )}
            </ThemedView>
        );
    },
    {
        props: ["action", "error"],
    },
);

export default QrOrCodeRenderer;
