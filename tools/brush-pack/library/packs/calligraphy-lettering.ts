/**
 * Calligraphy and lettering: broad-edge italic and round-hand nibs, blackletter, pointed
 * pens for copperplate, brush script, faux calligraphy and monoline, sign painters'
 * brushes, chalk lettering, ribbon and shadow-line nibs and bounce-lettering pens.
 * (Brushes only: no letters or fonts.)
 */
import { brush, px, type PackDef, type Setting, type Spec } from '../recipes.ts';
import { clamp01, drawField, drawShape, polar, rect, rng, smooth, type Inside } from '../raster.ts';
import { fbm, value, worley } from '../noise.ts';

const P = 'calligraphy-lettering';
type C = [number, number][];

interface Pen extends Omit<Spec, 'pack' | 'sizePressure' | 'sizeRandom'> {
	/** the radius by pressure (ln offsets) */
	rp?: C;
	/** the radius by direction 0–180 (ln offsets) */
	dir?: C;
	/** along the stroke: `len` radii from 0 to 1, then `hold` (≥ 10: stays at 1; else repeats) */
	run?: { len: number; hold?: number; size?: C; op?: C };
}

function pen(o: Pen) {
	const { rp, dir, run, set, ...s } = o;
	const inputs: Record<string, C> = {};
	if (rp) inputs.pressure = rp;
	if (dir) inputs.direction = dir;
	if (run?.size) inputs.stroke = run.size;
	const extra: Record<string, Setting> = { radius_logarithmic: [px(s.size), inputs] };
	if (run) {
		extra.stroke_duration_logarithmic = [Math.log(run.len)];
		extra.stroke_holdtime = [run.hold ?? 10];
		extra.stroke_threshold = [0];
		if (run.op) extra.opaque = [s.opacity ?? 1, { stroke: run.op }];
	}
	return brush({ pack: P, ...s, set: { ...extra, ...set } });
}

/** a tip picture from a field over −1…1 (v down) */
const tip = (f: (u: number, v: number) => number, size = 96) =>
	drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size);

/** a broad nib's edge (u along the edge) made of bands [from, to] across it */
const bands =
	(...b: [number, number][]): Inside =>
	(u, v) =>
		Math.abs(v) < 0.68 && b.some(([a, z]) => u > a && u < z);

const picture = (id: string, name: string, inside: Inside, size = 96) => ({
	id: `${P}-${id}`,
	name,
	kind: 'tip' as const,
	size,
	draw: () => drawShape(inside, size)
});

/** a broad nib whose edge is a picture (a rectangle or bands) held at a fixed angle */
function nib(slug: string, name: string, description: string, size: number, angle: number, ratio: number, pic: string, more: Partial<Pen> = {}) {
	return pen({
		slug, name, description, size, angle, ratio, hardness: 1, spacing: 6, smoothing: 1.6,
		...more,
		texture: { tip: `${P}-${pic}`, ...more.texture }
	});
}

const COPPER: C = [[0, -1.8], [0.45, -0.8], [0.8, 0.1], [1, 0.45]];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Calligraphy & lettering',
		description:
			'Broad-edge, blackletter and pointed-pen nibs, brush script, monoline and faux calligraphy, sign painting, chalk and ribbon nibs.',
		textures: [
			picture('square-cut', 'Square-cut edge', rect(0, 0, 0.7, 0.7)),
			picture('ribbon-3', 'Three-line edge', bands([-0.7, -0.38], [-0.16, 0.16], [0.38, 0.7])),
			picture('ribbon-5', 'Five-line edge', bands([-0.7, -0.6], [-0.38, -0.28], [-0.06, 0.06], [0.28, 0.38], [0.6, 0.7])),
			picture('striped', 'Striped edge', bands([-0.7, -0.52], [-0.36, -0.28], [-0.12, 0.12], [0.28, 0.36], [0.52, 0.7])),
			picture('shadow', 'Shadow-line edge', bands([-0.7, 0.25], [0.48, 0.58])),
			picture('double', 'Double-stroke edge', bands([-0.7, -0.18], [0.18, 0.7])),
			// two strokes along the line with a gap between: an inline
			picture('inline', 'Inline', (u, v) => Math.abs(u) < 0.6 && Math.abs(v) < 0.62 && Math.abs(v) > 0.14),
			{
				// a cut quill's edge: square, but slightly ragged and fibrous
				id: `${P}-quill-edge`,
				name: 'Quill edge',
				kind: 'tip',
				size: 96,
				draw: () =>
					tip((u, v) => {
						const e = 0.66 + 0.05 * (value((v + 1) * 48, 0, 96, 12, 3) - 0.5) * 2;
						const f = 0.75 + 0.25 * value((u + 1) * 48, 7, 96, 24, 5);
						return Math.abs(u) < e && Math.abs(v) < 0.68 ? f : 0;
					})
			},
			{
				// a sign painter's flat: square ends, a few loose hairs
				id: `${P}-flat-hairs`,
				name: 'Flat brush hairs',
				kind: 'tip',
				size: 96,
				draw: () =>
					tip((u, v) => {
						if (Math.abs(u) > 0.7 || Math.abs(v) > 0.66) return 0;
						return smooth(0.36, 0.5, value((u + 1) * 48, 1, 96, 40, 8));
					})
			},
			{
				// a stick of chalk worn round, crumbly at the edge
				id: `${P}-chalk-end`,
				name: 'Chalk end',
				kind: 'tip',
				size: 96,
				draw: () => {
					const r = rng(41);
					const k = Array.from({ length: 8 }, () => [2 + Math.floor(r() * 12), r() * 6.3, 0.02 + r() * 0.05]);
					const body = polar((a) => 0.8 + k.reduce((s, [n, ph, amp]) => s + amp * Math.sin(n * a + ph), 0));
					return tip((u, v) => (body(u, v) ? clamp01(0.4 + fbm((u + 1) * 48, (v + 1) * 48, 96, 12, 3, 0.5, 3)) : 0));
				}
			},
			{
				// a chalkboard: worn, dusty and a little pitted
				id: `${P}-board`,
				name: 'Chalkboard',
				kind: 'grain',
				size: 128,
				draw: () =>
					drawField(
						(x, y) =>
							clamp01(0.2 + 1.2 * fbm(x, y, 128, 16, 3, 0.55, 2) * smooth(0.02, 0.2, worley(x, y, 128, 12, 6))),
						128
					)
			},
			{
				// gold leaf: crackled flakes
				id: `${P}-gilt`,
				name: 'Gilt flakes',
				kind: 'grain',
				size: 128,
				draw: () => drawField((x, y) => 0.45 + 0.55 * smooth(0.02, 0.09, worley(x, y, 128, 10, 4, true)), 128)
			}
		],
		brushes: [
			// ---- broad edge ----
			pen({
				slug: 'italic-nib', name: 'Italic broad nib',
				description: 'A broad nib held at 45°: the classic italic hand, thick downstrokes and hairline joins, a touch wider when pressed.',
				size: 7, rp: [[0, -0.7], [1, 0.1]], ratio: 9, angle: 45, opacity: 0.88, hardness: 0.98, spacing: 6, smoothing: 1.6
			}),
			pen({
				slug: 'round-hand', name: 'Foundational round-hand nib',
				description: 'A broad nib at about 30° in thin practice ink, for round, upright foundational letters.',
				size: 10, ratio: 4.5, angle: 33, hardness: 0.98, opacity: 0.8, spacing: 6, smoothing: 1.6
			}),
			pen({
				slug: 'uncial', name: 'Uncial nib',
				description: 'A wide nib held almost flat: heavy, rounded strokes for uncial capitals.',
				size: 11, ratio: 5, angle: 0, hardness: 0.98, spacing: 6, smoothing: 1.6
			}),
			pen({
				slug: 'fine-italic', name: 'Fine italic nib',
				description: 'A narrow italic nib at a steep angle, for small, quick italic writing.',
				size: 5, ratio: 8, angle: 70, hardness: 0.98, spacing: 6, smoothing: 1.4
			}),
			nib('square-cut', 'Square-cut broad nib', 'A sharp, square-cut nib: crisp corners at the start and end of every stroke.', 10, 70, 6, 'square-cut'),
			nib('ink-starved', 'Ink-starved broad nib', 'A broad nib running low: strokes break up on the paper and pale as you go.', 9, 40, 5, 'square-cut', {
				run: { len: 80, op: [[0, 0], [1, -0.5]] },
				texture: { grain: 'pic-kr-rough-paper', grainScale: 1.2, grainStrength: 0.7 }
			}),
			nib('walnut', 'Walnut ink nib', 'A broad nib in thin walnut ink: see-through strokes that dry darker at the edges.', 8, 35, 5, 'square-cut', {
				opacity: 0.6,
				texture: { wash: { edge: 0.6, bleed: 0, granulation: 0.35 } }
			}),
			nib('gilded', 'Gilded nib', 'A broad nib laying down gold size and leaf: flaky, shimmering strokes.', 8, 40, 5, 'square-cut', {
				jitter: { light: 0.25 },
				texture: { grain: `${P}-gilt`, grainScale: 1, grainStrength: 0.6 }
			}),

			// ---- blackletter ----
			nib('blackletter', 'Blackletter nib', 'A very broad nib at 40°: dense, angular strokes for gothic blackletter.', 13, 40, 7, 'square-cut', { spacing: 7 }),
			nib('textura-quill', 'Textura quill', 'A cut quill for textura: square strokes with slightly ragged, fibrous edges.', 12, 50, 4, 'quill-edge', {
				spacing: 7,
				opacity: 0.9,
				texture: { grain: 'pic-acg-paper-2', grainScale: 1.4, grainStrength: 0.75 }
			}),
			pen({
				slug: 'fraktur', name: 'Fraktur nib',
				description: 'A broad nib for fraktur: square strokes that swell a little when you press on the curves.',
				size: 10, rp: [[0, -0.5], [1, 0.12]], ratio: 6, angle: 35, hardness: 1, spacing: 6, smoothing: 1.8,
				texture: { tip: `${P}-square-cut` }
			}),
			pen({
				slug: 'rotunda', name: 'Rotunda nib',
				description: 'A broad nib at a shallow 25° for the round, open blackletter of rotunda.',
				size: 12, ratio: 5, angle: 25, opacity: 0.88, hardness: 0.97, spacing: 6, smoothing: 1.8
			}),

			// ---- pointed pen ----
			pen({
				slug: 'copperplate', name: 'Copperplate nib',
				description: 'A flexible pointed nib: hairline upstrokes and swelling shades on the downstrokes.',
				size: 4, rp: [[0, -2.3], [0.5, -1.1], [0.85, 0], [1, 0.55]], hardness: 0.97, smoothing: 2.5
			}),
			pen({
				slug: 'spencerian', name: 'Spencerian nib',
				description: 'A finer, stiffer pointed nib for Spencerian script: delicate lines with light shading.',
				size: 2.4, rp: [[0, -1.9], [0.6, -0.6], [1, 0.3]], ratio: 2.8, angle: 55, hardness: 1, smoothing: 2.4
			}),
			pen({
				slug: 'oblique-copperplate', name: 'Oblique copperplate',
				description: 'A pointed nib on an oblique holder: shades swell only on slanted downstrokes, and the ink dries darker at their edges.',
				size: 6, rp: COPPER, ratio: 4.5, angle: 50, hardness: 1, opacity: 0.9, smoothing: 2.5,
				texture: { wash: { edge: 0.5, bleed: 0, granulation: 0 } }
			}),
			pen({
				slug: 'engrossers', name: 'Engrosser’s nib',
				description: 'An extra-fine, extra-flexible nib: the highest contrast, from a thread to a bold shade.',
				size: 5.5, rp: [[0, -2.6], [0.5, -1.4], [0.85, 0], [1, 0.45]], hardness: 1, smoothing: 2.8,
				run: { len: 6, size: [[0, -1], [1, 0]] }
			}),

			// ---- brush script ----
			pen({
				slug: 'brush-script', name: 'Brush script pen',
				description: 'A brush for script lettering: a pointed entry, then heavy downstrokes and fine upstrokes.',
				size: 7.5, rp: [[0, -1.9], [0.4, -0.9], [0.8, 0], [1, 0.2]], ratio: 3, angle: 35, hardness: 0.95, smoothing: 2.2,
				run: { len: 7, size: [[0, -1.4], [1, 0]] }
			}),
			pen({
				slug: 'dry-brush-script', name: 'Dry brush script',
				description: 'Brush lettering with a drier brush: bristle streaks break up the heavy strokes.',
				size: 8, rp: [[0, -1.5], [0.6, -0.3], [1, 0.15]], follow: true, ratio: 1.2, hardness: 1, spacing: 5, smoothing: 1.6,
				texture: { tip: 'pic-kr-tip-bristles', grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.35 }
			}),
			pen({
				slug: 'bold-brush-script', name: 'Bold brush script',
				description: 'A fat lettering brush that stays chunky: bold signs and headlines with gentle contrast.',
				size: 11, rp: [[0, -0.7], [0.6, -0.15], [1, 0.1]], follow: true, ratio: 1.5, hardness: 0.95, smoothing: 2, spacing: 3.5
			}),
			pen({
				slug: 'wet-brush-script', name: 'Wet brush script',
				description: 'Brush script in watery ink: see-through strokes that darken where they overlap and at the rim.',
				size: 7, rp: [[0, -1.6], [0.6, -0.3], [1, 0.2]], hardness: 0.8, opacity: 0.75, smoothing: 2,
				texture: { wash: { edge: 0.7, bleed: 0.05, granulation: 0.1 } }
			}),

			// ---- faux calligraphy and monoline ----
			pen({
				slug: 'faux-calligraphy', name: 'Double-line lettering pen',
				description: 'Draws two thin parallel lines at once: outline your letters, then fill the gaps on the downstrokes for faux calligraphy.',
				size: 1, hardness: 1, smoothing: 2.8,
				texture: { strands: { count: 2, spread: 5, wobble: 0, taper: 0 } }
			}),
			pen({
				slug: 'faux-downstroke', name: 'Faux downstroke pen',
				description: 'A round pen that thickens on up-and-down strokes and thins on sideways ones, a quick fake of calligraphy.',
				size: 3.2, dir: [[0, -1.2], [45, -0.5], [90, 0.35], [135, -0.5], [180, -1.2]], hardness: 0.98, smoothing: 2.6
			}),
			pen({
				slug: 'inline-monoline', name: 'Inline monoline',
				description: 'An even script line with a thin white line down its middle, for inline lettering.',
				size: 4.5, follow: true, angle: 0, hardness: 1, spacing: 5, smoothing: 3,
				texture: { tip: `${P}-inline` }
			}),
			pen({
				slug: 'bold-monoline', name: 'Overlap monoline',
				description: 'A heavy, rounded monoline in see-through ink: where script strokes cross, the overlaps show darker.',
				size: 6, hardness: 0.96, opacity: 0.55, smoothing: 3, rp: [[0, -0.12], [1, 0.04]],
				set: { opaque_linearize: [0.95] }
			}),
			pen({
				slug: 'neon-tube', name: 'Neon tube script',
				description: 'A soft, glowing monoline like a neon sign: write on a dark layer for the full effect.',
				size: 6, hardness: 0.25, opacity: 0.85, smoothing: 3
			}),

			// ---- sign painting ----
			pen({
				slug: 'sign-quill', name: 'Sign-painter’s quill',
				description: 'A long-haired lettering quill: smooth strokes with a squarish end and gentle swell.',
				size: 6, rp: [[0, -0.8], [0.6, -0.15], [1, 0.12]], follow: true, ratio: 1.6, angle: 0, hardness: 1, spacing: 6, smoothing: 2.2,
				texture: { tip: `${P}-square-cut` }
			}),
			pen({
				slug: 'sign-flat', name: 'Sign-painter’s flat',
				description: 'A flat lettering brush held square: hairy strokes, broad one way and thin the other.',
				size: 12, ratio: 3.5, angle: 75, hardness: 1, spacing: 6, smoothing: 1.8,
				texture: { tip: `${P}-flat-hairs` }
			}),
			pen({
				slug: 'pinstriping', name: 'Pinstriping brush',
				description: 'A long striping brush: a fine line held dead steady, swelling a little when pressed.',
				size: 2.2, hardness: 0.98, smoothing: 3,
				run: { len: 30, size: [[0, -2], [1, 0]] }
			}),
			pen({
				slug: 'one-stroke-enamel', name: 'One-stroke enamel',
				description: 'Glossy enamel on a flat brush: solid strokes with a heavy blob of paint where they start.',
				size: 8, ratio: 3, angle: 100, hardness: 0.97, smoothing: 2,
				run: { len: 5, size: [[0, 0.55], [1, 0]] }
			}),

			// ---- chalk lettering ----
			pen({
				slug: 'chalk-lettering', name: 'Chalk lettering stick',
				description: 'Classroom chalk on a board: dusty, broken strokes for chalkboard menus and signs.',
				size: 6, hardness: 0.9, opacity: 0.9, opacityPressure: 0.4, follow: true, angle: 0, spacing: 5,
				texture: { tip: `${P}-chalk-end`, grain: `${P}-board`, grainScale: 1, grainStrength: 0.7 }
			}),
			pen({
				slug: 'chalk-marker', name: 'Liquid chalk marker',
				description: 'A chisel-tip liquid chalk marker: crisp, opaque, matte lines with a fine chalky grain.',
				size: 5, ratio: 2.5, angle: 135, hardness: 0.98, opacity: 1, smoothing: 2,
				texture: { grain: `${P}-board`, grainScale: 0.6, grainStrength: 0.55 }
			}),
			pen({
				slug: 'chalk-side', name: 'Chalk on its side',
				description: 'A chalk stick laid flat: broad, faint, textured strokes for shading and fills.',
				size: 14, ratio: 3, angle: 70, hardness: 0.85, opacity: 0.55, opacityPressure: 0.5, spacing: 3,
				texture: { grain: `${P}-board`, grainScale: 1.4, grainStrength: 0.9 }
			}),
			pen({
				slug: 'chalk-dust', name: 'Chalk dust haze',
				description: 'A soft cloud of chalk dust: for highlights, smudges and half-erased ghosts.',
				base: 'soft', size: 22, opacity: 0.35, spacing: 3,
				texture: { grain: `${P}-board`, grainScale: 1.8, grainStrength: 0.8 }
			}),

			// ---- ribbon and shadow-line nibs ----
			nib('ribbon-3', 'Three-line ribbon nib', 'A broad nib cut into three: every stroke becomes three ribbons.', 12, 40, 5, 'ribbon-3'),
			nib('ribbon-5', 'Five-line ribbon nib', 'A wide nib with five fine prongs: striped, fancy strokes for capitals and borders.', 14, 40, 5, 'ribbon-5'),
			nib('striped', 'Striped ribbon nib', 'A nib of uneven prongs: stripes of different widths in one stroke.', 13, 15, 5, 'striped'),
			nib('shadow-line', 'Shadow-line nib', 'A broad stroke with a thin echo beside it, like letters casting a line of shadow.', 11, 0, 5, 'shadow'),
			nib('double-stroke', 'Double-stroke nib', 'A split nib that writes two equal parallel strokes at once, for outlined letters.', 11, 45, 5, 'double'),

			// ---- bounce lettering ----
			pen({
				slug: 'bounce-brush', name: 'Bounce lettering brush',
				description: 'A springy marker brush for playful bounce lettering: round ends and lively thick-thin.',
				size: 6, rp: [[0, -1.6], [0.5, -0.5], [1, 0.25]], hardness: 0.9, opacity: 0.62, smoothing: 1.2
			}),
			pen({
				slug: 'bounce-bubble', name: 'Bubble bounce marker',
				description: 'A plump marker for bubbly bounce letters: fat, round and blobby where strokes begin.',
				size: 7.5, rp: [[0, -0.35], [1, 0.08]], hardness: 0.9, opacity: 0.92, smoothing: 1.6,
				run: { len: 5, size: [[0, 0.7], [1, 0]] }
			}),
			pen({
				slug: 'guideline', name: 'Lettering guideline',
				description: 'A faint, steady pencil-grey line for baselines, x-heights and slant guides.',
				size: 0.9, hardness: 0.7, opacity: 0.35, smoothing: 3,
				texture: { grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.4 }
			})
		]
	}
];
