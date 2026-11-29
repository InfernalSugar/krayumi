/**
 * The brush library's vocabulary: what a pack, a brush and a texture are, and `brush()`,
 * which turns a short description ("a 12 px round, thinner when pressed lightly, on
 * watercolour paper…") into MyPaint settings on one of a few CC0 base brushes.
 *
 * MyPaint basics (for writing new brushes): `radius_logarithmic` is ln(radius in px);
 * a setting is [base value, {input: curve}] where an input adds curve(input) to the base
 * (pressure 0–1, random 0–1, direction 0–180, speed1/speed2 ~0–4); `opaque_multiply`
 * scales opacity, `dabs_per_actual_radius` is spacing, `offset_by_random` scatter (in
 * radii), `elliptical_dab_ratio`/`elliptical_dab_angle` squash and turn dabs.
 */
import type { BrushTexture } from '../../../packages/paint/src/brush-textures';

type Curve = [number, number][];
/** a MyPaint setting: its base value, and its inputs (input → curve) */
export type Setting = [number, Record<string, Curve>?];

export interface BrushDef {
	/** the full id, `<pack>-<name>` (lower case, a–z 0–9 -) */
	id: string;
	name: string;
	/** the CC0 pack brush it starts from */
	base: string;
	description: string;
	set: Record<string, Setting>;
	/** grain, tip, dual brush, strands, watercolour, stamp */
	texture?: Partial<BrushTexture>;
}

export interface TextureDef {
	/** lower case, a–z 0–9 - (shown to the engine and kept in brush settings) */
	id: string;
	name: string;
	/** grain: repeats over the canvas; tip: one brush shape */
	kind: 'grain' | 'tip';
	/** pixels a side: grains 128 or 256 (they must tile), tips 64–128 */
	size: number;
	/** the picture, size × size, 255 = paint */
	draw: () => Uint8Array;
}

export interface PackDef {
	/** lower case, a–z 0–9 -; also the brushes' id prefix and their picker category */
	id: string;
	name: string;
	/** one sentence for the pack (shown when packs are sold) */
	description: string;
	brushes: BrushDef[];
	/** pictures only this pack uses (shared ones live in textures.ts) */
	textures?: TextureDef[];
}

export const press = (...pts: Curve) => ({ pressure: pts });
/** a radius of `r` canvas pixels, as MyPaint keeps it */
export const px = (r: number) => Math.log(r);

/** the base brushes recipes start from (all CC0, in the MyPaint pack) */
export const BASES = {
	/** a plain round dab: hard or soft, any size */
	round: 'deevad-liner',
	/** a soft airbrush that builds up */
	soft: 'deevad-airbrush',
	/** a grainy pencil (its own scatter and pressure feel) */
	pencil: 'deevad-2b-pencil',
	/** a spray of dots */
	spray: 'deevad-spray'
} as const;

export interface Spec {
	pack: string;
	/** the brush's name within the pack (becomes `<pack>-<slug>`) */
	slug: string;
	name: string;
	description: string;
	base?: keyof typeof BASES;
	/** radius in canvas px at size 100% */
	size: number;
	/** 0: pressure doesn't change the size … 1: thin at light pressure, full when pressed */
	sizePressure?: number;
	/** 0–1: each dab's size varies at random */
	sizeRandom?: number;
	/** 0–1 */
	opacity?: number;
	/** 0: full strength at any pressure … 1: nearly clear at light pressure */
	opacityPressure?: number;
	/** 0–1: soft edge … hard edge */
	hardness?: number;
	/** dabs per radius (1: sparse, 4: smooth line, 0.3: far apart) */
	spacing?: number;
	/** how far dabs stray from the line, in radii */
	scatter?: number;
	/** squash (1 round, 3 flat nib) and angle in degrees */
	ratio?: number;
	angle?: number;
	/** the dab turns with the stroke's direction (as a line: 0–180°, so a picture that
	 * points one way flips on curves; `followFull` for those) */
	follow?: boolean;
	/** the dab turns with the stroke's heading, all the way round (0–360°): for pictures
	 * that point one way (flames, arrows, fringes, lashes) */
	followFull?: boolean;
	/** each dab turned at random (for scattered tips: set a tip picture) */
	spin?: boolean;
	/** steadier line (0 none … 3 very smooth) */
	smoothing?: number;
	/** 0–1: picks up and drags the colour under it */
	smudge?: number;
	eraser?: boolean;
	/** hard pixels, no anti-aliasing */
	pixel?: boolean;
	/** colour wobble per dab, 0–1 each */
	jitter?: { hue?: number; sat?: number; light?: number };
	/** more MyPaint settings (win over the above) */
	set?: Record<string, Setting>;
	texture?: Partial<BrushTexture>;
}

const slugOk = /^[a-z0-9]+(-[a-z0-9]+)*$/;

/** A brush from a short description (see `Spec`). */
export function brush(s: Spec): BrushDef {
	if (!slugOk.test(s.slug)) throw new Error(`${s.pack}/${s.slug}: slug must be a-z 0-9 -`);
	const base = s.base ?? 'round';
	const set: Record<string, Setting> = {
		color_h: [0],
		color_s: [0],
		radius_logarithmic: [
			px(s.size),
			...(s.sizePressure || s.sizeRandom
				? [
						{
							...(s.sizePressure
								? { pressure: [[0, -1.8 * s.sizePressure], [0.6, -0.35 * s.sizePressure], [1, 0.2 * s.sizePressure]] as Curve }
								: {}),
							...(s.sizeRandom ? { random: [[0, -1.2 * s.sizeRandom], [1, 0.5 * s.sizeRandom]] as Curve } : {})
						}
					]
				: [])
		] as Setting
	};
	if (base === 'round') {
		const op = s.opacityPressure ?? 0;
		set.opaque = [s.opacity ?? 1];
		set.opaque_multiply = [0, press([0, 0], [0.02, 1 - op], [1, 1])];
		set.hardness = [s.hardness ?? 0.9];
		set.anti_aliasing = [s.pixel ? 0 : 1];
		set.dabs_per_actual_radius = [s.spacing ?? 4];
		set.opaque_linearize = [s.spacing !== undefined && s.spacing < 1.5 ? 0 : 0.9];
	} else {
		if (s.opacity !== undefined) set.opaque = [s.opacity];
		if (s.hardness !== undefined) set.hardness = [s.hardness];
		if (s.spacing !== undefined) set.dabs_per_actual_radius = [s.spacing];
		if (s.opacityPressure !== undefined)
			set.opaque_multiply = [0, press([0, 0], [0.02, 1 - s.opacityPressure], [1, 1])];
	}
	if (s.scatter) set.offset_by_random = [s.scatter];
	// (a tip picture turns only with an oval dab: 1.02 is oval enough and looks round)
	if (s.ratio || s.spin || s.follow) set.elliptical_dab_ratio = [s.ratio ?? 1.02];
	if (s.follow && !s.followFull) set.elliptical_dab_angle = [s.angle ?? 90, { direction: [[0, 0], [180, 180]] }];
	else if (s.spin) set.elliptical_dab_angle = [0, { random: [[0, -180], [1, 180]] }];
	else if (s.angle !== undefined) set.elliptical_dab_angle = [s.angle];
	if (s.smoothing) set.slow_tracking = [s.smoothing];
	if (s.smudge) {
		set.smudge = [s.smudge];
		set.smudge_length = [0.5];
	}
	if (s.eraser) set.eraser = [1];
	if (s.pixel) set.snap_to_pixel = [1];
	if (s.jitter?.hue) set.change_color_h = [0, { random: [[0, -s.jitter.hue * 0.15], [1, s.jitter.hue * 0.15]] }];
	if (s.jitter?.sat) set.change_color_hsv_s = [0, { random: [[0, -s.jitter.sat], [1, s.jitter.sat]] }];
	if (s.jitter?.light) set.change_color_v = [0, { random: [[0, -s.jitter.light * 0.5], [1, s.jitter.light * 0.5]] }];
	Object.assign(set, s.set);
	return {
		id: `${s.pack}-${s.slug}`,
		name: s.name,
		base: BASES[base],
		description: s.description,
		set,
		...(s.texture || s.followFull
			? { texture: { ...s.texture, ...(s.followFull ? { heading: s.angle ?? 0 } : {}) } }
			: {})
	};
}

/** A stamp: one whole picture per tap (press and drag to size and turn it). */
export function stamp(
	pack: string,
	slug: string,
	name: string,
	tip: string,
	size = 24,
	description?: string
): BrushDef {
	const thing = name.replace(/ stamp$/i, '').toLowerCase();
	const a = /^[aeiou]/.test(thing) ? 'an' : 'a';
	return brush({
		pack,
		slug,
		name,
		description:
			description ?? `Tap to put down ${a} ${thing}; press and drag to make it bigger and turn it.`,
		size,
		hardness: 1,
		texture: { tip, stamp: true }
	});
}
