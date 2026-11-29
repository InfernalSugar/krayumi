/**
 * Oil & Impasto: oil painting from underpainting to final highlights. Hog-bristle
 * filberts, flats, rounds and fans, painting knives, thick impasto, glazes and
 * scumbles, blenders that move wet paint (small, as smudging costs), and canvas
 * texture brushes. Tips and canvases are drawn from maths here.
 */
import { brush, type BrushDef, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, rng, smooth } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'oil-impasto';

type Tex = NonNullable<Spec['texture']>;

// ---- pictures ----

const tip = (size: number, f: (u: number, v: number) => number) =>
	drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size);

/** coarse hog-bristle grooves along the stroke, varying across it */
const grooves = (v: number, seed: number, n = 22) => value(4, (v + 1) * 48, 96, n, seed);

/** a hog filbert: rounded, with deep bristle grooves */
const filbertTip = () =>
	tip(96, (u, v) => {
		const r = Math.hypot(u / 0.5, v / 0.9);
		return smooth(1, 0.82, r) * (0.25 + 0.75 * levels(grooves(v, 501, 30), 0.3, 0.7));
	});

/** a worn filbert: splayed hairs, a broken, ragged edge */
const wornTip = () =>
	tip(96, (u, v) => {
		const r = Math.hypot(u / 0.5, v / 0.92);
		const edge = 0.78 + 0.2 * value(6, (v + 1) * 48, 96, 30, 511);
		const g = levels(grooves(v, 512, 30), 0.35, 0.65);
		return smooth(edge, edge - 0.2, r) * g;
	});

/** a hog flat: square, ridged, with a dragged trailing edge */
const flatTip = () =>
	tip(96, (u, v) => {
		const trail = 0.4 + 0.2 * value(4, (v + 1) * 48, 96, 16, 521);
		const body = smooth(trail, trail - 0.1, u) * smooth(-0.42, -0.34, u) * smooth(0.9, 0.84, Math.abs(v));
		return body * (0.5 + 0.5 * levels(grooves(v, 522), 0.2, 0.8));
	});

/** a long filbert (Egbert): a long, narrow oval of hair */
const egbertTip = () =>
	tip(96, (u, v) => {
		const r = Math.hypot(u / 0.7, v / 0.55);
		return smooth(1, 0.8, r) * (0.6 + 0.4 * grooves(v, 531, 26));
	});

/** a fan: coarse tines round an arc */
const fanTip = () => {
	const r = rng(541);
	const tines = Array.from({ length: 11 }, (_, i) => ({ a: -Math.PI / 2 + (i / 10 - 0.5) * 2 + (r() - 0.5) * 0.1, w: 0.05 + r() * 0.04 }));
	return tip(112, (u, v) => {
		const [x, y] = [u, v - 0.7];
		const d = Math.hypot(x, y);
		const a = Math.atan2(y, x);
		let m = 0;
		for (const t of tines) m = Math.max(m, smooth(t.w, t.w * 0.4, Math.abs(a - t.a) * d));
		return m * smooth(1.55, 1.3, d) * smooth(0.6, 0.85, d) * (Math.hypot(u, v) < 0.95 ? 1 : 0);
	});
};

/** a trowel knife smear: a flat diamond of paint, heavy along its leading edge, skipping */
const knifeTip = () =>
	tip(128, (u, v) => {
		const d = Math.abs(u) / 0.32 + Math.abs(v) / 0.92;
		const body = smooth(1, 0.94, d);
		const lead = 0.6 + 0.4 * smooth(-0.1, 0.25, u);
		const skip = levels(value((u + 1) * 64, (v + 1) * 64 * 0.5, 128, 8, 552), 0.2, 0.42);
		const drag = 0.85 + 0.15 * value(8, (v + 1) * 64, 128, 64, 553);
		return body * lead * drag * (0.45 + 0.55 * skip);
	});

/** a thick impasto load: ridges with a bright, raised rim */
const impastoTip = () =>
	tip(96, (u, v) => {
		const r = Math.hypot(u / 0.5, v / 0.9);
		const body = smooth(1, 0.6, r);
		const wob = 0.15 * value(6, (v + 1) * 48, 96, 5, 561);
		const ridge = 0.55 + 0.45 * Math.abs(Math.sin((v + wob) * 19));
		return body * ridge;
	});

/** a scumble: broken, dry patches */
const scumbleTip = () =>
	tip(96, (u, v) => {
		const body = smooth(0.92, 0.55, Math.hypot(u, v));
		return body * levels(fbm((u + 1) * 48, (v + 1) * 48, 96, 5, 4, 0.6, 571), 0.4, 0.62);
	});

/** fine linen: an irregular plain weave with slubs (256, tiles) */
const linenGrain = () =>
	drawField((x, y) => {
		const k = (2 * Math.PI * 32) / 256;
		// slubs: each thread thickens and thins along its length, and the whole cloth is mottled,
		// so the weave never reads as a brick grid
		const slubX = 0.6 + 0.4 * fbm(x * 0.25, y, 64, 16, 2, 0.5, 581);
		const slubY = 0.6 + 0.4 * fbm(y * 0.25, x, 64, 16, 2, 0.5, 582);
		const wob = 2.5 * (fbm(x, y, 256, 8, 2, 0.5, 584) - 0.5);
		const tx = Math.abs(Math.sin((y + wob) * k)) * slubX;
		const ty = Math.abs(Math.sin((x - wob) * k)) * slubY;
		const over = (Math.floor((x * 32) / 256) + Math.floor((y * 32) / 256)) % 2 === 0;
		const mottle = 0.8 + 0.4 * (fbm(x, y, 256, 6, 3, 0.5, 585) - 0.5);
		const thread = Math.max(over ? tx : 0.65 * tx, over ? 0.65 * ty : ty);
		return clamp01((0.3 + 0.7 * levels(thread * (0.9 + 0.1 * white(x, y, 583)), 0.1, 0.95)) * mottle);
	}, 256);

/** coarse jute: thick, hairy threads with gaps (256, tiles) */
const juteGrain = () =>
	drawField((x, y) => {
		const k = (2 * Math.PI * 16) / 256;
		// threads that wander and swell into slubs, with uneven open holes
		const wx = x + 4 * (fbm(x, y, 256, 8, 2, 0.5, 592) - 0.5);
		const wy = y + 4 * (fbm(x, y, 256, 8, 2, 0.5, 593) - 0.5);
		const [sx, sy] = [Math.abs(Math.sin(wx * k)), Math.abs(Math.sin(wy * k))];
		const over = (Math.floor((x * 16) / 256) + Math.floor((y * 16) / 256)) % 2 === 0;
		const slub = over ? fbm(x * 0.5, y, 128, 8, 2, 0.5, 594) : fbm(y * 0.5, x, 128, 8, 2, 0.5, 595);
		// both threads show everywhere; the one on top only a little stronger
		const thread = Math.max(over ? sy : 0.6 * sy, over ? 0.6 * sx : sx) * (0.65 + 0.6 * slub);
		const hair = fbm(x, y, 256, 64, 2, 0.5, 591);
		const gap = smooth(0.06, 0.18 + 0.1 * slub, Math.min(sx, sy));
		return clamp01((0.2 + 0.8 * levels(thread, 0.1, 0.9)) * (0.75 + 0.35 * hair) * (0.3 + 0.7 * gap));
	}, 256);

/** a gesso panel: brushed gesso, with ridges from the wide brush (256, tiles) */
const gessoGrain = () =>
	drawField((x, y) => {
		const t = x + y + 30 * (value(x, y, 256, 3, 601) - 0.5);
		const ridges = 0.5 + 0.5 * Math.sin((t / 256) * Math.PI * 2 * 36 + 6 * value(x, y, 256, 16, 602));
		const pits = worley(x, y, 256, 48, 603);
		return clamp01(0.35 + 0.45 * ridges + 0.3 * levels(pits, 0.05, 0.4) - 0.1);
	}, 256);

// ---- brushes ----

function oil(slug: string, name: string, description: string, o: Partial<Spec> & { size: number }, tex: Tex = {}): BrushDef {
	return brush({
		pack: P,
		slug,
		name,
		description,
		hardness: 0.9,
		opacity: 1,
		opacityPressure: 0.35,
		sizePressure: 0.3,
		spacing: o.size > 20 ? 3.5 : 5,
		...o,
		...(Object.keys(tex).length ? { texture: tex } : {})
	});
}

const O = (s: string) => `${P}-${s}`;
const FOLLOW = { follow: true, angle: 0, spacing: 7 } as const;
const LINEN = { grain: O('linen'), grainScale: 0.6, grainStrength: 0.35 };
/** a blender: picks up and drags the wet paint (kept small: smudging costs) */
const blend = (smudge: number, length: number) => ({ smudge, set: { smudge_length: [length] as [number] } });

const pics: [string, string, 'tip' | 'grain', number, () => Uint8Array][] = [
	['filbert', 'Hog filbert', 'tip', 96, filbertTip],
	['worn', 'Worn filbert', 'tip', 96, wornTip],
	['flat', 'Hog flat', 'tip', 96, flatTip],
	['egbert', 'Long filbert', 'tip', 96, egbertTip],
	['fan', 'Bristle fan', 'tip', 112, fanTip],
	['knife', 'Trowel knife', 'tip', 128, knifeTip],
	['impasto', 'Impasto load', 'tip', 96, impastoTip],
	['scumble', 'Dry scumble', 'tip', 96, scumbleTip],
	['linen', 'Fine linen', 'grain', 256, linenGrain],
	['jute', 'Jute canvas', 'grain', 256, juteGrain],
	['gesso', 'Gesso panel', 'grain', 256, gessoGrain]
];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Oil & Impasto',
		description:
			'Oil painting from underpainting to highlights: hog-bristle filberts, flats and fans, painting knives, thick impasto, glazes, scumbles, blenders and canvas textures.',
		textures: pics.map(([id, name, kind, size, draw]) => ({ id: O(id), name: `Oil & impasto ${name.toLowerCase()}`, kind, size, draw })),
		brushes: [
			// ---- bristle brushes ----
			oil('hog-filbert', 'Hog filbert oil', 'The workhorse oil brush: a stiff hog filbert leaving grooved, rounded strokes on linen.',
				{ size: 12, ...FOLLOW, sizePressure: 0.5, opacityPressure: 0.6 }, { ...LINEN, grainStrength: 0.55, tip: O('filbert') }),
			oil('worn-filbert', 'Worn filbert oil', 'An old, splayed filbert: ragged, broken edges for foliage, hair and loose backgrounds.',
				{ size: 13, ...FOLLOW, sizePressure: 0.3, opacityPressure: 0.5 }, { ...LINEN, tip: O('worn') }),
			oil('hog-flat', 'Hog flat oil', 'A long hog flat: square-ended blocks of colour with a dragged, bristly trailing edge.',
				{ size: 13, ...FOLLOW, followFull: true, sizePressure: 0.15, opacity: 0.9, opacityPressure: 0.5 }, { ...LINEN, grainScale: 1, grainStrength: 0.6, tip: O('flat') }),
			oil('bright', 'Bright oil brush', 'A short, stiff bright held at one angle: chunky, sculpted strokes, thick or thin by direction.',
				{ size: 11, ratio: 2.8, angle: 35, hardness: 0.95, sizePressure: 0.2 },
				{ ...LINEN, tip: 'pic-kr-tip-oil' }),
			oil('hog-round', 'Hog round oil', 'A round hog brush: streaky, bristle-marked strokes that swell with pressure.',
				{ size: 9, ...FOLLOW, spacing: 5, sizePressure: 0.8, hardness: 0.92 }, { ...LINEN, tip: 'pic-kr-tip-chisel' }),
			oil('sable-round', 'Sable oil round', 'A soft sable round for smooth, fluid oil strokes and refined details, with no bristle marks.',
				{ size: 6, sizePressure: 0.6, hardness: 0.4, opacity: 0.9, opacityPressure: 0.4, smoothing: 1.5 }, { ...LINEN, grainStrength: 0.3 }),
			oil('rigger', 'Oil rigger', 'A long liner with thinned oil: fine, steady lines for rigging, branches and signatures.',
				{ size: 2.4, sizePressure: 1, hardness: 0.75, opacity: 0.8, opacityPressure: 0.2, smoothing: 2.2 }, { ...LINEN, grainStrength: 0.6 }),
			oil('egbert', 'Egbert long filbert', 'A long-haired filbert: soft, sweeping, tapering strokes with gentle bristle tracks.',
				{ size: 12, ...FOLLOW, sizePressure: 0.9, opacityPressure: 0.3 }, { ...LINEN, tip: O('egbert') }),
			oil('fan', 'Oil fan brush', 'A hog fan tapped or flicked: grasses, tree texture and hair in separate tines.',
				{ size: 14, ...FOLLOW, followFull: true, spacing: 1.6, sizePressure: 0.2, opacityPressure: 0.3 }, { ...LINEN, tip: O('fan') }),

			oil('rake', 'Oil rake brush', 'A comb-like rake brush: a bundle of fine parallel lines in one stroke, for hair, fur and grass.',
				{ size: 11, ...FOLLOW, spacing: 5, sizePressure: 0.4, opacityPressure: 0.3 }, { tip: 'pic-kr-tip-rake-dense' }),
			oil('highlight', 'Impasto highlight', 'A short, thick touch of light paint that thins as you pull away: catchlights and sparkles.',
				{ size: 7, ...FOLLOW, spacing: 4, sizePressure: 0.4, opacityPressure: 0.1,
					set: { radius_logarithmic: [Math.log(7), { stroke: [[0, 0.15], [1, -1.4]], pressure: [[0, -0.4], [1, 0.1]] }], stroke_duration_logarithmic: [3.6] } },
				{ tip: O('impasto') }),

			// ---- knives ----
			oil('trowel-knife', 'Trowel painting knife', 'A diamond painting knife laying thick paint flat: sharp-edged, skipping slabs of colour.',
				{ size: 15, ratio: 1.02, angle: 55, sizePressure: 0.2, opacityPressure: 0.2, spacing: 5 },
				{ tip: O('knife'), grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.3 }),
			oil('knife-scrape', 'Knife scrape oil', 'Paint scraped thin with a knife: a translucent film that leaves the canvas weave standing out.',
				{ size: 16, ratio: 4.5, angle: 70, hardness: 1, opacity: 0.75, sizePressure: 0.1, opacityPressure: 0.3 },
				{ grain: O('jute'), grainScale: 0.6, grainStrength: 0.6 }),
			oil('knife-edge', 'Oil knife-edge line', 'The knife’s edge pressed into wet paint: crisp, straight lines that thin out at the ends.',
				{ size: 12, ratio: 6, follow: true, angle: 0, hardness: 1, sizePressure: 0.8, opacityPressure: 0.1, smoothing: 2 },
				{ grain: O('linen'), grainScale: 1, grainStrength: 0.2 }),
			oil('knife-dabs', 'Knife dab texture', 'Quick touches with the knife tip, each at its own angle: broken blocks for rock, bark and walls.',
				{ size: 11, spacing: 0.7, spin: true, scatter: 0.4, sizeRandom: 0.3, opacityPressure: 0.2, jitter: { light: 0.12 } },
				{ tip: 'pic-kr-tip-square' }),

			// ---- impasto ----
			oil('thick-impasto', 'Thick impasto', 'Paint straight from the tube: heavy ridged strokes with raised edges catching the light.',
				{ size: 14, ...FOLLOW, sizePressure: 0.1, opacityPressure: 0, jitter: { light: 0.22 } }, { tip: O('impasto'), dual: 'pic-kr-tip-oil', dualSize: 1.1, dualScatter: 0.1, dualCount: 1 }),
			oil('impasto-ridges', 'Ridged impasto', 'A loaded flat pulled through thick paint: deep bristle furrows the whole length of the stroke.',
				{ size: 14, ...FOLLOW, sizePressure: 0.15 },
				{ tip: O('flat'), dual: 'pic-kr-tip-rake-dense', dualSize: 1, dualScatter: 0.05, dualCount: 1, grain: O('linen'), grainScale: 1, grainStrength: 0.15 }),
			oil('buttery-dabs', 'Buttery impasto dabs', 'Short, fat, buttery dabs side by side, each a touch different: impressionist light on water and leaves.',
				{ size: 10, ...FOLLOW, spacing: 1.1, scatter: 0.35, sizeRandom: 0.25, jitter: { light: 0.2, sat: 0.15, hue: 0.1 } },
				{ tip: O('impasto') }),
			oil('alla-prima', 'Alla prima loaded brush', 'Wet-into-wet: a loaded filbert that mixes with the paint already on the canvas as it goes.',
				{ size: 11, ...FOLLOW, spacing: 2, sizePressure: 0.4, ...blend(0.35, 0.8) }, { ...LINEN, tip: O('filbert') }),

			// ---- glazing and scumbling ----
			oil('glaze', 'Oil glaze', 'Transparent colour thinned with medium: a smooth, jewel-like veil over dry paint.',
				{ size: 16, opacity: 0.3, hardness: 0.7, ratio: 2, follow: true, angle: 90, sizePressure: 0.1, opacityPressure: 0.2, spacing: 4 }, { ...LINEN, grainStrength: 0.6 }),
			oil('linseed-glaze', 'Linseed glaze flat', 'A soft flat laying a glaze in parallel bands: transparent, with faint brush tracks.',
				{ size: 14, ...FOLLOW, opacity: 0.3, sizePressure: 0.1, opacityPressure: 0.2 }, { ...LINEN, tip: O('egbert') }),
			oil('velatura', 'Milky veil glaze', 'A semi-opaque, milky layer: softens and cools what is under it without hiding it.',
				{ size: 16, opacity: 0.5, hardness: 0.7, sizePressure: 0.2, opacityPressure: 0.4, spacing: 4 },
				{ grain: O('gesso'), grainScale: 1, grainStrength: 0.65 }),
			oil('scumble', 'Oil scumble', 'Dry, opaque paint scrubbed thinly over a darker layer: broken, hazy light.',
				{ size: 14, spacing: 1.6, spin: true, scatter: 0.3, opacity: 0.85, opacityPressure: 0.5, sizePressure: 0.2 },
				{ tip: O('scumble'), grain: 'pic-kr-rough-canvas', grainScale: 1, grainStrength: 0.4 }),
			oil('dry-brush', 'Dry-brush oil', 'A stiff brush with almost no paint dragged over rough canvas: only the high threads take colour.',
				{ size: 13, sizePressure: 0.2, opacityPressure: 0.5, ...FOLLOW, spacing: 5 },
				{ tip: 'pic-kr-tip-rake', grain: 'pic-kr-rough-canvas', grainScale: 1, grainStrength: 0.9 }),
			oil('broken-colour', 'Broken colour oil', 'Separate touches of slightly different colour that mix in the eye: shimmering light.',
				{ size: 7, spacing: 0.9, scatter: 1, ratio: 1.8, follow: true, angle: 0, sizeRandom: 0.3, opacityPressure: 0.1, jitter: { hue: 0.5, light: 0.3, sat: 0.3 } },
				{ tip: 'pic-kr-tip-oil' }),

			// ---- blenders ----
			oil('soft-blender', 'Soft oil blender', 'A soft round with a little paint in it: melts wet colours together while adding a touch of its own.',
				{ size: 10, hardness: 0.4, spacing: 2, opacityPressure: 0.3, sizePressure: 0.2, ...blend(0.5, 0.6) }),
			oil('foliage-dabber', 'Oil foliage dabber', 'A worn filbert dabbed and twisted: clumps of broken strokes for leaves, bushes and hedgerows.',
				{ size: 11, spacing: 0.7, spin: true, scatter: 0.6, sizeRandom: 0.3, opacityPressure: 0.2, jitter: { light: 0.15, hue: 0.15 } },
				{ tip: O('worn') }),
			oil('bristle-blender', 'Bristle blender oil', 'A stiff, clean bristle dragged through wet paint: blends while leaving streaky bristle tracks.',
				{ size: 10, ...FOLLOW, spacing: 2, opacityPressure: 0.2, ...blend(0.9, 0.5) }, { tip: 'pic-kr-tip-rake-dense' }),
			oil('knife-blend', 'Knife blend oil', 'The flat of a clean knife pulled across wet paint: a hard-edged, smeared transition.',
				{ size: 11, ratio: 4, angle: 50, hardness: 1, spacing: 2, opacityPressure: 0.1, ...blend(0.95, 0.15) }),

			// ---- canvases and grounds ----
			oil('linen-texture', 'Linen texture brush', 'A soft, broad brush that brings out a fine linen weave: for grounds and textured backgrounds.',
				{ base: 'soft', size: 24, opacity: 0.85, spacing: 3.2 }, { grain: O('linen'), grainScale: 0.6, grainStrength: 0.6 }),
			oil('jute-texture', 'Jute canvas texture', 'Coarse jute sacking under the paint: chunky threads and open holes.',
				{ base: 'soft', size: 24, opacity: 0.9, spacing: 3.2 }, { grain: O('jute'), grainScale: 0.6, grainStrength: 0.6 }),
			oil('gesso-texture', 'Gesso panel texture', 'A panel brushed with gesso: diagonal brush ridges and tiny pits show through the paint.',
				{ size: 18, ratio: 3, follow: true, angle: 90, hardness: 0.6, opacity: 0.9, sizePressure: 0.1, opacityPressure: 0.3, spacing: 4 },
				{ grain: O('gesso'), grainScale: 1.3, grainStrength: 0.85 }),
			oil('rough-canvas', 'Rough canvas drag', 'Paint dragged lightly over coarse, primed canvas: the heavy weave breaks up every stroke.',
				{ size: 16, opacity: 1, hardness: 0.8, sizePressure: 0.1, opacityPressure: 0.6, spacing: 4 },
				{ grain: 'pic-kr-rough-canvas', grainScale: 1.6, grainStrength: 0.95 }),
			oil('underpainting', 'Turpentine underpainting', 'Paint thinned to a wash with solvent: quick, pale, streaky blocking-in on a toned ground.',
				{ size: 16, opacity: 0.55, hardness: 0.45, sizePressure: 0.2, opacityPressure: 0.3, ratio: 2.2, follow: true, angle: 90, spacing: 4 },
				{ grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.55 }),
			oil('sketch-liner', 'Oil sketch liner', 'A thin, soft line of diluted paint for drawing the composition onto the canvas.',
				{ size: 3, sizePressure: 0.7, hardness: 0.6, opacity: 0.75, opacityPressure: 0.3, smoothing: 1.6 },
				{ grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.45 }),
			oil('pointillist', 'Pointillist oil dots', 'Round dots of pure colour placed side by side, as in pointillism.',
				{ size: 3.5, spacing: 0.6, scatter: 1.2, sizePressure: 0.2, opacityPressure: 0, jitter: { hue: 0.6, light: 0.15 },
					hardness: 0.95, set: { radius_logarithmic: [Math.log(3.5), { random: [[0, -0.25], [1, 0.15]] }], opaque_linearize: [0] } })
		]
	}
];
