#!/usr/bin/env python3
"""Phase 7 batch 8 QA: the native app in a window on its own headless mutter (canvas_window.py's
harness, as b6_window.py and b7_window.py).

    python3 -I tools/native-qa/b8_window.py <krayumi> <out-dir> <projects-dir> [scenario ...]

<projects-dir> holds `b8-window-4k.ppstudio` (10 layers at 4K, written by `b8_engine_qa`'s
`timings_save_4k`).

- `idle`: a stroke, then nothing for 4 s: frames drawn and processor time while resting
  (the timelapse's picture is taken once, then the window sleeps).
- `idle_adjust`: a stroke, Ctrl+U (Adjust the layer) at once, then nothing for 4 s: the
  timelapse's picture isn't taken while Adjust is open, and what the window does meanwhile.
- `rest4k`: on the 4K project, strokes with a 1.2 s rest before each: the first frame of each
  stroke (pen to screen), against strokes without a rest.

Nothing on a real screen: its own D-Bus session, no DISPLAY / WAYLAND_DISPLAY, no sound, no
relay, no updates, KRAYUMI_HOME in the run's folder.
"""

import json
import os
import sys
import time

HERE = os.path.dirname(os.path.realpath(__file__))
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)

import b6_window as b6  # noqa: E402
import canvas_window as cw  # noqa: E402

HZ = 165
cw.KEYSYM.setdefault("u", 0x75)


def cpu_s(pid):
    """utime + stime of a process (s)."""
    try:
        with open(f"/proc/{pid}/stat") as f:
            parts = f.read().rsplit(")", 1)[1].split()
        return (int(parts[11]) + int(parts[12])) / os.sysconf("SC_CLK_TCK")
    except OSError:
        return None


def idle_run(binary, out, tag, adjust):
    m = cw.Mutter(out, HZ)
    try:
        app = cw.App(binary, m, out, tag, 12, "draw", env=b6.env(out))
        time.sleep(2.0)
        inp = cw.Input()
        inp.drag(cw.line((300, 300), (800, 420), 120), 0.004)
        if adjust:
            inp.key("Control_L", True)
            inp.key("u")
            inp.key("Control_L", False)
        # (the picture is due 0.8 s after the stroke; the window should sleep after it)
        time.sleep(1.5)
        inp.to(1300, 860)
        time.sleep(0.3)
        t0 = cw.mono_ns()
        c0 = cpu_s(app.p.pid)
        time.sleep(4.0)
        c1 = cpu_s(app.p.pid)
        t1 = cw.mono_ns()
        inp.stop()
        st = app.wait()
        frames = cw.frame_numbers(st, t0, t1)
        return {"adjustOpen": adjust, "framesDrawnWhileResting4s": len(frames),
                "cpuSecondsWhileResting4s": None if c0 is None or c1 is None else round(c1 - c0, 3),
                "state": {k: st["state"].get(k) for k in ("tool", "note") if k in st["state"]},
                "load": open("/proc/loadavg").read().strip()}
    finally:
        m.stop()


def scenario_idle(binary, out, proj):
    return idle_run(binary, out, "idle", False)


def scenario_idle_adjust(binary, out, proj):
    return idle_run(binary, out, "idle-adjust", True)


def scenario_rest4k(binary, out, proj):
    path = os.path.join(proj, "b8-window-4k.ppstudio")
    m = cw.Mutter(out, HZ)
    try:
        app = cw.App(binary, m, out, "rest4k", 40, "draw", args=[path], env=b6.env(out))
        time.sleep(8.0)
        inp = cw.Input()
        rested, quick = [], []
        for k in range(8):
            y = 200 + k * 50
            time.sleep(1.2)
            t = cw.mono_ns()
            inp.drag(cw.line((250, y), (850, y + 30), 150), 0.002)
            rested.append(t)
            # one more straight after, no rest
            time.sleep(0.05)
            t = cw.mono_ns()
            inp.drag(cw.line((250, y + 20), (850, y + 50), 150), 0.002)
            quick.append(t)
        inp.stop()
        st = app.wait()
        fr = sorted((f for f in st["frames"] if f["events"] and f["shownNs"] and f["receivedNs"]),
                    key=lambda f: f["shownNs"])

        def first_after(t):
            # the first frame showing input received after t: input to screen
            for f in fr:
                if f["receivedNs"] >= t:
                    return round((f["shownNs"] - f["receivedNs"]) / 1e6, 1)
            return None

        def worst_in(t, ms=400):
            v = [(f["shownNs"] - f["receivedNs"]) / 1e6 for f in fr if t <= f["receivedNs"] <= t + ms * 1e6]
            return round(max(v), 1) if v else None

        return {"doc": st["view"]["docSize"],
                "afterRest": {"firstFrameMs": [first_after(t) for t in rested], "worstIn400msMs": [worst_in(t) for t in rested]},
                "noRest": {"firstFrameMs": [first_after(t) for t in quick], "worstIn400msMs": [worst_in(t) for t in quick]},
                "budgetMs": round(1000 / HZ + 4, 2), "load": open("/proc/loadavg").read().strip()}
    finally:
        m.stop()


SCENARIOS = {"idle": scenario_idle, "idle_adjust": scenario_idle_adjust, "rest4k": scenario_rest4k}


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
    path = os.path.join(out, "b8-window.json")
    old = json.load(open(path)) if os.path.exists(path) else {}
    old.update(res)
    json.dump(old, open(path, "w"), indent=1)


if __name__ == "__main__":
    main()
