/**
 * The stamp pictures that come with the app: simple shapes drawn from maths (leaves,
 * stars, flowers, clouds…), so they're ours to ship. Each is a grey tip picture
 * (255 = paint) that fits inside the brush's circle, for the Stamps set (a stamp puts
 * the whole picture down once; see the engine's `set_stamp`). Plain TypeScript with no
 * imports: tools/brush-pack/studio-sets.mjs draws the same pictures for the previews.
 */

export interface StampShape {
	id: string;
	name: string;
	w: number;
	h: number;
	px: Uint8Array;
}

/** a point (u, v) in −1…1, v pointing down: inside the shape? */
type Inside = (u: number, v: number) => boolean;

const SIZE = 128;
/** samples a pixel side (anti-aliasing) */
const SS = 3;

function draw(inside: Inside): Uint8Array {
	const px = new Uint8Array(SIZE * SIZE);
	for (let y = 0; y < SIZE; y++)
		for (let x = 0; x < SIZE; x++) {
			let n = 0;
			for (let j = 0; j < SS; j++)
				for (let i = 0; i < SS; i++) {
					const u = ((x + (i + 0.5) / SS) / SIZE) * 2 - 1;
					const v = ((y + (j + 0.5) / SS) / SIZE) * 2 - 1;
					if (inside(u, v)) n++;
				}
			px[y * SIZE + x] = Math.round((n / (SS * SS)) * 255);
		}
	return px;
}

// ---- helpers ----

const disc = (cx: number, cy: number, r: number) => (u: number, v: number) =>
	(u - cx) ** 2 + (v - cy) ** 2 < r * r;

const ellipse =
	(cx: number, cy: number, rx: number, ry: number, turn = 0) =>
	(u: number, v: number) => {
		const [c, s] = [Math.cos(-turn), Math.sin(-turn)];
		const [x, y] = [(u - cx) * c - (v - cy) * s, (u - cx) * s + (v - cy) * c];
		return (x / rx) ** 2 + (y / ry) ** 2 < 1;
	};

const any =
	(...fs: Inside[]): Inside =>
	(u, v) =>
		fs.some((f) => f(u, v));

/** distance from (u, v) to the segment a–b */
function segDist(u: number, v: number, ax: number, ay: number, bx: number, by: number) {
	const [dx, dy] = [bx - ax, by - ay];
	const t = Math.max(0, Math.min(1, ((u - ax) * dx + (v - ay) * dy) / (dx * dx + dy * dy || 1)));
	return Math.hypot(u - ax - t * dx, v - ay - t * dy);
}

/** a point in the triangle a, b, c? */
function inTri(u: number, v: number, t: number[]) {
	const [ax, ay, bx, by, cx, cy] = t;
	const s1 = (bx - ax) * (v - ay) - (by - ay) * (u - ax);
	const s2 = (cx - bx) * (v - by) - (cy - by) * (u - bx);
	const s3 = (ax - cx) * (v - cy) - (ay - cy) * (u - cx);
	return (s1 >= 0 && s2 >= 0 && s3 >= 0) || (s1 <= 0 && s2 <= 0 && s3 <= 0);
}

/** a seeded 0–1 random */
function rng(seed: number) {
	let s = seed >>> 0;
	return () => {
		s = (s + 0x6d2b79f5) >>> 0;
		let t = s;
		t = Math.imul(t ^ (t >>> 15), t | 1);
		t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
}

// ---- the shapes (each inside the circle of radius ~0.95) ----

const VEINS = [-0.4, -0.05, 0.3];
const leaf: Inside = (u, v) => {
	// a pointed oval leaning 45°, with a thin midrib left unpainted and a short stem
	const [c, s] = [Math.SQRT1_2, Math.SQRT1_2];
	const [x, y] = [u * c + v * s, -u * s + v * c];
	const body = (x / 0.82) ** 2 + (y / (0.4 * (1 - (x / 0.9) ** 2) ** 0.4 + 0.001)) ** 2 < 1;
	if (!body) return x < -0.7 && x > -0.95 && Math.abs(y) < 0.035;
	const rib = Math.abs(y) < 0.025 && x > -0.75 && x < 0.6;
	let vein = false;
	for (const x0 of VEINS)
		vein ||=
			segDist(x, y, x0, 0, x0 + 0.2, 0.2) < 0.018 || segDist(x, y, x0, 0, x0 + 0.2, -0.2) < 0.018;
	return !rib && !vein;
};

/** a point inside the polygon `pts` ([x, y] corners)? (even-odd) */
function inPoly(u: number, v: number, pts: number[][]) {
	let inside = false;
	for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
		const [xi, yi] = pts[i];
		const [xj, yj] = pts[j];
		if (yi > v !== yj > v && u < ((xj - xi) * (v - yi)) / (yj - yi) + xi) inside = !inside;
	}
	return inside;
}

const starCorners = Array.from({ length: 10 }, (_, k) => {
	const a = -Math.PI / 2 + (k * Math.PI) / 5;
	const r = k % 2 ? 0.4 : 0.95;
	return [Math.cos(a) * r, Math.sin(a) * r + 0.05];
});
const star: Inside = (u, v) => inPoly(u, v, starCorners);

const sparkle: Inside = (u, v) => {
	// a four-pointed glint: |u|^½ + |v|^½ < 1, and a small one beside it
	const big = Math.sqrt(Math.abs(u / 0.75)) + Math.sqrt(Math.abs(v / 0.92)) < 1;
	const [x, y] = [u - 0.55, v + 0.55];
	const small = Math.sqrt(Math.abs(x / 0.25)) + Math.sqrt(Math.abs(y / 0.3)) < 1;
	return big || small;
};

const heart: Inside = (u, v) => {
	const [x, y] = [u / 0.85, -(v - 0.08) / 0.85];
	return (x * x + y * y - 1) ** 3 - x * x * y ** 3 < 0;
};

const flower: Inside = (u, v) => {
	// five round petals, a gap, and the middle
	const r = Math.hypot(u, v);
	const a = Math.atan2(v, u);
	const petals = r < 0.5 + 0.42 * Math.abs(Math.cos((a * 5) / 2));
	return (petals && r > 0.3) || r < 0.22;
};

const daisy: Inside = (u, v) => {
	const r = Math.hypot(u, v);
	if (r < 0.22) return true;
	if (r < 0.3 || r > 0.93) return false;
	// ten long, round-ended petals
	const step = (2 * Math.PI) / 10;
	const a = Math.atan2(v, u) + Math.PI;
	const d = Math.abs((a % step) - step / 2);
	const t = (r - 0.3) / 0.63;
	return d * r < 0.13 * Math.sqrt(Math.sin(Math.PI * Math.min(1, t * 0.92 + 0.04)));
};

const cloud: Inside = any(
	disc(-0.42, 0.12, 0.36),
	disc(-0.05, -0.12, 0.48),
	disc(0.42, 0.08, 0.38),
	(u, v) => u > -0.6 && u < 0.6 && v > 0.05 && v < 0.42
);

const grassBlades = (() => {
	const r = rng(7);
	return Array.from({ length: 7 }, (_, i) => {
		const x0 = -0.55 + (i / 6) * 1.1 + (r() - 0.5) * 0.08;
		const lean = (r() - 0.5) * 0.9 + (x0 > 0 ? 0.25 : -0.25);
		const top = -0.35 - r() * 0.55;
		return { x0, lean, top };
	});
})();
const grass: Inside = (u, v) =>
	grassBlades.some(({ x0, lean, top }) => {
		if (v > 0.85 || v < top) return false;
		const t = (0.85 - v) / (0.85 - top); // 0 at the root, 1 at the tip
		const cx = x0 + lean * t * t * 0.6;
		return Math.abs(u - cx) < 0.075 * (1 - t) + 0.004;
	});

const drop: Inside = (u, v) => {
	if (disc(0, 0.28, 0.55)(u, v)) return true;
	// a point on top: half-width growing from 0 at the tip to the circle's width
	if (v < -0.9 || v > 0.28) return false;
	const t = (v + 0.9) / 1.18;
	return Math.abs(u) < 0.55 * Math.pow(t, 1.6);
};

const splatDrops = (() => {
	const r = rng(3);
	return Array.from({ length: 9 }, () => {
		const a = r() * Math.PI * 2;
		const d = 0.62 + r() * 0.25;
		return [Math.cos(a) * d, Math.sin(a) * d, 0.04 + r() * 0.07];
	});
})();
const splatBumps = (() => {
	const r = rng(5);
	return Array.from({ length: 7 }, () => [r() * Math.PI * 2, 0.08 + r() * 0.12, 4 + r() * 6]);
})();
const splat: Inside = (u, v) => {
	const a = Math.atan2(v, u);
	const edge =
		0.45 +
		splatBumps.reduce((s, [p, amp, f]) => s + amp * Math.max(0, Math.cos(a * f + p)) ** 3, 0);
	if (Math.hypot(u, v) < Math.min(0.85, edge)) return true;
	return splatDrops.some(([x, y, rr]) => (u - x) ** 2 + (v - y) ** 2 < rr * rr);
};

const pine: Inside = (u, v) =>
	inTri(u, v, [0, -0.92, -0.38, -0.3, 0.38, -0.3]) ||
	inTri(u, v, [0, -0.62, -0.52, 0.1, 0.52, 0.1]) ||
	inTri(u, v, [0, -0.3, -0.66, 0.55, 0.66, 0.55]) ||
	(Math.abs(u) < 0.09 && v >= 0.5 && v < 0.88);

const moon: Inside = (u, v) => disc(0, 0, 0.8)(u, v) && !disc(0.38, -0.2, 0.68)(u, v);

const bubble: Inside = (u, v) => {
	const r = Math.hypot(u, v);
	const ring = r < 0.85 && r > 0.72;
	const shine = ellipse(-0.35, -0.38, 0.16, 0.08, -0.8)(u, v);
	return ring || shine;
};

const paw: Inside = any(
	ellipse(0, 0.32, 0.42, 0.34),
	ellipse(-0.56, -0.12, 0.15, 0.2, -0.4),
	ellipse(-0.22, -0.5, 0.16, 0.21, -0.15),
	ellipse(0.22, -0.5, 0.16, 0.21, 0.15),
	ellipse(0.56, -0.12, 0.15, 0.2, 0.4)
);

const snowflake: Inside = (u, v) => {
	for (let k = 0; k < 6; k++) {
		const a = (k * Math.PI) / 3 - Math.PI / 2;
		const [c, s] = [Math.cos(a), Math.sin(a)];
		const [ex, ey] = [c * 0.9, s * 0.9];
		if (segDist(u, v, 0, 0, ex, ey) < 0.055) return true;
		// two little branches on each arm
		for (const t of [0.45, 0.68]) {
			const [px, py] = [c * t, s * t];
			for (const side of [-1, 1]) {
				const b = a + side * 0.75;
				const l = 0.24 * (1.1 - t);
				if (segDist(u, v, px, py, px + Math.cos(b) * l, py + Math.sin(b) * l) < 0.045) return true;
			}
		}
	}
	return false;
};

const butterfly: Inside = any(
	ellipse(-0.38, -0.3, 0.36, 0.28, 0.5),
	ellipse(0.38, -0.3, 0.36, 0.28, -0.5),
	ellipse(-0.3, 0.3, 0.25, 0.2, -0.5),
	ellipse(0.3, 0.3, 0.25, 0.2, 0.5),
	ellipse(0, 0, 0.05, 0.45)
);

const SHAPES: [string, string, Inside][] = [
	['leaf', 'Leaf', leaf],
	['star', 'Star', star],
	['sparkle', 'Sparkle', sparkle],
	['heart', 'Heart', heart],
	['flower', 'Flower', flower],
	['daisy', 'Daisy', daisy],
	['cloud', 'Cloud', cloud],
	['grass', 'Grass tuft', grass],
	['drop', 'Raindrop', drop],
	['splat', 'Splat', splat],
	['pine', 'Pine tree', pine],
	['moon', 'Moon', moon],
	['bubble', 'Bubble', bubble],
	['paw', 'Paw print', paw],
	['snowflake', 'Snowflake', snowflake],
	['butterfly', 'Butterfly', butterfly]
];

/** the stamp pictures' ids (`tip-stamp-<name>`) */
export const STAMP_IDS = SHAPES.map(([id]) => `tip-stamp-${id}`);

let made: StampShape[] | null = null;

/**
 * The stamp pictures. Each is drawn the first time its pixels are read (a few dozen ms
 * apiece: listing them all costs nothing).
 */
export function stampShapes(): StampShape[] {
	made ??= SHAPES.map(([id, name, inside]) => {
		let px: Uint8Array | null = null;
		return {
			id: `tip-stamp-${id}`,
			name: `Stamp: ${name}`,
			w: SIZE,
			h: SIZE,
			get px() {
				px ??= draw(inside);
				return px;
			}
		};
	});
	return made;
}
