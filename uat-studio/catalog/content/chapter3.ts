import type { StepContent } from "../types.ts";

export const CHAPTER3_CONTENT = {
  "act02-s02": {
    shape: "Form Walkthrough",
    estimatedMinutes: 25,
    termIds: ["email-sms-channel", "live-mirror"],
    optionalDataLab: [],
    behindTheScenes: [
      "A channel decides how to deliver a message. A template supplies the words. Saving a version retires the previous wording for that code, channel and language.",
    ],
    checks: [{
      id: "v3-communication", kind: "system", verifierId: "v3-communication",
      label: "Check all three Sandbox channels and an email language pair",
      description: "Read configuration flags and active templates without sending messages.",
      expected: "Email, SMS and Google sign-in are enabled and configured. One email code has active English and Arabic bodies.",
    }],
    confirmations: [
      { id: "mail", label: "I matched a new test email to the capture mailbox." },
      { id: "sms", label: "I matched a new SMS to the simulated receiver." },
      { id: "google", label: "I compared the return address with the registered test client." },
      { id: "languages", label: "I previewed both languages, checked version history and restored the approved wording." },
    ],
    failureHints: [
      { symptom: "The send button is unavailable.", fix: "Check the card's missing fields and the recipient format. Never substitute a real customer's address." },
      { symptom: "The editor reports unknown placeholders.", fix: "Use Insert variable for the selected code. Reload the active version if another operator saved a change." },
    ],
    engineeringReference: {
      title: "How the platform prepares a message",
      lines: [
        "The core-rs comms handlers expose channel status and versioned templates. pg-domain-comms supplies the domain rules for communications.",
        "The verifier reads the Sandbox mirror communication status and up to 200 templates. It records flags and the number of complete email pairs. Actual delivery and the selected code require human evidence.",
      ],
    },
  },
  "act01-s04": {
    shape: "Form Walkthrough",
    estimatedMinutes: 25,
    termIds: ["maker-checker", "approval-request", "role", "authority"],
    optionalDataLab: [],
    behindTheScenes: [
      "The invitation lets the recipient set credentials. Activation is a separate decision. The server checks the identity making the change and refuses self-modification.",
    ],
    checks: [{
      id: "area-a15-users", kind: "system", verifierId: "area-a15-users",
      label: "Check the standard test operator's access baseline",
      description: "Use the existing test operator as a control for the directory. Verify the invitee separately.",
      expected: "uat.operator@pg.dev has the OPERATOR role and eight authorities without unrestricted or confidential compliance grants.",
    }],
    confirmations: [
      { id: "self", label: "I verified a refused self-change and an unchanged access record." },
      { id: "invite", label: "The invitee chose a password while the account was still awaiting activation." },
      { id: "activate", label: "A different checker approved activation and the account became active." },
      { id: "recover", label: "The invitee completed recovery and signed in with the replacement password." },
    ],
    failureHints: [
      { symptom: "Activation is refused.", fix: "Check invitation acceptance and look for an open request on the account before requesting activation again." },
      { symptom: "The directory control fails after the new user signs in.", fix: "Check whether the standard UAT operator exists. Do not change the new user's grants to match the control." },
    ],
    engineeringReference: {
      title: "Where each identity action belongs",
      lines: [
        "The list at admin-front /users — Admin users opens a quick view. Full profile leads to admin-front /users/:id — Admin User.",
        "Visitors use admin-front /accept-invitation — Accept invitation for first access. Recovery starts at admin-front /forgot-password — Forgot password? and ends at admin-front /reset-password — Reset password.",
        "The signed-in controls include admin-front PgConfirmDialog, PgDetailsDialog and Change password FormModal. Changing your own password is separate from managing someone else's access.",
      ],
    },
  },
  "act01-s05": {
    shape: "Form Walkthrough",
    estimatedMinutes: 20,
    termIds: ["authority", "role", "maker-checker"],
    optionalDataLab: [],
    behindTheScenes: [
      "A custom role can be approved with no users. A separate assignment grants its permissions. Other roles and explicit overrides can change the account's effective permissions.",
    ],
    checks: [{
      id: "v3-shop-reader", kind: "system", verifierId: "v3-shop-reader",
      label: "Check the approved UAT Shop Reader assignment",
      description: "Run after the independent decision and before cleanup.",
      expected: "One active custom uat_shop_reader role, merchant:read alone, both decision defaults off, one user and no pending role change.",
    }],
    confirmations: [
      { id: "grant", label: "I compared the exact grant with the request and verified the wildcard restriction." },
      { id: "decisions", label: "I matched separate decisions for creating and assigning the role." },
      { id: "identity", label: "The one assigned user is the expected colleague and I checked their effective access." },
    ],
    failureHints: [
      { symptom: "The desired authority cannot be selected.", fix: "Check the maker's grantable permissions. Ask an authorised maker to review the request." },
      { symptom: "The assignment count is wrong.", fix: "Open Assigned users and check whether execution finished. Stop if someone else is using this test role." },
    ],
    engineeringReference: {
      title: "Role definition and assignment",
      lines: [
        "Use admin-front /roles — Roles to find the role and admin-front /roles/new — Create role to propose it.",
        'The title rule admin-front /roles/:id — role.name || "Edit role" displays the saved name when available. The server checks new grants against the maker’s authorities.',
      ],
    },
  },
  "act12-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["approval-request", "maker-checker", "authority"],
    optionalDataLab: [],
    behindTheScenes: [
      "The server reports which decisions the current user can make. The decision handler checks the actor again. PostgreSQL enforces the two different identities even if an earlier layer fails.",
    ],
    checks: [{
      id: "area-a08-approvals", kind: "system", verifierId: "area-a08-approvals",
      label: "Check the queue before the decision",
      description: "Run while the assignment is pending. Match its identity in the review drawer.",
      expected: "At least one pending request, counts by state and a list of counts by domain.",
    }],
    confirmations: [
      { id: "browser", label: "The maker could neither approve nor reject their own assignment." },
      { id: "server", label: "I verified the isolated same-user refusal and unchanged request." },
      { id: "database", label: "I saw the validated database constraint on maker and checker IDs." },
      { id: "decision", label: "I matched the two identities, decision history and resulting role assignment." },
    ],
    failureHints: [
      { symptom: "The decision buttons are unavailable for the checker.", fix: "Check the signed-in user, request expiry, required authority and visible decision checklist." },
      { symptom: "The queue is empty after approval.", fix: "Inspect the decision history. A later empty queue cannot supply the missing pre-decision evidence." },
    ],
    engineeringReference: {
      title: "Decision evidence",
      lines: [
        "On admin-front /approvals — Approvals, the admin-front AuthorityApprovalDiff component compares proposed authority changes. An ineligible maker can see MAKER_CANNOT_CHECK before any decision.",
        "The admin-front inline dialog Reject selected approvals applies a reason to several requests. Each is validated separately in core-rs.",
        "The decision guard assert_checker_is_not_maker returns HTTP 409 for the same actor. The approval_requests_checker_not_maker_insert constraint independently enforces distinct identities.",
      ],
    },
  },
} satisfies Record<string, StepContent>;
