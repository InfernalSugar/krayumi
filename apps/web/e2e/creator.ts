// Test accounts that may share brushes (S21-T15): a verified email and two-step sign-in, set
// straight in the e2e site's database with a known secret, so tests can make its codes.
import Database from 'better-sqlite3';
import { createHmac } from 'node:crypto';
import { E2E_DB } from '../playwright.config';

/** The secret every e2e creator's authenticator "app" has (base32). */
export const E2E_TOTP_SECRET = 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP';

const B32 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
function unbase32(s: string): Buffer {
	let bits = 0;
	let value = 0;
	const out: number[] = [];
	for (const c of s) {
		value = (value << 5) | B32.indexOf(c);
		bits += 5;
		if (bits >= 8) {
			out.push((value >>> (bits - 8)) & 255);
			bits -= 8;
		}
	}
	return Buffer.from(out);
}

/** The authenticator's code `stepsAhead` steps from now (a fresh one for each use). */
export function totp(secret = E2E_TOTP_SECRET, stepsAhead = 0): string {
	const step = Math.floor(Date.now() / 30_000) + stepsAhead;
	const counter = Buffer.alloc(8);
	counter.writeBigUInt64BE(BigInt(step));
	const h = createHmac('sha1', unbase32(secret)).update(counter).digest();
	const o = h[h.length - 1] & 15;
	const n = ((h[o] & 127) << 24) | (h[o + 1] << 16) | (h[o + 2] << 8) | h[o + 3];
	return String(n % 1_000_000).padStart(6, '0');
}

/** Makes the account with `email` a creator: verified, two-step sign-in on. */
export function makeCreator(email: string) {
	const db = new Database(E2E_DB);
	db.prepare(
		'UPDATE users SET email_verified_at = ?, totp_secret = ?, totp_enabled_at = ?, totp_last_step = NULL WHERE email = ?'
	).run(Date.now(), E2E_TOTP_SECRET, Date.now(), email.toLowerCase());
	db.close();
}
