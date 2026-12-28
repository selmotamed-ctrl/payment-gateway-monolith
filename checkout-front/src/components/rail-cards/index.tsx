import { formatAmount } from "@/utils/money";
import { dc } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import { computed, ref } from "vue";
import { toAsciiDigits } from "@/utils/arabic";
import { PgIcon, PgProviderBadge, PgSearchInput } from "@pg/ui";
import { ThemedText } from "@pg/ui";
import type { RailDescriptor } from "@/components/renderers/types";
import { railProviderInput } from "@/utils/sandboxCapability";

export type RailCardsProps = {
    rails: RailDescriptor[];
    selectedCode: string | null;
    onSelect: (rail: RailDescriptor) => void;
    showProviderBadges?: boolean;
};

const collectionModeIcon = (mode: string): string => {
    switch (mode) {
        case "OTP":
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
        case "OTP":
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

        const query = ref("");
        const normalize = (value: string) =>
            toAsciiDigits(value.normalize("NFKD"))
                .toLowerCase()
                .replace(/[\p{M}ـ]/gu, "")
                .replace(/[^\p{L}\p{N}]/gu, "");
        const results = computed(() => {
            const term = normalize(query.value);
            if (!term || props.selectedCode) return props.rails;
            return props.rails.filter((rail) =>
                [rail.displayNameAr, rail.displayNameEn, rail.code, t(collectionModeLabel(rail.collectionMode))].some(
                    (name) => name && normalize(name).includes(term),
                ),
            );
        });

        const navigate = (event: KeyboardEvent, index: number) => {
            if (props.selectedCode || !["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(event.key)) return;
            event.preventDefault();
            const forward = event.key === "ArrowDown" || event.key === (current.value === "ar" ? "ArrowLeft" : "ArrowRight");
            const next = (index + (forward ? 1 : -1) + results.value.length) % results.value.length;
            const group = (event.currentTarget as HTMLElement).parentElement!;
            group.querySelectorAll<HTMLElement>('[role="radio"]')[next]?.focus();
        };
        return () => (
            <div class="pg-rail-choice" style={{ display: "flex", flexDirection: "column", gap: "10px", width: "100%", minWidth: 0 }}>
                <ThemedText type="defaultSemiBold" style={{ color: "var(--pg-ink-primary)" }}>
                    {t(props.selectedCode ? "Payment details" : "Choose Payment Method")}
                </ThemedText>
                {!props.selectedCode && (
                    <PgSearchInput
                        placeholder={t("Search payment methods")}
                        ariaLabel={t("Search payment methods")}
                        modelValue={query.value}
                        onUpdate:modelValue={(value: string) => (query.value = value)}
                        hideDetails
                    />
                )}
                {!results.value.length && (
                    <p class="payer-empty" role="status">
                        {t("No matching methods. Try another name.")}
                    </p>
                )}
                <div
                    role="radiogroup"
                    aria-label={t(props.selectedCode ? "Payment details" : "Choose Payment Method")}
                    style={{ display: "flex", flexDirection: "column", gap: "8px" }}
                >
                    {results.value.map((rail, index) => {
                        const selected = rail.code === props.selectedCode;
                        const title = current.value === "ar" ? rail.displayNameAr || rail.displayNameEn : rail.displayNameEn || rail.displayNameAr;
                        return (
                            <button
                                key={rail.code}
                                type="button"
                                tabindex={index === 0 ? 0 : -1}
                                onKeydown={(event: KeyboardEvent) => navigate(event, index)}
                                role="radio"
                                aria-checked={selected ? "true" : "false"}
                                class={["pg-rail-choice__row", selected ? "pg-rail-choice__row--selected" : ""].filter(Boolean).join(" ")}
                                onClick={() => {
                                    query.value = "";
                                    props.onSelect(rail);
                                }}
                            >
                                <span class="pg-rail-choice__icon" data-mode={rail.collectionMode} aria-hidden="true">
                                    <PgIcon icon={collectionModeIcon(rail.collectionMode)} size={22} />
                                </span>
                                <span class="pg-rail-choice__body">
                                    <span class="pg-rail-choice__name">{title}</span>
                                    <span class="pg-rail-choice__meta">{t(collectionModeLabel(rail.collectionMode))}</span>
                                    {rail.fee?.totalCharged && rail.currency && !selected && props.rails.length > 1 && (
                                        <bdi dir="ltr">{formatAmount(rail.fee.totalCharged, rail.currency)}</bdi>
                                    )}
                                    {props.showProviderBadges &&
                                        (() => {
                                            const provider = railProviderInput(rail as unknown as Parameters<typeof railProviderInput>[0], null);
                                            return provider ? (
                                                <PgProviderBadge
                                                    provider={provider}
                                                    variant="subtle"
                                                    showEnvironment={false}
                                                    showPlane={false}
                                                    size="sm"
                                                />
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
        props: ["rails", "selectedCode", "onSelect", "showProviderBadges"],
    },
);

export default RailCards;
