#!/usr/bin/env python3
"""Phase 7 batch 6 QA: guides and drawing assist a project the native app saved
(`b6_engine_qa`'s `guides_and_assist_are_saved_and_open_again`: an isometric grid, 3-point
perspective with a moved point, a ruler, radial symmetry of 8 about a moved centre, the
spiral composition guide flipped, moved and sized, assist on the Clean layer) opened in the
REAL current app, a layer's eye toggled (so it saves), saved by it; both files' `extra.guides`
and `extra.assistLayers` (by layer name) compared. The current app's save is then opened by
the native app (`PP_B6_STUDIO_SAVED` for the same test).

    PP_STUDIO=…/pencilpilot-studio python3 -I tools/native-qa/b6_studio.py <native.ppstudio> <out-dir>

Everything on a headless mutter on its own D-Bus session (phase6.py's), nothing on a real
screen, no sound, no relay.
"""

import json
import os
import shutil
import sys
import time
import zipfile

HERE = os.path.dirname(os.path.realpath(__file__))
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)

import phase6  # noqa: E402
from b5_studio import diff  # noqa: E402


def view(path):
    with zipfile.ZipFile(path) as z:
        m = json.loads(z.read("manifest.json"))
    names = {l["id"]: l["name"] for l in m["layers"]}
    ex = m.get("extra") or {}
    return {"guides": ex.get("guides"), "assist": sorted(names.get(i, i) for i in ex.get("assistLayers") or [])}


def close(a, b):
    """numbers to 1e-3 (the native app keeps f32)"""
    if isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool):
        return abs(a - b) <= 1e-3 * max(1, abs(a), abs(b))
    return False


def main():
    src, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    s = phase6.Studio(os.environ["PP_STUDIO"], out, "b6", project=src, size="1920x1080")
    res = {"native_file": src}
    try:
        s.open(600)
        time.sleep(1.0)
        click = ("const b = [...document.querySelectorAll('button')].find((x) => x.getAttribute('aria-label') === arguments[0]);"
                 " b?.click(); return !!b;")
        if not s.js(click, "Hide Rough"):
            raise RuntimeError("no eye button for Rough")
        time.sleep(0.3)
        s.js(click, "Show Rough")
        time.sleep(0.5)
        saved = s.save()
        keep = os.path.join(out, "b6-studio.saved.ppstudio")
        shutil.copy(saved, keep)
        res["studio_file"] = keep
    finally:
        s.quit()
    a, b = view(src), view(keep)
    res["native"], res["current_app"] = a, b
    res["differences"] = [d for d in diff(a, b) if not close(d["native"], d["current_app"])]
    res["pass"] = not res["differences"]
    json.dump(res, open(os.path.join(out, "b6-studio.json"), "w"), indent=1)
    print(json.dumps({"pass": res["pass"], "differences": res["differences"][:20]}, indent=1))


if __name__ == "__main__":
    main()
