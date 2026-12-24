// Combined verifier spec lookup for v3.2 (legacy L5 40 + v3 authored-step checks).
import { VERIFIER_SPECS } from "./l5/verifiers.ts";
import { V3_VERIFIER_SPECS } from "./verifiers-v3.ts";
import type { VerifierSpec } from "./l5/types.ts";

export const ALL_VERIFIER_SPECS: Record<string, VerifierSpec> = {
  ...VERIFIER_SPECS,
  ...V3_VERIFIER_SPECS,
};

export function getVerifierSpec(checkId: string): VerifierSpec | null {
  return ALL_VERIFIER_SPECS[checkId] ?? null;
}
