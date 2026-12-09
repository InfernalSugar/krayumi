import { describe, expect, it } from 'vitest';
import { openDb, type DB } from './db';
import { checkPackFits, checkRoom, quotaReport, quotaUse, type QuotaUse } from './brush-quota';

const HOUR = 3600_000;
const NOW = Date.UTC(2026, 11, 10, 12);

function setup(): DB {
	const db = openDb(':memory:');
	db.prepare("INSERT INTO users (id, email, created_at) VALUES ('u', 'u@x.test', 0)").run();
	db.prepare("INSERT INTO users (id, email, created_at) VALUES ('o', 'o@x.test', 0)").run();
	return db;
}
let n = 0;
const upload = (db: DB, status: string, at: number, packBytes = 1000, user = 'u') =>
	db
		.prepare(
			'INSERT INTO brush_uploads (id, user_id, filename, bytes, pack_bytes, status, created_at) VALUES (?, ?, ?, 1, ?, ?, ?)'
		)
		.run(`up${++n}`, user, 'x', packBytes, status, at);
const pack = (db: DB, bytes: number, user = 'u') =>
	db
		.prepare(
			"INSERT INTO brush_packs (id, owner_id, name, licence, brushes, bytes, created_at) VALUES (?, ?, 'p', 'cc0', 1, ?, 0)"
		)
		.run(`pk${++n}`, user, bytes);

describe('quotaUse', () => {
	it('counts published packs and uploads still being checked, not refused or expired ones', () => {
		const db = setup();
		pack(db, 2_000_000);
		pack(db, 3_000_000);
		upload(db, 'published', NOW - 2 * HOUR);
		upload(db, 'quarantined', NOW - HOUR, 500_000);
		upload(db, 'refused', NOW - HOUR, 9_000_000);
		upload(db, 'expired', NOW - 30 * HOUR, 9_000_000);
		pack(db, 7_000_000, 'o');
		expect(quotaUse(db, 'u', NOW)).toEqual({
			packs: 3,
			bytes: 5_500_000,
			today: 2,
			todayFreesAt: NOW - 2 * HOUR + 24 * HOUR
		});
	});
	it('a day is the last 24 hours', () => {
		const db = setup();
		upload(db, 'published', NOW - 25 * HOUR);
		upload(db, 'quarantined', NOW - 23 * HOUR);
		expect(quotaUse(db, 'u', NOW)).toMatchObject({ today: 1, todayFreesAt: NOW + HOUR });
	});
});

const use = (o: Partial<QuotaUse> = {}): QuotaUse => ({
	packs: 0,
	bytes: 0,
	today: 0,
	todayFreesAt: null,
	...o
});

describe('checkRoom', () => {
	it('room left: fine', () => {
		expect(checkRoom(use({ packs: 14, today: 2, bytes: 49_000_000 }), 'free')).toBeNull();
	});
	it('15 packs on a free account: says so, and how to make room', () => {
		const p = checkRoom(use({ packs: 15 }), 'free');
		expect(p?.code).toBe('quota-packs');
		expect(p?.message).toBe(
			'You have 15 packs, and a free account can have 15. Delete one to upload another.'
		);
	});
	it('3 new packs today: says when the next is possible', () => {
		const p = checkRoom(use({ today: 3, todayFreesAt: Date.UTC(2026, 11, 11, 9, 30) }), 'free');
		expect(p?.code).toBe('quota-daily');
		expect(p?.message).toContain('3 packs in the last 24 hours');
		expect(p?.message).toContain('2026-12-11 09:30 UTC');
	});
	it('space used up', () => {
		expect(checkRoom(use({ bytes: 50_000_000 }), 'free')?.code).toBe('quota-space');
	});
	it('a subscriber has more of everything', () => {
		expect(checkRoom(use({ packs: 249, today: 19, bytes: 999_000_000 }), 'subscriber')).toBeNull();
		expect(checkRoom(use({ packs: 250 }), 'subscriber')?.message).toContain(
			'a subscription can have 250'
		);
	});
	it('a subscription that ended: nothing is lost, but no new pack until back under the free limits', () => {
		const db = setup();
		for (let i = 0; i < 40; i++) pack(db, 1_000_000);
		const u = quotaUse(db, 'u', NOW);
		expect(checkRoom(u, 'subscriber')).toBeNull();
		expect(checkRoom(u, 'free')?.code).toBe('quota-packs');
		expect(quotaUse(db, 'u', NOW).packs).toBe(40);
	});
});

describe('checkPackFits', () => {
	it('brushes in a pack: 50 free, 100 subscriber', () => {
		expect(checkPackFits(use(), 'free', { brushes: 50, bytes: 1 })).toBeNull();
		const p = checkPackFits(use(), 'free', { brushes: 51, bytes: 1 });
		expect(p?.code).toBe('quota-brushes');
		expect(p?.message).toContain('more than 50 brushes');
		expect(checkPackFits(use(), 'subscriber', { brushes: 100, bytes: 1 })).toBeNull();
		expect(checkPackFits(use(), 'subscriber', { brushes: 101, bytes: 1 })?.code).toBe(
			'quota-brushes'
		);
	});
	it('the pack must fit the space left, and says how much is left', () => {
		expect(
			checkPackFits(use({ bytes: 45_000_000 }), 'free', { brushes: 1, bytes: 5_000_000 })
		).toBeNull();
		const p = checkPackFits(use({ bytes: 45_000_000 }), 'free', { brushes: 1, bytes: 5_000_001 });
		expect(p?.code).toBe('quota-space');
		expect(p?.message).toBe('This pack needs 5.0 MB, and you have 5.0 MB left of 50 MB.');
	});
});

describe('quotaReport', () => {
	it('used and limits, for the account page', () => {
		expect(quotaReport(use({ packs: 2, bytes: 3, today: 1 }), 'free')).toEqual({
			tier: 'free',
			packs: { used: 2, limit: 15 },
			bytes: { used: 3, limit: 50_000_000 },
			today: { used: 1, limit: 3 },
			brushesPerPack: 50
		});
	});
});
