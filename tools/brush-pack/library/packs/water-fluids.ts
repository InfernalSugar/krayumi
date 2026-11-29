/**
 * Water and fluids: drops, splashes, ripples, bubbles, foam, waves and drips.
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

const P = 'water-fluids';
type Pt = number[];
const PI = Math.PI;

// ---- picture helpers ----

const TEX: TextureDef[] = [];
const tipPic = (slug: string, name: string, f: Inside, ss = 3) => {
	TEX.push({ id: `${P}-${slug}`, name: `Water ${name}`, kind: 'tip', size: 128, draw: () => drawShape(f, 128, ss) });
	return `${P}-${slug}`;
};
const grainPic = (slug: string, name: string, f: (x: number, y: number) => number, size = 128) => {
	TEX.push({ id: `${P}-${slug}`, name: `Water ${name}`, kind: 'grain', size, draw: () => drawField(f, size) });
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
/** a drop: round at the bottom, pointed on top, centred at (cx, cy), size s */
const dropShape = (cx: number, cy: number, s: number): Inside => (u, v) => {
	const [x, y] = [(u - cx) / s, (v - cy) / s];
	if (Math.hypot(x, y - 0.3) < 0.6) return true;
	if (y < -0.95 || y > 0.3) return false;
	return Math.abs(x) < 0.6 * Math.pow((y + 0.95) / 1.25, 1.7);
};

// ---- drops and splashes ----

/** a drop resting on glass, from above: an uneven outline and a crescent rim, clear inside */
const glassDrop: Inside = (() => {
	const edge = (a: number) => 0.84 * (1 + 0.05 * Math.sin(3 * a + 1) + 0.035 * Math.sin(5 * a + 2));
	const outer = polar(edge);
	const inner: Inside = (u, v) => polar((a) => edge(a) * 0.74)(u + 0.1, v + 0.1);
	return any(minus(outer, inner), ellipse(0.2, 0.22, 0.1, 0.06, -0.7));
})();
const crown: Inside = (() => {
	const r = rng(19);
	const spikes = Array.from({ length: 9 }, (_, i) => {
		const x = -0.62 + (i / 8) * 1.24;
		return [x, 0.15 - (0.3 + r() * 0.25) * (1 - Math.abs(x) * 0.6), 0.075];
	});
	const body: Inside = (u, v) => {
		if (v > 0.35 || v < -0.5) return false;
		const hw = 0.66 - Math.max(0, 0.35 - v) * 0.15;
		if (Math.abs(u) > hw) return false;
		// the rim rises into spikes
		const top = Math.min(...spikes.map(([x, y]) => y + Math.abs(u - x) * 2.2));
		return v > top && !ellipse(0, 0.05, hw - 0.12, 0.13)(u, v);
	};
	const pool = ellipse(0, 0.48, 0.92, 0.2);
	const beads = spikes.map(([x, y], i) => disc(x * 1.08, y - 0.18 - (i % 3) * 0.08, 0.05 + (i % 2) * 0.02));
	return (u, v) => Math.hypot(u, v) < 0.97 && (body(u, v) || pool(u, v) || beads.some((b) => b(u, v)));
})();
const sideSplash: Inside = (() => {
	const r = rng(25);
	const parts: Inside[] = [ellipse(0, 0.7, 0.55, 0.12)];
	for (let i = 0; i < 12; i++) {
		const a = -PI / 2 + (r() - 0.5) * 2.4;
		const l = 0.35 + r() * 0.45;
		const [x, y] = [Math.cos(a) * l, 0.62 + Math.sin(a) * l];
		parts.push(taper([[x * 0.2, 0.6], [x * 0.8, y + 0.05]], 0.06, 0.02));
		parts.push(dropShape(x, y, 0.08 + r() * 0.06));
	}
	return any(...parts);
})();
const ripples: Inside = (u, v) => {
	const r = Math.hypot(u, v);
	return r < 0.12 || [0.32, 0.56, 0.8].some((R, i) => Math.abs(r - R) < 0.05 - i * 0.01);
};
const perspRipple: Inside = (u, v) => {
	const r = Math.hypot(u, v / 0.38);
	return [0.25, 0.52, 0.76, 0.95].some((R, i) => Math.abs(r - R) < 0.045 - i * 0.008) || r < 0.08;
};
const bubbles: Inside = (() => {
	const list = [
		[-0.3, 0.2, 0.42],
		[0.38, -0.35, 0.3],
		[0.48, 0.38, 0.2],
		[-0.35, -0.6, 0.16],
		[0.05, -0.75, 0.1]
	];
	return any(
		...list.map(([x, y, R]) => (u: number, v: number) => {
			const d = Math.hypot(u - x, v - y);
			if (d < R && d > R - Math.max(0.03, R * 0.12)) return true;
			return ellipse(x - R * 0.4, y - R * 0.4, R * 0.25, R * 0.12, -0.8)(u, v);
		})
	);
})();
const waveCurl: Inside = (() => {
	// a breaking wave from the side: the back slopes up from the left to a crest, the lip
	// arches over to the right and curls down and in over a hollow, foam on the lip
	const [cx, cy, R0] = [0.36, -0.2, 0.4];
	const a0 = -PI / 2 - 0.5; // where the lip leaves the crest
	const a1 = PI / 2 + 0.9; // where the curl ends, tucked in over the hollow
	const Rat = (a: number) => R0 * (1 - 0.55 * ((a - a0) / (a1 - a0)));
	const lip: Inside = (u, v) => {
		const r = Math.hypot(u - cx, v - cy);
		let a = Math.atan2(v - cy, u - cx);
		if (a < a0) a += 2 * PI;
		if (a > a1) return false;
		const k = (a - a0) / (a1 - a0);
		return Math.abs(r - Rat(a)) < 0.13 * (1 - 0.6 * k) + 0.02;
	};
	const body = polygon([
		[-0.95, 0.62],
		[-0.95, 0.3],
		[-0.62, 0.12],
		[-0.32, -0.14],
		[-0.06, -0.44],
		[0.17, -0.6],
		[0.06, -0.3],
		[0.02, 0.0],
		[0.12, 0.28],
		[0.4, 0.42],
		[0.95, 0.42],
		[0.95, 0.62]
	]);
	// foam along the top of the lip, touching it, and a few flung drops
	const foam = blobs([
		...[-1.9, -1.45, -1.0, -0.55, -0.1].map((a, i) => [cx + Math.cos(a) * (Rat(a) + 0.12), cy + Math.sin(a) * (Rat(a) + 0.12), 0.075 - i * 0.008]),
		[0.84, -0.56, 0.035],
		[0.66, -0.8, 0.03]
	]);
	return (u, v) => Math.hypot(u, v) < 0.95 && (lip(u, v) || body(u, v) || foam(u, v));
})();
const waveRow: Inside = (u, v) => {
	// three stylised wave scallops, one behind another
	for (const [y, k] of [
		[-0.35, 0],
		[0.05, 0.5],
		[0.45, 0.25]
	]) {
		const x = ((u + k + 2) % 0.66) / 0.66; // 0…1 across a scallop
		const crest = y - 0.2 * Math.sin(PI * x) - 0.08 * Math.pow(x, 6);
		if (v > crest && v < crest + 0.1 && Math.hypot(u, v) < 0.93) return true;
	}
	return false;
};
/** a run with a wavy lower edge at `base`, and drips hanging from it: each a stem that
 * narrows, then swells into a teardrop at its end. `list`: [x, end, bulb radius] */
const dripRun = (top: number, base: number, list: number[][], half = 1): Inside => (u, v) => {
	if (Math.abs(u) > half || v < top + 0.03 * Math.sin(u * 7)) return false;
	let bottom = base + 0.035 * Math.sin(u * 9 + 1) + 0.02 * Math.sin(u * 23);
	for (const [x, , R] of list) bottom += R * 0.9 * Math.exp(-(((u - x) / (R * 1.6)) ** 2)); // the run bulges where a drip leaves it
	if (v < bottom) return true;
	for (const [x, end, R] of list) {
		const c = end - R; // the bulb's middle
		if (v > end) continue;
		if (Math.hypot(u - x, v - c) < R) return true;
		// the stem, narrowing from the run, then widening into the bulb
		const t = Math.max(0, Math.min(1, (v - base) / (c - base)));
		const w = R * (0.55 - 0.3 * Math.sin(PI * t * 0.85)) + (t > 0.75 ? R * 0.45 * ((t - 0.75) / 0.25) ** 2 : 0);
		if (v < c && Math.abs(u - x) < w) return true;
	}
	return false;
};
const drips: Inside = (u, v) =>
	Math.hypot(u, v) < 0.95 &&
	dripRun(-0.82, -0.6, [
		[-0.62, 0.0, 0.09],
		[-0.3, 0.55, 0.11],
		[0.02, -0.2, 0.08],
		[0.3, 0.78, 0.12],
		[0.62, 0.25, 0.1]
	], 0.9)(u, v);
const puddle: Inside = (u, v) => {
	const edge = 0.35 * (1 + 0.08 * Math.sin(u * 7) + 0.05 * Math.cos(u * 13));
	if (!((u / 0.92) ** 2 + (v / edge) ** 2 < 1)) return false;
	// reflected streaks: gaps across the puddle
	const k = v * 10 + Math.sin(u * 4) * 0.4;
	return !(Math.abs(k - Math.round(k)) < 0.15 && Math.abs(u) < 0.6 - Math.abs(v));
};
const dropOutline: Inside = minus(dropShape(0, 0, 0.95), dropShape(0, 0.05, 0.78), ellipse(-0.2, 0.2, 0.06, 0.15, 0.3));
const dew: Inside = (() => {
	const list = [
		[-0.45, -0.35, 0.28],
		[0.3, -0.5, 0.2],
		[0.35, 0.2, 0.32],
		[-0.35, 0.45, 0.2],
		[0.0, 0.0, 0.12],
		[-0.7, 0.1, 0.1],
		[0.75, -0.15, 0.08]
	];
	return minus(
		blobs(list),
		...list.map(([x, y, r]) => ellipse(x - r * 0.35, y - r * 0.4, r * 0.28, r * 0.15, -0.6)),
		...list.map(([x, y, r]) => (u: number, v: number) => Math.abs(Math.hypot(u - x, v - y) - r * 0.7) < r * 0.06 && u > x && v > y)
	);
})();
const whirlpool: Inside = (u, v) => {
	const [x, y] = [u, v / 0.6];
	const r = Math.hypot(x, y);
	if (r > 1.0 || Math.hypot(u, v) > 0.96) return false;
	if (r < 0.06) return true;
	const a = Math.atan2(y, x);
	for (let arm = 0; arm < 3; arm++) {
		let d = (a + (arm * 2 * PI) / 3 - Math.log(r / 0.06) * 1.6) % (2 * PI);
		if (d < 0) d += 2 * PI;
		if (d < 0.9 * (1 - r) + 0.25) return true;
	}
	return false;
};
const fountain: Inside = (() => {
	const parts: Inside[] = [ellipse(0, 0.72, 0.75, 0.14), taper([[0, 0.65], [0, -0.75]], 0.06, 0.03)];
	for (const s of [-1, 1])
		for (const [h, w] of [
			[0.8, 0.6],
			[0.6, 0.85]
		]) {
			const pts = curve([0, -0.75 + (0.8 - h)], [s * w * 0.5, -1.0 + (0.8 - h) * 0.5], [s * w, 0.55], 14);
			parts.push(taper(pts, 0.04, 0.012));
			parts.push(disc(s * w * 1.05, 0.5, 0.04));
		}
	return any(...parts);
})();
const pool: Inside = (() => {
	const r = rng(51);
	const bumps = Array.from({ length: 5 }, () => [r() * 2 * PI, 0.03 + r() * 0.06, 2 + Math.floor(r() * 5)]);
	const body = polar((a) => 0.6 + bumps.reduce((s, [p, amp, f]) => s + amp * Math.cos(a * f + p), 0));
	const sat = [
		[0.78, -0.25, 0.08],
		[0.62, 0.55, 0.06],
		[-0.75, 0.45, 0.07],
		[-0.3, -0.82, 0.05]
	];
	return minus(any(body, blobs(sat)), ellipse(-0.2, -0.22, 0.14, 0.06, -0.5));
})();
const fallingDrop: Inside = any(
	minus(dropShape(0.15, 0.25, 0.6), ellipse(0.0, 0.38, 0.05, 0.12, 0.3)),
	taper([[-0.15, -0.35], [-0.15, -0.9]], 0.035, 0.008),
	taper([[0.15, -0.5], [0.15, -0.95]], 0.03, 0.006),
	taper([[0.45, -0.3], [0.45, -0.75]], 0.03, 0.006)
);
const waterLines: Inside = (u, v) =>
	[-0.4, 0.0, 0.4].some((y, i) => Math.abs(v - y - 0.1 * Math.sin(u * 7 + i)) < 0.045 && Math.abs(u) < 0.85 - i * 0.1);

// ---- tips ----

const bubbleTip: Inside = (u, v) => {
	const r = Math.hypot(u, v);
	return (r < 0.92 && r > 0.78) || ellipse(-0.35, -0.38, 0.2, 0.09, -0.8)(u, v);
};
const foamTip: Inside = (() => {
	const r = rng(44);
	const list = Array.from({ length: 14 }, () => {
		const a = r() * 2 * PI;
		const d = Math.sqrt(r()) * 0.7;
		return [Math.cos(a) * d, Math.sin(a) * d, 0.06 + r() * 0.16];
	});
	return any(...list.map(([x, y, R]) => (R > 0.12 ? ring(x, y, R, 0.05) : disc(x, y, R))));
})();
const crestTip: Inside = (u, v) => {
	// a wave: a smooth swell with a little curl on top
	if (Math.abs(u) > 1) return false;
	const y = 0.2 - 0.45 * Math.exp(-((u - 0.1) ** 2) / 0.18);
	if (v > y && v < y + 0.2) return true;
	// the curl: a ring arching over from the top of the swell and down, ending in a blob
	const [cx, cy, R] = [0.36, -0.26, 0.22];
	const a = Math.atan2(v - cy, u - cx);
	if (Math.abs(Math.hypot(u - cx, v - cy) - R) < 0.065 && a > -3.0 && a < 0.6) return true;
	return Math.hypot(u - cx - R * Math.cos(0.6), v - cy - R * Math.sin(0.6)) < 0.075;
};
const rippleTip: Inside = (u, v) => {
	const r = Math.hypot(u, v / 0.35);
	return Math.abs(r - 0.9) < 0.07 || Math.abs(r - 0.5) < 0.06;
};
/** a piece of dripping edge; it turns with the pen all the way round, so the drips always
 * hang off the same side of the line and never flip over on curves */
const dripTip: Inside = dripRun(-0.9, -0.62, [
	[-0.5, 0.2, 0.12],
	[0.38, 0.85, 0.14]
]);
const domeTip: Inside = minus(disc(0, 0, 0.9), ellipse(-0.3, -0.35, 0.22, 0.12, -0.6), (u, v) => Math.abs(Math.hypot(u, v) - 0.65) < 0.06 && u > 0.1 && v > 0.1);
const splashDrops: Inside = (() => {
	const r = rng(71);
	return any(
		...Array.from({ length: 7 }, () => {
			const [x, y] = [(r() - 0.5) * 1.4, (r() - 0.5) * 1.4];
			return dropShape(x, y, 0.12 + r() * 0.15);
		})
	);
})();
const scallopTip: Inside = (u, v) => {
	if (Math.abs(u) > 1) return false;
	const x = (u + 1) / 2;
	const crest = 0.1 - 0.45 * Math.sin(PI * x);
	return v > crest && v < crest + 0.24;
};

// ---- grains ----

const FOAM = grainPic('foam', 'foam grain', (x, y) => {
	const e = worley(x, y, 128, 12, 7, true);
	const e2 = worley(x, y, 128, 24, 9, true);
	return e < 0.08 || e2 < 0.06 ? 1 : 0.1 + fbm(x, y, 128, 8, 2, 0.5, 1) * 0.2;
});
const OCEAN = grainPic('ocean', 'ocean ripple grain', (x, y) => {
	const w = fbm(x, y, 256, 4, 3, 0.5, 4) * 40;
	const s = Math.sin(((y + w) / 256) * 2 * PI * 22);
	return 0.2 + 0.8 * smooth(0.3, 0.9, s) * (0.6 + 0.4 * fbm(x, y, 256, 16, 2, 0.5, 8));
}, 256);
const CAUSTIC = grainPic('caustics', 'caustics grain', (x, y) => {
	const e = worley(x, y, 128, 5, 13, true);
	return 1 - smooth(0.0, 0.12, e) * 0.85;
});

const BUBBLE = tipPic('bubble', 'bubble with shine', bubbleTip);
const FOAMT = tipPic('foam-cluster', 'foam cluster', foamTip);
const CREST = tipPic('crest', 'wave crest', crestTip);
const RIPPLE = tipPic('ripple', 'flat ripple', rippleTip);
const DRIP = tipPic('drip', 'drip edge', dripTip);
const DOME = tipPic('dome', 'water dome', domeTip);
const SPLASH = tipPic('splash-drops', 'splash drops', splashDrops);
const SCALLOP = tipPic('scallop', 'wave scallop', scallopTip);

const brushes: BrushDef[] = [
	st('glass-drop', 'Drop on glass stamp', 'A round drop sitting on glass, seen from above: a dark rim thickest on one side and a clear, bright middle.', glassDrop),
	st('splash-crown', 'Splash crown stamp', 'The crown of water thrown up when a drop hits a pool.', crown, 28),
	st('side-splash', 'Flying splash stamp', 'Water flung up and out in drops from one point.', sideSplash, 28),
	st('ripple-rings', 'Ripple rings stamp', 'Rings spreading out on water, seen from above.', ripples, 26),
	st('flat-ripple', 'Pond ripple stamp', 'Rings on a pond seen from the side, squashed flat.', perspRipple, 28),
	st('bubble-cluster', 'Bubble cluster stamp', 'Bubbles of different sizes, each with a shine.', bubbles),
	st('wave-curl', 'Curling wave stamp', 'A breaking wave curling over into a spiral.', waveCurl, 28),
	st('wave-row', 'Wave scallops stamp', 'Three rows of little stylised waves.', waveRow, 26),
	st('drips', 'Running drips stamp', 'Paint or water running down in drips of different lengths.', drips, 26),
	st('puddle', 'Puddle reflection stamp', 'A puddle with streaks of reflected light.', puddle, 28),
	st('drop-outline', 'Drop outline stamp', 'A water drop drawn as an outline with a shine.', dropOutline),
	st('dew', 'Dew drops stamp', 'Beads of dew of all sizes, each catching the light.', dew),
	st('whirlpool', 'Whirlpool stamp', 'Water swirling round into a whirlpool.', whirlpool, 28),
	st('fountain', 'Fountain jet stamp', 'A jet of water rising and falling in arcs into a basin.', fountain, 28),
	st('spill', 'Spill pool stamp', 'A smooth pool of spilt liquid with a few stray drops.', pool),
	st('falling-drop', 'Falling drop stamp', 'A drop falling, with motion lines behind it.', fallingDrop),
	st('water-lines', 'Water lines stamp', 'Three wavy lines: the sign for water.', waterLines),

	brush({ pack: P, slug: 'bubbles', name: 'Bubble scatter', description: 'See-through bubbles of every size with a shine on each.',
		size: 10, spacing: 0.45, scatter: 2.5, sizeRandom: 0.8, texture: { tip: BUBBLE } }),
	brush({ pack: P, slug: 'bubble-stream', name: 'Bubble stream', description: 'A trail of small bubbles close to the line, as they rise in water.',
		size: 5, spacing: 0.6, scatter: 0.8, sizeRandom: 0.7, texture: { tip: BUBBLE } }),
	brush({ pack: P, slug: 'sea-foam', name: 'Sea foam scatter', description: 'Clusters of foam bubbles, for wave tops and the edge of the surf.',
		size: 12, spacing: 0.8, scatter: 1.5, spin: true, sizeRandom: 0.5, jitter: { light: 0.15 }, texture: { tip: FOAMT } }),
	brush({ pack: P, slug: 'foam-texture', name: 'Foam texture', description: 'A lacy net of foam, for water churned white.',
		size: 22, spacing: 3, hardness: 0.6, texture: { grain: FOAM, grainScale: 1, grainStrength: 0.95 } }),
	brush({ pack: P, slug: 'wave-crest', name: 'Wave crest line', description: 'A line of rolling waves with curled tops that follow your stroke.',
		size: 16, spacing: 0.6, follow: true, followFull: true, angle: 0, smoothing: 1.5, texture: { tip: CREST } }),
	brush({ pack: P, slug: 'scalloped-waves', name: 'Scalloped waves', description: 'A row of neat curved wave scallops, for decorative seas.',
		size: 12, spacing: 0.55, follow: true, angle: 0, smoothing: 1.5, texture: { tip: SCALLOP } }),
	brush({ pack: P, slug: 'ocean-ripples', name: 'Ocean ripple texture', description: 'Rows of wavering ripples, for the surface of open water.',
		size: 24, spacing: 3, hardness: 0.55, texture: { grain: OCEAN, grainScale: 1, grainStrength: 0.9 } }),
	brush({ pack: P, slug: 'caustics', name: 'Pool caustics', description: 'The net of light that dances on the bottom of a pool.',
		size: 22, spacing: 3, hardness: 0.6, opacity: 0.9, texture: { grain: CAUSTIC, grainScale: 0.5, grainStrength: 1 } }),
	brush({ pack: P, slug: 'rain-ripples', name: 'Rain ripples', description: 'Flat rings of ripples scattered over water, as rain falls on it.',
		size: 12, spacing: 0.6, scatter: 2.5, sizeRandom: 0.7, ratio: 1.02, angle: 0, texture: { tip: RIPPLE } }),
	brush({ pack: P, slug: 'dripping-edge', name: 'Dripping edge', description: 'Draw along an edge from left to right and drips run down from it.',
		size: 14, spacing: 0.85, follow: true, followFull: true, angle: 0, smoothing: 1.2, sizeRandom: 0.2, texture: { tip: DRIP } }),
	brush({ pack: P, slug: 'condensation', name: 'Condensation droplets', description: 'Beads of water with highlights, for misted glass and wet skin.',
		size: 6, spacing: 1, scatter: 2.5, sizeRandom: 0.8, texture: { tip: DOME } }),
	brush({ pack: P, slug: 'splash-drops', name: 'Splash droplets', description: 'Flicked drops of water flying in every direction.',
		size: 15, spacing: 0.6, scatter: 2, spin: true, sizeRandom: 0.5, texture: { tip: SPLASH } }),
	brush({ pack: P, slug: 'sea-spray', name: 'Sea spray mist', description: 'A fine mist of tiny droplets, for spray off the waves.',
		size: 1.2, spacing: 2, scatter: 9, sizeRandom: 0.6, opacity: 0.6, hardness: 0.6 }),
	brush({ pack: P, slug: 'reflection-streaks', name: 'Reflection streaks', description: 'Flat horizontal glints, for light reflected on calm water.',
		size: 7, spacing: 0.7, scatter: 1.5, sizeRandom: 0.6, ratio: 6, angle: 0, hardness: 0.8, opacity: 0.85 }),
	brush({ pack: P, slug: 'glossy-highlight', name: 'Glossy highlight', description: 'A clean tapering stroke for shine on wet and glassy surfaces.',
		base: 'soft', size: 7, sizePressure: 1, spacing: 3, hardness: 0.35, opacity: 0.9, smoothing: 2, opacityPressure: 0.6 }),
	brush({ pack: P, slug: 'current-lines', name: 'Current lines', description: 'A bundle of flowing lines, for currents and moving water.',
		size: 1.2, opacity: 0.9, texture: { strands: { count: 6, spread: 16, wobble: 0.35, taper: 0.8 } } }),
	brush({ pack: P, slug: 'still-water', name: 'Still water wash', description: 'A see-through wash that dries with a crisp edge, for lakes and pools.',
		size: 16, spacing: 4, hardness: 0.6, opacity: 0.8, texture: { wash: { edge: 0.6, bleed: 0.1, granulation: 0 } } })
];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Water and fluids',
		description: 'Drops, splashes, ripples, bubbles, foam, waves and drips.',
		textures: TEX,
		brushes
	}
];
