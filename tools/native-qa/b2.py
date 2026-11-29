#!/usr/bin/env python3
"""Phase 7 batch 2 ("A real app") QA: the windowed app on a headless mutter.

    python3 -I tools/native-qa/b2.py <pencilpilot binary> <out-dir> [scenario ...]

Scenarios (default: all):
- `startup`: from launch to the first frame on the start page, with an empty home (a first
  launch) and with a realistic one (12 recent projects with thumbnails, 4K ones among them,
  and 3 recovery copies); 3 runs each after a warm-up, median and spread. Budget 200 ms.
  Run it only at load <= 3 (it says the load it saw).
- `crash`: a project opened, a stroke drawn through RemoteDesktop, 25 s waited (the copy
  comes every 20 s while unsaved), then `kill -9`: the copy is there, whole, holds the
  stroke, names its project; the start page drawn with that home (`--render home`) lists it.
  Then a 4K project killed again and again while its copy is being written: whatever copy
  is left is whole.
- `appdirs`: a run with no override at all, `HOME` a temp folder with the current app's
  folders in it (its drawing-together key, its settings, recovery copies, versions): what
  the native app wrote, and that the current app's folder is byte for byte as it was. Also
  hosting a session with no key yet (what it writes).

Environment: PP_QA_FIXTURES and/or PP_B2_FIXTURES: folders of .ppstudio projects (the
recent list's, the crash runs'; the biggest is the "4K" one). Without any, `startup` checks
the empty home only and `crash` is skipped.

Nothing shows on a real screen and nothing reaches a speaker or the network: its own D-Bus
session, a headless mutter, no DISPLAY / WAYLAND_DISPLAY, PENCILPILOT_NO_SYSTEM_WINDOWS,
PENCILPILOT_NO_SOUND, PENCILPILOT_RELAY=off; the app's folders always in a temp folder.
"""

import hashlib
import json
import os
import shutil
import signal
import statistics
import subprocess
import sys
import time
import zipfile

HERE = os.path.dirname(os.path.realpath(__file__))
sys.path.insert(0, HERE)

import canvas_window as cw  # noqa: E402  (Mutter, Input)

cw.KEYSYM.setdefault("comma", 0x2C)

QUIET = {
    "PENCILPILOT_NO_SYSTEM_WINDOWS": "1",
    "PENCILPILOT_NO_SOUND": "1",
    "PENCILPILOT_RELAY": "off",
    "PENCILPILOT_DIALOG_ANSWER": "",
}


def app_env(mutter, home=None, extra=None, plain_home=None):
    """The app's environment: its folders in `home` (PENCILPILOT_HOME), or with
    `plain_home` no override, HOME and the XDG folders there."""
    env = {k: v for k, v in os.environ.items()
           if k not in ("DISPLAY", "WAYLAND_DISPLAY", "PENCILPILOT_HOME", "XDG_CONFIG_HOME",
                        "XDG_STATE_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME")}
    env.update(QUIET)
    if mutter is not None:
        env["WAYLAND_DISPLAY"] = mutter.name
    if plain_home:
        env["HOME"] = plain_home
    else:
        env["PENCILPILOT_HOME"] = home
        # (and the rest in the temp folder too, should the override be missed)
        env["HOME"] = os.path.join(home, "..", "decoy-home")
        env["XDG_CONFIG_HOME"] = os.path.join(home, "..", "decoy-config")
        env["XDG_STATE_HOME"] = os.path.join(home, "..", "decoy-state")
        env["XDG_DATA_HOME"] = os.path.join(home, "..", "decoy-data")
    env.update(extra or {})
    return env


def run(binary, env, args, out_tag, out, timeout=60):
    stats = os.path.join(out, f"{out_tag}-stats.json")
    p = subprocess.run([binary, *args, "--stats", stats], env=env, timeout=timeout,
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    st = json.load(open(stats)) if os.path.exists(stats) else None
    return p, st


def loadavg():
    return os.getloadavg()[0]


def tree(d):
    out = {}
    for root, _, files in os.walk(d):
        for f in files:
            p = os.path.join(root, f)
            rel = os.path.relpath(p, d)
            try:
                st = os.stat(p)
                out[rel] = (hashlib.sha256(open(p, "rb").read()).hexdigest()[:16], st.st_mtime_ns)
            except OSError:
                out[rel] = None
    return out


def project_ok(path):
    """A .ppstudio that opens as a zip with its manifest: (ok, drawings, canvas)."""
    try:
        with zipfile.ZipFile(path) as z:
            bad = z.testzip()
            m = json.loads(z.read("manifest.json"))
            return bad is None, len(m.get("drawings", {})), m.get("canvas")
    except Exception as e:  # noqa: BLE001  (any failure is the answer)
        return False, repr(e), None


def fixtures():
    """Projects to fill the recent list with."""
    found = []
    for env in ("PP_B2_FIXTURES", "PP_QA_FIXTURES"):
        d = os.environ.get(env)
        if d and os.path.isdir(d):
            found += [os.path.join(d, f) for f in sorted(os.listdir(d)) if f.endswith(".ppstudio")]
    return found


def fill_home(home, projects, recent_n=12, recovery_n=3):
    """A home with `recent_n` recent projects (copies, so they're the app's own list) and
    `recovery_n` recovery copies."""
    shutil.rmtree(home, ignore_errors=True)
    cfg, rec = os.path.join(home, "config"), os.path.join(home, "state", "recovery")
    os.makedirs(cfg)
    os.makedirs(rec)
    pdir = os.path.join(home, "..", "projects")
    os.makedirs(pdir, exist_ok=True)
    paths = []
    for i in range(recent_n):
        src = projects[i % len(projects)]
        dst = os.path.realpath(os.path.join(pdir, f"recent-{i:02d}.ppstudio"))
        if not os.path.exists(dst):
            shutil.copy(src, dst)
        paths.append(dst)
    open(os.path.join(cfg, "recent"), "w").write("\n".join(paths) + "\n")
    for i in range(recovery_n):
        name = f"Untitled-new{i:016x}"
        shutil.copy(projects[i % len(projects)], os.path.join(rec, name + ".ppstudio"))
        open(os.path.join(rec, name + ".path"), "w").write("")
    return paths


# ------------------------------------------------------------------------------------------

def scenario_startup(binary, out):
    projects = fixtures()
    res = {"loadBefore": round(loadavg(), 2)}
    m = cw.Mutter(out, 165)
    try:
        homes = {"empty": None}
        if projects:
            homes["realistic"] = projects
        for tag, pj in homes.items():
            home = os.path.join(out, f"home-{tag}")
            if pj:
                fill_home(home, pj)
                res["recentSizes"] = sorted({project_ok(p)[2] and
                                             f"{project_ok(p)[2]['width']}x{project_ok(p)[2]['height']}"
                                             for p in pj})
            else:
                shutil.rmtree(home, ignore_errors=True)
            runs = []
            for k in range(4):
                env = app_env(m, home)
                p, st = run(binary, env, ["--start-page", "--quit-after", "1.5"], f"start-{tag}-{k}", out)
                if k == 0:
                    continue  # warm-up
                runs.append(st and st.get("startupToFirstFrameMs"))
            ok = [r for r in runs if r is not None]
            res[tag] = {
                "runsMs": runs,
                "medianMs": ok and statistics.median(ok),
                "spreadMs": ok and round(max(ok) - min(ok), 1),
                "budgetMs": 200,
                "pass": len(ok) == 3 and statistics.median(ok) < 200,
                "load": round(loadavg(), 2),
            }
    finally:
        m.stop()
    if projects:
        res["note"] = "realistic: 12 recent (copies of the fixtures) + 3 recovery copies"
    else:
        res["note"] = "no fixtures: empty home only (set PP_QA_FIXTURES)"
    return res


def stroke_in(inp, y=330.0):
    inp.drag(cw.line((300.0, y), (800.0, y + 40.0), 60), interval=0.006)


def scenario_crash(binary, out):
    projects = fixtures()
    res = {}
    if not projects:
        return {"skipped": "set PP_QA_FIXTURES"}
    small = min(projects, key=os.path.getsize)
    big = max(projects, key=os.path.getsize)
    m = cw.Mutter(out, 60)
    try:
        # 1. a stroke, 25 s, kill -9
        home = os.path.join(out, "home-crash")
        shutil.rmtree(home, ignore_errors=True)
        work = os.path.join(out, "crash-project.ppstudio")
        shutil.copy(small, work)
        before = open(work, "rb").read()
        env = app_env(m, home)
        stats = os.path.join(out, "crash-stats.json")
        p = subprocess.Popen([binary, "--quit-after", "120", "--stats", stats, "--workspace", "draw", work],
                             env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        time.sleep(3.0)
        inp = cw.Input()
        stroke_in(inp)
        time.sleep(0.5)
        stroke_in(inp, 420.0)
        inp.stop()
        rec = os.path.join(home, "state", "recovery")
        t = time.monotonic()
        copies = []
        while time.monotonic() - t < 40:
            copies = [f for f in os.listdir(rec) if f.endswith(".ppstudio")] if os.path.isdir(rec) else []
            if copies:
                break
            time.sleep(0.25)
        first_copy_s = round(time.monotonic() - t, 1)
        time.sleep(1.0)
        os.kill(p.pid, signal.SIGKILL)
        p.wait()
        copies = sorted(f for f in os.listdir(rec) if f.endswith(".ppstudio")) if os.path.isdir(rec) else []
        r = {"copyAfterStrokeS": first_copy_s, "copies": copies,
             "projectUntouched": open(work, "rb").read() == before}
        if copies:
            c = os.path.join(rec, copies[0])
            ok, drawings, canvas = project_ok(c)
            note = os.path.join(rec, copies[0][:-len(".ppstudio")] + ".path")
            r.update({"whole": ok, "drawings": drawings, "canvas": canvas,
                      "names": open(note).read().strip() if os.path.exists(note) else None,
                      "differsFromFile": open(c, "rb").read() != before})
        # the next start: the start page with it (drawn off-screen)
        png = os.path.join(out, "crash-home.png")
        q = subprocess.run([binary, "--render", "home", "--out", png], env=app_env(None, home),
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
        r["homeRender"] = png if q.returncode == 0 else q.stderr.decode()[-400:]
        empty = os.path.join(out, "home-blank")
        shutil.rmtree(empty, ignore_errors=True)
        png0 = os.path.join(out, "blank-home.png")
        subprocess.run([binary, "--render", "home", "--out", png0], env=app_env(None, empty),
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
        if os.path.exists(png) and os.path.exists(png0):
            r["homeDiffersFromEmpty"] = open(png, "rb").read() != open(png0, "rb").read()
        # the next start with no start page (a project on the command line): asks
        r["pass"] = bool(copies and r.get("whole") and r.get("differsFromFile")
                         and r.get("names") in (work, os.path.realpath(work)))
        res["killAfterCopy"] = r

        # 2. killed while a 4K copy is being written: what's left is whole
        kills = []
        home = os.path.join(out, "home-crash4k")
        for k in range(4):
            shutil.rmtree(home, ignore_errors=True)
            work = os.path.join(out, "crash-4k.ppstudio")
            shutil.copy(big, work)
            p = subprocess.Popen([binary, "--quit-after", "120", "--stats", stats, "--workspace", "draw", work],
                                 env=app_env(m, home), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            time.sleep(4.0)
            inp = cw.Input()
            stroke_in(inp)
            inp.stop()
            rec = os.path.join(home, "state", "recovery")
            # wait for the first copy to start being written, then kill a little later
            t = time.monotonic()
            started = None
            while time.monotonic() - t < 40:
                names = os.listdir(rec) if os.path.isdir(rec) else []
                if names:
                    started = names
                    break
                time.sleep(0.002)
            time.sleep(0.01 * k * 3)
            os.kill(p.pid, signal.SIGKILL)
            p.wait()
            left = sorted(os.listdir(rec)) if os.path.isdir(rec) else []
            whole = {f: project_ok(os.path.join(rec, f))[0] for f in left if f.endswith(".ppstudio")}
            kills.append({"seenFirst": started, "left": left, "whole": whole})
        res["killDuringWrite"] = {"runs": kills,
                                  "pass": all(all(v for v in r["whole"].values()) for r in kills)}
    finally:
        m.stop()
    return res


def scenario_appdirs(binary, out):
    """No override: HOME a temp folder with the current app's folders in it."""
    projects = fixtures()
    res = {}
    base = os.path.join(out, "appdirs")
    shutil.rmtree(base, ignore_errors=True)
    homed = os.path.join(base, "home")
    studio = os.path.join(homed, ".local", "share", "app.pencilpilot.studio")
    os.makedirs(os.path.join(studio, "share"))
    os.makedirs(os.path.join(studio, "recovery"))
    os.makedirs(os.path.join(studio, "versions", "0123456789abcdef"))
    # the current app's own files (the key's bytes: whatever; it's only read)
    key = os.path.join(studio, "share", "key")
    open(key, "wb").write(os.urandom(32))
    open(os.path.join(studio, "settings.json"), "w").write(json.dumps({"theme": "dark", "versionsKept": 3}))
    if projects:
        shutil.copy(projects[0], os.path.join(studio, "recovery", "abc.ppstudio"))
        open(os.path.join(studio, "recovery", "abc.json"), "w").write('{"path": null, "savedAt": "2026-01-01T00:00:00Z"}')
    before = tree(studio)
    m = cw.Mutter(out, 60)
    try:
        work = None
        if projects:
            work = os.path.join(base, "work.ppstudio")
            shutil.copy(min(projects, key=os.path.getsize), work)
        env = app_env(m, plain_home=homed)
        args = ["--quit-after", "30", "--workspace", "draw"] + ([work] if work else [])
        p = subprocess.Popen([binary, *args, "--stats", os.path.join(base, "s.json")], env=env,
                             stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        time.sleep(3.0)
        inp = cw.Input()
        stroke_in(inp)
        inp.stop()
        p.wait(timeout=60)
        # a session hosted (reads the key)
        h = subprocess.run([binary, "--quit-after", "4", "--host", "--name", "QA",
                            "--stats", os.path.join(base, "h.json")], env=env, timeout=60,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        res["hostExit"] = h.returncode
        # a session hosted with no key anywhere yet: does it make one in the current app's folder?
        homed2 = os.path.join(base, "home-nokey")
        os.makedirs(homed2)
        h2 = subprocess.run([binary, "--quit-after", "4", "--host", "--name", "QA",
                             "--stats", os.path.join(base, "h2.json")], env=app_env(m, plain_home=homed2),
                            timeout=60, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        res["noKeyHostExit"] = h2.returncode
        res["noKeyWrote"] = sorted(tree(homed2))
    finally:
        m.stop()
    after = tree(studio)
    allf = sorted(tree(homed))
    res["currentAppFolderUnchanged"] = before == after
    res["currentAppChanges"] = sorted(set(after.items()) ^ set(before.items()))
    res["nativeWrote"] = [f for f in allf if not f.startswith(".local/share/app.pencilpilot.studio")
                          and not f.startswith(".cache/")]
    res["cacheFiles"] = len([f for f in allf if f.startswith(".cache/")])
    native_ok = all("app.pencilpilot.native" in f for f in res["nativeWrote"])
    res["pass"] = res["currentAppFolderUnchanged"] and native_ok
    return res


def scenario_settings(binary, out):
    """A real run (no check flags: settings are read and kept): a project opened, Ctrl+,
    opens Settings, Left-handed clicked, Ctrl+Q; settings.json and window.json are written.
    A second real run reads them and keeps them (Ctrl+Q again)."""
    projects = fixtures()
    if not projects:
        return {"skipped": "set PP_QA_FIXTURES"}
    res = {}
    home = os.path.join(out, "home-settings")
    shutil.rmtree(home, ignore_errors=True)
    work = os.path.join(out, "settings-project.ppstudio")
    shutil.copy(min(projects, key=os.path.getsize), work)
    cfg = os.path.join(home, "config", "settings.json")
    win = os.path.join(home, "state", "window.json")
    m = cw.Mutter(out, 60)
    try:
        for k in range(2):
            p = subprocess.Popen([binary, work], env=app_env(m, home),
                                 stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            time.sleep(3.0)
            inp = cw.Input()
            if k == 0:
                inp.key("Control_L", True)
                inp.key("comma")
                inp.key("Control_L", False)
                time.sleep(0.6)
                # Settings (980 x 640) in the middle of the 1280 x 800 window: General's
                # Left-handed switch at (526, 226) inside it
                inp.to(150 + 526, 80 + 226)
                time.sleep(0.1)
                inp.button(cw.BTN_LEFT, True)
                time.sleep(0.05)
                inp.button(cw.BTN_LEFT, False)
                time.sleep(0.6)
                inp.key("Escape")
                time.sleep(0.3)
            inp.key("Control_L", True)
            inp.key("q")
            inp.key("Control_L", False)
            inp.stop()
            try:
                p.wait(timeout=20)
                exited = p.returncode
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait()
                exited = "didn't quit"
            s = json.load(open(cfg)) if os.path.exists(cfg) else None
            res[f"run{k}"] = {"exit": exited,
                              "leftHanded": s and s.get("leftHanded"),
                              "settingsFile": os.path.exists(cfg),
                              "window": json.load(open(win)) if os.path.exists(win) else None}
    finally:
        m.stop()
    res["pass"] = all(res[f"run{k}"]["leftHanded"] is True for k in range(2))
    return res


SCENARIOS = {"startup": scenario_startup, "crash": scenario_crash, "appdirs": scenario_appdirs,
             "settings": scenario_settings}


def main():
    if len(sys.argv) < 3:
        print(__doc__)
        sys.exit(2)
    if sys.argv[1] != "--inner":
        binary, out = os.path.realpath(sys.argv[1]), os.path.realpath(sys.argv[2])
        os.makedirs(out, exist_ok=True)
        env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY")}
        env.update(QUIET)
        os.execvpe("dbus-run-session", ["dbus-run-session", "--", sys.executable, "-I",
                                        os.path.realpath(__file__), "--inner", binary, out] + sys.argv[3:], env)
    binary, out = sys.argv[2], sys.argv[3]
    names = sys.argv[4:] or list(SCENARIOS)
    allres = {}
    for n in names:
        t = time.monotonic()
        try:
            r = SCENARIOS[n](binary, out)
        except Exception as e:  # noqa: BLE001  (one scenario's failure is a result too)
            r = {"error": repr(e)}
        r["seconds"] = round(time.monotonic() - t, 1)
        allres[n] = r
        json.dump(r, open(os.path.join(out, f"b2-{n}.json"), "w"), indent=2)
        print(n, json.dumps(r, indent=1), flush=True)
    json.dump(allres, open(os.path.join(out, "b2.json"), "w"), indent=2)


if __name__ == "__main__":
    main()
