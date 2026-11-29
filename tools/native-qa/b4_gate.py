#!/usr/bin/env python3
"""Phase 7 batch 4 ("Brushes") QA: the oracle, the import samples and the windowed runs.

    python3 -I tools/native-qa/b4_gate.py manifest <out.json>
    python3 -I tools/native-qa/b4_gate.py fixtures <dir>
    python3 -I tools/native-qa/b4_gate.py window <pencilpilot> <out-dir> [scenario ...]
    python3 -I tools/native-qa/b4_gate.py studio <out-dir>        (PP_STUDIO: the current app)
    python3 -I tools/native-qa/b4_gate.py conc <work-dir under target/>

- `manifest`: every brush the current app ships (`apps/web/static/brushes/manifest.json`, the
  list `brushes.ts` loads): ids, names, authors, categories, in order, with each file's hash.
  The completeness oracle.
- `fixtures`: small brush files of every format the current app imports, made here (nothing
  downloaded): good ones (`.myb`; `.abr` versions 1, 2 and 6 with raw, 16-bit and PackBits
  tips; `.brush` and `.brushset` zips, stored and deflated, with `__MACOSX` and QuickLook
  entries; pictures) and damaged ones (truncated, wrong versions, not zips, no pictures,
  empty). `b4_gate_oracle.mjs imports` reads them with the current app's own parsers.
- `window`: the native app in a window on its own headless mutter (canvas_window.py's
  harness): see `scenario_*` below.
- `studio`: the real current app (phase6.py's Studio driver): a sample of brushes from each
  category, a scripted pen stroke on its canvas, the canvas read back.

Nothing shows on a real screen and nothing reaches a speaker or the internet: every app runs
in its own D-Bus session on a headless mutter, without DISPLAY / WAYLAND_DISPLAY, with
PENCILPILOT_NO_SYSTEM_WINDOWS=1, PENCILPILOT_NO_SOUND=1, PENCILPILOT_RELAY=off and
PENCILPILOT_HOME in the run's folder.
"""

import hashlib
import io
import json
import os
import struct
import time
import sys
import zipfile
import zlib

HERE = os.path.dirname(os.path.realpath(__file__))
ROOT = os.path.realpath(os.path.join(HERE, "..", ".."))
BRUSHES = os.path.join(ROOT, "apps", "web", "static", "brushes")


# ---- the oracle: every brush the current app ships ----

def manifest(out):
    m = json.load(open(os.path.join(BRUSHES, "manifest.json")))
    rows = []
    for b in m["brushes"]:
        data = open(os.path.join(BRUSHES, b["id"] + ".myb"), "rb").read()
        rows.append({**b, "sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)})
    doc = {
        "source": m["source"],
        "categories": m["categories"],
        "count": len(rows),
        "perCategory": {c["id"]: sum(1 for r in rows if r["category"] == c["id"]) for c in m["categories"]},
        "brushes": rows,
    }
    with open(out, "w") as f:
        json.dump(doc, f, indent=1)
    print(f"{len(rows)} brushes in {len(m['categories'])} categories -> {out}")


# ---- small valid and damaged brush files ----

def png(w, h, rows, mode="RGBA"):
    """A PNG (8-bit, colour type 6 RGBA / 0 grey), each row filtered with a different filter."""
    ch = 4 if mode == "RGBA" else 1
    ctype = 6 if mode == "RGBA" else 0
    raw = bytearray()
    prev = bytes(w * ch)
    for y, row in enumerate(rows):
        row = bytes(row)
        f = y % 5
        out = bytearray()
        for i, v in enumerate(row):
            a = row[i - ch] if i >= ch else 0
            b = prev[i]
            c = prev[i - ch] if i >= ch else 0
            if f == 0:
                p = 0
            elif f == 1:
                p = a
            elif f == 2:
                p = b
            elif f == 3:
                p = (a + b) // 2
            else:
                pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
                p = a if pa <= pb and pa <= pc else b if pb <= pc else c
            out.append((v - p) & 255)
        raw.append(f)
        raw += out
        prev = row

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, ctype, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b""))


def blob(w, h, seed, hard=False):
    """A grey brush picture, 255 = paint: a lumpy round blob with speckles."""
    import math
    import random
    r = random.Random(seed)
    lumps = [(r.uniform(0, 6.283), r.uniform(0.75, 1.0)) for _ in range(7)]
    px = bytearray(w * h)
    for y in range(h):
        for x in range(w):
            dx, dy = (x + 0.5) / w * 2 - 1, (y + 0.5) / h * 2 - 1
            d = math.hypot(dx, dy)
            a = math.atan2(dy, dx)
            edge = sum(k * max(0, math.cos(a - t)) for t, k in lumps) / 3 + 0.45
            v = 1.0 if d < edge * 0.8 else max(0.0, 1 - (d - edge * 0.8) / 0.25)
            if hard:
                v = 1.0 if v > 0.5 else 0.0
            if r.random() < 0.08:
                v *= 0.3
            px[y * w + x] = round(min(1, v) * 255)
    return px


def packbits_rows(w, h, px):
    """PackBits rows as Photoshop writes them: (row byte counts, rows)."""
    rows = []
    for y in range(h):
        row = px[y * w:(y + 1) * w]
        out = bytearray()
        i = 0
        while i < len(row):
            j = i
            while j + 1 < len(row) and row[j + 1] == row[i] and j - i < 127:
                j += 1
            if j - i >= 2:
                out += bytes([(257 - (j - i + 1)) & 255, row[i]])
                i = j + 1
            else:
                k = i
                while k < len(row) and k - i < 128 and not (k + 2 < len(row) and row[k] == row[k + 1] == row[k + 2]):
                    k += 1
                out += bytes([k - i - 1]) + bytes(row[i:k])
                i = k
        rows.append(bytes(out))
    return rows


def abr_sample(w, h, px, depth=8, rle=False):
    """A sampled tip after its bounds: bounds, depth, compression, data."""
    b = struct.pack(">iiii", 3, 5, 3 + h, 5 + w) + struct.pack(">H", depth)
    if rle:
        rows = packbits_rows(w, h, px)
        b += b"\x01" + b"".join(struct.pack(">H", len(r)) for r in rows) + b"".join(rows)
    elif depth == 16:
        b += b"\x00" + b"".join(bytes([v, 0x5A]) for v in px)
    else:
        b += b"\x00" + bytes(px)
    return b


def abr12(version, tips, junk_first=True):
    out = struct.pack(">HH", version, len(tips) + (1 if junk_first else 0))
    if junk_first:  # a computed brush (type 1): skipped
        body = b"\x00" * 14
        out += struct.pack(">HI", 1, len(body)) + body
    for i, (w, h, px, depth, rle) in enumerate(tips):
        body = struct.pack(">IH", 0, 25)
        if version == 2:
            name = f"Tip {i}".encode("utf-16-be")
            body += struct.pack(">I", len(name) // 2) + name
        body += b"\x01" + b"\x00" * 8 + abr_sample(w, h, px, depth, rle)
        out += struct.pack(">HI", 2, len(body)) + body
    return out


def abr6(tips, sub=2):
    items = b""
    for w, h, px, depth, rle in tips:
        item = b"\x11" * (47 if sub == 1 else 301) + abr_sample(w, h, px, depth, rle)
        pad = (-len(item)) % 4
        items += struct.pack(">I", len(item)) + item + b"\x00" * pad
    samp = b"8BIMsamp" + struct.pack(">I", len(items)) + items
    patt = b"8BIMpatt" + struct.pack(">I", 3) + b"abc" + b"\x00"  # odd size: padded
    desc = b"8BIMdesc" + struct.pack(">I", 8) + b"\x00" * 8
    return struct.pack(">HH", 6, sub) + patt + samp + desc


def rgba_of(w, h, grey, white_is_paint, alpha=False):
    rows = []
    for y in range(h):
        row = bytearray()
        for x in range(w):
            v = grey[y * w + x]
            if alpha:
                row += bytes([20, 20, 20, v])
            elif white_is_paint:
                row += bytes([v, v, v, 255])
            else:
                row += bytes([255 - v, 255 - v, 255 - v, 255])
        rows.append(row)
    return rows


def zip_of(entries, method=zipfile.ZIP_DEFLATED):
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w") as z:
        for name, data in entries:
            z.writestr(zipfile.ZipInfo(name, (2024, 1, 1, 0, 0, 0)), data, compress_type=method)
    return b.getvalue()


def fixtures(d):
    os.makedirs(d, exist_ok=True)
    good, bad = {}, {}
    liner = json.load(open(os.path.join(BRUSHES, "deevad-liner.myb")))
    liner["settings"]["radius_logarithmic"]["base_value"] = 1.4
    liner["settings"]["opaque"]["base_value"] = 0.7
    good["Inky liner.myb"] = json.dumps(liner, indent=4).encode()
    soft = json.load(open(os.path.join(BRUSHES, "deevad-airbrush.myb")))
    soft["comment"] = "a comment and unknown keys are kept"
    soft["settings"]["hardness"] = {"base_value": 0.2, "inputs": {}}
    good["soft air.myb"] = json.dumps(soft).encode()
    t1 = (24, 20, blob(24, 20, 1), 8, False)
    t2 = (40, 33, blob(40, 33, 2), 8, True)
    t3 = (17, 31, blob(17, 31, 3, hard=True), 16, False)
    good["Old tips.abr"] = abr12(1, [t1, t2])
    good["Named tips.abr"] = abr12(2, [t1, t2, t3])
    good["Photoshop six.abr"] = abr6([t2, t1, t3])
    good["Six short.abr"] = abr6([t1], sub=1)
    big = (600, 400, blob(600, 400, 4), 8, True)
    good["Huge tip.abr"] = abr6([big])
    good["Fifty tips.abr"] = abr6([(8 + i % 5, 9, blob(8 + i % 5, 9, 100 + i), 8, i % 2 == 0) for i in range(50)])
    shape = blob(64, 64, 5)
    grain = blob(96, 96, 6)
    shape_png = png(64, 64, rgba_of(64, 64, shape, True))
    grain_png = png(96, 96, rgba_of(96, 96, grain, True))
    good["One brush.brush"] = zip_of([("Brush.archive", b"bplist00 not read"), ("Shape.png", shape_png),
                                      ("Grain.png", grain_png), ("QuickLook/Thumbnail.png", shape_png)])
    good["Shape only stored.brush"] = zip_of([("Shape.png", shape_png)], zipfile.ZIP_STORED)
    set_entries = [("brushset.plist", b"<plist/>")]
    for i, k in enumerate(["AAAA-1", "BBBB-2", "CCCC-3"]):
        s = blob(48 + i * 8, 48, 10 + i)
        set_entries.append((f"{k}/Shape.png", png(48 + i * 8, 48, rgba_of(48 + i * 8, 48, s, True))))
        if i != 1:
            set_entries.append((f"{k}/Grain.PNG", grain_png))
        set_entries.append((f"__MACOSX/{k}/._Shape.png", b"\x00\x05\x16\x07junk"))
        set_entries.append((f"{k}/QuickLook/Thumbnail.png", shape_png))
    good["Three set.brushset"] = zip_of(set_entries)
    many = [(f"B{i:02d}/Shape.png", png(16, 16, rgba_of(16, 16, blob(16, 16, 200 + i), True))) for i in range(45)]
    good["Forty five.brushset"] = zip_of(many)
    good["alpha tip.png"] = png(50, 40, rgba_of(50, 40, blob(50, 40, 7), False, alpha=True))
    good["dark on white.png"] = png(30, 30, rgba_of(30, 30, blob(30, 30, 8), False))
    grey_rows = [bytes(255 - v for v in blob(20, 20, 9)[y * 20:(y + 1) * 20]) for y in range(20)]
    good["grey tip.png"] = png(20, 20, grey_rows, mode="L")
    good["A name far longer than thirty characters for sure.myb"] = good["soft air.myb"]

    # damaged
    m = good["Inky liner.myb"]
    bad["half.myb"] = m[: len(m) // 2]
    bad["not json.myb"] = b"version 2\nradius_logarithmic 1.2\n"
    bad["no settings.myb"] = b'{"version": 3, "comment": "nothing"}'
    bad["settings array.myb"] = b'{"version": 3, "settings": 5}'
    bad["empty.myb"] = b""
    bad["binary.myb"] = bytes(range(256)) * 4
    bad["empty.abr"] = b""
    bad["one byte.abr"] = b"\x00"
    bad["version five.abr"] = struct.pack(">HH", 5, 1) + b"\x00" * 30
    bad["version eleven.abr"] = struct.pack(">HH", 11, 1) + b"\x00" * 30
    a6 = good["Photoshop six.abr"]
    bad["cut six.abr"] = a6[: len(a6) * 2 // 3]
    a1 = good["Old tips.abr"]
    bad["cut one.abr"] = a1[: len(a1) - 40]
    bad["no tips.abr"] = abr12(2, [])
    bad["huge bounds.abr"] = struct.pack(">HH", 6, 2) + b"8BIMsamp" + struct.pack(">I", 400) + struct.pack(">I", 380) + \
        b"\x00" * 301 + struct.pack(">iiii", 0, 0, 900000, 900000) + b"\x00\x08\x00" + b"\x00" * 60
    bad["count lies.abr"] = struct.pack(">HH", 1, 60000) + b"\x00\x02\xff\xff\xff\xff"
    bad["not a zip.brush"] = b"PK\x03\x04 but nothing else here at all"
    bad["no pictures.brush"] = zip_of([("Brush.archive", b"bplist00")])
    bad["only quicklook.brushset"] = zip_of([("X/QuickLook/Thumbnail.png", shape_png)])
    z = good["One brush.brush"]
    bad["cut zip.brush"] = z[: len(z) - 30]
    bad["bad png.brush"] = zip_of([("Shape.png", b"\x89PNG\r\n\x1a\nnope")])
    bad["text.png"] = b"this is not a picture"
    bad["unknown.kpp"] = b"something else"
    bad["zip bomb.brush"] = zip_of([("Shape.png", b"\x00" * (40 << 20))])
    for kind, files in (("good", good), ("bad", bad)):
        os.makedirs(os.path.join(d, kind), exist_ok=True)
        for name, data in files.items():
            with open(os.path.join(d, kind, name), "wb") as f:
                f.write(data)
    print(f"{len(good)} good and {len(bad)} damaged brush files -> {d}")


# ---- the real current app: a sample of brushes, a scripted stroke ----

STROKE = r"""
const [pts, gapMs] = arguments;
const done = arguments[arguments.length - 1];
const vp = document.querySelector('.viewport');
const c = document.querySelector('canvas[aria-label^="Drawing canvas"]');
const r = c.getBoundingClientRect();
const k = r.width / c.width;
const sent = [];
const ev = (type, p) => {
  const e = new PointerEvent(type, {
    pointerId: 7, pointerType: 'pen', isPrimary: true, bubbles: true, cancelable: true,
    composed: true, clientX: r.left + p[0] * k, clientY: r.top + p[1] * r.height / c.height,
    pressure: p[2], tiltX: p[3], tiltY: p[4], width: 1, height: 1,
    button: type === 'pointermove' ? -1 : 0, buttons: type === 'pointerup' ? 0 : 1 });
  vp.dispatchEvent(e);
  sent.push({type, clientX: e.clientX, clientY: e.clientY, pressure: e.pressure,
             tiltX: e.tiltX, tiltY: e.tiltY, t: e.timeStamp});
};
(async () => {
  for (let i = 0; i < pts.length; i++) {
    ev(i ? 'pointermove' : 'pointerdown', pts[i]);
    await new Promise((res) => setTimeout(res, gapMs));
  }
  const l = pts[pts.length - 1];
  ev('pointerup', [l[0], l[1], 0, 0, 0]);
  done({sent, rect: [r.left, r.top, r.width, r.height], w: c.width, h: c.height,
        dpr: window.devicePixelRatio});
})().catch((e) => done({err: String(e)}));
"""


def deterministic(bid):
    """Brushes whose dabs don't depend on a random seed or the paint under them: those a
    stroke on a line layer (a random seed each stroke in the current app) can be checked on."""
    s = json.load(open(os.path.join(BRUSHES, bid + ".myb"))).get("settings", {})
    for k, v in s.items():
        if "random" in (v.get("inputs") or {}):
            return False
        if k in ("offset_by_random", "radius_by_random", "tracking_noise", "smudge") and (
                v.get("base_value", 0) > 0 or v.get("inputs")):
            return False
    return True


def studio_sample():
    m = json.load(open(os.path.join(BRUSHES, "manifest.json")))
    out = []
    for c in m["categories"]:
        ids = [b["id"] for b in m["brushes"] if b["category"] == c["id"]]
        det = [i for i in ids if deterministic(i)]
        out += (det[:2] + [i for i in ids if i not in det][:1])[:3]
    return out


def studio(out):
    sys.path.insert(0, HERE)
    import base64
    import phase6
    import b1
    binary = os.environ["PP_STUDIO"]
    os.makedirs(out, exist_ok=True)
    n = 90
    import math
    pts = []
    for i in range(n + 1):
        t = i / n
        pts.append([300 + t * 900, 500 + math.sin(t * 9) * 160, 0.1 + 0.85 * math.sin(t * math.pi),
                    # (no tilt: WebKit's synthetic pen events don't keep the tilt they're given)
                    0, 0])
    results = []
    ids = os.environ.get("PP_B4Q_BRUSHES")
    ids = ids.split(",") if ids else studio_sample()
    real_dump = phase6.json.dump
    for bid in ids:
        for attempt in range(2):
            try:
                results.append(studio_one(binary, out, bid, pts, real_dump))
                break
            except Exception as e:  # (WebDriver now and then drops a call: once more)
                print(bid, "attempt", attempt, "failed:", repr(e)[:200], flush=True)
                if attempt:
                    results.append({"id": bid, "error": repr(e)[:400]})
        json.dump({"pts": pts, "runs": results}, open(os.path.join(out, "studio.json"), "w"), indent=1)


def studio_one(binary, out, bid, pts, real_dump):
    import phase6
    import b1
    if True:
        def dump(obj, f, *a, **kw):
            if isinstance(obj, dict) and "shareName" in obj:
                obj = {**obj, "defaultBrush": bid}
            return real_dump(obj, f, *a, **kw)
        phase6.json.dump = dump
        s = phase6.Studio(binary, out, "b4q", size="1920x1080")
        phase6.json.dump = real_dump
        try:
            # a new HD canvas (the home's template; never "Open…", which asks the system)
            s.until("return document.readyState === 'complete' && "
                    "[...document.querySelectorAll('button.template')].some((b) => b.textContent.includes('HD video'))", 120)
            s.js("[...document.querySelectorAll('button.template')].find((b) => b.textContent.includes('HD video')).click(); return true;")
            s.until(phase6.STUDIO_READY, 180)
            time.sleep(3.0)
            before = b1.read_canvas(s)
            r = s.js_async(STROKE, pts, 4)
            if isinstance(r, dict) and r.get("err"):
                raise RuntimeError(r["err"])
            time.sleep(2.0)
            after = b1.read_canvas(s)
            picked = s.js("return [...document.querySelectorAll('button')].filter((b) => b.getAttribute('aria-pressed') === 'true').map((b) => b.title).filter(Boolean);")
            w, h = r["w"], r["h"]
            name = f"studio-{bid}"
            open(os.path.join(out, name + ".after.rgba"), "wb").write(after[0])
            open(os.path.join(out, name + ".before.rgba"), "wb").write(before[0])
            print(bid, "drawn", len(r["sent"]), "events", flush=True)
            return {"id": bid, **r, "picked": picked}
        finally:
            s.quit()


# ---- the native app in a window: pen budgets, the outline, startup, memory ----

def wait_quiet(limit=3.0, secs=600):
    """Timing only at load 3 or less (another agent builds on this machine)."""
    t = time.monotonic()
    while os.getloadavg()[0] > limit and time.monotonic() - t < secs:
        time.sleep(5)
    return os.getloadavg()[0]


def home_with(out, tag, settings):
    """A PENCILPILOT_HOME of the run's own, with these settings."""
    h = os.path.join(out, f"home-{tag}")
    import shutil
    shutil.rmtree(h, ignore_errors=True)
    os.makedirs(os.path.join(h, "config"))
    if settings:
        json.dump(settings, open(os.path.join(h, "config", "settings.json"), "w"))
    return h


def app_env(home):
    return {"PENCILPILOT_HOME": home, "PENCILPILOT_NO_SYSTEM_WINDOWS": "1", "PENCILPILOT_NO_SOUND": "1",
            "PENCILPILOT_RELAY": "off"}


TYPE = {c: ord(c) for c in "abcdefghijklmnopqrstuvwxyz0123456789 "}


def pick_brush(cw, inp, where, query):
    """The Brushes tab (Draw): the search, the query typed, the first brush it finds."""
    inp.to(*where["search"])
    inp.button(cw.BTN_LEFT, True)
    time.sleep(0.03)
    inp.button(cw.BTN_LEFT, False)
    time.sleep(0.2)
    for c in query:
        k = inp.dbus.UInt32(TYPE[c])
        inp.s.NotifyKeyboardKeysym(k, True)
        inp.s.NotifyKeyboardKeysym(k, False)
        time.sleep(0.05)
    inp.key("Escape")
    time.sleep(0.6)  # (its pictures are drawn off the window's thread)
    at = next(p["at"] for p in where["picks"] if p["query"] == query)
    inp.to(*at)
    inp.button(cw.BTN_LEFT, True)
    time.sleep(0.03)
    inp.button(cw.BTN_LEFT, False)
    time.sleep(0.5)


def pen_run(cw, binary, out, tag, hz, project, settings=None, query=None, where=None, secs=4.0):
    """Strokes over the canvas for `secs` (the pointer every 2 ms), the project open, the brush
    picked by `query`: the rate, pen to screen, and each stroke's end (the button up to the
    first frame shown after it)."""
    home = home_with(out, tag, settings)
    m = cw.Mutter(out, hz)
    try:
        app = cw.App(binary, m, out, tag, secs + 14, "draw", args=[project] if project else [],
                     env=app_env(home))
        time.sleep(4.0)
        inp = cw.Input()
        if query:
            pick_brush(cw, inp, where, query)
        ups = []
        t0 = cw.mono_ns()
        k = 0
        while (cw.mono_ns() - t0) < secs * 1e9:
            y = 180 + (k % 25) * 16
            pts = cw.line((150, y), (820, y + 50), 200)
            inp.to(*pts[0])
            time.sleep(0.02)
            inp.button(cw.BTN_LEFT, True)
            for p in pts[1:]:
                time.sleep(0.002)
                inp.to(*p)
            time.sleep(0.002)
            ups.append(cw.mono_ns())
            inp.button(cw.BTN_LEFT, False)
            time.sleep(0.03)
            k += 1
        t1 = cw.mono_ns()
        time.sleep(0.5)
        inp.stop()
        st = app.wait()
        fr = cw.frame_numbers(st, t0, t1 + 400_000_000)
        inputs = sorted((f for f in fr if f["events"] and f["shownNs"]), key=lambda f: f["shownNs"])
        shown = sorted((f for f in st["frames"] if f["shownNs"]), key=lambda f: f["drawnNs"])
        ends = []
        for u in ups:
            nxt = next((f for f in shown if f["drawnNs"] > u), None)
            if nxt:
                ends.append(round((nxt["shownNs"] - u) / 1e6, 2))
        # does it fall further behind as it goes? pen to screen (from the event time) per third
        thirds = []
        for j in range(3):
            a, b = t0 + (t1 - t0) * j / 3, t0 + (t1 - t0) * (j + 1) / 3
            part = [f for f in inputs if a <= f["receivedNs"] < b]
            lat = cw.latency(part)["fromEventTimeMs"] if part else None
            thirds.append(lat and lat["p99"])
        return {"hz": hz, "strokes": k, "rate": cw.rate(fr, hz), "latency": cw.latency(inputs),
                "p99ByThird": thirds,
                "strokeEndMs": {"p50": cw.pct(ends, 0.5), "p99": cw.pct(ends, 0.99), "max": max(ends) if ends else None},
                "budgetMs": round(1000 / hz + 4, 2), "brush": (st.get("state") or {}).get("brush")}
    finally:
        m.stop()


def med(runs, f):
    v = sorted(x for x in (f(r) for r in runs) if x is not None)
    return {"median": v[len(v) // 2], "spread": [v[0], v[-1]]} if v else None


def summarise(runs):
    return {"runs": runs, "penP99": med(runs, lambda r: r["latency"]["fromEventTimeMs"] and r["latency"]["fromEventTimeMs"]["p99"]),
            "missed": med(runs, lambda r: r["rate"].get("missed")),
            "strokeEndP99": med(runs, lambda r: r["strokeEndMs"]["p99"]),
            "p99ByThird": [r.get("p99ByThird") for r in runs]}


def window(binary, out, scenarios):
    sys.path.insert(0, HERE)
    import canvas_window as cw
    os.makedirs(out, exist_ok=True)
    project = os.environ.get("PP_B4Q_PROJECT")
    where = json.load(open(os.environ["PP_B4Q_WHERE"])) if os.environ.get("PP_B4Q_WHERE") else None
    n = int(os.environ.get("PP_B4Q_RUNS", "3"))
    res = {}
    path = os.path.join(out, "b4q-window.json")
    if os.path.exists(path):
        res = json.load(open(path))
    for sc in scenarios:
        load = wait_quiet(float(os.environ.get("PP_B4Q_LOAD_LIMIT", "3")))
        if sc == "startup":
            runs = []
            for i in range(n):
                home = home_with(out, f"start{i}", None)
                m = cw.Mutter(out, 165)
                try:
                    app = cw.App(binary, m, out, f"start{i}", 3, "draw", env=app_env(home))
                    time.sleep(2.0)
                    pss = app.pss_kib()
                    st = app.wait()
                    runs.append({"startupMs": st.get("startupToFirstFrameMs"), "pssMiB": pss and round(pss / 1024, 1)})
                finally:
                    m.stop()
            r = {"runs": runs, "startup": med(runs, lambda r: r["startupMs"]), "pss": med(runs, lambda r: r["pssMiB"]),
                 "budgetMs": 200}
        elif sc == "library-memory":
            # PSS at rest, then with every brush's picture drawn (a search finding them all,
            # the grid scrolled to its end)
            runs = []
            for i in range(n):
                home = home_with(out, f"libmem{i}", None)
                m = cw.Mutter(out, 165)
                try:
                    app = cw.App(binary, m, out, f"libmem{i}", 40, "draw", env=app_env(home))
                    time.sleep(3.0)
                    rest = app.pss_kib()
                    inp = cw.Input()
                    inp.to(*where["search"])
                    inp.button(cw.BTN_LEFT, True)
                    inp.button(cw.BTN_LEFT, False)
                    time.sleep(0.2)
                    k = inp.dbus.UInt32(TYPE["e"])
                    inp.s.NotifyKeyboardKeysym(k, True)
                    inp.s.NotifyKeyboardKeysym(k, False)
                    inp.key("Escape")
                    inp.to(1100, 400)
                    for _ in range(120):
                        inp.scroll(3)
                        time.sleep(0.12)
                    time.sleep(2.0)
                    full = app.pss_kib()
                    inp.stop()
                    app.p.send_signal(15)
                    app.p.wait()
                    runs.append({"restMiB": round(rest / 1024, 1), "allPicturesMiB": round(full / 1024, 1),
                                 "addedMiB": round((full - rest) / 1024, 1)})
                finally:
                    m.stop()
            r = {"runs": runs, "added": med(runs, lambda r: r["addedMiB"])}
        elif sc.startswith("pen"):
            # pen-<hz>[-dot][-<query>]: the 4K × 20 layers project, the outline (or a dot)
            parts = sc.split("-")
            hz = int(parts[1])
            settings = {"cursor": "dot"} if "dot" in parts else {"cursor": "outline"}
            # (a query's spaces written as _: pen-165-oil_brush)
            q = next((p.replace("_", " ") for p in parts[2:] if p not in ("dot", "outline")), None)
            runs = [pen_run(cw, binary, out, f"{sc}-{i}", hz, project, settings, q, where) for i in range(n)]
            r = summarise(runs)
            r["budgetMs"] = round(1000 / hz + 4, 2)
        else:
            raise SystemExit(f"no scenario {sc}")
        r["loadBefore"] = round(load, 2)
        res[sc] = r
        json.dump(res, open(path, "w"), indent=1)
        print(sc, json.dumps({k: v for k, v in r.items() if k != "runs"}), flush=True)


# ---- the engine's parallel dab path against the serial one ----

def conc(work):
    """tools/native-qa/b4_conc/main.rs built twice in `work` (under target/: two small cargo
    workspaces): with crates/brush as the app builds it (hokusai-core `parallel`) and with a
    copy of crates/brush without that feature (the serial path). Every picture compared."""
    import shutil
    import subprocess
    work = os.path.realpath(work)
    shutil.rmtree(work, ignore_errors=True)
    patch = f'[patch.crates-io]\nhokusai-core = {{ path = "{ROOT}/third_party/hokusai-core" }}\n'
    os.makedirs(os.path.join(work, "ser", "brush"))
    shutil.copytree(os.path.join(ROOT, "crates", "brush", "src"), os.path.join(work, "ser", "brush", "src"))
    open(os.path.join(work, "ser", "brush", "Cargo.toml"), "w").write(
        '[package]\nname = "pencilpilot-brush"\nversion = "0.1.0"\nedition = "2024"\n[lib]\nname = "brush"\n'
        '[dependencies]\nhokusai = { version = "0.3", default-features = false, features = ["myb-json"] }\n'
        'hokusai-core = { version = "0.3" }\nrayon = "1"\n')
    for v, members, dep in (("ser", '["brush", "run"]', '{ path = "../brush" }'),
                            ("par", '["run"]', f'{{ path = "{ROOT}/crates/brush" }}')):
        os.makedirs(os.path.join(work, v, "run", "src"), exist_ok=True)
        open(os.path.join(work, v, "Cargo.toml"), "w").write(
            f'[workspace]\nmembers = {members}\nresolver = "3"\n{patch}')
        open(os.path.join(work, v, "run", "Cargo.toml"), "w").write(
            f'[package]\nname = "conc-run"\nversion = "0.1.0"\nedition = "2024"\n[dependencies]\n'
            f'pencilpilot-brush = {dep}\nhokusai = {{ version = "0.3", default-features = false, features = ["myb-json"] }}\n')
        shutil.copy(os.path.join(HERE, "b4_conc", "main.rs"), os.path.join(work, v, "run", "src", "main.rs"))
        shutil.copy(os.path.join(ROOT, "Cargo.lock"), os.path.join(work, v, "Cargo.lock"))
        subprocess.run(["cargo", "build", "--release", "--offline"], cwd=os.path.join(work, v), check=True,
                       env={**os.environ, "CARGO_BUILD_JOBS": os.environ.get("CARGO_BUILD_JOBS", "4")})
        subprocess.run([os.path.join(work, v, "target", "release", "conc-run"), BRUSHES,
                        os.path.join(work, "out-" + v)], check=True)
    names = sorted(os.listdir(os.path.join(work, "out-ser")))
    differ = [n for n in names if open(os.path.join(work, "out-ser", n), "rb").read()
              != open(os.path.join(work, "out-par", n), "rb").read()]
    print(json.dumps({"pictures": len(names), "parallelDiffersFromSerial": differ}))
    shutil.rmtree(os.path.join(work, "out-ser"))
    shutil.rmtree(os.path.join(work, "out-par"))


def main():
    if len(sys.argv) < 3:
        print(__doc__)
        sys.exit(2)
    cmd, arg = sys.argv[1], sys.argv[2]
    if cmd == "manifest":
        manifest(arg)
    elif cmd == "fixtures":
        fixtures(arg)
    elif cmd == "studio":
        studio(arg)
    elif cmd == "conc":
        conc(arg)
    elif cmd == "window":
        if os.environ.get("PP_B4Q_INNER") != "1":
            env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY")}
            env["PP_B4Q_INNER"] = "1"
            os.execvpe("dbus-run-session", ["dbus-run-session", "--", sys.executable, "-I",
                                            os.path.realpath(__file__)] + sys.argv[1:], env)
        window(os.path.realpath(arg), os.path.realpath(sys.argv[3]), sys.argv[4:])
    else:
        import b4_window  # noqa: F401  (later)
        raise SystemExit(f"unknown command {cmd}")


if __name__ == "__main__":
    main()
