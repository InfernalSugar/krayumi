import { mkdtempSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it, vi } from 'vitest';
import { openDb } from './db';
import { FsObjectStore } from './brush-store/objects';
import { standingOf } from './takedown';
import { mayUpload } from '../community/brush-rules';
import {
	hashesOf,
	holdUpload,
	isClosed,
	knownMatch,
	loadHashList,
	openCase,
	parseHashList
} from './csam';

/** A harmless stand-in for a known file: tests never use real material. */
const MARKER = new TextEncoder().encode('KRAYUMI SAFETY PIPELINE TEST FILE - NOT ABUSE MATERIAL\n');

describe('hash lists', () => {
	it('reads MD5, SHA-1 and SHA-256 in any case, skipping comments and junk', () => {
		const h = hashesOf(MARKER);
		const list = parseHashList(
			`# a comment\n${h.md5.toUpperCase()}\n  ${h.sha1}  # trailing\nnot-a-hash\n${'a'.repeat(63)}\n${h.sha256}\n`
		);
		expect([...list]).toEqual([h.md5, h.sha1, h.sha256]);
	});
	it('matches on any of a file’s hashes, among many files', () => {
		const h = hashesOf(MARKER);
		const other = hashesOf(new TextEncoder().encode('fine'));
		expect(knownMatch(new Set([h.sha1]), [other, h])).toBe(h.sha1);
		expect(knownMatch(new Set([h.sha1]), [other])).toBeNull();
	});
	it('loads a list file, sees changes, and is null without one (uploads fail closed)', () => {
		const dir = mkdtempSync(join(tmpdir(), 'hashes-'));
		const p = join(dir, 'list.txt');
		expect(loadHashList(undefined)).toBeNull();
		expect(loadHashList(p)).toBeNull();
		writeFileSync(p, hashesOf(MARKER).md5);
		expect(loadHashList(p)?.size).toBe(1);
		writeFileSync(p, `${hashesOf(MARKER).md5}\n${hashesOf(MARKER).sha1}`);
		utimesSync(p, new Date(), new Date(Date.now() + 5000));
		expect(loadHashList(p)?.size).toBe(2);
		rmSync(dir, { recursive: true });
	});
});

describe('a case: block → close → preserve → record → tell', () => {
	function setup() {
		const db = openDb(':memory:');
		db.prepare("INSERT INTO users (id, email, created_at) VALUES ('u', 'u@x.test', 0)").run();
		db.prepare(
			"INSERT INTO sessions (id, user_id, expires_at) VALUES ('s1', 'u', 9999999999999)"
		).run();
		const dir = mkdtempSync(join(tmpdir(), 'evidence-'));
		return { db, evidence: new FsObjectStore(dir), dir };
	}

	it('closes the account, keeps the upload untouched and records what a report needs', async () => {
		const { db, evidence, dir } = setup();
		const notify = vi.fn(async () => undefined);
		const id = await openCase(
			db,
			evidence,
			{
				userId: 'u',
				email: 'u@x.test',
				ip: '203.0.113.7',
				filename: 'pack.brushset',
				bytes: MARKER,
				matched: hashesOf(MARKER).sha256
			},
			notify,
			1234
		);
		// closed: no uploads, every session ended
		expect(isClosed(db, 'u')).toBe(true);
		expect(standingOf(db, 'u')).toEqual({ state: 'closed' });
		expect(mayUpload(standingOf(db, 'u'))).toBe(false);
		expect(db.prepare("SELECT COUNT(*) AS n FROM sessions WHERE user_id = 'u'").get()).toEqual({
			n: 0
		});
		// preserved exactly
		expect(await evidence.get(`cases/${id}/upload`)).toEqual(MARKER);
		// recorded
		expect(db.prepare('SELECT * FROM csam_cases WHERE id = ?').get(id)).toMatchObject({
			user_id: 'u',
			user_email: 'u@x.test',
			ip: '203.0.113.7',
			filename: 'pack.brushset',
			bytes: MARKER.length,
			matched: hashesOf(MARKER).sha256,
			evidence_key: `cases/${id}/upload`,
			created_at: 1234,
			reported_at: null
		});
		// told, with the case id and nothing else of the upload
		expect(notify).toHaveBeenCalledTimes(1);
		const text = (notify.mock.calls[0] as unknown as [string])[0];
		expect(text).toContain(id);
		expect(text).not.toContain('pack.brushset');
		expect(text).not.toContain('u@x.test');
		rmSync(dir, { recursive: true });
	});

	it('the case outlives the account', async () => {
		const { db, evidence, dir } = setup();
		const id = await openCase(db, evidence, {
			userId: 'u',
			email: 'u@x.test',
			ip: '::1',
			filename: 'x',
			bytes: MARKER,
			matched: 'm'
		});
		db.prepare("DELETE FROM users WHERE id = 'u'").run();
		expect(db.prepare('SELECT user_id, user_email FROM csam_cases WHERE id = ?').get(id)).toEqual({
			user_id: null,
			user_email: 'u@x.test'
		});
		rmSync(dir, { recursive: true });
	});

	it('still closes the account when the evidence can’t be stored', async () => {
		const { db, dir } = setup();
		const broken = {
			name: 'broken',
			put: async () => {
				throw new Error('disk full');
			},
			get: async () => null,
			delete: async () => undefined
		};
		const id = await openCase(db, broken, {
			userId: 'u',
			email: '',
			ip: '::1',
			filename: 'x',
			bytes: MARKER,
			matched: 'm'
		});
		expect(isClosed(db, 'u')).toBe(true);
		expect(db.prepare('SELECT evidence_key FROM csam_cases WHERE id = ?').get(id)).toEqual({
			evidence_key: ''
		});
		rmSync(dir, { recursive: true });
	});
});

describe('holds', () => {
	it('keeps an upload back for review, and goes with it', () => {
		const db = openDb(':memory:');
		db.prepare("INSERT INTO users (id, email, created_at) VALUES ('u', 'u@x.test', 0)").run();
		db.prepare(
			"INSERT INTO brush_uploads (id, user_id, filename, bytes, status, created_at) VALUES ('up', 'u', 'x', 1, 'quarantined', 0)"
		).run();
		holdUpload(db, 'up', 'nsfw guard', 5);
		expect(db.prepare('SELECT * FROM brush_holds').all()).toEqual([
			{ upload_id: 'up', reason: 'nsfw guard', created_at: 5 }
		]);
		db.prepare("DELETE FROM brush_uploads WHERE id = 'up'").run();
		expect(db.prepare('SELECT COUNT(*) AS n FROM brush_holds').get()).toEqual({ n: 0 });
	});
});
