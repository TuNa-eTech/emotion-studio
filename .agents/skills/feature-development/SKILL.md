---
name: feature-development
description: Implement new or changed Emotion Studio product behavior, including editor, provider and project features. For a regression use bug-fix.
---

Read docs/verification.md and relevant rows of docs/product/rules.md from the repo root.
Trace the user's action through affected crates. Identify persisted state, permissions,
billing and undo boundaries before coding. Record observable acceptance examples and
unchanged behavior using docs/specs/template.md when a durable decision is needed.
Resolve material product ambiguities with the owner. Keep small changes lightweight.

Write the cheapest discriminating test first. Use temporary projects and simulated
providers. Run cargo xtask verify --plan and check that its selection covers the real
impact. Run verification and add scenarios for interactions the selection misses.
For high-risk changes request independent review when authorized and available.
Map each acceptance example to evidence or a concrete gap in the final handoff.
