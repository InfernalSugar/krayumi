#!/usr/bin/env bash
# CI's game export check, Godot half: sample exports written by the app's own code, opened
# in Godot 4 (headless), each animation's frame count and frame size compared with what
# the app made. Needs GODOT (the editor binary) and the samples in $1.
set -euo pipefail
out="$1"
here="$(cd "$(dirname "$0")" && pwd)"
cp "$here/check.gd" "$out/check.gd"
printf 'config_version=5\n\n[application]\n\nconfig/name="krayumi-check"\n' > "$out/project.godot"
"$GODOT" --headless --path "$out" --import >/dev/null 2>&1 || true
got="$("$GODOT" --headless --path "$out" --script res://check.gd 2>&1 | grep '^anim \|LOAD FAILED' || true)"
echo "$got"
read -r fw fh < <(head -1 "$out/expected.txt")
tail -n +2 "$out/expected.txt" | while read -r line; do
  name="${line% *}"; frames="${line##* }"
  echo "$got" | grep -qF "anim $name frames $frames " || { echo "missing: $name with $frames frames"; exit 1; }
done
echo "$got" | grep -q "size ${fw}x${fh}" || { echo "frames aren't ${fw}x${fh}"; exit 1; }
echo "Godot opened every animation"
