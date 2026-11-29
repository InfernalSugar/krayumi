/**
 * Hatching and stipple: hand-drawn hatching grains at several angles and spacings,
 * cross-hatching, wavy and engraved lines, stipple grains, stippling and pointillist
 * brushes, and contour hatching from line tips that turn with the stroke.
 */
import { brush, type PackDef, type Spec, type TextureDef } from '../recipes.ts';
import { all, clamp01, disc, drawField, drawShape, rng, segDist, turn, type Inside } from '../raster.ts';
import { fbm, white } from '../noise.ts';

const P = 'hatching-stipple';
const textures: TextureDef[] = [];
const N = 256;

function grain(slug: string, name: string, f: (x: number, y: number) => number) {
	const id = `${P}-${slug}`;
	textures.push({ id, name: `${name} (hatching)`, kind: 'grain', size: N, draw: () => drawField(f, N) });
	return id;
}

function tip(slug: string, name: string, inside: Inside, size = 128) {
	const id = `${P}-${slug}`;
	textures.push({ id, name: `${name} (hatching)`, kind: 'tip', size, draw: () => drawShape(inside, size) });
	return id;
}

const edge = (d: number, r: number) => clamp01(r - d + 0.5);
const frac = (v: number) => v - Math.floor(v);
const gcd = (a: number, b: number): number => (b === 0 ? Math.abs(a) : gcd(b, a % b));

interface HatchOpts {
	/** px of sideways wobble */
	wobble?: number;
	/** 0–1: how much each line's thickness swells and thins along it */
	swell?: number;
	/** 0–1: share of each line broken into gaps */
	breaks?: number;
	/** each line gets its own strength 0.15–1 (lines appear as paint builds up) */
	graded?: boolean;
	seed?: number;
}

/**
 * Hand-drawn hatching: lines across the normal (p, q) (whole numbers), one every
 * k/|(p, q)| px, `w` px thick; repeats every N px.
 */
function hatch(p: number, q: number, k: number, w: number, o: HatchOpts = {}) {
	const { wobble = 0.8, swell = 0.4, breaks = 0.06, graded = false, seed = 1 } = o;
	const sp = k / Math.hypot(p, q);
	// how many different lines the tile holds (so each line's own randomness repeats too)
	const lines = gcd((p * N) / k, (q * N) / k);
	return (x: number, y: number) => {
		const wob = (fbm(x, y, N, 8, 2, 0.5, seed) - 0.5) * 2 * wobble;
		const t = (p * (x + 0.5) + q * (y + 0.5)) / k + wob / sp;
		const i = Math.floor(t + 0.5);
		const li = ((i % lines) + lines) % lines;
		const f = frac(t);
		const d = Math.min(f, 1 - f) * sp;
		const th = (w / 2) * (1 - swell + swell * 2 * fbm(x, y, N, 16, 2, 0.5, seed + 3 + li));
		const gap = breaks > 0 && fbm(x, y, N, 16, 2, 0.5, seed + 50 + li) < 0.5 + (breaks - 0.5) * 0.45 ? 0 : 1;
		const strength = graded ? 0.15 + 0.85 * white(li, 0, seed + 99) : 1;
		return edge(d, th) * gap * strength;
	};
}

const max =
	(...fs: ((x: number, y: number) => number)[]) =>
	(x: number, y: number) =>
		Math.max(...fs.map((f) => f(x, y)));

/** marks (dots, short strokes) that wrap round the tile */
function marks(slug: string, name: string, paint: (dot: Dot, seg: Seg) => void) {
	const id = `${P}-${slug}`;
	textures.push({
		id,
		name: `${name} (hatching)`,
		kind: 'grain',
		size: N,
		draw: () => {
			const a = new Float32Array(N * N);
			const put = (x: number, y: number, v: number) => {
				const i = (((y % N) + N) % N) * N + (((x % N) + N) % N);
				if (v > a[i]) a[i] = v;
			};
			const dot: Dot = (cx, cy, r, v = 1) => {
				const R = Math.ceil(r + 2);
				for (let y = Math.floor(cy - R); y <= cy + R; y++)
					for (let x = Math.floor(cx - R); x <= cx + R; x++)
						put(x, y, v * edge(Math.hypot(x + 0.5 - cx, y + 0.5 - cy), r));
			};
			const seg: Seg = (ax, ay, bx, by, w, v = 1) => {
				const R = Math.ceil(w + 2);
				for (let y = Math.floor(Math.min(ay, by) - R); y <= Math.max(ay, by) + R; y++)
					for (let x = Math.floor(Math.min(ax, bx) - R); x <= Math.max(ax, bx) + R; x++)
						put(x, y, v * edge(segDist(x + 0.5, y + 0.5, ax, ay, bx, by), w));
			};
			paint(dot, seg);
			return Uint8Array.from(a, (v) => Math.round(clamp01(v) * 255));
		}
	});
	return id;
}
type Dot = (cx: number, cy: number, r: number, v?: number) => void;
type Seg = (ax: number, ay: number, bx: number, by: number, w: number, v?: number) => void;

// ---- grains ----

const G = {
	h45: grain('hatch-45', 'Fine 45° hatching', hatch(1, 1, 8, 1.4)),
	h45wide: grain('hatch-45-wide', 'Wide 45° hatching', hatch(1, 1, 16, 2.2, { wobble: 1.4, seed: 5 })),
	h135: grain('hatch-135', '135° hatching', hatch(1, -1, 8, 1.5, { seed: 7 })),
	h0: grain('hatch-level', 'Level hatching', hatch(0, 1, 6, 1.4, { seed: 9 })),
	h90: grain('hatch-upright', 'Upright hatching', hatch(1, 0, 6, 1.4, { seed: 11 })),
	hSteep: grain('hatch-steep', 'Steep hatching', hatch(2, 1, 16, 1.4, { seed: 13 })),
	cross45: grain('cross-45', 'Diagonal cross-hatching', max(hatch(1, 1, 8, 1.3, { seed: 15 }), hatch(1, -1, 8, 1.3, { seed: 17 }))),
	crossSq: grain('cross-square', 'Square cross-hatching', max(hatch(0, 1, 8, 1.3, { seed: 19 }), hatch(1, 0, 8, 1.3, { seed: 21 }))),
	triple: grain(
		'cross-triple',
		'Triple cross-hatching',
		max(hatch(1, 1, 8, 1.2, { seed: 23 }), hatch(1, -1, 8, 1.2, { seed: 25 }), hatch(0, 1, 8, 1.2, { seed: 27 }))
	),
	quad: grain(
		'cross-dense',
		'Dense cross-hatching',
		max(
			hatch(1, 1, 6, 1.2, { seed: 29 }),
			hatch(1, -1, 6, 1.2, { seed: 31 }),
			hatch(0, 1, 6, 1.1, { seed: 33 }),
			hatch(1, 0, 6, 1.1, { seed: 35 })
		)
	),
	wavy: grain('hatch-wavy', 'Wavy hatching', (x, y) => {
		const yy = y + 3 * Math.sin((x / N) * Math.PI * 2 * 6) + 2 * Math.sin((x / N) * Math.PI * 2 * 14);
		return hatch(0, 1, 8, 1.6, { seed: 37 })(x, yy);
	}),
	loose: marks('hatch-loose', 'Loose hatch strokes', (_dot, seg) => {
		// clumps of short parallel strokes, each clump its own slant
		const r = rng(41);
		for (let c = 0; c < 70; c++) {
			const [cx, cy] = [r() * N, r() * N];
			const a = -0.9 + (r() - 0.5) * 0.7;
			const [ux, uy] = [Math.cos(a), Math.sin(a)];
			const len = 10 + r() * 10;
			for (let i = 0; i < 6; i++) {
				const off = (i - 3) * 4 + (r() - 0.5);
				const [mx, my] = [cx - uy * off, cy + ux * off];
				const l = len * (0.7 + r() * 0.5);
				seg(mx - ux * l, my - uy * l, mx + ux * l, my + uy * l, 0.6 + r() * 0.4, 0.8 + r() * 0.2);
			}
		}
	}),
	graded: grain('hatch-graded', 'Build-up hatching', hatch(1, 1, 6, 1.4, { graded: true, seed: 43 })),
	gradedCross: grain(
		'cross-graded',
		'Build-up cross-hatching',
		max(hatch(1, 1, 7, 1.3, { graded: true, seed: 45 }), (x, y) => 0.45 * hatch(1, -1, 7, 1.3, { graded: true, seed: 47 })(x, y))
	),
	engrave: grain('engraving', 'Engraving lines', hatch(0, 1, 5, 2.6, { wobble: 0, swell: 0.85, breaks: 0, seed: 49 })),
	engraveWave: grain('engraving-wave', 'Engraved waves', (x, y) => {
		const yy = y + 10 * (fbm(x, y, N, 2, 2, 0.5, 51) - 0.5) * 2;
		return hatch(0, 1, 5, 2.4, { wobble: 0, swell: 0.8, breaks: 0, seed: 53 })(x, yy);
	}),
	engraveCross: grain(
		'engraving-cross',
		'Engraved cross lines',
		max(
			hatch(0, 1, 5, 2.2, { wobble: 0, swell: 0.85, breaks: 0, seed: 55 }),
			hatch(1, 2, 16, 1.6, { wobble: 0, swell: 0.85, breaks: 0, seed: 57 })
		)
	),
	stippleFine: marks('stipple-fine', 'Fine stipple', (dot) => {
		const r = rng(61);
		for (let i = 0; i < 3200; i++) dot(r() * N, r() * N, 0.7 + r() * 0.3);
	}),
	stippleCoarse: marks('stipple-coarse', 'Coarse stipple', (dot) => {
		const r = rng(67);
		for (let i = 0; i < 650; i++) dot(r() * N, r() * N, 1.6 + r() * 0.6);
	}),
	stippleGraded: marks('stipple-graded', 'Build-up stipple', (dot) => {
		const r = rng(71);
		for (let i = 0; i < 2600; i++) dot(r() * N, r() * N, 0.9 + r() * 0.4, 0.12 + r() * 0.88);
	}),
	stippleMixed: marks('stipple-mixed', 'Mixed stipple', (dot) => {
		const r = rng(73);
		for (let i = 0; i < 1400; i++) dot(r() * N, r() * N, 0.5 + r() ** 4 * 3);
	})
};

// ---- tips for contour hatching (left–right runs along the stroke) ----

const T = {
	comb3: tip('comb-3', 'Three-line comb', (u, v) => [-0.55, 0, 0.55].some((c) => Math.abs(v - c) < 0.06) && Math.abs(u) < 0.4, 96),
	comb6: tip('comb-6', 'Six-line comb', (u, v) => {
		for (let i = 0; i < 6; i++) if (Math.abs(v - (-0.8 + i * 0.32)) < 0.045 && Math.abs(u) < 0.4) return true;
		return false;
	}),
	comb3b: tip('comb-3b', 'Spaced comb', (u, v) => {
		for (const c of [-0.6, 0, 0.6]) if (Math.abs(v - c) < 0.07 && Math.abs(u) < 0.4) return true;
		return false;
	}),
	combWave: tip('comb-wave', 'Wavy comb', (u, v) => {
		for (let i = 0; i < 4; i++) {
			const c = -0.66 + i * 0.44 + 0.08 * Math.sin(u * Math.PI * 1.5 + i);
			if (Math.abs(v - c) < 0.05 && Math.abs(u) < 0.4) return true;
		}
		return false;
	}),
	combSwell: tip('comb-swell', 'Engraver comb', (u, v) => {
		const ws = [0.03, 0.07, 0.11, 0.07, 0.03];
		for (let i = 0; i < 5; i++) if (Math.abs(v - (-0.72 + i * 0.36)) < ws[i] && Math.abs(u) < 0.4) return true;
		return false;
	}),
	tick: tip('tick', 'Hatch tick', (u, v) => Math.abs(u) < 0.06 && Math.abs(v) < 0.92),
	slant: tip('slant-tick', 'Slanted tick', turn((u, v) => Math.abs(u) < 0.06 && Math.abs(v) < 0.92, 0.6)),
	cross: tip('cross-tick', 'Cross tick', (u, v) => {
		const a = turn((x, y) => Math.abs(x) < 0.05 && Math.abs(y) < 0.9, 0.5);
		const b = turn((x, y) => Math.abs(x) < 0.05 && Math.abs(y) < 0.9, -0.5);
		return a(u, v) || b(u, v);
	}),
	dots3: tip('dot-column', 'Dot column', (u, v) => [-0.6, 0, 0.6].some((c) => Math.hypot(u, v - c) < 0.13)),
	taperTick: tip('taper-tick', 'Tapered tick', all((u, v) => Math.abs(u) < 0.07 * (1 - Math.abs(v)) + 0.01, disc(0, 0, 0.95)))
};

// ---- brushes ----

type Opts = Partial<Omit<Spec, 'pack' | 'slug' | 'name' | 'description'>> & { scale?: number; strength?: number };

/** a shader that brings out its hatching grain */
function shade(slug: string, name: string, description: string, g: string, o: Opts = {}) {
	const { scale = 1, strength = 1, ...rest } = o;
	return brush({
		pack: P,
		slug,
		name,
		description,
		size: 16,
		hardness: 0.8,
		opacity: 1,
		opacityPressure: 0.3,
		spacing: 3,
		...rest,
		texture: { grain: g, grainScale: scale, grainStrength: strength }
	});
}
const softShade = (slug: string, name: string, description: string, g: string, o: Opts = {}) =>
	shade(slug, name, description, g, { base: 'soft', size: 22, opacity: 1, ...o });

/** contour hatching: a line tip that turns with the stroke */
function contour(slug: string, name: string, description: string, t: string, o: Opts = {}) {
	return brush({
		pack: P,
		slug,
		name,
		description,
		size: 12,
		hardness: 1,
		opacity: 1,
		follow: true,
		angle: 0,
		spacing: 4,
		smoothing: 1,
		...o,
		texture: { tip: t }
	});
}

/** stippling: little dots thrown around the line */
function stipple(slug: string, name: string, description: string, o: Opts) {
	return brush({ pack: P, slug, name, description, hardness: 0.95, opacity: 1, size: 1.5, spacing: 1, scatter: 5, ...o });
}

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Hatching & stipple',
		description: 'Hand-drawn hatching, cross-hatching, engraving lines, stippling, pointillism and contour hatching that follows your stroke.',
		textures,
		brushes: [
			shade('hatch-45', 'Fine diagonal hatching', 'Shade with close, hand-drawn diagonal lines.', G.h45),
			softShade('hatch-45-wide', 'Loose diagonal hatching', 'Wide, wobbly diagonal hatching that builds up softly.', G.h45wide),
			shade('hatch-135', 'Back-slant hatching', 'Hatching leaning the other way, for left-hand light.', G.h135),
			shade('hatch-level', 'Level hatching', 'Hand-drawn level lines, for skies, water and flat shadow.', G.h0),
			shade('hatch-upright', 'Upright hatching', 'Hand-drawn upright lines, for walls, curtains and rain.', G.h90),
			shade('hatch-steep', 'Steep hatching', 'Steep, spaced lines for quick, airy shading.', G.hSteep),
			shade('cross-45', 'Diagonal cross-hatching', 'Two sets of diagonal lines crossing: classic pen-and-ink shadow.', G.cross45),
			shade('cross-square', 'Square cross-hatching', 'Level and upright lines crossing, a woven, mesh-like shadow.', G.crossSq),
			shade('cross-triple', 'Triple cross-hatching', 'Three sets of lines for deep pen-and-ink shadows.', G.triple),
			shade('cross-dense', 'Dense cross-hatching', 'Four sets of close lines: the darkest hatched shadow.', G.quad),
			shade('hatch-wavy', 'Wavy hatching', 'Wavy hand-drawn lines for water, hair and soft folds.', G.wavy),
			shade('hatch-loose', 'Sketchy hatch clumps', 'Clumps of short slanted strokes, like quick sketchbook shading.', G.loose, { size: 18 }),
			softShade('hatch-graded', 'Build-up hatching', 'Lines appear one by one as you press or go over them: light shading stays sparse.', G.graded),
			softShade('cross-graded', 'Build-up cross-hatching', 'Hatching that crosses itself only where you build the shadow up.', G.gradedCross),
			shade('engraving', 'Engraving lines', 'Even lines that swell and thin, like an old engraved print.', G.engrave, { hardness: 0.8 }),
			shade('engraving-wave', 'Engraved waves', 'Swelling engraved lines that bend in long waves, for banknote-style shading.', G.engraveWave, { hardness: 0.8 }),
			shade('engraving-cross', 'Engraved cross lines', 'Engraved lines crossed by a slant, for deep engraved shadow.', G.engraveCross, { hardness: 0.8 }),
			brush({
				pack: P,
				slug: 'pencil-hatching',
				name: 'Pencil hatching shader',
				description: 'A pencil dragged over a hatching grain: soft, grainy hatched shading.',
				base: 'pencil',
				size: 9,
				opacity: 0.8,
				texture: { grain: G.h45, grainScale: 1.2, grainStrength: 1 }
			}),
			softShade('stipple-fine', 'Fine stipple shader', 'Soft shading made of tiny even dots.', G.stippleFine),
			shade('stipple-coarse', 'Coarse stipple fill', 'A crisp patch of bigger dots, for texture and quick stippled shadow.', G.stippleCoarse, { hardness: 0.85 }),
			softShade('stipple-graded', 'Build-up stipple shader', 'Dots appear as you build the shadow up: pale where light, dense where dark.', G.stippleGraded),
			shade('stipple-mixed', 'Mixed stipple fill', 'Dots of many sizes, like a hand-stippled texture.', G.stippleMixed, { hardness: 0.85 }),
			stipple('stipple-pen-fine', 'Fine stipple pen', 'Tiny dots tapped around the line, for patient stippled shading.', {
				size: 1.2,
				scatter: 7,
				spacing: 0.9
			}),
			stipple('stipple-pen-coarse', 'Bold stipple pen', 'Bigger dots in a tight cluster, for bold stippled shadow.', { size: 3, scatter: 2.5, spacing: 0.7 }),
			stipple('stipple-sparse', 'Sparse stipple spray', 'Dots flung wide and far apart, for the lightest stippled tone.', {
				size: 1.4,
				scatter: 12,
				spacing: 0.35
			}),
			stipple('stipple-sizes', 'Mixed-size stipple pen', 'Dots of all sizes at once, for organic, sandy stipple.', {
				size: 2.4,
				sizeRandom: 0.9,
				scatter: 4,
				spacing: 0.8
			}),
			stipple('stipple-pressure', 'Pressure stipple pen', 'Pinpricks at light pressure, fat dots when you press.', {
				size: 2.6,
				sizePressure: 1,
				scatter: 3.5,
				spacing: 0.8
			}),
			stipple('pointillism-dabs', 'Pointillist dabs', 'Round dabs of colour that shift in hue and lightness, like Seurat.', {
				size: 4,
				scatter: 1.6,
				spacing: 0.6,
				hardness: 0.85,
				jitter: { hue: 0.5, light: 0.3, sat: 0.2 }
			}),
			stipple('pointillism-fine', 'Fine pointillism', 'Small, close dots of shifting colour that mix in the eye.', {
				size: 2,
				scatter: 3.5,
				spacing: 1.1,
				jitter: { hue: 0.35, light: 0.25 }
			}),
			stipple('pointillism-dash', 'Pointillist dashes', 'Short turned dashes of shifting colour, an impressionist touch.', {
				size: 3.5,
				ratio: 2.6,
				spin: true,
				scatter: 1.8,
				spacing: 0.7,
				jitter: { hue: 0.4, light: 0.3 }
			}),
			contour('contour-3', 'Three-line contour', 'Three parallel lines that follow your stroke, for hatching round forms.', T.comb3, { size: 10 }),
			contour('contour-6', 'Six-line contour', 'Six fine parallel lines that follow your stroke, for dense contour shading.', T.comb6, { size: 14 }),
			contour('contour-spaced', 'Spaced contour lines', 'Three widely spaced lines along the stroke, for airy form lines.', T.comb3b, { size: 16 }),
			contour('contour-wavy', 'Wavy contour lines', 'Four rippling lines along the stroke, for hair, water and wood.', T.combWave, { size: 14 }),
			contour('contour-swell', 'Engraver contour', 'Five lines of different weight along the stroke, like an engraver’s tool.', T.combSwell, { size: 14 }),
			contour('ticks', 'Contour hatch ticks', 'Short strokes across your line, each turned with it: hatching that wraps round a form.', T.tick, {
				size: 10,
				spacing: 2.2
			}),
			contour('slant-ticks', 'Slanted hatch ticks', 'Slanted strokes along your line, like hatching drawn round a curve.', T.slant, { size: 10, spacing: 2.4 }),
			contour('cross-ticks', 'Cross-hatch ticks', 'Little crossed strokes along your line, for cross-hatching that follows the form.', T.cross, {
				size: 9,
				spacing: 1.6
			}),
			contour('dot-rows', 'Dotted contour rows', 'Three rows of dots that follow your stroke, for stippled form lines.', T.dots3, { size: 10, spacing: 1.4 }),
			contour('taper-ticks', 'Tapered hatch ticks', 'Tapered strokes across your line that grow when you press, for lively hatching.', T.taperTick, {
				size: 12,
				spacing: 2.4,
				sizePressure: 0.7
			})
		]
	}
];
