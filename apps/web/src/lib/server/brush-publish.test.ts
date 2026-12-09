import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { generateKeyPairSync } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { openDb, type DB } from './db';
import { FsObjectStore } from './brush-store/objects';
import { BrushStore } from './brush-store/store';
import { converterPath } from './brush-convert';
import { holdUpload } from './csam';
import { standingOf } from './takedown';
import { listing, verifyListing, siteSigner } from './pack-sign';
import {
	cleanDetails,
	livePacks,
	packPage,
	publishUpload,
	refuseUpload,
	reportPack,
	restorePack,
	reviewQueue,
	submitDetails,
	takeDownPack,
	type PackDetails
} from './brush-publish';

const bin = converterPath();

// a throwaway signing key: nothing is published without one (S21-T12)
beforeAll(() => {
	const dir = mkdtempSync(join(tmpdir(), 'sign-'));
	const file = join(dir, 'key.pem');
	writeFileSync(
		file,
		generateKeyPairSync('ed25519').privateKey.export({ format: 'pem', type: 'pkcs8' }) as string
	);
	process.env.BRUSH_SIGNING_KEY_FILE = file;
});
const MYB = new TextEncoder().encode(
	'{"version":3,"settings":{"opaque":{"base_value":0.9,"inputs":{}}}}'
);
const DETAILS: PackDetails = {
	name: 'Soft inks',
	description: 'Good inks',
	tags: ['ink'],
	licence: 'cc0'
};
const dirs: string[] = [];
afterEach(() => {
	for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

function setup() {
	const dir = mkdtempSync(join(tmpdir(), 'publish-'));
	dirs.push(dir);
	const db: DB = openDb(':memory:');
	for (const u of ['ann', 'bob', 'cat', 'dan'])
		db.prepare('INSERT INTO users (id, email, name, created_at) VALUES (?, ?, ?, 0)').run(
			u,
			`${u}@x.test`,
			u.toUpperCase()
		);
	const store = new BrushStore(
		db,
		new FsObjectStore(join(dir, 'q')),
		new FsObjectStore(join(dir, 'p')),
		'/brush-files',
		new FsObjectStore(join(dir, 'e'))
	);
	return { db, store };
}

describe('cleanDetails', () => {
	it('tidies and checks a pack’s details', () => {
		expect(
			cleanDetails({ name: '  Soft   inks ', description: 'x', tags: 'Ink, ink ,', licence: 'cc0' })
		).toEqual({
			ok: true,
			details: { name: 'Soft inks', description: 'x', tags: ['ink'], licence: 'cc0' }
		});
	});
	it.each([
		[{ name: '', licence: 'cc0' }, /can't be empty/],
		[{ name: 'Visit inks.com', licence: 'cc0' }, /Links/],
		[{ name: 'x', description: 'S3XY', licence: 'cc0' }, /community rules/],
		[{ name: 'x', tags: 'ok, bad!', licence: 'cc0' }, /Tags/],
		[{ name: 'x', licence: 'mit' }, /licence/]
	])('refuses %o', (raw, why) => {
		const c = cleanDetails(raw);
		expect(c.ok).toBe(false);
		if (!c.ok) expect(c.message).toMatch(why);
	});
});

describe.runIf(bin)('publishing', () => {
	async function uploaded(store: BrushStore, user: string, name = 'Soft.myb') {
		return store.quarantineUpload(user, name, MYB);
	}

	it('a new account’s first 3 packs wait for review; the 4th is published at once', async () => {
		const { db, store } = setup();
		for (let i = 0; i < 3; i++) {
			const id = await uploaded(store, 'ann');
			const r = await submitDetails(db, store, bin!, 'ann', id, DETAILS, 'free');
			expect(r).toEqual({ status: 'review', reason: 'first uploads' });
			expect(await publishUpload(db, store, bin!, id, 'free')).toMatchObject({
				status: 'published'
			});
		}
		const id = await uploaded(store, 'ann');
		const r = await submitDetails(db, store, bin!, 'ann', id, DETAILS, 'free');
		expect(r.status).toBe('published');
		if (r.status !== 'published') return;
		const page = packPage(db, r.packId, null)!;
		expect(page).toMatchObject({
			name: 'Soft inks',
			description: 'Good inks',
			tags: ['ink'],
			creator: 'ANN'
		});
		// the original is gone from quarantine; the pack's own manifest is there
		expect(await store.readQuarantined(id)).toBeNull();
		const manifest = JSON.parse(
			new TextDecoder().decode((await store.readPackFile(r.packId, 'pack.json'))!)
		);
		expect(manifest.brushes[0]).toMatchObject({ name: 'Soft', myb: 'brush-01.myb' });
		expect(livePacks(db).length).toBe(4);
		// signed over its listing, with the site's key
		const row = db
			.prepare('SELECT signature, key_id FROM brush_packs WHERE id = ?')
			.get(r.packId) as { signature: string; key_id: string };
		const files = db
			.prepare(
				'SELECT f.path, b.hash AS sha256, b.bytes FROM brush_pack_files f JOIN brush_blobs b ON b.hash = f.hash WHERE f.pack_id = ?'
			)
			.all(r.packId) as { path: string; sha256: string; bytes: number }[];
		const signer = siteSigner()!;
		expect(row.key_id).toBe(signer.keyId);
		expect(verifyListing(listing(r.packId, files), row.signature, signer.publicKey)).toBe(true);
	});

	it('an upload the safety check flagged waits, whatever the account', async () => {
		const { db, store } = setup();
		const id = await uploaded(store, 'ann');
		holdUpload(db, id, 'nsfw guard');
		expect(await submitDetails(db, store, bin!, 'ann', id, DETAILS, 'free')).toEqual({
			status: 'review',
			reason: 'nsfw guard'
		});
		expect(reviewQueue(db).held).toMatchObject([
			{ id, reason: 'nsfw guard', email: 'ann@x.test', details: DETAILS }
		]);
	});

	it('only the uploader gives details, once', async () => {
		const { db, store } = setup();
		const id = await uploaded(store, 'ann');
		expect((await submitDetails(db, store, bin!, 'bob', id, DETAILS, 'free')).status).toBe(
			'refused'
		);
		await submitDetails(db, store, bin!, 'ann', id, DETAILS, 'free');
		expect((await submitDetails(db, store, bin!, 'ann', id, DETAILS, 'free')).status).toBe(
			'refused'
		);
	});

	it('refused in review: the file goes, and a strike when a rule was broken', async () => {
		const { db, store } = setup();
		const id = await uploaded(store, 'ann');
		await submitDetails(db, store, bin!, 'ann', id, DETAILS, 'free');
		await refuseUpload(db, store, id, 'severe', 'sexual');
		expect(await store.readQuarantined(id)).toBeNull();
		expect(reviewQueue(db).held).toEqual([]);
		expect(standingOf(db, 'ann')).toMatchObject({ state: 'paused', points: 2 });
	});

	it('reports: three hide a pack, child abuse hides it at once; restore and take down', async () => {
		const { db, store } = setup();
		const id = await uploaded(store, 'ann');
		await submitDetails(db, store, bin!, 'ann', id, DETAILS, 'free');
		const r = await publishUpload(db, store, bin!, id, 'free');
		if (r.status !== 'published') throw new Error('not published');
		const pack = r.packId;
		expect(reportPack(db, 'ann', pack, 'spam')).toBeNull(); // not your own
		expect(reportPack(db, 'bob', pack, 'spam')).toEqual({ hidden: false, urgent: false });
		expect(reportPack(db, 'bob', pack, 'spam')).toEqual({ hidden: false, urgent: false }); // once each
		expect(reportPack(db, 'cat', pack, 'stolen')).toEqual({ hidden: false, urgent: false });
		expect(reportPack(db, 'dan', pack, 'spam')).toEqual({ hidden: true, urgent: false });
		// hidden: gone for others, still there for its creator
		expect(packPage(db, pack, null)).toBeNull();
		expect(packPage(db, pack, 'bob')).toBeNull();
		expect(packPage(db, pack, 'ann')).toMatchObject({ status: 'hidden', mine: true });
		expect(livePacks(db)).toEqual([]);
		expect(reviewQueue(db).reported).toMatchObject([{ id: pack, reports: 3, status: 'hidden' }]);
		restorePack(db, pack);
		expect(packPage(db, pack, null)).not.toBeNull();
		expect(reviewQueue(db).reported).toEqual([]);
		expect(reportPack(db, 'bob', pack, 'csam')).toEqual({ hidden: true, urgent: true });
		expect(takeDownPack(db, store, pack, 'csam')).toBe(true);
		expect(packPage(db, pack, 'ann')).toBeNull();
		expect(standingOf(db, 'ann')).toEqual({ state: 'closed' });
	});
});
