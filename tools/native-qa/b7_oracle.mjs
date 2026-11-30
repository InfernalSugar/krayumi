#!/usr/bin/env node
// Phase 7 batch 7 QA: the current app's own code, run as it is (node strips the types), as
// the oracle for the native colouring, palettes, harmonies, lasso outline, line-layer
// geometry and text layout:
//
//   packages/paint/src: harmony.ts, lasso-path.ts, lines.ts, text.ts
//   apps/studio/src/lib: colour.ts (with frametools.ts, timeline.ts), palettes.ts
//
//   node tools/native-qa/b7_oracle.mjs [cases-per-kind] > target/b7qa/oracle.json
//
// Each case is its inputs and the current app's answer, from a fixed seed (the same file
// every run); `apps/native/tests/b7_oracle_qa.rs` (PP_B7_ORACLE=<that file>) gives the
// native functions the same inputs and compares.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const N = +(process.argv[2] || 400);

const dir = fs.mkdtempSync(path.join(process.env.PP_QA_TMP || os.tmpdir(), 'b7-oracle-'));
for (const src of [path.join(root, 'packages/paint/src'), path.join(root, 'apps/studio/src/lib')]) {
	for (const f of fs.readdirSync(src).filter((f) => f.endsWith('.ts') && !f.endsWith('.test.ts'))) {
		const t = fs.readFileSync(path.join(src, f), 'utf8');
		fs.writeFileSync(path.join(dir, f), t.replace(/from '\.\/([\w-]+)(\.js)?'/g, "from './$1.ts'"));
	}
}
const imp = (f) => import(pathToFileURL(path.join(dir, f)).href);
const harm = await imp('harmony.ts');
const lasso = await imp('lasso-path.ts');
const ln = await imp('lines.ts');
const tx = await imp('text.ts');
const col = await imp('colour.ts');
const pal = await imp('palettes.ts');
fs.rmSync(dir, { recursive: true, force: true });

let seed = 0x5eed_b7;
function rnd() {
	seed |= 0;
	seed = (seed + 0x6d2b79f5) | 0;
	let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
	t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
	return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const int = (a, b) => a + Math.floor(rnd() * (b - a + 1));
const num = (a, b) => a + rnd() * (b - a);
const f32 = (v) => Math.fround(v);
const pick = (xs) => xs[Math.floor(rnd() * xs.length)];
const hex = () => '#' + [0, 0, 0].map(() => int(0, 255).toString(16).padStart(2, '0')).join('');
const out = {};

// ---- harmonies ----
out.harmony = [];
for (let k = 0; k < N; k++) {
	const c = pick([hex(), hex(), '#808080', '#000000', '#ffffff', '#ff0000', hex()]);
	for (const h of harm.HARMONIES) out.harmony.push({ hex: c, kind: h.id, want: harm.harmony(c, h.id) });
}
out.harmonies = harm.HARMONIES;

// ---- a model sheet's flat colours ----
function sheet() {
	const w = int(8, 64), h = int(8, 64);
	const px = new Uint8Array(w * h * 4).fill(255);
	const cols = Array.from({ length: int(1, 8) }, () => [int(0, 255), int(0, 255), int(0, 255)]);
	for (let r = 0; r < int(1, 10); r++) {
		const [x0, y0] = [int(0, w - 1), int(0, h - 1)];
		const [x1, y1] = [int(x0, w), int(y0, h)];
		const c = pick(cols);
		const jit = rnd() < 0.3 ? 6 : 0;
		const alpha = rnd() < 0.1 ? int(0, 200) : 255;
		for (let y = y0; y < y1; y++)
			for (let x = x0; x < x1; x++) {
				const i = (y * w + x) * 4;
				px[i] = Math.max(0, Math.min(255, c[0] + int(-jit, jit)));
				px[i + 1] = Math.max(0, Math.min(255, c[1] + int(-jit, jit)));
				px[i + 2] = Math.max(0, Math.min(255, c[2] + int(-jit, jit)));
				px[i + 3] = alpha;
			}
	}
	// lines
	for (let l = 0; l < int(0, 3); l++) {
		const y = int(0, h - 1);
		for (let x = 0; x < w; x++) px.set([10, 10, 10, 255], (y * w + x) * 4);
	}
	return { w, h, px: [...px] };
}
out.flat = [];
for (let k = 0; k < N; k++) {
	const s = sheet();
	const max = pick([12, 12, 3, 1]);
	const share = pick([0.004, 0.004, 0.05, 0.2]);
	out.flat.push({ ...s, max, share, want: pal.flatColours(new Uint8Array(s.px), s.w, s.h, max, share) });
}

// ---- palettes: a run of edits (as the panel makes them) ----
const names = ['Skin', '  Hair  ', '', '   ', 'x'.repeat(50), 'Skin shadow', 'Ünïcødé ✓', 'a b  c'];
out.palettes = [];
for (let k = 0; k < N; k++) {
	let list = [{ name: 'Start', colours: [{ name: 'Colour 1', hex: '#112233' }] }];
	let at = 0;
	const ops = [];
	const states = [];
	for (let n = 0; n < int(1, 40); n++) {
		const p = list[at];
		const j = p.colours.length ? int(0, p.colours.length - 1) : 0;
		const kind = pick(['add', 'add', 'add', 'set', 'rename', 'remove', 'new', 'rename-palette', 'delete', 'many']);
		let op;
		if (kind === 'add') {
			op = { kind, hex: hex() };
			list = pal.addColour(list, at, op.hex);
		} else if (kind === 'many') {
			op = { kind, hex: hex(), n: 70 };
			for (let q = 0; q < 70; q++) list = pal.addColour(list, at, op.hex);
		} else if (kind === 'set') {
			op = { kind, j, hex: hex() };
			list = pal.setColour(list, at, j, { hex: op.hex });
		} else if (kind === 'rename') {
			op = { kind, j, name: pick(names) };
			list = pal.setColour(list, at, j, { name: op.name });
		} else if (kind === 'remove') {
			op = { kind, j };
			list = pal.removeColour(list, at, j);
		} else if (kind === 'new') {
			op = { kind, name: pick(names) };
			const was = list.length;
			list = pal.addPalette(list, op.name || `Palette ${list.length + 1}`);
			if (list.length > was) at = list.length - 1;
		} else if (kind === 'rename-palette') {
			op = { kind, name: pick(names) };
			list = pal.renamePalette(list, at, op.name);
		} else {
			// (deleting the only palette: a known difference, kept apart)
			if (list.length < 2) continue;
			op = { kind };
			list = pal.removePalette(list, at);
			at = Math.max(0, at - 1);
		}
		ops.push(op);
		states.push(JSON.parse(JSON.stringify({ at, list })));
	}
	out.palettes.push({ ops, states });
}
out.read_palettes = [];
for (let k = 0; k < N; k++) {
	const raw = Array.from({ length: int(0, 4) }, () => ({
		name: pick([...names, 5, null]),
		colours: Array.from({ length: int(0, 5) }, () => ({
			name: pick([...names, undefined]),
			hex: pick([hex(), hex().toUpperCase(), 'red', '#12345', '#1234567', 7])
		}))
	}));
	out.read_palettes.push({ raw, want: pal.readPalettes(raw) });
}

// ---- the lasso fill's outline ----
const pt = (s = 200) => [f32(num(-20, s)), f32(num(-20, s))];
out.resample = [];
for (let k = 0; k < N; k++) {
	const line = Array.from({ length: int(1, 12) }, () => pt());
	const step = pick([0.5, 1, 2.5, 4, 10, f32(num(0.3, 30))]);
	out.resample.push({ line, step, want: lasso.resample(line, step) });
}
out.outline = [];
for (let k = 0; k < N; k++) {
	const n = int(1, 40);
	let p = pt();
	const pts = [];
	for (let i = 0; i < n; i++) {
		p = rnd() < 0.2 ? pt() : [f32(p[0] + num(-6, 6)), f32(p[1] + num(-6, 6))];
		pts.push({ p, corner: rnd() < pick([0, 0.1, 0.5, 1]) });
	}
	const radius = pick([0, 2, 5, 8, 20, f32(num(0, 40))]);
	out.outline.push({ pts, radius, want: lasso.lassoOutline(pts, radius), back: lasso.lassoBack(pts) });
}

// ---- colouring: walls, shapes, the best match, the seed, colour drawings' timing ----
function linesPic(w, h) {
	const px = new Uint8Array(w * h * 4);
	for (let l = 0; l < int(1, 8); l++) {
		const [x0, y0, x1, y1] = [int(0, w), int(0, h), int(0, w), int(0, h)];
		const a = pick([255, 255, 200, 97, 96, 50]);
		const n = Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0)) + 1;
		for (let i = 0; i <= n; i++) {
			const x = Math.round(x0 + ((x1 - x0) * i) / n), y = Math.round(y0 + ((y1 - y0) * i) / n);
			if (x >= 0 && y >= 0 && x < w && y < h) px[(y * w + x) * 4 + 3] = a;
		}
	}
	return px;
}
out.shapes = [];
for (let k = 0; k < N; k++) {
	const w = int(4, 48), h = int(4, 48);
	const a = linesPic(w, h), b = linesPic(w, h);
	const min = pick([96, 96, 0, 200]), grow = pick([1, 1, 0, 2]);
	const wa = col.walls(a, w, h, min, grow);
	const ra = col.regions(wa, w, h);
	const rb = col.regions(col.walls(b, w, h, min, grow), w, h);
	// the shape filled before: one of b's
	const lb = rb.sizes.length > 1 ? int(1, rb.sizes.length - 1) : 0;
	const prev = lb ? col.pixelsOf(rb.labels, lb) : new Uint32Array(0);
	const best = col.bestMatch(ra.labels, ra.sizes, prev);
	const seedAt = best.label ? col.seedIn(ra.labels, best.label, prev, w) : null;
	out.shapes.push({
		w, h, min, grow,
		a: [...a].filter((_, i) => i % 4 === 3), // (alpha only: the rest are 0)
		wall: [...wa], labels: [...ra.labels], sizes: ra.sizes,
		prev: [...prev], best, seed: seedAt
	});
}
out.colour_for = [];
const track = () => {
	const t = [];
	for (let i = 0; i < int(0, 8); i++) t.push({ drawing: pick([0, int(1, 6), int(1, 6)]), length: int(1, 4) });
	return t;
};
for (let k = 0; k < N; k++) {
	const colour = track(), line = track();
	const len = line.reduce((a, e) => a + e.length, 0);
	const frame = int(0, len + 1);
	const was = JSON.parse(JSON.stringify(colour));
	const made = [];
	let next = 100;
	const d = col.colourFor(colour, line, frame, (from) => {
		made.push(from);
		return next++;
	});
	const last = int(0, len + 2);
	out.colour_for.push({ colour: was, line, frame, want: d, made, after: colour, last, starts: col.lineStartsAfter(line, frame, last) });
}

// ---- line layers ----
let ids = 0;
function stroke(opts = {}) {
	const n = opts.n ?? pick([1, 2, 3, int(4, 30), int(4, 60)]);
	let [x, y] = pt(300);
	const pts = new Float32Array(n * 6);
	const curly = rnd() < 0.5;
	for (let i = 0; i < n; i++) {
		if (i) {
			x += curly ? num(-8, 8) : num(0, 6);
			y += curly ? num(-8, 8) : num(-1, 1);
		}
		pts.set([x, y, num(0, 1), num(-1, 1), num(-1, 1), i ? 0.008 : 0], i * 6);
	}
	const s = {
		id: `s${ids++}`,
		pts,
		brush: pick(['deevad-liner', 'pencil', 'ink']),
		color: hex(),
		size: f32(num(0.2, 3)),
		opacity: f32(num(0.1, 1)),
		radius: f32(pick([0.5, 1, 2, 5, 12, num(0.1, 30)])),
		seed: int(0, 2 ** 31)
	};
	if (rnd() < 0.3) s.reach = f32(num(0.5, 6));
	if (opts.erase ?? rnd() < 0.15) s.erase = true;
	if (rnd() < 0.15 && n > 2) {
		const a = int(0, n), b = int(0, n + 2);
		s.span = [a, b];
	}
	return s;
}
const ser = (s) => ({ ...s, pts: [...s.pts], clip: s.clip?.map(ser) });
out.lines_hit = [];
for (let k = 0; k < N; k++) {
	const list = Array.from({ length: int(1, 12) }, () => stroke());
	const rows = [];
	for (let q = 0; q < 12; q++) {
		const s = pick(list);
		const i = int(0, ln.pointCount(s) - 1) * 6;
		const [x, y] = rnd() < 0.6 ? [f32(s.pts[i] + num(-15, 15)), f32(s.pts[i + 1] + num(-15, 15))] : pt(300);
		const tol = pick([0, 3, 6, f32(num(0, 20))]);
		rows.push({ x, y, tol, want: ln.hitTest(list, x, y, tol), dist: list.map((s) => ln.distTo(s, x, y)) });
	}
	const box = { x0: f32(num(-20, 200)), y0: f32(num(-20, 200)) };
	box.x1 = f32(box.x0 + num(0, 200));
	box.y1 = f32(box.y0 + num(0, 200));
	const a = pt(300), b = rnd() < 0.3 ? a : [f32(a[0] + num(-30, 30)), f32(a[1] + num(-30, 30))];
	const r = f32(num(0.5, 20));
	out.lines_hit.push({
		strokes: list.map(ser), rows, box, inBox: ln.inBox(list, box),
		erase: { a, b, r, want: ln.eraseWhole(list, a, b, r) },
		bounds: list.map((s) => { const q = ln.bounds(s); return [q.x0, q.y0, q.x1, q.y1]; }),
		pathBox: (() => { const q = ln.pathBox(list); return q && [q.x0, q.y0, q.x1, q.y1]; })(),
		reaches: list.map((m) => list.map((s) => ln.markReaches(m, s))),
		tiles: [...ln.tilesOf(list.map((s) => ln.bounds(s)), 256, 192)]
	});
}
out.lines_edit = [];
for (let k = 0; k < N; k++) {
	const s = stroke({ erase: false });
	const max = pick([24, 24, 4, 8]);
	const hs = ln.handles(s, max);
	const h = hs.length ? int(0, hs.length - 1) : 0;
	const [dx, dy] = [f32(num(-40, 40)), f32(num(-40, 40))];
	const dragged = hs.length ? ln.dragHandle(s, hs, h, dx, dy) : null;
	const rad = f32(num(-4, 4)), cx = f32(num(0, 300)), cy = f32(num(0, 300));
	const rot = ln.rotateAbout(rad, cx, cy);
	const m = pick([
		rot.map(f32),
		[1, 0, 0, 1, f32(num(-50, 50)), f32(num(-50, 50))],
		[f32(num(0.1, 3)), 0, 0, f32(num(0.1, 3)), f32(num(-50, 50)), f32(num(-50, 50))],
		[-1, 0, 0, 1, f32(num(0, 300)), 0]
	]);
	const t = ln.transformStroke(s, m);
	out.lines_edit.push({
		stroke: ser(s), max, handles: hs, h, dx, dy,
		dragged: dragged && [...dragged.pts], rad, cx, cy, rot, m,
		moved: { pts: [...t.pts], size: t.size, radius: t.radius }
	});
}
out.lines_paste = [];
for (let k = 0; k < N; k++) {
	const list = Array.from({ length: int(1, 8) }, () => stroke({ erase: false }));
	const step = pick([12, 12, 5, f32(num(1, 30))]);
	const copied = list.filter(() => rnd() < 0.5).slice(0, 4);
	if (!copied.length) copied.push(list[0]);
	// pasted already 0..3 times
	const times = int(0, 3);
	let all = [...list];
	for (let t = 1; t <= times; t++) all = [...all, ...ln.pasteCopies(copied, t * step, t * step)];
	const want = ln.pasteOffset(all, copied, step);
	const pasted = ln.pasteCopies(copied, want, want);
	out.lines_paste.push({
		list: all.map(ser), copied: copied.map(ser), step, want,
		pasted: pasted.map((p) => ({ pts: [...p.pts], radius: p.radius, size: p.size }))
	});
}
out.lines_detach = [];
for (let k = 0; k < N; k++) {
	const list = Array.from({ length: int(2, 10) }, () => stroke());
	const moving = new Set(list.filter((s) => !s.erase && rnd() < 0.5).map((s) => s.id));
	const keep = rnd() < 0.3;
	const got = ln.detach(list, moving, keep);
	out.lines_detach.push({
		list: list.map(ser), ids: [...moving], keep,
		want: got.map((s) => ({ id: s.id, clip: (s.clip ?? []).map((c) => c.id) }))
	});
}

// ---- text ----
const words = ['Hello', 'world', 'a', 'supercalifragilistic', 'Ünï', '✓✓', 'x', '  ', '\t', 'mm', 'iiii'];
function textOf() {
	let t = '';
	for (let i = 0; i < int(0, 12); i++) t += pick(words) + pick([' ', ' ', '  ', '\n', '']);
	return t;
}
// a width per character (whole numbers: f32 and f64 agree)
const measure = (size) => (t) => [...t].reduce((a, c) => a + ((c.codePointAt(0) % 7) + 3) * size, 0) / 4;
out.layout = [];
for (let k = 0; k < N; k++) {
	const s = {
		...tx.DEFAULT_TEXT,
		text: textOf(),
		size: pick([4, 8, 16, 24, 64]),
		align: pick(['left', 'center', 'right']),
		lineHeight: pick([1, 1.2, 1.5, 0.5, 2]),
		letterSpacing: pick([0, 0, 1, 4, -2, 10]),
		width: pick([0, 0, 40, 100, 200, 400, 7]),
		x: int(-100, 400), y: int(-100, 400),
		rotate: pick([0, 0, 15, -45, 90, 180, 359])
	};
	const L = tx.layoutText(s, measure(s.size));
	const w = L.width, h = L.height;
	const probes = Array.from({ length: 6 }, () => [f32(num(-200, 800)), f32(num(-200, 800))]);
	out.layout.push({
		spec: s, want: L, corners: tx.boxCorners(s, w, h, 3),
		probes: probes.map(([px, py]) => ({ px, py, inside: tx.inBox(s, w, h, px, py, 2) }))
	});
}
out.parse = [];
const vals = [1, 0, -5, 3.5, 2000, 1e6, -1e6, 'x', null, true, false, [], {}, '12', 'center', 'right', 'left', '#AbCdEf', '#12345g', '  Georgia  ', '', 1e-3];
const keys = ['text', 'font', 'size', 'color', 'bold', 'italic', 'align', 'lineHeight', 'letterSpacing', 'x', 'y', 'width', 'rotate'];
for (let k = 0; k < N; k++) {
	const o = {};
	for (const key of keys) if (rnd() < 0.6) o[key] = pick(vals);
	if (rnd() < 0.3) o.text = textOf();
	const json = rnd() < 0.05 ? pick(['[]', 'null', '7', '{', '"x"']) : JSON.stringify(o);
	out.parse.push({ json, want: tx.parseText(json) });
}
out.family = [];
const fileNames = ['My-Hand_Bold.ttf', 'a__b.otf', '_x_.woff2', 'dir/sub\\Font Name.TTF', '.ttf', 'noext', 'x.', 'Two.dots.ttf',
	'  spaced  .ttf', '___.ttf', 'ç_ü.woff', 'a'.repeat(120) + '.ttf', 'trail_ .ttf', 'Fönt-ñ.ttf'];
for (const name of fileNames) out.family.push({ name, want: tx.familyFromFile(name) });

process.stdout.write(JSON.stringify(out));
