import { describe, expect, it } from 'vitest';
import { deflateRawSync } from 'node:zlib';
import { readReplay, replaySource, strokeSpeed, zipEntry } from './krreplay.js';

/** A zip of `files` (deflated or stored), as the app's zip writer lays one out. */
function zip(files: [string, Uint8Array, boolean][]): Uint8Array {
	const parts: number[] = [];
	const central: number[] = [];
	const le16 = (v: number) => [v & 255, (v >> 8) & 255];
	const le32 = (v: number) => [v & 255, (v >> 8) & 255, (v >> 16) & 255, (v >>> 24) & 255];
	for (const [name, raw, deflate] of files) {
		const data = deflate ? new Uint8Array(deflateRawSync(raw)) : raw;
		const n = new TextEncoder().encode(name);
		const offset = parts.length;
		const method = deflate ? 8 : 0;
		parts.push(
			...le32(0x04034b50),
			...le16(20),
			...le16(0),
			...le16(method),
			...le32(0),
			...le32(0)
		);
		parts.push(
			...le32(data.length),
			...le32(raw.length),
			...le16(n.length),
			...le16(0),
			...n,
			...data
		);
		central.push(
			...le32(0x02014b50),
			...le16(20),
			...le16(20),
			...le16(0),
			...le16(method),
			...le32(0)
		);
		central.push(
			...le32(0),
			...le32(data.length),
			...le32(raw.length),
			...le16(n.length),
			...le16(0)
		);
		central.push(...le16(0), ...le16(0), ...le16(0), ...le32(0), ...le32(offset), ...n);
	}
	const at = parts.length;
	parts.push(...central);
	parts.push(
		...le32(0x06054b50),
		...le16(0),
		...le16(0),
		...le16(files.length),
		...le16(files.length)
	);
	parts.push(...le32(central.length), ...le32(at), ...le16(0));
	return new Uint8Array(parts);
}

const sample = {
	version: 1,
	title: 'Fox',
	creator: 'Ana',
	created: 0,
	width: 200,
	height: 120,
	layers: [
		[3, 'Lines'],
		[5, 'Colour']
	],
	strokes: [
		{
			brushId: 'deevad-liner',
			eraser: false,
			layer: 3,
			color: '#203040',
			size: 0.8,
			opacity: 1,
			points: [
				{ x: 10, y: 10, pressure: 0.5, t: 0 },
				{ x: 40, y: 50, pressure: 0.7, t: 500 }
			]
		},
		{ brushId: '', points: [{ x: 1, y: 1 }] }
	]
};

describe('replays', () => {
	it('reads the app’s .krreplay, deflated or stored', async () => {
		for (const deflate of [true, false]) {
			const bytes = zip([
				['other.txt', new TextEncoder().encode('hi'), deflate],
				['replay.json', new TextEncoder().encode(JSON.stringify(sample)), deflate]
			]);
			const r = await readReplay(bytes);
			expect(r.title).toBe('Fox');
			expect(r.creator).toBe('Ana');
			expect([r.width, r.height]).toEqual([200, 120]);
			expect(r.layers).toEqual([
				[3, 'Lines'],
				[5, 'Colour']
			]);
			// (a stroke without a brush is left out)
			expect(r.strokes).toHaveLength(1);
			expect(r.strokes[0].points[1]).toEqual({ x: 40, y: 50, pressure: 0.7, t: 500 });
		}
	});

	it('refuses what isn’t a replay or is out of range', async () => {
		await expect(readReplay(new TextEncoder().encode('no'))).rejects.toThrow(
			/isn’t a Krayumi replay/
		);
		const big = zip([
			['replay.json', new TextEncoder().encode(JSON.stringify({ ...sample, width: 99999 })), true]
		]);
		await expect(readReplay(big)).rejects.toThrow(/out of range/);
		expect(await zipEntry(zip([['a.txt', new Uint8Array([1]), false]]), 'replay.json')).toBeNull();
	});

	it('works out a stroke’s speed', () => {
		const s = strokeSpeed({
			brushId: 'x',
			eraser: false,
			layer: 0,
			color: '#000000',
			size: 1,
			opacity: 1,
			points: [
				{ x: 0, y: 0, pressure: 1, t: 0 },
				{ x: 30, y: 40, pressure: 1, t: 1000 }
			]
		});
		expect(s).toEqual({ length: 50, secs: 1, speed: 50 });
	});

	it('only fetches https links (or this site’s own)', () => {
		expect(replaySource('https://drive.example/fox.krreplay', 'https://krayumi.com')?.href).toBe(
			'https://drive.example/fox.krreplay'
		);
		expect(replaySource('http://plain.example/x', 'https://krayumi.com')).toBeNull();
		expect(replaySource('javascript:alert(1)', 'https://krayumi.com')).toBeNull();
		expect(replaySource('/files/fox.krreplay', 'https://krayumi.com')?.pathname).toBe(
			'/files/fox.krreplay'
		);
		expect(replaySource(null, 'https://krayumi.com')).toBeNull();
	});
});
