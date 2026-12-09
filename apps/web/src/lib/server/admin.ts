/**
 * Who may use the owner's screens (the brush review queue, S21-T09).
 *
 * An account whose email is listed in ADMIN_EMAILS (comma-separated) **and** whose email
 * Google has confirmed (it signs in with Google) **and** that has no password. Until email
 * verification exists (S21-T15), anyone can sign up with any email by password, and could
 * even have Google sign-in linked into an account they made with someone else's email; a
 * Google-only account is the one kind whose email is known to be its holder's.
 */
import { ADMIN_EMAILS } from '$app/env/private';

export function adminEmails(raw = ADMIN_EMAILS): Set<string> {
	return new Set(
		(raw ?? '')
			.split(',')
			.map((e) => e.trim().toLowerCase())
			.filter(Boolean)
	);
}

export function isAdmin(
	user: { email: string | null; hasGoogle: boolean; hasPassword: boolean } | null,
	raw = ADMIN_EMAILS
): boolean {
	return (
		!!user?.email &&
		user.hasGoogle &&
		!user.hasPassword &&
		adminEmails(raw).has(user.email.toLowerCase())
	);
}
