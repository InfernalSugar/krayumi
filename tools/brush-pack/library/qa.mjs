#!/usr/bin/env node
// Brush QA: every library brush (or the ones asked for) is drawn with the paint engine
// as the website runs it (WASM) on a 4K canvas, and checked against the brush budgets
// (docs: tools/brush-pack/library/README.md, from tools/baseline/BUDGETS.md):
//
//   frame   painting one display frame of a fast stroke (165 Hz frames, the pen at
//           240 Hz, 1500 px/s): p99 ≤ 4 ms, at the brush's size and at 3× it
//   lift    letting go (the end of the stroke, watercolour settling included) ≤ 100 ms
//   ready   switching to the brush (reading it, giving the engine its pictures) ≤ 6 ms
//   ink     it paints something on bare paper (blenders and erasers: on paint)
//   twins   no two brushes look the same (their previews, compared)
//
//   node tools/brush-pack/library/qa.mjs [--only pack,pack] [--free] [--json FILE] [--strict]
//       [--repeat N]   (each brush timed N times, the best kept: 3)
//       [--no-timing]  (CI: ink, twins, names and pictures only; budgets are checked on the
//                       reference machine, tools/baseline/BUDGETS.md)
//
// --free also times the free brushes (for information: the budgets bind the library).
// --strict: exit 1 when a library brush misses a budget, or has a twin.
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { availableParallelism, loadavg } from 'node:os';
import { join } from 'node:path';
import { BRUSHES, bandsAlone, engine, library, makeMyb, pictures, preview, settingsOf, sizeFactor, style } from './engine.mjs';

export const BUDGET = { frameP99: 4, lift: 100, ready: 6 };
/** previews closer than this (their difference as a share of their ink, 0–1) are twins */
const TWIN = 0.1;
const W = 3840;
const H = 2160;
const PEN_HZ = 240;
const FRAME_HZ = 165;
const SPEED = 1500;

const args = process.argv.slice(2);
const opt = (k) => {
	const i = args.indexOf(k);
	return i >= 0 ? args[i + 1] : undefined;
};
const only = opt('--only')?.split(',');
const jsonOut = opt('--json');
const strict = args.includes('--strict');
const withFree = args.includes('--free');
/** CI: no timings (shared runners can't judge milliseconds), the other checks only */
const noTiming = args.includes('--no-timing');
/** (internal) one pack's timings, in a process of its own */
const child = args.includes('--child');
/** timings measured by the per-pack processes, by brush id */
const timed = new Map();
/** each brush is timed this many times and its best kept (other programs' bursts aside) */
const repeat = Number(opt('--repeat') ?? 3);

const pct = (xs, p) => {
	const s = [...xs].sort((a, b) => a - b);
	return s.length ? s[Math.min(s.length - 1, Math.floor((p / 100) * s.length))] : 0;
};

/** a fast S stroke across the middle of the canvas, as pen samples at PEN_HZ */
function path(len = 1800) {
	const n = Math.round((len / SPEED) * PEN_HZ);
	return Array.from({ length: n + 1 }, (_, i) => {
		const t = i / n;
		return [
			W / 2 - len / 2 + t * len,
			H / 2 + Math.sin(t * Math.PI * 2) * 260,
			0.35 + 0.65 * Math.sin(t * Math.PI)
		];
	});
}

/** taps, short drags and one as big as a stamp gets (500 px: it's put down on lifting),
 * as a stamp is used */
function taps() {
	const out = [];
	for (let k = 0; k < 8; k++) {
		const [x, y] = [600 + k * 330, H / 2 + (k % 2 ? 200 : -200)];
		const drag = k % 2 ? 0 : k === 4 ? 520 : 60;
		const n = Math.max(2, Math.round((drag / SPEED) * PEN_HZ) + 2);
		out.push(Array.from({ length: n }, (_, i) => [x + (drag * i) / (n - 1), y, 1]));
	}
	return out;
}

/** paint `strokes` frame by frame: per-frame ms, and the slowest lift */
function run(paint, brush, strokes) {
	const frames = [];
	let lift = 0;
	for (const pts of strokes) {
		paint.beginStroke();
		const perFrame = PEN_HZ / FRAME_HZ;
		let next = 0;
		for (let f = 0; next < pts.length; f++) {
			const upto = Math.min(pts.length, Math.round((f + 1) * perFrame));
			const t0 = performance.now();
			for (; next < upto; next++) {
				const [x, y, p] = pts[next];
				paint.strokeTo(brush, x, y, p, 0, 0, 1 / PEN_HZ);
			}
			paint.flush();
			frames.push(performance.now() - t0);
		}
		const t0 = performance.now();
		paint.endStroke(brush);
		paint.flush();
		lift = Math.max(lift, performance.now() - t0);
	}
	return { frames, lift };
}

function measure(e, b, src, pic) {
	const t = settingsOf(b);
	// (the pictures are drawn or read once beforehand: the app fetches them, not draws them)
	for (const k of ['grain', 'tip', 'dual']) if (t[k]) pic(t[k]);
	const paint = new e.PaintCanvas(W, H);
	try {
		const t0 = performance.now();
		const brush = new e.PaintBrush(src);
		style(paint, t, pic, new Map());
		const ready = performance.now() - t0;
		brush.setColor(40, 60, 110);
		brush.setOpacity(1);
		const out = { ready, size: brush.radius() };
		const strokes = t.stamp ? taps() : [path()];
		const a = run(paint, brush, strokes);
		sizeFactor(brush, Math.min(3, 300 / Math.max(1, brush.radius())));
		paint.clear();
		const big = run(paint, brush, strokes);
		brush.free();
		out.frameP50 = pct(a.frames, 50);
		out.frameP99 = Math.max(pct(a.frames, 99), pct(big.frames, 99));
		out.frameMax = Math.max(...a.frames, ...big.frames);
		out.lift = Math.max(a.lift, big.lift);
		return out;
	} finally {
		paint.free();
	}
}

/**
 * What a brush's preview shows, grey and full size (grain and texture count): the ink on
 * paper, or for a blender or eraser (drawn over bands) what it changed in them.
 */
function thumb(px, bare) {
	const out = new Float32Array(128 * 128);
	for (let i = 0; i < out.length; i++) {
		const j = i * 4;
		out[i] = px.bands
			? (Math.abs(px[j] - bare[j]) + Math.abs(px[j + 1] - bare[j + 1]) + Math.abs(px[j + 2] - bare[j + 2])) / 3
			: 255 - (px[j] + px[j + 1] + px[j + 2]) / 3;
	}
	return out;
}

async function main() {
	const e = await engine();
	const lib = await library(only);
	// Timings: each pack in a fresh process of its own (one long run slows down as it
	// goes, and the packs timed last miss budgets they meet on their own); the other
	// checks below run here, across all of them at once.
	const packIds = [...new Set(lib.brushes.map((b) => b.pack))].filter(Boolean);
	let perPack = false;
	if (!noTiming && !child && packIds.length > 1) {
		const dir = mkdtempSync(join(tmpdir(), 'brush-qa-'));
		try {
			for (const [i, id] of packIds.entries()) {
				const out = join(dir, `${id}.json`);
				const r = spawnSync(
					process.execPath,
					[import.meta.filename, '--only', id, '--child', '--repeat', String(repeat), '--json', out],
					{ stdio: ['ignore', 'ignore', 'inherit'] }
				);
				if (r.status !== 0 && r.status !== 1) throw new Error(`timing ${id} failed`);
				for (const row of JSON.parse(readFileSync(out, 'utf8')).rows) timed.set(row.id, row);
				process.stdout.write(`\r(timed ${i + 1}/${packIds.length} packs)`);
			}
			process.stdout.write('\n');
		} finally {
			rmSync(dir, { recursive: true, force: true });
		}
		perPack = true;
	}
	const pic = pictures(lib);
	const list = lib.brushes.map((b) => ({ ...b, src: JSON.stringify(makeMyb(b)) }));
	if (withFree) {
		const m = JSON.parse(readFileSync(join(BRUSHES, 'manifest.json'), 'utf8'));
		for (const b of m.brushes.filter((b) => !b.pack && !b.id.startsWith('studio-')))
			list.push({ ...b, free: true, src: readFileSync(join(BRUSHES, `${b.id}.myb`), 'utf8') });
	}
	// warm the engine up (the first strokes run slower while WASM compiles)
	if (list.length && !noTiming && (!perPack || withFree)) measure(e, list[0], list[0].src, pic);

	const rows = [];
	const bare = bandsAlone(e);
	const busy = loadavg()[0] / availableParallelism();
	if (busy > 0.25 && !noTiming)
		console.warn(
			`(the machine is busy: load ${loadavg()[0].toFixed(1)} on ${availableParallelism()} threads; timings are the best of ${repeat})`
		);
	for (const b of list) {
		const t = timed.get(b.id);
		const runs = t
			? [t]
			: noTiming || (perPack && !b.free)
				? [{ ready: 0, size: 0, frameP50: 0, frameP99: 0, frameMax: 0, lift: 0 }]
				: Array.from({ length: repeat }, () => measure(e, b, b.src, pic));
		const best = (k) => Math.min(...runs.map((r) => r[k]));
		const m = { ...runs[0], ready: best('ready'), frameP50: best('frameP50'), frameP99: best('frameP99'), frameMax: best('frameMax'), lift: best('lift') };
		const prev = preview(e, b, b.src, pic);
		const fails = [];
		if (m.frameP99 > BUDGET.frameP99) fails.push(`frame p99 ${m.frameP99.toFixed(1)} ms`);
		if (m.lift > BUDGET.lift) fails.push(`lift ${m.lift.toFixed(0)} ms`);
		if (m.ready > BUDGET.ready) fails.push(`ready ${m.ready.toFixed(1)} ms`);
		const paints = !prev.bands;
		if (!paints && !b.set?.eraser && !b.set?.smudge && !b.free) fails.push('paints nothing');
		rows.push({ id: b.id, name: b.name, pack: b.pack ?? null, free: !!b.free, ...m, paints, fails, bands: !paints, thumb: thumb(prev, bare) });
		process.stdout.write(fails.length && !b.free ? 'x' : '.');
	}
	process.stdout.write('\n');

	// twins: library brushes whose previews are (nearly) the same
	const lib2 = rows.filter((r) => !r.free);
	const twins = [];
	const closest = [];
	for (let i = 0; i < lib2.length; i++)
		for (let j = i + 1; j < lib2.length; j++) {
			// (ink on paper and changes to bands aren't alike to begin with)
			if (lib2[i].bands !== lib2[j].bands) continue;
			const [a, b] = [lib2[i].thumb, lib2[j].thumb];
			// the difference as a share of the ink in both (faint brushes are mostly
			// paper: a plain average would call them all alike)
			let d = 0;
			let ink = 0;
			for (let k = 0; k < a.length; k++) {
				d += Math.abs(a[k] - b[k]);
				ink += a[k] + b[k];
			}
			d = ink > 0 ? d / ink : 0;
			closest.push([lib2[i].id, lib2[j].id, d]);
			if (d < TWIN) twins.push([lib2[i].id, lib2[j].id, +d.toFixed(2)]);
		}
	if (args.includes('--closest'))
		for (const [a, b, d] of closest.sort((x, y) => x[2] - y[2]).slice(0, 15))
			console.log(`closest: ${a} ~ ${b}: ${d.toFixed(3)}`);
	for (const [a, b] of twins) {
		for (const r of lib2) if (r.id === a || r.id === b) r.fails.push(`looks like ${r.id === a ? b : a}`);
	}

	const failed = lib2.filter((r) => r.fails.length);
	const byPack = new Map();
	for (const r of lib2) {
		const p = byPack.get(r.pack) ?? { brushes: 0, failed: 0, worstFrame: 0, worstLift: 0 };
		p.brushes++;
		if (r.fails.length) p.failed++;
		p.worstFrame = Math.max(p.worstFrame, r.frameP99);
		p.worstLift = Math.max(p.worstLift, r.lift);
		byPack.set(r.pack, p);
	}
	console.log('\npack                      brushes failed  worst frame p99  worst lift');
	for (const [id, p] of byPack)
		console.log(
			`${id.padEnd(26)}${String(p.brushes).padStart(7)}${String(p.failed).padStart(7)}${p.worstFrame.toFixed(2).padStart(14)} ms${p.worstLift.toFixed(0).padStart(9)} ms`
		);
	for (const r of failed) console.log(`✗ ${r.id}: ${r.fails.join('; ')}`);
	const free = rows.filter((r) => r.free);
	if (free.length) {
		const slow = free.filter((r) => r.frameP99 > BUDGET.frameP99 || r.lift > BUDGET.lift);
		console.log(`\nfree brushes (information): ${slow.length} of ${free.length} over the budgets`);
		for (const r of slow) console.log(`  ${r.id}: frame p99 ${r.frameP99.toFixed(1)} ms, lift ${r.lift.toFixed(0)} ms`);
	}
	console.log(`\n${lib2.length - failed.length}/${lib2.length} library brushes pass (budgets: frame p99 ≤ ${BUDGET.frameP99} ms, lift ≤ ${BUDGET.lift} ms, ready ≤ ${BUDGET.ready} ms)`);
	if (jsonOut)
		writeFileSync(
			jsonOut,
			JSON.stringify(
				{ budget: BUDGET, canvas: [W, H], penHz: PEN_HZ, frameHz: FRAME_HZ, rows: rows.map(({ thumb: _, ...r }) => r), twins },
				null,
				1
			)
		);
	if (strict && failed.length) process.exit(1);
}

await main();
