/**
 * Watercolour FX: the happy accidents of watercolour, on purpose: blooms, backruns and
 * cauliflower edges, salt, sponge and cling-film textures, splatter, spatter and drips,
 * dropped-in colour and tide-lines. Textures are drawn with `noise.ts`; drops, blooms and
 * splashes are stamps drawn from maths.
 */
import { brush, stamp, type BrushDef, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, rng, smooth } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'watercolour-fx';

type Wash = { edge: number; bleed: number; granulation: number };
type Tex = NonNullable<Spec['texture']>;

// ---- pictures ----

/** smooth value noise that tiles every `period` px, with `cx` × `cy` cells (stretched grain) */
function aniso(x: number, y: number, period: number, cx: number, cy: number, seed: number) {
	const fx = (x / period) * cx;
	const fy = (y / period) * cy;
	const [x0, y0] = [Math.floor(fx), Math.floor(fy)];
	const f = (t: number) => t * t * (3 - 2 * t);
	const [tx, ty] = [f(fx - x0), f(fy - y0)];
	const w = (v: number, p: number) => ((v % p) + p) % p;
	const g = (i: number, j: number) => white(w(i, cx), w(j, cy), seed);
	const top = g(x0, y0) * (1 - tx) + g(x0 + 1, y0) * tx;
	const bot = g(x0, y0 + 1) * (1 - tx) + g(x0 + 1, y0 + 1) * tx;
	return top * (1 - ty) + bot * ty;
}

const tip = (size: number, f: (u: number, v: number) => number) =>
	drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size);

/** a ragged edge: radius multiplier round the circle (fractal noise sampled round a ring, so no seam) */
function ragged(seed: number, amt: number, lobes: number[]) {
	const R = 60 + lobes[0] * 8;
	const oct = Math.min(5, lobes.length);
	return (a: number) =>
		1 + amt * 5.5 * (fbm(500 + Math.cos(a) * R, 500 + Math.sin(a) * R, 1000, 120, oct, 0.6, seed) - 0.5);
}

/** a bloom: a pale middle pushed out to a dark, frilly rim */
const bloomEdge = ragged(5, 0.08, [5, 9, 17, 29, 41]);
const bloom = () =>
	tip(128, (u, v) => {
		const r = Math.hypot(u, v) / (0.78 * bloomEdge(Math.atan2(v, u)));
		const n = fbm((u + 1) * 64, (v + 1) * 64, 128, 8, 3, 0.5, 6);
		const fill = 0.28 + 0.2 * n;
		const rim = smooth(0.7, 0.97, r) * smooth(1.03, 0.97, r);
		return clamp01((fill + 0.75 * rim) * smooth(1.04, 0.98, r));
	});

/** a cauliflower: a big bloom whose rim breaks into fronds */
const caulEdge = ragged(8, 0.12, [4, 7, 13, 23, 37, 53]);
const cauliflower = () =>
	tip(128, (u, v) => {
		const a = Math.atan2(v, u);
		const d = Math.hypot(u, v);
		const r = d / (0.72 * caulEdge(a));
		const frond = value((a + Math.PI) * 30, d * 40, 1000, 1000, 9);
		const fill = 0.5 + 0.25 * fbm((u + 1) * 64, (v + 1) * 64, 128, 6, 3, 0.5, 10);
		const rim = smooth(0.75, 0.98, r) * smooth(1.25, 1.0, r);
		const fronds = r > 1 && r < 1.28 ? smooth(1.28, 1.02, r) * levels(frond, 0.45, 0.7) : 0;
		return clamp01((r < 1 ? fill * (1 - 0.6 * rim) + rim : 0) + fronds) * smooth(0.95, 0.9, d);
	});

/** a backrun: a fan of water pushing back into a drying wash, with a jagged front */
const backrunFrill = ragged(12, 0.11, [9, 17, 29, 47, 61]);
const backrun = () =>
	tip(128, (u, v) => {
		// a lopsided pale blob; the side the water pushed into breaks into a frilly front
		const [x, y] = [u + 0.06, v - 0.04];
		const d = Math.hypot(x, y);
		const a = Math.atan2(y, x);
		const push = smooth(-0.1, 0.8, Math.cos(a + 0.6));
		const body = 0.6 * (1 + 0.16 * Math.cos(a + 0.6) + 0.07 * Math.sin(2 * a + 1.3) + 0.04 * Math.sin(3 * a + 0.4));
		const front = body * (1 + push * (backrunFrill(a) - 1));
		const r = d / front;
		const inside = 0.22 + 0.22 * fbm((u + 1) * 64, (v + 1) * 64, 128, 6, 3, 0.5, 12);
		const rimW = 0.06 + 0.08 * push;
		const rim = smooth(1 - rimW * 2, 1 - rimW * 0.3, r) * smooth(1.03, 0.99, r);
		return clamp01((r < 1 ? inside : 0) + (0.45 + 0.45 * push) * rim) * smooth(0.95, 0.9, Math.hypot(u, v));
	});

/** a drop of colour: round, darker at its rim, with a satellite or two */
const drop = () =>
	tip(128, (u, v) => {
		const r = Math.hypot(u + 0.1, v + 0.05) / 0.62;
		const body = smooth(1.02, 0.96, r) * (0.55 + 0.45 * smooth(0.6, 0.98, r));
		const sat1 = smooth(0.1, 0.07, Math.hypot(u - 0.62, v - 0.52));
		const sat2 = smooth(0.06, 0.04, Math.hypot(u - 0.72, v + 0.35));
		return clamp01(body + sat1 + sat2);
	});

/** a splash: a burst of drops and streaks flung from a middle */
const splashDrops = (() => {
	const r = rng(77);
	const out: number[][] = [[0, 0, 0.3]];
	for (let i = 0; i < 26; i++) {
		const a = r() * Math.PI * 2;
		const d = 0.25 + r() ** 0.7 * 0.65;
		out.push([Math.cos(a) * d, Math.sin(a) * d, 0.02 + r() * 0.08 * (1.1 - d)]);
	}
	return out;
})();
const splash = () =>
	tip(128, (u, v) => {
		let m = 0;
		for (const [x, y, s] of splashDrops) m = Math.max(m, smooth(s, s * 0.8, Math.hypot(u - x, v - y)));
		// streaks out from the middle
		const a = Math.atan2(v, u);
		const d = Math.hypot(u, v);
		const ray = smooth(0.06, 0.02, Math.abs(Math.sin(a * 7 + 0.5))) * smooth(0.6, 0.25, d);
		return clamp01(m + ray);
	});

/** a drip: a blob with a run hanging below it and a bead at its foot */
const drip = () =>
	tip(128, (u, v) => {
		const blob = smooth(0.3, 0.26, Math.hypot(u, (v + 0.55) * 1.1));
		const w = 0.09 * (1 - 0.4 * smooth(-0.5, 0.6, v)) * (1 + 0.15 * Math.sin(v * 9));
		const run = v > -0.55 && v < 0.72 ? smooth(w, w * 0.7, Math.abs(u - 0.03 * Math.sin(v * 4))) : 0;
		const bead = smooth(0.15, 0.12, Math.hypot(u - 0.02, v - 0.74));
		return clamp01(blob + run + bead);
	});

/** salt: pale starry crystals in a dark wash */
const saltBurst = () => {
	const r = rng(91);
	const stars = Array.from({ length: 22 }, () => {
		const a = r() * Math.PI * 2;
		const d = Math.sqrt(r()) * 0.7;
		return [Math.cos(a) * d, Math.sin(a) * d, 0.05 + r() * 0.1, r() * 6];
	});
	return tip(128, (u, v) => {
		const d = Math.hypot(u, v);
		const field = smooth(0.92, 0.8, d) * (0.8 + 0.2 * fbm((u + 1) * 64, (v + 1) * 64, 128, 6, 2, 0.5, 92));
		let hole = 0;
		for (const [x, y, s, ph] of stars) {
			const dd = Math.hypot(u - x, v - y);
			const aa = Math.atan2(v - y, u - x);
			const rr = s * (0.55 + 0.45 * Math.abs(Math.cos(aa * 3 + ph)));
			hole = Math.max(hole, smooth(rr, rr * 0.5, dd) * 0.85);
		}
		return clamp01(field * (1 - hole));
	});
};

/** a tide-line: just the dried rim of a puddle, uneven in weight */
const ringEdge = ragged(14, 0.06, [3, 5, 8]);
const tideRing = () =>
	tip(128, (u, v) => {
		// a thin ring that wanders gently in and out (only slow waves, so no spikes)
		const a = Math.atan2(v, u);
		const edge = 0.8 * (1 + 0.045 * Math.sin(a * 2 + 1) + 0.03 * Math.sin(a * 3 + 2.2) + 0.015 * Math.sin(a * 5 + 0.5));
		const r = Math.hypot(u, v) / edge;
		const w = 0.025 + 0.02 * (1 + Math.sin(a + 1));
		return smooth(w, w * 0.35, Math.abs(r - 0.95)) + 0.1 * smooth(0.95, 0.85, r);
	});

/** a puddle: a lopsided pool, pale inside, pigment gathered round its edge */
const puddleEdge = ragged(19, 0.18, [2, 3, 6, 11]);
const puddle = () =>
	tip(128, (u, v) => {
		const r = Math.hypot(u * 0.9, v * 1.2) / (0.78 * puddleEdge(Math.atan2(v, u)));
		const g = levels(worley((u + 1) * 64, (v + 1) * 64, 128, 18, 20), 0.1, 0.6);
		return clamp01((0.4 + 0.3 * (1 - g) + 0.5 * smooth(0.75, 1, r)) * smooth(1.02, 0.97, r));
	});

/** two drops run together */
const twinDrop = () =>
	tip(128, (u, v) => {
		const a = Math.hypot(u + 0.3, v + 0.2) / 0.45;
		const b = Math.hypot(u - 0.35, v - 0.3) / 0.35;
		const m = Math.min(a, b, 0.5 * (a + b) - 0.12);
		return clamp01(smooth(1.02, 0.96, m) * (0.5 + 0.5 * smooth(0.65, 0.98, m)));
	});

/** cauliflower edge tip for brushes: a frilled disc */
const frillEdge = ragged(23, 0.1, [6, 11, 19, 31]);
const frill = () =>
	tip(96, (u, v) => {
		const r = Math.hypot(u, v) / (0.82 * frillEdge(Math.atan2(v, u)));
		return clamp01(smooth(1.02, 0.95, r) * (0.3 + 0.7 * smooth(0.6, 0.95, r)));
	});

/** a sea sponge: a porous lump */
const spongeEdge = (a: number) =>
	1 + 0.08 * Math.sin(2 * a + 0.3) + 0.06 * Math.sin(3 * a + 1.9) + 0.04 * Math.sin(5 * a + 0.7) + 0.025 * Math.sin(8 * a + 2.4);
const spongeTip = () =>
	tip(96, (u, v) => {
		// an irregular sea-sponge lump, holes big and small
		const body = smooth(0.92, 0.72, Math.hypot(u, v) / spongeEdge(Math.atan2(v, u)));
		const big = levels(worley((u + 1) * 48, (v + 1) * 48, 96, 5, 31), 0.16, 0.32);
		const small = levels(worley((u + 1) * 48, (v + 1) * 48, 96, 13, 32), 0.08, 0.28);
		const n = fbm((u + 1) * 48, (v + 1) * 48, 96, 6, 3, 0.5, 33);
		return body * Math.min(big, small) * (0.7 + 0.45 * n);
	});

/** a spatter drop for brushes: a dot with a tiny tail */
const speck = () =>
	tip(64, (u, v) => clamp01(smooth(0.55, 0.45, Math.hypot(u, v)) + smooth(0.12, 0.08, Math.hypot(u - 0.62, v + 0.4))));

/** salt texture: a dark wash broken by pale crystal stars (256, tiles) */
const saltGrain = (cells: number, seed: number) => () =>
	drawField((x, y) => {
		const w1 = worley(x, y, 256, cells, seed);
		const w2 = worley(x, y, 256, cells * 2, seed + 3);
		const star = Math.min(w1 * 1.4, w2 * 2.2);
		const wash = 0.75 + 0.25 * fbm(x, y, 256, 8, 3, 0.5, seed + 9);
		return wash * (0.15 + 0.85 * smooth(0.12, 0.5, star));
	}, 256);

/** sponge texture: open pores (256, tiles) */
const spongeGrain = () =>
	drawField((x, y) => {
		const w = worley(x, y, 256, 26, 41);
		const f = fbm(x, y, 256, 16, 2, 0.5, 42);
		return levels(w + 0.3 * f, 0.22, 0.5);
	}, 256);

/** cling film: crinkled, sharp creases where pigment gathers (256, tiles) */
const clingGrain = () =>
	drawField((x, y) => {
		const dx = 30 * (fbm(x, y, 256, 4, 3, 0.5, 52) - 0.5);
		const dy = 30 * (fbm(x, y, 256, 4, 3, 0.5, 53) - 0.5);
		const e = worley(x + dx, y + dy, 256, 10, 51, true);
		const e2 = worley(x - dy, y + dx, 256, 5, 54, true);
		return 0.2 + 0.55 * smooth(0.12, 0.0, e) * 0 + 0.8 * Math.max(smooth(0.1, 0.0, e), 0.7 * smooth(0.08, 0.0, e2)) + 0.15 * fbm(x, y, 256, 16, 2, 0.5, 55);
	}, 256);

/** alcohol cells: round pale cells pushed open in the wash (256, tiles) */
const cellGrain = () =>
	drawField((x, y) => {
		const d = worley(x, y, 256, 12, 61);
		const e = worley(x, y, 256, 12, 61, true);
		return clamp01(0.2 + 0.3 * smooth(0.3, 0.05, d) + 0.8 * smooth(0.12, 0.0, e));
	}, 256);

/** wax resist: pale scribbled lines where the wax repels paint (256, tiles) */
const waxGrain = () =>
	drawField((x, y) => {
		const a = aniso(x, y, 256, 64, 6, 71);
		const b = fbm(x, y, 256, 32, 2, 0.5, 72);
		const line = Math.abs(Math.sin(((y + 14 * value(x, y, 256, 4, 73)) / 256) * Math.PI * 22));
		return 1 - smooth(0.55, 0.15, line) * levels(a + 0.4 * b, 0.3, 0.6);
	}, 256);

/** kitchen towel: a quilted dimple pattern pressed into the wash (256, tiles) */
const towelGrain = () =>
	drawField((x, y) => {
		// the quilt pressed unevenly: its grid pushed about by soft noise (all tiling at 256)
		const k = (2 * Math.PI * 8) / 256;
		const wx = x + 32 * (fbm(x, y, 256, 4, 3, 0.5, 82) - 0.5);
		const wy = y + 32 * (fbm(x, y, 256, 4, 3, 0.5, 83) - 0.5);
		const q = Math.abs(Math.sin(wx * k) * Math.sin(wy * k)) * (0.75 + 0.5 * value(x, y, 256, 8, 84));
		const n = fbm(x, y, 256, 32, 2, 0.5, 81);
		return 0.25 + 0.75 * levels(q + 0.35 * n, 0.15, 0.9);
	}, 256);

/** masking-fluid flecks: hard white specks on full paint (256, tiles) */
const fleckGrain = () =>
	drawField((x, y) => {
		const w = worley(x, y, 256, 30, 85);
		const keep = white(Math.floor(x / 256 * 30), Math.floor(y / 256 * 30), 86);
		return w < 0.18 && keep > 0.35 ? 0 : 1;
	}, 256);

// ---- brushes ----

const PAPER = 'pic-acg-paper-5';

function fx(
	slug: string,
	name: string,
	description: string,
	wash: Wash | null,
	o: Partial<Spec> & { size: number },
	tex: Tex = {}
): BrushDef {
	return brush({
		pack: P,
		slug,
		name,
		description,
		hardness: 0.55,
		opacity: 0.85,
		opacityPressure: 0.4,
		spacing: o.size > 20 ? 3.2 : 4,
		...o,
		texture: { grain: PAPER, grainScale: 1.5, grainStrength: 0.3, ...(wash ? { wash } : {}), ...tex }
	});
}

const pics: [string, string, 'tip' | 'grain', number, () => Uint8Array][] = [
	['bloom', 'Bloom', 'tip', 128, bloom],
	['cauliflower', 'Cauliflower bloom', 'tip', 128, cauliflower],
	['backrun', 'Backrun', 'tip', 128, backrun],
	['drop', 'Colour drop', 'tip', 128, drop],
	['twin-drop', 'Merged drops', 'tip', 128, twinDrop],
	['splash', 'Splash burst', 'tip', 128, splash],
	['drip', 'Drip run', 'tip', 128, drip],
	['salt-burst', 'Salt burst', 'tip', 128, saltBurst],
	['tide-ring', 'Tide ring', 'tip', 128, tideRing],
	['puddle', 'Dried puddle', 'tip', 128, puddle],
	['frill', 'Frilled edge', 'tip', 96, frill],
	['sponge', 'Sea sponge', 'tip', 96, spongeTip],
	['speck', 'Spatter speck', 'tip', 64, speck],
	['salt', 'Table salt', 'grain', 256, saltGrain(22, 101)],
	['rock-salt', 'Rock salt', 'grain', 256, saltGrain(9, 111)],
	['sponge-grain', 'Sponge pores', 'grain', 256, spongeGrain],
	['cling', 'Cling film', 'grain', 256, clingGrain],
	['cells', 'Alcohol cells', 'grain', 256, cellGrain],
	['wax', 'Wax resist', 'grain', 256, waxGrain],
	['towel', 'Kitchen towel', 'grain', 256, towelGrain],
	['flecks', 'Masking flecks', 'grain', 256, fleckGrain]
];

const FX = (s: string) => `${P}-${s}`;

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Watercolour FX',
		description:
			'Watercolour’s happy accidents on demand: blooms, backruns, cauliflower edges, salt, sponge and cling-film textures, splatter, drips and dropped-in colour.',
		textures: pics.map(([id, name, kind, size, draw]) => ({
			id: FX(id),
			name: `Watercolour FX ${name.toLowerCase()}`,
			kind,
			size,
			draw
		})),
		brushes: [
			// ---- stamps ----
			stamp(P, 'bloom-stamp', 'Watercolour bloom stamp', FX('bloom'), 26),
			stamp(P, 'cauliflower-stamp', 'Cauliflower bloom stamp', FX('cauliflower'), 26),
			stamp(P, 'backrun-stamp', 'Backrun stamp', FX('backrun'), 26),
			stamp(P, 'drop-stamp', 'Colour drop stamp', FX('drop'), 20),
			stamp(P, 'twin-drop-stamp', 'Merged drops stamp', FX('twin-drop'), 22),
			stamp(P, 'splash-stamp', 'Watercolour splash stamp', FX('splash'), 28),
			stamp(P, 'drip-stamp', 'Watercolour drip stamp', FX('drip'), 28),
			stamp(P, 'salt-stamp', 'Salt burst stamp', FX('salt-burst'), 26),
			stamp(P, 'tide-stamp', 'Tide ring stamp', FX('tide-ring'), 26),
			stamp(P, 'puddle-stamp', 'Dried puddle stamp', FX('puddle'), 26),

			// ---- blooms, backruns and edges ----
			fx('bloom-brush', 'Blooming watercolour', 'Water creeping back into a drying wash: each dab blooms with a pale middle and a frilly dark rim.',
				{ edge: 0.6, bleed: 0.35, granulation: 0.2 },
				{ size: 16, spacing: 0.8, sizeRandom: 0.45, spin: true, scatter: 0.4, opacityPressure: 0.2 },
				{ tip: FX('bloom') }),
			fx('backrun-edge', 'Backrun edge', 'A crinkled, frilled edge along the stroke, as when a wet stroke runs into a damp one.',
				{ edge: 0.8, bleed: 0.15, granulation: 0.1 },
				{ size: 12, spacing: 1.6, spin: true, sizeRandom: 0.25 },
				{ tip: FX('frill') }),
			fx('cauliflower-brush', 'Cauliflower edges', 'Big, uneven blooms that break into fronds: for foliage, clouds and loose backgrounds.',
				{ edge: 0.5, bleed: 0.5, granulation: 0.2 },
				{ size: 18, spacing: 0.6, spin: true, sizeRandom: 0.4, scatter: 0.5, opacity: 0.7, opacityPressure: 0.2 },
				{ tip: FX('cauliflower') }),
			fx('wet-edge', 'Wet edges only', 'Only the dried rim of the stroke stays: a clear middle outlined in darker pigment.',
				{ edge: 1, bleed: 0.1, granulation: 0.05 },
				{ size: 14, hardness: 0.8, opacity: 1, opacityPressure: 0 }),
			fx('tide-line', 'Tide-line marks', 'Overlapping rings like dried puddles: hard pigment lines left by water that pooled and dried.',
				{ edge: 0.3, bleed: 0, granulation: 0.1 },
				{ size: 12, spacing: 0.7, sizeRandom: 0.5, scatter: 0.5, spin: true, opacityPressure: 0.1 },
				{ tip: FX('tide-ring') }),
			fx('bleed-line', 'Bleeding watercolour line', 'A thin line drawn into wet paper: it fuzzes out into feathery fringes.',
				{ edge: 0.05, bleed: 0.65, granulation: 0.15 },
				{ size: 5, hardness: 0.7, opacity: 1, opacityPressure: 0.3, sizePressure: 0.6 }),

			// ---- textures ----
			fx('salt', 'Salt texture wash', 'A wash sprinkled with table salt: tiny pale stars where the crystals soaked up the paint.',
				{ edge: 0.3, bleed: 0.15, granulation: 0.2 },
				{ size: 20, opacity: 0.95, hardness: 0.5, opacityPressure: 0.2 },
				{ grain: FX('salt'), grainScale: 1, grainStrength: 0.85 }),
			fx('rock-salt', 'Rock salt texture', 'Coarse rock salt on a wet wash: big snowflake-like bursts for snow, stars and stone.',
				{ edge: 0.4, bleed: 0.1, granulation: 0.25 },
				{ size: 18, opacity: 1, hardness: 0.8, opacityPressure: 0.2, sizePressure: 0.7 },
				{ grain: FX('rock-salt'), grainScale: 1.6, grainStrength: 0.95 }),
			fx('sponge-wash', 'Sponge texture wash', 'Colour pressed on with a sponge: an open, pitted texture for foliage, rock and sand.',
				{ edge: 0.35, bleed: 0, granulation: 0.2 },
				{ size: 16, opacity: 1, hardness: 0.6, opacityPressure: 0.2, ratio: 2, follow: true, angle: 90 },
				{ grain: FX('sponge-grain'), grainScale: 1, grainStrength: 0.9 }),
			fx('sea-sponge', 'Sea sponge dabs', 'A natural sponge dabbed and turned: clumps of porous texture for trees and hedges.',
				{ edge: 0.3, bleed: 0.05, granulation: 0.2 },
				{ size: 16, spacing: 0.7, spin: true, scatter: 0.4, sizeRandom: 0.3, opacity: 0.95, opacityPressure: 0.2 },
				{ tip: FX('sponge') }),
			fx('cling-film', 'Cling film texture', 'A wash covered with crumpled cling film: sharp, crystal-like creases of pigment.',
				{ edge: 0.2, bleed: 0, granulation: 0.1 },
				{ size: 22, opacity: 0.95, hardness: 0.5, opacityPressure: 0.2 },
				{ grain: FX('cling'), grainScale: 0.8, grainStrength: 0.85 }),
			fx('alcohol-cells', 'Alcohol cell wash', 'Drops of alcohol pushed into a wet wash: round cells with darker walls.',
				{ edge: 0.25, bleed: 0.1, granulation: 0.1 },
				{ size: 22, opacity: 0.95, hardness: 0.5, opacityPressure: 0.2 },
				{ grain: FX('cells'), grainScale: 1, grainStrength: 0.85 }),
			fx('wax-resist', 'Wax resist wash', 'A wash over wax crayon marks: the paint beads off and leaves pale broken lines.',
				{ edge: 0.3, bleed: 0.1, granulation: 0.2 },
				{ size: 18, opacity: 1, hardness: 0.75, opacityPressure: 0.2, sizePressure: 0.4, ratio: 1.5, follow: true, angle: 90 },
				{ grain: FX('wax'), grainScale: 2, grainStrength: 1 }),
			fx('towel-print', 'Paper towel print', 'A kitchen towel pressed into wet paint: a soft quilted print for clouds and texture.',
				{ edge: 0.2, bleed: 0.05, granulation: 0.1 },
				{ size: 22, opacity: 0.9, hardness: 0.45, opacityPressure: 0.2 },
				{ grain: FX('towel'), grainScale: 1.1, grainStrength: 0.75 }),
			fx('masked-flecks', 'Masked fleck wash', 'A wash over flicked masking fluid: crisp white specks left untouched in the colour.',
				{ edge: 0.35, bleed: 0.1, granulation: 0.15 },
				{ size: 16, opacity: 1, hardness: 0.8, opacityPressure: 0.2, ratio: 3, angle: 30 },
				{ grain: FX('flecks'), grainScale: 1, grainStrength: 1 }),
			fx('sediment-dust', 'Sediment dust', 'A dusting of loose pigment grains: settles into speckled texture where you brush.',
				{ edge: 0, bleed: 0, granulation: 0.6 },
				{ size: 2, spacing: 1, scatter: 6, hardness: 0.8, opacityPressure: 0.3, opacity: 0.8,
					set: { radius_logarithmic: [Math.log(2), { random: [[0, -0.7], [1, 0.3]] }], opaque_linearize: [0] } },
				{ grain: 'pic-oga-paper-2', grainScale: 1, grainStrength: 0.6 }),

			// ---- splatter, spatter and drips ----
			fx('splatter', 'Watercolour splatter', 'Paint flicked off a loaded brush: drops of every size flung around the stroke.',
				{ edge: 0.6, bleed: 0.05, granulation: 0.1 },
				{ size: 6, spacing: 0.35, scatter: 3.5, opacityPressure: 0, hardness: 0.9,
					set: { radius_logarithmic: [Math.log(6), { random: [[0, -1.3], [0.75, 0], [1, 0.8]] }], opaque_linearize: [0] } },
				{ tip: FX('speck'), grainStrength: 0.15 }),
			fx('toothbrush', 'Toothbrush spatter', 'A toothbrush rubbed over a comb: a fine mist of tiny dots for stars, sand and spray.',
				{ edge: 0.5, bleed: 0, granulation: 0 },
				{ size: 1.5, spacing: 0.5, scatter: 9, hardness: 0.9, opacityPressure: 0,
					set: { radius_logarithmic: [Math.log(1.5), { random: [[0, -0.6], [1, 0.5]] }], opaque_linearize: [0] } }),
			fx('flicks', 'Flicked spatter', 'Fast flicks of paint: streaked drops thrown out ahead of the stroke.',
				{ edge: 0.5, bleed: 0, granulation: 0 },
				{ size: 4, spacing: 0.4, scatter: 2, ratio: 3.5, follow: true, angle: 0, hardness: 0.9, opacityPressure: 0,
					set: { offset_by_speed: [1.2], radius_logarithmic: [Math.log(4), { random: [[0, -1], [1, 0.6]] }], opaque_linearize: [0] } }),
			fx('splash-scatter', 'Splash scatter', 'Whole splashes thrown along the stroke, each turned its own way.',
				{ edge: 0.5, bleed: 0, granulation: 0.1 },
				{ size: 12, spacing: 0.3, scatter: 1.5, spin: true, sizeRandom: 0.5, opacityPressure: 0 },
				{ tip: FX('splash') }),
			fx('drips', 'Watercolour drips', 'Paint so wet it runs: a row of drips hangs down from the stroke.',
				{ edge: 0.55, bleed: 0, granulation: 0.1 },
				{ size: 14, spacing: 0.45, sizeRandom: 0.5, opacityPressure: 0.1, hardness: 0.9 },
				{ tip: FX('drip') }),

			// ---- colour drops ----
			fx('colour-drops', 'Dropped-in colour', 'Colour dropped from a loaded brush into a wet wash: round, soft-edged pools.',
				{ edge: 0.55, bleed: 0.55, granulation: 0.15 },
				{ size: 12, spacing: 0.4, sizeRandom: 0.5, scatter: 0.8, hardness: 0.6, opacityPressure: 0.1 }),
			fx('pigment-drops', 'Pigment drops in water', 'Pigment touched into clean water: it explodes outwards in soft, uneven clouds.',
				{ edge: 0.15, bleed: 1, granulation: 0.3 },
				{ size: 12, spacing: 0.5, scatter: 1, sizeRandom: 0.5, hardness: 0.4, opacity: 0.8, jitter: { light: 0.5, hue: 0.4 } }),
			fx('drop-trail', 'Drop trail', 'A trail of crisp round drops with dark rims, like paint dripped from a held brush.',
				{ edge: 0.3, bleed: 0, granulation: 0.05 },
				{ size: 7, spacing: 0.35, sizeRandom: 0.4, scatter: 0.3, spin: true, hardness: 1, opacityPressure: 0 },
				{ tip: FX('drop') }),

			fx('spritz', 'Spray-bottle spritz', 'A mist of water and pigment from a spray bottle: soft speckles that bleed into each other.',
				{ edge: 0.3, bleed: 0.5, granulation: 0.2 },
				{ size: 3, spacing: 0.8, scatter: 5, hardness: 0.6, opacity: 0.7, opacityPressure: 0.2,
					set: { radius_logarithmic: [Math.log(3), { random: [[0, -0.8], [1, 0.6]] }], opaque_linearize: [0] } },
				{ grain: 'pic-acg-paper-3', grainScale: 1.2, grainStrength: 0.4 })
		]
	}
];
