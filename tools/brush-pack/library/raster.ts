/**
 * Drawing pictures from maths, for brush tips, stamps and grains: a shape is a test
 * "is (u, v) inside?" over −1…1 (v pointing down), drawn anti-aliased; a field is a
 * value 0–1 at each pixel. Everything is seeded, so a build draws the same pictures
 * every time. Pictures are grey, 255 = paint.
 */

/** a point (u, v) in −1…1, v pointing down: inside the shape? */
export type Inside = (u: number, v: number) => boolean;

/** Draw `inside` as a `size` × `size` picture, `ss` × `ss` samples a pixel. */
export function drawShape(inside: Inside, size = 128, ss = 3): Uint8Array {
	const px = new Uint8Array(size * size);
	const n = ss * ss;
	for (let y = 0; y < size; y++)
		for (let x = 0; x < size; x++) {
			let c = 0;
			for (let j = 0; j < ss; j++)
				for (let i = 0; i < ss; i++) {
					const u = ((x + (i + 0.5) / ss) / size) * 2 - 1;
					const v = ((y + (j + 0.5) / ss) / size) * 2 - 1;
					if (inside(u, v)) c++;
				}
			px[y * size + x] = Math.round((c / n) * 255);
		}
	return px;
}

/** Draw a field `f(x, y)` → 0–1 over pixel coordinates as a `w` × `h` picture. */
export function drawField(f: (x: number, y: number) => number, w: number, h = w): Uint8Array {
	const px = new Uint8Array(w * h);
	for (let y = 0; y < h; y++)
		for (let x = 0; x < w; x++) px[y * w + x] = Math.round(clamp01(f(x, y)) * 255);
	return px;
}

export const clamp01 = (v: number) => (v < 0 ? 0 : v > 1 ? 1 : v);
export const smooth = (a: number, b: number, v: number) => {
	const t = clamp01((v - a) / (b - a));
	return t * t * (3 - 2 * t);
};

/** a seeded 0–1 random */
export function rng(seed: number) {
	let s = seed >>> 0;
	return () => {
		s = (s + 0x6d2b79f5) >>> 0;
		let t = s;
		t = Math.imul(t ^ (t >>> 15), t | 1);
		t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}

// ---- shape helpers ----

export const disc =
	(cx: number, cy: number, r: number): Inside =>
	(u, v) =>
		(u - cx) ** 2 + (v - cy) ** 2 < r * r;

export const ring =
	(cx: number, cy: number, r: number, w: number): Inside =>
	(u, v) => {
		const d = Math.hypot(u - cx, v - cy);
		return d < r && d > r - w;
	};

export const ellipse =
	(cx: number, cy: number, rx: number, ry: number, turn = 0): Inside =>
	(u, v) => {
		const [c, s] = [Math.cos(-turn), Math.sin(-turn)];
		const [x, y] = [(u - cx) * c - (v - cy) * s, (u - cx) * s + (v - cy) * c];
		return (x / rx) ** 2 + (y / ry) ** 2 < 1;
	};

export const rect =
	(cx: number, cy: number, hw: number, hh: number, turn = 0): Inside =>
	(u, v) => {
		const [c, s] = [Math.cos(-turn), Math.sin(-turn)];
		const [x, y] = [(u - cx) * c - (v - cy) * s, (u - cx) * s + (v - cy) * c];
		return Math.abs(x) < hw && Math.abs(y) < hh;
	};

export const any =
	(...fs: Inside[]): Inside =>
	(u, v) =>
		fs.some((f) => f(u, v));

export const all =
	(...fs: Inside[]): Inside =>
	(u, v) =>
		fs.every((f) => f(u, v));

export const minus =
	(a: Inside, ...cut: Inside[]): Inside =>
	(u, v) =>
		a(u, v) && !cut.some((f) => f(u, v));

/** `f` turned by `a` radians about the middle */
export const turn =
	(f: Inside, a: number): Inside =>
	(u, v) => {
		const [c, s] = [Math.cos(-a), Math.sin(-a)];
		return f(u * c - v * s, u * s + v * c);
	};

/** `f` scaled by `k` and moved to (dx, dy) */
export const place =
	(f: Inside, k: number, dx = 0, dy = 0): Inside =>
	(u, v) =>
		f((u - dx) / k, (v - dy) / k);

/** `f` mirrored left to right too */
export const mirror =
	(f: Inside): Inside =>
	(u, v) =>
		f(u, v) || f(-u, v);

/** distance from (u, v) to the segment a–b */
export function segDist(u: number, v: number, ax: number, ay: number, bx: number, by: number) {
	const [dx, dy] = [bx - ax, by - ay];
	const t = Math.max(0, Math.min(1, ((u - ax) * dx + (v - ay) * dy) / (dx * dx + dy * dy || 1)));
	return Math.hypot(u - ax - t * dx, v - ay - t * dy);
}

/** a thick line through `pts` ([x, y] …), `w` half-width */
export const polyline =
	(pts: number[][], w: number): Inside =>
	(u, v) => {
		for (let i = 1; i < pts.length; i++)
			if (segDist(u, v, pts[i - 1][0], pts[i - 1][1], pts[i][0], pts[i][1]) < w) return true;
		return false;
	};

/** a point inside the polygon `pts` ([x, y] corners)? (even-odd) */
export function inPoly(u: number, v: number, pts: number[][]) {
	let inside = false;
	for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
		const [xi, yi] = pts[i];
		const [xj, yj] = pts[j];
		if (yi > v !== yj > v && u < ((xj - xi) * (v - yi)) / (yj - yi) + xi) inside = !inside;
	}
	return inside;
}

export const polygon =
	(pts: number[][]): Inside =>
	(u, v) =>
		inPoly(u, v, pts);

/** a regular polygon (or star, with `inner` < 1) of `n` points, radius `r`, turned `a0` */
export function regular(n: number, r = 0.92, inner = 1, a0 = -Math.PI / 2): Inside {
	const k = inner < 1 ? 2 * n : n;
	const pts = Array.from({ length: k }, (_, i) => {
		const a = a0 + (i * 2 * Math.PI) / k;
		const rr = inner < 1 && i % 2 ? r * inner : r;
		return [Math.cos(a) * rr, Math.sin(a) * rr];
	});
	return polygon(pts);
}

/** a shape by its edge in polar form: inside where distance < `edge(angle)` */
export const polar =
	(edge: (a: number) => number): Inside =>
	(u, v) =>
		Math.hypot(u, v) < edge(Math.atan2(v, u));

/** points along a quadratic curve a → b with control c */
export function curve(a: number[], c: number[], b: number[], n = 16): number[][] {
	return Array.from({ length: n + 1 }, (_, i) => {
		const t = i / n;
		return [
			(1 - t) ** 2 * a[0] + 2 * (1 - t) * t * c[0] + t * t * b[0],
			(1 - t) ** 2 * a[1] + 2 * (1 - t) * t * c[1] + t * t * b[1]
		];
	});
}

/** a tapered stroke along `pts`: half-width `w0` at the start to `w1` at the end */
export function taper(pts: number[][], w0: number, w1: number): Inside {
	const n = pts.length - 1;
	return (u, v) => {
		for (let i = 1; i <= n; i++) {
			const [ax, ay] = pts[i - 1];
			const [bx, by] = pts[i];
			const [dx, dy] = [bx - ax, by - ay];
			const t = Math.max(0, Math.min(1, ((u - ax) * dx + (v - ay) * dy) / (dx * dx + dy * dy || 1)));
			const w = w0 + (w1 - w0) * ((i - 1 + t) / n);
			if (Math.hypot(u - ax - t * dx, v - ay - t * dy) < w) return true;
		}
		return false;
	};
}
