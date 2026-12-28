import {
    Table,
    TableFilters,
    createTableFilterSurface,
    tableFilterSurfaceKey,
    buildFilterQuery,
    type FilterValues,
    type DataTableProps,
    defaultNumberOfItemsPerPageChoices,
    type RefreshMethodData,
    sortRowsByHeader,
    PgTableFooter as TableFooter,
    PgTableHeader as TableHeader,
    useTableXlsx,
    EmptyState,
    PgAlert,
    PgView,
    PgButton,
    PgSpinner,
    SurfaceCard,
    ThemedText,
} from "@pg/ui";
import { useLocale } from "@/utils/vael-compat";
import { useDisplay } from "@/utils/vuetify-compat";
import { computed, onBeforeUnmount, onMounted, provide, ref, watch } from "vue";
import { defineComponent } from "@/utils/dc";
import { useRoute } from "vue-router";
import { api } from "@/state/api";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { tableRegistry } from "./tableRegistry";

export const DataTable = defineComponent(
    <T,>(props: DataTableProps<T> & { refreshKey?: number }) => {
        const display = useDisplay();
        const filterSurface = createTableFilterSurface(!display.mobile.value);
        provide(tableFilterSurfaceKey, filterSurface);

        const allData = computed(() => (isServer.value ? serverRows.value : props.data) as T[]);

        const sortDirection = ref("asc" as "asc" | "desc");
        const sortBy = ref(null as null | string);
        // A table filters even when the page does not own a search ref.
        const internalSearch = ref<string | null>(null);
        const effectiveSearch = computed(() =>
            isServer.value
                ? serverSearch.value
                : props.searchValue !== undefined
                  ? props.searchValue
                  : internalSearch.value,
        );
        const setSearchValue = (value: string | null) => {
            if (isServer.value) {
                serverSearch.value = value;
                return;
            }
            if (props.setSearchValue) {
                props.setSearchValue(value);
            } else {
                internalSearch.value = value;
            }
        };
        const total = ref(props.data.length);
        const headerTotal = computed(() => (isServer.value ? serverTotal.value : total.value));
        const data = ref<T[]>([]);
        const skip = ref(0);

        const route = useRoute();
        const server = computed(() => {
            if (props.server) return props.server;
            const name = String(route.name ?? "");
            return tableRegistry[name] ?? tableRegistry[name.replace(/^SandboxMirror/, "")] ?? null;
        });
        const isServer = computed(() => server.value !== null);
        const storageKey = computed(() => (server.value ? server.value.storageKey ?? `pg.table.${String(route.name)}` : ""));
        const serverRows = ref<T[]>([]);
        const serverTotal = ref(0);
        const serverLoading = ref(false);
        const serverError = ref<string | null>(null);
        const serverSearch = ref<string | null>(null);
        const serverFilterValues = ref<FilterValues>({});
        const serverSortBy = ref<string | null>(server.value?.defaultSort?.key ?? null);
        const serverSortDirection = ref<"asc" | "desc">(server.value?.defaultSort?.direction ?? "asc");
        const effectiveLoading = computed(() => (isServer.value ? serverLoading.value : props.loading));
        const activeSortBy = computed(() => (isServer.value ? serverSortBy.value : sortBy.value));
        const activeSortDirection = computed(() => (isServer.value ? serverSortDirection.value : sortDirection.value));

        let fetchTimer: ReturnType<typeof setTimeout> | undefined;
        let fetchSequence = 0;
        let mounted = false;

        const numberOfItemsPerPage = computed(() => props.numberOfItemsPerPage || 10);

        const persistServerState = () => {
            if (!isServer.value || typeof sessionStorage === "undefined") return;
            try {
                sessionStorage.setItem(storageKey.value, JSON.stringify({
                    search: serverSearch.value,
                    filters: serverFilterValues.value,
                    sortBy: serverSortBy.value,
                    sortDirection: serverSortDirection.value,
                }));
            } catch {
                // storage is best-effort
            }
        };

        const fetchServerRows = async (targetPage = 1) => {
            const config = server.value;
            if (!config) return;
            const mine = ++fetchSequence;
            const pageSize = Math.min(Math.max(numberOfItemsPerPage.value, 1), 200);
            const page = Math.max(1, targetPage);
            serverLoading.value = true;
            serverError.value = null;
            try {
                const response = await api.get(config.url, {
                    params: {
                        page,
                        pageSize,
                        ...(serverSearch.value ? { search: serverSearch.value } : {}),
                        ...(serverSortBy.value ? { sortKey: serverSortBy.value, sortDirection: serverSortDirection.value } : {}),
                        ...buildFilterQuery(config.filters ?? [], serverFilterValues.value),
                        ...(config.params ?? {}),
                    },
                });
                if (mine !== fetchSequence) return;
                const payload = response.data?.data ?? response.data ?? {};
                const raw = payload[config.listKey] ?? payload.rows ?? payload.items ?? [];
                const rows = (config.map ? config.map(raw as any[]) : raw) as T[];
                const rawTotal = payload.total;
                const parsedTotal = rawTotal !== undefined && rawTotal !== null ? Number(rawTotal) : rows.length;
                const safeTotal = Number.isFinite(parsedTotal) && parsedTotal >= 0 ? parsedTotal : rows.length;
                const maxPage = Math.max(1, Math.ceil(safeTotal / pageSize));
                if (page > maxPage) {
                    serverRows.value = [];
                    serverTotal.value = safeTotal;
                    total.value = safeTotal;
                    skip.value = (maxPage - 1) * pageSize;
                    void fetchServerRows(maxPage);
                    return;
                }
                const pageRows = rows.length > pageSize ? rows.slice((page - 1) * pageSize, page * pageSize) : rows;
                serverRows.value = pageRows;
                serverTotal.value = safeTotal;
                total.value = safeTotal;
                skip.value = (page - 1) * pageSize;
                data.value = pageRows;
            } catch (cause) {
                if (mine === fetchSequence) {
                    serverError.value = extractApiErrorMessage(cause);
                    serverRows.value = [];
                    serverTotal.value = 0;
                    total.value = 0;
                    data.value = [];
                }
            } finally {
                if (mine === fetchSequence) serverLoading.value = false;
            }
        };

        const scheduleServerFetch = (delay = 0, targetPage = 1) => {
            if (!isServer.value) return;
            if (fetchTimer) clearTimeout(fetchTimer);
            fetchTimer = setTimeout(() => void fetchServerRows(targetPage), delay);
        };

        if (isServer.value && typeof sessionStorage !== "undefined") {
            try {
                const raw = sessionStorage.getItem(storageKey.value);
                if (raw) {
                    const saved = JSON.parse(raw);
                    serverSearch.value = saved.search ?? null;
                    serverFilterValues.value = saved.filters ?? {};
                    serverSortBy.value = saved.sortBy ?? null;
                    serverSortDirection.value = saved.sortDirection ?? "asc";
                }
            } catch {
                // ignore malformed persisted state
            }
        }

        onMounted(() => {
            mounted = true;
            scheduleServerFetch(0, 1);
        });

        onBeforeUnmount(() => {
            if (fetchTimer) clearTimeout(fetchTimer);
            fetchSequence += 1;
        });

        watch(
            [serverSearch, serverFilterValues, serverSortBy, serverSortDirection],
            () => {
                skip.value = 0;
                persistServerState();
                scheduleServerFetch(300, 1);
            },
            { deep: true },
        );

        watch(
            () => props.refreshKey,
            () => {
                if (isServer.value && mounted) {
                    scheduleServerFetch(0, currentPage.value);
                }
            },
        );

        const refresh: RefreshMethodData = async ({ nextSkip }: { nextSkip: number }) => {
            if (isServer.value) {
                total.value = serverTotal.value;
                skip.value = nextSkip;
                data.value = serverRows.value as T[];
                return;
            }
            const search = effectiveSearch.value;
            let _data = allData.value.filter((row) => {
                if (search) {
                    return JSON.stringify(row).toLowerCase().includes(search.toLowerCase());
                }
                return true;
            });
            _data = sortRowsByHeader(_data, props.headers, sortBy.value, sortDirection.value);
            const totalLength = _data.length;
            if (nextSkip > _data.length - 1) {
                nextSkip = 0;
            }
            if (numberOfItemsPerPage.value > 0) {
                _data = _data.slice(nextSkip, nextSkip + numberOfItemsPerPage.value);
            }
            total.value = totalLength;
            skip.value = nextSkip;
            data.value = _data;
        };

        const reset = () => {
            if (isServer.value) {
                skip.value = 0;
                scheduleServerFetch(0, 1);
                return;
            }
            return refresh({
                nextSkip: 0,
            });
        };

        const refreshAsIs = () => {
            if (isServer.value) {
                scheduleServerFetch(0, currentPage.value);
                return;
            }
            return refresh({
                nextSkip: skip.value,
            });
        };

        watch(
            () => props.numberOfItemsPerPage,
            () => {
                if (isServer.value) {
                    skip.value = 0;
                    if (mounted) scheduleServerFetch(0, 1);
                    return;
                }
                reset();
            },
            {
                immediate: true,
            },
        );

        watch(
            () => effectiveSearch.value,
            () => {
                if (isServer.value) {
                    return;
                }
                reset();
            },
        );

        watch([() => skip.value, () => props.data], () => {
            if (isServer.value) {
                return;
            }
            refresh({
                nextSkip: skip.value,
            });
        });

        const onSearch = () => reset();

        const numberOfPages = computed(() => {
            return numberOfItemsPerPage.value < 1 ? 1 : Math.ceil(Math.abs(total.value / numberOfItemsPerPage.value)) || 1;
        });

        const currentPage = computed(() => {
            return numberOfItemsPerPage.value < 1 ? 1 : Math.floor(Math.max(0, skip.value) / numberOfItemsPerPage.value) + 1;
        });

        const goToPage = (targetPageNumber: number) => {
            if (targetPageNumber <= numberOfPages.value && targetPageNumber > 0 && targetPageNumber != currentPage.value) {
                const newSkipValue = numberOfItemsPerPage.value * (targetPageNumber - 1);
                if (isServer.value) {
                    skip.value = newSkipValue;
                    scheduleServerFetch(0, targetPageNumber);
                    return;
                }
                refresh({
                    nextSkip: newSkipValue,
                });
            }
        };

        const hasNext = computed(() => currentPage.value < numberOfPages.value);
        const next = () => {
            if (hasNext.value) {
                goToPage(currentPage.value + 1);
            }
        };

        const hasPrev = computed(() => currentPage.value > 1);
        const prev = () => {
            if (hasPrev.value) {
                goToPage(currentPage.value - 1);
            }
        };

        const { t } = useLocale();

        const { downloadingXlsx, downloadXlsx } = useTableXlsx({
            headers: () => props.headers,
            data: () => data.value,
            title: () => props.title,
        });

        return () => {
            if (props.showNumber) {
                if (props.headers[0]?.key != "__no") {
                    props.headers.unshift({
                        value: (_, index) => String(index + 1 + skip.value),
                        key: "__no",
                        label: "No.",
                        minWidth: true,
                        sortable: false,
                    });
                } else {
                    props.headers[0] = {
                        value: (_, index) => String(index + 1 + skip.value),
                        key: "__no",
                        label: "No",
                        minWidth: true,
                        sortable: false,
                    };
                }
            }
            const filterControl = filterSurface.hasFilters.value
                ? {
                      count: filterSurface.activeCount.value,
                      open: filterSurface.open.value,
                      toggle: filterSurface.toggle,
                  }
                : undefined;

            return (
                <SurfaceCard noPadding class={["pg-table-card pg-unified-table", props.noElevation ? "pg-table-card--flat" : ""].filter(Boolean).join(" ")}>
                    <TableHeader
                        loading={!!effectiveLoading.value}
                        onSearch={onSearch}
                        onRefresh={refreshAsIs}
                        searchValue={effectiveSearch.value}
                        setSearchValue={setSearchValue}
                        title={props.title}
                        total={headerTotal.value}
                        filterControl={filterControl}
                        xlsx={
                            (props.xlsx ?? true)
                                ? {
                                      disabled: !data.value?.length || props.loading || downloadingXlsx.value,
                                      handler: downloadXlsx,
                                      loading: downloadingXlsx.value,
                                  }
                                : undefined
                        }
                        refresh={refresh}
                        Icon={props.Icon}
                        iconName={props.iconName}
                    ></TableHeader>

                    {props.TopSlot ? props.TopSlot({ refresh, reset, refreshAsIs }) : null}

                    {server.value?.filters?.length ? (
                        <TableFilters
                            filters={server.value.filters}
                            values={serverFilterValues.value}
                            total={serverTotal.value}
                            onChange={(key, value) => {
                                serverFilterValues.value = { ...serverFilterValues.value, [key]: value };
                            }}
                            onClear={() => {
                                serverFilterValues.value = {};
                            }}
                        />
                    ) : null}

                    {serverError.value ? (
                        <PgAlert tone="danger" density="compact">
                            <PgView class="pg-inline" style={{ justifyContent: "space-between", width: "100%" }}>
                                <ThemedText>{serverError.value}</ThemedText>
                                <PgButton size="sm" variant="outlined" onClick={() => scheduleServerFetch(0, currentPage.value)}>
                                    {t("Retry")}
                                </PgButton>
                            </PgView>
                        </PgAlert>
                    ) : null}
                    {effectiveLoading.value ? (
                        <div class="pg-table-loading">
                            <PgSpinner indeterminate size={40} color="primary" width={3}></PgSpinner>
                        </div>
                    ) : data.value.length ? (
                        <Table
                            {...props}
                            onSetSort={(_sortBy, _sortDirection) => {
                                if (isServer.value) {
                                    serverSortBy.value = _sortBy;
                                    serverSortDirection.value = _sortDirection;
                                    return;
                                }
                                sortBy.value = _sortBy;
                                sortDirection.value = _sortDirection;
                                reset();
                            }}
                            sortBy={activeSortBy.value}
                            sortDirection={activeSortDirection.value}
                            rowColor={props.rowColor}
                            refreshAsIs={refreshAsIs}
                            reset={reset}
                            skip={skip.value}
                            pageNumber={currentPage.value}
                            data={data.value as T[]}
                            refresh={refresh}
                        ></Table>
                    ) : (
                        <EmptyState title={t("No Data Found")} description={t("There are no items to display")} icon="mdi-inbox-outline" />
                    )}
                    <TableFooter
                        numberOfItemsPerPage={numberOfItemsPerPage.value}
                        numberOfItemsPerPageChoices={
                            props.numberOfItemsPerPageChoices === undefined
                                ? defaultNumberOfItemsPerPageChoices
                                : props.numberOfItemsPerPageChoices || undefined
                        }
                        setNumberOfItemsPerPage={props.setNumberOfItemsPerPage}
                        totalDataLength={total.value}
                        currentPage={currentPage.value}
                        goToPage={goToPage}
                        numberOfPages={numberOfPages.value}
                        loading={!!effectiveLoading.value}
                        hasNext={hasNext.value}
                        hasPrev={hasPrev.value}
                        next={next}
                        prev={prev}
                    ></TableFooter>
                </SurfaceCard>
            );
        };
    },
    {
        props: [
            "Icon",
            "Row",
            "data",
            "headers",
            "iconName",
            "loading",
            "TopSlot",
            "xlsx",
            "numberOfItemsPerPage",
            "numberOfItemsPerPageChoices",
            "rowColor",
            "searchValue",
            "setNumberOfItemsPerPage",
            "setSearchValue",
            "placeDividers",
            "showNumber",
            "tableContainerStyle",
            "noElevation",
            "title",
            "refreshKey",
        ] as any[],
    },
);

export default DataTable;
