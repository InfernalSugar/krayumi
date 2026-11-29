// packs/pixel-retro.ts: pixel art pens, ordered dithering, CRT screens and 8-bit stamps.
import { brush, stamp, type PackDef, type Spec } from '../recipes.ts';
import { drawField } from '../raster.ts';
import { white } from '../noise.ts';

const P = 'pixel-retro';
const b = (s: Omit<Spec, 'pack'>) => brush({ pack: P, ...s });
/** hard, square, unsmoothed pixels */
const px = (s: Omit<Spec, 'pack'>) => b({ pixel: true, hardness: 1, ...s });
const SQUARE = `${P}-block`;

// ---- pictures ----

/** the 4 × 4 ordered-dither (Bayer) matrix, 0–15 */
const BAYER4 = [
	[0, 8, 2, 10],
	[12, 4, 14, 6],
	[3, 11, 1, 9],
	[15, 7, 13, 5]
];
const bayer = (x: number, y: number) => BAYER4[y & 3][x & 3];
/** a dither grain: paint where the matrix is under `level` of 16 */
const dither = (level: number) => () => drawField((x, y) => (bayer(x, y) < level ? 1 : 0), 128);
/** a 1-bit grain from a rule on whole pixels */
const bits = (f: (x: number, y: number) => boolean | number) => () => drawField((x, y) => +f(x, y), 128);

/** pixel art: rows of '#' (paint), '+' (half) and '.' (none), drawn blocky in the middle of the tip */
function art(rows: string[], size = 64, fill = 0.72) {
	return () => {
		const n = Math.max(rows.length, rows[0].length);
		const cell = (size * fill) / n;
		const [ox, oy] = [(size - cell * rows[0].length) / 2, (size - cell * rows.length) / 2];
		return drawField((x, y) => {
			const [i, j] = [Math.floor((x - ox) / cell), Math.floor((y - oy) / cell)];
			const c = rows[j]?.[i];
			return c === '#' ? 1 : c === '+' ? 0.5 : 0;
		}, size);
	};
}

const SPARKLE = [
	'.....#.....',
	'.....#.....',
	'.....#.....',
	'....###....',
	'...#####...',
	'###########',
	'...#####...',
	'....###....',
	'.....#.....',
	'.....#.....',
	'.....#.....'
];
const GLINT = ['#.....#', '.#...#.', '..#.#..', '...#...', '..#.#..', '.#...#.', '#.....#'];
const STAR = [
	'.....#.....',
	'.....#.....',
	'....###....',
	'###########',
	'.#########.',
	'..#######..',
	'..#######..',
	'.####.####.',
	'.###...###.',
	'.##.....##.'
];
const HEART = ['.##...##.', '####.####', '#########', '#########', '.#######.', '..#####..', '...###...', '....#....'];
const COIN = [
	// a solid coin with an upright shine down its left side (no inner ring: that read as a "0")
	'...####...',
	'.########.',
	'.#+######.',
	'##++######',
	'##++######',
	'##++######',
	'##++######',
	'.#+######.',
	'.########.',
	'...####...'
];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Pixel & Retro',
		description: 'Crisp pixel pens, ordered dithering, CRT scanlines and 8-bit sparkles for retro game art.',
		textures: [
			{ id: `${P}-checker`, name: 'Pixel checker dither', kind: 'grain', size: 128, draw: dither(8) },
			{ id: `${P}-d25`, name: 'Pixel dither 25%', kind: 'grain', size: 128, draw: dither(4) },
			{ id: `${P}-d75`, name: 'Pixel dither 75%', kind: 'grain', size: 128, draw: dither(12) },
			{ id: `${P}-d12`, name: 'Pixel dither 12%', kind: 'grain', size: 128, draw: dither(2) },
			{ id: `${P}-rows`, name: 'Pixel line rows', kind: 'grain', size: 128, draw: bits((_, y) => y % 2 === 0) },
			{ id: `${P}-cols`, name: 'Pixel line columns', kind: 'grain', size: 128, draw: bits((x) => x % 2 === 0) },
			{ id: `${P}-diag`, name: 'Pixel diagonal dither', kind: 'grain', size: 128, draw: bits((x, y) => (x + y) % 4 === 0) },
			{ id: `${P}-grid`, name: 'Pixel one-pixel grid', kind: 'grain', size: 128, draw: bits((x, y) => x % 4 === 0 || y % 4 === 0) },
			{ id: `${P}-bricks`, name: 'Pixel bricks', kind: 'grain', size: 128, draw: bits((x, y) => !(y % 4 === 3 || (x + (Math.floor(y / 4) % 2) * 4) % 8 === 7)) },
			{ id: `${P}-bayer`, name: 'Pixel bayer ramp', kind: 'grain', size: 128, draw: () => drawField((x, y) => (bayer(x, y) + 0.5) / 16, 128) },
			{ id: `${P}-scanlines`, name: 'Pixel CRT scanlines', kind: 'grain', size: 128, draw: () => drawField((_, y) => [1, 0.95, 0.75, 0.12][y % 4], 128) },
			{ id: `${P}-grille`, name: 'Pixel aperture grille', kind: 'grain', size: 128, draw: () => drawField((x, y) => [1, 0.65, 0.3, 0.05][x % 4] * (y % 4 === 3 ? 0.5 : 1), 128) },
			{
				id: `${P}-mask`,
				name: 'Pixel shadow mask',
				kind: 'grain',
				size: 128,
				draw: () =>
					drawField((x, y) => {
						const ox = Math.floor(y / 4) % 2 ? 2 : 0;
						const [i, j] = [(x + ox) % 4, y % 4];
						return i < 3 && j < 3 ? [1, 0.55, 0.25][i] : 0.05;
					}, 128)
			},
			{ id: `${P}-static`, name: 'Pixel CRT static', kind: 'grain', size: 128, draw: () => drawField((x, y) => (y % 2 ? 0.35 : 1) * (0.25 + 0.75 * white(x, y, 7)), 128) },
			{ id: `${P}-block`, name: 'Pixel solid block', kind: 'tip', size: 64, draw: () => new Uint8Array(64 * 64).fill(255) },
			{ id: `${P}-sparkle`, name: 'Pixel sparkle', kind: 'tip', size: 64, draw: art(SPARKLE) },
			{ id: `${P}-glint`, name: 'Pixel glint', kind: 'tip', size: 64, draw: art(GLINT, 64, 0.62) },
			{ id: `${P}-star`, name: 'Pixel star', kind: 'tip', size: 64, draw: art(STAR) },
			{ id: `${P}-heart`, name: 'Pixel heart', kind: 'tip', size: 64, draw: art(HEART) },
			{ id: `${P}-coin`, name: 'Pixel coin', kind: 'tip', size: 64, draw: art(COIN, 64, 0.66) }
		],
		brushes: [
			// ---- pixel pens ----
			px({ slug: 'pencil-1', name: '1-pixel pencil', description: 'A one-pixel pencil with no smoothing at all: every pixel exactly where you put it.', size: 0.5, spacing: 4 }),
			px({ slug: 'square-2', name: '2-pixel square pen', description: 'A crisp 2 × 2 pixel square pen for bold pixel outlines.', size: 1, spacing: 4, texture: { tip: SQUARE } }),
			px({ slug: 'dash-blocks', name: 'Pixel dash blocks', description: 'A dashed line of 3 × 3 pixel blocks with even gaps, for borders and UI frames.', size: 1.5, spacing: 0.25, texture: { tip: SQUARE } }),
			px({ slug: 'square-4', name: '4-pixel block pen', description: 'A 4 × 4 pixel block for fast fills and big low-resolution shapes.', size: 2, spacing: 4, texture: { tip: SQUARE } }),
			px({ slug: 'strands', name: 'Pixel hair strands', description: 'A few one-pixel strands at once, for pixel hair, grass and fur.', size: 0.5, spacing: 4, smoothing: 1, texture: { strands: { count: 4, spread: 14, wobble: 0.3, taper: 0.2 } } }),
			px({ slug: 'pressure', name: 'Pressure pixel pen', description: 'A pixel pen that goes from one to four pixels wide as you press.', size: 2, spacing: 4, sizePressure: 0.8 }),
			px({ slug: 'dotted', name: 'Pixel dotted line', description: 'A line of single pixels with a gap between each.', size: 0.5, spacing: 0.25 }),
			px({ slug: 'spray', name: 'Pixel spray', description: 'Single pixels sprayed around the stroke, for noise, dirt and stars.', size: 0.5, spacing: 1.2, scatter: 14 }),
			px({ slug: 'chunky-spray', name: 'Chunky pixel spray', description: 'Big square pixels sprayed around: debris, confetti and rubble.', size: 1.5, spacing: 0.5, scatter: 5, sizeRandom: 0.4, texture: { tip: SQUARE } }),
			// ---- dithering ----
			px({ slug: 'checker', name: 'Checker dither', description: 'A 50% checkerboard dither: the classic in-between tone of pixel art.', size: 7, spacing: 3, texture: { grain: `${P}-checker`, grainScale: 1, grainStrength: 1 } }),
			px({ slug: 'dither-25', name: 'Light dither 25%', description: 'An ordered dither at one pixel in four, for light tones.', size: 7, spacing: 3, texture: { grain: `${P}-d25`, grainScale: 1, grainStrength: 1 } }),
			px({ slug: 'dither-75', name: 'Dark dither 75%', description: 'An ordered dither at three pixels in four, for dark tones.', size: 7, spacing: 3, texture: { grain: `${P}-d75`, grainScale: 1, grainStrength: 1 } }),
			px({ slug: 'dither-12', name: 'Sparse dither 12%', description: 'A sparse ordered dither, one pixel in eight, for the faintest tones.', size: 7, spacing: 3, texture: { grain: `${P}-d12`, grainScale: 1, grainStrength: 1 } }),
			px({ slug: 'rows', name: 'Row dither', description: 'Every other row of pixels: shading in horizontal lines.', size: 7, spacing: 3, texture: { grain: `${P}-rows`, grainScale: 1, grainStrength: 1 } }),
			px({ slug: 'columns', name: 'Column dither', description: 'Every other column of pixels: shading in upright lines.', size: 7, spacing: 3, texture: { grain: `${P}-cols`, grainScale: 1, grainStrength: 1 } }),
			px({ slug: 'diagonal', name: 'Diagonal dither', description: 'Thin diagonal pixel lines for glass, metal and rain.', size: 7, spacing: 3, texture: { grain: `${P}-diag`, grainScale: 1, grainStrength: 1 } }),
			px({ slug: 'grid', name: 'Pixel grid dither', description: 'A one-pixel grid for tiles, mesh and fences.', size: 7, spacing: 3, texture: { grain: `${P}-grid`, grainScale: 1, grainStrength: 1 } }),
			px({ slug: 'bricks', name: 'Pixel brick wall', description: 'Little pixel bricks with mortar lines, for castle and dungeon walls.', size: 8, spacing: 3, texture: { grain: `${P}-bricks`, grainScale: 2, grainStrength: 1 } }),
			// ---- low-res shading ----
			px({ slug: 'chunky-shade', name: 'Chunky low-res shade', description: 'See-through 4-pixel blocks that build up tone in steps, like a low-resolution screen.', size: 2, spacing: 1, opacity: 0.35, texture: { tip: SQUARE } }),
			b({ base: 'soft', slug: 'bayer-shade', name: 'Ordered dither shader', description: 'A soft shader that breaks into an ordered-dither pattern as it fades.', size: 20, spacing: 3, opacity: 0.9, texture: { grain: `${P}-bayer`, grainScale: 3, grainStrength: 1 }, set: { opaque: [1] } }),
			// ---- CRT ----
			b({ base: 'soft', slug: 'scanlines', name: 'CRT scanlines', description: 'Soft colour broken by the dark lines of an old TV screen.', size: 24, spacing: 3, opacity: 0.8, texture: { grain: `${P}-scanlines`, grainScale: 1, grainStrength: 1 } }),
			b({ base: 'soft', slug: 'grille', name: 'Aperture grille', description: 'The upright stripes of an old TV picture tube, close up.', size: 24, spacing: 3, opacity: 0.85, texture: { grain: `${P}-grille`, grainScale: 1.5, grainStrength: 1 } }),
			b({ base: 'soft', slug: 'shadow-mask', name: 'CRT shadow mask', description: 'The staggered dots of an old colour monitor’s screen, close up.', size: 24, spacing: 3, opacity: 0.85, texture: { grain: `${P}-mask`, grainScale: 1.5, grainStrength: 1 } }),
			b({ base: 'soft', slug: 'static', name: 'CRT static', description: 'Noisy, line-broken snow of a badly tuned TV.', size: 24, spacing: 3, opacity: 0.8, texture: { grain: `${P}-static`, grainScale: 1, grainStrength: 1 } }),
			// ---- 8-bit sparkles ----
			stamp(P, 'sparkle', '8-bit sparkle stamp', `${P}-sparkle`, 14),
			stamp(P, 'star', '8-bit star stamp', `${P}-star`, 14),
			stamp(P, 'heart', '8-bit heart stamp', `${P}-heart`, 14),
			stamp(P, 'coin', '8-bit coin stamp', `${P}-coin`, 14),
			px({ slug: 'twinkles', name: '8-bit twinkles', description: 'Pixel sparkles of a few sizes scattered along the stroke.', size: 6, spacing: 0.35, scatter: 2.5, sizeRandom: 0.5, texture: { tip: `${P}-sparkle` } }),
			px({ slug: 'glints', name: '8-bit glints', description: 'Little diagonal pixel glints, scattered: shine on gems, metal and water.', size: 4, spacing: 0.4, scatter: 2, sizeRandom: 0.4, texture: { tip: `${P}-glint` } })
		]
	}
];
