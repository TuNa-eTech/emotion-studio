# Development commands. Install: `brew install just`, then run `just` to list recipes.

set shell := ["bash", "-euo", "pipefail", "-c"]

# The Rune revision every Rune dependency is pinned to (see .rune-pin.json).
rune_rev := `sed -n 's/.*"rev": *"\([0-9a-f]\{40\}\)".*/\1/p' .rune-pin.json`

default:
    @just --list

# One-time setup: system libraries for fframes, the `rune` CLI at the pinned revision, dev tools.
setup:
    brew install pkg-config ffmpeg x264 x265 opus nasm ninja
    cargo install --locked --git https://github.com/anomalyco/rune --rev {{rune_rev}} rune-cli
    cargo install --locked cargo-nextest bacon cargo-insta cargo-deny
    rune doctor

# Optional: Dioxus CLI 0.7.10 turns `just dev` into live hot-patching instead of restart-on-save.
setup-hot:
    cargo install --locked dioxus-cli --version 0.7.10

# Run the app, patching or restarting it on save.
dev *args:
    cd crates/app && rune dev {{args}}

# Run the app as a release build (judge playback here only).
run *args:
    cargo run --release -p emotion-studio -- {{args}}

# Play 8 s, print dropped frames, quit.
playback:
    cargo run --release -p emotion-studio -- --playback-test

# Render the UI to out/app.png without opening a window.
snap scene="middle":
    cargo run -p emotion-studio -- --snap out/app.png --scene {{scene}}

# Frame times, export to out/demo.mp4, preview against export (needs ffmpeg).
measure:
    cargo run --release -p emotion-render --example measure

# Clippy, tests or document tests on every save, without running the app (see bacon.toml).
watch job="clippy":
    bacon {{job}}

# Review changed insta snapshots.
snapshots:
    cargo insta review

# Type-check everything, fast.
check:
    cargo check --workspace --all-targets

test *args:
    cargo nextest run --workspace {{args}}

fmt:
    cargo fmt --all

lint:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets -- -D warnings
    rune pins check
    cargo deny check

# What CI runs on every push.
ci: lint test

# Package Emotion Studio.app (.zip and .dmg) into dist/ with the same profile CI ships.
bundle:
    cargo build --profile dist -p emotion-studio
    rune bundle --manifest-path crates/app/Cargo.toml --bin-path target/dist/emotion-studio --out-dir dist

# Move every Rune dependency to a new revision, then match rust-toolchain.toml to Rune's.
bump-rune rev:
    rune pins sync --rev {{rev}}
    @echo "Now set rust-toolchain.toml to the channel in https://github.com/anomalyco/rune/blob/{{rev}}/rust-toolchain.toml"
