// packs/blenders-erasers.ts: blenders and smudgers that move paint, and erasers that lift it.
import { brush, type PackDef, type Spec } from '../recipes.ts';
import { drawField, rng, smooth } from '../raster.ts';
import { worley } from '../noise.ts';

const P = 'blenders-erasers';
/** a blender: only moves the paint under it (never adds colour), small and close-spaced */
const blend = (s: Omit<Spec, 'pack'>) => brush({ pack: P, smudge: 1, spacing: 2, ...s });
/** an eraser */
const erase = (s: Omit<Spec, 'pack'>) => brush({ pack: P, eraser: true, spacing: 3, ...s });

// ---- pictures ----

/** a comb of uneven bristle streaks across the tip (it is laid along the stroke) */
function streaksTip() {
	const r = rng(13);
	const lanes = Array.from({ length: 11 }, (_, i) => ({ y: -0.8 + i * 0.16 + (r() - 0.5) * 0.05, w: 0.025 + r() * 0.05, k: 0.5 + r() * 0.5 }));
	return drawField((x, y) => {
		const [u, v] = [(x / 128) * 2 - 1, (y / 128) * 2 - 1];
		if (Math.hypot(u * 0.6, v) > 0.95) return 0;
		let s = 0;
		for (const l of lanes) s = Math.max(s, l.k * (1 - smooth(l.w * 0.5, l.w, Math.abs(v - l.y))));
		return s;
	}, 128);
}

/** a speckled grain of fine, uneven grit (tiles) */
const gritGrain = () => drawField((x, y) => smooth(0.12, 0.3, worley(x, y, 128, 40, 5)) * (0.5 + 0.5 * smooth(0.05, 0.4, worley(x, y, 128, 9, 6))), 128);

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Blenders & Erasers',
		description: 'Blenders and smudgers, soft to streaky, and erasers from crisp to chalky, grainy and scattered.',
		textures: [
			{ id: `${P}-block`, name: 'Eraser pixel block', kind: 'tip', size: 64, draw: () => new Uint8Array(64 * 64).fill(255) },
			{ id: `${P}-streaks`, name: 'Blender bristle streaks', kind: 'tip', size: 128, draw: streaksTip },
			{ id: `${P}-grit`, name: 'Eraser grit', kind: 'grain', size: 128, draw: gritGrain }
		],
		brushes: [
			// ---- blenders ----
			blend({ slug: 'blend-soft', name: 'Soft round blender', description: 'Melts colours together with a soft edge and no colour of its own.', size: 12, hardness: 0.2 }),
			blend({ slug: 'blend-firm', name: 'Firm edge blender', description: 'A hard-edged blender that pushes colour while keeping crisp edges.', size: 8, hardness: 0.95 }),
			blend({ slug: 'blend-fine', name: 'Fine detail blender', description: 'A small blender for soft transitions in tight spots and small features.', size: 3, hardness: 0.7, sizePressure: 0.6 }),
			blend({ slug: 'blend-fingertip', name: 'Fingertip smudge', description: 'Like smudging with a finger: grows with pressure and drags colour a long way.', size: 10, hardness: 0.4, sizePressure: 0.8, set: { smudge_length: [0.75] } }),
			blend({ slug: 'blend-long-pull', name: 'Long pull smear', description: 'Picks up colour once and pulls it right along the stroke.', size: 12, hardness: 0.5, set: { smudge_length: [0.97] } }),
			blend({ slug: 'blend-glaze', name: 'Gentle glaze blender', description: 'A light touch: each pass blends only a little, for slow, careful softening.', size: 12, hardness: 0.3, opacity: 0.45 }),
			blend({ slug: 'blend-canvas', name: 'Canvas texture blender', description: 'Blends while leaving a canvas weave in the paint.', size: 12, hardness: 0.7, texture: { grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 1 } }),
			blend({ slug: 'blend-grit', name: 'Gritty grain blender', description: 'Blends in a fine speckle of grit, for rough, broken transitions.', size: 12, hardness: 0.7, texture: { grain: `${P}-grit`, grainScale: 0.8, grainStrength: 1 } }),
			blend({ slug: 'blend-bristle', name: 'Bristle streak blender', description: 'A dry brush that blends in streaks running the way you pull it.', size: 10, follow: true, angle: 0, hardness: 1, texture: { tip: `${P}-streaks` } }),
			blend({ slug: 'blend-rake', name: 'Rake streak blender', description: 'A rake of separate bristles: blends in clean parallel lines.', size: 12, follow: true, hardness: 1, texture: { tip: 'pic-kr-tip-rake' } }),
			blend({ slug: 'blend-oily', name: 'Oily blender', description: 'Blends like a loaded oil brush, with a ragged, painterly edge.', size: 11, follow: true, hardness: 1, texture: { tip: 'pic-kr-tip-oil' } }),
			blend({ slug: 'blend-chalky', name: 'Chalky blender', description: 'A broken, chalky blender for pastel and charcoal looks.', size: 10, spin: true, hardness: 1, texture: { tip: 'pic-kr-tip-chalk' } }),
			blend({ slug: 'blend-knife', name: 'Knife-edge smear', description: 'A thin flat blade that smears colour in sharp, flat swipes.', size: 12, ratio: 5, follow: true, hardness: 1, set: { smudge_length: [0.85] } }),
			blend({ slug: 'blend-diffuse', name: 'Scattered diffuser', description: 'Scatters blended dabs around the stroke, to break up and diffuse edges.', size: 10, hardness: 0.3, scatter: 1.2 }),
			blend({ slug: 'blend-dabbing', name: 'Dabbing blender', description: 'Separate soft dabs that blend in patches, like dabbing with a sponge.', size: 12, spacing: 0.5, scatter: 0.5, hardness: 0.6 }),
			blend({ slug: 'blend-pixel', name: 'Pixel smudger', description: 'Smudges hard pixels with no soft edge, for pixel art.', size: 4, pixel: true, hardness: 1, texture: { tip: `${P}-block` } }),
			// ---- erasers ----
			erase({ slug: 'erase-hard', name: 'Hard round eraser', description: 'A clean, hard-edged eraser that lifts everything it touches.', size: 6, hardness: 1 }),
			erase({ slug: 'erase-feathered', name: 'Feathered soft eraser', description: 'A big, soft eraser that fades paint out gently at its edge.', size: 20, hardness: 0.2, opacity: 1 }),
			erase({ slug: 'erase-gentle', name: 'Gentle lift eraser', description: 'Lifts only a little paint each pass, like a kneaded eraser, to knock back tones.', size: 12, hardness: 0.4, opacity: 0.4 }),
			erase({ slug: 'erase-needle', name: 'Needle eraser', description: 'A very fine eraser for picking out highlights and cleaning small details.', size: 1.5, hardness: 1, sizePressure: 0.6 }),
			erase({ slug: 'erase-tapering', name: 'Tapering eraser', description: 'Thin at light pressure, broad when pressed: carve tapered strokes out of paint.', size: 9, hardness: 0.9, sizePressure: 1 }),
			erase({ slug: 'erase-chisel', name: 'Chisel eraser', description: 'A flat, slanted eraser edge for crisp, calligraphic cuts.', size: 12, hardness: 1, ratio: 4, angle: 45 }),
			erase({ slug: 'erase-pixel', name: 'Pixel eraser', description: 'Erases whole square pixels with no soft edge.', size: 1.5, pixel: true, hardness: 1, spacing: 4, texture: { tip: `${P}-block` } }),
			erase({ slug: 'erase-canvas', name: 'Canvas grain eraser', description: 'Erases in a canvas weave, leaving paint in the low threads.', size: 12, hardness: 0.8, texture: { grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 1 } }),
			erase({ slug: 'erase-grit', name: 'Gritty eraser', description: 'Erases in fine grit, for wear, dust and broken edges.', size: 12, hardness: 0.8, texture: { grain: `${P}-grit`, grainScale: 0.8, grainStrength: 1 } }),
			erase({ slug: 'erase-chalky', name: 'Chalky eraser', description: 'A chalky, broken eraser for soft, textured lifts.', size: 10, spacing: 2, spin: true, hardness: 1, texture: { tip: 'pic-kr-tip-chalk' } }),
			erase({ slug: 'erase-bristle', name: 'Bristle eraser', description: 'Lifts paint in dry bristle streaks along the stroke.', size: 10, follow: true, hardness: 1, texture: { tip: 'pic-kr-tip-bristles' } }),
			erase({ slug: 'erase-hatching', name: 'Hatching eraser', description: 'Erases in cross-hatched lines, for light in hatched drawings.', size: 14, hardness: 0.8, texture: { grain: 'pic-kr-crosshatch', grainScale: 0.8, grainStrength: 1 } }),
			erase({ slug: 'erase-halftone', name: 'Halftone eraser', description: 'Knocks out round halftone dots, for printed-look highlights.', size: 14, hardness: 0.8, texture: { grain: 'grain-halftone-dots', grainScale: 0.6, grainStrength: 1 } }),
			erase({ slug: 'erase-scatter', name: 'Scatter dot eraser', description: 'Knocks small round holes around the stroke, for speckled wear.', size: 3, spacing: 0.6, scatter: 4, hardness: 1, sizeRandom: 0.4 }),
			erase({ slug: 'erase-splatter', name: 'Splatter eraser', description: 'Knocks out ragged splats, for chipped and weathered paint.', size: 8, spacing: 0.6, scatter: 1.5, spin: true, hardness: 1, sizeRandom: 0.3, texture: { tip: 'tip-stamp-splat' } })
		]
	}
];
