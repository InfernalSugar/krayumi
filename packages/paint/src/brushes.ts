import init, { PaintBrush, PaintCanvas } from 'krayumi-brush-wasm';
import { addBrushDefaults } from './brush-textures';
import { applyTweaks, customBrush, isCustom } from './custom-brushes';

export interface BrushInfo {
	id: string;
	name: string;
	author: string;
	category: string;
	preview: boolean;
	/** the library pack it's in (none: a free brush) */
	pack?: string;
	/** its own texture, watercolour and stamp settings (see brush-textures.ts) */
	texture?: unknown;
	/** the folder under /brushes its file is in (the private packs': `packs`) */
	dir?: string;
}

export interface PackInfo {
	id: string;
	name: string;
	description: string;
	brushes: number;
}

export interface BrushManifest {
	source: string;
	license: string;
	/** `pack`: a library pack's category (listed apart from the free ones) */
	categories: { id: string; name: string; pack?: boolean }[];
	brushes: BrushInfo[];
	packs?: PackInfo[];
}

let engine: Promise<WebAssembly.Memory> | undefined;

/** Load the WASM paint engine once; resolves to its memory (for zero-copy pixel reads). */
export function loadEngine(): Promise<WebAssembly.Memory> {
	engine ??= init().then((out) => out.memory);
	return engine;
}

let manifest: Promise<BrushManifest> | undefined;

/** The private brush packs, when this build has them: /brushes/packs/manifest.json. */
export interface PacksManifest {
	categories: BrushManifest['categories'];
	brushes: BrushInfo[];
	packs: PackInfo[];
}

const DIR = /^[a-z0-9-]+$/;

/**
 * The app's manifest with the private packs added on (the open-source build has none):
 * their categories after the app's, their brushes after the app's last pack brush, each
 * file in the packs' own folder.
 */
export function addPacks(m: BrushManifest, extra: PacksManifest | null | undefined): BrushManifest {
	if (!extra || !Array.isArray(extra.brushes) || !Array.isArray(extra.categories)) return m;
	const have = new Set(m.brushes.map((b) => b.id));
	const brushes = extra.brushes
		.filter((b) => b && typeof b.id === 'string' && !have.has(b.id))
		.map((b) => ({ ...b, dir: typeof b.dir === 'string' && DIR.test(b.dir) ? b.dir : 'packs' }));
	let at = 0;
	m.brushes.forEach((b, i) => {
		if (b.pack) at = i + 1;
	});
	const cats = new Set(m.categories.map((c) => c.id));
	return {
		...m,
		categories: [...m.categories, ...extra.categories.filter((c) => c && !cats.has(c.id))],
		brushes: [...m.brushes.slice(0, at), ...brushes, ...m.brushes.slice(at)],
		packs: [...(m.packs ?? []), ...(Array.isArray(extra.packs) ? extra.packs : [])]
	};
}

export function loadManifest(fetcher: typeof fetch = fetch): Promise<BrushManifest> {
	manifest ??= fetcher('/brushes/manifest.json').then(async (r) => {
		if (!r.ok) throw new Error(`brush manifest: HTTP ${r.status}`);
		const base: BrushManifest = await r.json();
		const extra = await fetcher('/brushes/packs/manifest.json')
			.then((x) => (x.ok ? x.json() : null))
			.catch(() => null);
		const m = addPacks(base, extra);
		addBrushDefaults(m.brushes);
		for (const b of m.brushes) if (b.dir) dirs.set(b.id, b.dir);
		return m;
	});
	return manifest;
}

const sources = new Map<string, Promise<string>>();
/** brushes whose file is in a folder of its own (the private packs) */
const dirs = new Map<string, string>();

/** A built-in brush's .myb source (fetched once). */
export function brushSource(id: string): Promise<string> {
	let src = sources.get(id);
	if (!src) {
		// (the manifest says which folder; without it, the brush folder itself)
		const where = loadManifest()
			.catch(() => null)
			.then(() => dirs.get(id));
		src = where
			.then((dir) => fetch(dir ? `/brushes/${dir}/${id}.myb` : `/brushes/${id}.myb`))
			.then((r) => {
				if (!r.ok) throw new Error(`brush ${id}: HTTP ${r.status}`);
				return r.text();
			});
		sources.set(id, src);
	}
	return src;
}

/**
 * Fetch a brush's .myb and build an engine brush (each call returns a fresh
 * instance). "My brushes" (ids starting `my-`) are a built-in brush plus tweaks,
 * or an imported brush's own settings. `edit` changes the source first (the
 * Smudge tool turns any brush into a smudging one).
 */
export async function loadBrush(id: string, edit?: (myb: string) => string): Promise<PaintBrush> {
	await loadEngine();
	let src: string;
	if (isCustom(id)) {
		const c = customBrush(id);
		if (!c) throw new Error(`brush ${id}: not in My brushes on this device`);
		src = applyTweaks(c.source ?? (await brushSource(c.base)), c.tweaks);
	} else src = await brushSource(id);
	return new PaintBrush(edit ? edit(src) : src);
}

/** An engine brush straight from .myb source (the brush editor's preview). */
export async function brushFromSource(myb: string): Promise<PaintBrush> {
	await loadEngine();
	return new PaintBrush(myb);
}

export const previewUrl = (id: string) => `/brushes/${id}.png`;

export { PaintBrush, PaintCanvas };

/** Default brush shown first. */
export const DEFAULT_BRUSH = 'deevad-2b-pencil';

/** A brush's display name: built-in from the manifest, or one of "My brushes". */
export const brushLabel = (manifest: BrushManifest | null | undefined, id: string) =>
	(isCustom(id) ? customBrush(id)?.name : manifest?.brushes.find((b) => b.id === id)?.name) ?? '…';
