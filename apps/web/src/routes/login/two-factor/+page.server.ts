import { fail, redirect } from '@sveltejs/kit';
import { getDb } from '#lib/server/db.js';
import { signIn } from '#lib/server/auth.js';
import { answerChallenge } from '#lib/server/two-factor.js';
import { authByIp } from '#lib/server/ratelimit.js';
import { CHALLENGE_COOKIE } from '#lib/server/login-challenge.js';
import { challengeHasPasskeys } from '#lib/server/passkeys.js';
import type { Actions, PageServerLoad } from './$types';

export const load: PageServerLoad = ({ cookies }) => {
	const token = cookies.get(CHALLENGE_COOKIE);
	if (!token) redirect(303, '/login');
	return { passkeys: challengeHasPasskeys(getDb(), token) };
};

export const actions: Actions = {
	default: async ({ request, cookies, getClientAddress }) => {
		const token = cookies.get(CHALLENGE_COOKIE);
		if (!token) redirect(303, '/login');
		if (!authByIp.take(getClientAddress()))
			return fail(429, { message: 'Too many tries. Please wait a few minutes.', gone: false });
		const code = String((await request.formData()).get('code') ?? '');
		const db = getDb();
		const r = answerChallenge(db, token, code);
		if (!r.ok) {
			if (r.gone) {
				cookies.delete(CHALLENGE_COOKIE, { path: '/login' });
				return fail(400, {
					message: 'Too many wrong codes, or it took too long. Sign in again.',
					gone: true
				});
			}
			return fail(400, {
				message: 'That code isn’t right. Try the newest one, or a recovery code.'
			});
		}
		cookies.delete(CHALLENGE_COOKIE, { path: '/login' });
		signIn(db, cookies, r.userId);
		redirect(303, r.next);
	}
};
