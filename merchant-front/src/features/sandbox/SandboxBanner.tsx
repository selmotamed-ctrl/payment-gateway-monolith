import { dc } from "@/utils/dc";
import { useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import { PgExecutionPlaneBanner } from "@pg/ui";

const DEFAULT_SUBTITLE =
    "This page reads and writes payment_gateway_sandbox only. No real money, no Live wallets, no Live reports.";

/** The high-visibility Sandbox frame shown on every `/sandbox/*` page. */
export const SandboxBanner = dc(
    (props: { subtitle?: string }) => {
        const { t } = useLocale();
        const router = useRouter();
        return () => (
            <PgExecutionPlaneBanner
                plane="SANDBOX"
                subtitle={t(props.subtitle || DEFAULT_SUBTITLE)}
                exitLabel={t("Exit sandbox")}
                onExit={() => void router.push({ path: "/portal/dashboard", query: { live: "1" } })}
            />
        );
    },
    {
        props: { subtitle: { type: String, default: "" } },
    },
);
