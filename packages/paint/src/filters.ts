/**
 * Filters for the Adjust panel (Procreate's Adjustments, Photoshop's Filter menu).
 * The engine does the pixel work (crates/brush/src/filters.rs); this is each
 * filter's settings as the panel shows them.
 */

export type FilterKind =
	| 'gaussian'
	| 'box'
	| 'zoom'
	| 'spin'
	| 'perspective'
	| 'perspective-dir'
	| 'surface'
	| 'sharpen'
	| 'motion'
	| 'noise'
	| 'halftone'
	| 'chromatic'
	| 'bloom'
	| 'glitch'
	| 'lens'
	| 'unsharp'
	| 'median'
	| 'highpass'
	| 'emboss'
	| 'pixelate'
	| 'oil'
	| 'edges'
	| 'clouds'
	| 'lens-distort'
	| 'displace'
	| 'vignette'
	| 'posterize'
	| 'threshold'
	| 'invert'
	| 'colour-alpha'
	| 'remove-white';

/** The filter menu's groups, in order. */
export const FILTER_GROUPS = ['Blur', 'Sharpen', 'Stylise', 'Distort', 'Colour'] as const;
export type FilterGroup = (typeof FILTER_GROUPS)[number];

/** A filter and its settings, as the engine takes them (`a`, `b`, `c` per filter). */
export interface FilterSpec {
	kind: FilterKind;
	a: number;
	b: number;
	c: number;
	/** a fourth setting (the directional blur's angle; colour to alpha's blue; 0 for the
	 * rest). Colour to alpha's colour is `b`, `c`, `d` (red, green, blue, 0–1). */
	d: number;
	/** noise and halftone: grey instead of colour */
	mono: boolean;
	/** noise and glitch: which pattern */
	seed: number;
}

export interface FilterSlider {
	key: 'a' | 'b' | 'c' | 'd';
	label: string;
	min: number;
	max: number;
	/** shown value = setting × scale */
	scale: number;
	unit: string;
}

export interface FilterInfo {
	id: FilterKind;
	label: string;
	group: FilterGroup;
	sliders: FilterSlider[];
	/** settings when picked (something shows straight away) */
	start: { a: number; b: number; c: number; d?: number };
	/** has a grey / colour switch */
	mono?: boolean;
	/** has a "new pattern" button */
	seeded?: boolean;
	/** has a colour (`b`, `c`, `d`: red, green, blue 0–1) */
	colour?: boolean;
}

const pct = (key: FilterSlider['key'], label: string, max = 100): FilterSlider => ({
	key,
	label,
	min: 0,
	max,
	scale: 100,
	unit: '%'
});
const px = (key: FilterSlider['key'], label: string, min: number, max: number): FilterSlider => ({
	key,
	label,
	min,
	max,
	scale: 1,
	unit: ' px'
});

const centre: FilterSlider[] = [pct('b', 'Centre across'), pct('c', 'Centre down')];

export const FILTERS: FilterInfo[] = [
	{
		id: 'gaussian',
		group: 'Blur',
		label: 'Gaussian blur',
		sliders: [{ key: 'a', label: 'Radius', min: 0, max: 100, scale: 1, unit: ' px' }],
		start: { a: 8, b: 0, c: 0 }
	},
	{
		id: 'box',
		group: 'Blur',
		label: 'Box blur',
		sliders: [px('a', 'Radius', 1, 100)],
		start: { a: 8, b: 0, c: 0 }
	},
	{
		id: 'lens',
		group: 'Blur',
		label: 'Lens blur',
		sliders: [
			px('a', 'Radius', 1, 100),
			pct('b', 'Highlights'),
			{ key: 'c', label: 'Blades', min: 0, max: 8, scale: 1, unit: '' }
		],
		start: { a: 10, b: 0.5, c: 0 }
	},
	{
		id: 'zoom',
		group: 'Blur',
		label: 'Zoom blur',
		sliders: [pct('a', 'Amount'), ...centre],
		start: { a: 0.2, b: 0.5, c: 0.5 }
	},
	{
		id: 'spin',
		group: 'Blur',
		label: 'Spin blur',
		sliders: [{ key: 'a', label: 'Angle', min: 0, max: 90, scale: 1, unit: '°' }, ...centre],
		start: { a: 10, b: 0.5, c: 0.5 }
	},
	{
		id: 'perspective',
		group: 'Blur',
		label: 'Perspective blur',
		sliders: [pct('a', 'Amount'), ...centre],
		start: { a: 0.3, b: 0.5, c: 0.5 }
	},
	{
		id: 'perspective-dir',
		group: 'Blur',
		label: 'Directional blur',
		sliders: [
			pct('a', 'Amount'),
			...centre,
			{ key: 'd', label: 'Angle', min: -180, max: 180, scale: 1, unit: '°' }
		],
		start: { a: 0.3, b: 0.5, c: 0.5, d: 0 }
	},
	{
		id: 'surface',
		group: 'Blur',
		label: 'Surface blur',
		sliders: [px('a', 'Radius', 1, 30), pct('b', 'Threshold')],
		start: { a: 6, b: 0.1, c: 0 }
	},
	{
		id: 'motion',
		group: 'Blur',
		label: 'Motion blur',
		sliders: [
			{ key: 'a', label: 'Angle', min: -180, max: 180, scale: 1, unit: '°' },
			px('b', 'Distance', 0, 100)
		],
		start: { a: 0, b: 20, c: 0 }
	},
	{
		id: 'median',
		group: 'Blur',
		label: 'Reduce noise',
		sliders: [px('a', 'Radius', 1, 20)],
		start: { a: 2, b: 0, c: 0 }
	},
	{
		id: 'sharpen',
		group: 'Sharpen',
		label: 'Sharpen',
		sliders: [pct('a', 'Amount', 300), px('b', 'Radius', 1, 20)],
		start: { a: 1, b: 3, c: 0 }
	},
	{
		id: 'unsharp',
		group: 'Sharpen',
		label: 'Unsharp mask',
		sliders: [pct('a', 'Amount', 500), px('b', 'Radius', 1, 50), pct('c', 'Threshold', 50)],
		start: { a: 1, b: 3, c: 0.02 }
	},
	{
		id: 'highpass',
		group: 'Sharpen',
		label: 'High pass',
		sliders: [px('a', 'Radius', 1, 100)],
		start: { a: 6, b: 0, c: 0 }
	},
	{
		id: 'noise',
		group: 'Stylise',
		label: 'Noise',
		sliders: [pct('a', 'Amount')],
		start: { a: 0.2, b: 0, c: 0 },
		mono: true,
		seeded: true
	},
	{
		id: 'halftone',
		group: 'Stylise',
		label: 'Halftone',
		sliders: [px('a', 'Dot size', 2, 40)],
		start: { a: 8, b: 0, c: 0 },
		mono: true
	},
	{
		id: 'emboss',
		group: 'Stylise',
		label: 'Emboss',
		sliders: [
			{ key: 'a', label: 'Angle', min: -180, max: 180, scale: 1, unit: '°' },
			px('b', 'Height', 1, 20),
			pct('c', 'Amount', 500)
		],
		start: { a: 135, b: 2, c: 2 }
	},
	{
		id: 'pixelate',
		group: 'Stylise',
		label: 'Pixelate',
		sliders: [px('a', 'Cell size', 2, 200)],
		start: { a: 12, b: 0, c: 0 }
	},
	{
		id: 'oil',
		group: 'Stylise',
		label: 'Oil paint',
		sliders: [px('a', 'Brush size', 1, 30)],
		start: { a: 5, b: 0, c: 0 }
	},
	{
		id: 'edges',
		group: 'Stylise',
		label: 'Find edges',
		sliders: [pct('a', 'Amount', 400)],
		start: { a: 1, b: 0, c: 0 }
	},
	{
		id: 'glitch',
		group: 'Stylise',
		label: 'Glitch',
		sliders: [pct('a', 'Amount'), px('b', 'Block size', 2, 80)],
		start: { a: 0.4, b: 12, c: 0 },
		seeded: true
	},
	{
		id: 'bloom',
		group: 'Stylise',
		label: 'Bloom',
		sliders: [pct('a', 'Threshold'), px('b', 'Size', 1, 80), pct('c', 'Strength', 200)],
		start: { a: 0.6, b: 20, c: 1 }
	},
	{
		id: 'clouds',
		group: 'Stylise',
		label: 'Clouds',
		sliders: [
			px('a', 'Size', 4, 1000),
			{ key: 'b', label: 'Detail', min: 1, max: 8, scale: 1, unit: '' }
		],
		start: { a: 200, b: 6, c: 0 },
		seeded: true
	},
	{
		id: 'chromatic',
		group: 'Distort',
		label: 'Chromatic aberration',
		sliders: [px('a', 'Amount', 0, 60)],
		start: { a: 8, b: 0, c: 0 }
	},
	{
		id: 'lens-distort',
		group: 'Distort',
		label: 'Lens distortion',
		sliders: [{ key: 'a', label: 'Amount', min: -100, max: 100, scale: 100, unit: '%' }, ...centre],
		start: { a: 0.3, b: 0.5, c: 0.5 }
	},
	{
		id: 'displace',
		group: 'Distort',
		label: 'Displace',
		sliders: [px('a', 'Amount', 0, 200), px('b', 'Size', 4, 500)],
		start: { a: 20, b: 80, c: 0 },
		seeded: true
	},
	{
		id: 'vignette',
		group: 'Distort',
		label: 'Vignette',
		sliders: [pct('a', 'Amount'), pct('b', 'Size'), pct('c', 'Softness')],
		start: { a: 0.6, b: 0.4, c: 0.5 }
	},
	{
		id: 'posterize',
		group: 'Colour',
		label: 'Posterize',
		sliders: [{ key: 'a', label: 'Levels', min: 2, max: 32, scale: 1, unit: '' }],
		start: { a: 4, b: 0, c: 0 }
	},
	{
		id: 'threshold',
		group: 'Colour',
		label: 'Threshold',
		sliders: [pct('a', 'Level')],
		start: { a: 0.5, b: 0, c: 0 }
	},
	{
		id: 'invert',
		group: 'Colour',
		label: 'Invert',
		sliders: [pct('a', 'Amount')],
		start: { a: 1, b: 0, c: 0 }
	},
	{
		id: 'colour-alpha',
		group: 'Colour',
		label: 'Colour to alpha',
		sliders: [pct('a', 'Threshold')],
		start: { a: 0.05, b: 1, c: 1, d: 1 },
		colour: true
	},
	{
		id: 'remove-white',
		group: 'Colour',
		label: 'Remove white',
		sliders: [pct('a', 'Threshold')],
		start: { a: 0.05, b: 0, c: 0 }
	}
];

export const filterInfo = (kind: FilterKind): FilterInfo =>
	FILTERS.find((f) => f.id === kind) ?? FILTERS[0];

/** A filter with its starting settings (keeping the pattern and grey switch). */
export function pickFilter(kind: FilterKind, was?: FilterSpec): FilterSpec {
	return {
		kind,
		d: 0,
		...filterInfo(kind).start,
		mono: was?.mono ?? false,
		seed: was?.seed ?? 1
	};
}

/** Another pattern for noise and glitch. */
export const reseed = (f: FilterSpec): FilterSpec => ({ ...f, seed: (f.seed % 9973) + 1 });

/** Screen px a drag across the canvas takes to sweep a filter's main setting end to end. */
export const DRAG_SPAN = 600;

/**
 * Drag to adjust: the filter's main (first) setting moved by a drag of `dx` screen px
 * from where it was (`from`), kept within its slider's range.
 */
export function dragFilter(from: FilterSpec, dx: number): FilterSpec {
	const s = filterInfo(from.kind).sliders[0];
	if (!s) return from;
	const shown = from[s.key] * s.scale + (dx / DRAG_SPAN) * (s.max - s.min);
	const v = Math.min(s.max, Math.max(s.min, Math.round(shown)));
	return { ...from, [s.key]: v / s.scale };
}
