/**
 * Trees and foliage: tree stamps, foliage clumps, grass and reeds, forest edges and bark.
 * Every picture is drawn from maths below.
 */
import { brush, type BrushDef, type PackDef, type TextureDef } from '../recipes.ts';
import {
	any,
	clamp01,
	curve,
	disc,
	drawField,
	drawShape,
	ellipse,
	minus,
	polar,
	polygon,
	polyline,
	rect,
	regular,
	ring,
	rng,
	segDist,
	smooth,
	taper,
	turn,
	type Inside
} from '../raster.ts';
import { fbm, levels, value, white, worley } from '../noise.ts';

const P = 'trees-foliage';
type Pt = number[];
const PI = Math.PI;

// ---- picture helpers ----

const TEX: TextureDef[] = [];
const tipPic = (slug: string, name: string, f: Inside, ss = 3) => {
	TEX.push({ id: `${P}-${slug}`, name: `Trees ${name}`, kind: 'tip', size: 128, draw: () => drawShape(f, 128, ss) });
	return `${P}-${slug}`;
};
const grainPic = (slug: string, name: string, f: (x: number, y: number) => number, size = 128) => {
	TEX.push({ id: `${P}-${slug}`, name: `Trees ${name}`, kind: 'grain', size, draw: () => drawField(f, size) });
	return `${P}-${slug}`;
};
/** a stamp brush with its own picture */
const st = (slug: string, name: string, description: string, f: Inside, size = 24, ss = 3): BrushDef =>
	brush({
		pack: P,
		slug,
		name,
		description,
		size,
		hardness: 1,
		texture: { tip: tipPic(slug, name.replace(/ stamp$/, ''), f, ss), stamp: true }
	});

/** a local frame along a→b: f(x, s, L), x from 0 to L along it, s across */
const along =
	(a: Pt, b: Pt, f: (x: number, s: number, L: number) => boolean): Inside =>
	(u, v) => {
		const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
		const L = Math.hypot(dx, dy);
		const [ux, uy] = [dx / L, dy / L];
		const [px, py] = [u - a[0], v - a[1]];
		return f(px * ux + py * uy, -px * uy + py * ux, L);
	};

interface LeafOpts {
	bend?: number;
	rib?: number;
	veins?: number;
	vAngle?: number;
	vein?: number;
	stem?: number;
}
/** a leaf from base a to tip b: half-width w(t), t 0…1, with a midrib, side veins and a stem */
function leaf(a: Pt, b: Pt, w: (t: number) => number, o: LeafOpts = {}): Inside {
	const { bend = 0, rib = 0.02, veins = 0, vAngle = 0.7, vein = 0.012, stem = 0 } = o;
	return along(a, b, (x, s, L) => {
		const t = x / L;
		if (t < 0) return stem > 0 && x > -stem && Math.abs(s) < Math.max(rib, 0.018) * 1.2;
		if (t > 1) return false;
		const ss = s - bend * Math.sin(PI * t);
		const hw = w(t);
		if (Math.abs(ss) >= hw) return false;
		if (rib && t < 0.9 && Math.abs(ss) < rib * (1 - t * 0.6)) return false;
		for (let k = 1; k <= veins; k++) {
			const t0 = (k / (veins + 1)) * 0.88;
			const x0 = t0 * L;
			const w0 = w(Math.min(1, t0 + 0.08)) * 0.82;
			if (segDist(x, Math.abs(ss), x0, 0, x0 + w0 / Math.tan(vAngle), w0) < vein) return false;
		}
		return true;
	});
}
const ovalW = (W: number, k = 1) => (t: number) => W * Math.sin(PI * Math.pow(t, k));

// ---- trees ----

const trunk = (w0: number, w1: number, top: number, bottom = 0.93, x = 0): Inside =>
	taper([[x, bottom], [x, top]], w0, w1);

/** a pine of drooping, saw-edged tiers */
function tiers(list: number[][], saw = 0.05, teeth = 26): Inside {
	return (u, v) =>
		list.some(([top, bottom, W]) => {
			if (v < top) return false;
			const t = Math.min(1, (v - top) / (bottom - top));
			const hw = W * Math.pow(t, 0.85);
			if (Math.abs(u) > hw) return false;
			const k = Math.abs(u) / W;
			const edge = bottom - 0.08 * k * k + saw * Math.abs(Math.sin(u * teeth)) - saw;
			return v < edge + 0.06 * k;
		});
}
const PINE_TIERS = [
	[-0.94, -0.5, 0.24],
	[-0.66, -0.18, 0.38],
	[-0.38, 0.14, 0.52],
	[-0.1, 0.5, 0.66]
];
const pineTree: Inside = any(tiers(PINE_TIERS), trunk(0.07, 0.06, 0.4));

const FIR_TIERS = [
	[-0.95, -0.62, 0.2],
	[-0.76, -0.38, 0.3],
	[-0.55, -0.12, 0.4],
	[-0.32, 0.16, 0.5],
	[-0.08, 0.46, 0.6]
];
const snowyFir: Inside = (() => {
	const body = tiers(FIR_TIERS, 0.02, 40);
	return any(
		minus(body, (u, v) =>
			FIR_TIERS.some(([top, bottom, W]) => {
				const k = Math.abs(u) / W;
				const edge = bottom - 0.08 * k * k - 0.02 + 0.06 * k;
				const d = edge - v;
				return d > 0.05 && d < 0.11 && k < 0.92 && v > top + 0.08;
			})
		),
		trunk(0.06, 0.05, 0.4)
	);
})();

const spruce: Inside = (u, v) => {
	if (Math.abs(u) < 0.05 && v > 0.6 && v < 0.94) return true;
	if (v < -0.95 || v > 0.68) return false;
	const t = (v + 0.95) / 1.63;
	const tier = (t * 9) % 1;
	const hw = 0.42 * t * (0.72 + 0.28 * tier) + 0.015;
	return Math.abs(u) < hw * (1 - 0.12 * Math.abs(Math.sin(u * 60)));
};

const blobs = (list: number[][]): Inside => any(...list.map(([x, y, r]) => disc(x, y, r)));

const roundTree: Inside = (() => {
	const crown = blobs([
		[0, -0.38, 0.42],
		[-0.38, -0.18, 0.3],
		[0.38, -0.2, 0.32],
		[-0.22, -0.62, 0.27],
		[0.25, -0.6, 0.28],
		[0, 0.0, 0.3],
		[-0.48, 0.08, 0.2],
		[0.5, 0.06, 0.2]
	]);
	const gaps = blobs([
		[-0.28, -0.05, 0.05],
		[0.3, -0.38, 0.04],
		[-0.05, -0.72, 0.035]
	]);
	const wood = any(trunk(0.09, 0.06, 0.0), taper([[0, 0.35], [-0.25, 0.05]], 0.04, 0.02), taper([[0, 0.25], [0.22, 0.02]], 0.035, 0.02));
	return any(minus(crown, gaps), wood);
})();

const oakTree: Inside = (() => {
	const r = rng(12);
	const list: number[][] = [];
	for (let i = 0; i < 18; i++) {
		const a = r() * PI * 2;
		const d = Math.sqrt(r());
		list.push([Math.cos(a) * d * 0.7, -0.3 + Math.sin(a) * d * 0.32, 0.17 + r() * 0.1]);
	}
	const crown = minus(blobs(list), (u, v) => v > 0.05 && Math.abs(u) < 0.5);
	const wood: Inside = (u, v) => {
		if (v > 0.93 || v < -0.05) return false;
		const t = (v + 0.05) / 0.98;
		const hw = 0.08 + 0.05 * t + 0.12 * Math.pow(t, 6);
		return Math.abs(u) < hw;
	};
	const limbs = any(
		taper([[0, 0.2], [-0.45, -0.05]], 0.06, 0.03),
		taper([[0, 0.15], [0.5, -0.1]], 0.06, 0.03),
		taper([[0, 0.05], [0.12, -0.35]], 0.05, 0.02)
	);
	return any(crown, wood, limbs);
})();

const poplar: Inside = (u, v) => {
	if (Math.abs(u) < 0.04 && v > 0.6 && v < 0.94) return true;
	const [x, y] = [u, v + 0.12];
	const t = (y + 0.82) / 1.54;
	if (t < 0 || t > 1) return false;
	const hw = 0.27 * Math.pow(Math.sin(PI * Math.pow(t, 0.75)), 0.8) * (1 + 0.08 * Math.sin(t * 40));
	if (Math.abs(x) > hw) return false;
	// a few curved strokes of leaf mass
	const k = (x / hw) * 1.5 + Math.sin(t * 9) * 0.3;
	// (short curved dashes, not long seams)
	return !(Math.abs(k - Math.round(k)) < 0.05 && t > 0.2 && t < 0.85 && Math.abs(x) < hw * 0.75 && Math.sin(t * 26 + Math.round(k) * 1.9) > 0.35);
};

const palmTree: Inside = (() => {
	const stem = curve([0.28, 0.93], [0.25, 0.0], [-0.08, -0.42], 20);
	const trunkShape = taper(stem, 0.07, 0.045);
	const rings: Inside = (u, v) => {
		for (let i = 1; i < 20; i += 2) {
			const [x, y] = stem[i];
			if (Math.hypot(u - x, v - y) < 0.06 && Math.abs(v - y + (u - x) * 0.35) < 0.012) return true;
		}
		return false;
	};
	const top = stem[20];
	const fronds: Inside[] = [];
	for (const [a, l, droop] of [
		[-2.9, 0.62, 0.35],
		[-2.3, 0.6, 0.3],
		[-1.7, 0.5, 0.15],
		[-1.25, 0.55, 0.2],
		[-0.7, 0.6, 0.3],
		[-0.15, 0.62, 0.38],
		[0.35, 0.48, 0.3],
		[2.75, 0.45, 0.3]
	]) {
		const end = [top[0] + Math.cos(a) * l, top[1] + Math.sin(a) * l + droop];
		const mid = [top[0] + Math.cos(a) * l * 0.55, top[1] + Math.sin(a) * l * 0.55 - 0.1];
		const pts = curve(top, mid, end, 12);
		fronds.push((u, v) => {
			// a frond: a tapering blade with a ragged lower edge
			for (let i = 1; i < pts.length; i++) {
				const t = i / pts.length;
				const w = 0.09 * Math.sin(PI * Math.min(1, t * 1.1 + 0.05)) * (0.6 + 0.4 * Math.abs(Math.sin(t * 40)));
				if (segDist(u, v, pts[i - 1][0], pts[i - 1][1], pts[i][0], pts[i][1]) < w + 0.012) return true;
			}
			return false;
		});
	}
	const nuts = blobs([
		[top[0] - 0.06, top[1] + 0.08, 0.06],
		[top[0] + 0.06, top[1] + 0.09, 0.06],
		[top[0], top[1] + 0.15, 0.055]
	]);
	return any(minus(trunkShape, rings), ...fronds, nuts);
})();

/** branches drawn recursively: [ax, ay, bx, by, w0, w1] */
function branches(seed: number, depth: number, spread: number, x = 0, y = 0.93, len = 0.55): number[][] {
	const r = rng(seed);
	const out: number[][] = [];
	const grow = (x0: number, y0: number, a: number, l: number, w: number, d: number) => {
		const x1 = x0 + Math.cos(a) * l;
		const y1 = y0 + Math.sin(a) * l;
		out.push([x0, y0, x1, y1, w, w * 0.65]);
		if (d === 0) return;
		const n = d > depth - 2 ? 2 : 2 + (r() < 0.4 ? 1 : 0);
		for (let i = 0; i < n; i++) {
			const da = (i - (n - 1) / 2) * spread + (r() - 0.5) * 0.35;
			grow(x1, y1, a + da, l * (0.66 + r() * 0.12), w * 0.62, d - 1);
		}
	};
	grow(x, y, -PI / 2, len, 0.075, depth);
	return out;
}
const branchShape = (segs: number[][]): Inside => (u, v) =>
	segs.some(([ax, ay, bx, by, w0, w1]) => {
		const [dx, dy] = [bx - ax, by - ay];
		const t = Math.max(0, Math.min(1, ((u - ax) * dx + (v - ay) * dy) / (dx * dx + dy * dy)));
		return Math.hypot(u - ax - t * dx, v - ay - t * dy) < w0 + (w1 - w0) * t + 0.004;
	});
const bareTree: Inside = (() => {
	const segs = branches(5, 6, 0.55, 0, 0.93, 0.5);
	return (u, v) => Math.hypot(u, v) < 0.96 && branchShape(segs)(u, v);
})();

const bush: Inside = (u, v) => {
	if (v > 0.55) return false;
	const lumps = blobs([
		[-0.62, 0.32, 0.24],
		[0.62, 0.3, 0.24],
		[-0.45, 0.05, 0.25],
		[0.45, 0.04, 0.26],
		[-0.18, -0.15, 0.3],
		[0.2, -0.12, 0.3],
		[0, -0.32, 0.2],
		[0, 0.25, 0.4]
	]);
	if (!lumps(u, v)) return false;
	// a few leafy gaps
	return !disc(-0.2, -0.05, 0.04)(u, v) && !disc(0.3, 0.12, 0.035)(u, v) && !disc(-0.55, 0.3, 0.03)(u, v);
};

const weepingWillow: Inside = (() => {
	// a narrow dome, long uneven strands hanging from it like a curtain, the trunk showing
	// through the gap in the middle
	const r = rng(17);
	const strands = Array.from({ length: 18 }, (_, i) => {
		const side = i % 2 ? -1 : 1;
		const x0 = side * (0.04 + Math.floor(i / 2) * 0.042 + r() * 0.015);
		const top = -0.55 - 0.3 * Math.sqrt(Math.max(0, 1 - (x0 / 0.42) ** 2));
		return [x0, top, (i % 3 === 0 ? 0.0 : 0.35) + r() * 0.5, r() * 6]; // start x, start y, end y, phase
	});
	const trunk: Inside = (u, v) => v > -0.5 && v < 0.93 && Math.abs(u - 0.03 * Math.sin(v * 3)) < 0.06 + Math.max(0, v - 0.6) * 0.25;
	const crown = ellipse(0, -0.5, 0.34, 0.32);
	return (u, v) => {
		if (crown(u, v) || trunk(u, v)) return true;
		// strands arch up and out of the crown's top, then hang down
		for (const [x0, top, end, ph] of strands) {
			if (v < top - 0.06 || v > end) continue;
			const d = v - top;
			const x = x0 + Math.sign(x0) * (0.3 * Math.sqrt(d) + 0.02 * Math.sin(d * 8 + ph));
			const t = d / (end - top);
			const w = (0.042 - 0.028 * t) * (1 + 0.35 * Math.sin(d * 45 + ph));
			if (Math.abs(u - x) < w && Math.hypot(u, v) < 0.93) return true;
		}
		return false;
	};
})();

const cypress: Inside = (u, v) => {
	if (Math.abs(u) < 0.045 && v > 0.65 && v < 0.94) return true;
	const t = (v + 0.94) / 1.62;
	if (t < 0 || t > 1) return false;
	const bend = 0.04 * Math.sin(t * PI);
	const hw = 0.24 * Math.pow(Math.sin(PI * Math.pow(t, 0.55)), 0.9) * (1 + 0.12 * Math.sin(t * 34 + (u > 0 ? 1 : 0)));
	return Math.abs(u - bend) < hw;
};

const birchTree: Inside = (() => {
	const wood: Inside = (u, v) => {
		const x = u + 0.05 * Math.sin(v * 2);
		if (!(Math.abs(x) < 0.08 - (0.93 - v) * 0.02 && v > -0.75 && v < 0.93)) return false;
		// dark marks across the white bark are left unpainted
		const k = v * 9;
		const band = Math.abs(k - Math.round(k)) < 0.12 && Math.abs(Math.sin(Math.round(k) * 7.3)) > 0.3;
		return !(band && x * Math.sin(Math.round(k) * 3.1) > -0.02);
	};
	const leaves = blobs([
		[-0.3, -0.6, 0.22],
		[0.25, -0.65, 0.22],
		[0.0, -0.8, 0.15],
		[-0.42, -0.3, 0.17],
		[0.4, -0.35, 0.18],
		[0.05, -0.45, 0.18]
	]);
	const twigs = any(taper([[0, -0.3], [-0.38, -0.55]], 0.03, 0.012), taper([[0.02, -0.2], [0.38, -0.45]], 0.03, 0.012));
	return any(wood, minus(leaves, blobs([[-0.3, -0.62, 0.04], [0.28, -0.7, 0.04]])), twigs);
})();

const fruitTree: Inside = (() => {
	const crown = blobs([
		[0, -0.35, 0.48],
		[-0.4, -0.2, 0.3],
		[0.4, -0.2, 0.3],
		[-0.15, 0.0, 0.3],
		[0.18, 0.0, 0.3]
	]);
	const fruit: Inside[] = [];
	const r = rng(77);
	for (let i = 0; i < 9; i++) {
		const a = r() * PI * 2;
		const d = 0.15 + r() * 0.45;
		fruit.push(ring(Math.cos(a) * d * 0.9, -0.25 + Math.sin(a) * d * 0.5, 0.075, 0.025));
	}
	return any(minus(crown, ...fruit), trunk(0.08, 0.06, 0.1));
})();

const sapling: Inside = (() => {
	const stem = taper(curve([0, 0.75], [0.08, 0.1], [-0.02, -0.65], 12), 0.03, 0.012);
	const ground = ellipse(0, 0.8, 0.5, 0.1);
	const lv = [
		leaf([0.04, 0.2], [0.5, -0.05], ovalW(0.12, 0.8), { rib: 0.014 }),
		leaf([0.02, -0.15], [-0.48, -0.38], ovalW(0.11, 0.8), { rib: 0.014 }),
		leaf([0.0, -0.45], [0.38, -0.75], ovalW(0.1, 0.8), { rib: 0.014 }),
		leaf([-0.02, -0.65], [-0.22, -0.95], ovalW(0.07, 0.8), { rib: 0.01 })
	];
	return any(stem, ground, ...lv);
})();

const stump: Inside = (u, v) => {
	// a sawn stump: growth rings on the cut top, bark on the side, roots at the foot
	const topC = [0, -0.25];
	const inTop = ((u - topC[0]) / 0.6) ** 2 + ((v - topC[1]) / 0.2) ** 2 < 1;
	if (inTop) {
		const d = Math.sqrt(((u - topC[0]) / 0.6) ** 2 + ((v - topC[1]) / 0.2) ** 2 + 0.0001);
		const k = d * 6.5;
		return Math.abs(k - Math.round(k)) > 0.14 || d > 0.92 || d < 0.08;
	}
	if (v > -0.25 && v < 0.6 && Math.abs(u) < 0.6) {
		const bark = (u * 9) % 1;
		return !(Math.abs(Math.abs(bark) - 0.5) < 0.06 && v > -0.1 && v < 0.45) && !(v < -0.25 + 0.2 * Math.sqrt(1 - (u / 0.6) ** 2) && v < -0.05 && Math.abs(v - (-0.25 + 0.2 * Math.sqrt(1 - (u / 0.6) ** 2))) < 0.035);
	}
	// roots
	return (
		taper([[-0.5, 0.5], [-0.88, 0.8]], 0.12, 0.02)(u, v) ||
		taper([[0.5, 0.5], [0.85, 0.78]], 0.12, 0.02)(u, v) ||
		taper([[0.0, 0.5], [0.1, 0.85]], 0.14, 0.03)(u, v) ||
		ellipse(0, 0.6, 0.6, 0.12)(u, v)
	);
};

const baobab: Inside = (() => {
	const wood: Inside = (u, v) => {
		if (v > 0.93 || v < -0.3) return false;
		const t = (v + 0.3) / 1.23;
		const hw = 0.16 + 0.18 * Math.sin(PI * Math.min(1, t * 0.8 + 0.2));
		return Math.abs(u) < hw;
	};
	const limbs = any(
		...[
			[-0.14, -0.25, -0.56, -0.5],
			[-0.06, -0.28, -0.2, -0.62],
			[0.06, -0.28, 0.24, -0.64],
			[0.14, -0.25, 0.58, -0.46]
		].map(([ax, ay, bx, by]) => taper([[ax, ay], [bx, by]], 0.07, 0.025))
	);
	// a broad, flat, lumpy canopy of overlapping leaf clumps over the branch ends
	const leaves = blobs([
		[-0.62, -0.46, 0.15],
		[-0.48, -0.6, 0.17],
		[-0.27, -0.68, 0.17],
		[-0.05, -0.7, 0.16],
		[0.17, -0.7, 0.17],
		[0.38, -0.64, 0.17],
		[0.58, -0.5, 0.15],
		[-0.36, -0.52, 0.12],
		[0.3, -0.53, 0.12]
	]);
	return any(wood, limbs, leaves);
})();

const acacia: Inside = (() => {
	const crown: Inside = (u, v) => {
		if (Math.abs(u) > 0.9) return false;
		const top = -0.62 - 0.12 * Math.sqrt(Math.max(0, 1 - (u / 0.9) ** 2)) + 0.03 * Math.sin(u * 20);
		const bottom = -0.35 + 0.05 * Math.abs(Math.sin(u * 12)) - 0.1 * (u / 0.9) ** 4;
		return v > top && v < bottom;
	};
	const wood = any(
		taper(curve([0.05, 0.93], [0.0, 0.2], [-0.2, -0.4], 10), 0.06, 0.035),
		taper(curve([0.0, 0.15], [0.3, -0.1], [0.45, -0.4], 8), 0.04, 0.025),
		taper([[-0.1, -0.15], [-0.55, -0.4]], 0.035, 0.02)
	);
	return any(crown, wood);
})();

const cattails: Inside = (() => {
	const parts: Inside[] = [];
	for (const [x0, x1, top] of [
		[-0.2, -0.35, -0.75],
		[0.0, 0.05, -0.92],
		[0.18, 0.4, -0.6]
	]) {
		const pts = curve([x0, 0.93], [(x0 + x1) / 2, 0.1], [x1, top], 12);
		parts.push(taper(pts, 0.02, 0.012));
		const i = 9;
		const [hx, hy] = pts[i];
		parts.push(ellipse(hx + (x1 - hx) * 0.15, hy - 0.02, 0.055, 0.16, Math.atan2(x1 - hx, -(top - hy)) * -1 + 0));
	}
	parts.push(leaf([-0.05, 0.93], [-0.75, -0.3], ovalW(0.05, 0.4), { rib: 0, bend: 0.12 }));
	parts.push(leaf([0.05, 0.93], [0.72, -0.1], ovalW(0.045, 0.4), { rib: 0, bend: -0.15 }));
	return any(...parts);
})();

// ---- tips for scatter and line brushes ----

const clump: Inside = (() => {
	const r = rng(31);
	const list: number[][] = [];
	for (let i = 0; i < 14; i++) {
		const a = r() * PI * 2;
		const d = 0.2 + r() * 0.4;
		list.push([Math.cos(a) * d, Math.sin(a) * d, 0.24 + r() * 0.12]);
	}
	list.push([0, 0, 0.45]);
	const holes = blobs([
		[0.2, -0.1, 0.05],
		[-0.25, 0.2, 0.04]
	]);
	return (u, v) => Math.hypot(u, v) < 0.93 && blobs(list)(u, v) && !holes(u, v);
})();
const leafCluster: Inside = any(
	...[0, 1, 2, 3, 4, 5, 6].map((i) => {
		const a = -PI / 2 + (i - 3) * 0.55;
		const l = 0.85 - Math.abs(i - 3) * 0.06;
		return leaf([0, 0.55], [Math.cos(a) * l, 0.55 + Math.sin(a) * l], ovalW(0.13, 0.8), { rib: 0.014 });
	})
);
const needles: Inside = (() => {
	// a pine twig: needles in pairs along a curved stalk
	const stalk = curve([-0.85, 0.6], [-0.1, 0.1], [0.75, -0.55], 16);
	const parts: Inside[] = [taper(stalk, 0.035, 0.015)];
	for (let i = 1; i < 16; i++) {
		const [x, y] = stalk[i];
		const [nx, ny] = stalk[i + 1];
		const da = Math.atan2(ny - y, nx - x);
		const l = 0.42 * (1 - i / 26);
		for (const side of [-1, 1]) {
			const a = da + side * 0.75;
			parts.push(taper([[x, y], [x + Math.cos(a) * l, y + Math.sin(a) * l]], 0.022, 0.006));
		}
	}
	return any(...parts);
})();
const grassEdge: Inside = (() => {
	const r = rng(9);
	const blades = Array.from({ length: 26 }, (_, i) => [-1 + (i + r()) * (2 / 26), 0.2 + r() * 0.75, (r() - 0.5) * 0.5]);
	return (u, v) => {
		if (v > 0.75) return false;
		if (v > 0.55) return true;
		return blades.some(([x0, h, lean]) => {
			const t = (0.55 - v) / h;
			if (t < 0 || t > 1) return false;
			const cx = x0 + lean * t * t * h;
			const hw = 0.045 * (1 - t);
			// wrap round so neighbouring dabs join up
			const dx = Math.abs(u - cx);
			return Math.min(dx, 2 - dx) < hw;
		});
	};
})();
const pineRow: Inside = (() => {
	const one = (x: number, h: number, w: number): Inside => (u, v) => {
		const t = (v - (0.6 - h)) / h;
		if (t < 0 || t > 1) return false;
		const hw = w * t * (0.75 + 0.25 * ((t * 5) % 1));
		return Math.abs(u - x) < hw;
	};
	return any(one(-0.62, 1.25, 0.32), one(0.0, 1.5, 0.36), one(0.55, 1.1, 0.3), one(-1.0, 0.9, 0.25), one(1.0, 0.9, 0.25), (u, v) => v > 0.55 && v < 0.7);
})();
const treeline: Inside = any(
	disc(-0.7, 0.1, 0.38),
	disc(-0.15, -0.1, 0.45),
	disc(0.45, 0.05, 0.4),
	disc(0.95, 0.15, 0.33),
	disc(-1.05, 0.2, 0.3),
	(u, v) => v > 0.1 && v < 0.6
);
const smallPine: Inside = any(tiers([[-0.94, -0.3, 0.3], [-0.55, 0.15, 0.48], [-0.15, 0.6, 0.62]], 0.03, 30), trunk(0.08, 0.07, 0.5));

// ---- grains ----

const HEDGE = grainPic('hedge', 'hedge leaf grain', (x, y) => {
	const w = worley(x, y, 128, 22, 4);
	const w2 = worley(x, y, 128, 11, 8);
	const shade = fbm(x, y, 128, 4, 3, 0.5, 3);
	return (1 - w * 1.4) * 0.75 + (1 - w2) * 0.3 + shade * 0.25 - 0.1;
});
const CANOPY = grainPic('canopy', 'canopy grain', (x, y) => {
	const w = worley(x, y, 256, 10, 15);
	const n = fbm(x, y, 256, 8, 4, 0.55, 2);
	return Math.pow(1 - w, 1.4) * 0.9 + n * 0.4 - 0.15;
}, 256);
const BARK = grainPic('bark', 'oak bark grain', (x, y) => {
	const n = fbm(x * 4, y + fbm(x, y, 128, 4, 2, 0.5, 6) * 30, 128, 6, 4, 0.55, 11);
	const ridge = 1 - Math.abs(n - 0.5) * 3.2;
	return 0.15 + Math.max(0, ridge) * 0.95;
});
const BIRCH = grainPic('birch-bark', 'birch bark grain', (x, y) => {
	const w = worley(x, y * 4, 128, 6, 17);
	const n = fbm(x, y, 128, 8, 2, 0.5, 4);
	return w < 0.16 + n * 0.12 ? 1 : 0.06 + n * 0.1;
});
const PLATES = grainPic('pine-bark', 'pine bark plate grain', (x, y) => {
	const e = worley(x, y * 2, 128, 7, 23, true);
	const n = fbm(x, y, 128, 16, 2, 0.5, 1);
	return e < 0.07 ? 0.05 : 0.75 + n * 0.25;
});

const CLUMP = tipPic('clump', 'foliage clump', clump);
const LCLUSTER = tipPic('leaf-cluster', 'leaf cluster', leafCluster);
const NEEDLES = tipPic('needles', 'pine twig', needles, 2);
const GRASS = tipPic('grass-edge', 'grass edge', grassEdge, 2);
const PINES = tipPic('pine-row', 'pine row', pineRow);
const TREELINE = tipPic('treeline', 'treeline', treeline);
const SPINE = tipPic('small-pine', 'small pine', smallPine);

const brushes: BrushDef[] = [
	st('pine-tree', 'Drooping pine stamp', 'A pine of four drooping, saw-edged tiers on a short trunk.', pineTree),
	st('snowy-fir', 'Snowy fir stamp', 'A fir tree with lines of snow along each tier.', snowyFir),
	st('spruce', 'Spruce stamp', 'A tall, narrow spruce with many small tiers.', spruce, 26),
	st('round-tree', 'Round tree stamp', 'A leafy tree with a round, lumpy crown and a forked trunk.', roundTree),
	st('oak-tree', 'Spreading oak stamp', 'A broad, old tree with a wide crown and heavy limbs.', oakTree, 28),
	st('poplar', 'Poplar stamp', 'A tall, slim poplar with leaves that shimmer in the wind.', poplar, 26),
	st('palm-tree', 'Palm tree stamp', 'A palm with a leaning ringed trunk, drooping fronds and coconuts.', palmTree, 28, 2),
	st('bare-tree', 'Bare winter tree stamp', 'A leafless tree branching finer and finer, for winter scenes.', bareTree, 28, 2),
	st('bush', 'Leafy bush stamp', 'A low, round bush sitting on the ground.', bush),
	st('weeping-willow', 'Weeping willow stamp', 'A willow with long hanging strands of leaves.', weepingWillow, 28, 2),
	st('cypress', 'Cypress stamp', 'A dark, narrow cypress like a tall flame.', cypress, 26),
	st('birch-tree', 'Birch tree stamp', 'A slim white birch with dark bark marks and light leaves.', birchTree, 26),
	st('fruit-tree', 'Fruit tree stamp', 'A round little orchard tree hung with fruit.', fruitTree),
	st('sapling', 'Sapling stamp', 'A young tree: a thin stem with a few leaves in a mound of earth.', sapling, 20),
	st('stump', 'Tree stump stamp', 'A sawn stump with growth rings and roots.', stump, 22),
	st('baobab', 'Baobab stamp', 'A baobab: a huge bottle trunk with short branches on top.', baobab, 28),
	st('acacia', 'Flat-top acacia stamp', 'A savanna tree with a leaning trunk and a wide, flat crown.', acacia, 28),
	st('cattails', 'Cattail reeds stamp', 'Three cattails with velvety heads and long leaves, for pond edges.', cattails, 26, 2),

	brush({ pack: P, slug: 'foliage-clumps', name: 'Foliage clump dabber', description: 'Lumpy clumps of leaves, turned every way: build up tree crowns and bushes fast.',
		size: 16, spacing: 0.9, scatter: 1.2, spin: true, sizeRandom: 0.5, jitter: { light: 0.2 }, texture: { tip: CLUMP } }),
	brush({ pack: P, slug: 'autumn-canopy', name: 'Autumn canopy dabber', description: 'Foliage clumps that change colour as you go, for autumn trees.',
		size: 14, spacing: 0.7, scatter: 1.8, spin: true, sizeRandom: 0.6, jitter: { hue: 0.6, light: 0.25, sat: 0.2 }, texture: { tip: CLUMP } }),
	brush({ pack: P, slug: 'leaf-clusters', name: 'Leaf cluster scatter', description: 'Little fans of leaves scattered and turned, for detailed foliage.',
		size: 12, spacing: 0.6, scatter: 1.6, spin: true, sizeRandom: 0.4, jitter: { light: 0.2 }, texture: { tip: LCLUSTER } }),
	brush({ pack: P, slug: 'pine-twigs', name: 'Pine twig scatter', description: 'Little twigs of paired needles, for pine branches and evergreen texture.',
		size: 14, spacing: 0.7, scatter: 1.2, spin: true, sizeRandom: 0.35, jitter: { light: 0.15 }, texture: { tip: NEEDLES } }),
	brush({ pack: P, slug: 'distant-foliage', name: 'Distant foliage dabs', description: 'Soft round dabs of uneven size, for far-off trees and leaf masses.',
		size: 6, spacing: 1.2, scatter: 2, sizeRandom: 0.8, hardness: 0.75, jitter: { light: 0.2 } }),
	brush({ pack: P, slug: 'pine-grove', name: 'Pine grove scatter', description: 'Little upright pines along the stroke, for distant woods.',
		size: 13, spacing: 0.7, scatter: 0.6, sizeRandom: 0.5, jitter: { light: 0.2 }, texture: { tip: SPINE } }),
	brush({ pack: P, slug: 'grass-strands', name: 'Grass blade strands', description: 'A bunch of thin, tapering grass blades in each stroke: flick upwards.',
		size: 1.2, sizePressure: 0.5, texture: { strands: { count: 10, spread: 26, wobble: 0.5, taper: 0.9 } } }),
	brush({ pack: P, slug: 'reed-strands', name: 'Tall reed strands', description: 'A few long, stiff reeds far apart in one stroke, for marshes.',
		size: 1.8, sizePressure: 0.3, texture: { strands: { count: 5, spread: 22, wobble: 0.15, taper: 0.8 } } }),
	brush({ pack: P, slug: 'grass-edge', name: 'Grass verge', description: 'Draw along the ground and a fringe of grass grows up from the line.',
		size: 16, spacing: 0.75, follow: true, angle: 0, smoothing: 1.2, texture: { tip: GRASS } }),
	brush({ pack: P, slug: 'pine-forest-edge', name: 'Pine forest edge', description: 'A row of pointed pines along the stroke, for a forest on the horizon.',
		size: 18, spacing: 0.7, smoothing: 1.5, sizeRandom: 0.15, texture: { tip: PINES } }),
	brush({ pack: P, slug: 'treeline', name: 'Leafy treeline', description: 'Rounded tree tops in a row, for woods and hedgerows far away.',
		size: 16, spacing: 0.7, smoothing: 1.5, sizeRandom: 0.2, texture: { tip: TREELINE } }),
	brush({ pack: P, slug: 'hedge', name: 'Hedge texture', description: 'A dense, leafy texture of small leaves, for hedges and shrubs.',
		size: 26, spacing: 2.5, hardness: 0.45, texture: { grain: HEDGE, grainScale: 0.7, grainStrength: 0.9 } }),
	brush({ pack: P, slug: 'canopy', name: 'Canopy shader', description: 'Soft shading full of leaf clumps, for the light and dark in tree crowns.',
		size: 24, spacing: 3, hardness: 0.7, opacity: 0.9, texture: { grain: CANOPY, grainScale: 1, grainStrength: 0.95 } }),
	brush({ pack: P, slug: 'oak-bark', name: 'Rough bark texture', description: 'Deep, wavy ridges of tree bark: draw along the trunk.',
		size: 14, spacing: 3, hardness: 0.85, opacity: 0.85, ratio: 2.2, follow: true, texture: { grain: BARK, grainScale: 0.9, grainStrength: 1 } }),
	brush({ pack: P, slug: 'birch-bark', name: 'Birch bark marks', description: 'The dark dashes of birch bark: paint them over a pale trunk.',
		size: 18, spacing: 3, hardness: 0.75, texture: { grain: BIRCH, grainScale: 0.8, grainStrength: 1 } }),
	brush({ pack: P, slug: 'pine-bark', name: 'Pine bark plates', description: 'Scaly plates split by cracks, like the bark of an old pine.',
		size: 16, spacing: 3, hardness: 0.8, ratio: 2, angle: 90, texture: { grain: PLATES, grainScale: 1, grainStrength: 0.95 } }),
	brush({ pack: P, slug: 'twig', name: 'Twig line', description: 'A knobbly, woody line that starts thick where it leaves the trunk and thins to a point: draw each branch outward.',
		size: 5, sizeRandom: 0.35, spacing: 4, hardness: 0.85, smoothing: 1,
		set: { radius_logarithmic: [Math.log(5), { stroke: [[0, 0.25], [1, -1.7]], pressure: [[0, -0.5], [1, 0.1]], random: [[0, -0.42], [1, 0.18]] }], stroke_duration_logarithmic: [Math.log(30)], stroke_holdtime: [10], stroke_threshold: [0] },
		texture: { grain: BARK, grainScale: 0.5, grainStrength: 0.6 } })
];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Trees and foliage',
		description: 'Trees of every kind to stamp, with foliage clumps, grass, reeds, forest edges and bark.',
		textures: TEX,
		brushes
	}
];
