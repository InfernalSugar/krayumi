// Stand-in for the ref-service's NSFW guard in e2e runs (CI has no model).
// Drawings containing the bytes "NSFWTEST" are refused, and so is any 13 × 13 picture (PNG
// or JPEG: brush pictures are re-encoded, so a byte marker wouldn't survive); everything
// else passes.
import { createServer } from 'node:http';

createServer((req, res) => {
	if (req.url === '/api/health') return res.end('ok');
	if (req.method === 'POST' && req.url === '/api/moderate') {
		const chunks = [];
		req.on('data', (c) => chunks.push(c));
		req.on('end', () => {
			const body = Buffer.concat(chunks);
			const unsafe = body.includes('NSFWTEST') || isThirteenSquare(body);
			res.setHeader('content-type', 'application/json');
			res.end(JSON.stringify(unsafe ? { safe: false, reason: 'nsfw' } : { safe: true }));
		});
		return;
	}
	res.statusCode = 404;
	res.end();
}).listen(8799, '127.0.0.1');

/** A PNG's or JPEG's size is 13 × 13. */
function isThirteenSquare(b) {
	if (b.subarray(1, 4).toString() === 'PNG')
		return b.readUInt32BE(16) === 13 && b.readUInt32BE(20) === 13;
	if (b[0] === 0xff && b[1] === 0xd8)
		for (let i = 2; i + 9 < b.length;) {
			if (b[i] !== 0xff) return false;
			const m = b[i + 1];
			if (m >= 0xc0 && m <= 0xc3)
				return b.readUInt16BE(i + 5) === 13 && b.readUInt16BE(i + 7) === 13;
			i += 2 + b.readUInt16BE(i + 2);
		}
	return false;
}
