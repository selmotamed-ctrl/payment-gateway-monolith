import { computed, ref, watch } from "vue";
import { dc, PgButton, PgCard, PgTextField, PgText, PgTable, useLocale, type TableHeader } from "@pg/ui";

export const AppTable = dc(
  (
    props: {
      title: string;
      subtitle?: string;
      headers: TableHeader<any>[];
      rows: any[];
      loading?: boolean;
      emptyTitle?: string;
      emptyDescription?: string;
      pageSize?: number;
      total?: number;
      page?: number;
      onPageChange?: (page: number) => void;
      searchable?: boolean;
      searchPlaceholder?: string;
      searchValue?: string;
      onSearchChange?: (value: string) => void;
      onRefresh?: () => void;
      rowKey?: (row: any, index: number) => string | number;
      onRowClick?: (row: any, index: number) => void;
      density?: string;
    },
    _expose,
    { slots },
  ) => {
    const { t } = useLocale();
    const internalPage = ref(1);
    const internalSearch = ref("");
    const pageSize = computed(() => Math.max(1, Number(props.pageSize) || 10));
    const controlled = computed(() => typeof props.total === "number" && typeof props.page === "number");
    const filtered = computed(() => {
      const rows = Array.isArray(props.rows) ? props.rows : [];
      if (props.searchable === false) return rows;
      if (typeof props.searchValue === "string") return rows;
      const term = internalSearch.value.trim().toLowerCase();
      if (!term) return rows;
      return rows.filter((row) => {
        try {
          return JSON.stringify(row).toLowerCase().includes(term);
        } catch {
          return false;
        }
      });
    });
    const totalCount = computed(() => (controlled.value ? Number(props.total) : filtered.value.length));
    const pages = computed(() => Math.max(1, Math.ceil(totalCount.value / pageSize.value)));
    const currentPage = computed(() => {
      const raw = controlled.value ? Number(props.page) : internalPage.value;
      return Math.min(Math.max(1, raw || 1), pages.value);
    });
    const pageRows = computed(() => {
      if (controlled.value) return filtered.value;
      const size = pageSize.value;
      const start = (currentPage.value - 1) * size;
      return filtered.value.slice(start, start + size);
    });
    const searchValue = computed(() =>
      typeof props.searchValue === "string" ? props.searchValue : internalSearch.value,
    );
    const firstIndex = computed(() => (totalCount.value === 0 ? 0 : (currentPage.value - 1) * pageSize.value + 1));
    const lastIndex = computed(() => Math.min(currentPage.value * pageSize.value, totalCount.value));

    watch(
      () => props.rows,
      () => {
        if (!controlled.value && internalPage.value > pages.value) internalPage.value = 1;
      },
    );

    const updateSearch = (value: string) => {
      if (props.onSearchChange) props.onSearchChange(value ?? "");
      else internalSearch.value = value ?? "";
    };
    const goTo = (page: number) => {
      const next = Math.min(Math.max(1, page), pages.value);
      if (props.onPageChange) props.onPageChange(next);
      else internalPage.value = next;
    };

    return () => (
      <PgCard
        title={props.title}
        subtitle={props.subtitle}
        noPadding
        class="pg-table-card"
        v-slots={{
          headerActions: () => (
            <div class="d-flex align-center ga-2 flex-wrap">
              {slots.actions ? slots.actions() : null}
              {props.onRefresh ? (
                <PgButton
                  size="sm"
                  variant="text"
                  icon="mdi-refresh"
                  ariaLabel={t("Refresh")}
                  title={t("Refresh")}
                  loading={Boolean(props.loading)}
                  onClick={() => props.onRefresh?.()}
                />
              ) : null}
            </div>
          ),
          footer: () => (
            <div class="d-flex align-center justify-space-between flex-wrap ga-2">
              <PgText type="caption" muted>
                {`${t("Showing")} ${firstIndex.value}-${lastIndex.value} ${t("of")} ${totalCount.value}`}
              </PgText>
              <div class="d-flex align-center ga-2">
                <PgButton
                  size="sm"
                  variant="outlined"
                  prependIcon="mdi-chevron-left"
                  disabled={currentPage.value <= 1}
                  onClick={() => goTo(currentPage.value - 1)}
                >
                  {t("Previous")}
                </PgButton>
                <PgText type="caption" class="pg-tabular">
                  {`${currentPage.value} / ${pages.value}`}
                </PgText>
                <PgButton
                  size="sm"
                  variant="outlined"
                  appendIcon="mdi-chevron-right"
                  disabled={currentPage.value >= pages.value}
                  onClick={() => goTo(currentPage.value + 1)}
                >
                  {t("Next")}
                </PgButton>
              </div>
            </div>
          ),
        }}
      >
        {props.searchable !== false ? (
          <div class="pg-table-toolbar">
            <div class="pg-table-toolbar__left">
              <PgTextField
                class="pg-table-search"
                density="compact"
                variant="outlined"
                hideDetails
                clearable
                prependInnerIcon="mdi-magnify"
                placeholder={props.searchPlaceholder || t("Search")}
                modelValue={searchValue.value}
                onUpdate:modelValue={(value: string) => updateSearch(value)}
              />
            </div>
            <div class="pg-table-toolbar__right">
              <PgText type="caption" muted class="pg-tabular">
                {`${totalCount.value} ${t("records")}`}
              </PgText>
            </div>
          </div>
        ) : null}
        <PgTable
          items={pageRows.value}
          headers={props.headers}
          loading={Boolean(props.loading)}
          title={props.title}
          emptyTitle={props.emptyTitle || t("No Data Found")}
          emptyDescription={props.emptyDescription || t("There are no items to display")}
          density={props.density || "compact"}
          rowKey={props.rowKey}
          onRowClick={props.onRowClick}
        />
      </PgCard>
    );
  },
  {
    props: [
      "title",
      "subtitle",
      "headers",
      "rows",
      "loading",
      "emptyTitle",
      "emptyDescription",
      "pageSize",
      "total",
      "page",
      "onPageChange",
      "searchable",
      "searchPlaceholder",
      "searchValue",
      "onSearchChange",
      "onRefresh",
      "rowKey",
      "onRowClick",
      "density",
    ],
    slots: ["actions"],
    inheritAttrs: true,
  },
);

export default AppTable;
