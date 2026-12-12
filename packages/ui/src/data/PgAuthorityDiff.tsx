import { computed } from "vue";
import { dc } from "../lib/dc";
import { PgIcon } from "../actions/PgIcon";
import type { PgAuthorityGroup, PgSodWarning } from "../inputs/PgAuthorityMatrix";

/**
 * Human-readable authority diff for an access-role or staff-user approval.
 *
 * Checkers see the blast radius, assigned-role changes, authorities grouped by
 * functional domain, governance/switches and any triggered SoD warnings instead of
 * a raw JSON field diff.
 */
export type PgAuthorityDiffRole = { id?: string; slug?: string; name: string };

export type PgAuthorityDiffProps = {
  catalog: PgAuthorityGroup[];
  beforeAuthorities?: string[];
  afterAuthorities?: string[];
  beforeDenied?: string[];
  afterDenied?: string[];
  rolesBefore?: PgAuthorityDiffRole[];
  rolesAfter?: PgAuthorityDiffRole[];
  governanceChanges?: Record<string, unknown>;
  affectedUserCount?: number;
  sodWarnings?: PgSodWarning[];
  title?: string;
};

const names = (roles?: PgAuthorityDiffRole[]) => (roles || []).map((role) => role.name);

export const PgAuthorityDiff = dc(
  (props: Record<string, any>) => {
    const catalog = computed<PgAuthorityGroup[]>(() => props.catalog || []);
    const itemFor = (key: string) => {
      for (const group of catalog.value) {
        const item = group.authorities.find((entry) => entry.key === key);
        if (item) return { item, group };
      }
      return null;
    };

    const added = computed(() => {
      const before = new Set(props.beforeAuthorities || []);
      return (props.afterAuthorities || []).filter((key: string) => !before.has(key));
    });
    const removed = computed(() => {
      const after = new Set(props.afterAuthorities || []);
      return (props.beforeAuthorities || []).filter((key: string) => !after.has(key));
    });
    const deniedAdded = computed(() => {
      const before = new Set(props.beforeDenied || []);
      return (props.afterDenied || []).filter((key: string) => !before.has(key));
    });
    const deniedRemoved = computed(() => {
      const after = new Set(props.afterDenied || []);
      return (props.beforeDenied || []).filter((key: string) => !after.has(key));
    });
    const rolesAdded = computed(() => {
      const before = new Set(names(props.rolesBefore));
      return names(props.rolesAfter).filter((name) => !before.has(name));
    });
    const rolesRemoved = computed(() => {
      const after = new Set(names(props.rolesAfter));
      return names(props.rolesBefore).filter((name) => !after.has(name));
    });
    const governance = computed(() =>
      Object.entries(props.governanceChanges || {}).filter(([, value]) => value !== undefined && value !== null),
    );
    const hasAnyChange = computed(
      () =>
        added.value.length > 0 ||
        removed.value.length > 0 ||
        deniedAdded.value.length > 0 ||
        deniedRemoved.value.length > 0 ||
        rolesAdded.value.length > 0 ||
        rolesRemoved.value.length > 0 ||
        governance.value.length > 0 ||
        (props.sodWarnings || []).length > 0,
    );

    const grouped = (keys: string[]) => {
      const groups: Array<{ group: PgAuthorityGroup; keys: string[] }> = [];
      for (const group of catalog.value) {
        const matching = keys.filter((key) => group.authorities.some((entry) => entry.key === key));
        if (matching.length) groups.push({ group, keys: matching });
      }
      return groups;
    };

    const row = (key: string, direction: "added" | "removed") => {
      const found = itemFor(key);
      return (
        <div class={["pg-auth-diff__row", `is-${direction}`]} key={`${direction}-${key}`}>
          <PgIcon name={direction === "added" ? "mdi-plus-circle-outline" : "mdi-minus-circle-outline"} size={16} />
          <div class="pg-auth-diff__title">
            {found?.item.title || key}
            <div class="pg-auth-diff__desc">{found?.item.description || (direction === "added" ? "Granted" : "Revoked")}</div>
          </div>
        </div>
      );
    };

    return () => (
      <div class="pg-auth-diff">
        {props.title ? <div class="pg-auth-diff__head" style={{ border: 0, padding: "0 0 4px", background: "transparent" }}>{props.title}</div> : null}
        {props.affectedUserCount ? (
          <div class="pg-auth-diff__banner">
            <PgIcon name="mdi-account-group-outline" size={16} /> Approving this change updates effective authorities for{" "}
            <strong>{props.affectedUserCount}</strong> active user{props.affectedUserCount === 1 ? "" : "s"}.
          </div>
        ) : null}
        {(props.sodWarnings || []).map((warning: PgSodWarning) => (
          <div key={warning.code} class={["pg-auth-sod", warning.severity === "danger" ? "is-danger" : "is-warning"]}>
            <PgIcon name={warning.severity === "danger" ? "mdi-alert-octagon-outline" : "mdi-alert-outline"} size={18} />
            <div>
              <strong>{warning.title}</strong>
              <p>{warning.description}</p>
            </div>
          </div>
        ))}

        {rolesAdded.value.length > 0 || rolesRemoved.value.length > 0 ? (
          <div class="pg-auth-diff__section">
            <div class="pg-auth-diff__head"><span>Assigned roles</span><span>{rolesAdded.value.length + rolesRemoved.value.length}</span></div>
            <div class="pg-auth-diff__body">
              {rolesAdded.value.map((role) => row(role, "added"))}
              {rolesRemoved.value.map((role) => row(role, "removed"))}
            </div>
          </div>
        ) : null}

        {added.value.length > 0 ? (
          <div class="pg-auth-diff__section">
            <div class="pg-auth-diff__head"><span>Authorities granted</span><span>+{added.value.length}</span></div>
            <div class="pg-auth-diff__body">
              {grouped(added.value).map(({ group, keys }) => (
                <div key={`add-${group.id}`}>
                  <div class="pg-auth-diff__row" style={{ background: "var(--pg-bg-surface-subtle)" }}>
                    <PgIcon name={group.icon} size={15} />
                    <div class="pg-auth-diff__title">{group.title}</div>
                  </div>
                  {keys.map((key) => row(key, "added"))}
                </div>
              ))}
            </div>
          </div>
        ) : null}

        {removed.value.length > 0 ? (
          <div class="pg-auth-diff__section">
            <div class="pg-auth-diff__head"><span>Authorities revoked</span><span>−{removed.value.length}</span></div>
            <div class="pg-auth-diff__body">
              {grouped(removed.value).map(({ group, keys }) => (
                <div key={`rem-${group.id}`}>
                  <div class="pg-auth-diff__row" style={{ background: "var(--pg-bg-surface-subtle)" }}>
                    <PgIcon name={group.icon} size={15} />
                    <div class="pg-auth-diff__title">{group.title}</div>
                  </div>
                  {keys.map((key) => row(key, "removed"))}
                </div>
              ))}
            </div>
          </div>
        ) : null}

        {deniedAdded.value.length > 0 || deniedRemoved.value.length > 0 ? (
          <div class="pg-auth-diff__section">
            <div class="pg-auth-diff__head"><span>Direct override changes</span><span>{deniedAdded.value.length + deniedRemoved.value.length}</span></div>
            <div class="pg-auth-diff__body">
              {deniedAdded.value.map((key: string) => row(key, "removed"))}
              {deniedRemoved.value.map((key: string) => row(key, "added"))}
            </div>
          </div>
        ) : null}

        {governance.value.length > 0 ? (
          <div class="pg-auth-diff__section">
            <div class="pg-auth-diff__head"><span>Governance &amp; track</span><span>{governance.value.length}</span></div>
            <div class="pg-auth-diff__governance">
              {governance.value.map(([key, value]) => (
                <div class="pg-auth-diff__gov-row" key={key}>
                  <span>{humanize(key)}</span>
                  <strong>{formatValue(value)}</strong>
                </div>
              ))}
            </div>
          </div>
        ) : null}

        {!hasAnyChange.value ? <div class="pg-auth-diff__empty">No authority or governance changes in this request.</div> : null}
      </div>
    );
  },
  {
    props: {
      catalog: { type: Array, default: () => [] },
      beforeAuthorities: { type: Array, default: () => [] },
      afterAuthorities: { type: Array, default: () => [] },
      beforeDenied: { type: Array, default: () => [] },
      afterDenied: { type: Array, default: () => [] },
      rolesBefore: { type: Array, default: () => [] },
      rolesAfter: { type: Array, default: () => [] },
      governanceChanges: { type: Object, default: () => ({}) },
      affectedUserCount: { type: Number, default: 0 },
      sodWarnings: { type: Array, default: () => [] },
      title: { type: String, default: "" },
    },
    rerender: true,
  },
);

const humanize = (key: string) =>
  key
    .replace(/([A-Z])/g, " $1")
    .replace(/^./, (value) => value.toUpperCase())
    .trim();

const formatValue = (value: unknown): string => {
  if (typeof value === "boolean") return value ? "Yes" : "No";
  if (value === null || value === undefined) return "—";
  if (typeof value === "object") return JSON.stringify(value);
  return String(value);
};

export default PgAuthorityDiff;
