import { dc } from "@/utils/dc";
import { ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { useRouter } from "vue-router";
import {
    DescriptionList,
    FormField,
    FormModal,
    MonoRef,
    PageHeader,
    PgAutocomplete,
    PgButton,
    PgDialog,
    PgPage as ScreenContainer,
    PgStack,
    PgTextField,
    SectionFields,
    StateView,
    StatusBadge,
    SurfaceCard,
    TableRowActions,
    ThemedView,
    type TableHeader,
} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { portalRouteName } from "@/state/sandbox";
import { urlsMap } from "@/constants/urlsMap";
import { copyToClipboard } from "@/utils/common";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";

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
    const refreshKey = ref(0);
    const applications = ref<Array<{ id: string; name: string }>>([]);

    const terminalOpen = ref(false);
    const editingTerminal = ref<Terminal | null>(null);
    const detailOpen = ref(false);
    const detailLoading = ref(false);
    const detailTerminal = ref<Terminal | null>(null);
    const screenOpen = ref(false);
    const activeTerminal = ref<Terminal | null>(null);
    const terminalForm = ref({ applicationId: "", name: "", location: "", status: "ACTIVE" as "ACTIVE" | "INACTIVE" });
    const canManagePos = () => hasOneOfAuthorities(["pos:manage", "merchant:write"]);
    const actionLoading = ref(false);
    const formError = ref("");
    // The create-screen response carries the one-time pairing secret; it is shown once and never
    // returned by the list endpoint.
    const createdScreen = ref<{ screenCode: string; authToken: string | null } | null>(null);

    const applicationName = (applicationId?: string) =>
        applications.value.find((application) => application.id === applicationId)?.name ?? "—";

    const loadApplications = async () => {
        try {
            const appsResponse = await api.get(urlsMap.applicationsList, { params: { pageSize: 200 } });
            const appsPayload = appsResponse?.data?.data ?? appsResponse?.data ?? {};
            const appsList = appsPayload.applications ?? appsPayload.rows ?? appsPayload.items ?? [];
            applications.value = appsList.map((a: any) => ({ id: a.id, name: a.name }));
        } catch {
            applications.value = [];
        }
    };

    void loadApplications();

    const openTerminalDetail = async (row: Terminal) => {
        detailOpen.value = true;
        detailLoading.value = true;
        detailTerminal.value = row;
        try {
            const response = await api.get(urlsMap.posTerminalDetail(row.id));
            const payload = response.data?.data ?? response.data ?? {};
            detailTerminal.value = (payload.terminal ?? payload ?? row) as Terminal;
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            detailLoading.value = false;
        }
    };

    const openEditTerminal = (row: Terminal) => {
        editingTerminal.value = row;
        terminalForm.value = {
            applicationId: row.applicationId ?? "",
            name: row.name ?? "",
            location: row.location ?? "",
            status: row.status === "INACTIVE" ? "INACTIVE" : "ACTIVE",
        };
        formError.value = "";
        terminalOpen.value = true;
    };

    const saveTerminal = async () => {
        formError.value = "";
        if (!editingTerminal.value && !terminalForm.value.applicationId) {
            formError.value = t("Select the application this terminal settles to.");
            return;
        }
        if (terminalForm.value.name.trim().length < 2) {
            formError.value = t("Enter a terminal name of at least two characters.");
            return;
        }
        actionLoading.value = true;
        try {
            if (editingTerminal.value) {
                await api.patch(urlsMap.posTerminalDetail(editingTerminal.value.id), {
                    name: terminalForm.value.name.trim(),
                    ...(terminalForm.value.location.trim()
                        ? { location: terminalForm.value.location.trim() }
                        : {}),
                    ...(editingTerminal.value.status !== "BLOCKED"
                        ? { status: terminalForm.value.status }
                        : {}),
                });
                showSnackBar({ type: "success", message: t("Saved") });
            } else {
                await api.post(urlsMap.posTerminals, {
                    applicationId: terminalForm.value.applicationId,
                    name: terminalForm.value.name.trim(),
                    ...(terminalForm.value.location.trim()
                        ? { location: terminalForm.value.location.trim() }
                        : {}),
                });
                showSnackBar({ type: "success", message: t("Created") });
            }
            terminalOpen.value = false;
            editingTerminal.value = null;
            refreshKey.value += 1;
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
            refreshKey.value += 1;
        } catch (e) {
            const message = extractApiErrorMessage(e);
            formError.value = message;
            showSnackBar({ type: "error", message });
        } finally {
            actionLoading.value = false;
        }
    };

    const headers: TableHeader<Terminal>[] = [
        { key: "name", label: "Terminal Name", sortKey: "name", value: (row) => row.name },
        { key: "location", label: "Location", sortKey: "location", value: (row) => row.location || "—" },
        {
            key: "applicationId",
            label: "Application",
            value: (row) => applicationName(row.applicationId),
            Value: ({ row }: { row: Terminal }) =>
                row.applicationId ? (
                    <PgButton
                        size="small"
                        variant="text"
                        onClick={() =>
                            void router.push({
                                name: portalRouteName("ApplicationDetail"),
                                params: { id: row.applicationId! },
                            })
                        }
                    >
                        {applicationName(row.applicationId)}
                    </PgButton>
                ) : (
                    <>—</>
                ),
        },
        {
            key: "status",
            label: "Status",
            sortKey: "status",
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
                                    void router.push({
                                        name: portalRouteName("PosScreen"),
                                        params: { code: screen.screenCode },
                                    })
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
            sortable: false,
            Value: ({ row }: { row: Terminal }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("Details"),
                        icon: "mdi-text-search",
                        onClick: () => void openTerminalDetail(row),
                    }}
                    items={[
                        {
                            key: "screens",
                            label: t("Screens"),
                            icon: "mdi-monitor-multiple",
                            onClick: () => {
                                activeTerminal.value = row;
                                formError.value = "";
                                screenOpen.value = true;
                            },
                        },
                        {
                            key: "edit",
                            label: t("Edit"),
                            icon: "mdi-pencil-outline",
                            hidden: !canManagePos(),
                            onClick: () => openEditTerminal(row),
                        },
                        {
                            key: "fullscreen",
                            label: t("Fullscreen"),
                            icon: "mdi-fullscreen",
                            disabled: !(row.screens ?? []).length,
                            onClick: () =>
                                void router.push({
                                    name: portalRouteName("PosScreen"),
                                    params: { code: row.screens?.[0]?.screenCode ?? "" },
                                }),
                        },
                        {
                            key: "application",
                            label: t("Open application"),
                            icon: "mdi-apps",
                            hidden: !row.applicationId,
                            onClick: () => {
                                if (row.applicationId) {
                                    void router.push({
                                        name: portalRouteName("ApplicationDetail"),
                                        params: { id: row.applicationId },
                                    });
                                }
                            },
                        },
                        {
                            key: "copy",
                            label: t("Copy terminal ID"),
                            icon: "mdi-content-copy",
                            onClick: () => {
                                copyToClipboard(row.id);
                                showSnackBar({ type: "success", message: t("Copied") });
                            },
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
                                editingTerminal.value = null;
                                terminalForm.value = {
                                    applicationId: applications.value[0]?.id ?? "",
                                    name: "",
                                    location: "",
                                    status: "ACTIVE",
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

                {/* Server-driven via tableRegistry.PosTerminals */}
                <DataTable
                    title={t("POS Terminals")}
                    data={[]}
                    headers={headers}
                    loading={false}
                    showNumber={true}
                    xlsx={true}
                    noElevation={true}
                    refreshKey={refreshKey.value}
                />
            </PgStack>

            <PgDialog
                modelValue={detailOpen.value}
                onUpdate:modelValue={(v: boolean) => {
                    detailOpen.value = v;
                }}
                title={t("Terminal Details")}
                subtitle={detailTerminal.value?.name ?? ""}
                size="md"
                v-slots={{
                    footer: () => (
                        <div class="d-flex ga-2">
                            {canManagePos() && detailTerminal.value ? (
                                <PgButton
                                    variant="tonal"
                                    onClick={() => {
                                        const row = detailTerminal.value!;
                                        detailOpen.value = false;
                                        openEditTerminal(row);
                                    }}
                                >
                                    {t("Edit")}
                                </PgButton>
                            ) : null}
                            <PgButton variant="text" onClick={() => (detailOpen.value = false)}>
                                {t("Close")}
                            </PgButton>
                        </div>
                    ),
                }}
            >
                <StateView loading={detailLoading.value} minHeight="120px">
                    {detailTerminal.value ? (
                        <PgStack gap="md">
                            <DescriptionList
                                columns={2}
                                items={[
                                    { label: t("Terminal ID"), value: <MonoRef value={detailTerminal.value.id} /> },
                                    { label: t("Terminal Name"), value: detailTerminal.value.name },
                                    { label: t("Location"), value: detailTerminal.value.location || "—" },
                                    { label: t("Status"), value: <StatusBadge status={detailTerminal.value.status} /> },
                                    {
                                        label: t("Application"),
                                        value: detailTerminal.value.applicationId ? applicationName(detailTerminal.value.applicationId) : "—",
                                    },
                                    { label: t("Created At"), value: detailTerminal.value.createdAt ?? "—" },
                                ]}
                            />
                            <SectionFields title={t("Screens")}>
                                {(detailTerminal.value.screens ?? []).length === 0 ? (
                                    <span class="text-caption text-medium-emphasis">{t("No screens paired")}</span>
                                ) : (
                                    <PgStack gap="xs">
                                        {(detailTerminal.value.screens ?? []).map((screen) => (
                                            <ThemedView key={screen.id} style={{ flexDirection: "row", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
                                                <MonoRef value={screen.screenCode} truncate={24} />
                                                <StatusBadge
                                                    status={screen.lastActiveAt ? "ACTIVE" : "INACTIVE"}
                                                    label={screen.lastActiveAt ? t("Live") : t("Pending")}
                                                    toneOverride={screen.lastActiveAt ? "success" : "neutral"}
                                                />
                                                <PgButton
                                                    size="x-small"
                                                    variant="text"
                                                    onClick={() => {
                                                        detailOpen.value = false;
                                                        void router.push({
                                                            name: portalRouteName("PosScreen"),
                                                            params: { code: screen.screenCode },
                                                        });
                                                    }}
                                                >
                                                    {t("Open")}
                                                </PgButton>
                                            </ThemedView>
                                        ))}
                                    </PgStack>
                                )}
                            </SectionFields>
                        </PgStack>
                    ) : null}
                </StateView>
            </PgDialog>

            <FormModal
                modelValue={terminalOpen.value}
                onUpdate:modelValue={(v: any) => (terminalOpen.value = v)}
                title={editingTerminal.value ? t("Edit Terminal") : t("Create Terminal")}
                size="sm"
                loading={actionLoading.value}
                errorMessage={formError.value}
                submitLabel={editingTerminal.value ? t("Save Changes") : t("Create")}
                onSubmit={() => void saveTerminal()}
            >
                <SectionFields title={t("Terminal")}>
                    {!editingTerminal.value ? (
                        <FormField label={t("Application")} required>
                            <PgAutocomplete
                                items={applications.value.map((app) => ({ title: app.name, value: app.id }))}
                                modelValue={terminalForm.value.applicationId}
                                onUpdate:modelValue={(v: string) => (terminalForm.value.applicationId = v)}
                                hideDetails
                            />
                        </FormField>
                    ) : null}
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
                    {editingTerminal.value && editingTerminal.value.status !== "BLOCKED" ? (
                        <FormField label={t("Status")}>
                            <PgAutocomplete
                                items={["ACTIVE", "INACTIVE"]}
                                modelValue={terminalForm.value.status}
                                onUpdate:modelValue={(v: string) => (terminalForm.value.status = v === "INACTIVE" ? "INACTIVE" : "ACTIVE")}
                                hideDetails
                            />
                        </FormField>
                    ) : null}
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
