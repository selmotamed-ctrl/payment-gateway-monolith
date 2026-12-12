import { computed, ref, watch } from "vue";
import { dc } from "../lib/dc";
import { PgIcon } from "../actions/PgIcon";

/**
 * Grouped authority picker shared by role management (`mode="role"`) and the
 * three-state user direct-authority matrix (`mode="user"`: inherited from roles,
 * direct grant, direct deny override).
 *
 * Every control is keyboard reachable, `role="checkbox"` carries `aria-checked`,
 * searching auto-expands matching groups and announces the result count, and the
 * label-to-control anatomy follows the 2026 design system.
 */
export type PgAuthorityLevel = "READ" | "WRITE" | "APPROVE" | "ADMIN";

export type PgAuthorityItem = {
  key: string;
  title: string;
  description: string;
  level: PgAuthorityLevel;
  sensitive?: boolean;
  makerChecker?: boolean;
  uiScreens?: string[];
};

export type PgAuthorityGroup = {
  id: string;
  title: string;
  description?: string;
  icon: string;
  accentToken: string;
  authorities: PgAuthorityItem[];
};

export type PgAuthoritySource = { roleId: string; roleName: string };

export type PgSodWarning = {
  code: string;
  severity: "warning" | "danger";
  title: string;
  description: string;
  authorities: string[];
};

const tokenFor = (group: PgAuthorityGroup) => group.accentToken || "--pg-cat-settings";
const bgFor = (group: PgAuthorityGroup) => `${tokenFor(group)}-bg`;

const LEVEL_LABELS: Record<PgAuthorityLevel, string> = {
  READ: "Read",
  WRITE: "Write",
  APPROVE: "Approve",
  ADMIN: "Admin",
};

const normalize = (values?: string[]) => (Array.isArray(values) ? values : []);
const has = (list: string[], key: string) => list.includes(key);

export const PgAuthorityMatrix = dc(
  (props: Record<string, any>, _expose, { emit }) => {
    const search = ref("");
    const accessFilter = ref<"all" | "read" | "write">("all");
    const stateFilter = ref<"all" | "effective" | "inherited" | "direct" | "denied" | "changed">("all");
    const expanded = ref<string[]>((props.catalog || []).map((group: PgAuthorityGroup) => group.id));
    const userToggledExpand = ref(false);
    const showKeys = ref(Boolean(props.showTechnicalKeys));

    // The catalogue is often fetched after this component mounts (the user console renders the
    // matrix inside an async-loaded drawer). Expand every group once the real catalogue arrives so
    // the operator does not land on a fully collapsed matrix.
    watch(
      () => (props.catalog || []).map((group: PgAuthorityGroup) => group.id).join("|"),
      (signature) => {
        if (signature) expanded.value = String(signature).split("|").filter(Boolean);
      },
      { immediate: true },
    );

    const mode = computed(() => (props.mode === "user" ? "user" : "role"));
    const disabled = computed(() => Boolean(props.disabled || props.readonly));
    const catalog = computed<PgAuthorityGroup[]>(() => props.catalog || []);
    const direct = computed(() => normalize(props.modelValue));
    const inherited = computed<Record<string, PgAuthoritySource[]>>(() => props.inherited || {});
    const denied = computed(() => normalize(props.denied));
    const baseline = computed(() => normalize(props.baseline));
    const baselineDenied = computed(() => normalize(props.baselineDenied));
    const grantable = computed<string[] | null>(() =>
      Array.isArray(props.grantableKeys) ? props.grantableKeys : null,
    );

    const isInherited = (key: string) => Boolean(inherited.value[key]?.length);
    const isDenied = (key: string) => has(denied.value, key);
    const isDirect = (key: string) => has(direct.value, key);
    const isEffective = (key: string) =>
      mode.value === "role" ? isDirect(key) : (isDirect(key) || isInherited(key)) && !isDenied(key);
    const isChanged = (key: string) =>
      isEffective(key) !== (has(baseline.value, key)) || isDenied(key) !== has(baselineDenied.value, key);
    const isLocked = (key: string) => {
      if (grantable.value === null) return false;
      const already = isEffective(key) || isDirect(key);
      return !already && !grantable.value.includes(key);
    };

    const emitDirect = (next: string[]) => emit?.("update:modelValue", next);
    const emitDenied = (next: string[]) => emit?.("update:denied", next);

    const toggleGrant = (key: string) => {
      if (disabled.value || isLocked(key)) return;
      if (isDenied(key)) {
        emitDenied(denied.value.filter((entry) => entry !== key));
        return;
      }
      if (isDirect(key)) {
        emitDirect(direct.value.filter((entry) => entry !== key));
        return;
      }
      // In user mode an inherited grant is already effective: a plain card click must not add a
      // redundant direct grant. The operator uses the explicit Deny / Remove direct actions.
      if (mode.value === "user" && isInherited(key)) return;
      emitDirect([...direct.value, key]);
    };

    const deny = (key: string) => {
      if (disabled.value) return;
      if (isDirect(key)) emitDirect(direct.value.filter((entry) => entry !== key));
      if (!isDenied(key)) emitDenied([...denied.value, key]);
    };

    const restore = (key: string) => {
      if (disabled.value || isLocked(key)) return;
      emitDenied(denied.value.filter((entry) => entry !== key));
    };

    const matchesSearch = (item: PgAuthorityItem) => {
      const term = search.value.trim().toLowerCase();
      if (!term) return true;
      return (
        item.key.toLowerCase().includes(term) ||
        item.title.toLowerCase().includes(term) ||
        item.description.toLowerCase().includes(term) ||
        (item.uiScreens || []).some((screen) => screen.toLowerCase().includes(term))
      );
    };

    const matchesFilters = (item: PgAuthorityItem) => {
      if (accessFilter.value === "read" && item.level !== "READ") return false;
      if (accessFilter.value === "write" && item.level === "READ") return false;
      if (stateFilter.value === "effective" && !isEffective(item.key)) return false;
      if (stateFilter.value === "inherited" && !(mode.value === "user" && isInherited(item.key) && !isDenied(item.key))) return false;
      if (stateFilter.value === "direct" && !isDirect(item.key)) return false;
      if (stateFilter.value === "denied" && !isDenied(item.key)) return false;
      if (stateFilter.value === "changed" && !isChanged(item.key)) return false;
      return true;
    };

    const visibleGroups = computed(() =>
      catalog.value
        .map((group) => ({
          group,
          items: (group.authorities || []).filter((item) => matchesSearch(item) && matchesFilters(item)),
        }))
        .filter((entry) => entry.items.length > 0),
    );

    const visibleCount = computed(() =>
      visibleGroups.value.reduce((total, entry) => total + entry.items.length, 0),
    );

    const activeCount = (group: PgAuthorityGroup) =>
      (group.authorities || []).filter((item) => isEffective(item.key)).length;

    const effectiveCount = computed(() =>
      catalog.value.reduce((total, group) => total + activeCount(group), 0),
    );
    const directCount = computed(() => direct.value.length);
    const deniedCount = computed(() => denied.value.length);
    const inheritedCount = computed(() => {
      if (mode.value !== "user") return 0;
      return Object.keys(inherited.value).filter((key) => isInherited(key) && !isDenied(key)).length;
    });
    const changedCount = computed(() =>
      catalog.value.reduce(
        (total, group) => total + group.authorities.filter((item) => isChanged(item.key)).length,
        0,
      ),
    );
    const totalCount = computed(() =>
      catalog.value.reduce((total, group) => total + group.authorities.length, 0),
    );

    const isExpanded = (group: PgAuthorityGroup) =>
      expanded.value.includes(group.id) || search.value.trim().length > 0;

    const toggleGroup = (group: PgAuthorityGroup) => {
      userToggledExpand.value = true;
      if (isExpanded(group) && !search.value.trim()) {
        expanded.value = expanded.value.filter((id) => id !== group.id);
      } else {
        expanded.value = Array.from(new Set([...expanded.value, group.id]));
      }
    };

    const lockedCount = computed(() =>
      grantable.value === null
        ? 0
        : catalog.value.reduce(
            (total, group) => total + group.authorities.filter((item) => isLocked(item.key)).length,
            0,
          ),
    );

    const selectGroup = (group: PgAuthorityGroup) => {
      if (disabled.value) return;
      const keys = group.authorities.filter((item) => !isLocked(item.key)).map((item) => item.key);
      if (mode.value === "role") {
        const next = new Set(direct.value);
        for (const key of keys) {
          if (!isLocked(key)) next.add(key);
        }
        emitDirect(Array.from(next));
        return;
      }
      const nextDirect = new Set(direct.value);
      for (const key of keys) {
        if (!isInherited(key)) nextDirect.add(key);
      }
      emitDirect(Array.from(nextDirect));
      emitDenied(denied.value.filter((key) => !keys.includes(key)));
    };

    const clearGroup = (group: PgAuthorityGroup) => {
      if (disabled.value) return;
      const keys = group.authorities.map((item) => item.key);
      emitDirect(direct.value.filter((key) => !keys.includes(key)));
      if (mode.value === "user") {
        emitDenied(denied.value.filter((key) => !keys.includes(key)));
      }
    };

    const expandAll = () => {
      userToggledExpand.value = true;
      expanded.value = catalog.value.map((group) => group.id);
    };
    const collapseAll = () => {
      userToggledExpand.value = true;
      expanded.value = [];
    };

    watch(
      () => catalog.value.map((group) => group.id),
      (ids) => {
        if (!userToggledExpand.value && ids.length > 0 && expanded.value.length === 0) {
          expanded.value = ids;
        }
      },
      { immediate: true },
    );

    const stateOf = (item: PgAuthorityItem): "unassigned" | "inherited" | "direct" | "denied" | "inherited-direct" => {
      if (isDenied(item.key)) return "denied";
      if (mode.value === "role") return isDirect(item.key) ? "direct" : "unassigned";
      if (isInherited(item.key) && isDirect(item.key)) return "inherited-direct";
      if (isInherited(item.key)) return "inherited";
      return isDirect(item.key) ? "direct" : "unassigned";
    };

    const provenance = (item: PgAuthorityItem) => {
      if (mode.value !== "user" || !isInherited(item.key)) return "";
      const names = (inherited.value[item.key] || []).map((source) => source.roleName).filter(Boolean);
      return names.length ? names.join(", ") : "assigned role";
    };

    const filterChip = (id: typeof stateFilter.value, label: () => string, count?: () => number) => (
      <button
        type="button"
        class={["pg-auth-chip", stateFilter.value === id ? "is-active" : ""]}
        aria-pressed={stateFilter.value === id}
        onClick={() => (stateFilter.value = id)}
      >
        {label()}
        {count ? <span class="pg-auth-chip__count">{count()}</span> : null}
      </button>
    );

    return () => (
      <div class={["pg-auth-matrix", props.density === "compact" ? "is-compact" : ""]} aria-busy={props.loading ? "true" : "false"}>
        <div class="pg-auth-toolbar">
          <label class="pg-auth-search">
            <PgIcon name="mdi-magnify" size={18} />
            <input
              type="search"
              value={search.value}
              placeholder={props.searchPlaceholder || "Search by permission name, description, screen or key"}
              aria-label={props.searchPlaceholder || "Search permissions"}
              onInput={(event: Event) => (search.value = (event.target as HTMLInputElement).value)}
              onKeydown={(event: KeyboardEvent) => {
                if (event.key === "Enter") event.preventDefault();
              }}
              disabled={props.loading}
            />
          </label>
          <div class="pg-auth-toolbar__row">
            {filterChip("all", () => `All ${totalCount.value}`)}
            {filterChip("effective", () => "Effective", () => effectiveCount.value)}
            {mode.value === "user" ? filterChip("inherited", () => "From roles", () => inheritedCount.value) : null}
            {filterChip("direct", () => "Direct", () => directCount.value)}
            {mode.value === "user" ? filterChip("denied", () => "Denied", () => deniedCount.value) : null}
            {filterChip("changed", () => "Changed", () => changedCount.value)}
          </div>
          <div class="pg-auth-toolbar__row">
            <div class="pg-auth-segment" role="group" aria-label="Access level">
              {(["all", "read", "write"] as const).map((id) => (
                <button
                  type="button"
                  class={accessFilter.value === id ? "is-active" : ""}
                  aria-pressed={accessFilter.value === id}
                  onClick={() => (accessFilter.value = id)}
                >
                  {id === "all" ? "All levels" : id === "read" ? "Read-only" : "Write & sensitive"}
                </button>
              ))}
            </div>
            <span class="pg-auth-spacer" />
            <button type="button" class="pg-auth-linkbtn" onClick={expandAll}>Expand all</button>
            <button type="button" class="pg-auth-linkbtn" onClick={collapseAll}>Collapse all</button>
            <button
              type="button"
              class={["pg-auth-chip", showKeys.value ? "is-active" : ""]}
              aria-pressed={showKeys.value}
              onClick={() => (showKeys.value = !showKeys.value)}
              title="Show technical keys"
            >
              <PgIcon name="mdi-key-outline" size={15} /> Keys
            </button>
          </div>
          <span class="pg-auth-sr" aria-live="polite">
            {visibleCount.value} permissions match
          </span>
        </div>

        <div class="pg-auth-body">
          {lockedCount.value > 0 && !disabled.value ? (
            <div class="pg-auth-sod is-warning" role="status">
              <PgIcon name="mdi-lock-outline" size={18} />
              <div>
                <strong>{lockedCount.value} permissions locked (anti-escalation)</strong>
                <p>You can only grant permissions that your own account currently holds.</p>
              </div>
            </div>
          ) : null}

          {(props.sodWarnings || []).map((warning: PgSodWarning) => (
            <div key={warning.code} class={["pg-auth-sod", warning.severity === "danger" ? "is-danger" : "is-warning"]} role="status">
              <PgIcon name={warning.severity === "danger" ? "mdi-alert-octagon-outline" : "mdi-alert-outline"} size={18} />
              <div>
                <strong>{warning.title}</strong>
                <p>{warning.description}</p>
              </div>
            </div>
          ))}

          {visibleGroups.value.length === 0 ? (
            <div class="pg-auth-empty">No permissions match the current filters.</div>
          ) : (
            visibleGroups.value.map(({ group, items }) => (
              <section class="pg-auth-group" key={group.id} data-group={group.id}>
                <div
                  class="pg-auth-group__header"
                  style={{ borderInlineStartColor: `var(${tokenFor(group)})`, background: `var(${bgFor(group)})` }}
                >
                  <button
                    type="button"
                    class="pg-auth-group__toggle"
                    aria-expanded={isExpanded(group) ? "true" : "false"}
                    onClick={() => toggleGroup(group)}
                  >
                    <span class="pg-auth-group__icon" style={{ color: `var(${tokenFor(group)})` }}>
                      <PgIcon name={group.icon} size={20} />
                    </span>
                    <span class="pg-auth-group__titles">
                      <span class="pg-auth-group__title">{group.title}</span>
                      <span class="pg-auth-group__desc">{group.description}</span>
                    </span>
                    <span class="pg-auth-group__count">{activeCount(group)} / {group.authorities.length}</span>
                  </button>
                  <div class="pg-auth-group__actions">
                    <button type="button" class="pg-auth-linkbtn" disabled={disabled.value} onClick={() => selectGroup(group)}>
                      All
                    </button>
                    <button type="button" class="pg-auth-linkbtn" disabled={disabled.value} onClick={() => clearGroup(group)}>
                      Clear
                    </button>
                    <PgIcon name={isExpanded(group) ? "mdi-chevron-up" : "mdi-chevron-down"} size={18} />
                  </div>
                </div>
                {isExpanded(group) ? (
                  <div class="pg-auth-grid">
                    {items.map((item) => {
                      const state = stateOf(item);
                      const locked = isLocked(item.key);
                      const checked = isEffective(item.key);
                      return (
                        <div
                          key={item.key}
                          class={[
                            "pg-auth-card",
                            `is-${state}`,
                            item.sensitive ? "is-sensitive" : "",
                            locked ? "is-locked" : "",
                            disabled.value ? "is-disabled" : "",
                          ]}
                          style={{ "--pg-auth-accent": `var(${tokenFor(group)})`, "--pg-auth-accent-bg": `var(${bgFor(group)})` }}
                          role="checkbox"
                          aria-checked={checked ? "true" : "false"}
                          aria-disabled={disabled.value || locked ? "true" : "false"}
                          tabindex={disabled.value ? -1 : 0}
                          onClick={() => toggleGrant(item.key)}
                          onKeydown={(event: KeyboardEvent) => {
                            if (event.key === " " || event.key === "Enter") {
                              event.preventDefault();
                              toggleGrant(item.key);
                            }
                          }}
                        >
                          <div class="pg-auth-card__top">
                            <span class="pg-auth-card__check" aria-hidden="true">
                              <PgIcon
                                name={
                                  locked
                                    ? "mdi-lock-outline"
                                    : state === "denied"
                                      ? "mdi-close-circle-outline"
                                      : checked
                                        ? "mdi-check-bold"
                                        : isInherited(item.key)
                                          ? "mdi-link-variant"
                                          : "mdi-plus"
                                }
                                size={15}
                              />
                            </span>
                            <span class="pg-auth-card__title">{item.title}</span>
                            <span class={["pg-auth-level", `is-${item.level.toLowerCase()}`]}>{LEVEL_LABELS[item.level]}</span>
                          </div>
                          <p class="pg-auth-card__desc">{item.description}</p>
                          <div class="pg-auth-card__meta">
                            {state === "direct" ? <span class="pg-auth-pill is-direct">{mode.value === "role" ? "Granted" : "Direct Grant"}</span> : null}
                            {state === "inherited" || state === "inherited-direct" ? (
                              <span class="pg-auth-pill is-inherited"><PgIcon name="mdi-link-variant" size={12} /> From {provenance(item)}</span>
                            ) : null}
                            {state === "inherited-direct" ? <span class="pg-auth-pill is-direct">Direct</span> : null}
                            {state === "denied" ? <span class="pg-auth-pill is-denied">Denied override</span> : null}
                            {item.makerChecker ? <span class="pg-auth-pill is-mc">Four-eyes</span> : null}
                            {item.sensitive ? <span class="pg-auth-pill is-sensitive"><PgIcon name="mdi-shield-alert-outline" size={12} /> Sensitive</span> : null}
                            {showKeys.value ? <code class="pg-auth-key">{item.key}</code> : null}
                            {isChanged(item.key) && !props.readonly ? (
                              <span class={["pg-auth-pill", isEffective(item.key) ? "is-added" : "is-removed"]}>
                                {isEffective(item.key) ? "+ Added" : "− Removed"}
                              </span>
                            ) : null}
                          </div>
                          {!props.readonly && mode.value === "user" && (state === "inherited" || state === "inherited-direct") ? (
                            <div class="pg-auth-card__actions">
                              <button
                                type="button"
                                class="pg-auth-mini is-danger"
                                disabled={disabled.value}
                                onClick={(event: Event) => {
                                  event.stopPropagation();
                                  deny(item.key);
                                }}
                              >
                                Deny −
                              </button>
                              {state === "inherited-direct" ? (
                                <button
                                  type="button"
                                  class="pg-auth-mini"
                                  disabled={disabled.value}
                                  onClick={(event: Event) => {
                                    event.stopPropagation();
                                    toggleGrant(item.key);
                                  }}
                                >
                                  Remove direct
                                </button>
                              ) : null}
                            </div>
                          ) : null}
                          {!props.readonly && mode.value === "user" && state === "denied" ? (
                            <div class="pg-auth-card__actions">
                              <button
                                type="button"
                                class="pg-auth-mini"
                                disabled={disabled.value}
                                onClick={(event: Event) => {
                                  event.stopPropagation();
                                  restore(item.key);
                                }}
                              >
                                Restore
                              </button>
                            </div>
                          ) : null}
                          {locked ? <span class="pg-auth-card__locked">You cannot grant an authority you do not hold.</span> : null}
                        </div>
                      );
                    })}
                  </div>
                ) : null}
              </section>
            ))
          )}
        </div>

        <div class="pg-auth-summary">
          <div class="pg-auth-summary__line">
            <strong>
              Effective {effectiveCount.value} / {totalCount.value}
            </strong>
            {mode.value === "user" ? (
              <span>
                {inheritedCount.value} from roles · +{directCount.value} direct grants · −{deniedCount.value} denied overrides
              </span>
            ) : (
              <span>{directCount.value} authorities granted</span>
            )}
            {changedCount.value > 0 ? <span class="pg-auth-summary__changed">{changedCount.value} changed</span> : null}
          </div>
          {mode.value === "user" && (directCount.value > 0 || deniedCount.value > 0) ? (
            <div class="pg-auth-summary__tray">
              {direct.value.map((key) => {
                const item = findItem(catalog.value, key);
                return (
                  <button
                    key={`d-${key}`}
                    type="button"
                    class="pg-auth-tray-chip is-direct"
                    disabled={disabled.value}
                    title={item?.title || key}
                    onClick={() => toggleGrant(key)}
                  >
                    {item?.title || key} <PgIcon name="mdi-close" size={12} />
                  </button>
                );
              })}
              {denied.value.map((key) => {
                const item = findItem(catalog.value, key);
                return (
                  <button
                    key={`n-${key}`}
                    type="button"
                    class="pg-auth-tray-chip is-denied"
                    disabled={disabled.value}
                    title={item?.title || key}
                    onClick={() => restore(key)}
                  >
                    {item?.title || key} <PgIcon name="mdi-undo" size={12} />
                  </button>
                );
              })}
            </div>
          ) : null}
        </div>
      </div>
    );
  },
  {
    props: {
      catalog: { type: Array, default: () => [] },
      mode: { type: String, default: "role" },
      modelValue: { type: Array, default: () => [] },
      inherited: { type: Object, default: () => ({}) },
      denied: { type: Array, default: () => [] },
      baseline: { type: Array, default: () => [] },
      baselineDenied: { type: Array, default: () => [] },
      grantableKeys: { type: Array, default: null },
      sodWarnings: { type: Array, default: () => [] },
      disabled: { type: Boolean, default: false },
      readonly: { type: Boolean, default: false },
      loading: { type: Boolean, default: false },
      density: { type: String, default: "comfortable" },
      showTechnicalKeys: { type: Boolean, default: false },
      searchPlaceholder: { type: String, default: "" },
    },
    emits: ["update:modelValue", "update:denied"],
    rerender: true,
  },
);

function findItem(catalog: PgAuthorityGroup[], key: string): PgAuthorityItem | undefined {
  for (const group of catalog) {
    const item = group.authorities.find((entry) => entry.key === key);
    if (item) return item;
  }
  return undefined;
}

export default PgAuthorityMatrix;
