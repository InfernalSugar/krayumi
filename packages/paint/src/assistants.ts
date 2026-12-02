/**
 * Drawing assistants (Krita's): shapes a stroke follows on a layer with drawing assist,
 * beside the grid, ruler and perspective. Each one places a track a stroke can lock to
 * once it has shown which way it goes:
 *
 * - **ellipse:** the ellipse itself, for a stroke that starts on it;
 * - **concentric:** any ellipse of the same shape and centre (wheels, cylinders, plates);
 * - **parallel:** straight lines at its angle, anywhere;
 * - **infinite:** its line, endless both ways, for a stroke that starts on it;
 * - **vanishing:** straight lines through its point.
 *
 * `strength` (0–1) is how hard the stroke is pulled to the track (1: exactly on it).
 */

export type Pt = [number, number];

export type AssistantKind = 'ellipse' | 'concentric' | 'parallel' | 'infinite' | 'vanishing';

export const ASSISTANT_KINDS: { id: AssistantKind; label: string }[] = [
	{ id: 'ellipse', label: 'Ellipse' },
	{ id: 'concentric', label: 'Concentric ellipses' },
	{ id: 'parallel', label: 'Parallel lines' },
	{ id: 'infinite', label: 'Infinite ruler' },
	{ id: 'vanishing', label: 'Vanishing point' }
];

export interface Assistant {
	kind: AssistantKind;
	/** the centre (ellipses), a point on the line (lines) or the vanishing point */
	x: number;
	y: number;
	/** the ellipse's half-widths along its angle and across it (px) */
	rx: number;
	ry: number;
	/** degrees, anticlockwise from the right (screen y down) */
	angle: number;
	/** 0–1 */
	strength: number;
}

/** How many assistants a project keeps. */
export const MAX_ASSISTANTS = 12;

/** A new assistant of `kind`, about the middle of a `w`×`h` canvas. */
export function newAssistant(kind: AssistantKind, w: number, h: number): Assistant {
	const r = Math.min(w, h) / 4;
	return { kind, x: w / 2, y: h / 2, rx: r, ry: r * 0.5, angle: 0, strength: 1 };
}

/** Assistants from anywhere (a file, someone else's app): checked, kept in range. */
export function readAssistants(v: unknown): Assistant[] {
	if (!Array.isArray(v)) return [];
	const kinds = ASSISTANT_KINDS.map((k) => k.id as string);
	const num = (x: unknown, lo: number, hi: number, d: number) =>
		typeof x === 'number' && Number.isFinite(x) ? Math.min(hi, Math.max(lo, x)) : d;
	return v
		.filter((a) => a && typeof a === 'object' && kinds.includes((a as Assistant).kind))
		.slice(0, MAX_ASSISTANTS)
		.map((a) => {
			const o = a as Record<string, unknown>;
			return {
				kind: o.kind as AssistantKind,
				x: num(o.x, -1e5, 1e5, 0),
				y: num(o.y, -1e5, 1e5, 0),
				rx: num(o.rx, 1, 1e5, 100),
				ry: num(o.ry, 1, 1e5, 50),
				angle: ((num(o.angle, -1e6, 1e6, 0) % 360) + 360) % 360,
				strength: num(o.strength, 0, 1, 1)
			};
		});
}

/** A track a stroke follows: a line, or an ellipse. */
export type Track =
	| { kind: 'line'; origin: Pt; u: Pt }
	| { kind: 'ellipse'; c: Pt; rx: number; ry: number; angle: number };

/** A way a stroke starting somewhere may go: the direction it starts in, and the track. */
export interface Choice {
	dir: Pt;
	track: Track;
	strength: number;
}

const unitOf = (deg: number): Pt => {
	const a = (deg * Math.PI) / 180;
	return [Math.cos(a), -Math.sin(a)];
};

/** (`p` in the ellipse's own frame: along its angle, across it) */
function local(t: { c: Pt; angle: number }, p: Pt): Pt {
	const [ux, uy] = unitOf(t.angle);
	const [dx, dy] = [p[0] - t.c[0], p[1] - t.c[1]];
	return [dx * ux + dy * uy, -dx * uy + dy * ux];
}

function world(t: { c: Pt; angle: number }, q: Pt): Pt {
	const [ux, uy] = unitOf(t.angle);
	return [t.c[0] + q[0] * ux - q[1] * uy, t.c[1] + q[0] * uy + q[1] * ux];
}

/** The point of `t` nearest `p` (for an ellipse: along the ray from its centre, near enough). */
export function onTrack(t: Track, p: Pt): Pt {
	if (t.kind === 'line') {
		const s = (p[0] - t.origin[0]) * t.u[0] + (p[1] - t.origin[1]) * t.u[1];
		return [t.origin[0] + s * t.u[0], t.origin[1] + s * t.u[1]];
	}
	const [u, v] = local(t, p);
	const a = Math.atan2(v / t.ry, u / t.rx);
	return world(t, [t.rx * Math.cos(a), t.ry * Math.sin(a)]);
}

/** The ellipse's direction (unit) where `p` is on it. */
function tangent(t: Extract<Track, { kind: 'ellipse' }>, p: Pt): Pt {
	const [u, v] = local(t, p);
	const a = Math.atan2(v / t.ry, u / t.rx);
	const d: Pt = [-t.rx * Math.sin(a), t.ry * Math.cos(a)];
	const [ux, uy] = unitOf(t.angle);
	const w: Pt = [d[0] * ux - d[1] * uy, d[0] * uy + d[1] * ux];
	const l = Math.hypot(w[0], w[1]) || 1;
	return [w[0] / l, w[1] / l];
}

/**
 * The ways a stroke starting at `p` may go, as the assistants offer them; `reach` (px): how
 * near a stroke must start to an ellipse or an infinite ruler to follow it.
 */
export function choicesAt(list: Assistant[], p: Pt, reach: number): Choice[] {
	const out: Choice[] = [];
	for (const a of list) {
		const c: Pt = [a.x, a.y];
		if (a.kind === 'ellipse' || a.kind === 'concentric') {
			let t: Extract<Track, { kind: 'ellipse' }> = {
				kind: 'ellipse',
				c,
				rx: a.rx,
				ry: a.ry,
				angle: a.angle
			};
			if (a.kind === 'concentric') {
				// the one of the family through the start
				const [u, v] = local(t, p);
				const k = Math.hypot(u / a.rx, v / a.ry);
				if (k < 1e-3) continue;
				t = { ...t, rx: a.rx * k, ry: a.ry * k };
			} else {
				const on = onTrack(t, p);
				if (Math.hypot(on[0] - p[0], on[1] - p[1]) > reach) continue;
			}
			out.push({ dir: tangent(t, onTrack(t, p)), track: t, strength: a.strength });
		} else if (a.kind === 'parallel') {
			const u = unitOf(a.angle);
			out.push({ dir: u, track: { kind: 'line', origin: p, u }, strength: a.strength });
		} else if (a.kind === 'infinite') {
			const u = unitOf(a.angle);
			const t: Track = { kind: 'line', origin: c, u };
			const on = onTrack(t, p);
			if (Math.hypot(on[0] - p[0], on[1] - p[1]) <= reach)
				out.push({ dir: u, track: t, strength: a.strength });
		} else {
			const [dx, dy] = [a.x - p[0], a.y - p[1]];
			const l = Math.hypot(dx, dy);
			if (l < 1) continue;
			const u: Pt = [dx / l, dy / l];
			out.push({ dir: u, track: { kind: 'line', origin: p, u }, strength: a.strength });
		}
	}
	return out;
}

/** Of `choices`, the one whose direction is closest to the movement `d` (either way). */
export function choose(choices: Choice[], d: Pt): Choice | null {
	const l = Math.hypot(d[0], d[1]);
	if (!choices.length || l === 0) return null;
	let best: Choice | null = null;
	let bestDot = -1;
	for (const c of choices) {
		const dot = Math.abs((c.dir[0] * d[0] + c.dir[1] * d[1]) / l);
		if (dot > bestDot) [best, bestDot] = [c, dot];
	}
	return best;
}

/** Where `p` goes on a stroke following `c`: pulled to its track by its strength. */
export function follow(c: Choice, p: Pt): Pt {
	const q = onTrack(c.track, p);
	return [p[0] + (q[0] - p[0]) * c.strength, p[1] + (q[1] - p[1]) * c.strength];
}

/**
 * Lines to draw an assistant with (canvas px), for a canvas `w`×`h`: an ellipse as a
 * closed polyline; a family's few members; lines across the canvas.
 */
export function assistantLines(a: Assistant, w: number, h: number): Pt[][] {
	const span = Math.hypot(w, h);
	const ellipse = (rx: number, ry: number): Pt[] =>
		Array.from({ length: 73 }, (_, i) => {
			const t = (i / 72) * Math.PI * 2;
			return world({ c: [a.x, a.y], angle: a.angle }, [rx * Math.cos(t), ry * Math.sin(t)]);
		});
	const u = unitOf(a.angle);
	const line = (o: Pt): Pt[] => [
		[o[0] - u[0] * span, o[1] - u[1] * span],
		[o[0] + u[0] * span, o[1] + u[1] * span]
	];
	switch (a.kind) {
		case 'ellipse':
			return [ellipse(a.rx, a.ry)];
		case 'concentric':
			return [0.5, 1, 1.5].map((k) => ellipse(a.rx * k, a.ry * k));
		case 'infinite':
			return [line([a.x, a.y])];
		case 'parallel': {
			const n: Pt = [-u[1], u[0]];
			return [-2, -1, 0, 1, 2].map((k) =>
				line([a.x + n[0] * k * span * 0.1, a.y + n[1] * k * span * 0.1])
			);
		}
		case 'vanishing':
			return Array.from({ length: 12 }, (_, i) => {
				const t = (i / 12) * Math.PI * 2;
				return [
					[a.x, a.y],
					[a.x + Math.cos(t) * span, a.y + Math.sin(t) * span]
				];
			});
	}
}
