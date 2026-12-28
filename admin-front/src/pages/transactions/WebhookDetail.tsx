import { DescriptionList, MonoRef, PageHeader, PgAlert, PgButton, PgPage, PgStack, StateView, StatusBadge, SurfaceCard } from "@pg/ui";
import { useRoute, useRouter } from "vue-router";
import { computed, ref, watch, type VNodeChild } from "vue";
import { defineComponent } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { formatDateTime } from "@/components/ledger/format";
import { flattenPayload } from "./payloadRows";
import { PayloadRows, payloadPropsOfText } from "./components/PayloadRows";

export interface InboundEventDetail {
    id: string;
    receivedAt: string;
    gatewayId: string;
    gateway: { id: string; code: string; name: string };
    channelId: string;
    env: string;
    sourceIp: string;
    verified: boolean;
    verificationError: string | null;
    attemptId: string | null;
    processedAt: string | null;
    processingResult: string | null;
    dedupeKey: string;
    redactedHeaders?: unknown;
    bodyPreview?: string;
    bodySize?: number;
    bodySha256?: string;
}

/** Inbound provider webhook inspector: verification verdict, redacted headers, body preview as fields. */
export default defineComponent({
    name: "InboundWebhookDetail",
    rerender: true,
    setup() {
        const route = useRoute();
        const router = useRouter();
        const eventId = computed(() => String(route.params.id));
        const { t } = useLocale();
        const detail = ref<InboundEventDetail | null>(null);
        const loading = ref(false);
        const error = ref<string | null>(null);
        let seq = 0;

        const load = async (id: string) => {
            const current = ++seq;
            loading.value = true;
            error.value = null;
            detail.value = null;
            try {
                const response = await api.get(urlsMap.inboundEventDetail(id));
                if (current !== seq) return;
                detail.value = (response.data?.data ?? response.data) as InboundEventDetail;
            } catch (cause) {
                if (current !== seq) return;
                error.value = extractApiErrorMessage(cause);
            } finally {
                if (current === seq) loading.value = false;
            }
        };

        watch(
            () => eventId.value,
            (id) => {
                if (id) void load(id);
                else {
                    seq += 1;
                    detail.value = null;
                    error.value = null;
                    loading.value = false;
                }
            },
            { immediate: true },
        );

        const headerRows = computed(() => flattenPayload(detail.value?.redactedHeaders ?? {}));
        const bodyProps = computed(() => payloadPropsOfText(detail.value?.bodyPreview));

        const copyDiagnostics = async () => {
            const event = detail.value;
            if (!event) return;
            const diagnostics = {
                eventId: event.id,
                receivedAt: event.receivedAt,
                gateway: `${event.gateway.code} · ${event.gateway.name}`,
                channelId: event.channelId,
                env: event.env,
                sourceIp: event.sourceIp,
                verified: event.verified,
                verificationError: event.verificationError,
                matchedAttemptId: event.attemptId,
                processedAt: event.processedAt,
                processingResult: event.processingResult,
                dedupeKey: event.dedupeKey,
                bodySize: event.bodySize,
                bodySha256: event.bodySha256,
            };
            try {
                await navigator.clipboard.writeText(JSON.stringify(diagnostics, null, 2));
                showSnackBar({ type: "success", message: t("Inbound webhook diagnostics copied") });
            } catch {
                showSnackBar({ type: "error", message: t("Could not copy to the clipboard") });
            }
        };

        const body = (): VNodeChild => {
            if (loading.value) return <StateView loading minHeight="200px" />;
            if (error.value) return <StateView error={error.value} minHeight="200px" onRetry={() => eventId.value && void load(eventId.value)} />;
            const event = detail.value;
            if (!event) return null;
            return (
                <div style={{ display: "flex", flexDirection: "column", gap: "18px" }}>
                    <div style={{ display: "flex", gap: "8px", flexWrap: "wrap", alignItems: "center" }}>
                        <StatusBadge
                            status={event.verified ? "VERIFIED" : "UNVERIFIED"}
                            label={event.verified ? t("Signature verified") : t("Signature not verified")}
                            toneOverride={event.verified ? "success" : "danger"}
                        />
                        <StatusBadge
                            status={event.attemptId ? "MATCHED" : "UNMATCHED"}
                            label={event.attemptId ? t("Matched to attempt") : t("Unmatched")}
                            toneOverride={event.attemptId ? "success" : "warning"}
                        />
                        <StatusBadge status={event.env} label={event.env} toneOverride={event.env === "LIVE" ? "warning" : "info"} showDot={false} />
                    </div>
                    {event.verificationError && (
                        <PgAlert tone="danger" density="compact">
                            {event.verificationError}
                        </PgAlert>
                    )}
                    <DescriptionList
                        items={[
                            { label: t("Event ID"), value: <MonoRef value={event.id} truncate={22} /> },
                            { label: t("Received at"), value: formatDateTime(event.receivedAt) },
                            { label: t("Gateway"), value: `${event.gateway.code} · ${event.gateway.name}` },
                            { label: t("Channel"), value: <MonoRef value={event.channelId} truncate={22} /> },
                            { label: t("Source IP"), value: event.sourceIp, mono: true },
                            { label: t("Attempt"), value: event.attemptId ? <MonoRef value={event.attemptId} truncate={22} /> : "—" },
                            { label: t("Processed at"), value: formatDateTime(event.processedAt) },
                            { label: t("Processing result"), value: event.processingResult || "—" },
                            { label: t("Deduplication key"), value: <MonoRef value={event.dedupeKey} truncate={22} /> },
                        ]}
                    />
                    <SurfaceCard title={t("Headers")} subtitle={t("Secrets are redacted before they leave the server")}>
                        <PayloadRows rows={headerRows.value.rows} truncated={headerRows.value.truncated} emptyLabel={t("No headers recorded")} />
                    </SurfaceCard>
                    <SurfaceCard
                        title={t("Body preview")}
                        subtitle={
                            event.bodySize !== undefined
                                ? `${event.bodySize} ${t("bytes")} · SHA-256 ${String(event.bodySha256 ?? "").slice(0, 16)}…`
                                : undefined
                        }
                    >
                        <PayloadRows
                            rows={bodyProps.value.rows}
                            truncated={bodyProps.value.truncated}
                            text={bodyProps.value.text}
                            emptyLabel={t("Empty body")}
                        />
                    </SurfaceCard>
                </div>
            );
        };

        return (): VNodeChild => (
            <PgPage>
                <PgStack gap="lg">
                    <PageHeader title={t("Inbound webhook")} subtitle={detail.value ? formatDateTime(detail.value.receivedAt) : ""}>
                        <PgButton variant="text" onClick={() => void router.push({ name: "InboundWebhooks" })}>
                            {t("Inbound webhooks")}
                        </PgButton>
                        {detail.value?.attemptId && (
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-credit-card-outline"
                                onClick={() => void router.push({ name: "PaymentAttemptDetail", params: { id: detail.value!.attemptId! } })}
                            >
                                {t("Open attempt")}
                            </PgButton>
                        )}
                        {detail.value && (
                            <PgButton variant="tonal" prependIcon="mdi-content-copy" onClick={() => void copyDiagnostics()}>
                                {t("Copy diagnostics")}
                            </PgButton>
                        )}
                    </PageHeader>
                    {body()}
                </PgStack>
            </PgPage>
        );
    },
});
