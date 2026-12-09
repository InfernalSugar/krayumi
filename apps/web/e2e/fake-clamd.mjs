// Stand-in for ClamAV's daemon in e2e runs (CI has no clamd): speaks INSTREAM and VERSION.
// A stream holding the EICAR test string is "FOUND"; everything else is "OK". (The string is
// put together here, so no file in the repository is one.)
import { createServer } from 'node:net';

const EICAR = ['X5O!P%@AP[4\\PZX54(P^)7CC)7}$', 'EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*'].join(
	''
);

createServer((c) => {
	let buf = Buffer.alloc(0);
	c.on('error', () => undefined);
	c.on('data', (d) => {
		buf = Buffer.concat([buf, d]);
		if (buf.subarray(0, 9).toString() === 'zVERSION\0')
			return c.end(`ClamAV 1.4.1/27482/${new Date().toUTCString()}\0`);
		if (buf.subarray(0, 10).toString() !== 'zINSTREAM\0') return;
		let at = 10;
		let data = Buffer.alloc(0);
		for (;;) {
			if (buf.length < at + 4) return;
			const len = buf.readUInt32BE(at);
			if (len === 0) break;
			if (buf.length < at + 4 + len) return;
			data = Buffer.concat([data, buf.subarray(at + 4, at + 4 + len)]);
			at += 4 + len;
		}
		c.end(data.includes(EICAR) ? 'stream: Eicar-Test-Signature FOUND\0' : 'stream: OK\0');
	});
}).listen(8798, '127.0.0.1');
