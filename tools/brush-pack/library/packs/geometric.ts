/**
 * Geometric: polygons, rings, crosses, arrows, isometric cubes, spirals and Memphis
 * squiggles to stamp; zigzag, wave, dash and chain lines; scattered shapes; and pattern
 * fills (checks, stripes, grids, dots) that tile. Every picture is drawn here from maths.
 */
import { brush, stamp, type PackDef, type TextureDef } from '../recipes.ts';
import {
	any,
	disc,
	drawField,
	drawShape,
	inPoly,
	minus,
	place,
	polygon,
	rect,
	regular,
	ring,
	segDist,
	turn,
	type Inside
} from '../raster.ts';

const P = 'geometric';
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

/** a tiling grain: `f(x, y)` → 0–1 over a 256 tile, 2×2 samples a pixel */
const tile = (f: (x: number, y: number) => number) => () =>
	drawField((x, y) => (f(x + 0.25, y + 0.25) + f(x + 0.75, y + 0.25) + f(x + 0.25, y + 0.75) + f(x + 0.75, y + 0.75)) / 4, 256);

const mod = (a: number, p: number) => ((a % p) + p) % p;

const tip = (slug: string, name: string, shape: Inside, ss = 3): TextureDef => ({
	id: `${P}-${slug}`,
	name: `Geometric: ${name}`,
	kind: 'tip',
	size: 128,
	draw: () => drawShape(shape, 128, ss)
});

// ---- polygons and outlines ----

const hexOutline = minus(regular(6, 0.92, 1, 0), regular(6, 0.74, 1, 0));
const pentagon = minus(place(regular(5, 0.95), 1, 0, 0.06), place(ringOf(regular(5, 0.66), regular(5, 0.58)), 1, 0, 0.06));
function ringOf(outer: Inside, inner: Inside): Inside {
	return (u, v) => outer(u, v) && !inner(u, v);
}
const octagonDouble = any(
	ringOf(regular(8, 0.94, 1, Math.PI / 8), regular(8, 0.84, 1, Math.PI / 8)),
	ringOf(regular(8, 0.68, 1, Math.PI / 8), regular(8, 0.56, 1, Math.PI / 8))
);
const triOutline = place(ringOf(regular(3, 0.98), regular(3, 0.68)), 1, 0, 0.16);
/** a triangle cut into 16 little ones, the upright ones filled */
const triGrid: Inside = (u, v) => {
	const A = [0, -0.84];
	const B = [0.84, 0.62];
	const C = [-0.84, 0.62];
	const det = (B[1] - C[1]) * (A[0] - C[0]) + (C[0] - B[0]) * (A[1] - C[1]);
	const a = ((B[1] - C[1]) * (u - C[0]) + (C[0] - B[0]) * (v - C[1])) / det;
	const b = ((C[1] - A[1]) * (u - C[0]) + (A[0] - C[0]) * (v - C[1])) / det;
	const c = 1 - a - b;
	if (a < 0 || b < 0 || c < 0) return false;
	const n = 4;
	const [fa, fb, fc] = [a * n, b * n, c * n];
	const sum = Math.floor(fa) + Math.floor(fb) + Math.floor(fc);
	const g = 0.09;
	if (sum === n - 1) return fa % 1 > g && fb % 1 > g && fc % 1 > g;
	return false;
};
const honeycomb = (() => {
	const cells: Inside[] = [regular(6, 0.29, 1, -Math.PI / 2)];
	for (let k = 0; k < 6; k++) {
		const a = (k * Math.PI) / 3;
		const [x, y] = [Math.cos(a) * 0.58, Math.sin(a) * 0.58];
		const hex = place(regular(6, 0.29, 1, -Math.PI / 2), 1, x, y);
		cells.push(k % 2 ? hex : ringOf(hex, place(regular(6, 0.19, 1, -Math.PI / 2), 1, x, y)));
	}
	return any(...cells);
})();
const HX = [[0, -0.92], [0.8, -0.46], [0.8, 0.46], [0, 0.92], [-0.8, 0.46], [-0.8, -0.46]];
const isoCube = toned((u, v) => {
	const [T, UR, LR, B, LL, UL] = HX;
	const C = [0, 0];
	const edge = [[C, UL], [C, UR], [C, B]].some(([a, b]) => segDist(u, v, a[0], a[1], b[0], b[1]) < 0.025);
	if (edge) return 0;
	if (inPoly(u, v, [T, UR, C, UL])) return 0.3;
	if (inPoly(u, v, [UL, C, B, LL])) return 1;
	if (inPoly(u, v, [C, UR, LR, B])) return 0.62;
	return 0;
});
const wireCube = (() => {
	const [T, UR, LR, B, LL, UL] = HX;
	const C = [0, 0.0];
	const dashed = (a: Pt, b: Pt): Inside => {
		const segs: Inside[] = [];
		for (let i = 0; i < 6; i += 2) {
			const t0 = i / 6;
			const t1 = (i + 1) / 6;
			segs.push(line([[a[0] + (b[0] - a[0]) * t0, a[1] + (b[1] - a[1]) * t0], [a[0] + (b[0] - a[0]) * t1, a[1] + (b[1] - a[1]) * t1]], 0.025));
		}
		return any(...segs);
	};
	const back = [0, -0.0];
	return any(
		line(HX, 0.045, true),
		line([UL, [0, 0.0], UR], 0.04),
		line([[0, 0], B], 0.04),
		dashed([back[0], back[1] - 0.0] as Pt, T),
		dashed([back[0], back[1]] as Pt, LL),
		dashed([back[0], back[1]] as Pt, LR),
		disc(C[0], C[1], 0)
	);
})();
const smallCube = (cx: number, cy: number, s: number) => (u: number, v: number) => {
	const x = (u - cx) / s;
	const y = (v - cy) / s;
	const [T, UR, LR, B, LL, UL] = HX;
	const C = [0, 0];
	if ([[C, UL], [C, UR], [C, B]].some(([a, b]) => segDist(x, y, a[0], a[1], b[0], b[1]) < 0.06)) return 0;
	if (inPoly(x, y, [T, UR, C, UL])) return 0.3;
	if (inPoly(x, y, [UL, C, B, LL])) return 1;
	if (inPoly(x, y, [C, UR, LR, B])) return 0.62;
	return -1;
};
const cubeStack = toned((u, v) => {
	for (const c of [smallCube(0, -0.42, 0.46), smallCube(-0.37, 0.22, 0.46), smallCube(0.37, 0.22, 0.46)]) {
		const t = c(u, v);
		if (t >= 0) return t;
	}
	return 0;
}, 2);

// ---- spirals, rings and dots ----

const spiralPts: Pt[] = [];
for (let t = 0; t <= Math.PI * 6; t += 0.08) {
	const r = 0.04 + (0.84 * t) / (Math.PI * 6);
	spiralPts.push([Math.cos(t) * r, Math.sin(t) * r]);
}
const spiral = line(spiralPts, 0.05);
const squareSpiral = (() => {
	let [x, y] = [-0.66, 0.66];
	const pts: Pt[] = [[x, y]];
	const dirs = [[0, -1], [1, 0], [0, 1], [-1, 0]];
	const lens = [1.32, 1.32, 1.32];
	for (let l = 1.32 - 0.22; l > 0.15; l -= 0.22) lens.push(l, l);
	lens.forEach((l, k) => {
		x += dirs[k % 4][0] * l;
		y += dirs[k % 4][1] * l;
		pts.push([x, y]);
	});
	return line(pts, 0.055);
})();
const target = any(ring(0, 0, 0.92, 0.13), ring(0, 0, 0.66, 0.13), ring(0, 0, 0.4, 0.13), disc(0, 0, 0.14));
const phyllotaxis = (() => {
	const dots: Inside[] = [];
	const n = 110;
	for (let i = 1; i <= n; i++) {
		const r = 0.88 * Math.sqrt(i / n);
		const a = i * 2.39996;
		dots.push(disc(Math.cos(a) * r, Math.sin(a) * r, 0.025 + 0.035 * Math.sqrt(i / n)));
	}
	return any(...dots);
})();
const sunRays = any(
	around(12, (u, v) => v < -0.32 && v > -0.92 && Math.abs(u) < 0.02 + 0.13 * ((-v - 0.32) / 0.6)),
	disc(0, 0, 0.24)
);
const halftoneSquare = any(
	...[0, 1, 2, 3, 4].flatMap((j) =>
		[0, 1, 2, 3, 4].map((i) => {
			const [x, y] = [-0.6 + i * 0.3, -0.6 + j * 0.3];
			return disc(x, y, 0.04 + 0.022 * (i + j));
		})
	)
);

// ---- marks and arrows ----

/** a thin, square-ended × (the plus sign is the thick, rounded one) */
const crossX = any(rect(0, 0, 0.86, 0.065, Math.PI / 4), rect(0, 0, 0.86, 0.065, -Math.PI / 4));
const plusSign = any(line([[-0.72, 0], [0.72, 0]], 0.2), line([[0, -0.72], [0, 0.72]], 0.2));
const arrow = any(rect(-0.3, 0, 0.55, 0.14), polygon([[0.18, -0.5], [0.92, 0], [0.18, 0.5]]));
const doubleChevron = any(line([[-0.7, -0.55], [-0.15, 0], [-0.7, 0.55]], 0.12), line([[-0.05, -0.55], [0.5, 0], [-0.05, 0.55]], 0.12));
const circularArrow = any(
	(u, v) => {
		const a = Math.atan2(v, u);
		return ring(0, 0, 0.72, 0.18)(u, v) && !(a > -1.9 && a < -1.0);
	},
	polygon([[-0.1, -0.98], [-0.1, -0.3], [0.34, -0.64]].map(([x, y]) => [x - 0.08, y]))
);
const squiggle = turn(line(Array.from({ length: 41 }, (_, i) => {
	const u = -0.78 + (i / 40) * 1.56;
	return [u, 0.22 * Math.sin((u + 0.78) * Math.PI * 1.9)];
}), 0.1), -0.45);
const stripedHalf = any(
	(u, v) => v < 0.25 && disc(0, 0.25, 0.86)(u, v) && mod(v - 0.25, 0.15) > 0.055,
	disc(0.55, 0.58, 0.12),
	line([[-0.8, 0.5], [-0.15, 0.5]], 0.04)
);
const octagram = ringOf(regular(8, 0.95, 0.62, -Math.PI / 2), regular(8, 0.74, 0.62, -Math.PI / 2));
const diamond = any(ringOf(regular(4, 0.95), regular(4, 0.8)), regular(4, 0.5));
const quarters = any(
	(u, v) => u < -0.04 && v < -0.04 && u > -0.66 && v > -0.66 && Math.hypot(u + 0.66, v + 0.66) < 0.62,
	(u, v) => u > 0.04 && v < -0.04 && u < 0.66 && v > -0.66 && Math.hypot(u - 0.04, v + 0.04) < 0.62,
	(u, v) => u < -0.04 && v > 0.04 && u > -0.66 && v < 0.66 && !(Math.hypot(u + 0.04, v - 0.04) < 0.4),
	(u, v) => u > 0.04 && v > 0.04 && u < 0.66 && v < 0.66 && Math.hypot(u - 0.35, v - 0.35) < 0.31
);
const roundedSquare = (u: number, v: number) => {
	const d = (u / 0.84) ** 4 + (v / 0.84) ** 4;
	const e = (u / 0.66) ** 4 + (v / 0.66) ** 4;
	return d < 1 && (e > 1 || (u / 0.4) ** 4 + (v / 0.4) ** 4 < 1);
};

// ---- tips for lines and scatters ----

const zigzag = line([[-1, 0], [-0.5, -0.42], [0.5, 0.42], [1, 0]], 0.07);
const wave = line(Array.from({ length: 33 }, (_, i) => {
	const u = -1 + i / 16;
	return [u, -0.38 * Math.sin(Math.PI * u)];
}), 0.07);
const chevronTip = line([[-0.28, -0.5], [0.22, 0], [-0.28, 0.5]], 0.1);
const dash = line([[-0.55, 0], [0.55, 0]], 0.15);
const squareChain = any(ringOf(rect(0, 0, 0.42, 0.42), rect(0, 0, 0.3, 0.3)), rect(-0.7, 0, 0.3, 0.05), rect(0.7, 0, 0.3, 0.05));
const sawtooth = any(rect(0, 0.04, 1, 0.06), polygon([[-1, 0], [-0.5, -0.6], [0, 0], [0.5, -0.6], [1, 0]]));
const ladder = any(rect(0, -0.32, 1, 0.06), rect(0, 0.32, 1, 0.06), rect(-0.5, 0, 0.05, 0.36), rect(0.5, 0, 0.05, 0.36));
const dotDash = any(line([[-0.75, 0], [-0.05, 0]], 0.13), disc(0.5, 0, 0.15));
const triTip = place(regular(3, 0.98), 1, 0, 0.15);
const ringTip = ring(0, 0, 0.9, 0.28);
const plusTip = any(rect(0, 0, 0.85, 0.24), rect(0, 0, 0.24, 0.85));
const squiggleTip = line(Array.from({ length: 33 }, (_, i) => {
	const u = -0.85 + (i / 32) * 1.7;
	return [u, 0.3 * Math.sin((u + 0.85) * Math.PI * 1.5)];
}), 0.13);

// ---- pattern grains (256 px tiles) ----

const checker = tile((x, y) => ((Math.floor(x / 32) + Math.floor(y / 32)) % 2 ? 1 : 0));
const stripes = tile((x, y) => (mod(x + y, 32) < 14 ? 1 : 0));
const grid = tile((x, y) => (mod(x, 32) < 5 || mod(y, 32) < 5 ? 1 : 0));
const polka = tile((x, y) => {
	const d1 = Math.hypot(mod(x, 32) - 16, mod(y, 32) - 16);
	const d2 = Math.hypot(mod(x + 16, 32) - 16, mod(y + 16, 32) - 16);
	return Math.min(d1, d2) < 6 ? 1 : 0;
});
const chevronGrain = tile((x, y) => (mod(y + Math.abs(mod(x, 32) - 16), 32) < 12 ? 1 : 0));
const triGrain = tile((x, y) => {
	// rows of upright triangles, 32 wide and 32 tall, every other row shifted
	const row = Math.floor(y / 32);
	const fx = mod(x + (row % 2 ? 16 : 0), 32);
	const fy = mod(y, 32);
	return Math.abs(fx - 16) < (fy * 0.5) - 1 && fy > 3 ? 1 : 0;
});

const STAMPS: [string, string, Inside | (() => Uint8Array)][] = [
	['hexagon', 'Hexagon outline stamp', hexOutline],
	['pentagon', 'Inset pentagon stamp', pentagon],
	['octagon', 'Double octagon stamp', octagonDouble],
	['triangle', 'Triangle outline stamp', triOutline],
	['triangle-grid', 'Triangle grid stamp', triGrid],
	['honeycomb', 'Honeycomb stamp', honeycomb],
	['iso-cube', 'Shaded cube stamp', isoCube],
	['wire-cube', 'Wireframe cube stamp', wireCube],
	['cube-stack', 'Cube stack stamp', cubeStack],
	['spiral', 'Spiral stamp', spiral],
	['square-spiral', 'Square spiral stamp', squareSpiral],
	['target', 'Target rings stamp', target],
	['phyllotaxis', 'Seed spiral dots stamp', phyllotaxis],
	['sun-rays', 'Sun rays stamp', sunRays],
	['halftone-square', 'Halftone square stamp', halftoneSquare],
	['cross', 'Thin cross stamp', crossX],
	['plus', 'Plus sign stamp', plusSign],
	['arrow', 'Block arrow stamp', arrow],
	['double-chevron', 'Double chevron stamp', doubleChevron],
	['circular-arrow', 'Circle arrow stamp', circularArrow],
	['squiggle', 'Memphis squiggle stamp', squiggle],
	['striped-half', 'Striped half circle stamp', stripedHalf],
	['octagram', 'Eight-point star stamp', octagram],
	['diamond', 'Diamond outline stamp', diamond],
	['quarters', 'Quarter circles stamp', quarters],
	['rounded-square', 'Rounded square stamp', roundedSquare]
];

const textures: TextureDef[] = [
	...STAMPS.map(([slug, name, s]) =>
		s.length === 0
			? { id: `${P}-${slug}`, name: `Geometric: ${name.replace(/ stamp$/, '')}`, kind: 'tip' as const, size: 128, draw: s as () => Uint8Array }
			: tip(slug, name.replace(/ stamp$/, ''), s as Inside, 2)
	),
	tip('zigzag', 'Zigzag', zigzag),
	tip('wave', 'Wave', wave),
	tip('chevron', 'Chevron', chevronTip),
	tip('dash', 'Dash', dash),
	tip('square-chain', 'Square link', squareChain),
	tip('sawtooth', 'Sawtooth', sawtooth),
	tip('ladder', 'Ladder', ladder),
	tip('dot-dash', 'Dot and dash', dotDash),
	tip('tri', 'Triangle', triTip),
	tip('ring', 'Ring', ringTip),
	tip('plus-tip', 'Plus', plusTip),
	tip('squiggle-tip', 'Squiggle', squiggleTip),
	{ id: `${P}-checker`, name: 'Geometric: Checks', kind: 'grain', size: 256, draw: checker },
	{ id: `${P}-stripes`, name: 'Geometric: Stripes', kind: 'grain', size: 256, draw: stripes },
	{ id: `${P}-grid`, name: 'Geometric: Grid', kind: 'grain', size: 256, draw: grid },
	{ id: `${P}-polka`, name: 'Geometric: Polka dots', kind: 'grain', size: 256, draw: polka },
	{ id: `${P}-chevron-grain`, name: 'Geometric: Chevrons', kind: 'grain', size: 256, draw: chevronGrain },
	{ id: `${P}-tri-grain`, name: 'Geometric: Triangle rows', kind: 'grain', size: 256, draw: triGrain }
];

const lineBrush = (slug: string, name: string, description: string, tipId: string, size: number, spacing = 0.5) =>
	brush({ pack: P, slug, name, description, size, spacing, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 1.5, texture: { tip: `${P}-${tipId}` } });
const fillBrush = (slug: string, name: string, description: string, grain: string) =>
	brush({ pack: P, slug, name, description, size: 26, spacing: 2, hardness: 0.75, texture: { grain: `${P}-${grain}`, grainScale: 0.5, grainStrength: 1 } });

/** stamps whose names don't fit "Tap to put down a …" */
const DESCRIPTIONS: Record<string, string> = {
	target: 'Tap to put down a target of rings inside rings; press and drag to make it bigger and turn it.',
	phyllotaxis: 'Tap to put down a sunflower-style spiral of dots; press and drag to make it bigger and turn it.',
	'sun-rays': 'Tap to put down a little sun with rays all round; press and drag to make it bigger and turn it.',
	quarters: 'Tap to put down a square of four quarter-circle tiles; press and drag to make it bigger and turn it.',
	squiggle: 'Tap to put down a bold Memphis-style squiggle; press and drag to make it bigger and turn it.'
};

/** a stamp brush ("a"/"an" right in its description) */
const stampBrush = (slug: string, name: string) => {
	const b = stamp(P, slug, name, `${P}-${slug}`, 24, DESCRIPTIONS[slug]);
	b.description = b.description.replace(/^Tap to put down a ([aeiou])/i, 'Tap to put down an $1');
	return b;
};

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Geometric',
		description: 'Polygons, cubes, spirals, arrows and Memphis squiggles, with zigzag and dash lines and tiling pattern fills.',
		textures,
		brushes: [
			...STAMPS.map(([slug, name]) => stampBrush(slug, name)),
			lineBrush('zigzag', 'Sharp zigzag line', 'A crisp, even zigzag that follows your stroke.', 'zigzag', 10),
			lineBrush('wave', 'Smooth wave line', 'An even, rolling wave along your stroke.', 'wave', 10),
			lineBrush('chevron-line', 'Chevron line', 'A row of arrowheads pointing along the line.', 'chevron', 9),
			lineBrush('dash-line', 'Rounded dash line', 'Bold dashes with round ends, evenly spaced.', 'dash', 6),
			brush({
				pack: P, slug: 'dot-trail', name: 'Even dot trail',
				description: 'Round dots spaced evenly along the line, all the same size.',
				size: 5, spacing: 0.32, hardness: 1, smoothing: 1.5
			}),
			lineBrush('square-chain', 'Square chain line', 'Little square links joined into a chain.', 'square-chain', 10),
			lineBrush('sawtooth', 'Sawtooth line', 'A row of sharp triangle teeth on a base line.', 'sawtooth', 10),
			lineBrush('ladder', 'Ladder line', 'Two rails with rungs between, like a ladder or a track.', 'ladder', 10, 1),
			lineBrush('dot-dash', 'Dot-dash line', 'Dashes and dots taking turns, as on a map.', 'dot-dash', 7),
			brush({
				pack: P, slug: 'triangle-confetti', name: 'Triangle confetti',
				description: 'Little triangles scattered and turned, in shifting colours.',
				size: 8, spacing: 0.5, scatter: 3, spin: true, sizeRandom: 0.5,
				jitter: { hue: 1, light: 0.15 }, texture: { tip: `${P}-tri` }
			}),
			brush({
				pack: P, slug: 'squiggle-scatter', name: 'Memphis squiggles',
				description: 'Bold little squiggles tossed about, for playful Memphis-style backgrounds.',
				size: 12, spacing: 0.4, scatter: 2.5, spin: true, sizeRandom: 0.4,
				texture: { tip: `${P}-squiggle-tip` }
			}),
			brush({
				pack: P, slug: 'ring-scatter', name: 'Scattered rings',
				description: 'Open circles of different sizes scattered along the stroke.',
				size: 10, spacing: 0.5, scatter: 2.5, sizeRandom: 0.8,
				texture: { tip: `${P}-ring` }
			}),
			brush({
				pack: P, slug: 'plus-scatter', name: 'Scattered plus signs',
				description: 'Small plus signs sprinkled about, slightly turned.',
				size: 7, spacing: 0.5, scatter: 3, spin: true, sizeRandom: 0.5,
				set: { elliptical_dab_angle: [0, { random: [[0, -25], [1, 25]] }] },
				texture: { tip: `${P}-plus-tip` }
			}),
			fillBrush('checker-fill', 'Checkerboard fill', 'Paint in a pattern of squares, like a chessboard.', 'checker'),
			fillBrush('stripe-fill', 'Diagonal stripe fill', 'Paint in even diagonal stripes.', 'stripes'),
			fillBrush('grid-fill', 'Grid fill', 'Paint in a square grid of thin lines, like graph paper.', 'grid'),
			fillBrush('polka-fill', 'Polka dot fill', 'Paint in neat rows of polka dots.', 'polka'),
			fillBrush('chevron-fill', 'Chevron fill', 'Paint in zigzag chevron stripes.', 'chevron-grain'),
			fillBrush('triangle-fill', 'Triangle rows fill', 'Paint in rows of little triangles.', 'tri-grain')
		]
	}
];
