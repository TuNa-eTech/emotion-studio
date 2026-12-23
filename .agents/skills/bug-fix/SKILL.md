---
name: bug-fix
description: Reproduce and fix an Emotion Studio defect or regression in an existing workflow. Use feature-development for intentional behavior changes.
---

Start with docs/verification.md and docs/product/rules.md. Identify the failing user
action, exact project state and expected behavior. Reduce to synthetic media or an
isolated Rune scenario. Reproduce issues involving bills with a simulated adapter.
Record the failure on the old code before making the smallest correction when possible.
A compilation failure alone does not reproduce a behavior bug.
Exercise the same scenario after the fix and cover undo, reopen or restart when relevant.

Run cargo xtask verify --plan, then execute affected checks. Review visual diffs before
updating any fixture. Keep the test and link it to the affected product rule when useful.
Report the red/green evidence or explain what prevented reproduction and what remains
unverified. Record lessons about non-obvious causes without copying private project data.
