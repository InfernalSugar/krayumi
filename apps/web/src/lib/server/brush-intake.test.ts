import { deflateRawSync } from 'node:zlib';
import { randomBytes } from 'node:crypto';
import { describe, expect, it } from 'vitest';
import { checkIntake, sniff, type Intake } from './brush-intake';

// ── tiny file makers ──────────────────────────────────────────────────────────────────

const enc = new TextEncoder();
const u8 = (...parts: (Uint8Array | number[] | string)[]) =>
	Buffer.concat(
		parts.map((p) => (typeof p === 'string' ? Buffer.from(p, 'latin1') : Buffer.from(p)))
	);
const be32 = (n: number) => [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
const le16 = (n: number) => [n & 255, (n >>> 8) & 255];
const le32 = (n: number) => [n & 255, (n >>> 8) & 255, (n >>> 16) & 255, (n >>> 24) & 255];

function png(extra: Uint8Array = new Uint8Array()): Uint8Array {
	const chunk = (type: string, data: number[]) => u8(be32(data.length), type, data, [0, 0, 0, 0]);
	return u8(
		[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a],
		chunk('IHDR', [...be32(1), ...be32(1), 8, 0, 0, 0, 0]),
		chunk('IDAT', [1, 2, 3]),
		chunk('IEND', []),
		extra
	);
}
const jpeg = (tail: number[] = []) => u8([0xff, 0xd8, 0xff, 0xe0, 0, 2, 1, 2, 3, 0xff, 0xd9], tail);
const webp = () => {
	const body = u8('WEBP', 'VP8 ', le32(2), [0, 0]);
	return u8('RIFF', le32(body.length), body);
};
const abr6 = () => u8([0, 6, 0, 2], '8BIM', 'samp', be32(0));
const abr2 = () => u8([0, 2, 0, 1], [0, 2], be32(0));
const gbr2 = () =>
	u8(be32(28), be32(2), be32(2), be32(2), be32(1), 'GIMP', be32(25), 'x\0', [0, 0, 0, 0]);
const myb = (s = '{"settings":{"radius_logarithmic":{"base_value":2}},"version":3}') =>
	enc.encode(s);

interface Entry {
	name: string;
	data?: Uint8Array;
	deflate?: boolean;
	/** declared sizes, when lying */
	size?: number;
	flags?: number;
	method?: number;
	symlink?: boolean;
	localName?: string;
}

function zip(
	entries: Entry[],
	opts: { trailing?: Uint8Array; prefix?: Uint8Array } = {}
): Uint8Array {
	const locals: Uint8Array[] = [];
	const centrals: Uint8Array[] = [];
	let offset = opts.prefix?.length ?? 0;
	for (const e of entries) {
		const raw = e.data ?? new Uint8Array();
		const packed = e.deflate ? deflateRawSync(raw) : raw;
		const method = e.method ?? (e.deflate ? 8 : 0);
		const size = e.size ?? raw.length;
		const name = Buffer.from(e.name, 'utf8');
		const lname = Buffer.from(e.localName ?? e.name, 'utf8');
		const flags = e.flags ?? 0;
		const local = u8(
			le32(0x04034b50),
			le16(20),
			le16(flags),
			le16(method),
			le32(0),
			le32(0),
			le32(packed.length),
			le32(size),
			le16(lname.length),
			le16(0),
			lname,
			packed
		);
		const madeBy = e.symlink ? (3 << 8) | 20 : 20;
		const attrs = e.symlink ? (0o120777 << 16) >>> 0 : 0;
		centrals.push(
			u8(
				le32(0x02014b50),
				le16(madeBy),
				le16(20),
				le16(flags),
				le16(method),
				le32(0),
				le32(0),
				le32(packed.length),
				le32(size),
				le16(name.length),
				le16(0),
				le16(0),
				le16(0),
				le16(0),
				le32(attrs),
				le32(offset),
				name
			)
		);
		locals.push(local);
		offset += local.length;
	}
	const cd = u8(...centrals);
	const eocd = u8(
		le32(0x06054b50),
		le16(0),
		le16(0),
		le16(entries.length),
		le16(entries.length),
		le32(cd.length),
		le32(offset),
		le16(0)
	);
	return u8(
		opts.prefix ?? new Uint8Array(),
		...locals,
		cd,
		eocd,
		opts.trailing ?? new Uint8Array()
	);
}

const brushset = (more: Entry[] = []) =>
	zip([
		{ name: 'brushset.plist', data: enc.encode('<plist/>') },
		{ name: 'A1B2/', data: new Uint8Array() },
		{ name: 'A1B2/Brush.archive', data: enc.encode('bplist00'), deflate: true },
		{ name: 'A1B2/Shape.png', data: png() },
		{ name: 'A1B2/QuickLook/Thumbnail.png', data: png() },
		...more
	]);

const code = (r: Intake) => (r.ok ? 'ok' : r.code);

// ── tests ─────────────────────────────────────────────────────────────────────────────

describe('every accepted type gets through', () => {
	it.each([
		['soft.myb', myb()],
		['My set.krayumibrushes', enc.encode('{"name":"Set","brushes":[]}')],
		['ink.abr', abr6()],
		['old.abr', abr2()],
		['pack.brushset', brushset()],
		[
			'one.brush',
			zip([
				{ name: 'Brush.archive', data: enc.encode('bplist') },
				{ name: 'Grain.png', data: png() }
			])
		],
		[
			'krita.bundle',
			zip([
				{ name: 'mimetype', data: enc.encode('application/x-krita-resourcebundle') },
				{ name: 'META-INF/manifest.xml', data: enc.encode('<x/>') },
				{ name: 'paintoppresets/ink.kpp', data: png() }
			])
		],
		['preset.kpp', png()],
		['tip.gbr', gbr2()],
		['round.vbr', enc.encode('GIMP-VBR\n1.0\nSoft\n10.0\n12.0\n0.5\n1.0\n0.0\n')],
		['tip.png', png()],
		['tip.JPG', jpeg()],
		['tip.jpeg', jpeg([0, 0])],
		['tip.webp', webp()]
	])('%s', (name, bytes) => {
		const r = checkIntake(name, bytes);
		expect(r).toMatchObject({ ok: true });
	});
	it('lists what a zip holds, without macOS metadata', () => {
		const r = checkIntake(
			'pack.brushset',
			brushset([{ name: '__MACOSX/A1B2/._Shape.png', data: enc.encode('x') }])
		);
		expect(r.ok && r.entries).toEqual([
			'brushset.plist',
			'A1B2/Brush.archive',
			'A1B2/Shape.png',
			'A1B2/QuickLook/Thumbnail.png'
		]);
	});
});

describe('what a file is comes from its bytes', () => {
	it('a renamed program is refused, whatever its name', () => {
		const exe = u8('MZ', randomBytes(200));
		for (const name of ['brush.png', 'brush.abr', 'brush.myb', 'brush.brushset']) {
			const r = checkIntake(name, exe);
			expect(code(r)).toBe('wrong-type');
			expect(!r.ok && r.message).toMatch(/not a brush file at all/);
		}
		expect(code(checkIntake('linux.png', u8([0x7f], 'ELF', randomBytes(50))))).toBe('wrong-type');
		expect(code(checkIntake('script.myb', enc.encode('#!/bin/sh\nrm -rf /')))).toBe('wrong-type');
	});
	it('a real file under the wrong extension is refused and named', () => {
		const r = checkIntake('tip.webp', png());
		expect(!r.ok && r.message).toBe(
			"This isn't a real .webp file: its contents are a PNG picture."
		);
	});
	it('other extensions are refused outright', () => {
		for (const name of ['virus.exe', 'page.html', 'pic.svg', 'a.zip', 'noext'])
			expect(code(checkIntake(name, png()))).toBe('unknown-type');
	});
	it('sniffs', () => {
		expect([png(), jpeg(), webp(), abr6(), gbr2(), brushset(), myb()].map(sniff)).toEqual([
			'png',
			'jpeg',
			'webp',
			'abr',
			'gbr',
			'zip',
			'json'
		]);
	});
});

describe('sizes', () => {
	it('empty and too big', () => {
		expect(code(checkIntake('a.png', new Uint8Array()))).toBe('empty');
		const big = new Uint8Array(20_000_001);
		const r = checkIntake('a.png', big);
		expect(!r.ok && r.message).toMatch(/most you can upload is 20 MB/);
		expect(code(checkIntake('a.abr', big, 'subscriber'))).toBe('wrong-type');
	});
	it('a .myb over 64 KB, and broken settings', () => {
		expect(code(checkIntake('a.myb', myb(`{"settings":{},"x":"${'a'.repeat(70_000)}"}`)))).toBe(
			'too-big'
		);
		expect(code(checkIntake('a.myb', myb('{"settings": ')))).toBe('bad-settings');
		expect(code(checkIntake('a.myb', myb('{"version":3}')))).toBe('bad-settings');
		expect(code(checkIntake('a.myb', u8('{"settings":{}, "n":"', [0xff, 0xfe], '"}')))).toBe(
			'bad-settings'
		);
	});
});

describe('nothing hidden in or after a file', () => {
	it('a zip appended to a PNG (a polyglot) is refused', () => {
		const r = checkIntake('tip.png', png(zip([{ name: 'evil.sh', data: enc.encode('x') }])));
		expect(code(r)).toBe('trailing-data');
	});
	it('data after a JPEG, a WebP or a zip', () => {
		expect(code(checkIntake('a.jpg', jpeg(Array(100).fill(7))))).toBe('trailing-data');
		expect(code(checkIntake('a.webp', u8(webp(), 'extra')))).toBe('trailing-data');
		expect(
			code(
				checkIntake(
					'a.brushset',
					zip([{ name: 'Shape.png', data: png() }], { trailing: enc.encode('junk') })
				)
			)
		).toBe('trailing-data');
	});
	it('a zip hidden at the end of an .abr', () => {
		expect(code(checkIntake('a.abr', u8(abr6(), zip([{ name: 'x.png', data: png() }]))))).toBe(
			'trailing-data'
		);
	});
	it('a damaged PNG', () => {
		expect(code(checkIntake('a.png', png().subarray(0, 30)))).toBe('damaged');
	});
});

describe('zip rules', () => {
	const one = (e: Entry, ext = 'brushset') => code(checkIntake(`x.${ext}`, zip([e])));
	it('path traversal and absolute paths', () => {
		for (const name of [
			'../evil.png',
			'a/../../evil.png',
			'/etc/evil.png',
			'C:/evil.png',
			'a\\..\\evil.png',
			'./x.png'
		])
			expect(one({ name, data: png() })).toBe('zip-bad-path');
	});
	it('a zip bomb', () => {
		const r = checkIntake(
			'x.brushset',
			zip([{ name: 'Shape.png', data: new Uint8Array(5_000_000), deflate: true }])
		);
		expect(code(r)).toBe('zip-bomb');
		expect(!r.ok && r.message).toMatch(/zip bomb/);
	});
	it('more than 100 MB unpacked, even spread over files', () => {
		const chunk = randomBytes(1_100_000);
		const entries = [0, 1].map((i) => ({
			name: `G${i}.png`,
			data: chunk,
			method: 8,
			size: 99_000_000
		}));
		expect(code(checkIntake('x.brushset', zip(entries)))).toBe('zip-too-big');
	});
	it('too many files', () => {
		const entries = Array.from({ length: 201 }, (_, i) => ({ name: `f${i}.png`, data: png() }));
		expect(code(checkIntake('x.brushset', zip(entries)))).toBe('zip-too-many');
	});
	it('nested archives, links, encryption, odd packing, odd files', () => {
		expect(one({ name: 'inner.zip', data: enc.encode('x') })).toBe('zip-nested');
		expect(one({ name: 'more.brushset', data: enc.encode('x') })).toBe('zip-nested');
		expect(one({ name: 'Shape.png', data: enc.encode('/etc/passwd'), symlink: true })).toBe(
			'zip-symlink'
		);
		expect(one({ name: 'Shape.png', data: png(), flags: 1 })).toBe('zip-encrypted');
		expect(one({ name: 'Shape.png', data: png(), method: 12 })).toBe('zip-unsupported');
		expect(one({ name: 'run.sh', data: enc.encode('x') })).toBe('zip-not-allowed');
		expect(one({ name: 'evil.exe', data: enc.encode('MZ') }, 'bundle')).toBe('zip-not-allowed');
		expect(one({ name: 'index.html', data: enc.encode('<script>') })).toBe('zip-not-allowed');
	});
	it('duplicate names, and local and central records that disagree', () => {
		expect(
			code(
				checkIntake(
					'x.brushset',
					zip([
						{ name: 'a.png', data: png() },
						{ name: 'a.png', data: png() }
					])
				)
			)
		).toBe('zip-bad-path');
		expect(one({ name: 'Shape.png', localName: 'Evil.png', data: png() })).toBe('damaged');
	});
	it('a zip with only folders or macOS metadata holds nothing', () => {
		expect(
			code(
				checkIntake(
					'x.brushset',
					zip([{ name: 'A/' }, { name: '__MACOSX/._x', data: enc.encode('x') }])
				)
			)
		).toBe('damaged');
	});
});
