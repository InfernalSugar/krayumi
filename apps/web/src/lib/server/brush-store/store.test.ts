import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { openDb, type DB } from '../db';
import { FsObjectStore, R2ObjectStore, checkKey, storesFromEnv } from './objects';
import { BrushStore, UploadsPausedError, blobKey, type PackFile } from './store';

const DAY = 24 * 60 * 60 * 1000;
const dirs: string[] = [];
afterEach(() => {
	for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

function setup(guard: ConstructorParameters<typeof BrushStore>[5] = {}) {
	const dir = mkdtempSync(join(tmpdir(), 'brush-store-'));
	dirs.push(dir);
	const db: DB = openDb(':memory:');
	for (const u of ['ann', 'bob'])
		db.prepare('INSERT INTO users (id, email, created_at) VALUES (?, ?, 0)').run(u, `${u}@x.test`);
	const quarantine = new FsObjectStore(join(dir, 'q'));
	const published = new FsObjectStore(join(dir, 'p'));
	return {
		db,
		quarantine,
		published,
		store: new BrushStore(
			db,
			quarantine,
			published,
			'https://cdn.test/',
			new FsObjectStore(join(dir, 'e')),
			guard
		)
	};
}

const bytes = (s: string) => new TextEncoder().encode(s);
const files = (tag: string): PackFile[] => [
	{ path: 'soft.myb', kind: 'myb', bytes: bytes(`{"settings":"${tag}"}`) },
	{ path: 'soft.png', kind: 'png', bytes: bytes('shared-tip-picture') }
];

describe('quarantine', () => {
	it('keeps an upload privately, and refusing it deletes the file', async () => {
		const { store, db } = setup();
		const id = await store.quarantineUpload('ann', 'pack.brushset', bytes('zip'));
		expect(await store.readQuarantined(id)).toEqual(bytes('zip'));
		expect(store.totalBytes()).toBe(3);
		await store.refuseUpload(id);
		expect(await store.readQuarantined(id)).toBeNull();
		expect(db.prepare('SELECT status FROM brush_uploads WHERE id = ?').get(id)).toEqual({
			status: 'refused'
		});
	});
	it('drops uploads still waiting after 7 days', async () => {
		const { store } = setup();
		const now = Date.now();
		const old = await store.quarantineUpload('ann', 'a.abr', bytes('a'), now - 8 * DAY);
		const fresh = await store.quarantineUpload('ann', 'b.abr', bytes('b'), now - DAY);
		const r = await store.sweep(now);
		expect(r.expired).toBe(1);
		expect(await store.readQuarantined(old)).toBeNull();
		expect(await store.readQuarantined(fresh)).not.toBeNull();
	});
});

describe('the pause switch', () => {
	it('stops new uploads and opens again', async () => {
		const { store } = setup();
		store.setPaused(true, 'checking a flood');
		await expect(store.quarantineUpload('ann', 'x.abr', bytes('x'))).rejects.toThrow(
			UploadsPausedError
		);
		expect(store.pausedReason()).toBe('checking a flood');
		store.setPaused(false);
		expect(store.pausedReason()).toBeNull();
		await expect(store.quarantineUpload('ann', 'x.abr', bytes('x'))).resolves.toBeTypeOf('string');
	});
	it('can be forced from the environment', () => {
		expect(setup({ forcePaused: true }).store.pausedReason()).toMatch(/server settings/);
	});
	it('pauses by itself when storage is full', async () => {
		const { store } = setup({ maxBytes: 10 });
		await store.quarantineUpload('ann', 'big.abr', bytes('0123456789'));
		expect(store.pausedReason()).toBe('storage is full');
	});
});

describe('published packs', () => {
	it('stores each file once by its hash, with fixed types, and counts usage per account', async () => {
		const { store, published, db } = setup();
		const up = await store.quarantineUpload('ann', 'soft.brushset', bytes('original'));
		const a = await store.publishPack({
			ownerId: 'ann',
			name: 'Soft',
			licence: 'commercial',
			brushes: 1,
			files: files('a'),
			uploadId: up
		});
		await store.publishPack({
			ownerId: 'bob',
			name: 'Soft too',
			licence: 'cc0',
			brushes: 1,
			files: files('b')
		});
		// the shared tip picture is stored once: 3 files for 4 names
		expect((db.prepare('SELECT COUNT(*) AS n FROM brush_blobs').get() as { n: number }).n).toBe(3);
		// the original upload is gone from quarantine
		expect(await store.readQuarantined(up)).toBeNull();
		const list = store.packFiles(a);
		expect(list.map((f) => f.path)).toEqual(['soft.myb', 'soft.png']);
		expect(list[1].url).toMatch(/^https:\/\/cdn\.test\/blobs\/[0-9a-f]{2}\/[0-9a-f]{64}\.png$/);
		const key = list[1].url.replace('https://cdn.test/', '');
		expect(await published.get(key)).toEqual(bytes('shared-tip-picture'));
		const u = store.usage('ann');
		expect(u).toEqual({
			packs: 1,
			brushes: 1,
			bytes: files('a').reduce((n, f) => n + f.bytes.length, 0)
		});
	});
	it('deleting a pack frees only the files nobody else uses', async () => {
		const { store, published } = setup();
		const a = await store.publishPack({
			ownerId: 'ann',
			name: 'A',
			licence: 'personal',
			brushes: 1,
			files: files('a')
		});
		const b = await store.publishPack({
			ownerId: 'bob',
			name: 'B',
			licence: 'personal',
			brushes: 1,
			files: files('b')
		});
		const aFiles = store.packFiles(a).map((f) => f.url.replace('https://cdn.test/', ''));
		expect(store.deletePack(a)).toBe(true);
		const r = await store.sweep();
		expect(r.orphans).toBe(1);
		expect(await published.get(aFiles[0])).toBeNull(); // ann's settings file
		expect(await published.get(aFiles[1])).not.toBeNull(); // the picture bob still uses
		expect(store.packFiles(b)).toHaveLength(2);
	});
	it('keeps stroke pictures beside a pack, outside its files and its bytes (#757)', async () => {
		const { store, published, db } = setup();
		const a = await store.publishPack({
			ownerId: 'ann',
			name: 'A',
			licence: 'personal',
			brushes: 3,
			files: files('a'),
			previews: [bytes('stroke-0'), null, bytes('stroke-2')]
		});
		const previews = store.packPreviews(a);
		expect([...previews.keys()]).toEqual([0, 2]);
		expect(previews.get(0)).toMatch(/^https:\/\/cdn\.test\/blobs\/.+\.png$/);
		// (not the pack's files, not counted against the creator)
		expect(store.packFiles(a)).toHaveLength(2);
		expect(store.usage('ann').bytes).toBe(files('a').reduce((n, f) => n + f.bytes.length, 0));
		const key = previews.get(0)!.replace('https://cdn.test/', '');
		expect(await published.get(key)).toEqual(bytes('stroke-0'));
		await store.sweep();
		expect(await published.get(key)).not.toBeNull();
		store.deletePack(a);
		await store.sweep();
		expect(await published.get(key)).toBeNull();
		expect(db.prepare('SELECT COUNT(*) AS n FROM brush_pack_previews').get()).toEqual({ n: 0 });
	});
	it("a deleted account's packs go too", async () => {
		const { store, db } = setup();
		await store.publishPack({
			ownerId: 'ann',
			name: 'A',
			licence: 'personal',
			brushes: 1,
			files: files('a')
		});
		db.prepare("DELETE FROM users WHERE id = 'ann'").run();
		expect((await store.sweep()).orphans).toBe(2);
		expect(store.totalBytes()).toBe(0);
	});
	it('refuses odd file names and kinds', async () => {
		const { store } = setup();
		const bad = (path: string, kind = 'png') =>
			store.publishPack({
				ownerId: 'ann',
				name: 'x',
				licence: 'cc0',
				brushes: 1,
				files: [{ path, kind: kind as 'png', bytes: bytes('x') }]
			});
		expect(() => bad('../evil.png')).toThrow(/bad file name/);
		expect(() => bad('Evil.png')).toThrow(/bad file name/);
		expect(() => bad('page.html', 'html')).toThrow(/bad file kind/);
	});
});

describe('the storage alarm', () => {
	it('tells the owner once, and again only after dropping back under 90%', async () => {
		const notify = vi.fn(async () => undefined);
		const { store } = setup({ alertBytes: 20, notify });
		const p = await store.publishPack({
			ownerId: 'ann',
			name: 'A',
			licence: 'cc0',
			brushes: 1,
			files: files('a')
		});
		expect((await store.sweep()).alarm).toBe(true);
		expect((await store.sweep()).alarm).toBe(false);
		expect(notify).toHaveBeenCalledTimes(1);
		expect(notify.mock.calls[0]).toEqual([expect.stringMatching(/passed 0 MB/)]);
		store.deletePack(p);
		await store.sweep();
		await store.publishPack({
			ownerId: 'ann',
			name: 'A',
			licence: 'cc0',
			brushes: 1,
			files: files('c')
		});
		await store.sweep();
		expect(notify).toHaveBeenCalledTimes(2);
	});
});

describe('object stores', () => {
	it('refuse keys that could leave the bucket', async () => {
		for (const k of ['../x', '/abs', 'a//b', 'A.png', 'blobs/../../etc'])
			expect(() => checkKey(k)).toThrow();
		expect(checkKey(blobKey('ab'.repeat(32), 'png'))).toMatch(/^blobs\/ab\//);
	});
	it('R2: signed S3 requests to the bucket, with the fixed headers', async () => {
		const seen: Request[] = [];
		const fetcher = vi.fn(async (req: Request) => {
			seen.push(req);
			return new Response(req.method === 'GET' ? 'data' : null, {
				status: req.method === 'GET' ? 200 : 200
			});
		});
		const r2 = new R2ObjectStore(
			{
				accountId: 'a'.repeat(32),
				accessKeyId: 'key',
				secretAccessKey: 'secret',
				bucket: 'krayumi-brushes'
			},
			fetcher as unknown as typeof fetch
		);
		await r2.put('blobs/ab/x.png', bytes('png'), {
			contentType: 'image/png',
			cacheControl: 'public, max-age=1',
			contentDisposition: 'attachment'
		});
		expect(await r2.get('blobs/ab/x.png')).toEqual(bytes('data'));
		await r2.delete('blobs/ab/x.png');
		expect(seen.map((r) => r.method)).toEqual(['PUT', 'GET', 'DELETE']);
		expect(seen[0].url).toBe(
			`https://${'a'.repeat(32)}.r2.cloudflarestorage.com/krayumi-brushes/blobs/ab/x.png`
		);
		expect(seen[0].headers.get('authorization')).toMatch(/^AWS4-HMAC-SHA256 Credential=key\//);
		expect(seen[0].headers.get('content-type')).toBe('image/png');
		expect(seen[0].headers.get('content-disposition')).toBe('attachment');
	});
	it('R2: a missing object is null, an error throws', async () => {
		const r2 = (status: number) =>
			new R2ObjectStore(
				{
					accountId: 'b'.repeat(32),
					accessKeyId: 'k',
					secretAccessKey: 's',
					bucket: 'krayumi-brushes'
				},
				(async () => new Response(null, { status })) as unknown as typeof fetch
			);
		expect(await r2(404).get('x')).toBeNull();
		await expect(r2(500).get('x')).rejects.toThrow(/500/);
		await expect(r2(403).put('x', bytes('x'), { contentType: 'image/png' })).rejects.toThrow(/403/);
	});
	it('uses R2 only when all its keys are set', () => {
		expect(storesFromEnv({ BRUSH_STORE_DIR: '/tmp/x' }).published.name).toBe('fs:/tmp/x/published');
		const r2 = storesFromEnv({
			R2_ACCOUNT_ID: 'c'.repeat(32),
			R2_ACCESS_KEY_ID: 'k',
			R2_SECRET_ACCESS_KEY: 's'
		});
		expect([r2.quarantine.name, r2.published.name]).toEqual([
			'r2:krayumi-brush-quarantine',
			'r2:krayumi-brushes'
		]);
	});
});
