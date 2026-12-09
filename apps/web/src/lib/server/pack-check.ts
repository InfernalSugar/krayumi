/**
 * The converter's output, checked again before anything is kept (S21-T05).
 *
 * The converter (S21-T04) already writes only fresh files; this is the second look, in a
 * different language, at exactly what it promises:
 * - `pack.json`: `krayumiPack` 1, one entry per brush, naming only files in the pack, every
 *   file named by it;
 * - `brush-NN.myb`: JSON with only `version` and `settings`, at most 64 KB;
 * - `brush-NN-….png`: an 8-bit grey PNG, at most 1024 px a side and 1 MB, nothing but
 *   IHDR / IDAT / IEND chunks with good checksums, ending at IEND.
 */
import { crc32 } from 'node:zlib';
import type { PackFile } from './brush-store/store';

export const MAX_MYB = 64_000;
export const MAX_PICTURE_BYTES = 1_000_000;
export const MAX_PICTURE_SIDE = 1024;
const FILE_RE = /^brush-\d{2,3}(-tip|-grain|-p\d{1,3})?\.(myb|png)$/;

/** null when the pack is as the converter promises, otherwise what's wrong. */
export function checkPack(files: PackFile[], maxBrushes: number): string | null {
	const byPath = new Map(files.map((f) => [f.path, f]));
	if (byPath.size !== files.length) return 'a file is in the pack twice';
	const manifest = byPath.get('pack.json');
	if (!manifest || manifest.kind !== 'json') return 'no pack.json';
	let m: { krayumiPack?: unknown; brushes?: unknown };
	try {
		m = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(manifest.bytes));
	} catch {
		return 'pack.json is not valid';
	}
	if (m.krayumiPack !== 1 || !Array.isArray(m.brushes)) return 'pack.json is not a pack';
	if (m.brushes.length === 0 || m.brushes.length > maxBrushes)
		return `the pack has ${m.brushes.length} brushes`;

	// every file the manifest names exists, and every file is named (only these fields
	// name files: a brush's own name is just a name)
	const named = new Set<string>();
	for (const e of m.brushes as Record<string, unknown>[]) {
		if (!e || typeof e !== 'object') return 'pack.json is not a pack';
		const texture = (e.texture ?? {}) as Record<string, unknown>;
		for (const v of [e.myb, e.tip, e.grain, texture.tip, texture.grain, texture.dual]) {
			if (v === undefined) continue;
			if (typeof v !== 'string' || !FILE_RE.test(v)) return 'pack.json names an odd file';
			named.add(v);
		}
	}
	for (const p of named) if (!byPath.has(p)) return 'pack.json names a missing file';

	for (const f of files) {
		if (f.path === 'pack.json') continue;
		if (!FILE_RE.test(f.path)) return 'an unexpected file name';
		if (!named.has(f.path)) return 'a file pack.json doesn’t name';
		const ext = f.path.slice(f.path.lastIndexOf('.') + 1);
		if (ext !== f.kind) return 'a file of the wrong kind';
		const problem = f.kind === 'myb' ? checkMyb(f.bytes) : checkGreyPng(f.bytes);
		if (problem) return `${f.path}: ${problem}`;
	}
	return null;
}

export function checkMyb(b: Uint8Array): string | null {
	if (b.length > MAX_MYB) return 'settings too big';
	let v: unknown;
	try {
		v = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(b));
	} catch {
		return 'not valid settings';
	}
	if (!v || typeof v !== 'object' || Array.isArray(v)) return 'not valid settings';
	const keys = Object.keys(v);
	if (keys.some((k) => k !== 'version' && k !== 'settings')) return 'unexpected settings';
	const s = (v as { settings?: unknown }).settings;
	if (!s || typeof s !== 'object' || Array.isArray(s)) return 'no settings';
	return null;
}

const PNG_SIG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const ALLOWED_CHUNKS = new Set(['IHDR', 'IDAT', 'IEND']);

export function checkGreyPng(b: Uint8Array): string | null {
	if (b.length > MAX_PICTURE_BYTES) return 'picture over 1 MB';
	if (b.length < 8 + 25 + 12 || !PNG_SIG.every((v, i) => b[i] === v)) return 'not a PNG';
	const view = new DataView(b.buffer, b.byteOffset, b.byteLength);
	let at = 8;
	let first = true;
	while (at + 12 <= b.length) {
		const len = view.getUint32(at);
		const type = String.fromCharCode(...b.subarray(at + 4, at + 8));
		const end = at + 12 + len;
		if (len > b.length || end > b.length) return 'a damaged PNG';
		if (!ALLOWED_CHUNKS.has(type))
			return `a PNG with extra data (${type.replace(/[^A-Za-z]/g, '?')})`;
		if (first !== (type === 'IHDR')) return 'a damaged PNG';
		const stored = view.getUint32(at + 8 + len);
		if (crc32(b.subarray(at + 4, at + 8 + len)) !== stored) return 'a PNG with a bad checksum';
		if (type === 'IHDR') {
			if (len !== 13) return 'a damaged PNG';
			const w = view.getUint32(at + 8);
			const h = view.getUint32(at + 12);
			const [depth, colour, , , interlace] = b.subarray(at + 16, at + 21);
			if (!w || !h || w > MAX_PICTURE_SIDE || h > MAX_PICTURE_SIDE)
				return 'a picture of the wrong size';
			if (depth !== 8 || colour !== 0 || interlace !== 0) return 'not a plain grey picture';
		}
		first = false;
		at = end;
		if (type === 'IEND') return at === b.length ? null : 'data after the picture';
	}
	return 'a damaged PNG';
}
