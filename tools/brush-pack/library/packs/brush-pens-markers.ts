/**
 * Brush pens and markers: hard and soft brush pens, alcohol markers that layer see-through,
 * chisel markers, highlighters, paint markers, dried-out markers, blenders and
 * bullet-journal pens (dots, washi stripes, pastel tints).
 */
import { brush, px, type PackDef, type Setting, type Spec } from '../recipes.ts';
import { clamp01, drawField, drawShape, rng, smooth } from '../raster.ts';
import { value } from '../noise.ts';

const P = 'brush-pens-markers';
type C = [number, number][];

interface Pen extends Omit<Spec, 'pack' | 'sizePressure' | 'sizeRandom'> {
	/** the radius by pressure (ln offsets) */
	rp?: C;
	/** the radius by random (ln offsets) */
	rr?: C;
	/** along the stroke: `len` radii from 0 to 1, then `hold` (≥ 10: stays at 1; else repeats) */
	run?: { len: number; hold?: number; size?: C; op?: C };
}

function pen(o: Pen) {
	const { rp, rr, run, set, ...s } = o;
	const inputs: Record<string, C> = {};
	if (rp) inputs.pressure = rp;
	if (rr) inputs.random = rr;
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

const SOFT_TIP: C = [[0, -2.2], [0.4, -1], [0.8, -0.1], [1, 0.2]];
const HARD_TIP: C = [[0, -1.4], [0.5, -0.5], [1, 0.15]];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Brush pens & markers',
		description:
			'Brush pens, alcohol markers that layer, chisel markers, highlighters, paint markers, dry markers, blenders and journal pens.',
		textures: [
			{
				// a felt chisel: a flat edge with fibres along it
				id: `${P}-felt-chisel`,
				name: 'Felt chisel',
				kind: 'tip',
				size: 96,
				draw: () =>
					tip((u, v) => {
						const fibre = 0.55 + 0.45 * value((u + 1) * 48, 0, 96, 32, 4);
						return fibre * smooth(0.98, 0.86, Math.abs(u)) * smooth(0.95, 0.7, Math.abs(v));
					})
			},
			{
				// washi tape: diagonal stripes on a band (one repeat end to end)
				id: `${P}-washi`,
				name: 'Washi stripes',
				kind: 'tip',
				size: 96,
				draw: () =>
					drawShape((u, v) => {
						if (Math.abs(v) > 0.62 || Math.abs(u) > 0.95) return false;
						const t = (u + v * 0.6 + 4) / 0.475;
						return t - Math.floor(t) < 0.5;
					}, 96)
			},
			{
				// a dauber's round sponge dot with a slightly paler middle
				id: `${P}-dauber`,
				name: 'Dauber dot',
				kind: 'tip',
				size: 96,
				draw: () =>
					tip((u, v) => {
						const d = Math.hypot(u, v);
						return d > 0.9 ? smooth(0.95, 0.9, d) : 0.75 + 0.25 * smooth(0.4, 0.88, d);
					})
			},
			{
				// the streaks a drying marker leaves
				id: `${P}-dry-streaks`,
				name: 'Dry marker streaks',
				kind: 'grain',
				size: 128,
				draw: () => {
					const s = streaks(128, 17, 3, [6, 30], 16);
					return drawField((x, y) => clamp01(0.55 + 1.8 * s(x, y)), 128);
				}
			},
			{
				// faint smears, for whiteboard markers
				id: `${P}-board-smear`,
				name: 'Board smear',
				kind: 'grain',
				size: 128,
				draw: () => {
					const s = streaks(128, 31, 2, [2, 10], 12);
					return drawField((x, y) => clamp01(0.75 + 1.2 * s(x, y)), 128);
				}
			},
			{
				// fine metallic flecks
				id: `${P}-flecks`,
				name: 'Metal flecks',
				kind: 'grain',
				size: 128,
				draw: () => drawField((x, y) => 0.55 + 0.45 * Math.sin(value(x, y, 128, 32, 9) * 40), 128)
			}
		],
		brushes: [
			// ---- brush pens ----
			pen({
				slug: 'hard-tip', name: 'Hard-tip brush pen',
				description: 'A firm brush pen: dependable thick and thin strokes that follow your pressure closely.',
				size: 4.8, rp: [[0, -1], [0.5, -0.35], [1, 0.12]], hardness: 0.97, opacity: 0.8, smoothing: 1.5,
				run: { len: 6, size: [[0, -1.2], [1, 0]] }
			}),
			pen({
				slug: 'soft-tip', name: 'Soft-tip brush pen',
				description: 'A soft, bendy brush pen: hair-thin with a feather touch, very bold when pressed.',
				size: 8, rp: SOFT_TIP, ratio: 1.3, follow: true, hardness: 0.7, opacity: 0.93, smoothing: 1.6
			}),
			pen({
				slug: 'fude', name: 'Fude pen',
				description: 'A small, pointed brush pen: fine flicks that begin with a sharp point.',
				size: 3.6, rp: [[0, -1.4], [0.6, -0.4], [1, 0.2]], ratio: 1.6, follow: true, hardness: 0.75, opacity: 0.92,
				run: { len: 9, size: [[0, -1.6], [1, 0]] }
			}),
			pen({
				slug: 'bristle', name: 'Bristle brush pen',
				description: 'A brush pen with real hairs: lively strokes with fine bristle streaks at the edges.',
				size: 7, rp: [[0, -1.3], [0.6, -0.3], [1, 0.15]], follow: true, ratio: 1.3, hardness: 1, spacing: 5,
				texture: { tip: 'pic-kr-tip-bristles' }
			}),
			pen({
				slug: 'sumi', name: 'Sumi brush pen',
				description: 'A wet, inky brush pen: soft-edged black strokes that swell generously.',
				size: 6.5, rp: [[0, -1.6], [0.6, -0.3], [1, 0.25]], hardness: 0.5, opacity: 0.97, smoothing: 1
			}),
			pen({
				slug: 'water-brush', name: 'Water brush pen',
				description: 'A water brush pen: watery, see-through strokes with soft edges that pool darker.',
				size: 7, rp: [[0, -0.9], [1, 0.1]], hardness: 0.6, opacity: 0.55,
				texture: { wash: { edge: 0.6, bleed: 0.04, granulation: 0.15 } }
			}),
			pen({
				slug: 'grey-tone', name: 'Grey-tone brush pen',
				description: 'A pale brush pen for shading: build tones up by layering strokes.',
				size: 7, rp: [[0, -1.2], [0.6, -0.3], [1, 0.15]], hardness: 0.85, opacity: 0.3
			}),
			pen({
				slug: 'dried-brush', name: 'Dried-out brush pen',
				description: 'A brush pen nearly out of ink: streaky strokes that fade as you go.',
				size: 6, rp: HARD_TIP, follow: true, ratio: 1.2, hardness: 0.95,
				run: { len: 45, op: [[0, 0], [1, -0.5]] },
				texture: { grain: `${P}-dry-streaks`, grainScale: 1, grainStrength: 0.75 }
			}),
			pen({
				slug: 'felt-brush', name: 'Felt brush marker',
				description: 'A felt brush tip: smooth swelling strokes with a faint fibrous edge.',
				size: 6, rp: [[0, -0.9], [0.6, -0.2], [1, 0.1]], hardness: 0.75, opacity: 0.9,
				texture: { grain: `${P}-dry-streaks`, grainScale: 0.6, grainStrength: 0.25 }
			}),

			// ---- alcohol markers ----
			pen({
				slug: 'alcohol-bullet', name: 'Alcohol marker bullet',
				description: 'The round end of an alcohol marker: even, see-through colour that darkens where strokes cross.',
				size: 5, hardness: 0.75, opacity: 0.55
			}),
			pen({
				slug: 'alcohol-brush', name: 'Alcohol marker brush nib',
				description: 'An alcohol marker with a brush nib: see-through, tapering strokes for smooth blends.',
				size: 8, rp: [[0, -1.6], [0.5, -0.4], [1, 0.1]], hardness: 0.7, opacity: 0.5, smoothing: 1
			}),
			pen({
				slug: 'alcohol-chisel', name: 'Alcohol marker chisel',
				description: 'The broad chisel end of an alcohol marker: wide, flat, see-through bands for filling.',
				size: 11, ratio: 3.5, angle: 45, hardness: 0.8, opacity: 0.5
			}),
			pen({
				slug: 'alcohol-bleed', name: 'Bleeding alcohol marker',
				description: 'Alcohol ink soaking into thin paper: the colour spreads a little past the stroke and rims.',
				size: 6, hardness: 0.7, opacity: 0.5,
				texture: { wash: { edge: 0.3, bleed: 0.22, granulation: 0 } }
			}),
			pen({
				slug: 'pale-tint', name: 'Pale tint marker',
				description: 'A very light marker for skin tints, first shadows and soft backgrounds.',
				size: 12, hardness: 0.85, opacity: 0.18
			}),
			pen({
				slug: 'streaky-fill', name: 'Streaky marker fill',
				description: 'A wide marker that leaves its stroke marks: lined, see-through fills like real marker art.',
				size: 12, ratio: 3, angle: 80, hardness: 0.9, opacity: 0.55, spacing: 5,
				texture: { tip: `${P}-felt-chisel` }
			}),

			// ---- chisel markers ----
			pen({
				slug: 'broad-chisel', name: 'Broad chisel marker',
				description: 'A big opaque chisel marker: thick and thin from the angle, bold block lettering.',
				size: 12, ratio: 4.5, angle: 75, hardness: 0.85, opacity: 0.92, spacing: 5
			}),
			pen({
				slug: 'fine-chisel', name: 'Fine chisel marker',
				description: 'A narrow chisel tip at a steep angle: crisp thin-thick lines and small lettering.',
				size: 4.5, ratio: 3, angle: 65, hardness: 0.85, opacity: 0.85
			}),
			pen({
				slug: 'felt-chisel', name: 'Felt chisel marker',
				description: 'A fibre chisel marker: wide strokes with fine lines from the felt running through them.',
				size: 9, ratio: 2.5, angle: 20, hardness: 1, opacity: 0.9, spacing: 5,
				texture: { tip: `${P}-felt-chisel` }
			}),

			// ---- highlighters ----
			pen({
				slug: 'neon-highlighter', name: 'Neon highlighter',
				description: 'A highlighter: a flat, see-through, even band to mark text and areas.',
				size: 10, ratio: 3.5, angle: 90, hardness: 0.97, opacity: 0.38, smoothing: 1.5
			}),
			pen({
				slug: 'pastel-highlighter', name: 'Soft pastel highlighter',
				description: 'A gentle highlighter with soft edges, for calm, pale marking.',
				size: 9, ratio: 2, angle: 90, hardness: 0.45, opacity: 0.32, smoothing: 1.5
			}),
			pen({
				slug: 'dry-highlighter', name: 'Dry highlighter',
				description: 'A highlighter running dry: pale, streaky bands.',
				size: 10, ratio: 3, angle: 90, hardness: 0.9, opacity: 0.45,
				texture: { grain: `${P}-dry-streaks`, grainScale: 1.4, grainStrength: 0.8 }
			}),
			pen({
				slug: 'underline-highlighter', name: 'Underline highlighter',
				description: 'A thin, steady highlighter stroke for underlining a word.',
				size: 4, ratio: 2.5, angle: 90, hardness: 0.97, opacity: 0.42, smoothing: 3
			}),

			// ---- paint markers ----
			pen({
				slug: 'paint-marker', name: 'Paint marker',
				description: 'An opaque paint marker: thick, flat paint that covers anything, with a dot where it lands.',
				size: 4.4, hardness: 1, smoothing: 1,
				run: { len: 4, size: [[0, 0.9], [0.5, 0.25], [1, 0]] }
			}),
			pen({
				slug: 'blobby-paint', name: 'Blobby paint marker',
				description: 'A pumped-up paint marker: wet paint that blobs now and then along the line.',
				size: 5, hardness: 0.98, rr: [[0, 0], [0.95, 0], [1, 1]],
				run: { len: 4, size: [[0, 0.7], [1, 0]] }
			}),
			pen({
				slug: 'concrete', name: 'Paint marker on concrete',
				description: 'A paint marker on a rough wall: solid in the middle, breaking up into the texture.',
				size: 7, hardness: 1, opacity: 0.95,
				texture: { grain: 'pic-kr-rough-canvas', grainScale: 1.6, grainStrength: 0.85 }
			}),
			pen({
				slug: 'metallic', name: 'Metallic paint marker',
				description: 'A metallic marker: shimmering flecks of lighter and darker colour.',
				size: 4.5, hardness: 0.95, jitter: { light: 0.3 },
				texture: { grain: `${P}-flecks`, grainScale: 0.7, grainStrength: 0.45 }
			}),
			pen({
				slug: 'sign-writing', name: 'Bold sign-writing marker',
				description: 'A thick, steady marker for signs and big lettering, smoothed for confident strokes.',
				size: 8, hardness: 0.8, opacity: 0.9, smoothing: 2.6, ratio: 2, angle: 0
			}),

			// ---- dry markers ----
			pen({
				slug: 'dry-marker', name: 'Dry marker',
				description: 'A felt marker that is drying out: broken, streaky lines with gaps.',
				size: 5, hardness: 0.85, opacity: 0.85, follow: true, ratio: 1.2,
				texture: { grain: `${P}-dry-streaks`, grainScale: 1, grainStrength: 1 }
			}),
			pen({
				slug: 'dying-marker', name: 'Dying marker',
				description: 'A marker giving up mid-stroke: strong at first, pale and streaky by the end.',
				size: 4.5, hardness: 0.8,
				run: { len: 40, op: [[0, 0], [1, -0.75]] },
				texture: { grain: `${P}-dry-streaks`, grainScale: 0.8, grainStrength: 0.5 }
			}),
			pen({
				slug: 'whiteboard', name: 'Whiteboard marker',
				description: 'A dry-erase marker: a slightly patchy, smeary line like on a whiteboard.',
				size: 5.5, hardness: 0.82, opacity: 0.88,
				texture: { grain: `${P}-board-smear`, grainScale: 2, grainStrength: 0.9 }
			}),
			pen({
				slug: 'dry-chisel', name: 'Squeaky chisel marker',
				description: 'A dry chisel marker on rough paper: flat strokes full of white flecks.',
				size: 9, ratio: 3, angle: 40, hardness: 0.95, opacity: 0.9,
				texture: { grain: 'pic-oga-paper-4', grainScale: 1, grainStrength: 0.85 }
			}),

			// ---- blenders ----
			pen({
				slug: 'colourless-blender', name: 'Colourless blender marker',
				description: 'A clear blender marker: softens and pushes marker colour where you stroke.',
				size: 9, hardness: 0.7, spacing: 2, smudge: 1
			}),
			pen({
				slug: 'feather-blender', name: 'Feathering blender marker',
				description: 'A pointed blender: drags colour out into soft, feathered edges.',
				size: 6, rp: [[0, -1], [1, 0.15]], hardness: 0.6, spacing: 2, smudge: 1, opacity: 0.6,
				set: { smudge_length: [0.85] }
			}),

			// ---- bullet-journal pens ----
			pen({
				slug: 'journal-dots', name: 'Journal dot pen',
				description: 'A trail of neat round dots, for dotted borders and dividers.',
				size: 2, hardness: 1, spacing: 0.3, smoothing: 2
			}),
			pen({
				slug: 'dauber', name: 'Dot dauber marker',
				description: 'A sponge dauber: big round dots, slightly paler in the middle.',
				size: 7, hardness: 1, spacing: 0.38, opacity: 0.85, smoothing: 1.5,
				texture: { tip: `${P}-dauber` }
			}),
			pen({
				slug: 'pastel-journal', name: 'Pastel journal marker',
				description: 'A soft-colour marker for headings and doodles: even, slightly see-through.',
				size: 4.2, hardness: 0.95, opacity: 0.4, smoothing: 2, rp: [[0, -1], [0.6, -0.25], [1, 0.1]]
			}),
			pen({
				slug: 'journal-brush', name: 'Journal brush marker',
				description: 'A small brush marker for headers: smooth swells and a sharp start.',
				size: 5, rp: [[0, -1.2], [0.6, -0.3], [1, 0.15]], hardness: 0.85, opacity: 0.65, smoothing: 2,
				run: { len: 5, size: [[0, -1], [1, 0]] }
			}),
			pen({
				slug: 'washi', name: 'Washi tape marker',
				description: 'A band of striped washi tape along the stroke, for journal borders.',
				size: 10, follow: true, angle: 0, hardness: 1, spacing: 1 / 1.9, opacity: 0.75, smoothing: 2.4,
				texture: { tip: `${P}-washi` }
			})
		]
	}
];
