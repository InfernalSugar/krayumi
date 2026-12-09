/**
 * Virus scanning of community-brush uploads with ClamAV's daemon, clamd (S21-T05).
 *
 * Every upload's original bytes are streamed to clamd (its INSTREAM command) before the
 * converter reads them. **Fail closed:** no scanner configured, clamd down, a timeout, an
 * answer we don't understand, or signatures older than {@link MAX_SIGNATURE_AGE_DAYS}
 * days all refuse the upload. Only "OK" lets it through.
 *
 * Where clamd listens: CLAMD_SOCKET (a unix socket path) or CLAMD_HOST + CLAMD_PORT (TCP,
 * keep it on localhost). clamd's own StreamMaxLength must be at least the biggest upload
 * (50 MB): see deploy/clamav/README.md.
 */
import { connect, type Socket } from 'node:net';

export const SCAN_TIMEOUT_MS = 60_000;
/** Older signatures than this refuse uploads (freshclam updates them several times a day). */
export const MAX_SIGNATURE_AGE_DAYS = 3;
const CHUNK = 64 * 1024;

export type Where = { socket: string } | { host: string; port: number };

export type ScanResult =
	| { ok: true }
	| { ok: false; infected: true; signature: string }
	| { ok: false; infected: false; reason: string };

/** clamd's address from the settings, or null when none is set. */
export function clamdFrom(env: {
	CLAMD_SOCKET?: string;
	CLAMD_HOST?: string;
	CLAMD_PORT?: string;
}): Where | null {
	if (env.CLAMD_SOCKET) return { socket: env.CLAMD_SOCKET };
	if (env.CLAMD_HOST) {
		const port = Number(env.CLAMD_PORT || 3310);
		if (Number.isInteger(port) && port > 0 && port < 65536) return { host: env.CLAMD_HOST, port };
	}
	return null;
}

/** One clamd command (null-terminated "z" form) with an optional body; its whole answer. */
function talk(
	where: Where,
	command: string,
	body: ((s: Socket) => void) | null,
	timeoutMs: number
): Promise<string> {
	return new Promise((resolve, reject) => {
		const s = 'socket' in where ? connect(where.socket) : connect(where.port, where.host);
		const parts: Buffer[] = [];
		let size = 0;
		const timer = setTimeout(() => {
			s.destroy();
			reject(new Error('clamd timed out'));
		}, timeoutMs);
		s.on('connect', () => {
			s.write(`z${command}\0`);
			if (body) body(s);
		});
		s.on('data', (b: Buffer) => {
			size += b.length;
			if (size > 4096) s.destroy(new Error('clamd answered too much'));
			else parts.push(b);
		});
		s.on('error', (e) => {
			clearTimeout(timer);
			reject(e);
		});
		s.on('close', () => {
			clearTimeout(timer);
			resolve(Buffer.concat(parts).toString('utf8').replace(/\0+$/, '').trim());
		});
	});
}

/** Scans `bytes`. Anything but a clear "OK" is not ok. */
export async function scan(
	where: Where | null,
	bytes: Uint8Array,
	timeoutMs = SCAN_TIMEOUT_MS
): Promise<ScanResult> {
	if (!where) return { ok: false, infected: false, reason: 'no virus scanner is set up' };
	let answer: string;
	try {
		answer = await talk(
			where,
			'INSTREAM',
			(s) => {
				for (let at = 0; at < bytes.length; at += CHUNK) {
					const piece = bytes.subarray(at, at + CHUNK);
					const len = Buffer.alloc(4);
					len.writeUInt32BE(piece.length);
					s.write(len);
					s.write(piece);
				}
				s.write(Buffer.alloc(4)); // the end
			},
			timeoutMs
		);
	} catch (e) {
		return {
			ok: false,
			infected: false,
			reason: `the virus scanner can't be reached (${(e as Error).message})`
		};
	}
	return readAnswer(answer);
}

/** clamd's answer to INSTREAM: "stream: OK", "stream: <name> FOUND" or an error. */
export function readAnswer(answer: string): ScanResult {
	if (answer === 'stream: OK') return { ok: true };
	const found = /^stream: (.{1,200}) FOUND$/.exec(answer);
	if (found) return { ok: false, infected: true, signature: found[1] };
	return {
		ok: false,
		infected: false,
		reason: `the virus scanner said: ${answer.slice(0, 200) || 'nothing'}`
	};
}

export interface ScannerHealth {
	ok: boolean;
	version?: string;
	/** when the signatures were built */
	signatures?: Date;
	reason?: string;
}

/** clamd's VERSION ("ClamAV 1.4.1/27482/Mon Dec  8 08:12:01 2026"): reachable and fresh? */
export async function health(where: Where | null, now = Date.now()): Promise<ScannerHealth> {
	if (!where) return { ok: false, reason: 'no virus scanner is set up' };
	let v: string;
	try {
		v = await talk(where, 'VERSION', null, 10_000);
	} catch (e) {
		return { ok: false, reason: `the virus scanner can't be reached (${(e as Error).message})` };
	}
	const m = /^ClamAV ([^/]+)\/\d+\/(.+)$/.exec(v);
	if (!m) return { ok: false, version: v, reason: 'the virus scanner has no signatures loaded' };
	const built = new Date(m[2]);
	if (Number.isNaN(built.getTime()))
		return { ok: false, version: v, reason: 'unreadable signature date' };
	const days = (now - built.getTime()) / 86_400_000;
	if (days > MAX_SIGNATURE_AGE_DAYS)
		return {
			ok: false,
			version: m[1],
			signatures: built,
			reason: `the virus signatures are ${Math.floor(days)} days old`
		};
	return { ok: true, version: m[1], signatures: built };
}
