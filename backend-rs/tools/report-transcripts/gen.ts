/*
 * Generates and checks the committed report-transcript artefacts for the Rust port (P8-T01).
 *
 * The Rust `pg-report-engine::transcript` builder must reproduce the TypeScript builder byte for
 * byte, so every fixture is generated from the TypeScript source itself, never hand-written:
 *
 *   crates/pg-report-engine/src/transcript/catalog_metadata.json       staff model order/flags
 *   crates/pg-report-engine/src/transcript/merchant_catalog.json       merchant host + order/flags
 *   tests/golden-vectors/report-transcripts/manifest.json              route-shaped transcript cases
 *   tests/golden-vectors/report-transcripts/*.md                       expected transcript markdown
 *   tests/golden-vectors/report-transcripts/prompts/cases.json         migration-prompt inputs
 *   tests/golden-vectors/report-transcripts/prompts/*.md               expected prompt markdown
 *
 * The released snapshots committed beside the route modules are regenerated too, so the committed
 * transcripts and the fixtures can never drift:
 *
 *   bins/core-rs/src/routes/admin_report_engine/transcript_admin.md
 *   bins/core-rs/src/routes/admin_report_engine/transcript_chrome_admin.md
 *   bins/core-rs/src/routes/merchant/transcript_merchant_assets.md
 *   bins/core-rs/src/routes/merchant/transcript_merchant_no_assets.md
 *   bins/core-rs/src/routes/merchant/transcript_chrome_merchant.md
 *
 * Usage (from the repository root):
 *   bun backend-rs/tools/report-transcripts/gen.ts           # write
 *   bun backend-rs/tools/report-transcripts/gen.ts --check   # verify (CI)
 */
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

// The merchant host module imports the env-bound runtime. The transcript builder never opens a
// connection; inert local values are enough to import the module.
process.env.DATABASE_URL ??= "postgresql://postgres@127.0.0.1:55432/payment_gateway_monolith_test";
process.env.REDIS_URL ??= "redis://127.0.0.1:56379";
process.env.KMS_MASTER_KEY ??= "0".repeat(64);

const toolDir = dirname(new URL(import.meta.url).pathname);
const repoRoot = resolve(toolDir, "../../..");
const coreBack = join(repoRoot, "core-back");
const crateDir = join(repoRoot, "backend-rs/crates/pg-report-engine/src/transcript");
const fixturesDir = join(repoRoot, "backend-rs/tests/golden-vectors/report-transcripts");
const promptsDir = join(fixturesDir, "prompts");

const { buildSchemaCatalog } = await import(join(coreBack, "engine/reportStudio/schemaCatalog.ts"));
const { buildReportAuthoringTranscript, buildMerchantReportAuthoringTranscript } = await import(
  join(coreBack, "lib/reportEngineSdk/transcript/ReportTranscriptBuilder.ts")
);
const { buildChromeAuthoringTranscript } = await import(
  join(coreBack, "lib/reportEngineSdk/transcript/ChromeTranscriptBuilder.ts")
);
const { buildReportMigrationPrompt, buildChromeMigrationPrompt } = await import(
  join(coreBack, "lib/reportEngineSdk/migrations/buildMigrationPrompt.ts")
);
const { createMerchantReportHostConfig } = await import(
  join(coreBack, "engine/reportStudio/merchantHostConfig.ts")
);

const GENERATED_AT = new Date("1970-01-01T00:00:00.000Z");
const EPOCH_ISO = GENERATED_AT.toISOString();

const catalog = buildSchemaCatalog();
const staffHost = {
  engineVersion: "1.0.0",
  institutionName: "Libyan National Payment Gateway",
  defaultCurrency: "LYD",
  defaultTimezone: "Africa/Tripoli",
  supportedLocales: ["en", "ar", "fr", "it", "tr"],
  mandatoryDefaultLocales: ["en", "ar"],
  models: catalog.models,
  enums: catalog.enums,
  rolesCatalog: [
    "GATEWAY_ADMIN",
    "SECURITY_ADMIN",
    "FINANCE",
    "OPERATOR",
    "COMPLIANCE",
    "MLRO",
    "SUPPORT",
  ],
  authoritiesCatalog: [
    "merchant:read",
    "merchant:write",
    "kyb:read",
    "compliance:read",
    "compliance:write",
    "aml:read",
    "aml:write",
    "report:review",
    "report:approve",
    "finance:read",
    "finance:write",
    "cashout:read",
    "commission:read",
    "velocity:read",
    "reconciliation:read",
    "gateway:read",
    "operator:read",
    "security:read",
    "security:write",
    "report_engine:author",
    "report_engine:run",
  ],
  securityOverrideAuthority: "security:write",
  securityOverrideRoles: ["SECURITY_ADMIN"],
  piiUnmaskAuthorities: ["security:write"],
  defaultCurrencyMinorUnitScale: 1000,
  authorityConflictMatrix: [],
  autocompleteProviders: {},
  dbReadOnlyPort: {},
  assetStoragePort: {},
  globalLimits: {},
} as any;

const merchantHost = createMerchantReportHostConfig({
  readOnlyConnectionString: "postgresql://transcript@127.0.0.1:1/transcript",
  assetStoragePort: {} as any,
});

/** Route-level filter, identical to `core-back/api/internal/adminReportEngine.ts:847-905`. */
const ALLOWED_DOMAINS = new Set([
  "LEDGER",
  "PAYMENTS",
  "MERCHANTS",
  "COMPLIANCE_AML",
  "GATEWAYS",
  "RECONCILIATION",
  "SECURITY_AUDIT",
  "OPERATIONS",
]);

function routeDomains(raw: string | null): any[] | undefined {
  const domains = String(raw ?? "")
    .split(",")
    .map((value) => value.trim().toUpperCase())
    .filter((value) => ALLOWED_DOMAINS.has(value));
  return domains.length > 0 ? domains : undefined;
}

function routeModels(raw: string | null): string[] | undefined {
  const models = String(raw ?? "")
    .split(",")
    .map((value) => value.trim())
    .filter(Boolean);
  return models.length > 0 ? models : undefined;
}

function routeBrief(raw: string | null): string | undefined {
  return raw === null ? undefined : raw.slice(0, 2000);
}

function adminTranscriptBody(input: {
  kind?: string | null;
  domains?: string | null;
  models?: string | null;
  brief?: string | null;
}) {
  const kind = String(input.kind ?? "REPORT").toUpperCase();
  if (kind === "CHROME") {
    return buildChromeAuthoringTranscript(staffHost, { generatedAt: GENERATED_AT });
  }
  return buildReportAuthoringTranscript(staffHost, {
    generatedAt: GENERATED_AT,
    domains: routeDomains(input.domains ?? null),
    modelNames: routeModels(input.models ?? null),
    brief: routeBrief(input.brief ?? null),
  });
}

function responseMeta(result: {
  filename: string;
  contentType: string;
  specVersion: string;
  engineVersion: string;
  transcriptVersion: string;
}) {
  return {
    filename: result.filename,
    contentType: result.contentType,
    specVersion: result.specVersion,
    engineVersion: result.engineVersion,
    transcriptVersion: result.transcriptVersion,
  };
}

// ---------------------------------------------------------------------------------------------
// Catalogue metadata (model/column order + flags the committed host catalogue projection drops)
// ---------------------------------------------------------------------------------------------

function transcriptMetadata(models: Record<string, any>) {
  return {
    models: Object.values(models).map((model: any) => ({
      table_name: model.tableName,
      columns: Object.values(model.columns).map((column: any) => ({
        name: column.name,
        indexed: Boolean(column.indexed),
        nullable: Boolean(column.nullable),
      })),
      relations: Object.values(model.relations).map((relation: any) => relation.name),
      partitioned_by: model.partitionedBy ?? null,
      mandatory_filters: (model.optimizationRule.mandatoryFilterColumns ?? []).map((filter: any) => ({
        column: filter.column,
        allowed_operators: filter.allowedOperators,
        max_date_range_days: filter.maxDateRangeDays ?? null,
        rationale: filter.rationale,
      })),
      require_indexed_filter: Boolean(model.optimizationRule.requireIndexedFilter),
    })),
  };
}

const SOURCE = "core-back/engine/reportStudio/schemaCatalog.ts `buildSchemaCatalog()` via backend-rs/tools/report-transcripts/gen.ts";

const staffMetadata = {
  source: SOURCE,
  generated_at: EPOCH_ISO,
  ...transcriptMetadata(catalog.models),
};

function snakeModel(model: any) {
  return {
    model_name: model.modelName,
    table_name: model.tableName,
    domain: model.domain,
    columns: Object.fromEntries(
      Object.values(model.columns).map((column: any) => [
        column.name,
        {
          name: column.name,
          sensitivity: column.sensitivity,
          ...(column.redactionStrategy ? { redaction_strategy: column.redactionStrategy } : {}),
          ...(column.dbColumnName ? { db_column_name: column.dbColumnName } : {}),
          column_type: column.type,
          ...(column.enumName ? { enum_name: column.enumName } : {}),
          ...(column.minorUnitScale ? { minor_unit_scale: column.minorUnitScale } : {}),
        },
      ]),
    ),
    required_authorities: model.requiredAuthorities,
    natural_roles: model.naturalRoles,
    confidential_aml_only: Boolean(model.confidentialAmlOnly),
    ...(model.merchantScopable
      ? {
          merchant_scopable: {
            merchant_id_column: model.merchantScopable.merchantIdColumn,
            ...(model.merchantScopable.applicationIdColumn
              ? { application_id_column: model.merchantScopable.applicationIdColumn }
              : {}),
          },
        }
      : {}),
    relations: Object.fromEntries(
      Object.values(model.relations).map((relation: any) => [
        relation.name,
        {
          name: relation.name,
          target_model: relation.targetModel,
          cardinality: relation.cardinality,
          source_key: relation.sourceKey,
          target_key: relation.targetKey,
          ...(relation.keyPairs ? { key_pairs: relation.keyPairs } : {}),
        },
      ]),
    ),
    max_rows_returned: model.optimizationRule.maxRowsReturned,
  };
}

const merchantCatalog = {
  source: "core-back/engine/reportStudio/merchantHostConfig.ts `createMerchantReportHostConfig()`",
  generated_at: EPOCH_ISO,
  institutionName: merchantHost.institutionName,
  defaultCurrency: merchantHost.defaultCurrency,
  defaultTimezone: merchantHost.defaultTimezone,
  models: Object.fromEntries(
    Object.values(merchantHost.models).map((model: any) => [model.tableName, snakeModel(model)]),
  ),
  enums: Object.fromEntries(
    Object.entries(merchantHost.enums).map(([name, values]) => [name, [...(values as readonly string[])]]),
  ),
  transcript: { models: transcriptMetadata(merchantHost.models).models },
};

// ---------------------------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------------------------

const outputs = new Map<string, string>();
const sha = (text: string) => createHash("sha256").update(text).digest("hex");

const transcriptCases: Array<{
  name: string;
  kind?: string;
  domains?: string;
  models?: string;
  brief?: string;
  result: ReturnType<typeof buildReportAuthoringTranscript>;
}> = [
  {
    name: "report-full",
    result: adminTranscriptBody({}),
  },
  {
    name: "report-kind-lowercase",
    kind: "report",
    result: adminTranscriptBody({ kind: "report" }),
  },
  {
    name: "report-domains-two",
    domains: "PAYMENTS,MERCHANTS",
    result: adminTranscriptBody({ domains: "PAYMENTS,MERCHANTS" }),
  },
  {
    name: "report-domains-lowercase-and-spaces",
    domains: " ledger , merchants ",
    result: adminTranscriptBody({ domains: " ledger , merchants " }),
  },
  {
    name: "report-domains-all-invalid",
    domains: "nope,ledgerX",
    result: adminTranscriptBody({ domains: "nope,ledgerX" }),
  },
  {
    name: "report-models-two",
    models: "payment_attempts, merchants",
    result: adminTranscriptBody({ models: "payment_attempts, merchants" }),
  },
  {
    name: "report-models-empty-entries",
    models: " , ,payment_attempts, ",
    result: adminTranscriptBody({ models: " , ,payment_attempts, " }),
  },
  {
    name: "report-models-unknown",
    models: "not_a_model",
    result: adminTranscriptBody({ models: "not_a_model" }),
  },
  {
    name: "report-brief-only",
    brief: "Top 10 merchants by settled volume last month.",
    result: adminTranscriptBody({ brief: "Top 10 merchants by settled volume last month." }),
  },
  {
    name: "report-combined",
    domains: "LEDGER,PAYMENTS",
    models: "journal_lines,payment_attempts,merchants",
    brief: "Ledger movement and payment attempts for the selected merchants.",
    result: adminTranscriptBody({
      domains: "LEDGER,PAYMENTS",
      models: "journal_lines,payment_attempts,merchants",
      brief: "Ledger movement and payment attempts for the selected merchants.",
    }),
  },
  {
    name: "chrome-full",
    kind: "CHROME",
    result: adminTranscriptBody({ kind: "CHROME" }),
  },
  {
    name: "chrome-filters-ignored",
    kind: "chrome",
    domains: "PAYMENTS",
    models: "payment_attempts",
    brief: "ignored",
    result: adminTranscriptBody({
      kind: "chrome",
      domains: "PAYMENTS",
      models: "payment_attempts",
      brief: "ignored",
    }),
  },
];

const manifestCases = transcriptCases.map((entry) => {
  const markdown = entry.result.markdown;
  outputs.set(join(fixturesDir, `${entry.name}.md`), markdown);
  const expected = responseMeta(entry.result);
  return {
    name: entry.name,
    kind: entry.kind ?? null,
    domains: entry.domains ?? null,
    models: entry.models ?? null,
    brief: entry.brief ?? null,
    markdown_file: `${entry.name}.md`,
    markdown_sha256: sha(markdown),
    expected,
  };
});

outputs.set(
  join(fixturesDir, "manifest.json"),
  JSON.stringify(
    {
      generated_at: EPOCH_ISO,
      transcript_version: "1.1",
      chrome_transcript_version: "1.1",
      engine_version: "1.0.0",
      spec_version: "1.0",
      chrome_spec_version: "1.0",
      source: SOURCE,
      cases: manifestCases,
    },
    null,
    2,
  ),
);

// Merchant line (assets enabled/disabled + chrome) — the merchant module ships committed snapshots.
const merchantAssets = buildMerchantReportAuthoringTranscript(merchantHost, {
  generatedAt: GENERATED_AT,
  merchantAssetsEnabled: true,
});
const merchantNoAssets = buildMerchantReportAuthoringTranscript(merchantHost, {
  generatedAt: GENERATED_AT,
  merchantAssetsEnabled: false,
});
const merchantChrome = buildChromeAuthoringTranscript(merchantHost, {
  generatedAt: GENERATED_AT,
  merchantMode: true,
});
outputs.set(join(fixturesDir, "report-merchant-assets.md"), merchantAssets.markdown);
outputs.set(join(fixturesDir, "report-merchant-no-assets.md"), merchantNoAssets.markdown);
outputs.set(join(fixturesDir, "chrome-merchant.md"), merchantChrome.markdown);
outputs.set(
  join(fixturesDir, "merchant.json"),
  JSON.stringify(
    {
      generated_at: EPOCH_ISO,
      source: "core-back/engine/reportStudio/merchantHostConfig.ts + lib/reportEngineSdk/transcript/**",
      assets: {
        ...responseMeta(merchantAssets),
        markdown_file: "report-merchant-assets.md",
        sha256: sha(merchantAssets.markdown),
      },
      no_assets: {
        ...responseMeta(merchantNoAssets),
        markdown_file: "report-merchant-no-assets.md",
        sha256: sha(merchantNoAssets.markdown),
      },
      chrome: {
        ...responseMeta(merchantChrome),
        markdown_file: "chrome-merchant.md",
        sha256: sha(merchantChrome.markdown),
      },
    },
    null,
    2,
  ),
);

// ---------------------------------------------------------------------------------------------
// Migration prompts (fixed compatibility samples; the transcript body is a short placeholder so
// the prompt test is independent of the released transcript size — one end-to-end case embeds it)
// ---------------------------------------------------------------------------------------------

const oldReportSpec = {
  spec_kind: "REPORT_DESCRIPTOR",
  spec_version: "0.9",
  report: {
    code: "legacy-settlement-report",
    version: 3,
    category: "MERCHANT_SETTLEMENT",
    audience_scope: "BACKOFFICE_INTERNAL",
    classification: "INTERNAL",
  },
  inputs: [{ key: "periodRange", label_i18n_key: "input.period", type: "daterange", required: true }],
  datasets: [
    {
      dataset_id: "rows",
      description: "Legacy rows",
      from_model: "payment_attempts",
      from_alias: "t0",
      select: [{ alias: "count", column: "id", aggregate: "COUNT" }],
      limit: 10,
    },
  ],
  sections: [],
};

const oldChromeSpec = {
  spec_kind: "REPORT_CHROME",
  spec_version: "0.9",
  chrome: {
    code: "legacy-header",
    name: "Legacy Header",
    chrome_type: "HEADER",
    height_mm: 20,
    show_on_first_page: true,
    border_style: "THIN_RULE",
  },
  required_assets: [],
  i18n: { default_locale: "en", locales: { en: { "chrome.page": "Page" }, ar: { "chrome.page": "صفحة" } } },
  template: {
    html: "<div>{{institutionName}} — {{$t.chrome.page}}</div>",
    scoped_css: "",
    used_variables: ["institutionName", "pageNumber"],
  },
};

const reportCompatibility = {
  status: "NEEDS_MIGRATION",
  reasonCode: "ENGINE_MAJOR_VERSION_MISMATCH",
  message: "The report was authored for engine major 2; this engine is 1.0.0",
  storedEngineVersion: "2.0.0",
  storedSpecVersion: "0.9",
  currentEngineVersion: "1.0.0",
  currentSpecVersion: "1.0",
  declaredSpecVersion: "0.9",
  issues: [
    {
      path: "spec_version",
      code: "invalid_literal",
      message: "Expected \"1.0\"",
    },
    {
      path: "sections",
      code: "too_small",
      message: "Array must contain at least 1 element(s)",
    },
  ],
  promptAvailable: true,
};

const chromeCompatibility = {
  status: "NEEDS_MIGRATION",
  reasonCode: "CHROME_ENGINE_VERSION_MISMATCH",
  message: "The header/footer was authored for engine major 2; this engine is 1.0.0",
  storedEngineVersion: "2.0.0",
  storedSpecVersion: "0.9",
  currentEngineVersion: "1.0.0",
  currentSpecVersion: "1.0",
  declaredSpecVersion: "0.9",
  issues: [
    {
      path: "chrome.height_mm",
      code: "invalid_type",
      message: "Expected number, received string",
    },
  ],
  promptAvailable: true,
};

const placeholderTranscript = "## Target transcript (placeholder)\n\nBody line.\n";
const PLACEHOLDER_VERSION = "1.1";

const promptCases = [
  {
    name: "report",
    code: "legacy-settlement-report",
    version: 3,
    old_spec: oldReportSpec,
    compatibility: reportCompatibility,
    target_transcript: placeholderTranscript,
    target_transcript_version: PLACEHOLDER_VERSION,
    merchant_mode: false,
  },
  {
    name: "report-merchant",
    code: "legacy-merchant-summary",
    version: 7,
    old_spec: oldReportSpec,
    compatibility: reportCompatibility,
    target_transcript: placeholderTranscript,
    target_transcript_version: PLACEHOLDER_VERSION,
    merchant_mode: true,
  },
  {
    name: "chrome",
    code: "legacy-header",
    version: 2,
    old_spec: oldChromeSpec,
    compatibility: chromeCompatibility,
    target_transcript: placeholderTranscript,
    target_transcript_version: PLACEHOLDER_VERSION,
    merchant_mode: false,
  },
  {
    name: "report-empty-target-version",
    code: "legacy-settlement-report",
    version: 3,
    old_spec: oldReportSpec,
    compatibility: { ...reportCompatibility, status: "INVALID", reasonCode: null, message: "Unreadable", issues: [] },
    target_transcript: placeholderTranscript,
    target_transcript_version: "",
    merchant_mode: false,
  },
  {
    name: "chrome-no-issues",
    code: "legacy-footer",
    version: 1,
    old_spec: oldChromeSpec,
    compatibility: {
      ...chromeCompatibility,
      status: "INVALID",
      reasonCode: null,
      storedEngineVersion: null,
      storedSpecVersion: null,
      message: "Missing version metadata",
      issues: [],
    },
    target_transcript: placeholderTranscript,
    target_transcript_version: PLACEHOLDER_VERSION,
    merchant_mode: false,
  },
];

const promptManifest = promptCases.map((entry) => {
  const subject = entry.name.startsWith("chrome") ? "CHROME" : "REPORT";
  const prompt =
    entry.name.startsWith("chrome")
      ? buildChromeMigrationPrompt({
          code: entry.code,
          version: entry.version,
          oldSpec: entry.old_spec,
          compatibility: entry.compatibility as any,
          targetTranscript: entry.target_transcript,
          targetTranscriptVersion: entry.target_transcript_version,
        })
      : buildReportMigrationPrompt({
          code: entry.code,
          version: entry.version,
          oldSpec: entry.old_spec,
          compatibility: entry.compatibility as any,
          targetTranscript: entry.target_transcript,
          targetTranscriptVersion: entry.target_transcript_version,
          merchantMode: entry.merchant_mode,
        });
  outputs.set(join(promptsDir, `${entry.name}.md`), prompt);
  return { ...entry, subject, prompt_file: `${entry.name}.md`, prompt_sha256: sha(prompt) };
});

// One end-to-end prompt embedding the released full transcript.
outputs.set(
  join(promptsDir, "report-full-transcript.md"),
  buildReportMigrationPrompt({
    code: "legacy-settlement-report",
    version: 3,
    oldSpec: oldReportSpec,
    compatibility: reportCompatibility as any,
    targetTranscript: adminTranscriptBody({}).markdown,
    targetTranscriptVersion: "1.1",
  }),
);

outputs.set(
  join(promptsDir, "cases.json"),
  JSON.stringify(
    {
      generated_at: EPOCH_ISO,
      engine_version: "1.0.0",
      report_spec_version: "1.0",
      chrome_spec_version: "1.0",
      transcript_version: "1.1",
      cases: promptManifest,
      full_transcript: {
        name: "report-full-transcript",
        subject: "REPORT",
        code: "legacy-settlement-report",
        version: 3,
        old_spec: oldReportSpec,
        compatibility: reportCompatibility,
        target_transcript_version: "1.1",
        prompt_file: "report-full-transcript.md",
      },
    },
    null,
    2,
  ),
);

// Released snapshots committed beside the route modules.
outputs.set(
  join(repoRoot, "backend-rs/bins/core-rs/src/routes/admin_report_engine/transcript_admin.md"),
  adminTranscriptBody({}).markdown,
);
outputs.set(
  join(repoRoot, "backend-rs/bins/core-rs/src/routes/admin_report_engine/transcript_chrome_admin.md"),
  adminTranscriptBody({ kind: "CHROME" }).markdown,
);
outputs.set(
  join(repoRoot, "backend-rs/bins/core-rs/src/routes/merchant/transcript_merchant_assets.md"),
  merchantAssets.markdown,
);
outputs.set(
  join(repoRoot, "backend-rs/bins/core-rs/src/routes/merchant/transcript_merchant_no_assets.md"),
  merchantNoAssets.markdown,
);
outputs.set(
  join(repoRoot, "backend-rs/bins/core-rs/src/routes/merchant/transcript_chrome_merchant.md"),
  merchantChrome.markdown,
);

// Pinned catalogue metadata.
outputs.set(
  join(crateDir, "catalog_metadata.json"),
  `${JSON.stringify(staffMetadata, null, 2)}\n`,
);
outputs.set(
  join(crateDir, "merchant_catalog.json"),
  `${JSON.stringify(merchantCatalog, null, 2)}\n`,
);

// ---------------------------------------------------------------------------------------------
// Write or check
// ---------------------------------------------------------------------------------------------

const check = process.argv.includes("--check");
const failures: string[] = [];
for (const [path, content] of outputs) {
  const existing = existsSync(path) ? readFileSync(path, "utf8") : null;
  if (check) {
    if (existing !== content) failures.push(path);
    continue;
  }
  mkdirSync(dirname(path), { recursive: true });
  if (existing === content) {
    console.log(`unchanged ${path}`);
    continue;
  }
  writeFileSync(path, content);
  console.log(`wrote ${path}`);
}

if (check) {
  if (failures.length > 0) {
    for (const path of failures) console.error(`out of date: ${path}`);
    console.error(`${failures.length} report-transcript artefact(s) are out of date; run the generator without --check`);
    process.exit(1);
  }
  console.log(`report-transcript artefacts up to date (${outputs.size} files)`);
} else {
  console.log(`${outputs.size} report-transcript artefacts generated`);
}
