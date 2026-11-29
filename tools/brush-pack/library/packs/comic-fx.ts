/**
 * Comic effects: bursts, explosions, impact stars, focus and speed lines, sweat drops,
 * anger marks, swooshes, sparkles and dust puffs to stamp, with speed streaks, shock
 * lines and burst edges to draw. Shapes only, no lettering; all drawn here from maths.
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
	place,
	polygon,
	regular,
	ring,
	rng,
	segDist,
	taper,
	turn,
	type Inside
} from '../raster.ts';

const P = 'comic-fx';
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
	name: `Comic FX: ${name}`,
	kind: 'tip',
	size: 128,
	draw: () => drawShape(shape, 128, ss)
});

const mod = (a: number, p: number) => ((a % p) + p) % p;
/** a repeating border cell (x in −0.5…0.5) laid twice across a line tip */
const repeat =
	(cell: Inside): Inside =>
	(u, v) =>
		cell(mod(u + 0.5, 1) - 0.5, v);

/** an uneven spiky burst: `n` spikes between radius `inner` and `outer`, seeded */
function burstPts(n: number, outer: number, inner: number, seed: number, jit = 0.25): Pt[] {
	const r = rng(seed);
	return Array.from({ length: 2 * n }, (_, i) => {
		const a = (i * Math.PI) / n + (r() - 0.5) * (Math.PI / n) * 0.5;
		const rr = i % 2 ? inner * (1 - jit * 0.5 + r() * jit * 0.5) : outer * (1 - jit + r() * jit);
		return [Math.cos(a) * rr, Math.sin(a) * rr];
	});
}
const scale = (pts: Pt[], k: number) => pts.map(([x, y]) => [x * k, y * k]);

/** a four-pointed glint at (cx, cy), radius r */
const glint =
	(cx: number, cy: number, r: number, k = 0.45): Inside =>
	(u, v) =>
		Math.abs((u - cx) / r) ** k + Math.abs((v - cy) / r) ** k < 1;

/** a drop pointing up at (cx, cy), size s */
const drop =
	(cx: number, cy: number, s: number): Inside =>
	(u, v) => {
		const [x, y] = [(u - cx) / s, (v - cy) / s];
		if (Math.hypot(x, y - 0.3) < 0.55) return true;
		if (y < -0.9 || y > 0.3) return false;
		return Math.abs(x) < 0.55 * ((y + 0.9) / 1.2) ** 1.5;
	};

// ---- bursts and explosions ----

const B1 = burstPts(13, 0.95, 0.5, 3);
const actionBurst = polygon(B1);
const B2 = burstPts(16, 0.95, 0.62, 8, 0.2);
const burstOutline = any(minus(polygon(B2), polygon(scale(B2, 0.84))), polygon(scale(burstPts(10, 0.95, 0.5, 12), 0.55)));
const explosion = (() => {
	const r = rng(17);
	const puffs: Inside[] = [];
	for (let i = 0; i < 11; i++) {
		const a = r() * Math.PI * 2;
		const d = 0.25 + r() * 0.35;
		puffs.push(disc(Math.cos(a) * d, Math.sin(a) * d * 0.85 + 0.05, 0.2 + r() * 0.12));
	}
	const spikes = burstPts(9, 0.95, 0.4, 21, 0.3);
	const holes = [disc(-0.15, -0.1, 0.07), disc(0.2, 0.15, 0.06), disc(0.05, -0.32, 0.05), disc(-0.3, 0.28, 0.05)];
	return minus(any(...puffs, polygon(spikes), disc(0, 0.05, 0.4)), ...holes);
})();
const powStar = minus(regular(22, 0.95, 0.72), ring(0, 0, 0.58, 0.05), disc(0, 0, 0.42));
const impactStar = any(
	place(turn(regular(5, 1, 0.45), 0.25), 0.6, 0.22, -0.18),
	(u, v) => [[-0.25, 0.25, 0.5], [-0.05, 0.45, 0.45], [-0.45, 0.05, 0.4]].some(([x, y, l]) => segDist(u, v, x, y, x - l * 0.7, y + l * 0.7) < 0.035)
);
const hitSpark = any(
	glint(0, 0, 0.42, 0.5),
	around(8, (u, v) => segDist(u, v, 0, -0.55, 0, -0.9) < 0.04, 0),
	around(8, (u, v) => segDist(u, v, 0, -0.55, 0, -0.7) < 0.03, Math.PI / 8)
);

// ---- lines and marks ----

const focusRays = (() => {
	const r = rng(31);
	const n = 44;
	const rays = Array.from({ length: n }, (_, i) => ({
		a: (i / n) * Math.PI * 2 + (r() - 0.5) * 0.08,
		r0: 0.38 + r() * 0.3,
		w: 0.035 + r() * 0.03
	}));
	return (u: number, v: number) => {
		const d = Math.hypot(u, v);
		if (d > 0.95 || d < 0.38) return false;
		const a = Math.atan2(v, u);
		for (const ray of rays) {
			if (d < ray.r0) continue;
			const da = Math.abs(mod(a - ray.a + Math.PI, 2 * Math.PI) - Math.PI);
			if (da * d < ray.w * ((d - ray.r0) / (0.95 - ray.r0))) return true;
		}
		return false;
	};
})();
const speedLines = (() => {
	const r = rng(41);
	const lines: Pt[] = [];
	// parallel lines running nearly the full width, with uneven gaps between them
	// (a band of rows, not a full disc, so the stamp doesn't read as a hatched ball)
	let v = -0.52;
	while (v < 0.52) {
		const half = Math.sqrt(Math.max(0, 0.86 - v * v));
		const u1 = Math.min(half * 0.97, 0.6 + r() * 0.2);
		const u0 = -Math.min(half * 0.97, 0.55 + r() * 0.3);
		lines.push([u0, u1, v, 0.014 + r() * 0.02]);
		v += 0.07 + r() * 0.14;
	}
	return (u: number, v: number) =>
		lines.some(([u0, u1, y, w]) => u > u0 && u < u1 && Math.abs(v - y) < w * ((u - u0) / (u1 - u0)) ** 0.5);
})();
const sweatDrop = turn(
	any(minus(drop(0, 0.08, 1.0), drop(0, 0.11, 0.78)), (u, v) => segDist(u, v, 0.2, 0.3, 0.24, 0.5) < 0.04),
	0.35
);
const sweatDrops = any(
	...[-2.4, -1.57, -0.74].map((phi, i) => {
		const d = 0.85;
		return place(turn(drop(0, 0, 1), phi + Math.PI / 2), i === 1 ? 0.34 : 0.28, Math.cos(phi) * d, 0.62 + Math.sin(phi) * d);
	}),
	...[-2.0, -1.15].map((phi) => (u: number, v: number) => segDist(u, v, Math.cos(phi) * 0.5, 0.62 + Math.sin(phi) * 0.5, Math.cos(phi) * 0.75, 0.62 + Math.sin(phi) * 0.75) < 0.03)
);
const angerMark = (() => {
	const piece = (sx: number, sy: number): Inside => (u, v) => {
		if (sx * u < 0.07 || sy * v < 0.07) return false;
		const d = Math.hypot(u - sx * 0.78, v - sy * 0.78);
		return d < 0.66 && d > 0.44 && Math.hypot(u, v) < 0.9;
	};
	return any(piece(1, 1), piece(-1, 1), piece(1, -1), piece(-1, -1));
})();
const surpriseMarks = any(
	...[-2.15, -1.57, -0.99].map((a) => taper([[Math.cos(a) * 0.38, Math.sin(a) * 0.38 + 0.4], [Math.cos(a) * 0.95, Math.sin(a) * 0.95 + 0.4]], 0.025, 0.08))
);
const confusion = (() => {
	const pts: Pt[] = [];
	for (let t = 0; t < Math.PI * 4.5; t += 0.1) {
		const r = 0.05 + 0.055 * t;
		pts.push([Math.cos(t) * r, Math.sin(t) * r * 0.85]);
	}
	return swell(pts, pts.map((_, i) => 0.02 + 0.03 * (i / pts.length)));
})();
const swoosh = any(
	minus(ellipse(0, 0.1, 0.9, 0.62, -0.25), ellipse(0.12, 0.0, 0.84, 0.52, -0.25), (u, v) => u > 0.55 || v < -0.45),
	minus(ellipse(0, 0.1, 0.72, 0.44, -0.25), ellipse(0.08, 0.04, 0.7, 0.4, -0.25), (u, v) => u > 0.35 || v < -0.3),
	minus(ellipse(0, 0.1, 0.56, 0.3, -0.25), ellipse(0.05, 0.06, 0.55, 0.27, -0.25), (u, v) => u > 0.2 || v < -0.2)
);
const kira = any(glint(0, 0, 0.95, 0.38), turn(glint(0, 0, 0.5, 0.42), Math.PI / 4), disc(0, 0, 0.1));
const kiraCluster = any(
	place(kira, 0.62, -0.22, 0.12),
	place(kira, 0.32, 0.52, -0.5),
	place(kira, 0.22, 0.55, 0.52),
	disc(-0.65, -0.55, 0.04),
	disc(0.15, -0.72, 0.03),
	disc(0.1, 0.78, 0.035)
);

// ---- dust, steam and splash ----

function cloudOutline(blobs: number[][], w: number): Inside {
	const outer = any(...blobs.map(([x, y, r]) => disc(x, y, r)));
	const inner = any(...blobs.map(([x, y, r]) => disc(x, y, r - w)));
	return minus(outer, inner);
}
const dustPuff = any(
	cloudOutline([[-0.38, 0.18, 0.32], [0.0, -0.05, 0.42], [0.4, 0.15, 0.32], [0.05, 0.32, 0.32], [-0.6, 0.42, 0.18], [0.62, 0.42, 0.17]], 0.07),
	ring(-0.7, -0.4, 0.12, 0.05),
	ring(0.72, -0.35, 0.09, 0.045),
	disc(0.0, -0.65, 0.06)
);
const dustTrail = any(
	cloudOutline([[-0.48, 0.12, 0.36], [-0.3, -0.12, 0.3], [-0.6, -0.05, 0.25]], 0.07),
	cloudOutline([[0.1, 0.12, 0.25], [0.22, -0.02, 0.2]], 0.06),
	cloudOutline([[0.55, 0.12, 0.17], [0.64, 0.02, 0.13]], 0.05),
	ring(0.86, 0.15, 0.07, 0.04)
);
const shockZigzags = around(
	5,
	(u, v) => {
		const pts = [[0, -0.42], [0.08, -0.55], [-0.08, -0.68], [0.08, -0.81], [0, -0.92]];
		for (let i = 1; i < pts.length; i++) if (segDist(u, v, pts[i - 1][0], pts[i - 1][1], pts[i][0], pts[i][1]) < 0.035) return true;
		return false;
	},
	0.3
);
const lightning = polygon([[0.12, -0.95], [-0.42, 0.08], [-0.05, 0.08], [-0.25, 0.95], [0.45, -0.18], [0.06, -0.18], [0.38, -0.95]]);
const dizzyStars = any(
	minus(ellipse(0, 0.1, 0.85, 0.32, -0.12), ellipse(0, 0.1, 0.8, 0.28, -0.12), place(regular(5, 1, 0.45), 0.36, -0.55, 0.14), place(regular(5, 1, 0.45), 0.3, 0.5, -0.02)),
	place(regular(5, 1, 0.45), 0.26, -0.55, 0.14),
	place(regular(5, 1, 0.45), 0.22, 0.5, -0.02),
	place(regular(5, 1, 0.45), 0.18, 0.05, 0.4)
);
const shakeMarks = (u: number, v: number) => {
	const a = Math.atan2(v, Math.abs(u));
	if (Math.abs(a) > 0.55) return false;
	const d = Math.hypot(u, v);
	return Math.abs(d - 0.62) < 0.045 || Math.abs(d - 0.84) < 0.045;
};
const steamPuffs = any(
	place(cloudOutline([[0, 0, 0.42], [0.3, -0.25, 0.3], [-0.3, -0.2, 0.28], [0.05, -0.42, 0.25]], 0.1), 1, -0.25, 0.35),
	// a small three-lobed puff, drawn as an outline like the big one
	place(cloudOutline([[-0.3, 0.02, 0.22], [0, -0.12, 0.27], [0.3, 0.02, 0.22]], 0.09), 0.85, 0.5, -0.45)
);
// a splash: an uneven puddle, jets flung outward at different slants, and drops flying
// clear of their jets
const splash = any(
	minus(
		any(ellipse(-0.08, 0.6, 0.62, 0.17, 0.05), ellipse(0.38, 0.64, 0.4, 0.13, -0.1), disc(-0.62, 0.66, 0.08)),
		ellipse(-0.02, 0.55, 0.42, 0.08, 0.05)
	),
	...[-0.5, -0.22, 0.05, 0.3, 0.55].map((x, i) => {
		const h = [0.38, 0.62, 0.5, 0.66, 0.34][i];
		const lean = x * 0.9 + [0.05, -0.04, 0.12, 0.02, 0.08][i];
		const top: Pt = [x + lean * h, 0.52 - h];
		const gap = [0.12, 0.16, 0.1, 0.18, 0.14][i];
		const n = Math.hypot(lean * h, h);
		const dir = [(lean * h) / n, -h / n];
		return any(
			taper([[x * 0.8, 0.55], top], 0.07, 0.02),
			disc(top[0] + dir[0] * gap, top[1] + dir[1] * gap, [0.05, 0.065, 0.045, 0.06, 0.04][i])
		);
	}),
	disc(-0.78, -0.05, 0.035),
	disc(0.8, 0.1, 0.03)
);

// ---- scatter and line tips ----

const puffTip = any(disc(-0.35, 0.15, 0.45), disc(0.1, -0.15, 0.55), disc(0.42, 0.2, 0.42), disc(0, 0.32, 0.45));
const shard = polygon([[-0.8, 0.3], [-0.1, -0.85], [0.75, -0.2], [0.3, 0.7]]);
// a hollow, round-cornered five-point cartoon star (not the sparkles' four-point glint)
const star4 = minus(regular(5, 0.9, 0.5), place(regular(5, 0.9, 0.5), 0.5, 0, 0.04));
const speck = taper([[-0.9, 0], [0.88, 0]], 0.03, 0.2);
const motionTrail = any(...[-0.42, 0, 0.42].map((y) => (u: number, v: number) => Math.abs(v - y) < 0.07 && Math.abs(u) <= 1));
const shockLine = repeat((x, v) => segDist(x, v, -0.5, 0, -0.25, -0.4) < 0.07 || segDist(x, v, -0.25, -0.4, 0.25, 0.4) < 0.07 || segDist(x, v, 0.25, 0.4, 0.5, 0) < 0.07);
const burstEdge = repeat((x, v) => {
	if (Math.abs(v) < 0.08) return true;
	const t = Math.abs(x) / 0.5;
	return v < 0 ? -v < 0.08 + 0.72 * Math.max(0, 1 - t * 2.2) : false;
});
const puffEdge = repeat((x, v) => v < 0.25 && Math.abs(Math.hypot(x, v - 0.25) - 0.46) < 0.07);

/** horizontal streaks of random lengths, 8 px apart, tiling a 256 tile */
const speedGrain = () => {
	const rows = Array.from({ length: 32 }, (_, i) => {
		const r = rng(100 + i);
		return Array.from({ length: 3 }, () => [r() * 256, 40 + r() * 110]);
	});
	return drawField((x, y) => {
		const row = Math.floor(y / 8) % rows.length;
		const fy = y - Math.floor(y / 8) * 8;
		if (fy > 2.5) return 0;
		for (const [s, len] of rows[row]) {
			const d = mod(x - s, 256);
			if (d < len) return Math.min(1, (d / len) * 3) * (fy < 2 ? 1 : 0.5);
		}
		return 0;
	}, 256);
};

const STAMPS: [string, string, Inside | (() => Uint8Array)][] = [
	['action-burst', 'Action burst stamp', actionBurst],
	['burst-outline', 'Double burst stamp', burstOutline],
	['explosion', 'Explosion stamp', explosion],
	['spiky-star', 'Spiky ring burst stamp', powStar],
	['impact-star', 'Impact star stamp', impactStar],
	['hit-spark', 'Hit spark stamp', hitSpark],
	['focus-lines', 'Focus lines stamp', focusRays],
	['speed-lines', 'Speed lines stamp', speedLines],
	['sweat-drop', 'Sweat drop stamp', sweatDrop],
	['sweat-drops', 'Flying sweat stamp', sweatDrops],
	['anger-mark', 'Anger mark stamp', angerMark],
	['surprise-marks', 'Surprise marks stamp', surpriseMarks],
	['confusion', 'Confusion swirl stamp', confusion],
	['swoosh', 'Motion swoosh stamp', swoosh],
	['kira', 'Twinkle sparkle stamp', kira],
	['kira-cluster', 'Sparkle cluster stamp', kiraCluster],
	['dust-puff', 'Dust puff stamp', dustPuff],
	['dust-trail', 'Dust trail stamp', dustTrail],
	['shock-zigzags', 'Shock zigzags stamp', shockZigzags],
	['lightning', 'Comic zap bolt stamp', lightning],
	['dizzy-stars', 'Dizzy stars stamp', dizzyStars],
	['shake-marks', 'Shake marks stamp', shakeMarks],
	['steam-puffs', 'Steam puffs stamp', steamPuffs],
	['splash', 'Comic splash stamp', splash]
];

const textures: TextureDef[] = [
	...STAMPS.map(([slug, name, s]) => tip(slug, name.replace(/ stamp$/, ''), s as Inside, 2)),
	tip('puff', 'Puff', puffTip),
	tip('shard', 'Shard', shard),
	tip('star4', 'Hollow cartoon star', star4),
	tip('speck', 'Speed speck', speck),
	tip('motion-trail', 'Motion trail', motionTrail),
	tip('shock-line', 'Shock line', shockLine),
	tip('burst-edge', 'Burst edge', burstEdge),
	tip('puff-edge', 'Puff edge', puffEdge),
	{ id: `${P}-speed-grain`, name: 'Comic FX: Speed streaks', kind: 'grain', size: 256, draw: speedGrain }
];

const lineBrush = (slug: string, name: string, description: string, tipId: string, size: number, spacing = 1) =>
	brush({ pack: P, slug, name, description, size, spacing, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 1.5, texture: { tip: `${P}-${tipId}` } });

/** a stamp brush ("a"/"an" right in its description) */
const stampBrush = (slug: string, name: string) => {
	const b = stamp(P, slug, name, `${P}-${slug}`);
	b.description = b.description.replace(/^Tap to put down a ([aeiou])/i, 'Tap to put down an $1');
	return b;
};

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Comic effects',
		description: 'Bursts, explosions, impact stars, speed lines, sweat drops, anger marks, sparkles and dust puffs: comic emphasis without words.',
		textures,
		brushes: [
			...STAMPS.map(([slug, name]) => stampBrush(slug, name)),
			brush({
				pack: P, slug: 'sparkle-scatter', name: 'Twinkle sparkles',
				description: 'Sharp sparkles of every size, for shine, magic and cute moments.',
				size: 10, spacing: 0.35, scatter: 2.5, sizeRandom: 0.9,
				texture: { tip: `${P}-kira` }
			}),
			brush({
				pack: P, slug: 'dust-scatter', name: 'Dust kick-up',
				description: 'Little puffs of dust thrown up by running feet and skids.',
				size: 10, spacing: 0.45, scatter: 1.8, spin: true, sizeRandom: 0.8,
				opacity: 0.85, jitter: { light: 0.2 }, texture: { tip: `${P}-puff` }
			}),
			brush({
				pack: P, slug: 'debris', name: 'Flying debris',
				description: 'Sharp shards and chips flung out from a crash or a blast.',
				size: 7, spacing: 0.45, scatter: 3.2, spin: true, sizeRandom: 0.8,
				texture: { tip: `${P}-shard` }
			}),
			brush({
				pack: P, slug: 'star-scatter', name: 'Seeing stars',
				description: 'Hollow cartoon stars tumbling round a bump on the head.',
				size: 8, spacing: 0.5, scatter: 1.4, spin: true, sizeRandom: 0.4,
				texture: { tip: `${P}-star4` }
			}),
			brush({
				pack: P, slug: 'speed-specks', name: 'Speed specks',
				description: 'Short tapered dashes streaming along the line of movement.',
				size: 14, spacing: 0.9, scatter: 1.4, sizeRandom: 0.5, hardness: 1, follow: true, followFull: true, angle: 0,
				texture: { tip: `${P}-speck` }
			}),
			brush({
				pack: P, slug: 'speed-streak', name: 'Speed streak',
				description: 'A single long, motion-blurred streak that fades and tapers at both ends of a quick stroke.',
				size: 4, sizePressure: 1, opacity: 0.85, opacityPressure: 0.8, spacing: 4, hardness: 0.25, smoothing: 2.2
			}),
			lineBrush('motion-trail', 'Motion trail line', 'Three parallel trail lines that follow a moving thing.', 'motion-trail', 12, 2),
			lineBrush('shock-line', 'Shock zigzag line', 'A sharp electric zigzag for shocks, buzzes and jolts.', 'shock-line', 9),
			lineBrush('burst-edge', 'Burst edge line', 'Spikes along one side of the line: draw your own burst outlines.', 'burst-edge', 12),
			lineBrush('puff-edge', 'Puff edge line', 'Round puffs along the line: draw your own dust and smoke clouds.', 'puff-edge', 12),
			brush({
				pack: P, slug: 'speed-fill', name: 'Speed line fill',
				description: 'Fill a background with horizontal speed lines in one go.',
				size: 30, spacing: 2, hardness: 0.7,
				texture: { grain: `${P}-speed-grain`, grainScale: 1, grainStrength: 1 }
			})
		]
	}
];
