#!/usr/bin/env node
// The brush library: writes every pack's brushes (.myb), the pictures they use
// (apps/web/static/brushes/gen/), and their place in the manifest: each brush with its
// pack (also its picker category) and its own texture, watercolour and stamp settings.
// The free brushes (the MyPaint pack and the rest, which have no pack) stay as they are.
//
//   node tools/brush-pack/library/build.mjs                 build everything into the app
//   node tools/brush-pack/library/build.mjs --check          CI: are the app's files what the packs make?
//   node tools/brush-pack/library/build.mjs --only a,b --sheet DIR
//       only look: contact sheets of packs a and b (DIR/<pack>.png), nothing written to the app
//
// After `pnpm wasm:brush`, with Node ≥ 23 (it runs the TypeScript packs as they are) and,
// for --sheet, ImageMagick (`magick`). Run it after build.mjs, pencilpilot.mjs and
// packs.mjs in tools/brush-pack (build.mjs there starts the pack folder afresh).
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { BRUSHES, encodeGrey, engine, library, makeMyb, pictures, png, preview } from './engine.mjs';

const args = process.argv.slice(2);
const opt = (k) => {
	const i = args.indexOf(k);
	return i >= 0 ? args[i + 1] : undefined;
};
const only = opt('--only')?.split(',');
const sheet = opt('--sheet');
const check = args.includes('--check');

/** contact sheets: each pack's brushes, drawn, with their names */
async function sheets(lib, dir) {
	const e = await engine();
	const pic = pictures(lib);
	mkdirSync(dir, { recursive: true });
	for (const p of lib.packs) {
		const tmp = join(dir, `.${p.id}`);
		mkdirSync(tmp, { recursive: true });
		const files = [];
		for (const b of p.brushes) {
			const src = JSON.stringify(makeMyb(b));
			const f = join(tmp, `${b.id}.png`);
			writeFileSync(f, png(preview(e, b, src, pic), 128, 128));
			files.push('-label', b.name, f);
		}
		const out = join(dir, `${p.id}.png`);
		execFileSync('magick', ['montage', ...files, '-tile', '8x', '-geometry', '128x128+4+4', '-pointsize', '11', '-title', `${p.name} (${p.brushes.length})`, out]);
		rmSync(tmp, { recursive: true });
		console.log(out);
	}
	// the pack's own pictures too
	for (const p of lib.packs) {
		if (!p.textures?.length) continue;
		const tmp = join(dir, `.${p.id}-pics`);
		mkdirSync(tmp, { recursive: true });
		const files = [];
		for (const t of p.textures) {
			const f = join(tmp, `${t.id}.png`);
			// (ink on paper: 255 = paint shows dark)
			writeFileSync(f, encodeGrey(t.size, t.size, pic(t.id).px.map((v) => 255 - v)));
			files.push('-label', `${t.id} (${t.kind})`, f);
		}
		const out = join(dir, `${p.id}-pictures.png`);
		execFileSync('magick', ['montage', ...files, '-tile', '8x', '-geometry', '128x128+4+4', '-pointsize', '10', out]);
		rmSync(tmp, { recursive: true });
		console.log(out);
	}
}

function build(lib) {
	const pic = pictures(lib);
	const manifest = JSON.parse(readFileSync(join(BRUSHES, 'manifest.json'), 'utf8'));
	// pictures: the ones the brushes use
	const used = new Set(
		lib.brushes.flatMap((b) => ['grain', 'tip', 'dual'].map((k) => b.texture?.[k]).filter(Boolean))
	);
	const gen = join(BRUSHES, 'gen');
	rmSync(gen, { recursive: true, force: true });
	mkdirSync(gen, { recursive: true });
	const list = [];
	for (const [id, t] of lib.textures) {
		if (!used.has(id)) {
			console.warn(`(picture ${id} is not used by any brush: left out)`);
			continue;
		}
		const p = pic(id);
		writeFileSync(join(gen, `${id}.png`), encodeGrey(p.w, p.h, p.px));
		list.push({ id, name: t.name, kind: t.kind, file: `${id}.png`, w: p.w, h: p.h });
	}
	writeFileSync(join(gen, 'manifest.json'), JSON.stringify(list) + '\n');

	// brushes: the library's replace the ones it wrote last time
	const old = manifest.brushes.filter((b) => b.pack || b.id.startsWith('studio-'));
	const ours = new Set(lib.brushes.map((b) => b.id));
	for (const b of old)
		if (!ours.has(b.id)) for (const ext of ['myb', 'png']) rmSync(join(BRUSHES, `${b.id}.${ext}`), { force: true });
	const free = manifest.brushes.filter((b) => !b.pack && !b.id.startsWith('studio-'));
	const freeNames = new Set(free.map((b) => b.name.toLowerCase()));
	for (const b of lib.brushes) {
		if (freeNames.has(b.name.toLowerCase())) throw new Error(`${b.id}: a free brush is called "${b.name}"`);
		writeFileSync(join(BRUSHES, `${b.id}.myb`), JSON.stringify(makeMyb(b)) + '\n');
		rmSync(join(BRUSHES, `${b.id}.png`), { force: true });
	}
	const anim = free.filter((b) => b.category === 'animation');
	manifest.brushes = [
		...anim,
		...lib.brushes.map((b) => ({
			id: b.id,
			name: b.name,
			author: 'PencilPilot',
			category: b.pack,
			pack: b.pack,
			preview: false,
			...(b.texture ? { texture: b.texture } : {})
		})),
		...free.filter((b) => b.category !== 'animation')
	];
	const packIds = new Set(lib.allPacks.map((p) => p.id));
	manifest.categories = [
		...manifest.categories.filter((c) => !c.pack && !packIds.has(c.id) && !c.id.startsWith('studio-')),
		...lib.allPacks.map((p) => ({ id: p.id, name: p.name, pack: true }))
	];
	manifest.packs = lib.allPacks.map((p) => ({
		id: p.id,
		name: p.name,
		description: p.description,
		brushes: p.brushes.length
	}));
	writeFileSync(join(BRUSHES, 'manifest.json'), JSON.stringify(manifest, null, '\t') + '\n');
	console.log(
		`${lib.brushes.length} library brushes in ${lib.allPacks.length} packs, ${list.length} pictures; ${manifest.brushes.length} brushes in all (${free.length} free)`
	);
}

const lib = await library(only);
if (check) {
	// each brush's file and manifest entry as a build would write them
	const manifest = JSON.parse(readFileSync(join(BRUSHES, 'manifest.json'), 'utf8'));
	const stale = [];
	for (const b of lib.brushes) {
		const f = join(BRUSHES, `${b.id}.myb`);
		const want = JSON.stringify(makeMyb(b)) + '\n';
		if (!existsSync(f) || readFileSync(f, 'utf8') !== want) stale.push(`${b.id}.myb`);
		const m = manifest.brushes.find((x) => x.id === b.id);
		if (!m || m.pack !== b.pack || m.name !== b.name || JSON.stringify(m.texture) !== JSON.stringify(b.texture))
			stale.push(`manifest: ${b.id}`);
	}
	const ours = new Set(lib.brushes.map((b) => b.id));
	for (const m of manifest.brushes) if (m.pack && !ours.has(m.id)) stale.push(`manifest: ${m.id} (no longer in a pack)`);
	if (stale.length) {
		console.error(`the brush library's files are out of date (run tools/brush-pack/library/build.mjs):\n  ${stale.slice(0, 20).join('\n  ')}`);
		process.exit(1);
	}
	console.log(`${lib.brushes.length} library brushes: files up to date`);
} else if (sheet) await sheets(lib, sheet);
else if (only) throw new Error('--only without --sheet: build everything (no --only) to write the app');
else build(lib);
if (!existsSync(BRUSHES)) throw new Error('no brush folder');
