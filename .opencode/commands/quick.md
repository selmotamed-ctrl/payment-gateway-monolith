---
description: Enter QUICK CHANGE mode for this task
agent: quick
---

Enter **QUICK CHANGE** mode for: $ARGUMENTS

Follow `.opencode/quick-mode.md` and the `Operating modes` section of `AGENTS.md`. Implement the change safely and as quickly as possible, run only the smallest compile/build check it needs, log the entry in `.opencode/quick-changes.md` so a later `/full` sweep handles further tests/checks/docs, and report what changed plus the deferred checks. Do not commit or deploy unless explicitly instructed in `$ARGUMENTS`.
