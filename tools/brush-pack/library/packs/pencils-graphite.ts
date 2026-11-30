/**
 * Pencils & graphite: the grades from 6H to 9B, mechanical and carpenter pencils,
 * graphite sticks and powder, stumps and kneaded erasers, each on its own paper.
 */
import { brush, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, rng, smooth } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'pencils-graphite';

/** a tip picture from f(u, v) over −1…1 */
const tipField = (size: number, f: (u: number, v: number) => number) =>
	drawField((x, y) => f(((x + 0.5) / size) * 2 - 1, ((y + 0.5) / size) * 2 - 1), size);

/** a brush on the pencil base, its opacity read as the stroke's (not each dab's) */
const pencil = (s: Omit<Spec, 'base'>) =>
	brush({ ...s, base: 'pencil', set: { opaque_linearize: [0.45], ...s.set } });
/** for tip pictures that cover only part of the dab: each dab stronger */
const SOLID = { opaque_linearize: [0.35] as [number] };

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Pencils & graphite',
		description:
			'Graphite from 6H to 9B, mechanical and carpenter pencils, sticks, powder, stumps and kneaded erasers on many papers.',
		textures: [
			{
				id: `${P}-cold-press`,
				name: 'Cold-press drawing tooth',
				kind: 'grain',
				size: 256,
				draw: () => drawField((x, y) => levels(fbm(x, y, 256, 16, 4, 0.55, 11), 0.28, 0.72), 256)
			},
			{
				id: `${P}-bristol`,
				name: 'Bristol board',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => 0.72 + 0.28 * levels(fbm(x, y, 256, 32, 3, 0.55, 3) * 0.6 + white(x, y, 4) * 0.4, 0.2, 0.8), 256)
			},
			{
				id: `${P}-newsprint`,
				name: 'Newsprint fibres',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						const streak = value(x, y * 6, 256, 24, 21);
						const flecks = worley(x, y, 256, 40, 22) < 0.12 ? 0.35 : 1;
						return levels(streak * 0.7 + value(x, y, 256, 32, 23) * 0.3, 0.25, 0.75) * flecks;
					}, 256)
			},
			{
				id: `${P}-vellum`,
				name: 'Drafting vellum',
				kind: 'grain',
				size: 128,
				draw: () => drawField((x, y) => 0.8 + 0.2 * levels(fbm(x, y, 128, 8, 4, 0.55, 31), 0.25, 0.75), 128)
			},
			{
				id: `${P}-sketchbook`,
				name: 'Sketchbook cartridge',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						const w = worley(x, y, 256, 48, 41);
						return levels(w * 0.8 + fbm(x, y, 256, 32, 2, 0.5, 42) * 0.4, 0.15, 0.75);
					}, 256)
			},
			{
				id: `${P}-lead`,
				name: 'Sharpened lead',
				kind: 'tip',
				size: 64,
				draw: () =>
					tipField(64, (u, v) => {
						const d = Math.hypot(u, v);
						const n = levels(fbm((u + 1) * 32, (v + 1) * 32, 64, 4, 4, 0.55, 51), 0.25, 0.75);
						return (1 - smooth(0.55, 0.95, d)) * (0.55 + 0.45 * n);
					})
			},
			{
				id: `${P}-chisel`,
				name: 'Carpenter lead',
				kind: 'tip',
				size: 96,
				draw: () =>
					tipField(96, (u, v) => {
						const inside = (1 - smooth(0.82, 0.92, Math.abs(u))) * (1 - smooth(0.36, 0.46, Math.abs(v)));
						return inside;
					})
			},
			{
				id: `${P}-stick`,
				name: 'Graphite stick side',
				kind: 'tip',
				size: 128,
				draw: () =>
					tipField(128, (u, v) => {
						const box = (1 - smooth(0.85, 0.95, Math.abs(u))) * (1 - smooth(0.4, 0.55, Math.abs(v)));
						// streaks across the stick (they run along the stroke)
						const streak = value((u + 1) * 64, (v + 1) * 8, 128, 64, 71);
						return box * levels(streak, 0.15, 0.8);
					})
			},
			{
				id: `${P}-powder`,
				name: 'Graphite powder pinch',
				kind: 'tip',
				size: 96,
				draw: () => {
					const r = rng(81);
					const dots = Array.from({ length: 140 }, () => {
						const a = r() * Math.PI * 2;
						const d = Math.sqrt(r()) * 0.85;
						return [Math.cos(a) * d, Math.sin(a) * d, 0.015 + r() * 0.04, 0.4 + r() * 0.6];
					});
					return tipField(96, (u, v) => {
						let s = 0;
						for (const [x, y, rr, k] of dots) if ((u - x) ** 2 + (v - y) ** 2 < rr * rr) s = Math.max(s, k);
						return s;
					});
				}
			},
			{
				id: `${P}-stump`,
				name: 'Paper stump tip',
				kind: 'tip',
				size: 96,
				draw: () =>
					tipField(96, (u, v) => {
						const d = Math.hypot(u, v);
						const a = Math.atan2(v, u);
						const fibre = 0.6 + 0.4 * Math.sin(a * 23 + d * 9) * Math.sin(a * 7);
						return (1 - smooth(0.3, 0.92, d)) * fibre;
					})
			},
			{
				id: `${P}-kneaded`,
				name: 'Kneaded putty lump',
				kind: 'tip',
				size: 96,
				draw: () =>
					tipField(96, (u, v) => {
						const a = Math.atan2(v, u);
						const edge = 0.72 + 0.12 * Math.sin(a * 3 + 1) + 0.07 * Math.sin(a * 7 + 2);
						const n = fbm((u + 1) * 48, (v + 1) * 48, 96, 8, 3, 0.5, 91);
						return clamp01((1 - smooth(edge - 0.15, edge, Math.hypot(u, v))) * (0.5 + n));
					})
			}
		],
		brushes: [
			// ---- the grades, hard to soft ----
			pencil({
				pack: P, slug: '6h', name: '6H drafting pencil',
				description: 'The hardest lead: a pale, hair-thin, even line for guidelines that barely show.',
				size: 1.1, opacity: 0.22, hardness: 0.95, smoothing: 1.5,
				set: { offset_by_random: [0.05] },
				texture: { grain: `${P}-vellum`, grainScale: 1, grainStrength: 0.4 }
			}),
			pencil({
				pack: P, slug: '4h', name: '4H technical pencil',
				description: 'A hard, crisp grey line for technical drawing and careful layouts.',
				size: 1.3, sizePressure: 0.2, opacity: 0.3, hardness: 0.9,
				set: { offset_by_random: [0.1] },
				texture: { grain: `${P}-bristol`, grainScale: 1, grainStrength: 0.6 }
			}),
			pencil({
				pack: P, slug: '2h', name: '2H layout pencil',
				description: 'A light, clean line that picks out the stripes of laid paper.',
				size: 1.6, sizePressure: 0.3, opacity: 0.38, hardness: 0.8,
				texture: { grain: 'pic-acg-paper-2', grainScale: 0.8, grainStrength: 0.7 }
			}),
			pencil({
				pack: P, slug: 'h', name: 'H writing pencil',
				description: 'A firm, mid-grey pencil for notes and neat outlines on rag paper.',
				size: 1.9, sizePressure: 0.35, opacity: 0.46, hardness: 0.7,
				texture: { grain: 'pic-oga-paper-1', grainScale: 1, grainStrength: 0.55 }
			}),
			brush({
				pack: P, slug: 'f', name: 'F fine-point pencil',
				description: 'Between hard and soft: holds a sharp point for fine detail without going grey.',
				base: 'round', size: 1.5, sizePressure: 0.5, opacity: 0.75, opacityPressure: 0.6, hardness: 0.85,
				smoothing: 1,
				texture: { grain: 'pic-acg-paper-1', grainScale: 1, grainStrength: 0.45 }
			}),
			pencil({
				pack: P, slug: 'hb', name: 'HB everyday pencil',
				description: 'The middle grade: an all-round line that lightens and thins as you ease off.',
				size: 2.3, sizePressure: 0.45, opacity: 0.58, hardness: 0.6,
				texture: { grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.6, tip: `${P}-lead` }
			}),
			pencil({
				pack: P, slug: '2b', name: '2B drawing pencil',
				description: 'A soft, dark drawing pencil that catches the tooth of the paper.',
				size: 2.8, sizePressure: 0.5, opacity: 0.68, hardness: 0.55,
				texture: { grain: 'pic-oga-paper-2', grainScale: 1, grainStrength: 0.7 }
			}),
			pencil({
				pack: P, slug: '3b', name: '3B shading pencil',
				description: 'Soft enough to shade smoothly; on fine-grain drawing paper it leaves a light stipple.',
				size: 3.4, sizePressure: 0.4, opacity: 0.55, hardness: 0.5,
				texture: { grain: 'pic-kr-paper-c-grain', grainScale: 1.1, grainStrength: 0.8 }
			}),
			pencil({
				pack: P, slug: '4b', name: '4B sketching pencil',
				description: 'Rich darks from a blunt soft lead, broadening a lot as you press.',
				size: 4, sizePressure: 0.8, opacity: 0.78, hardness: 0.5,
				texture: { grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.65, tip: `${P}-lead` }
			}),
			pencil({
				pack: P, slug: '5b', name: '5B mottled-paper pencil',
				description: 'A soft lead on mottled paper: velvety darks with a cloudy break-up.',
				size: 4.5, sizePressure: 0.4, opacity: 0.82, hardness: 0.45,
				texture: { grain: 'pic-oga-paper-3', grainScale: 1.3, grainStrength: 0.75 }
			}),
			pencil({
				pack: P, slug: '6b', name: '6B art pencil',
				description: 'A thick, soft lead on cold-press paper: dark strokes full of white tooth.',
				size: 5, sizePressure: 0.5, opacity: 0.88, hardness: 0.45,
				texture: { grain: `${P}-cold-press`, grainScale: 1, grainStrength: 0.85 }
			}),
			pencil({
				pack: P, slug: '8b', name: '8B dense pencil',
				description: 'Very soft and very black; the lead crumbles a little at the edge of each stroke.',
				size: 5.5, sizePressure: 0.4, sizeRandom: 0.2, opacity: 0.95, hardness: 0.4,
				texture: { grain: 'pic-kr-hard-grain', grainScale: 1, grainStrength: 0.6, tip: 'pic-kr-tip-chalk' }
			}),
			brush({
				pack: P, slug: '9b', name: '9B buttery pencil',
				description: 'The softest grade: lays down a near-black that smears slightly as you go.',
				base: 'round', size: 6, sizePressure: 0.5, opacity: 0.9, opacityPressure: 0.5, hardness: 0.45,
				smudge: 0.25, spacing: 2,
				texture: { grain: `${P}-sketchbook`, grainScale: 1.2, grainStrength: 0.55 }
			}),

			// ---- mechanical and lead holders ----
			brush({
				pack: P, slug: 'mech-03', name: '0.3 mm mechanical pencil',
				description: 'A hair-fine lead that never changes width: for tiny detail and lettering.',
				base: 'round', size: 0.8, opacity: 0.7, opacityPressure: 0.7, hardness: 1, smoothing: 1.2,
				texture: { grain: `${P}-bristol`, grainScale: 1, grainStrength: 0.3 }
			}),
			brush({
				pack: P, slug: 'mech-05', name: '0.5 mm mechanical pencil',
				description: 'The standard fine lead: an even line, darker the harder you press.',
				base: 'round', size: 1.25, opacity: 0.85, opacityPressure: 0.85, hardness: 0.9,
				texture: { grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.7 }
			}),
			brush({
				pack: P, slug: 'mech-07', name: '0.7 mm soft-lead mechanical',
				description: 'A thicker 2B mechanical lead: steady width, soft and slightly grainy.',
				base: 'round', size: 1.8, opacity: 0.8, opacityPressure: 0.6, hardness: 0.75, spacing: 3,
				texture: { grain: 'pic-oga-paper-2', grainScale: 0.8, grainStrength: 0.6 }
			}),
			pencil({
				pack: P, slug: 'lead-holder', name: '2 mm clutch lead holder',
				description: 'A thick lead sharpened to a cone: fine at the tip, broad when leant on.',
				size: 3, sizePressure: 1, opacity: 0.65, hardness: 0.7,
				set: { offset_by_random: [0.15] },
				texture: { grain: `${P}-sketchbook`, grainScale: 0.9, grainStrength: 0.6, tip: `${P}-lead` }
			}),

			// ---- carpenter pencils and sticks ----
			brush({
				pack: P, slug: 'carpenter-flat', name: 'Carpenter pencil flat',
				description: 'A flat, rectangular lead held at one angle: thick and thin come from the direction.',
				base: 'round', size: 6, ratio: 1.02, angle: 30, opacity: 0.8, opacityPressure: 0.5, hardness: 0.9,
				spacing: 7,
				set: SOLID,
				texture: { tip: `${P}-chisel`, grain: 'pic-kr-paper-torchon', grainScale: 1, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'carpenter-edge', name: 'Carpenter pencil edge',
				description: 'The flat lead dragged on its long edge: a wide, ribbon-like stroke that follows you.',
				base: 'round', size: 7, follow: true, angle: 90, opacity: 0.7, opacityPressure: 0.6, hardness: 0.9,
				spacing: 7,
				set: SOLID,
				texture: { tip: `${P}-chisel`, grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.55 }
			}),
			brush({
				pack: P, slug: 'stick-side', name: 'Graphite stick broadside',
				description: 'A woodless stick laid on its side: wide, streaky bands of tone.',
				base: 'round', size: 12, follow: true, angle: 90, opacity: 0.55, opacityPressure: 0.7, hardness: 0.8,
				spacing: 4,
				set: SOLID,
				texture: { tip: `${P}-stick`, grain: 'pic-kr-paper-c-grain', grainScale: 1, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'stick-point', name: 'Woodless graphite point',
				description: 'The end of a woodless stick: a bold, chunky line with a broken, crumbly edge.',
				base: 'round', size: 4.5, sizePressure: 0.6, opacity: 0.85, opacityPressure: 0.5, hardness: 0.8,
				spacing: 3, spin: true,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-chalk-hard', grain: 'pic-oga-paper-4', grainScale: 1, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'block', name: 'Graphite block shader',
				description: 'A chunk of graphite rubbed flat across the page: big, uneven patches of silver tone.',
				base: 'round', size: 18, sizeRandom: 0.3, spin: true, opacity: 0.5, opacityPressure: 0.6, hardness: 0.6,
				spacing: 1.5,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-square', grain: 'pic-acg-paper-6', grainScale: 1, grainStrength: 0.6 }
			}),

			// ---- powder ----
			brush({
				pack: P, slug: 'powder-cloud', name: 'Powdered graphite cloud',
				description: 'Graphite powder wiped on with a soft pad: a smooth, smoky tone for big areas.',
				base: 'soft', size: 28, opacity: 0.3, spacing: 3,
				texture: { grain: `${P}-cold-press`, grainScale: 1.2, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'powder-sprinkle', name: 'Graphite powder sprinkle',
				description: 'Pinches of loose powder dropped on the paper: speckled, scattered grey.',
				base: 'round', size: 10, sizeRandom: 0.5, spin: true, scatter: 1.2, spacing: 1, opacity: 0.9,
				hardness: 1,
				set: SOLID,
				texture: { tip: `${P}-powder` }
			}),
			brush({
				pack: P, slug: 'powder-brush', name: 'Graphite powder brush',
				description: 'A soft brush dipped in powder: streaky, see-through sweeps with bristle marks.',
				base: 'round', size: 14, follow: true, angle: 0, opacity: 0.45, opacityPressure: 0.6, hardness: 0.7,
				spacing: 6,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-rake', grain: 'pic-kr-paper-default', grainScale: 1.5, grainStrength: 0.3 }
			}),

			// ---- blending ----
			brush({
				pack: P, slug: 'stump', name: 'Blending stump',
				description: 'A rolled paper stump already grey with graphite: blends tones smoothly and leaves a faint wash where it goes.',
				base: 'round', size: 9, opacity: 0.8, opacityPressure: 0.5, hardness: 0.4, spacing: 2, smudge: 0.8,
				set: { smudge_length: [0.7] },
				texture: { tip: `${P}-stump` }
			}),
			brush({
				pack: P, slug: 'tortillon', name: 'Tortillon point',
				description: 'A small, graphite-loaded tortillon: blends into corners and draws soft, pale lines of its own.',
				base: 'round', size: 3.5, opacity: 0.9, hardness: 0.6, spacing: 2, smudge: 0.75,
				set: { smudge_length: [0.4] }
			}),
			brush({
				pack: P, slug: 'chamois', name: 'Chamois soft blend',
				description: 'A grubby leather cloth wiped over the drawing: softens everything and leaves a light grey haze.',
				base: 'round', size: 12, opacity: 0.6, hardness: 0.2, spacing: 1.6, smudge: 0.65,
				set: { smudge_length: [0.85] }
			}),
			brush({
				pack: P, slug: 'finger', name: 'Fingertip graphite smear',
				description: 'Rubbing with a finger: drags graphite along in streaks that follow the paper grain.',
				base: 'round', size: 10, opacity: 0.85, hardness: 0.5, spacing: 2, smudge: 0.75, follow: true,
				set: { smudge_length: [0.2] },
				texture: { grain: 'pic-acg-paper-4', grainScale: 1, grainStrength: 0.6 }
			}),

			// ---- erasers ----
			brush({
				pack: P, slug: 'kneaded-lift', name: 'Kneaded eraser lift',
				description: 'Dab or drag a kneaded eraser: lifts graphite gently to bring back soft lights.',
				base: 'round', size: 14, eraser: true, opacity: 0.8, opacityPressure: 0.7, hardness: 0.6, spacing: 1.5,
				spin: true,
				texture: { tip: `${P}-kneaded` }
			}),

			// ---- techniques ----
			brush({
				pack: P, slug: 'parallel-hatch', name: 'Parallel graphite hatcher',
				description: 'Draws three or four hatching lines side by side in one stroke, for quick even tone.',
				base: 'round', size: 1.1, opacity: 0.6, opacityPressure: 0.6, hardness: 0.8,
				texture: { strands: { count: 4, spread: 7, wobble: 0.15, taper: 0.5 }, grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.4 }
			}),
			brush({
				pack: P, slug: 'crosshatch-tone', name: 'Graphite crosshatch tone',
				description: 'A broad shader that leaves pencil crosshatching instead of a smooth fill.',
				base: 'soft', size: 22, opacity: 0.75, spacing: 3,
				texture: { grain: 'pic-kr-crosshatch', grainScale: 0.6, grainStrength: 1 }
			}),
			pencil({
				pack: P, slug: 'side-lead', name: 'Side-of-lead shading',
				description: 'A pencil tipped over to shade with the side of the lead: soft, grainy, wide.',
				size: 8, follow: true, ratio: 2.2, angle: 90, opacity: 0.7, hardness: 0.3, set: SOLID,
				texture: { tip: 'pic-kr-tip-chalk-sparse', grain: 'pic-acg-paper-1', grainScale: 1.2, grainStrength: 0.65 }
			}),
			pencil({
				pack: P, slug: 'loose', name: 'Loose graphite sketcher',
				description: 'A quick, wandering line with a little wobble, like drawing fast and relaxed.',
				size: 2.2, sizeRandom: 0.4, opacity: 0.55, hardness: 0.5,
				set: { offset_by_random: [0.9], tracking_noise: [0.6] },
				texture: { grain: 'pic-kr-paper-torchon', grainScale: 1, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'burnished', name: 'Burnished graphite',
				description: 'Heavy pressure on soft lead: shiny, filled-in blacks with no paper showing.',
				base: 'round', size: 5, sizePressure: 0.3, opacity: 0.9, opacityPressure: 0.35, hardness: 0.6, smudge: 0.15,
				set: { smudge_length: [0.9] },
				texture: { grain: `${P}-bristol`, grainScale: 1, grainStrength: 0.3 }
			}),
			pencil({
				pack: P, slug: 'newsprint', name: 'Newsprint graphite',
				description: 'A soft pencil on cheap newsprint pad: fibrous, streaky, a little grey.',
				size: 3.5, sizePressure: 0.5, opacity: 0.7, hardness: 0.5,
				texture: { grain: `${P}-newsprint`, grainScale: 1, grainStrength: 0.8 }
			}),
			brush({
				pack: P, slug: 'vellum', name: 'Vellum graphite line',
				description: 'A pencil on smooth drafting film: a clean, slick, steady line.',
				base: 'round', size: 1.6, sizePressure: 0.3, opacity: 0.55, hardness: 0.95, smoothing: 2.2,
				texture: { grain: `${P}-vellum`, grainScale: 2, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'frottage', name: 'Frottage graphite rubbing',
				description: 'Graphite rubbed over paper laid on a rough surface: the texture underneath comes through.',
				base: 'soft', size: 20, opacity: 0.85, spacing: 3,
				texture: { grain: 'pic-kr-rough-canvas', grainScale: 1.6, grainStrength: 1 }
			})
		]
	}
];
