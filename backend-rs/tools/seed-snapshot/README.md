# Seed snapshots (P9-T05)

The Rust base seed must insert exactly the values the TypeScript seed inserts. Instead of
transcribing the 3,400-line blueprint catalogue (and the platform settings, guide copy and chrome
specs) by hand, the Rust seeder embeds JSON snapshots generated from the TypeScript modules:

| Snapshot | TypeScript source |
| :--- | :--- |
| `admin-users.json` | inline `adminUsers` in `core-back/prisma/seed.ts` |
| `notification-templates.json` | inline `notificationTemplates` in `core-back/prisma/seed.ts` |
| `reporting-rules.json` | inline `reportingRuleSeeds` in `core-back/prisma/seed.ts` |
| `platform-settings.json` | `core-back/prisma/platformSettingsSeed.ts` |
| `blueprints.json` | `BLUEPRINT_CATALOG` / `RAIL_CAPABILITIES` in `core-back/prisma/seedBlueprints.ts` |
| `blueprint-snapshots.json` | the `contentHashFor` / `snapshotFor` values the TS seeder computes |
| `guides.json` | `core-back/prisma/seedGuides.ts` |
| `chrome-header-v1.json`, `chrome-footer-v1.json` | `core-back/engine/reportStudio/seedDefaultChromeSpecs.ts` |

Output directory: `backend-rs/bins/core-rs/src/seed/data/`. `meta.json` pins the SHA-256 of every
file (including the trailing newline) and the SHA-256 of the TypeScript sources used.

## Commands

```bash
# regenerate after a TypeScript seed change
bun backend-rs/tools/seed-snapshot/gen.ts

# verify the committed snapshots still match the TypeScript sources
bun backend-rs/tools/seed-snapshot/gen.ts --check
```

`--check` is the CI gate: it fails when a snapshot is stale. The Rust unit test
`seed::data::tests::every_snapshot_matches_the_committed_checksum` additionally fails when an
embedded snapshot is edited without regenerating `meta.json`.

Do not hand-edit the JSON files. If a value must change, change the TypeScript seed first and
regenerate.
