/**
 * The intake gate for community-brush uploads (S21-T03, ADR-0018).
 *
 * Runs before anything is stored, on the raw bytes, without unpacking anything:
 *
 * - **What a file is comes from its bytes**, never its name. The name's extension must
 *   agree with what the bytes are (a renamed program is refused).
 * - **Only the formats the app imports**: .myb, .krayumibrushes, .abr (v1, 2, 6–10),
 *   .brush / .brushset (Procreate), .bundle / .kpp (Krita), .gbr / .vbr (GIMP), and
 *   PNG / JPEG / WebP tips.
 * - **No hidden extras**: pictures and other single files must end where their format says
 *   they end (nothing appended, e.g. a zip hidden after a PNG).
 * - **Zip rules**, read from the zip's own directory: ≤ 200 entries, ≤ 100 MB unpacked, no
 *   entry unpacking past 100× its packed size (beyond 1 MB), no encryption, no zip64, only
 *   stored or deflated entries, no nested archives, no symlinks, no absolute or `..` paths,
 *   no duplicate names, the local and central records agreeing, nothing before or after.
 *
 * A zip's directory can lie about sizes; the sandboxed converter (S21-T04) enforces the same
 * limits again while actually unpacking.
 */
import { BRUSH_LIMITS, type BrushTier } from '../community/brush-rules';

export const ZIP_LIMITS = {
	entries: 200,
	unpackedBytes: 100_000_000,
	/** unpacked ÷ packed, checked for entries over `ratioFrom` bytes unpacked */
	ratio: 100,
	ratioFrom: 1_000_000,
	nameLength: 255
} as const;

/** One .myb's settings (S21-T08). */
export const MAX_MYB_BYTES = 64_000;
/** A GIMP generated brush is a few lines of text. */
export const MAX_VBR_BYTES = 4_000;

/** The extensions accepted, and what their bytes must be. */
export const ACCEPTED = {
	myb: 'json',
	krayumibrushes: 'json',
	abr: 'abr',
	brush: 'zip',
	brushset: 'zip',
	bundle: 'zip',
	kpp: 'png',
	gbr: 'gbr',
	vbr: 'vbr',
	png: 'png',
	jpg: 'jpeg',
	jpeg: 'jpeg',
	webp: 'webp'
} as const;
export type Ext = keyof typeof ACCEPTED;
type Sniffed = (typeof ACCEPTED)[Ext];

const NAMES: Record<Sniffed, string> = {
	json: 'a brush settings file',
	abr: 'a Photoshop brush file',
	zip: 'a zip archive',
	png: 'a PNG picture',
	jpeg: 'a JPEG picture',
	webp: 'a WebP picture',
	gbr: 'a GIMP brush',
	vbr: 'a GIMP generated brush'
};

/** Inside a Procreate .brush / .brushset. */
const PROCREATE_INSIDE = new Set(['archive', 'png', 'jpg', 'jpeg', 'plist']);
/** Inside a Krita .bundle (only presets, tips and pictures are used; the rest is ignored). */
const KRITA_INSIDE = new Set([
	'kpp',
	'gbr',
	'gih',
	'vbr',
	'png',
	'jpg',
	'jpeg',
	'pat',
	'xml',
	'ggr',
	'kpl',
	'kws',
	'tag',
	'svg',
	'txt'
]);

export type IntakeCode =
	| 'empty'
	| 'too-big'
	| 'unknown-type'
	| 'wrong-type'
	| 'trailing-data'
	| 'bad-settings'
	| 'damaged'
	| 'zip-too-many'
	| 'zip-too-big'
	| 'zip-bomb'
	| 'zip-encrypted'
	| 'zip-unsupported'
	| 'zip-nested'
	| 'zip-symlink'
	| 'zip-bad-path'
	| 'zip-not-allowed';

export type Intake =
	| { ok: true; ext: Ext; kind: Sniffed; entries?: string[] }
	| { ok: false; code: IntakeCode; message: string };

const refuse = (code: IntakeCode, message: string): Intake => ({ ok: false, code, message });
const mb = (n: number) => `${Math.round(n / 1e6)} MB`;

/** Checks an upload's name and bytes. */
export function checkIntake(filename: string, b: Uint8Array, tier: BrushTier = 'free'): Intake {
	if (b.length === 0) return refuse('empty', 'The file is empty.');
	const max = BRUSH_LIMITS[tier].uploadBytes;
	if (b.length > max)
		return refuse('too-big', `The file is ${mb(b.length)}; the most you can upload is ${mb(max)}.`);
	const base = filename.split(/[/\\]/).pop() ?? '';
	const dot = base.lastIndexOf('.');
	const ext = (dot > 0 ? base.slice(dot + 1) : '').toLowerCase();
	if (!(ext in ACCEPTED))
		return refuse(
			'unknown-type',
			'Only brush files can be uploaded: .myb, .krayumibrushes, .abr, .brush, .brushset, .bundle, .kpp, .gbr, .vbr, or a PNG, JPEG or WebP tip.'
		);
	const want = ACCEPTED[ext as Ext];
	const got = sniff(b);
	if (got !== want)
		return refuse(
			'wrong-type',
			`This isn't a real .${ext} file: its contents are ${got ? NAMES[got] : 'not a brush file at all'}.`
		);
	const problem = deepCheck(want, ext as Ext, b);
	if (problem && !problem.ok) return problem;
	return {
		ok: true,
		ext: ext as Ext,
		kind: want,
		...(problem?.ok ? { entries: problem.entries } : {})
	};
}

// ── what the bytes are ────────────────────────────────────────────────────────────────

const be16 = (b: Uint8Array, i: number) => (b[i] << 8) | b[i + 1];
const be32 = (b: Uint8Array, i: number) =>
	((b[i] << 24) | (b[i + 1] << 16) | (b[i + 2] << 8) | b[i + 3]) >>> 0;
const le16 = (b: Uint8Array, i: number) => b[i] | (b[i + 1] << 8);
const le32 = (b: Uint8Array, i: number) =>
	(b[i] | (b[i + 1] << 8) | (b[i + 2] << 16) | (b[i + 3] << 24)) >>> 0;
const ascii = (b: Uint8Array, i: number, n: number) => String.fromCharCode(...b.subarray(i, i + n));
const startsWith = (b: Uint8Array, sig: number[]) => sig.every((v, i) => b[i] === v);

const PNG_SIG = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

export function sniff(b: Uint8Array): Sniffed | null {
	if (startsWith(b, PNG_SIG)) return 'png';
	if (startsWith(b, [0xff, 0xd8, 0xff])) return 'jpeg';
	if (b.length >= 12 && ascii(b, 0, 4) === 'RIFF' && ascii(b, 8, 4) === 'WEBP') return 'webp';
	if (startsWith(b, [0x50, 0x4b, 0x03, 0x04])) return 'zip';
	if (b.length >= 9 && ascii(b, 0, 9) === 'GIMP-VBR\n') return 'vbr';
	if (looksLikeGbr(b)) return 'gbr';
	if (looksLikeAbr(b)) return 'abr';
	// JSON: an object, after an optional byte-order mark and white space
	let i = startsWith(b, [0xef, 0xbb, 0xbf]) ? 3 : 0;
	while (i < b.length && (b[i] === 0x20 || b[i] === 0x0a || b[i] === 0x0d || b[i] === 0x09)) i++;
	if (b[i] === 0x7b) return 'json';
	return null;
}

function looksLikeAbr(b: Uint8Array): boolean {
	if (b.length < 4) return false;
	const v = be16(b, 0);
	if (v === 1 || v === 2) return be16(b, 2) > 0 && be16(b, 2) < 10_000;
	if (v >= 6 && v <= 10) {
		const sub = be16(b, 2);
		return (sub === 1 || sub === 2) && b.length >= 8 && ascii(b, 4, 4) === '8BIM';
	}
	return false;
}

function looksLikeGbr(b: Uint8Array): boolean {
	if (b.length < 28) return false;
	const header = be32(b, 0);
	const version = be32(b, 4);
	const [w, h, depth] = [be32(b, 8), be32(b, 12), be32(b, 16)];
	if (version !== 1 && version !== 2) return false;
	if (!w || !h || w > 5000 || h > 5000 || (depth !== 1 && depth !== 4)) return false;
	if (header < 20 || header > 4096) return false;
	return version === 1 || ascii(b, 20, 4) === 'GIMP';
}

// ── each format's own checks ──────────────────────────────────────────────────────────

type Deep = Intake | { ok: true; entries: string[] } | null;

function deepCheck(kind: Sniffed, ext: Ext, b: Uint8Array): Deep {
	switch (kind) {
		case 'json':
			return checkJson(ext, b);
		case 'vbr':
			return b.length > MAX_VBR_BYTES || !isUtf8(b)
				? refuse('bad-settings', 'This GIMP brush file is damaged.')
				: null;
		case 'png':
			return pngEnds(b);
		case 'jpeg':
			return jpegEnds(b);
		case 'webp':
			return le32(b, 4) + 8 === b.length
				? null
				: refuse('trailing-data', 'This WebP picture has extra data after its end.');
		case 'zip':
			return checkZip(ext, b);
		default:
			return noZipInside(b);
	}
}

function isUtf8(b: Uint8Array): boolean {
	try {
		new TextDecoder('utf-8', { fatal: true }).decode(b);
		return true;
	} catch {
		return false;
	}
}

function checkJson(ext: Ext, b: Uint8Array): Intake | null {
	if (ext === 'myb' && b.length > MAX_MYB_BYTES)
		return refuse('too-big', `A .myb brush can be at most ${MAX_MYB_BYTES / 1000} KB.`);
	let v: unknown;
	try {
		v = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(b));
	} catch {
		return refuse('bad-settings', `This .${ext} file is damaged: it isn't valid settings text.`);
	}
	const obj = (x: unknown): x is Record<string, unknown> =>
		typeof x === 'object' && x !== null && !Array.isArray(x);
	if (!obj(v)) return refuse('bad-settings', `This .${ext} file is damaged.`);
	if (ext === 'myb' && !obj(v.settings))
		return refuse('bad-settings', 'This .myb file has no brush settings in it.');
	if (ext === 'krayumibrushes' && !Array.isArray(v.brushes))
		return refuse('bad-settings', 'This .krayumibrushes file has no brushes in it.');
	return null;
}

/** A PNG ends with its IEND chunk: nothing after it. */
function pngEnds(b: Uint8Array): Intake | null {
	let i = 8;
	while (i + 12 <= b.length) {
		const len = be32(b, i);
		const type = ascii(b, i + 4, 4);
		const next = i + 12 + len;
		if (next > b.length || len > 0x7fffffff) break;
		if (type === 'IEND')
			return next === b.length
				? null
				: refuse('trailing-data', 'This PNG picture has extra data hidden after its end.');
		i = next;
	}
	return refuse('damaged', 'This PNG picture is damaged.');
}

/** A JPEG ends with its end marker (a few padding bytes after it are allowed). */
function jpegEnds(b: Uint8Array): Intake | null {
	for (let i = b.length - 2; i >= Math.max(0, b.length - 34); i--)
		if (b[i] === 0xff && b[i + 1] === 0xd9) return noZipInside(b);
	return refuse(
		'trailing-data',
		'This JPEG picture has extra data after its end, or is cut short.'
	);
}

/** No zip directory hidden at the end of a file that isn't a zip. */
function noZipInside(b: Uint8Array): Intake | null {
	return findEocd(b) >= 0
		? refuse('trailing-data', 'This file has a zip archive hidden inside it.')
		: null;
}

function findEocd(b: Uint8Array): number {
	for (let i = b.length - 22; i >= Math.max(0, b.length - 65_557); i--)
		if (le32(b, i) === 0x06054b50) return i;
	return -1;
}

const ARCHIVE_EXTS = new Set([
	'zip',
	'brush',
	'brushset',
	'bundle',
	'abr',
	'rar',
	'7z',
	'gz',
	'tgz',
	'tar',
	'bz2',
	'xz',
	'jar',
	'apk',
	'ipa',
	'krayumibrushes',
	'cab',
	'iso',
	'dmg'
]);

function checkZip(ext: Ext, b: Uint8Array): Intake | { ok: true; entries: string[] } {
	const damaged = refuse('damaged', 'This file is damaged: its zip directory is broken.');
	const e = findEocd(b);
	if (e < 0) return damaged;
	const [disk, cdDisk, onDisk, total] = [
		le16(b, e + 4),
		le16(b, e + 6),
		le16(b, e + 8),
		le16(b, e + 10)
	];
	const [cdSize, cdAt, commentLen] = [le32(b, e + 12), le32(b, e + 16), le16(b, e + 20)];
	if (total === 0xffff || cdSize === 0xffffffff || cdAt === 0xffffffff)
		return refuse('zip-unsupported', 'Large (zip64) archives aren’t accepted.');
	if (disk !== 0 || cdDisk !== 0 || onDisk !== total)
		return refuse('zip-unsupported', 'Archives split over several files aren’t accepted.');
	if (e + 22 + commentLen !== b.length)
		return refuse('trailing-data', 'This file has extra data after its zip archive.');
	if (cdAt + cdSize !== e) return damaged;
	if (total > ZIP_LIMITS.entries)
		return refuse(
			'zip-too-many',
			`This archive has ${total} files inside; the most is ${ZIP_LIMITS.entries}.`
		);

	const allowed = ext === 'bundle' ? KRITA_INSIDE : PROCREATE_INSIDE;
	const names = new Set<string>();
	const entries: string[] = [];
	let unpacked = 0;
	let p = cdAt;
	for (let n = 0; n < total; n++) {
		if (p + 46 > e || le32(b, p) !== 0x02014b50) return damaged;
		const madeBy = le16(b, p + 4) >> 8;
		const flags = le16(b, p + 8);
		const method = le16(b, p + 10);
		const packed = le32(b, p + 20);
		const size = le32(b, p + 24);
		const [nameLen, extraLen, commentL] = [le16(b, p + 28), le16(b, p + 30), le16(b, p + 32)];
		const attrs = le32(b, p + 38);
		const local = le32(b, p + 42);
		if (p + 46 + nameLen > e) return damaged;
		const raw = b.subarray(p + 46, p + 46 + nameLen);
		const name = new TextDecoder('utf-8').decode(raw);
		p += 46 + nameLen + extraLen + commentL;

		if (flags & 0x0001 || flags & 0x0040)
			return refuse('zip-encrypted', 'Password-protected archives aren’t accepted.');
		if (method !== 0 && method !== 8)
			return refuse('zip-unsupported', `"${clip(name)}" is packed in a way that isn’t accepted.`);
		if (packed === 0xffffffff || size === 0xffffffff || local === 0xffffffff)
			return refuse('zip-unsupported', 'Large (zip64) archives aren’t accepted.');
		if (method === 0 && packed !== size) return damaged;
		const pathProblem = badPath(name, raw);
		if (pathProblem) return refuse('zip-bad-path', pathProblem);
		if (names.has(name)) return refuse('zip-bad-path', `"${clip(name)}" is in the archive twice.`);
		names.add(name);
		if (madeBy === 3 && ((attrs >>> 16) & 0o170000) === 0o120000)
			return refuse(
				'zip-symlink',
				`"${clip(name)}" is a link to another file; links aren’t accepted.`
			);

		// the local record must be where the directory says, and name the same file
		if (local + 30 > cdAt || le32(b, local) !== 0x04034b50) return damaged;
		const localName = b.subarray(local + 30, local + 30 + le16(b, local + 26));
		if (!sameBytes(localName, raw)) return damaged;
		if (local + 30 + le16(b, local + 26) + le16(b, local + 28) + packed > cdAt) return damaged;

		if (name.endsWith('/')) {
			if (size !== 0) return damaged;
			continue;
		}
		unpacked += size;
		if (unpacked > ZIP_LIMITS.unpackedBytes)
			return refuse(
				'zip-too-big',
				`This archive unpacks to more than ${mb(ZIP_LIMITS.unpackedBytes)}.`
			);
		if (size > ZIP_LIMITS.ratioFrom && size > packed * ZIP_LIMITS.ratio)
			return refuse(
				'zip-bomb',
				`"${clip(name)}" unpacks to far more than its size: refused as a zip bomb.`
			);

		const leaf = name.split('/').pop()!;
		// (macOS's own metadata files: ignored by the converter)
		if (name.startsWith('__MACOSX/') || leaf === '.DS_Store') continue;
		const dot = leaf.lastIndexOf('.');
		const inner = dot > 0 ? leaf.slice(dot + 1).toLowerCase() : leaf.toLowerCase();
		if (ARCHIVE_EXTS.has(inner))
			return refuse(
				'zip-nested',
				`"${clip(name)}" is an archive inside the archive; that isn’t accepted.`
			);
		const kritaMimetype = ext === 'bundle' && name === 'mimetype';
		if (!kritaMimetype && !allowed.has(inner))
			return refuse(
				'zip-not-allowed',
				`"${clip(name)}" isn’t a file a brush needs, so the archive is refused.`
			);
		entries.push(name);
	}
	if (p !== e) return damaged;
	if (entries.length === 0) return refuse('damaged', 'This archive has no brush files inside.');
	return { ok: true, entries };
}

function badPath(name: string, raw: Uint8Array): string | null {
	if (name.length === 0 || name.length > ZIP_LIMITS.nameLength)
		return 'A file name inside the archive is empty or too long.';
	// eslint-disable-next-line no-control-regex
	if (/[\u0000-\u001f\u007f\\]/.test(name) || raw.includes(0))
		return `"${clip(name)}" has characters a file name can’t have.`;
	if (name.startsWith('/') || /^[a-zA-Z]:/.test(name))
		return `"${clip(name)}" points outside the archive.`;
	if (name.split('/').some((part) => part === '..' || part === '.'))
		return `"${clip(name)}" points outside the archive.`;
	if (name.includes('//')) return `"${clip(name)}" has an empty folder name.`;
	return null;
}

const sameBytes = (a: Uint8Array, b: Uint8Array) =>
	a.length === b.length && a.every((v, i) => v === b[i]);
const clip = (s: string) => (s.length > 60 ? `${s.slice(0, 57)}…` : s);
