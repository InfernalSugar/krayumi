import { crc32, deflateSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { checkGreyPng, checkMyb, checkPack } from './pack-check';
import { convertUpload, converterPath } from './brush-convert';
import type { PackFile } from './brush-store/store';

const enc = new TextEncoder();

function chunk(type: string, data: Buffer): Buffer {
	const len = Buffer.alloc(4);
	len.writeUInt32BE(data.length);
	const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
	const crc = Buffer.alloc(4);
	crc.writeUInt32BE(crc32(body));
	return Buffer.concat([len, body, crc]);
}
/** A w × h PNG: grey by default, with extra chunks if asked. */
function png(w: number, h: number, opts: { colour?: number; extra?: string; tail?: string } = {}) {
	const colour = opts.colour ?? 0;
	const bpp = colour === 2 ? 3 : 1;
	const ihdr = Buffer.alloc(13);
	ihdr.writeUInt32BE(w);
	ihdr.writeUInt32BE(h, 4);
	ihdr[8] = 8;
	ihdr[9] = colour;
	const rows = Buffer.alloc(h * (1 + w * bpp));
	return new Uint8Array(
		Buffer.concat([
			Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
			chunk('IHDR', ihdr),
			...(opts.extra ? [chunk(opts.extra, Buffer.from('hidden'))] : []),
			chunk('IDAT', deflateSync(rows)),
			chunk('IEND', Buffer.alloc(0)),
			Buffer.from(opts.tail ?? '')
		])
	);
}
const json = (v: unknown) => enc.encode(JSON.stringify(v));
const pack = (brushes: unknown[], files: PackFile[]): PackFile[] => [
	{ path: 'pack.json', kind: 'json', bytes: json({ krayumiPack: 1, brushes }) },
	...files
];
const MYB = json({ version: 3, settings: { opaque: { base_value: 1, inputs: {} } } });

describe('checkGreyPng', () => {
	it('takes what the converter writes', () => {
		expect(checkGreyPng(png(16, 8))).toBeNull();
		expect(checkGreyPng(png(1024, 1))).toBeNull();
	});
	it.each([
		['colour', png(4, 4, { colour: 2 }), /plain grey/],
		['too wide', png(1025, 1), /wrong size/],
		['a text chunk', png(4, 4, { extra: 'tEXt' }), /extra data/],
		['data after the end', png(4, 4, { tail: 'PK\u0005\u0006' }), /after the picture/],
		['not a PNG', enc.encode('GIF89a'), /not a PNG/]
	])('refuses %s', (_, b, why) => {
		expect(checkGreyPng(b)).toMatch(why);
	});
	it('refuses a bad checksum and a cut-short file', () => {
		const b = png(4, 4);
		const bad = b.slice();
		bad[bad.length - 20] ^= 1;
		expect(checkGreyPng(bad)).toMatch(/checksum|damaged/);
		expect(checkGreyPng(b.subarray(0, b.length - 5))).toMatch(/damaged/);
	});
});

describe('checkMyb', () => {
	it('version and settings only', () => {
		expect(checkMyb(MYB)).toBeNull();
		expect(checkMyb(json({ version: 3, settings: {}, comment: '<script>' }))).toMatch(/unexpected/);
		expect(checkMyb(json({ version: 3 }))).toMatch(/no settings/);
		expect(checkMyb(enc.encode('{'))).toMatch(/not valid/);
		expect(checkMyb(json({ settings: { x: 'a'.repeat(70_000) } }))).toMatch(/too big/);
	});
});

describe('checkPack', () => {
	const tip: PackFile = { path: 'brush-01-tip.png', kind: 'png', bytes: png(8, 8) };
	const myb: PackFile = { path: 'brush-01.myb', kind: 'myb', bytes: MYB };
	it('takes a pack whose files and manifest agree', () => {
		expect(
			checkPack(
				pack([{ name: 'brush-02.png', myb: 'brush-01.myb', tip: 'brush-01-tip.png' }], [myb, tip]),
				50
			)
		).toBeNull();
	});
	it.each([
		['a file nobody names', pack([{ myb: 'brush-01.myb' }], [myb, tip]), /doesn’t name/],
		[
			'a named file missing',
			pack([{ tip: 'brush-01-tip.png', grain: 'brush-01-grain.png' }], [tip]),
			/missing/
		],
		['an odd file name', pack([{ tip: '../x.png' }], [tip]), /odd file/],
		[
			'a kind that doesn’t match',
			pack([{ myb: 'brush-01.myb' }], [{ ...myb, kind: 'png' }]),
			/wrong kind/
		],
		['too many brushes', pack(Array(51).fill({}), []), /51 brushes/],
		['no brushes', pack([], []), /0 brushes/],
		['no manifest', [tip], /no pack.json/],
		[
			'a bad picture inside',
			pack([{ tip: 'brush-01-tip.png' }], [{ ...tip, bytes: png(4, 4, { extra: 'zTXt' }) }]),
			/extra data/
		]
	])('refuses %s', (_, files, why) => {
		expect(checkPack(files, 50)).toMatch(why);
	});

	const bin = converterPath();
	it.runIf(bin)('passes everything the real converter makes', async () => {
		const r = await convertUpload(bin!, 'tip.png', png(30, 20), 50);
		expect(r.ok).toBe(true);
		if (r.ok) expect(checkPack(r.pack.files, 50)).toBeNull();
		const m = await convertUpload(bin!, 'soft.myb', MYB, 50);
		if (m.ok) expect(checkPack(m.pack.files, 50)).toBeNull();
		else expect.unreachable(m.message);
	});
});
