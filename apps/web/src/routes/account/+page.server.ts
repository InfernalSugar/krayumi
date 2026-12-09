import { fail, redirect } from '@sveltejs/kit';
import { getDb } from '#lib/server/db.js';
import {
	clearSessionCookie,
	deleteUser,
	hashPassword,
	invalidateUserSessions,
	normaliseEmail,
	passwordProblem,
	signIn,
	validEmail,
	verifyPassword
} from '#lib/server/auth.js';
import { quotaReport, quotaUse, tierOf } from '#lib/server/brush-quota.js';
import { appTokens, revokeAppToken } from '#lib/server/brush-library.js';
import { removeAllPacks } from '#lib/server/brush-removal.js';
import { getBrushStore } from '#lib/server/brush-store/index.js';
import { checkText, cleanDonateLink } from '#lib/community/text-check.js';
import {
	cancelEmailChange,
	pendingEmailChange,
	requestEmailChange,
	sendVerification,
	tellOwner
} from '#lib/server/email-verify.js';
import { listPasskeys, removePasskey } from '#lib/server/passkeys.js';
import { checkCode, disable, enable, newSecret, recoveryLeft } from '#lib/server/two-factor.js';
import { RateLimiter } from '#lib/server/ratelimit.js';
import QRCode from 'qrcode';
import type { Actions, PageServerLoad } from './$types';

/** 5 verification emails an hour per account. */
const verifyMails = new RateLimiter(5, 3600_000 / 5);
/** The secret being set up, kept in a short-lived cookie until a right code turns it on. */
const SETUP_COOKIE = 'pp_2fa_setup';

export const load: PageServerLoad = async ({ locals, url, cookies }) => {
	if (!locals.user) redirect(303, '/login?next=/account');
	const db = getDb();
	const count = (t: string) =>
		(
			db.prepare(`SELECT COUNT(*) AS n FROM ${t} WHERE user_id = ?`).get(locals.user!.id) as {
				n: number;
			}
		).n;
	const { created_at: created, donate_url: donate } = db
		.prepare('SELECT created_at, donate_url FROM users WHERE id = ?')
		.get(locals.user.id) as { created_at: number; donate_url: string | null };
	return {
		account: { ...locals.user, created, donate },
		counts: { attempts: count('attempts'), drills: count('drill_results') },
		brushes: quotaReport(quotaUse(db, locals.user.id), tierOf(db, locals.user.id)),
		apps: appTokens(db, locals.user.id),
		pendingEmail: pendingEmailChange(db, locals.user.id),
		twoFactor: locals.user.twoFactor
			? {
					on: true as const,
					recoveryLeft: recoveryLeft(db, locals.user.id),
					passkeys: listPasskeys(db, locals.user.id)
				}
			: await setupView(cookies.get(SETUP_COOKIE)),
		welcome: url.searchParams.has('welcome')
	};
};

export const actions: Actions = {
	rename: async ({ locals, request }) => {
		if (!locals.user) return fail(401);
		const name = String((await request.formData()).get('name') ?? '')
			.trim()
			.slice(0, 60);
		// (shown beside community brushes: the community text rules apply)
		const problem = checkText(name, 'name');
		if (problem) return fail(400, { failed: 'name', message: problem.message });
		getDb().prepare('UPDATE users SET name = ? WHERE id = ?').run(name, locals.user.id);
		return { saved: 'name' };
	},
	unlink: async ({ locals, request }) => {
		if (!locals.user) return fail(401);
		const id = String((await request.formData()).get('id') ?? '');
		revokeAppToken(getDb(), locals.user.id, id);
		return { saved: 'unlink' };
	},
	resendVerification: async ({ locals, url }) => {
		if (!locals.user) return fail(401);
		if (!verifyMails.take(locals.user.id))
			return fail(429, { failed: 'verify', message: 'Too many emails. Try again in a while.' });
		const sent = await sendVerification(getDb(), locals.user.id, url.origin);
		return sent
			? { saved: 'verify' }
			: fail(503, { failed: 'verify', message: 'The email couldn’t be sent. Try again later.' });
	},
	changeEmail: async ({ locals, request, url }) => {
		if (!locals.user) return fail(401);
		const f = await request.formData();
		const email = normaliseEmail(String(f.get('email') ?? ''));
		const keep = { failed: 'email', email };
		if (!validEmail(email))
			return fail(400, { ...keep, message: 'That email doesn’t look right.' });
		const db = getDb();
		// (who's asking must be the account's holder: the password, and a code when it's on)
		const row = db.prepare('SELECT password_hash FROM users WHERE id = ?').get(locals.user.id) as {
			password_hash: string | null;
		};
		if (
			row.password_hash &&
			!(await verifyPassword(row.password_hash, String(f.get('current') ?? '')).catch(() => false))
		)
			return fail(400, { ...keep, message: 'Your current password is wrong.' });
		if (locals.user.twoFactor && !checkCode(db, locals.user.id, String(f.get('code') ?? '')))
			return fail(400, { ...keep, message: 'Enter a code from your authenticator app.' });
		if (!verifyMails.take(locals.user.id))
			return fail(429, { ...keep, message: 'Too many emails. Try again in a while.' });
		const r = await requestEmailChange(db, locals.user.id, email, url.origin);
		if (!r.ok) return fail(400, { ...keep, message: r.message });
		if (!r.sent)
			return fail(503, { ...keep, message: 'The email couldn’t be sent. Try again later.' });
		return { saved: 'email' };
	},
	cancelEmail: async ({ locals }) => {
		if (!locals.user) return fail(401);
		cancelEmailChange(getDb(), locals.user.id);
		return { saved: 'email-cancel' };
	},
	passkeyRemove: async ({ locals, request }) => {
		if (!locals.user) return fail(401);
		const id = String((await request.formData()).get('id') ?? '');
		if (removePasskey(getDb(), locals.user.id, id))
			await tellOwner(
				getDb(),
				locals.user.id,
				'A passkey was removed',
				'A passkey was removed from your Krayumi account.'
			);
		return { saved: 'passkey-removed' };
	},
	twoFactorStart: async ({ locals, cookies }) => {
		if (!locals.user) return fail(401);
		const { secret } = newSecret(locals.user.email ?? locals.user.id);
		cookies.set(SETUP_COOKIE, secret, {
			path: '/account',
			httpOnly: true,
			sameSite: 'strict',
			maxAge: 15 * 60
		});
		return { saved: 'twofa-start' };
	},
	twoFactorConfirm: async ({ locals, request, cookies }) => {
		if (!locals.user) return fail(401);
		const secret = cookies.get(SETUP_COOKIE);
		if (!secret) return fail(400, { failed: 'twofa', message: 'That took too long: start again.' });
		const code = String((await request.formData()).get('code') ?? '').trim();
		const codes = enable(getDb(), locals.user.id, secret, code);
		if (!codes)
			return fail(400, { failed: 'twofa', message: 'That code isn’t right. Try the newest one.' });
		cookies.delete(SETUP_COOKIE, { path: '/account' });
		await tellOwner(
			getDb(),
			locals.user.id,
			'Two-step sign-in is on',
			'Two-step sign-in was turned on for your Krayumi account.'
		);
		return { saved: 'twofa-on', recoveryCodes: codes };
	},
	twoFactorOff: async ({ locals, request }) => {
		if (!locals.user) return fail(401);
		const code = String((await request.formData()).get('code') ?? '');
		if (!checkCode(getDb(), locals.user.id, code))
			return fail(400, { failed: 'twofa-off', message: 'That code isn’t right.' });
		disable(getDb(), locals.user.id);
		await tellOwner(
			getDb(),
			locals.user.id,
			'Two-step sign-in is off',
			'Two-step sign-in was turned off for your Krayumi account, and its passkeys were removed.'
		);
		return { saved: 'twofa-off' };
	},
	donate: async ({ locals, request }) => {
		if (!locals.user) return fail(401);
		// (a Donate link is worth stealing: a verified email, two-step sign-in and a fresh code)
		if (!locals.user.emailVerified)
			return fail(403, { failed: 'donate', message: 'Confirm your email first.', donate: '' });
		if (!locals.user.twoFactor)
			return fail(403, {
				failed: 'donate',
				message: 'Turn on two-step sign-in first (below).',
				donate: ''
			});
		const fd = await request.formData();
		if (!checkCode(getDb(), locals.user.id, String(fd.get('code') ?? '')))
			return fail(400, {
				failed: 'donate',
				message: 'Enter a code from your authenticator app.',
				donate: String(fd.get('donate') ?? '')
			});
		const raw = String(fd.get('donate') ?? '').trim();
		let url: string | null = null;
		if (raw) {
			const c = cleanDonateLink(raw);
			if ('message' in c) return fail(400, { failed: 'donate', message: c.message, donate: raw });
			url = c.url;
		}
		getDb().prepare('UPDATE users SET donate_url = ? WHERE id = ?').run(url, locals.user.id);
		await tellOwner(
			getDb(),
			locals.user.id,
			'Your Donate link changed',
			url
				? `Your packs’ Donate button now goes to ${url}.`
				: 'Your packs no longer show a Donate button.'
		);
		return { saved: 'donate' };
	},
	password: async ({ locals, request, cookies }) => {
		if (!locals.user) return fail(401);
		const f = await request.formData();
		const current = String(f.get('current') ?? '');
		const next = String(f.get('new') ?? '');
		const db = getDb();
		const row = db.prepare('SELECT password_hash FROM users WHERE id = ?').get(locals.user.id) as {
			password_hash: string | null;
		};
		if (row.password_hash && !(await verifyPassword(row.password_hash, current).catch(() => false)))
			return fail(400, { form: 'password', message: 'Your current password is wrong.' });
		const problem = passwordProblem(next, locals.user.email ?? '');
		if (problem) return fail(400, { form: 'password', message: problem });
		if (locals.user.twoFactor && !checkCode(db, locals.user.id, String(f.get('code') ?? '')))
			return fail(400, { form: 'password', message: 'Enter a code from your authenticator app.' });
		db.prepare('UPDATE users SET password_hash = ? WHERE id = ?').run(
			await hashPassword(next),
			locals.user.id
		);
		// sign out everywhere else
		invalidateUserSessions(db, locals.user.id);
		signIn(db, cookies, locals.user.id);
		await tellOwner(
			db,
			locals.user.id,
			'Your password changed',
			'The password of your Krayumi account was changed.'
		);
		return { saved: 'password' };
	},
	delete: async ({ locals, request, cookies }) => {
		if (!locals.user) return fail(401);
		const confirm = String((await request.formData()).get('confirm') ?? '');
		if (confirm !== 'DELETE')
			return fail(400, { form: 'delete', message: 'Type DELETE to confirm.' });
		// (their community packs go first, noted in their fans' libraries: S21-T11)
		removeAllPacks(getDb(), getBrushStore(), locals.user.id);
		deleteUser(getDb(), locals.user.id);
		clearSessionCookie(cookies);
		redirect(303, '/?deleted=1');
	}
};

/** Two-step sign-in being set up: the secret's QR code and text (null before starting). */
async function setupView(secret: string | undefined) {
	if (!secret) return { on: false as const, setup: null };
	const uri = `otpauth://totp/Krayumi?secret=${secret}&issuer=Krayumi&algorithm=SHA1&digits=6&period=30`;
	const qr = await QRCode.toDataURL(uri, { margin: 1, width: 400 });
	return { on: false as const, setup: { secret, uri, qr } };
}
