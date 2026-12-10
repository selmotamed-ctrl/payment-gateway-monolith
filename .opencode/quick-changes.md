# Quick Changes Queue

Lightweight queue written by **QUICK CHANGE** (`/quick`) runs so the next `/full` sweep can run deferred tests, typechecks, lint/UI gates, benchmarks, and `project-design/` + `TRACKER.md` updates.

## Format

Append one bullet per quick change under `## Pending`:

```markdown
- YYYY-MM-DD — **<short title>** · files: <paths> · build: <end-of-implementation compile/build command run, or `none`> · deferred: <tests written but not run, typechecks, lint/audit gates, project-design/TRACKER updates>
```

`/full` removes verified entries after running all deferred and full-gate checks and updating `project-design/parts/**` + `project-design/TRACKER.md`.

## Pending

_(none)_
