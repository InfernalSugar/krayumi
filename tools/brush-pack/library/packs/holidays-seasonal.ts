/**
 * Holidays & seasons: winter, autumn, spring and party pictures to stamp, with bunting,
 * garlands, lights, snow, leaves and confetti to draw and scatter. Generic shapes only,
 * every one drawn here from maths.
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
	polygon,
	rect,
	regular,
	ring,
	rng,
	segDist,
	taper,
	turn,
	type Inside
} from '../raster.ts';

const P = 'holidays-seasonal';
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
	name: `Seasonal: ${name}`,
	kind: 'tip',
	size: 128,
	draw: () => drawShape(shape, 128, ss)
});

// ---- winter ----

const fernArm: Inside = (u, v) => {
	if (v > 0.05 || v < -0.95 || Math.abs(u) > 0.4) return false;
	if (Math.abs(u) < 0.035 && v > -0.9) return true;
	for (const [t, l] of [[0.28, 0.24], [0.46, 0.3], [0.64, 0.22], [0.8, 0.12]]) {
		for (const s of [-1, 1]) {
			const [bx, by] = [s * Math.sin(1.0) * l, -t - Math.cos(1.0) * l];
			if (segDist(u, v, 0, -t, bx, by) < 0.022) return true;
		}
	}
	return false;
};
const snowflakeFern = any(around(6, fernArm), regular(6, 0.14, 1, 0));
const plateArm: Inside = (u, v) =>
	(Math.abs(u) < 0.07 && v < 0 && v > -0.7) || Math.abs(u) + Math.abs(v + 0.75) < 0.17;
const snowflakePlate = minus(
	any(around(6, plateArm), regular(6, 0.42, 1, 0)),
	regular(6, 0.28, 1, 0),
	around(6, (u, v) => Math.abs(u) < 0.025 && v < -0.45 && v > -0.72),
	disc(0, 0, 0)
);
const plateCore = any(snowflakePlate, regular(6, 0.18, 1, 0));
const chevArm: Inside = (u, v) =>
	(Math.abs(u) < 0.04 && v < 0 && v > -0.92) ||
	segDist(u, v, 0, -0.5, -0.2, -0.7) < 0.035 ||
	segDist(u, v, 0, -0.5, 0.2, -0.7) < 0.035 ||
	segDist(u, v, 0, -0.74, -0.13, -0.87) < 0.03 ||
	segDist(u, v, 0, -0.74, 0.13, -0.87) < 0.03;
const snowflakeChevron = any(around(6, chevArm), ring(0, 0, 0.26, 0.05));

/** a ball ornament: cap, loop, a zigzag band and a shine */
const baubleRound = toned((u, v) => {
	const body = disc(0, 0.16, 0.74)(u, v);
	const cap = rect(0, -0.6, 0.16, 0.08)(u, v);
	const loop = ring(0, -0.76, 0.11, 0.035)(u, v);
	if (cap || loop) return 1;
	if (!body) return 0;
	if (ellipse(-0.32, -0.16, 0.14, 0.07, -0.7)(u, v)) return 0;
	const y = v - 0.16;
	if (Math.abs(Math.abs(y) - 0.2) < 0.022) return 0;
	const zig = 0.09 * (2 * Math.abs(((u * 2.6 + 10) % 1) - 0.5) - 0.5) * 2;
	return Math.abs(y) < 0.2 - 0.022 ? (Math.abs(y - zig) < 0.05 ? 1 : 0.45) : 1;
});
const dropW = (v: number) => {
	const t = (v + 0.48) / 1.4;
	return t <= 0 || t >= 1 ? 0 : 0.55 * Math.sin(Math.PI * Math.min(1, t * 1.25)) ** 0.7 * (1 - t) ** 0.25 * (t > 0.8 ? 1 : 1);
};
const baubleDrop = any(
	minus(
		(u, v) => Math.abs(u) < dropW(v),
		(u, v) => {
			const w = dropW(v);
			return w > 0 && [-0.5, 0, 0.5].some((s) => Math.abs(u - s * w - 0.08 * Math.sin(v * 5)) < 0.025);
		}
	),
	rect(0, -0.56, 0.12, 0.08),
	ring(0, -0.72, 0.1, 0.032)
);
const baubleOnion = any(
	minus(
		any(ellipse(0, -0.02, 0.56, 0.4), polygon([[-0.3, 0.26], [0.3, 0.26], [0, 0.93]]), polygon([[-0.2, -0.3], [0.2, -0.3], [0, -0.62]])),
		line([[-0.58, -0.02], [0.58, -0.02]], 0.03),
		line([[-0.3, 0.26], [0.3, 0.26]], 0.025)
	),
	ring(0, -0.74, 0.1, 0.032)
);
const bow = (cx: number, cy: number, s: number): Inside =>
	any(
		minus(ellipse(cx - 0.24 * s, cy, 0.24 * s, 0.13 * s, 0.4), ellipse(cx - 0.24 * s, cy, 0.12 * s, 0.05 * s, 0.4)),
		minus(ellipse(cx + 0.24 * s, cy, 0.24 * s, 0.13 * s, -0.4), ellipse(cx + 0.24 * s, cy, 0.12 * s, 0.05 * s, -0.4)),
		disc(cx, cy + 0.02 * s, 0.07 * s)
	);
const giftBox = any(
	minus(
		any(rect(0, 0.3, 0.6, 0.5), rect(0, -0.3, 0.72, 0.13)),
		line([[-0.75, -0.15], [0.75, -0.15]], 0.025),
		(u, v) => v > -0.45 && Math.abs(Math.abs(u) - 0.12) < 0.025
	),
	bow(0, -0.58, 1.3)
);
const giftTall = any(
	minus(
		any(rect(0, 0.26, 0.4, 0.58), rect(0, -0.4, 0.46, 0.1)),
		line([[-0.5, -0.29], [0.5, -0.29]], 0.022),
		(u, v) => v > -0.28 && v < 0.84 && Math.abs(((u - v + 4) % 0.3) - 0.15) < 0.03 && Math.abs(v - 0.3) > 0.12,
		(u, v) => Math.abs(Math.abs(v - 0.3) - 0.1) < 0.022 && Math.abs(u) < 0.4
	),
	bow(0, -0.62, 1.1)
);
const caneLine = [...curve([-0.5, -0.25], [-0.5, -0.78], [-0.14, -0.78], 10), ...curve([-0.14, -0.78], [0.2, -0.78], [0.2, -0.4], 10), [0.2, 0.86]];
const candyCane = toned((u, v) => {
	const d = (() => {
		let m = 9;
		for (let i = 1; i < caneLine.length; i++) m = Math.min(m, segDist(u, v, caneLine[i - 1][0], caneLine[i - 1][1], caneLine[i][0], caneLine[i][1]));
		return m;
	})();
	if (d > 0.13) return 0;
	if (d > 0.1) return 1;
	return ((u + v) * 4.5 + 10) % 1 < 0.45 ? 1 : 0.25;
});
const hollyLeaf = (cx: number, cy: number, a: number): Inside => {
	const body = ellipse(0, 0, 0.44, 0.19);
	const bites = [-0.3, -0.1, 0.1, 0.3].flatMap((x) => {
		const h = 0.19 * Math.sqrt(1 - (x / 0.44) ** 2);
		return [disc(x, h + 0.04, 0.085), disc(x, -h - 0.04, 0.085)];
	});
	const leaf = minus(body, ...bites, line([[-0.38, 0], [0.36, 0]], 0.015));
	return (u, v) => {
		const [c, s] = [Math.cos(-a), Math.sin(-a)];
		return leaf((u - cx) * c - (v - cy) * s, (u - cx) * s + (v - cy) * c);
	};
};
const holly = any(
	hollyLeaf(-0.4, -0.18, -2.6),
	hollyLeaf(0.4, -0.18, -0.54),
	hollyLeaf(0.02, -0.46, -1.57),
	minus(any(disc(-0.15, 0.2, 0.17), disc(0.17, 0.22, 0.17), disc(0.01, 0.46, 0.17)), disc(-0.2, 0.15, 0.04), disc(0.12, 0.17, 0.04), disc(-0.04, 0.41, 0.04))
);
const firSprig = (() => {
	const stem = curve([-0.75, 0.6], [0, 0.2], [0.72, -0.62], 20);
	const needles: Pt[][] = [];
	for (let i = 1; i < 19; i++) {
		const [x, y] = stem[i];
		const [nx, ny] = stem[i + 1];
		const a = Math.atan2(ny - y, nx - x);
		for (const s of [-1, 1]) {
			const b = a + s * 0.75;
			const l = 0.3 * (1 - i / 26);
			needles.push([[x, y], [x + Math.cos(b) * l, y + Math.sin(b) * l]]);
		}
	}
	return any(swell(stem, stem.map((_, i) => 0.04 - (0.02 * i) / 20)), ...needles.map((n) => swell(n, [0.025, 0.01])));
})();
const snowman = any(
	minus(
		any(disc(0, 0.48, 0.42), disc(0, -0.08, 0.3)),
		disc(-0.1, -0.13, 0.04),
		disc(0.1, -0.13, 0.04),
		polygon([[-0.02, -0.07], [0.03, -0.03], [0.26, 0.0]]),
		disc(0, 0.3, 0.04),
		disc(0, 0.46, 0.04),
		disc(0, 0.62, 0.04),
		line([[-0.29, 0.16], [0.29, 0.16]], 0.025)
	),
	rect(0, -0.4, 0.32, 0.035),
	rect(0, -0.58, 0.2, 0.15),
	line([[-0.38, 0.32], [-0.78, 0.08], [-0.88, 0.12]], 0.025),
	line([[-0.66, 0.15], [-0.7, 0.02]], 0.022),
	line([[0.38, 0.32], [0.78, 0.08], [0.88, 0.12]], 0.025),
	line([[0.66, 0.15], [0.7, 0.02]], 0.022)
);
const mitten = turn(
	minus(
		any(ellipse(0.05, -0.15, 0.4, 0.55), ellipse(-0.36, 0.02, 0.13, 0.27, -0.5), rect(0.05, 0.25, 0.38, 0.25), rect(0.05, 0.66, 0.45, 0.2)),
		line([[-0.45, 0.46], [0.55, 0.46]], 0.03),
		(u, v) => v > 0.5 && v < 0.84 && Math.abs(((u + 4) % 0.15) - 0.075) < 0.018,
		turn(regular(5, 0.13, 0.45), 0)
	),
	-0.15
);
const bell = any(
	minus(
		(u, v) => {
			if (v < -0.5 || v > 0.5) return false;
			const t = (v + 0.5) / 1.0;
			return Math.abs(u) < 0.2 + 0.18 * t + 0.32 * t ** 4;
		},
		line([[-0.7, 0.36], [0.7, 0.36]], 0.025)
	),
	ellipse(0, -0.5, 0.2, 0.12),
	disc(0, 0.62, 0.1),
	bow(0, -0.68, 0.95)
);

// ---- autumn ----

const pumpkinShape = (u: number, v: number) =>
	ellipse(0, 0.18, 0.84, 0.62)(u, v) || ellipse(0, 0.14, 0.45, 0.68)(u, v);
const pumpkin = any(
	minus(
		pumpkinShape,
		(u, v) => {
			const w = 0.84 * Math.sqrt(Math.max(0, 1 - ((v - 0.18) / 0.62) ** 2));
			return v > -0.36 && v < 0.74 && [0.3, 0.66].some((k) => Math.abs(Math.abs(u) - k * w) < 0.022);
		}
	),
	taper([[0, -0.4], [0.03, -0.62], [0.12, -0.76]], 0.075, 0.055),
	minus(ellipse(-0.3, -0.62, 0.22, 0.1, 0.4), line([[-0.48, -0.7], [-0.12, -0.54]], 0.012)),
	line(curve([0.12, -0.62], [0.5, -0.9], [0.45, -0.6], 10), 0.018)
);
const jackLantern = minus(
	any(ellipse(0, 0.16, 0.86, 0.66), taper([[0, -0.4], [0.03, -0.66], [0.12, -0.8]], 0.08, 0.06)),
	polygon([[-0.48, -0.02], [-0.18, -0.02], [-0.33, -0.28]]),
	polygon([[0.48, -0.02], [0.18, -0.02], [0.33, -0.28]]),
	polygon([[0, 0.02], [-0.08, 0.16], [0.08, 0.16]]),
	(u, v) => {
		const top = 0.28 + 0.1 * (u / 0.55) ** 2 * -1 + (Math.abs(((u + 4) % 0.2) - 0.1) < 0.05 ? 0.07 : 0);
		const bot = 0.5 - 0.12 * (u / 0.55) ** 2 - (Math.abs(((u + 4.1) % 0.2) - 0.1) < 0.05 ? 0.07 : 0);
		return Math.abs(u) < 0.55 && v > top && v < bot;
	}
);
const ghost = minus(
	(u, v) => {
		if (v < -0.2) return disc(0, -0.2, 0.58)(u, v);
		if (Math.abs(u) > 0.58 + 0.25 * (v + 0.2) ** 2) return false;
		return v < 0.72 + 0.1 * Math.cos(u * 11) - 0.05 * u;
	},
	ellipse(-0.18, -0.28, 0.08, 0.12),
	ellipse(0.18, -0.28, 0.08, 0.12),
	ellipse(0, 0.0, 0.08, 0.1)
);
const batWing = (() => {
	const pts: Pt[] = [
		[0.08, -0.12],
		...curve([0.1, -0.12], [0.45, -0.42], [0.95, -0.28], 10),
		...curve([0.95, -0.28], [0.75, -0.05], [0.72, 0.18], 6),
		...curve([0.72, 0.18], [0.56, 0.0], [0.42, 0.16], 6),
		...curve([0.42, 0.16], [0.25, 0.0], [0.08, 0.16], 6)
	];
	return fill(pts);
})();
const bat = any(
	mirror(batWing),
	ellipse(0, 0.04, 0.14, 0.24),
	disc(0, -0.2, 0.13),
	mirror(polygon([[0.03, -0.25], [0.13, -0.27], [0.13, -0.42]]))
);
const mapleLobes: [number, number, number][] = [
	[-Math.PI / 2, 0.92, 0.62],
	[-Math.PI / 2 - 1.05, 0.86, 0.55],
	[-Math.PI / 2 + 1.05, 0.86, 0.55],
	[-Math.PI / 2 - 2.05, 0.6, 0.5],
	[-Math.PI / 2 + 2.05, 0.6, 0.5]
];
const mapleLeaf = any(
	minus(
		(u, v) => {
			const y = v - 0.12;
			const a = Math.atan2(y, u);
			const r = Math.hypot(u, y);
			let m = 0.36;
			for (const [c, l, w] of mapleLobes) {
				let d = Math.abs(a - c);
				if (d > Math.PI) d = 2 * Math.PI - d;
				m = Math.max(m, l * Math.max(0, 1 - (d / w) ** 2) ** 0.45);
			}
			const teeth = 0.05 * Math.abs(Math.sin(a * 12));
			return r < m - teeth;
		},
		line([[0, 0.12], [0, -0.68]], 0.018),
		line([[0, 0.12], [-0.5, -0.46]], 0.016),
		line([[0, 0.12], [0.5, -0.46]], 0.016)
	),
	taper([[0, 0.12], [0.03, 0.6], [0.08, 0.9]], 0.035, 0.022)
);
const oakLeaf = turn(
	any(
		minus(
			(u, v) => {
				if (u < -0.78 || u > 0.82) return false;
				const t = (u + 0.78) / 1.6;
				const h = 0.3 * Math.sin(Math.PI * t) ** 0.6 * (0.72 + 0.28 * Math.cos(t * Math.PI * 9));
				return Math.abs(v) < h;
			},
			line([[-0.85, 0], [0.7, 0]], 0.015)
		),
		line([[-0.95, 0], [-0.75, 0]], 0.025)
	),
	-0.7
);
const acorn = minus(
	any(
		(u, v) => {
			if (v < -0.15) return false;
			const w = 0.4 * Math.sqrt(Math.max(0, 1 - ((v + 0.05) / 0.85) ** 2));
			return Math.abs(u) < w * (v > 0.55 ? 1 - (v - 0.55) * 0.9 : 1);
		},
		(u, v) => v < -0.1 && ellipse(0, -0.12, 0.52, 0.38)(u, v),
		rect(0, -0.12, 0.52, 0.04),
		taper([[0, -0.48], [0.06, -0.62], [0.16, -0.72]], 0.04, 0.03)
	),
	(u, v) => v < -0.17 && v > -0.48 && (Math.abs(((u + v + 4) % 0.16) - 0.08) < 0.016 || Math.abs(((u - v + 4) % 0.16) - 0.08) < 0.016),
	line([[-0.5, -0.06], [0.5, -0.06]], 0.02)
);

// ---- spring ----

const egg = (u: number, v: number) => (u / (0.6 * (1 + 0.13 * v))) ** 2 + ((v - 0.04) / 0.86) ** 2 < 1;
const eggDots = minus(
	egg,
	...[-0.56, -0.28, 0, 0.28, 0.56].flatMap((y, j) =>
		[-0.42, -0.21, 0, 0.21, 0.42].map((x) => disc(x + (j % 2 ? 0.105 : 0), y + 0.06, 0.065))
	)
);
const eggZigzag = minus(
	egg,
	(u, v) => Math.abs(v + 0.02 - 0.12 * (2 * Math.abs(((u * 2.5 + 10) % 1) - 0.5) - 0.5) * 2) < 0.06,
	line([[-0.7, -0.28], [0.7, -0.28]], 0.03),
	line([[-0.7, 0.24], [0.7, 0.24]], 0.03),
	...[-0.3, 0, 0.3].map((x) => disc(x, 0.5, 0.05)),
	...[-0.17, 0.17].map((x) => disc(x, -0.5, 0.045))
);
const eggWaves = minus(egg, (u, v) => {
	const w = Math.sin(u * 9) * 0.06;
	const y = (((v - w + 4) % 0.26) + 0.26) % 0.26;
	return Math.abs(y - 0.13) < 0.035;
});
const tulip = any(
	minus(
		any(
			(u, v) => v > -0.35 && v < 0.12 && ellipse(0, -0.22, 0.38, 0.34)(u, v),
			polygon([[-0.38, -0.25], [-0.32, -0.72], [-0.12, -0.38], [0, -0.78], [0.12, -0.38], [0.32, -0.72], [0.38, -0.25]])
		),
		line([[-0.13, -0.38], [-0.08, 0.02]], 0.02),
		line([[0.13, -0.38], [0.08, 0.02]], 0.02)
	),
	taper([[0, 0.1], [0.02, 0.5], [0, 0.92]], 0.035, 0.03),
	minus(ellipse(-0.25, 0.55, 0.3, 0.09, -0.9), line([[-0.42, 0.75], [-0.05, 0.3]], 0.012)),
	minus(ellipse(0.24, 0.66, 0.26, 0.08, 0.9), line([[0.4, 0.84], [0.06, 0.46]], 0.012))
);
const blossomPetal: Inside = (u, v) =>
	ellipse(0, -0.5, 0.3, 0.38)(u, v) && !disc(0, -0.96, 0.12)(u, v) && v < -0.1;
const blossom = minus(
	any(around(5, blossomPetal), disc(0, 0, 0.3)),
	ring(0, 0, 0.26, 0.04),
	around(5, (u, v) => segDist(u, v, 0, -0.12, 0, -0.34) < 0.018, 0.63),
	around(5, disc(0, -0.36, 0.04), 0.63)
);
const sprout = any(
	minus(ellipse(-0.34, -0.26, 0.36, 0.17, -0.45), line([[-0.04, -0.06], [-0.62, -0.44]], 0.015)),
	minus(ellipse(0.32, -0.38, 0.33, 0.15, 0.55), line([[0.04, -0.12], [0.6, -0.56]], 0.015)),
	taper([[0, 0.5], [0.02, 0.1], [-0.02, -0.08]], 0.04, 0.03),
	(u, v) => v < 0.8 && ellipse(0, 0.82, 0.72, 0.32)(u, v)
);

// ---- celebrations ----

const fireworkBurst = any(
	around(
		16,
		(u, v) => {
			return segDist(u, v, 0, -0.24, 0, -0.9) < 0.045 * (0.4 + 0.6 * Math.max(0, (-v - 0.24) / 0.66));
		}
	),
	around(16, disc(0, -0.62, 0.035), Math.PI / 16),
	around(8, disc(0, -0.88, 0.04), Math.PI / 16),
	disc(0, 0, 0.09)
);
const fireworkPeony = any(
	disc(0, 0, 0.1),
	around(8, disc(0, -0.3, 0.06)),
	around(14, disc(0, -0.56, 0.05), 0.2),
	around(20, disc(0, -0.82, 0.04), 0.1),
	around(20, (u, v) => segDist(u, v, 0, -0.62, 0, -0.74) < 0.012, 0.1)
);
const candle = any(
	minus(
		any(rect(0, 0.3, 0.2, 0.46), disc(-0.13, -0.12, 0.07), disc(0.15, -0.05, 0.06), (u, v) => Math.abs(u - 0.15) < 0.06 && v > -0.16 && v < 0.1),
		line([[-0.12, -0.05], [-0.12, 0.3]], 0.025)
	),
	ellipse(0, 0.8, 0.5, 0.1),
	line([[0, -0.16], [0, -0.32]], 0.02),
	minus(
		(u, v) => {
			if (v > -0.3 || v < -0.92) return false;
			const t = (-0.3 - v) / 0.62;
			return Math.abs(u - 0.04 * Math.sin(t * 3)) < 0.17 * Math.sin(Math.PI * Math.min(1, 0.3 + t)) ** 1.2 * (1 - t) ** 0.4 + 0.01;
		},
		ellipse(0, -0.45, 0.05, 0.09)
	)
);
const hangingStar = any(
	minus(regular(5, 0.66, 0.45, -Math.PI / 2), (u, v) => regular(5, 0.52, 0.45)(u, v) && !regular(5, 0.42, 0.45)(u, v)),
	disc(0, 0, 0)
);
const hangStar = any((u, v) => hangingStar(u, v - 0.24), line([[0, -0.4], [0, -0.92]], 0.02));
const partyHat = any(
	minus(polygon([[0, -0.68], [-0.46, 0.7], [0.46, 0.7]]), disc(-0.1, 0.0, 0.07), disc(0.14, 0.28, 0.07), disc(-0.2, 0.46, 0.07), disc(0.04, -0.32, 0.05), disc(0.26, 0.58, 0.05)),
	ellipse(0, 0.76, 0.56, 0.08),
	disc(0, -0.75, 0.13)
);
const paperLantern = any(
	minus(ellipse(0, 0.04, 0.66, 0.52), (u, v) => {
		const w = 0.66 * Math.sqrt(Math.max(0, 1 - ((v - 0.04) / 0.52) ** 2));
		return [-0.66, -0.33, 0, 0.33, 0.66].some((s) => Math.abs(u - s * w) < 0.02);
	}),
	rect(0, -0.5, 0.3, 0.06),
	rect(0, 0.58, 0.3, 0.06),
	line([[0, -0.56], [0, -0.9]], 0.02),
	line([[0, 0.62], [0, 0.78]], 0.02),
	...[-0.06, 0, 0.06].map((x) => line([[0, 0.76], [x, 0.94]], 0.012))
);
const wreath = (() => {
	const leaves: Inside[] = [];
	for (let i = 0; i < 28; i++) {
		const a = (i / 28) * Math.PI * 2;
		const rr = i % 2 ? 0.56 : 0.7;
		leaves.push(ellipse(Math.cos(a) * rr, Math.sin(a) * rr, 0.22, 0.09, a + Math.PI / 2 + (i % 2 ? 0.55 : -0.55)));
	}
	return any(minus(any(...leaves), (u, v) => v > 0.4 && Math.abs(u) < 0.28), bow(0, 0.66, 1.1), polygon([[-0.05, 0.68], [-0.28, 0.95], [-0.18, 0.9], [0.0, 0.7]]), polygon([[0.05, 0.68], [0.28, 0.95], [0.18, 0.9], [0.0, 0.7]]));
})();
const stocking = turn(
	minus(
		any(rect(-0.1, -0.08, 0.3, 0.48), ellipse(0.12, 0.42, 0.52, 0.3), rect(-0.1, -0.68, 0.38, 0.17)),
		line([[-0.55, -0.49], [0.35, -0.49]], 0.03),
		line([[0.4, 0.14], [0.46, 0.72]], 0.025),
		...[-0.3, -0.1, 0.1].map((x) => disc(x, -0.68, 0.05))
	),
	0.1
);

// ---- tips for scatter and line brushes ----

const maple = mapleLeaf;
const bunting = any(line([[-1, 0], [1, 0]], 0.04), polygon([[-0.56, 0.02], [0.56, 0.02], [0, 0.92]]));
const swallowtail = any(line([[-1, 0], [1, 0]], 0.04), polygon([[-0.44, 0.02], [0.44, 0.02], [0.44, 0.88], [0, 0.6], [-0.44, 0.88]]));
const starGarland = any(line([[-1, 0], [1, 0]], 0.03), regular(5, 0.62, 0.42, -Math.PI / 2));
const fairyLights = any(
	line(curve([-1, 0], [0, 0.36], [1, 0], 16), 0.035),
	rect(0, 0.26, 0.09, 0.1),
	(u, v) => v > 0.3 && ellipse(0, 0.56, 0.2, 0.3)(u, v)
);
const confetti = rect(0, 0, 0.9, 0.42);
const tinsel = (() => {
	const r = rng(21);
	const segs: Pt[][] = [];
	for (let i = 0; i < 26; i++) {
		const x = -0.95 + r() * 1.9;
		const a = r() * Math.PI;
		const l = 0.25 + r() * 0.45;
		segs.push([[x - Math.cos(a) * l, -Math.sin(a) * l], [x + Math.cos(a) * l, Math.sin(a) * l]]);
	}
	return any(line([[-1, 0], [1, 0]], 0.05), ...segs.map((s) => line(s, 0.022)));
})();
/** a blossom petal: narrow at the base, round at the top, with a V notch in the tip */
const petal = minus(
	(u: number, v: number) => {
		const s = (0.9 - v) / 1.78; // 0 at the base, 1 at the top
		if (s < 0 || s > 1) return false;
		const w = s < 0.62 ? 0.08 + 0.46 * Math.sin((s / 0.62) * (Math.PI / 2)) ** 1.3 : 0.54 * Math.sqrt(Math.max(0, 1 - ((s - 0.62) / 0.38) ** 2));
		return Math.abs(u) < w;
	},
	polygon([[-0.12, -0.95], [0.12, -0.95], [0, -0.72]])
);

const STAMPS: [string, string, Inside | (() => Uint8Array)][] = [
	['snowflake-fern', 'Frosty fern snowflake stamp', snowflakeFern],
	['snowflake-plate', 'Frosty plate snowflake stamp', plateCore],
	['snowflake-chevron', 'Chevron snowflake stamp', snowflakeChevron],
	['bauble', 'Round bauble stamp', baubleRound],
	['bauble-drop', 'Drop ornament stamp', baubleDrop],
	['bauble-onion', 'Onion ornament stamp', baubleOnion],
	['gift-box', 'Gift box stamp', giftBox],
	['gift-tall', 'Tall gift stamp', giftTall],
	['candy-cane', 'Candy cane stamp', candyCane],
	['holly', 'Holly stamp', holly],
	['fir-sprig', 'Fir sprig stamp', firSprig],
	['snowman', 'Snowman stamp', snowman],
	['mitten', 'Mitten stamp', mitten],
	['bell', 'Festive bell stamp', bell],
	['wreath', 'Holiday wreath stamp', wreath],
	['stocking', 'Stocking stamp', stocking],
	['pumpkin', 'Pumpkin stamp', pumpkin],
	['jack-lantern', 'Carved pumpkin stamp', jackLantern],
	['ghost', 'Little ghost stamp', ghost],
	['bat', 'Bat stamp', bat],
	['maple-leaf', 'Autumn maple leaf stamp', mapleLeaf],
	['oak-leaf', 'Autumn oak leaf stamp', oakLeaf],
	['acorn', 'Autumn acorn stamp', acorn],
	['egg-dots', 'Dotted egg stamp', eggDots],
	['egg-zigzag', 'Zigzag egg stamp', eggZigzag],
	['egg-waves', 'Wavy egg stamp', eggWaves],
	['tulip', 'Spring tulip stamp', tulip],
	['blossom', 'Blossom stamp', blossom],
	['sprout', 'Sprout stamp', sprout],
	['firework-burst', 'Firework burst stamp', fireworkBurst],
	['firework-peony', 'Firework peony stamp', fireworkPeony],
	['candle', 'Candle stamp', candle],
	['hanging-star', 'Hanging star stamp', hangStar],
	['party-hat', 'Party hat stamp', partyHat],
	['paper-lantern', 'Paper lantern stamp', paperLantern]
];

const textures: TextureDef[] = [
	...STAMPS.map(([slug, name, s]) =>
		s.length === 0
			? { id: `${P}-${slug}`, name: `Seasonal: ${name.replace(/ stamp$/, '')}`, kind: 'tip' as const, size: 128, draw: s as () => Uint8Array }
			: tip(slug, name.replace(/ stamp$/, ''), s as Inside, 2)
	),
	tip('bunting', 'Bunting flag', bunting),
	tip('swallowtail', 'Swallowtail flag', swallowtail),
	tip('star-garland', 'Star on a string', starGarland),
	tip('fairy-light', 'Fairy light', fairyLights),
	tip('confetti', 'Confetti piece', confetti),
	tip('tinsel', 'Tinsel', tinsel, 2),
	tip('petal', 'Petal', petal)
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
		name: 'Holidays & seasons',
		description: 'Snowflakes, ornaments, gifts, pumpkins, eggs, blossoms, fireworks and party bunting for every time of year.',
		textures,
		brushes: [
			...STAMPS.map(([slug, name]) => stampBrush(slug, name)),
			brush({
				pack: P, slug: 'snowfall', name: 'Snowfall flakes',
				description: 'Little snowflakes drifting down, every one turned and sized differently.',
				size: 9, spacing: 0.5, scatter: 2.6, spin: true, sizeRandom: 0.7,
				texture: { tip: `${P}-snowflake-chevron` }
			}),
			brush({
				pack: P, slug: 'snow-flurry', name: 'Snow flurry',
				description: 'Soft round flecks of falling snow, scattered thick and thin.',
				size: 3, spacing: 0.6, scatter: 5, sizeRandom: 0.9, hardness: 0.8
			}),
			brush({
				pack: P, slug: 'autumn-leaves', name: 'Falling maple leaves',
				description: 'Maple leaves tumbling along the stroke in warm, shifting colours.',
				size: 12, spacing: 0.45, scatter: 2.2, spin: true, sizeRandom: 0.6,
				jitter: { hue: 0.7, light: 0.2 }, texture: { tip: `${P}-maple-leaf` }
			}),
			brush({
				pack: P, slug: 'bunting', name: 'Party bunting',
				description: 'A string of triangle flags, each a different colour, along your line.',
				size: 14, spacing: 0.6, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 2,
				jitter: { hue: 1 }, texture: { tip: `${P}-bunting` }
			}),
			brush({
				pack: P, slug: 'swallowtail-bunting', name: 'Swallowtail bunting',
				description: 'Flags with notched tails strung along your line, for fêtes and fairs.',
				size: 14, spacing: 0.6, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 2,
				texture: { tip: `${P}-swallowtail` }
			}),
			brush({
				pack: P, slug: 'star-garland', name: 'Star garland',
				description: 'Stars threaded on a string: draw it across a scene or around a tree.',
				size: 12, spacing: 0.5, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 2,
				texture: { tip: `${P}-star-garland` }
			}),
			brush({
				pack: P, slug: 'fairy-lights', name: 'Fairy lights',
				description: 'A looping wire of little bulbs in changing colours.',
				size: 14, spacing: 0.6, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 2,
				jitter: { hue: 1, sat: 0.2 }, texture: { tip: `${P}-fairy-light` }
			}),
			brush({
				pack: P, slug: 'party-confetti', name: 'Party confetti',
				description: 'Paper confetti in every colour, tossed and turned.',
				size: 6, spacing: 0.5, scatter: 3.5, spin: true, sizeRandom: 0.5,
				jitter: { hue: 1, sat: 0.3, light: 0.2 }, texture: { tip: `${P}-confetti` }
			}),
			brush({
				pack: P, slug: 'tinsel', name: 'Tinsel strand',
				description: 'A bristly strand of tinsel to drape over trees and frames.',
				size: 16, spacing: 0.6, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 1.5,
				jitter: { light: 0.25 }, texture: { tip: `${P}-tinsel` }
			}),
			brush({
				pack: P, slug: 'spring-petals', name: 'Spring petals',
				description: 'Blossom petals floating on a spring breeze.',
				size: 8, spacing: 0.5, scatter: 2.8, spin: true, sizeRandom: 0.6,
				jitter: { light: 0.25, sat: 0.2 }, texture: { tip: `${P}-petal` }
			})
		]
	}
];
