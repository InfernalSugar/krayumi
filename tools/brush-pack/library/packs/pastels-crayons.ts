/**
 * Pastels & crayons: soft, hard and oil pastels, pastel pencils, wax crayons, sidewalk
 * and chalkboard chalk, china markers.
 */
import { brush, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, rng, smooth } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'pastels-crayons';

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
		name: 'Pastels & crayons',
		description:
			'Soft, hard and oil pastels, pastel pencils, wax crayons, sidewalk and chalkboard chalk, and china markers.',
		textures: [
			{
				id: `${P}-velour`,
				name: 'Velour pastel card',
				kind: 'grain',
				size: 256,
				draw: () => drawField((x, y) => 0.45 + 0.55 * levels(value(x, y, 256, 96, 301) * 0.5 + white(x, y, 302) * 0.5, 0.2, 0.8), 256)
			},
			{
				id: `${P}-grit`,
				name: 'Gritty pastel board',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						const grit = worley(x, y, 256, 64, 311) > 0.32 ? 1 : 0.15;
						return clamp01(grit * (0.5 + 0.6 * fbm(x, y, 256, 16, 3, 0.5, 312)));
					}, 256)
			},
			{
				id: `${P}-dimples`,
				name: 'Dimpled pastel tooth',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						// fine pits, broken up by softer patches so no round dots line up
						const pits = levels(1 - worley(x, y, 256, 112, 321), 0.25, 0.85);
						const patch = fbm(x, y, 256, 16, 3, 0.5, 323);
						return clamp01((0.35 * patch + 0.65 * pits) * (0.75 + 0.25 * white(x, y, 322)) * 1.15);
					}, 256)
			},
			{
				id: `${P}-hatch`,
				name: 'Pastel hatch marks',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						// two sets of short diagonal pastel strokes crossing, broken into dashes
						const line = (t: number, w: number) => {
							const d = Math.abs((((t % 8) + 8) % 8) - 4);
							return 1 - smooth(w - 0.6, w + 0.6, 4 - d);
						};
						const a = line(x + y, 1.2) * levels(fbm(x - y, x + y, 256, 16, 2, 0.5, 391), 0.4, 0.55);
						const b = line(x - y + 2, 1.2) * levels(fbm(x + y, x - y, 256, 16, 2, 0.5, 392), 0.45, 0.6);
						return clamp01(Math.max(a, b) * (0.8 + 0.2 * white(x, y, 393)));
					}, 256)
			},
			{
				id: `${P}-pavement`,
				name: 'Pavement slab',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						const grit = 0.45 + 0.55 * levels(value(x, y, 256, 128, 331) * 0.5 + white(x, y, 332) * 0.5, 0.2, 0.8);
						const pits = worley(x, y, 256, 40, 333) < 0.14 ? 0.1 : 1;
						return clamp01(grit * pits * (0.65 + 0.45 * fbm(x, y, 256, 8, 3, 0.5, 334)));
					}, 256)
			},
			{
				id: `${P}-slate`,
				name: 'Chalkboard slate',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						// faint ghost swirls of old wiping, with fine grit
						const swirl = 0.5 + 0.5 * Math.sin(((x + 40 * fbm(x, y, 256, 4, 2, 0.5, 341)) / 256) * Math.PI * 12);
						return clamp01(0.55 + 0.25 * swirl * value(x, y, 256, 4, 342) + 0.25 * white(x, y, 343) - 0.1);
					}, 256)
			},
			{
				id: `${P}-woodgrain`,
				name: 'Wood plank grain',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						const warp = fbm(x, y, 256, 4, 3, 0.5, 351) * 2;
						// uneven ring spacing (still 24 rings a tile, so it tiles) and one knot the rings bend round
						const spread = 1.6 * Math.sin((y / 256) * Math.PI * 2 * 2 + 0.7) + 0.8 * Math.sin((y / 256) * Math.PI * 2 * 5);
						const kx = ((x - 150 + 384) % 256) - 128;
						const ky = ((y - 96 + 384) % 256) - 128;
						const kd = Math.hypot(kx / 1.8, ky);
						const knot = 3.2 * Math.exp(-(kd * kd) / (2 * 14 * 14));
						const rings = Math.sin(((y / 256) * 24 + spread + warp + knot) * Math.PI * 2);
						return levels(0.5 + 0.5 * rings, 0.2, 0.9) * (0.7 + 0.3 * value(4 * x, y, 256, 16, 352));
					}, 256)
			},
			{
				id: `${P}-soft-stick`,
				name: 'Crumbly pastel end',
				kind: 'tip',
				size: 96,
				draw: () =>
					tipField(96, (u, v) => {
						const a = Math.atan2(v, u);
						const edge = 0.78 + 0.1 * value(((a + Math.PI) / (2 * Math.PI)) * 96, 0, 96, 12, 361);
						const body = 1 - smooth(edge - 0.2, edge, Math.hypot(u, v));
						return clamp01(body * (0.35 + 0.9 * fbm((u + 1) * 48, (v + 1) * 48, 96, 12, 3, 0.5, 362)));
					})
			},
			{
				id: `${P}-crayon`,
				name: 'Wax crayon cone',
				kind: 'tip',
				size: 64,
				draw: () =>
					tipField(64, (u, v) => {
						const body = 1 - smooth(0.6, 0.9, Math.hypot(u, v));
						const streak = 0.55 + 0.45 * value((u + 1) * 32, (v + 1) * 2, 64, 24, 371);
						return body * streak;
					})
			},
			{
				id: `${P}-chunk`,
				name: 'Sidewalk chalk chunk',
				kind: 'tip',
				size: 96,
				draw: () => {
					const r = rng(381);
					// a few uneven bites at different depths, so the outline is a broken lump, not a cog
					const bites = Array.from({ length: 5 }, (_, i) => {
						const a = ((i + r() * 0.9) / 5) * Math.PI * 2;
						const d = 0.6 + r() * 0.4;
						return [Math.cos(a) * d, Math.sin(a) * d, 0.05 + r() * 0.17];
					});
					return tipField(96, (u, v) => {
						const a = Math.atan2(v, u);
						// a lumpy, broken outline
						const edge = Math.min(0.93, 0.78 + 0.7 * (fbm(((a + Math.PI) / (2 * Math.PI)) * 96, 7, 96, 5, 3, 0.5, 383) - 0.5));
						if (Math.hypot(u, v) > edge) return 0;
						for (const [x, y, rr] of bites) if ((u - x) ** 2 + (v - y) ** 2 < rr * rr) return 0;
						return clamp01(0.35 + 0.8 * fbm((u + 1) * 48, (v + 1) * 48, 96, 8, 4, 0.55, 382));
					});
				}
			},
			{
				id: `${P}-duster`,
				name: 'Felt duster streaks',
				kind: 'tip',
				size: 96,
				draw: () =>
					tipField(96, (u, v) => {
						const body = 1 - smooth(0.55, 0.92, Math.hypot(u * 0.8, v));
						// streaks running left–right (along the stroke)
						return body * levels(value((u + 1) * 3, (v + 1) * 48, 96, 40, 395), 0.3, 0.9);
					})
			},
			{
				id: `${P}-flecks`,
				name: 'Pastel crumbs',
				kind: 'tip',
				size: 96,
				draw: () => {
					const r = rng(391);
					const fs = Array.from({ length: 60 }, () => {
						const a = r() * Math.PI * 2;
						const d = Math.sqrt(r()) * 0.85;
						return [Math.cos(a) * d, Math.sin(a) * d, 0.02 + r() * 0.06];
					});
					return tipField(96, (u, v) => {
						for (const [x, y, rr] of fs) if ((u - x) ** 2 + (v - y) ** 2 < rr * rr) return 1;
						return 0;
					});
				}
			}
		],
		brushes: [
			// ---- soft pastel ----
			brush({
				pack: P, slug: 'soft-end', name: 'Soft pastel stick end',
				description: 'The rounded end of a soft pastel: crumbly, powdery colour on velour card.',
				size: 6, sizePressure: 0.4, spin: true, opacity: 0.85, opacityPressure: 0.5, hardness: 0.8, spacing: 3,
				set: SOLID,
				texture: { tip: `${P}-soft-stick`, grain: `${P}-velour`, grainScale: 1, grainStrength: 0.9 }
			}),
			brush({
				pack: P, slug: 'soft-broadside', name: 'Soft pastel broadside',
				description: 'A pastel stick laid flat and pulled: a wide, broken band that skips over the tooth.',
				size: 14, follow: true, ratio: 3.2, angle: 90, opacity: 0.8, opacityPressure: 0.5, hardness: 0.6, spacing: 3,
				texture: { grain: 'pic-acg-paper-6', grainScale: 1, grainStrength: 0.85 }
			}),
			brush({
				pack: P, slug: 'soft-sanded', name: 'Soft pastel on gritty board',
				description: 'Sanded pastel board grips the pigment: dense colour with a sparkle of grit.',
				size: 7, sizePressure: 0.3, opacity: 0.95, opacityPressure: 0.5, hardness: 0.6, spacing: 3,
				texture: { grain: `${P}-grit`, grainScale: 1, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'finger-blend', name: 'Pastel finger blend',
				description: 'Rubbing pastel with a dusty finger: softens and fuses colours, leaving a little pigment.',
				size: 10, opacity: 0.9, hardness: 0.6, spacing: 2, smudge: 0.55,
				set: { smudge_length: [0.4] },
				texture: { grain: `${P}-dimples`, grainScale: 1, grainStrength: 0.8 }
			}),
			brush({
				pack: P, slug: 'feathering', name: 'Pastel feathering',
				description: 'Light, parallel feathered strokes in one go, for laying one colour over another.',
				size: 1.6, opacity: 0.8, opacityPressure: 0.6, hardness: 0.6,
				texture: { strands: { count: 4, spread: 8, wobble: 0.25, taper: 0.8 }, grain: 'pic-acg-paper-6', grainScale: 1, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'scumble-veil', name: 'Pastel scumble veil',
				description: 'A light drag of pastel that catches only the peaks: a broken veil over earlier colour.',
				size: 12, opacity: 0.9, opacityPressure: 0.6, hardness: 0.5, spacing: 3,
				texture: { grain: `${P}-dimples`, grainScale: 1.2, grainStrength: 1 }
			}),
			brush({
				pack: P, slug: 'broken-colour', name: 'Broken-colour pastel',
				description: 'Each touch shifts the hue a little: lively, vibrating colour like the Impressionists.',
				size: 6, sizeRandom: 0.3, spin: true, opacity: 0.9, hardness: 0.8, spacing: 1.2, scatter: 0.3,
				jitter: { hue: 0.6, sat: 0.2, light: 0.25 },
				set: SOLID,
				texture: { tip: `${P}-soft-stick`, grain: 'pic-acg-paper-6', grainScale: 1, grainStrength: 0.4 }
			}),
			brush({
				pack: P, slug: 'sponge', name: 'Pastel sponge applicator',
				description: 'Cake pastel on a soft sponge: smooth, airy colour that keeps a faint texture.',
				size: 14, spin: true, opacity: 0.55, opacityPressure: 0.5, hardness: 0.7, spacing: 1.5,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-square', grain: `${P}-dimples`, grainScale: 2, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'dust', name: 'Pastel dust sprinkle',
				description: 'Pastel scraped into dust over the page: scattered crumbs of colour.',
				size: 10, sizeRandom: 0.4, spin: true, scatter: 0.9, spacing: 0.8, opacity: 0.95, hardness: 1,
				jitter: { light: 0.15 },
				texture: { tip: `${P}-flecks` }
			}),
			pencil({
				pack: P, slug: 'laid-card', name: 'Pastel on laid card',
				description: 'Soft pastel on ribbed laid card: colour striped by the paper’s fine lines.',
				size: 6, sizePressure: 0.3, opacity: 0.85, hardness: 0.5,
				texture: { grain: 'pic-acg-paper-2', grainScale: 0.9, grainStrength: 0.8 }
			}),

			// ---- hard pastel ----
			brush({
				pack: P, slug: 'hard-edge', name: 'Hard pastel edge',
				description: 'The edge of a firm square pastel at a fixed angle: crisp thick-and-thin strokes.',
				size: 5, ratio: 2.2, angle: 135, opacity: 0.9, opacityPressure: 0.5, hardness: 0.9,
				texture: { grain: `${P}-grit`, grainScale: 1, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'hard-point', name: 'Hard pastel point',
				description: 'A sharpened hard pastel: firm lines and detail over soft layers.',
				size: 2.4, sizePressure: 0.2, opacity: 0.9, hardness: 0.85,
				texture: { grain: `${P}-dimples`, grainScale: 0.8, grainStrength: 0.95 }
			}),
			brush({
				pack: P, slug: 'hard-cross', name: 'Hard pastel crosshatch',
				description: 'Shades in a mesh of short crossing pastel strokes.',
				size: 16, opacity: 0.95, hardness: 0.55, spacing: 3,
				texture: { grain: `${P}-hatch`, grainScale: 1, grainStrength: 1 }
			}),

			// ---- oil pastel ----
			brush({
				pack: P, slug: 'oil-buttery', name: 'Buttery oil pastel',
				description: 'A soft oil pastel pressed in thick: rich, opaque colour that smears a little.',
				size: 7, sizePressure: 0.3, opacity: 1, opacityPressure: 0.4, hardness: 0.85, spacing: 3, smudge: 0.2,
				set: { smudge_length: [0.9] },
				texture: { grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.9 }
			}),
			brush({
				pack: P, slug: 'oil-rough', name: 'Oil pastel on rough paper',
				description: 'Oil pastel dragged lightly over coarse paper: waxy colour full of white pits.',
				size: 6, sizePressure: 0.3, opacity: 0.95, opacityPressure: 0.4, hardness: 0.8, spacing: 3,
				texture: { grain: 'pic-oga-paper-4', grainScale: 1.2, grainStrength: 0.85, tip: `${P}-crayon` }
			}),
			brush({
				pack: P, slug: 'oil-thinned', name: 'Oil pastel thinned blend',
				description: 'Oil pastel worked with a little oil: melts into a smooth, painterly smear.',
				size: 8, sizePressure: 0.5, opacity: 0.85, opacityPressure: 0.4, hardness: 0.85, spacing: 2, smudge: 0.5,
				set: { smudge_length: [0.6] }
			}),
			brush({
				pack: P, slug: 'oil-dabs', name: 'Oil pastel dabs',
				description: 'Short, thick dabs of oil pastel pressed side by side for texture and broken colour.',
				size: 6, sizeRandom: 0.4, follow: true, ratio: 2, angle: 0, opacity: 1, hardness: 0.85, spacing: 0.8,
				jitter: { light: 0.2 },
				texture: { tip: `${P}-crayon`, grain: 'pic-kr-hard-grain', grainScale: 1, grainStrength: 0.4 }
			}),

			// ---- pastel pencils ----
			pencil({
				pack: P, slug: 'pencil', name: 'Pastel pencil',
				description: 'Pastel in a wooden pencil: a soft, chalky line that sharpens to a point.',
				size: 2.6, sizePressure: 0.5, opacity: 0.85, hardness: 0.55,
				texture: { grain: `${P}-velour`, grainScale: 1, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'pencil-detail', name: 'Pastel pencil detail',
				description: 'A pastel pencil sharpened hard: thin, dusty lines for eyes, hair and edges.',
				size: 1.4, sizePressure: 0.7, opacity: 0.9, opacityPressure: 0.5, hardness: 0.75, smoothing: 1,
				texture: { grain: 'pic-acg-paper-6', grainScale: 0.7, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'pencil-fuzzy', name: 'Fuzzy pastel pencil',
				description: 'A pastel pencil on soft velour: lines with blurred, fuzzy edges.',
				size: 3.2, sizePressure: 0.4, opacity: 0.75, opacityPressure: 0.5, hardness: 0.25, spacing: 3,
				texture: { grain: `${P}-velour`, grainScale: 2, grainStrength: 0.5 }
			}),

			// ---- wax crayons ----
			brush({
				pack: P, slug: 'crayon-chunky', name: 'Chunky wax crayon',
				description: 'A fat child’s crayon: bright, waxy, a little streaky, with white flecks.',
				size: 5, sizePressure: 0.3, follow: true, angle: 0, opacity: 0.9, opacityPressure: 0.5, hardness: 0.8, spacing: 3,
				set: SOLID,
				texture: { tip: `${P}-crayon`, grain: 'pic-oga-paper-2', grainScale: 1, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'crayon-rubbing', name: 'Crayon wood-grain rubbing',
				description: 'Paper over a wooden board rubbed with crayon: the wood grain comes through.',
				base: 'soft', size: 18, opacity: 0.9, spacing: 3,
				texture: { grain: `${P}-woodgrain`, grainScale: 1, grainStrength: 1 }
			}),
			brush({
				pack: P, slug: 'crayon-side', name: 'Peeled crayon side',
				description: 'A crayon with its paper peeled off, rubbed on its side: wide, waxy bands.',
				size: 12, follow: true, ratio: 3.5, angle: 90, opacity: 0.85, opacityPressure: 0.5, hardness: 0.75, spacing: 3,
				texture: { grain: 'pic-kr-rough-paper', grainScale: 1, grainStrength: 0.75 }
			}),
			brush({
				pack: P, slug: 'crayon-scribble', name: 'Crayon scribble fill',
				description: 'Colouring in the way children do: tangled crayon scribbles that fill a shape.',
				size: 14, sizeRandom: 0.3, spin: true, opacity: 0.85, hardness: 1, spacing: 0.9,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-scribbles', grain: 'pic-oga-paper-4', grainScale: 1, grainStrength: 0.4 }
			}),
			brush({
				pack: P, slug: 'crayon-shimmer', name: 'Shimmer wax crayon',
				description: 'A metallic crayon: the colour glints lighter and darker as you draw.',
				size: 4.5, sizePressure: 0.3, opacity: 0.9, opacityPressure: 0.5, hardness: 0.7, spacing: 3,
				jitter: { light: 0.6, sat: 0.3 },
				texture: { grain: `${P}-dimples`, grainScale: 0.6, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'crayon-melted', name: 'Melted crayon smear',
				description: 'Crayon softened by heat: glossy, blobby colour that smears as it goes.',
				size: 6, sizeRandom: 0.3, opacity: 1, hardness: 0.95, spacing: 2.5, smudge: 0.35,
				set: { smudge_length: [0.85] }
			}),

			// ---- sidewalk chalk ----
			brush({
				pack: P, slug: 'sidewalk-thick', name: 'Sidewalk chalk thick',
				description: 'A fat stick of street chalk on a paving slab: bold, gritty and pitted.',
				size: 9, sizePressure: 0.2, spin: true, opacity: 0.95, opacityPressure: 0.4, hardness: 0.9, spacing: 2.5,
				set: SOLID,
				texture: { tip: `${P}-chunk`, grain: `${P}-pavement`, grainScale: 1, grainStrength: 0.75 }
			}),
			brush({
				pack: P, slug: 'sidewalk-side', name: 'Sidewalk chalk broadside',
				description: 'Street chalk rubbed on its side to fill big areas of a pavement drawing.',
				size: 16, follow: true, ratio: 2.5, angle: 90, opacity: 0.85, opacityPressure: 0.4, hardness: 0.6, spacing: 3,
				texture: { grain: `${P}-pavement`, grainScale: 1.3, grainStrength: 0.85 }
			}),
			brush({
				pack: P, slug: 'sidewalk-wet', name: 'Wet sidewalk chalk',
				description: 'Chalk dipped in water: brighter, creamier colour that dries with a soft rim.',
				size: 7, sizePressure: 0.3, opacity: 0.95, opacityPressure: 0.4, hardness: 0.7, spacing: 3,
				texture: { grain: `${P}-pavement`, grainScale: 1, grainStrength: 0.35, wash: { edge: 0.45, bleed: 0, granulation: 0.3 } }
			}),
			brush({
				pack: P, slug: 'sidewalk-dust', name: 'Chalk dust on pavement',
				description: 'Chalk powder rubbed in with a palm: a soft glow of colour over the pavement.',
				base: 'soft', size: 24, opacity: 0.75, spacing: 3,
				texture: { grain: `${P}-pavement`, grainScale: 0.8, grainStrength: 0.95 }
			}),

			// ---- chalkboard ----
			brush({
				pack: P, slug: 'board-chalk', name: 'Chalkboard chalk',
				description: 'A stick of school chalk on a blackboard: dry, slightly broken lines.',
				size: 3, sizePressure: 0.3, opacity: 0.9, opacityPressure: 0.5, hardness: 0.7, spacing: 3,
				texture: { tip: 'pic-kr-tip-chalk', grain: `${P}-slate`, grainScale: 1, grainStrength: 0.7 }
			}),
			brush({
				pack: P, slug: 'board-side', name: 'Chalkboard chalk side',
				description: 'School chalk dragged on its side: a wide, streaky band for shading on the board.',
				size: 10, follow: true, ratio: 3, angle: 90, opacity: 0.9, opacityPressure: 0.5, hardness: 0.6, spacing: 3,
				texture: { grain: `${P}-slate`, grainScale: 0.5, grainStrength: 1 }
			}),
			brush({
				pack: P, slug: 'board-duster', name: 'Board-duster haze',
				description: 'The ghost of half-wiped chalk: a pale, streaky haze swept with a felt duster.',
				size: 16, follow: true, angle: 0, opacity: 0.45, opacityPressure: 0.5, hardness: 0.6, spacing: 3,
				set: SOLID,
				texture: { tip: `${P}-duster`, grain: `${P}-slate`, grainScale: 1, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'board-lettering', name: 'Chalkboard lettering chalk',
				description: 'Steady, even chalk lines for menu boards and signs.',
				size: 2.4, opacity: 0.95, opacityPressure: 0.3, hardness: 0.6, smoothing: 2.2,
				texture: { grain: `${P}-slate`, grainScale: 0.6, grainStrength: 0.9 }
			}),
			brush({
				pack: P, slug: 'tailors-chalk', name: 'Tailor’s chalk edge',
				description: 'The thin edge of a flat tailor’s chalk: a fine, crisp mark that turns with you.',
				size: 4, follow: true, ratio: 6, angle: 0, opacity: 0.9, hardness: 0.9,
				texture: { grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.5 }
			}),

			// ---- china markers ----
			brush({
				pack: P, slug: 'china-marker', name: 'China marker line',
				description: 'A wax china marker: a smooth, greasy, very dark line that glides on anything.',
				size: 3, sizePressure: 0.8, opacity: 1, opacityPressure: 0.3, hardness: 0.95, spacing: 4, smoothing: 1,
				texture: { tip: `${P}-crayon`, grain: `${P}-dimples`, grainScale: 1, grainStrength: 0.65 }
			}),
			brush({
				pack: P, slug: 'grease-glossy', name: 'Grease pencil on glossy',
				description: 'A grease pencil on a slick surface: soft, slightly smeared, with waxy skips.',
				size: 3.5, sizePressure: 0.3, opacity: 0.95, opacityPressure: 0.4, hardness: 0.6, spacing: 3, smudge: 0.15,
				set: { smudge_length: [0.9] },
				texture: { grain: `${P}-woodgrain`, grainScale: 2, grainStrength: 0.25, tip: `${P}-crayon` }
			}),
			brush({
				pack: P, slug: 'grease-shade', name: 'Grease pencil shading',
				description: 'A china marker rubbed on its side: soft, waxy tone with streaky edges.',
				size: 10, follow: true, ratio: 2, angle: 90, opacity: 0.7, opacityPressure: 0.5, hardness: 0.5, spacing: 3,
				texture: { grain: 'pic-kr-sand', grainScale: 0.8, grainStrength: 0.55 },
			}),
			brush({
				pack: P, slug: 'pastel-stipple', name: 'Pastel stippling',
				description: 'Pastel tapped on in little crumbly dots, for pointillist colour and texture.',
				size: 3, sizeRandom: 0.4, spin: true, scatter: 2, spacing: 0.35, opacity: 1, hardness: 0.9,
				jitter: { light: 0.15 },
				set: SOLID,
				texture: { tip: `${P}-soft-stick`, grain: `${P}-velour`, grainScale: 1, grainStrength: 0.3 }
			}),
			brush({
				pack: P, slug: 'crayon-wash', name: 'Water-soluble crayon wash',
				description: 'A water-soluble wax crayon worked with a wet brush: a waxy, grainy wash with a soft rim.',
				size: 10, opacity: 0.65, opacityPressure: 0.5, hardness: 0.5, spacing: 3,
				texture: { grain: 'pic-oga-paper-2', grainScale: 1, grainStrength: 0.45, wash: { edge: 0.5, bleed: 0.12, granulation: 0.5 } }
			})
		]
	}
];
