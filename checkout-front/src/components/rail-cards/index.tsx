import { dc } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import { PgIcon, PgProviderBadge } from "@pg/ui";
import { ThemedText } from "@pg/ui";
import type { RailDescriptor } from "@/components/renderers/types";
import { paySummaryProviderInput } from "@/utils/sandboxCapability";

export type RailCardsProps = {
    rails: RailDescriptor[];
    selectedCode: string | null;
    onSelect: (rail: RailDescriptor) => void;
};

const collectionModeIcon = (mode: string): string => {
    switch (mode) {
        case "OTP_PULL":
            return "mdi-message-badge-outline";
        case "REDIRECT":
            return "mdi-open-in-new";
        case "EMBEDDED":
            return "mdi-credit-card-outline";
        case "QR_DISPLAY":
        case "PAY_CODE":
            return "mdi-qrcode";
        case "PUSH_APPROVAL":
            return "mdi-cellphone-message";
        case "DEEP_LINK":
            return "mdi-link-variant";
        default:
            return "mdi-cash-multiple";
    }
};

/** Human words for the collection mode; never expose the raw enum on the payer surface. */
const collectionModeLabel = (mode: string): string => {
    switch (mode) {
        case "OTP_PULL":
            return "One-time code";
        case "REDIRECT":
            return "Redirect";
        case "EMBEDDED":
            return "Embedded card";
        case "QR_DISPLAY":
            return "QR code";
        case "PAY_CODE":
            return "Payment code";
        case "PUSH_APPROVAL":
            return "App approval";
        case "DEEP_LINK":
            return "Deep link";
        default:
            return "Pay directly";
    }
};

/**
 * One decision: which method to use. The whole row activates the option and carries radio
 * semantics, so the selected state has both the ring and the radio indicator (never colour alone).
 */
export const RailCards = dc(
    (props: RailCardsProps) => {
        const { t, current } = useLocale();

        return () => (
            <div class="pg-rail-choice" style={{ display: "flex", flexDirection: "column", gap: "10px", width: "100%", minWidth: 0 }}>
                <ThemedText type="defaultSemiBold" style={{ color: "var(--pg-ink-primary)" }}>
                    {t("Choose Payment Method")}
                </ThemedText>
                <div role="radiogroup" aria-label={t("Choose Payment Method")} style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                    {(props.rails ?? []).map((rail) => {
                        const selected = rail.code === props.selectedCode;
                        const title =
                            current.value === "ar" ? rail.displayNameAr || rail.displayNameEn : rail.displayNameEn || rail.displayNameAr;
                        return (
                            <button
                                key={rail.code}
                                type="button"
                                role="radio"
                                aria-checked={selected ? "true" : "false"}
                                class={["pg-rail-choice__row", selected ? "pg-rail-choice__row--selected" : ""].filter(Boolean).join(" ")}
                                onClick={() => props.onSelect(rail)}
                            >
                                <span class="pg-rail-choice__icon" aria-hidden="true">
                                    <PgIcon icon={collectionModeIcon(rail.collectionMode)} size={22} />
                                </span>
                                <span class="pg-rail-choice__body">
                                    <span class="pg-rail-choice__name">{title}</span>
                                    <span class="pg-rail-choice__meta">{t(collectionModeLabel(rail.collectionMode))}</span>
                                    {(() => {
                                        const provider = paySummaryProviderInput(rail as unknown as Parameters<typeof paySummaryProviderInput>[0]);
                                        return provider ? (
                                            <PgProviderBadge provider={provider} showEnvironment={true} showPlane={true} size="sm" />
                                        ) : null;
                                    })()}
                                </span>
                                <span class="pg-rail-choice__radio" aria-hidden="true" />
                            </button>
                        );
                    })}
                </div>
            </div>
        );
    },
    {
        props: ["rails", "selectedCode", "onSelect"],
    },
);

export default RailCards;
