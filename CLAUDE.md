# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Emotion Studio is a desktop app for making videos, written in Rust. [fframes](https://github.com/dmtrKovalenko/fframes) renders and encodes, [Rune](https://github.com/anomalyco/rune) draws the UI, and the UI follows the HyperFrames desktop app. The code is a prototype that tests this combination; only macOS works so far.

## Commands

Only cargo is needed. One-command shortcuts are aliases in `.cargo/config.toml`; tasks with several steps are Rust in `xtask/` (`cargo xtask` lists them).

```sh
cargo xtask setup          # once: brew libraries, `rune` CLI at the pinned rev, nextest, bacon, insta, deny
cargo xtask dev            # `rune dev` in crates/app: hot-patch with dx 0.7.10 (`cargo xtask setup-hot`), else restart on save
cargo studio               # release build (`cargo studio -- --autoplay` starts playback)
cargo playback             # play 8 s in a window, print dropped frames, quit
cargo snap                 # render the UI to out/app.png without a window
bacon [test|document]      # re-run clippy or tests on save without launching the app
cargo xtask lint           # fmt --check, clippy -D warnings, rune pins check, cargo deny (`cargo lint` is clippy alone)
cargo xtask ci             # lint, then `cargo nextest run --workspace`
cargo insta review         # review changed snapshots
cargo measure              # frame times, export, preview against export (needs ffmpeg)
cargo xtask bundle         # dist profile + `rune bundle` -> dist/*.dmg, *.zip
```

- Judge playback in release builds only. `release` is incremental for fast local rebuilds; `dist` (thin LTO, one codegen unit, stripped) is for shipped builds and runs in CI.
- `rune dev` patches function bodies in the files listed in `crates/app/rune.toml`. Other edits rebuild and relaunch from `Studio::new`.
- Rune's headless flags (`--snap`, `--tree`, `--script`, `--list-scenes`) work in debug builds; release builds need `--features tooling`.
- `rust-toolchain.toml` pins the Rust version Rune uses. The first build downloads FFmpeg and Skia. fframes also needs the system packages listed in its README.

## Libraries

- Rune and `rune-kit` list their features by hand in the root `Cargo.toml` (no `default-features`): Rune's defaults add a web browser, PDF preview, spellcheck and other platforms; `rune-kit`'s add 80 syntax lexers and every studio widget. Turn a feature on there when a panel needs it.
- Look in Rune before adding a crate. `media` (on) has `NativeSurface`, `MultiTrackMixer` (audio playback), `ThumbnailStripPool` and `WaveformBuilder` (timeline strips), `probe_media` (import) and `ShuttleState` (JKL scrubbing). Rune also has `file_dialog`, `message_dialog`, `prefs` (settings as JSON), `native_menu`, `clipboard` and `task` (background work). `rune-kit` has `shell::Dock`/`SplitView`/`Sidebar`, `TabStrip`, `Table`, `Tree`, `Dialog`, `Menu`, `Toast` and the `sortable`, `chart` and `media-viewer` widgets.
- Shared crates are declared once in `[workspace.dependencies]`: `thiserror` (library errors), `anyhow` (app, examples), `tracing` + `tracing-subscriber` (logs; `RUST_LOG` filters), `insta` and `proptest` (tests). Add one to a crate with `name.workspace = true`.
- `crates/project/tests/document.rs` snapshots the demo project's JSON: a change there changes the saved file format.
- `deny.toml` bans fframes' `h264`/`h265` features (GPL) and checks licences, advisories and sources.

## CI

`.github/workflows/ci.yml` runs on every push:

- `quick` (Linux): `cargo fmt --check`, `rune pins check`, `cargo deny check`, clippy and tests for `project` and `xtask`.
- `macos-check`: clippy and tests for the workspace, plus a UI snapshot artifact.
- `macos-bundle`: `dist` build, packaged by `rune bundle` (ad-hoc signed unless the `APPLE_SIGN_IDENTITY` secret is set) and uploaded as an artifact for 14 days. Nothing is published: distribution is not decided.

## Architecture

```
crates/app      Rune window: header, sidebar, chat, preview, media, timeline
crates/render   Project -> fframes: PreviewEngine (live) and export (file)
crates/project  the document: plain serde data, no UI or fframes dependency
xtask           `cargo xtask` development tasks; never depends on the crates above
```

- `Project` is the source of truth. Rune's `TimelineState` is a mirror built from it. A finished clip drag arrives as `TimelineDragTransaction::Commit`, changes a copy of the project, and the new `Arc<Project>` goes to the preview.
- fframes videos are compiled Rust types, so `Composition` is one generic `Video` that interprets a `Project` at runtime. Preview and export both use it with the Skia Metal backend, so they show the same picture. New clip content is added to `Content` in `project` and drawn in `composition.rs`.
- `PreviewEngine` draws on its own thread and always takes the frame due now. Slow frames cause skips, not slowdown. It hands BGRA pixels to a Rune `NativeSurface`, which redraws without rebuilding the view.
- In `crates/app`, `layout.rs` is a pure function from window size and `Panels` (what the user folded or resized, saved with `rune::prefs`) to zone sizes; folding rules and their tests go there. `theme.rs` has the light and dark colours. `ui/mod.rs` places the zones, one file each in `ui/`; add new files to `patch` in `rune.toml`.
- UI text is Vietnamese. `docs/ui-plan.md` has the plan for the five zones, phase by phase, and what is done.
- Keep Rune out of `project` and `render`. Rune is young, and this boundary is what makes replacing it (GPUI is the fallback) affordable.

## Rune

- It is pre-release and has no tagged versions. Every Rune line in `Cargo.toml` and `.rune-pin.json` must use the same `rev`: bump with `cargo xtask bump-rune <rev>`, which runs `rune pins sync` and copies Rune's toolchain channel into `rust-toolchain.toml`. CI reads the rev from `.rune-pin.json`.
- Upstream does not take pull requests, only issues.
- Read the docs at the pinned revision: `crates/rune/README.md`, and `crates/rune-kit-core/src/timeline` for the timeline.
- Timeline tracks refuse overlapping clips unless `allow_overlap(true)` is set. A `Project` allows them.
- The timeline does not draw clip labels.
- The timeline replaces the alpha of `border_muted` and `border_strong`, so give it a kit where both are opaque (`ui/timeline.rs`).
- `Dock` in `rune-kit` splits panes but has one panel per pane. Tabs like those in HyperFrames have to be built.

## fframes

Read from the 1.5.0 source. Recheck when upgrading.

- `render_frame` runs concurrently and must be pure: no I/O, no panics. Precompute into `self`.
- The frame size is a compile-time constant, hence `Composition<W, H>`. `scale_resolution` only scales it, so each aspect ratio needs its own instance. FPS is set at runtime with `override_fps`.
- The Skia backend needs the `compile-time-svgtree` feature. With it, `Svgr::from(String)` makes a text node and does not parse markup. Build dynamic content from `svgr!` fragments and collect them.
- Shader layers draw only on Skia; the CPU backend skips them.
- Runtime media goes through `DynamicMediaProvider`. `include_media_dir!` embeds files at compile time.
- `fframes_native_player` cannot be embedded: it opens its own window and runs once per process.
- `h264` and `h265` link x264 and x265, which are GPL. Export uses `videotoolbox` instead.

## Not decided

Ask the owner before building on one of these:

- An AI agent chat beside the editor, as the HyperFrames desktop app has.
- Windows and Linux support, and whether the app will be distributed.

Not built yet: audio playback, undo, saving projects, importing media, and exporting from the app. The sidebar lists only the open project; the chat and media panels are empty states.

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
