/**
 * Fineliners and technical pens: liners from needle-fine to bold, architectural line
 * weights, drafting pens, dashed and dotted technical lines (tip pictures that turn with
 * the stroke), map and plan symbols drawn as lines, and wobbly hand-drawn lines.
 */
import { brush, px, type PackDef, type Setting, type Spec } from '../recipes.ts';
import { any, clamp01, disc, drawField, drawShape, polyline, rect, ring, rng, type Inside } from '../raster.ts';

const P = 'fineliners-technical';
type C = [number, number][];

interface Pen extends Omit<Spec, 'pack' | 'sizePressure' | 'sizeRandom'> {
	/** the radius by pressure (ln offsets) */
	rp?: C;
	/** along the stroke: `len` radii from 0 to 1, then `hold` (≥ 10: stays at 1; else repeats) */
	run?: { len: number; hold?: number; size?: C; op?: C };
	/** wobble added to the pen's path (MyPaint tracking noise, in radii) */
	noise?: number;
}

function pen(o: Pen) {
	const { rp, run, noise, set, ...s } = o;
	const inputs: Record<string, C> = {};
	if (rp) inputs.pressure = rp;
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

/**
 * A line that repeats a tip picture end to end along the stroke: the picture's middle
 * band (u −0.95…0.95) is one repeat, laid along the stroke.
 */
function pattern(slug: string, name: string, description: string, size: number, pic: string, more: Partial<Pen> = {}) {
	return pen({
		slug, name, description, size,
		follow: true, angle: 0, hardness: 1, spacing: 1 / 1.9, smoothing: 1.5,
		texture: { tip: `${P}-${pic}` },
		...more
	});
}

/** one repeat's picture, drawn over −0.95…0.95 */
const pic = (id: string, name: string, inside: Inside, size = 96) => ({
	id: `${P}-${id}`,
	name,
	kind: 'tip' as const,
	size,
	draw: () => drawShape(inside, size)
});

const E = 0.95;
const STRAIGHT = (w: number) => polyline([[-E, 0], [E, 0]], w);

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Fineliners & technical pens',
		description:
			'Fineliners, technical and drafting pens, architectural line weights, dashed and dotted plan lines and wobbly hand-drawn lines.',
		textures: [
			pic('dash', 'Hidden-line dash', rect(-0.3, 0, 0.62, 0.2)),
			pic('dash-dot', 'Centre-line dash and dot', any(rect(-0.4, 0, 0.55, 0.13), disc(0.5, 0, 0.13))),
			pic('dash-dot-dot', 'Phantom-line dash and dots', any(rect(-0.52, 0, 0.43, 0.13), disc(0.15, 0, 0.12), disc(0.55, 0, 0.12))),
			pic('dot', 'Round dot', disc(0, 0, 0.34)),
			pic('square-dot', 'Square dot', rect(0, 0, 0.3, 0.3)),
			pic('stitch', 'Stitch', rect(0, 0, 0.45, 0.1)),
			pic('fence', 'Fence cross', any(STRAIGHT(0.06), polyline([[-0.28, -0.32], [0.28, 0.32]], 0.06), polyline([[-0.28, 0.32], [0.28, -0.32]], 0.06))),
			pic('ticks', 'Wall ticks', any(STRAIGHT(0.08), polyline([[0, 0], [-0.3, 0.55]], 0.06))),
			pic('double', 'Double line', any(polyline([[-E, -0.36], [E, -0.36]], 0.075), polyline([[-E, 0.36], [E, 0.36]], 0.075))),
			pic('rail', 'Rail and tie', any(STRAIGHT(0.09), rect(0, 0, 0.05, 0.42))),
			pic('cloud', 'Revision arc', (u, v) => {
				const c = 0.36;
				const r = Math.hypot(E, c);
				const d = Math.hypot(u, v - c);
				return v < 0.02 && d < r + 0.07 && d > r - 0.07;
			}),
			pic('zigzag', 'Zigzag', polyline([[-E, 0], [-E / 2, -0.5], [E / 2, 0.5], [E, 0]], 0.07)),
			pic('chain', 'Chain ring', any(ring(0, 0, 0.5, 0.11), polyline([[-E, 0], [-0.45, 0]], 0.07), polyline([[0.45, 0], [E, 0]], 0.07))),
			pic('chevron', 'Flow chevron', any(STRAIGHT(0.05), polyline([[-0.05, -0.38], [0.3, 0], [-0.05, 0.38]], 0.07))),
			{
				// tangled felt fibres for a worn liner
				id: `${P}-fibre`,
				name: 'Liner fibre',
				kind: 'grain',
				size: 128,
				draw: () => {
					const r = rng(5);
					const w = Array.from({ length: 16 }, () => [
						Math.floor(r() * 7) - 3,
						6 + Math.floor(r() * 20),
						r() * 6.28,
						0.4 + r()
					]);
					const n = w.reduce((a, x) => a + x[3], 0);
					return drawField((x, y) => {
						let s = 0;
						for (const [a, b, ph, k] of w) s += k * Math.sin((2 * Math.PI * (a * x + b * y)) / 128 + ph);
						return clamp01(0.6 + (1.6 * s) / n);
					}, 128);
				}
			}
		],
		brushes: [
			// ---- fineliners ----
			pen({
				slug: 'needle-01', name: 'Needle fineliner 0.1',
				description: 'A needle-fine liner for tiny detail: one crisp, even thread of ink.',
				size: 0.75, hardness: 1, smoothing: 1.2
			}),
			pen({
				slug: 'sketch-03', name: 'Sketching fineliner 0.3',
				description: 'A light everyday liner that answers pressure a little, lighter and thinner when you ease off.',
				size: 1.6, rp: [[0, -0.9], [1, 0.1]], opacityPressure: 0.7, hardness: 0.9,
				texture: { grain: `${P}-fibre`, grainScale: 0.7, grainStrength: 0.4 }
			}),
			pen({
				slug: 'drawing-05', name: 'Drawing fineliner 0.5',
				description: 'A smooth, steady liner with a soft-edged line for finished drawings.',
				size: 1.6, hardness: 0.75, opacity: 0.94, smoothing: 1.8
			}),
			pen({
				slug: 'worn-08', name: 'Worn fineliner 0.8',
				description: 'An old liner with a frayed tip: a wider, paler, fibrous line.',
				size: 2.6, hardness: 0.6, opacity: 0.8,
				texture: { grain: `${P}-fibre`, grainScale: 1, grainStrength: 0.55 }
			}),
			pen({
				slug: 'bold-12', name: 'Bold fineliner 1.2',
				description: 'A thick felt liner for outlines and lettering: bold and even, with a soft, fibrous edge.',
				size: 5.2, hardness: 0.45, smoothing: 1.5,
				texture: { grain: `${P}-fibre`, grainScale: 1, grainStrength: 0.6 }
			}),
			pen({
				slug: 'flex-tip', name: 'Flexible-tip fineliner',
				description: 'A liner with a springy plastic tip: a fine entry, then a little swell under pressure.',
				size: 2.8, rp: [[0, -1.3], [0.6, -0.35], [1, 0.2]], hardness: 0.85, opacity: 0.85, smoothing: 1.2,
				run: { len: 8, size: [[0, -1], [1, 0]] }
			}),
			pen({
				slug: 'rough-paper', name: 'Pigment liner on rough paper',
				description: 'A pigment liner skating over watercolour paper: the line breaks on the bumps.',
				size: 2.4, hardness: 1, opacity: 0.92,
				texture: { grain: 'pic-kr-rough-paper', grainScale: 1.3, grainStrength: 1 }
			}),
			pen({
				slug: 'drying', name: 'Drying fineliner',
				description: 'A liner running out of ink: the line fades and streaks the longer you draw.',
				size: 1.7, hardness: 0.9,
				run: { len: 60, op: [[0, 0], [1, -0.65]] },
				texture: { grain: `${P}-fibre`, grainScale: 0.8, grainStrength: 0.45 }
			}),

			// ---- architectural line weights and drafting ----
			pen({
				slug: 'cut-line', name: 'Cut line (heavy)',
				description: 'The heaviest plan line, for walls cut through: thick, even and ruler-steady.',
				size: 3.7, hardness: 1, smoothing: 3
			}),
			pen({
				slug: 'profile-line', name: 'Profile line (medium)',
				description: 'A medium plan line for outlines and edges seen beyond the cut.',
				size: 2.4, hardness: 1, smoothing: 3, opacity: 0.8
			}),
			pen({
				slug: 'elevation-line', name: 'Elevation line (light)',
				description: 'A light, slightly grey line for surface detail and distant edges.',
				size: 1.1, hardness: 1, opacity: 0.8, smoothing: 3
			}),
			pen({
				slug: 'construction-line', name: 'Construction line',
				description: 'A faint guide line to draw over and leave in, or erase later.',
				size: 0.9, hardness: 0.8, opacity: 0.28, smoothing: 3
			}),
			pen({
				slug: 'poche', name: 'Poché fill pen',
				description: 'A broad flat-black pen for filling cut walls and solid areas on plans.',
				size: 11, hardness: 1, spacing: 3, smoothing: 1.5
			}),
			pen({
				slug: 'ruling-pen', name: 'Drafting ruling pen',
				description: 'An adjustable ruling pen: a blob where it touches down, then a dead-even line.',
				size: 1.2, hardness: 1, smoothing: 3,
				run: { len: 8, size: [[0, 1.5], [0.4, 0.5], [1, 0]] }
			}),
			pen({
				slug: 'vellum', name: 'Technical pen on film',
				description: 'Ink sitting on drafting film: a fine even line whose edges dry a shade darker.',
				size: 2, hardness: 0.9, opacity: 0.45, smoothing: 2,
				texture: { wash: { edge: 1, bleed: 0, granulation: 0 } }
			}),
			pen({
				slug: 'clogged', name: 'Clogged technical pen',
				description: 'A technical pen with dried ink in the tube: a scratchy, broken, pale line.',
				size: 2, hardness: 1, opacity: 0.9,
				texture: { grain: 'pic-kr-hard-grain', grainScale: 2, grainStrength: 0.8 }
			}),

			// ---- dashed, dotted and symbol lines ----
			pattern('hidden-line', 'Hidden line', 'Short, even dashes for edges hidden behind something.', 6, 'dash'),
			pattern('centre-line', 'Centre line', 'Long dash, dot, long dash: for centres and lines of symmetry.', 8, 'dash-dot'),
			pattern('phantom-line', 'Phantom line', 'Long dash and two dots: for moving parts and things shown elsewhere.', 10, 'dash-dot-dot'),
			pattern('dotted', 'Technical dotted line', 'Round dots, evenly spaced, for paths, guides and cut-here lines.', 4, 'dot'),
			pattern('square-dots', 'Square dot line', 'Square dots set closely: a crisp, printed-looking dotted line.', 3.2, 'square-dot', { spacing: 0.75 }),
			pattern('stitch', 'Stitch line', 'Tiny dashes far apart, like a seam: for sewing patterns and fold marks.', 5, 'stitch', { spacing: 0.32 }),
			pen({
				slug: 'long-dash', name: 'Long-dash boundary',
				description: 'Long dashes with short gaps, for property lines and boundaries.',
				size: 1.6, hardness: 1, smoothing: 2,
				run: { len: 16, hold: 0.3, op: [[0, 0], [0.98, 0], [1, -1]] }
			}),
			pattern('fence', 'Fence line', 'A line crossed with little x marks, for fences on plans and maps.', 9, 'fence'),
			pattern('wall-ticks', 'Retaining wall line', 'A line with slanted ticks on one side, for walls, banks and cliffs.', 8, 'ticks', { followFull: true }),
			pattern('double-wall', 'Double wall line', 'Two parallel lines at once, for walls, roads and pipes.', 7, 'double'),
			pattern('railway', 'Railway track line', 'A line with cross-ties, the map sign for a railway.', 8, 'rail'),
			pattern('revision-cloud', 'Revision cloud line', 'A chain of bumpy arcs for clouding changes on a drawing.', 9, 'cloud', { followFull: true }),
			pattern('zigzag-break', 'Zigzag break line', 'A sharp zigzag, for break lines and springs.', 6, 'zigzag'),
			pattern('chain', 'Chain line', 'Links of little rings along a line, for chains and fences.', 7, 'chain'),
			pattern('flow-arrows', 'Flow arrow line', 'A line with arrowheads all along it, to show which way things flow.', 8, 'chevron', { followFull: true }),

			// ---- wobbly, hand-drawn lines ----
			pen({
				slug: 'wobbly', name: 'Wobbly hand-drawn line',
				description: 'A relaxed, gently wavering line, like drawing without a ruler.',
				size: 1.5, hardness: 1, noise: 1, smoothing: 3
			}),
			pen({
				slug: 'shaky', name: 'Shaky fineliner',
				description: 'A nervous, trembling line with small, fast wiggles.',
				size: 1.1, hardness: 1, noise: 0.8, smoothing: 0.6
			}),
			pen({
				slug: 'sketchy-double', name: 'Sketchy double line',
				description: 'Two loose lines drawn on top of each other, the way a quick sketch goes over an edge twice.',
				size: 0.9, hardness: 1, opacity: 0.9,
				texture: { strands: { count: 2, spread: 8, wobble: 0.6, taper: 0.4 } }
			}),
			pen({
				slug: 'nervous-scribble', name: 'Nervous scribble liner',
				description: 'Three restless lines at once, for scruffy outlines and doodles.',
				size: 0.7, hardness: 1, opacity: 0.85,
				texture: { strands: { count: 3, spread: 12, wobble: 1, taper: 0.2 } }
			})
		]
	}
];
