/**
 * Watercolour Pro: the watercolourist's whole brush roll (rounds, flats, mops, riggers,
 * fans, liners), the ways of using them (wet-on-wet, dry brush, glazing, lifting) and
 * pigments that granulate, each on the paper that suits it. Every stroke settles as
 * watercolour when the pen lifts (`texture.wash`).
 */
import { brush, type BrushDef, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, rng, smooth } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'watercolour-pro';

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

/** a tip from a field over −1…1 (v down) */
const tip = (size: number, f: (u: number, v: number) => number) =>
	drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size);

/** a wobbly edge: radius multiplier around the circle, seeded */
function wobble(seed: number, amt: number, lobes = [3, 5, 9, 14]) {
	const r = rng(seed);
	const ph = lobes.map(() => r() * Math.PI * 2);
	const am = lobes.map((_, i) => amt / (i + 1.3));
	return (a: number) => 1 + lobes.reduce((s, k, i) => s + am[i] * Math.sin(k * a + ph[i]), 0);
}

const roundEdge = wobble(11, 0.09);
/** a loaded round: soft, slightly ragged, a little paler in the middle */
const roundTip = () =>
	tip(96, (u, v) => {
		const r = Math.hypot(u, v) / (0.86 * roundEdge(Math.atan2(v, u)));
		const body = smooth(1, 0.78, r);
		const n = fbm((u + 1) * 48, (v + 1) * 48, 96, 6, 3, 0.5, 3);
		return body * (0.78 + 0.22 * smooth(0.2, 0.95, r)) * (0.82 + 0.25 * n);
	});

/** a flat: a wide band across the stroke (top to bottom), bristle streaks along it */
const flatTip = () =>
	tip(96, (u, v) => {
		const hw = 0.34;
		const edge = 0.9 + 0.05 * Math.sin(v * 23);
		const body = smooth(hw, hw - 0.22, Math.abs(u)) * smooth(edge, edge - 0.08, Math.abs(v));
		const streak = 0.84 + 0.16 * value(48, (v + 1) * 48, 96, 32, 5);
		return body * streak;
	});

/** a fan: thin bristle tufts spread round an arc */
const fanTip = () => {
	const r = rng(21);
	const tufts = Array.from({ length: 13 }, (_, i) => ({
		a: -Math.PI / 2 + (i / 12 - 0.5) * 2.2 + (r() - 0.5) * 0.08,
		w: 0.04 + r() * 0.03,
		k: 0.6 + r() * 0.4
	}));
	return tip(112, (u, v) => {
		const [x, y] = [u, v - 0.75];
		const d = Math.hypot(x, y);
		if (d < 0.55 || d > 1.55) return 0;
		const a = Math.atan2(y, x);
		let m = 0;
		for (const t of tufts) {
			const off = Math.abs(a - t.a) * d;
			m = Math.max(m, t.k * smooth(t.w, t.w * 0.4, off));
		}
		const len = smooth(1.55, 1.25, d) * smooth(0.55, 0.75, d);
		return clamp01(m * len * (Math.hypot(u, v) < 0.95 ? 1 : 0));
	});
};

/** a mop: a cloud of soft lobes */
const mopTip = () => {
	const r = rng(33);
	const lobes = Array.from({ length: 9 }, () => {
		const a = r() * Math.PI * 2;
		const d = 0.15 + r() * 0.45;
		return [Math.cos(a) * d, Math.sin(a) * d, 0.22 + r() * 0.18, 0.35 + r() * 0.35];
	});
	return tip(112, (u, v) => {
		let m = 0;
		for (const [x, y, s, k] of lobes) m += k * smooth(s, 0, Math.hypot(u - x, v - y));
		return clamp01(m * 0.8) * smooth(0.95, 0.8, Math.hypot(u, v));
	});
};

/** a dry brush: broken streaks along the stroke */
const dryTip = () =>
	tip(96, (u, v) => {
		const body = smooth(0.9, 0.7, Math.abs(v)) * smooth(0.85, 0.5, Math.abs(u));
		const rowN = value(10, (v + 1) * 48, 96, 24, 41);
		const gap = value((u + 1) * 48, (v + 1) * 48, 96, 3, 43);
		return body * levels(rowN, 0.4, 0.7) * (0.55 + 0.45 * levels(gap, 0.3, 0.6));
	});

/** a rigger's long hairs: a thin oval with a few loose hairs */
const riggerTip = () =>
	tip(64, (u, v) => {
		const core = smooth(1, 0.6, Math.hypot(u / 0.9, v / 0.28));
		const hair = smooth(0.05, 0.0, Math.abs(v - 0.22 * Math.sin(u * 3))) * smooth(0.9, 0.5, Math.abs(u));
		return clamp01(core + 0.6 * hair);
	});

/** granulating pigment: clumps of sediment in the paper's pits (256, tiles) */
const sedimentGrain = () =>
	drawField((x, y) => {
		const w = worley(x, y, 256, 40, 7);
		const f = fbm(x, y, 256, 8, 3, 0.5, 9);
		return 0.35 + 0.65 * levels(w + 0.25 * f, 0.15, 0.7);
	}, 256);

/** flocculating pigment: soft drifting clusters (256, tiles) */
const flocGrain = () =>
	drawField((x, y) => {
		const f = fbm(x, y, 256, 16, 4, 0.55, 15);
		const s = white(x, y, 17);
		return 0.25 + 0.75 * levels(f + 0.15 * s, 0.38, 0.62);
	}, 256);

/** cold-pressed paper: rounded bumps of tooth (256, tiles) */
const coldPressGrain = () =>
	drawField((x, y) => {
		const w = worley(x, y, 256, 22, 51);
		const f = fbm(x, y, 256, 32, 2, 0.5, 52);
		return 0.3 + 0.7 * levels(1 - w * 0.9 + 0.2 * f, 0.25, 0.95);
	}, 256);

/** sized paper fibres: long faint threads (256, tiles) */
const fibreGrain = () => {
	// short curved fibres scattered every which way (wrapped, so the tile repeats)
	const S = 256;
	const fib = new Float32Array(S * S);
	const r = rng(61);
	for (let k = 0; k < 260; k++) {
		const [x0, y0] = [r() * S, r() * S];
		const len = 14 + r() * 46;
		let a = r() * Math.PI * 2;
		const bend = (r() - 0.5) * 0.08;
		const w = 0.5 + r() * 0.7;
		const dep = 0.4 + r() * 0.6;
		let [x, y] = [x0, y0];
		for (let t = 0; t < len; t += 0.5) {
			a += bend;
			x += Math.cos(a) * 0.5;
			y += Math.sin(a) * 0.5;
			for (let j = -2; j <= 2; j++)
				for (let i = -2; i <= 2; i++) {
					const [px, py] = [Math.floor(x) + i, Math.floor(y) + j];
					const d = Math.hypot(px + 0.5 - x, py + 0.5 - y);
					const c = dep * clamp01(w + 0.5 - d);
					const at = (((py % S) + S) % S) * S + (((px % S) + S) % S);
					if (c > fib[at]) fib[at] = c;
				}
		}
	}
	return drawField((x, y) => 0.88 + 0.12 * fbm(x, y, S, 8, 3, 0.5, 63) - 0.5 * fib[y * S + x], S);
};

// ---- brushes ----

const PAPER = 'pic-acg-paper-5';

/** a watercolour brush: soft round dabs on watercolour paper that settle when the pen lifts */
function wc(
	slug: string,
	name: string,
	description: string,
	wash: Wash,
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
		opacityPressure: 0.55,
		sizePressure: 0.35,
		spacing: o.size > 20 ? 3.2 : 4,
		smoothing: 1,
		...o,
		texture: { grain: PAPER, grainScale: 1.5, grainStrength: 0.3, wash, ...tex }
	});
}

const FOLLOW = { follow: true, angle: 0 } as const;

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Watercolour Pro',
		description:
			'Every watercolour brush in the jar: rounds, flats, mops, riggers and fans, wet-on-wet, dry brush, glazes, granulating pigments and lifting, on real papers.',
		textures: [
			{ id: `${P}-round`, name: 'Watercolour Pro Loaded round', kind: 'tip', size: 96, draw: roundTip },
			{ id: `${P}-flat`, name: 'Watercolour Pro Flat', kind: 'tip', size: 96, draw: flatTip },
			{ id: `${P}-fan`, name: 'Watercolour Pro Fan bristles', kind: 'tip', size: 112, draw: fanTip },
			{ id: `${P}-mop`, name: 'Watercolour Pro Mop head', kind: 'tip', size: 112, draw: mopTip },
			{ id: `${P}-dry`, name: 'Watercolour Pro Dry streaks', kind: 'tip', size: 96, draw: dryTip },
			{ id: `${P}-rigger`, name: 'Watercolour Pro Rigger hairs', kind: 'tip', size: 64, draw: riggerTip },
			{ id: `${P}-sediment`, name: 'Watercolour Pro Pigment sediment', kind: 'grain', size: 256, draw: sedimentGrain },
			{ id: `${P}-floc`, name: 'Watercolour Pro Flocculation', kind: 'grain', size: 256, draw: flocGrain },
			{ id: `${P}-cold-press`, name: 'Watercolour Pro Cold-pressed tooth', kind: 'grain', size: 256, draw: coldPressGrain },
			{ id: `${P}-fibre`, name: 'Watercolour Pro Sized fibres', kind: 'grain', size: 256, draw: fibreGrain }
		],
		brushes: [
			// ---- rounds ----
			wc('sable-round', 'Sable round watercolour', 'A springy sable round that comes to a point: thin to fat with pressure, a soft rim when dry.',
				{ edge: 0.5, bleed: 0.15, granulation: 0.2 },
				{ size: 10, sizePressure: 0.8 }, { tip: `${P}-round` }),
			wc('big-round', 'Big round wash brush', 'A fat round holding plenty of water: loose washes with a gently bleeding edge.',
				{ edge: 0.45, bleed: 0.4, granulation: 0.15 },
				{ size: 22, opacity: 0.7, hardness: 0.45 }),
			wc('quill', 'Squirrel quill', 'A soft squirrel-hair quill: huge range from hairline to a broad, wet, bleeding stroke.',
				{ edge: 0.3, bleed: 0.55, granulation: 0.1 },
				{ size: 16, sizePressure: 1, opacity: 0.75, hardness: 0.4 }),
			wc('synthetic-round', 'Synthetic round watercolour', 'A crisp synthetic round: sharper, more even strokes that dry with a hard rim.',
				{ edge: 0.75, bleed: 0, granulation: 0.1 },
				{ size: 9, hardness: 0.85, sizePressure: 0.6, opacity: 0.8 }),
			wc('round-dabs', 'Round tip dabs', 'Press-and-lift dabs of a loaded round: leaves, petals and dappled foliage.',
				{ edge: 0.6, bleed: 0.2, granulation: 0.2 },
				{ size: 9, spacing: 0.9, sizeRandom: 0.4, scatter: 0.6, spin: true, opacityPressure: 0.2 },
				{ tip: `${P}-round` }),
			wc('travel-round', 'Travel brush round', 'A small, short round for sketchbooks: quick, firm marks with little bleed.',
				{ edge: 0.55, bleed: 0.05, granulation: 0.15 },
				{ size: 6, hardness: 0.7, sizePressure: 0.5, opacity: 0.9 }, { grain: 'pic-acg-paper-1', grainStrength: 0.2 }),

			// ---- flats ----
			wc('one-stroke-flat', 'One-stroke watercolour flat', 'A wide flat that turns with the stroke: even bands, crisp sides and a darker rim.',
				{ edge: 0.5, bleed: 0.08, granulation: 0.15 },
				{ size: 14, ...FOLLOW, sizePressure: 0.15, hardness: 0.8, spacing: 8 }, { tip: `${P}-flat` }),
			wc('angled-flat', 'Angled watercolour flat', 'A flat held at a fixed slant: thick or thin depending on the direction you pull.',
				{ edge: 0.45, bleed: 0.1, granulation: 0.2 },
				{ size: 13, ratio: 3.5, angle: 35, hardness: 0.75, sizePressure: 0.2 }),
			wc('hake', 'Hake wash brush', 'A broad goat-hair hake: pale, airy sweeps for laying in a whole sky.',
				{ edge: 0.25, bleed: 0.3, granulation: 0.1 },
				{ size: 26, ratio: 4, angle: 80, opacity: 0.45, hardness: 0.35, sizePressure: 0.1, spacing: 3 }),
			wc('flat-drag', 'Dragged flat watercolour', 'A half-dry flat pulled fast: streaky bands that break over the paper texture.',
				{ edge: 0.3, bleed: 0, granulation: 0.3 },
				{ size: 13, ...FOLLOW, sizePressure: 0.1, opacity: 0.95 },
				{ tip: `${P}-dry`, grain: 'pic-oga-paper-4', grainScale: 1, grainStrength: 0.6 }),
			wc('oval-wash', 'Oval wash brush', 'A flat oval wash brush: soft-cornered bands that blend into each other.',
				{ edge: 0.35, bleed: 0.25, granulation: 0.1 },
				{ size: 18, ratio: 2.2, follow: true, angle: 90, opacity: 0.7, hardness: 0.4 }),
			wc('chisel-edge', 'Flat chisel edge', 'The thin edge of a flat: sharp straight lines for windows, masts and fences.',
				{ edge: 0.7, bleed: 0, granulation: 0.1 },
				{ size: 8, ratio: 6, angle: 90, hardness: 0.9, sizePressure: 0.3, smoothing: 2 }),

			// ---- mops ----
			wc('mop', 'Watercolour mop', 'A big soft mop: wet, pale washes whose edges feather out into the paper.',
				{ edge: 0.2, bleed: 0.65, granulation: 0.15 },
				{ size: 26, opacity: 0.55, hardness: 0.3, sizePressure: 0.2, spacing: 3 }),
			wc('mop-cloud', 'Cloudy mop', 'A mop dabbed rather than stroked: cloudy, uneven lobes of colour for skies and bushes.',
				{ edge: 0.45, bleed: 0.35, granulation: 0.2 },
				{ size: 18, spacing: 1.2, scatter: 0.4, spin: true, sizeRandom: 0.3, opacity: 0.7 },
				{ tip: `${P}-mop`, grain: 'pic-oga-paper-3', grainScale: 1.2, grainStrength: 0.35 }),

			// ---- riggers and liners ----
			wc('rigger', 'Rigger watercolour', 'Long, thin hairs for branches, rigging and grasses: an even line that keeps going.',
				{ edge: 0.4, bleed: 0.05, granulation: 0.1 },
				{ size: 2.5, sizePressure: 0.5, hardness: 0.8, smoothing: 1.5, opacity: 0.95, opacityPressure: 0.2 }),
			wc('twig-rigger', 'Twig rigger', 'A rigger that wanders and catches the paper: knotty, broken twigs and dry weeds.',
				{ edge: 0.3, bleed: 0, granulation: 0.4 },
				{ size: 3, sizePressure: 0.7, hardness: 0.85, smoothing: 0, opacityPressure: 0.3,
					set: { tracking_noise: [0.25] } },
				{ tip: `${P}-rigger`, grain: 'pic-oga-paper-4', grainScale: 1, grainStrength: 0.55 }),
			wc('sword-liner', 'Sword liner watercolour', 'A slanted sword brush: ribbons that swell and thin as the stroke turns.',
				{ edge: 0.45, bleed: 0.1, granulation: 0.1 },
				{ size: 7, ratio: 3, follow: true, angle: 60, sizePressure: 0.9, hardness: 0.75 }),
			wc('fine-liner', 'Watercolour line', 'A tiny pointed brush for fine watercolour lines, drying with a dark edge.',
				{ edge: 0.85, bleed: 0, granulation: 0 },
				{ size: 1.8, sizePressure: 0.6, hardness: 0.85, opacity: 0.9, smoothing: 2 }, { grain: 'pic-acg-paper-1', grainStrength: 0.15 }),

			// ---- fans ----
			wc('fan', 'Watercolour fan', 'A fan brush tapped or swept: grass, fir needles and hairy foliage in one go.',
				{ edge: 0.35, bleed: 0.05, granulation: 0.2 },
				{ size: 14, ...FOLLOW, followFull: true, spacing: 1.5, sizePressure: 0.2, opacity: 0.85, opacityPressure: 0.3 },
				{ tip: `${P}-fan` }),
			wc('fan-grass', 'Fan grass flick', 'A splayed fan flicked upwards: a tuft of loose, tapering grass blades.',
				{ edge: 0.3, bleed: 0, granulation: 0.15 },
				{ size: 2, sizePressure: 0.4, hardness: 0.8, opacity: 0.9 },
				{ strands: { count: 8, spread: 7, wobble: 0.5, taper: 0.85 } }),

			// ---- wet-on-wet ----
			wc('wet-on-wet', 'Wet-on-wet watercolour', 'Paint touched into a wet sheet: it spreads softly with no hard edge at all.',
				{ edge: 0.08, bleed: 0.9, granulation: 0.15 },
				{ size: 18, opacity: 0.6, hardness: 0.3, spacing: 3 }),
			wc('damp-paper', 'Damp paper wash', 'Paint on paper that is only damp: soft, fuzzy edges that stay put.',
				{ edge: 0.35, bleed: 0.45, granulation: 0.2 },
				{ size: 14, opacity: 0.75, hardness: 0.45 }, { grain: 'pic-oga-paper-1', grainScale: 1.3 }),
			wc('charged', 'Charged colour wash', 'Two neighbouring colours dropped in wet: the hue drifts as you paint.',
				{ edge: 0.3, bleed: 0.55, granulation: 0.2 },
				{ size: 14, opacity: 0.8, hardness: 0.5, jitter: { hue: 0.6, sat: 0.3, light: 0.7 }, spacing: 2, scatter: 0.35, sizeRandom: 0.3 }),

			// ---- dry brush ----
			wc('dry-rough', 'Dry brush on rough', 'An almost dry brush skating over rough paper: sparkling broken colour for water and bark.',
				{ edge: 0.2, bleed: 0, granulation: 0.3 },
				{ size: 12, opacity: 1, opacityPressure: 0.3, sizePressure: 0.2 },
				{ tip: 'pic-kr-tip-bristles', grain: 'pic-oga-paper-4', grainScale: 0.9, grainStrength: 0.85 }),
			wc('splayed-dry', 'Splayed dry brush', 'Bristles pressed flat and dry: a dozen separate scratchy lines for hair and wood grain.',
				{ edge: 0.25, bleed: 0, granulation: 0.25 },
				{ size: 13, ...FOLLOW, sizePressure: 0.2, opacity: 0.95 },
				{ tip: 'pic-kr-tip-rake', grain: 'pic-oga-paper-2', grainScale: 1, grainStrength: 0.4 }),
			wc('dry-scrub', 'Dry scrub watercolour', 'A worn brush scrubbed in circles: rough, patchy texture for stone and foliage.',
				{ edge: 0.3, bleed: 0, granulation: 0.4 },
				{ size: 11, spacing: 1.6, scatter: 0.35, spin: true, opacity: 0.8 },
				{ tip: 'pic-kr-tip-chalk', grain: 'pic-acg-paper-4', grainScale: 1.2, grainStrength: 0.6 }),

			// ---- glazes ----
			wc('glaze', 'Transparent glaze', 'A thin clear veil to lay over dry paint: colour deepens layer by layer.',
				{ edge: 0.2, bleed: 0, granulation: 0.05 },
				{ size: 20, opacity: 0.45, opacityPressure: 0.2, hardness: 0.4, sizePressure: 0.15 }),
			wc('flat-glaze', 'Even flat glaze', 'A flat glaze with no rim and no bleed: smooth, level tint over a shape.',
				{ edge: 0.03, bleed: 0, granulation: 0 },
				{ size: 16, opacity: 0.42, ratio: 2, angle: 70, hardness: 0.6, sizePressure: 0 }, { grain: 'pic-acg-paper-1', grainStrength: 0.15 }),
			wc('graded', 'Graded watercolour wash', 'Starts strong and fades as the brush runs out: one stroke from dark to pale.',
				{ edge: 0.25, bleed: 0.2, granulation: 0.15 },
				{ size: 18, opacity: 0.85, hardness: 0.45, opacityPressure: 0.1,
					set: { opaque: [0.9, { stroke: [[0, 0], [0.15, -0.05], [1, -0.8]] }], stroke_duration_logarithmic: [Math.log(8)], stroke_holdtime: [10], stroke_threshold: [0] } }),
			wc('rim-glaze', 'Rimmed glaze', 'A pale glaze that pools at its border: a clear, darker outline as it dries.',
				{ edge: 0.9, bleed: 0, granulation: 0.05 },
				{ size: 16, opacity: 1, hardness: 0.8, sizePressure: 0, opacityPressure: 0 }),

			// ---- granulating pigments ----
			wc('ultramarine', 'Ultramarine granulation', 'A heavily granulating blue: the pigment sinks into the paper in fine speckles.',
				{ edge: 0.3, bleed: 0.2, granulation: 1 },
				{ size: 18, opacity: 0.75, hardness: 0.45 },
				{ grain: `${P}-sediment`, grainScale: 1, grainStrength: 0.55 }),
			wc('earth-sediment', 'Earth sediment wash', 'Coarse earth pigment like burnt umber: gritty clumps settle all through the wash.',
				{ edge: 0.6, bleed: 0.05, granulation: 1 },
				{ size: 14, opacity: 0.9, hardness: 0.6, sizePressure: 0.7 },
				{ grain: `${P}-sediment`, grainScale: 2.6, grainStrength: 0.85 }),
			wc('flocculating', 'Flocculating pigment', 'Pigment that drifts into soft clusters as it dries, like cobalt violet or genuine ultramarine.',
				{ edge: 0.25, bleed: 0.3, granulation: 0.6 },
				{ size: 18, opacity: 0.7, hardness: 0.4 },
				{ grain: `${P}-floc`, grainScale: 1.4, grainStrength: 0.65 }),
			wc('toothy-granulation', 'Granulation on toothy paper', 'Granulating paint on a toothy sheet: speckles gather in every pit of the paper.',
				{ edge: 0.4, bleed: 0.15, granulation: 0.9 },
				{ size: 15, opacity: 0.8 },
				{ grain: 'pic-oga-paper-2', grainScale: 1.1, grainStrength: 0.6 }),

			// ---- lifting ----
			wc('lift', 'Watercolour lifting brush', 'A damp, clean brush that lifts paint back out: soft highlights, clouds and light rays.',
				{ edge: 0, bleed: 0, granulation: 0 },
				{ size: 16, eraser: true, opacity: 0.9, hardness: 0.35, opacityPressure: 0.3 },
				{ wash: null, grainStrength: 0.25 }),
			wc('cats-tongue', "Cat's tongue watercolour", 'A pointed oval brush that turns with the stroke: petals and leaves in a single press.',
				{ edge: 0.55, bleed: 0.12, granulation: 0.15 },
				{ size: 11, ratio: 2.4, follow: true, angle: 90, sizePressure: 1, hardness: 0.7, opacityPressure: 0.3 }),
			wc('thirsty', 'Damp blending watercolour', 'A barely loaded brush: pulls and softens the colour already there, adding only a pale tint.',
				{ edge: 0, bleed: 0, granulation: 0 },
				{ size: 10, smudge: 0.55, opacity: 0.8, hardness: 0.4, spacing: 2, set: { smudge_length: [0.7] } },
				{ wash: null }),

			// ---- papers ----
			wc('cold-press', 'Cold-pressed wash', 'An everyday wash on cold-pressed paper: rounded tooth shows through the colour.',
				{ edge: 0.5, bleed: 0.2, granulation: 0.3 },
				{ size: 16, opacity: 0.8 }, { grain: `${P}-cold-press`, grainScale: 1, grainStrength: 0.45 }),
			wc('hot-press', 'Hot-pressed wash', 'Smooth hot-pressed paper: no tooth, crisp edges and sharp tide-lines.',
				{ edge: 0.8, bleed: 0.05, granulation: 0 },
				{ size: 15, opacity: 0.8, hardness: 0.6 }, { grain: 'pic-acg-paper-1', grainScale: 1, grainStrength: 0.08 }),
			wc('rough-paper', 'Rough-paper wash', 'Heavy rough paper: the colour skips the peaks and leaves bright flecks.',
				{ edge: 0.2, bleed: 0, granulation: 0.5 },
				{ size: 14, opacity: 1, opacityPressure: 0.3, hardness: 0.8, sizePressure: 0.6 }, { grain: 'pic-oga-paper-4', grainScale: 1.2, grainStrength: 0.85 }),
			wc('rag-paper', 'Rag-paper wash', 'Soft cotton rag paper: the wash sinks in evenly with a felted texture.',
				{ edge: 0.55, bleed: 0.3, granulation: 0.2 },
				{ size: 12, opacity: 0.85, sizePressure: 0.9, hardness: 0.65 }, { grain: 'pic-oga-paper-1', grainScale: 1.4, grainStrength: 0.5 }),
			wc('mottled-paper', 'Mottled-paper wash', 'A sheet with uneven sizing: the dried wash comes out blotchy and alive.',
				{ edge: 0.6, bleed: 0.3, granulation: 0.3 },
				{ size: 14, opacity: 0.85, hardness: 0.6, sizePressure: 0.3 }, { grain: 'pic-oga-paper-3', grainScale: 2, grainStrength: 0.9 }),
			wc('fibre-paper', 'Handmade-paper wash', 'Handmade paper with visible fibres: threads of paler colour run through the wash.',
				{ edge: 0.4, bleed: 0.35, granulation: 0.15 },
				{ size: 16, opacity: 0.9, ratio: 1.6, follow: true, angle: 90, sizePressure: 0.1 }, { grain: `${P}-fibre`, grainScale: 1.2, grainStrength: 0.8 }),

			// ---- edges ----
			wc('hard-edge', 'Hard-edged watercolour', 'Paint laid on dry paper: a sharp, dark-rimmed shape with no softness.',
				{ edge: 0.85, bleed: 0, granulation: 0.1 },
				{ size: 13, hardness: 0.75, opacity: 0.95, opacityPressure: 0.2, sizePressure: 0.25 }),
			wc('feathered', 'Feathered watercolour', 'A stroke that melts away at its sides: no rim, a wide soft bleed.',
				{ edge: 0, bleed: 0.75, granulation: 0.1 },
				{ size: 12, hardness: 0.25, opacity: 0.8 }),
			wc('puddle', 'Puddled watercolour', 'Uneven, pooling dabs: some strokes thick with colour, others pale, like a loaded brush.',
				{ edge: 0.8, bleed: 0.15, granulation: 0.35 },
				{ size: 13, sizeRandom: 0.5, scatter: 0.3, spacing: 2, opacity: 0.95, opacityPressure: 0.2, hardness: 0.6 },
				{ tip: `${P}-round` })
		]
	}
];
