import type { StepContent } from "../types.ts";

export const CHAPTER5_CONTENT: Record<string, StepContent> = {
  "act05-s01": {
    shape: "Form Walkthrough",
    estimatedMinutes: 20,
    termIds: ["merchant-portal", "six-digit-code", "merchant"],
    optionalDataLab: [],
    behindTheScenes: [
      "The public examples run in the browser. Their amounts never create a payment or a wallet entry.",
      "Email verification, password recovery and sign-in use separate challenges. Google returns a one-use ticket to the finish page.",
    ],
    checks: [{
      id: "v3-registration", verifierId: "v3-registration", kind: "system",
      label: "Check public registration and recovery availability",
      description: "Read the same public settings as the login form. Only your inbox and new session prove delivery and sign-in.",
    }],
    confirmations: [
      { id: "examples", label: "I compared the two fee examples and saw the illustrative journal balance." },
      { id: "guards", label: "Mismatched passwords stopped registration and a missing Google ticket granted no access." },
      { id: "verified", label: "The code for my new address produced the email verification success message." },
      { id: "recovered", label: "I reset the new account's password and signed in with the replacement." },
    ],
    failureHints: [
      { symptom: "The site opens the old shop.", fix: "Use a separate browser profile without its session cookie. Verify the test portal address." },
      { symptom: "The code is refused.", fix: "Match the recipient, purpose and latest delivery. After a resend discard the earlier message. Stop on a lockout." },
      { symptom: "Maintenance appears instead of Register.", fix: "Run the public check again after the operator restores the test email service." },
    ],
    engineeringReference: {
      title: "Public portal and authentication",
      lines: [
        "merchant-front / — Collect on any rail. Reconcile every dinar. The merchant-front landing component HeroDemo runs the checkout example. The merchant-front landing component FeePreview recalculates both parties' amounts.",
        "The merchant-front landing component LedgerTicker adds matching entries on each tick. The merchant-front landing component DeveloperSection displays the request example.",
        "merchant-front /register — Create Account sends the address to merchant-front /verify-email — Verify your email. The public readiness read uses GET /api/v1/merchant/auth/me.",
        "merchant-front /forgot-password — Forgot password? starts recovery. The challenge is consumed on merchant-front /reset-password — Reset password.",
        "merchant-front /auth/google/finish — Signing in with Google requires a ticket. The unrelated merchant-front catch-all NotFound — The page you are looking for does not exist handles unknown URLs.",
      ],
    },
  },
  "act05-s02": {
    shape: "Form Walkthrough",
    estimatedMinutes: 30,
    termIds: ["kyb", "merchant", "expiry"],
    optionalDataLab: [],
    behindTheScenes: [
      "The wizard saves the shop profile, owners, files and payout details separately. A green step indicator can reflect local entries.",
      "Submission starts the review clock. A scan can still be pending. Final acceptance and activation are separate Admin decisions.",
    ],
    checks: [{
      id: "v3-join-submitted", verifierId: "v3-join-submitted", kind: "system",
      label: "Find the submitted shop and its required uploads",
      description: "Use the full ID from the Admin request URL before approval. The check reads this server's required document types.",
    }],
    confirmations: [
      { id: "saved-profile", label: "The shop and owner survived a reload with the expected ownership total." },
      { id: "files", label: "Every required type has its own file on the same request." },
      { id: "payout-mask", label: "The saved bank form cleared the full identifiers and showed a masked IBAN hint." },
      { id: "submitted", label: "I matched the submitted shop and request in both portals before review." },
    ],
    failureHints: [
      { symptom: "Continue is disabled on Beneficial Owners.", fix: "Check the total reaches 25% and save the actual ownership from the test packet. The server may apply a different threshold at review." },
      { symptom: "An upload appears only in the wizard.", fix: "Reload the request in Admin. Check the scan and upload response for the matching type before sending a file again." },
      { symptom: "The saved IBAN looks incomplete.", fix: "This is the read-only mask. To correct bank details re-enter the entire test IBAN. Never submit the masked hint." },
      { symptom: "The request is already approved.", fix: "Use a new applicant to prove submission. Do not reset the approved merchant." },
    ],
    engineeringReference: {
      title: "Wizard persistence",
      lines: [
        "merchant-front /portal/onboarding — Merchant Onboarding saves the profile and bank details with PUT, owners and documents with POST. See merchant/onboarding_writes.rs and admin_operations/onboarding.rs in core-rs.",
        "dl-pg-reset-onboarding deletes Sandbox rows. It cannot reset the applicant used here and is intentionally absent from the shortcuts.",
      ],
    },
  },
  "act05-s03": {
    shape: "Form Walkthrough",
    estimatedMinutes: 35,
    termIds: ["maker-checker", "approval-request", "screening", "kyb"],
    optionalDataLab: [],
    behindTheScenes: [
      "The policy and risk factors decide whether approval requires a checker. A submitted proposal alone leaves the merchant awaiting a decision.",
      "The approval links the maker and checker to this request. A preparer of an assisted file cannot act as the independent checker.",
    ],
    checks: [{
      id: "v3-join-approved", verifierId: "v3-join-approved", kind: "system",
      label: "Match the executed approval to the activated shop",
      description: "Use the join request ID from before the decision. Studio compares the two staff IDs privately.",
    }],
    confirmations: [
      { id: "assisted", label: "I compared the assisted draft options and kept the original submission separate." },
      { id: "readiness", label: "The saved checklist and accepted evidence matched the shop before the proposal." },
      { id: "pending", label: "The request reached PENDING_CHECKER and the maker could not execute it." },
      { id: "activated", label: "An independent checker executed that proposal and I saw the shop become active." },
    ],
    failureHints: [
      { symptom: "Approve stays disabled.", fix: "Read Approval blockers. Compare missing or expired documents, owner information, payout evidence and the saved checklist. Do not override a restricted decision." },
      { symptom: "The maker sees a completed decision immediately.", fix: "Stop. Record the direct decision and check policy with the operator. Do not submit a second decision." },
      { symptom: "The checker cannot execute.", fix: "Confirm the pending approval ID and authority in a separate session. The checker must be independent of both maker and assisted preparer." },
    ],
    engineeringReference: {
      title: "Decision and deadline",
      lines: [
        "admin-front /join-requests — Join Requests distinguishes the review queue from admin-front /join-requests/new — New admin-assisted join request.",
        'The heading fallback is admin-front /join-requests/:id — merchant.tradeName || "Join request". The read endpoint returns joinRequest.approvalRequest with maker and checker IDs.',
        "JoinRequestExpiryWorker handles overdue requests. Join-request and KYB expiry records are Live-only without Sandbox seed. Compare SLA due and any pause before reporting an overdue item.",
      ],
    },
  },
  "act05-s04": {
    shape: "Investigation",
    estimatedMinutes: 25,
    termIds: ["kyb", "expiry", "audit-log", "service-worker"],
    optionalDataLab: [],
    behindTheScenes: [
      "The upload can retain a rejected row for audit even when the browser sees an error. Replacing evidence creates a separate record.",
      "Expiry is computed from the date at read time. A worker records the later status change. One expired file does not establish that the shop was suspended.",
    ],
    checks: [{
      id: "v3-kyb-accepted", verifierId: "v3-kyb-accepted", kind: "system",
      label: "Match the dated bank letter to the request",
      description: "Check only the accepted letter. The refusal and expiry event are separate observations by the tester.",
    }],
    confirmations: [
      { id: "matched-letter", label: "I matched the request, holder, date and file in the authorised preview." },
      { id: "review", label: "I checked the clean verdict and reviewer decision independently." },
      { id: "refusal", label: "The separate test upload returned 422 and the infected row could not be previewed." },
      { id: "expiry-event", label: "I saw both the expired date and the later expiry decision on the separate fixture." },
    ],
    failureHints: [
      { symptom: "Preview is unavailable.", fix: "Check scan status and content availability. A legacy row can lack stored bytes. Keep pending or infected files closed." },
      { symptom: "The test upload failed without a scan verdict.", fix: "Check the supported format and size with the operator. A file validation error cannot prove quarantine." },
      { symptom: "A current file fails the date check.", fix: "Confirm the selected ID belongs to the dated bank letter. No expiry cannot prove this scenario." },
    ],
    engineeringReference: {
      title: "Review and worker evidence",
      lines: [
        "admin-front /kyb — KYB Review uses admin-front KybReviewDialog for decisions and admin-front KybActionDialog for replacement and re-verification.",
        "The title on admin-front /kyb/:id — DOCUMENT_TYPE_HELP[type].label · merchantName combines type and merchant. Compare GET /kyb-documents/:id with the original join request.",
        "EICAR upload is rejected synchronously with 422 in merchant/onboarding_writes.rs. KybScanWorker processes pending files. KYB_INFECTED and KYB_SCAN_FAILED distinguish a verdict from a scan error.",
        "KybExpiryWorker records KYB_DOCUMENT_EXPIRED. CREDENTIAL_EXPIRING, CREDENTIAL_EXPIRED and CREDENTIAL_FAILING concern gateway credentials and cannot establish document expiry.",
      ],
    },
  },
  "act06-s01": {
    shape: "Dashboard Audit",
    estimatedMinutes: 25,
    termIds: ["merchant-wallet", "merchant-application", "credential-set", "authority"],
    optionalDataLab: [],
    behindTheScenes: [
      "An application's assigned wallet receives settlements. Expected volume is a profile field and never updates the wallet balance.",
      "The team editor sends appScopeIds separately from authorities. Selecting payments.* requests payment:read. An empty scope list means all applications.",
    ],
    checks: [{
      id: "v3-merchant-workspace", verifierId: "v3-merchant-workspace", kind: "system",
      label: "Verify the shop owns the active settlement wallet",
      description: "Use full IDs from Admin. The scoped session and staff cleanup must be tested separately in the Merchant Portal.",
    }],
    confirmations: [
      { id: "wallet", label: "I matched the active application's wallet and distinguished its balance from monthly sales." },
      { id: "no-secret", label: "The credential screen disclosed no stored secret." },
      { id: "staff-scope", label: "The new member had one named application and could not view the all-applications dashboard." },
      { id: "staff-cleanup", label: "I signed out the disposable staff user and verified suspension after reloading." },
    ],
    failureHints: [
      { symptom: "The owner sees a restricted dashboard.", fix: "Check the owner's application scopes. Use the merchant administrator account designated for this test." },
      { symptom: "Scopes shows All applications for the invite.", fix: "Suspend the new member immediately. Verify the chosen application and record the failure before another sign-in." },
      { symptom: "I cannot find a full wallet reference.", fix: "Ask Admin to open the application's settlement wallet and copy Wallet ID from its detail page." },
    ],
    engineeringReference: {
      title: "Merchant routes and scopes",
      lines: [
        "merchant-front /portal/wallets/:id and merchant-front /portal/applications/:id",
        "merchant-front /portal routes the owner to merchant-front /portal/dashboard — Dashboard. Compare merchant-front /portal/wallets — Wallets with merchant-front /portal/applications — Applications.",
        "The merchant-front inline dialog Create Wallet needs an application. Application creation is absent from the ordinary Applications page.",
        "merchant-front /portal/credentials — Merchant Credentials shows write-only posture. merchant-front /portal/team — Team & Roles maps the selected groups to authorities in team/index.tsx.",
        "The shared merchant-front PgConfirmDialog and DetailsFieldsDialog are shell controls. The invitation has its own submit action and saves immediately.",
      ],
    },
  },
  "act06-s04": {
    shape: "Money Trace",
    estimatedMinutes: 20,
    termIds: ["merchant-application", "merchant-wallet", "kyb", "settlement"],
    optionalDataLab: [],
    behindTheScenes: [
      "The application and wallet have independent ownership records. A shared currency or a similar display name cannot establish the assignment.",
      "Sensitive policy changes need independent review. An access restriction can take effect as soon as the operator submits it.",
    ],
    checks: [{
      id: "v3-app-wallet", verifierId: "v3-app-wallet", kind: "system",
      label: "Verify both ends of this settlement assignment",
      description: "Read the selected application and its wallet independently. Match the exact three IDs from the table.",
    }],
    confirmations: [
      { id: "transaction", label: "I inspected a payment from this shop and matched the application." },
      { id: "assignment", label: "The application pointed to the same wallet in both portals and appeared on that wallet." },
      { id: "balance", label: "I reconciled the checkpoint and later postings with the live balance." },
      { id: "cancelled", label: "I inspected and dismissed the change controls. The shop and assignment stayed active." },
    ],
    failureHints: [
      { symptom: "Another wallet also has the same currency.", fix: "Open the wallet from the application. Compare the complete Wallet ID and merchant, never the currency alone." },
      { symptom: "An ID check fails after a proposal.", fix: "Check the current assignment and pending approvals. An unexecuted proposal does not change the active wallet." },
      { symptom: "A change dialog is absent.", fix: "Review the merchant state and the operator's authority. Leave that observation open until an authorised reviewer can check it." },
    ],
    engineeringReference: {
      title: "Commerce detail readers",
      lines: [
        "admin-front /sandbox/mirror/applications/:id and admin-front /applications/:id",
        'admin-front /merchants — Merchants opens the detail with heading admin-front /merchants/:id — displayName || tradeName || "Merchant". The header uses admin-front MerchantEditDialog and admin-front MerchantActionDialog.',
        "References open the payment attempt page. The compliance request uses admin-front RevalidationModal.",
        'admin-front /wallets — Wallets links to admin-front /wallets/:id — merchantName(wallet) / "Wallet". Compare the wallet ID with assignedWalletId.',
        "admin-front /applications — Applications opens the application page for inspection. admin-front ApplicationPolicyModal and admin-front ReasonModal govern proposed changes and restrictions.",
      ],
    },
  },
};
