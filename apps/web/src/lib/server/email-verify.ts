/**
 * Email verification (S21-T15): a link sent to the address, good for 24 hours, proves the
 * email is the person's. Until then the account can draw and practise, but not upload brushes,
 * report packs or add a Donate link. Accounts Google made are verified already.
 *
 * Changing the email (#766) works the same way: the link goes to the new address, and the
 * account's email changes (verified) only when it's opened. The old address is told when the
 * change is asked for and when it's done.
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
	db.prepare(
		"DELETE FROM email_tokens WHERE (user_id = ? AND kind = 'verify') OR expires_at < ?"
	).run(userId, now);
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

export type EmailChangeAsk = { ok: true; sent: boolean } | { ok: false; message: string };

/** Asks to move the account to `newEmail`: a link to it, and a note to the old address. */
export async function requestEmailChange(
	db: DB,
	userId: string,
	newEmail: string,
	origin: string,
	now = Date.now()
): Promise<EmailChangeAsk> {
	const u = db.prepare('SELECT email FROM users WHERE id = ?').get(userId) as
		{ email: string | null } | undefined;
	if (!u) return { ok: false, message: 'No such account.' };
	if (u.email === newEmail) return { ok: false, message: 'That’s your email already.' };
	if (db.prepare('SELECT 1 FROM users WHERE email = ?').get(newEmail))
		return { ok: false, message: 'That email already has an account.' };
	db.prepare(
		"DELETE FROM email_tokens WHERE (user_id = ? AND kind = 'change') OR expires_at < ?"
	).run(userId, now);
	const token = randomBytes(24).toString('base64url');
	db.prepare(
		"INSERT INTO email_tokens (id, user_id, email, expires_at, kind) VALUES (?, ?, ?, ?, 'change')"
	).run(hash(token), userId, newEmail, now + VERIFY_HOURS * 3600_000);
	const sent = await sendMail({
		to: newEmail,
		subject: 'Confirm your new email for Krayumi',
		text: `Hello!\n\nYou asked to use this email for your Krayumi account. Open this link to confirm it (it works for ${VERIFY_HOURS} hours):\n\n${origin}/verify-email?token=${token}\n\nUntil then your account keeps its old email. If you didn't ask for this, you can ignore this email.\n\nKrayumi`
	});
	if (!sent) {
		db.prepare('DELETE FROM email_tokens WHERE id = ?').run(hash(token));
		return { ok: true, sent: false };
	}
	if (u.email)
		await sendMail({
			to: u.email,
			subject: 'Someone asked to change your Krayumi email',
			text: `Hello,\n\nSomeone signed in to your Krayumi account asked to change its email to ${newEmail}. It changes only if the link sent there is opened.\n\nIf this wasn't you, sign in and change your password at once, and check your account page.\n\nKrayumi`
		});
	return { ok: true, sent: true };
}

/** The email change waiting for its link, if any (shown on the account page). */
export function pendingEmailChange(db: DB, userId: string, now = Date.now()): string | null {
	const row = db
		.prepare(
			"SELECT email FROM email_tokens WHERE user_id = ? AND kind = 'change' AND expires_at >= ? ORDER BY expires_at DESC"
		)
		.get(userId, now) as { email: string } | undefined;
	return row?.email ?? null;
}

export function cancelEmailChange(db: DB, userId: string): void {
	db.prepare("DELETE FROM email_tokens WHERE user_id = ? AND kind = 'change'").run(userId);
}

export type Followed =
	| { kind: 'verify'; userId: string }
	| { kind: 'change'; userId: string; from: string | null; to: string };

/** Follows a link: what it did; null when it's wrong, run out, or (a change) the new email got
 * taken meanwhile. */
export function followEmailLink(db: DB, token: string, now = Date.now()): Followed | null {
	if (!/^[A-Za-z0-9_-]{20,64}$/.test(token)) return null;
	const row = db
		.prepare('SELECT user_id, email, expires_at, kind FROM email_tokens WHERE id = ?')
		.get(hash(token)) as
		{ user_id: string; email: string; expires_at: number; kind: 'verify' | 'change' } | undefined;
	if (!row || row.expires_at < now) return null;
	db.prepare('DELETE FROM email_tokens WHERE id = ?').run(hash(token));
	if (row.kind === 'change') {
		const old = db.prepare('SELECT email FROM users WHERE id = ?').get(row.user_id) as
			{ email: string | null } | undefined;
		if (!old) return null;
		try {
			db.prepare('UPDATE users SET email = ?, email_verified_at = ? WHERE id = ?').run(
				row.email,
				now,
				row.user_id
			);
		} catch {
			return null; // (someone signed up with it meanwhile)
		}
		// (other links for the old address mean nothing now)
		db.prepare("DELETE FROM email_tokens WHERE user_id = ? AND kind = 'verify'").run(row.user_id);
		return { kind: 'change', userId: row.user_id, from: old.email, to: row.email };
	}
	// (only for the email the link was sent to)
	const ok = db
		.prepare('UPDATE users SET email_verified_at = ? WHERE id = ? AND email = ?')
		.run(now, row.user_id, row.email).changes;
	return ok ? { kind: 'verify', userId: row.user_id } : null;
}

/** Follows a verification link: the account it was for, now verified; null when it's wrong or
 * run out. */
export function verifyEmail(db: DB, token: string, now = Date.now()): string | null {
	const r = followEmailLink(db, token, now);
	return r?.userId ?? null;
}

/** Tells the old address the email was changed (best effort). */
export async function tellOldAddress(from: string | null, to: string) {
	if (!from) return false;
	return sendMail({
		to: from,
		subject: 'Your Krayumi email changed',
		text: `Hello,\n\nYour Krayumi account's email was changed to ${to}. This address isn't used for it any more.\n\nIf this wasn't you, someone else may be in your account: tell us at once with Report a bug in the Krayumi app, and say which email it was.\n\nKrayumi`
	});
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
