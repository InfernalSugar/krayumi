/**
 * Two-step sign-in (S21-T15): an authenticator app's 6-digit codes (TOTP, RFC 6238: SHA-1,
 * 30 s, one step of drift either way, each code used once), and 10 one-time recovery codes
 * shown once and kept as hashes.
 *
 * - Required to share brushes (a creator's Donate link is worth stealing), optional for
 *   everyone else.
 * - Passkeys (passkeys.ts, #766) can answer the sign-in step instead of a code.
 * - With it on, signing in (password or Google) asks for a code next ({@link startChallenge},
 *   the /login/two-factor page), and changing the Donate link or the password asks for a
 *   fresh one ({@link checkCode}).
 */
import { createHash, createHmac, randomBytes, timingSafeEqual } from 'node:crypto';
import type { DB } from './db';

const STEP = 30;
const B32 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
export const RECOVERY_CODES = 10;
const CHALLENGE_MINUTES = 10;
export const CHALLENGE_TRIES = 5;
const hash = (t: string) => createHash('sha256').update(t).digest('hex');
/** How a sign-in challenge's token is kept (only its hash). */
export const challengeId = hash;

export function base32(b: Uint8Array): string {
	let bits = 0;
	let value = 0;
	let out = '';
	for (const x of b) {
		value = (value << 8) | x;
		bits += 8;
		while (bits >= 5) {
			out += B32[(value >>> (bits - 5)) & 31];
			bits -= 5;
		}
	}
	if (bits > 0) out += B32[(value << (5 - bits)) & 31];
	return out;
}

export function unbase32(s: string): Uint8Array {
	const clean = s.toUpperCase().replace(/[\s=]/g, '');
	let bits = 0;
	let value = 0;
	const out: number[] = [];
	for (const c of clean) {
		const i = B32.indexOf(c);
		if (i < 0) throw new Error('not base32');
		value = (value << 5) | i;
		bits += 5;
		if (bits >= 8) {
			out.push((value >>> (bits - 8)) & 255);
			bits -= 8;
		}
	}
	return new Uint8Array(out);
}

/** The code for time step `step` (RFC 4226 HOTP, 6 digits). */
export function hotp(secret: Uint8Array, step: number, digits = 6): string {
	const counter = Buffer.alloc(8);
	counter.writeBigUInt64BE(BigInt(step));
	const h = createHmac('sha1', secret).update(counter).digest();
	const o = h[h.length - 1] & 15;
	const n = ((h[o] & 127) << 24) | (h[o + 1] << 16) | (h[o + 2] << 8) | h[o + 3];
	return String(n % 10 ** digits).padStart(digits, '0');
}

export const stepAt = (ms: number) => Math.floor(ms / 1000 / STEP);

/** A fresh secret, and the link an authenticator app reads (as a QR code or typed). */
export function newSecret(email: string) {
	const secret = base32(randomBytes(20));
	const label = encodeURIComponent(`Krayumi:${email}`);
	return {
		secret,
		uri: `otpauth://totp/${label}?secret=${secret}&issuer=Krayumi&algorithm=SHA1&digits=6&period=${STEP}`
	};
}

/** Whether `code` is right for `secret` now (one step of drift), and which step it was. */
export function matchTotp(secret: string, code: string, now = Date.now()): number | null {
	if (!/^\d{6}$/.test(code)) return null;
	const key = unbase32(secret);
	const s = stepAt(now);
	for (const d of [0, -1, 1]) {
		const want = Buffer.from(hotp(key, s + d));
		if (timingSafeEqual(want, Buffer.from(code))) return s + d;
	}
	return null;
}

/** Turns two-step sign-in on with a secret the person's app showed a right code for; returns
 * the recovery codes, shown once. */
export function enable(
	db: DB,
	userId: string,
	secret: string,
	code: string,
	now = Date.now()
): string[] | null {
	const step = matchTotp(secret, code, now);
	if (step === null) return null;
	const codes = Array.from({ length: RECOVERY_CODES }, () => {
		const c = base32(randomBytes(8)).slice(0, 10).toLowerCase();
		return `${c.slice(0, 5)}-${c.slice(5)}`;
	});
	db.transaction(() => {
		db.prepare(
			'UPDATE users SET totp_secret = ?, totp_enabled_at = ?, totp_last_step = ? WHERE id = ?'
		).run(secret, now, step, userId);
		db.prepare('DELETE FROM recovery_codes WHERE user_id = ?').run(userId);
		const add = db.prepare('INSERT INTO recovery_codes (user_id, code_hash) VALUES (?, ?)');
		for (const c of codes) add.run(userId, hash(c));
	})();
	return codes;
}

export function disable(db: DB, userId: string): void {
	db.transaction(() => {
		db.prepare(
			'UPDATE users SET totp_secret = NULL, totp_enabled_at = NULL, totp_last_step = NULL WHERE id = ?'
		).run(userId);
		db.prepare('DELETE FROM recovery_codes WHERE user_id = ?').run(userId);
		// (passkeys are a second step too: #766)
		db.prepare('DELETE FROM passkeys WHERE user_id = ?').run(userId);
		db.prepare('DELETE FROM passkey_setups WHERE user_id = ?').run(userId);
	})();
}

export function isOn(db: DB, userId: string): boolean {
	return !!db
		.prepare('SELECT 1 FROM users WHERE id = ? AND totp_enabled_at IS NOT NULL')
		.get(userId);
}

/** A code from the app (each used once) or an unused recovery code; true when it's right. */
export function checkCode(db: DB, userId: string, code: string, now = Date.now()): boolean {
	const c = code.trim().toLowerCase().replace(/\s+/g, '');
	const u = db
		.prepare(
			'SELECT totp_secret, totp_last_step FROM users WHERE id = ? AND totp_enabled_at IS NOT NULL'
		)
		.get(userId) as { totp_secret: string; totp_last_step: number | null } | undefined;
	if (!u) return false;
	const step = matchTotp(u.totp_secret, c, now);
	if (step !== null) {
		if (u.totp_last_step !== null && step <= u.totp_last_step) return false; // (used already)
		db.prepare('UPDATE users SET totp_last_step = ? WHERE id = ?').run(step, userId);
		return true;
	}
	if (/^[a-z2-7]{5}-?[a-z2-7]{5}$/.test(c)) {
		const norm = c.includes('-') ? c : `${c.slice(0, 5)}-${c.slice(5)}`;
		return (
			db
				.prepare(
					'UPDATE recovery_codes SET used_at = ? WHERE user_id = ? AND code_hash = ? AND used_at IS NULL'
				)
				.run(now, userId, hash(norm)).changes > 0
		);
	}
	return false;
}

export function recoveryLeft(db: DB, userId: string): number {
	return (
		db
			.prepare('SELECT COUNT(*) AS n FROM recovery_codes WHERE user_id = ? AND used_at IS NULL')
			.get(userId) as { n: number }
	).n;
}

/** After the password (or Google): a short-lived challenge for the code; its token. */
export function startChallenge(db: DB, userId: string, next: string, now = Date.now()): string {
	db.prepare('DELETE FROM login_challenges WHERE expires_at < ? OR user_id = ?').run(now, userId);
	const token = randomBytes(24).toString('base64url');
	db.prepare(
		'INSERT INTO login_challenges (id, user_id, next, tries, expires_at) VALUES (?, ?, ?, 0, ?)'
	).run(hash(token), userId, next, now + CHALLENGE_MINUTES * 60_000);
	return token;
}

/** The code for a challenge: the account and where to go when right; a counted try when wrong. */
export function answerChallenge(
	db: DB,
	token: string,
	code: string,
	now = Date.now()
): { ok: true; userId: string; next: string } | { ok: false; gone: boolean } {
	const id = hash(token);
	const row = db
		.prepare('SELECT user_id, next, tries, expires_at FROM login_challenges WHERE id = ?')
		.get(id) as { user_id: string; next: string; tries: number; expires_at: number } | undefined;
	if (!row || row.expires_at < now || row.tries >= CHALLENGE_TRIES) {
		db.prepare('DELETE FROM login_challenges WHERE id = ?').run(id);
		return { ok: false, gone: true };
	}
	if (!checkCode(db, row.user_id, code, now)) {
		db.prepare('UPDATE login_challenges SET tries = tries + 1 WHERE id = ?').run(id);
		return { ok: false, gone: row.tries + 1 >= CHALLENGE_TRIES };
	}
	db.prepare('DELETE FROM login_challenges WHERE id = ?').run(id);
	return { ok: true, userId: row.user_id, next: row.next };
}
