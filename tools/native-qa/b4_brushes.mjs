#!/usr/bin/env node
// Phase 7 batch 4: what every bundled brush paints in the current app, for the native app's
// pixel check (`apps/native/tests/b4_brushes.rs`). The current app's own engine build (the
// brush engine compiled to WebAssembly, `crates/brush-wasm/pkg`, as the current app loads
// it) and its own code for the pen (`packages/paint/src/stabilizer.ts` and `pressure.ts`,
// run as they are: node strips their types), set up as `PaintCanvas.svelte`'s `apply()`
// sets a brush up (`setSizeScale`, `setOpacity`, `setColor`, `setEraser`) and as
// `brush-textures.ts` `styleStrokes` textures it (Hair strands' strands).
//
//   wasm-pack build crates/brush-wasm --target web --out-dir pkg --out-name brush
//   node tools/native-qa/b4_brushes.mjs <out-dir> [case ...]
//
// For each case (default: plain) and each brush in the manifest, `<out-dir>/<case>/<id>.rgba`:
// the canvas's pixels (straight RGBA8, W × H) after a coral base stroke and the brush's
// scripted stroke over it (so erasers and smudgers have paint to work on). The cases:
//   plain   size 1×, opacity 100 %, no steady lines, Pen feel normal
//   tuned   size 2.5×, opacity 60 %, steady lines 50 % at 100 % zoom, Pen feel "Light touch"
//   eraser  the brush as an eraser (the Eraser tool's), size 1.5×

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const [out, ...cases] = process.argv.slice(2);
if (!out) {
	console.error('usage: b4_brushes.mjs <out-dir> [plain|tuned|eraser ...]');
	process.exit(2);
}

const pkg = path.join(root, 'crates/brush-wasm/pkg');
const glue = pathToFileURL(path.join(pkg, 'brush.js')).href;
const mod = new WebAssembly.Module(fs.readFileSync(path.join(pkg, 'brush_bg.wasm')));
let wasm, exp, PaintBrush, PaintCanvas;
let fresh = 0;
/** The engine, freshly loaded (its glue module imported anew, so a new instance). */
async function load() {
	wasm = await import(`${glue}?fresh=${fresh++}`);
	exp = wasm.initSync({ module: mod });
	({ PaintBrush, PaintCanvas } = wasm);
}
await load();

// the current app's own stabilizer and pressure curve
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'b4-'));
for (const f of ['stabilizer.ts', 'pressure.ts']) {
	const src = fs.readFileSync(path.join(root, 'packages/paint/src', f), 'utf8');
	// (node strips types only: a constructor's parameter property written out)
	const plain = src.replace(
		'constructor(public length = 0) {}',
		'length: number;\n\tconstructor(length = 0) {\n\t\tthis.length = length;\n\t}'
	);
	fs.writeFileSync(path.join(dir, f), plain);
}
const { Stabilizer, stringLength } = await import(pathToFileURL(path.join(dir, 'stabilizer.ts')).href);
const { applyCurve } = await import(pathToFileURL(path.join(dir, 'pressure.ts')).href);
fs.rmSync(dir, { recursive: true, force: true });

const W = 256;
const H = 160;
const brushes = path.join(root, 'apps/web/static/brushes');
const manifest = JSON.parse(fs.readFileSync(path.join(brushes, 'manifest.json'), 'utf8'));
const source = (id) => fs.readFileSync(path.join(brushes, `${id}.myb`), 'utf8');
// (brush-textures.ts BRUSH_DEFAULTS)
const STRANDS = { 'pencilpilot-hair-strands': [6, 24, 0.3, 0.7] };

const CASES = {
	plain: { scale: 1, opacity: 1, smoothing: 0, firmness: 1, eraser: false },
	tuned: { scale: 2.5, opacity: 0.6, smoothing: 0.5, firmness: 0.55, eraser: false },
	eraser: { scale: 1.5, opacity: 1, smoothing: 0, firmness: 1, eraser: true }
};

/** The pen's samples: a wave across, light → firm → light, a sample every 4 ms. */
function samples() {
	const pts = [];
	const n = 90;
	for (let i = 0; i <= n; i++) {
		const t = i / n;
		pts.push({
			x: 24 + t * (W - 48),
			y: H / 2 + Math.sin(t * Math.PI * 2) * 38,
			p: 0.12 + 0.83 * Math.sin(t * Math.PI),
			time: i * 4
		});
	}
	return pts;
}

/** As `PaintCanvas.svelte` paints a stroke: the pressure through the curve, the stabilizer's
 * tip, dt since the last painted point; at the end the tip catches up. */
function stroke(paint, brush, pts, c) {
	const stab = new Stabilizer();
	// (at 100 % zoom: the string is in screen px)
	stab.length = stringLength(c.smoothing) / 1;
	paint.beginStroke();
	let lastT = pts[0].time;
	stab.reset();
	for (const r of pts) {
		const tip = stab.push(r.x, r.y, applyCurve(r.p, c.firmness));
		if (!tip) continue;
		const dt = Math.max(0, (r.time - lastT) / 1000);
		lastT = r.time;
		paint.strokeTo(brush, tip.x, tip.y, tip.p, 0, 0, dt);
	}
	for (const q of stab.catchUp()) paint.strokeTo(brush, q.x, q.y, q.p, 0, 0, 0.004);
	paint.endStroke(brush);
}

function setUp(id, scale, opacity, rgb, eraser) {
	const b = new PaintBrush(source(id));
	b.setSizeScale(scale);
	b.setOpacity(opacity);
	b.setColor(...rgb);
	b.setEraser(eraser);
	return b;
}

/** The base: a coral band, the same for every brush. */
function base(paint) {
	const b = setUp('classic-marker-fat', 2, 1, [0xe8, 0x49, 0x2f], false);
	paint.setStrands(0, 0, 0, 0);
	paint.setDabStyle(0, 1, 0, 0, 0, 0, 0, 1);
	paint.beginStroke();
	for (let i = 0; i <= 40; i++) {
		const t = i / 40;
		paint.strokeTo(b, 20 + t * (W - 40), H / 2 + 10 * Math.cos(t * 9), 0.9, 0, 0, i ? 0.004 : 0);
	}
	paint.endStroke(b);
	b.free();
}

for (const name of cases.length ? cases : ['plain']) {
	const c = CASES[name];
	if (!c) throw new Error(`no case ${name}`);
	const dirOut = path.join(out, name);
	fs.mkdirSync(dirOut, { recursive: true });
	const pts = samples();
	let n = 0;
	const t0 = performance.now();
	for (const { id } of manifest.brushes) {
		// (a fresh instance for each brush: the engine's colour sampling draws from a random
		// sequence that carries on from stroke to stroke in one page; each brush starts it
		// as a freshly opened page does)
		await load();
		const paint = new PaintCanvas(W, H);
		base(paint);
		const brush = setUp(id, c.scale, c.opacity, [0x16, 0x16, 0x1a], c.eraser);
		const s = STRANDS[id];
		paint.setStrands(...(s ?? [0, 0, 0, 0]));
		paint.setDabStyle(0, 1, 0, 0, 0, 0, 0, 1);
		stroke(paint, brush, pts, c);
		paint.flush();
		const px = new Uint8Array(exp.memory.buffer, paint.rgbaPtr(), W * H * 4).slice();
		fs.writeFileSync(path.join(dirOut, `${id}.rgba`), px);
		paint.free();
		brush.free();
		n++;
	}
	console.error(`${name}: ${n} brushes in ${((performance.now() - t0) / 1000).toFixed(1)} s`);
}
