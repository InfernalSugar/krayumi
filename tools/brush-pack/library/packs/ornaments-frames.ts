/**
 * Ornaments & frames: flourishes, scrolls, filigree, corners, dividers, laurels and
 * banners to stamp, and rope, chain, bead, lace and border lines that follow your
 * stroke. Every picture is drawn here from maths (the scrolls are Euler spirals).
 */
import { brush, stamp, type PackDef, type TextureDef } from '../recipes.ts';
import {
	any,
	curve,
	disc,
	drawField,
	drawShape,
	ellipse,
	inPoly,
	minus,
	mirror,
	place,
	polygon,
	rect,
	regular,
	ring,
	segDist,
	taper,
	turn,
	type Inside
} from '../raster.ts';

const P = 'ornaments-frames';
type Pt = number[];

// ---- helpers ----

function bbox(pts: Pt[], w: number) {
	let [x0, y0, x1, y1] = [9, 9, -9, -9];
	for (const [x, y] of pts) [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y)];
	return [x0 - w, y0 - w, x1 + w, y1 + w];
}

/** a line `w` half-wide through `pts` (closed: back to the start) */
function line(pts: Pt[], w: number, closed = false): Inside {
	const q = closed ? [...pts, pts[0]] : pts;
	return swell(q, q.map(() => w));
}

/** a line through `pts` whose half-width at each point is `ws[i]` (segments kept in a grid, so long lines stay quick) */
function swell(pts: Pt[], ws: number[]): Inside {
	const G = 24;
	const lo = -1.4;
	const cell = 2.8 / G;
	const grid: number[][] = Array.from({ length: G * G }, () => []);
	const at = (x: number) => Math.max(0, Math.min(G - 1, Math.floor((x - lo) / cell)));
	for (let i = 1; i < pts.length; i++) {
		const w = Math.max(ws[i - 1], ws[i]);
		const [x0, x1] = [Math.min(pts[i - 1][0], pts[i][0]) - w, Math.max(pts[i - 1][0], pts[i][0]) + w];
		const [y0, y1] = [Math.min(pts[i - 1][1], pts[i][1]) - w, Math.max(pts[i - 1][1], pts[i][1]) + w];
		for (let gy = at(y0); gy <= at(y1); gy++) for (let gx = at(x0); gx <= at(x1); gx++) grid[gy * G + gx].push(i);
	}
	return (u, v) => {
		if (u < lo || v < lo || u >= -lo || v >= -lo) return false;
		for (const i of grid[at(v) * G + at(u)]) {
			const [ax, ay] = pts[i - 1];
			const [bx, by] = pts[i];
			const [dx, dy] = [bx - ax, by - ay];
			const t = Math.max(0, Math.min(1, ((u - ax) * dx + (v - ay) * dy) / (dx * dx + dy * dy || 1)));
			if (Math.hypot(u - ax - t * dx, v - ay - t * dy) < ws[i - 1] + (ws[i] - ws[i - 1]) * t) return true;
		}
		return false;
	};
}


/**
 * An Euler-spiral scroll: curvature grows along the line, so both ends roll up. `c`:
 * a C scroll (both curls the same way) instead of an S. Fitted into a box `fit` wide,
 * centred on (cx, cy), turned `rot`; thickest in the middle.
 */
function scroll(cx: number, cy: number, fit: number, rot = 0, opts: { L?: number; c?: boolean; w?: number; half?: boolean; flip?: boolean } = {}): Inside {
	const { L = 2.6, c = false, w = 0.06, half = false, flip = false } = opts;
	const n = 90;
	const pts: Pt[] = [];
	const ss: number[] = [];
	const ds = L / n;
	// integrate from the middle out both ways
	const side = (dir: number) => {
		let [x, y] = [0, 0];
		const out: Pt[] = [];
		for (let i = 1; i <= n; i++) {
			const s = dir * i * ds;
			const th = c ? s * Math.abs(s) : s * s;
			x += Math.cos(th) * ds * dir;
			y += Math.sin(th) * ds * dir;
			out.push([x, y, i / n]);
		}
		return out;
	};
	const right = side(1);
	const left = half ? [] : side(-1).reverse();
	for (const p of [...left, [0, 0, 0], ...right]) {
		pts.push([p[0], flip ? -p[1] : p[1]]);
		ss.push(p[2]);
	}
	const [x0, y0, x1, y1] = bbox(pts, 0);
	const k = fit / Math.max(x1 - x0, y1 - y0);
	const [mx, my] = [(x0 + x1) / 2, (y0 + y1) / 2];
	const [co, si] = [Math.cos(rot), Math.sin(rot)];
	const placed = pts.map(([x, y]) => {
		const [X, Y] = [(x - mx) * k, (y - my) * k];
		return [cx + X * co - Y * si, cy + X * si + Y * co];
	});
	const ws = ss.map((s) => w * (0.25 + 0.75 * (1 - s) ** 1.3));
	return swell(placed, ws);
}

/** a pointed leaf at (cx, cy), `len` long, turned `a` */
const leaf =
	(cx: number, cy: number, len: number, wide: number, a: number): Inside =>
	(u, v) => {
		const [c, s] = [Math.cos(-a), Math.sin(-a)];
		const [x, y] = [((u - cx) * c - (v - cy) * s) / len, ((u - cx) * s + (v - cy) * c) / len];
		return Math.abs(x) < 1 && Math.abs(y) < wide * (1 - x * x) ** 1.2;
	};

/** `f` (drawn pointing up, inside its own slice) repeated `n` times around the middle */
const around =
	(n: number, f: Inside, a0 = 0): Inside =>
	(u, v) => {
		const step = (2 * Math.PI) / n;
		// only the slices nearest this point's angle can hold it
		const k0 = n > 4 ? Math.round((Math.atan2(u, -v) - a0) / step) : 0;
		const ks = n > 4 ? [k0 - 1, k0, k0 + 1] : Array.from({ length: n }, (_, k) => k);
		for (const k of ks) {
			const a = a0 + k * step;
			const [c, s] = [Math.cos(a), Math.sin(a)];
			if (f(u * c + v * s, -u * s + v * c)) return true;
		}
		return false;
	};

/** a picture in tones: `f` gives 0–1 paint at each point */
const toned = (f: (u: number, v: number) => number, ss = 3) => () =>
	drawField((x, y) => {
		let s = 0;
		for (let j = 0; j < ss; j++)
			for (let i = 0; i < ss; i++) s += f(((x + (i + 0.5) / ss) / 128) * 2 - 1, ((y + (j + 0.5) / ss) / 128) * 2 - 1);
		return s / (ss * ss);
	}, 128);

const mod = (a: number, p: number) => ((a % p) + p) % p;
/** a repeating border cell (x in −0.5…0.5) laid twice across a line tip */
const repeat =
	(cell: Inside): Inside =>
	(u, v) =>
		cell(mod(u + 0.5, 1) - 0.5, v);

const tip = (slug: string, name: string, shape: Inside, ss = 3): TextureDef => ({
	id: `${P}-${slug}`,
	name: `Ornaments: ${name}`,
	kind: 'tip',
	size: 128,
	draw: () => drawShape(shape, 128, ss)
});

// ---- flourishes and scrolls ----

const sScroll = any(scroll(0, 0, 1.5, -0.35, { w: 0.075 }), leaf(0.05, -0.2, 0.18, 0.35, -1.2), leaf(-0.05, 0.2, 0.18, 0.35, -1.2 + Math.PI));
const swirl = any(
	scroll(0.16, -0.05, 0.88, 0.4, { half: true, w: 0.075, L: 3 }),
	leaf(-0.48, 0.5, 0.28, 0.32, 0.6),
	leaf(-0.15, 0.62, 0.2, 0.32, 1.6),
	disc(-0.72, 0.42, 0.05)
);
const cScroll = any(scroll(0, 0.02, 1.6, 0, { c: true, w: 0.075, L: 2.4 }), disc(0, 0.55, 0.06));
const medallion = any(
	around(4, scroll(0, -0.5, 0.86, 0, { c: true, w: 0.05, L: 2.3 }), Math.PI / 4),
	around(4, leaf(0, -0.68, 0.22, 0.3, Math.PI / 2)),
	ring(0, 0, 0.3, 0.05),
	disc(0, 0, 0.13)
);
const lozenge = any(
	minus(regular(4, 0.62), regular(4, 0.52)),
	regular(4, 0.22),
	around(4, any(scroll(0.13, -0.73, 0.34, 0, { c: true, w: 0.035, L: 2.2 }), scroll(-0.13, -0.73, 0.34, Math.PI, { c: true, w: 0.035, L: 2.2 })))
);
const swash = (() => {
	const pts = [
		...curve([-0.92, 0.3], [-0.3, -0.5], [0.3, -0.05], 18),
		...curve([0.3, -0.05], [0.75, 0.3], [0.55, 0.42], 8).slice(1),
		...curve([0.55, 0.42], [0.25, 0.5], [0.4, 0.15], 8).slice(1),
		...curve([0.4, 0.15], [0.6, -0.25], [0.9, -0.3], 10).slice(1)
	];
	const ws = pts.map((_, i) => 0.012 + 0.07 * Math.sin((Math.PI * i) / (pts.length - 1)) ** 1.5);
	return swell(pts, ws);
})();
const brace = any(
	scroll(-0.45, 0.05, 0.9, 0, { half: true, w: 0.06, L: 2.6, flip: true }),
	scroll(0.45, 0.05, 0.9, Math.PI, { half: true, w: 0.06, L: 2.6 }),
	polygon([[-0.12, -0.12], [0, -0.42], [0.12, -0.12], [0, -0.05]])
);
const knot = (() => {
	const pts: Pt[] = [];
	for (let i = 0; i <= 180; i++) {
		const t = (i / 180) * Math.PI * 2;
		pts.push([(Math.sin(t) + 2 * Math.sin(2 * t)) / 3.4, (Math.cos(t) - 2 * Math.cos(2 * t)) / 3.4 + 0.05]);
	}
	return minus(line(pts, 0.085), line(pts, 0.025));
})();
const fleuron = any(
	minus(
		(u, v) => {
			const [x, y] = [(u - 0.08) / 0.5, -(v + 0.12) / 0.5 + 0.1];
			const [a, b] = [x * Math.cos(0.5) - y * Math.sin(0.5), x * Math.sin(0.5) + y * Math.cos(0.5)];
			return (a * a + b * b - 1) ** 3 - a * a * b ** 3 < 0;
		},
		line([[0.0, -0.12], [0.3, 0.3]], 0.02)
	),
	scroll(-0.42, 0.55, 0.62, 2.2, { half: true, w: 0.04, L: 2.8 })
);

// ---- corners and frames ----

const cornerOrnament = any(
	line([[0.62, -0.66], [-0.66, -0.66], [-0.66, 0.62]], 0.035),
	line([[0.42, -0.52], [-0.52, -0.52], [-0.52, 0.42]], 0.018),
	scroll(0.68, -0.48, 0.3, 0, { half: true, c: false, w: 0.035, L: 3 }),
	scroll(-0.48, 0.68, 0.3, Math.PI / 2, { half: true, w: 0.035, L: 3, flip: true }),
	scroll(-0.12, -0.12, 0.62, Math.PI / 4, { c: true, w: 0.045, L: 2.3 }),
	place(regular(4, 1), 0.1, -0.66, -0.66)
);
const cornerFan = any(
	(u, v) => {
		const [x, y] = [u + 0.8, v + 0.8];
		const r = Math.hypot(x, y);
		if (x < 0 || y < 0) return false;
		const a = Math.atan2(y, x);
		const rays = r < 0.95 && r > 0.2 && Math.abs(mod(a, Math.PI / 14) - Math.PI / 28) > 0.035;
		return (rays && r < 0.95) || (r < 1.22 && r > 1.12) || r < 0.14;
	},
	line([[0.42, -0.8], [0.92, -0.8]], 0.03),
	line([[-0.8, 0.42], [-0.8, 0.92]], 0.03)
);
const frameCorner = any(
	line([[0.85, -0.6], [-0.6, -0.6], [-0.6, 0.85]], 0.05),
	line([[0.85, -0.4], [-0.4, -0.4], [-0.4, 0.85]], 0.02),
	minus(rect(-0.6, -0.6, 0.2, 0.2), rect(-0.6, -0.6, 0.12, 0.12)),
	place(regular(4, 1), 0.08, -0.6, -0.6),
	place(regular(4, 1), 0.07, 0.3, -0.24),
	place(regular(4, 1), 0.07, -0.24, 0.3)
);
const decoCorner = any(
	...[0, 1, 2].map((i) => {
		const o = -0.78 + i * 0.16;
		return line([[0.8 - i * 0.12, o], [o, o], [o, 0.8 - i * 0.12]], 0.035);
	}),
	(u, v) => u > -0.3 && v > -0.3 && Math.hypot(u + 0.3, v + 0.3) < 0.42 && Math.hypot(u + 0.3, v + 0.3) > 0.34,
	(u, v) => u > -0.3 && v > -0.3 && Math.hypot(u + 0.3, v + 0.3) < 0.24
);
const fourCorners = any(
	...[[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([sx, sy]) =>
		any(
			line([[sx * 0.66, sy * 0.25], [sx * 0.66, sy * 0.66], [sx * 0.25, sy * 0.66]], 0.04),
			disc(sx * 0.5, sy * 0.5, 0.05)
		)
	),
	place(regular(4, 1), 0.12, 0, 0)
);
const cartouche = any(
	minus(ellipse(0, 0, 0.56, 0.72), ellipse(0, 0, 0.48, 0.64)),
	minus(ellipse(0, 0, 0.4, 0.56), ellipse(0, 0, 0.37, 0.53)),
	scroll(-0.7, 0, 0.42, Math.PI / 2, { c: true, w: 0.04, L: 2.3 }),
	scroll(0.7, 0, 0.42, -Math.PI / 2, { c: true, w: 0.04, L: 2.3 }),
	place(regular(4, 1), 0.1, 0, -0.84),
	place(regular(4, 1), 0.1, 0, 0.84)
);
const ovalFrame = any(
	minus(ellipse(0, 0, 0.8, 0.6), ellipse(0, 0, 0.74, 0.54)),
	minus(ellipse(0, 0, 0.66, 0.46), ellipse(0, 0, 0.64, 0.44)),
	...[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11].map((i) => {
		const a = (i / 12) * Math.PI * 2;
		return disc(Math.cos(a) * 0.87, Math.sin(a) * 0.67, 0.035);
	})
);

// ---- dividers ----

const dividerDiamond = any(
	taper([[-0.1, 0], [-0.95, 0]], 0.035, 0.004),
	taper([[0.1, 0], [0.95, 0]], 0.035, 0.004),
	minus(regular(4, 0.2), regular(4, 0.11)),
	disc(0, 0, 0.05),
	disc(-0.3, 0, 0.045),
	disc(0.3, 0, 0.045)
);
const dividerFlourish = any(
	scroll(-0.36, 0, 0.66, 0, { w: 0.045, L: 2.4 }),
	scroll(0.36, 0, 0.66, 0, { w: 0.045, L: 2.4, flip: true }),
	place(regular(4, 1), 0.08, 0, 0),
	taper([[-0.68, 0.0], [-0.95, 0]], 0.012, 0.004),
	taper([[0.68, 0.0], [0.95, 0]], 0.012, 0.004)
);
const dividerDots = any(
	ring(0, 0, 0.14, 0.04),
	disc(0, 0, 0.04),
	...[1, 2, 3, 4, 5, 6].flatMap((i) => [disc(-0.1 - i * 0.13, 0, 0.055 - i * 0.006), disc(0.1 + i * 0.13, 0, 0.055 - i * 0.006)]),
	line([[-0.92, -0.12], [-0.2, -0.12]], 0.008),
	line([[0.2, -0.12], [0.92, -0.12]], 0.008),
	line([[-0.92, 0.12], [-0.2, 0.12]], 0.008),
	line([[0.2, 0.12], [0.92, 0.12]], 0.008)
);

// ---- laurels, banners and symbols ----

function sprig(pts: Pt[], size: number, side0 = 1): Inside {
	const parts: Inside[] = [swell(pts, pts.map((_, i) => 0.03 * (1 - (i / pts.length) * 0.6)))];
	for (let i = 2; i < pts.length - 1; i += 2) {
		const [x, y] = pts[i];
		const [nx, ny] = pts[i + 1];
		const a = Math.atan2(ny - y, nx - x);
		const k = size * (1 - (i / pts.length) * 0.45);
		for (const s of [-1, 1]) {
			const b = a + s * side0 * 0.6;
			parts.push(leaf(x + Math.cos(b) * k * 0.9, y + Math.sin(b) * k * 0.9, k, 0.38, b));
		}
	}
	const [ex, ey] = pts[pts.length - 1];
	const [px, py] = pts[pts.length - 2];
	const a = Math.atan2(ey - py, ex - px);
	parts.push(leaf(ex + Math.cos(a) * size * 0.6, ey + Math.sin(a) * size * 0.6, size * 0.6, 0.38, a));
	return any(...parts);
}
const laurelSprig = sprig(curve([-0.55, 0.78], [-0.25, -0.1], [0.42, -0.6], 14), 0.18);
const arc = (a0: number, a1: number, r: number, n = 14) =>
	Array.from({ length: n + 1 }, (_, i) => {
		const a = a0 + ((a1 - a0) * i) / n;
		return [Math.cos(a) * r, Math.sin(a) * r + 0.02];
	});
const laurelWreath = any(
	sprig(arc(Math.PI / 2 + 0.25, Math.PI + 1.75, 0.66), 0.13),
	sprig(arc(Math.PI / 2 - 0.25, -1.4, 0.66), 0.13),
	disc(0, 0.68, 0.06)
);
const bannerWave = (() => {
	const mid = (u: number) => -0.1 + 0.2 * (u / 0.62) ** 2;
	const low = mid(0.62) + 0.17;
	const band = (u: number, v: number) => Math.abs(u) < 0.62 && Math.abs(v - mid(u)) < 0.17;
	const trim = (u: number, v: number) => Math.abs(u) < 0.56 && Math.abs(Math.abs(v - mid(u)) - 0.115) < 0.016;
	const tail = (u: number, v: number) => {
		const x = Math.abs(u);
		if (x < 0.66 || x > 0.95) return false;
		const notch = x > 0.8 && Math.abs(v - low) < (x - 0.8) * 1.2;
		return Math.abs(v - low) < 0.15 && !notch;
	};
	const fold = (u: number, v: number) => inPoly(Math.abs(u), v, [[0.5, low - 0.02], [0.66, low - 0.15], [0.66, low + 0.15]]);
	return (u: number, v: number) => (band(u, v) && !trim(u, v)) || tail(u, v) || (fold(u, v) && !band(u, v));
})();
const bannerScroll = any(
	minus(rect(0, 0, 0.62, 0.2), rect(0, 0, 0.56, 0.14)),
	rect(0, 0, 0.5, 0.012),
	...[-1, 1].map((s) => any(minus(ellipse(s * 0.7, 0.0, 0.14, 0.24), ellipse(s * 0.7, 0.04, 0.07, 0.13)), rect(s * 0.66, 0, 0.06, 0.2))),
	...[-1, 1].map((s) => scroll(s * 0.7, 0.42, 0.26, s > 0 ? 0 : Math.PI, { half: true, w: 0.03, L: 3 }))
);
const fleur = any(
	(u, v) => {
		if (v < -0.92 || v > 0.12) return false;
		const t = (v + 0.92) / 1.04;
		return Math.abs(u) < 0.2 * Math.sin(Math.PI * Math.min(1, t * 0.85 + 0.0)) ** 0.9 * (t < 0.2 ? t / 0.2 : 1) + 0.0;
	},
	mirror(swell(
		[...curve([0.08, 0.1], [0.75, 0.05], [0.66, -0.45], 10), ...curve([0.66, -0.45], [0.58, -0.62], [0.42, -0.42], 6).slice(1)],
		[...Array.from({ length: 11 }, (_, i) => 0.13 * Math.sin((Math.PI * (i + 2)) / 14)), ...Array.from({ length: 6 }, (_, i) => 0.05 - i * 0.007)]
	)),
	rect(0, 0.2, 0.36, 0.06),
	(u, v) => v > 0.26 && v < 0.85 && Math.abs(u) < 0.09 * (1 - (v - 0.26) / 0.7),
	mirror(taper(curve([0.05, 0.3], [0.3, 0.38], [0.36, 0.72], 8), 0.07, 0.015))
);
const rosette = minus(
	polar((a) => 0.84 + 0.07 * Math.cos(16 * a)),
	ring(0, 0, 0.74, 0.035),
	around(8, ellipse(0, -0.5, 0.06, 0.13)),
	ring(0, 0, 0.3, 0.035),
	disc(0, 0, 0.12)
);
function polar(edge: (a: number) => number): Inside {
	return (u, v) => Math.hypot(u, v) < edge(Math.atan2(v, u));
}
const scallopFrame = any(
	minus(polar((a) => 0.86 + 0.07 * Math.abs(Math.cos(9 * a))), disc(0, 0, 0.74)),
	ring(0, 0, 0.66, 0.025)
);
const compassRose = toned((u, v) => {
	const a = Math.atan2(v, u);
	const r = Math.hypot(u, v);
	if (ring(0, 0, 0.64, 0.035)(u, v)) return 1;
	for (const [k, len, wd] of [[0, 0.95, 0.17], [1, 0.56, 0.12]] as const) {
		for (let i = 0; i < 4; i++) {
			const c = (i * Math.PI) / 2 + (k * Math.PI) / 4 - Math.PI / 2;
			let d = a - c;
			d = mod(d + Math.PI, 2 * Math.PI) - Math.PI;
			const along = r * Math.cos(d);
			const across = r * Math.sin(d);
			if (along > 0 && along < len && Math.abs(across) < wd * (1 - along / len)) return across > 0 ? 1 : 0.35;
		}
	}
	return disc(0, 0, 0.07)(u, v) ? 1 : 0;
});
const paisley = (() => {
	const body = disc(0, 0.22, 0.5);
	const tail = swell(
		[...curve([-0.48, 0.1], [-0.4, -0.6], [0.3, -0.75], 12), ...curve([0.3, -0.75], [0.62, -0.78], [0.55, -0.5], 6).slice(1)],
		[...Array.from({ length: 13 }, (_, i) => 0.3 * (1 - i / 12) ** 1.4 + 0.02), ...Array.from({ length: 6 }, () => 0.02)]
	);
	const shape = any(body, tail, (u, v) => u < 0.5 && u > -0.5 && v > -0.1 && v < 0.25 && u < 0.45 - (0.25 - v) * 0.5 && inPoly(u, v, [[-0.5, 0.2], [-0.47, -0.1], [0.3, -0.5], [0.5, 0.2]]));
	return minus(shape, ring(0, 0.24, 0.38, 0.03), ring(0, 0.24, 0.24, 0.03), disc(0, 0.24, 0.1), ...[0, 1, 2, 3, 4, 5, 6, 7].map((i) => disc(Math.cos(i * 0.785) * 0.31, 0.24 + Math.sin(i * 0.785) * 0.31, 0.025)));
})();

// ---- border tips (each repeats twice across the tip, for spacing 1) ----

const rope = repeat((x, v) => {
	if (Math.abs(v) > 0.36) return false;
	const s = mod(x + 0.75 * v, 0.5) - 0.25;
	return Math.abs(s) < 0.19 * Math.sqrt(1 - (v / 0.36) ** 2) + 0.03 && Math.abs(s) < 0.2;
});
const chain = repeat(any(minus(ellipse(-0.25, 0, 0.36, 0.25), ellipse(-0.25, 0, 0.24, 0.13)), line([[0.08, 0], [0.42, 0]], 0.08)));
const beads = repeat(any(rect(0, 0, 0.5, 0.025), minus(disc(0, 0, 0.3), ellipse(-0.1, -0.12, 0.08, 0.04, -0.6))));
const pearls = repeat(any(rect(0, 0, 0.5, 0.02), minus(disc(-0.22, 0, 0.24), disc(-0.3, -0.08, 0.05)), minus(disc(0.25, 0, 0.12), disc(0.21, -0.04, 0.025))));
const laceScallop = repeat(
	any(
		rect(0, -0.36, 0.5, 0.045),
		minus((x, v) => v > -0.34 && disc(0, -0.34, 0.5)(x, v), ring(0, -0.34, 0.4, 0.04), disc(0, -0.04, 0.09), disc(-0.22, -0.18, 0.05), disc(0.22, -0.18, 0.05))
	)
);
const picot = repeat(any(rect(0, 0.12, 0.5, 0.045), ring(0, -0.12, 0.17, 0.045), disc(0, 0.38, 0.06), line([[-0.5, 0.25], [0.5, 0.25]], 0.012)));
const greekKey = repeat(line([[-0.5, 0.42], [0.5, 0.42], [0.3, 0.42], [0.3, -0.42], [-0.3, -0.42], [-0.3, 0.14], [0.08, 0.14], [0.08, -0.16]], 0.065));
const braid = repeat((x, v) => {
	const a = 0.3 * Math.sin(2 * Math.PI * x);
	const inA = Math.abs(v - a) < 0.11;
	const inB = Math.abs(v + a) < 0.11;
	const nearA = Math.abs(v - a) < 0.17;
	const nearB = Math.abs(v + a) < 0.17;
	if (Math.abs(x) < 0.25) return inA || (inB && !nearA);
	return inB || (inA && !nearB);
});
const vine = repeat(
	any(
		(x, v) => Math.abs(v - 0.22 * Math.sin(2 * Math.PI * x)) < 0.04,
		leaf(-0.25, -0.46, 0.2, 0.42, -Math.PI / 2 - 0.5),
		leaf(0.25, 0.46, 0.2, 0.42, Math.PI / 2 - 0.5)
	)
);
const dentil = repeat(any(rect(0, 0.32, 0.5, 0.05), rect(0, -0.02, 0.28, 0.24), rect(0, -0.44, 0.5, 0.025)));
const beadedBorder = repeat(any(rect(0, -0.36, 0.5, 0.04), rect(0, 0.36, 0.5, 0.04), disc(0, 0, 0.16)));
const eggDart = repeat(
	any(
		rect(0, -0.48, 0.5, 0.04),
		minus(ellipse(0, 0.02, 0.27, 0.38), ellipse(0, 0.02, 0.21, 0.32)),
		ellipse(0, 0.05, 0.14, 0.24),
		(x, v) => Math.abs(x) > 0.38 && v > -0.42 && v < 0.3 && Math.abs(Math.abs(x) - 0.5) < 0.025,
		(x, v) => Math.abs(x) > 0.4 && inPoly(Math.abs(x), v, [[0.4, 0.2], [0.5, 0.42], [0.6, 0.2]])
	)
);

const STAMPS: [string, string, Inside | (() => Uint8Array)][] = [
	['s-scroll', 'S-scroll flourish stamp', sScroll],
	['swirl', 'Leafy swirl stamp', swirl],
	['c-scroll', 'C-scroll stamp', cScroll],
	['medallion', 'Filigree medallion stamp', medallion],
	['lozenge', 'Filigree lozenge stamp', lozenge],
	['swash', 'Looped swash stamp', swash],
	['brace', 'Brace ornament stamp', brace],
	['knot', 'Trefoil knot stamp', knot],
	['fleuron', 'Ivy leaf fleuron stamp', fleuron],
	['corner-ornament', 'Scrolled corner stamp', cornerOrnament],
	['corner-fan', 'Fan corner stamp', cornerFan],
	['frame-corner', 'Frame corner stamp', frameCorner],
	['deco-corner', 'Art deco corner stamp', decoCorner],
	['four-corners', 'Four corners frame stamp', fourCorners],
	['cartouche', 'Cartouche frame stamp', cartouche],
	['oval-frame', 'Oval frame stamp', ovalFrame],
	['divider-diamond', 'Diamond divider stamp', dividerDiamond],
	['divider-flourish', 'Flourish divider stamp', dividerFlourish],
	['divider-dots', 'Dotted divider stamp', dividerDots],
	['laurel-sprig', 'Laurel sprig stamp', laurelSprig],
	['laurel-wreath', 'Laurel wreath stamp', laurelWreath],
	['banner-wave', 'Ribbon banner stamp', bannerWave],
	['banner-scroll', 'Scroll banner stamp', bannerScroll],
	['fleur', 'Lily ornament stamp', fleur],
	['rosette', 'Rosette stamp', rosette],
	['scallop-frame', 'Scalloped frame stamp', scallopFrame],
	['compass-rose', 'Compass rose stamp', compassRose],
	['paisley', 'Paisley stamp', paisley]
];

const LINES: [string, string, string, Inside, number][] = [
	['rope', 'Twisted rope line', 'A twisted rope that follows your stroke, for frames and nautical borders.', rope, 10],
	['chain', 'Chain link line', 'Interlocking chain links along your line.', chain, 10],
	['beads', 'Bead string line', 'Round beads threaded on a string.', beads, 9],
	['pearls', 'Pearl strand line', 'Big and small pearls taking turns on a strand.', pearls, 10],
	['lace-scallop', 'Eyelet lace edge', 'A lace edge of scallops with little eyelets, for hems and doilies.', laceScallop, 14],
	['picot', 'Picot lace edge', 'A fine lace edge with tiny loops along it.', picot, 10],
	['greek-key', 'Greek key border', 'The classic meander border, in one even line.', greekKey, 12],
	['braid', 'Braided border', 'Two strands weaving over and under each other.', braid, 11],
	['vine', 'Leafy vine border', 'A winding vine with leaves on either side.', vine, 14],
	['dentil', 'Dentil border', 'A row of square blocks between two rules, as on a cornice.', dentil, 10],
	['beaded-border', 'Beaded rule border', 'Two rules with a row of beads between them.', beadedBorder, 10],
	['egg-dart', 'Egg-and-dart border', 'Eggs and darts in a row: the classical moulding.', eggDart, 13]
];

const textures: TextureDef[] = [
	...STAMPS.map(([slug, name, s]) =>
		s.length === 0
			? { id: `${P}-${slug}`, name: `Ornaments: ${name.replace(/ stamp$/, '')}`, kind: 'tip' as const, size: 128, draw: s as () => Uint8Array }
			: tip(slug, name.replace(/ stamp$/, ''), s as Inside, 2)
	),
	...LINES.map(([slug, name, , s]) => tip(`line-${slug}`, name, s, 2))
];

/** a stamp brush ("a"/"an" right in its description) */
const stampBrush = (slug: string, name: string) => {
	const b = stamp(P, slug, name, `${P}-${slug}`);
	b.description = b.description.replace(/^Tap to put down a ([aeiou])/i, 'Tap to put down an $1');
	return b;
};

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Ornaments & frames',
		description: 'Flourishes, filigree, corners, dividers, laurels and banners, with rope, chain, bead, lace and classical border lines.',
		textures,
		brushes: [
			...STAMPS.map(([slug, name]) => stampBrush(slug, name)),
			...LINES.map(([slug, name, description, , size]) =>
				brush({ pack: P, slug, name, description, size, spacing: 1, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 2, texture: { tip: `${P}-line-${slug}` } })
			)
		]
	}
];
