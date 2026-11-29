/**
 * `outbox-payloads.json` — representative transactional-outbox envelopes and their payloads.
 *
 * The payloads are built inside the transactions that change the aggregate, so there is no public
 * builder function to import. This file therefore:
 *
 * 1. imports the real `enqueueOutboxEvent` writer (`core-back/lib/storageEngine/outbox.ts`) and
 *    records the exact `outboxEvent.create` data it would persist (merchantId normalised to null,
 *    fixed createdAt), using the same key order and values the producer sites write;
 * 2. verifies every payload key, in order, against the producer source file (a renamed, reordered
 *    or removed key fails generation instead of silently producing a stale vector);
 * 3. imports the real `aggregateAttemptTransitions` (`core-back/lib/storageEngine/outboxWorkers.ts`)
 *    and records its output for a multi-event batch, so the Rust read-model projector can be
 *    compared with the TypeScript one;
 * 4. imports the real `webhookEventTypeOf` and `WEBHOOK_EVENT_TYPES`
 *    (`core-back/engine/webhooks/events.ts`) for the merchant-webhook projection.
 *
 * Identifiers and timestamps are fixed constants, so regeneration is byte-stable. Only the
 * `attempt.transitioned` terminal payloads have a Rust builder
 * (`pg_workers::outbox::OutboxEnvelope::attempt_transitioned`); the other topics are written as
 * inline JSON or SQL by their producers and are asserted through the envelope/payload contract in
 * `crates/pg-workers/tests/golden_outbox_payloads.rs`.
 */

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import {
  WEBHOOK_EVENT_TYPES,
  WEBHOOK_MAX_ATTEMPTS,
  WEBHOOK_RETRY_DELAYS_MS,
  WEBHOOK_TEST_EVENT,
  webhookEventTypeOf,
} from "../../../../core-back/engine/webhooks/events.ts";
import type {
  OutboxEnvelope,
  OutboxTopic,
} from "../../../../core-back/lib/storageEngine/ports.ts";
import { enqueueOutboxEvent } from "../../../../core-back/lib/storageEngine/outbox.ts";
import { aggregateAttemptTransitions } from "../../../../core-back/lib/storageEngine/outboxWorkers.ts";

export interface GoldenVector {
  name: string;
  contract: string;
  cases: Array<{ id: string; [key: string]: unknown }>;
  extras?: Record<string, unknown>;
  notes?: readonly string[];
}

const ATTEMPT_ID = "018f0000-0000-7000-8000-000000000001";
const MERCHANT_ID = "018f0000-0000-7000-8000-000000000002";
const ROUTE_ID = "018f0000-0000-7000-8000-000000000003";
const DISPUTE_ID = "018f0000-0000-7000-8000-000000000004";
const CASHOUT_ID = "018f0000-0000-7000-8000-000000000005";
const LINK_ID = "018f0000-0000-7000-8000-000000000006";
const LINK_KEY = "pl_7f3c9a2e";
const EXTERNAL_REFERENCE = "EXT-DSP-2026-0001";
const PAYMENT_REFERENCE = "PAY-2026-0001";

/** Day 1 drives the creation/success deltas; day 2 separates the failure delta in the batch. */
const DAY_ONE = "2026-11-29T10:00:00.000Z";
const DAY_TWO = "2026-11-30T10:05:00.000Z";
const EVIDENCE_DUE_AT = "2026-12-06T10:00:00.000Z";
/** Stable `outbox_events.created_at` for the captured writer rows. */
const ROW_CREATED_AT = new Date("2026-11-29T10:00:05.000Z");

const ATTEMPT_KEYS = [
  "event",
  "attemptId",
  "merchantId",
  "routeId",
  "currency",
  "status",
  "substatus",
  "totalChargedAmount",
  "netMerchantAmount",
  "occurredAt",
] as const;

interface AttemptPayloadInput {
  event?: "created" | "terminal";
  status: string;
  substatus: string | null;
  merchantId: string | null;
  routeId: string | null;
  netMerchantAmount: string | null;
  occurredAt: string;
}

const attemptPayload = (input: AttemptPayloadInput): Record<string, unknown> => ({
  event: input.event ?? "terminal",
  attemptId: ATTEMPT_ID,
  merchantId: input.merchantId,
  routeId: input.routeId,
  currency: "LYD",
  status: input.status,
  substatus: input.substatus,
  totalChargedAmount: "125.5",
  netMerchantAmount: input.netMerchantAmount,
  occurredAt: input.occurredAt,
});

const CREATED_PAYLOAD = attemptPayload({
  event: "created",
  status: "CREATED",
  substatus: null,
  merchantId: MERCHANT_ID,
  routeId: ROUTE_ID,
  netMerchantAmount: "121.75",
  occurredAt: DAY_ONE,
});
const SUCCEEDED_PAYLOAD = attemptPayload({
  status: "SUCCEEDED",
  substatus: null,
  merchantId: MERCHANT_ID,
  routeId: ROUTE_ID,
  netMerchantAmount: "121.75",
  occurredAt: DAY_ONE,
});
const FAILED_PAYLOAD = attemptPayload({
  status: "FAILED",
  substatus: null,
  merchantId: MERCHANT_ID,
  routeId: ROUTE_ID,
  netMerchantAmount: "121.75",
  occurredAt: DAY_TWO,
});
const EXPIRED_PAYLOAD = attemptPayload({
  status: "EXPIRED",
  substatus: null,
  merchantId: MERCHANT_ID,
  routeId: ROUTE_ID,
  netMerchantAmount: "121.75",
  occurredAt: DAY_TWO,
});
const REFUNDED_PAYLOAD = attemptPayload({
  status: "REFUNDED",
  substatus: null,
  merchantId: MERCHANT_ID,
  routeId: ROUTE_ID,
  netMerchantAmount: "121.75",
  occurredAt: DAY_TWO,
});
const AML_RELEASED_PAYLOAD = attemptPayload({
  status: "SUCCEEDED",
  substatus: "AML_RELEASED",
  merchantId: MERCHANT_ID,
  routeId: ROUTE_ID,
  netMerchantAmount: "121.75",
  occurredAt: DAY_ONE,
});
const AML_VOID_PAYLOAD = attemptPayload({
  status: "FAILED",
  substatus: "AML_VOID",
  merchantId: null,
  routeId: null,
  netMerchantAmount: null,
  occurredAt: DAY_ONE,
});
const OPEN_VERIFYING_PAYLOAD = attemptPayload({
  status: "VERIFYING",
  substatus: null,
  merchantId: MERCHANT_ID,
  routeId: ROUTE_ID,
  netMerchantAmount: "121.75",
  occurredAt: DAY_ONE,
});

const DISPUTE_OPENED_GOVERNANCE_PAYLOAD: Record<string, unknown> = {
  disputeId: DISPUTE_ID,
  paymentId: ATTEMPT_ID,
  externalReference: EXTERNAL_REFERENCE,
  amount: "125.5000",
  currency: "LYD",
  reasonCode: "FRAUD",
  evidenceDueAt: EVIDENCE_DUE_AT,
  occurredAt: DAY_ONE,
};

const DISPUTE_OPENED_SANDBOX_PAYLOAD: Record<string, unknown> = {
  disputeId: DISPUTE_ID,
  attemptId: ATTEMPT_ID,
  reference: PAYMENT_REFERENCE,
  amount: "125.5000",
  currency: "LYD",
  occurredAt: DAY_ONE,
};

const DISPUTE_CLOSED_WON_PAYLOAD: Record<string, unknown> = {
  disputeId: DISPUTE_ID,
  outcome: "WON",
  amount: "125.5000",
  occurredAt: DAY_TWO,
};

const DISPUTE_CLOSED_LOST_PAYLOAD: Record<string, unknown> = {
  disputeId: DISPUTE_ID,
  outcome: "LOST",
  amount: "125.5000",
  occurredAt: DAY_TWO,
};

const DISPUTE_CLOSED_DEADLINE_PAYLOAD: Record<string, unknown> = {
  disputeId: DISPUTE_ID,
  outcome: "LOST",
  reason: "EVIDENCE_NOT_SUBMITTED",
  amount: "125.5000",
  occurredAt: DAY_TWO,
};

const CASHOUT_PAID_PAYLOAD: Record<string, unknown> = {
  cashoutId: CASHOUT_ID,
  amount: "80.2500",
  currency: "LYD",
  occurredAt: DAY_ONE,
};

const CASHOUT_FAILED_PAYLOAD: Record<string, unknown> = {
  cashoutId: CASHOUT_ID,
  amount: "80.2500",
  currency: "LYD",
  occurredAt: DAY_ONE,
};

const LINK_EXPIRED_PAYLOAD: Record<string, unknown> = {
  linkId: LINK_ID,
  linkKey: LINK_KEY,
  expiredAt: DAY_ONE,
};

interface CapturedRow {
  topic: string;
  aggregateType: string;
  aggregateId: string;
  merchantId: string | null;
  payloadJson: unknown;
  createdAt: Date;
}

const captureRow = async (envelope: OutboxEnvelope): Promise<CapturedRow> => {
  const rows: CapturedRow[] = [];
  const client = {
    outboxEvent: {
      create: async (args: { data: CapturedRow }): Promise<void> => {
        rows.push(args.data);
      },
    },
  };
  await enqueueOutboxEvent(client, envelope, ROW_CREATED_AT);
  const row = rows[0];
  if (!row) {
    throw new Error(`enqueueOutboxEvent wrote no row for ${envelope.topic}`);
  }
  return row;
};

const envelope = (
  topic: OutboxTopic,
  aggregateType: string,
  aggregateId: string,
  merchantId: string | null,
  payload: Record<string, unknown>,
): OutboxEnvelope => ({ topic, aggregateType, aggregateId, merchantId, payload });

const ATTEMPT_ENVELOPE = (payload: Record<string, unknown>): OutboxEnvelope =>
  envelope(
    "attempt.transitioned",
    "PAYMENT_ATTEMPT",
    ATTEMPT_ID,
    typeof payload.merchantId === "string" ? payload.merchantId : null,
    payload,
  );

const sourceCache = new Map<string, string>();

const sourceText = (relativePath: string): string => {
  const cached = sourceCache.get(relativePath);
  if (cached !== undefined) return cached;
  const text = readFileSync(
    fileURLToPath(new URL(`../../../../${relativePath}`, import.meta.url)),
    "utf8",
  );
  sourceCache.set(relativePath, text);
  return text;
};

interface ProducerSource {
  file: string;
  anchor: string;
  keys: readonly string[];
}

/**
 * Verify the payload keys against the producer source. The window starts at the anchor and, when
 * the producer writes a `payload: {` / `payloadJson: {` / `jsonb_build_object(` object, at that
 * object so sibling envelope keys (for example `merchantId`) cannot reorder the check.
 */
const assertSourceKeys = (source: ProducerSource): void => {
  const text = sourceText(source.file);
  const start = text.indexOf(source.anchor);
  if (start < 0) {
    throw new Error(
      `${source.file}: producer anchor ${JSON.stringify(source.anchor)} was not found; the ` +
        "payload moved and outbox-payloads.json must be reviewed",
    );
  }
  const window = text.slice(start, start + 4_000);
  const objectOffsets = ["payload: {", "payloadJson: {", "jsonb_build_object("]
    .map((needle) => window.indexOf(needle))
    .filter((offset) => offset >= 0);
  const body = objectOffsets.length > 0 ? window.slice(Math.min(...objectOffsets)) : window;

  const positions = source.keys.map((key) => {
    const needles = [`"${key}":`, `'${key}'`, `${key}:`, `${key},`];
    const offsets = needles.map((needle) => body.indexOf(needle)).filter((offset) => offset >= 0);
    return { key, offset: offsets.length > 0 ? Math.min(...offsets) : -1 };
  });
  const missing = positions.filter((entry) => entry.offset < 0).map((entry) => entry.key);
  if (missing.length > 0) {
    throw new Error(
      `${source.file}: payload key(s) ${missing.join(", ")} are no longer written near ` +
        `${JSON.stringify(source.anchor)}; update outbox-payloads.json and its Rust consumer`,
    );
  }
  const ordered = [...positions]
    .sort((left, right) => left.offset - right.offset)
    .map((entry) => entry.key);
  if (ordered.join("|") !== source.keys.join("|")) {
    throw new Error(
      `${source.file}: payload key order near ${JSON.stringify(source.anchor)} is now ` +
        `[${ordered.join(", ")}], expected [${source.keys.join(", ")}]; update the vector and ` +
        "its Rust consumer",
    );
  }
};

interface EnvelopeSpec {
  id: string;
  producer: string;
  source: ProducerSource;
  envelope: OutboxEnvelope;
}

const ENVELOPE_SPECS: readonly EnvelopeSpec[] = [
  {
    id: "outbox-01-attempt-created",
    producer: "core-back/engine/db/repositories.ts:533-558 (createAttempt)",
    source: {
      file: "core-back/engine/db/repositories.ts",
      anchor: "createAttempt: async (tx, data)",
      keys: ATTEMPT_KEYS,
    },
    envelope: ATTEMPT_ENVELOPE(CREATED_PAYLOAD),
  },
  {
    id: "outbox-02-attempt-terminal-succeeded",
    producer: "core-back/engine/runtime/attemptRepository.ts:280-298 (updateAttempt terminal marker)",
    source: {
      file: "core-back/engine/runtime/attemptRepository.ts",
      anchor: "terminalStatuses.includes(String(data.status))",
      keys: ATTEMPT_KEYS,
    },
    envelope: ATTEMPT_ENVELOPE(SUCCEEDED_PAYLOAD),
  },
  {
    id: "outbox-03-attempt-terminal-failed",
    producer: "core-back/engine/db/repositories.ts:588-613 (updateAttempt terminal)",
    source: {
      file: "core-back/engine/db/repositories.ts",
      anchor: "updateAttempt: async (tx, id, patch)",
      keys: ATTEMPT_KEYS,
    },
    envelope: ATTEMPT_ENVELOPE(FAILED_PAYLOAD),
  },
  {
    id: "outbox-04-attempt-terminal-expired",
    producer: "core-back/engine/runtime/attemptRepository.ts:280-298 (updateAttempt terminal marker)",
    source: {
      file: "core-back/engine/runtime/attemptRepository.ts",
      anchor: "terminalStatuses.includes(String(data.status))",
      keys: ATTEMPT_KEYS,
    },
    envelope: ATTEMPT_ENVELOPE(EXPIRED_PAYLOAD),
  },
  {
    id: "outbox-05-attempt-terminal-refunded",
    producer: "core-back/engine/db/repositories.ts:588-613 (updateAttempt terminal)",
    source: {
      file: "core-back/engine/db/repositories.ts",
      anchor: "updateAttempt: async (tx, id, patch)",
      keys: ATTEMPT_KEYS,
    },
    envelope: ATTEMPT_ENVELOPE(REFUNDED_PAYLOAD),
  },
  {
    id: "outbox-06-attempt-terminal-aml-release",
    producer: "core-back/engine/governance/GovernanceExecution.ts:1827-1857 (enqueueAttemptTerminalOutbox)",
    source: {
      file: "core-back/engine/governance/GovernanceExecution.ts",
      anchor: "const enqueueAttemptTerminalOutbox",
      keys: ATTEMPT_KEYS,
    },
    envelope: ATTEMPT_ENVELOPE(AML_RELEASED_PAYLOAD),
  },
  {
    id: "outbox-07-attempt-terminal-aml-void",
    producer: "core-back/engine/governance/GovernanceExecution.ts:1827-1857 (enqueueAttemptTerminalOutbox)",
    source: {
      file: "core-back/engine/governance/GovernanceExecution.ts",
      anchor: "const enqueueAttemptTerminalOutbox",
      keys: ATTEMPT_KEYS,
    },
    envelope: envelope(
      "attempt.transitioned",
      "PAYMENT_ATTEMPT",
      ATTEMPT_ID,
      null,
      AML_VOID_PAYLOAD,
    ),
  },
  {
    id: "outbox-08-dispute-opened-governance",
    producer: "core-back/engine/governance/GovernanceExecution.ts:2219-2235 (openDispute)",
    source: {
      file: "core-back/engine/governance/GovernanceExecution.ts",
      anchor: 'topic: "dispute.opened"',
      keys: [
        "disputeId",
        "paymentId",
        "externalReference",
        "amount",
        "currency",
        "reasonCode",
        "evidenceDueAt",
        "occurredAt",
      ],
    },
    envelope: envelope(
      "dispute.opened",
      "DISPUTE",
      DISPUTE_ID,
      MERCHANT_ID,
      DISPUTE_OPENED_GOVERNANCE_PAYLOAD,
    ),
  },
  {
    id: "outbox-09-dispute-opened-sandbox",
    producer: "core-back/api/internal/sandboxControl.ts:995-1012 (sandbox dispute simulator)",
    source: {
      file: "core-back/api/internal/sandboxControl.ts",
      anchor: 'topic: "dispute.opened"',
      keys: ["disputeId", "attemptId", "reference", "amount", "currency", "occurredAt"],
    },
    envelope: envelope(
      "dispute.opened",
      "DISPUTE",
      DISPUTE_ID,
      MERCHANT_ID,
      DISPUTE_OPENED_SANDBOX_PAYLOAD,
    ),
  },
  {
    id: "outbox-10-dispute-closed-won",
    producer: "core-back/engine/governance/GovernanceExecution.ts:3183-3197 (chargeback execution)",
    source: {
      file: "core-back/engine/governance/GovernanceExecution.ts",
      anchor: 'topic: "dispute.closed"',
      keys: ["disputeId", "outcome", "amount", "occurredAt"],
    },
    envelope: envelope(
      "dispute.closed",
      "DISPUTE",
      DISPUTE_ID,
      MERCHANT_ID,
      DISPUTE_CLOSED_WON_PAYLOAD,
    ),
  },
  {
    id: "outbox-11-dispute-closed-lost",
    producer: "core-back/engine/governance/GovernanceExecution.ts:3183-3197 (chargeback execution)",
    source: {
      file: "core-back/engine/governance/GovernanceExecution.ts",
      anchor: 'topic: "dispute.closed"',
      keys: ["disputeId", "outcome", "amount", "occurredAt"],
    },
    envelope: envelope(
      "dispute.closed",
      "DISPUTE",
      DISPUTE_ID,
      MERCHANT_ID,
      DISPUTE_CLOSED_LOST_PAYLOAD,
    ),
  },
  {
    id: "outbox-12-dispute-closed-deadline",
    producer: "core-back/engine/workers/deadlines/disputeDeadlines.ts:130-135 (evidence deadline default loss)",
    source: {
      file: "core-back/engine/workers/deadlines/disputeDeadlines.ts",
      anchor: "SELECT 'dispute.closed'",
      keys: ["disputeId", "outcome", "reason", "amount", "occurredAt"],
    },
    envelope: envelope(
      "dispute.closed",
      "DISPUTE",
      DISPUTE_ID,
      MERCHANT_ID,
      DISPUTE_CLOSED_DEADLINE_PAYLOAD,
    ),
  },
  {
    id: "outbox-13-cashout-paid",
    producer: "core-back/engine/governance/GovernanceExecution.ts:3459-3467 (cash-out execution)",
    source: {
      file: "core-back/engine/governance/GovernanceExecution.ts",
      anchor: 'topic: "cashout.paid"',
      keys: ["cashoutId", "amount", "currency", "occurredAt"],
    },
    envelope: envelope("cashout.paid", "CASHOUT_REQUEST", CASHOUT_ID, MERCHANT_ID, CASHOUT_PAID_PAYLOAD),
  },
  {
    id: "outbox-14-cashout-failed",
    producer: "core-back/engine/governance/GovernanceExecution.ts:3307-3315 (cash-out rejection)",
    source: {
      file: "core-back/engine/governance/GovernanceExecution.ts",
      anchor: 'topic: "cashout.failed"',
      keys: ["cashoutId", "amount", "currency", "occurredAt"],
    },
    envelope: envelope(
      "cashout.failed",
      "CASHOUT_REQUEST",
      CASHOUT_ID,
      MERCHANT_ID,
      CASHOUT_FAILED_PAYLOAD,
    ),
  },
  {
    id: "outbox-15-link-expired",
    producer: "core-back/engine/workers/ExpiryHousekeepingWorker.ts:360-368 (expired link sweep)",
    source: {
      file: "core-back/engine/workers/ExpiryHousekeepingWorker.ts",
      anchor: "SELECT 'link.expired'",
      keys: ["linkId", "linkKey", "expiredAt"],
    },
    envelope: envelope("link.expired", "payment_link", LINK_ID, MERCHANT_ID, LINK_EXPIRED_PAYLOAD),
  },
];

const eventJson = (entry: OutboxEnvelope): Record<string, unknown> => ({
  topic: entry.topic,
  aggregateType: entry.aggregateType,
  aggregateId: entry.aggregateId,
  merchantId: entry.merchantId ?? null,
  payload: entry.payload,
});

export const buildOutboxPayloads = async (): Promise<GoldenVector> => {
  const cases: Array<{ id: string; [key: string]: unknown }> = [];

  for (const spec of ENVELOPE_SPECS) {
    assertSourceKeys(spec.source);
    const row = await captureRow(spec.envelope);
    const merchantId = spec.envelope.merchantId ?? null;
    if (row.topic !== spec.envelope.topic) {
      throw new Error(`${spec.id}: enqueueOutboxEvent wrote topic ${row.topic}`);
    }
    if ((row.merchantId ?? null) !== merchantId) {
      throw new Error(`${spec.id}: enqueueOutboxEvent merchantId ${String(row.merchantId)}`);
    }
    if (row.payloadJson !== spec.envelope.payload) {
      throw new Error(`${spec.id}: enqueueOutboxEvent wrote a different payload object`);
    }
    cases.push({
      id: spec.id,
      kind: "envelope",
      producer: spec.producer,
      topic: spec.envelope.topic,
      aggregateType: spec.envelope.aggregateType,
      aggregateId: spec.envelope.aggregateId,
      merchantId,
      payload: spec.envelope.payload,
      webhookEventType: webhookEventTypeOf(spec.envelope.topic, spec.envelope.payload),
      row: {
        topic: row.topic,
        aggregateType: row.aggregateType,
        aggregateId: row.aggregateId,
        merchantId: row.merchantId ?? null,
        payloadJson: row.payloadJson,
        createdAt: row.createdAt.toISOString(),
      },
    });
  }

  // A multi-event batch for the TypeScript read-model projector. It mixes creation, success and
  // failure on two days, a null payload merchant that only the envelope supplies, and two events
  // the projector must ignore (an open VERIFYING transition and a terminal REFUNDED status, which
  // is neither a success nor a processing failure).
  const batch: OutboxEnvelope[] = [
    ATTEMPT_ENVELOPE(CREATED_PAYLOAD),
    ATTEMPT_ENVELOPE(SUCCEEDED_PAYLOAD),
    ATTEMPT_ENVELOPE(FAILED_PAYLOAD),
    envelope(
      "attempt.transitioned",
      "PAYMENT_ATTEMPT",
      ATTEMPT_ID,
      MERCHANT_ID,
      AML_VOID_PAYLOAD,
    ),
    ATTEMPT_ENVELOPE(REFUNDED_PAYLOAD),
    ATTEMPT_ENVELOPE(OPEN_VERIFYING_PAYLOAD),
  ];
  const deltas = aggregateAttemptTransitions(batch);
  const expectedDeltas = {
    merchants: deltas.merchants.map((row) => ({
      merchantId: row.merchantId,
      day: row.day,
      currency: row.currency,
      attemptCount: row.attemptCount,
      successCount: row.successCount,
      failureCount: row.failureCount,
      grossAmount: row.grossAmount.toFixed(4),
      netAmount: row.netAmount.toFixed(4),
      successAmount: row.successAmount.toFixed(4),
      successNetAmount: row.successNetAmount.toFixed(4),
    })),
    routes: deltas.routes.map((row) => ({
      routeId: row.routeId,
      day: row.day,
      currency: row.currency,
      attemptCount: row.attemptCount,
      successCount: row.successCount,
      volumeAmount: row.volumeAmount.toFixed(4),
    })),
  };
  if (expectedDeltas.merchants.length !== 2 || expectedDeltas.routes.length !== 2) {
    throw new Error(
      `the batch must fold to 2 merchant and 2 route rows, got ${expectedDeltas.merchants.length} ` +
        `and ${expectedDeltas.routes.length}`,
    );
  }
  cases.push({
    id: "outbox-90-attempt-read-model-batch",
    kind: "read-model-batch",
    producer: "core-back/lib/storageEngine/outboxWorkers.ts:141-214 (aggregateAttemptTransitions)",
    events: batch.map(eventJson),
    expectedDeltas,
  });

  const producers = [...new Set(ENVELOPE_SPECS.map((spec) => spec.producer))].sort();

  return {
    name: "outbox-payloads.json",
    contract:
      "Transactional-outbox envelopes produced by the core money path. `row` is the exact " +
      "`outboxEvent.create` data of core-back/lib/storageEngine/outbox.ts enqueueOutboxEvent for " +
      "the envelope (merchantId ?? null, createdAt fixed at 2026-11-29T10:00:05.000Z); payload " +
      "key names and order are verified against the producer source. attempt.transitioned " +
      "payloads carry event/attemptId/merchantId/routeId/currency/status/substatus/" +
      "totalChargedAmount/netMerchantAmount/occurredAt; the repository writers use Prisma Decimal " +
      "strings with their natural scale, the governance AML finalizer can write a null " +
      "netMerchantAmount, and dispute/cash-out amounts are toFixed(4). dispute.opened has a " +
      "governance shape (paymentId/externalReference/reasonCode/evidenceDueAt) and a sandbox " +
      "shape (attemptId/reference); dispute.closed has the adjustment shape " +
      "(disputeId/outcome/amount) and the evidence-deadline shape (adds reason). link.expired " +
      "carries linkId/linkKey/expiredAt. The read-model case is the TypeScript " +
      "aggregateAttemptTransitions output for the embedded batch (merchant and route daily deltas, " +
      "amounts at 4 dp). webhookEventType is core-back/engine/webhooks/events.ts webhookEventTypeOf.",
    cases,
    extras: {
      webhookEventTypes: [...WEBHOOK_EVENT_TYPES],
      webhookTestEvent: WEBHOOK_TEST_EVENT,
      webhookRetryDelaysMs: [...WEBHOOK_RETRY_DELAYS_MS],
      webhookMaxAttempts: WEBHOOK_MAX_ATTEMPTS,
      producers,
    },
    notes: [
      "Payloads are written inside transactions and are not exposed by a builder, so the keys are " +
        "verified against each producer source before a case is emitted; values are fixed " +
        "constants chosen to exercise null merchant/route/substatus, Prisma Decimal scale and " +
        "toFixed(4) amounts.",
      "Only attempt.transitioned terminal payloads have a pg-workers builder; the created payload " +
        "and the other topics are asserted through the envelope/payload contract and the " +
        "read-model projector in crates/pg-workers/tests/golden_outbox_payloads.rs.",
      "aggregateAttemptTransitions and enqueueOutboxEvent are imported from the real modules; " +
        "importing them opens no database connection.",
    ],
  };
};
