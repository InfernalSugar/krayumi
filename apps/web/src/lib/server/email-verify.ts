/**
 * Email verification (S21-T15): a link sent to the address, good for 24 hours, proves the
 * email is the person's. Until then the account can draw and practise, but not upload brushes,
 * report packs or add a Donate link. Accounts Google made are verified already.
 */
import { createHash, randomBytes } from 'node:crypto';
import type { DB } from './db';
import { sendMail } from './mailer';

export const VERIFY_HOURS = 24;
const hash = (t: string) => createHash('sha256').update(t).digest('hex');

/** Sends a verification link to the account's email; false when it couldn't be sent. */
export async function sendVerification(
	db: DB,
	userId: string,
	origin: string,
	now = Date.now()
): Promise<boolean> {
	const u = db.prepare('SELECT email, email_verified_at FROM users WHERE id = ?').get(userId) as
		{ email: string | null; email_verified_at: number | null } | undefined;
	if (!u?.email || u.email_verified_at) return false;
	db.prepare('DELETE FROM email_tokens WHERE user_id = ? OR expires_at < ?').run(userId, now);
	const token = randomBytes(24).toString('base64url');
	db.prepare('INSERT INTO email_tokens (id, user_id, email, expires_at) VALUES (?, ?, ?, ?)').run(
		hash(token),
		userId,
		u.email,
		now + VERIFY_HOURS * 3600_000
	);
	return sendMail({
		to: u.email,
		subject: 'Confirm your email for Krayumi',
		text: `Hello!\n\nPlease confirm this is your email by opening this link (it works for ${VERIFY_HOURS} hours):\n\n${origin}/verify-email?token=${token}\n\nIf you didn't make a Krayumi account, you can ignore this email.\n\nKrayumi`
	});
}

/** Follows a link: the account it was for, now verified; null when it's wrong or run out. */
export function verifyEmail(db: DB, token: string, now = Date.now()): string | null {
	if (!/^[A-Za-z0-9_-]{20,64}$/.test(token)) return null;
	const row = db
		.prepare('SELECT user_id, email, expires_at FROM email_tokens WHERE id = ?')
		.get(hash(token)) as { user_id: string; email: string; expires_at: number } | undefined;
	if (!row || row.expires_at < now) return null;
	db.prepare('DELETE FROM email_tokens WHERE id = ?').run(hash(token));
	// (only for the email the link was sent to)
	const ok = db
		.prepare('UPDATE users SET email_verified_at = ? WHERE id = ? AND email = ?')
		.run(now, row.user_id, row.email).changes;
	return ok ? row.user_id : null;
}

/** Tells the person something changed on their account (best effort). */
export async function tellOwner(db: DB, userId: string, subject: string, what: string) {
	const u = db.prepare('SELECT email FROM users WHERE id = ?').get(userId) as
		{ email: string | null } | undefined;
	if (!u?.email) return false;
	return sendMail({
		to: u.email,
		subject,
		text: `Hello,\n\n${what}\n\nIf this wasn't you, sign in and change your password at once, and check your account page.\n\nKrayumi`
	});
}
