import { describe, expect, it, vi } from 'vitest';
import { openDb } from './db';
import {
	addStrike,
	cleanTakedown,
	notifyTakedown,
	saveTakedown,
	standingOf,
	type TakedownRequest
} from './takedown';

const good: Record<string, string> = {
	name: 'Ann  Artist',
	email: ' Ann@Example.com ',
	role: 'owner',
	brush: 'https://krayumi.com/community/brushes/abc',
	original: 'https://shop.example/my-pack',
	details: 'My paid pack, uploaded by someone else.',
	good_faith: 'on',
	accurate: 'on',
	signature: 'ann artist'
};
const form = (over: Record<string, string | null> = {}) => {
	const f = new FormData();
	for (const [k, v] of Object.entries({ ...good, ...over })) if (v !== null) f.set(k, v);
	return f;
};

describe('cleanTakedown', () => {
	it('accepts a complete request and tidies it', () => {
		const c = cleanTakedown(form());
		expect(c).toEqual({
			ok: true,
			request: {
				name: 'Ann Artist',
				email: 'ann@example.com',
				role: 'owner',
				brush: good.brush,
				original: good.original,
				details: good.details,
				signature: 'ann artist'
			}
		});
	});
	it.each([
		[{ name: '' }, /full name/],
		[{ email: 'nope' }, /email/],
		[{ role: 'fan' }, /own the work/],
		[{ brush: '' }, /which brush/],
		[{ original: '' }, /original/],
		[{ good_faith: null }, /statements/],
		[{ accurate: null }, /statements/],
		[{ signature: 'Someone Else' }, /signature/]
	])('refuses %o', (over, message) => {
		const c = cleanTakedown(form(over));
		expect(c.ok).toBe(false);
		if (!c.ok) expect(c.message).toMatch(message);
	});
	it('caps long fields and strips control characters', () => {
		const c = cleanTakedown(form({ details: 'x\u0007'.repeat(10_000) }));
		expect(c.ok && c.request.details.length).toBe(4000);
		expect(c.ok && c.request.details.includes('\u0007')).toBe(false);
	});
});

describe('storage', () => {
	it('stores a request as open', () => {
		const db = openDb(':memory:');
		const c = cleanTakedown(form());
		const id = saveTakedown(db, (c as { request: TakedownRequest }).request, 5);
		expect(
			db.prepare('SELECT status, email, created_at FROM takedown_requests WHERE id = ?').get(id)
		).toEqual({ status: 'open', email: 'ann@example.com', created_at: 5 });
	});
	it('strikes decide the standing, and go with a deleted account', () => {
		const db = openDb(':memory:');
		db.prepare("INSERT INTO users (id, email, created_at) VALUES ('u', 'u@x.test', 0)").run();
		expect(standingOf(db, 'u', 1000)).toEqual({ state: 'ok', points: 0 });
		addStrike(db, 'u', 'severe', 'nudity in a grain', 1000);
		expect(standingOf(db, 'u', 2000)).toMatchObject({ state: 'paused', points: 2 });
		db.prepare("DELETE FROM users WHERE id = 'u'").run();
		expect(db.prepare('SELECT COUNT(*) AS n FROM brush_strikes').get()).toEqual({ n: 0 });
	});
});

describe('notifyTakedown', () => {
	it('sends only the id', async () => {
		const fetcher = vi.fn(async () => new Response('ok'));
		await notifyTakedown('https://notify.test/x', 'id-1', fetcher as unknown as typeof fetch);
		const body = JSON.parse(
			(fetcher.mock.calls[0] as unknown as [string, RequestInit])[1].body as string
		);
		expect(body).toMatchObject({ kind: 'takedown', id: 'id-1' });
		expect(JSON.stringify(body)).not.toMatch(/ann/i);
	});
	it('does nothing without a URL and never throws', async () => {
		await expect(notifyTakedown(undefined, 'x')).resolves.toBeUndefined();
		const broken = vi.fn(async () => {
			throw new Error('down');
		});
		await expect(
			notifyTakedown('https://n.test', 'x', broken as unknown as typeof fetch)
		).resolves.toBeUndefined();
	});
});
