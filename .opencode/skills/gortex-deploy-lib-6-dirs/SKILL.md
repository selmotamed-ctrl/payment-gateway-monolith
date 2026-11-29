---
name: gortex-deploy-lib-6-dirs
description: "Work in the deploy/lib +6 dirs area — 845 symbols across 30 files (83% cohesion)"
---

# deploy/lib +6 dirs

845 symbols | 30 files | 83% cohesion

## When to Use

Use this skill when working on files in:
- `deploy/backup-daemon/test/lab/single-host-deploy.lab.test.ts`
- `deploy/deploy.ts`
- `deploy/lib/certRenewal.ts`
- `deploy/lib/configSchema.ts`
- `deploy/lib/converge.ts`
- `deploy/lib/firewallConfigurator.ts`
- `deploy/lib/freshStorage.ts`
- `deploy/lib/frontendBuild.ts`
- `deploy/lib/healthVerifier.ts`
- `deploy/lib/hostPlanner.ts`
- `deploy/lib/hostProbe.ts`
- `deploy/lib/osDetector.ts`
- `deploy/lib/pkiManager.ts`
- `deploy/lib/preflight.ts`
- `deploy/lib/quoting.ts`
- `deploy/lib/selection.ts`
- `deploy/lib/sshRunner.ts`
- `deploy/provisioners/auditAndLogDbProvisioner.ts`
- `deploy/provisioners/backupEngineProvisioner.ts`
- `deploy/provisioners/clamavProvisioner.ts`
- `deploy/provisioners/objectStorageProvisioner.ts`
- `deploy/provisioners/postgres18Provisioner.ts`
- `deploy/stress/probes.ts`
- `deploy/test-matrix/remote.ts`
- `deploy/test/converge.test.ts`
- `deploy/test/freshStorage.test.ts`
- `deploy/test/healthVerifierScale.test.ts`
- `deploy/test/objectStorageDeploy.test.ts`
- `deploy/test/pgAppRole.test.ts`
- `deploy/test/redactSecrets.test.ts`

## Key Files

| File | Symbols |
|------|---------|
| `deploy/backup-daemon/test/lab/single-host-deploy.lab.test.ts` | backup, pg, provision, audit |
| `deploy/deploy.ts` | config, dryRun, host, restart, pki, ... |
| `deploy/lib/certRenewal.ts` | certbotRenewalTimer, certbotRenewalService, certbotRenewalEnableScript, certbotDeployHook |
| `deploy/lib/configSchema.ts` | clamdManaged, StorageRole, config, DeployRole |
| `deploy/lib/converge.ts` | unit, label, distribution, psql, arch, ... |
| `deploy/lib/firewallConfigurator.ts` | error, os, command, ApplyFirewallOptions, command, ... |
| `deploy/lib/freshStorage.ts` | options, error, unknown, targets, port, ... |
| `deploy/lib/frontendBuild.ts` | waitAll |
| `deploy/lib/healthVerifier.ts` | verification, plan, lines, plan, renderVerification |
| `deploy/lib/hostPlanner.ts` | BackupPlan, PostgresStoragePlan, service, renderTopology, StorageNodePlan, ... |
| `deploy/lib/hostProbe.ts` | line, HostProbeNeeds, bootstrapGaps, hostProbeScript, match, ... |
| `deploy/lib/osDetector.ts` | runner, host, os, HostOs, detectHostOs, ... |
| `deploy/lib/pkiManager.ts` | material, state, includeObjectStorage, materials, ok, ... |
| `deploy/lib/preflight.ts` | role, host, pgRole |
| `deploy/lib/quoting.ts` | value, shellQuote |
| `deploy/lib/selection.ts` | selectedComputeUnits, selectedStorage, role, plan, SelectedStorage, ... |
| `deploy/lib/sshRunner.ts` | started, target, slowest, result, scrub, ... |
| `deploy/provisioners/auditAndLogDbProvisioner.ts` | sql, dir, path, database, runner, ... |
| `deploy/provisioners/backupEngineProvisioner.ts` | command, ensureObjectStore, outcome, version, archiveSql, ... |
| `deploy/provisioners/clamavProvisioner.ts` | memoryMb, script, output, commands, runner, ... |
| `deploy/provisioners/objectStorageProvisioner.ts` | config, objectStorageSsh, ObjectStorageProvisionReport, objectStorageDaemonSystemdUnit, serviceUser, ... |
| `deploy/provisioners/postgres18Provisioner.ts` | ProvisionReport, applyPostgresCluster, script, outcome, input |
| `deploy/stress/probes.ts` | pm2AppsScript, target, takeSnapshot, snapshot, runner, ... |
| `deploy/test-matrix/remote.ts` | options, constructor, config, sudoPassword |
| `deploy/test/converge.test.ts` | runner.logger, runner.logger, message, runner.logger, runner.logger, ... |
| `deploy/test/freshStorage.test.ts` | captures, makeRunner, runs, runner |
| `deploy/test/healthVerifierScale.test.ts` | fake, asRunner |
| `deploy/test/objectStorageDeploy.test.ts` | exists, key |
| `deploy/test/pgAppRole.test.ts` | fail, calls, Call, runner, fakeRunner |
| `deploy/test/redactSecrets.test.ts` | message, message, runner.logger, runner.logger |

## Connected Communities

- **test +225 dirs** (45 cross-edges)
- **deploy/lib +3 dirs** (42 cross-edges)
- **builders/model +87 dirs** (29 cross-edges)
- **components/guide +52 dirs** (19 cross-edges)
- **test +67 dirs** (18 cross-edges)
- **provisioners +1 dirs · provisionPostgres18** (11 cross-edges)
- **deploy/lib · buildPki** (10 cross-edges)
- **e2e/admin +191 dirs** (9 cross-edges)
- **provisioners +1 dirs · primaryBootstrapSql** (8 cross-edges)
- **provisioners · archiveCommand** (7 cross-edges)
- **test +36 dirs** (5 cross-edges)
- **test +39 dirs** (4 cross-edges)
- **components/search +30 dirs** (4 cross-edges)
- **provisioners · objectStorageBindHost** (3 cross-edges)
- **tools/parity +25 dirs** (3 cross-edges)
- **deploy/lib · result** (2 cross-edges)
- **core-back/lib +15 dirs** (2 cross-edges)
- **deploy/lib +1 dirs · envAssign** (2 cross-edges)
- **builders/model +20 dirs** (2 cross-edges)
- **pages/kyb +49 dirs** (1 cross-edges)
- **deploy/lib · buildPreflightPlan** (1 cross-edges)
- **deploy/lib +1 dirs · startFrontendBuilds** (1 cross-edges)
- **. +10 dirs** (1 cross-edges)
- **deploy/lib · buildFirewallPlan** (1 cross-edges)
- **test +3 dirs · loadDeployConfig** (1 cross-edges)
- **deploy/lib +1 dirs · wait** (1 cross-edges)
- **provisioners +1 dirs · run** (1 cross-edges)
- **tools/parity +5 dirs** (1 cross-edges)
- **test +19 dirs** (1 cross-edges)
- **deploy/lib +1 dirs · provisionRedis** (1 cross-edges)
- **deploy/lib +1 dirs · runPreflight** (1 cross-edges)
- **stress · get** (1 cross-edges)
- **deploy +1 dirs · retireOrphanedPm2Apps** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-3261")
explore(operation:"context", task:"understand deploy/lib +6 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
