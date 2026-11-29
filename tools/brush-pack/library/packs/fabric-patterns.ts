// packs/fabric-patterns.ts: woven and knitted fabric grains, printed patterns, stitches and seams.
import { brush, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, drawShape, polyline, rect, any, ring, disc, all, smooth, segDist } from '../raster.ts';
import { fbm, value, white, worley } from '../noise.ts';

const P = 'fabric-patterns';
const b = (s: Omit<Spec, 'pack'>) => brush({ pack: P, ...s });

// ---- helpers (all patterns repeat a whole number of times across the tile) ----

const fr = (v: number) => v - Math.floor(v);
/** a thread's cross-section: 1 in the middle of each period, 0 between (w: its width 0–1) */
const thread = (t: number, w: number) => 1 - smooth(w * 0.55, w, Math.abs(fr(t) - 0.5) * 2);
/** fine fibre noise to keep patterns from looking printed */
const fibre = (x: number, y: number, n: number, seed: number) => 0.8 + 0.2 * value(x, y, n, n / 2, seed);
const grain = (draw: (x: number, y: number) => number, n = 128) => () => drawField(draw, n);

// ---- woven and knitted grains ----

/** denim: a steep diagonal twill with slubby, uneven threads */
const denim = grain((x, y) => {
	const tw = 0.5 + 0.5 * Math.sin((2 * Math.PI * 16 * (x + y)) / 128);
	const slub = value(x, y * 8, 128, 16, 3);
	return clamp01(0.15 + 0.65 * tw * (0.7 + 0.3 * slub) + 0.25 * white(x, y, 5) - 0.1);
});

/** linen: plain over-under weave with thick and thin slubs */
const linen = grain((x, y) => {
	const [i, j] = [Math.floor(x / 4), Math.floor(y / 4)];
	const over = (i + j) % 2 === 0;
	const t = over ? thread(y / 4, 0.95) : thread(x / 4, 0.95);
	const slub = over ? value(x, y, 128, 8, 11) : value(y, x, 128, 8, 12);
	return clamp01(t * (0.45 + 0.55 * slub) * fibre(x, y, 128, 2));
});

/** knit: rows of V stitches */
const knit = grain((x, y) => {
	const [cx, cy] = [fr(x / 8) * 8, fr(y / 8) * 8];
	const leg = (ox: number, a: number) => {
		const [u, v] = [cx - ox, cy - 4];
		const [c, s] = [Math.cos(a), Math.sin(a)];
		const [p, q] = [u * c + v * s, -u * s + v * c];
		return 1 - smooth(0.7, 1, (p / 1.8) ** 2 + (q / 4.4) ** 2);
	};
	return Math.max(leg(2.2, -0.5), leg(5.8, 0.5)) * (0.75 + 0.25 * value(x, y, 128, 16, 4));
});

/** burlap: a coarse, loose weave with gaps between thick, hairy threads */
const burlap = grain((x, y) => {
	const wob = (value(x, y, 128, 8, 7) - 0.5) * 0.35;
	const h = thread(y / 8 + wob, 0.7) * (0.6 + 0.4 * value(x, y, 128, 32, 8));
	const v = thread(x / 8 - wob, 0.7) * (0.6 + 0.4 * value(y, x, 128, 32, 9));
	const top = (Math.floor(x / 8) + Math.floor(y / 8)) % 2 === 0 ? h : v;
	return clamp01(Math.max(h * 0.75, v * 0.75, top) + 0.25 * (white(x, y, 3) - 0.5));
});

/** tweed: a broken twill with flecks of other yarns */
const tweed = grain((x, y) => {
	const band = Math.floor(x / 8) % 2 === 0 ? 1 : -1;
	const tw = 0.5 + 0.5 * Math.sin((2 * Math.PI * 32 * (x * band + y)) / 128);
	const fleck = white(Math.floor(x / 2), y, 21) > 0.93 ? 1 : white(Math.floor(x / 2), y, 22) > 0.95 ? 0 : -1;
	const base = 0.3 + 0.45 * tw + 0.2 * value(x, y, 128, 16, 6);
	return fleck >= 0 ? fleck : base;
});

/** corduroy: soft, raised vertical ribs (wales) */
const corduroy = grain((x, y) => {
	const rib = Math.sin(Math.PI * fr(x / 8)) ** 1.5;
	return clamp01(rib * (0.8 + 0.2 * value(x, y, 128, 32, 15)) + 0.08 * (white(x, y, 9) - 0.5));
});

/** felt: matted, tangled fibres with no weave */
const felt = grain(
	(x, y) => clamp01(0.25 + 0.5 * fbm(x, y, 256, 16, 3, 0.6, 17) + 0.4 * smooth(0, 0.1, worley(x, y, 256, 40, 18, true)) - 0.15),
	256
);

/** duck canvas: a heavy basket weave, threads in pairs */
const duck = grain((x, y) => {
	const [i, j] = [Math.floor(x / 8), Math.floor(y / 8)];
	const over = (i + j) % 2 === 0;
	const t = over ? thread(y / 4, 0.9) : thread(x / 4, 0.9);
	return t * (0.7 + 0.3 * value(x, y, 128, 16, 25)) * fibre(x, y, 128, 26);
});

/** oxford: a fine weave where white and coloured threads cross */
const oxford = grain((x, y) => {
	const h = thread(y / 2, 0.9);
	const v = thread(x / 4, 0.9);
	const top = (Math.floor(x / 4) + Math.floor(y / 2)) % 2 === 0;
	return top ? h * 0.95 : v * 0.35;
});

/** velvet: deep, soft pile with a sheen that drifts */
const velvet = grain((x, y) => clamp01(0.2 + 0.75 * fbm(x, y, 256, 4, 3, 0.45, 41) ** 1.5 + 0.08 * white(x, y, 42)), 256);

/** seersucker: puckered stripes beside flat ones */
const seersucker = grain((x, y) => {
	const s = Math.floor(x / 8) % 2 === 0;
	return s ? 0.25 + 0.6 * fbm(x, y, 128, 16, 2, 0.5, 51) * thread(y / 4, 1) : 0.85 * thread(y / 2, 0.9);
});

/** terry: little loops of pile */
const terry = grain((x, y) => {
	const d = worley(x, y, 128, 24, 61);
	return Math.exp(-(((d - 0.32) / 0.1) ** 2)) * (0.75 + 0.25 * value(x, y, 128, 16, 62));
});

/** lace: a diamond net with flower rosettes */
const lace = grain((x, y) => {
	const net = Math.max(1 - smooth(0.6, 1.4, Math.abs(fr((x + y) / 16) - 0.5) * 16), 1 - smooth(0.6, 1.4, Math.abs(fr((x - y) / 16) - 0.5) * 16));
	const [cx, cy] = [fr(x / 64) * 64 - 32, fr(y / 64) * 64 - 32];
	const r = Math.hypot(cx, cy);
	const a = Math.atan2(cy, cx);
	const petal = r < 15 + 5 * Math.cos(a * 6) && r > 4 ? 0.95 : 0;
	const rim = Math.exp(-(((r - (15 + 5 * Math.cos(a * 6))) / 1) ** 2));
	const hole = r < 2.5 ? 0 : 1;
	return r < 22 ? Math.max(petal * (0.7 + 0.3 * Math.cos(a * 24)), rim) * hole : net * 0.85;
});

// ---- printed patterns ----

/** a tartan sett: bands of different widths and strengths across one 128 px repeat */
const SETT: [number, number][] = [[24, 0.9], [4, 0.2], [10, 0.6], [4, 0.2], [24, 0.9], [8, 0.05], [14, 0.4], [4, 1], [14, 0.4], [22, 0.05]];
const settAt = (t: number) => {
	let p = fr(t / 128) * 128;
	for (const [w, v] of SETT) {
		if (p < w) return v;
		p -= w;
	}
	return 0;
};
/** plaid: the sett in both directions, woven as a twill (warp or weft on top in diagonals) */
const plaid = grain((x, y) => (Math.floor((x + y) / 2) % 2 === 0 ? settAt(x) : settAt(y)) * 0.9 + 0.08);

/** gingham: even checks where crossings show darker */
const gingham = grain((x, y) => {
	const a = Math.floor(x / 16) % 2;
	const c = Math.floor(y / 16) % 2;
	return 0.08 + (0.85 * (a + c)) / 2 + 0.05 * (white(x, y, 71) - 0.5);
});

/** pinstripe: fine lines far apart */
const pinstripe = grain((x) => 1 - smooth(0.6, 1.3, Math.abs(fr(x / 16) - 0.5) * 16));

/** breton: bold even stripes */
const breton = grain((_, y) => 1 - smooth(0.23, 0.27, Math.abs(fr(y / 32) - 0.5)));

/** polka dots: staggered rows of dots */
const polka = grain((x, y) => {
	const row = Math.floor(y / 32);
	const ox = row % 2 ? 16 : 0;
	const [cx, cy] = [fr((x + ox) / 32) * 32 - 16, fr(y / 32) * 32 - 16];
	return 1 - smooth(7, 8.5, Math.hypot(cx, cy));
});

/** herringbone: a twill that changes direction every column */
const herringbone = grain((x, y) => {
	const dir = Math.floor(x / 16) % 2 === 0 ? 1 : -1;
	return thread((x * dir + y) / 8, 0.7) * (0.8 + 0.2 * value(x, y, 128, 16, 81));
});

/** dogtooth: a broken check with jagged teeth */
const dogtooth = grain((x, y) => {
	const [qx, qy] = [Math.floor(x / 16) % 2, Math.floor(y / 16) % 2];
	if (qx === 1 && qy === 1) return 0.95;
	if (qx === 0 && qy === 0) return 0.05;
	return fr((x - y) / 16) < 0.5 ? 0.95 : 0.05;
});

/** quilted: puffy diamonds between rows of stitching */
const quilted = grain((x, y) => {
	const a = Math.abs(fr((x + y) / 32) - 0.5) * 2;
	const c = Math.abs(fr((x - y) / 32) - 0.5) * 2;
	const d = Math.min(1 - a, 1 - c);
	if (d < 0.07) return fr((x - y * (a > c ? 0 : 0) + (1 - a < 1 - c ? y : -y)) / 8) < 0.5 ? 0.95 : 0.05;
	return 0.15 + 0.75 * smooth(0.05, 0.6, d);
});

/** waffle: a grid of raised square pockets */
const waffle = grain((x, y) => {
	const [a, c] = [Math.abs(fr(x / 16) - 0.5) * 2, Math.abs(fr(y / 16) - 0.5) * 2];
	return 0.15 + 0.8 * smooth(0.55, 0.85, Math.max(a, c));
});

/** chevron: bold zigzag stripes */
const chevron = grain((x, y) => {
	const z = Math.abs(fr(x / 32) - 0.5) * 32;
	return 1 - smooth(0.23, 0.27, Math.abs(fr((y + z) / 32) - 0.5));
});

// ---- stitch tips (they lie along the stroke, left to right, and join end to end) ----

const tip = (f: Parameters<typeof drawShape>[0], n = 128) => () => drawShape(f, n);
const running = tip(rect(0, 0, 0.55, 0.12));
// (short enough that a little gap shows between stitches)
const back = tip((u, v) => segDist(u, v, -0.6, 0, 0.6, 0) < 0.13);
const cross = tip(any(polyline([[-0.6, -0.6], [0.6, 0.6]], 0.11), polyline([[-0.6, 0.6], [0.6, -0.6]], 0.11)));
const zigzag = tip(polyline([[-1.05, 0.45], [0, -0.45], [1.05, 0.45]], 0.09));
const blanket = tip(any(rect(0, 0.5, 1.02, 0.08), rect(0, -0.05, 0.08, 0.6)));
const chain = tip(all(ring(-0.15, 0, 0.68, 0.16), (u) => u < 0.42));
const overcast = tip(polyline([[-0.35, 0.65], [0.35, -0.65]], 0.11));
const topstitch = tip(any(rect(0, 0.35, 1.02, 0.07), rect(0, -0.35, 0.55, 0.08)));
const double = tip(any(rect(0, 0.42, 0.55, 0.08), rect(0, -0.42, 0.55, 0.08), rect(0, 0, 1.02, 0.03)));
const zipper = tip(any(rect(-0.5, -0.17, 0.4, 0.33), rect(0.5, 0.17, 0.4, 0.33)));
const rickrack = () =>
	drawField((x, y) => {
		const [u, v] = [(x / 128) * 2 - 1, (y / 128) * 2 - 1];
		return 1 - smooth(0.2, 0.26, Math.abs(v - 0.4 * Math.cos(Math.PI * u)));
	}, 128);
const scallop = tip((u, v) => {
	const d = Math.hypot(u, v + 0.35);
	const shell = v > -0.35 && d < 0.98 && d > 0.6;
	const holes = [-0.6, -0.2, 0.2, 0.6].some((a) => Math.hypot(u - Math.sin(a * 2) * 0.8, v + 0.35 - Math.cos(a * 2) * 0.8) < 0.09);
	return (shell && !holes) || (v > -0.42 && v < -0.3);
});
const fringe = tip(any(rect(0, -0.7, 1.02, 0.12), ...[-0.75, -0.25, 0.25, 0.75].map((x) => rect(x, 0.05, 0.05, 0.7))));
const cutline = tip(any(rect(-0.25, 0, 0.55, 0.06), disc(0.65, 0, 0.09)));
const satin = tip(all(rect(0, 0, 1.05, 0.55), (u, v) => Math.abs(fr((u + v * 0.6) * 5) - 0.5) < 0.3));
const knot = () =>
	drawField((x, y) => {
		const [u, v] = [(x / 64) * 2 - 1, (y / 64) * 2 - 1];
		const d = Math.hypot(u, v);
		const a = Math.atan2(v, u);
		const coil = 0.6 + 0.4 * Math.cos(a * 3 + d * 12);
		return (1 - smooth(0.75, 0.9, d)) * coil;
	}, 64);

const sh = (slug: string, name: string, description: string, g: string, scale: number, more: Partial<Spec> = {}) =>
	b({ slug, name, description, size: 18, spacing: 3.5, hardness: 0.75, opacity: 0.9, ...more, texture: { grain: `${P}-${g}`, grainScale: scale, grainStrength: 1, ...more.texture } });
const st = (slug: string, name: string, description: string, t: string, spacing: number, more: Partial<Spec> = {}) =>
	b({ slug, name, description, size: 6, spacing, followFull: true, angle: 0, hardness: 1, smoothing: 1.5, ...more, texture: { tip: `${P}-${t}`, ...more.texture } });

const G = (id: string, name: string, draw: () => Uint8Array, size = 128) => ({ id: `${P}-${id}`, name, kind: 'grain' as const, size, draw });
const T = (id: string, name: string, draw: () => Uint8Array, size = 128) => ({ id: `${P}-${id}`, name, kind: 'tip' as const, size, draw });

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Fabric & Patterns',
		description: 'Woven and knitted fabric textures, printed patterns, and stitches, seams and trims to sew with.',
		textures: [
			G('denim', 'Fabric denim twill', denim),
			G('linen', 'Fabric linen weave', linen),
			G('knit', 'Fabric knit stitches', knit),
			G('burlap', 'Fabric burlap', burlap),
			G('tweed', 'Fabric tweed', tweed),
			G('corduroy', 'Fabric corduroy', corduroy),
			G('felt', 'Fabric felt', felt, 256),
			G('duck', 'Fabric duck canvas', duck),
			G('oxford', 'Fabric oxford weave', oxford),
			G('velvet', 'Fabric velvet pile', velvet, 256),
			G('seersucker', 'Fabric seersucker', seersucker),
			G('terry', 'Fabric terry loops', terry),
			G('lace', 'Fabric lace net', lace),
			G('plaid', 'Fabric tartan', plaid),
			G('gingham', 'Fabric gingham', gingham),
			G('pinstripe', 'Fabric pinstripe', pinstripe),
			G('breton', 'Fabric breton stripe', breton),
			G('polka', 'Fabric polka dots', polka),
			G('herringbone', 'Fabric herringbone', herringbone),
			G('dogtooth', 'Fabric dogtooth', dogtooth),
			G('quilted', 'Fabric quilted diamonds', quilted),
			G('waffle', 'Fabric waffle', waffle),
			G('chevron', 'Fabric chevron', chevron),
			T('running', 'Fabric running stitch', running),
			T('back', 'Fabric backstitch', back),
			T('cross', 'Fabric cross-stitch', cross),
			T('zigzag', 'Fabric zigzag stitch', zigzag),
			T('blanket', 'Fabric blanket stitch', blanket),
			T('chain', 'Fabric chain stitch', chain),
			T('overcast', 'Fabric overcast stitch', overcast),
			T('topstitch', 'Fabric topstitched seam', topstitch),
			T('double', 'Fabric double topstitch', double),
			T('zipper', 'Fabric zipper teeth', zipper),
			T('rickrack', 'Fabric rickrack', rickrack),
			T('scallop', 'Fabric scalloped edge', scallop),
			T('fringe', 'Fabric fringe', fringe),
			T('cutline', 'Fabric cutting line', cutline),
			T('satin', 'Fabric satin stitch', satin),
			T('knot', 'Fabric french knot', knot, 64)
		],
		brushes: [
			// ---- woven and knitted ----
			sh('denim', 'Denim twill', 'The fine diagonal twill of denim, with uneven slubby threads.', 'denim', 0.6),
			sh('linen', 'Linen weave', 'Plain linen weave with thick and thin threads.', 'linen', 0.8),
			sh('knit', 'Knit stitches', 'Rows of little V-shaped knit stitches, for jumpers and scarves.', 'knit', 1),
			sh('burlap', 'Burlap sacking', 'Coarse, loose, hairy weave of sacking and hessian.', 'burlap', 1),
			sh('tweed', 'Tweed flecks', 'A broken twill with flecks of other yarns, like a tweed jacket.', 'tweed', 0.9),
			sh('corduroy', 'Corduroy ribs', 'Soft raised ribs running one way, as on corduroy trousers.', 'corduroy', 0.9),
			sh('felt', 'Felt fibres', 'Matted fibres with no weave at all, like felt or fleece.', 'felt', 0.8, { base: 'soft', size: 22, spacing: 3 }),
			sh('duck', 'Duck canvas weave', 'The heavy basket weave of canvas bags and tents.', 'duck', 0.8),
			sh('oxford', 'Oxford shirting', 'The fine two-tone weave of an oxford shirt.', 'oxford', 1),
			sh('velvet', 'Velvet pile', 'Deep, soft pile with a drifting sheen, for velvet and velour.', 'velvet', 0.6, { base: 'soft', size: 24, spacing: 3, opacity: 0.9 }),
			sh('seersucker', 'Seersucker stripe', 'Puckered stripes beside flat ones, as on a summer suit.', 'seersucker', 0.9),
			sh('terry', 'Terry towelling', 'Little loops of pile, as on towels and bathrobes.', 'terry', 0.8),
			sh('lace', 'Lace net', 'A fine net with flower rosettes, for lace and tulle.', 'lace', 0.7, { hardness: 0.9 }),
			// ---- printed patterns ----
			sh('plaid', 'Tartan plaid', 'A woven tartan: stripes of different widths crossing in a twill.', 'plaid', 0.7),
			sh('gingham', 'Gingham check', 'Even little checks, darker where the stripes cross.', 'gingham', 0.6),
			sh('pinstripe', 'Pinstripe', 'Fine lines far apart, as on a suit.', 'pinstripe', 0.6),
			sh('breton', 'Breton stripes', 'Bold, even stripes, as on a sailor’s top.', 'breton', 0.5),
			sh('polka', 'Polka dots', 'Staggered rows of round dots.', 'polka', 0.5),
			sh('herringbone', 'Herringbone', 'A zigzag twill that turns at every column, for coats.', 'herringbone', 0.6),
			sh('dogtooth', 'Dogtooth check', 'A bold broken check with jagged teeth.', 'dogtooth', 0.5),
			sh('quilted', 'Quilted diamonds', 'Puffy diamonds between rows of stitching, as on a quilted jacket.', 'quilted', 0.9),
			sh('waffle', 'Waffle weave', 'A grid of raised square pockets, as on waffle towels and thermals.', 'waffle', 0.6),
			sh('chevron', 'Chevron print', 'Bold zigzag stripes.', 'chevron', 0.5),
			// ---- stitches ----
			st('running', 'Running stitch', 'Evenly spaced dashes, the simplest hand stitch.', 'running', 0.5),
			st('back', 'Backstitch', 'Dashes nearly touching end to end, for solid stitched lines.', 'back', 0.55, { size: 5 }),
			st('cross', 'Cross-stitch row', 'A row of little crosses along the stroke.', 'cross', 0.7),
			st('zigzag', 'Zigzag stitch', 'A machine zigzag stitch that runs along the stroke.', 'zigzag', 0.5),
			st('blanket', 'Blanket stitch', 'A line with upright ticks, for the edges of blankets and felt.', 'blanket', 0.5),
			st('chain', 'Chain stitch', 'Linked loops, one after another, as in embroidery.', 'chain', 0.75, { size: 7 }),
			st('overcast', 'Overcast stitch', 'Slanting stitches wrapped over an edge.', 'overcast', 0.8),
			st('satin', 'Satin stitch fill', 'Close slanted threads that fill a band, as in embroidered satin stitch.', 'satin', 0.5, { size: 8 }),
			b({ slug: 'knots', name: 'French knots', description: 'Little twisted knots of thread, scattered.', size: 3, spacing: 0.6, scatter: 2, spin: true, sizeRandom: 0.3, hardness: 1, texture: { tip: `${P}-knot` } }),
			// ---- seams and trims ----
			st('seam', 'Topstitched seam', 'A seam line with a row of stitches beside it, as on jeans and bags.', 'topstitch', 0.5, { size: 7 }),
			st('double', 'Double topstitch', 'Two rows of stitches either side of a seam.', 'double', 0.5, { size: 8 }),
			st('zipper', 'Zipper teeth', 'The interlocking teeth of a zip.', 'zipper', 0.5, { size: 5 }),
			st('rickrack', 'Rickrack trim', 'A wavy braided trim along the stroke.', 'rickrack', 0.5),
			st('scallop', 'Scalloped lace edge', 'A lace border of scallops with little holes.', 'scallop', 0.62, { size: 10 }),
			st('fringe', 'Tassel fringe', 'A band with hanging threads, for rugs, scarves and shawls.', 'fringe', 0.5, { size: 10 }),
			st('cutline', 'Pattern cutting line', 'A dash-and-dot line, as marked on sewing patterns.', 'cutline', 0.5, { size: 5 }),
			b({ slug: 'fold-shadow', name: 'Drape fold shadow', description: 'A soft, tapering shadow for the folds and creases of hanging cloth.', size: 12, spacing: 3.5, hardness: 0.1, opacity: 0.4, sizePressure: 0.8, opacityPressure: 0.6, smoothing: 1.5 })
		]
	}
];
