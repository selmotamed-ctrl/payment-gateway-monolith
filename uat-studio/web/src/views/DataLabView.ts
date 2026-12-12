import {
  esc,
  formatRichText,
  type DataActionCategory,
  type DataActionLog,
  type UatCatalog,
} from "../api.ts";
import { formatTimeAgo, t, type Locale } from "../i18n.ts";

export interface DataLabViewParams {
  catalog: UatCatalog;
  activeCategory: DataActionCategory | "ALL";
  paramDrafts: Record<string, Record<string, string>>;
  consoleOutput: {
    title: string;
    mode: "DRY_RUN" | "EXECUTE";
    ok: boolean;
    content: string;
    durationMs?: number;
  } | null;
  runningActionId: string | null;
  actionLogs: DataActionLog[];
  locale: Locale;
}

const DEFAULT_APPEND_ONLY_TABLES = [
  "journal_entries",
  "journal_lines",
  "audit_log",
  "audit_chain_anchors",
  "operator_case_events",
  "gl_shard_repairs",
  "storage_objects",
  "storage_object_locks",
  "storage_object_access_logs",
  "report_execution_audit",
  "merchant_report_execution_audit",
];

const CATEGORIES: Array<{ id: DataActionCategory | "ALL"; label: string }> = [
  { id: "ALL", label: "All Actions" },
  { id: "SANDBOX_API", label: "Sandbox API" },
  { id: "FAKE_RAILS", label: "Fake Rails" },
  { id: "CLI_SEEDER", label: "CLI Seeders" },
  { id: "PG_SCOPED_RESET", label: "PG Scoped Resets" },
  { id: "VERIFICATION_GATE", label: "Verification Gates" },
];

export function renderDataLabView(params: DataLabViewParams): string {
  const { catalog, activeCategory, paramDrafts, consoleOutput, runningActionId, actionLogs, locale } = params;

  const appendOnlyTables =
    catalog.appendOnlyTables && catalog.appendOnlyTables.length > 0
      ? catalog.appendOnlyTables
      : DEFAULT_APPEND_ONLY_TABLES;

  const filteredActions =
    activeCategory === "ALL"
      ? catalog.dataActions
      : catalog.dataActions.filter((a) => a.category === activeCategory);

  const evolutionActionDocs = [
    {
      actionId: "cli-evolution-e2e",
      stepId: "act17-s01",
      title: "Evolution v2 end-to-end suite",
      detail:
        "Runs the DB-gated core-rs evolution_e2e suite: JWKS, Config Registry v1 scope resolution/rollback, workers ops, approvals, flags, policies, sandbox sync, v2 tokens and the external event feed.",
      safety:
        "Test database only (PG_TEST_DATABASE_URL / DATABASE_URL); prints SKIP when PostgreSQL is unreachable unless REQUIRE_DB_TESTS=1.",
    },
    {
      actionId: "cli-pgctl-sandbox-sync",
      stepId: "act17-s04",
      title: "LIVE → SANDBOX reference sync",
      detail:
        "Plans (default) or executes `pgctl sandbox sync`. The catalogue excludes PII, ledger, journal and audit tables; `--tables` narrows the sync.",
      safety:
        "Plan mode is read-only. Execute mode writes SANDBOX reference tables only; LIVE is read, never written. Phrase: SYNC SANDBOX REFERENCE DATA.",
    },
  ];

  const actionsHtml =
    filteredActions.length === 0
      ? `<div class="empty-state">No data actions in this category.</div>`
      : filteredActions
          .map((action) => {
            const riskCls =
              action.riskLevel === "DESTRUCTIVE"
                ? "pill-fail"
                : action.riskLevel === "MODERATE"
                  ? "pill-warn"
                  : "pill-pass";
            const draft = paramDrafts[action.id] ?? {};
            const isBusy = runningActionId === action.id;

            const paramsHtml =
              action.params && action.params.length > 0
                ? `<div style="display: grid; gap: 8px; padding-top: 6px; border-top: 1px solid var(--border);">
                    ${action.params
                      .map((p) => {
                        const val = draft[p.name] ?? p.defaultValue ?? "";
                        if (p.type === "select" && p.options) {
                          return `
                            <div>
                              <label class="field-label">${esc(p.label)}</label>
                              <select
                                class="select"
                                data-action="datalab-param"
                                data-action-id="${esc(action.id)}"
                                data-param-name="${esc(p.name)}"
                              >
                                ${p.options
                                  .map(
                                    (opt) =>
                                      `<option value="${esc(opt)}" ${val === opt ? "selected" : ""}>${esc(opt)}</option>`,
                                  )
                                  .join("")}
                              </select>
                            </div>
                          `;
                        }
                        return `
                          <div>
                            <label class="field-label">${esc(p.label)}</label>
                            <input
                              type="text"
                              class="input mono"
                              placeholder="${esc(p.placeholder ?? "")}"
                              value="${esc(val)}"
                              data-action="datalab-param"
                              data-action-id="${esc(action.id)}"
                              data-param-name="${esc(p.name)}"
                            />
                          </div>
                        `;
                      })
                      .join("")}
                  </div>`
                : "";

            return `
              <article class="action-card">
                <div class="chip-row">
                  <span class="pill ${riskCls}">${esc(action.riskLevel)}</span>
                  <span class="pill pill-info mono">${esc(action.targetPlane)}</span>
                  <span class="pill pill-muted mono">${esc(action.category)}</span>
                </div>
                <div>
                  <h3 style="margin: 0 0 4px; font-size: 14.5px; font-weight: 700;">${esc(action.title)}</h3>
                  <p style="margin: 0; font-size: 12.5px; color: var(--text-secondary);">${formatRichText(action.description)}</p>
                </div>
                <div style="font-size: 11.5px; color: var(--warn); background: var(--bg-subtle); border: 1px solid var(--border); border-radius: 6px; padding: 6px 9px;">
                  <strong>Safety &amp; Append-Only Note:</strong> ${formatRichText(action.appendOnlyNote)}
                </div>
                ${
                  action.requiresConfirmPhrase
                    ? `<div style="font-size: 11.5px; color: var(--fail);">
                        Requires confirmation phrase: <code class="mono">${esc(action.requiresConfirmPhrase)}</code>
                      </div>`
                    : ""
                }
                ${paramsHtml}
                <div style="display: flex; gap: 8px; margin-top: auto; padding-top: 8px; border-top: 1px solid var(--border);">
                  <button
                    class="btn btn-sm"
                    data-action="datalab-dry-run"
                    data-action-id="${esc(action.id)}"
                    ${isBusy ? "disabled" : ""}
                  >
                    👁 ${esc(t(locale, "dryRunPreview"))}
                  </button>
                  <button
                    class="btn btn-sm ${action.riskLevel === "DESTRUCTIVE" ? "btn-fail" : "btn-primary"}"
                    data-action="datalab-execute"
                    data-action-id="${esc(action.id)}"
                    ${isBusy ? "disabled" : ""}
                  >
                    ${isBusy ? "⟳ Running…" : `▶ ${esc(t(locale, "runAction"))}`}
                  </button>
                </div>
              </article>
            `;
          })
          .join("");

  const historyRowsHtml =
    actionLogs.length === 0
      ? `<tr><td colspan="6" style="text-align: center; padding: 24px; color: var(--text-muted);">No data action executions logged for this run yet.</td></tr>`
      : actionLogs
          .map((log) => {
            const stCls =
              log.status === "SUCCESS"
                ? "pill-pass"
                : log.status === "FAILED"
                  ? "pill-fail"
                  : "pill-info";
            const snippet = (log.summary || log.stdout || log.stderr || log.commandOrRequest || "").slice(0, 140);
            return `
              <tr>
                <td class="mono" style="white-space: nowrap;">${esc(formatTimeAgo(log.createdAt))}</td>
                <td class="mono">${esc(log.actionId)}</td>
                <td><span class="pill ${log.mode === "DRY_RUN" ? "pill-accent" : "pill-warn"} mono">${esc(log.mode)}</span></td>
                <td><span class="pill ${stCls} mono">${esc(log.status)}</span></td>
                <td class="mono">${log.durationMs !== undefined ? `${log.durationMs}ms` : "—"}</td>
                <td class="mono" style="font-size: 11.5px; max-width: 380px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;" title="${esc(log.stdout || log.summary || "")}">
                  ${esc(snippet || "—")}
                </td>
              </tr>
            `;
          })
          .join("");

  return `
    <div class="dashboard-stack">
      <!-- Append-Only Trigger Safety Banner -->
      <section class="safety-banner">
        <div style="font-weight: 700; font-size: 14px; color: var(--warn); margin-bottom: 4px;">
          🛡 ${esc(t(locale, "appendOnlyBannerTitle"))}
        </div>
        <div style="font-size: 12.5px; color: var(--text-secondary); margin-bottom: 8px;">
          PostgreSQL 18 enforces immutability via append-only triggers on <strong>${appendOnlyTables.length} protected financial & audit tables</strong>. Scoped resets never issue blind <code>TRUNCATE</code> or <code>DELETE</code> against protected ledger/audit tables without explicit sandbox scope and confirmation phrases. Always run <strong>Dry-Run Preview</strong> first.
        </div>
        <div class="chip-row">
          ${appendOnlyTables.map((tbl) => `<span class="pill pill-muted mono">${esc(tbl)}</span>`).join("")}
        </div>
      </section>

      <!-- Category Tabs + Actions Grid -->
      <section class="card">
        <div class="section-head">
          <div>
            <h2 class="section-title">🧪 ${esc(t(locale, "dataLabTitle"))}</h2>
            <p class="section-sub">Seed synthetic traffic, inject Fake Rails chaos, run scoped resets, or execute verification gates.</p>
          </div>
          <span class="pill pill-muted mono">${filteredActions.length} / ${catalog.dataActions.length} actions</span>
        </div>

        <div class="tabs-bar">
          ${CATEGORIES.map((c) => {
            const count =
              c.id === "ALL"
                ? catalog.dataActions.length
                : catalog.dataActions.filter((a) => a.category === c.id).length;
            return `
              <button
                class="tab-pill ${activeCategory === c.id ? "active" : ""}"
                data-action="datalab-category"
                data-category="${c.id}"
              >
                ${esc(c.label)} (${count})
              </button>
            `;
          }).join("")}
        </div>

        <div class="actions-grid">
          ${actionsHtml}
        </div>
      </section>

      <!-- Evolution v2 Data Lab Help -->
      <section class="card">
        <div class="section-head">
          <div>
            <h2 class="section-title">🧬 Evolution v2 Data Lab Actions</h2>
            <p class="section-sub">Runtime configuration, worker controls, sandbox reference sync, v2 tokens, event feed, statement formats and JWKS verification. Both actions are documented in Act 17.</p>
          </div>
        </div>
        <div class="actions-grid">
          ${evolutionActionDocs
            .map((doc) => {
              const action = catalog.dataActions.find((a) => a.id === doc.actionId);
              if (!action) return "";
              return `
                <article class="action-card">
                  <div class="chip-row">
                    <span class="pill pill-info mono">${esc(action.category)}</span>
                    <span class="pill pill-muted mono">${esc(action.id)}</span>
                    <span class="pill ${action.riskLevel === "MODERATE" ? "pill-warn" : "pill-pass"}">${esc(action.riskLevel)}</span>
                  </div>
                  <div>
                    <h3 style="margin: 0 0 4px; font-size: 14.5px; font-weight: 700;">${esc(doc.title)}</h3>
                    <p style="margin: 0; font-size: 12.5px; color: var(--text-secondary);">${esc(doc.detail)}</p>
                  </div>
                  <div style="font-size: 11.5px; color: var(--warn); background: var(--bg-subtle); border: 1px solid var(--border); border-radius: 6px; padding: 6px 9px;">
                    <strong>Safety:</strong> ${esc(doc.safety)}
                  </div>
                  <div style="display: flex; gap: 8px; margin-top: auto; padding-top: 8px; border-top: 1px solid var(--border);">
                    <button class="btn btn-sm" data-action="open-data-action-modal" data-action-id="${esc(doc.actionId)}">Open Action</button>
                    <button class="btn btn-sm btn-ghost" data-action="open-step" data-step-id="${esc(doc.stepId)}">Act 17 Step ↗</button>
                  </div>
                </article>
              `;
            })
            .join("")}
        </div>
      </section>

      <!-- Live Output Console -->
      <section class="card">
        <div class="section-head">
          <div>
            <h2 class="section-title">💻 ${esc(t(locale, "liveConsole"))}</h2>
            <p class="section-sub">Shows the latest Dry-Run SQL/HTTP/CLI preview or live stdout/stderr execution result.</p>
          </div>
          ${
            consoleOutput
              ? `<div class="chip-row">
                  <span class="pill ${consoleOutput.mode === "DRY_RUN" ? "pill-accent" : "pill-warn"} mono">${esc(consoleOutput.mode)}</span>
                  <span class="pill ${consoleOutput.ok ? "pill-pass" : "pill-fail"} mono">${consoleOutput.ok ? "OK" : "ERROR"}</span>
                  ${consoleOutput.durationMs !== undefined ? `<span class="pill pill-muted mono">${consoleOutput.durationMs}ms</span>` : ""}
                </div>`
              : ""
          }
        </div>
        <pre class="console-box">${esc(
          consoleOutput
            ? `[${consoleOutput.mode}] ${consoleOutput.title}\n${"─".repeat(64)}\n${consoleOutput.content}`
            : "// Select any action above and click 'Dry-Run Preview' or 'Run Action' to inspect commands and live output.",
        )}</pre>
      </section>

      <!-- Persistent Execution History -->
      <section class="card">
        <div class="section-head">
          <div>
            <h2 class="section-title">📜 ${esc(t(locale, "executionHistory"))}</h2>
            <p class="section-sub">SQLite audit trail of every dry-run and execution run against this UAT session.</p>
          </div>
          <button class="btn btn-xs" data-action="refresh-action-logs">↻ Refresh</button>
        </div>
        <div class="table-wrap">
          <table class="data-table">
            <thead>
              <tr>
                <th>Time</th>
                <th>Action ID</th>
                <th>Mode</th>
                <th>Status</th>
                <th>Duration</th>
                <th>Output / Command</th>
              </tr>
            </thead>
            <tbody>
              ${historyRowsHtml}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  `;
}
