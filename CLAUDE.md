# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Emotion Studio is a desktop app for making videos, written in Rust. [fframes](https://github.com/dmtrKovalenko/fframes) renders and encodes, [Rune](https://github.com/anomalyco/rune) draws the UI, and the UI follows the HyperFrames desktop app. The code is a prototype that tests this combination; only macOS works so far.

## Commands

```sh
cargo run --release -p emotion-studio                 # open the app (--autoplay starts playback)
cargo run --release -p emotion-studio -- --playback-test  # play 8 s in a window, print dropped frames, quit
cargo test -p emotion-project                         # one crate; add a test name to run one test
cargo clippy -p emotion-studio --all-targets -- -D warnings
cargo run --release -p emotion-render --example measure   # frame times, export, preview against export
```

- `measure` writes `out/demo.mp4` and needs the `ffmpeg` command.
- Judge playback in release builds only.
- Check the UI without opening a window: `cargo run -p emotion-studio -- --snap out/app.png --scene middle`. Rune's other headless flags (`--tree`, `--script`, `--list-scenes`) work too. Release builds need `--features tooling` for them.
- `rust-toolchain.toml` pins the Rust version Rune uses. The first build downloads FFmpeg and Skia. fframes also needs the system packages listed in its README.

## Architecture

```
crates/app      Rune window: preview, transport bar, timeline
crates/render   Project -> fframes: PreviewEngine (live) and export (file)
crates/project  the document: plain serde data, no UI or fframes dependency
```

- `Project` is the source of truth. Rune's `TimelineState` is a mirror built from it. A finished clip drag arrives as `TimelineDragTransaction::Commit`, changes a copy of the project, and the new `Arc<Project>` goes to the preview.
- fframes videos are compiled Rust types, so `Composition` is one generic `Video` that interprets a `Project` at runtime. Preview and export both use it with the Skia Metal backend, so they show the same picture. New clip content is added to `Content` in `project` and drawn in `composition.rs`.
- `PreviewEngine` draws on its own thread and always takes the frame due now. Slow frames cause skips, not slowdown. It hands BGRA pixels to a Rune `NativeSurface`, which redraws without rebuilding the view.
- Keep Rune out of `project` and `render`. Rune is young, and this boundary is what makes replacing it (GPUI is the fallback) affordable.

## Rune

- It is pre-release and has no tagged versions. Every Rune line in `Cargo.toml` must use the same `rev`. When bumping it, also match `rust-toolchain.toml` to Rune's own.
- Upstream does not take pull requests, only issues.
- Read the docs at the pinned revision: `crates/rune/README.md`, and `crates/rune-kit-core/src/timeline` for the timeline.
- Timeline tracks refuse overlapping clips unless `allow_overlap(true)` is set. A `Project` allows them.
- The timeline does not draw clip labels.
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

Not built yet: audio playback, undo, saving projects, importing media, and every panel except preview and timeline.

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
