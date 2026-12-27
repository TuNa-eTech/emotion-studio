#!/usr/bin/env bash
set -euo pipefail
name="Emotion-Studio-$VERSION-$PLATFORM"
mkdir -p packages
case "$PLATFORM" in
  macos-arm64|macos-x64)
    arch=arm64
    if [[ "$PLATFORM" == macos-x64 ]]; then arch=x86_64; fi
    test "$(uname -m)" = "$arch"
    # Apple lipo consumes every argument after -verify_arch as an architecture.
    lipo target/dist/emotion-studio -verify_arch "$arch"
    rune bundle --format app \
      --manifest-path crates/app/Cargo.toml --bin-path target/dist/emotion-studio \
      --build-version "$GITHUB_RUN_NUMBER" --out-dir dist
    bash .github/release/macos/install-image.sh "packages/$name.dmg" "$arch"
    ;;
  windows-x64)
    mkdir "$name"
    ffmpeg=$(cygpath -u "$FFMPEG_DIR")
    cp -R crates/app/assets/licenses "$name/"
    cp "$ffmpeg"/bin/*.dll target/dist/emotion-studio.exe "$name/"
    cp "$ffmpeg"/{LICENSE*,FFmpeg-build.txt} "$name/licenses/"
    # Check the staged executable and then exercise the installed copy.
    PATH="/c/Windows/System32:/c/Windows" "./$name/emotion-studio.exe" --version | grep -F "$VERSION"
    pwsh -NoProfile -File .github/release/windows/setup.ps1
    ;;
  linux-x64)
    mkdir "$name"
    cp -R crates/app/assets/licenses "$name/"
    cp target/dist/emotion-studio "$name/"
    ldd "$name/emotion-studio" | tee "$RUNNER_TEMP/libraries"
    if grep -F 'not found' "$RUNNER_TEMP/libraries"; then exit 1; fi
    "./$name/emotion-studio" --version | grep -F "$VERSION"
    tar -czf "packages/$name.tar.gz" "$name"
    tar -tzf "packages/$name.tar.gz"
    ;;
  *) exit 1 ;;
esac
