// packs/hair-fur.ts: hair, fur, feathers and grass, mostly in strands.
import { brush, stamp, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, curve, drawField, drawShape, ellipse, minus, polyline, ring, rng, segDist, smooth, taper, any } from '../raster.ts';
import { fbm, worley } from '../noise.ts';

const P = 'hair-fur';
const b = (s: Omit<Spec, 'pack'>) => brush({ pack: P, ...s });

// ---- drawing helpers ----

const wrap = (v: number, p: number) => ((v % p) + p) % p;

/** a wrapped (tiling) canvas of 0–1 coverage that tapered lines are drawn into */
function lines(size: number) {
	const a = new Float32Array(size * size);
	/** a line from (x0, y0) to (x1, y1), half-width w0 → w1 px, strength k */
	const line = (x0: number, y0: number, x1: number, y1: number, w0: number, w1: number, k = 1) => {
		const w = Math.max(w0, w1) + 1;
		const [mx, Mx] = [Math.floor(Math.min(x0, x1) - w), Math.ceil(Math.max(x0, x1) + w)];
		const [my, My] = [Math.floor(Math.min(y0, y1) - w), Math.ceil(Math.max(y0, y1) + w)];
		const [dx, dy] = [x1 - x0, y1 - y0];
		const L = dx * dx + dy * dy || 1;
		for (let y = my; y <= My; y++)
			for (let x = mx; x <= Mx; x++) {
				const [px, py] = [x + 0.5, y + 0.5];
				const t = Math.max(0, Math.min(1, ((px - x0) * dx + (py - y0) * dy) / L));
				const d = Math.hypot(px - x0 - t * dx, py - y0 - t * dy);
				const c = clamp01(w0 + (w1 - w0) * t + 0.5 - d) * k;
				const i = wrap(y, size) * size + wrap(x, size);
				if (c > a[i]) a[i] = c;
			}
	};
	const out = () => Uint8Array.from(a, (v) => Math.round(clamp01(v) * 255));
	return { line, out, a };
}

// ---- pictures ----

/** a single hair: a thin streak, thick in the middle, pointed at both ends (along x) */
const streakTip = () => {
	const c = curve([-0.92, 0.08], [0, -0.14], [0.92, 0.08], 12);
	return drawShape(any(taper(c.slice(0, 7), 0.012, 0.055), taper(c.slice(6), 0.055, 0.012)), 96);
};
const streak2 = () =>
	drawShape(
		any(
			taper(curve([-0.95, 0.1], [-0.3, -0.05], [0, -0.02], 6), 0.01, 0.07),
			taper(curve([0, -0.02], [0.4, 0], [0.95, -0.12], 6), 0.07, 0.01)
		),
		96
	);

/** an eyelash: rooted at the middle, curling up and forward */
const lashTip = () => drawShape(taper(curve([0, 0], [0.05, -0.6], [0.5, -0.9], 14), 0.075, 0.012), 96);

/** a tuft of fur: hairs fanning from the left forward to points on the right */
function tuftTip() {
	const r = rng(11);
	const parts = Array.from({ length: 9 }, () => {
		const y0 = (r() - 0.5) * 0.7;
		const y1 = y0 * 1.8 + (r() - 0.5) * 0.3;
		const x1 = 0.55 + r() * 0.4;
		return taper(curve([-0.85 + r() * 0.3, y0], [0, y0 + (r() - 0.5) * 0.2], [x1, y1], 8), 0.035, 0.006);
	});
	return drawShape(any(...parts), 128);
}

/** a feather vane along x: shaft, barbs sweeping back, a ragged split */
function featherTip() {
	const S = 128;
	const c = lines(S);
	const r = rng(23);
	c.line(8, 64, 122, 64, 1.4, 0.5);
	for (let i = 0; i < 46; i++) {
		const x = 14 + i * 2.3;
		const env = Math.sin(((x - 8) / 114) * Math.PI) ** 0.6;
		for (const s of [-1, 1]) {
			if (r() < 0.08) continue;
			const len = env * (40 + r() * 10);
			c.line(x, 64, x - len * 0.55, 64 + s * len, 0.55, 0.2, 0.9);
		}
	}
	return c.out();
}

/** a whole feather for stamping, pointing up-right, inside the circle */
function featherStamp() {
	const S = 128;
	const c = lines(S);
	const r = rng(5);
	const ang = -Math.PI / 4;
	const [ca, sa] = [Math.cos(ang), Math.sin(ang)];
	const at = (t: number, o: number) => [64 + (t * ca - o * sa) * 56, 64 + (t * sa + o * ca) * 56];
	const [ax, ay] = at(-1, 0);
	const [bx, by] = at(1, 0);
	c.line(ax, ay, bx, by, 1.6, 0.6);
	for (let i = 0; i < 60; i++) {
		const t = -0.75 + i * 0.029;
		const env = Math.sin(((t + 0.8) / 1.8) * Math.PI) ** 0.7 * 0.32;
		for (const s of [-1, 1]) {
			if (r() < 0.06) continue;
			const [x0, y0] = at(t, 0);
			const [x1, y1] = at(t - env * 0.8, s * env * (0.9 + r() * 0.2));
			c.line(x0, y0, x1, y1, 0.6, 0.2, 0.95);
		}
	}
	return c.out();
}

/** a body feather: a rounded scale, darker at its rim */
const scaleTip = () =>
	drawField((x, y) => {
		const [u, v] = [(x / 96) * 2 - 1, (y / 96) * 2 - 1];
		const d = Math.hypot(u * 1.1, (v + 0.25) * 0.95);
		if (v < -0.25 || d > 0.85) return 0;
		const rim = smooth(0.55, 0.82, d);
		const barbs = 0.5 + 0.5 * Math.sin(Math.atan2(v + 0.25, u) * 22);
		return 0.25 + 0.75 * rim * (0.7 + 0.3 * barbs);
	}, 96);

/** a ringlet: one tilted loop of a coil */
const loopTip = () => drawShape(minus(ellipse(0, 0, 0.5, 0.9, 0.5), ellipse(0.04, 0, 0.36, 0.76, 0.5)), 96);

/** a tight spiral coil */
const coilTip = () => {
	const pts = Array.from({ length: 60 }, (_, i) => {
		const t = i / 59;
		const a = t * Math.PI * 4.2;
		const rr = 0.12 + 0.72 * t;
		return [Math.cos(a) * rr, Math.sin(a) * rr];
	});
	return drawShape(polyline(pts, 0.075), 96);
};

/** one twist of a braid: two lens shapes leaning against each other, with hair lines */
const braidTip = () =>
	drawField((x, y) => {
		const [u, v] = [(x / 128) * 2 - 1, (y / 128) * 2 - 1];
		let best = 0;
		for (const s of [-1, 1]) {
			const a = s * 0.75;
			const [c, sn] = [Math.cos(-a), Math.sin(-a)];
			const [cu, cv] = [u - s * 0.45, v];
			const [px, py] = [cu * c - cv * sn, cu * sn + cv * c];
			const e = (px / 0.32) ** 2 + (py / 0.8) ** 2;
			if (e < 1) {
				const hair = 0.75 + 0.25 * Math.sin(px * 60);
				best = Math.max(best, (0.55 + 0.45 * smooth(0.45, 1, e)) * hair);
			}
		}
		return best;
	}, 128);

/** downy fluff: fine hairs out of a centre, of uneven length */
const fluffTip = () =>
	drawField((x, y) => {
		const [u, v] = [(x / 128) * 2 - 1, (y / 128) * 2 - 1];
		const d = Math.hypot(u, v);
		const a = Math.atan2(v, u);
		const k = Math.floor(((a + Math.PI) / (2 * Math.PI)) * 70);
		const h = (Math.sin(k * 12.9898) * 43758.5453) % 1;
		const len = 0.45 + Math.abs(h) * 0.5;
		const fine = smooth(0.4, 1, Math.cos((((a + Math.PI) / (2 * Math.PI)) * 70 - k - 0.5) * Math.PI));
		return d > len ? 0 : Math.max(fine * (1 - d / len) * smooth(0.05, 0.25, d), 0.7 * (1 - smooth(0.08, 0.22, d)));
	}, 128);

/** upright blades of grass, rooted along the bottom */
function bladesTip() {
	const r = rng(41);
	const parts = Array.from({ length: 11 }, (_, i) => {
		const x0 = -0.8 + i * 0.16 + (r() - 0.5) * 0.06;
		const h = 0.6 + r() * 1.1;
		const lean = (r() - 0.5) * 0.5;
		return taper(curve([x0, 0.92], [x0 + lean * 0.3, 0.92 - h * 0.5], [x0 + lean, 0.92 - h], 8), 0.05, 0.005);
	});
	return drawShape(any(...parts), 128);
}

/** a stubble speck: a short dark dash */
const stubbleTip = () => drawShape(taper([[-0.6, 0.15], [0.6, -0.15]], 0.32, 0.12), 64);

/** hair sheen: long, wavy streaks running left to right (tiles: whole waves only) */
const sheenGrain = () => {
	const S = 256;
	const r = rng(77);
	const waves = Array.from({ length: 7 }, (_, i) => ({ n: 9 + i * 7 + Math.floor(r() * 5), m: Math.floor(r() * 3) - 1, p: r(), a: 1 / (1 + i * 0.4) }));
	return drawField((x, y) => {
		let s = 0;
		let n = 0;
		const bend = 0.04 * Math.sin((2 * Math.PI * x) / S);
		for (const w of waves) {
			s += w.a * Math.sin(2 * Math.PI * ((w.n * y) / S + (w.m * x) / S + w.p + bend));
			n += w.a;
		}
		return 0.5 + (0.75 * s) / n;
	}, S);
};

/** fur: many short hairs lying the same way (drawn wrapping, so it tiles) */
const furGrain = () => {
	const S = 256;
	const c = lines(S);
	const r = rng(91);
	for (let i = 0; i < 1500; i++) {
		const [x, y] = [r() * S, r() * S];
		const a = -1.05 + (r() - 0.5) * 0.5;
		const len = 7 + r() * 9;
		c.line(x, y, x + Math.cos(a) * len, y + Math.sin(a) * len, 0.9, 0.15, 0.55 + r() * 0.45);
	}
	return c.out();
};

/** stubble shadow: a field of tiny specks */
const speckGrain = () => drawField((x, y) => 1 - smooth(0.12, 0.24, worley(x, y, 128, 26, 3)), 128);

/** coarse hair: long streaks broken by noise */
const coarseGrain = () =>
	drawField((x, y) => {
		const s = 0.5 + 0.5 * Math.sin((2 * Math.PI * 40 * y) / 128 + 2 * Math.sin((2 * Math.PI * x) / 128));
		return s * (0.4 + 0.8 * fbm(x, y, 128, 4, 3, 0.5, 9));
	}, 128);

const strands = (count: number, spread: number, wobble: number, t: number) => ({ strands: { count, spread, wobble, taper: t } });

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Hair & Fur',
		description: 'Strands of hair, fur, feathers, lashes, stubble and grass, with brushes to shade and shine them.',
		textures: [
			{ id: `${P}-streak`, name: 'Hair streak', kind: 'tip', size: 96, draw: streakTip },
			{ id: `${P}-streak-bent`, name: 'Hair bent strand', kind: 'tip', size: 96, draw: streak2 },
			{ id: `${P}-lash`, name: 'Hair eyelash', kind: 'tip', size: 96, draw: lashTip },
			{ id: `${P}-tuft`, name: 'Hair fur tuft', kind: 'tip', size: 128, draw: tuftTip },
			{ id: `${P}-feather`, name: 'Hair feather vane', kind: 'tip', size: 128, draw: featherTip },
			{ id: `${P}-feather-whole`, name: 'Hair feather', kind: 'tip', size: 128, draw: featherStamp },
			{ id: `${P}-scale`, name: 'Hair body feather', kind: 'tip', size: 96, draw: scaleTip },
			{ id: `${P}-loop`, name: 'Hair ringlet loop', kind: 'tip', size: 96, draw: loopTip },
			{ id: `${P}-coil`, name: 'Hair coil', kind: 'tip', size: 96, draw: coilTip },
			{ id: `${P}-braid`, name: 'Hair braid twist', kind: 'tip', size: 128, draw: braidTip },
			{ id: `${P}-fluff`, name: 'Hair down fluff', kind: 'tip', size: 128, draw: fluffTip },
			{ id: `${P}-blades`, name: 'Hair grass blades', kind: 'tip', size: 128, draw: bladesTip },
			{ id: `${P}-stubble`, name: 'Hair stubble speck', kind: 'tip', size: 64, draw: stubbleTip },
			{ id: `${P}-sheen`, name: 'Hair sheen', kind: 'grain', size: 256, draw: sheenGrain },
			{ id: `${P}-fur`, name: 'Hair fur grain', kind: 'grain', size: 256, draw: furGrain },
			{ id: `${P}-specks`, name: 'Hair stubble specks', kind: 'grain', size: 128, draw: speckGrain },
			{ id: `${P}-coarse`, name: 'Hair coarse grain', kind: 'grain', size: 128, draw: coarseGrain }
		],
		brushes: [
			// ---- hair in strands ----
			b({ slug: 'straight', name: 'Straight hair strands', description: 'Sleek, straight hair: a neat bundle of fine parallel strands.', size: 0.9, spacing: 4, hardness: 0.8, smoothing: 1.5, texture: strands(8, 24, 0.05, 0.6) }),
			b({ slug: 'wavy', name: 'Wavy hair strands', description: 'Loose waves: strands that drift and cross as they go.', size: 1, spacing: 4, hardness: 0.8, smoothing: 1, texture: strands(7, 18, 0.75, 0.55) }),
			b({ slug: 'curly', name: 'Curly hair strands', description: 'A springy, tangled bundle for curly hair: draw in loops.', size: 1, spacing: 4, hardness: 0.75, texture: strands(6, 10, 1, 0.35) }),
			b({ slug: 'coarse', name: 'Coarse hair strands', description: 'Thick, wiry strands with a rough, broken texture.', size: 2.2, spacing: 3, hardness: 0.95, sizePressure: 0.4, texture: { ...strands(4, 12, 0.3, 0.45), grain: `${P}-coarse`, grainScale: 1, grainStrength: 0.6 } }),
			b({ slug: 'fine', name: 'Fine hair strands', description: 'Very fine, see-through strands for soft, light hair.', size: 0.75, spacing: 4, hardness: 0.6, opacity: 0.6, smoothing: 1.5, texture: strands(12, 28, 0.2, 0.75) }),
			b({ slug: 'flyaways', name: 'Hair flyaways', description: 'A few stray hairs that wander off on their own: the frizz around a head.', size: 1, spacing: 4, hardness: 0.8, opacity: 0.9, texture: strands(3, 26, 1, 0.85) }),
			b({ slug: 'wisps', name: 'Hair wisps', description: 'Tight, sharp-pointed wisps for the ends of locks and fringes.', size: 0.9, spacing: 4, hardness: 0.8, opacityPressure: 0.6, sizePressure: 0.6, texture: strands(5, 4, 0.45, 1) }),
			b({ slug: 'mane', name: 'Mane strands', description: 'A big, flowing mane: wide bundles that swell when pressed.', size: 1.6, spacing: 3.5, hardness: 0.8, sizePressure: 0.5, smoothing: 2, texture: strands(12, 22, 0.7, 0.7) }),
			b({ slug: 'shine-strands', name: 'Hair shine strands', description: 'A few faint, tapering strands for the light catching on hair.', size: 1.3, spacing: 4, hardness: 0.4, opacity: 0.55, texture: strands(4, 6, 0.2, 1) }),
			b({ slug: 'whiskers', name: 'Whiskers', description: 'Long, stiff, sharp whiskers for cats and other animals.', size: 0.9, spacing: 4, hardness: 0.95, smoothing: 3, texture: strands(3, 7, 0.04, 1) }),
			// ---- face hair ----
			b({ slug: 'eyebrow', name: 'Eyebrow hairs', description: 'Short, pointed hair strokes in a narrow bundle for drawing brows.', size: 0.8, spacing: 4, hardness: 0.85, sizePressure: 0.7, texture: strands(5, 3.5, 0.3, 0.95) }),
			b({ slug: 'lashes', name: 'Eyelash flicks', description: 'Draw along the lid: each step puts down one curled lash.', size: 9, spacing: 0.9, followFull: true, angle: 0, hardness: 1, sizeRandom: 0.25, texture: { tip: `${P}-lash` } }),
			b({ slug: 'stubble', name: 'Beard stubble', description: 'Scattered short dark specks of a shaved beard.', size: 2, spacing: 0.7, scatter: 4, spin: true, sizeRandom: 0.5, opacity: 0.85, hardness: 1, texture: { tip: `${P}-stubble` } }),
			b({ base: 'soft', slug: 'stubble-shadow', name: 'Stubble shadow', description: 'A soft, speckled shadow for the blue of a five o’clock shadow.', size: 22, spacing: 3, opacity: 0.45, texture: { grain: `${P}-specks`, grainScale: 0.6, grainStrength: 0.9 } }),
			// ---- fur ----
			b({ slug: 'short-fur', name: 'Short fur strands', description: 'Dense, short, pointed fur: flick short strokes the way it lies.', size: 1, spacing: 4, hardness: 0.75, sizePressure: 0.5, texture: strands(12, 8, 0.45, 0.95) }),
			b({ slug: 'long-fur', name: 'Long fur strands', description: 'Long, soft, flowing fur, steadied for smooth sweeps.', size: 1.3, spacing: 4, hardness: 0.7, smoothing: 2, opacity: 0.85, texture: strands(10, 13, 0.5, 0.5) }),
			b({ slug: 'tufts', name: 'Fur tufts', description: 'Tufts of fur that point the way you draw: for shaggy edges and pelts.', size: 12, spacing: 0.8, follow: true, angle: 0, scatter: 0.35, sizeRandom: 0.35, hardness: 1, texture: { tip: `${P}-tuft` } }),
			b({ slug: 'fur-edge', name: 'Fur edge breakup', description: 'Little hairs standing out of an edge: run it along a silhouette to make it furry.', size: 7, spacing: 1.4, follow: true, angle: 90, scatter: 0.25, sizeRandom: 0.5, hardness: 1, texture: { tip: `${P}-streak-bent` } }),
			b({ base: 'soft', slug: 'fur-shader', name: 'Fur texture shader', description: 'Soft shading full of short hairs lying one way: tone a whole pelt at once.', size: 26, spacing: 3, opacity: 0.7, texture: { grain: `${P}-fur`, grainScale: 0.8, grainStrength: 1 } }),
			b({ base: 'pencil', slug: 'fur-pencil', name: 'Fur pencil', description: 'A pencil that brings out a short-hair texture as you shade.', size: 3, texture: { grain: `${P}-fur`, grainScale: 0.6, grainStrength: 0.85 } }),
			b({ slug: 'hair-blocking', name: 'Hair mass blocking', description: 'A streaky bristle brush to block in the big shapes of hair fast.', size: 10, spacing: 4, follow: true, ratio: 1.3, hardness: 0.95, sizePressure: 0.3, opacityPressure: 0.3, texture: { tip: 'pic-kr-tip-bristles' } }),
			b({ slug: 'hair-rake', name: 'Hair rake', description: 'A comb-like rake that lays several clean parallel lines of hair at once.', size: 15, spacing: 7, follow: true, angle: 90, hardness: 1, set: { opaque_linearize: [0.35] }, texture: { tip: 'pic-kr-tip-rake' } }),
			// ---- curls and styles ----
			b({ slug: 'ringlet', name: 'Ringlet coil', description: 'A springy ringlet: a chain of loops that follows your stroke.', size: 8, spacing: 1.1, follow: true, angle: 0, hardness: 1, sizePressure: 0.4, texture: { tip: `${P}-loop` } }),
			b({ slug: 'coils', name: 'Tight coils', description: 'A scatter of small spiral coils for afro and kinky-coily hair texture.', size: 5, spacing: 0.9, scatter: 1.6, spin: true, sizeRandom: 0.35, hardness: 1, texture: { tip: `${P}-coil` } }),
			b({ slug: 'braid', name: 'Braid', description: 'A plaited braid: twist after twist along the stroke.', size: 10, spacing: 1, follow: true, angle: 0, hardness: 1, texture: { tip: `${P}-braid` } }),
			// ---- feathers ----
			b({ slug: 'feather-vane', name: 'Feather vane', description: 'The soft barbs of a feather either side of a shaft: draw the feather’s spine.', size: 14, spacing: 1.6, follow: true, angle: 0, hardness: 1, opacity: 0.9, texture: { tip: `${P}-feather` } }),
			b({ slug: 'plumage', name: 'Plumage scales', description: 'Rows of small rounded body feathers, as on a bird’s breast or wing.', size: 8, spacing: 0.7, followFull: true, angle: 0, hardness: 1, sizeRandom: 0.2, jitter: { light: 0.15 }, texture: { tip: `${P}-scale` } }),
			b({ slug: 'down', name: 'Downy fluff', description: 'Soft wisps of down: scattered puffs of fine hairs.', size: 9, spacing: 0.6, scatter: 1.2, spin: true, sizeRandom: 0.4, hardness: 1, opacity: 0.8, texture: { tip: `${P}-fluff` } }),
			stamp(P, 'feather-stamp', 'Quill feather stamp', `${P}-feather-whole`, 24),
			// ---- grass ----
			b({ slug: 'grass-strands', name: 'Grass strands', description: 'Long blades of grass in a bundle, each a little different in shade.', size: 1.4, spacing: 4, hardness: 0.9, sizePressure: 0.4, jitter: { hue: 0.4, light: 0.25 }, texture: strands(9, 18, 0.3, 1) }),
			b({ slug: 'grass-fringe', name: 'Grass blade fringe', description: 'A fringe of upright blades along the line you draw: lawns and meadow edges.', size: 12, spacing: 1.1, sizeRandom: 0.4, hardness: 1, jitter: { light: 0.2 }, texture: { tip: `${P}-blades` } }),
			// ---- shading and light ----
			b({ base: 'soft', slug: 'hair-shading', name: 'Hair sheen shader', description: 'Soft shading with long, wavy streaks in it: tone hair and keep it looking stranded.', size: 28, spacing: 3, opacity: 0.6, texture: { grain: `${P}-sheen`, grainScale: 1, grainStrength: 0.85 } }),
			b({ slug: 'highlight-streak', name: 'Hair highlight streak', description: 'A soft, tapering streak of light along a lock of hair.', size: 5, spacing: 4, hardness: 0.3, opacity: 0.7, opacityPressure: 0.9, sizePressure: 0.9, smoothing: 2 }),
			b({ slug: 'gloss-band', name: 'Hair gloss band', description: 'The broken band of shine across glossy hair: streaky, see-through and flat.', size: 9, spacing: 3, follow: true, ratio: 3, angle: 0, hardness: 0.5, opacity: 0.5, texture: { grain: `${P}-sheen`, grainScale: 0.5, grainStrength: 1 } }),
			b({ slug: 'flyaway-singles', name: 'Stray single hairs', description: 'Single hairs scattered loose along the stroke, each turned its own way.', size: 16, spacing: 1.6, scatter: 1.2, spin: true, sizeRandom: 0.4, hardness: 1, opacity: 0.9, set: { opaque_linearize: [0.35] }, texture: { tip: `${P}-streak` } })
		]
	}
];
