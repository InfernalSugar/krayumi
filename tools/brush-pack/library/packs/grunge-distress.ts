/**
 * Grunge & distress: rust, scratches, dirt, worn and chipped edges, crackle, peeling
 * paint, concrete grit, stains, dust and distressed splotch stamps — as grains, tips and
 * scatter brushes, all drawn from noise.
 */
import { brush, stamp, type PackDef, type Spec, type TextureDef } from '../recipes.ts';
import { clamp01, drawField, rng, segDist } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'grunge-distress';
const textures: TextureDef[] = [];
const N = 256;

function grain(slug: string, name: string, f: (x: number, y: number) => number) {
	const id = `${P}-${slug}`;
	textures.push({ id, name: `${name} (grunge)`, kind: 'grain', size: N, draw: () => drawField(f, N) });
	return id;
}

/** a tip from a field over u, v in −1…1 */
function tip(slug: string, name: string, f: (u: number, v: number) => number, size = 128) {
	const id = `${P}-${slug}`;
	textures.push({
		id,
		name: `${name} (grunge)`,
		kind: 'tip',
		size,
		draw: () => drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size)
	});
	return id;
}

/** grain or tip drawn by line marks (wrapping round the tile for grains) */
function lineMarks(slug: string, name: string, kind: 'grain' | 'tip', size: number, base: number, paint: (seg: Seg) => void) {
	const id = `${P}-${slug}`;
	textures.push({
		id,
		name: `${name} (grunge)`,
		kind,
		size,
		draw: () => {
			const a = new Float32Array(size * size).fill(base);
			const seg: Seg = (ax, ay, bx, by, w, v) => {
				const R = Math.ceil(w + 2);
				for (let y = Math.floor(Math.min(ay, by) - R); y <= Math.max(ay, by) + R; y++)
					for (let x = Math.floor(Math.min(ax, bx) - R); x <= Math.max(ax, bx) + R; x++) {
						if (kind === 'tip' && (x < 0 || y < 0 || x >= size || y >= size)) continue;
						const c = edge(segDist(x + 0.5, y + 0.5, ax, ay, bx, by), w);
						if (c <= 0) continue;
						const i = (((y % size) + size) % size) * size + (((x % size) + size) % size);
						a[i] = a[i] * (1 - c) + v * c;
					}
			};
			paint(seg);
			return Uint8Array.from(a, (v) => Math.round(clamp01(v) * 255));
		}
	});
	return id;
}
type Seg = (ax: number, ay: number, bx: number, by: number, w: number, v: number) => void;

const edge = (d: number, r: number) => clamp01(r - d + 0.5);
const frac = (v: number) => v - Math.floor(v);

/** a wandering scratch: short straight bits, each turned a little */
function scratch(seg: Seg, r: () => number, x: number, y: number, a: number, len: number, w: number, v: number) {
	for (let s = 0; s < len; s += 4) {
		const [nx, ny] = [x + Math.cos(a) * 4, y + Math.sin(a) * 4];
		seg(x, y, nx, ny, w * (1 - (s / len) * 0.6), v);
		[x, y] = [nx, ny];
		a += (r() - 0.5) * 0.12;
	}
}

/** a ragged blob's edge radius at angle a (seeded) */
const ragged = (a: number, seed: number, rough = 0.18) =>
	0.62 +
	rough * (Math.sin(a * 3 + seed) * 0.5 + Math.sin(a * 7 + seed * 2) * 0.3 + Math.sin(a * 13 + seed * 3) * 0.2) +
	0.05 * (value(((a + Math.PI) / (Math.PI * 2)) * 64, seed, 64, 32, seed) - 0.5);

// ---- grains ----

const G = {
	rust: grain('rust', 'Rust', (x, y) => {
		const bloom = fbm(x, y, N, 6, 5, 0.55, 3);
		const pits = white(x, y, 5) > 0.9 ? 0.3 : 1;
		return levels(bloom + 0.15 * fbm(x, y, N, 48, 2, 0.5, 7), 0.42, 0.75) * pits;
	}),
	scratches: lineMarks('scratches', 'Scratches', 'grain', N, 0, (seg) => {
		const r = rng(11);
		for (let i = 0; i < 90; i++) {
			const a = -0.5 + (r() - 0.5) * 1.2;
			scratch(seg, r, r() * N, r() * N, a, 20 + r() * 90, 0.45 + r() * 0.5, 0.6 + r() * 0.4);
		}
	}),
	scratched: lineMarks('scratched-paint', 'Scratched paint', 'grain', N, 1, (seg) => {
		const r = rng(13);
		for (let i = 0; i < 160; i++) scratch(seg, r, r() * N, r() * N, r() * Math.PI, 15 + r() * 70, 0.5 + r() * 0.8, 0);
	}),
	dirt: grain('dirt', 'Dirt', (x, y) => {
		const clumps = fbm(x, y, N, 8, 4, 0.6, 17);
		return clamp01(levels(clumps, 0.4, 0.7) * (0.5 + white(x, y, 19) * 0.7));
	}),
	grime: grain('grime-streaks', 'Grime streaks', (x, y) => {
		const s = fbm(x * 8, y, N, 3, 3, 0.55, 23);
		return levels(s, 0.35, 0.7) * (0.7 + 0.3 * white(x, y, 29));
	}),
	crackle: grain('crackle', 'Crackle', (x, y) => {
		const w = (x2: number, y2: number) => worley(x2, y2, N, 16, 31, true);
		const wob = (fbm(x, y, N, 16, 2, 0.5, 37) - 0.5) * 6;
		return w(x + wob, y - wob) < 0.06 ? 0 : 1;
	}),
	crackLines: grain('crack-lines', 'Crack lines', (x, y) => {
		const wob = (fbm(x, y, N, 16, 2, 0.5, 41) - 0.5) * 8;
		const big = worley(x + wob, y + wob, N, 6, 43, true) < 0.03 ? 1 : 0;
		const small = worley(x - wob, y + wob, N, 18, 47, true) < 0.05 ? 0.7 : 0;
		return Math.max(big, small);
	}),
	peel: grain('peeling-paint', 'Peeling paint', (x, y) => {
		const v = fbm(x, y, N, 5, 5, 0.55, 53);
		if (v < 0.42) return 0.12; // bare patch: a little old colour left
		if (v < 0.445) return 1; // the curled, dark rim of the flake
		return 0.78;
	}),
	concrete: grain('concrete', 'Concrete', (x, y) => {
		const pits = worley(x, y, N, 30, 59) < 0.22 ? 0 : 1;
		const agg = levels(fbm(x, y, N, 32, 3, 0.5, 61), 0.42, 0.58);
		return pits * (0.1 + 0.7 * agg + 0.2 * white(x, y, 67));
	}),
	tide: grain('tide-marks', 'Tide marks', (x, y) => {
		const v = fbm(x, y, N, 3, 4, 0.5, 71) * 16;
		const f = frac(v);
		// only the tide lines take paint: a grey floor would show every dab's rim
		return edge(Math.min(f, 1 - f) * 18, 0.8);
	}),
	dust: lineMarks('dust-hairs', 'Dust and hairs', 'grain', N, 0, (seg) => {
		const r = rng(73);
		for (let i = 0; i < 900; i++) {
			const [x, y] = [r() * N, r() * N];
			seg(x, y, x + 0.01, y, 0.3 + r() ** 3 * 1.6, 0.6 + r() * 0.4);
		}
		for (let i = 0; i < 18; i++) scratch(seg, r, r() * N, r() * N, r() * Math.PI * 2, 20 + r() * 30, 0.35, 0.8);
	}),
	mould: grain('mould', 'Mould spots', (x, y) => {
		const cluster = fbm(x, y, N, 4, 2, 0.5, 79);
		const d = worley(x, y, N, 40, 83);
		return d < 0.12 + 0.35 * levels(cluster, 0.45, 0.7) ? 1 : 0;
	}),
	corrosion: grain('corrosion', 'Corrosion pits', (x, y) => {
		const d = worley(x, y, N, 20, 89);
		const big = worley(x, y, N, 7, 97);
		return d < 0.22 || big < 0.12 ? 1 : 0.18 * white(x, y, 101);
	}),
	grease: grain('grease', 'Grease smear', (x, y) => levels(fbm(x + y, y, N, 4, 3, 0.6, 103), 0.45, 0.56)),
	bleach: grain('bleach', 'Bleach spots', (x, y) => {
		const v = fbm(x, y, N, 8, 4, 0.55, 107);
		return v > 0.6 ? 0 : v > 0.57 ? 0.5 : 1;
	}),
	weathered: grain('weathered-wood', 'Weathered wood', (x, y) => {
		const grainLines = fbm(x * 10, y, N, 6, 3, 0.55, 109);
		const crack = worley(x * 3, y, N, 4, 113, true) < 0.02 ? 0 : 1;
		return levels(grainLines, 0.38, 0.62) * crack;
	})
};

// ---- tips ----

const T = {
	worn: tip('worn-edge', 'Worn edge', (u, v) => {
		const a = Math.atan2(v, u);
		const r = 0.86 + 0.08 * Math.sin(a * 9 + 1.3) + 0.05 * Math.sin(a * 23);
		const chip = value((u + 1) * 48, (v + 1) * 48, 96, 12, 117) > 0.68 ? 0 : 1;
		return Math.hypot(u, v) < r ? chip : 0;
	}),
	splotchA: tip('splotch-a', 'Grunge splotch', (u, v) => {
		const a = Math.atan2(v, u);
		const d = Math.hypot(u, v);
		const holes = fbm((u + 1) * 64, (v + 1) * 64, 128, 6, 4, 0.55, 121);
		return d < ragged(a, 1.7, 0.22) * 1.25 ? (holes > 0.6 ? 0.1 : holes > 0.55 ? 0.6 : 1) : 0;
	}),
	splotchB: tip('splotch-b', 'Spattered splotch', (u, v) => {
		const a = Math.atan2(v, u);
		const d = Math.hypot(u, v);
		const core = d < ragged(a, 4.2, 0.25) * 0.85;
		// droplets flung around it
		const drops = worley((u + 1) * 64, (v + 1) * 64, 128, 14, 127) < 0.16 && d < 0.95 && white(Math.floor((u + 1) * 7), Math.floor((v + 1) * 7), 131) > 0.55;
		return core || drops ? 1 : 0;
	}),
	square: tip('grunge-square', 'Grunge square', (u, v) => {
		const inSq = Math.max(Math.abs(u), Math.abs(v)) < 0.62 + 0.04 * (fbm((u + 1) * 64, (v + 1) * 64, 128, 16, 2, 0.5, 137) - 0.5) * 4;
		const wear = fbm((u + 1) * 64, (v + 1) * 64, 128, 8, 4, 0.55, 139);
		return inSq ? levels(wear, 0.35, 0.5) : 0;
	}),
	earth: tip('cracked-earth', 'Cracked earth', (u, v) => {
		if (Math.hypot(u, v) > 0.9 + 0.04 * Math.sin(Math.atan2(v, u) * 11)) return 0;
		return worley((u + 1) * 64, (v + 1) * 64, 128, 6, 149, true) < 0.05 ? 0 : 1;
	}),
	ring: tip('ring-stain', 'Ring stain', (u, v) => {
		const a = Math.atan2(v, u);
		const d = Math.hypot(u + 0.04 * Math.sin(a * 2), v);
		const r = 0.78 + 0.03 * Math.sin(a * 5 + 1) + 0.02 * Math.sin(a * 11);
		const rim = edge(Math.abs(d - r) * 64, 2.2 + 1.6 * Math.sin(a * 3) ** 2);
		const wash = d < r ? 0.18 * fbm((u + 1) * 64, (v + 1) * 64, 128, 4, 2, 0.5, 151) : 0;
		return Math.max(rim * (a > 2.4 && a < 2.9 ? 0.3 : 1), wash);
	}),
	chips: tip('grit-chip', 'Grit chip', (u, v) => {
		const a = Math.atan2(v, u);
		return Math.hypot(u, v) < 0.55 + 0.3 * Math.abs(Math.sin(a * 3 + 0.4)) * Math.cos(a * 2) ? 1 : 0;
	}),
	scratchTip: lineMarks('scratch-cluster', 'Scratch cluster', 'tip', 128, 0, (seg) => {
		const r = rng(157);
		for (let i = 0; i < 7; i++) {
			const y = 30 + r() * 68;
			scratch(seg, r, 12 + r() * 20, y, (r() - 0.5) * 0.3, 60 + r() * 30, 0.6 + r() * 0.7, 1);
		}
	}),
	roller: tip('distress-roller', 'Distressed roller', (u, v) => {
		if (Math.abs(v) > 0.88 || Math.abs(u) > 0.35) return 0;
		return fbm(64, (v + 1) * 64, 128, 16, 3, 0.5, 163) > 0.45 ? 1 : 0.15;
	})
};

// ---- brushes ----

type Opts = Partial<Omit<Spec, 'pack' | 'slug' | 'name' | 'description'>> & { scale?: number; strength?: number };

function fill(slug: string, name: string, description: string, g: string, o: Opts = {}) {
	const { scale = 1, strength = 1, ...rest } = o;
	return brush({
		pack: P,
		slug,
		name,
		description,
		size: 16,
		hardness: 0.88,
		opacity: 1,
		spacing: 3,
		...rest,
		texture: { grain: g, grainScale: scale, grainStrength: strength, ...rest.texture }
	});
}
const shader = (slug: string, name: string, description: string, g: string, o: Opts = {}) =>
	fill(slug, name, description, g, { base: 'soft', size: 24, ...o });

/** scattered marks with a tip picture, each turned at random */
function scatter(slug: string, name: string, description: string, t: string, o: Opts = {}) {
	return brush({
		pack: P,
		slug,
		name,
		description,
		size: 8,
		sizeRandom: 0.6,
		hardness: 1,
		opacity: 1,
		scatter: 2.5,
		spacing: 0.5,
		spin: true,
		...o,
		texture: { tip: t, ...o.texture }
	});
}

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Grunge & distress',
		description: 'Rust, scratches, dirt, worn edges, crackle, peeling paint, concrete, stains, dust and distressed stamps.',
		textures,
		brushes: [
			shader('rust', 'Rust bloom shader', 'Blotchy, pitted rust that blooms as you build it up.', G.rust),
			fill('rust-fill', 'Rusted metal fill', 'A hard fill of patchy, pitted rust over metal.', G.rust, { scale: 0.6 }),
			fill('scratches', 'Scratch texture', 'Paints only fine wandering scratches, for scuffed metal and glass.', G.scratches, { size: 20 }),
			fill('scratched-paint', 'Scratched paint fill', 'Solid paint criss-crossed by bare scratches.', G.scratched),
			scatter('scratch-cluster', 'Scratch marks', 'Clusters of wandering scratches flung along the line, each turned its own way.', T.scratchTip, {
				size: 20,
				sizeRandom: 0.4,
				scatter: 1,
				spacing: 0.6
			}),
			shader('dirt', 'Dirt shader', 'Gritty, clumped dirt for grubby corners and ground.', G.dirt),
			shader('grime-streaks', 'Grime streaks', 'Dirt that runs down in vertical streaks, like rain-washed walls.', G.grime),
			brush({
				pack: P,
				slug: 'worn-edge',
				name: 'Chipped edge',
				description: 'A ragged, chipped line for worn edges on metal, wood and painted corners.',
				size: 6,
				hardness: 1,
				opacity: 1,
				spacing: 1.6,
				spin: true,
				sizeRandom: 0.3,
				texture: { tip: T.worn }
			}),
			fill('crackle', 'Crackle glaze fill', 'Paint split by a net of fine cracks, like old varnish or glaze.', G.crackle),
			fill('crack-lines', 'Crack lines', 'Paints only the cracks: a net of big and small splits, for walls and dry mud.', G.crackLines, { size: 20 }),
			fill('peeling-paint', 'Peeling paint', 'Paint flaking off in patches, each flake with a dark curled rim.', G.peel, { size: 20 }),
			shader('concrete', 'Concrete grit shader', 'Pitted, gritty concrete that builds up in the hollows.', G.concrete),
			fill('concrete-fill', 'Concrete fill', 'A hard fill of pitted concrete with a little aggregate.', G.concrete, { scale: 2.2 }),
			shader('tide-marks', 'Water stain shader', 'Wavy tide-mark lines left by dried water, for damp walls and old paper.', G.tide),
			stamp(P, 'ring-stain', 'Ring stain stamp', T.ring, 26),
			fill('dust-hairs', 'Dust and hair', 'Paints only specks of dust and stray hairs, for old film and dirty glass.', G.dust, { size: 22 }),
			fill('mould', 'Mould spots', 'Clusters of little round spots, for mould, mildew and foxing.', G.mould, { size: 20 }),
			stamp(P, 'splotch-a', 'Grunge splotch stamp', T.splotchA, 26),
			stamp(P, 'splotch-b', 'Spattered splotch stamp', T.splotchB, 26),
			stamp(P, 'grunge-square', 'Grunge square stamp', T.square, 26),
			stamp(P, 'cracked-earth', 'Cracked earth stamp', T.earth, 26),
			scatter('splotch-scatter', 'Splotch scatter', 'Ragged, holey splotches strewn along the stroke, for quick grunge.', T.splotchA, { size: 10 }),
			scatter('grit-chips', 'Grit chips', 'Small sharp chips and flakes scattered around, like debris or chipped paint.', T.chips, {
				size: 3,
				sizeRandom: 0.8,
				scatter: 4,
				spacing: 0.6
			}),
			brush({
				pack: P,
				slug: 'distress-roller',
				name: 'Distressed roller',
				description: 'A broken, streaky band that follows your stroke, like a worn-out paint roller.',
				size: 16,
				hardness: 1,
				opacity: 1,
				follow: true,
				angle: 0,
				spacing: 4,
				texture: { tip: T.roller, grain: G.dirt, grainScale: 1, grainStrength: 0.4 }
			}),
			shader('weathered-wood', 'Weathered wood shader', 'Shading that brings out grey, split wood grain, for old planks and fences.', G.weathered),
			fill('corrosion', 'Corrosion pits', 'Paints pits and holes eaten into metal, big and small.', G.corrosion),
			shader('grease', 'Grease smear', 'Soft, slanting smears, like greasy fingers or oily dirt.', G.grease, { opacity: 0.85, hardness: 0.45, size: 28 }),
			fill('bleach', 'Bleached fill', 'Solid paint with pale, bleached-out blotches.', G.bleach),
			brush({
				pack: P,
				slug: 'grunge-pencil',
				name: 'Grunge pencil',
				description: 'A gritty pencil dragged across dirt grain, for scuffs and quick distressed marks.',
				base: 'pencil',
				size: 8,
				opacity: 0.8,
				texture: { grain: G.concrete, grainScale: 0.6, grainStrength: 1 }
			})
		]
	}
];
