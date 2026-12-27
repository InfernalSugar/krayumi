// The brush library's tooling, shared by build.mjs and qa.mjs: the paint engine (WASM,
// as the website runs it), the library's packs and pictures, a brush's settings applied
// to a canvas, and pictures in and out of PNG.
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { deflateSync, inflateSync } from 'node:zlib';
import { engine, png } from '../krayumi.mjs';

export const ROOT = resolve(import.meta.dirname, '../../..');
export const BRUSHES = join(ROOT, 'assets/brushes');
export { engine, png };

const { SHARED_TEXTURES } = await import('./textures.ts');
const PACK_DIR = join(import.meta.dirname, 'packs');
/**
 * The private packs (the paid library, their own repo) are cloned here when you have
 * them; without them the tools build the free Studio sets only.
 */
export const PRIVATE_DIR = join(import.meta.dirname, 'private', 'packs');
export const HAS_PRIVATE = existsSync(PRIVATE_DIR);
/** where the private packs' files go: a folder of their own, git-ignored */
export const PACKS_OUT = join(ROOT, 'assets/brushes/packs');
const { ORDER } = HAS_PRIVATE ? await import(join(PRIVATE_DIR, 'index.ts')) : { ORDER: [] };
const SETS_FILE = join(PRIVATE_DIR, '..', 'sets.ts');
/** the packs people get, each made of brushes from the families in `private/packs` (`null`: each family is a pack) */
const SETS = HAS_PRIVATE && existsSync(SETS_FILE) ? (await import(SETS_FILE)).SETS : null;

/** The fewest and the most brushes in a pack. */
export const PACK_SIZE = [20, 25];

/**
 * The families regrouped into the packs of `sets`: each brush, and each picture it uses, takes
 * its pack's name (`botanical-tulip` in `flowers` is `flowers-tulip`). A picture two packs use
 * goes in both, so each pack has all it needs. Checked: every brush is in exactly one pack, and
 * every pack has 20 to 25. `families`: packs as their files have them; `whole`: all of them are here.
 */
export function regroup(families, sets, whole = true) {
	const family = new Map(families.map((f) => [f.id, f]));
	const ownPics = new Map(
		families.flatMap((f) => (f.textures ?? []).map((t) => [t.id, { t, slug: t.id.slice(f.id.length + 1), from: f.id }]))
	);
	const placed = new Map(); // a brush's old id → its pack
	const drawnIn = new Map(); // a picture's old id → the pack that has it under its own name
	const out = sets.map((set) => {
		const taken = new Set();
		// (two families can use one slug: the second says whose it is)
		const name = (slug, from) => {
			const id = taken.has(`${set.id}-${slug}`) ? `${set.id}-${from}-${slug}` : `${set.id}-${slug}`;
			if (taken.has(id)) throw new Error(`${id} twice`);
			taken.add(id);
			return id;
		};
		const brushes = [];
		for (const [from, list] of Object.entries(set.take)) {
			const f = family.get(from);
			if (!f) throw new Error(`pack ${set.id}: no family ${from}`);
			for (const slug of list.trim().split(/\s+/)) {
				const b = f.brushes.find((x) => x.id === `${from}-${slug}`);
				if (!b) throw new Error(`pack ${set.id}: no brush ${from}-${slug}`);
				if (placed.has(b.id)) throw new Error(`${b.id} is in ${placed.get(b.id)} and ${set.id}`);
				placed.set(b.id, set.id);
				brushes.push({ ...b, id: name(slug, from) });
			}
		}
		if (brushes.length < PACK_SIZE[0] || brushes.length > PACK_SIZE[1])
			throw new Error(`pack ${set.id}: ${brushes.length} brushes (${PACK_SIZE.join(' to ')})`);
		taken.clear();
		const textures = [];
		const renamed = new Map();
		for (const b of brushes) {
			for (const k of ['grain', 'tip', 'dual']) {
				const old = b.texture?.[k];
				const pic = ownPics.get(old);
				if (!pic) continue;
				if (!renamed.has(old)) {
					renamed.set(old, name(pic.slug, pic.from));
					const again = drawnIn.has(old);
					drawnIn.set(old, set.id);
					textures.push({
						...pic.t,
						id: renamed.get(old),
						name: again ? `${pic.t.name} (${set.name})` : pic.t.name
					});
				}
				b.texture = { ...b.texture, [k]: renamed.get(old) };
			}
		}
		return { id: set.id, name: set.name, description: set.description, brushes, textures, private: true };
	});
	const left = whole ? families.flatMap((f) => f.brushes).filter((b) => !placed.has(b.id)) : [];
	if (left.length) throw new Error(`in no pack (sets.ts): ${left.map((b) => b.id).join(', ')}`);
	return out;
}

/**
 * The packs, from their files (packs/studio.ts has the six free Studio sets; each private
 * family is private/packs/<id>.ts, regrouped into the packs of private/sets.ts). `only`: just
 * the files those packs are made of (one's mistakes don't stop another's runs). Private packs
 * are marked `private: true`.
 */
async function loadPacks(only) {
	const sets = SETS?.filter((s) => !only || only.includes(s.id));
	const needed = sets ? new Set(sets.flatMap((s) => Object.keys(s.take))) : only && new Set(only);
	const dirs = [[PACK_DIR, false], ...(HAS_PRIVATE ? [[PRIVATE_DIR, true]] : [])];
	const out = [];
	for (const [dir, priv] of dirs) {
		for (const f of readdirSync(dir).filter((f) => f.endsWith('.ts') && f !== 'index.ts')) {
			const id = f.slice(0, -3);
			if (!priv && f !== 'studio.ts') throw new Error(`packs/${f}: a pack of the library goes in the private repo`);
			if (only && priv && !needed.has(id)) continue;
			const { PACKS } = await import(join(dir, f));
			if (!Array.isArray(PACKS)) throw new Error(`${f}: export PACKS (an array of packs)`);
			if (priv && (PACKS.length !== 1 || PACKS[0].id !== id))
				throw new Error(`${f}: one pack, with the id "${id}"`);
			out.push(...PACKS.map((p) => ({ ...p, private: priv })));
		}
	}
	if (sets) {
		const free = out.filter((p) => !p.private);
		return [...free, ...regroup(out.filter((p) => p.private), sets, !only)];
	}
	const rank = (p) => (p.id.startsWith('studio-') ? -1 : ORDER.includes(p.id) ? ORDER.indexOf(p.id) : ORDER.length);
	return out.sort((a, b) => rank(a) - rank(b) || (rank(a) === ORDER.length ? a.id.localeCompare(b.id) : 0));
}

/** as NO_TEXTURE in packages/paint/src/brush-textures.ts */
export const NO_TEXTURE = {
	grain: null,
	grainScale: 1,
	grainStrength: 0.7,
	tip: null,
	dual: null,
	dualSize: 0.35,
	dualScatter: 0.8,
	dualCount: 3
};

const ID = /^[a-z0-9]+(-[a-z0-9]+)*$/;
/** the pictures packages/paint draws itself (brush-textures.ts) */
const DRAWN_NAMES = ['Paper', 'Canvas', 'Grit', 'Hatching', 'Sponge', 'Chalk', 'Flat nib', 'Speckles'];

/**
 * The library, checked: every pack and brush id well-formed and unique, every brush
 * named once, every picture a brush uses known. `only`: just these packs' brushes.
 */
export async function library(only) {
	const ALL_PACKS = await loadPacks(only);
	const packs = ALL_PACKS.filter((p) => !only || only.includes(p.id));
	if (only) for (const id of only) if (!packs.some((p) => p.id === id)) throw new Error(`no pack ${id}`);
	const textures = new Map();
	// (the private packs' own pictures: never used by a free brush)
	const privatePics = new Set(ALL_PACKS.filter((p) => p.private).flatMap((p) => (p.textures ?? []).map((t) => t.id)));
	for (const t of [...SHARED_TEXTURES, ...ALL_PACKS.flatMap((p) => p.textures ?? [])]) {
		if (!ID.test(t.id)) throw new Error(`texture id ${t.id}: a-z 0-9 -`);
		if (textures.has(t.id)) throw new Error(`texture ${t.id} defined twice`);
		if (t.id.startsWith('pic-')) throw new Error(`texture ${t.id}: pic- is for the picture packs`);
		textures.set(t.id, t);
	}
	const picList = JSON.parse(readFileSync(join(BRUSHES, 'textures/manifest.json'), 'utf8'));
	const pics = new Set(picList.map((e) => e.id));
	// picture names are what the brush editor shows ("Grain: Paper"): one picture a name
	const picNames = new Map(
		[...DRAWN_NAMES, ...picList.map((e) => e.name)].map((n) => [n.toLowerCase(), 'the app'])
	);
	for (const t of textures.values()) {
		const n = t.name.toLowerCase();
		if (picNames.has(n)) throw new Error(`picture name "${t.name}" (${t.id}) is taken by ${picNames.get(n)}`);
		picNames.set(n, t.id);
	}
	const ids = new Set();
	const names = new Map();
	const brushes = [];
	for (const p of ALL_PACKS) {
		if (!ID.test(p.id)) throw new Error(`pack id ${p.id}: a-z 0-9 -`);
		for (const b of p.brushes) {
			if (!ID.test(b.id)) throw new Error(`brush id ${b.id}: a-z 0-9 -`);
			if (!p.id.startsWith('studio-') && !b.id.startsWith(`${p.id}-`))
				throw new Error(`${b.id}: ids in pack ${p.id} start "${p.id}-"`);
			if (ids.has(b.id)) throw new Error(`brush ${b.id} twice`);
			ids.add(b.id);
			const n = b.name.toLowerCase();
			if (names.has(n)) throw new Error(`"${b.name}" is the name of ${names.get(n)} and ${b.id}`);
			names.set(n, b.id);
			for (const k of ['grain', 'tip', 'dual']) {
				const t = b.texture?.[k];
				if (t && !textures.has(t) && !pics.has(t)) throw new Error(`${b.id}: no picture ${t}`);
				if (t && !p.private && privatePics.has(t)) throw new Error(`${b.id}: a free brush can't use the private picture ${t}`);
			}
			if (!only || only.includes(p.id)) brushes.push({ ...b, pack: p.id, private: p.private });
		}
	}
	return { packs, allPacks: ALL_PACKS, brushes, textures, pics };
}

/** an 8-bit grey PNG: its pixels */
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

const CRC = Array.from({ length: 256 }, (_, n) => {
	let c = n;
	for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
	return c >>> 0;
});
function chunk(type, data) {
	const t = Buffer.concat([Buffer.from(type, 'ascii'), data]);
	let c = 0xffffffff;
	for (const x of t) c = CRC[(c ^ x) & 0xff] ^ (c >>> 8);
	const len = Buffer.alloc(4);
	len.writeUInt32BE(data.length);
	const sum = Buffer.alloc(4);
	sum.writeUInt32BE((c ^ 0xffffffff) >>> 0);
	return Buffer.concat([len, t, sum]);
}

/** grey pixels → an 8-bit grey PNG (each row filtered "up", which suits noise and shapes) */
export function encodeGrey(w, h, px) {
	const raw = Buffer.alloc((w + 1) * h);
	for (let y = 0; y < h; y++) {
		raw[y * (w + 1)] = y ? 2 : 0;
		for (let x = 0; x < w; x++)
			raw[y * (w + 1) + 1 + x] = y ? (px[y * w + x] - px[(y - 1) * w + x]) & 255 : px[x];
	}
	const ihdr = Buffer.alloc(13);
	ihdr.writeUInt32BE(w, 0);
	ihdr.writeUInt32BE(h, 4);
	ihdr.set([8, 0, 0, 0, 0], 8);
	return Buffer.concat([
		Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
		chunk('IHDR', ihdr),
		chunk('IDAT', deflateSync(raw, { level: 9 })),
		chunk('IEND', Buffer.alloc(0))
	]);
}

/** Pictures by id, drawn or read once: the library's and the app's picture textures. */
export function pictures(lib) {
	const cache = new Map();
	const files = new Map(
		JSON.parse(readFileSync(join(BRUSHES, 'textures/manifest.json'), 'utf8')).map((e) => [
			e.id,
			e.file
		])
	);
	return (id) => {
		if (cache.has(id)) return cache.get(id);
		let p;
		const def = lib.textures.get(id);
		if (def) {
			const px = def.draw();
			if (px.length !== def.size * def.size) throw new Error(`${id}: picture is not ${def.size}²`);
			p = { w: def.size, h: def.size, px };
		} else if (files.has(id)) p = greyPng(readFileSync(join(BRUSHES, 'textures', files.get(id))));
		else throw new Error(`no picture ${id}`);
		cache.set(id, p);
		return p;
	};
}

/** a brush's .myb: its base with the brush's settings (settings MyPaint has but the base lacks are added) */
const EXTRA = new Set(['snap_to_pixel', 'posterize', 'posterize_num', 'paint_mode', 'pressure_gain_log']);
const bases = new Map();
export function makeMyb(b, notes) {
	if (!bases.has(b.base)) bases.set(b.base, readFileSync(join(BRUSHES, `${b.base}.myb`), 'utf8'));
	const myb = JSON.parse(bases.get(b.base));
	for (const [k, [value, inputs]] of Object.entries(b.set)) {
		if (!myb.settings[k] && !EXTRA.has(k)) throw new Error(`${b.id}: no setting ${k}`);
		if (!Number.isFinite(value)) throw new Error(`${b.id}: ${k} is not a number`);
		myb.settings[k] = { base_value: value, inputs: inputs ?? {} };
	}
	myb.description = `${b.name}: ${b.description}`;
	myb.notes = notes ?? `Krayumi brush library, from ${b.base} (CC0).`;
	myb.parent_brush_name = '';
	return myb;
}

/** apply brush settings `t` (merged over NO_TEXTURE) to `paint`'s next strokes */
export function style(paint, t, pic, ids) {
	const id = (name) => {
		if (!name) return 0;
		if (!ids.has(name)) {
			const p = pic(name);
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
	const s = t.strands;
	if (s && s.count >= 2) paint.setStrands(s.count, s.spread, s.wobble, s.taper);
	else paint.setStrands(0, 0, 0, 0);
	const w = t.wash;
	paint.setWash(w?.edge ?? 0, w?.bleed ?? 0, w?.granulation ?? 0);
	paint.setStamp(t.stamp === true);
	paint.setTipHeading(typeof t.heading === 'number' ? t.heading : NaN);
}

/** the brush's settings with the defaults filled in */
export const settingsOf = (b) => ({ ...NO_TEXTURE, ...b.texture });

/** set `brush` to a size factor (the engine's size scale is log2 onto a natural-log radius) */
export function sizeFactor(brush, f) {
	brush.setSizeScale(1);
	brush.setSizeScale(2 ** Math.log(f));
}

/** three coloured bands across `paint`: what blenders and erasers are shown on */
function drawBands(e, paint, W, H) {
	const band = new e.PaintBrush(readFileSync(join(BRUSHES, 'deevad-liner.myb'), 'utf8'));
	band.setOpacity(1);
	sizeFactor(band, (H * 0.09) / band.radius());
	for (const [k, c] of [
		[0.25, [216, 96, 74]],
		[0.5, [74, 127, 216]],
		[0.75, [232, 192, 74]]
	]) {
		band.setColor(...c);
		paint.beginStroke();
		for (let i = 0; i <= 40; i++) paint.strokeTo(band, -10 + (i / 40) * (W + 20), H * k, 1, 0, 0, 0.012);
		paint.endStroke(band);
	}
	band.free();
}

/** the bare bands, `W` × `H` RGBA (a blender's or eraser's preview minus this is what it did) */
export function bandsAlone(e, W = 128, H = 128) {
	const paint = new e.PaintCanvas(W, H);
	try {
		drawBands(e, paint, W, H);
		paint.flush();
		return new Uint8Array(e.memory.buffer, paint.rgbaPtr(), W * H * 4).slice();
	} finally {
		paint.free();
	}
}

/**
 * A brush's picture, `W` × `H` RGBA: an S stroke (light → firm → light) at a size that
 * fits, or a few taps for a stamp; blenders and erasers over coloured bands.
 */
export function preview(e, b, src, pic, { W = 128, H = 128, colour = [22, 22, 26] } = {}) {
	const t = settingsOf(b);
	const draw = (bands) => {
		const brush = new e.PaintBrush(src);
		const paint = new e.PaintCanvas(W, H);
		try {
			if (bands) drawBands(e, paint, W, H);
			brush.setColor(...colour);
			brush.setOpacity(1);
			style(paint, t, pic, new Map());
			if (t.stamp) {
				for (const [x, y, size, a] of [
					[0.27, 0.3, 0.17, -0.4],
					[0.7, 0.36, 0.23, 0.3],
					[0.38, 0.75, 0.2, 0.2]
				]) {
					paint.beginStroke();
					for (let i = 0; i <= 6; i++) {
						const d = (size * W * i) / 6;
						paint.strokeTo(brush, x * W + Math.cos(a) * d, y * H + Math.sin(a) * d, 1, 0, 0, 0.01);
					}
					paint.endStroke(brush);
				}
			} else {
				const s = t.strands && t.strands.count >= 2 ? 1 + t.strands.spread * 0.5 : 1;
				sizeFactor(brush, Math.min(1, (H * 0.13) / (brush.radius() * s)));
				const r = Math.min(H * 0.25, brush.radius() * 1.5 * s);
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
			return new Uint8Array(e.memory.buffer, paint.rgbaPtr(), W * H * 4).slice();
		} finally {
			paint.free();
			brush.free();
		}
	};
	let px = draw(false);
	let ink = 0;
	// (the canvas starts as white paper: ink is what isn't)
	for (let i = 0; i < px.length; i += 4)
		if (px[i + 3] > 24 && Math.min(px[i], px[i + 1], px[i + 2]) < 235) ink++;
	if (ink < 40) {
		px = draw(true);
		// (it leaves nothing on bare paper: a blender or an eraser)
		px.bands = true;
	}
	return px;
}
