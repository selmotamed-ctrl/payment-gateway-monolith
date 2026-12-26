import type { HomeContent } from "./types.ts";

export interface HomeWallCard { id: string; name: string; redTag: string; description: string; }

// Transcribed verbatim from design/16-uat-redesign/build/screens/01-home.md.
export const HOME_CONTENT: HomeContent = {
  "eyebrow": "THE PART WALL",
  "h1": "Grow the Machine — The Part Wall",
  "lead": "Start with three things: a shop, a payment gateway and a bank. Every part on this wall was added when something hurt. You will name the missing part, then find it in the real running system.",
  "primaryCta": "Start here: Case A — the bank goes quiet",
  "secondaryCtas": [
    "Then Case B — the confidential file",
    "Open A13 — vault & backups"
  ],
  "legend": [
    "Solid plaque: a part that exists and does its job.",
    "Dashed outline with a red tag: a part still missing, tagged with the pain it prevents.",
    "Brass pin: you are here. The wall never rubs anything out.",
    "Nothing is locked. The order is reading order only."
  ],
  "sectionHeadings": [
    "One everyday payment on the bare rail",
    "Who stands where",
    "Six promises the machine keeps",
    "What hangs on the wall — all 18 outlines are open",
    "Where to start on day one",
    "What this test server cannot prove"
  ],
  "everydayPayment": [
    "Omar runs a hardware shop — a merchant. He wants 37.500 LYD for a desk lamp, so in his Merchant portal he creates a payment link for 37.500 LYD. The link has a public link key, and belongs to his application and his wallet.",
    "Nadia, the buyer, opens the link in the Checkout portal. She sees Omar's shop name, 37.500 LYD and the rails he offers — say Edfali, a provider family. On this test server the bank on the other side is played by Fake Rails, our local pretend bank; no real money moves.",
    "Nadia picks Edfali and types her mobile number. The payment gateway's guard pipeline checks the link, the shop, the wallet, screening lists and velocity limits. It creates one payment attempt with a human attempt reference like PA-…, and the attempt waits in AWAITING_CUSTOMER. The bank sends Nadia an OTP; she types it. The attempt moves to VERIFYING while the gateway asks the bank whether the payment settled.",
    "The payment gateway talks to the bank with a flow: one step sends the request (SUBMIT), another waits for the answer under a step timeout. Fake Rails answers PAID.",
    "The gateway books the result: the attempt becomes SUCCEEDED. It writes one journal entry made of journal lines in the double-entry ledger, where every debit has an equal credit. Omar's wallet grows by the amount minus the commission.",
    "Nadia sees Payment Complete. Omar sees the payment in his Merchant portal and the money in his wallet. Staff see the attempt in the Admin portal. The bank's record shows PAID in the Fake Rails portal.",
    "That is the whole machine. Everything else on the wall exists to make one of those steps safe, true or repeatable."
  ],
  "howItWorks": "The shop never stores card or bank secrets; the bank never sees the shop's ledger. The gateway keeps one shared record of each try (so two tries cannot both win), one shared book of money (so every dinar balances), and one shared script for each bank (so changing a bank is configuration, not new code). Without the middle, a shop and a bank can disagree and nobody can prove which is right. Worked number from Case A: a 125.0000 LYD payment with a 1.5000 gateway fee posts 126.5000 on the debit side and 126.5000 on the credit side — equal to the last decimal place.",
  "proof": "Link: payment_links (key, amount, state). Attempt: payment_attempts (UUID id, reference like PA-…, status). Bank calls: gateway_wire_logs, attempt_step_logs. Books: journal_entries + journal_lines (NUMERIC(18,4), append-only). Checkout routes: GET /api/v1/pay/:linkKey, POST /api/v1/pay/:linkKey/initiate, POST /api/v1/pay/:linkKey/logs/:attemptId/confirm. Source: backend-rs/bins/core-rs/src/routes/checkout/{service,initiate_writes,confirm_writes}.rs; guard: backend-rs/crates/pg-guard/src/pipeline.rs:1-45; books: backend-rs/crates/pg-ledger/src/poster.rs:1-18,107-128.",
  "whoStandsWhere": [
    {
      "who": "Buyer",
      "window": "Checkout portal — http://127.0.0.1:8083/ (LAN alias :8086)",
      "sees": "Public, no sign-in. Sees the link, amount, rails, OTP step and status page; never internal secrets."
    },
    {
      "who": "Merchant",
      "window": "Merchant portal — http://127.0.0.1:8085/ (public alias :8082)",
      "sees": "Signs in with Email and Password; email sign-in code only when asked. Sees links, wallets, applications, payments, cash-outs, disputes, reports and developer settings."
    },
    {
      "who": "Provider",
      "window": "On this test server: Fake Rails portal — https://127.0.0.1:8447/",
      "sees": "Tester signs in with Username and Password (accept the internal test certificate). Sees providers, transactions, accounts, scenarios and webhooks."
    },
    {
      "who": "Staff",
      "window": "Admin portal — http://127.0.0.1:8080/",
      "sees": "Signs in with Email or phone and Password. Roles: GATEWAY_ADMIN, SECURITY_ADMIN, FINANCE, COMPLIANCE, MLRO, OPERATOR, SUPPORT — each carries named authorities."
    },
    {
      "who": "The reader",
      "window": "UAT Studio (this wall)",
      "sees": "Opens pages, folds, definitions and read-only checks; Data Lab can prepare test data only. Never signs the tester in."
    },
    {
      "who": "Behind the scenes",
      "window": "core service, admin edge, merchant edge, checkout edge, background workers, object vault, backup daemon, Maildev / mail sink (http://127.0.0.1:1080/)",
      "sees": "The core enforces every rule; the three edges check their own audience first; workers retry and finish work outside requests; Maildev catches test emails in memory."
    }
  ],
  "whoStandsWhereNote": "Two copies of the machine exist: the Live plane (real-product test data) and the Sandbox plane (a separate core and database for safe practice; link keys begin sbx_). Rows never mix. This test server is a testing server: even Live uses emulated providers, and no real money moves.",
  "promises": [
    {
      "heading": "Never charge a buyer twice for the same request.",
      "pain": [
        "charged twice"
      ],
      "parts": "idempotency key, attempt group, single-winner finalize.",
      "links": [
        {
          "label": "Open Signal lamps & turnstile",
          "href": "/areas/A05"
        }
      ]
    },
    {
      "heading": "Never say “paid” when we do not know.",
      "pain": [
        "lied to the buyer",
        "lost money"
      ],
      "parts": "the UNKNOWN lamp and an honest inquiry.",
      "links": [
        {
          "label": "Open Signal lamps & turnstile",
          "href": "/areas/A05"
        }
      ]
    },
    {
      "heading": "Every dinar in the books equals every dinar out.",
      "pain": [
        "the books don't add up"
      ],
      "parts": "Twin books & balance beam.",
      "links": [
        {
          "label": "Open Twin books & balance beam",
          "href": "/areas/A06"
        }
      ]
    },
    {
      "heading": "A secret stays with the people allowed to see it.",
      "pain": [
        "leaked report",
        "tipped off the suspect"
      ],
      "parts": "Red confidential room & one-way mirror.",
      "links": [
        {
          "label": "Open Red confidential room & one-way mirror",
          "href": "/areas/A09"
        }
      ]
    },
    {
      "heading": "A dangerous change needs two different people, and leaves a mark forever.",
      "pain": [
        "one person drained the till",
        "no proof who did it"
      ],
      "parts": "Two-key lock & ink strip.",
      "links": [
        {
          "label": "Open Two-key lock & ink strip",
          "href": "/areas/A08"
        }
      ]
    },
    {
      "heading": "Nothing important is lost, forgotten or left lying at 3 a.m.",
      "pain": [
        "evidence lost",
        "nobody noticed"
      ],
      "parts": "Fireproof vault & time machine; Night watchman's alarm board.",
      "links": [
        {
          "label": "Open Fireproof vault & time machine",
          "href": "/areas/A13"
        },
        {
          "label": "Open Night watchman's alarm board",
          "href": "/areas/A11"
        }
      ]
    }
  ],
  "wallIntro": "This wall is one picture: the bare rail is the ordinary shop → payment gateway → bank path before parts are added; a solid plaque is a part that exists; a dashed outline with a red tag is a missing part and its pain; the brass pin marks your place; the red room is the confidential AML room behind its one-way mirror; and the time machine is the backup and restore machinery under the floor. Each outline below is a link. Opening it fills the outline solid and moves the brass pin. Nothing is locked; a senior engineer can open any outline first.",
  "wallGroups": [
    {
      "heading": "On the rail",
      "areas": [
        "A02",
        "A04",
        "A05",
        "A12",
        "A17"
      ]
    },
    {
      "heading": "Under the floor",
      "areas": [
        "A01",
        "A06",
        "A13",
        "A15",
        "A16"
      ]
    },
    {
      "heading": "The back office",
      "areas": [
        "A03",
        "A07",
        "A08",
        "A09",
        "A10",
        "A11"
      ]
    },
    {
      "heading": "The workbench",
      "areas": [
        "A14",
        "A18"
      ]
    }
  ],
  "startSection": [
    {
      "label": "Start here on day one: Case A — the bank goes quiet",
      "href": "/case-a",
      "body": "One real afternoon on the wall: the bank takes the request and never answers. You name the missing part, find it in the running system, and prove three promises: we say UNKNOWN instead of guessing, an honest question brings the true answer, and repeating the exact same request never charges twice."
    },
    {
      "label": "After Case A: Case B — the confidential file",
      "href": "/case-b",
      "body": "An unrelated next case: a suspicious-payment file must stay hidden from a staff member without AML authority and from the shop it concerns."
    },
    {
      "label": "Jump anywhere:",
      "href": "/areas",
      "body": "Every outline on this wall, every area page, both cases and every step have their own direct link. You can bookmark or paste any link; each page opens by itself and explains the words it uses. Nothing is locked."
    },
    {
      "label": "Not sure where a word belongs?",
      "href": "/help",
      "body": "Open Help"
    }
  ],
  "limits": [
    "Browser printing only: asking the server for a PDF report answers 501 SERVER_PDF_NOT_CONFIGURED (Paged.js prints in your browser).",
    "Regulatory schemas are provisional: filing a draft on a provisional schema is refused until a person confirms the schema.",
    "Excel (XLSX) statement upload is not available; use CSV, MT940 or CAMT.053.",
    "Deploy control-host state backup (including its configured Google Drive mirror) is not exposed by any product API receipt; a two-host restore drill, cross-host disaster recovery and a separate Sandbox-plane backup/drill are NOT VERIFIED on this single host.",
    "Direct mTLS health of the vault and backup daemon from the tester's seat is NOT VERIFIED; use the Admin portal summaries.",
    "SMS and Google sign-in are switched off on this test server."
  ],
  "states": {
    "empty": "The wall could not load. Reload the page.",
    "loading": "Loading the wall…"
  }
};

export const HOME_PROMISES: string[] = [
  "Never charge a buyer twice for the same request.",
  "Never say “paid” when we do not know.",
  "Every dinar in the books equals every dinar out.",
  "A secret stays with the people allowed to see it.",
  "A dangerous change needs two different people, and leaves a mark forever.",
  "Nothing important is lost, forgotten or left lying at 3 a.m."
];

export const HOME_WALL_CARDS: Record<string, HomeWallCard> = {
  "A02": {
    "id": "A02",
    "name": "Switchboard & recipe cards",
    "redTag": "A buyer sees no way to pay — or the gateway talks to a bank in the wrong language.",
    "description": "The catalog of gateways, rails, routes and bank conversation recipes, plus the provider policy guard."
  },
  "A04": {
    "id": "A04",
    "name": "Pay counter",
    "redTag": "The buyer has no counter to pay at.",
    "description": "The public checkout page, payment links, POS terminals and the buyer's pay steps."
  },
  "A05": {
    "id": "A05",
    "name": "Signal lamps & turnstile",
    "redTag": "The bank goes quiet. Did the buyer pay? And a blind retry could charge twice.",
    "description": "The fourteen payment states, honest UNKNOWN, legal moves and recovery."
  },
  "A12": {
    "id": "A12",
    "name": "Rehearsal stage & fault levers",
    "redTag": "Testing against real banks costs real money, and real banks never fail on command.",
    "description": "Fake Rails with 20 pretend banks, fault presets, and the separate Sandbox practice plane."
  },
  "A17": {
    "id": "A17",
    "name": "Four windows",
    "redTag": "Four different audiences on one machine — and no window for each, or four windows that disagree.",
    "description": "The Admin, Merchant, Checkout and Fake Rails portals built from one shared design system."
  },
  "A01": {
    "id": "A01",
    "name": "Engine block & status board",
    "redTag": "It starts on the wrong ground, or nobody knows what is actually running.",
    "description": "The runtime boot checks, the service topology and the deploy engine that builds and verifies the host."
  },
  "A06": {
    "id": "A06",
    "name": "Twin books & balance beam",
    "redTag": "Money moved, but the books do not add up or someone rounded a number.",
    "description": "Double-entry ledger with exact decimals, shards, checkpoints, invariants and an append-only history."
  },
  "A13": {
    "id": "A13",
    "name": "Fireproof vault & time machine",
    "redTag": "Evidence files are lost or leak — or the database dies with no way back.",
    "description": "Encrypted file vault with locks and holds, plus encrypted backups proven by restore drills."
  },
  "A15": {
    "id": "A15",
    "name": "Badge rack, locks & sealed envelopes",
    "redTag": "The wrong person gets in — or a stolen password or token opens the door.",
    "description": "Staff roles and authorities, signed sessions, extra sign-in codes, API tokens and secret sealing."
  },
  "A16": {
    "id": "A16",
    "name": "Post office",
    "redTag": "Sign-in codes and payment notices never arrive — or outbound webhooks knock on the wrong door.",
    "description": "Email and SMS delivery, message templates, the local inbox, and signed merchant callbacks."
  },
  "A03": {
    "id": "A03",
    "name": "Front desk & ID check",
    "redTag": "A stranger starts collecting money before proving who they are — or an infected document gets through.",
    "description": "Merchant sign-up, join requests, business documents, virus scanning and beneficial owners."
  },
  "A07": {
    "id": "A07",
    "name": "Payout hatch, return chute & matching desk",
    "redTag": "The shop cannot get its money out, the buyer cannot get a refund, and the bank's statement disagrees with our records.",
    "description": "Cash-outs, refunds, chargeback disputes and bank-statement matching."
  },
  "A08": {
    "id": "A08",
    "name": "Two-key lock & ink strip",
    "redTag": "One person alone can drain the till or change a rule — and later nobody can prove who did it.",
    "description": "Maker-checker approvals over 33 subjects and an append-only audit trail anchored daily."
  },
  "A09": {
    "id": "A09",
    "name": "Red confidential room & one-way mirror",
    "redTag": "Dirty money slips through — or we tell the suspect they are watched — or the confidential file leaks to the wrong colleague or the shop.",
    "description": "Screening, AML rules and holds, confidential cases, and the rule that stops us tipping off a suspect."
  },
  "A10": {
    "id": "A10",
    "name": "Printing press with a read-only guard",
    "redTag": "The regulator asks for numbers — and a report queries too far or files a provisional return as final.",
    "description": "Read-only report engine, browser-printed reports, regulatory drafts and the confirmation gate before filing."
  },
  "A11": {
    "id": "A11",
    "name": "Night watchman's alarm board",
    "redTag": "At 3 a.m. a helper stops, a backup fails, a payment hangs — and nobody notices until the morning.",
    "description": "Typed operator cases, timed SLAs, a 60-second platform monitor and escalation deadlines."
  },
  "A14": {
    "id": "A14",
    "name": "Dials, switches & sync rail",
    "redTag": "Changing one switch needs a midnight redeploy, and the practice copy drifts away from Live.",
    "description": "Runtime configuration, feature flags, worker controls, policies, live events and a one-way Live → Sandbox reference sync."
  },
  "A18": {
    "id": "A18",
    "name": "Tool shelf: manual shelf & training room",
    "redTag": "Knowledge lives in one person's head — new staff do not know how the machine works or how to test it.",
    "description": "The Guide, Academy, offline Companion, provider docs, this UAT Studio and the engineering instruments."
  }
};
