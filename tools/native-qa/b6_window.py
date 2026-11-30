#!/usr/bin/env python3
"""Phase 7 batch 6 QA: the native app in a window on its own headless mutter (canvas_window.py's
harness), pen to screen and the display rate.

    python3 -I tools/native-qa/b6_window.py <pencilpilot> <out-dir> <projects-dir> [scenario ...]

<projects-dir> holds `b6-window-guides.ppstudio` and `b6-window-4k-paper.ppstudio` (written by
`b6_engine_qa`'s `projects_for_the_window`). Scenarios (default: all):

- `guides`: the Brush on a project with a ruler, a grid, 2-point perspective, radial symmetry of
  8 and drawing assist on every layer, strokes at 500 Hz, 165 Hz display: pen to screen p99
  (budget 1000/165 + 4 = 10.06 ms) and the rate.
- `smudge`, `clone`: the same with S (Smudge) / J (Clone, Alt+click for its source first), on
  the demo, the default (light) brush.
- `distort4k`: the 4K, 20-layer project (its Paper layer active, so everything lifted is the
  whole canvas): Ctrl+A, V, then Ctrl+drag the top-right corner for 3 s: frames shown and
  missed while dragging, pen to screen; Return to put it down.

Nothing on a real screen: its own D-Bus session, no DISPLAY / WAYLAND_DISPLAY, no sound, no
relay, no updates, PENCILPILOT_HOME in the run's folder.
"""

import json
import math
import os
import sys
import time

HERE = os.path.dirname(os.path.realpath(__file__))
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)

import canvas_window as cw  # noqa: E402

cw.KEYSYM.update({"k": 0x6B, "j": 0x6A, "a": 0x61, "Alt_L": 0xFFE9})
HZ = 165


def env(out):
    return {"PENCILPILOT_NO_SOUND": "1", "PENCILPILOT_RELAY": "off", "PENCILPILOT_UPDATES": "off",
            "PENCILPILOT_HOME": os.path.join(out, "home")}


def strokes_run(binary, out, tag, args=(), before=None, secs=4.0):
    """Strokes at 500 Hz for `secs` (as canvas_window's latency run), after `before(inp)`."""
    m = cw.Mutter(out, HZ)
    try:
        app = cw.App(binary, m, out, tag, secs + 6, "draw", args=list(args), env=env(out))
        time.sleep(2.5 if args else 1.8)
        inp = cw.Input()
        if before:
            before(inp)
        t0 = cw.mono_ns()
        k = 0
        while (cw.mono_ns() - t0) < secs * 1e9:
            y = 200 + (k % 30) * 12
            inp.drag(cw.line((250, y), (850, y + 40), 200), 0.002)
            k += 1
        t1 = cw.mono_ns()
        inp.stop()
        st = app.wait()
        fr = cw.frame_numbers(st, t0, t1 + 50_000_000)
        inputs = sorted((f for f in fr if f["events"] and f["shownNs"]), key=lambda f: f["shownNs"])
        lat = cw.latency(inputs)
        p99 = (lat.get("fromReceivedMs") or {}).get("p99")
        return {"strokes": k, "rate": cw.rate(fr, HZ), "latency": lat, "budgetMs": round(1000 / HZ + 4, 2),
                "pass": p99 is not None and p99 <= 1000 / HZ + 4,
                "tool": st["state"]["tool"], "doc": st["view"]["docSize"],
                "pacer": {x: st.get(x) for x in ("drawingLate", "marginMs", "framesLate", "coolDowns")},
                "load": open("/proc/loadavg").read().strip()}
    finally:
        m.stop()


def scenario_guides(binary, out, proj):
    return strokes_run(binary, out, "guides", [os.path.join(proj, "b6-window-guides.ppstudio")])


def scenario_plain(binary, out, proj):
    """the control: the Brush on the demo, no guides"""
    return strokes_run(binary, out, "plain")


def scenario_guides_nosym(binary, out, proj):
    """the guides project with symmetry turned off (Symmetry: the canvas menu; here the
    project as saved but radial off is not reachable by key, so this is the ruler/assist/grid
    only project, b6-window-guides-nosym.ppstudio, when it's there)"""
    p = os.path.join(proj, "b6-window-guides-nosym.ppstudio")
    if not os.path.exists(p):
        return {"skipped": "no " + p}
    return strokes_run(binary, out, "guides-nosym", [p])


def scenario_smudge(binary, out, proj):
    def pick(inp):
        inp.key("s")
        time.sleep(0.2)
    return strokes_run(binary, out, "smudge", before=pick)


def scenario_clone(binary, out, proj):
    def pick(inp):
        inp.key("j")
        time.sleep(0.2)
        inp.to(500, 300)
        time.sleep(0.05)
        inp.key("Alt_L", True)
        time.sleep(0.05)
        inp.button(cw.BTN_LEFT, True)
        time.sleep(0.03)
        inp.button(cw.BTN_LEFT, False)
        time.sleep(0.05)
        inp.key("Alt_L", False)
        time.sleep(0.2)
    return strokes_run(binary, out, "clone", before=pick)


def scenario_distort4k(binary, out, proj):
    path = os.path.join(proj, "b6-window-4k-paper.ppstudio")
    m = cw.Mutter(out, HZ)
    try:
        # where the canvas's corner is on screen: a first run's view
        a = cw.App(binary, m, out, "distort4k-view", 5, "draw", args=[path], env=env(out))
        st0 = a.wait()
        corner = cw.view_to_screen(st0, (3840, 0))
        app = cw.App(binary, m, out, "distort4k", 22, "draw", args=[path], env=env(out))
        time.sleep(5.0)
        inp = cw.Input()
        inp.to(640, 400)
        inp.key("Control_L", True)
        inp.key("a")
        inp.key("Control_L", False)
        time.sleep(0.4)
        inp.key("v")
        time.sleep(1.0)
        pts = []
        for i in range(1500):
            u = i / 1500
            pts.append((corner[0] - 260 * u + 30 * math.sin(u * 12), corner[1] + 180 * u + 20 * math.sin(u * 9)))
        inp.to(*pts[0])
        time.sleep(0.05)
        inp.key("Control_L", True)
        time.sleep(0.05)
        t_drag = cw.mono_ns()
        inp.drag(pts, 0.002)
        t_end = cw.mono_ns()
        inp.key("Control_L", False)
        time.sleep(0.3)
        t_ret = cw.mono_ns()
        inp.key("Return")
        time.sleep(2.5)
        inp.stop()
        st = app.wait()
        fr = sorted(st["frames"], key=lambda f: f["drawnNs"])
        drag = [f for f in fr if t_drag <= f["drawnNs"] <= t_end]
        after = next((f for f in fr if f["receivedNs"] and f["receivedNs"] >= t_ret and f["shownNs"]), None)
        r = cw.rate(drag, HZ)
        return {"cornerOnScreen": [round(corner[0], 1), round(corner[1], 1)], "view": st0["view"],
                "drag": {"rate": r, "latency": cw.latency([f for f in drag if f["events"]]),
                         "framesWhileDragging": len(drag)},
                "commitKeyToShownMs": after and round((after["shownNs"] - after["receivedNs"]) / 1e6, 1),
                "tool": st["state"]["tool"], "pass": bool(r.get("fps")) and r.get("missed", 99) <= max(2, r.get("busyIntervals", 0) // 100),
                "load": open("/proc/loadavg").read().strip()}
    finally:
        m.stop()


def scenario_liquify4k_top(binary, out, proj):
    """As liquify4k, on the 4K project's top layer (drawn on: Liquify has pixels to move;
    the Paper is one colour, so there the picture never changes and no frame is due)."""
    return scenario_liquify4k(binary, out, proj, "b6-window-4k-top.ppstudio")


def scenario_liquify4k(binary, out, proj, name="b6-window-4k-paper.ppstudio"):
    """K (Liquify) on the 4K project's Paper layer: a 3 s drag at 500 Hz across the middle:
    the rate, pen to screen, and how long after the pen stops the picture catches up."""
    path = os.path.join(proj, name)
    m = cw.Mutter(out, HZ)
    try:
        app = cw.App(binary, m, out, "liquify4k", 20, "draw", args=[path], env=env(out))
        time.sleep(5.0)
        inp = cw.Input()
        inp.to(640, 400)
        inp.key("k")
        time.sleep(0.3)
        pts = [(400 + 400 * (i / 1500) + 40 * math.sin(i / 60), 300 + 150 * math.sin(i / 200)) for i in range(1500)]
        t_drag = cw.mono_ns()
        inp.drag(pts, 0.002)
        t_end = cw.mono_ns()
        time.sleep(3.0)
        inp.stop()
        st = app.wait()
        fr = sorted(st["frames"], key=lambda f: f["drawnNs"])
        drag = [f for f in fr if t_drag <= f["drawnNs"] <= t_end]
        late = [f for f in fr if f["drawnNs"] > t_end and f["events"]]
        last = max((f["shownNs"] or f["drawnNs"] for f in fr if f["events"]), default=None)
        return {"tool": st["state"]["tool"], "drag": {"rate": cw.rate(drag, HZ),
                "latency": cw.latency([f for f in drag if f["events"]]), "frames": len(drag)},
                "framesWithInputAfterPenUp": len(late),
                "lastInputFrameAfterPenUpMs": last and round((last - t_end) / 1e6, 1),
                "load": open("/proc/loadavg").read().strip()}
    finally:
        m.stop()


SCENARIOS = {"liquify4k": scenario_liquify4k, "liquify4k_top": scenario_liquify4k_top, "plain": scenario_plain, "guides": scenario_guides, "guides_nosym": scenario_guides_nosym, "smudge": scenario_smudge, "clone": scenario_clone,
             "distort4k": scenario_distort4k}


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
    path = os.path.join(out, "b6-window.json")
    old = json.load(open(path)) if os.path.exists(path) else {}
    old.update(res)
    json.dump(old, open(path, "w"), indent=1)


if __name__ == "__main__":
    main()
