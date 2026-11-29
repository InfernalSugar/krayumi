#!/usr/bin/env python3
"""Phase 7 batch 4: pen to screen with a brush in the real window, on a headless mutter only
(no window on any real screen), on the 4K x 20 layers project.

    python3 -I b4_window.py <pencilpilot binary> <project.ppstudio> <out-dir> <runs> <brush-id> ...

For each brush, at 165 Hz and 60 Hz, `runs` times: the app opens the project with that brush
(`PENCILPILOT_BRUSH`, checks only) in Draw; one continuous 2 s stroke, the pointer moving
every 2 ms (as `canvas_window.py`'s latency); pen to screen p50 / p99 from the compositor's
event time and missed frames. It runs itself in its own D-Bus session with its own mutter.
Writes <out-dir>/b4-window.json.
"""

import json
import os
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import canvas_window as cw  # noqa: E402


def run_one(binary, project, m, out, tag, brush, hz):
    home = tempfile.mkdtemp(prefix="b4h-", dir=out)
    env = {"PENCILPILOT_BRUSH": brush, "PENCILPILOT_HOME": home, "PENCILPILOT_NO_SOUND": "1",
           "PENCILPILOT_RELAY": "off"}
    # (B4_SIZE: the brush's size, a multiple of its own; B4_WORKSPACE: another workspace)
    if os.environ.get("B4_SIZE"):
        env["PENCILPILOT_BRUSH_SIZE"] = os.environ["B4_SIZE"]
    app = cw.App(binary, m, out, tag, 8, os.environ.get("B4_WORKSPACE", "draw"), args=[project],
                 env=env)
    time.sleep(3.0)
    inp = cw.Input()
    t0 = cw.mono_ns()
    pts = []
    for i in range(1000):
        u = (i % 250) / 250
        x = 260 + 600 * (u if (i // 250) % 2 == 0 else 1 - u)
        pts.append((x, 260 + i * 0.2))
    inp.drag(pts, 0.002)
    t1 = cw.mono_ns()
    inp.stop()
    st = app.wait()
    fr = cw.frame_numbers(st, t0, t1 + 50_000_000)
    inputs = sorted((f for f in fr if f["events"] and f["shownNs"]), key=lambda f: f["shownNs"])
    lat = cw.latency(inputs)
    rate = cw.rate(fr, hz)
    subprocess.run(["rm", "-rf", home])
    for f in (app.stats, app.doc):
        try:
            os.remove(f)
        except OSError:
            pass
    return {"p50": lat["fromEventTimeMs"]["p50"] if lat["fromEventTimeMs"] else None,
            "p99": lat["fromEventTimeMs"]["p99"] if lat["fromEventTimeMs"] else None,
            "frames": lat["fromEventTimeMs"]["n"] if lat["fromEventTimeMs"] else 0,
            "missed": rate.get("missed"), "fps": rate.get("fps")}


def main():
    if os.environ.get("PP_B4_INNER") != "1":
        env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY")}
        env["PP_B4_INNER"] = "1"
        env["PENCILPILOT_NO_SYSTEM_WINDOWS"] = "1"
        sys.exit(subprocess.call(["dbus-run-session", "--", sys.executable, "-I",
                                  os.path.abspath(__file__), *sys.argv[1:]], env=env))
    binary, project, out, runs = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
    brushes = sys.argv[5:]
    os.makedirs(out, exist_ok=True)
    res = {}
    for hz in (165, 60):
        m = cw.Mutter(out, hz)
        try:
            for b in brushes:
                for r in range(runs):
                    v = run_one(binary, project, m, out, f"b4-{b}-{hz}-{r}", b, hz)
                    res.setdefault(b, {}).setdefault(str(hz), []).append(v)
                    print(b, hz, v, file=sys.stderr, flush=True)
        finally:
            m.stop()
    with open(os.path.join(out, "b4-window.json"), "w") as f:
        json.dump({"budgetMs": {"165": round(1000 / 165 + 4, 2), "60": round(1000 / 60 + 4, 2)},
                   "brushes": res}, f, indent=1)


if __name__ == "__main__":
    main()
