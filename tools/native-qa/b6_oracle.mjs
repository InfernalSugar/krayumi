#!/usr/bin/env node
// Phase 7 batch 6 QA: the current app's own code (packages/paint/src: guides.ts with
// composition-elements.ts, view-prefs.ts, pen-path.ts, warp.ts, homography.ts, tone.ts,
// filters.ts, run as they are: node strips their types) as the oracle for the
// native guides, rulers, pen path, warp patch, distort maps, curves / levels / gradient
// maps and the filters' settings.
//
//   node tools/native-qa/b6_oracle.mjs [cases-per-kind] > target/b6qa/oracle.json
//
// Each case is its inputs and the current app's answer, from a fixed seed (the same file
// every run); `apps/native/tests/b6_oracle_qa.rs` (PP_B6_ORACLE=<that file>) gives the
// native functions the same inputs and compares.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const N = +(process.argv[2] || 800);

const dir = fs.mkdtempSync(path.join(process.env.PP_QA_TMP || os.tmpdir(), 'b6-oracle-'));
const src = path.join(root, 'packages/paint/src');
for (const f of fs.readdirSync(src).filter((f) => f.endsWith('.ts') && !f.endsWith('.test.ts'))) {
	const t = fs.readFileSync(path.join(src, f), 'utf8');
	fs.writeFileSync(path.join(dir, f), t.replace(/from '\.\/([\w-]+)'/g, "from './$1.ts'"));
}
const imp = (f) => import(pathToFileURL(path.join(dir, f)).href);
const gd = await imp('guides.ts');
const vp = await imp('view-prefs.ts');
const pen = await imp('pen-path.ts');
const warp = await imp('warp.ts');
const hm = await imp('homography.ts');
const tone = await imp('tone.ts');
const flt = await imp('filters.ts');
fs.rmSync(dir, { recursive: true, force: true });

let seed = 0x5eed_b6;
function rnd() {
	seed |= 0;
	seed = (seed + 0x6d2b79f5) | 0;
	let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
	t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
	return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const int = (a, b) => a + Math.floor(rnd() * (b - a + 1));
const num = (a, b) => a + rnd() * (b - a);
const pick = (xs) => xs[Math.floor(rnd() * xs.length)];
const clone = (x) => JSON.parse(JSON.stringify(x));
const pt = (w, h, m = 0.3) => [num(-w * m, w * (1 + m)), num(-h * m, h * (1 + m))];
const round = (v, k = 1000) => Math.round(v * k) / k;

/** a canvas size and its guides, everything picked at random (whole sizes, as the UI makes) */
function guides() {
	const w = pick([400, 800, 1000, 1920, 3840, int(64, 4000)]);
	const h = pick([300, 600, 1080, 2160, int(64, 4000)]);
	const g = gd.defaultGuides(w, h);
	g.grid.on = rnd() < 0.6;
	g.grid.kind = pick(['square', 'isometric']);
	g.grid.size = pick([g.grid.size, int(2, 300), 50, 100]);
	const pts = pick([0, 1, 2, 3]);
	g.perspective.points = pts;
	g.perspective.vps = rnd() < 0.4 ? gd.vpLayout(pts, w, h) : [pt(w, h, 1), pt(w, h, 1), pt(w, h, 1)];
	g.ruler.on = rnd() < 0.5;
	if (rnd() < 0.7) [g.ruler.a, g.ruler.b] = [pt(w, h), pt(w, h)];
	g.symmetry.mode = pick(gd.SYMMETRY_MODES);
	g.symmetry.n = int(1, 30);
	if (rnd() < 0.6) g.symmetry.c = pt(w, h, 0.2);
	g.composition = {
		preset: pick(gd.COMPOSITIONS),
		flipX: rnd() < 0.5,
		flipY: rnd() < 0.5,
		offset: rnd() < 0.5 ? [0, 0] : [num(-0.5, 0.5), num(-0.5, 0.5)],
		scale: rnd() < 0.5 ? 1 : num(0.1, 3)
	};
	return { w, h, g };
}

const out = {
	snap: [], grid: [], axes: [], rays: [], pins: [], persp: [], centred: [], read: [],
	comp: [], length: [], ticks: [], penSample: [], penHit: [], penDrag: [], warp: [],
	quad: [], curves: [], levels: [], tones: [], maps: [], filters: []
};

for (let i = 0; i < N; i++) {
	const { w, h, g } = guides();
	const p = pt(w, h);
	const d = [num(-50, 50), num(-50, 50)];
	const dirs = gd.snapDirections(g, p);
	const reach = pick([24, 12, 48, 240]);
	const r = gd.rulerLine(g, p, reach);
	out.snap.push({
		w, h, g, p, d, reach,
		dirs,
		closest: gd.closestDirection(dirs, d),
		ruler: r ? [r.origin, r.u] : null,
		grid: gd.snapToGrid(g, p),
		project: dirs.length ? gd.project(p, dirs[0], [p[0] + d[0], p[1] + d[1]]) : null
	});
	if (i % 4 === 0) {
		// (small canvases: the whole list of lines)
		const gw = int(50, 900), gh = int(50, 900);
		const lines = gd.gridLines(g, gw, gh);
		out.grid.push({ w: gw, h: gh, g, lines });
	}
	out.axes.push({ w, h, g, axes: gd.symmetryAxes(g, w, h) });
	if (i % 8 === 0) {
		const v = pt(w, h, 1);
		out.rays.push({ w, h, vp: v, n: 28, rays: gd.perspectiveRays(v, w, h, 28) });
	}
	const q = pt(w, h, 2);
	const inset = pick([0, 10, 18]);
	const pin = gd.edgePin(q, w, h, inset);
	out.pins.push({ w, h, p: q, inset, pin: pin ? [pin.at, pin.angle] : null });
	const to = pick([0, 1, 2, 3]);
	out.persp.push({ w, h, g, to, got: gd.withPerspective(g, to, w, h) });
	out.centred.push({ w, h, g, got: gd.centredGuides(g, w, h) });
	// a saved project's guides, maybe broken
	const v = clone(g);
	const k = int(0, 12);
	if (k === 1) v.symmetry.mode = 'sideways';
	if (k === 2) v.ruler.a = [0, 'x'];
	if (k === 3) delete v.composition;
	if (k === 4) v.perspective.points = 5;
	if (k === 5) v.perspective.vps = v.perspective.vps.slice(0, 2);
	if (k === 6) v.grid.size = 0;
	if (k === 7) v.grid.kind = 'hex';
	if (k === 8) v.composition = { preset: 'thirds' };
	if (k === 9) v.composition = { preset: 'nope', flipX: true, flipY: false };
	if (k === 10) v.composition.offset = [3, -7];
	if (k === 11) v.composition.scale = 99;
	if (k === 12) v.grid.on = 1;
	out.read.push({ v, got: gd.readGuides(v) });
	// composition guides: their lines and arcs, placed
	const c = g.composition;
	if (c.preset !== 'off') {
		const parts = gd.compositionParts(c, w, h);
		const arcs = parts.solid.arcs.map((a) => ({ ...a, mid: arcMid(a) }));
		out.comp.push({ w, h, c, frame: gd.compositionFrame(c, w, h), lines: parts.solid.lines, arcs });
	}
	// rulers
	const unit = pick(['px', 'in', 'cm']);
	const ppi = pick([72, 96, 150, 300, int(30, 1200)]);
	const len = pick([num(0, 50), num(0, 5000), int(0, 20000)]);
	out.length.push({ px: len, unit, ppi, got: vp.showLength(len, unit, ppi) });
	const scale = pick([1, 0.25, 0.5, 2, 4, -1, num(0.02, 16), -num(0.02, 16)]);
	const origin = num(-3000, 3000);
	const rl = pick([800, 1200, int(100, 3000)]);
	const gap = pick([60, 50, 80]);
	out.ticks.push({ origin, scale, length: rl, unit, ppi, gap,
		got: vp.rulerTicks(origin, scale, rl, unit, ppi, gap).map((t) => [t.at, t.label ?? null]) });
	// pen paths
	const n = int(1, 6);
	const anchors = Array.from({ length: n }, () => {
		const a = pt(800, 600, 0);
		if (rnd() < 0.5) return pen.corner(a);
		const ho = [a[0] + num(-80, 80), a[1] + num(-80, 80)];
		return { p: a, hin: rnd() < 0.7 ? [2 * a[0] - ho[0], 2 * a[1] - ho[1]] : pt(800, 600, 0), hout: ho };
	});
	const pp = { anchors, closed: rnd() < 0.4 };
	const step = pick([2, 1, 5, num(0.5, 12)]);
	out.penSample.push({ path: pp, step, got: pen.samplePath(pp, step) });
	const hp = rnd() < 0.5 ? pick(anchors)[pick(['p', 'hin', 'hout'])].map((x) => x + num(-6, 6)) : pt(800, 600);
	const hr = pick([4, 8, 12]);
	out.penHit.push({ path: pp, p: hp, r: hr, got: pen.hitPath(pp, hp, hr) });
	const di = int(0, n - 1);
	const part = pick(['p', 'hin', 'hout']);
	const dto = pt(800, 600);
	const broken = rnd() < 0.5;
	out.penDrag.push({ path: pp, index: di, part, to: dto, broken, got: pen.dragPart(pp, di, part, dto, broken) });
	// warp patch
	const box = [num(0, 500), num(0, 500)];
	const bw = num(10, 900), bh = num(10, 900);
	const ctrl = [];
	for (let r = 0; r < 4; r++)
		for (let c2 = 0; c2 < 4; c2++)
			ctrl.push([box[0] + (bw * c2) / 3 + num(-60, 60), box[1] + (bh * r) / 3 + num(-60, 60)]);
	const u = rnd(), vv = rnd();
	out.warp.push({ ctrl, u, v: vv, at: warp.patchPoint(ctrl, u, vv), nodes: Array.from(warp.meshNodes(ctrl, warp.WARP_N)) });
	// distort maps
	const bx = [num(-200, 500), num(-200, 500)];
	const bb = [bx[0], bx[1], bx[0] + num(1, 900), bx[1] + num(1, 900)];
	const quad = rnd() < 0.15
		? [[bb[0], bb[1]], [bb[2], bb[1]], [bb[2], bb[3]], [bb[0], bb[3]]]
		: [[bb[0], bb[1]], [bb[2], bb[1]], [bb[2], bb[3]], [bb[0], bb[3]]].map(([x, y]) => [x + num(-300, 300), y + num(-300, 300)]);
	const H = hm.boxToQuad(bb, quad);
	const probe = [num(bb[0], bb[2]), num(bb[1], bb[3])];
	out.quad.push({ box: bb, quad, H, probe, at: hm.apply(H, probe), usable: hm.usableQuad(quad) });
	// curves, levels, maps
	const cpts = Array.from({ length: int(0, 7) }, () => [round(num(-0.2, 1.2)), round(num(-0.2, 1.2))]);
	if (rnd() < 0.3) cpts.push([...cpts[0] ?? [0.5, 0.5]]);
	out.curves.push({ pts: cpts, got: Array.from(tone.curveTable(cpts)) });
	const lv = { inBlack: round(num(-0.1, 0.8)), inWhite: round(num(0.2, 1.1)), gamma: round(pick([1, num(0.05, 12)])),
		outBlack: round(num(0, 0.6)), outWhite: round(num(0.4, 1)) };
	out.levels.push({ l: lv, got: Array.from(tone.levelsTable(lv)) });
	const curves = { rgb: rnd() < 0.5 ? tone.LINE : cpts, r: rnd() < 0.6 ? tone.LINE : cpts.slice(1),
		g: tone.LINE, b: rnd() < 0.8 ? tone.LINE : [[0, 1], [1, 0]] };
	const spec = { curves: rnd() < 0.7 ? curves : null, levels: rnd() < 0.5 ? lv : rnd() < 0.5 ? tone.NO_LEVELS : null };
	out.tones.push({ spec, got: Array.from(tone.toneTables(spec)) });
	const stops = rnd() < 0.3 ? pick(tone.MAP_PRESETS).stops : Array.from({ length: int(0, 5) }, () => ({
		at: round(num(-0.2, 1.2)),
		color: rnd() < 0.9 ? '#' + int(0, 0xffffff).toString(16).padStart(6, '0') : pick(['red', '#abc', '#12345g'])
	}));
	out.maps.push({ stops, got: Array.from(tone.mapTable(stops)) });
}

out.filters = flt.FILTERS.map((f) => ({
	id: f.id, label: f.label, start: f.start, mono: !!f.mono, seeded: !!f.seeded, sliders: f.sliders,
	reseed: [1, 2, 9972, 9973, 12345].map((s) => flt.reseed({ ...f.start, kind: f.id, mono: false, seed: s }).seed)
}));
out.maps_presets = tone.MAP_PRESETS;
out.compositions = gd.COMPOSITIONS;

/** the middle of an SVG arc (from, to, radii, sweep; never the large arc) */
function arcMid(a) {
	const [x1, y1] = a.from, [x2, y2] = a.to;
	let { rx, ry } = a;
	const dx = (x1 - x2) / 2, dy = (y1 - y2) / 2;
	const l = (dx * dx) / (rx * rx) + (dy * dy) / (ry * ry);
	if (l > 1) [rx, ry] = [rx * Math.sqrt(l), ry * Math.sqrt(l)];
	const num2 = rx * rx * ry * ry - rx * rx * dy * dy - ry * ry * dx * dx;
	const den = rx * rx * dy * dy + ry * ry * dx * dx;
	// (F.6.5: + when the large-arc flag (0) differs from the sweep)
	const co = Math.sqrt(Math.max(0, num2 / den)) * (a.sweep === 1 ? 1 : -1);
	const cxp = co * ((rx * dy) / ry), cyp = co * (-(ry * dx) / rx);
	const cx = cxp + (x1 + x2) / 2, cy = cyp + (y1 + y2) / 2;
	const ang = (ux, uy, vx, vy) => Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy);
	const t1 = ang(1, 0, (dx - cxp) / rx, (dy - cyp) / ry);
	let dt = ang((dx - cxp) / rx, (dy - cyp) / ry, (-dx - cxp) / rx, (-dy - cyp) / ry);
	if (a.sweep === 0 && dt > 0) dt -= 2 * Math.PI;
	if (a.sweep === 1 && dt < 0) dt += 2 * Math.PI;
	const t = t1 + dt / 2;
	return [cx + rx * Math.cos(t), cy + ry * Math.sin(t)];
}

process.stdout.write(JSON.stringify(out));
