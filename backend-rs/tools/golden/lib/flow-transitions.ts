/**
 * `flow-transitions.json` — the attempt state machine, from the real TypeScript modules.
 *
 * The engine table `ALLOWED_TRANSITIONS` is module-private in
 * `core-back/engine/flow/DynamicRailEngine.ts:295-314`. The seeder mirror
 * `core-back/prisma/syntheticSeeder/lifecycle.ts` exports the same table (plus the governance
 * edges the AML case executor takes outside the engine), and
 * `core-back/test/synthetic-seeder-realism.test.ts:286` already fails when the two drift apart.
 * This builder imports the exported mirror and additionally parses the engine source and refuses
 * to emit a vector if the two disagree, so the vector is generated from the real table without
 * importing the IO-heavy engine module (which pulls Prisma, the ledger and the vault).
 *
 * `finalizeGuardFor` is private too; the rule is re-stated here verbatim (same precedent as
 * `decimalRoundingModeOf` in `generate.ts`, which cannot import the checkout router either).
 *
 * The 14 x 14 ordered pairs make every decision in
 * `pg-domain-flow::transition::effective_status_transition` a vector case:
 * `IDEMPOTENT`, `ALLOWED`, `ATTEMPT_TERMINAL` or `INVALID_ATTEMPT_TRANSITION`.
 */

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import {
  ATTEMPT_TRANSITIONS,
  GOVERNANCE_TRANSITIONS,
  IN_FLIGHT_STATUSES,
  INITIAL_STATUSES,
  SETTLED_STATUSES,
  SLOT_RELEASING_STATUSES,
  TERMINAL_STATUSES,
} from "../../../../core-back/prisma/syntheticSeeder/lifecycle.ts";

export interface GoldenVector {
  name: string;
  contract: string;
  cases: Array<{ id: string; [key: string]: unknown }>;
  extras?: Record<string, unknown>;
  notes?: readonly string[];
}

const ENGINE_SOURCE = "core-back/engine/flow/DynamicRailEngine.ts";
const MIRROR_SOURCE = "core-back/prisma/syntheticSeeder/lifecycle.ts";

/** `finalizeGuardFor` (`DynamicRailEngine.ts:285-293`), re-stated because it is module-private. */
const FINALIZE_IDEMPOTENT = new Set(["SUCCEEDED", "PARTIALLY_REFUNDED", "REFUNDED", "DISPUTED"]);
const FINALIZE_REFUSE = new Set(["CANCELLED", "BLOCKED"]);

type FinalizeGuard = "ALLOW" | "IDEMPOTENT" | "REFUSE";

const finalizeGuardFor = (status: string): FinalizeGuard => {
  if (FINALIZE_IDEMPOTENT.has(status)) return "IDEMPOTENT";
  if (FINALIZE_REFUSE.has(status)) return "REFUSE";
  return "ALLOW";
};

const readSource = (relativePath: string): string =>
  readFileSync(fileURLToPath(new URL(`../../../../${relativePath}`, import.meta.url)), "utf8");

/**
 * Parse the engine's private table out of the source text:
 * `CREATED: ["INITIATING", ...],` lines between `const ALLOWED_TRANSITIONS` and `function engineError`.
 */
const parseEngineTable = (): Record<string, string[]> => {
  const source = readSource(ENGINE_SOURCE);
  const start = source.indexOf("const ALLOWED_TRANSITIONS");
  const end = source.indexOf("function engineError", start);
  if (start < 0 || end < 0 || end <= start) {
    throw new Error(
      `${ENGINE_SOURCE}: could not locate the ALLOWED_TRANSITIONS table between ` +
        '"const ALLOWED_TRANSITIONS" and "function engineError"',
    );
  }
  const block = source.slice(start, end);
  const table: Record<string, string[]> = {};
  for (const match of block.matchAll(/([A-Z_]+)\s*:\s*\[([^\]]*)\]/g)) {
    const status = match[1]!;
    const targets = [...match[2]!.matchAll(/"([A-Z_]+)"/g)].map((entry) => entry[1]!);
    if (status in table) {
      throw new Error(`${ENGINE_SOURCE}: duplicate ALLOWED_TRANSITIONS entry for ${status}`);
    }
    table[status] = targets;
  }
  if (Object.keys(table).length === 0) {
    throw new Error(`${ENGINE_SOURCE}: the ALLOWED_TRANSITIONS table parsed empty`);
  }
  return table;
};

const assertMirrorMatchesEngine = (): void => {
  const engine = parseEngineTable();
  const mirror: Record<string, readonly string[]> = ATTEMPT_TRANSITIONS;
  const engineKeys = Object.keys(engine);
  const mirrorKeys = Object.keys(mirror);
  if (engineKeys.join("|") !== mirrorKeys.join("|")) {
    throw new Error(
      `${MIRROR_SOURCE} is out of date: engine states [${engineKeys.join(", ")}] but ` +
        `mirror states [${mirrorKeys.join(", ")}]`,
    );
  }
  for (const status of engineKeys) {
    const engineTargets = engine[status]!;
    const mirrorTargets = [...(mirror[status] ?? [])];
    if (engineTargets.join("|") !== mirrorTargets.join("|")) {
      throw new Error(
        `${MIRROR_SOURCE} is out of date for ${status}: ${ENGINE_SOURCE} has ` +
          `[${engineTargets.join(", ")}] but the mirror has [${mirrorTargets.join(", ")}]`,
      );
    }
  }
};

const sortedStatuses = (): string[] => Object.keys(ATTEMPT_TRANSITIONS);

const moduleOf = (
  from: string,
  to: string,
  engineAllowed: boolean,
  governanceAllowed: boolean,
): "idempotent" | "engine" | "governance" | "terminal-refused" | "invalid" => {
  if (from === to) return "idempotent";
  if (engineAllowed) return "engine";
  if (governanceAllowed) return "governance";
  if (TERMINAL_STATUSES.has(from)) return "terminal-refused";
  return "invalid";
};

export const buildFlowTransitions = (): GoldenVector => {
  assertMirrorMatchesEngine();

  const statuses = sortedStatuses();
  if (statuses.length !== 14) {
    throw new Error(`expected 14 attempt statuses, found ${statuses.length}`);
  }

  const states = statuses.map((status) => ({
    name: status,
    initial: INITIAL_STATUSES.has(status),
    inFlight: IN_FLIGHT_STATUSES.has(status),
    terminal: TERMINAL_STATUSES.has(status),
    settled: SETTLED_STATUSES.has(status),
    slotReleasing: SLOT_RELEASING_STATUSES.has(status),
    finalizeGuard: finalizeGuardFor(status),
    targets: [...(ATTEMPT_TRANSITIONS[status] ?? [])],
    governanceTargets: [...(GOVERNANCE_TRANSITIONS[status] ?? [])],
  }));

  const cases: Array<{ id: string; [key: string]: unknown }> = [];
  let position = 0;
  for (const from of statuses) {
    for (const to of statuses) {
      position += 1;
      const engineAllowed = (ATTEMPT_TRANSITIONS[from] ?? []).includes(to);
      const governanceAllowed = (GOVERNANCE_TRANSITIONS[from] ?? []).includes(to);
      const idempotent = from === to;
      const terminal = TERMINAL_STATUSES.has(from);
      const effective = idempotent
        ? "IDEMPOTENT"
        : engineAllowed || governanceAllowed
          ? "ALLOWED"
          : terminal
            ? "ATTEMPT_TERMINAL"
            : "INVALID_ATTEMPT_TRANSITION";
      const errorCode =
        effective === "ATTEMPT_TERMINAL" || effective === "INVALID_ATTEMPT_TRANSITION"
          ? effective
          : null;
      cases.push({
        id: `flow-${String(position).padStart(3, "0")}-${from.toLowerCase()}-to-${to.toLowerCase()}`,
        from,
        to,
        engineAllowed,
        governanceAllowed,
        effective,
        errorCode,
        finalizeGuard: finalizeGuardFor(from),
        module: moduleOf(from, to, engineAllowed, governanceAllowed),
      });
    }
  }

  return {
    name: "flow-transitions.json",
    contract:
      "The attempt state machine of core-back/engine/flow/DynamicRailEngine.ts:295-314 " +
      "(ALLOWED_TRANSITIONS) plus the governance edges of finalizeAmlAttempt in " +
      "core-back/engine/governance/GovernanceExecution.ts:1827-1915 (CREATED -> SUCCEEDED on " +
      "release, CREATED -> FAILED on void), mirrored by " +
      "core-back/prisma/syntheticSeeder/lifecycle.ts:15-34. Every ordered (from, to) pair records " +
      "engineAllowed = ALLOWED_TRANSITIONS[from].includes(to), governanceAllowed, the decision of " +
      "effective_status_transition (current == next -> IDEMPOTENT before the table; an edge -> " +
      "ALLOWED; an otherwise terminal current status -> 409 ATTEMPT_TERMINAL; any other missing " +
      "edge -> 409 INVALID_ATTEMPT_TRANSITION), the error code, the finalizeGuardFor(from) rule " +
      "(SUCCEEDED/PARTIALLY_REFUNDED/REFUNDED/DISPUTED -> IDEMPOTENT; CANCELLED/BLOCKED -> " +
      "REFUSE; otherwise ALLOW) and the state sets of lifecycle.ts.",
    cases,
    extras: {
      engineSource: `${ENGINE_SOURCE}:295-314`,
      mirrorSource: `${MIRROR_SOURCE}:15-34`,
      governanceSource: "core-back/engine/governance/GovernanceExecution.ts:1827-1915",
      statuses,
      states,
      governanceTransitions: Object.fromEntries(
        Object.entries(GOVERNANCE_TRANSITIONS).map(([status, targets]) => [status, [...targets]]),
      ),
    },
    notes: [
      "ALLOWED_TRANSITIONS is not exported by DynamicRailEngine.ts, so the builder imports the " +
        "exported seeder mirror and parses the engine source; generation throws when the two " +
        "disagree (the same invariant as core-back/test/synthetic-seeder-realism.test.ts:286).",
      "finalizeGuardFor is private; its rule is re-stated verbatim in the builder, like " +
        "decimalRoundingModeOf in generate.ts.",
      "The seeder mirror is printed with its own key order in extras.governanceTransitions; cases " +
        "are sorted by id by the shared vector writer.",
    ],
  };
};
