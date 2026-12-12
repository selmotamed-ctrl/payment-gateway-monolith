import { dc } from "@/utils/dc";
import { ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { useRouter } from "vue-router";
import {PgAutocomplete, PgButton, PgTextField, PgStack} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {StateView} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import {TableRowActions} from "@pg/ui";
import type { TableHeader } from "@pg/ui";
import {SectionFields} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";

import {FormModal} from "@pg/ui";
import {FormField} from "@pg/ui";
import {SurfaceCard} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {MonoRef} from "@pg/ui";

/**
 * `GET /v1/merchant/pos/terminals` returns `screens[]` with `screenCode` (not `code`), the realtime
 * room id and `lastActiveAt`; `label`/`mode` are not stored, so they are not modelled.
 */
type TerminalScreen = {
    id: string;
    screenCode: string;
    realtimeRoomId?: string | null;
    lastActiveAt?: string | null;
    createdAt?: string | null;
};

type Terminal = {
    id: string;
    applicationId?: string;
    name: string;
    location: string;
    status: string;
    createdAt?: string | null;
    screens: TerminalScreen[];
};

const PosTerminalsPage = dc(() => {
    const { t } = useLocale();
    const router = useRouter();
    const rows = ref<Terminal[]>([]);
    const applications = ref<Array<{ id: string; name: string }>>([]);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const search = ref<string | null>(null);

    const terminalOpen = ref(false);
    const screenOpen = ref(false);
    const activeTerminal = ref<Terminal | null>(null);
    const terminalForm = ref({ applicationId: "", name: "", location: "" });
    const actionLoading = ref(false);
    const formError = ref("");
    // The create-screen response carries the one-time pairing secret; it is shown once and never
    // returned by the list endpoint.
    const createdScreen = ref<{ screenCode: string; authToken: string | null } | null>(null);

    const applicationName = (applicationId?: string) =>
        applications.value.find((application) => application.id === applicationId)?.name ?? "—";

    const load = async () => {
        loading.value = true;
        error.value = null;
        try {
            const [response, appsResponse] = await Promise.all([
                api.get(urlsMap.posTerminals, {
                    params: { search: search.value || undefined },
                }),
                api.get(urlsMap.applicationsList).catch(() => null),
            ]);
            const payload = response.data?.data ?? response.data ?? {};
            rows.value = payload.terminals ?? payload.rows ?? payload.items ?? [];
            const appsPayload = appsResponse?.data?.data ?? appsResponse?.data ?? {};
            const appsList = appsPayload.applications ?? appsPayload.rows ?? appsPayload.items ?? [];
            applications.value = appsList.map((a: any) => ({ id: a.id, name: a.name }));
        } catch (e) {
            error.value = extractApiErrorMessage(e);
            rows.value = [];
        } finally {
            loading.value = false;
        }
    };

    void load();

    const createTerminal = async () => {
        formError.value = "";
        if (!terminalForm.value.applicationId) {
            formError.value = t("Select the application this terminal settles to.");
            return;
        }
        if (terminalForm.value.name.trim().length < 2) {
            formError.value = t("Enter a terminal name of at least two characters.");
            return;
        }
        actionLoading.value = true;
        try {
            await api.post(urlsMap.posTerminals, {
                applicationId: terminalForm.value.applicationId,
                name: terminalForm.value.name.trim(),
                ...(terminalForm.value.location.trim()
                    ? { location: terminalForm.value.location.trim() }
                    : {}),
            });
            terminalOpen.value = false;
            showSnackBar({ type: "success", message: t("Created") });
            await load();
        } catch (e) {
            const message = extractApiErrorMessage(e);
            formError.value = message;
            showSnackBar({ type: "error", message });
        } finally {
            actionLoading.value = false;
        }
    };

    const createScreen = async () => {
        if (!activeTerminal.value) {
            return;
        }
        formError.value = "";
        actionLoading.value = true;
        try {
            // The edge screen schema still requires a `label`; core does not store it, so a
            // generated, descriptive default is sent instead of pretending the field is editable.
            const label = `${activeTerminal.value.name} screen`.slice(0, 120);
            const response = await api.post(urlsMap.posScreens(activeTerminal.value.id), { label });
            const payload = response.data?.data ?? response.data ?? {};
            createdScreen.value = {
                screenCode: String(payload.screenCode ?? ""),
                authToken: payload.authToken ? String(payload.authToken) : null,
            };
            screenOpen.value = false;
            showSnackBar({ type: "success", message: t("Screen created") });
            await load();
        } catch (e) {
            const message = extractApiErrorMessage(e);
            formError.value = message;
            showSnackBar({ type: "error", message });
        } finally {
            actionLoading.value = false;
        }
    };

    const headers: TableHeader<Terminal>[] = [
        { key: "name", label: "Terminal Name", value: (row) => row.name },
        { key: "location", label: "Location", value: (row) => row.location || "—" },
        {
            key: "applicationId",
            label: "Application",
            value: (row) => applicationName(row.applicationId),
        },
        {
            key: "status",
            label: "Status",
            Value: ({ row }: { row: Terminal }) => (
                <StatusBadge status={row.status} toneOverride={row.status === "ACTIVE" ? "success" : "warning"} />
            ),
        },
        { key: "createdAt", label: "Created At", value: (row) => row.createdAt ?? "—" },
        {
            key: "screens",
            label: "Screens",
            Value: ({ row }: { row: Terminal }) => (
                <ThemedView style={{ flexDirection: "column", gap: "4px" }}>
                    {(row.screens ?? []).map((screen) => (
                        <ThemedView key={screen.id} style={{ flexDirection: "row", gap: "6px", alignItems: "center" }}>
                            <MonoRef value={screen.screenCode} truncate={16} />
                            <StatusBadge
                                status={screen.lastActiveAt ? "ACTIVE" : "INACTIVE"}
                                label={screen.lastActiveAt ? t("Live") : t("Pending")}
                                toneOverride={screen.lastActiveAt ? "success" : "neutral"}
                            />
                            <PgButton
                                size="x-small"
                                variant="text"
                                onClick={() =>
                                    void router.push({ name: "PosScreen", params: { code: screen.screenCode } })
                                }
                            >
                                {t("Open")}
                            </PgButton>
                        </ThemedView>
                    ))}
                    {!(row.screens ?? []).length && (
                        <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>{t("No screens paired")}</span>
                    )}
                </ThemedView>
            ),
        },
        {
            key: "actions",
            label: "Actions Column",
            Value: ({ row }: { row: Terminal }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("Screens"),
                        icon: "mdi-monitor-multiple",
                        onClick: () => {
                            activeTerminal.value = row;
                            formError.value = "";
                            screenOpen.value = true;
                        },
                    }}
                    items={[
                        {
                            key: "fullscreen",
                            label: t("Fullscreen"),
                            icon: "mdi-fullscreen",
                            disabled: !(row.screens ?? []).length,
                            onClick: () =>
                                void router.push({
                                    name: "PosScreen",
                                    params: { code: row.screens?.[0]?.screenCode ?? "" },
                                }),
                        },
                    ]}
                />
            ),
        },
    ];

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("POS Terminals")} subtitle={t("Point-of-sale terminals and payment screens.")}>
                        <PgButton
                            variant="tonal"
                            onClick={() => {
                                terminalForm.value = {
                                    applicationId: applications.value[0]?.id ?? "",
                                    name: "",
                                    location: "",
                                };
                                formError.value = "";
                                terminalOpen.value = true;
                            }}
                        >
                            {t("Create")}
                        </PgButton>
                </PageHeader>

                {createdScreen.value && (
                    <SurfaceCard title={t("Screen created")} bodyGap="8px">
                        <ThemedView style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                            <ThemedView style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
                                <span style={{ fontSize: "12.5px", color: "var(--pg-ink-muted)" }}>
                                    {t("Screen Code")}
                                </span>
                                <MonoRef value={createdScreen.value.screenCode || "—"} truncate={24} />
                            </ThemedView>
                            {createdScreen.value.authToken && (
                                <ThemedView style={{ display: "flex", flexDirection: "column", gap: "4px" }}>
                                    <span style={{ fontSize: "12.5px", color: "var(--pg-ink-muted)" }}>
                                        {t("Pairing token")}
                                    </span>
                                    <MonoRef
                                        value={createdScreen.value.authToken}
                                        truncate={40}
                                        onCopied={() => showSnackBar({ type: "success", message: t("Copied") })}
                                    />
                                    <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                                        {t("Save this pairing token now. It is shown once.")}
                                    </span>
                                </ThemedView>
                            )}
                            <div style={{ display: "flex", justifyContent: "flex-end" }}>
                                <PgButton size="small" variant="text" onClick={() => (createdScreen.value = null)}>
                                    {t("Close")}
                                </PgButton>
                            </div>
                        </ThemedView>
                    </SurfaceCard>
                )}

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : (
                    <DataTable
                        title={t("POS Terminals")}
                        data={rows.value}
                        headers={headers}
                        loading={loading.value}
                        showNumber={true}
                        xlsx={false}
                        noElevation={true}
                        searchValue={search.value}
                        setSearchValue={(value) => (search.value = value)}
                    />
                )}
            </PgStack>

            <FormModal
                modelValue={terminalOpen.value}
                onUpdate:modelValue={(v: any) => (terminalOpen.value = v)}
                title={t("Create Terminal")}
                size="sm"
                loading={actionLoading.value}
                errorMessage={formError.value}
                submitLabel={t("Create")}
                onSubmit={() => void createTerminal()}
            >
                <SectionFields title={t("Terminal")}>
                    <FormField label={t("Application")} required>
                        <PgAutocomplete
                            items={applications.value.map((app) => ({ title: app.name, value: app.id }))}
                            modelValue={terminalForm.value.applicationId}
                            onUpdate:modelValue={(v: string) => (terminalForm.value.applicationId = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Terminal Name")} required>
                        <PgTextField
                            modelValue={terminalForm.value.name}
                            onUpdate:modelValue={(v: string) => (terminalForm.value.name = v)}
                            hideDetails
                        />
                    </FormField>
                    <FormField label={t("Location")}>
                        <PgTextField
                            modelValue={terminalForm.value.location}
                            onUpdate:modelValue={(v: string) => (terminalForm.value.location = v)}
                            hideDetails
                        />
                    </FormField>
                </SectionFields>
            </FormModal>

            <FormModal
                modelValue={screenOpen.value}
                onUpdate:modelValue={(v: any) => (screenOpen.value = v)}
                title={activeTerminal.value?.name ?? t("POS terminal")}
                size="sm"
                loading={actionLoading.value}
                errorMessage={formError.value}
                submitLabel={t("Pair screen")}
                onSubmit={() => void createScreen()}
            >
                <SectionFields title={t("Pair screen")}>
                    <ThemedView style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                        <span style={{ fontSize: "13px", color: "var(--pg-ink-soft)" }}>
                            {t("Pair a cashier screen to this terminal. The pairing token is shown once after it is created.")}
                        </span>
                        <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                            {t("Screen names and roles are not stored by the backend; each screen is identified by its screen code.")}
                        </span>
                    </ThemedView>
                </SectionFields>
            </FormModal>
        </ScreenContainer>
    );
});

export default PosTerminalsPage;
