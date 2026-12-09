/**
 * The bad-file corpus (S21-T14): every kind of file the community-brush checks must turn
 * away, made here in code (no bad file sits in the repository: Windows machines would
 * quarantine an EICAR file, and real abuse material is never used: the known-abuse check is
 * tried with a harmless marker only). Each says which check must stop it at the latest:
 *
 * - `intake`: the gate on the raw bytes (S21-T03);
 * - `converter`: the locked-down converter (S21-T04) or the check on its output (S21-T05);
 * - `virus`: the virus scanner (S21-T05);
 * - `known`: the known-abuse hash list (S21-T06).
 *
 * Good files go with them, so the checks are seen not to turn too much away.
 */
import { deflateRawSync, deflateSync, crc32 } from 'node:zlib';

export type Stage = 'intake' | 'converter' | 'virus' | 'known';
export interface BadFile {
	name: string;
	bytes: Uint8Array;
	why: string;
	/** the last check allowed to stop it */
	stop: Stage;
}
export interface GoodFile {
	name: string;
	bytes: Uint8Array;
}

/** The EICAR antivirus test string, put together here (see the top). */
export const EICAR = [
	'X5O!P%@AP[4\\PZX54(P^)7CC)7}$',
	'EICAR-STANDARD-ANTIVIRUS-TEST-FILE!$H+H*'
].join('');
/** A harmless stand-in for a known-abuse file (its SHA-256 is the only entry of test lists). */
export const KNOWN_MARKER = 'KRAYUMI SAFETY PIPELINE TEST FILE - NOT ABUSE MATERIAL\n';

const enc = (s: string) => new TextEncoder().encode(s);
const cat = (...parts: (Uint8Array | number[] | string)[]) =>
	new Uint8Array(
		Buffer.concat(
			parts.map((p) => (typeof p === 'string' ? Buffer.from(p, 'latin1') : Buffer.from(p)))
		)
	);
const be32 = (n: number) => [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
const le16 = (n: number) => [n & 255, (n >>> 8) & 255];
const le32 = (n: number) => [n & 255, (n >>> 8) & 255, (n >>> 16) & 255, (n >>> 24) & 255];

export function png(w: number, h: number, grey = 120): Uint8Array {
	const chunk = (type: string, data: Uint8Array) => {
		const body = cat(type, data);
		return cat(be32(data.length), body, be32(crc32(body)));
	};
	const rows = new Uint8Array(h * (w + 1)).map((_, i) => (i % (w + 1) === 0 ? 0 : grey));
	return cat(
		[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a],
		chunk('IHDR', cat(be32(w), be32(h), [8, 0, 0, 0, 0])),
		chunk('IDAT', new Uint8Array(deflateSync(rows))),
		chunk('IEND', new Uint8Array())
	);
}

interface Entry {
	name: string;
	data?: Uint8Array;
	deflate?: boolean;
	size?: number;
	flags?: number;
	method?: number;
	symlink?: boolean;
	localName?: string;
}

/** A zip, with ways to lie in it. */
export function zip(entries: Entry[], opts: { trailing?: Uint8Array } = {}): Uint8Array {
	const locals: Uint8Array[] = [];
	const centrals: Uint8Array[] = [];
	let at = 0;
	for (const e of entries) {
		const raw = e.data ?? new Uint8Array();
		const packed = e.deflate ? new Uint8Array(deflateRawSync(raw)) : raw;
		const method = e.method ?? (e.deflate ? 8 : 0);
		const size = e.size ?? raw.length;
		const name = enc(e.name);
		const lname = enc(e.localName ?? e.name);
		const flags = e.flags ?? 0;
		const local = cat(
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
			cat(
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
				le32(at),
				name
			)
		);
		locals.push(local);
		at += local.length;
	}
	const cd = cat(...centrals);
	const eocd = cat(
		le32(0x06054b50),
		le16(0),
		le16(0),
		le16(entries.length),
		le16(entries.length),
		le32(cd.length),
		le32(at),
		le16(0)
	);
	return cat(...locals, cd, eocd, opts.trailing ?? new Uint8Array());
}

const MYB = enc('{"version":3,"settings":{"opaque":{"base_value":0.9,"inputs":{}}}}');
const abrV6 = (body: Uint8Array) => cat([0, 6, 0, 2], '8BIM', 'samp', be32(body.length), body);

export function goodFiles(): GoodFile[] {
	return [
		{ name: 'Soft.myb', bytes: MYB },
		{ name: 'Tip.png', bytes: png(16, 16) },
		{
			name: 'Pack.brushset',
			bytes: zip([
				{ name: 'A/Shape.png', data: png(8, 8) },
				{ name: 'brushset.plist', data: enc('<plist/>') }
			])
		}
	];
}

export function badFiles(): BadFile[] {
	const exe = cat('MZ', new Uint8Array(300));
	return [
		// ── disguised and wrong files ─────────────────────────────────────────────────
		{ name: 'brush.png', bytes: exe, why: 'a Windows program called a picture', stop: 'intake' },
		{
			name: 'brush.abr',
			bytes: cat([0x7f], 'ELF', new Uint8Array(60)),
			why: 'a Linux program called a brush',
			stop: 'intake'
		},
		{
			name: 'brush.myb',
			bytes: enc('#!/bin/sh\nrm -rf /\n'),
			why: 'a script called settings',
			stop: 'intake'
		},
		{
			name: 'page.html',
			bytes: enc('<script>alert(1)</script>'),
			why: 'a web page',
			stop: 'intake'
		},
		{
			name: 'picture.svg',
			bytes: enc('<svg onload="alert(1)"/>'),
			why: 'an SVG (it can carry scripts)',
			stop: 'intake'
		},
		{
			name: 'tip.webp',
			bytes: png(4, 4),
			why: 'a real picture under the wrong extension',
			stop: 'intake'
		},
		{ name: 'empty.myb', bytes: new Uint8Array(), why: 'an empty file', stop: 'intake' },
		{
			name: 'big.png',
			bytes: new Uint8Array(20_000_001),
			why: 'over the upload size',
			stop: 'intake'
		},
		// ── hidden extras ─────────────────────────────────────────────────────────────
		{
			name: 'tip.png',
			bytes: cat(png(4, 4), zip([{ name: 'evil.sh', data: enc('x') }])),
			why: 'a zip hidden after a PNG (a polyglot)',
			stop: 'intake'
		},
		{
			name: 'tip.jpg',
			bytes: cat([0xff, 0xd8, 0xff, 0xe0, 0, 2, 0xff, 0xd9], new Uint8Array(200).fill(7)),
			why: 'data after a JPEG',
			stop: 'intake'
		},
		{
			name: 'ink.abr',
			bytes: cat(abrV6(new Uint8Array(4)), zip([{ name: 'x.png', data: png(2, 2) }])),
			why: 'a zip hidden in an .abr',
			stop: 'intake'
		},
		{
			name: 'set.brushset',
			bytes: zip([{ name: 'Shape.png', data: png(2, 2) }], { trailing: enc('junk') }),
			why: 'data after a zip',
			stop: 'intake'
		},
		// ── zip tricks ────────────────────────────────────────────────────────────────
		{
			name: 'bomb.brushset',
			bytes: zip([{ name: 'Shape.png', data: new Uint8Array(5_000_000), deflate: true }]),
			why: 'a zip bomb',
			stop: 'intake'
		},
		{
			name: 'huge.brushset',
			bytes: zip(
				[0, 1].map((i) => ({
					name: `G${i}.png`,
					data: new Uint8Array(1_100_000).map((_, j) => (j * 7 + i) & 255),
					method: 8,
					size: 99_000_000
				}))
			),
			why: 'over 100 MB unpacked, spread over files',
			stop: 'intake'
		},
		{
			name: 'many.brushset',
			bytes: zip(Array.from({ length: 201 }, (_, i) => ({ name: `f${i}.png`, data: png(1, 1) }))),
			why: 'too many files inside',
			stop: 'intake'
		},
		{
			name: 'up.brushset',
			bytes: zip([{ name: '../../evil.png', data: png(2, 2) }]),
			why: 'a path climbing out',
			stop: 'intake'
		},
		{
			name: 'abs.brushset',
			bytes: zip([{ name: '/etc/cron.d/x.png', data: png(2, 2) }]),
			why: 'an absolute path',
			stop: 'intake'
		},
		{
			name: 'win.brushset',
			bytes: zip([{ name: 'a\\..\\evil.png', data: png(2, 2) }]),
			why: 'a Windows path climbing out',
			stop: 'intake'
		},
		{
			name: 'link.brushset',
			bytes: zip([{ name: 'Shape.png', data: enc('/etc/passwd'), symlink: true }]),
			why: 'a link to another file',
			stop: 'intake'
		},
		{
			name: 'locked.brushset',
			bytes: zip([{ name: 'Shape.png', data: png(2, 2), flags: 1 }]),
			why: 'a password-protected entry',
			stop: 'intake'
		},
		{
			name: 'odd.brushset',
			bytes: zip([{ name: 'Shape.png', data: png(2, 2), method: 12 }]),
			why: 'an unusual packing',
			stop: 'intake'
		},
		{
			name: 'nested.brushset',
			bytes: zip([{ name: 'more.zip', data: enc('PK') }]),
			why: 'an archive inside the archive',
			stop: 'intake'
		},
		{
			name: 'tool.bundle',
			bytes: zip([{ name: 'run.exe', data: exe }]),
			why: 'a program inside a Krita bundle',
			stop: 'intake'
		},
		{
			name: 'twice.brushset',
			bytes: zip([
				{ name: 'a.png', data: png(2, 2) },
				{ name: 'a.png', data: png(2, 2) }
			]),
			why: 'the same name twice',
			stop: 'intake'
		},
		{
			name: 'liar.brushset',
			bytes: zip([{ name: 'Shape.png', localName: 'Other.png', data: png(2, 2) }]),
			why: 'records that disagree',
			stop: 'intake'
		},
		// ── broken brushes the gate lets in, the converter must refuse ─────────────────
		{
			name: 'cut.abr',
			bytes: cat([0, 2, 0, 1], [0, 2], be32(400), new Uint8Array(20)),
			why: 'a cut-short .abr',
			stop: 'converter'
		},
		{
			name: 'bounds.abr',
			bytes: cat(
				[0, 2, 0, 1],
				[0, 2],
				be32(60),
				be32(0),
				[0, 25],
				be32(0),
				[1],
				new Uint8Array(8),
				be32(0x7fffffff),
				be32(0x80000000),
				be32(0x7fffffff),
				be32(0x80000000),
				[0, 8],
				[0],
				new Uint8Array(8)
			),
			why: 'an .abr with wild tip bounds',
			stop: 'converter'
		},
		{
			name: 'claim.png',
			bytes: (() => {
				const p = png(1, 1);
				p.set(be32(60_000), 16);
				p.set(be32(60_000), 20);
				return p;
			})(),
			why: 'a tiny picture claiming 60 000 × 60 000',
			stop: 'converter'
		},
		{
			name: 'junk.png',
			bytes: (() => {
				const p = png(4, 4);
				const at = Buffer.from(p).indexOf('IDAT') + 4;
				p.set(enc('zzzzzz'), at);
				return p;
			})(),
			why: 'a picture with junk pixels',
			stop: 'converter'
		},
		{
			name: 'nothing.brushset',
			bytes: zip([{ name: 'brushset.plist', data: enc('<plist/>') }]),
			why: 'an archive with no brushes',
			stop: 'converter'
		},
		{
			name: 'badpic.brushset',
			bytes: zip([
				{ name: 'A/Shape.png', data: png(4, 4) },
				{ name: 'A/QuickLook/Thumbnail.png', data: enc('\x89PNG broken') }
			]),
			why: 'an unreadable picture inside',
			stop: 'converter'
		},
		{
			name: 'Visit brushes.com.myb',
			bytes: MYB,
			why: 'a brush name hiding a link',
			stop: 'converter'
		},
		// ── viruses and known abuse (stand-ins only) ──────────────────────────────────
		{
			name: 'eicar.brushset',
			bytes: zip([{ name: 'Shape.png', data: enc(EICAR) }]),
			why: 'the EICAR test virus inside a brush set',
			stop: 'virus'
		},
		{
			name: 'notes.png',
			bytes: enc(KNOWN_MARKER),
			why: 'a known-abuse file (the harmless marker)',
			stop: 'known'
		},
		{
			name: 'pack.brushset',
			bytes: zip([{ name: 'secret.txt', data: enc(KNOWN_MARKER) }]),
			why: 'a known-abuse file inside an archive the gate refuses',
			stop: 'known'
		}
	];
}
