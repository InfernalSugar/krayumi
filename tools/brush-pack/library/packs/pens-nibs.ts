/**
 * Pens and nibs: dip pens (G-pen, maru, crow quill, school, spoon, scroll, poster nibs),
 * fountain pens, ballpoints, gel and rollerball pens, felt tips, bamboo, reed and feather
 * quills, plus the accidents of real ink: dry skips, pools, blots and spatter.
 */
import { brush, px, type PackDef, type Setting, type Spec } from '../recipes.ts';
import { clamp01, drawField, drawShape, ellipse, polar, rect, rng, smooth } from '../raster.ts';
import { fbm, levels, value } from '../noise.ts';

const P = 'pens-nibs';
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

/** a tip picture from a field over −1…1 (v down) */
const tip = (f: (u: number, v: number) => number, size = 96) =>
	drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size);

/** a tileable field of sine streaks: mostly along x (small kx, big ky) */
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

// ---- strengths by pressure (ln offsets on the radius) ----
const FLEX: C = [[0, -1.7], [0.45, -0.7], [0.8, 0.05], [1, 0.4]];
const SOFT_FLEX: C = [[0, -0.9], [0.6, -0.2], [1, 0.15]];
const FIRM: C = [[0, -0.35], [1, 0.1]];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Pens & nibs',
		description:
			'Dip pens, fountain pens, ballpoints, gel pens, felt tips and quills, with the blots, pools and dry skips of real ink.',
		textures: [
			{
				// two tines spread apart: two lines side by side along the stroke
				id: `${P}-tines`,
				name: 'Spread tines',
				kind: 'tip',
				size: 96,
				draw: () => drawShape((u, v) => ellipse(0, -0.5, 0.8, 0.3)(u, v) || ellipse(0, 0.5, 0.8, 0.3)(u, v), 96)
			},
			{
				// a scroll nib's two edges: one wide, one narrow
				id: `${P}-scroll`,
				name: 'Scroll nib',
				kind: 'tip',
				size: 96,
				draw: () =>
					drawShape((u, v) => Math.abs(v) < 0.9 && ((u > -0.95 && u < -0.1) || (u > 0.28 && u < 0.72)), 96)
			},
			{
				// a cut reed: a broad edge split into uneven fibres
				id: `${P}-reed`,
				name: 'Reed edge',
				kind: 'tip',
				size: 96,
				draw: () =>
					tip((u, v) => {
						const fibre = levels(value((u + 1) * 48, 3, 96, 24, 11), 0.28, 0.42);
						const edge = smooth(0.95, 0.85, Math.abs(u)) * smooth(0.9, 0.75, Math.abs(v));
						return fibre * edge;
					})
			},
			{
				// a bamboo pen's rough, splintered end
				id: `${P}-bamboo`,
				name: 'Bamboo end',
				kind: 'tip',
				size: 96,
				draw: () => {
					const r = rng(7);
					const k = Array.from({ length: 7 }, () => [1 + Math.floor(r() * 9), r() * 6.3, 0.03 + r() * 0.07]);
					const body = polar((a) => 0.78 + k.reduce((s, [n, ph, amp]) => s + amp * Math.sin(n * a + ph), 0));
					return tip((u, v) => {
						if (!body(u, v)) return 0;
						return levels(fbm((u + 1) * 48, (v + 1) * 48, 96, 6, 3, 0.5, 5), 0.22, 0.3);
					});
				}
			},
			{
				// a feather quill: a ragged oval with a little split
				id: `${P}-quill`,
				name: 'Quill point',
				kind: 'tip',
				size: 96,
				draw: () => {
					const r = rng(21);
					const k = Array.from({ length: 9 }, () => [3 + Math.floor(r() * 14), r() * 6.3, 0.015 + r() * 0.035]);
					const body = polar((a) => 0.82 + k.reduce((s, [n, ph, amp]) => s + amp * Math.sin(n * a + ph), 0));
					return drawShape((u, v) => body(u, v) && !(Math.abs(v + 0.05) < 0.05 && u > 0.45), 96);
				}
			},
			{
				// a split quill's two uneven lobes
				id: `${P}-split-quill`,
				name: 'Split quill',
				kind: 'tip',
				size: 96,
				draw: () =>
					drawShape(
						(u, v) => ellipse(-0.05, -0.38, 0.85, 0.42, 0.08)(u, v) || ellipse(0.1, 0.5, 0.6, 0.3, -0.1)(u, v),
						96
					)
			},
			{
				// a square poster nib
				id: `${P}-square-nib`,
				name: 'Square nib',
				kind: 'tip',
				size: 64,
				draw: () => drawShape(rect(0, 0, 0.66, 0.66), 64)
			},
			{
				// the faint streaks a ballpoint's ball leaves along the line
				id: `${P}-ballpoint-grain`,
				name: 'Ballpoint streaks',
				kind: 'grain',
				size: 128,
				draw: () => {
					const s = streaks(128, 3, 2, [10, 40]);
					return drawField((x, y) => 0.55 + 0.9 * s(x, y), 128);
				}
			},
			{
				// felt fibres: short tangled streaks
				id: `${P}-felt-grain`,
				name: 'Felt fibres',
				kind: 'grain',
				size: 128,
				draw: () => {
					const a = streaks(128, 9, 6, [8, 24], 18);
					const b = streaks(128, 13, 8, [4, 20], 18);
					return drawField((x, y) => clamp01(0.62 + 0.8 * a(x, y) * b(y, x)), 128);
				}
			},
			{
				// a nearly dry nib: hard-edged bare patches where the ink skips, plus a fine tooth
				id: `${P}-dry-skips`,
				name: 'Dry nib skips',
				kind: 'grain',
				size: 128,
				draw: () =>
					drawField(
						(x, y) =>
							levels(fbm(x, y, 128, 8, 3, 0.5, 21), 0.39, 0.45) *
							levels(value(x, y, 128, 32, 5), 0.2, 0.35),
						128
					)
			}
		],
		brushes: [
			// ---- dip pens ----
			pen({
				slug: 'g-pen', name: 'Manga G-pen',
				description: 'A stiff, springy dip nib for manga line art: thin when light, bold and crisp when pressed.',
				size: 3.8, rp: [[0, -2], [0.5, -0.8], [0.85, 0.1], [1, 0.3]], hardness: 1, smoothing: 1.2,
				run: { len: 8, size: [[0, -1.2], [1, 0]] }
			}),
			pen({
				slug: 'maru-pen', name: 'Maru pen',
				description: 'A tiny round dip nib for fine detail, hair and eyes: hair-thin lines that barely swell.',
				size: 1.3, rp: [[0, -1.4], [0.6, -0.3], [1, 0.55]], hardness: 1, smoothing: 1.6
			}),
			pen({
				slug: 'crow-quill', name: 'Crow quill',
				description: 'A very flexible fine nib: scratchy hairlines that flare when you press.',
				size: 2.8, rp: [[0, -2], [0.6, -0.7], [1, 0.55]], hardness: 0.95, smoothing: 0.8,
				texture: { grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.5 }
			}),
			pen({
				slug: 'school-pen', name: 'School pen nib',
				description: 'A firm, slightly blunt nib: steady lines with only a little swell, good for comics and notes.',
				size: 3.8, rp: FIRM, ratio: 1.6, angle: 20, hardness: 0.95, opacity: 0.9, smoothing: 1
			}),
			pen({
				slug: 'spoon-nib', name: 'Spoon nib',
				description: 'A rounded spoon-shaped nib: a soft, bold, even line that only thickens a touch.',
				size: 5.5, rp: [[0, -0.45], [1, 0.08]], ratio: 2.2, angle: 100, hardness: 0.72, opacity: 0.95, smoothing: 1
			}),
			pen({
				slug: 'scroll-nib', name: 'Two-line scroll nib',
				description: 'A split broad nib that draws two parallel lines, one bold and one thin, for borders and scrolls.',
				size: 9, ratio: 4.5, angle: 45, hardness: 1, spacing: 6, smoothing: 1.4,
				texture: { tip: `${P}-scroll` }
			}),
			pen({
				slug: 'oblique-nib', name: 'Oblique holder nib',
				description: 'A flexible nib on a slanted holder: swells on strokes along the slant, stays thin across it.',
				size: 4.4, rp: [[0, -1.6], [0.6, -0.4], [1, 0.3]], ratio: 3.2, angle: 55, hardness: 0.97, smoothing: 1.6
			}),
			pen({
				slug: 'hairline-dip', name: 'Hairline dip nib',
				description: 'The finest mapping-style nib: a whisper of a line that grows only under heavy pressure.',
				size: 0.9, rp: [[0, -0.6], [0.7, -0.1], [1, 0.9]], hardness: 1, opacity: 0.8, smoothing: 1.2
			}),
			pen({
				slug: 'round-poster-nib', name: 'Round poster nib',
				description: 'A round, flat-ended poster nib: one bold, even width in every direction.',
				size: 7, hardness: 0.97, smoothing: 1.2,
				run: { len: 2.5, size: [[0, 0.35], [1, 0]] }
			}),
			pen({
				slug: 'square-poster-nib', name: 'Square poster nib',
				description: 'A square poster nib: square corners, thick verticals and level strokes for block letters.',
				size: 8, hardness: 1, ratio: 2.6, angle: 0, spacing: 6, smoothing: 1.2,
				texture: { tip: `${P}-square-nib` }
			}),
			pen({
				slug: 'oval-poster-nib', name: 'Oval poster nib',
				description: 'An oval poster nib: rounded, slightly heavier on the downstrokes.',
				size: 6.5, hardness: 0.95, ratio: 2.6, angle: 0, smoothing: 1.2, opacity: 0.97
			}),
			pen({
				slug: 'inky-drawing-pen', name: 'Inky drawing pen',
				description: 'A heavily loaded dip pen for bold drawing: wet, generous lines with deep swell.',
				size: 6, rp: [[0, -1.3], [0.5, -0.35], [1, 0.25]], hardness: 0.93, ratio: 1.3, follow: true, smoothing: 0.6, opacity: 0.92,
				texture: { wash: { edge: 0.45, bleed: 0, granulation: 0 } }
			}),
			pen({
				slug: 'scratchy-steel', name: 'Scratchy steel nib',
				description: 'A fine steel nib catching the paper: thin, broken and a bit jittery.',
				size: 1.8, rp: SOFT_FLEX, rr: [[0, -0.45], [1, 0.25]], hardness: 1, scatter: 0.2, noise: 0.35,
				texture: { grain: 'pic-kr-hard-grain', grainScale: 0.8, grainStrength: 1 }
			}),
			pen({
				slug: 'glass-dip-pen', name: 'Glass dip pen',
				description: 'A grooved glass pen: one even line that slowly pales as the grooves run out of ink.',
				size: 1.8, hardness: 0.9, opacity: 1,
				run: { len: 70, op: [[0, 0], [1, -0.7]] }
			}),

			// ---- ink accidents ----
			pen({
				slug: 'railroading-nib', name: 'Railroading nib',
				description: 'A nib pressed too hard with too little ink: the tines split into two parallel lines.',
				size: 4.5, rp: [[0, -1.2], [0.6, -0.2], [1, 0.25]], follow: true, angle: 0, hardness: 1, spacing: 5,
				texture: { tip: `${P}-tines`, grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.25 }
			}),
			pen({
				slug: 'dry-nib', name: 'Dry nib',
				description: 'A nearly empty nib dragged over rough paper: the line breaks up and skips.',
				size: 2.8, rp: SOFT_FLEX, hardness: 1, opacity: 1,
				texture: { grain: `${P}-dry-skips`, grainScale: 1, grainStrength: 1 }
			}),
			pen({
				slug: 'pooling-dip-pen', name: 'Pooling dip pen',
				description: 'A freshly dipped nib: a round pool of ink where the stroke starts, then a clean line.',
				size: 1.9, rp: [[0, -0.6], [1, 0.15]], hardness: 0.95,
				run: { len: 12, size: [[0, 1.6], [0.25, 0.9], [0.7, 0.1], [1, 0]] }
			}),
			pen({
				slug: 'blotchy-dip-pen', name: 'Blotchy dip pen',
				description: 'An overloaded nib that drops the odd blot of ink along the line.',
				size: 2.6, rp: SOFT_FLEX, hardness: 0.95,
				rr: [[0, 0], [0.985, 0], [1, 1.5]]
			}),
			pen({
				slug: 'nib-spatter', name: 'Nib spatter',
				description: 'Ink flicked off a nib: fine dots and specks scattered along the stroke.',
				size: 2.5, rr: [[0, -1.1], [0.8, 0], [1, 0.8]], hardness: 1, spacing: 0.6, scatter: 3.2,
				texture: { tip: 'tip-stamp-splat' }
			}),
			pen({
				slug: 'loose-sketch-nib', name: 'Loose sketching nib',
				description: 'A quick, loose pen line that wanders a little, for lively sketches.',
				size: 2.2, rp: SOFT_FLEX, hardness: 0.95, noise: 0.7, smoothing: 3
			}),

			// ---- fountain pens ----
			pen({
				slug: 'fine-fountain', name: 'Fine fountain pen',
				description: 'A fine fountain pen: a smooth, even, slightly see-through line for writing and sketching.',
				size: 2, hardness: 0.9, opacity: 0.5, opacityPressure: 0.15, smoothing: 1.2
			}),
			pen({
				slug: 'stub-fountain', name: 'Stub fountain pen',
				description: 'A stubby, flat-ground fountain pen: gentle thick and thin from the direction you write in.',
				size: 3.4, ratio: 4, angle: 35, hardness: 0.92, opacity: 0.62, smoothing: 1.2
			}),
			pen({
				slug: 'flex-fountain', name: 'Flex fountain pen',
				description: 'A soft-nibbed fountain pen: flowing wet lines that swell with pressure.',
				size: 3.2, rp: [[0, -1.2], [0.6, -0.3], [1, 0.4]], hardness: 0.88, opacity: 0.82, smoothing: 1.3
			}),
			pen({
				slug: 'bent-nib', name: 'Bent nib fountain pen',
				description: 'A fountain pen with an upturned tip: thin when upright, broad strokes along its tilt.',
				size: 4.2, ratio: 3, angle: 110, rp: [[0, -0.6], [1, 0.2]], hardness: 0.9, opacity: 0.92
			}),
			pen({
				slug: 'feathering-fountain', name: 'Feathering fountain ink',
				description: 'Wet fountain-pen ink on soft paper: the line feathers and darkens at its edges as it dries.',
				size: 3.4, hardness: 0.7, opacity: 0.9, smoothing: 1,
				texture: { wash: { edge: 0.5, bleed: 0.3, granulation: 0 } }
			}),
			pen({
				slug: 'iron-gall', name: 'Iron-gall ink pen',
				description: 'Old-fashioned iron-gall ink: uneven darkness and a slight rim, like letters in an archive.',
				size: 2.8, rp: SOFT_FLEX, hardness: 0.9, opacity: 0.7, jitter: { light: 0.25 },
				texture: { wash: { edge: 0.6, bleed: 0, granulation: 0.25 }, grain: 'pic-acg-paper-2', grainScale: 1, grainStrength: 0.2 }
			}),

			// ---- ballpoints and gel pens ----
			pen({
				slug: 'ballpoint', name: 'Ballpoint biro',
				description: 'An everyday ballpoint: thin, streaky lines that get darker the harder you press.',
				size: 1.4, opacity: 0.9, opacityPressure: 0.75, hardness: 0.85,
				texture: { grain: `${P}-ballpoint-grain`, grainScale: 1, grainStrength: 0.4 }
			}),
			pen({
				slug: 'ballpoint-shading', name: 'Ballpoint shading',
				description: 'A ballpoint used on its side for tone: faint layers that build to dark, streaky shading.',
				size: 3.6, opacity: 0.45, opacityPressure: 0.85, hardness: 0.6,
				texture: { grain: `${P}-ballpoint-grain`, grainScale: 1.2, grainStrength: 0.85 }
			}),
			pen({
				slug: 'skipping-ballpoint', name: 'Skipping ballpoint',
				description: 'A cheap ballpoint that skips: the line keeps dropping out in short gaps.',
				size: 1.6, opacity: 0.9, opacityPressure: 0.5, hardness: 0.85,
				run: { len: 14, hold: 0.35, op: [[0, 0], [0.97, 0], [1, -0.85]] },
				texture: { grain: `${P}-ballpoint-grain`, grainScale: 1, grainStrength: 0.3 }
			}),
			pen({
				slug: 'gel-pen', name: 'Gel ink pen',
				description: 'A bold gel pen: dense, glossy ink that rolls out one crisp width whatever the pressure.',
				size: 1.8, hardness: 1, smoothing: 2
			}),
			pen({
				slug: 'glitter-gel', name: 'Glitter gel pen',
				description: 'Sparkly gel ink: the colour twinkles lighter and darker along the line.',
				size: 2.8, hardness: 0.95, spacing: 3, jitter: { light: 0.55, sat: 0.2 },
				texture: { grain: 'pic-kr-sand', grainScale: 0.6, grainStrength: 0.3 }
			}),
			pen({
				slug: 'rollerball', name: 'Rollerball',
				description: 'A liquid-ink rollerball: smooth, dark and a little soft, with a small dot where it lands.',
				size: 3.6, hardness: 0.5, opacity: 0.97,
				run: { len: 3, size: [[0, 0.55], [1, 0]] }
			}),

			// ---- felt tips ----
			pen({
				slug: 'felt-tip', name: 'Felt-tip pen',
				description: 'A felt-tip pen: a slightly soft, fibrous line that shows a hint of the felt.',
				size: 3.6, hardness: 0.7, opacity: 0.9, rp: [[0, -0.15], [1, 0.05]],
				texture: { grain: `${P}-felt-grain`, grainScale: 1, grainStrength: 0.8 }
			}),
			pen({
				slug: 'worn-felt-tip', name: 'Worn felt tip',
				description: 'A tired, frayed felt tip: paler, wider and streaky where the fibres have spread.',
				size: 4.2, ratio: 1.4, follow: true, hardness: 0.6, opacity: 0.72, opacityPressure: 0.3,
				texture: { grain: `${P}-felt-grain`, grainScale: 1.3, grainStrength: 0.6 }
			}),

			// ---- bamboo, reed and quill ----
			pen({
				slug: 'bamboo-pen', name: 'Bamboo dip pen',
				description: 'A cut bamboo pen: rough, splintered strokes that fade as the ink runs out.',
				size: 6, ratio: 1.8, angle: 60, hardness: 1, spacing: 5,
				run: { len: 90, op: [[0, 0], [1, -0.55]] },
				texture: { tip: `${P}-bamboo`, grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.35 }
			}),
			pen({
				slug: 'reed-pen', name: 'Reed pen',
				description: 'A broad reed pen: streaky thick-and-thin strokes with fibre marks running along them.',
				size: 8, ratio: 3.5, angle: 65, hardness: 1, spacing: 5, rp: [[0, -0.25], [1, 0.05]],
				texture: { tip: `${P}-reed` }
			}),
			pen({
				slug: 'goose-quill', name: 'Goose quill',
				description: 'A cut feather quill: a slightly ragged, lively line that starts with a fine entry.',
				size: 3.6, rp: [[0, -1.1], [0.6, -0.25], [1, 0.25]], ratio: 1.3, follow: true, angle: 0, hardness: 1,
				run: { len: 6, size: [[0, -1.2], [1, 0]] },
				texture: { tip: `${P}-quill` }
			}),
			pen({
				slug: 'split-quill', name: 'Split feather quill',
				description: 'A worn quill with a split point: uneven double edges and broken ink.',
				size: 6, rp: [[0, -0.7], [1, 0.15]], follow: true, angle: 0, hardness: 1, spacing: 5, opacity: 0.92,
				texture: { tip: `${P}-split-quill`, grain: 'pic-acg-paper-4', grainScale: 1, grainStrength: 0.6 }
			})
		]
	}
];
