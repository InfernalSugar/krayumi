#!/usr/bin/env bash
# The native app's third-party notices: every crate built into it (its normal dependencies on
# Linux), each licence's text after the crates under it, then the fonts it carries. Writes
# apps/native/licences/third-party.txt, which the About window shows and a test keeps current
# (`cargo test -p krayumi-native notices`). Needs cargo-about (`cargo install cargo-about`);
# it runs offline once the crates are downloaded.
#
#   tools/licences/notices.sh
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
here="$root/tools/licences"
out="$root/apps/native/licences/third-party.txt"
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
cargo about generate --offline -c "$here/about.toml" -m "$root/apps/native/Cargo.toml" \
  "$here/notices.hbs" -o "$tmp" 2>/dev/null
python3 -I - "$tmp" "$out" "$root/crates/ui/fonts" <<'PY'
import sys, textwrap, pathlib
src, out, fonts = sys.argv[1:]
lines = []
for line in open(src, encoding="utf-8").read().splitlines():
    # the app's own crates aren't third-party
    if line.startswith("- krayumi-"):
        continue
    line = line.replace("\t", "    ").rstrip()
    # (a crate's line stays whole: the About window and the test read them)
    if len(line) <= 96 or line.startswith("- "):
        lines.append(line)
        continue
    indent = len(line) - len(line.lstrip())
    lines.extend(textwrap.wrap(line, 96, subsequent_indent=" " * indent, break_on_hyphens=False))
for name, f in [("Bricolage Grotesque", "BricolageGrotesque-OFL.txt"), ("Inter", "Inter-OFL.txt")]:
    lines += ["", f"## The font {name} (OFL-1.1)", ""]
    for line in (pathlib.Path(fonts) / f).read_text(encoding="utf-8").splitlines():
        line = line.rstrip()
        lines.extend(textwrap.wrap(line, 96) or [""])
# OpenUSD's schema definitions, built into the openusd crate (TOST-1.0: Apache-2.0 but for
# its trademark section), with Pixar's notice
import glob, os
usd = sorted(glob.glob(os.path.expanduser(os.environ.get("CARGO_HOME", "~/.cargo")) + "/registry/src/*/openusd-*/third-party"))
if usd:
    lines += ["", "## OpenUSD schema definitions, in the crate openusd (TOST-1.0)", ""]
    for f in ["NOTICE.txt", "LICENSE"]:
        for line in (pathlib.Path(usd[-1]) / f).read_text(encoding="utf-8").splitlines():
            lines.extend(textwrap.wrap(line.rstrip(), 96) or [""])
# the stand-in fonts PDFs without their own fonts are drawn with (Foxit's, from PDFium, in the
# crate hayro-font: BSD-3-Clause)
foxit = sorted(glob.glob(os.path.expanduser(os.environ.get("CARGO_HOME", "~/.cargo")) + "/registry/src/*/hayro-font-*/assets/LICENSE_FOXIT"))
if foxit:
    lines += ["", "## The Foxit fonts, in the crate hayro-font (BSD-3-Clause)", ""]
    for line in pathlib.Path(foxit[-1]).read_text(encoding="utf-8").splitlines():
        line = line.rstrip()
        line = line[3:] if line.startswith("// ") else line.lstrip("/")
        lines.extend(textwrap.wrap(line, 96) or [""])
# whisper.cpp and ggml (voice commands, S15-T18), built into the crate whisper-rs-sys (MIT)
wcpp = sorted(glob.glob(os.path.expanduser(os.environ.get("CARGO_HOME", "~/.cargo")) + "/registry/src/*/whisper-rs-sys-*/whisper.cpp/LICENSE"))
if wcpp:
    lines += ["", "## whisper.cpp and ggml, in the crate whisper-rs-sys (MIT)", ""]
    for line in pathlib.Path(wcpp[-1]).read_text(encoding="utf-8").splitlines():
        lines.extend(textwrap.wrap(line.rstrip(), 96) or [""])
# source code ported into the app's own files (its notice kept there too)
lines += ["", "## Code ported from ProCraft (MIT OR Apache-2.0)", "",
    "QuickShape's fitting (apps/native/src/shell/engine/quickshape.rs and shape_curves.rs),",
    "colour balance (crates/brush/src/adjust.rs), symmetry's copies (crates/brush/src/lib.rs)",
    "and the .procreate writer (crates/export/src/procreate_write.rs) are ported from ProCraft,",
    "https://github.com/bearcraft-studios/procraft, used here under the MIT licence:", "",
    "Copyright (c) 2026 ArtCraft Team and the ProCraft contributors.", "",
    "Permission is hereby granted, free of charge, to any person obtaining a copy of this software",
    "and associated documentation files (the \"Software\"), to deal in the Software without",
    "restriction, including without limitation the rights to use, copy, modify, merge, publish,",
    "distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the",
    "Software is furnished to do so, subject to the following conditions:", "",
    "The above copyright notice and this permission notice shall be included in all copies or",
    "substantial portions of the Software.", "",
    "THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,",
    "INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR",
    "PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR",
    "ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE,",
    "ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE",
    "SOFTWARE."]
# programs the packages carry beside the app
lines += ["", "## Programs carried with it", "",
    "Rhubarb Lip Sync 1.14 (MIT; https://github.com/DanielSWolf/rhubarb-lip-sync), for",
    "lip-sync: its licence and those of the parts it's built with are beside it, in",
    "lib/krayumi/rhubarb/LICENSE.md.", "",
    "FFmpeg 9.0.2 (LGPL-3.0-or-later; https://ffmpeg.org), for video export, video",
    "references and the pencil test: a separate program beside the app (krayumi-ffmpeg),",
    "not linked into it. It's BtbN's LGPL build (https://github.com/BtbN/FFmpeg-Builds,",
    "release autobuild-2026-10-31-12-59, ffmpeg-n9.0.2-39-g7adfbe40dc); its source code and",
    "build scripts are there, and its licence text is beside it (krayumi-ffmpeg-LICENSE.txt).",
    "You can replace it with your own FFmpeg: put it in its place, or name it in KRAYUMI_FFMPEG.",
    "An FFmpeg installed on the computer is used before it."]
# (blank runs of more than one line: one)
text, blank = [], False
for line in lines:
    if not line and blank:
        continue
    blank = not line
    text.append(line)
open(out, "w", encoding="utf-8").write("\n".join(text).strip() + "\n")
PY
echo "$out: $(grep -c '^- ' "$out") crates"
