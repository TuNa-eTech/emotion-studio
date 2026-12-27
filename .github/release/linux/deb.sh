#!/usr/bin/env bash
set -euo pipefail

# The smoke test changes the system package database. Only use a fresh hosted VM.
if [[ ${GITHUB_ACTIONS:-} != true || ${RUNNER_ENVIRONMENT:-} != github-hosted ||
      ${PLATFORM:-} != linux-x64 || $(dpkg --print-architecture) != amd64 ]]; then
  echo 'Build and test the Debian package on a GitHub-hosted x64 Linux runner.' >&2
  exit 1
fi
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
name="Emotion-Studio-$VERSION-$PLATFORM"
deb="$PWD/packages/$name.deb"
root=$(mktemp -d "$RUNNER_TEMP/deb.XXXXXXXX")
id=com.etech.emotionstudio
bin=/usr/bin/emotion-studio
menu="/usr/share/applications/$id.desktop"
icon="/usr/share/icons/hicolor/scalable/apps/$id.svg"
docs=/usr/share/doc/emotion-studio
if dpkg-query -W emotion-studio &>/dev/null || [[ -e $bin || -e $menu || -e $icon || -e $docs ]]; then
  echo 'Refusing to replace an existing installation.' >&2
  exit 1
fi

# Only package system files. No maintainer scripts touch the home directory.
umask 022
chmod 755 "$root"
install -Dm755 "$name/emotion-studio" "$root$bin"
install -Dm644 crates/app/assets/brand/emotion-studio-transparent.svg "$root$icon"
install -d "$root$docs" "$root/DEBIAN" "$(dirname "$root$menu")"
install -m644 "$name"/licenses/* "$root$docs/"
cat > "$root$menu" <<EOF
[Desktop Entry]
Type=Application
Name=Emotion Studio
GenericName=Video Editor
Comment=Edit video, audio and images on a timeline
Exec=$bin
Icon=$id
Terminal=false
Categories=AudioVideo;Video;AudioVideoEditing;
EOF
desktop-file-validate "$root$menu"

# Rune loads the window system, graphics, audio and playback backends at runtime.
# ldd alone only finds the C/C++ runtime in this build.
cat > "$root/DEBIAN/control" <<EOF
Package: emotion-studio
Version: $VERSION
Architecture: amd64
Section: video
Priority: optional
Maintainer: Emotion Studio <70469740+TuNa-eTech@users.noreply.github.com>
Homepage: https://emotionstudio.dev/
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6 (>= 2.39), libgcc-s1, libstdc++6, libfontconfig1, libfreetype6,
 libwayland-client0, libx11-6, libxcb1, libxkbcommon0, libxkbcommon-x11-0,
 libvulkan1, libasound2t64, libpulse0, libdbus-1-3, xdg-utils, libglib2.0-bin,
 libgstreamer1.0-0, libgstreamer-plugins-base1.0-0, gstreamer1.0-plugins-base,
 gstreamer1.0-plugins-good, gstreamer1.0-plugins-bad, gstreamer1.0-libav
Recommends: mesa-vulkan-drivers | vulkan-icd, ffmpeg
Description: Desktop video editor for Ubuntu
 Edit clips on a timeline, mix audio and export MP4 video.
EOF
dpkg-deb --root-owner-group --build "$root" "$deb"

check_install() {
  desktop-file-validate "$menu"
  cmp "$root$icon" "$icon"
  cmp "$root$docs/webpki-roots.txt" "$docs/webpki-roots.txt"
  "$bin" --version | grep -Fx "emotion-studio $VERSION"
}
sudo apt-get -y --no-remove install "$deb"
check_install
sudo apt-get -y --no-remove --reinstall install "$deb"
check_install
sudo dpkg --remove emotion-studio
[[ ! -e $bin && ! -e $menu && ! -e $icon && ! -e $docs ]]
