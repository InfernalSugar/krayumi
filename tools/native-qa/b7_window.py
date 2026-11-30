#!/usr/bin/env python3
"""Phase 7 batch 7 QA: the native app in a window on its own headless mutter (canvas_window.py's
harness, as b6_window.py).

    python3 -I tools/native-qa/b7_window.py <krayumi> <out-dir> <projects-dir> [scenario ...]

<projects-dir> holds `b7-window-linelayer.ppstudio` and `b7-window-lines2000.ppstudio` (written
by `b7_engine_qa`'s `project_line_layer_for_the_window` and `lines_2000_drag_at_1080p`).

- `linelayer`: the Brush on a line layer (1080p, 30 strokes already on it), strokes at 500 Hz,
  165 Hz display: pen to screen p99 (budget 1000/165 + 4 = 10.06 ms) and the rate.
- `lines2000`: Shift+V, a box round all 2,000 strokes, then a 3 s drag of them at 500 Hz:
  frames shown and missed while dragging, pen to screen, and how long after letting go the
  last frame with input is shown.

Nothing on a real screen: its own D-Bus session, no DISPLAY / WAYLAND_DISPLAY, no sound, no
relay, no updates, KRAYUMI_HOME in the run's folder.
"""

import json
import math
import os
import sys
import time

HERE = os.path.dirname(os.path.realpath(__file__))
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)

import b6_window as b6  # noqa: E402
import canvas_window as cw  # noqa: E402

HZ = 165


def scenario_linelayer(binary, out, proj):
    return b6.strokes_run(binary, out, "linelayer", [os.path.join(proj, "b7-window-linelayer.ppstudio")])


def scenario_lines2000(binary, out, proj):
    path = os.path.join(proj, "b7-window-lines2000.ppstudio")
    m = cw.Mutter(out, HZ)
    try:
        a = cw.App(binary, m, out, "lines2000-view", 6, "draw", args=[path], env=b6.env(out))
        st0 = a.wait()
        tl = cw.view_to_screen(st0, (4, 4))
        br = cw.view_to_screen(st0, (1916, 1076))
        # (the first stroke starts at (390, 210): the engine test moved them by (360, 180))
        on = cw.view_to_screen(st0, (390, 210))
        app = cw.App(binary, m, out, "lines2000", 24, "draw", args=[path], env=b6.env(out))
        time.sleep(5.0)
        inp = cw.Input()
        inp.to(640, 400)
        inp.key("Shift_L", True)
        inp.key("v")
        inp.key("Shift_L", False)
        time.sleep(0.4)
        inp.drag(cw.line(tl, br, 60), 0.01)
        time.sleep(1.5)
        pts = [(on[0] + 300 * (i / 1500) + 20 * math.sin(i / 80), on[1] + 150 * (i / 1500)) for i in range(1500)]
        t_drag = cw.mono_ns()
        inp.drag(pts, 0.002)
        t_end = cw.mono_ns()
        time.sleep(3.0)
        inp.stop()
        st = app.wait()
        fr = sorted(st["frames"], key=lambda f: f["drawnNs"])
        drag = [f for f in fr if t_drag <= f["drawnNs"] <= t_end]
        last = max((f["shownNs"] or f["drawnNs"] for f in fr if f["events"]), default=None)
        return {"tool": st["state"]["tool"], "boxFrom": tl, "boxTo": br, "pressAt": on,
                "drag": {"rate": cw.rate(drag, HZ), "latency": cw.latency([f for f in drag if f["events"]]),
                         "frames": len(drag)},
                "lastInputFrameAfterPenUpMs": last and round((last - t_end) / 1e6, 1),
                "state": {k: st["state"].get(k) for k in ("tool", "lineSel", "note") if k in st["state"]},
                "load": open("/proc/loadavg").read().strip()}
    finally:
        m.stop()


SCENARIOS = {"linelayer": scenario_linelayer, "lines2000": scenario_lines2000}


def main():
    if len(sys.argv) < 4:
        print(__doc__)
        sys.exit(2)
    if sys.argv[1] != "--inner":
        binary, out, proj = (os.path.realpath(x) for x in sys.argv[1:4])
        os.makedirs(out, exist_ok=True)
        e = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY")}
        os.execvpe("dbus-run-session", ["dbus-run-session", "--", sys.executable, "-I",
                                        os.path.realpath(__file__), "--inner", binary, out, proj] + sys.argv[4:], e)
    binary, out, proj = sys.argv[2:5]
    names = sys.argv[5:] or list(SCENARIOS)
    res = {}
    for n in names:
        t = time.monotonic()
        try:
            r = SCENARIOS[n](binary, out, proj)
        except Exception as ex:  # one scenario's failure is a result too
            r = {"error": repr(ex)}
        r["seconds"] = round(time.monotonic() - t, 1)
        res[n] = r
        print(n, json.dumps(r), flush=True)
    path = os.path.join(out, "b7-window.json")
    old = json.load(open(path)) if os.path.exists(path) else {}
    old.update(res)
    json.dump(old, open(path, "w"), indent=1)


if __name__ == "__main__":
    main()
