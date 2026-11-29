/**
 * Charcoal & conté: vine, willow and compressed charcoal, charcoal pencils, white
 * charcoal, conté sticks and pencils, sanguine, and charcoal dust and smudges.
 */
import { brush, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, rng, smooth } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'charcoal-conte';

/** a tip picture from f(u, v) over −1…1 */
const tipField = (size: number, f: (u: number, v: number) => number) =>
	drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size);

/** a brush on the pencil base, its opacity read as the stroke's (not each dab's) */
const pencil = (s: Omit<Spec, 'base'>) =>
	brush({ ...s, base: 'pencil', set: { opaque_linearize: [0.45], ...s.set } });
/** for tip pictures that cover only part of the dab: each dab stronger */
const SOLID = { opaque_linearize: [0.35] as [number] };

/** a cluster of `n` seeded flecks inside radius `reach` */
function flecks(seed: number, n: number, reach: number, r0: number, r1: number) {
	const r = rng(seed);
	return Array.from({ length: n }, () => {
		const a = r() * Math.PI * 2;
		const d = Math.sqrt(r()) * reach;
		const rx = r0 + r() * (r1 - r0);
		return [Math.cos(a) * d, Math.sin(a) * d, rx, rx * (0.5 + r() * 0.8), r() * Math.PI, 0.5 + r() * 0.5];
	});
}
const inFlecks = (fs: number[][], u: number, v: number) => {
	let s = 0;
	for (const [x, y, rx, ry, t, k] of fs) {
		const [c, sn] = [Math.cos(t), Math.sin(t)];
		const [px, py] = [(u - x) * c + (v - y) * sn, -(u - x) * sn + (v - y) * c];
		if ((px / rx) ** 2 + (py / ry) ** 2 < 1) s = Math.max(s, k);
	}
	return s;
};

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Charcoal & conté',
		description:
			'Vine, willow and compressed charcoal, charcoal pencils, white charcoal, conté, sanguine and smudges.',
		textures: [
			{
				// paper crumpled and flattened: facets at different tilts, sharp raised creases
				id: `${P}-crumpled`,
				name: 'Crumpled and flattened sheet',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						const wx = x + 8 * (fbm(x, y, 256, 4, 2, 0.5, 951) - 0.5);
						const wy = y + 8 * (fbm(x, y, 256, 4, 2, 0.5, 952) - 0.5);
						const big = worley(wx, wy, 256, 5, 953, true);
						const small = worley(wx * 1 + 7, wy, 256, 11, 954, true);
						const crease = Math.max(smooth(0.07, 0, big), 0.7 * smooth(0.05, 0, small));
						// facets lit unevenly: lighter towards their creases, broad soft patches across
						const facet = 0.7 * fbm(x, y, 256, 6, 2, 0.5, 955) + 0.3 * smooth(0.25, 0, big);
						const grit = white(x, y, 956);
						return clamp01(0.08 + 0.3 * facet + 0.15 * grit + 0.75 * crease);
					}, 256)
			},
			{
				id: `${P}-ingres`,
				name: 'Ingres laid sheet',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						// fine laid lines across, a chain line every 64 px down
						const laid = 0.55 + 0.45 * Math.sin((y / 4) * Math.PI) ** 2;
						const chain = 1 - 0.35 * (1 - smooth(0, 3, Math.abs((x % 64) - 32)));
						return clamp01(laid * chain * (0.55 + 0.6 * fbm(x, y, 256, 32, 3, 0.5, 201)));
					}, 256)
			},
			{
				id: `${P}-rough-sheet`,
				name: 'Charcoal drawing sheet',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField(
						(x, y) => levels((1 - worley(x, y, 256, 36, 211)) * 0.6 + fbm(x, y, 256, 16, 4, 0.55, 212) * 0.5, 0.3, 0.85),
						256
					)
			},
			{
				id: `${P}-smoke`,
				name: 'Charcoal haze',
				kind: 'grain',
				size: 256,
				draw: () => drawField((x, y) => levels(fbm(x, y, 256, 4, 5, 0.55, 221), 0.25, 0.75), 256)
			},
			{
				id: `${P}-vine`,
				name: 'Vine twig end',
				kind: 'tip',
				size: 64,
				draw: () => {
					const fs = flecks(231, 40, 0.65, 0.06, 0.18);
					return tipField(64, (u, v) => {
						const core = (1 - smooth(0.35, 0.8, Math.hypot(u, v))) * (0.4 + 0.6 * value((u + 1) * 32, (v + 1) * 32, 64, 16, 232));
						return Math.max(core, inFlecks(fs, u, v) * 0.8);
					});
				}
			},
			{
				id: `${P}-willow`,
				name: 'Willow stick grain',
				kind: 'tip',
				size: 128,
				draw: () =>
					tipField(128, (u, v) => {
						const body = (1 - smooth(0.75, 0.92, Math.abs(u))) * (1 - smooth(0.3, 0.42, Math.abs(v)));
						// the wood's grain: streaks along the stick's length
						const streak = levels(value((u + 1) * 64, (v + 1) * 4, 128, 48, 241), 0.2, 0.75);
						return body * streak;
					})
			},
			{
				id: `${P}-block`,
				name: 'Compressed stick end',
				kind: 'tip',
				size: 96,
				draw: () => {
					const chips = flecks(251, 14, 0.75, 0.08, 0.2);
					return tipField(96, (u, v) => {
						const sq = (1 - smooth(0.62, 0.7, Math.abs(u))) * (1 - smooth(0.62, 0.7, Math.abs(v)));
						return clamp01(sq * (1 - inFlecks(chips, u, v) * 0.9) + 0.0);
					});
				}
			},
			{
				id: `${P}-conte`,
				name: 'Conté stick tip',
				kind: 'tip',
				size: 96,
				draw: () =>
					tipField(96, (u, v) => {
						const sq = (1 - smooth(0.6, 0.66, Math.abs(u))) * (1 - smooth(0.6, 0.66, Math.abs(v)));
						return sq * (0.65 + 0.35 * value((u + 1) * 48, (v + 1) * 48, 96, 24, 261));
					})
			},
			{
				id: `${P}-dust`,
				name: 'Charcoal dust fall',
				kind: 'tip',
				size: 96,
				draw: () => {
					const fs = flecks(271, 220, 0.9, 0.008, 0.035);
					return tipField(96, (u, v) => inFlecks(fs, u, v));
				}
			},
			{
				id: `${P}-towel`,
				name: 'Paper towel smear',
				kind: 'tip',
				size: 96,
				draw: () =>
					tipField(96, (u, v) => {
						const body = 1 - smooth(0.5, 0.9, Math.hypot(u * 0.7, v));
						const streak = 0.35 + 0.65 * value((u + 1) * 4, (v + 1) * 48, 96, 32, 281);
						return body * streak;
					})
			}
		],
		brushes: [
			// ---- vine and willow ----
			pencil({
				pack: P, slug: 'vine-twig', name: 'Thin vine charcoal twig',
				description: 'A slim twig of vine charcoal: pale, breathy lines that brush off easily, for first lay-ins.',
				size: 2.6, sizePressure: 0.4, opacity: 0.5, hardness: 0.5,
				set: SOLID,
				texture: { tip: `${P}-vine`, grain: `${P}-ingres`, grainScale: 1, grainStrength: 0.6 }
			}),
			pencil({
				pack: P, slug: 'vine-chunky', name: 'Chunky vine charcoal',
				description: 'A thick vine stick: soft, broken grey strokes with crumbs at the edge.',
				size: 5.5, sizeRandom: 0.3, opacity: 0.6, hardness: 0.4,
				set: { ...SOLID, offset_by_random: [0.4] },
				texture: { tip: 'pic-kr-tip-chalk-sparse', grain: `${P}-rough-sheet`, grainScale: 1, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'willow-point', name: 'Willow charcoal stick',
				description: 'The end of a willow stick: a dark, woody line with streaks from the grain of the wood.',
				size: 4.5, sizePressure: 0.4, follow: true, angle: 0, opacity: 0.8, opacityPressure: 0.6, hardness: 0.8, spacing: 4,
				set: SOLID,
				texture: { tip: `${P}-willow`, grain: `${P}-rough-sheet`, grainScale: 1, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'willow-side', name: 'Willow charcoal broadside',
				description: 'Willow laid on its side and dragged: a wide band of streaky tone.',
				size: 13, follow: true, angle: 90, opacity: 0.65, opacityPressure: 0.6, hardness: 0.8, spacing: 4,
				set: SOLID,
				texture: { tip: `${P}-willow`, grain: 'pic-acg-paper-6', grainScale: 1, grainStrength: 0.45 }
			}),
			pencil({
				pack: P, slug: 'willow-scratch', name: 'Scratchy willow sketch',
				description: 'Fast, nervous willow lines that wander a little: for lively gesture drawing.',
				size: 2.4, sizeRandom: 0.5, opacity: 0.7, hardness: 0.6,
				set: { offset_by_random: [0.7], tracking_noise: [0.9] },
				texture: { grain: 'pic-kr-paper-c-grain', grainScale: 1, grainStrength: 0.6 }
			}),

			// ---- compressed ----
			brush({
				pack: P, slug: 'compressed-end', name: 'Compressed charcoal block',
				description: 'The squared end of a compressed stick: velvety blacks with chipped corners.',
				size: 6, follow: true, angle: 0, opacity: 0.95, opacityPressure: 0.4, hardness: 0.9, spacing: 4,
				set: SOLID,
				texture: { tip: `${P}-block`, grain: 'pic-oga-paper-4', grainScale: 1, grainStrength: 0.45 }
			}),
			brush({
				pack: P, slug: 'compressed-side', name: 'Compressed charcoal broadside',
				description: 'A compressed stick dragged flat: dense, even dark bands that hold the paper texture.',
				size: 15, follow: true, ratio: 3, angle: 90, opacity: 0.85, opacityPressure: 0.5, hardness: 0.7, spacing: 3,
				texture: { grain: `${P}-ingres`, grainScale: 1.2, grainStrength: 0.65 }
			}),
			brush({
				pack: P, slug: 'compressed-crumbs', name: 'Compressed charcoal crumbs',
				description: 'Bits broken off a compressed stick and ground in: scattered black chips.',
				size: 4, sizeRandom: 0.6, spin: true, scatter: 1.8, spacing: 0.7, opacity: 1, hardness: 1,
				texture: { tip: 'pic-kr-tip-chalk-hard' }
			}),
			brush({
				pack: P, slug: 'snapped-stub', name: 'Snapped charcoal stub',
				description: 'A broken-off stub of charcoal: chunky, uneven marks that change as it rolls.',
				size: 6, sizePressure: 0.5, spin: true, opacity: 0.85, opacityPressure: 0.5, hardness: 0.9, spacing: 2.5,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-chalk', grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.4 }
			}),

			// ---- charcoal pencils ----
			brush({
				pack: P, slug: 'pencil-soft', name: 'Soft charcoal pencil',
				description: 'A soft charcoal pencil: deep, matt black lines with a grainy edge.',
				size: 2.6, sizePressure: 0.6, opacity: 0.9, opacityPressure: 0.6, hardness: 0.6, spacing: 3,
				texture: { grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.8 }
			}),
			pencil({
				pack: P, slug: 'pencil-hard', name: 'Hard charcoal pencil',
				description: 'A harder charcoal pencil that holds a point: crisp, dark-grey detail with a dusty edge.',
				size: 1.8, sizePressure: 0.4, opacity: 0.75, hardness: 0.75,
				set: { offset_by_random: [0.25] },
				texture: { grain: `${P}-ingres`, grainScale: 1, grainStrength: 0.7 }
			}),
			pencil({
				pack: P, slug: 'pencil-ingres', name: 'Charcoal pencil on laid sheet',
				description: 'A charcoal pencil on laid paper: fine lines striped by the paper’s ribs.',
				size: 3, sizePressure: 0.5, opacity: 0.85, hardness: 0.5,
				texture: { grain: `${P}-ingres`, grainScale: 1, grainStrength: 0.85 }
			}),
			brush({
				pack: P, slug: 'gesture', name: 'Charcoal gesture stroke',
				description: 'Hairline at a touch, thick and black when pressed: for fast figure gestures.',
				size: 6, sizePressure: 1, opacity: 0.9, opacityPressure: 0.3, hardness: 0.7, spacing: 3,
				texture: { grain: 'pic-acg-paper-6', grainScale: 1, grainStrength: 0.5 }
			}),

			// ---- white charcoal ----
			brush({
				pack: P, slug: 'white-pencil', name: 'White charcoal pencil',
				description: 'Chalky white charcoal for highlights on toned paper: opaque, dry and grainy.',
				size: 2.5, sizePressure: 0.4, opacity: 1, opacityPressure: 0.5, hardness: 0.7, spacing: 3,
				texture: { grain: 'pic-acg-paper-2', grainScale: 1, grainStrength: 0.55, tip: 'pic-kr-tip-chalk' }
			}),
			brush({
				pack: P, slug: 'white-glints', name: 'White charcoal glints',
				description: 'Little flecks of white charcoal for sparkle and catch-lights: tap or drag.',
				size: 2.5, sizeRandom: 0.6, spin: true, scatter: 1.5, spacing: 0.6, opacity: 1, hardness: 1,
				texture: { tip: 'pic-kr-tip-chalk-hard' }
			}),

			// ---- conté ----
			brush({
				pack: P, slug: 'conte-end', name: 'Conté square end',
				description: 'The end of a square conté stick: firm, waxy-chalky lines with square corners.',
				size: 4, follow: true, angle: 45, opacity: 1, opacityPressure: 0.5, hardness: 0.9, spacing: 4,
				set: SOLID,
				texture: { tip: `${P}-conte`, grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 1 }
			}),
			brush({
				pack: P, slug: 'conte-broadside', name: 'Conté broadside sweep',
				description: 'The long side of a conté stick: a wide, flat band that turns as you turn.',
				size: 12, follow: true, ratio: 4, angle: 90, opacity: 0.75, opacityPressure: 0.5, hardness: 0.85, spacing: 3.5,
				texture: { grain: 'pic-oga-paper-1', grainScale: 1, grainStrength: 0.65 }
			}),
			brush({
				pack: P, slug: 'conte-corner', name: 'Conté corner edge',
				description: 'The sharp corner of the stick at a fixed angle: thick and thin from the stroke’s direction.',
				size: 5, ratio: 5, angle: 40, opacity: 0.9, opacityPressure: 0.4, hardness: 0.95,
				texture: { grain: 'pic-kr-paper-c-grain', grainScale: 1, grainStrength: 0.5 }
			}),
			pencil({
				pack: P, slug: 'conte-pencil', name: 'Conté pencil',
				description: 'Conté in a wooden pencil: a smooth, slightly waxy line on pastel paper.',
				size: 2.2, sizePressure: 0.5, opacity: 0.85, hardness: 0.7,
				texture: { grain: 'pic-acg-paper-6', grainScale: 0.8, grainStrength: 0.6 }
			}),

			// ---- sanguine ----
			brush({
				pack: P, slug: 'sanguine-stick', name: 'Sanguine chalk stick',
				description: 'Red-earth chalk for old-master drawing: soft, warm and a touch uneven.',
				size: 4, sizePressure: 0.4, sizeRandom: 0.2, opacity: 0.8, opacityPressure: 0.6, hardness: 0.6, spacing: 3,
				jitter: { light: 0.12 },
				texture: { grain: 'pic-oga-paper-1', grainScale: 1.2, grainStrength: 0.7, tip: `${P}-vine` }
			}),
			brush({
				pack: P, slug: 'sanguine-hatch', name: 'Sanguine parallel hatching',
				description: 'Five fine chalk hatching lines in one stroke, the classic way to model form in red chalk.',
				size: 1.2, opacity: 0.75, opacityPressure: 0.5, hardness: 0.7,
				texture: { strands: { count: 5, spread: 9, wobble: 0.1, taper: 0.7 }, grain: 'pic-oga-paper-1', grainScale: 1, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'sanguine-wash', name: 'Sanguine water wash',
				description: 'Sanguine dust touched with water: a soft, granular earth-red wash.',
				size: 10, opacity: 0.55, opacityPressure: 0.5, hardness: 0.5, spacing: 3.5,
				texture: { grain: `${P}-rough-sheet`, grainScale: 1, grainStrength: 0.3, wash: { edge: 0.35, bleed: 0.1, granulation: 0.7 } }
			}),

			// ---- dust, smudges and tone ----
			brush({
				pack: P, slug: 'dust-cloud', name: 'Charcoal dust haze',
				description: 'Powdered charcoal patted on with a pad: smoky, uneven tone for atmosphere.',
				base: 'soft', size: 28, opacity: 0.7, spacing: 3,
				texture: { grain: `${P}-smoke`, grainScale: 0.8, grainStrength: 0.9 }
			}),
			brush({
				pack: P, slug: 'dust-fall', name: 'Falling charcoal dust',
				description: 'Charcoal dust tapped off the stick: a fine scatter of black specks.',
				size: 12, sizeRandom: 0.4, spin: true, scatter: 0.8, spacing: 0.8, opacity: 0.85, hardness: 1,
				texture: { tip: `${P}-dust` }
			}),
			brush({
				pack: P, slug: 'powder-mop', name: 'Charcoal powder mop',
				description: 'A soft mop brush loaded with charcoal powder: streaky, see-through sweeps.',
				size: 14, spin: true, opacity: 0.5, opacityPressure: 0.6, hardness: 0.7, spacing: 2,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-smoke', grain: `${P}-smoke`, grainScale: 1, grainStrength: 0.4 }
			}),
			brush({
				pack: P, slug: 'toned-ground', name: 'Charcoal toned ground',
				description: 'Lays a mid-grey charcoal ground to rub and lift lights out of.',
				base: 'soft', size: 26, opacity: 0.6, spacing: 2.5,
				texture: { grain: 'pic-acg-paper-4', grainScale: 1, grainStrength: 0.65 }
			}),
			brush({
				pack: P, slug: 'finger', name: 'Charcoal finger smudge',
				description: 'A charcoal-black fingertip: smears what is there and leaves a soft grey print.',
				size: 9, opacity: 0.85, hardness: 0.4, spacing: 2, smudge: 0.7,
				set: { smudge_length: [0.3] },
				texture: { grain: `${P}-ingres`, grainScale: 1, grainStrength: 0.35 }
			}),
			brush({
				pack: P, slug: 'towel', name: 'Paper towel charcoal smear',
				description: 'A folded paper towel dragged through charcoal: long, streaky smears.',
				size: 12, follow: true, angle: 0, opacity: 0.8, hardness: 0.6, spacing: 2, smudge: 0.75,
				set: { smudge_length: [0.15] },
				texture: { tip: `${P}-towel` }
			}),
			brush({
				pack: P, slug: 'chamois', name: 'Charcoal chamois wipe',
				description: 'A charcoal-stained chamois: knocks back and blends large areas into a soft haze.',
				size: 10, opacity: 0.6, hardness: 0.15, spacing: 2, smudge: 0.6,
				set: { smudge_length: [0.9] }
			}),
			brush({
				pack: P, slug: 'smudgy-line', name: 'Smudgy charcoal line',
				description: 'A soft line that drags a little of itself along, as charcoal does under the hand.',
				size: 3.5, sizePressure: 0.5, opacity: 0.9, opacityPressure: 0.5, hardness: 0.5, spacing: 2, smudge: 0.3,
				set: { smudge_length: [0.85] },
				texture: { grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.4 }
			}),
			brush({
				pack: P, slug: 'blend-tone', name: 'Blended charcoal tone',
				description: 'A big, soft brush for smooth charcoal gradients that still show the paper.',
				base: 'soft', size: 24, opacity: 0.5, spacing: 3,
				texture: { grain: 'pic-kr-paper-torchon', grainScale: 0.8, grainStrength: 0.8 }
			}),

			// ---- marks and papers ----
			brush({
				pack: P, slug: 'hatching', name: 'Rough charcoal hatching',
				description: 'Three loose, grainy charcoal lines in each stroke for fast tone.',
				size: 1.8, opacity: 0.8, opacityPressure: 0.5, hardness: 0.6,
				texture: { strands: { count: 3, spread: 7, wobble: 0.45, taper: 0.4 }, grain: `${P}-rough-sheet`, grainScale: 1, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'scribble-tone', name: 'Charcoal scribble tone',
				description: 'Tangled scribbles of charcoal that build up into a lively, loose tone.',
				size: 8, follow: true, angle: 0, opacity: 0.9, opacityPressure: 0.5, hardness: 1, spacing: 1.4,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-scribbles', grain: `${P}-rough-sheet`, grainScale: 1, grainStrength: 0.8 }
			}),
			pencil({
				pack: P, slug: 'newsprint', name: 'Charcoal on newsprint',
				description: 'Charcoal on a cheap newsprint pad: fibrous, smoky and quick.',
				size: 4, sizePressure: 0.5, opacity: 0.8, hardness: 0.45,
				texture: { grain: 'pic-acg-paper-4', grainScale: 1, grainStrength: 0.75 }
			}),
			brush({
				pack: P, slug: 'crumpled', name: 'Charcoal on crumpled paper',
				description: 'Charcoal rubbed over paper that was crumpled and flattened: catches every crease.',
				base: 'soft', size: 18, opacity: 1, spacing: 3,
				texture: { grain: `${P}-crumpled`, grainScale: 1, grainStrength: 1 }
			})
		]
	}
];
