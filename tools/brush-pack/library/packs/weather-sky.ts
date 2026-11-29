/**
 * Weather and sky: clouds, rain, snowflakes, lightning, fog, sun rays and rainbows.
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

const P = 'weather-sky';
type Pt = number[];
const PI = Math.PI;

// ---- picture helpers ----

const TEX: TextureDef[] = [];
const tipPic = (slug: string, name: string, f: Inside, ss = 3) => {
	TEX.push({ id: `${P}-${slug}`, name: `Weather ${name}`, kind: 'tip', size: 128, draw: () => drawShape(f, 128, ss) });
	return `${P}-${slug}`;
};
const grainPic = (slug: string, name: string, f: (x: number, y: number) => number, size = 128) => {
	TEX.push({ id: `${P}-${slug}`, name: `Weather ${name}`, kind: 'grain', size, draw: () => drawField(f, size) });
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
/** a cloud of round lumps, cut flat at `base` */
const cloudOf = (list: number[][], base: number): Inside => {
	const b = blobs(list);
	return (u, v) => v < base && b(u, v);
};

// ---- clouds ----

const cumulus: Inside = cloudOf(
	[
		[-0.6, 0.15, 0.3],
		[-0.3, -0.12, 0.38],
		[0.1, -0.35, 0.45],
		[0.48, -0.05, 0.36],
		[0.72, 0.2, 0.22],
		[-0.05, 0.12, 0.4],
		[-0.78, 0.3, 0.16]
	],
	0.42
);
const cirrus: Inside = (() => {
	const streaks: Inside[] = [];
	for (const [y, x0, x1, bend, w] of [
		[-0.45, -0.85, 0.7, -0.25, 0.07],
		[-0.1, -0.7, 0.88, -0.2, 0.06],
		[0.22, -0.88, 0.5, -0.18, 0.055],
		[0.5, -0.5, 0.75, -0.12, 0.04]
	]) {
		const pts = curve([x0, y + 0.1], [(x0 + x1) / 2, y + bend], [x1, y - 0.12], 16);
		streaks.push((u, v) => {
			for (let i = 1; i < pts.length; i++) {
				const t = i / pts.length;
				const ww = w * Math.pow(Math.sin(PI * t), 0.8) * (1 - 0.4 * t) + 0.004;
				if (segDist(u, v, pts[i - 1][0], pts[i - 1][1], pts[i][0], pts[i][1]) < ww) return true;
			}
			return false;
		});
	}
	return any(...streaks);
})();
const bolt = (pts: number[][]): Inside => polygon(pts);
const BOLT = [
	[0.12, -0.6],
	[-0.35, 0.08],
	[-0.05, 0.08],
	[-0.25, 0.75],
	[0.32, -0.12],
	[0.02, -0.12],
	[0.2, -0.6]
];
const stormCloud: Inside = (() => {
	const c = cloudOf(
		[
			[-0.55, -0.35, 0.3],
			[-0.15, -0.55, 0.38],
			[0.3, -0.45, 0.36],
			[0.62, -0.25, 0.26],
			[0, -0.2, 0.4],
			[-0.7, -0.15, 0.2]
		],
		0.02
	);
	const b = (u: number, v: number) => bolt(BOLT)((u - 0.05) / 0.75, (v - 0.4) / 0.75);
	return any(minus(c, (u, v) => b(u + 0.05, v) || b(u - 0.05, v)), (u, v) => b(u, v) && v > 0.08);
})();
const rainCloud: Inside = (() => {
	const c = cloudOf(
		[
			[-0.45, -0.25, 0.3],
			[0, -0.48, 0.38],
			[0.45, -0.25, 0.3],
			[0, -0.12, 0.33]
		],
		0.1
	);
	const rain: Inside = (u, v) => {
		if (v < 0.2 || v > 0.92) return false;
		const k = (u + (v - 0.2) * 0.35) / 0.2;
		const i = Math.round(k);
		if (Math.abs(k - i) > 0.12 || Math.abs(i) > 3) return false;
		const phase = ((v - 0.2) / 0.35 + i * 0.37) % 1;
		return phase < 0.6;
	};
	return (u, v) => Math.hypot(u, v) < 0.96 && (c(u, v) || rain(u, v));
})();
const snowCloud: Inside = (() => {
	const c = cloudOf(
		[
			[-0.45, -0.25, 0.3],
			[0, -0.5, 0.38],
			[0.45, -0.28, 0.3],
			[0.05, -0.15, 0.33]
		],
		0.08
	);
	const flakes: Inside[] = [];
	for (const [x, y] of [
		[-0.45, 0.35],
		[0.0, 0.5],
		[0.42, 0.33],
		[-0.22, 0.72],
		[0.25, 0.75]
	])
		for (let k = 0; k < 3; k++) {
			const a = (k * PI) / 3;
			flakes.push((u, v) => segDist(u, v, x - Math.cos(a) * 0.1, y - Math.sin(a) * 0.1, x + Math.cos(a) * 0.1, y + Math.sin(a) * 0.1) < 0.022);
		}
	return any(c, ...flakes);
})();
const cloudOutline: Inside = (() => {
	const list = [
		[-0.5, 0.1, 0.3],
		[-0.1, -0.25, 0.4],
		[0.4, -0.05, 0.33],
		[0.05, 0.15, 0.32]
	];
	const outer = cloudOf(list.map(([x, y, r]) => [x, y, r + 0.07]), 0.47);
	const inner = cloudOf(list, 0.4);
	return minus(outer, inner);
})();
const stratus: Inside = (u, v) => {
	for (const [y, x0, x1, h] of [
		[-0.5, -0.6, 0.75, 0.1],
		[-0.15, -0.88, 0.55, 0.12],
		[0.2, -0.4, 0.9, 0.11],
		[0.52, -0.75, 0.4, 0.08]
	]) {
		const t = (u - x0) / (x1 - x0);
		if (t < 0 || t > 1) continue;
		const hh = h * Math.pow(Math.sin(PI * t), 0.6);
		if (v > y - hh && v < y + hh * 0.35) return true;
	}
	return false;
};
const sunCloud: Inside = (() => {
	const c = cloudOf(
		[
			[-0.5, 0.25, 0.28],
			[-0.12, 0.02, 0.36],
			[0.3, 0.18, 0.3],
			[0.6, 0.38, 0.2],
			[-0.1, 0.35, 0.3]
		],
		0.6
	);
	const halo = cloudOf(
		[
			[-0.5, 0.25, 0.36],
			[-0.12, 0.02, 0.44],
			[0.3, 0.18, 0.38],
			[0.6, 0.38, 0.28],
			[-0.1, 0.35, 0.38]
		],
		0.68
	);
	const [sx, sy] = [0.28, -0.32];
	const sun: Inside = (u, v) => {
		const r = Math.hypot(u - sx, v - sy);
		if (r < 0.36) return true;
		const a = Math.atan2(v - sy, u - sx);
		const k = (((a / (2 * PI)) * 10) % 1 + 1) % 1;
		return r > 0.44 && r < 0.66 && Math.abs(k - 0.5) < 0.16 * (1 - (r - 0.44) / 0.22);
	};
	return (u, v) => Math.hypot(u, v) < 0.96 && (c(u, v) || (sun(u, v) && !halo(u, v)));
})();

// ---- snowflakes: drawn in one 30° wedge, folded six ways ----

const fold6 =
	(f: (x: number, y: number) => boolean): Inside =>
	(u, v) => {
		const r = Math.hypot(u, v);
		let a = Math.atan2(v, u) + PI / 2;
		const w = PI / 3;
		a = ((a % w) + w) % w;
		if (a > w / 2) a = w - a;
		return f(r * Math.cos(a), r * Math.sin(a));
	};
const dendrite = fold6((x, y) => {
	if (x < 0.92 && y < 0.04 * (1 - x * 0.4)) return true;
	if (x < 0.16) return true;
	for (const [x0, l] of [
		[0.3, 0.3],
		[0.5, 0.3],
		[0.68, 0.22],
		[0.82, 0.12]
	]) {
		if (segDist(x, y, x0, 0, x0 + l * 0.5, l * 0.866) < 0.028) return true;
		// little twigs on the branches
		const [mx, my] = [x0 + l * 0.25, l * 0.433];
		if (l > 0.25 && segDist(x, y, mx, my, mx + 0.1, my) < 0.02) return true;
	}
	return false;
});
const plateFlake = fold6((x, y) => {
	// a hexagon plate with a ridge pattern cut into it
	if (x > 0.82 - y * 0.577 * 0 && x > 0.82) return false;
	if (x * 1 > 0.82) return false;
	if (x < 0.82 && x > 0.74) return true;
	if (y < 0.02 && x > 0.2) return false;
	if (Math.abs(x - 0.45) < 0.02) return false;
	if (x > 0.5 && segDist(x, y, 0.5, 0, 0.72, 0.2) < 0.018) return false;
	return x < 0.82;
});
const starPlate = fold6((x, y) => {
	// a hexagon middle and six straight, flat arms with pointed ends and V notches in their sides
	if (x < 0.25) return x > 0.12 || x < 0.07;
	if (x > 0.9) return false;
	const w = x < 0.8 ? 0.1 : 0.1 - (0.07 * (x - 0.8)) / 0.1;
	if (y > w) return false;
	if (y > w - 0.05 + Math.abs(x - 0.56) * 0.9) return false;
	return !(x > 0.3 && x < 0.7 && y < 0.014);
});
const simpleFlake = fold6((x, y) => {
	if (x < 0.74 && y < 0.035) return true;
	if (Math.hypot(x - 0.8, y) < 0.09) return true;
	return segDist(x, y, 0.4, 0, 0.58, 0.16) < 0.03 || Math.hypot(x, y) < 0.1;
});
const fernFlake = fold6((x, y) => {
	if (x < 0.95 && y < 0.03) return true;
	if (x < 0.15) return Math.hypot(x, y) < 0.15;
	for (let i = 0; i < 7; i++) {
		const x0 = 0.2 + i * 0.1;
		const l = 0.17 * (1 - i / 9);
		if (segDist(x, y, x0, 0, x0 + l * 0.6, l) < 0.018) return true;
	}
	return false;
});

// ---- the rest ----

const lightning: Inside = bolt([
	[0.25, -0.95],
	[-0.38, 0.05],
	[-0.02, 0.02],
	[-0.3, 0.95],
	[0.45, -0.18],
	[0.08, -0.15],
	[0.42, -0.95]
]);
const forked: Inside = (() => {
	const main = [
		[0.1, -0.95],
		[-0.05, -0.55],
		[0.12, -0.3],
		[-0.1, 0.1],
		[0.05, 0.4],
		[-0.15, 0.92]
	];
	const parts: Inside[] = [taper(main, 0.05, 0.012)];
	parts.push(taper([[0.12, -0.3], [0.38, -0.05], [0.32, 0.2], [0.55, 0.45]], 0.03, 0.006));
	parts.push(taper([[-0.1, 0.1], [-0.4, 0.25], [-0.5, 0.55]], 0.025, 0.005));
	parts.push(taper([[0.38, -0.05], [0.62, -0.05]], 0.015, 0.004));
	return any(...parts);
})();
const tornado: Inside = (u, v) => {
	// a wide, ragged funnel snaking down to a thin tail, its bands curved round it
	if (v < -0.7 || v > 0.92 || Math.hypot(u, v) > 0.94) return false;
	const t = (v + 0.7) / 1.62;
	const cx = 0.16 * Math.sin(t * 3.6);
	const hw = (0.66 * Math.pow(1 - t, 1.25) + 0.045) * (1 + 0.09 * Math.sin(t * 31) + 0.05 * Math.sin(t * 71));
	const x = (u - cx) / hw;
	if (Math.abs(x) > 1) return false;
	const k = v * 7.5 + x * x * 0.55 * (1 - t) - x * 0.35;
	return Math.abs(k - Math.round(k)) > 0.11 || t > 0.86;
};
const rainbow: Inside = (u, v) => {
	const r = Math.hypot(u, v - 0.35);
	const cl = blobs([
		[-0.68, 0.45, 0.17],
		[-0.48, 0.48, 0.14],
		[-0.85, 0.5, 0.1],
		[0.68, 0.45, 0.17],
		[0.48, 0.48, 0.14],
		[0.85, 0.5, 0.1]
	]);
	if (v < 0.42 && v > -0.6 && r < 0.88 && r > 0.4) {
		const band = ((r - 0.4) / 0.48) * 4;
		return Math.abs(band - Math.round(band)) > 0.12 || band < 0.1 || band > 3.9;
	}
	return v < 0.6 && cl(u, v);
};
const windSwirl: Inside = (u, v) => {
	const [x, y] = [u - 0.25, v + 0.1];
	const r = Math.hypot(x, y);
	const a = Math.atan2(y, x);
	if (r < 0.42 && r > 0.04) {
		let d = (r / 0.06 - a) % (2 * PI);
		if (d < 0) d += 2 * PI;
		if (Math.min(d, 2 * PI - d) * 0.06 < 0.025 && !(a > 0 && a < PI / 2 && r > 0.3)) return true;
	}
	return (
		(Math.abs(v - 0.32) < 0.03 && u > -0.85 && u < 0.25) ||
		(Math.abs(v - 0.5) < 0.025 && u > -0.6 && u < 0.45) ||
		(Math.abs(v + 0.52) < 0.025 && u > -0.75 && u < 0.1)
	);
};
const hail: Inside = (() => {
	// whole stones well inside the circle, never touching each other
	const r = rng(6);
	const list: number[][] = [];
	for (let tries = 0; list.length < 9 && tries < 2000; tries++) {
		const [x, y, s] = [(r() - 0.5) * 1.7, (r() - 0.5) * 1.7, 0.1 + r() * 0.11];
		if (Math.hypot(x, y) + s > 0.88) continue;
		if (list.some(([x2, y2, s2]) => Math.hypot(x - x2, y - y2) < s + s2 + 0.07)) continue;
		list.push([x, y, s]);
	}
	return minus(
		blobs(list),
		...list.map(([x, y, s]) => disc(x - s * 0.35, y - s * 0.35, s * 0.25))
	);
})();
const dropShape = (cx: number, cy: number, s: number): Inside => (u, v) => {
	const [x, y] = [(u - cx) / s, (v - cy) / s];
	if (Math.hypot(x, y - 0.3) < 0.55) return true;
	if (y < -0.9 || y > 0.3) return false;
	return Math.abs(x) < 0.55 * Math.pow((y + 0.9) / 1.2, 1.6);
};
const drops: Inside = minus(
	any(dropShape(-0.35, -0.2, 0.55), dropShape(0.45, -0.45, 0.35), dropShape(0.35, 0.45, 0.4), dropShape(-0.55, 0.62, 0.22)),
	ellipse(-0.47, -0.05, 0.05, 0.12, 0.3),
	ellipse(0.27, 0.53, 0.035, 0.08, 0.3)
);

// ---- tips ----

const streak: Inside = (u, v) => Math.abs(u) < 0.06 * (1 - Math.abs(v)) + 0.01 && Math.abs(v) < 0.95;
const dropTip: Inside = minus(dropShape(0, 0, 0.95), ellipse(-0.2, 0.25, 0.08, 0.2, 0.3));
const wisp: Inside = (u, v) => {
	const y = v - 0.25 * Math.sin(u * 2.5);
	return Math.abs(u) <= 1 && (Math.abs(y) < 0.12 * (0.6 + 0.4 * Math.cos(u * PI)) || Math.abs(y + 0.35) < 0.05 * (1 - Math.abs(u)));
};
const dashTip: Inside = (u, v) => {
	for (const [y, x0, x1] of [
		[-0.5, -0.8, 0.1],
		[0.0, -0.3, 0.9],
		[0.45, -0.9, -0.1],
		[0.6, 0.3, 0.8]
	])
		if (Math.abs(v - y) < 0.06 && u > x0 && u < x1) return true;
	return disc(0.5, -0.5, 0.09)(u, v) || disc(-0.6, 0.2, 0.08)(u, v);
};
const zigzag: Inside = polyline(
	[
		[-1.05, 0],
		[-0.55, -0.35],
		[-0.1, 0.25],
		[0.4, -0.3],
		[1.05, 0]
	],
	0.07
);
const flakeTip: Inside = dendrite;

// ---- grains ----

const CLOUDG = grainPic('cloud', 'cloud grain', (x, y) => {
	const n = fbm(x, y, 256, 4, 5, 0.55, 17);
	const w = 1 - worley(x, y, 256, 6, 4);
	return levels(n * 0.7 + w * 0.5, 0.3, 0.95);
}, 256);
const FOG = grainPic('fog', 'fog grain', (x, y) => levels(fbm(x, y, 256, 2, 4, 0.5, 23), 0.2, 0.85), 256);

const STREAK = tipPic('rain-streak', 'rain streak', streak);
const DROP = tipPic('drop', 'raindrop with shine', dropTip);
const WISP = tipPic('wisp', 'wisp', wisp);
const DASH = tipPic('snow-dash', 'snow dashes', dashTip);
const BEAM = (TEX.push({
	id: `${P}-beam`,
	name: 'Weather light beam',
	kind: 'tip',
	size: 128,
	// a soft-edged ray, faint at its narrow end
	draw: () =>
		drawField((x, y) => {
			const [u, v] = [((x + 0.5) / 64) - 1, ((y + 0.5) / 64) - 1];
			const t = (u + 1) / 2;
			const hw = 0.12 + 0.75 * t;
			return smooth(hw, hw * 0.55, Math.abs(v)) * smooth(0, 0.4, t) * (Math.abs(u) < 1 ? 1 : 0);
		}, 128)
}), `${P}-beam`);
const ZIG = tipPic('zigzag', 'lightning segment', zigzag);
const FLAKE = tipPic('flake-small', 'snowflake (scatter)', flakeTip);
const CUMULUS = tipPic('puff', 'cloud puff', cloudOf(
	[
		[-0.45, 0.1, 0.38],
		[0.1, -0.2, 0.5],
		[0.55, 0.15, 0.35],
		[0, 0.25, 0.45]
	],
	0.6
));

const brushes: BrushDef[] = [
	st('cumulus', 'Cumulus cloud stamp', 'A big puffy fair-weather cloud with a flat base.', cumulus, 28),
	st('cirrus', 'Wispy cirrus stamp', 'High, thin streaks of cloud swept by the wind.', cirrus, 28),
	st('storm-cloud', 'Storm cloud stamp', 'A heavy thundercloud with a bolt of lightning.', stormCloud, 28),
	st('rain-cloud', 'Rain cloud stamp', 'A cloud with slanting rain falling from it.', rainCloud, 26),
	st('snow-cloud', 'Snow cloud stamp', 'A cloud with little snowflakes falling.', snowCloud, 26),
	st('cloud-outline', 'Cloud outline stamp', 'A cloud drawn as a clean outline.', cloudOutline, 26),
	st('stratus', 'Layered stratus stamp', 'Long flat bands of cloud in layers.', stratus, 28),
	st('sun-cloud', 'Sun behind cloud stamp', 'The sun peeking out from behind a cloud.', sunCloud, 26),
	st('dendrite-flake', 'Fern snowflake stamp', 'A six-armed snowflake with branching arms.', dendrite, 24, 2),
	st('plate-flake', 'Plate snowflake stamp', 'A flat six-sided ice plate with ridges.', plateFlake, 22, 2),
	st('star-plate-flake', 'Star crystal stamp', 'A snow crystal with six flat, straight arms round a hexagon.', starPlate, 22, 2),
	st('simple-flake', 'Simple snowflake stamp', 'A plain six-armed snowflake with round tips.', simpleFlake, 22, 2),
	st('feather-flake', 'Feathery snowflake stamp', 'A delicate snowflake with fine feathery arms.', fernFlake, 24, 2),
	st('lightning-bolt', 'Lightning bolt stamp', 'A bold zigzag bolt of lightning.', lightning, 26),
	st('forked-lightning', 'Forked lightning stamp', 'A jagged flash of lightning splitting into forks.', forked, 28),
	st('tornado', 'Tornado stamp', 'A twisting funnel of wind.', tornado, 28),
	st('rainbow', 'Rainbow arc stamp', 'A rainbow of four bands between two little clouds.', rainbow, 28),
	st('wind-swirl', 'Wind swirl stamp', 'A gust of wind: a curl and streaming lines.', windSwirl, 26),
	st('hailstones', 'Hailstones stamp', 'A scatter of round, shiny hailstones.', hail, 22),
	st('raindrops', 'Raindrop cluster stamp', 'A few raindrops of different sizes, with highlights.', drops, 22),

	brush({ pack: P, slug: 'cloud-shader', name: 'Cloud texture shader', description: 'Soft, billowy texture for painting the body of clouds.',
		base: 'soft', size: 28, spacing: 2.5, opacity: 0.85, texture: { grain: CLOUDG, grainScale: 1, grainStrength: 1 } }),
	brush({ pack: P, slug: 'cloud-dabber', name: 'Billowy cloud dabber', description: 'Puffy little clouds scattered along the stroke, to build up a sky.',
		size: 16, spacing: 0.6, scatter: 1.2, sizeRandom: 0.6, jitter: { light: 0.15 }, texture: { tip: CUMULUS } }),
	brush({ pack: P, slug: 'wispy-streaks', name: 'Wispy cloud streaks', description: 'Long, soft wisps that follow the stroke, for high thin cloud.',
		size: 16, spacing: 1, follow: true, angle: 0, opacity: 0.7, smoothing: 1.5, texture: { tip: WISP } }),
	brush({ pack: P, slug: 'rain-streaks', name: 'Rain streaks', description: 'Thin straight streaks of falling rain, scattered over the stroke.',
		size: 10, spacing: 0.6, scatter: 3, sizeRandom: 0.5, opacity: 0.8, ratio: 1.02, angle: 0, texture: { tip: STREAK } }),
	brush({ pack: P, slug: 'driving-rain', name: 'Driving rain', description: 'Rain slanting hard in the wind, in long fine streaks.',
		size: 14, spacing: 0.8, scatter: 3, sizeRandom: 0.4, opacity: 0.7, ratio: 1.02, angle: 25, texture: { tip: STREAK } }),
	brush({ pack: P, slug: 'drizzle', name: 'Drizzle', description: 'Tiny fine droplets of misty rain.',
		size: 1.5, spacing: 1, scatter: 6, sizeRandom: 0.6, opacity: 0.85, hardness: 0.8 }),
	brush({ pack: P, slug: 'raindrop-scatter', name: 'Raindrop scatter', description: 'Shiny raindrops of mixed sizes along the stroke.',
		size: 8, spacing: 0.5, scatter: 2.5, sizeRandom: 0.6, texture: { tip: DROP } }),
	brush({ pack: P, slug: 'falling-snow', name: 'Falling snow', description: 'Soft round snowflakes drifting, big and small.',
		size: 4, spacing: 0.7, scatter: 5, sizeRandom: 0.8, hardness: 0.5 }),
	brush({ pack: P, slug: 'snowflake-flurry', name: 'Snowflake flurry', description: 'Little branching snowflakes, turned every way.',
		size: 9, spacing: 0.5, scatter: 3, spin: true, sizeRandom: 0.6, jitter: { light: 0.15 }, texture: { tip: FLAKE } }),
	brush({ pack: P, slug: 'blizzard', name: 'Blizzard streaks', description: 'Snow blown sideways in dashes along the stroke.',
		size: 12, spacing: 0.6, scatter: 1.8, follow: true, angle: 0, sizeRandom: 0.5, opacity: 0.85, texture: { tip: DASH } }),
	brush({ pack: P, slug: 'fog', name: 'Fog shader', description: 'Faint, uneven fog that builds up slowly in soft patches.',
		base: 'soft', size: 30, spacing: 2.5, opacity: 0.4, texture: { grain: FOG, grainScale: 1.5, grainStrength: 0.75 } }),
	brush({ pack: P, slug: 'mist-band', name: 'Mist band', description: 'A flat, soft band of mist lying across a valley.',
		base: 'soft', size: 22, spacing: 2.5, opacity: 0.45, ratio: 3, angle: 0, hardness: 0.2 }),
	brush({ pack: P, slug: 'sun-beams', name: 'Sun ray beams', description: 'Widening beams of light that follow the stroke out from the sun.',
		size: 22, spacing: 6, follow: true, followFull: true, angle: 0, opacity: 0.14, smoothing: 1.5, texture: { tip: BEAM } }),
	brush({ pack: P, slug: 'light-shafts', name: 'Light shafts', description: 'Several faint shafts of light at once, for crepuscular rays.',
		size: 3, opacity: 0.35, texture: { strands: { count: 6, spread: 14, wobble: 0.05, taper: 0.5 } } }),
	brush({ pack: P, slug: 'rainbow-band', name: 'Rainbow band', description: 'A soft band whose colour wanders round the rainbow as you paint.',
		size: 18, spacing: 3, opacity: 0.9, hardness: 0.4, jitter: { hue: 1 }, set: { change_color_h: [0, { random: [[0, -0.12], [1, 0.12]] }] } }),
	brush({ pack: P, slug: 'prism-streak', name: 'Prism streak', description: 'Flat streaks in shifting rainbow colours, like light split by glass.',
		size: 10, spacing: 1.2, ratio: 4, follow: true, hardness: 0.9, opacity: 0.85, jitter: { hue: 1, sat: 0.2 } }),
	brush({ pack: P, slug: 'lightning-line', name: 'Lightning line', description: 'Draw a jagged lightning bolt in one stroke: thin at the tip.',
		size: 7, spacing: 0.5, follow: true, angle: 0, sizePressure: 0.7, texture: { tip: ZIG } }),
	brush({ pack: P, slug: 'wind-lines', name: 'Wind lines', description: 'Thin wavering lines in a bunch, to show gusts and breezes.',
		size: 1, opacity: 0.85, texture: { strands: { count: 4, spread: 20, wobble: 0.6, taper: 0.9 } } }),
	brush({ pack: P, slug: 'hail', name: 'Hail scatter', description: 'Hard little hailstones bouncing about the stroke.',
		size: 3, spacing: 0.6, scatter: 4, sizeRandom: 0.5, hardness: 1, jitter: { light: 0.2 } })
];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Weather and sky',
		description: 'Clouds, rain, snowflakes, lightning, fog, sun rays and rainbows.',
		textures: TEX,
		brushes
	}
];
