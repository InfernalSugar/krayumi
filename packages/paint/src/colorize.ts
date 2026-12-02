/**
 * Colorize mask (Krita's): flat colours for a line drawing from a few rough strokes of
 * colour ("hints"). The engine floods each region of the lines from the nearest hint,
 * gaps up to a set width closed (crates/brush/src/colorize.rs). Pictures are straight
 * RGBA8, canvas size.
 */
import { carryHints as engineCarry, colorize as engineColorize } from 'krayumi-brush-wasm';

/** A hint in this colour keeps a part clear (the background): Krita's transparent key. */
export const BACKGROUND_HINT = '#ff00ff';
/** The gap width a new mask starts with (px). */
export const COLORIZE_GAP = 6;
/** The hints layer's opacity while it's painted on. */
export const HINT_OPACITY = 0.6;
/** How long after the hints or lines change the flats are made again (ms). */
export const COLORIZE_SETTLE = 120;

/** Flats for `lines` from `hints`, gaps up to `gap` px closed. */
export const colorizeFlats = (
	lines: Uint8Array,
	hints: Uint8Array,
	w: number,
	h: number,
	gap: number
): Uint8Array => engineColorize(lines, hints, w, h, gap);

/** Hints for the next drawing `linesB`, matched region by region from this one's flats. */
export const carryHints = (
	linesA: Uint8Array,
	flatsA: Uint8Array,
	linesB: Uint8Array,
	w: number,
	h: number,
	gap: number
): Uint8Array => engineCarry(linesA, flatsA, linesB, w, h, gap);

/** `base` with `carried` painted over it where `carried` has any paint (a new array). */
export function mixHints(base: Uint8Array, carried: Uint8Array): Uint8Array {
	const out = base.slice();
	for (let i = 0; i + 3 < carried.length; i += 4)
		if (carried[i + 3] > 0) out.set(carried.subarray(i, i + 4), i);
	return out;
}
