#!/usr/bin/env python3
"""Phase 7 batch 5 QA: a project the native app saved (stages, markers, exposure-sheet notes,
cel holds) opened in the REAL current app and saved again by it, both files compared; the
current app's save is then opened by the native app (`b5_engine_qa`'s
`opens_the_current_app_save`, PP_B5_STUDIO_SAVED).

    PP_STUDIO=…/pencilpilot-studio python3 -I tools/native-qa/b5_studio.py <native.ppstudio> <out-dir>

Writes <out-dir>/b5-studio.json and <out-dir>/b5-studio.saved.ppstudio. Everything runs on a
headless mutter on its own D-Bus session (phase6.py's), nothing on a real screen, no sound,
no relay.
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


def manifest(path):
    with zipfile.ZipFile(path) as z:
        return json.loads(z.read("manifest.json"))


def view(path):
    """What batch 5 keeps, by layer name (the current app may renumber layers)."""
    m = manifest(path)
    names = {l["id"]: l["name"] for l in m["layers"]}
    tl = m["timeline"]
    scenes = []
    for s in tl.get("scenes", []):
        cuts = []
        for c in s["cuts"]:
            cuts.append({
                "name": c.get("name"),
                "holds": {names.get(int(k), k): [e["length"] for e in v] for k, v in c["tracks"].items()},
                "empties": {names.get(int(k), k): [e["drawing"] in (None, "", 0) for e in v] for k, v in c["tracks"].items()},
                "action": c.get("action") or {},
                "dialogue": c.get("dialogue") or {},
            })
        scenes.append({"name": s.get("name"), "markers": [mk["frame"] for mk in s.get("markers") or []], "cuts": cuts})
    return {
        "layerStages": {names.get(int(k), k): v for k, v in (tl.get("layerStages") or {}).items()},
        "scenes": scenes,
        "layers": [l["name"] for l in m["layers"]],
    }


def diff(a, b, path=""):
    out = []
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b), key=str):
            out += diff(a.get(k), b.get(k), f"{path}/{k}")
    elif isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
        for i, (x, y) in enumerate(zip(a, b)):
            out += diff(x, y, f"{path}[{i}]")
    elif a != b:
        out.append({"at": path, "native": a, "current_app": b})
    return out


def main():
    src, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    binary = os.environ["PP_STUDIO"]
    eye = os.environ.get("PP_B5_EYE", "Clean")
    s = phase6.Studio(binary, out, "b5", project=src, size="1920x1080")
    res = {"native_file": src}
    try:
        s.open(600)
        time.sleep(1.0)
        # what the current app shows of it: the layer menu's stage, the ruler's markers
        res["shown_text_has_stage"] = s.js("return /Tie-down|Clean-up|Rough/.test(document.body.innerText);")
        click = ("const b = [...document.querySelectorAll('button')].find((x) => x.getAttribute('aria-label') === arguments[0]);"
                 " b?.click(); return !!b;")
        if not s.js(click, f"Hide {eye}"):
            raise RuntimeError(f"no eye button for {eye}")
        time.sleep(0.3)
        s.js(click, f"Show {eye}")
        time.sleep(0.5)
        saved = s.save()
        keep = os.path.join(out, "b5-studio.saved.ppstudio")
        shutil.copy(saved, keep)
        res["studio_file"] = keep
    finally:
        s.quit()
    a, b = view(src), view(keep)
    res["native"] = a
    res["current_app"] = b
    res["differences"] = diff(a, b)
    res["pass"] = not res["differences"]
    json.dump(res, open(os.path.join(out, "b5-studio.json"), "w"), indent=1)
    print(json.dumps({"pass": res["pass"], "differences": res["differences"][:20]}, indent=1))


if __name__ == "__main__":
    main()
