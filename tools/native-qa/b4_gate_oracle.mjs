#!/usr/bin/env node
// Phase 7 batch 4 QA ("Brushes"): the current app's strokes, for the pixel gate in
// `apps/native/tests/b4_brush_gate_qa.rs`. Written apart from the builder's
// `b4_brushes.mjs`, and harder on the pen: tilt, samples with the same time stamp (dt 0), a
// long pause, a tap, steady lines at zooms other than 100 %, the size's ends (¼× and 64×),
// a heavy and a light Pen feel, a soft eraser.
//
// The engine is the current app's own build (crates/brush-wasm compiled to WebAssembly, as
// the current app loads it). The pen goes through the current app's own code, run as it is
// (node strips the types): `packages/paint/src/stabilizer.ts` and `pressure.ts`. What
// `PaintCanvas.svelte` does around them is followed line by line:
//   down:  lastT = time; stab.reset(); feed(e)
//   feed:  p = applyCurve(pressure); tx = tiltX / 90; ty = tiltY / 90
//          stab.length = stringLength(smoothing) / (fit * zoom)
//          tip = stab.push(x, y, p); if (!tip) return
//          dt = max(0, (time - lastT) / 1000); lastT = time
//          strokeTo(tip.x, tip.y, tip.p, tx, ty, dt)
//   up:    (the up event itself isn't fed) catchUp(): strokeTo(q…, 0, 0, 0.004); endStroke
// and the brush is set up as `apply()` does (setSizeScale, setOpacity, setColor, setEraser),
// textured as `brush-textures.ts` `styleStrokes` does (only Hair strands has strands by
// default: BRUSH_DEFAULTS).
//
//   CARGO_TARGET_DIR=/tmp/claude-1000/q10/wt wasm-pack build crates/brush-wasm --target web \
//       --out-dir /tmp/claude-1000/q10/pkg --out-name brush --release
//   node tools/native-qa/b4_gate_oracle.mjs <pkg-dir> <out-dir>
//
// Writes <out-dir>/cases.json (every case: its settings and its pen samples, which the Rust
// test replays exactly) and <out-dir>/<case>/<brush id>.rgba (straight RGBA8, w × h).

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const [pkg, out, only, fxDir] = process.argv.slice(2);
if (!pkg || !out) {
	console.error('usage: b4_gate_oracle.mjs <pkg-dir> <out-dir> [case | imports <fixtures-dir>]');
	process.exit(2);
}
// A fresh engine for every brush: the engine's smudge sampling draws from a libc-rand()
// mirror that lives as long as the module (as in the current app: since the page loaded),
// so each stroke here starts from a fresh one, as the Rust side resets it (seed 1).
const wasmBytes = fs.readFileSync(path.join(pkg, 'brush_bg.wasm'));
const wasmModule = new WebAssembly.Module(wasmBytes);
let fresh = 0;
let exp, PaintBrush, PaintCanvas;
async function freshEngine() {
	const w = await import(pathToFileURL(path.join(pkg, 'brush.js')).href + `?fresh=${fresh++}`);
	exp = w.initSync({ module: wasmModule });
	({ PaintBrush, PaintCanvas } = w);
}
await freshEngine();

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'b4q-'));
// node strips types but not parameter properties: those written out, nothing else changed
const PROPS = {
	'stabilizer.ts': ['constructor(public length = 0) {}', 'length: number;\n\tconstructor(length = 0) {\n\t\tthis.length = length;\n\t}'],
	'brush-import.ts': ['constructor(public b: Uint8Array) {}', 'b: Uint8Array;\n\tconstructor(b: Uint8Array) {\n\t\tthis.b = b;\n\t}']
};
for (const f of ['stabilizer.ts', 'pressure.ts', 'brush-import.ts', 'custom-brushes.ts']) {
	const src = fs.readFileSync(path.join(root, 'packages/paint/src', f), 'utf8');
	const plain = PROPS[f] ? src.replace(...PROPS[f]) : src;
	if (PROPS[f] && plain === src) throw new Error(`${f} changed shape`);
	fs.writeFileSync(path.join(tmp, f), plain);
}
const { Stabilizer, stringLength } = await import(pathToFileURL(path.join(tmp, 'stabilizer.ts')).href);
const { applyCurve } = await import(pathToFileURL(path.join(tmp, 'pressure.ts')).href);
const importer = await import(pathToFileURL(path.join(tmp, 'brush-import.ts')).href);
const { applyTweaks } = await import(pathToFileURL(path.join(tmp, 'custom-brushes.ts')).href);
fs.rmSync(tmp, { recursive: true, force: true });

const dir = path.join(root, 'apps/web/static/brushes');
const manifest = JSON.parse(fs.readFileSync(path.join(dir, 'manifest.json'), 'utf8'));
const source = (id) => fs.readFileSync(path.join(dir, `${id}.myb`), 'utf8');
const STRANDS = { 'pencilpilot-hair-strands': [6, 24, 0.3, 0.7] };

/** A wiggly stroke: tilt both ways, a dt-0 sample now and then, one 180 ms pause. */
function wiggle(w, h) {
	const pts = [];
	const n = 120;
	let time = 1000;
	for (let i = 0; i <= n; i++) {
		const t = i / n;
		if (i) time += i % 17 === 5 ? 0 : i === 60 ? 180 : i % 7 === 3 ? 1 : i % 11 === 2 ? 9 : 4;
		pts.push({
			x: Math.fround(20 + t * (w - 40)),
			y: Math.fround(h / 2 + Math.sin(t * Math.PI * 3) * h * 0.22),
			pressure: Math.fround(0.05 + 0.9 * Math.sin(t * Math.PI) ** 0.7 * (i > 100 ? 0.4 : 1)),
			tiltX: Math.fround(40 * Math.sin(t * 7)),
			tiltY: Math.fround(-25 * Math.cos(t * 5)),
			time
		});
	}
	return pts;
}

const tap = (w, h) => [{ x: w / 2 + 0.25, y: h / 2 - 0.5, pressure: 0.6, tiltX: 10, tiltY: -5, time: 500 }];

// one per category's first two brushes (the size's top is slow to paint)
const sample = manifest.categories.flatMap((c) =>
	manifest.brushes.filter((b) => b.category === c.id).slice(0, 2).map((b) => b.id)
);

const CASES = [
	{ name: 'pen', w: 256, h: 192, scale: 1, opacity: 1, rgb: [0x2a, 0x2f, 0x4a], firmness: 1, smoothing: 0, zoom: 1, eraser: false, pts: wiggle },
	{ name: 'light', w: 256, h: 192, scale: 3, opacity: 0.45, rgb: [0xa8, 0x43, 0x2c], firmness: 0.55, smoothing: 0.35, zoom: 2, eraser: false, pts: wiggle },
	{ name: 'heavy', w: 256, h: 192, scale: 0.25, opacity: 1, rgb: [0x10, 0x80, 0x40], firmness: 1.8, smoothing: 1, zoom: 0.5, eraser: false, pts: wiggle },
	{ name: 'erase', w: 256, h: 192, scale: 1.5, opacity: 0.8, rgb: [0, 0, 0], firmness: 1, smoothing: 0.2, zoom: 1.5, eraser: true, pts: wiggle },
	{ name: 'tap', w: 128, h: 96, scale: 2, opacity: 1, rgb: [0x20, 0x20, 0x20], firmness: 1, smoothing: 0.2, zoom: 1, eraser: false, pts: tap },
	{ name: 'top', w: 640, h: 400, scale: 64, opacity: 1, rgb: [0x30, 0x30, 0x60], firmness: 1, smoothing: 0, zoom: 1, eraser: false, pts: wiggle, only: process.env.PP_B4Q_TOP_ALL ? undefined : sample }
];

function setUp(id, scale, opacity, rgb, eraser) {
	const b = new PaintBrush(source(id));
	b.setSizeScale(scale);
	b.setOpacity(opacity);
	b.setColor(...rgb);
	b.setEraser(eraser);
	return b;
}

/** A coral band (so erasers and smudgers have paint), painted plainly. */
function base(paint, w, h) {
	const b = setUp('classic-marker-fat', 2, 1, [0xe8, 0x49, 0x2f], false);
	paint.setStrands(0, 0, 0, 0);
	paint.setDabStyle(0, 1, 0, 0, 0, 0, 0, 1);
	paint.beginStroke();
	for (let i = 0; i <= 40; i++) {
		const t = i / 40;
		paint.strokeTo(b, 20 + t * (w - 40), h / 2 + 10 * Math.cos(t * 9), 0.9, 0, 0, i ? 0.004 : 0);
	}
	paint.endStroke(b);
	b.free();
}

function stroke(paint, brush, pts, c) {
	const stab = new Stabilizer();
	paint.beginStroke();
	let lastT = pts[0].time;
	stab.reset();
	for (const r of pts) {
		const p = applyCurve(r.pressure, c.firmness);
		stab.length = stringLength(c.smoothing) / Math.max(0.01, c.zoom);
		const tip = stab.push(r.x, r.y, p);
		if (!tip) continue;
		const dt = Math.max(0, (r.time - lastT) / 1000);
		lastT = r.time;
		paint.strokeTo(brush, tip.x, tip.y, tip.p, r.tiltX / 90, r.tiltY / 90, dt);
	}
	for (const q of stab.catchUp()) paint.strokeTo(brush, q.x, q.y, q.p, 0, 0, 0.004);
	paint.endStroke(brush);
}

fs.mkdirSync(out, { recursive: true });
if (only === 'maths') {
	maths();
	process.exit(0);
}
if (only === 'studio') {
	await studioReplay(fxDir);
	process.exit(0);
}
if (only === 'imports') {
	await imports(fxDir);
	process.exit(0);
}
const written = [];
for (const c of CASES) {
	if (only && c.name !== only) continue;
	const pts = c.pts(c.w, c.h);
	const ids = c.only ?? manifest.brushes.map((b) => b.id);
	const d = path.join(out, c.name);
	fs.mkdirSync(d, { recursive: true });
	const t0 = performance.now();
	for (const id of ids) {
		await freshEngine();
		const paint = new PaintCanvas(c.w, c.h);
		base(paint, c.w, c.h);
		const brush = setUp(id, c.scale, c.opacity, c.rgb, c.eraser);
		paint.setStrands(...(STRANDS[id] ?? [0, 0, 0, 0]));
		paint.setDabStyle(0, 1, 0, 0, 0, 0, 0, 1);
		stroke(paint, brush, pts, c);
		paint.flush();
		fs.writeFileSync(path.join(d, `${id}.rgba`), new Uint8Array(exp.memory.buffer, paint.rgbaPtr(), c.w * c.h * 4).slice());
		paint.free();
		brush.free();
	}
	const { pts: _f, only: _o, ...rest } = c;
	written.push({ ...rest, brushes: ids, samples: pts });
	console.error(`${c.name}: ${ids.length} brushes, ${((performance.now() - t0) / 1000).toFixed(1)} s`);
}
fs.writeFileSync(path.join(out, 'cases.json'), JSON.stringify({ cases: written }, null, 1));

// ---- imports: the current app's own parsers on the sample files ----

/** A PNG decoder (8-bit grey / RGB / grey+alpha / RGBA, not interlaced) standing in for the
 * browser's: `parseProcreate` and pictures get ImageData-like pixels. */
async function decodePng(bytes) {
	const zlib = await import('node:zlib');
	const b = Buffer.from(bytes);
	if (b.length < 8 || b.readUInt32BE(0) !== 0x89504e47) throw new Error('The source image cannot be decoded.');
	let at = 8;
	let w = 0, h = 0, ct = 0, depth = 0;
	const idat = [];
	while (at + 8 <= b.length) {
		const n = b.readUInt32BE(at);
		const t = b.toString('latin1', at + 4, at + 8);
		const d = b.subarray(at + 8, at + 8 + n);
		if (t === 'IHDR') [w, h, depth, ct] = [d.readUInt32BE(0), d.readUInt32BE(4), d[8], d[9]];
		if (t === 'IDAT') idat.push(d);
		at += 12 + n;
	}
	if (depth !== 8 || !w || !h) throw new Error('The source image cannot be decoded.');
	const ch = { 0: 1, 2: 3, 4: 2, 6: 4 }[ct];
	let raw;
	try {
		raw = zlib.inflateSync(Buffer.concat(idat));
	} catch {
		throw new Error('The source image cannot be decoded.');
	}
	const stride = w * ch;
	const px = new Uint8Array(w * h * ch);
	for (let y = 0; y < h; y++) {
		const f = raw[y * (stride + 1)];
		for (let i = 0; i < stride; i++) {
			const v = raw[y * (stride + 1) + 1 + i];
			const a = i >= ch ? px[y * stride + i - ch] : 0;
			const up = y ? px[(y - 1) * stride + i] : 0;
			const c = y && i >= ch ? px[(y - 1) * stride + i - ch] : 0;
			const p =
				f === 0 ? 0 : f === 1 ? a : f === 2 ? up : f === 3 ? (a + up) >> 1
				: (() => { const q = a + up - c, pa = Math.abs(q - a), pb = Math.abs(q - up), pc = Math.abs(q - c); return pa <= pb && pa <= pc ? a : pb <= pc ? up : c; })();
			px[y * stride + i] = (v + p) & 255;
		}
	}
	const data = new Uint8ClampedArray(w * h * 4);
	for (let i = 0; i < w * h; i++) {
		const s = px.subarray(i * ch, i * ch + ch);
		const [r, g, bl, al] = ch === 1 ? [s[0], s[0], s[0], 255] : ch === 2 ? [s[0], s[0], s[0], s[1]] : ch === 3 ? [s[0], s[1], s[2], 255] : s;
		data.set([r, g, bl, al], i * 4);
	}
	return { width: w, height: h, data };
}

async function sha(u8) {
	return (await import('node:crypto')).createHash('sha256').update(u8).digest('hex');
}

async function imports(fx) {
	const base = source('experimental-basic');
	const c = CASES[0];
	const pts = c.pts(c.w, c.h);
	const outDir = path.join(out, 'imports');
	fs.mkdirSync(outDir, { recursive: true });
	const report = [];
	for (const kind of ['good', 'bad']) {
		for (const name of fs.readdirSync(path.join(fx, kind)).sort()) {
			const bytes = fs.readFileSync(path.join(fx, kind, name));
			const file = { name, arrayBuffer: async () => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.length) };
			const row = { kind, file: name };
			try {
				const list = await importer.importBrushFile(file, decodePng);
				row.brushes = [];
				for (const [i, b] of list.entries()) {
					// as keepImported keeps it: base experimental-basic, hardness 1 for a picture
					const tweaks = b.myb ? {} : { hardness: 1 };
					const myb = applyTweaks(b.myb ?? base, tweaks);
					const r = { name: b.name.trim().slice(0, 40) || 'My brush', myb: b.myb ? await sha(Buffer.from(b.myb)) : null };
					for (const k of ['tip', 'grain'])
						if (b[k]) {
							const pf = `${kind}-${name}-${i}.${k}`.replace(/[^A-Za-z0-9._-]/g, '_');
							fs.writeFileSync(path.join(outDir, pf), b[k].px);
							r[k] = { w: b[k].w, h: b[k].h, sha: await sha(b[k].px), px: pf };
						}
					// drawn: the pen case, the brush textured as styleStrokes does it
					await freshEngine();
					const paint = new PaintCanvas(c.w, c.h);
					base0(paint, c.w, c.h);
					const brush = new PaintBrush(myb);
					brush.setSizeScale(c.scale);
					brush.setOpacity(c.opacity);
					brush.setColor(...c.rgb);
					brush.setEraser(false);
					const ids = [];
					const idOf = (g) => {
						if (!g) return 0;
						const n = ids.length + 1;
						if (!paint.setTexture(n, g.w, g.h, g.px)) return 0;
						ids.push(n);
						return n;
					};
					paint.setStrands(0, 0, 0, 0);
					if (b.tip || b.grain) {
						const grain = idOf(b.grain);
						const tip = idOf(b.tip);
						paint.setDabStyle(grain, 1, b.grain ? 0.8 : 0.7, tip, 0, 0.35, 0.8, 3);
					} else paint.setDabStyle(0, 1, 0, 0, 0, 0, 0, 1);
					stroke(paint, brush, pts, c);
					paint.flush();
					const file = `${kind}-${name}-${i}.rgba`.replace(/[^A-Za-z0-9._-]/g, '_');
					fs.writeFileSync(path.join(outDir, file), new Uint8Array(exp.memory.buffer, paint.rgbaPtr(), c.w * c.h * 4).slice());
					r.rgba = file;
					paint.free();
					brush.free();
					row.brushes.push(r);
				}
			} catch (e) {
				row.error = `${name}: ${e.message}`;
			}
			report.push(row);
		}
	}
	fs.writeFileSync(path.join(outDir, 'imports.json'), JSON.stringify({ w: CASES[0].w, h: CASES[0].h, files: report }, null, 1));
	console.error(`imports: ${report.length} files, ${report.filter((r) => r.error).length} refused`);
}

function base0(paint, w, h) {
	base(paint, w, h);
}

// ---- the pen's maths, as the current app works it out ----

function maths() {
	// the size: `]` / `[` (studio +page.svelte), Alt/Ctrl+Alt drag (PaintCanvas.svelte), the
	// slider (ToolRail.svelte), for each largest size Settings offers (Brushes.svelte TOPS)
	const TOPS = [1, 2, 4, 6.06, 16, 32, 64];
	const keys = [];
	for (const top of TOPS) {
		let up = [0.25];
		while (up.length < 80) up.push(Math.min(top, +(up.at(-1) * 1.25).toFixed(2)));
		let down = [top];
		while (down.length < 80) down.push(Math.max(0.25, +(down.at(-1) / 1.25).toFixed(2)));
		keys.push({ top, up, down });
	}
	const drags = [];
	for (const top of TOPS)
		for (const from of [0.25, 0.8, 1, 3.33, 6.06, 64])
			for (let dx = -700; dx <= 700; dx += 13)
				drags.push([top, from, dx, Math.round(Math.min(top, Math.max(0.25, from * Math.exp(dx / 120))) * 100) / 100]);
	const slider = [];
	for (const top of TOPS)
		for (let v = -2; v <= Math.log2(top) + 1e-9; v += 0.05) slider.push([top, v, +(2 ** v).toFixed(2)]);
	const curve = [];
	for (const f of [0.3, 0.55, 1, 1.8, 3])
		for (let r = -0.1; r <= 1.1; r += 0.01) curve.push([r, f, applyCurve(r, f)]);
	// the pulled string: random walks, several strings
	let seed = 7;
	const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
	const strings = [];
	for (const amount of [0, 0.05, 0.2, 0.5, 1])
		for (const zoom of [0.25, 1, 3]) {
			const st = new Stabilizer();
			st.length = stringLength(amount) / Math.max(0.01, zoom);
			st.reset();
			let [x, y, pr] = [100, 100, 0.5];
			const ins = [];
			const outs = [];
			for (let i = 0; i < 200; i++) {
				x = Math.fround(x + (rnd() - 0.4) * 9);
				y = Math.fround(y + (rnd() - 0.5) * 9);
				pr = Math.fround(Math.min(1, Math.max(0, pr + (rnd() - 0.5) * 0.2)));
				ins.push([x, y, pr]);
				const t = st.push(x, y, pr);
				outs.push(t ? [t.x, t.y, t.p] : null);
			}
			strings.push({ amount, zoom, length: st.length, ins, outs, catchUp: st.catchUp().map((q) => [q.x, q.y, q.p]) });
		}
	const lengths = [];
	for (let a = -0.2; a <= 1.2; a += 0.01) lengths.push([a, stringLength(a)]);
	fs.writeFileSync(path.join(out, 'maths.json'), JSON.stringify({ keys, drags, slider, curve, strings, lengths }));
	console.error('maths written');
}

// ---- the real current app's strokes (b4_gate.py studio), replayed here ----

async function studioReplay(dir) {
	const run = JSON.parse(fs.readFileSync(path.join(dir, 'studio.json'), 'utf8'));
	const rows = [];
	for (const r of run.runs) {
		if (r.error) {
			rows.push({ id: r.id, error: r.error });
			continue;
		}
		const k = r.rect[2] / r.w;
		const draw = async (seed) => {
			await freshEngine();
			const paint = new PaintCanvas(r.w, r.h);
			const brush = setUp(r.id, 1, 1, [0x16, 0x16, 0x1a], false);
			paint.setStrands(...(STRANDS[r.id] ?? [0, 0, 0, 0]));
			paint.setDabStyle(0, 1, 0, 0, 0, 0, 0, 1);
			// a line stroke, as on the current app's plain layers: its inputs as f32
			paint.beginLineStroke(seed);
			const to = (...v) => paint.strokeTo(brush, ...v.map(Math.fround));
			const stab = new Stabilizer();
			stab.reset();
			let lastT = r.sent[0].t;
			for (const e of r.sent) {
				if (e.type === 'pointerup') break;
				stab.length = stringLength(0.2) / Math.max(0.01, k);
				const x = (e.clientX - r.rect[0]) / k;
				const y = (e.clientY - r.rect[1]) / (r.rect[3] / r.h);
				const tip = stab.push(x, y, applyCurve(e.pressure, 1));
				if (!tip) continue;
				const dt = Math.max(0, (e.t - lastT) / 1000);
				lastT = e.t;
				to(tip.x, tip.y, tip.p, e.tiltX / 90, e.tiltY / 90, dt);
			}
			for (const q of stab.catchUp()) to(q.x, q.y, q.p, 0, 0, 0.004);
			paint.endStroke(brush);
			paint.flush();
			const px = new Uint8Array(exp.memory.buffer, paint.rgbaPtr(), r.w * r.h * 4).slice();
			paint.free();
			brush.free();
			return px;
		};
		const a = await draw(1);
		const b = await draw(2);
		let seeded = 0;
		for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) seeded++;
		const got = fs.readFileSync(path.join(dir, `studio-${r.id}.after.rgba`));
		const bg = fs.readFileSync(path.join(dir, `studio-${r.id}.before.rgba`));
		// the page's canvas shows the drawing over the paper: the stroke here put over what the
		// canvas showed before it (source-over), then compared (±1 for the canvas's rounding)
		let worst = 0, over = 0, painted = 0;
		for (let i = 0; i < a.length; i += 4) {
			const k = a[i + 3] / 255;
			if (got[i] !== bg[i] || got[i + 1] !== bg[i + 1] || got[i + 2] !== bg[i + 2]) painted++;
			let d = 0;
			for (let c = 0; c < 3; c++) d = Math.max(d, Math.abs(Math.round(a[i + c] * k + bg[i + c] * (1 - k)) - got[i + c]));
			worst = Math.max(worst, d);
			if (d > 1) over++;
		}
		rows.push({ id: r.id, picked: r.picked, painted, worst, over, seedDependent: seeded > 0 });
		console.error(`${r.id}: painted ${painted} px, worst ${worst}, ${over} px over 1${seeded ? ' (seed-dependent)' : ''}`);
	}
	fs.writeFileSync(path.join(dir, 'studio-compare.json'), JSON.stringify(rows, null, 1));
}
