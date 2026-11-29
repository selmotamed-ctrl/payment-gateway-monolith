/*
 * Generates and checks the committed spec-importer artefacts for the Rust port.
 *
 * The Rust `pg-spec-importer` crate must reproduce the TypeScript builder byte for byte, so the
 * fixtures are generated from the TypeScript source itself, never hand-written:
 *
 *   crates/pg-spec-importer/assets/ai-integration-schema.json   z.toJSONSchema(…, { io: "input" })
 *   crates/pg-spec-importer/tests/fixtures/transcript-*.md      the transcript for every railKind
 *   crates/pg-spec-importer/tests/fixtures/transcript-*.json    the GET response body
 *   crates/pg-spec-importer/tests/fixtures/vocabulary.json      the closed sets
 *   crates/pg-spec-importer/tests/fixtures/transcript-manifest.json  sha256 per railKind
 *   crates/pg-spec-importer/tests/fixtures/schema-issues.json   the Zod issue corpus
 *   crates/pg-spec-importer/tests/fixtures/{otp,redirect}-spec.json  the gold-standard examples
 *
 * Usage (from the repository root):
 *   bun backend-rs/tools/spec-transcript/gen.ts           # write
 *   bun backend-rs/tools/spec-transcript/gen.ts --check   # verify (CI)
 */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { dirname, join, resolve } from "node:path";

const toolDir = dirname(new URL(import.meta.url).pathname);
const repoRoot = resolve(toolDir, "../../..");
const coreBack = join(repoRoot, "core-back");
const crateRoot = join(repoRoot, "backend-rs/crates/pg-spec-importer");

// Resolve zod from the core-back workspace (this tool lives outside it).
const zodPath = Bun.resolveSync("zod", coreBack);
const { z } = await import(zodPath);
const { IntegrationSpecSchema } = await import(join(coreBack, "engine/specImporter/specSchema.ts"));
const { buildTranscriptKit } = await import(join(coreBack, "engine/specImporter/TranscriptBuilder.ts"));

const generatedAt = new Date("2026-01-01T00:00:00.000Z");
const kinds = [undefined, "OTP_PULL", "REDIRECT", "EMBEDDED", "QR_DISPLAY", "PUSH_APPROVAL", "HYBRID"] as const;

const outputs = new Map<string, string>();

// 1. JSON Schema (the transcript embeds JSON.stringify(schema, null, 2) verbatim).
const jsonSchema = z.toJSONSchema(IntegrationSpecSchema, { io: "input", target: "draft-2020-12" });
outputs.set(join(crateRoot, "assets/ai-integration-schema.json"), JSON.stringify(jsonSchema, null, 2));

// 2. Transcripts + manifest + vocabulary.
const manifest: Record<string, unknown> = {};
for (const railKind of kinds) {
  const kit = buildTranscriptKit({ railKind, generatedAt });
  const key = railKind ?? "generic";
  outputs.set(join(crateRoot, `tests/fixtures/transcript-${key.toLowerCase()}.md`), kit.markdown);
  outputs.set(
    join(crateRoot, `tests/fixtures/transcript-${key.toLowerCase()}.json`),
    JSON.stringify({
      filename: kit.filename,
      contentType: kit.contentType,
      specVersion: kit.specVersion,
      markdown: kit.markdown,
      vocabulary: kit.vocabulary,
    }),
  );
  manifest[key] = {
    filename: kit.filename,
    contentType: kit.contentType,
    specVersion: kit.specVersion,
    markdownSha256: createHash("sha256").update(kit.markdown).digest("hex"),
  };
  if (key === "generic") {
    outputs.set(join(crateRoot, "tests/fixtures/vocabulary.json"), JSON.stringify(kit.vocabulary, null, 2));
  }
}
outputs.set(join(crateRoot, "tests/fixtures/transcript-manifest.json"), JSON.stringify(manifest, null, 2));

// 3. The gold-standard examples, extracted from the generated section 4.
const generic = outputs.get(join(crateRoot, "tests/fixtures/transcript-generic.md"))!;
const section = generic.split("## 4. Gold-standard examples")[1].split("## 5. Your task")[0];
const blocks = [...section.matchAll(/```json\n([\s\S]*?)\n```/g)].map((match) => match[1]);
outputs.set(join(crateRoot, "tests/fixtures/otp-spec.json"), JSON.stringify(JSON.parse(blocks[0]), null, 2));
outputs.set(join(crateRoot, "tests/fixtures/redirect-spec.json"), JSON.stringify(JSON.parse(blocks[1]), null, 2));

// 4. Zod issue corpus.
const base = {
  spec_version: "1.0",
  gateway: { code: "acme-otp", name: "Acme OTP", operator: "Acme", kind: "DIRECT" },
  environments: [
    { env: "SANDBOX", base_urls: { api: "https://sandbox.acme.ly" }, allowed_hosts: ["sandbox.acme.ly"] },
    { env: "LIVE", base_urls: { api: "https://api.acme.ly" }, allowed_hosts: ["api.acme.ly"] },
  ],
  auth: [
    { env: "SANDBOX", method: "API_KEY", apply: "HEADER" },
    { env: "LIVE", method: "API_KEY", apply: "HEADER" },
  ],
  rail: { code: "acme-otp", name_ar: "أكمي", name_en: "Acme OTP", collection_mode: "OTP_PULL" },
  flows: [
    {
      phase: "INITIATE",
      steps: [{ id: "verify-phone", type: "HTTP", method: "POST", url_template: "{api}/verify" }],
    },
  ],
  test_vectors: [
    { name: "v1", phase: "INITIATE", response: { ok: true }, expect: { status: "AWAITING_CUSTOMER" } },
  ],
};

type Case = { name: string; input: unknown };
const cases: Case[] = [{ name: "valid", input: base }];
const mutate = (name: string, change: (copy: any) => void): void => {
  const copy = structuredClone(base);
  change(copy);
  cases.push({ name, input: copy });
};

mutate("missing_gateway", (s) => { delete s.gateway; });
mutate("bad_spec_version", (s) => { s.spec_version = "2.0"; });
mutate("unknown_root_key", (s) => { s.extra = 1; });
mutate("gateway_code_uppercase", (s) => { s.gateway.code = "Acme"; });
mutate("gateway_code_short", (s) => { s.gateway.code = "a"; });
mutate("gateway_unknown_key", (s) => { s.gateway.bogus = true; });
mutate("gateway_missing_name", (s) => { delete s.gateway.name; });
mutate("country_long", (s) => { s.gateway.country = "LBY"; });
mutate("environments_empty", (s) => { s.environments = []; });
mutate("environment_bad_url", (s) => { s.environments[0].base_urls.api = "http://insecure.example"; });
mutate("environment_url_private", (s) => { s.environments[0].base_urls.api = "https://127.0.0.1"; });
mutate("environment_missing_base_urls", (s) => { delete s.environments[0].base_urls; });
mutate("environment_bad_env", (s) => { s.environments[0].env = "STAGING"; });
mutate("auth_empty", (s) => { s.auth = []; });
mutate("auth_bad_method", (s) => { s.auth[0].method = "OAUTH"; });
mutate("auth_missing_apply", (s) => { delete s.auth[0].apply; });
mutate("auth_token_endpoint_http", (s) => { s.auth[0].method = "TOKEN_ENDPOINT"; s.auth[0].token_endpoint = "http://x.example"; });
mutate("credential_key_too_long", (s) => { s.required_credentials = [{ key: "k".repeat(65) }]; });
mutate("credential_empty_key", (s) => { s.required_credentials = [{ key: "" }]; });
mutate("credential_bad_type", (s) => { s.required_credentials = [{ key: "a", type: "FILE" }]; });
mutate("settings_bad_scale", (s) => { s.settings = { amount_scale: 10000 }; });
mutate("settings_scale_not_int", (s) => { s.settings = { amount_scale: 100.5 }; });
mutate("settings_ttl_small", (s) => { s.settings = { session_ttl_seconds: 1 }; });
mutate("rail_missing", (s) => { delete s.rail; });
mutate("rail_bad_collection", (s) => { s.rail.collection_mode = "CASH"; });
mutate("rail_currency_long", (s) => { s.rail.currency = "LYDD"; });
mutate("rail_field_bad_regex", (s) => { s.rail_fields = [{ key: "Phone", type: "PHONE", label_ar: "ه", label_en: "P" }]; });
mutate("rail_field_bad_type", (s) => { s.rail_fields = [{ key: "phone", type: "EMAIL", label_ar: "ه", label_en: "P" }]; });
mutate("rail_route_bad_decimal", (s) => { s.rail_route = { min_amount: "1,5" }; });
mutate("rail_route_cost_bad_type", (s) => { s.rail_route = { cost_model: { calc_type: "MAGIC" } }; });
mutate("crypto_profile_bad_algorithm", (s) => { s.crypto_profiles = [{ name: "p", purpose: "OUTBOUND_SIGN", algorithm: "MD5", canonicalization_mode: "RAW_BODY" }]; });
mutate("crypto_profile_missing_canon", (s) => { s.crypto_profiles = [{ name: "p", purpose: "OUTBOUND_SIGN", algorithm: "SHA256" }]; });
mutate("flows_empty", (s) => { s.flows = []; });
mutate("flow_zero_steps", (s) => { s.flows[0].steps = []; });
mutate("flow_bad_phase", (s) => { s.flows[0].phase = "CONFIRM"; });
mutate("step_bad_type", (s) => { s.flows[0].steps[0].type = "SLEEP"; });
mutate("step_bad_id", (s) => { s.flows[0].steps[0].id = "Verify Phone"; });
mutate("step_http_bad_method", (s) => { s.flows[0].steps[0].method = "HEAD"; });
mutate("step_timeout_small", (s) => { s.flows[0].steps[0].timeout_ms = 10; });
mutate("step_parameter_bad_place", (s) => { s.flows[0].steps[0].parameters = [{ place: "COOKIE", key: "a", source: "ATTEMPT" }]; });
mutate("step_parameter_bad_source", (s) => { s.flows[0].steps[0].parameters = [{ place: "BODY", key: "a", source: "MAGIC" }]; });
mutate("step_parameter_bad_transform", (s) => { s.flows[0].steps[0].parameters = [{ place: "BODY", key: "a", source: "ATTEMPT", transforms: [{ op: "explode" }] }]; });
mutate("step_output_bad_store", (s) => { s.flows[0].steps[0].outputs = [{ name: "a", store_as: "NOWHERE" }]; });
mutate("step_status_bad_canonical", (s) => { s.flows[0].steps[0].status_rules = [{ selector: "s", op: "equals", canonical_status: "PAID" }]; });
mutate("channel_bad_token", (s) => { s.confirmation_channels = [{ type: "WEBHOOK", path_token: "short", verify_method: "HMAC_BODY" }]; });
mutate("channel_bad_type", (s) => { s.confirmation_channels = [{ type: "EMAIL", path_token: "abcdefgh", verify_method: "HMAC_BODY" }]; });
mutate("channel_ack_out_of_range", (s) => { s.confirmation_channels = [{ type: "WEBHOOK", path_token: "abcdefgh", verify_method: "HMAC_BODY", ack_status: 99 }]; });
mutate("error_map_bad_classification", (s) => { s.error_maps = [{ gateway_code: "x", canonical_error: "y", classification: "WHATEVER" }]; });
mutate("test_vector_bad_expect_status", (s) => { s.test_vectors[0].expect.status = "PAID"; });
mutate("test_vector_missing_response", (s) => { delete s.test_vectors[0].response; });
mutate("test_vector_no_name", (s) => { s.test_vectors[0].name = ""; });
cases.push({ name: "not_an_object", input: "string" });

const issueCorpus = cases.map((entry) => {
  const parsed = IntegrationSpecSchema.safeParse(entry.input);
  if (parsed.success) {
    return { name: entry.name, success: true, input: entry.input, data: parsed.data, issues: [] };
  }
  return {
    name: entry.name,
    success: false,
    input: entry.input,
    issues: parsed.error.issues.map((issue: any) => ({
      code: issue.code,
      path: issue.path,
      message: issue.message,
    })),
  };
});
outputs.set(join(crateRoot, "tests/fixtures/schema-issues.json"), JSON.stringify(issueCorpus, null, 2));

// ---- write or check -------------------------------------------------------
const check = process.argv.includes("--check");
let failures = 0;
for (const [path, content] of outputs) {
  if (check) {
    const existing = existsSync(path) ? readFileSync(path, "utf8") : null;
    if (existing !== content) {
      failures += 1;
      console.error(`out of date: ${path}`);
    }
  } else {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, content);
    console.log(`wrote ${path}`);
  }
}
if (check) {
  if (failures > 0) {
    console.error(`${failures} spec-importer artefact(s) are out of date; run the generator without --check`);
    process.exit(1);
  }
  console.log(`spec-importer artefacts up to date (${outputs.size} files)`);
}
