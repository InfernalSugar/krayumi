#!/usr/bin/env node
// The Studio sets (packages/paint/src/studio-sets.ts): PencilPilot's own watercolour,
// gouache, dry media, lettering, texture and stamp brushes. Writes each brush's .myb,
// a preview drawn by the real paint engine with the brush's own textures, watercolour
// and stamp settings, and its place in the manifest (after the Animation set).
//
// Usage: node tools/brush-pack/studio-sets.mjs   (after `pnpm wasm:brush`; Node ≥ 23,
// which runs the TypeScript set list as it is). Run it last, after build.mjs,
// pencilpilot.mjs and packs.mjs (build.mjs starts the pack afresh).
import { readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { inflateSync } from 'node:zlib';
import { engine, png } from './pencilpilot.mjs';

const ROOT = resolve(import.meta.dirname, '../..');
const OUT = join(ROOT, 'apps/web/static/brushes');
const SRC = join(ROOT, 'packages/paint/src');
const { STUDIO_BRUSHES, STUDIO_CATEGORIES } = await import(join(SRC, 'studio-sets.ts'));
const { stampShapes } = await import(join(SRC, 'stamp-shapes.ts'));
const { halftoneGrains } = await import(join(SRC, 'halftones.ts'));

/** as NO_TEXTURE in brush-textures.ts */
const NO_TEXTURE = {
	grain: null,
	grainScale: 1,
	grainStrength: 0.7,
	tip: null,
	dual: null,
	dualSize: 0.35,
	dualScatter: 0.8,
	dualCount: 3
};

/** a brush from its base: each setting's base value, and its inputs when given */
export function makeMyb(b) {
	const myb = JSON.parse(readFileSync(join(OUT, `${b.base}.myb`), 'utf8'));
	for (const [k, [value, inputs]] of Object.entries(b.set)) {
		if (!myb.settings[k]) throw new Error(`${b.id}: no setting ${k}`);
		myb.settings[k] = { base_value: value, inputs: inputs ?? {} };
	}
	myb.description = `${b.name}: ${b.description}`;
	myb.notes = `PencilPilot Studio set, from ${b.base} (CC0).`;
	myb.parent_brush_name = '';
	return myb;
}

/** an 8-bit grey PNG (as textures.mjs writes them): its pixels */
export function greyPng(buf) {
	let pos = 8;
	let w = 0;
	let h = 0;
	const idat = [];
	while (pos < buf.length) {
		const len = buf.readUInt32BE(pos);
		const type = buf.toString('ascii', pos + 4, pos + 8);
		const data = buf.subarray(pos + 8, pos + 8 + len);
		if (type === 'IHDR') {
			[w, h] = [data.readUInt32BE(0), data.readUInt32BE(4)];
			if (data[8] !== 8 || data[9] !== 0 || data[12] !== 0) throw new Error('not 8-bit grey');
		} else if (type === 'IDAT') idat.push(data);
		pos += 12 + len;
	}
	const raw = inflateSync(Buffer.concat(idat));
	const px = new Uint8Array(w * h);
	for (let y = 0; y < h; y++) {
		const f = raw[y * (w + 1)];
		for (let x = 0; x < w; x++) {
			const r = raw[y * (w + 1) + 1 + x];
			const a = x > 0 ? px[y * w + x - 1] : 0;
			const b = y > 0 ? px[(y - 1) * w + x] : 0;
			const c = x > 0 && y > 0 ? px[(y - 1) * w + x - 1] : 0;
			const p = a + b - c;
			const [pa, pb, pc] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)];
			const pred = [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][f];
			px[y * w + x] = (r + pred) & 255;
		}
	}
	return { w, h, px };
}

/** the textures the sets use, by id */
function textures() {
	const list = JSON.parse(readFileSync(join(OUT, 'textures/manifest.json'), 'utf8'));
	const out = new Map();
	for (const e of list) out.set(e.id, greyPng(readFileSync(join(OUT, 'textures', e.file))));
	for (const s of [...stampShapes(), ...halftoneGrains()]) out.set(s.id, { w: s.w, h: s.h, px: s.px });
	return out;
}

/** texture `paint`'s strokes as `t` says (engine ids from `ids`) */
function style(paint, t, tex, ids) {
	const id = (name) => {
		if (!name) return 0;
		if (!ids.has(name)) {
			const p = tex.get(name);
			if (!p) throw new Error(`no texture ${name}`);
			ids.set(name, ids.size + 1);
			paint.setTexture(ids.get(name), p.w, p.h, p.px);
		}
		return ids.get(name);
	};
	paint.setDabStyle(
		id(t.grain),
		t.grainScale,
		t.grain ? t.grainStrength : 0,
		id(t.tip),
		id(t.dual),
		t.dualSize,
		t.dualScatter,
		t.dualCount
	);
	const w = t.wash;
	paint.setWash(w?.edge ?? 0, w?.bleed ?? 0, w?.granulation ?? 0);
	paint.setStamp(t.stamp === true);
}

/** a Studio brush's picture: an S stroke (light → firm → light), or a few stamps */
function preview(e, b, src, tex, W = 128, H = 128) {
	const t = { ...NO_TEXTURE, ...b.texture };
	const brush = new e.PaintBrush(src);
	const paint = new e.PaintCanvas(W, H);
	try {
		brush.setColor(...(b.category === 'studio-watercolour' ? [38, 84, 170] : [22, 22, 26]));
		brush.setOpacity(1);
		brush.setSizeScale(1);
		style(paint, t, tex, new Map());
		if (t.stamp) {
			for (const [x, y, size, a] of [
				[34, 40, 22, -0.4],
				[90, 46, 30, 0.3],
				[48, 96, 26, 0.2]
			]) {
				paint.beginStroke();
				for (let i = 0; i <= 6; i++) {
					const d = (size * i) / 6;
					paint.strokeTo(brush, x + Math.cos(a) * d, y + Math.sin(a) * d, 1, 0, 0, 0.01);
				}
				paint.endStroke(brush);
			}
		} else {
			// big brushes a bit smaller, to show their edges
			brush.setSizeScale(2 ** Math.log(Math.min(1, (H * 0.13) / brush.radius())));
			const r = Math.min(H * 0.25, brush.radius() * 1.5);
			const m = 14 + r;
			paint.beginStroke();
			for (let i = 0; i <= 90; i++) {
				const k = i / 90;
				paint.strokeTo(
					brush,
					m + k * (W - 2 * m) + Math.sin(k * Math.PI * 2) * W * 0.12,
					H - m - k * (H - 2 * m),
					0.08 + 0.92 * Math.sin(k * Math.PI),
					0,
					0,
					0.012
				);
			}
			paint.endStroke(brush);
		}
		paint.flush();
		return png(new Uint8Array(e.memory.buffer, paint.rgbaPtr(), W * H * 4).slice(), W, H);
	} finally {
		paint.free();
		brush.free();
	}
}

async function main() {
	const e = await engine();
	const tex = textures();
	const manifest = JSON.parse(readFileSync(join(OUT, 'manifest.json'), 'utf8'));
	const ours = new Set(STUDIO_BRUSHES.map((b) => b.id));
	const names = new Set(
		manifest.brushes
			.filter((b) => !ours.has(b.id) && !b.id.startsWith('studio-'))
			.map((b) => b.name.toLowerCase())
	);
	const cats = new Set(STUDIO_CATEGORIES.map(([id]) => id));
	for (const b of STUDIO_BRUSHES) {
		if (names.has(b.name.toLowerCase())) throw new Error(`${b.name}: a brush has that name`);
		names.add(b.name.toLowerCase());
		if (!cats.has(b.category)) throw new Error(`${b.id}: no category ${b.category}`);
		const src = JSON.stringify(makeMyb(b), null, 4) + '\n';
		writeFileSync(join(OUT, `${b.id}.myb`), src);
		writeFileSync(join(OUT, `${b.id}.png`), preview(e, b, src, tex));
	}
	// after the Animation set: the Studio sets, then everything else as it was
	// (and none left over from an older list)
	const rest = manifest.brushes.filter((b) => !ours.has(b.id) && !b.id.startsWith('studio-'));
	const anim = rest.filter((b) => b.category === 'animation');
	manifest.brushes = [
		...anim,
		...STUDIO_BRUSHES.map((b) => ({
			id: b.id,
			name: b.name,
			author: 'PencilPilot',
			category: b.category,
			preview: true
		})),
		...rest.filter((b) => b.category !== 'animation')
	];
	const others = manifest.categories.filter((c) => !cats.has(c.id));
	const at = others.findIndex((c) => c.id === 'animation') + 1;
	manifest.categories = [
		...others.slice(0, at),
		...STUDIO_CATEGORIES.map(([id, name]) => ({ id, name })),
		...others.slice(at)
	];
	writeFileSync(join(OUT, 'manifest.json'), JSON.stringify(manifest, null, '\t') + '\n');
	console.log(`${STUDIO_BRUSHES.length} Studio brushes; ${manifest.brushes.length} in all`);
}

if (import.meta.url === `file://${process.argv[1]}`) await main();
