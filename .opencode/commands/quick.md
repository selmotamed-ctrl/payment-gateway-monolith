---
description: Enter QUICK CHANGE mode for this task
agent: quick
---

Enter **QUICK CHANGE** mode for: $ARGUMENTS

Follow `.opencode/quick-mode.md` and the `Operating modes` section of `AGENTS.md`. Implement the change safely and as quickly as possible: finish all code edits, documentation and new test files first (write tests, do not run them), and only once implementation is done run the single smallest compile/build check it needs — never interleave builds, typechecks, compiles or test runs with editing. Log the entry in `.opencode/quick-changes.md` so a later `/full` sweep handles the deferred tests/checks/docs, and report what changed plus the deferred checks. Do not commit or deploy unless explicitly instructed in `$ARGUMENTS`.
