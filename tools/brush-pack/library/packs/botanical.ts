/**
 * Botanical: leaves, ferns, petals, blossoms, flowers, sprigs and seeds to stamp, scatter
 * and draw as vines. Every picture is drawn from maths below.
 */
import { brush, type BrushDef, type PackDef, type TextureDef } from '../recipes.ts';
import {
	any,
	curve,
	disc,
	drawField,
	drawShape,
	ellipse,
	minus,
	polar,
	polyline,
	rng,
	segDist,
	taper,
	turn,
	type Inside
} from '../raster.ts';
import { fbm, worley } from '../noise.ts';

const P = 'botanical';
type Pt = number[];
const PI = Math.PI;

// ---- picture helpers ----

const TEX: TextureDef[] = [];
const tipPic = (slug: string, name: string, f: Inside, ss = 3) => {
	TEX.push({ id: `${P}-${slug}`, name: `Botanical ${name}`, kind: 'tip', size: 128, draw: () => drawShape(f, 128, ss) });
	return `${P}-${slug}`;
};
const grainPic = (slug: string, name: string, f: (x: number, y: number) => number, size = 128) => {
	TEX.push({ id: `${P}-${slug}`, name: `Botanical ${name}`, kind: 'grain', size, draw: () => drawField(f, size) });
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
/** the sides of a ring of n lobes: inside a polar edge (angle 0 = up) */
const up = (a: number) => a + PI / 2;
const thin = (pts: Pt[], w: number) => polyline(pts, w);

// ---- leaves ----

const oak = (() => {
	const W = (t: number) =>
		0.36 * Math.pow(Math.sin(PI * Math.pow(t, 0.85)), 0.8) * (0.42 + 0.58 * Math.pow(Math.abs(Math.cos(t * PI * 4.5)), 0.7)) + 0.02;
	return leaf([0, 0.72], [0, -0.92], W, { veins: 4, vAngle: 0.85, rib: 0.025, stem: 0.2, bend: 0.04 });
})();

const maple: Inside = (() => {
	// five pointed lobes, saw-toothed, with veins out from the stem
	const edge = (a: number) => {
		const q = up(a);
		const lobe = Math.pow(Math.abs(Math.cos((q * 5) / 2)), 3);
		const tooth = 0.04 * Math.abs(Math.sin(q * 20));
		const bottom = Math.cos(q) < -0.6 ? 0.55 : 1;
		return (0.38 + 0.52 * lobe + tooth) * bottom;
	};
	const body = (u: number, v: number) => Math.hypot(u, v + 0.05) < edge(Math.atan2(v + 0.05, u));
	const veins = [0, 1, -1, 2, -2].map((k) => {
		const a = -PI / 2 + (k * 2 * PI) / 5;
		return [0, -0.05, Math.cos(a) * 0.75, Math.sin(a) * 0.75 - 0.05];
	});
	return (u, v) => {
		if (Math.abs(u) < 0.025 && v > 0.1 && v < 0.92) return true;
		if (!body(u, v)) return false;
		return !veins.some(([ax, ay, bx, by]) => segDist(u, v, ax, ay, bx, by) < 0.018);
	};
})();

const fern: Inside = (() => {
	const rach = curve([0.05, 0.92], [-0.25, 0], [0.1, -0.92], 24);
	const parts: Inside[] = [taper(rach, 0.03, 0.008)];
	for (let i = 1; i < 17; i++) {
		const t = i / 18;
		const [x, y] = rach[Math.round(t * 24)];
		const [nx, ny] = rach[Math.min(24, Math.round(t * 24) + 1)];
		const da = Math.atan2(ny - y, nx - x);
		const len = 0.46 * Math.sin(PI * Math.pow(1 - t, 0.7)) * (t < 0.1 ? 0.7 : 1) + 0.04;
		for (const side of [-1, 1]) {
			const a = da + side * 1.2;
			const tipPt = [x + Math.cos(a) * len, y + Math.sin(a) * len];
			parts.push(leaf([x, y], tipPt, ovalW(0.045 * (len / 0.5) + 0.012, 0.6), { rib: 0 }));
		}
	}
	return any(...parts);
})();

const ginkgo: Inside = (u, v) => {
	// a fan from the stem's top, notched in the middle, with fine radiating veins
	const [cx, cy] = [0, 0.38];
	if (Math.abs(u) < 0.025 && v > cy - 0.02 && v < 0.93) return true;
	const r = Math.hypot(u - cx, v - cy);
	const a = Math.atan2(u - cx, -(v - cy)); // 0 straight up
	if (Math.abs(a) > 1.15) return false;
	const notch = 0.22 * Math.exp(-((a / 0.08) ** 2));
	const wave = 0.03 * Math.sin(a * 22);
	const outer = 1.15 - 0.18 * (a / 1.15) ** 2 - notch + wave;
	if (r > outer || r < 0.06) return false;
	// the fan narrows into the stem
	if (r < 0.35 && Math.abs(a) > 0.25 + r * 2.6) return false;
	return Math.abs(Math.sin(a * 30)) > 0.22 || r < 0.3;
};

const willow: Inside = (() => {
	const twig = curve([-0.75, -0.6], [0.05, -0.75], [0.5, 0.55], 20);
	const parts: Inside[] = [taper(twig, 0.03, 0.012)];
	for (let i = 2; i < 20; i += 2) {
		const [x, y] = twig[i];
		const side = (i / 2) % 2 ? 1 : -1;
		const a = PI / 2 + side * 0.55 - (i / 20) * 0.4;
		const len = 0.36 + 0.05 * Math.sin(i);
		parts.push(leaf([x, y], [x + Math.cos(a) * len, y + Math.sin(a) * len], ovalW(0.045, 0.6), { bend: side * 0.03, rib: 0 }));
	}
	return any(...parts);
})();

const monstera: Inside = (() => {
	const body = (u: number, v: number) => {
		// a big round heart, notched at the stem
		const [x, y] = [u, v + 0.05];
		const r = Math.hypot(x, y);
		const a = Math.atan2(x, y); // 0 = down
		const notch = 0.35 * Math.exp(-((a / 0.22) ** 2));
		return r < 0.84 - notch;
	};
	const holes = [
		[-0.32, -0.3, 0.07, 0.12, 0.5],
		[0.32, -0.3, 0.07, 0.12, -0.5],
		[-0.45, 0.05, 0.06, 0.1, 1.1],
		[0.45, 0.05, 0.06, 0.1, -1.1],
		[-0.25, -0.58, 0.05, 0.08, 0.2],
		[0.25, -0.58, 0.05, 0.08, -0.2]
	].map(([x, y, a, b, t]) => ellipse(x, y, a, b, t));
	return (u, v) => {
		if (Math.abs(u) < 0.025 && v > 0.4 && v < 0.94) return true;
		if (!body(u, v)) return false;
		if (Math.abs(u) < 0.018 && v < 0.5) return false;
		// slits from the edge in towards the rib
		const a = Math.atan2(u, -(v + 0.05));
		const r = Math.hypot(u, v + 0.05);
		const k = Math.round((a + PI) / 0.42);
		const ak = k * 0.42 - PI;
		if (r > 0.6 && Math.abs(a - ak) * r < 0.035 && Math.abs(ak) < 2.6) return false;
		return !holes.some((h) => h(u, v));
	};
})();

const eucalyptus: Inside = (() => {
	const stem = curve([0, 0.95], [0.15, 0], [-0.05, -0.92], 20);
	const parts: Inside[] = [taper(stem, 0.025, 0.01)];
	const spots = [3, 7, 11, 15, 18];
	for (const i of spots) {
		const [x, y] = stem[i];
		const r = 0.2 - i * 0.007;
		for (const side of [-1, 1]) {
			const cx = x + side * (r + 0.02);
			parts.push(minus(disc(cx, y - 0.02, r), (u, v) => segDist(u, v, x, y, cx + side * r * 0.7, y - 0.05) < 0.012));
		}
	}
	return any(...parts);
})();

const ivy: Inside = (() => {
	// five pointed lobes (the top one longest) with pale veins
	const edge = (a: number) => {
		const q = up(a);
		const lobes = Math.pow(Math.abs(Math.cos((q * 5) / 2)), 1.6);
		const top = 0.22 * Math.max(0, Math.cos(q)) ** 4;
		return Math.cos(q) < -0.75 ? 0.36 : 0.42 + 0.36 * lobes + top;
	};
	const veins = [0, 1, -1, 2, -2].map((k) => {
		const a = -PI / 2 + k * 1.15;
		return [0, 0.15, Math.cos(a) * 0.6, Math.sin(a) * 0.6 + 0.15];
	});
	return (u, v) => {
		const [x, y] = [u, v - 0.15];
		if (Math.abs(u + (v - 0.5) * 0.3) < 0.025 && v > 0.4 && v < 0.94) return true;
		if (Math.hypot(x, y) > edge(Math.atan2(y, x))) return false;
		return !veins.some(([ax, ay, bx, by]) => segDist(u, v, ax, ay, bx, by) < 0.016);
	};
})();

const palm: Inside = (() => {
	const rach = curve([-0.35, 0.92], [-0.2, -0.4], [0.7, -0.3], 28);
	const parts: Inside[] = [taper(rach, 0.035, 0.01)];
	for (let i = 3; i < 28; i += 2) {
		const [x, y] = rach[i];
		const [nx, ny] = rach[i + 1];
		const da = Math.atan2(ny - y, nx - x);
		const t = i / 28;
		const len = 0.6 * Math.sin(PI * (0.12 + 0.8 * t)) + 0.08;
		for (const side of [-1, 1]) {
			const a = da + side * 0.95 + 0.25;
			parts.push(leaf([x, y], [x + Math.cos(a) * len, y + Math.sin(a) * len], ovalW(0.035, 0.5), { rib: 0, bend: 0.06 }));
		}
	}
	return any(...parts);
})();

const birch = (() => {
	const W = (t: number) => (0.36 * Math.sin(PI * Math.pow(t, 0.65)) + 0.001) * (1 - 0.08 * Math.abs(Math.sin(t * 70)));
	return leaf([0, 0.7], [0, -0.92], W, { veins: 6, vAngle: 0.75, stem: 0.22 });
})();

const linden: Inside = (u, v) => {
	// a heart turned point-up, with a stem
	if (Math.abs(u) < 0.025 && v > 0.35 && v < 0.94) return true;
	const [x, y] = [u / 0.68, (v + 0.12) / 0.72];
	const h = (x * x + y * y - 1) ** 3 - x * x * (-y) ** 3 * -1;
	if (!(h < 0)) return false;
	if (Math.abs(u) < 0.02 && v < 0.4 && v > -0.75) return false;
	for (const k of [-0.45, -0.1, 0.25])
		if (segDist(Math.abs(u), v, 0, k + 0.05, 0.42, k - 0.25) < 0.014) return false;
	return true;
};

const clover: Inside = (() => {
	// three heart-shaped leaflets, notched at their tips, on a curving stalk
	const W = (t: number) => 0.3 * Math.pow(Math.sin(PI * Math.min(1, Math.pow(t, 1.5) * 0.62)), 0.7);
	const leaflet = (a: number): Inside =>
		along([0, 0], [Math.cos(a) * 0.62, Math.sin(a) * 0.62], (x, s, L) => {
			const t = x / L;
			if (t < 0 || t > 1) return false;
			if (Math.abs(s) > W(t) * (t > 0.82 ? Math.sqrt(Math.max(0, 1 - ((t - 0.82) / 0.18) ** 2)) * 0.5 + 0.5 : 1)) return false;
			if (t > 0.86 && Math.abs(s) < (t - 0.86) * 0.9) return false;
			return !(Math.abs(s) < 0.01 && t > 0.08 && t < 0.6);
		});
	return any(
		leaflet(-PI / 2),
		leaflet(-PI / 2 + 2.15),
		leaflet(-PI / 2 - 2.15),
		taper(curve([0, 0], [0.05, 0.5], [0.25, 0.92], 10), 0.03, 0.02)
	);
})();

const holly: Inside = (() => {
	// spiky points along both edges
	const W = (t: number) => {
		const base = 0.32 * Math.sin(PI * Math.pow(t, 0.8));
		const spike = Math.pow(Math.abs(Math.sin(t * PI * 4)), 4);
		return base * (0.62 + 0.5 * spike) + 0.005;
	};
	return turn(leaf([0, 0.78], [0, -0.9], W, { bend: 0.06, rib: 0.022, stem: 0.12 }), 0.35);
})();

const petal: Inside = (u, v) => {
	// a cherry petal: a narrow base, a broad round top with a small V notch, curved a little
	const f = along([0, 0.9], [0, -0.9], (x, s, L) => {
		const t = x / L;
		if (t < 0 || t > 1) return false;
		const ss = s - 0.08 * Math.sin(PI * t);
		const w = t < 0.6 ? 0.07 + 0.53 * Math.sin((t / 0.6) * (PI / 2)) ** 1.4 : 0.6 * Math.sqrt(Math.max(0, 1 - ((t - 0.6) / 0.4) ** 2));
		if (Math.abs(ss) >= w) return false;
		return !(t > 0.86 && Math.abs(ss - 0.02) < (t - 0.86) * 0.55);
	});
	return f(u, v);
};

const blossom: Inside = (u, v) => {
	// five notched petals, a ring of stamens
	const r = Math.hypot(u, v);
	const a = Math.atan2(v, u) + PI / 2;
	const q = (((a * 5) / (2 * PI)) % 1 + 1) % 1; // 0…1 across a petal
	const petal = 0.88 * Math.pow(Math.sin(PI * q), 0.45) - 0.16 * Math.exp(-(((q - 0.5) / 0.06) ** 2));
	if (r < 0.12) return true;
	for (let k = 0; k < 10; k++) {
		const b = (k / 10) * 2 * PI + 0.3;
		const [x, y] = [Math.cos(b) * 0.3, Math.sin(b) * 0.3];
		if (Math.hypot(u - x, v - y) < 0.045) return true;
		if (segDist(u, v, 0, 0, x, y) < 0.012) return true;
	}
	return r < petal && r > 0.18 && !(r < 0.36 && r > 0.33);
};

const tulip: Inside = (() => {
	const cup: Inside = (u, v) => {
		if (v < -0.82 || v > -0.05) return false;
		const t = (v + 0.82) / 0.77; // 0 top … 1 bottom
		const half = 0.34 * Math.sqrt(Math.max(0, Math.sin(PI * (0.25 + 0.75 * t))));
		if (Math.abs(u) > half) return false;
		// three points at the top
		if (t < 0.25) {
			const k = Math.abs(u) / half;
			const dip = 0.25 * (1 - Math.abs(Math.cos(k * PI * 1.5)));
			if (t < dip) return false;
		}
		return !(Math.abs(Math.abs(u) - 0.12) < 0.012 && t > 0.2 && t < 0.9);
	};
	const stem = taper(curve([0, -0.06], [0.03, 0.45], [-0.02, 0.93], 10), 0.028, 0.03);
	const leafL = leaf([-0.02, 0.9], [-0.42, 0.05], ovalW(0.12, 0.6), { bend: -0.08, rib: 0.015 });
	return any(cup, stem, leafL);
})();

const rose: Inside = (() => {
	// seen from above: five broad outer petals, each tucked over the next, a ring of five
	// cupped inner petals, and a tight curl in the middle
	const ring5 = (d: number, R: number, a0: number) =>
		Array.from({ length: 5 }, (_, i) => {
			const a = a0 + (i * 2 * PI) / 5;
			return [Math.cos(a) * d, Math.sin(a) * d, R, Math.cos(a), Math.sin(a)];
		});
	const outer = ring5(0.5, 0.42, -PI / 2);
	const inner = ring5(0.19, 0.21, -PI / 2 + PI / 5);
	const W = 0.032;
	return (u: number, v: number) => {
		const r = Math.hypot(u, v);
		const inO = outer.map(([x, y, R]) => Math.hypot(u - x, v - y) < R);
		if (r > 0.5 && !inO.some(Boolean)) return false;
		// each outer petal's edge, where it lies over its neighbour
		for (let i = 0; i < 5; i++) {
			const [x, y, R] = outer[i];
			if (Math.abs(Math.hypot(u - x, v - y) - R) < W && inO[(i + 1) % 5]) return false;
		}
		// the cupped inner petals: their outer rims
		for (const [x, y, R, cx, cy] of inner)
			if (Math.abs(Math.hypot(u - x, v - y) - R) < W && (u - x) * cx + (v - y) * cy > 0.06) return false;
		// the curl in the middle
		if (r < 0.17) {
			const b = 0.04;
			let d = (r / b - Math.atan2(v, u)) % (2 * PI);
			if (d < 0) d += 2 * PI;
			return Math.min(d, 2 * PI - d) * b > 0.03 || r < 0.04;
		}
		return true;
	};
})();

const lavender: Inside = (() => {
	const stem = curve([0.1, 0.94], [-0.05, 0.2], [0.0, -0.9], 24);
	const parts: Inside[] = [taper(stem, 0.022, 0.012)];
	for (let i = 2; i < 13; i++) {
		const [x, y] = stem[i + 10];
		const s = 0.095 * (1 - i / 16);
		parts.push(ellipse(x - 0.07, y, s, s * 0.7, -0.5), ellipse(x + 0.07, y, s, s * 0.7, 0.5));
	}
	parts.push(leaf([0.05, 0.6], [0.42, 0.25], ovalW(0.04), { rib: 0 }), leaf([0.06, 0.7], [-0.32, 0.35], ovalW(0.035), { rib: 0 }));
	return any(...parts);
})();

const cosmos: Inside = (u, v) => {
	// eight broad petals with toothed ends, an open middle
	const r = Math.hypot(u, v);
	const a = Math.atan2(v, u);
	const q = (((a * 8) / (2 * PI)) % 1 + 1) % 1;
	const width = Math.pow(Math.sin(PI * q), 0.6);
	const teeth = 0.06 * Math.abs(Math.sin(q * PI * 3));
	if (r < 0.2) return Math.hypot(u, v) > 0.08 || r < 0.05;
	return r < (0.86 - teeth) * (0.4 + 0.6 * width) && width > 0.12;
};

const sunflower: Inside = (u, v) => {
	const r = Math.hypot(u, v);
	const a = Math.atan2(v, u);
	if (r < 0.36) {
		// seeds in a sunflower spiral (holes)
		for (let k = 0; k < 70; k++) {
			const rr = 0.33 * Math.sqrt((k + 0.5) / 70);
			const t = k * 2.39996;
			if (Math.hypot(u - Math.cos(t) * rr, v - Math.sin(t) * rr) < 0.018) return false;
		}
		return true;
	}
	if (r < 0.4) return false;
	const q = (((a * 16) / (2 * PI)) % 1 + 1) % 1;
	const q2 = (((a * 16) / (2 * PI) + 0.5) % 1 + 1) % 1;
	const front = r < 0.4 + 0.52 * Math.pow(Math.sin(PI * q), 1.4);
	const back = r < 0.4 + 0.42 * Math.pow(Math.sin(PI * q2), 1.4) && Math.sin(PI * q) < 0.35;
	return front || back;
};

const bluebell: Inside = (() => {
	const stem = curve([-0.55, 0.94], [-0.45, -0.95], [0.6, -0.8], 24);
	const parts: Inside[] = [taper(stem, 0.028, 0.012)];
	for (const i of [8, 13, 17, 21]) {
		const [x, y] = stem[i];
		const s = 0.34 - i * 0.006;
		const top = y + 0.06;
		parts.push(taper([[x, y], [x, top]], 0.012, 0.012));
		parts.push((u, v) => {
			const t = (v - top) / s;
			if (t < 0 || t > 1.15) return false;
			const hw = s * (0.32 + 0.2 * t + (t > 0.85 ? (t - 0.85) * 1.6 : 0));
			if (t > 1) return Math.abs(u - x) < hw && Math.abs(Math.abs(u - x) - hw * 0.5) > s * 0.12;
			return Math.abs(u - x) < hw;
		});
	}
	return any(...parts);
})();

const dandelionHead: Inside = (u, v) => {
	const [x, y] = [u, v + 0.12];
	if (Math.abs(u) < 0.02 && v > -0.05 && v < 0.94) return true;
	const r = Math.hypot(x, y);
	if (r < 0.09) return true;
	if (r > 0.82) return false;
	const a = Math.atan2(y, x);
	const n = 36;
	const k = Math.round((a / (2 * PI)) * n);
	const ak = (k / n) * 2 * PI;
	const end = 0.68;
	if (r < end) return Math.abs(a - ak) * r < 0.008 + 0.002 * r;
	// a little tuft at each end
	for (const off of [-0.18, 0, 0.18]) {
		const b = ak + off;
		const [ex, ey] = [Math.cos(ak) * end, Math.sin(ak) * end];
		if (segDist(x, y, ex, ey, ex + Math.cos(b) * 0.13, ey + Math.sin(b) * 0.13) < 0.009) return true;
	}
	return false;
};

/** a single dandelion seed: the seed, its stalk and an umbrella of hairs (k: line weight) */
const makeSeed = (k: number): Inside => {
	const parts: Inside[] = [ellipse(0, 0.75, 0.04 * k, 0.15), polyline([[0, 0.6], [0, -0.35]], 0.012 * k)];
	for (let i = 0; i < 13; i++) {
		const a = -PI / 2 + ((i - 6) / 6) * 1.25;
		parts.push(taper(curve([0, -0.35], [Math.cos(a) * 0.35, -0.35 + Math.sin(a) * 0.35], [Math.cos(a) * 0.62, -0.38 + Math.sin(a) * 0.5], 6), 0.012 * k, 0.004 * k));
	}
	return any(...parts);
};
const seed = makeSeed(1);

const branchLeaves: Inside = (() => {
	const twig = curve([-0.85, 0.5], [0, 0.1], [0.75, -0.4], 24);
	const parts: Inside[] = [taper(twig, 0.035, 0.012)];
	for (let i = 3; i < 23; i += 3) {
		const [x, y] = twig[i];
		const side = (i / 3) % 2 ? 1 : -1;
		const [nx, ny] = twig[i + 1];
		const a = Math.atan2(ny - y, nx - x) + side * 0.9;
		const len = 0.46 - i * 0.01;
		parts.push(leaf([x, y], [x + Math.cos(a) * len, y + Math.sin(a) * len], ovalW(len * 0.3, 0.8), { rib: 0.014, stem: 0.03 }));
	}
	parts.push(leaf(twig[24], [0.92, -0.62], ovalW(0.08, 0.8), { rib: 0.012 }));
	return any(...parts);
})();

const berries: Inside = (() => {
	const stem = curve([0.1, -0.9], [-0.1, -0.2], [0.05, 0.2], 12);
	const parts: Inside[] = [taper(stem, 0.02, 0.015)];
	const r = rng(41);
	const shine: Inside[] = [];
	for (let k = 0; k < 9; k++) {
		const a = r() * 2 * PI;
		const d = 0.15 + r() * 0.42;
		const [x, y] = [0.05 + Math.cos(a) * d, 0.42 + Math.sin(a) * d * 0.8];
		const rr = 0.12 + r() * 0.05;
		parts.push(disc(x, y, rr), polyline([[0.05, 0.2], [x, y]], 0.012));
		shine.push(disc(x - rr * 0.35, y - rr * 0.35, rr * 0.25));
	}
	parts.push(leaf([0.08, -0.4], [0.6, -0.65], ovalW(0.12), { rib: 0.012 }), leaf([0.0, -0.25], [-0.55, -0.45], ovalW(0.1), { rib: 0.012 }));
	return minus(any(...parts), ...shine);
})();

const rosemary: Inside = (() => {
	const stem = curve([0, 0.94], [0.15, 0], [-0.08, -0.92], 30);
	const parts: Inside[] = [taper(stem, 0.024, 0.01)];
	for (let i = 1; i < 30; i++) {
		const [x, y] = stem[i];
		const side = i % 2 ? 1 : -1;
		const a = -PI / 2 + side * (0.9 - (i / 30) * 0.4);
		const len = 0.26 * (1 - i / 40);
		parts.push(taper([[x, y], [x + Math.cos(a) * len, y + Math.sin(a) * len]], 0.03, 0.006));
	}
	return any(...parts);
})();

const samara: Inside = (() => {
	// a maple key: a plump seed, and a wing with a thick straight leading edge that widens
	// toward its rounded far end, with a few curved veins fanning out from the seed
	const seedPart = ellipse(-0.44, 0.42, 0.27, 0.19, -0.7);
	const stalk = taper([[-0.62, 0.52], [-0.72, 0.56]], 0.035, 0.02);
	const wing = along([-0.36, 0.36], [0.5, -0.58], (x, s, L) => {
		const t = x / L;
		if (t < 0 || t > 1) return false;
		const end = t > 0.62 ? Math.sqrt(Math.max(0, 1 - ((t - 0.62) / 0.38) ** 2)) : 1;
		const w = (0.16 + 0.44 * Math.sin(Math.min(1, t / 0.62) * (PI / 2))) * end;
		const edge = 0.055 * Math.max(end, 0.3);
		if (s < -edge || s > w) return false;
		if (s < 0) return true; // the leading edge
		// veins leave the leading edge and sweep back across to the trailing edge
		for (const t0 of [0.06, 0.28, 0.5]) {
			const k = (t - t0) / 0.4;
			if (k > 0 && k < 1 && Math.abs(s - w * k ** 0.7) < 0.018) return false;
		}
		return true;
	});
	return any(seedPart, stalk, wing);
})();

const acorn: Inside = (u, v) => {
	// a cap with a criss-cross pattern on top of the nut, and a stalk
	if (Math.abs(u - 0.04) < 0.03 && v < -0.5 && v > -0.85) return true;
	const cap = v < -0.05 && ellipse(0, -0.12, 0.56, 0.42)(u, v) && v > -0.62;
	if (cap) {
		const a = (u + v) * 9;
		const b = (u - v) * 9;
		return Math.abs(a - Math.round(a)) > 0.08 && Math.abs(b - Math.round(b)) > 0.08;
	}
	if (v > -0.05 && v < 0.0) return false;
	const nut = ellipse(0, 0.25, 0.42, 0.62)(u, v) && v > 0;
	return nut && !ellipse(-0.18, 0.25, 0.06, 0.22)(u, v);
};

const poppy: Inside = (u, v) => {
	// four big round petals that overlap, a dark middle with a ring of seeds
	const r = Math.hypot(u, v);
	const a = Math.atan2(v, u);
	if (r < 0.14) return true;
	if (r < 0.24) {
		const k = Math.round(((a + PI) / (2 * PI)) * 12);
		const ak = (k / 12) * 2 * PI - PI;
		return Math.hypot(u - Math.cos(ak) * 0.2, v - Math.sin(ak) * 0.2) < 0.035;
	}
	const petalR = 0.6 + 0.3 * Math.pow(Math.abs(Math.cos(a * 2)), 0.5);
	if (r > petalR) return false;
	// the folds between petals
	const fold = Math.abs(Math.sin(a * 2 + PI / 2));
	return !(fold < 0.06 && r > 0.3) && !(r > 0.26 && r < 0.29);
};

const skeleton: Inside = (() => {
	// a leaf's veins alone: midrib, side veins and a fine net
	const W = (t: number) => 0.38 * Math.sin(PI * Math.pow(t, 0.75));
	return along([0, 0.85], [0, -0.92], (x, s, L) => {
		const t = x / L;
		if (t < 0) return x > -0.12 && Math.abs(s) < 0.025;
		if (t > 1) return false;
		const hw = W(t);
		const as = Math.abs(s);
		if (as > hw) return false;
		if (as > hw - 0.025) return true;
		if (as < 0.025 * (1 - t * 0.6)) return true;
		for (let k = 1; k <= 7; k++) {
			const x0 = (k / 8) * 0.9 * L;
			const w0 = W(Math.min(1, k / 8 + 0.08));
			if (segDist(x, as, x0, 0, x0 + w0 / Math.tan(0.75), w0) < 0.014) return true;
		}
		const nx = x * 16 + s * 5;
		const ny = s * 16 - x * 5;
		return Math.abs(nx - Math.round(nx)) < 0.06 || Math.abs(ny - Math.round(ny)) < 0.06;
	});
})();

const rosebud: Inside = (() => {
	const bud: Inside = (u, v) => {
		const t = (v + 0.85) / 0.75;
		if (t < 0 || t > 1) return false;
		const hw = 0.28 * Math.pow(Math.sin(PI * (0.2 + 0.8 * t)), 0.7) * (0.5 + 0.5 * t);
		if (Math.abs(u) > hw) return false;
		return !(Math.abs(u - (0.1 - t * 0.2)) < 0.014 && t > 0.15 && t < 0.85);
	};
	const sepals: Inside[] = [-1, 1].map((s) => leaf([0, -0.05], [s * 0.32, -0.42], ovalW(0.07, 0.5), { rib: 0 }));
	const stem = taper(curve([0, -0.1], [0.08, 0.45], [-0.05, 0.94], 10), 0.03, 0.025);
	const thorns: Inside[] = [
		taper([[0.04, 0.25], [0.16, 0.18]], 0.03, 0.002),
		taper([[0.0, 0.6], [-0.13, 0.55]], 0.03, 0.002)
	];
	return any(bud, ...sepals, stem, ...thorns, leaf([0.02, 0.45], [0.42, 0.3], ovalW(0.1), { rib: 0.012 }));
})();

const sprigLeaves: Inside = (() => {
	// three slim leaves from one point, like a herb sprig
	const parts: Inside[] = [taper([[0, 0.94], [0, 0.35]], 0.025, 0.02)];
	for (const [a, l] of [
		[-PI / 2, 1.2],
		[-PI / 2 - 0.55, 0.95],
		[-PI / 2 + 0.55, 0.95]
	])
		parts.push(leaf([0, 0.35], [Math.cos(a) * l, 0.35 + Math.sin(a) * l], ovalW(0.14, 0.75), { rib: 0.018, veins: 3, vein: 0.01 }));
	return any(...parts);
})();

const wildflowers: Inside = (() => {
	// a small bunch: three little flowers on stems
	const flower = (cx: number, cy: number, s: number, n: number): Inside => (u, v) => {
		const [x, y] = [(u - cx) / s, (v - cy) / s];
		const r = Math.hypot(x, y);
		if (r < 0.28) return r < 0.2;
		const a = Math.atan2(y, x);
		return r < 0.95 * Math.pow(Math.abs(Math.cos((a * n) / 2)), 0.6) + 0.25;
	};
	return any(
		flower(-0.42, -0.45, 0.3, 5),
		flower(0.15, -0.68, 0.26, 6),
		flower(0.5, -0.2, 0.24, 5),
		taper(curve([-0.42, -0.2], [-0.25, 0.4], [0, 0.94], 10), 0.018, 0.022),
		taper(curve([0.15, -0.45], [0.05, 0.3], [0, 0.94], 10), 0.018, 0.022),
		taper(curve([0.5, 0], [0.15, 0.5], [0, 0.94], 10), 0.018, 0.022),
		leaf([0, 0.85], [-0.4, 0.45], ovalW(0.07), { rib: 0 }),
		leaf([0, 0.8], [0.42, 0.5], ovalW(0.06), { rib: 0 })
	);
})();

const lily: Inside = (() => {
	// a six-petalled star lily with long stamens
	const petals: Inside[] = [];
	for (let k = 0; k < 6; k++) {
		const a = -PI / 2 + (k * PI) / 3 + 0.2;
		petals.push(leaf([0, 0], [Math.cos(a) * 0.9, Math.sin(a) * 0.9], ovalW(0.19, 0.75), { bend: 0.06, rib: 0.014 }));
	}
	const stamens: Inside[] = [];
	for (let k = 0; k < 5; k++) {
		const a = -PI / 2 + (k - 2) * 0.32;
		const [x, y] = [Math.cos(a) * 0.55, Math.sin(a) * 0.55];
		stamens.push(ellipse(x, y, 0.045, 0.025, a));
	}
	const cut: Inside = (u, v) => {
		for (let k = 0; k < 5; k++) {
			const a = -PI / 2 + (k - 2) * 0.32;
			if (segDist(u, v, 0, 0, Math.cos(a) * 0.5, Math.sin(a) * 0.5) < 0.03) return true;
		}
		return false;
	};
	return (u, v) => {
		if (stamens.some((s) => s(u, v))) return true;
		for (let k = 0; k < 5; k++) {
			const a = -PI / 2 + (k - 2) * 0.32;
			if (segDist(u, v, 0, 0, Math.cos(a) * 0.5, Math.sin(a) * 0.5) < 0.01) return true;
		}
		return petals.some((p) => p(u, v)) && !cut(u, v);
	};
})();

const lotus: Inside = (() => {
	// a water-lily side view: layered pointed petals over a flat pad
	const parts: Inside[] = [];
	for (const [a, l, w] of [
		[-PI / 2, 0.85, 0.2],
		[-PI / 2 - 0.5, 0.78, 0.18],
		[-PI / 2 + 0.5, 0.78, 0.18],
		[-PI / 2 - 1.0, 0.7, 0.16],
		[-PI / 2 + 1.0, 0.7, 0.16],
		[-PI / 2 - 1.4, 0.6, 0.14],
		[-PI / 2 + 1.4, 0.6, 0.14]
	])
		parts.push(leaf([0, 0.25], [Math.cos(a) * l, 0.25 + Math.sin(a) * l], ovalW(w, 0.6), { rib: 0.012 }));
	const pad = minus(ellipse(0, 0.5, 0.92, 0.2), ellipse(0, 0.32, 0.6, 0.12), (u, v) => u > 0.55 && Math.abs(v - 0.5 - (u - 0.55) * 0.1) < 0.025);
	return any(pad, ...parts);
})();

// small tips for scatter and vine brushes

const smallLeaf: Inside = leaf([-0.7, 0.7], [0.7, -0.7], ovalW(0.42, 0.85), { rib: 0.035, stem: 0.2 });
const vineTip: Inside = (() => {
	// a run of stem left to right with one leaf on top and one tendril below
	const stem = (u: number, v: number) => Math.abs(v - 0.15 * Math.sin(u * PI)) < 0.06 && Math.abs(u) <= 1;
	const lf = leaf([-0.1, 0.0], [0.45, -0.85], ovalW(0.24, 0.8), { rib: 0.03 });
	const tendril: Inside = (u, v) => {
		const [x, y] = [u + 0.45, v - 0.42];
		const r = Math.hypot(x, y);
		const a = Math.atan2(y, x);
		let d = (r / 0.04 - a) % (2 * PI);
		if (d < 0) d += 2 * PI;
		return r < 0.3 && Math.min(d, 2 * PI - d) * 0.04 < 0.022;
	};
	return any(stem, lf, tendril, polyline([[-0.45, 0.15], [-0.2, 0.15]], 0.025));
})();
const ivyVine: Inside = (() => {
	const stem = (u: number, v: number) => Math.abs(v - 0.3 + 0.1 * Math.cos(u * PI)) < 0.05 && Math.abs(u) <= 1;
	const small = (cx: number, cy: number, s: number, a: number): Inside => turn((u, v) => ivy(u / s - cx / s, v / s - cy / s), a);
	return any(stem, small(0.0, -0.3, 0.55, 0), polyline([[0, 0.2], [0, -0.05]], 0.03));
})();
const fernTip: Inside = (u, v) => {
	// one rung of a fern: a pair of leaflets left and right of the line
	if (Math.abs(v) < 0.05) return true;
	const lf = leaf([0, 0], [0.4, -0.88], ovalW(0.2, 0.7), { rib: 0 });
	const rf = leaf([0, 0], [0.4, 0.88], ovalW(0.2, 0.7), { rib: 0 });
	return lf(u, v) || rf(u, v);
};
const berryVine: Inside = any(
	(u, v) => Math.abs(v + 0.1 * Math.sin(u * PI)) < 0.05 && Math.abs(u) <= 1,
	polyline([[0.2, 0], [0.35, 0.35]], 0.025),
	disc(0.38, 0.55, 0.2),
	disc(0.0, 0.62, 0.16),
	polyline([[0.05, 0], [0.0, 0.45]], 0.025),
	leaf([-0.4, 0.05], [-0.1, -0.75], ovalW(0.17), { rib: 0.025 })
);
const garland: Inside = any(
	(u, v) => Math.abs(v - 0.2 * Math.cos(u * PI)) < 0.05 && Math.abs(u) <= 1,
	(u, v) => {
		const [x, y] = [u / 0.42, (v + 0.32) / 0.42];
		const r = Math.hypot(x, y);
		return r < 0.25 || (r < 0.95 * Math.pow(Math.abs(Math.cos(Math.atan2(y, x) * 2.5)), 0.7) + 0.15 && r > 0.33);
	},
	leaf([0.25, 0.25], [0.8, 0.55], ovalW(0.14), { rib: 0.02 }),
	leaf([-0.25, 0.25], [-0.8, 0.55], ovalW(0.14), { rib: 0.02 })
);
const thornTip: Inside = any(
	(u, v) => Math.abs(v) < 0.07 && Math.abs(u) <= 1,
	taper([[-0.3, -0.05], [0.0, -0.45]], 0.09, 0.005),
	taper([[0.5, 0.05], [0.8, 0.42]], 0.09, 0.005)
);
const needleTip: Inside = (u, v) => {
	if (Math.abs(v) < 0.04) return true;
	for (const x0 of [-0.75, -0.25, 0.25, 0.75])
		for (const s of [-1, 1]) if (segDist(u, v, x0, 0, x0 + 0.35, s * 0.85) < 0.05 - 0.02 * Math.abs(v)) return true;
	return false;
};
const lavenderUp: Inside = place2(lavender, 1);
function place2(f: Inside, k: number): Inside {
	return (u, v) => f(u / k, v / k);
}

// ---- grains ----

const MOSS = grainPic('moss', 'moss grain', (x, y) => {
	const w = worley(x, y, 128, 16, 3);
	const n = fbm(x, y, 128, 8, 3, 0.55, 9);
	return Math.pow(1 - w, 1.6) * 0.8 + n * 0.35 - 0.1;
});
/** branching veins: a few long wandering veins across the tile, side veins off them and
 * finer veins off those, plus a faint fine net between (all wrapping at 128 px) */
const veinField = (() => {
	const r = rng(31);
	const segs: number[][] = []; // x0, y0, x1, y1, half-width
	let side = 1;
	const grow = (x: number, y: number, a: number, len: number, w: number, depth: number) => {
		const step = 3;
		for (let d = 0; d < len; d += step) {
			const [nx, ny] = [x + Math.cos(a) * step, y + Math.sin(a) * step];
			segs.push([x, y, nx, ny, w * (1 - (0.5 * d) / len)]);
			// side veins at fairly even steps, alternating sides, like a leaf's
			if (depth === 0 && d % 21 === 0 && d > 0) {
				side = -side;
				grow(x, y, a + side * (0.7 + r() * 0.2), 30 + r() * 14, w * 0.55, 1);
			} else if (depth === 1 && d > 6 && r() < 0.06) grow(x, y, a + (r() < 0.5 ? -1 : 1) * 0.8, 10 + r() * 6, w * 0.6, 2);
			[x, y] = [nx, ny];
			a += (r() - 0.5) * 0.18;
		}
	};
	for (let k = 0; k < 2; k++) grow(k * 64 + r() * 20, r() * 128, -0.7 + (r() - 0.5) * 0.2, 180, 1.3, 0);
	// bounds for a quick reject
	const box = segs.map(([x0, y0, x1, y1, w]) => [Math.min(x0, x1) - w - 1, Math.min(y0, y1) - w - 1, Math.max(x0, x1) + w + 1, Math.max(y0, y1) + w + 1]);
	return (px: number, py: number) => {
		let ink = 0;
		for (let i = 0; i < segs.length; i++) {
			const [x0, y0, x1, y1, w] = segs[i];
			const b = box[i];
			for (const ox of [-128, 0, 128])
				for (const oy of [-128, 0, 128]) {
					const [u, v] = [px + ox, py + oy];
					if (u < b[0] || u > b[2] || v < b[1] || v > b[3]) continue;
					ink = Math.max(ink, Math.min(1, Math.max(0, w + 0.5 - segDist(u, v, x0, y0, x1, y1))));
				}
		}
		return ink;
	};
})();
const VEINS = grainPic('leaf-veins', 'leaf vein grain', (x, y) => {
	const fine = worley(x, y, 128, 12, 5, true);
	const net = Math.max(0, 1 - fine / 0.035) * 0.3;
	return 1 - Math.min(1, Math.max(veinField(x + 0.5, y + 0.5) * 0.95, net));
});

// ---- the pack ----

const OAK = tipPic('oak-small', 'oak leaf (scatter)', turn(oak, 0.6));
const PETAL = tipPic('petal-small', 'petal (scatter)', petal);
const BLOSSOM = tipPic('blossom-small', 'blossom (scatter)', blossom, 2);
const GINKGO = tipPic('ginkgo-small', 'ginkgo (scatter)', ginkgo);
const SLEAF = tipPic('round-leaf', 'small leaf', smallLeaf);
const SEED = tipPic('seed-small', 'seed (scatter)', makeSeed(2.6));
const VINE = tipPic('vine', 'vine segment', vineTip);
const IVYV = tipPic('ivy-vine', 'ivy vine segment', ivyVine);
const FERN = tipPic('fern-rung', 'fern rung', fernTip);
const BERRY = tipPic('berry-vine', 'berry vine segment', berryVine);
const GARL = tipPic('garland', 'garland segment', garland);
const THORN = tipPic('thorn', 'thorn stem segment', thornTip);
const NEEDLE = tipPic('needle', 'needle sprig segment', needleTip);
const LAV = tipPic('lavender-small', 'lavender (scatter)', lavenderUp);
const CLOVER = tipPic('clover-small', 'clover (scatter)', clover);

const brushes: BrushDef[] = [
	st('oak-leaf', 'Oak leaf stamp', 'An oak leaf with rounded lobes, a midrib and a stem.', oak),
	st('maple-leaf', 'Maple leaf stamp', 'A five-pointed, saw-edged leaf with veins from the stem.', maple, 24, 2),
	st('fern-frond', 'Fern frond stamp', 'A whole fern frond: a curved stalk with leaflets that shrink to the tip.', fern, 26, 2),
	st('ginkgo-leaf', 'Ginkgo leaf stamp', 'A fan-shaped ginkgo leaf, notched in the middle, with fine veins.', ginkgo),
	st('willow-sprig', 'Willow sprig stamp', 'A drooping twig of long, narrow willow leaves.', willow, 26, 2),
	st('split-leaf', 'Split leaf stamp', 'A big round tropical leaf with slits and holes.', monstera),
	st('eucalyptus', 'Eucalyptus stem stamp', 'A stem of round, coin-like eucalyptus leaves in pairs.', eucalyptus, 26, 2),
	st('ivy-leaf', 'Ivy leaf stamp', 'A five-lobed ivy leaf with pale veins.', ivy),
	st('palm-frond', 'Palm frond stamp', 'An arching palm frond with long narrow leaflets.', palm, 28, 2),
	st('birch-leaf', 'Birch leaf stamp', 'An oval leaf with a fine saw-toothed edge and straight veins.', birch),
	st('heart-leaf', 'Heart-shaped leaf stamp', 'A heart-shaped linden leaf with a stem.', linden),
	st('clover', 'Three-leaf clover stamp', 'A clover of three heart-shaped leaflets on a stalk.', clover),
	st('holly-leaf', 'Holly leaf stamp', 'A glossy holly leaf with spiky points along its edges.', holly),
	st('leaf-skeleton', 'Leaf skeleton stamp', 'Just the veins of a leaf: midrib, side veins and a fine net.', skeleton, 24, 2),
	st('herb-sprig', 'Herb sprig stamp', 'Three slim leaves from one stem, like a sprig of sage.', sprigLeaves),
	st('leafy-branch', 'Leafy branch stamp', 'A twig with leaves on alternate sides.', branchLeaves, 28, 2),
	st('rosemary', 'Rosemary sprig stamp', 'A stem thick with short, needle-like leaves.', rosemary, 24, 2),
	st('berry-sprig', 'Berry sprig stamp', 'A cluster of shiny round berries with two leaves.', berries),
	st('cherry-blossom', 'Cherry blossom stamp', 'A five-petalled blossom with notched petals and stamens.', blossom, 22, 2),
	st('tulip', 'Tulip stamp', 'A tulip cup with three points, on a stem with one leaf.', tulip),
	st('rose', 'Open rose stamp', 'A rose seen from above: overlapping petals round a tightly curled middle.', rose),
	st('rosebud', 'Rosebud stamp', 'A closed rosebud on a thorny stem with a leaf.', rosebud),
	st('lavender', 'Lavender sprig stamp', 'A stalk of lavender with little flowers stacked to the tip.', lavender, 26, 2),
	st('cosmos', 'Cosmos flower stamp', 'Eight broad petals with toothed ends around an open middle.', cosmos),
	st('sunflower', 'Sunflower stamp', 'A sunflower: two rings of petals and a spiral of seeds.', sunflower, 26, 2),
	st('bluebell', 'Bluebell stamp', 'An arching stem hung with little bells.', bluebell, 26, 2),
	st('poppy', 'Poppy stamp', 'A four-petalled poppy with a ring of seeds in the middle.', poppy),
	st('star-lily', 'Star lily stamp', 'A six-petalled lily with long stamens.', lily, 24, 2),
	st('water-lily', 'Water lily stamp', 'A water lily seen from the side, sitting on its pad.', lotus, 26, 2),
	st('wildflower-bunch', 'Wildflower bunch stamp', 'Three little flowers on stems, with leaves.', wildflowers, 24, 2),
	st('dandelion-clock', 'Dandelion clock stamp', 'A dandelion gone to seed: a round puff of seeds on a stalk.', dandelionHead, 26, 2),
	st('dandelion-seed', 'Dandelion seed stamp', 'A single floating dandelion seed with its umbrella of hairs.', seed, 20),
	st('maple-key', 'Maple key stamp', 'A winged maple seed that spins as it falls.', samara),
	st('acorn', 'Acorn stamp', 'An acorn in its textured cap, with a stalk.', acorn, 20),

	// scatters
	brush({ pack: P, slug: 'autumn-leaves', name: 'Autumn leaf scatter', description: 'Oak leaves tumbling along the stroke, turned every way, in warm varied tones.',
		size: 14, spacing: 0.45, scatter: 2.2, spin: true, sizeRandom: 0.5, jitter: { hue: 0.35, light: 0.25 }, texture: { tip: OAK } }),
	brush({ pack: P, slug: 'petal-scatter', name: 'Falling petals', description: 'Soft petals blown along the stroke, for blossom showers.',
		size: 9, spacing: 0.5, scatter: 3, spin: true, sizeRandom: 0.5, jitter: { light: 0.2, sat: 0.15 }, texture: { tip: PETAL } }),
	brush({ pack: P, slug: 'blossom-scatter', name: 'Blossom branch scatter', description: 'Clusters of cherry blossoms for painting flowering branches.',
		size: 10, spacing: 0.6, scatter: 1.4, spin: true, sizeRandom: 0.45, jitter: { light: 0.25 }, texture: { tip: BLOSSOM } }),
	brush({ pack: P, slug: 'ginkgo-scatter', name: 'Ginkgo leaf scatter', description: 'Little fan-shaped ginkgo leaves strewn on the ground.',
		size: 11, spacing: 0.5, scatter: 2.4, spin: true, sizeRandom: 0.4, jitter: { light: 0.15 }, texture: { tip: GINKGO } }),
	brush({ pack: P, slug: 'leaf-pile', name: 'Leaf litter', description: 'Dense small leaves packed together: for leaf piles, hedges and forest floors.',
		size: 7, spacing: 1.2, scatter: 1.6, spin: true, sizeRandom: 0.5, jitter: { light: 0.35, hue: 0.1 }, texture: { tip: SLEAF } }),
	brush({ pack: P, slug: 'clover-patch', name: 'Clover patch', description: 'Little clovers scattered in a patch of lawn.',
		size: 8, spacing: 0.8, scatter: 2, spin: true, sizeRandom: 0.4, jitter: { light: 0.25 }, texture: { tip: CLOVER } }),
	brush({ pack: P, slug: 'seed-drift', name: 'Drifting seeds', description: 'Dandelion seeds floating on the wind, far apart.',
		size: 18, spacing: 0.35, scatter: 2.5, spin: true, sizeRandom: 0.4, texture: { tip: SEED } }),
	brush({ pack: P, slug: 'lavender-row', name: 'Lavender row', description: 'Upright lavender stalks along the stroke, for a border of lavender.',
		size: 16, spacing: 0.7, scatter: 0.4, sizeRandom: 0.4, jitter: { light: 0.15, hue: 0.08 }, texture: { tip: LAV } }),

	// vines and lines
	brush({ pack: P, slug: 'leafy-vine', name: 'Leafy vine', description: 'A winding stem with a leaf and a curly tendril at every step: draw a vine in one stroke.',
		size: 14, spacing: 0.5, follow: true, followFull: true, angle: 0, smoothing: 1.5, texture: { tip: VINE } }),
	brush({ pack: P, slug: 'ivy-vine', name: 'Climbing ivy', description: 'A creeping stem of ivy leaves that follows your stroke.',
		size: 14, spacing: 0.55, follow: true, followFull: true, angle: 0, smoothing: 1.5, sizeRandom: 0.2, texture: { tip: IVYV } }),
	brush({ pack: P, slug: 'fern-line', name: 'Fern line', description: 'Draw a fern frond of any curve: leaflets grow left and right of the line.',
		size: 12, spacing: 1.1, follow: true, followFull: true, angle: 0, sizePressure: 0.8, smoothing: 1.5, texture: { tip: FERN } }),
	brush({ pack: P, slug: 'berry-vine', name: 'Berry vine', description: 'A stem hung with berries and leaves, for wreaths and borders.',
		size: 14, spacing: 0.5, follow: true, followFull: true, angle: 0, smoothing: 1.5, texture: { tip: BERRY } }),
	brush({ pack: P, slug: 'flower-garland', name: 'Flower garland', description: 'A garland of little flowers and leaves along the stroke.',
		size: 15, spacing: 0.5, follow: true, followFull: true, angle: 0, smoothing: 1.5, jitter: { hue: 0.2 }, texture: { tip: GARL } }),
	brush({ pack: P, slug: 'thorny-stem', name: 'Thorny stem', description: 'A rose stem with sharp thorns, for brambles and briars.',
		size: 9, spacing: 0.5, follow: true, followFull: true, angle: 0, smoothing: 1.2, texture: { tip: THORN } }),
	brush({ pack: P, slug: 'needle-sprig', name: 'Needle sprig line', description: 'A twig thick with fine needles, for herbs and evergreen sprigs.',
		size: 10, spacing: 0.55, follow: true, followFull: true, angle: 0, sizePressure: 0.6, smoothing: 1.2, texture: { tip: NEEDLE } }),
	brush({ pack: P, slug: 'flower-stems', name: 'Flower stems', description: 'A bunch of thin, slightly wavy stems in one stroke, for bouquets.',
		size: 1.2, sizePressure: 0.3, opacityPressure: 0.2, texture: { strands: { count: 7, spread: 18, wobble: 0.45, taper: 0.7 } } }),

	// textures
	brush({ pack: P, slug: 'moss', name: 'Moss texture', description: 'Soft, cushiony moss with little clumps, for stones and tree trunks.',
		base: 'soft', size: 24, spacing: 3, opacity: 0.85, texture: { grain: MOSS, grainScale: 1, grainStrength: 0.9 } }),
	brush({ pack: P, slug: 'leaf-veins', name: 'Leaf vein shader', description: 'Shading that shows a net of leaf veins, for close-ups of leaves.',
		base: 'soft', size: 26, spacing: 3, opacity: 0.8, texture: { grain: VEINS, grainScale: 1.2, grainStrength: 0.85 } }),
];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Botanical',
		description: 'Leaves, ferns, petals, blossoms and flowers to stamp, scatter and draw as vines.',
		textures: TEX,
		brushes
	}
];
