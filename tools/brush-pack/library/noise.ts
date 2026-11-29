/**
 * Seeded, tileable noise for grains: every function repeats every `period` pixels, so a
 * grain drawn with it (at that size) has no seams.
 */

function hash(x: number, y: number, seed: number) {
	let h = (Math.imul(x, 0x8da6b343) ^ Math.imul(y, 0xd8163841) ^ Math.imul(seed, 0xcb1ab31f)) >>> 0;
	h ^= h >>> 15;
	h = Math.imul(h, 0x2c1b3c6d) >>> 0;
	h ^= h >>> 12;
	h = Math.imul(h, 0x297a2d39) >>> 0;
	h ^= h >>> 15;
	return (h & 0xffffff) / 0xffffff;
}

const wrap = (v: number, p: number) => ((v % p) + p) % p;
const fade = (t: number) => t * t * (3 - 2 * t);

/** Smooth value noise 0–1 with `cells` cells across a `period`-px tile. */
export function value(x: number, y: number, period: number, cells: number, seed = 0) {
	const fx = (x / period) * cells;
	const fy = (y / period) * cells;
	const [x0, y0] = [Math.floor(fx), Math.floor(fy)];
	const [tx, ty] = [fade(fx - x0), fade(fy - y0)];
	const g = (i: number, j: number) => hash(wrap(i, cells), wrap(j, cells), seed);
	const top = g(x0, y0) * (1 - tx) + g(x0 + 1, y0) * tx;
	const bot = g(x0, y0 + 1) * (1 - tx) + g(x0 + 1, y0 + 1) * tx;
	return top * (1 - ty) + bot * ty;
}

/** Fractal value noise 0–1: `octaves` layers, each twice as fine and `gain` as strong. */
export function fbm(x: number, y: number, period: number, cells: number, octaves = 4, gain = 0.5, seed = 0) {
	let sum = 0;
	let amp = 1;
	let norm = 0;
	for (let o = 0; o < octaves; o++) {
		sum += amp * value(x, y, period, cells << o, seed + o * 101);
		norm += amp;
		amp *= gain;
	}
	return sum / norm;
}

/** Cellular (Worley) noise: distance to the nearest of `cells`² jittered points, ~0–1. */
export function worley(x: number, y: number, period: number, cells: number, seed = 0, second = false) {
	const fx = (x / period) * cells;
	const fy = (y / period) * cells;
	const [cx, cy] = [Math.floor(fx), Math.floor(fy)];
	let d1 = 9;
	let d2 = 9;
	for (let j = -1; j <= 1; j++)
		for (let i = -1; i <= 1; i++) {
			const [gx, gy] = [cx + i, cy + j];
			const [wx, wy] = [wrap(gx, cells), wrap(gy, cells)];
			const px = gx + hash(wx, wy, seed);
			const py = gy + hash(wx, wy, seed + 7);
			const d = Math.hypot(fx - px, fy - py);
			if (d < d1) [d2, d1] = [d1, d];
			else if (d < d2) d2 = d;
		}
	return Math.min(1, second ? d2 - d1 : d1);
}

/** White noise 0–1 per pixel. */
export const white = (x: number, y: number, seed = 0) => hash(Math.floor(x), Math.floor(y), seed);

/** `v` stretched so `lo` → 0 and `hi` → 1 (clamped) */
export const levels = (v: number, lo: number, hi: number) => Math.min(1, Math.max(0, (v - lo) / (hi - lo)));
