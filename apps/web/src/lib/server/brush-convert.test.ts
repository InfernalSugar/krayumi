import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { convertUpload, converterPath, readAnswer } from './brush-convert';

const enc = new TextEncoder();
const MYB = enc.encode(
	'{"version":3,"comment":"<b>hi</b>","settings":{"opaque":{"base_value":0.9,"inputs":{}}}}'
);
const b64 = (s: string) => Buffer.from(s).toString('base64');

/** A stand-in converter: a shell script. */
function fake(script: string): string {
	const dir = mkdtempSync(join(tmpdir(), 'fake-convert-'));
	const p = join(dir, 'convert');
	writeFileSync(p, `#!/bin/sh\n${script}\n`);
	chmodSync(p, 0o755);
	return p;
}

describe('readAnswer', () => {
	const good = {
		ok: true,
		brushes: 1,
		names: ['Soft'],
		files: [
			{ path: 'pack.json', kind: 'json', data: b64('{}') },
			{ path: 'brush-01.myb', kind: 'myb', data: b64('{}') }
		],
		scan: { inner: [], pictures: [] }
	};
	it('takes a well-formed pack', () => {
		const r = readAnswer(JSON.stringify(good));
		expect(r.ok && r.pack.files.map((f) => f.path)).toEqual(['pack.json', 'brush-01.myb']);
	});
	it.each([
		['a path climbing out', { path: '../x.png', kind: 'png', data: '' }],
		['an odd kind', { path: 'x.html', kind: 'html', data: '' }],
		['a duplicate', { path: 'pack.json', kind: 'json', data: '' }]
	])('refuses %s', (_, bad) => {
		const r = readAnswer(JSON.stringify({ ...good, files: [...good.files, bad] }));
		expect(r.ok).toBe(false);
	});
	it('refuses an answer without a well-formed scan', () => {
		expect(readAnswer(JSON.stringify({ ...good, scan: undefined })).ok).toBe(false);
		const badHash = {
			inner: [{ name: 'a', size: 1, md5: 'x', sha1: 'y', sha256: 'z' }],
			pictures: []
		};
		expect(readAnswer(JSON.stringify({ ...good, scan: badHash })).ok).toBe(false);
	});
	it('takes stroke pictures only as PNGs of a sane size, one per brush (#757)', () => {
		const png = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3]);
		const two = { ...good, names: ['Soft', 'Hard'] };
		const r = readAnswer(
			JSON.stringify({ ...two, previews: [png.toString('base64'), b64('<svg/>'), 'extra'] })
		);
		expect(r.ok && r.pack.previews).toEqual([new Uint8Array(png), null]);
		const big = Buffer.concat([png, Buffer.alloc(200_000)]).toString('base64');
		const r2 = readAnswer(JSON.stringify({ ...good, previews: [big] }));
		expect(r2.ok && r2.pack.previews).toEqual([null]);
		// (none asked for: none)
		const r3 = readAnswer(JSON.stringify(good));
		expect(r3.ok && r3.pack.previews).toBeUndefined();
	});
	it('passes the converter’s refusal on, and refuses junk', () => {
		expect(readAnswer('{"ok":false,"message":"no brushes inside"}')).toEqual({
			ok: false,
			message: 'This file was refused: no brushes inside.'
		});
		expect(readAnswer('not json').ok).toBe(false);
		expect(readAnswer(JSON.stringify({ ...good, files: good.files.slice(1) })).ok).toBe(false);
	});
});

describe('convertUpload', () => {
	const bin = converterPath();
	it.runIf(bin)('converts with the real, locked-down converter', async () => {
		const r = await convertUpload(bin!, 'Soft.myb', MYB, 50);
		expect(r.ok).toBe(true);
		if (!r.ok) return;
		expect(r.pack.names).toEqual(['Soft']);
		const myb = r.pack.files.find((f) => f.path === 'brush-01.myb')!;
		// only what the engine reads: the comment is gone
		expect(JSON.parse(new TextDecoder().decode(myb.bytes))).toEqual({
			version: 3,
			settings: { opaque: { base_value: 0.9, inputs: {} } }
		});
	});
	it.runIf(bin)('draws each brush’s stroke picture when asked (#757)', async () => {
		const r = await convertUpload(bin!, 'Soft.myb', MYB, 50, undefined, true);
		expect(r.ok).toBe(true);
		if (!r.ok) return;
		expect(r.pack.previews).toHaveLength(1);
		const png = r.pack.previews![0]!;
		expect(Buffer.from(png.subarray(1, 4)).toString()).toBe('PNG');
		// (112 px square, as the app's brush picker draws it)
		expect(Buffer.from(png).readUInt32BE(16)).toBe(112);
	});
	it.runIf(bin)('refuses a damaged file with the converter’s reason', async () => {
		const r = await convertUpload(bin!, 'x.myb', enc.encode('{'), 50);
		expect(r).toEqual({
			ok: false,
			message: 'This file was refused: not a brush file (not JSON).'
		});
	});
	it('kills a converter that takes too long', async () => {
		const r = await convertUpload(fake('sleep 10'), 'x.myb', MYB, 50, 300);
		expect(r).toEqual({
			ok: false,
			message: 'This file took too long to read, so it was refused.'
		});
	});
	it('refuses when the converter dies', async () => {
		const r = await convertUpload(fake('kill -SYS $$'), 'x.myb', MYB, 50);
		expect(r.ok === false && r.message).toMatch(/couldn’t be read safely/);
	});
	it('gives the converter no environment', async () => {
		process.env.SECRET_FOR_TEST = 'leak';
		const r = await convertUpload(
			fake('echo "{\\"ok\\":false,\\"message\\":\\"env=$SECRET_FOR_TEST\\"}"; exit 2'),
			'x.myb',
			MYB,
			50
		);
		delete process.env.SECRET_FOR_TEST;
		expect(r).toEqual({ ok: false, message: 'This file was refused: env=.' });
	});
	it('fails closed without a converter', async () => {
		expect(converterPath('/nope/krayumi-brush-convert')).toBeNull();
		const r = await convertUpload('/nope/krayumi-brush-convert', 'x.myb', MYB, 50);
		expect(r.ok).toBe(false);
	});
});
