/**
 * Additional cross-implementation vectors (chapter 8 §2 of the Rust/ntex port plan).
 *
 * Every builder imports the REAL TypeScript module it covers. Modules that boot the core
 * environment (the auth modules validate `DATABASE_URL`, the mTLS paths and `KMS_MASTER_KEY` at
 * import time) are imported dynamically *after* this file installs a dummy environment. Nothing
 * connects: the placeholder database points at 127.0.0.1:9 and no module opens a socket on import.
 *
 * Inputs are fixed constants: no wall clock, no `Math.random`, no host names. Randomised
 * cryptographic payloads (if a builder ever adds one) must be reused from the committed file the
 * same way `vault.json`/`pgos1.json` are.
 */

import { Buffer } from "node:buffer";
import { createHash, createHmac, hkdfSync } from "node:crypto";

import { contentDisposition } from "../../../../core-back/lib/contentDisposition.ts";
import { TransformPipeline, type TransformPipe } from "../../../../core-back/engine/transforms/TransformPipeline.ts";
import { executeTransformPipeline } from "../../../../core-back/lib/reportEngineSdk/compiler/TransformPipelineExecutor.ts";
import { encodeListCursor, buildListQuery } from "../../../../core-back/lib/listQuery.ts";
import { buildTranscriptKit } from "../../../../core-back/engine/specImporter/TranscriptBuilder.ts";
import { z } from "../../../../core-back/node_modules/zod/index.js";
import { IntegrationSpecSchema } from "../../../../core-back/engine/specImporter/specSchema.ts";
import {
  VELOCITY_FAILURE_POLICIES,
  VELOCITY_LUA_SCRIPT,
  parseVelocityFailurePolicy,
} from "../../../../core-back/lib/storageEngine/redisCacheAndVelocityAdapter.ts";
import {
  arabicDigitsToAscii,
  nameSimilarity,
  normalizeArabicName,
  normalizeArabicText,
  normalizeIdentifier,
  tokenizeName,
} from "../../../../core-back/engine/guards/ScreeningProvider.ts";
import {
  buildQuestionState,
  mulberry32,
  pickQuestions,
  seedFor,
  seededShuffle,
} from "../../../../core-back/engine/academy/examEngine.ts";
import {
  assertNoTippingOff,
  extractTemplateVariables,
  redactAmlPayload,
  renderTemplate,
} from "../../../../core-back/engine/compliance/tippingOff.ts";
import { ensureCommunicationTemplates } from "../../../../core-back/lib/communication/templates.ts";
import { computeAuditRowHash, computeAuditRowHashFromText, stableJson } from "../../../../core-back/lib/storageEngine/auditAndLogAdapters.ts";
import {
  deriveManifestKey,
  derivePayloadKey,
  ENVELOPE_MAGIC,
  ENVELOPE_VERSION,
  HEADER_BYTES,
  IV_BYTES,
  masterKeyFromHex,
  SALT_BYTES,
  signManifest,
  signText,
  TAG_BYTES,
  verifyManifestSignature,
} from "../../../../deploy/backup-daemon/src/cryptoEnvelope.ts";
import { stableJson as backupStableJson } from "../../../../deploy/backup-daemon/src/util.ts";

import { buildFlowTransitions } from "./flow-transitions.ts";
import type { VectorCase } from "./io.ts";
import { buildOutboxPayloads } from "./outbox-payloads.ts";

export const GOLDEN_MASTER_KEY = "0123456789abcdef0123456789abcdef";

/** Placeholder values only: the auth modules validate the shape at import time and never connect. */
const installDummyEnvironment = (): void => {
  process.env.DATABASE_URL ??= "postgresql://golden:golden@127.0.0.1:9/golden_vectors";
  process.env.MTLS_CA_CERT_PATH ??= "/nonexistent/golden-vectors-ca.pem";
  process.env.MTLS_SERVER_CERT_PATH ??= "/nonexistent/golden-vectors-server.pem";
  process.env.MTLS_SERVER_KEY_PATH ??= "/nonexistent/golden-vectors-server.key";
  process.env.KMS_MASTER_KEY = GOLDEN_MASTER_KEY;
  delete process.env.KMS_KEYS_JSON;
};

export interface ExtraVector {
  name: string;
  contract: string;
  cases: VectorCase[];
  extras?: Record<string, unknown>;
  notes?: readonly string[];
}

const sha256 = (value: string): string => createHash("sha256").update(value, "utf8").digest("hex");
const sha1 = (value: string): string => createHash("sha1").update(value, "utf8").digest("hex");

// ---------------------------------------------------------------------------
// content-disposition.json
// ---------------------------------------------------------------------------

const DISPOSITION_CASES: readonly {
  id: string;
  kind: "attachment" | "inline";
  fileName: string | null;
  fallbackName?: string;
}[] = [
  { id: "cd-01-plain", kind: "attachment", fileName: "report.pdf" },
  { id: "cd-02-arabic", kind: "attachment", fileName: "تقرير-فبراير.pdf" },
  { id: "cd-03-quotes", kind: "attachment", fileName: 'my "final" report.pdf' },
  { id: "cd-04-colons", kind: "attachment", fileName: "state:2026-01-02?.pdf" },
  { id: "cd-05-windows-path", kind: "attachment", fileName: "C:\\temp\\evidence.pdf" },
  { id: "cd-06-unix-path", kind: "attachment", fileName: "/var/tmp/evidence.pdf" },
  { id: "cd-07-controls", kind: "attachment", fileName: "line\nbreak\tand\u0000nul.pdf" },
  { id: "cd-08-empty", kind: "attachment", fileName: "" },
  { id: "cd-09-null", kind: "attachment", fileName: null },
  { id: "cd-10-dots", kind: "attachment", fileName: ".." },
  { id: "cd-11-only-symbols", kind: "attachment", fileName: '"""***"""' },
  { id: "cd-12-extension-only", kind: "attachment", fileName: "تقرير.pdf" },
  { id: "cd-13-emoji", kind: "attachment", fileName: "report-😀-v2.pdf" },
  { id: "cd-14-inline", kind: "inline", fileName: "preview.html" },
  { id: "cd-15-fallback", kind: "attachment", fileName: "***", fallbackName: "statement" },
  { id: "cd-16-long", kind: "attachment", fileName: `${"ا".repeat(199)}x.pdf` },
  { id: "cd-17-longer", kind: "attachment", fileName: `${"a".repeat(205)}.pdf` },
  { id: "cd-18-spaces", kind: "attachment", fileName: "  spaced name .pdf  " },
  { id: "cd-19-only-backslash", kind: "attachment", fileName: "\\" },
  { id: "cd-20-only-forward-slash", kind: "attachment", fileName: "/" },
];

const buildContentDisposition = (): ExtraVector => ({
  name: "content-disposition.json",
  contract:
    "core-back/lib/contentDisposition.ts contentDisposition(kind, fileName, fallbackName): RFC 6266 header value. The name is cleaned (control characters -> space, last path segment, trim, 200 chars), rendered as printable ASCII with quotes/backslashes/control/path separators replaced by '_' and runs of '_' collapsed. filename* carries the RFC 5987 UTF-8 form only when it differs from the ASCII name; a name with no ASCII letter or digit in its stem falls back to fallbackName plus the plain extension.",
  cases: DISPOSITION_CASES.map((entry) => ({
    id: entry.id,
    kind: entry.kind,
    fileName: entry.fileName,
    fallbackName: entry.fallbackName ?? "download",
    expected: contentDisposition(entry.kind, entry.fileName, entry.fallbackName ?? "download"),
  })),
});

// ---------------------------------------------------------------------------
// screening.json
// ---------------------------------------------------------------------------

const SCREENING_NAMES = [
  "Mohamed Ali",
  "Mohammed Ali",
  "Muhammad Ali",
  "Mohamed  Ali",
  "MOHAMED ALI",
  "Mohamed Alii",
  "Ali Mohamed",
  "محمد علي",
  "محمد على",
  "محمّد علي",
  "محمد  علي",
  "محمد علي ",
  "مُحَمَّد عَلِيّ",
  "محمد على حسن",
  "حسن محمد علي",
  "أحمد سالم",
  "احمد سالم",
  "إبراهيم",
  "ابراهيم",
  "Ibrahim",
  "Ibraheem",
  "عبد الله",
  "عبدالله",
  "Abdullah",
  "Abd Allah",
  "سارة أحمد",
  "Sara Ahmed",
  "ساره احمد",
  "ليلى",
  "Layla",
  "Laila",
  "يوسف",
  "Yousef",
  "Yusuf",
  "خالد",
  "Khalid",
  "Khalil",
  "زينب",
  "Zainab",
  "Zaynab",
] as const;

const buildScreening = (): ExtraVector => {
  const cases: VectorCase[] = [];
  let index = 0;
  for (const name of SCREENING_NAMES) {
    index += 1;
    cases.push({
      id: `screening-normalise-${String(index).padStart(3, "0")}`,
      kind: "normalise",
      input: name,
      normalizedText: normalizeArabicText(name),
      normalizedName: normalizeArabicName(name),
      tokens: tokenizeName(name),
      identifier: normalizeIdentifier(name),
      asciiDigits: arabicDigitsToAscii(name),
    });
  }

  let pairIndex = 0;
  for (const left of SCREENING_NAMES) {
    for (const right of SCREENING_NAMES) {
      if (right < left) continue;
      pairIndex += 1;
      cases.push({
        id: `screening-similarity-${String(pairIndex).padStart(3, "0")}`,
        kind: "similarity",
        left,
        right,
        similarity: nameSimilarity(left, right),
      });
    }
  }

  return {
    name: "screening.json",
    contract:
      "core-back/engine/guards/ScreeningProvider.ts Arabic normalisation and name similarity. normalizeArabicText: Arabic-Indic digits to ASCII, zero-width/diacritics/tatweel removed, alef variants -> alef, waw/yeh variants, teh marbuta -> heh, non-letter -> space, whitespace collapsed, lower-cased. normalizeArabicName additionally drops empty tokens; tokenizeName splits on spaces; normalizeIdentifier strips whitespace, hyphen, dot and parentheses and lower-cases; nameSimilarity returns 100/92/88/levenshtein percentage.",
    cases,
  };
};

// ---------------------------------------------------------------------------
// audit-hash.json
// ---------------------------------------------------------------------------

interface AuditCaseInput {
  id: string;
  createdAt: string;
  actorId: string;
  action: string;
  entityType: string;
  entityId: string;
  beforeJson: unknown;
  afterJson: unknown;
}

const AUDIT_CASES: readonly AuditCaseInput[] = [
  {
    id: "aud-01-basic",
    createdAt: "2026-01-02T03:04:05.678Z",
    actorId: "user-1",
    action: "PAYMENT_SUCCEEDED",
    entityType: "payment_attempt",
    entityId: "attempt-1",
    beforeJson: { state: "AUTHORIZING" },
    afterJson: { state: "SUCCEEDED", amount: "10.0000" },
  },
  {
    id: "aud-02-null-json",
    createdAt: "2026-01-02T03:04:05.000Z",
    actorId: "system",
    action: "JOB_STARTED",
    entityType: "job",
    entityId: "job-1",
    beforeJson: null,
    afterJson: null,
  },
  {
    id: "aud-03-arabic",
    createdAt: "2026-02-03T04:05:06.007Z",
    actorId: "مستخدم-1",
    action: "MERCHANT_UPDATED",
    entityType: "merchant",
    entityId: "تاجر-1",
    beforeJson: { name: "شركة النور", tags: ["أ", "ب"] },
    afterJson: { name: "شركة النور الجديدة", tags: ["أ", "ب", "ج"] },
  },
  {
    id: "aud-04-nested",
    createdAt: "2026-03-04T05:06:07.089Z",
    actorId: "user-2",
    action: "SETTINGS_CHANGED",
    entityType: "platform_setting",
    entityId: "screening.fail_closed",
    beforeJson: { value: { enabled: true, limits: { count: 5, amount: "100.0000" } } },
    afterJson: { value: { enabled: false, limits: { count: 7, amount: null } } },
  },
  {
    id: "aud-05-array-root",
    createdAt: "2026-04-05T06:07:08.090Z",
    actorId: "user-3",
    action: "BULK_UPDATE",
    entityType: "gateway",
    entityId: "gw-1",
    beforeJson: [1, 2, 3],
    afterJson: [{ b: 2, a: 1 }, null, true],
  },
  {
    id: "aud-06-unicode-keys",
    createdAt: "2026-05-06T07:08:09.010Z",
    actorId: "user-4",
    action: "NOTE_ADDED",
    entityType: "operator_case",
    entityId: "case-1",
    beforeJson: {},
    afterJson: { "سبب": "مراجعة", "emoji😀": "ok", "a b": 1 },
  },
  {
    id: "aud-07-prev-hash",
    createdAt: "2026-06-07T08:09:10.011Z",
    actorId: "user-5",
    action: "APPROVAL_GRANTED",
    entityType: "approval_request",
    entityId: "approval-1",
    beforeJson: { state: "PENDING" },
    afterJson: { state: "APPROVED" },
  },
];

const buildAuditHash = (): ExtraVector => {
  const cases: VectorCase[] = [];
  let previous = "GENESIS";
  for (const entry of AUDIT_CASES) {
    const row = {
      id: entry.id,
      createdAt: new Date(entry.createdAt),
      actorId: entry.actorId,
      action: entry.action,
      entityType: entry.entityType,
      entityId: entry.entityId,
      beforeJson: entry.beforeJson,
      afterJson: entry.afterJson,
    };
    const beforeJsonText = stableJson(entry.beforeJson);
    const afterJsonText = stableJson(entry.afterJson);
    const rowHash = computeAuditRowHash(previous, row);
    const rowHashFromText = computeAuditRowHashFromText(previous, row, beforeJsonText, afterJsonText);
    if (rowHash !== rowHashFromText) {
      throw new Error(`audit vector ${entry.id}: stableJson path and text path disagree`);
    }
    cases.push({
      id: entry.id,
      kind: "row",
      previousHash: previous,
      createdAt: entry.createdAt,
      actorId: entry.actorId,
      action: entry.action,
      entityType: entry.entityType,
      entityId: entry.entityId,
      beforeJson: entry.beforeJson,
      afterJson: entry.afterJson,
      beforeJsonText,
      afterJsonText,
      rowHash,
      rowHashFromText,
    });
    previous = rowHash;
  }

  const textCases: readonly { id: string; before: string; after: string }[] = [
    { id: "aud-text-01-pg-jsonb", before: '{"a": 1, "b": [2, 3]}', after: '{"a": 2}' },
    { id: "aud-text-02-empty", before: "", after: "" },
    { id: "aud-text-03-unicode", before: '{"name": "نور"}', after: '{"name": "نور 2"}' },
    { id: "aud-text-04-literals", before: "null", after: "[]" },
  ];
  for (const entry of textCases) {
    const base = {
      id: entry.id,
      createdAt: new Date("2026-07-08T09:10:11.012Z"),
      actorId: "system",
      action: "TEXT_ROW",
      entityType: "probe",
      entityId: entry.id,
      beforeJson: null,
      afterJson: null,
    };
    cases.push({
      id: entry.id,
      kind: "text",
      previousHash: "0".repeat(64),
      createdAt: base.createdAt.toISOString(),
      actorId: base.actorId,
      action: base.action,
      entityType: base.entityType,
      entityId: base.entityId,
      beforeJsonText: entry.before,
      afterJsonText: entry.after,
      rowHash: computeAuditRowHashFromText("0".repeat(64), base, entry.before, entry.after),
    });
  }

  const stableCases: readonly { id: string; value: unknown }[] = [
    { id: "stable-01-null", value: null },
    { id: "stable-02-string", value: "text" },
    { id: "stable-03-number", value: 1.5 },
    { id: "stable-04-array", value: [3, 1, 2] },
    { id: "stable-05-object", value: { b: 2, a: 1 } },
    { id: "stable-06-nested", value: { z: { b: 2, a: 1 }, a: [{ d: 4, c: 3 }] } },
    { id: "stable-07-unicode", value: { "م": 1, "ا": 2 } },
    { id: "stable-08-bool", value: [true, false, null] },
  ];
  for (const entry of stableCases) {
    cases.push({
      id: entry.id,
      kind: "stableJson",
      value: entry.value,
      text: stableJson(entry.value),
    });
  }

  return {
    name: "audit-hash.json",
    contract:
      "core-back/lib/storageEngine/auditAndLogAdapters.ts stableJson and computeAuditRowHash(FromText): SHA-256 hex of [prevHash, id, createdAt.toISOString(), actorId, action, entityType, entityId, beforeJsonText, afterJsonText].join('|'); stableJson sorts object keys with JS .sort() and keeps array order, null -> 'null'. The text variant takes the exact PostgreSQL jsonb text.",
    cases,
  };
};

// ---------------------------------------------------------------------------
// cursor.json
// ---------------------------------------------------------------------------

type CursorTaggedValue =
  | { type: "text"; value: string }
  | { type: "number"; value: number }
  | { type: "bool"; value: boolean }
  | { type: "date"; value: string }
  | { type: "numeric"; value: string };

interface CursorCaseInput {
  id: string;
  fields: readonly { path: string; direction: "asc" | "desc" }[];
  values: readonly CursorTaggedValue[];
}

const CURSOR_CASES: readonly CursorCaseInput[] = [
  {
    id: "cur-01-createdAt-id",
    fields: [{ path: "createdAt", direction: "desc" }, { path: "id", direction: "desc" }],
    values: [
      { type: "date", value: "2026-01-02T03:04:05.678Z" },
      { type: "text", value: "11111111-1111-4111-8111-111111111111" },
    ],
  },
  {
    id: "cur-02-text",
    fields: [{ path: "email", direction: "asc" }],
    values: [{ type: "text", value: "merchant+tag@example.com" }],
  },
  {
    id: "cur-03-arabic",
    fields: [{ path: "name", direction: "asc" }],
    values: [{ type: "text", value: "شركة النور" }],
  },
  {
    id: "cur-04-number",
    fields: [{ path: "score", direction: "desc" }],
    values: [{ type: "number", value: 1.5 }],
  },
  {
    id: "cur-05-bool",
    fields: [{ path: "active", direction: "asc" }],
    values: [{ type: "bool", value: true }],
  },
  {
    id: "cur-06-numeric",
    fields: [{ path: "amount", direction: "desc" }],
    values: [{ type: "numeric", value: "123.45" }],
  },
  {
    id: "cur-07-mixed",
    fields: [
      { path: "createdAt", direction: "desc" },
      { path: "amount", direction: "desc" },
      { path: "id", direction: "desc" },
    ],
    values: [
      { type: "date", value: "2026-11-29T00:00:00.000Z" },
      { type: "numeric", value: "-0.0001" },
      { type: "text", value: "attempt-1" },
    ],
  },
];

const decodeTagged = (value: CursorTaggedValue): unknown => {
  switch (value.type) {
    case "text":
      return value.value;
    case "number":
      return value.value;
    case "bool":
      return value.value;
    case "date":
      return new Date(value.value);
    case "numeric": {
      // decimal.js instance: encodeCursorValue keeps the exact decimal text under {n}.
      const decimal = requireDecimal();
      return new decimal(value.value);
    }
  }
};

let decimalConstructor: any;
const requireDecimal = (): any => {
  if (!decimalConstructor) {
    // eslint-disable-next-line @typescript-eslint/no-var-requires
    decimalConstructor = require("../../../../core-back/node_modules/decimal.js/decimal.js");
  }
  return decimalConstructor;
};

const buildCursor = (): ExtraVector => {
  const cases: VectorCase[] = [];
  for (const entry of CURSOR_CASES) {
    const values = entry.values.map(decodeTagged);
    const token = encodeListCursor({ fields: entry.fields as never }, Object.fromEntries(
      entry.fields.map((field, index) => [field.path, values[index]]),
    ));
    if (!token) {
      throw new Error(`cursor vector ${entry.id}: encodeListCursor returned undefined`);
    }
    cases.push({
      id: entry.id,
      kind: "encode",
      fields: entry.fields,
      values: entry.values,
      token,
    });
  }

  const spec = {
    sortable: { createdAt: "createdAt" },
    defaultSort: { createdAt: "desc" },
    keysetFields: ["createdAt", "id"],
  };
  const valid = cases.find((entry) => entry.id === "cur-01-createdAt-id")!;
  const validToken = String(valid.token);
  const validShape = JSON.parse(Buffer.from(validToken, "base64url").toString("utf8"));
  const invalidTokens: readonly { id: string; token: string; reason: string }[] = [
    { id: "cursor-query-01-valid", token: validToken, reason: "valid" },
    { id: "cursor-query-02-trailing", token: `${validToken}x`, reason: "base64 invalid" },
    { id: "cursor-query-03-empty", token: "", reason: "empty" },
    { id: "cursor-query-04-not-json", token: Buffer.from("not json", "utf8").toString("base64url"), reason: "not JSON" },
    { id: "cursor-query-05-not-array", token: Buffer.from(JSON.stringify({ a: 1 }), "utf8").toString("base64url"), reason: "not array" },
    { id: "cursor-query-06-wrong-length", token: Buffer.from(JSON.stringify([validShape[0]]), "utf8").toString("base64url"), reason: "wrong arity" },
    { id: "cursor-query-07-bad-object", token: Buffer.from(JSON.stringify([{ x: 1 }, { d: "2026-01-01T00:00:00.000Z" }]), "utf8").toString("base64url"), reason: "bad date wrapper" },
    { id: "cursor-query-08-too-long", token: "a".repeat(2049), reason: "over 2048 chars" },
  ];
  for (const entry of invalidTokens) {
    const built = buildListQuery({ page: "2", pageSize: "25", cursor: entry.token }, spec as never);
    cases.push({
      id: entry.id,
      kind: "query",
      token: entry.token,
      reason: entry.reason,
      cursorApplied: built.cursorApplied,
      skip: built.skip,
      page: built.page,
      pageSize: built.pageSize,
    });
  }

  return {
    name: "cursor.json",
    contract:
      "core-back/lib/listQuery.ts encodeListCursor/decodeListCursor: base64url(JSON array of sort values). A value is a string, boolean or finite number; Date -> {d: ISO}; bigint/Decimal -> {n: exact string}. decode rejects >2048 chars, malformed base64/JSON, a non-array, the wrong arity and an invalid {d}/{n} wrapper; buildListQuery then falls back to offset paging (cursorApplied=false).",
    cases,
  };
};

// ---------------------------------------------------------------------------
// transforms.json
// ---------------------------------------------------------------------------

interface TransformCaseInput {
  id: string;
  value: unknown;
  pipes: readonly TransformPipe[];
  templateValues?: Record<string, unknown>;
  hashOutputEncoding?: "BASE64" | "HEX_LOWER" | "HEX_UPPER";
  expected?: unknown;
}

const GOLDEN_RSA_PRIVATE_KEY = `-----BEGIN PRIVATE KEY-----
MIICdQIBADANBgkqhkiG9w0BAQEFAASCAl8wggJbAgEAAoGBAOg406S3FFHGGKF9
cGUY9fplpM4lLVRNqzVrf9mfhdKcm9/0aJNoVoMZoF/RLltBoSTfd0omXX+u3hi8
KZkfbBwJasHdIjEf/iiUmTAAeGCk6+dvHNXVV0y5l2w1TdhdpFBT5t4UMCawx4C5
PesQ4Ph5agVBAYF74K7fkguTFZbHAgMBAAECgYAZN9qb/5nAS5/vIZ0sDWrg91rP
XDAxAIJAOd1Xd8Bjn8g5qOQWZfVHJWhKH4BGPrlONMpSjhoHPKk3zG9EBqqJp/GN
/xxFbnftAO9WQq4cSRIBgH2Qjbr4JDb4rJ8tZbYQqgeC4+wBJ/xPqZ32ej+1ei2u
yNAEPM78G21WJF8gGQJBAPfDq0KBlzIPKMQWeQ8uGNQmk0WuLjUvpmO6DX+gGs0z
wR3jvTu/ykcLwGCHdTZk6vaTpY1m2aQtlhPHxZ0QDbMCQQDv8Oa9XWzncjOd2i/o
5VA53YQg1T2Au+xvSqbFzHVXDPHEFpdQ1cIZ5hCidxPTtylkXWhH2DLo4qcLHiKm
FhCdAkB0ybr0gnluk063/4/Y4/W4KubIta36TBe2coDiY+m+SGMDX9JXU7RZgOSR
m8hYd4F58WbcHFsC1KolcMlpm6OZAkBGiDk71zfJPW/g6h+FRct0hyJtCGIg8p0J
BhfKM1UW9s4nB0EJ2RxKwq+HIpvoc4IuZ6rc27fzb5UNFpm22uudAkA0H6P507QS
sXl+7YFRweNCEOW3yeJ9GUVbITrO8616U3I3kZIF1JEvyhwX0EH643WfpvAglUDc
i96tQxSIijjJ
-----END PRIVATE KEY-----`;

const TRANSFORM_CONTEXT = {
  now: "2023-11-14T22:13:20.123Z",
  randomUuid: "11111111-1111-4111-8111-111111111111",
  randomInt: 7,
};

const TRANSFORM_CASES: readonly TransformCaseInput[] = [
  { id: "tr-01-scale", value: "12.3456", pipes: [{ op: "scale", args: [1000] }] },
  { id: "tr-02-mul-int-big", value: "9007199254740993", pipes: [{ op: "MUL_INT", args: [3] }] },
  { id: "tr-03-div-decimal", value: "10", pipes: [{ op: "DIV_DECIMAL", args: ["3", 4] }] },
  { id: "tr-04-round-nearest", value: "1.005", pipes: [{ op: "round", args: ["NEAREST", 2] }] },
  { id: "tr-05-round-bigint", value: "123456789012345678901234567890.555", pipes: [{ op: "round", args: ["NEAREST", 2] }] },
  { id: "tr-06-round-up", value: "1.001", pipes: [{ op: "round", args: ["UP", 2] }] },
  { id: "tr-07-round-down", value: "-1.009", pipes: [{ op: "round", args: ["DOWN", 2] }] },
  { id: "tr-08-format-decimal", value: "100", pipes: [{ op: "format_decimal", args: [4] }] },
  { id: "tr-09-to-int", value: "12.99", pipes: [{ op: "to_int" }] },
  { id: "tr-10-to-number", value: "12.5", pipes: [{ op: "to_number" }] },
  { id: "tr-11-to-string", value: null, pipes: [{ op: "to_string" }] },
  { id: "tr-12-concat", value: "PG-", pipes: [{ op: "concat", args: ["2026", "-", 1] }] },
  {
    id: "tr-13-template",
    value: null,
    pipes: [{ op: "template", args: ["ref={reference}&amount={amount}&missing={nope}"] }],
    templateValues: { reference: "ORD-1", amount: "100.00" },
  },
  { id: "tr-14-lowercase", value: "AbC", pipes: [{ op: "lowercase" }] },
  { id: "tr-15-uppercase-arabic", value: "شركة Noor", pipes: [{ op: "uppercase" }] },
  { id: "tr-16-trim", value: "  x  ", pipes: [{ op: "trim" }] },
  { id: "tr-17-pad-left", value: "42", pipes: [{ op: "pad_left", args: [6, "0"] }] },
  { id: "tr-18-pad-right", value: "42", pipes: [{ op: "pad_right", args: [6, "."] }] },
  { id: "tr-19-substring", value: "abcdef", pipes: [{ op: "substring", args: [1, 4] }] },
  { id: "tr-20-mask", value: "1234567890", pipes: [{ op: "mask", args: [2, 2] }] },
  { id: "tr-21-prepend", value: "tail", pipes: [{ op: "prepend", args: ["CREDENTIAL.key"] }] },
  { id: "tr-22-arabic-digits", value: "١٢٣٤٥٦٧٨٩٠ ۱۲۳", pipes: [{ op: "arabic_digits_to_ascii" }] },
  { id: "tr-23-phone-local", value: "+218912345678", pipes: [{ op: "phone_normalize", args: ["LOCAL_09"] }] },
  { id: "tr-24-phone-intl", value: "0912345678", pipes: [{ op: "phone_normalize", args: ["INTL_218"] }] },
  { id: "tr-25-phone-e164", value: "912345678", pipes: [{ op: "phone_normalize", args: ["E164"] }] },
  { id: "tr-26-sort-keys", value: { b: 2, a: { d: 4, c: 3 }, "0": "zero" }, pipes: [{ op: "sort_keys" }] },
  { id: "tr-27-values-only", value: { a: 1, b: 2 }, pipes: [{ op: "values_only" }] },
  { id: "tr-28-join-pairs", value: { b: "B", a: "A" }, pipes: [{ op: "join_pairs", args: ["=", "&"] }] },
  { id: "tr-29-format-date", value: "2023-11-14T22:13:20.123Z", pipes: [{ op: "format_date", args: ["YYYYMMDDHHmmss", "Africa/Tripoli"] }] },
  { id: "tr-30-epoch-seconds", value: "2023-11-14T22:13:20.123Z", pipes: [{ op: "epoch_seconds" }] },
  { id: "tr-31-epoch-millis", value: "2023-11-14T22:13:20.123Z", pipes: [{ op: "epoch_millis" }] },
  { id: "tr-32-uuid", value: null, pipes: [{ op: "uuid" }] },
  { id: "tr-33-numeric-random", value: null, pipes: [{ op: "numeric_random", args: [6] }] },
  { id: "tr-34-base64", value: "a b&c", pipes: [{ op: "base64_encode" }] },
  { id: "tr-35-hex-lower", value: "شركة", pipes: [{ op: "hex_lower" }] },
  { id: "tr-36-hex-upper", value: "abc", pipes: [{ op: "hex_upper" }] },
  { id: "tr-37-url-encode", value: "a b&c/é", pipes: [{ op: "url_encode" }] },
  { id: "tr-38-json-encode", value: { a: 1, b: [true, null] }, pipes: [{ op: "json_encode" }] },
  { id: "tr-39-xml-escape", value: `<a x="1">'&` , pipes: [{ op: "xml_escape" }] },
  { id: "tr-40-sha256", value: "abc", pipes: [{ op: "sha256" }] },
  { id: "tr-41-sha512", value: "abc", pipes: [{ op: "sha512" }] },
  {
    id: "tr-42-hmac-sha256",
    value: "abc",
    pipes: [{ op: "hmac_sha256", args: ["CREDENTIAL.key"] }],
  },
  {
    id: "tr-43-hmac-sha256-base64",
    value: "abc",
    pipes: [{ op: "hmac_sha256", args: ["CREDENTIAL.key"] }],
    hashOutputEncoding: "BASE64",
  },
  {
    id: "tr-44-hmac-sha512-hex-upper",
    value: "abc",
    pipes: [{ op: "hmac_sha512", args: ["CREDENTIAL.key"] }],
    hashOutputEncoding: "HEX_UPPER",
  },
  {
    id: "tr-45-rsa-sha256-sign",
    value: "payload-to-sign",
    pipes: [{ op: "rsa_sha256_sign", args: ["RSA.key"] }],
  },
  {
    id: "tr-46-chain",
    value: "12.3456",
    pipes: [
      { op: "scale", args: [1000] },
      { op: "to_int" },
      { op: "to_string" },
      { op: "pad_left", args: [8, "0"] },
    ],
  },
];

const buildTransforms = async (): Promise<ExtraVector> => {
  const secrets: Record<string, string> = {
    "CREDENTIAL.key": "secret",
    "RSA.key": GOLDEN_RSA_PRIVATE_KEY,
  };
  const pipeline = new TransformPipeline({
    secretResolver: { resolveSecret: (reference: string) => secrets[reference] ?? "" },
    now: () => new Date(TRANSFORM_CONTEXT.now),
    randomUuid: () => TRANSFORM_CONTEXT.randomUuid,
    randomInt: () => TRANSFORM_CONTEXT.randomInt,
  });
  const cases: VectorCase[] = [];
  for (const entry of TRANSFORM_CASES) {
    const context: Record<string, unknown> = {
      ...(entry.templateValues ? { templateValues: entry.templateValues } : {}),
      ...(entry.hashOutputEncoding ? { hashOutputEncoding: entry.hashOutputEncoding } : {}),
    };
    const output = await pipeline.apply(entry.value, entry.pipes, context as never);
    cases.push({
      id: entry.id,
      value: entry.value,
      pipes: entry.pipes,
      ...(entry.templateValues ? { templateValues: entry.templateValues } : {}),
      ...(entry.hashOutputEncoding ? { hashOutputEncoding: entry.hashOutputEncoding } : {}),
      expected: output,
    });
  }

  return {
    name: "transforms.json",
    contract:
      "core-back/engine/transforms/TransformPipeline.ts apply(value, pipes): the 39-op closed library. Money ops keep arbitrary-precision decimal strings (scale/MUL_INT/DIV_DECIMAL/round/format_decimal/to_int); strings, JSON, dates, random, encoding and crypto follow the TS helpers. Test context: now=2023-11-14T22:13:20.123Z, randomUuid=11111111-1111-4111-8111-111111111111, randomInt=7, secrets CREDENTIAL.key=secret and RSA.key=the fixed 1024-bit test key below. `format_date` uses Africa/Tripoli for the date case.",
    cases,
    extras: {
      context: TRANSFORM_CONTEXT,
      secrets: { "CREDENTIAL.key": "secret" },
      rsaKeyPem: GOLDEN_RSA_PRIVATE_KEY,
    },
  };
};

// ---------------------------------------------------------------------------
// report-transforms.json
// ---------------------------------------------------------------------------

interface ReportTransformCaseInput {
  id: string;
  datasets: Record<string, Array<Record<string, unknown>>>;
  transforms: readonly Record<string, unknown>[];
  assets?: Record<string, Array<Record<string, unknown>>>;
}

const REPORT_TRANSFORM_CASES: readonly ReportTransformCaseInput[] = [
  {
    id: "rt-01-compute-add",
    datasets: { main: [{ a: "0.1", b: "0.2" }, { a: 1, b: 2 }] },
    transforms: [
      { operation: "COMPUTE_COLUMN", target_dataset_id: "main", output_column: "sum", formula: "ADD", left_operand: "a", right_operand: "b", format_hint: "DECIMAL_2" },
    ],
  },
  {
    id: "rt-02-compute-safe-divide",
    datasets: { main: [{ a: "10", b: "3" }, { a: "1", b: "0" }, { a: "x", b: "2" }] },
    transforms: [
      { operation: "COMPUTE_COLUMN", target_dataset_id: "main", output_column: "q", formula: "SAFE_DIVIDE", left_operand: "a", right_operand: "b", format_hint: "RAW" },
    ],
  },
  {
    id: "rt-03-percentage-share",
    datasets: { main: [{ name: "a", amount: "25" }, { name: "b", amount: "75" }, { name: "c", amount: null }] },
    transforms: [
      { operation: "COMPUTE_COLUMN", target_dataset_id: "main", output_column: "share", formula: "PERCENTAGE_SHARE", left_operand: "amount", format_hint: "PERCENT_RATIO" },
    ],
  },
  {
    id: "rt-04-variance-bps-integer",
    datasets: { main: [{ actual: "100.05", expected: "100.00" }] },
    transforms: [
      { operation: "COMPUTE_COLUMN", target_dataset_id: "main", output_column: "bps", formula: "VARIANCE_BPS", left_operand: "actual", right_operand: "expected", format_hint: "INTEGER" },
    ],
  },
  {
    id: "rt-05-join-left",
    datasets: {
      left: [{ id: 1, name: "one" }, { id: 2, name: "two" }, { id: null, name: "none" }],
      right: [{ id: 2, amount: "20" }, { id: 2, amount: "21" }, { id: 3, amount: "30" }],
    },
    transforms: [
      { operation: "JOIN_DATASETS", output_dataset_id: "joined", left_dataset_id: "left", right_dataset_id: "right", join_type: "LEFT", on_left_key: "id", on_right_key: "id" },
    ],
  },
  {
    id: "rt-06-join-full",
    datasets: {
      left: [{ id: "1", name: "one" }, { id: "9", name: "nine" }],
      right: [{ id: "1", amount: "10" }, { id: "9", amount: "90" }, { id: "3", amount: "30" }],
    },
    transforms: [
      { operation: "JOIN_DATASETS", output_dataset_id: "joined", left_dataset_id: "left", right_dataset_id: "right", join_type: "FULL", on_left_key: "id", on_right_key: "id" },
    ],
  },
  {
    id: "rt-07-pivot-sum",
    datasets: {
      main: [
        { region: "east", month: "01", amount: "10" },
        { region: "east", month: "02", amount: "20" },
        { region: "west", month: "01", amount: "5" },
        { region: "west", month: "01", amount: "2.5" },
      ],
    },
    transforms: [
      { operation: "PIVOT_DATASET", source_dataset_id: "main", output_dataset_id: "pivot", row_key: "region", column_key: "month", value_key: "amount", aggregation: "SUM" },
    ],
  },
  {
    id: "rt-08-pivot-count",
    datasets: {
      main: [
        { region: "east", month: "01" },
        { region: "east", month: "01" },
        { region: "east", month: "02" },
      ],
    },
    transforms: [
      { operation: "PIVOT_DATASET", source_dataset_id: "main", output_dataset_id: "pivot", row_key: "region", column_key: "month", value_key: "amount", aggregation: "COUNT" },
    ],
  },
  {
    id: "rt-09-compare-asset",
    datasets: {
      live: [
        { id: "1", amount: "10.00" },
        { id: "2", amount: "20.05" },
        { id: "3", amount: "30" },
      ],
    },
    assets: {
      ledger: [
        { id: "1", amount: "10.00" },
        { id: "2", amount: "20.00" },
        { id: "4", amount: "40.00" },
      ],
    },
    transforms: [
      {
        operation: "COMPARE_WITH_ASSET",
        source_dataset_id: "live",
        asset_key: "ledger",
        output_dataset_id: "compared",
        match_keys: ["id"],
        compare_fields: [
          { dataset_field: "amount", asset_field: "amount", tolerance_minor: 1 },
          { dataset_field: "amount", asset_field: "ledger_amount", output_field: "ledger_amount_out", tolerance_minor: 0 },
        ],
      },
    ],
  },
  {
    id: "rt-10-compare-duplicate",
    datasets: { live: [{ id: "1", amount: "10" }] },
    assets: { ledger: [{ id: "1", amount: "10" }, { id: "1", amount: "11" }] },
    transforms: [
      {
        operation: "COMPARE_WITH_ASSET",
        source_dataset_id: "live",
        asset_key: "ledger",
        output_dataset_id: "compared",
        match_keys: ["id"],
        compare_fields: [{ dataset_field: "amount", asset_field: "amount", tolerance_minor: 0 }],
      },
    ],
  },
  {
    id: "rt-11-chain",
    datasets: { main: [{ a: "1", b: "2" }] },
    transforms: [
      { operation: "COMPUTE_COLUMN", target_dataset_id: "main", output_column: "sum", formula: "ADD", left_operand: "a", right_operand: "b", format_hint: "RAW" },
      { operation: "COMPUTE_COLUMN", target_dataset_id: "main", output_column: "double", formula: "MULTIPLY", left_operand: "sum", right_operand: 2, format_hint: "RAW" },
    ],
  },
];

const buildReportTransforms = (): ExtraVector => ({
  name: "report-transforms.json",
  contract:
    "core-back/lib/reportEngineSdk/compiler/TransformPipelineExecutor.ts executeTransformPipeline(datasets, transforms, comparisonAssets): COMPUTE_COLUMN (ADD/SUBTRACT/MULTIPLY/SAFE_DIVIDE/PERCENTAGE_SHARE/VARIANCE_BPS at decimal.js precision 40, division and share at 10 dp), JOIN_DATASETS (INNER/LEFT/FULL, duplicate keys cross-product, null keys never match, row order), PIVOT_DATASET (SUM/COUNT/FIRST), COMPARE_WITH_ASSET (matched/missing/duplicate flags, expected/variance/output fields, source fields never overwritten).",
  cases: REPORT_TRANSFORM_CASES.map((entry) => ({
    id: entry.id,
    datasets: entry.datasets,
    transforms: entry.transforms,
    assets: entry.assets ?? {},
    expected: executeTransformPipeline(entry.datasets, entry.transforms as never, entry.assets ?? {}),
  })),
});

// ---------------------------------------------------------------------------
// bcrypt.json
// ---------------------------------------------------------------------------

const BCRYPT_SALTS = ["$2a$10$N9qo8uLOickgx2ZMRZoMye", "$2b$10$abcdefghijklmnopqrstuu"] as const;
const BCRYPT_PASSWORDS = [
  "",
  "correct horse battery staple",
  "pässwörd-مرحبا",
  "😀".repeat(16),
  "a".repeat(72),
  "a".repeat(73),
  "x",
] as const;

const buildBcrypt = async (): Promise<ExtraVector> => {
  const bcrypt = (await import("../../../../core-back/node_modules/bcryptjs/index.js")) as unknown as {
    hashSync(password: string, salt: string): string;
    compareSync(password: string, hash: string): boolean;
  };
  const cases: VectorCase[] = [];
  let index = 0;
  for (const salt of BCRYPT_SALTS) {
    for (const password of BCRYPT_PASSWORDS) {
      index += 1;
      const hash = bcrypt.hashSync(password, salt);
      const second = bcrypt.hashSync(password, salt);
      if (hash !== second) {
        throw new Error("bcryptjs hashSync is not deterministic for a fixed salt");
      }
      cases.push({
        id: `bcrypt-${String(index).padStart(2, "0")}`,
        password,
        salt,
        hash,
        compares: bcrypt.compareSync(password, hash),
        wrongCompares: bcrypt.compareSync(`${password}!`, hash),
        rounds: Number(hash.slice(4, 6)),
      });
    }
  }
  return {
    name: "bcrypt.json",
    contract:
      "bcryptjs hashSync(password, fixed salt) and compareSync. bcrypt truncates the password after 72 bytes; `$2a$` and `$2b$` prefixes and the cost are preserved. The generator asserts two hashes with the same salt are identical.",
    cases,
  };
};

// ---------------------------------------------------------------------------
// fake-rails-prng.json
// ---------------------------------------------------------------------------

const PRNG_SEEDS: readonly (number | string)[] = [0, 1, 42, 4294967295, "chaos", "acme-otp", "شركة", "😀"];

const buildFakeRailsPrng = async (): Promise<ExtraVector> => {
  const { Prng, hashString } = (await import("../../../../fake-rails-back/engine/chaos/prng.ts")) as unknown as {
    Prng: new (seed: number | string) => {
      next(): number;
      int(min: number, max: number): number;
      pick<T>(values: readonly T[]): T;
      chance(percent: number): boolean;
      weighted<T extends string>(weights: Record<T, number>): T | undefined;
    };
    hashString(value: string): number;
  };
  const cases: VectorCase[] = [];
  PRNG_SEEDS.forEach((seed, index) => {
    const prng = new Prng(seed);
    const draws = Array.from({ length: 12 }, () => prng.next());
    const ints = Array.from({ length: 8 }, () => prng.int(-5, 5));
    const picks = Array.from({ length: 6 }, () => prng.pick(["a", "b", "c"]));
    const chances = Array.from({ length: 8 }, () => prng.chance(37));
    const weighted = Array.from({ length: 8 }, () => prng.weighted({ low: 1, medium: 2, high: 0, top: 3 }));
    cases.push({
      id: `prng-${String(index + 1).padStart(2, "0")}`,
      seed,
      seedHash: typeof seed === "string" ? hashString(seed) : seed >>> 0,
      draws,
      ints,
      picks,
      chances,
      weighted,
    });
  });
  return {
    name: "fake-rails-prng.json",
    contract:
      "fake-rails-back/engine/chaos/prng.ts: mulberry32 (`state = (state + 0x6d2b79f5) >>> 0`, the imul mixing, `((t ^ (t >>> 14)) >>> 0) / 4294967296`), FNV-1a hashString over UTF-16 code units, int(min,max), pick, chance and weighted. Each case starts a fresh Prng from the seed.",
    cases,
  };
};

// ---------------------------------------------------------------------------
// zod-transforms.json
// ---------------------------------------------------------------------------

const ZOD_INPUTS = [
  "",
  "0912345678",
  "912345678",
  "+218912345678",
  "00218912345678",
  "218912345678",
  "+218 91 234 5678",
  "092345678",
  "09123456789",
  "0712345678",
  "١٢٣٤٥٦٧٨٩٠",
  "123456789012",
  "223456789012",
  "323456789012",
  "AB12CD34",
  "ab12cd34",
  "ABC12345",
  "ABCD123",
  "ABCD12345",
  "12345678",
] as const;

const buildZodTransforms = async (): Promise<ExtraVector> => {
  const zready = (await import("../../../../core-back/lib/zReady/index.ts")) as unknown as {
    zPhone: any;
    zNationalId: any;
    zPassportNumber: any;
  };
  const cases: VectorCase[] = [];
  const schemas = [
    ["phone", zready.zPhone],
    ["national-id", zready.zNationalId],
    ["passport", zready.zPassportNumber],
  ] as const;
  for (const [schemaName, schema] of schemas) {
    ZOD_INPUTS.forEach((input, index) => {
      const parsed = schema.safeParse(input);
      cases.push({
        id: `zod-${schemaName}-${String(index + 1).padStart(2, "0")}`,
        schema: schemaName,
        input,
        success: parsed.success,
        ...(parsed.success
          ? { output: parsed.data }
          : {
              issues: parsed.error.issues.map((issue: { code?: string; message?: string; path?: Array<string | number> }) => ({
                code: issue.code ?? null,
                message: issue.message ?? null,
                path: issue.path ?? [],
              })),
            }),
      });
    });
  }
  return {
    name: "zod-transforms.json",
    contract:
      "core-back/lib/zReady/index.ts zPhone / zNationalId / zPassportNumber: phoneRegex `^(?:(?:(?:00|\\+)?218)|0)?([9][1-5][0-9]{7})$` with the transform returning the 9-digit local part; nationalId `^[12][0-9]{11}$`; passport `^[A-Z0-9a-z]{8}$`. safeParse outcomes carry the output or the Zod issue code/message/path.",
    cases,
  };
};

// ---------------------------------------------------------------------------
// academy-exam.json
// ---------------------------------------------------------------------------

const EXAM_BANK = Array.from({ length: 36 }, (_, index) => {
  const module = `m${(index % 4) + 1}`;
  const id = `q${String(index + 1).padStart(2, "0")}`;
  return {
    id,
    module,
    tracks: index % 3 === 0 ? ["FOUNDATION", "ALL"] : index % 3 === 1 ? ["FOUNDATION"] : ["ALL"],
    critical: index % 5 === 0,
    type: index % 7 === 0 ? "number" : "single",
    options: [
      { id: `${id}-a`, text: "A" },
      { id: `${id}-b`, text: "B" },
      { id: `${id}-c`, text: "C" },
    ],
    prompt: `Question ${index + 1}`,
  };
});

const EXAM_BLUEPRINTS = [
  { id: "bp-01", track: "FOUNDATION", composition: [{ module: "m1", count: 3 }, { module: "m2", count: 2 }, { module: "m3", count: 2 }], criticalPick: 2 },
  { id: "bp-02", track: "ALL", composition: [{ module: "m1", count: 2 }, { module: "m4", count: 3 }], criticalPick: 1 },
] as const;

const buildAcademyExam = (): ExtraVector => {
  const cases: VectorCase[] = [];
  let index = 0;
  for (const blueprint of EXAM_BLUEPRINTS) {
    for (const attempt of [1, 2]) {
      for (const previous of [[], ["q01", "q05", "q09"]] as const) {
        index += 1;
        const userId = `user-${attempt}`;
        const examId = blueprint.id;
        const seed = seedFor(userId, examId, attempt);
        const rng = mulberry32(seed);
        const picked = pickQuestions(blueprint as never, EXAM_BANK as never, rng, [...previous]);
        cases.push({
          id: `exam-${String(index).padStart(2, "0")}`,
          userId,
          examId,
          attemptNumber: attempt,
          previousQids: previous,
          seed,
          pickedQids: picked.map((question) => question.id),
          criticalCount: picked.filter((question) => question.critical).length,
        });
      }
    }
  }

  const shuffleRng = mulberry32(123456789);
  const shuffleInput = Array.from({ length: 12 }, (_, item) => `item-${item}`);
  cases.push({
    id: "exam-shuffle",
    seed: 123456789,
    input: shuffleInput,
    output: seededShuffle(shuffleInput, shuffleRng),
  });

  let nextOid = 0;
  const stateRng = mulberry32(seedFor("user-1", "bp-01", 1));
  const state = buildQuestionState(
    EXAM_BANK.slice(0, 4) as never,
    stateRng,
    () => `oid-${String(++nextOid).padStart(3, "0")}`,
  );
  cases.push({ id: "exam-question-state", seed: seedFor("user-1", "bp-01", 1), state });

  return {
    name: "academy-exam.json",
    contract:
      "core-back/engine/academy/examEngine.ts: seedFor = first 32 bits of SHA-256(`${userId}:${examId}:${attemptNumber}`); mulberry32; seededShuffle (Fisher-Yates, i from n-1 down to 1, j = floor(rng()*(i+1))); pickQuestions (per-module unseen-first then critical floor, de-duplicated and shuffled once more); buildQuestionState (number questions have no options; other options are shuffled and get opaque oids from the injected randomId).",
    cases,
  };
};

// ---------------------------------------------------------------------------
// Auth vectors (dynamic import after the dummy environment)
// ---------------------------------------------------------------------------

const SESSION_TOKEN_CASES = [
  {
    id: "jwt-01-admin",
    channel: "admin",
    claims: {
      sub: "user-admin-1",
      role: "ADMIN",
      merchantId: null,
      authorities: ["merchant:read", "report:run"],
      appScopeIds: ["app-1"],
      mfa: true,
    },
    jti: "11111111-1111-4111-8111-111111111111",
    iat: 1767225600,
    exp: 4102444800,
  },
  {
    id: "jwt-02-merchant",
    channel: "merchant",
    claims: {
      sub: "user-merchant-1",
      role: "MERCHANT_ADMIN",
      merchantId: "merchant-1",
      authorities: ["merchant:write"],
      appScopeIds: [],
      mfa: false,
    },
    jti: "22222222-2222-4222-8222-222222222222",
    iat: 1767225600,
    exp: 4102444800,
  },
  {
    id: "jwt-03-checkout",
    channel: "checkout",
    claims: {
      sub: "payer-1",
      role: "SUPPORT",
      merchantId: null,
      authorities: [],
      appScopeIds: [],
      mfa: false,
    },
    jti: "33333333-3333-4333-8333-333333333333",
    iat: 1767225600,
    exp: 4102444800,
  },
] as const;

const b64urlJson = (value: unknown): string => Buffer.from(JSON.stringify(value), "utf8").toString("base64url");

const mintHs256 = (payload: Record<string, unknown>, key: Buffer): string => {
  const header = { alg: "HS256", typ: "JWT" };
  const signingInput = `${b64urlJson(header)}.${b64urlJson(payload)}`;
  const signature = createHmac("sha256", key).update(signingInput, "utf8").digest("base64url");
  return `${signingInput}.${signature}`;
};

const buildSessionJwt = async (): Promise<ExtraVector> => {
  installDummyEnvironment();
  const auth = (await import("../../../../core-back/lib/auth/index.ts")) as unknown as {
    sessionKey?: never;
    verifySessionToken(token: string, channel?: string): Record<string, unknown>;
    SESSION_AUDIENCES: Record<string, string>;
  };
  const key = Buffer.from(hkdfSync(
    "sha256",
    Buffer.from(GOLDEN_MASTER_KEY, "utf8"),
    Buffer.from("payment-gateway-core", "utf8"),
    Buffer.from("session-signing", "utf8"),
    32,
  ));

  const cases: VectorCase[] = [];
  for (const entry of SESSION_TOKEN_CASES) {
    const audience = auth.SESSION_AUDIENCES[entry.channel];
    const payload = {
      ...entry.claims,
      typ: "session",
      jti: entry.jti,
      iat: entry.iat,
      exp: entry.exp,
      iss: "payment-gateway-core",
      aud: audience,
    };
    const token = mintHs256(payload, key);
    const verified = auth.verifySessionToken(token, entry.channel);
    cases.push({ id: entry.id, channel: entry.channel, token, expected: verified });
  }

  const base = SESSION_TOKEN_CASES[0]!;
  const basePayload = {
    ...base.claims,
    typ: "session",
    jti: base.jti,
    iat: base.iat,
    exp: base.exp,
    iss: "payment-gateway-core",
    aud: auth.SESSION_AUDIENCES[base.channel],
  };
  const baseToken = mintHs256(basePayload, key);
  const noChannel = auth.verifySessionToken(baseToken);
  cases.push({ id: "jwt-04-no-channel", token: baseToken, expected: noChannel });

  const wrongChannel = (() => {
    try {
      auth.verifySessionToken(baseToken, "merchant");
      return null;
    } catch (error) {
      return error instanceof Error ? error.message : String(error);
    }
  })();
  cases.push({ id: "jwt-05-wrong-channel", token: baseToken, channel: "merchant", error: wrongChannel });

  const expiredToken = mintHs256(
    { ...basePayload, iat: 1000000000, exp: 1000000001, jti: "44444444-4444-4444-8444-444444444444" },
    key,
  );
  const expired = (() => {
    try {
      auth.verifySessionToken(expiredToken);
      return null;
    } catch (error) {
      return error instanceof Error ? error.message : String(error);
    }
  })();
  cases.push({ id: "jwt-06-expired", token: expiredToken, error: expired });

  const tampered = `${baseToken.slice(0, -2)}${baseToken.slice(-2) === "aa" ? "bb" : "aa"}`;
  const tamperedError = (() => {
    try {
      auth.verifySessionToken(tampered);
      return null;
    } catch (error) {
      return error instanceof Error ? error.message : String(error);
    }
  })();
  cases.push({ id: "jwt-07-tampered", token: tampered, error: tamperedError });

  const badIssuer = mintHs256({ ...basePayload, iss: "someone-else" }, key);
  const badIssuerError = (() => {
    try {
      auth.verifySessionToken(badIssuer);
      return null;
    } catch (error) {
      return error instanceof Error ? error.message : String(error);
    }
  })();
  cases.push({ id: "jwt-08-bad-issuer", token: badIssuer, error: badIssuerError });

  const badAudience = mintHs256({ ...basePayload, aud: "payment-gateway-edge" }, key);
  const badAudienceError = (() => {
    try {
      auth.verifySessionToken(badAudience);
      return null;
    } catch (error) {
      return error instanceof Error ? error.message : String(error);
    }
  })();
  cases.push({ id: "jwt-09-bad-audience", token: badAudience, error: badAudienceError });

  cases.push({ id: "jwt-10-malformed", token: "not-a-jwt", error: "jwt malformed" });

  return {
    name: "session-jwt.json",
    contract:
      "core-back/lib/auth/index.ts session tokens: HS256, `iss=payment-gateway-core`, `aud` = payment-gateway-admin|merchant|checkout, payload includes sub, typ=session, role, merchantId, authorities[], appScopeIds[], mfa, jti, iat, exp. Signing key = HKDF-SHA256(utf8(KMS_MASTER_KEY), salt 'payment-gateway-core', info 'session-signing', 32). Tokens are minted with fixed iat=1767225600 / exp=4102444800 and fixed jti so verification is stable; verifySessionToken supplies the expected claims or throws. Invalid cases record the TypeScript error message (Rust asserts an error, not the text).",
    cases,
    extras: {
      masterKey: GOLDEN_MASTER_KEY,
      sessionKeyHex: key.toString("hex"),
      issuer: "payment-gateway-core",
      ttlSeconds: 43200,
      audiences: auth.SESSION_AUDIENCES,
      fixedNow: "2026-11-29T00:00:00.000Z",
    },
    notes: [
      "The generator installs dummy DATABASE_URL / mTLS paths / KMS_MASTER_KEY only to satisfy the module's import-time environment validation; no connection is opened.",
      "The token bytes are inputs (HS256 over the fixed payloads); verifySessionToken is the real TypeScript code under test.",
    ],
  };
};

const API_TOKEN_INPUTS = [
  "pg_live_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
  "pg_test_BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB",
  "plain-token-123",
  "",
  "pg_live_",
  `pg_live_${"a".repeat(200)}`,
  "رمز-تجريبي",
] as const;

const buildApiToken = async (): Promise<ExtraVector> => {
  installDummyEnvironment();
  const auth = (await import("../../../../core-back/lib/auth/index.ts")) as unknown as {
    hashAccessToken(token: string): string;
  };
  const middleware = (await import("../../../../core-back/api/middleware/authDoubleCheck.ts")) as unknown as {
    fingerprint(parts: readonly (string | null | undefined)[]): string;
    parseAuthorities(value: unknown): string[];
    ipWithinCidr(address: string, cidr: string): boolean;
    ipAllowed(address: string | null, cidrList: readonly string[]): boolean;
    isMerchantSensitivePath(path: string): boolean;
  };
  const cases: VectorCase[] = [];

  API_TOKEN_INPUTS.forEach((token, index) => {
    cases.push({
      id: `api-token-hash-${String(index + 1).padStart(2, "0")}`,
      kind: "hash",
      token,
      sha256: auth.hashAccessToken(token),
    });
  });

  const fingerprintInputs = [
    ["1.2.3.4", "user-1", "agent"],
    [null, "user-2", undefined],
    ["", "", ""],
    ["2001:db8::1", "merchant-9", "لغة"],
  ] as const;
  fingerprintInputs.forEach((parts, index) => {
    cases.push({
      id: `api-token-fingerprint-${String(index + 1).padStart(2, "0")}`,
      kind: "fingerprint",
      parts,
      sha256: middleware.fingerprint(parts),
    });
  });

  const authorityInputs: readonly { id: string; value: unknown }[] = [
    { id: "api-token-authorities-01-array", value: ["merchant:read", "", "report:run"] },
    { id: "api-token-authorities-02-map", value: { "merchant:read": true, "merchant:write": false, "x": true } },
    { id: "api-token-authorities-03-string", value: "merchant:read" },
    { id: "api-token-authorities-04-null", value: null },
    { id: "api-token-authorities-05-numbers", value: [1, true, null, "a"] },
  ];
  for (const entry of authorityInputs) {
    cases.push({ id: entry.id, kind: "authorities", value: entry.value, parsed: middleware.parseAuthorities(entry.value) });
  }

  const ipInputs: readonly { id: string; address: string; cidr: string }[] = [
    { id: "api-token-ip-01-v4-inside", address: "192.168.1.10", cidr: "192.168.1.0/24" },
    { id: "api-token-ip-02-v4-outside", address: "192.168.2.10", cidr: "192.168.1.0/24" },
    { id: "api-token-ip-03-v4-host", address: "192.168.1.10", cidr: "192.168.1.10" },
    { id: "api-token-ip-04-v6-inside", address: "2001:db8::1", cidr: "2001:db8::/32" },
    { id: "api-token-ip-05-v6-outside", address: "2001:db9::1", cidr: "2001:db8::/32" },
    { id: "api-token-ip-06-family", address: "192.168.1.10", cidr: "2001:db8::/32" },
    { id: "api-token-ip-07-garbage", address: "nope", cidr: "192.168.1.0/24" },
    { id: "api-token-ip-08-bad-cidr", address: "192.168.1.10", cidr: "x/y" },
  ];
  for (const entry of ipInputs) {
    cases.push({
      id: entry.id,
      kind: "ip",
      address: entry.address,
      cidr: entry.cidr,
      within: middleware.ipWithinCidr(entry.address, entry.cidr),
    });
  }

  const allowCases: readonly { id: string; address: string | null; cidrs: string[]; allowed: boolean }[] = [
    { id: "api-token-allow-01-empty", address: null, cidrs: [], allowed: middleware.ipAllowed(null, []) },
    { id: "api-token-allow-02-null", address: null, cidrs: ["10.0.0.0/8"], allowed: middleware.ipAllowed(null, ["10.0.0.0/8"]) },
    { id: "api-token-allow-03-match", address: "10.1.2.3", cidrs: ["192.168.0.0/16", "10.0.0.0/8"], allowed: middleware.ipAllowed("10.1.2.3", ["192.168.0.0/16", "10.0.0.0/8"]) },
    { id: "api-token-allow-04-no-match", address: "11.1.2.3", cidrs: ["10.0.0.0/8"], allowed: middleware.ipAllowed("11.1.2.3", ["10.0.0.0/8"]) },
  ];
  for (const entry of allowCases) {
    cases.push({ id: entry.id, kind: "allow", address: entry.address, cidrs: entry.cidrs, allowed: entry.allowed });
  }

  const pathInputs = [
    "/internal/merchant/onboarding",
    "/internal/merchant/onboarding/1",
    "/internal/merchant/payments",
    "/internal/admin/users",
    "/internal/merchant/cashouts",
  ] as const;
  pathInputs.forEach((path, index) => {
    cases.push({
      id: `api-token-path-${String(index + 1).padStart(2, "0")}`,
      kind: "sensitivePath",
      path,
      sensitive: middleware.isMerchantSensitivePath(path),
    });
  });

  return {
    name: "api-token.json",
    contract:
      "core-back/lib/auth/index.ts hashAccessToken = hex SHA-256 of the token; authDoubleCheck.ts fingerprint = hex SHA-256 of the non-empty parts joined with '|'; parseAuthorities (array entries stringified, empty removed; object keys with value true); ipWithinCidr/ipAllowed (same address family, missing prefix is a host route, unparsable false, empty allow-list true); isMerchantSensitivePath (exact prefix or prefix + '/').",
    cases,
    notes: [
      "The generator installs dummy DATABASE_URL / mTLS paths / KMS_MASTER_KEY only for the module import; no connection is opened.",
    ],
  };
};

const buildMfa = async (): Promise<ExtraVector> => {
  installDummyEnvironment();
  const auth = (await import("../../../../core-back/lib/auth/index.ts")) as unknown as {
    hashMfaCode(userId: string, code: string): string;
  };
  const mfa = (await import("../../../../core-back/lib/auth/mfaChallenges.ts")) as unknown as {
    MFA_MAX_ATTEMPTS: number;
    MFA_TTL_MS: number;
    MFA_LOCK_COOLDOWN_MS: number;
    MFA_ISSUE_WINDOW_MS: number;
    MFA_MAX_ISSUES_PER_WINDOW: number;
  };
  const key = Buffer.from(hkdfSync(
    "sha256",
    Buffer.from(GOLDEN_MASTER_KEY, "utf8"),
    Buffer.from("payment-gateway-core", "utf8"),
    Buffer.from("mfa-challenge", "utf8"),
    32,
  ));
  const codeInputs = ["000000", "000001", "123456", "654321", "999999"];
  const users = ["user-1", "مستخدم-2", "", "user-😀"];
  const cases: VectorCase[] = [];
  let index = 0;
  for (const user of users) {
    for (const code of codeInputs) {
      index += 1;
      const hash = auth.hashMfaCode(user, code);
      if (hash !== createHmac("sha256", key).update(`${user}:${code}`, "utf8").digest("hex")) {
        throw new Error(`mfa vector ${index}: hashMfaCode disagrees with the documented HKDF/HMAC`);
      }
      cases.push({
        id: `mfa-${String(index).padStart(2, "0")}`,
        userId: user,
        code,
        hash,
        verifies: true,
        wrongCodeVerifies: hash === auth.hashMfaCode(user, code === "999999" ? "000000" : "999999"),
      });
    }
  }
  return {
    name: "mfa.json",
    contract:
      "core-back/lib/auth/index.ts hashMfaCode = hex HMAC-SHA256(mfaKey, `${userId}:${code}`) with mfaKey = HKDF-SHA256(utf8(KMS_MASTER_KEY), salt 'payment-gateway-core', info 'mfa-challenge', 32). Constants: 5 attempts, 300000 ms TTL, 900000 ms lock cooldown, 900000 ms issue window, 5 issues per window. Codes are inputs; code generation is random and not vectorised.",
    cases,
    extras: {
      masterKey: GOLDEN_MASTER_KEY,
      mfaKeyHex: key.toString("hex"),
      maxAttempts: mfa.MFA_MAX_ATTEMPTS,
      ttlMs: mfa.MFA_TTL_MS,
      lockCooldownMs: mfa.MFA_LOCK_COOLDOWN_MS,
      issueWindowMs: mfa.MFA_ISSUE_WINDOW_MS,
      maxIssuesPerWindow: mfa.MFA_MAX_ISSUES_PER_WINDOW,
    },
    notes: [
      "The generator installs dummy DATABASE_URL / mTLS paths / KMS_MASTER_KEY only for the module import; no connection is opened.",
    ],
  };
};

// ---------------------------------------------------------------------------
// templates.json
// ---------------------------------------------------------------------------

const TEMPLATE_RENDER_VALUES = {
  code: "123456",
  ttlMinutes: "5",
  platformName: "Payment Gateway",
  changedAt: "2026-11-29 10:00",
} as const;

const buildTemplates = async (): Promise<ExtraVector> => {
  installDummyEnvironment();
  const captured: Array<Record<string, unknown>> = [];
  const fakeDb = {
    notificationTemplate: {
      createMany: async (args: { data: Array<Record<string, unknown>> }) => {
        captured.push(...args.data);
      },
    },
  };
  await ensureCommunicationTemplates(fakeDb as never);
  if (captured.length !== 16) {
    throw new Error(`templates vector expected 16 code-owned rows (8 templates × EN/AR), got ${captured.length}`);
  }

  const cases: VectorCase[] = [];
  captured.forEach((row, index) => {
    const body = String(row.bodyTemplate);
    cases.push({
      id: `template-row-${String(index + 1).padStart(2, "0")}`,
      kind: "row",
      code: row.code,
      channel: row.channel,
      lang: row.lang,
      subjectTemplate: row.subjectTemplate,
      bodyTemplate: body,
      confidentialityClass: row.confidentialityClass,
      version: row.version,
      active: row.active,
      variables: extractTemplateVariables(body),
      rendered: renderTemplate(body, TEMPLATE_RENDER_VALUES),
    });
  });

  const tippingCases: readonly { id: string; code: string; subjectTemplate: string | null; bodyTemplate: string; confidentialityClass: string }[] = [
    { id: "tipping-01-internal-aml", code: "AML_ALERT", subjectTemplate: "AML alert", bodyTemplate: "Suspicious activity {{amlCaseId}}", confidentialityClass: "INTERNAL" },
    { id: "tipping-02-public-aml", code: "PUBLIC_ALERT", subjectTemplate: null, bodyTemplate: "Case {{amlCaseId}} changed", confidentialityClass: "PUBLIC" },
    { id: "tipping-03-public-safe", code: "PAYMENT_SETTLED", subjectTemplate: "Payment", bodyTemplate: "Payment {{code}} settled", confidentialityClass: "PUBLIC" },
    { id: "tipping-04-merchant-sanctions", code: "MERCHANT_AML", subjectTemplate: "sanctions", bodyTemplate: "ok", confidentialityClass: "MERCHANT" },
    { id: "tipping-05-public-watchlist", code: "PUBLIC_WATCH", subjectTemplate: null, bodyTemplate: "Checked {{watch_list}}", confidentialityClass: "PUBLIC" },
  ];
  for (const entry of tippingCases) {
    let outcome: string | null = null;
    try {
      assertNoTippingOff(entry);
      outcome = "ALLOW";
    } catch (error) {
      outcome = error instanceof Error ? `${(error as { code?: string }).code ?? error.name}:${error.message}` : String(error);
    }
    cases.push({ id: entry.id, kind: "tippingOff", ...entry, outcome });
  }

  const redactPayload = {
    code: "123456",
    amlCaseId: "case-1",
    risk_score: 88,
    internal_note: "internal",
    screeningState: "MATCH",
    merchantName: "Noor",
    nested: { watchlist: true, safe: "yes" },
  };
  cases.push({
    id: "tipping-06-redact-public",
    kind: "redact",
    confidentialityClass: "PUBLIC",
    payload: redactPayload,
    redacted: redactAmlPayload(redactPayload, "PUBLIC"),
  });
  cases.push({
    id: "tipping-07-redact-internal",
    kind: "redact",
    confidentialityClass: "INTERNAL",
    payload: redactPayload,
    redacted: redactAmlPayload(redactPayload, "INTERNAL"),
  });

  return {
    name: "templates.json",
    contract:
      "core-back/lib/communication/templates.ts ensureCommunicationTemplates (the 8 code-owned LOGIN_MFA / EMAIL_VERIFICATION / PASSWORD_RESET / PASSWORD_CHANGED rows, EN and AR, subject, INTERNAL, version 1, active) and core-back/engine/compliance/tippingOff.ts: extractTemplateVariables (`{{ name }}`), renderTemplate (null/missing -> empty), assertNoTippingOff (INTERNAL allowed; other classes may not reference an AML variable) and redactAmlPayload (sensitive keys dropped unless INTERNAL; nested objects are not traversed). Fixed render payload: code=123456, ttlMinutes=5, platformName=Payment Gateway, changedAt='2026-11-29 10:00'.",
    cases,
    extras: { renderValues: TEMPLATE_RENDER_VALUES },
  };
};

// ---------------------------------------------------------------------------
// spec-importer-schema.json
// ---------------------------------------------------------------------------

const buildSpecImporterSchema = (): ExtraVector => {
  const generatedAt = new Date("2026-01-01T00:00:00.000Z");
  const kit = buildTranscriptKit({ generatedAt });
  const jsonSchema = z.toJSONSchema(IntegrationSpecSchema, { io: "input", target: "draft-2020-12" });
  const markdown = kit.markdown;
  return {
    name: "spec-importer-schema.json",
    contract:
      "core-back/engine/specImporter/specSchema.ts IntegrationSpecSchema rendered by z.toJSONSchema(..., {io:'input', target:'draft-2020-12'}), plus core-back/engine/specImporter/TranscriptBuilder.ts buildTranscriptKit({generatedAt: 2026-01-01T00:00:00.000Z}): filename, contentType, specVersion, vocabulary and the markdown transcript (SHA-256 and byte length).",
    cases: [
      {
        id: "spec-importer-generic",
        markdown,
        markdownBytes: Buffer.byteLength(markdown, "utf8"),
        markdownSha256: sha256(markdown),
      },
    ],
    extras: {
      specVersion: kit.specVersion,
      filename: kit.filename,
      contentType: kit.contentType,
      jsonSchema,
      vocabulary: kit.vocabulary,
      generatedAt: generatedAt.toISOString(),
    },
  };
};

// ---------------------------------------------------------------------------
// pgbkv2.json
// ---------------------------------------------------------------------------

const PGBK_MASTER_HEX = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
const PGBK_SALT_HEX = "ffeeddccbbaa99887766554433221100";

const buildPgbkv2 = (): ExtraVector => {
  const master = masterKeyFromHex(PGBK_MASTER_HEX);
  const salt = Buffer.from(PGBK_SALT_HEX, "hex");
  const manifestKey = deriveManifestKey(master);
  const payloadKey = derivePayloadKey(master, salt, "pg", "backup-1");
  const text = "catalog:{\"backups\":1}";
  const signature = signText(text, master);

  const manifest = {
    schemaVersion: 2 as const,
    backupId: "bk-2026-11-29-001",
    target: "pg",
    kind: "full" as const,
    engine: "pg-native",
    clusterTopology: "single",
    startedAt: "2026-11-29T00:00:00.000Z",
    completedAt: "2026-11-29T00:01:00.000Z",
    startLsn: "0/0",
    endLsn: "0/16B6C50",
    uncompressedBytes: 1024,
    compressedBytes: 512,
    sha256Plaintext: "a".repeat(64),
    sha256Ciphertext: "b".repeat(64),
    encryption: {
      algorithm: "AES-256-GCM" as const,
      kdf: "HKDF-SHA256" as const,
      saltHex: PGBK_SALT_HEX,
      ivHex: "0".repeat(24),
      authTagHex: "c".repeat(32),
    },
    storageTargets: ["local", "s3"],
  };
  const signed = signManifest(manifest, master);
  const { signature: manifestSignature, ...rest } = signed;
  const manifestPayload = backupStableJson(rest);
  if (!verifyManifestSignature(signed, master)) {
    throw new Error("pgbkv2 vector: signed manifest does not verify");
  }

  const cases: VectorCase[] = [
    {
      id: "pgbkv2-01-keys",
      kind: "keys",
      masterKeyHex: master.toString("hex"),
      payloadSaltHex: PGBK_SALT_HEX,
      payloadTarget: "pg",
      payloadId: "backup-1",
      manifestKeyHex: manifestKey.toString("hex"),
      payloadKeyHex: payloadKey.toString("hex"),
    },
    {
      id: "pgbkv2-02-sign-text",
      kind: "signText",
      text,
      signature,
    },
    {
      id: "pgbkv2-03-manifest",
      kind: "manifest",
      manifest: rest,
      manifestPayload,
      signature: manifestSignature,
      verifies: true,
    },
    {
      id: "pgbkv2-04-invalid-hex",
      kind: "invalidMaster",
      input: "zz",
      error: (() => {
        try {
          masterKeyFromHex("zz");
          return null;
        } catch (error) {
          return error instanceof Error ? error.message : String(error);
        }
      })(),
    },
  ];

  return {
    name: "pgbkv2.json",
    contract:
      "deploy/backup-daemon/src/cryptoEnvelope.ts: PGBKv2 envelope constants, masterKeyFromHex validation, manifest key = HKDF-SHA256(master, salt 'pg-backup-v2-catalog', info 'manifest-hmac-sha256', 32), payload key = HKDF-SHA256(master, salt, 'pg-backup-v2:payload:<target>:<id>', 32), signText/signManifest = hex HMAC-SHA256(manifestKey, payload) where the manifest payload is stableJson(manifest without signature), and verifyManifestSignature. Fixed master, salt, manifest and text.",
    cases,
    extras: {
      envelopeMagic: ENVELOPE_MAGIC.toString("ascii"),
      envelopeVersion: ENVELOPE_VERSION,
      headerBytes: HEADER_BYTES,
      saltBytes: SALT_BYTES,
      ivBytes: IV_BYTES,
      tagBytes: TAG_BYTES,
    },
  };
};

// ---------------------------------------------------------------------------
// redis-messages.json
// ---------------------------------------------------------------------------

const buildRedisMessages = async (): Promise<ExtraVector> => {
  installDummyEnvironment();
  const realtime = (await import("../../../../core-back/lib/realtimeBus.ts")) as unknown as {
    REALTIME_ATTEMPT_TOPIC: string;
    REALTIME_POS_TOPIC: string;
  };
  const policies = ["local-fallback", "fail-open", "fail-closed", "", "nonsense", " LOCAL-FALLBACK "] as const;
  const cases: VectorCase[] = [
    {
      id: "redis-01-velocity-lua",
      kind: "lua",
      script: VELOCITY_LUA_SCRIPT,
      bytes: Buffer.byteLength(VELOCITY_LUA_SCRIPT, "utf8"),
      sha1: sha1(VELOCITY_LUA_SCRIPT),
    },
    {
      id: "redis-02-velocity-policies",
      kind: "policies",
      policies: VELOCITY_FAILURE_POLICIES,
    },
    {
      id: "redis-03-realtime-topics",
      kind: "topics",
      attempt: realtime.REALTIME_ATTEMPT_TOPIC,
      pos: realtime.REALTIME_POS_TOPIC,
    },
  ];
  policies.forEach((raw, index) => {
    cases.push({
      id: `redis-04-policy-${String(index + 1).padStart(2, "0")}`,
      kind: "policy",
      raw,
      parsed: parseVelocityFailurePolicy(raw),
    });
  });

  return {
    name: "redis-messages.json",
    contract:
      "core-back/lib/storageEngine/redisCacheAndVelocityAdapter.ts VELOCITY_LUA_SCRIPT (byte source and its Redis SCRIPT LOAD SHA-1), VELOCITY_FAILURE_POLICIES and parseVelocityFailurePolicy (trim/lower-case, unknown -> local-fallback), plus core-back/lib/realtimeBus.ts REALTIME_ATTEMPT_TOPIC / REALTIME_POS_TOPIC.",
    cases,
    notes: [
      "The generator installs dummy DATABASE_URL / mTLS paths / KMS_MASTER_KEY only for the realtimeBus import; no Redis connection is opened.",
    ],
  };
};

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

export const buildExtraVectors = async (): Promise<ExtraVector[]> => [
  buildContentDisposition(),
  buildScreening(),
  buildAuditHash(),
  buildCursor(),
  await buildTransforms(),
  buildReportTransforms(),
  await buildBcrypt(),
  await buildFakeRailsPrng(),
  await buildZodTransforms(),
  buildAcademyExam(),
  await buildSessionJwt(),
  await buildApiToken(),
  await buildMfa(),
  await buildTemplates(),
  buildSpecImporterSchema(),
  buildPgbkv2(),
  await buildRedisMessages(),
  buildFlowTransitions(),
  await buildOutboxPayloads(),
];
