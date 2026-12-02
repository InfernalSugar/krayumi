/**
 * Layer styles: an outline (stroke), drop shadow and outer glow drawn around a
 * layer's paint, and the effects inside it (inner shadow, inner glow, bevel and
 * emboss, satin, colour / gradient / pattern overlay), by the engine
 * (crates/brush/src/style.rs), editable any time. Each effect keeps its settings while
 * it's off. The inner effects are kept only while one of them is on (a style without
 * them reads as it always has).
 */

import { FILTERS, type FilterKind, type FilterSpec } from './filters';

export type StrokePosition = 'outside' | 'inside' | 'centre';

export interface LayerStyle {
	stroke: {
		on: boolean;
		/** px, 1–100 */
		size: number;
		/** #rrggbb */
		colour: string;
		position: StrokePosition;
		/** 0–1 */
		opacity: number;
	};
	shadow: {
		on: boolean;
		colour: string;
		opacity: number;
		/** where the light comes from, degrees anticlockwise from the right (120 = upper left) */
		angle: number;
		/** px, 0–200 */
		distance: number;
		/** softness, px, 0–100 */
		blur: number;
	};
	glow: {
		on: boolean;
		colour: string;
		/** px, 1–100 */
		size: number;
		opacity: number;
	};
	innerShadow?: InnerEffect;
	innerGlow?: InnerEffect;
	bevel?: InnerEffect;
	satin?: InnerEffect;
	colourOverlay?: InnerEffect;
	gradientOverlay?: InnerEffect;
	patternOverlay?: InnerEffect;
	/** smart filters: filters kept on the layer, applied to its paint in order (up to 4) */
	filters?: SmartFilter[];
}

/** A smart filter: a filter's settings as the Adjust panel's, and whether it's on. */
export interface SmartFilter extends FilterSpec {
	on: boolean;
}

/** How many smart filters a layer can have (the engine's `SMART_FILTERS`). */
export const SMART_FILTERS = 4;

/** Smart filters from anywhere: known kinds, finite numbers, at most `SMART_FILTERS`. */
export function readFilters(v: unknown): SmartFilter[] {
	if (!Array.isArray(v)) return [];
	const kinds = FILTERS.map((f) => f.id as string);
	const fin = (x: unknown) => (typeof x === 'number' && Number.isFinite(x) ? x : 0);
	return v
		.filter((f) => f && typeof f === 'object' && kinds.includes((f as SmartFilter).kind))
		.slice(0, SMART_FILTERS)
		.map((f) => {
			const o = f as Record<string, unknown>;
			return {
				on: o.on !== false,
				kind: o.kind as FilterKind,
				a: fin(o.a),
				b: fin(o.b),
				c: fin(o.c),
				d: fin(o.d),
				mono: o.mono === true,
				seed: Math.max(0, Math.round(fin(o.seed)))
			};
		});
}

/** An inner effect's settings, as `INNER` lists them. */
export type InnerEffect = Record<string, boolean | number | string>;

/** A field of an inner effect: on, a colour, a number (range, default), an angle, a kind. */
type Field =
	| ['on']
	| ['colour', string]
	| ['num', number, number, number]
	| ['angle', number]
	| ['kind', string[]];

/** The effects inside the paint, their fields in order (as the engine reads them). */
export const INNER: [keyof LayerStyle, string, [string, Field][]][] = [
	[
		'innerShadow',
		'Inner shadow',
		[
			['on', ['on']],
			['colour', ['colour', '#000000']],
			['opacity', ['num', 0, 1, 0.5]],
			['angle', ['angle', 120]],
			['distance', ['num', 0, 200, 5]],
			['blur', ['num', 0, 100, 5]]
		]
	],
	[
		'innerGlow',
		'Inner glow',
		[
			['on', ['on']],
			['colour', ['colour', '#ffed87']],
			['size', ['num', 1, 100, 10]],
			['opacity', ['num', 0, 1, 0.75]]
		]
	],
	[
		'bevel',
		'Bevel and emboss',
		[
			['on', ['on']],
			['size', ['num', 1, 50, 6]],
			['angle', ['angle', 120]],
			['opacity', ['num', 0, 1, 0.75]],
			['depth', ['num', 0.1, 5, 1]]
		]
	],
	[
		'satin',
		'Satin',
		[
			['on', ['on']],
			['colour', ['colour', '#000000']],
			['opacity', ['num', 0, 1, 0.5]],
			['angle', ['angle', 19]],
			['distance', ['num', 0, 100, 11]],
			['size', ['num', 0, 100, 14]]
		]
	],
	[
		'colourOverlay',
		'Colour overlay',
		[
			['on', ['on']],
			['colour', ['colour', '#ff0000']],
			['opacity', ['num', 0, 1, 1]]
		]
	],
	[
		'gradientOverlay',
		'Gradient overlay',
		[
			['on', ['on']],
			['from', ['colour', '#000000']],
			['to', ['colour', '#ffffff']],
			['angle', ['angle', 90]],
			['opacity', ['num', 0, 1, 1]]
		]
	],
	[
		'patternOverlay',
		'Pattern overlay',
		[
			['on', ['on']],
			['kind', ['kind', ['dots', 'stripes', 'checks', 'grid']]],
			['scale', ['num', 2, 200, 12]],
			['colour', ['colour', '#000000']],
			['opacity', ['num', 0, 1, 0.5]]
		]
	]
];

/** An inner effect as it starts (off). */
export function innerDefault(key: keyof LayerStyle): InnerEffect {
	const fields = INNER.find((e) => e[0] === key)?.[2] ?? [];
	return Object.fromEntries(
		fields.map(([name, f]) => [
			name,
			f[0] === 'on' ? false : f[0] === 'num' ? f[3] : f[0] === 'kind' ? f[1][0] : f[1]
		])
	);
}

/** An inner effect from anywhere, each field checked (missing ones as they start). */
function readInner(key: keyof LayerStyle, v: unknown): InnerEffect {
	const o = part(v);
	const fields = INNER.find((e) => e[0] === key)?.[2] ?? [];
	return Object.fromEntries(
		fields.map(([name, f]) => {
			const x = o[name];
			switch (f[0]) {
				case 'on':
					return [name, x === true];
				case 'colour':
					return [name, colour(x, f[1])];
				case 'num':
					return [name, num(x, f[1], f[2], f[3])];
				case 'angle':
					return [name, ((num(x, -1e6, 1e6, f[1]) % 360) + 360) % 360 || 0];
				case 'kind':
					return [name, typeof x === 'string' && f[1].includes(x) ? x : f[1][0]];
			}
		})
	);
}

/** Any inner effect on. */
export const hasInner = (s: LayerStyle | null | undefined) =>
	!!s && INNER.some(([k]) => (s[k] as InnerEffect | undefined)?.on === true);

/** What a layer starts with (all off); the engine's default too. */
export const NO_STYLE: LayerStyle = {
	stroke: { on: false, size: 4, colour: '#000000', position: 'outside', opacity: 1 },
	shadow: { on: false, colour: '#000000', opacity: 0.5, angle: 120, distance: 10, blur: 8 },
	glow: { on: false, colour: '#ffed87', size: 12, opacity: 0.75 }
};

const POSITIONS: StrokePosition[] = ['outside', 'inside', 'centre'];

/** Any effect on. */
export const hasStyle = (s: LayerStyle | null | undefined) =>
	!!s && (s.stroke.on || s.shadow.on || s.glow.on || hasInner(s) || hasFilters(s));

/** Any smart filter on. */
export const hasFilters = (s: LayerStyle | null | undefined) => !!s?.filters?.some((f) => f.on);

const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);

/** The style as the numbers the engine reads (`setLayer`); none: empty. */
export function styleNumbers(s: LayerStyle | null | undefined): Float32Array {
	if (!s || sameStyle(s, null)) return new Float32Array();
	const { stroke: k, shadow: d, glow: g } = s;
	return new Float32Array([
		+k.on,
		k.size,
		...rgb(k.colour),
		POSITIONS.indexOf(k.position),
		k.opacity,
		+d.on,
		...rgb(d.colour),
		d.opacity,
		d.angle,
		d.distance,
		d.blur,
		+g.on,
		...rgb(g.colour),
		g.size,
		g.opacity,
		...(hasInner(s) || s.filters?.length ? innerNumbers(s) : []),
		...(s.filters?.length ? filterNumbers(s.filters) : [])
	]);
}

/** The smart filters' numbers: on, kind (its place in the menu; −1: none), a, b, c, d, grey,
 * pattern, for each of the `SMART_FILTERS` places. */
function filterNumbers(list: SmartFilter[]): number[] {
	const kinds = FILTERS.map((f) => f.id);
	return Array.from({ length: SMART_FILTERS }, (_, i) => {
		const f = list[i];
		return f
			? [+f.on, kinds.indexOf(f.kind), f.a, f.b, f.c, f.d, +f.mono, f.seed]
			: [0, -1, 0, 0, 0, 0, 0, 0];
	}).flat();
}

/** The inner effects' numbers, in the engine's order. */
function innerNumbers(s: LayerStyle): number[] {
	return INNER.flatMap(([key, , fields]) => {
		const e = (s[key] as InnerEffect | undefined) ?? innerDefault(key);
		return fields.flatMap(([name, f]) => {
			const v = e[name];
			if (f[0] === 'on') return [v === true ? 1 : 0];
			if (f[0] === 'colour') return rgb(String(v));
			if (f[0] === 'kind') return [Math.max(0, f[1].indexOf(String(v)))];
			return [Number(v)];
		});
	});
}

const num = (v: unknown, lo: number, hi: number, dflt: number) =>
	typeof v === 'number' && Number.isFinite(v) ? Math.min(hi, Math.max(lo, v)) : dflt;
const colour = (v: unknown, dflt: string) =>
	typeof v === 'string' && /^#[0-9a-f]{6}$/i.test(v) ? v.toLowerCase() : dflt;
const part = (v: unknown) => (v && typeof v === 'object' ? (v as Record<string, unknown>) : {});

/**
 * A style from anywhere (a file, someone else's app): every field checked and kept in
 * range, missing ones as `NO_STYLE`. Null when it isn't an object or has nothing on and
 * nothing changed (the same as no style).
 */
export function readStyle(v: unknown): LayerStyle | null {
	if (!v || typeof v !== 'object') return null;
	const o = v as Record<string, unknown>;
	const [k, d, g] = [part(o.stroke), part(o.shadow), part(o.glow)];
	const n = NO_STYLE;
	const s: LayerStyle = {
		stroke: {
			on: k.on === true,
			size: num(k.size, 1, 100, n.stroke.size),
			colour: colour(k.colour, n.stroke.colour),
			position: POSITIONS.includes(k.position as StrokePosition)
				? (k.position as StrokePosition)
				: n.stroke.position,
			opacity: num(k.opacity, 0, 1, n.stroke.opacity)
		},
		shadow: {
			on: d.on === true,
			colour: colour(d.colour, n.shadow.colour),
			opacity: num(d.opacity, 0, 1, n.shadow.opacity),
			angle: ((num(d.angle, -1e6, 1e6, n.shadow.angle) % 360) + 360) % 360 || 0,
			distance: num(d.distance, 0, 200, n.shadow.distance),
			blur: num(d.blur, 0, 100, n.shadow.blur)
		},
		glow: {
			on: g.on === true,
			colour: colour(g.colour, n.glow.colour),
			size: num(g.size, 1, 100, n.glow.size),
			opacity: num(g.opacity, 0, 1, n.glow.opacity)
		}
	};
	// the inner effects, while one of them is on
	const inner = INNER.map(([key]) => [key, readInner(key, o[key])] as const);
	if (inner.some(([, e]) => e.on === true))
		for (const [key, e] of inner) Object.assign(s, { [key]: e });
	// smart filters, while there are any
	const filters = readFilters(o.filters);
	if (filters.length) s.filters = filters;
	return sameStyle(s, null) ? null : s;
}

/** The same look (null = `NO_STYLE`). */
export function sameStyle(a: LayerStyle | null | undefined, b: LayerStyle | null | undefined) {
	const x = a ?? NO_STYLE;
	const y = b ?? NO_STYLE;
	const close = (p: number, q: number) => Math.abs(p - q) < 1e-3;
	return (
		x.stroke.on === y.stroke.on &&
		close(x.stroke.size, y.stroke.size) &&
		x.stroke.colour === y.stroke.colour &&
		x.stroke.position === y.stroke.position &&
		close(x.stroke.opacity, y.stroke.opacity) &&
		x.shadow.on === y.shadow.on &&
		x.shadow.colour === y.shadow.colour &&
		close(x.shadow.opacity, y.shadow.opacity) &&
		close(x.shadow.angle, y.shadow.angle) &&
		close(x.shadow.distance, y.shadow.distance) &&
		close(x.shadow.blur, y.shadow.blur) &&
		x.glow.on === y.glow.on &&
		x.glow.colour === y.glow.colour &&
		close(x.glow.size, y.glow.size) &&
		close(x.glow.opacity, y.glow.opacity) &&
		sameInner(x, y) &&
		sameFilters(x.filters ?? [], y.filters ?? [])
	);
}

/** The same smart filters, in the same order. */
function sameFilters(a: SmartFilter[], b: SmartFilter[]) {
	const close = (p: number, q: number) => Math.abs(p - q) < 1e-3;
	return (
		a.length === b.length &&
		a.every(
			(f, i) =>
				f.on === b[i].on &&
				f.kind === b[i].kind &&
				close(f.a, b[i].a) &&
				close(f.b, b[i].b) &&
				close(f.c, b[i].c) &&
				close(f.d, b[i].d) &&
				f.mono === b[i].mono &&
				f.seed === b[i].seed
		)
	);
}

/** The same inner effects (none on, either way, counts as the same). */
function sameInner(x: LayerStyle, y: LayerStyle) {
	if (!hasInner(x) && !hasInner(y)) return true;
	return INNER.every(([key, , fields]) => {
		const a = (x[key] as InnerEffect | undefined) ?? innerDefault(key);
		const b = (y[key] as InnerEffect | undefined) ?? innerDefault(key);
		return fields.every(([name]) =>
			typeof a[name] === 'number'
				? Math.abs(Number(a[name]) - Number(b[name])) < 1e-3
				: a[name] === b[name]
		);
	});
}
