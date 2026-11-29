/**
 * Celestial: stars, sparkles, moons, planets, comets, suns and galaxies.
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

const P = 'celestial';
type Pt = number[];
const PI = Math.PI;

// ---- picture helpers ----

const TEX: TextureDef[] = [];
const tipPic = (slug: string, name: string, f: Inside, ss = 3) => {
	TEX.push({ id: `${P}-${slug}`, name: `Celestial ${name}`, kind: 'tip', size: 128, draw: () => drawShape(f, 128, ss) });
	return `${P}-${slug}`;
};
const grainPic = (slug: string, name: string, f: (x: number, y: number) => number, size = 128) => {
	TEX.push({ id: `${P}-${slug}`, name: `Celestial ${name}`, kind: 'grain', size, draw: () => drawField(f, size) });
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

/** a tip drawn as a soft field (glows), 0–1 at (u, v) in −1…1 */
const fieldPic = (slug: string, name: string, f: (u: number, v: number) => number) =>
	(TEX.push({
		id: `${P}-${slug}`,
		name: `Celestial ${name}`,
		kind: 'tip',
		size: 128,
		draw: () => drawField((x, y) => f(((x + 0.5) / 128) * 2 - 1, ((y + 0.5) / 128) * 2 - 1), 128)
	}),
	`${P}-${slug}`);

// ---- stars ----

/** a star of n points by its corners: outer radius r, inner radius r·inner */
const starN = (n: number, r: number, inner: number, cx = 0, cy = 0, a0 = -PI / 2): Inside => {
	const f = regular(n, r, inner, a0);
	return (u, v) => f(u - cx, v - cy);
};
/** a four-point star with curved sides: |x|^p + |y|^p < 1 */
const curvy4 = (cx: number, cy: number, rx: number, ry: number, p = 0.5): Inside => (u, v) =>
	Math.pow(Math.abs((u - cx) / rx), p) + Math.pow(Math.abs((v - cy) / ry), p) < 1;

const fourPoint = starN(4, 0.94, 0.28);
const puffyStar: Inside = (() => {
	// a five-point star with its corners rounded off
	const corners = Array.from({ length: 10 }, (_, k) => {
		const a = -PI / 2 + (k * PI) / 5;
		const r = k % 2 ? 0.34 : 0.76;
		return [Math.cos(a) * r, Math.sin(a) * r + 0.04];
	});
	return any(polygon(corners), polyline([...corners, corners[0]], 0.15));
})();
const starOutline: Inside = minus(starN(5, 0.95, 0.42, 0, 0.06), starN(5, 0.72, 0.42, 0, 0.06), disc(0, 0.06, 0.08));
const sixPoint: Inside = minus(starN(6, 0.94, 0.55), regular(6, 0.25, 1, 0));
const compass: Inside = any(starN(4, 0.95, 0.16), starN(4, 0.62, 0.3, 0, 0, -PI / 4));
const burst: Inside = starN(12, 0.94, 0.62);
const twinkle = fieldPic('twinkle', 'twinkle', (u, v) => {
	const r = Math.hypot(u, v);
	const ray = Math.max(
		Math.max(0, 1 - Math.abs(v) / (0.05 * (1 - Math.abs(u)) + 0.005)) * (Math.abs(u) < 0.95 ? 1 : 0),
		Math.max(0, 1 - Math.abs(u) / (0.05 * (1 - Math.abs(v)) + 0.005)) * (Math.abs(v) < 0.95 ? 1 : 0)
	);
	const glow = Math.exp(-((r / 0.22) ** 2));
	return Math.min(1, ray + glow * 1.1);
});
const glint: Inside = (u, v) => {
	const h = Math.abs(v) < 0.04 * Math.pow(Math.max(0, 1 - Math.abs(u) / 0.95), 1.5);
	const vv = Math.abs(u) < 0.035 * Math.pow(Math.max(0, 1 - Math.abs(v) / 0.6), 1.5);
	const [x, y] = [(u + v) * Math.SQRT1_2, (u - v) * Math.SQRT1_2];
	const d1 = Math.abs(y) < 0.02 * Math.max(0, 1 - Math.abs(x) / 0.3);
	const d2 = Math.abs(x) < 0.02 * Math.max(0, 1 - Math.abs(y) / 0.3);
	return h || vv || d1 || d2 || disc(0, 0, 0.07)(u, v);
};
const sparkleTrio: Inside = any(curvy4(-0.2, 0.15, 0.6, 0.78), curvy4(0.55, -0.55, 0.3, 0.38), curvy4(0.6, 0.55, 0.18, 0.24));
const nova: Inside = (() => {
	const r = rng(8);
	const rays = Array.from({ length: 28 }, (_, i) => [(i / 28) * 2 * PI + r() * 0.1, 0.45 + r() * 0.5, 0.018 + r() * 0.02]);
	return (u, v) => {
		if (Math.hypot(u, v) < 0.16) return true;
		return rays.some(([a, l, w]) => {
			const along = u * Math.cos(a) + v * Math.sin(a);
			const across = -u * Math.sin(a) + v * Math.cos(a);
			return along > 0 && along < l && Math.abs(across) < w * (1 - along / l);
		});
	};
})();

// ---- moons ----

const craters = (seed: number, n: number, R: number): Inside[] => {
	const r = rng(seed);
	return Array.from({ length: n }, () => {
		const a = r() * 2 * PI;
		const d = Math.sqrt(r()) * R * 0.8;
		const s = 0.04 + r() * 0.1;
		return r() < 0.5 ? disc(Math.cos(a) * d, Math.sin(a) * d, s) : ring(Math.cos(a) * d, Math.sin(a) * d, s + 0.02, 0.03);
	});
};
const fullMoon: Inside = minus(disc(0, 0, 0.9), ...craters(4, 12, 0.9));
const thinCrescent: Inside = minus(disc(0, 0, 0.88), disc(0.24, -0.12, 0.78));
const halfMoon: Inside = (u, v) => disc(0, 0, 0.88)(u, v) && u < 0 && !craters(9, 5, 0.8).some((c) => c(u, v));
/** the whole disc as a thin outline, lit all but a crescent on the right, craters kept off the edge */
const gibbous: Inside = any(
	ring(0, 0, 0.9, 0.04),
	minus(
		disc(0, 0, 0.82),
		(u, v) => u > 0 && (u / 0.46) ** 2 + (v / 0.82) ** 2 > 1,
		ring(-0.36, -0.3, 0.14, 0.035),
		disc(-0.08, 0.3, 0.09),
		ring(0.14, -0.42, 0.09, 0.03),
		disc(-0.5, 0.28, 0.06),
		ring(0.06, 0.02, 0.07, 0.025),
		disc(-0.22, -0.02, 0.04),
		disc(0.16, 0.48, 0.05)
	)
);
const phases: Inside = (() => {
	// five little moons, new to full
	const parts: Inside[] = [];
	const xs = [-0.72, -0.36, 0, 0.36, 0.72];
	xs.forEach((x, i) => {
		const R = 0.16;
		const lit = i / 4; // 0 new … 1 full
		parts.push((u, v) => {
			const [dx, dy] = [u - x, v];
			if (dx * dx + dy * dy > R * R) return false;
			if (Math.abs(Math.hypot(dx, dy) - R) < 0.018) return true;
			const term = R * (1 - 2 * lit);
			// lit to the right of the terminator
			return dx > term * Math.sqrt(Math.max(0, 1 - (dy / R) ** 2));
		});
	});
	return any(...parts);
})();
const ringedPlanet: Inside = (u, v) => {
	const [c, s] = [Math.cos(-0.35), Math.sin(-0.35)];
	const [x, y] = [u * c - v * s, u * s + v * c];
	const planet = Math.hypot(u, v) < 0.48;
	const e = (x / 0.92) ** 2 + (y / 0.24) ** 2;
	const ringBand = e < 1 && e > 0.62;
	// in front of the planet, the ring has a thin gap on either side
	const gap = y > 0 && ((e > 0.5 && e <= 0.62) || (e >= 1 && e < 1.14));
	if (ringBand) return true;
	if (!planet || gap) return false;
	return Math.abs(Math.sin(y * 16 + 0.5)) > 0.2;
};
const bandedPlanet: Inside = (u, v) => {
	if (Math.hypot(u, v) > 0.88) return false;
	const y = v + 0.08 * u;
	if (ellipse(0.3, 0.25, 0.16, 0.08, 0.08)(u, v)) return !ellipse(0.3, 0.25, 0.09, 0.04, 0.08)(u, v);
	return !(Math.abs(y + 0.4) < 0.04 || Math.abs(y + 0.1) < 0.06 || Math.abs(y - 0.45) < 0.035 || Math.abs(y - 0.62) < 0.02);
};
const asteroid: Inside = (() => {
	const r = rng(14);
	const bumps = Array.from({ length: 6 }, () => [r() * 2 * PI, 0.04 + r() * 0.08, 2 + Math.floor(r() * 4)]);
	const body = polar((a) => 0.72 + bumps.reduce((s, [p, amp, f]) => s + amp * Math.cos(a * f + p), 0));
	return minus(turn(body, 0.3), ...craters(33, 9, 0.7));
})();

// ---- comets, suns, galaxies ----

const comet: Inside = (() => {
	const head = disc(0.55, -0.55, 0.2);
	const tails: Inside[] = [];
	for (const [off, l, w] of [
		[0, 1.45, 0.17],
		[0.16, 1.2, 0.07],
		[-0.16, 1.15, 0.07],
		[0.28, 0.9, 0.04],
		[-0.28, 0.85, 0.04]
	]) {
		const a = (3 * PI) / 4 + off * 0.8;
		const end = [0.55 + Math.cos(a) * l, -0.55 + Math.sin(a) * l];
		tails.push(taper(curve([0.55, -0.55], [(0.55 + end[0]) / 2 + off * 0.2, (-0.55 + end[1]) / 2 + off * 0.2], end, 10), w, 0.005));
	}
	return (u, v) => Math.hypot(u, v) < 0.97 && (head(u, v) || tails.some((t) => t(u, v)));
})();
const shootingStar: Inside = any(
	starN(5, 0.34, 0.42, 0.52, -0.5, -PI / 2 + 0.3),
	taper([[0.3, -0.3], [-0.75, 0.62]], 0.06, 0.008),
	taper([[0.42, -0.18], [-0.45, 0.68]], 0.035, 0.005),
	taper([[0.22, -0.42], [-0.7, 0.3]], 0.035, 0.005)
);
const constellation: Inside = (() => {
	const pts = [
		[-0.78, 0.35],
		[-0.42, 0.05],
		[-0.05, 0.18],
		[0.25, -0.2],
		[0.62, -0.05],
		[0.75, -0.6],
		[0.25, -0.2],
		[0.18, 0.62]
	];
	const lines = polyline(pts.slice(0, 6), 0.012);
	return any(lines, polyline([pts[3], pts[7]], 0.012), ...pts.map(([x, y], i) => starN(4, i % 3 ? 0.09 : 0.14, 0.35, x, y)), ...pts.map(([x, y]) => disc(x, y, 0.045)));
})();
const sunStraight: Inside = (u, v) => {
	const r = Math.hypot(u, v);
	if (r < 0.48) return !(r < 0.4 && r > 0.37);
	const a = Math.atan2(v, u);
	const k = (((a / (2 * PI)) * 12) % 1 + 1) % 1;
	const w = Math.abs(k - 0.5) * 2; // 0 in the middle of a ray
	return r > 0.56 && r < 0.94 - w * 0.4 && w < 0.4 * (1 - (r - 0.56) / 0.4);
};
const sunWavy: Inside = (u, v) => {
	const r = Math.hypot(u, v);
	if (r < 0.42) return true;
	const a = Math.atan2(v, u);
	// flame-like rays that sway sideways as they go out
	const k = (((a + 0.25 * Math.sin(r * 14)) / (2 * PI)) * 10 + 10) % 1;
	const w = Math.abs(k - 0.5) * 2;
	return r > 0.5 && r < 0.93 && w < 0.5 * (1 - (r - 0.5) / 0.43);
};
const eclipse: Inside = (u, v) => {
	const r = Math.hypot(u, v);
	if (r < 0.5) return true;
	if (r < 0.56) return false;
	const a = Math.atan2(v, u);
	const edge = 0.68 + 0.12 * Math.abs(Math.sin(a * 7)) + 0.12 * Math.pow(Math.abs(Math.sin(a * 3 + 1)), 4);
	if (r > edge) return false;
	return Math.abs(Math.sin(a * 48)) > 0.25 * (r - 0.56) * 6 || r < 0.62;
};
/** a big bright core, two thin arms wound more than a full turn round it, a few stars */
const galaxyStars: Inside[] = [[-0.78, -0.42, 0.04], [0.74, 0.5, 0.035], [0.5, -0.7, 0.03], [-0.55, 0.66, 0.03], [0.82, -0.18, 0.025], [-0.2, -0.82, 0.025]].map(([x, y, r]) => disc(x, y, r));
const galaxy: Inside = (u, v) => {
	if (galaxyStars.some((s) => s(u, v))) return true;
	const [c, sn] = [Math.cos(0.4), Math.sin(0.4)];
	const [x, y] = [u * c - v * sn, (u * sn + v * c) / 0.66];
	const r = Math.hypot(x, y);
	if (r < 0.3) return true;
	if (r > 0.98 || Math.hypot(u, v) > 0.94) return false;
	const a = Math.atan2(y, x);
	for (const arm of [0, PI]) {
		let d = (a - arm - Math.log(r / 0.27) * 5.2) % (2 * PI);
		if (d < 0) d += 2 * PI;
		const dd = Math.min(d, 2 * PI - d);
		if (dd < 0.55 * (1 - r) + 0.12) return true;
	}
	return false;
};

// ---- tips ----

const meteor: Inside = (u, v) => {
	// a streak left to right, its head at the right
	if (disc(0.78, 0, 0.12)(u, v)) return true;
	if (u > 0.78 || u < -0.95) return false;
	return Math.abs(v) < 0.1 * Math.pow((u + 0.95) / 1.73, 1.5);
};
const constLine: Inside = any((u, v) => Math.abs(v) < 0.035 && Math.abs(u) <= 1, starN(4, 0.42, 0.3), disc(0, 0, 0.16));
const ringTip: Inside = ring(0, 0, 0.9, 0.12);
const tinyPlanet: Inside = (u, v) => {
	const [c, s] = [Math.cos(-0.4), Math.sin(-0.4)];
	const [x, y] = [u * c - v * s, u * s + v * c];
	const e = (x / 0.95) ** 2 + (y / 0.28) ** 2;
	return (Math.hypot(u, v) < 0.5 && !(e < 0.6 && e > 0.42 && y > 0)) || (e < 1 && e > 0.6);
};

// ---- grains ----

const DUST = grainPic('galaxy-dust', 'galaxy dust grain', (x, y) => {
	const n = fbm(x, y, 256, 4, 5, 0.6, 3);
	const s = white(x, y, 9) > 0.985 ? 1 : 0;
	return Math.min(1, Math.pow(n, 1.8) * 1.6 + s);
}, 256);
const MILKY = grainPic('milky-way', 'star speckle grain', (x, y) => {
	const w = white(x, y, 4);
	const n = fbm(x, y, 128, 8, 3, 0.5, 2);
	return w > 0.93 - n * 0.12 ? 0.5 + w * 0.5 : n * 0.25;
});
const NEBULA = grainPic('nebula', 'nebula grain', (x, y) => {
	const wx = fbm(x, y, 256, 4, 3, 0.5, 31) * 60;
	const wy = fbm(x, y, 256, 4, 3, 0.5, 37) * 60;
	const n = fbm(x + wx, y + wy, 256, 4, 5, 0.55, 5);
	return Math.pow(levels(n, 0.25, 0.75), 1.3);
}, 256);
const CRATER = tipPic('crater', 'crater rim', minus(disc(0, 0, 0.92), disc(0.14, 0.14, 0.72)));

const FOUR = tipPic('four-small', 'four-point (scatter)', curvy4(0, 0, 0.75, 0.95));
const EIGHT = tipPic('eight-small', 'eight-point (scatter)', compass);
const METEOR = tipPic('meteor', 'meteor streak', meteor);
const CLINE = tipPic('constellation-line', 'constellation segment', constLine);
const RING = tipPic('flare-ring', 'flare ring', ringTip);
const PLANET = tipPic('tiny-planet', 'tiny planet', tinyPlanet);

const brushes: BrushDef[] = [
	st('four-point-star', 'Four-point star stamp', 'A sharp four-pointed star with straight sides.', fourPoint),
	st('puffy-star', 'Puffy star stamp', 'A soft, round-pointed five-point star.', puffyStar),
	st('star-outline', 'Star outline stamp', 'A five-point star drawn as an outline.', starOutline),
	st('six-point-star', 'Six-point star stamp', 'A six-pointed star with a hexagon cut in the middle.', sixPoint),
	st('compass-star', 'Compass star stamp', 'An eight-pointed star: four long points and four short ones.', compass),
	st('starburst', 'Starburst stamp', 'A twelve-pointed burst, for badges and bright stars.', burst),
	brush({ pack: P, slug: 'twinkle', name: 'Glowing twinkle stamp', description: 'A soft glowing star with four fine rays.', size: 24, hardness: 1, texture: { tip: twinkle, stamp: true } }),
	st('glint', 'Lens glint stamp', 'A glint of light: long thin rays across a bright point.', glint),
	st('sparkle-trio', 'Sparkle trio stamp', 'Three curved sparkles of different sizes, for shine on anything.', sparkleTrio),
	st('nova', 'Nova burst stamp', 'A bright point bursting into rays of uneven length.', nova, 26),
	st('full-moon', 'Cratered moon stamp', 'A full moon covered in craters.', fullMoon, 26),
	st('thin-crescent', 'Thin crescent stamp', 'A slender crescent moon.', thinCrescent),
	st('half-moon', 'Half moon stamp', 'A half moon, lit on one side, with a few craters.', halfMoon),
	st('gibbous-moon', 'Gibbous moon stamp', 'A moon a few days from full, with craters.', gibbous),
	st('moon-phases', 'Moon phases stamp', 'Five little moons in a row, from new moon to full.', phases, 30),
	st('ringed-planet', 'Ringed planet stamp', 'A banded planet with a tilted ring around it.', ringedPlanet, 26),
	st('banded-planet', 'Banded planet stamp', 'A big gas planet with cloud bands and a storm spot.', bandedPlanet, 26),
	st('asteroid', 'Asteroid stamp', 'A lumpy rock covered in craters.', asteroid),
	st('comet', 'Comet stamp', 'A comet with a bright head and a fanned tail.', comet, 28),
	st('shooting-star', 'Shooting star stamp', 'A star with streaks of light behind it.', shootingStar, 26),
	st('constellation', 'Constellation stamp', 'A made-up constellation: stars joined by fine lines.', constellation, 30),
	st('sun-rays', 'Rayed sun stamp', 'A sun with a ring and twelve pointed rays.', sunStraight, 26),
	st('sun-flames', 'Flaming sun stamp', 'A sun with swirling, flame-like rays.', sunWavy, 26),
	st('eclipse', 'Eclipse stamp', 'A dark moon in front of the sun, with a streaky corona round it.', eclipse, 26),
	st('spiral-galaxy', 'Spiral galaxy stamp', 'A galaxy with two spiral arms around a bright core.', galaxy, 28),

	brush({ pack: P, slug: 'starfield', name: 'Starfield spray', description: 'Tiny stars of every size sprayed across the sky.',
		size: 2.5, spacing: 0.8, scatter: 6, sizeRandom: 1, hardness: 0.9, jitter: { light: 0.3 } }),
	brush({ pack: P, slug: 'sparkle-scatter', name: 'Starry sparkle scatter', description: 'Curved four-point sparkles of mixed sizes along the stroke.',
		size: 9, spacing: 0.45, scatter: 2.5, sizeRandom: 0.8, jitter: { light: 0.2 }, texture: { tip: FOUR } }),
	brush({ pack: P, slug: 'twinkle-trail', name: 'Twinkle trail', description: 'Soft glowing twinkles strewn along the stroke.',
		size: 12, spacing: 0.8, scatter: 1.5, sizeRandom: 0.7, texture: { tip: twinkle } }),
	brush({ pack: P, slug: 'glitter', name: 'Cosmic glitter', description: 'Small eight-point stars turned every way, shifting in colour.',
		size: 6, spacing: 0.9, scatter: 3, spin: true, sizeRandom: 0.6, jitter: { hue: 0.4, light: 0.3 }, texture: { tip: EIGHT } }),
	brush({ pack: P, slug: 'star-dust', name: 'Star dust', description: 'Dense specks of tiny stars, for glittering trails and night skies.',
		size: 3, spacing: 1.5, scatter: 3.5, spin: true, sizeRandom: 0.8, texture: { tip: FOUR } }),
	brush({ pack: P, slug: 'meteor-shower', name: 'Meteor shower', description: 'Streaks of light flying along the stroke, scattered about it.',
		size: 14, spacing: 0.7, scatter: 2, follow: true, followFull: true, angle: 0, sizeRandom: 0.5, texture: { tip: METEOR } }),
	brush({ pack: P, slug: 'constellation-line', name: 'Constellation line', description: 'Stars joined by a fine line: draw your own constellations.',
		size: 9, spacing: 0.5, follow: true, angle: 0, smoothing: 2, texture: { tip: CLINE } }),
	brush({ pack: P, slug: 'comet-tail', name: 'Comet tail strands', description: 'Fine, slightly fanned streaks in one stroke, for comet tails and light trails.',
		size: 1.4, sizePressure: 0.6, opacity: 0.85, texture: { strands: { count: 9, spread: 14, wobble: 0.2, taper: 0.95 } } }),
	brush({ pack: P, slug: 'galaxy-dust', name: 'Galaxy dust shader', description: 'Soft cloudy dust with a sprinkle of stars, for galaxies and the night sky.',
		base: 'soft', size: 28, spacing: 2.5, opacity: 0.95, texture: { grain: DUST, grainScale: 1.2, grainStrength: 0.9 } }),
	brush({ pack: P, slug: 'milky-way', name: 'Milky Way band', description: 'Countless pinprick stars thickening into a band: sweep it across a night sky.',
		base: 'soft', size: 26, spacing: 2.5, opacity: 0.85, texture: { grain: MILKY, grainScale: 1, grainStrength: 1 } }),
	brush({ pack: P, slug: 'nebula', name: 'Nebula cloud shader', description: 'Swirling wisps of cosmic cloud: layer colours for nebulae.',
		base: 'soft', size: 26, spacing: 2.5, opacity: 0.9, jitter: { hue: 0.15 }, texture: { grain: NEBULA, grainScale: 1.5, grainStrength: 0.85 } }),
	brush({ pack: P, slug: 'starlight-glow', name: 'Starlight glow', description: 'A very soft, faint glow that builds up gently around stars and moons.',
		base: 'soft', size: 28, spacing: 2.5, opacity: 0.6, hardness: 0.2 }),
	brush({ pack: P, slug: 'tiny-planets', name: 'Tiny planet scatter', description: 'Little ringed planets in many colours, scattered and tilted.',
		size: 10, spacing: 0.35, scatter: 2.5, spin: true, sizeRandom: 0.6, jitter: { hue: 0.8, light: 0.2 }, texture: { tip: PLANET } }),
	brush({ pack: P, slug: 'lens-flare', name: 'Lens flare rings', description: 'See-through rings of light in a line, as a camera catches the sun.',
		size: 14, spacing: 0.35, scatter: 0.3, sizeRandom: 0.8, opacity: 0.5, jitter: { hue: 0.2 }, texture: { tip: RING } }),
	brush({ pack: P, slug: 'craters', name: 'Crater scatter', description: 'Crater rims lit from one side, big and small, for moons and asteroids.',
		size: 9, spacing: 0.6, scatter: 2, sizeRandom: 0.8, jitter: { light: 0.2 }, texture: { tip: CRATER } })
];

export const PACKS: PackDef[] = [
	{
		id: P,
		name: 'Celestial',
		description: 'Stars, sparkles, moons, planets, comets, suns and galaxies to stamp, scatter and shade.',
		textures: TEX,
		brushes
	}
];
