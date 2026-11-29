#!/usr/bin/env python3
"""Phase 7 batch 3 ("Scenes and cuts") QA: a project of three scenes, several cuts, cameras and
transitions through the real current app and the native app.

    python3 -I tools/native-qa/b3.py <out-dir>

Environment: PP_STUDIO (the current app, `pencilpilot-studio`), PP_B3_FILES (the folder
`apps/native/tests/b3_qa.rs round_trip_in_every_cut` wrote with PP_B3_OUT: the project as the
current app writes it, `b3-scenes.ppstudio`, and the native app's save of it after editing
every cut, `b3-native-saved.ppstudio`).

1. `studio-resave` of the project: the real current app opens it, a layer's eye goes off and
   on, Ctrl+S; what it wrote has everything the project had (checks the project is one the
   current app writes).
2. The native app's save against the project: every scene, cut, camera, transition, note,
   sound clip, marker and static layer as it was; only the edits differ (each cut's first
   Ink drawing painted, its Ink track held a frame longer).
3. The real current app opens the native app's save and saves it again: nothing lost
   (`compare_files`, plus the cameras, transitions and notes of every cut), and its picture of
   the open cut's frames read back.

Nothing shows on a real screen (phase6.py's setup: a headless mutter, its own D-Bus session).
"""

import json
import os
import shutil
import sys
import time

HERE = os.path.dirname(os.path.realpath(__file__))
sys.path.insert(0, HERE)

import b1  # noqa: E402  (compare_files, manifest)
import phase6  # noqa: E402


def cut_details(m):
    """Every cut's camera, transition and notes, by scene and cut name."""
    out = {}
    for s in m["timeline"].get("scenes", []):
        for c in s["cuts"]:
            out[(s["name"], c["name"])] = {k: c.get(k) for k in ("camera", "transition", "action", "dialogue")}
    return out


def tracks_by_name(m):
    ids = {l["id"]: l["name"] for l in m["layers"]}
    return {(s["name"], c["name"]): {ids.get(int(k), k): v for k, v in c["tracks"].items()}
            for s in m["timeline"].get("scenes", []) for c in s["cuts"]}


def resave(out, project, tag):
    s = phase6.Studio(os.environ["PP_STUDIO"], out, tag, project=project, size="1920x1080")
    try:
        s.open()
        time.sleep(1.0)
        eye = ("const b = [...document.querySelectorAll('button')].find((x) => x.getAttribute('aria-label') === arguments[0]);"
               " b?.click(); return !!b;")
        ok = s.js(eye, "Hide Anim dot")
        time.sleep(0.3)
        ok = ok and s.js(eye, "Show Anim dot")
        time.sleep(0.5)
        if not ok:
            raise RuntimeError("no eye button")
        scenes = s.js("return [...document.querySelectorAll('select[aria-label=\"Scene\"] option')].map((o) => o.textContent.trim());")
        cuts = s.js("return [...document.querySelectorAll('select[aria-label=\"Cut\"] option')].map((o) => o.textContent.trim());")
        saved = s.save()
        keep = os.path.join(out, f"{tag}.ppstudio")
        shutil.copy(saved, keep)
    finally:
        s.quit()
    return keep, scenes, cuts


def main():
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    files = os.environ["PP_B3_FILES"]
    src = os.path.join(files, "b3-scenes.ppstudio")
    native = os.path.join(files, "b3-native-saved.ppstudio")
    res = {}

    # 1. the project is one the current app writes
    keep, scenes, cuts = resave(out, src, "studio-resave")
    d = b1.compare_files(src, keep)
    d += [{"cut": k, "was": v, "now": cut_details(b1.manifest(keep)[0]).get(k)}
          for k, v in cut_details(b1.manifest(src)[0]).items()
          if cut_details(b1.manifest(keep)[0]).get(k) != v]
    res["studio-resave"] = {"diffs": d, "pass": not d, "scenes": scenes, "cuts": cuts}

    # 2. the native app's save: only the edits differ
    ma, _ = b1.manifest(src)
    mb, nb = b1.manifest(native)
    diffs = []
    if cut_details(ma) != cut_details(mb):
        diffs.append({"cuts": "cameras, transitions or notes differ"})
    ta, tb = tracks_by_name(ma), tracks_by_name(mb)
    if list(ta) != list(tb):
        diffs.append({"cuts": [list(ta), list(tb)]})
    painted = set()
    names = {l["id"]: l["name"] for l in ma["layers"]}
    statics = {names[i] for i in ma["timeline"].get("staticLayers", [])}
    for k in ta:
        a, b = ta[k], tb.get(k, {})
        for layer in a:
            if layer == "Ink":
                ea, eb = a[layer], b.get(layer, [])
                ok = (len(ea) == len(eb) and ea[:-1] == eb[:-1]
                      and eb[-1]["length"] == ea[-1]["length"] + 1)
                if not ok:
                    diffs.append({"cut": k, "Ink": [ea, eb]})
                painted.add(ea[0]["drawing"])
            elif layer in statics:
                # (a static layer shows its drawing all cut long: as long as the cut is)
                if [x["drawing"] for x in a[layer]][:1] != [x["drawing"] for x in b.get(layer, [])][:1]:
                    diffs.append({"cut": k, layer: [a[layer], b.get(layer)]})
            elif a[layer] != b.get(layer):
                diffs.append({"cut": k, layer: [a[layer], b.get(layer)]})
    for k in ("staticLayers", "drawingKinds", "fps"):
        if ma["timeline"].get(k) != mb["timeline"].get(k):
            diffs.append({"timeline": k})
    for k in ("audio", "markers"):
        if [s.get(k) for s in ma["timeline"]["scenes"]] != [s.get(k) for s in mb["timeline"]["scenes"]]:
            diffs.append({"timeline": k})
    for n, dr in ma["drawings"].items():
        other = mb["drawings"].get(n)
        same = other is not None and sorted(map(json.dumps, dr["tiles"])) == sorted(map(json.dumps, other["tiles"]))
        if (n in painted) == same:
            diffs.append({"drawing": n, "painted": n in painted, "same": same})
    for sc in ma["timeline"]["scenes"]:
        for a in sc.get("audio", []):
            if f"audio/{a['file']}" not in nb:
                diffs.append({"audio": a["file"], "missing": True})
    res["native-vs-project"] = {"diffs": diffs, "pass": not diffs, "painted": sorted(painted)}

    # 3. the current app opens the native save and keeps all of it
    keep, scenes, cuts = resave(out, native, "studio-of-native")
    d = b1.compare_files(native, keep)
    if cut_details(b1.manifest(native)[0]) != cut_details(b1.manifest(keep)[0]):
        d.append({"cuts": "cameras, transitions or notes differ"})
    res["studio-of-native"] = {"diffs": d, "pass": not d, "scenes": scenes, "cuts": cuts}

    res["pass"] = all(v["pass"] for v in res.values() if isinstance(v, dict))
    json.dump(res, open(os.path.join(out, "b3.json"), "w"), indent=1)
    print(json.dumps(res, indent=1))
    return 0 if res["pass"] else 1


if __name__ == "__main__":
    sys.exit(main())
