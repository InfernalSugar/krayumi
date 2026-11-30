#!/usr/bin/env node
// Phase 7 batch 8 QA: the current app's own code, run as it is (node strips the types), as
// the oracle for the native lip-sync, films, timelapse plan and frames-in:
//
//   apps/studio/src/lib: lipsync.ts (with frametools.ts, timeline.ts), film.ts, rotoscope.ts
//   packages/paint/src: timelapse.ts (filmPlan, thinIndices, filmFps)
//
//   node tools/native-qa/b8_oracle.mjs [cases-per-kind] > target/b8qa/oracle.json
//
// Each case is its inputs and the current app's answer, from a fixed seed (the same file
// every run); `apps/native/tests/b8_oracle_qa.rs` (PP_B8_ORACLE=<that file>) gives the
// native functions the same inputs and compares.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const N = +(process.argv[2] || 400);

const dir = fs.mkdtempSync(path.join(process.env.PP_QA_TMP || os.tmpdir(), 'b8-oracle-'));
for (const src of [path.join(root, 'packages/paint/src'), path.join(root, 'apps/studio/src/lib')]) {
	for (const f of fs.readdirSync(src).filter((f) => f.endsWith('.ts') && !f.endsWith('.test.ts'))) {
		let t = fs.readFileSync(path.join(src, f), 'utf8');
		// (timelapse.ts's FilmFrame has parameter properties, which type stripping can't
		// take; it isn't used here, so they become plain parameters)
		if (f === 'timelapse.ts') t = t.replace(/readonly (\w+): number,/g, '$1,');
		fs.writeFileSync(path.join(dir, f), t.replace(/from '\.\/([\w-]+)(\.js)?'/g, "from './$1.ts'"));
	}
}
const imp = (f) => import(pathToFileURL(path.join(dir, f)).href);
const lip = await imp('lipsync.ts');
const film = await imp('film.ts');
const tl = await imp('timelapse.ts');
const roto = await imp('rotoscope.ts');
fs.rmSync(dir, { recursive: true, force: true });

let seed = 0x5eed_b8;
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
const SHAPES = ['A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'X'];
const out = {};

// ---- lip-sync: shapeFrames ----
out.shape_frames = [];
for (let k = 0; k < N; k++) {
	const cues = [];
	let t = num(0, 0.2);
	for (let i = 0; i < int(0, 14); i++) {
		// (some invalid values, some overlaps, some exact frame boundaries)
		const len = pick([num(0.005, 0.4), 1 / 24, 2 / 24, num(0.001, 0.02)]);
		const v = pick([...SHAPES, ...SHAPES, 'Q', '']);
		const start = pick([t, t - 0.01, Math.round(t * 24) / 24]);
		cues.push({ start, end: start + len, value: v });
		t = start + len;
	}
	const fps = pick([24, 24, 12, 25, 30, 8]);
	const frames = int(0, 60);
	const step = pick([1, 2, 3, 2]);
	const lead = int(0, 2);
	out.shape_frames.push({ cues, fps, frames, step, lead, want: lip.shapeFrames(cues, fps, frames, step, lead) });
}

// ---- charts: drawingFor, extendedOf, autoChart ----
const chart = () => {
	const shapes = {};
	for (const s of SHAPES) if (rnd() < 0.4) shapes[s] = pick([0, int(1, 12)]);
	return { layer: 1, shapes };
};
out.charts = [];
for (let k = 0; k < N; k++) {
	const c = chart();
	const drawings = Array.from({ length: int(0, 12) }, () => pick([0, int(1, 14)]));
	const filled = JSON.parse(JSON.stringify(c));
	lip.autoChart(filled, drawings);
	out.charts.push({
		shapes: c.shapes,
		drawingFor: Object.fromEntries(SHAPES.map((s) => [s, lip.drawingFor(c, s)])),
		extended: lip.extendedOf(c),
		drawings,
		auto: filled.shapes
	});
}

// ---- writeMouths ----
const track = () => {
	const t = [];
	for (let i = 0; i < int(0, 8); i++) t.push({ drawing: pick([0, int(1, 6), int(1, 6)]), length: int(1, 4) });
	// (as a track keeps itself: no trailing empties)
	while (t.length && t.at(-1).drawing === 0) t.pop();
	return t;
};
out.write_mouths = [];
for (let k = 0; k < N; k++) {
	const t = track();
	const c = chart();
	const from = int(0, 20);
	const shapes = Array.from({ length: int(0, 16) }, () => pick(SHAPES));
	const after = JSON.parse(JSON.stringify(t));
	lip.writeMouths(after, from, shapes, c);
	out.write_mouths.push({ track: t, from, shapes, chart: c.shapes, want: after });
}

// ---- dialogueText (what's said, prefilled from the cut's dialogue notes) ----
out.dialogue = [];
for (let k = 0; k < N / 4; k++) {
	const notes = {};
	for (let i = 0; i < int(0, 6); i++) notes[int(0, 30)] = pick(['Hey', ' there- ', 'you-  ', 'know ', 'what', '  ok.']);
	const from = int(0, 10);
	const to = from + int(0, 25);
	out.dialogue.push({ notes, from, to, want: lip.dialogueText(notes, from, to) });
}

// ---- films: liveSchedule, liveSteps, ease, strokesOfFrame, runs ----
const stroke = () => {
	const pts = [];
	let t = num(0, 5000);
	for (let i = 0; i < int(0, 12); i++) {
		pts.push({ x: num(0, 100), y: num(0, 100), pressure: 0.5, t });
		t += pick([8, 16, num(0, 600), 0, -5]);
	}
	const s = { brushId: 'b', eraser: false, layer: int(1, 4), points: pts };
	if (rnd() < 0.7) s.drawing = int(0, 5);
	return s;
};
out.live = [];
for (let k = 0; k < N; k++) {
	const strokes = Array.from({ length: int(0, 8) }, stroke);
	// (an earlier session: times start again)
	if (strokes.length > 2 && rnd() < 0.3) for (const p of strokes[strokes.length - 1].points) p.t -= 4000;
	const speed = pick([1, 2, 4, 8, 0.05]);
	const sch = film.liveSchedule(strokes, speed);
	const fps = 24;
	const frames = Math.max(1, Math.ceil(sch.duration * fps));
	const steps = film.liveSteps(sch.events.map((e) => e.t), frames, fps);
	const pairs = [];
	for (let l = 1; l <= 4; l++) if (rnd() < 0.7) pairs.push([l, int(0, 5)]);
	const counts = { 1: int(0, 3), 2: int(0, 3), 3: int(0, 3), 4: int(0, 3) };
	const of = film.strokesOfFrame(strokes, pairs, (l) => counts[l] ?? 0).map((s) => strokes.indexOf(s));
	out.live.push({ strokes, speed, events: sch.events, duration: sch.duration, frames, steps, pairs, counts, of });
}
out.ease = Array.from({ length: 50 }, (_, i) => {
	const x = -0.2 + i * 0.03;
	return { x, want: film.ease(x) };
});
out.runs = Array.from({ length: N / 4 }, () => {
	const v = Array.from({ length: int(0, 20) }, () => int(0, 3));
	return { v, want: film.runs(v) };
});

// ---- the timelapse film's plan, thinning ----
out.film_plan = [];
for (let k = 0; k < N; k++) {
	const frames = pick([0, 1, 2, int(1, 50), int(1, 3000), 500]);
	const fps = 24;
	const seconds = pick([5, 10, 15, 30, 60, num(1, 90)]);
	const hold = pick([1.5, 1.5, 0, 1]);
	out.film_plan.push({ frames, fps, seconds, hold, want: tl.filmPlan(frames, fps, seconds, hold) });
}
out.thin = Array.from({ length: 40 }, (_, i) => ({ n: i * 3 + (i % 2), want: tl.thinIndices(i * 3 + (i % 2)) }));

// ---- frames in: naturalOrder, fitInside, placeFrames, sequenceName ----
const NAMES = ['walk', 'Walk', 'walk_', 'walk-', 'walk ', 'run', 'a', 'frame.', 'Ä', 'x10y'];
out.natural = [];
for (let k = 0; k < N / 2; k++) {
	const names = Array.from({ length: int(1, 10) }, () => {
		const n = pick(NAMES) + pick(['', String(int(0, 120)), String(int(0, 9)).padStart(int(1, 4), '0'), `${int(1, 9)}b`]);
		return n + pick(['.png', '.PNG', '.jpg', '']);
	});
	out.natural.push({ names, want: roto.naturalOrder(names.map((name) => ({ name }))).map((f) => f.name) });
}
out.fit = [];
for (let k = 0; k < N / 2; k++) {
	const [w, h, W, H] = [int(1, 5000), int(1, 5000), int(1, 4000), int(1, 4000)];
	out.fit.push({ w, h, W, H, want: roto.fitInside(w, h, W, H) });
}
out.place = [];
for (let k = 0; k < N / 2; k++) {
	const t = track();
	const from = int(0, 20);
	const drawings = Array.from({ length: int(0, 10) }, () => int(1, 40));
	const hold = int(1, 3);
	const after = JSON.parse(JSON.stringify(t));
	roto.placeFrames(after, from, drawings, hold);
	out.place.push({ track: t, from, drawings, hold, want: after });
}
out.sequence_name = [
	'walk_0001.png', '/a/b/run-12.jpg', '0001.png', 'walk.png', 'walk_.png', '.png', 'walk 2_0001.png',
	'a1-2.png', 'take 3.mov', 'C:\\x\\shot.010.png', 'shot\t12.png', 'noext', 'my clip.final.mp4',
	'x-_-.png', 'frame 0001 .png', '12', 'walk2.0001.png', 'Ünïcode_12.webp', '__.png', 'abc.'
].map((f) => ({ file: f, want: roto.sequenceName(f) }));

process.stdout.write(JSON.stringify(out));
