# Quick Changes Queue

Lightweight queue written by **QUICK CHANGE** (`/quick`) runs so the next `/full` sweep can run deferred tests, typechecks, lint/UI gates, benchmarks, and `project-design/` + `TRACKER.md` updates.

## Format

Append one bullet per quick change under `## Pending`:

```markdown
- YYYY-MM-DD — **<short title>** · files: <paths> · verified: <targeted build/test command run> · deploy: <fast|regular|none> · deferred: <workspace tests, clippy, typechecks, UI audit, project-design/TRACKER updates>
```

`/full` removes verified entries after running all deferred and full-gate checks and updating `project-design/parts/**` + `project-design/TRACKER.md`. If an entry recorded `deploy: fast`, the `/full` summary reminds the user that the target is running unoptimized fast-deploy artifacts and can be promoted with a regular `./deploy/deploy.sh <env>`.

## Pending

_(none)_
