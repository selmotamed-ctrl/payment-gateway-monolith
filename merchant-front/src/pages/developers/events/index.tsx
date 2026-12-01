import { dc } from "@/utils/dc";
import { computed, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {
    FormField,
    MetaPill,
    MonoRef,
    PageHeader,
    PgAutocomplete,
    PgButton,
    PgPage as ScreenContainer,
    PgStack,
    SegmentedTabs,
    StateView,
    SurfaceCard,
    ThemedText,
    ThemedView,
} from "@pg/ui";
import type { TableHeader } from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";

type MerchantEventRow = {
    id: string;
    applicationId: string | null;
    eventType: string;
    schemaVersion: string;
    payload: Record<string, unknown>;
    createdAt: string;
};

type SchemaCatalogueEntry = {
    type: string;
    schemaVersion: string;
    required?: string[];
    properties?: Record<string, unknown>;
};

const DeveloperEventsPage = dc(() => {
    const { t } = useLocale();
    const tab = ref<"events" | "schemas" | "openapi">("events");

    const loading = ref(true);
    const error = ref<string | null>(null);
    const events = ref<MerchantEventRow[]>([]);
    const nextCursor = ref<string | null>(null);
    const hasMore = ref(false);
    const loadingMore = ref(false);
    const eventTypeFilter = ref<string | null>(null);

    const schemas = ref<SchemaCatalogueEntry[]>([]);
    const openapiDoc = ref<Record<string, unknown> | null>(null);

    const loadInitial = async () => {
        loading.value = true;
        error.value = null;
        try {
            const [eventsResp, schemaResp, openapiResp] = await Promise.all([
                api.get(urlsMap.merchantEvents, {
                    params: {
                        limit: 50,
                        ...(eventTypeFilter.value ? { eventType: eventTypeFilter.value } : {}),
                    },
                }),
                api.get(urlsMap.externalEventsSchema),
                api.get(urlsMap.externalOpenApi),
            ]);
            const ePayload = eventsResp.data?.data ?? eventsResp.data ?? {};
            const sPayload = schemaResp.data?.data ?? schemaResp.data ?? {};
            const oPayload = openapiResp.data?.data ?? openapiResp.data ?? {};
            events.value = ePayload.events ?? [];
            nextCursor.value = ePayload.nextCursor ?? null;
            hasMore.value = !!ePayload.hasMore;
            schemas.value = sPayload.events ?? [];
            openapiDoc.value = oPayload;
        } catch (e) {
            error.value = extractApiErrorMessage(e);
        } finally {
            loading.value = false;
        }
    };

    void loadInitial();

    const loadMore = async () => {
        if (!nextCursor.value || loadingMore.value) return;
        loadingMore.value = true;
        try {
            const resp = await api.get(urlsMap.merchantEvents, {
                params: {
                    limit: 50,
                    cursor: nextCursor.value,
                    ...(eventTypeFilter.value ? { eventType: eventTypeFilter.value } : {}),
                },
            });
            const payload = resp.data?.data ?? resp.data ?? {};
            events.value = [...events.value, ...(payload.events ?? [])];
            nextCursor.value = payload.nextCursor ?? null;
            hasMore.value = !!payload.hasMore;
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            loadingMore.value = false;
        }
    };

    const downloadOpenApi = () => {
        if (!openapiDoc.value) return;
        const blob = new Blob([JSON.stringify(openapiDoc.value, null, 2)], { type: "application/json" });
        const url = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = url;
        a.download = "payment-gateway-openapi-3.1.json";
        document.body.appendChild(a);
        a.click();
        a.remove();
        URL.revokeObjectURL(url);
    };

    const eventHeaders = computed<TableHeader<MerchantEventRow>[]>(() => [
        { key: "id", label: "Event ID", Value: ({ row }) => <MonoRef value={row.id} truncate={16} /> },
        {
            key: "eventType",
            label: "Event Type",
            Value: ({ row }) => <MetaPill size="x-small" color="info">{row.eventType}</MetaPill>,
        },
        { key: "schemaVersion", label: "Version", value: (row) => row.schemaVersion },
        {
            key: "payload",
            label: "Payload",
            value: (row) => JSON.stringify(row.payload),
            Value: ({ row }) => (
                <ThemedText style={{ fontSize: "12px", fontFamily: "monospace", direction: "ltr" }}>
                    {JSON.stringify(row.payload)}
                </ThemedText>
            ),
        },
        { key: "createdAt", label: "Created", value: (row) => row.createdAt },
    ]);

    const schemaHeaders = computed<TableHeader<SchemaCatalogueEntry>[]>(() => [
        { key: "type", label: "Event Type", Value: ({ row }) => <MonoRef value={row.type} /> },
        { key: "schemaVersion", label: "Version", value: (row) => row.schemaVersion },
        {
            key: "required",
            label: "Required Fields",
            value: (row) => (row.required ?? []).join(", "),
        },
        {
            key: "properties",
            label: "Properties",
            value: (row) => Object.keys(row.properties ?? {}).join(", "),
        },
    ]);

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader
                    title={t("Events & OpenAPI")}
                    subtitle={t("Replay merchant events, inspect published event schemas, and download the OpenAPI 3.1 contract.")}
                >
                    <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                        <PgButton variant="tonal" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void loadInitial()}>
                            {t("Refresh")}
                        </PgButton>
                        {openapiDoc.value && (
                            <PgButton color="primary" prependIcon="mdi-download" onClick={downloadOpenApi}>
                                {t("Download OpenAPI 3.1")}
                            </PgButton>
                        )}
                    </ThemedView>
                </PageHeader>

                <SegmentedTabs
                    modelValue={tab.value}
                    onUpdate:modelValue={(v: string) =>
                        (tab.value = v === "schemas" ? "schemas" : v === "openapi" ? "openapi" : "events")
                    }
                    tabs={[
                        { value: "events", label: t("Event Replay") },
                        { value: "schemas", label: t("Event Schemas") },
                        { value: "openapi", label: t("OpenAPI Contract") },
                    ]}
                    ariaLabel={t("Developer event views")}
                />

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void loadInitial()} />
                ) : tab.value === "schemas" ? (
                    <DataTable
                        title={t("Published Event Schemas")}
                        data={schemas.value}
                        headers={schemaHeaders.value}
                        loading={loading.value}
                        showNumber={true}
                        xlsx={false}
                        noElevation={true}
                    />
                ) : tab.value === "openapi" ? (
                    <SurfaceCard title={t("OpenAPI 3.1 Contract")}>
                        <pre style={{ margin: 0, overflowX: "auto", fontSize: "12px", direction: "ltr" }}>
                            {JSON.stringify(openapiDoc.value ?? {}, null, 2)}
                        </pre>
                    </SurfaceCard>
                ) : (
                    <PgStack gap="md">
                        <SurfaceCard title={t("Filter events")}>
                            <ThemedView style={{ flexDirection: "row", gap: "12px", alignItems: "flex-end", flexWrap: "wrap" }}>
                                <FormField label={t("Event Type")}>
                                    <PgAutocomplete
                                        modelValue={eventTypeFilter.value}
                                        onUpdate:modelValue={(v: string | null) => {
                                            eventTypeFilter.value = v || null;
                                            void loadInitial();
                                        }}
                                        items={[
                                            { title: t("All"), value: null },
                                            ...schemas.value.map((s) => ({ title: s.type, value: s.type })),
                                        ]}
                                        density="compact"
                                        hideDetails
                                    />
                                </FormField>
                            </ThemedView>
                        </SurfaceCard>
                        <DataTable
                            title={t("Merchant Events")}
                            data={events.value}
                            headers={eventHeaders.value}
                            loading={loading.value}
                            showNumber={true}
                            xlsx={false}
                            noElevation={true}
                        />
                        {hasMore.value && (
                            <PgButton variant="tonal" loading={loadingMore.value} onClick={() => void loadMore()}>
                                {t("Load older events")}
                            </PgButton>
                        )}
                    </PgStack>
                )}
            </PgStack>
        </ScreenContainer>
    );
});

export default DeveloperEventsPage;
