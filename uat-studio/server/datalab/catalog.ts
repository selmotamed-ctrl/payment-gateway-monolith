import type { DataLabActionMeta } from "../../catalog/l5/types.ts";

export const DATA_LAB_ACTIONS: DataLabActionMeta[] = [
  {
    id: "prepare-case-a",
    title: "Prepare timeout-on-confirm Sandbox payment",
    plane: "Sandbox",
    mutates: true,
    risk: "Moderate",
    confirmPhrase: "PREPARE CASE A",
    description:
      "Resets the fixed Sandbox lab merchant workspace, seeds a fresh 125.0000 LYD payment link, applies timeout_on_confirm to Edfali on the Sandbox plane, and returns the fresh sbx_ link key and rail. It never starts or confirms the payment.",
    replaces: ["Case A preparation A1, A2 and A3"],
  },
  {
    id: "reset-case-a",
    title: "Reset Case A preparation",
    plane: "Sandbox",
    mutates: true,
    risk: "Moderate",
    confirmPhrase: "RESET CASE A",
    description:
      "Resets the fixed Sandbox lab merchant workspace (deletes its sandbox wallets, applications, links, payments and test accounts; retains Sandbox journal/GL history) and restores the Edfali scenario to Healthy baseline. It does not seed a new workspace.",
    replaces: ["Resetting the lab Sandbox workspace and Edfali to Healthy baseline"],
  },
  {
    id: "find-case-b",
    title: "Find one confidential AML case",
    plane: "Live (read-only)",
    mutates: false,
    risk: "Read-only",
    confirmPhrase: null,
    description:
      "Finds one seeded confidential open AML case and checks the owning merchant and non-AML OPERATOR accounts exist. Read-only; it changes nothing and shows only non-confidential identifiers.",
    replaces: ["Case B case/account lookup"],
  },
];

export function getAction(id: string): DataLabActionMeta | null {
  return DATA_LAB_ACTIONS.find((action) => action.id === id) ?? null;
}
