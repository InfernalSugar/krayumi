/**
 * Sketching & concept: construction lines, gesture pencils, ballpoint, blue and red
 * rough pencils, block-in brushes for concept art, texture sketchers and quick shaders.
 */
import { brush, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, inPoly, rng, smooth } from '../raster.ts';
import { fbm, levels, value, white } from '../noise.ts';

const P = 'sketching-concept';

/** a tip picture from f(u, v) over −1…1 */
const tipField = (size: number, f: (u: number, v: number) => number) =>
	drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size);

/** a brush on the pencil base, its opacity read as the stroke's (not each dab's) */
const pencil = (s: Omit<Spec, 'base'>) =>
	brush({ ...s, base: 'pencil', set: { opaque_linearize: [0.45], ...s.set } });
/** for tip pictures that cover only part of the dab: each dab stronger */
const SOLID = { opaque_linearize: [0.35] as [number] };

/** a jagged polygon of `n` corners round (cx, cy), radius r ± jag */
function jagged(r: () => number, cx: number, cy: number, rad: number, n: number, jag: number) {
	const a0 = r() * Math.PI * 2;
	return Array.from({ length: n }, (_, i) => {
		const a = a0 + (i / n) * Math.PI * 2 + (r() - 0.5) * 0.5;
		const d = rad * (1 - jag + r() * jag);
		return [cx + Math.cos(a) * d, cy + Math.sin(a) * d];
	});
}

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Sketching & concept',
		description:
			'Construction lines, gesture pencils, ballpoint, blue and red roughs, block-in brushes, texture sketchers and quick shaders.',
		textures: [
			{
				id: `${P}-bond`,
				name: 'Copier bond sheet',
				kind: 'grain',
				size: 128,
				draw: () => drawField((x, y) => 0.6 + 0.4 * levels(value(x, y, 128, 64, 401) * 0.5 + white(x, y, 402) * 0.5, 0.15, 0.85), 128)
			},
			{
				id: `${P}-hatch`,
				name: 'Quick hatch lines',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						const wob = (value(x, y, 256, 16, 411) - 0.5) * 2;
						const t = (((x - y + wob) % 6) + 6) % 6;
						const line = 1 - smooth(0.5, 1.4, Math.abs(t - 3));
						// lines break here and there, as drawn by hand
						return line * levels(value(x + y, x - y, 256, 32, 412), 0.15, 0.5);
					}, 256)
			},
			{
				id: `${P}-square`,
				name: 'Square filler tip',
				kind: 'tip',
				size: 96,
				// a plain square with crisp, anti-aliased sides (inside the 0.95 circle)
				draw: () => tipField(96, (u, v) => (1 - smooth(0.62, 0.66, Math.abs(u))) * (1 - smooth(0.62, 0.66, Math.abs(v))))
			},
			{
				id: `${P}-flat`,
				name: 'Chipped flat block',
				kind: 'tip',
				size: 96,
				draw: () =>
					tipField(96, (u, v) => {
						const edge = 0.86 - 0.08 * value((v + 1) * 48, 0, 96, 24, 421);
						const box = (1 - smooth(edge - 0.04, edge, Math.abs(u))) * (1 - smooth(0.34, 0.4, Math.abs(v)));
						return box;
					})
			},
			{
				id: `${P}-rake`,
				name: 'Speedpaint bristle row',
				kind: 'tip',
				size: 96,
				draw: () => {
					const r = rng(431);
					const rows = Array.from({ length: 9 }, (_, i) => [-0.8 + i * 0.2 + (r() - 0.5) * 0.06, 0.03 + r() * 0.05, 0.5 + r() * 0.5]);
					return tipField(96, (u, v) => {
						let s = 0;
						for (const [y, w, k] of rows) s = Math.max(s, k * (1 - smooth(w, w + 0.03, Math.abs(v - y))));
						return s * (1 - smooth(0.6, 0.9, Math.abs(u)));
					});
				}
			},
			{
				id: `${P}-foliage`,
				name: 'Leafy clump',
				kind: 'tip',
				size: 128,
				draw: () => {
					const r = rng(441);
					const leaves = Array.from({ length: 26 }, () => {
						const a = r() * Math.PI * 2;
						const d = Math.sqrt(r()) * 0.62;
						return [Math.cos(a) * d, Math.sin(a) * d, 0.1 + r() * 0.12, r() * Math.PI];
					});
					return tipField(128, (u, v) => {
						for (const [x, y, s, t] of leaves) {
							const [c, sn] = [Math.cos(t), Math.sin(t)];
							const [px, py] = [(u - x) * c + (v - y) * sn, -(u - x) * sn + (v - y) * c];
							if ((px / s) ** 2 + (py / (s * 0.5)) ** 2 < 1) return 1;
						}
						return 0;
					});
				}
			},
			{
				id: `${P}-rubble`,
				name: 'Angular rubble',
				kind: 'tip',
				size: 128,
				draw: () => {
					const r = rng(451);
					const rocks = Array.from({ length: 11 }, () => {
						const a = r() * Math.PI * 2;
						const d = Math.sqrt(r()) * 0.6;
						return jagged(r, Math.cos(a) * d, Math.sin(a) * d, 0.1 + r() * 0.16, 5 + Math.floor(r() * 3), 0.35);
					});
					return tipField(128, (u, v) => {
						for (const p of rocks) if (inPoly(u, v, p)) return 0.75 + 0.25 * value((u + 1) * 64, (v + 1) * 64, 128, 32, 452);
						return 0;
					});
				}
			},
			{
				id: `${P}-dry`,
				name: 'Dry-brush drag',
				kind: 'tip',
				size: 96,
				draw: () =>
					tipField(96, (u, v) => {
						const body = (1 - smooth(0.7, 0.92, Math.abs(u))) * (1 - smooth(0.6, 0.85, Math.abs(v)));
						// broken streaks running left–right
						return body * levels(fbm((u + 1) * 4, (v + 1) * 48, 96, 32, 2, 0.5, 461), 0.4, 0.7);
					})
			}
		],
		brushes: [
			// ---- construction ----
			brush({
				pack: P, slug: 'construction', name: 'Light construction line',
				description: 'A faint, thin line for the boxes, axes and ellipses under a drawing.',
				size: 1, opacity: 0.3, opacityPressure: 0.5, hardness: 0.85, smoothing: 1.5,
				texture: { grain: `${P}-bond`, grainScale: 1, grainStrength: 0.4 }
			}),
			brush({
				pack: P, slug: 'perspective', name: 'Dotted perspective guide',
				description: 'A heavily smoothed dotted line for perspective guides and horizons you will draw over.',
				size: 1.4, opacity: 0.8, hardness: 1, smoothing: 3, spacing: 0.4
			}),
			brush({
				pack: P, slug: 'ghosting', name: 'Ghosting pass line',
				description: 'Almost invisible at first: go over a line a few times and the right one shows up.',
				size: 1.8, opacity: 0.18, opacityPressure: 0.6, hardness: 0.6, smoothing: 0.8,
				texture: { grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.3 }
			}),
			brush({
				pack: P, slug: 'fineliner', name: 'Concept fine-line pen',
				description: 'A steady technical pen for clean design lines over a rough.',
				size: 0.95, sizePressure: 0.2, opacity: 1, hardness: 1, smoothing: 1.4
			}),

			// ---- gesture ----
			pencil({
				pack: P, slug: 'gesture', name: 'Loose gesture pencil',
				description: 'A soft pencil that swells hugely with pressure: for fast, rhythmic figure gestures.',
				size: 4, sizePressure: 1, opacity: 0.75, hardness: 0.5,
				texture: { grain: 'pic-acg-paper-1', grainScale: 1, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'flowing', name: 'Flowing gesture line',
				description: 'A smoothed, tapering line that flows from thin to thick and back: for lines of action.',
				size: 3, sizePressure: 1, opacity: 1, opacityPressure: 0.2, hardness: 0.9, smoothing: 2
			}),
			pencil({
				pack: P, slug: 'scribbly', name: 'Scribbly thumbnail pencil',
				description: 'A wobbly, searching line for tiny thumbnails where nothing has to be neat.',
				size: 1.8, sizeRandom: 0.3, opacity: 0.7, hardness: 0.6,
				set: { offset_by_random: [1.1], tracking_noise: [1.2] },
				texture: { grain: `${P}-bond`, grainScale: 1, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'brush-pen', name: 'Brush-pen gesture',
				description: 'A brush pen for bold gestures: snaps from hairline to fat with pressure.',
				size: 5, sizePressure: 1, opacity: 1, opacityPressure: 0.6, hardness: 0.45, smoothing: 1,
				texture: { grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.6 },
				set: { radius_logarithmic: [Math.log(5), { pressure: [[0, -2.2], [0.5, -0.6], [1, 0.25]] }] }
			}),
			brush({
				pack: P, slug: 'thumb-marker', name: 'Thumbnail grey marker',
				description: 'A see-through grey marker: overlapping strokes go darker, for quick value thumbnails.',
				size: 5, ratio: 2, angle: 35, opacity: 0.45, hardness: 0.85, spacing: 3,
				set: { opaque_linearize: [0.95] }
			}),

			// ---- ballpoint ----
			brush({
				pack: P, slug: 'ballpoint', name: 'Ballpoint sketch pen',
				description: 'A cheap ballpoint: faint at a touch, inky when pressed, with the odd blob.',
				size: 0.9, sizeRandom: 0.15, opacity: 0.95, opacityPressure: 0.95, hardness: 0.9,
				texture: { grain: `${P}-bond`, grainScale: 1, grainStrength: 0.35 }
			}),
			brush({
				pack: P, slug: 'ballpoint-hatch', name: 'Ballpoint hatch bundle',
				description: 'Three fine ballpoint lines at once for quick hatched tone.',
				size: 0.8, opacity: 0.9, opacityPressure: 0.8, hardness: 0.9,
				texture: { strands: { count: 3, spread: 5, wobble: 0.2, taper: 0.3 } }
			}),
			brush({
				pack: P, slug: 'ballpoint-scribble', name: 'Ballpoint scribble shade',
				description: 'Tight ballpoint scribbles that build into dense, wiry shading.',
				size: 6, spin: true, opacity: 0.8, opacityPressure: 0.7, hardness: 1, spacing: 1.2,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-scribbles' }
			}),

			// ---- blue and red roughs ----
			pencil({
				pack: P, slug: 'blue-rough', name: 'Non-photo blue rough',
				description: 'A light-blue pencil for roughs you ink over: pick a pale blue and sketch freely.',
				size: 2.6, sizePressure: 0.5, opacity: 0.55, hardness: 0.55,
				texture: { grain: 'pic-kr-paper-c-grain', grainScale: 0.8, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'red-rough', name: 'Erasable red rough pencil',
				description: 'A waxy red pencil for animation-style roughs: smooth, soft and even.',
				size: 2.2, sizePressure: 0.5, opacity: 0.7, opacityPressure: 0.6, hardness: 0.6, spacing: 3,
				texture: { grain: 'pic-acg-paper-6', grainScale: 0.6, grainStrength: 0.35 }
			}),
			pencil({
				pack: P, slug: 'blue-tone', name: 'Blue-pencil side tone',
				description: 'The coloured rough pencil laid on its side: soft, quick tone under a sketch.',
				size: 8, follow: true, ratio: 2.4, angle: 90, opacity: 0.6, hardness: 0.3,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-chalk-sparse', grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.4 }
			}),
			brush({
				pack: P, slug: 'red-underdrawing', name: 'Red underdrawing pencil',
				description: 'A hard red pencil for a thin, precise underdrawing beneath final lines.',
				size: 1.2, sizePressure: 0.3, opacity: 0.6, opacityPressure: 0.6, hardness: 0.85,
				texture: { grain: 'pic-oga-paper-1', grainScale: 1, grainStrength: 0.5 }
			}),

			// ---- block-in ----
			brush({
				pack: P, slug: 'hard-block', name: 'Hard-edge block-in',
				description: 'A flat, hard brush with a chipped edge: press lightly for thin cuts and hard for wide blocks of shape.',
				size: 14, sizePressure: 0.8, follow: true, angle: 90, opacity: 1, hardness: 1, spacing: 3,
				set: SOLID,
				texture: { tip: `${P}-flat` }
			}),
			brush({
				pack: P, slug: 'soft-block', name: 'Soft value block-in',
				description: 'A big soft round for blocking in values and light before any detail.',
				base: 'soft', size: 26, opacity: 0.7, spacing: 3
			}),
			brush({
				pack: P, slug: 'chalky-block', name: 'Chalky block-in',
				description: 'A broad, dry, chalky brush: blocks in shapes with texture already in them.',
				size: 14, spin: true, opacity: 0.9, opacityPressure: 0.4, hardness: 0.9, spacing: 1.8,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-chalk', grain: 'pic-kr-rough-canvas', grainScale: 1, grainStrength: 0.35 }
			}),
			brush({
				pack: P, slug: 'shape-fill', name: 'Square shape filler',
				description: 'A big, solid square tip that keeps crisp corners: fills hard-surface silhouettes and flat shapes fast.',
				size: 18, opacity: 1, hardness: 1, spacing: 6, ratio: 1.02, angle: 0,
				set: SOLID,
				texture: { tip: `${P}-square` }
			}),
			brush({
				pack: P, slug: 'value-marker', name: 'Value-study marker',
				description: 'A broad chisel marker that builds darker with each pass, for three-value studies.',
				size: 10, follow: true, ratio: 3, angle: 90, opacity: 0.35, hardness: 0.9, spacing: 3,
				set: { opaque_linearize: [0.95] }
			}),
			brush({
				pack: P, slug: 'ragged', name: 'Ragged silhouette brush',
				description: 'A hard brush with a torn, uneven edge: for rocks, ruins and broken silhouettes.',
				size: 12, sizeRandom: 0.3, spin: true, opacity: 1, hardness: 1, spacing: 1.6,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-square' }
			}),
			brush({
				pack: P, slug: 'rake', name: 'Speedpaint bristle rake',
				description: 'A row of bristles dragged in one stroke: streaky strokes for quick paintovers.',
				size: 12, follow: true, angle: 90, opacity: 0.85, opacityPressure: 0.5, hardness: 1, spacing: 4,
				set: SOLID,
				texture: { tip: `${P}-rake` }
			}),
			brush({
				pack: P, slug: 'dry-drag', name: 'Dry-brush texture drag',
				description: 'A nearly dry brush dragged across: broken streaks for wood, fur and weathered surfaces.',
				size: 12, follow: true, angle: 0, opacity: 0.9, opacityPressure: 0.5, hardness: 1, spacing: 3,
				set: SOLID,
				texture: { tip: `${P}-dry`, grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.3 }
			}),

			// ---- texture sketchers ----
			brush({
				pack: P, slug: 'foliage', name: 'Foliage clump sketcher',
				description: 'Scatters clumps of little leaves: sketch trees and bushes in a few strokes.',
				size: 14, sizeRandom: 0.4, spin: true, scatter: 0.45, spacing: 1.4, opacity: 1, hardness: 1,
				jitter: { light: 0.2 },
				texture: { tip: `${P}-foliage` }
			}),
			brush({
				pack: P, slug: 'rubble', name: 'Rubble and rock sketcher',
				description: 'Scatters angular stones and chips for ground, walls and rubble.',
				size: 12, sizeRandom: 0.5, spin: true, scatter: 0.5, spacing: 1.3, opacity: 1, hardness: 1,
				jitter: { light: 0.25 },
				texture: { tip: `${P}-rubble` }
			}),
			brush({
				pack: P, slug: 'cloud', name: 'Cloud mass sketcher',
				description: 'Billowing, soft puffs for sketching clouds, smoke and dust quickly.',
				size: 16, sizeRandom: 0.4, spin: true, scatter: 0.4, spacing: 1.2, opacity: 0.6, hardness: 0.8,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-smoke' }
			}),
			brush({
				pack: P, slug: 'grass', name: 'Grass stroke sketcher',
				description: 'A bundle of tapering strokes for grass, hair and fur at sketch stage.',
				size: 0.6, sizePressure: 0.6, opacity: 1, hardness: 0.9,
				texture: { strands: { count: 5, spread: 20, wobble: 0.8, taper: 0.9 } }
			}),
			brush({
				pack: P, slug: 'speckle', name: 'Speckle texture sketcher',
				description: 'A broad brush of fine speckle for stone, concrete and sand surfaces.',
				base: 'soft', size: 20, opacity: 0.9, spacing: 3,
				texture: { grain: 'pic-kr-sand', grainScale: 1.4, grainStrength: 1 }
			}),
			brush({
				pack: P, slug: 'scratches', name: 'Scratch texture sketcher',
				description: 'Random thin scratches for worn metal, scuffs and grunge.',
				size: 12, sizeRandom: 0.5, spin: true, scatter: 0.6, spacing: 1.4, opacity: 0.9, hardness: 1,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-spike' }
			}),

			// ---- quick shaders ----
			brush({
				pack: P, slug: 'soft-shade', name: 'Quick soft shade',
				description: 'A soft, light shader for fast form shading that builds up gently.',
				size: 14, sizePressure: 0.4, opacity: 0.4, opacityPressure: 0.6, hardness: 0.15, spacing: 3
			}),
			brush({
				pack: P, slug: 'hatch-shade', name: 'Quick hatch shader',
				description: 'Shades in fine, broken diagonal hatching, as if drawn fast by hand.',
				base: 'soft', size: 20, opacity: 0.9, spacing: 3,
				texture: { grain: `${P}-hatch`, grainScale: 1, grainStrength: 1 }
			}),
			pencil({
				pack: P, slug: 'pencil-shade', name: 'Quick pencil tone shader',
				description: 'Wide, grainy pencil tone: rough in shadows without drawing every line.',
				size: 10, opacity: 0.55, hardness: 0.3,
				set: { offset_by_random: [0.3] },
				texture: { grain: 'pic-oga-paper-3', grainScale: 1, grainStrength: 0.8 }
			}),
			brush({
				pack: P, slug: 'cel-shadow', name: 'Hard cel shadow shader',
				description: 'A flat, hard-edged, see-through shadow tone for cel-style shading.',
				size: 12, opacity: 0.55, hardness: 1, spacing: 4,
				set: SOLID
			}),
			brush({
				pack: P, slug: 'smear', name: 'Concept smear blender',
				description: 'A loaded smear that pushes and mixes block-in colours while laying down a little paint.',
				size: 11, opacity: 0.9, hardness: 0.8, spacing: 2, smudge: 0.6,
				set: { smudge_length: [0.5] },
				texture: { tip: 'pic-kr-tip-bristles' }
			})
		]
	}
];
