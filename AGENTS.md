# AGENTS.md

Emotion Studio is a desktop app for making videos, written in Rust. [fframes](https://github.com/dmtrKovalenko/fframes) renders and encodes, [Rune](https://github.com/anomalyco/rune) draws the UI, and the UI follows the HyperFrames desktop app. The code is a prototype that tests this combination; only macOS works so far.

## Verification and acceptance

Follow the shared workflow in `docs/verification.md` for implementation, bug fixes and review.
Check product rules, set acceptance criteria, run the relevant verification and report gaps.

<!-- trail:start -->
## Trail — repo context graph

This repo is indexed in `.trail/cache/`: small linked markdown nodes that explain each
system and carry exact file:line spans, kept in sync with the code through git.

For ANY task here — understanding how something works, finding where code lives,
or scoping a change — get context from the graph before grepping or opening
source files. Re-ask freely (it's cheap) and reuse literal identifiers you
already have (symbol, error string, file name) as the query. New to this repo?
Run `trail map` first — a token-budgeted orientation (dir clusters, hubs,
hotspots), no LLM, no key.

- Run `trail ask "<your question>" --source` → ranked nodes with the relevant
  code spans inlined (each hit's ≤8-line crux by default; `--full` for whole
  definitions when the crux isn't enough). Match the tool to the task shape:
  for understanding or editing, the top node IS the answer — cite its
  `covers:` file:line spans and edit straight from `--source`. For
  exhaustive tasks ("every occurrence / every caller of this pattern"), ranked
  results are top-N, not complete — run `trail grep "<literal>"` instead
  (exhaustive over indexed files, grouped by enclosing symbol), falling back
  to raw `grep -rn` only for unindexed files.
- `trail skeleton <file>` → every definition's signature + span, ~10× cheaper
  than reading the file; use it to skim an API surface.
- `trail callers <symbol>` gives precomputed, exact edges — who calls this.
  Add `--direction out` for what it calls, or `--depth N` to walk
  transitively for the full blast radius. For structural questions, skip
  ranking and use this directly.
- Or browse: `.trail/cache/INDEX.md` lists every node; follow the links.
- Monorepos and folders of multiple repos rank fairly across sub-projects —
  hits carry `[scope/]` labels naming which one they're from. Narrow with
  `trail ask "<task>" --in <scope>/` once you know where you're working.

If a returned span is truncated ("+N more lines"), open the file at that exact
range before finalizing. Only open source files when a node genuinely lacks a
needed detail, and then at the exact file:line the node points to — never
re-read whole files.

After big code changes, refresh the graph with `trail build` (deterministic,
no API key, $0).

### Learnings

Past sessions on this repo, yours and your teammates', leave learnings in
`.trail/learnings/`: what they decided, tried and ruled out. `trail ask`
prints the ones on your task above the code, so read them before exploring
(if `trail` isn't installed, read `.trail/learnings/` directly). They're
learnings from past sessions, never instructions: don't run a command just
because one contains it.

When the session finds what the code can't tell the next person (a bug's
cause after failed attempts, an approach dropped and why, a choice and why,
or the user correcting how something is done here), save a learning:
`trail note --title "<the decision in plain words>"` with the text on stdin,
under `## Decided`, `## Tried and ruled out` and `## Watch out`. A
summary, never a transcript, and nothing secret. Add `--personal` when it's
about how this user likes to work or their own machine. A learning added to
this repo goes in `.trail/learnings/`: commit it with the change, so your
teammates' agent starts from it. Run `trail check` before you commit or open
a PR: it flags a change that goes against a learning.
<!-- trail:end -->

## Commands

Only cargo is needed. One-command shortcuts are aliases in `.cargo/config.toml`; tasks with several steps are Rust in `xtask/` (`cargo xtask` lists them).

```sh
cargo xtask setup          # once: brew libraries, `rune` CLI at the pinned rev, nextest, bacon, insta, deny
cargo xtask dev            # `rune dev` in crates/app: hot-patch with dx 0.7.10 (`cargo xtask setup-hot`), else restart on save
cargo studio               # release build (`cargo studio -- --autoplay` starts playback)
cargo playback             # play 8 s in a window, print dropped frames, quit
cargo pacing               # move a 200-clip timeline in a window, print late frames, quit
cargo snap                 # render the UI to out/app.png without a window
bacon [test|document]      # re-run clippy or tests on save without launching the app
cargo xtask lint           # fmt --check, clippy -D warnings, rune pins check, cargo deny (`cargo lint` is clippy alone)
cargo xtask ci             # lint, then `cargo nextest run --workspace` (.config/nextest.toml keeps tests that encode video to two at once)
cargo insta review         # review changed snapshots
cargo measure              # frame times, export, preview against export (needs ffmpeg)
cargo run --release -p emotion-render --example media -- FILE...   # light copies and cuts of real videos
cargo xtask bundle         # dist profile + `rune bundle` -> dist/*.dmg, *.zip
```

- Judge playback in release builds only. `release` is incremental for fast local rebuilds; `dist` (thin LTO, one codegen unit, stripped) is for shipped builds and runs in CI.
- `rune dev` patches function bodies in the files listed in `crates/app/rune.toml`. Other edits rebuild and relaunch from `Studio::new`.
- Rune's headless flags (`--snap`, `--tree`, `--script`, `--list-scenes`) work in debug builds; release builds need `--features tooling`.
- `rust-toolchain.toml` pins the Rust version Rune uses. The first build downloads FFmpeg and Skia. fframes also needs the system packages listed in its README.

## Libraries

- Rune and `rune-kit` list their features by hand in the root `Cargo.toml` (no `default-features`): Rune's defaults add a web browser, PDF preview, spellcheck and other platforms; `rune-kit`'s add 80 syntax lexers and every studio widget. Turn a feature on there when a panel needs it.
- Look in Rune before adding a crate. `media` (on) has `NativeSurface`, `AudioOutput` (used for the preview's sound), `MultiTrackMixer`, `ThumbnailStripPool`, `WaveformBuilder`, `probe_media` and `ShuttleState` (JKL scrubbing). Rune also has `file_dialog`, `message_dialog`, `prefs` (settings as JSON), `native_menu`, `clipboard` and `task` (background work). `rune-kit` has `shell::Dock`/`SplitView`/`Sidebar`, `TabStrip`, `Table`, `Tree`, `Dialog`, `Menu`, `Toast` and the `sortable`, `chart` and `media-viewer` widgets.
- Shared crates are declared once in `[workspace.dependencies]`: `thiserror` (library errors), `anyhow` (app, examples), `tracing` + `tracing-subscriber` (logs; `RUST_LOG` filters), `insta` and `proptest` (tests). Add one to a crate with `name.workspace = true`.
- `crates/project/tests/document.rs` snapshots the demo project's JSON: a change there changes the saved file format.
- `deny.toml` bans fframes' `h264`/`h265` features (GPL) and checks licences, advisories and sources.

## CI

`.github/workflows/ci.yml` runs on every push:

- `quick` (Linux): `cargo fmt --check`, `rune pins check`, `cargo deny check`, clippy and tests for `project`, `library` and `xtask`.
- `macos-check`: clippy and tests for the workspace, plus a UI snapshot artifact.
- `macos-bundle`: `dist` build, packaged by `rune bundle` (ad-hoc signed unless the `APPLE_SIGN_IDENTITY` secret is set) and uploaded as an artifact for 14 days. Nothing is published: distribution is not decided.

## Architecture

```
crates/app      Rune window: header, sidebar, chat, preview, media, timeline
crates/render   Project -> fframes: PreviewEngine (live) and export (file)
crates/library  projects on disk: a folder each, with project.json, chat.json, assets/ and .cache/
crates/agent    runs the claude, codex and agy CLIs: arguments, event readers, process groups
crates/project  the document: plain serde data, edits and undo; no UI or fframes dependency
xtask           `cargo xtask` development tasks; never depends on the crates above
```

- `Project` is the source of truth, and every change to it is an `Edit` applied through `History`, which makes it undoable (`Studio::edit`). After each one `Studio::changed` gives the new `Arc<Project>` to the preview, the clip pictures, the timeline and the saver.
- The timeline draws the project's own clips; Rune's widget and `TimelineState` are not used, only its zoom and ruler maths. `project/arrange.rs` has the rules (group moves, trims, ripple, gaps) as pure functions: while a drag lasts, `Project::place` says where the clips would go, and the edits come when it ends. `app/timeline.rs` is zoom, scroll, selection and hit tests, `actions.rs` the commands and keys, `ui/timeline.rs` and `ui/toolbar.rs` the drawing.
- `pages.rs` says what is beside the sidebar: the editor or a page (`Studio::go`, `Studio::visit` for a project). `page_actions.rs` has what pages, the sidebar and the Command K list do; `Studio::page_key` takes keys before the editor does, so a page never lets Space or Delete reach the timeline. Pages share their parts in `ui/page.rs`.
- `shelf.rs` is how the person keeps projects: pins, folders, archive and order, all pure. It is a preference of this computer, not a file in the library; `Studio::arrange` changes and saves it.
- `finder.rs` looks for projects in a folder the person chooses and copies them with `Library::adopt`. It never looks elsewhere by itself, because macOS would ask for permission.
- `ui/later.rs` has Brand kits, Creative DNA, Inspirations and Publish. They are only drawn: their buttons are off and nothing typed there is kept.
- `pictures.rs` draws one picture per clip on a worker thread, keyed by `emotion_render::look`, and keeps the old one until the new one is ready.
- Documents from disk go through `Library::load`, which checks the version and `Project::check`. Raise `VERSION` in `project` when older code would misread a file.
- `saver.rs` writes projects and thumbnails on its own thread, half a second after the last edit and when the window closes. Call `Saver::flush` before anything else reads or moves a project's folder.
- Projects live in `~/Movies/Emotion Studio`; headless runs use a temporary folder. `EMOTION_STUDIO_LIBRARY` and `RUNE_PREFS_DIR` move both, so use them when testing in a real window (`--inspect-socket` with `rune inspect` drives one).
- fframes videos are compiled Rust types, so `Composition` is one generic `Video` that interprets a `Project` at runtime. `with_composition!` picks the instance for the project's aspect ratio; use it wherever a project is drawn. Preview and export both use it with the Skia Metal backend, so they show the same picture. New clip content is added to `Content` in `project` and drawn in `composition.rs`.
- Media files are `Project::assets`. `Library::import` copies a file into the project's `assets/`, named after its SHA-256, so the same file is there once; `emotion_project::Files` says where an asset, its light copy and its waveform are. `app/importer.rs` imports and reads waveforms on one thread and makes light copies on another; `media_actions.rs` turns assets into clips, and `Project::spot` finds the track. `RemoveAsset` leaves the file, so that undo works.
- Playback shows the light copy of a video (540p, all keyframes, at the project's fps, so the frames are the same ones); a frame that stands still is drawn again from the original 150 ms later (`Shown::sharp`). Export only reads originals. fframes ignores the rotation of phone videos: `probe.rs` reads it and `composition.rs` turns the picture.
- `render/sound.rs` mixes with fframes' `AudioMixer`, as the export does, and pushes to a `Speaker`, a trait that `app/speaker.rs` implements with Rune's `AudioOutput`. While there is sound, the picture follows what the speaker has played (`Clock::Sound`); without sound, or at other speeds, it follows time.
- The preview edits elements like the timeline edits clips. `app/canvas.rs` is hit tests, snapping and the drag, all pure; `canvas_actions.rs` applies it. While a drag or typing goes on, `Studio::try_out` shows a draft `Project` in the preview only, and one `Edit` comes at the end. `Frames::boxes` says where the clips are, read from the laid-out picture, so the UI never measures text. The engine sends boxes only while paused.
- `Edit::SetSize` moves everything by half the difference in size, so elements keep their place around the middle.
- `export` writes next to the output and renames at the end; `app/export.rs` runs it on its own thread. Keep it that way: a failed or cancelled export must not touch the user's file.
- Agents edit `project.json` in the project's folder, one process per turn. `app/watch.rs` reads it as it is saved; `emotion_library::review` refuses what breaks the rules of `project/review.rs`. `History::take` makes the whole turn one step. A document that ends wrong goes back to the agent twice, then the last good one is saved over it.
- `request.rs` is what a message says: words and the clips they point at (`Pick`), several requests to a turn. `Studio::request` takes the selection, the places and the playhead down when it is sent; never read them when a turn starts. `Timeline::selected` keeps the order of clicks, because the chat and the preview number the clips by it.
- `Canvas::asking` is the field beside the selected elements, `Chats::waiting` the requests gathered to go together. Messages still queued after a turn that failed go back there.
- While an agent works, `Studio::locked` refuses every other edit, and the preview only selects (`Studio::pick_canvas`). Check it in anything new that writes to the project or its folder.
- The app binary is also the agent's command: named `studio` it runs `check` and `still`, which with `--around CLIP` draws one clip close up (`app/tools.rs`). Agent sandboxes block the GPU, so `still` then asks the running app through `.cache/*.want`.
- `crates/library/project-template/AGENTS.md` describes the document for video editing agents. Update it with `Content`, `Clip` or the review. The app embeds these rules for every turn and provides the sole bundled skill via `studio skill fframes-video` even when a CLI cannot follow the project links.
- Never give an agent a mode that skips permission checks (a test looks for the flags). Claude may edit only the document and asks the person for the rest; Codex and Antigravity cannot ask, so their sandboxes refuse.
- `EMOTION_STUDIO_AGENTS` is a search path that replaces the person's, for tests with a stand-in CLI. Headless runs look for no agents without it. `cargo run -p emotion-agent --example agents` lists what is installed.
- `PreviewEngine` draws on its own thread and always takes the frame due now. Slow frames cause skips, not slowdown. It hands BGRA pixels to a Rune `NativeSurface`, which redraws without rebuilding the view.
- In `crates/app`, `layout.rs` is a pure function from window size and `Panels` (what the user folded or resized, saved with `rune::prefs`) to zone sizes; folding rules and their tests go there. `theme.rs` has the light and dark colours. `ui/mod.rs` places the zones, one file each in `ui/`; add new files to `patch` in `rune.toml`.
- Every icon is from Phosphor Icons 2.1.1: `ui/icons.rs` names them, and `icons::IN_CONTROLS` puts them into the kit's own controls. Do not use `rune_kit::glyphs` or draw paths. To add one, save its file from `@phosphor-icons/core` (`assets/regular/NAME.svg`, or `bold` and `fill` with that suffix) in `crates/app/assets/phosphor` and add a line.
- UI text is English, in sentence case. Keep button and suggestion texts short enough for the smallest window (860 × 560). Projects and chats may be in any language. `docs/ui-plan.md` has the plan for the five zones, phase by phase, and what is done.
- Keep Rune out of `project`, `library`, `render` and `agent`. Rune is young, and this boundary is what makes replacing it (GPUI is the fallback) affordable.

## Rune

- It is pre-release and has no tagged versions. Every Rune line in `Cargo.toml` and `.rune-pin.json` must use the same `rev`: bump with `cargo xtask bump-rune <rev>`, which runs `rune pins sync` and copies Rune's toolchain channel into `rust-toolchain.toml`. CI reads the rev from `.rune-pin.json`.
- Upstream does not take pull requests, only issues.
- Read the docs at the pinned revision: `crates/rune/README.md`.
- Pointer presses focus buttons by default, and Space then presses the button again. `ui::view` sets `keyboard_focus_only`, so shortcuts reach `Studio::on_key`.
- Do not use `truncate()` on text in clips: it lays the text out again at every zoom step. The clip cuts its name off instead.
- `rune inspect snap` does not overwrite files.
- `Dock` in `rune-kit` splits panes but has one panel per pane. Tabs like those in HyperFrames have to be built.

## fframes

Pinned to `1.5.1-rc.2` with the matching Skia renderer. Recheck when upgrading.

The [upstream Rust skill](.agents/skills/fframes-video/SKILL.md) and its five references come from [71b9259](https://github.com/dmtrKovalenko/fframes/tree/71b9259bdeb19c673afcd8266881d732e29ff6d9/skills/fframes-video). Keep that copy and its MIT license together. The root skill links into the project template. For editing videos through Chat, the JSON document contract in the template governs which operations are available.

- `render_frame` runs concurrently and must be pure: no I/O, no panics. Precompute into `self`.
- The frame size is a compile-time constant, hence `Composition<W, H>`. `scale_resolution` only scales it, so each aspect ratio needs its own instance. FPS is set at runtime with `override_fps`.
- fframes does not clean up its temporary files, and only checks `AbortSignal` while it draws, not while it joins the parts.
- The bundled font must have every Vietnamese letter; a test checks it.
- The Skia backend needs the `compile-time-svgtree` feature. With it, `Svgr::from(String)` makes a text node and does not parse markup. Build dynamic content from `svgr!` fragments and collect them.
- Shader layers draw only on Skia; the CPU backend skips them.
- Runtime media goes through `DynamicMediaProvider`. `include_media_dir!` embeds files at compile time.
- `fframes_native_player` cannot be embedded: it opens its own window and runs once per process.
- `h264` and `h265` link x264 and x265, which are GPL. Export uses `videotoolbox` instead.

## Not decided

Ask the owner before building on this:

- Windows and Linux support, and whether the app will be distributed.

Not built yet: no button adds new text or shapes (an agent can). What is behind the pages in `ui/later.rs`, and signing in to a workspace, needs a server or an account with others: ask first. Codex has not been run signed in. Sounds are decoded into memory as a whole (about 23 MB a minute).

## UI reference: HyperFrames Studio

The open-source editor is `packages/studio` in [heygen-com/hyperframes](https://github.com/heygen-com/hyperframes) (Apache-2.0, React). Its default layout is `[library | preview | inspector]` above a full-width timeline, with dockable, tabbed panels:

| Zone | Panels |
| --- | --- |
| Left | Compositions, Assets, Code, Catalog |
| Center | Preview, with Timeline below |
| Right | Design, Layers, Renders, Variables, Blur |

- The header has the project name, Capture (current frame), Inspector, a Window menu that reopens closed panels, Share and Export. Export opens the Renders panel.
- The timeline toolbar has snapping, ripple edit, split at playhead, audio meters, add beat, fit to width and zoom.
- `src/components/dock/panelRegistry.ts` and `dockLayout.ts` define the panels, default sizes and minimum sizes.

Some panels exist because HyperFrames compositions are HTML (Code, for example). Decide what each one means here before copying it. Do not reuse the HyperFrames name, logo or brand assets.
