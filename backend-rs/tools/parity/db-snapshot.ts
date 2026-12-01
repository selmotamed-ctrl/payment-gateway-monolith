/**
 * Business-level database snapshots for one Fake Rails journey.
 *
 * A whole-database checksum is the wrong tool here: the two seeds generate different UUIDs and
 * clocks, and a journey only touches a small set of rows. This snapshot selects the values that
 * define the outcome:
 *
 * - the attempt (status, substatus, canonical error, every money column, OTP attempts);
 * - the adjustments created for the attempt (the refund);
 * - the disputes created for the attempt (the Sandbox chargeback intake);
 * - journal control totals for the attempt's entries and those adjustments, grouped by account
 *   type, direction and currency;
 * - outbox events that carry the attempt/adjustment as their aggregate, grouped by topic/type;
 * - audit rows for the attempt/adjustment/merchant created during the journey, grouped by action,
 *   entity type and role.
 *
 * Ids and clocks are intentionally absent; the comparison is about the money and the state.
 */

import { connectSql, type SqlRunner } from "./db-client";
import { diffResponses, normalizeResponse, type DiffEntry } from "./normalize";

export interface AttemptSnapshot {
  status: string;
  substatus: string | null;
  canonicalError: string | null;
  currency: string;
  mode: string;
  env: string;
  requestedAmount: string;
  surchargeAmount: string;
  totalChargedAmount: string;
  settledAmount: string | null;
  gatewayFeeAmount: string | null;
  platformCommissionAmount: string;
  netMerchantAmount: string;
  otpAttempts: number;
  pointOfNoReturn: boolean;
}

export interface AdjustmentSnapshot {
  type: string;
  state: string;
  amount: string;
  reverseCommission: boolean;
}

export interface JournalTotal {
  accountType: string;
  direction: string;
  currency: string;
  lines: string;
  total: string;
}

export interface OutboxTotal {
  topic: string;
  aggregateType: string;
  processed: string;
  parked: string;
  events: string;
}

export interface AuditTotal {
  action: string;
  entityType: string;
  role: string;
  events: string;
}

export interface DisputeSnapshot {
  status: string;
  source: string;
  reasonCode: string;
  amount: string;
  currency: string;
}

export interface JourneyDbSnapshot {
  attempt: AttemptSnapshot | null;
  adjustments: AdjustmentSnapshot[];
  disputes: DisputeSnapshot[];
  journals: JournalTotal[];
  outbox: OutboxTotal[];
  audit: AuditTotal[];
}

export interface JourneySnapshotInput {
  attemptId: string;
  merchantId: string;
  since: string;
}

interface AttemptRow {
  status: string;
  substatus: string | null;
  canonical_error: string | null;
  currency: string;
  mode: string;
  env: string;
  requested_amount: string;
  surcharge_amount: string;
  total_charged_amount: string;
  settled_amount: string | null;
  gateway_fee_amount: string | null;
  platform_commission_amount: string;
  net_merchant_amount: string;
  otp_attempts: number;
  point_of_no_return: boolean;
}

interface AdjustmentRow {
  id: string;
  type: string;
  state: string;
  amount: string;
  reverse_commission: boolean;
}

interface JournalRow {
  account_type: string;
  direction: string;
  currency: string;
  lines: string;
  total: string;
}

interface OutboxRow {
  topic: string;
  aggregate_type: string;
  processed: string;
  parked: string;
  events: string;
}

interface AuditRow {
  action: string;
  entity_type: string;
  role: string;
  events: string;
}

interface DisputeRow {
  id: string;
  status: string;
  source: string;
  reason_code: string;
  amount: string;
  currency: string;
}

const attemptFromRow = (row: AttemptRow): AttemptSnapshot => ({
  status: String(row.status),
  substatus: row.substatus ?? null,
  canonicalError: row.canonical_error ?? null,
  currency: String(row.currency),
  mode: String(row.mode),
  env: String(row.env),
  requestedAmount: String(row.requested_amount),
  surchargeAmount: String(row.surcharge_amount),
  totalChargedAmount: String(row.total_charged_amount),
  settledAmount: row.settled_amount ?? null,
  gatewayFeeAmount: row.gateway_fee_amount ?? null,
  platformCommissionAmount: String(row.platform_commission_amount),
  netMerchantAmount: String(row.net_merchant_amount),
  otpAttempts: Number(row.otp_attempts),
  pointOfNoReturn: row.point_of_no_return === true,
});

/** Read the snapshot for one attempt. `since` bounds outbox/audit rows to this journey. */
export const readJourneySnapshot = async (
  sql: SqlRunner,
  input: JourneySnapshotInput,
): Promise<JourneyDbSnapshot> => {
  const attempts = await sql.query<AttemptRow>(
    `SELECT status::text AS status,
            substatus,
            canonical_error,
            currency::text AS currency,
            mode,
            env::text AS env,
            requested_amount::text AS requested_amount,
            surcharge_amount::text AS surcharge_amount,
            total_charged_amount::text AS total_charged_amount,
            settled_amount::text AS settled_amount,
            gateway_fee_amount::text AS gateway_fee_amount,
            platform_commission_amount::text AS platform_commission_amount,
            net_merchant_amount::text AS net_merchant_amount,
            otp_attempts,
            point_of_no_return
       FROM payment_attempts
      WHERE id = $1::uuid`,
    [input.attemptId],
  );
  const attempt = attempts[0] ? attemptFromRow(attempts[0]) : null;

  const adjustments = await sql.query<AdjustmentRow>(
    `SELECT id::text AS id,
            type::text AS type,
            state::text AS state,
            amount::text AS amount,
            reverse_commission
       FROM adjustments
      WHERE source_attempt_id = $1::uuid
      ORDER BY type, state, amount`,
    [input.attemptId],
  );
  const adjustmentIds = adjustments.map((row) => String(row.id));

  const disputes = await sql.query<DisputeRow>(
    `SELECT id::text AS id,
            status::text AS status,
            source::text AS source,
            reason_code,
            amount::text AS amount,
            currency::text AS currency
       FROM disputes
      WHERE attempt_id = $1::uuid
      ORDER BY status, reason_code, amount`,
    [input.attemptId],
  );
  const entityIds = [input.attemptId, ...adjustmentIds, ...disputes.map((row) => String(row.id))];

  const journals = await sql.query<JournalRow>(
    `SELECT ga.account_type::text AS account_type,
            jl.direction::text AS direction,
            ga.currency::text AS currency,
            count(*)::text AS lines,
            sum(jl.amount)::text AS total
       FROM journal_lines jl
       JOIN journal_entries je ON je.id = jl.entry_id
       JOIN gl_accounts ga ON ga.id = jl.gl_account_id
      WHERE (je.ref_type = 'PAYMENT_ATTEMPT' AND je.ref_id = $1)
         OR (je.ref_type = 'ADJUSTMENT' AND je.ref_id = ANY($2::text[]))
      GROUP BY 1, 2, 3
      ORDER BY 1, 2, 3`,
    [input.attemptId, adjustmentIds],
  );

  const outbox = await sql.query<OutboxRow>(
    `SELECT topic,
            aggregate_type,
            (processed_at IS NOT NULL)::text AS processed,
            (parked_at IS NOT NULL)::text AS parked,
            count(*)::text AS events
       FROM outbox_events
      WHERE created_at >= $1::timestamptz
        AND aggregate_id = ANY($2::text[])
      GROUP BY 1, 2, 3, 4
      ORDER BY 1, 2, 3, 4`,
    [input.since, entityIds],
  );

  const audit = await sql.query<AuditRow>(
    `SELECT action,
            entity_type::text AS entity_type,
            role::text AS role,
            count(*)::text AS events
       FROM audit_log
      WHERE created_at >= $1::timestamptz
        AND (entity_id = ANY($2::text[]) OR entity_id = $3)
      GROUP BY 1, 2, 3
      ORDER BY 1, 2, 3`,
    [input.since, entityIds, input.merchantId],
  );

  return {
    attempt,
    adjustments: adjustments.map((row) => ({
      type: String(row.type),
      state: String(row.state),
      amount: String(row.amount),
      reverseCommission: row.reverse_commission === true,
    })),
    disputes: disputes.map((row) => ({
      status: String(row.status),
      source: String(row.source),
      reasonCode: String(row.reason_code),
      amount: String(row.amount),
      currency: String(row.currency),
    })),
    journals: journals.map((row) => ({
      accountType: String(row.account_type),
      direction: String(row.direction),
      currency: String(row.currency),
      lines: String(row.lines),
      total: String(row.total),
    })),
    outbox: outbox.map((row) => ({
      topic: String(row.topic),
      aggregateType: String(row.aggregate_type),
      processed: String(row.processed),
      parked: String(row.parked),
      events: String(row.events),
    })),
    audit: audit.map((row) => ({
      action: String(row.action),
      entityType: String(row.entity_type),
      role: String(row.role),
      events: String(row.events),
    })),
  };
};

/** Open a snapshot connection (the caller owns `close`). */
export const openSnapshotSql = (databaseUrl: string): SqlRunner => connectSql(databaseUrl);

/** Normalised form used for comparison; ids and clocks are not part of the projection. */
export const normalizeSnapshot = (snapshot: JourneyDbSnapshot) =>
  normalizeResponse({
    status: 200,
    headers: { "content-type": "application/json" },
    body: JSON.stringify(snapshot),
  });

export const compareSnapshots = (
  a: JourneyDbSnapshot,
  b: JourneyDbSnapshot,
): { equal: boolean; differences: DiffEntry[] } =>
  diffResponses(normalizeSnapshot(a), normalizeSnapshot(b));
