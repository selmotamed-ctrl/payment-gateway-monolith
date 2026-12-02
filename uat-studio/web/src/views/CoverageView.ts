import {
  esc,
  type PortalId,
  type RunProgress,
  type StepVerdict,
  type UatCatalog,
} from "../api.ts";
import { rustParityBadge, t, type Locale } from "../i18n.ts";

export type CoverageTab =
  | "workers"
  | "routes"
  | "transcripts"
  | "safeguards"
  | "bugs"
  | "evolution"
  | "parity";

export interface CoverageViewParams {
  catalog: UatCatalog;
  progress: RunProgress;
  activeTab: CoverageTab;
  searchQuery: string;
  portalFilter: PortalId | "ALL";
  locale: Locale;
}

function aggregateStepCoverageBadge(stepIds: string[], progress: RunProgress): string {
  if (stepIds.length === 0) {
    return `<span class="pill pill-muted">UNMAPPED</span>`;
  }
  const verdicts: StepVerdict[] = stepIds.map((id) => progress.steps[id]?.verdict ?? "NOT_STARTED");
  if (verdicts.some((v) => v === "FAILED")) {
    return `<span class="pill pill-fail">FAIL</span>`;
  }
  if (verdicts.some((v) => v === "BLOCKED")) {
    return `<span class="pill pill-warn">BLOCKED</span>`;
  }
  if (verdicts.every((v) => v === "RUST_501_EXPECTED")) {
    return `<span class="pill pill-rust">RUST 501</span>`;
  }
  if (verdicts.every((v) => v === "PASSED" || v === "RUST_501_EXPECTED" || v === "SKIPPED")) {
    return `<span class="pill pill-pass">PASS (${stepIds.length}/${stepIds.length})</span>`;
  }
  const passed = verdicts.filter((v) => v === "PASSED" || v === "RUST_501_EXPECTED").length;
  if (passed > 0 || verdicts.some((v) => v === "IN_PROGRESS")) {
    return `<span class="pill pill-accent">IN PROGRESS (${passed}/${stepIds.length})</span>`;
  }
  return `<span class="pill pill-muted">PENDING (0/${stepIds.length})</span>`;
}

function renderStepLinks(stepIds: string[]): string {
  if (stepIds.length === 0) return `<span style="color: var(--text-muted);">—</span>`;
  return `<div class="chip-row">
    ${stepIds
      .map(
        (sid) =>
          `<button class="btn btn-xs btn-ghost mono" data-action="open-step" data-step-id="${esc(sid)}">${esc(sid)} ↗</button>`,
      )
      .join("")}
  </div>`;
}

function renderDataActionLinks(actionIds: string[]): string {
  if (actionIds.length === 0) return `<span style="color: var(--text-muted);">—</span>`;
  return `<div class="chip-row">
    ${actionIds
      .map(
        (aid) =>
          `<button class="btn btn-xs btn-ghost mono" data-action="open-data-action-modal" data-action-id="${esc(aid)}">${esc(aid)} ↗</button>`,
      )
      .join("")}
  </div>`;
}

export function renderCoverageView(params: CoverageViewParams): string {
  const { catalog, progress, activeTab, searchQuery, portalFilter, locale } = params;
  const q = searchQuery.trim().toLowerCase();

  const tabs: Array<{ id: CoverageTab; label: string; count: number }> = [
    { id: "workers", label: t(locale, "tabWorkers"), count: catalog.workers.length },
    { id: "routes", label: t(locale, "tabRoutes"), count: catalog.portalRoutes.length },
    { id: "transcripts", label: t(locale, "tabTranscripts"), count: catalog.transcripts.length },
    { id: "safeguards", label: t(locale, "tabSafeguards"), count: catalog.safeguards.length },
    { id: "bugs", label: t(locale, "tabBugs"), count: catalog.knownBugs.length },
    { id: "evolution", label: t(locale, "tabEvolution"), count: catalog.evolution.length },
    { id: "parity", label: t(locale, "tabRustParity"), count: catalog.rustDeviations.length },
  ];

  let extraToolbarHtml = "";
  let tableHtml = "";

  if (activeTab === "workers") {
    const rows = catalog.workers.filter((w) => {
      if (!q) return true;
      return (
        w.name.toLowerCase().includes(q) ||
        w.layer.toLowerCase().includes(q) ||
        w.purpose.toLowerCase().includes(q) ||
        w.cadence.toLowerCase().includes(q) ||
        w.stepIds.some((id) => id.toLowerCase().includes(q))
      );
    });
    tableHtml = `
      <table class="data-table">
        <thead>
          <tr>
            <th>Worker / Loop</th>
            <th>Layer</th>
            <th>Cadence</th>
            <th>Singleton</th>
            <th>Rust Status</th>
            <th>Run Status</th>
            <th>Purpose</th>
            <th>Story Steps</th>
          </tr>
        </thead>
        <tbody>
          ${
            rows.length === 0
              ? `<tr><td colspan="8" style="text-align: center; padding: 24px;">No matching workers.</td></tr>`
              : rows
                  .map((w) => {
                    const rustCls =
                      w.rustStatus === "PORTED"
                        ? "pill-pass"
                        : w.rustStatus === "PARTIAL_DEVIATION"
                          ? "pill-warn"
                          : "pill-muted";
                    return `
                      <tr>
                        <td class="mono" style="font-weight: 700; color: var(--text);">${esc(w.name)}</td>
                        <td><span class="pill pill-info mono">${esc(w.layer)}</span></td>
                        <td class="mono">${esc(w.cadence)}</td>
                        <td>${w.singleton ? `<span class="pill pill-accent">Singleton</span>` : `<span class="pill pill-muted">Multi</span>`}</td>
                        <td><span class="pill ${rustCls} mono">${esc(w.rustStatus)}</span></td>
                        <td>${aggregateStepCoverageBadge(w.stepIds, progress)}</td>
                        <td>${esc(w.purpose)}</td>
                        <td>${renderStepLinks(w.stepIds)}</td>
                      </tr>
                    `;
                  })
                  .join("")
          }
        </tbody>
      </table>
    `;
  } else if (activeTab === "routes") {
    const portals: Array<PortalId | "ALL"> = [
      "ALL",
      "admin-front",
      "merchant-front",
      "checkout-front",
      "fake-rails-front",
      "companion-app",
    ];
    extraToolbarHtml = `
      <div class="chip-row" style="margin-bottom: 12px;">
        ${portals
          .map((p) => {
            const cnt =
              p === "ALL"
                ? catalog.portalRoutes.length
                : catalog.portalRoutes.filter((r) => r.portal === p).length;
            return `<button class="tab-pill ${portalFilter === p ? "active" : ""}" data-action="coverage-portal-filter" data-portal="${p}">${esc(p)} (${cnt})</button>`;
          })
          .join("")}
      </div>
    `;
    const rows = catalog.portalRoutes.filter((r) => {
      if (portalFilter !== "ALL" && r.portal !== portalFilter) return false;
      if (!q) return true;
      return (
        r.route.toLowerCase().includes(q) ||
        r.screenName.toLowerCase().includes(q) ||
        r.portal.toLowerCase().includes(q) ||
        r.stepIds.some((id) => id.toLowerCase().includes(q))
      );
    });
    tableHtml = `
      <table class="data-table">
        <thead>
          <tr>
            <th>Portal</th>
            <th>Route Path</th>
            <th>Screen Name</th>
            <th>Run Coverage</th>
            <th>Story Steps</th>
          </tr>
        </thead>
        <tbody>
          ${
            rows.length === 0
              ? `<tr><td colspan="5" style="text-align: center; padding: 24px;">No matching routes.</td></tr>`
              : rows
                  .map(
                    (r) => `
                  <tr>
                    <td><span class="pill pill-accent mono">${esc(r.portal)}</span></td>
                    <td class="mono" style="color: var(--text); font-weight: 600;">${esc(r.route)}</td>
                    <td>${esc(r.screenName)}</td>
                    <td>${aggregateStepCoverageBadge(r.stepIds, progress)}</td>
                    <td>${renderStepLinks(r.stepIds)}</td>
                  </tr>
                `,
                  )
                  .join("")
          }
        </tbody>
      </table>
    `;
  } else if (activeTab === "transcripts") {
    const rows = catalog.transcripts.filter((tr) => {
      if (!q) return true;
      return (
        tr.id.toLowerCase().includes(q) ||
        tr.filenameOrCode.toLowerCase().includes(q) ||
        tr.category.toLowerCase().includes(q) ||
        tr.description.toLowerCase().includes(q)
      );
    });
    tableHtml = `
      <table class="data-table">
        <thead>
          <tr>
            <th>ID</th>
            <th>Category</th>
            <th>Filename / Schema Code</th>
            <th>Deviation Status</th>
            <th>Run Status</th>
            <th>Description</th>
            <th>Story Steps</th>
          </tr>
        </thead>
        <tbody>
          ${
            rows.length === 0
              ? `<tr><td colspan="7" style="text-align: center; padding: 24px;">No matching transcripts or schemas.</td></tr>`
              : rows
                  .map((tr) => {
                    const rp = rustParityBadge(tr.rustParity);
                    return `
                      <tr>
                        <td class="mono" style="font-weight: 700; color: var(--text);">${esc(tr.id)}</td>
                        <td><span class="pill pill-info mono">${esc(tr.category)}</span></td>
                        <td class="mono">${esc(tr.filenameOrCode)}</td>
                        <td><span class="pill ${rp.cls}">${esc(rp.label)}</span></td>
                        <td>${aggregateStepCoverageBadge(tr.stepIds, progress)}</td>
                        <td>${esc(tr.description)}</td>
                        <td>${renderStepLinks(tr.stepIds)}</td>
                      </tr>
                    `;
                  })
                  .join("")
          }
        </tbody>
      </table>
    `;
  } else if (activeTab === "safeguards") {
    const rows = catalog.safeguards.filter((sg) => {
      if (!q) return true;
      return (
        sg.cardId.toLowerCase().includes(q) ||
        sg.actionName.toLowerCase().includes(q) ||
        sg.stepIds.some((id) => id.toLowerCase().includes(q))
      );
    });
    tableHtml = `
      <table class="data-table">
        <thead>
          <tr>
            <th>Card ID</th>
            <th>Guarded Action Name</th>
            <th>Wired in UI</th>
            <th>Run Status</th>
            <th>Story Steps</th>
          </tr>
        </thead>
        <tbody>
          ${
            rows.length === 0
              ? `<tr><td colspan="5" style="text-align: center; padding: 24px;">No matching safeguard cards.</td></tr>`
              : rows
                  .map(
                    (sg) => `
                  <tr>
                    <td class="mono" style="font-weight: 700; color: var(--text);">${esc(sg.cardId)}</td>
                    <td>${esc(sg.actionName)}</td>
                    <td>${sg.wiredInUi ? `<span class="pill pill-pass">Wired in UI</span>` : `<span class="pill pill-warn">API / Catalog Only</span>`}</td>
                    <td>${aggregateStepCoverageBadge(sg.stepIds, progress)}</td>
                    <td>${renderStepLinks(sg.stepIds)}</td>
                  </tr>
                `,
                  )
                  .join("")
          }
        </tbody>
      </table>
    `;
  } else if (activeTab === "bugs") {
    const rows = catalog.knownBugs.filter((b) => {
      if (!q) return true;
      return (
        b.id.toLowerCase().includes(q) ||
        b.area.toLowerCase().includes(q) ||
        b.summary.toLowerCase().includes(q) ||
        b.affectsStacks.toLowerCase().includes(q)
      );
    });
    tableHtml = `
      <table class="data-table">
        <thead>
          <tr>
            <th>Bug ID</th>
            <th>Severity</th>
            <th>Area</th>
            <th>Stacks</th>
            <th>Run Status</th>
            <th>Verified Summary</th>
            <th>Story Steps</th>
          </tr>
        </thead>
        <tbody>
          ${
            rows.length === 0
              ? `<tr><td colspan="7" style="text-align: center; padding: 24px;">No matching known bugs.</td></tr>`
              : rows
                  .map((b) => {
                    const sevCls =
                      b.severity === "HIGH" ? "pill-fail" : b.severity === "MEDIUM" ? "pill-warn" : "pill-muted";
                    return `
                      <tr>
                        <td class="mono" style="font-weight: 700; color: var(--text);">${esc(b.id)}</td>
                        <td><span class="pill ${sevCls}">${esc(b.severity)}</span></td>
                        <td>${esc(b.area)}</td>
                        <td><span class="pill pill-info mono">${esc(b.affectsStacks)}</span></td>
                        <td>${aggregateStepCoverageBadge(b.stepIds, progress)}</td>
                        <td>${esc(b.summary)}</td>
                        <td>${renderStepLinks(b.stepIds)}</td>
                      </tr>
                    `;
                  })
                  .join("")
          }
        </tbody>
      </table>
    `;
  } else if (activeTab === "evolution") {
    const rows = catalog.evolution.filter((f) => {
      if (!q) return true;
      return (
        f.id.toLowerCase().includes(q) ||
        f.feature.toLowerCase().includes(q) ||
        f.surfaces.some((s) => s.toLowerCase().includes(q)) ||
        f.apis.some((a) => a.toLowerCase().includes(q)) ||
        f.verification.toLowerCase().includes(q) ||
        f.stepIds.some((id) => id.toLowerCase().includes(q))
      );
    });
    tableHtml = `
      <table class="data-table">
        <thead>
          <tr>
            <th>ID</th>
            <th>Evolution v2 Feature</th>
            <th>Surfaces</th>
            <th>APIs</th>
            <th>Verification</th>
            <th>Run Status</th>
            <th>Story Steps</th>
            <th>Data Lab</th>
          </tr>
        </thead>
        <tbody>
          ${
            rows.length === 0
              ? `<tr><td colspan="8" style="text-align: center; padding: 24px;">No matching Evolution features.</td></tr>`
              : rows
                  .map(
                    (f) => `
                  <tr>
                    <td class="mono" style="font-weight: 700; color: var(--text);">${esc(f.id)}</td>
                    <td style="font-weight: 600;">${esc(f.feature)}</td>
                    <td>${f.surfaces.map((s) => `<div><span class="pill pill-muted">${esc(s)}</span></div>`).join("")}</td>
                    <td class="mono" style="font-size: 11.5px;">${f.apis.map((a) => `<div>${esc(a)}</div>`).join("")}</td>
                    <td class="mono" style="font-size: 11.5px;">${esc(f.verification)}</td>
                    <td>${aggregateStepCoverageBadge(f.stepIds, progress)}</td>
                    <td>${renderStepLinks(f.stepIds)}</td>
                    <td>${renderDataActionLinks(f.dataActionIds)}</td>
                  </tr>
                `,
                  )
                  .join("")
          }
        </tbody>
      </table>
    `;
  } else {
    const rows = catalog.rustDeviations.filter((d) => {
      if (!q) return true;
      return (
        d.id.toLowerCase().includes(q) ||
        d.surface.toLowerCase().includes(q) ||
        d.summary.toLowerCase().includes(q) ||
        d.category.toLowerCase().includes(q)
      );
    });
    tableHtml = `
      <table class="data-table">
        <thead>
          <tr>
            <th>ID</th>
            <th>Category</th>
            <th>Surface</th>
            <th>Run Status</th>
            <th>Deviation Detail</th>
            <th>Story Steps</th>
          </tr>
        </thead>
        <tbody>
          ${
            rows.length === 0
              ? `<tr><td colspan="6" style="text-align: center; padding: 24px;">No matching deviation entries.</td></tr>`
              : rows
                  .map(
                    (d) => `
                  <tr>
                    <td class="mono" style="font-weight: 700; color: var(--text);">${esc(d.id)}</td>
                    <td><span class="pill ${d.category === "RUST_501" ? "pill-rust" : "pill-warn"} mono">${esc(d.category)}</span></td>
                    <td class="mono">${esc(d.surface)}</td>
                    <td>${aggregateStepCoverageBadge(d.stepIds, progress)}</td>
                    <td>${esc(d.summary)}</td>
                    <td>${renderStepLinks(d.stepIds)}</td>
                  </tr>
                `,
                  )
                  .join("")
          }
        </tbody>
      </table>
    `;
  }

  return `
    <div class="dashboard-stack">
      <section class="card">
        <div class="section-head">
          <div>
            <h2 class="section-title">🧭 ${esc(t(locale, "coverageTitle"))}</h2>
            <p class="section-sub">Inspect every background worker, portal route, AI/report transcript, safeguard card, known bug, Evolution v2 feature, and accepted Rust deviation mapped to live story steps.</p>
          </div>
          <div style="min-width: 280px;">
            <input
              type="search"
              class="input"
              placeholder="${esc(t(locale, "coverageSearch"))}"
              value="${esc(searchQuery)}"
              data-action="coverage-search"
            />
          </div>
        </div>

        <div class="tabs-bar">
          ${tabs
            .map(
              (tab) => `
            <button
              class="tab-pill ${activeTab === tab.id ? "active" : ""}"
              data-action="coverage-tab"
              data-tab="${tab.id}"
            >
              ${esc(tab.label)} <span class="mono">(${tab.count})</span>
            </button>
          `,
            )
            .join("")}
        </div>

        ${extraToolbarHtml}

        <div class="table-wrap">
          ${tableHtml}
        </div>
      </section>
    </div>
  `;
}
