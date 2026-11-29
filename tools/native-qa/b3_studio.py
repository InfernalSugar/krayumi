#!/usr/bin/env python3
"""Phase 7 batch 3 ("Scenes and cuts") QA: test projects made and checked by the real
current app, and the native app's scenes, cuts, cameras, transitions and sound against it.

    python3 -I tools/native-qa/b3_studio.py fixtures <out-dir>
    python3 -I tools/native-qa/b3_studio.py run <out-dir> [scenario ...]

`fixtures` writes the test projects (fixed seeds) into <out-dir>: each is built with
`ppstudio build` (the format's own writer), given its cameras, then opened in the REAL
current app and saved by it (a layer's eye off and on, Ctrl+S): the file kept is the one the
current app wrote, and what it kept is compared with what was asked for (`made.json`).

- `scenes3.ppstudio`: 1920 x 1080, 24 fps, four layers (Paper and BG static), three scenes:
  "Opening" (cuts of 12, 7 and 30 frames: no camera, 960 x 540 at (480, 270), 1280 x 720 at
  (100, 50); flash then dissolve; sound from scene frame -6, 15 and a muted clip; markers;
  action and dialogue notes), "Chase" (16, 5, 9 and 1 frames: a square camera (bars), a
  fractional camera, a cycle; dissolve, flash, none, flash out of the scene; a clip from
  frame -30 and one past the scene's end), "End" (24 frames, 4:3 camera, a dissolve into
  nothing, and an empty cut).
- `long4k.ppstudio`: 3840 x 2160, 20 layers (paper and 15 stills, 4 animated), two scenes of
  6 and 4 cuts (16 to 48 frames), every cut its own animated drawings and two stills of its
  own, cameras of several shapes, each transition kind, a click track across every cut.

Scenarios of `run` (default: all; environment below):
- `studio-ref`: the current app's own exports of the fixtures, through its export path
  (PP_BENCH_EXPORT_DIR: no dialog): a PNG sequence of each cut, each scene and everything
  (its frames, its transitions, through each cut's camera), and the sound mix it makes for
  an MP4 of each (captured from its `export_audio` call). Kept in <out>/ref/.
- `native-export`: the native app's export of the same ranges (PP_B3_NATIVE_EXPORTS: a folder
  of `<fixture>-<range>.mp4` / PNG sequences it wrote) against the reference: frame count,
  each frame's pixels (max and mean difference, frames over ±1), the sound (cross-correlation
  lag and the residual after alignment, against the current app's mix).
- `studio-reads`: projects the native app saved (PP_B3_NATIVE_SAVED: files separated by ':')
  opened in the real current app: each scene and cut chosen in its Scene / Cut menus, every
  frame's pixels against `b1-ref frames` of that file, and the file re-saved by it compared
  with the native save (nothing dropped).

Environment: PP_STUDIO (the current app's `pencilpilot-studio`, built from dev), PP_PPSTUDIO
(`ppstudio` CLI, default target/release/ppstudio), PP_B1_REF (for `studio-reads`).

Nothing shows on a real screen and nothing reaches a speaker or the network: every app on a
headless mutter on its own D-Bus session (phase6.py's), no DISPLAY / WAYLAND_DISPLAY, sound
servers pointed nowhere, PENCILPILOT_NO_SYSTEM_WINDOWS / NO_SOUND, relays off.
"""

import base64
import json
import math
import os
import random
import shutil
import subprocess
import sys
import time
import zipfile
import zlib

HERE = os.path.dirname(os.path.realpath(__file__))
ROOT = os.path.realpath(os.path.join(HERE, "..", ".."))
sys.dont_write_bytecode = True
sys.path.insert(0, HERE)

import phase6  # noqa: E402  (Studio, Mutter, NOWHERE)

RATE = 48000
FPS = 24


def env_bin(name, fallback=None):
    v = os.environ.get(name) or fallback
    if not v:
        raise RuntimeError(f"set {name}")
    return v


# ------------------------------------------------------------------------------------------
# pictures and sounds (fixed seeds)

INKS = [(22, 22, 26), (60, 52, 70), (40, 40, 48)]
FLATS = [(232, 73, 47), (246, 196, 83), (90, 150, 210), (120, 190, 140), (210, 160, 200)]


def grid_paper(path, w, h):
    """A paper that shows where every part of the canvas is: a gradient with a coloured grid
    every 1/16 of the width, each cell's corner marked (a camera off by a pixel shows)."""
    from PIL import Image, ImageDraw
    if os.path.exists(path):
        return
    import numpy as np
    y, x = np.mgrid[0:h, 0:w]
    img = np.zeros((h, w, 4), np.uint8)
    img[..., 0] = 200 + (x * 50 // w)
    img[..., 1] = 205 + (y * 45 // h)
    img[..., 2] = 230 - ((x + y) * 40 // (w + h))
    img[..., 3] = 255
    im = Image.fromarray(img, "RGBA")
    g = ImageDraw.Draw(im)
    step = w // 16
    for i in range(0, w + 1, step):
        g.line([(i, 0), (i, h)], fill=(90, 120, 200, 255), width=max(1, w // 960))
    for j in range(0, h + 1, step):
        g.line([(0, j), (w, j)], fill=(200, 110, 90, 255), width=max(1, w // 960))
    for i in range(0, w, step):
        for j in range(0, h, step):
            k = (i // step * 7 + j // step * 3) % 5
            g.rectangle([i + 3, j + 3, i + 3 + step // 6, j + 3 + step // 10], fill=FLATS[k] + (255,))
    im.save(path, compress_level=1)


def drawing(path, w, h, seed, strokes, fills, mark=None):
    """A cel: flat shapes under wobbly ink lines, mostly transparent; `mark` (k, n) adds a
    bar whose place is k of n (which drawing it is, readable in a frame)."""
    from PIL import Image, ImageDraw
    if os.path.exists(path):
        return
    rnd = random.Random(seed)
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    g = ImageDraw.Draw(img)
    s = w / 1920
    for _ in range(fills):
        cx, cy = rnd.uniform(0.15, 0.85) * w, rnd.uniform(0.15, 0.85) * h
        r = rnd.uniform(60, 200) * s
        pts = [(cx + r * rnd.uniform(0.7, 1.2) * math.cos(a), cy + r * rnd.uniform(0.7, 1.2) * math.sin(a))
               for a in [i * math.tau / 9 for i in range(9)]]
        g.polygon(pts, fill=rnd.choice(FLATS) + (255,))
    for _ in range(strokes):
        x, y = rnd.uniform(0.05, 0.95) * w, rnd.uniform(0.05, 0.95) * h
        a = rnd.uniform(0, math.tau)
        pts = [(x, y)]
        for _ in range(rnd.randint(12, 40)):
            a += rnd.uniform(-0.35, 0.35)
            step = rnd.uniform(8, 22) * s
            x, y = x + step * math.cos(a), y + step * math.sin(a)
            pts.append((x, y))
        g.line(pts, fill=rnd.choice(INKS) + (255,), width=max(2, int(rnd.uniform(2, 6) * s)), joint="curve")
    if mark:
        k, n = mark
        x0 = int(w * (0.1 + 0.8 * k / max(1, n)))
        g.rectangle([x0, int(h * 0.82), x0 + int(24 * s), int(h * 0.9)], fill=(20, 20, 30, 255))
        g.ellipse([x0 - int(30 * s), int(h * 0.3), x0 + int(30 * s), int(h * 0.3) + int(60 * s)],
                  fill=FLATS[k % 5] + (230,))
    img.save(path, compress_level=1)


def write_wav(path, x, rate=RATE):
    import wave
    import numpy as np
    if x.ndim == 1:
        x = x[:, None]
    pcm = (np.clip(x, -1, 1) * 32767).round().astype("<i2")
    with wave.open(path, "wb") as w:
        w.setnchannels(pcm.shape[1])
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(pcm.tobytes())


def sounds(pics):
    """Sounds whose timing can be read back: each a train of short tone bursts (its own
    pitch) every 1/6 s, louder every second; stereo, 48 kHz."""
    import numpy as np
    out = {}
    for name, hz, secs, seed in (("tone-a", 440, 1.5, 1), ("tone-b", 660, 1.0, 2), ("tone-c", 880, 2.0, 3),
                                 ("long-d", 330, 3.0, 4), ("tail-e", 550, 2.5, 5), ("clicks", 2000, 20.0, 6)):
        path = os.path.join(pics, f"{name}.wav")
        out[name] = f"{name}.wav"
        if os.path.exists(path):
            continue
        rng = np.random.default_rng(seed)
        x = np.zeros(int(secs * RATE))
        burst = np.sin(2 * np.pi * hz * np.arange(int(0.012 * RATE)) / RATE) * np.hanning(int(0.012 * RATE))
        k = 0
        while (i := k * RATE // 6) + len(burst) <= len(x):
            x[i:i + len(burst)] = burst * (0.7 if k % 6 == 0 else 0.35)
            k += 1
        # a little seeded noise so correlation has one clear peak
        x += rng.uniform(-0.01, 0.01, len(x))
        write_wav(path, np.stack([x, x * 0.8], 1))
    return out


# ------------------------------------------------------------------------------------------
# the test projects

def scenes3_spec(pics):
    w, h = 1920, 1080
    grid_paper(os.path.join(pics, "paper-hd.png"), w, h)
    snd = sounds(pics)
    n = [0]

    def cel(tag, k, total, strokes=5, fills=1):
        n[0] += 1
        f = f"s3-{tag}-{k}.png"
        drawing(os.path.join(pics, f), w, h, 5000 + n[0], strokes, fills, mark=(k, total))
        return f

    def anim(tag, count, hold, kinds=False):
        return [{"image": cel(tag, k, count), "length": hold,
                 **({"kind": ["key", "breakdown", "inbetween"][k % 3]} if kinds else {})} for k in range(count)]

    def bg(tag, length):
        f = f"s3-bg-{tag}.png"
        drawing(os.path.join(pics, f), w, h, 4000 + len(tag) * 31 + ord(tag[0]), 14, 4)
        return [{"image": f, "length": length}]

    paper = [{"image": "paper-hd.png", "length": 1}]
    scenes = [
        {"name": "Opening", "markers": [{"frame": 3, "label": "hit"}, {"frame": 20, "label": "beat"}],
         "audio": [{"file": snd["tone-a"], "name": "Tone A", "start": -6},
                   {"file": snd["tone-b"], "name": "Tone B", "start": 15, "gain": 0.5},
                   {"file": snd["tone-c"], "name": "Muted C", "start": 30, "muted": True}],
         "cuts": [
             {"name": "Wide", "transition": "flash", "action": {"2": "She looks up"}, "dialogue": {"5": "There!"},
              "tracks": {"Paper": paper, "BG": bg("wide", 1), "Char": anim("wide", 6, 2, kinds=True),
                         "FX": anim("wide-fx", 3, 4)}},
             {"name": "Close", "transition": "dissolve",
              "tracks": {"Paper": paper, "BG": bg("close", 1), "Char": anim("close", 7, 1)}},
             {"name": "Pan", "dialogue": {"0": "Run"},
              "tracks": {"Paper": paper, "BG": bg("pan", 1), "Char": anim("pan", 10, 3), "FX": anim("pan-fx", 2, 6)}},
         ]},
        {"name": "Chase",
         "audio": [{"file": snd["long-d"], "name": "Long D", "start": -30, "gain": 0.8},
                   {"file": snd["tail-e"], "name": "Tail E", "start": 26}],
         "cuts": [
             {"name": "Run", "transition": "dissolve",
              "tracks": {"Paper": paper, "BG": bg("run", 1), "Char": anim("run", 4, 2) * 2}},
             {"name": "Jump", "transition": "flash", "action": {"1": "Up"},
              "tracks": {"Paper": paper, "BG": bg("jump", 1), "Char": anim("jump", 5, 1)}},
             {"name": "Land",
              "tracks": {"Paper": paper, "BG": bg("land", 1), "Char": anim("land", 3, 3), "FX": anim("land-fx", 1, 9)}},
             {"name": "Tail", "transition": "flash",
              "tracks": {"Paper": paper, "BG": bg("tail", 1), "Char": anim("tail", 1, 1)}},
         ]},
        {"name": "End",
         "cuts": [
             {"name": "Fade", "transition": "dissolve",
              "tracks": {"Paper": paper, "BG": bg("fade", 1), "Char": anim("fade", 8, 3)}},
             {"name": "Empty", "tracks": {}},
         ]},
    ]
    cameras = {  # (scene, cut) -> camera (applied to the manifest: ppstudio build has none)
        (0, 1): {"x": 480, "y": 270, "width": 960, "height": 540},
        (0, 2): {"x": 100, "y": 50, "width": 1280, "height": 720},
        (1, 0): {"x": 420, "y": 0, "width": 1080, "height": 1080},
        (1, 1): {"x": 700, "y": 400, "width": 640, "height": 360},
        (1, 2): {"x": 33.4, "y": 17.6, "width": 1500.5, "height": 843.7},
        (2, 0): {"x": 240, "y": 0, "width": 1440, "height": 1080},
    }
    spec = {"width": w, "height": h, "fps": FPS,
            "layers": [{"name": "Paper", "static": True}, {"name": "BG", "static": True},
                       {"name": "Char"}, {"name": "FX", "opacity": 0.8}],
            "scenes": scenes}
    return spec, cameras


def long4k_spec(pics):
    w, h = 3840, 2160
    grid_paper(os.path.join(pics, "paper-4k.png"), w, h)
    snd = sounds(pics)
    stills = []
    for i in range(15):
        f = f"l4-still-{i}.png"
        drawing(os.path.join(pics, f), w, h, 7000 + i, strokes=10, fills=2)
        stills.append(f)
    layers = [{"name": "Paper", "static": True}] + [{"name": f"Still {i + 1}"} for i in range(15)] + \
             [{"name": f"Anim {i + 1}"} for i in range(4)]
    lengths = [16, 24, 48, 20, 32, 16, 40, 24, 18, 36]
    trans = ["flash", "dissolve", None, "dissolve", "flash", None, "dissolve", "flash", None, "dissolve"]
    cams = [None, (0, 0, 1920, 1080), (960, 540, 1920, 1080), (420, 0, 2160, 2160), (100, 80, 3200, 1800),
            None, (1280, 720, 1280, 720), (0, 0, 3840, 1620), (600, 300, 2880, 1620), (1000, 0, 1600, 2160)]
    cuts, cameras = [], {}
    for c, (length, tr) in enumerate(zip(lengths, trans)):
        tracks = {"Paper": [{"image": "paper-4k.png", "length": 1}]}
        for i in range(15):
            # two stills of the cut's own; the rest shared by every cut
            if i in (c % 15, (c + 7) % 15):
                f = f"l4-still-c{c}-{i}.png"
                drawing(os.path.join(pics, f), w, h, 7500 + c * 20 + i, strokes=10, fills=2)
                tracks[f"Still {i + 1}"] = [{"image": f, "length": length}]
            else:
                tracks[f"Still {i + 1}"] = [{"image": stills[i], "length": length}]
        for a in range(4):
            cels = []
            for k in range(8):
                f = f"l4-anim-c{c}-{a}-{k}.png"
                drawing(os.path.join(pics, f), w, h, 9000 + c * 100 + a * 10 + k, strokes=8, fills=1, mark=(k, 8))
                cels.append({"image": f, "length": 2})
            # a cycle, as long as the cut
            out, i = [], 0
            while sum(e["length"] for e in out) < length:
                e = dict(cels[i % 8])
                e["length"] = min(2, length - sum(x["length"] for x in out))
                out.append(e)
                i += 1
            tracks[f"Anim {a + 1}"] = out
        cut = {"name": f"Cut {c + 1}", "tracks": tracks}
        if tr:
            cut["transition"] = tr
        cuts.append(cut)
        if cams[c]:
            x, y, cw, ch = cams[c]
            cameras[(0 if c < 6 else 1, c if c < 6 else c - 6)] = {"x": x, "y": y, "width": cw, "height": ch}
    total1 = sum(lengths[:6])
    spec = {"width": w, "height": h, "fps": FPS, "layers": layers,
            "scenes": [{"name": "Long A", "cuts": cuts[:6], "markers": [{"frame": 16, "label": "cut 2"}],
                        "audio": [{"file": snd["clicks"], "name": "Clicks", "start": 0}]},
                       {"name": "Long B", "cuts": cuts[6:],
                        "audio": [{"file": snd["clicks"], "name": "Clicks", "start": -total1}]}]}
    return spec, cameras


def with_cameras(src, dst, cameras):
    """The project with its cuts' cameras put in (the manifest only; drawings as they were)."""
    with zipfile.ZipFile(src) as zi, zipfile.ZipFile(dst, "w") as zo:
        for item in zi.infolist():
            data = zi.read(item.filename)
            if item.filename == "manifest.json":
                m = json.loads(data)
                for (si, ci), cam in cameras.items():
                    m["timeline"]["scenes"][si]["cuts"][ci]["camera"] = cam
                data = json.dumps(m).encode()
            zo.writestr(item, data)


def studio_resave(out, project, tag, eye_layer):
    """`project` opened in the real current app and saved by it: where its save is."""
    s = phase6.Studio(env_bin("PP_STUDIO"), out, tag, project=project, size="1920x1080")
    try:
        s.open(600)
        time.sleep(1.0)
        eye = ("const b = [...document.querySelectorAll('button')].find((x) => x.getAttribute('aria-label') === arguments[0]);"
               " b?.click(); return !!b;")
        if not s.js(eye, f"Hide {eye_layer}"):
            raise RuntimeError(f"no eye button for {eye_layer}")
        time.sleep(0.3)
        s.js(eye, f"Show {eye_layer}")
        time.sleep(0.5)
        saved = s.save()
        keep = os.path.join(out, f"{tag}.saved.ppstudio")
        shutil.copy(saved, keep)
        return keep
    finally:
        s.quit()


def timeline_view(path):
    """A project's timeline with layer ids turned into names (the app renumbers layers)."""
    with zipfile.ZipFile(path) as z:
        m = json.loads(z.read("manifest.json"))
    names = {l["id"]: l["name"] for l in m["layers"]}
    # (the app numbers drawings its own way: each is named by its tiles' hashes)
    sig = {}
    for n, d in m["drawings"].items():
        tiles = sorted(f"{t['x']},{t['y']},{t['hash']}" for t in d["tiles"])
        sig[n] = "T" + format(zlib.crc32("|".join(tiles).encode()), "08x") if tiles else "T-empty"
    tl = m["timeline"]
    scenes = []
    for s in tl.get("scenes", []):
        s = json.loads(json.dumps(s))
        for c in s["cuts"]:
            c["tracks"] = {names.get(int(k), k): [{**e, "drawing": sig.get(e["drawing"], e["drawing"])} for e in v]
                           for k, v in c["tracks"].items()}
        scenes.append(s)
    frames = [{"hold": f.get("hold", 1), "cels": {names.get(int(k), k): sig.get(d, d) for k, d in f["cels"].items()}}
              for f in tl["frames"]]
    return {"fps": tl["fps"], "scenes": scenes, "static": sorted(names[i] for i in tl.get("staticLayers", [])),
            "kinds": {sig.get(k, k): v for k, v in tl.get("drawingKinds", {}).items()},
            "layers": [(l["name"], l["opacity"], l["visible"]) for l in m["layers"]],
            "frames": frames}


def diff(a, b, path=""):
    """Where two JSON values differ (paths), floats to 1e-6."""
    out = []
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b), key=str):
            if k not in a or k not in b:
                out.append(f"{path}/{k}: {'missing' if k not in b else 'added'}")
            else:
                out += diff(a[k], b[k], f"{path}/{k}")
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append(f"{path}: {len(a)} items vs {len(b)}")
        for i, (x, y) in enumerate(zip(a, b)):
            out += diff(x, y, f"{path}[{i}]")
    elif isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool):
        if abs(a - b) > 1e-6:
            out.append(f"{path}: {a} vs {b}")
    elif a != b:
        out.append(f"{path}: {json.dumps(a)[:80]} vs {json.dumps(b)[:80]}")
    return out


def fixtures(out):
    out = os.path.realpath(out)
    pics = os.path.join(out, "pics")
    os.makedirs(pics, exist_ok=True)
    ppstudio = env_bin("PP_PPSTUDIO", os.path.join(ROOT, "target/release/ppstudio"))
    made = {}
    for name, make, eye in (("scenes3", scenes3_spec, "FX"), ("long4k", long4k_spec, "Anim 4")):
        spec, cameras = make(pics)
        sp = os.path.join(pics, f"{name}.json")
        json.dump(spec, open(sp, "w"))
        built = os.path.join(out, f"{name}.built.ppstudio")
        subprocess.run([ppstudio, "build", sp, built], check=True, stdout=subprocess.DEVNULL)
        asked = os.path.join(out, f"{name}.asked.ppstudio")
        with_cameras(built, asked, cameras)
        os.remove(built)
        t = time.monotonic()
        saved = studio_resave(out, asked, f"fx-{name}", eye)
        final = os.path.join(out, f"{name}.ppstudio")
        shutil.move(saved, final)
        a, b = timeline_view(asked), timeline_view(final)
        d = diff(a, b)
        made[name] = {"bytes": os.path.getsize(final), "studioSecs": round(time.monotonic() - t, 1),
                      "keptAsAsked": not d, "diffs": d[:40]}
        print(name, json.dumps(made[name])[:600], flush=True)
    json.dump(made, open(os.path.join(out, "made.json"), "w"), indent=1)
    return made


# ------------------------------------------------------------------------------------------
# the current app's own exports (the reference)

# what the page sends for an export's sound, kept (base64) as it goes
AUDIO_HOOK = r"""
if (window.__b3) return true;
// (the IPC's invoke can't be replaced: raw-body commands go out by fetch to ipc://)
window.__b3 = { audio: [], begin: [], urls: [] };
const f0 = window.fetch.bind(window);
window.fetch = async (input, init) => {
  const url = String(input && input.url || input);
  if (url.startsWith('ipc:') || url.includes('ipc.localhost')) {
    window.__b3.urls.push(url.slice(-40));
    // Save as's dialog answered (never shown): the path set in window.__b3.saveAs
    if (window.__b3.saveAs && /plugin%3Adialog%7Csave$|plugin:dialog\|save$/.test(url))
      return new Response(JSON.stringify(window.__b3.saveAs),
        { headers: { 'Tauri-Response': 'ok', 'Content-Type': 'application/json' } });
    const body = init && init.body;
    if (url.endsWith('/export_audio') && body) {
      const u = body instanceof Uint8Array ? body : new Uint8Array(body.buffer || body);
      let s = '';
      for (let i = 0; i < u.length; i += 0x8000) s += String.fromCharCode.apply(null, u.subarray(i, i + 0x8000));
      window.__b3.audio.push(btoa(s));
    }
    if (url.endsWith('/export_begin') && body) {
      try { window.__b3.begin.push(JSON.parse(typeof body === 'string' ? body : new TextDecoder().decode(body)).spec); } catch (e) {}
    }
  }
  return f0(input, init);
};
return true;
"""

PICK = r"""
const [label, text] = arguments;
const s = document.querySelector(`select[aria-label="${label}"]`);
if (!s) return 'no select ' + label;
const i = [...s.options].findIndex((o) => o.textContent.trim().startsWith(text));
if (i < 0) return 'no option ' + text + ' in ' + [...s.options].map((o) => o.textContent.trim()).join('|');
s.selectedIndex = i;
s.dispatchEvent(new Event('change', { bubbles: true }));
s.dispatchEvent(new Event('input', { bubbles: true }));
return true;
"""

OPEN_EXPORT = r"""
const b = [...document.querySelectorAll('button')].find((x) => x.querySelector('b')?.textContent.trim() === 'Animation…');
if (b) { b.click(); return true; }
const menu = [...document.querySelectorAll('.export > button.act')][0];
menu?.click();
return false;
"""

DIALOG = r"""
const d = document.querySelector('dialog.export-dialog');
if (!d) return null;
const fmt = [...d.querySelectorAll('[role=radio]')].find((x) => x.querySelector('b')?.textContent.trim() === arguments[0]);
if (!fmt) return 'no format';
fmt.click();
return true;
"""

GO = r"""
const d = document.querySelector('dialog.export-dialog');
const b = d && [...d.querySelectorAll('button.go')].find((x) => /Export/.test(x.textContent));
if (!b || b.disabled) return false;
b.click();
return true;
"""


def studio_save_as(s, path, secs=30):
    """Ctrl+S with Save as's dialog answered by `path` (a joined project has no file)."""
    s.js(AUDIO_HOOK)
    s.js("window.__b3.saveAs = arguments[0]; return true;", path)
    own = s.project
    before = os.stat(own).st_mtime_ns if own and os.path.exists(own) else None
    s.js("document.body.dispatchEvent(new KeyboardEvent('keydown', {key: 's', code: 'KeyS', ctrlKey: true, bubbles: true})); return true;")
    t = time.monotonic()
    while time.monotonic() - t < secs:
        # (a project joined keeps the file the app had open: saved there)
        if before is not None and os.stat(own).st_mtime_ns != before:
            time.sleep(0.5)
            shutil.copy(own, path)
            return path
        if os.path.exists(path) and time.monotonic() - t > 1.0:
            time.sleep(0.5)
            return path
        time.sleep(0.1)
    urls = s.js("return window.__b3.urls.slice(-8);")
    note = s.js("return document.body.innerText.match(/Couldn.t save[^\\n]*|Saved[^\\n]*/)?.[0] || null;")
    raise TimeoutError(f"the current app didn't save to {path}: {urls} {note}")


def studio_pick(s, label, text):
    r = s.js(PICK, label, text)
    if r is not True:
        raise RuntimeError(r)
    time.sleep(0.4)


def studio_export(s, fmt, rng, size=None, secs=1800):
    """One export through the current app's dialog: `fmt` its label ("PNG sequence", "MP4
    video"), `rng` the Frames option's start ("This cut", "This scene", "Everything")."""
    for _ in range(50):
        if s.js(OPEN_EXPORT):
            break
        time.sleep(0.2)
    try:
        s.until("return !!document.querySelector('dialog.export-dialog');", 10)
    except TimeoutError:
        dis = s.js("const b = document.querySelector('.export > button.act'); return b && b.disabled;")
        raise RuntimeError(f"no export dialog (the Export button {'disabled' if dis else 'did nothing'})") from None
    r = s.js(DIALOG, fmt)
    if r is not True:
        raise RuntimeError(f"export dialog: {r}")
    time.sleep(0.2)
    studio_pick(s, "Frames", rng)
    if size:
        studio_pick(s, "Size", size)
    if not s.js(GO):
        raise RuntimeError("Export… not pressable")
    time.sleep(0.6)
    s.until("const d = document.querySelector('dialog.export-dialog');"
            "return !d || (!d.querySelector('progress') && /Couldn.t export|cancelled/.test(document.body.innerText));", secs)
    err = s.js("const m = document.body.innerText.match(/Couldn.t export[^\\n]*/); return m && m[0];")
    if s.js("return !!document.querySelector('dialog.export-dialog');"):
        s.js("const d = document.querySelector('dialog.export-dialog');"
             "[...d.querySelectorAll('button')].find((x) => x.textContent.trim() === 'Close')?.click(); return true;")
        raise RuntimeError(err or "the export didn't finish")
    time.sleep(0.5)


RANGES = {"cut": "This cut", "scene": "This scene", "all": "Everything"}


def ref_jobs(fixture):
    """(scene, cut, range) exports per fixture: every cut of scenes3, each scene, everything;
    long4k: everything, at half size."""
    if fixture == "scenes3":
        cuts = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (1, 3), (2, 0), (2, 1)]
        jobs = [(si, ci, "cut") for si, ci in cuts]
        jobs += [(si, 0, "scene") for si in range(3)]
        jobs += [(0, 0, "all")]
        return jobs, None
    return [(0, 0, "all")], "Half"


def scenario_studio_ref(out):
    fx = env_bin("PP_B3_FIXTURES")
    ref = os.path.join(out, "ref")
    os.makedirs(ref, exist_ok=True)
    res = {}
    only = [x for x in os.environ.get("PP_B3_ONLY", "").split(",") if x]
    for fixture in ("scenes3", "long4k"):
        if only and fixture not in only:
            continue
        jobs, size = ref_jobs(fixture)
        s = phase6.Studio(env_bin("PP_STUDIO"), out, f"ref-{fixture}", project=os.path.join(fx, f"{fixture}.ppstudio"))
        exports = os.path.join(s.home, "exports")
        try:
            s.open(600)
            s.js(AUDIO_HOOK)
            scenes = s.js("return [...document.querySelector('select[aria-label=\"Scene\"]').options].map((o) => o.textContent.trim());")
            for si, ci, rng in jobs:
                tag = f"{fixture}-s{si}" + (f"c{ci}" if rng == "cut" else "") + f"-{rng}"
                studio_pick(s, "Scene", scenes[si])
                if rng == "cut":
                    cuts = s.js("return [...document.querySelector('select[aria-label=\"Cut\"]').options].map((o) => o.textContent.trim());")
                    studio_pick(s, "Cut", cuts[ci])
                row = {}
                for fmt in ("PNG sequence", "MP4 video"):
                    shutil.rmtree(exports, ignore_errors=True)
                    os.makedirs(exports, exist_ok=True)
                    s.js("window.__b3.audio = []; window.__b3.begin = []; window.__b3.urls = []; return true;")
                    t = time.monotonic()
                    try:
                        studio_export(s, fmt, RANGES[rng], size)
                    except RuntimeError as e:
                        row[fmt] = {"error": str(e)}
                        continue
                    note = s.js("return window.__b3;")
                    dst = os.path.join(ref, tag)
                    os.makedirs(dst, exist_ok=True)
                    files = sorted(os.listdir(exports))
                    for f in files:
                        ext = os.path.splitext(f)[1]
                        name = f"frame_{f.rsplit('_', 1)[-1]}" if ext == ".png" else f"studio{ext}"
                        shutil.move(os.path.join(exports, f), os.path.join(dst, name))
                    if note["audio"]:
                        open(os.path.join(dst, "studio-mix.wav"), "wb").write(base64.b64decode(note["audio"][-1]))
                    row[fmt] = {"files": len(files), "secs": round(time.monotonic() - t, 1),
                                "spec": note["begin"][-1] if note["begin"] else None,
                                "mix": bool(note["audio"])}
                res[tag] = row
                print(tag, json.dumps(row)[:300], flush=True)
        finally:
            s.quit()
    json.dump(res, open(os.path.join(ref, "index.json"), "w"), indent=1)
    return res


# ------------------------------------------------------------------------------------------
# comparing an export with the reference

def png_frames(d):
    return sorted(os.path.join(d, f) for f in os.listdir(d) if f.endswith(".png") and f.startswith("frame_"))


def read_rgb(path):
    import numpy as np
    from PIL import Image
    return np.asarray(Image.open(path).convert("RGB"), dtype=np.int16)


def compare_pngs(ref_dir, got_dir, keep=None):
    """Frame by frame (RGB): the count, the largest difference, frames with a channel over 1."""
    import numpy as np
    a, b = png_frames(ref_dir), png_frames(got_dir)
    rows, worst = [], 0
    for i, (x, y) in enumerate(zip(a, b)):
        pa, pb = read_rgb(x), read_rgb(y)
        if pa.shape != pb.shape:
            rows.append({"frame": i, "size": [list(pa.shape[:2]), list(pb.shape[:2])]})
            worst = 255
            continue
        d = np.abs(pa - pb)
        m = int(d.max())
        worst = max(worst, m)
        if m > 1:
            ys, xs = np.nonzero(d.max(2) > 1)
            rows.append({"frame": i, "max": m, "mean": round(float(d.mean()), 4), "over1": int(len(xs)),
                         "box": [int(xs.min()), int(ys.min()), int(xs.max()), int(ys.max())]})
            if keep and len([r for r in rows if "max" in r]) <= 3:
                from PIL import Image
                Image.fromarray(np.where(d.max(2, keepdims=True) > 1, [255, 0, 0], [255, 255, 255]).astype(np.uint8)).save(
                    os.path.join(keep, f"diff-{i:04d}.png"))
    return {"frames": [len(a), len(b)], "sameCount": len(a) == len(b), "maxDiff": worst,
            "framesOver1": len([r for r in rows if r.get("max", 255) > 1]), "rows": rows[:12],
            "pass": len(a) == len(b) and worst <= 1}


def decode_audio(path, rate=RATE):
    """Any sound (a WAV, a video's track) as mono float at `rate`; None without one."""
    import numpy as np
    r = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-vn", "-ac", "1", "-ar", str(rate), "-f", "f32le", "-"],
                       capture_output=True)
    if r.returncode or not r.stdout:
        return None
    return np.frombuffer(r.stdout, np.float32).astype(np.float64)


def compare_audio(ref, got, rate=RATE):
    """`got` against `ref`: lengths, the lag of the correlation's peak (ms), the correlation
    there, and what's left after taking the reference away at that lag (dB below it)."""
    import numpy as np
    if ref is None or got is None:
        return {"ref": ref is not None, "got": got is not None, "pass": ref is None and got is None}
    n = 1 << int(math.ceil(math.log2(len(ref) + len(got))))
    c = np.fft.irfft(np.fft.rfft(got, n) * np.conj(np.fft.rfft(ref, n)), n)
    lag = int(np.argmax(c))
    if lag > n // 2:
        lag -= n
    a = ref[max(0, -lag):]
    b = got[max(0, lag):]
    m = min(len(a), len(b))
    a, b = a[:m], b[:m]
    ea, eb = float(np.dot(a, a)), float(np.dot(b, b))
    corr = float(np.dot(a, b) / math.sqrt(ea * eb)) if ea and eb else 0.0
    resid = b - a
    db = 10 * math.log10(max(1e-12, float(np.dot(resid, resid))) / max(1e-12, ea))
    rms = lambda x: float(np.sqrt(np.mean(x * x))) if len(x) else 0.0  # noqa: E731
    return {"secs": [round(len(ref) / rate, 4), round(len(got) / rate, 4)], "lagMs": round(lag * 1000 / rate, 2),
            "corr": round(corr, 4), "residualDb": round(db, 1), "rms": [round(rms(ref), 4), round(rms(got), 4)],
            "pass": abs(lag) * 1000 / rate <= 1.0 and corr >= 0.98 and abs(len(ref) - len(got)) / rate <= 0.05}


def probe_video(path):
    p = subprocess.run(["ffprobe", "-v", "error", "-select_streams", "v", "-count_frames", "-show_entries",
                        "stream=width,height,nb_read_frames,r_frame_rate", "-of", "json", path],
                       capture_output=True, text=True)
    return json.loads(p.stdout or "{}").get("streams")


def scenario_native_export(out):
    """PP_B3_NATIVE_EXPORTS/<tag>/: frame_NNNN.png (a PNG sequence) and native.mp4, named as
    studio-ref's folders are."""
    got_root = env_bin("PP_B3_NATIVE_EXPORTS")
    ref = os.path.join(out, "ref")
    res = {}
    for tag in sorted(os.listdir(got_root)):
        g, r = os.path.join(got_root, tag), os.path.join(ref, tag)
        if not os.path.isdir(r):
            res[tag] = {"error": "no reference"}
            continue
        row = {}
        if png_frames(g):
            keep = os.path.join(out, "diffs", tag)
            os.makedirs(keep, exist_ok=True)
            row["pixels"] = compare_pngs(r, g, keep)
        mp4 = os.path.join(g, "native.mp4")
        if os.path.exists(mp4):
            ref_mix = os.path.join(r, "studio-mix.wav")
            row["sound"] = compare_audio(decode_audio(ref_mix) if os.path.exists(ref_mix) else None, decode_audio(mp4))
            # (the two videos' tracks, both AAC: the same mix coded the same way)
            row["soundVsStudioMp4"] = compare_audio(decode_audio(os.path.join(r, "studio.mp4")), decode_audio(mp4))
            row["video"] = {"native": probe_video(mp4), "studio": probe_video(os.path.join(r, "studio.mp4"))}
            row["video"]["pass"] = row["video"]["native"] == row["video"]["studio"]
        row["pass"] = all(v.get("pass", True) for k, v in row.items() if isinstance(v, dict) and k != "soundVsStudioMp4")
        res[tag] = row
    res["pass"] = all(v.get("pass") for v in res.values() if isinstance(v, dict))
    return res


# ------------------------------------------------------------------------------------------
# each cut's frames as the current app draws them (b1-ref, one cut at a time)

def with_extra(src, dst, **extra):
    with zipfile.ZipFile(src) as zi, zipfile.ZipFile(dst, "w") as zo:
        for item in zi.infolist():
            data = zi.read(item.filename)
            if item.filename == "manifest.json":
                m = json.loads(data)
                m.setdefault("extra", {}).update(extra)
                data = json.dumps(m).encode()
            zo.writestr(item, data)


def cut_frames(project, dst):
    """`b1-ref frames` of every cut (the project opened on it, as the current app opens a
    project on the cut it was saved on): <dst>/s<scene>c<cut>/frame-<n>.png."""
    ref = env_bin("PP_B1_REF")
    with zipfile.ZipFile(project) as z:
        m = json.loads(z.read("manifest.json"))
    os.makedirs(dst, exist_ok=True)
    tmp = os.path.join(dst, "one-cut.ppstudio")
    done = {}
    for si, sc in enumerate(m["timeline"]["scenes"]):
        for ci in range(len(sc["cuts"])):
            with_extra(project, tmp, scene=si, cut=ci)
            d = os.path.join(dst, f"s{si}c{ci}")
            r = subprocess.run([ref, "frames", tmp, d], capture_output=True, text=True)
            done[f"s{si}c{ci}"] = json.loads(r.stdout)["frames"] if r.returncode == 0 else r.stderr[-300:]
    os.remove(tmp)
    json.dump(done, open(os.path.join(dst, "cuts.json"), "w"))
    return done


def studio_cut_pixels(out, project, tag, cuts=None):
    """`project` opened in the real current app; each cut chosen in its Scene / Cut menus and
    every frame stepped to (Next frame): its canvas against `b1-ref frames` of that cut. Then
    a layer's eye off and on and Ctrl+S: what it saved against `project` (nothing dropped)."""
    import b1
    ref_dir = os.path.join(out, f"{tag}-refs")
    shutil.rmtree(ref_dir, ignore_errors=True)
    lens = cut_frames(project, ref_dir)
    s = phase6.Studio(env_bin("PP_STUDIO"), out, tag, project=project)
    res = {"cuts": {}}
    got = os.path.join(out, f"{tag}-got")
    try:
        s.open(600)
        scenes = s.js("return [...document.querySelector('select[aria-label=\"Scene\"]').options].map((o) => o.textContent.trim());")
        for key, n in lens.items():
            if cuts and key not in cuts:
                continue
            si, ci = (int(x) for x in key[1:].split("c"))
            studio_pick(s, "Scene", scenes[si])
            names = s.js("return [...document.querySelector('select[aria-label=\"Cut\"]').options].map((o) => o.textContent.trim());")
            studio_pick(s, "Cut", names[ci])
            shutil.rmtree(got, ignore_errors=True)
            os.makedirs(got)
            length = s.js("const b = document.querySelector('[data-testid=\"frame\"]'); return b && b.parentElement.textContent;")
            for f in range(n):
                if f:
                    s.js("document.querySelector('button[aria-label=\"Next frame\"]').click(); return true;")
                    s.until(b1.FRAME_AT, 30, f + 1)
                time.sleep(0.25)
                px, w, h = b1.settled(s)
                open(os.path.join(got, f"frame-{f}.rgba"), "wb").write(px)
            r = subprocess.run([env_bin("PP_B1_REF"), "cmp", os.path.join(ref_dir, key), got], capture_output=True, text=True)
            row = json.loads(r.stdout) if r.returncode == 0 else {"error": r.stderr[-400:]}
            row = {"maxDiff": row.get("maxDiff"), "frames": n, "shows": length, "error": row.get("error"),
                   "bad": [x for x in row.get("frames", []) if x.get("maxDiff", 0) > 1 or "size" in x or "missing" in x][:5]}
            row["pass"] = row["maxDiff"] is not None and row["maxDiff"] <= 1
            res["cuts"][key] = row
        eye = ("const b = [...document.querySelectorAll('button')].find((x) => x.getAttribute('aria-label') === arguments[0]);"
               " b?.click(); return !!b;")
        layer = s.layer_names()[0] if s.layer_names() else None
        if layer and s.js(eye, f"Hide {layer}"):
            time.sleep(0.3)
            s.js(eye, f"Show {layer}")
            time.sleep(0.5)
            resaved = os.path.join(out, f"{tag}-studio-resaved.ppstudio")
            shutil.copy(s.save(), resaved)
            d = diff(timeline_view(project), timeline_view(resaved))
            res["resave"] = {"diffs": d[:30], "pass": not d}
    finally:
        s.quit()
        shutil.rmtree(got, ignore_errors=True)
    res["pass"] = all(v["pass"] for v in res["cuts"].values()) and res.get("resave", {}).get("pass", False)
    return res


def scenario_studio_cuts(out):
    """The reference itself checked: scenes3's cuts in the real current app against `b1-ref`."""
    return studio_cut_pixels(out, os.path.join(env_bin("PP_B3_FIXTURES"), "scenes3.ppstudio"), "sc")


def scenario_studio_reads(out):
    """Projects the native app saved (PP_B3_NATIVE_SAVED, ':'-separated) in the real current app."""
    res = {}
    for i, p in enumerate(x for x in os.environ.get("PP_B3_NATIVE_SAVED", "").split(":") if x):
        res[os.path.basename(p)] = studio_cut_pixels(out, p, f"nr{i}")
    res["pass"] = bool(res) and all(v["pass"] for v in res.values() if isinstance(v, dict))
    return res


# ------------------------------------------------------------------------------------------
# the whole scene playing in the native app's window

def scene_lengths(project):
    """Each scene's length in frames, by the current app's code (the oracle)."""
    r = subprocess.run(["node", os.path.join(HERE, "b3_oracle.mjs"), project], capture_output=True, text=True, check=True)
    o = json.loads(r.stdout)
    return [sum(x) for x in o["lengths"]]


def play_scene_once(binary, out, tag, project, hz, secs, scene_len):
    import canvas_window as cw
    m = cw.Mutter(out, hz)
    home = os.path.join(out, f"home-{tag}")
    shutil.rmtree(home, ignore_errors=True)
    try:
        app = cw.App(binary, m, out, tag, secs + 4, "animate", args=(project,),
                     env={**phase6.NOWHERE, "PENCILPILOT_HOME": home,
                          "PENCILPILOT_PLAY": "1", "PENCILPILOT_PLAY_SCENE": "1"})
        time.sleep(secs + 1)
        pss = app.pss_kib()
        st = app.wait()
    finally:
        m.stop()
        shutil.rmtree(home, ignore_errors=True)
    fr = sorted((f for f in st["frames"] if f["shownNs"]), key=lambda f: f["shownNs"])
    ch, last = [], None
    for f in fr:
        if f["sheetFrame"] != last:
            ch.append((f["shownNs"], f["sheetFrame"]))
            last = f["sheetFrame"]
    # from the second time the scene starts (the first loop's start may wait for the
    # dissolves' pictures): whole loops after that
    starts = [i for i, c in enumerate(ch) if c[1] == 0]
    first_wait = None
    if starts and fr:
        first_wait = round((ch[starts[0]][0] - fr[0]["shownNs"]) / 1e6, 1)
    # Play to the scene's second frame on screen, from the window's first frame (the project
    # opens, then PENCILPILOT_PLAY plays it: the dissolves' held pictures are made first)
    one = next((c[0] for c in ch if c[1] == 1), None)
    first_wait = round((one - fr[0]["shownNs"]) / 1e6, 1) if one and fr else None
    if len(starts) < 2:
        return {"played": False, "changes": len(ch), "starts": len(starts), "frames": [c[1] for c in ch][:60]}
    ch = ch[starts[1]:]
    steps, skipped, repeated, wrong = {}, 0, 0, []
    k, ks = 0, [0]
    for a, b in zip(ch, ch[1:]):
        d = (b[1] - a[1]) % scene_len
        steps[d] = steps.get(d, 0) + 1
        if d == 0:
            repeated += 1
        elif d > 1:
            skipped += d - 1
            wrong.append([a[1], b[1]])
        k += d
        ks.append(k)
    per = 1e9 / FPS
    offs = sorted(c[0] - kk * per for c, kk in zip(ch, ks))
    t0 = offs[len(offs) // 2]
    err = [abs(c[0] - (t0 + kk * per)) / 1e6 for c, kk in zip(ch, ks)]
    half = 500 / hz
    span = (ch[-1][0] - ch[0][0]) / 1e9
    return {"played": True, "hz": hz, "sceneFrames": scene_len, "shown": len(ch), "expected": round(span * FPS) + 1,
            "skipped": skipped, "repeated": repeated, "jumps": wrong[:10], "stepCounts": {str(a): b for a, b in steps.items()},
            "maxFrameSeen": max(c[1] for c in ch), "windowToSecondFrameMs": first_wait,
            "offScheduleMs": {"p50": round(sorted(err)[len(err) // 2], 2), "max": round(max(err), 2)},
            "halfRefreshMs": round(half, 2), "pssMiB": round((pss or 0) / 1024),
            "pass": skipped == 0 and repeated == 0 and max(err) <= half + 0.5 and max(c[1] for c in ch) == scene_len - 1}


def scenario_scene_play(out):
    """The whole scene playing in the native app's window (PENCILPILOT_PLAY with
    PENCILPILOT_PLAY_SCENE: the opened project's open scene, looping) on a headless mutter at
    165 and 60 Hz, 3 runs each: every scene frame shown once a loop, in order (the scene's
    length from the current app's code), each at its time (t0 + n / 24) within half a
    refresh; scenes3's Opening (its 3 cuts, a flash, a dissolve, cameras) and long4k's first
    scene (4K × 20, 6 cuts). Load average must be <= 3 (said in the result)."""
    binary = env_bin("PP_NATIVE")
    fx = env_bin("PP_B3_FIXTURES")
    res = {"loadBefore": os.getloadavg()[0]}
    runs = int(os.environ.get("PP_QA_RUNS", "3"))
    plays = [("scenes3", 8), ("long4k", 14)] + [(p, 14) for p in os.environ.get("PP_B3_PLAY_MORE", "").split(":") if p]
    for name, secs in plays:
        proj = name if name.endswith(".ppstudio") else os.path.join(fx, f"{name}.ppstudio")
        name = os.path.basename(name).removesuffix(".ppstudio")
        n = scene_lengths(proj)[0]
        for hz in (165, 60):
            rows = []
            for i in range(runs):
                r = play_scene_once(binary, out, f"play-{name}-{hz}-{i}", proj, hz, secs, n)
                r["load"] = os.getloadavg()[0]
                rows.append(r)
            res[f"{name}-{hz}"] = {"runs": rows, "pass": all(r.get("pass") for r in rows)}
    res["pass"] = all(v["pass"] for k, v in res.items() if isinstance(v, dict))
    return res


# ------------------------------------------------------------------------------------------
# drawing together across cuts

def structure(path):
    """A project's scenes and cuts as the session should agree on them: names, cameras,
    transitions, notes, sound and markers, and each cut's tracks by layer name (drawings
    by content)."""
    v = timeline_view(path)
    # (a track with nothing on it is the same as none; a static layer's one drawing however
    # long it's held: compared apart, `staticLengths`)
    for sc in v["scenes"]:
        for c in sc["cuts"]:
            c["tracks"] = {k: ([{"drawing": next((e["drawing"] for e in t if e["drawing"]), None)}] if k in v["static"] else t)
                           for k, t in c["tracks"].items() if any(e["drawing"] for e in t)}
    return {"scenes": v["scenes"], "static": v["static"]}


def together_cuts(out, native_hosts):
    """The native app (its engine as a member, phase6_peer_qa's `native_peer`:
    PP_NATIVE_PEER) hosts scenes3; the real current app joins and makes a layer of its own.
    The native app goes to Opening › Close and draws on Char; the current app goes to
    Chase › Jump and draws on its layer; then the native app goes to End › Fade, draws, and
    sets that cut's transition to a flash. Both save: every scene and cut, every track and
    every layer's pixels must be the same in both files, and the cuts nobody drew on as the
    project had them."""
    fx = env_bin("PP_B3_FIXTURES")
    res = {"load": phase6.load()}
    tag = "tc" if native_hosts else "ts"
    a = phase6.NativePeer(env_bin("PP_NATIVE_PEER"), out, tag)
    s = None
    try:
        proj = os.path.join(a.home, "scenes3.ppstudio")
        shutil.copy(os.path.join(fx, "scenes3.ppstudio"), proj)
        if native_hosts:
            res["open"] = a.do(cmd="open", path=proj)
            info = a.do(cmd="host", name="Nat")["state"]["info"]
            s = phase6.Studio(env_bin("PP_STUDIO"), out, tag,
                              project=os.path.join(env_bin("PP_PROJECTS"), "tiny.ppstudio"), name="Stu")
            s.open()
            s.join(info["invite"])
        else:
            s = phase6.Studio(env_bin("PP_STUDIO"), out, tag, project=proj, name="Stu")
            s.open()
            info = s.host()
            res["open"] = a.do(cmd="open", path=os.path.join(env_bin("PP_PROJECTS"), "tiny.ppstudio"))
            res["join"] = a.do(cmd="join", code=info["invite"], name="Nat")["state"]["synced"]
        time.sleep(3.0)
        res["studioScenes"] = s.js("return [...document.querySelector('select[aria-label=\"Scene\"]').options].map((o) => o.textContent.trim());")
        st = a.state()
        if native_hosts:
            char = phase6.layer_index(st, name="Char")
        else:
            # (the host's layers are the current app's: the native app draws on its own)
            a.do(cmd="new_layer")
            char = None
        a.do(cmd="op", op="Cut op: go 0 1")
        a.do(cmd="wait", ms=200)
        a.do(cmd="stroke", y=300, x0=400, x1=1200, layer=char)
        a.do(cmd="wait", ms=1500)
        # the current app: a layer of its own, in Chase › Jump
        s.js("document.querySelector('button[title=\"New layer\"]').click(); return true;")
        time.sleep(1.0)
        studio_pick(s, "Scene", "Chase")
        cuts = s.js("return [...document.querySelector('select[aria-label=\"Cut\"]').options].map((o) => o.textContent.trim());")
        studio_pick(s, "Cut", cuts[1])
        s.pen([phase6.wave(i, y0=0.5) for i in range(2)])
        time.sleep(2.0)
        a.do(cmd="op", op="Cut op: go 2 0")
        a.do(cmd="wait", ms=200)
        a.do(cmd="stroke", y=700, x0=300, x1=1500, layer=char)
        a.do(cmd="op", op="Cut op: transition 2 0 flash")
        a.do(cmd="wait", ms=3000)
        p_n = os.path.join(a.home, "native-saved.ppstudio")
        res["nativeSave"] = a.do(cmd="save", path=p_n)
        try:
            p_s = studio_save_as(s, os.path.join(out, f"{tag}-studio-saved.ppstudio"))
        except TimeoutError as e:
            res["studioSave"] = str(e)
            res["studioSounds"] = s.js("return window.__q6.ev.filter((e) => e.k === 'sound').length;")
            res["pass"] = False
            return res
        sn, ss = structure(p_n), structure(p_s)
        # (the layers: the same names in both; the current app's own is "Layer 1"-like)
        d = diff(sn, ss)
        res["structureDiffs"] = d[:30]
        res["sameStructure"] = not d
        names = sorted(set(phase6.project_pixels(p_n)[0]) & set(phase6.project_pixels(p_s)[0]))
        res["sharedLayers"] = names
        res["pixels"] = phase6.compare_projects(p_s, p_n, names)
        # what changed against the project: the drawn cuts (and the flash) only
        base = structure(os.path.join(fx, "scenes3.ppstudio"))
        changed = []
        for si, sc in enumerate(sn["scenes"]):
            for ci, c in enumerate(sc["cuts"]):
                b = base["scenes"][si]["cuts"][ci] if si < len(base["scenes"]) and ci < len(base["scenes"][si]["cuts"]) else None
                if b != c:
                    changed.append([si, ci, c["name"], diff(b, c)[:6]])
        res["changedCuts"] = changed
        res["onlyDrawnCutsChanged"] = sorted((x[0], x[1]) for x in changed) == [(0, 1), (1, 1), (2, 0)]
        res["pass"] = res["sameStructure"] and res["onlyDrawnCutsChanged"] and \
            res["pixels"]["samePremul1"] and len(names) >= 4
    finally:
        if s:
            s.quit()
        a.quit()
    return res


def scenario_together_cuts(out):
    """together_cuts with the native app hosting."""
    return together_cuts(out, True)


def scenario_together_cuts_studio_hosts(out):
    """together_cuts with the current app hosting (the native app joins)."""
    return together_cuts(out, False)


# ------------------------------------------------------------------------------------------

def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    if sys.argv[1] != "--inner":
        # its own D-Bus session that starts no services (no portal, no notifications), no display
        out = os.path.realpath(sys.argv[2])
        os.makedirs(out, exist_ok=True)
        env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY")}
        env.update(phase6.NOWHERE)
        os.execvpe("dbus-run-session", ["dbus-run-session", "--config-file", phase6.bus_conf(out), "--",
                                        sys.executable, "-I", os.path.realpath(__file__), "--inner"] + sys.argv[1:], env)
    cmd, out = sys.argv[2], sys.argv[3]
    sys.argv = sys.argv[1:]
    if cmd == "fixtures":
        fixtures(out)
        return
    if cmd == "cutframes":
        # b3_studio.py cutframes <out-dir> <project>
        print(json.dumps(cut_frames(sys.argv[3], out)))
        return
    if cmd != "run":
        sys.exit(__doc__)
    names = sys.argv[3:] or [n[len("scenario_"):].replace("_", "-") for n in globals() if n.startswith("scenario_")]
    res = {}
    for n in names:
        f = globals()["scenario_" + n.replace("-", "_")]
        t = time.monotonic()
        try:
            r = f(out)
        except Exception as e:  # noqa: BLE001 (a scenario's failure is its result)
            import traceback
            r = {"error": repr(e), "trace": traceback.format_exc()[-1500:]}
        r["secs"] = round(time.monotonic() - t, 1)
        res[n] = r
        json.dump(r, open(os.path.join(out, f"{n}.json"), "w"), indent=1)
        print(n, json.dumps(r)[:1500], flush=True)
    json.dump(res, open(os.path.join(out, "b3.json"), "w"), indent=1)


if __name__ == "__main__":
    main()
