import type { StepContent } from "../types.ts";

const chain = {
  id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
  label: "Trace the active Edfali connection in Sandbox",
  description: "Read the gateway, active version and route without making a payment.",
  expected: "One enabled Sandbox environment with API key authentication, five populated flows, an LYD OTP rail, verified credentials and an active route linking those records.",
} as const;

export const CHAPTER4_CONTENT = {
  "act07-s01": {
    shape: "Investigation",
    estimatedMinutes: 12,
    termIds: ["credential-set", "refund"],
    optionalDataLab: [],
    behindTheScenes: [
      "The active version supplies the instructions. The rail describes what the payer sees. The route connects that choice to the gateway. Each flow contains the ordered steps for one operation.",
    ],
    checks: [chain],
    confirmations: [
      { id: "active", label: "I identified the active version and checked its environment, host and authentication method." },
      { id: "flows", label: "I compared the operations and step counts with the bank manual." },
      { id: "link", label: "I followed the Edfali rail through its route to the verified Sandbox entry." },
    ],
    failureHints: [
      { symptom: "The wizard says there is no draft.", fix: "Use Versions → Inspect on the active row. The wizard only edits drafts." },
      { symptom: "The route name matches but the check fails.", fix: "Compare the active version, environment and rail identifiers. A similarly named draft can refer to different records." },
    ],
    engineeringReference: {
      title: "How the check follows identifiers",
      lines: [
        "The Sandbox gateway's activeVersionId selects the version. Its gatewayId points back to the same gateway.",
        "INITIATE, SUBMIT, VERIFY, REFUND and VOID must each have steps for the selected railId. The route must match both railId and gatewayId.",
      ],
    },
  },
  "act04-s01": {
    shape: "Dashboard Audit",
    estimatedMinutes: 12,
    termIds: ["transcript"],
    optionalDataLab: [],
    behindTheScenes: [
      "The gateway has a lifecycle. Each version has its own approval history. Health measurements can block traffic even while the gateway is running.",
    ],
    checks: [chain],
    confirmations: [
      { id: "history", label: "I distinguished active instructions, pending changes and operational health." },
      { id: "telemetry", label: "I compared route samples and the interruption history, including empty data." },
      { id: "kit", label: "I inspected the general and OTP_PULL kits and returned to the Sandbox mirror." },
    ],
    failureHints: [
      { symptom: "The kit does not open from the mirror.", fix: "Use Exit sandbox first. The ordinary test Admin site has the kit page. Leave import actions alone." },
      { symptom: "The gateway is live but the payment option is missing.", fix: "Check the gateway breaker, route state, amount limits and rail availability separately." },
    ],
    engineeringReference: {
      title: "Catalog and kit entry points",
      lines: [
        "The ordinary admin-front /gateways — Gateways page opens the admin-front GatewayHealthDrawer from Health & telemetry. The mirrored list uses the same controls with Sandbox data.",
        'The heading rule admin-front /gateways/:id — gateway name / "Gateway" uses the selected name when available.',
        "The kit comes from admin-front /gateways/ai-import — Smart AI Integration. The pg-spec-importer transcript describes the selected interaction type.",
      ],
    },
  },
  "act04-s02": {
    shape: "Investigation",
    estimatedMinutes: 25,
    termIds: ["simulator", "go-live-gates", "offline-mock"],
    optionalDataLab: [],
    behindTheScenes: [
      "The simulator uses a built-in bank. The suite records its own evidence for the chosen version. A saved key needs a separate credential check.",
    ],
    checks: [{ ...chain, label: "Check the active connection independently of the draft suite" }],
    confirmations: [
      { id: "draft", label: "I checked all eight draft sections against the intended Sandbox connection." },
      { id: "offline", label: "I inspected the dry run and all fifteen simulated outcomes." },
      { id: "gates", label: "I reviewed all twelve decisions and recorded unresolved reasons without submitting the draft." },
    ],
    failureHints: [
      { symptom: "The suite has no results.", fix: "Confirm a draft version was loaded and the test suite checklist is complete. Record a failed request separately from failed scenarios." },
      { symptom: "The suite passes but a gate is pending.", fix: "Read the gate reason. The suite cannot supply a second person, a rollback choice or a traffic plan." },
    ],
    engineeringReference: {
      title: "Where the wizard stores its evidence",
      lines: [
        "The admin-front /gateways/wizard/:id — Gateway Wizard selects the newest draft for a gateway. The admin-front Gateway Wizard StepBar navigates its sections.",
        "The admin-front Gateway Wizard StepIdentity identifies the connector. The admin-front Gateway Wizard StepEnvironments scopes its host and authentication.",
        "The admin-front Gateway Wizard StepCustomerCatalog defines payer inputs. The admin-front Gateway Wizard StepCryptoProfile defines signing. The admin-front Gateway Wizard StepFlowBuilder orders the calls.",
        "The admin-front Gateway Wizard StepClientAction defines interactions, confirmation and polling. The admin-front Gateway Wizard StepStatusRules maps responses, errors and costs.",
        "The admin-front Gateway Wizard WizardSection groups related inputs. The admin-front Gateway Wizard StepSimulator presents gateway-versions/:vid/run-suite offline mock behavior. Admin edge converts SANDBOX_15 into the full scenario selection.",
      ],
    },
  },
  "act04-s03": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["pgos2"],
    optionalDataLab: [],
    behindTheScenes: [
      "The credential store protects provider access. The rail catalog drives the customer form. A logo is a reference to a managed asset.",
    ],
    checks: [{ ...chain, label: "Confirm Edfali has a verified Sandbox credential and matching rail" }],
    confirmations: [
      { id: "masked", label: "I saw key names and types without secret values." },
      { id: "fields", label: "I checked customer input requirements against checkout." },
      { id: "labels", label: "I checked both labels, amount limits and the selected logo." },
    ],
    failureHints: [
      { symptom: "The credential list shows the wrong environment.", fix: "Close the drawer. Re-enter Sandbox Credential Sets and confirm the banner before searching again." },
      { symptom: "A field is missing at checkout.", fix: "Compare the rail code, field order and phase. A confirmation field can appear only after initiation." },
    ],
    engineeringReference: {
      title: "What each editor owns",
      lines: [
        "The mirror of admin-front /credential-sets — Credential Sets uses write-only secret entries protected by the key management service.",
        "The mirror of admin-front /rails — Rails stores logoAssetId for the pgos2 asset. Customer Catalog manages the dynamic fields separately.",
      ],
    },
  },
  "act04-s04": {
    shape: "Dashboard Audit",
    estimatedMinutes: 15,
    termIds: ["route", "gateway", "execution-plane"],
    optionalDataLab: [],
    behindTheScenes: [
      "A route can stay active in the catalog while its breaker prevents traffic. Probes continue to measure recovery during an override.",
    ],
    checks: [{
      id: "v3-sandbox-routes", kind: "system", verifierId: "v3-sandbox-routes",
      label: "Match the twenty seeded checkout routes",
      description: "Compare checkout rail codes, gateway codes, provider classification, activation, credential status and health reporting.",
      expected: "Each expected pair has one matching active Sandbox emulator route with verified credentials and a reported health state.",
    }],
    confirmations: [
      { id: "pairs", label: "I compared all checkout pairs and identified the simulator aliases." },
      { id: "health", label: "I explained the effective state using the measured state, evidence and override expiry." },
      { id: "intervention", label: "I identified which change needs a checker and left shared route health unchanged." },
    ],
    failureHints: [
      { symptom: "The provider count matches but the route check fails.", fix: "Compare each reported gateway with the checkout rail column. Simulator rail codes can differ." },
      { symptom: "Effective and computed states disagree.", fix: "Look for an override, its expiry and the parent gateway breaker before requesting any intervention." },
    ],
    engineeringReference: {
      title: "Routing policy and evidence",
      lines: [
        "The mirror of admin-front /routes — Routes opens the admin-front RouteHealthDrawer. GatewayHealthWorker records probe evidence. The pg-provider-policy rules govern the allowed provider class.",
        "ROUTE_HEALTH identifies health activity. Distinguish a ROUTE_OVERRIDE from its ROUTE_OVERRIDE_REVIEW. Investigate a ROUTE_OVERRIDE_CONFLICT by refreshing the current decision before considering another change.",
      ],
    },
  },
  "act07-s03": {
    shape: "Form Walkthrough",
    estimatedMinutes: 60,
    termIds: ["inquiry", "retry-policy"],
    optionalDataLab: [],
    behindTheScenes: [
      "The wizard saves individual sections. Saving a new customer rail can also create a route. Reload after an error before repeating a create action.",
    ],
    checks: [{
      id: "v3-connector-draft", kind: "system", verifierId: "v3-connector-draft",
      label: "Read the saved UAT Edfali draft",
      description: "Check the first version before cloning it.",
      expected: "Sandbox v1 has an enabled environment, API key method, UAT Mobile rail and route, both inputs and five payment flows.",
    }],
    confirmations: [
      { id: "identity", label: "I verified the new gateway and rail codes and the simulator host." },
      { id: "contract", label: "I reviewed every request, response, status and error mapping against the manual." },
      { id: "limits", label: "I checked the amount example, costs, confirmation and polling settings after saving." },
      { id: "simulation", label: "I inspected the offline results and kept v1 unpublished." },
    ],
    failureHints: [
      { symptom: "A code already exists.", fix: "Compare the existing draft with your exercise. Stop if it belongs to another tester." },
      { symptom: "The flow cannot supply a required field.", fix: "Compare the request with the public provider example. Record the missing binding and leave the draft unpublished." },
    ],
    engineeringReference: {
      title: "What the saved draft proves",
      lines: [
        "The verifier follows uat_edfali to v1 and matches the uat_mobile railId to each payment phase. It checks the saved route reference and the customer_mobile and otp inputs.",
        "The five payment phases are INITIATE, SUBMIT, VERIFY, REFUND and VOID. CREDENTIAL_CHECK tests authentication separately. Only the later sale proves runtime operation.",
      ],
    },
  },
  "act07-s04": {
    shape: "Form Walkthrough",
    estimatedMinutes: 30,
    termIds: ["transcript", "gateway", "live-plane"],
    optionalDataLab: [],
    behindTheScenes: [
      "The portal provides a kit. The person preparing the specification chooses the drafting tool. Selecting a JSON file starts validation before import.",
    ],
    checks: [{
      id: "v3-connector-import", kind: "system", verifierId: "v3-connector-import",
      label: "Find the separate unpublished review draft",
      description: "Read the ordinary test Admin catalog. The drafting history requires your own comparison.",
      expected: "uat_ai_review has a first draft and no active version.",
    }],
    confirmations: [
      { id: "repair", label: "I saw the expected validation error and verified that correcting the input removed it." },
      { id: "import", label: "I matched the imported identity, classification and flow with the reviewed specification." },
      { id: "private", label: "I kept credentials out of the kit, specification and repair text." },
    ],
    failureHints: [
      { symptom: "The file fails immediately.", fix: "Check JSON syntax and remove formatting around the JSON. Verify the kit version before changing required fields." },
      { symptom: "The portal selects New Version.", fix: "Stop and inspect the code collision. Do not attach an exercise to an existing provider." },
    ],
    engineeringReference: {
      title: "Validation and import boundaries",
      lines: [
        "pg-spec-importer validates the specification. The portal calls gateways/spec-verify before gateways/spec-import.",
        "The checker looks for an unpublished uat_ai_review draft. The record alone cannot prove its author or the repair history.",
      ],
    },
  },
  "act07-s05": {
    shape: "Form Walkthrough",
    estimatedMinutes: 20,
    termIds: ["fake-rails-portal", "credential-set", "pgos2"],
    optionalDataLab: [],
    behindTheScenes: [
      "Fake Rails shows a secret once. The gateway keeps the protected copy and can verify the connection without revealing the saved value.",
    ],
    checks: [{
      id: "v3-connector-credential", kind: "system", verifierId: "v3-connector-credential",
      label: "Check UAT Edfali's Sandbox credential status",
      description: "Read the custom connection and check for a verified entry.",
      expected: "The custom v1 has the practice rail and a verified Sandbox credential.",
    }],
    confirmations: [
      { id: "scope", label: "The new key was scoped to the intended simulated provider and merchant." },
      { id: "verify", label: "I verified the new entry and confirmed the drawer hid its value." },
      { id: "logo", label: "I reopened UAT Mobile and checked its logo, labels and field definitions." },
    ],
    failureHints: [
      { symptom: "The entry remains untested.", fix: "Choose Verify for that specific entry. A wizard simulation cannot verify stored credentials." },
      { symptom: "Verification fails.", fix: "Compare scheme, expiry, owner and provider environment. Keep the response body and key private." },
    ],
    engineeringReference: {
      title: "Separate evidence for the key and logo",
      lines: [
        "The verifier reads the credential status on the selected Sandbox version. The tester compares the specific new entry with its verification time.",
        "The logo picker stores an asset identifier on the rail. Reopen the rail to verify the saved selection.",
      ],
    },
  },
  "act07-s06": {
    shape: "Form Walkthrough",
    estimatedMinutes: 30,
    termIds: ["go-live-gates", "maker-checker", "approval-request"],
    optionalDataLab: [],
    behindTheScenes: [
      "The server evaluates persisted evidence and the independent decision. Changing text in a local draft does not change an active version.",
    ],
    checks: [{
      id: "v3-connector-release", kind: "system", verifierId: "v3-connector-release",
      label: "Verify active v2, v1 rollback and all twelve gates",
      description: "Check the current Sandbox version and its server-side gate report.",
      expected: "UAT Edfali v2 is active with verified credentials, v1 as rollback and twelve distinct passed gates.",
    }],
    confirmations: [
      { id: "source", label: "I compared the persisted rollback target with the original version." },
      { id: "checker", label: "I checked both reviewers and the release evidence for v2." },
      { id: "route", label: "I verified that UAT Mobile can route to the active gateway." },
    ],
    failureHints: [
      { symptom: "The rollback identifier is missing after reload.", fix: "Inspect the clone source and saved target. Do not submit until the persisted reference is correct." },
      { symptom: "Approval was recorded but v2 is inactive.", fix: "Review execution status and gate reasons. Keep the sale blocked while the older version serves traffic." },
    ],
    engineeringReference: {
      title: "Version and gate evidence",
      lines: [
        "The gate report is reconstructed from gateway_version_evidence and the recorded checker. Each gate number from 1 through 12 must have a passing result.",
        "The release check compares activeVersionId with v2 and rollbackVersionId with v1 in the same Sandbox gateway.",
      ],
    },
  },
  "act07-s07": {
    shape: "Money Trace",
    estimatedMinutes: 12,
    termIds: ["payment-attempt", "attempt-reference", "otp", "merchant-wallet"],
    optionalDataLab: [],
    behindTheScenes: [
      "The custom checkout choice still uses the simulated Edfali bank. Matching both the selected gateway and rail prevents a seeded payment from standing in for this sale.",
    ],
    checks: [{
      id: "v3-connector-sale", kind: "system", verifierId: "v3-connector-sale",
      label: "Trace my UAT Mobile receipt to the bank and books",
      description: "Enter the new PA- reference from the custom checkout.",
      expected: "One successful 25.000 LYD sale through uat_mobile and uat_edfali, a matching paid Edfali record and a balanced five-line journal.",
    }],
    confirmations: [
      { id: "checkout", label: "I selected UAT Mobile and confirmed the expected label, logo and amount." },
      { id: "version", label: "The attempt used the intended v2 connection." },
      { id: "evidence", label: "I matched the link, attempt, journal and bank record to one payment." },
    ],
    failureHints: [
      { symptom: "Only the original Edfali option appears.", fix: "Check UAT Mobile availability, route limits, breaker and credential status before creating another link." },
      { symptom: "The bank says paid but the check fails.", fix: "Do not pay again. Compare the custom codes, fee schedule, attempt and ledger entry for the same reference." },
    ],
    engineeringReference: {
      title: "Receipt matching",
      lines: [
        "The Sandbox transaction projection supplies gateway.code and rail.code. The verifier requires uat_edfali and uat_mobile on the matching receipt.",
        "The bank uses the original Edfali rail code. The accounting comparison uses the Chapter 1 platform-held fee schedule and decimal amounts.",
      ],
    },
  },
} satisfies Record<string, StepContent>;
