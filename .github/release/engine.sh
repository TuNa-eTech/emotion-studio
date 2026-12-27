#!/usr/bin/env bash
# Packs the engine that compiles Rust scenes. Source it before building the app, which then
# accepts only this file.
set -euo pipefail
engine="Emotion-Studio-Engine-$VERSION-$PLATFORM.tar.xz"
mkdir -p packages
cargo run --locked -p xtask -- engine
# Without the ._ files that Apple's tar adds.
COPYFILE_DISABLE=1 tar -C target/engine -cf - . | xz -T0 -6 > "packages/$engine"
EMOTION_STUDIO_ENGINE_SHA256=$(shasum -a 256 "packages/$engine" | cut -d ' ' -f 1)
EMOTION_STUDIO_ENGINE_BYTES=$(wc -c < "packages/$engine" | tr -d ' ')
export EMOTION_STUDIO_ENGINE_SHA256 EMOTION_STUDIO_ENGINE_BYTES
# What the app does with it, in a path with a space, as where the app keeps it.
unpacked="${RUNNER_TEMP:?}/scene engine"
mkdir "$unpacked"
/usr/bin/tar -xJf "packages/$engine" -C "$unpacked"
export EMOTION_STUDIO_ENGINE="$unpacked"
# Use the engine profile. Dist's thin LTO drops the compiler runtime needed by
# VideoToolbox in this integration test (the app links that runtime in build.rs).
# Hosted Intel VMs lack a hardware encoder. Keep the full export and decode
# test there using the software backend. The app build still uses VideoToolbox.
if [[ "$PLATFORM" == macos-x64 ]]; then
  cargo test --locked --release -p emotion-render --features software-renderer --test scenes -- --ignored
else
  cargo test --locked --release -p emotion-render --test scenes -- --ignored
fi
unset EMOTION_STUDIO_ENGINE
echo "Scene engine: $((EMOTION_STUDIO_ENGINE_BYTES / 1000000)) MB" >> "$GITHUB_STEP_SUMMARY"
