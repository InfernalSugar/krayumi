/**
 * Coloured pencils: waxy and oil-based leads, watercolour pencils with a light wash,
 * layering, burnishing and blending, hatching and scumbling, on toothy papers.
 */
import { brush, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, rng, smooth } from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'coloured-pencils';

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
		name: 'Coloured pencils',
		description:
			'Waxy and oil-based coloured pencils, watercolour pencils, layering, burnishing and hatching on toothy papers.',
		textures: [
			{
				id: `${P}-pebbled`,
				name: 'Pebbled pencil tooth',
				kind: 'grain',
				size: 256,
				draw: () => drawField((x, y) => levels(1 - worley(x, y, 256, 28, 101), 0.35, 0.85), 256)
			},
			{
				// finer, softer pebbles broken up by fbm, so wide shading doesn't turn into polka dots
				id: `${P}-fine-tooth`,
				name: 'Fine pencil tooth',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => clamp01(0.7 * levels(1 - worley(x, y, 256, 40, 103), 0.25, 0.9) + 0.4 * fbm(x, y, 256, 16, 3, 0.5, 102) - 0.05), 256)
			},
			{
				id: `${P}-sanded`,
				name: 'Sanded pencil board',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => levels(value(x, y, 256, 128, 111) * 0.45 + white(x, y, 112) * 0.55, 0.25, 0.7), 256)
			},
			{
				id: `${P}-kraft`,
				name: 'Kraft card fibres',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField(
						(x, y) => levels(value(4 * x, y, 256, 16, 121) * 0.6 + fbm(x, y, 256, 16, 3, 0.5, 122) * 0.4, 0.3, 0.7),
						256
					)
			},
			{
				id: `${P}-hot-press`,
				name: 'Hot-press smooth sheet',
				kind: 'grain',
				size: 128,
				draw: () => drawField((x, y) => 0.75 + 0.25 * fbm(x, y, 128, 8, 3, 0.5, 131), 128)
			},
			{
				id: `${P}-suede`,
				name: 'Suede board nap',
				kind: 'grain',
				size: 256,
				draw: () => drawField((x, y) => levels(fbm(x, y, 256, 32, 3, 0.6, 141), 0.2, 0.75) * 0.7 + 0.3, 256)
			},
			{
				id: `${P}-diagonal`,
				name: 'Diagonal pencil hatching',
				kind: 'grain',
				size: 256,
				draw: () =>
					drawField((x, y) => {
						const wob = (value(x, y, 256, 8, 151) - 0.5) * 2.5;
						const t = (((x + y + wob) % 9) + 9) % 9;
						const line = 1 - smooth(1.2, 2.6, Math.abs(t - 4.5));
						return line * (0.6 + 0.4 * value(x, y, 256, 64, 152));
					}, 256)
			},
			{
				id: `${P}-scumble`,
				name: 'Scumble loops',
				kind: 'tip',
				size: 96,
				draw: () => {
					const r = rng(161);
					const loops = Array.from({ length: 7 }, () => {
						const a = r() * Math.PI * 2;
						const d = Math.sqrt(r()) * 0.5;
						return [Math.cos(a) * d, Math.sin(a) * d, 0.18 + r() * 0.2];
					});
					return tipField(96, (u, v) => {
						let s = 0;
						for (const [x, y, rr] of loops) {
							const e = Math.abs(Math.hypot(u - x, v - y) - rr);
							s = Math.max(s, 1 - smooth(0.02, 0.05, e));
						}
						return s;
					});
				}
			},
			{
				id: `${P}-dashes`,
				name: 'Three hatch dashes',
				kind: 'tip',
				size: 96,
				draw: () =>
					tipField(96, (u, v) => {
						let s = 0;
						for (const [y, len] of [
							[-0.5, 0.7],
							[0, 0.85],
							[0.5, 0.6]
						]) {
							const across = 1 - smooth(0.05, 0.1, Math.abs(v - y));
							const along = 1 - smooth(len - 0.15, len, Math.abs(u));
							s = Math.max(s, across * along);
						}
						return s;
					})
			},
			{
				id: `${P}-wax-point`,
				name: 'Waxy pencil point',
				kind: 'tip',
				size: 64,
				draw: () =>
					tipField(64, (u, v) => {
						const d = Math.hypot(u, v);
						const n = fbm((u + 1) * 32, (v + 1) * 32, 64, 8, 3, 0.5, 171);
						return clamp01((1 - smooth(0.6, 0.92, d)) * (0.45 + 0.8 * n));
					})
			}
		],
		brushes: [
			// ---- wax-based ----
			pencil({
				pack: P, slug: 'waxy', name: 'Waxy coloured pencil',
				description: 'A classic wax-based coloured pencil: soft colour that skips over the paper tooth.',
				size: 2.6, sizePressure: 0.4, opacity: 0.7, hardness: 0.6,
				texture: { grain: 'pic-oga-paper-2', grainScale: 1, grainStrength: 0.7, tip: `${P}-wax-point` }
			}),
			pencil({
				pack: P, slug: 'thick-core', name: 'Thick-core wax pencil',
				description: 'A fat, soft wax core: rich colour that settles into a pebbled tooth.',
				size: 3.8, sizePressure: 0.5, opacity: 0.85, hardness: 0.55,
				texture: { grain: `${P}-pebbled`, grainScale: 1, grainStrength: 0.7 }
			}),
			brush({
				pack: P, slug: 'hard-thin', name: 'Hard thin colour lead',
				description: 'A hard, thin coloured lead that keeps its point: crisp outlines and fine detail.',
				size: 1.3, sizePressure: 0.6, opacity: 0.85, opacityPressure: 0.7, hardness: 0.95, smoothing: 1,
				texture: { grain: `${P}-sanded`, grainScale: 1, grainStrength: 0.55 }
			}),
			pencil({
				pack: P, slug: 'wax-bloom', name: 'Wax-bloom colour pencil',
				description: 'Soft wax that leaves a slightly cloudy, uneven bloom of colour.',
				size: 3, sizeRandom: 0.3, opacity: 0.55, hardness: 0.4, jitter: { light: 0.15 },
				texture: { grain: 'pic-oga-paper-3', grainScale: 1.5, grainStrength: 0.6 }
			}),
			pencil({
				pack: P, slug: 'feather-layer', name: 'Feather-light colour layer',
				description: 'Held loosely at light pressure: a pale first layer that leaves plenty of paper showing.',
				size: 3, opacity: 0.35, opacityPressure: 1, hardness: 0.5,
				texture: { grain: 'pic-kr-paper-c-grain', grainScale: 1, grainStrength: 0.9 }
			}),
			brush({
				pack: P, slug: 'heavy-fill', name: 'Heavy-pressure wax fill',
				description: 'Pressed hard: the wax fills the tooth for solid, saturated colour.',
				size: 4.5, sizePressure: 0.2, opacity: 1, opacityPressure: 0.4, hardness: 0.75, spacing: 4,
				texture: { tip: `${P}-wax-point`, grain: `${P}-pebbled`, grainScale: 0.7, grainStrength: 0.4 }
			}),

			// ---- oil-based ----
			brush({
				pack: P, slug: 'oil-based', name: 'Oil-based colour pencil',
				description: 'A firmer, oil-bound lead: smooth, even colour with less wax shine and little crumb.',
				size: 2.4, sizePressure: 0.4, opacity: 0.65, opacityPressure: 0.6, hardness: 0.8,
				texture: { grain: `${P}-hot-press`, grainScale: 0.8, grainStrength: 0.7 }
			}),
			brush({
				pack: P, slug: 'oil-fine', name: 'Oil pencil fine point',
				description: 'An oil-based lead sharpened to a needle: thin, tapering detail lines.',
				size: 1.5, sizePressure: 0.8, opacity: 0.85, opacityPressure: 0.4, hardness: 0.85, smoothing: 1.2
			}),
			brush({
				pack: P, slug: 'oil-kraft', name: 'Oil pencil on kraft card',
				description: 'An oil-based pencil on brown kraft card: colour broken by long card fibres.',
				size: 2.8, sizePressure: 0.4, opacity: 0.85, opacityPressure: 0.5, hardness: 0.75,
				texture: { grain: `${P}-kraft`, grainScale: 1, grainStrength: 0.7 }
			}),

			// ---- watercolour pencils ----
			pencil({
				pack: P, slug: 'aqua-dry', name: 'Watercolour pencil dry',
				description: 'A watercolour pencil used dry on watercolour paper: soft and grainy, ready to wet later.',
				size: 2.8, sizePressure: 0.4, opacity: 0.65, hardness: 0.5,
				texture: { grain: 'pic-acg-paper-5', grainScale: 1, grainStrength: 0.75 }
			}),
			brush({
				pack: P, slug: 'aqua-wash', name: 'Watercolour pencil wash',
				description: 'Pencil colour touched with a wet brush: a light, see-through wash with a soft rim.',
				size: 9, sizePressure: 0.3, opacity: 0.45, opacityPressure: 0.5, hardness: 0.5, spacing: 3.5,
				texture: {
					grain: 'pic-acg-paper-5', grainScale: 1.2, grainStrength: 0.35,
					wash: { edge: 0.4, bleed: 0.08, granulation: 0.35 }
				}
			}),
			brush({
				pack: P, slug: 'aqua-wet-tip', name: 'Wet-tip watercolour pencil',
				description: 'A watercolour pencil dipped in water: an intense, slightly bleeding line.',
				size: 2.8, sizePressure: 0.6, opacity: 0.9, opacityPressure: 0.4, hardness: 0.7,
				texture: { grain: 'pic-acg-paper-5', grainScale: 1, grainStrength: 0.3, wash: { edge: 0.6, bleed: 0.15, granulation: 0.1 } }
			}),
			brush({
				pack: P, slug: 'aqua-hatch', name: 'Dissolved pencil hatching',
				description: 'Hatching half melted by water: a pale wash with the pencil lines still showing.',
				size: 10, opacity: 0.6, hardness: 0.5, spacing: 3,
				texture: { grain: `${P}-diagonal`, grainScale: 1, grainStrength: 0.6, wash: { edge: 0.3, bleed: 0.05, granulation: 0.5 } }
			}),
			brush({
				pack: P, slug: 'water-brush', name: 'Water brush over pencil',
				description: 'A water brush pulled through pencil colour: melts and spreads it, leaving a faint tint.',
				size: 8, opacity: 0.7, hardness: 0.45, spacing: 2, smudge: 0.6,
				set: { smudge_length: [0.75] },
				texture: { wash: { edge: 0.3, bleed: 0.05, granulation: 0.2 } }
			}),

			// ---- layering, blending, burnishing ----
			brush({
				pack: P, slug: 'layering', name: 'Translucent layering pencil',
				description: 'Thin, see-through colour for building up glazes one layer over another.',
				size: 2.8, opacity: 0.3, opacityPressure: 0.3, hardness: 0.7,
				texture: { grain: `${P}-pebbled`, grainScale: 0.8, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'colourless-blender', name: 'Colourless blender pencil',
				description: 'A clear wax pencil: pushes layers together and smooths the tooth, with a touch of colour.',
				size: 3.5, opacity: 0.6, hardness: 0.7, spacing: 2, smudge: 0.7,
				set: { smudge_length: [0.6] },
				texture: { grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.3 }
			}),
			brush({
				pack: P, slug: 'burnisher', name: 'Burnishing pencil',
				description: 'Hard pressure with a pale pencil: flattens the layers below into a glossy, solid finish.',
				size: 4, opacity: 0.9, hardness: 1, spacing: 2, smudge: 0.45,
				set: { smudge_length: [0.9] }
			}),
			brush({
				pack: P, slug: 'burnished-layer', name: 'Burnished colour layer',
				description: 'Colour laid so heavily the paper disappears: flat, waxy and opaque.',
				size: 6, sizePressure: 0.2, opacity: 1, opacityPressure: 0.2, hardness: 0.85, spacing: 4,
				texture: { grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'solvent', name: 'Solvent-blended colour',
				description: 'Colour melted with a little solvent: smooth, smeary and painterly.',
				size: 9, opacity: 0.7, opacityPressure: 0.5, hardness: 0.5, spacing: 2, smudge: 0.45,
				set: { smudge_length: [0.5] },
				texture: { grain: `${P}-suede`, grainScale: 1.5, grainStrength: 0.3 }
			}),

			// ---- hatching and marks ----
			brush({
				pack: P, slug: 'hatch-bundle', name: 'Coloured hatch bundle',
				description: 'Three loose hatching lines in one stroke for quick coloured tone.',
				size: 1.3, opacity: 0.75, opacityPressure: 0.5, hardness: 0.7,
				texture: { strands: { count: 3, spread: 6, wobble: 0.3, taper: 0.6 }, grain: 'pic-oga-paper-2', grainScale: 1, grainStrength: 0.5 }
			}),
			brush({
				pack: P, slug: 'diagonal-shader', name: 'Diagonal hatch colour shader',
				description: 'A broad shader that lays down even diagonal pencil hatching.',
				base: 'soft', size: 20, opacity: 0.85, spacing: 3,
				texture: { grain: `${P}-diagonal`, grainScale: 1, grainStrength: 1 }
			}),
			brush({
				pack: P, slug: 'scumble', name: 'Scumbling colour pencil',
				description: 'Tiny overlapping circles, the scumbling way to build up soft, even colour.',
				size: 8, spin: true, opacity: 0.6, opacityPressure: 0.5, hardness: 1, spacing: 1.2, scatter: 0.3,
				set: SOLID,
				texture: { tip: `${P}-scumble`, grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.3 }
			}),
			brush({
				pack: P, slug: 'stipple', name: 'Coloured pencil stipple',
				description: 'Dots tapped with a sharp pencil, for stippled shading and texture.',
				size: 1.6, sizeRandom: 0.4, opacity: 0.9, hardness: 0.8, spacing: 0.35, scatter: 2.5
			}),
			brush({
				pack: P, slug: 'dash-hatcher', name: 'Short-stroke colour hatcher',
				description: 'Puts down little groups of short parallel strokes along the line, like quick hand hatching.',
				size: 7, ratio: 1.02, angle: 40, opacity: 0.8, hardness: 1, spacing: 1.1, scatter: 0.15,
				set: SOLID,
				texture: { tip: `${P}-dashes`, grain: 'pic-kr-paper-c-grain', grainScale: 1, grainStrength: 0.4 }
			}),
			pencil({
				pack: P, slug: 'side-shade', name: 'Coloured pencil side shading',
				description: 'The pencil tipped on its side: wide, soft, grainy colour for backgrounds.',
				size: 8, follow: true, ratio: 2.4, angle: 90, opacity: 0.95, hardness: 0.3,
				set: SOLID,
				texture: { tip: 'pic-kr-tip-chalk-sparse', grain: `${P}-pebbled`, grainScale: 1.2, grainStrength: 0.6 }
			}),

			// ---- on different papers ----
			pencil({
				pack: P, slug: 'sanded', name: 'Colour pencil on sanded board',
				description: 'Sanded board grabs a lot of pigment: dense colour with a fine sparkle of paper.',
				size: 3.2, sizePressure: 0.4, opacity: 0.9, hardness: 0.6,
				texture: { grain: `${P}-sanded`, grainScale: 1, grainStrength: 0.65 }
			}),
			brush({
				pack: P, slug: 'suede', name: 'Colour pencil on suede board',
				description: 'Soft, velvety colour with blurred edges, as on a suede-finish board.',
				size: 4, sizePressure: 0.3, opacity: 0.7, opacityPressure: 0.6, hardness: 0.3, spacing: 3,
				texture: { grain: `${P}-suede`, grainScale: 1, grainStrength: 0.6 }
			}),
			pencil({
				pack: P, slug: 'cold-press', name: 'Colour pencil on watercolour sheet',
				description: 'Pencil dragged over heavy watercolour paper: dimpled, broken colour.',
				size: 3.4, opacity: 0.8, hardness: 0.5,
				texture: { grain: 'pic-oga-paper-4', grainScale: 1.3, grainStrength: 0.85 }
			}),
			pencil({
				pack: P, slug: 'canvas-paper', name: 'Colour pencil on canvas paper',
				description: 'A woven canvas texture shows through every stroke.',
				size: 3.2, opacity: 0.85, hardness: 0.55,
				texture: { grain: 'pic-kr-canvas', grainScale: 1.2, grainStrength: 0.75 }
			}),
			pencil({
				pack: P, slug: 'torchon', name: 'Colour pencil on torchon',
				description: 'A very rough handmade paper: colour breaks into a coarse, woven-looking texture.',
				size: 3.6, opacity: 0.85, hardness: 0.5,
				texture: { grain: 'pic-kr-paper-torchon', grainScale: 1.5, grainStrength: 0.8 }
			}),

			// ---- other leads ----
			brush({
				pack: P, slug: 'rainbow', name: 'Rainbow-core pencil',
				description: 'A multicoloured lead: the colour drifts around the one you picked as you draw.',
				size: 3, sizePressure: 0.4, opacity: 0.8, opacityPressure: 0.5, hardness: 0.6,
				jitter: { hue: 1, light: 0.3 },
				texture: { grain: 'pic-kr-paper-c-grain', grainScale: 0.8, grainStrength: 0.5, tip: `${P}-wax-point` }
			}),
			brush({
				pack: P, slug: 'blunt', name: 'Blunt coloured pencil',
				description: 'A worn-down point: a soft, wide line with a fuzzy edge.',
				size: 4.5, opacity: 0.75, opacityPressure: 0.6, hardness: 0.25, spacing: 3,
				texture: { grain: 'pic-acg-paper-6', grainScale: 1, grainStrength: 0.55 }
			}),
			brush({
				pack: P, slug: 'sharp-detail', name: 'Sharp colour detail pencil',
				description: 'A freshly sharpened point for eyelashes, whiskers and tiny details: thin and tapered.',
				size: 1.4, sizePressure: 1, opacity: 1, opacityPressure: 0.3, hardness: 0.9, smoothing: 1.8
			}),
			brush({
				pack: P, slug: 'woodless-stick', name: 'Woodless colour stick',
				description: 'A solid stick of coloured pencil lead held flat: broad, chunky bands of colour.',
				size: 6, sizePressure: 0.6, follow: true, ratio: 1.6, angle: 90, opacity: 0.85, opacityPressure: 0.5, hardness: 0.8, spacing: 3,
				texture: { tip: `${P}-wax-point`, grain: `${P}-sanded`, grainScale: 1, grainStrength: 0.6 }
			}),
			brush({
				pack: P, slug: 'tooth-shader', name: 'Toothy colour shader',
				description: 'A wide, soft shader that leaves colour only on the bumps of the paper.',
				base: 'soft', size: 22, opacity: 0.8, spacing: 3,
				texture: { grain: `${P}-fine-tooth`, grainScale: 0.4, grainStrength: 0.85 }
			})
		]
	}
];
