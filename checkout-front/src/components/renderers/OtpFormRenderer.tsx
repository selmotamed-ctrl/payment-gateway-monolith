import { dc } from "@/utils/dc";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgButton, PgTextField} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {ThemedText} from "@pg/ui";
import {FormField} from "@pg/ui";
import { normalizeArabicDigits } from "@/utils/arabic";
import type { OtpClientAction } from "./types";

export type OtpFormRendererProps = {
    action: OtpClientAction;
    submitting?: boolean;
    resending?: boolean;
    /** Verification attempts already used on this attempt (from the attempt logs). */
    attemptsUsed?: number | null;
    /** Server-reported resend budget after a resend. */
    resendAttemptsRemaining?: number | null;
    /** Server-reported cooldown (seconds) after a resend. */
    resendAvailableInSeconds?: number | null;
    /** Increments after every successful resend so an unchanged cooldown restarts. */
    resendNonce?: number;
    error?: string | null;
    onSubmit: (otp: string) => void;
    onResend?: () => void;
};

export const OtpFormRenderer = dc(
    (props: OtpFormRendererProps) => {
        const { t } = useLocale();
        const otp = ref("");
        const localError = ref<string | null>(null);
        const cooldown = ref(Math.max(0, Number(props.action.resend_cooldown_seconds ?? 0)));
        let cooldownTimer: number | null = null;

        const stopCooldown = () => {
            if (cooldownTimer !== null) {
                window.clearInterval(cooldownTimer);
                cooldownTimer = null;
            }
        };

        const startCooldown = (seconds: number) => {
            stopCooldown();
            cooldown.value = Math.max(0, Math.round(seconds));
            if (cooldown.value <= 0) {
                return;
            }
            cooldownTimer = window.setInterval(() => {
                cooldown.value = Math.max(0, cooldown.value - 1);
                if (cooldown.value === 0) {
                    stopCooldown();
                }
            }, 1000);
        };

        onMounted(() => {
            if (cooldown.value > 0) {
                startCooldown(cooldown.value);
            }
        });
        onBeforeUnmount(stopCooldown);

        watch(
            () => props.resendNonce,
            () => {
                if (typeof props.resendAvailableInSeconds === "number" && Number.isFinite(props.resendAvailableInSeconds)) {
                    startCooldown(props.resendAvailableInSeconds);
                }
            },
        );

        const maskedTarget = computed(() => props.action.masked_phone ?? "");
        const fieldError = computed(() => props.error || localError.value || "");
        const targetHint = computed(() =>
            maskedTarget.value ? `${t("Enter The Code Sent To")} ${maskedTarget.value}` : "",
        );
        // Verification attempts are owned by the server: a resend never spends one.
        const attemptsLeft = computed(() => {
            const used = Math.max(0, Number(props.attemptsUsed ?? 0));
            return Math.max(0, Number(props.action.max_attempts ?? 0) - used);
        });
        const resendDisabled = computed(() => props.resending === true || cooldown.value > 0);

        const submit = () => {
            if (props.submitting) {
                return;
            }
            const normalized = normalizeArabicDigits(otp.value).replace(/\s+/g, "");
            if (normalized.length !== props.action.otp_length) {
                localError.value = t("Invalid Code");
                return;
            }
            if (!/^\d+$/.test(normalized)) {
                localError.value = t("Invalid Code");
                return;
            }
            localError.value = null;
            props.onSubmit(normalized);
        };

        const resend = () => {
            if (!props.onResend || resendDisabled.value) {
                return;
            }
            props.onResend();
        };

        return () => (
            <ThemedView style={{ gap: "14px", width: "100%" }}>
                <ThemedText
                    type="defaultSemiBold"
                    style={{ fontSize: "17px", color: "var(--pg-ink-primary)" }}
                >
                    {t("Enter Verification Code")}
                </ThemedText>

                <FormField
                    label={t("One Time Password")}
                    hint={targetHint.value}
                    error={fieldError.value}
                    required
                >
                    <PgTextField
                        aria-label={t("One Time Password")}
                        inputmode="numeric"
                        autocomplete="one-time-code"
                        dir="ltr"
                        modelValue={otp.value}
                        error={!!fieldError.value}
                        onUpdate:modelValue={(v: string) => {
                            otp.value = normalizeArabicDigits(v).replace(/\D/g, "").slice(0, props.action.otp_length);
                            localError.value = null;
                        }}
                        onKeydown={(e: KeyboardEvent) => {
                            if (e.key === "Enter" && !props.submitting) {
                                submit();
                            }
                        }}
                    />
                </FormField>

                <ThemedView style={{ flexDirection: "row", justifyContent: "space-between", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                    <ThemedText style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                        {t("Attempts Remaining")}: {attemptsLeft.value}
                    </ThemedText>
                    {props.onResend && (
                        <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                            {cooldown.value > 0 ? (
                                <ThemedText style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                                    {t("Resend available in {seconds}s", { seconds: cooldown.value })}
                                </ThemedText>
                            ) : (
                                typeof props.resendAttemptsRemaining === "number" && (
                                    <ThemedText style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                                        {t("Resends Remaining")}: {Math.max(0, props.resendAttemptsRemaining)}
                                    </ThemedText>
                                )
                            )}
                            <PgButton
                                variant="text"
                                size="small"
                                loading={props.resending === true}
                                disabled={resendDisabled.value}
                                onClick={resend}
                            >
                                {t("Resend Code")}
                            </PgButton>
                        </div>
                    )}
                </ThemedView>

                <PgButton color="primary" size="large" block loading={props.submitting} disabled={props.submitting === true} onClick={submit}>
                    {t("Verify & Pay")}
                </PgButton>
            </ThemedView>
        );
    },
    {
        props: [
            "action",
            "submitting",
            "resending",
            "attemptsUsed",
            "resendAttemptsRemaining",
            "resendAvailableInSeconds",
            "resendNonce",
            "error",
            "onSubmit",
            "onResend",
        ],
    },
);

export default OtpFormRenderer;
