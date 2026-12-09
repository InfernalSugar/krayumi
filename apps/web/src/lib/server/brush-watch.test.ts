import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { openDb, type DB } from './db';
import { FsObjectStore } from './brush-store/objects';
import { BrushStore } from './brush-store/store';
import { addStrike } from './takedown';
import { reportPack } from './brush-publish';
import { removePack } from './brush-removal';
import { checkSpikes, logAction, readLog, recordAttempt, volume } from './brush-watch';

const HOUR = 3600_000;
const NOW = Date.UTC(2026, 11, 10, 12, 30);
const dirs: string[] = [];
afterEach(() => {
	for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});

function setup() {
	const db: DB = openDb(':memory:');
	for (const u of ['ann', 'bob', 'cat', 'dan'])
		db.prepare('INSERT INTO users (id, email, created_at) VALUES (?, ?, 0)').run(u, `${u}@x.test`);
	const dir = mkdtempSync(join(tmpdir(), 'watch-'));
	dirs.push(dir);
	const store = new BrushStore(
		db,
		new FsObjectStore(join(dir, 'q')),
		new FsObjectStore(join(dir, 'p')),
		'/f',
		new FsObjectStore(join(dir, 'e'))
	);
	return { db, store };
}

describe('the moderation log', () => {
	it('keeps who, what, to what, when and why, newest first, a page at a time', () => {
		const { db } = setup();
		logAction(db, 'owner:me@x.test', 'takedown', 'pack:p1', 'stolen', 1);
		logAction(db, 'system', 'strike', 'user:ann', 'normal: x', 2);
		const log = readLog(db, 10);
		expect(log.map((l) => [l.actor, l.action, l.target, l.reason, l.at])).toEqual([
			['system', 'strike', 'user:ann', 'normal: x', 2],
			['owner:me@x.test', 'takedown', 'pack:p1', 'stolen', 1]
		]);
		expect(readLog(db, 10, log[0].id).map((l) => l.action)).toEqual(['takedown']);
	});
	it('strikes, hides by reports, creator removals and pauses log themselves', async () => {
		const { db, store } = setup();
		addStrike(db, 'ann', 'severe', 'nudity in a grain');
		const p = await store.publishPack({
			ownerId: 'ann',
			name: 'Inks',
			licence: 'cc0',
			brushes: 1,
			files: [{ path: 'pack.json', kind: 'json', bytes: new TextEncoder().encode('{}') }]
		});
		for (const u of ['bob', 'cat', 'dan']) reportPack(db, u, p, 'spam');
		removePack(db, store, p, 'creator');
		store.setPaused(true, 'checking a flood');
		const actions = readLog(db, 20).map((l) => `${l.actor} ${l.action} ${l.target}`);
		expect(actions).toEqual([
			'system pause site',
			`creator:ann remove pack:${p}`,
			`reports hide pack:${p}`,
			'system strike user:ann'
		]);
		// (the log outlives what it names)
		db.prepare("DELETE FROM users WHERE id = 'ann'").run();
		expect(readLog(db, 20)).toHaveLength(4);
	});
});

describe('volume and spikes', () => {
	it('counts tries and accepted uploads, and the busiest accounts', () => {
		const { db } = setup();
		for (let i = 0; i < 4; i++) recordAttempt(db, 'ann', NOW - 10 * 60_000);
		recordAttempt(db, 'bob', NOW - 5 * HOUR);
		recordAttempt(db, 'bob', NOW - 30 * HOUR);
		const v = volume(db, NOW);
		expect(v.hour.tries).toBe(4);
		expect(v.day.tries).toBe(5);
		expect(v.busiest).toEqual([
			{ user_id: 'ann', email: 'ann@x.test', tries: 4 },
			{ user_id: 'bob', email: 'bob@x.test', tries: 1 }
		]);
	});
	it('a burst from one account raises an alarm once an hour, logged and told', async () => {
		const { db } = setup();
		const notify = vi.fn(async () => undefined);
		const lines = { siteHour: 100, accountHour: 5 };
		for (let i = 0; i < 4; i++) recordAttempt(db, 'ann', NOW - i * 1000);
		expect(await checkSpikes(db, lines, notify, NOW)).toEqual([]);
		recordAttempt(db, 'ann', NOW);
		const told = await checkSpikes(db, lines, notify, NOW);
		expect(told).toEqual([
			'One account (ann@x.test) tried 5 brush uploads in the last hour (the alarm is at 5).'
		]);
		expect(notify).toHaveBeenCalledWith(`Brush uploads: ${told[0]}`);
		// not again within the hour
		recordAttempt(db, 'ann', NOW + 1000);
		expect(await checkSpikes(db, lines, notify, NOW + 1000)).toEqual([]);
		expect(readLog(db, 5)).toMatchObject([
			{ actor: 'system', action: 'alarm', target: 'user:ann' }
		]);
		// the next hour, still going: told again
		for (let i = 0; i < 5; i++) recordAttempt(db, 'ann', NOW + HOUR + i);
		expect(await checkSpikes(db, lines, notify, NOW + HOUR + 10)).toHaveLength(1);
	});
	it('the whole site’s spike, and old tries dropped', async () => {
		const { db } = setup();
		for (const u of ['ann', 'bob', 'cat']) recordAttempt(db, u, NOW);
		const told = await checkSpikes(db, { siteHour: 3, accountHour: 99 }, undefined, NOW);
		expect(told[0]).toMatch(/^3 brush upload tries in the last hour .* pause/);
		recordAttempt(db, 'dan', NOW - 15 * 24 * HOUR);
		await checkSpikes(db, { siteHour: 99, accountHour: 99 }, undefined, NOW);
		expect(volume(db, NOW).day.tries).toBe(3);
		expect((db.prepare('SELECT COUNT(*) AS n FROM brush_attempts').get() as { n: number }).n).toBe(
			3
		);
	});
});
