import {
  DEFAULT_SERVICE_URLS,
  computeRunStats,
  esc,
  formatRichText,
  type ProbeReport,
  type RunProgress,
  type UatCatalog,
  type UatRun,
} from "../api.ts";
import { formatTimeAgo, t, type Locale } from "../i18n.ts";

export interface DashboardViewParams {
  catalog: UatCatalog;
  run: UatRun;
  progress: RunProgress;
  probeReport: ProbeReport | null;
  probing: boolean;
  locale: Locale;
}

export function renderDashboardView(params: DashboardViewParams): string {
  const { catalog, run, progress, probeReport, probing, locale } = params;
  const stats = computeRunStats(catalog, progress);
  const urls = { ...DEFAULT_SERVICE_URLS, ...(run.serviceUrls ?? {}) };

  // Find first unfinished step for "Continue Story" CTA
  let nextUnfinishedStepId = catalog.acts[0]?.steps[0]?.id ?? "";
  let nextUnfinishedLabel = "";
  for (const act of catalog.acts) {
    for (const step of act.steps) {
      const verdict = progress.steps[step.id]?.verdict ?? "NOT_STARTED";
      if (verdict === "NOT_STARTED" || verdict === "IN_PROGRESS" || verdict === "FAILED" || verdict === "BLOCKED") {
        nextUnfinishedStepId = step.id;
        nextUnfinishedLabel = `Act ${act.number}: ${step.title}`;
        break;
      }
    }
    if (nextUnfinishedLabel) break;
  }

  const ringRadius = 46;
  const ringCircumference = 2 * Math.PI * ringRadius;
  const ringOffset = ringCircumference * (1 - stats.stepPercent / 100);

  const stackPillCls =
    run.stackProfile === "RELEASE"
      ? "pill-rust"
      : run.stackProfile === "STAGING"
        ? "pill-warn"
        : "pill-accent";

  const portals = [
    { label: "Admin Portal", url: urls.adminFront },
    { label: "Merchant Portal", url: urls.merchantFront },
    { label: "Hosted Checkout", url: urls.checkoutFront },
    { label: "Fake Rails Tester", url: urls.fakeRailsFront },
    { label: "Maildev Inbox", url: urls.maildev },
  ].filter((p) => Boolean(p.url));

  const actCardsHtml = catalog.acts
    .map((act) => {
      let actPassed = 0;
      let actDone = 0;
      let actFailed = 0;
      let has501 = false;
      let hasDev = false;
      for (const step of act.steps) {
        const v = progress.steps[step.id]?.verdict ?? "NOT_STARTED";
        if (v === "PASSED") actPassed += 1;
        if (v === "PASSED" || v === "RUST_501_EXPECTED" || v === "SKIPPED") actDone += 1;
        if (v === "FAILED") actFailed += 1;
        if (
          step.rustParity.status === "RUST_501_DEFERRED" ||
          step.rustParity.deviationIds?.includes("RUST-501-SERVER-PDF")
        ) {
          has501 = true;
        }
        if (step.rustParity.status === "KNOWN_DEVIATION") hasDev = true;
      }
      const total = act.steps.length;
      const pct = total > 0 ? Math.round((actDone / total) * 100) : 0;
      const rustTag = has501
        ? `<span class="pill pill-rust">Has 501 Boundary</span>`
        : hasDev
          ? `<span class="pill pill-warn">Accepted Note</span>`
          : `<span class="pill pill-pass">Exact</span>`;

      const firstStepId = act.steps[0]?.id ?? "";

      return `
        <div class="act-card" data-action="open-step" data-step-id="${esc(firstStepId)}" tabindex="0" role="button">
          <div class="act-card-head">
            <div>
              <div class="act-num">ACT ${esc(String(act.number).padStart(2, "0"))} · ${esc(act.chapterTag)}</div>
              <h3 class="act-title">${esc(act.title)}</h3>
            </div>
            ${rustTag}
          </div>
          <p class="act-subtitle">${esc(act.subtitle)}</p>
          <div class="chip-row">
            ${act.personas.map((p) => `<span class="pill pill-muted">${esc(p)}</span>`).join("")}
          </div>
          <div>
            <div class="bar-stat-head">
              <span>${actDone}/${total} steps (${actPassed} pass${actFailed > 0 ? `, ${actFailed} fail` : ""})</span>
              <span class="mono">${pct}% · ~${act.estimatedMinutes}m</span>
            </div>
            <div class="progress-track slim">
              <div class="progress-fill ${actFailed > 0 ? "fail" : pct === 100 ? "pass" : "accent"}" style="width: ${pct}%"></div>
            </div>
          </div>
        </div>
      `;
    })
    .join("");

  const defectsHtml =
    progress.defects.length === 0
      ? `<div class="empty-state">${esc(t(locale, "noDefectsYet"))}</div>`
      : `<div class="list-stack">
          ${progress.defects
            .map((d) => {
              const sevCls =
                d.severity === "CRITICAL" || d.severity === "HIGH"
                  ? "pill-fail"
                  : d.severity === "MEDIUM"
                    ? "pill-warn"
                    : "pill-muted";
              const stCls =
                d.status === "VERIFIED" || d.status === "FIXED"
                  ? "pill-pass"
                  : d.status === "OPEN"
                    ? "pill-fail"
                    : "pill-accent";
              return `
                <div class="list-item">
                  <div style="min-width: 0; flex: 1;">
                    <div class="chip-row" style="margin-bottom: 4px;">
                      <span class="pill ${sevCls}">${esc(d.severity)}</span>
                      <span class="pill ${stCls}">${esc(d.status)}</span>
                      <span class="pill pill-info mono">${esc(d.stack)}</span>
                      ${d.stepId ? `<button class="btn btn-xs btn-ghost mono" data-action="open-step" data-step-id="${esc(d.stepId)}">${esc(d.stepId)} ↗</button>` : ""}
                    </div>
                    <div style="font-weight: 700; font-size: 13px;">${esc(d.title)}</div>
                    <div style="font-size: 12px; color: var(--text-muted); margin-top: 2px;">${esc(d.description)}</div>
                  </div>
                  <div style="display: flex; gap: 6px; flex-shrink: 0;">
                    <select class="select" style="width: auto; padding: 4px 8px; font-size: 11.5px;" data-action="defect-status" data-defect-id="${esc(d.id)}">
                      ${(["OPEN", "IN_PROGRESS", "FIXED", "VERIFIED", "WONT_FIX"] as const)
                        .map((st) => `<option value="${st}" ${d.status === st ? "selected" : ""}>${st}</option>`)
                        .join("")}
                    </select>
                    <button class="btn btn-xs btn-ghost" data-action="delete-defect" data-defect-id="${esc(d.id)}" title="Delete defect">✕</button>
                  </div>
                </div>
              `;
            })
            .join("")}
        </div>`;

  const knownBugsHtml =
    catalog.knownBugs.length === 0
      ? `<div class="empty-state">No known bugs cataloged.</div>`
      : `<div class="list-stack">
          ${catalog.knownBugs
            .map((b) => {
              const sevCls =
                b.severity === "HIGH" ? "pill-fail" : b.severity === "MEDIUM" ? "pill-warn" : "pill-muted";
              return `
                <div class="list-item">
                  <div style="min-width: 0; flex: 1;">
                    <div class="chip-row" style="margin-bottom: 4px;">
                      <span class="pill pill-muted mono">${esc(b.id)}</span>
                      <span class="pill ${sevCls}">${esc(b.severity)}</span>
                      <span class="pill pill-info">${esc(b.affectsStacks)}</span>
                      <span style="font-size: 11.5px; color: var(--text-muted);">${esc(b.area)}</span>
                    </div>
                    <div style="font-size: 12.5px; color: var(--text-secondary);">${formatRichText(b.summary)}</div>
                    ${
                      b.stepIds.length > 0
                        ? `<div class="chip-row" style="margin-top: 6px;">
                            ${b.stepIds
                              .map(
                                (sid) =>
                                  `<button class="btn btn-xs btn-ghost mono" data-action="open-step" data-step-id="${esc(sid)}">${esc(sid)} ↗</button>`,
                              )
                              .join("")}
                          </div>`
                        : ""
                    }
                  </div>
                </div>
              `;
            })
            .join("")}
        </div>`;

  const healthGridHtml = probeReport
    ? `
      <div style="display: flex; align-items: center; justify-content: space-between; margin-bottom: 10px; font-size: 12px; color: var(--text-muted);">
        <span>Last probed: <strong class="mono">${esc(formatTimeAgo(probeReport.probedAt))}</strong></span>
        <span class="pill ${probeReport.healthyCount === probeReport.totalCount ? "pill-pass" : "pill-warn"}">
          ${probeReport.healthyCount} / ${probeReport.totalCount} Healthy
        </span>
      </div>
      <div class="health-grid">
        ${probeReport.results
          .map(
            (r) => `
          <div class="health-card ${r.ok ? "ok" : "fail"}">
            <div class="health-card-top">
              <span class="health-name">${esc(r.name)}</span>
              <span class="pill ${r.ok ? "pill-pass" : "pill-fail"} mono">
                ${r.ok ? `${r.latencyMs}ms` : r.status ? `HTTP ${r.status}` : "DOWN"}
              </span>
            </div>
            <div class="health-url" title="${esc(r.url)}">${esc(r.url)}</div>
            ${r.detail ? `<div style="font-size: 11px; color: var(--text-muted);">${esc(r.detail)}</div>` : ""}
          </div>
        `,
          )
          .join("")}
      </div>
    `
    : `<div class="empty-state">${esc(t(locale, "notProbedYet"))}</div>`;

  return `
    <div class="dashboard-stack">
      <!-- Executive Mastery Hero -->
      <section class="hero-card">
        <div>
          <div class="hero-top">
            <span class="pill ${stackPillCls} mono">STACK: ${esc(run.stackProfile)}</span>
            ${run.environmentLabel ? `<span class="pill pill-muted">${esc(run.environmentLabel)}</span>` : ""}
            <span class="pill pill-muted">Tester: ${esc(run.testerName)}</span>
            <span class="pill pill-muted mono">${catalog.summary.totalActs} Acts · ${stats.totalSteps} Steps · ${stats.totalChecks} Checks</span>
            <span class="pill pill-muted mono">${catalog.summary.totalRoutes} Routes · ${catalog.summary.totalDataActions} Data Actions · ${catalog.summary.totalEvolutionFeatures} Evolution</span>
          </div>
          <h1 class="hero-title">${esc(run.name)}</h1>
          <div class="hero-meta">
            <span>Run ID: <code class="mono">${esc(run.id)}</code></span>
            <span>Updated: ${esc(formatTimeAgo(run.updatedAt))}</span>
            <span>Est. Full Journey: ~${Math.round(catalog.summary.estimatedTotalMinutes / 60)}h (${catalog.summary.estimatedTotalMinutes}m)</span>
          </div>

          <div class="hero-bars">
            <div>
              <div class="bar-stat-head">
                <span>${esc(t(locale, "stepProgress"))}</span>
                <strong class="mono">${stats.completedSteps}/${stats.totalSteps} (${stats.stepPercent}%)</strong>
              </div>
              <div class="progress-track">
                <div class="progress-fill" style="width: ${stats.stepPercent}%"></div>
              </div>
            </div>
            <div>
              <div class="bar-stat-head">
                <span>${esc(t(locale, "checkProgress"))}</span>
                <strong class="mono">${stats.checkedCount}/${stats.totalChecks} (${stats.checkPercent}%)</strong>
              </div>
              <div class="progress-track">
                <div class="progress-fill pass" style="width: ${stats.checkPercent}%"></div>
              </div>
            </div>
          </div>

          <div class="verdict-strip">
            <span class="pill pill-pass">Passed: ${stats.passed}</span>
            <span class="pill pill-accent">In Progress: ${stats.inProgress}</span>
            <span class="pill pill-fail">Failed: ${stats.failed}</span>
            <span class="pill pill-warn">Blocked: ${stats.blocked}</span>
            <span class="pill pill-rust">501 Boundary: ${stats.rust501}</span>
            <span class="pill pill-muted">Skipped: ${stats.skipped}</span>
            <span class="pill pill-muted">Remaining: ${stats.notStarted}</span>
          </div>

          <div class="hero-actions">
            <button class="btn btn-primary" data-action="open-step" data-step-id="${esc(nextUnfinishedStepId)}">
              ▶ ${esc(t(locale, "continueStory"))}${nextUnfinishedLabel ? ` · ${esc(nextUnfinishedLabel)}` : ""}
            </button>
            <button class="btn" data-action="open-new-run-modal">${esc(t(locale, "newRun"))}</button>
            <button class="btn" data-action="open-edit-run-modal">⚙ ${esc(t(locale, "runSettings"))}</button>
            <button class="btn btn-ghost" data-action="open-defect-modal" data-step-id="">${esc(t(locale, "logDefect"))}</button>
          </div>
        </div>

        <div class="progress-ring-wrap">
          <div class="ring-center">
            <svg class="progress-ring" viewBox="0 0 112 112">
              <circle class="ring-bg" cx="56" cy="56" r="${ringRadius}" />
              <circle
                class="ring-fg"
                cx="56"
                cy="56"
                r="${ringRadius}"
                stroke-dasharray="${ringCircumference.toFixed(1)}"
                stroke-dashoffset="${ringOffset.toFixed(1)}"
              />
            </svg>
            <div class="ring-pct">${stats.stepPercent}%</div>
          </div>
          <div style="font-size: 11.5px; color: var(--text-muted); text-align: center;">
            ${stats.passed} Passed · ${progress.defects.filter((d) => d.status === "OPEN").length} Open Defects
          </div>
        </div>
      </section>

      <!-- Newcomer 5-Minute Orientation -->
      <section class="card orientation-card">
        <details open>
          <summary class="orientation-summary">
            <div>
              <h2 class="section-title">🧭 New to This System? Start Here (5-Minute Orientation)</h2>
              <p class="section-sub">Never touched this codebase before? Read this once before opening Act 1 — everything you need to boot the stack, find passwords, and understand how the services talk.</p>
            </div>
            <span class="pill pill-accent">Quick Start</span>
          </summary>

          <div class="orientation-body">
            <div class="orientation-grid">
              <div class="card-subtle">
                <div class="orientation-heading">1. How the System Is Laid Out</div>
                <p class="brief-prose" style="margin-bottom: 8px;">
                  You never talk to the database or Core directly from a browser. Traffic always flows through three layers:
                </p>
                <div class="arch-flow mono">
                  Browser Portals (:5101–:5104)<br/>
                  &nbsp;&nbsp;↓ HTTP (/api)<br/>
                  Edge BFFs (:4101–:4103) — public/LAN front doors<br/>
                  &nbsp;&nbsp;↓ mTLS 1.3 (requires a trusted client certificate!)<br/>
                  Core Live (:4000) &amp; Core Sandbox (:4005) — sole DB owner<br/>
                  &nbsp;&nbsp;↓<br/>
                  PostgreSQL 18 (:5432) · Redis (:6379) · Fake Rails (:4104) · Maildev (:1080)
                </div>
                <p class="brief-prose" style="margin-top: 8px;">
                  <strong>Why you cannot open <code class="inline-code">https://127.0.0.1:4000/health</code> in a browser:</strong> Core enforces mutual TLS (mTLS) so only trusted Edge BFFs with a signed client certificate from <code class="inline-code">.local/certs/</code> can connect. Every CLI step in this guide gives you the exact copy-pasteable command with certificate flags.
                </p>
              </div>

              <div class="card-subtle">
                <div class="orientation-heading">2. Start the Stack &amp; Get Your Passwords</div>
                <p class="brief-prose" style="margin-bottom: 8px;">
                  Run these two commands from the repository root before starting Act 1:
                </p>
                <div class="cmd-block" style="margin-bottom: 8px;">
                  <div class="cmd-head">
                    <span>Start all services, databases, certs &amp; portals</span>
                    <button class="btn btn-xs" type="button" data-action="copy-text" data-copy="./scripts/codespaces-start.sh start full">Copy</button>
                  </div>
                  <pre class="cmd-pre">./scripts/codespaces-start.sh start full</pre>
                </div>
                <div class="cmd-block" style="margin-bottom: 8px;">
                  <div class="cmd-head">
                    <span>Print your generated dev logins &amp; passwords</span>
                    <button class="btn btn-xs" type="button" data-action="copy-text" data-copy="./scripts/codespaces-start.sh credentials">Copy</button>
                  </div>
                  <pre class="cmd-pre">./scripts/codespaces-start.sh credentials</pre>
                </div>
                <ul class="brief-list" style="font-size: 12.5px;">
                  <li><strong>Admin (Maker):</strong> <code class="inline-code">dev-admin@payment-gateway.local</code> (proposes sensitive changes)</li>
                  <li><strong>Admin (Checker):</strong> <code class="inline-code">dev-checker@payment-gateway.local</code> (second pair of eyes to approve)</li>
                  <li><strong>Merchant:</strong> <code class="inline-code">dev-merchant@payment-gateway.local</code></li>
                  <li><strong>Fake Rails UI:</strong> <code class="inline-code">tester_admin</code> (use <code class="inline-code">http://localhost:5104</code>)</li>
                  <li><strong>Emails &amp; OTP Codes:</strong> Open <strong>Maildev Inbox</strong> (<code class="inline-code">http://127.0.0.1:1080</code>) to read invite links, reset emails, and MFA codes.</li>
                </ul>
              </div>
            </div>

            <div class="orientation-concepts">
              <div class="concept-chip">
                <strong>Maker-Checker (Four-Eyes):</strong> One admin proposes a risky change (like approving a merchant or fee change), and a <em>different</em> admin must approve it. The server blocks you from approving your own request.
              </div>
              <div class="concept-chip">
                <strong>Live vs. Sandbox Planes:</strong> Sandbox (<code class="inline-code">:4005</code>) is a separate process and database so test payments (<code class="inline-code">sbx_*</code> links) can never contaminate real money on Live (<code class="inline-code">:4000</code>).
              </div>
              <div class="concept-chip">
                <strong>Fake Rails (<code class="inline-code">:4104</code> / <code class="inline-code">:5104</code>):</strong> A built-in simulator for 20 Libyan &amp; card payment rails. Use test phone <code class="inline-code">0910000001</code> for a funded payer wallet, or <code class="inline-code">0919999999</code> for an unknown payer.
              </div>
              <div class="concept-chip">
                <strong>Libyan Dinar (LYD) Precision:</strong> 1 LYD = 1,000 dirhams (3 decimal places, e.g. <code class="inline-code">125.750 LYD</code>). All money math uses exact decimals, never floating-point numbers.
              </div>
            </div>
          </div>
        </details>
      </section>

      <!-- Live Stack Health & Portal Launchers -->
      <section class="card">
        <div class="section-head">
          <div>
            <h2 class="section-title">${esc(t(locale, "liveStackHealth"))}</h2>
            <p class="section-sub">Verify Core Live/Sandbox, mTLS Edge BFFs, Fake Rails, Object Storage, Backup Daemon, Maildev, Postgres 18 & Redis.</p>
          </div>
          <button class="btn btn-primary btn-sm" data-action="probe-stack" ${probing ? "disabled" : ""}>
            ${probing ? `⟳ ${esc(t(locale, "probing"))}` : `⚡ ${esc(t(locale, "probeLiveStack"))}`}
          </button>
        </div>

        <div class="portal-launch-bar">
          ${portals
            .map(
              (p) => `
            <a class="btn btn-sm" href="${esc(p.url)}" target="_blank" rel="noopener noreferrer">
              ${esc(p.label)} ↗
            </a>
          `,
            )
            .join("")}
        </div>

        ${healthGridHtml}
      </section>

      <!-- 17-Act Story Roadmap Grid -->
      <section class="card">
        <div class="section-head">
          <div>
            <h2 class="section-title">${esc(t(locale, "storyRoadmap"))}</h2>
            <p class="section-sub">Follow Al-Noor Tech & Operations through every payment rail, governance approval, ledger invariant, worker loop, and Rust/ntex service check.</p>
          </div>
          <button class="btn btn-sm" data-action="switch-view" data-view="coverage">Explore Coverage Matrix →</button>
        </div>
        <div class="acts-grid">
          ${actCardsHtml}
        </div>
      </section>

      <!-- Defects & Known Codebase Bugs Watchlist -->
      <div class="two-col-grid">
        <section class="card">
          <div class="section-head">
            <div>
              <h2 class="section-title">${esc(t(locale, "activeDefects"))} <span class="pill pill-muted mono">${progress.defects.length}</span></h2>
              <p class="section-sub">Issues discovered during this run, persisted in SQLite.</p>
            </div>
            <button class="btn btn-sm" data-action="open-defect-modal" data-step-id="">${esc(t(locale, "logDefect"))}</button>
          </div>
          ${defectsHtml}
        </section>

        <section class="card">
          <div class="section-head">
            <div>
              <h2 class="section-title">${esc(t(locale, "knownBugsWatchlist"))} <span class="pill pill-fail mono">${catalog.knownBugs.length}</span></h2>
              <p class="section-sub">Pre-verified codebase bugs tracked across story steps.</p>
            </div>
            <button class="btn btn-sm btn-ghost" data-action="open-coverage-tab" data-tab="bugs">View All →</button>
          </div>
          ${knownBugsHtml}
        </section>
      </div>
    </div>
  `;
}
