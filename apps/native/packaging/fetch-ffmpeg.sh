#!/usr/bin/env bash
# The FFmpeg the native app's packages carry beside it (`krayumi-ffmpeg`), for video export,
# video references and the pencil test on a computer with no FFmpeg of its own. An LGPL build
# (no GPL parts: no x264; MP4 goes through Windows' own H.264 encoder), a separate program,
# never linked into the app. Fetched for this machine (Linux x86_64 or Windows x64), checked
# against a pinned SHA-256, and put with its licence text in target/krayumi-ffmpeg/:
#   krayumi-ffmpeg[.exe]  krayumi-ffmpeg-LICENSE.txt
# which the Linux and Windows package.sh put beside the app.
#
# To update: pick a newer month-end release of BtbN/FFmpeg-Builds (those are kept), change
# the tag, names and hashes below, and the version in tools/licences/notices.sh, the notices
# (apps/native/licences/third-party.txt) and docs/app/LICENCES.md.
#
#   apps/native/packaging/fetch-ffmpeg.sh
set -euo pipefail
root=$(cd "$(dirname "$0")/../../.." && pwd)
out="$root/target/krayumi-ffmpeg"
tag=autobuild-2026-10-31-12-59
base="https://github.com/BtbN/FFmpeg-Builds/releases/download/$tag"
case "$(uname -s)" in
  Linux)
    name=ffmpeg-n9.0.2-39-g7adfbe40dc-linux64-lgpl-9.0.tar.xz
    sha=6046d6731b26f58887e953561551d254a6eec9fbca4100dfeab56e19af8328d5
    exe=ffmpeg
    dest=krayumi-ffmpeg
    ;;
  MINGW* | MSYS* | CYGWIN*)
    name=ffmpeg-n9.0.2-39-g7adfbe40dc-win64-lgpl-9.0.zip
    sha=9d37c564e0d01c18cde184a079fa6ef04d7d2783ada41da81d04165cc8f1a650
    exe=ffmpeg.exe
    dest=krayumi-ffmpeg.exe
    ;;
  *)
    echo "no FFmpeg build is pinned for $(uname -s)"
    exit 1
    ;;
esac
if [ -f "$out/$dest" ] && [ -f "$out/krayumi-ffmpeg-LICENSE.txt" ]; then
  echo "$out/$dest is already here"
  exit 0
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
echo "fetching $base/$name"
curl -fsSL --retry 3 -o "$work/$name" "$base/$name"
echo "$sha  $work/$name" | sha256sum -c -
case "$name" in
  *.zip) (cd "$work" && 7z x -y "$name" >/dev/null) ;;
  *) tar -xf "$work/$name" -C "$work" ;;
esac
dir="$work/${name%.tar.xz}"
dir="${dir%.zip}"
[ -f "$dir/bin/$exe" ] || { echo "no bin/$exe in $name"; exit 1; }
mkdir -p "$out"
cp "$dir/bin/$exe" "$out/$dest"
chmod 755 "$out/$dest"
cp "$dir/LICENSE.txt" "$out/krayumi-ffmpeg-LICENSE.txt"
# (an LGPL build: said so, or it isn't shipped)
"$out/$dest" -hide_banner -L 2>/dev/null | grep -q "GNU Lesser General Public License" \
  || { echo "$name isn't an LGPL build"; rm -rf "$out"; exit 1; }
echo "FFmpeg → $out/$dest"
