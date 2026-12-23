# Rune UI checks

Run `cargo xtask verify --ui` from the workspace on a macOS development machine with the normal app build dependencies. The runner builds the debug app once and launches a fresh process with a temporary home and project library per case. It uses the Demo project and does not submit agent requests. Each case times out after 60 seconds. Avoid simultaneous runs in one checkout because they write the same evidence paths.

Review `out/verification/ui/<case>/` for the Rune script, stderr log, final element tree and screenshot. A failed image comparison also saves a white-on-black difference mask. A scenario that fails before its screenshot may only have a log and script.

| Cases | Assertions |
| --- | --- |
| desktop, narrow | Panel and composer controls fit and do not overlap their neighbours. Sidebar collapses at 1024 × 650. |
| scroll | Scroll the abilities list on a narrow window. The eighth item must fit inside the popup. |
| home, search | Opening the page or command palette focuses its input. |
| settings, typing | Settings navigation is reachable. Typing `voice` keeps focus and shows results. |
| chat, reference, workflow, escape | Start suggestions using the three shortcuts. Escape dismisses abilities while keeping the draft and focus. |
| catalog, focus | Catalog offers an insertion action. Focus mode retains Chat and Preview and hides Media and Timeline. |
| forward, keyboard | The button and period shortcut each move forward one frame. |
| export | The dialog is on screen with focus on its close action. |

The four PNGs here are macOS reference images captured with Rune at scale 1. For desktop, narrow, chat and typing, a pixel counts as changed if any RGBA channel differs by more than 32. More than 1% changed pixels fails the scenario. This catches broad changes while allowing small rasterization differences. The tree checks cover specific controls that may be smaller than this threshold.

For an intentional visual change, inspect the actual screenshot alongside the previous reference and the difference mask. Copy only the reviewed image to its matching path, for example `cp out/verification/ui/chat/actual.png tests/ui/chat.png`, and rerun the suite. Never refresh baselines automatically in CI. For additional cases, extend `CASES` and the corresponding assertion in `xtask/src/ui_verify.rs` using keys from the Rune tree.
