#!/usr/bin/env bash
# The PencilPilot → Krayumi rename (2026-11-30), as one repeatable step: run it at the
# root of any branch made before the rename and it renames that branch the same way.
# It is safe to run twice. A few old names are kept on purpose, because changing them
# would lose people's saved work or break links already shared (docs/REBRAND.md):
#   - the built-in brush ids pencilpilot-rough-pencil … pencilpilot-hair-strands
#     (saved in projects, favourites and My brushes)
#   - drawing together's wire and key strings (b"pencilpilot-share …", b"pencilpilot/share/1"),
#     which shared projects' ids and existing invites are made from
#   - the website's saved-history IndexedDB name ('pencilpilot')
#   - LEGACY_* constants that name the old folders and settings so they can be moved
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

git grep -I -l -i -E 'pencil[ _-]?pilot' -- . ':!tools/rebrand/rename.sh' ':!docs/REBRAND.md' \
    ':!tools/baseline/results' ':!tools/native-qa/evidence' \
  | while IFS= read -r f; do
  perl -0777 -i -pe '
    my @keep;
    my $hold = sub { push @keep, $_[0]; "\x{0}KEEP" . $#keep . "\x{0}" };
    s{pencilpilot-(?:rough-pencil|tie-down-pencil|clean-up-pen|mapping-pen|tone-line|cel-marker|soft-shade|hair-strands)\b}{$hold->($&)}ge;
    s{pencilpilot-share (?:project id|join v2|edit v1)|pencilpilot/share/1}{$hold->($&)}ge;
    s{(?:const DB = |indexedDB\.(?:open|deleteDatabase)\()\x27pencilpilot\x27}{$hold->($&)}ge;
    s{^.*\bLEGACY_[A-Z_]*\b.*$}{$hold->($&)}gme;
    s{pencilpilot\.app}{krayumi.com}g;
    s{PENCILPILOT}{KRAYUMI}g;
    s{Pencil ?Pilot}{Krayumi}g;
    s{pencil[ _-]pilot}{krayumi}gi;
    s{pencilpilot}{krayumi}gi;
    s{\x{0}KEEP(\d+)\x{0}}{$keep[$1]}g;
  ' "$f"
done

# Files and folders with the old name (the brush files keep theirs: see above)
git ls-files | grep -i pencilpilot | grep -v '^apps/web/static/brushes/pencilpilot-' \
  | while IFS= read -r f; do
  n=$(printf '%s' "$f" | sed -e 's/PENCILPILOT/KRAYUMI/g; s/PencilPilot/Krayumi/g; s/pencilpilot/krayumi/g')
  mkdir -p "$(dirname "$n")"
  git mv "$f" "$n"
done
# (the shorter name changes how some lines wrap)
cargo fmt --all
(cd apps/studio/src-tauri && cargo fmt)
for d in apps/web apps/studio packages/paint packages/ui; do (cd "$d" && npx prettier --write . >/dev/null); done
echo "renamed; left on purpose:"
git grep -I -n -i 'pencil[ _-]\?pilot' -- . ':!tools/rebrand/rename.sh' ':!docs/REBRAND.md' ':!apps/web/static/brushes/*.myb' | cut -c1-140 | head -60
