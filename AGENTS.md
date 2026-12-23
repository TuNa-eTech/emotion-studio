# Emotion Studio

Rust video editor for macOS. Use Rune for UI and fframes for rendering.
See [README.md](README.md) for setup and `cargo xtask` for commands.
For UI reference, see `.reference-source/`.

<!-- trail:start -->
## Find the relevant code

- Start with `trail ask "<task>" --source` before searching or opening source.
  Use `trail grep` for exhaustive matches and `trail callers <symbol> --depth all`
  before changing shared behavior. Read truncated spans at the reported lines.
- Check relevant learnings. Record non-obvious decisions and rejected approaches
  with `trail note`. Run `trail build` after large changes and `trail check` before
  committing or opening a PR.
<!-- trail:end -->

## Make and verify changes

- Define observable acceptance criteria and check the affected rules in
  `docs/product/rules.md`. For bugs, reproduce the failure and retain a regression test.
- Follow `docs/verification.md`. Check `cargo xtask verify --plan`, then run
  `cargo xtask verify`. Include committed changes with `--base <revision>`.
  If this checkout lacks `verify`, use focused Cargo tests and `cargo xtask lint`.
  Report results and any gaps.
- Use temporary projects for testing. For windowed runs, isolate both
  `EMOTION_STUDIO_LIBRARY` and `RUNE_PREFS_DIR`. Build distribution packages in CI.

## Protect projects and users

- Apply project changes through `Edit` and `History`. Commit a drag or typing
  session as one undo step. Respect locked tracks and `Studio::locked`.
- Flush `Saver` before moving or rereading a project. Preserve assets needed for undo.
  Stage exports beside the destination and replace it only after success.
- For document changes, check backward compatibility and update
  `crates/library/project-template/AGENTS.md`. Bump `VERSION` if older readers
  would misinterpret the data.
- Capture selections and playhead positions when sending a message. Project trust
  only controls Studio's send approval. Never bypass CLI permission checks.
- Keep keys out of prompts, logs and fixtures. Simulate paid providers in tests.
  Never automatically retry a request that may already have been billed.

## UI and rendering

- Use `rune-kit` components and the app's existing styles by default. Build a
  custom control only when the kit cannot support the required interaction.
- Keep Rune in `crates/app`. Update its revision and toolchain together with
  `cargo xtask bump-rune <rev>`. Use Cargo aliases for shortcuts and `xtask`
  for multi-step commands.
- Use Phosphor icons and English sentence case. Check the smallest window
  (860 × 560), keyboard focus and scrolling. Clip timeline labels without
  recalculating ellipses on zoom.
- Share composition logic between preview and export. Play proxies, use originals
  for sharp frames and export, and keep `render_frame` pure and safe for concurrent calls.
  Use VideoToolbox for export. Keep GPL encoder features disabled.
