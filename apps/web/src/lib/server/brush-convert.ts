/**
 * Runs the brush converter (crates/brush-convert, S21-T04) on one upload.
 *
 * The converter is its own process: started with no environment, fed the upload on its
 * standard input, killed after 30 s. It locks itself down before reading the file (no files,
 * no network, no programs, 1 GiB, 20 s of CPU) and answers one line of JSON. What it answers
 * is checked again here; the upload itself is never kept in a pack: only these new files.
 */
import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import type { PackFile } from './brush-store/store';

export const CONVERT_TIMEOUT_MS = 30_000;
/** Largest answer read (a 100-brush pack of 1024 px pictures fits easily). */
const MAX_ANSWER = 200_000_000;
const PATH_RE = /^[a-z0-9][a-z0-9._-]{0,80}$/;
const KINDS = new Set(['json', 'myb', 'png']);
/** A stroke picture, at most (a 112 px square PNG is a few KB). */
export const MAX_PREVIEW = 100_000;
const PNG_MAGIC = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

export interface Converted {
	names: string[];
	files: PackFile[];
	/** for the safety checks only, never published (S21-T06) */
	scan: {
		/** every file inside an archive: its name, size and hashes */
		inner: { name: string; size: number; md5: string; sha1: string; sha256: string }[];
		/** every picture the upload carries, as JPEGs ≤ 1024 px */
		pictures: Uint8Array[];
	};
	/** each brush's stroke picture (PNG; null: none), when asked for (#757) */
	previews?: (Uint8Array | null)[];
}

export type ConvertResult = { ok: true; pack: Converted } | { ok: false; message: string };

/** The converter program: BRUSH_CONVERT_BIN, else the workspace's release or debug build. */
export function converterPath(configured?: string): string | null {
	if (configured) return existsSync(configured) ? configured : null;
	const root = resolve(process.cwd(), '../..');
	for (const build of ['release', 'debug']) {
		const p = resolve(root, 'target', build, 'krayumi-brush-convert');
		if (existsSync(p)) return p;
	}
	return null;
}

/** Conversions at once (each may take 1 GiB and a core); the rest wait their turn. */
export const CONVERT_SLOTS = 2;
let running = 0;
const waiting: (() => void)[] = [];

async function inSlot<T>(fn: () => Promise<T>): Promise<T> {
	if (running >= CONVERT_SLOTS) await new Promise<void>((go) => waiting.push(go));
	running++;
	try {
		return await fn();
	} finally {
		running--;
		waiting.shift()?.();
	}
}

/** Converts `bytes` (a file named `name`) into a pack of at most `max` brushes; with
 * `previews`, each brush's stroke picture drawn by the app's engine too (#757). */
export function convertUpload(
	bin: string,
	name: string,
	bytes: Uint8Array,
	max: number,
	timeoutMs = CONVERT_TIMEOUT_MS,
	previews = false
): Promise<ConvertResult> {
	const args = ['--name', name, '--max', String(max)];
	if (previews) args.push('--previews');
	return inSlot(() => runConverter(bin, args, bytes, timeoutMs, readAnswer));
}

/** Blurred previews (JPEGs) of every picture an upload carries, made in the locked-down
 * converter (its `--review` mode, S21-T09): the clear pictures never leave it. */
export async function reviewPreviews(
	bin: string,
	name: string,
	bytes: Uint8Array,
	timeoutMs = CONVERT_TIMEOUT_MS
): Promise<Uint8Array[] | null> {
	let pictures: Uint8Array[] | null = null;
	await inSlot(() =>
		runConverter(bin, ['--name', name, '--review'], bytes, timeoutMs, (text) => {
			try {
				const o = JSON.parse(text) as { ok?: unknown; pictures?: unknown };
				if (
					o.ok === true &&
					Array.isArray(o.pictures) &&
					o.pictures.every((p) => typeof p === 'string')
				)
					pictures = (o.pictures as string[]).map((p) => new Uint8Array(Buffer.from(p, 'base64')));
			} catch {
				/* stays null */
			}
			return { ok: false, message: '' };
		})
	);
	return pictures;
}

export type InnerFile = Converted['scan']['inner'][number];

/** Every file inside an upload that is a zip, hashed in the locked-down converter (its
 * `--hashes-only` mode, S21-T06), whatever the upload is called. Null when the converter
 * couldn't answer (the caller fails closed). */
export async function innerHashes(
	bin: string,
	bytes: Uint8Array,
	timeoutMs = CONVERT_TIMEOUT_MS
): Promise<InnerFile[] | null> {
	const r = await inSlot(() =>
		runConverter(bin, ['--hashes-only'], bytes, timeoutMs, (text) => {
			const inner = readInner(text);
			return inner
				? { ok: true, pack: { names: [], files: [], scan: { inner, pictures: [] } } }
				: { ok: false, message: 'unreadable' };
		})
	);
	return r.ok ? r.pack.scan.inner : null;
}

function readInner(text: string): InnerFile[] | null {
	try {
		const o = JSON.parse(text) as { ok?: unknown; inner?: unknown };
		return o.ok === true ? parseInner(o.inner) : null;
	} catch {
		return null;
	}
}

function parseInner(raw: unknown): InnerFile[] | null {
	if (!Array.isArray(raw)) return null;
	const hex = (v: unknown, n: number) =>
		typeof v === 'string' && new RegExp(`^[0-9a-f]{${n}}$`).test(v);
	const out: InnerFile[] = [];
	for (const i of raw as Record<string, unknown>[]) {
		if (!i || typeof i.name !== 'string' || typeof i.size !== 'number') return null;
		if (!hex(i.md5, 32) || !hex(i.sha1, 40) || !hex(i.sha256, 64)) return null;
		out.push({
			name: i.name.slice(0, 200),
			size: i.size,
			md5: i.md5 as string,
			sha1: i.sha1 as string,
			sha256: i.sha256 as string
		});
	}
	return out;
}

function runConverter(
	bin: string,
	args: string[],
	bytes: Uint8Array,
	timeoutMs: number,
	read: (text: string) => ConvertResult
): Promise<ConvertResult> {
	return new Promise((done) => {
		const child = spawn(bin, args, {
			env: {},
			cwd: '/',
			stdio: ['pipe', 'pipe', 'ignore']
		});
		const parts: Buffer[] = [];
		let size = 0;
		let settled = false;
		const finish = (r: ConvertResult) => {
			if (settled) return;
			settled = true;
			clearTimeout(timer);
			done(r);
		};
		const timer = setTimeout(() => {
			child.kill('SIGKILL');
			finish({ ok: false, message: 'This file took too long to read, so it was refused.' });
		}, timeoutMs);
		child.stdout.on('data', (b: Buffer) => {
			size += b.length;
			if (size > MAX_ANSWER) {
				child.kill('SIGKILL');
				finish({ ok: false, message: 'This file is too big to read.' });
			} else parts.push(b);
		});
		child.on('error', () =>
			finish({ ok: false, message: 'Brush files can’t be read right now. Please try again later.' })
		);
		child.on('close', (code, signal) => {
			if (signal || (code !== 0 && code !== 2))
				return finish({
					ok: false,
					message: 'This file couldn’t be read safely, so it was refused.'
				});
			finish(read(Buffer.concat(parts).toString('utf8')));
		});
		child.stdin.on('error', () => undefined);
		child.stdin.end(bytes);
	});
}

/** The converter's answer, checked: only pack files of the expected kinds and names. */
export function readAnswer(text: string): ConvertResult {
	let a: unknown;
	try {
		a = JSON.parse(text);
	} catch {
		return { ok: false, message: 'This file couldn’t be read safely, so it was refused.' };
	}
	const o = a as Record<string, unknown>;
	if (o?.ok !== true) {
		const why = typeof o?.message === 'string' ? o.message : 'it couldn’t be read';
		return { ok: false, message: `This file was refused: ${why.slice(0, 200)}.` };
	}
	const names = Array.isArray(o.names) ? o.names.filter((n) => typeof n === 'string') : [];
	const raw = Array.isArray(o.files) ? o.files : [];
	const files: PackFile[] = [];
	const seen = new Set<string>();
	for (const f of raw as Record<string, unknown>[]) {
		const { path, kind, data } = f ?? {};
		if (
			typeof path !== 'string' ||
			!PATH_RE.test(path) ||
			seen.has(path) ||
			typeof kind !== 'string' ||
			!KINDS.has(kind) ||
			typeof data !== 'string'
		)
			return { ok: false, message: 'This file couldn’t be read safely, so it was refused.' };
		seen.add(path);
		files.push({
			path,
			kind: kind as PackFile['kind'],
			bytes: new Uint8Array(Buffer.from(data, 'base64'))
		});
	}
	if (names.length === 0 || !seen.has('pack.json'))
		return { ok: false, message: 'This file was refused: no brushes inside.' };
	const unsafe = {
		ok: false,
		message: 'This file couldn’t be read safely, so it was refused.'
	} as const;
	const sc = (o.scan ?? {}) as { inner?: unknown; pictures?: unknown };
	if (!Array.isArray(sc.inner) || !Array.isArray(sc.pictures)) return unsafe;
	const inner = parseInner(sc.inner);
	if (!inner) return unsafe;
	const pictures: Uint8Array[] = [];
	for (const p of sc.pictures) {
		if (typeof p !== 'string') return unsafe;
		pictures.push(new Uint8Array(Buffer.from(p, 'base64')));
	}
	const pack: Converted = { names: names as string[], files, scan: { inner, pictures } };
	if (Array.isArray(o.previews)) pack.previews = readPreviews(o.previews, names.length);
	return { ok: true, pack };
}

/** The stroke pictures, one per brush: only PNGs of a sane size (any other: none). */
function readPreviews(raw: unknown[], brushes: number): (Uint8Array | null)[] {
	return Array.from({ length: brushes }, (_, i) => {
		const p = raw[i];
		if (typeof p !== 'string' || p.length > (MAX_PREVIEW * 4) / 3 + 4) return null;
		const b = new Uint8Array(Buffer.from(p, 'base64'));
		return b.length <= MAX_PREVIEW && PNG_MAGIC.every((m, j) => b[j] === m) ? b : null;
	});
}
