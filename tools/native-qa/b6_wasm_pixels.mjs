#!/usr/bin/env node
// Phase 7 batch 6 QA: the engine's WASM build (crates/brush-wasm, `wasm-pack build --target
// nodejs`) gives the same Adjust and filter pixels after batch 6 as before it: the same
// layer (adjust_cost.rs's pattern, 1024 × 640 here), each preview's layer hashed (FNV-1a 64).
//
//   node tools/native-qa/b6_wasm_pixels.mjs <wasm-pkg-dir> > out.json
// Run it on both builds and compare the files.
import path from 'node:path';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const w = require(path.resolve(process.argv[2], 'brush_wasm.js'));
const [W, H] = [1024, 640];
const rgba = new Uint8Array(W * H * 4);
for (let i = 0; i < W * H; i++) {
	const x = i % W, y = (i / W) | 0;
	rgba.set([x % 256, y % 256, (x + y) % 256, x % 7 === 0 ? 128 : 255], i * 4);
}
const fnv = (b) => {
	let h = 0xcbf29ce484222325n;
	for (const v of b) h = BigInt.asUintN(64, (h ^ BigInt(v)) * 0x100000001b3n);
	return h.toString(16).padStart(16, '0');
};
const empty = new Uint8Array(0);
const tone = new Uint8Array(768).map((_, i) => Math.round(255 * Math.pow((i % 256) / 255, 0.6)));
const map = new Uint8Array(768).map((_, i) => ((i / 3) | 0) ^ (i % 3) * 40);
const cases = [
	['hue', (c) => c.adjustPreview(40, 0.3, 0.1, -0.2, 0, false, 0, 0, 0, empty, empty)],
	['blur8', (c) => c.adjustPreview(0, 0, 0, 0, 8, false, 0, 0, 0, empty, empty)],
	['blur40', (c) => c.adjustPreview(0, 0, 0, 0, 40, false, 0, 0, 0, empty, empty)],
	['recolour', (c) => c.adjustPreview(0, 0, 0, 0, 0, true, 0.2, 0.5, 0.9, empty, empty)],
	['curves', (c) => c.adjustPreview(0, 0, 0, 0, 0, false, 0, 0, 0, tone, empty)],
	['map', (c) => c.adjustPreview(0, 0, 0, 0, 0, false, 0, 0, 0, empty, map)],
	['sharpen', (c) => c.filterPreview('sharpen', 1.5, 3, 0, false, 1)],
	['motion', (c) => c.filterPreview('motion', 30, 30, 0, false, 1)],
	['noise', (c) => c.filterPreview('noise', 0.3, 0, 0, true, 7)],
	['halftone', (c) => c.filterPreview('halftone', 9, 0, 0, false, 1)],
	['chromatic', (c) => c.filterPreview('chromatic', 12, 0, 0, false, 1)],
	['bloom', (c) => c.filterPreview('bloom', 0.5, 20, 1, false, 1)],
	['glitch', (c) => c.filterPreview('glitch', 0.4, 12, 0, false, 3)]
];
const out = {};
for (const [name, f] of cases) {
	const c = new w.PaintCanvas(W, H);
	const id = c.addImageLayer('Picture', rgba);
	c.setActiveLayer(id);
	if (!c.adjustBegin()) throw new Error('adjustBegin');
	const t = performance.now();
	f(c);
	out[name] = { hash: fnv(c.layerRgba(id)), ms: Math.round(performance.now() - t) };
	c.free?.();
}
process.stdout.write(JSON.stringify(out, null, 1));
