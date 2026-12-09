---
description: Leave QUICK CHANGE mode and run the full verification gate
agent: build
---

Exit **QUICK CHANGE** mode. You are in **FULL** mode now.

Read `.opencode/quick-changes.md` first, run all deferred checks and the full verification gate from `AGENTS.md` for every pending quick change and the current working tree, update the affected `project-design/parts/**` and `project-design/TRACKER.md`, clear verified entries from `.opencode/quick-changes.md`, and report every failure with its file and command. Do not commit or deploy unless the user asks.
