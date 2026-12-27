# Developing and verifying Emotion Studio

## Before implementation

Trace the user action to data, workers and UI. Check [product rules](product/rules.md),
callers and current tests. Describe observable acceptance examples including a failure
case, preserved behavior and recovery where relevant. For durable decisions use the
[spec template](specs/template.md). A small change can keep these in the task.
Use the highest applicable risk and raise the path estimate for cross-cutting effects.

| Level | Example | Evidence expected |
| --- | --- | --- |
| L0 | Documentation | Check facts, links and formatting |
| L1 | Icon or spacing | Inspect affected sizes and screenshot |
| L2 | New control or local workflow | Unit and interaction checks |
| L3 | Timeline, import or export | Integration, legacy or rendered output as affected |
| L4 | Paid jobs, trust, credentials or persistent data | Failure and recovery tests, compatibility, scope of authorization |

For new behavior use [feature development](../.agents/skills/feature-development/SKILL.md).
For regressions use [bug fix](../.agents/skills/bug-fix/SKILL.md). Reproduce first,
capture a failing assertion when feasible, apply a focused change and rerun the same
case. Retain the regression and link it in the rules when it protects a lasting decision.

## Verification

Run from this Git checkout using the existing Rust toolchain. Use the normal macOS
Studio build dependencies including FFmpeg and ffprobe for native checks.

```sh
cargo xtask verify --plan
cargo xtask verify
cargo xtask verify --base "$(git merge-base HEAD origin/main)" --plan
```

The default compares staged and unstaged paths against HEAD, including untracked
non-ignored files and both ends of renames. Use --base to include committed work.
Paths select crates and their consumers conservatively. Unknown top-level changes
or an empty diff select the full suite. A docs-only run can finish after formatting
and architecture. Always check the plan against the feature. Explicit modes replace
automatic selection. Combine --plan with any one mode to inspect it.

| Mode | Checks beyond formatting and direct dependency boundaries |
| --- | --- |
| `--quick` | Tests for project, library, agent, AI core/runtime and xtask |
| `--portable` | Quick suite plus Clippy, used on Ubuntu |
| `--ai` | AI core/runtime, agent and app including offline [provider tests](../crates/app/src/ai/simulator.rs) |
| `--ui` | App and [Rune scenarios](../tests/ui/README.md) |
| `--render` | Project and render including [golden frames, audio and timing](../crates/render/GOLDEN.md), the engine and scenes that are really compiled |
| `--full` | Workspace Clippy, tests and UI scenarios on macOS |

All explicit modes except quick run Clippy on the selected targets. The architecture
check inspects Cargo metadata including build and dev dependencies. Review allowed
edges in xtask/src/verify.rs when adding crates. Rune belongs in the app. Provider
execution goes through AI runtime and project changes through the edit layer.
The latter two are review criteria inside the app.

Tests that compile the scenes of a project are ignored unless the engine is there.
`cargo xtask engine` makes it in `target/engine` (about 1 GB, minutes the first time).
Verify makes it by itself where scenes are affected. Only macOS has the sandbox.

Inspect `out/verification/report.json` for scope, statuses and elapsed milliseconds.
Each run replaces the report. A PASS covers only listed checks. RUNNING or SKIPPED
means evidence is incomplete. Check Cargo output for ignored tests. Native runs
produce `ui/cases.json`, per-case evidence and/or `render.json` under that folder.
Use only evidence for suites executed this run. Save a render baseline separately
before comparison. Local simulations do not establish real provider or CLI behavior.
Do not retry an ambiguous paid submission. Live downloads and live checks require
appropriate authorization and a separate environment.

## GitHub Actions

| Event | Verification | Distribution |
| --- | --- | --- |
| Branch push, PR to main, merge to main, or manual CI | Linux portable checks only | None |
| Manual Verify | Full macOS workspace, golden render and Rune tests | None |
| Manual Release, `all` on a branch | Linux CI and Verify in parallel | Two Mac DMGs, Windows installer and Ubuntu DEB as Actions artifacts |
| Push a `v*` tag | Same as manual Release | Publish verified packages and SHA-256 checksums on GitHub and import all four into the CMS |

CI uses Linux to check formatting, architecture, Rune pins, licenses, advisories,
Clippy and portable tests. It compiles tools and test targets without building the
desktop app. Docs-only diffs with a known base run formatting and architecture.
Unknown or empty diffs retain the portable checks. When an open PR to main covers
a branch SHA, the duplicate push exits after scope detection. A lookup error
keeps the Linux checks enabled.

Use Verify on the desired ref for native evidence. Release builds packages in
parallel with checks. Publication waits for both checks and all package smoke
tests, including a copy from each DMG and an install and uninstall on Windows and Ubuntu.
Only the publishing job can write release files. See the
[release guide](cross-platform.md) for platform requirements and reruns.

## Review and completion

For L3/L4 use an [independent review](../.agents/skills/independent-review/SKILL.md)
with fresh context when authorized and available, otherwise identify the pending
review. Give the reviewer the original goal, diff including new files, test output
and evidence. Reproduce findings, fix confirmed issues and rerun affected suites.
Report each acceptance outcome, skipped scenarios, residual risks and recovery.
Update a fixture only after reviewing the differences. CI uploads reports even on
failure and waits for both verification jobs before publishing. Pin and dependency
policy checks stay in the Linux job. Branch protection is managed separately.

## Measuring quality

Use one JSON line per completed AI task in a fixed cohort with a common observation
window. Keep reviewed data outside version control, for example in out/tasks.jsonl.
Use anonymous IDs. Sample data for the command below is illustrative.

```json
{"task":"A","first_pass":true,"ai_rework":false,"regression":false,"early":3,"late":1,"regression_test":null,"quick_ms":8400}
{"task":"B","first_pass":false,"ai_rework":true,"regression":true,"early":0,"late":1,"regression_test":true}
```

Run `cargo xtask metrics out/tasks.jsonl`. First-pass acceptance, rework caused by
misunderstood requirements and regressions each count qualifying tasks divided by
all completed tasks. Count each defect once by first discovery before acceptance
review (early) or during/after it (late). Early detection divides early defects by
all defects. For automatable bug fixes record whether a reproducer was added.
Use null for other work, excluded from that rate. Missing denominators yield null.
Optionally copy duration_ms from a comparable quick run into quick_ms for the median.
Review the worst recurring escapes and add regression cases to the next iteration.
