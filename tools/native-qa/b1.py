#!/usr/bin/env python3
"""Phase 7 batch 1 ("Safe to use") QA: the real current app against the test projects.

    python3 -I tools/native-qa/b1.py <out-dir> [scenario ...]

Environment: PP_STUDIO (the current app, `pencilpilot-studio`, built from dev), PP_B1_REF
(`b1-ref`: cargo build --release --offline --manifest-path tools/native-qa/b1-ref/Cargo.toml),
PP_B1_FIXTURES (the folder `b1-ref make` wrote), PP_B1_PROJECTS (optional: more projects to
check, separated by ':'; each is checked against `b1-ref frames` of itself).

Scenarios:
- `studio-pixels`: each test project opened in the real current app (from its Recent list);
  every frame stepped to with its Next frame button, and the canvas's own pixels (the
  `<canvas>` the app puts the engine's picture on) read back and compared with the reference
  `b1-ref` drew (`b1-ref cmp`). This checks that `b1-ref` opens a project as the app does.
- `studio-resave`: each test project opened in the real current app, a layer's eye turned
  off and on again (so there is something to save), saved with Ctrl+S, and the file it wrote
  compared with the one it opened: what the app keeps of every layer, group, drawing, mask,
  line data and the timeline. That checks the test projects are what the app itself writes.
- `native-resave`: a project saved by the native app (PP_B1_NATIVE_SAVED, a file) opened in
  the real current app: its pixels against `b1-ref frames` of that file.

Nothing shows on a real screen and nothing reaches a speaker or the internet (phase6.py's
setup: its own D-Bus session, a headless mutter, no DISPLAY / WAYLAND_DISPLAY, no sound
servers, relays off).
"""

import base64
import json
import os
import shutil
import subprocess
import sys
import time
import zipfile

HERE = os.path.dirname(os.path.realpath(__file__))
sys.path.insert(0, HERE)

import phase6  # noqa: E402  (its Studio driver, Mutter, NOWHERE, bus_conf)

READ_ROWS = r"""
const c = document.querySelector('canvas[aria-label^="Drawing canvas"]');
if (!c) return null;
const [y0, n] = arguments;
const rows = Math.min(n, c.height - y0);
const d = c.getContext('2d').getImageData(0, y0, c.width, rows).data;
let s = '';
for (let i = 0; i < d.length; i += 0x8000) s += String.fromCharCode.apply(null, d.subarray(i, i + 0x8000));
return {w: c.width, h: c.height, b64: btoa(s)};
"""

FRAME_AT = "const f = document.querySelector('[data-testid=\"frame\"]'); return !!f && +f.textContent === arguments[0];"


def env_bin(name):
    v = os.environ.get(name)
    if not v:
        raise RuntimeError(f"set {name}")
    return v


def read_canvas(s):
    """The app's canvas pixels (RGBA8, its full size), read in bands of rows."""
    first = s.js(READ_ROWS, 0, 1)
    if not first:
        raise RuntimeError("no drawing canvas")
    w, h = first["w"], first["h"]
    band = max(1, (8 << 20) // (w * 4))
    out = bytearray()
    for y in range(0, h, band):
        r = s.js(READ_ROWS, y, band)
        out += base64.b64decode(r["b64"])
    return bytes(out), w, h


def settled(s, secs=20):
    """The canvas the same twice, 300 ms apart (drawings come from the app's store)."""
    t = time.monotonic()
    last = None
    while time.monotonic() - t < secs:
        px, w, h = read_canvas(s)
        if px == last:
            return px, w, h
        last = px
        time.sleep(0.3)
    return last, w, h


def fixtures():
    d = env_bin("PP_B1_FIXTURES")
    return [os.path.join(d, f) for f in sorted(os.listdir(d)) if f.endswith(".ppstudio")]


def pixels_of(out, project, ref_dir, tag):
    """The real current app's frames of `project` against the reference in `ref_dir`."""
    s = phase6.Studio(env_bin("PP_STUDIO"), out, tag, project=project, size="1920x1080")
    got = os.path.join(out, tag)
    os.makedirs(got, exist_ok=True)
    try:
        s.open()
        frames = json.load(open(os.path.join(ref_dir, "frames.json")))["frames"]
        for f in range(frames):
            if f:
                s.until(FRAME_AT, 30, f + 1)
            time.sleep(0.3)
            px, w, h = settled(s)
            open(os.path.join(got, f"frame-{f}.rgba"), "wb").write(px)
            if f + 1 < frames:
                s.js("document.querySelector('button[aria-label=\"Next frame\"]').click(); return true;")
        cmp = subprocess.run([env_bin("PP_B1_REF"), "cmp", ref_dir, got], capture_output=True, text=True)
        r = json.loads(cmp.stdout) if cmp.returncode == 0 else {"error": cmp.stderr[-800:]}
    finally:
        s.quit()
    r["pass"] = r.get("maxDiff", 255) <= 1
    for f in os.listdir(got):
        if f.endswith(".rgba"):
            os.remove(os.path.join(got, f))
    return r


def scenario_studio_pixels(out):
    res = {}
    for p in fixtures():
        stem = os.path.basename(p)[:-len(".ppstudio")]
        res[stem] = pixels_of(out, p, os.path.join(os.path.dirname(p), stem), f"px-{stem}")
    res["pass"] = all(v.get("pass") for v in res.values() if isinstance(v, dict))
    return res


def manifest(path):
    with zipfile.ZipFile(path) as z:
        m = json.loads(z.read("manifest.json"))
        names = {n: z.getinfo(n).CRC for n in z.namelist()}
    return m, names


def compare_files(a, b):
    """What the current app kept of file `a` in file `b` (its own save of it)."""
    ma, na = manifest(a)
    mb, nb = manifest(b)
    diffs = []
    keys = ["id", "name", "visible", "opacity", "blend", "locked", "alphaLock", "clip", "imported",
            "group", "adjust", "style", "text", "lines"]
    la = {l["id"]: l for l in ma["layers"]}
    lb_by_name = {l["name"]: l for l in mb["layers"]}
    # (the app gives layers new ids on opening: matched by name, in order)
    if [l["name"] for l in ma["layers"]] != [l["name"] for l in mb["layers"]]:
        diffs.append({"layers": [[l["name"] for l in ma["layers"]], [l["name"] for l in mb["layers"]]]})
    ida = {l["id"]: l["name"] for l in ma["layers"]}
    idb = {l["id"]: l["name"] for l in mb["layers"]}
    ga = {g["id"]: g for g in ma.get("groups", [])}
    gb = {g["id"]: g for g in mb.get("groups", [])}
    for l in ma["layers"]:
        o = lb_by_name.get(l["name"])
        if not o:
            continue
        for k in keys:
            if k in ("id", "group"):
                continue
            va, vb = l.get(k), o.get(k)
            if isinstance(va, float) or isinstance(vb, float):
                if abs((va or 0) - (vb or 0)) > 1e-3:
                    diffs.append({"layer": l["name"], k: [va, vb]})
            elif va != vb and not (k == "lines" and not va and not vb):
                diffs.append({"layer": l["name"], k: [va, vb]})
        gA = ga.get(l.get("group", 0))
        gB = gb.get(o.get("group", 0))
        sa = (gA["name"], gA["visible"], round(gA["opacity"], 3)) if gA else None
        sb = (gB["name"], gB["visible"], round(gB["opacity"], 3)) if gB else None
        if sa != sb:
            diffs.append({"layer": l["name"], "group": [sa, sb]})
    # drawings: by name (D<n> keep their ids; L<id> follow the layer ids)

    def dkey(m, ids, n):
        if n.startswith("L"):
            return "L:" + ids.get(int(n[1:]), n)
        return n

    da = {dkey(ma, ida, n): d for n, d in ma["drawings"].items()}
    db = {dkey(mb, idb, n): d for n, d in mb["drawings"].items()}
    if sorted(da) != sorted(db):
        diffs.append({"drawings": [sorted(set(da) - set(db)), sorted(set(db) - set(da))]})
    for n in da:
        if n in db:
            ta = sorted((t["x"], t["y"], t["hash"]) for t in da[n]["tiles"])
            tb = sorted((t["x"], t["y"], t["hash"]) for t in db[n]["tiles"])
            if ta != tb:
                diffs.append({"drawing": n, "tiles": [len(ta), len(tb), len(set(ta) ^ set(tb))]})
            ka = sorted((t["x"], t["y"], t["hash"]) for t in (da[n].get("mask") or []))
            kb = sorted((t["x"], t["y"], t["hash"]) for t in (db[n].get("mask") or []))
            if ka != kb or (da[n].get("mask") is None) != (db[n].get("mask") is None):
                diffs.append({"drawing": n, "mask": [da[n].get("mask") is not None, db[n].get("mask") is not None,
                                                     len(set(ka) ^ set(kb))]})
    la_lines = {n: c for n, c in na.items() if n.startswith("lines/")}
    lb_lines = {n: c for n, c in nb.items() if n.startswith("lines/")}
    if la_lines != lb_lines:
        diffs.append({"lines": [la_lines, lb_lines]})
    ta, tb = ma["timeline"], mb["timeline"]

    def tracks(t, ids):
        return [{"name": c["name"], "tracks": {ids.get(int(k), k): v for k, v in c["tracks"].items()}}
                for s in t.get("scenes", []) for c in s["cuts"]]

    if tracks(ta, ida) != tracks(tb, idb):
        diffs.append({"timeline": "cuts differ"})
    for k in ("fps", "drawingKinds"):
        if ta.get(k) != tb.get(k):
            diffs.append({"timeline": k, "was": ta.get(k), "now": tb.get(k)})
    for k in ("audio", "markers"):
        if [s.get(k) for s in ta.get("scenes", [])] != [s.get(k) for s in tb.get("scenes", [])]:
            diffs.append({"timeline": k})
    if sorted(ida[i] for i in ta.get("staticLayers", [])) != sorted(idb[i] for i in tb.get("staticLayers", [])):
        diffs.append({"timeline": "staticLayers"})
    return diffs


def scenario_studio_resave(out):
    res = {}
    for p in fixtures():
        stem = os.path.basename(p)[:-len(".ppstudio")]
        s = phase6.Studio(env_bin("PP_STUDIO"), out, f"rs-{stem}", project=p, size="1920x1080")
        try:
            s.open()
            time.sleep(1.0)
            # something to save: the eye of the top layer off and on (two undo steps)
            eye = ("const b = [...document.querySelectorAll('button')].find((x) => x.getAttribute('aria-label') === arguments[0]);"
                   " b?.click(); return !!b;")
            ok = s.js(eye, "Hide Anim dot")
            time.sleep(0.3)
            ok = ok and s.js(eye, "Show Anim dot")
            time.sleep(0.5)
            if not ok:
                res[stem] = {"error": "no eye button"}
                continue
            saved = s.save()
            keep = os.path.join(out, f"{stem}-studio-saved.ppstudio")
            shutil.copy(saved, keep)
        finally:
            s.quit()
        d = compare_files(p, keep)
        res[stem] = {"diffs": d, "pass": not d, "saved": keep}
    res["pass"] = all(v.get("pass") for v in res.values() if isinstance(v, dict))
    return res


def scenario_native_resave(out):
    res = {}
    for p in [x for x in os.environ.get("PP_B1_NATIVE_SAVED", "").split(":") if x]:
        stem = os.path.basename(p)[:-len(".ppstudio")]
        ref = os.path.join(out, f"ref-{stem}")
        r = subprocess.run([env_bin("PP_B1_REF"), "frames", p, ref], capture_output=True, text=True)
        if r.returncode:
            res[stem] = {"error": r.stderr[-800:]}
            continue
        res[stem] = pixels_of(out, p, ref, f"nr-{stem}")
    res["pass"] = all(v.get("pass") for v in res.values() if isinstance(v, dict))
    return res


def scenario_budgets(out):
    """The native app in a window on its own headless mutter, at 165 Hz and 60 Hz, with the 4K
    test project (PP_B1_BUDGET_PROJECT, default the fixtures' b1-anim-2160) opened by Ctrl+O:
    PSS after opening; scrubbing (Right / Left one display frame apart, through the cut and
    back, three times): key to the frame shown, steps never shown; playback (Return, 4 s):
    skipped frames and each frame against its time; pen to screen and the rate while drawing
    on the open layer (strokes for 4 s); PSS after. Budgets: tools/baseline/BUDGETS.md and
    ADR-0014."""
    import canvas_window as cw
    binary = env_bin("PP_NATIVE")
    project = os.environ.get("PP_B1_BUDGET_PROJECT") or os.path.join(env_bin("PP_B1_FIXTURES"), "b1-anim-2160.ppstudio")
    copy = os.path.join(out, "budget-project.ppstudio")
    res = {"project": os.path.basename(project), "load1": os.getloadavg()[0]}
    frames = len(json.loads(zipfile.ZipFile(project).read("manifest.json"))["timeline"]["frames"])
    n = sum(f.get("hold", 1) for f in json.loads(zipfile.ZipFile(project).read("manifest.json"))["timeline"]["frames"]) - 1
    for hz in (165, 60):
        shutil.copy(project, copy)
        # where the canvas is in the window (the app's --stats): strokes stay well inside the
        # document shown in it (the canvas card's middle; a 16:9 document fits its height)
        m = cw.Mutter(out, hz)
        try:
            probe = cw.App(binary, m, out, f"b1-probe-{hz}", 2, "animate",
                           env={"PENCILPILOT_NO_SOUND": "1", "PENCILPILOT_RELAY": "off", **phase6.NOWHERE})
            cx, cy, cw_, ch = probe.wait()["canvasRect"]
        finally:
            m.stop()
        mid = (cx + cw_ / 2, cy + ch / 2)
        half_w = min(cw_, ch * 16 / 9) * 0.35
        half_h = ch * 0.35
        res.setdefault("strokeArea", [round(mid[0] - half_w), round(mid[1] - half_h),
                                      round(mid[0] + half_w), round(mid[1] + half_h)])
        m = cw.Mutter(out, hz)
        try:
            app = cw.App(binary, m, out, f"b1-budget-{hz}", 30, "animate",
                         env={"PENCILPILOT_DIALOG_ANSWER": copy, "PENCILPILOT_NO_SOUND": "1",
                              "PENCILPILOT_RELAY": "off", **phase6.NOWHERE})
            time.sleep(1.8)
            inp = cw.Input()
            inp.to(*mid)
            pss_empty = app.pss_kib()
            inp.key("Control_L", True); inp.key("o"); inp.key("Control_L", False)
            time.sleep(4.0)
            pss_open = app.pss_kib()
            # scrubbing
            period = 1 / hz
            sent = []
            for _ in range(3):
                for key in ("Right", "Left"):
                    for _ in range(n):
                        sent.append((cw.mono_ns(), key))
                        inp.key(key)
                        time.sleep(period)
                    time.sleep(0.3)
            t_scrub_end = cw.mono_ns()
            time.sleep(0.5)
            # playback
            inp.key("Return")
            tp0 = cw.mono_ns()
            time.sleep(4.0)
            tp1 = cw.mono_ns()
            inp.key("Return")
            time.sleep(0.6)
            # drawing
            td0 = cw.mono_ns()
            k = 0
            x0, y0, x1, y1 = res["strokeArea"]
            while cw.mono_ns() - td0 < 4e9:
                y = y0 + (k % 25) * (y1 - y0 - 20) / 25
                inp.drag(cw.line((x0, y), (x1, y + 20), 200), 0.002)
                k += 1
            td1 = cw.mono_ns()
            time.sleep(0.5)
            pss_drawn = app.pss_kib()
            inp.stop()
            st = app.wait()
        finally:
            m.stop()
        fr_all = sorted((f for f in st["frames"] if f["shownNs"]), key=lambda f: f["shownNs"])
        # scrubbing: step i wants sheet frame (position after the key)
        pos, lat, missing, slow = 0, [], 0, []
        for i, (t, key) in enumerate(sent):
            pos = min(n, pos + 1) if key == "Right" else max(0, pos - 1)
            hit = next((f for f in fr_all if f["shownNs"] >= t and f["sheetFrame"] == pos), None)
            if hit is None or hit["shownNs"] > t_scrub_end + 1e9:
                missing += 1
            else:
                lat.append((hit["shownNs"] - t) / 1e6)
                if lat[-1] > 2000 / hz:
                    slow.append({"step": i, "key": key, "to": pos, "ms": round(lat[-1], 1)})
        # playback (as canvas_window's)
        fr = [f for f in fr_all if tp0 <= f["shownNs"] <= tp1]
        changes, last = [], None
        for f in fr:
            if f["sheetFrame"] != last:
                changes.append((f["shownNs"], f["sheetFrame"]))
                last = f["sheetFrame"]
        changes = changes[1:]
        play = {"played": len(changes) >= 10, "changes": len(changes)}
        if len(changes) >= 10:
            # (playing loops: the project's loop range, or the cut; a jump back to the first
            # frame seen is the loop's wrap, one step)
            lo = min(c[1] for c in changes)
            kk, ks, skips = 0, [0], 0
            for a, b in zip(changes, changes[1:]):
                step = b[1] - a[1] if b[1] > a[1] else (1 if b[1] == lo else 99)
                skips += step != 1
                kk += step
                ks.append(kk)
            offs = sorted(c[0] - x * 1e9 / 24 for c, x in zip(changes, ks))
            t_start = offs[len(offs) // 2]
            err = [abs(c[0] - (t_start + x * 1e9 / 24)) / 1e6 for c, x in zip(changes, ks)]
            half = 500 / hz
            play.update({"skippedOrRepeated": skips, "offScheduleMsMax": round(max(err), 2),
                         "halfRefreshMs": round(half, 2), "pass": skips == 0 and max(err) <= half + 0.5})
        # drawing
        dfr = cw.frame_numbers(st, td0, td1 + 50_000_000)
        inputs = sorted((f for f in dfr if f["events"] and f["shownNs"]), key=lambda f: f["shownNs"])
        lat_draw = cw.latency(inputs)
        budget = 1000 / hz + 4
        res[str(hz)] = {
            "pssMB": {"empty": pss_empty and round(pss_empty / 1024), "open": pss_open and round(pss_open / 1024),
                      "afterDrawing": pss_drawn and round(pss_drawn / 1024)},
            "scrub": {"steps": len(sent), "neverShown": missing, "slowSteps": slow,
                      "keyToShownMs": lat and {"p50": round(cw.pct(lat, .5), 2), "p99": round(cw.pct(lat, .99), 2),
                                               "max": round(max(lat), 2)},
                      "budgetMs": round(budget, 2)},
            "playback": play,
            "drawing": {"strokes": k, "rate": cw.rate(dfr, hz), "latency": lat_draw, "budgetMs": round(budget, 2)},
            "state": st.get("state"),
        }
    return res


def scenario_studio_line_paint(out):
    """What the real current app does when a brush stroke lands on a line layer ("Ink") and on
    a plain layer with editable strokes ("Colour") of the 1080p animation: saved (Ctrl+S),
    then its file read: the layers' `lines` flags, which drawings' line data changed or went,
    and `b1-ref strokes` on it (its own strokes redraw what it shows). For comparing with the
    native app's choice (a line layer painted on is saved plain, its strokes left out)."""
    p = os.path.join(env_bin("PP_B1_FIXTURES"), "b1-anim-1080.ppstudio")
    res = {}
    for layer in ("Ink", "Colour"):
        s = phase6.Studio(env_bin("PP_STUDIO"), out, f"lp-{layer}", project=p, size="1920x1080")
        try:
            s.open()
            time.sleep(1.0)
            if not s.pick_layer(layer):
                res[layer] = {"error": "couldn't pick the layer"}
                continue
            time.sleep(0.3)
            s.pen([[(0.3 + i * 0.004, 0.52 + 0.01 * ((i % 10) / 10), 0.8) for i in range(80)]])
            time.sleep(1.5)
            saved = s.save()
            keep = os.path.join(out, f"studio-painted-{layer}.ppstudio")
            shutil.copy(saved, keep)
        finally:
            s.quit()
        ma, na = manifest(p)
        mb, nb = manifest(keep)
        flag = lambda m: next(l.get("lines", False) for l in m["layers"] if l["name"] == layer)
        lines_a = {n: c for n, c in na.items() if n.startswith("lines/")}
        lines_b = {n: c for n, c in nb.items() if n.startswith("lines/")}
        with zipfile.ZipFile(keep) as z:
            counts = {n: len(json.loads(z.read(n)[8:8 + int.from_bytes(z.read(n)[4:8], "little")]))
                      for n in lines_b}
        st = subprocess.run([env_bin("PP_B1_REF"), "strokes", keep], capture_output=True, text=True)
        res[layer] = {"linesFlag": [flag(ma), flag(mb)],
                      "lineDataGone": sorted(set(lines_a) - set(lines_b)),
                      "lineDataChanged": sorted(n for n in lines_a if n in lines_b and lines_a[n] != lines_b[n]),
                      "strokesNow": counts,
                      "redraw": json.loads(st.stdout)["drawings"] if st.returncode == 0 else st.stderr[-300:]}
    return res


SCENARIOS = {
    "studio-line-paint": scenario_studio_line_paint,
    "budgets": scenario_budgets,
    "studio-pixels": scenario_studio_pixels,
    "studio-resave": scenario_studio_resave,
    "native-resave": scenario_native_resave,
}


def main():
    if len(sys.argv) < 2:
        print(__doc__)
        sys.exit(2)
    if sys.argv[1] != "--inner":
        out = os.path.realpath(sys.argv[1])
        os.makedirs(out, exist_ok=True)
        env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY")}
        env.update(phase6.NOWHERE)
        os.execvpe("dbus-run-session", ["dbus-run-session", "--config-file", phase6.bus_conf(out), "--",
                                        sys.executable, "-I", os.path.realpath(__file__), "--inner", out]
                   + sys.argv[2:], env)
    out = sys.argv[2]
    names = sys.argv[3:] or list(SCENARIOS)
    path = os.path.join(out, "b1.json")
    allres = json.load(open(path)) if os.path.exists(path) else {}
    for n in names:
        t = time.monotonic()
        try:
            r = SCENARIOS[n](out)
        except Exception as e:  # one scenario's failure is a result too
            import traceback
            r = {"error": repr(e), "trace": traceback.format_exc()[-1500:]}
        r["seconds"] = round(time.monotonic() - t, 1)
        allres[n] = r
        json.dump(allres, open(path, "w"), indent=1, default=str)
        print(json.dumps({n: r}, default=str)[:4000], flush=True)


if __name__ == "__main__":
    main()
