#!/usr/bin/env node
// Phase 7 batch 5 QA: the current app's own code (apps/studio/src/lib: frametools.ts,
// timeline.ts, stages.ts, onion.ts, flip.ts, exporting.ts, run as they are: node strips their
// types) as the oracle for the native app's frame tools, cel drags, exposure-sheet keys,
// production stages, stage views, light tables, the onion skin and export by stage.
//
//   node tools/native-qa/b5_oracle.mjs [cases-per-kind] > target/b5qa/oracle.json
//
// Each case is its inputs and the current app's answer, made from a fixed seed (the same
// file every run); `apps/native/tests/b5_oracle_qa.rs` (PP_B5_ORACLE=<that file>) gives the
// native functions the same inputs and compares.

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const N = +(process.argv[2] || 3000);

const dir = fs.mkdtempSync(path.join(process.env.PP_QA_TMP || os.tmpdir(), 'b5-oracle-'));
for (const f of ['timeline.ts', 'frametools.ts', 'stages.ts', 'onion.ts', 'flip.ts', 'exporting.ts', 'palettes.ts']) {
	const src = fs.readFileSync(path.join(root, 'apps/studio/src/lib', f), 'utf8');
	fs.writeFileSync(path.join(dir, f), src.replace(/from '\.\/(\w+)'/g, "from './$1.ts'"));
}
const imp = (f) => import(pathToFileURL(path.join(dir, f)).href);
const tl = await imp('timeline.ts');
const ft = await imp('frametools.ts');
const st = await imp('stages.ts');
const on = await imp('onion.ts');
const fl = await imp('flip.ts');
const ex = await imp('exporting.ts');
fs.rmSync(dir, { recursive: true, force: true });

// a fixed sequence (mulberry32)
let seed = 0x5eed_b5;
function rnd() {
	seed |= 0;
	seed = (seed + 0x6d2b79f5) | 0;
	let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
	t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
	return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
const int = (a, b) => a + Math.floor(rnd() * (b - a + 1));
const pick = (xs) => xs[Math.floor(rnd() * xs.length)];
const clone = (x) => JSON.parse(JSON.stringify(x));

/** a track: 0–8 exposures, drawings 0–5 (0: empty), held 1–4, never ending empty */
function track(max = 8, drawings = 5) {
	const t = [];
	for (let i = int(0, max); i > 0; i--) t.push({ drawing: int(0, drawings), length: int(1, 4) });
	while (t.length && t.at(-1).drawing === 0) t.pop();
	return t;
}
const enc = (t) => t.map((e) => [e.drawing, e.length]);
const len = (t) => tl.trackLength(t);

const out = { frametools: [], drags: [], keys: [], numbers: [], guess: [], trace: [], traceStages: [],
	views: [], tables: [], passes: [], files: [], onion: [], cleanOnion: [], flips: [], markers: [] };

// ---- frame tools: the same track, the same range, the same answer ----
for (let k = 0; k < N; k++) {
	const t = track();
	const L = len(t);
	const a = int(0, L + 2), b = int(0, L + 2);
	const r = { from: a, to: b };
	const kind = pick(['copy', 'paste', 'duplicate', 'reverse', 'cycle', 'pingpong', 'exposure']);
	const c = { op: kind, track: enc(t), from: a, to: b };
	const u = clone(t);
	if (kind === 'copy') c.clip = ft.copyFrames(u, r);
	else if (kind === 'paste') {
		c.at = int(0, L + 3);
		c.clip = Array.from({ length: int(0, 6) }, () => int(0, 7));
		ft.pasteFrames(u, c.at, c.clip);
	} else if (kind === 'duplicate') {
		// a copy of drawing d is d + 100
		c.at = ft.duplicateFrames(u, r, (d) => d + 100);
	} else if (kind === 'reverse') ft.reverseFrames(u, r);
	else if (kind === 'cycle' || kind === 'pingpong') {
		c.times = int(0, 3);
		ft.cycleFrames(u, r, c.times, kind === 'cycle' ? 'loop' : 'pingpong');
	} else if (kind === 'exposure') {
		const er = ft.exposureRange(u, a);
		c.range = er ? [er.from, er.to] : null;
	}
	c.out = enc(u);
	out.frametools.push(c);
}

// ---- a cel dragged by its body (the timeline panel's dragEnd), or its edge (setLength) ----
for (let k = 0; k < N; k++) {
	const t = track(8);
	if (!t.length) continue;
	const i = int(0, t.length - 1);
	const by = int(-12, 12);
	const u = clone(t);
	const c = { track: enc(t), index: i, by };
	if (by) {
		const target = tl.startOf(u, i) + by;
		const at = tl.exposureAt(u, Math.max(0, target));
		let to = at ? at.index : u.length - 1;
		if (to > i && at && target < at.start + u[at.index].length / 2) to--;
		if (to < i && at && target >= at.start + u[at.index].length / 2) to++;
		to = Math.max(0, Math.min(u.length - 1, to));
		tl.moveExposure(u, i, to);
		c.to = to;
		c.frame = tl.startOf(u, Math.min(to, u.length - 1));
	}
	c.out = enc(u);
	const h = clone(t);
	c.hold = int(-5, 1200);
	tl.setLength(h, i, c.hold);
	c.held = enc(h);
	out.drags.push(c);
}

// ---- the exposure sheet: a number typed on a frame (setKey), the numbers it reads ----
for (let k = 0; k < N; k++) {
	const t = track();
	const u = clone(t);
	const c = { track: enc(t), frame: int(0, len(t) + 4), drawing: int(0, 7) };
	tl.setKey(u, c.frame, c.drawing);
	c.out = enc(u);
	out.keys.push(c);
	out.numbers.push({ track: enc(t), numbers: [...tl.drawingNumbers(t)] });
}

// ---- guessing stages from names ----
const WORDS = ['rough', 'Rough', 'ROUGHS', 'sketch', 'Sketches', 'tie', 'Tie', 'down', 'downs', 'tie-down', 'Tiedown',
	'tie_down', 'Tie Down', 'tiedowns', 'line', 'Lines', 'lineart', 'Line art', 'ink', 'inks', 'inking', 'clean', 'Cleanup',
	'clean-up', 'Clean up', 'colour', 'Colors', 'color', 'flat', 'Flats', 'shadow', 'Shadows', 'shade', 'shading',
	'highlight', 'rim', 'tone', 'Tones', 'tone line', 'Tone lines', 'toneline', 'bg', 'BG', 'background', 'comp',
	'compositing', 'board', 'Boards', 'story board', 'Storyboard', 'story', 'guide', 'guides', 'picture', 'Bob', 'Layer',
	'2', '10', 'walk', 'é', 'Straße', 'café', 'x1', 'Rough2', 'lines3', 'über', 'ñ', 'BG_sky', 'sky', ''];
const SEPS = [' ', '', '_', '-', ' (', ') ', '.', '  ', '/', '#'];
function name() {
	let s = pick(WORDS);
	for (let i = int(0, 3); i > 0; i--) s += pick(SEPS) + pick(WORDS);
	if (rnd() < 0.2) s = `${s} (${pick(WORDS)})`;
	if (rnd() < 0.1) s = ` ${s} `;
	return s;
}
for (let k = 0; k < N; k++) {
	const c = { name: name(), lines: rnd() < 0.2, adjust: rnd() < 0.1, static: rnd() < 0.1 };
	c.out = st.guessStage({ name: c.name, lines: c.lines, adjust: c.adjust ? '{}' : undefined }, c.static);
	out.guess.push(c);
}
for (let k = 0; k < N; k++) {
	const stage = pick(tl.STAGES);
	const n = rnd() < 0.5 ? `${pick(WORDS)}${pick(['', ' ', '  '])}(${name()})` : name();
	out.trace.push({ name: n, stage, out: st.traceName(n, stage) });
}
for (const s of [null, ...tl.STAGES]) out.traceStages.push({ stage: s, out: st.traceStages(s) });

// ---- stage views: which layers show; the light table's layers; export passes ----
function views() {
	const v = st.VIEW_PRESETS.map((p) => ({ id: p.id }));
	for (let i = 0; i < 4; i++) v.push({ id: 'custom', stages: tl.STAGES.filter(() => rnd() < 0.35) });
	return v;
}
for (let k = 0; k < N / 3; k++) {
	const n = int(1, 9);
	// bottom → top, as the current app keeps them
	const layers = Array.from({ length: n }, (_, i) => ({ id: i + 1, clip: rnd() < 0.3, visible: rnd() < 0.8, adjust: rnd() < 0.1 }));
	const stages = {};
	for (const l of layers) if (rnd() < 0.7) stages[l.id] = pick(tl.STAGES);
	for (const view of views()) {
		const r = st.layersInView(layers, stages, view);
		out.views.push({ layers, stages, view, hidden: r.hidden, shown: r.shown, single: st.singleStage(view),
			stagesShown: st.viewStages(view), label: st.viewLabel(view) });
		const table = { stage: pick([null, ...tl.STAGES]) };
		out.tables.push({ layers, stages, view, table: table.stage, out: st.lightTableLayers(layers, stages, table, r.shown) });
	}
	for (const show of ['final', 'view', 'all', 'each']) {
		const view = pick(views());
		const p = st.exportPasses(show, stages, view);
		out.passes.push({ layers, stages, show, view,
			passes: p.map((x) => ({ label: x.label, hidden: st.layersInView(layers, stages, x.view).hidden })) });
	}
}
for (const p of ['Walk cycle.mp4', 'Walk.cycle.png', 'out/Walk', 'a b/c.d/e.gif', 'Walk', 'x.tar.gz', 'Walk cycle.MP4'])
	for (const l of Object.values(tl.STAGE_LABELS)) out.files.push({ path: p, label: l, out: ex.stageFile(p, l) });

// ---- the onion skin (and pinned frames) ----
const KINDS = [undefined, 'key', 'breakdown', 'inbetween'];
for (let k = 0; k < N; k++) {
	const n = int(1, 4);
	const ids = Array.from({ length: n }, (_, i) => i + 1);
	const cut = { tracks: {} };
	const kinds = {};
	for (const id of ids) {
		// each layer its own drawings (a drawing is on one layer)
		const t = track(9, 6).map((e) => ({ drawing: e.drawing ? id * 10 + e.drawing : 0, length: e.length }));
		cut.tracks[id] = t;
		for (const e of t) if (e.drawing && kinds[e.drawing] === undefined) kinds[e.drawing] = pick(KINDS) ?? null;
	}
	for (const d of Object.keys(kinds)) if (kinds[d] === null) delete kinds[d];
	const s = { on: rnd() < 0.8, before: int(0, 5), after: int(0, 5), opacity: pick([0.6, 0.3, 1, 0.05]),
		beforeColour: '#e0453a', afterColour: '#22a05a', layers: pick(['active', 'all']), keysOnly: rnd() < 0.3 };
	const active = pick(ids);
	const maxLen = Math.max(1, ...ids.map((i) => len(cut.tracks[i])));
	const frame = int(0, maxLen + 1);
	const pinned = rnd() < 0.3 ? Array.from({ length: int(1, 3) }, () => int(0, maxLen)) : [];
	const e = on.onionEntries(cut, ids, active, frame, s, pinned, kinds);
	out.onion.push({ tracks: Object.fromEntries(ids.map((i) => [i, enc(cut.tracks[i])])), kinds, settings: s, active, frame,
		pinned, out: e.map((x) => [x.drawing, x.colour, Math.round(x.opacity * 255)]) });
}
for (const raw of [{}, null, { before: 9, after: -2, opacity: 7 }, { opacity: 0 }, { opacity: 'x', layers: 'all' },
	{ beforeColour: '#ABCDEF', afterColour: 'red' }, { beforeColour: '#abcdeg' }, { before: 2.6, after: 3.4 },
	{ keysOnly: true, on: true, layers: 'every' }, { opacity: Number.NaN }])
	out.cleanOnion.push({ raw, out: on.cleanOnion(raw) });

// ---- flipping: the frames a flip goes through ----
for (let k = 0; k < N / 3; k++) {
	const n = int(1, 3);
	const ids = Array.from({ length: n }, (_, i) => i + 1);
	const cut = { tracks: {} };
	const kinds = {};
	for (const id of ids) {
		const t = track(9, 6).map((e) => ({ drawing: e.drawing ? id * 10 + e.drawing : 0, length: e.length }));
		cut.tracks[id] = t;
		for (const e of t) if (e.drawing && kinds[e.drawing] === undefined && rnd() < 0.5) kinds[e.drawing] = pick(['key', 'breakdown', 'inbetween']);
	}
	const active = pick(ids);
	const frame = int(0, 20);
	const roll = fl.rollFrames(fl.drawingStarts(cut, [active]), frame);
	const keys = fl.keyFrames(cut, ids, kinds);
	out.flips.push({ tracks: Object.fromEntries(ids.map((i) => [i, enc(cut.tracks[i])])), kinds, active, frame, roll, keys,
		steps: Array.from({ length: 12 }, (_, i) => fl.flipIndex(i, roll.length)) });
}

// ---- markers: placed by scene frame (cuts one after another) ----
{
	const scene = { cuts: [{ tracks: { 1: [{ drawing: 1, length: 12 }] } }, { tracks: { 1: [{ drawing: 2, length: 7 }] } },
		{ tracks: { 1: [{ drawing: 3, length: 30 }] } }] };
	const steps = [[0, 3], [1, 0], [1, 6], [2, 0], [0, 3], [2, 29], [1, 6], [1, 2]];
	for (const [cut, f] of steps) {
		const at = tl.cutStart(scene, cut) + f;
		const added = tl.toggleMarker(scene, at);
		out.markers.push({ cut, frame: f, at, added, markers: (scene.markers ?? []).map((m) => m.frame) });
	}
}

process.stdout.write(JSON.stringify(out));
