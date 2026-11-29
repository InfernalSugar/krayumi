/**
 * Comic inking: inking brushes, feathering, crosshatching, panel borders, speed and focus
 * lines, spot blacks, dry-brush texture, splatter and tapering line weights.
 */
import { brush, px, type PackDef, type Setting, type Spec } from '../recipes.ts';
import { clamp01, disc, drawField, drawShape, polar, rect, rng } from '../raster.ts';
import { value } from '../noise.ts';

const P = 'comic-inking';
type C = [number, number][];

interface Pen extends Omit<Spec, 'pack' | 'sizePressure' | 'sizeRandom'> {
	/** the radius by pressure (ln offsets) */
	rp?: C;
	/** the radius by random (ln offsets) */
	rr?: C;
	/** the radius by direction 0–180 (ln offsets) */
	dir?: C;
	/** along the stroke: `len` radii from 0 to 1, then `hold` (≥ 10: stays at 1; else repeats) */
	run?: { len: number; hold?: number; size?: C; op?: C };
	/** wobble added to the pen's path (MyPaint tracking noise, in radii) */
	noise?: number;
}

function pen(o: Pen) {
	const { rp, rr, dir, run, noise, set, ...s } = o;
	const inputs: Record<string, C> = {};
	if (rp) inputs.pressure = rp;
	if (rr) inputs.random = rr;
	if (dir) inputs.direction = dir;
	if (run?.size) inputs.stroke = run.size;
	const extra: Record<string, Setting> = { radius_logarithmic: [px(s.size), inputs] };
	if (run) {
		extra.stroke_duration_logarithmic = [Math.log(run.len)];
		extra.stroke_holdtime = [run.hold ?? 10];
		extra.stroke_threshold = [0];
		if (run.op) extra.opaque = [s.opacity ?? 1, { stroke: run.op }];
	}
	if (noise) extra.tracking_noise = [noise];
	return brush({ pack: P, ...s, set: { ...extra, ...set } });
}

/** a tileable field of sine streaks, mostly along x */
function streaks(n: number, seed: number, kx: number, ky: [number, number], waves = 14) {
	const r = rng(seed);
	const w = Array.from({ length: waves }, () => [
		Math.floor(r() * (2 * kx + 1)) - kx,
		ky[0] + Math.floor(r() * (ky[1] - ky[0] + 1)),
		r() * Math.PI * 2,
		0.4 + r()
	]);
	const norm = w.reduce((a, x) => a + x[3], 0);
	return (x: number, y: number) => {
		let s = 0;
		for (const [a, b, ph, k] of w) s += k * Math.sin((2 * Math.PI * (a * x + b * y)) / n + ph);
		return s / norm;
	};
}

/** a row of `n` bristle points across the stroke (thickness `t0`–`t1`): parallel streaks */
function bristleRow(id: string, name: string, n: number, t0: number, t1: number, seed: number) {
	return {
		id: `${P}-${id}`,
		name,
		kind: 'tip' as const,
		size: 96,
		draw: () => {
			const r = rng(seed);
			const b = Array.from({ length: n }, () => [(r() * 2 - 1) * 0.85, t0 + r() * (t1 - t0), 0.2 + r() * 0.15]);
			return drawShape((u, v) => b.some(([c, t, l]) => (u / l) ** 2 + ((v - c) / t) ** 2 < 1), 96);
		}
	};
}

const INKER: C = [[0, -1.8], [0.4, -0.8], [0.8, 0], [1, 0.25]];
const TAPER_IN = (len: number, k = -1.4) => ({ len, size: [[0, k], [1, 0]] as C });

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Comic inking',
		description:
			'Inking brushes and pens for comics: feathering, crosshatching, panel borders, speed lines, spot blacks, dry brush and splatter.',
		textures: [
			{
				// inked crosshatching: two sets of slightly wavering lines (tiles at 128)
				id: `${P}-crosshatch`,
				name: 'Inked crosshatch',
				kind: 'grain',
				size: 128,
				draw: () =>
					drawField((x, y) => {
						const w1 = 0.6 * Math.sin((2 * Math.PI * (2 * x + 3 * y)) / 128);
						const w2 = 0.6 * Math.sin((2 * Math.PI * (3 * x - 2 * y)) / 128);
						const a = Math.cos((2 * Math.PI * (x + y)) / 8 + w1);
						const b = Math.cos((2 * Math.PI * (x - y)) / 8 + w2);
						return clamp01(Math.max(a, b) * 4 - 2.6);
					}, 128)
			},
			{
				// an ink blot with a few droplets around it
				id: `${P}-blot`,
				name: 'Ink blot',
				kind: 'tip',
				size: 96,
				draw: () => {
					const r = rng(77);
					const k = Array.from({ length: 6 }, () => [2 + Math.floor(r() * 7), r() * 6.3, 0.04 + r() * 0.08]);
					const body = polar((a) => 0.55 + k.reduce((s, [n, ph, amp]) => s + amp * Math.sin(n * a + ph), 0));
					const drops = Array.from({ length: 7 }, () => {
						const a = r() * 6.3;
						const d = 0.66 + r() * 0.22;
						return disc(Math.cos(a) * d, Math.sin(a) * d, 0.03 + r() * 0.06);
					});
					return drawShape((u, v) => body(u, v) || drops.some((f) => f(u, v)), 96);
				}
			},
			{
				// three points side by side: three parallel hatch lines
				id: `${P}-three-points`,
				name: 'Three points',
				kind: 'tip',
				size: 64,
				draw: () => drawShape((u, v) => [-0.62, 0, 0.62].some((c) => (u / 0.3) ** 2 + ((v - c) / 0.17) ** 2 < 1), 64)
			},
			bristleRow('splayed', 'Splayed bristles', 9, 0.03, 0.09, 5),
			bristleRow('hairy', 'Hairy bristles', 22, 0.015, 0.04, 9),
			{
				// one short stroke across the line: a ladder of hatching
				id: `${P}-tick`,
				name: 'Hatch tick',
				kind: 'tip',
				size: 64,
				draw: () => drawShape((u, v) => Math.abs(u) < 0.07 + 0.05 * (1 - Math.abs(v)) && Math.abs(v) < 0.85, 64)
			},
			{
				// a square nib for borders
				id: `${P}-square`,
				name: 'Square border nib',
				kind: 'tip',
				size: 64,
				draw: () => drawShape(rect(0, 0, 0.68, 0.68), 64)
			},
			{
				// a heavy rule and a thin one beside it, square-ended
				id: `${P}-double-rule`,
				name: 'Double rule',
				kind: 'tip',
				size: 64,
				draw: () => drawShape((u, v) => Math.abs(u) < 0.68 && ((v > -0.68 && v < -0.08) || (v > 0.24 && v < 0.4)), 64)
			},
			{
				// streaks of a dry brush dragged across paper
				id: `${P}-dry-streaks`,
				name: 'Dry-brush streaks',
				kind: 'grain',
				size: 128,
				draw: () => {
					const s = streaks(128, 23, 2, [8, 34], 18);
					return drawField((x, y) => clamp01(0.5 + 2.2 * s(x, y) + 0.3 * (value(x, y, 128, 16, 2) - 0.5)), 128);
				}
			}
		],
		brushes: [
			// ---- inking brushes ----
			pen({
				slug: 'sable-inker', name: 'Round sable inker',
				description: 'The classic comic inking brush: a pointed entry and big, smooth swells under pressure.',
				size: 8, rp: INKER, follow: true, ratio: 1.2, hardness: 0.97, smoothing: 1.8,
				run: TAPER_IN(9, -1.8)
			}),
			pen({
				slug: 'synthetic-inker', name: 'Stiff synthetic inker',
				description: 'A firmer brush: more control, less swell, and a slightly dry, streaky edge for steady contours.',
				size: 4.6, rp: [[0, -0.6], [1, 0.1]], hardness: 0.98, smoothing: 2,
				texture: { grain: `${P}-dry-streaks`, grainScale: 0.7, grainStrength: 0.65 }
			}),
			pen({
				slug: 'loaded-inker', name: 'Loaded inking brush',
				description: 'A brush heavy with ink: fat strokes that land with a blob and stay wet and round.',
				size: 9, rp: [[0, -0.9], [0.6, -0.2], [1, 0.2]], hardness: 0.9, smoothing: 1.2,
				run: { len: 5, size: [[0, 0.85], [1, 0]] }
			}),
			pen({
				slug: 'liner-brush', name: 'Long liner brush',
				description: 'A long, thin liner brush: fine, flowing strokes that swing from hairline to medium.',
				size: 2.2, rp: [[0, -1.6], [0.6, -0.4], [1, 0.35]], hardness: 1, smoothing: 2.4,
				run: TAPER_IN(18, -2)
			}),
			pen({
				slug: 'rough-inker', name: 'Rough inking brush',
				description: 'A scruffy brush for gritty comics: lively, slightly shaky strokes with ragged edges.',
				size: 6, rp: INKER, follow: true, ratio: 1.3, hardness: 1, spacing: 5, noise: 0.25, smoothing: 0.8,
				texture: { tip: 'pic-kr-tip-chalk-hard' }
			}),

			// ---- feathering ----
			pen({
				slug: 'feathering', name: 'Feathering brush',
				description: 'For feathered shadows: quick strokes start sharp, swell and flick away to nothing.',
				size: 5, rp: [[0, -2.4], [0.5, -0.9], [1, 0.25]], hardness: 1, smoothing: 0.6,
				run: TAPER_IN(10, -2.2)
			}),
			pen({
				slug: 'flick', name: 'Feather flick pen',
				description: 'Every stroke starts heavy and thins out: flick it for fur, grass and shadow edges.',
				size: 3.6, hardness: 1, smoothing: 0.5,
				run: { len: 24, size: [[0, 0.15], [1, -1.5]] }
			}),
			pen({
				slug: 'feathering-nib', name: 'Feathering nib',
				description: 'A crisp, springy nib for feathering: each stroke lands firm and flicks out to a hairline.',
				size: 3.4, rp: [[0, -1.2], [0.6, -0.3], [1, 0.3]], ratio: 4.5, angle: 45, hardness: 1, smoothing: 0.6,
				run: { len: 30, size: [[0, 0.2], [1, -1.3]] }
			}),

			// ---- crosshatching ----
			pen({
				slug: 'hatch-pen', name: 'Crosshatch pen',
				description: 'A quick, even pen for hatching: each line starts with a fine taper and fades as it goes.',
				size: 1.35, hardness: 1, smoothing: 0.4,
				run: { len: 35, size: [[0, -1], [0.12, 0], [1, 0]], op: [[0, 0], [1, -0.6]] }
			}),
			pen({
				slug: 'multi-hatch', name: 'Multi-line hatcher',
				description: 'Four loose lines at once: hatch a whole patch of shadow in a few strokes.',
				size: 0.8, hardness: 1,
				texture: { strands: { count: 4, spread: 18, wobble: 0.15, taper: 0.5 } }
			}),
			pen({
				slug: 'rake-hatch', name: 'Three-line hatch pen',
				description: 'Three exactly parallel lines per stroke, for tidy, mechanical hatching.',
				size: 6, follow: true, angle: 0, ratio: 1.02, hardness: 1, spacing: 6, smoothing: 1,
				texture: { tip: `${P}-three-points` }
			}),
			pen({
				slug: 'hatch-tone', name: 'Ink crosshatch tone',
				description: 'Paint shadow and it comes out as inked crosshatching; press harder for denser lines.',
				base: 'soft', size: 26, opacity: 0.9, spacing: 3.5,
				texture: { grain: `${P}-crosshatch`, grainScale: 1, grainStrength: 1 }
			}),

			// ---- panel borders ----
			pen({
				slug: 'panel-border', name: 'Panel border pen',
				description: 'A dead-steady, square-ended line for panel borders and balloons.',
				size: 3.1, follow: true, angle: 0, ratio: 1.02, hardness: 1, spacing: 5, smoothing: 3,
				texture: { tip: `${P}-square` }
			}),
			pen({
				slug: 'double-rule', name: 'Double-rule panel border',
				description: 'A heavy rule with a thin one inside it, square-ended, for framed panels and title boxes.',
				size: 9, follow: true, followFull: true, angle: 0, ratio: 1.02, hardness: 1, spacing: 4, smoothing: 3,
				texture: { tip: `${P}-double-rule` }
			}),
			pen({
				slug: 'hatch-ribbon', name: 'Hatch ribbon pen',
				description: 'Draws a row of short strokes across the line as you go: instant hatching along an edge.',
				size: 7, follow: true, angle: 0, ratio: 1.02, hardness: 1, spacing: 1.1, smoothing: 2,
				texture: { tip: `${P}-tick` }
			}),

			// ---- speed and focus lines ----
			pen({
				slug: 'speed-line', name: 'Speed-line pen',
				description: 'Starts bold and tapers away: drag fast strokes for speed and motion lines.',
				size: 3.4, hardness: 1, smoothing: 3,
				run: { len: 40, size: [[0, 0], [1, -2.3]] }
			}),
			pen({
				slug: 'focus-line', name: 'Focus-line pen',
				description: 'Starts thin and gets bolder: draw from the middle out for focus and impact lines.',
				size: 3.4, hardness: 1, smoothing: 3,
				run: { len: 40, size: [[0, -2.3], [1, 0]] }
			}),
			pen({
				slug: 'swell-line', name: 'Swelling speed line',
				description: 'A line that swells in the middle and thins at both ends of its first stretch, for whooshes.',
				size: 3.2, hardness: 1, smoothing: 3,
				run: { len: 24, size: [[0, -2], [0.45, 0.15], [1, -1.6]] }
			}),
			pen({
				slug: 'motion-streaks', name: 'Motion blur streaks',
				description: 'A bundle of thin parallel streaks with tapered ends, for things whizzing past.',
				size: 0.9, hardness: 1, smoothing: 2,
				texture: { strands: { count: 6, spread: 26, wobble: 0.05, taper: 0.9 } }
			}),

			// ---- spot blacks ----
			pen({
				slug: 'spot-black', name: 'Spot black fill',
				description: 'A big, hard, solid brush for filling shadows and night skies with black; press to widen it.',
				size: 30, rp: [[0, -0.8], [0.5, -0.2], [1, 0]], hardness: 1, spacing: 3
			}),
			pen({
				slug: 'spot-black-edge', name: 'Spot black edger',
				description: 'A medium fill brush streaked with fine dry-brush gaps all through, for blacks that blend into dry-brush texture.',
				size: 13, hardness: 0.95, spacing: 3.5,
				texture: { grain: `${P}-dry-streaks`, grainScale: 1, grainStrength: 0.85 }
			}),

			// ---- dry brush ----
			pen({
				slug: 'dry-brush-inker', name: 'Dry-brush inker',
				description: 'A half-dry brush dragged on its side: broken bristle texture for rough shading.',
				size: 9, rp: [[0, -0.8], [1, 0.1]], follow: true, ratio: 1.3, hardness: 1, spacing: 5,
				texture: { tip: 'pic-kr-tip-bristles', grain: `${P}-dry-streaks`, grainScale: 1, grainStrength: 0.6 }
			}),
			pen({
				slug: 'dry-drag', name: 'Dry-brush bristle drag',
				description: 'Many dry bristle lines dragged at once, for wood grain, fur and gritty shading.',
				size: 1.1, hardness: 1, opacity: 0.9,
				texture: { strands: { count: 10, spread: 22, wobble: 0.3, taper: 0.35 }, grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.45 }
			}),
			pen({
				slug: 'scratchy-rake', name: 'Scratchy rake inker',
				description: 'A splayed brush: scratchy parallel streaks for texture and quick shadows.',
				size: 10, follow: true, angle: 0, ratio: 1.02, hardness: 1, spacing: 4, opacity: 0.95,
				set: { opaque_linearize: [0.35] },
				texture: { tip: `${P}-splayed` }
			}),
			pen({
				slug: 'hairy-texture', name: 'Hairy texture inker',
				description: 'A dense, hairy brush with a grainy drag, for weathered surfaces and rough fills.',
				size: 11, follow: true, angle: 0, ratio: 1.02, hardness: 1, spacing: 4,
				texture: { tip: `${P}-hairy`, grain: 'pic-kr-rough-paper', grainScale: 1.2, grainStrength: 0.55 }
			}),

			// ---- splatter ----
			pen({
				slug: 'ink-splatter', name: 'Ink splatter',
				description: 'Splats and droplets of ink flung along the stroke.',
				size: 7, rr: [[0, -1.2], [0.7, 0], [1, 0.6]], hardness: 1, spacing: 0.45, scatter: 3, spin: true,
				texture: { tip: 'tip-stamp-splat' }
			}),
			pen({
				slug: 'toothbrush', name: 'Toothbrush ink flick',
				description: 'A fine spray of ink specks, flicked off a toothbrush: for grit, dust and stars.',
				size: 1.3, rr: [[0, -0.8], [1, 0.5]], hardness: 1, spacing: 1.2, scatter: 14
			}),
			pen({
				slug: 'blots', name: 'Ink blots',
				description: 'Fat blots with stray droplets, spaced out along the stroke.',
				size: 9, rr: [[0, -0.7], [1, 0.3]], hardness: 1, spacing: 0.5, scatter: 1.2, spin: true,
				texture: { tip: `${P}-blot` }
			}),

			// ---- tapering line weights ----
			pen({
				slug: 'contour', name: 'Tapered contour inker',
				description: 'A smooth contour line with a fine start and a weight that follows your pressure.',
				size: 5.4, rp: [[0, -1], [1, 0.15]], hardness: 0.99, smoothing: 2.6,
				run: TAPER_IN(10, -1.6)
			}),
			pen({
				slug: 'thick-to-thin', name: 'Thick-to-thin outline',
				description: 'Every line starts heavy and slowly thins along its length, for outlines with weight.',
				size: 4.5, hardness: 1, smoothing: 2.4,
				run: { len: 40, size: [[0, 0.3], [1, -1.4]] }
			}),
			pen({
				slug: 'direction-weighted', name: 'Direction-weighted inker',
				description: 'Heavier on level strokes and lighter on upright ones, for shadow-side line weight.',
				size: 3.4, dir: [[0, 0.4], [45, -0.3], [90, -1.4], [135, -0.3], [180, 0.4]], hardness: 1, smoothing: 2.2
			}),
			pen({
				slug: 'bold-outline', name: 'Bold outline inker',
				description: 'A chunky outline that barely thins, for cartoon characters and sticker-like art.',
				size: 7, rp: [[0, -0.9], [0.6, -0.2], [1, 0.1]], hardness: 0.98, smoothing: 2.4
			}),
			pen({
				slug: 'hair-strands', name: 'Hair-strand inker',
				description: 'Five fine tapered lines at once, for inking hair, manes and grass.',
				size: 1, hardness: 1,
				texture: { strands: { count: 5, spread: 16, wobble: 0.2, taper: 0.8 } }
			}),
			pen({
				slug: 'ink-stipple', name: 'Ink stipple shader',
				description: 'Inked dots scattered around the stroke: bigger and denser as you press, for stippled shadows.',
				size: 2.2, rp: [[0, -0.9], [1, 0.2]], hardness: 1, spacing: 0.9, scatter: 3.5
			}),
			pen({
				slug: 'grey-wash', name: 'Comic grey wash',
				description: 'A watery grey ink wash for tones under line art, drying with soft rims.',
				size: 14, hardness: 0.6, opacity: 0.4, spacing: 3.5,
				texture: { wash: { edge: 0.5, bleed: 0.12, granulation: 0.1 } }
			})
		]
	}
];
