#!/usr/bin/env node
// Phase 7 batch 3 QA: the current app's own timeline and export code (apps/studio/src/lib/
// timeline.ts and exporting.ts, run as they are: node strips their types) as the oracle for
// what a scene, a cut or everything plays and exports: every output frame's cut, frame and
// transition (dimmed, whitened, another frame dissolved over it), and each cut's camera.
//
//   node tools/native-qa/b3_oracle.mjs <project.ppstudio> [outFps] > oracle.json
//
// For each range (every cut, every scene, everything) it writes the plan's runs (source
// scene / cut / frame, held for how many output frames), `outputFrames` (per output frame:
// run, dim, white, over), its `joinFrames` length (what an export writes), the cameras
// (`cameraOf`) and the output size (`outputSize` of the first cut's camera, video: even).
// The project's manifest is read with `unzip -p` and turned into a timeline by `fromFile`,
// as the app opens it.

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, '../..');
const [project, fpsArg] = process.argv.slice(2);
if (!project) {
	console.error('usage: b3_oracle.mjs <project.ppstudio> [outFps]');
	process.exit(2);
}

// the sources copied as they are, their relative imports given the .ts the ESM loader needs
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'b3-oracle-'));
for (const f of ['timeline.ts', 'exporting.ts', 'palettes.ts']) {
	const src = fs.readFileSync(path.join(root, 'apps/studio/src/lib', f), 'utf8');
	fs.writeFileSync(path.join(dir, f), src.replace(/from '\.\/(\w+)'/g, "from './$1.ts'"));
}
const tl = await import(pathToFileURL(path.join(dir, 'timeline.ts')).href);
const ex = await import(pathToFileURL(path.join(dir, 'exporting.ts')).href);
fs.rmSync(dir, { recursive: true, force: true });

const m = JSON.parse(execFileSync('unzip', ['-p', project, 'manifest.json'], { maxBuffer: 1 << 28 }));
const ids = new Map(m.layers.map((l) => [l.id, l.id]));
const timeline = tl.fromFile(m.timeline.scenes, ids, m.timeline.staticLayers ?? []);
const canvas = { width: m.canvas.width, height: m.canvas.height };
const fps = m.timeline.fps;
const outFps = +(fpsArg || fps);
const layers = m.layers.filter((l) => !l.adjust).map((l) => l.id);

function range(kind, at) {
	const cuts = ex.cutsIn(timeline, kind, at, null);
	const runs = ex.plan(timeline, cuts, layers, fps, outFps);
	const frames = ex.outputFrames(
		runs,
		(src) => timeline.scenes[src.scene]?.cuts[src.cut]?.transition,
		outFps
	);
	const first = timeline.scenes[cuts[0].scene].cuts[cuts[0].cut];
	const cam0 = tl.cameraOf(first, canvas);
	return {
		kind,
		at,
		cuts,
		cameras: cuts.map((c) => tl.cameraOf(timeline.scenes[c.scene].cuts[c.cut], canvas)),
		place: cuts.map((c) => {
			const cam = tl.cameraOf(timeline.scenes[c.scene].cuts[c.cut], canvas);
			return ex.placeCamera(cam, ex.outputSize(cam0, 1, true));
		}),
		size: ex.outputSize(cam0, 1, false),
		videoSize: ex.outputSize(cam0, 1, true),
		runs: runs.map((r) => ({ ...r.source, repeat: r.repeat })),
		frames,
		written: ex.joinFrames(frames).length,
		total: runs.reduce((n, r) => n + r.repeat, 0)
	};
}

const out = { fps, outFps, canvas, ranges: [] };
timeline.scenes.forEach((s, si) => {
	s.cuts.forEach((_, ci) => out.ranges.push(range('cut', { scene: si, cut: ci })));
	out.ranges.push(range('scene', { scene: si, cut: 0 }));
});
out.ranges.push(range('all', { scene: 0, cut: 0 }));
out.cutStarts = timeline.scenes.map((s) => s.cuts.map((_, ci) => tl.cutStart(s, ci, timeline.statics)));
out.lengths = timeline.scenes.map((s) => s.cuts.map((c) => tl.cutLength(c, timeline.statics)));
process.stdout.write(JSON.stringify(out));
