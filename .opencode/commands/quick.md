---
description: Enter QUICK CHANGE mode for this task
agent: quick
---

Enter **QUICK CHANGE** mode for: $ARGUMENTS

Follow `.opencode/quick-mode.md` and the `Operating modes` section of `AGENTS.md`. Implement the change, run only the smallest compile/build command it needs, commit it, deploy it to the requested environment, and report the deploy result plus one health check. Defer the full tests, typechecks, lint gates, docs, benchmarks and project-design/TRACKER updates to a later full-verification batch.
