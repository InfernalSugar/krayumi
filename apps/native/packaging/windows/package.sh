#!/usr/bin/env bash
# The native beta for Windows: the .exe with its content packs and Rhubarb (lip-sync) staged
# beside it, a portable .zip of that, and the installer (NSIS). Run from Git Bash on Windows
# after `cargo build --release -p krayumi-native`.
#   apps/native/packaging/windows/package.sh <out dir>
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../../../.." && pwd)"
out="${1:?the folder for the packages}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
bin="$root/target/release/krayumi.exe"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/apps/native/Cargo.toml" | head -1)"
stage="$out/stage"
rm -rf "$stage"
mkdir -p "$stage"
cp "$bin" "$stage/krayumi.exe"
cp "$root/apps/native/packaging/icons/icon.ico" "$stage/icon.ico"
# the content packs, beside the app (`packs\`)
mkdir -p "$stage/packs"
for d in "$root"/content/packs/*/; do
  [ -f "$d/pack.json" ] && cp -a "$d" "$stage/packs/"
done
# Rhubarb, beside the app (`rhubarb\rhubarb.exe`)
rhubarb="$root/apps/studio/src-tauri/rhubarb"
if [ -f "$rhubarb/rhubarb.exe" ]; then
  cp -a "$rhubarb" "$stage/rhubarb"
else
  echo "no Rhubarb at $rhubarb: lip-sync won't be in this package"
fi
# FFmpeg (LGPL), fetched by apps/native/packaging/fetch-ffmpeg.sh: beside the app
# (`krayumi-ffmpeg.exe`, where it looks for it), with its licence
ffmpeg="$root/target/krayumi-ffmpeg"
if [ -f "$ffmpeg/krayumi-ffmpeg.exe" ]; then
  cp "$ffmpeg/krayumi-ffmpeg.exe" "$ffmpeg/krayumi-ffmpeg-LICENSE.txt" "$stage/"
else
  echo "no FFmpeg at $ffmpeg: video export needs one installed on the computer"
fi
# the licences the app shows (About › Licences reads them from the app itself)
[ -d "$root/apps/native/licences" ] && cp -a "$root/apps/native/licences" "$stage/licences"
# a portable copy
( cd "$stage" && 7z a -tzip "$out/Krayumi-beta_${version}_x64-portable.zip" . >/dev/null )
# the installer
makensis_exe="${MAKENSIS:-makensis}"
if ! command -v "$makensis_exe" >/dev/null 2>&1; then
  makensis_exe="/c/Program Files (x86)/NSIS/makensis.exe"
fi
"$makensis_exe" -V2 "-DVERSION=$version" "-DSRC=$(cygpath -w "$stage")" \
  "-DOUT=$(cygpath -w "$out/Krayumi-beta_${version}_x64-setup.exe")" "$(cygpath -w "$here/installer.nsi")"
rm -rf "$stage"
ls -la "$out"
