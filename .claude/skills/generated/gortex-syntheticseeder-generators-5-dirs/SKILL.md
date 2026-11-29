---
name: gortex-syntheticseeder-generators-5-dirs
description: "Work in the syntheticSeeder/generators +5 dirs area — 1263 symbols across 20 files (90% cohesion)"
---

# syntheticSeeder/generators +5 dirs

1263 symbols | 20 files | 90% cohesion

## When to Use

Use this skill when working on files in:
- `core-back/engine/ledger/LedgerPoster.ts`
- `core-back/generated/prisma/internal/prismaNamespace.ts`
- `core-back/generated/prisma/internal/prismaNamespaceBrowser.ts`
- `core-back/prisma/syntheticSeeder/builders.ts`
- `core-back/prisma/syntheticSeeder/context.ts`
- `core-back/prisma/syntheticSeeder/generators/01_adminAndStaffGenerator.ts`
- `core-back/prisma/syntheticSeeder/generators/02_merchantCohortGenerator.ts`
- `core-back/prisma/syntheticSeeder/generators/03_gatewayLifecycleGenerator.ts`
- `core-back/prisma/syntheticSeeder/generators/04_linksAndAttemptsGenerator.ts`
- `core-back/prisma/syntheticSeeder/generators/05_ledgerAndCheckpoints.ts`
- `core-back/prisma/syntheticSeeder/generators/06_reconAndStatements.ts`
- `core-back/prisma/syntheticSeeder/generators/07_disputesCashoutsAdjustments.ts`
- `core-back/prisma/syntheticSeeder/generators/08_amlAndGovernanceQueues.ts`
- `core-back/prisma/syntheticSeeder/generators/09_operatorCasesGenerator.ts`
- `core-back/prisma/syntheticSeeder/libyanDataCatalog.ts`
- `core-back/prisma/syntheticSeeder/money.ts`
- `core-back/prisma/syntheticSeeder/prng.ts`
- `core-back/prisma/syntheticSeeder/sync/bulkDataWriter.ts`
- `core-back/prisma/syntheticSeeder/timelineClock.ts`
- `core-back/test/helpers/seederFixture.ts`

## Key Files

| File | Symbols |
|------|---------|
| `core-back/engine/ledger/LedgerPoster.ts` | refundScenarioFor, ownershipMode |
| `core-back/generated/prisma/internal/prismaNamespace.ts` | Result, ModelName |
| `core-back/generated/prisma/internal/prismaNamespaceBrowser.ts` | ModelName |
| `core-back/prisma/syntheticSeeder/builders.ts` | ctx, selector, context, last, total, ... |
| `core-back/prisma/syntheticSeeder/context.ts` | PendingSecret, SeederContext, SeederMeta, MerchantInfo, metaOf, ... |
| `core-back/prisma/syntheticSeeder/generators/01_adminAndStaffGenerator.ts` | ruleType, status, velocity, maxCount, flags, ... |
| `core-back/prisma/syntheticSeeder/generators/02_merchantCohortGenerator.ts` | negativeBalanceCeiling, suspensionReason, kybReviewers, day, docStatus, ... |
| `core-back/prisma/syntheticSeeder/generators/03_gatewayLifecycleGenerator.ts` | route, maker, route, status, makers, ... |
| `core-back/prisma/syntheticSeeder/generators/04_linksAndAttemptsGenerator.ts` | lastEvent, hardCeiling, usableApps, extra, feeBearer, ... |
| `core-back/prisma/syntheticSeeder/generators/05_ledgerAndCheckpoints.ts` | contextOf, hold, voided, isAml, amlRule, ... |
| `core-back/prisma/syntheticSeeder/generators/06_reconAndStatements.ts` | amount, info, windowEnd, result, windowStart, ... |
| `core-back/prisma/syntheticSeeder/generators/07_disputesCashoutsAdjustments.ts` | disputable, template, shrink, execJournal, info, ... |
| `core-back/prisma/syntheticSeeder/generators/08_amlAndGovernanceQueues.ts` | maker, roles, clamp, payload, approval, ... |
| `core-back/prisma/syntheticSeeder/generators/09_operatorCasesGenerator.ts` | ratio, attemptById, amount, kind, actionFor, ... |
| `core-back/prisma/syntheticSeeder/libyanDataCatalog.ts` | pickTaxId, rng, pickPhone, rng, bankCode, ... |
| `core-back/prisma/syntheticSeeder/money.ts` | D, costModel, logMax, max, steps, ... |
| `core-back/prisma/syntheticSeeder/prng.ts` | weight, max, s0, seed, entries, ... |
| `core-back/prisma/syntheticSeeder/sync/bulkDataWriter.ts` | ModelName, Step |
| `core-back/prisma/syntheticSeeder/timelineClock.ts` | tripoliDateTime, minute, ramadan, day, second, ... |
| `core-back/test/helpers/seederFixture.ts` | ctx, runAllGenerators |

## Connected Communities

- **test +225 dirs** (96 cross-edges)
- **test +36 dirs** (40 cross-edges)
- **test +67 dirs** (35 cross-edges)
- **api/internal +70 dirs** (18 cross-edges)
- **engine/ledger +13 dirs** (15 cross-edges)
- **test +39 dirs** (11 cross-edges)
- **e2e/admin +191 dirs** (10 cross-edges)
- **api/protected +17 dirs** (9 cross-edges)
- **test/automation +27 dirs** (6 cross-edges)
- **components/search +30 dirs** (5 cross-edges)
- **pages/kyb +49 dirs** (5 cross-edges)
- **storageEngine +10 dirs** (4 cross-edges)
- **components/guide +52 dirs** (4 cross-edges)
- **test +19 dirs** (3 cross-edges)
- **. +10 dirs** (2 cross-edges)
- **prisma/syntheticSeeder · iterateDays** (2 cross-edges)
- **tools/parity +25 dirs** (2 cross-edges)
- **features/academy +4 dirs** (1 cross-edges)
- **tools/parity +5 dirs** (1 cross-edges)
- **prisma/syntheticSeeder · resolveProfile** (1 cross-edges)
- **api/internal +1 dirs · detectDuplicateFlags** (1 cross-edges)
- **builders/model +87 dirs** (1 cross-edges)
- **. +5 dirs** (1 cross-edges)
- **prisma/syntheticSeeder · isRamadan** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-2593")
explore(operation:"context", task:"understand syntheticSeeder/generators +5 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
