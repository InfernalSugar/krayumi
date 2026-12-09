import { createServer, type Server } from 'node:net';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { clamdFrom, health, readAnswer, scan, type Where } from './clamav';

/** The EICAR antivirus test string, put together here so no file in the repository is one. */
export const EICAR = [
	'X5O!P%@AP[4\\PZX54(P^)7CC)7}$',
	'EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*'
].join('');

interface Fake {
	where: Where;
	got: Buffer[];
}
const servers: Server[] = [];
afterEach(() => {
	for (const s of servers.splice(0)) s.close();
});

/** A stand-in clamd speaking INSTREAM and VERSION. */
function fakeClamd(
	opts: { version?: string; hang?: boolean; limit?: number; socket?: boolean } = {}
): Promise<Fake> {
	const got: Buffer[] = [];
	const server = createServer((c) => {
		let buf = Buffer.alloc(0);
		c.on('data', (d: Buffer) => {
			buf = Buffer.concat([buf, d]);
			if (buf.subarray(0, 9).toString() === 'zVERSION\0') {
				c.end(`${opts.version ?? `ClamAV 1.4.1/27482/${new Date().toUTCString()}`}\0`);
				return;
			}
			if (buf.subarray(0, 10).toString() !== 'zINSTREAM\0') return;
			if (opts.hang) return;
			let at = 10;
			let streamed = Buffer.alloc(0);
			for (;;) {
				if (buf.length < at + 4) return;
				const len = buf.readUInt32BE(at);
				if (len === 0) break;
				if (buf.length < at + 4 + len) return;
				streamed = Buffer.concat([streamed, buf.subarray(at + 4, at + 4 + len)]);
				at += 4 + len;
			}
			got.push(streamed);
			if (opts.limit && streamed.length > opts.limit)
				c.end('INSTREAM size limit exceeded. ERROR\0');
			else if (streamed.includes(EICAR)) c.end('stream: Eicar-Test-Signature FOUND\0');
			else c.end('stream: OK\0');
		});
	});
	servers.push(server);
	return new Promise((ready) => {
		if (opts.socket) {
			const path = join(mkdtempSync(join(tmpdir(), 'clamd-')), 'clamd.sock');
			server.listen(path, () => ready({ where: { socket: path }, got }));
		} else
			server.listen(0, '127.0.0.1', () => {
				const port = (server.address() as { port: number }).port;
				ready({ where: { host: '127.0.0.1', port }, got });
			});
	});
}

const bytes = (s: string) => new TextEncoder().encode(s);

describe('scan', () => {
	it('a clean file passes, streamed whole in chunks', async () => {
		const f = await fakeClamd();
		const big = new Uint8Array(200_000).map((_, i) => i % 251);
		expect(await scan(f.where, big)).toEqual({ ok: true });
		expect(f.got[0].equals(Buffer.from(big))).toBe(true);
	});
	it('the EICAR test file is caught, also over a unix socket', async () => {
		for (const socket of [false, true]) {
			const f = await fakeClamd({ socket });
			expect(await scan(f.where, bytes(`PK junk ${EICAR} more`))).toEqual({
				ok: false,
				infected: true,
				signature: 'Eicar-Test-Signature'
			});
		}
	});
	it('fails closed: no scanner set up, nobody listening, too slow, too big, odd answers', async () => {
		expect(await scan(null, bytes('x'))).toMatchObject({ ok: false, infected: false });
		const gone = await fakeClamd();
		servers.pop()!.close();
		await new Promise((r) => setTimeout(r, 20));
		expect(await scan(gone.where, bytes('x'))).toMatchObject({ ok: false, infected: false });
		const slow = await fakeClamd({ hang: true });
		expect(await scan(slow.where, bytes('x'), 200)).toMatchObject({
			ok: false,
			infected: false,
			reason: expect.stringMatching(/timed out/)
		});
		const small = await fakeClamd({ limit: 10 });
		expect(await scan(small.where, bytes('x'.repeat(50)))).toMatchObject({
			ok: false,
			infected: false,
			reason: expect.stringMatching(/size limit/)
		});
	});
	it('only a clear OK is ok', () => {
		expect(readAnswer('stream: OK')).toEqual({ ok: true });
		for (const a of ['', 'OK', 'stream: OK extra', 'stream: x ERROR', 'stream:  FOUND'])
			expect(readAnswer(a).ok).toBe(false);
	});
});

describe('health', () => {
	it('fresh signatures are fine; old ones, none, or no scanner are not', async () => {
		const now = Date.UTC(2026, 11, 9, 12);
		const at = (d: Date) => fakeClamd({ version: `ClamAV 1.4.1/27482/${d.toUTCString()}` });
		const fresh = await at(new Date(now - 86_400_000));
		expect(await health(fresh.where, now)).toMatchObject({ ok: true, version: '1.4.1' });
		const stale = await at(new Date(now - 5 * 86_400_000));
		expect(await health(stale.where, now)).toMatchObject({
			ok: false,
			reason: 'the virus signatures are 5 days old'
		});
		const none = await fakeClamd({ version: 'ClamAV 1.4.1' });
		expect((await health(none.where, now)).ok).toBe(false);
		expect((await health(null, now)).ok).toBe(false);
	});
});

describe('clamdFrom', () => {
	it('reads the settings', () => {
		expect(clamdFrom({})).toBeNull();
		expect(clamdFrom({ CLAMD_SOCKET: '/run/clamd.sock' })).toEqual({ socket: '/run/clamd.sock' });
		expect(clamdFrom({ CLAMD_HOST: '127.0.0.1' })).toEqual({ host: '127.0.0.1', port: 3310 });
		expect(clamdFrom({ CLAMD_HOST: 'h', CLAMD_PORT: 'x' })).toBeNull();
	});
});
