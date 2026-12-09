import { mkdtempSync, readdirSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { openDb, type DB } from './db';
import { disable, enable, hotp, newSecret, startChallenge, stepAt, unbase32 } from './two-factor';
import {
	cancelEmailChange,
	followEmailLink,
	pendingEmailChange,
	requestEmailChange,
	sendVerification
} from './email-verify';
import {
	answerWithPasskey,
	challengeHasPasskeys,
	finishRegistration,
	listPasskeys,
	loginOptions,
	registrationOptions,
	removePasskey
} from './passkeys';

const RP = { id: 'krayumi.test', origin: 'https://krayumi.test' };

function setup(): DB {
	const db = openDb(':memory:');
	db.prepare(
		"INSERT INTO users (id, email, password_hash, created_at) VALUES ('ann', 'ann@x.test', 'h', 0)"
	).run();
	db.prepare(
		"INSERT INTO users (id, email, password_hash, created_at) VALUES ('bob', 'bob@x.test', 'h', 0)"
	).run();
	return db;
}
const addKey = (db: DB, id: string, user = 'ann') =>
	db
		.prepare(
			"INSERT INTO passkeys (id, user_id, public_key, name, created_at) VALUES (?, ?, x'00', 'Phone', 1)"
		)
		.run(id, user);

let out: string;
const mails = () =>
	readdirSync(out).map(
		(f) => JSON.parse(readFileSync(join(out, f), 'utf8')) as Record<string, string>
	);
const linkIn = (text: string) => /verify-email\?token=([A-Za-z0-9_-]+)/.exec(text)![1];
beforeEach(() => {
	out = mkdtempSync(join(tmpdir(), 'outbox-'));
	process.env.EMAIL_OUTBOX_DIR = out;
});
afterEach(() => {
	delete process.env.EMAIL_OUTBOX_DIR;
});

describe('changing the email', () => {
	it('changes only when the link sent to the new email is opened; the old one is told', async () => {
		const db = setup();
		expect(await requestEmailChange(db, 'ann', 'ann@new.test', 'https://k', 1000)).toEqual({
			ok: true,
			sent: true
		});
		expect(pendingEmailChange(db, 'ann', 2000)).toBe('ann@new.test');
		const sent = mails();
		const toNew = sent.find((m) => m.to === 'ann@new.test')!;
		expect(sent.find((m) => m.to === 'ann@x.test')?.text).toContain('ann@new.test');
		// (still the old email until then)
		expect(db.prepare("SELECT email FROM users WHERE id = 'ann'").get()).toEqual({
			email: 'ann@x.test'
		});
		expect(followEmailLink(db, linkIn(toNew.text), 3000)).toEqual({
			kind: 'change',
			userId: 'ann',
			from: 'ann@x.test',
			to: 'ann@new.test'
		});
		expect(db.prepare("SELECT email, email_verified_at FROM users WHERE id = 'ann'").get()).toEqual(
			{ email: 'ann@new.test', email_verified_at: 3000 }
		);
		expect(pendingEmailChange(db, 'ann', 4000)).toBeNull();
		expect(followEmailLink(db, linkIn(toNew.text), 4000)).toBeNull(); // used once
	});

	it('not to an email another account has, now or by the time the link is opened', async () => {
		const db = setup();
		expect(await requestEmailChange(db, 'ann', 'bob@x.test', 'https://k', 1000)).toMatchObject({
			ok: false
		});
		expect(await requestEmailChange(db, 'ann', 'ann@x.test', 'https://k', 1000)).toMatchObject({
			ok: false
		});
		await requestEmailChange(db, 'ann', 'late@x.test', 'https://k', 1000);
		const token = linkIn(mails().find((m) => m.to === 'late@x.test')!.text);
		db.prepare("UPDATE users SET email = 'late@x.test' WHERE id = 'bob'").run();
		expect(followEmailLink(db, token, 2000)).toBeNull();
		expect(db.prepare("SELECT email FROM users WHERE id = 'ann'").get()).toEqual({
			email: 'ann@x.test'
		});
	});

	it('runs out after 24 hours, can be cancelled, and is kept apart from verification links', async () => {
		const db = setup();
		await requestEmailChange(db, 'ann', 'a@new.test', 'https://k', 1000);
		const t1 = linkIn(mails().find((m) => m.to === 'a@new.test')!.text);
		// (sending a verification link doesn't throw away the change)
		await sendVerification(db, 'ann', 'https://k', 1500);
		expect(pendingEmailChange(db, 'ann', 1600)).toBe('a@new.test');
		expect(followEmailLink(db, t1, 1000 + 25 * 3600_000)).toBeNull();

		await requestEmailChange(db, 'ann', 'b@new.test', 'https://k', 2000);
		const t2 = linkIn(mails().find((m) => m.to === 'b@new.test')!.text);
		cancelEmailChange(db, 'ann');
		expect(pendingEmailChange(db, 'ann', 2100)).toBeNull();
		expect(followEmailLink(db, t2, 2200)).toBeNull();
	});

	it('a verification link for the old email means nothing after a change', async () => {
		const db = setup();
		await sendVerification(db, 'ann', 'https://k', 1000);
		const old = linkIn(mails().find((m) => m.to === 'ann@x.test')!.text);
		await requestEmailChange(db, 'ann', 'ann@new.test', 'https://k', 1100);
		followEmailLink(db, linkIn(mails().find((m) => m.to === 'ann@new.test')!.text), 1200);
		expect(followEmailLink(db, old, 1300)).toBeNull();
	});

	it('nothing is kept when the email can’t be sent', async () => {
		const db = setup();
		delete process.env.EMAIL_OUTBOX_DIR;
		const prev = process.env.SMTP_URL;
		delete process.env.SMTP_URL;
		expect(await requestEmailChange(db, 'ann', 'c@new.test', 'https://k', 1000)).toEqual({
			ok: true,
			sent: false
		});
		expect(pendingEmailChange(db, 'ann', 1000)).toBeNull();
		if (prev !== undefined) process.env.SMTP_URL = prev;
	});
});

describe('passkeys', () => {
	const T = Date.UTC(2026, 11, 10, 12);
	const on = (db: DB) => {
		const { secret } = newSecret('x');
		enable(db, 'ann', secret, hotp(unbase32(secret), stepAt(T)), T);
	};

	it('making one: instructions for the browser, kept 5 minutes, then a check', async () => {
		const db = setup();
		on(db);
		const opts = await registrationOptions(
			db,
			{ id: 'ann', email: 'ann@x.test', name: 'Ann' },
			RP,
			T
		);
		expect(opts).toMatchObject({
			rp: { id: 'krayumi.test', name: 'Krayumi' },
			attestation: 'none'
		});
		// a made-up answer is refused, and the setup is used up
		const bad = {
			id: 'x',
			rawId: 'x',
			type: 'public-key',
			response: {},
			clientExtensionResults: {}
		};
		expect(await finishRegistration(db, 'ann', bad as never, '', RP, T)).toMatchObject({
			ok: false
		});
		expect(await finishRegistration(db, 'ann', bad as never, '', RP, T)).toEqual({
			ok: false,
			message: 'That took too long: start again.'
		});
		await registrationOptions(db, { id: 'ann', email: 'ann@x.test', name: '' }, RP, T);
		expect(await finishRegistration(db, 'ann', bad as never, '', RP, T + 6 * 60_000)).toEqual({
			ok: false,
			message: 'That took too long: start again.'
		});
	});

	it('at most 10', async () => {
		const db = setup();
		for (let i = 0; i < 10; i++) addKey(db, `k${i}`);
		expect(
			await registrationOptions(db, { id: 'ann', email: 'ann@x.test', name: '' }, RP, T)
		).toBeNull();
	});

	it('signing in: offered only when the account has one; a wrong answer is a counted try', async () => {
		const db = setup();
		on(db);
		const tok = startChallenge(db, 'ann', '/account', T);
		expect(challengeHasPasskeys(db, tok, T)).toBe(false);
		expect(await loginOptions(db, tok, RP, T)).toBeNull();
		addKey(db, 'k1');
		expect(challengeHasPasskeys(db, tok, T)).toBe(true);
		const opts = await loginOptions(db, tok, RP, T);
		expect(opts?.allowCredentials).toEqual([{ id: 'k1', type: 'public-key', transports: [] }]);
		const bad = (id: string) =>
			({ id, rawId: id, type: 'public-key', response: {}, clientExtensionResults: {} }) as never;
		// (someone else's passkey, or one that doesn't check out)
		addKey(db, 'b1', 'bob');
		expect(await answerWithPasskey(db, tok, bad('b1'), RP, T)).toEqual({ ok: false, gone: false });
		for (let i = 0; i < 3; i++) await answerWithPasskey(db, tok, bad('k1'), RP, T);
		expect(await answerWithPasskey(db, tok, bad('k1'), RP, T)).toEqual({ ok: false, gone: true });
		expect(await answerWithPasskey(db, tok, bad('k1'), RP, T)).toEqual({ ok: false, gone: true });
		// run out
		const tok2 = startChallenge(db, 'ann', '/', T);
		expect(await loginOptions(db, tok2, RP, T + 11 * 60_000)).toBeNull();
	});

	it('removed one by one, and all of them when two-step sign-in is turned off', () => {
		const db = setup();
		on(db);
		addKey(db, 'k1');
		addKey(db, 'k2');
		addKey(db, 'b1', 'bob');
		expect(removePasskey(db, 'ann', 'b1')).toBe(false); // (not hers)
		expect(removePasskey(db, 'ann', 'k1')).toBe(true);
		expect(listPasskeys(db, 'ann').map((k) => k.id)).toEqual(['k2']);
		disable(db, 'ann');
		expect(listPasskeys(db, 'ann')).toEqual([]);
		expect(listPasskeys(db, 'bob')).toHaveLength(1);
	});
});
