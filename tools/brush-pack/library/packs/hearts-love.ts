/**
 * Hearts & love: hearts in many styles, kiss prints, lips, a love letter, ribbons, and
 * scatter and line brushes of hearts. Every picture is drawn here from maths.
 */
import { brush, stamp, type PackDef, type TextureDef } from '../recipes.ts';
import {
	any,
	disc,
	drawField,
	drawShape,
	ellipse,
	inPoly,
	minus,
	mirror,
	polygon,
	rect,
	ring,
	segDist,
	taper,
	curve,
	turn,
	type Inside
} from '../raster.ts';

const P = 'hearts-love';
type Pt = number[];

// ---- helpers ----

/** a heart's outline (the classic parametric heart), centred at (cx, cy), about ±s across */
function H(cx = 0, cy = 0, s = 0.8, rot = 0, n = 64): Pt[] {
	const [c, si] = [Math.cos(rot), Math.sin(rot)];
	return Array.from({ length: n }, (_, i) => {
		const t = (i / n) * Math.PI * 2;
		const x = Math.sin(t) ** 3;
		const y = -(13 * Math.cos(t) - 5 * Math.cos(2 * t) - 2 * Math.cos(3 * t) - Math.cos(4 * t)) / 16 - 0.155;
		return [cx + s * (x * c - y * si), cy + s * (x * si + y * c)];
	});
}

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

/** every other piece of a closed outline: a dashed line */
function dashes(pts: Pt[], w: number, every = 2): Inside {
	const segs: Pt[][] = [];
	for (let i = 0; i < pts.length; i += every) segs.push([pts[i], pts[(i + 1) % pts.length]]);
	const fs = segs.map((s) => line(s, w));
	return any(...fs);
}

/** a four-pointed glint at (cx, cy), radius r */
const glint =
	(cx: number, cy: number, r: number, k = 0.5): Inside =>
	(u, v) =>
		Math.abs((u - cx) / r) ** k + Math.abs((v - cy) / r) ** k < 1;

const tip = (slug: string, name: string, shape: Inside, ss = 3): TextureDef => ({
	id: `${P}-${slug}`,
	name: `Hearts: ${name}`,
	kind: 'tip',
	size: 128,
	draw: () => drawShape(shape, 128, ss)
});

// ---- the pictures ----

const outlineHeart = line(H(0, 0.02, 0.84), 0.085, true);
const doubleHeart = any(line(H(0, 0.02, 0.86), 0.055, true), line(H(0, 0.05, 0.56), 0.055, true));
const doodleHeart = any(
	line(H(-0.1, 0.1, 0.7, -0.15), 0.05, true),
	fill(H(-0.1, 0.12, 0.28, -0.15)),
	line([[0.5, -0.62], [0.62, -0.82]], 0.04),
	line([[0.66, -0.5], [0.86, -0.6]], 0.04),
	line([[0.7, -0.3], [0.9, -0.28]], 0.04)
);
/** a heart outline drawn three times, loosely */
const sketchy = (() => {
	const wob = (k: number, sc: number, rot: number, dx: number, dy: number) =>
		H(dx, dy, sc, rot, 72).map(([x, y], i) => {
			const t = (i / 72) * Math.PI * 2;
			return [x + 0.025 * Math.sin(5 * t + k), y + 0.025 * Math.cos(4 * t + 2 * k)];
		});
	return any(
		line(wob(0, 0.82, 0.04, 0, 0.02), 0.03, true),
		line(wob(1.7, 0.78, -0.06, 0.03, 0.04), 0.022, true),
		line(wob(3.1, 0.86, 0.0, -0.03, 0.0), 0.018, true)
	);
})();
const wing: Inside = (() => {
	const feathers = [0, 1, 2, 3].map((i) => ellipse(-0.56 - i * 0.03, -0.06 - i * 0.12, 0.34 - i * 0.03, 0.075, 0.25 + i * 0.32));
	return any(...feathers);
})();
const wingedHeart = any(fill(H(0, 0.1, 0.42)), minus(mirror(wing), fill(H(0, 0.1, 0.5))));
const puffyHeartDraw = () => {
	const body = fill(H(0, 0.02, 0.86));
	const rim = minus(body, fill(H(0.01, 0.0, 0.72)));
	const shine = any(ellipse(-0.42, -0.36, 0.15, 0.07, -0.7), disc(-0.2, -0.5, 0.045));
	return drawField((x, y) => {
		let s = 0;
		for (let j = 0; j < 2; j++)
			for (let i = 0; i < 2; i++) {
				const u = ((x + (i + 0.5) / 2) / 128) * 2 - 1;
				const v = ((y + (j + 0.5) / 2) / 128) * 2 - 1;
				s += shine(u, v) ? 0 : rim(u, v) ? 1 : body(u, v) ? 0.72 : 0;
			}
		return s / 4;
	}, 128);
};
const stitched = minus(fill(H(0, 0.02, 0.88)), dashes(H(0, 0.04, 0.68, 0, 48), 0.03));
/** a broken heart: the halves pulled apart along a zigzag */
const brokenHeart: Inside = (() => {
	const zz = [[0, -0.75], [-0.12, -0.42], [0.1, -0.12], [-0.1, 0.18], [0.07, 0.48], [0, 1]];
	const zig = (v: number) => {
		for (let i = 1; i < zz.length; i++)
			if (v <= zz[i][1]) {
				const t = (v - zz[i - 1][1]) / (zz[i][1] - zz[i - 1][1]);
				return zz[i - 1][0] + t * (zz[i][0] - zz[i - 1][0]);
			}
		return 0;
	};
	const h = fill(H(0, 0.02, 0.8));
	return (u, v) => {
		const z = zig(Math.max(-0.75, v));
		if (u < z - 0.03) return turn(h, 0.08)(u + 0.07, v);
		if (u > z + 0.03) return turn(h, -0.08)(u - 0.07, v);
		return false;
	};
})();
const balloon = any(
	minus(fill(H(0.05, -0.3, 0.62, 0.12)), ellipse(-0.25, -0.58, 0.1, 0.05, -0.6)),
	polygon([[-0.04, 0.36], [0.06, 0.36], [0.0, 0.26]]),
	taper(curve([0.01, 0.36], [-0.25, 0.62], [0.1, 0.93]), 0.022, 0.014)
);
const lockHeart = any(
	minus(fill(H(0, 0.24, 0.62)), disc(0, 0.12, 0.1), polygon([[-0.05, 0.14], [0.05, 0.14], [0.08, 0.38], [-0.08, 0.38]])),
	(u, v) => v < -0.12 && ring(0, -0.32, 0.36, 0.1)(u, v),
	(u, v) => v >= -0.32 && v < -0.05 && Math.abs(Math.abs(u) - 0.31) < 0.05
);
const lips: Inside = (u, v) => {
	const W = 0.88;
	if (Math.abs(u) >= W) return false;
	const w = Math.sqrt(1 - (u / W) ** 2);
	const top = -0.42 * w ** 0.8 * (1 - 0.3 * Math.exp(-((u / 0.14) ** 2)));
	const mid = 0.02 - 0.05 * Math.exp(-((u / 0.25) ** 2)) * w;
	const bot = 0.46 * w ** 0.9;
	const gap = 0.035 * w;
	return (v > top && v < mid - gap) || (v > mid + gap && v < bot);
};
/** a kiss print: lips pressed on paper, with the little creases showing as gaps */
const kissPrint: Inside = (() => {
	const creases: Inside[] = [];
	for (const x of [-0.52, -0.3, 0.3, 0.52]) creases.push(taper([[x, -0.03], [x * 1.12, -0.22]], 0.026, 0.006));
	for (const x of [-0.4, -0.14, 0.14, 0.4]) creases.push(taper([[x, 0.07], [x * 1.12, 0.3]], 0.026, 0.006));
	return minus(lips, ...creases);
})();
const shrink = (f: Inside, k: number, dx = 0, dy = 0, rot = 0): Inside => {
	const [c, s] = [Math.cos(-rot), Math.sin(-rot)];
	return (u, v) => {
		const [x, y] = [(u - dx) / k, (v - dy) / k];
		return f(x * c - y * s, x * s + y * c);
	};
};
const kissHeart = any(shrink(kissPrint, 0.76, -0.12, 0.2, -0.18), fill(H(0.44, -0.42, 0.28, 0.3)));
const envelope = (() => {
	const frame = minus(rect(0, 0.05, 0.84, 0.54), rect(0, 0.05, 0.77, 0.47));
	const flap = line([[-0.8, -0.46], [0, 0.14], [0.8, -0.46]], 0.035);
	const low = line([[-0.8, 0.56], [-0.22, 0.12]], 0.03);
	const low2 = line([[0.8, 0.56], [0.22, 0.12]], 0.03);
	const seal = fill(H(0, 0.16, 0.24));
	return any(minus(any(frame, flap, low, low2), line(H(0, 0.16, 0.24), 0.07, true)), seal);
})();
const bow = (() => {
	const loop = minus(ellipse(-0.44, -0.14, 0.42, 0.27, 0.32), ellipse(-0.46, -0.13, 0.26, 0.12, 0.32));
	const tail = polygon([[-0.06, 0.06], [-0.44, 0.78], [-0.3, 0.7], [-0.22, 0.86], [0.04, 0.12]]);
	return any(minus(mirror(any(loop, tail)), ellipse(0, -0.02, 0.2, 0.22)), ellipse(0, -0.02, 0.13, 0.16));
})();
const sparklyHeart = any(
	line(H(0, 0.12, 0.6), 0.075, true),
	glint(0.62, -0.62, 0.28),
	glint(-0.72, -0.2, 0.17),
	glint(0.66, 0.4, 0.14),
	disc(-0.5, 0.6, 0.04),
	disc(0.32, -0.78, 0.035)
);
const badge = minus(disc(0, 0, 0.92), ring(0, 0, 0.82, 0.045), fill(H(0, 0.02, 0.52)));
const cluster = any(
	fill(H(-0.28, 0.2, 0.52, -0.25)),
	minus(fill(H(0.42, -0.32, 0.4, 0.3)), line(H(-0.28, 0.2, 0.52, -0.25), 0.05, true)),
	minus(fill(H(0.45, 0.55, 0.26, 0.2)), line(H(-0.28, 0.2, 0.52, -0.25), 0.05, true))
);
const heartKey = turn(
	any(
		line(H(0, -0.58, 0.34), 0.06, true),
		rect(0, 0.2, 0.055, 0.5),
		rect(0.13, 0.62, 0.1, 0.045),
		rect(0.1, 0.44, 0.07, 0.04)
	),
	0.55
);
const twoHearts = any(line(H(-0.28, -0.08, 0.52, -0.28), 0.06, true), line(H(0.3, 0.12, 0.52, 0.28), 0.06, true));
const wreath = (() => {
	const hs: Inside[] = [];
	for (let i = 0; i < 10; i++) {
		const a = (i / 10) * Math.PI * 2;
		hs.push(fill(H(Math.cos(a) * 0.68, Math.sin(a) * 0.68, 0.2, a + Math.PI / 2, 40)));
	}
	return any(ring(0, 0, 0.7, 0.03), ...hs);
})();
const gemHeart = minus(
	fill(H(0, 0.02, 0.86)),
	line([[-0.9, -0.2], [0.9, -0.2]], 0.025),
	line([[-0.46, -0.2], [0, 0.9]], 0.025),
	line([[0.46, -0.2], [0, 0.9]], 0.025),
	line([[0, -0.4], [-0.2, -0.2], [-0.42, -0.72]], 0.025),
	line([[0, -0.4], [0.2, -0.2], [0.42, -0.72]], 0.025)
);
const stripedHeart = any(
	line(H(0, 0.02, 0.86), 0.05, true),
	(() => {
		const inner = fill(H(0, 0.04, 0.68));
		return (u: number, v: number) => inner(u, v) && Math.abs(((u + v + 4) % 0.22) - 0.11) < 0.045;
	})()
);
const dottedHeart = any(
	...H(0, 0.03, 0.82, 0, 26).map(([x, y]) => disc(x, y, 0.065)),
	...H(0, 0.06, 0.4, 0, 12).map(([x, y]) => disc(x, y, 0.045))
);
const roseBud = (() => {
	// a closed bud: an inner petal coming to a point, wrapped by a cup-shaped outer petal
	const inner = fill([...curve([0, -0.2], [-0.5, -0.5], [-0.04, -0.9]), ...curve([-0.04, -0.9], [0.16, -0.7], [0.3, -0.62]), ...curve([0.3, -0.62], [0.36, -0.36], [0, -0.2]).slice(1)]);
	const cupEdge = curve([0.4, -0.52], [0.0, -0.22], [-0.4, -0.56]);
	const cup = fill([...curve([-0.4, -0.56], [-0.46, -0.02], [0, 0.0]), ...curve([0, 0.0], [0.46, -0.02], [0.4, -0.52]).slice(1), ...cupEdge.slice(1)]);
	const head = any(minus(inner, line(cupEdge, 0.06)), cup);
	const sepal = (dir: number) => taper(curve([0, -0.02], [dir * 0.5, 0.02], [dir * 0.56, -0.36]), 0.08, 0.012);
	const sepals = minus(any(sepal(-1), sepal(1), taper(curve([0, -0.02], [0.08, -0.2], [0.04, -0.34]), 0.06, 0.01)), line([...curve([-0.4, -0.56], [-0.46, -0.02], [0, 0.0]), ...curve([0, 0.0], [0.46, -0.02], [0.4, -0.52]).slice(1)], 0.05), minus(cup, disc(0, -0.02, 0.12)));
	const leaf = (cx: number, cy: number, a: number) => minus(ellipse(cx, cy, 0.26, 0.1, a), line([[cx - Math.cos(a) * 0.2, cy - Math.sin(a) * 0.2], [cx + Math.cos(a) * 0.2, cy + Math.sin(a) * 0.2]], 0.015));
	return any(head, sepals, disc(0, 0.04, 0.09), taper(curve([0, 0.05], [0.06, 0.5], [-0.03, 0.92]), 0.045, 0.03), leaf(-0.26, 0.58, -0.5), leaf(0.26, 0.45, 0.5));
})();
const lacyHeart = minus(
	any(fill(H(0, 0.02, 0.74)), ...H(0, 0.02, 0.76, 0, 22).map(([x, y]) => disc(x, y, 0.09))),
	...H(0, 0.03, 0.6, 0, 20).map(([x, y]) => disc(x, y, 0.035)),
	line(H(0, 0.05, 0.42), 0.025, true)
);

// tips for scatter and line brushes
const solidHeart = fill(H(0, 0.02, 0.92));
const chainHeart = any(line(H(0, 0.02, 0.5), 0.08, true), line([[-1, 0.0], [-0.52, 0.0]], 0.06), line([[0.52, 0], [1, 0]], 0.06));
const garland = any(
	line(curve([-1, -0.02], [0, 0.42], [1, -0.02], 16), 0.04),
	line([[0, 0.2], [0, 0.42]], 0.025),
	fill(H(0, 0.62, 0.3))
);
const kissLine = shrink(kissPrint, 0.82);
const heartbeat = line(
	[[-1, 0], [-0.42, 0], [-0.32, -0.14], [-0.22, 0], [-0.12, 0.22], [0.0, -0.72], [0.12, 0.42], [0.22, 0], [0.4, 0], [0.5, -0.1], [0.6, 0], [1, 0]],
	0.05
);
const twistRibbon: Inside = (u, v) => {
	const mid = 0.32 * Math.sin(Math.PI * u);
	const half = 0.04 + 0.2 * Math.abs(Math.cos(Math.PI * u));
	return Math.abs(v - mid) < half && Math.abs(u) <= 1;
};
const glitter = any(glint(0, 0, 0.95, 0.45), disc(0.62, 0.62, 0.08), disc(-0.6, 0.55, 0.05));

/** small hearts on an offset grid, tiling every 32 px of a 256 tile */
const heartGrain = () => {
	const h = fill(H(0, 0.02, 0.55, 0, 48));
	return drawField((x, y) => {
		let s = 0;
		for (let j = 0; j < 2; j++)
			for (let i = 0; i < 2; i++) {
				const X = x + (i + 0.5) / 2;
				const Y = y + (j + 0.5) / 2;
				const row = Math.floor(Y / 32);
				const ox = row % 2 ? 16 : 0;
				const cx = ((((X + ox) % 32) + 32) % 32) / 16 - 1;
				const cy = (Y % 32) / 16 - 1;
				s += h(cx, cy) ? 1 : 0;
			}
		return s / 4;
	}, 256);
};

const heartRing = any(
	minus(ellipse(0, 0.3, 0.62, 0.56), ellipse(0, 0.3, 0.5, 0.44)),
	minus(fill(H(0, -0.48, 0.42)), line(H(0, -0.48, 0.26), 0.025, true)),
	glint(0.62, -0.62, 0.18),
	glint(-0.6, -0.2, 0.11)
);

const STAMPS: [string, string, Inside | (() => Uint8Array)][] = [
	['outline-heart', 'Outline heart stamp', outlineHeart],
	['double-heart', 'Double heart stamp', doubleHeart],
	['doodle-heart', 'Doodle heart stamp', doodleHeart],
	['sketchy-heart', 'Sketchy heart stamp', sketchy],
	['winged-heart', 'Winged heart stamp', wingedHeart],
	['puffy-heart', 'Puffy heart stamp', puffyHeartDraw],
	['stitched-heart', 'Stitched heart stamp', stitched],
	['broken-heart', 'Broken heart stamp', brokenHeart],
	['heart-balloon', 'Heart balloon stamp', balloon],
	['heart-padlock', 'Heart padlock stamp', lockHeart],
	['xo', 'Kiss and heart stamp', kissHeart],
	['lips', 'Lips stamp', lips],
	['love-letter', 'Love letter stamp', envelope],
	['ribbon-bow', 'Ribbon bow stamp', bow],
	['sparkly-heart', 'Sparkly heart stamp', sparklyHeart],
	['heart-badge', 'Heart badge stamp', badge],
	['heart-cluster', 'Heart cluster stamp', cluster],
	['heart-key', 'Heart key stamp', heartKey],
	['two-hearts', 'Two hearts stamp', twoHearts],
	['heart-wreath', 'Heart wreath stamp', wreath],
	['gem-heart', 'Gem heart stamp', gemHeart],
	['striped-heart', 'Striped heart stamp', stripedHeart],
	['dotted-heart', 'Dotted heart stamp', dottedHeart],
	['rose-bud', 'Rose bud stamp', roseBud],
	['lacy-heart', 'Lacy heart stamp', lacyHeart],
	['heart-ring', 'Heart ring stamp', heartRing]
];

const textures: TextureDef[] = [
	...STAMPS.map(([slug, name, s]) =>
		typeof s === 'function' && s.length === 0
			? { id: `${P}-${slug}`, name: `Hearts: ${name.replace(/ stamp$/, '')}`, kind: 'tip' as const, size: 128, draw: s as () => Uint8Array }
			: tip(slug, name.replace(/ stamp$/, ''), s as Inside, 2)
	),
	tip('solid-heart', 'Solid heart', solidHeart),
	tip('chain-heart', 'Heart chain link', chainHeart, 2),
	tip('garland', 'Heart garland piece', garland, 2),
	tip('xo-line', 'Kiss print', kissLine, 2),
	tip('heartbeat', 'Heartbeat pulse', heartbeat, 2),
	tip('twist-ribbon', 'Twisted ribbon', twistRibbon),
	tip('glitter', 'Glitter glint', glitter),
	{ id: `${P}-heart-grain`, name: 'Hearts: Heart pattern', kind: 'grain', size: 256, draw: heartGrain }
];

/** stamps whose names don't fit "Tap to put down a …" */
const DESCRIPTIONS: Record<string, string> = {
	xo: 'Tap to put down a kiss print with a little heart; press and drag to make it bigger and turn it.',
	lips: 'Tap to put down a pair of lips; press and drag to make them bigger and turn them.',
	'two-hearts': 'Tap to put down two linked hearts; press and drag to make them bigger and turn them.'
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
		name: 'Hearts & love',
		description: 'Hearts of every style, hugs and kisses, love letters, ribbons and heart chains to stamp, scatter and draw.',
		textures,
		brushes: [
			...STAMPS.map(([slug, name]) => stampBrush(slug, name)),
			brush({
				pack: P, slug: 'confetti-hearts', name: 'Confetti hearts',
				description: 'A shower of little hearts in shifting colours, turned every which way.',
				size: 9, spacing: 0.7, scatter: 2.6, spin: true, sizeRandom: 0.6,
				jitter: { hue: 1, sat: 0.2, light: 0.2 }, texture: { tip: `${P}-solid-heart` }
			}),
			brush({
				pack: P, slug: 'outline-heart-scatter', name: 'Scattered heart outlines',
				description: 'Open heart outlines scattered along the stroke, each a different size.',
				size: 14, spacing: 0.45, scatter: 1.8, spin: true, sizeRandom: 0.7,
				texture: { tip: `${P}-outline-heart` }
			}),
			brush({
				pack: P, slug: 'heart-chain', name: 'Heart chain line',
				description: 'Linked heart outlines that follow your line, like a charm bracelet.',
				size: 12, spacing: 0.5, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 1.5,
				texture: { tip: `${P}-chain-heart` }
			}),
			brush({
				pack: P, slug: 'heart-garland', name: 'Heart garland line',
				description: 'A sagging string hung with hearts: draw it across a card or a page.',
				size: 16, spacing: 0.5, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 1.5,
				texture: { tip: `${P}-garland` }
			}),
			brush({
				pack: P, slug: 'xo-line', name: 'Kisses line',
				description: 'A row of little kiss prints along your stroke.',
				size: 10, spacing: 0.52, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 1.5,
				texture: { tip: `${P}-xo-line` }
			}),
			brush({
				pack: P, slug: 'heartbeat', name: 'Heartbeat line',
				description: 'A pulse line with a beat every step, for love notes and borders.',
				size: 14, spacing: 0.5, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 2,
				texture: { tip: `${P}-heartbeat` }
			}),
			brush({
				pack: P, slug: 'twisted-ribbon', name: 'Twisted ribbon line',
				description: 'A ribbon that twists over and over as it follows your stroke.',
				size: 12, spacing: 0.5, hardness: 1, follow: true, followFull: true, angle: 0, smoothing: 1.5,
				texture: { tip: `${P}-twist-ribbon` }
			}),
			brush({
				pack: P, slug: 'love-glitter', name: 'Love glitter',
				description: 'Sharp little glints and specks of glitter, scattered loosely.',
				size: 8, spacing: 0.4, scatter: 3, sizeRandom: 0.9,
				jitter: { light: 0.3 }, texture: { tip: `${P}-glitter` }
			}),
			brush({
				pack: P, slug: 'heart-pattern-fill', name: 'Heart pattern fill',
				description: 'Fill an area with a pattern of tiny hearts in neat rows.',
				size: 36, spacing: 2, hardness: 1,
				texture: { grain: `${P}-heart-grain`, grainScale: 0.5, grainStrength: 1 }
			})
		]
	}
];
