/**
 * Gouache & Acrylic: opaque, matte paint that covers what is under it. Gouache rounds,
 * filberts and flats, dry brush and scumble, sponges, palette knives, light impasto,
 * blenders, and paint markers. Tips and grains are drawn from maths here.
 */
import { brush, type BrushDef, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, rng, smooth } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'gouache-acrylic';

type Tex = NonNullable<Spec['texture']>;

// ---- pictures ----

const tip = (size: number, f: (u: number, v: number) => number) =>
	drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size);

/** bristle streaks along the stroke (left–right), varying across it */
const streaks = (v: number, seed: number, n = 40) => value(4, (v + 1) * 48, 96, n, seed);

/** a filbert: a flat with a rounded end, wide across the stroke */
const filbertTip = () =>
	tip(96, (u, v) => {
		const r = Math.hypot(u / 0.46, v / 0.9);
		const body = smooth(1, 0.85, Math.max(r, Math.abs(v) / 0.9));
		return body * (0.7 + 0.3 * streaks(v, 401));
	});

/** a bright flat: square-cornered, crisp, bristle-marked */
const flatTip = () =>
	tip(96, (u, v) => {
		const body = smooth(0.42, 0.3, Math.abs(u)) * smooth(0.9, 0.84, Math.abs(v));
		return body * (0.75 + 0.25 * streaks(v, 411, 28));
	});

/** a side-loaded angle shader: paint on one corner, fading to clear water across the stroke */
const shaderTip = () =>
	tip(96, (u, v) => {
		const slant = u + (v + 0.9) * 0.25;
		const body = smooth(0.4, 0.3, Math.abs(slant)) * smooth(0.9, 0.84, Math.abs(v));
		return body * (0.08 + 0.92 * smooth(0.85, -0.7, v)) * (0.85 + 0.15 * streaks(v, 405, 28));
	});

/** a scumble: broken patches of paint */
const scumbleTip = () =>
	tip(96, (u, v) => {
		const body = smooth(0.92, 0.6, Math.hypot(u, v));
		const n = fbm((u + 1) * 48, (v + 1) * 48, 96, 6, 3, 0.55, 421);
		return body * levels(n, 0.42, 0.6);
	});

/** a kitchen sponge: square-ish with open cells */
const spongeTip = () =>
	tip(96, (u, v) => {
		// a torn, rounded lump of sponge with open cells big and small
		const a = Math.atan2(v, u);
		const edge = 1 + 0.07 * Math.sin(2 * a + 0.8) + 0.05 * Math.sin(3 * a + 2.1) + 0.04 * (fbm(((a + Math.PI) / (2 * Math.PI)) * 96, 5, 96, 12, 3, 0.5, 433) - 0.5) * 4;
		const body = smooth(0.9, 0.72, Math.hypot(u, v) / edge);
		const big = levels(worley((u + 1) * 48, (v + 1) * 48, 96, 5, 431), 0.14, 0.34);
		const small = levels(worley((u + 1) * 48, (v + 1) * 48, 96, 11, 432), 0.12, 0.34);
		const n = fbm((u + 1) * 48, (v + 1) * 48, 96, 6, 3, 0.5, 434);
		return body * Math.min(big, small) * (0.75 + 0.4 * n);
	});

/** a palette knife smear: long, flat, with a ridge where paint piles at the edges */
const knifeTip = () =>
	tip(128, (u, v) => {
		const body = smooth(0.95, 0.88, Math.abs(v)) * smooth(0.22, 0.17, Math.abs(u));
		const ridge = 0.75 + 0.25 * smooth(0.7, 0.9, Math.abs(v));
		const drag = 0.85 + 0.15 * value(8, (v + 1) * 64, 128, 64, 441);
		const skip = levels(value((u + 1) * 64, (v + 1) * 64, 128, 10, 442), 0.15, 0.35);
		return body * ridge * drag * (0.6 + 0.4 * skip);
	});

/** a stencil brush: a dense round of bristle-end dots */
const stencilTip = () => {
	const r = rng(451);
	const dots = Array.from({ length: 70 }, () => {
		const a = r() * Math.PI * 2;
		const d = Math.sqrt(r()) * 0.82;
		return [Math.cos(a) * d, Math.sin(a) * d, 0.035 + r() * 0.04];
	});
	return tip(96, (u, v) => {
		let m = 0;
		for (const [x, y, s] of dots) m = Math.max(m, smooth(s, s * 0.5, Math.hypot(u - x, v - y)));
		return m;
	});
};

/** an impasto dab: thick paint with bristle ridges and a heavy rim */
const impastoTip = () =>
	tip(96, (u, v) => {
		const r = Math.hypot(u / 0.5, v / 0.9);
		const body = smooth(1, 0.88, r);
		const ridges = 0.55 + 0.45 * Math.abs(Math.sin((v + 0.13 * value(8, (v + 1) * 48, 96, 6, 461)) * 26));
		const rim = 0.7 + 0.3 * smooth(0.6, 0.95, r);
		return body * Math.max(ridges, 0.5) * rim;
	});

/** matte gouache paper: fine, even felt (256, tiles) */
const matteGrain = () =>
	drawField((x, y) => 0.55 + 0.45 * levels(fbm(x, y, 256, 64, 3, 0.55, 471) + 0.2 * white(x, y, 472), 0.3, 0.85), 256);

/** acrylic canvas board: a tight basket weave (256, tiles) */
const boardGrain = () =>
	drawField((x, y) => {
		const k = (2 * Math.PI * 24) / 256;
		const [sx, sy] = [Math.sin(x * k), Math.sin(y * k)];
		const over = (Math.floor((x * 24) / 256) + Math.floor((y * 24) / 256)) % 2 === 0;
		const thread = over ? Math.abs(sy) : Math.abs(sx);
		// a softer weave under a mottle of primer, so the basket pattern stays a hint
		const weave = levels(thread * (0.85 + 0.15 * white(x, y, 481)), 0.05, 0.9);
		const primer = fbm(x, y, 256, 8, 4, 0.55, 482);
		return clamp01(0.5 + 0.28 * weave + 0.45 * (primer - 0.5));
	}, 256);

/** a chalky, powdery surface (dried gouache) (256, tiles) */
const chalkGrain = () =>
	drawField((x, y) => {
		const n = fbm(x, y, 256, 32, 4, 0.6, 491);
		const w = worley(x, y, 256, 40, 492);
		return levels(0.7 * n + 0.5 * w, 0.25, 0.75);
	}, 256);

// ---- brushes ----

function paint(slug: string, name: string, description: string, o: Partial<Spec> & { size: number }, tex: Tex = {}): BrushDef {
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

const G = (s: string) => `${P}-${s}`;
const FOLLOW = { follow: true, angle: 0, spacing: 7 } as const;
const MATTE = { grain: G('matte'), grainScale: 1, grainStrength: 0.3 };
const BOARD = { grain: G('board'), grainScale: 1, grainStrength: 0.45 };

const pics: [string, string, 'tip' | 'grain', number, () => Uint8Array][] = [
	['filbert', 'Filbert', 'tip', 96, filbertTip],
	['flat', 'Bright flat', 'tip', 96, flatTip],
	['scumble', 'Scumble', 'tip', 96, scumbleTip],
	['shader', 'Side-loaded shader', 'tip', 96, shaderTip],
	['sponge', 'Kitchen sponge', 'tip', 96, spongeTip],
	['knife', 'Knife smear', 'tip', 128, knifeTip],
	['stencil', 'Stencil brush', 'tip', 96, stencilTip],
	['impasto', 'Impasto dab', 'tip', 96, impastoTip],
	['matte', 'Matte gouache paper', 'grain', 256, matteGrain],
	['board', 'Canvas board', 'grain', 256, boardGrain],
	['chalk', 'Dry gouache bloom', 'grain', 256, chalkGrain]
];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Gouache & Acrylic',
		description:
			'Opaque, matte paint: gouache and acrylic rounds, filberts and flats, dry brush, scumble, sponges, palette knives, light impasto and paint markers.',
		textures: pics.map(([id, name, kind, size, draw]) => ({ id: G(id), name: `Gouache & acrylic ${name.toLowerCase()}`, kind, size, draw })),
		brushes: [
			// ---- gouache ----
			paint('gouache-round', 'Gouache round', 'An opaque round full of creamy gouache: flat, even colour that hides what is under it.',
				{ size: 9, sizePressure: 0.7, hardness: 0.75, opacityPressure: 0.5 }, { grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.85 }),
			paint('gouache-filbert', 'Gouache filbert', 'A filbert held at one angle: soft-cornered, matte strokes, broad one way and narrow the other, for skin, petals and clouds.',
				{ size: 12, ratio: 1.02, angle: 70, spacing: 7, sizePressure: 0.85, opacityPressure: 0.5 }, { ...MATTE, tip: G('filbert') }),
			paint('gouache-bright', 'Gouache bright flat', 'A short, square flat held at one angle: crisp thick-and-thin blocks of colour with faint bristle marks.',
				{ size: 12, ratio: 1.02, angle: 20, sizePressure: 0.15, opacityPressure: 0.2, spacing: 7 }, { ...MATTE, tip: G('flat') }),
			paint('gouache-wide-flat', 'Wide gouache flat', 'A wide flat held at a slant: broad, flat poster bands with clean edges, thinner where you ease off.',
				{ size: 18, ratio: 4, angle: 135, hardness: 0.95, sizePressure: 0.1, opacityPressure: 0.6 }, { ...MATTE, grainStrength: 0.6 }),
			paint('gouache-dry', 'Gouache dry brush', 'Stiff gouache on a dry brush: dragged, broken colour that catches the paper.',
				{ size: 12, ...FOLLOW, sizePressure: 0.2 },
				{ tip: 'pic-kr-tip-rake-dense', grain: 'pic-acg-paper-6', grainScale: 1, grainStrength: 0.75 }),
			paint('gouache-scumble', 'Gouache scumble', 'A thin, broken layer scrubbed over dry paint: lets the colour below glow through.',
				{ size: 14, spacing: 1.6, spin: true, scatter: 0.25, opacity: 0.8, opacityPressure: 0.5 },
				{ tip: G('scumble'), grain: G('chalk'), grainScale: 1, grainStrength: 0.4 }),
			paint('gouache-liner', 'Gouache detail liner', 'A tiny pointed brush with opaque gouache: highlights, whiskers and lettering.',
				{ size: 2, sizePressure: 0.5, hardness: 0.95, opacityPressure: 0.1, smoothing: 2 }, { ...MATTE, grainStrength: 0.45 }),
			paint('poster-fill', 'Poster paint fill', 'Big, flat, fully opaque gouache with only the faintest matte paper texture: for flat illustration shapes.',
				{ size: 22, hardness: 0.97, sizePressure: 0, opacityPressure: 0 }, { ...MATTE, grainStrength: 0.4 }),
			paint('gouache-chalky', 'Chalky gouache', 'Gouache gone slightly dry and powdery: opaque in the middle, chalky at the edges.',
				{ size: 12, hardness: 0.7, sizePressure: 0.4, spin: true, spacing: 3, opacityPressure: 0.6 },
				{ tip: 'pic-kr-tip-chalk', grain: G('chalk'), grainScale: 1.2, grainStrength: 0.75 }),
			paint('gouache-layer', 'Gouache layering', 'Gouache thinned a little: semi-opaque strokes that build up colour as they cross.',
				{ size: 12, opacity: 0.6, hardness: 0.8, opacityPressure: 0.4, sizePressure: 0.4 }, { ...MATTE, grainStrength: 0.45 }),
			paint('gouache-dabs', 'Gouache dabs', 'Short, separate dabs of opaque colour that follow the stroke: impressionist foliage and water.',
				{ size: 9, ...FOLLOW, spacing: 0.7, scatter: 0.5, sizeRandom: 0.3, jitter: { light: 0.25, sat: 0.15 } },
				{ ...MATTE, tip: G('filbert') }),
			paint('gouache-streaky', 'Streaky gouache', 'Two colours half-mixed on the brush: streaks of lighter and darker paint in one stroke.',
				{ size: 12, ...FOLLOW, sizePressure: 0.2, jitter: { light: 0.18, sat: 0.2 }, spacing: 8 },
				{ ...MATTE, tip: G('filbert'), dual: 'pic-kr-tip-rake', dualSize: 1, dualScatter: 0.05, dualCount: 1 }),
			paint('gouache-soft', 'Soft-edged gouache', 'Opaque gouache blended wet into the paper: solid in the middle, fading at the sides.',
				{ size: 16, hardness: 0.3, opacity: 1, sizePressure: 0.2, opacityPressure: 0.3, spacing: 4 }, MATTE),

			// ---- acrylic ----
			paint('acrylic-flat', 'Acrylic wash-in flat', 'A wide synthetic flat with thinned acrylic: quick, semi-transparent blocking-in that shows the board weave.',
				{ size: 14, ratio: 3, follow: true, angle: 90, hardness: 0.6, opacity: 0.55, sizePressure: 0.15, opacityPressure: 0.3, spacing: 4 }, { ...BOARD, grainStrength: 0.6 }),
			paint('acrylic-filbert', 'Acrylic filbert', 'A filbert loaded with acrylic: rounded strokes with bristle tracks, over a canvas weave.',
				{ size: 13, ...FOLLOW, sizePressure: 0.25 },
				{ tip: G('filbert'), dual: 'pic-kr-tip-rake', dualSize: 0.9, dualScatter: 0.1, dualCount: 1, grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.35 }),
			paint('acrylic-round', 'Acrylic round', 'A round bristle with acrylic: firm, slightly streaky strokes on canvas.',
				{ size: 9, sizePressure: 0.6, hardness: 0.92 },
				{ tip: 'pic-kr-tip-bristles', grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.3 }),
			paint('acrylic-dry', 'Acrylic dry brush', 'Very little paint on a stiff brush over rough canvas: only the top of the weave takes colour.',
				{ size: 14, sizePressure: 0.15, opacityPressure: 0.5 },
				{ grain: 'pic-kr-rough-canvas', grainScale: 1, grainStrength: 0.9 }),
			paint('acrylic-scumble', 'Acrylic scumble', 'Light, circular scrubbing with a little paint: a hazy veil over the colour beneath.',
				{ size: 16, opacity: 0.75, spacing: 1.5, spin: true, scatter: 0.4, opacityPressure: 0.3, sizePressure: 0.1 },
				{ tip: 'pic-kr-tip-chalk', grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.4 }),
			paint('acrylic-sponge', 'Acrylic sponge stipple', 'A kitchen sponge dabbed with acrylic: open, cellular texture for foliage, rust and stone.',
				{ size: 16, spacing: 0.6, spin: true, scatter: 0.3, sizePressure: 0.1, opacityPressure: 0.2 },
				{ tip: G('sponge') }),
			paint('acrylic-knife', 'Acrylic palette knife', 'Paint spread with the flat of a knife: wide, flat smears with ridged edges and skips.',
				{ size: 16, ratio: 1.02, angle: 60, sizePressure: 0.1, opacityPressure: 0.2, spacing: 5 },
				{ tip: G('knife'), grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.25 }),
			paint('knife-edge', 'Knife-edge line', 'The edge of the knife pressed in: sharp, straight lines of paint for masts, grasses and highlights.',
				{ size: 8, ratio: 9, follow: true, angle: 0, hardness: 1, sizePressure: 0.4, opacityPressure: 0.1, smoothing: 1.5 },
				{ grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.2 }),
			paint('impasto-lite', 'Acrylic impasto-lite', 'Heavy-body acrylic laid on thick: dabs with bristle ridges and a raised rim.',
				{ size: 12, ...FOLLOW, spacing: 3.5, sizePressure: 0.3, jitter: { light: 0.06 } },
				{ tip: G('impasto'), grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.2 }),
			paint('heavy-body', 'Heavy-body ridges', 'A loaded bristle brush pulled through thick paint: deep parallel ridges along the stroke.',
				{ size: 14, ...FOLLOW, sizePressure: 0.15 },
				{ tip: G('filbert'), dual: 'pic-kr-tip-rake-dense', dualSize: 0.8, dualScatter: 0.05, dualCount: 1, grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.2 }),
			paint('acrylic-glaze', 'Acrylic glaze', 'Acrylic thinned with glazing medium: a clear, even tint that keeps the canvas texture.',
				{ size: 18, opacity: 0.35, hardness: 0.6, opacityPressure: 0.2, sizePressure: 0.1, spacing: 4 },
				{ grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.4 }),
			paint('fluid-acrylic', 'Fluid acrylic', 'Runny, ink-like acrylic: smooth, slightly see-through strokes that flow off the brush.',
				{ size: 10, opacity: 0.85, hardness: 0.7, sizePressure: 0.9, opacityPressure: 0.2, smoothing: 1.5 }),
			paint('angled-shader', 'Side-loaded angle shader', 'An angled flat loaded on one corner: strong colour on one side of the stroke fading to nothing on the other.',
				{ size: 13, ...FOLLOW, followFull: true, sizePressure: 0.2, opacityPressure: 0.3 }, { ...BOARD, grainStrength: 0.25, tip: G('shader') }),
			paint('stencil-stipple', 'Stencil stipple brush', 'A stubby stencil brush pounced up and down: a dense field of tiny dots.',
				{ size: 12, spacing: 0.9, spin: true, scatter: 0.3, sizePressure: 0.1, opacityPressure: 0.2 },
				{ tip: G('stencil') }),
			paint('acrylic-liner', 'Acrylic script liner', 'A long-haired script liner with fluid acrylic: long, even lines and curls that dry with a darker rim.',
				{ size: 3, sizePressure: 0.25, hardness: 0.9, opacity: 0.75, opacityPressure: 0.6, smoothing: 2.4 }, { ...BOARD, grainStrength: 0.65, wash: { edge: 0.6, bleed: 0, granulation: 0 } }),
			paint('acrylic-fan', 'Acrylic fan brush', 'A fan brush tapped or dragged: grass, fur and tree texture with separate tines.',
				{ size: 14, ...FOLLOW, spacing: 4, sizePressure: 0.6, opacityPressure: 0.5, sizeRandom: 0.15 },
				{ tip: 'pic-kr-tip-rake-dense', grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.2 }),

			// ---- blenders ----
			paint('acrylic-blend', 'Acrylic wet blender', 'Pulls wet acrylic into its neighbour while adding a little of the brush colour.',
				{ size: 10, smudge: 0.6, spacing: 2, hardness: 0.7, opacityPressure: 0.3, set: { smudge_length: [0.6] } },
				{ tip: 'pic-kr-tip-bristles' }),
			paint('gouache-rewet', 'Gouache re-wet blend', 'A damp brush that re-wets dried gouache and drags it, softening edges with a chalky trail.',
				{ size: 10, smudge: 0.8, spacing: 2, hardness: 0.5, opacityPressure: 0.3, set: { smudge_length: [0.3] } },
				{ grain: G('chalk'), grainScale: 1, grainStrength: 0.5 }),

			// ---- paint markers ----
			paint('marker-fine', 'Paint marker fine', 'A fine chisel paint-marker tip: completely opaque lines, thick or thin by direction, that write over any colour.',
				{ size: 4, sizePressure: 0, opacityPressure: 0, hardness: 0.97, smoothing: 1.8, spacing: 4, ratio: 3, angle: 120 },
				{ ...MATTE, grainStrength: 0.35 }),
			paint('marker-chisel', 'Paint marker chisel', 'A broad chisel paint marker: flat opaque bands, thick or thin by direction.',
				{ size: 9, ratio: 3, angle: -25, hardness: 0.97, sizePressure: 0, opacityPressure: 0, smoothing: 1.2, spacing: 4 }, { ...MATTE, grainStrength: 0.35 }),
			paint('marker-dots', 'Paint marker dots', 'Dots pressed down with a round paint marker: neat opaque spots for patterns and pointillism.',
				{ size: 4, spacing: 0.4, hardness: 0.97, sizePressure: 0.4, opacityPressure: 0 }),
			paint('marker-drag', 'Dry paint marker', 'A paint marker running low: opaque at the start of a stroke, then streaky and skipping.',
				{ size: 6, ...FOLLOW, ratio: 1.02, sizePressure: 0, opacityPressure: 0, smoothing: 1,
					set: { opaque: [1, { stroke: [[0, 0], [0.35, 0], [1, -0.45]] }], stroke_duration_logarithmic: [5.2] } },
				{ tip: 'pic-kr-tip-rake-dense', grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.6 })
		]
	}
];
