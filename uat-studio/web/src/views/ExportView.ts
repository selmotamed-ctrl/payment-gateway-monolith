import {
  esc,
  exportDefectsCsvUrl,
  exportJsonUrl,
  exportMarkdownUrl,
  type ComparisonCategory,
  type RunComparison,
  type UatRun,
} from "../api.ts";
import { rustParityBadge, t, verdictLabel, verdictPillClass, type Locale } from "../i18n.ts";

export interface ExportViewParams {
  runs: UatRun[];
  activeRun: UatRun;
  compareRunAId: string;
  compareRunBId: string;
  comparison: RunComparison | null;
  comparing: boolean;
  diffFilter: ComparisonCategory | "ALL" | "DIFF_ONLY";
  locale: Locale;
}

function categoryBadge(cat: ComparisonCategory): string {
  switch (cat) {
    case "MATCHING_PASS":
      return `<span class="pill pill-pass">Matching Pass</span>`;
    case "REGRESSION_IN_B":
      return `<span class="pill pill-fail">Regression in B</span>`;
    case "IMPROVEMENT_IN_B":
      return `<span class="pill pill-accent">Improved in B</span>`;
    case "EXPECTED_RUST_501":
      return `<span class="pill pill-rust">501 Boundary</span>`;
    case "KNOWN_DEVIATION":
      return `<span class="pill pill-warn">Known Deviation</span>`;
    case "MISMATCH":
      return `<span class="pill pill-fail">Mismatch</span>`;
    default:
      return `<span class="pill pill-muted">Pending</span>`;
  }
}

export function renderExportView(params: ExportViewParams): string {
  const {
    runs,
    activeRun,
    compareRunAId,
    compareRunBId,
    comparison,
    comparing,
    diffFilter,
    locale,
  } = params;

  const mdUrl = exportMarkdownUrl(
    activeRun.id,
    compareRunBId && compareRunBId !== activeRun.id ? compareRunBId : undefined,
  );
  const jsonUrl = exportJsonUrl(activeRun.id);
  const csvUrl = exportDefectsCsvUrl(activeRun.id);

  const filteredRows = comparison
    ? comparison.rows.filter((r) => {
        if (diffFilter === "ALL") return true;
        if (diffFilter === "DIFF_ONLY") {
          return r.verdictA !== r.verdictB || r.category === "REGRESSION_IN_B" || r.category === "MISMATCH";
        }
        return r.category === diffFilter;
      })
    : [];

  return `
    <div class="dashboard-stack">
      <!-- Baseline vs Candidate Run Comparator -->
      <section class="card">
        <div class="section-head">
          <div>
            <h2 class="section-title">⚖ ${esc(t(locale, "parityComparator"))}</h2>
            <p class="section-sub">Compare any two UAT runs (for example, a LOCAL baseline vs a STAGING release candidate of the Rust/ntex stack) step-by-step to spot regressions, fixes, and expected 501 boundaries.</p>
          </div>
        </div>

        <div class="field-grid" style="align-items: end; margin-bottom: 16px;">
          <div>
            <label class="field-label" for="compare-run-a">Baseline Run A (e.g. LOCAL)</label>
            <select id="compare-run-a" class="select" data-action="compare-select-a">
              ${runs
                .map(
                  (r) =>
                    `<option value="${esc(r.id)}" ${compareRunAId === r.id ? "selected" : ""}>[${esc(r.stackProfile)}] ${esc(r.name)} (${esc(r.testerName)})</option>`,
                )
                .join("")}
            </select>
          </div>
          <div>
            <label class="field-label" for="compare-run-b">Candidate Run B (e.g. STAGING)</label>
            <select id="compare-run-b" class="select" data-action="compare-select-b">
              ${runs
                .map(
                  (r) =>
                    `<option value="${esc(r.id)}" ${compareRunBId === r.id ? "selected" : ""}>[${esc(r.stackProfile)}] ${esc(r.name)} (${esc(r.testerName)})</option>`,
                )
                .join("")}
            </select>
          </div>
          <div>
            <button
              class="btn btn-primary"
              style="width: 100%;"
              data-action="run-compare"
              ${comparing || runs.length < 1 ? "disabled" : ""}
            >
              ${comparing ? "⟳ Comparing…" : `⚡ ${esc(t(locale, "compareRuns"))}`}
            </button>
          </div>
        </div>

        ${
          comparison
            ? `
          <div class="kpi-grid" style="margin-bottom: 16px;">
            <div class="kpi-card">
              <div class="kpi-value" style="color: var(--pass);">${comparison.summary.matchingPass}</div>
              <div class="kpi-label">Matching Passes</div>
            </div>
            <div class="kpi-card">
              <div class="kpi-value" style="color: var(--fail);">${comparison.summary.regressionsInB}</div>
              <div class="kpi-label">Regressions in B</div>
            </div>
            <div class="kpi-card">
              <div class="kpi-value" style="color: var(--rust501);">${comparison.summary.expectedRust501}</div>
              <div class="kpi-label">501 Boundaries</div>
            </div>
            <div class="kpi-card">
              <div class="kpi-value" style="color: var(--warn);">${comparison.summary.knownDeviations}</div>
              <div class="kpi-label">Known Deviations</div>
            </div>
            <div class="kpi-card">
              <div class="kpi-value" style="color: var(--fail);">${comparison.summary.mismatches}</div>
              <div class="kpi-label">Mismatches</div>
            </div>
            <div class="kpi-card">
              <div class="kpi-value" style="color: var(--accent);">${comparison.summary.improvementsInB}</div>
              <div class="kpi-label">Improvements in B</div>
            </div>
          </div>

          <div class="tabs-bar">
            ${(
              [
                ["ALL", `All (${comparison.rows.length})`],
                ["DIFF_ONLY", "Differences Only"],
                ["REGRESSION_IN_B", `Regressions (${comparison.summary.regressionsInB})`],
                ["MISMATCH", `Mismatches (${comparison.summary.mismatches})`],
                ["EXPECTED_RUST_501", `501 Boundary (${comparison.summary.expectedRust501})`],
                ["KNOWN_DEVIATION", `Deviations (${comparison.summary.knownDeviations})`],
                ["MATCHING_PASS", `Matching Pass (${comparison.summary.matchingPass})`],
              ] as Array<[ComparisonCategory | "ALL" | "DIFF_ONLY", string]>
            )
              .map(
                ([key, label]) =>
                  `<button class="tab-pill ${diffFilter === key ? "active" : ""}" data-action="compare-filter" data-filter="${key}">${esc(label)}</button>`,
              )
              .join("")}
          </div>

          <div class="table-wrap">
            <table class="data-table">
              <thead>
                <tr>
                  <th>Act / Step</th>
                  <th>Deviation Status</th>
                  <th>Run A (${esc(comparison.runA.stackProfile)})</th>
                  <th>Run B (${esc(comparison.runB.stackProfile)})</th>
                  <th>Classification</th>
                  <th>Jump</th>
                </tr>
              </thead>
              <tbody>
                ${
                  filteredRows.length === 0
                    ? `<tr><td colspan="6" style="text-align: center; padding: 24px;">No rows match this filter.</td></tr>`
                    : filteredRows
                        .map((row) => {
                          const rp = rustParityBadge(row.rustParityStatus);
                          return `
                            <tr>
                              <td>
                                <div class="mono" style="font-size: 11px; color: var(--accent);">Act ${String(row.actNumber).padStart(2, "0")} · ${esc(row.stepId)}</div>
                                <div style="font-weight: 600; color: var(--text);">${esc(row.stepTitle)}</div>
                              </td>
                              <td><span class="pill ${rp.cls}">${esc(rp.label)}</span></td>
                              <td><span class="pill ${verdictPillClass(row.verdictA)}">${esc(verdictLabel(row.verdictA))}</span></td>
                              <td><span class="pill ${verdictPillClass(row.verdictB)}">${esc(verdictLabel(row.verdictB))}</span></td>
                              <td>${categoryBadge(row.category)}</td>
                              <td>
                                <button class="btn btn-xs btn-ghost mono" data-action="open-step" data-step-id="${esc(row.stepId)}">Open ↗</button>
                              </td>
                            </tr>
                          `;
                        })
                        .join("")
                }
              </tbody>
            </table>
          </div>
        `
            : `<div class="empty-state">Select Baseline Run A and Candidate Run B above, then click <strong>Compare Runs</strong> to inspect the full comparison.</div>`
        }
      </section>

      <!-- Exports & Snapshot Backup/Restore -->
      <section class="card">
        <div class="section-head">
          <div>
            <h2 class="section-title">📦 ${esc(t(locale, "exportsAndBackup"))}</h2>
            <p class="section-sub">Active Run: <strong>${esc(activeRun.name)}</strong> (<code class="mono">${esc(activeRun.stackProfile)}</code>)</p>
          </div>
        </div>

        <div class="actions-grid">
          <div class="card-subtle" style="display: flex; flex-direction: column; gap: 10px;">
            <div style="font-weight: 700; font-size: 14px;">📝 Markdown Sign-Off Report</div>
            <p style="margin: 0; font-size: 12.5px; color: var(--text-muted);">
              Generates an executive QA sign-off report with Act progress, verdict breakdown, defects, and optional Run B comparison.
            </p>
            <div style="margin-top: auto;">
              <a class="btn btn-primary btn-sm" href="${esc(mdUrl)}" download>
                ⬇ ${esc(t(locale, "downloadMarkdown"))}
              </a>
            </div>
          </div>

          <div class="card-subtle" style="display: flex; flex-direction: column; gap: 10px;">
            <div style="font-weight: 700; font-size: 14px;">💾 JSON Run Backup</div>
            <p style="margin: 0; font-size: 12.5px; color: var(--text-muted);">
              Full portable snapshot of this run's metadata, service URLs, verdicts, sub-check states, notes, and logged defects.
            </p>
            <div style="margin-top: auto;">
              <a class="btn btn-sm" href="${esc(jsonUrl)}" download>
                ⬇ ${esc(t(locale, "downloadJson"))}
              </a>
            </div>
          </div>

          <div class="card-subtle" style="display: flex; flex-direction: column; gap: 10px;">
            <div style="font-weight: 700; font-size: 14px;">🐞 Defects Register (CSV)</div>
            <p style="margin: 0; font-size: 12.5px; color: var(--text-muted);">
              Spreadsheet-ready CSV export of all defects logged in this run for Jira/Linear triage or release review.
            </p>
            <div style="margin-top: auto;">
              <a class="btn btn-sm" href="${esc(csvUrl)}" download>
                ⬇ ${esc(t(locale, "downloadCsv"))}
              </a>
            </div>
          </div>

          <div class="card-subtle" style="display: flex; flex-direction: column; gap: 10px;">
            <div style="font-weight: 700; font-size: 14px;">📥 Import JSON Run Snapshot</div>
            <p style="margin: 0; font-size: 12.5px; color: var(--text-muted);">
              Restore a previously exported UAT Studio JSON backup into SQLite as a new active run immediately.
            </p>
            <div style="margin-top: auto;">
              <label class="btn btn-sm" style="cursor: pointer;">
                ⬆ ${esc(t(locale, "importSnapshot"))}
                <input type="file" accept="application/json,.json" style="display: none;" data-action="import-snapshot-file" />
              </label>
            </div>
          </div>
        </div>
      </section>
    </div>
  `;
}
