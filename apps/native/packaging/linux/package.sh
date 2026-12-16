#!/usr/bin/env bash
# The native app's Linux packages (the beta): an AppImage (it updates itself) and a .deb,
# named so they install beside the current app (`krayumi-beta`, app id
# app.krayumi.native). Signed for the updater when TAURI_SIGNING_PRIVATE_KEY is set (the
# same release key as the current app's; `tauri signer sign` writes each package's .sig).
#
#   apps/native/packaging/linux/package.sh <out-dir>
#
# Needs a release build first (`cargo build --release -p krayumi-native`), and
# appimagetool on PATH (or APPIMAGETOOL naming it); dpkg-deb for the .deb.
set -euo pipefail
root=$(cd "$(dirname "$0")/../../../.." && pwd)
here="$root/apps/native/packaging/linux"
out=$(mkdir -p "$1" && cd "$1" && pwd)
bin="$root/target/release/krayumi"
[ -x "$bin" ] || { echo "no release build at $bin"; exit 1; }
version=$("$bin" --version | awk '{print $NF}')
arch=$(uname -m)
icon="$root/apps/native/packaging/icons/icon-256.png"
# Rhubarb (lip-sync), fetched by apps/studio/scripts/fetch-rhubarb.mjs: it goes beside the
# app in lib/krayumi/rhubarb (with its speech models and its licence)
rhubarb="$root/apps/studio/src-tauri/rhubarb"
# FFmpeg (LGPL), fetched by apps/native/packaging/fetch-ffmpeg.sh: beside the app in the
# AppImage (usr/bin/krayumi-ffmpeg, where the app looks for it), with its licence
ffmpeg="$root/target/krayumi-ffmpeg"
put_ffmpeg() {
  if [ -x "$ffmpeg/krayumi-ffmpeg" ]; then
    install -m 755 "$ffmpeg/krayumi-ffmpeg" "$1/bin/krayumi-ffmpeg"
    install -m 644 "$ffmpeg/krayumi-ffmpeg-LICENSE.txt" "$1/bin/krayumi-ffmpeg-LICENSE.txt"
  else
    echo "no FFmpeg at $ffmpeg: video export needs one installed on the computer"
  fi
}
# the free content packs (content/packs): beside the app in lib/krayumi/packs
put_packs() {
  mkdir -p "$1/lib/krayumi/packs"
  for d in "$root"/content/packs/*/; do
    [ -f "$d/pack.json" ] && cp -a "$d" "$1/lib/krayumi/packs/"
  done
  return 0
}
put_rhubarb() {
  if [ -x "$rhubarb/rhubarb" ]; then
    mkdir -p "$1/lib/krayumi"
    cp -a "$rhubarb" "$1/lib/krayumi/rhubarb"
  else
    echo "no Rhubarb at $rhubarb: lip-sync won't be in this package"
  fi
}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# ---- the AppImage ----
app="$work/AppDir"
mkdir -p "$app/usr/bin" "$app/usr/share/applications" "$app/usr/share/icons/hicolor/256x256/apps"
install -m 755 "$bin" "$app/usr/bin/krayumi-beta"
install -m 644 "$here/app.krayumi.native.desktop" "$app/usr/share/applications/"
install -m 644 "$here/app.krayumi.native.desktop" "$app/"
install -m 644 "$icon" "$app/usr/share/icons/hicolor/256x256/apps/app.krayumi.native.png"
install -m 644 "$icon" "$app/app.krayumi.native.png"
put_rhubarb "$app/usr"
put_packs "$app/usr"
put_ffmpeg "$app/usr"
cat > "$app/AppRun" <<'RUN'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
exec "$here/usr/bin/krayumi-beta" "$@"
RUN
chmod 755 "$app/AppRun"
appimage="$out/Krayumi-beta_${version}_${arch}.AppImage"
ARCH="$arch" "${APPIMAGETOOL:-appimagetool}" --no-appstream "$app" "$appimage" >/dev/null
chmod 755 "$appimage"

# ---- the .deb ----
case "$arch" in x86_64) debarch=amd64 ;; aarch64) debarch=arm64 ;; *) debarch=$arch ;; esac
deb="$work/deb"
mkdir -p "$deb/DEBIAN" "$deb/usr/bin" "$deb/usr/share/applications" \
  "$deb/usr/share/icons/hicolor/256x256/apps" "$deb/usr/share/doc/krayumi-beta"
install -m 755 "$bin" "$deb/usr/bin/krayumi-beta"
install -m 644 "$here/app.krayumi.native.desktop" "$deb/usr/share/applications/"
install -m 644 "$icon" "$deb/usr/share/icons/hicolor/256x256/apps/app.krayumi.native.png"
install -m 644 "$root/apps/native/licences/third-party.txt" "$deb/usr/share/doc/krayumi-beta/third-party.txt"
put_rhubarb "$deb/usr"
put_packs "$deb/usr"
size=$(du -sk "$deb/usr" | cut -f1)
cat > "$deb/DEBIAN/control" <<CTRL
Package: krayumi-beta
Version: ${version}
Architecture: ${debarch}
Maintainer: Krayumi
Installed-Size: ${size}
Depends: libc6 (>= 2.35), libasound2 | libasound2t64, libvulkan1, libwayland-client0
Recommends: ffmpeg
Section: graphics
Priority: optional
Homepage: https://krayumi.com
Description: Drawing and frame-by-frame animation (native beta)
 The native beta of Krayumi. It installs beside the current app.
CTRL
dpkg-deb --root-owner-group --build "$deb" "$out/krayumi-beta_${version}_${debarch}.deb" >/dev/null

# ---- signed for the updater ----
if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
  for f in "$appimage"; do
    npx --yes @tauri-apps/cli@2 signer sign "$f" >/dev/null
  done
fi
(cd "$out" && ls -la)
