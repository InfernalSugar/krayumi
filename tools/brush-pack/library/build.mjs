#!/usr/bin/env node
// The brush library: writes every pack's brushes (.myb), the pictures they use, and their
// place in a manifest: each brush with its pack (also its picker category) and its own
// texture, watercolour and stamp settings. The free Studio sets go in
// apps/web/static/brushes (its manifest, gen/ pictures); the private packs, when
// tools/brush-pack/library/private is cloned, in apps/web/static/brushes/packs/
// (git-ignored). The other free brushes (the MyPaint pack and the rest) stay as they are.
//
//   node tools/brush-pack/library/build.mjs                 build everything into the app
//   node tools/brush-pack/library/build.mjs --check          CI: are the app's files what the packs make?
//   node tools/brush-pack/library/build.mjs --only a,b --sheet DIR
//       only look: contact sheets of packs a and b (DIR/<pack>.png), nothing written to the app
//
// After `pnpm wasm:brush`, with Node ≥ 23 (it runs the TypeScript packs as they are) and,
// for --sheet, ImageMagick (`magick`). Run it after build.mjs, krayumi.mjs and
// packs.mjs in tools/brush-pack (build.mjs there starts the pack folder afresh).
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { BRUSHES, encodeGrey, engine, HAS_PRIVATE, library, makeMyb, PACKS_OUT, pictures, png, preview } from './engine.mjs';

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

/** a library brush's manifest entry; `dir`: the folder its file is in (the private packs') */
const entry = (b, dir) => ({
	id: b.id,
	name: b.name,
	author: 'Krayumi',
	category: b.pack,
	pack: b.pack,
	preview: false,
	...(dir ? { dir } : {}),
	...(b.texture ? { texture: b.texture } : {})
});
const packEntry = (p) => ({ id: p.id, name: p.name, description: p.description, brushes: p.brushes.length });
const used = (brushes) =>
	new Set(brushes.flatMap((b) => ['grain', 'tip', 'dual'].map((k) => b.texture?.[k]).filter(Boolean)));

/** the pictures `ids` (of the library's own) as PNGs in `dir`, afresh, with its manifest.json */
function writePictures(lib, pic, ids, dir) {
	rmSync(dir, { recursive: true, force: true });
	mkdirSync(dir, { recursive: true });
	const list = [];
	for (const [id, t] of lib.textures) {
		if (!ids.has(id)) continue;
		const p = pic(id);
		writeFileSync(join(dir, `${id}.png`), encodeGrey(p.w, p.h, p.px));
		list.push({ id, name: t.name, kind: t.kind, file: `${id}.png`, w: p.w, h: p.h });
	}
	writeFileSync(join(dir, 'manifest.json'), JSON.stringify(list) + '\n');
	return list;
}

/**
 * The app's files. The free part (the Studio sets) goes in the brush folder and its
 * manifest, as always; the private packs (when you have them) go in brushes/packs/, a
 * git-ignored folder with its own manifest.json and gen/ pictures, which the apps add on.
 */
function build(lib) {
	const pic = pictures(lib);
	const free = lib.brushes.filter((b) => !b.private);
	const paid = lib.brushes.filter((b) => b.private);
	const freeUsed = used(free);
	const paidUsed = new Set([...used(paid)].filter((id) => !freeUsed.has(id)));
	// (without the private packs, the shared pictures only they use are left out quietly)
	if (HAS_PRIVATE)
		for (const id of lib.textures.keys())
			if (!freeUsed.has(id) && !paidUsed.has(id)) console.warn(`(picture ${id} is not used by any brush: left out)`);
	const list = writePictures(lib, pic, freeUsed, join(BRUSHES, 'gen'));

	// the free library brushes replace the ones written last time (and any pack brush
	// left in the brush folder from before the packs went private)
	const manifest = JSON.parse(readFileSync(join(BRUSHES, 'manifest.json'), 'utf8'));
	const ours = new Set(free.map((b) => b.id));
	for (const b of manifest.brushes.filter((b) => b.pack || b.id.startsWith('studio-')))
		if (!ours.has(b.id)) for (const ext of ['myb', 'png']) rmSync(join(BRUSHES, `${b.id}.${ext}`), { force: true });
	const others = manifest.brushes.filter((b) => !b.pack && !b.id.startsWith('studio-'));
	const freeNames = new Set(others.map((b) => b.name.toLowerCase()));
	for (const b of lib.brushes)
		if (freeNames.has(b.name.toLowerCase())) throw new Error(`${b.id}: a free brush is called "${b.name}"`);
	for (const b of free) {
		writeFileSync(join(BRUSHES, `${b.id}.myb`), JSON.stringify(makeMyb(b)) + '\n');
		rmSync(join(BRUSHES, `${b.id}.png`), { force: true });
	}
	const anim = others.filter((b) => b.category === 'animation');
	manifest.brushes = [...anim, ...free.map((b) => entry(b)), ...others.filter((b) => b.category !== 'animation')];
	const freePacks = lib.allPacks.filter((p) => !p.private);
	const packIds = new Set(lib.allPacks.map((p) => p.id));
	manifest.categories = [
		...manifest.categories.filter((c) => !c.pack && !packIds.has(c.id) && !c.id.startsWith('studio-')),
		...freePacks.map((p) => ({ id: p.id, name: p.name, pack: true }))
	];
	manifest.packs = freePacks.map(packEntry);
	writeFileSync(join(BRUSHES, 'manifest.json'), JSON.stringify(manifest, null, '\t') + '\n');
	console.log(`free: ${free.length} Studio brushes in ${freePacks.length} sets, ${list.length} pictures; ${manifest.brushes.length} brushes in the app's manifest`);

	if (!HAS_PRIVATE) {
		console.log('(no private packs in tools/brush-pack/library/private: the free brushes only)');
		return;
	}
	const paidPacks = lib.allPacks.filter((p) => p.private);
	const pics = writePictures(lib, pic, paidUsed, join(PACKS_OUT, 'gen'));
	for (const f of readdirSync(PACKS_OUT)) if (f.endsWith('.myb')) rmSync(join(PACKS_OUT, f));
	for (const b of paid) writeFileSync(join(PACKS_OUT, `${b.id}.myb`), JSON.stringify(makeMyb(b)) + '\n');
	writeFileSync(join(PACKS_OUT, 'manifest.json'), JSON.stringify(packsManifest(paid, paidPacks), null, '\t') + '\n');
	console.log(`private: ${paid.length} brushes in ${paidPacks.length} packs, ${pics.length} pictures, in ${PACKS_OUT}`);
}

/** brushes/packs/manifest.json: added on to the app's own (categories after its, brushes after its packs') */
const packsManifest = (paid, paidPacks) => ({
	categories: paidPacks.map((p) => ({ id: p.id, name: p.name, pack: true })),
	brushes: paid.map((b) => entry(b, 'packs')),
	packs: paidPacks.map(packEntry)
});

/** each brush's file and manifest entry as a build would write them */
function stale(brushes, dir, manifest) {
	const out = [];
	for (const b of brushes) {
		const f = join(dir, `${b.id}.myb`);
		if (!existsSync(f) || readFileSync(f, 'utf8') !== JSON.stringify(makeMyb(b)) + '\n') out.push(`${b.id}.myb`);
		const m = manifest?.brushes.find((x) => x.id === b.id);
		if (!m || m.pack !== b.pack || m.name !== b.name || JSON.stringify(m.texture) !== JSON.stringify(b.texture))
			out.push(`manifest: ${b.id}`);
	}
	const ours = new Set(brushes.map((b) => b.id));
	for (const m of manifest?.brushes ?? []) if (m.pack && !ours.has(m.id)) out.push(`manifest: ${m.id} (no longer in a pack)`);
	return out;
}

const lib = await library(only);
if (check) {
	const read = (f) => (existsSync(f) ? JSON.parse(readFileSync(f, 'utf8')) : null);
	const free = lib.brushes.filter((b) => !b.private);
	const bad = stale(free, BRUSHES, read(join(BRUSHES, 'manifest.json')));
	if (HAS_PRIVATE) bad.push(...stale(lib.brushes.filter((b) => b.private), PACKS_OUT, read(join(PACKS_OUT, 'manifest.json'))));
	if (bad.length) {
		console.error(`the brush library's files are out of date (run tools/brush-pack/library/build.mjs):\n  ${bad.slice(0, 20).join('\n  ')}`);
		process.exit(1);
	}
	console.log(`${lib.brushes.length} library brushes (${free.length} free): files up to date`);
} else if (sheet) await sheets(lib, sheet);
else if (only) throw new Error('--only without --sheet: build everything (no --only) to write the app');
else build(lib);
