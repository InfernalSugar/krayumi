#!/usr/bin/env bash
# The native app's Linux packages (the beta): an AppImage (it updates itself) and a .deb,
# named so they install beside the current app (`pencilpilot-beta`, app id
# app.pencilpilot.native). Signed for the updater when TAURI_SIGNING_PRIVATE_KEY is set (the
# same release key as the current app's; `tauri signer sign` writes each package's .sig).
#
#   apps/native/packaging/linux/package.sh <out-dir>
#
# Needs a release build first (`cargo build --release -p pencilpilot-native`), and
# appimagetool on PATH (or APPIMAGETOOL naming it); dpkg-deb for the .deb.
set -euo pipefail
root=$(cd "$(dirname "$0")/../../../.." && pwd)
here="$root/apps/native/packaging/linux"
out=$(mkdir -p "$1" && cd "$1" && pwd)
bin="$root/target/release/pencilpilot"
[ -x "$bin" ] || { echo "no release build at $bin"; exit 1; }
version=$("$bin" --version | awk '{print $NF}')
arch=$(uname -m)
icon="$root/apps/studio/src-tauri/icons/128x128@2x.png"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# ---- the AppImage ----
app="$work/AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/applications" "$app/usr/share/icons/hicolor/256x256/apps"
install -m 755 "$bin" "$app/usr/bin/pencilpilot-beta"
install -m 644 "$here/app.pencilpilot.native.desktop" "$app/usr/share/applications/"
install -m 644 "$here/app.pencilpilot.native.desktop" "$app/"
install -m 644 "$icon" "$app/usr/share/icons/hicolor/256x256/apps/app.pencilpilot.native.png"
install -m 644 "$icon" "$app/app.pencilpilot.native.png"
cat > "$app/AppRun" <<'RUN'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
exec "$here/usr/bin/pencilpilot-beta" "$@"
RUN
chmod 755 "$app/AppRun"
appimage="$out/PencilPilot-beta_${version}_${arch}.AppImage"
ARCH="$arch" "${APPIMAGETOOL:-appimagetool}" --no-appstream "$app" "$appimage" >/dev/null
chmod 755 "$appimage"

# ---- the .deb ----
case "$arch" in x86_64) debarch=amd64 ;; aarch64) debarch=arm64 ;; *) debarch=$arch ;; esac
deb="$work/deb"
mkdir -p "$deb/DEBIAN" "$deb/usr/bin" "$deb/usr/share/applications" \
  "$deb/usr/share/icons/hicolor/256x256/apps" "$deb/usr/share/doc/pencilpilot-beta"
install -m 755 "$bin" "$deb/usr/bin/pencilpilot-beta"
install -m 644 "$here/app.pencilpilot.native.desktop" "$deb/usr/share/applications/"
install -m 644 "$icon" "$deb/usr/share/icons/hicolor/256x256/apps/app.pencilpilot.native.png"
install -m 644 "$root/apps/native/licences/third-party.txt" "$deb/usr/share/doc/pencilpilot-beta/third-party.txt"
size=$(du -sk "$deb/usr" | cut -f1)
cat > "$deb/DEBIAN/control" <<CTRL
Package: pencilpilot-beta
Version: ${version}
Architecture: ${debarch}
Maintainer: PencilPilot
Installed-Size: ${size}
Depends: libc6 (>= 2.35), libasound2 | libasound2t64, libvulkan1, libwayland-client0
Recommends: ffmpeg
Section: graphics
Priority: optional
Homepage: https://pencilpilot.app
Description: Drawing and frame-by-frame animation (native beta)
 The native beta of PencilPilot. It installs beside the current app.
CTRL
dpkg-deb --root-owner-group --build "$deb" "$out/pencilpilot-beta_${version}_${debarch}.deb" >/dev/null

# ---- signed for the updater ----
if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
  for f in "$appimage"; do
    npx --yes @tauri-apps/cli@2 signer sign "$f" >/dev/null
  done
fi
(cd "$out" && ls -la)
