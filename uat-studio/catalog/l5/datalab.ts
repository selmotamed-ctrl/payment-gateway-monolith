import type { DataLabActionMeta } from "./types.ts";

// Transcribed verbatim from screens/08-data-lab.md.
export const DATA_LAB_ACTIONS: DataLabActionMeta[] = [
  {
    "id": "prepare-case-a",
    "title": "Prepare timeout-on-confirm Sandbox payment",
    "plane": "Sandbox",
    "mutates": true,
    "risk": "Moderate",
    "confirmPhrase": "PREPARE CASE A",
    "description": "Resets the fixed Sandbox lab merchant workspace, seeds a fresh 125.0000 LYD payment link, applies timeout_on_confirm to Edfali on the Sandbox plane, and returns the fresh sbx_ link key and rail. It never starts or confirms the payment.",
    "replaces": [
      "Case A preparation A1, A2 and A3"
    ]
  },
  {
    "id": "reset-case-a",
    "title": "Reset Case A preparation",
    "plane": "Sandbox",
    "mutates": true,
    "risk": "Moderate",
    "confirmPhrase": "RESET CASE A",
    "description": "Resets the fixed Sandbox lab merchant workspace (deletes its sandbox wallets, applications, links, payments and test accounts; retains Sandbox journal/GL history) and restores the Edfali scenario to Healthy baseline. It does not seed a new workspace.",
    "replaces": [
      "Resetting the lab Sandbox workspace and Edfali to Healthy baseline"
    ]
  },
  {
    "id": "find-case-b",
    "title": "Find one confidential AML case",
    "plane": "Live (read-only)",
    "mutates": false,
    "risk": "Read-only",
    "confirmPhrase": null,
    "description": "Finds one seeded confidential open AML case and checks the owning merchant and non-AML OPERATOR accounts exist. Read-only; it changes nothing and shows only non-confidential identifiers.",
    "replaces": [
      "Case B case/account lookup"
    ]
  }
];

export const DATA_LAB_COPY = {
  "banner": "Preparation only — Data Lab never performs the behaviour under test.",
  "secondary": "All actions run on this test server only. Secrets stay on the server; values shown here are redacted.",
  "h1": "Data Lab — preparation only",
  "intro": "Data Lab replaces the preparation steps of a case, nothing else. You still perform every behaviour step by hand in the real portals.",
  "readinessHeading": "Readiness",
  "readinessRows": [
    {
      "label": "Data Lab credentials and Sandbox plane",
      "checkId": "datalab-credentials"
    },
    {
      "label": "Case A preparation is ready",
      "checkId": "datalab-case-a-ready"
    },
    {
      "label": "Case B lookup and accounts are ready",
      "checkId": "datalab-case-b-ready"
    }
  ],
  "actionListHeading": "Actions",
  "openAction": "Open action",
  "mutatesLabel": "Mutates preparation data",
  "readOnlyLabel": "Read-only",
  "logsHeading": "Recent Data Lab actions",
  "logColumns": [
    "Time (UTC)",
    "Action",
    "Result",
    "Duration"
  ],
  "logsEmpty": "No Data Lab actions have run yet on this UAT server.",
  "removedFoldTitle": "Why the old Data Lab was replaced",
  "removedFoldBody": "The old Data Lab had 27 actions and none worked from the deployed server with catalog defaults. CLI/cargo recipes could not run because the deployed bundle has no repository or compiler; browser-pasted JWT/DB-URL/token fields were unsafe and were removed; dry-run always reported success; several Sandbox bodies/URLs were wrong (days vs count, wrong reset path, boolean confirm); Fake Rails presets used non-existent names and rails; PostgreSQL resets used invalid enum values and hit foreign keys; and the action log stored a one-time pg_test_ token. All 27 were removed. The three actions here call the real product APIs with server-side credentials and honest preflight.",
  "safety": [
    "Targets are fixed on the server: the Sandbox lab merchant and its workspace for Case A; read-only product APIs for Case B. No action accepts a URL, token, SQL or merchant id from the browser.",
    "Every mutating action requires its exact typed confirmation phrase and runs only after all preflight checks pass.",
    "Stored output and logs are redacted before display and before writing to SQLite."
  ],
  "prepare": {
    "badge": [
      "Sandbox",
      "Moderate",
      "Preparation only"
    ],
    "purpose": "Resets the fixed Sandbox lab merchant workspace, seeds a fresh 125.0000 LYD payment link, applies timeout_on_confirm to Edfali on the Sandbox plane, and returns the fresh sbx_ link key and rail. It never starts or confirms the payment.",
    "replacesHeading": "What this action replaces (by-hand steps):",
    "replacesSteps": [
      "Checklist-gated Sandbox reset and demo seed for the lab merchant (same API calls as Admin Reset sandbox + Seed demo workspace).",
      "Applying Timeout on confirm to Edfali in the Fake Rails portal (same API call as the per-rail preset).",
      "Reporting the fresh link key and rail so You are ready when can prove both facts."
    ],
    "step1Heading": "Step 1 — Preflight",
    "preflightButton": "Preflight",
    "preflightHeading": "Preflight result",
    "criteria": [
      {
        "code": "CREDENTIALS_PRESENT",
        "label": "Data Lab service credential is present on this server"
      },
      {
        "code": "ADMIN_LOGIN",
        "label": "Data Lab admin session signs in at the Admin edge"
      },
      {
        "code": "SANDBOX_PLANE",
        "label": "Sandbox core reports plane SANDBOX"
      },
      {
        "code": "FAKE_RAILS_REACHABLE",
        "label": "Sandbox Fake Rails control answers through the core"
      },
      {
        "code": "API_CONTRACT",
        "label": "Reset, seed and preset endpoints are reachable (read-only probe)"
      }
    ],
    "notRunYet": "Not run yet",
    "passedLine": "Preflight passed — ready to run.",
    "failedLine": "Preflight failed — Run is disabled until the failed check is fixed.",
    "step2Heading": "Step 2 — Run",
    "confirmLabel": "Confirmation phrase",
    "confirmHint": "Type PREPARE CASE A to enable Run.",
    "runButton": "Run",
    "runningLine": "Preparing the Sandbox workspace and Edfali scenario…",
    "successHeading": "Preparation complete",
    "didForYouHeading": "Data Lab just did these for you:",
    "failedHeading": "Preparation failed",
    "nothingReadyLine": "Nothing was marked ready. Read the failed step and fix it before trying again.",
    "retryPreflight": "Retry preflight",
    "openCaseA": "Open Case A preparation",
    "checkStatus": "Check status",
    "linkKeyPrefix": "Link key: ",
    "checkoutUrlPrefix": "Checkout URL: ",
    "amountPrefix": "Amount: ",
    "railPrefix": "Rail: ",
    "planePrefix": "Plane: ",
    "scenarioPrefix": "Scenario: ",
    "merchantIdPrefix": "Sandbox merchant id: ",
    "workspacePrefix": "Workspace: "
  },
  "reset": {
    "badge": [
      "Sandbox",
      "Moderate"
    ],
    "purpose": "Resets the fixed Sandbox lab merchant workspace (deletes its sandbox wallets, applications, links, payments and test accounts; retains Sandbox journal/GL history) and restores the Edfali scenario to Healthy baseline. It does not seed a new workspace.",
    "preflightHeading": "Preflight result",
    "criteria": [
      {
        "code": "CREDENTIALS_PRESENT",
        "label": "Data Lab service credential is present on this server"
      },
      {
        "code": "ADMIN_LOGIN",
        "label": "Data Lab admin session signs in at the Admin edge"
      },
      {
        "code": "SANDBOX_PLANE",
        "label": "Sandbox core reports plane SANDBOX"
      },
      {
        "code": "FAKE_RAILS_REACHABLE",
        "label": "Sandbox Fake Rails control answers through the core"
      },
      {
        "code": "API_CONTRACT",
        "label": "Reset, seed and preset endpoints are reachable (read-only probe)"
      }
    ],
    "confirmLabel": "Confirmation phrase",
    "confirmHint": "Type RESET CASE A to enable Run.",
    "runButton": "Run",
    "runningLine": "Checking the real server state…",
    "successHeading": "Reset complete",
    "failedHeading": "Reset failed",
    "didForYouHeading": "Data Lab just did these for you:",
    "retryPreflight": "Retry preflight"
  },
  "find": {
    "badge": [
      "Live (read-only)",
      "Read-only"
    ],
    "purpose": "Finds one seeded confidential open AML case and checks the owning merchant and non-AML OPERATOR accounts exist. Read-only; it changes nothing and shows only non-confidential identifiers.",
    "preflightHeading": "Preflight result",
    "criteria": [
      {
        "code": "CREDENTIALS_PRESENT",
        "label": "Data Lab verifier credential is present on this server"
      },
      {
        "code": "AML_READ",
        "label": "Verifier session can read the AML case queue"
      },
      {
        "code": "OPERATOR_ACCOUNT",
        "label": "uat.operator@pg.dev exists with role OPERATOR and no AML authority"
      },
      {
        "code": "MERCHANT_ACCOUNT",
        "label": "The owning merchant fixture account exists for the case's merchant"
      }
    ],
    "runButton": "Run",
    "runningLine": "Checking the real server state…",
    "successHeading": "Confidential case found (non-confidential identifiers only)",
    "failedHeading": "No confidential AML case found",
    "noCaseLine": "The seed has no confidential open case. Report this to the operator; Data Lab does not create one.",
    "didForYouHeading": "Data Lab just did these for you:",
    "redactionNote": "The result never includes trigger_reason, reviewer_notes, evidence rows, amount, subject name or case narrative. Those stay in the confidential review screens.",
    "retryPreflight": "Retry preflight"
  }
};
