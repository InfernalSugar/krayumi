/**
 * The Studio sets (the first 50 library brushes, merged in #374): watercolour washes,
 * gouache, dry media, lettering, shaders and stamps; and Manga & anime (#659). Their ids
 * (`studio-…`) predate the `<pack>-<name>` rule and stay as they are, so saved settings
 * keep working.
 */
import { brush, stamp as recipeStamp, type BrushDef, type PackDef, type Setting } from '../recipes.ts';
import { MANGA_PICTURES } from '../stamps-manga.ts';

type Curve = [number, number][];

interface StudioBrush extends BrushDef {
	category: string;
}

/** the Studio sets' categories, in the picker after Animation */
export const STUDIO_CATEGORIES: [string, string][] = [
	['studio-watercolour', 'Watercolour washes'],
	['studio-gouache', 'Gouache & acrylic'],
	['studio-dry', 'Charcoal, pastel & crayon'],
	['studio-lettering', 'Lettering'],
	['studio-texture', 'Texture & shading'],
	['studio-stamps', 'Stamps'],
	['studio-manga', 'Manga & anime']
];

const press = (...pts: Curve) => ({ pressure: pts });
/** full strength as soon as the pen touches */
const FULL_INK = press([0, 0], [0.02, 1], [1, 1]);
/** a radius of `px` canvas pixels, as MyPaint keeps it */
const px = (r: number) => Math.log(r);

const WATER_PAPER = { grain: 'pic-acg-paper-5', grainScale: 1.5 };

/** a soft round brush whose strokes settle as watercolour */
function wash(
	id: string,
	name: string,
	description: string,
	r: number,
	settle: { edge: number; bleed: number; granulation: number },
	more: { set?: Record<string, Setting>; texture?: BrushDef['texture'] } = {}
): StudioBrush {
	return {
		id: `studio-${id}`,
		name,
		category: 'studio-watercolour',
		base: 'deevad-liner',
		description,
		set: {
			color_h: [0],
			color_s: [0],
			anti_aliasing: [1],
			hardness: [0.55],
			opaque: [0.85],
			opaque_linearize: [0.9],
			opaque_multiply: [0, press([0, 0.35], [0.6, 0.85], [1, 1])],
			radius_logarithmic: [px(r), press([0, -0.35], [1, 0.1])],
			dabs_per_actual_radius: [4],
			slow_tracking: [1.2],
			...more.set
		},
		texture: { ...WATER_PAPER, grainStrength: 0.3, wash: settle, ...more.texture }
	};
}

function stamp(id: string, name: string): StudioBrush {
	return {
		id: `studio-stamp-${id}`,
		name: `${name} stamp`,
		category: 'studio-stamps',
		base: 'deevad-liner',
		description: `Tap to put down a ${name.toLowerCase()}; press and drag to make it bigger and turn it.`,
		set: {
			color_h: [0],
			color_s: [0],
			anti_aliasing: [1],
			hardness: [1],
			opaque: [1],
			opaque_multiply: [0, FULL_INK],
			radius_logarithmic: [px(24)]
		},
		texture: { tip: `tip-stamp-${id}`, stamp: true }
	};
}

/**
 * Manga & anime (#659): the brushes that need neither tapers (#583) nor glaze (#586).
 * (No school pen: an even ink line is already here, as the Animation set's Tone line,
 * deevad's Liner and Monoline, and every version tried came out their twin.)
 * (A function: STUDIO_BRUSHES below is built when this module loads.)
 */
function MANGA_BRUSHES(): StudioBrush[] {
	const P = 'studio-manga';
	const pic = (name: string, slug: string, description: string): StudioBrush => ({
		...recipeStamp(P, slug, name, `${P}-${slug}`, 24, description),
		category: P
	});
	return [
		pic('Eye shine oval', 'eye-oval', 'The big oval highlight in an anime eye: tap it on in white over the iris, or drag to lean it.'),
		pic(
			'Eye shine crescent',
			'eye-crescent',
			'A thin crescent of light reflected low in the iris; drag to turn it to the eye’s curve.'
		),
		pic('Eye shine dots', 'eye-dots', 'One round shine with a few smaller ones beside it, for bright, wet-looking eyes.'),
		pic('Twinkle star', 'twinkle-star', 'A tall, slender four-pointed twinkle for glints on eyes, metal and stars in the sky.'),
		pic('Cross glint', 'cross-glint', 'A lens glint of long hairline rays and a bright dot, for shine on glass and chrome.'),
		pic('Flare rings', 'flare-rings', 'A hot spot in thin rings, like light caught in a lens: for magic, sunlight and sparkle.'),
		{
			...brush({
				pack: P,
				slug: 'sparkle-scatter',
				name: 'Sparkle scatter',
				description:
					'Sparkles of every size scattered along the stroke: for shining eyes, magic and starry backdrops.',
				size: 7,
				hardness: 1,
				spacing: 0.6,
				scatter: 2.6,
				sizeRandom: 0.8,
				texture: { tip: `${P}-sparkle` }
			}),
			category: P
		},
		{
			...brush({
				pack: P,
				slug: 'tone-scrape',
				name: 'Tone scrape',
				description:
					'A hard, flat blade that scrapes screentone and ink away cleanly: for highlights cut out of tone.',
				size: 5,
				sizePressure: 0.6,
				hardness: 1,
				ratio: 2.4,
				angle: 40,
				smoothing: 0.6,
				eraser: true
			}),
			category: P
		}
	];
}

export const STUDIO_BRUSHES: StudioBrush[] = [
	// ---- watercolour washes ----
	wash(
		'wet-wash',
		'Wet wash',
		'A loose, see-through wash that dries with a darker rim and a little bloom: for skies and big shapes.',
		22,
		{ edge: 0.55, bleed: 0.25, granulation: 0.25 }
	),
	wash(
		'round-watercolour',
		'Round watercolour',
		'An everyday round watercolour brush: thinner at light pressure, a soft rim when it dries.',
		12,
		{ edge: 0.45, bleed: 0.12, granulation: 0.2 },
		{ set: { radius_logarithmic: [px(12), press([0, -0.9], [0.5, -0.2], [1, 0.15])] } }
	),
	wash(
		'flat-wash',
		'Flat wash',
		'A broad flat brush held at an angle: even bands of colour with crisp edges.',
		20,
		{ edge: 0.4, bleed: 0.08, granulation: 0.15 },
		{
			set: {
				elliptical_dab_ratio: [3.2],
				elliptical_dab_angle: [45],
				hardness: [0.75],
				radius_logarithmic: [px(20)]
			}
		}
	),
	wash(
		'bleeding-wash',
		'Bleeding wash',
		'Very wet paint that creeps out into the paper in uneven blooms.',
		16,
		{ edge: 0.35, bleed: 0.85, granulation: 0.2 }
	),
	wash(
		'granulating-wash',
		'Granulating wash',
		'Pigment that settles into the paper and leaves it speckled, like ultramarine or burnt umber.',
		20,
		{ edge: 0.3, bleed: 0.2, granulation: 0.9 },
		{ texture: { grain: 'pic-oga-paper-2', grainScale: 1.2, grainStrength: 0.4 } }
	),
	wash(
		'dry-brush-watercolour',
		'Dry-brush watercolour',
		'Little water on the brush: the paint catches only the top of the paper and breaks up.',
		14,
		{ edge: 0.3, bleed: 0, granulation: 0.3 },
		{
			set: { opaque: [0.95] },
			texture: { tip: 'pic-kr-tip-bristles', grainStrength: 0.7, grainScale: 1 }
		}
	),
	wash(
		'watercolour-glaze',
		'Watercolour glaze',
		'A thin, clear layer to lay over dry paint: build colour up a glaze at a time.',
		26,
		{ edge: 0.65, bleed: 0, granulation: 0.1 },
		{ set: { opaque: [0.6], hardness: [0.4] } }
	),
	wash(
		'wet-in-wet',
		'Wet-in-wet bloom',
		'Paint dropped into a wet patch: soft, spreading blooms with feathered edges.',
		26,
		{ edge: 0.2, bleed: 1, granulation: 0.3 },
		{ set: { opaque: [0.65], hardness: [0.35] } }
	),
	wash(
		'detail-watercolour',
		'Detail watercolour',
		'A small pointed brush for details and line work in a watercolour painting.',
		4,
		{ edge: 0.35, bleed: 0.05, granulation: 0.1 },
		{
			set: {
				opaque: [0.8],
				hardness: [0.7],
				radius_logarithmic: [px(4), press([0, -1], [0.5, -0.2], [1, 0.2])]
			}
		}
	),

	// ---- gouache & acrylic ----
	{
		id: 'studio-gouache-flat',
		name: 'Gouache flat',
		category: 'studio-gouache',
		base: 'deevad-liner',
		description: 'Flat, matte, opaque colour that covers what is under it, with a hint of canvas.',
		set: {
			color_h: [0],
			color_s: [0],
			hardness: [0.85],
			opaque: [1],
			opaque_multiply: [0, press([0, 0.6], [0.5, 1], [1, 1])],
			radius_logarithmic: [px(14), press([0, -0.4], [1, 0.1])],
			elliptical_dab_ratio: [1.8],
			elliptical_dab_angle: [60],
			dabs_per_actual_radius: [5]
		},
		texture: { grain: 'pic-kr-canvas', grainScale: 1, grainStrength: 0.3 }
	},
	{
		id: 'studio-dry-gouache',
		name: 'Dry gouache',
		category: 'studio-gouache',
		base: 'deevad-liner',
		description:
			'Gouache dragged with a drier brush: streaky and broken at the edges, solid when pressed.',
		set: {
			color_h: [0],
			color_s: [0],
			hardness: [0.9],
			opaque: [1],
			opaque_multiply: [0, press([0, 0.4], [1, 1])],
			radius_logarithmic: [px(14), press([0, -0.3], [1, 0.1])],
			dabs_per_actual_radius: [5]
		},
		texture: {
			tip: 'pic-kr-tip-bristles',
			grain: 'pic-kr-rough-paper',
			grainScale: 1,
			grainStrength: 0.55
		}
	},
	{
		id: 'studio-acrylic-bristle',
		name: 'Acrylic bristle',
		category: 'studio-gouache',
		base: 'deevad-liner',
		description:
			'A stiff bristle brush: thick strokes with bristle marks, turning with the stroke.',
		set: {
			color_h: [0],
			color_s: [0],
			hardness: [0.95],
			opaque: [1],
			opaque_multiply: [0, press([0, 0.5], [1, 1])],
			radius_logarithmic: [px(16)],
			elliptical_dab_ratio: [1.6],
			elliptical_dab_angle: [
				90,
				{
					direction: [
						[0, 0],
						[180, 180]
					]
				}
			],
			dabs_per_actual_radius: [6]
		},
		texture: {
			tip: 'pic-kr-tip-oil',
			dual: 'pic-kr-tip-rake',
			dualSize: 0.7,
			dualScatter: 0.2,
			dualCount: 2
		}
	},
	{
		id: 'studio-palette-knife',
		name: 'Palette knife',
		category: 'studio-gouache',
		base: 'deevad-liner',
		description:
			'Paint laid on with a knife: a long, flat, hard-edged smear that picks up the canvas.',
		set: {
			color_h: [0],
			color_s: [0],
			hardness: [1],
			opaque: [1],
			opaque_multiply: [0, FULL_INK],
			radius_logarithmic: [px(18)],
			elliptical_dab_ratio: [5],
			elliptical_dab_angle: [30],
			dabs_per_actual_radius: [6]
		},
		texture: { grain: 'pic-kr-rough-canvas', grainScale: 1, grainStrength: 0.5 }
	},

	// ---- charcoal, pastel & crayon ----
	{
		id: 'studio-vine-charcoal',
		name: 'Vine charcoal',
		category: 'studio-dry',
		base: 'deevad-2b-pencil',
		description:
			'Light, dusty charcoal that sits on the paper’s tooth: for loose drawing and early tones.',
		set: {
			opaque: [0.45],
			radius_logarithmic: [px(5), press([0, -0.4], [1, 0.2])],
			hardness: [0.6]
		},
		texture: {
			grain: 'pic-kr-paper-c-grain',
			grainScale: 1.2,
			grainStrength: 0.85,
			tip: 'pic-kr-tip-chalk-sparse'
		}
	},
	{
		id: 'studio-compressed-charcoal',
		name: 'Compressed charcoal',
		category: 'studio-dry',
		base: 'deevad-2b-pencil',
		description: 'Dense, deep blacks that fill the tooth as you press harder.',
		set: {
			opaque: [0.85],
			radius_logarithmic: [px(6), press([0, -0.3], [1, 0.2])],
			hardness: [0.8]
		},
		texture: {
			grain: 'pic-kr-rough-paper',
			grainScale: 1,
			grainStrength: 0.6,
			tip: 'pic-kr-tip-chalk-hard'
		}
	},
	{
		id: 'studio-soft-pastel',
		name: 'Soft pastel',
		category: 'studio-dry',
		base: 'deevad-liner',
		description: 'Chalky, soft colour that shows the pastel paper through it; press to fill it in.',
		set: {
			color_h: [0],
			color_s: [0],
			hardness: [0.5],
			opaque: [0.8],
			opaque_multiply: [0, press([0, 0.25], [1, 1])],
			radius_logarithmic: [px(12), press([0, -0.2], [1, 0.1])]
		},
		texture: {
			grain: 'pic-acg-paper-6',
			grainScale: 1.3,
			grainStrength: 0.75,
			tip: 'pic-kr-tip-chalk'
		}
	},
	{
		id: 'studio-oil-pastel',
		name: 'Oil pastel',
		category: 'studio-dry',
		base: 'deevad-liner',
		description: 'Waxy, rich colour that skips over the grain at the edges of the stroke.',
		set: {
			color_h: [0],
			color_s: [0],
			hardness: [0.75],
			opaque: [0.95],
			opaque_multiply: [0, press([0, 0.55], [1, 1])],
			radius_logarithmic: [px(9), press([0, -0.2], [1, 0.1])]
		},
		texture: {
			grain: 'pic-kr-hard-grain',
			grainScale: 1,
			grainStrength: 0.55,
			tip: 'pic-kr-tip-chalk-hard'
		}
	},
	{
		id: 'studio-wax-crayon',
		name: 'Wax crayon',
		category: 'studio-dry',
		base: 'deevad-liner',
		description: 'A child’s crayon on rough paper: bright and broken, with white flecks.',
		set: {
			color_h: [0],
			color_s: [0],
			hardness: [0.7],
			opaque: [0.9],
			opaque_multiply: [0, press([0, 0.5], [1, 1])],
			radius_logarithmic: [px(6)],
			offset_by_random: [0.25]
		},
		texture: { grain: 'pic-oga-paper-4', grainScale: 0.9, grainStrength: 0.85 }
	},
	{
		id: 'studio-conte',
		name: 'Conté stick',
		category: 'studio-dry',
		base: 'deevad-liner',
		description: 'A square chalk stick on its side: broad, textured strokes for tone and form.',
		set: {
			color_h: [0],
			color_s: [0],
			hardness: [0.85],
			opaque: [0.8],
			opaque_multiply: [0, press([0, 0.3], [1, 1])],
			radius_logarithmic: [px(10)],
			elliptical_dab_ratio: [2.6],
			elliptical_dab_angle: [20]
		},
		texture: { grain: 'pic-kr-paper-torchon', grainScale: 1, grainStrength: 0.7 }
	},
	{
		id: 'studio-graphite-stick',
		name: 'Graphite stick',
		category: 'studio-dry',
		base: 'deevad-2b-pencil',
		description:
			'A thick, soft graphite block: smooth, silvery shading that keeps the paper’s grain.',
		set: {
			opaque: [0.35],
			radius_logarithmic: [px(7), press([0, -0.3], [1, 0.2])],
			hardness: [0.55]
		},
		texture: { grain: 'pic-kr-paper-default', grainScale: 1, grainStrength: 0.5 }
	},

	// ---- lettering ----
	{
		id: 'studio-monoline',
		name: 'Monoline',
		category: 'studio-lettering',
		base: 'deevad-liner',
		description: 'One even width whatever the pressure, smoothed: for clean hand lettering.',
		set: {
			color_h: [0],
			color_s: [0],
			anti_aliasing: [1],
			hardness: [0.95],
			opaque: [1],
			opaque_multiply: [0, FULL_INK],
			radius_logarithmic: [px(3)],
			slow_tracking: [2.6],
			dabs_per_actual_radius: [4]
		}
	},
	{
		id: 'studio-brush-lettering',
		name: 'Brush lettering',
		category: 'studio-lettering',
		base: 'deevad-liner',
		description:
			'Hairline upstrokes and thick downstrokes: press on the way down, ease off on the way up.',
		set: {
			color_h: [0],
			color_s: [0],
			anti_aliasing: [1],
			hardness: [0.95],
			opaque: [1],
			opaque_multiply: [0, FULL_INK],
			radius_logarithmic: [px(7), press([0, -1.9], [0.35, -0.9], [0.75, -0.1], [1, 0.25])],
			slow_tracking: [2.2],
			dabs_per_actual_radius: [4]
		}
	},
	{
		id: 'studio-chisel-calligraphy',
		name: 'Chisel calligraphy',
		category: 'studio-lettering',
		base: 'deevad-liner',
		description:
			'A broad nib held at 45°: thick and thin strokes come from the direction you draw in.',
		set: {
			color_h: [0],
			color_s: [0],
			anti_aliasing: [1],
			hardness: [0.97],
			opaque: [1],
			opaque_multiply: [0, FULL_INK],
			radius_logarithmic: [px(8)],
			elliptical_dab_ratio: [7],
			elliptical_dab_angle: [45],
			slow_tracking: [1.6],
			dabs_per_actual_radius: [6]
		}
	},
	{
		id: 'studio-pointed-nib',
		name: 'Pointed nib',
		category: 'studio-lettering',
		base: 'deevad-liner',
		description:
			'A flexible steel nib for copperplate: hair-thin until you press and the tines open.',
		set: {
			color_h: [0],
			color_s: [0],
			anti_aliasing: [1],
			hardness: [0.95],
			opaque: [1],
			opaque_multiply: [0, FULL_INK],
			radius_logarithmic: [px(4), press([0, -1.4], [0.5, -0.4], [1, 0.45])],
			slow_tracking: [2],
			dabs_per_actual_radius: [4]
		}
	},
	{
		id: 'studio-dry-ink-brush',
		name: 'Dry ink brush',
		category: 'studio-lettering',
		base: 'deevad-liner',
		description: 'An inky brush running dry: bold strokes with bristle streaks and broken edges.',
		set: {
			color_h: [0],
			color_s: [0],
			hardness: [0.95],
			opaque: [1],
			opaque_multiply: [0, FULL_INK],
			radius_logarithmic: [px(8), press([0, -1], [0.6, -0.1], [1, 0.2])],
			elliptical_dab_angle: [
				90,
				{
					direction: [
						[0, 0],
						[180, 180]
					]
				}
			],
			elliptical_dab_ratio: [1.4],
			dabs_per_actual_radius: [6]
		},
		texture: {
			tip: 'pic-kr-tip-bristles',
			grain: 'pic-kr-rough-paper',
			grainScale: 1,
			grainStrength: 0.3
		}
	},
	{
		id: 'studio-marker-lettering',
		name: 'Marker lettering',
		category: 'studio-lettering',
		base: 'deevad-liner',
		description: 'A chisel-tip marker: slightly see-through, so crossing strokes show darker.',
		set: {
			color_h: [0],
			color_s: [0],
			anti_aliasing: [1],
			hardness: [0.9],
			opaque: [0.8],
			opaque_multiply: [0, FULL_INK],
			radius_logarithmic: [px(7)],
			elliptical_dab_ratio: [2.4],
			elliptical_dab_angle: [30],
			slow_tracking: [1.4]
		}
	},

	// ---- texture & shading ----
	{
		id: 'studio-grainy-shader',
		name: 'Grainy shader',
		category: 'studio-texture',
		base: 'deevad-airbrush',
		description: 'A big soft brush full of fine grain: for soft, gritty shadows and light.',
		set: { dabs_per_actual_radius: [3.5], color_h: [0], color_s: [0], opaque: [0.8], radius_logarithmic: [px(30)] },
		texture: { grain: 'pic-kr-sand', grainScale: 0.8, grainStrength: 0.85 }
	},
	{
		id: 'studio-noise-shader',
		name: 'Noise shader',
		category: 'studio-texture',
		base: 'deevad-airbrush',
		description: 'Shading made of coarse noise: the grainy look of cheap screen prints and retro posters.',
		set: { dabs_per_actual_radius: [3.5], color_h: [0], color_s: [0], opaque: [0.85], radius_logarithmic: [px(30)] },
		texture: { grain: 'pic-kr-hard-grain', grainScale: 0.7, grainStrength: 1 }
	},
	{
		id: 'studio-halftone-shader',
		name: 'Halftone shader',
		category: 'studio-texture',
		base: 'deevad-airbrush',
		description: 'Shade in comic-book dots, as printed screentone: press harder for darker dots.',
		set: { dabs_per_actual_radius: [3.5], color_h: [0], color_s: [0], opaque: [0.9], radius_logarithmic: [px(36)] },
		texture: { grain: 'grain-halftone-dots', grainScale: 0.6, grainStrength: 1 }
	},
	{
		id: 'studio-halftone-lines',
		name: 'Halftone lines',
		category: 'studio-texture',
		base: 'deevad-airbrush',
		description: 'A screentone of fine level lines, for flat comic shading and skies.',
		set: { dabs_per_actual_radius: [3.5], color_h: [0], color_s: [0], opaque: [0.9], radius_logarithmic: [px(36)] },
		texture: { grain: 'grain-halftone-lines', grainScale: 0.6, grainStrength: 1 }
	},
	{
		id: 'studio-hatching-shader',
		name: 'Hatching shader',
		category: 'studio-texture',
		base: 'deevad-airbrush',
		description: 'Shading that comes out as drawn cross-hatching.',
		set: { dabs_per_actual_radius: [3.5], color_h: [0], color_s: [0], opaque: [0.8], radius_logarithmic: [px(30)] },
		texture: { grain: 'pic-kr-crosshatch', grainScale: 0.8, grainStrength: 1 }
	},
	{
		id: 'studio-spray-paint',
		name: 'Spray paint',
		category: 'studio-texture',
		base: 'deevad-airbrush',
		description: 'A spray can: a fine mist of specks, dense in the middle and thin at the edges.',
		set: { dabs_per_actual_radius: [3.5], color_h: [0], color_s: [0], opaque: [0.9], radius_logarithmic: [px(30)] },
		texture: { grain: 'pic-kr-sand', grainScale: 1.8, grainStrength: 1 }
	},
	{
		id: 'studio-spatter',
		name: 'Paint spatter',
		category: 'studio-texture',
		base: 'deevad-liner',
		description: 'Flicked paint: scattered splats and droplets along the stroke.',
		set: {
			color_h: [0],
			color_s: [0],
			hardness: [1],
			opaque: [1],
			opaque_multiply: [0, FULL_INK],
			// (sizes vary through the radius itself: MyPaint lightens dabs that
			// radius_by_random makes bigger)
			radius_logarithmic: [
				px(7),
				{
					random: [
						[0, -1.2],
						[0.7, 0],
						[1, 0.7]
					]
				}
			],
			offset_by_random: [3],
			opaque_linearize: [0],
			dabs_per_actual_radius: [0.5]
		},
		texture: { tip: 'tip-stamp-splat' }
	},
	{
		id: 'studio-stipple',
		name: 'Stipple dots',
		category: 'studio-texture',
		base: 'deevad-liner',
		description: 'Clusters of little dots: for stippled shading, freckles and texture.',
		set: {
			color_h: [0],
			color_s: [0],
			hardness: [1],
			opaque: [1],
			opaque_multiply: [0, FULL_INK],
			radius_logarithmic: [
				px(2),
				{
					random: [
						[0, -0.4],
						[1, 0.3]
					]
				}
			],
			offset_by_random: [4],
			opaque_linearize: [0],
			dabs_per_actual_radius: [1.2]
		}
	},

	// ---- stamps ----
	stamp('leaf', 'Leaf'),
	stamp('star', 'Star'),
	stamp('sparkle', 'Sparkle'),
	stamp('heart', 'Heart'),
	stamp('flower', 'Flower'),
	stamp('daisy', 'Daisy'),
	stamp('cloud', 'Cloud'),
	stamp('grass', 'Grass tuft'),
	stamp('drop', 'Raindrop'),
	stamp('splat', 'Splat'),
	stamp('pine', 'Pine tree'),
	stamp('moon', 'Moon'),
	stamp('bubble', 'Bubble'),
	stamp('paw', 'Paw print'),
	stamp('snowflake', 'Snowflake'),
	stamp('butterfly', 'Butterfly'),

	// ---- manga & anime (#659; its pictures: stamps-manga.ts) ----
	...MANGA_BRUSHES()
];

const ABOUT: Record<string, string> = {
	'studio-watercolour': 'Watercolour that dries like the real thing: pale middles, dark rims, blooms and granulation.',
	'studio-gouache': 'Opaque, matte paint: flat gouache, dry brush, bristles and the palette knife.',
	'studio-dry': 'Charcoal, pastel, crayon and graphite that catch the paper’s grain.',
	'studio-lettering': 'Monoline, brush lettering, chisel and pointed nibs for hand lettering.',
	'studio-texture': 'Grainy and noisy shaders, screentones, hatching, spray, spatter and stipple.',
	'studio-stamps': 'Sixteen everyday stamps: tap to place, drag to size and turn.',
	'studio-manga':
		'Eye shines, twinkles, a sparkle scatter and a tone scrape for manga and anime.'
};

export const PACKS: PackDef[] = STUDIO_CATEGORIES.map(([id, name]) => ({
	id,
	name,
	description: ABOUT[id],
	brushes: STUDIO_BRUSHES.filter((b) => b.category === id).map(({ category: _, ...b }) => b),
	...(id === 'studio-manga' ? { textures: MANGA_PICTURES } : {})
}));
