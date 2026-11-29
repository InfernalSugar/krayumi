/**
 * Animals and tracks: paw prints, tracks, feathers, shells, bones, insects and coat textures.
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

const P = 'animals-tracks';
type Pt = number[];
const PI = Math.PI;

// ---- picture helpers ----

const TEX: TextureDef[] = [];
const tipPic = (slug: string, name: string, f: Inside, ss = 3) => {
	TEX.push({ id: `${P}-${slug}`, name: `Animals ${name}`, kind: 'tip', size: 128, draw: () => drawShape(f, 128, ss) });
	return `${P}-${slug}`;
};
const grainPic = (slug: string, name: string, f: (x: number, y: number) => number, size = 128) => {
	TEX.push({ id: `${P}-${slug}`, name: `Animals ${name}`, kind: 'grain', size, draw: () => drawField(f, size) });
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

const blobs = (list: number[][]): Inside => any(...list.map(([x, y, r]) => disc(x, y, r)));
/** `f` scaled by k about the middle and moved to (dx, dy) */
const at = (f: Inside, k: number, dx = 0, dy = 0): Inside => (u, v) => f((u - dx) / k, (v - dy) / k);

// ---- paw prints (toes up) ----

const catPaw: Inside = (() => {
	// a pad with three lobes at the bottom, four round toes, no claws
	const pad: Inside = (u, v) => {
		if (!ellipse(0, 0.3, 0.46, 0.36)(u, v)) return false;
		// the lobes: two notches along the bottom edge
		return !(v > 0.6 - 0.0 && (Math.abs(u - 0.15) < (v - 0.58) * 0.8 || Math.abs(u + 0.15) < (v - 0.58) * 0.8));
	};
	return any(pad, ellipse(-0.6, -0.15, 0.15, 0.19, -0.3), ellipse(-0.22, -0.5, 0.16, 0.2, -0.1), ellipse(0.22, -0.5, 0.16, 0.2, 0.1), ellipse(0.6, -0.15, 0.15, 0.19, 0.3));
})();
const geckoFoot: Inside = (() => {
	// a small palm, five thin splayed toes, a round pad at each tip
	const [cx, cy] = [0, 0.38];
	const parts: Inside[] = [ellipse(cx, cy, 0.22, 0.19)];
	for (const a of [-1.25, -0.62, 0, 0.62, 1.25]) {
		const len = a === 0 ? 0.72 : Math.abs(a) < 1 ? 0.7 : 0.6;
		const [tx, ty] = [cx + Math.sin(a) * len, cy - Math.cos(a) * len];
		const [mx, my] = [cx + Math.sin(a * 1.08) * len * 0.55, cy - Math.cos(a * 1.08) * len * 0.55];
		parts.push(taper(curve([cx, cy], [mx, my], [tx, ty], 8), 0.065, 0.045), disc(tx, ty, 0.11));
	}
	return any(...parts);
})();
const dogPaw: Inside = (() => {
	const pad: Inside = (u, v) => v > 0.0 && v < 0.65 && Math.abs(u) < 0.42 * (1 - Math.pow(Math.abs(v - 0.32) / 0.34, 2) * 0.4) && v < 0.6 - Math.abs(u) * 0.5 + 0.1;
	const toe = (x: number, y: number, a: number): Inside =>
		any(ellipse(x, y, 0.14, 0.2, a), taper([[x + Math.sin(a) * 0.17, y - Math.cos(a) * 0.17], [x + Math.sin(a) * 0.33, y - Math.cos(a) * 0.33]], 0.04, 0.005));
	return any(pad, toe(-0.5, -0.12, -0.45), toe(-0.17, -0.42, -0.12), toe(0.17, -0.42, 0.12), toe(0.5, -0.12, 0.45));
})();
const bearPaw: Inside = (() => {
	// a wide palm pad, five separate oval toe pads in a shallow arc above it, short claws
	const pad = minus(ellipse(0, 0.36, 0.64, 0.32), ellipse(0, -0.02, 0.5, 0.08));
	const toes: Inside[] = [];
	for (let i = 0; i < 5; i++) {
		const x = -0.6 + i * 0.3;
		const y = -0.3 + 0.2 * (x / 0.6) ** 2;
		const a = x * 0.5; // the outer toes lean outward a little
		toes.push(ellipse(x, y, 0.115, 0.15, a));
		const [dx, dy] = [Math.sin(a), -Math.cos(a)];
		toes.push(taper([[x + dx * 0.13, y + dy * 0.13], [x + dx * 0.3, y + dy * 0.3]], 0.035, 0.008));
	}
	return (u, v) => Math.hypot(u, v) < 0.95 && (pad(u, v) || toes.some((t) => t(u, v)));
})();
const rabbit: Inside = any(
	ellipse(-0.28, -0.35, 0.16, 0.5, 0.1),
	ellipse(0.28, -0.35, 0.16, 0.5, -0.1),
	ellipse(-0.08, 0.38, 0.13, 0.17),
	ellipse(0.05, 0.75, 0.13, 0.17)
);
const deerHoof: Inside = (() => {
	const half = (s: number): Inside => (u, v) => {
		const x = s * u;
		if (x < 0.05) return false;
		// a teardrop half: rounded at the heel, pointed at the toe
		const t = (v + 0.85) / 1.65;
		if (t < 0 || t > 1) return false;
		const w = 0.42 * Math.pow(Math.sin(PI * Math.pow(t, 0.7)), 0.8);
		return x < 0.05 + w && x > 0.05 + w * 0.1 * (1 - t);
	};
	return any(half(1), half(-1));
})();
const frogSides = polyline(curve([0, -0.12], [0.06, 0.3], [0.34, 0.62], 10), 0.04);
const frogCleft = ellipse(0, 0.42, 0.035, 0.13);
const horseHoof: Inside = (u, v) => {
	// a solid, rounded hoof, broad at the toe, with the V of the frog grooved in from the heel
	const e = (u / (0.8 - 0.1 * Math.max(0, v))) ** 2 + ((v + 0.04) / 0.74) ** 2;
	if (e >= 1 || v > 0.6) return false;
	if (frogSides(Math.abs(u), v)) return false; // the frog's curved sides
	return !frogCleft(u, v); // and the little cleft down its middle
};
const birdTrack: Inside = any(
	taper([[0, 0.25], [0, -0.85]], 0.06, 0.02),
	taper([[0, 0.25], [-0.62, -0.5]], 0.06, 0.02),
	taper([[0, 0.25], [0.62, -0.5]], 0.06, 0.02),
	taper([[0, 0.25], [0, 0.85]], 0.06, 0.025),
	disc(0, 0.25, 0.1)
);
const duckFoot: Inside = (() => {
	const toes = [
		[-0.62, -0.6],
		[0, -0.88],
		[0.62, -0.6]
	];
	const web: Inside = (u, v) => {
		if (!polygon([[0, 0.55], toes[0], [-0.3, -0.42], toes[1], [0.3, -0.42], toes[2]])(u, v)) return false;
		return true;
	};
	return any(web, ...toes.map(([x, y]) => taper([[0, 0.55], [x, y]], 0.07, 0.04)), taper([[0, 0.5], [0, 0.88]], 0.07, 0.05));
})();
const footprint: Inside = (() => {
	// a right foot: a broad ball, a narrow arch, a round heel and five toes
	const sole = any(
		ellipse(0.04, -0.22, 0.32, 0.3),
		ellipse(-0.02, 0.58, 0.23, 0.3),
		polygon([
			[-0.26, -0.2],
			[0.34, -0.2],
			[0.12, 0.55],
			[-0.24, 0.55]
		])
	);
	return any(sole, ellipse(-0.2, -0.66, 0.12, 0.14), ellipse(0.03, -0.72, 0.08, 0.09), ellipse(0.18, -0.67, 0.07, 0.08), ellipse(0.31, -0.58, 0.06, 0.07), ellipse(0.4, -0.45, 0.05, 0.06));
})();
const bootPrint: Inside = (u, v) => {
	const front = ellipse(0, -0.35, 0.36, 0.56)(u, v) && v < 0.15;
	const heel = v > 0.35 && v < 0.92 && Math.abs(u) < 0.3 - Math.max(0, v - 0.8) * 1.5;
	if (!front && !heel) return false;
	// tread: bars across the sole
	const k = v * 7.5;
	return Math.abs(k - Math.round(k)) > 0.18 || (heel && Math.abs(u) > 0.24) || (front && ((u / 0.36) ** 2 + ((v + 0.35) / 0.56) ** 2 > 0.75));
};
const raccoon: Inside = (() => {
	const palm = ellipse(0, 0.35, 0.36, 0.3);
	const fingers: Inside[] = [];
	for (let i = 0; i < 5; i++) {
		const a = -1.1 + i * 0.55;
		const [x0, y0] = [Math.sin(a) * 0.32, 0.25 - Math.cos(a) * 0.2];
		const [x1, y1] = [Math.sin(a) * 0.78, 0.2 - Math.cos(a) * 0.78];
		fingers.push(taper([[x0, y0], [x1, y1]], 0.09, 0.07), disc(x1, y1, 0.1));
	}
	return any(palm, ...fingers);
})();

// ---- feathers, fish, shells, bones ----

const feather: Inside = (() => {
	const spine = curve([-0.62, 0.72], [0.0, 0.15], [0.62, -0.72], 20);
	const quill = taper(spine, 0.03, 0.01);
	const splits = [0.3, 0.55, 0.72];
	return (u, v) => {
		if (quill(u, v)) return true;
		// the vane, in the frame of the straight line from end to end
		const [ax, ay, bx, by] = [-0.62, 0.72, 0.62, -0.72];
		const L = Math.hypot(bx - ax, by - ay);
		const [dx, dy] = [(bx - ax) / L, (by - ay) / L];
		const x = ((u - ax) * dx + (v - ay) * dy) / L;
		const s = -(u - ax) * dy + (v - ay) * dx;
		if (x < 0.2 || x > 1) return false;
		const w = 0.3 * Math.pow(Math.sin(PI * ((x - 0.2) / 0.8) ** 0.7), 0.8);
		const c = 0.07 * Math.sin(PI * x);
		const ss = s + c;
		if (Math.abs(ss) > w || Math.abs(ss) < 0.025) return false;
		// a few splits in the vane, slanting back
		return !splits.some((x0, i) => Math.abs(x - x0 + Math.abs(ss) * 0.9) < 0.012 && (i % 2 ? ss > 0 : ss < 0));
	};
})();
const plume: Inside = (() => {
	const spine = curve([0.1, 0.92], [-0.35, 0], [0.25, -0.85], 20);
	const parts: Inside[] = [taper(spine, 0.03, 0.008)];
	for (let i = 6; i < 20; i++) {
		const [x, y] = spine[i];
		const len = 0.38 * Math.sin(PI * ((i - 4) / 17));
		for (const sd of [-1, 1]) {
			const a = -PI / 2 + sd * 1.1 + 0.3;
			const end = [x + Math.cos(a) * len, y + Math.sin(a) * len + 0.15];
			parts.push(taper(curve([x, y], [x + Math.cos(a) * len * 0.6, y + Math.sin(a) * len * 0.6 - 0.05], end, 6), 0.022, 0.006));
		}
	}
	return any(...parts);
})();
const fish: Inside = (u, v) => {
	const body = ellipse(-0.1, 0, 0.62, 0.36)(u, v);
	const tail = polygon([
		[0.42, 0],
		[0.92, -0.38],
		[0.8, 0],
		[0.92, 0.38]
	])(u, v);
	const fin = polygon([
		[-0.25, -0.3],
		[0.05, -0.55],
		[0.2, -0.28]
	])(u, v);
	if (!(body || tail || fin)) return false;
	if (disc(-0.48, -0.08, 0.06)(u, v)) return false;
	if (Math.abs(Math.hypot(u + 0.62, v) - 0.3) < 0.02 && u > -0.42) return false;
	// rows of scale arcs
	if (body && u > -0.25 && u < 0.4) {
		const [i, j] = [Math.floor((u + 0.25) / 0.14), Math.floor((v + 0.4) / 0.14)];
		const cx = -0.25 + i * 0.14;
		const cy = -0.4 + (j + 0.5 + (i % 2) * 0.5) * 0.14;
		if (Math.abs(Math.hypot(u - cx, v - cy) - 0.08) < 0.012 && u > cx) return false;
	}
	return true;
};
const snail: Inside = (() => {
	const shell: Inside = (u, v) => {
		const [x, y] = [u - 0.15, v + 0.1];
		const r = Math.hypot(x, y);
		if (r > 0.58) return false;
		const a = Math.atan2(y, x);
		const b = 0.58 / (2 * PI * 2.6);
		let d = (r / b - a) % (2 * PI);
		if (d < 0) d += 2 * PI;
		return d > 0.6 || r < 0.05;
	};
	const body: Inside = (u, v) => {
		if (v < 0.35 || v > 0.62) return false;
		const t = (u + 0.92) / 1.82;
		if (t < 0 || t > 1) return false;
		const top = 0.35 + 0.18 * Math.pow(t, 3) - (t < 0.18 ? 0.25 * (1 - t / 0.18) : 0);
		return v > top;
	};
	return any(shell, body, taper([[-0.72, 0.25], [-0.82, -0.12]], 0.025, 0.02), taper([[-0.62, 0.3], [-0.6, -0.05]], 0.025, 0.02), disc(-0.82, -0.14, 0.05), disc(-0.6, -0.07, 0.05));
})();
const scallop: Inside = (u, v) => {
	const [x, y] = [u, v - 0.6];
	const r = Math.hypot(x, y);
	const a = Math.atan2(x, -y);
	if (Math.abs(a) > 1.2 || r > 1.35 || y > 0) {
		// the hinge's little wings
		return v > 0.45 && v < 0.82 && Math.abs(u) < 0.32 && !(Math.abs(u) < 0.08 && v > 0.75);
	}
	const edge = 1.35 - 0.05 * Math.abs(Math.sin(a * 6.5));
	if (r > Math.min(edge, 1.5) || Math.hypot(u, v) > 0.95) return false;
	// ribs from the hinge
	return Math.abs(Math.sin(a * 6.5)) > 0.13 || r < 0.25;
};
const conch: Inside = (u, v) => {
	// a spiral seashell standing on its point: a pointed spire of whorls, each bulging a
	// little, with curved, slanted seams; a big body whorl with the opening flaring out right
	const t = (v + 0.9) / 1.8; // 0 at the spire's tip, 1 at the bottom
	if (t < 0 || t > 1) return false;
	const whorls = 4;
	const spireEnd = 0.52;
	let wl: number;
	let wr: number;
	if (t < spireEnd) {
		const ph = ((t / spireEnd) * whorls) % 1; // 0…1 down one whorl
		const w = 0.42 * Math.pow(t / spireEnd, 0.9) * (0.88 + 0.12 * Math.sin(PI * ph));
		[wl, wr] = [w, w];
	} else {
		const s = (t - spireEnd) / (1 - spireEnd); // 0…1 down the body whorl
		const body = Math.sin(PI * Math.min(1, 0.5 + s * 0.75));
		wl = 0.42 + 0.1 * Math.sin(PI * Math.min(1, s * 1.4)) - 0.3 * Math.max(0, s - 0.6) / 0.4;
		wr = 0.42 + 0.34 * Math.sin(PI * Math.min(1, s * 1.15)) * (0.6 + 0.4 * body);
		if (s > 0.85) wr *= 1 - (s - 0.85) * 3; // narrowing to the short canal at the bottom
	}
	if (u < -wl || u > wr) return false;
	// the opening: a long hollow on the right of the body whorl, inside a thick lip
	if (t > 0.6 && ellipse(0.3, 0.42, 0.17, 0.32, -0.15)(u, v)) return false;
	// curved, slanted seams between the whorls
	const x = u / 0.42;
	for (let i = 1; i <= whorls; i++) {
		const y0 = -0.9 + 1.8 * spireEnd * (i / whorls);
		if (Math.abs(v - (y0 + 0.1 * x - 0.05 * x * x)) < 0.022 && Math.abs(u) < wl * 0.98) return false;
	}
	return true;
};
const bone: Inside = any(rect(0, 0, 0.55, 0.12, -0.5), ...[[-1, -1], [-1, 1], [1, -1], [1, 1]].map(([s, k]) => {
	const [c, sn] = [Math.cos(-0.5), Math.sin(-0.5)];
	const [x, y] = [s * 0.58, k * 0.11];
	return disc(x * c - y * sn, x * sn + y * c, 0.17);
}));
const fishBones: Inside = (u, v) => {
	if (Math.abs(v) < 0.025 && u > -0.4 && u < 0.62) return true;
	// the head: an outline with an eye
	const head = (u + 0.62) ** 2 / 0.09 + v * v / 0.08 < 1 && u < -0.38;
	if (head) return !((u + 0.62) ** 2 / 0.06 + v * v / 0.05 < 1) || disc(-0.68, -0.06, 0.05)(u, v);
	for (let i = 0; i < 6; i++) {
		const x = -0.28 + i * 0.15;
		const h = 0.32 * (1 - i / 9);
		if (segDist(u, Math.abs(v), x, 0, x + 0.08, h) < 0.022) return true;
	}
	return polygon([
		[0.6, 0],
		[0.92, -0.3],
		[0.82, 0],
		[0.92, 0.3]
	])(u, v);
};

// ---- insects ----

const swallowtail: Inside = (() => {
	const wings = (s: number): Inside =>
		any(
			ellipse(s * 0.42, -0.32, 0.46, 0.27, s * -0.45),
			ellipse(s * 0.3, 0.25, 0.3, 0.22, s * 0.6),
			taper([[s * 0.38, 0.35], [s * 0.45, 0.85]], 0.07, 0.035)
		);
	const spots = blobs([
		[0.6, -0.48, 0.07],
		[-0.6, -0.48, 0.07],
		[0.38, -0.22, 0.05],
		[-0.38, -0.22, 0.05],
		[0.36, 0.28, 0.06],
		[-0.36, 0.28, 0.06]
	]);
	const veins: Inside = (u, v) => segDist(Math.abs(u), v, 0.08, -0.05, 0.75, -0.55) < 0.015;
	return any(
		minus(any(wings(1), wings(-1)), spots, veins, (u, v) => Math.abs(u) < 0.09),
		ellipse(0, 0.05, 0.05, 0.42),
		taper([[0, -0.32], [-0.18, -0.78]], 0.015, 0.012),
		taper([[0, -0.32], [0.18, -0.78]], 0.015, 0.012),
		disc(-0.18, -0.8, 0.03),
		disc(0.18, -0.8, 0.03)
	);
})();
const moth: Inside = (() => {
	// seen from above at rest: triangular forewings swept back from the shoulders, the
	// hindwings peeking out behind them, small eye spots, a long body, feathery feelers
	const fore = (s: number) =>
		polygon([...curve([0.07, -0.36], [0.55, -0.36], [0.88, 0.0], 10), ...curve([0.88, 0.0], [0.78, 0.26], [0.56, 0.3], 6).slice(1), [0.07, 0.18]].map(([x, y]) => [s * x, y]));
	const hind = (s: number) => polygon([...curve([0.07, 0.12], [0.5, 0.12], [0.44, 0.38], 8), ...curve([0.44, 0.38], [0.36, 0.52], [0.07, 0.46], 8).slice(1)].map(([x, y]) => [s * x, y]));
	const seam = (u: number, v: number) => segDist(Math.abs(u), v, 0.07, 0.18, 0.6, 0.28) < 0.022;
	const eyes = any(ring(0.52, 0.04, 0.07, 0.028), ring(-0.52, 0.04, 0.07, 0.028));
	// a band across each forewing, following its swept-back line
	const line = (u: number, v: number) => segDist(Math.abs(u), v, 0.2, 0.0, 0.7, 0.22) < 0.014;
	const feeler = (s: number) => {
		const pts = curve([s * 0.03, -0.5], [s * 0.12, -0.74], [s * 0.36, -0.8], 8);
		const parts: Inside[] = [taper(pts, 0.02, 0.012)];
		for (let i = 2; i < 8; i++) parts.push(taper([pts[i], [pts[i][0] + s * 0.03, pts[i][1] + 0.07]], 0.012, 0.004));
		return any(...parts);
	};
	return any(
		minus(any(fore(1), fore(-1), hind(1), hind(-1)), eyes, seam, line, (u) => Math.abs(u) < 0.085),
		ellipse(0, 0.08, 0.075, 0.58),
		disc(0, -0.47, 0.07),
		feeler(1),
		feeler(-1)
	);
})();
const dragonfly: Inside = (() => {
	const wing = (a: number, l: number): Inside => {
		const [c, s] = [Math.cos(a), Math.sin(a)];
		return minus(ellipse(c * l * 0.5, -0.3 + s * l * 0.5, l * 0.5, 0.09, a), ellipse(c * l * 0.5, -0.3 + s * l * 0.5, l * 0.42, 0.045, a));
	};
	return any(
		wing(-0.15, 0.9),
		wing(PI + 0.15, 0.9),
		wing(0.18, 0.8),
		wing(PI - 0.18, 0.8),
		disc(0, -0.55, 0.1),
		ellipse(0, -0.3, 0.07, 0.16),
		taper([[0, -0.15], [0, 0.92]], 0.05, 0.025)
	);
})();
const bee: Inside = (() => {
	const body: Inside = (u, v) => {
		if (!ellipse(0.1, 0.1, 0.5, 0.36)(u, v)) return false;
		const k = (u - 0.1) * 4.5;
		return !(Math.abs(k - Math.round(k) - 0.0) < 0.15 && Math.abs(Math.round(k)) <= 1);
	};
	return any(
		body,
		polygon([
			[0.58, 0.1],
			[0.82, 0.12],
			[0.58, 0.2]
		]),
		disc(-0.48, 0.05, 0.2),
		minus(ellipse(-0.05, -0.42, 0.22, 0.32, -0.4), ellipse(-0.05, -0.42, 0.15, 0.25, -0.4)),
		minus(ellipse(0.3, -0.4, 0.18, 0.26, 0.35), ellipse(0.3, -0.4, 0.11, 0.19, 0.35)),
		taper(curve([-0.55, -0.1], [-0.65, -0.35], [-0.8, -0.4], 6), 0.02, 0.012)
	);
})();
const ladybug: Inside = (u, v) => {
	const shell = disc(0, 0.12, 0.72)(u, v) && v > -0.45;
	const head = ellipse(0, -0.5, 0.36, 0.25)(u, v) && v < -0.38;
	if (head) return !disc(-0.17, -0.55, 0.07)(u, v) && !disc(0.17, -0.55, 0.07)(u, v);
	if (!shell) {
		return (
			[-1, 1].some((s) => [-0.15, 0.2, 0.55].some((y) => segDist(u, v, s * 0.6, y, s * 0.88, y + 0.1) < 0.03)) ||
			taper([[-0.15, -0.7], [-0.35, -0.92]], 0.02, 0.015)(u, v) ||
			taper([[0.15, -0.7], [0.35, -0.92]], 0.02, 0.015)(u, v)
		);
	}
	if (Math.abs(u) < 0.03 || (v < -0.38 && v > -0.44)) return false;
	return !blobs([
		[-0.35, -0.1, 0.12],
		[0.35, -0.1, 0.12],
		[-0.42, 0.35, 0.1],
		[0.42, 0.35, 0.1],
		[-0.18, 0.6, 0.09],
		[0.18, 0.6, 0.09]
	])(u, v);
};
const beetle: Inside = (u, v) => {
	const body = ellipse(0, 0.2, 0.42, 0.62)(u, v);
	const thorax = ellipse(0, -0.48, 0.3, 0.17)(u, v);
	const head = ellipse(0, -0.7, 0.15, 0.1)(u, v);
	if (body) return !(Math.abs(u) < 0.022 && v > -0.35) && !(v > -0.38 && v < -0.33);
	if (thorax || head) return true;
	const legs = [-1, 1].some((s) =>
		[
			[-0.42, -0.25, -0.8],
			[0.0, -0.4, 0.05],
			[0.35, -0.35, 0.75]
		].some(([y, dy, ey]) => {
			const k = [s * 0.25, y, s * 0.58, y + dy * 0.4, s * 0.78, ey];
			return segDist(u, v, k[0], k[1], k[2], k[3]) < 0.028 || segDist(u, v, k[2], k[3], k[4], k[5]) < 0.022;
		})
	);
	return legs || segDist(Math.abs(u), v, 0.08, -0.76, 0.3, -0.95) < 0.02;
};
const ant: Inside = (() => {
	const parts: Inside[] = [ellipse(0, -0.55, 0.16, 0.15), ellipse(0, -0.18, 0.11, 0.2), ellipse(0, 0.42, 0.24, 0.36)];
	for (const s of [-1, 1]) {
		for (const [y, ex, ey] of [
			[-0.25, 0.62, -0.55],
			[-0.15, 0.68, 0.05],
			[-0.05, 0.6, 0.6]
		])
			parts.push(polyline([[0, y], [s * ex * 0.6, (y + ey) / 2 - 0.08], [s * ex, ey]], 0.025));
		parts.push(polyline([[s * 0.05, -0.66], [s * 0.2, -0.85], [s * 0.38, -0.88]], 0.02));
	}
	return any(...parts);
})();
const spider: Inside = (() => {
	const parts: Inside[] = [disc(0, 0.3, 0.3), disc(0, -0.12, 0.17), polyline([[0, -0.95], [0, -0.3]], 0.01)];
	for (const s of [-1, 1])
		for (let i = 0; i < 4; i++) {
			const a = -0.9 + i * 0.5;
			const knee = [s * 0.5, -0.12 + Math.sin(a) * 0.45 - 0.2];
			const foot = [s * 0.85, -0.12 + Math.sin(a) * 0.7 + 0.15];
			parts.push(polyline([[0, -0.1], knee, foot], 0.03));
		}
	return any(...parts);
})();

// ---- tips: tracks in pairs (they point right, along the stroke) ----

const pair = (f: Inside, k: number, gap: number): Inside =>
	any(at(turn(f, PI / 2), k, -0.45, -gap), at(turn(f, PI / 2), k, 0.45, gap));
const catPair = pair(catPaw, 0.4, 0.38);
const dogPair = pair(dogPaw, 0.4, 0.38);
const birdPair = pair(birdTrack, 0.42, 0.35);
const deerPair = pair(deerHoof, 0.36, 0.35);
const footPair = (() => {
	const left = (u: number, v: number) => footprint(-u, v);
	return any(at(turn(left, PI / 2), 0.45, -0.45, -0.38), at(turn(footprint, PI / 2), 0.45, 0.45, 0.38));
})();
const featherTip = feather;
const butterflyTip = swallowtail;

// ---- grains ----

const SCALES = grainPic('fish-scales', 'fish scale grain', (x, y) => {
	// overlapping round scales in offset rows: the lower row lies on top
	const S = 16;
	const H = 8;
	let best = -1;
	let d = 0;
	const j0 = Math.floor(y / H);
	for (let j = j0 + 1; j >= j0 - 2; j--) {
		const off = ((j % 2) + 2) % 2 ? S / 2 : 0;
		const i = Math.round((x - off) / S);
		for (const ii of [i - 1, i, i + 1]) {
			const [cx, cy] = [ii * S + off, j * H];
			const dd = Math.hypot(x - cx, y - cy);
			if (dd < 11 && y <= cy + 0.01 + 11 && j > best) {
				best = j;
				d = dd;
			}
		}
		if (best >= 0) break;
	}
	return best < 0 ? 0.3 : d > 9.5 ? 0.15 : 0.55 + 0.45 * (d / 9.5);
});
const REPTILE = grainPic('reptile', 'reptile scale grain', (x, y) => {
	const e = worley(x, y, 128, 14, 19, true);
	const f = worley(x, y, 128, 14, 19);
	return e < 0.06 ? 0.05 : 0.5 + 0.5 * (1 - f);
});
const LEOPARD = grainPic('leopard', 'rosette spot grain', (x, y) => {
	const d = worley(x, y, 256, 9, 27);
	const n = fbm(x, y, 256, 16, 2, 0.5, 31);
	const ring = d > 0.22 && d < 0.4 && n > 0.42;
	const inner = d < 0.1 && n > 0.55;
	return ring || inner ? 1 : 0.03;
}, 256);
const GIRAFFE = grainPic('giraffe', 'patch grain', (x, y) => {
	const wx = fbm(x, y, 256, 8, 2, 0.5, 2) * 10;
	const e = worley(x + wx, y + wx, 256, 7, 41, true);
	return e < 0.1 ? 0.02 : 1;
}, 256);
const ZEBRA = grainPic('zebra', 'stripe grain', (x, y) => {
	const w = fbm(x, y, 256, 4, 3, 0.5, 5) * 90;
	const s = Math.sin(((x + w) / 256) * 2 * PI * 9);
	return smooth(-0.15, 0.15, s);
}, 256);

const CATS = tipPic('cat-trail', 'cat track pair', catPair);
const DOGS = tipPic('dog-trail', 'dog track pair', dogPair);
const BIRDS = tipPic('bird-trail', 'bird track pair', birdPair);
const DEER = tipPic('deer-trail', 'deer track pair', deerPair);
const FEET = tipPic('foot-trail', 'footprint pair', footPair);
const FEATHER = tipPic('feather-small', 'feather (scatter)', featherTip);
const BUTTERFLY = tipPic('butterfly-small', 'swallowtail (scatter)', butterflyTip);

const trail = (slug: string, name: string, description: string, tip: string, size: number): BrushDef =>
	brush({ pack: P, slug, name, description, size, spacing: 0.55, follow: true, followFull: true, angle: 0, smoothing: 2, texture: { tip } });

const brushes: BrushDef[] = [
	st('gecko-foot', 'Gecko foot stamp', 'A gecko’s foot: five splayed toes, each ending in a round sticky pad.', geckoFoot),
	st('dog-paw', 'Dog paw print stamp', 'A dog’s print: oval toes with claw marks and a broad pad.', dogPaw),
	st('bear-paw', 'Bear paw print stamp', 'A big bear print: a wide pad, five toes in an arc and short claws.', bearPaw, 26),
	st('rabbit-tracks', 'Rabbit tracks stamp', 'A hopping rabbit’s print: two long hind feet ahead of two small front ones.', rabbit),
	st('deer-hoof', 'Deer hoof print stamp', 'The two pointed halves of a deer’s hoof print.', deerHoof, 20),
	st('horse-hoof', 'Horse hoof print stamp', 'A horse’s hoof print: a solid, rounded hoof with the V of the frog at the heel.', horseHoof),
	st('bird-track', 'Bird track stamp', 'A bird’s footprint: three toes forward and one back.', birdTrack, 20),
	st('duck-foot', 'Webbed foot stamp', 'A duck’s webbed footprint.', duckFoot),
	st('bare-foot', 'Bare footprint stamp', 'A human bare footprint with five toes.', footprint),
	st('boot-print', 'Boot print stamp', 'A boot print with a ridged tread and a heel.', bootPrint),
	st('raccoon-print', 'Raccoon print stamp', 'A raccoon’s hand-like print with five long fingers.', raccoon),
	st('feather', 'Split-vane feather stamp', 'A feather with a curved quill and a few splits in its vane.', feather, 26),
	st('plume', 'Fluffy plume stamp', 'A soft, fluffy plume feather.', plume, 26, 2),
	st('fish', 'Fish stamp', 'A simple fish with scales, a fin and a forked tail.', fish),
	st('snail', 'Snail stamp', 'A snail with a spiral shell and feelers.', snail),
	st('scallop-shell', 'Scallop shell stamp', 'A ribbed fan-shaped seashell.', scallop),
	st('spiral-shell', 'Spiral seashell stamp', 'A seashell coiled to a point, with a wide flared opening.', conch),
	st('bone', 'Bone stamp', 'A cartoon bone with knobbly ends.', bone),
	st('fish-bones', 'Fish skeleton stamp', 'The bones of a fish: head, spine, ribs and tail.', fishBones),
	st('swallowtail', 'Swallowtail stamp', 'A swallowtail butterfly with spotted wings and long tails.', swallowtail),
	st('moth', 'Moth stamp', 'A resting moth with swept-back wings, small eye spots and feathery feelers.', moth),
	st('dragonfly', 'Dragonfly stamp', 'A dragonfly with four long see-through wings.', dragonfly),
	st('bee', 'Bee stamp', 'A striped bumblebee with two wings.', bee),
	st('ladybug', 'Ladybird stamp', 'A spotted ladybird seen from above.', ladybug),
	st('beetle', 'Beetle stamp', 'A beetle with a split shell and six legs.', beetle),
	st('ant', 'Ant stamp', 'An ant: three body parts, six bent legs and feelers.', ant),
	st('spider', 'Hanging spider stamp', 'A spider dangling from its thread.', spider),

	trail('cat-trail', 'Cat track trail', 'A cat’s footprints left and right along your stroke.', CATS, 16),
	trail('dog-trail', 'Dog track trail', 'A dog’s pawprints with claw marks, walking along your stroke.', DOGS, 16),
	trail('bird-trail', 'Bird track trail', 'A bird’s three-toed prints hopping along the stroke.', BIRDS, 14),
	trail('deer-trail', 'Deer track trail', 'Split hoof prints of a deer walking along the stroke.', DEER, 15),
	trail('foot-trail', 'Footprint trail', 'Bare human footprints, left and right, walking along the stroke.', FEET, 18),
	brush({ pack: P, slug: 'feather-scatter', name: 'Drifting feathers', description: 'Feathers floating down, every one turned a different way.',
		size: 14, spacing: 0.35, scatter: 2.5, spin: true, sizeRandom: 0.5, jitter: { light: 0.2 }, texture: { tip: FEATHER } }),
	brush({ pack: P, slug: 'butterfly-flutter', name: 'Butterfly flutter', description: 'Swallowtails of many colours fluttering along the stroke.',
		size: 12, spacing: 0.35, scatter: 2.5, spin: true, sizeRandom: 0.5, jitter: { hue: 0.8, light: 0.15 }, texture: { tip: BUTTERFLY } }),
	brush({ pack: P, slug: 'fish-scales', name: 'Fish scale texture', description: 'Neat rows of overlapping scales, for fish, mermaids and dragons.',
		size: 20, spacing: 3, hardness: 0.7, texture: { grain: SCALES, grainScale: 1, grainStrength: 0.9 } }),
	brush({ pack: P, slug: 'reptile-scales', name: 'Reptile scale texture', description: 'Pebbly, domed scales split by grooves, for lizards and snakes.',
		size: 14, spacing: 3, hardness: 0.9, ratio: 2.4, follow: true, sizePressure: 0.5, texture: { grain: REPTILE, grainScale: 1.6, grainStrength: 0.95 } }),
	brush({ pack: P, slug: 'leopard-spots', name: 'Rosette spot texture', description: 'Broken rings of spots like a big cat’s coat: paint over a base colour.',
		size: 22, spacing: 3, hardness: 0.75, texture: { grain: LEOPARD, grainScale: 0.8, grainStrength: 1 } }),
	brush({ pack: P, slug: 'giraffe-patches', name: 'Patchwork hide texture', description: 'Big patches split by pale lines, like a giraffe’s coat.',
		size: 22, spacing: 3, hardness: 0.75, texture: { grain: GIRAFFE, grainScale: 0.8, grainStrength: 1 } }),
	brush({ pack: P, slug: 'zebra-stripes', name: 'Wavy stripe texture', description: 'Bold wavy stripes like a zebra’s, for animal coats and patterns.',
		size: 22, spacing: 3, hardness: 0.75, texture: { grain: ZEBRA, grainScale: 0.8, grainStrength: 1 } })
];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Animals and tracks',
		description: 'Paw prints, tracks, feathers, shells, bones, insects and animal-coat textures.',
		textures: TEX,
		brushes
	}
];
