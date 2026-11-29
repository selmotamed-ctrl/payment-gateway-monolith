#!/usr/bin/env bun
/**
 * Seed-data snapshot generator (P9-T05).
 *
 * The TypeScript seed is the Track P contract. Instead of transcribing the 3,400-line blueprint
 * catalogue (and the platform settings, guide copy and chrome specs) into Rust and risking a typo,
 * this tool imports the TypeScript modules and writes their data verbatim into
 * `bins/core-rs/src/seed/data/*.json`. The Rust seeder embeds those files with `include_str!` and
 * inserts them; every behavioural rule (upsert keys, ordering, delete-and-recreate) is Rust code.
 *
 * The inline arrays of `prisma/seed.ts` (admin users, notification templates, reporting rules) are
 * read from the transpiled module so they stay part of the same contract.
 *
 * Usage:
 *   bun backend-rs/tools/seed-snapshot/gen.ts           # write the snapshots
 *   bun backend-rs/tools/seed-snapshot/gen.ts --check   # fail when a snapshot is stale
 */
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync, mkdirSync, existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

const ROOT = resolve(import.meta.dir, "../../..");
const CORE = join(ROOT, "core-back");
const OUT = join(ROOT, "backend-rs/bins/core-rs/src/seed/data");
const check = process.argv.includes("--check");

const sha256 = (value: string): string => createHash("sha256").update(value).digest("hex");

const sourceDigest = (path: string): string => sha256(readFileSync(join(CORE, path), "utf8"));

/* ------------------------------------------------------------------------- *
 * prisma/seed.ts inline arrays (transpile, then evaluate the literal)
 * ------------------------------------------------------------------------- */

type Json = unknown;

const seedSource = readFileSync(join(CORE, "prisma/seed.ts"), "utf8");
const transpiled = new Bun.Transpiler({ loader: "ts" }).transformSync(seedSource);

const extractConst = (name: string): Json => {
  const marker = `const ${name} = `;
  const start = transpiled.indexOf(marker);
  if (start < 0) throw new Error(`seed.ts: ${name} not found in the transpiled source`);
  const from = start + marker.length;
  const open = transpiled.indexOf("[", from);
  if (open < 0 || transpiled.slice(from, open).trim().length > 0) {
    throw new Error(`seed.ts: ${name} is not an array literal`);
  }
  let depth = 0;
  let inString: string | null = null;
  let escaped = false;
  for (let i = open; i < transpiled.length; i += 1) {
    const ch = transpiled[i]!;
    if (inString) {
      if (escaped) escaped = false;
      else if (ch === "\\") escaped = true;
      else if (ch === inString) inString = null;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") {
      inString = ch;
      continue;
    }
    if (ch === "[") depth += 1;
    if (ch === "]") {
      depth -= 1;
      if (depth === 0) {
        const literal = transpiled.slice(open, i + 1);
        // eslint-disable-next-line no-new-func
        return new Function(`return (${literal});`)() as Json;
      }
    }
  }
  throw new Error(`seed.ts: ${name} array is not terminated`);
};

const adminUsers = extractConst("adminUsers");
const notificationTemplates = extractConst("notificationTemplates");
const reportingRuleSeeds = extractConst("reportingRuleSeeds");

/* ------------------------------------------------------------------------- *
 * Imported modules
 * ------------------------------------------------------------------------- */

const { platformSettings } = await import(join(CORE, "prisma/platformSettingsSeed.ts"));
const { BLUEPRINT_CATALOG, RAIL_CAPABILITIES } = await import(
  join(CORE, "prisma/seedBlueprints.ts")
);
const { DEFAULT_SUPPORT_CONFIG, RAIL_HELP_GUIDES } = await import(
  join(CORE, "prisma/seedGuides.ts")
);
const { DEFAULT_HEADER_CHROME, DEFAULT_FOOTER_CHROME } = await import(
  join(CORE, "engine/reportStudio/seedDefaultChromeSpecs.ts")
);

/* ------------------------------------------------------------------------- *
 * Derived artefacts the TS seeder computes at run time
 * ------------------------------------------------------------------------- */

const GATEWAY_VERSION_NUMBER = 1;

const contentHashFor = (blueprintKey: string, gatewayCode: string): string =>
  sha256(`${blueprintKey}:${gatewayCode}:v${GATEWAY_VERSION_NUMBER}`);

const snapshotFor = (blueprint: any, gateway: any): string =>
  JSON.stringify({
    blueprintKey: blueprint.key,
    gatewayCode: gateway.code,
    versionNumber: GATEWAY_VERSION_NUMBER,
    kind: gateway.kind,
    auth: gateway.auth,
    settings: gateway.settings,
    cryptoProfiles: gateway.cryptoProfiles.map((profile: any) => profile.name),
    flows: gateway.flows.map((flow: any) => ({
      phase: flow.phase,
      subMode: flow.subMode ?? null,
      railCode: flow.railCode ?? null,
      steps: flow.steps.map((entry: any) => ({
        name: entry.name,
        type: entry.type,
        sideEffect: entry.sideEffect,
        retryPolicy: entry.retryPolicy,
        pointOfNoReturn: entry.pointOfNoReturn,
      })),
    })),
    channels: gateway.channels.map((channel: any) => channel.pathToken),
  });

const blueprintSnapshots: Record<string, Record<string, { contentHash: string; snapshot: string }>> = {};
for (const blueprint of BLUEPRINT_CATALOG as any[]) {
  blueprintSnapshots[blueprint.key] = {};
  for (const gateway of blueprint.gateways) {
    blueprintSnapshots[blueprint.key]![gateway.code] = {
      contentHash: contentHashFor(blueprint.key, gateway.code),
      snapshot: snapshotFor(blueprint, gateway),
    };
  }
}

const chrome = (spec: any) => ({
  spec,
  specSha256: sha256(JSON.stringify(spec)),
  supportedLocales: Object.keys(spec.i18n.locales),
});

/* ------------------------------------------------------------------------- *
 * Output
 * ------------------------------------------------------------------------- */

const payloads: Record<string, string> = {
  "admin-users.json": JSON.stringify(adminUsers, null, 2),
  "notification-templates.json": JSON.stringify(notificationTemplates, null, 2),
  "reporting-rules.json": JSON.stringify(reportingRuleSeeds, null, 2),
  "platform-settings.json": JSON.stringify(platformSettings, null, 2),
  "blueprints.json": JSON.stringify(
    { catalogue: BLUEPRINT_CATALOG, railCapabilities: RAIL_CAPABILITIES },
    null,
    2
  ),
  "blueprint-snapshots.json": JSON.stringify(blueprintSnapshots, null, 2),
  "guides.json": JSON.stringify(
    { supportConfig: DEFAULT_SUPPORT_CONFIG, railHelpGuides: RAIL_HELP_GUIDES },
    null,
    2
  ),
  "chrome-header-v1.json": JSON.stringify(chrome(DEFAULT_HEADER_CHROME), null, 2),
  "chrome-footer-v1.json": JSON.stringify(chrome(DEFAULT_FOOTER_CHROME), null, 2),
};

const sources: Record<string, string> = {
  "core-back/prisma/seed.ts": sourceDigest("prisma/seed.ts"),
  "core-back/prisma/platformSettingsSeed.ts": sourceDigest("prisma/platformSettingsSeed.ts"),
  "core-back/prisma/seedBlueprints.ts": sourceDigest("prisma/seedBlueprints.ts"),
  "core-back/prisma/seedGuides.ts": sourceDigest("prisma/seedGuides.ts"),
  "core-back/prisma/seedGlAccounts.ts": sourceDigest("prisma/seedGlAccounts.ts"),
  "core-back/prisma/seedFakeRails.ts": sourceDigest("prisma/seedFakeRails.ts"),
  "core-back/engine/reportStudio/seedDefaultChromeSpecs.ts": sourceDigest(
    "engine/reportStudio/seedDefaultChromeSpecs.ts"
  ),
  "core-back/lib/communication/templates.ts": sourceDigest("lib/communication/templates.ts"),
};

const meta = {
  generatedBy: "backend-rs/tools/seed-snapshot/gen.ts",
  gatewayVersionNumber: GATEWAY_VERSION_NUMBER,
  // Hash the exact committed bytes (the writer appends one newline to every file).
  files: Object.fromEntries(
    Object.entries(payloads).map(([name, body]) => [name, sha256(`${body}\n`)])
  ),
  sourceDigests: sources,
};
payloads["meta.json"] = JSON.stringify(meta, null, 2);

mkdirSync(OUT, { recursive: true });
const stale: string[] = [];
for (const [name, body] of Object.entries(payloads)) {
  const path = join(OUT, name);
  const next = `${body}\n`;
  const current = existsSync(path) ? readFileSync(path, "utf8") : null;
  if (current !== next) {
    stale.push(name);
    if (!check) writeFileSync(path, next);
  }
}

if (check && stale.length > 0) {
  console.error(`seed snapshots are stale: ${stale.join(", ")}`);
  console.error("run: bun backend-rs/tools/seed-snapshot/gen.ts");
  process.exit(1);
}

const counts = {
  adminUsers: (adminUsers as unknown[]).length,
  notificationTemplates: (notificationTemplates as unknown[]).length,
  platformSettings: (platformSettings as unknown[]).length,
  blueprints: (BLUEPRINT_CATALOG as unknown[]).length,
  gateways: (BLUEPRINT_CATALOG as any[]).reduce((n, b) => n + b.gateways.length, 0),
  rails: (BLUEPRINT_CATALOG as any[]).reduce((n, b) => n + b.rails.length, 0),
  railHelpGuides: Object.keys(RAIL_HELP_GUIDES).length,
};
console.log(`${check ? "checked" : "wrote"} ${Object.keys(payloads).length} snapshot file(s): ${JSON.stringify(counts)}`);
