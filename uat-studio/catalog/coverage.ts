// UAT Studio v3.2 coverage matrix.
// Every item in the UI surface manifest, plan §3 surface, and honest failure list is mapped
// to at least one canonical step in catalog/path.ts. gate-coverage-100.test.ts enforces this.
import manifestJson from "./ui-surface-manifest.json";
import { STEP_BY_ID, STEPS } from "./path.ts";
import type {
  CoverageCategory,
  CoverageItem,
  CoverageSummary,
  CoverageTab,
} from "./types.ts";

interface ManifestRoute {
  path: string;
  name: string;
  source: string;
  visibleTitle?: string | null;
  labels?: string[];
}
interface ManifestWorker {
  name: string;
  planListed: boolean;
  cadence: string;
  defaultEnabled: string;
}
interface ManifestLoop {
  planName: string;
  actualName: string;
  cadence: string;
  source: string;
}
interface ManifestDialogs {
  standaloneNamedFiles?: string[];
  wizardRoute?: string;
  wizardComponents?: string[];
  searchPalettes?: string[];
  globalDialogs?: string[];
  inlineDialogTitles?: string[];
  genericDialogs?: string[];
  inlineModalDrawerTitles?: string[];
  landingComponents?: string[];
  renderers?: string[];
  inlineOverlays?: string[];
  sharedComponents?: string[];
  simulators?: string[];
}
interface ManifestDataLabAction {
  id: string;
  title: string;
  source?: string;
}
interface ManifestRunner {
  id: string;
  title: string;
  replaces?: string;
}
interface ManifestProvider {
  code: string;
  name: string;
  railCode: string;
  manifest: string;
  collectionModes: string[];
}
interface ManifestTranscript {
  category: string;
  id: string;
  asset: string;
  current: string;
}
interface ManifestEvolution {
  tag: string;
  name: string;
  chapter: string;
  step: string;
  summary: string;
}
interface ManifestBoundary {
  id: string;
  name: string;
  status: string;
  detail: string;
}
interface ManifestOpCase {
  code: string;
  group: string;
  domain: string;
  source: string;
  subject: string;
}
interface ManifestPlatformCheck {
  id: string;
  priority: string;
  threshold: string;
  caseType: string;
}
interface Manifest {
  platformMonitorChecks: ManifestPlatformCheck[];
  goldenVectors?: { count: number; files: string[] };
  coreRoutePolicy?: { count: number; byMethod: Record<string, number>; byChannel: Record<string, number> };
  frontend: {
    routes: Record<string, ManifestRoute[]>;
  };
  companionViews: Array<{ name: string; source: string; route: string | null; kind: string }>;
  dialogs: Record<string, ManifestDialogs>;
  binaries: Array<{ name: string; kind: string; roles: string }>;
  cli: {
    pgctl: { topLevel: string[]; planGroups: Array<{ name: string; commands: string[] }>; extraTopLevel: string[] };
    "core-rs": {
      topLevel: string[];
      planGroups: Array<{ name: string; commands: string[] }>;
      extraGroups: string[];
    };
  };
  crates: string[];
  workers: { registeredWorkers: ManifestWorker[]; runtimeLoops: ManifestLoop[] };
  providers: ManifestProvider[];
  collectionModes: string[];
  evolutionCapabilities: ManifestEvolution[];
  honestBoundaries: ManifestBoundary[];
  operatorCaseDefinitions: ManifestOpCase[];
  operatorCaseKinds: string[];
  approvalSubjects: string[];
  attemptStates: string[];
  transcriptsAndCbl: ManifestTranscript[];
  dataLab: { actions: ManifestDataLabAction[] };
  verificationRunners: ManifestRunner[];
}

const manifest = manifestJson as unknown as Manifest;

export const COVERAGE_TABS: CoverageTab[] = [
  {
    id: "pages-routes",
    label: "Pages & Routes (145+)",
    shortLabel: "Pages & Routes",
    description:
      "Every routed page/view in the five frontend apps, with the real source file and visible title/labels. Actual count reflects the WP-00 audit (220 routes + 35 companion Vue views).",
    planClaim: "145+",
  },
  {
    id: "dialogs-forms",
    label: "Dialogs & Forms (35)",
    shortLabel: "Dialogs & Forms",
    description:
      "Standalone dialogs/drawers/modals, wizard steps, palettes, renderers, simulator components and named inline overlays.",
    planClaim: "35",
  },
  {
    id: "binaries",
    label: "Binaries (10 packages / 11 targets)",
    shortLabel: "Binaries",
    description:
      "All Rust binaries, including the fake-rails-load target in the fake-rails-rs package, with their roles.",
    planClaim: "10",
  },
  {
    id: "cli-groups",
    label: "CLI Groups (30 pgctl + 11 core-rs)",
    shortLabel: "CLI Groups",
    description:
      "The 22 plan groups plus the additional pgctl and core-rs clap command groups found in WP-00.",
    planClaim: "22",
  },
  {
    id: "crates",
    label: "Crates / Engines (31)",
    shortLabel: "Crates / Engines",
    description: "Every workspace Rust crate and its role in the payment gateway.",
    planClaim: "31",
  },
  {
    id: "workers-loops",
    label: "Workers & Loops (34)",
    shortLabel: "Workers & Loops",
    description:
      "29 registered background workers (including AmlMonitoringWorker, omitted from the plan) plus 5 runtime stores/loops, with PlatformMonitorWorker's 14 checks.",
    planClaim: "33",
  },
  {
    id: "providers-modes",
    label: "Providers (20) & Modes (9)",
    shortLabel: "Providers & Modes",
    description: "All 20 seeded provider contracts and all 9 exact collection modes.",
    planClaim: "20 & 9",
  },
  {
    id: "transcripts-cbl",
    label: "Transcripts & CBL (26)",
    shortLabel: "Transcripts & CBL",
    description:
      "26 historical transcript/CBL artefacts (5 report/chrome, 6 migration prompts, 8 gateway AI importer entries, 7 CBL baseline schemas), plus operator-case and enum counts.",
    planClaim: "26",
  },
  {
    id: "evolution-v2",
    label: "Evolution v2 (9)",
    shortLabel: "Evolution v2",
    description: "The nine Evolution v2 capabilities, each tagged to the chapter/step that proves it.",
    planClaim: "9",
  },
  {
    id: "data-lab",
    label: "Data Lab (Setup) (23)",
    shortLabel: "Data Lab",
    description:
      "The 23 setup/reset/seed/time-shift actions. Mutating actions are Sandbox-fenced; nothing in Data Lab performs the behaviour under test.",
    planClaim: "23",
  },
  {
    id: "verification-runners",
    label: "Verification Runners (9)",
    shortLabel: "Verification Runners",
    description: "The 9 separate read-only/controlled verification gates and their real commands.",
    planClaim: "9",
  },
  {
    id: "failure-paths",
    label: "Failure Paths & Boundaries",
    shortLabel: "Failure Paths",
    description:
      "Honest product boundaries and verified failure/limitation paths that must be taught instead of hidden or fake-passed.",
  },
];

// ---- route mapping ---------------------------------------------------------

function adminRouteStep(routePath: string): string {
  const detailPath = routePath.replace(/^\/sandbox\/mirror\//, "/");
  if (detailPath === "/applications/:id") return "act06-s04";
  if (["/payment-links", "/payment-links/:id", "/transactions/:id", "/inbound-webhooks", "/inbound-webhooks/:id"].includes(detailPath)) return "act09-s01";
  if (["/finance/journal-entries/:id", "/finance/gl-accounts/:id"].includes(detailPath)) return "act10-s02";
  if (detailPath === "/cashouts/:id") return "act11-s02";
  if (detailPath === "/adjustments/:id") return "act11-s03";
  if (detailPath === "/disputes/:id") return "act11-s04";
  if (routePath === "/" || routePath === "/dashboard") return "act01-s03";
  if (routePath === "/login") return "act01-s02";
  if (["/accept-invitation", "/forgot-password", "/reset-password"].includes(routePath)) return "act01-s04";
  if (routePath.startsWith("/sandbox/mirror/")) return "act03-s04";
  if (routePath === "/sandbox/fake-rails") return "act03-s02";
  if (routePath === "/sandbox/overview" || routePath === "/sandbox/merchants" || routePath.startsWith("/sandbox/merchants/")) return "act03-s01";
  if (routePath === "/join-requests" || routePath.startsWith("/join-requests/")) return "act05-s03";
  if (routePath === "/kyb" || routePath.startsWith("/kyb/")) return "act05-s04";
  if (routePath === "/merchants" || routePath.startsWith("/merchants/")) return "act06-s04";
  if (routePath === "/wallets" || routePath.startsWith("/wallets/") || routePath === "/applications") return "act06-s04";
  if (routePath === "/transactions") return "act09-s01";
  if (routePath.startsWith("/operator-cases")) return "act09-s03";
  if (routePath === "/users" || routePath.startsWith("/users/")) return "act01-s04";
  if (routePath === "/roles" || routePath.startsWith("/roles/")) return "act01-s05";
  if (routePath === "/approvals") return "act12-s01";
  if (routePath === "/audit-logs") return "act12-s04";
  if (routePath.startsWith("/aml/screenings")) return "act13-s01";
  if (routePath === "/aml/cases" || routePath === "/aml/rules") return "act13-s02";
  if (routePath === "/aml/reporting-studio") return "act13-s03";
  if (routePath === "/aml/reports" || routePath === "/filing-adapters" || routePath === "/incidents") return "act13-s04";
  if (routePath === "/disputes") return "act11-s04";
  if (routePath === "/adjustments") return "act11-s03";
  if (routePath === "/cashouts") return "act11-s02";
  if (routePath === "/reconciliation") return "act10-s05";
  if (routePath === "/finance/pricing") return "act10-s01";
  if (routePath === "/finance/profitability" || routePath === "/finance/liquidity") return "act10-s04";
  if (routePath === "/finance/journal-entries") return "act10-s02";
  if (routePath === "/finance/invariant") return "act10-s03";
  if (routePath === "/credential-sets" || routePath === "/rails") return "act04-s03";
  if (routePath === "/gateways/ai-import") return "act04-s01";
  if (routePath === "/gateways/wizard/:id") return "act04-s02";
  if (routePath === "/gateways" || routePath.startsWith("/gateways/")) return "act04-s01";
  if (routePath === "/routes") return "act04-s04";
  if (routePath === "/reports/catalog") return "act14-s01";
  if (routePath === "/reports/studio") return "act14-s02";
  if (routePath.startsWith("/reports/")) return "act14-s03";
  if (routePath.startsWith("/guide")) return "act17-s01";
  if (routePath === "/academy/team") return "act17-s04";
  if (routePath.startsWith("/academy")) return "act17-s03";
  if (routePath === "/settings/platform") return "act02-s01";
  if (routePath === "/settings/checkout-help") return "act02-s03";
  if (routePath === "/system/backups") return "act15-s01";
  if (routePath === "/system/jobs-outbox") return "act02-s04";
  if (routePath === "/system/object-storage") return "act15-s03";
  return "act18-s02";
}

function merchantRouteStep(routePath: string): string {
  if (["/portal/wallets/:id", "/portal/applications/:id"].includes(routePath)) return "act06-s01";
  if (routePath === "/portal/payments/:id") return "act07-s08";
  if (["/portal/disputes/:id", "/portal/sandbox/mirror/disputes/:id"].includes(routePath)) return "act11-s04";
  if (routePath === "/") return "act05-s01";
  if (routePath === "/login") return "act01-s02";
  if (["/register", "/verify-email", "/forgot-password", "/reset-password", "/auth/google/finish"].includes(routePath)) return "act05-s01";
  if (routePath === "/portal") return "act06-s01";
  if (routePath === "/portal/onboarding") return "act05-s02";
  if (routePath.startsWith("/portal/guide")) return "act17-s05";
  if (routePath.startsWith("/portal/sandbox/")) return "act06-s03";
  if (routePath === "/portal/dashboard" || routePath === "/portal/wallets" || routePath === "/portal/applications" || routePath === "/portal/credentials" || routePath === "/portal/team") return "act06-s01";
  if (routePath === "/portal/payments") return "act07-s08";
  if (routePath === "/portal/statements" || routePath === "/portal/cashouts") return "act11-s01";
  if (routePath === "/portal/disputes") return "act11-s04";
  if (routePath === "/portal/links" || routePath.startsWith("/portal/pos")) return "act08-s01";
  if (routePath === "/portal/developers/tokens" || routePath === "/portal/developers/webhooks") return "act06-s02";
  if (routePath === "/portal/developers/events") return "act16-s05";
  if (routePath.startsWith("/portal/reports")) return "act14-s04";
  return "act18-s02";
}

function checkoutRouteStep(routePath: string): string {
  if (routePath === "/pay/:linkKey") return "act07-s02";
  if (routePath === "/verify/certificate/:publicId") return "act17-s04";
  return "act08-s04";
}

function fakeRailsRouteStep(routePath: string): string {
  if (routePath === "/login") return "act01-s02";
  return "act03-s03";
}

function routeStep(portal: string, routePath: string): string {
  switch (portal) {
    case "admin-front":
      return adminRouteStep(routePath);
    case "merchant-front":
      return merchantRouteStep(routePath);
    case "checkout-front":
      return checkoutRouteStep(routePath);
    case "fake-rails-front":
      return fakeRailsRouteStep(routePath);
    default:
      return "act18-s02";
  }
}

// ---- item helpers ----------------------------------------------------------

const items: CoverageItem[] = [];
const seenIds = new Set<string>();

function add(item: Omit<CoverageItem, "stepIds"> & { stepIds: string | string[] }): void {
  if (seenIds.has(item.id)) throw new Error(`Duplicate coverage item id: ${item.id}`);
  seenIds.add(item.id);
  const stepIds = Array.isArray(item.stepIds) ? item.stepIds : [item.stepIds];
  for (const stepId of stepIds) {
    if (!STEP_BY_ID.has(stepId)) throw new Error(`Coverage item ${item.id} maps to unknown step ${stepId}`);
  }
  items.push({ ...item, stepIds });
}

function slug(value: string): string {
  return value
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 100);
}

// Pages & Routes -------------------------------------------------------------
for (const [portal, routes] of Object.entries(manifest.frontend.routes)) {
  for (const route of routes) {
    const stepId = routeStep(portal, route.path);
    add({
      id: `page:${portal}:${slug(route.path)}:${slug(route.name || "route")}`,
      category: "pages-routes",
      label: `${portal} ${route.path}${route.visibleTitle ? ` — ${route.visibleTitle}` : ""}`,
      detail: `Route ${route.path}; source ${route.source}${route.name ? `; name ${route.name}` : ""}`,
      portal,
      sourceRef: route.source,
      stepIds: [stepId],
      tags: ["route"],
    });
  }
}
// Extra routes/redirects/catch-alls that the extractor did not list as leaf routes.
add({
  id: "page:merchant-front:catch-all-not-found",
  category: "pages-routes",
  label: "merchant-front catch-all NotFound — The page you are looking for does not exist",
  detail: "Vue Router catch-all /:pathMatch(.*)* renders 404 with a Dashboard button; not part of the 54 /portal children.",
  portal: "merchant-front",
  sourceRef: "merchant-front/src/pages/public/not-found/index.tsx",
  stepIds: ["act05-s01"],
});
add({
  id: "page:checkout-front:catch-all-not-found",
  category: "pages-routes",
  label: "checkout-front catch-all NotFound — The page you are looking for does not exist",
  detail: "Checkout catch-all /:pathMatch(.*)*; / redirects to NotFound.",
  portal: "checkout-front",
  sourceRef: "checkout-front/src/pages/public/not-found/index.tsx",
  stepIds: ["act08-s04"],
});
add({
  id: "page:fake-rails-front:redirects",
  category: "pages-routes",
  label: "fake-rails-front redirects / → /dashboard and /chaos-matrix → /scenarios and catch-all → /dashboard",
  detail: "Router redirects that are not standalone pages.",
  portal: "fake-rails-front",
  sourceRef: "fake-rails-front/src/router/index.ts",
  stepIds: ["act03-s03"],
});
for (const view of manifest.companionViews) {
  add({
    id: `page:companion-app:${slug(view.source.replace("companion-app/src/", ""))}`,
    category: "pages-routes",
    label: `companion-app ${view.name}${view.route ? ` — ${view.route}` : ""}`,
    detail: `${view.kind} file ${view.source}${view.route ? `; route ${view.route}` : ""}`,
    portal: "companion-app",
    sourceRef: view.source,
    stepIds: ["act17-s05"],
    tags: ["companion-view"],
  });
}

// Dialogs & Forms -------------------------------------------------------------
const adminDialogSteps: Record<string, string> = {
  "ContextHelpDrawer.tsx": "act01-s03",
  "ContextualHelpDrawer.tsx": "act01-s03",
  "GlobalGuideSearchModal.tsx": "act17-s01",
  "SafeguardDialog.tsx": "act17-s01",
  "GlAccountDrawer.tsx": "act10-s03",
  "ShardRepairModal.tsx": "act10-s03",
  "AuthorityOverrideModal.tsx": "act14-s02",
  "ReportLanguagePromptDialog.tsx": "act14-s01",
  "GatewayHealthDrawer.tsx": "act04-s01",
  "KybActionDialog.tsx": "act05-s04",
  "KybReviewDialog.tsx": "act05-s04",
  "ApplicationPolicyModal.tsx": "act06-s04",
  "MerchantActionDialog.tsx": "act06-s04",
  "MerchantEditDialog.tsx": "act06-s04",
  "ReasonModal.tsx": "act06-s04",
  "RevalidationModal.tsx": "act06-s04",
  "RouteHealthDrawer.tsx": "act04-s04",
  "NewSettingDrawer.tsx": "act02-s01",
  "SettingDetailDrawer.tsx": "act02-s01",
};
for (const file of manifest.dialogs["admin-front"]?.standaloneNamedFiles ?? []) {
  const base = file.split("/").pop() ?? file;
  add({
    id: `dialog:admin-front:${slug(base)}`,
    category: "dialogs-forms",
    label: `admin-front ${base.replace(/\.tsx$/, "")}`,
    detail: `Standalone named dialog/drawer/modal file ${file}`,
    portal: "admin-front",
    sourceRef: `admin-front/src/${file}`,
    stepIds: [adminDialogSteps[base] ?? "act06-s04"],
  });
}
add({
  id: "dialog:admin-front:PlatformSettingTypedEditor",
  category: "dialogs-forms",
  label: "admin-front PlatformSettingTypedEditor",
  detail: "Typed editor used inside SettingDetailDrawer for known platform settings.",
  portal: "admin-front",
  sourceRef: "admin-front/src/pages/settings/platform/components/PlatformSettingTypedEditor.tsx",
  stepIds: ["act02-s01"],
});
add({
  id: "dialog:admin-front:AuthorityApprovalDiff",
  category: "dialogs-forms",
  label: "admin-front AuthorityApprovalDiff",
  detail: "Diff view of authority changes in approvals and role editing.",
  portal: "admin-front",
  sourceRef: "admin-front/src/pages/approvals/AuthorityApprovalDiff.tsx",
  stepIds: ["act12-s01"],
});
add({
  id: "dialog:admin-front:ReportInputForm",
  category: "dialogs-forms",
  label: "admin-front ReportInputForm",
  detail: "Input form used when running a catalog report.",
  portal: "admin-front",
  sourceRef: "admin-front/src/lib/reportEngineSdk/components/ReportInputForm.tsx",
  stepIds: ["act14-s01"],
});
add({
  id: "dialog:admin-front:TransformSandbox",
  category: "dialogs-forms",
  label: "admin-front TransformSandbox",
  detail: "Guide tools sandbox for transform pipelines.",
  portal: "admin-front",
  sourceRef: "admin-front/src/components/guide/TransformSandbox.tsx",
  stepIds: ["act17-s01"],
});
for (const component of manifest.dialogs["admin-front"]?.wizardComponents ?? []) {
  add({
    id: `dialog:admin-front:gateway-wizard:${slug(component)}`,
    category: "dialogs-forms",
    label: `admin-front Gateway Wizard ${component}`,
    detail: "Gateway Wizard component file under admin-front/src/components/gateway-wizard/",
    portal: "admin-front",
    sourceRef: `admin-front/src/components/gateway-wizard/${component}.tsx`,
    stepIds: ["act04-s02"],
  });
}
for (const palette of manifest.dialogs["admin-front"]?.searchPalettes ?? []) {
  add({
    id: `dialog:admin-front:${slug(palette)}`,
    category: "dialogs-forms",
    label: `admin-front ${palette}`,
    detail: "Search palette rendered with PgDialog.",
    portal: "admin-front",
    sourceRef: "admin-front/src/components/search or guide",
    stepIds: [palette === "GlobalSearchPalette" ? "act01-s03" : "act17-s01"],
  });
}
const adminInlineSteps: Record<string, string> = {
  "Export operator cases": "act09-s03",
  "Inquire about selected cases": "act09-s03",
  "Assign selected cases": "act09-s03",
  "Set state for selected cases": "act09-s03",
  "Bulk inquiry result": "act09-s03",
  "Reject selected approvals": "act12-s01",
  "Run backup now": "act15-s01",
  "Run restore drill": "act15-s01",
  "Edit backup policy": "act15-s01",
  "Export settings backup": "act02-s01",
  "Export settings summary": "act02-s01",
  "Restore preview": "act02-s01",
  "Publish report": "act14-s02",
  "Reset all sandbox data": "act03-s01",
  "Seed sandbox demo workspace": "act03-s01",
  "Seed sandbox payment history": "act03-s01",
  "Reset merchant sandbox": "act03-s01",
  "Create test account": "act03-s02",
  "Edit rail scenario": "act03-s02",
  "Run Fake Rails transaction action": "act03-s02",
  "Reset Fake Rails accounts": "act03-s02",
  "Schedule gateway inquiry": "act09-s03",
};
for (const title of manifest.dialogs["admin-front"]?.inlineDialogTitles ?? []) {
  add({
    id: `dialog:admin-front:inline:${slug(title)}`,
    category: "dialogs-forms",
    label: `admin-front inline dialog ${title}`,
    detail: "Inline FormModal/SlideOverDrawer/PgDialog title inside an admin page.",
    portal: "admin-front",
    stepIds: [adminInlineSteps[title] ?? "act03-s01"],
  });
}
add({
  id: "dialog:admin-front:global-dialogs",
  category: "dialogs-forms",
  label: "admin-front PgConfirmDialog, PgDetailsDialog and Change password FormModal",
  detail: "Global confirm/details dialogs mounted in App.tsx and the layout Change password modal.",
  portal: "admin-front",
  stepIds: ["act01-s04"],
});
for (const file of manifest.dialogs["merchant-front"]?.standaloneNamedFiles ?? []) {
  const base = file.split("/").pop() ?? file;
  add({
    id: `dialog:merchant-front:${slug(base)}`,
    category: "dialogs-forms",
    label: `merchant-front ${base.replace(/\.tsx$/, "")}`,
    detail: `Standalone named file ${file}`,
    portal: "merchant-front",
    sourceRef: `merchant-front/src/${file}`,
    stepIds: [base === "ReportLanguagePromptDialog.tsx" ? "act14-s04" : "act17-s05"],
  });
}
for (const title of manifest.dialogs["merchant-front"]?.inlineModalDrawerTitles ?? []) {
  const stepId =
    title === "Payment Link" || title === "QR Code" || title === "Attempts Inspector"
      ? "act08-s01"
      : title === "Create Wallet"
        ? "act06-s01"
        : title === "Request Cash-Out"
          ? "act11-s01"
          : title === "Create Token" || title === "Edit IP allowlist"
            ? "act06-s02"
            : title === "Create Terminal"
              ? "act08-s01"
              : title === "Select Report Language"
                ? "act14-s04"
                : title.startsWith("Create sandbox") || title.startsWith("Refund sandbox")
                  ? "act06-s03"
                  : "act06-s03";
  add({
    id: `dialog:merchant-front:inline:${slug(title)}`,
    category: "dialogs-forms",
    label: `merchant-front inline dialog ${title}`,
    detail: "Inline named modal/drawer title in a merchant page.",
    portal: "merchant-front",
    stepIds: [stepId],
  });
}
for (const title of manifest.dialogs["merchant-front"]?.landingComponents ?? []) {
  add({
    id: `dialog:merchant-front:landing:${slug(title)}`,
    category: "dialogs-forms",
    label: `merchant-front landing component ${title}`,
    detail: "Interactive landing page component.",
    portal: "merchant-front",
    stepIds: ["act05-s01"],
  });
}
add({
  id: "dialog:merchant-front:generic-dialogs",
  category: "dialogs-forms",
  label: "merchant-front PgConfirmDialog and DetailsFieldsDialog",
  detail: "Shared generic confirm/details surfaces mounted in layouts/default.tsx.",
  portal: "merchant-front",
  stepIds: ["act06-s01"],
});
for (const file of manifest.dialogs["checkout-front"]?.standaloneNamedFiles ?? []) {
  const base = file.split("/").pop() ?? file;
  add({
    id: `dialog:checkout-front:${slug(base)}`,
    category: "dialogs-forms",
    label: `checkout-front ${base.replace(/\.tsx$/, "")}`,
    detail: `Standalone drawer ${file}; Help & Support drawer on Checkout.`,
    portal: "checkout-front",
    sourceRef: `checkout-front/src/${file}`,
    stepIds: ["act08-s04"],
  });
}
for (const renderer of manifest.dialogs["checkout-front"]?.renderers ?? []) {
  add({
    id: `dialog:checkout-front:renderer:${slug(renderer)}`,
    category: "dialogs-forms",
    label: `checkout-front ${renderer}`,
    detail: "One of the five checkout client-action renderers.",
    portal: "checkout-front",
    sourceRef: `checkout-front/src/components/renderers/${renderer}.tsx`,
    stepIds: ["act08-s03"],
  });
}
for (const file of manifest.dialogs["fake-rails-front"]?.standaloneNamedFiles ?? []) {
  const base = file.split("/").pop() ?? file;
  add({
    id: `dialog:fake-rails-front:${slug(base)}`,
    category: "dialogs-forms",
    label: `fake-rails-front ${base.replace(/\.tsx$/, "")}`,
    detail: `Standalone dialog ${file}`,
    portal: "fake-rails-front",
    sourceRef: `fake-rails-front/src/${file}`,
    stepIds: ["act07-s09"],
  });
}
for (const title of manifest.dialogs["fake-rails-front"]?.inlineOverlays ?? []) {
  add({
    id: `dialog:fake-rails-front:inline:${slug(title)}`,
    category: "dialogs-forms",
    label: `fake-rails-front inline overlay ${title}`,
    detail: "Inline PgFormModal/PgDialog/PgDrawer/ConfirmHost overlay in Fake Rails portal.",
    portal: "fake-rails-front",
    stepIds: ["act03-s03"],
  });
}
for (const simulator of manifest.dialogs["companion-app"]?.simulators ?? []) {
  add({
    id: `dialog:companion-app:simulator:${slug(simulator)}`,
    category: "dialogs-forms",
    label: `companion-app simulator ${simulator}`,
    detail: "One of the six offline simulators available in the companion app and guide tools.",
    portal: "companion-app",
    sourceRef: `companion-app/src/features/tools/${simulator}.vue`,
    stepIds: ["act17-s02"],
  });
}

// Binaries -------------------------------------------------------------------
const binarySteps: Record<string, string> = {
  "core-rs": "act01-s01",
  "admin-edge": "act01-s01",
  "merchant-edge": "act01-s01",
  "checkout-edge": "act01-s01",
  "fake-rails-rs": "act01-s01",
  "fake-rails-load": "act18-s03",
  "backup-daemon-rs": "act15-s01",
  "object-storage-daemon-rs": "act15-s03",
  "wal-fetch": "act15-s02",
  pgctl: "act18-s02",
  "pg-bench": "act18-s03",
};
for (const binary of manifest.binaries) {
  add({
    id: `binary:${slug(binary.name)}`,
    category: "binaries",
    label: binary.name,
    detail: `${binary.kind}: ${binary.roles}`,
    stepIds: [binarySteps[binary.name] ?? "act01-s01"],
  });
}

// CLI Groups -----------------------------------------------------------------
const pgctlEscaped = manifest.cli.pgctl;
const pgctlLabel = (name: string): string => {
  const group = pgctlEscaped.planGroups.find((entry) => entry.name === name);
  return group ? `pgctl ${name} (${group.commands.join("|")})` : `pgctl ${name}`;
};
for (const name of pgctlEscaped.topLevel) {
  add({
    id: `cli:pgctl:${slug(name)}`,
    category: "cli-groups",
    label: pgctlLabel(name),
    detail: `pgctl top-level command group ${name}`,
    stepIds: ["act18-s02"],
  });
}
const coreRsLabel = (name: string): string => {
  const group = manifest.cli["core-rs"].planGroups.find((entry) => entry.name === name);
  return group ? `core-rs ${name} (${group.commands.join("|")})` : `core-rs ${name}`;
};
const coreRsSteps: Record<string, string> = {
  serve: "act01-s01",
  config: "act01-s01",
  schema: "act18-s01",
  routes: "act18-s01",
  migrate: "act18-s01",
  seed: "act15-s05",
  admin: "act18-s02",
  ledger: "act10-s03",
  comms: "act02-s02",
  cases: "act09-s03",
  audit: "act12-s04",
};
for (const name of manifest.cli["core-rs"].topLevel) {
  add({
    id: `cli:core-rs:${slug(name)}`,
    category: "cli-groups",
    label: coreRsLabel(name),
    detail: `core-rs top-level command group ${name}`,
    stepIds: [coreRsSteps[name] ?? "act18-s02"],
  });
}

// Crates ---------------------------------------------------------------------
const crateSteps: Record<string, string> = {
  "pg-compliance": "act13-s03",
  "pg-config": "act16-s01",
  "pg-crypto": "act15-s03",
  "pg-db": "act18-s04",
  "pg-deploy-config": "act18-s02",
  "pg-deploy-plan": "act18-s02",
  "pg-domain-academy": "act17-s03",
  "pg-domain-auth": "act01-s02",
  "pg-domain-comms": "act02-s02",
  "pg-domain-flow": "act09-s02",
  "pg-domain-gov": "act12-s02",
  "pg-domain-ledger": "act10-s03",
  "pg-domain-recon": "act16-s06",
  "pg-edge": "act01-s01",
  "pg-egress": "act07-s09",
  "pg-flow-engine": "act09-s02",
  "pg-gov-exec": "act12-s02",
  "pg-guard": "act08-s02",
  "pg-http": "act01-s01",
  "pg-ledger": "act10-s03",
  "pg-mtls": "act16-s07",
  "pg-objstore": "act15-s03",
  "pg-office": "act13-s03",
  "pg-provider-policy": "act04-s04",
  "pg-redis": "act01-s02",
  "pg-report-engine": "act14-s02",
  "pg-search": "act01-s03",
  "pg-spec-importer": "act07-s04",
  "pg-types": "act18-s01",
  "pg-upstream": "act18-s04",
  "pg-workers": "act02-s04",
};
for (const crate of manifest.crates) {
  add({
    id: `crate:${slug(crate)}`,
    category: "crates",
    label: crate,
    detail: `Workspace Rust crate ${crate}`,
    sourceRef: `backend-rs/crates/${crate}`,
    stepIds: [crateSteps[crate] ?? "act18-s02"],
  });
}

// Workers & loops ------------------------------------------------------------
const workerSteps: Record<string, string> = {
  OutboxRelayWorker: "act02-s04",
  ExpirySweeperWorker: "act09-s04",
  PollWorker: "act09-s02",
  InboundInboxWorker: "act09-s01",
  OutboxNotificationWorker: "act02-s04",
  MerchantWebhookWorker: "act06-s02",
  BackgroundJobWorker: "act02-s04",
  ExpiryNoticeWorker: "act09-s04",
  DeadlineWorker: "act12-s03",
  ExpiryHousekeepingWorker: "act09-s04",
  JoinRequestExpiryWorker: "act05-s03",
  GatewayHealthWorker: "act04-s04",
  LedgerInvariantWorker: "act10-s03",
  LedgerCheckpointWorker: "act10-s03",
  LedgerShardScalerWorker: "act10-s03",
  JournalPartitionWorker: "act10-s03",
  AuditShipperWorker: "act12-s04",
  AuditChainAnchorWorker: "act12-s04",
  ObjectStorageMaintenanceWorker: "act15-s03",
  RetentionWorker: "act12-s04",
  PeriodicScreeningWorker: "act13-s01",
  KybExpiryWorker: "act05-s04",
  KybScanWorker: "act05-s04",
  RegulatoryReportWorker: "act13-s04",
  CommissionNettingWorker: "act10-s03",
  StatementScheduleWorker: "act10-s05",
  ConsistencyAuditWorker: "act10-s05",
  PlatformMonitorWorker: "act15-s04",
  AmlMonitoringWorker: "act13-s02",
};
for (const worker of manifest.workers.registeredWorkers) {
  add({
    id: `worker:${slug(worker.name)}`,
    category: "workers-loops",
    label: worker.name,
    detail: `Worker; cadence ${worker.cadence}; default enabled ${worker.defaultEnabled}; plan listed ${worker.planListed ? "yes" : "no (added from WP-00 audit)"}`,
    stepIds: [workerSteps[worker.name] ?? "act15-s04"],
  });
}
const loopSteps: Record<string, string> = {
  DedicatedPostgresLogSink: "act12-s04",
  PostgresReplicaReadStore: "act18-s04",
  AutoApprovalScheduler: "act09-s04",
  holdSweeper: "act09-s04",
  WebhookDispatcher: "act07-s09",
};
for (const loop of manifest.workers.runtimeLoops) {
  add({
    id: `loop:${slug(loop.planName)}`,
    category: "workers-loops",
    label: loop.planName,
    detail: `Runtime loop/store; actual ${loop.actualName}; cadence ${loop.cadence}`,
    sourceRef: loop.source,
    stepIds: [loopSteps[loop.planName] ?? "act09-s04"],
  });
}

for (const check of manifest.platformMonitorChecks ?? []) {
  add({
    id: `platform-check:${slug(check.id)}`,
    category: "workers-loops",
    label: `PlatformMonitor check ${check.id}`,
    detail: `Priority ${check.priority}; threshold ${check.threshold}; case type ${check.caseType} (plus reserved monitor_check_failed watchdog)`,
    stepIds: ["act15-s04"],
    tags: ["platform-monitor-check"],
  });
}

// Providers & modes ----------------------------------------------------------
for (const provider of manifest.providers) {
  add({
    id: `provider:${slug(provider.code)}`,
    category: "providers-modes",
    label: provider.code,
    detail: `${provider.name}; railCode ${provider.railCode}; manifest ${provider.manifest}; collection modes ${provider.collectionModes.join(", ")}`,
    sourceRef: provider.manifest,
    stepIds: ["act03-s03"],
    tags: ["provider"],
  });
}
for (const mode of manifest.collectionModes) {
  add({
    id: `mode:${slug(mode)}`,
    category: "providers-modes",
    label: mode,
    detail: `Collection mode ${mode}`,
    stepIds: ["act08-s03"],
    tags: ["collection-mode"],
  });
}

// Transcripts & CBL ----------------------------------------------------------
function transcriptStep(entry: ManifestTranscript): string {
  if (entry.category === "REPORT_ENGINE") return "act14-s04";
  if (entry.category === "MIGRATION_PROMPT") return "act14-s03";
  if (entry.category === "GATEWAY_AI_IMPORTER") return "act04-s01";
  if (entry.category === "REGULATORY_SCHEMA") return "act13-s03";
  return "act14-s04";
}
if (manifest.goldenVectors) {
  add({
    id: "transcript:golden-vectors-manifest",
    category: "transcripts-cbl",
    label: `Golden vectors MANIFEST.sha256 (${manifest.goldenVectors.count} files)`,
    detail: `SHA-256-pinned files: ${manifest.goldenVectors.files.join(", ")}`,
    sourceRef: "backend-rs/tests/golden-vectors/MANIFEST.sha256",
    stepIds: ["act18-s01"],
    tags: ["golden-vectors"],
  });
}
if (manifest.coreRoutePolicy) {
  add({
    id: "transcript:core-route-policy",
    category: "transcripts-cbl",
    label: `core-rs routes-policy.json (${manifest.coreRoutePolicy.count} routes)`,
    detail: `Method totals ${JSON.stringify(manifest.coreRoutePolicy.byMethod)}; channel totals ${JSON.stringify(manifest.coreRoutePolicy.byChannel)}`,
    sourceRef: "backend-rs/bins/core-rs/routes-policy.json",
    stepIds: ["act18-s01"],
    tags: ["route-policy"],
  });
}
for (const entry of manifest.transcriptsAndCbl) {
  add({
    id: `transcript:${slug(entry.id)}`,
    category: "transcripts-cbl",
    label: entry.id,
    detail: `${entry.category}: ${entry.asset}; current ${entry.current}`,
    stepIds: [transcriptStep(entry)],
  });
}
for (const opCase of manifest.operatorCaseDefinitions) {
  add({
    id: `opcase:${slug(opCase.code)}`,
    category: "transcripts-cbl",
    label: opCase.code,
    detail: `Operator case definition (${opCase.group} / ${opCase.domain} / source ${opCase.source} / subject ${opCase.subject})`,
    stepIds: [
      opCase.group === "PLATFORM"
        ? "act15-s04"
        : opCase.group === "PAYMENTS"
          ? "act09-s03"
          : opCase.group === "RECONCILIATION"
            ? "act10-s05"
            : opCase.group === "ROUTE_HEALTH"
              ? "act04-s04"
              : opCase.group === "DEADLINES"
                ? "act12-s03"
                : opCase.group === "CREDENTIALS_KYB"
                  ? "act05-s04"
                  : opCase.group === "LEDGER"
                    ? "act10-s03"
                    : opCase.group === "STATEMENTS"
                      ? "act10-s05"
                      : opCase.group === "SECURITY"
                        ? "act12-s04"
                        : "act09-s03",
    ],
    tags: ["operator-case", opCase.group],
  });
}
for (const kind of manifest.operatorCaseKinds) {
  add({
    id: `opcase-kind:${slug(kind)}`,
    category: "transcripts-cbl",
    label: `OperatorCaseKind ${kind}`,
    detail: `Operator case category/kind ${kind}`,
    stepIds: ["act09-s03"],
    tags: ["operator-case-kind"],
  });
}
for (const subject of manifest.approvalSubjects) {
  add({
    id: `approval-subject:${slug(subject)}`,
    category: "transcripts-cbl",
    label: `ApprovalSubjectType ${subject}`,
    detail: `Maker-checker approval subject type ${subject}`,
    stepIds: ["act12-s02"],
    tags: ["approval-subject"],
  });
}
for (const state of manifest.attemptStates) {
  add({
    id: `attempt-state:${slug(state)}`,
    category: "transcripts-cbl",
    label: `AttemptStatus ${state}`,
    detail: `Payment attempt state ${state}`,
    stepIds: ["act09-s02"],
    tags: ["attempt-state"],
  });
}

// Evolution v2 ---------------------------------------------------------------
for (const capability of manifest.evolutionCapabilities) {
  add({
    id: `evo:${slug(capability.tag)}`,
    category: "evolution-v2",
    label: capability.tag,
    detail: `${capability.name} (${capability.chapter}, ${capability.step}): ${capability.summary}`,
    stepIds: [capability.step],
    tags: ["evolution"],
  });
}

// Data Lab -------------------------------------------------------------------
const dataLabSteps: Record<string, string> = {
  "dl-prep-edfali-timeout": "act09-s02",
  "dl-reset-edfali-timeout": "act09-s02",
  "dl-find-kyb-aml-merchant": "act13-s01",
  "dl-sbx-seed-demo": "act03-s01",
  "dl-sbx-seed-history": "act03-s01",
  "dl-sbx-reset-merchant": "act03-s01",
  "dl-sbx-reset-global": "act03-s01",
  "dl-fr-reset-accounts": "act03-s02",
  "dl-fr-chaos-preset": "act09-s02",
  "dl-fr-generate-statement": "act07-s10",
  "dl-fr-settle-clearing": "act07-s10",
  "dl-cli-db-seed": "act15-s05",
  "dl-cli-seed-sandbox-providers": "act03-s03",
  "dl-cli-seed-case-showcase": "act09-s03",
  "dl-cli-seed-synthetic-compact": "act15-s05",
  "dl-cli-pgctl-sandbox-sync": "act16-s04",
  "dl-pg-reset-onboarding": "act05-s02",
  "dl-pg-reset-links-pos": "act08-s01",
  "dl-pg-reset-webhooks-notifs": "act07-s09",
  "dl-pg-reset-jobs-inquiries": "act02-s04",
  "dl-pg-reset-academy-progress": "act17-s03",
  "dl-pg-backdate-expiry": "act08-s01",
  "dl-pg-backdate-emergency-ratification": "act12-s03",
};
for (const action of manifest.dataLab.actions) {
  add({
    id: `datalab:${slug(action.id)}`,
    category: "data-lab",
    label: action.id,
    detail: `${action.title}${action.source ? `; ${action.source}` : ""}`,
    stepIds: [dataLabSteps[action.id] ?? "act03-s01"],
    tags: ["data-lab"],
  });
}

// Verification Runners -------------------------------------------------------
const runnerSteps: Record<string, string> = {
  "vr-verify-transcripts": "act14-s04",
  "vr-verify-route-contract": "act18-s01",
  "vr-verify-golden": "act18-s01",
  "vr-verify-codegen": "act18-s01",
  "vr-verify-companion": "act17-s05",
  "vr-live-shadow-smoke": "act18-s04",
  "vr-evolution-e2e": "act18-s01",
  "vr-bench-smoke": "act18-s03",
  "vr-ledger-shard-repair": "act10-s03",
};
for (const runner of manifest.verificationRunners) {
  add({
    id: `runner:${slug(runner.id)}`,
    category: "verification-runners",
    label: runner.id,
    detail: `${runner.title}${runner.replaces ? `; replaces ${runner.replaces}` : ""}`,
    stepIds: [runnerSteps[runner.id] ?? "act18-s01"],
    tags: ["verification-runner"],
  });
}

// Failure paths & honest boundaries -----------------------------------------
for (const boundary of manifest.honestBoundaries) {
  const stepId =
    boundary.id === "server-pdf"
      ? "act14-s01"
      : boundary.id === "xlsx-parser-unavailable"
        ? "act16-s06"
        : boundary.id === "cbl-provisional"
          ? "act13-s03"
          : boundary.id === "run-suite-offline-mock"
            ? "act04-s02"
            : boundary.id === "retention-default-off"
              ? "act12-s04"
              : boundary.id === "admin-aml-sandbox-mirror-absence"
                ? "act13-s01"
                : "act07-s08";
  add({
    id: `boundary:${slug(boundary.id)}`,
    category: "failure-paths",
    label: boundary.name,
    detail: boundary.detail,
    stepIds: [stepId],
    tags: ["honest-boundary"],
  });
}
const extraFailurePaths: Array<{ id: string; label: string; detail: string; step: string }> = [
  {
    id: "initiate-status-quirk",
    label: "Initiate response status SUCCEEDED while attempt is AWAITING_CUSTOMER",
    detail:
      "POST .../initiate returns status SUCCEEDED as the INITIATE step outcome; the payment attempt is AWAITING_CUSTOMER until Verify & Pay. Read /logs/<attemptId> for the attempt status.",
    step: "act07-s02",
  },
  {
    id: "sandbox-create-link-app-scope",
    label: "Sandbox Create link returns 403 APP_SCOPE_VIOLATION for scoped dev-merchant",
    detail:
      "The scoped practice merchant's Live app_scope_ids do not contain the Sandbox-created application. Use Seed demo workspace fixed links or an unscoped fixture unless the owner approves a deploy/product fix.",
    step: "act07-s02",
  },
  {
    id: "admin-sandbox-inquire-live-only",
    label: "Admin attempt inquiry 404 for Sandbox attempt",
    detail:
      "POST /api/v1/admin/attempts/:id/inquire reads Live attempts only. Use the payer /pay/status page or /api/v1/return/<reference> inquiry for Sandbox payments.",
    step: "act09-s02",
  },
  {
    id: "fake-rails-held-remains",
    label: "Fake Rails approved transaction keeps Held amount populated",
    detail:
      "APPROVE sets status Paid and settled_amount_lyd, but the transaction's held_amount_lyd field is not cleared; do not expect Held amount to become empty.",
    step: "act09-s02",
  },
  {
    id: "fake-rails-no-settled-status",
    label: "Fake Rails has no Settled transaction status",
    detail:
      "Fake Rails statuses include Paid and Succeeded; Settled amount is a detail field. Use Paid for a captured Edfali test transaction.",
    step: "act07-s08",
  },
  {
    id: "admin-no-solvency-pill",
    label: "Admin header has no Ledger Solvency pill",
    detail:
      "The header pill is Live ledger invariant drift, displays an amount plus Drift and links to /finance/liquidity; no Solvency UI string exists.",
    step: "act01-s03",
  },
  {
    id: "mfa-not-totp",
    label: "MFA is a six-digit email/SMS code, not TOTP",
    detail:
      "No authenticator-app flow exists. Seeded dev/UAT accounts have MFA off; MFA-on accounts receive a six-digit code by email/SMS with five-minute TTL.",
    step: "act01-s02",
  },
  {
    id: "eicar-synchronous-422",
    label: "EICAR upload is rejected synchronously with 422",
    detail:
      "Upload of a valid PDF/image containing the EICAR marker returns 422 KYB_DOCUMENT_INFECTED (admin code literally KIB_DOCUMENT_INFECTED), stores REJECTED/INFECTED and quarantines the object; KybScanWorker scans only PENDING rows and never sees that upload.",
    step: "act05-s04",
  },
  {
    id: "join-kyb-expiry-live-only",
    label: "Join-request and KYB expiry records are Live-only without Sandbox seed",
    detail:
      "Sandbox base/demo seed creates no join requests or KYB documents, and the admin mirror has no join-request/KYB pages. Data Lab time shifts stay Sandbox-only; use named automated tests for Live-only expiry unless the owner approves a product/seed change.",
    step: "act05-s03",
  },
  {
    id: "statement-grace-fixed",
    label: "StatementScheduleWorker grace is fixed at 120 minutes",
    detail:
      "No env or UI setting shortens the 120-minute grace; only interval and batch are env-wired. Use the named automated test or accept the wait.",
    step: "act10-s05",
  },
  {
    id: "retention-env-only",
    label: "RetentionWorker cannot be enabled from the UI",
    detail:
      "It is default-off; enabling requires WORKER_RETENTION_ENABLED=true and restart. OD-4 retentionDays only controls the cutoff when enabled; ledger is never purged.",
    step: "act12-s04",
  },
  {
    id: "platform-monitor-conditional",
    label: "Six PlatformMonitor checks register only when dependencies are configured",
    detail:
      "redis_unreachable needs REDIS_URL; checkpoint_stale needs ledger checkpoint flag; audit_outbox_age needs AUDIT_DATABASE_URL; kyb_scan_backlog needs a scanner; cert_expiry needs cert files; backup needs BACKUP_DAEMON_URL.",
    step: "act15-s04",
  },
  {
    id: "lyd-precision",
    label: "LYD shows three decimals in the UI but stores four decimals",
    detail:
      "The UI formats LYD with three decimals; PostgreSQL NUMERIC(18,4) and API Money4 carry four decimals. Show the difference instead of hiding it.",
    step: "act07-s08",
  },
  {
    id: "admin-route-inquiry-live",
    label: "Admin Fake Rails Chaos tab has only three presets",
    detail:
      "The Admin page exposes Healthy preset, Flaky preset and Outage preset; the Fake Rails portal drawer exposes all five including Timeout on confirm.",
    step: "act03-s02",
  },
  {
    id: "backup-delta-summarize-wal",
    label: "Delta backup fails when PostgreSQL summarize_wal is off",
    detail:
      "Scheduled delta backups report a failure until summarize_wal=on; do not hide the failure. Full backups and drills can still pass.",
    step: "act15-s01",
  },
];
for (const entry of extraFailurePaths) {
  add({
    id: `failure:${slug(entry.id)}`,
    category: "failure-paths",
    label: entry.label,
    detail: entry.detail,
    stepIds: [entry.step],
    tags: ["failure-path"],
  });
}

export const COVERAGE_ITEMS: CoverageItem[] = items;

export const COVERAGE_ITEMS_BY_CATEGORY: Record<CoverageCategory, CoverageItem[]> = {
  "pages-routes": [],
  "dialogs-forms": [],
  binaries: [],
  "cli-groups": [],
  crates: [],
  "workers-loops": [],
  "providers-modes": [],
  "transcripts-cbl": [],
  "evolution-v2": [],
  "data-lab": [],
  "verification-runners": [],
  "failure-paths": [],
};
for (const item of COVERAGE_ITEMS) COVERAGE_ITEMS_BY_CATEGORY[item.category].push(item);

export const COVERAGE_BY_STEP: Record<string, CoverageItem[]> = Object.fromEntries(
  STEPS.map((step) => [step.id, [] as CoverageItem[]]),
);
for (const item of COVERAGE_ITEMS) {
  for (const stepId of item.stepIds) COVERAGE_BY_STEP[stepId]!.push(item);
}

export function coverageForStep(stepId: string): CoverageItem[] {
  return COVERAGE_BY_STEP[stepId] ?? [];
}

export function coverageSummary(): CoverageSummary {
  const byCategory = Object.fromEntries(
    COVERAGE_TABS.map((tab) => [tab.id, COVERAGE_ITEMS_BY_CATEGORY[tab.id].length]),
  ) as Record<CoverageCategory, number>;
  const mapped = COVERAGE_ITEMS.filter(
    (item) => item.stepIds.length > 0 && item.stepIds.every((stepId) => STEP_BY_ID.has(stepId)),
  ).length;
  return {
    total: COVERAGE_ITEMS.length,
    mapped,
    unmapped: COVERAGE_ITEMS.length - mapped,
    byCategory,
  };
}

export function coverageForChapter(chapterNumber: number): CoverageItem[] {
  return COVERAGE_ITEMS.filter((item) =>
    item.stepIds.some((stepId) => STEP_BY_ID.get(stepId)?.chapterNumber === chapterNumber),
  );
}
