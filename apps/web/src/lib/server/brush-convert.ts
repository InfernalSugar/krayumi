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

export interface Converted {
	names: string[];
	files: PackFile[];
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

/** Converts `bytes` (a file named `name`) into a pack of at most `max` brushes. */
export function convertUpload(
	bin: string,
	name: string,
	bytes: Uint8Array,
	max: number,
	timeoutMs = CONVERT_TIMEOUT_MS
): Promise<ConvertResult> {
	return inSlot(() => runConverter(bin, name, bytes, max, timeoutMs));
}

function runConverter(
	bin: string,
	name: string,
	bytes: Uint8Array,
	max: number,
	timeoutMs = CONVERT_TIMEOUT_MS
): Promise<ConvertResult> {
	return new Promise((done) => {
		const child = spawn(bin, ['--name', name, '--max', String(max)], {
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
			finish(readAnswer(Buffer.concat(parts).toString('utf8')));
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
	return { ok: true, pack: { names: names as string[], files } };
}
