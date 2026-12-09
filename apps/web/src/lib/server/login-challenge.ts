import type { Cookies } from '@sveltejs/kit';

/** The sign-in waiting for its second step (S21-T15): only the token, for 10 minutes. */
export const CHALLENGE_COOKIE = 'pp_2fa';

export function setChallengeCookie(cookies: Cookies, token: string) {
	cookies.set(CHALLENGE_COOKIE, token, {
		path: '/login',
		httpOnly: true,
		sameSite: 'lax',
		maxAge: 10 * 60
	});
}
