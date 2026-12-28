import {
    DescriptionList,
    MonoRef,
    PageHeader,
    PgAlert,
    PgButton,
    PgExpansionPanel,
    PgExpansionPanels,
    PgPage,
    PgStack,
    StateView,
    StatusBadge,
    SurfaceCard,
    formatHumanStatus,
} from "@pg/ui";
import { useRoute, useRouter } from "vue-router";
import { computed, ref, watch, type VNodeChild } from "vue";
import { defineComponent } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { goBack, relatedRouteName } from "@/utils/navigation";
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

const FAILURE_RESULTS = new Set(["REJECTED", "UNMATCHED", "RETRY_PENDING", "FAILED", "ERROR"]);
const SUCCESS_RESULTS = new Set(["PAID", "AUTHORIZED", "CAPTURED", "SETTLED", "PROCESSED", "APPLIED", "OK"]);

/** Inbound provider webhook diagnostics: operational summary separated from redacted technical payloads. */
export default defineComponent({
    name: "InboundWebhookDetail",
    rerender: true,
    setup() {
        const route = useRoute();
        const router = useRouter();
        const eventId = computed(() => String(route.params.id ?? ""));
        const { t } = useLocale();
        const detail = ref<InboundEventDetail | null>(null);
        const loading = ref(false);
        const refreshing = ref(false);
        const error = ref<string | null>(null);
        let seq = 0;

        const load = async (id: string, silent = false) => {
            const current = ++seq;
            if (!silent) loading.value = true;
            else refreshing.value = true;
            error.value = null;
            if (!silent) detail.value = null;
            try {
                const response = await api.get(urlsMap.inboundEventDetail(id));
                if (current !== seq) return;
                detail.value = (response.data?.data ?? response.data) as InboundEventDetail;
            } catch (cause) {
                if (current !== seq) return;
                error.value = extractApiErrorMessage(cause);
                if (!silent) detail.value = null;
            } finally {
                if (current === seq) {
                    loading.value = false;
                    refreshing.value = false;
                }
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

        const failureReason = computed(() => {
            const event = detail.value;
            if (!event) return "";
            if (event.verificationError) return event.verificationError;
            if (event.processingResult && FAILURE_RESULTS.has(event.processingResult.toUpperCase())) {
                return formatHumanStatus(event.processingResult);
            }
            if (event.processedAt && !event.attemptId) return t("No matching payment attempt was found");
            return "";
        });

        const processingState = computed<{ label: string; toneOverride: "success" | "warning" | "danger" | "info" | "neutral" }>(() => {
            const event = detail.value;
            if (!event) return { label: "", toneOverride: "neutral" };
            if (!event.verified) return { label: t("Signature not verified"), toneOverride: "danger" };
            if (!event.processedAt) return { label: t("Awaiting processing"), toneOverride: "warning" };
            const result = String(event.processingResult ?? "").toUpperCase();
            if (result === "DUPLICATE") return { label: t("Duplicate delivery"), toneOverride: "info" };
            if (FAILURE_RESULTS.has(result)) {
                return { label: t(formatHumanStatus(event.processingResult)), toneOverride: "danger" };
            }
            if (SUCCESS_RESULTS.has(result)) {
                return {
                    label: `${t("Processed")} · ${t(formatHumanStatus(event.processingResult))}`,
                    toneOverride: "success",
                };
            }
            return {
                label: event.processingResult ? `${t("Processed")} · ${t(formatHumanStatus(event.processingResult))}` : t("Processed"),
                toneOverride: "success",
            };
        });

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

        const goAttempt = () => {
            const id = detail.value?.attemptId;
            if (id) void router.push({ name: relatedRouteName(route, "PaymentAttemptDetail"), params: { id } });
        };

        const body = (): VNodeChild => {
            if (loading.value && !detail.value) return <StateView loading minHeight="200px" />;
            if (error.value && !detail.value) {
                return <StateView error={error.value} minHeight="200px" onRetry={() => eventId.value && void load(eventId.value)} />;
            }
            const event = detail.value;
            if (!event) return null;
            const shownResult = event.processingResult ? formatHumanStatus(event.processingResult) : "—";
            return (
                <PgStack gap="lg">
                    {failureReason.value && (
                        <PgAlert tone={event.verified ? "warning" : "danger"} density="comfortable">
                            {failureReason.value}
                        </PgAlert>
                    )}
                    <div
                        style={{
                            display: "grid",
                            gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                            gap: "var(--pg-space-section)",
                            alignItems: "start",
                        }}
                    >
                        <SurfaceCard title={t("Operational summary")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Processing status"),
                                        value: (
                                            <StatusBadge
                                                status={processingState.value.label}
                                                label={processingState.value.label}
                                                toneOverride={processingState.value.toneOverride}
                                            />
                                        ),
                                    },
                                    {
                                        label: t("Signature verification"),
                                        value: (
                                            <StatusBadge
                                                status={event.verified ? "VERIFIED" : "UNVERIFIED"}
                                                label={event.verified ? t("Signature verified") : t("Signature not verified")}
                                                toneOverride={event.verified ? "success" : "danger"}
                                            />
                                        ),
                                    },
                                    {
                                        label: t("Provider"),
                                        value: `${event.gateway.name} · ${event.gateway.code}`,
                                    },
                                    {
                                        label: t("Environment"),
                                        value: (
                                            <StatusBadge
                                                status={event.env}
                                                label={event.env}
                                                toneOverride={event.env === "LIVE" ? "warning" : "info"}
                                                showDot={false}
                                            />
                                        ),
                                    },
                                    {
                                        label: t("Matched payment attempt"),
                                        value: event.attemptId ? (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton size="small" variant="text" onClick={goAttempt}>
                                                    {t("Open payment attempt")}
                                                </PgButton>
                                                <MonoRef value={event.attemptId} truncate={18} />
                                            </span>
                                        ) : (
                                            <span style={{ color: "var(--pg-ink-muted)" }}>{t("Unmatched")}</span>
                                        ),
                                    },
                                    { label: t("Received"), value: formatDateTime(event.receivedAt) },
                                    {
                                        label: t("Processed"),
                                        value: event.processedAt ? formatDateTime(event.processedAt) : t("Not processed yet"),
                                    },
                                    { label: t("Processing result"), value: shownResult },
                                    {
                                        label: t("Failure reason"),
                                        value: failureReason.value ? (
                                            <span style={{ color: "var(--pg-status-danger-text)" }}>{failureReason.value}</span>
                                        ) : (
                                            t("None")
                                        ),
                                    },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Event identity and deduplication")}>
                            <DescriptionList
                                items={[
                                    { label: t("Event ID"), value: <MonoRef value={event.id} truncate={24} /> },
                                    { label: t("Channel"), value: <MonoRef value={event.channelId} truncate={24} /> },
                                    { label: t("Deduplication key"), value: <MonoRef value={event.dedupeKey} truncate={24} /> },
                                    { label: t("Source IP"), value: <span class="pg-mono" dir="ltr">{event.sourceIp}</span> },
                                    {
                                        label: t("Body size"),
                                        value: event.bodySize !== undefined ? `${event.bodySize} ${t("bytes")}` : "—",
                                    },
                                    {
                                        label: t("Body SHA-256"),
                                        value: event.bodySha256 ? <MonoRef value={event.bodySha256} truncate={24} /> : "—",
                                    },
                                ]}
                            />
                        </SurfaceCard>
                    </div>

                    <SurfaceCard
                        title={t("Technical diagnostics")}
                        subtitle={t("Headers and body are redacted before they leave the server. Expand a section to inspect the recorded fields.")}
                    >
                        <PgExpansionPanels multiple>
                            <PgExpansionPanel
                                value="headers"
                                title={`${t("Headers")} (${headerRows.value.rows.length})`}
                            >
                                <PayloadRows
                                    rows={headerRows.value.rows}
                                    truncated={headerRows.value.truncated}
                                    emptyLabel={t("No headers recorded")}
                                />
                            </PgExpansionPanel>
                            <PgExpansionPanel
                                value="body"
                                title={`${t("Body preview")}${event.bodySize !== undefined ? ` · ${event.bodySize} ${t("bytes")}` : ""}`}
                            >
                                <PayloadRows
                                    rows={bodyProps.value.rows}
                                    truncated={bodyProps.value.truncated}
                                    text={bodyProps.value.text}
                                    emptyLabel={t("Empty body")}
                                />
                            </PgExpansionPanel>
                        </PgExpansionPanels>
                    </SurfaceCard>
                </PgStack>
            );
        };

        return (): VNodeChild => {
            const current = detail.value;
            return (
                <PgPage>
                    <PgStack gap="lg">
                        <PageHeader
                            title={t("Inbound webhook")}
                            subtitle={current ? `${current.gateway.name} · ${formatDateTime(current.receivedAt)}` : ""}
                            badge={current ? (current.verified ? t("Verified") : t("Unverified")) : undefined}
                            badgeTone={current ? (current.verified ? "success" : "danger") : "neutral"}
                            breadcrumbs={[
                                { label: t("Inbound webhooks"), to: { name: relatedRouteName(route, "InboundWebhooks") } },
                                { label: current ? current.id.slice(0, 8) + "…" : t("Inbound webhook") },
                            ]}
                            v-slots={{
                                meta: () =>
                                    current ? (
                                        <>
                                            <MonoRef value={current.id} truncate={26} />
                                            <StatusBadge
                                                status={current.env}
                                                label={current.env}
                                                toneOverride={current.env === "LIVE" ? "warning" : "info"}
                                                showDot={false}
                                            />
                                            <span>{current.gateway.code}</span>
                                        </>
                                    ) : null,
                            }}
                        >
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-arrow-left"
                                onClick={() => goBack(router, { name: relatedRouteName(route, "InboundWebhooks") })}
                            >
                                {t("Inbound webhooks")}
                            </PgButton>
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-refresh"
                                loading={refreshing.value}
                                disabled={!current}
                                onClick={() => eventId.value && void load(eventId.value, true)}
                            >
                                {t("Refresh")}
                            </PgButton>
                            {current && (
                                <PgButton variant="tonal" prependIcon="mdi-content-copy" onClick={() => void copyDiagnostics()}>
                                    {t("Copy diagnostics")}
                                </PgButton>
                            )}
                            {current?.attemptId && (
                                <PgButton variant="primary" prependIcon="mdi-credit-card-outline" onClick={goAttempt}>
                                    {t("Open payment attempt")}
                                </PgButton>
                            )}
                        </PageHeader>
                        {body()}
                    </PgStack>
                </PgPage>
            );
        };
    },
});
