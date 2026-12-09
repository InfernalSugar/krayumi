import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { openDb, type DB } from './db';
import { FsObjectStore } from './brush-store/objects';
import { BrushStore } from './brush-store/store';
import { addStrike } from './takedown';
import {
	appTokenUser,
	appTokens,
	approveLink,
	cleanAppName,
	isFavourite,
	library,
	pendingLink,
	pollLink,
	revokeAppToken,
	setFavourite,
	startLink
} from './brush-library';

const dirs: string[] = [];
afterEach(() => {
	for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

function setup() {
	const dir = mkdtempSync(join(tmpdir(), 'library-'));
	dirs.push(dir);
	const db: DB = openDb(':memory:');
	for (const u of ['ann', 'bob'])
		db.prepare('INSERT INTO users (id, email, name, created_at) VALUES (?, ?, ?, 0)').run(
			u,
			`${u}@x.test`,
			u.toUpperCase()
		);
	const store = new BrushStore(
		db,
		new FsObjectStore(join(dir, 'q')),
		new FsObjectStore(join(dir, 'p')),
		'https://brushes.test',
		new FsObjectStore(join(dir, 'e'))
	);
	return { db, store };
}
const bytes = (s: string) => new TextEncoder().encode(s);
async function publish(store: BrushStore, owner: string, name: string) {
	return store.publishPack({
		ownerId: owner,
		name,
		licence: 'cc0',
		brushes: 1,
		files: [
			{ path: 'pack.json', kind: 'json', bytes: bytes(`{"krayumiPack":1,"n":"${name}"}`) },
			{ path: 'brush-01.myb', kind: 'myb', bytes: bytes(`{"settings":{"n":"${name}"}}`) }
		]
	});
}

describe('favourites and the library', () => {
	it('lists my packs (hidden ones too) and live favourites, with their files to fetch', async () => {
		const { db, store } = setup();
		const mine = await publish(store, 'ann', 'Mine');
		const hidden = await publish(store, 'ann', 'Mine, hidden');
		db.prepare("UPDATE brush_packs SET status = 'hidden' WHERE id = ?").run(hidden);
		const theirs = await publish(store, 'bob', 'Theirs');
		const gone = await publish(store, 'bob', 'Gone');
		expect(setFavourite(db, 'ann', theirs, true)).toBe(true);
		expect(setFavourite(db, 'ann', gone, true)).toBe(true);
		expect(isFavourite(db, 'ann', theirs)).toBe(true);
		store.deletePack(gone); // removed by its creator: drops out of every library
		const lib = library(db, store, 'ann');
		expect(lib.published.map((p) => p.name).sort()).toEqual(['Mine', 'Mine, hidden']);
		expect(lib.favourites.map((p) => p.id)).toEqual([theirs]);
		const f = lib.favourites[0];
		expect(f).toMatchObject({ creator: 'BOB', licence: 'cc0', brushes: 1, status: 'live' });
		expect(f.files.map((x) => x.path)).toEqual(['brush-01.myb', 'pack.json']);
		for (const x of f.files) {
			expect(x.sha256).toMatch(/^[0-9a-f]{64}$/);
			expect(x.url).toBe(
				`https://brushes.test/blobs/${x.sha256.slice(0, 2)}/${x.sha256}.${x.path.split('.').pop()}`
			);
		}
		expect(lib.published.find((p) => p.id === mine)?.files).toHaveLength(2);
	});
	it('a hidden pack can’t be favourited; un-favouriting works', async () => {
		const { db, store } = setup();
		const p = await publish(store, 'bob', 'P');
		db.prepare("UPDATE brush_packs SET status = 'hidden' WHERE id = ?").run(p);
		expect(setFavourite(db, 'ann', p, true)).toBe(false);
		db.prepare("UPDATE brush_packs SET status = 'live' WHERE id = ?").run(p);
		setFavourite(db, 'ann', p, true);
		expect(setFavourite(db, 'ann', p, false)).toBe(false);
		expect(library(db, store, 'ann').favourites).toEqual([]);
	});
});

describe('linking the app', () => {
	const T0 = Date.UTC(2026, 11, 10, 12);
	it('code → approved by the signed-in person → a token, given once', () => {
		const { db } = setup();
		const l = startLink(db, '  Krayumi on\tAnn’s PC ', T0);
		expect(l.code).toMatch(/^[A-HJ-NP-Z2-9]{4}-[A-HJ-NP-Z2-9]{4}$/);
		expect(l.expiresIn).toBe(600);
		expect(pendingLink(db, l.code.toLowerCase(), T0)).toEqual({
			name: 'Krayumi on Ann’s PC',
			approved: false
		});
		expect(pollLink(db, l.poll, T0 + 1000)).toEqual({ state: 'pending' });
		expect(approveLink(db, l.code, 'ann', T0 + 2000)).toBe(true);
		expect(approveLink(db, l.code, 'bob', T0 + 2000)).toBe(false); // once
		const got = pollLink(db, l.poll, T0 + 3000);
		expect(got.state).toBe('linked');
		if (got.state !== 'linked') return;
		expect(pollLink(db, l.poll, T0 + 4000)).toEqual({ state: 'expired' }); // given once
		expect(appTokenUser(db, `Bearer ${got.token}`, T0 + 5000)).toBe('ann');
		expect(appTokens(db, 'ann')).toMatchObject([
			{ name: 'Krayumi on Ann’s PC', last_used_at: T0 + 5000 }
		]);
		// only its hash is kept
		expect(JSON.stringify(db.prepare('SELECT * FROM app_tokens').all())).not.toContain(got.token);
	});
	it('codes run out after 10 minutes; wrong tokens and secrets get nothing', () => {
		const { db } = setup();
		const l = startLink(db, 'x', T0);
		expect(pendingLink(db, l.code, T0 + 11 * 60_000)).toBeNull();
		expect(approveLink(db, l.code, 'ann', T0 + 11 * 60_000)).toBe(false);
		expect(pollLink(db, l.poll, T0 + 11 * 60_000)).toEqual({ state: 'expired' });
		expect(pollLink(db, 'not-the-secret-at-all-xxxx', T0)).toEqual({ state: 'expired' });
		expect(appTokenUser(db, 'Bearer nope-nope-nope-nope-nope')).toBeNull();
		expect(appTokenUser(db, null)).toBeNull();
		expect(appTokenUser(db, 'Basic abc')).toBeNull();
	});
	it('unlinking, and a closed account, end the token', () => {
		const { db } = setup();
		const link = () => {
			const l = startLink(db, 'x', T0);
			approveLink(db, l.code, 'ann', T0);
			const r = pollLink(db, l.poll, T0);
			if (r.state !== 'linked') throw new Error('not linked');
			return r.token;
		};
		const a = link();
		const id = appTokens(db, 'ann')[0].id;
		expect(revokeAppToken(db, 'bob', id)).toBe(false); // not theirs
		expect(revokeAppToken(db, 'ann', id)).toBe(true);
		expect(appTokenUser(db, `Bearer ${a}`)).toBeNull();
		const b = link();
		addStrike(db, 'ann', 'illegal', 'test');
		expect(appTokenUser(db, `Bearer ${b}`)).toBeNull();
	});
	it('app names are plain and short', () => {
		expect(cleanAppName('a\u0007b\n'.repeat(1) + 'x'.repeat(100)).length).toBe(60);
		expect(cleanAppName('   ')).toBe('Krayumi app');
	});
});
