import { mkdtempSync, readdirSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { openDb, type DB } from './db';
import {
	answerChallenge,
	base32,
	checkCode,
	disable,
	enable,
	hotp,
	isOn,
	matchTotp,
	newSecret,
	recoveryLeft,
	startChallenge,
	stepAt,
	unbase32
} from './two-factor';
import { sendVerification, tellOwner, verifyEmail } from './email-verify';
import { upsertGoogleUser } from './auth';

function setup(): DB {
	const db = openDb(':memory:');
	db.prepare(
		"INSERT INTO users (id, email, password_hash, created_at) VALUES ('ann', 'ann@x.test', 'h', 0)"
	).run();
	return db;
}
const codeAt = (secret: string, ms: number) => hotp(unbase32(secret), stepAt(ms));

describe('authenticator codes', () => {
	it('match RFC 6238’s test values (SHA-1)', () => {
		const key = new TextEncoder().encode('12345678901234567890');
		// (the RFC's 8-digit values, last 6 digits)
		for (const [t, want] of [
			[59, '287082'],
			[1111111109, '081804'],
			[1234567890, '005924'],
			[2000000000, '279037']
		] as const)
			expect(hotp(key, Math.floor(t / 30))).toBe(want);
		expect(unbase32(base32(key))).toEqual(key);
	});
	it('a secret makes an otpauth link; codes allow one step of drift', () => {
		const { secret, uri } = newSecret('ann@x.test');
		expect(uri).toMatch(
			/^otpauth:\/\/totp\/Krayumi%3Aann%40x\.test\?secret=[A-Z2-7]{32}&issuer=Krayumi/
		);
		const now = Date.UTC(2026, 11, 10, 12);
		expect(matchTotp(secret, codeAt(secret, now), now)).toBe(stepAt(now));
		expect(matchTotp(secret, codeAt(secret, now - 30_000), now)).toBe(stepAt(now) - 1);
		expect(matchTotp(secret, codeAt(secret, now - 90_000), now)).toBeNull();
		expect(matchTotp(secret, 'abcdef', now)).toBeNull();
	});
});

describe('turning it on, codes, recovery codes', () => {
	const T = Date.UTC(2026, 11, 10, 12);
	it('needs a right code to turn on; then each code works once; recovery codes once each', () => {
		const db = setup();
		const { secret } = newSecret('ann@x.test');
		expect(enable(db, 'ann', secret, '000000', T)).toBeNull();
		const codes = enable(db, 'ann', secret, codeAt(secret, T), T)!;
		expect(codes).toHaveLength(10);
		expect(codes[0]).toMatch(/^[a-z2-7]{5}-[a-z2-7]{5}$/);
		expect(isOn(db, 'ann')).toBe(true);
		// the code used to turn it on can't be used again; the next one can, once
		expect(checkCode(db, 'ann', codeAt(secret, T), T)).toBe(false);
		const later = T + 30_000;
		expect(checkCode(db, 'ann', codeAt(secret, later), later)).toBe(true);
		expect(checkCode(db, 'ann', codeAt(secret, later), later)).toBe(false);
		expect(checkCode(db, 'ann', codes[0].toUpperCase(), later)).toBe(true);
		expect(checkCode(db, 'ann', codes[0], later)).toBe(false);
		expect(checkCode(db, 'ann', codes[1].replace('-', ''), later)).toBe(true);
		expect(recoveryLeft(db, 'ann')).toBe(8);
		// only hashes kept
		expect(JSON.stringify(db.prepare('SELECT * FROM recovery_codes').all())).not.toContain(
			codes[2]
		);
		disable(db, 'ann');
		expect(isOn(db, 'ann')).toBe(false);
		expect(checkCode(db, 'ann', codes[2], later)).toBe(false);
	});
	it('signing in: a challenge, a few tries, then gone', () => {
		const db = setup();
		const { secret } = newSecret('ann@x.test');
		enable(db, 'ann', secret, codeAt(secret, T), T);
		const tok = startChallenge(db, 'ann', '/account', T);
		const t2 = T + 30_000;
		expect(answerChallenge(db, tok, '111111', t2)).toEqual({ ok: false, gone: false });
		expect(answerChallenge(db, tok, codeAt(secret, t2), t2)).toEqual({
			ok: true,
			userId: 'ann',
			next: '/account'
		});
		expect(answerChallenge(db, tok, codeAt(secret, t2), t2)).toEqual({ ok: false, gone: true });
		const tok2 = startChallenge(db, 'ann', '/', T);
		for (let i = 0; i < 4; i++) answerChallenge(db, tok2, '111111', T);
		expect(answerChallenge(db, tok2, '111111', T)).toEqual({ ok: false, gone: true });
		const tok3 = startChallenge(db, 'ann', '/', T);
		expect(answerChallenge(db, tok3, '1', T + 11 * 60_000)).toEqual({ ok: false, gone: true });
	});
});

describe('email verification', () => {
	it('a link, good for 24 hours, for that email only', async () => {
		const db = setup();
		const out = mkdtempSync(join(tmpdir(), 'outbox-'));
		process.env.EMAIL_OUTBOX_DIR = out;
		expect(await sendVerification(db, 'ann', 'https://krayumi.test', 1000)).toBe(true);
		const mail = JSON.parse(readFileSync(join(out, readdirSync(out)[0]), 'utf8'));
		expect(mail).toMatchObject({ to: 'ann@x.test', subject: 'Confirm your email for Krayumi' });
		const token = /verify-email\?token=([A-Za-z0-9_-]+)/.exec(mail.text)![1];
		expect(verifyEmail(db, 'nope-nope-nope-nope-nope', 2000)).toBeNull();
		expect(verifyEmail(db, token, 1000 + 25 * 3600_000)).toBeNull(); // run out
		await sendVerification(db, 'ann', 'https://krayumi.test', 3000);
		const t2 = /token=([A-Za-z0-9_-]+)/.exec(
			JSON.parse(readFileSync(join(out, readdirSync(out).sort()[1]), 'utf8')).text
		)![1];
		expect(verifyEmail(db, t2, 4000)).toBe('ann');
		expect(db.prepare("SELECT email_verified_at FROM users WHERE id = 'ann'").get()).toEqual({
			email_verified_at: 4000
		});
		expect(await sendVerification(db, 'ann', 'x', 5000)).toBe(false); // verified already
		expect(await tellOwner(db, 'ann', 'Changed', 'Your Donate link changed.')).toBe(true);
		delete process.env.EMAIL_OUTBOX_DIR;
	});
});

describe('Google sign-in and an account made with someone else’s email', () => {
	it('an unverified account Google links into loses what its maker set up', () => {
		const db = setup();
		const { secret } = newSecret('x');
		enable(db, 'ann', secret, codeAt(secret, Date.now()), Date.now());
		db.prepare("INSERT INTO sessions (id, user_id, expires_at) VALUES ('s', 'ann', 9e12)").run();
		const id = upsertGoogleUser(db, { sub: 'g1', email: 'ann@x.test', emailVerified: true });
		expect(id).toBe('ann');
		expect(
			db
				.prepare("SELECT password_hash, totp_enabled_at, google_id FROM users WHERE id = 'ann'")
				.get()
		).toEqual({
			password_hash: null,
			totp_enabled_at: null,
			google_id: 'g1'
		});
		expect(db.prepare('SELECT COUNT(*) AS n FROM sessions').get()).toEqual({ n: 0 });
		expect(db.prepare("SELECT email_verified_at FROM users WHERE id = 'ann'").get()).not.toEqual({
			email_verified_at: null
		});
	});
	it('a verified account keeps its password when Google is linked', () => {
		const db = setup();
		db.prepare("UPDATE users SET email_verified_at = 1 WHERE id = 'ann'").run();
		upsertGoogleUser(db, { sub: 'g1', email: 'ann@x.test', emailVerified: true });
		expect(db.prepare("SELECT password_hash FROM users WHERE id = 'ann'").get()).toEqual({
			password_hash: 'h'
		});
	});
	it('a new Google account is verified', () => {
		const db = setup();
		const id = upsertGoogleUser(db, { sub: 'g2', email: 'bob@x.test', emailVerified: true });
		expect(
			(
				db.prepare('SELECT email_verified_at FROM users WHERE id = ?').get(id) as {
					email_verified_at: number;
				}
			).email_verified_at
		).toBeGreaterThan(0);
	});
});
