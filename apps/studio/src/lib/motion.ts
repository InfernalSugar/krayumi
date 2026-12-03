/**
 * Keyframed layer properties (Krita's and Procreate Dreams'): a layer's opacity, position,
 * size and turn set on keys at frames, eased between them, so a cel fades, slides, grows
 * or turns across a cut without redrawing. The engine shows a layer moved as its keys say
 * at the frame on show (`setLayerMotion`); nothing about its paint changes.
 *
 * Keys are a layer's, by frame within the cut (the same keys apply in every cut the layer
 * is in). Between two keys the first key's ease says how the values go.
 */

export type Ease = 'linear' | 'in' | 'out' | 'inout' | 'hold';

export const EASES: { id: Ease; label: string }[] = [
	{ id: 'linear', label: 'Even' },
	{ id: 'in', label: 'Ease in' },
	{ id: 'out', label: 'Ease out' },
	{ id: 'inout', label: 'Ease in and out' },
	{ id: 'hold', label: 'Hold' }
];

/** A layer's look on a key's frame. */
export interface Motion {
	/** 0–1 */
	opacity: number;
	/** px across and down */
	x: number;
	y: number;
	/** 1 = as drawn */
	scale: number;
	/** degrees, anticlockwise */
	angle: number;
}

export interface Key extends Motion {
	/** frame within the cut (0-based) */
	frame: number;
	ease: Ease;
}

export const STILL: Motion = { opacity: 1, x: 0, y: 0, scale: 1, angle: 0 };

/** How many keys a layer keeps. */
export const MAX_KEYS = 500;

const shape = (e: Ease, t: number) =>
	e === 'in'
		? t * t
		: e === 'out'
			? 1 - (1 - t) * (1 - t)
			: e === 'inout'
				? t * t * (3 - 2 * t)
				: e === 'hold'
					? 0
					: t;

/** The layer's look at `frame` from its keys (sorted by frame): before the first, the first;
 * after the last, the last; between, eased by the earlier key. */
export function motionAt(keys: Key[], frame: number): Motion {
	if (!keys.length) return STILL;
	if (frame <= keys[0].frame) return pick(keys[0]);
	const last = keys[keys.length - 1];
	if (frame >= last.frame) return pick(last);
	let i = 0;
	while (i + 1 < keys.length && keys[i + 1].frame <= frame) i++;
	const [a, b] = [keys[i], keys[i + 1]];
	const t = shape(a.ease, (frame - a.frame) / (b.frame - a.frame));
	const mix = (p: number, q: number) => p + (q - p) * t;
	return {
		opacity: mix(a.opacity, b.opacity),
		x: mix(a.x, b.x),
		y: mix(a.y, b.y),
		scale: mix(a.scale, b.scale),
		angle: mix(a.angle, b.angle)
	};
}

const pick = (k: Motion): Motion => ({
	opacity: k.opacity,
	x: k.x,
	y: k.y,
	scale: k.scale,
	angle: k.angle
});

/** Whether a look changes nothing. */
export const isStill = (m: Motion) =>
	Math.abs(m.opacity - 1) < 1e-4 &&
	Math.abs(m.x) < 1e-3 &&
	Math.abs(m.y) < 1e-3 &&
	Math.abs(m.scale - 1) < 1e-4 &&
	Math.abs(m.angle) < 1e-3;

/** The keys with one set at `frame` (replacing a key there), sorted. */
export function setKey(keys: Key[], key: Key): Key[] {
	return [...keys.filter((k) => k.frame !== key.frame), key]
		.sort((a, b) => a.frame - b.frame)
		.slice(0, MAX_KEYS);
}

/** The keys without the one at `frame`. */
export const removeKey = (keys: Key[], frame: number) => keys.filter((k) => k.frame !== frame);

/** Keys from anywhere (a file, someone else's app): each checked, kept in range, sorted,
 * one a frame. */
export function readKeys(v: unknown): Key[] {
	if (!Array.isArray(v)) return [];
	const num = (x: unknown, lo: number, hi: number, d: number) =>
		typeof x === 'number' && Number.isFinite(x) ? Math.min(hi, Math.max(lo, x)) : d;
	const eases = EASES.map((e) => e.id as string);
	const out: Key[] = [];
	for (const k of v) {
		if (!k || typeof k !== 'object') continue;
		const o = k as Record<string, unknown>;
		if (typeof o.frame !== 'number' || !Number.isFinite(o.frame) || o.frame < 0) continue;
		const frame = Math.min(1e6, o.frame);
		out.push({
			frame: Math.round(frame),
			opacity: num(o.opacity, 0, 1, 1),
			x: num(o.x, -1e5, 1e5, 0),
			y: num(o.y, -1e5, 1e5, 0),
			scale: num(o.scale, 0.01, 100, 1),
			angle: num(o.angle, -1e5, 1e5, 0),
			ease: eases.includes(o.ease as string) ? (o.ease as Ease) : 'linear'
		});
	}
	return out
		.sort((a, b) => a.frame - b.frame)
		.filter((k, i, all) => i === 0 || all[i - 1].frame !== k.frame)
		.slice(0, MAX_KEYS);
}

/** Every keyed layer's look at `frame` (still ones left out). */
export function motionsAt(
	motion: Record<number, Key[]> | undefined,
	frame: number
): [number, Motion][] {
	return Object.entries(motion ?? {}).flatMap(([l, keys]) => {
		const m = motionAt(keys, frame);
		return isStill(m) ? [] : [[+l, m] as [number, Motion]];
	});
}
