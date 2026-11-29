// packs/skin-portrait.ts: portrait painting: skin, blush, freckles, lips, eyes, tattoos.
import { brush, stamp, type PackDef, type Spec } from '../recipes.ts';
import { clamp01, drawField, smooth } from '../raster.ts';
import { fbm, value, white, worley } from '../noise.ts';

const P = 'skin-portrait';
const b = (s: Omit<Spec, 'pack'>) => brush({ pack: P, ...s });

// ---- pictures ----

/** a freckle: a small, slightly lumpy soft-edged blot */
const freckleTip = () =>
	drawField((x, y) => {
		const [u, v] = [(x / 64) * 2 - 1, (y / 64) * 2 - 1];
		const a = Math.atan2(v, u);
		const edge = 0.72 + 0.1 * Math.sin(3 * a + 1) + 0.06 * Math.sin(5 * a + 2) + 0.04 * Math.sin(8 * a);
		const d = Math.hypot(u, v) / edge;
		return (1 - smooth(0.7, 1, d)) * (0.75 + 0.25 * (1 - d));
	}, 64);

/** a little star of light: a bright core with four thin arms */
const glintTip = () =>
	drawField((x, y) => {
		const [u, v] = [(x / 96) * 2 - 1, (y / 96) * 2 - 1];
		const core = Math.exp(-(u * u + v * v) * 40);
		const armH = Math.exp(-v * v * 900) * (1 - smooth(0.2, 0.92, Math.abs(u)));
		const armV = Math.exp(-u * u * 900) * (1 - smooth(0.2, 0.92, Math.abs(v)));
		return Math.max(core * 1.2, armH, armV);
	}, 96);

/** an iris: dark pupil, radial fibres, a darker rim and a catchlight hole */
const irisTip = () =>
	drawField((x, y) => {
		const [u, v] = [(x / 128) * 2 - 1, (y / 128) * 2 - 1];
		const d = Math.hypot(u, v);
		if (d > 0.92) return 0;
		if (Math.hypot(u + 0.28, v + 0.3) < 0.13) return 0;
		if (d < 0.3) return 1;
		const a = Math.atan2(v, u);
		const fib = 0.5 + 0.5 * Math.sin(a * 46 + 3 * Math.sin(a * 7)) * Math.sin(a * 13 + d * 9);
		const rim = smooth(0.7, 0.88, d);
		const collar = Math.exp(-((d - 0.42) ** 2) * 300) * 0.4;
		return clamp01(0.3 + 0.3 * fib + 0.55 * rim + collar) * (1 - smooth(0.9, 0.92, d));
	}, 128);

/** a catchlight: one soft, round-cornered square of reflected light (no panes) */
const catchTip = () =>
	drawField((x, y) => {
		const [u, v] = [((x + 0.5) / 96) * 2 - 1, ((y + 0.5) / 96) * 2 - 1];
		// a superellipse: a square with well-rounded corners
		const q = ((Math.abs(u) / 0.62) ** 4 + (Math.abs(v) / 0.68) ** 4) ** 0.25;
		return 1 - smooth(0.78, 1, q);
	}, 96);

/** a sponge dab: soft blotches inside a circle */
const spongeTip = () =>
	drawField((x, y) => {
		const [u, v] = [(x / 96) * 2 - 1, (y / 96) * 2 - 1];
		const d = Math.hypot(u, v);
		const cells = 1 - smooth(0.15, 0.45, worley(x, y, 96, 7, 5));
		return cells * (1 - smooth(0.6, 0.95, d)) * 0.9;
	}, 96);

/** skin: soft mottling crossed by the fine creases of its surface */
const skinGrain = () =>
	drawField((x, y) => {
		const mot = fbm(x, y, 256, 6, 3, 0.55, 2);
		const crease = smooth(0, 0.08, worley(x, y, 256, 26, 4, true));
		return 0.25 + 0.5 * mot + 0.35 * crease - 0.1;
	}, 256);

/** pores: small pits scattered over even skin */
const poreGrain = () =>
	drawField((x, y) => {
		const pit = 1 - smooth(0.06, 0.2, worley(x, y, 128, 22, 8));
		return 0.12 + 0.88 * pit * (0.6 + 0.4 * value(x, y, 128, 8, 3));
	}, 128);

/** lips: fine vertical creases that wander a little */
const lipGrain = () =>
	drawField((x, y) => {
		const s = Math.abs(Math.sin(Math.PI * ((18 * x) / 128 + 0.35 * Math.sin((2 * Math.PI * 2 * y) / 128) + 0.5 * value(x, y, 128, 4, 6))));
		return 0.3 + 0.7 * smooth(0.15, 0.6, s);
	}, 128);

/** shimmer: sparse bright specks over a faint base */
const shimmerGrain = () =>
	drawField((x, y) => 0.18 + 0.82 * (1 - smooth(0.05, 0.14, worley(x, y, 128, 30, 12))) * (0.5 + 0.5 * white(x, y, 4)), 128);

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Skin & Portrait',
		description: 'Blend skin, add blush, freckles and pores, paint lips, eyes and glints, and line tattoos.',
		textures: [
			{ id: `${P}-freckle`, name: 'Skin freckle', kind: 'tip', size: 64, draw: freckleTip },
			{ id: `${P}-glint`, name: 'Skin glint', kind: 'tip', size: 96, draw: glintTip },
			{ id: `${P}-iris`, name: 'Skin iris', kind: 'tip', size: 128, draw: irisTip },
			{ id: `${P}-catchlight`, name: 'Skin catchlight', kind: 'tip', size: 96, draw: catchTip },
			{ id: `${P}-sponge`, name: 'Skin make-up sponge', kind: 'tip', size: 96, draw: spongeTip },
			{ id: `${P}-skin`, name: 'Skin surface', kind: 'grain', size: 256, draw: skinGrain },
			{ id: `${P}-pores`, name: 'Skin pores', kind: 'grain', size: 128, draw: poreGrain },
			{ id: `${P}-lips`, name: 'Skin lip creases', kind: 'grain', size: 128, draw: lipGrain },
			{ id: `${P}-shimmer`, name: 'Skin shimmer', kind: 'grain', size: 128, draw: shimmerGrain }
		],
		brushes: [
			// ---- blenders ----
			b({ slug: 'skin-blender', name: 'Soft skin blender', description: 'Melts skin tones together smoothly without adding colour.', size: 12, spacing: 2, hardness: 0.25, smudge: 1, opacityPressure: 0.5, set: { smudge_length: [0.85] } }),
			b({ slug: 'pore-blender', name: 'Pore-keeping blender', description: 'Blends skin while leaving a fine, natural skin texture in it.', size: 8, spacing: 2, hardness: 0.6, smudge: 1, set: { smudge_length: [0.2] }, texture: { grain: `${P}-pores`, grainScale: 1.2, grainStrength: 1 } }),
			b({ slug: 'edge-softener', name: 'Feature edge softener', description: 'A small, firm blender to soften the edges of eyes, lips and nostrils.', size: 3.5, spacing: 2, hardness: 0.8, smudge: 1, sizePressure: 0.6, set: { smudge_length: [0.6] } }),
			b({ slug: 'tone-mixer', name: 'Skin tone mixer', description: 'Lays a little of your colour while blending it into the skin under it.', size: 10, spacing: 2, hardness: 0.4, smudge: 0.55, opacity: 0.65, opacityPressure: 0.6, sizePressure: 0.6, texture: { grain: `${P}-skin`, grainScale: 1, grainStrength: 0.3 } }),
			// ---- blush and tone ----
			b({ base: 'soft', slug: 'cheek-blush', name: 'Cheek blush', description: 'Soft, slightly patchy puffs of colour for rosy cheeks, noses and ears: work it in small circles for a natural flush.', size: 20, spacing: 2, scatter: 0.25, sizeRandom: 0.4, opacity: 0.3, jitter: { sat: 0.05 } }),
			b({ base: 'soft', slug: 'powder-blush', name: 'Powder blush', description: 'Blush with the soft, grainy look of powder make-up.', size: 16, spacing: 1.5, opacity: 0.65, spin: true, texture: { tip: 'pic-kr-tip-chalk-sparse', grain: 'pic-acg-paper-6', grainScale: 0.6, grainStrength: 0.4 } }),
			b({ slug: 'sponge', name: 'Make-up sponge', description: 'Dabs of blotchy colour, as from a sponge: for uneven, natural skin tone.', size: 14, spacing: 0.9, spin: true, sizeRandom: 0.3, opacity: 0.35, hardness: 1, texture: { tip: `${P}-sponge` } }),
			b({ base: 'soft', slug: 'subsurface', name: 'Warm subsurface glow', description: 'A very soft, warm glow where light shines through skin: ears, nose, fingertips.', size: 14, spacing: 3, opacity: 0.4, jitter: { hue: 0.08 }, texture: { grain: 'pic-acg-paper-5', grainScale: 2.5, grainStrength: 0.35 } }),
			// ---- freckles, pores, texture ----
			b({ slug: 'freckles', name: 'Freckle scatter', description: 'Freckles of all sizes and strengths scattered along the stroke.', size: 3, spacing: 0.5, scatter: 3.5, spin: true, sizeRandom: 0.7, opacity: 0.75, hardness: 1, jitter: { light: 0.3 }, texture: { tip: `${P}-freckle` } }),
			b({ slug: 'freckle-dust', name: 'Sun-kissed speckle', description: 'A faint dusting of tiny speckles across the nose and cheeks.', size: 1.1, spacing: 0.7, scatter: 9, sizeRandom: 0.5, opacity: 0.5, hardness: 0.6 }),
			b({ base: 'soft', slug: 'pores', name: 'Pore grain shader', description: 'Soft shading full of tiny pits: lay it lightly over skin for pores.', size: 24, spacing: 3, opacity: 0.8, texture: { grain: `${P}-pores`, grainScale: 0.6, grainStrength: 1 } }),
			b({ slug: 'skin-texture', name: 'Skin surface shader', description: 'Mottled skin with fine creases, for close-up faces and hands.', size: 24, spacing: 2.5, hardness: 0.5, opacity: 0.85, texture: { grain: `${P}-skin`, grainScale: 1.2, grainStrength: 1 } }),
			b({ base: 'pencil', slug: 'skin-pencil', name: 'Skin texture pencil', description: 'A pencil that picks out skin texture as you shade lightly.', size: 3, texture: { grain: `${P}-skin`, grainScale: 0.5, grainStrength: 0.8 } }),
			// ---- shadows ----
			b({ base: 'soft', slug: 'soft-shadow', name: 'Portrait shadow airbrush', description: 'A gentle airbrush for the soft shadows of a face: under the jaw, eye sockets.', size: 22, spacing: 3, opacity: 0.35, opacityPressure: 0.8, sizePressure: 0.7 }),
			b({ slug: 'contour', name: 'Contour sweep', description: 'A soft, flat oval for sculpting cheekbones and jawlines in one sweep.', size: 14, spacing: 3, ratio: 2.6, angle: 35, hardness: 0.15, opacity: 0.35 }),
			b({ slug: 'crease', name: 'Crease shadow pen', description: 'A soft, thin, pressure-led line for creases, wrinkles and lid folds.', size: 2.5, spacing: 4, hardness: 0.35, sizePressure: 0.8, opacityPressure: 0.9, opacity: 0.8, smoothing: 1.5 }),
			// ---- lips ----
			b({ slug: 'lip-liner', name: 'Lip liner', description: 'A firm, smooth line for the edge of the lips, thinner at light pressure.', size: 2.5, spacing: 4, hardness: 0.55, opacity: 0.9, sizePressure: 0.8, smoothing: 1.5 }),
			b({ slug: 'lip-texture', name: 'Lip crease texture', description: 'Fills with the fine vertical creases of lips.', size: 10, spacing: 3.5, hardness: 0.5, opacity: 0.7, texture: { grain: `${P}-lips`, grainScale: 0.5, grainStrength: 1 } }),
			b({ slug: 'lip-gloss', name: 'Lip gloss shine', description: 'A slick, soft streak of shine across glossy lips.', size: 6, spacing: 4, follow: true, ratio: 4, hardness: 0.15, opacity: 0.65, opacityPressure: 0.9, sizePressure: 0.5 }),
			// ---- eyes ----
			b({ slug: 'lash-line', name: 'Lash line pen', description: 'A fine, very steady pen for lash lines and the edges of the iris.', size: 1, spacing: 4, hardness: 0.9, sizePressure: 1, smoothing: 2.5 }),
			stamp(P, 'iris', 'Iris stamp', `${P}-iris`, 16),
			stamp(P, 'catchlight', 'Catchlight stamp', `${P}-catchlight`, 6, 'A soft square of reflected window light for the eye.'),
			// ---- highlights ----
			b({ slug: 'glints', name: 'Highlight glints', description: 'Little four-pointed glints of light for eyes, lips and jewellery.', size: 9, spacing: 0.35, scatter: 1.5, sizeRandom: 0.6, hardness: 1, texture: { tip: `${P}-glint` } }),
			b({ slug: 'sweat-sheen', name: 'Sweat sheen dots', description: 'Tiny sharp specks of reflected light: dewy, sweaty or wet skin.', size: 1.4, spacing: 0.6, scatter: 4, sizeRandom: 0.6, hardness: 0.9, opacity: 0.9 }),
			b({ slug: 'highlighter', name: 'Shimmer highlighter', description: 'Soft highlight with a sparkle of shimmer, like highlighter make-up.', size: 12, spacing: 3.5, hardness: 0.2, opacity: 0.7, texture: { grain: `${P}-shimmer`, grainScale: 0.5, grainStrength: 0.85 } }),
			// ---- tattoos ----
			b({ slug: 'tattoo-liner', name: 'Tattoo stencil line', description: 'The faint, slightly blotchy line a transfer stencil leaves on skin: sketch the design, then ink over it.', size: 1.6, spacing: 4, hardness: 0.75, opacity: 0.5, opacityPressure: 0.3, sizeRandom: 0.25, smoothing: 2, texture: { grain: `${P}-skin`, grainScale: 0.5, grainStrength: 0.7 } }),
			b({ slug: 'tattoo-outline', name: 'Bold tattoo outline', description: 'A heavy, even outline in the traditional tattoo style, its edge softened a touch where the ink settles into skin.', size: 4.5, spacing: 4, hardness: 1, sizePressure: 0.15, smoothing: 2.5, texture: { wash: { edge: 0, bleed: 0.15, granulation: 0 } } }),
			b({ slug: 'tattoo-whip', name: 'Tattoo whip shader', description: 'Whip shading: a stippled gradient that fades out as you lift.', size: 1.3, spacing: 1.2, scatter: 2.2, hardness: 1, opacityPressure: 0.9, set: { offset_by_random: [2.2, { pressure: [[0, 2.5], [1, -1.2]] }] } }),
			b({ slug: 'tattoo-dotwork', name: 'Tattoo dotwork', description: 'Even, separate dots for dotwork tattoos: tap or drag slowly.', size: 1.8, spacing: 0.45, hardness: 1 }),
			b({ slug: 'tattoo-wash', name: 'Tattoo grey wash', description: 'A see-through grey wash for black-and-grey tattoo shading, with a skin texture.', size: 10, spacing: 3.5, hardness: 0.75, opacity: 0.4, opacityPressure: 0.7, texture: { grain: `${P}-skin`, grainScale: 0.6, grainStrength: 0.8 } }),
			// ---- fine detail ----
			b({ slug: 'peach-fuzz', name: 'Peach fuzz', description: 'Faint, fine short hairs for the soft down on cheeks and arms.', size: 0.8, spacing: 4, hardness: 0.6, opacity: 0.5, texture: { strands: { count: 6, spread: 14, wobble: 0.3, taper: 1 } } }),
			b({ slug: 'vein', name: 'Fine vein', description: 'A faint, soft, wandering line for veins under thin skin.', size: 1.6, spacing: 4, hardness: 0.25, opacity: 0.4, sizePressure: 0.5, jitter: { light: 0.08 } })
		]
	}
];
