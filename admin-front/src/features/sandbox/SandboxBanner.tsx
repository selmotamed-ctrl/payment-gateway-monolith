import { dc } from "@/utils/dc";
import { useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import { PgExecutionPlaneBanner } from "@pg/ui";

const DEFAULT_SUBTITLE =
    "This section controls pg-core-sandbox (payment_gateway_sandbox). It never reads or writes Live data.";

export const SandboxBanner = dc(
    (props: { subtitle?: string }) => {
        const { t } = useLocale();
        const router = useRouter();
        return () => (
            <PgExecutionPlaneBanner
                plane="SANDBOX"
                subtitle={t(props.subtitle || DEFAULT_SUBTITLE)}
                exitLabel={t("Exit sandbox")}
                onExit={() => void router.push({ path: "/dashboard", query: { live: "1" } })}
            />
        );
    },
    {
        props: { subtitle: { type: String, default: "" } },
    },
);
