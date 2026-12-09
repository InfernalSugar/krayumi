/**
 * Anime drills (S20-T13): faces turned, eye shapes, hair as clumps, heads tall from chibi
 * to adult, expressions and hands. Plain seeded geometry like the other targets: each is
 * `(rng, w, h) => DrillTarget`, built in model units and fitted to the canvas.
 *
 * The proportions follow the same anime ranges as the native app's proportions check
 * (crates/critique/src/proportions.rs): the eye line sits lower and the eyes grow as the
 * look gets younger, and a chibi is 2–3 heads tall.
 */
import type { DrillTarget } from '../drills';
import {
	GUIDE,
	INK,
	between,
	fitter,
	n,
	pick,
	rotate,
	smoothPath,
	svgDoc,
	type Pt,
	type Rng
} from './svg';

const stroke = (width: number, colour = INK) =>
	`fill="none" stroke="${colour}" stroke-width="${n(width)}" stroke-linecap="round" stroke-linejoin="round"`;
const dashed = `fill="none" stroke="${GUIDE}" stroke-width="2" stroke-dasharray="7 6"`;
const path = (pts: Pt[], attrs: string) => `<path d="${smoothPath(pts)}" ${attrs}/>`;
/** An open smooth curve through the points (Catmull–Rom as Béziers). */
function open(pts: Pt[], attrs: string): string {
	const at = (i: number) => pts[Math.max(0, Math.min(pts.length - 1, i))];
	let d = `M${n(pts[0].x)} ${n(pts[0].y)}`;
	for (let i = 0; i + 1 < pts.length; i++) {
		const [p0, p1, p2, p3] = [at(i - 1), at(i), at(i + 1), at(i + 2)];
		const c1 = { x: p1.x + (p2.x - p0.x) / 6, y: p1.y + (p2.y - p0.y) / 6 };
		const c2 = { x: p2.x - (p3.x - p1.x) / 6, y: p2.y - (p3.y - p1.y) / 6 };
		d += ` C${n(c1.x)} ${n(c1.y)} ${n(c2.x)} ${n(c2.y)} ${n(p2.x)} ${n(p2.y)}`;
	}
	return `<path d="${d}" ${attrs}/>`;
}
const poly = (pts: Pt[], attrs: string) =>
	`<path d="M${pts.map((p) => `${n(p.x)} ${n(p.y)}`).join(' L')}" ${attrs}/>`;
const circle = (c: Pt, r: number, attrs: string) =>
	`<circle cx="${n(c.x)}" cy="${n(c.y)}" r="${n(r)}" ${attrs}/>`;
const ell = (c: Pt, rx: number, ry: number, attrs: string) =>
	`<ellipse cx="${n(c.x)}" cy="${n(c.y)}" rx="${n(Math.max(0.5, rx))}" ry="${n(Math.max(0.5, ry))}" ${attrs}/>`;

/**
 * An anime eye at `c` (canvas px), `ew` wide, in a style: the lash line as a filled
 * shape, the iris, a shine, a light lower lid. `side` −1/1 mirrors it; `squash` (0–1]
 * narrows it for a far eye.
 */
function eye(c: Pt, ew: number, style: string, side: number, squash = 1): string {
	const w = ew * squash;
	const shapes: Record<string, { h: number; tilt: number; lid: number }> = {
		round: { h: 1.25, tilt: 0, lid: 0.55 },
		sharp: { h: 0.75, tilt: -10, lid: 0.35 },
		droopy: { h: 0.95, tilt: 9, lid: 0.45 },
		chibi: { h: 1.45, tilt: 0, lid: 0.7 }
	};
	const s = shapes[style] ?? shapes.round;
	const eh = ew * s.h;
	const P = (dx: number, dy: number) =>
		rotate({ x: c.x + dx * w * side, y: c.y + dy * eh }, s.tilt * side, c);
	// the upper lid: a thick curve over the eye, heavier at the outer corner, with a wing
	const lid = [P(-0.52, -0.2), P(-0.3, -0.48), P(0.05, -0.58), P(0.4, -0.48), P(0.56, -0.28)];
	const lash =
		open(lid, stroke(Math.max(3, eh * 0.09))) +
		open([P(0.05, -0.58), P(0.4, -0.5), P(0.6, -0.3)], stroke(Math.max(4, eh * 0.14))) +
		open([P(0.56, -0.3), P(0.72, -0.4)], stroke(Math.max(2, eh * 0.05)));
	const iris = ell(P(0.04, -0.06), w * 0.36, eh * 0.46, `fill="${INK}"`);
	const shine = circle(P(-0.1, -0.18), w * (style === 'chibi' ? 0.13 : 0.09), 'fill="#fff"');
	const lower = poly(
		[P(-0.3, 0.44 + (s.lid - 0.55) * 0.3), P(0.25, 0.46 + (s.lid - 0.55) * 0.3)],
		stroke(2)
	);
	return iris + shine + lash + lower;
}

/**
 * Anime face construction, turned: front, three-quarter or side. The canvas shows the
 * cranium; the student builds the centre line, eye line, jaw and features from it.
 */
export function animeFaceTurn(rng: Rng, w = 800, h = 600): DrillTarget {
	const view = pick(rng, ['front', 'three-quarter', 'three-quarter', 'side'] as const);
	const yaw = view === 'front' ? 0 : view === 'three-quarter' ? between(rng, 30, 42) : 85;
	const dir = rng() < 0.5 ? -1 : 1;
	const t = Math.sin((yaw * Math.PI) / 180) * dir; // −1–1: how far the face has turned
	const R = 0.4;
	const eyeY = between(rng, 0.54, 0.6);
	const { map, k } = fitter(
		[
			{ x: -0.6, y: -0.02 },
			{ x: 0.6, y: 1.04 }
		],
		w,
		h,
		0.88
	);
	const M = (p: Pt) => map(p);
	const c0 = { x: 0, y: 0.42 };
	// the centre line: a curve across the ball, as far round as the face has turned
	const cx = (y: number) => {
		const dy = (y - c0.y) / R;
		return t * R * Math.sqrt(Math.max(0, 1 - Math.min(1, dy * dy)));
	};
	const centre = [0.02, 0.2, 0.42, 0.62, 0.76].map((y) => M({ x: cx(y), y }));
	const chin = M({ x: t * R * 0.85, y: 1 });
	const near = { x: -dir * R * (view === 'side' ? 0.35 : 0.98), y: 0.52 };
	const far = { x: dir * R * 0.98, y: 0.52 };
	const jaw = [
		M(near),
		M({ x: near.x * 0.85 + t * 0.05, y: 0.76 }),
		chin,
		M({ x: far.x * (1 - Math.abs(t) * 0.6) + t * 0.12, y: 0.76 }),
		M({ x: far.x * (1 - Math.abs(t) * 0.25), y: 0.52 })
	];
	const cranium = circle(M(c0), R * k, stroke(0.009 * k));
	const ew = 0.2 * k;
	const eyes: string[] = [];
	const nearEye = M({ x: cx(eyeY) - dir * (0.11 + 0.02 * Math.abs(t)), y: eyeY });
	eyes.push(eye(nearEye, ew, 'round', -1, 1 - Math.abs(t) * 0.1));
	if (view !== 'side') {
		const farEye = M({ x: cx(eyeY) + dir * 0.11 * (1 - Math.abs(t) * 0.7), y: eyeY });
		eyes.push(eye(farEye, ew, 'round', 1, 1 - Math.abs(t) * 0.55));
	}
	const nose = poly(
		[M({ x: cx(0.74) + t * 0.05, y: 0.72 }), M({ x: cx(0.76) + t * 0.08, y: 0.76 })],
		stroke(0.007 * k)
	);
	const mouth = poly(
		[
			M({ x: cx(0.86) - 0.03 * (1 - Math.abs(t)), y: 0.86 }),
			M({ x: cx(0.86) + 0.03 + t * 0.03, y: 0.86 })
		],
		stroke(0.007 * k)
	);
	const face = open(jaw, stroke(0.009 * k)) + eyes.join('') + nose + mouth;
	const guides =
		open(centre, dashed) +
		poly([M({ x: -R * 1.05, y: eyeY }), M({ x: R * 1.05, y: eyeY })], dashed);
	return {
		prompt: svgDoc(w, h, cranium + guides + face),
		answer: svgDoc(w, h, cranium + face),
		guide: svgDoc(w, h, circle(M(c0), R * k, dashed), false)
	};
}

/** One eye in a style (round, sharp, droopy, chibi), large: copy its shape. */
export function animeEyeShapes(rng: Rng, w = 800, h = 600): DrillTarget {
	const style = pick(rng, ['round', 'sharp', 'droopy', 'chibi'] as const);
	const side = rng() < 0.5 ? -1 : 1;
	const c = { x: w / 2 + between(rng, -0.05, 0.05) * w, y: h / 2 };
	const ew = Math.min(w, h) * 0.5;
	const drawn = eye(c, ew, style, side);
	const guide = poly(
		[
			{ x: c.x - ew * 0.75, y: c.y },
			{ x: c.x + ew * 0.75, y: c.y }
		],
		dashed
	);
	const label = `<text x="${n(w * 0.05)}" y="${n(h * 0.1)}" fill="${GUIDE}" font-size="22" font-family="sans-serif">${style} eye</text>`;
	return {
		prompt: svgDoc(w, h, guide + drawn + label),
		answer: svgDoc(w, h, drawn),
		guide: svgDoc(w, h, guide, false)
	};
}

/**
 * Hair as clumps over a head guide: tapered, curved locks from a parting, each a leaf
 * shape, grouped in a few big shapes rather than strands.
 */
export function animeHairClumps(rng: Rng, w = 800, h = 600): DrillTarget {
	const { map, k } = fitter(
		[
			{ x: -0.62, y: -0.1 },
			{ x: 0.62, y: 1.05 }
		],
		w,
		h,
		0.88
	);
	const R = 0.4;
	const c0 = { x: 0, y: 0.42 };
	const part = { x: between(rng, -0.15, 0.15), y: c0.y - R * 1.18 };
	const count = Math.round(between(rng, 5, 8));
	const length = between(rng, 0.45, 0.62);
	const clumps: string[] = [];
	const H = R * 1.1; // hair sits outside the skull
	const on = (ang: number, r = H) => ({ x: c0.x + Math.cos(ang) * r, y: c0.y + Math.sin(ang) * r });
	// the angles the locks grow between, round the top from the left side to the right
	const from = Math.PI * 0.95;
	const to = Math.PI * 0.05;
	const step = (from - to) / count;
	for (let i = 0; i < count; i++) {
		const a0 = -(from - i * step);
		const a1 = -(from - (i + 1) * step);
		const am = (a0 + a1) / 2;
		const out = { x: Math.cos(am), y: Math.sin(am) };
		// side locks hang down; the front ones fall over the forehead as a fringe
		const side = Math.abs(Math.cos(am));
		const fall = length * (0.35 + 0.65 * side) + between(rng, -0.04, 0.04);
		const r0 = on(a0);
		const r1 = on(a1);
		const tip = {
			x: c0.x + out.x * H * (0.75 + 0.35 * side) + between(rng, -0.04, 0.04),
			y: Math.max(r0.y, r1.y) + fall
		};
		const swing = (tip.x - (r0.x + r1.x) / 2) * 0.3;
		const lock = [
			r0,
			{ x: (r0.x * 2 + tip.x) / 3 - swing, y: (r0.y * 2 + tip.y) / 3 },
			tip,
			{ x: (r1.x * 2 + tip.x) / 3 - swing, y: (r1.y * 2 + tip.y) / 3 },
			r1
		];
		clumps.push(open(lock.map(map), stroke(0.008 * k)));
	}
	// the cap: from the parting round to both sides
	const cap = [
		on(-from),
		on((-from - Math.PI / 2) / 2, H * 1.04),
		{ x: part.x, y: c0.y - H * 1.08 },
		on((-to - Math.PI / 2) / 2, H * 1.04),
		on(-to)
	];
	clumps.push(open(cap.map(map), stroke(0.008 * k)));
	const head = circle(map(c0), R * k, stroke(0.007 * k, GUIDE));
	const partDot = circle(map(part), 6, `fill="${GUIDE}"`);
	return {
		prompt: svgDoc(w, h, head + partDot + clumps.join('')),
		answer: svgDoc(w, h, clumps.join('')),
		guide: svgDoc(w, h, head + partDot, false)
	};
}

/** How much bigger than a grown-up's a head is drawn at `units` heads tall (as the native mannequin). */
export const headSize = (units: number) => 1 + Math.min(3, Math.max(0, 5 - units)) * 0.2;

/**
 * A figure `units` heads tall, from a 2-head chibi to an 8-head adult: the head-unit marks
 * on the canvas, the figure to draw on them. Below 5 heads the head grows, as chibis do.
 */
export function animeHeadsTall(rng: Rng, w = 800, h = 600): DrillTarget {
	const units = pick(rng, [2, 2.5, 3, 4, 5, 6.5, 7.5, 8]);
	const height = h * 0.86;
	const u = height / units;
	const top = (h - height) / 2;
	const cx = w / 2 + between(rng, -0.04, 0.04) * w;
	const at = (k: number) => top + k * u;
	const big = headSize(units);
	const headW = u * 0.38 * (1 + (big - 1) * 0.6);
	const head = ell({ x: cx, y: at(0.5) }, headW, u * 0.5, stroke(4));
	const body = height - u; // below the chin
	const B = (f: number) => at(1) + f * body;
	const shoulder = u * 0.95 * Math.sqrt(body / (7 * u));
	const hip = shoulder * 0.65;
	const torso = poly(
		[
			{ x: cx - shoulder, y: B(0.06) },
			{ x: cx + shoulder, y: B(0.06) },
			{ x: cx + hip, y: B(0.45) },
			{ x: cx - hip, y: B(0.45) },
			{ x: cx - shoulder, y: B(0.06) }
		],
		stroke(4)
	);
	const neck = poly(
		[
			{ x: cx, y: at(1) },
			{ x: cx, y: B(0.06) }
		],
		stroke(4)
	);
	const armA = between(rng, 6, 28);
	const legA = between(rng, 2, 10);
	const limb = (a: Pt, len: number, deg: number) => ({
		x: a.x + Math.sin((deg * Math.PI) / 180) * len,
		y: a.y + Math.cos((deg * Math.PI) / 180) * len
	});
	const arms = [-1, 1]
		.map((s) => {
			const sh = { x: cx + s * shoulder, y: B(0.08) };
			const el = limb(sh, body * 0.23, s * armA);
			const wr = limb(el, body * 0.2, s * armA * 0.6);
			return poly([sh, el, wr], stroke(4)) + circle(wr, Math.max(4, u * 0.1), stroke(3));
		})
		.join('');
	const legs = [-1, 1]
		.map((s) => {
			const hp = { x: cx + s * hip * 0.6, y: B(0.45) };
			const kn = limb(hp, body * 0.27, s * legA);
			const an = { x: kn.x + s * 2, y: B(0.99) };
			return (
				poly([hp, kn, an], stroke(4)) + poly([an, { x: an.x + s * u * 0.25, y: an.y }], stroke(4))
			);
		})
		.join('');
	const ticks = Array.from({ length: Math.floor(units) + 1 }, (_, i) =>
		poly(
			[
				{ x: cx + headW * 2.6, y: at(i) },
				{ x: cx + headW * 3.2, y: at(i) }
			],
			`stroke="${GUIDE}" stroke-width="3"`
		)
	)
		.concat(
			units % 1
				? [
						poly(
							[
								{ x: cx + headW * 2.6, y: at(units) },
								{ x: cx + headW * 3.2, y: at(units) }
							],
							`stroke="${GUIDE}" stroke-width="3"`
						)
					]
				: []
		)
		.join('');
	const label = `<text x="${n(cx + headW * 3.4)}" y="${n(at(0.5) + 6)}" fill="${GUIDE}" font-size="18" font-family="sans-serif">${units} heads</text>`;
	const figure = head + neck + torso + arms + legs;
	return {
		prompt: svgDoc(w, h, ticks + label + figure),
		answer: svgDoc(w, h, figure),
		guide: svgDoc(w, h, ticks + label, false)
	};
}

/** The expressions: brows (inner, outer raise), eyes (open 0–1), mouth (curve, open). */
const EXPRESSIONS = {
	happy: { brow: [0.02, 0.0], open: 0.25, curve: 0.06, gape: 0.03 },
	sad: { brow: [0.05, -0.03], open: 0.8, curve: -0.04, gape: 0 },
	angry: { brow: [-0.05, 0.03], open: 0.7, curve: -0.03, gape: 0.02 },
	surprised: { brow: [0.06, 0.06], open: 1.1, curve: 0, gape: 0.07 },
	smug: { brow: [0.0, 0.02], open: 0.45, curve: 0.03, gape: 0 }
} as const;

/** An expression on a face guide: brows, eyes and mouth. The canvas shows the head. */
export function animeExpressions(rng: Rng, w = 800, h = 600): DrillTarget {
	const name = pick(rng, Object.keys(EXPRESSIONS) as (keyof typeof EXPRESSIONS)[]);
	const base = EXPRESSIONS[name];
	// how strong, the head's tilt and where the eyes sit vary each round
	const strength = between(rng, 0.75, 1.25);
	const ex = {
		...base,
		brow: [base.brow[0] * strength, base.brow[1] * strength],
		curve: base.curve * strength,
		gape: base.gape * strength
	};
	const fit = fitter(
		[
			{ x: -0.6, y: -0.02 },
			{ x: 0.6, y: 1.04 }
		],
		w,
		h,
		0.88
	);
	const tilt = between(rng, -7, 7);
	const k = fit.k;
	const map = (p: Pt) => rotate(fit.map(p), tilt, fit.map({ x: 0, y: 0.5 }));
	const R = 0.4;
	const eyeY = between(rng, 0.55, 0.61);
	const cranium = circle(map({ x: 0, y: 0.42 }), R * k, stroke(0.007 * k, GUIDE));
	const jaw = open(
		[
			{ x: -R * 0.98, y: 0.52 },
			{ x: -0.3, y: 0.78 },
			{ x: 0, y: 1 },
			{ x: 0.3, y: 0.78 },
			{ x: R * 0.98, y: 0.52 }
		].map(map),
		stroke(0.007 * k, GUIDE)
	);
	const feats: string[] = [];
	for (const s of [-1, 1]) {
		const ec = { x: s * 0.15, y: eyeY };
		// brow: inner end raised by brow[0], outer by brow[1]
		const inner = { x: s * 0.06, y: eyeY - 0.13 - ex.brow[0] };
		const outer = { x: s * 0.25, y: eyeY - 0.12 - ex.brow[1] };
		feats.push(
			open(
				[inner, { x: s * 0.15, y: (inner.y + outer.y) / 2 - 0.015 }, outer].map(map),
				stroke(0.012 * k)
			)
		);
		const top = eyeY - 0.06 * ex.open;
		const bot = eyeY + 0.05 * Math.min(1, ex.open);
		if (ex.open < 0.35) {
			// a closed, happy eye: an arch
			feats.push(
				open(
					[
						{ x: s * 0.07, y: eyeY },
						{ x: s * 0.15, y: eyeY - 0.05 },
						{ x: s * 0.23, y: eyeY }
					].map(map),
					stroke(0.012 * k)
				)
			);
		} else {
			feats.push(
				open(
					[
						{ x: s * 0.06, y: eyeY },
						{ x: s * 0.15, y: top },
						{ x: s * 0.24, y: eyeY - 0.01 }
					].map(map),
					stroke(0.014 * k)
				)
			);
			feats.push(
				ell(
					map({ x: ec.x, y: (top + bot) / 2 + 0.005 }),
					0.045 * k,
					((bot - top) / 2) * 0.9 * k,
					`fill="${INK}"`
				)
			);
		}
	}
	const my = 0.86;
	const mouthTop = [
		{ x: -0.07, y: my },
		{ x: 0, y: my + ex.curve },
		{ x: 0.07, y: my }
	];
	feats.push(open(mouthTop.map(map), stroke(0.01 * k)));
	if (ex.gape > 0) {
		feats.push(
			open(
				[
					{ x: -0.06, y: my + 0.005 },
					{ x: 0, y: my + ex.curve + ex.gape },
					{ x: 0.06, y: my + 0.005 }
				].map(map),
				stroke(0.01 * k)
			)
		);
	}
	const label = `<text x="${n(w * 0.05)}" y="${n(h * 0.1)}" fill="${GUIDE}" font-size="22" font-family="sans-serif">${name}</text>`;
	return {
		prompt: svgDoc(w, h, cranium + jaw + label + feats.join('')),
		answer: svgDoc(w, h, feats.join('')),
		guide: svgDoc(w, h, cranium + jaw + label, false)
	};
}

/** Anime hands: a soft palm, slim tapered fingers in a pose (open, point, peace, relaxed). */
export function animeHands(rng: Rng, w = 800, h = 600): DrillTarget {
	const pose = pick(rng, ['open', 'point', 'peace', 'relaxed'] as const);
	const { map, k } = fitter(
		[
			{ x: -0.55, y: -0.15 },
			{ x: 0.55, y: 1.05 }
		],
		w,
		h,
		0.86
	);
	const turn = between(rng, -15, 15);
	const T = (p: Pt) => map(rotate(p, turn, { x: 0, y: 0.7 }));
	const palm = [
		{ x: -0.2, y: 1 },
		{ x: -0.24, y: 0.62 },
		{ x: -0.2, y: 0.45 },
		{ x: 0.2, y: 0.43 },
		{ x: 0.25, y: 0.6 },
		{ x: 0.2, y: 1 }
	];
	// finger: base x, length, spread angle; bent: folded toward the palm
	const lens = [0.36, 0.42, 0.39, 0.3];
	const bases = [-0.15, -0.05, 0.05, 0.15];
	const up: Record<string, boolean[]> = {
		open: [true, true, true, true],
		point: [true, false, false, false],
		peace: [true, true, false, false],
		relaxed: [true, true, true, true]
	};
	const fingers = bases
		.map((bx, i) => {
			const spread = (i - 1.5) * (pose === 'open' ? 9 : pose === 'peace' && i < 2 ? 12 : 3);
			const curl = pose === 'relaxed' ? 18 + i * 6 : 0;
			const base = { x: bx, y: 0.45 };
			if (!up[pose][i]) {
				// folded: a short knuckle bump over the palm
				const knuckle = [base, { x: bx, y: 0.37 }, { x: bx + 0.01, y: 0.45 }].map(T);
				return open(knuckle, stroke(0.06 * k)) + open(knuckle, stroke(0.035 * k, '#fff'));
			}
			const len = lens[i];
			const dir = (spread * Math.PI) / 180;
			const mid = { x: bx + Math.sin(dir) * len * 0.55, y: 0.45 - Math.cos(dir) * len * 0.55 };
			const tip = rotate({ x: bx + Math.sin(dir) * len, y: 0.45 - Math.cos(dir) * len }, curl, mid);
			return (
				open([base, mid, tip].map(T), stroke(0.06 * k)) +
				open([base, mid, tip].map(T), stroke(0.035 * k, '#fff'))
			);
		})
		.join('');
	const thumbTip =
		pose === 'point' || pose === 'peace' ? { x: 0.02, y: 0.55 } : { x: -0.42, y: 0.45 };
	const thumb =
		open([{ x: -0.22, y: 0.8 }, { x: -0.32, y: 0.62 }, thumbTip].map(T), stroke(0.065 * k)) +
		open([{ x: -0.22, y: 0.8 }, { x: -0.32, y: 0.62 }, thumbTip].map(T), stroke(0.04 * k, '#fff'));
	const palmShape = path(palm.map(T), stroke(0.012 * k));
	const box = poly(
		[
			{ x: -0.25, y: 1 },
			{ x: -0.25, y: 0.43 },
			{ x: 0.25, y: 0.43 },
			{ x: 0.25, y: 1 },
			{ x: -0.25, y: 1 }
		].map(T),
		dashed
	);
	const label = `<text x="${n(w * 0.05)}" y="${n(h * 0.1)}" fill="${GUIDE}" font-size="22" font-family="sans-serif">${pose}</text>`;
	const hand = fingers + thumb + palmShape;
	return {
		prompt: svgDoc(w, h, box + label + hand),
		answer: svgDoc(w, h, hand),
		guide: svgDoc(w, h, box + label, false)
	};
}
