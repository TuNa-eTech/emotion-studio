---
name: independent-review
description: Independently review an Emotion Studio diff for missed acceptance criteria, regressions, and gaps in verification. Use for review requests and authorized high-risk change reviews.
---

Work read-only from the original request, specification, docs/product/rules.md, changes
(including staged and new files) and test evidence. Derive expected outcomes before
reading the author's conclusions. Trace at least one failure path across crate boundaries.
Prioritize project loss, duplicate charges, approval scope, stale worker completions,
timeline offsets, preview/export drift and unreachable UI where relevant.
Check that report.json refers to the intended checkout and scope. An explicit subset
can pass while other paths remain untested. Inspect diff images and fixture changes.
Report actionable findings by severity with source locations, reproduction and the
smallest discriminating test. State residual gaps and reviewed scope even if no issues.
Never launch a paid request or change a baseline during review.
