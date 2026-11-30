/**
 * Ink Wash: sumi-e and Chinese ink painting. Loaded and dry ink, bamboo, orchid and
 * bone strokes, flying-white dry brush, broken and split brushes, texture strokes for
 * rocks and hills, dots of every kind, splashed ink, and graded washes that bleed into
 * rice paper (`texture.wash`). Papers, tips and stamps are drawn from maths here.
 */
import { brush, stamp, type BrushDef, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, rng, smooth } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'ink-wash';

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

/** a ragged edge round the circle (noise sampled round a ring: no seam) */
const ragged = (seed: number, amt: number, R = 22, oct = 5) => (a: number) =>
	1 + amt * (fbm(500 + Math.cos(a) * R, 500 + Math.sin(a) * R, 1000, 120, oct, 0.6, seed) - 0.5) * 4;

/** xuan (rice) paper: soft cloudy sizing crossed by fine curling fibres (256, tiles) */
const xuanGrain = () =>
	drawField((x, y) => {
		const cloud = fbm(x, y, 256, 8, 3, 0.5, 201);
		const fx = aniso(x + 20 * value(x, y, 256, 4, 203), y, 256, 12, 96, 202);
		const fy = aniso(x, y + 20 * value(x, y, 256, 4, 205), 256, 96, 12, 204);
		const fibre = Math.max(levels(fx, 0.78, 0.95), levels(fy, 0.8, 0.96));
		return clamp01(0.55 + 0.4 * cloud - 0.45 * fibre);
	}, 256);

/** mulberry paper: long coarse fibres in every direction (256, tiles) */
const mulberryGrain = () =>
	drawField((x, y) => {
		// long fibres: noise stretched one way, then bent by a slow warp (all of it tiles)
		const wx = 40 * (value(x, y, 256, 3, 216) - 0.5);
		const wy = 40 * (value(x, y, 256, 3, 217) - 0.5);
		const f = Math.max(
			levels(aniso(x + wx, y + wy, 256, 4, 64, 210), 0.72, 0.9),
			levels(aniso(x - wy, y + wx, 256, 64, 4, 211), 0.74, 0.92),
			levels(aniso(x + y * 0 + wy, y - wx, 256, 6, 48, 212), 0.8, 0.95)
		);
		const base = fbm(x, y, 256, 16, 2, 0.5, 215);
		return clamp01(0.5 + 0.45 * base - 0.5 * f);
	}, 256);

/** a broken brush: three or four clumps of hair across the stroke, with gaps */
const splitTip = () => {
	const r = rng(301);
	const clumps = Array.from({ length: 5 }, (_, i) => [-0.72 + i * 0.36 + (r() - 0.5) * 0.12, 0.09 + r() * 0.08]);
	return tip(96, (u, v) => {
		let m = 0;
		for (const [c, w] of clumps) m = Math.max(m, smooth(w, w * 0.5, Math.abs(v - c)));
		const len = smooth(0.4, 0.25, Math.abs(u) * (1 + 0.3 * value(10, (v + 1) * 40, 96, 20, 302)));
		const hair = 0.6 + 0.4 * value(5, (v + 1) * 48, 96, 48, 303);
		return m * len * hair;
	});
};

/** flying white: a brush running dry, ink only on the outer hairs (streaks along the stroke) */
const feibaiTip = () =>
	tip(96, (u, v) => {
		const body = smooth(0.92, 0.75, Math.abs(v)) * smooth(0.6, 0.35, Math.abs(u));
		const rows = levels(value(8, (v + 1) * 48, 96, 40, 311), 0.45, 0.62);
		const edgeBias = 0.35 + 0.65 * smooth(0.1, 0.8, Math.abs(v));
		return body * rows * edgeBias;
	});

/** a bamboo stalk: a band across the stroke, darker along both sides */
const stalkTip = () =>
	tip(96, (u, v) => {
		const band = smooth(0.88, 0.8, Math.abs(v)) * smooth(0.5, 0.1, Math.abs(u));
		const sides = 0.5 + 0.5 * smooth(0.45, 0.85, Math.abs(v));
		const hair = 0.85 + 0.15 * value(5, (v + 1) * 48, 96, 32, 321);
		return band * sides * hair;
	});

/** a bamboo leaf: thick near the stem, pointed tip */
const bambooLeaf = () =>
	tip(128, (u, v) => {
		const a = -0.6;
		const [c, s] = [Math.cos(a), Math.sin(a)];
		const [x, y] = [u * c - v * s, u * s + v * c];
		const t = (x + 0.9) / 1.8;
		if (t < 0 || t > 1) return 0;
		const w = 0.2 * Math.sin(Math.PI * Math.min(1, t ** 0.6)) * (1 - 0.2 * t);
		const bend = 0.12 * Math.sin(t * Math.PI);
		const body = smooth(w, w * 0.85, Math.abs(y - bend));
		return body * (0.85 + 0.15 * value((u + 1) * 64, (v + 1) * 64, 128, 16, 331));
	});

/** a bamboo stalk segment: a tube with knuckled joints at both ends */
const stalkSegment = () =>
	tip(128, (u, v) => {
		const w = 0.2 + 0.03 * smooth(0.45, 0.62, Math.abs(v));
		const body = smooth(w, w - 0.03, Math.abs(u)) * smooth(0.66, 0.62, Math.abs(v));
		const sides = 0.55 + 0.45 * smooth(0.05, 0.19, Math.abs(u));
		const joint = smooth(0.06, 0.0, Math.abs(Math.abs(v) - 0.7)) * smooth(0.3, 0.2, Math.abs(u));
		return clamp01(body * sides + joint);
	});

/** a blot: an ink pool that soaked into the paper and feathered out */
const blotEdge = ragged(341, 0.2);
const blot = () =>
	tip(128, (u, v) => {
		const a = Math.atan2(v, u);
		const r = Math.hypot(u, v) / (0.62 * blotEdge(a));
		const core = smooth(1.0, 0.92, r);
		const feather = smooth(1.45, 1.0, r) * levels(value((a + Math.PI) * 40, r * 12, 1000, 1000, 342), 0.4, 0.8);
		return clamp01(core * (0.88 + 0.12 * fbm((u + 1) * 64, (v + 1) * 64, 128, 6, 2, 0.5, 343)) + 0.55 * feather) * smooth(0.96, 0.9, Math.hypot(u, v));
	});

/** splashed ink: a main pool thrown sideways with drops and a tail */
const splashPts = (() => {
	const r = rng(351);
	const out: number[][] = [[-0.25, 0.05, 0.36]];
	for (let i = 0; i < 18; i++) {
		const t = r();
		out.push([-0.1 + t * 0.95, 0.05 + (r() - 0.5) * 0.5 * t, 0.12 * (1 - t) + 0.015 + r() * 0.03]);
	}
	return out;
})();
const splashEdge = ragged(352, 0.25);
const splash = () =>
	tip(128, (u, v) => {
		let m = 0;
		splashPts.forEach(([x, y, s], i) => {
			const d = Math.hypot(u - x, v - y) / (i ? s : s * splashEdge(Math.atan2(v - y, u - x)));
			m = Math.max(m, smooth(1.02, 0.9, d));
		});
		return m * smooth(0.96, 0.9, Math.hypot(u, v));
	});

/** a wide misty dot: a flat, horizontal blob laid with the side of the brush */
const miEdge = ragged(361, 0.12);
const miDot = () =>
	tip(96, (u, v) => {
		const r = Math.hypot(u / 0.85, v / 0.42) / miEdge(Math.atan2(v, u));
		return smooth(1, 0.9, r) * (0.75 + 0.25 * smooth(0.3, 1, r));
	});

/** a pepper dot: a small rough round touch */
const pepperEdge = ragged(371, 0.3, 30, 5);
const pepperDot = () =>
	tip(64, (u, v) => {
		const r = Math.hypot(u, v) / (0.7 * pepperEdge(Math.atan2(v, u)));
		return smooth(1, 0.85, r) * (0.8 + 0.2 * white((u + 1) * 32, (v + 1) * 32, 372));
	});

/** a rain dot: a short downward touch, fat at the top */
const rainDot = () =>
	tip(64, (u, v) => {
		const t = (v + 0.85) / 1.7;
		if (t < 0 || t > 1) return 0;
		const w = 0.32 * Math.sqrt(1 - t) * smooth(0, 0.15, t) + 0.02;
		return smooth(w, w * 0.75, Math.abs(u + 0.12 * t));
	});

/** pine needles: a fan of fine strokes from one point */
const pineNeedles = () => {
	const r = rng(381);
	const needles = Array.from({ length: 14 }, (_, i) => ({ a: -Math.PI * 0.95 + (i / 13) * Math.PI * 0.9 + (r() - 0.5) * 0.1, l: 0.65 + r() * 0.25 }));
	return tip(128, (u, v) => {
		const [x, y] = [u, v - 0.45];
		const d = Math.hypot(x, y);
		const a = Math.atan2(y, x);
		let m = 0;
		for (const n of needles) {
			const da = Math.abs(a - n.a);
			if (d > n.l || d < 0.06) continue;
			const w = 0.035 * (1 - d / n.l) + 0.01;
			m = Math.max(m, smooth(w, w * 0.4, da * d));
		}
		return clamp01(m + smooth(0.07, 0.04, d));
	});
};

/** a plum blossom in ink: five pale round petals, darker at their rims, and a dark heart */
const plum = () =>
	tip(128, (u, v) => {
		const r = Math.hypot(u, v);
		let m = 0;
		for (let k = 0; k < 5; k++) {
			const pa = -Math.PI / 2 + (k * 2 * Math.PI) / 5;
			const d = Math.hypot(u - Math.cos(pa) * 0.52, v - Math.sin(pa) * 0.52) / 0.33;
			m = Math.max(m, smooth(1.02, 0.94, d) * (0.3 + 0.55 * smooth(0.55, 0.95, d)));
		}
		const heart = smooth(0.16, 0.12, r);
		const a = Math.atan2(v, u);
		const stamens = smooth(0.025, 0.008, Math.abs(Math.sin(a * 5 + 0.3)) * r) * (r < 0.36 ? 1 : 0);
		return clamp01(Math.max(m, heart, stamens));
	});

/** a pool of ink with a crisp, dark dried edge and a couple of drops */
const poolEdge = ragged(391, 0.18);
const pool = () =>
	tip(128, (u, v) => {
		const r = Math.hypot(u + 0.1, v) / (0.6 * poolEdge(Math.atan2(v, u + 0.1)));
		const body = smooth(1.02, 0.97, r) * (0.45 + 0.55 * smooth(0.7, 1, r));
		const drop = smooth(0.08, 0.06, Math.hypot(u - 0.7, v - 0.45)) + smooth(0.05, 0.035, Math.hypot(u - 0.62, v + 0.6));
		return clamp01(body + drop);
	});

/** a rough dot tip for moss and texture dots */
const roughDot = () =>
	tip(64, (u, v) => {
		const r = Math.hypot(u, v) / (0.8 * pepperEdge(Math.atan2(v, u) + 1));
		return smooth(1, 0.8, r);
	});

// ---- brushes ----

const XUAN = `${P}-xuan`;

function ink(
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
		hardness: 0.85,
		opacity: 1,
		opacityPressure: 0.25,
		sizePressure: 0.8,
		spacing: o.size > 20 ? 3.2 : 4,
		smoothing: 1,
		...o,
		texture: { grain: XUAN, grainScale: 1.2, grainStrength: 0.35, ...(wash ? { wash } : {}), ...tex }
	});
}

const FOLLOW = { follow: true, angle: 0 } as const;
const I = (s: string) => `${P}-${s}`;
/** dots that vary in size, not in strength */
const dotSize = (r: number, lo = -0.8, hi = 0.4) => ({
	radius_logarithmic: [Math.log(r), { random: [[0, lo], [1, hi]] }] as [number, Record<string, [number, number][]>],
	opaque_linearize: [0] as [number]
});

const pics: [string, string, 'tip' | 'grain', number, () => Uint8Array][] = [
	['xuan', 'Xuan rice paper', 'grain', 256, xuanGrain],
	['mulberry', 'Mulberry paper', 'grain', 256, mulberryGrain],
	['split', 'Split brush', 'tip', 96, splitTip],
	['feibai', 'Flying white', 'tip', 96, feibaiTip],
	['stalk', 'Bamboo stalk brush', 'tip', 96, stalkTip],
	['leaf', 'Bamboo leaf', 'tip', 128, bambooLeaf],
	['segment', 'Bamboo segment', 'tip', 128, stalkSegment],
	['blot', 'Soaked ink blot', 'tip', 128, blot],
	['splash', 'Splashed ink', 'tip', 128, splash],
	['mi-dot', 'Wide misty dot', 'tip', 96, miDot],
	['pepper-dot', 'Pepper dot', 'tip', 64, pepperDot],
	['rain-dot', 'Rain dot', 'tip', 64, rainDot],
	['pine', 'Pine needles', 'tip', 128, pineNeedles],
	['plum', 'Plum blossom', 'tip', 128, plum],
	['pool', 'Dried ink pool', 'tip', 128, pool],
	['rough-dot', 'Rough ink dot', 'tip', 64, roughDot]
];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Ink Wash',
		description:
			'Sumi-e and ink painting: loaded and dry ink, bamboo and orchid strokes, flying white, texture strokes, dots and splashes, and graded washes that bleed into rice paper.',
		textures: pics.map(([id, name, kind, size, draw]) => ({ id: I(id), name: `Ink wash ${name.toLowerCase()}`, kind, size, draw })),
		brushes: [
			// ---- brushes and strokes ----
			ink('sumi-round', 'Loaded sumi brush', 'A mixed-hair sumi brush full of ink: from a fine point to a broad, juicy stroke that sinks into the paper.',
				{ edge: 0.15, bleed: 0.2, granulation: 0.05 },
				{ size: 10, sizePressure: 0.95 }),
			ink('wolf-hair', 'Wolf-hair ink brush', 'A springy wolf-hair brush: crisp, lively lines that snap back to a point.',
				{ edge: 0.2, bleed: 0.05, granulation: 0 },
				{ size: 5, hardness: 0.95, sizePressure: 0.9, smoothing: 1.5 }),
			ink('goat-hair', 'Goat-hair ink brush', 'A soft, thirsty goat-hair brush: fat, soft-edged strokes that spread into the paper.',
				{ edge: 0.1, bleed: 0.5, granulation: 0.05 },
				{ size: 12, hardness: 0.5, opacity: 0.9, sizePressure: 0.7 }),
			ink('bamboo-stalk', 'Bamboo stalk stroke', 'Pull the brush flat up the page: a stalk segment, darker down both sides; lift for each joint.',
				{ edge: 0.25, bleed: 0.1, granulation: 0.1 },
				{ size: 14, ...FOLLOW, sizePressure: 0.15, opacityPressure: 0.3 },
				{ tip: I('stalk') }),
			ink('bamboo-leaf', 'Bamboo leaf stroke', 'Press and flick: each stroke starts fat and tapers to a sharp tip, like a bamboo leaf.',
				null,
				{ size: 9, sizePressure: 0.4, hardness: 0.75,
					set: { radius_logarithmic: [Math.log(9), { stroke: [[0, -0.6], [0.15, 0.25], [1, -2.2]], pressure: [[0, -0.6], [1, 0.1]] }], stroke_duration_logarithmic: [3.2] } },
				{ grainStrength: 0.6 }),
			ink('orchid-leaf', 'Orchid leaf line', 'A long, smoothed line that swells and thins as you press: the sweeping leaves of an orchid.',
				{ edge: 0.1, bleed: 0.05, granulation: 0 },
				{ size: 6, sizePressure: 1, hardness: 0.95, smoothing: 2.6 }, { grainStrength: 0.6 }),
			ink('bone-stroke', 'Bone stroke', 'A firm, structural stroke with no bleed at all: blunt ends and solid black for branches and rocks.',
				null,
				{ size: 8, sizePressure: 0.3, hardness: 0.98, opacityPressure: 0, ratio: 1.8, follow: true, angle: 90 }, { grainStrength: 0.75 }),
			ink('iron-wire', 'Iron-wire line', 'An even, unbroken line of one weight, its edge softened by the rice paper’s fibres: the classic line for figures and drapery.',
				{ edge: 0, bleed: 0.3, granulation: 0 },
				{ size: 1.5, sizePressure: 0, opacityPressure: 0, hardness: 0.75, smoothing: 2.8 }, { grainStrength: 0.8 }),
			ink('trembling', 'Trembling ink line', 'A deliberately shaky line, as in old trees, gnarled roots and weathered rocks.',
				{ edge: 0.15, bleed: 0.05, granulation: 0.1 },
				{ size: 3.5, sizePressure: 0.6, hardness: 0.9, smoothing: 0, set: { tracking_noise: [0.22] } }),

			// ---- dry ink ----
			ink('flying-white', 'Flying white', 'A fast stroke with a drying brush: streaks of paper flash through the ink.',
				null,
				{ size: 14, ...FOLLOW, sizePressure: 0.3, opacityPressure: 0.2 },
				{ tip: I('feibai'), grain: 'pic-oga-paper-4', grainScale: 1, grainStrength: 0.5 }),
			ink('dry-scrub', 'Dry ink scrub', 'The side of a nearly dry brush scrubbed over the paper: rough, smoky texture for rocks and bark.',
				null,
				{ size: 13, spacing: 1.5, spin: true, scatter: 0.3, opacity: 1, opacityPressure: 0.4, sizePressure: 0.3 },
				{ tip: 'pic-kr-tip-chalk', grain: 'pic-oga-paper-4', grainScale: 1, grainStrength: 0.65 }),
			ink('running-dry', 'Running-dry ink', 'One loaded stroke that runs out of ink as it goes: solid at the start, broken and grey at the end.',
				null,
				{ size: 10, ...FOLLOW, opacityPressure: 0.1, sizePressure: 0.5,
					set: { opaque: [1, { stroke: [[0, 0], [0.4, -0.1], [1, -0.65]] }], stroke_duration_logarithmic: [5.6] } },
				{ tip: 'pic-kr-tip-bristles', grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.6 }),
			ink('axe-cut', 'Axe-cut texture stroke', 'Short, angular chops with the side of the brush: the hard faces of rocks and cliffs.',
				null,
				{ size: 12, ratio: 2.5, angle: 25, hardness: 0.8, sizePressure: 0.5, opacityPressure: 0.4 },
				{ tip: 'pic-kr-tip-chisel', grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.55 }),
			ink('hemp-fibre', 'Hemp-fibre texture strokes', 'Long, loose, roughly parallel lines in one pull: the soft ridges of earthen hills.',
				{ edge: 0.1, bleed: 0.05, granulation: 0.2 },
				{ size: 1.6, sizePressure: 0.4, hardness: 0.8, opacity: 0.85 },
				{ strands: { count: 6, spread: 6, wobble: 0.6, taper: 0.7 } }),

			// ---- wet ink and bleeds ----
			ink('wet-bleed', 'Wet ink bleed', 'Very wet ink on unsized rice paper: it spreads out in soft, furry halos.',
				{ edge: 0.1, bleed: 0.9, granulation: 0.1 },
				{ size: 10, hardness: 0.6, opacity: 0.9 }),
			ink('fringe-line', 'Feathered ink line', 'A line that wicks into the paper fibres: a dark core with a fringed, hairy edge.',
				{ edge: 0.05, bleed: 0.6, granulation: 0.2 },
				{ size: 6, hardness: 0.75, sizePressure: 0.2 },
				{ grain: I('mulberry'), grainScale: 1, grainStrength: 0.65 }),
			ink('broken-brush', 'Broken ink brush', 'A brush whose hairs have parted: several separate strands in one stroke.',
				{ edge: 0.1, bleed: 0.05, granulation: 0.1 },
				{ size: 2.6, sizePressure: 0.5, hardness: 0.9 },
				{ strands: { count: 4, spread: 6, wobble: 0.25, taper: 0.4 } }),
			ink('split-hair', 'Split-hair ink brush', 'A worn brush split into clumps: a ragged, ribbed stroke that turns with the line.',
				null,
				{ size: 13, ...FOLLOW, sizePressure: 0.3, opacityPressure: 0.2 },
				{ tip: I('split'), grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.35 }),
			ink('charged', 'Charged ink stroke', 'Ink and water loaded together: one stroke shifts between black and grey as it goes.',
				{ edge: 0.25, bleed: 0.4, granulation: 0.1 },
				{ size: 11, hardness: 0.7, spacing: 3,
					// the grey drifts slowly along the stroke (not dab by dab, which stacks into rings)
					set: { change_color_v: [0, { stroke: [[0, 0], [0.2, 0.35], [0.45, 0.05], [0.7, 0.4], [1, 0.1]] }], stroke_duration_logarithmic: [Math.log(14)], stroke_holdtime: [10], stroke_threshold: [0] } }),
			ink('silk', 'Ink on silk', 'Ink on sized silk: smooth and sharp, with a faint darker edge where it dries.',
				{ edge: 0.45, bleed: 0, granulation: 0 },
				{ size: 8, hardness: 0.92, opacity: 0.85, sizePressure: 0.8 }, { grain: null }),
			ink('mulberry', 'Mulberry-paper ink', 'Ink soaking into rough mulberry paper: the long fibres show as pale threads.',
				{ edge: 0.2, bleed: 0.35, granulation: 0.2 },
				{ size: 12, hardness: 0.7, sizePressure: 0.5 },
				{ grain: I('mulberry'), grainScale: 1.3, grainStrength: 0.75 }),

			// ---- washes ----
			ink('graded-wash', 'Graded ink wash', 'A wash that starts black and fades to water as the brush empties: mountains into mist.',
				{ edge: 0.15, bleed: 0.3, granulation: 0.1 },
				{ size: 18, hardness: 0.5, opacityPressure: 0.1, sizePressure: 0.2,
					set: { opaque: [1, { stroke: [[0, 0], [1, -0.85]] }], stroke_duration_logarithmic: [5.2] } }),
			ink('light-wash', 'Light ink wash', 'Pale grey ink diluted with plenty of water: distant hills and soft shadows.',
				{ edge: 0.35, bleed: 0.3, granulation: 0.05 },
				{ size: 20, hardness: 0.45, opacity: 0.32, sizePressure: 0.2, opacityPressure: 0.2 }),
			ink('mid-wash', 'Middle ink wash', 'A middle grey wash that dries with a soft darker tide-line.',
				{ edge: 0.65, bleed: 0.15, granulation: 0.1 },
				{ size: 16, hardness: 0.6, opacity: 0.6, sizePressure: 0.3 }),
			ink('mist', 'Ink mist wash', 'A very soft, pale wash with no edges at all: fog, mist and atmosphere.',
				{ edge: 0, bleed: 0.6, granulation: 0 },
				{ size: 26, hardness: 0.2, opacity: 0.22, sizePressure: 0, opacityPressure: 0.3, spacing: 2.8 }),
			ink('xuan-wash', 'Rice-paper ink wash', 'A middle wash on raw rice paper: blotchy sizing and fibres show all through it.',
				{ edge: 0.3, bleed: 0.45, granulation: 0.3 },
				{ size: 16, hardness: 0.6, opacity: 0.7, sizePressure: 0.3 },
				{ grainScale: 1.6, grainStrength: 0.8 }),

			// ---- splashes, spatter and dots ----
			ink('splash', 'Splashed ink', 'Ink thrown at the paper: big pools and drops tossed along the stroke.',
				{ edge: 0.2, bleed: 0.2, granulation: 0 },
				{ size: 14, spacing: 0.9, spin: true, sizeRandom: 0.75, scatter: 2, opacityPressure: 0, sizePressure: 0 },
				{ tip: I('splash') }),
			ink('spatter', 'Ink spatter flick', 'Ink flicked off a loaded brush: sharp drops and dots scattered round the stroke.',
				null,
				{ size: 3, spacing: 0.4, scatter: 4, hardness: 1, opacityPressure: 0, sizePressure: 0, set: dotSize(3, -1.2, 0.8) }),
			ink('moss-dots', 'Moss dots', 'Clusters of small rough dots for moss on rocks, and texture on distant trees.',
				{ edge: 0.1, bleed: 0.15, granulation: 0 },
				{ size: 3, spacing: 0.5, scatter: 2.5, spin: true, opacityPressure: 0.2, sizePressure: 0.3, set: dotSize(3) },
				{ tip: I('rough-dot') }),
			ink('rain-dots', 'Rain dots', 'Short, downward-pointing touches in a row: foliage on far trees and grasses.',
				{ edge: 0.1, bleed: 0.1, granulation: 0 },
				{ size: 7, spacing: 0.5, scatter: 0.8, opacityPressure: 0.1, sizePressure: 0.3, set: dotSize(7, -0.4, 0.2) },
				{ tip: I('rain-dot') }),
			ink('mi-dots', 'Wide misty dots', 'Wide, flat, overlapping dots laid sideways: misty hills and wet summer trees.',
				{ edge: 0.2, bleed: 0.3, granulation: 0.05 },
				{ size: 9, spacing: 0.7, scatter: 0.4, opacity: 0.85, opacityPressure: 0.3, sizePressure: 0.3, set: dotSize(9, -0.3, 0.2) },
				{ tip: I('mi-dot') }),
			ink('pepper-dots', 'Pepper dots', 'Tiny rough dots, sprinkled: pine foliage, lichen and texture in the distance.',
				null,
				{ size: 2.5, spacing: 0.7, scatter: 1.6, spin: true, opacityPressure: 0.1, sizePressure: 0.2, set: dotSize(2.5, -0.5, 0.4) },
				{ tip: I('pepper-dot') }),

			// ---- stamps ----
			stamp(P, 'blot-stamp', 'Ink blot stamp', I('blot'), 26),
			stamp(P, 'pool-stamp', 'Ink pool stamp', I('pool'), 24),
			stamp(P, 'splash-stamp', 'Splashed ink stamp', I('splash'), 28),
			stamp(P, 'leaf-stamp', 'Bamboo leaf ink stamp', I('leaf'), 26),
			stamp(P, 'segment-stamp', 'Bamboo segment stamp', I('segment'), 26),
			stamp(P, 'pine-stamp', 'Pine needle ink stamp', I('pine'), 24),
			stamp(P, 'plum-stamp', 'Plum blossom ink stamp', I('plum'), 20),
			stamp(P, 'mi-dot-stamp', 'Wide misty dot stamp', I('mi-dot'), 16)
		]
	}
];
