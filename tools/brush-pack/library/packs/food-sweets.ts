/**
 * Food & sweets: fruit slices, cookies, cakes and candy to stamp; sprinkles, sugar,
 * chocolate chips, coffee beans, seeds and crumbs to scatter; frosting and drizzle
 * lines. Every picture is drawn here from maths.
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
	polygon,
	rect,
	ring,
	rng,
	segDist,
	type Inside
} from '../raster.ts';

const P = 'food-sweets';
type Pt = number[];

// ---- helpers ----

function bbox(pts: Pt[], w: number) {
	let [x0, y0, x1, y1] = [9, 9, -9, -9];
	for (const [x, y] of pts) [x0, y0, x1, y1] = [Math.min(x0, x), Math.min(y0, y), Math.max(x1, x), Math.max(y1, y)];
	return [x0 - w, y0 - w, x1 + w, y1 + w];
}

/** inside the polygon `pts` (with a quick box test) */
function fill(pts: Pt[]): Inside {
	const [x0, y0, x1, y1] = bbox(pts, 0);
	return (u, v) => u >= x0 && u <= x1 && v >= y0 && v <= y1 && inPoly(u, v, pts);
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

const tip = (slug: string, name: string, shape: Inside, ss = 3): TextureDef => ({
	id: `${P}-${slug}`,
	name: `Food: ${name}`,
	kind: 'tip',
	size: 128,
	draw: () => drawShape(shape, 128, ss)
});

const mod = (a: number, p: number) => ((a % p) + p) % p;

/** a smooth closed curve through `pts` (Catmull-Rom), `n` points a span */
function smoothPath(pts: Pt[], n = 8, closed = false): Pt[] {
	const out: Pt[] = [];
	const m = pts.length;
	const at = (i: number) => (closed ? pts[mod(i, m)] : pts[Math.max(0, Math.min(m - 1, i))]);
	const spans = closed ? m : m - 1;
	for (let i = 0; i < spans; i++) {
		const [p0, p1, p2, p3] = [at(i - 1), at(i), at(i + 1), at(i + 2)];
		for (let k = 0; k < n; k++) {
			const t = k / n;
			const t2 = t * t;
			const t3 = t2 * t;
			out.push([0, 1].map((d) => 0.5 * (2 * p1[d] + (-p0[d] + p2[d]) * t + (2 * p0[d] - 5 * p1[d] + 4 * p2[d] - p3[d]) * t2 + (-p0[d] + 3 * p1[d] - 3 * p2[d] + p3[d]) * t3)));
		}
	}
	if (!closed) out.push(pts[m - 1]);
	return out;
}

/** a pointed leaf at (cx, cy), `len` long, turned `a` */
const leaf =
	(cx: number, cy: number, len: number, wide: number, a: number): Inside =>
	(u, v) => {
		const [c, s] = [Math.cos(-a), Math.sin(-a)];
		const [x, y] = [((u - cx) * c - (v - cy) * s) / len, ((u - cx) * s + (v - cy) * c) / len];
		return Math.abs(x) < 1 && Math.abs(y) < wide * (1 - x * x) ** 1.2;
	};

// ---- fruit ----

const citrus = toned((u, v) => {
	const r = Math.hypot(u, v);
	if (r > 0.92) return 0;
	if (r > 0.8) return 1;
	if (r > 0.74 || r < 0.09) return 0;
	const a = Math.atan2(v, u);
	const step = (2 * Math.PI) / 10;
	const d = Math.abs(mod(a, step) - step / 2) * r;
	if (d > step / 2 * r - 0.035) return 0;
	if (r > 0.68 - 0.0) return 0.75;
	// juice cells: little streaks
	return mod(r * 22 + Math.sin(a * 30), 1) < 0.25 ? 0.75 : 0.5;
});
const kiwi = toned((u, v) => {
	const e = (u / 0.9) ** 2 + (v / 0.78) ** 2;
	if (e > 1) return 0;
	if (e > 0.85) return 1;
	const a = Math.atan2(v / 0.78, u / 0.9);
	const r = Math.sqrt(e);
	if (r < 0.28) return mod(a * 6, 1) < 0.08 ? 0.15 : 0;
	if (r > 0.38 && r < 0.5 && Math.abs(mod(a, Math.PI / 12) - Math.PI / 24) < 0.06) return 1;
	return mod(a * 40 / (2 * Math.PI), 1) < 0.15 && r > 0.3 ? 0.62 : 0.45;
});
const strawberry = (() => {
	const w = (v: number) => {
		const t = (v + 0.48) / 1.4;
		if (t < 0 || t > 1) return 0;
		return 0.66 * (1 - t) ** 0.6 * (t < 0.12 ? Math.sqrt(t / 0.12) : 1);
	};
	const seeds: Inside[] = [];
	for (let j = 0; j < 6; j++)
		for (let i = -3; i <= 3; i++) {
			const v = -0.32 + j * 0.2;
			const u = (i + (j % 2 ? 0.5 : 0)) * 0.19;
			if (Math.abs(u) < w(v) - 0.12) seeds.push(ellipse(u, v, 0.028, 0.05, u * 0.8));
		}
	const calyx = any(
		...[-1.0, -0.5, 0, 0.5, 1.0].map((k) => leaf(Math.sin(k) * 0.3, -0.5 - Math.cos(k) * 0.08, 0.24, 0.3, k * 0.9 + (k === 0 ? -Math.PI / 2 : k < 0 ? Math.PI + 0.1 : -0.1))),
		rect(0, -0.75, 0.035, 0.17)
	);
	return any(minus((u, v) => Math.abs(u) < w(v), ...seeds), calyx);
})();
const cherries = any(
	minus(disc(-0.36, 0.48, 0.32), ellipse(-0.47, 0.37, 0.08, 0.05, -0.7)),
	minus(disc(0.36, 0.42, 0.32), ellipse(0.25, 0.31, 0.08, 0.05, -0.7)),
	line(curve([-0.34, 0.18], [-0.2, -0.4], [0.12, -0.72], 12), 0.025),
	line(curve([0.34, 0.12], [0.2, -0.3], [0.12, -0.72], 12), 0.025),
	minus(leaf(0.42, -0.72, 0.32, 0.36, -0.3), line([[0.14, -0.66], [0.72, -0.8]], 0.012))
);
const apple = any(
	minus(
		any(disc(-0.24, 0.16, 0.56), disc(0.24, 0.16, 0.56), ellipse(0, 0.42, 0.42, 0.42)),
		disc(0, -0.5, 0.13),
		ellipse(-0.42, -0.06, 0.09, 0.16, 0.5)
	),
	line([[0, -0.3], [0.06, -0.72]], 0.035),
	minus(leaf(0.3, -0.62, 0.26, 0.36, -0.4), line([[0.08, -0.52], [0.52, -0.72]], 0.012))
);
const pear = any(
	minus(
		(u, v) => {
			for (let y = -0.45; y <= 0.42; y += 0.03) {
				const r = 0.2 + 0.32 * ((y + 0.45) / 0.87) ** 1.8;
				if ((u - 0.04 * y) ** 2 + (v - y) ** 2 < r * r) return true;
			}
			return false;
		},
		ellipse(-0.3, 0.3, 0.07, 0.15, 0.3)
	),
	line([[0.02, -0.6], [0.1, -0.86]], 0.035),
	minus(leaf(-0.24, -0.72, 0.22, 0.34, 0.25), line([[-0.44, -0.78], [-0.04, -0.68]], 0.012))
);
const watermelon = toned((u, v) => {
	const y = v + 0.32;
	if (y < 0) return 0;
	const r = Math.hypot(u, y);
	if (r > 0.92) return 0;
	if (r > 0.8) return 1;
	if (r > 0.74) return 0;
	if (y < 0.03) return 0.5;
	for (const [x, yy] of [[-0.42, 0.18], [-0.15, 0.3], [0.15, 0.3], [0.42, 0.18], [-0.28, 0.48], [0.0, 0.55], [0.28, 0.48], [0, 0.14]])
		if (ellipse(x, yy, 0.03, 0.06, x * 1.5)(u, y)) return 1;
	return 0.5;
});

// ---- baked and sweets ----

const cookie = toned((u, v) => {
	const a = Math.atan2(v, u);
	const r = Math.hypot(u, v);
	if (r > 0.86 + 0.03 * Math.sin(a * 7) + 0.02 * Math.sin(a * 13 + 1)) return 0;
	const chips = [[-0.35, -0.3], [0.2, -0.45], [0.42, 0.1], [-0.05, 0.05], [-0.45, 0.3], [0.1, 0.5], [0.5, -0.25]];
	for (const [x, y] of chips) if (inPoly(u - x, v - y, [[-0.1, 0.06], [0.0, -0.1], [0.11, 0.04], [0.02, 0.1]])) return 1;
	if (r > 0.78) return 0.75;
	return 0.42;
});
const donut = toned((u, v) => {
	const r = Math.hypot(u, v);
	if (r > 0.88 || r < 0.28) return 0;
	const a = Math.atan2(v, u);
	const icingOut = 0.76 + 0.05 * Math.sin(a * 9);
	const icingIn = 0.38 + 0.03 * Math.sin(a * 7);
	const r2 = rng(5);
	if (r < icingOut && r > icingIn) {
		for (let i = 0; i < 18; i++) {
			const b = r2() * Math.PI * 2;
			const rr = 0.47 + r2() * 0.22;
			const t = r2() * Math.PI;
			const [x, y] = [Math.cos(b) * rr, Math.sin(b) * rr];
			if (segDist(u, v, x - Math.cos(t) * 0.05, y - Math.sin(t) * 0.05, x + Math.cos(t) * 0.05, y + Math.sin(t) * 0.05) < 0.022) return 0;
		}
		return 1;
	}
	return 0.4;
});
const cupcake = any(
	minus(polygon([[-0.5, 0.15], [0.5, 0.15], [0.38, 0.85], [-0.38, 0.85]]), ...[-0.3, -0.1, 0.1, 0.3].map((x) => line([[x, 0.2], [x * 0.8, 0.82]], 0.02))),
	minus(
		any(ellipse(0, 0.08, 0.62, 0.17), ellipse(0, -0.15, 0.5, 0.15), ellipse(0, -0.36, 0.34, 0.13), ellipse(0.02, -0.52, 0.17, 0.1)),
		line(curve([-0.55, 0.1], [0, 0.0], [0.5, -0.04]), 0.016),
		line(curve([-0.42, -0.14], [0, -0.24], [0.42, -0.22]), 0.016)
	),
	minus(disc(0.04, -0.72, 0.12), disc(0.0, -0.76, 0.03)),
	line(curve([0.06, -0.82], [0.12, -0.95], [0.22, -0.92]), 0.016)
);
const lollipop = any(
	minus(disc(0, -0.28, 0.6), (() => {
		const pts: Pt[] = [];
		for (let t = 0; t < Math.PI * 6; t += 0.12) {
			const r = 0.02 + 0.03 * t;
			pts.push([Math.cos(t) * r, -0.28 + Math.sin(t) * r]);
		}
		return line(pts, 0.03);
	})()),
	rect(0, 0.6, 0.04, 0.3)
);
const wrapped = any(
	minus(ellipse(0, 0, 0.36, 0.28), line(curve([-0.2, -0.22], [0.05, 0], [-0.1, 0.24]), 0.02), line(curve([0.1, -0.24], [0.28, 0], [0.12, 0.24]), 0.02)),
	minus(polygon([[-0.32, -0.05], [-0.9, -0.35], [-0.82, 0], [-0.9, 0.35], [-0.32, 0.05]]), line([[-0.38, 0], [-0.84, -0.18]], 0.014), line([[-0.38, 0], [-0.84, 0.18]], 0.014)),
	minus(polygon([[0.32, -0.05], [0.9, -0.35], [0.82, 0], [0.9, 0.35], [0.32, 0.05]]), line([[0.38, 0], [0.84, -0.18]], 0.014), line([[0.38, 0], [0.84, 0.18]], 0.014))
);
const iceCream = any(
	minus(
		polygon([[-0.42, -0.05], [0.42, -0.05], [0, 0.95]]),
		(u, v) => v > 0.0 && (Math.abs(mod(u + v * 0.5, 0.2) - 0.1) < 0.018 || Math.abs(mod(u - v * 0.5, 0.2) - 0.1) < 0.018)
	),
	minus(
		any(disc(0, -0.32, 0.5), (u, v) => v > -0.12 && Math.abs(u) < 0.5 && v < 0.02 + 0.07 * Math.cos(u * 13)),
		ellipse(-0.18, -0.58, 0.1, 0.06, -0.6)
	)
);
const macaron = any(
	minus(rect(0, -0.32, 0.72, 0.2), (u, v) => Math.abs(u) > 0.5 && Math.hypot(Math.abs(u) - 0.5, Math.abs(v + 0.32) - 0) > 0.22 && Math.abs(u) > 0.5 && ((Math.abs(u) - 0.5) ** 2 / 0.22 ** 2 + (v + 0.32) ** 2 / 0.2 ** 2 > 1)),
	(u, v) => v > -0.1 && v < 0.0 && Math.abs(u) < 0.7 && mod(u, 0.1) < 0.07,
	rect(0, 0.08, 0.66, 0.07),
	(u, v) => v > 0.16 && v < 0.26 && Math.abs(u) < 0.7 && mod(u, 0.1) < 0.07,
	(u, v) => ((Math.abs(u) < 0.5 && Math.abs(v - 0.44) < 0.18) || ((Math.abs(u) - 0.5) ** 2 / 0.22 ** 2 + (v - 0.44) ** 2 / 0.18 ** 2 < 1)) && v > 0.3
);
const cakeSlice = any(
	minus(
		polygon([[-0.85, 0.15], [0.75, -0.3], [0.75, 0.6], [-0.85, 0.6]]),
		line([[-0.9, 0.3], [0.8, 0.3]], 0.03),
		line([[-0.9, 0.0], [0.8, 0.0]], 0.03)
	),
	minus(polygon([[-0.85, 0.12], [0.75, -0.33], [0.75, -0.18], [-0.85, 0.2]]), disc(0, 0, 0)),
	(u, v) => u > -0.85 && u < 0.75 && v > 0.12 - (u + 0.85) * 0.28 && v < 0.12 - (u + 0.85) * 0.28 + 0.1 + 0.08 * Math.max(0, Math.sin(u * 14)),
	minus(disc(0.42, -0.48, 0.17), disc(0.37, -0.53, 0.04)),
	ellipse(0, 0.66, 0.9, 0.05)
);
const pretzel = (() => {
	const path = smoothPath(
		[[-0.38, 0.66], [-0.05, 0.18], [0.3, -0.32], [0.62, -0.46], [0.84, -0.18], [0.72, 0.24], [0.36, 0.4], [0, 0.28], [-0.36, 0.4], [-0.72, 0.24], [-0.84, -0.18], [-0.62, -0.46], [-0.3, -0.32], [0.05, 0.18], [0.38, 0.66]],
		6
	);
	const salt = [[0.55, -0.35], [0.7, 0.05], [-0.55, -0.35], [-0.72, 0.02], [0.0, 0.32], [-0.3, 0.52], [0.3, 0.52]].map(([x, y]) => rect(x, y, 0.025, 0.025, x * 3));
	return minus(line(path, 0.1), ...salt);
})();
const coffeeCup = any(
	minus(
		(u, v) => v > -0.2 && v < 0.45 && Math.abs(u + 0.1) < 0.52 - (v + 0.2) * 0.12 && !(v > 0.25 && Math.hypot((u + 0.1) / 0.44, (v - 0.25) / 0.2) > 1),
		line([[-0.6, -0.08], [0.4, -0.08]], 0.02)
	),
	ring(0.46, 0.08, 0.2, 0.07),
	ellipse(-0.06, 0.58, 0.82, 0.09),
	...[-0.32, -0.08, 0.16].map((x) => line(curve([x, -0.3], [x + 0.14, -0.5], [x, -0.65], 8).concat(curve([x, -0.65], [x - 0.12, -0.78], [x + 0.04, -0.9], 8)), 0.025))
);

// ---- scatter tips ----

const sprinkle = line([[-0.62, 0], [0.62, 0]], 0.24);
const crystal = toned((u, v) => {
	// (the cube's corners stay well inside the brush circle: 0.55 × √2 < 0.8)
	if (Math.abs(u) > 0.55 || Math.abs(v) > 0.55) return 0;
	if (u + v < -0.55) return 0.6;
	return u - v > 0.46 ? 0.8 : 1;
});
const chip = (u: number, v: number) => {
	if (v > 0.6 || v < -0.85) return false;
	const t = (0.6 - v) / 1.45;
	const w = 0.72 * (1 - t) ** 1.4 * (t < 0.06 ? 0.85 + t * 2.5 : 1);
	return Math.abs(u - 0.12 * t * t) < w;
};
const bean = minus(ellipse(0, 0, 0.62, 0.86), line(curve([0.02, -0.72], [-0.22, 0], [0.02, 0.72], 12), 0.05));
const seed = (u: number, v: number) => {
	if (Math.abs(v) > 0.9) return false;
	const t = (v + 0.9) / 1.8;
	return Math.abs(u) < 0.42 * Math.sin(Math.PI * t) ** 0.7 * (0.75 + 0.25 * t);
};
const crumb = (() => {
	const r = rng(9);
	const pts = Array.from({ length: 9 }, (_, i) => {
		const a = (i / 9) * Math.PI * 2;
		// (scaled by 0.85 so the crumb and its bits stay off the brush's edge)
		const rr = (0.5 + r() * 0.42) * 0.85;
		return [Math.cos(a) * rr, Math.sin(a) * rr];
	});
	return any(polygon(pts), disc(0.6, 0.47, 0.1), disc(-0.53, 0.53, 0.07));
})();

// ---- line tips ----

/** a piped shell, its head forward, ridges toned lighter */
const shell = toned((u, v) => {
	const x = u + 0.1;
	const head = Math.hypot((x - 0.3) / 0.6, v / 0.55) < 1;
	const tail = x < 0.3 && x > -0.95 && Math.abs(v) < 0.55 * ((x + 0.95) / 1.25) ** 1.2;
	if (!head && !tail) return 0;
	const a = Math.atan2(v, x - 0.75);
	return Math.abs(mod(a * 5 / Math.PI, 1) - 0.5) < 0.12 ? 0.45 : 1;
});
const rosette = toned((u, v) => {
	const r = Math.hypot(u, v);
	const a = Math.atan2(v, u);
	if (r > 0.88 + 0.06 * Math.cos(a * 8)) return 0;
	const s = mod(r * 3.2 - a / (2 * Math.PI), 1);
	return s < 0.18 ? 0.4 : 1;
});
// a blob of the line with one drip hanging from it: the blobs join into the line in any
// direction (the picture never turns), and their drips hang straight down, longer or
// shorter with each dab's size
const drizzle = any(
	disc(0, -0.45, 0.26),
	(u, v) => v > -0.45 && v < 0.74 && Math.abs(u - 0.03) < 0.1 * (1 - (v + 0.45) / 1.3) + 0.035,
	disc(0.03, 0.76, 0.085)
);

const pie = minus(
	any(disc(0, 0, 0.9)),
	ring(0, 0, 0.76, 0.04),
	(u, v) => Math.hypot(u, v) < 0.72 && (Math.abs(mod(u + 0.13, 0.26) - 0.13) < 0.02 || Math.abs(mod(v + 0.13, 0.26) - 0.13) < 0.02),
	...Array.from({ length: 20 }, (_, i) => {
		const a = (i / 20) * Math.PI * 2;
		return disc(Math.cos(a) * 0.92, Math.sin(a) * 0.92, 0.06);
	})
);

const STAMPS: [string, string, Inside | (() => Uint8Array)][] = [
	['citrus', 'Citrus wheel stamp', citrus],
	['kiwi', 'Kiwi slice stamp', kiwi],
	['strawberry', 'Strawberry stamp', strawberry],
	['cherries', 'Cherry pair stamp', cherries],
	['apple', 'Apple stamp', apple],
	['pear', 'Pear stamp', pear],
	['watermelon', 'Watermelon slice stamp', watermelon],
	['cookie', 'Choc chip cookie stamp', cookie],
	['donut', 'Sprinkled donut stamp', donut],
	['cupcake', 'Cupcake stamp', cupcake],
	['lollipop', 'Swirl lollipop stamp', lollipop],
	['wrapped-candy', 'Wrapped candy stamp', wrapped],
	['ice-cream', 'Ice cream cone stamp', iceCream],
	['macaron', 'Macaron stamp', macaron],
	['cake-slice', 'Cake slice stamp', cakeSlice],
	['pretzel', 'Pretzel stamp', pretzel],
	['coffee-cup', 'Coffee cup stamp', coffeeCup],
	['pie', 'Lattice pie stamp', pie]
];

const textures: TextureDef[] = [
	...STAMPS.map(([slug, name, s]) =>
		s.length === 0
			? { id: `${P}-${slug}`, name: `Food: ${name.replace(/ stamp$/, '')}`, kind: 'tip' as const, size: 128, draw: s as () => Uint8Array }
			: tip(slug, name.replace(/ stamp$/, ''), s as Inside, 2)
	),
	tip('sprinkle', 'Sprinkle', sprinkle),
	{ id: `${P}-crystal`, name: 'Food: Sugar crystal', kind: 'tip', size: 64, draw: () => {
		const big = crystal();
		const out = new Uint8Array(64 * 64);
		for (let y = 0; y < 64; y++) for (let x = 0; x < 64; x++) out[y * 64 + x] = (big[2 * y * 128 + 2 * x] + big[2 * y * 128 + 2 * x + 1] + big[(2 * y + 1) * 128 + 2 * x] + big[(2 * y + 1) * 128 + 2 * x + 1]) >> 2;
		return out;
	} },
	tip('chip', 'Chocolate chip', chip),
	tip('bean', 'Coffee bean', bean),
	tip('seed', 'Seed', seed),
	tip('crumb', 'Crumb', crumb),
	{ id: `${P}-shell`, name: 'Food: Piped shell', kind: 'tip', size: 128, draw: shell },
	{ id: `${P}-rosette`, name: 'Food: Piped rosette', kind: 'tip', size: 128, draw: rosette },
	tip('drizzle', 'Drizzle with drips', drizzle)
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
		name: 'Food & sweets',
		description: 'Fruit slices, cookies, cupcakes and candy to stamp, with sprinkles, chocolate chips, coffee beans and frosting lines.',
		textures,
		brushes: [
			...STAMPS.map(([slug, name]) => stampBrush(slug, name)),
			brush({
				pack: P, slug: 'sprinkles', name: 'Rainbow sprinkles',
				description: 'Little rod sprinkles in every colour, scattered and turned.',
				size: 6, spacing: 0.5, scatter: 3, spin: true, sizeRandom: 0.3,
				jitter: { hue: 1, sat: 0.2, light: 0.15 }, texture: { tip: `${P}-sprinkle` }
			}),
			brush({
				pack: P, slug: 'sugar-pearls', name: 'Sugar pearls',
				description: 'Tiny round sugar balls scattered over cakes and cookies.',
				size: 2.5, spacing: 0.6, scatter: 5, sizeRandom: 0.5, hardness: 0.95,
				jitter: { light: 0.2 }
			}),
			brush({
				pack: P, slug: 'sugar-crystals', name: 'Sugar crystals',
				description: 'Sparkly little sugar cubes and crystals, turned every way.',
				size: 4, spacing: 0.6, scatter: 3.5, spin: true, sizeRandom: 0.6,
				jitter: { light: 0.3 }, texture: { tip: `${P}-crystal` }
			}),
			brush({
				pack: P, slug: 'chocolate-chips', name: 'Chocolate chips',
				description: 'Scattered chocolate chips with their little curled tops.',
				size: 7, spacing: 0.5, scatter: 2.5, spin: true, sizeRandom: 0.4,
				jitter: { light: 0.15 }, texture: { tip: `${P}-chip` }
			}),
			brush({
				pack: P, slug: 'coffee-beans', name: 'Coffee beans',
				description: 'Roasted coffee beans tumbling along the stroke.',
				size: 9, spacing: 0.5, scatter: 2.2, spin: true, sizeRandom: 0.3,
				jitter: { light: 0.15 }, texture: { tip: `${P}-bean` }
			}),
			brush({
				pack: P, slug: 'seeds', name: 'Sesame seeds',
				description: 'Small teardrop seeds for buns, bagels and bread.',
				size: 4, spacing: 0.5, scatter: 3.5, spin: true, sizeRandom: 0.3,
				jitter: { light: 0.15 }, texture: { tip: `${P}-seed` }
			}),
			brush({
				pack: P, slug: 'crumbs', name: 'Cake crumbs',
				description: 'Uneven crumbs of every size, for bakes and messy plates.',
				size: 6, spacing: 0.5, scatter: 3, spin: true, sizeRandom: 0.9,
				texture: { tip: `${P}-crumb` }
			}),
			brush({
				pack: P, slug: 'cocoa-dust', name: 'Cocoa dusting',
				description: 'A fine, grainy dusting of cocoa or icing sugar.',
				base: 'soft', size: 26, spacing: 3, opacity: 0.6,
				texture: { grain: 'pic-kr-sand', grainScale: 1.2, grainStrength: 0.95 }
			}),
			brush({
				pack: P, slug: 'shell-piping', name: 'Shell piping',
				description: 'A border of piped frosting shells, each tucked behind the next.',
				size: 12, spacing: 0.8, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 2,
				texture: { tip: `${P}-shell` }
			}),
			brush({
				pack: P, slug: 'rosette-piping', name: 'Rosette piping',
				description: 'Swirled frosting rosettes piped in a row.',
				size: 10, spacing: 0.55, hardness: 1, smoothing: 2,
				texture: { tip: `${P}-rosette` }
			}),
			brush({
				pack: P, slug: 'chocolate-drizzle', name: 'Dripping drizzle',
				description: 'Drag sideways for a line of chocolate or icing with drips hanging down from it.',
				size: 12, spacing: 2.5, sizeRandom: 0.6, hardness: 1, smoothing: 1.5,
				texture: { tip: `${P}-drizzle` }
			}),
			brush({
				pack: P, slug: 'syrup-drizzle', name: 'Syrup drizzle',
				description: 'A glossy, see-through drizzle that dries darker at its edges: for caramel, syrup or glaze.',
				size: 5, sizePressure: 0.6, spacing: 4, hardness: 0.98, smoothing: 1.2, opacity: 0.8,
				texture: { wash: { edge: 0.85, bleed: 0, granulation: 0 } }
			})
		]
	}
];
