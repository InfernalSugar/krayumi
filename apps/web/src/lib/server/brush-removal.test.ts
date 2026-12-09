import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { openDb, type DB } from './db';
import { FsObjectStore } from './brush-store/objects';
import { BrushStore, blobKey } from './brush-store/store';
import { library, setFavourite } from './brush-library';
import { takeDownPack } from './brush-publish';
import { REMOVAL_NOTE_DAYS, removeAllPacks, removePack, removedFor } from './brush-removal';

const dirs: string[] = [];
afterEach(() => {
	for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

function setup() {
	const dir = mkdtempSync(join(tmpdir(), 'removal-'));
	dirs.push(dir);
	const db: DB = openDb(':memory:');
	for (const u of ['ann', 'bob', 'cat'])
		db.prepare('INSERT INTO users (id, email, name, created_at) VALUES (?, ?, ?, 0)').run(
			u,
			`${u}@x.test`,
			u
		);
	const published = new FsObjectStore(join(dir, 'p'));
	const store = new BrushStore(
		db,
		new FsObjectStore(join(dir, 'q')),
		published,
		'/f',
		new FsObjectStore(join(dir, 'e'))
	);
	return { db, store, published };
}
const bytes = (s: string) => new TextEncoder().encode(s);
const pub = (store: BrushStore, owner: string, name: string, shared = 'same-picture') =>
	store.publishPack({
		ownerId: owner,
		name,
		licence: 'cc0',
		brushes: 1,
		files: [
			{ path: 'pack.json', kind: 'json', bytes: bytes(`{"n":"${name}"}`) },
			{ path: 'brush-01-tip.png', kind: 'png', bytes: bytes(shared) }
		]
	});
const settle = () => new Promise((r) => setTimeout(r, 50));

describe('removal', () => {
	it('a creator removes a pack: gone everywhere, and fans’ libraries say so', async () => {
		const { db, store, published } = setup();
		const p = await pub(store, 'ann', 'Inks', 'only-in-inks');
		setFavourite(db, 'bob', p, true);
		setFavourite(db, 'cat', p, true);
		const files = store.packFiles(p).map((f) => f.url.replace('/f/', ''));
		const at = Date.now();
		expect(removePack(db, store, p, 'creator', at)).toBe(true);
		await settle();
		expect(library(db, store, 'bob')).toMatchObject({
			favourites: [],
			removed: [{ id: p, name: 'Inks', removedBy: 'creator', removedAt: at }]
		});
		expect(removedFor(db, 'cat', at)).toHaveLength(1);
		expect(removedFor(db, 'ann', at)).toEqual([]); // it wasn't in her favourites
		// its files are gone from storage
		for (const k of files) expect(await published.get(k)).toBeNull();
		expect(removePack(db, store, p, 'creator')).toBe(false);
	});
	it('a file another pack shares stays', async () => {
		const { db, store, published } = setup();
		const a = await pub(store, 'ann', 'A');
		const b = await pub(store, 'bob', 'B');
		const shared = store
			.packFiles(b)
			.find((f) => f.path === 'brush-01-tip.png')!
			.url.replace('/f/', '');
		removePack(db, store, a, 'creator');
		await settle();
		expect(await published.get(shared)).not.toBeNull();
	});
	it('a takedown is noted as Krayumi’s', async () => {
		const { db, store } = setup();
		const p = await pub(store, 'ann', 'Stolen');
		setFavourite(db, 'bob', p, true);
		takeDownPack(db, store, p, 'stolen');
		expect(removedFor(db, 'bob')).toMatchObject([{ id: p, removedBy: 'krayumi' }]);
	});
	it('deleting an account removes all its packs first', async () => {
		const { db, store } = setup();
		const p1 = await pub(store, 'ann', 'One');
		await pub(store, 'ann', 'Two');
		setFavourite(db, 'bob', p1, true);
		expect(removeAllPacks(db, store, 'ann')).toBe(2);
		db.prepare("DELETE FROM users WHERE id = 'ann'").run();
		expect(removedFor(db, 'bob')).toMatchObject([{ id: p1, removedBy: 'creator' }]);
		expect((db.prepare('SELECT COUNT(*) AS n FROM brush_packs').get() as { n: number }).n).toBe(0);
	});
	it('notes are kept for a while, then dropped', async () => {
		const { db, store } = setup();
		const p = await pub(store, 'ann', 'Old');
		setFavourite(db, 'bob', p, true);
		removePack(db, store, p, 'creator', 0);
		expect(removedFor(db, 'bob', REMOVAL_NOTE_DAYS * 86_400_000 - 1)).toHaveLength(1);
		expect(removedFor(db, 'bob', REMOVAL_NOTE_DAYS * 86_400_000 + 1)).toEqual([]);
	});
	it('blob keys are what the store serves', () => {
		expect(blobKey('ab'.repeat(32), 'png')).toBe(`blobs/ab/${'ab'.repeat(32)}.png`);
	});
});
