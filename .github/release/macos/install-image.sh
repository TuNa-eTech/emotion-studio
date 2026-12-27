#!/usr/bin/env bash
set -euo pipefail
image=$1
arch=$2
here=$(dirname "$0")
work=$(mktemp -d "$RUNNER_TEMP/installer.XXXXXXXX")
python3 -m venv "$work/venv"
python="$work/venv/bin/python"
"$python" -m pip install --disable-pip-version-check --only-binary=:all: --require-hashes -r "$here/requirements.txt"
swift "$here/background.swift" "$work"
"$python" "$here/layout.py" "$image" "$work/install.png"

# Simulate the drag into a clean folder. Test what a user actually receives.
hdiutil verify "$image"
mkdir "$work/disk"
hdiutil attach -readonly -nobrowse -mountpoint "$work/disk" "$image"
trap 'hdiutil detach "$work/disk"' EXIT
"$python" "$here/layout.py" --check "$work/disk"
app="$work/Emotion Studio.app"
ditto "$work/disk/Emotion Studio.app" "$app"
hdiutil detach "$work/disk"
trap - EXIT
codesign --verify --deep --strict "$app"
plist="$app/Contents/Info.plist"
test "$(plutil -extract CFBundleShortVersionString raw "$plist")" = "$VERSION"
test "$(plutil -extract CFBundleIdentifier raw "$plist")" = com.etech.emotionstudio
test "$(plutil -extract CFBundleURLTypes.0.CFBundleURLSchemes.0 raw "$plist")" = emotionstudio
cmp "$app/Contents/Resources/licenses/webpki-roots.txt" crates/app/assets/licenses/webpki-roots.txt
bin="$app/Contents/MacOS/emotion-studio"
lipo "$bin" -verify_arch "$arch"
"$bin" --version | grep -Fx "emotion-studio $VERSION"
